//! The probes of what makes a client's solver leave the server's, and of what would hold it:
//! the spike's scenes run on a link that loses nothing, from a later join, or with a lever of
//! `solver` pulled. None is recorded, and each long run is ignored and prints its figures as
//! one JSON object.
//!
//! Some of them assert a departure, the defect they probe, and say so: such a test turns red
//! when a lever that cures it lands, and says what it asserts then.
//!
//! They are run by hand in release. Nextest kills a test after five minutes, but for those
//! its configuration names, and on a loaded machine the longest here take that long, so run
//! the test binary itself:
//! `cargo test --release -p lactose-app --test integration -- --ignored --exact --nocapture
//! spike::departure::<name>`.

use super::solver::{self, End, Levers, Rebuild, Touch, watch};
use super::terrain::Anchor;
use super::*;

use std::sync::atomic::{AtomicU32, Ordering};

use lactose_physics_api::{BodyDesc, BodyState, PhysicsBackend, StepInput, StepOutput};

/// A counter on the character which the server alone writes, at the tick of each baseline: the
/// client's rows of that tick differ by it and nothing else, so its rollback goes back to that
/// tick, where `solver` gives it the server's bytes.
#[component(key = "spike::baselines", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Baselines(#[field(id = 1)] pub u32);

/// The ticks between two baselines, or zero for none, and the tick of the first.
static BASELINE: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

fn is_baseline(tick: u32) -> bool {
    let [every, first] = [&BASELINE[0], &BASELINE[1]].map(|at| at.load(Ordering::Relaxed));
    every != 0 && tick >= first && (tick - first).is_multiple_of(every)
}

#[system(name = "spike::state_baseline", worlds = [server], after = throw)]
fn state_baseline(ctx: Ctx, key: StableKeyOf, _: &Hop, commands: Commands) {
    if is_baseline(ctx.tick().0) {
        commands.set(key.key(), Baselines(ctx.tick().0));
    }
}

fn register_probe_types(types: &mut TypeTable) -> Result<()> {
    types.register::<Baselines>()
}

fn register_probe_systems(registration: &mut Registration) {
    registration.stage(Stage::Simulation).add(&STATE_BASELINE);
}

/// The wrapped solver and the baselines, registered beside the spike's crate.
static WATCHED: CrateRegistration = CrateRegistration {
    name: "watched",
    types: register_probe_types,
    setup: Some(watch),
    systems: register_probe_systems,
    migrations: None,
};

/// Steers the character as the spike does and never puts it back at home: it walks into the
/// arena's walls and along them, and hops at every cycle's first tick.
#[system(name = "spike::wander", worlds = [server, prediction])]
fn wander(
    ctx: Ctx,
    dt: Res<TickDelta>,
    input: &PlayerInput,
    body: &RigidBody,
    hop: Mut<Hop>,
    transform: Mut<Transform>,
    velocity: Mut<Velocity>,
) {
    if ctx.tick().0 % CYCLE == 0 {
        hop.set_if_neq(Hop(HOP_PENDING));
        return;
    }
    walk(*dt, input, body, hop, transform, velocity);
}

fn register_wander_systems(registration: &mut Registration) {
    registration.stage(Stage::Simulation).add(&WANDER);
}

static SPIKE_WANDER: CrateRegistration = CrateRegistration {
    name: "spike",
    types: register_types,
    setup: None,
    systems: register_wander_systems,
    migrations: None,
};

/// Steers the character as the spike does, and neither puts it back at home nor hops.
#[system(name = "spike::traverse", worlds = [server, prediction])]
fn traverse(
    dt: Res<TickDelta>,
    input: &PlayerInput,
    body: &RigidBody,
    hop: Mut<Hop>,
    transform: Mut<Transform>,
    velocity: Mut<Velocity>,
) {
    walk(*dt, input, body, hop, transform, velocity);
}

static SPIKE_TRAVERSE: CrateRegistration = CrateRegistration {
    name: "spike",
    types: register_types,
    setup: None,
    systems: |registration| {
        registration.stage(Stage::Simulation).add(&TRAVERSE);
    },
    migrations: None,
};

/// The arena's character alone, at the start of the route: the ground is the solver's.
struct OnTerrain(Arena);

