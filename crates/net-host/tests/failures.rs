//! What becomes of a failure the server stamped, over the model packer, the model receiver
//! and a real client world (`README.md`, "Handles and packets"; `crates/net-api/README.md`,
//! `StagedFrame::failures`): it enters the client's world once, in the step that pops the
//! first frame staged at or after its tick once it has arrived, under the server's tick
//! whenever that is, and a full frame subsumes what was stamped at or before its own.

use crate::common;

use common::*;
use lactose_asset_api::{AssetFailure, AssetId};
use lactose_core::{ErrorKind, Tick};
use lactose_ecs::{Executor, RegionId};
use lactose_sim::AssetFailureEvent;

const R1: RegionId = REGIONS[0];

fn failure(asset: u64) -> AssetFailure {
    AssetFailure { id: AssetId::from_bits(asset), version: None, kind: ErrorKind::NotFound }
}

fn joined() -> (Replication, Executor) {
    settled(&[(1, R1)], &[R1])
}

/// Stamps the failure of `asset` in the server's next tick, which it returns.
fn stamp(replication: &mut Replication, executor: &Executor, asset: u64) -> Tick {
    replication.change(Change::Failure(failure(asset)));
    replication.tick(executor);
    Tick(replication.now())
}

/// Each failure a frame handed to `app` carried, with that frame's tick.
fn carried(replication: &Replication) -> Vec<(Tick, AssetFailureEvent)> {
    let of = |frame: &std::sync::Arc<lactose_net_api::StagedFrame>| {
        let tick = frame.tick;
        frame.failures.iter().map(move |event| (tick, event.clone())).collect::<Vec<_>>()
    };
    replication.frames.iter().flat_map(of).collect()
}

fn ticks(replication: &mut Replication, executor: &Executor, n: u32) {
    for _ in 0..n {
        replication.tick(executor);
    }
}

#[test]
fn a_failure_enters_at_its_tick_and_a_late_one_with_the_next_frame_under_the_servers() {
    let (mut replication, executor) = joined();
    let prompt = stamp(&mut replication, &executor, 1);
    ticks(&mut replication, &executor, 4);
    let event = AssetFailureEvent { tick: prompt, failure: failure(1) };
    assert_eq!(carried(&replication), [(prompt, event.clone())], "the frame of its tick");
    assert_eq!(replication.app.failures, [(prompt.0, event)], "the step of its tick");

    // The message takes six ticks and the datagrams behind it one: five frames for later
    // ticks are staged before it arrives.
    replication.link = LinkConfig { min_delay: 6, max_delay: 6, ..LinkConfig::PERFECT };
    let stamped = stamp(&mut replication, &executor, 2);
    replication.link = LinkConfig::PERFECT;
    ticks(&mut replication, &executor, 10);
    let late = carried(&replication).split_off(1);
    let event = AssetFailureEvent { tick: stamped, failure: failure(2) };
    let [(frame, held)] = late.as_slice() else { panic!("carried once: {late:?}") };
    assert_eq!(*held, event, "under the server's tick");
    assert_eq!(frame.0, stamped.0 + 5, "with the first frame staged once it had arrived");
    assert_eq!(replication.app.failures[1..], [(frame.0, event)]);
}

/// A failure still pending when a full frame at or after its tick arrives is dropped, and
/// one stamped while the frame waits for its documents is carried behind it if it is newer
/// than the cut, and not at all if it is not.
#[test]
fn a_full_frame_subsumes_the_failures_stamped_at_or_before_its_tick() {
    let (mut replication, executor) = joined();
    // The client awaits a full frame, so no datagram is staged that would take the first
    // failure; the frame's document reaches the packer three ticks after its cut.
    replication.doc_delay = (3, 3);
    replication.change(Change::Resync);
    let before = stamp(&mut replication, &executor, 1);
    let mut stamped = vec![before];
    for asset in 2..=5 {
        stamped.push(stamp(&mut replication, &executor, asset));
    }
    ticks(&mut replication, &executor, 10);

    let full =
        replication.frames.iter().rfind(|frame| frame.full).expect("the one asked for").clone();
    assert!(full.failures.is_empty(), "a full frame carries none");
    let (old, new): (Vec<Tick>, Vec<Tick>) = stamped.iter().partition(|tick| **tick <= full.tick);
    assert!(old.len() >= 2 && !new.is_empty(), "stamped on both sides of {:?}", full.tick);
    assert!(old.contains(&full.tick), "one of them at the cut's own tick");
    let seen: Vec<Tick> = carried(&replication).iter().map(|(_, event)| event.tick).collect();
    assert_eq!(seen, new, "what is newer than the frame, in the order stamped");
    let entered: Vec<Tick> = replication.app.failures.iter().map(|(_, event)| event.tick).collect();
    assert_eq!(entered, new);
}
