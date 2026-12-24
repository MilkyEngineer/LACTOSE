//! The three transports (milestone 4's plan, decisions 5.7 and 5.8), each an
//! implementation of `lactose_net_host::transport::Transport` that passes its conformance
//! suite: the engine's own over UDP, with the handshake of
//! `lactose_net_host::wire`; a loopback inside one process; and a wrapper that delays and
//! drops what another carries, by a seed.
//!
//! A transport reads no clock: its time is the `now` of its latest `poll`. A constructor
//! takes what its backend needs to establish a connection, and a client's takes the
//! join's credential as opaque bytes its backend defines. For the two backends here that
//! is the sixteen bytes of the player key, and another length is refused at the
//! constructor with `InvalidData`.

use std::marker::PhantomData;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use lactose_core::Result;
use lactose_net_host::Handshake;
use lactose_net_host::transport::{ConnectionId, LinkStats, PlayerKey, Transport, TransportEvent};

use crate::random::Entropy;

/// A transport the network thread can sleep in.
pub trait Wait {
    /// Returns when a datagram may be ready for the next `poll`, or after `at_most`,
    /// whichever is first; it may return early for no reason. The UDP transports block in
    /// the socket, so a datagram wakes them; the loopback and a wrapper over it sleep
    /// `at_most`. Never called by an owner that drives its end by instants of its own.
    fn wait(&mut self, at_most: Duration);
}

/// What a server's UDP transport is built with: the deployment's parameters of decision
/// 5.8.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UdpServerConfig {
    /// This build's handshake. A connect that presents another is refused with
    /// `Refusal::Mismatch`.
    pub handshake: Handshake,
    /// The most connections held at once, the join cap of architecture section 9.7. One
    /// more is refused with `Refusal::Full`.
    pub connections: usize,
    /// The most connections held from one address
    /// (`lactose_net_host::wire::DEFAULT_CONNECTIONS_PER_ADDRESS` unless the host says
    /// otherwise). One more is refused with `Refusal::AddressFull`.
    pub per_address: usize,
}

/// What a UDP transport has dropped, each a datagram that changed nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct UdpCounters {
    /// Datagrams that did not parse, a hello of another length among them.
    pub malformed: u64,
    /// Connects whose cookie was not this server's for the sender's address at this time.
    pub bad_cookie: u64,
    /// Data and close from a connection's address without its token.
    pub without_token: u64,
    /// Datagrams from an address that holds no connection and is making none.
    pub unknown: u64,
}

/// The server's end of the engine's own transport: one UDP socket, the handshake of
/// `lactose_net_host::wire` ("The engine's own transport") and its caps.
///
/// It keeps nothing for an address before a connect returns its cookie, and until then
/// sends that address nothing larger than the datagram it answers. Its memory is bounded
/// by `connections`. No datagram makes it panic, read past the datagram or allocate.
pub struct UdpServer {
    entropy: Box<dyn Entropy>,
}

impl UdpServer {
    /// Binds `address`, non-blocking, and draws the cookie key from `entropy`. Fails with
    /// `Network` if the socket cannot be bound and as `Entropy::fill` fails.
    pub fn bind(
        address: SocketAddr,
        config: UdpServerConfig,
        entropy: Box<dyn Entropy>,
    ) -> Result<Self> {
        todo!()
    }

    /// The address the socket is bound to: the port, when `bind` was given port zero.
    #[must_use]
    pub fn local_address(&self) -> SocketAddr {
        todo!()
    }

    /// What it has dropped so far.
    #[must_use]
    pub fn counters(&self) -> UdpCounters {
        todo!()
    }
}

impl Transport for UdpServer {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        todo!()
    }

    fn poll(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        todo!()
    }

    fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey> {
        todo!()
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        todo!()
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        todo!()
    }
}

impl Wait for UdpServer {
    fn wait(&mut self, at_most: Duration) {
        todo!()
    }
}

