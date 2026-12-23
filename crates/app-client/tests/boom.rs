//! The camera's boom held to cooked collision, on `lactose-rhi-null`: the scene `wall` of
//! `tools/scene-gen` cooked in memory, mounted in a store with the client's loaders, and a game
//! of the test's own whose join spawns one row, a transform and a camera rig. Each boom is the
//! figure the scene's stated dimensions give, and the camera the frame latched is
//! `CameraData::orbit` at the boom the same cooked meshes answer, bit for bit. The recheck is
//! held by a render side that publishes another sample between the schedule and the submit.
//!
//! The rule on answers no wall gives is `lactose-presentation`'s `tests/boom.rs`.

use core::f32::consts::{FRAC_PI_2, PI};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lactose_app::{
    Draw, FrameCounts, FrameTime, Game, PresentSide, Region, RegionScene, RenderSide, Rendered,
    Shown, Start, Submitted, TICK_PERIOD, build_shown, start_executor,
};
use lactose_app_client::{
    BOOM_RADIUS, ClientPresent, ClientRender, ClientScene, FIXED_SAMPLE, Frames, LastFrame,
    PACKS_GAME, PROJECTION, Play,
};
use lactose_asset::Store;
use lactose_asset_api::{
    Asset, AssetCatalog, AssetHandle, LoadPriority, PinnedTable, Readiness, UntypedHandle,
    VersionTable,
};
use lactose_core::{PlayerId, Result, StableKey, Tick};
use lactose_ecs::{RegionConfig, RegionId, RegionMode, World, WorldKind};
use lactose_input_host::{LatestSample, RawSample};
use lactose_math::render::RenderPosition;
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{
    Collider, CollisionMesh, PhysicsConfig, Ray, RigidBody, Shape, Transform, Velocity,
    collision_asset,
};
use lactose_platform::{PresentThread, present_thread};
use lactose_present_api::{CameraRig, InstanceSink, PresentFrame};
use lactose_presentation::{BoomCollision, CameraPose, Orbit};
use lactose_renderer::CameraData;
use lactose_rhi_api::{QueuePath, SwapchainDesc};
use lactose_scene_gen::{Walkers, sources};
use lactose_sim::{
    RegionControl, SessionApplier, SessionEvent, Simulation, SimulationBuilder, TickInput,
    TypeTable,
};
use lactose_task::{Executor, JobContext};

use crate::null::{E1, workers};
use crate::packs::region_at;
use crate::scene_turns::{cooked_packs, directory};
use crate::support::{SCENE_LEAST, bounded, lock, null_device, null_shaders, warnings};
use crate::timing::{median, micros, percentile};
use crate::walk;

/// A quarter turn: the eye is at `+X` of the pivot.
const QUARTER: f32 = FRAC_PI_2;

// ---- The game ----

/// A join spawns one row: a camera rig at a place the test moves it from.
struct Rigged;

impl SessionApplier for Rigged {
    fn apply(&mut self, world: &mut World, _: PlayerId, event: SessionEvent) -> Result<()> {
        let SessionEvent::Join { region } = event else { return Ok(()) };
        let key = StableKey::Net(world.allocate_net_id()?);
        let rig = CameraRig::new(Vec3::ZERO, Scalar::from_i32(6));
        world.spawn(key, region, (Transform::IDENTITY, rig))
    }
}

fn rigged() -> Box<dyn SessionApplier> {
    Box::new(Rigged)
}

static BOOM_GAME: Game =
    Game { name: "boom", crates: PACKS_GAME.crates, order: None, sessions: Some(rigged) };

// ---- The render side ----

/// What a test tells the render side between frames, and what it reads of it.
struct Told {
    input: Arc<LatestSample>,
    /// The sample published before each frame's schedule and the one published before its
    /// submit; `None` leaves the slot to the test.
    samples: Mutex<Option<[RawSample; 2]>>,
    /// Let go before the next frame's schedule.
    release: Mutex<Option<RegionId>>,
    /// The camera each frame latched, of those with every region wholly on the device.
    cameras: Mutex<Vec<CameraData>>,
}

/// The client's render side, told and read as [`Told`] says.
struct Watched {
    inner: ClientRender,
    told: Arc<Told>,
}

impl RegionScene for Watched {
    fn admit(&mut self, region: RegionId, assets: &[UntypedHandle]) -> Result<u64> {
        self.inner.admit(region, assets)
    }

    fn release(&mut self, region: RegionId) -> Result<()> {
        self.inner.release(region)
    }

    fn epoch(&self) -> u64 {
        self.inner.epoch()
    }
}