impl SessionApplier for OnTerrain {
    fn apply(&mut self, world: &mut World, player: PlayerId, event: SessionEvent) -> Result<()> {
        self.0.apply(world, player, event)?;
        let keys: Vec<StableKey> = world.entities_in(REGION).collect();
        for key in keys {
            if world.get::<ClaimedBy>(key).is_some() {
                world.insert(key, terrain::start())?;
            } else {
                world.despawn(key)?;
            }
        }
        Ok(())
    }
}

fn on_terrain() -> Box<dyn SessionApplier> {
    Box::new(OnTerrain(Arena { kinematic: false, crates: 0, proxies: 0 }))
}

/// A player that claims the crate as [`PLAYER`] does and never joins.
const RIVAL: PlayerId = PlayerId(2);

/// The two claims of a contested crate in the order their commands are given, each a phase
/// and a player.
type Contest = [(u32, PlayerId); 2];

/// The [`Contest`] of the run, each claim's phase and player.
static CONTEST: [[AtomicU32; 2]; 2] =
    [[AtomicU32::new(0), AtomicU32::new(0)], [AtomicU32::new(0), AtomicU32::new(0)]];

/// The claim on approach as two players make it, in one tick or in two.
#[system(name = "spike::claim_contested", worlds = [server], after = throw, writes = [ClaimedBy])]
fn claim_contested(
    ctx: Ctx,
    key: StableKeyOf,
    pushable: &Pushable,
    transform: Mut<Transform>,
    velocity: Mut<Velocity>,
    commands: Commands,
) {
    let phase = ctx.tick().0 % CYCLE;
    if phase == 0 {
        transform.set_if_neq(Transform::at(crate_home(pushable.0)));
        velocity.set_if_neq(Velocity::ZERO);
    }
    for [at, player] in &CONTEST {
        if phase == at.load(Ordering::Relaxed) {
            let player = PlayerId(player.load(Ordering::Relaxed));
            commands.set(key.key(), ClaimedBy { player });
        }
    }
    if phase == RELEASE {
        commands.remove::<ClaimedBy>(key.key());
    }
}

fn register_contested_systems(registration: &mut Registration) {
    let simulation = registration.stage(Stage::Simulation);
    simulation.add(&STEER).add(&THROW).add(&EXPIRE).add(&CLAIM_CONTESTED);
    registration.stage(Stage::Post).add(&MARK_HOP);
}

/// The spike's crate with the contested claim in place of the claim scene's claims.
static SPIKE_CONTESTED: CrateRegistration = CrateRegistration {
    name: "spike",
    types: register_types,
    setup: None,
    systems: register_contested_systems,
    migrations: None,
};

/// The wrapped solver alone.
static WATCHED_ALONE: CrateRegistration = CrateRegistration {
    name: "watched",
    types: register_probe_types,
    setup: Some(watch),
    systems: |_| {},
    migrations: None,
};

fn sleepless_crate() -> Box<dyn SessionApplier> {
    Box::new(Sleepless(Arena { kinematic: false, crates: 1, proxies: 0 }))
}

/// The arena, its crates unable to sleep.
struct Sleepless(Arena);

impl SessionApplier for Sleepless {
    fn apply(&mut self, world: &mut World, player: PlayerId, event: SessionEvent) -> Result<()> {
        self.0.apply(world, player, event)?;
        let crates: Vec<StableKey> =
            world.entities_in(REGION).filter(|&key| world.get::<Pushable>(key).is_some()).collect();
        for key in crates {
            let mut body = RigidBody::dynamic();
            body.can_sleep = false;
            world.insert(key, body)?;
        }
        Ok(())
    }
}

macro_rules! watched {
    ($name:ident, $of:ident, $crate_of:ident, $sessions:ident) => {
        static $name: Game = Game {
            name: concat!("watched-", stringify!($of)),
            crates: &[$crate_of, WATCHED],
            order: None,
            sessions: Some($sessions),
        };
    };
}
watched!(WATCHED_DYNAMIC, dynamic, SPIKE, dynamic);
watched!(WATCHED_KINEMATIC, kinematic, SPIKE, kinematic);
watched!(WATCHED_CRATES, crates, SPIKE, crates);
watched!(WATCHED_APPROACH, approach, SPIKE_APPROACH, lone_crate);
watched!(WATCHED_SLEEPLESS, sleepless, SPIKE_APPROACH, sleepless_crate);

