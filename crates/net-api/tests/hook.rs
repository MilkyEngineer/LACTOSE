//! The rule for a step that pops several frames (README, "The staged frame"; D200) in the
//! replicated world's hook: the frames leave the same rows whether each is due in a step of
//! its own or all are due in one, and what the hook leaves out it reports with the region.

use std::collections::BTreeMap;
use std::sync::Arc;

use lactose_bundle::{Baseline, BaselineRow, ComponentData};
use lactose_core::{ComponentKey, NetId, PlayerId, PredictionKey, StableKey, Tick};
use lactose_ecs::{RegionId, RegionMode, World};
use lactose_net_api::{
    RegionChange, RemoteSlot, StagedFrame, StagedSpawn, StepChanges, Tombstone, TombstoneCause,
};
use lactose_reflect::Reflect;
use lactose_sim::Simulation;

use crate::common::*;

const START: u32 = 10;

fn cooked_id() -> NetId {
    NetId::cooked(1)
}

fn cooked() -> StableKey {
    StableKey::Net(cooked_id())
}

fn origin() -> PredictionKey {
    PredictionKey { player: PlayerId(3), input_tick: Tick(8), ordinal: 1 }
}

fn at(x: i32) -> ComponentData {
    data(Position { x, y: 0 })
}

fn spawn(region: RegionId, slot_index: u32, components: Vec<ComponentData>) -> StagedSpawn {
    StagedSpawn { origin: None, region, slot: Some(slot(slot_index)), components }
}

fn left(region: RegionId, tick: u32) -> Tombstone {
    Tombstone { region, tick: Tick(tick), cause: TombstoneCause::Left }
}

/// The documents a client's store holds: `REGION`'s before and after its leave, each the
/// cooked entity's own state then, and `OTHER_REGION`'s.
struct Documents {
    old: Arc<Baseline>,
    new: Arc<Baseline>,
    other: Arc<Baseline>,
    store: Store,
}

impl Documents {
    fn new() -> Self {
        let cooked = |value| {
            let components = vec![at(value), data(Health(value))];
            baseline(vec![BaselineRow { id: cooked_id(), components }])
        };
        let (old, new, other) = (cooked(1), cooked(2), baseline(vec![]));
        let mut store = Store::default();
        for base in [&old, &new, &other] {
            store.baselines.insert(base.content_hash(), Arc::clone(base));
        }
        Self { old, new, other, store }
    }

    /// The join: both regions, the cooked entity's proxy in the first, one more in each.
    fn join(&self) -> StagedFrame {
        let mut frame = StagedFrame::resync(Tick(START));
        frame.regions.insert(REGION, relevant(REGION, &self.old));
        frame.regions.insert(OTHER_REGION, relevant(OTHER_REGION, &self.other));
        frame.spawns.insert(cooked_id(), spawn(REGION, 1, vec![at(1), data(Health(1))]));
        frame.spawns.insert(net(7), spawn(REGION, 7, vec![at(7)]));
        frame.spawns.insert(net(8), spawn(OTHER_REGION, 8, vec![at(8)]));
        frame
    }
}

fn relevant(region: RegionId, base: &Baseline) -> RegionChange {
    RegionChange::Relevant(relevance(region, base))
}

/// What a client holds: every replicated row, every slot, and the regions.
#[derive(PartialEq, Debug)]
struct Held {
    rows: BTreeMap<(StableKey, ComponentKey), (RegionId, Vec<u8>)>,
    slots: BTreeMap<StableKey, u32>,
    regions: Vec<RegionId>,
}

fn held(world: &World) -> Held {
    let mut slots = BTreeMap::new();
    for column in world.columns_erased(RemoteSlot::KEY) {
        for &key in column.keys() {
            slots.insert(key, world.get::<RemoteSlot>(key).expect("in its column").slot.index);
        }
    }
    Held { rows: replicated_rows(world), slots, regions: world.regions().collect() }
}