impl RenderSide for Watched {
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
        if let Some(region) = lock(&self.told.release).take() {
            self.inner.release(region)?;
        }
        if let Some([schedule, _]) = *lock(&self.told.samples) {
            self.told.input.publish(schedule);
        }
        self.inner.present(ctx, frame, time)
    }

    fn draw(&mut self, ctx: &mut JobContext<'_>, draw: Draw) -> Result<FrameCounts> {
        self.inner.draw(ctx, draw)
    }

    fn submit(&mut self) -> Result<Submitted> {
        if let Some([_, latch]) = *lock(&self.told.samples) {
            self.told.input.publish(latch);
        }
        let submitted = self.inner.submit()?;
        if let Ok(last) = self.inner.last_frame() {
            lock(&self.told.cameras).push(last.expect("a frame was submitted").camera);
        }
        Ok(submitted)
    }
}

// ---- The run ----

fn at([x, y, z]: [f64; 3]) -> Vec3 {
    Vec3::new(Scalar::from_f64(x), Scalar::from_f64(y), Scalar::from_f64(z))
}

fn sample(yaw: f32, pitch: f32) -> RawSample {
    RawSample { yaw, pitch, ..RawSample::IDLE }
}

/// The pose of a rig of `rest` metres at `pivot`.
fn pose(pivot: [f64; 3], rest: f32) -> CameraPose {
    let at = at(pivot);
    CameraPose { pivot: RenderPosition::from_sim(at), at, rest, boom: rest }
}

/// The camera at `pivot`, turned as `sample` and `boom` metres back.
fn camera(pivot: [f64; 3], sample: &RawSample, boom: f32) -> CameraData {
    let pivot = RenderPosition::from_sim(at(pivot));
    CameraData::orbit(pivot, sample.yaw, sample.pitch, boom, PROJECTION, E1)
}

/// The bits of `camera`: equality of floats takes a negative zero for zero.
fn bits(camera: &CameraData) -> [u8; 80] {
    camera.to_bytes()
}

/// The collision `store` has published of `region`.
fn collision(store: &Store, region: RegionId) -> UntypedHandle {
    let newest = store.newest(collision_asset(region).id());
    let Readiness::Ready(mesh) = newest else { panic!("{region:?} has no collision") };
    mesh
}

/// Loads the collision of `regions`, where no world has asked for it.
fn load(executor: &Executor, store: &Store, regions: &[RegionId]) {
    for &region in regions {
        store.request_newest(collision_asset(region).id(), LoadPriority(u8::MAX));
    }
    executor.block_on(store.settled());
}

/// The table of `regions`, from what `store` has published.
fn table(store: &Store, regions: &[RegionId]) -> BoomCollision {
    let mut table = BoomCollision::new();
    for &region in regions {
        table.admit(region, &[collision(store, region)]).expect("a loaded mesh");
    }
    table
}

/// A shown world over the cooked `wall` with both its regions pinned, stepped a joined frame at
/// a time.
struct Run {
    executor: Executor,
    store: Arc<Store>,
    dir: PathBuf,
    /// The regions at the cells (0, 0), which has the wall, and (1, 0).
    regions: [RegionId; 2],
    shown: Option<Shown>,
    present: PresentThread<Box<dyn PresentSide>>,
    frames: Frames,
    told: Arc<Told>,
    start: Instant,
    steps: u32,
}

impl Run {
    /// The run over `scene`, once the scene has admitted `admitted` regions and the row is there.
    fn new(name: &str, scene: &ClientScene<'_>, admitted: u64) -> Self {
        let executor = start_executor(workers()).expect("an executor");
        let dir = directory(name);
        let (store, cooked, _io) = cooked_packs(&executor, sources("wall").unwrap(), &[], &dir);
        let regions = [[0, 0], [1, 0]].map(|cell| region_at(&cooked, cell));
        let play = Play::over_packs(cooked, regions[0]).expect("the layout names the region");
        let Play { mut world, cooked, frames, .. } = play;
        let RegionControl::Anchored { pinned, .. } = &mut world.regions else {
            panic!("a streamed world");
        };
        pinned.extend(regions);
        let (device, _control, _said) = null_device(SCENE_LEAST);
        let swapchain = device.create_swapchain(&SwapchainDesc { extent: E1 }).unwrap();
        let shaders = null_shaders();
        let input = Arc::new(LatestSample::new());
        let shared = Arc::clone(&input);
        let inner = ClientRender::with_scene(&device, &shaders, scene, shared, Some(E1)).unwrap();
        let told = Arc::new(Told {
            input,
            samples: Mutex::default(),
            release: Mutex::default(),
            cameras: Mutex::default(),
        });
        let render = Box::new(Watched { inner, told: Arc::clone(&told) });
        let present = ClientPresent::new(Arc::clone(&device), swapchain, &shaders).unwrap();
        let platform = Arc::clone(executor.platform());
        let present = Box::new(present) as Box<dyn PresentSide>;
        let (lane, present) = present_thread(&*platform, present).unwrap();
        let shown = build_shown(&executor, &BOOM_GAME, world, Start::Fresh, cooked, render, lane);
        let mut run = Self {
            executor,
            store,
            dir,
            regions,
            shown: Some(shown.expect("the shown world")),
            present,
            frames,
            told,
            start: Instant::now(),
            steps: 0,
        };
        while run.shown().server().stream().admitted < admitted || run.rig().is_none() {
            run.step();
            assert!(run.steps < 5_000, "waited in vain: {:?}", run.shown().server().stream());
            std::thread::sleep(Duration::from_millis(1));
        }
        run
    }