/// The wandering character throws nothing, and the baselines run after the throw.
static WATCHED_WANDER: Game = Game {
    name: "watched-wander",
    crates: &[SPIKE_WANDER, WATCHED_ALONE],
    order: None,
    sessions: Some(dynamic),
};
/// The character on the terrain throws nothing either.
static WATCHED_TERRAIN: Game = Game {
    name: "watched-terrain",
    crates: &[SPIKE_TRAVERSE, WATCHED_ALONE],
    order: None,
    sessions: Some(on_terrain),
};
watched!(WATCHED_CONTESTED, contested, SPIKE_CONTESTED, lone_crate);

/// One probe's run.
#[derive(Clone, Copy)]
struct Probed {
    scene: Scene,
    ticks: u32,
    clock: ClockScript,
    lossless: bool,
    join: u32,
    sleepless: bool,
    /// The capsule scene with the character never put back at home.
    wander: bool,
    /// The two claims of the crate, in place of the claim on approach.
    contest: Option<Contest>,
    /// The ticks between two baselines of the server's solver state, and the first's tick.
    baseline: Option<(u32, u32)>,
    levers: Levers,
}

impl Probed {
    /// `scene` for `ticks` on a link that loses nothing, joined at the first tick, no lever
    /// pulled.
    const fn of(scene: Scene, ticks: u32) -> Self {
        Self {
            scene,
            ticks,
            clock: ClockScript::Exact,
            lossless: true,
            join: 1,
            sleepless: false,
            wander: false,
            contest: None,
            baseline: None,
            levers: Levers::NONE,
        }
    }

    /// The same with the server's solver state sent every so many ticks from a first one.
    const fn with_baseline(mut self, every: u32, first: u32) -> Self {
        self.baseline = Some((every, first));
        self.levers.baseline = true;
        self
    }
}

/// How far behind the server's tick the two ends of a tick are compared: past every update
/// that corrects it, and well inside what `solver` keeps.
const SETTLED: u32 = 12;

/// What a probe's run gives beside the spike's own outcome.
#[derive(Default)]
struct Looked {
    /// The predicted bodies' largest differences from the server's by tick, before the tick
    /// was corrected ([`End::apart`]).
    apart: BTreeMap<u32, [f64; 4]>,
    /// Who holds the lone crate and whether its solver body is awake, at each change of
    /// either in the third cycle: the end, that end's tick, the owner, awake.
    crates: Vec<(Side, u32, Option<PlayerId>, Option<bool>)>,
}

impl Looked {
    fn look(&mut self, tick: Tick, server: &World, client: Option<&World>) {
        let (Some(ours), Some(theirs)) = (solver::end(Side::Client), solver::end(Side::Server))
        else {
            return;
        };
        if let Some(at) = tick.0.checked_sub(SETTLED)
            && let Some(apart) = ours.apart(&theirs, at)
        {
            self.apart.insert(at, apart);
        }
        self.look_at_crate(Side::Server, server, &theirs);
        if let Some(client) = client {
            self.look_at_crate(Side::Client, client, &ours);
        }
    }

    fn look_at_crate(&mut self, side: Side, world: &World, end: &End) {
        let lone = |&key: &StableKey| world.get::<Pushable>(key).is_some_and(|p| p.0 == 0);
        let at = world.tick().0;
        if at / CYCLE != 2 {
            return;
        }
        let Some(key) = world.entities_in(REGION).find(lone) else { return };
        let owner = world.get::<ClaimedBy>(key).map(|claim| claim.player);
        let now = (side, at, owner, end.awake(at, key));
        let last = self.crates.iter().rev().find(|seen| seen.0 == side);
        if last.is_none_or(|last| (last.2, last.3) != (now.2, now.3)) {
            self.crates.push(now);
        }
    }

    fn crates(&self) -> String {
        let line = |&(side, at, owner, awake): &(Side, u32, Option<PlayerId>, Option<bool>)| {
            let owner =
                owner.map_or_else(|| "nobody".into(), |owner| format!("player {}", owner.0));
            let awake = if awake == Some(true) { "awake" } else { "still" };
            format!("\"phase {} {side:?} {owner} {awake}\"", at % CYCLE)
        };
        self.crates.iter().map(line).collect::<Vec<_>>().join(",")
    }
}

