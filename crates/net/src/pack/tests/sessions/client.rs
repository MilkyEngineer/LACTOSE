//! A client by the rules of `lactose-net-host`'s README and of this crate's, "The receiver":
//! a network half that stages, and a world that applies what it staged, many frames in one
//! step or none. It holds what it is told and what a document places, and panics where a
//! rule says a server never brings it.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use lactose_asset_api::VersionTable;
use lactose_core::{ComponentKey, PlayerId, StableKey, Tick};
use lactose_ecs::{RegionId, RegionMode};
use lactose_net_api::{RegionChange, RegionRelevance, Tombstone, TombstoneCause};
use lactose_net_host::message::ClientReady;
use lactose_net_host::packet::{AckField, ConnectionHandles, EntityHandle, PacketSequence};
use lactose_net_host::transport::ConnectionId;
use lactose_sim::TimeScale;

use crate::channel::{ChannelReceiver, Direction};
use crate::wire::{
    FromServer, FullFrame, ServerMessage, StateDatagram, WireComponent, WireSchema, WireSpawn,
    WireValue, expand,
};

/// An entity's rows by component.
pub type Rows = BTreeMap<ComponentKey, Vec<u8>>;

/// What loading each region as it was cut at a tick places.
pub type Placed = BTreeMap<(RegionId, Tick), BTreeMap<StableKey, Rows>>;

/// What a region has beside its entities.
#[derive(Clone, PartialEq, Debug)]
pub struct Side {
    pub mode: RegionMode,
    pub assets: Option<VersionTable>,
}

pub struct Entity {
    pub region: RegionId,
    pub rows: BTreeMap<ComponentKey, WireValue>,
}

/// One frame as it is staged.
#[derive(Default)]
struct Staged {
    full: bool,
    changes: Vec<(RegionId, RegionChange)>,
    time_scale: Option<TimeScale>,
    spawns: Vec<WireSpawn>,
    moves: Vec<(StableKey, RegionId)>,
    removals: Vec<(StableKey, ComponentKey)>,
    rows: Vec<(StableKey, WireComponent)>,
    tombstones: Vec<(StableKey, Tombstone)>,
}

enum Pending {
    Region(RegionId, RegionChange),
    TimeScale(TimeScale),
}

/// See the module's text.
pub struct Client {
    pub id: ConnectionId,
    pub player: PlayerId,
    pub own: StableKey,
    /// Whether its connection is over, at either end.
    pub over: bool,
    /// The quarters of a tick between two of its receipts.
    pub reports_every: u64,
    /// When the last of its reliable messages arrives: none overtakes another.
    pub said_until: u64,

    receiver: ChannelReceiver,
    input: PacketSequence,
    acks: Option<AckField>,
    accepted: bool,
    /// Whether it stages no state datagram until a full frame comes.
    pub awaits: bool,
    epoch: Option<u8>,
    newest: Option<Tick>,
    handles: ConnectionHandles,
    /// The handles whose tombstones left the client's copy standing.
    released: BTreeMap<EntityHandle, (StableKey, Tombstone)>,
    pending: Vec<(Tick, Pending)>,
    /// The tick of the last state datagram staged after a full frame, and what it named.
    substituted: Option<(Tick, BTreeSet<Tick>)>,
    staged: Vec<Staged>,

    pub entities: BTreeMap<StableKey, Entity>,
    pub regions: BTreeMap<RegionId, Side>,
    pub time_scale: Option<TimeScale>,
    /// The tick of each failure it was told of and of each full frame, in order.
    pub failures: Vec<Tick>,
    pub frames: Vec<Tick>,
    /// Whether a load met an entity that lives in another region, for which it asks for a
    /// full frame.
    pub met: bool,
}

