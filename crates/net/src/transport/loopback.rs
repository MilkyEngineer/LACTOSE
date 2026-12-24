//! The loopback: a server's end and its clients inside one process.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use lactose_core::Result;
use lactose_net_host::Handshake;
use lactose_net_host::transport::{
    ConnectionId, Datagram, DisconnectReason, LinkStats, PlayerKey, Refusal, Transport,
    TransportEvent,
};

use super::seats::Seats;
use super::{Wait, check_payload, count_received, count_sent, no_connection, player_key};

/// The client's name for its one connection.
const THE_SERVER: ConnectionId = ConnectionId(1);

/// The statistics of a new connection: a loopback's round trip is zero.
const NEW: LinkStats = LinkStats {
    rtt: Some(Duration::ZERO),
    loss_permille: None,
    datagrams_sent: 0,
    datagrams_received: 0,
    bytes_sent: 0,
    bytes_received: 0,
};

/// What a loopback server is built with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LoopbackConfig {
    /// The handshake a dial must present, or it is refused with `Refusal::Mismatch`.
    pub handshake: Handshake,
    /// The most keys that hold a connection at once, counted as
    /// [`UdpServerConfig::connections`](super::UdpServerConfig::connections) counts them:
    /// two live connections of one key count as one, a third is refused with
    /// `Refusal::Full`, and so is a dial whose key no live connection has when the live
    /// connections have this many keys.
    pub connections: usize,
}

/// What travels one way of a connection, in the order it was put there.
enum Crossing {
    /// The dial is accepted: the first of a client's.
    Accepted,
    /// The dial is over, for this reason: the one a client is sent.
    DialOver(DisconnectReason),
    Data(Vec<u8>),
    /// The end that sent it closed the connection: the last.
    Closed,
}

/// One direction of a connection: put into by one end and taken whole by the other.
#[derive(Default)]
struct Lane(Mutex<Vec<Crossing>>);

impl Lane {
    fn put(&self, crossing: Crossing) {
        lock(&self.0).push(crossing);
    }

    fn take(&self) -> Vec<Crossing> {
        std::mem::take(&mut lock(&self.0))
    }
}

/// Nothing here panics while it holds a lock, and what is behind one is whole between two
/// calls, so a panic elsewhere on a thread that holds an end does not reach its peer.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A connection, shared by its two ends.
#[derive(Default)]
struct Wire {
    up: Lane,
    down: Lane,
}

/// A dial the server's end has not answered.
struct Dial {
    handshake: Handshake,
    key: PlayerKey,
    wire: Arc<Wire>,
}

/// The dials since the server's last `poll`, or `None` once the server's end is dropped.
type Dials = Mutex<Option<Vec<Dial>>>;

/// The server's end of a loopback: connections to the clients its [`LoopbackDialer`]
/// made, inside one process, with no socket and no handshake's datagrams. Every datagram
/// arrives once, whole, in the order sent, at the first `poll` of the receiving end after
/// the `send`; a close arrives the same way, behind every datagram sent before it, from
/// either end. It has no timeout and reports a round trip of zero.
///
/// The order of one `poll` is fixed: the connections its owner closed since the last, in
/// the order closed; the dials made since the last, in the order they were made, each
/// given the next connection ID; then the connections in ascending ID order, each one's
/// datagrams in the order sent and its close last. So a run over it is a function of the
/// calls made, and no map of it is iterated in an order of its hasher.
pub struct LoopbackServer {
    config: LoopbackConfig,
    dials: Arc<Dials>,
    connections: BTreeMap<ConnectionId, Connection>,
    seats: Seats<()>,
    /// What its owner closed and no poll has yielded.
    ended: Vec<ConnectionId>,
    last: u32,
}

struct Connection {
    wire: Arc<Wire>,
    key: PlayerKey,
    stats: LinkStats,
}

