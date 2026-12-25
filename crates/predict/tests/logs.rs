//! What the predictor logs at warn: an entry the world refuses, a spawn's component that is
//! not a replicated one and a statement's key that is not a transient unreplicated component
//! each warn once, in the predicted tick that popped its frame, and not again in the replays
//! of that tick, which log a skipped component at debug. Each test installs the process's
//! tracing subscriber, so each needs a process of its own, which nextest gives it; the file is
//! a binary of its own so that no other test shares one.

#![forbid(unsafe_code)]
#![deny(clippy::modulo_arithmetic)]

mod common;

use std::sync::Mutex;

use common::*;
use lactose_core::Tick;
use lactose_ecs::{LayoutConfig, RegionId};
use lactose_input::PlayerInput;
use lactose_net_api::{RegionChange, StagedFrame};
use lactose_reflect::Reflect;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Metadata, Subscriber, span};

/// The level and message of every warn and debug event, in order.
static LOGGED: Mutex<Vec<(Level, String)>> = Mutex::new(Vec::new());

struct Warnings;

struct Message(String);

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn core::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

impl Subscriber for Warnings {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        matches!(*metadata.level(), Level::WARN | Level::DEBUG) && metadata.target() == "predict"
    }
    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }
    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn event(&self, event: &Event<'_>) {
        let mut message = Message(String::new());
        event.record(&mut message);
        LOGGED.lock().expect("the log").push((*event.metadata().level(), message.0));
    }
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}

/// Every message logged at `level`, in order.
fn logged(level: Level) -> Vec<String> {
    let logged = LOGGED.lock().expect("the log");
    logged.iter().filter(|(at, _)| *at == level).map(|(_, message)| message.clone()).collect()
}

fn warned() -> Vec<String> {
    logged(Level::WARN)
}

/// Every message logged at debug for a skipped component.
fn skipped_in_replays() -> Vec<String> {
    logged(Level::DEBUG).into_iter().filter(|message| message.contains("skipped")).collect()
}

#[test]
fn a_refused_proxy_move_warns_once_however_often_its_tick_is_replayed() {
    tracing::subscriber::set_global_default(Warnings).expect("the only subscriber");
    let mut rig = Rig::joined();
    rig.step_to(20, walking);
    // The proxy moved for 17 into a region no step loads, popped at 21.
    let mut frame = StagedFrame::new(Tick(17));
    frame.moves.insert(proxy(), RegionId(5));
    rig.push(frame);
    rig.step(walking(0));
    let _ = rig.reconcile();
    assert_eq!(warned().len(), 1, "{:?}", warned());
    // Three rollbacks, from 18, 19 and 20, each replaying 21.
    for (tick, x) in [(18, 3000), (19, -3000), (20, 3000)] {
        let mut frame = StagedFrame::new(Tick(tick));
        exact(&mut frame, me(), &at(x, 0));
        rig.push(frame);
        rig.step(walking(0));
        let reconciled = rig.reconcile();
        assert_eq!(summaries(&reconciled).first().map(|s| s.0), Some(Tick(tick)));
    }
    let warned = warned();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("a move refused"), "{warned:?}");
}

/// A full frame's claimed spawn and a delta frame's proxy spawn carrying a derived and an
/// unreplicated transient component as values (`tests/hook.rs` holds that the row has
/// neither): each skipped component warns once in the predicted tick, and a rollback that
/// replays the delta frame's tick logs them at debug.
#[test]
fn a_spawn_writes_replicated_components_alone() {
    tracing::subscriber::set_global_default(Warnings).expect("the only subscriber");
    let extra = || [data(Trail { x: 999, updates: 77 }), data(Stance(5))];
    let mut rig = Rig::new(simulation(LayoutConfig::default(), None), 1);
    let mut frame = join_frame(JOIN);
    let cart_spawn = frame.spawns.get_mut(&net(2)).expect("the cart");
    cart_spawn.components.extend(extra());
    cart_spawn.components.sort_by_key(|data| data.component);
    rig.push(frame);
    rig.step(PlayerInput::IDLE);
    rig.reconcile();
    assert_eq!(warned().len(), 2, "{:?}", warned());
    // A delta frame for 14, popped at 19.
    rig.step_to(18, walking);
    let mut frame = StagedFrame::new(Tick(14));
    let mut components = vec![data(at(1, 1)), data(Health(2))];
    components.extend(extra());
    // `remote` sorts them.
    frame.spawns.insert(net(5), remote(REGION, 3, components));
    rig.push(frame);
    rig.step(walking(19));
    assert!(rig.reconcile().corrections.is_empty());
    let warned = warned();
    assert_eq!(warned.len(), 4, "{warned:?}");
    assert!(warned.iter().all(|message| message.contains("not a registered replicated")));
    assert_eq!(skipped_in_replays(), Vec::<String>::new());

    // A correction at 15 replays 19, whose hook popped the delta frame.
    let mut frame = StagedFrame::new(Tick(15));
    exact(&mut frame, me(), &at(3000, 0));
    rig.push(frame);
    rig.step(walking(20));
    assert_eq!(summaries(&rig.reconcile())[0].0, Tick(15));
    assert_eq!(self::warned().len(), 4);
    assert_eq!(skipped_in_replays().len(), 2, "{:?}", skipped_in_replays());
}

