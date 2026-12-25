//! The handshake, its caps and its counters, over the two ends without their sockets: each
//! datagram is handed over by hand, from any address the test likes. What takes a socket is
//! in `tests/transports.rs`.

use lactose_net_host::handshake::{
    BoundaryBuildId, CookedDataHash, HandshakeMismatch, ProtocolHash,
};
use lactose_net_host::transport::MAX_DATAGRAM_BYTES;
use lactose_net_host::wire::{COOKIE_REPLY_BYTES, HELLO_BYTES, TRANSPORT_HEADROOM_BYTES};

use super::*;
use crate::random::{Draws, SeededEntropy, player_key as draw_key};

const HANDSHAKE: Handshake =
    Handshake { protocol: ProtocolHash(1), build: BoundaryBuildId(2), cooked: CookedDataHash(3) };

const LONGEST: usize = MAX_DATAGRAM_BYTES + TRANSPORT_HEADROOM_BYTES + 1;

fn key(seed: u64) -> PlayerKey {
    draw_key(&mut SeededEntropy::new(seed)).unwrap()
}

/// One of many addresses, none of which anything is sent to.
fn host(index: u32) -> SocketAddr {
    SocketAddr::new(Ipv4Addr::from(0x0a00_0000 + index).into(), 4000)
}

fn bytes(packet: &UdpPacket<'_>) -> Vec<u8> {
    let mut bytes = Vec::new();
    packet.encode(&mut bytes).unwrap();
    bytes
}

/// Events have no equality; what they print is all they hold.
#[track_caller]
fn assert_events(events: &[TransportEvent], expected: &[TransportEvent]) {
    assert_eq!(format!("{events:?}"), format!("{expected:?}"));
}

/// A server's end and the time it is at.
struct Table {
    end: ServerEnd,
    now: Instant,
    events: Vec<TransportEvent>,
}

/// What a server holds and has counted for its connections, to compare before and after.
#[derive(PartialEq, Debug)]
struct Held {
    connections: Vec<(ConnectionId, u64, Instant, LinkStats)>,
    tokens: usize,
    seats: usize,
    closed: usize,
    ended: usize,
    last: u32,
}

impl Table {
    fn seeded(connections: usize, per_address: usize, seed: u64) -> Self {
        let config = UdpServerConfig { handshake: HANDSHAKE, connections, per_address };
        let entropy = Box::new(SeededEntropy::new(seed));
        let mut end = ServerEnd::new(config, entropy).unwrap();
        let now = Instant::now();
        end.begin(now, &mut Vec::new());
        Self { end, now, events: Vec::new() }
    }

    fn new(connections: usize, per_address: usize) -> Self {
        Self::seeded(connections, per_address, 1)
    }

    /// Steps the time by a poll that reads nothing.
    fn pass(&mut self, time: Duration) {
        self.now += time;
        self.end.begin(self.now, &mut self.events);
        self.end.time_out(self.now, &mut self.events);
    }

    fn give(&mut self, bytes: &[u8], from: SocketAddr) -> Option<Vec<u8>> {
        let received = Received::Datagram(bytes, from);
        let (to, answer) = self.end.receive(received, self.now, &mut self.events)?;
        assert_eq!(to, from, "an answer goes where its datagram came from");
        Some(answer.to_vec())
    }

    fn cookie(&mut self, nonce: u64, from: SocketAddr) -> [u8; COOKIE_BYTES] {
        let answer = self.give(&bytes(&UdpPacket::Hello { nonce }), from).expect("a cookie");
        match UdpPacket::parse(&answer) {
            Ok(UdpPacket::Cookie { nonce: answered, cookie }) if answered == nonce => {
                cookie.try_into().unwrap()
            }
            other => panic!("a hello answered with {other:?}"),
        }
    }

    /// A whole dial, and the token or the refusal it ends in.
    fn dial(&mut self, nonce: u64, key: PlayerKey, from: SocketAddr) -> Result<u64, UdpRefusal> {
        let cookie = self.cookie(nonce, from);
        let answer = self.give(&connect(nonce, &cookie, key), from).expect("an answer");
        match UdpPacket::parse(&answer) {
            Ok(UdpPacket::Accept { token, .. }) => Ok(token),
            Ok(UdpPacket::Refuse { refusal, .. }) => Err(refusal),
            other => panic!("a connect answered with {other:?}"),
        }
    }

