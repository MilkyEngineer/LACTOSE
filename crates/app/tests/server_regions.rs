//! What the regions of a world cost a server with thirty-two players in it (the milestone 4
//! plan's `server-regions`, decision 5.10): the headless binary's world over `field-500k`,
//! walked for ten minutes by the scripted players of `routes`, with no network, no device and
//! no extract. `cargo xtask measure server-regions` runs [`cost_of_a_servers_regions`], in
//! release, and writes the result file from the lines that start `measure: `; it asserts on
//! counts and prints its timings and its bytes, never asserting one. `docs/results/README.md`
//! lists what each line is. It takes the foreground task role first, which a server's binary
//! holds.
//!
//! The world is an `Anchored` server of `game-sim`'s sketch with nothing pinned, under
//! [`StreamBudget::THIRTY_TWO_ANCHORS`] and the store under `Budgets::STREAMED`, stepped from a
//! task on a frame worker as the headless binary's is. Its streaming is `StreamPace::Free`, so
//! no hash of it is recorded: the systems it steps are recorded by `headless` in `integration`.
//!
//! A binary of its own ([test_targets] in tools/xtask/ci-policy.toml): it installs the
//! allocator that counts bytes by tag. Its tests beside the measurement hold the script to what
//! it claims and the budgets to the script's short form, over a grid of empty regions.

#![forbid(unsafe_code)]

#[path = "measured.rs"]
mod measured;
#[path = "server_regions/routes.rs"]
mod routes;
#[path = "server_regions/session.rs"]
mod session;

use std::collections::BTreeMap;
use std::time::Duration;

use lactose_app::{
    CrateRegistration, Game, HostProbe, StreamBudget, StreamRefusal, TICK_PERIOD, Workers,
    simulation_loaders, start_executor,
};
use lactose_asset::RegionBaseline;
use lactose_asset_api::{AssetId, AssetSet, Budgets, CookedAsset};
use lactose_bundle::{Baseline, LayoutEntry, RegionLayout};
use lactose_core::{AllocTag, TaggedAlloc};
use lactose_scene_gen::Field;
use lactose_sim::{RegionCell, TickInput};
use lactose_task::{Executor, WorkerClass, take_foreground_task_role};

use measured::{Mounted, figure, measured_workers, mounted, short};
use routes::{CELLS, PLAYERS, Part, Routes, SEED, TICKS};
use session::{Live, Pace, Session, Step};

/// The process's allocator, which counts live bytes by tag (D150).
#[global_allocator]
static ALLOCATOR: TaggedAlloc = TaggedAlloc::system();

/// The driver's probe, as the headless binary's.
fn live_bytes(tag: AllocTag) -> u64 {
    ALLOCATOR.stats(tag).live_bytes as u64
}

/// `game-sim`'s registration, as the headless binary holds it.
static GAME_SIM: CrateRegistration = CrateRegistration {
    name: "game-sim",
    types: game_sim::register_types,
    setup: None,
    systems: game_sim::register_systems,
    migrations: None,
};

static GAME: Game =
    Game { name: "sketch", crates: &[GAME_SIM], order: None, sessions: Some(game_sim::sessions) };

// ---- The figures ----

fn micros(span: Duration) -> String {
    format!("{:.1}", span.as_secs_f64() * 1e6)
}

/// The nearest rank of `per_cent` in `sorted`.
fn rank<T: Copy>(sorted: &[T], per_cent: usize) -> T {
    sorted[(sorted.len() * per_cent).div_ceil(100).max(1) - 1]
}

fn median(spans: impl Iterator<Item = Duration>) -> Option<Duration> {
    let mut sorted: Vec<_> = spans.collect();
    sorted.sort_unstable();
    (!sorted.is_empty()).then(|| rank(&sorted, 50))
}

/// Prints how many `steps` there are, the regions loaded as the middle one began, and their
/// [`spread`]: over all, over those that began and ended on a performance core, and over the
/// rest.
fn steps(name: &str, steps: &[Step]) {
    spread(name, steps);
    let mut loaded: Vec<_> = steps.iter().map(|step| step.loaded).collect();
    loaded.sort_unstable();
    if !loaded.is_empty() {
        figure(&format!("{name}.regions_loaded"), rank(&loaded, 50));
    }
    let (performance, rest): (Vec<Step>, Vec<Step>) =
        steps.iter().partition(|step| step.performance);
    spread(&format!("{name}.performance"), &performance);
    spread(&format!("{name}.rest"), &rest);
}

