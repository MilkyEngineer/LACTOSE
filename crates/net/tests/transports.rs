//! The three transports from outside: each under the conformance suite, and what each
//! promises beyond the trait that takes a whole pair to see. The handshake's own rules are
//! proved without a socket, in `src/transport/udp/tests.rs`.

use std::collections::BTreeMap;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use lactose_core::ErrorKind;
use lactose_net::random::{Entropy, SeededEntropy, player_key};
use lactose_net::transport::{
    Impaired, ImpairedConfig, Impairment, LoopbackClient, LoopbackConfig, LoopbackDialer,
    LoopbackServer, UdpClient, UdpPacket, UdpServer, UdpServerConfig, Wait,
};
use lactose_net_host::Handshake;
use lactose_net_host::conformance::{self, Delivery, Link};
use lactose_net_host::handshake::{
    BoundaryBuildId, CookedDataHash, HandshakeMismatch, ProtocolHash,
};
use lactose_net_host::transport::{
    CONNECTION_TIMEOUT, ConnectionId, Datagram, DisconnectReason, LinkStats, PlayerKey, Refusal,
    Transport, TransportEvent,
};
use lactose_net_host::wire::{CLOSE_REPEATS, DEFAULT_CONNECTIONS_PER_ADDRESS, HELLO_BYTES};

const HANDSHAKE: Handshake =
    Handshake { protocol: ProtocolHash(1), build: BoundaryBuildId(2), cooked: CookedDataHash(3) };

const REASON: &[u8] = b"why it ended";

/// The longest any wait of these tests lasts before it fails, by what it waited for. The
/// clock under Miri runs with the steps it takes.
const BOUND: Duration = Duration::from_secs(if cfg!(miri) { 600 } else { 60 });

/// Fails once `began` lies [`BOUND`] back, with what was waited for and what had come.
#[track_caller]
fn waited(began: Instant, what: &str, so_far: &impl std::fmt::Debug) {
    assert!(began.elapsed() < BOUND, "waited {BOUND:?} for {what}, with {so_far:?}");
}

fn key(seed: u64) -> PlayerKey {
    player_key(&mut SeededEntropy::new(seed)).unwrap()
}

// ---- the links ----

/// The loopback: one server's end and the clients its dialer makes, every poll at one
/// instant. It loses nothing and keeps order.
struct LoopbackLink {
    now: Instant,
    connections: usize,
    presents: Handshake,
    dialer: Option<LoopbackDialer>,
}

impl LoopbackLink {
    fn new() -> Self {
        Self { now: Instant::now(), connections: 4, presents: HANDSHAKE, dialer: None }
    }
}

impl Link for LoopbackLink {
    type Server = LoopbackServer;
    type Client = LoopbackClient;

    fn pair(&mut self, key: PlayerKey) -> (LoopbackServer, LoopbackClient) {
        let config = LoopbackConfig { handshake: HANDSHAKE, connections: self.connections };
        let (server, dialer) = LoopbackServer::new(config);
        self.dialer = Some(dialer);
        (server, self.dial(key))
    }

    fn dial(&mut self, key: PlayerKey) -> LoopbackClient {
        let dialer = self.dialer.as_ref().expect("a pair was made");
        dialer.dial(self.presents, &key.0).expect("sixteen bytes")
    }

    fn now(&mut self) -> Instant {
        self.now
    }

    fn delivery(&self) -> Delivery {
        Delivery::Ordered
    }
}

/// UDP over the machine's own loopback address, which loses nothing at these rates and may
/// reorder, so the suite holds the transport that ships to every arrival. A datagram takes
/// real time to cross it, so each step of the instants is slept.
struct UdpLink {
    now: Instant,
    seed: u64,
    at: SocketAddr,
    connections: usize,
    per_address: usize,
    presents: Handshake,
    server: Option<SocketAddr>,
}

impl UdpLink {
    fn new() -> Self {
        Self {
            now: Instant::now(),
            seed: 0,
            at: "127.0.0.1:0".parse().expect("an address"),
            connections: 4,
            per_address: DEFAULT_CONNECTIONS_PER_ADDRESS,
            presents: HANDSHAKE,
            server: None,
        }
    }