impl LoopbackServer {
    /// A server's end and the dialer that connects clients to it.
    #[must_use]
    pub fn new(config: LoopbackConfig) -> (Self, LoopbackDialer) {
        let dials = Arc::new(Mutex::new(Some(Vec::new())));
        let server = Self {
            config,
            dials: Arc::clone(&dials),
            connections: BTreeMap::new(),
            seats: Seats::new(),
            ended: Vec::new(),
            last: 0,
        };
        (server, LoopbackDialer { dials })
    }

    /// Why `dial` is refused, by the first check that decides, or `None`.
    fn refuses(&self, dial: &Dial) -> Option<Refusal> {
        match dial.handshake.check(self.config.handshake) {
            Err(mismatch) => Some(Refusal::Mismatch(mismatch)),
            Ok(()) => self.seats.refuses(dial.key, (), self.config.connections, usize::MAX),
        }
    }

    fn forget(&mut self, connection: ConnectionId) -> Option<Connection> {
        let ended = self.connections.remove(&connection)?;
        self.seats.remove(ended.key, connection);
        Some(ended)
    }
}

impl Transport for LoopbackServer {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        check_payload(payload)?;
        let connection = self.connections.get_mut(&to).ok_or_else(no_connection)?;
        connection.wire.down.put(Crossing::Data(payload.to_vec()));
        count_sent(&mut connection.stats, payload);
        Ok(())
    }

    fn poll(&mut self, _now: Instant, events: &mut Vec<TransportEvent>) {
        for connection in self.ended.drain(..) {
            let reason = DisconnectReason::Local;
            events.push(TransportEvent::Disconnected { connection, reason });
        }
        let dials = lock(&self.dials).as_mut().map(std::mem::take).unwrap_or_default();
        for dial in dials {
            if let Some(refusal) = self.refuses(&dial) {
                let reason = DisconnectReason::Refused(refusal);
                dial.wire.down.put(Crossing::DialOver(reason));
                continue;
            }
            self.last += 1;
            let id = ConnectionId(self.last);
            dial.wire.down.put(Crossing::Accepted);
            self.seats.insert(dial.key, id, ());
            self.connections.insert(id, Connection { wire: dial.wire, key: dial.key, stats: NEW });
            events.push(TransportEvent::Connected(id));
        }
        let mut closed = Vec::new();
        for (&id, connection) in &mut self.connections {
            for crossing in connection.wire.up.take() {
                match crossing {
                    Crossing::Data(payload) => {
                        events.push(received(id, payload, &mut connection.stats));
                    }
                    Crossing::Closed => {
                        let reason = DisconnectReason::Remote;
                        events.push(TransportEvent::Disconnected { connection: id, reason });
                        closed.push(id);
                        break;
                    }
                    Crossing::Accepted | Crossing::DialOver(_) => {
                        unreachable!("a client answers no dial")
                    }
                }
            }
        }
        for connection in closed {
            self.forget(connection);
        }
    }

    fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey> {
        self.connections.get(&connection).map(|connection| connection.key)
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        self.connections.get(&connection).map(|connection| connection.stats)
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        if let Some(ended) = self.forget(connection) {
            ended.wire.down.put(Crossing::Closed);
            self.ended.push(connection);
        }
    }
}

impl Wait for LoopbackServer {
    fn wait(&mut self, at_most: Duration) {
        std::thread::sleep(at_most);
    }
}

impl Drop for LoopbackServer {
    fn drop(&mut self) {
        for dial in lock(&self.dials).take().unwrap_or_default() {
            dial.wire.down.put(Crossing::DialOver(DisconnectReason::Failed));
        }
        for connection in self.connections.values() {
            connection.wire.down.put(Crossing::Closed);
        }
    }
}

/// Makes the client ends of one [`LoopbackServer`]. Cloned freely and sent to whichever
/// thread builds a client. A dial made after the server's end was dropped, and one still
/// waiting for its answer when the server's end is dropped, yield `Disconnected` with
/// `Failed` as the client's one event; a connection that was established when the
/// server's end is dropped ends `Remote`, behind the datagrams sent before the drop.
#[derive(Clone)]
pub struct LoopbackDialer {
    dials: Arc<Dials>,
}