    /// The run over the client's own scene.
    fn packs(name: &str) -> Self {
        Self::new(name, &ClientScene::PACKS, 2)
    }

    fn shown(&self) -> &Shown {
        self.shown.as_ref().expect("a shown world")
    }

    /// The row the join spawned.
    fn rig(&self) -> Option<StableKey> {
        let world = self.shown().server().simulation().world();
        self.shown().server().baseline(self.regions[0])?;
        world.entities_in(self.regions[0]).find(|&key| world.get::<CameraRig>(key).is_some())
    }

    /// One step and its frame, which publishes no sample.
    fn step(&mut self) -> Rendered {
        let shown = self.shown.take().expect("a shown world");
        let input = self.frames.next(shown.server().tick());
        let now = self.start + TICK_PERIOD * self.steps;
        let stepped = shown.step(&self.executor, input, FrameTime { now, fraction: 0.5 }, Some(E1));
        let (shown, output, rendered) =
            bounded(&self.executor, stepped, "a step").expect("the step");
        assert!(output.failures.is_empty(), "step {}: {:?}", self.steps, output.failures);
        self.shown = Some(shown);
        self.steps += 1;
        rendered
    }

    /// Moves the row to `pivot` with a rest length of `rest`.
    fn place(&mut self, pivot: [f64; 3], rest: f32) {
        let key = self.rig().expect("the row");
        let server = self.shown.as_mut().expect("a shown world").server_mut();
        let world = server.simulation_mut().world_mut();
        world.insert(key, Transform::at(at(pivot))).unwrap();
        let rest = Scalar::from_f64(f64::from(rest));
        world.insert(key, CameraRig::new(Vec3::ZERO, rest)).unwrap();
    }

    /// Steps until `frames` more frames have been submitted, the pair of the last of them of two
    /// ticks since the call, and returns its camera.
    fn drawn(&mut self, frames: usize) -> CameraData {
        lock(&self.told.cameras).clear();
        let first = self.steps;
        while lock(&self.told.cameras).len() < frames {
            self.step();
            assert!(self.steps - first < 5_000, "no frame is submitted");
        }
        *lock(&self.told.cameras).last().expect("a frame")
    }

    /// The camera of a frame whose schedule reads the first of `samples` and whose latch the
    /// second, with the row at `pivot`.
    fn shot(&mut self, pivot: [f64; 3], samples: [RawSample; 2], rest: f32) -> CameraData {
        self.place(pivot, rest);
        *lock(&self.told.samples) = Some(samples);
        self.drawn(4)
    }

    /// Ends the run, and returns its last frame.
    fn stop(mut self) -> LastFrame {
        let shown = self.shown.take().expect("a shown world");
        let stopped = bounded(&self.executor, shown.stop(), "the stop").expect("stopped");
        drop(bounded(&self.executor, self.present.stop(), "the present thread's stop"));
        let render: &dyn std::any::Any = &*stopped.render;
        let render: &Watched = render.downcast_ref().expect("the render side");
        let last = render.inner.last_frame().expect("read").expect("a last frame");
        drop((stopped, self.store));
        self.executor.shutdown();
        walk::cleared(&self.dir);
        last
    }
}

// ---- The wall ----

/// One case over `wall`: where the pivot is, how the camera is turned, and the boom the scene's
/// dimensions give, within `bound` metres; a bound of zero is bit for bit.
struct Case {
    name: &'static str,
    pivot: [f64; 3],
    yaw: f32,
    pitch: f32,
    rest: f32,
    boom: f64,
    bound: f64,
}

/// A case at a level pitch and a rest length of 6 m, within a millimetre.
const LEVEL: Case =
    Case { name: "", pivot: [0.0; 3], yaw: 0.0, pitch: 0.0, rest: 6.0, boom: 6.0, bound: 0.001 };

/// The first case's pivot: 2.875 m before the wall's face at z = 15.875.
const BEFORE: [f64; 3] = [16.0, 1.5, 13.0];

