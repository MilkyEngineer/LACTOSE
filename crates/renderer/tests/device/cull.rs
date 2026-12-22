//! The cull on a device (`README.md`, "The scene's proof"): criterion 1(b) at each station of
//! the field against the reference of decision 5.5, the margin, what the cull passes over,
//! the overflow rule by its canary (decision 5.6) and the report. Each runs a renderer made
//! with a G-buffer and without the lighting, whose geometry pass draws what the cull
//! compacted.
//!
//! The field is `field-500k`, placed by `lactose-scene-gen`'s builder, and `field-5k` on
//! lavapipe, the CI runner's driver, which runs it on every pull request (the milestone 3
//! plan, criterion 1(b)). Its static placements arrive as one region's block; its moving
//! ones are dynamic rows, written once and left where they are.
//!
//! **The reference** is the rule of "The cull" evaluated in 64-bit floats from the stored
//! 32-bit values the frame read back: the place stream, the mesh table and the view the latch
//! wrote. For each instance it gives the rule's exact outcome and every outcome the device
//! may have: either side of each boundary the instance is within `ViewData::margin` of, and
//! the exact one elsewhere. An instance is drawn whole or not at all, at one level.
//!
//! **What is compared** in a frame within its capacities: each slot's outcome, read from the
//! entry table, is one the reference allows; each pipeline's arguments draw three times its
//! drawn triangles from its range's first index, once; its range below `3 * drawn` holds
//! exactly the triangles of the slots' outcomes as a multiset, each named by its slot, its
//! cluster and its three local indices as the index pool holds them, so a triangle written
//! twice fails and so does one not written; and the rest of the range is the canary the test
//! wrote before the frame.

use std::collections::BTreeMap;
use std::sync::Arc;

use lactose_asset_api::{AssetId, AssetRef, AssetVersion, UntypedHandle};
use lactose_core::{StableKey, Tick};
use lactose_ecs::WorldKind;
use lactose_input_host::{LatestSample, RawSample};
use lactose_math::render::RenderPosition;
use lactose_present_api::{ExtractPass, InstanceRow, InstanceSink, RenderTransform};
use lactose_render_graph::{
    BufferId, BufferImport, CopyPassDecl, FrameDecl, GraphDesc, ImageImport, RecordedFrame,
    RenderGraph,
};
use lactose_renderer::{
    CameraLatch, ClusterRecord, CullCounts, CullReport, CullShaders, DrawEntry, FrameView,
    GBufferDesc, HeapLayout, InstancePlace, InstanceTurn, LatchedCamera, LightSet, LightingShaders,
    Material, MaterialRecord, Mesh, MeshCluster, MeshLevel, MeshPart, MeshRecord, Opened, Pipeline,
    PipelineRange, PlacedLight, Pool, Projection, RegionArrival, Renderer, RendererDesc, SceneDesc,
    SceneShaders, Shaders, SkinVertex, StagePair, Vertex, ViewData,
};
use lactose_rhi_api::{
    BufferCopy, BufferDesc, BufferHandle, BufferUsage, Device, Extent, ImageDesc, ImageHandle,
    ImageMemory, ImageState, ImageUsage, IndexedIndirectArgs, MemoryClass, QueueRole, Sharing,
    StateOn, TimelinePoint,
};
use lactose_scene_gen::{CookedField, Field, Placement, Station};
use lactose_task::JobContext;

use super::{Kept, cooked, make_device};
use crate::common::{PATIENCE, REGION, TARGET, executor, in_job, key, world_pass};

/// What the test writes over the compacted buffer and the arguments before a compared
/// frame: no index the compaction writes, which is below `2^32 - 1` (`DrawEntry::index`).
const CANARY: u32 = u32::MAX;

/// The field's materials sample no texture.
const HEAP: HeapLayout = HeapLayout { caller: 0, transients: 0 };

/// The first key of the rows a test writes beside the field's moving placements.
const SPARE: u64 = 1 << 40;

// ---- The content ----

/// The field a device's run places: `field-500k`, and `field-5k` under lavapipe.
fn the_field(device: &dyn Device) -> Field {
    if device.info().adapter.to_lowercase().contains("llvmpipe") {
        Field::field_5k()
    } else {
        Field::field_500k()
    }
}

/// The field, cooked, and the assets a test adds to its region: a mesh with bones and its
/// material, which a renderer with no pre-pass never skins.
struct Content {
    field: Field,
    placements: Vec<Placement>,
    cooked: CookedField,
    /// The field's meshes by their index among its 64, and their IDs.
    meshes: Vec<(AssetId, Mesh)>,
    skinned: Mesh,
    /// The scene's `arrival_bytes`.
    arrival_bytes: u32,
}

