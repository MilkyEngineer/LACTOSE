//! When a region opens to a client's packer, and what the client does while its store
//! has not answered (milestone 4's plan, decision 5.2; the project review's findings 18
//! and 19), over the model packer, the model receiver and a real client world whose
//! store answers `Pending` for a number of ticks.
//!
//! A region opens at the client's acknowledgement of its current stamp, not at the
//! delivery of its `Relevant`; a full frame's regions open with the frame and are ready
//! at none; the client holds a full frame, and every frame behind it, until its regions
//! have answered; a `Relevant` outside a full frame is kept while its lookup is pending
//! and cancelled by a later `Irrelevant` or full frame; a region that leaves and returns
//! is not ready until acknowledged again; an acknowledgement of another stamp, or of a
//! region that is not relevant, changes nothing; what left a region between its
//! document and its opening is settled at the opening, or at the delivery of the leave
//! of a region that never opened. Then the whole under seeds: churn, loss, joins,
//! resyncs, late loads and regions that flap, each run ending with the client equal to
//! the server and no load refused but for an entity the client still held.

use crate::common;

use common::*;
use lactose_core::{StableKey, Tick};
use lactose_ecs::{Executor, LayoutConfig, RegionId};
use lactose_net_host::message::ClientReady;

const R1: RegionId = REGIONS[0];
const R2: RegionId = REGIONS[1];
const R3: RegionId = REGIONS[2];

fn ticks(replication: &mut Replication, executor: &Executor, n: u32) {
    for _ in 0..n {
        replication.tick(executor);
    }
}

fn full_frames(replication: &Replication) -> usize {
    replication.frames.iter().filter(|frame| frame.full).count()
}

fn loaded(replication: &Replication, region: RegionId) -> bool {
    replication.client().world().regions().any(|held| held == region)
}

/// Ticks until the packer has `region` open, at most twenty; returns how many. At every
/// tick on the way the region is open to the packer only if the client has loaded it.
fn until_open(replication: &mut Replication, executor: &Executor, region: RegionId) -> u32 {
    for waited in 0..20 {
        if replication.model.opened(region) {
            assert!(loaded(replication, region), "open before the client loaded it");
            return waited;
        }
        replication.tick(executor);
    }
    panic!("{region:?} never opened: {:?}", replication.model.interest.regions);
}

/// Finding 18. The region's `Relevant` is delivered two ticks after it is sent, and the
/// client's store answers six ticks later. Until the client has loaded the region and
/// said so, the packer names nothing in it: not the entity spawned there meanwhile, not
/// the one the client holds that moved there, so no spawn or move reaches a client that
/// cannot place it, and none is dropped for good.
#[test]
fn a_region_opens_at_the_acknowledgement_of_its_stamp_and_not_at_its_delivery() {
    let (mut replication, executor) = settled(&[(1, R1), (2, R2)], &[R1]);
    replication.app.store_delay = (6, 6);
    replication.change(Change::Relevant(R2, true));
    ticks(&mut replication, &executor, 3);
    let state = replication.model.interest.regions.get(R2).expect("relevant");
    assert!(!state.open && !state.ready, "delivered, and not acknowledged: {state:?}");
    assert!(!loaded(&replication, R2));

    let world = replication.world_mut();
    world.spawn(key(3), R2, (Position { x: 3, y: 0 }, Health(3))).unwrap();
    world.move_to_region(key(1), R2).unwrap();
    let waited = until_open(&mut replication, &executor, R2);
    assert!(waited >= 4, "the store had not answered: {waited}");
    ticks(&mut replication, &executor, 6);

    let client = replication.client().world();
    for n in 1..=3 {
        assert_eq!(client.region_of(key(n)), Some(R2), "entity {n}");
    }
    assert!(replication.unopened_checks > 0 && replication.app.kept_steps >= 6);
    assert!(replication.skipped.lock().unwrap().is_empty(), "nothing the hook could not place");
    assert_eq!(full_frames(&replication), 1, "no resync");
    replication.assert_converged("a late load");
}