/// Prints how many `steps` there are, their median, P99 and worst, and the median of the
/// clock's chain read beside them (`session`'s `multiplies`).
fn spread(name: &str, steps: &[Step]) {
    let mut sorted: Vec<_> = steps.iter().map(|step| step.took).collect();
    sorted.sort_unstable();
    figure(&format!("{name}.count"), sorted.len());
    if sorted.is_empty() {
        return;
    }
    figure(&format!("{name}.median_us"), micros(rank(&sorted, 50)));
    figure(&format!("{name}.p99_us"), micros(rank(&sorted, 99)));
    figure(&format!("{name}.worst_us"), micros(rank(&sorted, 100)));
    if let Some(clock) = median(steps.iter().filter_map(|step| step.clock)) {
        figure(&format!("{name}.clock_us"), micros(clock));
    }
}

/// Prints the bytes of each tag that has any.
fn by_tag(name: &str, live: Live) {
    for (tag, bytes) in AllocTag::ALL.iter().zip(live) {
        if bytes > 0 {
            figure(&format!("{name}.{tag:?}_bytes"), bytes);
        }
    }
}

/// Prints the bytes of each tag that has any, all read at one moment, and their sum.
fn bytes(name: &str, live: Live) {
    by_tag(name, live);
    figure(&format!("{name}.every_tag_bytes"), live.iter().sum::<u64>());
}

fn quiet(step: &&Step) -> bool {
    step.entered == 0 && step.left == 0
}

// ---- The worlds ----

/// The cells of the script's grid, and `more` in the column past its east edge.
fn cells(more: i32) -> Vec<RegionCell> {
    let side = -CELLS / 2..CELLS / 2;
    let grid = side.clone().flat_map(|y| side.clone().map(move |x| RegionCell { x, y }));
    grid.chain((0..more).map(|y| RegionCell { x: CELLS / 2, y })).collect()
}

/// A region of no rows and no asset at each of `cells`.
fn empty_regions(cells: &[RegionCell]) -> Vec<(AssetId, CookedAsset)> {
    let baseline = Baseline::from_rows(AssetSet::new(), [], []).unwrap();
    let entry = |(cell, region): (&RegionCell, u64)| LayoutEntry {
        region,
        x: cell.x,
        y: cell.y,
        seed: region,
        baseline: baseline.content_hash(),
    };
    let layout = RegionLayout::from_entries(cells.iter().zip(1..).map(entry)).unwrap();
    vec![RegionBaseline::cook(&baseline), layout.cook()]
}

/// How a run is walked.
#[derive(Clone, Copy)]
struct Form {
    /// The ticks of the routes.
    ticks: u32,
    /// The steps with nothing asked read at each resident set that is.
    idle: u32,
    /// The rounds of each walk that lets six regions go at a border.
    rounds: u32,
    /// The times one player joins and leaves alone.
    alone: u32,
    /// What stands between two steps.
    pace: Pace,
}

impl Form {
    /// The paces a step is read at, each with what it adds to a figure's name: the run's own,
    /// and one that keeps the core turning.
    fn paces(self) -> [(&'static str, Pace); 2] {
        let busy = if self.pace == Pace::Ticks { Pace::BusyTicks } else { self.pace };
        [("", self.pace), (".on_a_busy_core", busy)]
    }
}

/// The record's form.
const WHOLE: Form = Form { ticks: TICKS, idle: 120, rounds: 20, alone: 20, pace: Pace::Ticks };
/// `--short`'s: the same routes in half a minute.
const SHORT: Form = Form { ticks: TICKS / 20, idle: 20, rounds: 2, alone: 2, pace: Pace::Ticks };

/// Runs `body` as the headless binary runs its timer root: a task on a frame worker.
fn on_a_frame_worker<T: Send + 'static>(
    executor: &Executor,
    body: impl Future<Output = T> + Send + 'static,
) -> T {
    executor.block_on(executor.spawn(WorkerClass::FrameCritical, body)).unwrap()
}

