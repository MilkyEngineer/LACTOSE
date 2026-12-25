//! A step that pops several frames (`lactose_net_api::StepChanges`; `crates/net-api/
//! README.md`, "The staged frame"): what one step leaves of them is what a step for each
//! leaves, for a proxy and for an entity the local player has claimed, and so does a
//! re-simulation of that one step.

#![forbid(unsafe_code)]

use crate::common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::*;
use lactose_asset_api::AssetSet;
use lactose_bundle::{Baseline, BaselineRow, ComponentData};
use lactose_core::{PlayerId, StableKey, Tick};
use lactose_ecs::{RegionId, RegionMode};
use lactose_input::{Action, PlayerInput};
use lactose_net_api::{
    OverlayPayload, RegionChange, RegionRelevance, StagedFrame, StagedInbox, Tombstone,
    TombstoneCause,
};
use lactose_predict::Reconciled;
use lactose_reflect::Reflect;
use lactose_sim::TickInput;

/// The region whose relevance the frames change.
const R: RegionId = TRAVEL_REGION;

/// A joined client and the baselines its store holds, folding the due frames' region
/// changes into each step as `app` does.
struct Client {
    rig: Rig,
    baselines: BTreeMap<u64, Arc<Baseline>>,
}

/// What a client holds: each entity with its region, its rows and who has claimed it.
type Held = BTreeMap<StableKey, (RegionId, Option<Position>, Option<Health>, Option<PlayerId>)>;

impl Client {
    /// Joined, with `R` loaded from an empty document, at tick 20; and holding [`it`] there if
    /// `held` says whose it is, claimed for the local player or a proxy.
    fn new(held: Option<bool>) -> Self {
        let mut client = Self { rig: Rig::joined(), baselines: BTreeMap::new() };
        let mut entry = StagedFrame::new(Tick(10));
        client.relevant(&mut entry, Vec::new());
        client.rig.push(entry);
        if let Some(mine) = held {
            let mut spawn = StagedFrame::new(Tick(12));
            spawn_it(&mut spawn, mine, 1);
            client.rig.push(spawn);
        }
        client.step_to(20);
        assert!(client.rig.world().region_mode(R).is_some());
        assert_eq!(client.rig.world().region_of(it()), held.map(|_| R));
        client
    }

    /// Makes `R` relevant in `frame`, from a document of `rows`.
    fn relevant(&mut self, frame: &mut StagedFrame, rows: Vec<BaselineRow>) {
        let schemas = schemas(self.rig.world());
        let baseline = Baseline::from_rows(AssetSet::new(), schemas, rows).expect("a baseline");
        let message = self.message(R, frame.tick, baseline);
        frame.regions.insert(R, message);
    }

    /// `region` made relevant from an empty document.
    fn empty(&mut self, region: RegionId, stamp: Tick) -> RegionChange {
        let empty = Baseline::from_rows(AssetSet::new(), [], []).expect("a baseline");
        self.message(region, stamp, empty)
    }

    fn message(&mut self, region: RegionId, stamp: Tick, baseline: Baseline) -> RegionChange {
        let baseline_hash = baseline.content_hash();
        self.baselines.insert(baseline_hash, Arc::new(baseline));
        RegionChange::Relevant(RegionRelevance {
            region,
            stamp,
            mode: RegionMode::Simulated,
            seed: region.0,
            baseline_hash,
            overlay: OverlayPayload::Cooked,
            resources: Vec::new(),
            transient_resources: Vec::new(),
            assets: None,
        })
    }

    /// One tick standing still, reconciled.
    fn step(&mut self) -> Reconciled {
        self.step_with(PlayerInput::IDLE)
    }

    /// One tick with `sample`, reconciled.
    fn step_with(&mut self, sample: PlayerInput) -> Reconciled {
        let next = Tick(self.rig.tick().0 + 1);
        let mut input = TickInput::default();
        input.inputs.insert(PLAYER, sample.to_player_sample(next));
        let world = self.rig.world();
        for frame in world.service::<StagedInbox>().expect("the setup").due(next) {
            if frame.full {
                input.loaded.clear();
                input.unloaded.extend(world.regions());
            }
            for (&region, change) in &frame.regions {
                match change {
                    RegionChange::Relevant(message) => {
                        let baseline = Arc::clone(&self.baselines[&message.baseline_hash]);
                        let mut bundle = message.to_bundle(baseline, None, None).expect("a bundle");
                        bundle.mode = message.mode;
                        input.loaded.insert(region, bundle);
                    }
                    RegionChange::Irrelevant => {
                        input.loaded.remove(&region);
                        input.unloaded.insert(region);
                    }
                    RegionChange::Assets(_) | RegionChange::Mode(_) => {}
                }
            }
        }
        self.rig.try_step_with(input).expect("the step");
        let reconciled = self.rig.reconcile();
        assert_eq!(reconciled.resync, None);
        reconciled
    }

    fn step_to(&mut self, tick: u32) {
        while self.rig.tick().0 < tick {
            self.step();
        }
    }

    fn held(&self) -> Held {
        let world = self.rig.world();
        let mut held = Held::new();
        for column in world.columns_erased(Position::KEY) {
            for (&key, &region) in column.keys().iter().zip(column.regions()) {
                let health = world.get::<Health>(key).copied();
                held.insert(key, (region, self.rig.position(key), health, claim(world, key)));
            }
        }
        held
    }
}

/// The entity the frames name: cooked, so that a document can place it.
fn it() -> StableKey {
    cooked_key()
}

fn left(tick: u32) -> Tombstone {
    Tombstone { region: R, tick: Tick(tick), cause: TombstoneCause::Left }
}

fn components(x: i32) -> Vec<ComponentData> {
    vec![data(at(x, 0)), data(Health(x))]
}

/// Stages the spawn of [`it`] into `R`, claimed for the local player if `mine`.
fn spawn_it(frame: &mut StagedFrame, mine: bool, x: i32) {
    let spawn = if mine { claimed(R, components(x)) } else { remote(R, 9, components(x)) };
    let StableKey::Net(net) = it() else { panic!("a NetId") };
    frame.spawns.insert(net, spawn);
}

/// `R` leaves at 16 with the entity in it, and returns at 17 from a document of `rows`.
fn leave_and_return(client: &mut Client, rows: Vec<BaselineRow>) -> [StagedFrame; 2] {
    let mut leave = StagedFrame::new(Tick(16));
    leave.regions.insert(R, RegionChange::Irrelevant);
    leave.despawns.insert(it(), left(16));
    let mut back = StagedFrame::new(Tick(17));
    client.relevant(&mut back, rows);
    [leave, back]
}

/// The document's own entity, which no frame's value equals.
fn cooked_row() -> BaselineRow {
    let StableKey::Net(id) = it() else { panic!("a NetId") };
    BaselineRow { id, components: vec![data(at(7, 7)), data(Health(7)), data(Diary(42))] }
}

