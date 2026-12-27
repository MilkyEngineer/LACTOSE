//! Per-client interest (architecture section 9.3): the relevance set, a priority
//! accumulator per relevant entity, a per-entity acked change tick, the connection's
//! handles and its packet ring, as the types the gather's frame and the packer share. The
//! packer itself (filling each packet by priority up to the client's cap, co-located
//! clients sharing per-region dirty lists) is `lactose-net`'s, milestone 4.
//!
//! Host-only: owned by the server's packing thread.

use std::collections::{BTreeMap, BTreeSet};

use lactose_core::{Error, ErrorKind, PlayerId, Result, StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_net_api::{Tombstone, TombstoneCause};

use crate::message::{ClientReady, MessageSequence};
use crate::packet::{
    AckField, ConnectionHandles, EntityHandle, PacketRecord, PacketRing, PacketSequence,
};
use crate::transport::{ConnectionId, MAX_DATAGRAM_BYTES};
use crate::wire::MAX_ENTITIES_PER_CLIENT;

/// The deployment's relevance rule: region membership within a radius of the player's
/// region, measured in regions as `RegionCell::distance` is. An entity is relevant to a
/// client only through the region it resides in: a set of entities relevant wherever they
/// are is not part of the rule, since naming an entity in a region the client has not
/// loaded contradicts what opens a region (D200).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RelevancePolicy {
    /// A region within this many regions of the player's is relevant.
    pub radius: u32,
}

/// A relevant entity's send priority, accumulated per frame from distance and staleness
/// and reset when the entity is sent, so an entity starved by the cap rises until it goes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Priority(pub u32);

impl Priority {
    /// Nothing accumulated.
    pub const ZERO: Self = Self(0);

    /// Adds `weight`, saturating.
    pub fn accumulate(&mut self, weight: u32) {
        self.0 = self.0.saturating_add(weight);
    }

    /// Back to zero: the entity was sent.
    pub fn reset(&mut self) {
        self.0 = 0;
    }
}

/// One relevant entity, as the packer tracks it for one client.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct EntityInterest {
    /// The entity's handle on this connection.
    pub handle: EntityHandle,
    /// Its send priority.
    pub priority: Priority,
    /// The newest tick of its state the client has acknowledged, or `None` until the
    /// first acknowledgement: the entity is then sent whole, every replicated component
    /// from the packer's mirror, until one is acknowledged, and by the rows changed since
    /// `acked` afterwards, less what the packer's configuration leaves out of an unclaimed
    /// entity's updates (D204). An entity the receiving player has claimed is sent whole in
    /// every packet that carries it (architecture section 9.4), whatever `acked` says.
    pub acked: Option<Tick>,
    /// The packet its newest state went out in and is not yet acknowledged, if any; a
    /// loss of that packet clears it so the entity is sent again.
    pub in_flight: Option<PacketSequence>,
    /// The tombstone owed, once the entity was destroyed or left the client's set; the
    /// entity is forgotten (or re-enters) once it is acknowledged.
    pub tombstone: Option<Tombstone>,
    /// Whether the receiving player has claimed the entity, as
    /// [`ClientInterest::set_claimed`] last said.
    pub claimed: bool,
    /// Whether the entity became relevant again while its tombstone was owed: once the
    /// tombstone is acknowledged it re-enters under a new handle instead of being
    /// forgotten.
    pub reentering: bool,
}

impl EntityInterest {
    fn entered(handle: EntityHandle, claimed: bool) -> Self {
        Self {
            handle,
            priority: Priority::ZERO,
            acked: None,
            in_flight: None,
            tombstone: None,
            claimed,
            reentering: false,
        }
    }

    /// Whether a packet that carries the entity's state carries it whole, every
    /// replicated component from the mirror: when nothing of it is acknowledged, and in
    /// every packet while the receiving player has it claimed. A whole send of an entity
    /// whose state is not acknowledged travels as a spawn, which the receiver stages as an
    /// upsert if the entity is live.
    #[must_use]
    pub const fn sends_whole(&self) -> bool {
        self.claimed || self.acked.is_none()
    }

