//! The field on a device and the cull's reference (`lactose-renderer`'s README, "The scene's
//! proof"): the field's content, a rig of a renderer with a G-buffer and a scene, the frames it
//! carries and reads back, and the comparison of one with the rule evaluated on the host, which
//! the doc of `lactose-renderer`'s `device::cull` tests states.

use std::collections::BTreeMap;
use std::sync::Arc;

use lactose_asset_api::{AssetId, AssetRef, AssetVersion, UntypedHandle};
use lactose_core::{StableKey, Tick};
use lactose_ecs::WorldKind;
use lactose_input_host::{LatestSample, RawSample};
use lactose_math::render::RenderPosition;
use lactose_math::{Scalar, Vec3};
use lactose_present_api::{ExtractPass, InstanceRow, InstanceSink, Light, RenderTransform};
use lactose_render_graph::{
    BufferId, BufferImport, CopyPassDecl, FrameDecl, FrameEdge, GraphDesc, ImageImport,
    RecordedFrame, RenderGraph, TransientMemory,
};
use lactose_renderer::{
    CameraLatch, ClusterRecord, CullCounts, CullReport, CullShaders, DrawEntry, FrameView,
    GBufferDesc, HeapLayout, InstancePlace, InstanceTurn, LatchedCamera, LightBin, LightSet,
    LightingShaders, Material, MaterialRecord, Mesh, MeshCluster, MeshLevel, MeshPart, MeshRecord,
    Opened, Pipeline, PipelineRange, PlacedLight, Projection, RegionArrival, Renderer,
    RendererDesc, SceneDesc, SceneShaders, Shaders, SkinVertex, StagePair, Vertex, ViewData,
};
use lactose_rhi_api::{
    BufferCopy, BufferDesc, BufferHandle, BufferUsage, Device, Encoder, Extent, ImageDesc,
    ImageHandle, ImageMemory, ImageState, ImageUsage, IndexedIndirectArgs, MemoryClass, QueueRole,
    Sharing, StateOn, TimelinePoint,
};
use lactose_scene_gen::{CookedField, Field, Placement, Station};
use lactose_task::JobContext;

use super::band::Submitted;
use super::{PATIENCE, REGION, TARGET, cooked, key, world_pass};

/// What the test writes over the compacted buffer and the arguments before a compared
/// frame: no index the compaction writes, which is below `2^32 - 1` (`DrawEntry::index`).
pub const CANARY: u32 = u32::MAX;

/// The field's materials sample no texture.
pub const HEAP: HeapLayout = HeapLayout { caller: 0, transients: 0 };

// ---- The content ----

/// The field a device's run places: `field-500k`, and `field-5k` under lavapipe.
pub fn the_field(device: &dyn Device) -> Field {
    if device.info().adapter.to_lowercase().contains("llvmpipe") {
        Field::field_5k()
    } else {
        Field::field_500k()
    }
}

/// The field, cooked, and the assets a test adds to its region: a mesh with bones and its
/// material, which a renderer with no pre-pass never skins.
pub struct Content {
    pub field: Field,
    pub placements: Vec<Placement>,
    pub cooked: CookedField,
    /// The field's meshes by their index among its 64, and their IDs.
    pub meshes: Vec<(AssetId, Mesh)>,
    pub skinned: Mesh,
    /// The scene's `arrival_bytes`.
    pub arrival_bytes: u32,
}

impl Content {
    pub fn new(field: Field) -> Self {
        let placements = field.placements().expect("the placements");
        let cooked = field.cook().expect("the field cooks");
        let mut meshes = Vec::new();
        for ((published, _), handle) in cooked.assets().iter().zip(cooked.handles()) {
            let Some(index) = mesh_index(&published.name) else { continue };
            let mesh = handle.clone().downcast::<Mesh>().expect("a mesh");
            meshes.push((index, published.id, (*mesh).clone()));
        }
        meshes.sort_by_key(|&(index, ..)| index);
        assert!(meshes.iter().enumerate().all(|(at, &(index, ..))| at == index));
        let meshes = meshes.into_iter().map(|(_, id, mesh)| (id, mesh)).collect();
        Self { field, placements, cooked, meshes, skinned: skinned(), arrival_bytes: 32 << 20 }
    }

    /// The field's assets with its static block where `block` is set, and the test's, for
    /// the region's arrival.
    pub fn assets(&self, block: bool) -> Vec<UntypedHandle> {
        let mut assets = self.cooked.handles().to_vec();
        if block {
            let block = self.cooked.block(&self.placements).expect("the field's block");
            assets.push(handle("field/block", block));
        }
        assets.push(handle("spare/skinned.material", plain()));
        assets.push(handle("spare/skinned.mesh", self.skinned.clone()));
        assets
    }

    pub fn all_meshes(&self) -> impl Iterator<Item = &Mesh> + Clone {
        self.meshes.iter().map(|(_, mesh)| mesh).chain([&self.skinned])
    }