/// The pivot 0.175 m before that face: inside the sphere's radius and outside half of it.
const TOUCHING: [f64; 3] = [16.0, 1.5, 15.7];

/// Every case with both regions held. The boxes and the floors are those of
/// `tools/scene-gen/README.md`, "The wall"; the sphere is 0.25 m.
const CASES: [Case; 10] = [
    Case { name: "the wall's face", pivot: BEFORE, boom: 2.625, ..LEVEL },
    Case { name: "along the wall", pivot: BEFORE, yaw: QUARTER, bound: 0.0, ..LEVEL },
    // 1.25 / sin(0.5).
    Case { name: "the floor", pivot: BEFORE, pitch: 0.5, boom: 2.607_287, ..LEVEL },
    Case {
        name: "the wall's end, in the other region",
        pivot: [33.0, 1.5, 16.0],
        yaw: -QUARTER,
        rest: 14.0,
        boom: 12.75,
        ..LEVEL
    },
    // The line runs into the face past the wall's end, where the ray meets nothing: half the
    // sphere meets it 0.05 / sin(0.2) along.
    Case {
        name: "touching, past the wall's end",
        pivot: [19.5, 1.5, 15.7],
        yaw: QUARTER - 0.2,
        boom: 0.251_67,
        bound: 0.005,
        ..LEVEL
    },
    Case { name: "touching the floor", pivot: [16.0, 0.2, 13.0], boom: 2.625, ..LEVEL },
    Case {
        name: "half the sphere touching, away",
        pivot: [16.0, 1.5, 15.8],
        yaw: PI,
        bound: 0.0,
        ..LEVEL
    },
    Case { name: "touching, into the wall", pivot: TOUCHING, boom: 0.0, bound: 0.0, ..LEVEL },
    Case { name: "touching, away", pivot: TOUCHING, yaw: PI, bound: 0.0, ..LEVEL },
    Case { name: "touching, along", pivot: TOUCHING, yaw: -QUARTER, bound: 0.0, ..LEVEL },
];

/// The case of the wall's end, once its region is let go: the ray and the spheres meet nothing.
const RELEASED: Case = Case { name: "its region let go", boom: 14.0, bound: 0.0, ..CASES[3] };

impl Case {
    /// The boom of the case by `table`, held to its figure.
    fn expected(&self, table: &BoomCollision) -> f32 {
        let orbit = Orbit { yaw: self.yaw, pitch: self.pitch };
        let boom = table.boom(&pose(self.pivot, self.rest), orbit, BOOM_RADIUS);
        let off = (f64::from(boom) - self.boom).abs();
        println!("{}: {boom} m, {:.1e} m off {}", self.name, off, self.boom);
        assert!(off <= self.bound, "{}: {boom} m is not {}", self.name, self.boom);
        boom
    }

    /// The case shown by `run` is the camera at the boom `table` answers.
    fn shown(&self, run: &mut Run, table: &BoomCollision) {
        let sample = sample(self.yaw, self.pitch);
        let latched = run.shot(self.pivot, [sample; 2], self.rest);
        let expected = camera(self.pivot, &sample, self.expected(table));
        assert_eq!(bits(&latched), bits(&expected), "{}", self.name);
    }
}

/// Each case's boom is the figure the scene gives, and the camera the client latches is at it;
/// a region let go is asked no more, and the boom is whole again.
#[test]
fn the_boom_is_held_to_the_cooked_wall() {
    let mut run = Run::packs("boom_wall");
    let both = table(&run.store, &run.regions);
    for case in &CASES {
        case.shown(&mut run, &both);
    }
    // Half the radius from the face, whatever the figure's own bound.
    let along = f64::from(CASES[4].expected(&both)) * f64::from(CASES[4].yaw).cos();
    let eye = 15.875 - (CASES[4].pivot[2] + along);
    assert!((eye - 0.125).abs() < 0.001, "the eye is {eye} m from the face");

    let [wall, floor] = run.regions;
    *lock(&run.told.release) = Some(wall);
    let left = table(&run.store, &[floor]);
    RELEASED.shown(&mut run, &left);
    run.stop();
}

/// The latch's boom is the latch's sample's: with another sample published between the schedule
/// and the submit, the frame's camera is that sample's at that sample's boom, which is longer
/// than the schedule's one way and shorter the other. In a build with debug assertions the
/// readback's view is held to the same camera.
#[test]
fn a_sample_newer_than_the_schedule_s_is_latched_with_its_own_boom() {
    let mut run = Run::packs("boom_recheck");
    let both = table(&run.store, &run.regions);
    let [into, along] = [&CASES[0], &CASES[1]];
    for (schedule, latch) in [(into, along), (along, into)] {
        let samples = [schedule, latch].map(|case| sample(case.yaw, case.pitch));
        let latched = run.shot(BEFORE, samples, 6.0);
        let expected = camera(BEFORE, &samples[1], latch.expected(&both));
        assert_eq!(bits(&latched), bits(&expected), "{} to {}", schedule.name, latch.name);
    }
    run.stop();
}

