//! README, "Streaming", *Determinism*, *What the wait makes of its polls*, recorded under
//! SOUR: two `Lockstep` sessions over one cooked world, whose store's answers are gated to
//! end in opposite orders, run the same frames and hash equal at every tick.
//!
//! Each session builds its server with `build_server` on a store of [`content_naming`]'s
//! cook, both regions pinned: A's set is its own, B's names both [`bad`] assets as well. In
//! the first wait one region's answers are held back until the other region's set has
//! answered: A's behind B's in one session, B's behind A's in the other. In both, B's hold
//! fails twice, and the lower failure ends inside the look that names the higher (C15's
//! gate). Each step is driven as `Headless::step` drives one, under `Executor::block_on` on
//! the test's thread, through a future that counts the step's polls and opens the gates
//! between two of them.

use std::future::Future;
use std::num::NonZeroU32;
use std::pin::Pin;
use std::task::{Context, Poll};

use lactose_app::{Game, Server, Start, WorldConfig, build_server};
use lactose_ecs::LayoutConfig;
use lactose_sim::harness::{ChunkCapacity, layout_mode};
use lactose_sim::{RegionAtlas, RegionControl};

use crate::headless::{applied_layout, chaos, protocol_error};
use crate::protocol::{Capacity, Layout, RunConfig, Session};

use super::*;

static RECORDED: Game = Game { name: "recorded", crates: &[], order: None, sessions: None };

/// The ticks each session records.
const TICKS: u32 = 8;

/// A step, polled after `between` has run, its polls counted.
pub(super) struct Driven<'a, F> {
    pub(super) step: F,
    pub(super) between: &'a mut dyn FnMut(),
    pub(super) polls: u32,
}

impl<F: Future + Unpin> Future for Driven<'_, F> {
    type Output = (F::Output, u32);

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = &mut *self;
        this.polls += 1;
        (this.between)();
        match Pin::new(&mut this.step).poll(cx) {
            Poll::Ready(output) => Poll::Ready((output, this.polls)),
            Poll::Pending => Poll::Pending,
        }
    }
}

/// What one session recorded and what its waits did.
struct Recorded {
    /// The hash after each tick.
    hashes: Vec<(Tick, u64)>,
    /// Each step's polls, and the polls of the driver its wait made.
    polls: Vec<(u32, u64)>,
    /// The region whose set answered first.
    first: RegionId,
    /// What the look that names the higher failure answered.
    answered: Option<AssetFailure>,
    /// The asset failures each step stamped.
    failures: Vec<Vec<AssetId>>,
    /// What each step's wait reported.
    refusals: Vec<Vec<StreamRefusal>>,
    loaded: Vec<RegionId>,
}

/// The executor and the chunk layout of a session under the runner's configuration.
pub(super) fn configured(runner: &Session) -> (Executor, LayoutConfig) {
    let config = *runner.config();
    let layout = match config.layout {
        Layout::Production => layout_mode(ChunkCapacity::Production, 0),
        Layout::Perturbed { capacity: Capacity::Rows(n), seed } => {
            layout_mode(ChunkCapacity::Rows(n), seed)
        }
        Layout::Perturbed { capacity: Capacity::Bytes(n), seed } => {
            layout_mode(ChunkCapacity::Bytes(n), seed)
        }
    };
    let workers = Workers {
        frame_workers: config.workers.map(NonZeroU32::get),
        chaos: config.chaos_seed.map(chaos),
        ..Workers::default()
    };
    (start_executor(workers).unwrap(), layout.unwrap())
}

/// The configuration a session under `runner` applied, for its recorder.
pub(super) fn applied(runner: &Session, executor: &Executor, server: &Server) -> RunConfig {
    RunConfig {
        workers: runner
            .config()
            .workers
            .map(|_| NonZeroU32::new(executor.frame_worker_count()).expect("at least one worker")),
        layout: applied_layout(server.simulation().world().layout()).unwrap(),
        chaos_seed: executor.chaos_config().map(|chaos| chaos.seed),
    }
}

