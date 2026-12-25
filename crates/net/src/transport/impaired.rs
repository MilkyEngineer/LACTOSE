//! The impaired link: a transport that delays and drops what another carries, by a seed.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use lactose_core::Result;
use lactose_net_host::transport::{
    ConnectionId, DisconnectReason, LinkStats, PlayerKey, Transport, TransportEvent,
};

use super::{Wait, check_payload, count_received, count_sent, no_connection};
use crate::random::Draws;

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
/// `poll` at or after its arrival plus its delay. `Connected` passes at once.
///
/// **A close follows what was sent before it, both ways.** A `Disconnected` the
/// inner transport yields is held until every datagram this end still holds for that
/// connection, which the inner transport yielded before it, has been yielded or dropped
/// by its draw, and is yielded then, last; until then the connection is established to the
/// caller, and what it sends is lost. A `disconnect` the caller makes hands the
/// inner transport, at the call, every datagram the caller sent on that connection that
/// is still held, in the order they were due and without the rest of their delay, but
/// for those their draw drops, and then the close. An end is closed in the pass that
/// sends its reason and polls its transport no more, so nothing may wait for a later
/// `poll`. To the caller the connection is closed from the call, as the trait has it: a
/// `send` to it fails with `NotFound`, this end yields its `Disconnected` with `Local`
/// at its next `poll`, once and last, and the one the inner transport yields later is
/// not passed on. So the reason an end sends as its last datagrams crosses the link
/// under the link's loss, without what was left of its delay, and no close discards it.
///
/// The draws are taken in the order of the calls, one stream a direction, so what the
/// link does is a function of the seed and of the calls made and the instants given. Of
/// what one `poll` releases, the inner transport's order is kept among datagrams due at
/// one instant. `stats` are the inner transport's, with the datagrams and bytes counted
/// as the caller sent them and as this end yielded them, and with `rtt` answered `None`:
/// the inner transport's round trip leaves this link's delay out, and the ends above
/// measure their own.
///
/// **At a server's end** it passes a `Connected` at once and holds an end back, so the
/// caller has a connection for as long as this link holds datagrams of it after the inner
/// server gave its seat away: more connections at a time than the inner server has, and
/// than twice its cap. Each is `Connected` once and then ended, as ever.
///
/// **The order of one `poll`** among connections is: what the caller closed since the last,
/// in the order closed; the inner transport's `Connected`s, in its order; then what this
/// link held and is due, by the instant it was due and, at one instant, in the inner
/// transport's order.
///
/// Under the conformance suite it answers `Delivery::Unordered` with no loss and
/// `Delivery::Lossy` with any: its jitter reorders.
pub struct Impaired<T: Transport> {
    inner: T,
    outgoing: Link<Outgoing>,
    incoming: Link<TransportEvent>,
    /// The connections established to the caller.
    live: BTreeMap<ConnectionId, Live>,
    /// The connections the caller closed whose `Disconnected` with `Local` no poll has
    /// yielded.
    closed: Vec<ConnectionId>,
    /// The connections the caller closed whose `Disconnected` the inner transport has yet
    /// to yield, which is not passed on.
    muted: BTreeSet<ConnectionId>,
    /// The latest `now`.
    now: Option<Instant>,
    dropped: u64,
}

/// A connection as the caller sees it.
struct Live {
    key: Option<PlayerKey>,
    /// The counts of what the caller sent and was given.
    stats: LinkStats,
}

struct Outgoing {
    to: ConnectionId,
    payload: Vec<u8>,
}

impl<T: Transport> Impaired<T> {
    /// `inner` behind the link `config` describes.
    #[must_use]
    pub fn new(inner: T, config: ImpairedConfig) -> Self {
        let mut seeds = Draws::new(config.seed);
        Self {
            inner,
            outgoing: Link::new(config.send, seeds.word()),
            incoming: Link::new(config.receive, seeds.word()),
            live: BTreeMap::new(),
            closed: Vec::new(),
            muted: BTreeSet::new(),
            now: None,
            dropped: 0,
        }
    }

    /// The transport inside.
    #[must_use]
    pub fn inner(&self) -> &T {
        &self.inner
    }