    /// Whether the tombstone owed for the entity names its key on the wire and not its
    /// handle: when no state sent under its present handle is acknowledged, so the client
    /// may hold no handle for it (its spawn is lost or still to arrive, or it was never
    /// named and a region's document placed it). A tombstone under a handle the client
    /// never recorded would be dropped as unknown and the entity would stand for good.
    #[must_use]
    pub const fn tombstone_by_key(&self) -> bool {
        self.acked.is_none()
    }
}

/// One relevant region, as one client's packer holds it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RegionState {
    /// The stamp of the region's current relevance: the server tick its document was cut
    /// at, which its `Relevant` carries; for a region of a full frame, the frame's tick.
    pub stamp: Tick,
    /// Whether the packer may name the region's entities to the client.
    pub open: bool,
    /// Whether the client has acknowledged the region under this stamp
    /// ([`ClientReady`]): the server holds the player at the border of a region that is
    /// not ready (architecture section 14).
    pub ready: bool,
}

/// What left one region between the cut of a document sent to one client and the moment
/// that client lets go of it: the keys of the entities that resided in the region at the
/// document's stamp and have been destroyed or moved out of it since. No entity of a set
/// is named to that client while the set stands ([`RegionInterest::withholds`]).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DepartureSet {
    /// The region.
    pub region: RegionId,
    /// The stamp of the document.
    pub stamp: Tick,
    /// The `Irrelevant` whose delivery ends the set, once the region has left the
    /// client's relevance unopened; `None` while the region is relevant and unopened.
    pub leave: Option<MessageSequence>,
    /// The entities, by origin key.
    pub keys: BTreeSet<StableKey>,
}

/// What a [`ClientReady`] did.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ReadyOutcome {
    /// Nothing: the region is not relevant, the acknowledgement echoes another stamp
    /// than the region's current one, or the region is ready already.
    Ignored,
    /// The region was open, by a full frame, and is now ready.
    Readied,
    /// The region opened and is ready. Its residents enter, and each of these keys, the
    /// region's set of departures in ascending order, is owed what became of it
    /// ([`ClientInterest::settle`]).
    Opened(Vec<StableKey>),
}

/// How a region left a client's relevance.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum RegionLeft {
    /// The region was not relevant; nothing changed.
    NotRelevant,
    /// The region was open: each of its residents the client holds is owed a `Left`
    /// tombstone naming it, which the client settles by its unload.
    Open,
    /// The region had not opened, so the packer named none of its entities under this
    /// relevance and no tombstone is owed at the leave: the client's unload takes what
    /// its load placed. Its set of departures stands until the leave is delivered.
    Unopened,
}

/// The regions relevant to one client: each one's stamp, whether it is open and whether
/// it is ready, and the sets of departures. The rules are the crate's to keep, so the
/// fields are private.
///
/// - A region enters by [`send`](Self::send), unopened and not ready, or by a full frame
///   ([`ClientInterest::resync`], which replaces the whole set), open and not ready.
/// - It opens, and becomes ready, at a [`ClientReady`] that echoes its current stamp, and
///   by nothing else outside a full frame. An acknowledgement of an earlier stamp answers
///   a document the client no longer holds and changes nothing; one for a region that is
///   not relevant changes nothing; neither adds state, so a peer cannot grow it.
/// - It stops being ready when it leaves, and at a full frame.
/// - One set of departures stands for each region sent and not open, and one for each
///   leave of such a region the reliable channel has not yet reported delivered. A set
///   ends at its region's opening, at the delivery of its leave, and at a full frame.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct RegionInterest {
    regions: BTreeMap<RegionId, RegionState>,
    sets: Vec<DepartureSet>,
}

