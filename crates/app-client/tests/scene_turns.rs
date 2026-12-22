//! The scene's turn over `lactose_renderer::Renderer` on `lactose-rhi-null`, through the
//! client's render side made with a scene (`ClientRender::with_scene`), in a shown world
//! that steps (`lactose-app`'s README, "Proof for D175", the row on the scene's turn over
//! the real renderer, cases (a), (b) and (c)).
//!
//! In cases (a) and (c) each region's set is a texture, a material that samples it, a mesh
//! and a block, made in memory, encoded as the cooker writes them, packed and mounted in a
//! store with [`client_loaders`]. Case (b) is the `streaming` scene, cooked in memory from
//! its sources. The regions are pinned, so they load without a player. The render side
//! forwards the scene's calls to the client's and records each with the turn it was made
//! in: a turn reads `RegionScene::epoch` first.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lactose_app::{
    CookedWorld, Draw, FrameCounts, FrameTime, PresentSide, Region, RegionScene, RenderSide, Shown,
    Start, StreamRefusal, Submitted, TICK_PERIOD, Workers, WorldConfig, build_shown,
    start_executor,
};
use lactose_app_client::{ClientPresent, ClientRender, GAME, client_loaders};
use lactose_asset::{PackBuilder, RegionBaseline, Storage, Store};
use lactose_asset_api::{
    Asset, AssetCatalog, AssetId, AssetRef, AssetResidency, AssetSet, AssetVersion, Budgets,
    CookedAsset, HoldId, LoadPriority, PinnedTable, PublishedAssets, Readiness, ResidencyStats,
    UntypedHandle, VersionTable,
};
use lactose_bundle::{Baseline, LayoutEntry, RegionLayout};
use lactose_core::{ErrorKind, Result, StableKey};
use lactose_ecs::RegionId;
use lactose_input_host::LatestSample;
use lactose_io::{Io, IoConfig};
use lactose_math::render::RenderPosition;
use lactose_platform::{PresentThread, present_thread};
use lactose_present_api::{InstanceSink, MeshInstance, PresentFrame, RenderTransform};
use lactose_renderer::{
    HeapLayout, Material, MaterialTexture, Mesh, MeshCluster, MeshLevel, MeshPart, Pipeline,
    SceneDesc, StaticBlock, StaticInstance, Texture, TextureFormat, TextureUse, Vertex,
};
use lactose_rhi_api::{AddressMode, Extent, Filter, QueuePath, SamplerDesc, SwapchainDesc};
use lactose_scene_gen::{Field, MESHES, Source};
use lactose_sim::{RegionAtlas, RegionControl, TickInput};
use lactose_task::{Executor, JobContext};

use crate::support::{SCENE_LEAST, bounded, client_scene, lock, null_device, null_shaders};

const EXTENT: Extent = Extent { width: 64, height: 48 };

/// The bytes the scene's defaults charge `TextureBytes` (`crates/renderer/README.md`).
const DEFAULT_TEXEL_BYTES: u64 = 8;

/// A region's texture: 2 by 2 texels of four bytes, one mip.
const TEXTURE_BYTES: u64 = 16;

// ---- The content ----

fn id(name: &str) -> AssetId {
    AssetId::from_name(&format!("scene_turns/{name}"))
}

fn cooked<T: Asset>(bytes: Vec<u8>, dependencies: &[&str]) -> CookedAsset {
    CookedAsset::new::<T>(bytes, dependencies.iter().map(|name| id(name)))
}

/// A texture of 2 by 2 texels, each byte `fill`: each `fill` is a version of its own.
fn texture(fill: u8) -> CookedAsset {
    let mut texture =
        Texture { format: TextureFormat::Rgba8Srgb, width: 2, height: 2, mips: 1, texels: vec![] };
    texture.texels = vec![fill; usize::try_from(texture.bytes()).unwrap()];
    assert_eq!(texture.bytes(), TEXTURE_BYTES);
    cooked::<Texture>(texture.encode(), &[])
}

