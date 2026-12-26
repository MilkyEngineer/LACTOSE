//! A run of the walk on `lactose-rhi-null` ([`Play::walk_fixed`]): the scene `walkers` of
//! `tools/scene-gen` cooked in memory, its simulation assets in a pack beside, and the client's
//! render side made with the rigs [`rigs::load`] gives. Every walker is posed at the fraction
//! and on the pair its frame shows, its palette reaches the renderer before the frame that
//! draws it is prepared, and those there is no room for are counted and said once. The same
//! holds once the walkers' region was released and admitted again; `recovery.rs` runs them
//! across a lost device.
//!
//! Null runs no shader, so it skins and draws nothing. The two comparisons of a device's frame
//! (`reference::skin`, `reference::walk`) are held here to frames made from the host's own
//! answers, and must refuse each of the ways such a frame can be wrong; what a device gives
//! them is `cargo xtask gpu --client`'s (`README.md`, "What proves it").

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use game_sim::walk::{self, Walker};
use lactose_anim::{AnimState, StateKey, StateMachine, StateMachineLoader};
use lactose_app::{
    CookedWorld, Draw, FrameCounts, FrameTime, PresentSide, Region, RegionScene, RenderSide,
    Rendered, Shown, Start, Submitted, TICK_PERIOD, build_shown, start_executor,
};
use lactose_app_client::reference::cull::{self, Culled};
use lactose_app_client::reference::skin;
use lactose_app_client::reference::walk::{
    self as crowd_picture, Picture, SEEN, Shown as Held, compare, picture,
};
use lactose_app_client::rigs::{self, CharacterRig, WALKER};
use lactose_app_client::{
    CharacterPose, CharacterStats, ClientPresent, ClientRender, ClientScene, FIXED_FRACTION,
    FIXED_SAMPLE, Frames, LastFrame, PROJECTION, Play, SkinCounts, StreamedFrame, WALK_EXTENT,
    WALK_JOIN, WALK_SCHEDULE,
};
use lactose_asset::Store;
use lactose_asset_api::{
    Asset, AssetCatalog, AssetHandle, AssetId, AssetRef, Loader, Readiness, UntypedHandle,
};
use lactose_core::{ErrorKind, PlayerId, Result, StableKey};
use lactose_ecs::{RegionId, WorldKind};
use lactose_input_host::{LatestSample, RawSample};
use lactose_math::render::RenderPosition;
use lactose_math::{Scalar, Vec3};
use lactose_platform::PresentThread;
use lactose_present_api::{InstanceSink, PresentFrame};
use lactose_presentation::{HandOver, PoseCounts, Poses, RenderRig, RenderRigs};
use lactose_renderer::{
    BoneTransform, CameraData, InstancePlace, LightStats, Mesh, SceneInstance, Vertex,
};
use lactose_rhi_api::{Extent, QueuePath, SwapchainDesc};
use lactose_scene_gen::{Walkers, pack, sources};
use lactose_sim::{SessionEvent, TickInput};
use lactose_task::{Executor, JobContext};
use lactose_terrain::HeightTile;

use crate::null::{E1, workers};
use crate::scene_turns::{cooked_packs, directory};
use crate::support::{SCENE_LEAST, Said, bounded, lock, null_device, null_shaders, warnings};

pub(crate) const CROWD: u32 = walk::WALKERS;

/// Each walker posed and handed over in a frame, and each skinned.
pub(crate) const WHOLE: (PoseCounts, HandOver, SkinCounts) = (
    PoseCounts { posed: CROWD, unrigged: 0, unclipped: 0 },
    HandOver { handed: CROWD, exhausted: 0 },
    SkinCounts { palettes: CROWD as u64, dropped: 0, unskinned: 0 },
);

/// The walkers in their region of `shown`'s world: none where it is not loaded.
pub(crate) fn walkers(shown: &Shown) -> usize {
    let (region, world) = (RegionId(Walkers::region()), shown.server().simulation().world());
    let rows = || world.entities_in(region).filter(|&key| world.get::<Walker>(key).is_some());
    if shown.server().baseline(region).is_some() { rows().count() } else { 0 }
}

/// Removes `dir`, a [`directory`], and the one of its name where no other process has one there.
pub(crate) fn cleared(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
    let _ = dir.parent().map(std::fs::remove_dir);
}

/// What `--packs DIR` mounts for the walk, from `dir`: the scene's cook, and its simulation pack.
pub(crate) fn cooked(executor: &Executor, dir: &Path) -> (Arc<Store>, CookedWorld) {
    let beside = [("scene-sim.pack", pack("walkers").unwrap())];
    let sources = sources("walkers").unwrap();
    let (store, cooked, _io) = cooked_packs(executor, sources, &beside, dir);
    (store, cooked)
}

/// A row's palette, as the pose hands it over.
type Palettes = Vec<(WorldKind, StableKey, Vec<BoneTransform>)>;

/// The palettes the test's own pose gives for a frame: at a fraction of zero, at the frame's
/// and at one.
#[derive(Clone, Default)]
struct Posed([Palettes; 3]);

/// The client's render side, with a pose of the test's own over each pair it is given.
struct Twin {
    inner: ClientRender,
    rigs: RenderRigs,
    poses: Poses,
    posed: Arc<Mutex<Posed>>,
}

impl RegionScene for Twin {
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

impl RenderSide for Twin {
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
        self.inner.present(ctx, frame, time)?;
        let mut posed = Posed::default();
        for (palettes, fraction) in posed.0.iter_mut().zip([0.0, time.fraction, 1.0]) {
            let _ = self.poses.pose(ctx, frame, fraction, &self.rigs, None);
            self.poses.hand_over(|kind, key, bones| {
                palettes.push((kind, key, bones.to_vec()));
                Ok(())
            })?;
        }
        *lock(&self.posed) = posed;
        Ok(())
    }

    fn draw(&mut self, ctx: &mut JobContext<'_>, draw: Draw) -> Result<FrameCounts> {
        self.inner.draw(ctx, draw)
    }

    fn submit(&mut self) -> Result<Submitted> {
        self.inner.submit()
    }
}

