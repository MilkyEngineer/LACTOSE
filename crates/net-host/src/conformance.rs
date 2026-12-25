//! The conformance suite of [`Transport`]: the trait's contract as checks, which the test
//! of every implementation runs over the ends a [`Link`] makes. An implementation that
//! passes is one `lactose-net` can run on with nothing else known of it; what an
//! implementation promises beyond the trait (the handshake of the engine's own UDP
//! transport, its caps, its timeout) is proved by that implementation's own tests.
//!
//! Each check builds a fresh pair through [`Link::pair`], drives the ends by `poll`, and
//! panics with the rule it found broken: the functions are for tests, and nothing that
//! ships calls them. [`run`] is every check that needs no more than a link.
//!
//! What the suite expects to arrive is the link's own answer, [`Link::delivery`]. A link
//! that answers [`Delivery::Lossy`] is held only to "whatever arrives is whole and was
//! sent", so the test of a transport that ships answers [`Delivery::Unordered`] at the
//! least over a link that loses nothing (UDP on the loopback address), or the suite
//! proves that a connection is made and never that a datagram crosses it.
//!
//! What the suite does not reach: a timeout, which an implementation's own test reaches
//! by the instants it gives; and the order in which one `poll` yields the events of
//! different connections, which each implementation states and its own test holds.

use crate::transport::{
    ConnectionId, DisconnectReason, MAX_DATAGRAM_BYTES, PlayerKey, Refusal, Transport,
    TransportEvent,
};
use lactose_core::ErrorKind;
use std::time::Instant;

/// How many times a check polls its ends, each poll at a [`Link::now`], before it says
/// that an event never came.
pub const WAIT_ROUNDS: usize = 2_000;

/// What a link does with the datagrams it is given, which is what the checks then expect
/// of it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Delivery {
    /// Every datagram arrives once, in the order it was sent, and an end is told that its
    /// peer closed: a loopback.
    Ordered,
    /// Every datagram arrives once, in any order, and an end is told that its peer
    /// closed, after every datagram the peer sent before it closed: UDP on the loopback
    /// address, and a link that delays without losing.
    Unordered,
    /// The link drops or duplicates. The checks expect no arrival, and hold whatever
    /// arrives to the contract.
    Lossy,
}

/// How many datagrams a burst of the suite sends each way with no poll between them: far
/// more than one poll is given by any other check, and few enough for the receive buffer a
/// socket has by default on every platform (Linux's holds some two hundred this small).
const BURST: u8 = 48;

/// How many bursts follow one another, each sent when the one before it has arrived.
const BURSTS: u8 = 4;

/// The implementation under test: how its ends are made, and how its time passes.
pub trait Link {
    /// The end that accepts connections.
    type Server: Transport;
    /// The end that dials.
    type Client: Transport;

    /// A server's transport and a client's whose dial to it presents `key`, neither
    /// polled yet. Called once by each check, first.
    fn pair(&mut self, key: PlayerKey) -> (Self::Server, Self::Client);

    /// Another client's transport, not polled yet, whose dial presents `key` to the server
    /// the last [`pair`](Self::pair) made. The key may have a live connection already: that
    /// server admits two keys and a second live connection of either, or it fails [`run`].
    fn dial(&mut self, key: PlayerKey) -> Self::Client;

    /// The time of the next poll of an end, never earlier than the last it answered:
    /// called before every poll, and where the link's time passes. A loopback answers
    /// one instant every time; a socket's test sleeps a part of a millisecond and reads
    /// the clock; a link whose time is its test's advances it.
    fn now(&mut self) -> Instant;

    /// What the link does with the datagrams it is given.
    fn delivery(&self) -> Delivery;
}

/// One end of a pair, with every event it has yielded.
struct End<T> {
    transport: T,
    peer: ConnectionId,
    events: Vec<TransportEvent>,
}

impl<T: Transport> End<T> {
    fn poll(&mut self, now: Instant) {
        self.transport.poll(now, &mut self.events);
    }

