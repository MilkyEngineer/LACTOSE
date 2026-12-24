//! The conformance suite of [`Transport`]: the trait's contract as checks, which the test
//! of every implementation runs over a pair of its ends. An implementation that passes
//! is one `lactose-net` can run on with nothing else known of it; what an implementation
//! promises beyond the trait (the handshake of the engine's own UDP transport, its caps,
//! its timeout) is proved by that implementation's own tests.
//!
//! Each check builds a fresh pair through [`Link::pair`], drives both ends by `poll`, and
//! panics with the rule it found broken: the functions are for tests, and nothing that
//! ships calls them. [`run`] is every check that needs no more than a pair.
//!
//! What the suite does not reach: a timeout, which an implementation's own test reaches
//! by the instants it gives; and what a link that loses datagrams delivers, of which the
//! suite checks only that whatever arrives is whole and was sent.

use crate::transport::{
    ConnectionId, DisconnectReason, MAX_DATAGRAM_BYTES, PlayerKey, Refusal, Transport,
    TransportEvent,
};
use lactose_core::ErrorKind;
use std::time::Instant;

/// How many times a check polls both ends, each poll at a [`Link::now`], before it says
/// that an event never came.
pub const WAIT_ROUNDS: usize = 2_000;

/// The implementation under test: how a pair of its ends is made, and how its time
/// passes.
pub trait Link {
    /// The end that accepts connections.
    type Server: Transport;
    /// The end that dials.
    type Client: Transport;

    /// A server's transport and a client's whose dial to it presents `key`, neither
    /// polled yet. Called once by each check.
    fn pair(&mut self, key: PlayerKey) -> (Self::Server, Self::Client);

    /// The time of the next poll of an end, never earlier than the last it answered:
    /// called before every poll, and where the link's time passes. A loopback answers
    /// one instant every time; a socket's test sleeps a part of a millisecond and reads
    /// the clock; a link whose time is its test's advances it.
    fn now(&mut self) -> Instant;

    /// Whether the link delivers every datagram once and in the order it was sent, and
    /// tells an end that its peer closed. `false` for a link that drops, delays, reorders
    /// or duplicates: the checks then hold what arrives to the contract and expect no
    /// arrival.
    fn lossless(&self) -> bool;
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

    /// The payloads received from the peer, in the order they were yielded.
    fn received(&self) -> Vec<&[u8]> {
        self.events
            .iter()
            .filter_map(|event| match event {
                TransportEvent::Received(datagram) => {
                    assert_eq!(datagram.connection, self.peer, "a datagram of no connection");
                    Some(datagram.payload())
                }
                _ => None,
            })
            .collect()
    }

    fn disconnected(&self) -> Option<DisconnectReason> {
        self.events.iter().find_map(|event| match event {
            TransportEvent::Disconnected { connection, reason } if *connection == self.peer => {
                Some(*reason)
            }
            _ => None,
        })
    }

    /// The order of one connection's events: `Connected` first and once, `Received` only
    /// after it and before `Disconnected`, `Disconnected` last and once.
    fn assert_ordered(&self, what: &str) {
        let mut connected = false;
        let mut ended = false;
        for event in &self.events {
            assert!(!ended, "{what}: {event:?} after `Disconnected`");
            match event {
                TransportEvent::Connected(connection) => {
                    assert_eq!(*connection, self.peer, "{what}: a second connection");
                    assert!(!connected, "{what}: `Connected` twice");
                    connected = true;
                }
                TransportEvent::Received(datagram) => {
                    assert_eq!(datagram.connection, self.peer, "{what}: a second connection");
                    assert!(connected, "{what}: `Received` before `Connected`");
                    assert!(datagram.payload().len() <= MAX_DATAGRAM_BYTES);
                }
                TransportEvent::Disconnected { connection, .. } => {
                    assert_eq!(*connection, self.peer, "{what}: a second connection");
                    assert!(connected, "{what}: `Disconnected` before `Connected`");
                    ended = true;
                }
            }
        }
    }
}

/// An ID that names no connection of an end whose one connection is `peer`.
fn unknown(peer: ConnectionId) -> ConnectionId {
    ConnectionId(!peer.0)
}