/// Once its rig's row is gone the camera keeps its pose, and the boom is rechecked for each
/// frame's own sample against the regions held then.
#[test]
fn a_kept_pose_is_rechecked() {
    let mut run = Run::packs("boom_kept");
    let both = table(&run.store, &run.regions);
    let (into, along) = (sample(0.0, 0.0), sample(QUARTER, 0.0));
    let held = bits(&camera(BEFORE, &into, CASES[0].expected(&both)));
    assert_eq!(bits(&run.shot(BEFORE, [into; 2], 6.0)), held);
    let key = run.rig().expect("the row");
    let server = run.shown.as_mut().expect("a shown world").server_mut();
    server.simulation_mut().world_mut().despawn(key).unwrap();
    *lock(&run.told.samples) = Some([into, along]);
    assert_eq!(bits(&run.drawn(4)), bits(&camera(BEFORE, &along, 6.0)));
    assert!(run.rig().is_none());
    *lock(&run.told.samples) = Some([along, into]);
    assert_eq!(bits(&run.drawn(4)), held);
    *lock(&run.told.release) = Some(run.regions[0]);
    assert_eq!(bits(&run.drawn(4)), bits(&camera(BEFORE, &into, 6.0)));
    run.stop();
}

/// Stops the publisher when dropped, so that a panic on the test's thread fails the test
/// instead of leaving the scope joining a thread that never ends.
struct Stop<'a>(&'a AtomicBool);

impl Drop for Stop<'_> {
    fn drop(&mut self) {
        // Relaxed: the flag carries no other memory, and the scope joins every thread.
        self.0.store(true, Ordering::Relaxed);
    }
}

/// While a thread publishes one sample and then the other into the shared slot as fast as it
/// can, every frame's camera is one of them at its own boom: the latch reads a slot no other
/// thread publishes to, so it reads the sample the boom was cast for.
#[test]
fn the_latch_reads_the_sample_the_boom_was_cast_for() {
    let mut run = Run::packs("boom_slot");
    let both = table(&run.store, &run.regions);
    let samples = [&CASES[0], &CASES[1]].map(|case| sample(case.yaw, case.pitch));
    let cameras = [0, 1].map(|at| bits(&camera(BEFORE, &samples[at], CASES[at].expected(&both))));
    // The row in place before the first frame that is held to it.
    run.shot(BEFORE, [samples[0]; 2], 6.0);
    *lock(&run.told.samples) = None;
    let (input, stop) = (Arc::clone(&run.told.input), AtomicBool::new(false));
    std::thread::scope(|scope| {
        let stopping = Stop(&stop);
        // The run publishes nothing itself, so this is the slot's one publisher.
        scope.spawn(|| {
            while !stop.load(Ordering::Relaxed) {
                samples.iter().for_each(|&sample| input.publish(sample));
            }
        });
        run.drawn(256);
        drop(stopping);
    });
    let mut seen = [0; 2];
    for latched in lock(&run.told.cameras).iter() {
        let row = cameras.iter().position(|camera| *camera == bits(latched));
        seen[row.unwrap_or_else(|| panic!("neither sample's camera: {latched:?}"))] += 1;
    }
    println!("{seen:?} frames of each sample");
    run.stop();
}

// ---- The table ----

/// A region the renderer refuses holds no boom, and its neighbour, admitted, holds its own.
#[test]
fn a_region_the_renderer_refuses_holds_no_boom() {
    // Room for the one instance of the region (1, 0), and not for the two of (0, 0).
    let mut scene = ClientScene::PACKS;
    scene.capacities.static_instances = 1;
    let mut run = Run::new("boom_refused", &scene, 1);
    let [wall, floor] = run.regions;
    assert_eq!(run.shown().server().stream().admitted, 1);
    let one = table(&run.store, &[floor]);
    // Both pivots, whose boom the wall would shorten.
    RELEASED.shown(&mut run, &one);
    Case { boom: 6.0, bound: 0.0, ..CASES[0] }.shown(&mut run, &one);
    // The floor of the region that is held.
    let floor = Case { name: "its neighbour's floor", pivot: [48.0, 1.5, 13.0], ..CASES[2] };
    floor.shown(&mut run, &one);
    let stream = run.shown().server().stream();
    assert_eq!((stream.admitted, stream.refused_scene), (1, 1), "{wall:?}: {stream:?}");
    run.stop();
}