/// The frames for 15, 16 and 17 as `build` makes them (and any after), and `later`, one for
/// 18, through two clients `Client::new(held)` makes: one that pops a frame a step at 21, 22
/// and 23, and one that pops the three at 23. Both then run on to 60. Returns the second and
/// what its step at 24, which pops `later`, reconciled, having checked that the two hold the
/// same after 23, after 24 and at the end.
fn one_step_leaves_what_three_do(
    held: Option<bool>,
    build: &dyn Fn(&mut Client) -> Vec<StagedFrame>,
    later: &dyn Fn() -> StagedFrame,
) -> (Client, Reconciled) {
    let mut apart = Client::new(held);
    for frame in build(&mut apart) {
        apart.rig.push(frame);
        apart.step();
    }
    let mut together = Client::new(held);
    let frames = build(&mut together);
    together.step_to(apart.rig.tick().0 - 1);
    for frame in frames {
        together.rig.push(frame);
    }
    together.step();
    assert_eq!(together.rig.tick(), apart.rig.tick());
    assert_eq!(together.held(), apart.held(), "after the step that popped them");
    let mut reconciled = None;
    for client in [&mut apart, &mut together] {
        client.rig.push(later());
        reconciled = Some(client.step());
    }
    assert_eq!(together.held(), apart.held(), "after a later frame");
    apart.step_to(60);
    together.step_to(60);
    assert_eq!(together.held(), apart.held(), "36 ticks on");
    (together, reconciled.expect("two clients"))
}

fn nothing() -> StagedFrame {
    StagedFrame::new(Tick(18))
}

/// The cart one unit off the prediction at 18: a rollback through every tick after it.
fn cart_off() -> StagedFrame {
    let mut frame = StagedFrame::new(Tick(18));
    exact(&mut frame, cart(), &at(51, 0));
    exact(&mut frame, cart(), &Health(10));
    frame
}

/// The review's case. A full frame places the entity in `R`; `R` leaves with it and returns
/// from a newer document that lacks it. One step pops all three: it loads `R` from the newer
/// document before the full frame's spawn, which then must not enter it.
#[test]
fn a_full_frames_spawn_into_a_region_that_left_and_returned_behind_it_leaves_no_ghost() {
    for mine in [false, true] {
        let build = |client: &mut Client| {
            let mut full = join_frame(Tick(15));
            let empty = || Baseline::from_rows(AssetSet::new(), [], []).expect("a baseline");
            for region in [REGION, R] {
                let message = client.message(region, Tick(15), empty());
                full.regions.insert(region, message);
            }
            spawn_it(&mut full, mine, 1);
            let mut frames = vec![full];
            frames.extend(leave_and_return(client, Vec::new()));
            frames
        };
        let (client, _) = one_step_leaves_what_three_do(None, &build, &nothing);
        assert!(!client.rig.world().contains(it()), "a ghost, claimed: {mine}");
        assert!(client.rig.world().contains(cart()), "in a region nothing changed");
    }
}

/// The same behind a frame's spawn, and through a rollback: the re-simulated tick replays
/// the three frames over the step's own loads, and leaves the spawn out as its first run
/// did.
#[test]
fn a_re_simulated_step_leaves_out_the_spawn_its_first_run_left_out() {
    for mine in [false, true] {
        let build = |client: &mut Client| {
            let mut first = StagedFrame::new(Tick(15));
            spawn_it(&mut first, mine, 1);
            let mut frames = vec![first];
            frames.extend(leave_and_return(client, Vec::new()));
            frames
        };
        let (client, reconciled) = one_step_leaves_what_three_do(None, &build, &cart_off);
        assert_eq!(reconciled.resimulated, 6, "19 to 24, the step at 23 among them");
        assert!(!client.rig.world().contains(it()), "a ghost, claimed: {mine}");
        assert_eq!(client.rig.position(cart()), Some(at(51, 0)));
    }
}

/// The rows, the removal and the tombstone an older frame holds of an entity in `R` do not
/// reach the entity the newer document places there, at the first run or at a
/// re-simulation.
#[test]
fn what_a_frame_states_of_an_entity_does_not_reach_the_one_a_later_document_placed() {
    for mine in [false, true] {
        for gone in [false, true] {
            let build = |client: &mut Client| {
                let mut first = StagedFrame::new(Tick(15));
                if gone {
                    let cause = TombstoneCause::Destroyed;
                    let destroyed = Tombstone { region: R, tick: Tick(15), cause };
                    first.despawns.insert(it(), destroyed);
                } else if mine {
                    exact(&mut first, it(), &at(5, 0));
                    first.removed.insert((it(), Health::KEY));
                } else {
                    dequantised(&mut first, it(), &at(5, 0));
                    first.removed.insert((it(), Health::KEY));
                }
                let mut frames = vec![first];
                frames.extend(leave_and_return(client, vec![cooked_row()]));
                frames
            };
            let (client, reconciled) = one_step_leaves_what_three_do(Some(mine), &build, &cart_off);
            assert!(reconciled.resimulated >= 6, "through the step that popped them");
            let placed = (R, Some(at(7, 7)), Some(Health(7)), None);
            assert_eq!(client.held().get(&it()), Some(&placed), "claimed: {mine}, gone: {gone}");
            assert!(client.rig.world().get::<Diary>(it()).is_some(), "as the document has it");
        }
    }
}

/// A full frame places the entity in `R`; `R` leaves with it, or, where the entity is the
/// player's, a tombstone destroys it; and it enters again elsewhere, a proxy, with other
/// components. One step pops all three, so the full frame restarts the ring at the step's
/// own slot, and what the frames behind it state is compared with that slot, which holds the
/// proxy: the tombstone must not take it, whatever else a correction there is for, since no
/// replay spawns it again. Nor does the proxy keep a row of the entity destroyed.
#[test]
fn a_correction_where_a_full_frame_restarted_the_ring_keeps_what_the_step_raised_again() {
    for mine in [false, true] {
        for corrected in [false, true] {
            let build = |client: &mut Client| {
                let mut full = join_frame(Tick(15));
                for region in [REGION, R] {
                    full.regions.insert(region, client.empty(region, Tick(15)));
                }
                spawn_it(&mut full, mine, 1);
                let mut gone = StagedFrame::new(Tick(16));
                if mine {
                    let cause = TombstoneCause::Destroyed;
                    let destroyed = Tombstone { region: R, tick: Tick(16), cause };
                    gone.despawns.insert(it(), destroyed);
                } else {
                    gone.regions.insert(R, RegionChange::Irrelevant);
                    gone.despawns.insert(it(), left(16));
                }
                if corrected {
                    let cart = claimed(REGION, vec![data(at(60, 0)), data(Health(10))]);
                    gone.spawns.insert(net(2), cart);
                }
                let mut raised = StagedFrame::new(Tick(17));
                let StableKey::Net(id) = it() else { panic!("a NetId") };
                raised.spawns.insert(id, remote(REGION, 9, vec![data(at(4, 0))]));
                vec![full, gone, raised]
            };
            let (client, _) = one_step_leaves_what_three_do(None, &build, &nothing);
            let raised = (REGION, Some(at(4, 0)), None, None);
            let what = format!("claimed: {mine}, corrected: {corrected}");
            assert_eq!(client.held().get(&it()), Some(&raised), "{what}");
            let cart_at = if corrected { at(60, 0) } else { at(50, 0) };
            assert_eq!(client.rig.position(cart()), Some(cart_at), "{what}");
        }
    }
}