/// What the routes' steps read, with room for all of them before the server is built, so
/// that no byte the measurement keeps is counted as the server's.
struct Log {
    steps: Vec<(Part, Step)>,
    /// The loads the store had started and cancelled after each.
    loads: Vec<(u64, u64)>,
}

impl Log {
    fn with_room(ticks: u32) -> Self {
        let ticks = ticks as usize;
        Self { steps: Vec::with_capacity(ticks), loads: Vec::with_capacity(ticks) }
    }
}

/// The ten minutes, and what stands before and after them. Prints every figure but decision
/// 5.10's, and returns the session's refusals, which it leaves to its caller.
async fn walked(mut session: Session, form: Form, mut log: Log) -> Vec<StreamRefusal> {
    let routes = Routes::new(SEED, form.ticks);
    let whole = session.atlas.len();
    let players = || 0..PLAYERS;

    // Nobody in it: what the server is without a region.
    quiet_steps(&mut session, "no_region", form).await;
    let bare = session.over_floor();
    bytes("no_region", bare);

    // Every player joins in one tick, at home, and the whole grid is asked for.
    let home = |player| (player, routes.place(player, 0).cell());
    let opening = session.settle(session.joins(players().map(home))).await;
    assert_eq!(session.loaded().len(), whole, "the players' homes ask for the whole grid");
    let joined = session.tally.take();
    figure("opening.steps_to_rest", opening.len());
    figure("opening.regions_wanted_most", joined.wanted_most);
    waits("opening", &joined.waits);
    entering("opening", &opening);

    // What the regions of a full grid hold, and each step over them.
    let rows = session.move_every_row();
    quiet_steps(&mut session, "resident", form).await;
    let full = session.over_floor();
    figure("resident.regions", whole);
    figure("resident.rows", rows);
    figure("resident.rows_a_region", rows / whole);
    bytes("resident", full);
    for (tag, (full, bare)) in AllocTag::ALL.iter().zip(full.into_iter().zip(bare)) {
        if full > bare {
            figure(&format!("resident.{tag:?}_bytes_a_region"), (full - bare) / whole as u64);
        }
    }
    let content = session.store();
    figure("resident.store_bytes", content.resident_bytes);

    // The routes.
    let before = (session.store(), session.server().stream());
    for tick in 0..routes.ticks() {
        let cells: Vec<_> = players().map(|player| routes.place(player, tick).cell()).collect();
        session.walk(&cells);
        log.steps.push((routes.part(tick), session.step(TickInput::default()).await));
        let stats = session.store();
        log.loads.push((stats.started, stats.cancelled));
    }
    let after = (session.store(), session.server().stream());
    let tally = session.tally.take();
    session.settle(TickInput::default()).await;
    let cells: Vec<_> =
        players().map(|player| routes.place(player, routes.ticks()).cell()).collect();
    session.walk(&cells);
    session.settle(TickInput::default()).await;
    assert_eq!(session.loaded().len(), whole, "home again, with the whole grid");
    session.idle(form.idle).await;
    let again = session.over_floor();
    session.tally.take();

    routes_steps(&log.steps, form.ticks);
    figure("routes.regions_loaded_or_wanted_most", tally.loaded_or_wanted_most);
    figure("routes.regions_wanted_most", tally.wanted_most);
    figure("routes.resident_peak", after.1.resident_peak);
    waits("routes", &tally.waits);
    waits("routes.late", &tally.late);
    waits("routes.leaving", &tally.leaving);
    figure("routes.regions_leaving_most", tally.leaving_most);
    figure("routes.regions_withdrawn", tally.withdrawn);
    figure("routes.regions_withdrawn_late", tally.withdrawn_late);
    figure("routes.player_steps_stood_still", tally.stood);

    let started = after.0.started - before.0.started;
    let cancelled = after.0.cancelled - before.0.cancelled;
    let seconds = f64::from(form.ticks) * TICK_PERIOD.as_secs_f64();
    figure("loads.started", started);
    figure("loads.cancelled", cancelled);
    figure("loads.started_a_second", format!("{:.2}", started as f64 / seconds));
    figure("loads.cancelled_a_second", format!("{:.2}", cancelled as f64 / seconds));
    let second = |of: fn(&(u64, u64)) -> u64| {
        log.loads.windows(61).map(|w| of(&w[60]) - of(&w[0])).max().unwrap_or(0)
    };
    figure("loads.started_most_in_a_second", second(|load| load.0));
    figure("loads.cancelled_most_in_a_second", second(|load| load.1));
    figure("loads.left_running_most", after.0.left_running_peak);
    figure("loads.in_flight_bytes_most", after.0.in_flight_peak);
    figure("loads.charged_bytes_most", after.0.charged_peak);

    // The same regions as before the routes, so what is more is no resident region's.
    bytes("after_the_routes", again);
    for (tag, (after, before)) in AllocTag::ALL.iter().zip(again.into_iter().zip(full)) {
        if after != before {
            figure(
                &format!("after_the_routes.{tag:?}_bytes_more"),
                i128::from(after) - i128::from(before),
            );
        }
    }

    // One player leaves at a time, and then every player at once, as from a server that loses
    // its network: a tick for each region, however many leave.
    for (suffix, pace) in form.paces() {
        session.pace = pace;
        if session.loaded().is_empty() {
            let joined = session.settle(session.joins(players().map(home))).await;
            entering(&format!("opening{suffix}"), &joined);
        }
        // The share is of the starts, and a leave starts none.
        let share = std::mem::replace(&mut session.share, [0; AllocTag::COUNT]);
        let mut leaving = Vec::new();
        for player in players() {
            leaving.extend(session.settle(Session::leaves(std::iter::once(player))).await);
        }
        let left = std::mem::replace(&mut session.share, share);
        assert_eq!(left, [0; AllocTag::COUNT], "a share read where no load starts");
        letting_go(&format!("leaving{suffix}"), &leaving);
        assert_eq!(session.loaded().len(), 0, "nobody is left to hold a region");
        if suffix.is_empty() {
            session.idle(form.idle).await;
            bytes("everyone_gone", session.over_floor());
            figure("everyone_gone.store_bytes", session.store().resident_bytes);
            let (regions, kept) = session.kept();
            figure("everyone_gone.regions_kept_as_records", regions);
            figure("everyone_gone.records_bytes", kept);
        }
        session.settle(session.joins(players().map(home))).await;
        let gone = session.settle(Session::leaves(players())).await;
        assert!(gone[..whole].iter().all(|step| step.left == 1), "one in each of {whole} ticks");
        letting_go(&format!("everyone_at_once{suffix}"), &gone);
    }

    // One player alone, who joins and leaves: a ring of twenty-five.
    for (suffix, pace) in form.paces() {
        session.pace = pace;
        let mut ring = Vec::new();
        for _ in 0..form.alone {
            let centre = RegionCell { x: 0, y: 0 };
            session.settle(session.joins(std::iter::once((0, centre)))).await;
            session.idle(form.idle.div_ceil(10)).await;
            let gone = session.settle(Session::leaves(std::iter::once(0))).await;
            assert!(gone[..25].iter().all(|step| step.left == 1), "{gone:?}");
            ring.extend(gone);
        }
        letting_go(&format!("one_player_leaves{suffix}"), &ring);
    }
    session.pace = form.pace;
    session.idle(form.idle).await;
    bytes("everyone_gone_again", session.over_floor());

    by_tag("over_the_floor_most", session.over);
    figure("over_the_floor_most.every_tag_bytes", session.over_all);
    by_tag("least_share_a_region", session.share);
    let stats = session.server().stream();
    figure("driver.entered", stats.entered);
    figure("driver.unloaded", stats.unloaded);
    let refusals = std::mem::take(&mut session.refusals);
    session.shutdown();
    refusals
}