    fn entropy(&mut self) -> Box<SeededEntropy> {
        self.seed += 1;
        Box::new(SeededEntropy::new(self.seed))
    }
}

impl Link for UdpLink {
    type Server = UdpServer;
    type Client = UdpClient;

    fn pair(&mut self, key: PlayerKey) -> (UdpServer, UdpClient) {
        let config = UdpServerConfig {
            handshake: HANDSHAKE,
            connections: self.connections,
            per_address: self.per_address,
        };
        let server = UdpServer::bind(self.at, config, self.entropy()).expect("a socket");
        self.server = Some(server.local_address());
        (server, self.dial(key))
    }

    fn dial(&mut self, key: PlayerKey) -> UdpClient {
        let server = self.server.expect("a pair was made");
        UdpClient::dial(server, self.presents, &key.0, self.entropy()).expect("a socket")
    }

    fn now(&mut self) -> Instant {
        let step = Duration::from_micros(100);
        std::thread::sleep(step);
        self.now += step;
        self.now
    }

    fn delivery(&self) -> Delivery {
        Delivery::Unordered
    }
}

/// Another link behind an impaired one at the client's end, the instants a millisecond
/// apart.
struct ImpairedLink<L> {
    link: L,
    impairment: Impairment,
    seed: u64,
    now: Instant,
}

impl<L: Link> ImpairedLink<L> {
    fn new(link: L, loss_permille: u16) -> Self {
        let impairment = Impairment {
            delay: Duration::from_millis(40),
            jitter: Duration::from_millis(10),
            loss_permille,
        };
        Self { link, impairment, seed: 7, now: Instant::now() }
    }

    fn behind(&mut self, client: L::Client) -> Impaired<L::Client> {
        self.seed += 1;
        let (send, receive) = (self.impairment, self.impairment);
        Impaired::new(client, ImpairedConfig { send, receive, seed: self.seed })
    }
}

impl<L: Link> Link for ImpairedLink<L> {
    type Server = L::Server;
    type Client = Impaired<L::Client>;

    fn pair(&mut self, key: PlayerKey) -> (L::Server, Impaired<L::Client>) {
        let (server, client) = self.link.pair(key);
        (server, self.behind(client))
    }

    fn dial(&mut self, key: PlayerKey) -> Impaired<L::Client> {
        let client = self.link.dial(key);
        self.behind(client)
    }

    fn now(&mut self) -> Instant {
        // Whatever the inner link sleeps, it sleeps here.
        self.link.now();
        self.now += Duration::from_millis(1);
        self.now
    }

    fn delivery(&self) -> Delivery {
        match self.impairment.loss_permille {
            0 => Delivery::Unordered,
            _ => Delivery::Lossy,
        }
    }
}

// ---- the suite ----

#[test]
fn the_loopback_passes_the_suite() {
    conformance::run(&mut LoopbackLink::new());
}

#[test]
#[cfg_attr(miri, ignore = "a socket")]
fn udp_passes_the_suite() {
    conformance::run(&mut UdpLink::new());
}

#[test]
fn the_impaired_link_passes_the_suite() {
    conformance::run(&mut ImpairedLink::new(LoopbackLink::new(), 0));
    conformance::run(&mut ImpairedLink::new(LoopbackLink::new(), 200));
}

#[test]
#[cfg_attr(miri, ignore = "a socket")]
fn the_impaired_link_over_udp_passes_the_suite() {
    conformance::run(&mut ImpairedLink::new(UdpLink::new(), 0));
    conformance::run(&mut ImpairedLink::new(UdpLink::new(), 200));
}

/// How a transport around the loopback is wrong.
#[derive(Clone, Copy, PartialEq)]
enum Wrong {
    /// It loses what one poll would yield past this many events.
    LosesPast(usize),
    /// It knows a peer by its key alone, so what is sent to the older of two live
    /// connections of one key goes to the newer.
    ByKey,
    /// It names a connection by one more than the greatest that is live, so the newest's name
    /// is given again after it ends.
    NamesAgain,
}

/// A wrong end over a right one. A connection's name is the caller's; the inner transport's
/// is behind it.
struct WrongEnd<T> {
    inner: T,
    wrong: Wrong,
    names: BTreeMap<ConnectionId, ConnectionId>,
}

