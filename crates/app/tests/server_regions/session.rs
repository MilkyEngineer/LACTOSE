//! The server of `server-regions`, stepped a tick's period apart from a task on a frame
//! worker as the headless binary steps its own, and what is written down of each step.

use std::collections::{BTreeMap, BTreeSet};
use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_app::{
    HostProbe, Server, Start, StoredRegion, StreamBudget, StreamRefusal, TICK_PERIOD, WorldConfig,
    build_server,
};
use lactose_asset::Store;
use lactose_asset_api::{AssetResidency, ResidencyStats};
use lactose_core::{AllocTag, PlayerId};
use lactose_ecs::{RegionId, World};
use lactose_input::player_entity;
use lactose_math::Scalar;
use lactose_physics_api::Transform;
use lactose_sim::{RegionAtlas, RegionCell, RegionControl, RegionRequest, SessionEvent, TickInput};
use lactose_task::{CoreClass, Executor, current_core_class};

use crate::measured::Mounted;
use crate::routes::PLAYERS;

/// The longest a wait for the streaming may last before the test fails.
const LIMIT: Duration = Duration::from_secs(60);

/// Bytes live in the process under each tag, by `AllocTag as usize`.
pub type Live = [u64; AllocTag::COUNT];

/// What one step did.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub took: Duration,
    /// The regions loaded when it began.
    pub loaded: usize,
    /// The regions it took in.
    pub entered: usize,
    /// The regions it let go: one, or none (`RegionControl::Anchored`).
    pub left: usize,
    /// Whether it began and ended on a performance core. False also where the platform does
    /// not say.
    pub performance: bool,
    /// How long [`multiplies`] took on the same worker right after it, where it was asked.
    pub clock: Option<Duration>,
}

/// How long a chain of 100,000 multiplies, each waiting for the one before, takes on this
/// thread: the core's clock as a time, since nothing here may read its frequency. On an M1 a
/// multiply takes three cycles, so 100 µs is 3.0 GHz. It says what the core ran at once the
/// step had ended and not why the step took as long: a step also waits for memory, and may
/// have begun on another core.
fn multiplies() -> Duration {
    let start = Instant::now();
    let mut x = black_box(3_u64);
    for n in 0..100_000_u64 {
        x = x.wrapping_mul(x).wrapping_add(n);
    }
    black_box(x);
    start.elapsed()
}

/// A region the lifecycle asked for and has not had.
#[derive(Clone, Copy)]
struct Want {
    /// The step that asked.
    since: u32,
    /// The steps begun since with a player in it or beside it: late.
    late: u32,
}

/// What came of the regions asked for since the last [`Tally::take`].
#[derive(Default)]
pub struct Tally {
    /// For each region that entered, the steps from the one that asked for it to the one
    /// that took it in.
    pub waits: Vec<u32>,
    /// Of `waits`, the steps begun with a player in the region or beside it, where any was.
    pub late: Vec<u32>,
    /// The regions no longer asked for before they had entered.
    pub withdrawn: u32,
    /// Of `withdrawn`, those a player had been in or beside.
    pub withdrawn_late: u32,
    /// The steps a player stood still at a border, since the region past it was not loaded.
    pub stood: u32,
    /// The most regions asked for and not yet in, after any step.
    pub wanted_most: usize,
    /// The most regions loaded, or asked for and not yet in, after any step.
    pub loaded_or_wanted_most: usize,
    /// For each region let go, the steps between the first that found nothing to keep it and
    /// the one that let it go.
    pub leaving: Vec<u32>,
    /// The most regions loaded with nothing to keep them, after any step.
    pub leaving_most: usize,
}

impl Tally {
    pub fn take(&mut self) -> Self {
        std::mem::take(self)
    }
}

/// What a session does between two steps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pace {
    /// Nothing: the next step follows at once, and no step's clock is read.
    None,
    /// It sleeps until the next tick begins, as the headless binary does.
    Ticks,
    /// It keeps the core turning until then, as a tick with more in it than this world has
    /// would: the system clocks a core by how busy it has been, and may move an idle task to
    /// a slower one.
    BusyTicks,
}

