use std::io::{ErrorKind, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, UdpSocket};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use nctrl::client::{Client, Event};
use nctrl::gamepad::{Gamepad, Log, Uinput};
use nctrl::store::{Console, Store};
use nctrl::{install, pairing};
use nctrl_protocol::wire::RejectReason;
use nctrl_protocol::{DEFAULT_PORT, MAX_PACKET};

const UDEV_RULE: &str = include_str!("../../../packaging/60-nctrl.rules");

/// Use a Nintendo 3DS as a gamepad.
///
/// Without a command, connects to the paired 3DS.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Connect to a paired 3DS and act as its gamepad
    Run {
        /// Which 3DS to use; optional if only one is paired
        ip: Option<IpAddr>,
        /// Print the input instead of creating a gamepad
        #[arg(long)]
        dry_run: bool,
        /// Print the input as it arrives
        #[arg(short, long)]
        verbose: bool,
    },
    /// Pair with the 3DS that shows this address
    Pair { ip: IpAddr },
    /// List paired 3DS consoles
    List,
    /// Remove a paired 3DS
    Forget { ip: IpAddr },
    /// Show a QR code that installs the app through FBI
    Install {
        /// The app to install
        #[arg(default_value = "nctrl.cia")]
        cia: PathBuf,
        /// This PC's address on your network, if the detected one is wrong
        #[arg(long)]
        address: Option<IpAddr>,
        #[arg(long, default_value_t = 8080)]
        port: u16,
    },
    /// Print the udev rule that allows gamepads without root
    Udev,
}

fn main() -> Result<()> {
    let command = Cli::parse().command.unwrap_or(Command::Run {
        ip: None,
        dry_run: false,
        verbose: false,
    });
    match command {
        Command::Run {
            ip,
            dry_run,
            verbose,
        } => {
            let console = choose(&Store::open_default()?.consoles()?, ip)?;
            let mut gamepads: Vec<Box<dyn Gamepad>> = Vec::new();
            if dry_run || verbose {
                gamepads.push(Box::new(Log::default()));
            }
            if !dry_run {
                gamepads.push(Box::new(Uinput::default()));
            }
            run(&console, &mut gamepads)
        }
        Command::Pair { ip } => pair(ip),
        Command::List => {
            for console in Store::open_default()?.consoles()? {
                println!("{}", console.ip);
            }
            Ok(())
        }
        Command::Forget { ip } => {
            Store::open_default()?.forget(ip)?;
            println!("Forgot {ip}. Remove this PC on the 3DS too, under PCs.");
            Ok(())
        }
        Command::Install { cia, address, port } => install(&cia, address, port),
        Command::Udev => {
            print!("{UDEV_RULE}");
            Ok(())
        }
    }
}

fn choose(consoles: &[Console], ip: Option<IpAddr>) -> Result<Console> {
    match (ip, consoles) {
        (_, []) => bail!("no 3DS is paired yet: run `nctrl pair <IP>`"),
        (None, [only]) => Ok(only.clone()),
        (None, _) => bail!("several consoles are paired: choose one with `nctrl run <IP>`"),
        (Some(ip), _) => consoles
            .iter()
            .find(|c| c.ip == ip)
            .cloned()
            .with_context(|| format!("no paired 3DS at {ip}: run `nctrl pair {ip}`")),
    }
}

/// A socket that only talks to the 3DS. The kernel drops datagrams from anyone else.
fn connect(ip: IpAddr) -> Result<UdpSocket> {
    let any: SocketAddr = match ip {
        IpAddr::V4(_) => "0.0.0.0:0".parse()?,
        IpAddr::V6(_) => "[::]:0".parse()?,
    };
    let socket = UdpSocket::bind(any)?;
    socket
        .connect((ip, DEFAULT_PORT))
        .with_context(|| format!("could not reach {ip}"))?;
    Ok(socket)
}

