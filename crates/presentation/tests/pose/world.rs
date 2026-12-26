//! The worlds the pose is tested on: the walker cooked by `lactose-scene-gen` and decoded,
//! and a world of one region, `Server` unless a test asks for a `Client` one, with anim's
//! systems and extract placed, whose characters advance through state machines over sim clips
//! of one bone, as `app` runs them, published to a snapshot channel whose pairs the pose reads.

use std::sync::{Arc, Mutex};

use lactose_anim::{
    AnimParams, AnimRig, AnimState, Bone, BoneKey, BonePose, BoneRole, Clip, RootMotion, SimPose,
    Skeleton, State, StateKey, StateMachine, Transition,
};
use lactose_asset_api::{
    Asset, AssetHandle, AssetId, AssetRef, AssetVersion, LoadPriority, Loader, PinnedTable,
    PublishedAssets, Readiness, SimulationAsset, UntypedHandle, VersionTable,
};
use lactose_core::{Result, StableKey, Tick};
use lactose_ecs::{LayoutConfig, RegionConfig, RegionMode, World, WorldKind};
use lactose_math::{Quat, Scalar, Vec3};
use lactose_physics_api::Transform;
use lactose_present_api::{
    ExtractPass, InstanceRow, InstanceSink, MeshAsset, MeshInstance, PresentFrame, SnapshotReader,
    extract_state, snapshot_channel,
};
use lactose_presentation::{
    HandOver, PoseCounts, Poses, RenderClip, RenderClipLoader, RenderRig, RenderRigs,
    RenderSkeleton, RenderSkeletonLoader,
};
use lactose_renderer::{BoneTransform, Mesh, MeshLoader};
use lactose_scene_gen::Character;
use lactose_sim::{Simulation, SimulationBuilder, TickInput};
use lactose_task::{Executor, JobContext};

use crate::common::{REGION, claim, executor, in_job, types};

/// The walker's states, in the order of its clips: each machine of the tests lists them so.
pub const IDLE: u16 = 0;
pub const WALK: u16 = 1;
pub const WAVE: u16 = 2;

/// The walker's mesh, which every character of the tests draws.
pub const MESH: AssetRef<MeshAsset> = AssetRef::new(AssetId::from_name("characters/walker.mesh"));

/// The walker as `Character::cook` cooks it, each asset decoded through its loader.
pub struct Walker {
    /// The values its sources are written from.
    pub character: Character,
    pub skeleton: AssetHandle<RenderSkeleton>,
    /// Its render clips: idle, walk and wave.
    pub clips: Vec<AssetHandle<RenderClip>>,
    pub mesh: Mesh,
}

impl Walker {
    pub fn cooked() -> Self {
        let character = Character::walker();
        let cooked = character.cook().expect("the walker cooks");
        let find = |name: &str| {
            let (published, asset) = cooked
                .iter()
                .find(|(published, _)| published.name == name)
                .unwrap_or_else(|| panic!("{name} is cooked"));
            (published.id, asset)
        };
        let (id, asset) = find("characters/walker.render-skeleton");
        let skeleton = RenderSkeletonLoader.load(&asset.bytes, asset.header.dependencies());
        let skeleton = handle(id, skeleton.expect("the render skeleton loads"));
        let clips = character
            .clips()
            .iter()
            .map(|clip| {
                let (id, asset) = find(&format!("characters/walker.{}.render-clip", clip.name));
                let loaded = RenderClipLoader.load(&asset.bytes, asset.header.dependencies());
                handle(id, loaded.expect("the render clip loads"))
            })
            .collect();
        let (_, asset) = find("characters/walker.mesh");
        let mesh = MeshLoader.load(&asset.bytes, asset.header.dependencies()).expect("it loads");
        Self { character, skeleton, clips, mesh }
    }

    /// The rig of a [`machine`]: the walker's clips in their order, for the states and for
    /// their copies.
    pub fn rig(&self) -> RenderRig {
        let clips = self.clips.iter().chain(&self.clips).cloned().map(Some).collect();
        RenderRig { skeleton: self.skeleton.clone(), clips }
    }
}

/// `asset` as a handle under `id`, as a store hands one out.
pub fn handle<T: Asset>(id: AssetId, asset: T) -> AssetHandle<T> {
    UntypedHandle::new(id, version(), asset).downcast().expect("its own kind")
}