fn probed(probe: &Probed) -> (Plan, Outcome, Looked) {
    let game = match (probe.scene, probe.sleepless) {
        (Scene::Approach, false) if probe.contest.is_some() => &WATCHED_CONTESTED,
        (Scene::Capsule, _) if probe.wander => &WATCHED_WANDER,
        (Scene::Capsule | Scene::Thrown | Scene::Proxies | Scene::Overlapping, _) => {
            &WATCHED_DYNAMIC
        }
        (Scene::Traversal, _) => &WATCHED_TERRAIN,
        (Scene::Kinematic, _) => &WATCHED_KINEMATIC,
        (Scene::Claim, _) => &WATCHED_CRATES,
        (Scene::Approach, false) => &WATCHED_APPROACH,
        (Scene::Approach, true) => &WATCHED_SLEEPLESS,
    };
    let plan = Plan {
        ticks: probe.ticks,
        clock: probe.clock,
        probe: Probe { game: Some(game), lossless: probe.lossless, join: probe.join },
        ..Plan::recorded(probe.scene)
    };
    solver::pull(Levers { cells: probe.scene == Scene::Traversal, ..probe.levers });
    terrain::begin();
    let mut anchor = Anchor::default();
    for (slot, (phase, player)) in CONTEST.iter().zip(probe.contest.into_iter().flatten()) {
        slot[0].store(phase, Ordering::Relaxed);
        slot[1].store(player.0, Ordering::Relaxed);
    }
    let (every, first) = probe.baseline.unwrap_or_default();
    BASELINE[0].store(every, Ordering::Relaxed);
    BASELINE[1].store(first, Ordering::Relaxed);
    let executor = executor(2);
    let mut looked = Looked::default();
    let mut observe = |observed: Observed<'_>| -> Result<()> {
        if let Observed::Worlds { tick, server, client } = observed {
            if is_baseline(tick.0)
                && let Some(end) = solver::end(Side::Client)
            {
                end.owe(tick.0);
            }
            looked.look(tick, server, client);
            if probe.scene == Scene::Traversal {
                let ends = [Side::Server, Side::Client].map(solver::end);
                anchor.follow(tick.0, server, client, ends);
            }
        }
        Ok(())
    };
    let outcome = run(&executor, LayoutConfig::default(), plan, &mut observe).unwrap();
    executor.shutdown();
    (plan, outcome, looked)
}

/// The figures of one probe's run as one JSON object: every correction for a mismatch but
/// those a baseline made on purpose, a minute, by cycle and by phase with the largest
/// difference it corrected, and the baselines taken. The costs are of a solver on one
/// thread, on whatever else the machine ran.
fn figures(probe: &Probed, plan: Plan, outcome: &Outcome, looked: &Looked) -> String {
    let taken = solver::end(Side::Client).map(|end| end.taken()).unwrap_or_default();
    let forced: BTreeSet<u32> = taken.iter().map(|&(tick, _)| tick).collect();
    let own: Vec<u32> = outcome
        .mismatches
        .iter()
        .map(|tick| tick.0)
        .filter(|tick| !forced.contains(tick))
        .collect();
    let mut per_cycle = vec![0_u32; plan.ticks.div_ceil(CYCLE) as usize];
    for tick in &own {
        if let Some(count) = per_cycle.get_mut((tick / CYCLE) as usize) {
            *count += 1;
        }
    }
    // The twelve phases with the most corrections, and how many corrections the others hold:
    // only the scenes of one contact have so few phases.
    let mut phases: BTreeMap<u32, (u32, [f64; 4])> = BTreeMap::new();
    for tick in own.iter().filter(|&&tick| tick >= probe.join + CYCLE) {
        let phase = phases.entry(tick % CYCLE).or_default();
        phase.0 += 1;
        for (worst, here) in phase.1.iter_mut().zip(looked.apart.get(tick).into_iter().flatten()) {
            *worst = worst.max(*here);
        }
    }
    let mut phases: Vec<_> = phases.into_iter().collect();
    phases.sort_by_key(|&(phase, (count, _))| (std::cmp::Reverse(count), phase));
    let elsewhere: u32 = phases.iter().skip(12).map(|&(_, (count, _))| count).sum();
    let phases = phases.iter().take(12).map(|(phase, (count, [t, r, l, a]))| {
        format!("{{\"phase\":{phase},\"count\":{count},\"over\":[{t:.3},{r:.3},{l:.3},{a:.3}]}}")
    });
    let phases = phases.collect::<Vec<_>>().join(",");
    let [lever_us, step_us] = solver::end(Side::Client).map(|end| end.cost()).unwrap_or_default();
    let minutes = f64::from(plan.ticks - probe.join + 1) / 3_600.0;
    let baseline_bytes = taken.iter().map(|&(_, bytes)| bytes).max().unwrap_or(0);
    format!(
        concat!(
            "{{\"probe\":\"{}\",\"clock_script\":{},\"lossless\":{},\"ticks\":{},\"join\":{},",
            "\"sleepless\":{},\"wander\":{},\"baseline\":\"{:?}\",\"rebuild\":\"{:?}\",",
            "\"at_phase\":\"{:?}\",\"contest\":\"{:?}\",",
            "\"uneven\":{},\"mismatches\":{},\"mismatches_per_minute\":{:.2},",
            "\"in_join_cycle\":{},\"first_after_join_cycle\":{},\"mismatches_per_cycle\":{:?},",
            "\"by_phase\":[{}],\"at_other_phases\":{},\"crate\":[{}],",
            "\"compared\":{},\"agreed\":{},\"lever_us\":{:.1},\"step_us\":{:.1},",
            "\"baselines_taken\":{},\"baseline_bytes_max\":{},\"resyncs\":{},",
            "\"update_bytes_max\":{},\"full_bytes_max\":{},\"physics_bytes\":{}}}"
        ),
        plan.scene.name(),
        plan.clock == ClockScript::Drifting,
        probe.lossless,
        plan.ticks,
        probe.join,
        probe.sleepless,
        probe.wander,
        probe.baseline,
        probe.levers.rebuild,
        probe.levers.at_phase,
        probe.contest,
        probe.levers.uneven,
        own.len(),
        own.len() as f64 / minutes,
        own.iter().filter(|&&tick| tick < probe.join + CYCLE).count(),
        own.iter()
            .copied()
            .filter(|&tick| tick >= probe.join + CYCLE)
            .min()
            .map_or_else(|| "null".to_string(), |tick| tick.to_string()),
        per_cycle,
        phases,
        elsewhere,
        looked.crates(),
        outcome.compared,
        outcome.agreed,
        lever_us,
        step_us,
        taken.len(),
        baseline_bytes,
        outcome.resyncs.len(),
        outcome.delta_bytes.iter().max().copied().unwrap_or(0),
        outcome.full_bytes.iter().max().copied().unwrap_or(0),
        outcome.ring_bytes.physics,
    )
}

