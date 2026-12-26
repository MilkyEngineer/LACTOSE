//! One admitted connection: its interest as the gathered frames, its acknowledgements and
//! its regions move it, and its reliable messages.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_core::{PlayerId, StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_math::Vec3;
use lactose_net_api::{RegionChange, RegionRelevance, Tombstone, TombstoneCause};
use lactose_net_host::ClientInterest;
use lactose_net_host::interest::{ReadyOutcome, RegionLeft};
use lactose_net_host::message::{ClientReady, EndReason, MessageSequence};
use lactose_net_host::transport::ConnectionId;
use lactose_net_host::wire::{CLOSE_REPEATS, FRAGMENT_PAYLOAD_BYTES, MAX_FRAGMENTS_PER_MESSAGE};

use super::distance::LastSends;
use super::frames::Frames;
use super::mirror::{Absorbed, Effect, Mirror};
use super::state::Stream;
use super::{CUT_RETRY_TICKS, CutId, MAX_SENT_PER_PUMP, PackerOutput, Shared, tick_after};
use crate::channel::{ChannelSender, Direction};
use crate::wire::{Receipt, ServerMessage};

/// The most fragments one connection is given at one [`pack`](super::Packer::pack), however
/// late it is: what is left of a pump's datagrams to one peer beside a state datagram, a
/// receipt and an end with its repeats.
const MOST_FRAGMENTS: usize = MAX_SENT_PER_PUMP - 1 - 1 - CLOSE_REPEATS;

/// What waits behind a full frame that is cut and not queued.
#[derive(Clone)]
pub(super) struct Held {
    /// Where it stands in the order the packer was given such inputs.
    pub(super) order: u64,
    pub(super) stamp: Tick,
    pub(super) what: HeldBack,
}

#[derive(Clone)]
pub(super) enum HeldBack {
    /// A time scale or a failure.
    Message(Arc<[u8]>),
    /// The server no longer holds the region.
    Leave(RegionId),
}

/// See the module's text.
pub(super) struct Client {
    pub(super) connection: ConnectionId,
    pub(super) interest: ClientInterest,
    /// The player's own entity.
    pub(super) entity: StableKey,
    /// The region the entity resided in when it was last in one of the atlas.
    pub(super) home: Option<RegionId>,
    /// Where its transform had it when it last had one.
    pub(super) own_at: Option<Vec3>,
    channel: ChannelSender,
    next_fragment: Option<Instant>,
    /// The regions held unavailable to the client, each with the count of gathered frames
    /// at which it became so.
    unavailable: BTreeMap<RegionId, u64>,
    /// The requests for entering regions that are not answered.
    pub(super) asked: BTreeMap<CutId, Vec<RegionId>>,
    /// The regions of the interest whose document has not arrived, each with its request.
    pub(super) entering: BTreeMap<RegionId, CutId>,
    pub(super) frames: Frames,
    pub(super) stream: Stream,
    pub(super) last_sends: LastSends,
    /// Why the connection ends, once it does.
    pub(super) end: Option<EndReason>,
}

impl Client {
    pub(super) fn new(
        shared: &Shared,
        connection: ConnectionId,
        player: PlayerId,
        entity: StableKey,
    ) -> Self {
        let mut client = Self {
            connection,
            interest: ClientInterest::new(player, connection, shared.config.budget),
            entity,
            home: None,
            own_at: None,
            channel: ChannelSender::new(Direction::ToClient),
            next_fragment: None,
            unavailable: BTreeMap::new(),
            asked: BTreeMap::new(),
            entering: BTreeMap::new(),
            frames: Frames::default(),
            stream: Stream::default(),
            last_sends: LastSends::default(),
            end: None,
        };
        client.find_own(shared);
        client
    }

    pub(super) fn player(&self) -> PlayerId {
        self.interest.player
    }

    /// The client, and whether for a full frame, if `request` is one it waits for the
    /// answer or for a document of.
    pub(super) fn uses(&mut self, request: CutId) -> Option<(&mut Self, bool)> {
        let full = self.frames.awaits(request);
        let regions =
            || self.asked.contains_key(&request) || self.entering.values().any(|of| *of == request);
        (full || regions()).then_some((self, full))
    }

