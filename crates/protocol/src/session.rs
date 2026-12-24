//! Authenticated handshake and encrypted channel between two paired devices.
//!
//! Both sides contribute a random nonce, so every session gets fresh keys and recorded packets
//! are useless later. There is no ephemeral key exchange: someone who steals a [`PairKey`] can
//! decrypt sessions they recorded earlier.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::wire::{self, PacketType, Reader};
use crate::{HostId, PairKey, random};

type NonceBytes = [u8; 32];

fn tag(key: &PairKey, label: &[u8], parts: &[&[u8]]) -> Hmac<Sha256> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&key.0).expect("any key length works");
    mac.update(label);
    for part in parts {
        mac.update(part);
    }
    mac
}

const HELLO_LABEL: &[u8] = b"nctrl v1 hello";
const REPLY_LABEL: &[u8] = b"nctrl v1 hello reply";

/// The PC's half of the handshake.
pub struct Connector {
    host_id: HostId,
    key: PairKey,
    nonce: NonceBytes,
}

impl Connector {
    pub fn new(host_id: HostId, key: PairKey) -> Self {
        Self {
            host_id,
            key,
            nonce: random(),
        }
    }

    /// The packet that opens the conversation. Safe to resend until a reply arrives.
    pub fn hello(&self) -> Vec<u8> {
        let mut out = wire::packet(PacketType::Hello);
        out.extend(self.host_id);
        out.extend(self.nonce);
        let mac = tag(&self.key, HELLO_LABEL, &[&self.host_id, &self.nonce]);
        out.extend(mac.finalize().into_bytes());
        out
    }

    /// Checks that a reply answers this very hello, and opens the channel.
    pub fn on_reply(&self, body: &[u8]) -> Option<Channel> {
        let mut r = Reader(body);
        let theirs: NonceBytes = r.array()?;
        tag(
            &self.key,
            REPLY_LABEL,
            &[&self.host_id, &self.nonce, &theirs],
        )
        .verify_slice(r.0)
        .ok()?;
        Some(Channel::new(&self.key, &self.nonce, &theirs, Side::Host))
    }
}

/// A hello as received by the 3DS, not verified yet.
pub struct Hello {
    pub host_id: HostId,
    pub nonce: NonceBytes,
    mac: [u8; 32],
}

impl Hello {
    pub fn parse(body: &[u8]) -> Option<Self> {
        let mut r = Reader(body);
        let hello = Self {
            host_id: r.array()?,
            nonce: r.array()?,
            mac: r.array()?,
        };
        r.0.is_empty().then_some(hello)
    }

    /// Verifies the sender knows `key`; returns the reply packet and the new channel.
    pub fn accept(&self, key: &PairKey) -> Option<(Vec<u8>, Channel)> {
        tag(key, HELLO_LABEL, &[&self.host_id, &self.nonce])
            .verify_slice(&self.mac)
            .ok()?;
        let ours: NonceBytes = random();
        let mut reply = wire::packet(PacketType::HelloReply);
        reply.extend(ours);
        let mac = tag(key, REPLY_LABEL, &[&self.host_id, &self.nonce, &ours]);
        reply.extend(mac.finalize().into_bytes());
        Some((reply, Channel::new(key, &self.nonce, &ours, Side::Console)))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Host,
    Console,
}

/// An encrypted, replay-proof pipe for datagrams.
pub struct Channel {
    id: u32,
    seal: ChaCha20Poly1305,
    open: ChaCha20Poly1305,
    sent: u64,
    last_received: u64,
}

const DATA_PREFIX: usize = wire::HEADER_LEN + 4 + 8;

impl Channel {
    fn new(key: &PairKey, host: &NonceBytes, console: &NonceBytes, side: Side) -> Self {
        let salt = [host.as_slice(), console.as_slice()].concat();
        let kdf = Hkdf::<Sha256>::new(Some(&salt), &key.0);
        let mut from_host = Key::default();
        let mut from_console = Key::default();
        let mut id = [0; 4];
        kdf.expand(b"nctrl v1 host to console", &mut from_host)
            .expect("valid length");
        kdf.expand(b"nctrl v1 console to host", &mut from_console)
            .expect("valid length");
        kdf.expand(b"nctrl v1 session id", &mut id)
            .expect("valid length");
        let (seal, open) = match side {
            Side::Host => (from_host, from_console),
            Side::Console => (from_console, from_host),
        };
        Self {
            id: u32::from_le_bytes(id),
            seal: ChaCha20Poly1305::new(&seal),
            open: ChaCha20Poly1305::new(&open),
            sent: 0,
            last_received: 0,
        }
    }

