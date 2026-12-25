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
use lactose_input::PlayerInput;
use lactose_net_api::{
    OverlayPayload, RegionChange, RegionRelevance, StagedFrame, StagedInbox, Tombstone,
    TombstoneCause,
};
use lactose_predict::Reconciled;
use lactose_reflect::Reflect;
use lactose_sim::TickInput;

/// The region whose relevance the frames change.
const R: RegionId = RegionId(3);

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
        let next = Tick(self.rig.tick().0 + 1);
        let mut input = TickInput::default();
        input.inputs.insert(PLAYER, PlayerInput::IDLE.to_player_sample(next));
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

/// The frames for 15, 16 and 17 as `build` makes them, and `later`, one for 18, through two
/// clients `Client::new(held)` makes: one that pops a frame a step at 21, 22 and 23, and one
/// that pops the three at 23. Both then run on for 36 ticks. Returns the second and what its step at 24, which
/// pops `later`, reconciled, having checked that the two hold the same after 23, after 24
/// and at the end.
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
    together.step_to(22);
    for frame in frames {
        together.rig.push(frame);
    }
    together.step();
    assert_eq!((apart.rig.tick(), together.rig.tick()), (Tick(23), Tick(23)));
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
                    let empty = Baseline::from_rows(AssetSet::new(), [], []).expect("a baseline");
                    full.regions.insert(region, client.message(region, Tick(15), empty));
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

/// `R` leaves and returns, in one step or two, and the server, a lead behind, states
/// something of a tick after its own reload and before the client's: slot 18 holds `R` as it
/// was before it left. The statement is of the region the later step loaded, and holds in
/// it: a claim of an entity its document placed, a move into it, and the rows of an entity
/// the reload took. Written at slot 18 each would end with the old region, and the server,
/// whose packet arrived, does not say it again.
#[test]
fn a_statement_of_a_tick_before_the_client_reloaded_its_region_holds_in_the_new_one() {
    for clumped in [false, true] {
        for stated in ["a claim", "a move", "rows"] {
            let what = format!("{stated}, one step: {clumped}");
            let mut client = Client::new((stated == "a claim").then_some(true));
            if stated == "rows" {
                let mut moved = StagedFrame::new(Tick(15));
                moved.moves.insert(cart(), R);
                client.rig.push(moved);
            }
            client.step();
            let [leave, back] = leave_and_return(&mut client, vec![cooked_row()]);
            client.rig.push(leave);
            if !clumped {
                client.step();
            }
            client.rig.push(back);
            client.step_to(23);

            let mut late = StagedFrame::new(Tick(18));
            let (key, held) = match stated {
                "a claim" => {
                    spawn_it(&mut late, true, 9);
                    (it(), (R, Some(at(9, 0)), Some(Health(9)), Some(PLAYER)))
                }
                "a move" => {
                    late.moves.insert(cart(), R);
                    (cart(), (R, Some(at(50, 0)), Some(Health(10)), Some(PLAYER)))
                }
                _ => {
                    assert!(!client.rig.world().contains(cart()), "the reload took it");
                    exact(&mut late, cart(), &at(51, 0));
                    exact(&mut late, cart(), &Health(10));
                    (cart(), (R, Some(at(51, 0)), Some(Health(10)), Some(PLAYER)))
                }
            };
            client.rig.push(late);
            client.step();
            assert_eq!(client.held().get(&key), Some(&held), "{what}");
            client.step_to(30);
            assert_eq!(client.held().get(&key), Some(&held), "{what}: 6 ticks on");

            // What it says next, of a tick the region is the same at, is compared there.
            let mut next = StagedFrame::new(Tick(26));
            exact(&mut next, key, &at(11, 0));
            exact(&mut next, key, &Health(11));
            client.rig.push(next);
            client.step();
            let held = (R, Some(at(11, 0)), Some(Health(11)), Some(PLAYER));
            assert_eq!(client.held().get(&key), Some(&held), "{what}: its next rows");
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
