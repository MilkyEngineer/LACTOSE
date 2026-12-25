//! The engine's own transport over UDP: the server's end and the client's, to the text of
//! `lactose_net_host::wire`, "The engine's own transport".

use std::collections::{BTreeMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant};

use hmac::{Hmac, Mac};
use lactose_core::Result;
use lactose_net_host::Handshake;
use lactose_net_host::transport::{
    CONNECTION_TIMEOUT, ConnectionId, Datagram, DisconnectReason, LinkStats, PlayerKey, Refusal,
    Transport, TransportEvent,
};
use lactose_net_host::wire::{
    CLOSE_REPEATS, CLOSED_PER_ADDRESS_CAP, COOKIE_BYTES, COOKIE_SECONDS, MAX_CLOSED_REMEMBERED,
    MAX_HELLOS_PER_POLL,
};
use sha2::Sha256;

use super::packet::{UdpPacket, UdpRefusal};
use super::seats::Seats;
use super::socket::{Peer, Place, Received, Socket};
use super::{Wait, check_payload, count_received, count_sent, no_connection, player_key};
use crate::random::Entropy;

/// How long a dial waits for an answer before it sends its current step again.
const DIAL_RESEND: Duration = Duration::from_millis(250);

/// How long an ended connection's connect is remembered: as long as its cookie may still
/// be honoured.
const CLOSED_REMEMBERED: Duration = Duration::from_secs(2 * COOKIE_SECONDS);

/// The client's name for its one connection.
const THE_SERVER: ConnectionId = ConnectionId(1);

/// What a server's UDP transport is built with: the deployment's parameters of decision
/// 5.8.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UdpServerConfig {
    /// This build's handshake. A connect that presents another is refused with
    /// `Refusal::Mismatch`.
    pub handshake: Handshake,
    /// The most keys that hold a connection at once, the join cap of architecture
    /// section 9.7. The caps count keys: two live connections of one key count as one,
    /// and a third is refused with `Refusal::Full`. A connect whose key no live
    /// connection has is refused with `Refusal::Full` when the live connections have
    /// this many keys. So the player whose link dropped takes the seat back on a full
    /// server, where the dead connection stands until its timeout, and a server holds at
    /// most twice this many connections, the second of a key for no longer than a seat's
    /// trade takes.
    pub connections: usize,
    /// The most keys that hold a connection from one address
    /// (`lactose_net_host::wire::DEFAULT_CONNECTIONS_PER_ADDRESS` unless the host says
    /// otherwise), counted the same way: a connect whose key no live connection from its
    /// address has is refused with `Refusal::AddressFull` when those connections have
    /// this many keys, after the server's cap has let it pass. An address is an IPv4
    /// address whole or the first 64 bits of an IPv6 address; the port is no part of it.
    /// An IPv4 address mapped into an IPv6 one (`::ffff:0:0/96`), which is how a socket
    /// that serves both families reports its IPv4 peers, is that IPv4 address: by its
    /// first 64 bits every IPv4 peer would be one address. No other IPv6 address that
    /// holds an IPv4 one is told apart from its neighbours.
    ///
    /// It bounds what an address ends too: a connect is refused with
    /// `Refusal::AddressFull` while the server remembers
    /// `lactose_net_host::wire::CLOSED_PER_ADDRESS_CAP` times this many ended connections
    /// of its address, which is for two `COOKIE_SECONDS`: sixteen at the default. They are
    /// the address's together, so one of its clients can spend them and keep another that
    /// dropped out until they expire, and they bound nothing once more than 64 addresses, at
    /// the default, make and end connections at once ("The transports" in the README). A
    /// host whose clients share one address gives this as many as those clients,
    /// `connections` for a swarm's on 127.0.0.1.
    pub per_address: usize,
}