/// A set whose collision cannot be read is admitted by the client all the same, as the renderer
/// answers it, and said once with the region and why.
#[test]
fn a_collision_that_cannot_be_read_is_said_and_its_region_is_admitted() {
    let mut run = Run::packs("boom_unread");
    let region = run.regions[0];
    run.drawn(4);
    let regions = run.stop().streamed.expect("a frame over a scene").regions;
    let set = regions.into_iter().find(|lines| lines.region == region).expect("it is held").assets;
    let id = collision_asset(region).id();
    let mut unread = set.clone();
    let mesh = unread.iter_mut().find(|handle| handle.id() == id).expect("its collision");
    *mesh = UntypedHandle::from_index(id, mesh.version(), CollisionMesh::KIND);

    let (device, _control, _said) = null_device(SCENE_LEAST);
    let (input, scene) = (Arc::new(LatestSample::new()), &ClientScene::PACKS);
    let mut render =
        ClientRender::with_scene(&device, &null_shaders(), scene, input, None).unwrap();
    let (admitted, said) = warnings(|| render.admit(region, &set));
    let bytes = admitted.expect("admitted");
    assert_eq!(said, "");
    render.release(region).expect("let go");
    let (admitted, said) = warnings(|| render.admit(region, &unread));
    assert_eq!(admitted.expect("admitted all the same"), bytes);
    assert_eq!(said.lines().count(), 1, "{said}");
    assert!(said.contains(&region.0.to_string()) && said.contains("Unsupported"), "{said}");
    assert!(render.renderer().regions().any(|(held, _)| held == region));
}

/// The boom's radius is past every corner of the near rectangle, at the extents the client is
/// shown at and to an aspect of four.
#[test]
fn the_radius_is_past_the_near_rectangle_s_corners() {
    let corner = |aspect: f64| {
        let tan = (f64::from(PROJECTION.fov_y) / 2.0).tan();
        f64::from(PROJECTION.near) * (1.0 + tan * tan * (1.0 + aspect * aspect)).sqrt()
    };
    for (aspect, stated) in [(16.0 / 9.0, 0.150), (32.0 / 9.0, 0.225), (4.0, 0.246)] {
        let corner = corner(aspect);
        assert!((corner - stated).abs() < 0.0005, "{corner} m at {aspect}");
        assert!(corner < BOOM_RADIUS.to_f64(), "{corner} m at {aspect}");
    }
}

/// A pivot exactly on a triangle is outside the rule: its boom is only within zero and the rest
/// length. What the pinned backend answers is printed.
#[test]
fn a_pivot_on_a_triangle_has_a_boom_within_its_rest_length() {
    let executor = start_executor(workers()).expect("an executor");
    let dir = directory("boom_on");
    let (store, cooked, _io) = cooked_packs(&executor, sources("wall").unwrap(), &[], &dir);
    let region = region_at(&cooked, [0, 0]);
    load(&executor, &store, &[region]);
    let table = table(&store, &[region]);
    let pose = pose([16.5, 1.5, 15.875], 6.0);
    for (name, yaw) in [("into", 0.0), ("away", PI), ("along", QUARTER), ("slant", 0.7)] {
        let boom = table.boom(&pose, Orbit { yaw, pitch: 0.0 }, BOOM_RADIUS);
        println!("on the wall's face, {name}: {boom} m");
        assert!((0.0..=6.0).contains(&boom), "{name}: {boom}");
    }
    drop((store, cooked));
    executor.shutdown();
    walk::cleared(&dir);
}

// ---- Beside a world that steps ----

/// The fewest ticks the world is hashed at, its first among them: enough for the ball to reach
/// the wall.
const STEPPED: usize = 90;

/// A server world on Rapier with `mesh` bound as `region`'s collision, and a ball rolling over
/// its floor to the wall.
fn stepping_world(executor: &Executor, region: RegionId, mesh: &UntypedHandle) -> Simulation {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().unwrap();
    let backend = lactose_physics_rapier::backend(pool);
    let typed: AssetHandle<CollisionMesh> = mesh.clone().downcast().unwrap();
    let config =
        PhysicsConfig { region_collision_bytes: typed.cooked_len(), ..PhysicsConfig::default() };
    let mut types = TypeTable::new();
    lactose_physics_api::register_types(&mut types).unwrap();
    let mut simulation = SimulationBuilder::new(WorldKind::Server, types)
        .setup(move |world| lactose_physics_api::setup(world, backend, config))
        .systems(lactose_physics_api::register_systems)
        .build()
        .unwrap();
    let world = simulation.world_mut();
    world.create_region(RegionConfig { id: region, seed: 1, mode: RegionMode::Simulated }).unwrap();
    let key = StableKey::Net(world.allocate_net_id().unwrap());
    let velocity = Velocity { linear: at([0.0, 0.0, 6.0]), ..Velocity::ZERO };
    let ball = Collider::new(Shape::sphere(Scalar::HALF));
    let row = (Transform::at(at([16.0, 1.0, 10.0])), velocity, RigidBody::dynamic(), ball);
    world.spawn(key, region, row).unwrap();
    let versions = VersionTable::from_iter([(mesh.id(), mesh.version())]);
    let table = PinnedTable::from_handles(versions, vec![mesh.clone()]).unwrap();
    let input = TickInput { assets: [(region, table)].into_iter().collect(), ..Default::default() };
    executor.block_on(simulation.step(executor, input)).unwrap()
}