/// The same with the entity's return in the document `R` comes back from: the step leaves the
/// tombstone out for it, and the slot holds the document's entity, which a correction there
/// must not take.
#[test]
fn a_correction_where_a_full_frame_restarted_the_ring_keeps_what_a_document_placed() {
    for corrected in [false, true] {
        let build = |client: &mut Client| {
            let mut full = join_frame(Tick(15));
            for region in [REGION, R] {
                full.regions.insert(region, client.empty(region, Tick(15)));
            }
            spawn_it(&mut full, true, 1);
            let [mut leave, back] = leave_and_return(client, vec![cooked_row()]);
            if corrected {
                let cart = claimed(REGION, vec![data(at(60, 0)), data(Health(10))]);
                leave.spawns.insert(net(2), cart);
            }
            vec![full, leave, back]
        };
        let (client, _) = one_step_leaves_what_three_do(None, &build, &nothing);
        let placed = (R, Some(at(7, 7)), Some(Health(7)), None);
        assert_eq!(client.held().get(&it()), Some(&placed), "corrected: {corrected}");
        let cart_at = if corrected { at(60, 0) } else { at(50, 0) };
        assert_eq!(client.rig.position(cart()), Some(cart_at), "corrected: {corrected}");
    }
}

/// One thing a frame states of an entity the server has claimed for the player.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stated {
    Claim,
    Move,
    Rows,
    /// The entity's rows with one component fewer, and the removal of that one.
    Removal,
    Release,
}

const STATED: [Stated; 5] =
    [Stated::Claim, Stated::Move, Stated::Rows, Stated::Removal, Stated::Release];

/// What a client holds of one entity.
type One = (RegionId, Option<Position>, Option<Health>, Option<PlayerId>);

impl Stated {
    /// States of `key`, in `region`, that it is at `x`, with health 9 unless it is the
    /// player's own entity, which has none.
    fn of(self, frame: &mut StagedFrame, key: StableKey, region: RegionId, x: i32) {
        let StableKey::Net(net) = key else { panic!("a NetId") };
        let mut components = vec![data(at(x, 0))];
        if key != me() {
            components.push(data(Health(9)));
        }
        match self {
            Self::Claim => drop(frame.spawns.insert(net, claimed(region, components))),
            Self::Release => drop(frame.spawns.insert(net, remote(region, 7, components))),
            Self::Move => drop(frame.moves.insert(key, region)),
            Self::Rows => {
                exact(frame, key, &at(x, 0));
                if key != me() {
                    exact(frame, key, &Health(9));
                }
            }
            Self::Removal => {
                exact(frame, key, &at(x, 0));
                frame.removed.insert((key, Health::KEY));
            }
        }
    }

    /// The cart as [`of`](Self::of) states it, a move alone leaving its rows as they were.
    fn cart(self, region: RegionId, x: i32) -> One {
        let (x, health) = match self {
            Self::Claim | Self::Rows | Self::Release => (x, Some(Health(9))),
            Self::Removal => (x, None),
            Self::Move => (50, Some(Health(10))),
        };
        (region, Some(at(x, 0)), health, (self != Self::Release).then_some(PLAYER))
    }
}

/// A change of `R`'s relevance: the frame's tick, the step that pops it, and whether `R` is
/// relevant from it on, with a document that places [`it`].
type Change = (u32, u32, bool);

/// Stages the frames of `changes` that the step at `step` pops, a leave with the tombstones
/// of `taken`.
fn stage(client: &mut Client, changes: &[Change], step: u32, taken: &[StableKey]) {
    for &(tick, _, relevant) in changes.iter().filter(|&&(_, popped, _)| popped == step) {
        let mut frame = StagedFrame::new(Tick(tick));
        if relevant {
            client.relevant(&mut frame, vec![cooked_row()]);
        } else {
            frame.regions.insert(R, RegionChange::Irrelevant);
            frame.despawns.extend(taken.iter().map(|&key| (key, left(tick))));
        }
        client.rig.push(frame);
    }
}

/// `R` leaves and returns, and the server, a lead behind, states something of a tick after
/// its own reload and before the client's: the slot of that tick holds `R` as it was before
/// it left. The statement is of the region the later step loaded, and holds in it: a claim
/// of an entity its document placed or of one the reload took, a move into it, the rows of
/// one the reload took, a removal beside them, and a release. Written at its own slot each
/// would end with the old region, and the server, whose packet arrived, does not say it
/// again.
#[test]
fn a_statement_of_a_tick_before_the_client_reloaded_its_region_holds_in_the_new_one() {
    let reloads: [(&str, &[Change], u32); 7] = [
        ("in one step", &[(16, 23, false), (17, 23, true)], 18),
        ("in two steps", &[(16, 22, false), (17, 23, true)], 18),
        ("twice", &[(14, 22, false), (15, 22, true), (16, 23, false), (17, 23, true)], 18),
        ("in the step that pops the statement", &[(16, 24, false), (17, 24, true)], 18),
        (
            "twice, the second time there",
            &[(14, 22, false), (15, 23, true), (16, 24, false), (17, 24, true)],
            18,
        ),
        ("at the slot after the statement's", &[(16, 22, false), (17, 23, true)], 22),
        ("at the statement's own slot", &[(16, 22, false), (17, 23, true)], 23),
    ];
    for (reloaded, changes, tick) in reloads {
        for stated in STATED {
            for key in [it(), cart()] {
                // Only a claim is of the entity the document placed, which is a proxy.
                if key == it() && stated != Stated::Claim {
                    continue;
                }
                let what = format!("{key:?}, {stated:?}, reloaded {reloaded}");
                let mut client = Client::new((key == it()).then_some(true));
                if !matches!(stated, Stated::Move) {
                    let mut moved = StagedFrame::new(Tick(13));
                    moved.moves.insert(cart(), R);
                    client.rig.push(moved);
                }
                for step in 21..=24 {
                    stage(&mut client, changes, step, &[it()]);
                    if step == 24 {
                        let mut late = StagedFrame::new(Tick(tick));
                        stated.of(&mut late, key, R, 60);
                        client.rig.push(late);
                    }
                    client.step();
                }
                let held = stated.cart(R, 60);
                assert_eq!(client.held().get(&key), Some(&held), "{what}");
                client.step_to(30);
                assert_eq!(client.held().get(&key), Some(&held), "{what}: 6 ticks on");

                // A rollback through the step that popped it, and what the server says next,
                // of a tick the region is the same at, which is compared there.
                let mut next = StagedFrame::new(Tick(tick + 1));
                exact(&mut next, me(), &at(3, 0));
                client.rig.push(next);
                assert_eq!(client.step().resimulated, 30 - tick, "{what}");
                assert_eq!(client.held().get(&key), Some(&held), "{what}: after a rollback");
                if stated == Stated::Release {
                    continue;
                }
                let mut next = StagedFrame::new(Tick(26));
                Stated::Rows.of(&mut next, key, R, 11);
                client.rig.push(next);
                client.step();
                let held = Stated::Rows.cart(R, 11);
                assert_eq!(client.held().get(&key), Some(&held), "{what}: its next rows");
            }
        }
    }
}