    /// How many datagrams it has dropped, both directions together.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Takes one event of the inner transport, and yields or holds it.
    fn arrived(&mut self, event: TransportEvent, now: Instant, events: &mut Vec<TransportEvent>) {
        match &event {
            TransportEvent::Connected(connection) => {
                let key = self.inner.player_key(*connection);
                self.live.insert(*connection, Live { key, stats: LinkStats::default() });
                events.push(event);
            }
            TransportEvent::Received(_) => match self.incoming.draw() {
                Some(held) => self.incoming.hold(now + held, event),
                None => self.dropped += 1,
            },
            TransportEvent::Disconnected { connection, .. } => {
                if self.muted.remove(connection) {
                    return;
                }
                let last = self.incoming.latest(|held| about(held) == *connection);
                self.incoming.hold(last.map_or(now, |last| last.max(now)), event);
            }
        }
    }
}

/// The connection an event is of.
fn about(event: &TransportEvent) -> ConnectionId {
    match event {
        TransportEvent::Connected(connection) | TransportEvent::Disconnected { connection, .. } => {
            *connection
        }
        TransportEvent::Received(datagram) => datagram.connection,
    }
}

impl<T: Transport> Transport for Impaired<T> {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        check_payload(payload)?;
        let live = self.live.get_mut(&to).ok_or_else(no_connection)?;
        let now = self.now.expect("a connection is established by a poll");
        match self.outgoing.draw() {
            Some(held) => {
                self.outgoing.hold(now + held, Outgoing { to, payload: payload.to_vec() });
            }
            None => self.dropped += 1,
        }
        count_sent(&mut live.stats, payload);
        Ok(())
    }

    fn poll(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        self.now = Some(now);
        for connection in self.closed.drain(..) {
            let reason = DisconnectReason::Local;
            events.push(TransportEvent::Disconnected { connection, reason });
        }
        while let Some(Outgoing { to, payload }) = self.outgoing.due(now) {
            // What the inner transport does not send is lost, as on any link.
            let _ = self.inner.send(to, &payload);
        }
        let mut arrived = Vec::new();
        self.inner.poll(now, &mut arrived);
        for event in arrived {
            self.arrived(event, now, events);
        }
        while let Some(event) = self.incoming.due(now) {
            match &event {
                TransportEvent::Received(datagram) => {
                    if let Some(live) = self.live.get_mut(&datagram.connection) {
                        count_received(&mut live.stats, datagram.payload());
                    }
                }
                TransportEvent::Disconnected { connection, .. } => {
                    self.live.remove(connection);
                }
                TransportEvent::Connected(_) => {}
            }
            events.push(event);
        }
    }

    fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey> {
        self.live.get(&connection)?.key
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        let counted = self.live.get(&connection)?.stats;
        let loss_permille = self.inner.stats(connection).and_then(|stats| stats.loss_permille);
        Some(LinkStats { rtt: None, loss_permille, ..counted })
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        if self.live.remove(&connection).is_none() {
            return;
        }
        for Outgoing { to, payload } in self.outgoing.take(|held| held.to == connection) {
            let _ = self.inner.send(to, &payload);
        }
        // The inner transport may have yielded its end already, which is then among what is
        // held here and is the last it has to say.
        let held = self.incoming.take(|held| about(held) == connection);
        if !matches!(held.last(), Some(TransportEvent::Disconnected { .. })) {
            self.inner.disconnect(connection);
            self.muted.insert(connection);
        }
        self.closed.push(connection);
    }
}

impl<T: Transport + Wait> Wait for Impaired<T> {
    /// The inner transport's wait, cut short at the time the earliest datagram held is
    /// due.
    fn wait(&mut self, at_most: Duration) {
        let due = [self.outgoing.earliest(), self.incoming.earliest()].into_iter().flatten().min();
        let left = due.zip(self.now).map(|(due, now)| due.saturating_duration_since(now));
        self.inner.wait(left.map_or(at_most, |left| left.min(at_most)));
    }
}

/// One direction: its draws and what it holds.
struct Link<H> {
    impairment: Impairment,
    draws: Draws,
    /// By when each is due, and among those due at one instant by the order they came.
    held: BTreeMap<(Instant, u64), H>,
    count: u64,
}

impl<H> Link<H> {
    fn new(impairment: Impairment, seed: u64) -> Self {
        Self { impairment, draws: Draws::new(seed), held: BTreeMap::new(), count: 0 }
    }