/// The world's hash and its physics snapshot's after a tick.
fn hashes(simulation: &Simulation) -> (Tick, u64, u64) {
    let physics = lactose_physics_api::snapshot(simulation.world()).unwrap().hash();
    (simulation.tick(), simulation.hash().unwrap(), physics)
}

/// A thread asks the boom of every case while a world bound to the same mesh steps: each answer
/// is the quiet one, and the world's hashes are those of a run with no reader. The stepping
/// thread makes an epoch odd for the whole of each tick, and the reader counts a boom it asked
/// between two equal odd readings of it: one asked wholly inside a tick. The world steps until
/// there is one, and a quiet world then steps as many ticks. That no boom can read the world is
/// by type: the table holds asset handles, and none of its functions takes a world, a resource
/// or a `Physics`.
#[test]
fn a_boom_is_asked_while_a_world_steps_on_its_mesh() {
    let executor = start_executor(workers()).expect("an executor");
    let dir = directory("boom_steps");
    let (store, cooked, _io) = cooked_packs(&executor, sources("wall").unwrap(), &[], &dir);
    let region = region_at(&cooked, [0, 0]);
    load(&executor, &store, &[region]);
    let mesh = collision(&store, region);
    let table = table(&store, &[region]);
    let boom = |case: &Case| {
        let orbit = Orbit { yaw: case.yaw, pitch: case.pitch };
        table.boom(&pose(case.pivot, case.rest), orbit, BOOM_RADIUS).to_bits()
    };
    let alone = CASES.each_ref().map(boom);
    let tick =
        |world: Simulation| executor.block_on(world.step(&executor, TickInput::default())).unwrap();

    let mut world = stepping_world(&executor, region, &mesh);
    let mut asked = vec![hashes(&world)];
    let (stop, began) = (AtomicBool::new(false), AtomicBool::new(false));
    let (epoch, inside) = (AtomicU64::new(0), AtomicUsize::new(0));
    let world = std::thread::scope(|scope| {
        let stopping = Stop(&stop);
        scope.spawn(|| {
            // Relaxed, as every access to the flags and to `inside`: each is read for its own
            // value alone, and publishes no other memory.
            while !stop.load(Ordering::Relaxed) {
                for (case, alone) in CASES.iter().zip(alone) {
                    // SeqCst gives one total order of the bumps and the reads.
                    let before = epoch.load(Ordering::SeqCst);
                    let answer = boom(case);
                    let after = epoch.load(Ordering::SeqCst);
                    assert_eq!(answer, alone, "{}", case.name);
                    let whole = before == after && before % 2 == 1;
                    inside.fetch_add(usize::from(whole), Ordering::Relaxed);
                }
                began.store(true, Ordering::Relaxed);
            }
        });
        // The reader's own failure ends its loop: the scope's join carries it here.
        let since = Instant::now();
        while !began.load(Ordering::Relaxed) && since.elapsed() < Duration::from_secs(10) {
            std::thread::yield_now();
        }
        // On past the ball's ticks until a boom falls inside one, however the threads are run.
        let (since, most) = (Instant::now(), Duration::from_secs(60));
        while asked.len() < STEPPED
            || (inside.load(Ordering::Relaxed) == 0 && since.elapsed() < most)
        {
            epoch.fetch_add(1, Ordering::SeqCst);
            world = tick(world);
            epoch.fetch_add(1, Ordering::SeqCst);
            asked.push(hashes(&world));
        }
        drop(stopping);
        world
    });
    let mut quiet_world = stepping_world(&executor, region, &mesh);
    let mut quiet = vec![hashes(&quiet_world)];
    while quiet.len() < asked.len() {
        quiet_world = tick(quiet_world);
        quiet.push(hashes(&quiet_world));
    }
    drop(quiet_world);
    assert_eq!(asked, quiet, "the stepping world's hashes, tick for tick");
    let inside = inside.into_inner();
    println!("{inside} booms asked wholly inside one of {} ticks", asked.len() - 1);
    assert!(inside > 0, "no boom was asked wholly inside a tick");
    assert_eq!(CASES.each_ref().map(boom), alone);
    // The ball met the wall's face, a radius before it.
    let rows = world.world();
    let ball = rows.entities_in(region).next().expect("the ball");
    let place = rows.get::<Transform>(ball).expect("its place").translation;
    println!("the ball is at {place:?}");
    assert!(place.y > Scalar::ZERO && place.z < Scalar::from_f64(15.5), "{place:?}");
    drop((world, store, cooked));
    executor.shutdown();
    walk::cleared(&dir);
}