impl<T: Transport> WrongEnd<T> {
    fn new(inner: T, wrong: Wrong) -> Self {
        Self { inner, wrong, names: BTreeMap::new() }
    }

    fn named(&mut self, inner: ConnectionId) -> ConnectionId {
        let name = match (self.wrong, self.names.last_key_value()) {
            (Wrong::NamesAgain, Some((name, _))) => ConnectionId(name.0 + 1),
            (Wrong::NamesAgain, None) => ConnectionId(1),
            _ => inner,
        };
        self.names.insert(name, inner);
        name
    }

    fn name(&self, inner: ConnectionId) -> ConnectionId {
        let mut names = self.names.iter();
        names.find(|(_, named)| **named == inner).map(|(name, _)| *name).expect("connected")
    }

    /// The inner name to act on, or one that no connection has.
    fn inner(&self, name: ConnectionId) -> ConnectionId {
        self.names.get(&name).copied().unwrap_or(ConnectionId(0))
    }
}

impl<T: Transport> Transport for WrongEnd<T> {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> lactose_core::Result<()> {
        let mut to = self.inner(to);
        let key = self.inner.player_key(to);
        if self.wrong == Wrong::ByKey && key.is_some() {
            let of_key = |inner: &&ConnectionId| self.inner.player_key(**inner) == key;
            to = *self.names.values().rfind(of_key).expect("its own");
        }
        self.inner.send(to, payload)
    }

    fn poll(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        let mut yielded = Vec::new();
        self.inner.poll(now, &mut yielded);
        if let Wrong::LosesPast(most) = self.wrong {
            yielded.truncate(most);
        }
        for event in yielded {
            events.push(match event {
                TransportEvent::Connected(connection) => {
                    TransportEvent::Connected(self.named(connection))
                }
                TransportEvent::Received(datagram) => {
                    let connection = self.name(datagram.connection);
                    let datagram = Datagram::new(connection, datagram.into_payload());
                    TransportEvent::Received(datagram.expect("it was one"))
                }
                TransportEvent::Disconnected { connection, reason } => {
                    let connection = self.name(connection);
                    self.names.remove(&connection);
                    TransportEvent::Disconnected { connection, reason }
                }
            });
        }
    }

    fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey> {
        self.inner.player_key(self.inner(connection))
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        self.inner.stats(self.inner(connection))
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        self.inner.disconnect(self.inner(connection));
    }
}

/// The loopback with a wrong end at each side.
struct WrongLink(LoopbackLink, Wrong);

impl Link for WrongLink {
    type Server = WrongEnd<LoopbackServer>;
    type Client = WrongEnd<LoopbackClient>;

    fn pair(&mut self, key: PlayerKey) -> (Self::Server, Self::Client) {
        let (server, client) = self.0.pair(key);
        (WrongEnd::new(server, self.1), WrongEnd::new(client, self.1))
    }

    fn dial(&mut self, key: PlayerKey) -> Self::Client {
        WrongEnd::new(self.0.dial(key), self.1)
    }

    fn now(&mut self) -> Instant {
        self.0.now()
    }

    fn delivery(&self) -> Delivery {
        self.0.delivery()
    }
}

#[test]
#[should_panic(expected = "a burst arrives")]
fn the_suite_catches_a_transport_that_loses_what_one_poll_yields_past_forty() {
    conformance::run(&mut WrongLink(LoopbackLink::new(), Wrong::LosesPast(40)));
}

#[test]
#[should_panic(expected = "of one key")]
fn the_suite_catches_a_transport_that_knows_a_peer_by_its_key() {
    conformance::run(&mut WrongLink(LoopbackLink::new(), Wrong::ByKey));
}

#[test]
#[should_panic(expected = "an ID is never used again")]
fn the_suite_catches_a_transport_that_gives_the_newest_id_again() {
    conformance::run(&mut WrongLink(LoopbackLink::new(), Wrong::NamesAgain));
}

/// The three above are caught for what is wrong with them and not for the end around them.
#[test]
fn the_suite_passes_the_same_end_when_nothing_is_wrong() {
    conformance::run(&mut WrongLink(LoopbackLink::new(), Wrong::LosesPast(usize::MAX)));
}