/// `R` returns and is gone again before the statement of a tick in between is popped:
/// nothing the statement is of is held, whatever it is, and nothing comes back.
#[test]
fn a_statement_of_a_region_loaded_again_and_gone_again_raises_nothing() {
    for stated in STATED {
        for clumped in [false, true] {
            let mut client = Client::new(None);
            let mut moved = StagedFrame::new(Tick(13));
            moved.moves.insert(cart(), R);
            client.rig.push(moved);
            let gone = if clumped { 24 } else { 23 };
            let changes =
                [(15, 21, false), (16, 22, true), (if clumped { 19 } else { 17 }, gone, false)];
            for step in 21..=24 {
                let late = |client: &mut Client| {
                    let mut late = StagedFrame::new(Tick(18));
                    stated.of(&mut late, cart(), R, 60);
                    client.rig.push(late);
                };
                // The frames of one step are staged in the order of their ticks.
                if step == 24 && clumped {
                    late(&mut client);
                }
                stage(&mut client, &changes, step, &[it(), cart()]);
                if step == 24 && !clumped {
                    late(&mut client);
                }
                client.step();
            }
            let what = format!("{stated:?}, gone in the same step: {clumped}");
            assert!(!client.rig.world().contains(cart()), "{what}");
            client.step_to(40);
            assert!(!client.rig.world().contains(cart()), "{what}: 16 ticks on");
        }
    }
}

/// What a client that walks, takes its entities out of `R` or into it by its input at
/// `travels`, and pops at 25 what the server states of one of them at 20 beside whatever
/// `changes` hold, has and corrects at each step to 35.
fn travelled(
    travels: u32,
    into: bool,
    changes: &[Change],
    state: &dyn Fn(&mut StagedFrame),
) -> Vec<(Held, Vec<Summary>)> {
    let mut client = Client::new(None);
    if !into {
        let mut moved = StagedFrame::new(Tick(13));
        moved.moves.extend([(me(), R), (cart(), R)]);
        client.rig.push(moved);
    }
    let mut seen = Vec::new();
    for step in 21..=35 {
        let mut stated = StagedFrame::new(Tick(20));
        state(&mut stated);
        // The frames of one step are staged in the order of their ticks.
        let after = changes.iter().any(|&(tick, ..)| tick > 20);
        if step == 25 && after {
            client.rig.push(stated.clone());
        }
        stage(&mut client, changes, step, &[it()]);
        if step == 25 && !after {
            client.rig.push(stated);
        }
        let mut sample = moving(1);
        if step == travels {
            let action = if into { Action::Crouch } else { Action::Sprint };
            sample = PlayerInput { movement: sample.movement, ..press(action) };
        }
        let reconciled = client.step_with(sample);
        if step == 24 {
            let region = if into { R } else { REGION };
            for key in [me(), cart()] {
                assert_eq!(client.rig.world().region_of(key), Some(region), "it travelled");
            }
        }
        let mut held = client.held();
        // The document's own, which the run without a reload has not.
        held.remove(&it());
        seen.push((held, summaries(&reconciled)));
    }
    seen
}

/// A reload of a region takes who is in it. An entity that had left the region before, or
/// that entered it after, lived through it, and what the server states of a tick before the
/// reload is compared at that tick: whatever is stated and whether or not it agrees, the
/// client corrects and holds what it does where the region was never reloaded. Written at the
/// step that popped it, a tick's rows set a walking player back to where it was then, and a
/// claim or a move took it back into the region.
#[test]
fn a_reload_of_a_region_an_entity_was_not_in_changes_nothing_for_it() {
    // Travels at, into `R`, the entity's region at 20, and the changes.
    let orders: [(&str, u32, bool, &[Change]); 6] = [
        ("left, all in one step", 22, false, &[(21, 25, false), (22, 25, true)]),
        ("left, the reload stated before", 22, false, &[(18, 24, false), (19, 24, true)]),
        ("left, in two steps", 22, false, &[(18, 23, false), (19, 24, true)]),
        (
            "left, reloaded twice",
            21,
            false,
            &[(16, 22, false), (17, 23, true), (18, 24, false), (19, 24, true)],
        ),
        ("entered after", 23, true, &[(18, 22, false), (19, 22, true)]),
        ("entered after, in two steps", 23, true, &[(18, 21, false), (19, 22, true)]),
    ];
    for (order, travels, into, changes) in orders {
        for stated in STATED {
            for key in [me(), cart()] {
                // The player's own entity has no health to remove, and is never released.
                if key == me() && matches!(stated, Stated::Removal | Stated::Release) {
                    continue;
                }
                // A claim, a move or a release into `R` behind which the same step takes `R`
                // out is left out of the step, and corrects nothing.
                let left_out = changes.iter().any(|&(tick, ..)| tick > 20);
                if left_out && !matches!(stated, Stated::Rows | Stated::Removal) {
                    continue;
                }
                for off in [0, 10] {
                    let region = if into { REGION } else { R };
                    let x = if key == me() { 0 } else { 50 };
                    let state = |frame: &mut StagedFrame| stated.of(frame, key, region, x + off);
                    let reloaded = travelled(travels, into, changes, &state);
                    let never = travelled(travels, into, &[], &state);
                    let what = format!("{order}: {key:?}, {stated:?}, off by {off}");
                    for (step, (reloaded, never)) in (21..).zip(reloaded.iter().zip(&never)) {
                        assert_eq!(reloaded, never, "{what}, the step at {step}");
                    }
                }
            }
        }
    }
}

/// The client's entity enters `R` after the reload and the server's was in it before: what
/// the server states of it there, of a tick the client had it elsewhere at, holds in `R`.
#[test]
fn a_statement_of_an_entity_that_entered_a_region_after_its_reload_holds_there() {
    for stated in STATED {
        let changes = [(18, 22, false), (19, 22, true)];
        let state = |frame: &mut StagedFrame| stated.of(frame, cart(), R, 60);
        let seen = travelled(23, true, &changes, &state);
        for (step, (held, _)) in (21..).zip(&seen).skip(4) {
            let want = stated.cart(R, 60);
            assert_eq!(held.get(&cart()), Some(&want), "{stated:?}, the step at {step}");
        }
    }
}

/// A document for a region the client has loaded is refused, and the region stays as it was:
/// a statement of a tick before it is compared at its own tick, whose slot holds the region.
#[test]
fn a_statement_of_a_tick_before_a_refused_load_is_compared_at_its_tick() {
    let mut client = Client::new(Some(true));
    let mut again = StagedFrame::new(Tick(19));
    client.relevant(&mut again, Vec::new());
    client.rig.push(again);
    client.step_to(23);
    let mut late = StagedFrame::new(Tick(20));
    exact(&mut late, it(), &at(7, 0));
    exact(&mut late, it(), &Health(7));
    client.rig.push(late);
    let reconciled = client.step();
    assert_eq!(reconciled.resimulated, 4, "from its tick on, the refused load among them");
    let held = (R, Some(at(7, 0)), Some(Health(7)), Some(PLAYER));
    assert_eq!(client.held().get(&it()), Some(&held));
}