impl RegionInterest {
    /// No region.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `region` becomes relevant outside a full frame, by a `Relevant` whose document was
    /// cut at `stamp`: unopened, not ready, with an empty set of departures. The packer
    /// calls this before it absorbs any gather newer than `stamp`, so that every
    /// departure after the cut reaches the set. Returns `false`, changing nothing, if the
    /// region is relevant already.
    pub fn send(&mut self, region: RegionId, stamp: Tick) -> bool {
        if self.regions.contains_key(&region) {
            return false;
        }
        self.regions.insert(region, RegionState { stamp, open: false, ready: false });
        self.sets.push(DepartureSet { region, stamp, leave: None, keys: BTreeSet::new() });
        true
    }

    /// `region` leaves the client's relevance, by the `Irrelevant` the reliable channel
    /// carries as `message`. An unopened region's set of departures stands until
    /// [`delivered`](Self::delivered) names `message`: a datagram can overtake a region
    /// change, so an entity of the set named before the client has let go of the document
    /// would still meet the load.
    pub fn leave(&mut self, region: RegionId, message: MessageSequence) -> RegionLeft {
        let Some(state) = self.regions.remove(&region) else { return RegionLeft::NotRelevant };
        if state.open {
            return RegionLeft::Open;
        }
        for set in &mut self.sets {
            if set.region == region && set.leave.is_none() {
                set.leave = Some(message);
            }
        }
        RegionLeft::Unopened
    }

    /// The client's acknowledgement. Only one that echoes the current stamp of a relevant
    /// region counts.
    pub fn acknowledge(&mut self, ready: ClientReady) -> ReadyOutcome {
        let Some(state) = self.regions.get_mut(&ready.region) else { return ReadyOutcome::Ignored };
        if state.stamp != ready.tick || state.ready {
            return ReadyOutcome::Ignored;
        }
        state.ready = true;
        if state.open {
            return ReadyOutcome::Readied;
        }
        state.open = true;
        let at = self.sets.iter().position(|set| set.region == ready.region && set.leave.is_none());
        let keys = at.map(|at| self.sets.remove(at).keys).unwrap_or_default();
        ReadyOutcome::Opened(keys.into_iter().collect())
    }

    /// The reliable channel reports `message` delivered. If it is the leave of a region
    /// that left unopened, that set ends and its keys are returned in ascending order,
    /// each owed what became of it ([`ClientInterest::settle`]) with the set's region;
    /// `None` for any other message.
    pub fn delivered(&mut self, message: MessageSequence) -> Option<(RegionId, Vec<StableKey>)> {
        let at = self.sets.iter().position(|set| set.leave == Some(message))?;
        let set = self.sets.remove(at);
        Some((set.region, set.keys.into_iter().collect()))
    }

    /// A full frame cut at `tick` that holds the documents of `regions` and of no other:
    /// every set ends, and the relevant regions are from now exactly `regions`, each
    /// stamped `tick`, open, and not ready. A region that was relevant and is not in the
    /// frame is relevant no longer, whatever its state was: the client that applies the
    /// frame holds the frame's regions alone. The frame's documents are all cut at
    /// `tick`, so what leaves a region afterwards is named to the client under a handle.
    /// Reached through [`ClientInterest::resync`] alone, so that the regions, the
    /// entities and the handles cannot start over apart.
    pub(crate) fn full(&mut self, tick: Tick, regions: impl IntoIterator<Item = RegionId>) {
        self.sets.clear();
        self.regions = regions
            .into_iter()
            .map(|region| (region, RegionState { stamp: tick, open: true, ready: false }))
            .collect();
    }