impl Client {
    pub fn new(id: ConnectionId, player: PlayerId, own: StableKey, reports_every: u64) -> Self {
        Self {
            id,
            player,
            own,
            over: false,
            reports_every,
            said_until: 0,
            receiver: ChannelReceiver::new(Direction::ToClient),
            input: PacketSequence::default(),
            acks: None,
            accepted: false,
            awaits: true,
            epoch: None,
            newest: None,
            handles: ConnectionHandles::new(),
            released: BTreeMap::new(),
            pending: Vec::new(),
            substituted: None,
            staged: Vec::new(),
            entities: BTreeMap::new(),
            regions: BTreeMap::new(),
            time_scale: None,
            failures: Vec::new(),
            frames: Vec::new(),
            met: false,
        }
    }

    /// Whether it has applied what it staged and waits for nothing it asked for.
    pub fn is_at_rest(&self) -> bool {
        !self.awaits && self.staged.is_empty()
    }

    pub fn names(&self) -> Vec<(StableKey, EntityHandle)> {
        self.handles.iter().collect()
    }

    /// The next input datagram's sequence and acknowledgement.
    pub fn input(&mut self) -> (PacketSequence, Option<AckField>) {
        let sequence = self.input;
        self.input = sequence.next();
        (sequence, self.acks)
    }

    pub fn receipt(&mut self) -> crate::wire::Receipt {
        let receipt = self.receiver.receipt();
        self.receiver.receipt_sent();
        receipt
    }

    // ---- The network half ----

    pub fn receive(&mut self, schema: &WireSchema, now: Instant, bytes: &[u8]) {
        match schema.parse_from_server(bytes).expect("the packer's bytes parse") {
            FromServer::State(state) => self.state(state),
            FromServer::Fragment(fragment) => {
                self.receiver.fragment(now, fragment).expect("a sender's fragment");
                while let Some((_, frame)) = self.receiver.take() {
                    let message = expand(&frame).expect("one frame");
                    self.message(schema.parse_message(&message).expect("it parses"));
                }
            }
            other => panic!("the packer sends no {other:?}"),
        }
    }

    fn message(&mut self, message: ServerMessage) {
        match message {
            ServerMessage::Accepted(accepted) => {
                assert!(!self.accepted, "accepted twice");
                assert_eq!((accepted.player, accepted.entity), (self.player, self.own));
                self.accepted = true;
            }
            ServerMessage::Full(frame) => self.full(frame),
            ServerMessage::Region { stamp, region, change } => {
                self.pending.push((stamp, Pending::Region(region, change)));
            }
            ServerMessage::Failure(event) => self.failures.push(event.tick),
            ServerMessage::TimeScale { from, scale } => {
                self.pending.push((from, Pending::TimeScale(scale)));
            }
        }
    }

    fn full(&mut self, frame: FullFrame) {
        let tick = frame.tick;
        assert!(self.accepted, "a full frame before the acceptance");
        assert!(
            self.newest.is_none_or(|newest| tick > newest),
            "{:?} is handed a full frame of {tick:?} and has staged {:?}",
            self.id,
            self.newest
        );
        self.handles.clear();
        self.released.clear();
        self.pending.retain(|(stamp, _)| *stamp > tick);
        self.epoch = Some(frame.epoch);
        self.awaits = false;
        self.newest = Some(tick);
        self.substituted = None;
        self.frames.push(tick);
        for spawn in &frame.spawns {
            self.handles.insert(spawn.handle, spawn.key()).expect("a handle for each");
        }
        let change = |region: &std::sync::Arc<RegionRelevance>| {
            assert_eq!(region.stamp, tick, "documents and spawns are of one tick");
            (region.region, RegionChange::Relevant(RegionRelevance::clone(region)))
        };
        self.staged.push(Staged {
            full: true,
            changes: frame.regions.iter().map(change).collect(),
            time_scale: Some(frame.time_scale),
            spawns: frame.spawns,
            ..Staged::default()
        });
    }