/// Prints the steps with nothing asked over the regions loaded, at each pace.
async fn quiet_steps(session: &mut Session, name: &str, form: Form) {
    for (suffix, pace) in form.paces() {
        session.pace = pace;
        steps(&format!("{name}{suffix}.quiet_step"), &session.idle(form.idle).await);
    }
    session.pace = form.pace;
}

/// Prints those of `of` that took a region in and let none go.
fn entering(name: &str, of: &[Step]) {
    let only: Vec<_> = of.iter().filter(|s| s.entered > 0 && s.left == 0).copied().collect();
    steps(&format!("{name}.step_with_one_region_in"), &only);
}

/// Prints those of `of` that let a region go and took none in.
fn letting_go(name: &str, of: &[Step]) {
    let only: Vec<_> = of.iter().filter(|s| s.left > 0 && s.entered == 0).copied().collect();
    steps(&format!("{name}.step_with_one_region_out"), &only);
}

/// Prints the routes' steps, by the part of the script and by what each did.
fn routes_steps(walked: &[(Part, Step)], ticks: u32) {
    let all: Vec<_> = walked.iter().map(|&(_, step)| step).collect();
    figure("routes.ticks", ticks);
    figure("routes.players", PLAYERS);
    for part in Part::ALL {
        let of: Vec<_> = walked.iter().filter(|(p, _)| *p == part).map(|&(_, step)| step).collect();
        let name = format!("routes.{}", part.name());
        let loaded = || of.iter().map(|step| step.loaded);
        figure(&format!("{name}.regions_least"), loaded().min().unwrap_or(0));
        figure(&format!("{name}.regions_most"), loaded().max().unwrap_or(0));
        figure(&format!("{name}.regions_in"), of.iter().map(|step| step.entered).sum::<usize>());
        figure(&format!("{name}.regions_out"), of.iter().map(|step| step.left).sum::<usize>());
        steps(&format!("{name}.step"), &of);
    }
    steps("routes.quiet_step", &all.iter().filter(quiet).copied().collect::<Vec<_>>());
    entering("routes", &all);
    letting_go("routes", &all);
    let both: Vec<_> = all.iter().filter(|s| s.entered > 0 && s.left > 0).copied().collect();
    steps("routes.step_with_one_in_and_one_out", &both);
    share(&all);
}

