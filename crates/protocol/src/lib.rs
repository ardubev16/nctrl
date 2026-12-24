//! Everything both ends must agree on: the pad state, the wire format, pairing and sessions.
//!
//! Nothing here does I/O. The PC always speaks first; the 3DS only ever answers, so the PC never
//! needs an open port.

pub mod pad;
pub mod pairing;
pub mod session;
pub mod wire;

pub use pad::{Button, ControllerKind, PadState};

/// UDP port the 3DS listens on.
pub const DEFAULT_PORT: u16 = 28370;

/// Largest datagram either side sends or accepts.
pub const MAX_PACKET: usize = 256;

/// Identifies one pairing. Random, and not secret.
pub type HostId = [u8; 8];

/// Long-term secret shared by a paired PC and 3DS.
#[derive(Clone, PartialEq, Eq)]
pub struct PairKey(pub [u8; 32]);

impl std::fmt::Debug for PairKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PairKey(..)")
    }
}

/// Fills an array from the operating system's random number generator.
///
/// # Panics
///
/// Panics if the system has no working generator: continuing would mean predictable keys.
pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::getrandom(&mut bytes).expect("system random number generator failed");
    bytes
}