/// What a UDP transport has dropped, each a datagram that changed nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct UdpCounters {
    /// Datagrams that did not parse, a hello of another length among them; those of a
    /// kind that does not travel towards this end; and, at a server, connects whose cookie
    /// was good and whose credential was not a player key's length.
    pub malformed: u64,
    /// Connects whose cookie was not this server's for the sender's address at this time.
    pub bad_cookie: u64,
    /// Data and close from a connection's address without its token.
    pub without_token: u64,
    /// Data and close from an address that holds no connection: at a server, what a peer
    /// sent on after its connection ended and the repeats of its close among them.
    pub unknown: u64,
    /// Connects that repeated one already answered: answered again with the same accept
    /// for a live connection, dropped for one that ended.
    pub repeated: u64,
    /// Hellos a server dropped unanswered, since it had answered
    /// `lactose_net_host::wire::MAX_HELLOS_PER_POLL` in the same `poll`.
    pub hellos_over: u64,
    /// Connects a server would have accepted and dropped unanswered, since its source of
    /// randomness gave no token, or one a connection of the same peer has.
    pub without_entropy: u64,
    /// What a client dropped of the handshake: a cookie, an accept or a refuse with
    /// another nonce than its dial's or from another address or port, any of the three
    /// after its accept, and a mismatch that states the client's own handshake.
    pub stray: u64,
}

/// The server's end of the engine's own transport: one UDP socket, the handshake of
/// `lactose_net_host::wire` ("The engine's own transport") and its caps.
///
/// It keeps nothing for an address before a connect returns its cookie, and until then
/// sends that address nothing larger than the datagram it answers, and to no more than
/// `MAX_HELLOS_PER_POLL` hellos a `poll`. Its memory is bounded by `connections` and
/// `MAX_CLOSED_REMEMBERED`. No datagram makes it panic or read past the datagram, and what
/// one makes it allocate is the copy of its payload an event carries, or the entry of a
/// connection the caps allow or of one that ended.
///
/// One `poll` yields first the `Disconnected` of the connections its owner closed since
/// the last, in the order closed. Then it reads at most `MAX_DATAGRAMS_PER_POLL`
/// datagrams from the socket, whatever they hold, and yields their events in the order
/// the socket gave them; the rest stay in the socket for the next, and [`Wait::wait`]
/// returns at once while they do. Last come the connections that timed out, by ascending
/// ID: those of whose datagrams it has read none for `CONNECTION_TIMEOUT`, one that waits
/// in the socket behind that bound not counted. A connection's ID is one more than the last
/// this server gave, and a server that has given every one refuses each connect with
/// `Refusal::Full`.
///
/// Dropping it tells its peers nothing: each times out.
pub struct UdpServer {
    socket: Socket,
    address: SocketAddr,
    end: ServerEnd,
}

/// One connection of a server.
struct Connection {
    peer: Peer,
    /// The address as the socket gave it, to send to.
    address: SocketAddr,
    nonce: u64,
    token: u64,
    key: PlayerKey,
    /// The `now` of the poll that read its latest datagram.
    heard: Instant,
    stats: LinkStats,
}

/// An ended connection, by what its connect would repeat.
struct Closed {
    peer: Peer,
    nonce: u64,
    at: Instant,
}

/// Everything of a server but its socket: what a datagram does to it and what it answers.
struct ServerEnd {
    config: UdpServerConfig,
    entropy: Box<dyn Entropy>,
    cookies: Cookies,
    /// The first `now`, from which the cookies' time is counted.
    started: Option<Instant>,
    /// The latest `now`.
    now: Option<Instant>,
    connections: BTreeMap<ConnectionId, Connection>,
    /// The connection of each address, port and token.
    tokens: BTreeMap<(Peer, u64), ConnectionId>,
    seats: Seats<Place>,
    /// Oldest first.
    closed: VecDeque<Closed>,
    /// What its owner closed and no poll has yielded.
    ended: Vec<ConnectionId>,
    last: u32,
    /// How many hellos this `poll` has answered.
    hellos: usize,
    counters: UdpCounters,
    /// The datagram being sent, kept for its room.
    outgoing: Vec<u8>,
}