    /// The payloads received on `connection`, in the order they were yielded.
    fn received_on(&self, connection: ConnectionId) -> Vec<&[u8]> {
        self.events
            .iter()
            .filter_map(|event| match event {
                TransportEvent::Received(datagram) if datagram.connection == connection => {
                    Some(datagram.payload())
                }
                _ => None,
            })
            .collect()
    }

    /// The payloads received from the peer, in the order they were yielded.
    fn received(&self) -> Vec<&[u8]> {
        self.received_on(self.peer)
    }

    fn disconnected_on(&self, connection: ConnectionId) -> Option<DisconnectReason> {
        self.events.iter().find_map(|event| match event {
            TransportEvent::Disconnected { connection: ended, reason } if *ended == connection => {
                Some(*reason)
            }
            _ => None,
        })
    }

    fn disconnected(&self) -> Option<DisconnectReason> {
        self.disconnected_on(self.peer)
    }

    /// Every connection the end has yielded `Connected` for, in the order yielded.
    fn connections(&self) -> Vec<ConnectionId> {
        self.events
            .iter()
            .filter_map(|event| match event {
                TransportEvent::Connected(connection) => Some(*connection),
                _ => None,
            })
            .collect()
    }

    /// The order of the one connection's events.
    fn assert_ordered(&self, what: &str) {
        assert_ordered(&self.events, &[self.peer], what);
    }
}

/// The order of each connection's events: `Connected` first and once, `Received` only
/// after it and before `Disconnected`, `Disconnected` last and once; no datagram over the
/// limit or empty; and no event of a connection that is not one of `known`.
fn assert_ordered(events: &[TransportEvent], known: &[ConnectionId], what: &str) {
    #[derive(Clone, Copy, PartialEq)]
    enum Stage {
        Unseen,
        Connected,
        Ended,
    }
    let mut stages = vec![Stage::Unseen; known.len()];
    for event in events {
        let connection = match event {
            TransportEvent::Connected(connection) => *connection,
            TransportEvent::Received(datagram) => datagram.connection,
            TransportEvent::Disconnected { connection, .. } => *connection,
        };
        let Some(at) = known.iter().position(|known| *known == connection) else {
            panic!("{what}: {event:?} names a connection the end never made");
        };
        assert!(stages[at] != Stage::Ended, "{what}: {event:?} after `Disconnected`");
        match event {
            TransportEvent::Connected(_) => {
                assert!(stages[at] == Stage::Unseen, "{what}: `Connected` twice");
                stages[at] = Stage::Connected;
            }
            TransportEvent::Received(datagram) => {
                assert!(stages[at] == Stage::Connected, "{what}: `Received` before `Connected`");
                let len = datagram.payload().len();
                assert!((1..=MAX_DATAGRAM_BYTES).contains(&len), "{what}: a datagram of {len}");
            }
            TransportEvent::Disconnected { .. } => {
                assert!(
                    stages[at] == Stage::Connected,
                    "{what}: `Disconnected` before `Connected`"
                );
                stages[at] = Stage::Ended;
            }
        }
    }
}

/// An ID that names no connection of an end whose one connection is `peer`.
fn unknown(peer: ConnectionId) -> ConnectionId {
    ConnectionId(!peer.0)
}

/// Polls both ends until `done` holds, at most [`WAIT_ROUNDS`] times.
fn until<A: Transport, B: Transport>(
    now: &mut dyn FnMut() -> Instant,
    first: &mut End<A>,
    second: &mut End<B>,
    what: &str,
    done: impl Fn(&End<A>, &End<B>) -> bool,
) {
    for _ in 0..WAIT_ROUNDS {
        first.poll(now());
        second.poll(now());
        if done(first, second) {
            return;
        }
    }
    panic!("{what}: not after {WAIT_ROUNDS} polls");
}

/// Polls both ends a few times, for what a link that promises nothing may still deliver
/// and for what must not follow.
fn settle<A: Transport, B: Transport>(
    now: &mut dyn FnMut() -> Instant,
    first: &mut End<A>,
    second: &mut End<B>,
) {
    for _ in 0..24 {
        first.poll(now());
        second.poll(now());
    }
}

