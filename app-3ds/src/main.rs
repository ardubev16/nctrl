//! The hardware shell: feeds buttons and packets to [`App`] and carries out its effects.

mod backlight;
mod storage;

use std::io::ErrorKind;
use std::net::{Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};

use ctru::applets::swkbd::{Button, SoftwareKeyboard};
use ctru::prelude::*;
use ctru::services::gfx::{Screen, Swap};
use ctru::services::gspgpu::FramebufferFormat;
use ctru::services::ptm::user::PTMUser;
use ctru_sys::{MCUHWC_GetBatteryLevel, R_SUCCEEDED, mcuHwcExit, mcuHwcInit};
use nctrl_console::scene::Scene;
use nctrl_console::{App, Effect, Micros, Painter, RawInput, Settings, Source, Status};
use nctrl_protocol::{DEFAULT_PORT, MAX_PACKET};

use crate::backlight::Backlight;

/// How long each frame listens for packets. A frame lasts 16.7 ms; the rest is for drawing.
const LISTEN: Duration = Duration::from_millis(12);
/// Drawing is slow, and 15 updates per second are plenty.
const FRAMES_PER_DRAW: u32 = 4;
const FRAMES_PER_STATUS: u32 = 60;

fn main() {
    let gfx = Gfx::with_formats_shared(FramebufferFormat::Rgb565, FramebufferFormat::Rgb565)
        .expect("could not start graphics");
    ctru::set_panic_hook(false);
    // SAFETY: takes no pointers; does nothing on the old models.
    unsafe { ctru_sys::osSetSpeedupEnable(true) };
    let apt = Apt::new().expect("could not start the applet service");
    let mut hid = Hid::new().expect("could not read the buttons");
    let battery = PTMUser::new().ok();
    let soc = Soc::new().expect("could not start networking");
    let mut backlight = Backlight::new();

    let (settings, notice) = match storage::load() {
        Ok(settings) => (settings, None),
        Err(e) => (
            Settings::default(),
            Some(format!("Settings were reset: {e}")),
        ),
    };
    let mut app = App::new(settings, notice);
    let mut painter = Painter::default();
    let (mut top, mut bottom) = (None, None);
    let mut socket = None;
    let mut status = Status::default();
    let started = Instant::now();
    let now = || started.elapsed().as_micros() as Micros;
    let mut frame = 0u32;
    let mut open = true;

    while open && apt.main_loop() {
        let frame_start = Instant::now();
        hid.scan_input();

        if frame.is_multiple_of(FRAMES_PER_STATUS) {
            // The HOME menu may have drawn over everything.
            (top, bottom) = (None, None);
            let new = read_status(&soc, battery.as_ref());
            if new.ip != status.ip {
                // Sockets do not outlive the connection they were opened on.
                socket = None;
            }
            status = new;
            app.set_status(status);
            if socket.is_none() && status.ip.is_some() {
                match listen() {
                    Ok(new) => socket = Some(new),
                    Err(e) => app.set_notice(format!("Network error: {e}")),
                }
            }
        }

        if let Some((packet, to)) = app.frame(&read_input(&hid), now())
            && let Some(socket) = &socket
        {
            // A lost input is replaced by the next one.
            let _ = socket.send_to(&packet, to);
        }

        for effect in app.take_effects() {
            match effect {
                Effect::Save(json) => {
                    if let Err(e) = storage::save(&json) {
                        app.set_notice(format!("Could not save: {e}"));
                    }
                }
                Effect::Backlight { top, bottom } => {
                    if !backlight.set(top, bottom) {
                        app.set_notice("The screens cannot be controlled".into());
                    }
                }
                Effect::AskName(current) => {
                    if let Some(name) = ask_name(&apt, &gfx, current) {
                        app.rename(&name);
                    }
                    // The keyboard drew over everything.
                    (top, bottom) = (None, None);
                }
                Effect::Exit => open = false,
            }
        }

        if frame.is_multiple_of(FRAMES_PER_DRAW) {
            let mut screen = gfx.top_screen.borrow_mut();
            show(&mut painter, &mut *screen, app.draw_top(), &mut top);
            let mut screen = gfx.bottom_screen.borrow_mut();
            show(&mut painter, &mut *screen, app.draw_bottom(), &mut bottom);
        }

        // Listening all through the frame keeps the measured latency honest.
        if let Some(open_socket) = &socket
            && answer_packets(open_socket, &mut app, &now, frame_start).is_err()
        {
            socket = None;
        }
        gfx.wait_for_vblank();
        frame = frame.wrapping_add(1);
    }

    if let (Some((packet, to)), Some(socket)) = (app.disconnect(), &socket) {
        let _ = socket.send_to(&packet, to);
    }
}