/// One session of [`TICKS`] steps under the runner's configuration, recorded as `name`, with
/// `last`'s answers held back in the first wait until the other region's set has answered.
fn session(runner: &Session, name: &str, last: RegionId) -> Recorded {
    let (executor, layout) = configured(runner);
    let content = content_naming(&[A, B], &[(B, bad(1)), (B, bad(2))]);
    let atlas = RegionAtlas::from_layout(&content.cooked.layout).unwrap();
    let regions = RegionControl::Anchored { atlas, pinned: BTreeSet::from([A, B]) };
    let mut world = WorldConfig { layout, regions, ..WorldConfig::headless() };
    world.stream.pace = StreamPace::Lockstep;
    let mut server =
        build_server(&executor, &RECORDED, world, Start::Fresh, content.cooked.clone()).unwrap();
    let applied = applied(runner, &executor, &server);
    let mut recorder = runner.recorder(name, &applied).map_err(protocol_error).unwrap();

    let closed = content.faults.close();
    content.gate.answer_before_amendment(&content.faults);
    if last == A {
        content.gate.close(asset_of(A));
    }
    let first = if last == A { B } else { A };
    let [_, higher] = bad_tags();
    let answered =
        |region| content.gate.returned().iter().any(|set| set.contains(asset_of(region)));
    // B's answers end with the higher failure and, inside the look that names it, the
    // lower; A's with its gate. The one that ends first is let go at once.
    let mut stage = 0;
    let mut between = || match stage {
        0 => {
            if first == B {
                content.faults.open(higher);
            }
            stage = 1;
        }
        1 if answered(first) => {
            if first == B {
                content.gate.open(asset_of(A));
            } else {
                content.faults.open(higher);
            }
            stage = 2;
        }
        _ => {}
    };

    let mut recorded = Recorded {
        hashes: Vec::new(),
        polls: Vec::new(),
        first,
        answered: None,
        failures: Vec::new(),
        refusals: Vec::new(),
        loaded: Vec::new(),
    };
    for _ in 0..TICKS {
        let generations = content.gate.state().generations;
        let step = server.step(&executor, TickInput::default());
        let (stepped, polls) = executor.block_on(Driven { step, between: &mut between, polls: 0 });
        let (stepped, output) = stepped.map_err(Box::new).expect("the step");
        server = stepped;
        let hash = server.hash().unwrap();
        recorder.record(server.tick().0, hash).map_err(protocol_error).unwrap();
        recorded.hashes.push((server.tick(), hash));
        recorded.polls.push((polls, content.gate.state().generations - generations));
        let failures = output.failures.assets.iter().map(|event| event.failure.id).collect();
        recorded.failures.push(failures);
        recorded.refusals.push(output.refusals);
    }
    let order = content.gate.returned();
    let set_of = |set: &AssetSet| [A, B].into_iter().find(|&region| set.contains(asset_of(region)));
    recorded.first = order.iter().find_map(set_of).expect("a region's set answered");
    recorded.answered = content.gate.answered_before_amendment();
    recorded.loaded = server.simulation().world().regions().collect();
    server.shutdown();
    if let Some(log) = executor.execution_log() {
        runner.write_execution_log(name, log.as_bytes()).map_err(protocol_error).unwrap();
    }
    drop(closed);
    executor.shutdown();
    recorded
}

/// The two sessions hash equal at every tick, though the store answered them in opposite
/// orders. The lifecycle asks for both regions in the first step, so the second step's wait
/// is the one that loads them: in each session it took more than one poll of the driver,
/// counted by the gate's generation reads, and the lower of B's two failures ended inside
/// the look that named the higher, the lower's being the one failure stamped.
#[test]
fn two_lockstep_sessions_whose_store_answers_in_opposite_orders_hash_equal() {
    let runner = Session::from_env().map_err(protocol_error).unwrap();
    let name = "lactose_app::stream::recorded::\
                two_lockstep_sessions_whose_store_answers_in_opposite_orders_hash_equal";
    let a_last = session(&runner, &format!("{name}::a_last"), A);
    let b_last = session(&runner, &format!("{name}::b_last"), B);
    assert_eq!((a_last.first, b_last.first), (B, A), "the sets answered in opposite orders");
    let [lower, higher] = bad_tags();
    for recorded in [&a_last, &b_last] {
        let (_, driver_polls) = recorded.polls[1];
        assert!(driver_polls > 1, "the loading wait polled the driver {driver_polls} times");
        let answered = recorded.answered.map(|failure| failure.id);
        assert_eq!(answered, Some(bad(higher)), "the look the lower failure ended inside");
        let stamped = [vec![], vec![bad(lower)]];
        assert_eq!(recorded.failures[..2], stamped, "the second look's answer, once");
        assert!(recorded.failures[2..].iter().all(Vec::is_empty));
        let refused = StreamRefusal::Load { region: B, kind: ErrorKind::InvalidData };
        assert_eq!(recorded.refusals[..2], [vec![], vec![refused]]);
        assert!(recorded.refusals[2..].iter().all(Vec::is_empty));
        assert_eq!(recorded.loaded, [A]);
    }
    assert_eq!(a_last.refusals, b_last.refusals);
    assert_eq!(a_last.failures, b_last.failures);
    assert_eq!(a_last.hashes, b_last.hashes, "the frames do not follow the order loads ended in");
}