fn version() -> AssetVersion {
    AssetVersion::from_bits(1).expect("not zero")
}

// ---- The sim side ----

/// The sim skeleton of every character: one bone. The pose reads none of the sim side but
/// the state, its phase and its blend; the bone keeps the evaluation's work small.
pub const SKELETON: AssetRef<Skeleton> = AssetRef::new(AssetId::from_name("test/walker.skeleton"));

/// The sim clip of state `state`, or of its copy when `target`: a copy a test can leave out
/// of the region's table without leaving out the state's own.
pub fn sim_clip(state: u16, target: bool) -> AssetRef<Clip> {
    const NAMES: [[&str; 2]; 3] = [
        ["test/idle.clip", "test/idle.target.clip"],
        ["test/walk.clip", "test/walk.target.clip"],
        ["test/wave.clip", "test/wave.target.clip"],
    ];
    AssetRef::new(AssetId::from_name(NAMES[usize::from(state)][usize::from(target)]))
}

/// A machine by name.
pub fn machine_ref(name: &str) -> AssetRef<StateMachine> {
    AssetRef::new(AssetId::from_name(name))
}

/// The walker's state `state` at `speed`, over the sim clip or its copy.
pub fn state(state: u16, speed: f64, target: bool) -> State {
    let names = ["idle", "walk", "wave"];
    State {
        key: StateKey::from_name(names[usize::from(state)]),
        clip: sim_clip(state, target),
        speed: Scalar::from_f64(speed),
        speed_param: None,
    }
}

/// A machine of the walker's three states at `speed`, then their three copies, entering
/// `initial`, with `transitions`.
pub fn machine(speed: f64, initial: u16, transitions: Vec<Transition>) -> StateMachine {
    let states = [false, true]
        .into_iter()
        .flat_map(|target| [IDLE, WALK, WAVE].map(|index| state(index, speed, target)))
        .collect();
    StateMachine { states, transitions, initial }
}

/// The sim assets: the skeleton, and each state's clip and its copy, each as long and
/// looping as the walker's clip of the state.
#[derive(Clone)]
pub struct Library {
    entries: Vec<UntypedHandle>,
}

impl Library {
    pub fn walker(character: &Character) -> Self {
        let bone = Bone {
            key: BoneKey(1),
            parent: None,
            role: BoneRole::Hips,
            rest: BonePose::new(Vec3::ZERO, Quat::IDENTITY),
            body: None,
        };
        let mut library = Self { entries: Vec::new() };
        library.add(SKELETON, Skeleton { bones: vec![bone], sockets: Vec::new() });
        for (index, clip) in (0u16..).zip(character.clips()) {
            let sim = sim(clip.ticks, clip.looping);
            library.add(sim_clip(index, false), sim.clone());
            library.add(sim_clip(index, true), sim);
        }
        library
    }

    /// The library with state `state`'s sim clip looping, whatever its render clip's mark.
    pub fn looping(mut self, character: &Character, state: u16) -> Self {
        let ticks = character.clips()[usize::from(state)].ticks;
        self.add(sim_clip(state, false), sim(ticks, true));
        self
    }

    /// Publishes `asset` under `reference`, in place of what it held.
    pub fn add<T: SimulationAsset>(&mut self, reference: AssetRef<T>, asset: T) {
        self.entries.retain(|handle| handle.id() != reference.id());
        self.entries.push(UntypedHandle::new(reference.id(), version(), asset));
    }

    /// A table of every asset but `missing`.
    fn pin_without(&self, missing: &[AssetId]) -> PinnedTable {
        let table: VersionTable = self
            .entries
            .iter()
            .map(UntypedHandle::id)
            .filter(|id| !missing.contains(id))
            .map(|id| (id, version()))
            .collect();
        PinnedTable::pin(&Store(&self.entries), &table).ready().expect("every asset is ready")
    }
}

/// A sim clip of the one bone at rest, `ticks` long.
fn sim(ticks: u32, looping: bool) -> Clip {
    let frames = if looping { 1 } else { 2 };
    Clip {
        skeleton: SKELETON,
        duration_ticks: ticks,
        frames,
        looping,
        bones: 1,
        samples: vec![BonePose::new(Vec3::ZERO, Quat::IDENTITY); frames as usize],
        root: Vec::new(),
        events: Vec::new(),
    }
}

struct Store<'a>(&'a [UntypedHandle]);