    fn held(&self) -> Held {
        let connections = self.end.connections.iter();
        Held {
            connections: connections
                .map(|(&id, live)| (id, live.token, live.heard, live.stats))
                .collect(),
            tokens: self.end.tokens.len(),
            seats: self.end.seats.len(),
            closed: self.end.closed.len(),
            ended: self.end.ended.len(),
            last: self.end.last,
        }
    }

    fn holds_nothing(&self) -> bool {
        let none =
            Held { connections: Vec::new(), tokens: 0, seats: 0, closed: 0, ended: 0, last: 0 };
        self.held() == none && self.events.is_empty()
    }
}

type Result<T, E = lactose_core::Error> = core::result::Result<T, E>;

fn connect(nonce: u64, cookie: &[u8], key: PlayerKey) -> Vec<u8> {
    bytes(&UdpPacket::Connect { nonce, cookie, handshake: HANDSHAKE, credential: &key.0 })
}

/// Two thousand addresses, or forty under Miri, say hello and connect with a cookie that is
/// not theirs: the server has a cookie for each and holds as much as before.
#[test]
fn nothing_is_kept_before_a_cookie_returns() {
    let mut table = Table::new(4, 4);
    let forged = [0x5a; COOKIE_BYTES];
    let hosts = if cfg!(miri) { 40 } else { 2_000 };
    for index in 0..hosts {
        table.cookie(u64::from(index), host(index));
        assert_eq!(table.give(&connect(1, &forged, key(1)), host(index)), None);
    }
    assert!(table.holds_nothing(), "{:?}", table.held());
    assert_eq!(table.end.counters.bad_cookie, u64::from(hosts));
    assert!(table.end.outgoing.capacity() < 4 * LONGEST);
    // And what does return its cookie is kept, or the count above proves nothing.
    table.dial(1, key(1), host(0)).unwrap();
    assert!(!table.holds_nothing());
}

/// Every first byte with every length up to one over the longest, filled three ways, and
/// every datagram of the table: an address that returned no cookie is sent nothing larger
/// than it sent, and only a hello is answered at all.
#[test]
fn no_answer_before_the_cookie_is_larger_than_its_datagram() {
    let mut table = Table::new(4, 4);
    let mut draws = Draws::new(3);
    let mut answered = 0;
    let lengths =
        if cfg!(miri) { (0..LONGEST).step_by(241).collect() } else { Vec::from_iter(0..=LONGEST) };
    for kind in (0..=0x10u8).chain([0x7f, 0xff]) {
        for &length in &lengths {
            for fill in 0..3 {
                let mut datagram: Vec<u8> = match fill {
                    0 => vec![0; length],
                    1 => vec![0xff; length],
                    _ => (0..length).map(|_| draws.word() as u8).collect(),
                };
                if let Some(first) = datagram.first_mut() {
                    *first = kind;
                }
                if let Some(answer) = table.give(&datagram, host(9)) {
                    assert!(answer.len() <= length, "{} for {length} of {kind}", answer.len());
                    answered += 1;
                }
            }
        }
    }
    let hello = bytes(&UdpPacket::Hello { nonce: 1 });
    assert_eq!(hello.len(), HELLO_BYTES);
    assert_eq!(table.give(&hello, host(9)).map(|answer| answer.len()), Some(COOKIE_REPLY_BYTES));
    let forged = [7; COOKIE_BYTES];
    for packet in [
        UdpPacket::Cookie { nonce: 1, cookie: &forged },
        UdpPacket::Connect { nonce: 1, cookie: &forged, handshake: HANDSHAKE, credential: &[] },
        UdpPacket::Connect {
            nonce: 1,
            cookie: &forged,
            handshake: HANDSHAKE,
            credential: &[0; 64],
        },
        UdpPacket::Accept { nonce: 1, token: 2 },
        UdpPacket::Refuse { nonce: 1, refusal: UdpRefusal::Mismatch(HANDSHAKE) },
        UdpPacket::Refuse { nonce: 1, refusal: UdpRefusal::Full },
        UdpPacket::Data { token: 1, payload: &[0; MAX_DATAGRAM_BYTES] },
        UdpPacket::Close { token: 1 },
    ] {
        assert_eq!(table.give(&bytes(&packet), host(9)), None, "{packet:?}");
    }
    // Of the filled ones only the hello padded with zeroes parses as one.
    assert_eq!(answered, u32::from(lengths.contains(&HELLO_BYTES)));
    assert!(table.holds_nothing(), "{:?}", table.held());
}

