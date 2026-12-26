//! What an update of an entity holds, and the changes that owe one: a random stream of a few
//! entities over a link that loses and reorders, each datagram held to the rule as it leaves,
//! and what a receiver has of it held to the world.
//!
//! Its components stand in for a character's: a transform, a small row that changes with it,
//! and two larger ones that a client does without of an entity its player has not claimed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use lactose_core::{ComponentKey, PlainArray, StableKey, Tick, xxh64};
use lactose_ecs::RegionId;
use lactose_math::{Canonical, Quat, Scalar, Vec3};
use lactose_net_host::interest::{RelevancePolicy, SendBudget};
use lactose_net_host::packet::{AckField, EntityHandle};
use lactose_net_host::transport::ConnectionId;
use lactose_net_host::wire::DATAGRAM_STATE;
use lactose_reflect::{Reflect, Registry, component};

use super::hand::*;
use crate::pack::{JoinBudget, PackerConfig};
use crate::random::Draws;
use crate::wire::{
    FullFrame, ServerMessage, StateDatagram, TransformForm, WireComponent, WireForm, WireSchema,
    WireSpawn, WireValue,
};

/// What a character is in.
#[component(key = "updates::gait", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Gait(#[field(id = 1)] pub PlainArray<u64, 3>);

/// Two velocities.
#[component(key = "updates::drift", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Drift(#[field(id = 1)] pub PlainArray<u64, 6>);

/// What drives an animation.
#[component(key = "updates::params", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Params(#[field(id = 1)] pub PlainArray<u64, 9>);

/// What a player's own entity has beside the rest.
#[component(key = "updates::carried", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Carried(#[field(id = 1)] pub PlainArray<u64, 47>);

/// The two that are left out where a test leaves any out.
pub const LISTED: [ComponentKey; 2] = [Drift::KEY, Params::KEY];

pub const OWN: u64 = 1;

/// A packer over four regions in a row, `omits` left out, a client's radius reaching two.
pub fn config(budget: SendBudget, omits: &[ComponentKey]) -> PackerConfig {
    let mut registry = Registry::new();
    registry.register::<Stand>().expect("a new key");
    registry.register::<Gait>().expect("a new key");
    registry.register::<Drift>().expect("a new key");
    registry.register::<Params>().expect("a new key");
    registry.register::<Carried>().expect("a new key");
    let at = |offset| u16::try_from(offset).expect("small");
    let form = WireForm {
        transform: Some(TransformForm {
            component: Stand::KEY,
            translation: at(core::mem::offset_of!(Stand, translation)),
            rotation: at(core::mem::offset_of!(Stand, rotation)),
        }),
        phase: None,
        origins: BTreeMap::new(),
    };
    PackerConfig {
        schema: Arc::new(WireSchema::new(&registry, form).expect("the form fits the registry")),
        policy: RelevancePolicy { radius: 2 },
        atlas: row(&[R1, R2, R3, R4]),
        budget,
        join: JoinBudget::default(),
        unclaimed_omits: omits.iter().copied().collect(),
    }
}

/// A transform at `at`.
pub fn stand(at: Vec3) -> Row {
    let mut bytes = at.to_canonical_bytes().to_vec();
    bytes.extend_from_slice(Quat::IDENTITY.to_canonical_bytes().as_ref());
    (Stand::KEY, bytes)
}

/// Whole metres.
pub fn metres(x: i32, y: i32, z: i32) -> Vec3 {
    Vec3::new(Scalar::from_i32(x), Scalar::from_i32(y), Scalar::from_i32(z))
}

/// A `T` of nothing but `word`.
pub fn words<T: Reflect>(word: u64) -> Row {
    (T::KEY, word.to_le_bytes().repeat(size_of::<T>() / size_of::<u64>()))
}