/// A pair whose two ends have each yielded `Connected`, as its first event.
fn established<L: Link>(link: &mut L, key: PlayerKey) -> (End<L::Server>, End<L::Client>) {
    let (mut server, mut client) = link.pair(key);
    let (mut at_server, mut at_client) = (Vec::new(), Vec::new());
    for _ in 0..WAIT_ROUNDS {
        server.poll(link.now(), &mut at_server);
        client.poll(link.now(), &mut at_client);
        if !at_server.is_empty() && !at_client.is_empty() {
            break;
        }
    }
    let first = |events: &[TransportEvent], end: &str| match events.first() {
        Some(TransportEvent::Connected(connection)) => *connection,
        other => panic!("the first event of the {end} is `Connected`, not {other:?}"),
    };
    let server = End { peer: first(&at_server, "server"), transport: server, events: at_server };
    let client = End { peer: first(&at_client, "client"), transport: client, events: at_client };
    (server, client)
}

/// One more client of `server`, established: the server has yielded one more `Connected`
/// and the client its own, first.
fn joined<L: Link>(
    link: &mut L,
    server: &mut End<L::Server>,
    key: PlayerKey,
    what: &str,
) -> (ConnectionId, End<L::Client>) {
    let before = server.connections().len();
    let mut client = End { transport: link.dial(key), peer: ConnectionId(0), events: Vec::new() };
    for _ in 0..WAIT_ROUNDS {
        server.poll(link.now());
        client.poll(link.now());
        if server.connections().len() > before && !client.events.is_empty() {
            break;
        }
    }
    client.peer = match client.events.first() {
        Some(TransportEvent::Connected(connection)) => *connection,
        other => panic!("{what}: the first event of a client is `Connected`, not {other:?}"),
    };
    let connections = server.connections();
    assert_eq!(connections.len(), before + 1, "{what}: one `Connected` for one dial");
    (connections[before], client)
}

const KEY: PlayerKey = PlayerKey([0x5c; 16]);
const OTHER_KEY: PlayerKey = PlayerKey([0xa3; 16]);

/// A payload of `len` bytes that no other `(direction, n)` yields.
fn payload(direction: u8, n: u8, len: usize) -> Vec<u8> {
    let mut bytes: Vec<u8> = (0..len).map(|at| (at as u8).wrapping_mul(31) ^ n).collect();
    if let Some(first) = bytes.first_mut() {
        *first = direction;
    }
    if let Some(second) = bytes.get_mut(1) {
        *second = n;
    }
    bytes
}

/// `received` against `sent` as the link's delivery has it: the same in the same order,
/// the same in any order, or nothing that was not sent.
fn assert_delivered(delivery: Delivery, received: &[&[u8]], sent: &[Vec<u8>], what: &str) {
    let mut sent: Vec<&[u8]> = sent.iter().map(Vec::as_slice).collect();
    match delivery {
        Delivery::Ordered => assert_eq!(received, sent, "{what}: once each, in the order sent"),
        Delivery::Unordered => {
            let mut received = received.to_vec();
            received.sort_unstable();
            sent.sort_unstable();
            assert_eq!(received, sent, "{what}: once each");
        }
        Delivery::Lossy => {
            for payload in received {
                assert!(sent.contains(payload), "{what}: received what no one sent");
            }
        }
    }
}

/// Every check of the suite that needs no more than a link.
///
/// # Panics
/// With the rule the implementation broke.
pub fn run<L: Link>(link: &mut L) {
    establishes(link);
    carries_datagrams_whole(link);
    refuses_what_it_cannot_send(link);
    ends_a_connection(link);
    delivers_what_was_sent_before_a_close(link);
    keeps_connections_apart(link);
}