/// The client's end of the engine's own transport: one socket and one connection, to the
/// server it dialled.
///
/// The dial is the hello, the cookie's return and the connect, each resent every 250 ms
/// of the instants `poll` is given until it is answered. It ends with `Connected`, with
/// `Disconnected` and `Refused` if the server refuses, or with `Disconnected` and
/// `TimedOut` after `lactose_net_host::transport::CONNECTION_TIMEOUT` with no answer.
pub struct UdpClient {
    entropy: Box<dyn Entropy>,
}

impl UdpClient {
    /// Opens a socket and begins the dial to `server`, presenting `handshake` and
    /// `credential`; the first datagram leaves at the first `poll`. Fails with
    /// `InvalidData` if `credential` is not sixteen bytes, with `Network` if no socket can
    /// be opened, and as `Entropy::fill` fails for the nonce.
    pub fn dial(
        server: SocketAddr,
        handshake: Handshake,
        credential: &[u8],
        entropy: Box<dyn Entropy>,
    ) -> Result<Self> {
        todo!()
    }

    /// What it has dropped so far.
    #[must_use]
    pub fn counters(&self) -> UdpCounters {
        todo!()
    }
}

impl Transport for UdpClient {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        todo!()
    }

    fn poll(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        todo!()
    }

    /// Always `None`: a client's peer is the server.
    fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey> {
        todo!()
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        todo!()
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        todo!()
    }
}

impl Wait for UdpClient {
    fn wait(&mut self, at_most: Duration) {
        todo!()
    }
}

/// One datagram of the engine's own transport, parsed: the rows of
/// `lactose_net_host::wire`'s table, with what follows the first byte. What the UDP
/// transports parse every datagram into, public so that a harness can reach the parser
/// without a socket.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UdpPacket<'a> {
    /// A client's first datagram, padded.
    Hello {
        /// The client's nonce.
        nonce: u64,
    },
    /// The server's answer to a hello.
    Cookie {
        /// The nonce answered.
        nonce: u64,
        /// The cookie.
        cookie: &'a [u8],
    },
    /// The cookie's return, with what the client presents.
    Connect {
        /// The client's nonce.
        nonce: u64,
        /// The cookie returned.
        cookie: &'a [u8],
        /// The client's handshake.
        handshake: Handshake,
        /// The join's credential.
        credential: &'a [u8],
    },
    /// The connection exists.
    Accept {
        /// The nonce answered.
        nonce: u64,
        /// The connection's token.
        token: u64,
    },
    /// The connect is refused.
    Refuse {
        /// The nonce answered.
        nonce: u64,
        /// Why.
        refusal: lactose_net_host::transport::Refusal,
    },
    /// One datagram of the wire above.
    Data {
        /// The connection's token.
        token: u64,
        /// The datagram, 1 to `MAX_DATAGRAM_BYTES` bytes.
        payload: &'a [u8],
    },
    /// The connection is closed.
    Close {
        /// The connection's token.
        token: u64,
    },
}

impl<'a> UdpPacket<'a> {
    /// Parses one UDP payload. Fails with `InvalidData` for anything the table does not
    /// allow: an unlisted first byte, a length its row excludes, a credential longer than
    /// its cap, a refusal reason that is not listed. Never panics, never reads outside
    /// `bytes`, allocates nothing.
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        todo!()
    }

    /// Appends the packet's bytes to `out`: `parse` of them gives the packet back. A
    /// hello is padded to `HELLO_BYTES`. Fails with `InvalidData` for a packet `parse`
    /// would refuse (a cookie of another length, a payload over the limit).
    pub fn encode(&self, out: &mut Vec<u8>) -> Result<()> {
        todo!()
    }
}

/// What a loopback server is built with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LoopbackConfig {
    /// The handshake a dial must present, or it is refused with `Refusal::Mismatch`.
    pub handshake: Handshake,
    /// The most connections held at once; one more is refused with `Refusal::Full`.
    pub connections: usize,
}

/// The server's end of a loopback: connections to the clients its [`LoopbackDialer`]
/// made, inside one process, with no socket and no handshake's datagrams. Every datagram
/// arrives once, whole, in the order sent, at the first `poll` of the receiving end after
/// the `send`; a close arrives the same way. It has no timeout and reports a round trip
/// of zero.
pub struct LoopbackServer {
    _private: (),
}