/// A material that samples `base` for its base colour.
fn material(base: &str) -> CookedAsset {
    let sampler = SamplerDesc {
        magnify: Filter::Linear,
        minify: Filter::Linear,
        mip: Filter::Linear,
        address_u: AddressMode::ClampToEdge,
        address_v: AddressMode::ClampToEdge,
    };
    let mut textures = [None; 4];
    textures[TextureUse::BaseColour.index()] =
        Some(MaterialTexture { texture: AssetRef::new(id(base)), sampler });
    let material = Material {
        surface: 0,
        base_colour: [0.5, 0.5, 0.25, 1.0],
        emissive: [0.0; 3],
        alpha_cutoff: 0.5,
        metallic: 0.0,
        roughness: 1.0,
        normal_scale: 1.0,
        occlusion: 1.0,
        textures,
    };
    cooked::<Material>(material.encode(), &[base])
}

/// A mesh of one quad, of `material`.
fn mesh(material: &str) -> CookedAsset {
    let vertices = [(0.0, 0.0), (0.5, 0.0), (0.5, 0.5), (0.0, 0.5)].map(|(x, y)| Vertex {
        position: [x, y, 0.0],
        normal: [0.0, 0.0, 1.0],
        uv: [x, y],
    });
    let mesh = Mesh {
        radius: 2.0,
        bones: 0,
        levels: vec![MeshLevel { switch: 0.0, parts: 1 }],
        parts: vec![MeshPart { pipeline: Pipeline::new(0).expect("no axis"), clusters: 1 }],
        clusters: vec![MeshCluster { vertices: 4, triangles: 2, material: 0 }],
        materials: vec![AssetRef::new(id(material))],
        vertices: vertices.to_vec(),
        indices: vec![0, 1, 2, 0, 2, 3],
        skin: Vec::new(),
    };
    cooked::<Mesh>(mesh.encode(), &[material])
}

/// A block of two instances of `mesh`.
fn block(mesh: &str) -> CookedAsset {
    let instance = |index: i32| StaticInstance {
        transform: RenderTransform {
            position: RenderPosition { cell: [index, 0, 0], offset: [0.25, 0.0, 0.0] },
            rotation: [0.0, 0.0, 0.0, 1.0],
        },
        mesh: 0,
        scale: 1.0,
    };
    let block = StaticBlock {
        meshes: vec![AssetRef::new(id(mesh))],
        instances: vec![instance(0), instance(1)],
    };
    cooked::<StaticBlock>(block.encode(), &[mesh])
}

/// A region of the content: its ID, its atlas cell's x, and the texture its material
/// samples.
pub struct Cell {
    pub region: RegionId,
    pub x: i32,
    pub texture: &'static str,
}

impl Cell {
    fn name(&self, what: &str) -> String {
        format!("{}-{what}", self.region.0)
    }

    /// The region's set: its texture, its material, mesh and block.
    fn set(&self) -> [AssetId; 4] {
        [id(self.texture), id(&self.name("mat")), id(&self.name("mesh")), id(&self.name("block"))]
    }
}

/// A store over the pack of `cells`, each texture at fill 1, mounted and its layout
/// published; the directory its packs are in; the IO pool.
pub fn content(executor: &Executor, cells: &[Cell], dir: &Path) -> (Arc<Store>, CookedWorld, Io) {
    let mut assets: Vec<(AssetId, CookedAsset)> = Vec::new();
    let mut entries = Vec::new();
    for cell in cells {
        if !assets.iter().any(|(asset, _)| *asset == id(cell.texture)) {
            assets.push((id(cell.texture), texture(1)));
        }
        let (mat, mesh_name, block_name) =
            (cell.name("mat"), cell.name("mesh"), cell.name("block"));
        assets.push((id(&mat), material(cell.texture)));
        assets.push((id(&mesh_name), mesh(&mat)));
        assets.push((id(&block_name), block(&mesh_name)));
        let baseline = Baseline::from_rows(AssetSet::from_iter(cell.set()), [], []).unwrap();
        assets.push(RegionBaseline::cook(&baseline));
        entries.push(LayoutEntry {
            region: cell.region.0,
            x: cell.x,
            y: 0,
            seed: cell.region.0,
            baseline: baseline.content_hash(),
        });
    }
    let layout = RegionLayout::from_entries(entries).unwrap();
    assets.push(layout.cook());
    let mut pack = PackBuilder::new();
    for (asset, cooked) in &assets {
        pack.add(*asset, cooked, Storage::Raw).unwrap();
    }
    let platform = Arc::clone(executor.platform());
    let io = Io::start(&*platform, IoConfig::for_platform(&*platform)).unwrap();
    let path = dir.join("content.pack");
    executor.block_on(io.replace(path.clone(), pack.finish().unwrap())).unwrap();
    let store = Arc::new(Store::new(executor.clone(), io.clone(), client_loaders()).unwrap());
    executor.block_on(store.mount(path)).unwrap();
    store.request_newest(RegionLayout::ID, LoadPriority(u8::MAX));
    executor.block_on(store.settled());
    let Readiness::Ready(layout) = store.newest(RegionLayout::ID) else {
        panic!("the pack publishes the layout");
    };
    let layout = layout.downcast::<RegionLayout>().unwrap();
    let cooked = CookedWorld { store: Arc::clone(&store) as Arc<dyn AssetResidency>, layout };
    (store, cooked, io)
}

