//! What the first review of milestone 4's facade found between the rules and the two
//! ends, each as a run that is red without its fix (D200's fix round): a document that
//! reaches the packer after its region left or was cut again; a client that asks for a
//! full frame while it awaits one; a server whose gather starts over under a joined
//! client; state datagrams packed from the interest of a full frame the client has not
//! staged; and a table replaced between a document's cut and its queueing.
//!
//! Each rule is a field of the model's [`Rules`], or of its receiver, that a test unsets
//! to show the run the rule is for: with it, every seed converges; without it, some seed
//! does not. The seeds, the population and the links are those of the short runs of
//! `readiness.rs`, with the delays this file is about put in: a document reaches the
//! packer some ticks after its cut, and a full frame waits some ticks for its place.
//!
//! The second review found what the first round's rules did between them, and the last
//! section holds each as a run with its rule and one without: a spacing of requests that
//! counted the join's frame, so the first request after a join waited five seconds; a
//! connection sent nothing while its request waited; frames dropped unread that asked
//! for a frame each time, with nobody to read it; a key the cap held unnamed that was
//! forgotten when its region left; and a full frame too large for its message, whose
//! cuts had no bound.

use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::common;

use common::*;
use lactose_core::{PlayerId, PredictionKey, StableKey, Tick};
use lactose_ecs::{LayoutConfig, RegionId};
use lactose_net_api::{Tombstone, TombstoneCause};
use lactose_net_host::packet::{EntityHandle, PacketSequence};
use lactose_task::Executor;

const R1: RegionId = REGIONS[0];

/// How often a script step asks for each thing, in thousandths.
#[derive(Clone, Copy, Default)]
struct Script {
    /// A region of the last three enters or leaves the client's relevance.
    flap: u64,
    /// The client asks for a full frame.
    resync: u64,
    /// The server's gather starts over.
    regather: u64,
    /// A region's asset table is replaced.
    assets: u64,
}

impl Script {
    /// The short runs' script: a region flaps every seven ticks or so, a resync now and
    /// then.
    const SHORT: Self = Self { flap: 150, resync: 10, regather: 0, assets: 0 };

    fn step(self, replication: &mut Replication, rng: &mut Rng, next: &mut u64) {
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
        if rng.below(1000) < self.flap {
            let region = REGIONS[1 + below(rng, 3)];
            let relevant = !replication.model.relevant.contains(&region);
            replication.change(Change::Relevant(region, relevant));
        }
        if rng.below(1000) < self.resync {
            replication.change(Change::Resync);
        }
        if rng.below(1000) < self.regather {
            replication.change(Change::FullGather);
        }
        if rng.below(1000) < self.assets {
            replication.change(Change::Assets(REGIONS[below(rng, 4)]));
        }
    }
}

/// What a sweep of seeds adds up.
#[derive(Default, Debug)]
struct Sum {
    /// The seeds whose run did not end with the client equal to the server and no
    /// datagram malformed, each with the start of what it failed by.
    failed: Vec<(u64, String)>,
    stale_documents: u32,
    requests_dropped: u32,
    cuts: u32,
    unasked: u32,
    other_epoch: u32,
    malformed: u32,
    tables_dropped: u32,
    /// Entries the client's hook refused, in runs that converged.
    refused: usize,
    /// Full frames not queued for their size, and the runs whose connection ended because
    /// the player's own region alone did not fit: those have nothing left to compare.
    too_large: u32,
    ended: u32,
}

/// Runs each seed of `seeds` under `script`, with `set` applied before its first tick.
/// A run fails by an assertion of the model, by a datagram dropped as malformed, or by a
/// client that does not equal the server once the script has stopped.
fn sweep(seeds: Range<u64>, script: Script, set: impl Fn(&mut Replication, u64)) -> Sum {
    sweep_then(seeds, script, set, |_| {})
}

/// [`sweep`], with `stopped` applied when the script has stopped and before the run
/// settles.
fn sweep_then(
    seeds: Range<u64>,
    script: Script,
    set: impl Fn(&mut Replication, u64),
    stopped: impl Fn(&mut Replication),
) -> Sum {
    let executor = executor(1);
    let mut sum = Sum::default();
    for seed in seeds {
        let mut replication = Replication::new(LayoutConfig::default(), 8, &[R1], seed);
        replication.link = if seed % 2 == 0 { LinkConfig::PERFECT } else { LinkConfig::POOR };
        replication.lag = 1 + u32::try_from(seed % 4).expect("small");
        replication.app.store_delay = (0, u32::try_from(seed % 6).expect("small"));
        set(&mut replication, seed);
        let ran = catch_unwind(AssertUnwindSafe(|| {
            let mut rng = Rng::new(seed * 131 + 7);
            let mut next = 9;
            for _ in 0..140 {
                script.step(&mut replication, &mut rng, &mut next);
                replication.tick(&executor);
            }
            if replication.join_ended {
                return;
            }
            replication.model.starve = None;
            stopped(&mut replication);
            calm(&mut replication, &executor, next);
            for _ in 0..40 {
                replication.tick(&executor);
            }
            // A frame cut while the run settles may end the connection as one cut
            // during the script does: the same rule, and nothing left to compare.
            if replication.join_ended {
                return;
            }
            replication.assert_converged(&format!("seed {seed}"));
            let stats = replication.receiver.stats;
            assert_eq!(stats.malformed, 0, "seed {seed}: malformed, {stats:?}");
        }));
        let stats = replication.receiver.stats;
        sum.stale_documents += replication.stale_docs;
        sum.requests_dropped += replication.requests_dropped;
        sum.cuts += replication.cuts;
        sum.unasked += stats.unasked_full;
        sum.other_epoch += stats.other_epoch;
        sum.malformed += stats.malformed;
        sum.tables_dropped += stats.tables_dropped;
        sum.too_large += replication.too_large;
        sum.ended += u32::from(replication.join_ended);
        match ran {
            Ok(()) => sum.refused += replication.skipped.lock().unwrap().len(),
            Err(why) => {
                let text = why
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| why.downcast_ref::<&str>().map(|text| (*text).to_string()))
                    .unwrap_or_default();
                sum.failed.push((seed, text.chars().take(300).collect()));
            }
        }
    }
    println!("{sum:#?}");
    sum
}