/// Prints how long regions waited, in ticks.
fn waits(name: &str, waits: &[u32]) {
    let mut sorted = waits.to_vec();
    sorted.sort_unstable();
    figure(&format!("{name}.regions"), sorted.len());
    if !sorted.is_empty() {
        figure(&format!("{name}.ticks_median"), rank(&sorted, 50));
        figure(&format!("{name}.ticks_p99"), rank(&sorted, 99));
        figure(&format!("{name}.ticks_worst"), rank(&sorted, 100));
    }
}

/// Prints a resident region's share of a step with nothing asked: the medians at the most and
/// the fewest regions that a second of the routes' quiet steps had, and what a region between
/// the two is.
fn share(steps: &[Step]) {
    let mut at: BTreeMap<usize, Vec<Duration>> = BTreeMap::new();
    for step in steps.iter().filter(quiet) {
        at.entry(step.loaded).or_default().push(step.took);
    }
    at.retain(|_, took| took.len() >= 60);
    let ends = [at.first_key_value(), at.last_key_value()];
    let [Some((&few, fewest)), Some((&many, most))] = ends else { return };
    let read = |took: &[Duration]| median(took.iter().copied()).expect("sixty");
    let (fewest, most) = (read(fewest), read(most));
    figure("region_share.regions_fewest", few);
    figure("region_share.regions_most", many);
    figure("region_share.step_at_the_fewest_us", micros(fewest));
    figure("region_share.step_at_the_most_us", micros(most));
    if many > few {
        let a_region = (most.as_secs_f64() - fewest.as_secs_f64()) * 1e6 / (many - few) as f64;
        figure("region_share.us_a_region", format!("{a_region:.2}"));
    }
}