/// A run of the walk, and the frame of it that is compared.
#[derive(Clone, Copy)]
struct Shot<'a> {
    /// The pack directory's name.
    name: &'a str,
    play: fn(CookedWorld, RegionId) -> Result<Play>,
    scene: ClientScene<'a>,
    /// The first tick a held join may be given at, and how many ticks after it each other is.
    from: u32,
    every: u32,
    /// How many frames are drawn from the join on.
    frames: u32,
    fraction: f32,
}

impl Shot<'_> {
    /// The binary's: the frame `cargo xtask gpu --client` compares, after as many frames as its
    /// `measure::WALK_FRAMES`.
    const GATE: Self = Self {
        name: "walk_crowd",
        play: Play::walk_fixed,
        scene: ClientScene::PACKS,
        from: 0,
        every: 1,
        frames: 150,
        fraction: FIXED_FRACTION,
    };

    /// The same but for a fraction that is not a half, so that a pose at the fraction of its own
    /// is told apart.
    const CROWD: Self = Self { fraction: 0.25, ..Self::GATE };
}

/// What a run of the walk leaves.
struct Walked {
    /// The tick the frames are counted from.
    joined: u32,
    last: LastFrame,
    /// What the test posed for that frame.
    posed: Posed,
    stats: CharacterStats,
    /// How many walkers are in each state at that frame's newer tick, by index, and how many of
    /// them are blending from another.
    states: [usize; 3],
    blending: usize,
    /// The mesh of the walkers.
    mesh: AssetHandle<Mesh>,
}

/// The rig of [`WALKER`] made here and not by [`rigs::load`]: the clip at each state's index is
/// the table's at that index, which `each_clip_of_the_rig_table_is_its_state_s` holds.
fn own_rigs(store: &Store) -> RenderRigs {
    let clips = WALKER.clips.iter().map(|clip| Some(newest(store, clip))).collect();
    let rig = RenderRig { skeleton: newest(store, WALKER.skeleton), clips };
    let mesh = AssetRef::new(AssetId::from_name(WALKER.mesh));
    let mut rigs = RenderRigs::new();
    rigs.insert(AssetRef::new(AssetId::from_name(WALKER.machine)), mesh, rig).unwrap();
    rigs
}

/// The asset `name` as `store` has published it.
fn newest<T: Asset>(store: &Store, name: &str) -> AssetHandle<T> {
    let newest = store.newest(AssetId::from_name(name));
    let Readiness::Ready(asset) = newest else { panic!("{name} is not published") };
    asset.downcast().unwrap()
}

/// A run of the walk on null with the rigs of [`WALKER`], stepped a joined frame at a time.
struct Run {
    executor: Executor,
    store: Arc<Store>,
    dir: PathBuf,
    regions: Vec<RegionId>,
    shown: Option<Shown>,
    present: PresentThread<Box<dyn PresentSide>>,
    frames: Frames,
    input: Arc<LatestSample>,
    said: Arc<Said>,
    posed: Arc<Mutex<Posed>>,
    fraction: f32,
    start: Instant,
    steps: u32,
}

impl Run {
    /// `shot`'s run, before its first step.
    fn new(shot: &Shot<'_>) -> Self {
        let executor = start_executor(workers()).expect("an executor");
        let dir = directory(shot.name);
        let (store, cooked) = cooked(&executor, &dir);
        let rigs = rigs::load(&executor, &store, &[WALKER]).expect("the walker's rig");
        let region = RegionId(Walkers::region());
        let regions: Vec<_> = cooked.layout.entries().iter().map(|e| RegionId(e.region)).collect();
        assert_eq!(regions.len(), 16);
        let Play { game, world, cooked, frames } = (shot.play)(cooked, region).expect("a walk");
        let (device, _control, said) = null_device(SCENE_LEAST);
        let swapchain = device.create_swapchain(&SwapchainDesc { extent: E1 }).unwrap();
        let shaders = null_shaders();
        let input = Arc::new(LatestSample::new());
        let scene = ClientScene { rigs: Some(&rigs), ..shot.scene };
        let sample = Arc::clone(&input);
        let inner = ClientRender::with_scene(&device, &shaders, &scene, sample, Some(E1)).unwrap();
        let posed = Arc::new(Mutex::new(Posed::default()));
        let (rigs, poses) = (own_rigs(&store), Poses::new());
        let twin = Twin { inner, rigs, poses, posed: Arc::clone(&posed) };
        let present = ClientPresent::new(Arc::clone(&device), swapchain, &shaders).unwrap();
        let platform = Arc::clone(executor.platform());
        let present = Box::new(present) as Box<dyn PresentSide>;
        let (lane, present) = lactose_platform::present_thread(&*platform, present).unwrap();
        let shown = build_shown(&executor, game, world, Start::Fresh, cooked, Box::new(twin), lane);
        let shown = Some(shown.expect("the shown world"));
        let (fraction, start) = (shot.fraction, Instant::now());
        Self {
            executor,
            store,
            dir,
            regions,
            shown,
            present,
            frames,
            input,
            said,
            posed,
            fraction,
            start,
            steps: 0,
        }
    }

    fn shown(&self) -> &Shown {
        self.shown.as_ref().expect("a shown world")
    }

    /// Whether every region of the layout is loaded, and the scene has admitted all that are.
    fn there(&self) -> bool {
        let (server, stream) = (self.shown().server(), self.shown().server().stream());
        let loaded = |region: &RegionId| server.baseline(*region).is_some();
        self.regions.iter().all(loaded) && stream.admitted >= stream.entered
    }

    /// One step over `tick`, shown at `extent`.
    fn step(&mut self, tick: TickInput, extent: Option<Extent>) -> Rendered {
        self.input.publish(FIXED_SAMPLE);
        let now = self.start + TICK_PERIOD * self.steps;
        let time = FrameTime { now, fraction: self.fraction };
        let shown = self.shown.take().expect("a shown world");
        let stepped = shown.step(&self.executor, tick, time, extent);
        let (shown, output, rendered) =
            bounded(&self.executor, stepped, "a step").expect("the step");
        assert!(output.failures.is_empty(), "step {}: {:?}", self.steps, output.failures);
        self.steps += 1;
        self.shown = Some(shown);
        rendered
    }

    /// The step of a wait that is over once a store's reads end.
    fn waited(&mut self, tick: TickInput) {
        self.step(tick, Some(E1));
        assert!(self.steps < 20_000, "waited in vain: {:?}", self.shown().server().stream());
        std::thread::sleep(Duration::from_millis(1));
    }