const SEEDS: Range<u64> = 0..48;

fn small(n: u64) -> u32 {
    u32::try_from(n).expect("small")
}

/// The runs every test below starts from, as `readiness.rs` has them: nothing late.
#[test]
fn the_short_runs_converge_through_the_sweep() {
    let sum = sweep(SEEDS, Script::SHORT, |_, _| {});
    assert!(sum.failed.is_empty(), "{sum:#?}");
    assert_eq!((sum.stale_documents, sum.unasked), (0, 0), "{sum:#?}");
    // A state datagram may reach a client before the full frame it was packed after.
    assert!(sum.other_epoch > 0, "{sum:#?}");
}

/// Review B1. A document reaches the packer up to nine ticks after its cut, and by then
/// its region may have left, been cut again, or been replaced by a full frame. The
/// packer queues a document only if the interest still holds its region, unopened, under
/// the stamp it was cut at; any other is dropped and counted.
#[test]
fn a_document_that_arrives_stale_is_dropped_and_the_runs_converge() {
    let late = |replication: &mut Replication, seed: u64| {
        replication.doc_delay = (0, 1 + small(seed % 9));
    };
    let sum = sweep(SEEDS, Script::SHORT, late);
    assert!(sum.failed.is_empty(), "{sum:#?}");
    assert!(sum.stale_documents > 0, "no document arrived stale: {sum:#?}");
}

/// The same runs with every document queued when it arrives, as the first draft's
/// sentence read: a client is sent the document of a region it was told has left, or of
/// a cut the server has since replaced.
#[test]
fn a_stale_document_queued_leaves_runs_that_do_not_converge() {
    let sum = sweep(SEEDS, Script::SHORT, |replication, seed| {
        replication.doc_delay = (0, 1 + small(seed % 9));
        replication.rules.drop_stale_documents = false;
    });
    assert!(sum.stale_documents > 0, "{sum:#?}");
    assert!(!sum.failed.is_empty(), "every run converged with stale documents queued: {sum:#?}");
}

/// Review S2. A client asks for a full frame six times in a hundred ticks, and each
/// frame waits up to eight ticks for its place and its documents up to four more: its
/// network half drops a request while one is awaited, so every frame that arrives was
/// asked for once.
#[test]
fn a_request_while_a_full_frame_is_awaited_is_dropped() {
    let script = Script { resync: 60, ..Script::SHORT };
    let sum = sweep(SEEDS, script, |replication, _| {
        replication.cut_delay = (0, 8);
        replication.doc_delay = (0, 4);
    });
    assert!(sum.failed.is_empty(), "{sum:#?}");
    assert!(sum.requests_dropped > 0, "no request met one awaited: {sum:#?}");
    assert_eq!(sum.unasked, 0, "{sum:#?}");
}

/// Review S3, with S2's rule unset: the server cuts a second full frame while the first
/// is in flight. State datagrams packed after the second cut name the handles of its
/// table, and reach a client that has staged the first frame alone. The epoch tells
/// them apart: they are dropped until their frame arrives, which is staged though it was
/// not asked for, and every run converges.
#[test]
fn a_second_full_frame_in_flight_is_survived_by_the_epoch() {
    let script = Script { resync: 60, ..Script::SHORT };
    let sum = sweep(SEEDS, script, |replication, _| {
        replication.cut_delay = (0, 8);
        replication.doc_delay = (0, 4);
        replication.rules.one_request_awaited = false;
    });
    assert!(sum.failed.is_empty(), "{sum:#?}");
    assert!(sum.unasked > 0 && sum.other_epoch > 0, "{sum:#?}");
}

/// The same runs with a receiver that stages a state datagram whatever its epoch, as the
/// first draft's did: datagrams of the second frame's table are staged against the
/// first's mirror.
#[test]
fn without_the_epoch_a_second_full_frame_in_flight_breaks_runs() {
    let script = Script { resync: 60, ..Script::SHORT };
    let sum = sweep(SEEDS, script, |replication, _| {
        replication.cut_delay = (0, 8);
        replication.doc_delay = (0, 4);
        replication.rules.one_request_awaited = false;
        replication.receiver.keeps_epochs = false;
    });
    assert!(!sum.failed.is_empty(), "every run converged with no epoch: {sum:#?}");
}

/// Review O1. The server's gather starts over under a joined client, as after a
/// whole-world load: the packer's mirror is replaced under whatever the interest names,
/// so the client is owed a full frame it did not ask for, and is sent no state datagram
/// until that frame is cut. The frame is staged though none was awaited.
#[test]
fn a_gather_that_starts_over_under_a_joined_client_converges() {
    let script = Script { regather: 30, ..Script::SHORT };
    let sum = sweep(SEEDS, script, |replication, _| {
        replication.cut_delay = (0, 6);
        replication.doc_delay = (0, 4);
    });
    assert!(sum.failed.is_empty(), "{sum:#?}");
    assert!(sum.unasked > 0, "no full frame came unasked: {sum:#?}");
    assert!(sum.other_epoch > 0, "no datagram was ahead of its frame: {sum:#?}");
}