/// Runs `probe` and prints its figures.
fn print(probe: &Probed) -> Vec<u32> {
    let (plan, outcome, looked) = probed(probe);
    println!("{}", figures(probe, plan, &outcome, &looked));
    outcome.mismatches.iter().map(|tick| tick.0).collect()
}

/// The first correction after the 300 ticks from the join, or `None`: none while the two
/// solvers agree. Those of the join's own cycle, which a body moving at the full frame makes,
/// are in the figures as `in_join_cycle` and bounded by the tests that expect few.
fn departed(mismatches: &[u32], join: u32) -> Option<u32> {
    mismatches.iter().copied().find(|&tick| tick >= join + CYCLE)
}

/// How many corrections fell in the 300 ticks from `tick`.
fn in_cycle_of(mismatches: &[u32], tick: u32) -> usize {
    mismatches.iter().filter(|at| (tick..tick + CYCLE).contains(at)).count()
}

const PROBED: u32 = 12_000;

/// Asserts the defect: the colours that removed bodies leave taken fill up on both ends in the
/// second half of this run, and the contacts that find none are solved in an order that
/// follows the broad phase's frame counter, which the client's solver starts at its join. Red
/// once either is cured; assert `None` then.
#[test]
#[ignore = "a probe of minutes of ticks, in release"]
fn thrown_joined_at_the_first_tick() {
    let probe = Probed::of(Scene::Thrown, PROBED);
    assert!(departed(&print(&probe), 1).is_some_and(|tick| tick > PROBED / 2));
}

/// Asserts the defect: the server's colours and free places are of throws the client never
/// saw. Red once a removed body frees its colours: both joins follow an even number of throws,
/// which leaves the places in their first order. Assert `None` then, and nothing at
/// `join + 127`.
#[test]
#[ignore = "a probe of minutes of ticks, in release"]
fn thrown_joined_later() {
    for join in [3_001, 6_001] {
        let probe = Probed { join, ..Probed::of(Scene::Thrown, join + 2_999) };
        let mismatches = print(&probe);
        // The throw of the join's own cycle is the first after the join.
        assert!(mismatches.iter().any(|&tick| tick == join + 127));
        assert!(departed(&mismatches, join).is_some());
    }
}