/// The digest of every state datagram that left, in order. A fragment is not in it: its bytes
/// are the compressor's.
pub fn digest(sent: &[(ConnectionId, Vec<u8>)]) -> u64 {
    let mut bytes = Vec::new();
    for (to, datagram) in sent.iter().filter(|(_, bytes)| bytes[0] == DATAGRAM_STATE) {
        bytes.extend_from_slice(&to.0.to_le_bytes());
        bytes.extend_from_slice(&u32::try_from(datagram.len()).expect("small").to_le_bytes());
        bytes.extend_from_slice(datagram);
    }
    xxh64(&bytes, 0)
}

/// A row of the world: its bytes, the tick they changed at and the tick the entity gained it.
struct Held {
    bytes: Vec<u8>,
    changed: u32,
    gained: u32,
}

struct Live {
    region: RegionId,
    claimed: bool,
    rows: BTreeMap<ComponentKey, Held>,
    lost: BTreeMap<ComponentKey, u32>,
}

/// What a client has of one entity.
struct Has {
    key: StableKey,
    region: RegionId,
    claimed: bool,
    /// Each row, and the tick of the datagram or the frame that carried it.
    rows: BTreeMap<ComponentKey, (u32, WireValue)>,
}

/// A client as far as its rows go.
#[derive(Default)]
struct Receiver {
    epoch: Option<u8>,
    newest: u32,
    acks: Option<AckField>,
    has: BTreeMap<EntityHandle, Has>,
}

impl Receiver {
    fn full(&mut self, frame: &FullFrame) {
        self.epoch = Some(frame.epoch);
        self.newest = frame.tick.0;
        self.has.clear();
        for spawn in &frame.spawns {
            self.spawn(spawn, frame.tick.0);
        }
    }

    fn spawn(&mut self, spawn: &WireSpawn, tick: u32) {
        let (key, region, claimed) = (spawn.key(), spawn.region, spawn.claimed);
        let fresh = || Has { key, region, claimed, rows: BTreeMap::new() };
        let has = self.has.entry(spawn.handle).or_insert_with(fresh);
        assert_eq!(has.key, key, "a handle names one entity until it is released");
        (has.region, has.claimed) = (region, claimed);
        for WireComponent { component, value } in &spawn.components {
            has.rows.insert(*component, (tick, value.clone()));
        }
    }

    /// Whether the datagram was staged: under the frame's epoch, and newer than the last.
    fn stage(&mut self, state: &StateDatagram) -> bool {
        let tick = state.header.tick.0;
        if self.epoch != Some(state.epoch) || tick <= self.newest {
            return false;
        }
        self.newest = tick;
        self.acks = Some(AckField::received(self.acks, state.header.sequence));
        for spawn in &state.spawns {
            self.spawn(spawn, tick);
        }
        for (handle, region) in &state.moves {
            self.has.get_mut(handle).expect("spawned").region = *region;
        }
        for (handle, component) in &state.removals {
            self.has.get_mut(handle).expect("spawned").rows.remove(component);
        }
        for row in &state.rows {
            let has = self.has.get_mut(&row.handle).expect("spawned");
            has.rows.insert(row.component.component, (tick, row.component.value.clone()));
        }
        for (handle, _) in &state.tombstones {
            self.has.remove(handle);
        }
        for (key, _) in &state.key_tombstones {
            self.has.retain(|_, has| has.key != *key);
        }
        true
    }
}

/// How often the stream met each case.
#[derive(Default, Debug)]
struct Met {
    /// Rows of a listed component in a delta, each for a gain.
    gains: u32,
    removals: u32,
    /// Whole sends with a listed component: of an entity new to the client, after a move
    /// between two regions it has, after a change of claim.
    spawns: u32,
    moved: u32,
    reclaimed: u32,
    /// Claimed entities' updates with one.
    claimed: u32,
    /// Entities passed over with nothing but a listed row changed.
    passed: u32,
    lost: u32,
    late: u32,
}