impl PublishedAssets for Store<'_> {
    fn request(&self, _: AssetId, _: AssetVersion, _: LoadPriority) {}

    fn get(&self, id: AssetId, _: AssetVersion) -> Readiness<UntypedHandle> {
        match self.0.iter().find(|handle| handle.id() == id) {
            Some(handle) => Readiness::Ready(handle.clone()),
            None => Readiness::Pending,
        }
    }
}

// ---- The world ----

/// What a job on a frame hands back: the reader and the poses it took, and its result.
type Ran<R> = (SnapshotReader, Poses, R);

/// A `Server` world of characters, run as `app` runs it: steps, the passes and a
/// publication, then a frame that acquires the pair and poses it in a job of the executor.
pub struct Characters {
    simulation: Option<Simulation>,
    executor: Executor,
    reader: Option<SnapshotReader>,
    poses: Option<Poses>,
    pub library: Library,
    pub rigs: RenderRigs,
}

impl Characters {
    /// A `Server` world on `workers` frame workers whose region pins `library`.
    pub fn new(workers: u32, library: Library) -> Self {
        Self::of(WorldKind::Server, workers, library)
    }

    /// A world of `kind`, as [`new`](Self::new) makes a `Server` one. A `Client` world's
    /// region is replicated: no system of anim's runs there and its rows are the test's.
    pub fn of(kind: WorldKind, workers: u32, library: Library) -> Self {
        let mut types = types();
        lactose_anim::register_types(&mut types).expect("anim registers");
        let mut simulation = SimulationBuilder::new(kind, types)
            .layout(LayoutConfig::default())
            .tick(Tick(1))
            .setup(lactose_present_api::setup)
            .systems(lactose_present_api::register_systems)
            .systems(lactose_anim::register_systems)
            .build()
            .expect("the world builds");
        let mode =
            if kind == WorldKind::Client { RegionMode::Replicated } else { RegionMode::Simulated };
        let config = RegionConfig { id: REGION, seed: 3, mode };
        simulation.world_mut().create_region(config).expect("a region");
        let (writer, reader) = snapshot_channel();
        let state = extract_state(&mut simulation).expect("setup ran");
        drop(state.set_snapshot(Some(writer)));
        let mut characters = Self {
            simulation: Some(simulation),
            executor: executor(workers),
            reader: Some(reader),
            poses: Some(Poses::new()),
            library,
            rigs: RenderRigs::new(),
        };
        characters.pin(&[]);
        characters
    }

    pub fn world(&self) -> &World {
        self.simulation.as_ref().expect("between runs").world()
    }

    pub fn world_mut(&mut self) -> &mut World {
        self.simulation.as_mut().expect("between runs").world_mut()
    }

    /// Pins the library as the region's assets, but `missing`, as the input sync point does.
    pub fn pin(&mut self, missing: &[AssetId]) {
        let table = self.library.pin_without(missing);
        self.world_mut().set_region_assets(REGION, table).expect("the region");
    }

    /// Publishes `machine` under `reference`, pins the library, and holds the walker's rig
    /// for the machine and [`MESH`].
    pub fn machine(
        &mut self,
        walker: &Walker,
        reference: AssetRef<StateMachine>,
        machine: StateMachine,
    ) {
        self.library.add(reference, machine);
        self.pin(&[]);
        self.rigs.insert(reference, MESH, walker.rig()).expect("the walker's rig");
    }

    /// Spawns a character driven by `machine`, drawn with `mesh` if it has one.
    pub fn spawn(
        &mut self,
        key: StableKey,
        machine: AssetRef<StateMachine>,
        mesh: Option<AssetRef<MeshAsset>>,
    ) {
        let character = (
            Transform::IDENTITY,
            AnimRig::new(machine, SKELETON),
            AnimState::UNSET,
            AnimParams::ZERO,
            RootMotion::ZERO,
            SimPose::EMPTY,
            claim(),
        );
        let world = self.world_mut();
        world.spawn(key, REGION, character).expect("spawned");
        if let Some(mesh) = mesh {
            world.insert(key, MeshInstance::new(mesh)).expect("inserted");
        }
    }

    /// Changes the parameters of `key`, as the game does between ticks.
    pub fn params(&mut self, key: StableKey, change: impl FnOnce(&mut AnimParams)) {
        let mut params = self.world_mut().get_mut::<AnimParams>(key).expect("a character");
        change(&mut params);
    }

