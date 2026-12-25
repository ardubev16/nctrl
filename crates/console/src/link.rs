//! The network side of the console: answers PCs, never contacts them first.

use std::collections::VecDeque;
use std::net::SocketAddr;

use nctrl_protocol::pairing::{PairResponse, random_code};
use nctrl_protocol::session::{Channel, Hello};
use nctrl_protocol::wire::{ConsoleMessage, HostMessage, PacketType, RejectReason, parse, reject};
use nctrl_protocol::{ControllerKind, HostId, MAX_PACKET, PadState};

use crate::settings::{PairedPc, Settings};

/// All times are in microseconds since the app started.
pub type Micros = u64;

const SECOND: Micros = 1_000_000;
/// A PC that has been silent for this long is gone.
const TIMEOUT: Micros = 2 * SECOND;
const PAIRING_WINDOW: Micros = 120 * SECOND;
/// The key exchange is slow on the 3DS; this keeps a flood of requests from freezing it.
const PAIR_START_INTERVAL: Micros = SECOND / 4;
/// Wrong codes allowed before pairing mode closes.
const MAX_WRONG_CODES: u8 = 5;
/// Round trips kept for the graph. The PC acknowledges about 16 to 20 inputs per second.
pub const HISTORY: usize = 242;

pub enum PairingState {
    Waiting {
        code: String,
        until: Micros,
        wrong_codes: u8,
    },
    Paired {
        name: String,
    },
    TooManyAttempts,
}

struct Session {
    channel: Channel,
    host_id: HostId,
    addr: SocketAddr,
    last_heard: Micros,
    stats: Stats,
    history: VecDeque<u32>,
}

/// Connection quality for the dashboard.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Smoothed round trip in microseconds.
    pub latency: Option<u32>,
    /// Slowest round trip of the last second or two.
    pub worst: u32,
    /// Percentage of inputs lost recently.
    pub loss: f32,
    pub pad_ready: bool,
    window_start: Micros,
    window_worst: u32,
    window_seq: u32,
    window_received: u32,
}

impl Stats {
    fn on_ack(&mut self, now: Micros, rtt: u32, seq: u32, received: u32, pad_ready: bool) {
        self.pad_ready = pad_ready;
        self.latency = Some(match self.latency {
            Some(old) => ((u64::from(old) * 7 + u64::from(rtt)) / 8) as u32,
            None => rtt,
        });
        self.window_worst = self.window_worst.max(rtt);
        self.worst = self.worst.max(rtt);
        if now.saturating_sub(self.window_start) >= SECOND {
            let sent = seq.wrapping_sub(self.window_seq);
            let arrived = received.wrapping_sub(self.window_received);
            self.loss = 100.0 * sent.saturating_sub(arrived) as f32 / sent.max(1) as f32;
            self.worst = self.window_worst;
            (self.window_start, self.window_worst) = (now, 0);
            (self.window_seq, self.window_received) = (seq, received);
        }
    }
}

struct Pairing {
    state: PairingState,
    response: Option<PairResponse>,
    last_start: Option<Micros>,
}

#[derive(Default)]
pub struct Link {
    active: Option<Session>,
    /// Said a valid hello but has not proved it is live yet: a hello can be a recording.
    pending: Option<Session>,
    /// Resent hellos get the same answer, or the two sides could end up with different keys.
    last_hello: Option<([u8; 32], Vec<u8>)>,
    pairing: Option<Pairing>,
    /// The last successful confirmation and its answer, in case the answer got lost.
    last_done: Option<(Vec<u8>, Vec<u8>)>,
}

/// What to do after a packet.
#[derive(Default)]
pub struct Outcome {
    pub reply: Option<Vec<u8>>,
    pub settings_changed: bool,
}

impl From<Vec<u8>> for Outcome {
    fn from(reply: Vec<u8>) -> Self {
        Self {
            reply: Some(reply),
            settings_changed: false,
        }
    }
}

impl Link {
    pub fn on_packet(
        &mut self,
        packet: &[u8],
        from: SocketAddr,
        now: Micros,
        settings: &mut Settings,
    ) -> Outcome {
        let Some((kind, body)) = parse(packet) else {
            return Outcome::default();
        };
        match kind {
            PacketType::Hello => self.on_hello(body, from, now, settings).unwrap_or_default(),
            PacketType::Data => {
                self.on_data(packet, from, now);
                Outcome::default()
            }
            PacketType::PairStart => self.on_pair_start(body, now),
            PacketType::PairConfirm => self.on_pair_confirm(body, now, settings),
            _ => Outcome::default(),
        }
    }