/// The stream.
struct Stream {
    hand: Hand,
    connection: ConnectionId,
    draws: Draws,
    omits: BTreeSet<ComponentKey>,
    live: BTreeMap<StableKey, Live>,
    /// The rows of the world at each tick.
    past: Vec<BTreeMap<(StableKey, ComponentKey), Vec<u8>>>,
    receiver: Receiver,
    /// Each datagram on its way, with the tick it arrives at.
    flying: Vec<(u32, StateDatagram)>,
    states: usize,
    messages: usize,
    next: u64,
    /// Entities that changed region or claim since they were last sent whole.
    changed: BTreeMap<StableKey, bool>,
    met: Met,
}

impl Stream {
    /// `stands` is whether the player's own entity has a transform.
    fn new(seed: u64, omits: &[ComponentKey], stands: bool) -> Self {
        println!("seed {seed}");
        let mut hand = Hand::with(config(SendBudget::default(), omits));
        let own = [words::<Gait>(0), words::<Drift>(0), words::<Params>(0), words::<Carried>(0)];
        hand.spawn(key(OWN), R1, &own);
        hand.claim(key(OWN), Some(player(1)));
        let row = |(component, bytes): Row| (component, Held { bytes, changed: 1, gained: 1 });
        let mut rows: BTreeMap<ComponentKey, Held> = own.into_iter().map(row).collect();
        if stands {
            hand.set(key(OWN), stand(Vec3::ZERO));
            rows.extend([row(stand(Vec3::ZERO))]);
        }
        let own = Live { region: R1, claimed: true, rows, lost: BTreeMap::new() };
        let mut stream = Self {
            hand,
            connection: ConnectionId(1),
            draws: Draws::new(seed),
            omits: omits.iter().copied().collect(),
            live: BTreeMap::from([(key(OWN), own)]),
            past: vec![BTreeMap::new()],
            receiver: Receiver::default(),
            flying: Vec::new(),
            states: 0,
            messages: 0,
            next: OWN + 1,
            changed: BTreeMap::new(),
            met: Met::default(),
        };
        for _ in 0..24 {
            stream.spawn(1);
        }
        stream.hand.step();
        stream.remember();
        stream.connection = stream.hand.admit(1, key(OWN));
        stream.hand.peer(stream.connection).acknowledges = false;
        stream
    }

    fn chance(&mut self, permille: u64) -> bool {
        self.draws.below(1000) < permille
    }

    fn region(&mut self) -> RegionId {
        [R1, R2, R3, R4][usize::try_from(self.draws.below(4)).expect("small")]
    }

    /// An entity that is not the player's own.
    fn one(&mut self) -> StableKey {
        let at = 1 + self.draws.below(self.live.len() as u64 - 1);
        *self.live.keys().nth(usize::try_from(at).expect("small")).expect("so many")
    }

    /// Gives a row, new or changed, at `tick`.
    fn set(&mut self, key: StableKey, tick: u32, (component, bytes): Row) {
        self.hand.set(key, (component, bytes.clone()));
        let live = self.live.get_mut(&key).expect("live");
        live.lost.remove(&component);
        let held = live.rows.entry(component);
        let held = held.or_insert(Held { bytes: Vec::new(), changed: tick, gained: tick });
        (held.bytes, held.changed) = (bytes, tick);
    }

    fn spawn(&mut self, tick: u32) {
        let (key, region) = (key(self.next), self.region());
        self.next += 1;
        self.hand.spawn(key, region, &[]);
        let live = Live { region, claimed: false, rows: BTreeMap::new(), lost: BTreeMap::new() };
        self.live.insert(key, live);
        let at = self.place();
        self.set(key, tick, stand(at));
        self.set(key, tick, words::<Gait>(u64::from(tick)));
        for listed in LISTED {
            if self.chance(700) {
                let row = self.listed(listed);
                self.set(key, tick, row);
            }
        }
    }

    fn place(&mut self) -> Vec3 {
        let mut along = || i32::try_from(self.draws.below(80)).expect("small") - 40;
        metres(along(), 0, along())
    }

    fn listed(&mut self, component: ComponentKey) -> Row {
        let word = self.draws.word();
        if component == Drift::KEY { words::<Drift>(word) } else { words::<Params>(word) }
    }