/// A connection begins with `Connected` on both ends; from then on each end answers
/// `stats` for it, the server's end answers the key the client presented, and the
/// client's end answers no key; an ID that names no connection has neither.
///
/// # Panics
/// With the rule the implementation broke.
pub fn establishes<L: Link>(link: &mut L) {
    let (server, client) = established(link, KEY);
    assert_eq!(server.transport.player_key(server.peer), Some(KEY), "the key the dial presented");
    assert_eq!(client.transport.player_key(client.peer), None, "a server presents no key");
    assert!(server.transport.stats(server.peer).is_some());
    assert!(client.transport.stats(client.peer).is_some());
    assert_eq!(server.transport.player_key(unknown(server.peer)), None);
    assert!(server.transport.stats(unknown(server.peer)).is_none());
    assert!(client.transport.stats(unknown(client.peer)).is_none());
    server.assert_ordered("server");
    client.assert_ordered("client");
}

/// A datagram arrives whole and byte for byte or not at all, at every size from one byte
/// to [`MAX_DATAGRAM_BYTES`], in both directions, and as well when many are sent between two
/// polls; a link that is not lossy delivers each once, in the order sent if it is ordered,
/// and both ends count it.
///
/// # Panics
/// With the rule the implementation broke.
pub fn carries_datagrams_whole<L: Link>(link: &mut L) {
    const SIZES: [usize; 6] = [1, 2, 3, 577, MAX_DATAGRAM_BYTES - 1, MAX_DATAGRAM_BYTES];
    let delivery = link.delivery();
    let (mut server, mut client) = established(link, KEY);
    let mut down: Vec<Vec<u8>> = (0..).zip(SIZES).map(|(n, len)| payload(0xd0, n, len)).collect();
    let mut up: Vec<Vec<u8>> = (0..).zip(SIZES).map(|(n, len)| payload(0x0b, n, len)).collect();
    for (down, up) in down.iter().zip(&up) {
        server.transport.send(server.peer, down).expect("a datagram within the limit");
        client.transport.send(client.peer, up).expect("a datagram within the limit");
    }
    let mut now = || link.now();
    if delivery == Delivery::Lossy {
        settle(&mut now, &mut server, &mut client);
    } else {
        let count = SIZES.len();
        until(&mut now, &mut server, &mut client, "every datagram arrives", |server, client| {
            server.received().len() >= count && client.received().len() >= count
        });
        settle(&mut now, &mut server, &mut client);
        let bytes: u64 = SIZES.iter().map(|&len| len as u64).sum();
        for (stats, end) in [
            (server.transport.stats(server.peer), "server"),
            (client.transport.stats(client.peer), "client"),
        ] {
            let stats = stats.expect("established");
            assert_eq!(stats.datagrams_sent, count as u64, "{end}: datagrams sent");
            assert_eq!(stats.datagrams_received, count as u64, "{end}: datagrams received");
            assert_eq!(stats.bytes_sent, bytes, "{end}: payload bytes sent");
            assert_eq!(stats.bytes_received, bytes, "{end}: payload bytes received");
        }
    }
    assert_delivered(delivery, &server.received(), &up, "the server");
    assert_delivered(delivery, &client.received(), &down, "the client");

    for burst in 0..BURSTS {
        for n in (burst * BURST..).take(BURST.into()) {
            down.push(payload(0xd1, n, 24));
            up.push(payload(0x0c, n, 24));
            server.transport.send(server.peer, &down[down.len() - 1]).expect("established");
            client.transport.send(client.peer, &up[up.len() - 1]).expect("established");
        }
        if delivery != Delivery::Lossy {
            let count = up.len();
            until(&mut now, &mut server, &mut client, "a burst arrives", |server, client| {
                server.received().len() >= count && client.received().len() >= count
            });
        }
    }
    settle(&mut now, &mut server, &mut client);
    assert_delivered(delivery, &server.received(), &up, "the server, in bursts");
    assert_delivered(delivery, &client.received(), &down, "the client, in bursts");
    server.assert_ordered("server");
    client.assert_ordered("client");
}