    fn state(&mut self, state: StateDatagram) {
        let tick = state.header.tick;
        if self.awaits
            || self.epoch != Some(state.epoch)
            || self.newest.is_some_and(|newest| tick <= newest)
        {
            return;
        }
        self.newest = Some(tick);
        let mut staged = Staged::default();
        if !self.take_pending(tick, &mut staged) {
            // Two changes of one region: those before the second alone, and no datagram.
            self.staged.push(staged);
            return;
        }
        let named: BTreeSet<Tick> = state.substituted.iter().copied().collect();
        if let Some((last, before)) = &self.substituted {
            let late = named.iter().find(|&tick| tick <= last && !before.contains(tick));
            assert_eq!(late, None, "first told late, at {tick:?}");
        }
        self.substituted = Some((tick, named));

        for spawn in &state.spawns {
            self.handles.insert(spawn.handle, spawn.key()).expect("a free handle");
            self.released.retain(|released, _| released.index != spawn.handle.index);
        }
        let key = |handle| self.handles.key_of(handle).expect("a handle the client has");
        staged.moves = state.moves.iter().map(|&(of, region)| (key(of), region)).collect();
        staged.removals = state.removals.iter().map(|&(of, gone)| (key(of), gone)).collect();
        staged.rows = state.rows.into_iter().map(|row| (key(row.handle), row.component)).collect();
        assert!(state.statements.iter().all(|&(of, _)| self.handles.key_of(of).is_some()));
        staged.spawns = state.spawns;
        for (handle, tombstone) in state.tombstones {
            let key = match self.released.get(&handle) {
                Some(&(key, before)) if before != tombstone => key,
                Some(_) => continue,
                None => match self.handles.release(handle) {
                    Some(key) => key,
                    None => continue,
                },
            };
            staged.tombstones.push((key, tombstone));
            self.release(handle, key, tombstone);
        }
        for (key, tombstone) in state.key_tombstones {
            staged.tombstones.push((key, tombstone));
            let held = self.handles.handle_of(key);
            if let Some(handle) = held {
                self.handles.release(handle);
            }
            let of = |(&handle, (of, _)): (&EntityHandle, &(StableKey, _))| {
                (*of == key).then_some(handle)
            };
            if let Some(handle) = held.or_else(|| self.released.iter().find_map(of)) {
                self.release(handle, key, tombstone);
            }
        }
        self.acks = Some(AckField::received(self.acks, state.header.sequence));
        self.staged.push(staged);
    }

    /// Notes a released handle for as long as its tombstone may change.
    fn release(&mut self, handle: EntityHandle, key: StableKey, tombstone: Tombstone) {
        if tombstone.cause == TombstoneCause::Left {
            self.released.insert(handle, (key, tombstone));
        } else {
            self.released.remove(&handle);
        }
    }

    /// Moves what is pending and stamped by `tick` into `staged`, and returns `false` before a
    /// second change of one region.
    fn take_pending(&mut self, tick: Tick, staged: &mut Staged) -> bool {
        let mut changed = BTreeSet::new();
        let mut at = 0;
        while let Some((stamp, pending)) = self.pending.get(at) {
            if *stamp > tick {
                at += 1;
                continue;
            }
            if let Pending::Region(region, _) = pending
                && !changed.insert(*region)
            {
                return false;
            }
            match self.pending.remove(at).1 {
                Pending::Region(region, change) => staged.changes.push((region, change)),
                Pending::TimeScale(scale) => staged.time_scale = Some(scale),
            }
        }
        true
    }

    // ---- The world ----