#[test]
fn a_cookie_is_its_addresss_its_times_and_its_keys() {
    let mut table = Table::new(8, 8);
    let cookie = table.cookie(1, host(1));
    let refused = |table: &mut Table, cookie: &[u8], from: SocketAddr, whose: &str| {
        let (before, counted) = (table.held(), table.end.counters.bad_cookie);
        assert_eq!(table.give(&connect(1, cookie, key(1)), from), None, "{whose}");
        assert_eq!(table.held(), before, "{whose}");
        assert_eq!(table.end.counters.bad_cookie, counted + 1, "{whose}");
    };
    refused(&mut table, &cookie, host(2), "another address");
    let port = SocketAddr::new(host(1).ip(), host(1).port() + 1);
    refused(&mut table, &cookie, port, "another port");
    let theirs = Table::seeded(8, 8, 2).cookie(1, host(1));
    refused(&mut table, &theirs, host(1), "another server's key");
    for bit in [0, 100, 255] {
        let mut changed = cookie;
        changed[bit / 8] ^= 1 << (bit % 8);
        refused(&mut table, &changed, host(1), "a changed bit");
    }
    // One made in the count before this one is honoured, and one made before that is not.
    table.pass(Duration::from_secs(2 * COOKIE_SECONDS) - Duration::from_millis(1));
    assert!(table.give(&connect(1, &cookie, key(1)), host(1)).is_some());
    let mut table = Table::new(8, 8);
    let cookie = table.cookie(1, host(1));
    table.pass(Duration::from_secs(2 * COOKIE_SECONDS));
    refused(&mut table, &cookie, host(1), "an older time");
}

#[test]
fn a_datagram_without_its_connections_token_changes_nothing() {
    let mut table = Table::new(8, 8);
    let token = table.dial(1, key(1), host(1)).unwrap();
    let theirs = table.dial(1, key(2), host(2)).unwrap();
    table.events.clear();
    table.now += Duration::from_secs(1);
    let before = table.held();
    for (wrong, from) in [(theirs, host(1)), (token, host(2)), (token ^ 1, host(1)), (0, host(1))] {
        for packet in [
            UdpPacket::Data { token: wrong, payload: b"forged" },
            UdpPacket::Close { token: wrong },
        ] {
            assert_eq!(table.give(&bytes(&packet), from), None);
        }
    }
    assert_eq!(table.end.counters.without_token, 8);
    for packet in [UdpPacket::Data { token, payload: b"forged" }, UdpPacket::Close { token }] {
        assert_eq!(table.give(&bytes(&packet), host(3)), None);
    }
    assert_eq!(table.end.counters.unknown, 2);
    assert_eq!(table.held(), before);
    assert_events(&table.events, &[]);
    // With its token it is heard, or the rest proves nothing.
    table.give(&bytes(&UdpPacket::Data { token, payload: b"own" }), host(1));
    assert!(
        matches!(&table.events[..], [TransportEvent::Received(own)] if own.payload() == b"own")
    );
    assert_ne!(table.held(), before);
}

#[test]
fn a_repeated_connect_is_answered_alike_and_makes_one_connection() {
    let mut table = Table::new(8, 8);
    let cookie = table.cookie(1, host(1));
    let first = table.give(&connect(1, &cookie, key(1)), host(1)).expect("an accept");
    let before = table.held();
    for _ in 0..5 {
        table.now += Duration::from_millis(250);
        assert_eq!(table.give(&connect(1, &cookie, key(1)), host(1)).as_ref(), Some(&first));
    }
    assert_events(&table.events, &[TransportEvent::Connected(ConnectionId(1))]);
    assert_eq!(table.held(), before, "a repeat does not count as hearing the peer");
    assert_eq!(table.end.counters.repeated, 5);
    // Another nonce from the same address and port is another dial.
    assert!(table.dial(2, key(1), host(1)).is_ok());
    assert_eq!(table.end.connections.len(), 2);
}