/// At either end, a payload over [`MAX_DATAGRAM_BYTES`] and an empty one fail with
/// `InvalidData`, and a send to an ID that names no connection with `NotFound`; none
/// sends anything, counts as sent or disturbs the connection; `disconnect` of such an ID
/// does nothing.
///
/// # Panics
/// With the rule the implementation broke.
pub fn refuses_what_it_cannot_send<L: Link>(link: &mut L) {
    fn refused<T: Transport>(end: &mut End<T>, what: &str) {
        let over = vec![0xee; MAX_DATAGRAM_BYTES + 1];
        let error = end.transport.send(end.peer, &over).expect_err("over the limit");
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{what}: a payload over the limit");
        let error = end.transport.send(end.peer, &[]).expect_err("an empty payload");
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{what}: an empty payload");
        let error = end.transport.send(unknown(end.peer), &[1]).expect_err("no connection");
        assert_eq!(error.kind(), ErrorKind::NotFound, "{what}: an ID that names no connection");
        let sent = end.transport.stats(end.peer).expect("established").datagrams_sent;
        assert_eq!(sent, 0, "{what}: a refused send is not counted");
        end.transport.disconnect(unknown(end.peer));
    }
    let delivery = link.delivery();
    let (mut server, mut client) = established(link, KEY);
    refused(&mut client, "client");
    refused(&mut server, "server");

    let (up, down) = (payload(0x0b, 9, 5), payload(0xd0, 9, 6));
    client.transport.send(client.peer, &up).expect("the connection stands");
    server.transport.send(server.peer, &down).expect("the connection stands");
    let mut now = || link.now();
    if delivery == Delivery::Lossy {
        settle(&mut now, &mut server, &mut client);
    } else {
        let what = "the datagrams after the refusals";
        until(&mut now, &mut server, &mut client, what, |server, client| {
            !server.received().is_empty() && !client.received().is_empty()
        });
        settle(&mut now, &mut server, &mut client);
    }
    assert_delivered(delivery, &server.received(), &[up], "nothing of a refused send arrives");
    assert_delivered(delivery, &client.received(), &[down], "nothing of a refused send arrives");
    assert_eq!(server.disconnected(), None, "a refused send ends nothing");
    assert_eq!(client.disconnected(), None, "a refused send ends nothing");
    server.assert_ordered("server");
    client.assert_ordered("client");
}

/// What `disconnect` does at the end that calls it and, on a link that is not lossy, at
/// its peer.
fn closes<A: Transport, B: Transport>(
    delivery: Delivery,
    now: &mut dyn FnMut() -> Instant,
    closer: &mut End<A>,
    peer: &mut End<B>,
    what: &str,
) {
    closer.transport.disconnect(closer.peer);
    match closer.transport.send(closer.peer, &[1]) {
        Err(error) => {
            assert_eq!(error.kind(), ErrorKind::NotFound, "{what}: a send after `disconnect`");
        }
        Ok(()) => panic!("{what}: a send after `disconnect` was taken"),
    }
    assert!(closer.transport.stats(closer.peer).is_none(), "{what}: no statistics after it");
    assert_eq!(closer.transport.player_key(closer.peer), None, "{what}: no key after it");
    closer.transport.disconnect(closer.peer);
    closer.poll(now());
    assert_eq!(closer.disconnected(), Some(DisconnectReason::Local), "{what}: the next poll");
    closer.assert_ordered(what);
    let yielded = closer.events.len();
    closer.transport.disconnect(closer.peer);

    if delivery != Delivery::Lossy {
        until(now, closer, peer, "the peer learns of the close", |_, peer| {
            peer.disconnected().is_some()
        });
        assert_eq!(peer.disconnected(), Some(DisconnectReason::Remote), "{what}: at the peer");
        let error = peer.transport.send(peer.peer, &[1]).expect_err("closed by the peer");
        assert_eq!(error.kind(), ErrorKind::NotFound, "{what}: a send after `Disconnected`");
        assert!(peer.transport.stats(peer.peer).is_none());
        assert_eq!(peer.transport.player_key(peer.peer), None);
    }
    let ended = peer.disconnected().map(|_| peer.events.len());
    settle(now, closer, peer);
    assert_eq!(closer.events.len(), yielded, "{what}: nothing follows `Disconnected`");
    if let Some(ended) = ended {
        assert_eq!(peer.events.len(), ended, "{what}: nothing follows `Disconnected`");
    }
    closer.assert_ordered(what);
    peer.assert_ordered(what);
}

