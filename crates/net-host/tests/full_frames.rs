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

use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::common;

use common::*;
use lactose_core::{PlayerId, PredictionKey, StableKey, Tick};
use lactose_ecs::{LayoutConfig, RegionId};
use lactose_net_api::{Tombstone, TombstoneCause};
use lactose_net_host::packet::{EntityHandle, PacketSequence};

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
}

/// Runs each seed of `seeds` under `script`, with `set` applied before its first tick.
/// A run fails by an assertion of the model, by a datagram dropped as malformed, or by a
/// client that does not equal the server once the script has stopped.
fn sweep(seeds: Range<u64>, script: Script, set: impl Fn(&mut Replication, u64)) -> Sum {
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
            replication.model.starve = None;
            calm(&mut replication, &executor, next);
            for _ in 0..40 {
                replication.tick(&executor);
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

    let regions = vec![(R1, relevance(R1, &empty_baseline()))];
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
        regions: vec![(R1, relevance(R1, &empty_baseline()))],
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