    /// The scene's capacities with `entries` and `triangles`, for `statics` static
    /// instances.
    pub fn scene<'a>(
        &self,
        shaders: SceneShaders<'a>,
        statics: u32,
        entries: u32,
        triangles: [u32; Pipeline::COUNT],
    ) -> SceneDesc<'a> {
        let all = self.all_meshes();
        let records = all.clone().map(|m| 1 + m.levels.len() + m.parts.len()).sum::<usize>();
        let clusters = all.clone().map(|m| m.clusters.len()).sum::<usize>();
        let vertices = all.clone().map(|m| m.vertices.len()).sum::<usize>();
        let index_bytes = all.map(|m| m.indices.len()).sum::<usize>().next_multiple_of(4);
        SceneDesc {
            static_instances: statics.max(1),
            mesh_records: records as u32,
            clusters: clusters as u32,
            vertices: vertices as u32,
            index_bytes: index_bytes as u32,
            skin_vertices: self.skinned.skin.len() as u32,
            materials: self.meshes.len() as u32 + 1,
            // The two defaults, and no texture of the content's own.
            textures: 2,
            texture_bytes: 1024,
            entries,
            triangles,
            skinned_vertices: self.skinned.vertices.len() as u32,
            palette_bones: self.skinned.bones,
            arrival_bytes: self.arrival_bytes,
            texture_lanes: 1,
            heap: HEAP,
            shaders: Some(shaders),
        }
    }

    /// The entries and the triangles of each pipeline the host's rule draws of the field
    /// from the heaviest of `views`, plus a quarter: decision 5.6's provisional capacity.
    pub fn needed(&self, views: &[ViewData]) -> (u32, [u32; Pipeline::COUNT]) {
        let loads: Vec<Vec<Load>> = self.meshes.iter().map(|(_, mesh)| loads(mesh)).collect();
        let mut entries = 0;
        let mut triangles = [0; Pipeline::COUNT];
        for view in views {
            let (mut e, mut t) = (0, [0; Pipeline::COUNT]);
            for placement in &self.placements {
                let mesh = &self.meshes[placement.mesh as usize].1;
                let position = RenderTransform::from_sim(&placement.transform).position;
                let place = InstancePlace {
                    previous: position,
                    current: position,
                    scale: placement.scale.to_f32(),
                    mesh: placement.mesh,
                    flags: InstancePlace::LIVE,
                    skin: InstancePlace::NO_SKIN,
                };
                let switches: Vec<f32> = mesh.levels.iter().map(|level| level.switch).collect();
                if let Some(level) = view.cull(&place, 1.0, mesh.radius, &switches) {
                    let load = &loads[placement.mesh as usize][level as usize];
                    e += load.clusters;
                    for (sum, add) in t.iter_mut().zip(load.triangles) {
                        *sum += add;
                    }
                }
            }
            entries = entries.max(e);
            for (most, now) in triangles.iter_mut().zip(t) {
                *most = (*most).max(now);
            }
        }
        // A quarter over, the provisional capacity of decision 5.6, which also holds the
        // instances within a margin the device may draw finer.
        let room = |n: u32| n + n.div_ceil(4);
        (room(entries), triangles.map(|t| if t == 0 { 0 } else { room(t) }))
    }
}

/// The index among the field's meshes of the asset `name`, where it is one.
pub fn mesh_index(name: &str) -> Option<usize> {
    name.strip_prefix("field/mesh-")?.strip_suffix(".mesh")?.parse().ok()
}

pub fn handle<T: lactose_asset_api::Asset>(name: &str, asset: T) -> UntypedHandle {
    let version = AssetVersion::from_bits(1).expect("non-zero");
    UntypedHandle::new(AssetId::from_name(name), version, asset)
}

/// A material of factors alone.
pub fn plain() -> Material {
    Material {
        surface: 0,
        base_colour: [1.0; 4],
        emissive: [0.0; 3],
        alpha_cutoff: 0.5,
        metallic: 0.0,
        roughness: 1.0,
        normal_scale: 1.0,
        occlusion: 1.0,
        textures: [None; 4],
    }
}

/// A quad with one bone: one level, one part of `Pipeline::SKINNED`, one cluster.
pub fn skinned() -> Mesh {
    let vertices = [(0.0, 0.0), (0.5, 0.0), (0.5, 0.5), (0.0, 0.5)]
        .map(|(x, y)| Vertex { position: [x, y, 0.0], normal: [0.0, 0.0, 1.0], uv: [x, y] })
        .to_vec();
    Mesh {
        radius: 1.0,
        bones: 1,
        levels: vec![MeshLevel { switch: 0.0, parts: 1 }],
        parts: vec![MeshPart {
            pipeline: Pipeline::new(Pipeline::SKINNED).expect("an axis"),
            clusters: 1,
        }],
        clusters: vec![MeshCluster { vertices: 4, triangles: 2, material: 0 }],
        materials: vec![AssetRef::new(AssetId::from_name("spare/skinned.material"))],
        vertices,
        indices: vec![0, 1, 2, 0, 2, 3],
        skin: vec![SkinVertex { joints: [0; 4], weights: [255, 0, 0, 0] }; 4],
    }
}

/// What one level of a mesh draws: its clusters and each pipeline's triangles.
pub struct Load {
    pub clusters: u32,
    pub triangles: [u32; Pipeline::COUNT],
}

pub fn loads(mesh: &Mesh) -> Vec<Load> {
    let mut part = 0;
    let mut cluster = 0;
    let mut out = Vec::new();
    for level in &mesh.levels {
        let mut load = Load { clusters: 0, triangles: [0; Pipeline::COUNT] };
        for p in &mesh.parts[part..part + level.parts as usize] {
            for c in &mesh.clusters[cluster..cluster + p.clusters as usize] {
                load.triangles[p.pipeline.index() as usize] += c.triangles;
            }
            load.clusters += p.clusters;
            cluster += p.clusters as usize;
        }
        part += level.parts as usize;
        out.push(load);
    }
    out
}

/// The field's moving placements as dynamic rows at their transforms, not interpolated.
pub fn moving_rows(content: &Content) -> Vec<InstanceRow> {
    content
        .placements
        .iter()
        .enumerate()
        .filter(|(_, placement)| placement.moving)
        .map(|(at, placement)| InstanceRow {
            key: key(at as u64),
            mesh: AssetRef::new(content.meshes[placement.mesh as usize].0),
            transform: RenderTransform::from_sim(&placement.transform),
            no_interpolate: true,
        })
        .collect()
}

/// The field's moving rows twice, the second set each a centimetre along x from the first: a
/// frame writes the set its tick does not share with the frame before.
pub fn moving_sets(content: &Content) -> [Vec<InstanceRow>; 2] {
    let still = moving_rows(content);
    let moved: Vec<InstanceRow> = still
        .iter()
        .map(|row| {
            let mut row = *row;
            row.transform.position.offset[0] += 0.01;
            row
        })
        .collect();
    [still, moved]
}

/// The point `metres` from the origin's centre as a cell and an offset within it, each
/// offset rounded once.
pub fn position(metres: [f64; 3]) -> RenderPosition {
    let size = f64::from(RenderPosition::CELL_SIZE);
    let cell = metres.map(|x| (x / size).round());
    RenderPosition {
        cell: cell.map(|c| c as i32),
        offset: core::array::from_fn(|a| (metres[a] - cell[a] * size) as f32),
    }
}