/// A full frame's regions open with the frame and are ready at none; the client applies
/// nothing of the frame, and nothing behind it, until its store has answered for each of
/// them, and only then acknowledges them.
#[test]
fn a_full_frame_and_every_frame_behind_it_wait_for_its_regions() {
    let executor = executor(1);
    let mut replication = Replication::new(LayoutConfig::default(), 12, &[R1, R2], 5);
    replication.lag = 1;
    replication.app.store_delay = (5, 5);
    ticks(&mut replication, &executor, 5);
    for region in [R1, R2] {
        let state = replication.model.interest.regions.get(region).expect("joined");
        assert!(state.open && !state.ready, "{region:?} is {state:?}");
    }
    assert!(replication.frames.len() > 2, "frames arrived behind the full frame");
    assert!(replication.app.full_holds >= 2);
    let client = replication.client().world();
    assert!(client.regions().next().is_none() && replicated_rows(client).is_empty());

    // The server goes on meanwhile; the frames that say so wait behind the full frame.
    replication.world_mut().insert(key(4), Health(77)).unwrap();
    ticks(&mut replication, &executor, 12);
    assert_eq!(replication.app.full_holds, 5, "one step for each tick the store took");
    assert_eq!(replication.client().world().get::<Health>(key(4)), Some(&Health(77)));
    calm(&mut replication, &executor, 13);
    assert_eq!(full_frames(&replication), 1);
    replication.assert_converged("a join whose store answers late");
}

/// Finding 19: readiness is dated. A region that leaves and returns carries a new stamp
/// and is neither open nor ready until the client acknowledges that stamp.
#[test]
fn a_region_that_leaves_and_returns_is_not_ready_until_acknowledged_again() {
    let (mut replication, executor) = settled(&[(1, R1), (2, R2)], &[R1, R2]);
    let first = replication.model.interest.regions.get(R2).expect("relevant");
    assert!(first.open && first.ready);
    replication.app.store_delay = (4, 4);
    replication.change(Change::Relevant(R2, false));
    replication.tick(&executor);
    let regions = &replication.model.interest.regions;
    assert!(!regions.contains(R2) && !regions.is_ready(R2) && !regions.is_open(R2));

    replication.change(Change::Relevant(R2, true));
    replication.tick(&executor);
    let second = replication.model.interest.regions.get(R2).expect("sent again");
    assert!(!second.open && !second.ready && second.stamp != first.stamp, "{second:?}");
    ticks(&mut replication, &executor, 3);
    assert!(!replication.model.interest.regions.is_ready(R2), "the store has not answered");

    ticks(&mut replication, &executor, 10);
    let third = replication.model.interest.regions.get(R2).expect("relevant");
    assert!(third.open && third.ready && third.stamp == second.stamp, "{third:?}");
    replication.assert_converged("a region that left and returned");
}

/// Finding 19: readiness is filled by the crate's rule alone. An acknowledgement that
/// echoes an earlier stamp, a later one, or names a region that is not relevant opens
/// nothing and adds nothing, so a peer cannot grow the state or open a region it has
/// not loaded; a repeat of the one that opened a region is ignored too.
#[test]
fn an_acknowledgement_of_another_stamp_or_of_no_relevant_region_changes_nothing() {
    let (mut replication, executor) = settled(&[(1, R1), (2, R2)], &[R1]);
    replication.app.store_delay = (8, 8);
    replication.change(Change::Relevant(R2, true));
    replication.tick(&executor);
    let stamp = replication.model.interest.regions.get(R2).expect("sent").stamp;
    let before = replication.model.interest.regions.clone();
    for (region, tick) in [(R2, stamp.0 - 1), (R2, stamp.0 + 1), (R3, stamp.0)] {
        replication.send_up(Upward::Ready(ClientReady { region, tick: Tick(tick) }));
    }
    ticks(&mut replication, &executor, 2);
    assert_eq!(replication.stale_acknowledgements, 3);
    assert_eq!(replication.model.interest.regions, before, "nothing opened, nothing added");

    until_open(&mut replication, &executor, R2);
    let opened = replication.model.interest.regions.clone();
    replication.send_up(Upward::Ready(ClientReady { region: R2, tick: stamp }));
    ticks(&mut replication, &executor, 6);
    assert_eq!(replication.model.interest.regions, opened, "a repeat changes nothing");
    assert_eq!(replication.stale_acknowledgements, 3);
    replication.assert_converged("stray acknowledgements");
}