impl UdpServer {
    /// Binds `address` and draws the cookie key from `entropy`. `poll` and `send` never
    /// block on the socket; [`Wait::wait`] is the one call that may. Fails with `Network`
    /// if the socket cannot be bound and as `Entropy::fill` fails.
    ///
    /// What the socket does with an unspecified address is the system's: one bound to `[::]`
    /// serves IPv6 alone on Windows, and IPv4 beside it on macOS and, as Linux is set by
    /// default, there; and on a host of several addresses the system chooses which of them
    /// an answer leaves from, so that a client which dialled another drops it as a stray.
    /// A host that serves both families, or has several addresses, names the address its
    /// clients dial, and binds a server to each if there are more than one.
    pub fn bind(
        address: SocketAddr,
        config: UdpServerConfig,
        entropy: Box<dyn Entropy>,
    ) -> Result<Self> {
        let end = ServerEnd::new(config, entropy)?;
        let socket = Socket::bind(address)?;
        let address = socket.local_address()?;
        Ok(Self { socket, address, end })
    }

    /// The address the socket is bound to: the port, when `bind` was given port zero.
    #[must_use]
    pub fn local_address(&self) -> SocketAddr {
        self.address
    }

    /// What it has dropped so far.
    #[must_use]
    pub fn counters(&self) -> UdpCounters {
        self.end.counters
    }
}

impl Transport for UdpServer {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        check_payload(payload)?;
        let connection = self.end.connections.get_mut(&to).ok_or_else(no_connection)?;
        let packet = UdpPacket::Data { token: connection.token, payload };
        self.socket.send(connection.address, encoded(&packet, &mut self.end.outgoing)?)?;
        count_sent(&mut connection.stats, payload);
        Ok(())
    }

    fn poll(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        let Self { socket, end, .. } = self;
        end.pass(now, events, |end, events| {
            socket.drain(|socket, received| {
                if let Some((to, answer)) = end.receive(received, now, events) {
                    // An answer the system does not send is one the link lost: the client
                    // asks again.
                    let _ = socket.send(to, answer);
                }
                true
            });
        });
    }

    fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey> {
        self.end.connections.get(&connection).map(|connection| connection.key)
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        self.end.connections.get(&connection).map(|connection| connection.stats)
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        if let Some(ended) = self.end.forget(connection) {
            close(&self.socket, ended.address, ended.token, &mut self.end.outgoing);
            self.end.ended.push(connection);
        }
    }
}

impl Wait for UdpServer {
    fn wait(&mut self, at_most: Duration) {
        self.socket.wait(at_most);
    }
}

impl ServerEnd {
    fn new(config: UdpServerConfig, mut entropy: Box<dyn Entropy>) -> Result<Self> {
        let cookies = Cookies::new(entropy.as_mut())?;
        Ok(Self {
            config,
            entropy,
            cookies,
            started: None,
            now: None,
            connections: BTreeMap::new(),
            tokens: BTreeMap::new(),
            seats: Seats::new(),
            closed: VecDeque::new(),
            ended: Vec::new(),
            last: 0,
            hellos: 0,
            counters: UdpCounters::default(),
            outgoing: Vec::new(),
        })
    }

    /// One `poll`, of which `read` hands over what the socket holds: its order is here.
    fn pass(
        &mut self,
        now: Instant,
        events: &mut Vec<TransportEvent>,
        read: impl FnOnce(&mut Self, &mut Vec<TransportEvent>),
    ) {
        self.begin(now, events);
        read(self, events);
        self.time_out(now, events);
    }

    fn begin(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        self.started.get_or_insert(now);
        self.now = Some(now);
        self.hellos = 0;
        let remembered =
            |closed: &Closed| now.saturating_duration_since(closed.at) < CLOSED_REMEMBERED;
        while self.closed.front().is_some_and(|closed| !remembered(closed)) {
            self.closed.pop_front();
        }
        events.extend(self.ended.drain(..).map(|connection| TransportEvent::Disconnected {
            connection,
            reason: DisconnectReason::Local,
        }));
    }