// ---- The lights ----

pub fn scalar(x: f64) -> Scalar {
    Scalar::from_f64(x)
}

pub fn colour([r, g, b]: [f64; 3]) -> Vec3 {
    Vec3::new(scalar(r), scalar(g), scalar(b))
}

pub fn point(rgb: [f64; 3], intensity: f64, range: f64) -> Light {
    Light::point(colour(rgb), scalar(intensity), scalar(range))
}

/// The lighting's seven cooked stages, in `LightingShaders`' order.
pub fn lighting_stages() -> [lactose_rhi_api::CookedShader; 7] {
    [
        "renderer/depth_only.vs_main",
        "renderer/depth_only.fs_main",
        "renderer/forward.vs_main",
        "renderer/forward.fs_main",
        "renderer/bin.cs_main",
        "renderer/lighting.vs_main",
        "renderer/lighting.fs_main",
    ]
    .map(cooked)
}

/// `count` point lights of six metres on a grid of a forty-metre square about `pivot`, a
/// metre and a half above it: the band's lit frame.
pub fn lights_about(pivot: RenderPosition, count: u32) -> Vec<PlacedLight> {
    let size = f64::from(RenderPosition::CELL_SIZE);
    let centre: [f64; 3] =
        core::array::from_fn(|a| f64::from(pivot.cell[a]) * size + f64::from(pivot.offset[a]));
    let side = (f64::from(count).sqrt().ceil() as u32).max(1);
    let step = 40.0 / f64::from(side);
    (0..count)
        .map(|k| {
            let along = |n: u32| -20.0 + (f64::from(n) + 0.5) * step;
            let at = [centre[0] + along(k % side), centre[1] + 1.5, centre[2] + along(k / side)];
            let rotation = [0.0, 0.0, 0.0, 1.0];
            PlacedLight {
                transform: RenderTransform { position: position(at), rotation },
                light: point([1.0, 0.9, 0.8], 2.0, 6.0),
            }
        })
        .collect()
}

// ---- The rig ----

/// Where a frame's camera is: a station's pose, or a test's.
#[derive(Clone, Copy)]
pub struct Pose {
    pub pivot: RenderPosition,
    pub yaw: f32,
    pub pitch: f32,
    pub boom: f32,
}

impl Pose {
    pub fn of(station: &Station) -> Self {
        let Station { pivot, yaw, pitch, boom, .. } = *station;
        Self { pivot: RenderPosition::from_sim(pivot), yaw, pitch, boom }
    }
}

/// A buffer of the frame the test reads back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Out {
    Counters,
    Entries,
    Arguments,
    Compacted,
    Meshes,
    Clusters,
    Indices,
    Places,
    Vertices,
    Materials,
    Turns,
}

pub const OUTS: [Out; 11] = [
    Out::Counters,
    Out::Entries,
    Out::Arguments,
    Out::Compacted,
    Out::Meshes,
    Out::Clusters,
    Out::Indices,
    Out::Places,
    Out::Vertices,
    Out::Materials,
    Out::Turns,
];

/// A renderer with a G-buffer and a scene on the test's device, and its graph.
pub struct Rig {
    pub renderer: Renderer,
    pub graph: RenderGraph,
    pub input: LatestSample,
    pub target: ImageHandle,
    pub extent: Extent,
    pub projection: Projection,
    pub range: f32,
    /// The fraction of the tick each frame is drawn at, one unless a test moves it.
    pub fraction: f32,
    /// Each [`Out`]'s bytes, in [`OUTS`]' order.
    pub sizes: [u64; 11],
    pub ranges: [PipelineRange; Pipeline::COUNT],
    pub entries: u32,
    /// The report `open` left, read after each open.
    pub reported: Option<CullReport>,
    /// The frames submitted with a cull.
    pub culled: u64,
    pub tick: u32,
    /// The pass the next frame writes: its rows, its removed keys, and whether it is full.
    pub next: Option<(Vec<InstanceRow>, Vec<StableKey>, bool)>,
    /// The lights each frame hands over, on a rig made with the lighting.
    pub lights: Option<Vec<PlacedLight>>,
}

/// A caller's commands at an end of a frame.
pub type Lend<'e> = &'e mut dyn FnMut(FrameEdge, &mut dyn Encoder) -> lactose_core::Result<()>;

/// What a caller puts at the two ends of a frame's submit ([`Rig::record_between`]).
#[derive(Default)]
pub struct Ends<'e> {
    /// The point the frame's submit waits for.
    pub ready: Option<TimelinePoint>,
    /// What is lent the frame's first encoder and its last ([`RenderGraph::record_lending`]).
    pub lend: Option<Lend<'e>>,
}

/// A frame recorded, the buffers it reads back into with their sizes, and what
/// [`Read::memory`] and [`Read::blocks`] say of its plan where it reads back.
pub struct Recorded {
    pub frame: RecordedFrame,
    pub backs: Vec<(BufferHandle, u64)>,
    pub memory: [Option<TransientMemory>; 6],
    pub blocks: Vec<u64>,
}

/// What a frame read back.
pub struct Read {
    pub view: ViewData,
    /// The fraction the frame was drawn at.
    pub fraction: f32,
    pub counts: CullCounts,
    /// Which of the renderer's frames with a cull it was.
    pub frame: u64,
    pub bytes: Vec<Vec<u8>>,
    /// The bin table's bytes, on a rig made with the lighting.
    pub bins: Option<Vec<u8>>,
    /// Where the frame's plan put the G-buffer's five targets, in `Target::G_BUFFER`'s order,
    /// and the depth.
    pub memory: [Option<TransientMemory>; 6],
    /// The bytes of each memory block of the plan's.
    pub blocks: Vec<u64>,
}

impl Read {
    pub fn of(&self, out: Out) -> &[u8] {
        &self.bytes[OUTS.iter().position(|&o| o == out).expect("an out")]
    }
}

impl Rig {
    /// A rig of `content`'s capacities for `statics` static and `dynamic` dynamic
    /// instances, with `entries` and `triangles`.
    pub fn new(
        device: &Arc<dyn Device>,
        content: &Content,
        statics: u32,
        dynamic: u32,
        needed: (u32, [u32; Pipeline::COUNT]),
    ) -> Self {
        Self::made(device, content, statics, dynamic, needed, None)
    }