/// The same runs with no epoch.
#[test]
fn without_the_epoch_a_gather_that_starts_over_breaks_runs() {
    let script = Script { regather: 30, ..Script::SHORT };
    let sum = sweep(SEEDS, script, |replication, _| {
        replication.cut_delay = (0, 6);
        replication.doc_delay = (0, 4);
        replication.receiver.keeps_epochs = false;
    });
    assert!(!sum.failed.is_empty(), "every run converged with no epoch: {sum:#?}");
}

/// Reviews S5 and M1. A region's table is replaced between the cut of a document and
/// its queueing. The document states the table as it was at the cut; the change is
/// stamped later and must be folded later, so it is queued behind the document, as the
/// table then is, and never ahead of it.
#[test]
fn a_table_replaced_after_a_cut_waits_behind_the_document() {
    let script = Script { assets: 120, ..Script::SHORT };
    let sum = sweep(SEEDS, script, |replication, seed| {
        replication.doc_delay = (0, 1 + small(seed % 9));
        replication.cut_delay = (0, 4);
    });
    assert!(sum.failed.is_empty(), "{sum:#?}");
}

/// The same runs with a table's change queued when it is made: it overtakes the document
/// cut before it, which then puts the older table back.
#[test]
fn a_table_that_overtakes_its_document_leaves_runs_that_do_not_converge() {
    let script = Script { assets: 120, ..Script::SHORT };
    let sum = sweep(SEEDS, script, |replication, seed| {
        replication.doc_delay = (0, 1 + small(seed % 9));
        replication.cut_delay = (0, 4);
        replication.rules.changes_wait = false;
    });
    assert!(!sum.failed.is_empty(), "every run converged: {sum:#?}");
    let tables = sum.failed.iter().filter(|(_, why)| why.contains("the table of")).count();
    assert!(tables > 0, "no run failed by a table: {sum:#?}");
}

/// A packet carries ten to sixty hundredths of what is owed, as a budget smaller than
/// the owed set does, with every delay of this file: what is not carried stays owed.
#[test]
fn a_starved_packer_with_every_delay_converges() {
    let script = Script { resync: 30, regather: 10, assets: 60, ..Script::SHORT };
    let sum = sweep(SEEDS, script, |replication, seed| {
        replication.model.starve = Some((Rng::new(seed ^ 0xbeef), 10 + seed % 51));
        replication.doc_delay = (0, small(seed % 13));
        replication.cut_delay = (0, small(seed % 7));
        replication.lag = 1 + small(seed % 9);
        replication.app.store_delay = (0, small(seed % 17));
    });
    assert!(sum.failed.is_empty(), "{sum:#?}");
    assert!(sum.stale_documents > 0 && sum.cuts > 48, "{sum:#?}");
}

/// Review M8. A run may end equal to the server and still have had an entry refused by
/// the client's hook on the way: a full frame and a later `Relevant` whose document
/// holds one of the frame's entities are folded in one step, the frame's region is the
/// one refused, and the client asks again. That costs one resync and is no failure, so
/// the count is asserted apart from convergence: over these seeds it is small, and it is
/// not required to be nothing.
#[test]
fn entries_refused_on_the_way_are_counted_apart_from_convergence() {
    let sum = sweep(1000..1300, Script::SHORT, |_, _| {});
    assert!(sum.failed.is_empty(), "{sum:#?}");
    println!("{} entries refused over 300 converged runs", sum.refused);
    assert!(sum.refused <= 300, "more than one a run: {sum:#?}");
}

// ---- A spawn's two names (reviews B2 and A10) ----

fn predicted(input_tick: u32) -> PredictionKey {
    PredictionKey { player: PlayerId(7), input_tick: Tick(input_tick), ordinal: 1 }
}

/// A spawn carries the `NetId` the server bound and, for an entity a player predicted,
/// its origin, whoever that player was. The receiver stages the spawn under the `NetId`
/// with the origin beside it, and everything after it under the origin, which is the
/// entity's key on every machine.
#[test]
fn a_predicted_spawn_is_staged_under_its_net_id_and_named_by_its_origin() {
    let mut receiver = ReceiverModel::new(sizes(types().registry()));
    let handle = EntityHandle { index: 0, generation: 1 };
    let (net, origin) = (net(900), predicted(3));
    let spawn = |health: i32| WireSpawn {
        handle,
        net,
        origin: Some(origin),
        region: R1,
        claimed: false,
        components: vec![data(Position { x: 1, y: 2 }), data(Health(health))],
    };
    assert_eq!(spawn(1).key(), StableKey::Predicted(origin));

    let regions = vec![(R1, relevance(R1, &empty_baseline(), Tick(10)))];
    let full = Control::Full { tick: Tick(10), epoch: 1, regions, spawns: vec![spawn(1)] };
    assert!(receiver.control(full).is_none());
    let frame = receiver.staged.pop().expect("the full frame");
    let staged = frame.spawns.get(&net).expect("keyed by the NetId");
    assert_eq!(staged.origin, Some(origin));
    assert_eq!(staged.key(net), StableKey::Predicted(origin));
    assert_eq!(receiver.resolves(handle), Some(StableKey::Predicted(origin)));

    // A row and a tombstone after it name the origin.
    let mut packet = Packet::new(PacketSequence(1), Tick(11), 1);
    let row = data(Health(5));
    let (component, bytes) = (row.component, row.bytes.clone());
    packet.rows.push(WireRow { handle, component, tick: Tick(11), exact: false, bytes });
    receiver.packet(&packet);
    let frame = receiver.staged.pop().expect("staged");
    let rows: Vec<StableKey> = frame.rows().map(|row| row.key).collect();
    assert_eq!(rows, [StableKey::Predicted(origin)]);

    let mut packet = Packet::new(PacketSequence(2), Tick(12), 1);
    let gone = Tombstone { region: R1, tick: Tick(12), cause: TombstoneCause::Destroyed };
    packet.tombstones.push((handle, gone));
    receiver.packet(&packet);
    let frame = receiver.staged.pop().expect("staged");
    assert_eq!(frame.despawns.get(&StableKey::Predicted(origin)), Some(&gone));
    assert_eq!(receiver.stats.malformed, 0);

    // One that no player predicted has the one name.
    let plain = WireSpawn { origin: None, ..spawn(2) };
    assert_eq!(plain.key(), StableKey::Net(net));
}