    /// How long the next datagram is held, or `None` if it is dropped. Two words are drawn
    /// for each whatever they decide, so that a link's loss does not move its delays.
    fn draw(&mut self) -> Option<Duration> {
        let Impairment { delay, jitter, loss_permille } = self.impairment;
        let lost = self.draws.below(1000) < u64::from(loss_permille);
        let jitter = u64::try_from(jitter.as_nanos()).unwrap_or(u64::MAX);
        let jitter = Duration::from_nanos(self.draws.below(jitter.saturating_add(1)));
        (!lost).then_some(delay + jitter)
    }

    fn hold(&mut self, due: Instant, held: H) {
        self.held.insert((due, self.count), held);
        self.count += 1;
    }

    fn earliest(&self) -> Option<Instant> {
        self.held.first_key_value().map(|(&(due, _), _)| due)
    }

    /// When the last of those `of` answers is due.
    fn latest(&self, of: impl Fn(&H) -> bool) -> Option<Instant> {
        self.held.iter().rev().find(|(_, held)| of(held)).map(|(&(due, _), _)| due)
    }

    /// Takes the first that is due at `now`.
    fn due(&mut self, now: Instant) -> Option<H> {
        self.earliest().filter(|&due| due <= now)?;
        self.held.pop_first().map(|(_, held)| held)
    }

    /// Takes every one `of` answers, in the order they are due.
    fn take(&mut self, of: impl Fn(&H) -> bool) -> Vec<H> {
        self.held.extract_if(.., |_, held| of(held)).map(|(_, held)| held).collect()
    }
}

#[cfg(test)]
mod tests {
    use lactose_net_host::transport::Datagram;

    use super::*;

    /// A transport that yields what it is told to and keeps what is asked of it.
    #[derive(Default)]
    struct Told {
        yields: Vec<TransportEvent>,
        sent: Vec<Vec<u8>>,
        waits: Vec<Duration>,
    }

    impl Transport for Told {
        fn send(&mut self, _to: ConnectionId, payload: &[u8]) -> Result<()> {
            self.sent.push(payload.to_vec());
            Ok(())
        }

        fn poll(&mut self, _now: Instant, events: &mut Vec<TransportEvent>) {
            events.append(&mut self.yields);
        }

        fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey> {
            Some(PlayerKey([connection.0 as u8; 16]))
        }

        fn stats(&self, _connection: ConnectionId) -> Option<LinkStats> {
            let rtt = Some(Duration::from_millis(5));
            Some(LinkStats { rtt, loss_permille: Some(3), ..LinkStats::default() })
        }

        fn disconnect(&mut self, _connection: ConnectionId) {}
    }

    impl Wait for Told {
        fn wait(&mut self, at_most: Duration) {
            self.waits.push(at_most);
        }
    }

    const DELAY: Duration = Duration::from_millis(40);

    fn connected(id: u32) -> TransportEvent {
        TransportEvent::Connected(ConnectionId(id))
    }

    fn ended(id: u32, reason: DisconnectReason) -> TransportEvent {
        TransportEvent::Disconnected { connection: ConnectionId(id), reason }
    }

    fn received(id: u32, byte: u8) -> TransportEvent {
        TransportEvent::Received(Datagram::new(ConnectionId(id), vec![byte]).unwrap())
    }

    /// A server's end of `connections` connections behind `impairment` both ways.
    fn link(impairment: Impairment, connections: u32, now: Instant) -> Impaired<Told> {
        let inner = Told { yields: (1..=connections).map(connected).collect(), ..Told::default() };
        let config = ImpairedConfig { send: impairment, receive: impairment, seed: 1 };
        let mut link = Impaired::new(inner, config);
        assert_eq!(polled(&mut link, now).len(), connections as usize);
        link
    }

    /// What one poll yields, printed: events have no equality.
    fn polled(link: &mut Impaired<Told>, now: Instant) -> Vec<String> {
        let mut events = Vec::new();
        link.poll(now, &mut events);
        printed(&events)
    }

    fn printed(events: &[TransportEvent]) -> Vec<String> {
        events.iter().map(|event| format!("{event:?}")).collect()
    }