#[test]
fn the_loopback_refuses_a_dial() {
    let theirs = Handshake { build: BoundaryBuildId(9), ..HANDSHAKE };
    let mut link = LoopbackLink { presents: theirs, ..LoopbackLink::new() };
    let (mut server, mut client) = link.pair(key(1));
    conformance::refuses_a_dial(&mut link, &mut server, &mut client, mismatch(theirs));
    let mut link = LoopbackLink { connections: 0, ..LoopbackLink::new() };
    let (mut server, mut client) = link.pair(key(1));
    conformance::refuses_a_dial(&mut link, &mut server, &mut client, Refusal::Full);
}

#[test]
#[cfg_attr(miri, ignore = "a socket")]
fn udp_refuses_a_dial() {
    let theirs = Handshake { build: BoundaryBuildId(9), ..HANDSHAKE };
    let mut link = UdpLink { presents: theirs, ..UdpLink::new() };
    let (mut server, mut client) = link.pair(key(1));
    conformance::refuses_a_dial(&mut link, &mut server, &mut client, mismatch(theirs));
    for (connections, per_address, expected) in
        [(0, 4, Refusal::Full), (4, 0, Refusal::AddressFull)]
    {
        let mut link = UdpLink { connections, per_address, ..UdpLink::new() };
        let (mut server, mut client) = link.pair(key(1));
        conformance::refuses_a_dial(&mut link, &mut server, &mut client, expected);
    }
}

/// As a client of `theirs` names it.
fn mismatch(theirs: Handshake) -> Refusal {
    let mismatch: HandshakeMismatch = theirs.check(HANDSHAKE).unwrap_err();
    Refusal::Mismatch(mismatch)
}

/// A credential of another length is refused where it is given.
#[test]
#[cfg_attr(miri, ignore = "a socket")]
fn a_credential_is_a_player_key() {
    let (_server, dialer) =
        LoopbackServer::new(LoopbackConfig { handshake: HANDSHAKE, connections: 1 });
    let server = "127.0.0.1:9".parse().unwrap();
    for len in [0, 15, 17] {
        let credential = vec![0; len];
        let refused = dialer.dial(HANDSHAKE, &credential).map(|_| ()).unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::InvalidData);
        let entropy = Box::new(SeededEntropy::new(1));
        let refused = UdpClient::dial(server, HANDSHAKE, &credential, entropy).map(|_| ());
        assert_eq!(refused.unwrap_err().kind(), ErrorKind::InvalidData);
    }
}

// ---- what takes a pair ----

/// Polls both ends until each has yielded `Connected`.
fn establish<L: Link>(link: &mut L) -> (L::Server, L::Client, ConnectionId, ConnectionId) {
    let (mut server, mut client) = link.pair(key(1));
    let (began, mut at_server, mut at_client) = (Instant::now(), Vec::new(), Vec::new());
    while at_server.is_empty() || at_client.is_empty() {
        waited(began, "both ends to connect", &(&at_server, &at_client));
        server.poll(link.now(), &mut at_server);
        client.poll(link.now(), &mut at_client);
    }
    match (&at_server[..], &at_client[..]) {
        ([TransportEvent::Connected(client_id)], [TransportEvent::Connected(server_id)]) => {
            (server, client, *client_id, *server_id)
        }
        other => panic!("{other:?}"),
    }
}

/// An end that leaves: its reason as often as a close is repeated, the close, and no poll
/// after, as a network half does.
fn leave(end: &mut impl Transport, connection: ConnectionId) {
    for _ in 0..CLOSE_REPEATS {
        end.send(connection, REASON).unwrap();
    }
    end.disconnect(connection);
}

/// Polls `end` alone until its connection ends, and gives what it heard and why it ended.
fn hear<L: Link>(link: &mut L, end: &mut impl Transport) -> (Vec<Vec<u8>>, DisconnectReason) {
    let mut heard = Vec::new();
    for _ in 0..conformance::WAIT_ROUNDS {
        let mut events = Vec::new();
        end.poll(link.now(), &mut events);
        for event in events {
            match event {
                TransportEvent::Received(datagram) => heard.push(datagram.into_payload()),
                TransportEvent::Disconnected { reason, .. } => return (heard, reason),
                TransportEvent::Connected(_) => panic!("connected before"),
            }
        }
    }
    panic!("the close was not heard; before it {heard:?}");
}

