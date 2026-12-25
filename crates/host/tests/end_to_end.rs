//! The real PC code against the real 3DS app logic, first in simulated time, then over UDP.

use std::net::{SocketAddr, UdpSocket};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use nctrl::client::{Client, Event};
use nctrl_console::{App, Effect, Kind, PairedPc, Preset, RawInput, Settings, Source};
use nctrl_protocol::{Button, ControllerKind, PairKey};

const KEY: PairKey = PairKey([42; 32]);
const ID: [u8; 8] = [7; 8];

/// Both ends joined by a network that can lose packets, with 5 ms of delay each way.
struct World {
    app: App,
    client: Client,
    now: Duration,
    input: RawInput,
    to_console: Vec<(Duration, Vec<u8>)>,
    to_pc: Vec<(Duration, Vec<u8>)>,
    lose: fn(u32) -> bool,
    packets: u32,
}

impl World {
    fn new(lose: fn(u32) -> bool) -> Self {
        let pc = PairedPc::new("pc".into(), ID, KEY);
        let mut dualshock = Preset::built_in(Kind::DualShock);
        dualshock.name = "Mine".into();
        let settings = Settings {
            active_preset: 2,
            custom_presets: vec![dualshock],
            pcs: vec![pc],
        };
        Self {
            app: App::new(settings, None),
            client: Client::new(ID, KEY),
            now: Duration::ZERO,
            input: RawInput::default(),
            to_console: Vec::new(),
            to_pc: Vec::new(),
            lose,
            packets: 0,
        }
    }

    fn post(&mut self, to_console: bool, packet: Option<Vec<u8>>) {
        let Some(packet) = packet else { return };
        self.packets += 1;
        if (self.lose)(self.packets) {
            return;
        }
        let arrival = self.now + Duration::from_millis(5);
        if to_console {
            &mut self.to_console
        } else {
            &mut self.to_pc
        }
        .push((arrival, packet));
    }

    /// Advances the clock in 1 ms steps and collects what the PC noticed.
    fn run(&mut self, time: Duration, console_is_alive: bool) -> Vec<Event> {
        let from: SocketAddr = "10.0.0.1:5000".parse().unwrap();
        let end = self.now + time;
        let mut events = Vec::new();
        while self.now < end {
            self.now += Duration::from_millis(1);
            let now = self.now;
            for (_, packet) in self
                .to_console
                .extract_if(.., |(t, _)| *t <= now)
                .collect::<Vec<_>>()
            {
                if console_is_alive {
                    let reply = self.app.on_packet(&packet, from, now.as_micros() as u64);
                    self.post(false, reply);
                }
            }
            if console_is_alive && now.as_millis().is_multiple_of(16) {
                let sent = self.app.frame(&self.input, now.as_micros() as u64);
                self.post(false, sent.map(|(packet, _)| packet));
            }
            for (_, packet) in self
                .to_pc
                .extract_if(.., |(t, _)| *t <= now)
                .collect::<Vec<_>>()
            {
                let (event, reply) = self.client.on_packet(&packet, now);
                events.extend(event);
                self.post(true, reply);
            }
            let (event, reply) = self.client.tick(now);
            events.extend(event);
            self.post(true, reply);
        }
        events
    }
}

const SECOND: Duration = Duration::from_secs(1);

fn top_screen(app: &App) -> String {
    app.draw_top().texts().collect::<Vec<_>>().join("\n")
}

#[test]
fn buttons_reach_the_pc_and_latency_reaches_the_3ds() {
    let mut world = World::new(|_| false);
    world.input.press(Source::B);
    world.client.pad_ready = true;
    let events = world.run(3 * SECOND, true);
    assert_eq!(events[0], Event::Connected);
    let Some(Event::Pad(kind, pad)) = events.last() else {
        panic!("{events:?}")
    };
    assert_eq!(*kind, ControllerKind::DualShock);
    assert!(pad.is_pressed(Button::South));
    let screen = top_screen(&world.app);
    assert!(screen.contains("\n10.0 ms\nWorst 10.0 ms"), "{screen}");
    assert!(
        screen.contains("0.0% lost") && screen.contains("ready"),
        "{screen}"
    );
}