/// The regions of `cells`, each pinned.
pub fn pinned(cells: &[Cell]) -> BTreeSet<RegionId> {
    cells.iter().map(|cell| cell.region).collect()
}

/// A store over the pack `sources` cook to in memory, mounted and its layout published; the IO
/// pool.
pub fn cooked_scene(executor: &Executor, sources: Vec<Source>, dir: &Path) -> (CookedWorld, Io) {
    let (_, cooked, io) = cooked_packs(executor, sources, &[], dir);
    (cooked, io)
}

/// [`cooked_scene`], with the packs `beside` mounted after its own, each a file's name and bytes, and
/// the store as its own type.
pub fn cooked_packs(
    executor: &Executor,
    sources: Vec<Source>,
    beside: &[(&str, Vec<u8>)],
    dir: &Path,
) -> (Arc<Store>, CookedWorld, Io) {
    let sources = sources.into_iter().map(|s| (s.path, s.bytes)).collect();
    let cooked = lactose_cook::cook_in_memory(&sources).expect("the scene's sources cook");
    let mut pack = PackBuilder::new();
    for (published, asset) in &cooked {
        pack.add(published.id, asset, Storage::Raw).unwrap();
    }
    drop(cooked);
    let platform = Arc::clone(executor.platform());
    let io = Io::start(&*platform, IoConfig::for_platform(&*platform)).unwrap();
    let store = Store::new(executor.clone(), io.clone(), client_loaders()).unwrap();
    let scene = [("scene.pack", pack.finish().unwrap())];
    for (name, bytes) in scene.iter().chain(beside) {
        let path = dir.join(name);
        executor.block_on(io.replace(path.clone(), bytes.clone())).unwrap();
        executor.block_on(store.mount(path)).unwrap();
    }
    store.request_newest(RegionLayout::ID, LoadPriority(u8::MAX));
    executor.block_on(store.settled());
    let Readiness::Ready(layout) = store.newest(RegionLayout::ID) else {
        panic!("the pack publishes the layout");
    };
    let layout = layout.downcast::<RegionLayout>().unwrap();
    let store = Arc::new(store);
    (Arc::clone(&store), CookedWorld { store, layout }, io)
}

/// Mounts a pack that holds `texture` at `fill`, as a later cook does.
fn publish(executor: &Executor, store: &Store, io: &Io, dir: &Path, texture_name: &str, fill: u8) {
    let mut pack = PackBuilder::new();
    pack.add(id(texture_name), &texture(fill), Storage::Raw).unwrap();
    let path = dir.join(format!("{texture_name}-{fill}.pack"));
    executor.block_on(io.replace(path.clone(), pack.finish().unwrap())).unwrap();
    executor.block_on(store.mount(path)).unwrap();
}

// ---- The scene ----

/// A call of the scene, with the turn it was made in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Call {
    Admit { turn: u64, region: RegionId, answer: std::result::Result<u64, ErrorKind> },
    Release { turn: u64, region: RegionId },
}

#[derive(Default)]
struct Calls {
    turn: u64,
    calls: Vec<Call>,
}

/// The client's render side with a scene, its scene's calls recorded.
struct Recorded {
    inner: ClientRender,
    calls: Arc<Mutex<Calls>>,
}