    /// Ends the run, nothing having been said, and reads its last frame.
    fn stop(mut self) -> (LastFrame, CharacterStats, AssetHandle<Mesh>) {
        let shown = self.shown.take().expect("a shown world");
        let stopped = bounded(&self.executor, shown.stop(), "the stop").expect("stopped");
        drop(bounded(&self.executor, self.present.stop(), "the present thread's stop"));
        let twin: &dyn std::any::Any = &*stopped.render;
        let twin: &Twin = twin.downcast_ref().expect("the render side");
        let last = twin.inner.last_frame().expect("read").expect("a last frame");
        let stats = twin.inner.character_stats().expect("a render side with rigs");
        let mesh = newest(&self.store, WALKER.mesh);
        drop((stopped, self.store));
        self.executor.shutdown();
        assert_eq!(*lock(&self.said.texts), Vec::<String>::new());
        cleared(&self.dir);
        (last, stats, mesh)
    }
}

/// Runs `shot`: its regions loaded and on the scene, then its frames, each drawn but one three
/// before the last, which is hidden. A frame that does not draw hands nothing over, so the next
/// has the whole room for its palettes; and the last is no cut.
fn walked(shot: Shot<'_>) -> Walked {
    let mut run = Run::new(&shot);
    let (mut left, mut joined) = (shot.frames, 0);
    while left > 0 {
        let tick = run.shown().server().tick();
        let there = run.there();
        let due = tick.0 >= shot.from && (tick.0 - shot.from).is_multiple_of(shot.every);
        let counted = left < shot.frames || due && there && run.frames.settled(tick);
        let input = run.frames.next(tick);
        if counted {
            if left == shot.frames {
                joined = tick.0;
            }
            let extent = (left != 4).then_some(E1);
            let drew = matches!(run.step(input, extent), Rendered::Drew { .. });
            assert_eq!(drew, extent.is_some(), "step {}", run.steps);
            left -= 1;
        } else if there {
            run.step(input, Some(E1));
        } else {
            run.waited(input);
        }
    }
    let world = run.shown().server().simulation().world();
    let posed = lock(&run.posed).clone();
    let (mut states, mut blending) = ([0; 3], 0);
    for (_, key, _) in &posed.0[1] {
        let state = world.get::<AnimState>(*key).expect("a walker's state");
        states[usize::from(state.state().expect("a state"))] += 1;
        blending += usize::from(state.blend().is_some());
    }
    let (last, stats, mesh) = run.stop();
    Walked { joined, last, posed, stats, states, blending, mesh }
}

/// [`Shot::CROWD`]'s run, one for the tests of a process.
fn crowd() -> &'static Walked {
    static WALKED: OnceLock<Walked> = OnceLock::new();
    WALKED.get_or_init(|| walked(Shot::CROWD))
}

fn streamed(last: &LastFrame) -> &StreamedFrame {
    last.streamed.as_ref().expect("a frame over a scene")
}

// ---- The rigs ----

/// The rig table's clips are the machine's states', state for state: the clip at index `i` is
/// the one named for the state whose key the cooked machine has at `i` (D186).
#[test]
fn each_clip_of_the_rig_table_is_its_state_s() {
    // What `cargo xtask gpu --client` gives `--region`, and how many walkers it asks for.
    assert_eq!((Walkers::region(), CROWD), (17_464_060_706_807_557_751, 256));
    let assets = Walkers::sim_assets().unwrap();
    let machine = assets.iter().find(|(published, _)| published.name == WALKER.machine);
    let (_, asset) = machine.expect("the table's machine");
    let dependencies: Vec<_> = asset.header.dependencies().to_vec();
    let machine: StateMachine = StateMachineLoader.load(&asset.bytes, &dependencies).unwrap();
    assert_eq!(WALKER.clips.len(), machine.states.len());
    for (index, (clip, state)) in WALKER.clips.iter().zip(&machine.states).enumerate() {
        let name = clip.strip_prefix("characters/walker.");
        let name = name.and_then(|name| name.strip_suffix(".render-clip")).expect("a clip");
        assert_eq!(StateKey::from_name(name), state.key, "state {index}: {clip}");
    }
}

/// A rig with a clip no pack publishes is an error that names the clip; one whose clips are of
/// another render skeleton than its own is an error that names the pair, and is logged.
#[test]
fn a_rig_that_does_not_load_or_does_not_fit_is_an_error_with_its_names() {
    let executor = start_executor(workers()).expect("an executor");
    let other = "characters/other.render-skeleton";
    let skeleton = lactose_cook::cook_in_memory(
        &sources("walkers").unwrap().into_iter().map(|s| (s.path, s.bytes)).collect(),
    );
    let skeleton = skeleton.unwrap().into_iter().find(|(p, _)| p.name == WALKER.skeleton);
    let mut beside = lactose_asset::PackBuilder::new();
    let storage = lactose_asset::Storage::Raw;
    beside.add(AssetId::from_name(other), &skeleton.unwrap().1, storage).unwrap();
    let beside = [("other.pack", beside.finish().unwrap())];
    let dir = directory("walk_rigs");
    let (store, _cooked, _io) = cooked_packs(&executor, sources("walkers").unwrap(), &beside, &dir);
    let load = |rig: CharacterRig| warnings(|| rigs::load(&executor, &store, &[rig]).map(|_| ()));

    assert!(load(WALKER).0.is_ok(), "the render assets are the cook's, not the simulation's");
    let missing = "characters/walker.run.render-clip";
    let (refused, _) =
        load(CharacterRig { clips: &["characters/walker.run.render-clip"], ..WALKER });
    let refused = refused.expect_err("no pack publishes it");
    assert_eq!(refused.kind(), ErrorKind::NotFound);
    assert!(refused.to_string().contains(missing), "{refused}");

    let (refused, logged) = load(CharacterRig { skeleton: other, ..WALKER });
    let refused = refused.expect_err("clips of another skeleton");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    for name in [WALKER.machine, WALKER.mesh] {
        assert!(refused.to_string().contains(name), "{refused}");
        assert!(logged.contains(name), "{logged}");
    }
    executor.shutdown();
    cleared(&dir);
}

// ---- The poses and their hand-over ----