/// One player's walk whose every second border lets six regions go, in six steps one after the
/// other, everything at rest before the first. Prints those steps, the quiet steps before
/// them and each one's excess over those: over rows as they were cooked, then with every one
/// changed, which each unload keeps a record of, and then on a busy core. It does so in the
/// world that player alone keeps, and in one of 120 of the grid's 144 regions, which nine
/// others keep but for the six, since what a step costs follows the world it is over.
async fn six_let_go(mut session: Session, form: Form) -> Vec<StreamRefusal> {
    /// Where the player goes, and the regions that lets go once the walk has been round once.
    type Leg = ((i32, i32), usize);
    const ALONE: &[Leg] = &[((0, 1), 0), ((2, 1), 6), ((2, 0), 0), ((0, 0), 6)];
    const AMONG: &[Leg] = &[((0, 1), 0), ((2, 1), 6), ((0, 0), 0)];
    /// The others' places, whose rings hold every column but one.
    const OTHERS: [i32; 3] = [-6, 2, 4];
    let centre = RegionCell { x: 0, y: 0 };
    session.settle(session.joins(std::iter::once((0, centre)))).await;
    let [(_, pace), (suffix, busy)] = form.paces();
    let parts = [
        ("six_let_go.as_cooked".to_owned(), ALONE, false, pace),
        ("six_let_go".to_owned(), ALONE, true, pace),
        (format!("six_let_go{suffix}"), ALONE, true, busy),
        ("six_let_go.of_the_grid".to_owned(), AMONG, true, pace),
        (format!("six_let_go.of_the_grid{suffix}"), AMONG, true, busy),
    ];
    let mut others = Some((1..).zip(OTHERS.iter().flat_map(|&x| [-4, 1, 4].map(|y| (x, y)))));
    for (name, legs, changed, pace) in parts {
        if legs == AMONG
            && let Some(others) = others.take()
        {
            let others = others.map(|(player, (x, y))| (player, RegionCell { x, y }));
            session.settle(session.joins(others)).await;
        }
        session.pace = pace;
        let (mut before, mut out, mut over) = (Vec::new(), Vec::new(), Vec::new());
        for round in 0..form.rounds + 1 {
            for &((x, y), leaves) in legs {
                let quiet = session.idle(form.idle.div_ceil(10)).await;
                session.walk(&[RegionCell { x, y }]);
                let walked = session.settle(TickInput::default()).await;
                // The first round fills the ring the later ones let go of, and changes it.
                if round == 0 {
                    if changed {
                        session.move_every_row();
                    }
                    continue;
                }
                let letting: Vec<_> = walked.iter().map(|step| step.left).collect();
                assert_eq!(letting.iter().sum::<usize>(), leaves);
                assert!(letting[..leaves].iter().all(|&left| left == 1), "{letting:?}");
                if leaves == 0 {
                    continue;
                }
                let idle = median(quiet.iter().map(|step| step.took)).expect("a quiet step");
                for &step in &walked[..leaves] {
                    over.push(Step { took: step.took.saturating_sub(idle), clock: None, ..step });
                    out.push(step);
                }
                before.extend(quiet);
            }
        }
        steps(&format!("{name}.step"), &out);
        steps(&format!("{name}.quiet_step_before"), &before);
        steps(&format!("{name}.step_over_quiet"), &over);
    }
    let refusals = std::mem::take(&mut session.refusals);
    session.shutdown();
    refusals
}

/// Everything a run reads, over a pack of `assets` under `budget`; its refusals.
fn run(
    assets: Vec<(AssetId, CookedAsset)>,
    budget: StreamBudget,
    form: Form,
) -> Vec<StreamRefusal> {
    let probe: HostProbe = live_bytes;
    let started = || {
        let workers = Workers { frame_workers: Some(measured_workers()), ..Workers::default() };
        let executor = start_executor(workers).unwrap();
        let mounted = mounted(&executor, "server-regions", &assets, simulation_loaders());
        (executor, mounted)
    };
    let server = |executor: &Executor, mounted: &Mounted| {
        Session::new(executor, mounted, budget, probe, form.pace)
    };

    // On an executor of its own, whose end has every task of it ended: a server's bytes are
    // freed on tasks that outlast its last hold, and the next one's floor is read once.
    let (executor, mounted) = started();
    let mut refusals = on_a_frame_worker(&executor, six_let_go(server(&executor, &mounted), form));
    drop(mounted);
    executor.shutdown();

    let (executor, mounted) = started();
    // The cook's own bytes are no part of a server's.
    drop(assets);
    figure("frame_workers", executor.frame_worker_count());
    figure("budget.regions", budget.regions);
    figure("budget.entering", budget.entering);
    figure("budget.Asset_bytes_a_region", budget.region_bytes[AllocTag::Asset as usize]);
    bytes("before_the_server", session::live(live_bytes));
    let log = Log::with_room(form.ticks);
    let walked = walked(server(&executor, &mounted), form, log);
    refusals.extend(on_a_frame_worker(&executor, walked));
    drop(mounted);
    executor.shutdown();
    refusals
}