impl RegionScene for Recorded {
    fn admit(&mut self, region: RegionId, assets: &[UntypedHandle]) -> Result<u64> {
        let answer = self.inner.admit(region, assets);
        let mut calls = lock(&self.calls);
        let turn = calls.turn;
        let recorded = answer.as_ref().map(|&bytes| bytes).map_err(|error| error.kind());
        calls.calls.push(Call::Admit { turn, region, answer: recorded });
        answer
    }

    fn release(&mut self, region: RegionId) -> Result<()> {
        let mut calls = lock(&self.calls);
        let turn = calls.turn;
        calls.calls.push(Call::Release { turn, region });
        drop(calls);
        self.inner.release(region)
    }

    fn epoch(&self) -> u64 {
        lock(&self.calls).turn += 1;
        self.inner.epoch()
    }
}

impl RenderSide for Recorded {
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
        self.inner.submit()
    }
}

/// The scene's capacities: room for everything the tests' regions name, the textures'
/// bytes `texture_bytes`, and no more than `texture_bytes` allows.
pub fn capacities(texture_bytes: u64) -> SceneDesc<'static> {
    SceneDesc {
        static_instances: 16,
        mesh_records: 16,
        clusters: 16,
        vertices: 64,
        index_bytes: 256,
        skin_vertices: 0,
        materials: 8,
        textures: 6,
        texture_bytes,
        entries: 256,
        triangles: [256; Pipeline::COUNT],
        skinned_vertices: 0,
        palette_bones: 0,
        arrival_bytes: 4096,
        texture_lanes: 1,
        heap: HeapLayout { caller: 2, transients: 2 },
        shaders: None,
    }
}

/// The bytes of arrivals a frame of case (b) carries.
const MIGRANT_ARRIVAL_BYTES: u32 = 1 << 16;

/// Case (b)'s capacities: room for two regions of `streaming` and the migrant's mesh,
/// many times over in every pool, so that the headroom rule of *Budgets* refuses nothing.
fn migrant_capacities() -> SceneDesc<'static> {
    let mut triangles = [0; Pipeline::COUNT];
    triangles[0] = 1 << 20;
    SceneDesc {
        static_instances: 1 << 14,
        mesh_records: 1024,
        clusters: 1 << 14,
        vertices: 1 << 20,
        index_bytes: 1 << 22,
        skin_vertices: 0,
        materials: 256,
        textures: 6,
        texture_bytes: 1 << 12,
        entries: 1 << 16,
        triangles,
        skinned_vertices: 0,
        palette_bones: 0,
        arrival_bytes: MIGRANT_ARRIVAL_BYTES,
        texture_lanes: 1,
        heap: HeapLayout { caller: 2, transients: 2 },
        shaders: None,
    }
}

/// A shown world over `cooked`, `Anchored` with the regions of `pinned` pinned, its render
/// side the client's with a scene of the capacities `scene` and the null stages, stepped
/// by [`Session::step`].
struct Session {
    executor: Executor,
    shown: Option<Shown>,
    thread: Option<PresentThread<Box<dyn PresentSide>>>,
    input: Arc<LatestSample>,
    calls: Arc<Mutex<Calls>>,
    refusals: Vec<StreamRefusal>,
    steps: u32,
    start: Instant,
}

impl Session {
    fn new(
        executor: &Executor,
        cooked: CookedWorld,
        pinned: BTreeSet<RegionId>,
        scene: SceneDesc<'static>,
    ) -> Self {
        let mut world = WorldConfig::shown();
        world.regions = RegionControl::Anchored {
            atlas: RegionAtlas::from_layout(&cooked.layout).unwrap(),
            pinned,
        };
        let (device, _control, _said) = null_device(SCENE_LEAST);
        let swapchain = device.create_swapchain(&SwapchainDesc { extent: EXTENT }).unwrap();
        let shaders = null_shaders();
        let scene = client_scene(scene);
        let input = Arc::new(LatestSample::new());
        let inner =
            ClientRender::with_scene(&device, &shaders, &scene, Arc::clone(&input), None).unwrap();
        let calls = Arc::new(Mutex::new(Calls::default()));
        let render = Recorded { inner, calls: Arc::clone(&calls) };
        let present = ClientPresent::new(Arc::clone(&device), swapchain, &shaders).unwrap();
        let platform = Arc::clone(executor.platform());
        let (lane, thread) =
            present_thread(&*platform, Box::new(present) as Box<dyn PresentSide>).unwrap();
        let shown =
            build_shown(executor, &GAME, world, Start::Fresh, cooked, Box::new(render), lane)
                .expect("the shown world");
        Self {
            executor: executor.clone(),
            shown: Some(shown),
            thread: Some(thread),
            input,
            calls,
            refusals: Vec::new(),
            steps: 0,
            start: Instant::now(),
        }
    }