/// The last frame of the walk: each of the 256 walkers is posed, none for want of a rig, and
/// its palette is the test's own pose of the frame's pair at the frame's fraction, bit for bit,
/// which is neither end's; the renderer takes each once, in the frame that is about to be
/// prepared, so that it skins all 256, drops none and leaves no walker without a pose; and the
/// sixteen lights are lit.
#[test]
fn every_walker_is_posed_at_the_frame_s_fraction_and_skinned_in_its_frame() {
    let Walked { joined, last, posed, stats, states, blending, .. } = crowd();
    let (each, handed, whole) = WHOLE;
    assert_eq!(*stats, CharacterStats { posed: each, handed, exhausted: 0 });
    assert!(*joined > 0 && joined.is_multiple_of(WALK_JOIN), "joined at {joined}");
    println!("joined at {joined}: idle, walking and waving {states:?}, {blending} blending");
    assert!(states.iter().all(|&walkers| walkers > 0) && *blending > 0, "{states:?}, {blending}");

    let frame = streamed(last);
    let crowd = frame.crowd.as_ref().expect("a frame with characters");
    assert_eq!(crowd.counts, whole);
    let [older, now, newer] = &posed.0;
    assert!(now != older && now != newer, "the fraction moves no palette");
    assert_eq!(crowd.poses.len(), now.len());
    for (got, (kind, key, bones)) in crowd.poses.iter().zip(now) {
        assert_eq!((*kind, got.key), (WorldKind::Server, *key));
        assert_eq!(got.mesh, AssetId::from_name(WALKER.mesh));
        assert_eq!(got.bones, *bones, "{key:?}");
    }
    let lights = LightStats { given: 16, lit: 16, unlit: 0, dropped: 0 };
    assert_eq!((frame.lights, frame.placed.len()), (Some(lights), 16));
}

/// The camera turns about the walk's rig, twelve metres over the middle of the square, at its
/// boom's 48 metres, bit for bit: the regions' collision is in the table, and the ground is out
/// of the boom's way. Without a focus the pivot is the origin.
#[test]
fn the_camera_follows_the_walk_s_rig() {
    let last = &crowd().last;
    let middle = walk::SIDE / 2;
    let target =
        RenderPosition::from_sim(Vec3::from_array([middle, 12, middle].map(Scalar::from_u32)));
    let RawSample { yaw, pitch, .. } = FIXED_SAMPLE;
    let camera = CameraData::orbit(target, yaw, pitch, 48.0, PROJECTION, last.extent);
    assert_eq!(last.camera.to_bytes(), camera.to_bytes());

    let view = streamed(last).view;
    let middle = walk::SIDE as f32 / 2.0;
    let from = [middle, 12.0, middle];
    let along: [f32; 3] = core::array::from_fn(|axis| {
        view.camera.cell[axis] as f32 * RenderPosition::CELL_SIZE + view.eye[axis] - from[axis]
    });
    let length = along.iter().map(|c| c * c).sum::<f32>().sqrt();
    assert!((length - 48.0).abs() < 0.01, "the eye is {along:?} from the target, {length} m");
}

/// With room in the frame's palettes for a hundred walkers, the hundred lowest keys are handed
/// over and skinned; the rest are counted at every frame, have no pose and are not drawn; and
/// the run says so once.
#[test]
fn a_crowd_past_its_palettes_is_counted_and_said_once() {
    const ROOM: u32 = 100;
    let bones = crowd().mesh.bones;
    let mut scene = ClientScene::PACKS;
    scene.capacities.palette_bones = ROOM * bones;
    // Paced, the join is in the first tick's input and the region answers it as it loads.
    let shot = Shot { name: "walk_room", play: Play::walk, scene, ..Shot::CROWD };
    let (walked, logged) = warnings(|| walked(shot));
    let Walked { last, stats, .. } = walked;
    let handed = HandOver { handed: ROOM, exhausted: CROWD - ROOM };
    assert_eq!((stats.posed.posed, stats.handed), (CROWD, handed));
    let each = u64::from(CROWD - ROOM);
    assert!(stats.exhausted >= 8 * each && stats.exhausted.is_multiple_of(each), "{stats:?}");
    assert_eq!(logged.matches("palettes are full").count(), 1, "{logged}");
    let crowd = streamed(&last).crowd.as_ref().expect("a frame with characters");
    let counts = SkinCounts { palettes: u64::from(ROOM), dropped: 0, unskinned: CROWD - ROOM };
    assert_eq!((crowd.poses.len(), crowd.counts), (ROOM as usize, counts));
}

/// The player leaves, so that every region is released with the walkers in it, and joins again:
/// the regions are admitted again, and the crowd the second join spawns is posed, handed over
/// and skinned whole, under its lights, with nothing said.
#[test]
fn the_walkers_region_released_and_admitted_again_is_posed_whole() {
    let mut run = Run::new(&Shot { name: "walk_again", play: Play::walk, ..Shot::CROWD });
    let session = |event| {
        let mut input = TickInput::default();
        input.sessions.insert(PlayerId(1), event);
        input
    };
    let filled = |run: &mut Run, join: TickInput| {
        run.waited(join);
        while !(run.there() && walkers(run.shown()) == CROWD as usize) {
            run.waited(TickInput::default());
        }
        let stream = run.shown().server().stream();
        (stream.admitted, stream.unloaded)
    };
    let region = RegionId(Walkers::region());
    let first = filled(&mut run, session(SessionEvent::Join { region }));
    assert_eq!(first, (16, 0));

    run.waited(session(SessionEvent::Leave));
    let loaded = |run: &Run| {
        run.regions.iter().any(|&region| run.shown().server().baseline(region).is_some())
    };
    while loaded(&run) {
        run.waited(TickInput::default());
    }
    assert_eq!(walkers(run.shown()), 0);

    let second = filled(&mut run, session(SessionEvent::Join { region }));
    assert_eq!(second, (32, 16));
    for _ in 0..4 {
        let rendered = run.step(TickInput::default(), Some(E1));
        assert!(matches!(rendered, Rendered::Drew { .. }));
    }
    let (last, stats, _) = run.stop();
    let frame = streamed(&last);
    let counts = frame.crowd.as_ref().expect("a frame with characters").counts;
    assert_eq!((stats.posed, stats.handed, counts), WHOLE);
    assert_eq!((stats.exhausted, frame.lights.map(|lights| lights.lit)), (0, Some(16)));
}

