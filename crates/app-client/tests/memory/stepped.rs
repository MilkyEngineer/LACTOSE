//! The measured process's world: packs mounted from disk, the client's own render side on a
//! device with no surface, stepped at the tick's pace; what it held each time the driver was
//! settled ([`Reading`]); and the figures of it all.
//!
//! No system is added. The player's row is moved between two steps with
//! `World::move_to_region`, as a system's command would at the step's apply.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Debug, Display};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lactose_app::{
    CookedWorld, Draw, Finished, FrameCounts, FrameTime, PresentReport, PresentSide, Region,
    RegionScene, RenderSide, Shown, Start, StreamRefusal, StreamStats, Submitted, TICK_PERIOD,
    Workers, build_shown, start_executor,
};
use lactose_app_client::{
    Backend, CharacterStats, ClientRender, ClientScene, CookedShaders, FIXED_FRACTION,
    FIXED_SAMPLE, Frames, Play, rigs,
};
use lactose_asset::Store;
use lactose_asset_api::{
    AssetCatalog, AssetId, AssetResidency, LoadPriority, Readiness, ResidencyStats, UntypedHandle,
};
use lactose_bundle::RegionLayout;
use lactose_core::{AllocTag, Result};
use lactose_ecs::RegionId;
use lactose_input_host::LatestSample;
use lactose_io::{Io, IoConfig};
use lactose_platform::{PresentThread, present_thread};
use lactose_present_api::{InstanceSink, PresentFrame};
use lactose_renderer::{MemoryReport, Pipeline, Pool, PoolUse, RegionStatus, SceneStats};
use lactose_rhi_api::{Device, Extent, QueuePath};
use lactose_sim::{RegionControl, StreamingAnchor};
use lactose_task::{Executor, JobContext};
use lactose_terrain::{Terrain, TerrainMemory, TerrainPool, TerrainStats};

use crate::heap::{ByTag, Peaks, Sampler, live, quotient, set_tags};
use crate::kinds::{Loads, clocked_loaders};
use crate::shared::{Kept, make_device, on_metal};
use crate::support::{Late, MadeImage, Watch, WatchedDevice, bounded, lock};
use crate::timing::{figure, identity, measured_workers, micros};

/// The frame of every world: the client's own target at 2560 by 1440.
const EXTENT: Extent = Extent { width: 2560, height: 1440 };

/// How many steps in a row the driver must read settled before a reading is taken.
const QUIET: u32 = 8;

/// The longest the driver is waited for.
const PATIENCE: Duration = Duration::from_secs(60);

/// A region's cell in the atlas, (x, z).
pub type At = (i32, i32);

// ---- The regions a run should hold ----

/// The regions the world should hold for where the player stands, counted by the test and not
/// read from the driver: those within two cells of the player, those held before within three,
/// and the pinned one (`WorldConfig::shown`'s radii).
pub struct Expected {
    cells: BTreeMap<RegionId, At>,
    pinned: RegionId,
    pub loaded: BTreeSet<RegionId>,
    /// Every region loaded at some time.
    pub ever: BTreeSet<RegionId>,
    /// Loads, and of them those of a region held before.
    pub admissions: u64,
    pub again: u64,
    pub releases: u64,
    /// The admissions of a region whose set widened or whose table moved.
    pub readmitted: u64,
}

impl Expected {
    pub fn new(cells: BTreeMap<RegionId, At>, pinned: RegionId) -> Self {
        let held = BTreeSet::from([pinned]);
        let (loaded, ever) = (held.clone(), held);
        Self { cells, pinned, loaded, ever, admissions: 1, again: 0, releases: 0, readmitted: 0 }
    }

    /// The player stands at `at`.
    pub fn stand(&mut self, at: At) {
        let within = |region: &RegionId, cells: i32| {
            let (x, z) = self.cells[region];
            (x - at.0).abs().max((z - at.1).abs()) <= cells
        };
        let mut loaded: BTreeSet<_> =
            self.cells.keys().copied().filter(|region| within(region, 2)).collect();
        loaded.extend(self.loaded.iter().copied().filter(|region| within(region, 3)));
        loaded.insert(self.pinned);
        self.releases += self.loaded.difference(&loaded).count() as u64;
        for region in loaded.difference(&self.loaded) {
            self.admissions += 1;
            self.again += u64::from(!self.ever.insert(*region));
        }
        self.loaded = loaded;
    }