fn a_leave_over_a_delay_is_heard<L: Link>(link: L) {
    let mut link = ImpairedLink::new(link, 0);
    let (mut server, mut client, _, to_server) = establish(&mut link);
    leave(&mut client, to_server);
    let said = vec![REASON.to_vec(); CLOSE_REPEATS];
    assert_eq!(hear(&mut link, &mut server), (said, DisconnectReason::Remote));
    drop(client);
}

#[test]
fn a_client_that_leaves_over_a_delay_is_heard() {
    a_leave_over_a_delay_is_heard(LoopbackLink::new());
}

#[test]
#[cfg_attr(miri, ignore = "a socket")]
fn a_client_that_leaves_over_a_delay_is_heard_over_udp() {
    a_leave_over_a_delay_is_heard(UdpLink::new());
}

/// The server's end behind the link, and the client heard over a delay of its own: its
/// close waits for the reason that is still held.
#[test]
fn a_server_that_leaves_over_a_delay_is_heard() {
    let mut link = ImpairedLink::new(LoopbackLink::new(), 0);
    let (server, mut client) = link.pair(key(1));
    let delay = link.impairment;
    let config = ImpairedConfig { send: delay, receive: delay, seed: 3 };
    let mut server = Impaired::new(server, config);
    let (began, mut events) = (Instant::now(), Vec::new());
    while events.is_empty() {
        waited(began, "the client to connect", &());
        server.poll(link.now(), &mut Vec::new());
        client.poll(link.now(), &mut events);
    }
    leave(&mut server, ConnectionId(1));
    let left = link.now;
    let said = vec![REASON.to_vec(); CLOSE_REPEATS];
    assert_eq!(hear(&mut link, &mut client), (said, DisconnectReason::Remote));
    assert!(link.now - left >= delay.delay, "the client's own delay was kept");
}

/// What an impaired link does to a datagram, by the instants: it is held for its delay to
/// the instant, reordered by its jitter, and lost at about its rate.
#[test]
fn an_impairment_is_what_it_says() {
    let start = Instant::now();
    let at = |micros: u64| start + Duration::from_micros(micros);
    let build = |send: Impairment| {
        let mut link = LoopbackLink::new();
        let (mut server, client) = link.pair(key(1));
        let config = ImpairedConfig { send, receive: Impairment::default(), seed: 1 };
        let mut client = Impaired::new(client, config);
        server.poll(start, &mut Vec::new());
        let mut events = Vec::new();
        client.poll(start, &mut events);
        assert!(matches!(events[..], [TransportEvent::Connected(_)]));
        (server, client)
    };
    let received = |server: &mut LoopbackServer| {
        let mut events = Vec::new();
        server.poll(start, &mut events);
        let payload = |event| match event {
            TransportEvent::Received(datagram) => datagram.into_payload(),
            other => panic!("{other:?}"),
        };
        events.into_iter().map(payload).collect::<Vec<_>>()
    };
    let delay = Duration::from_millis(40);
    let (mut server, mut client) = build(Impairment { delay, ..Impairment::default() });
    client.send(ConnectionId(1), &[1]).unwrap();
    client.poll(at(39_999), &mut Vec::new());
    assert!(received(&mut server).is_empty());
    client.poll(at(40_000), &mut Vec::new());
    assert_eq!(received(&mut server), [[1]]);

    let count: u16 = if cfg!(miri) { 200 } else { 5_000 };
    let sent: Vec<Vec<u8>> = (0..count).map(|index| index.to_le_bytes().to_vec()).collect();
    let jitter = Duration::from_millis(10);
    let (mut server, mut client) = build(Impairment { delay, jitter, loss_permille: 0 });
    for payload in &sent {
        client.send(ConnectionId(1), payload).unwrap();
    }
    client.poll(at(39_999), &mut Vec::new());
    assert!(received(&mut server).is_empty());
    client.poll(at(50_000), &mut Vec::new());
    let mut arrived = received(&mut server);
    assert_ne!(arrived, sent, "a jitter reorders");
    arrived.sort_unstable_by_key(|payload| u16::from_le_bytes([payload[0], payload[1]]));
    assert_eq!(arrived, sent, "and loses nothing");

    let (mut server, mut client) = build(Impairment { loss_permille: 250, ..Default::default() });
    for payload in &sent {
        client.send(ConnectionId(1), payload).unwrap();
    }
    client.poll(start, &mut Vec::new());
    let arrived = received(&mut server);
    let lost = sent.len() - arrived.len();
    assert_eq!(client.dropped(), lost as u64);
    assert!((sent.len() / 5..sent.len() * 3 / 10).contains(&lost), "{lost} of {count}");
    assert!(arrived.is_sorted_by_key(|payload| u16::from_le_bytes([payload[0], payload[1]])));
}