/// A render side made without rigs poses nothing and hands nothing over: `--packs`' own game.
#[test]
fn a_scene_without_rigs_has_no_characters() {
    let (device, ..) = null_device(SCENE_LEAST);
    let input = Arc::new(LatestSample::new());
    let render =
        ClientRender::with_scene(&device, &null_shaders(), &ClientScene::PACKS, input, Some(E1));
    assert_eq!(render.unwrap().character_stats(), None);
}

// ---- What a device's frame is held to ----

/// The last frame as a device that skins as the host does would leave it: the records extract
/// gives, tagged with a range of the output each, and that output.
fn skinned(walked: &Walked) -> LastFrame {
    let Walked { last, mesh, .. } = walked;
    let mut last = last.clone();
    last.records.clone_from(&last.expected);
    last.extent = WALK_EXTENT;
    let frame = last.streamed.as_mut().expect("a frame over a scene");
    let crowd = frame.crowd.as_mut().expect("a frame with characters");
    crowd.vertices.clear();
    for pose in &crowd.poses {
        let place = &mut last.records[pose.slot.expect("a slot") as usize].place;
        (place.skin, place.mesh, place.scale) = (crowd.vertices.len() as u32, 3, 1.0);
        let vertices = mesh.vertices.iter().zip(&mesh.skin);
        crowd.vertices.extend(vertices.map(|(vertex, skin)| skin.apply(vertex, &pose.bones)));
    }
    count(frame, drawn(frame, &last.records, last.fraction).len() as u32);
    last
}

/// The counters of `frame` as a cull that drew `walkers` whole walkers leaves them.
fn count(frame: &mut StreamedFrame, walkers: u32) {
    let mesh = crowd_mesh();
    let triangles = mesh.clusters.iter().map(|cluster| cluster.triangles).sum::<u32>();
    frame.cull.instances = walkers;
    frame.cull.entries = walkers * mesh.clusters.len() as u32;
    frame.cull.reserved[mesh.parts[0].pipeline.index() as usize] = walkers * triangles;
}

/// The numbers of the characters of `frame` the cull draws, by the rule's own 32-bit floats: a
/// device's count, but for how it rounds.
fn drawn(frame: &StreamedFrame, records: &[SceneInstance], fraction: f32) -> Vec<usize> {
    let mesh = crowd_mesh();
    let switches: Vec<f32> = mesh.levels.iter().map(|level| level.switch).collect();
    let poses = frame.crowd.iter().flat_map(|crowd| &crowd.poses);
    let places = poses.map(|pose| records[pose.slot.expect("a slot") as usize].place);
    let drawn = |(_, place): &(usize, InstancePlace)| {
        frame.view.cull(place, fraction, mesh.radius, &switches).is_some()
    };
    places.enumerate().filter(drawn).map(|(at, _)| at).collect()
}

/// Holds `last`'s output to the host's, after `alter`.
fn held(last: &LastFrame, alter: impl FnOnce(&mut LastFrame)) -> Result<skin::Skinned> {
    let mut last = last.clone();
    alter(&mut last);
    let crowd = streamed(&last).crowd.as_ref().expect("a frame with characters");
    skin::held(crowd, &last.records, |_| Ok(crowd_mesh()))
}

fn crowd_mesh() -> AssetHandle<Mesh> {
    crowd().mesh.clone()
}

/// The first comparison passes the host's own output, every vertex of the 256 walkers, and
/// refuses a walker's range read at another's offset, a pose of the frame before, a position
/// and a normal just past the bound, a texture coordinate's last bit, a bone that moves a vertex
/// by more metres than the bound is a length for and one that leaves a normal nothing to be held
/// to, two walkers in one range, one with no range, one with no instance, and a frame that
/// dropped a palette or left a walker without one.
#[test]
fn the_skinned_output_is_held_to_the_host_s_vertex_by_vertex() {
    let last = skinned(crowd());
    let whole = held(&last, |_| {}).expect("the host's own output");
    let each = crowd().mesh.vertices.len();
    println!("{whole:?}");
    assert_eq!((whole.characters, whole.vertices), (CROWD as usize, CROWD as usize * each));
    assert_eq!((whole.vertices, whole.position, whole.normal), (1_245_184, 0.0, 0.0));

    fn vertex(last: &mut LastFrame, n: usize) -> &mut Vertex {
        &mut last.streamed.as_mut().unwrap().crowd.as_mut().unwrap().vertices[n]
    }
    fn record(last: &mut LastFrame, n: usize) -> &mut SceneInstance {
        let slot = streamed(last).crowd.as_ref().unwrap().poses[n].slot.unwrap();
        &mut last.records[slot as usize]
    }
    fn counts(last: &mut LastFrame) -> &mut SkinCounts {
        &mut last.streamed.as_mut().unwrap().crowd.as_mut().unwrap().counts
    }
    let refused = |what: &str, why: &str, alter: &dyn Fn(&mut LastFrame)| {
        let error = held(&last, alter).expect_err(what).to_string();
        println!("{what}: {error}");
        assert!(error.contains(why), "{what}: {error}");
    };
    let end = CROWD as usize * each - 1;
    // A pair in two poses: two walkers of one state may share a palette.
    let poses = &streamed(&last).crowd.as_ref().unwrap().poses;
    let differ = poses.windows(2).position(|pair| pair[0].bones != pair[1].bones);
    let differ = differ.expect("two walkers in two poses");
    refused("another's offset", &format!("character {differ}, vertex"), &|last| {
        record(last, differ).place.skin = record(last, differ + 1).place.skin;
    });
    refused("a position past the bound", "the position is", &|last| {
        vertex(last, end).position[1] += 2e-5;
    });
    refused("a position that is no number", "the position is", &|last| {
        vertex(last, end).position[2] = f32::NAN;
    });
    refused("a normal past the bound", "a normal's component", &|last| {
        vertex(last, end).normal[0] += 1e-5;
    });
    refused("a texture coordinate's last bit", "the texture coordinate", &|last| {
        let uv = &mut vertex(last, end).uv[1];
        *uv = f32::from_bits(uv.to_bits() ^ 1);
    });
    // The first walker under one bone, skinned by it as a device would.
    let posed_by = |rows: [[f32; 4]; 3]| {
        move |last: &mut LastFrame| {
            let crowd = last.streamed.as_mut().unwrap().crowd.as_mut().unwrap();
            let pose = &mut crowd.poses[0];
            pose.bones.fill(BoneTransform { rows });
            let mesh = crowd_mesh();
            let first = last.records[pose.slot.unwrap() as usize].place.skin as usize;
            let vertices = mesh.vertices.iter().zip(&mesh.skin);
            for (got, (vertex, skin)) in crowd.vertices[first..].iter_mut().zip(vertices) {
                *got = skin.apply(vertex, &pose.bones);
            }
        }
    };
    refused("a bone eight metres off", "the position's sum", &|last| {
        posed_by([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 8.0], [0.0, 0.0, 1.0, 0.0]])(last);
    });
    refused("a normal summed to nothing", "the normal's sum", &|last| {
        let mesh = crowd_mesh();
        let slanted = |vertex: &&Vertex| vertex.normal.iter().all(|&c| c != 0.0);
        let [x, y, z] = mesh.vertices.iter().find(slanted).expect("a slanted normal").normal;
        posed_by([[y, -x, 0.0, 0.0], [z, 0.0, -x, 0.0], [0.0, z, -y, 0.0]])(last);
    });
    refused("no range", "names no range", &|last| {
        record(last, 7).place.skin = InstancePlace::NO_SKIN;
    });
    refused("no instance", "no live instance", &|last| record(last, 7).place.flags = 0);
    refused("a palette dropped", "palettes handed over", &|last| counts(last).dropped = 1);
    refused("one not skinned", "palettes handed over", &|last| counts(last).palettes -= 1);
    refused("a walker without a pose", "palettes handed over", &|last| {
        counts(last).unskinned = 1;
    });
    // Two walkers of one palette in one range: each vertex is right for both.
    refused("a range twice", "overlap", &|last| {
        let skin = record(last, 7).place.skin;
        record(last, 8).place.skin = skin;
        let crowd = last.streamed.as_mut().unwrap().crowd.as_mut().unwrap();
        crowd.poses[8].bones = crowd.poses[7].bones.clone();
    });
}

