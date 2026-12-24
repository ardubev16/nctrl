//! Runs the 3DS app in a terminal, to try the PC side without a console.
//!
//! It opens pairing mode, then moves the Circle Pad in circles and taps A. Settings are not
//! kept, so pair again after a restart.

use std::io::Write;
use std::net::{Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};

use nctrl_console::{App, RawInput, Settings, Source, Status};
use nctrl_protocol::{DEFAULT_PORT, MAX_PACKET};

fn main() -> std::io::Result<()> {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, DEFAULT_PORT))?;
    socket.set_nonblocking(true)?;
    let mut app = App::new(Settings::default(), None);
    app.set_status(Status {
        ip: Some(Ipv4Addr::LOCALHOST),
        battery: 5,
        charging: false,
    });
    let (pcs, pair, close, back) = ((150, 20), (60, 210), (100, 210), (270, 210));
    for point in [pcs, pair] {
        tap(&mut app, point);
    }

    let started = Instant::now();
    let mut paired = false;
    let mut shown = (None, None);
    for frame in 0u64.. {
        let now = || started.elapsed().as_micros() as u64;
        let mut input = RawInput::default();
        let angle = started.elapsed().as_secs_f32();
        input.circle_pad = ((angle.cos() * 150.0) as i16, (angle.sin() * 150.0) as i16);
        if angle.fract() < 0.3 {
            input.press(Source::A);
        }
        if let Some((packet, to)) = app.frame(&input, now()) {
            socket.send_to(&packet, to)?;
        }
        if !app.take_effects().is_empty() && !paired {
            paired = true;
            for point in [close, back] {
                tap(&mut app, point);
            }
        }
        if frame % 8 == 0 {
            let (top, bottom) = (app.draw_top(), app.draw_bottom());
            let mut out = std::io::stdout().lock();
            // Show the bottom screen under the top one, as on the real thing.
            write!(out, "{}", top.ansi_since(shown.0.as_ref()))?;
            write!(out, "{}", shift_down(&bottom.ansi_since(shown.1.as_ref())))?;
            out.flush()?;
            shown = (Some(top), Some(bottom));
        }
        let frame_end = Instant::now() + Duration::from_millis(16);
        while Instant::now() < frame_end {
            let mut buffer = [0; MAX_PACKET];
            match socket.recv_from(&mut buffer) {
                Ok((len, from)) => {
                    if let Some(reply) = app.on_packet(&buffer[..len], from, now()) {
                        socket.send_to(&reply, from)?;
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(1)),
            }
        }
    }
    Ok(())
}

fn tap(app: &mut App, point: (u16, u16)) {
    let mut input = RawInput::default();
    input.touch = Some(point);
    app.frame(&input, 0);
    app.frame(&RawInput::default(), 0);
}

/// Moves drawing commands 31 rows down, below the top screen.
fn shift_down(ansi: &str) -> String {
    let mut out = String::new();
    for (i, part) in ansi.split("\x1b[").enumerate() {
        if i > 0 {
            out.push_str("\x1b[");
        }
        match part
            .split_once(";1H")
            .and_then(|(row, rest)| Some((row.parse::<u32>().ok()?, rest)))
        {
            Some((row, rest)) => out.push_str(&format!("{};1H{rest}", row + 31)),
            None => out.push_str(part),
        }
    }
    out
}