/// A session over the impaired link, both ends' events at every step.
fn session(seed: u64) -> Vec<String> {
    let mut link = ImpairedLink::new(LoopbackLink::new(), 100);
    link.seed = seed;
    let start = link.now;
    let (mut server, mut client, to_client, to_server) = establish(&mut link);
    let mut entropy = SeededEntropy::new(seed);
    let mut log = Vec::new();
    let steps: u32 = if cfg!(miri) { 40 } else { 200 };
    for step in 0..steps {
        let mut payload = [0; 9];
        entropy.fill(&mut payload).unwrap();
        let length = 1 + usize::from(payload[0] % 9);
        client.send(to_server, &payload[..length]).unwrap();
        server.send(to_client, &payload[..length]).unwrap();
        let mut events = Vec::new();
        client.poll(link.now(), &mut events);
        server.poll(link.now(), &mut events);
        log.push(format!("{step} at {:?}: {events:?}", link.now - start));
    }
    log
}

#[test]
fn two_runs_of_a_seed_over_the_impaired_link_are_the_same() {
    let first = session(5);
    assert_eq!(first, session(5));
    assert_ne!(first, session(6));
}

// ---- UDP's socket ----

/// Ten seconds of a peer's silence, by the instants alone.
#[test]
#[cfg_attr(miri, ignore = "a socket")]
fn a_silent_peer_times_out() {
    let mut link = UdpLink::new();
    let (mut server, mut client, at_server, at_client) = establish(&mut link);
    let last = link.now;
    let silent = |end: &mut dyn Transport, connection: ConnectionId| {
        let mut events = Vec::new();
        // The handshake ended a little before `last`.
        end.poll(last + CONNECTION_TIMEOUT - Duration::from_secs(1), &mut events);
        assert!(events.is_empty() && end.stats(connection).is_some(), "{events:?}");
        end.poll(last + CONNECTION_TIMEOUT, &mut events);
        let ended = |event: &TransportEvent| {
            matches!(event, TransportEvent::Disconnected { connection: ended, reason }
                if *ended == connection && *reason == DisconnectReason::TimedOut)
        };
        assert!(events.len() == 1 && ended(&events[0]), "{events:?}");
        assert!(end.stats(connection).is_none());
    };
    silent(&mut server, at_server);
    silent(&mut client, at_client);
}