    /// An entity left `from`, destroyed or moved, having resided there since the tick
    /// `since` (its spawn's or its last move's): it joins every set of `from` whose
    /// document is at least that new, which is every standing document that placed it.
    /// It stays in a set if it comes back, so an entity that left and returned still
    /// counts as one that was there at the cut. Returns whether any set took it.
    pub fn departed(&mut self, key: StableKey, from: RegionId, since: Tick) -> bool {
        let mut taken = false;
        for set in &mut self.sets {
            if set.region == from && !tick_after(since, set.stamp) {
                set.keys.insert(key);
                taken = true;
            }
        }
        taken
    }

    /// Whether a set holds `key`: the packer then names nothing of it to this client, no
    /// spawn, row, move, removal or tombstone, in whatever region the server has it.
    #[must_use]
    pub fn withholds(&self, key: StableKey) -> bool {
        self.sets.iter().any(|set| set.keys.contains(&key))
    }

    /// The state of `region`, if it is relevant.
    #[must_use]
    pub fn get(&self, region: RegionId) -> Option<RegionState> {
        self.regions.get(&region).copied()
    }

    /// Whether `region` is relevant.
    #[must_use]
    pub fn contains(&self, region: RegionId) -> bool {
        self.regions.contains_key(&region)
    }

    /// Whether `region` is relevant and open.
    #[must_use]
    pub fn is_open(&self, region: RegionId) -> bool {
        self.regions.get(&region).is_some_and(|state| state.open)
    }

    /// Whether `region` is relevant and acknowledged under its current stamp.
    #[must_use]
    pub fn is_ready(&self, region: RegionId) -> bool {
        self.regions.get(&region).is_some_and(|state| state.ready)
    }

    /// Every relevant region with its state, in ascending region order.
    #[must_use]
    pub fn iter(&self) -> RelevantRegions<'_> {
        RelevantRegions { entries: self.regions.iter() }
    }

    /// How many regions are relevant.
    #[must_use]
    pub fn len(&self) -> usize {
        self.regions.len()
    }

    /// Whether no region is relevant.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    /// The sets of departures that stand, oldest first.
    #[must_use]
    pub fn sets(&self) -> &[DepartureSet] {
        &self.sets
    }
}

/// Iterates relevant regions in ascending region order.
pub struct RelevantRegions<'a> {
    entries: std::collections::btree_map::Iter<'a, RegionId, RegionState>,
}

impl Iterator for RelevantRegions<'_> {
    type Item = (RegionId, RegionState);

    fn next(&mut self) -> Option<Self::Item> {
        self.entries.next().map(|(&region, &state)| (region, state))
    }
}

/// The per-client bandwidth cap (architecture section 9.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SendBudget {
    /// The most bytes one state datagram carries, at most [`MAX_DATAGRAM_BYTES`]. It is
    /// the state datagram's alone: a fragment of a reliable message is a whole
    /// `MAX_DATAGRAM_BYTES` whatever this says, and a receipt is as long as what it
    /// states.
    pub bytes_per_packet: u32,
    /// The send rate, twenty to thirty.
    pub packets_per_second: u16,
}

impl Default for SendBudget {
    fn default() -> Self {
        Self { bytes_per_packet: MAX_DATAGRAM_BYTES as u32 - 100, packets_per_second: 30 }
    }
}