    /// Ends the connection, unless something has already.
    pub(super) fn end(&mut self, reason: EndReason) {
        self.end.get_or_insert(reason);
    }

    // ---- Entities ----

    /// Whether the client's set holds the entity: named and not leaving, or re-entering.
    pub(super) fn holds(&self, key: StableKey) -> bool {
        let entity = self.interest.entities.get(&key);
        entity.is_some_and(|entity| entity.tombstone.is_none() || entity.reentering)
    }

    fn owes_tombstone(&self, key: StableKey) -> bool {
        self.interest.entities.get(&key).is_some_and(|entity| entity.tombstone.is_some())
    }

    /// Enters an entity that resides in an open region, or holds it unnamed: past the cap,
    /// or while what is sent of it does not fit. One the mirror lacks, which was despawned
    /// later in the frame that spawned it, is not entered.
    pub(super) fn name(&mut self, mirror: &Mirror, key: StableKey) {
        let Some(entity) = mirror.get(key) else { return };
        if entity.nameable() && self.interest.enter(key).is_ok() {
            // `enter` leaves the key there if a tombstone of it is still owed.
            self.interest.unnamed.remove(&key);
            self.interest.set_claimed(key, mirror.claimed_by(key, self.player()));
        } else {
            self.interest.unnamed.insert(key);
        }
    }

    /// Owes the client the entity's end, if it is named or held unnamed.
    fn leave(&mut self, key: StableKey, region: RegionId, tick: Tick, cause: TombstoneCause) {
        if self.interest.leave(key, Tombstone { region, tick, cause }).is_err() {
            // No handle is free: the client has acknowledged none of 65,536 departures.
            self.end(EndReason::Protocol);
        }
        self.interest.unnamed.remove(&key);
    }

    /// Sends an entity of a set of departures that ended what became of it.
    fn settle(&mut self, mirror: &Mirror, key: StableKey, from: RegionId, tick: Tick) {
        if self.interest.regions.withholds(key) {
            return;
        }
        let resides = mirror.region_of(key);
        if resides.is_some_and(|region| self.interest.regions.is_open(region)) {
            self.name(mirror, key);
        } else if self.interest.settle(key, resides, from, tick).is_err() {
            self.end(EndReason::Protocol);
        }
    }

    /// Follows a gathered frame, which `mirror` has taken whole.
    pub(super) fn absorb(&mut self, mirror: &Mirror, absorbed: &Absorbed, tick: Tick) {
        for &effect in &absorbed.effects {
            match effect {
                Effect::Spawned { key, region } => {
                    if self.interest.regions.is_open(region) {
                        self.name(mirror, key);
                    }
                }
                Effect::Despawned { key, region, resided } => {
                    if let Some((from, since)) = resided {
                        self.interest.regions.departed(key, from, since);
                    }
                    // Owed whether or not a set withholds the entity: nothing of it is sent
                    // while one does, and the tombstone is there when the set ends.
                    self.leave(key, region, tick, TombstoneCause::Destroyed);
                }
                Effect::Moved { key, to, resided } => {
                    if let Some((from, since)) = resided {
                        self.interest.regions.departed(key, from, since);
                    }
                    self.moved(mirror, key, to, tick);
                }
            }
        }
        for &key in &absorbed.claims {
            if self.holds(key) {
                self.interest.set_claimed(key, mirror.claimed_by(key, self.player()));
            }
        }
        for &key in &absorbed.unnameable {
            if self.holds(key)
                && let Some(region) = mirror.region_of(key)
            {
                // It outgrew a datagram. The tombstone releases its handle and its slot and
                // leaves the client's copy standing.
                self.leave(key, region, tick, TombstoneCause::Left);
                self.interest.unnamed.insert(key);
            }
        }
    }