/// A state datagram of another epoch than the last full frame staged is dropped whole
/// and not acknowledged, whichever way it is off; a full frame is staged whenever it
/// arrives and moves the epoch.
#[test]
fn a_datagram_of_another_epoch_is_dropped_and_a_full_frame_moves_the_epoch() {
    let mut receiver = ReceiverModel::new(sizes(types().registry()));
    let full = |tick: u32, epoch: u8| Control::Full {
        tick: Tick(tick),
        epoch,
        regions: vec![(R1, relevance(R1, &empty_baseline(), Tick(tick)))],
        spawns: Vec::new(),
    };
    // Before any full frame nothing is staged, whatever its epoch.
    receiver.packet(&Packet::new(PacketSequence(0), Tick(5), 0));
    assert_eq!((receiver.stats.other_epoch, receiver.staged.len()), (1, 0));
    assert!(receiver.ack().is_none(), "dropped, so not acknowledged");

    receiver.control(full(10, 255));
    receiver.packet(&Packet::new(PacketSequence(1), Tick(11), 255));
    assert_eq!(receiver.staged.len(), 2);
    let acknowledged = receiver.ack().expect("one staged").latest;
    assert_eq!(acknowledged, PacketSequence(1));

    // The next frame's epoch wraps to zero; its datagrams arrive first and wait for it.
    receiver.packet(&Packet::new(PacketSequence(2), Tick(13), 0));
    assert_eq!((receiver.stats.other_epoch, receiver.staged.len()), (2, 2));
    assert_eq!(receiver.ack().expect("still the first").latest, acknowledged);
    receiver.control(full(12, 0));
    assert_eq!(receiver.stats.unasked_full, 1, "staged though none was awaited");
    receiver.packet(&Packet::new(PacketSequence(3), Tick(14), 0));
    assert_eq!(receiver.staged.len(), 4);
    // One of the frame before, delayed past its successor.
    receiver.packet(&Packet::new(PacketSequence(4), Tick(15), 255));
    assert_eq!((receiver.stats.other_epoch, receiver.staged.len()), (3, 4));
    assert_eq!(receiver.stats.malformed, 0);
}

// ---- What the second review found between the rules ----

/// As `lactose-net`'s `RESYNC_SPACING_TICKS`, which this crate cannot name.
const SPACING: u32 = 300;

/// The plan's bound on a client that reports a load that failed: two seconds.
const BOUND: u32 = 120;

const R2: RegionId = REGIONS[1];
const R3: RegionId = REGIONS[2];
const R4: RegionId = REGIONS[3];

/// A replication over a perfect link, not yet joined: `each` entities that never change
/// in each of the four regions, keyed from one in the order of the regions, with
/// `relevant` relevant and the client one tick behind.
fn still(each: u64, relevant: &[RegionId]) -> (Replication, Executor) {
    let mut replication = Replication::new(LayoutConfig::default(), 0, relevant, 2);
    replication.lag = 1;
    let mut n = 0;
    for &region in &REGIONS {
        for _ in 0..each {
            n += 1;
            let at = i32::try_from(n).expect("small");
            replication
                .world_mut()
                .spawn(key(n), region, (Position { x: at, y: 0 }, Health(at)))
                .expect("a fresh key");
        }
    }
    (replication, executor(1))
}

fn run(replication: &mut Replication, executor: &Executor, ticks: u32) {
    for _ in 0..ticks {
        replication.tick(executor);
    }
}

/// A client joins, runs `after` ticks and asks for a full frame, as for a region of the
/// join's frame whose load failed: the most ticks it then goes without staging a frame,
/// over ten seconds.
fn stands_after_a_join(after: u32, set: impl Fn(&mut Replication)) -> u32 {
    let (mut replication, executor) = still(2, &[R1]);
    replication.spacing = SPACING;
    set(&mut replication);
    run(&mut replication, &executor, after);
    replication.longest_unstaged = 0;
    replication.change(Change::Resync);
    run(&mut replication, &executor, 600);
    assert_eq!(replication.cuts, 2, "the join's frame and the one asked for");
    replication.assert_converged("asked after a join");
    replication.longest_unstaged
}