/// A region a document placed the entity in loads at 21. One step or three pop its claim,
/// of tick 19, whose slot lacks the region; a change of the cart, at 20; and its tombstone,
/// at 24. The claim and the tombstone are compared where the claim was popped, and a replay
/// from the cart's correction reaches that slot with the entity unclaimed, as the document
/// left it: a `Left` tombstone naming the region a proxy is in does not take the proxy. The
/// entity must go there, and stay gone when a later call replays the slot again, the
/// tombstone told twice.
#[test]
fn a_replay_ends_an_entity_claimed_and_destroyed_that_a_document_placed() {
    const NEW: RegionId = RegionId(4);
    for clumped in [false, true] {
        for vanished in [false, true] {
            let what = format!("one step: {clumped}, despawned by the client first: {vanished}");
            let mut client = Client::new(None);
            let mut loads = StagedFrame::new(Tick(17));
            let baseline =
                Baseline::from_rows(AssetSet::new(), schemas(client.rig.world()), [cooked_row()]);
            let message = client.message(NEW, Tick(17), baseline.expect("a baseline"));
            loads.regions.insert(NEW, message);
            client.rig.push(loads);
            client.step();
            assert_eq!(client.rig.world().region_of(it()), Some(NEW));

            let StableKey::Net(id) = it() else { panic!("a NetId") };
            let mut claims = StagedFrame::new(Tick(19));
            claims.spawns.insert(id, claimed(NEW, components(6)));
            let mut changes = StagedFrame::new(Tick(20));
            let cart_at = |x| claimed(REGION, vec![data(at(x, 0)), data(Health(10))]);
            changes.spawns.insert(net(2), cart_at(60));
            let gone = |tick| {
                let mut gone = StagedFrame::new(Tick(tick));
                let cause = TombstoneCause::Left;
                gone.despawns.insert(it(), Tombstone { region: NEW, tick: Tick(24), cause });
                gone
            };
            client.step_to(30);
            client.rig.push(claims);
            if !clumped || vanished {
                client.step();
            }
            if vanished {
                client.rig.world_mut().despawn(it()).expect("live");
            }
            client.rig.push(changes);
            if !clumped {
                client.step();
            }
            client.rig.push(gone(24));
            client.step();
            assert!(!client.rig.world().contains(it()), "{what}");

            client.rig.push(gone(25));
            client.step();
            let mut again = StagedFrame::new(Tick(26));
            again.spawns.insert(net(2), cart_at(70));
            client.rig.push(again);
            let reconciled = client.step();
            let through = client.rig.tick().0 - 26;
            assert_eq!(reconciled.resimulated, through, "{what}: the slot of 31 among them");
            assert!(!client.rig.world().contains(it()), "{what}: after a later rollback");
        }
    }
}

/// A claim kept at the step that loaded its region, which a later step takes away and loads
/// again from a document that places the entity as a proxy. The step leaves the claimed one's
/// tombstone out; the replay of the step ends the region the claim is kept in, and the entity
/// with it.
#[test]
fn a_kept_claim_ends_with_its_region_where_the_step_left_its_tombstone_out() {
    for clumped in [false, true] {
        let mut client = Client { rig: Rig::joined(), baselines: BTreeMap::new() };
        client.step_to(20);
        let mut entry = StagedFrame::new(Tick(14));
        client.relevant(&mut entry, Vec::new());
        client.rig.push(entry);
        client.step();
        let mut claim = StagedFrame::new(Tick(15));
        spawn_it(&mut claim, true, 1);
        client.rig.push(claim);
        client.step();
        for frame in leave_and_return(&mut client, vec![cooked_row()]) {
            client.rig.push(frame);
            if !clumped {
                client.step();
            }
        }
        client.step_to(24);
        let placed = (R, Some(at(7, 7)), Some(Health(7)), None);
        assert_eq!(client.held().get(&it()), Some(&placed), "clumped: {clumped}");
        // Through the slot the claim is kept at.
        let mut own = StagedFrame::new(Tick(18));
        exact(&mut own, me(), &at(5, 0));
        client.rig.push(own);
        assert_eq!(client.step().resimulated, 25 - 18);
        assert_eq!(client.held().get(&it()), Some(&placed), "clumped: {clumped}");
    }
}

/// A client whose player has [`it`] claimed in `region`, which its step 21 loaded; the claim,
/// of 18, is kept at step 22, which popped it.
fn kept_in(region: RegionId) -> Client {
    let mut client = Client { rig: Rig::joined(), baselines: BTreeMap::new() };
    client.step_to(20);
    let mut entry = StagedFrame::new(Tick(17));
    entry.regions.insert(region, client.empty(region, Tick(17)));
    client.rig.push(entry);
    client.step();
    let mut claim = StagedFrame::new(Tick(18));
    let StableKey::Net(net) = it() else { panic!("a NetId") };
    claim.spawns.insert(net, claimed(region, components(1)));
    client.rig.push(claim);
    client.step();
    assert_eq!(client.held()[&it()], (region, Some(at(1, 0)), Some(Health(1)), Some(PLAYER)));
    client
}

/// The player's entity crosses into `R` by the client's input a tick before the server's
/// does, while `R` leaves the client's relevance: its tombstone names `R`, which returns from
/// a document that has the entity, the player's no longer. One step pops the three frames,
/// finds the entity where the document placed it, and leaves the tombstone out. The claim is
/// kept at an earlier step, of a region that never left, and ends with the tombstone.
#[test]
fn a_tombstone_the_step_left_out_ends_what_is_kept_of_the_entity_in_another_region() {
    const FIRST: RegionId = RegionId(4);
    for undone in [false, true] {
        for clumped in [false, true] {
            let what = format!("the crossing undone: {undone}, clumped: {clumped}");
            let mut client = kept_in(FIRST);
            let mut other = StagedFrame::new(Tick(19));
            other.regions.insert(R, client.empty(R, Tick(19)));
            client.rig.push(other);
            client.step();
            client.step_with(carrying(R));
            assert_eq!(client.rig.world().region_of(it()), Some(R), "{what}: crossed");
            let mut leave = StagedFrame::new(Tick(20));
            leave.regions.insert(R, RegionChange::Irrelevant);
            let mut gone = StagedFrame::new(Tick(21));
            gone.despawns.insert(it(), left(21));
            let mut back = StagedFrame::new(Tick(22));
            client.relevant(&mut back, vec![cooked_row()]);
            for frame in [leave, gone, back] {
                client.rig.push(frame);
                if !clumped {
                    client.step();
                }
            }
            client.step_to(27);
            let placed = (R, Some(at(7, 7)), Some(Health(7)), None);
            assert_eq!(client.held().get(&it()), Some(&placed), "{what}");
            // The server ran 24, the crossing's tick, with another sample, or states a row
            // there: a correction the entity's replay to the reload starts from.
            let mut told = StagedFrame::new(Tick(24));
            if undone {
                told.substituted.insert(Tick(24));
            }
            exact(&mut told, me(), &at(5, 0));
            client.rig.push(told);
            assert!(client.step().resimulated > 0, "{what}");
            client.step_to(60);
            assert_eq!(client.held().get(&it()), Some(&placed), "{what}");
        }
    }
}