    /// The regions loaded once and let go: the session keeps the records of each.
    pub fn let_go(&self) -> usize {
        self.ever.len() - self.loaded.len()
    }

    pub fn region(&self, at: At) -> RegionId {
        let mut here = self.cells.iter().filter(|&(_, &cell)| cell == at);
        *here.next().expect("a region at the cell").0
    }
}

// ---- What the render side holds ----

/// A call of the scene that was taken, with the frames submitted before it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Call {
    Admit { frame: u64, region: RegionId, bytes: u64 },
    Release { frame: u64, region: RegionId },
}

/// What the renderer said after its last submit, and what it was asked.
#[derive(Default)]
pub struct Seen {
    pub frames: u64,
    pub calls: Vec<Call>,
    pub refused: u64,
    pub regions: BTreeMap<RegionId, RegionStatus>,
    memory: Option<MemoryReport>,
    terrain: Option<(TerrainMemory, TerrainStats)>,
    scene: Option<SceneStats>,
    characters: Option<CharacterStats>,
    /// The regions whose status is kept for every frame, and what it was in each.
    pub watched: Vec<RegionId>,
    pub history: Vec<Vec<Option<RegionStatus>>>,
}

/// The client's render side, its scene's calls noted and its reports read after each submit.
struct Reported {
    inner: ClientRender,
    seen: Arc<Mutex<Seen>>,
}

impl RegionScene for Reported {
    fn admit(&mut self, region: RegionId, assets: &[UntypedHandle]) -> Result<u64> {
        let answer = self.inner.admit(region, assets);
        let mut seen = lock(&self.seen);
        let frame = seen.frames;
        match &answer {
            Ok(bytes) => seen.calls.push(Call::Admit { frame, region, bytes: *bytes }),
            Err(error) => {
                eprintln!("the scene refused region {}: {error}", region.0);
                seen.refused += 1;
            }
        }
        answer
    }

    fn release(&mut self, region: RegionId) -> Result<()> {
        let mut seen = lock(&self.seen);
        let frame = seen.frames;
        seen.calls.push(Call::Release { frame, region });
        drop(seen);
        self.inner.release(region)
    }

    fn epoch(&self) -> u64 {
        self.inner.epoch()
    }
}

impl RenderSide for Reported {
    fn present_queue(&self) -> QueuePath {
        self.inner.present_queue()
    }

    fn open(&mut self, ctx: &mut JobContext<'_>) -> Result<Region> {
        self.inner.open(ctx)
    }

    fn sink(&mut self) -> Box<dyn InstanceSink> {
        self.inner.sink()
    }

    fn present(
        &mut self,
        ctx: &mut JobContext<'_>,
        frame: &PresentFrame<'_>,
        time: FrameTime,
    ) -> Result<()> {
        self.inner.present(ctx, frame, time)
    }

    fn draw(&mut self, ctx: &mut JobContext<'_>, draw: Draw) -> Result<FrameCounts> {
        self.inner.draw(ctx, draw)
    }

    fn submit(&mut self) -> Result<Submitted> {
        let submitted = self.inner.submit()?;
        let renderer = self.inner.renderer();
        let mut seen = lock(&self.seen);
        seen.frames += 1;
        seen.regions.clear();
        seen.regions.extend(renderer.regions());
        seen.memory = Some(renderer.memory());
        seen.scene = Some(renderer.scene_stats());
        seen.terrain =
            renderer.feature::<Terrain>().map(|terrain| (terrain.memory(), terrain.stats()));
        seen.characters = self.inner.character_stats();
        if !seen.watched.is_empty() {
            let status = seen.watched.iter().map(|&region| renderer.region(region)).collect();
            seen.history.push(status);
        }
        Ok(submitted)
    }
}

/// The present side of a run with no window: it reads no target and shows none.
struct Unshown;

impl PresentSide for Unshown {
    fn present(&mut self, _finished: Finished) -> Result<PresentReport> {
        Ok(PresentReport { read: None, shown: false, waiting: None })
    }