/// Review N1 of the second round. The spacing counts between the frames a client asked
/// for, and a join's is none of them: the first request after a join is cut at once,
/// and the client stands for the frame's own time, far inside the plan's two seconds.
#[test]
fn the_first_request_after_a_join_does_not_wait_out_the_spacing() {
    for after in [30, 60, 120, 240] {
        let stood = stands_after_a_join(after, |_| {});
        println!("asked {after} ticks after the join began: stood {stood} ticks");
        assert!(stood <= 8, "asked {after} ticks in: stood {stood}, of the {BOUND} allowed");
    }
}

/// The same with the spacing counted from the connection's last cut of any kind, as the
/// first fix round's text had it: a region that fails a second after the join leaves the
/// client standing for four seconds, twice the plan's bound.
#[test]
fn a_spacing_that_counts_the_joins_frame_makes_the_first_request_wait() {
    let stood = stands_after_a_join(60, |replication| {
        replication.rules.asked_frames_alone_are_spaced = false;
    });
    println!("asked 60 ticks after the join began: stood {stood} ticks");
    assert!(stood > 2 * BOUND - 20, "stood {stood}");
}

/// What the spacing is for: a client that asks at every tick for twenty-five seconds is
/// cut a frame at its first request and one every `SPACING` ticks after, and each
/// request that waits is kept and not dropped.
#[test]
fn a_client_that_asks_without_end_is_cut_one_frame_a_spacing() {
    let (mut replication, executor) = still(2, &[R1]);
    replication.spacing = SPACING;
    run(&mut replication, &executor, 12);
    let joined = replication.cuts;
    for _ in 0..1500 {
        // A client that is not this model's, which would drop a request while it awaits.
        replication.send_up(Upward::Resync);
        replication.tick(&executor);
    }
    let cut = replication.cuts - joined;
    assert_eq!(cut, 5, "one at once and one every {SPACING} ticks of 1,500");
    // The request that waits when the asking stops is answered too.
    run(&mut replication, &executor, SPACING + 20);
    assert_eq!(replication.cuts - joined, 6);
    replication.assert_converged("asked without end");
}

/// A second request inside the spacing waits, and the connection is sent its state
/// datagrams meanwhile: how many the awaiting client heard, each of which its clock
/// observes.
fn heard_while_a_request_waits(set: impl Fn(&mut Replication)) -> u32 {
    let (mut replication, executor) = still(2, &[R1]);
    replication.spacing = SPACING;
    set(&mut replication);
    run(&mut replication, &executor, 20);
    replication.change(Change::Resync);
    run(&mut replication, &executor, 30);
    let before = replication.receiver.stats.heard_awaiting;
    replication.change(Change::Resync);
    run(&mut replication, &executor, SPACING + 100);
    assert_eq!(replication.cuts, 3, "the join's, the first asked and the one that waited");
    replication.assert_converged("a request that waited");
    replication.receiver.stats.heard_awaiting - before
}

/// Review N2 of the second round, its second half. A client that awaits a frame stages
/// nothing, and its clock goes by the datagrams it drops: they are sent until the cut.
#[test]
fn a_client_whose_request_waits_still_hears_the_server() {
    let heard = heard_while_a_request_waits(|_| {});
    println!("heard {heard} datagrams while the request waited");
    assert!(heard >= SPACING - 50, "heard {heard}");
}

/// The same with a connection sent nothing from the arrival of its request, as the first
/// fix round's text had it: nearly five seconds in which the clock observes nothing.
#[test]
fn a_connection_silent_while_its_request_waits_starves_the_clock() {
    let heard = heard_while_a_request_waits(|replication| {
        replication.rules.sent_until_the_cut = false;
    });
    println!("heard {heard} datagrams while the request waited");
    assert!(heard <= 4, "heard {heard}");
}

/// The client asks; a full gather cuts it a frame; its request reaches the server just
/// after that cut and waits out the spacing behind a frame it asked for earlier. The
/// client has staged the gather's frame and awaits nothing: the most ticks it goes
/// without staging a frame, and how many frames are cut from the gather on.
fn a_request_crosses_a_gathers_frame(set: impl Fn(&mut Replication)) -> (u32, u32) {
    let (mut replication, executor) = still(2, &[R1]);
    replication.spacing = SPACING;
    set(&mut replication);
    run(&mut replication, &executor, 100);
    // A frame the client asked for: what the next request is spaced from.
    replication.change(Change::Resync);
    run(&mut replication, &executor, 50);
    assert_eq!(replication.cuts, 2);
    replication.change(Change::FullGather);
    replication.tick(&executor);
    // Sent in the tick that cuts the gather's frame, so the two cross.
    replication.change(Change::Resync);
    replication.longest_unstaged = 0;
    run(&mut replication, &executor, SPACING + 100);
    replication.assert_converged("a request that crossed a gather's frame");
    (replication.longest_unstaged, replication.cuts - 2)
}

/// Review N2 of the second round, its first half. The request that crossed costs one
/// frame more, a spacing later, and no silence: the client stages every tick meanwhile.
#[test]
fn a_request_that_crosses_a_gathers_frame_silences_nobody() {
    let (longest, cuts) = a_request_crosses_a_gathers_frame(|_| {});
    println!("longest without a frame {longest} ticks, {cuts} cuts");
    assert!(longest <= 4, "longest {longest}");
    assert_eq!(cuts, 2, "the gather's frame and the request's, a spacing after");
}