    /// [`new`](Self::new), made with the lighting where `lights` is given, each frame lit
    /// by them.
    pub fn made(
        device: &Arc<dyn Device>,
        content: &Content,
        statics: u32,
        dynamic: u32,
        (entries, triangles): (u32, [u32; Pipeline::COUNT]),
        lights: Option<Vec<PlacedLight>>,
    ) -> Self {
        let [scatter, vertex, fragment, tag, vacate, reset, cull, finish, compact, gv, gf] = [
            "renderer/scatter.cs_main",
            "renderer/triangle.vs_main",
            "renderer/triangle.fs_main",
            "renderer/tag.cs_main",
            "renderer/vacate.cs_main",
            "renderer/reset.cs_main",
            "renderer/cull.cs_main",
            "renderer/finish.cs_main",
            "renderer/compact.cs_main",
            "renderer/gbuffer.vs_main",
            "renderer/gbuffer.fs_main",
        ]
        .map(cooked);
        let shaders =
            Shaders { scatter: &scatter, vertex: &vertex, fragment: &fragment, target: TARGET };
        // Room for one full pass of every dynamic row and its `begin`, `end` and removed key.
        let rows = dynamic + 16;
        let desc = RendererDesc { instances: dynamic, rows, regions: 2, shaders: Some(shaders) };
        let cull = CullShaders { reset: &reset, cull: &cull, finish: &finish, compact: &compact };
        let shaders = SceneShaders { tag: &tag, vacate: &vacate, skin: None, cull: Some(cull) };
        let scene = content.scene(shaders, statics, entries, triangles);
        let [dv, df, fv, ff, bin, lv, lf] = lighting_stages();
        let pair = |vertex, fragment| StagePair { vertex, fragment };
        let lighting = LightingShaders {
            depth_only: pair(&dv, &df),
            forward: pair(&fv, &ff),
            bin: &bin,
            lighting: pair(&lv, &lf),
        };
        let g_buffer = GBufferDesc {
            g_buffer: pair(&gv, &gf),
            lighting: lights.as_ref().map(|_| lighting),
            lights: lights.as_ref().map_or(0, |lights| lights.len().max(1) as u32),
        };
        let renderer = Renderer::with_g_buffer(Arc::clone(device), &desc, &scene, &g_buffer)
            .expect("a renderer");
        let graph = RenderGraph::new(Arc::clone(device), &GraphDesc { jobs: 2, plans: 4 })
            .expect("a graph");
        let field = &content.field;
        let target = device
            .create_image(&ImageDesc {
                label: "target",
                format: TARGET,
                extent: field.extent,
                mips: 1,
                layers: 1,
                usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
                memory: ImageMemory::Own,
                sharing: Sharing::Exclusive,
            })
            .expect("a target");
        let ranges = PipelineRange::table(&triangles).expect("a range table");
        let indices: u64 = triangles.iter().map(|&t| u64::from(t) * 3).sum();
        let lines = u64::from(desc.instances) + u64::from(scene.static_instances);
        let sizes = [
            u64::from(CullCounts::BYTES),
            u64::from(entries.max(1)) * u64::from(DrawEntry::BYTES),
            u64::from(CullCounts::ARGUMENT_BYTES),
            indices.max(1) * 4,
            u64::from(scene.mesh_records) * u64::from(MeshRecord::BYTES),
            u64::from(scene.clusters) * u64::from(ClusterRecord::BYTES),
            u64::from(scene.index_bytes),
            lines * u64::from(InstancePlace::BYTES),
            u64::from(scene.vertices) * u64::from(Vertex::BYTES),
            u64::from(scene.materials) * u64::from(MaterialRecord::BYTES),
            lines * u64::from(InstanceTurn::BYTES),
        ];
        Self {
            renderer,
            graph,
            input: LatestSample::new(),
            target,
            extent: field.extent,
            projection: field.projection,
            range: field.range,
            fraction: 1.0,
            sizes,
            ranges,
            entries,
            reported: None,
            culled: 0,
            tick: 0,
            next: None,
            lights,
        }
    }

    pub fn device(&self) -> &Arc<dyn Device> {
        self.renderer.device()
    }

    /// Opens a region, waiting for the point that frees one, and keeps the report it read.
    pub fn open(&mut self) {
        loop {
            match self.renderer.open().expect("a timeline value") {
                Opened::Ready => break,
                Opened::Wait(point) => {
                    assert!(self.device().wait_timeline(point, PATIENCE).expect("a wait"));
                }
                Opened::Unsubmitted => panic!("a torn frame is followed by `torn`"),
            }
        }
        self.reported = self.renderer.cull_report();
    }

    /// A frame prepared and then torn, as a frame whose submit failed is.
    pub fn torn(&mut self) {
        self.open();
        self.write();
        self.renderer.prepare().expect("the frame prepares");
        self.renderer.torn();
    }

    /// A server pass for the next frame, written once its region is open: `rows`
    /// written and `removed` removed, a full pass where nothing is removed.
    pub fn pass(&mut self, rows: &[InstanceRow], removed: &[StableKey]) {
        assert!(self.next.is_none(), "one pass a frame");
        self.next = Some((rows.to_vec(), removed.to_vec(), removed.is_empty()));
    }

    /// An incremental server pass for the next frame that writes `rows` and removes
    /// nothing: every row it does not write stays in the scene, where a full pass would
    /// free its slot.
    #[cfg(target_os = "macos")]
    pub fn part(&mut self, rows: &[InstanceRow]) {
        assert!(self.next.is_none(), "one pass a frame");
        self.next = Some((rows.to_vec(), Vec::new(), false));
    }

    /// Writes the pass [`pass`](Self::pass) or [`part`](Self::part) left, into the open
    /// region.
    pub fn write(&mut self) {
        let Some((rows, removed, full)) = self.next.take() else { return };
        self.tick += 1;
        let tick = Tick(self.tick);
        if full {
            world_pass(&self.renderer, WorldKind::Server, tick, true, &rows);
            return;
        }
        let mut sink = self.renderer.sink();
        sink.begin(ExtractPass { kind: WorldKind::Server, tick, full: false });
        sink.write(&rows);
        if !removed.is_empty() {
            sink.removed(&removed);
        }
        sink.end();
    }