/// Polls both ends until `done` holds, at most [`WAIT_ROUNDS`] times.
fn until<L: Link>(
    link: &mut L,
    server: &mut End<L::Server>,
    client: &mut End<L::Client>,
    what: &str,
    done: impl Fn(&End<L::Server>, &End<L::Client>) -> bool,
) {
    for _ in 0..WAIT_ROUNDS {
        server.poll(link.now());
        client.poll(link.now());
        if done(server, client) {
            return;
        }
    }
    panic!("{what}: not after {WAIT_ROUNDS} polls");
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

const KEY: PlayerKey = PlayerKey([0x5c; 16]);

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

/// Every check of the suite that needs no more than a pair.
///
/// # Panics
/// With the rule the implementation broke.
pub fn run<L: Link>(link: &mut L) {
    establishes(link);
    carries_datagrams_whole(link);
    refuses_what_it_cannot_send(link);
    ends_a_connection(link);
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

/// A datagram arrives whole and byte for byte or not at all, at every size up to
/// [`MAX_DATAGRAM_BYTES`], in both directions; a lossless link delivers each once, in the
/// order sent, and both ends count it.
///
/// # Panics
/// With the rule the implementation broke.
pub fn carries_datagrams_whole<L: Link>(link: &mut L) {
    const SIZES: [usize; 6] = [1, 2, 3, 577, MAX_DATAGRAM_BYTES - 1, MAX_DATAGRAM_BYTES];
    let (mut server, mut client) = established(link, KEY);
    let down: Vec<Vec<u8>> = (0..).zip(SIZES).map(|(n, len)| payload(0xd0, n, len)).collect();
    let up: Vec<Vec<u8>> = (0..).zip(SIZES).map(|(n, len)| payload(0x0b, n, len)).collect();
    for (down, up) in down.iter().zip(&up) {
        server.transport.send(server.peer, down).expect("a datagram within the limit");
        client.transport.send(client.peer, up).expect("a datagram within the limit");
    }
    let whole = |received: &[&[u8]], sent: &[Vec<u8>], end: &str| {
        for payload in received {
            assert!(sent.iter().any(|sent| sent == payload), "the {end} received what no one sent");
        }
    };
    if link.lossless() {
        let count = SIZES.len();
        until(link, &mut server, &mut client, "every datagram arrives", |server, client| {
            server.received().len() >= count && client.received().len() >= count
        });
        assert_eq!(server.received(), up.iter().map(Vec::as_slice).collect::<Vec<_>>());
        assert_eq!(client.received(), down.iter().map(Vec::as_slice).collect::<Vec<_>>());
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
    } else {
        for _ in 0..SIZES.len() * 4 {
            server.poll(link.now());
            client.poll(link.now());
        }
    }
    whole(&server.received(), &up, "server");
    whole(&client.received(), &down, "client");
    server.assert_ordered("server");
    client.assert_ordered("client");
}

/// A payload over [`MAX_DATAGRAM_BYTES`] fails with `InvalidData` and a send to an ID
/// that names no connection with `NotFound`; neither sends anything, counts as sent or
/// disturbs the connection; `disconnect` of such an ID does nothing.
///
/// # Panics
/// With the rule the implementation broke.
pub fn refuses_what_it_cannot_send<L: Link>(link: &mut L) {
    let (mut server, mut client) = established(link, KEY);
    let over = vec![0xee; MAX_DATAGRAM_BYTES + 1];
    let error = client.transport.send(client.peer, &over).expect_err("over the limit");
    assert_eq!(error.kind(), ErrorKind::InvalidData, "a payload over the limit");
    let error = client.transport.send(unknown(client.peer), &[1]).expect_err("no connection");
    assert_eq!(error.kind(), ErrorKind::NotFound, "an ID that names no connection");
    let error = server.transport.send(unknown(server.peer), &[1]).expect_err("no connection");
    assert_eq!(error.kind(), ErrorKind::NotFound, "an ID that names no connection");
    let sent = client.transport.stats(client.peer).expect("established").datagrams_sent;
    assert_eq!(sent, 0, "a refused send is not counted");
    client.transport.disconnect(unknown(client.peer));
    server.transport.disconnect(unknown(server.peer));

    let marker = payload(0x0b, 9, 5);
    client.transport.send(client.peer, &marker).expect("the connection stands");
    if link.lossless() {
        until(link, &mut server, &mut client, "the datagram after the refusals", |server, _| {
            !server.received().is_empty()
        });
        assert_eq!(server.received(), [marker.as_slice()], "nothing of a refused send arrives");
    } else {
        server.poll(link.now());
        client.poll(link.now());
    }
    assert_eq!(server.disconnected(), None, "a refused send ends nothing");
    assert_eq!(client.disconnected(), None, "a refused send ends nothing");
    server.assert_ordered("server");
    client.assert_ordered("client");
}

/// `disconnect` ends the connection for the caller at once: `send` fails with
/// `NotFound`, `stats` and `player_key` answer `None`, and the next `poll` yields
/// `Disconnected` with `Local`, once and last, whatever is called after. On a lossless
/// link the peer's end yields `Disconnected` with `Remote`, last, and is then as closed.
///
/// # Panics
/// With the rule the implementation broke.
pub fn ends_a_connection<L: Link>(link: &mut L) {
    let (mut server, mut client) = established(link, KEY);
    client.transport.disconnect(client.peer);
    let error = client.transport.send(client.peer, &[1]).expect_err("disconnected");
    assert_eq!(error.kind(), ErrorKind::NotFound, "a send after `disconnect`");
    assert!(client.transport.stats(client.peer).is_none(), "no statistics after `disconnect`");
    client.transport.disconnect(client.peer);
    client.poll(link.now());
    assert_eq!(client.disconnected(), Some(DisconnectReason::Local), "the next poll says so");
    client.assert_ordered("client");
    let yielded = client.events.len();
    client.transport.disconnect(client.peer);

    if link.lossless() {
        until(link, &mut server, &mut client, "the peer learns of the close", |server, _| {
            server.disconnected().is_some()
        });
        assert_eq!(server.disconnected(), Some(DisconnectReason::Remote));
        let error = server.transport.send(server.peer, &[1]).expect_err("closed by the peer");
        assert_eq!(error.kind(), ErrorKind::NotFound, "a send after `Disconnected`");
        assert!(server.transport.stats(server.peer).is_none());
        assert_eq!(server.transport.player_key(server.peer), None);
    }
    for _ in 0..8 {
        server.poll(link.now());
        client.poll(link.now());
    }
    assert_eq!(client.events.len(), yielded, "nothing follows `Disconnected`");
    server.assert_ordered("server");
    client.assert_ordered("client");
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