/// The same with a connection sent nothing while it wants a frame: a client that awaits
/// nothing is sent nothing for what is left of the spacing, here 249 ticks of the 300
/// and at most all of them, which is the five seconds after which a client that was cut
/// off asks.
#[test]
fn silent_while_wanting_a_frame_a_crossed_request_cuts_a_client_off() {
    let (longest, cuts) = a_request_crosses_a_gathers_frame(|replication| {
        replication.rules.sent_until_the_cut = false;
    });
    println!("longest without a frame {longest} ticks, {cuts} cuts");
    assert!(longest > 2 * BOUND - 20, "longest {longest}");
}

/// As `lactose-net`'s `MAX_FRAMES_UNREAD`.
const UNREAD: usize = 120;

/// A window held for ten minutes: nobody reads the client's frames, and at one more than
/// the bound they are dropped. How many frames the server cut while it was held, how
/// many when it was let go, and how many frames were dropped.
fn a_window_held_ten_minutes(set: impl Fn(&mut Replication)) -> (u32, u32, u32) {
    let (mut replication, executor) = still(2, &[R1]);
    (replication.spacing, replication.unread_cap) = (SPACING, UNREAD);
    set(&mut replication);
    run(&mut replication, &executor, 12);
    assert_eq!(replication.cuts, 1);
    replication.hold = true;
    run(&mut replication, &executor, 36_000);
    let held = replication.cuts - 1;
    replication.hold = false;
    run(&mut replication, &executor, SPACING + 100);
    replication.assert_converged("a window let go");
    (held, replication.cuts - 1 - held, replication.overrun)
}

/// The first review's N4 of the second round, with the second's N1: the request that
/// dropped frames cause goes when the session reads again, so a held window costs the
/// server no frame while it is held and one when it is let go, and that one is not
/// spaced behind the join's.
#[test]
fn frames_dropped_unread_ask_once_the_session_reads_again() {
    let (held, after, dropped) = a_window_held_ten_minutes(|_| {});
    println!("{held} frames cut while held, {after} after, {dropped} frames dropped");
    assert_eq!((held, after), (0, 1));
    assert_eq!(dropped, u32::try_from(UNREAD).expect("small") + 1);
}

/// The same with the request sent at the drop: each frame cut arrives unread, a hundred
/// and twenty more follow it, and the half asks again, a frame every spacing for as long
/// as the window is held.
#[test]
fn frames_dropped_unread_that_ask_at_the_drop_ask_in_a_loop() {
    let (held, _, dropped) = a_window_held_ten_minutes(|replication| {
        replication.rules.asks_once_read = false;
    });
    println!("{held} frames cut while held, {dropped} frames dropped");
    assert!(held >= 100, "{held} frames cut for a window nobody read");
}

/// A gather that starts over under a held window sends a frame nobody asked for. It is
/// staged, which ends the wait, and dropped with the frames behind it at the bound; the
/// one request still goes when the session reads again.
#[test]
fn a_gathers_frame_under_a_held_window_is_no_reason_to_ask_twice() {
    let (mut replication, executor) = still(2, &[R1]);
    (replication.spacing, replication.unread_cap) = (SPACING, UNREAD);
    run(&mut replication, &executor, 12);
    replication.hold = true;
    run(&mut replication, &executor, 400);
    replication.change(Change::FullGather);
    run(&mut replication, &executor, 400);
    assert_eq!(replication.cuts, 2, "the join's and the gather's");
    replication.hold = false;
    run(&mut replication, &executor, SPACING + 100);
    assert_eq!(replication.cuts, 3);
    replication.assert_converged("a held window and a gather");
}

/// Six entities in the first region, the cap at five, and the second region relevant:
/// the sixth is placed by the first region's document and held unnamed. It moves to the
/// second region, of which the client is told nothing, and then the second region leaves.
/// Whether the client still holds the sixth afterwards.
fn the_sixth_stands(set: impl Fn(&mut Replication)) -> bool {
    let executor = executor(1);
    let mut replication = Replication::new(LayoutConfig::default(), 0, &[R1, R2], 2);
    replication.lag = 1;
    replication.model.cap = 5;
    set(&mut replication);
    for n in 1..=6 {
        let at = i32::try_from(n).expect("small");
        replication
            .world_mut()
            .spawn(key(n), R1, (Position { x: at, y: 0 }, Health(at)))
            .expect("a fresh key");
    }
    run(&mut replication, &executor, 12);
    assert!(replication.model.interest.unnamed.contains(&key(6)));
    assert!(replication.client().world().contains(key(6)), "the document placed it");
    replication.world_mut().move_to_region(key(6), R2).expect("a live entity moves");
    run(&mut replication, &executor, 6);
    assert_eq!(replication.client().world().region_of(key(6)), Some(R1), "told nothing");
    replication.change(Change::Relevant(R2, false));
    run(&mut replication, &executor, 12);
    replication.client().world().contains(key(6))
}

/// Review N3 of the second round. A key held unnamed whose region leaves the client's
/// relevance is given to `ClientInterest::leave`: the tombstone, by key, names the
/// region the server has the entity in, and takes the copy the client holds in another.
#[test]
fn an_unnamed_entity_that_moved_is_taken_back_when_its_region_leaves() {
    assert!(!the_sixth_stands(|_| {}));
}

/// The same with the key dropped from the set, as the sentence the review found had it:
/// the region's unload takes nothing the client holds elsewhere, and the copy stands.
#[test]
fn an_unnamed_key_dropped_when_its_region_leaves_stands_for_good() {
    assert!(the_sixth_stands(|replication| replication.model.drops_unnamed = true));
}