type Reported = Vec<(&'static str, StableKey, RegionId)>;

/// A client given `before`, each frame in the step at its tick, then `frames`: each in the
/// step at its tick, or all in the step at the last one's, the steps before it having run
/// without them. Returns the client and what its hook left out.
fn client_given(
    documents: &Documents,
    before: &[StagedFrame],
    frames: &[StagedFrame],
    in_one_step: bool,
) -> (Simulation, Reported) {
    let hook = ClientHook::default();
    let (skipped, left_out) = (Arc::clone(&hook.skipped), Arc::clone(&hook.left_out));
    let first = before.first().or(frames.first()).expect("a frame").tick;
    let mut simulation = client_builder(Tick(first.0 - 1), hook).build().expect("builds");
    let executor = executor(2);
    let last = frames.last().map_or(first, |frame| frame.tick);
    while simulation.tick() < last {
        let next = simulation.tick().0 + 1;
        let arrives = |frame: &&StagedFrame| frame.tick.0 == next;
        let mut due: Vec<StagedFrame> = before.iter().filter(arrives).cloned().collect();
        if !in_one_step {
            due.extend(frames.iter().filter(arrives).cloned());
        } else if next == last.0 {
            due.extend(frames.iter().cloned());
        }
        let (input, accepted) = between_runs(&mut simulation, due, &documents.store);
        assert!(accepted.iter().all(|&accepted| accepted));
        simulation = step(&executor, simulation, input);
        assert!(simulation.lifecycle_mut().take_load_failures().is_empty(), "tick {next}");
    }
    assert_eq!(*skipped.lock().expect("never poisoned"), Vec::new());
    let left_out = left_out.lock().expect("never poisoned").clone();
    (simulation, left_out)
}

/// Asserts the frames leave the same rows and slots due in one step as in a step each;
/// returns what they left and what the one step left out.
fn assert_same(
    documents: &Documents,
    before: &[StagedFrame],
    frames: &[StagedFrame],
) -> (Held, Reported) {
    let (apart, none) = client_given(documents, before, frames, false);
    assert_eq!(none, Vec::new(), "a step of one frame leaves nothing out");
    let (together, left_out) = client_given(documents, before, frames, true);
    let together = held(together.world());
    assert_eq!(together, held(apart.world()));
    (together, left_out)
}

/// The review's case: a full frame with an entity that is gone by the region's newer
/// document. Applied as if alone, the full frame's spawn leaves it standing for good.
#[test]
fn a_full_frame_a_leave_and_a_return_leave_the_same_rows_in_one_step_as_in_three() {
    let documents = Documents::new();
    let mut leave = StagedFrame::new(Tick(START + 1));
    leave.regions.insert(REGION, RegionChange::Irrelevant);
    leave.despawns.insert(cooked(), left(REGION, START + 1));
    leave.despawns.insert(
        key(7),
        Tombstone { region: REGION, tick: Tick(START + 1), cause: TombstoneCause::Destroyed },
    );
    let mut back = StagedFrame::new(Tick(START + 2));
    back.regions.insert(REGION, relevant(REGION, &documents.new));
    back.spawns.insert(cooked_id(), spawn(REGION, 3, vec![at(2), data(Health(2))]));
    let (held, left_out) = assert_same(&documents, &[], &[documents.join(), leave, back]);
    assert_eq!(held.regions, vec![REGION, OTHER_REGION]);
    assert_eq!(held.slots, BTreeMap::from([(cooked(), 3), (key(8), 8)]));
    assert!(!held.rows.contains_key(&(key(7), Position::KEY)), "a ghost: {held:?}");
    // The full frame's two spawns into the region, and the leave's tombstone of the entity
    // the newer document placed there; its other one names an entity nothing spawned.
    assert_eq!(
        left_out,
        vec![
            ("spawn", key(7), REGION),
            ("spawn", cooked(), REGION),
            ("tombstone", cooked(), REGION),
        ]
    );
}

/// Every kind of entry, over a region that leaves for good and over one that returns.
#[test]
fn every_entry_a_later_frame_of_the_step_unmakes_is_left_out() {
    let documents = Documents::new();
    let join = documents.join();
    let predicted = StableKey::Predicted(origin());
    // Entity 8 crosses into the region, a predicted one is spawned there, the cooked one
    // changes.
    let mut change = StagedFrame::new(Tick(START + 1));
    let echoed = StagedSpawn { origin: Some(origin()), ..spawn(REGION, 9, vec![at(9)]) };
    change.spawns.insert(net(9), echoed);
    change.moves.insert(key(8), REGION);
    change.removed.insert((cooked(), Health::KEY));
    let mut push = |key, component, bytes: &ComponentData| {
        assert!(change.push_row(key, component, Tick(START + 1), false, &bytes.bytes));
    };
    push(cooked(), Position::KEY, &at(5));
    push(key(8), Health::KEY, &data(Health(80)));
    let mut leave = StagedFrame::new(Tick(START + 2));
    leave.regions.insert(REGION, RegionChange::Irrelevant);
    for gone in [cooked(), key(7), key(8), predicted] {
        leave.despawns.insert(gone, left(REGION, START + 2));
    }
    let gone = [change.clone(), leave.clone()];
    let (held, left_out) = assert_same(&documents, std::slice::from_ref(&join), &gone);
    assert_eq!(held.regions, vec![OTHER_REGION]);
    assert_eq!(held.rows, BTreeMap::new());
    // The cooked entity went with its region, so nothing of it is left to leave out; 8
    // stands in the other region, whose row it takes and whose tombstone it goes by.
    assert_eq!(left_out, vec![("spawn", predicted, REGION), ("move", key(8), REGION)]);

    let mut back = StagedFrame::new(Tick(START + 3));
    back.regions.insert(REGION, relevant(REGION, &documents.new));
    back.spawns.insert(cooked_id(), spawn(REGION, 21, vec![at(2), data(Health(2))]));
    back.spawns.insert(net(8), spawn(REGION, 22, vec![at(8), data(Health(80))]));
    let (held, left_out) = assert_same(&documents, &[join], &[change, leave, back]);
    assert_eq!(held.slots, BTreeMap::from([(cooked(), 21), (key(8), 22)]));
    assert_eq!(held.rows[&(cooked(), Position::KEY)], (REGION, at(2).bytes));
    assert_eq!(held.rows[&(cooked(), Health::KEY)], (REGION, data(Health(2)).bytes));
    assert_eq!(held.rows[&(key(8), Position::KEY)], (REGION, at(8).bytes));
    assert_eq!(
        left_out,
        vec![
            ("spawn", predicted, REGION),
            ("move", key(8), REGION),
            ("removal", cooked(), REGION),
            ("row", cooked(), REGION),
            ("tombstone", cooked(), REGION),
        ]
    );
}

/// A left-out spawn binds nothing: the server binds the pair again with the spawn it sends
/// when the region returns, and may have despawned the entity instead.
#[test]
fn a_left_out_spawn_binds_nothing() {
    let documents = Documents::new();
    let mut change = StagedFrame::new(Tick(START + 1));
    let echoed = StagedSpawn { origin: Some(origin()), ..spawn(REGION, 9, vec![at(9)]) };
    change.spawns.insert(net(9), echoed);
    let mut leave = StagedFrame::new(Tick(START + 2));
    leave.regions.insert(REGION, RegionChange::Irrelevant);
    let (simulation, left_out) =
        client_given(&documents, &[documents.join()], &[change, leave], true);
    assert_eq!(left_out, vec![("spawn", StableKey::Predicted(origin()), REGION)]);
    assert_eq!(simulation.world().alias(origin()), None);
}

/// A mode changes no relevance, nor does a frame unmake what comes after it: a step of such
/// frames applies every entry, in frame order.
#[test]
fn a_mode_or_an_earlier_change_leaves_nothing_out() {
    let documents = Documents::new();
    let mut born = StagedFrame::new(Tick(START + 1));
    born.spawns.insert(net(9), spawn(REGION, 9, vec![at(9)]));
    let mut mode = StagedFrame::new(Tick(START + 2));
    mode.regions.insert(REGION, RegionChange::Mode(RegionMode::Frozen));
    assert!(mode.push_row(key(9), Position::KEY, Tick(START + 2), false, &at(10).bytes));
    let (held, left_out) = assert_same(&documents, &[], &[documents.join(), born, mode]);
    assert_eq!(left_out, Vec::new());
    assert_eq!(held.rows[&(key(9), Position::KEY)], (REGION, at(10).bytes));
}

/// The rule by itself: the named region first, then where the entity resides; a full frame
/// for every region; and nothing for the frame that changes a region or one after it.
#[test]
fn the_rule_names_the_region_a_later_frame_changes() {
    let documents = Documents::new();
    let (simulation, _) = client_given(&documents, &[], &[documents.join()], true);
    let world = simulation.world();
    let mut leave = StagedFrame::new(Tick(21));
    leave.regions.insert(REGION, RegionChange::Irrelevant);
    let frames: Vec<Arc<StagedFrame>> = [
        StagedFrame::new(Tick(20)),
        leave,
        StagedFrame::new(Tick(22)),
        StagedFrame::resync(Tick(23)),
        StagedFrame::new(Tick(24)),
    ]
    .into_iter()
    .map(Arc::new)
    .collect();
    let changes = StepChanges::of(&frames[..3]);
    let rule = |at, key, into| changes.left_out(at, world, key, into);
    assert_eq!(rule(0, key(7), None), Some(REGION));
    assert_eq!(rule(0, key(8), None), None);
    assert_eq!(rule(0, key(8), Some(REGION)), Some(REGION));
    assert_eq!(rule(0, key(7), Some(OTHER_REGION)), Some(REGION), "where it resides");
    assert_eq!(rule(0, key(99), None), None, "not live, so in no region");
    assert_eq!(rule(1, key(7), None), None);
    assert_eq!(rule(2, key(7), None), None);
    let changes = StepChanges::of(&frames);
    let rule = |at, key, into| changes.left_out(at, world, key, into);
    assert_eq!(rule(2, key(8), None), Some(OTHER_REGION));
    assert_eq!(rule(2, key(99), Some(THIRD_REGION)), Some(THIRD_REGION));
    assert_eq!(rule(3, key(8), None), None);
    assert_eq!(rule(4, key(8), None), None);
    assert_eq!(StepChanges::of(&[]).left_out(0, world, key(7), None), None);
}