    fn close(&mut self) {}
}

// ---- The run ----

/// What a world is made of.
pub struct Setup<'a> {
    /// The section's name, which each of its figures starts with.
    pub name: &'static str,
    /// The packs, in the order they are mounted.
    pub packs: Vec<PathBuf>,
    /// Every asset the packs hold.
    pub assets: Vec<AssetId>,
    pub play: fn(CookedWorld, RegionId) -> Result<Play>,
    /// The cell whose region is pinned, and the cell the player joins.
    pub pinned: At,
    pub join: At,
    pub scene: ClientScene<'a>,
    /// Whether the scene's characters are drawn, with the client's own rigs.
    pub characters: bool,
}

/// What the world held once the driver was settled.
pub struct Reading {
    name: String,
    tags: ByTag,
    residency: ResidencyStats,
    stream: StreamStats,
    held: BTreeSet<RegionId>,
    let_go: usize,
    pools: Option<MemoryReport>,
    highest: u64,
}

impl Reading {
    /// `value`, or `null` at the driver's build, where no frame was drawn yet.
    fn after_a_frame(&self, value: u64) -> String {
        if self.pools.is_some() { value.to_string() } else { "null".to_owned() }
    }
}

/// A shown world that streams, stepped at the tick's pace.
pub struct Run {
    name: &'static str,
    executor: Executor,
    io: Io,
    pub store: Arc<Store>,
    pub late: Arc<Late>,
    shown: Option<Shown>,
    present: Option<PresentThread<Box<dyn PresentSide>>>,
    frames: Frames,
    joining: bool,
    at: At,
    input: Arc<LatestSample>,
    pub seen: Arc<Mutex<Seen>>,
    watch: Arc<Watch>,
    messages: Arc<Kept>,
    loads: Loads,
    dynamic_slots: u32,
    start: Instant,
    steps: u32,
    /// `steps`, for the sampler.
    step: Arc<AtomicU32>,
    sampler: Option<Sampler>,
    pub expected: Expected,
    /// The regions loaded after each step that changed them.
    held: Vec<(u32, BTreeSet<RegionId>)>,
    pub refusals: Vec<StreamRefusal>,
    readings: Vec<Reading>,
}

