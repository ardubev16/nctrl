//! Presets: how the 3DS buttons turn into a gamepad.

use std::collections::BTreeMap;

use nctrl_protocol::{Button, ControllerKind, PadState};
use serde::{Deserialize, Serialize};

/// Longest preset name, chosen to fit the bottom screen.
pub const MAX_NAME: usize = 20;

/// Something the player can press. `T1` to `T3` are the pads on the touch screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum Source {
    A,
    B,
    X,
    Y,
    L,
    R,
    ZL,
    ZR,
    Up,
    Down,
    Left,
    Right,
    Start,
    Select,
    T1,
    T2,
    T3,
}

impl Source {
    pub const ALL: [Self; 17] = [
        Self::A,
        Self::B,
        Self::X,
        Self::Y,
        Self::L,
        Self::R,
        Self::ZL,
        Self::ZR,
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
        Self::Start,
        Self::Select,
        Self::T1,
        Self::T2,
        Self::T3,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::X => "X",
            Self::Y => "Y",
            Self::L => "L",
            Self::R => "R",
            Self::ZL => "ZL",
            Self::ZR => "ZR",
            Self::Up => "Up",
            Self::Down => "Down",
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Start => "START",
            Self::Select => "SELECT",
            Self::T1 => "Touch 1",
            Self::T2 => "Touch 2",
            Self::T3 => "Touch 3",
        }
    }
}

/// What a [`Source`] does on the virtual gamepad.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    #[default]
    None,
    South,
    East,
    West,
    North,
    L1,
    R1,
    L2,
    R2,
    L3,
    R3,
    Select,
    Start,
    Guide,
    Up,
    Down,
    Left,
    Right,
}

impl Target {
    pub const ALL: [Self; 18] = [
        Self::South,
        Self::East,
        Self::West,
        Self::North,
        Self::L1,
        Self::R1,
        Self::L2,
        Self::R2,
        Self::L3,
        Self::R3,
        Self::Select,
        Self::Start,
        Self::Guide,
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
        Self::None,
    ];

    /// The name printed on the real controller.
    pub fn label(self, kind: Kind) -> &'static str {
        let (xbox, dualshock) = match self {
            Self::None => ("-", "-"),
            Self::South => ("A", "Cross"),
            Self::East => ("B", "Circle"),
            Self::West => ("X", "Square"),
            Self::North => ("Y", "Triangle"),
            Self::L1 => ("LB", "L1"),
            Self::R1 => ("RB", "R1"),
            Self::L2 => ("LT", "L2"),
            Self::R2 => ("RT", "R2"),
            Self::L3 => ("LS click", "L3"),
            Self::R3 => ("RS click", "R3"),
            Self::Select => ("View", "Share"),
            Self::Start => ("Menu", "Options"),
            Self::Guide => ("Guide", "PS"),
            Self::Up => ("Up", "Up"),
            Self::Down => ("Down", "Down"),
            Self::Left => ("Left", "Left"),
            Self::Right => ("Right", "Right"),
        };
        match kind {
            Kind::Xbox => xbox,
            Kind::DualShock => dualshock,
        }
    }

    fn apply(self, pad: &mut PadState) {
        let button = match self {
            Self::None => return,
            Self::L2 => return pad.l2 = u8::MAX,
            Self::R2 => return pad.r2 = u8::MAX,
            Self::South => Button::South,
            Self::East => Button::East,
            Self::West => Button::West,
            Self::North => Button::North,
            Self::L1 => Button::L1,
            Self::R1 => Button::R1,
            Self::L3 => Button::L3,
            Self::R3 => Button::R3,
            Self::Select => Button::Select,
            Self::Start => Button::Start,
            Self::Guide => Button::Guide,
            Self::Up => Button::Up,
            Self::Down => Button::Down,
            Self::Left => Button::Left,
            Self::Right => Button::Right,
        };
        pad.press(button);
    }
}

/// [`ControllerKind`] as stored on disk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Xbox,
    DualShock,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Xbox => "Xbox",
            Self::DualShock => "DualShock",
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::Xbox => Self::DualShock,
            Self::DualShock => Self::Xbox,
        }
    }
}

impl From<Kind> for ControllerKind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Xbox => Self::Xbox,
            Kind::DualShock => Self::DualShock,
        }
    }
}

/// What the hardware reports in one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawInput {
    pub(crate) held: u32,
    /// Raw stick positions, growing right and up as the 3DS reports them.
    pub circle_pad: (i16, i16),
    pub c_stick: (i16, i16),
    /// Touched pixel on the bottom screen.
    pub touch: Option<(u16, u16)>,
}

impl RawInput {
    pub fn press(&mut self, source: Source) {
        self.held |= 1 << source as u8;
    }

    pub fn is_held(&self, source: Source) -> bool {
        self.held & (1 << source as u8) != 0
    }
}