/// The short runs with the cap at five, so that entities are held unnamed through every
/// move, leave and resync of the script; the cap is lifted when the script stops, so
/// that every entity is named and the runs can be compared whole.
fn capped(seeds: Range<u64>, drops: bool) -> Sum {
    let set = move |replication: &mut Replication, seed: u64| {
        replication.model.cap = 5;
        replication.model.drops_unnamed = drops;
        replication.doc_delay = (0, small(seed % 5));
    };
    sweep_then(seeds, Script::SHORT, set, |replication| replication.model.cap = usize::MAX)
}

#[test]
fn the_runs_converge_with_entities_held_unnamed_by_a_cap() {
    let sum = capped(0..200, false);
    assert!(sum.failed.is_empty(), "{sum:#?}");
}

#[test]
fn with_unnamed_keys_dropped_some_capped_run_keeps_a_ghost() {
    let sum = capped(0..200, true);
    let ghosts = sum.failed.iter().filter(|(_, why)| why.contains("missing [], extra [(")).count();
    println!("{ghosts} of 200 runs kept an entity the server had taken away");
    assert!(ghosts > 0, "no run kept a ghost: {sum:#?}");
    assert_eq!(ghosts, sum.failed.len(), "a run failed by something else: {sum:#?}");
}

/// Review N6 of the second round. Two entities in each of four regions and a message
/// that holds six spawns: the join's frame is cut again without the farthest region,
/// which enters afterwards as any region does.
#[test]
fn a_full_frame_too_large_is_cut_again_without_its_farthest_region() {
    let (mut replication, executor) = still(2, &REGIONS);
    replication.frame_cap = 6;
    run(&mut replication, &executor, 24);
    assert_eq!((replication.cuts, replication.too_large), (2, 1));
    let cut: Vec<Vec<RegionId>> =
        replication.cut_regions.iter().map(|cut| cut.iter().copied().collect()).collect();
    assert_eq!(cut, [vec![R1, R2, R3, R4], vec![R1, R2, R3]]);
    assert!(!replication.join_ended);
    assert_eq!(replication.model.relevant.len(), 4, "the region left out entered again");
    replication.assert_converged("a frame cut again");
}

/// The bound. A message that holds the player's own region and no more, and two cuts
/// again allowed: the first leaves out the farthest region, and the second, the last,
/// asks for the player's own region alone, whatever is still wanted. The frame is cut
/// three times, and every region left out enters afterwards.
#[test]
fn the_last_cut_allowed_is_of_the_players_own_region_alone() {
    let (mut replication, executor) = still(2, &REGIONS);
    (replication.frame_cap, replication.max_recuts) = (2, 2);
    run(&mut replication, &executor, 40);
    assert_eq!((replication.cuts, replication.too_large), (3, 2));
    let cut: Vec<Vec<RegionId>> =
        replication.cut_regions.iter().map(|cut| cut.iter().copied().collect()).collect();
    assert_eq!(cut, [vec![R1, R2, R3, R4], vec![R1, R2, R3], vec![R1]]);
    assert!(!replication.join_ended);
    assert_eq!(replication.model.relevant.len(), 4);
    replication.assert_converged("a frame cut down to the player's own region");
}

/// With no bound but the regions, a frame of four regions is cut once for each: the
/// rounds grow with what a client wants.
#[test]
fn without_the_bound_a_frame_is_cut_once_a_region() {
    let (mut replication, executor) = still(2, &REGIONS);
    (replication.frame_cap, replication.max_recuts) = (2, u32::MAX);
    run(&mut replication, &executor, 40);
    assert_eq!((replication.cuts, replication.too_large), (4, 3));
    replication.assert_converged("a frame cut once a region");
}

/// The end. The player's own region alone does not fit: the connection ends, after one
/// cut and as many again as are allowed, and nothing was queued to it.
#[test]
fn a_frame_whose_own_region_does_not_fit_ends_the_connection_at_the_bound() {
    let (mut replication, executor) = still(2, &REGIONS);
    replication.frame_cap = 1;
    run(&mut replication, &executor, 40);
    assert!(replication.join_ended);
    assert_eq!(replication.cuts, 1 + replication.max_recuts);
    assert_eq!(replication.too_large, replication.cuts);
    assert!(replication.frames.is_empty(), "no frame reached the client");
    // Nothing more is cut for a connection that has ended.
    run(&mut replication, &executor, 40);
    assert_eq!(replication.cuts, 1 + replication.max_recuts);
}

/// A full frame is cut again while the script goes on: the regions it asks for wait,
/// through every cut, until the frame is queued, and the runs converge. A message holds
/// four to eight spawns of a population that roams, so in a run or two the player's own
/// region alone outgrows it: that connection ends, as the rule says, and its run has
/// nothing left to compare.
#[test]
fn the_short_runs_converge_with_frames_cut_again() {
    let sum = sweep(SEEDS, Script::SHORT, |replication, seed| {
        replication.frame_cap = 4 + usize::try_from(seed % 5).expect("small");
        replication.doc_delay = (0, small(seed % 6));
    });
    println!("{} frames cut again, {} connections ended of 48", sum.too_large, sum.ended);
    assert!(sum.failed.is_empty(), "{sum:#?}");
    assert!(sum.too_large > 20, "few frames were cut again: {sum:#?}");
    assert!(sum.ended > 0 && sum.ended < 8, "{sum:#?}");
}

// ---- What the third review found without a test, and its sweep ----