    /// Takes one datagram the socket gave, and gives what answers it and where to.
    fn receive(
        &mut self,
        received: Received<'_>,
        now: Instant,
        events: &mut Vec<TransportEvent>,
    ) -> Option<(SocketAddr, &[u8])> {
        let Received::Datagram(bytes, from) = received else {
            self.counters.malformed += 1;
            return None;
        };
        let peer = Peer::of(from);
        let made;
        let answer = match UdpPacket::parse(bytes) {
            Ok(UdpPacket::Hello { .. }) if self.hellos == MAX_HELLOS_PER_POLL => {
                self.counters.hellos_over += 1;
                None
            }
            Ok(UdpPacket::Hello { nonce }) => {
                self.hellos += 1;
                made = self.cookies.make(peer, self.cookie_count(now));
                Some(UdpPacket::Cookie { nonce, cookie: &made })
            }
            Ok(UdpPacket::Connect { nonce, cookie, handshake, credential }) => {
                if !self.cookies.honours(peer, self.cookie_count(now), cookie) {
                    self.counters.bad_cookie += 1;
                    None
                } else if let Ok(key) = credential.try_into() {
                    let key = PlayerKey(key);
                    self.connect(&Connect { from, peer, nonce, handshake, key }, now, events)
                } else {
                    self.counters.malformed += 1;
                    None
                }
            }
            Ok(UdpPacket::Data { token, payload }) => {
                let (connection, live) = self.established(peer, token)?;
                // The parser's bound is the datagram's: one that differs from it loses the
                // peer's datagram and not the server.
                let Ok(datagram) = Datagram::new(connection, payload.to_vec()) else {
                    self.counters.malformed += 1;
                    return None;
                };
                live.heard = now;
                count_received(&mut live.stats, payload);
                events.push(TransportEvent::Received(datagram));
                None
            }
            Ok(UdpPacket::Close { token }) => {
                let (connection, _) = self.established(peer, token)?;
                self.forget(connection);
                let reason = DisconnectReason::Remote;
                events.push(TransportEvent::Disconnected { connection, reason });
                None
            }
            Ok(UdpPacket::Cookie { .. } | UdpPacket::Accept { .. } | UdpPacket::Refuse { .. })
            | Err(_) => {
                self.counters.malformed += 1;
                None
            }
        }?;
        encoded(&answer, &mut self.outgoing).ok().map(|answer| (from, answer))
    }

