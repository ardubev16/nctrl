//! The virtual gamepad, created through `/dev/uinput`.
//!
//! The device only ever declares gamepad buttons and axes, so the kernel drops anything else:
//! even a compromised connection cannot type or move the mouse.

use anyhow::{Context, Result};
use evdev::uinput::VirtualDevice;
use evdev::{
    AbsInfo, AbsoluteAxisCode as Axis, AttributeSet, BusType, EventType, InputEvent, InputId,
    KeyCode as Key, UinputAbsSetup,
};
use nctrl_protocol::{Button, ControllerKind, PadState};

pub trait Gamepad {
    /// Shows this state to games, switching controller type if needed.
    fn update(&mut self, kind: ControllerKind, pad: &PadState) -> Result<()>;
    /// Lets go of everything but stays plugged in.
    fn release(&mut self) -> Result<()>;
    fn unplug(&mut self);
}

/// Prints what the 3DS sends.
#[derive(Default)]
pub struct Log {
    last: String,
}

impl Gamepad for Log {
    fn update(&mut self, kind: ControllerKind, pad: &PadState) -> Result<()> {
        let line = describe(kind, pad);
        if self.last != line {
            println!("{line}");
            self.last = line;
        }
        Ok(())
    }

    fn release(&mut self) -> Result<()> {
        println!("Nothing received for a while: released everything");
        self.last.clear();
        Ok(())
    }

    fn unplug(&mut self) {
        self.last.clear();
    }
}

/// Sticks are rounded, or their noise would bury the buttons.
fn describe(kind: ControllerKind, pad: &PadState) -> String {
    let arrows = [Button::Up, Button::Down, Button::Left, Button::Right];
    let mut parts: Vec<String> = BUTTONS
        .iter()
        .chain(&arrows)
        .filter(|b| pad.is_pressed(**b))
        .map(|b| format!("{b:?}"))
        .collect();
    for (name, trigger) in [("L2", pad.l2), ("R2", pad.r2)] {
        if trigger > 0 {
            parts.push(name.into());
        }
    }
    let percent = |axis: i16| (f32::from(axis) / f32::from(i16::MAX) * 10.0).round() as i32 * 10;
    for (name, x, y) in [("left", pad.lx, pad.ly), ("right", pad.rx, pad.ry)] {
        let (x, y) = (percent(x), percent(y));
        if (x, y) != (0, 0) {
            parts.push(format!("{name} stick {x}% {y}%"));
        }
    }
    if parts.is_empty() {
        parts.push("nothing pressed".into());
    }
    format!("{kind:?}: {}", parts.join(", "))
}

#[derive(Default)]
pub struct Uinput {
    device: Option<(ControllerKind, VirtualDevice)>,
    last: PadState,
}

impl Gamepad for Uinput {
    fn update(&mut self, kind: ControllerKind, pad: &PadState) -> Result<()> {
        if self.device.as_ref().is_none_or(|(k, _)| *k != kind) {
            self.device = None;
            self.device = Some((kind, plug_in(kind)?));
            println!("Created a virtual {kind:?} controller.");
            if kind == ControllerKind::DualShock {
                println!("Windows games may not see it: use an Xbox preset for Wine and Proton.");
            }
            self.last = PadState::default();
        }
        let Some((_, device)) = &mut self.device else {
            return Ok(());
        };
        let changes = changes(kind, &self.last, pad);
        if !changes.is_empty() {
            device
                .emit(&changes)
                .context("could not write to the virtual gamepad")?;
            self.last = *pad;
        }
        Ok(())
    }

    fn release(&mut self) -> Result<()> {
        match self.device {
            Some((kind, _)) => self.update(kind, &PadState::default()),
            None => Ok(()),
        }
    }

    fn unplug(&mut self) {
        self.device = None;
    }
}