/// The acknowledgement of a document the client no longer holds. The client loads the
/// region and answers; the region leaves and is sent again before the answer arrives.
/// The answer echoes the first stamp, so it does not open the second relevance, whose
/// document the client has yet to load.
#[test]
fn an_acknowledgement_in_flight_does_not_open_the_region_sent_again() {
    let (mut replication, executor) = settled(&[(1, R1), (2, R2)], &[R1]);
    replication.change(Change::Relevant(R2, true));
    replication.tick(&executor);
    let first = replication.model.interest.regions.get(R2).expect("sent").stamp;
    replication.change(Change::Relevant(R2, false));
    replication.tick(&executor);
    assert!(loaded(&replication, R2), "the client loaded the first document and answered");
    replication.change(Change::Relevant(R2, true));
    replication.tick(&executor);

    let state = replication.model.interest.regions.get(R2).expect("sent again");
    assert_eq!(replication.stale_acknowledgements, 1, "the answer to the first arrived");
    assert!(state.stamp != first && !state.open && !state.ready, "{state:?}");
    until_open(&mut replication, &executor, R2);
    ticks(&mut replication, &executor, 6);
    assert_eq!(full_frames(&replication), 1);
    replication.assert_converged("an acknowledgement in flight");
}

/// What leaves a region before it opens. Of four entities in the region's document, one
/// is destroyed, one moves to an open region and one to a region the client does not
/// have, all before the client has answered. Nothing of the three is named meanwhile,
/// though one of them is in an open region. At the opening each is sent what became of
/// it: the first a `Destroyed` tombstone and the third a `Left` one, both by key since
/// the client holds them from the document under no handle; the second whole beside its
/// move. No load is refused and nothing is resynced.
#[test]
fn what_leaves_a_region_before_it_opens_is_settled_at_its_opening() {
    let entities = [(1, R1), (2, R2), (3, R2), (4, R2), (5, R2)];
    let (mut replication, executor) = settled(&entities, &[R1]);
    replication.app.store_delay = (6, 6);
    replication.change(Change::Relevant(R2, true));
    replication.tick(&executor);
    let world = replication.world_mut();
    world.despawn(key(2)).unwrap();
    world.move_to_region(key(3), R1).unwrap();
    world.move_to_region(key(4), R3).unwrap();
    replication.tick(&executor);

    let interest = &replication.model.interest;
    let sets = interest.regions.sets();
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0].keys.iter().copied().collect::<Vec<_>>(), [key(2), key(3), key(4)]);
    assert!((2..=5).all(|n| !interest.entities.contains_key(&key(n))), "none is named");

    let waited = until_open(&mut replication, &executor, R2);
    assert!(waited >= 5, "{waited}");
    assert!(replication.model.interest.regions.sets().is_empty(), "the set ended");
    ticks(&mut replication, &executor, 6);

    let client = replication.client().world();
    let held: Vec<Option<RegionId>> = (2..=5).map(|n| client.region_of(key(n))).collect();
    assert_eq!(held, [None, Some(R1), None, Some(R2)]);
    assert_eq!(replication.departures_watched, 3);
    let stats = replication.receiver.stats;
    assert!(stats.key_tombstones >= 2 && stats.unknown_tombstones == 0, "{stats:?}");
    let app = &replication.app;
    assert_eq!((app.held_by_document, app.held_by_handle, full_frames(&replication)), (0, 0, 1));
    replication.assert_converged("departures before an opening");
}