/// The server's solver emptied of its past while it holds none of the thrown bodies, a tick
/// before the client joins: the two ends agree as if the client had joined at the first tick.
#[test]
#[ignore = "a probe of minutes of ticks, in release"]
fn thrown_joined_later_on_a_server_that_forgot() {
    let mut probe = Probed { join: 3_001, ..Probed::of(Scene::Thrown, 6_000) };
    probe.levers.rebuild = Some(Rebuild { only: Some(Side::Server), first: 3_000, every: None });
    let mismatches = print(&probe);
    assert!(in_cycle_of(&mismatches, 3_001) <= 2);
    assert_eq!(departed(&mismatches, 3_001), None);
}

/// The client's solver alone emptied of its past: a client that agreed departs at the next
/// throw. Asserts the defect: red once a solver's past changes no result; assert `None` then.
#[test]
#[ignore = "a probe of minutes of ticks, in release"]
fn thrown_on_a_client_that_forgot() {
    let mut probe = Probed::of(Scene::Thrown, 6_000);
    probe.levers.rebuild = Some(Rebuild { only: Some(Side::Client), first: 3_059, every: None });
    let departure = departed(&print(&probe), 1);
    assert!(departure.is_some_and(|tick| (3_060..3_300).contains(&tick)));
}

/// A second set thrown while the first is up, so that the solver is never without one, and a
/// client that joins between the throws, the player standing until the second so that it
/// lands on the first: what to read a lever against. A lever that only makes a removed body
/// leave nothing behind does not cure this one: the client takes the live set in key order at
/// its join while the server holds it wherever it was put, and each next set goes to other
/// places on the two ends for good. As it is, the client departs and stays departed, which is
/// the defect: red once a lever makes the two solvers equal at a join or after it; hold the
/// first run to a bound of its own then. The second has both ends rebuilt from the rows once
/// a cycle, and leaves under a quarter.
#[test]
#[ignore = "a probe of minutes of ticks, in release"]
fn thrown_over_a_set_still_up() {
    let join = 3_390;
    let probe = Probed { join, ..Probed::of(Scene::Overlapping, join + 2_999) };
    let last = join + 2_700;
    let without = in_cycle_of(&print(&probe), last);
    assert!(without > 10);
    let mut rebuilt = probe;
    rebuilt.levers.rebuild = Some(Rebuild { only: None, first: 0, every: Some(CYCLE) });
    assert!(in_cycle_of(&print(&rebuilt), last) * 4 < without);
}

/// The levers of the thrown bodies, under the clock script's stall and the link's faults:
/// each leaves under a tenth of what the run without one has. Red once the solver's own fix
/// lands, since the run without a lever then has no more than they do; hold that run to a
/// bound of its own then.
#[test]
#[ignore = "a probe of minutes of ticks, in release"]
fn thrown_with_each_lever() {
    let link = |probe| Probed { lossless: false, clock: ClockScript::Drifting, ..probe };
    let plain = Probed::of(Scene::Thrown, PROBED);
    let without = print(&link(plain)).len();
    // One baseline after the stall's resync, and one a second.
    let once = link(plain.with_baseline(PROBED, 600));
    let often = link(plain.with_baseline(60, 60));
    let mut rebuilt = link(plain);
    rebuilt.levers.rebuild = Some(Rebuild { only: None, first: 0, every: Some(CYCLE) });
    for lever in [once, often, rebuilt] {
        // A baseline makes the correction that takes it, at its own tick.
        let own = print(&lever).into_iter().filter(|&tick| !is_baseline(tick)).count();
        assert!(own * 10 < without, "{own} of {without}");
    }
}

/// The lone capsule agrees from any join on the arena's flat floor. On uneven ground a
/// correction leaves a difference inside the tolerance, which a flat floor damps and a slope
/// keeps, so there it is held to milestone 4's bound for a character on static ground: fewer
/// than ten corrections in ten minutes, the join's own cycle counted. A change in its height
/// gives another walk, of one to three corrections in those tried.
/// The two joins are chosen: one at 3,101 has 47, all in what is left of its cycle.
#[test]
#[ignore = "a probe of minutes of ticks, in release"]
fn capsule_joined_later_and_never_home() {
    for (join, wander) in [(6_001, false), (1, true), (6_001, true)] {
        let probe = Probed { join, wander, ..Probed::of(Scene::Capsule, MEASURED) };
        let mismatches = print(&probe);
        assert!(in_cycle_of(&mismatches, join) <= 1);
        assert_eq!(departed(&mismatches, join), None);
    }
    for join in [1, 6_001] {
        let mut probe = Probed { join, wander: true, ..Probed::of(Scene::Capsule, MEASURED) };
        probe.levers.uneven = true;
        assert!(print(&probe).len() < 10);
    }
}