/// However it ended, and for as long as its cookie is honoured.
#[test]
fn a_connect_that_repeats_an_ended_connection_is_dropped() {
    for by_its_owner in [true, false] {
        let mut table = Table::new(8, 8);
        // The cookie is made at the start of its count and the connection ends at once, so
        // both last two counts from here.
        let cookie = table.cookie(1, host(1));
        let accept = table.give(&connect(1, &cookie, key(1)), host(1)).expect("an accept");
        let Ok(UdpPacket::Accept { token, .. }) = UdpPacket::parse(&accept) else { panic!() };
        if by_its_owner {
            table.end.forget(ConnectionId(1)).expect("it was live");
        } else {
            table.give(&bytes(&UdpPacket::Close { token }), host(1));
        }
        for _ in 0..15 {
            table.pass(Duration::from_secs(1));
            assert_eq!(table.give(&connect(1, &cookie, key(1)), host(1)), None);
        }
        assert_eq!(table.end.counters.repeated, 15);
        assert_eq!(table.end.connections.len(), 0);
        assert_eq!(table.end.last, 1, "no second connection was ever made");
        table.pass(Duration::from_secs(1));
        assert_eq!(table.end.closed.len(), 0, "it is forgotten with its cookie");
        assert_eq!(table.give(&connect(1, &cookie, key(1)), host(1)), None);
        assert_eq!(table.end.counters.bad_cookie, 1);
        // Its player dials anew.
        assert!(table.dial(2, key(1), host(1)).is_ok());
    }
}

#[test]
#[cfg_attr(miri, ignore = "a thousand dials, each of which hashes, on one thread")]
fn what_is_remembered_of_ended_connections_is_bounded() {
    let mut table = Table::new(8, 8);
    let extra = 10;
    let count = MAX_CLOSED_REMEMBERED as u32 + extra;
    for index in 0..count {
        table.dial(1, key(1), host(index)).unwrap();
        table.end.forget(ConnectionId(index + 1)).unwrap();
    }
    assert_eq!(table.end.closed.len(), MAX_CLOSED_REMEMBERED);
    let oldest = table.end.closed.front().unwrap().peer;
    assert!(oldest == Peer::of(host(extra)), "the oldest go first");
}

/// Four keys of one address dial twice each: they hold four of the server's cap, so that a
/// fifth key from elsewhere still finds a seat and a ninth does not.
#[test]
fn the_caps_count_keys_and_not_connections() {
    let mut table = Table::new(8, 4);
    for nonce in [1, 2] {
        for player in 0..4 {
            let from = SocketAddr::new(host(1).ip(), 4000 + player as u16);
            table.dial(nonce, key(player), from).unwrap();
        }
    }
    assert_eq!(table.end.connections.len(), 8);
    assert_eq!(table.dial(3, key(0), host(1)), Err(UdpRefusal::Full), "a third of one key");
    assert_eq!(table.dial(4, key(4), host(1)), Err(UdpRefusal::AddressFull));
    for player in 4..8 {
        table.dial(1, key(player), host(player as u32)).unwrap();
    }
    assert_eq!(table.dial(1, key(8), host(8)), Err(UdpRefusal::Full));
    assert_eq!(table.dial(5, key(8), host(1)), Err(UdpRefusal::Full), "the server's cap is first");
}