    fn moved(&mut self, mirror: &Mirror, key: StableKey, to: RegionId, tick: Tick) {
        let open = self.interest.regions.is_open(to);
        if self.owes_tombstone(key) {
            // The owed tombstone follows the entity on every move, withheld or not; the
            // entity enters an open region once it is acknowledged.
            self.leave(key, to, tick, TombstoneCause::Left);
            if open && !self.interest.regions.withholds(key) {
                self.name(mirror, key);
            }
        } else if self.interest.regions.withholds(key) {
            // Nothing of it is named while a set withholds it, and it enters nowhere.
        } else if self.holds(key) && open {
            // The client may fail to move it, its old region unloading in the same step:
            // it arrives whole beside its move.
            self.interest.resend_whole(key);
        } else if open {
            self.name(mirror, key);
        } else {
            // Named, or held unnamed, by a region it has left: the client may hold it.
            self.leave(key, to, tick, TombstoneCause::Left);
        }
    }

    // ---- Regions ----

    /// Notes where the player's own entity is: its region, if the atlas has it, and its
    /// translation, if it has one. What it lacks stands as it was last.
    pub(super) fn find_own(&mut self, shared: &Shared) {
        let Some(own) = shared.mirror.get(self.entity) else { return };
        if shared.config.atlas.cell(own.region).is_some() {
            self.home = Some(own.region);
        }
        self.own_at = own.translation(&shared.config.schema).or(self.own_at);
    }

    /// Whether the player's own entity is in the mirror, in a region of the atlas.
    pub(super) fn is_home(&self, shared: &Shared) -> bool {
        self.home.is_some() && shared.mirror.region_of(self.entity) == self.home
    }

    /// The regions the relevance rule gives the client, ascending, less those unavailable.
    pub(super) fn wanted(&self, shared: &Shared) -> BTreeSet<RegionId> {
        let atlas = &shared.config.atlas;
        let Some(cell) = self.home.and_then(|home| atlas.cell(home)) else {
            return BTreeSet::new();
        };
        atlas
            .within(cell, shared.config.policy.radius)
            .filter(|region| !self.unavailable.contains_key(region))
            .collect()
    }

    pub(super) fn make_unavailable(&mut self, shared: &Shared, region: RegionId) {
        self.unavailable.insert(region, shared.frames);
    }

    /// Whether the regions of the interest follow the relevance rule: they stand from the
    /// request of a full frame's cut, or from a gather that started over, until the frame
    /// is queued, and there are none before the first.
    fn follows(&self) -> bool {
        self.frames.is_cut() && !self.frames.is_stale() && !self.frames.is_awaited()
    }

    /// Applies the relevance rule once a gathered frame is absorbed.
    pub(super) fn relevance(&mut self, shared: &mut Shared, tick: Tick) {
        let frames = shared.frames;
        self.unavailable.retain(|_, since| frames - *since < u64::from(CUT_RETRY_TICKS));
        if !self.follows() {
            return;
        }
        let wanted = self.wanted(shared);
        let held: Vec<RegionId> = self.interest.regions.iter().map(|(region, _)| region).collect();
        for region in held {
            if !wanted.contains(&region) {
                self.drop_region(shared, region, tick);
            }
        }
        let missing: Vec<RegionId> = wanted
            .into_iter()
            .filter(|region| {
                !self.interest.regions.contains(*region)
                    && !self.asked.values().any(|asked| asked.contains(region))
            })
            .collect();
        // Asked for without room, a region's document is made, dropped and made again a second
        // later, each time with an `Irrelevant` that takes a little more of the room.
        if self.channel.room() >= 2 * MAX_FRAGMENTS_PER_MESSAGE {
            self.ask(shared, missing);
        }
    }

    /// Asks for the documents of regions that enter.
    fn ask(&mut self, shared: &mut Shared, regions: Vec<RegionId>) {
        if !regions.is_empty() {
            let id = shared.request(self.connection, regions.clone(), false);
            self.asked.insert(id, regions);
        }
    }

