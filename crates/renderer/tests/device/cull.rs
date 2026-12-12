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
    BufferId, BufferImport, CopyPassDecl, FrameDecl, GraphDesc, ImageImport, RenderGraph,
};
use lactose_renderer::{
    CameraLatch, ClusterRecord, CullCounts, CullReport, CullShaders, DrawEntry, FrameView,
    GBufferDesc, HeapLayout, InstancePlace, InstanceTurn, Material, MaterialRecord, Mesh,
    MeshCluster, MeshLevel, MeshPart, MeshRecord, Opened, Pipeline, PipelineRange, Projection,
    RegionArrival, Renderer, RendererDesc, SceneDesc, SceneShaders, Shaders, SkinVertex, StagePair,
    Vertex, ViewData,
};
use lactose_rhi_api::{
    BufferCopy, BufferDesc, BufferUsage, Device, Extent, ImageDesc, ImageHandle, ImageMemory,
    ImageState, ImageUsage, IndexedIndirectArgs, MemoryClass, QueueRole, Sharing, StateOn,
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
fn skinned() -> Mesh {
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
    /// Each [`Out`]'s bytes, in [`OUTS`]' order.
    sizes: [u64; 11],
    ranges: [PipelineRange; Pipeline::COUNT],
    entries: u32,
    /// The report `open` left, read after each open.
    reported: Option<CullReport>,
    /// The frames submitted with a cull.
    culled: u64,
    tick: u32,
    /// The pass the next frame writes.
    next: Option<(Vec<InstanceRow>, Vec<StableKey>)>,
}

/// What a frame read back.
struct Read {
    view: ViewData,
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
        (entries, triangles): (u32, [u32; Pipeline::COUNT]),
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
        let g_buffer = GBufferDesc {
            g_buffer: StagePair { vertex: &gv, fragment: &gf },
            lighting: None,
            lights: 0,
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
            sizes,
            ranges,
            entries,
            reported: None,
            culled: 0,
            tick: 0,
            next: None,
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
        self.next = Some((rows.to_vec(), removed.to_vec()));
    }

    /// Writes the pass [`pass`](Self::pass) left, into the open region.
    fn write(&mut self) {
        let Some((rows, removed)) = self.next.take() else { return };
        self.tick += 1;
        let tick = Tick(self.tick);
        if removed.is_empty() {
            world_pass(&self.renderer, WorldKind::Server, tick, true, &rows);
            return;
        }
        let mut sink = self.renderer.sink();
        sink.begin(ExtractPass { kind: WorldKind::Server, tick, full: false });
        sink.write(&rows);
        sink.removed(&removed);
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

    /// A frame from `pose` at fraction one, its cull's outputs and inputs read back where
    /// `read` is set.
    fn frame(&mut self, ctx: &mut JobContext<'_>, pose: Pose, read: bool) -> Option<Read> {
        self.open();
        self.write();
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
        let view = FrameView { target, extent: self.extent, fraction: 1.0 };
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
        let recorded = self.graph.record(compiled, ctx).expect("the frame records");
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
        Some(Read { view, counts, frame: self.culled, bytes })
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
                judge(&read.view, place, 1.0, mesh)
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
        eprintln!("capacities: entries {}, triangles {:?}", needed.0, needed.1);
        let rows = moving_rows(&content);
        let statics = field.instances - field.moving;
        let mut rig = Rig::new(device, &content, statics, rows.len() as u32 + 3, needed);
        let station = |name: &str| {
            Pose::of(field.stations.iter().find(|s| s.name == name).expect("a station"))
        };
        // In front of `near`'s eye: a row that is removed, one of a mesh never admitted,
        // and one of the mesh with bones, which no pre-pass skins.
        let field_mesh = content.meshes[0].0;
        let never = AssetId::from_name("spare/never.mesh");
        let with_bones = AssetId::from_name("spare/skinned.mesh");
        let mut written = rows.clone();
        let before = |x: f64| position([x, 1.7, -6.0]);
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
        for slot in [Some(unmeshed), Some(unskinned), removed].into_iter().flatten() {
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
        let place_at = |c: [f64; 3]| InstancePlace {
            previous: position(c),
            current: position(c),
            scale: 1.0,
            mesh: 0,
            flags: InstancePlace::LIVE,
            skin: InstancePlace::NO_SKIN,
        };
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
        let unit = |b: usize, at: RenderPosition| -> f64 {
            let place = InstancePlace { previous: at, current: at, ..place_at([0.0; 3]) };
            let margins = view.margin(&place, mesh.radius);
            let margin = boundaries[b].1.map_or(margins.distance, |i| margins.planes[i]);
            f64::from(margin) / 64.0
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