    pub fn seal(&mut self, message: &[u8]) -> Vec<u8> {
        self.sent += 1;
        let mut out = wire::packet(PacketType::Data);
        out.extend(self.id.to_le_bytes());
        out.extend(self.sent.to_le_bytes());
        let sealed = self
            .seal
            .encrypt(
                &nonce(self.sent),
                Payload {
                    msg: message,
                    aad: &out,
                },
            )
            .expect("message is far below the cipher's limit");
        out.extend(sealed);
        out
    }

    /// Decrypts a whole data packet. Forged, replayed and out-of-order packets give `None`.
    pub fn open(&mut self, packet: &[u8]) -> Option<Vec<u8>> {
        let (prefix, sealed) = packet.split_at_checked(DATA_PREFIX)?;
        let mut r = Reader(&prefix[wire::HEADER_LEN..]);
        let (id, seq) = (r.u32()?, r.u64()?);
        if id != self.id || seq <= self.last_received {
            return None;
        }
        let message = self
            .open
            .decrypt(
                &nonce(seq),
                Payload {
                    msg: sealed,
                    aad: prefix,
                },
            )
            .ok()?;
        self.last_received = seq;
        Some(message)
    }

    /// Sequence number of the newest packet accepted so far.
    pub fn last_received(&self) -> u64 {
        self.last_received
    }
}

fn nonce(seq: u64) -> Nonce {
    let mut bytes = [0; 12];
    bytes[4..].copy_from_slice(&seq.to_le_bytes());
    bytes.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: HostId = [7; 8];

    fn key(byte: u8) -> PairKey {
        PairKey([byte; 32])
    }

    fn body(packet: &[u8]) -> &[u8] {
        wire::parse(packet).unwrap().1
    }

    fn connect() -> (Channel, Channel) {
        let connector = Connector::new(ID, key(1));
        let (reply, console) = Hello::parse(body(&connector.hello()))
            .unwrap()
            .accept(&key(1))
            .unwrap();
        (connector.on_reply(body(&reply)).unwrap(), console)
    }

    #[test]
    fn both_directions_work() {
        let (mut host, mut console) = connect();
        assert_eq!(console.open(&host.seal(b"ping")).unwrap(), b"ping");
        assert_eq!(host.open(&console.seal(b"pong")).unwrap(), b"pong");
    }

    #[test]
    fn a_stranger_cannot_connect_or_impersonate_the_console() {
        let connector = Connector::new(ID, key(1));
        let hello = connector.hello();
        assert!(
            Hello::parse(body(&hello))
                .unwrap()
                .accept(&key(2))
                .is_none()
        );

        let imposter = Connector::new(ID, key(2));
        let (reply, _) = Hello::parse(body(&imposter.hello()))
            .unwrap()
            .accept(&key(2))
            .unwrap();
        assert!(connector.on_reply(body(&reply)).is_none());
    }

    #[test]
    fn a_recorded_reply_does_not_answer_a_new_hello() {
        let first = Connector::new(ID, key(1));
        let (reply, _) = Hello::parse(body(&first.hello()))
            .unwrap()
            .accept(&key(1))
            .unwrap();
        assert!(Connector::new(ID, key(1)).on_reply(body(&reply)).is_none());
    }

    #[test]
    fn replayed_reordered_and_tampered_packets_are_dropped() {
        let (mut host, mut console) = connect();
        let first = console.seal(b"1");
        let second = console.seal(b"2");
        assert!(host.open(&second).is_some());
        assert!(host.open(&second).is_none(), "replay");
        assert!(host.open(&first).is_none(), "out of order");

        let good = console.seal(b"3");
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 1;
            // The first bytes are the header, which the caller checks before getting here.
            if i >= wire::HEADER_LEN {
                assert!(host.open(&bad).is_none(), "byte {i}");
            }
        }
        assert!(host.open(&good).is_some());
    }

    #[test]
    fn packets_cannot_be_reflected_or_moved_between_sessions() {
        let (mut host, mut console) = connect();
        let packet = host.seal(b"x");
        assert!(host.open(&packet).is_none());
        let (_, mut other) = connect();
        assert!(other.open(&packet).is_none());
        assert!(console.open(&packet).is_some());
    }
}