impl Run {
    /// Mounts the packs, makes the device and the client's render side on it, and builds the
    /// world, whose first reading is taken before its first step: the floor of every tag.
    pub fn new(setup: Setup<'_>) -> Self {
        let workers = measured_workers();
        figure("frame_workers", workers);
        let executor =
            start_executor(Workers { frame_workers: Some(workers), ..Workers::default() })
                .expect("an executor");
        let platform = Arc::clone(executor.platform());
        let io = Io::start(&*platform, IoConfig::for_platform(&*platform)).unwrap();
        let (loaders, loads) = clocked_loaders();
        let store = Arc::new(Store::new(executor.clone(), io.clone(), loaders).unwrap());
        let step = Arc::new(AtomicU32::new(0));
        let sampler = Sampler::start(Arc::clone(&store), Arc::clone(&step), setup.assets);
        for pack in setup.packs {
            executor.block_on(store.mount(pack)).unwrap();
        }
        store.request_newest(RegionLayout::ID, LoadPriority(u8::MAX));
        executor.block_on(store.settled());
        let Readiness::Ready(layout) = store.newest(RegionLayout::ID) else {
            panic!("the packs publish the layout");
        };
        let layout = layout.downcast::<RegionLayout>().unwrap();
        let rigs = setup
            .characters
            .then(|| rigs::load(&executor, &store, &[rigs::WALKER]).expect("the walker's rig"));

        let cells = layout.entries().iter();
        let cells = cells.map(|entry| (RegionId(entry.region), (entry.x, entry.y))).collect();
        let mut expected = Expected::new(cells, RegionId(0));
        let pinned = expected.region(setup.pinned);
        expected = Expected::new(expected.cells, pinned);
        let join = expected.region(setup.join);
        // The driver asks the late store, which answers as the store does until it is armed.
        let late = Arc::new(Late::new(&store));
        let cooked = CookedWorld { store: Arc::clone(&late) as Arc<dyn AssetResidency>, layout };
        let mut play = (setup.play)(cooked, join).expect("a world over the packs");
        let RegionControl::Anchored { pinned: held, .. } = &mut play.world.regions else {
            panic!("a world over packs is anchored");
        };
        held.insert(pinned);
        // The join waits for the reading of the pinned region alone.
        play.frames = Frames::held(join);

        let messages = Arc::new(Kept::default());
        let watch = Arc::new(Watch::default());
        let device: Arc<dyn Device> =
            Arc::new(WatchedDevice { inner: make_device(&messages), watch: Arc::clone(&watch) });
        identity(&*device);
        let shaders = std::env::var_os("LACTOSE_GPU_SHADERS").expect("LACTOSE_GPU_SHADERS is set");
        let backend = if on_metal() { Backend::Metal } else { Backend::Vulkan };
        let shaders = CookedShaders::read(shaders.as_ref(), backend, true).expect("the stages");
        let input = Arc::new(LatestSample::new());
        let scene = ClientScene { rigs: rigs.as_ref(), ..setup.scene };
        let inner = ClientRender::with_scene(&device, &shaders, &scene, Arc::clone(&input), None)
            .expect("the client's render side");
        drop((rigs, shaders));
        let seen = Arc::new(Mutex::new(Seen::default()));
        let render = Reported { inner, seen: Arc::clone(&seen) };
        let (lane, present) =
            present_thread(&*platform, Box::new(Unshown) as Box<dyn PresentSide>).unwrap();
        let Play { game, world, cooked, frames } = play;
        let shown =
            build_shown(&executor, game, world, Start::Fresh, cooked, Box::new(render), lane)
                .expect("the shown world");
        let floor = live();

        let mut run = Self {
            name: setup.name,
            executor,
            io,
            store,
            late,
            shown: Some(shown),
            present: Some(present),
            frames,
            joining: false,
            at: setup.join,
            input,
            seen,
            watch,
            messages,
            loads,
            dynamic_slots: setup.scene.instances,
            start: Instant::now(),
            steps: 0,
            step,
            sampler: Some(sampler),
            expected,
            held: Vec::new(),
            refusals: Vec::new(),
            readings: Vec::new(),
        };
        run.built(floor);
        run.figure("scene", format!("{:?}", setup.scene.capacities));
        run.figure("scene.dynamic_instances", setup.scene.instances);
        run.figure("scene.lights", setup.scene.lights);
        run
    }

    /// The reading at the driver's build, `tags` as [`live`] gave them there: before the
    /// driver took a hold, looked at one or put a region into a frame.
    fn built(&mut self, tags: ByTag) {
        let stream = self.shown().server().stream();
        let residency = self.store.stats();
        assert_eq!((self.steps, residency.holds), (0, 0), "the floor is read before a hold");
        assert_eq!((stream.looks, stream.entered, stream.resident), (0, 0, 0));
        self.readings.push(Reading {
            name: "built".to_owned(),
            tags,
            residency,
            stream,
            held: BTreeSet::new(),
            let_go: 0,
            pools: None,
            highest: 0,
        });
    }

    pub fn shown(&self) -> &Shown {
        self.shown.as_ref().expect("a world")
    }

    pub fn shown_mut(&mut self) -> &mut Shown {
        self.shown.as_mut().expect("a world")
    }

    fn loaded(&self) -> BTreeSet<RegionId> {
        let server = self.shown().server();
        let regions = self.expected.cells.keys().copied();
        regions.filter(|&region| server.baseline(region).is_some()).collect()
    }

    /// One step and its frame, a tick after the last, no failure in it.
    pub fn step(&mut self) {
        let now = self.start + TICK_PERIOD * self.steps;
        std::thread::sleep(now.saturating_duration_since(Instant::now()));
        self.input.publish(FIXED_SAMPLE);
        self.step.store(self.steps + 1, Ordering::Release);
        let shown = self.shown.take().expect("a world");
        let tick = shown.server().tick();
        if self.joining {
            self.frames.settled(tick);
        }
        let time = FrameTime { now, fraction: FIXED_FRACTION };
        let stepped = shown.step(&self.executor, self.frames.next(tick), time, Some(EXTENT));
        let (next, output, _) = bounded(&self.executor, stepped, "a step").expect("the step");
        assert!(output.failures.is_empty(), "{:?}", output.failures);
        self.refusals.extend(output.refusals);
        self.shown = Some(next);
        self.steps += 1;
        let loaded = self.loaded();
        if self.held.last().is_none_or(|(_, held)| *held != loaded) {
            self.held.push((self.steps, loaded));
        }
    }

