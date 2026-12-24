//! The GPU scene on null (`README.md`, "The scene's proof"): `with_scene`'s and `admit`'s
//! refusals and what they leave made; the first frames and their one plan; allocation, the
//! order and the budget of arrivals, torn frames, shared assets, releases, the heap's slots
//! and the memory report. Each frame reads back every table and the place and turn streams
//! through a copy; the commands a logged null recorded and the bytes the host wrote give
//! the rest. Null runs no shader: what the tag and the vacate write is the device tests';
//! here their dispatches and their entries are read from the log.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use lactose_asset_api::{Asset, AssetId, AssetRef, AssetVersion, UntypedHandle};
use lactose_core::{ErrorKind, Result, Tick};
use lactose_ecs::{RegionId, WorldKind};
use lactose_input_host::LatestSample;
use lactose_math::render::RenderPosition;
use lactose_present_api::{InstanceRow, RenderTransform};
use lactose_render_graph::{
    BufferId, BufferImport, CopyPassDecl, FrameDecl, GraphDesc, ImageImport, RecordedFrame,
    RenderGraph,
};
use lactose_renderer::{
    CameraLatch, CullCounts, CullShaders, DrawEntry, FrameView, GBufferDesc, HeapLayout,
    InstancePlace, InstanceTurn, Material, MaterialRecord, MaterialTexture, MemoryReport, Mesh,
    MeshCluster, MeshLevel, MeshPart, Opened, Pipeline, Pool, Projection, RegionArrival, Renderer,
    RendererDesc, SceneDesc, SceneInstance, SceneShaders, Shaders, SkinVertex, StaticBlock,
    StaticInstance, Texture, TextureFormat, TextureUse, Vertex, shader,
};
use lactose_rhi_api::{
    AddressMode, BufferCopy, BufferDesc, BufferHandle, BufferState, BufferUsage, CookedShader,
    Device, Extent, Filter, ImageDesc, ImageHandle, ImageMemory, ImageState, ImageUsage,
    MemoryClass, QueueRole, SamplerDesc, ShaderStage, Sharing, StateOn, TimelinePoint,
};
use lactose_task::JobContext;

use crate::common::logged::Logged;
use crate::common::{PATIENCE, TARGET, executor, in_job, key, null_shader, null_shaders, ok};

mod geometry;
mod recovery;
mod skin;

/// The dynamic slots, `D`, and the static, `S`.
const D: u32 = 8;
const S: u32 = 16;

const EXTENT: Extent = Extent { width: 16, height: 16 };

const PROJECTION: Projection = Projection { fov_y: 1.0, near: 0.1, far: 1000.0 };

/// The capacities every test's scene has, but where a test changes one.
fn capacities(arrival_bytes: u32) -> SceneDesc<'static> {
    let mut triangles = [0; Pipeline::COUNT];
    triangles[0] = 4096;
    SceneDesc {
        static_instances: S,
        mesh_records: 64,
        clusters: 64,
        vertices: 512,
        index_bytes: 2048,
        skin_vertices: 64,
        materials: 8,
        textures: 6,
        texture_bytes: 1024,
        entries: 1024,
        triangles,
        skinned_vertices: 64,
        palette_bones: 64,
        arrival_bytes,
        texture_lanes: 1,
        heap: HeapLayout { caller: 2, transients: 2 },
        shaders: None,
    }
}

/// A compute stage null takes, of a push block of `push` bytes.
fn compute(push: u32) -> CookedShader {
    CookedShader { push_bytes: push, ..null_shader(ShaderStage::Compute) }
}

/// The tag's and the vacate's stages, as null takes them.
fn stages() -> [CookedShader; 2] {
    [compute(shader::TAG_PUSH_BYTES), compute(shader::VACATE_PUSH_BYTES)]
}

