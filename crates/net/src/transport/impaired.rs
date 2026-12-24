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