    /// Admits `assets` as the test's region, then carries frames from `pose` until nothing
    /// is pending.
    pub fn arrive(&mut self, ctx: &mut JobContext<'_>, assets: &[UntypedHandle], pose: Pose) {
        self.renderer
            .admit(&RegionArrival { region: REGION, assets })
            .expect("the region is admitted");
        self.settle(ctx, pose);
    }

    /// Carries frames from `pose` until nothing admitted is pending, and returns how many.
    pub fn settle(&mut self, ctx: &mut JobContext<'_>, pose: Pose) -> u32 {
        for frame in 1..=65 {
            self.frame(ctx, pose, false);
            if self.renderer.scene_stats().pending == 0 {
                return frame;
            }
        }
        panic!("what is admitted arrives within 65 frames");
    }

    /// Fills the compacted buffer and the arguments with [`CANARY`], in a frame of its own.
    pub fn canary(&mut self, ctx: &mut JobContext<'_>) {
        let buffers = self.renderer.cull_buffers().expect("a renderer with a cull");
        let sizes = [self.sizes[3], self.sizes[2]];
        let size = sizes[0].max(sizes[1]);
        let device = Arc::clone(self.device());
        let upload = device
            .create_buffer(&BufferDesc {
                label: "canary",
                size,
                usage: BufferUsage::COPY_SOURCE,
                memory: MemoryClass::Upload,
                sharing: Sharing::Exclusive,
            })
            .expect("the canary's buffer");
        device.write_buffer(upload, 0, size, &mut |bytes| bytes.fill(0xff)).expect("a write");
        device.flush_buffer(upload, 0, size).expect("the flush");
        let mut decl = FrameDecl::new(1);
        let mut import = |label, buffer, last| {
            decl.import_buffer(&BufferImport {
                label,
                buffer,
                sharing: Sharing::Exclusive,
                initial: on(lactose_rhi_api::BufferState::Undefined),
                last: on(last),
                ready: None,
            })
        };
        use lactose_rhi_api::BufferState::{CopyDestination, CopySource};
        let source = import("canary", upload, CopySource);
        let compacted = import("compacted", buffers.compacted, CopyDestination);
        let arguments = import("arguments", buffers.arguments, CopyDestination);
        decl.copy_pass(
            &CopyPassDecl {
                label: "canary",
                image_sources: &[],
                image_destinations: &[],
                buffer_sources: &[source],
                buffer_destinations: &[compacted, arguments],
            },
            move |pass| {
                for (destination, size) in [(compacted, sizes[0]), (arguments, sizes[1])] {
                    let all = BufferCopy { source_offset: 0, destination_offset: 0, size };
                    pass.copy_buffer(source, destination, &[all]);
                }
            },
        );
        let compiled = self.graph.compile(decl).expect("the canary compiles");
        let recorded = self.graph.record(compiled, ctx).expect("the canary records");
        let point = self.graph.submit(recorded).expect("the canary submits");
        assert!(device.wait_timeline(point, PATIENCE).expect("a wait"), "the canary");
        device.destroy_buffer(upload).expect("a destroy");
    }

    /// A frame from `pose` at the rig's fraction, its cull's outputs and inputs read back
    /// where `read` is set.
    pub fn frame(&mut self, ctx: &mut JobContext<'_>, pose: Pose, read: bool) -> Option<Read> {
        let Recorded { frame: recorded, backs, memory, blocks } =
            self.record_between(ctx, read, Ends::default());
        let (point, camera) = self.send(recorded, pose);
        let device = Arc::clone(self.device());
        assert!(device.wait_timeline(point, PATIENCE).expect("a wait"), "the frame");
        if !read {
            return None;
        }
        let mut bytes: Vec<Vec<u8>> = backs
            .into_iter()
            .map(|(buffer, size)| {
                let mut out = Vec::new();
                device.invalidate_buffer(buffer, 0, size).expect("the invalidate");
                device
                    .read_buffer(buffer, 0, size, &mut |b| out.extend_from_slice(b))
                    .expect("the read");
                device.destroy_buffer(buffer).expect("a destroy");
                out
            })
            .collect();
        let bins = (bytes.len() > OUTS.len()).then(|| bytes.pop().expect("the bin table"));
        let (yaw, pitch) = (camera.yaw, camera.pitch);
        let view = ViewData::orbit(
            pose.pivot,
            yaw,
            pitch,
            pose.boom,
            self.projection,
            self.extent,
            self.range,
        );
        assert_eq!(view.camera, camera.data, "the view is the latched camera's");
        let counts = CullCounts::from_bytes(bytes[0].as_slice().try_into().expect("144 bytes"));
        let (fraction, frame) = (self.fraction, self.culled);
        Some(Read { view, fraction, counts, frame, bytes, bins, memory, blocks })
    }

    /// The next frame opened, written, declared and recorded, with a copy of each of its
    /// cull's outputs and inputs into a readback buffer where `read` is set.
    pub fn record(
        &mut self,
        ctx: &mut JobContext<'_>,
        read: bool,
    ) -> (RecordedFrame, Vec<(BufferHandle, u64)>) {
        let Recorded { frame, backs, .. } = self.record_between(ctx, read, Ends::default());
        (frame, backs)
    }