    pub fn steps(&mut self, steps: u32) {
        (0..steps).for_each(|_| self.step());
    }

    /// Steps until the world, the driver, the store and the scene have held what they should
    /// for [`QUIET`] steps, nothing under way in any of them.
    pub fn settle(&mut self) {
        let begun = Instant::now();
        let (mut quiet, mut last) = (0, self.store.stats());
        while quiet < QUIET {
            assert!(
                begun.elapsed() < PATIENCE,
                "{}: not settled after {} readings: loaded {} of {}, {:?}, {:?}, refusals {:?}",
                self.name,
                self.readings.len(),
                self.loaded().len(),
                self.expected.loaded.len(),
                self.shown().server().stream(),
                self.store.stats(),
                self.refusals,
            );
            self.step();
            let now = self.store.stats();
            quiet = if now == last && self.settled(&now) { quiet + 1 } else { 0 };
            last = now;
        }
    }

    fn settled(&self, residency: &ResidencyStats) -> bool {
        let (server, expected) = (self.shown().server(), &self.expected);
        let (stream, seen) = (server.stream(), lock(&self.seen));
        residency.in_flight_bytes == 0
            && residency.charged_bytes == residency.resident_bytes
            && self.held.last().is_some_and(|(_, held)| *held == expected.loaded)
            && stream.resident as usize == expected.loaded.len()
            && stream.readmitted == expected.readmitted
            && server.kept().len() == expected.let_go()
            && seen.regions.keys().eq(&expected.loaded)
            && seen.regions.values().all(|region| region.pending == 0)
    }

    /// Lets the join into the next input it may be in, and expects the regions about it.
    pub fn join(&mut self) {
        assert!(self.frames.joined_at().is_none(), "the player joins once");
        let read = self.readings.last().map(|reading| reading.held.len());
        assert_eq!(read, Some(1), "the pinned region is read alone, before the join");
        self.joining = true;
        self.expected.stand(self.at);
    }

    /// Moves the player's row into the region at `to`, a cell away.
    pub fn cross(&mut self, to: At) {
        let (from, steps) = (self.at, (to.0 - self.at.0).abs() + (to.1 - self.at.1).abs());
        assert_eq!(steps, 1, "a border at a time: {from:?} to {to:?}");
        let (from, into) = (self.expected.region(from), self.expected.region(to));
        let world = self.shown_mut().server_mut().simulation_mut().world_mut();
        let mut anchors =
            world.entities_in(from).filter(|&key| world.get::<StreamingAnchor>(key).is_some());
        let player = anchors.next().expect("the player's row in its region");
        assert!(anchors.next().is_none(), "one anchor");
        drop(anchors);
        world.move_to_region(player, into).unwrap();
        self.at = to;
        self.expected.stand(to);
    }

    /// Settles, and reads what is held, as `name`.
    pub fn read(&mut self, name: &str) {
        self.settle();
        let tags = live();
        let server = self.shown().server();
        let (stream, held) = (server.stream(), self.expected.loaded.clone());
        let (let_go, expected) = (server.kept().len(), &self.expected);
        assert!(self.refusals.is_empty(), "refused at generous capacities: {:?}", self.refusals);
        assert_eq!(self.frames.joined_at().is_some(), self.joining, "{name}: the player's join");
        assert_eq!(stream.admitted, expected.admissions + expected.readmitted);
        let seen = lock(&self.seen);
        let (mut admits, mut releases, mut bytes) = (0, 0, 0);
        for call in &seen.calls {
            match call {
                Call::Admit { bytes: queued, .. } => (admits, bytes) = (admits + 1, bytes + queued),
                Call::Release { .. } => releases += 1,
            }
        }
        assert_eq!((admits, bytes), (stream.admitted, stream.admitted_bytes), "the scene's admits");
        assert_eq!(releases, expected.releases + expected.readmitted, "the scene's releases");
        assert_eq!(seen.refused, 0);
        let ends = |status: &RegionStatus| {
            let run = status.block?;
            Some(
                u64::from(run.first.index()) + u64::from(run.count) - u64::from(self.dynamic_slots),
            )
        };
        let highest = seen.regions.values().filter_map(ends).max().unwrap_or(0);
        assert!(
            highest == 0 || seen.regions.values().filter_map(ends).any(|end| end == highest),
            "a region's run ends at the highest slot"
        );
        let pools = seen.memory;
        drop(seen);
        eprintln!("read {name}: {} regions, step {}", held.len(), self.steps);
        let name = name.to_owned();
        let residency = self.store.stats();
        let reading = Reading { name, tags, residency, stream, held, let_go, pools, highest };
        self.readings.push(reading);
    }