/// Everything the server keeps per connected client to replicate to it.
#[derive(Clone, Debug)]
pub struct ClientInterest {
    /// The player.
    pub player: PlayerId,
    /// The connection.
    pub connection: ConnectionId,
    /// The cap.
    pub budget: SendBudget,
    /// The regions relevant to the client now, each with its stamp, whether it is open to
    /// the packer and whether the client has acknowledged it, and the sets of departures;
    /// a region entering is sent as a
    /// [`RegionRelevance`](lactose_net_api::RegionRelevance), one leaving as
    /// `RegionChange::Irrelevant`. The server holds the player at the border of a
    /// relevant region that is not ready (architecture section 14).
    pub regions: RegionInterest,
    /// The relevance set, by origin key, with each entity's state.
    pub entities: BTreeMap<StableKey, EntityInterest>,
    /// The entities the client may hold and the packer could not name, by origin key:
    /// each was refused a handle for the cap ([`enter`](Self::enter),
    /// [`resync`](Self::resync)), or was put here by the packer because its largest send
    /// does not fit a datagram, and has not been named, owed a tombstone or dropped by a
    /// full frame since. The client holds such an entity, if it does, as a region's
    /// document placed it, and is sent nothing of it until a handle is free. The set may
    /// hold a key the client lacks, which costs nothing: a tombstone by key for an entity
    /// the client lacks is skipped there, and a spawn of one it holds is an upsert. What
    /// it must not do is lose a key the cap refused while the client may hold the entity,
    /// since the tombstone that takes the entity back is found through it
    /// ([`leave`](Self::leave)). It is bounded by the entities the server's own world
    /// holds in the client's regions; no peer grows it.
    pub unnamed: BTreeSet<StableKey>,
    /// How many full frames have been cut for the connection, modulo 256:
    /// [`resync`](Self::resync) counts one. Every state datagram packed from this
    /// interest carries it, and so does the full frame the count was taken for; a
    /// receiver stages a state datagram only under the epoch of the last full frame it
    /// staged, since the handles of one frame's table name nothing of another's.
    pub epoch: u8,
    /// The connection's handle table, the server's copy.
    pub handles: ConnectionHandles,
    /// The packets in flight.
    pub packets: PacketRing,
}

impl ClientInterest {
    /// A client with nothing relevant yet.
    #[must_use]
    pub fn new(player: PlayerId, connection: ConnectionId, budget: SendBudget) -> Self {
        Self {
            player,
            connection,
            budget,
            regions: RegionInterest::new(),
            entities: BTreeMap::new(),
            unnamed: BTreeSet::new(),
            epoch: 0,
            handles: ConnectionHandles::new(),
            packets: PacketRing::new(PacketRing::DEFAULT_CAPACITY),
        }
    }

    /// Makes `key` relevant: assigns a handle and an [`EntityInterest`] with nothing
    /// acknowledged, so the entity is sent whole. An entity already relevant keeps its
    /// state. An entity whose tombstone is still owed is marked
    /// [`reentering`](EntityInterest::reentering) and keeps its handle until the
    /// tombstone is acknowledged, when it re-enters under a new one: the client releases
    /// the old handle when it stages the tombstone, so the old handle must never name the
    /// entity again. Returns the entity's current handle. Fails with `ResourceExhausted`
    /// if the interest holds
    /// [`MAX_ENTITIES_PER_CLIENT`] entities already,
    /// tombstones owed among them: the key is then recorded in
    /// [`unnamed`](Self::unnamed) and nothing else changes. The packer leaves the entity
    /// unnamed and enters it again when the interest holds fewer, so a receiver whose
    /// buffer holds that many slots never lacks one; and what becomes of the entity
    /// meanwhile is still owed to the client ([`leave`](Self::leave)). This is the only
    /// failure: under the cap a handle is always free.
    pub fn enter(&mut self, key: StableKey) -> Result<EntityHandle> {
        if let Some(entity) = self.entities.get_mut(&key) {
            if entity.tombstone.is_some() {
                entity.reentering = true;
            }
            return Ok(entity.handle);
        }
        if self.entities.len() >= MAX_ENTITIES_PER_CLIENT {
            self.unnamed.insert(key);
            return Err(Error::new(
                ErrorKind::ResourceExhausted,
                "the client is named as many entities as a connection may hold",
            ));
        }
        let handle = self.handles.assign(key)?;
        self.unnamed.remove(&key);
        self.entities.insert(key, EntityInterest::entered(handle, false));
        Ok(handle)
    }

