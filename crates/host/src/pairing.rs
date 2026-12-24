//! Pairing over an already connected socket.

use std::io::ErrorKind;
use std::net::UdpSocket;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use nctrl_protocol::pairing::PairRequest;
use nctrl_protocol::wire::{PacketType, RejectReason, parse, parse_reject};
use nctrl_protocol::{HostId, MAX_PACKET, PairKey};

const RESEND: Duration = Duration::from_millis(500);
const GIVE_UP: Duration = Duration::from_secs(8);

pub fn pair(socket: &UdpSocket, code: &str, pc_name: &str) -> Result<(HostId, PairKey)> {
    let request = PairRequest::new(code, pc_name);
    let packet = request.packet().to_vec();
    let reply = exchange(socket, &packet, PacketType::PairReply)?;
    let proof = request
        .on_reply(&reply)
        .context("the 3DS sent an invalid answer")?;
    let done = exchange(socket, proof.packet(), PacketType::PairDone)?;
    proof
        .on_done(&done)
        .context("the 3DS could not prove it knows the code; do not trust it")
}

/// Sends a packet until the wanted answer arrives, and returns its body.
fn exchange(socket: &UdpSocket, packet: &[u8], wanted: PacketType) -> Result<Vec<u8>> {
    let started = Instant::now();
    let mut buffer = [0; MAX_PACKET];
    while started.elapsed() < GIVE_UP {
        // "Connection refused" only means the app is not open yet.
        let _ = socket.send(packet);
        let sent = Instant::now();
        while let Some(left) = RESEND.checked_sub(sent.elapsed()).filter(|d| !d.is_zero()) {
            socket.set_read_timeout(Some(left))?;
            let received = match socket.recv(&mut buffer) {
                Ok(len) => &buffer[..len],
                Err(e) if e.kind() == ErrorKind::ConnectionRefused => {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e).context("could not read from the network"),
            };
            match parse(received) {
                Some((kind, body)) if kind == wanted => return Ok(body.to_vec()),
                Some((PacketType::Reject, body)) => match parse_reject(body) {
                    Some(RejectReason::WrongCode) => {
                        bail!("wrong code: the 3DS now shows a new one, so run this again")
                    }
                    _ => bail!("the 3DS is not in pairing mode: tap PCs, then \"Pair a new PC\""),
                },
                _ => {}
            }
        }
    }
    bail!("no answer: check the IP address and that nctrl is open on the 3DS")
}