/// The traversal of milestone 4 with a client that joins once the walk has crossed borders: the
/// dynamic capsule round the terrain's outer cells, those three away let go and taken again as
/// it goes. Asserts the defect. The server's solver took the capsule before the cells it met
/// since, and a client's takes every cell first, so at the next border the capsule and the new
/// cell are paired the other way round on the two ends: no lever that makes a removed collider
/// leave nothing behind reaches it. From there the client corrects every second or so for a minute
/// and more at a time, far past milestone 4's bound, fewer than ten corrections in ten minutes.
/// Red once a lever makes the two solvers equal at a join or after it; hold the first run to the
/// second's bound then. The second has both ends rebuilt from the rows once a cycle.
#[test]
#[ignore = "a probe of minutes of ticks, in release"]
fn traversal_joined_past_a_border() {
    let join = 3_101;
    let probe = Probed { join, ..Probed::of(Scene::Traversal, join + MEASURED - 1) };
    assert!(print(&probe).len() > 50);
    // More than a lap, or the character is not where the route goes.
    assert!(terrain::passed() > 4);
    let mut rebuilt = probe;
    rebuilt.levers.rebuild = Some(Rebuild { only: None, first: 0, every: Some(CYCLE) });
    assert!(print(&rebuilt).len() < 10);
    assert!(terrain::passed() > 4);
}

/// The claim on approach as it is, then with each lever: the crate woken on both ends as the
/// claim reaches the client's solver, or remade there; a crate that cannot sleep; and the
/// server's solver state sent with the claim. The remade crate and the state leave under half
/// the corrections, and neither of the levers on its sleep does. Red once the claim itself
/// remakes the crate, since the run without a lever then has as few; drop the comparison then.
#[test]
#[ignore = "a probe of minutes of ticks, in release"]
fn approach_with_each_lever() {
    let plain = Probed::of(Scene::Approach, PROBED);
    let without = print(&plain).len();
    let touched = |touch| {
        let mut touched = plain;
        touched.levers.at_phase = Some((CLAIM_APPROACH + 1, touch));
        print(&touched).len()
    };
    assert!(touched(Touch::Wake) * 2 > without);
    assert!(touched(Touch::Remake) * 2 < without);
    assert!(print(&Probed { sleepless: true, ..plain }).len() * 2 > without);
    let sent = print(&plain.with_baseline(CYCLE, CYCLE + CLAIM_APPROACH));
    assert!(sent.into_iter().filter(|&tick| !is_baseline(tick)).count() * 2 < without);
}

/// Two players that claim one crate in one tick, in each order, and a tick apart. The client
/// is the first player's: the second's is what it would see in the other order. The last
/// claim holds the crate on the server, and the client holds it if that claim was its own.
#[test]
#[ignore = "a probe of minutes of ticks, in release"]
fn approach_claimed_by_two() {
    for (first, second, apart) in
        [(PLAYER, RIVAL, 0), (RIVAL, PLAYER, 0), (PLAYER, RIVAL, 1), (RIVAL, PLAYER, 1)]
    {
        let contest = Some([(CLAIM_APPROACH, first), (CLAIM_APPROACH + apart, second)]);
        let probe = Probed { contest, ..Probed::of(Scene::Approach, 900) };
        let (plan, outcome, looked) = probed(&probe);
        println!("{}", figures(&probe, plan, &outcome, &looked));
        // Well into the contact, and before the claim is let go.
        let owner = |side| {
            let at = 2 * CYCLE + 100;
            looked.crates.iter().rev().find(|seen| seen.0 == side && seen.1 <= at)?.2
        };
        assert_eq!(owner(Side::Server), Some(second));
        assert_eq!(owner(Side::Client) == Some(PLAYER), second == PLAYER);
    }
}