impl Content {
    fn new(field: Field) -> Self {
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
    fn assets(&self, block: bool) -> Vec<UntypedHandle> {
        let mut assets = self.cooked.handles().to_vec();
        if block {
            let block = self.cooked.block(&self.placements).expect("the field's block");
            assets.push(handle("field/block", block));
        }
        assets.push(handle("spare/skinned.material", plain()));
        assets.push(handle("spare/skinned.mesh", self.skinned.clone()));
        assets
    }

    fn all_meshes(&self) -> impl Iterator<Item = &Mesh> + Clone {
        self.meshes.iter().map(|(_, mesh)| mesh).chain([&self.skinned])
    }

    /// The scene's capacities with `entries` and `triangles`, for `statics` static
    /// instances.
    fn scene<'a>(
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
    fn needed(&self, views: &[ViewData]) -> (u32, [u32; Pipeline::COUNT]) {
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
fn mesh_index(name: &str) -> Option<usize> {
    name.strip_prefix("field/mesh-")?.strip_suffix(".mesh")?.parse().ok()
}

pub(super) fn handle<T: lactose_asset_api::Asset>(name: &str, asset: T) -> UntypedHandle {
    let version = AssetVersion::from_bits(1).expect("non-zero");
    UntypedHandle::new(AssetId::from_name(name), version, asset)
}

/// A material of factors alone.
pub(super) fn plain() -> Material {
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
pub(super) fn skinned() -> Mesh {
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
struct Load {
    clusters: u32,
    triangles: [u32; Pipeline::COUNT],
}

fn loads(mesh: &Mesh) -> Vec<Load> {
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

// ---- The rig ----

/// Where a frame's camera is: a station's pose, or a test's.
#[derive(Clone, Copy)]
struct Pose {
    pivot: RenderPosition,
    yaw: f32,
    pitch: f32,
    boom: f32,
}

impl Pose {
    fn of(station: &Station) -> Self {
        let Station { pivot, yaw, pitch, boom, .. } = *station;
        Self { pivot: RenderPosition::from_sim(pivot), yaw, pitch, boom }
    }
}

/// A buffer of the frame the test reads back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Out {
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

const OUTS: [Out; 11] = [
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
struct Rig {
    renderer: Renderer,
    graph: RenderGraph,
    input: LatestSample,
    target: ImageHandle,
    extent: Extent,
    projection: Projection,
    range: f32,
    /// The fraction of the tick each frame is drawn at, one unless a test moves it.
    fraction: f32,
    /// Each [`Out`]'s bytes, in [`OUTS`]' order.
    sizes: [u64; 11],
    ranges: [PipelineRange; Pipeline::COUNT],
    entries: u32,
    /// The report `open` left, read after each open.
    reported: Option<CullReport>,
    /// The frames submitted with a cull.
    culled: u64,
    tick: u32,
    /// The pass the next frame writes: its rows, its removed keys, and whether it is full.
    next: Option<(Vec<InstanceRow>, Vec<StableKey>, bool)>,
    /// The lights each frame hands over, on a rig made with the lighting.
    lights: Option<Vec<PlacedLight>>,
}

/// What a frame read back.
struct Read {
    view: ViewData,
    /// The fraction the frame was drawn at.
    fraction: f32,
    counts: CullCounts,
    /// Which of the renderer's frames with a cull it was.
    frame: u64,
    bytes: Vec<Vec<u8>>,
}

impl Read {
    fn of(&self, out: Out) -> &[u8] {
        &self.bytes[OUTS.iter().position(|&o| o == out).expect("an out")]
    }
}

impl Rig {
    /// A rig of `content`'s capacities for `statics` static and `dynamic` dynamic
    /// instances, with `entries` and `triangles`.
    fn new(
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
    fn made(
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
        let [dv, df, fv, ff, bin, lv, lf] = super::lighting::lighting_stages();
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

    fn device(&self) -> &Arc<dyn Device> {
        self.renderer.device()
    }

    /// Opens a region, waiting for the point that frees one, and keeps the report it read.
    fn open(&mut self) {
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
    fn torn(&mut self) {
        self.open();
        self.write();
        self.renderer.prepare().expect("the frame prepares");
        self.renderer.torn();
    }

    /// A server pass for the next frame, written once its region is open: `rows`
    /// written and `removed` removed, a full pass where nothing is removed.
    fn pass(&mut self, rows: &[InstanceRow], removed: &[StableKey]) {
        assert!(self.next.is_none(), "one pass a frame");
        self.next = Some((rows.to_vec(), removed.to_vec(), removed.is_empty()));
    }

    /// An incremental server pass for the next frame that writes `rows` and removes
    /// nothing: every row it does not write stays in the scene, where a full pass would
    /// free its slot.
    #[cfg(target_os = "macos")]
    fn part(&mut self, rows: &[InstanceRow]) {
        assert!(self.next.is_none(), "one pass a frame");
        self.next = Some((rows.to_vec(), Vec::new(), false));
    }

    /// Writes the pass [`pass`](Self::pass) or [`part`](Self::part) left, into the open
    /// region.
    fn write(&mut self) {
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
    fn arrive(&mut self, ctx: &mut JobContext<'_>, assets: &[UntypedHandle], pose: Pose) {
        self.renderer
            .admit(&RegionArrival { region: REGION, assets })
            .expect("the region is admitted");
        for frame in 0.. {
            self.frame(ctx, pose, false);
            if self.renderer.scene_stats().pending == 0 {
                return;
            }
            assert!(frame < 64, "the region arrives within 64 frames");
        }
    }

    /// Fills the compacted buffer and the arguments with [`CANARY`], in a frame of its own.
    fn canary(&mut self, ctx: &mut JobContext<'_>) {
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
    fn frame(&mut self, ctx: &mut JobContext<'_>, pose: Pose, read: bool) -> Option<Read> {
        let (recorded, backs) = self.record(ctx, read);
        let (point, camera) = self.send(recorded, pose);
        let device = Arc::clone(self.device());
        assert!(device.wait_timeline(point, PATIENCE).expect("a wait"), "the frame");
        if !read {
            return None;
        }
        let bytes: Vec<Vec<u8>> = backs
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
        Some(Read { view, fraction: self.fraction, counts, frame: self.culled, bytes })
    }

    /// The next frame opened, written, declared and recorded, with a copy of each of its
    /// cull's outputs and inputs into a readback buffer where `read` is set.
    fn record(
        &mut self,
        ctx: &mut JobContext<'_>,
        read: bool,
    ) -> (RecordedFrame, Vec<(BufferHandle, u64)>) {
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
            ready: None,
        });
        let view = FrameView { target, extent: self.extent, fraction: self.fraction };
        let declared = self.renderer.declare(&mut decl, &view).expect("the frame declares");
        let scene = declared.scene.expect("a frame with a scene");
        let cull = scene.cull.expect("a frame with a cull");
        let device = Arc::clone(self.device());
        let mut backs = Vec::new();
        if read {
            let sources: [BufferId; 11] = [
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
            let mut copies = Vec::new();
            for (source, size) in sources.into_iter().zip(self.sizes) {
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
        (self.graph.record(compiled, ctx).expect("the frame records"), backs)
    }

    /// The recorded frame latched from `pose` and submitted: its point and its camera.
    fn send(&mut self, recorded: RecordedFrame, pose: Pose) -> (TimelinePoint, LatchedCamera) {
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

    fn finish(self) {
        let device = Arc::clone(self.device());
        let Self { renderer, graph, target, .. } = self;
        drop(graph);
        drop(renderer);
        device.destroy_image(target).expect("a destroy");
    }
}

pub(super) fn on<S>(state: S) -> StateOn<S> {
    StateOn { state, queue: QueueRole::Graphics }
}

/// The field's moving placements as dynamic rows at their transforms, not interpolated.
fn moving_rows(content: &Content) -> Vec<InstanceRow> {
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

/// A row at `position`, unturned.
fn spare(n: u64, mesh: AssetId, position: RenderPosition) -> InstanceRow {
    InstanceRow {
        key: key(SPARE + n),
        mesh: AssetRef::new(mesh),
        transform: RenderTransform { position, rotation: [0.0, 0.0, 0.0, 1.0] },
        no_interpolate: true,
    }
}

/// The point `metres` from the origin's centre as a cell and an offset within it, each
/// offset rounded once.
pub(super) fn position(metres: [f64; 3]) -> RenderPosition {
    let size = f64::from(RenderPosition::CELL_SIZE);
    let cell = metres.map(|x| (x / size).round());
    RenderPosition {
        cell: cell.map(|c| c as i32),
        offset: core::array::from_fn(|a| (metres[a] - cell[a] * size) as f32),
    }
}

/// Runs `body` in a job with the test's device, then fails the test on any message.
pub(super) fn run(
    test: &str,
    body: impl FnOnce(&mut JobContext<'_>, &Arc<dyn Device>) + Send + 'static,
) {
    let sink = Arc::new(Kept::default());
    let device = make_device(&sink);
    let executor = executor(2);
    let held = Arc::clone(&device);
    in_job(&executor, move |ctx| body(ctx, &held));
    executor.shutdown();
    assert_eq!(Arc::strong_count(&device), 1, "the test holds the device's last reference");
    drop(device);
    let texts = sink.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(texts.is_empty(), "the layer or the driver spoke: {texts:?}");
    eprintln!("{test}: passed");
}

/// [`run`] for a test of several cases: `setup` on the test thread, then each case a job of
/// its own, so that `in_job`'s bound holds each case and not their sum.
fn run_cases<T: Send + Sync + 'static>(
    test: &str,
    setup: impl FnOnce(&Arc<dyn Device>) -> T,
    cases: usize,
    body: impl Fn(&mut JobContext<'_>, &Arc<dyn Device>, &T, usize) + Send + Sync + 'static,
) {
    let sink = Arc::new(Kept::default());
    let device = make_device(&sink);
    let executor = executor(2);
    let shared = Arc::new(setup(&device));
    let body = Arc::new(body);
    for case in 0..cases {
        let (held, shared, body) = (Arc::clone(&device), Arc::clone(&shared), Arc::clone(&body));
        in_job(&executor, move |ctx| body(ctx, &held, &shared, case));
    }
    executor.shutdown();
    drop(shared);
    assert_eq!(Arc::strong_count(&device), 1, "the test holds the device's last reference");
    drop(device);
    let texts = sink.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(texts.is_empty(), "the layer or the driver spoke: {texts:?}");
    eprintln!("{test}: passed");
}

fn words(bytes: &[u8]) -> Vec<u32> {
    bytes.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect()
}

// ---- The tables, as the frame read them ----

/// A mesh as the cull reads it from the mesh table: its radius, whether it is skinned,
/// and its levels' switches and clusters.
struct TableMesh {
    radius: f32,
    skinned: bool,
    switches: Vec<f32>,
    /// Each level's clusters, by their index in the cluster table.
    levels: Vec<Vec<u32>>,
}

/// The mesh at record `at` of the mesh table's words.
fn table_mesh(table: &[u32], at: u32) -> TableMesh {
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
fn cluster(table: &[u32], at: u32) -> ClusterRecord {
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
type Triangle = (u32, u32, [u8; 3]);

// ---- The reference ----

/// What the reference gives an instance: the rule's outcome exactly, and every outcome the
/// device may have, the level drawn or `None`.
#[derive(Clone, Debug)]
struct Judged {
    exact: Option<u32>,
    allowed: Vec<Option<u32>>,
}

/// The rule of "The cull" in 64-bit floats from the stored values: `exact` with no margin,
/// and `allowed` with either side of each boundary the instance is within
/// `ViewData::margin` of.
fn judge(view: &ViewData, place: &InstancePlace, fraction: f32, mesh: &TableMesh) -> Judged {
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
struct Compared {
    /// The slots the device drew, and the triangles of every pipeline it drew.
    slots: u32,
    triangles: u64,
    /// The slots the reference allows more than one outcome, and the slots the device drew
    /// otherwise than the reference's exact outcome.
    either: u32,
    differ: u32,
    /// The reference's exact triangles for each pipeline, and its surviving clusters.
    reference: [u64; Pipeline::COUNT],
    clusters: u64,
    /// For each pipeline, the fewest and the most triangles the allowed outcomes draw.
    least: [u64; Pipeline::COUNT],
    most: [u64; Pipeline::COUNT],
    /// Each slot's outcome on the device, where the frame was within its capacities, and
    /// the reference's judgement.
    outcomes: Vec<(Option<u32>, Judged)>,
}

/// The comparison of one frame against the reference: each slot's outcome, the arguments,
/// the canary past each range's drawn indices, and the triangles drawn as a multiset.
/// Where the frame `overflowed` its capacities, which clusters it dropped is not determined
/// (decision 5.6): each triangle drawn is then one of an allowed level of its slot's,
/// written once, and the caller holds the counts to `least` and `most`.
fn compare(rig: &Rig, read: &Read, overflowed: bool) -> Compared {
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
fn print(what: &str, read: &Read, compared: &Compared) {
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

// ---- The tests ----

/// Criterion 1(b), what the cull passes over and the report: each station of the field
/// drawn as the reference allows, with three rows in front of `near` the cull passes over;
/// the report one frame behind and none for a torn frame.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn each_station_draws_the_references_triangles() {
    run("each_station_draws_the_references_triangles", |ctx, device| {
        let content = Content::new(the_field(&**device));
        let field = &content.field;
        let views: Vec<ViewData> = field.stations.iter().map(|s| field.view(s)).collect();
        let needed = content.needed(&views);
        eprintln!("device: {:?}", device.info());
        eprintln!("capacities: entries {}, triangles {:?}", needed.0, needed.1);
        let rows = moving_rows(&content);
        let statics = field.instances - field.moving;
        let mut rig = Rig::new(device, &content, statics, rows.len() as u32 + 3, needed);
        let station = |name: &str| {
            Pose::of(field.stations.iter().find(|s| s.name == name).expect("a station"))
        };
        // Six metres in front of `near`'s eye, which looks along -z: a row that is removed,
        // one of a mesh never admitted, and one of the mesh with bones, which no pre-pass
        // skins.
        let field_mesh = content.meshes[0].0;
        let never = AssetId::from_name("spare/never.mesh");
        let with_bones = AssetId::from_name("spare/skinned.mesh");
        let mut written = rows.clone();
        let eye = field.stations.iter().find(|s| s.name == "near").expect("near").pivot;
        let before = |x: f64| position([eye.x.to_f64() + x, eye.y.to_f64(), eye.z.to_f64() - 6.0]);
        written.extend([
            spare(0, field_mesh, before(-1.0)),
            spare(1, never, before(0.0)),
            spare(2, with_bones, before(1.0)),
        ]);
        rig.pass(&written, &[]);
        rig.arrive(ctx, &content.assets(true), station("away"));
        rig.pass(&[], &[key(SPARE)]);
        rig.frame(ctx, station("away"), false);

        rig.canary(ctx);
        let near = rig.frame(ctx, station("near"), true).expect("a read");
        let compared = compare(&rig, &near, false);
        print("near", &near, &compared);
        assert!(compared.slots > 0, "near draws");
        // The three rows the cull passes over, each in view.
        let places: Vec<InstancePlace> = near
            .of(Out::Places)
            .as_chunks::<64>()
            .0
            .iter()
            .map(InstancePlace::from_bytes)
            .collect();
        let at = |x: f64| places.iter().position(|p| p.current == before(x));
        let (removed, unmeshed, unskinned) = (at(-1.0), at(0.0), at(1.0));
        let unmeshed = unmeshed.expect("the row of a mesh never admitted holds a line");
        let unskinned = unskinned.expect("the row with bones holds a line");
        assert_eq!(places[unmeshed].mesh, InstancePlace::NO_MESH);
        assert_ne!(places[unmeshed].flags & InstancePlace::LIVE, 0);
        assert_ne!(places[unskinned].flags & InstancePlace::LIVE, 0);
        assert_eq!(places[unskinned].skin, InstancePlace::NO_SKIN);
        let extent = rows.len() + 3;
        if let Some(removed) = removed {
            assert_eq!(places[removed].flags & InstancePlace::LIVE, 0, "the removed row");
            assert!(removed < extent);
        }
        // The field's mesh as the frame's table holds it, from the line of a moving row of
        // it: the reference draws an ordinary instance of it at each of the three places, so
        // that each is passed over for what its row is and not for where it stands.
        let ordinary = content
            .placements
            .iter()
            .filter(|placement| placement.moving)
            .zip(&rows)
            .find(|(placement, _)| placement.mesh == 0)
            .map(|(_, row)| row.transform.position)
            .expect("a moving row of the field's mesh");
        let field_table = places
            .iter()
            .find(|place| place.current == ordinary)
            .map(|place| table_mesh(&words(near.of(Out::Meshes)), place.mesh))
            .expect("the moving row of the field's mesh holds a line");
        for slot in [Some(unmeshed), Some(unskinned), removed].into_iter().flatten() {
            let judged = judge(&near.view, &places[slot], near.fraction, &field_table);
            assert!(judged.exact.is_some(), "slot {slot} is in near's view");
            assert_eq!(compared.outcomes[slot].0, None, "slot {slot} is passed over");
        }
        eprintln!("passed over: removed {removed:?}, NO_MESH {unmeshed}, unskinned {unskinned}");

        // The report: the near frame's at the next open; a torn frame's none.
        rig.torn();
        let report = rig.reported.expect("a report");
        assert_eq!((report.frame, report.counts), (near.frame, near.counts));
        // A torn frame frees every slot: the dynamic instances return as a full pass
        // writes them again (`README.md`, "`torn`").
        rig.pass(&written[..rows.len()], &[]);
        rig.canary(ctx);
        let far = rig.frame(ctx, station("far"), true).expect("a read");
        assert_eq!(rig.reported.map(|r| r.frame), Some(near.frame), "none for the torn frame");
        let compared = compare(&rig, &far, false);
        print("far", &far, &compared);
        rig.canary(ctx);
        let away = rig.frame(ctx, station("away"), true).expect("a read");
        let report = rig.reported.expect("a report");
        assert_eq!((report.frame, report.counts), (far.frame, far.counts));
        let compared = compare(&rig, &away, false);
        print("away", &away, &compared);
        assert_eq!((compared.slots, compared.triangles), (0, 0), "away draws nothing");
        rig.finish();
    });
}

/// The overflow rule: a frame at `near` with too few entries, and one with too small a
/// range for each pipeline it draws. Below `3 * drawn` no index is the canary and at or
/// above it every one is; each triangle drawn is written once and is of an allowed level;
/// `drawn + dropped` is within the reference's; and the next open counts the overflow. Each
/// case is a job of its own.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn a_frame_past_its_capacities_keeps_the_canary_and_counts_what_it_drops() {
    run_cases(
        "a_frame_past_its_capacities_keeps_the_canary_and_counts_what_it_drops",
        |device| Content::new(the_field(&**device)),
        2,
        |ctx, device, content, case| {
            let field = &content.field;
            let near = field.stations.iter().find(|s| s.name == "near").expect("near");
            let (entries, triangles) = content.needed(&[field.view(near)]);
            let rows = moving_rows(content);
            let statics = field.instances - field.moving;
            let half = triangles.map(|t| t / 2);
            let (what, capacities) =
                [("entries", (entries / 2, triangles)), ("ranges", (entries, half))][case];
            let mut rig = Rig::new(device, content, statics, rows.len() as u32, capacities);
            rig.pass(&rows, &[]);
            let away = Pose::of(field.stations.iter().find(|s| s.name == "away").expect("away"));
            rig.arrive(ctx, &content.assets(true), away);
            rig.canary(ctx);
            let read = rig.frame(ctx, Pose::of(near), true).expect("a read");
            let compared = compare(&rig, &read, true);
            print(what, &read, &compared);
            let counts = read.counts;
            let mut dropped = 0u64;
            for (p, range) in rig.ranges.iter().enumerate() {
                let pipeline = Pipeline::new(p as u32).expect("below COUNT");
                let (drawn, lost) =
                    (counts.drawn(pipeline, *range), counts.dropped(pipeline, *range));
                let all = u64::from(drawn) + u64::from(lost);
                assert!(
                    (compared.least[p]..=compared.most[p]).contains(&all),
                    "{what}: pipeline {p}: drawn {drawn} + dropped {lost} outside [{}, {}]",
                    compared.least[p],
                    compared.most[p]
                );
                dropped += u64::from(lost);
            }
            assert!(dropped > 0, "{what}: the frame dropped triangles");
            if what == "entries" {
                assert!(counts.clusters_dropped(rig.entries) > 0, "the entries overflowed");
            } else {
                assert_eq!(counts.clusters_dropped(rig.entries), 0, "no entry overflowed");
            }
            rig.open();
            let stats = rig.renderer.scene_stats();
            assert_eq!(stats.overflow_frames, 1, "{what}");
            assert_eq!(stats.triangles_dropped, dropped, "{what}");
            assert_eq!(
                stats.clusters_dropped,
                u64::from(counts.clusters_dropped(rig.entries)),
                "{what}"
            );
            // The pools the report fills: the entry table's and each pipeline's range.
            let memory = rig.renderer.memory();
            let table = memory.pool(Pool::Entries);
            assert_eq!(table.capacity, u64::from(rig.entries), "{what}: the entries' capacity");
            assert_eq!(table.used, u64::from(counts.placed(rig.entries)), "{what}: entries used");
            let refused = u64::from(counts.clusters_dropped(rig.entries));
            assert_eq!(table.refused, refused, "{what}: entries refused");
            assert!(table.peak >= table.used, "{what}: the entries' peak");
            for (p, (range, pool)) in rig.ranges.iter().zip(memory.compacted).enumerate() {
                let pipeline = Pipeline::new(p as u32).expect("below COUNT");
                let (drawn, lost) =
                    (counts.drawn(pipeline, *range), counts.dropped(pipeline, *range));
                assert_eq!(pool.capacity, u64::from(range.capacity), "{what}: range {p}");
                assert_eq!(pool.used, u64::from(drawn), "{what}: range {p}'s used");
                assert_eq!(pool.refused, u64::from(lost), "{what}: range {p}'s refused");
                assert!(pool.peak >= pool.used, "{what}: range {p}'s peak");
            }
            rig.renderer.prepare().expect("the frame prepares");
            rig.renderer.torn();
            rig.finish();
        },
    );
}

/// The margin: instances placed in 64-bit floats on a sweep from 0.25 to 2 `ulp(m)`, in
/// steps of 0.125, on each side of each frustum plane within the range, of the range and
/// of each level's switch; every outcome that differs from the reference's exact one is
/// within its boundary's margin, and the run prints, for each boundary, the farthest an
/// outcome differed at, in `ulp(m)`.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn instances_about_each_boundary_differ_only_within_its_margin() {
    run("instances_about_each_boundary_differ_only_within_its_margin", |ctx, device| {
        let content = Content::new(the_field(&**device));
        let field = &content.field;
        let pose = Pose {
            pivot: RenderPosition { cell: [0; 3], offset: [0.0, 1.7, 0.0] },
            yaw: 0.0,
            pitch: 0.0,
            boom: 0.0,
        };
        let view = ViewData::orbit(
            pose.pivot,
            pose.yaw,
            pose.pitch,
            pose.boom,
            field.projection,
            field.extent,
            field.range,
        );
        let (mesh_id, mesh) = &content.meshes[0];
        let r = f64::from(mesh.radius);
        let eye = view.eye.map(f64::from);
        // Along -z: yaw and pitch zero.
        let along = move |t: f64| -> [f64; 3] { [eye[0], eye[1], eye[2] - t] };
        // Each boundary: its name, the plane it is or `None` for a distance, and the centre
        // at signed distance `delta` past it in metres, outside a plane, beyond the range
        // or beyond a switch for `delta` above zero.
        type Centre = Box<dyn Fn(f64) -> [f64; 3]>;
        let mut boundaries: Vec<(String, Option<usize>, Centre)> = Vec::new();
        let anchor = along(30.0);
        for (i, plane) in view.planes.iter().enumerate() {
            let n = [plane[0], plane[1], plane[2]].map(f64::from);
            let s0 = (0..3).map(|a| n[a] * anchor[a]).sum::<f64>() + f64::from(plane[3]);
            let nn = (0..3).map(|a| n[a] * n[a]).sum::<f64>();
            let centre = move |delta: f64| -> [f64; 3] {
                let t = (-r - delta - s0) / nn;
                core::array::from_fn(|a| anchor[a] + n[a] * t)
            };
            let at = centre(0.0);
            let distance = (0..3).map(|a| (at[a] - eye[a]).powi(2)).sum::<f64>().sqrt();
            // The far plane lies past the range, whose cull decides there.
            if distance < 0.9 * f64::from(view.range) {
                boundaries.push((format!("plane {i}"), Some(i), Box::new(centre)));
            }
        }
        let range = f64::from(view.range);
        boundaries.push(("range".into(), None, Box::new(move |delta| along(range + delta))));
        let size = r * f64::from(view.lod_scale);
        let mut reaches = vec![range];
        for (k, level) in mesh.levels.iter().enumerate().filter(|(_, l)| l.switch > 0.0) {
            let reach = size / f64::from(level.switch);
            reaches.push(reach);
            let centre = move |delta| along(reach + delta);
            boundaries.push((format!("switch {k}"), None, Box::new(centre)));
        }
        // How far past its boundary a stored centre is, in metres, by the rule's terms in
        // 64-bit floats, the camera in the origin's cell.
        let past = |b: usize, at: RenderPosition| -> f64 {
            let c: [f64; 3] = core::array::from_fn(|a| {
                f64::from(at.cell[a]) * f64::from(RenderPosition::CELL_SIZE)
                    + f64::from(at.offset[a])
            });
            match boundaries[b].1 {
                Some(i) => {
                    let plane = view.planes[i];
                    let s = (0..3).map(|a| f64::from(plane[a]) * c[a]).sum::<f64>()
                        + f64::from(plane[3]);
                    -r - s
                }
                None => {
                    let d = (0..3).map(|a| (c[a] - eye[a]).powi(2)).sum::<f64>().sqrt();
                    let first = boundaries.iter().position(|b| b.1.is_none()).expect("a range");
                    d - reaches[b - first]
                }
            }
        };
        // `ulp(m)` from the test's own `m` ("The margin"), not from `ViewData::margin`: a
        // build of other margins moves the reference's margin and leaves the sweep's unit.
        let unit = |b: usize, at: RenderPosition| -> f64 {
            let own = at.relative_to(view.camera.cell).iter().fold(64.0_f32, |m, x| m.max(x.abs()));
            let m = match boundaries[b].1 {
                Some(i) => own.max(view.planes[i][3].abs()).max(mesh.radius.abs()),
                None => view.eye.iter().fold(own, |m, e| m.max(e.abs())),
            };
            f64::from(m.next_up() - m)
        };
        let steps: Vec<i32> = (-16..=16).filter(|k: &i32| k.abs() >= 2).collect();
        let mut rows = Vec::new();
        let mut placed: Vec<(usize, RenderPosition)> = Vec::new();
        for (b, (_, _, centre)) in boundaries.iter().enumerate() {
            let ulp = unit(b, position(centre(0.0)));
            for &k in &steps {
                let at = position(centre(f64::from(k) * 0.125 * ulp));
                rows.push(spare(rows.len() as u64, *mesh_id, at));
                placed.push((b, at));
            }
        }
        let needed = (rows.len() as u32 * 64, [rows.len() as u32 * 1024; Pipeline::COUNT]);
        let mut rig = Rig::new(device, &content, 0, rows.len() as u32, needed);
        rig.pass(&rows, &[]);
        rig.arrive(ctx, &content.assets(false), pose);
        rig.canary(ctx);
        let read = rig.frame(ctx, pose, true).expect("a read");
        assert_eq!(read.view, view, "the latched view is the one the instances were placed by");
        let compared = compare(&rig, &read, false);
        print("sweep", &read, &compared);
        let places: Vec<InstancePlace> = read
            .of(Out::Places)
            .as_chunks::<64>()
            .0
            .iter()
            .map(InstancePlace::from_bytes)
            .collect();
        // For each boundary: the stored centres' distances past it in `ulp(m)`, those whose
        // outcome differed from the exact rule's, and the farthest of those.
        let mut swept: Vec<(f64, f64)> = vec![(f64::INFINITY, f64::NEG_INFINITY); boundaries.len()];
        let mut differed: Vec<Vec<f64>> = vec![Vec::new(); boundaries.len()];
        for (b, stored) in placed {
            let slot = places
                .iter()
                .position(|p| p.flags & InstancePlace::LIVE != 0 && p.current == stored)
                .expect("each placed row holds a line");
            let at = past(b, stored) / unit(b, stored);
            swept[b] = (swept[b].0.min(at), swept[b].1.max(at));
            let (device, judged) = &compared.outcomes[slot];
            if *device != judged.exact {
                differed[b].push(at);
            }
        }
        for (b, (name, _, _)) in boundaries.iter().enumerate() {
            let farthest = differed[b].iter().fold(0.0_f64, |m, at| m.max(at.abs()));
            eprintln!(
                "{name}: stored from {:.3} to {:.3} ulp(m) past it; {} of {} differ from the \
                 exact rule, the farthest {farthest:.3} ulp(m) from it",
                swept[b].0,
                swept[b].1,
                differed[b].len(),
                steps.len(),
            );
        }
        rig.finish();
    });
}

/// The interpolated centre: rows moved across the range between two ticks, drawn at a
/// fraction strictly between them, are culled where the frame draws them. Each row is
/// inside the range at the earlier tick and outside it at the later; at 0.375 the first
/// ten are inside and the rest outside, so a cull at either tick's position fails.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn rows_moved_across_the_range_are_culled_where_the_frame_draws_them() {
    run("rows_moved_across_the_range_are_culled_where_the_frame_draws_them", |ctx, device| {
        let content = Content::new(the_field(&**device));
        let field = &content.field;
        let pivot = RenderPosition { cell: [0; 3], offset: [0.0, 1.7, 0.0] };
        let pose = Pose { pivot, yaw: 0.0, pitch: 0.0, boom: 0.0 };
        let view =
            ViewData::orbit(pivot, 0.0, 0.0, 0.0, field.projection, field.extent, field.range);
        let eye = view.eye.map(f64::from);
        let range = f64::from(view.range);
        // Along -z, `t` metres from the eye; row `k`'s centre at 0.375 is `range - 19 + 2k`.
        let along = |t: f64| position([eye[0], eye[1], eye[2] - t]);
        let mesh = content.meshes[0].0;
        let moved = |k: u64, t: f64, no_interpolate: bool| InstanceRow {
            no_interpolate,
            ..spare(k, mesh, along(t + 2.0 * k as f64))
        };
        let rows = 16;
        let earlier: Vec<InstanceRow> = (0..rows).map(|k| moved(k, range - 49.0, true)).collect();
        let later: Vec<InstanceRow> = (0..rows).map(|k| moved(k, range + 31.0, false)).collect();
        let needed = (rows as u32 * 64, [rows as u32 * 1024; Pipeline::COUNT]);
        let mut rig = Rig::new(device, &content, 0, rows as u32, needed);
        rig.pass(&earlier, &[]);
        rig.arrive(ctx, &content.assets(false), pose);
        rig.pass(&later, &[]);
        rig.fraction = 0.375;
        rig.canary(ctx);
        let read = rig.frame(ctx, pose, true).expect("a read");
        assert_eq!(read.view, view, "the latched view is the one the rows were placed by");
        let compared = compare(&rig, &read, false);
        print("moved", &read, &compared);
        let places: Vec<InstancePlace> = read
            .of(Out::Places)
            .as_chunks::<64>()
            .0
            .iter()
            .map(InstancePlace::from_bytes)
            .collect();
        for (k, (from, to)) in earlier.iter().zip(&later).enumerate() {
            let slot = places
                .iter()
                .position(|p| {
                    p.flags & InstancePlace::LIVE != 0 && p.current == to.transform.position
                })
                .unwrap_or_else(|| panic!("row {k} holds a line"));
            assert_eq!(places[slot].previous, from.transform.position, "row {k} moved");
            let drawn = compared.outcomes[slot].0.is_some();
            assert_eq!(drawn, k < 10, "row {k} is culled where it is drawn");
        }
        rig.finish();
    });
}

// ---- The order carried, on a device ----

/// The spans of the tables' bytes, as `(out, range)`, that the mesh whose record is `mesh`
/// in `reference` takes: its records, its levels' parts, their clusters, each cluster's
/// local indices and the vertices they reach, and each cluster's material record.
fn mesh_spans(reference: &Read, mesh: u32) -> Vec<(Out, core::ops::Range<usize>)> {
    let records = words(reference.of(Out::Meshes));
    let clusters = words(reference.of(Out::Clusters));
    let indices = reference.of(Out::Indices);
    let record = |i: u32| &records[i as usize * 4..i as usize * 4 + 4];
    let line = |i: u32, bytes: u32| (i * bytes) as usize..((i + 1) * bytes) as usize;
    let mut spans = Vec::new();
    let levels = record(mesh)[1];
    for at in mesh..=mesh + levels {
        spans.push((Out::Meshes, line(at, MeshRecord::BYTES)));
    }
    for level in mesh + 1..=mesh + levels {
        let level = record(level);
        for part in level[1]..level[1] + level[2] {
            spans.push((Out::Meshes, line(part, MeshRecord::BYTES)));
            let part = record(part);
            for at in part[1]..part[1] + part[2] {
                spans.push((Out::Clusters, line(at, ClusterRecord::BYTES)));
                let c = cluster(&clusters, at);
                let local = c.index_first as usize..(c.index_first + 3 * c.triangles) as usize;
                let reach = indices[local.clone()].iter().max().map_or(0, |&i| u32::from(i) + 1);
                spans.push((Out::Indices, local));
                let vertices = c.vertex_first * Vertex::BYTES;
                let end = (c.vertex_first + reach) * Vertex::BYTES;
                spans.push((Out::Vertices, vertices as usize..end as usize));
                spans.push((Out::Materials, line(c.material, MaterialRecord::BYTES)));
            }
        }
    }
    spans
}

/// "The order carried" on a device (the scene's proof; `scene-impl`'s null test
/// `the_order_carried_leaves_no_live_line_naming_a_mesh_not_yet_whole`): a region of the
/// field's 64 meshes and a block of some of its static instances, with two dynamic rows,
/// carried under a small `arrival_bytes`, every table and stream read back after each
/// frame. On each readback every `LIVE` line that names a mesh names one whose records,
/// clusters, indices, vertices and material records are the reference's, the same calls
/// carried whole, and every `LIVE` static line and its turn line are the reference's. The
/// field's materials name no texture but the defaults, so no slot is checked here; null's
/// test checks them.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_order_carried_leaves_no_live_line_naming_a_mesh_not_yet_whole() {
    run("the_order_carried_leaves_no_live_line_naming_a_mesh_not_yet_whole", |ctx, device| {
        let mut content = Content::new(Field::field_5k());
        let fixed: Vec<Placement> =
            content.placements.iter().filter(|p| !p.moving).take(256).cloned().collect();
        let mut assets = content.cooked.handles().to_vec();
        assets.push(handle("field/block", content.cooked.block(&fixed).expect("a block")));
        let pose = Pose::of(&content.field.stations[0]);
        let (first, last) = (content.meshes[0].0, content.meshes[63].0);
        let rows = [
            spare(0, first, position([0.0, 1.7, -6.0])),
            spare(1, last, position([2.0, 1.7, -6.0])),
        ];
        let capacities = (64, [64; Pipeline::COUNT]);
        let dynamic = rows.len() as u32;
        let statics = fixed.len() as u32;

        // The reference: the same calls carried whole.
        let mut whole = Rig::new(device, &content, statics, dynamic, capacities);
        whole.pass(&rows, &[]);
        whole.arrive(ctx, &assets, pose);
        let reference = whole.frame(ctx, pose, true).expect("a read");
        whole.finish();
        let all = content.all_meshes();
        let bytes: usize = all
            .map(|m| {
                m.vertices.len() * Vertex::BYTES as usize + m.indices.len() + m.clusters.len() * 24
            })
            .sum();
        // Some forty frames' worth, and never below the largest unit a frame carries whole.
        content.arrival_bytes = SceneDesc::LARGEST_WHOLE_UNIT.max((bytes / 40) as u32 & !3);

        let mut rig = Rig::new(device, &content, statics, dynamic, capacities);
        rig.pass(&rows, &[]);
        rig.renderer
            .admit(&RegionArrival { region: REGION, assets: &assets })
            .expect("the region is admitted");
        let mut named = std::collections::BTreeSet::new();
        let mut frames = 0;
        loop {
            let read = rig.frame(ctx, pose, true).expect("a read");
            frames += 1;
            let lines = read.of(Out::Places).len() / InstancePlace::BYTES as usize;
            for slot in 0..lines {
                let line = |out: Out, bytes: u32| {
                    let span = slot * bytes as usize..(slot + 1) * bytes as usize;
                    (read.of(out)[span.clone()].to_vec(), reference.of(out)[span].to_vec())
                };
                let (bytes, expected) = line(Out::Places, InstancePlace::BYTES);
                let place = InstancePlace::from_bytes(bytes.as_slice().try_into().expect("a line"));
                if place.flags & InstancePlace::LIVE == 0 {
                    continue;
                }
                if slot >= dynamic as usize {
                    assert_eq!(bytes, expected, "frame {frames}: static slot {slot}");
                    let (turn, expected) = line(Out::Turns, InstanceTurn::BYTES);
                    assert_eq!(turn, expected, "frame {frames}: slot {slot}'s turn line");
                }
                if place.mesh == InstancePlace::NO_MESH {
                    continue;
                }
                named.insert(place.mesh);
                for (out, span) in mesh_spans(&reference, place.mesh) {
                    assert_eq!(
                        read.of(out)[span.clone()],
                        reference.of(out)[span.clone()],
                        "frame {frames}: slot {slot}'s mesh {}: {out:?} at {span:?}",
                        place.mesh
                    );
                }
            }
            if rig.renderer.scene_stats().pending == 0 {
                break;
            }
            assert!(frames < 400, "the region arrives within 400 frames");
        }
        eprintln!(
            "carried in {frames} frames of {} bytes; meshes named {}",
            content.arrival_bytes,
            named.len()
        );
        assert!(frames > 10, "a small budget carries over many frames: {frames}");
        let last = rig.frame(ctx, pose, true).expect("a read");
        for out in [
            Out::Meshes,
            Out::Clusters,
            Out::Indices,
            Out::Places,
            Out::Vertices,
            Out::Materials,
            Out::Turns,
        ] {
            assert!(last.of(out) == reference.of(out), "the tables carried whole: {out:?}");
        }
        rig.finish();
    });
}

// ---- The frame's cost ----

/// The far station's range at which the host's count is nearest `weight` triangles.
#[cfg(target_os = "macos")]
fn range_for(content: &Content, far: &Station, weight: u64) -> f32 {
    let mut field = content.field.clone();
    let (mut low, mut high) = (100.0_f32, 4000.0_f32);
    for _ in 0..24 {
        field.range = (low + high) / 2.0;
        let count = content.cooked.count(&content.placements, &field.view(far));
        if count.expect("a count").triangles < weight {
            low = field.range;
        } else {
            high = field.range;
        }
    }
    field.range
}

/// The frame without the lighting on native Metal, by the method of the milestone 3
/// plan's `scene-500k` as D170's addendum reads it. At each reading, ten seconds of frames
/// submitted back to back, without waiting for one to complete; then, with no pause, sixty,
/// each prepared and recorded while the one before it is on the GPU and submitted when that
/// one has completed. Every frame writes the field's moving rows, each moved since the frame
/// before, so that the frame scatters them as the criterion's does. A frame's GPU time is
/// from its first command buffer's GPU start to its last's GPU end
/// (`MetalDevice::gpu_time`), at 2560 by 1440; its idle interval is the time from its
/// submit to the next frame's less its GPU time. The readings: `away`; `far` at 500,000
/// triangles, the field's own range, and at 1,000,000, 1,500,000 and 2,000,000, only the
/// range moved; and `near`; each on a renderer of its own. The run prints each one's
/// triangles, median, least, ninth decile and greatest, the idle interval's median and
/// greatest, and those of the host's preparation of a frame: its open, its rows' write,
/// `prepare`, the declaration and the record. Where the preparation outlasts the frame, the
/// remainder is idle however the loop is ordered. The band's reading is `far:0:all:0` and
/// `near:0:all:0` below, in the release profile, as D170's second addendum has it; a build
/// with the workspace's crates optimised as their dependencies are (`--config
/// profile.dev.opt-level=3`) is steering.
///
/// A measurement, not a check: it runs where `LACTOSE_GPU_CURVE` names a count of rounds,
/// on native Metal without a validator, and anywhere else says it skipped. Where
/// `LACTOSE_GPU_CURVE_AT` names stations (`far,near`), it reads those alone, at the field's
/// own range. Where `LACTOSE_GPU_CURVE_GAPS` names milliseconds (`1,2,5`), it then reads
/// `far` at the field's own range once for each, with that wait added between a frame's
/// completion and the next one's submit. Where `LACTOSE_GPU_CURVE_LIGHTS` names a count of
/// lights, each renderer is made with the lighting and each frame lit by that many
/// ([`lights_about`]): the whole frame, the binning and the lighting's draw among it. Where
/// `LACTOSE_GPU_CURVE_STILL` is set, no frame after the arrival writes a row: the frame
/// without the scatter of moved rows.
///
/// Where `LACTOSE_GPU_CURVE_READINGS` names readings, a comma list of
/// `station:lights:rows:wait[:fill]`, it reads those alone, in the list's order, each on a
/// renderer of its own, and refuses the four variables above beside it. `station` is `away`,
/// `far` or `near`, at the field's own range. `lights` is `-`, a renderer made without the
/// lighting, or a count, a renderer made with the lighting and each frame lit by that many
/// of [`lights_about`]: `0` is decision 5.2's frame, the lighting pass over an empty grid.
/// `rows` is `all`, every frame a full pass of the field's 50,000 moving rows, or a count
/// from 0 to 50,000, that many rows moved a frame, spread evenly over the moving rows in the
/// field's order and written by an incremental pass, so that no row leaves the scene; `0`
/// writes none. `wait` is whole milliseconds added between a frame's completion and the
/// next one's submit. `fill`, where given, reads the frame in the band's loop ([`filled`]):
/// the GPU kept at work between frames by [`Fillers`], in the ten seconds and in the sixty
/// frames alike, each frame submitted when the one before it has completed and read before
/// the next submit. Its line says the ten seconds' frames were submitted one at a time, and
/// gives the rounds of the filler's dispatch, that dispatch's time at its sizing, the
/// fillers each interval held, as their median, least and greatest, and how many intervals
/// held [`FILL_MOST`], past which the GPU idled. Without it a reading is the
/// committed loop's. The band's reading is `far:0:all:0:fill` and `near:0:all:0:fill` (D170's
/// third addendum).
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_frames_gpu_time_at_each_station_and_weight() {
    use std::time::{Duration, Instant};

    use lactose_rhi_api::{DeviceRequest, HEAP_SLOTS_DEFAULT, SAMPLERS_DEFAULT};
    use lactose_rhi_metal::MetalDevice;

    const TEST: &str = "the_frames_gpu_time_at_each_station_and_weight";
    let Ok(rounds) = std::env::var("LACTOSE_GPU_CURVE") else {
        eprintln!("{TEST}: skipped, a measurement run by name with LACTOSE_GPU_CURVE set");
        return;
    };
    let rounds: usize = rounds.parse().expect("LACTOSE_GPU_CURVE is a count of rounds");
    let listed = |name: &str| std::env::var(name).ok().filter(|list| !list.is_empty());
    let named = |at: &str| ["away", "far", "near"].into_iter().find(|&name| name == at);
    let listed_readings = listed("LACTOSE_GPU_CURVE_READINGS");
    if listed_readings.is_some() {
        for name in [
            "LACTOSE_GPU_CURVE_AT",
            "LACTOSE_GPU_CURVE_GAPS",
            "LACTOSE_GPU_CURVE_LIGHTS",
            "LACTOSE_GPU_CURVE_STILL",
        ] {
            assert!(std::env::var_os(name).is_none(), "{name} beside LACTOSE_GPU_CURVE_READINGS");
        }
    }
    let stations: Option<Vec<&'static str>> = listed("LACTOSE_GPU_CURVE_AT")
        .map(|list| list.split(',').map(|at| named(at).expect("away, far or near")).collect());
    let lit: Option<u32> = listed("LACTOSE_GPU_CURVE_LIGHTS")
        .map(|count| count.parse().expect("LACTOSE_GPU_CURVE_LIGHTS is a count of lights"))
        .filter(|&count| count > 0);
    let still_frames = listed("LACTOSE_GPU_CURVE_STILL").is_some();
    let rows_of = if still_frames { Rows::Some(0) } else { Rows::All };
    let gaps: Vec<u64> = listed("LACTOSE_GPU_CURVE_GAPS").map_or_else(Vec::new, |list| {
        list.split(',').map(|ms| ms.parse().expect("whole milliseconds")).collect()
    });
    // A validator serialises the GPU's work and slows it: such a reading is not the frame's.
    let validated = ["MTL_DEBUG_LAYER", "MTL_SHADER_VALIDATION"]
        .iter()
        .any(|name| std::env::var(name).is_ok_and(|value| value != "0"));
    assert!(super::on_metal() && !validated, "{TEST} reads native Metal with no validator");
    let sink = Arc::new(Kept::default());
    let request = DeviceRequest {
        adapter: None,
        surface: None,
        heap_slots: HEAP_SLOTS_DEFAULT,
        samplers: SAMPLERS_DEFAULT,
        pipeline_cache: Vec::new(),
        messages: Arc::clone(&sink) as _,
    };
    let metal = Arc::new(MetalDevice::new(request).expect("a Metal device"));
    let device: Arc<dyn Device> = Arc::clone(&metal) as _;
    let executor = executor(2);
    let content = Arc::new(Content::new(Field::field_500k()));
    let field = &content.field;
    let far = field.stations.iter().find(|s| s.name == "far").expect("far").clone();
    let own = field.range;
    // The 500,000 weight is the field's own range; `away` draws nothing at it.
    let weight_of = |name: &str| if name == "away" { 0 } else { 500_000 };
    let reading = |name, weight, range, gap| Reading {
        name,
        weight,
        range,
        gap,
        lit,
        rows: rows_of,
        fill: false,
    };
    let mut readings: Vec<Reading> = Vec::new();
    if let Some(list) = listed_readings {
        for item in list.split(',') {
            let fields: Vec<&str> = item.split(':').collect();
            let (station, lights, rows, wait, fill) = match fields[..] {
                [station, lights, rows, wait] => (station, lights, rows, wait, false),
                [station, lights, rows, wait, "fill"] => (station, lights, rows, wait, true),
                _ => panic!("{item}: a reading is station:lights:rows:wait[:fill]"),
            };
            let name = named(station).expect("away, far or near");
            let lit = (lights != "-").then(|| lights.parse().expect("- or a count of lights"));
            let rows = if rows == "all" {
                Rows::All
            } else {
                let count: usize = rows.parse().expect("all or a count of rows");
                assert!(count <= field.moving as usize, "{item}: at most the moving rows");
                Rows::Some(count)
            };
            let gap = Duration::from_millis(wait.parse().expect("whole milliseconds"));
            let weight = weight_of(name);
            readings.push(Reading { name, weight, range: own, gap, lit, rows, fill });
        }
    } else if let Some(stations) = stations {
        readings.extend(
            stations.into_iter().map(|name| reading(name, weight_of(name), own, Duration::ZERO)),
        );
    } else {
        readings.push(reading("away", 0, own, Duration::ZERO));
        for weight in [500_000, 1_000_000, 1_500_000, 2_000_000] {
            let range = if weight == 500_000 { own } else { range_for(&content, &far, weight) };
            readings.push(reading("far", weight, range, Duration::ZERO));
        }
        readings.push(reading("near", 500_000, own, Duration::ZERO));
    }
    readings
        .extend(gaps.into_iter().map(|ms| reading("far", 500_000, own, Duration::from_millis(ms))));
    let sets = Arc::new(moving_sets(&content));
    let filler = readings.iter().any(|reading| reading.fill).then(|| filler_pipeline(&*device));
    for round in 0..rounds {
        for &Reading { name, weight, range, gap, lit, rows: moving, fill } in &readings {
            let (content, device, far) = (Arc::clone(&content), Arc::clone(&device), far.clone());
            let held = Arc::clone(&sets);
            // Each phase a job of its own, within `in_job`'s bound.
            let (mut rig, pose) = in_job(&executor, move |ctx| {
                let field = &content.field;
                let at = field.stations.iter().find(|s| s.name == name).expect("a station");
                let mut ranged = field.clone();
                ranged.range = range;
                // `away` draws nothing: its capacities are `far`'s at the same range.
                let needed = content.needed(&[ranged.view(at), ranged.view(&far)]);
                let statics = field.instances - field.moving;
                let rows = held[0].len() as u32;
                let pose = Pose::of(at);
                let lights = lit.map(|lit| lights_about(pose.pivot, lit));
                let mut rig = Rig::made(&device, &content, statics, rows, needed, lights);
                rig.range = range;
                rig.pass(&held[0], &[]);
                rig.arrive(ctx, &content.assets(true), pose);
                (rig, pose)
            });
            let (held, metal) = (Arc::clone(&sets), Arc::clone(&metal));
            in_job(&executor, move |ctx| {
                let device = Arc::clone(rig.device());
                // The next frame opened, its moved rows written, prepared and recorded.
                let all = held[0].len();
                let moved = |rig: &mut Rig, ctx: &mut JobContext<'_>| {
                    let set = &held[(rig.tick % 2) as usize];
                    match moving {
                        Rows::All => rig.pass(set, &[]),
                        Rows::Some(0) => {}
                        Rows::Some(count) => {
                            let spread: Vec<InstanceRow> =
                                (0..count).map(|k| set[k * all / count]).collect();
                            rig.part(&spread);
                        }
                    }
                    rig.record(ctx, false).0
                };
                let mut fillers =
                    filler.filter(|_| fill).map(|pipeline| Fillers::start(&metal, pipeline));
                let serial = if let Some(fillers) = &mut fillers {
                    let pace = Pace { warm: Duration::from_secs(10), frames: 60, gap };
                    filled(&mut rig, ctx, fillers, pace, &moved, &sent(pose))
                } else {
                    let started = Instant::now();
                    let mut warmed = 0;
                    let mut last = None;
                    while started.elapsed() < Duration::from_secs(10) {
                        let recorded = moved(&mut rig, ctx);
                        last = Some(rig.send(recorded, pose).0);
                        warmed += 1;
                    }
                    let mut waited = last.expect("a frame");
                    let mut recorded = moved(&mut rig, ctx);
                    let mut frames = Vec::new();
                    let mut submits = Vec::new();
                    let mut prepared = Vec::new();
                    // Sixty frames and a sixty-first, whose submit closes the sixtieth's
                    // interval.
                    for sent in 0..=60 {
                        assert!(device.wait_timeline(waited, PATIENCE).expect("a wait"), "a frame");
                        let completed = Instant::now();
                        while completed.elapsed() < gap {
                            core::hint::spin_loop();
                        }
                        let (point, _) = rig.send(recorded, pose);
                        submits.push(Instant::now());
                        frames.push(rig.graph.last_frame_points().to_vec());
                        waited = point;
                        if sent == 60 {
                            break;
                        }
                        let began = Instant::now();
                        recorded = moved(&mut rig, ctx);
                        prepared.push(began.elapsed().as_secs_f64() * 1e3);
                    }
                    assert!(device.wait_timeline(waited, PATIENCE).expect("a wait"), "a frame");
                    frames.pop();
                    // Read once every frame has ended, so that none is refused as pending.
                    let times: Vec<f64> = frames
                        .iter()
                        .map(|points| {
                            let time = metal.gpu_time(points).expect("a reading");
                            time.expect("no frame overlaps another").as_secs_f64() * 1e3
                        })
                        .collect();
                    let idle = idle_intervals(&times, &submits);
                    Serial { warmed, times, idle, prepared, held: Vec::new() }
                };
                let Serial { warmed, mut times, mut idle, mut prepared, mut held } = serial;
                // The filled loop's clause of the line, and its thread ended.
                let (submitted, fillers) = match fillers {
                    Some(fillers) => {
                        held.sort_unstable();
                        let bounded = held.iter().filter(|&&count| count == FILL_MOST).count();
                        let clause = format!(
                            "; fillers of {} rounds, {:.3} ms a dispatch at their sizing, each \
                             interval held median {}, least {}, greatest {}, {bounded} at the \
                             bound of {FILL_MOST}",
                            fillers.rounds,
                            fillers.sized,
                            held[(held.len() - 1).div_ceil(2)],
                            held[0],
                            held[held.len() - 1],
                        );
                        fillers.end();
                        ("one at a time", clause)
                    }
                    None => ("back to back", String::new()),
                };
                let read = rig.frame(ctx, pose, true).expect("a read");
                rig.open();
                let overflowed = rig.renderer.scene_stats().overflow_frames;
                assert_eq!(overflowed, 0, "{name} at {weight} is within its capacities");
                let triangles: u64 = read.counts.reserved.iter().map(|&t| u64::from(t)).sum();
                times.sort_by(f64::total_cmp);
                idle.sort_by(f64::total_cmp);
                prepared.sort_by(f64::total_cmp);
                let at = |values: &[f64], q: f64| {
                    values[((values.len() - 1) as f64 * q).round() as usize]
                };
                let lighting =
                    lit.map_or("without the lighting".to_owned(), |n| format!("lit by {n}"));
                let (count, written) = match moving {
                    Rows::All => (all, "by a full pass"),
                    Rows::Some(0) => (0, "none written"),
                    Rows::Some(count) => (count, "by an incremental pass"),
                };
                eprintln!(
                    "round {round}, {name} at {weight}, {} ms added, {lighting}: range {range:.1} m, \
                     {triangles} triangles of {} instances, {count} rows moved a frame, \
                     {written}; {warmed} frames {submitted} in 10 s; 60 serial: median {:.3} \
                     ms, least {:.3}, p90 {:.3}, greatest {:.3}; idle interval median {:.3} ms, \
                     greatest {:.3}; preparation median {:.3} ms, greatest {:.3}{fillers}",
                    gap.as_millis(),
                    read.counts.instances,
                    at(&times, 0.5),
                    at(&times, 0.0),
                    at(&times, 0.9),
                    at(&times, 1.0),
                    at(&idle, 0.5),
                    at(&idle, 1.0),
                    at(&prepared, 0.5),
                    at(&prepared, 1.0),
                );
                rig.renderer.prepare().expect("the frame prepares");
                rig.renderer.torn();
                rig.finish();
            });
        }
    }
    if let Some(pipeline) = filler {
        device.destroy_compute_pipeline(pipeline).expect("a destroy");
    }
    executor.shutdown();
    drop(content);
    drop(device);
    assert_eq!(Arc::strong_count(&metal), 1, "the test holds the device's last reference");
    drop(metal);
    let texts = sink.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(texts.is_empty(), "the driver spoke: {texts:?}");
    eprintln!("{TEST}: passed");
}

/// No filler overlaps a frame of the band's loop on native Metal (decision 5.17 of the
/// milestone 3 plan, verification row 266): over 36 frames of [`filled`] at `far`, the band's
/// frame with the field's 50,000 moving rows moved every frame, every interval held a filler
/// and every frame read a time before the next submit. `MetalDevice::gpu_time` gives none for
/// a frame whose interval another submit's overlaps, and refuses a read while any submit is
/// pending, so no filler is in flight at the next submit. `cargo xtask gpu` runs it again
/// under API validation alone (`METAL_API_ALONE`): shader validation runs the GPU's work one
/// submit at a time, under which no filler could overlap a frame. It holds that the fillers
/// keep clear of the frames, not that they keep the GPU at work: no filler is timed inside the
/// loop, and only the sizing's figure is held to a floor. Nor can it fail where a filler's
/// wait for the frame is dropped: on the M1 the graphics queue's order ran such a filler after
/// the frame, an order Metal does not promise, and the wait's own proof is a filler on the
/// compute queue without it, which fails this test. Anywhere but native Metal it says it
/// skipped.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn no_filler_overlaps_a_frame_of_the_filled_loop() {
    use std::time::Duration;

    use lactose_rhi_api::{DeviceRequest, HEAP_SLOTS_DEFAULT, SAMPLERS_DEFAULT};
    use lactose_rhi_metal::MetalDevice;

    const TEST: &str = "no_filler_overlaps_a_frame_of_the_filled_loop";
    if !super::on_metal() {
        eprintln!("{TEST}: skipped, the filled loop is native Metal's");
        return;
    }
    let sink = Arc::new(Kept::default());
    let request = DeviceRequest {
        adapter: std::env::var("LACTOSE_GPU_ADAPTER").ok(),
        surface: None,
        heap_slots: HEAP_SLOTS_DEFAULT,
        samplers: SAMPLERS_DEFAULT,
        pipeline_cache: Vec::new(),
        messages: Arc::clone(&sink) as _,
    };
    let metal = Arc::new(MetalDevice::new(request).expect("a Metal device"));
    let device: Arc<dyn Device> = Arc::clone(&metal) as _;
    let executor = executor(2);
    let content = Arc::new(Content::new(the_field(&*device)));
    let sets = Arc::new(moving_sets(&content));
    let pipeline = filler_pipeline(&*device);
    let (made, held) = (Arc::clone(&device), Arc::clone(&sets));
    // The arrival and the loop each a job of its own, within `in_job`'s bound.
    let (mut rig, pose) = in_job(&executor, move |ctx| {
        let field = &content.field;
        let far = field.stations.iter().find(|s| s.name == "far").expect("far");
        let pose = Pose::of(far);
        let needed = content.needed(&[field.view(far)]);
        let statics = field.instances - field.moving;
        let lights = Some(lights_about(pose.pivot, 0));
        let rows = held[0].len() as u32;
        let mut rig = Rig::made(&made, &content, statics, rows, needed, lights);
        rig.pass(&held[0], &[]);
        rig.arrive(ctx, &content.assets(true), pose);
        (rig, pose)
    });
    let held = Arc::clone(&metal);
    in_job(&executor, move |ctx| {
        let mut fillers = Fillers::start(&held, pipeline);
        let moved = |rig: &mut Rig, ctx: &mut JobContext<'_>| {
            rig.pass(&sets[(rig.tick % 2) as usize], &[]);
            rig.record(ctx, false).0
        };
        let pace = Pace { warm: Duration::ZERO, frames: 36, gap: Duration::ZERO };
        let read = filled(&mut rig, ctx, &mut fillers, pace, &moved, &sent(pose));
        eprintln!(
            "{} frames read, from {:.3} to {:.3} ms; fillers of {} rounds, {:.3} ms a dispatch at \
             their sizing, {} in all, from {} to {} an interval, {} intervals at the bound of {}",
            read.times.len(),
            read.times.iter().copied().fold(f64::INFINITY, f64::min),
            read.times.iter().copied().fold(0.0, f64::max),
            fillers.rounds,
            fillers.sized,
            read.held.iter().sum::<u32>(),
            read.held.iter().min().expect("an interval"),
            read.held.iter().max().expect("an interval"),
            read.held.iter().filter(|&&count| count == FILL_MOST).count(),
            FILL_MOST,
        );
        assert_eq!(read.times.len(), 36, "every frame read a time");
        assert!(read.held.iter().all(|&count| count > 0), "fillers ran in every interval");
        fillers.end();
        rig.finish();
    });
    device.destroy_compute_pipeline(pipeline).expect("a destroy");
    executor.shutdown();
    drop(device);
    assert_eq!(Arc::strong_count(&metal), 1, "the test holds the device's last reference");
    drop(metal);
    let texts = sink.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(texts.is_empty(), "the layer or the driver spoke: {texts:?}");
    eprintln!("{TEST}: passed");
}

/// One reading of [`the_frames_gpu_time_at_each_station_and_weight`]: the station, its
/// weight and range, the wait added before each submit, the lights where the renderer is
/// made with the lighting, the rows moved a frame, and whether the loop is [`filled`].
#[cfg(target_os = "macos")]
#[derive(Clone, Copy)]
struct Reading {
    name: &'static str,
    weight: u64,
    range: f32,
    gap: std::time::Duration,
    lit: Option<u32>,
    rows: Rows,
    fill: bool,
}

/// The rows a reading's frames move: every moving row by a full pass, or that many by an
/// incremental pass, none where it is zero.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy)]
enum Rows {
    All,
    Some(usize),
}

/// `count` point lights of six metres on a grid of a forty-metre square about `pivot`, a
/// metre and a half above it: the band's lit frame.
#[cfg(target_os = "macos")]
fn lights_about(pivot: RenderPosition, count: u32) -> Vec<PlacedLight> {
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
                light: super::lighting::point([1.0, 0.9, 0.8], 2.0, 6.0),
            }
        })
        .collect()
}

// ---- The band's loop on Metal ----

/// The rounds of each of the five dispatches the filler is sized by.
#[cfg(target_os = "macos")]
const FILL_SIZING_ROUNDS: u32 = 4096;

/// The time the sizing scales its median to: the stage reading's filler, whose figure the
/// owner judged the band by (D170's third addendum). The dispatch sized to it read 0.148 to
/// 0.253 ms in the band's fourth reading on the M1, about 0.2 ms, with the GPU's clock at
/// the sizing, which follows the arrival. A sized dispatch that reads under a fifth of it
/// fails the test: its rounds do no work.
#[cfg(target_os = "macos")]
const FILL_AIM_MS: f64 = 0.25;

/// The most fillers the thread submits in one interval. The device keeps each queue's latest
/// 256 submits timed (`TIMED_MAX` in `lactose-rhi-metal`), and a frame is read after its
/// interval's fillers, each a submit on the frame's own graphics queue: past 256 less the
/// frame's own submits, one on each queue it uses, the frame's submit is let go and its read
/// fails. A host held up for about 50 ms reaches that at about 0.2 ms a filler. At 128 the
/// frame's submits stay far inside the window, and the bound is far above what an interval of
/// a quiet reading held: a median of 8 to 12 in the band's fourth reading. Once an interval
/// reaches it the thread waits for the host and the GPU idles, so a reading's line counts the
/// intervals that reached it.
#[cfg(target_os = "macos")]
const FILL_MOST: u32 = 128;

/// A filler's groups of 64 threads.
#[cfg(target_os = "macos")]
const FILL_GROUPS: u32 = 1024;

/// The fillers kept in flight.
#[cfg(target_os = "macos")]
const FILL_FLIGHT: usize = 4;

/// The field's moving rows twice, the second set each a centimetre along x from the first: a
/// frame writes the set its tick does not share with the frame before.
#[cfg(target_os = "macos")]
fn moving_sets(content: &Content) -> [Vec<InstanceRow>; 2] {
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

/// What a reading's frames read, in ms.
#[cfg(target_os = "macos")]
pub(super) struct Serial {
    /// The frames the warm-up submitted.
    pub(super) warmed: usize,
    /// Each frame's GPU time.
    pub(super) times: Vec<f64>,
    /// Each frame's idle interval: from its submit to the next frame's, less its GPU time.
    pub(super) idle: Vec<f64>,
    /// The host's preparation of each frame after the first.
    pub(super) prepared: Vec<f64>,
    /// The fillers each frame's interval held, in the filled loop.
    pub(super) held: Vec<u32>,
}

/// A frame submitted in [`filled`]: its point, and the points of its submits.
#[cfg(target_os = "macos")]
pub(super) type Submitted = (TimelinePoint, Vec<TimelinePoint>);

/// What [`filled`] submits a frame of the cull's rig by: latched from `pose`.
#[cfg(target_os = "macos")]
fn sent(pose: Pose) -> impl Fn(&mut Rig, RecordedFrame) -> Submitted {
    move |rig, recorded| {
        let (point, _) = rig.send(recorded, pose);
        (point, rig.graph.last_frame_points().to_vec())
    }
}

/// Each frame's idle interval, from its time and the submits of it and of the frame after it.
#[cfg(target_os = "macos")]
fn idle_intervals(times: &[f64], submits: &[std::time::Instant]) -> Vec<f64> {
    times
        .iter()
        .zip(submits.windows(2))
        .map(|(time, pair)| (pair[1] - pair[0]).as_secs_f64() * 1e3 - time)
        .collect()
}

/// How long a filled loop warms up, the frames it then reads, and the wait added between each
/// one's completion and the next one's submit.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy)]
pub(super) struct Pace {
    pub(super) warm: std::time::Duration,
    pub(super) frames: usize,
    pub(super) gap: std::time::Duration,
}

/// The band's loop on Metal (decision 5.17 of the milestone 3 plan): `pace.warm` of frames,
/// then `pace.frames` and one more, whose submit closes the last one's interval, each
/// prepared and recorded by `moved` while the one before it is on the GPU, and submitted by
/// `sent`, which returns its point and the points of its submits. From each frame's
/// submit `fillers` keep the GPU at work; once the next frame is recorded and that frame has
/// completed, the wait is added, the filler thread is stopped, the dispatches it left in
/// flight are waited for, the frame's GPU time is read, and the next frame is submitted. The
/// warm-up runs the same loop with no wait added. A frame that reads no time, or whose read
/// is refused, fails the test.
#[cfg(target_os = "macos")]
pub(super) fn filled<R>(
    rig: &mut R,
    ctx: &mut JobContext<'_>,
    fillers: &mut Fillers,
    pace: Pace,
    moved: &dyn Fn(&mut R, &mut JobContext<'_>) -> RecordedFrame,
    sent: &dyn Fn(&mut R, RecordedFrame) -> Submitted,
) -> Serial {
    use std::time::{Duration, Instant};

    let metal = Arc::clone(&fillers.metal);
    // The frame on the GPU: its point and the points of its submits.
    let mut before: Option<(TimelinePoint, Vec<TimelinePoint>)> = None;
    // The frame before read, if any, with the fillers it held, and `recorded` submitted.
    let mut step = |rig: &mut R, recorded: RecordedFrame, gap: Duration| {
        let read = before.take().map(|(point, points)| {
            assert!(metal.wait_timeline(point, PATIENCE).expect("a wait"), "a frame");
            let completed = Instant::now();
            while completed.elapsed() < gap {
                core::hint::spin_loop();
            }
            let held = fillers.halt();
            let time = metal.gpu_time(&points).expect("a reading");
            (time.expect("no frame overlaps another").as_secs_f64() * 1e3, held)
        });
        let (point, points) = sent(rig, recorded);
        let submitted = Instant::now();
        before = Some((point, points));
        fillers.fill(point);
        (read, submitted)
    };
    let started = Instant::now();
    let mut warmed = 0;
    while started.elapsed() < pace.warm {
        let recorded = moved(rig, ctx);
        step(rig, recorded, Duration::ZERO);
        warmed += 1;
    }
    let mut recorded = moved(rig, ctx);
    let (mut times, mut held, mut submits, mut prepared) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for sent in 0..=pace.frames {
        let (read, submitted) = step(rig, recorded, pace.gap);
        submits.push(submitted);
        if sent > 0 {
            let (time, count) = read.expect("the frame before");
            times.push(time);
            held.push(count);
        }
        if sent == pace.frames {
            break;
        }
        let began = Instant::now();
        recorded = moved(rig, ctx);
        prepared.push(began.elapsed().as_secs_f64() * 1e3);
    }
    fillers.halt();
    let (point, _) = before.expect("a frame");
    assert!(metal.wait_timeline(point, PATIENCE).expect("a wait"), "a frame");
    let idle = idle_intervals(&times, &submits);
    Serial { warmed, times, idle, prepared, held }
}

/// The filler's pipeline: `shaders/measure/filler.slang`'s compute stage.
#[cfg(target_os = "macos")]
pub(super) fn filler_pipeline(device: &dyn Device) -> lactose_rhi_api::ComputePipelineHandle {
    use lactose_rhi_api::{ComputePipelineDesc, StageDesc};

    let shader = cooked("measure/filler.cs_main");
    let stage = StageDesc { shader: &shader, constants: &[] };
    let desc = ComputePipelineDesc { label: "filler", stage };
    device.create_compute_pipeline(&desc).expect("the filler's pipeline")
}

/// The fillers of the band's loop on Metal (decision 5.17 of the milestone 3 plan): a thread
/// that, from a frame's submit until the host stops it, keeps [`FILL_FLIGHT`] dispatches of
/// the filler in flight on the graphics queue, each waiting for that frame's completion, and
/// at most [`FILL_MOST`] for one frame. Each dispatch is [`FILL_GROUPS`] groups running
/// `rounds` rounds, sized once, when the fillers start, by `MetalDevice::gpu_time`: five
/// dispatches of [`FILL_SIZING_ROUNDS`], each submitted alone, their median scaled to
/// [`FILL_AIM_MS`]. A sizing that reads no time, or a sized dispatch under a fifth of
/// [`FILL_AIM_MS`], fails the test. No filler is timed once the loop runs.
#[cfg(target_os = "macos")]
pub(super) struct Fillers {
    metal: Arc<lactose_rhi_metal::MetalDevice>,
    thread: std::thread::JoinHandle<Dispatches>,
    /// The frame the thread fills next; dropped, the thread ends.
    go: std::sync::mpsc::Sender<TimelinePoint>,
    /// The fillers the thread submitted for a frame, and those it left in flight.
    done: std::sync::mpsc::Receiver<(u32, Vec<TimelinePoint>)>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    /// Whether the thread is filling a frame.
    filling: bool,
    /// The rounds of each dispatch.
    pub(super) rounds: u32,
    /// The time of a dispatch of `rounds`, read at the sizing, in ms.
    pub(super) sized: f64,
}

#[cfg(target_os = "macos")]
impl Fillers {
    /// The filler sized and its thread started, waiting for a frame.
    pub(super) fn start(
        metal: &Arc<lactose_rhi_metal::MetalDevice>,
        pipeline: lactose_rhi_api::ComputePipelineHandle,
    ) -> Self {
        use std::sync::atomic::AtomicBool;
        use std::sync::mpsc;

        let mut dispatches = Dispatches::new(metal, pipeline);
        let mut seen: Vec<f64> = (0..5).map(|_| dispatches.read(FILL_SIZING_ROUNDS)).collect();
        seen.sort_by(f64::total_cmp);
        let rounds = (f64::from(FILL_SIZING_ROUNDS) * FILL_AIM_MS / seen[2]).round() as u32;
        assert!(rounds > 0, "{FILL_SIZING_ROUNDS} rounds read {} ms", seen[2]);
        let sized = dispatches.read(rounds);
        assert!(
            sized > FILL_AIM_MS / 5.0,
            "{rounds} rounds read {sized} ms, under a fifth of {FILL_AIM_MS} ms: the filler's \
             rounds do no work"
        );
        let (go, gone) = mpsc::channel();
        let (came, done) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let halted = Arc::clone(&stop);
        let thread =
            std::thread::spawn(move || keep_filling(dispatches, rounds, &halted, &gone, &came));
        Self { metal: Arc::clone(metal), thread, go, done, stop, filling: false, rounds, sized }
    }

    /// The thread set to fill from the submit that signals `frame` until it is stopped.
    fn fill(&mut self, frame: TimelinePoint) {
        assert!(!self.filling, "one frame filled at a time");
        self.go.send(frame).expect("the filler thread");
        self.filling = true;
    }

    /// The thread stopped and the dispatches it left in flight waited for: how many it
    /// submitted for the frame.
    fn halt(&mut self) -> u32 {
        use std::sync::atomic::Ordering;

        assert!(self.filling, "a frame being filled");
        self.stop.store(true, Ordering::Release);
        let (count, flight) = self.done.recv().expect("the filler thread");
        self.stop.store(false, Ordering::Release);
        self.filling = false;
        for point in flight {
            assert!(self.metal.wait_timeline(point, PATIENCE).expect("a wait"), "a filler");
        }
        count
    }

    /// The thread ended and what it made destroyed.
    pub(super) fn end(mut self) {
        if self.filling {
            self.halt();
        }
        let Self { thread, go, .. } = self;
        drop(go);
        thread.join().expect("the filler thread").destroy();
    }
}

/// The filler thread: for each frame `gone` names, dispatches of `rounds` submitted, each
/// waiting for the frame's completion, [`FILL_FLIGHT`] kept in flight until `stop`, and at
/// most [`FILL_MOST`]; then the count submitted and those still in flight sent back, unwaited.
/// It ends, handing back what it holds, when `gone` closes.
#[cfg(target_os = "macos")]
fn keep_filling(
    mut dispatches: Dispatches,
    rounds: u32,
    stop: &std::sync::atomic::AtomicBool,
    gone: &std::sync::mpsc::Receiver<TimelinePoint>,
    came: &std::sync::mpsc::Sender<(u32, Vec<TimelinePoint>)>,
) -> Dispatches {
    use std::collections::VecDeque;
    use std::sync::atomic::Ordering;

    while let Ok(frame) = gone.recv() {
        let mut flight = VecDeque::with_capacity(FILL_FLIGHT);
        let mut count = 0;
        loop {
            while flight.len() < FILL_FLIGHT && count < FILL_MOST && !stop.load(Ordering::Acquire) {
                flight.push_back(dispatches.submit(rounds, Some(frame)));
                count += 1;
            }
            if count == FILL_MOST {
                while !stop.load(Ordering::Acquire) {
                    std::thread::sleep(std::time::Duration::from_micros(100));
                }
            }
            if stop.load(Ordering::Acquire) {
                break;
            }
            let oldest = flight.pop_front().expect("a filler in flight");
            assert!(dispatches.metal.wait_timeline(oldest, PATIENCE).expect("a wait"), "a filler");
        }
        came.send((count, flight.into())).expect("the host");
    }
    dispatches
}

/// The filler's dispatches on the graphics queue: their timeline, and [`FILL_FLIGHT`]
/// encoders, each with a buffer of its own that its dispatch reaches and never writes,
/// recorded in turn. A slot is recorded again only once its last dispatch has completed,
/// which the thread's [`FILL_FLIGHT`] in flight and the host's wait for them keep.
#[cfg(target_os = "macos")]
struct Dispatches {
    metal: Arc<lactose_rhi_metal::MetalDevice>,
    pipeline: lactose_rhi_api::ComputePipelineHandle,
    timeline: lactose_rhi_api::TimelineHandle,
    value: u64,
    slots: Vec<(Box<dyn lactose_rhi_api::Encoder>, BufferHandle)>,
    next: usize,
}

#[cfg(target_os = "macos")]
impl Dispatches {
    fn new(
        metal: &Arc<lactose_rhi_metal::MetalDevice>,
        pipeline: lactose_rhi_api::ComputePipelineHandle,
    ) -> Self {
        let slots = (0..FILL_FLIGHT)
            .map(|_| {
                let encoder =
                    metal.create_encoder(QueueRole::Graphics, "filler").expect("an encoder");
                let desc = BufferDesc {
                    label: "filler",
                    size: 256,
                    usage: BufferUsage::DEVICE_ADDRESS,
                    memory: MemoryClass::Device,
                    sharing: Sharing::Exclusive,
                };
                (encoder, metal.create_buffer(&desc).expect("a buffer"))
            })
            .collect();
        let timeline = metal.create_timeline(0).expect("a timeline");
        Self { metal: Arc::clone(metal), pipeline, timeline, value: 0, slots, next: 0 }
    }

    /// A dispatch of `rounds` submitted on the graphics queue, waiting for `after` where
    /// given: the point its submit signals.
    fn submit(&mut self, rounds: u32, after: Option<TimelinePoint>) -> TimelinePoint {
        use lactose_rhi_api::{
            BufferReach, BufferState, BufferTransition, ComputePass, PassReach, Submit,
        };

        let (encoder, buffer) = &mut self.slots[self.next];
        let buffer = *buffer;
        self.next = (self.next + 1) % FILL_FLIGHT;
        encoder.reset().expect("a reset");
        let (from, to) = (on(BufferState::Undefined), on(BufferState::ShaderWrite));
        encoder.transition_buffers(&[BufferTransition { buffer, from, to }]);
        let reach = [BufferReach { buffer, state: BufferState::ShaderWrite }];
        let reach = PassReach { slots: &[], buffers: &reach };
        encoder.begin_compute_pass(&ComputePass { label: "filler", reach });
        encoder.bind_compute_pipeline(self.pipeline);
        encoder.push_address(0, buffer, 0);
        // `rounds`, then the stage's `zero`.
        let mut push = [0_u8; 8];
        push[..4].copy_from_slice(&rounds.to_le_bytes());
        encoder.push_bytes(8, &push);
        encoder.dispatch([FILL_GROUPS, 1, 1]);
        encoder.end_pass();
        self.value += 1;
        let point = TimelinePoint { timeline: self.timeline, value: self.value };
        let encoders = std::slice::from_mut(encoder);
        let submit = Submit { encoders, waits: after.as_slice(), signals: &[point] };
        self.metal.submit(QueueRole::Graphics, submit).expect("the filler's submit");
        point
    }

    /// The time of a dispatch of `rounds` submitted alone, in ms.
    fn read(&mut self, rounds: u32) -> f64 {
        let point = self.submit(rounds, None);
        assert!(self.metal.wait_timeline(point, PATIENCE).expect("a wait"), "a filler");
        let time = self.metal.gpu_time(&[point]).expect("the filler's reading");
        let time = time.expect("the filler's sizing reads a time").as_secs_f64() * 1e3;
        assert!(time > 0.0, "the filler's sizing reads a time");
        time
    }

    /// The encoders dropped, and the buffers and the timeline destroyed: every dispatch has
    /// completed.
    fn destroy(self) {
        let Self { metal, timeline, slots, .. } = self;
        for (encoder, buffer) in slots {
            drop(encoder);
            metal.destroy_buffer(buffer).expect("a destroy");
        }
        metal.destroy_timeline(timeline).expect("a destroy");
    }
}