    pub fn state(&self, key: StableKey) -> AnimState {
        *self.world().get::<AnimState>(key).expect("a character")
    }

    pub fn step(&mut self) {
        let simulation = self.simulation.take().expect("between runs");
        let run = simulation.step(&self.executor, TickInput::default());
        self.simulation = Some(self.executor.block_on(run).expect("the step runs"));
    }

    /// The passes and a publication, then an acquire, so the next frame's pair is the last
    /// two published.
    pub fn publish(&mut self) {
        let simulation = self.simulation.take().expect("between runs");
        let run = simulation.run_passes(&self.executor);
        let mut simulation = self.executor.block_on(run).expect("the passes run");
        let events = simulation.world_mut().take_present_events();
        extract_state(&mut simulation).expect("setup ran").publish(events);
        self.simulation = Some(simulation);
        self.frame();
    }

    /// `ticks` steps, then a publication.
    pub fn advance(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.step();
        }
        self.publish();
    }

    /// Makes the next pass a full one, whose snapshot is a cut.
    pub fn cut_next(&mut self) {
        let simulation = self.simulation.as_mut().expect("between runs");
        drop(extract_state(simulation).expect("setup ran").set_sink(Some(Box::new(Unread))));
    }

    /// The frame's pair.
    pub fn frame(&mut self) -> PresentFrame<'_> {
        self.reader.as_mut().expect("between poses").acquire().expect("published")
    }

    /// Poses the frame's pair at `fraction` from [`rigs`](Self::rigs), in a job of the
    /// executor, as the frame's schedule does.
    pub fn pose(&mut self, fraction: f32) -> PoseCounts {
        self.in_frame(move |ctx, frame, poses, rigs| poses.pose(ctx, frame, fraction, rigs, None))
    }

    /// Runs `body` on the frame's pair, the poses and a copy of the rigs in a job of the
    /// executor, and returns what it returns.
    pub fn in_frame<R: Send + 'static>(
        &mut self,
        body: impl FnOnce(&mut JobContext<'_>, &PresentFrame<'_>, &mut Poses, &RenderRigs) -> R
        + Send
        + 'static,
    ) -> R {
        let mut reader = self.reader.take().expect("between poses");
        let mut poses = self.poses.take().expect("between poses");
        let rigs = self.rigs.clone();
        let slot: Arc<Mutex<Option<Ran<R>>>> = Arc::default();
        let out = Arc::clone(&slot);
        in_job(&self.executor, move |ctx| {
            let ran = {
                let frame = reader.acquire().expect("published");
                body(ctx, &frame, &mut poses, &rigs)
            };
            *out.lock().expect("unpoisoned") = Some((reader, poses, ran));
        });
        let (reader, poses, ran) = slot.lock().expect("unpoisoned").take().expect("the job ran");
        self.reader = Some(reader);
        self.poses = Some(poses);
        ran
    }

    /// The last pose's hand-over to `palette`.
    pub fn hand_over<F>(&self, palette: F) -> Result<HandOver>
    where
        F: FnMut(WorldKind, StableKey, &[BoneTransform]) -> Result<()>,
    {
        self.poses.as_ref().expect("between poses").hand_over(palette)
    }

    /// The last pose's palettes, as a recording closure is handed them.
    pub fn palettes(&self) -> Vec<(WorldKind, StableKey, Vec<BoneTransform>)> {
        let mut seen = Vec::new();
        let handed = self.hand_over(|kind, key, bones| {
            seen.push((kind, key, bones.to_vec()));
            Ok(())
        });
        assert_eq!(handed.expect("no error").exhausted, 0);
        seen
    }

    /// The palette of `key` posed at `fraction`.
    pub fn palette(&mut self, key: StableKey, fraction: f32) -> Vec<BoneTransform> {
        self.pose(fraction);
        let palettes = self.palettes();
        let (_, _, bones) = palettes
            .into_iter()
            .find(|(_, posed, _)| *posed == key)
            .unwrap_or_else(|| panic!("{key:?} is posed"));
        bones
    }
}

/// A sink that keeps nothing: installing one makes the next pass full.
struct Unread;

impl InstanceSink for Unread {
    fn begin(&mut self, _pass: ExtractPass) {}

    fn removed(&mut self, _keys: &[StableKey]) {}

    fn write(&self, _rows: &[InstanceRow]) {}

    fn end(&mut self) {}
}