    /// A region leaves the client's relevance.
    pub(super) fn drop_region(&mut self, shared: &mut Shared, region: RegionId, stamp: Tick) {
        if !self.interest.regions.contains(region) {
            return;
        }
        let change = ServerMessage::Region { stamp, region, change: RegionChange::Irrelevant };
        let bytes = shared.encode(&change).expect("a message of a few bytes");
        let Some(message) = self.send(bytes) else { return };
        self.entering.remove(&region);
        if self.interest.regions.is_ready(region) {
            shared.changes.push(PackerOutput::Unready {
                connection: self.connection,
                player: self.player(),
                region,
            });
        }
        if self.interest.regions.leave(region, message) == RegionLeft::Open {
            let tick = shared.mirror.tick.unwrap_or(stamp);
            for key in shared.mirror.residents(region) {
                if self.holds(key) || self.interest.unnamed.contains(&key) {
                    self.leave(key, region, tick, TombstoneCause::Left);
                }
            }
        }
    }

    /// The answer to a request for entering regions.
    pub(super) fn regions_cut(
        &mut self,
        shared: &mut Shared,
        request: CutId,
        tick: Tick,
        unavailable: &[RegionId],
    ) {
        let Some(regions) = self.asked.remove(&request) else { return };
        if shared.mirror.tick != Some(tick) {
            shared.counters.void_cuts += 1;
            self.ask(shared, regions);
            return;
        }
        for &region in regions.iter().filter(|region| unavailable.contains(region)) {
            self.make_unavailable(shared, region);
        }
        // One that the client has left since is let go: its document will be stale.
        let wanted = self.wanted(shared);
        for region in regions {
            if wanted.contains(&region) && self.interest.regions.send(region, tick) {
                self.entering.insert(region, request);
            }
        }
    }

    /// Whether `region` is entering, cut at `stamp` for `request`, and lacks its document.
    pub(super) fn awaits(&self, request: CutId, region: RegionId, stamp: Option<Tick>) -> bool {
        let state = self.interest.regions.get(region);
        self.entering.get(&region) == Some(&request)
            && state
                .is_some_and(|state| !state.open && stamp.is_none_or(|stamp| stamp == state.stamp))
    }

    /// The document of an entering region, which the client [`awaits`](Self::awaits).
    pub(super) fn region_document(&mut self, shared: &mut Shared, document: &Arc<RegionRelevance>) {
        let (region, stamp) = (document.region, document.stamp);
        self.entering.remove(&region);
        match shared.encode_document(document) {
            Ok(bytes) if self.has_room(&bytes) => {
                self.send(bytes);
                for (_, bytes) in shared.kept.after(region, stamp) {
                    if !self.interest.regions.contains(region) {
                        break;
                    }
                    self.region_changed(shared, region, stamp, bytes);
                }
            }
            _ => self.region_unfit(shared, region, stamp),
        }
    }

    /// Whether the channel takes a region's message and a message of any length after it. A
    /// channel that is full ends its connection, as one whose peer reports nothing; so the
    /// regions of a client that reports at its own pace, all of them of the greatest length,
    /// wait for each other instead.
    fn has_room(&self, message: &[u8]) -> bool {
        let fragments = message.len().div_ceil(FRAGMENT_PAYLOAD_BYTES);
        fragments + MAX_FRAGMENTS_PER_MESSAGE <= self.channel.room()
    }

    /// The document of an entering region cannot be made after all.
    pub(super) fn region_refused(&mut self, shared: &mut Shared, region: RegionId) {
        let Some(tick) = shared.mirror.tick else { return };
        self.drop_region(shared, region, tick);
        self.make_unavailable(shared, region);
    }

    /// Sends a change of a region whose document is queued. `bytes` is `None` for one that
    /// fits no message. One of a single fragment has the room kept for it: the region leaves
    /// by a message as large.
    pub(super) fn region_changed(
        &mut self,
        shared: &mut Shared,
        region: RegionId,
        stamp: Tick,
        bytes: Option<Arc<[u8]>>,
    ) {
        match bytes {
            Some(bytes) if bytes.len() <= FRAGMENT_PAYLOAD_BYTES || self.has_room(&bytes) => {
                self.send(bytes);
            }
            _ => self.region_unfit(shared, region, stamp),
        }
    }

    fn region_unfit(&mut self, shared: &mut Shared, region: RegionId, stamp: Tick) {
        shared.counters.too_large += 1;
        self.drop_region(shared, region, shared.mirror.tick.unwrap_or(stamp));
        self.make_unavailable(shared, region);
    }