/// The measurement `server-regions` (module documentation).
#[test]
#[ignore = "a measurement, run by `cargo xtask measure`: timings are reported, not asserted"]
fn cost_of_a_servers_regions() {
    figure("task_role", take_foreground_task_role());
    let field: Vec<_> = Field::field_500k()
        .cook_scene()
        .unwrap()
        .into_iter()
        .map(|(published, cooked)| (published.id, cooked))
        .collect();
    let form = if short() { SHORT } else { WHOLE };
    let refusals = run(field, StreamBudget::THIRTY_TWO_ANCHORS, form);
    assert!(refusals.is_empty(), "{refusals:?}");
    figure("budget.store_resident_bytes", Budgets::STREAMED.memory.resident_bytes);
    figure("budget.store_in_flight_bytes", Budgets::STREAMED.io.in_flight_bytes);
}

// ---- The budgets over the script, in every run of the tests ----

/// The short routes with nothing timed: its steps follow one another at once.
const QUICK: Form = Form { ticks: TICKS / 20, idle: 2, rounds: 1, alone: 1, pace: Pace::None };

/// The whole measurement over a grid of empty regions, so that every push runs its code: the
/// budgets refuse nothing of it.
#[test]
fn the_servers_budgets_refuse_nothing_over_the_short_routes() {
    let refusals = run(empty_regions(&cells(0)), StreamBudget::THIRTY_TWO_ANCHORS, QUICK);
    assert!(refusals.is_empty(), "{refusals:?}");
}

/// What a grid with `more` regions than the script's is refused under `budget` once the first
/// player has a region and every other has joined, with `resident` regions in.
fn refused(more: i32, budget: StreamBudget, resident: usize) -> Vec<StreamRefusal> {
    let executor = start_executor(Workers::default()).unwrap();
    let name = "server-regions-refused";
    let mounted = mounted(&executor, name, &empty_regions(&cells(more)), simulation_loaders());
    let mut session = Session::new(&executor, &mounted, budget, live_bytes, Pace::None);
    let refusals = on_a_frame_worker(&executor, async move {
        let routes = Routes::new(SEED, QUICK.ticks);
        let home = |player| (player, routes.place(player, 0).cell());
        // The bytes are read as a region starts, so there are some before the others start.
        let first = session.joins(std::iter::once(home(0)));
        let answered =
            |session: &Session| !session.loaded().is_empty() || !session.refusals.is_empty();
        session.until(first, answered).await;
        let others = session.joins((1..PLAYERS).map(home));
        let met =
            |session: &Session| session.loaded().len() >= resident && !session.refusals.is_empty();
        session.until(others, met).await;
        // A refusal stands and stops nothing: the server steps on, and says it once.
        session.idle(10).await;
        let refusals = std::mem::take(&mut session.refusals);
        session.shutdown();
        refusals
    });
    drop(mounted);
    executor.shutdown();
    refusals
}

/// One region more than the grid the number is read on is refused as a value, and the players
/// have the others.
#[test]
fn one_region_more_than_the_servers_budget_is_refused_as_a_value() {
    let budget = StreamBudget::THIRTY_TWO_ANCHORS;
    let refusals = refused(1, budget, budget.regions as usize);
    let [StreamRefusal::Regions { budget: said, .. }] = refusals[..] else {
        panic!("one refusal, of the budget of regions: {refusals:?}");
    };
    assert_eq!(said, budget.regions);
}

/// A share under what the regions hold refuses a start through this binary's own allocator.
#[test]
fn a_share_below_what_the_regions_hold_is_refused_as_a_value() {
    let mut budget = StreamBudget::THIRTY_TWO_ANCHORS;
    budget.region_bytes[AllocTag::Asset as usize] = 1;
    let refusals = refused(0, budget, 0);
    let of_the_share = |refusal: &StreamRefusal| {
        matches!(refusal, StreamRefusal::HostBytes { tag: AllocTag::Asset, .. })
    };
    assert!(refusals.iter().all(of_the_share), "{refusals:?}");
}