impl LoopbackDialer {
    /// A client's end whose dial presents `handshake` and `credential`. The server's end
    /// accepts or refuses it at its next `poll`, and the client's end learns which at its
    /// first `poll` after that. Fails with `InvalidData` if `credential` is not sixteen
    /// bytes.
    pub fn dial(&self, handshake: Handshake, credential: &[u8]) -> Result<LoopbackClient> {
        let key = player_key(credential)?;
        let wire = Arc::new(Wire::default());
        match &mut *lock(&self.dials) {
            Some(dials) => dials.push(Dial { handshake, key, wire: Arc::clone(&wire) }),
            None => wire.down.put(Crossing::DialOver(DisconnectReason::Failed)),
        }
        Ok(LoopbackClient { wire, stage: Stage::Dialling })
    }
}

/// The client's end of a loopback: one connection, to the server its dialer belongs to.
/// Dropping it closes the connection, as `disconnect` does.
pub struct LoopbackClient {
    wire: Arc<Wire>,
    stage: Stage,
}

enum Stage {
    Dialling,
    Connected(LinkStats),
    /// Closed by its owner, which the next poll reports.
    Closed,
    Over,
}

impl Transport for LoopbackClient {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        check_payload(payload)?;
        match &mut self.stage {
            Stage::Connected(stats) if to == THE_SERVER => {
                self.wire.up.put(Crossing::Data(payload.to_vec()));
                count_sent(stats, payload);
                Ok(())
            }
            _ => Err(no_connection()),
        }
    }

    fn poll(&mut self, _now: Instant, events: &mut Vec<TransportEvent>) {
        let ended = match self.stage {
            Stage::Over => return,
            Stage::Closed => Some(DisconnectReason::Local),
            Stage::Dialling | Stage::Connected(_) => self.take(events),
        };
        if let Some(reason) = ended {
            self.stage = Stage::Over;
            events.push(TransportEvent::Disconnected { connection: THE_SERVER, reason });
        }
    }

    /// Always `None`: a client's peer is the server.
    fn player_key(&self, _connection: ConnectionId) -> Option<PlayerKey> {
        None
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        match self.stage {
            Stage::Connected(stats) if connection == THE_SERVER => Some(stats),
            _ => None,
        }
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        if connection == THE_SERVER && matches!(self.stage, Stage::Connected(_)) {
            self.wire.up.put(Crossing::Closed);
            self.stage = Stage::Closed;
        }
    }
}

impl LoopbackClient {
    /// Takes what the server's end sent, and answers why the connection is over if that
    /// ends it.
    fn take(&mut self, events: &mut Vec<TransportEvent>) -> Option<DisconnectReason> {
        for crossing in self.wire.down.take() {
            match (crossing, &mut self.stage) {
                (Crossing::Accepted, stage) => {
                    *stage = Stage::Connected(NEW);
                    events.push(TransportEvent::Connected(THE_SERVER));
                }
                (Crossing::DialOver(reason), _) => return Some(reason),
                (Crossing::Data(payload), Stage::Connected(stats)) => {
                    events.push(received(THE_SERVER, payload, stats));
                }
                (Crossing::Data(_), _) => unreachable!("sent behind the answer to the dial"),
                (Crossing::Closed, _) => return Some(DisconnectReason::Remote),
            }
        }
        None
    }
}

impl Wait for LoopbackClient {
    fn wait(&mut self, at_most: Duration) {
        std::thread::sleep(at_most);
    }
}

impl Drop for LoopbackClient {
    fn drop(&mut self) {
        if matches!(self.stage, Stage::Dialling | Stage::Connected(_)) {
            self.wire.up.put(Crossing::Closed);
        }
    }
}

/// The event of `payload`, which `send` held to the bound, counted.
fn received(connection: ConnectionId, payload: Vec<u8>, stats: &mut LinkStats) -> TransportEvent {
    count_received(stats, &payload);
    let datagram = Datagram::new(connection, payload).expect("checked when it was sent");
    TransportEvent::Received(datagram)
}