    /// Answers a connect whose cookie and credential are good, by the first check that
    /// decides, or drops it.
    fn connect(
        &mut self,
        connect: &Connect,
        now: Instant,
        events: &mut Vec<TransportEvent>,
    ) -> Option<UdpPacket<'static>> {
        let &Connect { from, peer, nonce, handshake, key } = connect;
        let live = self
            .tokens
            .range((peer, 0)..=(peer, u64::MAX))
            .find(|(_, connection)| self.connections[connection].nonce == nonce);
        if let Some((&(_, token), _)) = live {
            self.counters.repeated += 1;
            return Some(UdpPacket::Accept { nonce, token });
        }
        if self.closed.iter().any(|closed| closed.peer == peer && closed.nonce == nonce) {
            self.counters.repeated += 1;
            return None;
        }
        let refuse = |refusal| Some(UdpPacket::Refuse { nonce, refusal });
        if self.config.handshake.check(handshake).is_err() {
            return refuse(UdpRefusal::Mismatch(self.config.handshake));
        }
        let UdpServerConfig { connections, per_address, .. } = self.config;
        match self.seats.refuses(key, peer.place(), connections, per_address) {
            Some(Refusal::AddressFull) => return refuse(UdpRefusal::AddressFull),
            Some(_) => return refuse(UdpRefusal::Full),
            None => {}
        }
        let here = |closed: &&Closed| closed.peer.place() == peer.place();
        let ended_here = self.closed.iter().filter(here).count();
        if ended_here >= per_address.saturating_mul(CLOSED_PER_ADDRESS_CAP) {
            return refuse(UdpRefusal::AddressFull);
        }
        // An ID is never given twice, so a server that has given them all is full.
        let Some(last) = self.last.checked_add(1) else { return refuse(UdpRefusal::Full) };
        let mut token = [0; 8];
        let drawn = self.entropy.fill(&mut token).is_ok();
        let token = u64::from_le_bytes(token);
        if !drawn || self.tokens.contains_key(&(peer, token)) {
            self.counters.without_entropy += 1;
            return None;
        }
        self.last = last;
        let id = ConnectionId(last);
        let stats = LinkStats::default();
        let connection = Connection { peer, address: from, nonce, token, key, heard: now, stats };
        self.connections.insert(id, connection);
        self.tokens.insert((peer, token), id);
        self.seats.insert(key, id, peer.place());
        events.push(TransportEvent::Connected(id));
        Some(UdpPacket::Accept { nonce, token })
    }

    /// The connection of `peer` with `token`, or `None`, counted.
    fn established(&mut self, peer: Peer, token: u64) -> Option<(ConnectionId, &mut Connection)> {
        let Some(&id) = self.tokens.get(&(peer, token)) else {
            let mut of_peer = self.tokens.range((peer, 0)..=(peer, u64::MAX));
            match of_peer.next() {
                Some(_) => self.counters.without_token += 1,
                None => self.counters.unknown += 1,
            }
            return None;
        };
        self.connections.get_mut(&id).map(|connection| (id, connection))
    }

    /// Ends a connection, keeping of it what a repeat of its connect is known by.
    fn forget(&mut self, connection: ConnectionId) -> Option<Connection> {
        let ended = self.connections.remove(&connection)?;
        self.tokens.remove(&(ended.peer, ended.token));
        self.seats.remove(ended.key, connection);
        if self.closed.len() == MAX_CLOSED_REMEMBERED {
            self.closed.pop_front();
        }
        let at = self.now.expect("a connection is made in a poll");
        self.closed.push_back(Closed { peer: ended.peer, nonce: ended.nonce, at });
        Some(ended)
    }

    fn time_out(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        let silent = |connection: &Connection| {
            now.saturating_duration_since(connection.heard) >= CONNECTION_TIMEOUT
        };
        while let Some(connection) =
            self.connections.iter().find(|(_, peer)| silent(peer)).map(|(&id, _)| id)
        {
            self.forget(connection);
            let reason = DisconnectReason::TimedOut;
            events.push(TransportEvent::Disconnected { connection, reason });
        }
    }

    /// How many whole [`COOKIE_SECONDS`] have passed since the first `now`.
    fn cookie_count(&self, now: Instant) -> u64 {
        let started = self.started.expect("set by the poll that reads the socket");
        now.saturating_duration_since(started).as_secs() / COOKIE_SECONDS
    }
}

/// A connect whose cookie and credential are good.
struct Connect {
    from: SocketAddr,
    peer: Peer,
    nonce: u64,
    handshake: Handshake,
    key: PlayerKey,
}

/// The cookies of one server: a MAC under its own key, so that a cookie is made and
/// checked with nothing kept.
struct Cookies {
    keyed: Hmac<Sha256>,
}

impl Cookies {
    fn new(entropy: &mut dyn Entropy) -> Result<Self> {
        let mut key = [0; COOKIE_BYTES];
        entropy.fill(&mut key)?;
        Ok(Self { keyed: Hmac::new_from_slice(&key).expect("a key of any length") })
    }

    fn mac(&self, peer: Peer, count: u64) -> Hmac<Sha256> {
        let mut mac = self.keyed.clone();
        mac.update(&peer.address);
        mac.update(&peer.port.to_le_bytes());
        mac.update(&count.to_le_bytes());
        mac
    }

    fn make(&self, peer: Peer, count: u64) -> [u8; COOKIE_BYTES] {
        self.mac(peer, count).finalize().into_bytes().into()
    }

    /// Whether `cookie` was made for `peer` at `count` or at the one before it.
    fn honours(&self, peer: Peer, count: u64, cookie: &[u8]) -> bool {
        // `verify_slice` compares in constant time.
        let made_at = |count| self.mac(peer, count).verify_slice(cookie).is_ok();
        made_at(count) || count.checked_sub(1).is_some_and(made_at)
    }
}

