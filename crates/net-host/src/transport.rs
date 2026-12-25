//! The transport (architecture sections 5.1 and 9.2): unreliable, unordered datagrams
//! between connections, small enough that a loopback or a UDP implementation is a page.
//! `lactose-net` builds reliability, ordering and the packet formats on top; the
//! milestone 1 netcode spike runs over a throwaway implementation of this trait.
//!
//! Host-only: owned and driven by the dedicated network thread.

use std::time::{Duration, Instant};

use lactose_core::{Error, ErrorKind, Result};

use crate::handshake::HandshakeMismatch;

/// The largest payload one datagram carries. Under the usual path MTU with headroom for
/// the transport's own headers, so a datagram is never fragmented.
pub const MAX_DATAGRAM_BYTES: usize = 1200;

/// How long a transport waits with nothing arriving from a peer before it reports the
/// connection `TimedOut`: longer than the five seconds after which a cut-off client asks
/// for a resync (`docs/plans/milestone-4.md`, section 1), so a client that recovers by a
/// resync keeps its seat.
pub const CONNECTION_TIMEOUT: Duration = Duration::from_secs(10);

/// Who a player is to a server, for as long as the server holds that player's seat: 128
/// random bits a client keeps in its profile and presents when it connects. It travels in
/// the transport's own handshake and in no message above the transport; knowing it is
/// being the player.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlayerKey(pub [u8; 16]);

impl core::fmt::Debug for PlayerKey {
    /// Never the key itself: a log line is not where a secret goes.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("PlayerKey(..)")
    }
}

/// A connection, as the transport names it: unique for the life of the transport, never
/// reused after `Disconnected`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct ConnectionId(pub u32);

/// One datagram: whole or not at all, possibly reordered or duplicated, never corrupted
/// (the transport's own checksum drops a damaged one), never empty when it is one a
/// transport yields.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Datagram {
    /// The connection it came from.
    pub connection: ConnectionId,
    payload: Vec<u8>,
}

impl Datagram {
    /// A datagram carrying `payload` from `connection`. Fails with `InvalidData` if
    /// `payload` is longer than [`MAX_DATAGRAM_BYTES`].
    pub fn new(connection: ConnectionId, payload: Vec<u8>) -> Result<Self> {
        if payload.len() > MAX_DATAGRAM_BYTES {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("a datagram carries at most {MAX_DATAGRAM_BYTES} bytes"),
            ));
        }
        Ok(Self { connection, payload })
    }

    /// The payload.
    #[must_use]
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    /// The payload, owned.
    #[must_use]
    pub fn into_payload(self) -> Vec<u8> {
        self.payload
    }
}

/// Why a connection ended.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DisconnectReason {
    /// This side called [`Transport::disconnect`].
    Local,
    /// The peer closed it.
    Remote,
    /// Nothing arrived from the peer for the transport's timeout.
    TimedOut,
    /// The socket or the link failed.
    Failed,
    /// The peer refused the connection before it was established: the one event of a
    /// dial that fails, with no `Connected` before it.
    Refused(Refusal),
}

/// Why a server refused a connection.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Refusal {
    /// The handshakes differ: the first hash that did, with the server's value as the
    /// peer's.
    Mismatch(HandshakeMismatch),
    /// The server's connections have as many keys as it accepts, or two of them have
    /// this key already.
    Full,
    /// The server's connections from this address have as many keys as it accepts from
    /// one address, or this address has ended too many of late
    /// ([`CLOSED_PER_ADDRESS_CAP`](crate::wire::CLOSED_PER_ADDRESS_CAP)).
    AddressFull,
}

/// What [`Transport::poll`] yields.
#[derive(Clone, Debug)]
pub enum TransportEvent {
    /// A connection is established: the first event for its ID.
    Connected(ConnectionId),
    /// A connection ended: the last event for its ID.
    Disconnected {
        /// The connection.
        connection: ConnectionId,
        /// Why.
        reason: DisconnectReason,
    },
    /// A datagram arrived on an established connection.
    Received(Datagram),
}