    /// The regions loaded after the step `at` and those after the one before it: at a moment
    /// inside a step either may hold.
    fn held_in(&self, at: u32) -> BTreeSet<RegionId> {
        let after = self.held.iter().take_while(|(step, _)| *step <= at);
        let last = |step: u32| {
            let held = after.clone().take_while(|(changed, _)| *changed <= step).last();
            held.map(|(_, held)| held.clone()).unwrap_or_default()
        };
        &last(at) | &last(at.saturating_sub(1))
    }

    fn figure(&self, name: impl Display, value: impl Display) {
        figure(&format!("{}.{name}", self.name), value);
    }

    /// A figure for each reading, in the readings' order.
    fn column<T: Display>(&self, name: impl Display, of: impl Fn(&Reading) -> T) {
        let values: Vec<_> = self.readings.iter().map(|r| of(r).to_string()).collect();
        self.figure(name, format!("[{}]", values.join(", ")));
    }

    /// Stops the sampler, and prints every figure but the events' and the camera's.
    pub fn report(&mut self) {
        let peaks = self.sampler.take().expect("one report").stop();
        self.regions();
        self.tags(&peaks);
        self.assets(&peaks);
        self.pools();
        self.device_set();
    }

    fn regions(&self) {
        let names: Vec<_> = self.readings.iter().map(|r| format!("{:?}", r.name)).collect();
        self.figure("readings", format!("[{}]", names.join(", ")));
        self.column("regions.loaded", |r| r.held.len());
        self.column("regions.let_go", |r| r.let_go);
        self.column("regions.resident_peak", |r| r.stream.resident_peak);
        let most = self.held.iter().map(|(_, held)| held.len()).max().unwrap_or(0);
        self.figure("regions.most_loaded", most);
        let expected = &self.expected;
        self.figure("regions.ever_loaded", expected.ever.len());
        self.figure("admissions", expected.admissions);
        self.figure("admissions.of_a_region_held_before", expected.again);
        self.figure("releases", expected.releases);
        self.figure("frames", lock(&self.seen).frames);
        // For the parent, which has the cooked world: the regions of each reading.
        for reading in &self.readings {
            let regions = reading.held.iter().map(|region| region.0);
            println!("held: {} {}", reading.name.replace(' ', "_"), ids(regions));
        }
    }