/// The image a device that agrees with `shown` leaves, and where `shown` compares nothing,
/// `other`'s.
fn image(shown: &[Held], other: &[Held]) -> Vec<[u8; 4]> {
    let both = shown.iter().zip(other);
    both.map(|(shown, other)| bytes(shown).or(bytes(other)).unwrap_or_default()).collect()
}

/// The bytes a compared pixel is held to.
fn bytes(shown: &Held) -> Option<[u8; 4]> {
    match *shown {
        Held::Clear => Some([0, 0, 0, 255]),
        Held::Terrain(bytes) | Held::Character(_, bytes) => Some(bytes),
        Held::Margin | Held::OneDepth => None,
    }
}

/// What the picture of `last` holds each pixel to.
fn shown(last: &LastFrame) -> Vec<Held> {
    let lights = &streamed(last).placed;
    picture(last, &last.records).unwrap().shown(lights).unwrap()
}

/// Holds `right`, the picture of `last`, to what a device that snaps its corners leaves, on the
/// coarsest grid Vulkan allows and on the one the drivers here report: no channel of a compared
/// pixel is past one of the two units that `LIT_TOLERANCE` allows for all else.
fn held_where_snapped(last: &LastFrame, right: &[Held]) {
    for steps in [16, 256] {
        let lights = &streamed(last).placed;
        let device = crowd_picture::snapped(last, &last.records, steps).unwrap();
        let device = device.shown(lights).unwrap();
        let past = right.iter().zip(&device).filter(|&(right, device)| {
            bytes(right).is_some_and(|right| {
                let near = |device: [u8; 4]| (0..4).all(|c| right[c].abs_diff(device[c]) <= 1);
                !bytes(device).is_some_and(near)
            })
        });
        let past: Vec<_> = past.collect();
        assert!(past.is_empty(), "1/{steps}: {} pixels, {:?}", past.len(), past.first());
    }
}

/// The walker with the most pixels compared, and how many it has.
fn most_seen(shown: &[Held]) -> (usize, u32) {
    let mut pixels = vec![0; CROWD as usize];
    for shown in shown {
        if let Held::Character(n, _) = shown {
            pixels[*n as usize] += 1;
        }
    }
    let most = (0..pixels.len()).max_by_key(|&n| pixels[n]).expect("a walker");
    (most, pixels[most])
}

/// The second comparison passes the image of its own reference, which holds the terrain, the
/// clear colour and [`SEEN`] of the walkers, and holds the same pixels where a device snaps its
/// corners. A channel two off passes, and one three off is refused; and so is the image of a
/// frame without its terrain, of one with a walker left out, of one whose walkers stand at rest,
/// and of one whose palettes are each the next walker's.
#[test]
fn the_picture_tells_a_wrong_crowd_and_a_missing_terrain() {
    let mut last = skinned(crowd());
    let right = shown(&last);
    let walk = compare(&image(&right, &right), &right, WALK_EXTENT).expect("its own image");
    println!("{walk:?}");
    assert!(walk.lit > 0 && walk.clear > 0 && walk.characters > 0);
    assert!(walk.seen >= SEEN, "{} walkers seen", walk.seen);
    held_where_snapped(&last, &right);

    // The tolerance is two units, and ground is lit where the clear colour is past it.
    let lit = |shown: &Held| matches!(shown, Held::Terrain(b) if b[..3].iter().any(|&c| c > 2));
    assert_eq!(right.iter().filter(|shown| lit(shown)).count(), walk.lit);
    let green = |shown: &Held| matches!(shown, Held::Terrain(b) if b[1] > 2);
    let at = right.iter().position(green).expect("lit ground");
    for (off, passes) in [(2, true), (3, false)] {
        let mut one = image(&right, &right);
        one[at][1] -= off;
        assert_eq!(compare(&one, &right, WALK_EXTENT).is_ok(), passes, "a channel {off} off");
    }

    let refused = |what: &str, wrong: &[Held]| {
        let error = compare(&image(wrong, &right), &right, WALK_EXTENT).expect_err(what);
        println!("{what}: {error}");
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{what}");
    };
    let poses = streamed(&last).crowd.as_ref().unwrap().poses.clone();
    fn crowd_of(last: &mut LastFrame) -> &mut Vec<CharacterPose> {
        &mut last.streamed.as_mut().unwrap().crowd.as_mut().unwrap().poses
    }
    // One with a pixel or two compared can leave only margin where it was.
    crowd_of(&mut last).remove(most_seen(&right).0);
    refused("a walker left out", &shown(&last));

    crowd_of(&mut last).clone_from(&poses);
    for pose in crowd_of(&mut last) {
        pose.bones.fill(BoneTransform::IDENTITY);
    }
    refused("the walkers at rest", &shown(&last));

    for (n, pose) in crowd_of(&mut last).iter_mut().enumerate() {
        pose.bones.clone_from(&poses[(n + 1) % poses.len()].bones);
    }
    refused("each palette the next walker's", &shown(&last));

    crowd_of(&mut last).clone_from(&poses);
    for region in &mut last.streamed.as_mut().unwrap().regions {
        region.assets.retain(|asset| asset.kind() != HeightTile::KIND);
    }
    refused("no terrain", &shown(&last));
}