/// Two facts of a region the step that pops them does not hold: a move into one no slot ever
/// held, and the rows of an entity whose region their own slot held, which was loaded again
/// after it and is gone. Each warns once, in words that are true of it.
#[test]
fn rows_of_a_region_loaded_again_and_gone_warn_that_it_is_gone() {
    tracing::subscriber::set_global_default(Warnings).expect("the only subscriber");
    let mut rig = Rig::joined();
    rig.step_to(17, walking);
    // The cart moves into the other region at 16, which the client loads again at 19 and
    // loses at 20.
    let mut frame = StagedFrame::new(Tick(16));
    frame.moves.insert(cart(), OTHER_REGION);
    rig.push(frame);
    rig.step(walking(18));
    rig.reconcile();
    step_regions(&mut rig, walking(19), &[OTHER_REGION], &[OTHER_REGION]);
    step_regions(&mut rig, walking(20), &[OTHER_REGION], &[]);
    assert_eq!(warned(), Vec::<String>::new());
    let mut frame = StagedFrame::new(Tick(17));
    exact(&mut frame, cart(), &at(50, 0));
    exact(&mut frame, cart(), &Health(10));
    frame.moves.insert(me(), RegionId(5));
    rig.push(frame);
    rig.step(walking(21));
    rig.reconcile();
    let warned = warned();
    let words = ["neither its slot nor the popped tick holds", "gone by the popped tick"];
    assert_eq!(warned.len(), words.len(), "{warned:?}");
    for (message, words) in warned.iter().zip(words) {
        assert!(message.contains(words), "{message}");
    }
    assert!(!rig.world().contains(cart()));
}

/// A statement of the claimed cart naming a persistent and a replicated component beside a
/// transient unreplicated one: each of the two warns once, and the stated one is applied
/// (`tests/corrections.rs` holds that the other two are not).
#[test]
fn a_statement_key_that_is_not_a_transient_unreplicated_component_warns() {
    tracing::subscriber::set_global_default(Warnings).expect("the only subscriber");
    let mut rig = Rig::joined();
    rig.step_to(20, walking);
    let mut frame = StagedFrame::new(Tick(16));
    exact(&mut frame, cart(), &at(50, 0));
    exact(&mut frame, cart(), &Health(3));
    frame.transient.insert(cart(), [Health::KEY, Aim::KEY, Stance::KEY].into());
    rig.push(frame);
    rig.step(walking(21));
    assert_eq!(rig.reconcile().corrections.len(), 1);
    assert!(rig.world().get::<Stance>(cart()).is_some());
    let warned = warned();
    assert_eq!(warned.len(), 2, "{warned:?}");
    assert!(warned.iter().all(|message| message.contains("a statement names a key")));
}

/// One step pops a claim of the proxy into a region a later frame of the step takes out, and
/// an exact row of it between the two. The row meets an entity that is not claimed, because
/// the claim was left out: no defect, and no warning. The frame that takes the region out
/// claims the entity where it stands, and the next releases it, so an exact row after that is
/// a defect again.
#[test]
fn an_exact_row_behind_a_claim_the_step_left_out_does_not_warn() {
    tracing::subscriber::set_global_default(Warnings).expect("the only subscriber");
    let other = RegionId(5);
    let mut rig = Rig::joined();
    rig.step_to(20, walking);
    let whole = || vec![data(at(-50, 0))];
    let mut claim = StagedFrame::new(Tick(14));
    claim.spawns.insert(net(3), claimed(other, whole()));
    let mut row = StagedFrame::new(Tick(15));
    exact(&mut row, proxy(), &at(-49, 0));
    let mut leave = StagedFrame::new(Tick(16));
    leave.regions.insert(other, RegionChange::Irrelevant);
    leave.spawns.insert(net(3), claimed(REGION, whole()));
    let mut release = StagedFrame::new(Tick(17));
    release.spawns.insert(net(3), remote(REGION, 0, whole()));
    for frame in [claim, row, leave, release] {
        rig.push(frame);
    }
    rig.step(walking(21));
    assert_eq!(warned(), Vec::<String>::new());
    rig.reconcile();

    // The same again, with an exact row behind the release.
    let mut frames = Vec::new();
    let mut claim = StagedFrame::new(Tick(18));
    claim.spawns.insert(net(3), claimed(other, whole()));
    frames.push(claim);
    let mut leave = StagedFrame::new(Tick(19));
    leave.regions.insert(other, RegionChange::Irrelevant);
    leave.spawns.insert(net(3), claimed(REGION, whole()));
    frames.push(leave);
    let mut release = StagedFrame::new(Tick(20));
    release.spawns.insert(net(3), remote(REGION, 0, whole()));
    frames.push(release);
    let mut defect = StagedFrame::new(Tick(21));
    exact(&mut defect, proxy(), &at(-48, 0));
    frames.push(defect);
    for frame in frames {
        rig.push(frame);
    }
    rig.step(walking(22));
    let warned = warned();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("an exact row of an unclaimed entity"), "{warned:?}");
}
