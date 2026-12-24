//! First contact: turns the short code shown on the 3DS into a strong shared key.
//!
//! SPAKE2 makes the six digits enough. Watching the exchange gives nothing to brute-force
//! offline, and each live guess uses up the code. The 3DS sends its proof only after the PC has
//! proved it knows the code.

use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use subtle::ConstantTimeEq;

use crate::wire::{self, PacketType, Reader};
use crate::{HostId, PairKey, random};

/// Longest PC name that is sent, in bytes.
pub const MAX_NAME: usize = 24;

const SPAKE_LEN: usize = 33;
const PC: &[u8] = b"nctrl pc";
const CONSOLE: &[u8] = b"nctrl 3ds";

/// A six digit code, without modulo bias worth caring about.
pub fn random_code() -> String {
    format!("{:06}", u64::from_le_bytes(random()) % 1_000_000)
}

struct Secrets {
    pc_proof: [u8; 32],
    console_proof: [u8; 32],
    key: PairKey,
}

impl Secrets {
    fn derive(shared: &[u8], start: &[u8], reply: &[u8]) -> Self {
        let mut transcript = Sha256::new();
        for part in [start, reply] {
            transcript.update((part.len() as u32).to_le_bytes());
            transcript.update(part);
        }
        let kdf = Hkdf::<Sha256>::new(Some(&transcript.finalize()), shared);
        let expand = |label: &[u8]| {
            let mut out = [0; 32];
            kdf.expand(label, &mut out).expect("valid length");
            out
        };
        Self {
            pc_proof: expand(b"nctrl v1 pc proof"),
            console_proof: expand(b"nctrl v1 console proof"),
            key: PairKey(expand(b"nctrl v1 pair key")),
        }
    }
}

/// The PC, before the 3DS has answered.
pub struct PairRequest {
    host_id: HostId,
    spake: Spake2<Ed25519Group>,
    start: Vec<u8>,
}

impl PairRequest {
    pub fn new(code: &str, pc_name: &str) -> Self {
        let (spake, message) = Spake2::<Ed25519Group>::start_a(
            &Password::new(code),
            &Identity::new(PC),
            &Identity::new(CONSOLE),
        );
        let host_id = random();
        let mut start = wire::packet(PacketType::PairStart);
        start.extend(host_id);
        start.extend(message);
        start.extend(clean_name(pc_name).as_bytes());
        Self {
            host_id,
            spake,
            start,
        }
    }

    /// Safe to resend until a reply arrives.
    pub fn packet(&self) -> &[u8] {
        &self.start
    }

    /// Consumes the request: one code allows one attempt.
    pub fn on_reply(self, body: &[u8]) -> Option<PairProof> {
        let shared = self.spake.finish(body).ok()?;
        let secrets = Secrets::derive(&shared, &self.start[wire::HEADER_LEN..], body);
        let mut confirm = wire::packet(PacketType::PairConfirm);
        confirm.extend(secrets.pc_proof);
        Some(PairProof {
            host_id: self.host_id,
            secrets,
            confirm,
        })
    }
}

/// The PC, waiting for the 3DS to prove it knew the code too.
pub struct PairProof {
    host_id: HostId,
    secrets: Secrets,
    confirm: Vec<u8>,
}

impl PairProof {
    /// Safe to resend until the final answer arrives.
    pub fn packet(&self) -> &[u8] {
        &self.confirm
    }

    pub fn on_done(&self, body: &[u8]) -> Option<(HostId, PairKey)> {
        bool::from(self.secrets.console_proof.ct_eq(body))
            .then(|| (self.host_id, self.secrets.key.clone()))
    }
}

/// The 3DS, waiting for the PC to prove it knows the code.
pub struct PairResponse {
    pub host_id: HostId,
    pub pc_name: String,
    start: Vec<u8>,
    reply: Vec<u8>,
    secrets: Secrets,
}

impl PairResponse {
    pub fn new(code: &str, start: &[u8]) -> Option<Self> {
        let mut r = Reader(start);
        let host_id = r.array()?;
        let message: [u8; SPAKE_LEN] = r.array()?;
        let pc_name = clean_name(std::str::from_utf8(r.0).ok()?);
        let (spake, ours) = Spake2::<Ed25519Group>::start_b(
            &Password::new(code),
            &Identity::new(PC),
            &Identity::new(CONSOLE),
        );
        let shared = spake.finish(&message).ok()?;
        let secrets = Secrets::derive(&shared, start, &ours);
        let mut reply = wire::packet(PacketType::PairReply);
        reply.extend(ours);
        Some(Self {
            host_id,
            pc_name,
            start: start.to_vec(),
            reply,
            secrets,
        })
    }

    /// Whether `start` is a resend of the packet this response answers.
    pub fn answers(&self, start: &[u8]) -> bool {
        self.start == start
    }

    pub fn packet(&self) -> &[u8] {
        &self.reply
    }

    /// Checks the PC's proof. `None` means the code was wrong and must not be used again.
    pub fn on_confirm(&self, body: &[u8]) -> Option<(Vec<u8>, PairKey)> {
        bool::from(self.secrets.pc_proof.ct_eq(body)).then(|| {
            let mut done = wire::packet(PacketType::PairDone);
            done.extend(self.secrets.console_proof);
            (done, self.secrets.key.clone())
        })
    }
}

/// Keeps names printable on the 3DS: its text console only knows ASCII.
fn clean_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(MAX_NAME)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(packet: &[u8]) -> &[u8] {
        wire::parse(packet).unwrap().1
    }

    #[test]
    fn the_right_code_gives_both_sides_the_same_key() {
        let request = PairRequest::new("012345", "my\u{1b}[2J pc è");
        let response = PairResponse::new("012345", body(request.packet())).unwrap();
        assert_eq!(response.pc_name, "my[2J pc ");
        let proof = request.on_reply(body(response.packet())).unwrap();
        let (done, console_key) = response.on_confirm(body(proof.packet())).unwrap();
        let (host_id, pc_key) = proof.on_done(body(&done)).unwrap();
        assert_eq!(host_id, response.host_id);
        assert!(pc_key == console_key);
    }

    #[test]
    fn the_wrong_code_is_refused_by_both_sides() {
        let request = PairRequest::new("000000", "pc");
        let response = PairResponse::new("000001", body(request.packet())).unwrap();
        let proof = request.on_reply(body(response.packet())).unwrap();
        assert!(response.on_confirm(body(proof.packet())).is_none());
        assert!(proof.on_done(&response.secrets.console_proof).is_none());
    }

    #[test]
    fn changing_the_name_in_transit_breaks_pairing() {
        let request = PairRequest::new("123456", "alice");
        let mut start = request.packet().to_vec();
        *start.last_mut().unwrap() = b'a';
        let response = PairResponse::new("123456", body(&start)).unwrap();
        let proof = request.on_reply(body(response.packet())).unwrap();
        assert!(response.on_confirm(body(proof.packet())).is_none());
    }

    #[test]
    fn garbage_does_not_panic() {
        assert!(PairResponse::new("123456", &[]).is_none());
        assert!(PairResponse::new("123456", &[0xFF; 60]).is_none());
        assert!(
            PairRequest::new("123456", "pc")
                .on_reply(&[1, 2, 3])
                .is_none()
        );
    }

    #[test]
    fn codes_have_six_digits() {
        for _ in 0..50 {
            let code = random_code();
            assert!(
                code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()),
                "{code}"
            );
        }
    }
}