/// A document for a region the client holds, which no server sends: the step refuses it, and
/// so finds the entity its other frame destroyed in the region that document would replace.
/// The entity ends all the same.
#[test]
fn a_tombstone_left_out_for_a_document_the_step_refused_ends_its_entity() {
    const FIRST: RegionId = RegionId(4);
    for clumped in [false, true] {
        let mut client = kept_in(FIRST);
        let mut dead = StagedFrame::new(Tick(19));
        let cause = TombstoneCause::Destroyed;
        dead.despawns.insert(it(), Tombstone { region: FIRST, tick: Tick(19), cause });
        let mut again = StagedFrame::new(Tick(20));
        again.regions.insert(FIRST, client.empty(FIRST, Tick(20)));
        for frame in [dead, again] {
            client.rig.push(frame);
            if !clumped {
                client.step();
            }
        }
        client.step_to(24);
        assert_eq!(client.held().get(&it()), None, "clumped: {clumped}");
        client.step_to(60);
        assert_eq!(client.held().get(&it()), None, "clumped: {clumped}");
    }
}

/// The region a claim is kept in leaves and returns in one step, whose document has the
/// entity, so the tombstone is left out. The client had taken the entity out of the region
/// and back; the server ran the way back with another sample, so the corrected entity is
/// elsewhere when the region ends, and does not end with it. It ends with its tombstone, or
/// the replayed step refuses the document for an entity that still lives.
#[test]
fn a_kept_claim_ends_though_a_correction_takes_the_entity_out_of_its_region_first() {
    for clumped in [false, true] {
        let mut client = kept_in(R);
        client.step_with(carrying(REGION));
        client.step_with(carrying(R));
        assert_eq!(client.rig.world().region_of(it()), Some(R));
        let mut leave = StagedFrame::new(Tick(19));
        leave.regions.insert(R, RegionChange::Irrelevant);
        leave.despawns.insert(it(), left(19));
        let mut back = StagedFrame::new(Tick(20));
        client.relevant(&mut back, vec![cooked_row()]);
        for frame in [leave, back] {
            client.rig.push(frame);
            if !clumped {
                client.step();
            }
        }
        client.step_to(27);
        let placed = (R, Some(at(7, 7)), Some(Health(7)), None);
        assert_eq!(client.held().get(&it()), Some(&placed), "clumped: {clumped}");
        // The sample of 24 is that of 23 again: the entity stays where 23 took it.
        let mut told = StagedFrame::new(Tick(24));
        told.substituted.insert(Tick(24));
        client.rig.push(told);
        assert_eq!(client.step().resimulated, 28 - 23, "clumped: {clumped}");
        assert_eq!(client.held().get(&it()), Some(&placed), "clumped: {clumped}");
        assert!(client.rig.world().region(R).is_some(), "clumped: {clumped}");
        client.step_to(60);
        assert_eq!(client.held().get(&it()), Some(&placed), "clumped: {clumped}");
    }
}

/// How the server's frames go on about an entity it has released.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Then {
    Destroyed,
    /// It left for a region the client does not hold, or from the one it was released in.
    Left(RegionId),
    Moved(RegionId),
    Row,
    Removal,
    /// Destroyed, and spawned again as a proxy with other components.
    Raised(RegionId),
    /// Claimed again, with other components.
    Claimed(RegionId),
}

impl Then {
    /// States it of the cart, whose region is `region`.
    fn of(self, frames: &mut Vec<StagedFrame>, region: RegionId, tick: u32) {
        let mut frame = StagedFrame::new(Tick(tick));
        let gone = |region, cause| Tombstone { region, tick: Tick(tick), cause };
        let destroyed = gone(region, TombstoneCause::Destroyed);
        let mut last = None;
        match self {
            Self::Destroyed => drop(frame.despawns.insert(cart(), destroyed)),
            Self::Left(from) => {
                frame.despawns.insert(cart(), gone(from, TombstoneCause::Left));
            }
            Self::Moved(to) => drop(frame.moves.insert(cart(), to)),
            Self::Row => dequantised(&mut frame, cart(), &at(77, 0)),
            Self::Removal => drop(frame.removed.insert((cart(), Health::KEY))),
            Self::Raised(to) => {
                frame.despawns.insert(cart(), destroyed);
                let mut raised = StagedFrame::new(Tick(tick + 1));
                raised.spawns.insert(net(2), remote(to, 8, vec![data(at(78, 0))]));
                last = Some(raised);
            }
            Self::Claimed(to) => {
                frame.spawns.insert(net(2), claimed(to, vec![data(at(79, 0))]));
            }
        }
        frames.push(frame);
        frames.extend(last);
    }
}

impl Then {
    /// The cart in the end, released in `region` at 55 with health 9.
    fn cart(self, region: RegionId) -> Option<One> {
        let released = (region, Some(at(55, 0)), Some(Health(9)), None);
        Some(match self {
            // A `Left` tombstone naming the region a proxy is in is the region's to settle.
            Self::Left(from) if from == region => released,
            Self::Destroyed | Self::Left(_) => return None,
            Self::Moved(to) => (to, released.1, released.2, None),
            Self::Row => (region, Some(at(77, 0)), released.2, None),
            Self::Removal => (region, released.1, None, None),
            Self::Raised(to) => (to, Some(at(78, 0)), None, None),
            Self::Claimed(to) => (to, Some(at(79, 0)), None, Some(PLAYER)),
        })
    }
}

/// A step releases an entity and goes on about it, as a proxy: its end, a move, a row, a
/// removal, its return. What the server stated of the entity before the release is kept at that
/// step, since it is of a tick before the region was loaded. The release must not follow it
/// there: a correction of an older tick would write it after the replay of the step has
/// applied the rest. The entity must be as the step left it, not as the release alone did,
/// then and after a later call replays the step again.
#[test]
fn a_release_undoes_nothing_of_the_rest_of_its_step() {
    const NEW: RegionId = RegionId(4);
    let ends = [
        Then::Destroyed,
        Then::Left(RegionId(8)),
        Then::Left(NEW),
        Then::Moved(REGION),
        Then::Row,
        Then::Removal,
        Then::Raised(NEW),
        Then::Raised(REGION),
        Then::Claimed(NEW),
        Then::Claimed(REGION),
    ];
    for claims in [false, true] {
        for then in ends {
            for corrected in [false, true] {
                let what = format!("claimed there: {claims}, {then:?}, corrected: {corrected}");
                let mut seen = Vec::new();
                for clumped in [false, true] {
                    let mut client = Client::new(None);
                    let mut loads = StagedFrame::new(Tick(17));
                    loads.regions.insert(NEW, client.empty(NEW, Tick(17)));
                    client.rig.push(loads);
                    client.step();

                    let mut enters = StagedFrame::new(Tick(18));
                    if corrected {
                        exact(&mut enters, me(), &at(3, 0));
                    }
                    if claims {
                        Stated::Claim.of(&mut enters, cart(), NEW, 52);
                    } else {
                        Stated::Move.of(&mut enters, cart(), NEW, 50);
                    }
                    let mut releases = StagedFrame::new(Tick(19));
                    Stated::Release.of(&mut releases, cart(), NEW, 55);
                    let mut frames = vec![enters, releases];
                    then.of(&mut frames, NEW, 20);

                    let first = 25 - u32::try_from(frames.len()).expect("small");
                    client.step_to(if clumped { 23 } else { first - 1 });
                    for frame in frames {
                        client.rig.push(frame);
                        if !clumped {
                            client.step();
                        }
                    }
                    client.step_to(24);
                    let mut held = vec![client.held()];
                    client.step_to(30);
                    held.push(client.held());
                    let mut later = StagedFrame::new(Tick(22));
                    exact(&mut later, me(), &at(5, 0));
                    client.rig.push(later);
                    assert_eq!(client.step().resimulated, 9, "{what}: the step among them");
                    held.push(client.held());
                    seen.push(held);
                }
                assert_eq!(seen[1], seen[0], "{what}");
                for held in &seen[1] {
                    assert_eq!(held.get(&cart()).copied(), then.cart(NEW), "{what}");
                }
            }
        }
    }
}