/// The bytes of `packet`, in the sender's buffer.
fn encoded<'a>(packet: &UdpPacket<'_>, bytes: &'a mut Vec<u8>) -> Result<&'a [u8]> {
    bytes.clear();
    packet.encode(bytes)?;
    Ok(bytes)
}

/// Where a dial to `server` sends to, and the address its socket is bound to.
fn route(server: SocketAddr) -> (SocketAddr, SocketAddr) {
    // An IPv4 address mapped into an IPv6 one is dialled as what it is, since a socket of
    // the other family may not reach it.
    let server = match server.ip().to_canonical() {
        IpAddr::V4(address) => SocketAddr::new(address.into(), server.port()),
        IpAddr::V6(_) => server,
    };
    let own: IpAddr = match (server.ip(), server.ip().is_loopback()) {
        (IpAddr::V4(_), true) => Ipv4Addr::LOCALHOST.into(),
        (IpAddr::V4(_), false) => Ipv4Addr::UNSPECIFIED.into(),
        (IpAddr::V6(_), true) => Ipv6Addr::LOCALHOST.into(),
        (IpAddr::V6(_), false) => Ipv6Addr::UNSPECIFIED.into(),
    };
    (server, SocketAddr::new(own, 0))
}

/// Tells a peer, as well as datagrams can, that its connection is closed.
fn close(socket: &Socket, to: SocketAddr, token: u64, bytes: &mut Vec<u8>) {
    let bytes = encoded(&UdpPacket::Close { token }, bytes).expect("a token has no bound");
    for _ in 0..CLOSE_REPEATS {
        let _ = socket.send(to, bytes);
    }
}

/// The client's end of the engine's own transport: one socket and one connection, to the
/// server it dialled.
///
/// The dial is the hello, the cookie's return and the connect, each resent every 250 ms
/// of the instants `poll` is given until it is answered. It ends with `Connected`, with
/// `Disconnected` and `Refused` if the server refuses, or with `Disconnected` and
/// `TimedOut` if it is not over `lactose_net_host::transport::CONNECTION_TIMEOUT` after
/// the first `poll`. A refusal for a mismatch carries the server's handshake, which the
/// client compares with its own (`Handshake::check`) to report the first hash that
/// differs. What it drops of the handshake is `lactose_net_host::wire`'s ("The client")
/// and is counted [`stray`](UdpCounters::stray). One `poll` reads at most
/// `MAX_DATAGRAMS_PER_POLL` datagrams, as a server's does, and reads the socket no more
/// once the connection or the dial is over.
///
/// Dropping it tells the server nothing: the server's end times out.
pub struct UdpClient {
    socket: Socket,
    server: SocketAddr,
    end: ClientEnd,
}

/// Everything of a client but its socket.
struct ClientEnd {
    dial: Dial,
    stage: Stage,
    counters: UdpCounters,
    /// The datagram being sent, kept for its room.
    outgoing: Vec<u8>,
}

/// What a client presents, the same in every resend.
struct Dial {
    peer: Peer,
    nonce: u64,
    handshake: Handshake,
    key: PlayerKey,
}

enum Stage {
    Dialling {
        /// What the server gave: the dial's step is the hello without it, the connect with.
        cookie: Option<[u8; COOKIE_BYTES]>,
        /// The first `now`.
        began: Option<Instant>,
        /// When the step is sent again, or `None` for one that was not sent yet.
        resend: Option<Instant>,
    },
    Connected {
        token: u64,
        heard: Instant,
        stats: LinkStats,
    },
    /// Closed by its owner, which the next poll reports.
    Closed,
    Over,
}

impl UdpClient {
    /// Opens a socket and begins the dial to `server`, presenting `handshake` and
    /// `credential`; the first datagram leaves at the first `poll`. The socket is bound to
    /// a port of the system's choice, on the loopback address if `server` is on it and on
    /// every address of the machine if not. Fails with `InvalidData` if `credential` is not
    /// sixteen bytes, with `Network` if no socket can be opened, and as `Entropy::fill`
    /// fails for the nonce.
    pub fn dial(
        server: SocketAddr,
        handshake: Handshake,
        credential: &[u8],
        entropy: Box<dyn Entropy>,
    ) -> Result<Self> {
        let (server, own) = route(server);
        let end = ClientEnd::new(Peer::of(server), handshake, credential, entropy)?;
        Ok(Self { socket: Socket::bind(own)?, server, end })
    }