/// A peer whose port is closed, which Windows tells the socket that sent there by an error
/// of its next read: the other peers are heard, and nobody ends but by the instants.
#[test]
#[cfg_attr(miri, ignore = "a socket")]
fn a_closed_port_ends_nobody_else() {
    for at in ["127.0.0.1:0", "[::1]:0"] {
        let mut link = UdpLink { at: at.parse().unwrap(), ..UdpLink::new() };
        let (mut server, first, at_server, to_server) = establish(&mut link);
        let mut second = link.dial(key(2));
        let (began, mut joined, mut events) = (Instant::now(), Vec::new(), Vec::new());
        while joined.is_empty() || events.is_empty() {
            waited(began, "the second client to connect", &(&joined, &events));
            server.poll(link.now(), &mut joined);
            second.poll(link.now(), &mut events);
        }
        let [TransportEvent::Connected(other)] = joined[..] else { panic!("{joined:?}") };
        drop(first);
        let (count, mut heard, mut answered) = (200u32, Vec::new(), Vec::new());
        for n in 0..count {
            server.send(at_server, b"to a closed port").unwrap();
            server.send(other, &n.to_le_bytes()).unwrap();
            second.send(to_server, &n.to_le_bytes()).unwrap();
            let began = Instant::now();
            while heard.len() <= n as usize || answered.len() <= n as usize {
                waited(began, "the other peer", &(heard.len(), answered.len(), n));
                server.poll(link.now(), &mut heard);
                second.poll(link.now(), &mut answered);
            }
        }
        let of = |event: &TransportEvent| match event {
            TransportEvent::Received(datagram) => datagram.connection,
            other => panic!("{at}: {other:?}"),
        };
        assert!(heard.iter().all(|event| of(event) == other), "{at}");
        assert!(answered.iter().all(|event| of(event) == to_server), "{at}");
        assert!(server.stats(at_server).is_some(), "{at}: the one that is gone has not ended");

        // A client whose server's port is closed.
        drop(server);
        let mut ended = Vec::new();
        for _ in 0..50 {
            second.send(to_server, b"to nobody").unwrap();
            second.wait(Duration::from_millis(1));
            second.poll(link.now(), &mut ended);
        }
        assert!(ended.is_empty(), "{at}: {ended:?}");
        second.poll(link.now + CONNECTION_TIMEOUT, &mut ended);
        let reason = DisconnectReason::TimedOut;
        assert!(
            matches!(&ended[..], [TransportEvent::Disconnected { reason: why, .. }] if *why == reason),
            "{at}: {ended:?}"
        );
    }
}

/// Nothing reads the socket of a client that is over, so what lies in it ends no wait: on
/// the platforms that wait in the socket its owner's loop would spin.
#[test]
#[cfg_attr(miri, ignore = "a socket")]
fn a_client_that_is_over_waits_as_long_as_it_is_asked() {
    let mut link = UdpLink::new();
    let (mut server, mut client, at_server, to_server) = establish(&mut link);
    let asked = Duration::from_millis(20);
    server.send(at_server, b"unread").unwrap();
    // It has arrived when it ends this.
    client.wait(Duration::from_millis(200));
    client.disconnect(to_server);
    for over in [false, true] {
        let began = Instant::now();
        client.wait(asked);
        assert!(began.elapsed() >= asked / 2, "{:?}, over: {over}", began.elapsed());
        client.poll(link.now(), &mut Vec::new());
    }
}

/// What a stranger's socket is answered: a cookie for a hello, and nothing else, whatever
/// its length, a datagram longer than any there is among them.
#[test]
#[cfg_attr(miri, ignore = "a socket")]
fn a_stranger_is_answered_a_cookie_and_nothing_else() {
    let mut link = UdpLink::new();
    let (mut server, _client, ..) = establish(&mut link);
    let stranger = UdpSocket::bind("127.0.0.1:0").unwrap();
    let mut hello = Vec::new();
    UdpPacket::Hello { nonce: 1 }.encode(&mut hello).unwrap();
    let (before, mut others) = (server.counters().malformed, 0);
    for length in [1, 8, HELLO_BYTES - 1, HELLO_BYTES + 1, 1232, 1233, 1234, 4000] {
        let mut datagram = hello.clone();
        datagram.resize(length, 0);
        stranger.send_to(&datagram, server.local_address()).unwrap();
        others += 1;
    }
    stranger.send_to(&hello, server.local_address()).unwrap();
    stranger.set_nonblocking(true).unwrap();
    let (began, mut answer) = (Instant::now(), [0; 2000]);
    let (length, from) = loop {
        waited(began, "the cookie and the counts", &server.counters());
        server.poll(link.now(), &mut Vec::new());
        if server.counters().malformed - before < others {
            continue;
        }
        if let Ok(answered) = stranger.recv_from(&mut answer) {
            break answered;
        }
    };
    assert_eq!(from, server.local_address());
    assert!(matches!(UdpPacket::parse(&answer[..length]), Ok(UdpPacket::Cookie { nonce: 1, .. })));
    for _ in 0..50 {
        server.poll(link.now(), &mut Vec::new());
    }
    assert!(stranger.recv_from(&mut answer).is_err(), "one answer");
}