/// Reading at which a stick counts as fully tilted. The hardware reaches roughly 155.
const STICK_RANGE: f32 = 150.0;

pub const MAX_DEADZONE: u8 = 50;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preset {
    pub name: String,
    pub kind: Kind,
    /// Missing sources do nothing.
    pub map: BTreeMap<Source, Target>,
    /// Makes the Circle Pad the right stick, for consoles without a C-Stick.
    pub swap_sticks: bool,
    /// Percentage of stick travel to ignore around the centre.
    pub deadzone: u8,
}

impl Default for Preset {
    fn default() -> Self {
        Self::built_in(Kind::Xbox)
    }
}

impl Preset {
    /// Buttons keep their position, so A on the 3DS (right) is B on an Xbox controller (right).
    pub fn built_in(kind: Kind) -> Self {
        let map = [
            (Source::A, Target::East),
            (Source::B, Target::South),
            (Source::X, Target::North),
            (Source::Y, Target::West),
            (Source::L, Target::L1),
            (Source::R, Target::R1),
            (Source::ZL, Target::L2),
            (Source::ZR, Target::R2),
            (Source::Up, Target::Up),
            (Source::Down, Target::Down),
            (Source::Left, Target::Left),
            (Source::Right, Target::Right),
            (Source::Start, Target::Start),
            (Source::Select, Target::Select),
            (Source::T1, Target::L3),
            (Source::T2, Target::Guide),
            (Source::T3, Target::R3),
        ];
        Self {
            name: kind.label().into(),
            kind,
            map: map.into(),
            swap_sticks: false,
            deadzone: 10,
        }
    }

    pub fn target(&self, source: Source) -> Target {
        self.map.get(&source).copied().unwrap_or_default()
    }

    pub fn apply(&self, input: &RawInput) -> PadState {
        let mut pad = PadState::default();
        for source in Source::ALL.into_iter().filter(|s| input.is_held(*s)) {
            self.target(source).apply(&mut pad);
        }
        let (left, right) = match self.swap_sticks {
            false => (input.circle_pad, input.c_stick),
            true => (input.c_stick, input.circle_pad),
        };
        (pad.lx, pad.ly) = self.stick(left);
        (pad.rx, pad.ry) = self.stick(right);
        pad
    }

    /// Applies a round deadzone and stretches the rest over the full range.
    fn stick(&self, (x, y): (i16, i16)) -> (i16, i16) {
        let (x, y) = (f32::from(x) / STICK_RANGE, f32::from(-y) / STICK_RANGE);
        let tilt = x.hypot(y);
        let deadzone = f32::from(self.deadzone.min(MAX_DEADZONE)) / 100.0;
        if tilt <= deadzone || tilt == 0.0 {
            return (0, 0);
        }
        let scale = (tilt.min(1.0) - deadzone) / (1.0 - deadzone) / tilt * f32::from(i16::MAX);
        ((x * scale) as i16, (y * scale) as i16)
    }
}

/// Names must be printable on the text console.
pub fn clean_name(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(MAX_NAME)
        .collect();
    name.trim().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_keep_their_position() {
        let mut input = RawInput::default();
        input.press(Source::B);
        input.press(Source::ZR);
        let pad = Preset::built_in(Kind::Xbox).apply(&input);
        assert!(pad.is_pressed(Button::South));
        assert_eq!(pad.buttons.count_ones(), 1);
        assert_eq!((pad.l2, pad.r2), (0, 255));
    }

    #[test]
    fn sticks_have_a_deadzone_and_reach_the_edge() {
        let preset = Preset::built_in(Kind::Xbox);
        let at = |x, y| {
            let pad = preset.apply(&RawInput {
                circle_pad: (x, y),
                ..Default::default()
            });
            (pad.lx, pad.ly)
        };
        assert_eq!(at(0, 0), (0, 0));
        assert_eq!(at(10, 10), (0, 0));
        assert_eq!(at(155, 0), (i16::MAX, 0));
        assert_eq!(at(0, 155), (0, -i16::MAX), "up is negative on the PC");
        let (x, y) = at(-140, -140);
        assert!(
            (-23200..-23100).contains(&x) && y == -x,
            "diagonals stay on the circle: {x} {y}"
        );
        assert_eq!(at(i16::MIN + 1, 0), (-i16::MAX, 0));
    }

    #[test]
    fn swapping_sticks_moves_the_circle_pad_to_the_right() {
        let preset = Preset {
            swap_sticks: true,
            ..Preset::default()
        };
        let pad = preset.apply(&RawInput {
            circle_pad: (155, 0),
            ..Default::default()
        });
        assert_eq!((pad.lx, pad.rx), (0, i16::MAX));
    }

    #[test]
    fn unmapped_buttons_do_nothing() {
        let mut preset = Preset::default();
        preset.map.remove(&Source::A);
        let mut input = RawInput::default();
        input.press(Source::A);
        assert_eq!(preset.apply(&input), PadState::default());
    }
}