/// What a transport measures about one connection, locally. The counts are of the
/// caller's datagrams: one for each `send` that returned `Ok` and one for each `Received`;
/// what a transport sends for itself (a handshake, a close) is not counted.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct LinkStats {
    /// The smoothed round-trip estimate, or `None` for a transport that does not measure
    /// one (`net` then estimates from its own acknowledgements). A loopback reports zero.
    pub rtt: Option<Duration>,
    /// The recent loss rate in thousandths, or `None` if not measured.
    pub loss_permille: Option<u16>,
    /// Datagrams sent on the connection.
    pub datagrams_sent: u64,
    /// Datagrams received on the connection.
    pub datagrams_received: u64,
    /// Payload bytes sent.
    pub bytes_sent: u64,
    /// Payload bytes received.
    pub bytes_received: u64,
}

/// Unreliable, unordered datagrams with a connection identity. How a transport
/// establishes connections (listening, dialling an address) is its constructor's; the
/// trait sees connections only as events. One thread owns a transport and is its only
/// caller, the network thread or whoever drives the end it serves; nothing here blocks.
///
/// A transport reads no clock. Its time is the `now` of its latest [`poll`](Self::poll):
/// its timeout, its resends of a handshake and what a link that delays holds back are
/// counted from the instants its caller gave, and from their differences alone. So what a
/// transport does is a function of its calls and of the datagrams that reach it, and a
/// recorded test drives one by instants a fixed step apart.
pub trait Transport: Send + 'static {
    /// Sends `payload` to `to` as one datagram, or drops it: the call never blocks and
    /// never waits for delivery. Fails with `InvalidData` if `payload` is empty or longer
    /// than [`MAX_DATAGRAM_BYTES`] (nothing is sent), `NotFound` if `to` is not an
    /// established connection, and `Network` if the socket failed.
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()>;

    /// Appends the events that are ready at `now`, in the order the transport observed
    /// them, and returns at once. `now` is never earlier than the `now` of the call
    /// before.
    ///
    /// - For one connection, `Connected` comes first, `Received` only between it and
    ///   `Disconnected`, and `Disconnected` last. A dial the peer refuses yields
    ///   `Disconnected` with `Refused` alone.
    /// - A connection's ID is greater than the ID of every connection the transport
    ///   yielded `Connected` for before it. Among the events of different connections
    ///   that one call appends, the order is the implementation's, and it states it.
    /// - A close does not overtake what was sent before it: on a link that loses nothing
    ///   and keeps the order of what it carries, every datagram the peer sent before it
    ///   called `disconnect` is yielded before the `Disconnected` its close causes. A
    ///   link that loses datagrams may lose those, and one that reorders them may hand
    ///   the close over first.
    /// - One call of a transport that reads a socket reads a bounded number of datagrams,
    ///   which the implementation states; what is ready past the bound is yielded by the
    ///   next call, and nothing is lost for it.
    fn poll(&mut self, now: Instant, events: &mut Vec<TransportEvent>);

    /// The key the peer of `connection` presented in the transport's handshake: on a
    /// server's transport, the player's, from `Connected` until `Disconnected`. `None`
    /// on a client's transport, whose peer is the server, and for a connection that is
    /// not established.
    fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey>;

    /// The local statistics of `connection`, or `None` if it is not established.
    fn stats(&self, connection: ConnectionId) -> Option<LinkStats>;

    /// Closes `connection`, which from this call on is not established: `send` to it
    /// fails with `NotFound`, and `stats` and `player_key` answer `None`. The next `poll`
    /// yields `Disconnected` with `Local` for it, once and last. Unknown connections and
    /// ones already closed are ignored. The peer's end yields `Disconnected` with `Remote`
    /// if the transport's word of the close reaches it, and with `TimedOut` if not. The
    /// word of the close travels behind every datagram sent on the connection before the
    /// call, as [`poll`](Self::poll) says: what an end sends last, its reason for ending,
    /// is not overtaken by the close that follows it.
    fn disconnect(&mut self, connection: ConnectionId);
}