    fn on_hello(
        &mut self,
        body: &[u8],
        from: SocketAddr,
        now: Micros,
        settings: &Settings,
    ) -> Option<Outcome> {
        let hello = Hello::parse(body)?;
        let known = settings.pcs.iter().find(|pc| pc.host_id() == hello.host_id);
        let Some((reply, channel)) = known.and_then(|pc| hello.accept(&pc.key())) else {
            return Some(reject(RejectReason::NotPaired).into());
        };
        if self
            .active
            .as_ref()
            .is_some_and(|s| s.host_id != hello.host_id)
        {
            return Some(reject(RejectReason::Busy).into());
        }
        if let Some((nonce, reply)) = &self.last_hello
            && *nonce == hello.nonce
        {
            return Some(reply.clone().into());
        }
        self.last_hello = Some((hello.nonce, reply.clone()));
        self.pending = Some(Session {
            channel,
            host_id: hello.host_id,
            addr: from,
            last_heard: now,
            stats: Stats {
                window_start: now,
                ..Stats::default()
            },
            history: VecDeque::with_capacity(HISTORY),
        });
        Some(reply.into())
    }

    fn on_data(&mut self, packet: &[u8], from: SocketAddr, now: Micros) {
        if let Some(session) = &mut self.pending
            && let Some(message) = session.channel.open(packet)
        {
            self.active = self.pending.take();
            self.on_message(&message, from, now);
        } else if let Some(session) = &mut self.active
            && let Some(message) = session.channel.open(packet)
        {
            self.on_message(&message, from, now);
        }
    }

    fn on_message(&mut self, message: &[u8], from: SocketAddr, now: Micros) {
        let Some(session) = &mut self.active else {
            return;
        };
        session.addr = from;
        session.last_heard = now;
        match HostMessage::decode(message) {
            Some(HostMessage::Ack {
                echo,
                seq,
                received,
                pad_ready,
            }) => {
                // The very first message arrives before any input was sent.
                if seq > 0 {
                    let rtt = (now as u32).wrapping_sub(echo);
                    session.stats.on_ack(now, rtt, seq, received, pad_ready);
                    if session.history.len() == HISTORY {
                        session.history.pop_front();
                    }
                    session.history.push_back(rtt);
                }
            }
            Some(HostMessage::Bye) => self.active = None,
            None => {}
        }
    }

    fn on_pair_start(&mut self, body: &[u8], now: Micros) -> Outcome {
        let Some(pairing) = &mut self.pairing else {
            return reject(RejectReason::NotPairing).into();
        };
        let PairingState::Waiting { code, .. } = &pairing.state else {
            return reject(RejectReason::NotPairing).into();
        };
        if let Some(response) = &pairing.response
            && response.answers(body)
        {
            return response.packet().to_vec().into();
        }
        if pairing
            .last_start
            .is_some_and(|last| now.saturating_sub(last) < PAIR_START_INTERVAL)
        {
            return Outcome::default();
        }
        pairing.last_start = Some(now);
        let Some(response) = PairResponse::new(code, body) else {
            return Outcome::default();
        };
        let reply = response.packet().to_vec();
        pairing.response = Some(response);
        reply.into()
    }

    fn on_pair_confirm(&mut self, body: &[u8], now: Micros, settings: &mut Settings) -> Outcome {
        if let Some((confirm, done)) = &self.last_done
            && confirm == body
        {
            return done.clone().into();
        }
        let Some(pairing) = &mut self.pairing else {
            return reject(RejectReason::NotPairing).into();
        };
        // Taking the response makes sure it can be tested against one guess only.
        let Some(response) = pairing.response.take() else {
            return Outcome::default();
        };
        let PairingState::Waiting { wrong_codes, .. } = &pairing.state else {
            return Outcome::default();
        };
        if let Some((done, key)) = response.on_confirm(body) {
            pairing.state = PairingState::Paired {
                name: response.pc_name.clone(),
            };
            settings.add_pc(PairedPc::new(response.pc_name, response.host_id, key));
            self.last_done = Some((body.to_vec(), done.clone()));
            return Outcome {
                reply: Some(done),
                settings_changed: true,
            };
        }
        let wrong_codes = wrong_codes + 1;
        pairing.state = if wrong_codes >= MAX_WRONG_CODES {
            PairingState::TooManyAttempts
        } else {
            PairingState::Waiting {
                code: random_code(),
                until: now + PAIRING_WINDOW,
                wrong_codes,
            }
        };
        reject(RejectReason::WrongCode).into()
    }

    pub fn start_pairing(&mut self, now: Micros) {
        let state = PairingState::Waiting {
            code: random_code(),
            until: now + PAIRING_WINDOW,
            wrong_codes: 0,
        };
        self.pairing = Some(Pairing {
            state,
            response: None,
            last_start: None,
        });
    }

    pub fn stop_pairing(&mut self) {
        self.pairing = None;
    }