fn pair(ip: IpAddr) -> Result<()> {
    println!("On the 3DS, tap PCs, then \"Pair a new PC\".");
    print!("Code shown on the 3DS: ");
    std::io::stdout().flush()?;
    let mut code = String::new();
    std::io::stdin().read_line(&mut code)?;
    code.retain(|c| !c.is_whitespace());
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        bail!("the code has six digits");
    }
    let name = gethostname::gethostname();
    let (host_id, key) = pairing::pair(&connect(ip)?, &code, &name.to_string_lossy())?;
    Store::open_default()?.add(Console::new(ip, host_id, key))?;
    println!("Paired. Start playing with `nctrl`.");
    Ok(())
}

fn run(console: &Console, gamepads: &mut [Box<dyn Gamepad>]) -> Result<()> {
    let stop = Arc::new(AtomicBool::new(false));
    let on_signal = Arc::clone(&stop);
    ctrlc::set_handler(move || on_signal.store(true, Ordering::Relaxed))?;

    let socket = connect(console.ip)?;
    socket.set_read_timeout(Some(Duration::from_millis(20)))?;
    let started = Instant::now();
    let mut client = Client::new(console.host_id(), console.key());
    let mut last_rejection = None;
    let mut buffer = [0; MAX_PACKET];
    println!(
        "Looking for the 3DS at {}. Press Ctrl+C to stop.",
        console.ip
    );

    while !stop.load(Ordering::Relaxed) {
        let packet = match socket.recv(&mut buffer) {
            Ok(len) => Some(&buffer[..len]),
            Err(e) if e.kind() == ErrorKind::ConnectionRefused => {
                // The 3DS is on but the app is closed. Do not spin while it stays that way.
                std::thread::sleep(Duration::from_millis(20));
                None
            }
            Err(_) => None,
        };
        let received = packet.map(|p| client.on_packet(p, started.elapsed()));
        let ticked = client.tick(started.elapsed());
        for (event, reply) in received.into_iter().chain([ticked]) {
            if let Some(reply) = reply {
                // Wi-Fi may be briefly down; the client retries by itself.
                let _ = socket.send(&reply);
            }
            match event {
                Some(Event::Pad(kind, pad)) => {
                    for gamepad in &mut *gamepads {
                        gamepad.update(kind, &pad)?;
                    }
                    client.pad_ready = true;
                }
                Some(Event::Connected) => {
                    last_rejection = None;
                    println!("Connected.");
                }
                Some(Event::Release) => {
                    for gamepad in &mut *gamepads {
                        gamepad.release()?;
                    }
                }
                Some(Event::Lost) => println!("Connection lost, reconnecting..."),
                Some(Event::Closed) => {
                    gamepads.iter_mut().for_each(|g| g.unplug());
                    client.pad_ready = false;
                    println!("The app was closed on the 3DS. Waiting for it to come back.");
                }
                Some(Event::Rejected(reason)) if last_rejection != Some(reason) => {
                    last_rejection = Some(reason);
                    eprintln!("{}", explain(reason, console.ip));
                }
                Some(Event::Rejected(_)) | None => {}
            }
        }
    }
    if let Some(goodbye) = client.disconnect() {
        let _ = socket.send(&goodbye);
    }
    gamepads.iter_mut().for_each(|g| g.unplug());
    println!("Stopped.");
    Ok(())
}

fn explain(reason: RejectReason, ip: IpAddr) -> String {
    match reason {
        RejectReason::Busy => "The 3DS is connected to another PC. Waiting.".into(),
        _ => format!("The 3DS does not know this PC. Run `nctrl pair {ip}` again."),
    }
}

fn install(cia: &PathBuf, address: Option<IpAddr>, port: u16) -> Result<()> {
    let app = std::fs::read(cia).with_context(|| format!("could not read {}", cia.display()))?;
    let ip = address.map_or_else(|| install::local_ip(None), Ok)?;
    let listener = TcpListener::bind((ip, port))
        .with_context(|| format!("could not listen on {ip}:{port}"))?;
    let url = install::url(listener.local_addr()?);
    println!("{}", install::qr(&url)?);
    println!("In FBI, choose Remote Install, then Scan QR Code.");
    println!("Address: {url}");
    println!("If nothing happens, allow TCP port {port} in your firewall while installing.");
    println!("Press Ctrl+C when the installation is done.");
    install::serve(&listener, app)
}