/// The same behind a full frame of the step, which restarts the ring at the step's own slot:
/// what the frames behind it state is compared there, and a correction of anything there must
/// not write the release over what the step left.
#[test]
fn a_release_where_a_full_frame_restarted_the_ring_undoes_nothing_of_its_step() {
    let ends = [
        Then::Destroyed,
        Then::Moved(R),
        Then::Row,
        Then::Removal,
        Then::Raised(R),
        Then::Claimed(R),
    ];
    // Whether the full frame has the cart claimed, or a proxy the frame behind it claims.
    let cases = [(false, false), (false, true), (true, false), (true, true)];
    for then in ends {
        for (claimed_behind, corrected) in cases {
            let build = |client: &mut Client| {
                let mut full = join_frame(Tick(15));
                for region in [REGION, R] {
                    full.regions.insert(region, client.empty(region, Tick(15)));
                }
                if claimed_behind {
                    Stated::Release.of(&mut full, cart(), REGION, 50);
                }
                let mut frames = vec![full];
                if claimed_behind {
                    let mut claim = StagedFrame::new(Tick(16));
                    Stated::Claim.of(&mut claim, cart(), REGION, 52);
                    frames.push(claim);
                }
                let mut release = StagedFrame::new(Tick(17));
                Stated::Release.of(&mut release, cart(), REGION, 55);
                if corrected {
                    let own = claimed(REGION, vec![data(at(3, 0))]);
                    release.spawns.insert(net(1), own);
                }
                frames.push(release);
                then.of(&mut frames, REGION, 18);
                frames
            };
            let what = format!("claimed behind it: {claimed_behind}, {then:?}, {corrected}");
            let later = || StagedFrame::new(Tick(20));
            let (client, _) = one_step_leaves_what_three_do(None, &build, &later);
            let x = if corrected { 3 } else { 0 };
            assert_eq!(client.rig.position(me()), Some(at(x, 0)), "{what}");
            assert_eq!(client.held().get(&cart()).copied(), then.cart(REGION), "{what}");
        }
    }
}

/// The server hands the cart through two regions, the client loading each a step before it is
/// told of the cart there, so that what the server states of the cart is kept at two steps.
/// The second step releases it, or ends it and raises it as a proxy. What the first step's
/// slot keeps must end with it, or the next correction through that slot gives the cart back to
/// the player, and the server, which has released it, never takes it away again.
#[test]
fn a_release_ends_what_an_earlier_step_kept_of_the_entity() {
    const FIRST: RegionId = RegionId(4);
    const SECOND: RegionId = RegionId(5);
    let ends = [None, Some(Then::Row), Some(Then::Destroyed), Some(Then::Raised(SECOND))];
    // Whether the cart is another's before, and what takes it into the first region.
    let entries = [(false, Stated::Move), (false, Stated::Claim), (true, Stated::Claim)];
    let mut cases = Vec::new();
    for then in ends {
        for entry in entries {
            cases.extend([false, true].map(|corrected| (then, entry, corrected)));
        }
    }
    for (then, (theirs, enters), corrected) in cases {
        for clumped in [false, true] {
            let what = format!(
                "{enters:?}, another's: {theirs}, then {then:?}, corrected: {corrected}, \
                 clumped: {clumped}"
            );
            let mut client = Client::new(None);
            if theirs {
                let mut spawn = StagedFrame::new(Tick(12));
                Stated::Release.of(&mut spawn, cart(), REGION, 50);
                client.rig = Rig::joined();
                client.rig.push(spawn);
                client.step_to(20);
            }
            let load = |client: &mut Client, region, tick: u32| {
                let mut frame = StagedFrame::new(Tick(tick));
                frame.regions.insert(region, client.empty(region, Tick(tick)));
                client.rig.push(frame);
                client.step();
            };
            load(&mut client, FIRST, 17);
            let mut entry = StagedFrame::new(Tick(18));
            enters.of(&mut entry, cart(), FIRST, 52);
            client.rig.push(entry);
            client.step();
            load(&mut client, SECOND, 19);
            assert_eq!(client.rig.world().region_of(cart()), Some(FIRST), "{what}");

            let mut on = StagedFrame::new(Tick(20));
            on.moves.insert(cart(), SECOND);
            if corrected {
                exact(&mut on, me(), &at(3, 0));
            }
            let mut frames = vec![on];
            if !matches!(then, Some(Then::Raised(_))) {
                let mut release = StagedFrame::new(Tick(21));
                Stated::Release.of(&mut release, cart(), SECOND, 55);
                frames.push(release);
            }
            if let Some(then) = then {
                let next = if frames.len() == 1 { 21 } else { 22 };
                then.of(&mut frames, SECOND, next);
            }
            for frame in frames {
                client.rig.push(frame);
                if !clumped {
                    client.step();
                }
            }
            client.step_to(27);
            let released = Stated::Release.cart(SECOND, 55);
            let expected = then.map_or(Some(released), |then| then.cart(SECOND));
            assert_eq!(client.held().get(&cart()).copied(), expected, "{what}");

            // The oldest tick a later call can correct, and the cart's next row as a proxy.
            let mut own = StagedFrame::new(Tick(23));
            exact(&mut own, me(), &at(5, 0));
            client.rig.push(own);
            assert!(client.step().resimulated > 0, "{what}");
            assert_eq!(client.held().get(&cart()).copied(), expected, "{what}");
            let expected = expected.map(|(region, _, health, claim)| {
                let mut row = StagedFrame::new(Tick(24));
                dequantised(&mut row, cart(), &at(90, 0));
                client.rig.push(row);
                (region, Some(at(90, 0)), health, claim)
            });
            client.step_to(60);
            assert_eq!(client.held().get(&cart()).copied(), expected, "{what}");
        }
    }
}

/// The case of seed 738 of net-host's closed loop, a client with no lead: one step pops rows
/// for the tick before it and the release for its own. The rows are a correction, whose replay
/// of the step leaves the claim change to the facts of that slot; no later frame is there for
/// them to undo, and without them the cart stays the player's for good.
#[test]
fn a_release_in_the_last_frame_of_a_step_stands_through_a_replay_of_it() {
    for off in [false, true] {
        let mut client = Client::new(None);
        client.step();
        let mut rows = StagedFrame::new(Tick(21));
        Stated::Rows.of(&mut rows, cart(), REGION, if off { 60 } else { 50 });
        client.rig.push(rows);
        let mut release = StagedFrame::new(Tick(22));
        Stated::Release.of(&mut release, cart(), REGION, 55);
        client.rig.push(release);
        let reconciled = client.step();
        assert_eq!(client.rig.tick(), Tick(22));
        assert!(!off || reconciled.resimulated == 1, "the step at 22 again");
        let released = Stated::Release.cart(REGION, 55);
        assert_eq!(client.held().get(&cart()), Some(&released), "off: {off}");
        let mut row = StagedFrame::new(Tick(23));
        dequantised(&mut row, cart(), &at(56, 0));
        client.rig.push(row);
        client.step();
        assert_eq!(client.rig.position(cart()), Some(at(56, 0)), "a proxy's row, off: {off}");
    }
}