    /// One step and its frame, a millisecond after the last: no failure, and the step's
    /// refusals kept.
    fn step(&mut self) {
        self.input.publish(lactose_app_client::FIXED_SAMPLE);
        let time = FrameTime { now: self.start + TICK_PERIOD * self.steps, fraction: 0.5 };
        let shown = self.shown.take().expect("a world");
        let stepped = shown.step(&self.executor, TickInput::default(), time, Some(EXTENT));
        let (next, output, _) = bounded(&self.executor, stepped, "a step").expect("the step");
        assert!(output.failures.is_empty(), "{:?}", output.failures);
        self.refusals.extend(output.refusals);
        self.shown = Some(next);
        self.steps += 1;
        std::thread::sleep(Duration::from_millis(1));
    }

    /// Steps until `done` holds of the scene's calls, within a bound only a broken rule
    /// reaches.
    fn until(&mut self, what: &str, done: impl Fn(&[Call]) -> bool) {
        for _ in 0..20_000 {
            if done(&lock(&self.calls).calls) {
                return;
            }
            self.step();
        }
        panic!("{what}: {:?}", lock(&self.calls).calls);
    }

    fn calls(&self) -> Vec<Call> {
        lock(&self.calls).calls.clone()
    }

    fn shown(&self) -> &Shown {
        self.shown.as_ref().expect("a world")
    }

    fn shown_mut(&mut self) -> &mut Shown {
        self.shown.as_mut().expect("a world")
    }

    fn stop(mut self) {
        let shown = self.shown.take().expect("a world");
        let stopped = bounded(&self.executor, shown.stop(), "the stop").expect("stopped");
        let thread = self.thread.take().expect("the present thread");
        drop(bounded(&self.executor, thread.stop(), "the present thread's stop"));
        drop(stopped);
    }
}