    /// [`record`](Self::record) with a caller's `ends`.
    pub fn record_between(
        &mut self,
        ctx: &mut JobContext<'_>,
        read: bool,
        ends: Ends<'_>,
    ) -> Recorded {
        self.open();
        self.write();
        if let Some(lights) = &self.lights {
            let set = LightSet { lights, ambient: [0.02; 3], exposure: 1.0 };
            self.renderer.lights(&set).expect("the lights are handed over");
        }
        self.renderer.prepare().expect("the frame prepares");
        self.renderer.set_range(self.range).expect("the range");
        let mut decl = FrameDecl::new(1);
        let target = decl.import_image(&ImageImport {
            label: "target",
            image: self.target,
            mips: 1,
            layers: 1,
            sharing: Sharing::Exclusive,
            initial: on(ImageState::Undefined),
            last: on(ImageState::ColourAttachment),
            handoff: None,
            ready: ends.ready,
        });
        let view = FrameView { target, extent: self.extent, fraction: self.fraction };
        let declared = self.renderer.declare(&mut decl, &view).expect("the frame declares");
        let scene = declared.scene.expect("a frame with a scene");
        let cull = scene.cull.expect("a frame with a cull");
        let device = Arc::clone(self.device());
        let mut backs = Vec::new();
        if read {
            let mut sources: Vec<BufferId> = vec![
                cull.counters,
                cull.entries,
                cull.arguments,
                cull.compacted,
                scene.meshes,
                scene.clusters,
                scene.indices,
                declared.places,
                scene.vertices,
                scene.materials,
                declared.turns,
            ];
            let mut sizes = self.sizes.to_vec();
            if let Some(lighting) = scene.g_buffer.and_then(|g_buffer| g_buffer.lighting) {
                sources.push(lighting.bins);
                sizes.push(LightBin::TABLE_BYTES);
            }
            let mut copies = Vec::new();
            for (&source, size) in sources.iter().zip(sizes) {
                let buffer = device
                    .create_buffer(&BufferDesc {
                        label: "read back",
                        size,
                        usage: BufferUsage::COPY_DESTINATION,
                        memory: MemoryClass::Readback,
                        sharing: Sharing::Exclusive,
                    })
                    .expect("a readback");
                let id = decl.import_buffer(&BufferImport {
                    label: "read back",
                    buffer,
                    sharing: Sharing::Exclusive,
                    initial: on(lactose_rhi_api::BufferState::Undefined),
                    last: on(lactose_rhi_api::BufferState::HostRead),
                    ready: None,
                });
                backs.push((buffer, size));
                copies.push((source, id, size));
            }
            let destinations: Vec<BufferId> = copies.iter().map(|copy| copy.1).collect();
            decl.copy_pass(
                &CopyPassDecl {
                    label: "read back",
                    image_sources: &[],
                    image_destinations: &[],
                    buffer_sources: &sources,
                    buffer_destinations: &destinations,
                },
                move |pass| {
                    for &(source, destination, size) in &copies {
                        let all = BufferCopy { source_offset: 0, destination_offset: 0, size };
                        pass.copy_buffer(source, destination, &[all]);
                    }
                },
            );
        }
        let compiled = self.graph.compile(decl).expect("the frame compiles");
        let (mut memory, mut blocks) = ([None; 6], Vec::new());
        if read && let Some(g_buffer) = scene.g_buffer {
            let plan = compiled.plan();
            for (at, image) in g_buffer.targets.into_iter().chain([declared.depth]).enumerate() {
                memory[at] = plan.transient(image);
            }
            blocks = plan.block_bytes().to_vec();
        }
        let frame = match ends.lend {
            Some(lend) => self.graph.record_lending(compiled, ctx, lend),
            None => self.graph.record(compiled, ctx),
        };
        Recorded { frame: frame.expect("the frame records"), backs, memory, blocks }
    }

    /// The recorded frame latched from `pose` and submitted: its point and its camera.
    pub fn send(&mut self, recorded: RecordedFrame, pose: Pose) -> (TimelinePoint, LatchedCamera) {
        self.input.publish(RawSample { yaw: pose.yaw, pitch: pose.pitch, ..RawSample::IDLE });
        let latch = CameraLatch {
            pivot: pose.pivot,
            input: &self.input,
            boom: pose.boom,
            projection: self.projection,
        };
        let camera = self.renderer.latch(&latch).expect("the latch");
        let point = self.graph.submit(recorded).expect("the frame submits");
        self.renderer.submitted(point);
        self.culled += 1;
        (point, camera)
    }

    pub fn finish(self) {
        let device = Arc::clone(self.device());
        let Self { renderer, graph, target, .. } = self;
        drop(graph);
        drop(renderer);
        device.destroy_image(target).expect("a destroy");
    }
}

pub fn on<S>(state: S) -> StateOn<S> {
    StateOn { state, queue: QueueRole::Graphics }
}

/// What [`filled`] submits a frame of the cull's rig by: latched from `pose`.
pub fn sent(pose: Pose) -> impl Fn(&mut Rig, RecordedFrame) -> Submitted {
    move |rig, recorded| {
        let (point, _) = rig.send(recorded, pose);
        (point, rig.graph.last_frame_points().to_vec())
    }
}

pub fn words(bytes: &[u8]) -> Vec<u32> {
    bytes.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect()
}

// ---- The tables, as the frame read them ----

/// A mesh as the cull reads it from the mesh table: its radius, whether it is skinned,
/// and its levels' switches and clusters.
pub struct TableMesh {
    pub radius: f32,
    pub skinned: bool,
    pub switches: Vec<f32>,
    /// Each level's clusters, by their index in the cluster table.
    pub levels: Vec<Vec<u32>>,
}

/// The mesh at record `at` of the mesh table's words.
pub fn table_mesh(table: &[u32], at: u32) -> TableMesh {
    let record = |i: u32| &table[i as usize * 4..i as usize * 4 + 4];
    let mesh = record(at);
    let mut switches = Vec::new();
    let mut levels = Vec::new();
    for level in 0..mesh[1] {
        let l = record(at + 1 + level);
        switches.push(f32::from_bits(l[0]));
        let mut clusters = Vec::new();
        for part in l[1]..l[1] + l[2] {
            let p = record(part);
            clusters.extend(p[1]..p[1] + p[2]);
        }
        assert_eq!(clusters.len() as u32, l[3], "a level's clusters are its parts'");
        levels.push(clusters);
    }
    TableMesh {
        radius: f32::from_bits(mesh[0]),
        skinned: mesh[2] & MeshRecord::SKINNED != 0,
        switches,
        levels,
    }
}

/// The cluster record `at` of the cluster table's words.
pub fn cluster(table: &[u32], at: u32) -> ClusterRecord {
    let w = &table[at as usize * 6..at as usize * 6 + 6];
    ClusterRecord {
        vertex_first: w[0],
        index_first: w[1],
        first_triangle: w[2],
        triangles: w[3],
        material: w[4],
        pipeline: w[5],
    }
}