    /// What it has dropped so far.
    #[must_use]
    pub fn counters(&self) -> UdpCounters {
        self.end.counters
    }
}

impl Transport for UdpClient {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        check_payload(payload)?;
        let ClientEnd { stage: Stage::Connected { token, stats, .. }, outgoing, .. } =
            &mut self.end
        else {
            return Err(no_connection());
        };
        if to != THE_SERVER {
            return Err(no_connection());
        }
        let packet = UdpPacket::Data { token: *token, payload };
        self.socket.send(self.server, encoded(&packet, outgoing)?)?;
        count_sent(stats, payload);
        Ok(())
    }

    fn poll(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        let Self { socket, server, end } = self;
        let step = end.pass(now, events, |end, events| {
            let mut ended = None;
            socket.drain(|_, received| {
                ended = end.receive(received, now, events);
                ended.is_none()
            });
            ended
        });
        if let Some(step) = step {
            // A step the system does not send is one the link lost.
            let _ = socket.send(*server, step);
        }
    }

    /// Always `None`: a client's peer is the server.
    fn player_key(&self, _connection: ConnectionId) -> Option<PlayerKey> {
        None
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        match self.end.stage {
            Stage::Connected { stats, .. } if connection == THE_SERVER => Some(stats),
            _ => None,
        }
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        if let Stage::Connected { token, .. } = self.end.stage
            && connection == THE_SERVER
        {
            close(&self.socket, self.server, token, &mut self.end.outgoing);
            self.end.stage = Stage::Closed;
        }
    }
}

impl Wait for UdpClient {
    fn wait(&mut self, at_most: Duration) {
        match self.end.stage {
            // Nothing reads the socket any more, so what is in it wakes nobody.
            Stage::Closed | Stage::Over => std::thread::sleep(at_most),
            Stage::Dialling { .. } | Stage::Connected { .. } => self.socket.wait(at_most),
        }
    }
}

impl ClientEnd {
    fn new(
        peer: Peer,
        handshake: Handshake,
        credential: &[u8],
        mut entropy: Box<dyn Entropy>,
    ) -> Result<Self> {
        let key = player_key(credential)?;
        let mut nonce = [0; 8];
        entropy.fill(&mut nonce)?;
        Ok(Self {
            dial: Dial { peer, nonce: u64::from_le_bytes(nonce), handshake, key },
            stage: Stage::Dialling { cookie: None, began: None, resend: None },
            counters: UdpCounters::default(),
            outgoing: Vec::new(),
        })
    }

    /// One `poll`, of which `read` hands over what the socket holds and answers why that
    /// ended the connection or the dial, and what it sends.
    fn pass(
        &mut self,
        now: Instant,
        events: &mut Vec<TransportEvent>,
        read: impl FnOnce(&mut Self, &mut Vec<TransportEvent>) -> Option<DisconnectReason>,
    ) -> Option<&[u8]> {
        if !self.begin(now, events) {
            return None;
        }
        match read(self, events) {
            Some(reason) => self.over(reason, events),
            None => self.time_out(now, events),
        }
        self.step(now)
    }

    /// Begins a pass, and answers whether there is anything to read for.
    fn begin(&mut self, now: Instant, events: &mut Vec<TransportEvent>) -> bool {
        match &mut self.stage {
            Stage::Dialling { began, .. } => {
                began.get_or_insert(now);
                true
            }
            Stage::Connected { .. } => true,
            Stage::Closed => {
                self.over(DisconnectReason::Local, events);
                false
            }
            Stage::Over => false,
        }
    }

    fn over(&mut self, reason: DisconnectReason, events: &mut Vec<TransportEvent>) {
        self.stage = Stage::Over;
        events.push(TransportEvent::Disconnected { connection: THE_SERVER, reason });
    }