/// Eight seats, all taken, and one player's link drops: its new dial is accepted while the
/// dead connection stands, and the dead one times out by itself.
#[test]
fn a_dropped_player_takes_its_seat_back_on_a_full_server() {
    let mut table = Table::new(8, 1);
    let tokens: Vec<u64> =
        (0..8).map(|player| table.dial(1, key(player), host(player as u32)).unwrap()).collect();
    table.pass(Duration::from_secs(5));
    for (player, &token) in tokens.iter().enumerate().skip(1) {
        table.give(&bytes(&UdpPacket::Data { token, payload: b"here" }), host(player as u32));
    }
    assert_eq!(table.dial(1, key(9), host(9)), Err(UdpRefusal::Full));
    // From another address, as a link that dropped may well come back.
    table.dial(2, key(0), host(20)).unwrap();
    table.events.clear();
    table.pass(Duration::from_secs(5));
    let reason = DisconnectReason::TimedOut;
    let connection = ConnectionId(1);
    assert_events(&table.events, &[TransportEvent::Disconnected { connection, reason }]);
    assert_eq!(table.end.connections.len(), 8);
    assert_eq!(table.dial(1, key(9), host(9)), Err(UdpRefusal::Full));
}

/// By the first 64 bits an IPv6 host's neighbours share its cap; IPv4 addresses mapped
/// into IPv6 ones do not share one.
#[test]
fn an_address_is_its_place() {
    let six = |text: &str| Peer::of(SocketAddr::new(text.parse::<Ipv6Addr>().unwrap().into(), 1));
    let four = |text: &str| Peer::of(SocketAddr::new(text.parse::<Ipv4Addr>().unwrap().into(), 2));
    assert!(six("2001:db8:0:1::1").place() == six("2001:db8:0:1:ffff::2").place());
    assert!(six("2001:db8:0:1::1").place() != six("2001:db8:0:2::1").place());
    assert!(six("::ffff:192.0.2.1").place() == four("192.0.2.1").place());
    assert!(six("::ffff:192.0.2.1").place() != six("::ffff:192.0.2.2").place());
    assert!(four("192.0.2.1").place() != four("192.0.2.2").place());
    assert!(six("64:ff9b::192.0.2.1").place() == six("64:ff9b::192.0.2.2").place());
    assert!(six("::ffff:192.0.2.1") != four("192.0.2.1"), "a port tells peers apart");
}

/// The checks of a connect in the order the wire states: each alone decides when every one
/// after it would refuse too.
#[test]
fn a_connect_is_refused_by_the_first_check_that_fails() {
    let mut table = Table::new(1, 1);
    table.dial(1, key(1), host(1)).unwrap();
    let cookie = table.cookie(2, host(2));
    let other = Handshake { build: BoundaryBuildId(9), ..HANDSHAKE };
    let give = |table: &mut Table, cookie: &[u8], credential: &[u8], handshake| {
        let connect = UdpPacket::Connect { nonce: 2, cookie, handshake, credential };
        table.give(&bytes(&connect), host(2))
    };
    assert_eq!(give(&mut table, &[0; 32], &[], other), None);
    assert_eq!((table.end.counters.bad_cookie, table.end.counters.malformed), (1, 0));
    assert_eq!(give(&mut table, &cookie, &[], other), None);
    assert_eq!((table.end.counters.bad_cookie, table.end.counters.malformed), (1, 1));
    let refused = |refusal| Some(bytes(&UdpPacket::Refuse { nonce: 2, refusal }));
    let mismatch = refused(UdpRefusal::Mismatch(HANDSHAKE));
    assert_eq!(give(&mut table, &cookie, &key(2).0, other), mismatch, "the server's whole");
    assert_eq!(give(&mut table, &cookie, &key(2).0, HANDSHAKE), refused(UdpRefusal::Full));
    assert_eq!(table.end.connections.len(), 1);
}

struct NoEntropy(u32);

impl Entropy for NoEntropy {
    fn fill(&mut self, bytes: &mut [u8]) -> lactose_core::Result<()> {
        self.0 = self.0.checked_sub(1).ok_or_else(no_connection)?;
        bytes.fill(4);
        Ok(())
    }
}

/// A source that fails, or repeats itself to one peer, gives no token: the connect is
/// dropped and counted, and nothing is kept.
#[test]
fn a_connect_without_a_token_is_dropped() {
    let mut table = Table::new(8, 8);
    table.end.entropy = Box::new(NoEntropy(2));
    table.dial(1, key(1), host(1)).unwrap();
    for nonce in [2, 3] {
        let cookie = table.cookie(nonce, host(1));
        assert_eq!(table.give(&connect(nonce, &cookie, key(1)), host(1)), None);
    }
    assert_eq!(table.end.counters.without_entropy, 2);
    assert_eq!((table.end.connections.len(), table.end.last), (1, 1));
}