// ---- The cost ----

/// The booms timed of each pose.
const TIMED: u32 = 10_000;

/// What the boom costs over the walk's sixteen meshes, as steering with no budget: the
/// schedule's casts, one call of `BoomCollision::boom`, and the latch's recheck, the same call
/// with the read of the sample before it and its publication after, each over a turn of the
/// camera about the walk's rig at the fixed pitch and at a level one, and about a pivot that
/// touches the ground. The median, the 99th percentile and the worst are printed, never
/// asserted, with the count of casts.
///
/// `cargo nextest run -p lactose-app-client --run-ignored only --cargo-profile release
/// --no-capture -E 'test(/boom::the_walk_s_boom/)'`
#[test]
#[ignore = "a measurement, run by hand in release: timings are reported"]
fn the_walk_s_boom_is_timed() {
    let executor = start_executor(workers()).expect("an executor");
    let dir = directory("boom_walk");
    let (store, cooked) = walk::cooked(&executor, &dir);
    let regions: Vec<_> = cooked.layout.entries().iter().map(|e| RegionId(e.region)).collect();
    load(&executor, &store, &regions);
    let table = table(&store, &regions);
    let meshes: Vec<AssetHandle<CollisionMesh>> =
        regions.iter().map(|&region| collision(&store, region).downcast().unwrap()).collect();

    let middle = f64::from(Walkers::SIDE) / 2.0;
    let rig = [middle, 12.0, middle];
    let down = Ray::new(at(rig), -Vec3::Y, Scalar::from_i32(100));
    let ground = meshes.iter().filter_map(|mesh| mesh.cast_ray(&down)).map(|hit| hit.distance);
    let ground = ground.map(Scalar::to_f64).fold(f64::INFINITY, f64::min);
    println!("the ground is {ground:.3} m under the rig");
    // Between half the radius and the radius over the ground: every sort of cast is made.
    let low = [middle, 12.0 - ground + 0.2, middle];

    let (shared, own) = (LatestSample::new(), LatestSample::new());
    for (name, pivot, pitch) in [
        ("the walk's rig, the fixed pitch", rig, FIXED_SAMPLE.pitch),
        ("the walk's rig, level", rig, 0.0),
        ("0.2 m over the ground, level", low, 0.0),
    ] {
        let pose = pose(pivot, 48.0);
        let turn = |step: u32| sample(step as f32 / TIMED as f32 * 2.0 * PI, pitch);
        let touched = meshes.iter().filter(|mesh| {
            let back = -Orbit::of(&turn(0)).forward();
            let hit = mesh.cast_sphere(pose.at, BOOM_RADIUS, back, Scalar::from_i32(48));
            hit.is_some_and(|hit| hit.distance == Scalar::ZERO)
        });
        let touched = touched.count();
        let casts = meshes.len() + 2 * touched;
        let (mut schedule, mut recheck) = (Vec::new(), Vec::new());
        let (mut least, mut most) = (f32::INFINITY, 0.0_f32);
        for step in 0..TIMED {
            let orbit = Orbit::of(&turn(step));
            let started = Instant::now();
            let boom = std::hint::black_box(table.boom(&pose, orbit, BOOM_RADIUS));
            schedule.push(started.elapsed());
            (least, most) = (least.min(boom), most.max(boom));

            shared.publish(turn(step));
            let started = Instant::now();
            let sample = shared.read();
            let again = std::hint::black_box(table.boom(&pose, Orbit::of(&sample), BOOM_RADIUS));
            own.publish(sample);
            recheck.push(started.elapsed());
            assert_eq!(again.to_bits(), boom.to_bits());
        }
        println!(
            "{name}: {} meshes, {touched} touched, {casts} casts, booms {least:.2} to {most:.2} m",
            meshes.len()
        );
        for (what, mut spans) in [("schedule", schedule), ("recheck", recheck)] {
            spans.sort_unstable();
            let (p99, worst) = (percentile(&spans, 0.99), spans[spans.len() - 1]);
            let half = micros(median(spans));
            println!(
                "  {what}: median {half} us, p99 {} us, worst {} us",
                micros(p99),
                micros(worst)
            );
        }
    }
    drop((meshes, store, cooked));
    executor.shutdown();
    walk::cleared(&dir);
}