    /// Owes the client `tombstone` for `key`: the entity was destroyed, or left the
    /// client's set alive in `tombstone.region`; the handle is released once the
    /// tombstone is acknowledged. Clears `in_flight`, so the tombstone goes out with the
    /// next packet. One whose tombstone is already owed stops
    /// [`reentering`](EntityInterest::reentering); `tombstone` replaces an owed
    /// [`Left`](TombstoneCause::Left) one, so the tombstone owed names where the entity is
    /// now (a client whose hook kept the entity for the first despawns it at the second,
    /// which it stages under the handle the first released), and an owed
    /// [`Destroyed`](TombstoneCause::Destroyed) one is kept.
    ///
    /// A key held [`unnamed`](Self::unnamed) is owed the tombstone as [`owe`](Self::owe)
    /// owes it, by key, and is unnamed no longer: the client may hold the copy a document
    /// placed, and nothing else would take it back. A key that is neither relevant nor
    /// unnamed is ignored. Fails as `ConnectionHandles::assign` does, for an unnamed key
    /// alone; the key then stays unnamed.
    pub fn leave(&mut self, key: StableKey, tombstone: Tombstone) -> Result<()> {
        if !self.entities.contains_key(&key) {
            return if self.unnamed.contains(&key) { self.owe(key, tombstone) } else { Ok(()) };
        }
        self.owed(key, tombstone);
        Ok(())
    }

    /// Owes the client `tombstone` for `key` whether or not the entity is relevant: for an
    /// entity with no state here, one the client holds only as a region's document placed
    /// it, a handle is assigned to carry the tombstone through the packet ring, with
    /// nothing acknowledged, so the tombstone travels by key
    /// ([`EntityInterest::tombstone_by_key`]). Otherwise as [`leave`](Self::leave). The
    /// key is [`unnamed`](Self::unnamed) no longer. The cap does not refuse it: a
    /// tombstone takes no slot at the client, and the handle that carries it counts
    /// against later [`enter`](Self::enter)s only until the tombstone is acknowledged.
    /// Fails, changing nothing, as `ConnectionHandles::assign` does: with
    /// `EntityHandle::CAPACITY` entities and tombstones held, which only a client that
    /// acknowledges nothing reaches.
    pub fn owe(&mut self, key: StableKey, tombstone: Tombstone) -> Result<()> {
        if !self.entities.contains_key(&key) {
            let handle = self.handles.assign(key)?;
            self.entities.insert(key, EntityInterest::entered(handle, false));
        }
        self.unnamed.remove(&key);
        self.owed(key, tombstone);
        Ok(())
    }

    /// What [`leave`](Self::leave) and [`owe`](Self::owe) do to an entity the interest
    /// holds.
    fn owed(&mut self, key: StableKey, tombstone: Tombstone) {
        let Some(entity) = self.entities.get_mut(&key) else { return };
        entity.reentering = false;
        let replaces = entity.tombstone.is_none_or(|owed| owed.cause == TombstoneCause::Left);
        if replaces {
            entity.tombstone = Some(tombstone);
            entity.in_flight = None;
        }
    }

    /// Sends an entity of a set of departures that has ended what became of it, at `tick`.
    /// `resides` is the region the server has the entity in now, `None` if it was
    /// destroyed; `from` is the region of the set. Nothing if another set still holds the
    /// entity: it waits for that set. One that resides in an open region
    /// [`enter`](Self::enter)s there, whole beside its move, and if a tombstone is owed
    /// under an older handle it re-enters once that is acknowledged, so the old handle is
    /// released before the entity has a new one; one the cap refuses there is held
    /// [`unnamed`](Self::unnamed), as [`enter`](Self::enter) records it, and that is not
    /// a failure. Any other is owed a tombstone: `Destroyed`, or `Left` naming `resides`.
    /// Fails as [`owe`](Self::owe) does, and for nothing else.
    pub fn settle(
        &mut self,
        key: StableKey,
        resides: Option<RegionId>,
        from: RegionId,
        tick: Tick,
    ) -> Result<()> {
        if self.regions.withholds(key) {
            return Ok(());
        }
        match resides {
            Some(region) if self.regions.is_open(region) => {
                // Refused for the cap alone, which `enter` has recorded.
                let _ = self.enter(key);
                Ok(())
            }
            Some(region) => self.owe(key, Tombstone { region, tick, cause: TombstoneCause::Left }),
            None => {
                self.owe(key, Tombstone { region: from, tick, cause: TombstoneCause::Destroyed })
            }
        }
    }