const BUTTONS: [Button; 11] = [
    Button::South,
    Button::East,
    Button::West,
    Button::North,
    Button::L1,
    Button::R1,
    Button::L3,
    Button::R3,
    Button::Select,
    Button::Start,
    Button::Guide,
];

/// The codes that the kernel drivers for the real controllers (xpad, hid-playstation) use.
fn key(kind: ControllerKind, button: Button) -> Option<Key> {
    Some(match button {
        Button::South => Key::BTN_SOUTH,
        Button::East => Key::BTN_EAST,
        // xpad goes by the letters: its X is on the left but reports BTN_X, alias BTN_NORTH.
        Button::West if kind == ControllerKind::Xbox => Key::BTN_NORTH,
        Button::North if kind == ControllerKind::Xbox => Key::BTN_WEST,
        Button::West => Key::BTN_WEST,
        Button::North => Key::BTN_NORTH,
        Button::L1 => Key::BTN_TL,
        Button::R1 => Key::BTN_TR,
        Button::L3 => Key::BTN_THUMBL,
        Button::R3 => Key::BTN_THUMBR,
        Button::Select => Key::BTN_SELECT,
        Button::Start => Key::BTN_START,
        Button::Guide => Key::BTN_MODE,
        Button::Up | Button::Down | Button::Left | Button::Right => return None,
    })
}

fn axes(kind: ControllerKind) -> Vec<(Axis, AbsInfo)> {
    let stick = match kind {
        ControllerKind::Xbox => AbsInfo::new(0, -32768, 32767, 16, 128, 0),
        ControllerKind::DualShock => AbsInfo::new(128, 0, 255, 0, 0, 0),
    };
    let trigger = AbsInfo::new(0, 0, 255, 0, 0, 0);
    let hat = AbsInfo::new(0, -1, 1, 0, 0, 0);
    vec![
        (Axis::ABS_X, stick),
        (Axis::ABS_Y, stick),
        (Axis::ABS_RX, stick),
        (Axis::ABS_RY, stick),
        (Axis::ABS_Z, trigger),
        (Axis::ABS_RZ, trigger),
        (Axis::ABS_HAT0X, hat),
        (Axis::ABS_HAT0Y, hat),
    ]
}

fn plug_in(kind: ControllerKind) -> Result<VirtualDevice> {
    let (name, id) = match kind {
        ControllerKind::Xbox => (
            "Microsoft X-Box 360 pad",
            InputId::new(BusType::BUS_USB, 0x045e, 0x028e, 0x0110),
        ),
        ControllerKind::DualShock => (
            "Sony Interactive Entertainment Wireless Controller",
            InputId::new(BusType::BUS_USB, 0x054c, 0x09cc, 0x8111),
        ),
    };
    let mut keys: AttributeSet<Key> = BUTTONS.iter().filter_map(|b| key(kind, *b)).collect();
    if kind == ControllerKind::DualShock {
        keys.insert(Key::BTN_TL2);
        keys.insert(Key::BTN_TR2);
    }
    let mut builder = VirtualDevice::builder()
        .context("could not open /dev/uinput: run `nctrl udev` for how to allow it without root")?
        .name(name)
        .input_id(id)
        .with_keys(&keys)?;
    for (axis, info) in axes(kind) {
        builder = builder.with_absolute_axis(&UinputAbsSetup::new(axis, info))?;
    }
    builder
        .build()
        .context("could not create the virtual gamepad")
}