    pub fn pairing(&self) -> Option<&PairingState> {
        self.pairing.as_ref().map(|p| &p.state)
    }

    /// Drops whatever has timed out.
    pub fn tick(&mut self, now: Micros) {
        let expired = |s: &Session| now.saturating_sub(s.last_heard) > TIMEOUT;
        if self.active.as_ref().is_some_and(expired) {
            self.active = None;
        }
        if self.pending.as_ref().is_some_and(expired) {
            self.pending = None;
        }
        if let Some(Pairing {
            state: PairingState::Waiting { until, .. },
            ..
        }) = &self.pairing
            && now > *until
        {
            self.pairing = None;
        }
    }

    pub fn connected_to(&self) -> Option<HostId> {
        self.active.as_ref().map(|s| s.host_id)
    }

    pub fn stats(&self) -> Option<Stats> {
        self.active.as_ref().map(|s| s.stats)
    }

    /// Recent round trips in microseconds, oldest first. Empty without a connection.
    pub fn history(&self) -> &VecDeque<u32> {
        static NONE: VecDeque<u32> = VecDeque::new();
        self.active.as_ref().map_or(&NONE, |s| &s.history)
    }

    pub fn input(
        &mut self,
        kind: ControllerKind,
        pad: PadState,
        now: Micros,
    ) -> Option<(Vec<u8>, SocketAddr)> {
        let message = ConsoleMessage::Input {
            stamp: now as u32,
            kind,
            pad,
        };
        self.send(&message)
    }

    /// Ends the session and returns the goodbye to send.
    pub fn disconnect(&mut self) -> Option<(Vec<u8>, SocketAddr)> {
        let goodbye = self.send(&ConsoleMessage::Bye);
        self.active = None;
        self.pending = None;
        goodbye
    }

