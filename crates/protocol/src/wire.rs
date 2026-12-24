//! Byte layout of every packet and message. All integers are little-endian.
//!
//! Every datagram starts with `"NC"`, the protocol version and a packet type.

use crate::pad::{ControllerKind, PadState};

pub const VERSION: u8 = 1;
pub const HEADER_LEN: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PacketType {
    Hello = 1,
    HelloReply = 2,
    Data = 3,
    PairStart = 4,
    PairReply = 5,
    PairConfirm = 6,
    PairDone = 7,
    /// Unauthenticated hint about why the 3DS will not talk. Only good for error messages.
    Reject = 8,
}

pub fn packet(kind: PacketType) -> Vec<u8> {
    vec![b'N', b'C', VERSION, kind as u8]
}

/// Splits a datagram into its type and body. `None` if it is not one of ours.
pub fn parse(packet: &[u8]) -> Option<(PacketType, &[u8])> {
    let (header, body) = packet.split_at_checked(HEADER_LEN)?;
    if header[..3] != [b'N', b'C', VERSION] {
        return None;
    }
    let kind = match header[3] {
        1 => PacketType::Hello,
        2 => PacketType::HelloReply,
        3 => PacketType::Data,
        4 => PacketType::PairStart,
        5 => PacketType::PairReply,
        6 => PacketType::PairConfirm,
        7 => PacketType::PairDone,
        8 => PacketType::Reject,
        _ => return None,
    };
    Some((kind, body))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RejectReason {
    NotPaired = 1,
    NotPairing = 2,
    WrongCode = 3,
    Busy = 4,
}

pub fn reject(reason: RejectReason) -> Vec<u8> {
    let mut out = packet(PacketType::Reject);
    out.push(reason as u8);
    out
}

pub fn parse_reject(body: &[u8]) -> Option<RejectReason> {
    match body {
        [1] => Some(RejectReason::NotPaired),
        [2] => Some(RejectReason::NotPairing),
        [3] => Some(RejectReason::WrongCode),
        [4] => Some(RejectReason::Busy),
        _ => None,
    }
}

/// Encrypted messages from the 3DS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleMessage {
    Input {
        /// Send time on the 3DS clock in microseconds, echoed back to measure latency.
        stamp: u32,
        kind: ControllerKind,
        pad: PadState,
    },
    Bye,
}

/// Encrypted messages from the PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostMessage {
    Ack {
        /// `stamp` of the input being acknowledged.
        echo: u32,
        /// Sequence number of that input.
        seq: u32,
        /// How many inputs arrived so far. Together with `seq` this gives the packet loss.
        received: u32,
        /// Whether the virtual gamepad exists.
        pad_ready: bool,
    },
    Bye,
}

const INPUT: u8 = 1;
const ACK: u8 = 1;
const BYE: u8 = 2;

impl ConsoleMessage {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Input { stamp, kind, pad } => {
                let mut out = vec![INPUT];
                out.extend(stamp.to_le_bytes());
                out.push(kind.to_wire());
                out.extend(pad.buttons.to_le_bytes());
                for axis in [pad.lx, pad.ly, pad.rx, pad.ry] {
                    out.extend(axis.to_le_bytes());
                }
                out.extend([pad.l2, pad.r2]);
                out
            }
            Self::Bye => vec![BYE],
        }
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut r = Reader(bytes);
        let message = match r.u8()? {
            INPUT => Self::Input {
                stamp: r.u32()?,
                kind: ControllerKind::from_wire(r.u8()?)?,
                pad: PadState {
                    buttons: r.u16()?,
                    lx: r.u16()? as i16,
                    ly: r.u16()? as i16,
                    rx: r.u16()? as i16,
                    ry: r.u16()? as i16,
                    l2: r.u8()?,
                    r2: r.u8()?,
                },
            },
            BYE => Self::Bye,
            _ => return None,
        };
        r.0.is_empty().then_some(message)
    }
}

impl HostMessage {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Ack {
                echo,
                seq,
                received,
                pad_ready,
            } => {
                let mut out = vec![ACK];
                for value in [echo, seq, received] {
                    out.extend(value.to_le_bytes());
                }
                out.push(*pad_ready as u8);
                out
            }
            Self::Bye => vec![BYE],
        }
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut r = Reader(bytes);
        let message = match r.u8()? {
            ACK => Self::Ack {
                echo: r.u32()?,
                seq: r.u32()?,
                received: r.u32()?,
                pad_ready: r.u8()? != 0,
            },
            BYE => Self::Bye,
            _ => return None,
        };
        r.0.is_empty().then_some(message)
    }
}

pub(crate) struct Reader<'a>(pub &'a [u8]);

impl Reader<'_> {
    pub fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, tail) = self.0.split_first_chunk::<N>()?;
        self.0 = tail;
        Some(*head)
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.array::<1>().map(|b| b[0])
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_a_round_trip() {
        let input = ConsoleMessage::Input {
            stamp: 0xDEAD_BEEF,
            kind: ControllerKind::DualShock,
            pad: PadState {
                buttons: 0x5A5A,
                lx: -32767,
                ly: 32767,
                rx: -1,
                ry: 1,
                l2: 255,
                r2: 3,
            },
        };
        assert_eq!(ConsoleMessage::decode(&input.encode()), Some(input));
        assert_eq!(ConsoleMessage::decode(&[BYE]), Some(ConsoleMessage::Bye));

        let ack = HostMessage::Ack {
            echo: 1,
            seq: 2,
            received: 3,
            pad_ready: true,
        };
        assert_eq!(HostMessage::decode(&ack.encode()), Some(ack));
    }

    #[test]
    fn malformed_messages_are_refused() {
        let good = HostMessage::Ack {
            echo: 1,
            seq: 2,
            received: 3,
            pad_ready: true,
        }
        .encode();
        for len in 0..good.len() {
            assert_eq!(HostMessage::decode(&good[..len]), None);
        }
        let mut long = good;
        long.push(0);
        assert_eq!(HostMessage::decode(&long), None);
    }

    #[test]
    fn foreign_packets_are_ignored() {
        assert_eq!(parse(b""), None);
        assert_eq!(parse(b"GET / HTTP/1.1"), None);
        assert_eq!(parse(&[b'N', b'C', VERSION + 1, 1]), None);
        assert_eq!(parse(&[b'N', b'C', VERSION, 99]), None);
    }
}
