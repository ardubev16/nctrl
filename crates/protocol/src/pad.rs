//! The virtual gamepad as it travels from the 3DS to the PC.

/// Which controller the PC should present to games.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControllerKind {
    #[default]
    Xbox,
    DualShock,
}

impl ControllerKind {
    pub(crate) fn to_wire(self) -> u8 {
        match self {
            Self::Xbox => 0,
            Self::DualShock => 1,
        }
    }

    pub(crate) fn from_wire(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Xbox),
            1 => Some(Self::DualShock),
            _ => None,
        }
    }
}

/// Digital buttons, named by position so they mean the same on every controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Button {
    South,
    East,
    West,
    North,
    L1,
    R1,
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

/// A full snapshot of the pad. Snapshots replace each other, so a lost one does no lasting harm.
///
/// Stick axes grow to the right and downwards, as on Linux.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PadState {
    pub buttons: u16,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    pub l2: u8,
    pub r2: u8,
}

impl PadState {
    pub fn press(&mut self, button: Button) {
        self.buttons |= 1 << button as u8;
    }

    pub fn is_pressed(&self, button: Button) -> bool {
        self.buttons & (1 << button as u8) != 0
    }
}