/// The binary's comparison passes the frame that a device which agrees with the host leaves. It
/// refuses one whose output is another pose's, and each that would hold the device to too little,
/// whose image agrees: with the ground dark, with hardly any light, with every light in the
/// camera's cell, with lights past the display's limit, with a region without its tile, and with
/// too few walkers. So is one whose cull drew a walker fewer than the host's does, or one more, or
/// none but those the picture holds, or counted the host's walkers and wrote the clusters of one
/// fewer or of one twice, or had no room for them, whatever the image shows.
#[test]
fn the_walk_s_comparison_holds_its_vertices_and_its_floors() {
    let held = |alter: &dyn Fn(&mut LastFrame)| {
        let mut last = skinned(crowd());
        alter(&mut last);
        let right = shown(&last);
        last.pixels = image(&right, &right);
        crowd_picture::held(&last)
    };
    fn frame(last: &mut LastFrame) -> &mut StreamedFrame {
        last.streamed.as_mut().expect("a frame over a scene")
    }
    let walk = held(&|_| {}).expect("the host's own frame");
    assert_eq!(walk.skinned.characters, CROWD as usize);
    println!("{:?}", walk.culled);
    let Culled { instances, sure, within, clusters, triangles } = walk.culled;
    assert!(walk.seen < sure as usize && instances < CROWD, "{:?}", walk.culled);
    assert_eq!((clusters, triangles), (instances * 112, u64::from(instances) * 7_168));
    let refused = |what: &str, why: &str, alter: &dyn Fn(&mut LastFrame)| {
        let error = held(alter).expect_err(what).to_string();
        assert!(error.contains(why), "{what}: {error}");
    };
    refused("another's pose", "the position is", &|last| {
        let poses = &mut frame(last).crowd.as_mut().unwrap().poses;
        let first = poses[0].bones.clone();
        poses[1].bones = first;
    });
    let little = "holds the device to too little";
    let lit = |up: f32, part: i32| {
        move |last: &mut LastFrame| {
            for placed in &mut frame(last).placed {
                placed.transform.position.offset[1] += up;
                placed.light.intensity /= Scalar::from_i32(part);
            }
        }
    };
    // From under the ground the lights reach the walkers alone.
    refused("dark ground", "lit: 0,", &lit(-36.0, 1));
    refused("a thousandth of the light", little, &lit(0.0, 1024));
    refused("every light in the camera's cell", little, &|last| {
        let cell = frame(last).view.camera.cell;
        frame(last).placed.retain(|placed| placed.transform.position.cell == cell);
    });
    refused("lights past the display's limit", little, &|last| {
        for placed in &mut frame(last).placed {
            placed.light.intensity *= Scalar::from_i32(16);
        }
    });
    refused("a region without its tile", "regions with a tile 15 of 16", &|last| {
        let region = frame(last).regions.last_mut().expect("a region");
        region.assets.retain(|asset| asset.kind() != HeightTile::KIND);
    });
    refused("every other walker", little, &|last| {
        let crowd = frame(last).crowd.as_mut().unwrap();
        let mut at = 0;
        crowd.poses.retain(|_| {
            at += 1;
            at % 2 == 0
        });
        crowd.counts.palettes = u64::from(CROWD / 2);
        let walkers = drawn(streamed(last), &last.records, last.fraction).len();
        count(frame(last), walkers as u32);
    });
    for (what, walkers) in [
        ("a walker not drawn", sure - 1),
        ("a walker drawn that is outside", sure + within + 1),
        ("the picture's walkers alone", walk.seen as u32),
        ("no walker", 0),
    ] {
        let why = format!(
            "the cull drew {walkers} instances of {CROWD}, where the host's rule draws {sure} and \
             may draw {within} more within its margin"
        );
        refused(what, &why, &|last| count(frame(last), walkers));
    }
    // The instances counted are the host's in each of these, and what was written for them not.
    let written = |walkers: u32| {
        move |last: &mut LastFrame| {
            let frame = frame(last);
            let counted = frame.cull.instances;
            count(frame, walkers);
            frame.cull.instances = counted;
        }
    };
    let clusters = |walkers: u32| format!("the cull wrote {} clusters for its", walkers * 112);
    let fewer = instances - 1;
    refused("a walker counted and not written", &clusters(fewer), &written(fewer));
    let twice = instances + 1;
    refused("a walker counted once and written twice", &clusters(twice), &written(twice));
    let skinned = crowd_mesh().parts[0].pipeline.index() as usize;
    refused("a cluster's triangles left out", "triangles of pipeline", &|last| {
        frame(last).cull.reserved[skinned] -= 64;
    });
    refused("a walker's triangles in another pipeline", "triangles of pipeline 0", &|last| {
        frame(last).cull.reserved[skinned] -= 7_168;
        frame(last).cull.reserved[0] += 7_168;
    });
    refused("a full entry table", "no entry for 64 triangles", &|last| {
        frame(last).cull.unplaced[skinned] = 64;
    });
    refused("a frame of the run without room", "for want of room in 1 of", &|last| {
        frame(last).overflow_frames = 1;
    });
}