/// A triangle drawn: its slot, its cluster, and its three local indices.
pub type Triangle = (u32, u32, [u8; 3]);

// ---- The reference ----

/// What the reference gives an instance: the rule's outcome exactly, and every outcome the
/// device may have, the level drawn or `None`.
#[derive(Clone, Debug)]
pub struct Judged {
    pub exact: Option<u32>,
    pub allowed: Vec<Option<u32>>,
}

/// The rule of "The cull" in 64-bit floats from the stored values: `exact` with no margin,
/// and `allowed` with either side of each boundary the instance is within
/// `ViewData::margin` of.
pub fn judge(view: &ViewData, place: &InstancePlace, fraction: f32, mesh: &TableMesh) -> Judged {
    let cell = view.camera.cell;
    let relative = |p: &RenderPosition| -> [f64; 3] {
        core::array::from_fn(|a| {
            f64::from(p.cell[a].wrapping_sub(cell[a])) * f64::from(RenderPosition::CELL_SIZE)
                + f64::from(p.offset[a])
        })
    };
    let (p, q) = (relative(&place.previous), relative(&place.current));
    let c: [f64; 3] = core::array::from_fn(|a| p[a] + (q[a] - p[a]) * f64::from(fraction));
    let r = f64::from(mesh.radius) * f64::from(place.scale);
    let margin = view.margin(place, mesh.radius);
    let d = (0..3).map(|a| (c[a] - f64::from(view.eye[a])).powi(2)).sum::<f64>().sqrt();
    let range = f64::from(view.range);
    let m = f64::from(margin.distance);
    let (mut out, mut sure_out, mut maybe_out) = (d > range, d > range + m, d >= range - m);
    for (plane, m) in view.planes.iter().zip(margin.planes) {
        let s = (0..3).map(|a| f64::from(plane[a]) * c[a]).sum::<f64>() + f64::from(plane[3]);
        let m = f64::from(m);
        out |= s < -r;
        sure_out |= s < -r - m;
        maybe_out |= s <= -r + m;
    }
    let size = r * f64::from(view.lod_scale);
    // Each level's switch distance: the level is drawn at and inside it.
    let reach: Vec<f64> = mesh
        .switches
        .iter()
        .map(|&switch| if switch > 0.0 { size / f64::from(switch) } else { f64::INFINITY })
        .collect();
    let exact = if out { None } else { reach.iter().position(|&at| d <= at).map(|k| k as u32) };
    if sure_out {
        return Judged { exact, allowed: vec![None] };
    }
    let mut allowed: Vec<Option<u32>> = (0..reach.len())
        .filter(|&k| d <= reach[k] + m && reach[..k].iter().all(|&before| d >= before - m))
        .map(|k| Some(k as u32))
        .collect();
    if maybe_out || reach.iter().all(|&at| d >= at - m) {
        allowed.push(None);
    }
    assert!(allowed.contains(&exact), "the reference's own outcome is allowed");
    Judged { exact, allowed }
}

/// What a frame's comparison found.
#[derive(Debug, Default)]
pub struct Compared {
    /// The slots the device drew, and the triangles of every pipeline it drew.
    pub slots: u32,
    pub triangles: u64,
    /// The slots the reference allows more than one outcome, and the slots the device drew
    /// otherwise than the reference's exact outcome.
    pub either: u32,
    pub differ: u32,
    /// The reference's exact triangles for each pipeline, and its surviving clusters.
    pub reference: [u64; Pipeline::COUNT],
    pub clusters: u64,
    /// For each pipeline, the fewest and the most triangles the allowed outcomes draw.
    pub least: [u64; Pipeline::COUNT],
    pub most: [u64; Pipeline::COUNT],
    /// Each slot's outcome on the device, where the frame was within its capacities, and
    /// the reference's judgement.
    pub outcomes: Vec<(Option<u32>, Judged)>,
}