/// A client's end, and the server's it dials, joined by hand.
struct Dialler {
    end: ClientEnd,
    own: SocketAddr,
    events: Vec<TransportEvent>,
}

const SERVER: u32 = 0xffff;

impl Dialler {
    fn new(seed: u64) -> Self {
        let entropy = Box::new(SeededEntropy::new(seed));
        let server = Peer::of(host(SERVER));
        let end = ClientEnd::new(server, HANDSHAKE, &key(seed).0, entropy).unwrap();
        Self { end, own: host(seed as u32), events: Vec::new() }
    }

    /// One poll that reads `datagrams`, as `UdpClient::poll` is.
    fn poll(&mut self, now: Instant, datagrams: &[(Vec<u8>, SocketAddr)]) -> Option<Vec<u8>> {
        if !self.end.begin(now, &mut self.events) {
            return None;
        }
        let ended = datagrams.iter().find_map(|(bytes, from)| {
            self.end.receive(Received::Datagram(bytes, *from), now, &mut self.events)
        });
        match ended {
            Some(reason) => self.end.over(reason, &mut self.events),
            None => self.end.time_out(now, &mut self.events),
        }
        self.end.step(now).map(<[u8]>::to_vec)
    }
}

/// Nobody answers: the hello every 250 ms, and an end at ten seconds, once.
#[test]
fn a_dial_that_nobody_answers_gives_up() {
    let mut client = Dialler::new(1);
    let began = Instant::now();
    let mut sent = Vec::new();
    for tick in 0..1_100u32 {
        let time = Duration::from_millis(10) * tick;
        if let Some(datagram) = client.poll(began + time, &[]) {
            sent.push((time, datagram));
        }
        let over = time >= CONNECTION_TIMEOUT;
        assert_eq!(client.events.len(), usize::from(over), "at {time:?}");
    }
    let reason = DisconnectReason::TimedOut;
    assert_events(
        &client.events,
        &[TransportEvent::Disconnected { connection: THE_SERVER, reason }],
    );
    assert_eq!(sent.len(), 40);
    for (index, (time, datagram)) in sent.iter().enumerate() {
        assert_eq!(*time, DIAL_RESEND * index as u32);
        assert_eq!(datagram, &bytes(&UdpPacket::Hello { nonce: client.end.dial.nonce }));
    }
}

/// A server that gives a cookie and never an answer: the dial's ten seconds are the whole
/// dial's.
#[test]
fn a_dial_with_a_cookie_gives_up_as_soon() {
    let mut client = Dialler::new(1);
    let began = Instant::now();
    let nonce = client.end.dial.nonce;
    client.poll(began, &[]);
    let cookie = bytes(&UdpPacket::Cookie { nonce, cookie: &[1; 32] });
    let returned = client.poll(began + Duration::from_secs(9), &[(cookie, host(SERVER))]);
    let expected = connect(nonce, &[1; 32], key(1));
    assert_eq!(returned, Some(expected), "the first cookie is returned at once");
    assert_eq!(client.poll(began + Duration::from_secs(10), &[]), None);
    assert!(matches!(
        client.events[..],
        [TransportEvent::Disconnected { reason: DisconnectReason::TimedOut, .. }]
    ));
}