/// An instance within a margin has two outcomes, and the cull's counts are together one of them,
/// never one's instance with the other's clusters: one at the switch between two levels is drawn
/// at the finer or at the coarser, one at the last level's switch or at a plane is drawn or not,
/// and one away from each has one outcome.
#[test]
fn an_instance_within_a_margin_is_held_to_its_two_outcomes() {
    let last = skinned(crowd());
    let mut mesh = Mesh::clone(&crowd_mesh());
    // Two levels, of the walker's clusters: all but one, and that one.
    let level = mesh.levels[0];
    mesh.levels = vec![level, level];
    (mesh.levels[0].switch, mesh.levels[1].switch) = (0.5, 0.25);
    let part = mesh.parts[0];
    mesh.parts = vec![part, part];
    let finer = mesh.clusters.len() as u32 - 1;
    (mesh.parts[0].clusters, mesh.parts[1].clusters) = (finer, 1);
    let one = mesh.clusters.last().expect("a cluster").triangles;
    let all = mesh.clusters.iter().map(|cluster| cluster.triangles).sum::<u32>() - one;
    let radius = mesh.radius;
    let of = crowd_mesh();
    let mesh = UntypedHandle::new(of.id(), of.version(), mesh).downcast::<Mesh>();
    let mesh = mesh.unwrap_or_else(|_| panic!("a mesh"));

    let pipeline = part.pipeline.index() as usize;
    let mut frame = streamed(&last).clone();
    frame.view.eye = [0.0; 3];
    frame.view.range = 1.0e6;
    // The first switch is 16 metres from the eye and the second 32; every plane is behind all.
    frame.view.lod_scale = 8.0 / radius;
    frame.view.planes = [[0.0, 0.0, 0.0, 1.0e3]; 6];
    let mut place = last.records[0].place;
    place.scale = 1.0;
    let mut held = |x: f32, plane: Option<f32>, outcome: (u32, u32, u32)| {
        let at = RenderPosition { cell: frame.view.camera.cell, offset: [x, 0.0, 0.0] };
        (place.previous, place.current) = (at, at);
        frame.view.planes[0] = plane.map_or([0.0, 0.0, 0.0, 1.0e3], |d| [-1.0, 0.0, 0.0, d]);
        (frame.cull.instances, frame.cull.entries) = (outcome.0, outcome.1);
        frame.cull.reserved[pipeline] = outcome.2;
        cull::held(&frame, 0.5, [Ok((place, mesh.clone()))]).ok().map(|held| held.within)
    };
    let (none, fine, coarse) = ((0, 0, 0), (1, finer, all), (1, 1, one));
    // A walker's radius past the plane at `d` is outside it.
    let edge = Some(8.0 - radius);
    for (what, x, plane, allowed, within) in [
        ("near", 8.0, None, vec![fine], 0),
        ("at the first switch", 16.0, None, vec![fine, coarse], 0),
        ("between the switches", 24.0, None, vec![coarse], 0),
        ("at the last switch", 32.0, None, vec![coarse, none], 1),
        ("past it", 40.0, None, vec![none], 0),
        ("at a plane", 8.0, edge, vec![fine, none], 1),
        ("past a plane", 9.0, edge, vec![none], 0),
    ] {
        for outcome in [none, fine, coarse] {
            let expected = allowed.contains(&outcome).then_some(within);
            assert_eq!(held(x, plane, outcome), expected, "{what}: {outcome:?}");
        }
    }
}

/// A line that scales a character, one that is not live and one too far off for the bound of a
/// placed vertex are refused, not drawn wrong, and so is a frame at an extent where a device's
/// rounding alone may move a character's shading.
#[test]
fn the_picture_refuses_a_line_it_does_not_draw() {
    let last = skinned(crowd());
    let slot = streamed(&last).crowd.as_ref().unwrap().poses[0].slot.unwrap();
    let mesh = crowd_mesh();
    let refused = |alter: fn(&mut SceneInstance)| {
        let mut line = last.records[slot as usize];
        alter(&mut line);
        let mut picture = Picture::new(streamed(&last).view, E1);
        let drawn = picture.character(&mesh, &[], &mesh.vertices, &line, last.fraction);
        drawn.expect_err("refused").to_string()
    };
    for error in [refused(|line| line.place.scale = 2.0), refused(|line| line.place.flags = 0)] {
        assert!(error.contains("is not live, or scales it"), "{error}");
    }
    let far = refused(|line| {
        line.place.previous.offset[1] += 120.0;
        line.place.current.offset[1] += 120.0;
    });
    assert!(far.contains("too far from the camera's cell"), "{far}");

    let mut wide = last;
    wide.extent.width *= 2;
    let error = picture(&wide, &wide.records).err().expect("refused").to_string();
    assert!(error.contains("its shading may be"), "{error}");
}

/// Each instant the last frame of a run may be of: the join at each tick of a schedule that
/// [`WALK_JOIN`] divides. At every one the picture holds enough of each kind, [`SEEN`] walkers
/// among it, holds the same pixels where a device snaps its corners, and refuses the frame
/// without the walker it holds most of. By hand, when the walk's layout, its extent or its camera
/// changes; the figures are in `README.md`, "The walk's picture".
#[test]
#[ignore = "forty runs of the walk, minutes: by hand, with `cargo test`"]
fn the_picture_holds_enough_at_every_instant_a_run_may_end_on() {
    for shot in [Shot::GATE, Shot::CROWD] {
        for from in (1..=20).map(|n| n * WALK_JOIN) {
            // Regions that take longer than `from` to load are joined at the schedule's next.
            let every = WALK_SCHEDULE;
            let walked = walked(Shot { name: "walk_sweep", from, every, ..shot });
            assert_eq!(walked.joined % every, from % every);
            let mut last = skinned(&walked);
            let right = shown(&last);
            let whole = image(&right, &right);
            let walk = compare(&whole, &right, WALK_EXTENT).expect("its own image");
            held_where_snapped(&last, &right);
            let (most, pixels) = most_seen(&right);
            last.streamed.as_mut().unwrap().crowd.as_mut().unwrap().poses.remove(most);
            let without = shown(&last);
            let refused = compare(&image(&without, &right), &right, WALK_EXTENT).is_err();
            let Walked { states, blending, .. } = walked;
            println!(
                "at {} joined at {from}: idle, walking, waving {states:?}, {blending} blending; \
                 the most of one {pixels}, refused without it {refused}; {walk:?}",
                shot.fraction
            );
            assert!(walk.seen >= SEEN && walk.lit > 0 && walk.clear > 0 && refused);
            assert!(walk.clamped <= 16, "{} pixels at the display's limit", walk.clamped);
        }
    }
}