    /// What one tick changes in the world.
    fn stir(&mut self) {
        let tick = self.hand.tick + 1;
        if self.chance(20) && self.live.len() > 12 {
            let key = self.one();
            self.hand.despawn(key);
            self.live.remove(&key);
        }
        if self.chance(40) && self.live.len() < 32 {
            self.spawn(tick);
        }
        if self.chance(60) {
            let (key, to) = (self.one(), self.region());
            let live = self.live.get_mut(&key).expect("live");
            if live.region != to {
                live.region = to;
                self.hand.move_to(key, to);
                self.changed.insert(key, false);
            }
        }
        if self.chance(30) {
            let key = self.one();
            let live = self.live.get_mut(&key).expect("live");
            live.claimed = !live.claimed;
            self.hand.claim(key, live.claimed.then_some(player(1)));
            self.changed.insert(key, true);
        }
        let mut gained = None;
        if self.chance(300) {
            let (key, which) = (self.one(), self.draws.below(2));
            let component = LISTED[usize::try_from(which).expect("small")];
            let live = self.live.get_mut(&key).expect("live");
            if !live.rows.contains_key(&component) {
                let row = self.listed(component);
                self.set(key, tick, row);
                gained = Some((key, component));
            } else if live.rows[&component].gained < tick {
                live.rows.remove(&component);
                live.lost.insert(component, tick);
                self.hand.unset(key, component);
            }
        }
        let keys: Vec<StableKey> = self.live.keys().copied().collect();
        for key in keys {
            let holds: Vec<ComponentKey> = self.live[&key].rows.keys().copied().collect();
            // One in three stands, and what is listed of it still changes.
            let moves = self.chance(600);
            for component in holds {
                if gained == Some((key, component)) {
                    continue;
                }
                let row = if LISTED.contains(&component) {
                    self.listed(component)
                } else if !moves {
                    continue;
                } else if component == Stand::KEY {
                    let at = if key == super::hand::key(OWN) { Vec3::ZERO } else { self.place() };
                    stand(at)
                } else if component == Gait::KEY {
                    words::<Gait>(u64::from(tick))
                } else {
                    words::<Carried>(u64::from(tick))
                };
                self.set(key, tick, row);
            }
        }
        if tick == 200 || tick == 400 {
            self.hand.ask(self.connection);
        }
    }

    fn remember(&mut self) {
        let rows = self.live.iter().flat_map(|(&key, live)| {
            live.rows.iter().map(move |(&component, held)| ((key, component), held.bytes.clone()))
        });
        self.past.push(rows.collect());
        assert_eq!(self.past.len() as u32, self.hand.tick + 1);
    }

    /// One tick, on a link that loses so many of a thousand and delays by up to `delay` ticks.
    fn tick(&mut self, stirs: bool, loss: u64, delay: u64) {
        if stirs {
            self.stir();
        }
        self.hand.step();
        self.remember();
        let tick = self.hand.tick;
        let peer = self.hand.peer(self.connection);
        let messages: Vec<ServerMessage> =
            peer.messages[self.messages..].iter().map(|(_, message)| message.clone()).collect();
        let states: Vec<StateDatagram> = peer.states[self.states..].to_vec();
        self.messages += messages.len();
        self.states += states.len();
        for state in states {
            self.check(&state);
            if self.chance(loss) {
                self.met.lost += 1;
            } else {
                let at = tick + u32::try_from(self.draws.below(delay + 1)).expect("small");
                self.flying.push((at, state));
            }
        }
        for message in &messages {
            if let ServerMessage::Full(frame) = message {
                self.receiver.full(frame);
            }
        }
        for (_, state) in self.flying.extract_if(.., |&mut (at, _)| at <= tick) {
            self.met.late += u32::from(!self.receiver.stage(&state));
        }
        if !self.chance(loss) {
            self.hand.acknowledge(self.connection, self.receiver.acks);
        }
    }