/// A directory of the test's own: a test is a process of its own under nextest.
pub fn directory(name: &str) -> PathBuf {
    let dir =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name).join(std::process::id().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn admitted(calls: &[Call], region: RegionId) -> usize {
    calls
        .iter()
        .filter(|call| matches!(call, Call::Admit { region: r, answer: Ok(_), .. } if *r == region))
        .count()
}

/// Case (c): the late free of a released texture refuses a readmission for the pool's
/// bytes, counts one `Scene`, and is admitted in a later turn.
///
/// One region, its texture's bytes the room `TextureBytes` has beside the defaults'. The
/// texture is published again at another version, so the region's table moves: in that
/// turn the region is released and admitted with its new table, and the old texture's
/// bytes are freed only at an `open` after the frames that listed it reached their point,
/// so the admission is refused for `TextureBytes` (`ResourceExhausted`). The region is
/// reported once as `Scene`, and admitted in a later turn, its bytes counted as a
/// readmission's.
#[test]
fn a_readmission_refused_for_a_late_freed_texture_is_admitted_in_a_later_turn() {
    let dir = directory("scene_turns_late");
    let executor = start_executor(Workers { frame_workers: Some(2), ..Workers::default() })
        .expect("an executor");
    let one = RegionId(1);
    let cells = [Cell { region: one, x: 0, texture: "1-tex" }];
    let (store, cooked, io) = content(&executor, &cells, &dir);
    let scene = capacities(DEFAULT_TEXEL_BYTES + TEXTURE_BYTES);
    let mut session = Session::new(&executor, cooked, pinned(&cells), scene);

    session.until("the region admitted", |calls| admitted(calls, one) == 1);
    // Frames that list the texture's slot.
    for _ in 0..4 {
        session.step();
    }
    let before = session.calls().len();
    let published = session.steps;
    publish(&executor, &store, &io, &dir, "1-tex", 2);
    session.until("the region admitted again", |calls| admitted(calls, one) == 2);

    // A release and a refused admit in one turn; an admit in a later turn, after any
    // other refused for the same bytes before the `open` that frees them.
    let calls = session.calls()[before..].to_vec();
    let [
        Call::Release { turn: released, region: r1 },
        Call::Admit { turn: refused, region: r2, answer: Err(kind) },
        ref again @ ..,
        Call::Admit { turn: later, region: r3, answer: Ok(bytes) },
    ] = calls[..]
    else {
        panic!("a release, a refused admit and an admit: {calls:?}");
    };
    assert_eq!((r1, r2, r3), (one, one, one));
    assert_eq!(kind, ErrorKind::ResourceExhausted, "refused for the pool's bytes");
    assert_eq!(released, refused, "released and admitted in one turn");
    assert!(later > refused, "admitted in a later turn: {calls:?}");
    let exhausted = Err(ErrorKind::ResourceExhausted);
    assert!(
        again.iter().all(|call| matches!(call, Call::Admit { region, answer, .. } if *region == one && *answer == exhausted)),
        "{calls:?}"
    );
    println!("refused again {} times before the turn that admitted it", again.len());
    let scene: Vec<&StreamRefusal> =
        session.refusals.iter().filter(|r| matches!(r, StreamRefusal::Scene { .. })).collect();
    assert_eq!(
        scene,
        [&StreamRefusal::Scene { region: one, kind: ErrorKind::ResourceExhausted }],
        "reported once"
    );
    let stats = session.shown().server().stream();
    assert_eq!(stats.refused_scene, 1);
    assert_eq!((stats.readmitted, stats.readmitted_bytes), (1, bytes));
    println!(
        "readmitted {bytes} bytes; turns from the refusal to the admission {}; frames from the \
         publish to the admission {}; arrival_bytes 4096; texture_bytes {}",
        later - refused,
        session.steps - published,
        DEFAULT_TEXEL_BYTES + TEXTURE_BYTES
    );

    session.stop();
    io.shutdown();
    executor.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Case (a) ----

/// A store whose `pinned` answers `Pending` once for the first hold that names `late`'s
/// asset after `armed` is set and the store's own answer names a version of `shared`
/// other than `old`, and whose generation then moves by one: that hold's table moves a
/// poll after every other hold's.
struct Late {
    inner: Arc<Store>,
    state: Mutex<LateState>,
}

#[derive(Default)]
struct LateState {
    sets: std::collections::BTreeMap<u64, AssetSet>,
    armed: Option<(AssetId, AssetId, AssetVersion)>,
    moves: u64,
    held_back: u32,
}

impl PublishedAssets for Late {
    fn request(&self, id: AssetId, version: AssetVersion, priority: LoadPriority) {
        self.inner.request(id, version, priority);
    }

    fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
        self.inner.get(id, version)
    }
}

impl AssetCatalog for Late {
    fn request_newest(&self, id: AssetId, priority: LoadPriority) {
        self.inner.request_newest(id, priority);
    }

    fn newest(&self, id: AssetId) -> Readiness<UntypedHandle> {
        self.inner.newest(id)
    }

    fn resolve(&self, set: &AssetSet) -> Readiness<VersionTable> {
        self.inner.resolve(set)
    }

    fn generation(&self) -> u64 {
        self.inner.generation() + lock(&self.state).moves
    }
}

impl AssetResidency for Late {
    fn hold(&self, set: &AssetSet, priority: LoadPriority) -> HoldId {
        let hold = self.inner.hold(set, priority);
        lock(&self.state).sets.insert(hold.to_bits(), set.clone());
        hold
    }

    fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
        let answer = self.inner.pinned(hold);
        let mut state = lock(&self.state);
        if let Some((late, shared, old)) = state.armed
            && state.sets.get(&hold.to_bits()).is_some_and(|set| set.contains(late))
            && let Some(Readiness::Ready(table)) = &answer
            && table.table().get(shared).is_some_and(|version| version != old)
        {
            state.armed = None;
            state.moves += 1;
            state.held_back += 1;
            return Some(Readiness::Pending);
        }
        answer
    }

    fn release(&self, hold: HoldId) -> Result<()> {
        lock(&self.state).sets.remove(&hold.to_bits());
        self.inner.release(hold)
    }

    fn unload(&self, id: AssetId, version: AssetVersion) {
        self.inner.unload(id, version);
    }

    fn set_budgets(&self, budgets: Budgets) {
        self.inner.set_budgets(budgets);
    }

    fn stats(&self) -> ResidencyStats {
        self.inner.stats()
    }
}