/// A region that leaves before it opens keeps its set until the reliable channel reports
/// the leave delivered: a datagram can overtake the `Irrelevant`, and an entity named
/// while the client still held the document would meet its load. The entity moved to an
/// open region, so it is owed whole; it is named in the tick the report arrives.
#[test]
fn an_entity_of_a_region_that_left_unopened_is_named_once_its_leave_is_delivered() {
    let (mut replication, executor) = settled(&[(1, R1), (2, R2)], &[R1]);
    let entity = key(2);
    replication.app.store_delay = (6, 6);
    replication.change(Change::Relevant(R2, true));
    replication.tick(&executor);
    replication.world_mut().move_to_region(entity, R1).unwrap();
    replication.change(Change::Relevant(R2, false));
    replication.tick(&executor);
    let regions = &replication.model.interest.regions;
    assert!(!regions.contains(R2) && regions.withholds(entity));
    assert!(regions.sets()[0].leave.is_some(), "{:?}", regions.sets());

    replication.tick(&executor);
    let interest = &replication.model.interest;
    assert!(interest.regions.withholds(entity), "the report is on its way");
    assert!(!interest.entities.contains_key(&entity));
    replication.tick(&executor);
    let interest = &replication.model.interest;
    assert!(interest.regions.sets().is_empty(), "the leave is delivered");
    assert!(interest.entities[&entity].sends_whole());

    ticks(&mut replication, &executor, 8);
    assert_eq!(replication.client().world().region_of(entity), Some(R1));
    assert!(!replication.app.loaded.contains_key(&R2), "cancelled before its store answered");
    assert_eq!(full_frames(&replication), 1);
    replication.assert_converged("a region that left unopened");
}

/// A `Relevant` kept for its store is cancelled by a full frame, which carries the
/// region with a newer document: the client loads that one, acknowledges that stamp,
/// and never loads or acknowledges the document it had kept.
#[test]
fn a_relevant_kept_for_its_store_is_cancelled_by_a_full_frame() {
    let (mut replication, executor) = settled(&[(1, R1), (2, R2)], &[R1]);
    replication.app.store_delay = (8, 8);
    replication.change(Change::Relevant(R2, true));
    ticks(&mut replication, &executor, 3);
    let kept = replication.model.interest.regions.get(R2).expect("sent").stamp;
    assert!(replication.app.kept_steps > 0 && !loaded(&replication, R2));
    replication.app.store_delay = (0, 0);
    replication.change(Change::Resync);
    ticks(&mut replication, &executor, 14);

    let state = replication.model.interest.regions.get(R2).expect("relevant");
    assert!(state.stamp != kept && state.ready, "{state:?}");
    assert_eq!(replication.app.loaded.get(&R2), Some(&state.stamp));
    assert_eq!(replication.stale_acknowledgements, 0, "the kept document was never answered");
    assert_eq!(full_frames(&replication), 2);
    replication.assert_converged("a kept Relevant and a full frame");
}

/// One script step for the seeded runs: moves, despawns, writes and spawns, a region of
/// the last three entering or leaving the client's relevance, and now and then a resync.
fn stir(replication: &mut Replication, rng: &mut Rng, next: &mut u64, flap: u64) {
    let below = |rng: &mut Rng, n: u64| usize::try_from(rng.below(n)).expect("small");
    let world = replication.world_mut();
    for _ in 0..2 {
        let target = key(1 + rng.below(*next - 1));
        if !world.contains(target) {
            continue;
        }
        match rng.below(10) {
            0..=4 => {
                let to = REGIONS[below(rng, 4)];
                if world.region_of(target) != Some(to) {
                    world.move_to_region(target, to).expect("a live entity moves");
                }
            }
            5 => world.despawn(target).expect("a live entity"),
            6 | 7 => {
                let value = i32::try_from(rng.below(1000)).expect("small");
                world.insert(target, Health(value)).map(drop).expect("a live entity");
            }
            _ => {}
        }
    }
    if rng.chance(12) {
        spawn_entity(world, *next);
        *next += 1;
    }
    if rng.chance(flap) {
        let region = REGIONS[1 + below(rng, 3)];
        let relevant = !replication.model.relevant.contains(&region);
        replication.change(Change::Relevant(region, relevant));
    }
    if rng.chance(1) {
        replication.change(Change::Resync);
    }
}

/// What the seeded runs add up, to show the cases were reached.
#[derive(Default, Debug)]
struct Reached {
    kept_steps: u32,
    full_holds: u32,
    departures: u32,
    unopened_checks: u32,
    key_tombstones: u32,
    refused_by_document: usize,
    refused_by_handle: usize,
    left_out: usize,
    stale_acknowledgements: u32,
    /// Entries the client's hook refused in runs that converged.
    refused: usize,
}