    /// Holds a datagram that just left to the rule, by the acknowledged ticks it was made
    /// from, which nothing has moved since.
    fn check(&mut self, state: &StateDatagram) {
        let interest = self.hand.interest(self.connection);
        assert_eq!(state.epoch, interest.epoch);
        let key_of = |handle| interest.handles.key_of(handle).expect("a handle of the table");
        for spawn in &state.spawns {
            let live = &self.live[&spawn.key()];
            let told: BTreeSet<ComponentKey> =
                spawn.components.iter().map(|component| component.component).collect();
            assert!(told.iter().eq(live.rows.keys()), "a whole send holds every row");
            let gone = state.removals.iter().filter(|(handle, _)| *handle == spawn.handle);
            assert!(gone.map(|(_, component)| component).eq(live.lost.keys()), "and removal");
            if LISTED.iter().any(|listed| told.contains(listed)) {
                match self.changed.remove(&spawn.key()) {
                    None => self.met.spawns += 1,
                    Some(false) => self.met.moved += 1,
                    Some(true) => self.met.reclaimed += 1,
                }
            }
        }
        let mut told: BTreeMap<StableKey, BTreeSet<ComponentKey>> = BTreeMap::new();
        let mut removed = told.clone();
        for row in &state.rows {
            told.entry(key_of(row.handle)).or_default().insert(row.component.component);
        }
        for &(handle, component) in &state.removals {
            removed.entry(key_of(handle)).or_default().insert(component);
        }
        for spawn in &state.spawns {
            removed.remove(&spawn.key());
        }
        for (&key, entity) in &interest.entities {
            // Of one not acknowledged the spawn was checked, and of one that ends nothing is said.
            let (Some(Tick(acked)), None) = (entity.acked, entity.tombstone) else { continue };
            let (rows, lost) = (told.remove(&key), removed.remove(&key));
            let live = &self.live[&key];
            let owed = |(component, held): (&ComponentKey, &Held)| {
                let gained = !self.omits.contains(component) || held.gained > acked;
                (entity.claimed || held.changed > acked && gained).then_some(*component)
            };
            let owed: BTreeSet<ComponentKey> = live.rows.iter().filter_map(owed).collect();
            let gone = live.lost.iter().filter(|&(_, &at)| at > acked);
            let gone: BTreeSet<ComponentKey> = gone.map(|(&component, _)| component).collect();
            if rows.is_none() && lost.is_none() {
                let changed = live.rows.values().any(|held| held.changed > acked);
                self.met.passed += u32::from(changed && owed.is_empty() && gone.is_empty());
                continue;
            }
            let (rows, lost) = (rows.unwrap_or_default(), lost.unwrap_or_default());
            assert!(!owed.is_empty() || !gone.is_empty(), "{key:?} is due of nothing");
            assert_eq!((&rows, &lost), (&owed, &gone), "{key:?}, acknowledged at {acked}");
            let listed = LISTED.iter().filter(|listed| rows.contains(listed)).count();
            let listed = u32::try_from(listed).expect("two at most");
            self.met.removals += u32::try_from(lost.len()).expect("small");
            if entity.claimed {
                self.met.claimed += listed.min(1);
            } else {
                self.met.gains += listed;
            }
        }
        assert!(told.is_empty() && removed.is_empty(), "{told:?} {removed:?}");
    }