/// Everything a client drops while it dials and after, by whose count it is.
#[test]
fn a_client_drops_what_is_not_its_servers_answer() {
    let mut client = Dialler::new(1);
    let now = Instant::now();
    let nonce = client.end.dial.nonce;
    let cookie = |nonce| bytes(&UdpPacket::Cookie { nonce, cookie: &[1; 32] });
    let accept = |nonce, token| bytes(&UdpPacket::Accept { nonce, token });
    let refuse = |refusal| bytes(&UdpPacket::Refuse { nonce, refusal });
    let server = host(SERVER);
    let hello = client.poll(now, &[]);
    let strays = [
        (cookie(nonce ^ 1), server),
        (cookie(nonce), host(2)),
        (accept(nonce ^ 1, 5), server),
        (accept(nonce, 5), host(2)),
        (refuse(UdpRefusal::Full), host(2)),
        (refuse(UdpRefusal::Mismatch(HANDSHAKE)), server),
    ];
    assert_eq!(client.poll(now, &strays), None, "nothing to send before the resend");
    assert_eq!(client.end.counters.stray, 6);
    assert_events(&client.events, &[]);
    assert_eq!(client.poll(now + DIAL_RESEND, &[]), hello);
    client.poll(now, &[(accept(nonce, 5), server)]);
    assert_events(&client.events, &[TransportEvent::Connected(THE_SERVER)]);
    let late = [
        (cookie(nonce), server),
        (accept(nonce, 6), server),
        (refuse(UdpRefusal::Full), server),
        (bytes(&UdpPacket::Data { token: 6, payload: b"forged" }), server),
        (bytes(&UdpPacket::Close { token: 6 }), server),
        (bytes(&UdpPacket::Data { token: 5, payload: b"forged" }), host(2)),
        (bytes(&UdpPacket::Close { token: 5 }), host(2)),
        (bytes(&UdpPacket::Hello { nonce }), server),
        (vec![0], server),
    ];
    assert_eq!(client.poll(now, &late), None);
    assert_eq!(client.events.len(), 1);
    let expected =
        UdpCounters { stray: 9, without_token: 2, unknown: 2, malformed: 2, ..Default::default() };
    assert_eq!(client.end.counters, expected);
    client.poll(now, &[(bytes(&UdpPacket::Data { token: 5, payload: b"own" }), server)]);
    assert!(
        matches!(&client.events[1..], [TransportEvent::Received(own)] if own.payload() == b"own")
    );
}

/// A client reports the first hash that differs, by its own comparison.
#[test]
fn a_mismatch_is_named_by_the_client() {
    let mut client = Dialler::new(1);
    let nonce = client.end.dial.nonce;
    let theirs = Handshake { cooked: CookedDataHash(9), ..HANDSHAKE };
    let refusal = UdpRefusal::Mismatch(theirs);
    client.poll(Instant::now(), &[(bytes(&UdpPacket::Refuse { nonce, refusal }), host(SERVER))]);
    let named: HandshakeMismatch = HANDSHAKE.check(theirs).unwrap_err();
    let reason = DisconnectReason::Refused(Refusal::Mismatch(named));
    assert_events(
        &client.events,
        &[TransportEvent::Disconnected { connection: THE_SERVER, reason }],
    );
}

/// Three clients dial, lose some of their datagrams by a seed, and one leaves: every
/// datagram either end made, in order.
fn session(seed: u64) -> Vec<Vec<u8>> {
    let mut table = Table::seeded(8, 8, seed);
    let mut draws = Draws::new(seed);
    let mut clients: Vec<Dialler> = (1..=3).map(|index| Dialler::new(seed + index)).collect();
    let mut inbox: Vec<Vec<(Vec<u8>, SocketAddr)>> = vec![Vec::new(); 3];
    let mut made = Vec::new();
    for _ in 0..200 {
        table.pass(Duration::from_millis(20));
        for (client, inbox) in clients.iter_mut().zip(&mut inbox) {
            let datagrams = std::mem::take(inbox);
            let Some(step) = client.poll(table.now, &datagrams) else { continue };
            made.push(step.clone());
            if draws.below(3) == 0 {
                continue;
            }
            if let Some(answer) = table.give(&step, client.own) {
                made.push(answer.clone());
                if draws.below(3) != 0 {
                    inbox.push((answer, host(SERVER)));
                }
            }
        }
    }
    let connected = |client: &Dialler| matches!(client.events[..], [TransportEvent::Connected(_)]);
    assert!(clients.iter().all(connected), "each connects within the four seconds");
    assert_eq!(table.end.connections.len(), 3);
    made
}

#[test]
fn two_runs_of_a_seed_make_the_same_datagrams() {
    let first = session(5);
    assert_eq!(first, session(5));
    assert_ne!(first, session(6));
}