    fn tags(&self, peaks: &Peaks) {
        let floor = self.readings[0].tags;
        let set = set_tags();
        for tag in &set {
            let at = *tag as usize;
            self.column(format_args!("tag.{tag:?}.bytes"), |r| r.tags[at]);
            let quotient = |r: &Reading| quotient(r.tags[at], floor[at], r.held.len());
            // The first reading is the floor itself, and gives no quotient.
            self.column(format_args!("tag.{tag:?}.quotient"), |r| r.after_a_frame(quotient(r)));
            let greatest = self.readings[1..].iter().map(quotient).max().unwrap_or(0);
            self.figure(format_args!("tag.{tag:?}.greatest_quotient"), greatest);
            let sampled = peaks.by_tag[at];
            let peak = sampled.beside(self.readings.iter().map(|r| r.tags[at]));
            // The store's bytes stand still at a reading, so the sampler saw those itself.
            if *tag == AllocTag::Asset {
                assert_eq!(peak, sampled.bytes, "the sampler ran to the last reading");
            }
            self.figure(format_args!("tag.{tag:?}.peak_bytes"), peak);
            let beside = self.held_in(sampled.step).len();
            self.figure(format_args!("tag.{tag:?}.peak_regions"), beside);
        }
        let unset = AllocTag::ALL.iter().filter(|tag| !set.contains(tag));
        let unset: Vec<_> = unset.map(|tag| format!("\"{tag:?}\"")).collect();
        self.figure("tags.set_by_nothing", format!("[{}]", unset.join(", ")));
        self.figure("tags.sum.peak_bytes", peaks.sum.bytes);
        self.figure("tags.sum.peak_regions", self.held_in(peaks.sum.step).len());
        for tag in set {
            self.figure(format_args!("tags.sum.at_peak.{tag:?}"), peaks.sum_split[tag as usize]);
        }
        self.figure("sampler.samples", peaks.samples);
        self.figure("sampler.mean_gap_us", micros(peaks.mean_gap));
        self.figure("sampler.longest_gap_us", micros(peaks.longest_gap));
    }

    fn assets(&self, peaks: &Peaks) {
        let last = self.readings.last().expect("a reading").residency;
        assert_eq!((last.refused_resident, last.refused_in_flight), (0, 0), "no load refused");
        self.column("asset.resident_bytes", |r| r.residency.resident_bytes);
        let charged_peak = last.charged_peak;
        let read = self.readings.iter().map(|r| r.residency.charged_bytes);
        let seen = read.chain([peaks.store.charged_bytes]).max().unwrap_or(0);
        assert!(charged_peak >= seen, "the store's peak, {charged_peak}, is no lower than {seen}");
        self.figure("asset.charged_peak", charged_peak);
        self.figure("asset.in_flight_peak", last.in_flight_peak);
        self.column("asset.in_flight_bytes", |r| r.residency.in_flight_bytes);
        self.figure("asset.cancelled", last.cancelled);
        self.figure("asset.at_tag_peak.charged_bytes", peaks.store.charged_bytes);
        self.figure("asset.at_tag_peak.in_flight_bytes", peaks.store.in_flight_bytes);
        let published = peaks.published.iter().map(|id| id.to_bits());
        println!("published: {}", ids(published));
        for (kind, calls) in &*lock(&self.loads) {
            if calls.count > 0 {
                self.figure(format_args!("loader.{kind}.calls"), calls.count);
                self.figure(format_args!("loader.{kind}.longest_us"), micros(calls.longest));
                self.figure(format_args!("loader.{kind}.longest_bytes"), calls.longest_bytes);
            }
        }
    }

    fn pools(&self) {
        let seen = lock(&self.seen);
        let memory = seen.memory.expect("a frame");
        let scene = seen.scene.expect("a frame");
        let none = [scene.refused, scene.overflow_frames, scene.palettes_dropped];
        assert_eq!(none, [0; 3], "nothing refused at generous capacities: {scene:?}");
        let print = |name: &dyn Display, pool: PoolUse| {
            assert_eq!(pool.refused, 0, "{name}: refused at a generous capacity");
            self.figure(format_args!("{name}.capacity"), pool.capacity);
            self.figure(format_args!("{name}.peak"), pool.peak);
        };
        for pool in Pool::ALL {
            print(&format_args!("pool.{pool:?}"), memory.pool(pool));
        }
        let used = |pool: Pool| {
            move |r: &Reading| r.after_a_frame(r.pools.map_or(0, |all| all.pool(pool).used))
        };
        for pool in [Pool::DynamicSlots, Pool::StaticSlots, Pool::Textures, Pool::TextureBytes] {
            self.column(format_args!("pool.{pool:?}.used"), used(pool));
        }
        self.column("static_slots.highest", |r| r.after_a_frame(r.highest));
        for reading in &self.readings[1..] {
            let slots = reading.pools.expect("a frame").pool(Pool::StaticSlots);
            assert!(reading.highest >= slots.used && reading.highest <= slots.capacity);
            if reading.stream.unloaded + reading.stream.readmitted == 0 {
                assert_eq!(reading.highest, slots.peak, "no slot given back yet");
            }
        }
        for (index, pool) in memory.compacted.into_iter().enumerate() {
            if pool.capacity > 0 {
                let pipeline = Pipeline::new(index as u32).expect("a pipeline of the count");
                print(&format_args!("compacted.{pipeline:?}"), pool);
            }
        }
        let (terrain, stats) = seen.terrain.expect("the client registers the terrain");
        assert_eq!(stats.refused, 0, "no tile refused");
        for pool in TerrainPool::ALL {
            print(&format_args!("terrain.{pool:?}"), terrain.pools[pool.index()]);
        }
        self.figure("terrain.tiles.used", terrain.pools[TerrainPool::Tiles.index()].used);
    }

