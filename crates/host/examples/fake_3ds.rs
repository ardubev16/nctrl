//! Runs the 3DS app without a console, to try the PC side and to look at the screens.
//!
//! It opens pairing mode, then moves the Circle Pad in circles and taps A. Settings are not
//! kept, so pair again after a restart.
//!
//! Prints what is on the bottom screen. Give it a folder to also save pictures of both screens
//! there every second, as `top.ppm` and `bottom.ppm`.

use std::net::{Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nctrl_console::scene::{BOTTOM_WIDTH, HEIGHT, Scene, TOP_WIDTH};
use nctrl_console::{App, Painter, RawInput, Settings, Source, Status};
use nctrl_protocol::{DEFAULT_PORT, MAX_PACKET};

fn main() -> std::io::Result<()> {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, DEFAULT_PORT))?;
    socket.set_nonblocking(true)?;
    let mut app = App::new(Settings::default(), None);
    app.set_status(Status {
        ip: Some(Ipv4Addr::LOCALHOST),
        battery: 87,
        charging: false,
    });
    let (pcs, pair, close, back) = ((150, 20), (60, 210), (100, 210), (270, 210));
    for point in [pcs, pair] {
        tap(&mut app, point);
    }

    let folder = std::env::args_os().nth(1).map(PathBuf::from);
    let mut painter = Painter::default();
    println!(
        "{}",
        app.draw_bottom().texts().collect::<Vec<_>>().join("\n")
    );

    let started = Instant::now();
    let mut paired = false;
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
        if let Some(folder) = &folder
            && frame % 60 == 0
        {
            for (name, scene, width) in [
                ("top.ppm", app.draw_top(), TOP_WIDTH),
                ("bottom.ppm", app.draw_bottom(), BOTTOM_WIDTH),
            ] {
                save(&folder.join(name), &mut painter, &scene, width)?;
            }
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

fn save(path: &Path, painter: &mut Painter, scene: &Scene, width: usize) -> std::io::Result<()> {
    let mut frame = vec![0; width * HEIGHT];
    painter.paint(scene, &mut frame);
    let mut out = format!("P6 {width} {HEIGHT} 255\n").into_bytes();
    for y in 0..HEIGHT {
        for x in 0..width {
            let pixel = frame[x * HEIGHT + HEIGHT - 1 - y];
            out.extend([pixel >> 11 << 3, pixel >> 5 << 2, pixel << 3].map(|c| c as u8));
        }
    }
    std::fs::write(path, out)
}