/// The server and what its steps are read against.
pub struct Session {
    executor: Executor,
    store: Arc<Store>,
    pub atlas: RegionAtlas,
    release_radius: u32,
    /// `None` only while a step has it.
    server: Option<Server>,
    probe: HostProbe,
    pub pace: Pace,
    next: Instant,
    pub steps: u32,
    loaded: BTreeSet<RegionId>,
    wants: BTreeMap<RegionId, Want>,
    /// The regions loaded with nothing to keep them, each with the first step that found it so.
    loose: BTreeMap<RegionId, u32>,
    /// Whether the last step let a region go.
    letting_go: bool,
    pub tally: Tally,
    pub refusals: Vec<StreamRefusal>,
    /// Live bytes by tag when the server was built, as its driver read them.
    pub floor: Live,
    /// By tag, the most any step left live over the floor, and the most of every tag together.
    pub over: Live,
    pub over_all: u64,
    /// By tag, the most live over the floor as a step began whose poll starts a load, by the
    /// regions resident and one: the least share under which no start of the run is refused.
    pub share: Live,
}

pub fn live(probe: HostProbe) -> Live {
    AllocTag::ALL.map(probe)
}

impl Session {
    /// The headless binary's world over `mounted`, under `budget`, with nothing pinned and
    /// nobody in it.
    pub fn new(
        executor: &Executor,
        mounted: &Mounted,
        budget: StreamBudget,
        probe: HostProbe,
        pace: Pace,
    ) -> Self {
        let atlas = RegionAtlas::from_layout(&mounted.cooked.layout).unwrap();
        let regions = RegionControl::Anchored { atlas: atlas.clone(), pinned: BTreeSet::new() };
        let mut config = WorldConfig { regions, ..WorldConfig::headless() }.budgeted(Some(probe));
        config.stream.budget = budget;
        let release_radius = config.policy.release_radius;
        let floor = live(probe);
        let cooked = mounted.cooked.clone();
        let server = build_server(executor, &crate::GAME, config, Start::Fresh, cooked).unwrap();
        Self {
            executor: executor.clone(),
            store: Arc::clone(&mounted.store),
            atlas,
            release_radius,
            server: Some(server),
            probe,
            pace,
            next: Instant::now(),
            steps: 0,
            loaded: BTreeSet::new(),
            wants: BTreeMap::new(),
            loose: BTreeMap::new(),
            letting_go: false,
            tally: Tally::default(),
            refusals: Vec::new(),
            floor,
            over: [0; AllocTag::COUNT],
            over_all: 0,
            share: [0; AllocTag::COUNT],
        }
    }

    pub fn server(&self) -> &Server {
        self.server.as_ref().expect("no step is running")
    }

    fn world_mut(&mut self) -> &mut World {
        let server = self.server.as_mut().expect("no step is running");
        server.simulation_mut().world_mut()
    }

    pub fn store(&self) -> ResidencyStats {
        self.store.stats()
    }

    /// The regions loaded.
    pub fn loaded(&self) -> &BTreeSet<RegionId> {
        &self.loaded
    }

    /// Live bytes by tag over the floor.
    pub fn over_floor(&self) -> Live {
        let live = live(self.probe);
        std::array::from_fn(|tag| live[tag].saturating_sub(self.floor[tag]))
    }

    fn region_at(&self, cell: RegionCell) -> RegionId {
        self.atlas.region_at(cell).unwrap_or_else(|| panic!("no region at {cell:?}"))
    }

    /// Moves each player, from the first, to the cell of `cells` in its place, as a game moves
    /// its rows. One whose region is not loaded stands where it is.
    pub fn walk(&mut self, cells: &[RegionCell]) {
        let to: Vec<_> = cells.iter().map(|&cell| self.region_at(cell)).collect();
        let near: BTreeSet<_> = cells.iter().flat_map(|&cell| self.atlas.within(cell, 1)).collect();
        for region in near {
            if let Some(want) = self.wants.get_mut(&region) {
                want.late += 1;
            }
        }
        for (region, player) in to.into_iter().zip(0..) {
            let loaded = self.loaded.contains(&region);
            let world = self.world_mut();
            let row = player_entity(world, PlayerId(player)).expect("the player has joined");
            if world.region_of(row) == Some(region) {
                continue;
            }
            if loaded {
                world.move_to_region(row, region).unwrap();
            } else {
                self.tally.stood += 1;
            }
        }
    }