/// `disconnect` ends the connection for the caller at once, at a client's end and at a
/// server's: `send` fails with `NotFound`, `stats` and `player_key` answer `None`, and
/// the next `poll` yields `Disconnected` with `Local`, once and last, whatever is called
/// after. On a link that is not lossy the peer's end yields `Disconnected` with `Remote`,
/// last, and is then as closed.
///
/// # Panics
/// With the rule the implementation broke.
pub fn ends_a_connection<L: Link>(link: &mut L) {
    let delivery = link.delivery();
    let (mut server, mut client) = established(link, KEY);
    closes(delivery, &mut || link.now(), &mut client, &mut server, "a client's close");
    let (mut server, mut client) = established(link, KEY);
    closes(delivery, &mut || link.now(), &mut server, &mut client, "a server's close");
}

/// What a close does to the datagrams sent immediately before it.
fn closes_after_sending<A: Transport, B: Transport>(
    delivery: Delivery,
    now: &mut dyn FnMut() -> Instant,
    closer: &mut End<A>,
    peer: &mut End<B>,
    what: &str,
) {
    let last: Vec<Vec<u8>> = (0..3).map(|n| payload(0xe0, n, 2 + usize::from(n))).collect();
    for payload in &last {
        closer.transport.send(closer.peer, payload).expect("established");
    }
    closer.transport.disconnect(closer.peer);
    if delivery == Delivery::Lossy {
        settle(now, closer, peer);
    } else {
        until(now, closer, peer, "the peer learns of the close", |_, peer| {
            peer.disconnected().is_some()
        });
        assert_eq!(peer.disconnected(), Some(DisconnectReason::Remote), "{what}");
    }
    assert_delivered(delivery, &peer.received(), &last, what);
    closer.assert_ordered(what);
    peer.assert_ordered(what);
}

/// A close does not overtake what was sent before it. On a link that is not lossy, every
/// datagram an end sent before it called `disconnect`, with no `poll` between, is yielded
/// at its peer before `Disconnected`, from a client's end and from a server's: the reason
/// an end gives for ending a connection is sent that way.
///
/// # Panics
/// With the rule the implementation broke.
pub fn delivers_what_was_sent_before_a_close<L: Link>(link: &mut L) {
    let delivery = link.delivery();
    let what = "a client's last datagrams before its close";
    let (mut server, mut client) = established(link, KEY);
    closes_after_sending(delivery, &mut || link.now(), &mut client, &mut server, what);
    let what = "a server's last datagrams before its close";
    let (mut server, mut client) = established(link, KEY);
    closes_after_sending(delivery, &mut || link.now(), &mut server, &mut client, what);
}