    fn send(&mut self, message: &ConsoleMessage) -> Option<(Vec<u8>, SocketAddr)> {
        let session = self.active.as_mut()?;
        let packet = session.channel.seal(&message.encode());
        debug_assert!(packet.len() <= MAX_PACKET);
        Some((packet, session.addr))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nctrl_protocol::pairing::PairRequest;
    use nctrl_protocol::session::Connector;
    use nctrl_protocol::wire::parse_reject;

    fn addr() -> SocketAddr {
        "192.168.1.2:4000".parse().unwrap()
    }

    fn rejection(outcome: &Outcome) -> Option<RejectReason> {
        parse_reject(parse(outcome.reply.as_ref()?)?.1)
    }

    fn paired() -> (Settings, PairedPc) {
        let pc = PairedPc::new("pc".into(), [1; 8], nctrl_protocol::PairKey([9; 32]));
        (
            Settings {
                pcs: vec![pc.clone()],
                ..Settings::default()
            },
            pc,
        )
    }

    fn say_hello(link: &mut Link, settings: &mut Settings, pc: &PairedPc) -> Channel {
        let connector = Connector::new(pc.host_id(), pc.key());
        let reply = link
            .on_packet(&connector.hello(), addr(), 0, settings)
            .reply
            .unwrap();
        connector.on_reply(parse(&reply).unwrap().1).unwrap()
    }

    fn ack(seq: u32) -> Vec<u8> {
        HostMessage::Ack {
            echo: 0,
            seq,
            received: seq,
            pad_ready: true,
        }
        .encode()
    }

    #[test]
    fn a_hello_alone_does_not_take_over_the_session() {
        let (mut settings, pc) = paired();
        let mut link = Link::default();
        let mut first = say_hello(&mut link, &mut settings, &pc);
        assert_eq!(link.connected_to(), None);
        link.on_packet(&first.seal(&ack(0)), addr(), 0, &mut settings);
        assert_eq!(link.connected_to(), Some(pc.host_id()));

        // A replayed hello opens a second, pending session; the first one keeps working.
        say_hello(&mut link, &mut settings, &pc);
        link.on_packet(&first.seal(&ack(1)), addr(), 5_000, &mut settings);
        assert_eq!(link.stats().unwrap().latency, Some(5_000));
    }

    #[test]
    fn the_graph_keeps_the_newest_round_trips() {
        let (mut settings, pc) = paired();
        let mut link = Link::default();
        let mut channel = say_hello(&mut link, &mut settings, &pc);
        for i in 1..=HISTORY as u32 + 1 {
            link.on_packet(&channel.seal(&ack(i)), addr(), i.into(), &mut settings);
        }
        assert_eq!(link.history().len(), HISTORY);
        assert_eq!(link.history().front(), Some(&2));
        assert_eq!(link.history().back(), Some(&(HISTORY as u32 + 1)));
    }

    #[test]
    fn a_resent_hello_gets_the_same_reply() {
        let (mut settings, pc) = paired();
        let mut link = Link::default();
        let hello = Connector::new(pc.host_id(), pc.key()).hello();
        let first = link.on_packet(&hello, addr(), 0, &mut settings).reply;
        assert_eq!(
            link.on_packet(&hello, addr(), 9, &mut settings).reply,
            first
        );
    }

    #[test]
    fn strangers_and_second_pcs_are_turned_away() {
        let (mut settings, pc) = paired();
        let mut link = Link::default();
        let stranger = Connector::new([1; 8], nctrl_protocol::PairKey([0; 32])).hello();
        let outcome = link.on_packet(&stranger, addr(), 0, &mut settings);
        assert_eq!(rejection(&outcome), Some(RejectReason::NotPaired));

        let mut channel = say_hello(&mut link, &mut settings, &pc);
        link.on_packet(&channel.seal(&ack(0)), addr(), 0, &mut settings);
        let other = PairedPc::new("b".into(), [2; 8], nctrl_protocol::PairKey([3; 32]));
        settings.add_pc(other.clone());
        let hello = Connector::new(other.host_id(), other.key()).hello();
        let outcome = link.on_packet(&hello, addr(), 0, &mut settings);
        assert_eq!(rejection(&outcome), Some(RejectReason::Busy));
    }

    #[test]
    fn a_silent_pc_times_out() {
        let (mut settings, pc) = paired();
        let mut link = Link::default();
        let mut channel = say_hello(&mut link, &mut settings, &pc);
        link.on_packet(&channel.seal(&ack(0)), addr(), 0, &mut settings);
        link.tick(TIMEOUT);
        assert!(link.connected_to().is_some());
        link.tick(TIMEOUT + 1);
        assert!(link.connected_to().is_none());
    }

    #[test]
    fn pairing_needs_pairing_mode() {
        let mut link = Link::default();
        let request = PairRequest::new("123456", "pc");
        let outcome = link.on_packet(request.packet(), addr(), 0, &mut Settings::default());
        assert_eq!(rejection(&outcome), Some(RejectReason::NotPairing));
    }

    fn code(link: &Link) -> String {
        match link.pairing() {
            Some(PairingState::Waiting { code, .. }) => code.clone(),
            _ => panic!("not waiting"),
        }
    }

    fn attempt(link: &mut Link, settings: &mut Settings, code: &str, now: Micros) -> Outcome {
        let request = PairRequest::new(code, "pc");
        let reply = link
            .on_packet(request.packet(), addr(), now, settings)
            .reply
            .unwrap();
        let resent = link
            .on_packet(request.packet(), addr(), now, settings)
            .reply
            .unwrap();
        assert_eq!(reply, resent);
        let proof = request.on_reply(parse(&reply).unwrap().1).unwrap();
        let outcome = link.on_packet(proof.packet(), addr(), now, settings);
        // A lost answer can be asked for again.
        if outcome.settings_changed {
            let again = link.on_packet(proof.packet(), addr(), now, settings);
            assert_eq!(again.reply, outcome.reply);
            assert!(!again.settings_changed);
        }
        outcome
    }

    #[test]
    fn every_wrong_code_changes_the_code_until_pairing_closes() {
        let mut settings = Settings::default();
        let mut link = Link::default();
        link.start_pairing(0);
        for i in 1..=u64::from(MAX_WRONG_CODES) {
            let before = code(&link);
            let outcome = attempt(&mut link, &mut settings, "nope", i * SECOND);
            assert_eq!(rejection(&outcome), Some(RejectReason::WrongCode));
            if i < u64::from(MAX_WRONG_CODES) {
                assert_ne!(code(&link), before);
            }
        }
        assert!(matches!(
            link.pairing(),
            Some(PairingState::TooManyAttempts)
        ));
        assert!(settings.pcs.is_empty());
    }

    #[test]
    fn the_right_code_pairs() {
        let mut settings = Settings::default();
        let mut link = Link::default();
        link.start_pairing(0);
        let code = code(&link);
        assert!(attempt(&mut link, &mut settings, &code, SECOND).settings_changed);
        assert_eq!(settings.pcs.len(), 1);
    }

    #[test]
    fn pairing_mode_expires() {
        let mut link = Link::default();
        link.start_pairing(0);
        link.tick(PAIRING_WINDOW + 1);
        assert!(link.pairing().is_none());
    }

    #[test]
    fn loss_is_measured_from_gaps() {
        let mut stats = Stats::default();
        stats.on_ack(SECOND, 2000, 60, 45, true);
        assert_eq!(stats.loss, 25.0);
        stats.on_ack(2 * SECOND, 4000, 120, 105, true);
        assert_eq!(stats.loss, 0.0);
        assert_eq!(stats.worst, 4000);
    }
}