    /// What the description fixes and the content does not: one device's set.
    fn device_set(&self) {
        let seen = lock(&self.seen);
        let memory = seen.memory.expect("a frame");
        let (terrain, _) = seen.terrain.expect("the client registers the terrain");
        let blocks: Vec<u64> = lock(&self.watch.blocks).values().copied().collect();
        let images = lock(&self.watch.images);
        let bytes = |of: &dyn Fn(&&MadeImage) -> bool| -> u64 {
            images.values().filter(of).map(|image| image.bytes).sum()
        };
        let target = |image: &&MadeImage| image.label == "target";
        let targets = images.values().filter(target).count();
        assert!(targets > 0, "the client draws into images of its own");
        // The graph's transients in no block: a request for no memory the device declined.
        let own = bytes(&|image| !image.memoryless) - bytes(&target) - memory.image_bytes;
        let set = [
            ("renderer.device_bytes", memory.device_bytes),
            ("renderer.upload_bytes", memory.upload_bytes),
            ("renderer.readback_bytes", memory.readback_bytes),
            ("renderer.image_bytes", memory.image_bytes),
            ("terrain.device_bytes", terrain.device_bytes),
            ("terrain.upload_bytes", terrain.upload_bytes),
            ("graph.block_bytes", blocks.iter().sum()),
            ("graph.image_bytes", own),
            ("client.image_bytes", bytes(&target)),
        ];
        for (name, bytes) in set {
            self.figure(format_args!("device_set.{name}"), bytes);
        }
        self.figure("device_set.graph.blocks", blocks.len());
        self.figure("device_set.client.images", targets);
        let memoryless = images.values().filter(|image| image.memoryless).count();
        self.figure("device_set.graph.memoryless_images", memoryless);
        self.figure("device_set.sum", set.iter().map(|(_, bytes)| bytes).sum::<u64>());
    }

    /// Prints where the frames were drawn from.
    pub fn camera(&self, pivot: impl Debug, distance: impl Display) {
        self.figure("camera.pivot", format!("{pivot:?}"));
        self.figure("camera.distance", distance);
        self.figure("camera.extent", format!("{} x {}", EXTENT.width, EXTENT.height));
    }

    pub fn event(&self, name: impl Display, value: impl Display) {
        self.figure(format_args!("event.{name}"), value);
    }

    /// The terrain's tiles held after the last frame, and the last frame's characters.
    pub fn drawn(&self) -> (u64, Option<CharacterStats>) {
        let seen = lock(&self.seen);
        let (terrain, _) = seen.terrain.expect("the client registers the terrain");
        (terrain.pools[TerrainPool::Tiles.index()].used, seen.characters)
    }

    /// The last reading's driver counts.
    pub fn stream(&self) -> StreamStats {
        self.shown().server().stream()
    }

    pub fn mount(&self, pack: PathBuf) {
        self.executor.block_on(self.store.mount(pack)).unwrap();
    }

    pub fn stop(mut self) {
        let shown = self.shown.take().expect("a world");
        let stopped = bounded(&self.executor, shown.stop(), "the stop").expect("stopped");
        let present = self.present.take().expect("the present thread");
        drop(bounded(&self.executor, present.stop(), "the present thread's stop"));
        drop(stopped);
        let said = lock(&self.messages.0);
        assert!(said.is_empty(), "the device said: {said:?}");
        self.io.shutdown();
        self.executor.shutdown();
    }
}

fn ids(ids: impl Iterator<Item = u64>) -> String {
    ids.map(|id| id.to_string()).collect::<Vec<_>>().join(",")
}