    /// A wait ends when what is held is due, whichever way it goes, and is as asked else.
    #[test]
    fn a_wait_ends_when_a_held_datagram_is_due() {
        let (start, ms) = (Instant::now(), Duration::from_millis);
        for sends in [true, false] {
            let mut link = link(Impairment { delay: DELAY, ..Default::default() }, 1, start);
            link.wait(ms(100));
            if sends {
                link.send(ConnectionId(1), &[1]).unwrap();
            } else {
                link.inner.yields.push(received(1, 1));
                assert_eq!(polled(&mut link, start), [""; 0]);
            }
            link.wait(ms(100));
            link.wait(ms(10));
            polled(&mut link, start + ms(30));
            link.wait(ms(100));
            polled(&mut link, start + DELAY);
            link.wait(ms(100));
            assert_eq!(link.inner.waits, [ms(100), DELAY, ms(10), ms(10), ms(100)], "{sends}");
        }
    }

    /// The inner round trip leaves this link's delay out, so none is told; the inner loss
    /// is, and the counts are the caller's.
    #[test]
    fn an_impaired_link_tells_no_round_trip() {
        let mut link =
            link(Impairment { loss_permille: 1000, ..Default::default() }, 1, Instant::now());
        link.send(ConnectionId(1), &[1, 2]).unwrap();
        let expected = LinkStats {
            loss_permille: Some(3),
            datagrams_sent: 1,
            bytes_sent: 2,
            ..LinkStats::default()
        };
        assert_eq!(link.stats(ConnectionId(1)), Some(expected));
    }

    /// One seed with a loss and without: what is not lost is due when it was, or a sweep of
    /// a link's loss would compare links that differ in more.
    #[test]
    fn a_loss_does_not_move_the_delays() {
        let start = Instant::now();
        // The step at which the inner transport is given each.
        let steps = |loss_permille| {
            let jitter = Duration::from_millis(10);
            let mut link = link(Impairment { delay: DELAY, jitter, loss_permille }, 1, start);
            for byte in 0..200 {
                link.send(ConnectionId(1), &[byte]).unwrap();
            }
            let (mut steps, mut given) = (BTreeMap::new(), 0);
            for step in 0..=100u32 {
                polled(&mut link, start + Duration::from_micros(500) * step);
                for payload in &link.inner.sent[given..] {
                    steps.insert(payload[0], step);
                }
                given = link.inner.sent.len();
            }
            steps
        };
        let (every, some) = (steps(0), steps(250));
        assert_eq!(every.len(), 200);
        assert!((100..200).contains(&some.len()), "{} arrived", some.len());
        assert!(some.iter().all(|(byte, step)| every[byte] == *step), "{every:?} {some:?}");
    }

    /// Everything one poll can yield, in the order it states, across connections.
    #[test]
    fn one_poll_has_one_order() {
        let start = Instant::now();
        let mut link = link(Impairment { delay: DELAY, ..Default::default() }, 4, start);
        link.inner.yields.push(received(3, 3));
        assert_eq!(polled(&mut link, start), [""; 0]);
        let remote = DisconnectReason::Remote;
        link.inner.yields.extend([received(2, 2), ended(3, remote), received(1, 1)]);
        assert_eq!(polled(&mut link, start + Duration::from_millis(1)), [""; 0]);
        link.disconnect(ConnectionId(4));
        link.inner.yields.extend([received(1, 9), connected(5)]);
        let due = [
            ended(4, DisconnectReason::Local),
            connected(5),
            received(3, 3),
            ended(3, remote),
            received(2, 2),
            received(1, 1),
        ];
        // The end of the third is due with its last datagram and so before the second's.
        assert_eq!(polled(&mut link, start + DELAY + Duration::from_millis(1)), printed(&due));
    }

    /// At a server's end the caller still has a connection whose seat the inner server gave
    /// away: more at a time than the inner server's caps allow.
    #[test]
    fn a_held_end_leaves_the_caller_its_connection() {
        let start = Instant::now();
        let mut link = link(Impairment { delay: DELAY, ..Default::default() }, 1, start);
        let remote = DisconnectReason::Remote;
        for id in 2..=5 {
            link.inner.yields.extend([received(id - 1, 7), ended(id - 1, remote), connected(id)]);
            assert_eq!(polled(&mut link, start), printed(&[connected(id)]));
        }
        assert_eq!((1..=5).filter(|&id| link.player_key(ConnectionId(id)).is_some()).count(), 5);
        polled(&mut link, start + DELAY);
        assert_eq!((1..=5).filter(|&id| link.player_key(ConnectionId(id)).is_some()).count(), 1);
    }
}