    /// One step that applies the oldest `most` of the frames staged. Returns each region it
    /// loaded.
    pub fn step(&mut self, most: usize, placed: &Placed) -> Vec<ClientReady> {
        let frames: Vec<Staged> = self.staged.drain(..most.min(self.staged.len())).collect();
        let mut unload: BTreeSet<RegionId> = BTreeSet::new();
        let mut load: BTreeMap<RegionId, RegionRelevance> = BTreeMap::new();
        let mut sides: BTreeMap<RegionId, Vec<RegionChange>> = BTreeMap::new();
        // The last frame that loads or unloads each region, and the last full one: what an
        // earlier frame says of an entity in one is of a copy that is gone.
        let mut turned: BTreeMap<RegionId, usize> = BTreeMap::new();
        let mut full = None;
        for (at, frame) in frames.iter().enumerate() {
            if frame.full {
                full = Some(at);
                load.clear();
                sides.clear();
                unload = self.regions.keys().copied().collect();
            }
            self.time_scale = frame.time_scale.or(self.time_scale);
            for (region, change) in &frame.changes {
                match change {
                    RegionChange::Relevant(document) => {
                        load.insert(*region, document.clone());
                        turned.insert(*region, at);
                    }
                    RegionChange::Irrelevant => {
                        load.remove(region);
                        sides.remove(region);
                        unload.insert(*region);
                        turned.insert(*region, at);
                    }
                    other => sides.entry(*region).or_default().push(other.clone()),
                }
            }
        }
        for region in &unload {
            self.regions.remove(region);
            self.entities.retain(|_, entity| entity.region != *region);
        }
        let readied = load.into_values().map(|document| self.load(document, placed)).collect();
        for (region, changes) in sides {
            let Some(side) = self.regions.get_mut(&region) else { continue };
            for change in changes {
                match change {
                    RegionChange::Mode(mode) => side.mode = mode,
                    RegionChange::Assets(table) => side.assets = Some(table),
                    RegionChange::Relevant(_) | RegionChange::Irrelevant => unreachable!("taken"),
                }
            }
        }
        for (at, frame) in frames.into_iter().enumerate() {
            let stale = |region| {
                full.is_some_and(|full| full > at)
                    || turned.get(&region).is_some_and(|&turned| turned > at)
            };
            self.apply(frame, stale);
        }
        readied
    }

    fn load(&mut self, document: RegionRelevance, placed: &Placed) -> ClientReady {
        let RegionRelevance { region, stamp, mode, assets, .. } = document;
        let before = self.regions.insert(region, Side { mode, assets });
        assert_eq!(before, None, "{:?} loads {region:?} over itself", self.id);
        for (&key, rows) in &placed[&(region, stamp)] {
            if self.entities.contains_key(&key) {
                self.met = true;
                continue;
            }
            let exact = |(&component, bytes): (&ComponentKey, &Vec<u8>)| {
                (component, WireValue::Exact(bytes.clone()))
            };
            let rows = rows.iter().map(exact).collect();
            self.entities.insert(key, Entity { region, rows });
        }
        ClientReady { region, tick: stamp }
    }

    /// Applies what a frame says of entities: its spawns, moves, removals, rows and tombstones,
    /// but for what a later frame of the step made `stale`.
    fn apply(&mut self, frame: Staged, stale: impl Fn(RegionId) -> bool) {
        for spawn in frame.spawns {
            let key = spawn.key();
            let lives = self.entities.get_mut(&key);
            if stale(spawn.region) || lives.as_ref().is_some_and(|entity| stale(entity.region)) {
                continue;
            }
            let rows = spawn.components.into_iter().map(|row| (row.component, row.value));
            if let Some(entity) = lives {
                entity.rows.extend(rows);
            } else {
                let region = spawn.region;
                assert!(
                    self.regions.contains_key(&region),
                    "{:?} is sent {key:?} in {region:?}, which it lacks",
                    self.id
                );
                self.entities.insert(key, Entity { region, rows: rows.collect() });
            }
        }
        for (key, region) in frame.moves {
            let Some(entity) = self.entities.get_mut(&key) else { continue };
            if stale(region) || stale(entity.region) {
                continue;
            }
            assert!(
                self.regions.contains_key(&region),
                "{:?} moves {key:?} into {region:?}, which it lacks",
                self.id
            );
            entity.region = region;
        }
        let fresh = |entity: &&mut Entity| !stale(entity.region);
        for (key, component) in frame.removals {
            if let Some(entity) = self.entities.get_mut(&key).filter(fresh) {
                entity.rows.remove(&component);
            }
        }
        for (key, row) in frame.rows {
            if let Some(entity) = self.entities.get_mut(&key).filter(fresh) {
                entity.rows.insert(row.component, row.value);
            }
        }
        for (key, tombstone) in frame.tombstones {
            let stands = |entity: &Entity| {
                stale(entity.region)
                    || tombstone.cause == TombstoneCause::Left && tombstone.region == entity.region
            };
            if self.entities.get(&key).is_some_and(|entity| !stands(entity)) {
                self.entities.remove(&key);
            }
        }
    }
}