/// `Renderer::with_scene` on `device` with null's shaders and the scene's, `edit` applied to
/// the capacities first.
fn make(device: Arc<dyn Device>, edit: impl FnOnce(&mut SceneDesc<'_>)) -> Result<Renderer> {
    make_with(device, edit, None)
}

/// `make`, or with `g_buffer` `Renderer::with_g_buffer`.
fn make_with(
    device: Arc<dyn Device>,
    edit: impl FnOnce(&mut SceneDesc<'_>),
    g_buffer: Option<&GBufferDesc<'_>>,
) -> Result<Renderer> {
    make_over(device, D, edit, g_buffer)
}

/// `make_with`, over `dynamic` dynamic slots in place of [`D`].
fn make_over(
    device: Arc<dyn Device>,
    dynamic: u32,
    edit: impl FnOnce(&mut SceneDesc<'_>),
    g_buffer: Option<&GBufferDesc<'_>>,
) -> Result<Renderer> {
    let [scatter, vertex, fragment] = null_shaders();
    let shaders =
        Shaders { scatter: &scatter, vertex: &vertex, fragment: &fragment, target: TARGET };
    // One full pass of every dynamic slot, and the few rows more that a test of `D` writes.
    let rows = dynamic + 56;
    let desc = RendererDesc { instances: dynamic, rows, regions: 2, shaders: Some(shaders) };
    let [tag, vacate] = stages();
    let mut scene = capacities(4096);
    scene.shaders = Some(SceneShaders { tag: &tag, vacate: &vacate, skin: None, cull: None });
    edit(&mut scene);
    match g_buffer {
        Some(g_buffer) => Renderer::with_g_buffer(device, &desc, &scene, g_buffer),
        None => Renderer::with_scene(device, &desc, &scene),
    }
}

/// `make` with no edit, but with `tag` and `vacate` for the scene's stages.
fn make_staged(
    device: Arc<dyn Device>,
    tag: &CookedShader,
    vacate: &CookedShader,
) -> Result<Renderer> {
    let [scatter, vertex, fragment] = null_shaders();
    let shaders =
        Shaders { scatter: &scatter, vertex: &vertex, fragment: &fragment, target: TARGET };
    let desc = RendererDesc { instances: D, rows: 64, regions: 2, shaders: Some(shaders) };
    let scene = SceneDesc {
        shaders: Some(SceneShaders { tag, vacate, skin: None, cull: None }),
        ..capacities(4096)
    };
    Renderer::with_scene(device, &desc, &scene)
}

// ---- Assets made in memory ----

fn id(name: &str) -> AssetId {
    AssetId::from_name(name)
}

fn handle<T: Asset>(name: &str, version: u64, asset: T) -> UntypedHandle {
    UntypedHandle::new(id(name), AssetVersion::from_bits(version).expect("non-zero"), asset)
}

/// A texture of `width` by `height` and `mips` mips, each texel's bytes `fill`.
fn texture(width: u32, height: u32, mips: u32, fill: u8) -> Texture {
    let mut texture =
        Texture { format: TextureFormat::Rgba8Srgb, width, height, mips, texels: Vec::new() };
    texture.texels = vec![fill; texture.bytes() as usize];
    texture
}

const LINEAR: SamplerDesc = SamplerDesc {
    magnify: Filter::Linear,
    minify: Filter::Linear,
    mip: Filter::Linear,
    address_u: AddressMode::ClampToEdge,
    address_v: AddressMode::ClampToEdge,
};

/// A material that samples `base` for its base colour and `normal` for its normal, where
/// given, with a linear sampler, its factors told apart by `tint`.
fn material(base: Option<&str>, normal: Option<&str>, tint: f32) -> Material {
    let mut textures = [None; 4];
    let used = |name: &str| MaterialTexture { texture: AssetRef::new(id(name)), sampler: LINEAR };
    textures[TextureUse::BaseColour.index()] = base.map(used);
    textures[TextureUse::Normal.index()] = normal.map(used);
    Material {
        surface: 0,
        base_colour: [tint, 0.5, 0.25, 1.0],
        emissive: [0.0; 3],
        alpha_cutoff: 0.5,
        metallic: 0.0,
        roughness: 1.0,
        normal_scale: 1.0,
        occlusion: 1.0,
        textures,
    }
}

/// A mesh of one level and one part of `clusters` clusters, each a quad of four vertices
/// and two triangles, their materials `materials` in turn, its vertices told apart by
/// `tint`.
fn mesh(materials: &[&str], clusters: u32, tint: f32) -> Mesh {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for cluster in 0..clusters {
        let at = cluster as f32 * 0.01 + tint * 0.001;
        for (x, y) in [(0.0, 0.0), (0.5, 0.0), (0.5, 0.5), (0.0, 0.5)] {
            vertices.push(Vertex {
                position: [x + at, y, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [x, y],
            });
        }
        indices.extend([0, 1, 2, 0, 2, 3]);
    }
    let count = materials.len() as u32;
    Mesh {
        radius: 2.0,
        bones: 0,
        levels: vec![MeshLevel { switch: 0.0, parts: 1 }],
        parts: vec![MeshPart { pipeline: Pipeline::new(0).expect("no axis"), clusters }],
        clusters: (0..clusters)
            .map(|cluster| MeshCluster { vertices: 4, triangles: 2, material: cluster % count })
            .collect(),
        materials: materials.iter().map(|name| AssetRef::new(id(name))).collect(),
        vertices,
        indices,
        skin: Vec::new(),
    }
}

/// A block of `count` instances of `meshes` in turn, a cell apart along x.
fn block(meshes: &[&str], count: u32) -> StaticBlock {
    let mut sorted: Vec<AssetId> = meshes.iter().map(|name| id(name)).collect();
    sorted.sort();
    let instance = |index: u32| StaticInstance {
        transform: RenderTransform {
            position: RenderPosition {
                cell: [index.cast_signed(), 0, 0],
                offset: [0.25, 0.0, 0.0],
            },
            rotation: [0.0, 0.0, 0.0, 1.0],
        },
        mesh: index % meshes.len() as u32,
        scale: 1.0 + index as f32 / 8.0,
    };
    StaticBlock {
        meshes: sorted.into_iter().map(AssetRef::new).collect(),
        instances: (0..count).map(instance).collect(),
    }
}

/// A region's closed set, named after `tag`: a texture of `texels` bytes, a material that
/// samples it, a mesh of `clusters` clusters and a block of `count` instances of it.
fn set(tag: &str, clusters: u32, count: u32) -> Vec<UntypedHandle> {
    let names = ["tex", "mat", "mesh", "block"].map(|what| format!("{tag}-{what}"));
    let mut assets = vec![
        handle(&names[0], 1, texture(2, 2, 2, 7)),
        handle(&names[1], 1, material(Some(&names[0]), None, 0.5)),
        handle(&names[2], 1, mesh(&[&names[1]], clusters, 1.0)),
    ];
    if count > 0 {
        assets.push(handle(&names[3], 1, block(&[&names[2]], count)));
    }
    assets
}

fn arrival(region: u64, assets: &[UntypedHandle]) -> RegionArrival<'_> {
    RegionArrival { region: RegionId(region), assets }
}

// ---- Frames, read back ----

/// The buffers a frame reads back, by `SceneFrame`'s order, then the place and turn streams.
const TABLES: usize = 8;

/// What a frame left: each table and stream read back after it, the lines it recorded,
/// and whether its plan was compiled fresh.
struct Frame {
    tables: Vec<Vec<u8>>,
    lines: Vec<String>,
    fresh: bool,
    /// The heap's writes and clears from the frame's `open` to its `prepare`'s return.
    heap: Vec<String>,
    /// The tags the frame wrote, `(slot, mesh)` in dispatch order.
    tags: Vec<(u32, u32)>,
}

impl Frame {
    /// The copies of the arrivals pass: every copy but the readback's.
    fn copies(&self, readbacks: &[String]) -> Vec<String> {
        let ours = |line: &String| readbacks.iter().any(|readback| line.contains(readback));
        let copy = |line: &&String| line.starts_with("copy_buffer");
        self.lines.iter().filter(copy).filter(|line| !ours(line)).cloned().collect()
    }

    /// The vacates recorded, `(first, length)` each dispatch.
    fn vacates(&self) -> Vec<(u32, u32)> {
        let pushed = self.lines.iter().filter_map(|line| line.strip_prefix("push_bytes 8 "));
        pushed.map(bytes).map(|bytes| (word(&bytes, 0), word(&bytes, 1))).collect()
    }

    /// The tag dispatches recorded: the tag buffer's `Debug`, the first entry's offset and
    /// the count.
    fn tag_dispatches(&self) -> Vec<(String, u64, u32)> {
        let mut out = Vec::new();
        for (at, line) in self.lines.iter().enumerate() {
            let Some(pushed) = line.strip_prefix("push_bytes 16 ") else { continue };
            let address = self.lines[..at]
                .iter()
                .rev()
                .find_map(|line| line.strip_prefix("push_address 8 "))
                .expect("a tag dispatch pushes its entries' address");
            let (buffer, offset) = address.rsplit_once(' ').expect("a buffer and an offset");
            let offset = offset.parse().expect("an offset");
            out.push((buffer.to_owned(), offset, word(&bytes(pushed), 0)));
        }
        out
    }

    /// The tags of the frame, `(slot, mesh)` in dispatch order, from the bytes the host
    /// wrote to the tag buffer, read before a later frame writes it again.
    fn read_tags(&self, device: &Logged) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for (buffer, offset, count) in self.tag_dispatches() {
            let written = device.written_to(&buffer);
            for entry in 0..u64::from(count) {
                let at = (offset + 16 * entry) as usize;
                let bytes = &written[at..at + 16];
                out.push((word(bytes, 0), word(bytes, 1)));
            }
        }
        out
    }
}

/// A logged line's bytes, `[a, b, ...]`.
fn bytes(list: &str) -> Vec<u8> {
    let list = list.trim().trim_start_matches('[').trim_end_matches(']');
    list.split(", ").map(|byte| byte.parse().expect("a byte")).collect()
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[4 * at..4 * at + 4].try_into().expect("four bytes"))
}

fn on<S>(state: S) -> StateOn<S> {
    StateOn { state, queue: QueueRole::Graphics }
}

/// A renderer with a scene on a logged null, a graph, a target and a readback for each of
/// [`TABLES`].
struct Rig {
    device: Arc<Logged>,
    renderer: Renderer,
    graph: RenderGraph,
    target: ImageHandle,
    input: LatestSample,
    readbacks: Vec<(BufferHandle, u64)>,
    plans: u32,
    /// The rows of the next frame's server pass.
    rows: Option<(u32, Vec<InstanceRow>)>,
    /// The boom the next frame latches.
    boom: f32,
    /// The fraction the next frame is declared at.
    fraction: f32,
    /// What the next frame calls between its `open` and its `prepare`: its lights.
    before_prepare: Option<BeforePrepare>,
}

/// What a frame calls between its `open` and its `prepare`.
type BeforePrepare = Box<dyn FnOnce(&mut Renderer)>;

impl Rig {
    fn new(edit: impl FnOnce(&mut SceneDesc<'_>)) -> Self {
        Self::on(Logged::new(), edit)
    }

    fn on(device: Arc<Logged>, edit: impl FnOnce(&mut SceneDesc<'_>)) -> Self {
        Self::made(device, edit, None)
    }

    /// A rig of `make_with`'s renderer.
    fn made(
        device: Arc<Logged>,
        edit: impl FnOnce(&mut SceneDesc<'_>),
        g_buffer: Option<&GBufferDesc<'_>>,
    ) -> Self {
        Self::made_over(device, D, edit, g_buffer)
    }

    /// A rig of `make_over`'s renderer.
    fn made_over(
        device: Arc<Logged>,
        dynamic: u32,
        edit: impl FnOnce(&mut SceneDesc<'_>),
        g_buffer: Option<&GBufferDesc<'_>>,
    ) -> Self {
        let mut sized = [0; TABLES];
        let made = make_over(
            device.clone(),
            dynamic,
            |desc| {
                edit(desc);
                sized = sizes(dynamic, desc);
            },
            g_buffer,
        );
        let renderer = ok(made);
        let readbacks = sized
            .iter()
            .map(|&size| {
                let desc = BufferDesc {
                    label: "scene, read back",
                    size,
                    usage: BufferUsage::COPY_DESTINATION,
                    memory: MemoryClass::Readback,
                    sharing: Sharing::Exclusive,
                };
                (device.create_buffer(&desc).expect("a readback"), size)
            })
            .collect();
        let target = device
            .create_image(&ImageDesc {
                label: "target",
                format: TARGET,
                extent: EXTENT,
                mips: 1,
                layers: 1,
                usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
                memory: ImageMemory::Own,
                sharing: Sharing::Exclusive,
            })
            .expect("a target");
        let graph =
            RenderGraph::new(device.clone(), &GraphDesc { jobs: 2, plans: 4 }).expect("a graph");
        // The defaults' slots, written at `with_scene`: a frame's heap is its own.
        assert_eq!(device.take_heap().len(), 2);
        Self {
            device,
            renderer,
            graph,
            target,
            input: LatestSample::new(),
            readbacks,
            plans: 0,
            rows: None,
            boom: 4.0,
            fraction: 1.0,
            before_prepare: None,
        }
    }

    /// The `Debug` of each readback, as the log names it.
    fn readback_names(&self) -> Vec<String> {
        self.readbacks.iter().map(|(buffer, _)| format!("{buffer:?} ")).collect()
    }

    /// Opens a region, waiting for the point that frees one.
    fn open(&mut self) {
        loop {
            match self.renderer.open().expect("a timeline value") {
                Opened::Ready => return,
                Opened::Wait(point) => {
                    assert!(self.device.wait_timeline(point, PATIENCE).expect("a wait"));
                }
                Opened::Unsubmitted => panic!("no frame of these tests is left torn"),
            }
        }
    }

    /// Opens, prepares, declares with every table read back, records, latches and
    /// submits a frame, then waits for it and reads back.
    fn frame(&mut self, ctx: &mut JobContext<'_>) -> Result<Frame> {
        self.frame_with(ctx, |_| {})
    }

    /// `frame`, with `between` called after `prepare` and before `declare`.
    fn frame_with(
        &mut self,
        ctx: &mut JobContext<'_>,
        between: impl FnOnce(&mut Renderer),
    ) -> Result<Frame> {
        let (point, fresh, heap) = self.submit(ctx, between, None)?;
        assert!(self.device.wait_timeline(point, PATIENCE).expect("a wait"));
        let mut tables = Vec::new();
        for &(buffer, size) in &self.readbacks {
            let mut bytes = Vec::new();
            self.device.invalidate_buffer(buffer, 0, size)?;
            self.device.read_buffer(buffer, 0, size, &mut |read| bytes.extend_from_slice(read))?;
            tables.push(bytes);
        }
        let lines = self.device.take_submitted().concat();
        let late = self.device.take_heap();
        assert!(late.is_empty(), "the heap changed after `prepare`: {late:?}");
        let mut frame = Frame { tables, lines, fresh, heap, tags: Vec::new() };
        frame.tags = frame.read_tags(&self.device);
        Ok(frame)
    }

    /// Opens, prepares, calls `between`, declares with every table read back and the
    /// target's import waiting for `ready`, records, latches and submits a frame; its
    /// point, whether its plan was fresh, and the heap's calls at its `prepare`.
    fn submit(
        &mut self,
        ctx: &mut JobContext<'_>,
        between: impl FnOnce(&mut Renderer),
        ready: Option<TimelinePoint>,
    ) -> Result<(TimelinePoint, bool, Vec<String>)> {
        self.open();
        if let Some((tick, rows)) = self.rows.take() {
            crate::common::world_pass(&self.renderer, WorldKind::Server, Tick(tick), true, &rows);
        }
        if let Some(call) = self.before_prepare.take() {
            call(&mut self.renderer);
        }
        self.device.take_submitted();
        self.renderer.prepare()?;
        let heap = self.device.take_heap();
        between(&mut self.renderer);
        let view = (self.target, self.fraction);
        let recorded = record(&self.renderer, &mut self.graph, view, &self.readbacks, ready, ctx);
        let (recorded, fresh) = match recorded {
            Ok(recorded) => recorded,
            Err(error) => {
                self.renderer.torn();
                return Err(error);
            }
        };
        self.plans += u32::from(fresh);
        let latch = CameraLatch {
            pivot: RenderPosition::default(),
            input: &self.input,
            boom: self.boom,
            projection: PROJECTION,
        };
        self.renderer.latch(&latch)?;
        let point = match self.graph.submit(recorded) {
            Ok(point) => point,
            Err(error) => {
                self.renderer.torn();
                return Err(error);
            }
        };
        self.renderer.submitted(point);
        Ok((point, fresh, heap))
    }

    /// A frame prepared and then torn, as a frame whose submit failed is.
    fn torn_frame(&mut self) {
        self.open();
        ok(self.renderer.prepare());
        self.renderer.torn();
    }

    /// Frames until nothing is pending, at most `most`; the frames.
    fn carry(&mut self, ctx: &mut JobContext<'_>, most: usize) -> Vec<Frame> {
        let mut frames = Vec::new();
        loop {
            frames.push(ok(self.frame(ctx)));
            if self.renderer.scene_stats().pending == 0 {
                return frames;
            }
            assert!(frames.len() < most, "carried within {most} frames");
        }
    }

    /// The instance rows of dynamic instances `(n, mesh)`, which a server pass writes after
    /// the next frame's `open`.
    fn dynamic(&mut self, tick: u32, instances: &[(u64, &str)]) {
        let rows: Vec<InstanceRow> = instances
            .iter()
            .map(|&(n, mesh)| InstanceRow {
                key: key(n),
                mesh: AssetRef::new(id(mesh)),
                transform: RenderTransform {
                    position: RenderPosition { cell: [0; 3], offset: [n as f32, 0.0, 0.0] },
                    rotation: [0.0, 0.0, 0.0, 1.0],
                },
                no_interpolate: false,
            })
            .collect();
        self.rows = Some((tick, rows));
    }
}

/// Declares a frame of `renderer` with every table read back into `readbacks`, compiles and
/// records it; and whether its plan was fresh.
fn record(
    renderer: &Renderer,
    graph: &mut RenderGraph,
    (image, fraction): (ImageHandle, f32),
    readbacks: &[(BufferHandle, u64)],
    ready: Option<TimelinePoint>,
    ctx: &mut JobContext<'_>,
) -> Result<(RecordedFrame, bool)> {
    let mut decl = FrameDecl::new(1);
    let target = decl.import_image(&ImageImport {
        label: "target",
        image,
        mips: 1,
        layers: 1,
        sharing: Sharing::Exclusive,
        initial: on(ImageState::Undefined),
        last: on(ImageState::CopySource),
        handoff: None,
        ready,
    });
    let outs: Vec<BufferId> = readbacks
        .iter()
        .map(|&(buffer, _)| {
            decl.import_buffer(&BufferImport {
                label: "scene, read back",
                buffer,
                sharing: Sharing::Exclusive,
                initial: on(BufferState::Undefined),
                last: on(BufferState::HostRead),
                ready: None,
            })
        })
        .collect();
    let view = FrameView { target, extent: EXTENT, fraction };
    let declared = renderer.declare(&mut decl, &view)?;
    let scene = declared.scene.expect("a renderer with a scene");
    let sources = [
        scene.meshes,
        scene.clusters,
        scene.vertices,
        scene.indices,
        scene.skins,
        scene.materials,
        declared.places,
        declared.turns,
    ];
    let copies: Vec<(BufferId, BufferId, u64)> = sources
        .iter()
        .zip(&outs)
        .zip(readbacks)
        .map(|((&source, &out), &(_, size))| (source, out, size))
        .collect();
    let pass = CopyPassDecl {
        label: "scene, read back",
        image_sources: &[],
        image_destinations: &[],
        buffer_sources: &sources,
        buffer_destinations: &outs,
    };
    decl.copy_pass(&pass, move |copy| {
        for &(source, out, size) in &copies {
            let all = BufferCopy { source_offset: 0, destination_offset: 0, size };
            copy.copy_buffer(source, out, &[all]);
        }
    });
    let compiled = graph.compile(decl)?;
    let fresh = compiled.fresh();
    Ok((graph.record(compiled, ctx)?, fresh))
}

/// The bytes of each of [`TABLES`] for `dynamic` slots and the capacities of `scene`.
fn sizes(dynamic: u32, scene: &SceneDesc<'_>) -> [u64; TABLES] {
    let lines = u64::from(dynamic + scene.static_instances);
    // A table of no capacity is four bytes, the seed's ("A frame with a scene").
    [
        (u64::from(scene.mesh_records) * 16).max(4),
        (u64::from(scene.clusters) * 24).max(4),
        (u64::from(scene.vertices) + u64::from(shader::CLUSTER_VERTICES)) * 32,
        u64::from(scene.index_bytes).max(4),
        (u64::from(scene.skin_vertices) * 8).max(4),
        (u64::from(scene.materials) * u64::from(MaterialRecord::BYTES)).max(4),
        lines * u64::from(InstancePlace::BYTES),
        lines * u64::from(InstanceTurn::BYTES),
    ]
}

/// Runs `body` in a job of a fresh executor.
fn run(body: impl FnOnce(&mut JobContext<'_>) + Send + 'static) {
    let executor = executor(2);
    in_job(&executor, body);
    executor.shutdown();
}

/// Every pool's four counts, by `Pool::ALL`.
fn pools(report: &MemoryReport) -> Vec<(u64, u64, u64, u64)> {
    Pool::ALL
        .iter()
        .map(|&pool| {
            let at = report.pool(pool);
            (at.capacity, at.used, at.peak, at.refused)
        })
        .collect()
}

/// The pools a region's arrival and departure count in: all but the samplers', whose
/// entries are kept until the renderer is dropped, and the arrival buffer's and the
/// lights', each a frame's.
fn held(pool: Pool) -> bool {
    !matches!(pool, Pool::Samplers | Pool::ArrivalBytes | Pool::Lights)
}

/// The `used` of every pool a region counts in.
fn used(report: &MemoryReport) -> Vec<u64> {
    Pool::ALL.iter().filter(|&&pool| held(pool)).map(|&pool| report.pool(pool).used).collect()
}

// ---- `with_scene`'s refusals, and nothing left made ----

/// An edit of the capacities.
type Edit = fn(&mut SceneDesc<'_>);

/// An edit of the capacities that captures.
type EditWith = dyn Fn(&mut SceneDesc<'_>);

/// Each of `with_scene`'s refusals is its kind, names its field, and comes before the
/// device's first create: a refusal after one, even one that destroys what it made, fails.
#[test]
fn each_of_with_scenes_refusals_is_its_kind_and_leaves_nothing_made() {
    let invalid: [(&str, Edit); 9] = [
        ("index_bytes", |scene| scene.index_bytes = 6),
        ("arrival_bytes", |scene| scene.arrival_bytes = 6),
        ("arrival_bytes", |scene| scene.arrival_bytes = 0),
        // The multiple of four below the largest unit a frame carries whole.
        ("arrival_bytes", |scene| scene.arrival_bytes = SceneDesc::LARGEST_WHOLE_UNIT - 4),
        ("entries", |scene| scene.entries = shader::ENTRIES_MAX + 1),
        ("triangles", |scene| scene.triangles = [0; Pipeline::COUNT]),
        ("textures", |scene| scene.textures = 1),
        ("texture_bytes", |scene| scene.texture_bytes = 7),
        ("texture_lanes", |scene| scene.texture_lanes = 0),
    ];
    for (field, edit) in invalid {
        let device = Logged::new();
        let made = make(device.clone(), edit);
        let refused = made.err().expect("refused");
        assert_eq!(refused.kind(), ErrorKind::InvalidData, "{field}: {refused}");
        assert!(refused.to_string().contains(field), "{field}: {refused}");
        assert_eq!((device.live(), device.creates()), ([0; 5], 0), "{field}");
    }
    // A stage held to its push block, its workgroup, no heap and no constant.
    let stage_edits: [fn(&mut CookedShader); 4] = [
        |stage| stage.push_bytes += 8,
        |stage| stage.workgroup = Some([32, 1, 1]),
        |stage| {
            stage.heap = Some(lactose_rhi_api::HeapUse {
                form: lactose_rhi_api::HeapForm::FixedArray,
                set: lactose_rhi_api::HEAP_SET,
                arrays: Vec::new(),
            });
        },
        |stage| {
            stage.constants = vec![lactose_rhi_api::ConstantSlot {
                id: 0,
                ty: lactose_rhi_api::ConstantType::Float,
            }];
        },
    ];
    for (at, edit) in stage_edits.iter().enumerate() {
        for which in 0..2 {
            let device = Logged::new();
            let [mut tag, mut vacate] = stages();
            edit(if which == 0 { &mut tag } else { &mut vacate });
            let made = make_staged(device.clone(), &tag, &vacate);
            let refused = made.err().expect("refused");
            assert_eq!(refused.kind(), ErrorKind::InvalidData, "edit {at} of stage {which}");
            assert_eq!((device.live(), device.creates()), ([0; 5], 0));
        }
    }
    // The scene's shaders with none for the renderer.
    let device = Logged::new();
    let [tag, vacate] = stages();
    let scene = SceneDesc {
        shaders: Some(SceneShaders { tag: &tag, vacate: &vacate, skin: None, cull: None }),
        ..capacities(4096)
    };
    let desc = RendererDesc { instances: D, rows: 64, regions: 2, shaders: None };
    let refused = Renderer::with_scene(device.clone(), &desc, &scene).err().expect("refused");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert!(refused.to_string().contains("shaders"));
    assert_eq!((device.live(), device.creates()), ([0; 5], 0));

    let heap_slots = Logged::new().capabilities().heap_slots;
    let unsupported: [(&str, Box<EditWith>); 4] = [
        (
            "the heap past the device's slots",
            Box::new(move |scene| scene.textures = heap_slots - scene.heap.texture_first() + 1),
        ),
        (
            "the heap reaching 2^24",
            Box::new(|scene| {
                scene.heap.transients = (1 << 24) - scene.heap.caller - scene.textures;
            }),
        ),
        (
            "2^32 compacted indices",
            Box::new(|scene| {
                scene.triangles[0] = u32::MAX / 3;
                scene.triangles[1] = 1;
            }),
        ),
        ("D + S past u32", Box::new(|scene| scene.static_instances = u32::MAX - D + 1)),
    ];
    for (what, edit) in unsupported {
        let device = Logged::claiming(1 << 25);
        if what == "the heap past the device's slots" {
            let device = Logged::new();
            let refused = make(device.clone(), &edit).err().expect("refused");
            assert_eq!(refused.kind(), ErrorKind::Unsupported, "{what}: {refused}");
            assert_eq!((device.live(), device.creates()), ([0; 5], 0));
            // One slot fewer is taken.
            let taken = make(device.clone(), |scene| {
                edit(scene);
                scene.textures -= 1;
            });
            assert!(taken.is_ok(), "{what}, one fewer: {:?}", taken.err());
            continue;
        }
        let refused = make(device.clone(), &edit).err().expect("refused");
        assert_eq!(refused.kind(), ErrorKind::Unsupported, "{what}: {refused}");
        assert_eq!((device.live(), device.creates()), ([0; 5], 0), "{what}");
    }
}

#[test]
fn a_device_error_at_any_create_of_with_scene_leaves_nothing_made() {
    let device = Logged::new();
    let renderer = ok(make(device.clone(), |_| {}));
    let creates = device.creates();
    let live = device.live();
    assert!(live.iter().all(|&count| count > 0), "{live:?}");
    drop(renderer);
    assert_eq!(device.live(), [0; 5], "the drop destroys everything");
    let heap = device.take_heap();
    let first = capacities(0).heap.texture_first();
    let image = |line: &String| line.rsplit_once(' ').map(|(_, image)| image.to_owned());
    assert_eq!(heap[2..], [format!("clear {first}"), format!("clear {}", first + 1)]);
    assert!(
        heap[..2].iter().all(|line| line.starts_with("write"))
            && image(&heap[0]) != image(&heap[1]),
        "{heap:?}"
    );
    assert!(
        heap[0].starts_with(&format!("write {first} "))
            && heap[1].starts_with(&format!("write {} ", first + 1))
    );
    for at in 1..=creates {
        let device = Logged::new();
        device.fail_at(Some(at));
        let refused = make(device.clone(), |_| {}).err().expect("the create fails");
        assert_eq!(refused.kind(), ErrorKind::ResourceExhausted, "create {at}");
        assert_eq!(device.live(), [0; 5], "create {at} of {creates}");
        assert!(device.take_heap().is_empty(), "no slot written before the last create");
    }
}

// ---- Reading the tables back ----

/// Each of [`TABLES`] by its place in a frame's readback.
const MESHES: usize = 0;
const CLUSTERS: usize = 1;
const VERTICES: usize = 2;
const INDICES: usize = 3;
const MATERIALS: usize = 5;
const PLACES: usize = 6;
const TURNS: usize = 7;

/// A span of a table, `(table, bytes)`.
type Span = (usize, std::ops::Range<usize>);

/// What a mesh whose record is `mesh` in `tables` spans of them: its records, clusters,
/// vertices and indices and its materials' records; and the heap slots its materials name.
/// The tests' meshes are quads, four vertices to a cluster.
fn mesh_spans(tables: &[Vec<u8>], mesh: u32) -> (Vec<Span>, Vec<u32>) {
    let records = &tables[MESHES];
    let record = |index: u32, field: usize| word(&records[index as usize * 16..], field);
    let levels = record(mesh, 1);
    let at = mesh as usize * 16;
    let mut spans = vec![(MESHES, at..at + 16 * (1 + levels as usize))];
    let mut slots = Vec::new();
    for level in mesh + 1..=mesh + levels {
        let (first, parts) = (record(level, 1), record(level, 2));
        spans.push((MESHES, first as usize * 16..(first + parts) as usize * 16));
        for part in first..first + parts {
            let (first, count) = (record(part, 1), record(part, 2));
            spans.push((CLUSTERS, first as usize * 24..(first + count) as usize * 24));
            for cluster in first..first + count {
                let cluster = &tables[CLUSTERS][cluster as usize * 24..];
                let (vertex, index) = (word(cluster, 0) as usize, word(cluster, 1) as usize);
                spans.push((VERTICES, vertex * 32..(vertex + 4) * 32));
                spans.push((INDICES, index..index + 3 * word(cluster, 3) as usize));
                let material = word(cluster, 4) as usize * 72;
                spans.push((MATERIALS, material..material + 72));
                let words = &tables[MATERIALS][material + 48..];
                slots.extend((0..4).map(|usage| word(words, usage) & 0xff_ffff));
            }
        }
    }
    (spans, slots)
}

/// What a frame's readback must hold of the arrivals carried so far, against a reference,
/// the tables of the same calls carried whole: "The order carried".
struct Invariant {
    /// Each slot's image, from the heap's writes so far.
    slots: BTreeMap<u32, String>,
    /// The images a copy has filled so far.
    filled: BTreeSet<String>,
    /// The two defaults' slots, written at `with_scene`.
    defaults: [u32; 2],
}

impl Invariant {
    fn new() -> Self {
        let first = capacities(0).heap.texture_first();
        Self { slots: BTreeMap::new(), filled: BTreeSet::new(), defaults: [first, first + 1] }
    }

    /// Asserts that every `LIVE` static line, with its turn line, and every mesh a tag of
    /// the frame names, is whole in `frame`: their spans equal the reference's, and each
    /// slot their materials name is a default's or holds an image a copy has filled.
    /// Returns the meshes the lines and the tags name.
    fn check(&mut self, frame: &Frame, tags: &[(u32, u32)], reference: &[Vec<u8>]) -> Vec<u32> {
        for line in &frame.heap {
            let mut words = line.split(' ');
            match (words.next(), words.next(), words.next()) {
                (Some("write"), Some(slot), Some(image)) => {
                    self.slots.insert(slot.parse().expect("a slot"), image.to_owned());
                }
                (Some("clear"), Some(slot), None) => {
                    self.slots.remove(&slot.parse().expect("a slot"));
                }
                _ => panic!("a heap line: {line}"),
            }
        }
        for line in &frame.lines {
            if let Some(copy) = line.strip_prefix("copy_buffer_to_image ") {
                let image = copy.split(' ').nth(1).expect("a destination");
                self.filled.insert(image.to_owned());
            }
        }
        let mut meshes = Vec::new();
        let lines = frame.tables[PLACES].len() / 64;
        for slot in D as usize..lines {
            let place = &frame.tables[PLACES][slot * 64..(slot + 1) * 64];
            if word(place, 14) & InstancePlace::LIVE == 0 {
                continue;
            }
            assert_eq!(place, &reference[PLACES][slot * 64..(slot + 1) * 64], "slot {slot}");
            let turn = slot * 32..(slot + 1) * 32;
            assert_eq!(frame.tables[TURNS][turn.clone()], reference[TURNS][turn], "slot {slot}");
            meshes.push(word(place, 13));
        }
        let tagged = tags.iter().map(|&(_, mesh)| mesh);
        meshes.extend(tagged.filter(|&mesh| mesh != InstancePlace::NO_MESH));
        meshes.sort_unstable();
        meshes.dedup();
        for &mesh in &meshes {
            let (spans, slots) = mesh_spans(reference, mesh);
            for (table, span) in spans {
                assert_eq!(
                    frame.tables[table][span.clone()],
                    reference[table][span.clone()],
                    "mesh {mesh}: table {table} at {span:?}"
                );
            }
            for slot in slots {
                if self.defaults.contains(&slot) {
                    continue;
                }
                let image = self.slots.get(&slot);
                let image = image.unwrap_or_else(|| panic!("mesh {mesh}: slot {slot} unwritten"));
                assert!(self.filled.contains(image), "mesh {mesh}: slot {slot}'s image unfilled");
            }
        }
        meshes
    }
}

// ---- `admit`'s refusals, and a refusal is whole ----

/// A skin of `vertices` vertices, each held by bone zero.
fn skin(vertices: usize) -> Vec<SkinVertex> {
    vec![SkinVertex { joints: [0; 4], weights: [255, 0, 0, 0] }; vertices]
}

/// A mesh of `triangles` triangles in clusters of [`shader::CLUSTER_TRIANGLES`], three
/// vertices each, of `material`.
fn many(material: &str, triangles: u32) -> Mesh {
    let mut mesh = mesh(&[material], 0, 0.0);
    let mut left = triangles;
    while left > 0 {
        let count = left.min(shader::CLUSTER_TRIANGLES);
        mesh.clusters.push(MeshCluster { vertices: 3, triangles: count, material: 0 });
        let corner = |(x, y)| Vertex { position: [x, y, 0.0], normal: [0.0, 0.0, 1.0], uv: [x, y] };
        mesh.vertices.extend([(0.0, 0.0), (0.5, 0.0), (0.0, 0.5)].map(corner));
        mesh.indices.extend((0..count).flat_map(|_| [0, 1, 2]));
        left -= count;
    }
    mesh.parts[0].clusters = mesh.clusters.len() as u32;
    mesh
}

/// `count` meshes of one cluster of `vertices` vertices, named `{tag}{n}`, with bones or not.
fn wide(tag: &str, count: u32, vertices: u32, bones: bool) -> Vec<UntypedHandle> {
    let mut wide = many("r1-mat", 1);
    wide.clusters[0].vertices = vertices;
    wide.vertices = vec![wide.vertices[0]; vertices as usize];
    if bones {
        wide.bones = 1;
        wide.skin = skin(vertices as usize);
        wide.parts[0].pipeline = Pipeline::new(Pipeline::SKINNED).expect("an axis");
    }
    (0..count).map(|at| handle(&format!("{tag}{at}"), 1, wide.clone())).collect()
}

/// `assets` and region 1's texture, material and mesh, which they name.
fn r1(assets: impl IntoIterator<Item = UntypedHandle>) -> Vec<UntypedHandle> {
    set("r1", 1, 0).into_iter().chain(assets).collect()
}

/// The arrival tests' capacities: `capacities`, with room for sixteen materials.
fn roomy(scene: &mut SceneDesc<'_>) {
    scene.materials = 16;
}

#[test]
fn each_of_admits_refusals_is_its_kind_and_whole() {
    // On a renderer with no scene.
    let [scatter, vertex, fragment] = null_shaders();
    let shaders =
        Shaders { scatter: &scatter, vertex: &vertex, fragment: &fragment, target: TARGET };
    let desc = RendererDesc { instances: D, rows: 64, regions: 2, shaders: Some(shaders) };
    let mut plain = ok(Renderer::new(Logged::new(), &desc));
    let refused = plain.admit(&arrival(1, &set("a", 1, 1))).expect_err("no scene");
    assert_eq!(refused.kind(), ErrorKind::Unsupported);

    // Each case: what it admits beside region 1's set, and the kind it is refused with. The
    // samplers' pool has none: 32 descriptions exist, and the table holds 32.
    type Case = (&'static str, ErrorKind, fn() -> Vec<UntypedHandle>);
    let cases: [Case; 21] = [
        ("a surface", ErrorKind::Unsupported, || {
            let mut material = material(None, None, 0.5);
            material.surface = 1;
            vec![handle("m", 1, material)]
        }),
        ("a texture past `arrival_bytes`", ErrorKind::Unsupported, || {
            vec![handle("t", 1, texture(64, 64, 1, 1))]
        }),
        ("the region held", ErrorKind::InvalidData, Vec::new),
        ("a set not closed", ErrorKind::InvalidData, || {
            // Region 1 holds `r1-tex`, but a set names every asset it uses.
            vec![handle("m", 1, material(Some("r1-tex"), None, 0.5))]
        }),
        ("a set not closed: a mesh's material", ErrorKind::InvalidData, || {
            vec![handle("m", 1, mesh(&["r1-mat"], 1, 0.0))]
        }),
        ("a set not closed: the block's mesh", ErrorKind::InvalidData, || {
            vec![handle("b", 1, block(&["r1-mesh"], 1))]
        }),
        ("an asset twice", ErrorKind::InvalidData, || {
            let twice = material(None, None, 0.5);
            vec![handle("m", 1, twice), handle("m", 1, twice)]
        }),
        ("two blocks", ErrorKind::InvalidData, || {
            r1([handle("b1", 1, block(&["r1-mesh"], 1)), handle("b2", 1, block(&["r1-mesh"], 1))])
        }),
        ("a block naming a mesh with bones", ErrorKind::InvalidData, || {
            let mut boned = wide("boned", 1, 4, true);
            boned.push(handle("b", 1, block(&["boned0"], 1)));
            r1(boned)
        }),
        ("a `validate` refusal", ErrorKind::InvalidData, || {
            let mut bad = mesh(&["r1-mat"], 1, 0.0);
            bad.radius = f32::NAN;
            r1([handle("bad", 1, bad)])
        }),
        ("a version", ErrorKind::VersionMismatch, || {
            // Beside a mesh new to the scene, which a check after the pools would reserve.
            let mut assets = set("r1", 1, 0);
            assets[2] = handle("r1-mesh", 2, mesh(&["r1-mat"], 1, 0.0));
            assets.push(handle("new", 1, mesh(&["r1-mat"], 2, 0.0)));
            assets
        }),
        ("static slots", ErrorKind::ResourceExhausted, || {
            r1([handle("b", 1, block(&["r1-mesh"], S))])
        }),
        ("mesh records", ErrorKind::ResourceExhausted, || {
            r1((0..21).map(|at| handle(&format!("m{at}"), 1, mesh(&["r1-mat"], 1, 0.0))))
        }),
        ("clusters", ErrorKind::ResourceExhausted, || {
            r1([handle("m", 1, mesh(&["r1-mat"], 64, 0.0))])
        }),
        ("vertices", ErrorKind::ResourceExhausted, || r1(wide("w", 4, 128, false))),
        ("index bytes", ErrorKind::ResourceExhausted, || {
            r1([handle("m", 1, many("r1-mat", 11 * shader::CLUSTER_TRIANGLES))])
        }),
        ("skin vertices", ErrorKind::ResourceExhausted, || r1(wide("w", 1, 65, true))),
        ("materials", ErrorKind::ResourceExhausted, || {
            (0..16).map(|at| handle(&format!("m{at}"), 1, material(None, None, 0.5))).collect()
        }),
        ("textures", ErrorKind::ResourceExhausted, || {
            (0..4).map(|at| handle(&format!("t{at}"), 1, texture(1, 1, 1, 1))).collect()
        }),
        ("texture bytes", ErrorKind::ResourceExhausted, || {
            vec![handle("t", 1, texture(16, 16, 1, 1))]
        }),
        ("two pools, and an image made before them", ErrorKind::ResourceExhausted, || {
            vec![
                handle("t", 1, texture(2, 2, 1, 1)),
                handle("mt", 1, material(Some("t"), None, 0.5)),
                handle("m", 1, mesh(&["mt"], 64, 0.0)),
                handle("b", 1, block(&["m"], S)),
            ]
        }),
    ];
    run(move |ctx| {
        for (what, kind, assets) in cases {
            let mut rig = Rig::new(roomy);
            ok(rig.renderer.admit(&arrival(1, &set("r1", 1, 1))));
            rig.carry(ctx, 8);
            let before = ok(rig.frame(ctx)).tables;
            let report = rig.renderer.memory();
            // A renderer with no lighting holds no light: the pool is in the report, empty.
            assert_eq!(pools(&report)[Pool::Lights as usize], (0, 0, 0, 0));
            let stats = rig.renderer.scene_stats();
            let live = rig.device.live();
            let assets = assets();
            let region = if what == "the region held" { 1 } else { 2 };
            let refused = rig.renderer.admit(&arrival(region, &assets)).expect_err(what);
            assert_eq!(refused.kind(), kind, "{what}: {refused}");
            let after = rig.renderer.memory();
            let mut expected = pools(&report);
            let mut named = None;
            for (&pool, counts) in Pool::ALL.iter().zip(&mut expected) {
                let now = after.pool(pool).refused;
                // A pool that could not hold the arrival counts one refusal, and only then.
                if now == counts.3 + 1 && kind == ErrorKind::ResourceExhausted {
                    named = named.or(Some(pool));
                    counts.3 = now;
                }
            }
            assert_eq!(pools(&after), expected, "{what}: the pools as they were");
            if kind == ErrorKind::ResourceExhausted {
                let named = named.expect("a pool counted");
                assert!(refused.to_string().contains(&format!("{named:?}")), "{what}: {refused}");
            }
            let mut stats_after = rig.renderer.scene_stats();
            assert_eq!(stats_after.refused, stats.refused + 1, "{what}");
            stats_after.refused = stats.refused;
            assert_eq!(stats_after, stats, "{what}");
            let mut live_after = rig.device.live();
            // A sampler the call made stays in the device's table.
            live_after[4] = live[4];
            assert_eq!(live_after, live, "{what}: no image left made");
            assert!(rig.renderer.region(RegionId(2)).is_none(), "{what}");
            let frame = ok(rig.frame(ctx));
            assert_eq!(frame.tables, before, "{what}: no byte carried of a refused arrival");
            assert!(frame.copies(&rig.readback_names()).is_empty(), "{what}: {:?}", frame.lines);
            assert!(frame.heap.is_empty(), "{what}: {:?}", frame.heap);
        }
    });
}

#[test]
fn a_mesh_one_triangle_past_the_32_bit_bound_is_refused_and_the_bound_taken() {
    // `D + S` lines of three indices for each triangle of the largest level stay below 2^32.
    let lines = 1_u64 << 16;
    let bound = ((1_u64 << 32) - 1) / (3 * lines);
    let mut renderer = ok(make(Logged::new(), |scene| {
        scene.static_instances = (lines - u64::from(D)) as u32;
    }));
    let material = handle("mat", 1, material(None, None, 0.5));
    for (triangles, refused) in [(bound + 1, true), (bound, false)] {
        let assets = [material.clone(), handle("mesh", 1, many("mat", triangles as u32))];
        let kind = renderer.admit(&arrival(triangles, &assets)).err().map(|error| error.kind());
        if refused {
            assert_eq!(kind, Some(ErrorKind::Unsupported), "{triangles} triangles");
        } else {
            assert_ne!(kind, Some(ErrorKind::Unsupported), "{triangles} triangles");
        }
    }
}

/// `mesh` with one bone, which holds every vertex.
fn boned(mut mesh: Mesh) -> Mesh {
    mesh.bones = 1;
    mesh.skin = skin(mesh.vertices.len());
    mesh.parts[0].pipeline = Pipeline::new(Pipeline::SKINNED).expect("an axis");
    mesh
}

/// Asserts that the 32-bit check refuses a mesh of one triangle more than `bound` in its
/// largest level, with bones or without, naming the mesh, its triangles and `bound`, and
/// passes one of `bound`.
fn assert_bound(renderer: &mut Renderer, bound: u64, bones: bool) {
    for (triangles, refused) in [(bound + 1, true), (bound, false)] {
        let mesh = many("mat", triangles as u32);
        let mesh = if bones { boned(mesh) } else { mesh };
        let assets = [handle("mat", 1, material(None, None, 0.5)), handle("mesh", 1, mesh)];
        let error = renderer.admit(&arrival(1, &assets)).expect_err("pools for neither");
        // The check comes before the pools, which hold no such mesh.
        let kind = if refused { ErrorKind::Unsupported } else { ErrorKind::ResourceExhausted };
        assert_eq!(error.kind(), kind, "{triangles} triangles, bones: {bones}: {error}");
        if refused {
            let mesh = format!("the mesh {:#018x} has {triangles} triangles", id("mesh").to_bits());
            assert!(error.message().starts_with(&mesh), "{error}");
            assert!(error.message().contains(&format!("at most {bound}:")), "{error}");
        }
    }
}

#[test]
fn a_mesh_with_bones_is_held_to_the_32_bit_bound_of_the_dynamic_slots_alone() {
    // A static slot names no mesh with bones, so however many there are, `D` lines of three
    // indices for each triangle stay below 2^32.
    let dynamic = 1_u32 << 16;
    let bound = ((1_u64 << 32) - 1) / (3 * u64::from(dynamic));
    for statics in [0, 1 << 16] {
        let over = |scene: &mut SceneDesc<'_>| scene.static_instances = statics;
        let mut renderer = ok(make_over(Logged::new(), dynamic, over, None));
        assert_bound(&mut renderer, bound, true);
    }
}

/// The entries' counter adds the clusters of both kinds of mesh: with every slot drawing a
/// mesh at its kind's bound, one triangle a cluster, it stays below 2^32. Over the slots of
/// the client's ceiling (`ClientScene::CEILING`), over the smaller set its README gives a
/// bound for, and over other splits.
#[test]
fn both_kinds_of_mesh_at_their_bounds_leave_the_entries_below_2_to_the_32() {
    let whole = 1_u64 << 32;
    let splits =
        [(50_064, 450_000), (10_000, 100_000), (50_064, 50_064), (100_000, 1), (65_536, 0)];
    for (dynamic, statics) in splits {
        let over = |scene: &mut SceneDesc<'_>| scene.static_instances = statics;
        let mut renderer = ok(make_over(Logged::new(), dynamic, over, None));
        let (dynamic, statics) = (u64::from(dynamic), u64::from(statics));
        let with = (whole - 1) / (3 * dynamic);
        let without = (whole - 1) / (3 * (dynamic + statics));
        // What `admit` takes is these bounds and no more.
        assert_bound(&mut renderer, with, true);
        assert_bound(&mut renderer, without, false);
        // A dynamic slot names either kind and a static one a mesh without bones, so the most
        // is every dynamic slot at the greater bound.
        assert!(with >= without);
        let entries = dynamic * with + statics * without;
        assert!(entries <= whole / 3 * 2, "{dynamic} and {statics} slots: {entries} entries");
        if statics == 450_000 {
            assert_eq!((with, without, entries), (28_596, 2_862, 2_719_530_144));
        }
        if statics == 100_000 {
            assert_eq!(without, 13_015);
        }
    }
}

// ---- The first frames ----

/// The index of the first line that starts with `prefix`.
fn first_line(frame: &Frame, prefix: &str) -> usize {
    frame.lines.iter().position(|line| line.starts_with(prefix)).unwrap_or_else(|| {
        panic!("no line {prefix}: {:?}", frame.lines);
    })
}

#[test]
fn the_first_frames_compile_one_plan_and_vacate_every_line_before_the_scatter() {
    run(|ctx| {
        for torn_first in [false, true] {
            let mut rig = Rig::new(roomy);
            if torn_first {
                rig.torn_frame();
            }
            rig.dynamic(1, &[(1, "r1-mesh")]);
            let first = ok(rig.frame(ctx));
            // The first vacate, over every line, is recorded before the scatter's
            // placements; the scatter's push block is 48 bytes, its tail at 40.
            assert_eq!(first.vacates().first(), Some(&(0, D + S)), "torn first: {torn_first}");
            let vacate = first_line(&first, "push_bytes 8 ");
            assert!(vacate < first_line(&first, "push_bytes 40 "), "torn first: {torn_first}");
            assert!(first.fresh);
            // Nothing admitted, then arrivals carried, a release, and frames after.
            ok(rig.frame(ctx));
            ok(rig.renderer.admit(&arrival(1, &set("r1", 2, 2))));
            ok(rig.renderer.admit(&arrival(2, &set("r2", 3, 1))));
            rig.carry(ctx, 8);
            ok(rig.renderer.release(RegionId(1)));
            let released = ok(rig.frame(ctx));
            assert_eq!(released.vacates().len(), 1, "the release's run");
            ok(rig.frame(ctx));
            assert_eq!(rig.plans, 1, "one plan for every frame");
        }
        // A table or pool of no capacity is made, seeded and read back.
        let mut rig = Rig::new(|scene| {
            scene.mesh_records = 0;
            scene.clusters = 0;
            scene.index_bytes = 0;
            scene.skin_vertices = 0;
            scene.materials = 0;
        });
        ok(rig.frame(ctx));
        ok(rig.frame(ctx));
        assert_eq!(rig.plans, 1);
    });
}

/// A full pass and an incremental pass that write the same rows, and leave no row unwritten, record
/// the same frame: the same scatter over the same bytes of the ring, and every other command alike
/// but for the handles' generations, each rig's own. `SceneStats` counts no row the scatter wrote,
/// so the two are compared where every command is recorded. `device::cull`'s reading of the frame's
/// time moves every moving row by a full pass and some of them by an incremental one.
#[test]
fn a_full_and_an_incremental_pass_of_the_same_rows_record_the_same_frame() {
    use lactose_present_api::{ExtractPass, InstanceSink};

    run(|ctx| {
        let instances = [(1, "r1-mesh"), (2, "r1-mesh"), (3, "r1-mesh")];
        let mut recorded = Vec::new();
        for full in [true, false] {
            let mut rig = Rig::new(roomy);
            ok(rig.renderer.admit(&arrival(1, &set("r1", 2, 2))));
            rig.dynamic(1, &instances);
            rig.carry(ctx, 8);
            rig.dynamic(2, &instances);
            if !full {
                let (tick, rows) = rig.rows.take().expect("the pass's rows");
                rig.before_prepare = Some(Box::new(move |renderer: &mut Renderer| {
                    let mut sink = renderer.sink();
                    let tick = Tick(tick);
                    sink.begin(ExtractPass { kind: WorldKind::Server, tick, full: false });
                    sink.write(&rows);
                    sink.end();
                }));
            }
            let frame = ok(rig.frame(ctx));
            let scatter = first_line(&frame, "push_bytes 40 ");
            let rows = frame.lines[..scatter]
                .iter()
                .rev()
                .find_map(|line| line.strip_prefix("push_address 24 "))
                .expect("the scatter's rows");
            let ring = rig.device.written_to(rows.rsplit_once(' ').expect("an offset").0);
            assert!(!ring.is_empty(), "the rows were written to the ring");
            let lines: Vec<String> = frame.lines.iter().map(|line| plain(line)).collect();
            recorded.push((lines, ring));
        }
        assert!(recorded[0] == recorded[1], "a full and an incremental pass record alike");
    });
}

/// The first frame's seed goes only to a table the frame carries no bytes into: a set of no
/// texture admitted before the first frame is carried into tables equal to those of the same set
/// admitted after an empty first frame, whose seed lay under nothing. A seed copied beside
/// a frame's bytes would zero the first word of the table it shares, the material
/// record's base colour among them, or, on null, is refused earlier as an overlapping
/// copy.
#[test]
fn the_first_frame_seeds_no_table_it_carries_bytes_into() {
    run(|ctx| {
        // Two lanes, so that the defaults' two texels leave room for the set in one frame.
        let lanes = |scene: &mut SceneDesc<'_>| {
            roomy(scene);
            scene.texture_lanes = 2;
        };
        let mut early = Rig::new(lanes);
        ok(early.renderer.admit(&arrival(1, &bare("r1", 2, 2))));
        // The first frame carries the whole set; its count reaches zero at the next `open`.
        let carried = early.carry(ctx, 4);
        let mut late = Rig::new(lanes);
        ok(late.frame(ctx));
        ok(late.renderer.admit(&arrival(1, &bare("r1", 2, 2))));
        let reference = late.carry(ctx, 4).pop().expect("a frame").tables;
        assert_ne!(word(&reference[MATERIALS], 0), 0, "a first word the seed would clear");
        assert_eq!(carried[0].tables, reference);
    });
}

// ---- Allocation ----

/// A region's closed set with no texture: a material, a mesh and a block.
fn bare(tag: &str, clusters: u32, count: u32) -> Vec<UntypedHandle> {
    let names = ["mat", "mesh", "block"].map(|what| format!("{tag}-{what}"));
    vec![
        handle(&names[0], 1, material(None, None, 0.25)),
        handle(&names[1], 1, mesh(&[&names[0]], clusters, 2.0)),
        handle(&names[2], 1, block(&[&names[1]], count)),
    ]
}

#[test]
fn allocation_is_the_lowest_first_fit_and_a_function_of_the_calls() {
    run(|ctx| {
        let mut runs = Vec::new();
        for reversed in [false, true] {
            let mut rig = Rig::new(roomy);
            let admit = |rig: &mut Rig, region: u64, mut assets: Vec<UntypedHandle>| {
                if reversed {
                    assets.reverse();
                }
                ok(rig.renderer.admit(&arrival(region, &assets)));
            };
            // Static slots: a's 0..3, b's 3, c's 4, d's 5.
            admit(&mut rig, 1, set("a", 3, 3));
            admit(&mut rig, 2, bare("b", 1, 1));
            admit(&mut rig, 3, bare("c", 2, 1));
            admit(&mut rig, 4, bare("d", 1, 1));
            let mut tables: Vec<_> = rig.carry(ctx, 16).into_iter().map(|f| f.tables).collect();
            let first = |rig: &Rig, region| {
                let status = rig.renderer.region(RegionId(region)).expect("held");
                status.block.expect("a block").first.index()
            };
            assert_eq!([1, 2, 3, 4].map(|region| first(&rig, region)), [D, D + 3, D + 4, D + 5]);
            // Holes of three at 0 and of one at 4: the first fit takes the lowest, where a
            // best fit takes the hole of one and a bump allocator neither.
            ok(rig.renderer.release(RegionId(1)));
            ok(rig.renderer.release(RegionId(3)));
            admit(&mut rig, 5, bare("e", 2, 1));
            assert_eq!(first(&rig, 5), D, "a freed range taken by the next arrival that fits");
            admit(&mut rig, 6, bare("f", 1, 3));
            assert_eq!(first(&rig, 6), D + 6, "past the holes that cannot hold three");
            tables.extend(rig.carry(ctx, 16).into_iter().map(|f| f.tables));
            let memory = rig.renderer.memory();
            assert!(memory.pool(Pool::Textures).used < memory.pool(Pool::Textures).capacity);
            runs.push(tables);
        }
        assert_eq!(runs[0], runs[1], "the tables, whatever each set's order");
    });
}

// ---- The order carried, the budget, nothing half-arrived ----

/// Admits the arrival tests' calls: three sets of a texture, a material, a mesh and a block,
/// and a dynamic instance of the first mesh and of the third.
fn arrivals(rig: &mut Rig) {
    for region in 1..=3 {
        let assets = set(&format!("r{region}"), 1 + region as u32, 2);
        ok(rig.renderer.admit(&arrival(region, &assets)));
    }
    rig.dynamic(1, &[(1, "r1-mesh"), (2, "r3-mesh")]);
}

/// A rig whose frames carry ninety-six bytes each: a material record, or a static
/// instance's two lines, but not a mesh's at once.
fn small(scene: &mut SceneDesc<'_>) {
    roomy(scene);
    scene.arrival_bytes = 96;
}

/// The tables of `calls` carried whole.
fn reference(ctx: &mut JobContext<'_>, calls: impl FnOnce(&mut Rig)) -> Vec<Vec<u8>> {
    let mut rig = Rig::new(roomy);
    calls(&mut rig);
    rig.carry(ctx, 4).pop().expect("a frame").tables
}

#[test]
fn the_order_carried_leaves_no_live_line_naming_a_mesh_not_yet_whole() {
    run(|ctx| {
        let reference = reference(ctx, arrivals);
        let mut rig = Rig::new(small);
        arrivals(&mut rig);
        let mut invariant = Invariant::new();
        let mut named = BTreeSet::new();
        let frames = rig.carry(ctx, 400);
        for frame in &frames {
            named.extend(invariant.check(frame, &frame.tags, &reference));
            let copied: u64 =
                frame.copies(&rig.readback_names()).iter().map(|line| copy_bytes(line)).sum();
            assert!(copied <= 96 + 6 * 4, "the budget, and the first frame's seeds: {copied}");
        }
        assert!(frames.len() > 10, "a small budget carries over many frames: {}", frames.len());
        assert_eq!(frames.last().expect("a frame").tables, reference);
        // The three blocks' meshes, and the two dynamic instances' tags.
        assert_eq!(named.len(), 3, "{named:?}");
        let tagged: BTreeSet<u32> =
            frames.iter().flat_map(|frame| &frame.tags).map(|&(_, mesh)| mesh).collect();
        // A tag of `NO_MESH` is a slot's mesh not resident.
        let tagged: BTreeSet<u32> =
            tagged.into_iter().filter(|&mesh| mesh != InstancePlace::NO_MESH).collect();
        assert_eq!(tagged.len(), 2, "a tag for each dynamic instance's mesh: {tagged:?}");
    });
}

/// A logged line with each handle's generation left out, so that two devices' lines of the
/// same calls compare equal.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find("Handle(") {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let close = tail.find(')').expect("a closed handle");
        let handle = &tail[..close];
        out.push_str(handle.split_once('v').map_or(handle, |(index, _)| index));
        out.push(')');
        rest = &tail[close + 1..];
    }
    out.push_str(rest);
    out
}

/// The bytes a logged `copy_buffer` line copies.
fn copy_bytes(line: &str) -> u64 {
    line.split("size: ")
        .skip(1)
        .map(|size| size.split(|c: char| !c.is_ascii_digit()).next().expect("a size"))
        .map(|size| size.parse::<u64>().expect("a size"))
        .sum()
}

/// A frame's copies, the source left out: a torn frame moves the next onto the other
/// region's arrival buffer.
fn destinations(frame: &Frame, readbacks: &[String]) -> Vec<String> {
    let copies = frame.copies(readbacks);
    copies.iter().map(|line| plain(line.splitn(3, ' ').nth(2).expect("a copy"))).collect()
}

#[test]
fn a_torn_frame_carries_nothing() {
    run(|ctx| {
        let mut torn = Rig::new(small);
        let mut whole = Rig::new(small);
        for rig in [&mut torn, &mut whole] {
            arrivals(rig);
            ok(rig.frame(ctx));
            ok(rig.frame(ctx));
        }
        let pending = torn.renderer.scene_stats().pending;
        let status = torn.renderer.region(RegionId(1)).map(|status| status.pending);
        torn.torn_frame();
        assert_eq!(torn.renderer.scene_stats().pending, pending, "nothing counted at `prepare`");
        assert_eq!(torn.renderer.region(RegionId(1)).map(|status| status.pending), status);
        for at in 0..4 {
            let (a, b) = (ok(torn.frame(ctx)), ok(whole.frame(ctx)));
            assert_eq!(
                destinations(&a, &torn.readback_names()),
                destinations(&b, &whole.readback_names()),
                "frame {at} after the torn one"
            );
            assert_eq!(a.tables, b.tables, "frame {at} after the torn one");
        }
    });
}

// ---- Shared assets, versions and releases ----

/// A region's set that shares the material and the mesh named `shared`, with a block of
/// its own of `count` instances.
fn sharing(shared: &str, version: u64, block_name: &str, count: u32) -> Vec<UntypedHandle> {
    let names = ["mat", "mesh"].map(|what| format!("{shared}-{what}"));
    vec![
        handle(&names[0], 1, material(None, None, 0.75)),
        handle(&names[1], version, mesh(&[&names[0]], 6, 3.0)),
        handle(block_name, 1, block(&[&names[1]], count)),
    ]
}

#[test]
fn a_shared_mesh_stays_until_its_last_region_leaves_and_comes_again_at_another_version() {
    run(|ctx| {
        for first in [1, 2] {
            let mut rig = Rig::new(roomy);
            ok(rig.frame(ctx));
            let base = used(&rig.renderer.memory());
            ok(rig.renderer.admit(&arrival(1, &sharing("s", 1, "b1", 2))));
            ok(rig.renderer.admit(&arrival(2, &sharing("s", 1, "b2", 1))));
            let carried = rig.carry(ctx, 8).pop().expect("a frame").tables;
            let both = rig.renderer.memory();
            let at = |pool: Pool| {
                let mut held = Pool::ALL.into_iter().filter(|&pool| held(pool));
                held.position(|of| of == pool).expect("a pool")
            };
            assert_eq!(both.pool(Pool::MeshRecords).used, 3, "one mesh for both");
            ok(rig.renderer.release(RegionId(first)));
            let frame = ok(rig.frame(ctx));
            let one = used(&rig.renderer.memory());
            for pool in [Pool::MeshRecords, Pool::Clusters, Pool::Vertices, Pool::Materials] {
                assert_eq!(one[at(pool)], both.pool(pool).used, "release {first}: {pool:?}");
            }
            let (spans, _) = mesh_spans(&carried, 0);
            for (table, span) in spans {
                assert_eq!(frame.tables[table][span.clone()], carried[table][span]);
            }
            ok(rig.renderer.release(RegionId(3 - first)));
            ok(rig.frame(ctx));
            assert_eq!(used(&rig.renderer.memory()), base, "release {first}, then the other");
            // The mesh again, at another version.
            ok(rig.renderer.admit(&arrival(3, &sharing("s", 2, "b3", 1))));
            rig.carry(ctx, 8);
        }
    });
}

/// An asset the scene holds at its version is not validated again, nor its bytes read: a
/// second region's handle of the same id and version is taken as the one held, though
/// its indices would fail `validate`, which refuses them in an asset new to the scene.
/// The second arrival queues its block's ninety-six bytes and nothing else.
#[test]
fn an_asset_held_at_its_version_is_not_validated_again() {
    let mut broken = mesh(&["s-mat"], 6, 3.0);
    broken.indices[0] = 4;
    let named = |mesh_name: &str, block_name: &str, mesh: Mesh| {
        vec![
            handle("s-mat", 1, material(None, None, 0.75)),
            handle(mesh_name, 1, mesh),
            handle(block_name, 1, block(&[mesh_name], 1)),
        ]
    };
    let mut rig = Rig::new(roomy);
    let refused = rig.renderer.admit(&arrival(1, &named("new-mesh", "b0", broken.clone())));
    let refused = refused.expect_err("refused when new");
    assert_eq!(refused.kind(), ErrorKind::InvalidData, "{refused}");
    assert!(refused.to_string().contains("indices"), "{refused}");
    ok(rig.renderer.admit(&arrival(1, &sharing("s", 1, "b1", 1))));
    let admitted = ok(rig.renderer.admit(&arrival(2, &named("s-mesh", "b2", broken))));
    assert_eq!(admitted.bytes, 96, "the block's instance alone");
}

#[test]
fn a_release_mid_arrival_keeps_a_shared_assets_rest_for_the_region_that_holds_it() {
    let calls = |rig: &mut Rig| {
        ok(rig.renderer.admit(&arrival(1, &sharing("s", 1, "b1", 1))));
        ok(rig.renderer.admit(&arrival(2, &sharing("s", 1, "b2", 1))));
    };
    run(move |ctx| {
        let reference = reference(ctx, |rig| {
            calls(rig);
            ok(rig.renderer.release(RegionId(1)));
        });
        let mut rig = Rig::new(small);
        calls(&mut rig);
        let mut invariant = Invariant::new();
        for _ in 0..3 {
            let frame = ok(rig.frame(ctx));
            invariant.check(&frame, &[], &reference);
        }
        let pending = |rig: &Rig, region| rig.renderer.region(RegionId(region)).map(|s| s.pending);
        let (first, second) = (pending(&rig, 1).expect("held"), pending(&rig, 2).expect("held"));
        assert!(first > 96, "the mesh part carried: {first}");
        ok(rig.renderer.release(RegionId(1)));
        // The first region's block leaves with it; the shared rest is the second's.
        assert_eq!(pending(&rig, 2), Some(second + first - 96));
        let frames = rig.carry(ctx, 100);
        let mut live = Vec::new();
        for frame in &frames {
            live = invariant.check(frame, &[], &reference);
        }
        assert_eq!(live, [0], "the second's block, of the whole mesh");
        assert_eq!(frames.last().expect("a frame").tables, reference);
    });
}

/// Three regions share a mesh and its material, admitted in the order 3, 2, 1, so that the
/// first admitted brings them. It leaves mid-arrival: what is left of them counts in the
/// oldest region that holds them, the second admitted, and not in the newest, the lowest
/// id.
#[test]
fn a_release_mid_arrival_gives_a_shared_assets_rest_to_the_oldest_holder() {
    run(|ctx| {
        let mut rig = Rig::new(small);
        for region in [3, 2, 1] {
            let assets = sharing("s", 1, &format!("b{region}"), 1);
            ok(rig.renderer.admit(&arrival(region, &assets)));
        }
        for _ in 0..3 {
            ok(rig.frame(ctx));
        }
        let pending = |rig: &Rig, region| {
            rig.renderer.region(RegionId(region)).map(|status| status.pending).expect("held")
        };
        let [first, older, newer] = [3, 2, 1].map(|region| pending(&rig, region));
        assert!(first > 96, "the mesh part carried: {first}");
        assert_eq!((older, newer), (96, 96), "each later region's block alone");
        ok(rig.renderer.release(RegionId(3)));
        assert_eq!(pending(&rig, 2), older + first - 96, "the oldest holder takes the rest");
        assert_eq!(pending(&rig, 1), newer, "a newer holder does not");
        rig.carry(ctx, 100);
        assert_eq!([2, 1].map(|region| pending(&rig, region)), [0, 0]);
    });
}

#[test]
fn a_call_between_prepare_and_submitted_changes_nothing_prepared() {
    run(|ctx| {
        let mut between = Rig::new(small);
        let mut after = Rig::new(small);
        for rig in [&mut between, &mut after] {
            ok(rig.renderer.admit(&arrival(1, &set("r1", 1, 1))));
            rig.carry(ctx, 40);
            ok(rig.renderer.admit(&arrival(2, &set("r2", 3, 2))));
            ok(rig.frame(ctx));
        }
        let calls = |renderer: &mut Renderer| {
            ok(renderer.release(RegionId(1)));
            ok(renderer.release(RegionId(2)));
            ok(renderer.admit(&arrival(3, &bare("r3", 2, 2))));
        };
        let a = ok(between.frame_with(ctx, calls));
        let b = ok(after.frame(ctx));
        calls(&mut after.renderer);
        for (a, b) in [(a, b), (ok(between.frame(ctx)), ok(after.frame(ctx)))] {
            let copies = |rig: &Rig, frame: &Frame| -> Vec<String> {
                frame.copies(&rig.readback_names()).iter().map(|line| plain(line)).collect()
            };
            assert_eq!(copies(&between, &a), copies(&after, &b));
            assert_eq!(a.vacates(), b.vacates());
            assert_eq!(a.tags, b.tags);
            assert_eq!(a.tables, b.tables);
            assert_eq!(a.heap, b.heap);
        }
    });
}

#[test]
fn a_region_leaves_with_every_pool_back_at_its_count_and_its_slot_cleared_after_its_frame() {
    run(|ctx| {
        let mut rig = Rig::new(roomy);
        ok(rig.frame(ctx));
        let before = rig.renderer.memory();
        ok(rig.renderer.admit(&arrival(1, &set("r1", 3, 4))));
        let frames = rig.carry(ctx, 8);
        let written: Vec<&String> = frames.iter().flat_map(|frame| &frame.heap).collect();
        assert_eq!(written.len(), 1, "the texture's slot: {written:?}");
        let slot = written[0].split(' ').nth(1).expect("a slot").to_owned();
        // The release in a frame's prepared window: the slot is cleared at the open after
        // that frame's point, not before.
        // The window's frame waits on a gate the host signals, so the `open` after it,
        // while its submit is pending, must clear nothing.
        let release = |renderer: &mut Renderer| ok(renderer.release(RegionId(1)));
        let gate = TimelinePoint { timeline: ok(rig.device.create_timeline(0)), value: 1 };
        let (point, _, heap) = ok(rig.submit(ctx, release, Some(gate)));
        assert!(heap.is_empty());
        assert!(!ok(rig.device.wait_timeline(point, Duration::ZERO)), "the window is held");
        assert_eq!(ok(rig.renderer.open()), Opened::Ready);
        assert!(rig.device.take_heap().is_empty(), "no clear while the window is pending");
        ok(rig.device.signal_timeline(gate));
        assert!(ok(rig.device.wait_timeline(point, PATIENCE)));
        let lines = rig.device.take_submitted().concat();
        let window = Frame { tables: Vec::new(), lines, fresh: false, heap, tags: Vec::new() };
        assert!(window.vacates().is_empty(), "the run vacated in the frame after");
        // The region opened above serves the next frame, whose `open` checks nothing; the
        // open after it finds the window complete and clears the slot.
        let next = ok(rig.frame(ctx));
        assert!(next.heap.is_empty(), "{:?}", next.heap);
        assert_eq!(next.vacates(), [(D, 4)], "the run's flags written zero");
        let last = ok(rig.frame(ctx));
        assert_eq!(last.heap, [format!("clear {slot}")]);
        assert!(last.vacates().is_empty());
        let after = rig.renderer.memory();
        for pool in Pool::ALL.into_iter().filter(|&pool| held(pool)) {
            assert_eq!(after.pool(pool).used, before.pool(pool).used, "{pool:?}");
        }
    });
}

#[test]
fn a_static_line_is_of_statics_bytes() {
    run(|ctx| {
        let mut rig = Rig::new(roomy);
        let assets = set("a", 1, 3);
        ok(rig.renderer.admit(&arrival(1, &assets)));
        let tables = rig.carry(ctx, 8).pop().expect("a frame").tables;
        let first = rig.renderer.region(RegionId(1)).and_then(|status| status.block);
        let first = first.expect("a block").first.index() as usize;
        // The scene's first mesh takes the mesh table's first record.
        for (at, instance) in block(&["a-mesh"], 3).instances.iter().enumerate() {
            let line = SceneInstance::of_static(instance, 0);
            let slot = first + at;
            assert_eq!(tables[PLACES][slot * 64..(slot + 1) * 64], line.place.to_bytes());
            assert_eq!(tables[TURNS][slot * 32..(slot + 1) * 32], line.turn.to_bytes());
        }
    });
}

// ---- The heap ----

#[test]
fn a_materials_words_name_its_textures_slots_and_samplers_or_the_defaults() {
    run(|ctx| {
        let mut rig = Rig::new(roomy);
        let names = ["none", "base", "normal", "both"];
        let mut assets = vec![
            handle("t1", 1, texture(2, 2, 2, 3)),
            handle("t2", 1, texture(4, 4, 3, 5)),
            handle("none", 1, material(None, None, 0.1)),
            handle("base", 1, material(Some("t1"), None, 0.2)),
            handle("normal", 1, material(None, Some("t2"), 0.3)),
            handle("both", 1, material(Some("t1"), Some("t2"), 0.4)),
        ];
        assets.push(handle("mesh", 1, mesh(&names, 4, 1.0)));
        assets.push(handle("block", 1, block(&["mesh"], 1)));
        ok(rig.renderer.admit(&arrival(1, &assets)));
        let frames = rig.carry(ctx, 8);
        let tables = &frames.last().expect("a frame").tables;
        // Each slot written once, at the prepare of the frame that fills its image.
        let mut slots = BTreeMap::new();
        for frame in &frames {
            for line in &frame.heap {
                let mut words = line.split(' ');
                assert_eq!(words.next(), Some("write"), "{line}");
                let slot: u32 = words.next().expect("a slot").parse().expect("a slot");
                let image = words.next().expect("an image");
                let filled = format!(" {image} ");
                assert!(
                    frame
                        .lines
                        .iter()
                        .any(|line| line.starts_with("copy_buffer_to_image")
                            && line.contains(&filled)),
                    "{line}"
                );
                assert!(slots.insert(slot, image.to_owned()).is_none(), "{line}");
            }
        }
        assert_eq!(slots.len(), 2);
        let heap = capacities(0).heap;
        let range = heap.texture_first() + 2..heap.texture_first() + capacities(0).textures;
        assert!(slots.keys().all(|slot| range.contains(slot)), "{slots:?}");
        let default = SamplerDesc {
            magnify: Filter::Nearest,
            minify: Filter::Nearest,
            mip: Filter::Nearest,
            address_u: AddressMode::Repeat,
            address_v: AddressMode::Repeat,
        };
        let sampler = |desc| rig.device.sampler(&desc).expect("made").0;
        let white = MaterialRecord::texture_word(heap.texture_first(), sampler(default));
        let flat = MaterialRecord::texture_word(heap.texture_first() + 1, sampler(default));
        // The clusters cycle through the materials in order; each record's four words.
        let mut seen = BTreeMap::new();
        for cluster in 0..4 {
            let material = word(&tables[CLUSTERS][cluster * 24..], 4) as usize;
            let words = &tables[MATERIALS][material * 72 + 48..];
            seen.insert(names[cluster], [0, 1, 2, 3].map(|usage| word(words, usage)));
        }
        let [slot_1, slot_2] = [0, 1].map(|at| *slots.keys().nth(at).expect("a slot"));
        let linear = sampler(LINEAR);
        let (t1, t2) = (
            MaterialRecord::texture_word(slot_1, linear),
            MaterialRecord::texture_word(slot_2, linear),
        );
        let (base, normal) = (TextureUse::BaseColour.index(), TextureUse::Normal.index());
        let expect = |base_word: u32, normal_word: u32| {
            let mut words = [white; 4];
            words[base] = base_word;
            words[normal] = normal_word;
            words
        };
        // Which of the two slots is t1's is the allocation's; the words must agree on it.
        let (t1, t2) = if seen["base"][base] == t1 { (t1, t2) } else { (t2, t1) };
        assert_eq!(seen["none"], expect(white, flat));
        assert_eq!(seen["base"], expect(t1, flat));
        assert_eq!(seen["normal"], expect(white, t2));
        assert_eq!(seen["both"], expect(t1, t2));
        // Released, both slots are cleared at the open after the frame that held them.
        ok(rig.renderer.release(RegionId(1)));
        let cleared = ok(rig.frame(ctx)).heap;
        let expected: Vec<String> = slots.keys().map(|slot| format!("clear {slot}")).collect();
        let mut cleared = cleared;
        cleared.sort();
        assert_eq!(cleared, expected);
    });
}

// ---- The memory report ----

#[test]
fn the_memory_report_counts_each_pool_and_the_classes_of_what_was_made() {
    let device = Logged::new();
    let mut renderer = ok(make(device.clone(), roomy));
    let report = renderer.memory();
    assert_eq!(report.device_bytes, device.bytes(MemoryClass::Device));
    assert_eq!(report.upload_bytes, device.bytes(MemoryClass::Upload));
    assert_eq!(report.readback_bytes, device.bytes(MemoryClass::Readback));
    let capacity = |pool| report.pool(pool).capacity;
    assert_eq!(
        [Pool::DynamicSlots, Pool::StaticSlots, Pool::MeshRecords, Pool::Clusters].map(capacity),
        [u64::from(D), u64::from(S), 64, 64]
    );
    assert_eq!(
        [Pool::Vertices, Pool::IndexBytes, Pool::SkinVertices, Pool::Materials].map(capacity),
        [512, 2048, 64, 16]
    );
    assert_eq!(
        [Pool::TextureBytes, Pool::Entries, Pool::SkinnedVertices].map(capacity),
        [1024, 1024, 64]
    );
    // The two defaults' slots and bytes are held from the start.
    assert_eq!(report.pool(Pool::Textures).used, 2);
    assert_eq!(report.pool(Pool::TextureBytes).used, 8);

    ok(renderer.admit(&arrival(1, &set("a", 3, 4))));
    let admitted = renderer.memory();
    for (pool, used) in [(Pool::StaticSlots, 4), (Pool::MeshRecords, 3), (Pool::Clusters, 3)] {
        assert_eq!(admitted.pool(pool).used, used, "{pool:?}");
        assert_eq!(admitted.pool(pool).peak, used, "{pool:?}");
    }
    assert_eq!(admitted.pool(Pool::Vertices).used, 12);
    assert_eq!(admitted.pool(Pool::IndexBytes).used, 20, "eighteen, to a multiple of four");
    assert_eq!(admitted.pool(Pool::Materials).used, 1);
    assert_eq!(admitted.pool(Pool::Textures).used, 3);
    assert_eq!(admitted.pool(Pool::TextureBytes).used, 8 + 20);
    let refused = renderer.admit(&arrival(2, &bare("b", 1, S))).expect_err("refused");
    assert_eq!(refused.kind(), ErrorKind::ResourceExhausted);
    let after = renderer.memory();
    assert_eq!(after.pool(Pool::StaticSlots).refused, 1);
    assert_eq!(after.pool(Pool::StaticSlots).used, 4);
    ok(renderer.release(RegionId(1)));
    let released = renderer.memory();
    assert_eq!(released.pool(Pool::StaticSlots).used, 0);
    assert_eq!(released.pool(Pool::StaticSlots).peak, 4, "the peak stays");
    assert_eq!(released.pool(Pool::Clusters).peak, 3);
    assert_eq!(released.pool(Pool::StaticSlots).refused, 1);
}

// ---- The cull ----

/// The cull's four stages, as null takes them: each of its push block and workgroup.
fn cull_stages() -> CullShaders<'static> {
    static STAGES: OnceLock<[CookedShader; 4]> = OnceLock::new();
    let [reset, cull, finish, compact] = STAGES.get_or_init(|| {
        let stage = |push, group| CookedShader { workgroup: Some([group, 1, 1]), ..compute(push) };
        [
            stage(shader::RESET_PUSH_BYTES, 1),
            stage(shader::CULL_PUSH_BYTES, shader::CULL_GROUP),
            stage(shader::FINISH_PUSH_BYTES, 1),
            stage(shader::COMPACT_PUSH_BYTES, shader::CLUSTER_TRIANGLES),
        ]
    });
    CullShaders { reset, cull, finish, compact }
}

/// `roomy`, with the cull's stages.
fn culled(scene: &mut SceneDesc<'_>) {
    roomy(scene);
    if let Some(shaders) = &mut scene.shaders {
        shaders.cull = Some(cull_stages());
    }
}

impl Frame {
    /// The cull's dispatches: each one's first slot, slot count, fraction and entry
    /// capacity, from its 16-byte tail at 48.
    fn cull_runs(&self) -> Vec<(u32, u32, f32, u32)> {
        let pushed = self.lines.iter().filter_map(|line| line.strip_prefix("push_bytes 48 "));
        let tails = pushed.map(bytes).filter(|bytes| bytes.len() == 16);
        tails
            .map(|b| (word(&b, 0), word(&b, 1), f32::from_bits(word(&b, 2)), word(&b, 3)))
            .collect()
    }

    /// The index of the first line for which `test` holds.
    fn find(&self, what: &str, test: impl Fn(&str) -> bool) -> usize {
        self.lines.iter().position(|line| test(line)).unwrap_or_else(|| {
            panic!("no line of {what}: {:?}", self.lines);
        })
    }
}

/// A frame with the cull records its three passes after the arrivals and before the frame's
/// draws, in "A frame with a scene"'s order: the reset, a cull dispatch for each run of
/// slots held, the finish, the compaction's one indirect dispatch, and the copy of the
/// counters into the region's report. The report is read at the `open` after the frame's
/// point is reached, so it is a frame behind, and a torn frame is not counted.
#[test]
fn a_frame_with_the_cull_records_its_passes_and_its_report_is_read_a_frame_behind() {
    run(|ctx| {
        let mut rig = Rig::new(culled);
        assert_eq!(rig.renderer.cull_report(), None);
        ok(rig.renderer.admit(&arrival(1, &set("r1", 2, 3))));
        rig.dynamic(1, &[(1, "r1-mesh"), (2, "r1-mesh")]);
        // A fraction strictly inside the tick, which each dispatch pushes as it is given.
        rig.fraction = 0.375;
        let frames = rig.carry(ctx, 8);
        let last = frames.last().expect("a frame");
        // The dynamic slots below the extent, then the static ones from `D`.
        assert_eq!(last.cull_runs(), [(0, 2, 0.375, 1024), (D, 3, 0.375, 1024)]);
        // The frame's arrivals are its last copies into an image.
        let arrivals = last.find("the arrivals", |line| line.starts_with("copy_buffer_to_image "));
        // The reset is the first dispatch after them, of one group: the tag's is before.
        let after = last.lines[arrivals..].iter().position(|line| line == "dispatch [1, 1, 1]");
        let reset = arrivals + after.expect("the reset");
        let cull = last.find("the cull", |line| {
            line.strip_prefix("push_bytes 48 ").is_some_and(|pushed| bytes(pushed).len() == 16)
        });
        let finish = last.find("the finish", |line| line.starts_with("push_bytes 24 "));
        let compaction = last.find("the compaction", |line| line.starts_with("dispatch_indirect "));
        let report = last.find("the report", |line| {
            line.starts_with("copy_buffer ") && line.ends_with("size: 144 }]")
        });
        let draw =
            last.find("the triangle pass", |line| line.starts_with("draw_indexed_indirect "));
        assert!(reset < cull && cull < finish, "{:?}", last.lines);
        assert!(finish < compaction && compaction < report && report < draw, "{:?}", last.lines);
        assert!(last.lines[compaction].ends_with(" 0"), "the arguments' first bytes");

        // Each frame's report is read at the next `open`: `carry` waited for the last
        // frame's point, and no `open` has followed it.
        let submitted = frames.len() as u64;
        assert_eq!(rig.renderer.cull_report().map(|report| report.frame), Some(submitted - 1));
        ok(rig.frame(ctx));
        assert_eq!(rig.renderer.cull_report().map(|report| report.frame), Some(submitted));
        // A torn frame is not one of the cull's frames: the frame after it is `+ 2`.
        rig.torn_frame();
        assert_eq!(rig.renderer.cull_report().map(|report| report.frame), Some(submitted + 1));
        ok(rig.frame(ctx));
        rig.open();
        let report = rig.renderer.cull_report().expect("a report");
        assert_eq!(report.frame, submitted + 2);
        // Null runs no stage: the counters it copied are its zeros.
        assert_eq!(report.drawn, [0; Pipeline::COUNT]);
        assert_eq!(report.clusters_dropped, 0);

        // A frame whose point is not reached when the next region opens is read at a later
        // `open`: before its point null refuses the read (`pending`).
        let gate = rig.device.create_timeline(0).expect("a timeline");
        let ready = TimelinePoint { timeline: gate, value: 1 };
        let (waiting, _, _) = ok(rig.submit(ctx, |_| {}, Some(ready)));
        rig.open();
        assert_eq!(rig.renderer.cull_report().map(|report| report.frame), Some(submitted + 2));
        ok(rig.device.signal_timeline(ready));
        assert!(rig.device.wait_timeline(waiting, PATIENCE).expect("a wait"));
        ok(rig.frame(ctx));
        rig.open();
        assert_eq!(rig.renderer.cull_report().map(|report| report.frame), Some(submitted + 4));
    });
}

/// The canary of decision 5.6's overflow rule on null (the scene's proof, "The overflow
/// rule"): the device test's arrangement held to null's rules. A copy fills the entry table,
/// the arguments and the compacted indices with a canary before a frame, a word of its own
/// at each offset, and the frame reads them back after its passes. Null runs no stage, so
/// each holds the canary whole after the frame: no pass of the renderer's writes them but
/// the cull's stages, and the readback reads what the frame left. The counters are the
/// reset's, which no canary reaches; the report of null's zeros is
/// `a_frame_with_the_cull_records_its_passes_and_its_report_is_read_a_frame_behind`'s.
#[test]
fn the_cull_s_outputs_keep_a_canary_through_a_frame_null_runs_no_stage_over() {
    run(|ctx| {
        let mut capacity = (0, [0; Pipeline::COUNT]);
        let mut rig = Rig::new(|scene| {
            culled(scene);
            capacity = (scene.entries, scene.triangles);
        });
        ok(rig.renderer.admit(&arrival(1, &set("r1", 2, 3))));
        rig.dynamic(1, &[(1, "r1-mesh"), (2, "r1-mesh")]);
        rig.carry(ctx, 8);
        rig.open();

        let buffers = rig.renderer.cull_buffers().expect("a renderer with a cull");
        let (entries, triangles) = capacity;
        let indices: u64 = triangles.iter().map(|&t| u64::from(t) * 3).sum();
        let outputs = [
            (buffers.entries, u64::from(entries.max(1)) * u64::from(DrawEntry::BYTES)),
            (buffers.arguments, u64::from(CullCounts::ARGUMENT_BYTES)),
            (buffers.compacted, indices.max(1) * 4),
        ];
        // Word `k` of output `o` is `0xca00_0000 | o << 20 | k`, so a word moved or taken
        // from another output shows.
        let canary = |o: u32, size: u64| -> Vec<u8> {
            let words = (0..size / 4).map(|k| 0xca00_0000 | o << 20 | k as u32);
            words.flat_map(u32::to_le_bytes).collect()
        };
        let mut decl = FrameDecl::new(1);
        let mut copies = Vec::new();
        let mut uploads = Vec::new();
        for (o, &(buffer, size)) in (0..).zip(&outputs) {
            let upload = ok(rig.device.create_buffer(&BufferDesc {
                label: "canary",
                size,
                usage: BufferUsage::COPY_SOURCE,
                memory: MemoryClass::Upload,
                sharing: Sharing::Exclusive,
            }));
            let bytes = canary(o, size);
            ok(rig.device.write_buffer(upload, 0, size, &mut |to| to.copy_from_slice(&bytes)));
            ok(rig.device.flush_buffer(upload, 0, size));
            let mut import = |buffer, last| {
                decl.import_buffer(&BufferImport {
                    label: "canary",
                    buffer,
                    sharing: Sharing::Exclusive,
                    initial: on(BufferState::Undefined),
                    last: on(last),
                    ready: None,
                })
            };
            let source = import(upload, BufferState::CopySource);
            let destination = import(buffer, BufferState::CopyDestination);
            copies.push((source, destination, size));
            uploads.push(upload);
        }
        let sources: Vec<BufferId> = copies.iter().map(|copy| copy.0).collect();
        let destinations: Vec<BufferId> = copies.iter().map(|copy| copy.1).collect();
        let pass = CopyPassDecl {
            label: "canary",
            image_sources: &[],
            image_destinations: &[],
            buffer_sources: &sources,
            buffer_destinations: &destinations,
        };
        decl.copy_pass(&pass, move |copy| {
            for &(source, destination, size) in &copies {
                let all = BufferCopy { source_offset: 0, destination_offset: 0, size };
                copy.copy_buffer(source, destination, &[all]);
            }
        });
        let compiled = ok(rig.graph.compile(decl));
        let recorded = ok(rig.graph.record(compiled, ctx));
        let point = ok(rig.graph.submit(recorded));
        assert!(rig.device.wait_timeline(point, PATIENCE).expect("a wait"), "the canary");

        // The frame, each output read back after the renderer's passes.
        ok(rig.renderer.prepare());
        let mut decl = FrameDecl::new(1);
        let target = decl.import_image(&ImageImport {
            label: "target",
            image: rig.target,
            mips: 1,
            layers: 1,
            sharing: Sharing::Exclusive,
            initial: on(ImageState::Undefined),
            last: on(ImageState::ColourAttachment),
            handoff: None,
            ready: None,
        });
        let view = FrameView { target, extent: EXTENT, fraction: 1.0 };
        let declared = ok(rig.renderer.declare(&mut decl, &view));
        let cull = declared.scene.and_then(|scene| scene.cull).expect("a frame with a cull");
        let sources = [cull.entries, cull.arguments, cull.compacted];
        let mut copies = Vec::new();
        let mut backs = Vec::new();
        for (&source, &(_, size)) in sources.iter().zip(&outputs) {
            let back = ok(rig.device.create_buffer(&BufferDesc {
                label: "read back",
                size,
                usage: BufferUsage::COPY_DESTINATION,
                memory: MemoryClass::Readback,
                sharing: Sharing::Exclusive,
            }));
            let id = decl.import_buffer(&BufferImport {
                label: "read back",
                buffer: back,
                sharing: Sharing::Exclusive,
                initial: on(BufferState::Undefined),
                last: on(BufferState::HostRead),
                ready: None,
            });
            copies.push((source, id, size));
            backs.push((back, size));
        }
        let destinations: Vec<BufferId> = copies.iter().map(|copy| copy.1).collect();
        let pass = CopyPassDecl {
            label: "read back",
            image_sources: &[],
            image_destinations: &[],
            buffer_sources: &sources,
            buffer_destinations: &destinations,
        };
        decl.copy_pass(&pass, move |copy| {
            for &(source, destination, size) in &copies {
                let all = BufferCopy { source_offset: 0, destination_offset: 0, size };
                copy.copy_buffer(source, destination, &[all]);
            }
        });
        let compiled = ok(rig.graph.compile(decl));
        let recorded = ok(rig.graph.record(compiled, ctx));
        let latch = CameraLatch {
            pivot: RenderPosition::default(),
            input: &rig.input,
            boom: rig.boom,
            projection: PROJECTION,
        };
        ok(rig.renderer.latch(&latch));
        let point = ok(rig.graph.submit(recorded));
        rig.renderer.submitted(point);
        assert!(rig.device.wait_timeline(point, PATIENCE).expect("a wait"), "the frame");
        for (o, &(back, size)) in (0..).zip(&backs) {
            let mut bytes = Vec::new();
            ok(rig.device.invalidate_buffer(back, 0, size));
            ok(rig.device.read_buffer(back, 0, size, &mut |read| bytes.extend_from_slice(read)));
            assert!(bytes == canary(o, size), "output {o} keeps the canary whole");
        }
        for buffer in uploads.into_iter().chain(backs.into_iter().map(|(back, _)| back)) {
            ok(rig.device.destroy_buffer(buffer));
        }
    });
}
