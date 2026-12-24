//! The PC's half of the conversation, without any I/O.

use std::time::Duration;

use nctrl_protocol::session::{Channel, Connector};
use nctrl_protocol::wire::{self, ConsoleMessage, HostMessage, PacketType, RejectReason, parse};
use nctrl_protocol::{ControllerKind, HostId, PadState, PairKey};

/// Time since the client started.
pub type Time = Duration;

/// Release every button after this much silence, so nothing stays pressed.
pub const FAILSAFE: Duration = Duration::from_millis(200);
/// Give up on the session and start a new one.
const SESSION_TIMEOUT: Duration = Duration::from_secs(2);
const HELLO_INTERVAL: Duration = Duration::from_millis(500);
/// Acks are only for the dashboard, so they need not match every input.
const ACK_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Connected,
    Pad(ControllerKind, PadState),
    /// Nothing arrived for a while: let go of everything.
    Release,
    /// The connection dropped; the client keeps trying.
    Lost,
    /// The app on the 3DS was closed.
    Closed,
    Rejected(RejectReason),
}

enum State {
    Connecting {
        connector: Connector,
        last_hello: Option<Time>,
    },
    Connected(Session),
}

struct Session {
    channel: Channel,
    received: u32,
    last_heard: Time,
    last_ack: Time,
    released: bool,
}

pub struct Client {
    host_id: HostId,
    key: PairKey,
    state: State,
    /// Told to the 3DS so its dashboard can show it.
    pub pad_ready: bool,
}

impl Client {
    pub fn new(host_id: HostId, key: PairKey) -> Self {
        let state = Self::connecting(host_id, &key);
        Self {
            host_id,
            key,
            state,
            pad_ready: false,
        }
    }

    fn connecting(host_id: HostId, key: &PairKey) -> State {
        State::Connecting {
            connector: Connector::new(host_id, key.clone()),
            last_hello: None,
        }
    }

    /// Handles one datagram. Returns what happened and an answer to send, if any.
    pub fn on_packet(&mut self, packet: &[u8], now: Time) -> (Option<Event>, Option<Vec<u8>>) {
        let Some((kind, body)) = parse(packet) else {
            return (None, None);
        };
        match (&mut self.state, kind) {
            (State::Connecting { connector, .. }, PacketType::HelloReply) => {
                let Some(mut channel) = connector.on_reply(body) else {
                    return (None, None);
                };
                let first = ack(&mut channel, 0, 0, self.pad_ready);
                self.state = State::Connected(Session {
                    channel,
                    received: 0,
                    last_heard: now,
                    last_ack: now,
                    released: true,
                });
                (Some(Event::Connected), Some(first))
            }
            (State::Connecting { .. }, PacketType::Reject) => {
                (wire::parse_reject(body).map(Event::Rejected), None)
            }
            (State::Connected(_), PacketType::Data) => self.on_data(packet, now),
            _ => (None, None),
        }
    }

    fn on_data(&mut self, packet: &[u8], now: Time) -> (Option<Event>, Option<Vec<u8>>) {
        let State::Connected(session) = &mut self.state else {
            return (None, None);
        };
        let Some(message) = session.channel.open(packet) else {
            return (None, None);
        };
        session.last_heard = now;
        match ConsoleMessage::decode(&message) {
            Some(ConsoleMessage::Input { stamp, kind, pad }) => {
                session.received = session.received.wrapping_add(1);
                session.released = false;
                let is_due = session.received == 1 || now - session.last_ack >= ACK_INTERVAL;
                let reply = is_due.then(|| {
                    session.last_ack = now;
                    ack(
                        &mut session.channel,
                        stamp,
                        session.received,
                        self.pad_ready,
                    )
                });
                (Some(Event::Pad(kind, pad)), reply)
            }
            Some(ConsoleMessage::Bye) => {
                self.state = Self::connecting(self.host_id, &self.key);
                (Some(Event::Closed), None)
            }
            None => (None, None),
        }
    }

    /// Call often, at least every 50 ms. Handles timeouts and connection attempts.
    pub fn tick(&mut self, now: Time) -> (Option<Event>, Option<Vec<u8>>) {
        match &mut self.state {
            State::Connecting {
                connector,
                last_hello,
            } => {
                if last_hello.is_some_and(|last| now - last < HELLO_INTERVAL) {
                    return (None, None);
                }
                *last_hello = Some(now);
                (None, Some(connector.hello()))
            }
            State::Connected(session) => {
                let silence = now - session.last_heard;
                if silence >= SESSION_TIMEOUT {
                    self.state = Self::connecting(self.host_id, &self.key);
                    return (Some(Event::Lost), None);
                }
                if silence >= FAILSAFE && !session.released {
                    session.released = true;
                    return (Some(Event::Release), None);
                }
                // The first ack is what opens the session on the 3DS, so it must not get lost.
                if session.received == 0 && now - session.last_ack >= ACK_INTERVAL {
                    session.last_ack = now;
                    return (None, Some(ack(&mut session.channel, 0, 0, self.pad_ready)));
                }
                (None, None)
            }
        }
    }

    /// The goodbye to send before quitting.
    pub fn disconnect(&mut self) -> Option<Vec<u8>> {
        match &mut self.state {
            State::Connected(session) => Some(session.channel.seal(&HostMessage::Bye.encode())),
            State::Connecting { .. } => None,
        }
    }
}

fn ack(channel: &mut Channel, echo: u32, received: u32, pad_ready: bool) -> Vec<u8> {
    let seq = channel.last_received() as u32;
    channel.seal(
        &HostMessage::Ack {
            echo,
            seq,
            received,
            pad_ready,
        }
        .encode(),
    )
}