    /// Records whether the receiving player has claimed `key`. A change is owed to the
    /// client as a spawn of the live entity (its interpolation slot set or removed), so it
    /// voids what was acknowledged, as [`resend_whole`](Self::resend_whole) does. A key
    /// that is not relevant is ignored, and the interest remembers no claim for it: an
    /// entity [`enter`](Self::enter)s unclaimed, so the packer says the claim again after
    /// the `enter` that names an entity its mirror has claimed by this player. Who may
    /// claim what is not decided here; the interest carries the fact it is told.
    pub fn set_claimed(&mut self, key: StableKey, claimed: bool) {
        let Some(entity) = self.entities.get_mut(&key) else { return };
        if entity.claimed != claimed {
            entity.claimed = claimed;
            self.resend_whole(key);
        }
    }

    /// Owes the client a whole send of `key`, as if nothing of it were acknowledged: what
    /// the packer does when the entity moves between two regions the client has, so an
    /// entity the client could not spawn arrives whole beside its move. Every record in
    /// the ring stops counting for the entity, so an acknowledgement of a packet sent
    /// before this call never marks it acknowledged again. A key that is not relevant is
    /// ignored.
    pub fn resend_whole(&mut self, key: StableKey) {
        let Some(entity) = self.entities.get_mut(&key) else { return };
        entity.acked = None;
        entity.in_flight = None;
        self.packets.forget_states(entity.handle);
    }

    /// Records a packet the packer sent: each entity and tombstone it carried has its
    /// `in_flight` set to the packet and its priority reset, and the record enters the
    /// ring. When the ring is full its oldest record is evicted and treated as lost, as
    /// an expired one is.
    pub fn sent(&mut self, record: PacketRecord) {
        let handles = record.entities.iter().map(|&(handle, _)| handle);
        for handle in handles.chain(record.tombstones.iter().map(|&(handle, _)| handle)) {
            if let Some(entity) =
                self.handles.key_of(handle).and_then(|key| self.entities.get_mut(&key))
            {
                entity.in_flight = Some(record.sequence);
                entity.priority.reset();
            }
        }
        if let Some(evicted) = self.packets.record(record) {
            self.lost(&evicted);
        }
    }

    /// Applies the peer's acknowledgement field: every packet it covers is taken from the
    /// ring and each entity it carried advances its `acked` to the state's tick if newer
    /// and clears `in_flight` if it names that packet; records older than the field's
    /// window are expired as lost, clearing `in_flight` so their entities are sent again;
    /// an entity whose tombstone is acknowledged is forgotten and its handle released, or
    /// re-entered under a new handle if it is [`reentering`](EntityInterest::reentering).
    pub fn acknowledge(&mut self, ack: AckField) {
        let mut sequence = ack.latest;
        for _ in 0..=AckField::WINDOW {
            if ack.covers(sequence)
                && let Some(record) = self.packets.acknowledge(sequence)
            {
                self.delivered(&record);
            }
            sequence = PacketSequence(sequence.0.wrapping_sub(1));
        }
        let oldest_live = PacketSequence(ack.latest.0.wrapping_sub(AckField::WINDOW));
        for record in self.packets.expire(oldest_live) {
            self.lost(&record);
        }
    }