#[test]
fn a_bad_network_only_loses_some_input() {
    let mut world = World::new(|n| n % 4 == 0);
    let events = world.run(5 * SECOND, true);
    assert_eq!(events.iter().filter(|e| **e == Event::Connected).count(), 1);
    assert!(!events.contains(&Event::Lost) && !events.contains(&Event::Release));
    let pads = events
        .iter()
        .filter(|e| matches!(e, Event::Pad(..)))
        .count();
    assert!((200..260).contains(&pads), "{pads}");
}

#[test]
fn silence_releases_the_buttons_and_the_session_recovers() {
    let mut world = World::new(|_| false);
    world.input.press(Source::A);
    world.run(SECOND, true);
    assert_eq!(
        world.run(Duration::from_millis(300), false).last(),
        Some(&Event::Release)
    );
    assert_eq!(world.run(3 * SECOND, false), [Event::Lost]);
    let events = world.run(2 * SECOND, true);
    assert_eq!(events[0], Event::Connected, "{events:?}");
    assert!(matches!(events.last(), Some(Event::Pad(..))));
}

#[test]
fn quitting_either_side_is_noticed() {
    let mut world = World::new(|_| false);
    world.run(SECOND, true);
    let (goodbye, _) = world.app.disconnect().unwrap();
    assert_eq!(
        world.client.on_packet(&goodbye, world.now).0,
        Some(Event::Closed)
    );

    let mut world = World::new(|_| false);
    world.run(SECOND, true);
    let goodbye = world.client.disconnect().unwrap();
    world
        .app
        .on_packet(&goodbye, "10.0.0.1:5000".parse().unwrap(), 1_000_000);
    assert!(top_screen(&world.app).contains("Waiting"));
}

fn touch(app: &mut App, x: u16, y: u16) {
    let mut input = RawInput::default();
    input.touch = Some((x, y));
    app.frame(&input, 0);
    app.frame(&RawInput::default(), 0);
}

#[test]
fn pairing_works_over_real_sockets() {
    let console = UdpSocket::bind("127.0.0.1:0").unwrap();
    console
        .set_read_timeout(Some(Duration::from_millis(5)))
        .unwrap();
    let address = console.local_addr().unwrap();
    let (code_tx, code_rx) = mpsc::channel();

    let console = std::thread::spawn(move || {
        let mut app = App::new(Settings::default(), None);
        touch(&mut app, 150, 20); // PCs
        touch(&mut app, 60, 210); // Pair a new PC
        let screen = app.draw_bottom();
        let code = screen
            .texts()
            .map(|text| text.replace(' ', ""))
            .find(|text| text.len() == 6 && text.bytes().all(|b| b.is_ascii_digit()));
        code_tx.send(code.unwrap()).unwrap();
        let started = Instant::now();
        let mut buffer = [0; 256];
        while started.elapsed() < Duration::from_secs(20) {
            if let Ok((len, from)) = console.recv_from(&mut buffer)
                && let Some(reply) =
                    app.on_packet(&buffer[..len], from, started.elapsed().as_micros() as u64)
            {
                console.send_to(&reply, from).unwrap();
            }
            for effect in app.take_effects() {
                if let Effect::Save(json) = effect {
                    return Settings::from_json(&json).unwrap();
                }
            }
        }
        panic!("pairing never finished");
    });

    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.connect(address).unwrap();
    let (host_id, key) = nctrl::pairing::pair(&socket, &code_rx.recv().unwrap(), "test").unwrap();
    let settings = console.join().unwrap();
    assert_eq!(settings.pcs, [PairedPc::new("test".into(), host_id, key)]);
}