impl LoopbackServer {
    /// A server's end and the dialer that connects clients to it.
    #[must_use]
    pub fn new(config: LoopbackConfig) -> (Self, LoopbackDialer) {
        todo!()
    }
}

impl Transport for LoopbackServer {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        todo!()
    }

    fn poll(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        todo!()
    }

    fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey> {
        todo!()
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        todo!()
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        todo!()
    }
}

impl Wait for LoopbackServer {
    fn wait(&mut self, at_most: Duration) {
        todo!()
    }
}

/// Makes the client ends of one [`LoopbackServer`]. Cloned freely and sent to whichever
/// thread builds a client; a dial after the server's end was dropped yields a client
/// whose one event is `Disconnected` with `Failed`.
#[derive(Clone)]
pub struct LoopbackDialer {
    _private: (),
}

impl LoopbackDialer {
    /// A client's end whose dial presents `handshake` and `credential`. The server's end
    /// accepts or refuses it at its next `poll`, and the client's end learns which at its
    /// first `poll` after that. Fails with `InvalidData` if `credential` is not sixteen
    /// bytes.
    pub fn dial(&self, handshake: Handshake, credential: &[u8]) -> Result<LoopbackClient> {
        todo!()
    }
}

/// The client's end of a loopback: one connection, to the server its dialer belongs to.
pub struct LoopbackClient {
    _private: (),
}

impl Transport for LoopbackClient {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        todo!()
    }

    fn poll(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        todo!()
    }

    /// Always `None`: a client's peer is the server.
    fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey> {
        todo!()
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        todo!()
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        todo!()
    }
}

impl Wait for LoopbackClient {
    fn wait(&mut self, at_most: Duration) {
        todo!()
    }
}

/// What one direction of an impaired link does to a datagram.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Impairment {
    /// How long every datagram is held.
    pub delay: Duration,
    /// Up to how much longer one is held, drawn for each: what reorders them.
    pub jitter: Duration,
    /// How many datagrams in a thousand are dropped.
    pub loss_permille: u16,
}

/// What an impaired link is built with.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ImpairedConfig {
    /// What happens to a datagram this end sends.
    pub send: Impairment,
    /// What happens to a datagram this end receives.
    pub receive: Impairment,
    /// The seed of every draw.
    pub seed: u64,
}

/// A transport that delays and drops what another carries, in both directions, so that a
/// link can be injected at one end and the other end is the transport that ships
/// (decision 5.1).
///
/// A datagram this end sends is dropped or handed to the inner transport at the first
/// `poll` whose `now` has reached the time of its `send` (the `now` of the `poll` before
/// it) plus its delay; one the inner transport yields is dropped or yielded at the first
/// `poll` at or after its arrival plus its delay. `Connected` and `Disconnected` pass at
/// once, and a datagram still held for a connection that ended is dropped. The draws are
/// taken in the order of the calls, one stream a direction, so what the link does is a
/// function of the seed and of the calls made and the instants given. `stats` are the
/// inner transport's, with the datagrams and bytes counted as the caller sent them and as
/// this end yielded them.
pub struct Impaired<T: Transport> {
    inner: PhantomData<T>,
}

impl<T: Transport> Impaired<T> {
    /// `inner` behind the link `config` describes.
    #[must_use]
    pub fn new(inner: T, config: ImpairedConfig) -> Self {
        todo!()
    }

    /// The transport inside.
    #[must_use]
    pub fn inner(&self) -> &T {
        todo!()
    }

    /// How many datagrams it has dropped, both directions together.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        todo!()
    }
}

impl<T: Transport> Transport for Impaired<T> {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        todo!()
    }

    fn poll(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        todo!()
    }

    fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey> {
        todo!()
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        todo!()
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        todo!()
    }
}

impl<T: Transport + Wait> Wait for Impaired<T> {
    /// The inner transport's wait, cut short at the time the earliest datagram held is
    /// due.
    fn wait(&mut self, at_most: Duration) {
        todo!()
    }
}