/// Two clients of one server are two connections. The server names them by two IDs, the
/// later the greater; each answers its own client's key; a datagram is yielded under the
/// connection of the client that sent it and reaches the client it was sent to and no
/// other; one client's close ends its connection alone; a client that dials after it gets
/// an ID no connection had, though it was the newest that ended; and the server's close of
/// one connection ends that one alone, and what the server sends on another after it still
/// arrives. Two live connections of one key are two connections like any others, and the
/// newer stands when the older ends: that is how a player whose link dropped comes back.
///
/// # Panics
/// With the rule the implementation broke.
pub fn keeps_connections_apart<L: Link>(link: &mut L) {
    let delivery = link.delivery();
    let (mut server, mut first) = established(link, KEY);
    let a = server.peer;
    let (b, mut second) = joined(link, &mut server, OTHER_KEY, "a second client");
    assert!(b.0 > a.0, "a later connection has the greater ID: {a:?}, then {b:?}");
    assert_eq!(server.transport.player_key(a), Some(KEY), "the first client's key");
    assert_eq!(server.transport.player_key(b), Some(OTHER_KEY), "the second client's key");

    let up = [payload(0x0b, 1, 9), payload(0x0b, 2, 11)];
    let down = [payload(0xd0, 1, 7), payload(0xd0, 2, 13)];
    first.transport.send(first.peer, &up[0]).expect("established");
    second.transport.send(second.peer, &up[1]).expect("established");
    server.transport.send(a, &down[0]).expect("established");
    server.transport.send(b, &down[1]).expect("established");
    for _ in 0..WAIT_ROUNDS {
        server.poll(link.now());
        first.poll(link.now());
        second.poll(link.now());
        let arrived = server.received_on(a).len()
            + server.received_on(b).len()
            + first.received().len()
            + second.received().len();
        if delivery == Delivery::Lossy || arrived >= 4 {
            break;
        }
    }
    settle(&mut || link.now(), &mut server, &mut first);
    settle(&mut || link.now(), &mut server, &mut second);
    let one = |sent: &Vec<u8>| vec![sent.clone()];
    assert_delivered(delivery, &server.received_on(a), &one(&up[0]), "under the first");
    assert_delivered(delivery, &server.received_on(b), &one(&up[1]), "under the second");
    assert_delivered(delivery, &first.received(), &one(&down[0]), "at the first client");
    assert_delivered(delivery, &second.received(), &one(&down[1]), "at the second client");

    first.transport.disconnect(first.peer);
    if delivery != Delivery::Lossy {
        until(
            &mut || link.now(),
            &mut server,
            &mut first,
            "the first client's close",
            |server, _| server.disconnected_on(a).is_some(),
        );
        assert_eq!(server.disconnected_on(a), Some(DisconnectReason::Remote));
    }
    settle(&mut || link.now(), &mut server, &mut second);
    assert_eq!(server.disconnected_on(b), None, "one client's close ends one connection");
    assert_eq!(second.disconnected(), None, "one client's close ends one connection");
    assert!(server.transport.stats(b).is_some(), "the second connection stands");
    let later = payload(0x0b, 3, 4);
    second.transport.send(second.peer, &later).expect("the second connection stands");
    if delivery != Delivery::Lossy {
        until(
            &mut || link.now(),
            &mut server,
            &mut second,
            "the second's datagram",
            |server, _| server.received_on(b).len() >= 2,
        );
    }
    let sent = [up[1].clone(), later];
    assert_delivered(delivery, &server.received_on(b), &sent, "under the second");

    let (c, mut third) = joined(link, &mut server, KEY, "a client after a close");
    assert!(c.0 > b.0, "an ID is never used again: {a:?}, {b:?}, then {c:?}");
    assert_eq!(server.transport.player_key(c), Some(KEY));

    // A server's close ends one connection too, and what it sends on another still arrives.
    server.transport.disconnect(c);
    let last = payload(0xd0, 3, 5);
    server.transport.send(b, &last).expect("the server's close of one connection leaves another");
    if delivery != Delivery::Lossy {
        let what = "the server's close of the third";
        until(&mut || link.now(), &mut server, &mut third, what, |_, third| {
            third.disconnected().is_some()
        });
        let what = "what the server sends the second after it closed the third";
        until(&mut || link.now(), &mut server, &mut second, what, |_, second| {
            second.received().len() >= 2
        });
    }
    settle(&mut || link.now(), &mut server, &mut second);
    assert_eq!(server.disconnected_on(b), None, "a server's close ends one connection");
    assert_eq!(second.disconnected(), None, "a server's close ends one connection");

    // The key of a live connection dials again, after the newest connection has ended.
    let (d, mut again) = joined(link, &mut server, OTHER_KEY, "a second dial of one key");
    assert!(d.0 > c.0, "an ID is never used again: {a:?}, {b:?}, {c:?}, then {d:?}");
    assert_eq!(server.transport.player_key(b), Some(OTHER_KEY), "the older of one key");
    assert_eq!(server.transport.player_key(d), Some(OTHER_KEY), "the newer of one key");
    let [first_up, second_up] = sent;
    let from_older = [first_up, second_up, payload(0x0b, 4, 6)];
    let from_newer = [payload(0x0b, 5, 8), payload(0x0b, 6, 10)];
    let to_older = [down[1].clone(), last, payload(0xd0, 4, 6)];
    let to_newer = [payload(0xd0, 5, 8), payload(0xd0, 6, 10)];
    server.transport.send(b, &to_older[2]).expect("the older of one key stands");
    server.transport.send(d, &to_newer[0]).expect("the newer of one key stands");
    second.transport.send(second.peer, &from_older[2]).expect("the older of one key stands");
    again.transport.send(again.peer, &from_newer[0]).expect("the newer of one key stands");
    for _ in 0..WAIT_ROUNDS {
        server.poll(link.now());
        second.poll(link.now());
        again.poll(link.now());
        let arrived = server.received_on(b).len()
            + server.received_on(d).len()
            + second.received().len()
            + again.received().len();
        if delivery == Delivery::Lossy || arrived >= 8 {
            break;
        }
    }
    settle(&mut || link.now(), &mut server, &mut second);
    settle(&mut || link.now(), &mut server, &mut again);
    assert_delivered(delivery, &server.received_on(b), &from_older, "under the older of one key");
    assert_delivered(delivery, &second.received(), &to_older, "at the older of one key");

    // The older ends, by its client.
    second.transport.disconnect(second.peer);
    if delivery != Delivery::Lossy {
        until(&mut || link.now(), &mut server, &mut second, "the older's close", |server, _| {
            server.disconnected_on(b).is_some()
        });
    }
    server.transport.send(d, &to_newer[1]).expect("the newer outlives the older");
    again.transport.send(again.peer, &from_newer[1]).expect("the newer outlives the older");
    if delivery != Delivery::Lossy {
        let what = "what crosses on the newer of one key after the older's end";
        until(&mut || link.now(), &mut server, &mut again, what, |server, again| {
            server.received_on(d).len() >= 2 && again.received().len() >= 2
        });
    }
    settle(&mut || link.now(), &mut server, &mut again);
    assert_delivered(delivery, &server.received_on(d), &from_newer, "under the newer of one key");
    assert_delivered(delivery, &again.received(), &to_newer, "at the newer of one key");
    assert_eq!(server.disconnected_on(d), None, "the older's close ends one connection");
    assert_eq!(again.disconnected(), None, "the older's close ends one connection");
    assert_eq!(server.transport.player_key(d), Some(OTHER_KEY), "the newer keeps its key");
    assert_ordered(&server.events, &[a, b, c, d], "server");
    first.assert_ordered("the first client");
    second.assert_ordered("the second client");
    third.assert_ordered("the third client");
    again.assert_ordered("the second dial of one key");
}