    /// Holds what the client has to the world: every row, but that where `lags` a listed one
    /// of an unclaimed entity is what the world had at the tick it was carried at. Returns how
    /// many of those are not what the world has now.
    fn compare(&self, lags: bool) -> u32 {
        let interest = self.hand.interest(self.connection);
        let schema = &self.hand.packer.shared.config.schema;
        let mut has: BTreeMap<StableKey, &Has> =
            self.receiver.has.values().map(|has| (has.key, has)).collect();
        assert_eq!(has.len(), self.receiver.has.len());
        let mut behind = 0;
        for (&key, live) in &self.live {
            if !interest.regions.is_open(live.region) {
                continue;
            }
            let has = has.remove(&key).unwrap_or_else(|| panic!("{key:?} is not there"));
            assert_eq!((has.region, has.claimed), (live.region, live.claimed), "{key:?}");
            assert!(has.rows.keys().eq(live.rows.keys()), "{key:?}: its components");
            for (&component, (tick, value)) in &has.rows {
                let region = (!live.claimed).then_some(live.region);
                let now = &live.rows[&component].bytes;
                let now = schema.component(component, now, region).value;
                if lags && !live.claimed && self.omits.contains(&component) {
                    let then = &self.past[*tick as usize][&(key, component)];
                    let then = schema.component(component, then, region).value;
                    assert_eq!(*value, then, "{key:?} {component:?} of {tick}");
                    behind += u32::from(*value != now);
                } else {
                    assert_eq!(*value, now, "{key:?} {component:?} of {tick}");
                }
            }
        }
        assert!(has.is_empty(), "{:?} are not in the world", has.keys());
        behind
    }
}

/// Every datagram of a random stream over a poor link holds what the rule says and no more
/// ([`Stream::check`]). Once the world stands, a client is behind it in the listed rows of
/// unclaimed entities alone, and there it holds what it was last told; a full frame ends that.
#[test]
fn an_unclaimed_entity_is_told_of_a_listed_component_when_it_gains_it_or_is_sent_whole() {
    let mut met = Met::default();
    let mut behind = 0;
    for seed in 1..=12 {
        let mut stream = Stream::new(seed, &LISTED, true);
        for _ in 0..600 {
            stream.tick(true, 100, 5);
        }
        // So many of them are claimed by now that one of a far region is passed over for long.
        for _ in 0..2000 {
            stream.tick(false, 0, 0);
        }
        behind += stream.compare(true);
        stream.hand.ask(stream.connection);
        for _ in 0..400 {
            stream.tick(false, 0, 0);
        }
        assert_eq!(stream.hand.peer(stream.connection).frames().len(), 4, "seed {seed}");
        assert_eq!(stream.compare(false), 0);
        met.add(&stream.met);
    }
    println!("{met:?}, {behind} rows behind");
    assert!(met.gains > 100 && met.removals > 100 && met.spawns > 100, "{met:?}");
    assert!(met.moved > 50 && met.reclaimed > 50 && met.claimed > 1000, "{met:?}");
    assert!(met.passed > 1000 && met.lost > 100 && met.late > 100, "{met:?}");
    assert!(behind > 100, "{behind}");
}

impl Met {
    fn add(&mut self, other: &Self) {
        self.gains += other.gains;
        self.removals += other.removals;
        self.spawns += other.spawns;
        self.moved += other.moved;
        self.reclaimed += other.reclaimed;
        self.claimed += other.claimed;
        self.passed += other.passed;
        self.lost += other.lost;
        self.late += other.late;
    }
}

/// The digest of the state datagrams of one stream.
fn streamed(seed: u64, omits: &[ComponentKey], stands: bool) -> u64 {
    let mut stream = Stream::new(seed, omits, stands);
    for _ in 0..600 {
        stream.tick(true, 100, 5);
    }
    digest(&stream.hand.sent)
}

/// With nothing left out and a player's entity that never had a transform, the packer sends
/// what it sent before either rule was made (D200): these digests are of that packer.
#[test]
fn with_nothing_left_out_and_no_transform_of_its_own_a_client_is_sent_what_it_always_was() {
    let digests = [1, 2, 3].map(|seed| streamed(seed, &[], false));
    let before = [0xFCC3_47C3_0C55_5974, 0x0ED3_C11F_7A78_B9E0, 0xF364_1DF7_ACCD_88F7];
    assert_eq!(digests, before, "{digests:#x?}");
}

/// The distances and what is left out go by the stream alone.
#[test]
fn two_runs_of_one_stream_send_the_same_bytes() {
    let digest = streamed(4, &LISTED, true);
    assert_eq!(digest, streamed(4, &LISTED, true));
    assert_ne!(digest, streamed(4, &[], true), "what is left out counts");
}