/// Case (a): two regions share an asset, and one region's table moves a poll before the
/// other's. The driver meets the version disagreement with no refused call.
///
/// Regions 1 and 2 sample one texture. It is published again at another version, and the
/// store holds region 2's later table back for one poll. Region 1's table moves first and
/// disagrees with the table the scene holds for region 2: region 1 is held back, drawn at
/// its older table, reported once as `Scene` (`VersionMismatch`), with no call. At the
/// next poll region 2's table moves too, and both move in one turn: released, both, then
/// admitted, each with its new table. No call of the scene is refused.
#[test]
fn two_regions_whose_shared_texture_moves_a_poll_apart_move_in_one_turn_with_no_refusal() {
    let dir = directory("scene_turns_shared");
    let executor = start_executor(Workers { frame_workers: Some(2), ..Workers::default() })
        .expect("an executor");
    let (one, two) = (RegionId(1), RegionId(2));
    let cells = [
        Cell { region: one, x: 0, texture: "shared-tex" },
        Cell { region: two, x: 1, texture: "shared-tex" },
    ];
    let (store, cooked, io) = content(&executor, &cells, &dir);
    let late = Arc::new(Late { inner: Arc::clone(&store), state: Mutex::default() });
    let cooked = CookedWorld { store: Arc::clone(&late) as Arc<dyn AssetResidency>, ..cooked };
    let mut session = Session::new(&executor, cooked, pinned(&cells), capacities(1 << 12));

    session.until("both regions admitted", |calls| {
        admitted(calls, one) == 1 && admitted(calls, two) == 1
    });
    for _ in 0..4 {
        session.step();
    }
    let Readiness::Ready(handle) = store.newest(id("shared-tex")) else {
        panic!("the regions hold the shared texture");
    };
    let old = handle.version();
    let before = session.calls().len();
    lock(&late.state).armed = Some((id("2-block"), id("shared-tex"), old));
    publish(&executor, &store, &io, &dir, "shared-tex", 2);
    session.until("both admitted again", |calls| {
        admitted(calls, one) == 2 && admitted(calls, two) == 2
    });
    assert_eq!(lock(&late.state).held_back, 1, "region 2's table was held back a poll");

    let calls = session.calls();
    assert!(
        calls.iter().all(|call| !matches!(call, Call::Admit { answer: Err(_), .. })),
        "no call refused: {calls:?}"
    );
    let after = &calls[before..];
    let turn = match after.first() {
        Some(&Call::Release { turn, .. }) => turn,
        other => panic!("a release first: {other:?} of {after:?}"),
    };
    let ok = |region| move |call: &Call| matches!(call, Call::Admit { region: r, answer: Ok(_), .. } if *r == region);
    assert!(
        matches!(
            after,
            [
                Call::Release { region: r1, .. },
                Call::Release { region: r2, .. },
                first,
                second,
            ] if *r1 == one && *r2 == two && ok(one)(first) && ok(two)(second)
        ),
        "both released, then both admitted: {after:?}"
    );
    assert!(
        after.iter().all(|call| match *call {
            Call::Admit { turn: t, .. } | Call::Release { turn: t, .. } => t == turn,
        }),
        "in one turn: {after:?}"
    );
    let scene: Vec<&StreamRefusal> =
        session.refusals.iter().filter(|r| matches!(r, StreamRefusal::Scene { .. })).collect();
    assert_eq!(
        scene,
        [&StreamRefusal::Scene { region: one, kind: ErrorKind::VersionMismatch }],
        "region 1 held back once, with no call"
    );
    assert_eq!(session.shown().server().stream().refused_scene, 1);

    session.stop();
    io.shutdown();
    executor.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Case (b) ----

/// Case (b), the migrant: `streaming`'s placement 9 crosses from its home `(-3, -4)` into
/// `(-2, -4)`, whose sets do not name its mesh. The destination's set widens by that mesh,
/// and the scene releases the destination and admits it again in one turn, with no refusal
/// and no failure.
///
/// Both regions are pinned, and the migrant is moved between two steps with
/// `World::move_to_region`, as a system's command would at the step's apply. The move
/// raises no `AssetFailure` (each step asserts none), `StreamStats::widened` rises by one,
/// and `readmitted_bytes` by that admission's bytes, at a stated `arrival_bytes`. The
/// frames until nothing of the destination is pending are `memory-m3`'s to read: no reading
/// of `RegionStatus::pending` reaches a test through `ClientRender`.
#[test]
fn the_streaming_migrant_widens_its_destination_which_is_readmitted_in_one_turn() {
    let dir = directory("scene_turns_migrant");
    let executor = start_executor(Workers { frame_workers: Some(2), ..Workers::default() })
        .expect("an executor");
    let (cooked, io) = cooked_scene(&executor, Field::streaming().sources().unwrap(), &dir);
    let at = |x: i32, y: i32| {
        let entries = cooked.layout.entries();
        let entry = entries.iter().find(|entry| (entry.x, entry.y) == (x, y));
        RegionId(entry.expect("a region at the cell").region)
    };
    let (home, destination) = (at(-3, -4), at(-2, -4));
    let pinned = BTreeSet::from([home, destination]);
    let mut session = Session::new(&executor, cooked, pinned, migrant_capacities());
    session.until("both regions admitted", |calls| {
        admitted(calls, home) == 1 && admitted(calls, destination) == 1
    });

    let mesh = AssetId::from_name(&format!("field/mesh-{:02}.mesh", MESHES - 1));
    let world = session.shown_mut().server_mut().simulation_mut().world_mut();
    let named = |key: StableKey| world.get::<MeshInstance>(key).map(|instance| instance.mesh.id());
    let migrants: Vec<StableKey> =
        world.entities_in(home).filter(|&key| named(key) == Some(mesh)).collect();
    let [migrant] = migrants[..] else { panic!("one row of the migrant's mesh: {migrants:?}") };
    let table = |world: &lactose_ecs::World, region| {
        world.region_assets(region).expect("a table").table().get(mesh)
    };
    assert!(table(world, destination).is_none(), "the destination's table lacks the mesh");
    let (before, stats) = (session.calls().len(), session.shown().server().stream());
    let world = session.shown_mut().server_mut().simulation_mut().world_mut();
    world.move_to_region(migrant, destination).unwrap();
    let moved = session.steps;
    session.until("the destination admitted again", |calls| admitted(calls, destination) == 2);

    let calls = session.calls()[before..].to_vec();
    let [
        Call::Release { turn: released, region: r1 },
        Call::Admit { turn: admitted_in, region: r2, answer: Ok(bytes) },
    ] = calls[..]
    else {
        panic!("one release and one admit: {calls:?}");
    };
    assert_eq!((r1, r2), (destination, destination));
    assert_eq!(released, admitted_in, "released and admitted in one turn");
    let world = session.shown().server().simulation().world();
    assert!(table(world, destination).is_some(), "the destination's table names the mesh");
    assert_eq!(world.region_of(migrant), Some(destination));
    let after = session.shown().server().stream();
    assert_eq!(after.widened, stats.widened + 1);
    assert_eq!(after.readmitted, stats.readmitted + 1);
    assert_eq!(after.readmitted_bytes - stats.readmitted_bytes, bytes);
    assert_eq!(after.refused_scene, 0);
    assert!(session.refusals.is_empty(), "{:?}", session.refusals);
    println!(
        "regions {} and {}; readmitted {bytes} bytes; frames from the move to the admission {}; \
         arrival_bytes {MIGRANT_ARRIVAL_BYTES}",
        home.0,
        destination.0,
        session.steps - moved
    );

    session.stop();
    io.shutdown();
    executor.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