/// The comparison of one frame against the reference: each slot's outcome, the arguments,
/// the canary past each range's drawn indices, and the triangles drawn as a multiset.
/// Where the frame `overflowed` its capacities, which clusters it dropped is not determined
/// (decision 5.6): each triangle drawn is then one of an allowed level of its slot's,
/// written once, and the caller holds the counts to `least` and `most`.
pub fn compare(rig: &Rig, read: &Read, overflowed: bool) -> Compared {
    let counts = read.counts;
    let meshes = words(read.of(Out::Meshes));
    let clusters = words(read.of(Out::Clusters));
    let indices = read.of(Out::Indices);
    let places: Vec<InstancePlace> =
        read.of(Out::Places).as_chunks::<64>().0.iter().map(InstancePlace::from_bytes).collect();
    let entries: Vec<DrawEntry> =
        read.of(Out::Entries).as_chunks::<16>().0.iter().map(DrawEntry::from_bytes).collect();
    let placed = counts.placed(rig.entries) as usize;
    let mut table: BTreeMap<u32, TableMesh> = BTreeMap::new();
    let mut named: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for entry in &entries[..placed] {
        named.entry(entry.instance).or_default().push(entry.cluster);
    }
    let triangles_of = |slot: u32, level: &[u32], into: &mut [Vec<Triangle>]| {
        for &c in level {
            let record = cluster(&clusters, c);
            for t in 0..record.triangles {
                let at = (record.index_first + 3 * t) as usize;
                let local = [indices[at], indices[at + 1], indices[at + 2]];
                into[record.pipeline as usize].push((slot, c, local));
            }
        }
    };
    let level_triangles = |level: &[u32]| {
        let mut each = [0u64; Pipeline::COUNT];
        for &c in level {
            let record = cluster(&clusters, c);
            each[record.pipeline as usize] += u64::from(record.triangles);
        }
        each
    };
    let mut compared = Compared::default();
    // The triangles of the device's outcomes, or under overflow of every allowed level.
    let mut expected: Vec<Vec<Triangle>> = vec![Vec::new(); Pipeline::COUNT];
    for (slot, place) in places.iter().enumerate() {
        let slot = slot as u32;
        let live = place.flags & InstancePlace::LIVE != 0 && place.mesh != InstancePlace::NO_MESH;
        if live && !table.contains_key(&place.mesh) {
            table.insert(place.mesh, table_mesh(&meshes, place.mesh));
        }
        let mesh = live.then(|| &table[&place.mesh]);
        let judged = match mesh {
            Some(mesh) if !(mesh.skinned && place.skin == InstancePlace::NO_SKIN) => {
                judge(&read.view, place, read.fraction, mesh)
            }
            _ => Judged { exact: None, allowed: vec![None] },
        };
        let drew = named.get_mut(&slot);
        let Some(mesh) = mesh else {
            assert!(drew.is_none(), "slot {slot} drew with no mesh or no LIVE");
            compared.outcomes.push((None, judged));
            continue;
        };
        let each: Vec<[u64; Pipeline::COUNT]> = judged
            .allowed
            .iter()
            .map(|level| {
                level.map_or([0; Pipeline::COUNT], |l| level_triangles(&mesh.levels[l as usize]))
            })
            .collect();
        for p in 0..Pipeline::COUNT {
            compared.least[p] += each.iter().map(|t| t[p]).min().unwrap_or(0);
            compared.most[p] += each.iter().map(|t| t[p]).max().unwrap_or(0);
        }
        if let Some(level) = judged.exact {
            let exact = level_triangles(&mesh.levels[level as usize]);
            for (sum, add) in compared.reference.iter_mut().zip(exact) {
                *sum += add;
            }
            compared.clusters += mesh.levels[level as usize].len() as u64;
        }
        compared.either += u32::from(judged.allowed.len() > 1);
        if overflowed {
            for &level in judged.allowed.iter().flatten() {
                triangles_of(slot, &mesh.levels[level as usize], &mut expected);
            }
            compared.outcomes.push((None, judged));
            continue;
        }
        let device = drew.map(|clusters| {
            clusters.sort_unstable();
            let level = mesh.levels.iter().position(|level| {
                let mut level = level.clone();
                level.sort_unstable();
                level == *clusters
            });
            level.unwrap_or_else(|| panic!("slot {slot} drew part of a level")) as u32
        });
        assert!(
            judged.allowed.contains(&device),
            "slot {slot}: the device drew {device:?}, the reference allows {:?}",
            judged.allowed
        );
        compared.differ += u32::from(device != judged.exact);
        if let Some(level) = device {
            compared.slots += 1;
            triangles_of(slot, &mesh.levels[level as usize], &mut expected);
        }
        compared.outcomes.push((device, judged));
    }
    let arguments = read.of(Out::Arguments);
    let compacted = words(read.of(Out::Compacted));
    for (p, (range, want)) in rig.ranges.iter().zip(&mut expected).enumerate() {
        let pipeline = Pipeline::new(p as u32).expect("an index below COUNT");
        let at = CullCounts::draw_offset(pipeline) as usize;
        let args = &arguments[at..at + IndexedIndirectArgs::BYTES as usize];
        let drawn = counts.drawn(pipeline, *range);
        let want_args = counts.arguments(pipeline, *range);
        assert_eq!(args, want_args.to_bytes(), "pipeline {p}'s arguments");
        assert_eq!(words(&args[..12]), [3 * drawn, 1, range.first_index], "pipeline {p}");
        let words = &compacted[range.first_index as usize..][..3 * range.capacity as usize];
        let (written, rest) = words.split_at(3 * drawn as usize);
        assert!(written.iter().all(|&w| w != CANARY), "pipeline {p}: a canary below 3 * drawn");
        assert!(rest.iter().all(|&w| w == CANARY), "pipeline {p}: an index at 3 * drawn or past");
        let mut got: Vec<Triangle> = written
            .as_chunks::<3>()
            .0
            .iter()
            .zip(0..)
            .map(|(triangle, at)| {
                let entry = DrawEntry::index_entry(triangle[0]);
                assert!(
                    triangle.iter().all(|&i| DrawEntry::index_entry(i) == entry),
                    "pipeline {p}: a triangle of two entries"
                );
                assert!((entry as usize) < placed, "pipeline {p}: an entry not placed");
                let e = entries[entry as usize];
                let record = cluster(&clusters, e.cluster);
                assert_eq!(e.vertex_first, record.vertex_first, "an unskinned entry's vertices");
                // Where the entry's place in the range holds its cluster's triangles.
                let reserved = e.first_triangle..e.first_triangle + record.triangles;
                assert!(reserved.contains(&at), "pipeline {p}: a triangle outside its entry's");
                // A local index is below `CLUSTER_VERTICES`, 128: a byte.
                let local = triangle.map(|i| DrawEntry::index_vertex(i) as u8);
                (e.instance, e.cluster, local)
            })
            .collect();
        compared.triangles += got.len() as u64;
        got.sort_unstable();
        want.sort_unstable();
        if overflowed {
            // Written once each, and each a triangle of an allowed level of its slot.
            assert!(got.windows(2).all(|two| two[0] != two[1]), "pipeline {p}: a triangle twice");
            want.dedup();
            assert!(
                got.iter().all(|triangle| want.binary_search(triangle).is_ok()),
                "pipeline {p}: a triangle no allowed level has"
            );
            continue;
        }
        assert_eq!(got.len(), want.len(), "pipeline {p}: the triangles drawn");
        assert!(got == *want, "pipeline {p}: the triangles drawn are not the reference's");
        assert_eq!(counts.dropped(pipeline, *range), 0, "pipeline {p}: nothing overflowed");
    }
    if !overflowed {
        assert_eq!(counts.instances, compared.slots, "the instances drawn");
        assert_eq!(counts.entries as usize, placed, "the entries asked for");
        assert_eq!(counts.clusters_dropped(rig.entries), 0);
    }
    compared
}

/// `compare`'s numbers, for the run's log.
pub fn print(what: &str, read: &Read, compared: &Compared) {
    let reference: u64 = compared.reference.iter().sum();
    eprintln!(
        "{what}: frame {}, slots drawn {}, triangles drawn {}, reference triangles {reference} \
         of {} clusters, slots within a margin {}, drawn otherwise than the exact rule {}",
        read.frame,
        compared.slots,
        compared.triangles,
        compared.clusters,
        compared.either,
        compared.differ
    );
}