/// What a solver keeps of the bodies it no longer holds, with no world and no link: one pile
/// dropped into a solver that held none before, and into solvers that held one, two or ten, each
/// lifted apart before it was removed or removed as it lay. Prints the first step at which
/// each differs from the first solver, counted from the drop. A body put in takes the place
/// freed last, so one removed pile turns the order of the places round and a second turns it
/// back; a pile removed as it lay leaves its colours taken. The two it asserts to differ are
/// the defect: the first is `None` once places are given out in one order whatever was
/// removed, the last once a removed body frees its colours.
#[test]
#[ignore = "a probe, in release"]
fn a_pile_after_a_pile() {
    let run = |piles: u32, lying: bool| {
        let mut solver = Bare::new();
        for _ in 0..piles {
            solver.pile();
            for _ in 0..150 {
                solver.step();
            }
            if !lying {
                solver.lift();
                solver.step();
                solver.step();
            }
            solver.clear();
            solver.step();
        }
        solver.pile();
        (0..240).map(|_| solver.step()).collect::<Vec<_>>()
    };
    let fresh = run(0, false);
    let differs = |piles: u32, lying: bool| {
        let other = run(piles, lying);
        fresh.iter().zip(&other).position(|(a, b)| a != b)
    };
    let [one, two, ten, lying] =
        [differs(1, false), differs(2, false), differs(10, false), differs(10, true)];
    let shown = |at: Option<usize>| at.map_or_else(|| "null".to_string(), |step| step.to_string());
    println!(
        concat!(
            "{{\"probe\":\"a pile after a pile\",\"after_one_lifted\":{},",
            "\"after_two_lifted\":{},\"after_ten_lifted\":{},\"after_ten_lying\":{}}}"
        ),
        shown(one),
        shown(two),
        shown(ten),
        shown(lying),
    );
    assert!(one.is_some() && lying.is_some());
    assert_eq!((two, ten), (None, None));
}

/// A solver on its own over a fixed floor.
struct Bare {
    solver: Box<dyn PhysicsBackend>,
    tick: u32,
}

impl Bare {
    const PILE: u64 = THROWN as u64;

    fn new() -> Self {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
        let mut solver = lactose_physics_rapier::backend(pool);
        let floor =
            Collider::new(Shape::cuboid(Vec3::new(scalar(20.0), Scalar::HALF, scalar(20.0))));
        let desc = BodyDesc {
            body: None,
            collider: Some(&floor),
            transform: &Transform::at(Vec3::new(Scalar::ZERO, -Scalar::HALF, Scalar::ZERO)),
            velocity: None,
            frozen: false,
        };
        solver.create_body(Self::key(1), &desc).unwrap();
        Self { solver, tick: 0 }
    }

    /// The spike's throw, from a character at the origin.
    fn pile(&mut self) {
        let ball = Collider::new(Shape::sphere(scalar(0.2)));
        let linear = Vec3::new(Scalar::ZERO, Scalar::TWO, Scalar::from_i32(-4));
        for index in 0..Self::PILE {
            let [column, row, layer] = [index % 5, index / 5 % 5, index / 25].map(|at| at as f64);
            let at = Vec3::new(
                scalar(0.45 * (column - 2.0)),
                scalar(1.4 + 0.45 * layer),
                scalar(-1.2 - 0.45 * row),
            );
            let desc = BodyDesc {
                body: Some(RigidBody::dynamic()),
                collider: Some(&ball),
                transform: &Transform::at(at),
                velocity: Some(&Velocity { linear, angular: Vec3::ZERO }),
                frozen: false,
            };
            self.solver.create_body(Self::key(2 + index), &desc).unwrap();
        }
    }

    fn key(raw: u64) -> StableKey {
        StableKey::Net(NetId::from_bits(raw).unwrap())
    }

    fn lift(&mut self) {
        for index in 0..Self::PILE {
            let height = Vec3::new(scalar(index as f64), scalar(9.0), Scalar::ZERO);
            self.solver.set_transform(Self::key(2 + index), &Transform::at(height));
        }
    }

    fn clear(&mut self) {
        for index in 0..Self::PILE {
            self.solver.remove_body(Self::key(2 + index));
        }
    }

    fn step(&mut self) -> Vec<BodyState> {
        self.tick += 1;
        let mut output = StepOutput::default();
        let input = StepInput {
            tick: Tick(self.tick),
            dt: Scalar::ONE / Scalar::from_i32(60),
            gravity: Vec3::new(Scalar::ZERO, scalar(-9.81), Scalar::ZERO),
            commands: &[],
        };
        self.solver.step(&input, &mut output);
        output.bodies.sort_by_key(|state| state.key);
        output.bodies
    }
}