/// A dial the server refuses yields one event on the client's end, `Disconnected` with
/// `Refused(expected)`, with no `Connected` before it and nothing after, and the server's
/// end yields no `Connected` for it. `server` and `client` are a pair made so that the
/// server refuses the dial; neither has yielded an event of this dial yet.
///
/// # Panics
/// With the rule the implementation broke.
pub fn refuses_a_dial<L: Link>(
    link: &mut L,
    server: &mut L::Server,
    client: &mut L::Client,
    expected: Refusal,
) {
    let (mut at_server, mut at_client) = (Vec::new(), Vec::new());
    for _ in 0..WAIT_ROUNDS {
        server.poll(link.now(), &mut at_server);
        client.poll(link.now(), &mut at_client);
        if !at_client.is_empty() {
            break;
        }
    }
    for _ in 0..8 {
        server.poll(link.now(), &mut at_server);
        client.poll(link.now(), &mut at_client);
    }
    match at_client.as_slice() {
        [TransportEvent::Disconnected { connection, reason }] => {
            assert_eq!(*reason, DisconnectReason::Refused(expected));
            let error = client.send(*connection, &[1]).expect_err("never established");
            assert_eq!(error.kind(), ErrorKind::NotFound, "a send on a refused dial");
            assert!(client.stats(*connection).is_none());
        }
        other => panic!("a refused dial yields `Disconnected` with `Refused` alone: {other:?}"),
    }
    let connected = at_server.iter().any(|event| matches!(event, TransportEvent::Connected(_)));
    assert!(!connected, "a server establishes no connection it refused");
}