    fn time_out(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        let silent_since = match self.stage {
            Stage::Dialling { began, .. } => began,
            Stage::Connected { heard, .. } => Some(heard),
            Stage::Closed | Stage::Over => None,
        };
        let silence = silent_since.map(|since| now.saturating_duration_since(since));
        if silence.is_some_and(|silence| silence >= CONNECTION_TIMEOUT) {
            self.over(DisconnectReason::TimedOut, events);
        }
    }

    /// The dial's current step, if `now` is the time to send it.
    fn step(&mut self, now: Instant) -> Option<&[u8]> {
        let Stage::Dialling { cookie, resend, .. } = &mut self.stage else { return None };
        if resend.is_some_and(|at| now < at) {
            return None;
        }
        *resend = Some(now + DIAL_RESEND);
        let Dial { nonce, handshake, key, .. } = &self.dial;
        let step = match cookie {
            None => UdpPacket::Hello { nonce: *nonce },
            Some(cookie) => UdpPacket::Connect {
                nonce: *nonce,
                cookie,
                handshake: *handshake,
                credential: &key.0,
            },
        };
        encoded(&step, &mut self.outgoing).ok()
    }

    /// Takes one datagram the socket gave, and answers why the connection or the dial is
    /// over if the datagram ends it.
    fn receive(
        &mut self,
        received: Received<'_>,
        now: Instant,
        events: &mut Vec<TransportEvent>,
    ) -> Option<DisconnectReason> {
        let Self { dial, stage, counters, .. } = self;
        let Received::Datagram(bytes, from) = received else {
            counters.malformed += 1;
            return None;
        };
        let Ok(packet) = UdpPacket::parse(bytes) else {
            counters.malformed += 1;
            return None;
        };
        let from_server = Peer::of(from) == dial.peer;
        let dialling = matches!(stage, Stage::Dialling { .. });
        let answers = |nonce| dialling && from_server && nonce == dial.nonce;
        match packet {
            UdpPacket::Hello { .. } | UdpPacket::Connect { .. } => counters.malformed += 1,
            UdpPacket::Cookie { nonce, cookie: given } if answers(nonce) => {
                if let Stage::Dialling { cookie, resend, .. } = stage {
                    // The first is returned at once. One more answers a hello resent before the
                    // first arrived, and is returned when the connect is resent.
                    if cookie.is_none() {
                        *resend = None;
                    }
                    *cookie = given.try_into().ok();
                }
            }
            UdpPacket::Accept { nonce, token } if answers(nonce) => {
                *stage = Stage::Connected { token, heard: now, stats: LinkStats::default() };
                events.push(TransportEvent::Connected(THE_SERVER));
            }
            UdpPacket::Refuse { nonce, refusal } if answers(nonce) => {
                let refusal = match refusal {
                    UdpRefusal::Full => Some(Refusal::Full),
                    UdpRefusal::AddressFull => Some(Refusal::AddressFull),
                    UdpRefusal::Mismatch(server) => {
                        dial.handshake.check(server).err().map(Refusal::Mismatch)
                    }
                };
                counters.stray += u64::from(refusal.is_none());
                return refusal.map(DisconnectReason::Refused);
            }
            UdpPacket::Cookie { .. } | UdpPacket::Accept { .. } | UdpPacket::Refuse { .. } => {
                counters.stray += 1;
            }
            UdpPacket::Data { .. } | UdpPacket::Close { .. } if !from_server => {
                counters.unknown += 1
            }
            UdpPacket::Data { token: given, payload } => match stage {
                Stage::Connected { token, heard, stats } if *token == given => {
                    let Ok(datagram) = Datagram::new(THE_SERVER, payload.to_vec()) else {
                        counters.malformed += 1;
                        return None;
                    };
                    *heard = now;
                    count_received(stats, payload);
                    events.push(TransportEvent::Received(datagram));
                }
                _ => counters.without_token += 1,
            },
            UdpPacket::Close { token: given } => match stage {
                Stage::Connected { token, .. } if *token == given => {
                    return Some(DisconnectReason::Remote);
                }
                _ => counters.without_token += 1,
            },
        }
        None
    }
}

#[cfg(test)]
mod tests;