/// The case of seed 453 of net-host's closed loop. A full frame states the entity claimed in
/// `R`, which leaves later in the same step, so the claim is left out and the world never has
/// it; the server releases the entity, a removal beside the release, and moves it out of `R`
/// before that leaves. The release ends the claim the full frame stated, though nothing was
/// claimed: the removal is of a proxy, and a correction at the slot the full frame restarted
/// the ring at must not take from the proxy what a later frame gave it.
#[test]
fn a_release_behind_a_claim_the_step_left_out_ends_the_claim() {
    for returns in [false, true] {
        for corrected in [false, true] {
            let build = |client: &mut Client| {
                let mut full = join_frame(Tick(15));
                for region in [REGION, R] {
                    full.regions.insert(region, client.empty(region, Tick(15)));
                }
                spawn_it(&mut full, true, 1);
                let StableKey::Net(net_of_it) = it() else { panic!("a NetId") };
                let mut release = StagedFrame::new(Tick(16));
                release.spawns.insert(net_of_it, remote(R, 9, vec![data(at(2, 0))]));
                release.removed.insert((it(), Health::KEY));
                if corrected {
                    let cart = claimed(REGION, vec![data(at(60, 0)), data(Health(10))]);
                    release.spawns.insert(net(2), cart);
                }
                let mut away = StagedFrame::new(Tick(17));
                away.spawns.insert(net_of_it, remote(REGION, 9, components(3)));
                let mut leave = StagedFrame::new(Tick(18));
                leave.regions.insert(R, RegionChange::Irrelevant);
                let mut frames = vec![full, release, away, leave];
                if returns {
                    let mut back = StagedFrame::new(Tick(19));
                    client.relevant(&mut back, Vec::new());
                    frames.push(back);
                }
                frames
            };
            let later = || StagedFrame::new(Tick(20));
            let (client, _) = one_step_leaves_what_three_do(None, &build, &later);
            let what = format!("returns: {returns}, corrected: {corrected}");
            let expected = (REGION, Some(at(3, 0)), Some(Health(3)), None);
            assert_eq!(client.held().get(&it()), Some(&expected), "{what}");
        }
    }
}

/// The prediction world despawned the cart too early; the server states it once more as the
/// player's and then releases it. The first is a correction, which spawns the cart again,
/// claimed; and the release, which found no cart where the step popped it, ends that claim.
#[test]
fn a_release_of_an_entity_the_prediction_world_lacks_ends_its_claim() {
    for stated in [Stated::Claim, Stated::Rows, Stated::Removal] {
        for then in [None, Some(Then::Row), Some(Then::Removal), Some(Then::Destroyed)] {
            let build = |client: &mut Client| {
                client.rig.world_mut().despawn_alone(cart()).expect("live");
                let mut first = StagedFrame::new(Tick(15));
                stated.of(&mut first, cart(), REGION, 53);
                let mut release = StagedFrame::new(Tick(16));
                Stated::Release.of(&mut release, cart(), REGION, 55);
                let mut frames = vec![first, release];
                if let Some(then) = then {
                    then.of(&mut frames, REGION, 17);
                }
                frames
            };
            let (client, _) = one_step_leaves_what_three_do(None, &build, &nothing);
            let released = Stated::Release.cart(REGION, 55);
            let expected = then.map_or(Some(released), |then| then.cart(REGION));
            let what = format!("{stated:?} then {then:?}");
            assert_eq!(client.held().get(&cart()).copied(), expected, "{what}");
        }
    }
}

/// A document places the player's entity again as a proxy, which leaves the tombstone of the
/// claimed one out; that tombstone ends the claim all the same. Once the proxy has gone too,
/// what is stated of the key is of no entity the player has, and raises nothing.
#[test]
fn a_tombstone_the_step_left_out_ends_the_claim_it_was_of() {
    let mut client = Client::new(Some(true));
    for frame in leave_and_return(&mut client, vec![cooked_row()]) {
        client.rig.push(frame);
    }
    client.step();
    assert_eq!(client.held()[&it()].3, None, "the document's");
    let mut gone = StagedFrame::new(Tick(18));
    let cause = TombstoneCause::Destroyed;
    gone.despawns.insert(it(), Tombstone { region: R, tick: Tick(18), cause });
    client.rig.push(gone);
    client.step();
    assert!(!client.rig.world().contains(it()));
    let mut stray = StagedFrame::new(Tick(19));
    exact(&mut stray, it(), &at(5, 0));
    client.rig.push(stray);
    client.step();
    assert!(!client.rig.world().contains(it()), "raised for a player who has no claim on it");
}

/// The server's echo of the player's own spawn names a region that a later frame of the step
/// takes out, while the entity stands where the player's world spawned it. The spawn is left
/// out and its bind is not: the acknowledgement of that input beside it would otherwise end
/// the entity as one the server never echoed.
#[test]
fn a_left_out_echo_of_the_players_own_spawn_still_binds_it() {
    let mut ends = Vec::new();
    for clumped in [false, true] {
        let mut client = Client::new(None);
        client.rig.step(throwing());
        client.rig.reconcile();
        let thrown = |key: &StableKey| matches!(key, StableKey::Predicted(_));
        let ball = client.rig.world().claimed(PLAYER).find(thrown).expect("the throw");
        let StableKey::Predicted(origin) = ball else { unreachable!() };
        assert_eq!(client.rig.world().region_of(ball), Some(REGION));
        client.step_to(25);

        let echo = |region| lactose_net_api::StagedSpawn {
            origin: Some(origin),
            ..claimed(region, vec![data(Health(1))])
        };
        let mut into_r = StagedFrame::new(Tick(21));
        into_r.acked_input = Some(Tick(22));
        into_r.spawns.insert(net(40), echo(R));
        // `R` leaves as the entity moves out of it, so the server sends the entity whole.
        let mut out_of_r = StagedFrame::new(Tick(22));
        out_of_r.regions.insert(R, RegionChange::Irrelevant);
        out_of_r.spawns.insert(net(40), echo(REGION));
        client.rig.push(into_r);
        if !clumped {
            client.step();
        }
        client.rig.push(out_of_r);
        client.step();
        assert_eq!(client.rig.world().alias(origin), Some(net(40)), "clumped: {clumped}");
        assert_eq!(client.rig.p().stats().unechoed_spawns, 0, "clumped: {clumped}");
        client.step_to(40);
        assert_eq!(client.rig.world().region_of(ball), Some(REGION));
        ends.push(client.held());
    }
    assert_eq!(ends[0], ends[1]);
}