    /// A frame in which each of `players` joins in its cell.
    pub fn joins(&self, players: impl Iterator<Item = (u32, RegionCell)>) -> TickInput {
        let mut input = TickInput::default();
        for (player, cell) in players {
            let join = SessionEvent::Join { region: self.region_at(cell) };
            input.sessions.insert(PlayerId(player), join);
        }
        input
    }

    /// A frame in which each of `players` leaves.
    pub fn leaves(players: impl Iterator<Item = u32>) -> TickInput {
        let mut input = TickInput::default();
        input.sessions.extend(players.map(|player| (PlayerId(player), SessionEvent::Leave)));
        input
    }

    /// One step at the next tick's time, or at once in a run with no pace. Only the
    /// server's own step is timed. A refusal is kept and a failure ends the test.
    pub async fn step(&mut self, input: TickInput) -> Step {
        match self.pace {
            Pace::None => {}
            Pace::Ticks => self.executor.sleep_until(self.next).await.unwrap(),
            Pace::BusyTicks => {
                while Instant::now() < self.next {
                    std::hint::spin_loop();
                }
            }
        }
        if self.pace != Pace::None {
            self.next = (self.next + TICK_PERIOD).max(Instant::now());
        }
        // The poll of a step starts what the step before it asked for.
        if self.wants.values().any(|want| want.since == self.steps) {
            let starts = u64::from(self.server().stream().resident) + 1;
            let over = self.over_floor();
            for (share, over) in self.share.iter_mut().zip(over) {
                *share = (*share).max(over.div_ceil(starts));
            }
        }
        self.steps += 1;
        let server = self.server.take().expect("no step is running");
        let began = current_core_class();
        let start = Instant::now();
        let stepped = server.step(&self.executor, input).await;
        let took = start.elapsed();
        let performance = [began, current_core_class()] == [Some(CoreClass::Performance); 2];
        // A hundred microseconds beside each step of a paced run leave the tick idle still.
        let clock = (self.pace != Pace::None).then(multiplies);
        let (server, output) = stepped.map_err(Box::new).expect("the step");
        assert!(output.failures.is_empty(), "at {}: {:?}", server.tick().0, output.failures);
        self.refusals.extend(output.refusals);

        let now: BTreeSet<_> = server.simulation().world().regions().collect();
        let entered: Vec<_> = now.difference(&self.loaded).copied().collect();
        let left: Vec<_> = self.loaded.difference(&now).copied().collect();
        assert!(left.len() <= 1, "a tick lets one region go: {left:?}");
        let step = Step {
            took,
            loaded: self.loaded.len(),
            entered: entered.len(),
            left: left.len(),
            performance,
            clock,
        };
        self.loaded = now;
        self.letting_go = !left.is_empty();
        for region in left {
            let since = self.loose.remove(&region).unwrap_or(self.steps);
            self.tally.leaving.push(self.steps - since);
        }
        let kept = self.kept_by_players(server.simulation().world());
        self.loose.retain(|region, _| !kept.contains(region));
        for &region in self.loaded.difference(&kept) {
            self.loose.entry(region).or_insert(self.steps);
        }
        self.tally.leaving_most = self.tally.leaving_most.max(self.loose.len());
        for region in entered {
            let want = self.wants.remove(&region).expect("a region that was asked for");
            self.tally.waits.push(self.steps - want.since);
            if want.late > 0 {
                self.tally.late.push(want.late);
            }
        }
        for request in &output.requests {
            match *request {
                RegionRequest::Load { region } => {
                    self.wants.insert(region, Want { since: self.steps, late: 0 });
                }
                RegionRequest::Cancel { region } => {
                    let want = self.wants.remove(&region).expect("a region that was asked for");
                    self.tally.withdrawn += 1;
                    self.tally.withdrawn_late += u32::from(want.late > 0);
                }
                RegionRequest::Release { .. } => {}
            }
        }
        let wanted = self.wants.len();
        self.tally.wanted_most = self.tally.wanted_most.max(wanted);
        let both = wanted + self.loaded.len();
        self.tally.loaded_or_wanted_most = self.tally.loaded_or_wanted_most.max(both);

        self.server = Some(server);
        let over = self.over_floor();
        self.over_all = self.over_all.max(over.iter().sum());
        for (most, over) in self.over.iter_mut().zip(over) {
            *most = (*most).max(over);
        }
        step
    }