/// A request waits out its spacing; a gather starts over; a request follows. The cuts
/// are counted at each step, and the run must converge.
fn a_gather_under_a_request_that_waits(set: impl Fn(&mut Replication)) {
    let (mut replication, executor) = still(2, &[R1]);
    replication.spacing = SPACING;
    set(&mut replication);
    run(&mut replication, &executor, 20);
    replication.change(Change::Resync);
    run(&mut replication, &executor, 30);
    assert_eq!(replication.cuts, 2, "the join's and the one asked for");
    replication.change(Change::Resync);
    run(&mut replication, &executor, 100);
    assert_eq!(replication.cuts, 2, "the second request waits");
    replication.change(Change::FullGather);
    run(&mut replication, &executor, 10);
    assert_eq!(replication.cuts, 3, "the gather's frame does not wait for the spacing");
    run(&mut replication, &executor, SPACING - 110);
    assert_eq!(replication.cuts, 3, "and it answered the request");
    replication.change(Change::Resync);
    run(&mut replication, &executor, 10);
    assert_eq!(replication.cuts, 4, "it did not count for the next");
    replication.assert_converged("a gather under a request that waits");
}

/// Review M8 of the third round, the reviewer's test. A request that waits out the
/// spacing when a gather starts over is answered by the gather's frame, which goes at
/// once and does not count: the next request is spaced from the last frame the client
/// asked for.
#[test]
fn a_gathers_frame_answers_a_request_that_waits_and_does_not_count() {
    a_gather_under_a_request_that_waits(|_| {});
}

/// The same with the gather's frame waiting behind the request it finds.
#[test]
#[should_panic(expected = "the gather's frame does not wait for the spacing")]
fn a_gathers_frame_that_waits_with_a_request_is_late() {
    a_gather_under_a_request_that_waits(|replication| {
        replication.rules.a_gather_answers_at_once = false;
    });
}

/// The same with the gather's frame counted as one the client asked for: the request
/// after it waits out a spacing it does not owe.
#[test]
#[should_panic(expected = "it did not count for the next")]
fn a_gathers_frame_that_counts_delays_the_next_request() {
    a_gather_under_a_request_that_waits(|replication| {
        replication.rules.a_gathers_frame_does_not_count = false;
    });
}

/// A window is held until frames are dropped unread; a gather starts over and its frame
/// is not dropped; the window is let go.
fn a_gathers_frame_read_after_the_drop(set: impl Fn(&mut Replication)) {
    let (mut replication, executor) = still(2, &[R1]);
    (replication.spacing, replication.unread_cap) = (SPACING, UNREAD);
    set(&mut replication);
    run(&mut replication, &executor, 12);
    replication.hold = true;
    run(&mut replication, &executor, 200);
    assert!(replication.overrun > 0);
    replication.change(Change::FullGather);
    run(&mut replication, &executor, 50);
    replication.hold = false;
    run(&mut replication, &executor, SPACING + 100);
    assert_eq!(replication.cuts, 2, "the join's and the gather's");
    replication.assert_converged("a gather's frame read after the drop");
}

/// Review M8 of the third round, the reviewer's test. A gather's frame that a held
/// window has not dropped when it is let go ends the wait: nothing is asked for.
#[test]
fn a_gathers_frame_read_after_the_drop_leaves_nothing_to_ask_for() {
    a_gathers_frame_read_after_the_drop(|_| {});
}

/// The same with the request sent whatever was staged since the drop: a frame more.
#[test]
#[should_panic(expected = "the join's and the gather's")]
fn a_request_owed_whatever_was_staged_costs_a_frame_nobody_needs() {
    a_gathers_frame_read_after_the_drop(|replication| {
        replication.rules.asks_only_if_awaited = false;
    });
}

/// Every kind of change at once, as the third review's volume runs had them: regions
/// that flap, requests, gathers that start over and tables replaced.
const BUSY: Script = Script { flap: 150, resync: 30, regather: 10, assets: 20 };

/// Frames cut again under [`BUSY`], with one to three cuts allowed, a message of five to
/// ten spawns, and every delay and spacing varied by the seed: the third review's sweep
/// of re-cuts, which found two faults of this model and none of the rules. A region the
/// script changed more than once behind a frame cut again entered, left and entered in
/// the tick the frame was queued, which queued two documents of one stamp; the packer
/// decides a region's relevance once a gathered frame. And a connection ended for size
/// while a run settled was compared as if it stood. Of the review's seeds these are 140
/// that hold four which failed by the first fault (1077, 1154, 1188, 1207) and ten round
/// the one that failed by the second (1980).
#[test]
fn the_busy_runs_converge_with_frames_cut_again() {
    let set = |replication: &mut Replication, seed: u64| {
        replication.frame_cap = 5 + usize::try_from(seed % 6).expect("small");
        replication.max_recuts = 1 + small(seed % 3);
        replication.doc_delay = (0, small(seed % 7));
        replication.cut_delay = (0, small(seed % 9));
        replication.spacing = small(seed % 40);
    };
    let first = sweep(1070..1210, BUSY, set);
    let second = sweep(1975..1985, BUSY, set);
    let cut_again = first.too_large + second.too_large;
    println!(
        "{cut_again} frames cut again, {} connections ended of 150",
        first.ended + second.ended
    );
    assert!(first.failed.is_empty() && second.failed.is_empty(), "{first:#?} {second:#?}");
    assert!(cut_again > 60, "the sweep cuts few frames again: {cut_again}");
    assert!(second.ended > 0, "no run of the second range ended: {second:#?}");
}