fn listen() -> std::io::Result<UdpSocket> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, DEFAULT_PORT))?;
    socket.set_nonblocking(true)?;
    Ok(socket)
}

/// Handles packets until this frame's listening time is over.
fn answer_packets(
    socket: &UdpSocket,
    app: &mut App,
    now: &impl Fn() -> Micros,
    frame_start: Instant,
) -> std::io::Result<()> {
    let mut buffer = [0; MAX_PACKET];
    loop {
        match socket.recv_from(&mut buffer) {
            Ok((len, from)) => {
                if let Some(reply) = app.on_packet(&buffer[..len], from, now()) {
                    let _ = socket.send_to(&reply, from);
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(e) => return Err(e),
        }
        if frame_start.elapsed() >= LISTEN {
            return Ok(());
        }
    }
}

fn read_status(soc: &Soc, battery: Option<&PTMUser>) -> Status {
    let ip = soc.host_address();
    let has_ip = !(ip.is_unspecified() || ip.is_loopback() || ip.is_broadcast());
    Status {
        ip: has_ip.then_some(ip),
        battery: battery_percent().unwrap_or_else(|| {
            // Only known in steps from 0 to 5.
            let level = battery.and_then(|b| b.battery_level().ok());
            level.map_or(0, |level| level as u8 * 20)
        }),
        charging: battery.and_then(|b| b.is_charging().ok()).unwrap_or(false),
    }
}

fn battery_percent() -> Option<u8> {
    let mut percent = 0;
    // This service takes one program at a time, so it must not stay open.
    // SAFETY: the pointer is valid, and the service is closed only if it was opened.
    let worked = unsafe {
        R_SUCCEEDED(mcuHwcInit()) && {
            let result = MCUHWC_GetBatteryLevel(&mut percent);
            mcuHwcExit();
            R_SUCCEEDED(result)
        }
    };
    (worked && percent <= 100).then_some(percent)
}

fn read_input(hid: &Hid) -> RawInput {
    const KEYS: [(KeyPad, Source); 14] = [
        (KeyPad::A, Source::A),
        (KeyPad::B, Source::B),
        (KeyPad::X, Source::X),
        (KeyPad::Y, Source::Y),
        (KeyPad::L, Source::L),
        (KeyPad::R, Source::R),
        (KeyPad::ZL, Source::ZL),
        (KeyPad::ZR, Source::ZR),
        (KeyPad::DPAD_UP, Source::Up),
        (KeyPad::DPAD_DOWN, Source::Down),
        (KeyPad::DPAD_LEFT, Source::Left),
        (KeyPad::DPAD_RIGHT, Source::Right),
        (KeyPad::START, Source::Start),
        (KeyPad::SELECT, Source::Select),
    ];
    let held = hid.keys_held();
    let mut input = RawInput::default();
    for (key, source) in KEYS {
        if held.contains(key) {
            input.press(source);
        }
    }
    input.circle_pad = hid.circlepad_position();
    let mut c_stick = ctru_sys::circlePosition::default();
    // SAFETY: the pointer is valid. On consoles without a C-Stick this reads as centred.
    unsafe { ctru_sys::irrstCstickRead(&mut c_stick) };
    input.c_stick = (c_stick.dx, c_stick.dy);
    input.touch = held.contains(KeyPad::TOUCH).then(|| hid.touch_position());
    input
}

fn ask_name(apt: &Apt, gfx: &Gfx, current: String) -> Option<String> {
    let mut keyboard = SoftwareKeyboard::default();
    keyboard.set_initial_text(Some(current.into()));
    match keyboard.launch(apt, gfx) {
        Ok((name, Button::Right)) => Some(name),
        _ => None,
    }
}

/// Draws a scene unless it is already on the screen.
fn show(
    painter: &mut Painter,
    screen: &mut (impl Screen + Swap),
    scene: Scene,
    shown: &mut Option<Scene>,
) {
    if shown.as_ref() == Some(&scene) {
        return;
    }
    let buffer = screen.raw_framebuffer();
    // SAFETY: the buffer is ours until the swap, and RGB565 takes two bytes per pixel.
    let pixels = unsafe {
        std::slice::from_raw_parts_mut(buffer.ptr.cast::<u16>(), buffer.width * buffer.height)
    };
    painter.paint(&scene, pixels);
    // SAFETY: graphics are initialised, or there would be no screen.
    unsafe { ctru_sys::gfxFlushBuffers() };
    screen.swap_buffers();
    *shown = Some(scene);
}