    /// Whether a change of `region` stamped `stamp` is to be queued now: the client holds
    /// the region by a document that lacks the change, and that document is queued.
    pub(super) fn takes_change(&self, region: RegionId, stamp: Tick) -> bool {
        !self.frames.holds_back()
            && !self.entering.contains_key(&region)
            && self.interest.regions.get(region).is_some_and(|state| tick_after(stamp, state.stamp))
    }

    // ---- What the client sends ----

    /// A `ClientReady`: a region that opens has its residents enter, and each entity of its
    /// set of departures is sent what became of it. One for a region whose document is not
    /// queued is a guess: the client was told of no such stamp.
    pub(super) fn ready(&mut self, shared: &mut Shared, ready: ClientReady) {
        if self.frames.holds_back() || self.entering.contains_key(&ready.region) {
            return;
        }
        match self.interest.regions.acknowledge(ready) {
            ReadyOutcome::Ignored => return,
            ReadyOutcome::Readied => {}
            ReadyOutcome::Opened(keys) => {
                let mirror = &shared.mirror;
                for key in mirror.residents(ready.region) {
                    if !self.interest.regions.withholds(key) {
                        self.name(mirror, key);
                    }
                }
                let tick = mirror.tick.unwrap_or(ready.tick);
                for key in keys {
                    self.settle(mirror, key, ready.region, tick);
                }
            }
        }
        shared.changes.push(PackerOutput::Ready {
            connection: self.connection,
            player: self.player(),
            region: ready.region,
        });
    }

    /// A receipt of the reliable channel.
    pub(super) fn receipt(&mut self, shared: &mut Shared, at: Instant, receipt: &Receipt) {
        let mut delivered = Vec::new();
        if self.channel.receipt(at, receipt, &mut delivered).is_err() {
            self.end(EndReason::Protocol);
            return;
        }
        for message in delivered {
            if let Some((region, keys)) = self.interest.regions.delivered(message) {
                let mirror = &shared.mirror;
                let tick = mirror.tick.expect("a region left at a frame's tick");
                for key in keys {
                    self.settle(mirror, key, region, tick);
                }
            }
            self.frames.delivered(message);
        }
    }

    // ---- The reliable channel ----

    /// Queues a message, or ends the connection of a client that has stopped reporting.
    pub(super) fn send(&mut self, message: Arc<[u8]>) -> Option<MessageSequence> {
        let queued = self.channel.queue(message);
        if queued.is_err() {
            self.end(EndReason::Protocol);
        }
        queued.ok()
    }

    /// Whether the channel stands still.
    pub(super) fn stalled(&self, now: Instant) -> bool {
        self.channel.stalled(now)
    }

    /// Appends the fragments due at `now` that the connection's rate allows.
    pub(super) fn fragments(
        &mut self,
        shared: &mut Shared,
        now: Instant,
        out: &mut Vec<PackerOutput>,
    ) {
        for _ in 0..MOST_FRAGMENTS {
            if self.next_fragment.is_some_and(|next| next > now) {
                return;
            }
            let mut bytes = Vec::new();
            if self.channel.next(now, &mut bytes).is_none() {
                // No credit is kept for the time in which nothing was due.
                self.next_fragment = None;
                return;
            }
            out.push(PackerOutput::Datagram { to: self.connection, bytes });
            shared.counters.fragments += 1;
            let hurried = self.frames.in_place().is_some_and(|frame| self.channel.begun(frame));
            let rate = if hurried {
                shared.config.join.packets_per_second
            } else {
                shared.config.budget.packets_per_second
            };
            self.next_fragment = Some(self.next_fragment.unwrap_or(now) + interval(rate));
        }
        self.next_fragment = self.next_fragment.max(Some(now));
    }

    /// The earliest instant a fragment is due at, `now` or later.
    pub(super) fn fragment_due(&self, now: Instant) -> Option<Instant> {
        let due = self.channel.due(now)?;
        Some(self.next_fragment.map_or(due, |next| next.max(due)))
    }
}

/// What passes between two datagrams at `rate` a second.
pub(super) fn interval(rate: u16) -> Duration {
    Duration::from_secs(1) / u32::from(rate.max(1))
}