    /// The server's side of a full frame cut at `tick`, in one call, so that the regions,
    /// the entities and the handles start over together and in no order of the caller's:
    /// what the interest holds afterwards is what the frame holds, and nothing of what it
    /// held before.
    ///
    /// - `regions` are the regions whose documents the frame carries. They replace the
    ///   relevant regions outright, each stamped `tick`, open and not ready; every set of
    ///   departures ends. A region that was relevant and is not given is relevant no
    ///   longer: the client that applies the frame holds the frame's regions alone, and
    ///   acknowledges each again under the new stamp.
    /// - `entities` are the entities residing in those regions as the packer's mirror has
    ///   them at `tick`, each with whether the receiving player has claimed it, in the
    ///   order the frame is to name them. They replace the relevance set outright: the
    ///   handles and the packet ring start over, and each of the first
    ///   [`MAX_ENTITIES_PER_CLIENT`] enters under a
    ///   fresh handle, assigned in the order given, with `acked` at `tick`, since the
    ///   frame carries it whole on the reliable channel. A key given twice counts once.
    ///   Every tombstone owed is forgotten: the frame replaces what the client holds.
    /// - The entities past the cap are held [`unnamed`](Self::unnamed), which starts over
    ///   too: the frame's documents place them and its spawns do not name them. A key
    ///   the packer held there for its entity's size is not in `entities` and is the
    ///   packer's to put back after the call.
    ///
    /// - The [`epoch`](Self::epoch) advances by one, wrapping: the frame carries the new
    ///   value, and so does every state datagram packed after it.
    ///
    /// The full frame names exactly the entities in `entities` after the call.
    pub fn resync(
        &mut self,
        tick: Tick,
        regions: impl IntoIterator<Item = RegionId>,
        entities: impl IntoIterator<Item = (StableKey, bool)>,
    ) {
        self.regions.full(tick, regions);
        self.epoch = self.epoch.wrapping_add(1);
        self.handles.clear();
        self.packets.clear();
        self.entities.clear();
        self.unnamed.clear();
        for (key, claimed) in entities {
            if self.entities.contains_key(&key) {
                continue;
            }
            if self.entities.len() >= MAX_ENTITIES_PER_CLIENT {
                self.unnamed.insert(key);
                continue;
            }
            let handle = self.handles.assign(key).expect("fewer entities than handles");
            let entered = EntityInterest::entered(handle, claimed);
            self.entities.insert(key, EntityInterest { acked: Some(tick), ..entered });
        }
    }

    fn delivered(&mut self, record: &PacketRecord) {
        for &(handle, tick) in &record.entities {
            let Some(entity) =
                self.handles.key_of(handle).and_then(|key| self.entities.get_mut(&key))
            else {
                continue;
            };
            if entity.acked.is_none_or(|acked| tick_after(tick, acked)) {
                entity.acked = Some(tick);
            }
            if entity.in_flight == Some(record.sequence) {
                entity.in_flight = None;
            }
        }
        for &(handle, tombstone) in &record.tombstones {
            let Some(key) = self.handles.key_of(handle) else { continue };
            let Some(entity) = self.entities.get_mut(&key) else { continue };
            if entity.tombstone != Some(tombstone) {
                continue;
            }
            self.handles.release(handle);
            if entity.reentering {
                let handle = self.handles.assign(key).expect("a handle was just released");
                *entity = EntityInterest::entered(handle, entity.claimed);
            } else {
                self.entities.remove(&key);
            }
        }
    }

    fn lost(&mut self, record: &PacketRecord) {
        let handles = record.entities.iter().map(|&(handle, _)| handle);
        for handle in handles.chain(record.tombstones.iter().map(|&(handle, _)| handle)) {
            if let Some(entity) =
                self.handles.key_of(handle).and_then(|key| self.entities.get_mut(&key))
                && entity.in_flight == Some(record.sequence)
            {
                entity.in_flight = None;
            }
        }
    }
}

/// Whether `tick` is after `than` under the wrapping comparison the frames use.
const fn tick_after(tick: Tick, than: Tick) -> bool {
    let distance = tick.0.wrapping_sub(than.0);
    distance != 0 && distance < 1 << 31
}