    /// The regions that the players in `world` keep loaded. A held join keeps some too, which
    /// are not among them.
    fn kept_by_players(&self, world: &World) -> BTreeSet<RegionId> {
        let row = |player| player_entity(world, PlayerId(player));
        let regions: BTreeSet<_> =
            (0..PLAYERS).filter_map(row).filter_map(|row| world.region_of(row)).collect();
        let cell = |region| self.atlas.cell(region).expect("a region of the atlas");
        regions
            .into_iter()
            .flat_map(|region| self.atlas.within(cell(region), self.release_radius))
            .collect()
    }

    /// Whether nothing is asked for, loading, waiting to enter, waiting to leave or being
    /// diffed, and no task of the store's is under way.
    fn at_rest(&self) -> bool {
        let (stream, store) = (self.server().stream(), self.store.stats());
        self.wants.is_empty()
            && !self.letting_go
            && stream.resident as usize == self.loaded.len()
            && store.in_flight_bytes == 0
            && store.left_running == 0
    }

    /// Steps with `input` and then with nothing until `done`, and returns each step. One
    /// with no pace waits a millisecond between them, for the loads.
    pub async fn until(&mut self, input: TickInput, done: impl Fn(&Self) -> bool) -> Vec<Step> {
        let start = Instant::now();
        let mut steps = vec![self.step(input).await];
        while !done(self) {
            assert!(start.elapsed() < LIMIT, "not done: {:?}", self.server().stream());
            if self.pace == Pace::None {
                let soon = Instant::now() + Duration::from_millis(1);
                self.executor.sleep_until(soon).await.unwrap();
            }
            steps.push(self.step(TickInput::default()).await);
        }
        steps
    }

    /// [`until`](Self::until) the streaming is at rest. A refusal ends the test by its name:
    /// what was refused is never at rest.
    pub async fn settle(&mut self, input: TickInput) -> Vec<Step> {
        let done = |session: &Self| {
            assert!(session.refusals.is_empty(), "refused: {:?}", session.refusals);
            session.at_rest()
        };
        self.until(input, done).await
    }

    /// `count` steps with nothing asked.
    pub async fn idle(&mut self, count: u32) -> Vec<Step> {
        let mut steps = Vec::new();
        for _ in 0..count {
            steps.push(self.step(TickInput::default()).await);
        }
        steps
    }

    /// Moves every loaded row that has a place by a metre, so that each region let go later
    /// has a record of each of its rows, which is the most an unload keeps of it. Returns the
    /// rows there are.
    pub fn move_every_row(&mut self) -> usize {
        let regions = self.loaded.clone();
        let world = self.world_mut();
        let mut rows = 0;
        for region in regions {
            for key in world.entities_in(region).collect::<Vec<_>>() {
                rows += 1;
                let Some(&at) = world.get::<Transform>(key) else { continue };
                let mut at = at;
                at.translation.y += Scalar::from_i32(1);
                world.insert(key, at).unwrap();
            }
        }
        rows
    }

    /// The bytes of the records kept for the regions that are not loaded, by a copy of them
    /// made and counted, and how many regions they are of.
    pub fn kept(&self) -> (usize, u64) {
        let sum = || live(self.probe).iter().sum::<u64>();
        let before = sum();
        let copy: Vec<_> = self
            .server()
            .kept()
            .values()
            .map(|kept| match kept {
                StoredRegion::Records { records, assets } => {
                    // The records share their overlay, which is most of them.
                    let overlay = records.overlay.as_deref().cloned();
                    ((**records).clone(), overlay, assets.clone())
                }
                StoredRegion::Section(_) => panic!("the server started fresh"),
            })
            .collect();
        (copy.len(), sum().saturating_sub(before))
    }

    /// Ends the server.
    pub fn shutdown(mut self) {
        self.server.take().expect("no step is running").shutdown();
    }
}