impl Reached {
    fn add(&mut self, replication: &Replication) {
        self.kept_steps += replication.app.kept_steps;
        self.full_holds += replication.app.full_holds;
        self.departures += replication.departures_watched;
        self.unopened_checks += replication.unopened_checks;
        self.key_tombstones += replication.receiver.stats.key_tombstones;
        self.refused_by_document += replication.app.held_by_document;
        self.refused_by_handle += replication.app.held_by_handle;
        self.left_out += replication.app.reports.notes.lock().unwrap().left_out.len();
        self.stale_acknowledgements += replication.stale_acknowledgements;
        self.refused += replication.skipped.lock().unwrap().len();
    }
}

/// Ends a seeded run: the script stops, the link settles, and the client must equal the
/// server, with every full frame beyond the join's asked for by the script or by a load
/// refused for an entity the client still held.
///
/// What the hook refused on the way is not asserted here (review M8 of milestone 4's
/// facade): a full frame and a later `Relevant` whose document holds one of the frame's
/// entities may be folded in one step, the frame's region is then the one refused, and
/// the run converges after one resync. The count is each test's to bound, apart from
/// convergence; `full_frames.rs` counts it over three hundred seeds more.
fn settle(replication: &mut Replication, executor: &Executor, next: u64, what: &str) {
    calm(replication, executor, next);
    ticks(replication, executor, 30);
    replication.assert_converged(what);
    let stats = replication.receiver.stats;
    assert_eq!(stats.malformed, 0, "{what}: {stats:?}");
}

/// Many short runs with few entities and regions that flap every few ticks, over a link
/// that is perfect or poor and a store that answers up to five ticks late: the orders
/// the plan's reviewer found by a model of the rules come up within a few dozen seeds.
#[test]
fn short_runs_with_flapping_regions_and_late_loads_converge() {
    let executor = executor(1);
    let mut reached = Reached::default();
    for seed in 0..64_u64 {
        let mut replication = Replication::new(LayoutConfig::default(), 8, &[R1], seed);
        replication.link = if seed % 2 == 0 { LinkConfig::PERFECT } else { LinkConfig::POOR };
        replication.lag = 1 + u32::try_from(seed % 4).expect("small");
        replication.app.store_delay = (0, u32::try_from(seed % 6).expect("small"));
        let mut script = Rng::new(seed * 131 + 7);
        let mut next = 9;
        for _ in 0..140 {
            stir(&mut replication, &mut script, &mut next, 15);
            replication.tick(&executor);
        }
        settle(&mut replication, &executor, next, &format!("seed {seed}"));
        reached.add(&replication);
    }
    println!("{reached:?}");
    assert!(reached.kept_steps > 0 && reached.full_holds > 0, "{reached:?}");
    assert!(reached.departures > 0 && reached.unopened_checks > 0, "{reached:?}");
    assert!(reached.key_tombstones > 0 && reached.stale_acknowledgements > 0, "{reached:?}");
    assert!(reached.refused_by_document + reached.refused_by_handle > 0, "{reached:?}");
    // A count of these seeds and no rule: fewer than one entry a run.
    assert!(reached.refused < 64, "{reached:?}");
}

/// Long runs with the population of the replication tests, a poor link, the client six
/// ticks behind and a store that answers up to ten ticks late.
#[test]
fn long_runs_with_churn_loss_resyncs_and_late_loads_converge() {
    let executor = executor(2);
    let mut reached = Reached::default();
    for seed in [21_u64, 22, 23] {
        let mut replication = Replication::new(LayoutConfig::default(), 40, &[R1, R2], seed);
        replication.link = LinkConfig::POOR;
        replication.lag = 6;
        replication.app.store_delay = (0, 10);
        let mut script = Rng::new(seed * 31);
        let mut next = 41;
        for n in 0..700 {
            churn(replication.world_mut(), &mut script, &mut next);
            stir(&mut replication, &mut script, &mut next, 6);
            if n % 97 == 50 {
                let target: StableKey = key(1 + script.below(next - 1));
                let claimed = !replication.model.claimed.contains(&target);
                replication.change(Change::Claimed(target, claimed));
            }
            replication.tick(&executor);
        }
        settle(&mut replication, &executor, next, &format!("seed {seed}"));
        reached.add(&replication);
    }
    println!("{reached:?}");
    assert!(reached.kept_steps > 0 && reached.full_holds > 0, "{reached:?}");
    assert!(reached.departures > 0 && reached.key_tombstones > 0, "{reached:?}");
    assert!(reached.refused < 3, "{reached:?}");
}