/// Everything the device reports for a state, in a fixed order.
fn events(kind: ControllerKind, pad: &PadState) -> Vec<InputEvent> {
    let button =
        |key: Key, down: bool| InputEvent::new(EventType::KEY.0, key.code(), i32::from(down));
    let absolute = |axis: Axis, value: i32| InputEvent::new(EventType::ABSOLUTE.0, axis.0, value);
    let stick = |value: i16| match kind {
        ControllerKind::Xbox => i32::from(value),
        ControllerKind::DualShock => (i32::from(value) + 32768) >> 8,
    };
    let hat = |negative, positive| {
        i32::from(pad.is_pressed(positive)) - i32::from(pad.is_pressed(negative))
    };
    let mut out: Vec<_> = BUTTONS
        .iter()
        .filter_map(|b| Some(button(key(kind, *b)?, pad.is_pressed(*b))))
        .collect();
    if kind == ControllerKind::DualShock {
        out.push(button(Key::BTN_TL2, pad.l2 > 0));
        out.push(button(Key::BTN_TR2, pad.r2 > 0));
    }
    out.extend([
        absolute(Axis::ABS_X, stick(pad.lx)),
        absolute(Axis::ABS_Y, stick(pad.ly)),
        absolute(Axis::ABS_RX, stick(pad.rx)),
        absolute(Axis::ABS_RY, stick(pad.ry)),
        absolute(Axis::ABS_Z, i32::from(pad.l2)),
        absolute(Axis::ABS_RZ, i32::from(pad.r2)),
        absolute(Axis::ABS_HAT0X, hat(Button::Left, Button::Right)),
        absolute(Axis::ABS_HAT0Y, hat(Button::Up, Button::Down)),
    ]);
    out
}

fn changes(kind: ControllerKind, old: &PadState, new: &PadState) -> Vec<InputEvent> {
    let old = events(kind, old);
    let new = events(kind, new);
    old.iter()
        .zip(new)
        .filter(|(a, b)| a.value() != b.value())
        .map(|(_, b)| b)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(kind: ControllerKind, pad: PadState) -> Vec<(u16, u16, i32)> {
        changes(kind, &PadState::default(), &pad)
            .iter()
            .map(|e| (e.event_type().0, e.code(), e.value()))
            .collect()
    }

    #[test]
    fn face_buttons_use_the_codes_of_the_real_drivers() {
        let mut pad = PadState::default();
        pad.press(Button::West);
        assert_eq!(changed(ControllerKind::Xbox, pad), [(1, 0x133, 1)]);
        assert_eq!(changed(ControllerKind::DualShock, pad), [(1, 0x134, 1)]);
    }

    #[test]
    fn sticks_rest_at_the_declared_centre() {
        for kind in [ControllerKind::Xbox, ControllerKind::DualShock] {
            let centre = events(kind, &PadState::default());
            for (axis, info) in axes(kind) {
                let event = centre
                    .iter()
                    .find(|e| e.event_type() == EventType::ABSOLUTE && e.code() == axis.0)
                    .unwrap();
                assert_eq!(event.value(), info.value(), "{kind:?} {axis:?}");
            }
        }
    }

    #[test]
    fn dualshock_sticks_cover_one_byte() {
        let pad = PadState {
            lx: i16::MAX,
            ly: -i16::MAX,
            l2: 255,
            ..Default::default()
        };
        let expected = [(1, 0x138, 1), (3, 0, 255), (3, 1, 0), (3, 2, 255)];
        assert_eq!(changed(ControllerKind::DualShock, pad), expected);
    }

    #[test]
    fn the_log_names_what_is_pressed() {
        let mut pad = PadState {
            ly: -i16::MAX,
            rx: 900,
            r2: 255,
            ..Default::default()
        };
        assert_eq!(
            describe(ControllerKind::Xbox, &PadState::default()),
            "Xbox: nothing pressed"
        );
        pad.press(Button::South);
        pad.press(Button::Left);
        assert_eq!(
            describe(ControllerKind::Xbox, &pad),
            "Xbox: South, Left, R2, left stick 0% -100%"
        );
    }

    #[test]
    fn opposite_directions_cancel_out() {
        let mut pad = PadState::default();
        pad.press(Button::Up);
        assert_eq!(changed(ControllerKind::Xbox, pad), [(3, 0x11, -1)]);
        pad.press(Button::Down);
        assert_eq!(changed(ControllerKind::Xbox, pad), []);
    }
}
