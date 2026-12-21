//! Frames of the terrain on a watched null, recorded through the graph in a job of an
//! executor: alone, through `GeometryDraws::declare` over a view of the test's own, and in a
//! renderer's frame, with the terrain registered as a feature. The renderer's stages are
//! null's stand-ins, copied from the renderer's tests as each block's comment names.

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use lactose_core::Result;
use lactose_renderer::graph::{
    BufferImport, FrameDecl, GraphDesc, ImageImport, RenderGraph, TransientImage,
};
use lactose_renderer::{
    CullShaders, FeatureView, FrameView, GBufferDesc, GeometryDraws, HeapLayout, Opened, Pipeline,
    RenderFeature, Renderer, RendererDesc, SceneDesc, SceneShaders, Shaders, StagePair, Target,
    shader,
};
use lactose_rhi_api::{
    BufferDesc, BufferHandle, BufferState, BufferUsage, ConstantSlot, ConstantType, CookedShader,
    Device, Extent, Format, HEAP_SET, HeapArray, HeapArrayKind, HeapForm, HeapUse, ImageDesc,
    ImageHandle, ImageMemory, ImageState, ImageUsage, MemoryClass, QueueRole, ShaderStage,
    ShaderTarget, Sharing, StateOn, TimelinePoint,
};
use lactose_task::{Executor, GraphBuilder, GraphNode, JobContext};
use lactose_terrain::Terrain;

use super::watched::{Watched, lock};

/// How long a test waits for a point or a job before it fails.
pub(super) const PATIENCE: Duration = Duration::from_secs(20);

/// The lit target's format, the terrain's `lit` and the renderer's `Shaders::target`.
pub(super) const LIT: Format = Format::Rgba8Unorm;

const EXTENT: Extent = Extent { width: 16, height: 16 };

fn on<S>(state: S) -> StateOn<S> {
    StateOn { state, queue: QueueRole::Graphics }
}

// ---- The executor: `crates/renderer/tests/common/mod.rs`, `executor` and `in_job` ----

type Body = Box<dyn FnOnce(&mut JobContext<'_>) + Send>;

struct OneJob(Mutex<Option<Body>>);

impl GraphNode for OneJob {
    fn name(&self) -> &'static str {
        "test::frame"
    }

    fn units(&self) -> u32 {
        1
    }

    fn run(&self, _units: core::ops::Range<u32>, ctx: &mut JobContext<'_>) {
        let body = lock(&self.0).take().expect("one unit, run once");
        body(ctx);
    }
}

/// Runs `body` in a job of a fresh executor of two frame workers. A job that has not
/// returned within [`PATIENCE`] aborts the process with a message, so that a wait inside a
/// frame fails the test at the bound rather than at nextest's kill.
pub(super) fn run(body: impl FnOnce(&mut JobContext<'_>) + Send + 'static) {
    let executor =
        Executor::builder().frame_workers(2).background_workers(1).build().expect("an executor");
    let (done, returned) = mpsc::channel();
    let body: Body = Box::new(move |ctx| {
        body(ctx);
        // The receiver is gone only where the test thread has aborted.
        let _ = done.send(());
    });
    let mut builder = GraphBuilder::new();
    builder.add_node(Arc::new(OneJob(Mutex::new(Some(body)))));
    let running = executor.run_graph(builder.build().expect("one node"));
    match returned.recv_timeout(PATIENCE) {
        Ok(()) => {
            executor.block_on(running).expect("the job runs");
        }
        Err(error) => {
            eprintln!("the test's job did not return: {error}");
            std::process::abort();
        }
    }
    executor.shutdown();
}

// ---- Alone ----

/// A graph and a view of the test's own, a target, a camera and a G-buffer, over which the
/// terrain's geometry is declared alone through `GeometryDraws::declare`.
pub(super) struct Alone {
    graph: RenderGraph,
    target: ImageHandle,
    camera: BufferHandle,
}

impl Alone {
    pub fn new(device: &Arc<Watched>) -> Self {
        let graph = RenderGraph::new(device.clone(), &GraphDesc { jobs: 2, plans: 4 });
        let target = device.create_image(&ImageDesc {
            label: "target",
            format: LIT,
            extent: EXTENT,
            mips: 1,
            layers: 1,
            usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
            memory: ImageMemory::Own,
            sharing: Sharing::Exclusive,
        });
        let camera = device.create_buffer(&BufferDesc {
            label: "camera",
            size: 256,
            usage: BufferUsage::DEVICE_ADDRESS,
            memory: MemoryClass::Upload,
            sharing: Sharing::Exclusive,
        });
        let camera = camera.expect("a camera");
        device.write_buffer(camera, 0, 256, &mut |out| out.fill(0)).expect("the camera");
        device.flush_buffer(camera, 0, 256).expect("the camera's flush");
        Self { graph: graph.expect("a graph"), target: target.expect("a target"), camera }
    }

    /// Declares a frame of `terrain`'s geometry alone, the target's import waiting for
    /// `hold` where one is given so that no submit of the frame runs before it is
    /// signalled, compiles and records it, and submits it where `submit` says so: the
    /// frame's point, or `None` for a frame recorded and dropped.
    pub fn frame(
        &mut self,
        terrain: &Terrain,
        hold: Option<TimelinePoint>,
        submit: bool,
        ctx: &mut JobContext<'_>,
    ) -> Result<Option<TimelinePoint>> {
        let mut frame = FrameDecl::new(1);
        let target = frame.import_image(&ImageImport {
            label: "target",
            image: self.target,
            mips: 1,
            layers: 1,
            sharing: Sharing::Exclusive,
            initial: on(ImageState::Undefined),
            last: on(ImageState::CopySource),
            handoff: None,
            ready: hold,
        });
        let camera = frame.import_buffer(&BufferImport {
            label: "camera",
            buffer: self.camera,
            sharing: Sharing::Exclusive,
            initial: on(BufferState::Undefined),
            last: on(BufferState::ShaderRead),
            ready: None,
        });
        let transient = |frame: &mut FrameDecl<'_>, label, format| {
            let desc = TransientImage { label, format, extent: EXTENT, mips: 1, layers: 1 };
            frame.transient_image(&desc)
        };
        let depth = transient(&mut frame, "depth", Format::Depth32Float);
        let targets = Target::G_BUFFER
            .map(|target| transient(&mut frame, target.label(), target.format(LIT)));
        let view = FeatureView::new(target, depth, camera, EXTENT).with_g_buffer(targets);
        let mut draws = GeometryDraws::new();
        terrain.geometry(&mut frame, &view, &mut draws);
        draws.declare(&mut frame, &view, "terrain's test");
        let compiled = self.graph.compile(frame)?;
        let recorded = self.graph.record(compiled, ctx)?;
        if !submit {
            return Ok(None);
        }
        self.graph.submit(recorded).map(Some)
    }
}

// ---- In a renderer's frame ----

/// A stage null takes: the smallest SPIR-V module it reads, of `stage`, with `push` bytes
/// of push block. `crates/renderer/tests/common/mod.rs`, `null_shader`.
fn null_stage(stage: ShaderStage, push: u32) -> CookedShader {
    CookedShader {
        stage,
        target: ShaderTarget::SpirV,
        entry: "main".to_owned(),
        code: [0x0723_0203_u32, 0x0001_0000, 0, 1, 0]
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect(),
        heap: None,
        constants: Vec::new(),
        push_bytes: push,
        inputs: 0,
        outputs: 0,
        workgroup: (stage == ShaderStage::Compute).then_some([64, 1, 1]),
        varyings: Vec::new(),
    }
}

/// The stages a renderer with a scene and a G-buffer takes on null: the scatter, the
/// triangle pass's two, the tag, the vacate, the cull's four and the G-buffer's two, each
/// meeting its row.
/// `crates/renderer/tests/common/mod.rs`, `null_shaders`; `tests/scene_frames.rs`,
/// `stages` and `cull_stages`; `tests/scene_frames/geometry.rs`, `g_buffer_stages`.
struct RendererStages {
    scatter: CookedShader,
    vertex: CookedShader,
    fragment: CookedShader,
    tag: CookedShader,
    vacate: CookedShader,
    /// The cull's four: the reset, the cull, the finish and the compaction.
    cull: [CookedShader; 4],
    g_vertex: CookedShader,
    g_fragment: CookedShader,
}

impl RendererStages {
    fn of(device: &dyn Device) -> Self {
        let float = |id| ConstantSlot { id, ty: ConstantType::Float };
        let vertex = CookedShader {
            constants: vec![float(0)],
            ..null_stage(ShaderStage::Vertex, shader::TRIANGLE_PUSH_BYTES)
        };
        let fragment = CookedShader { outputs: 1, ..null_stage(ShaderStage::Fragment, 0) };
        let cell = float(shader::CELL_SIZE_CONSTANT);
        let axes = ConstantSlot { id: shader::AXES_CONSTANT, ty: ConstantType::Uint };
        let g_vertex = CookedShader {
            constants: vec![cell, axes],
            ..null_stage(ShaderStage::Vertex, shader::GEOMETRY_PUSH_BYTES)
        };
        let capabilities = device.capabilities();
        let array = |kind, binding, capacity| HeapArray { kind, binding, capacity };
        let heap = HeapUse {
            form: HeapForm::FixedArray,
            set: HEAP_SET,
            arrays: vec![
                array(HeapArrayKind::SampledImage2d, 0, capabilities.heap_slots),
                array(HeapArrayKind::Sampler, 1, capabilities.samplers),
            ],
        };
        let g_fragment = CookedShader {
            constants: vec![axes],
            outputs: Target::G_BUFFER_MASK,
            heap: Some(heap),
            ..null_stage(ShaderStage::Fragment, shader::GEOMETRY_PUSH_BYTES)
        };
        Self {
            scatter: null_stage(ShaderStage::Compute, shader::SCATTER_PUSH_BYTES),
            vertex,
            fragment,
            tag: null_stage(ShaderStage::Compute, shader::TAG_PUSH_BYTES),
            vacate: null_stage(ShaderStage::Compute, shader::VACATE_PUSH_BYTES),
            cull: [
                (shader::RESET_PUSH_BYTES, 1),
                (shader::CULL_PUSH_BYTES, shader::CULL_GROUP),
                (shader::FINISH_PUSH_BYTES, 1),
                (shader::COMPACT_PUSH_BYTES, shader::CLUSTER_TRIANGLES),
            ]
            .map(|(push, group)| CookedShader {
                workgroup: Some([group, 1, 1]),
                ..null_stage(ShaderStage::Compute, push)
            }),
            g_vertex,
            g_fragment,
        }
    }
}

/// How a test ends a frame of the renderer and the terrain.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum End {
    /// Submitted, and both told so with its point.
    Submitted,
    /// Recorded and not submitted, and both told it is torn.
    Torn,
    /// Submitted, the renderer told so and the terrain told nothing.
    Neither,
}

/// A renderer with a scene and a G-buffer without the lighting, on a watched null, with the
/// terrain registered, then `after` where one is given; its graph and its target.
pub(super) struct InRenderer {
    device: Arc<Watched>,
    pub renderer: Renderer,
    graph: RenderGraph,
    target: ImageHandle,
}

impl InRenderer {
    pub fn new(
        device: &Arc<Watched>,
        terrain: Terrain,
        after: Option<Box<dyn RenderFeature>>,
    ) -> Self {
        let stages = RendererStages::of(&**device);
        let shaders = Shaders {
            scatter: &stages.scatter,
            vertex: &stages.vertex,
            fragment: &stages.fragment,
            target: LIT,
        };
        let desc = RendererDesc { instances: 8, rows: 64, regions: 2, shaders: Some(shaders) };
        // `crates/renderer/tests/scene_frames.rs`, `capacities` and `every_pipeline`.
        let [reset, cull, finish, compact] = &stages.cull;
        let scene = SceneDesc {
            static_instances: 16,
            mesh_records: 64,
            clusters: 64,
            vertices: 512,
            index_bytes: 2048,
            skin_vertices: 64,
            materials: 16,
            textures: 6,
            texture_bytes: 1024,
            entries: 1024,
            triangles: [256; Pipeline::COUNT],
            skinned_vertices: 64,
            palette_bones: 64,
            arrival_bytes: 4096,
            texture_lanes: 1,
            heap: HeapLayout { caller: 2, transients: 2 },
            shaders: Some(SceneShaders {
                tag: &stages.tag,
                vacate: &stages.vacate,
                skin: None,
                cull: Some(CullShaders { reset, cull, finish, compact }),
            }),
        };
        let g_buffer = GBufferDesc {
            g_buffer: StagePair { vertex: &stages.g_vertex, fragment: &stages.g_fragment },
            lighting: None,
            lights: 0,
        };
        let made = Renderer::with_g_buffer(device.clone(), &desc, &scene, &g_buffer);
        let mut renderer = made.expect("a renderer");
        // `latch` writes a region's camera, and its input is `lactose-input-host`'s, which
        // this crate does not name: the frames here skip it, as the renderer allows, and
        // each camera is written once here instead, so that null's frames read contents
        // something wrote. No assertion reads what a camera holds.
        let cameras: Vec<(BufferHandle, u64)> = {
            let seen = device.seen();
            let cameras = seen.buffers.iter().filter(|buffer| buffer.0 == "cheddar::camera");
            cameras.map(|buffer| (buffer.1, buffer.2)).collect()
        };
        assert!(!cameras.is_empty(), "the renderer's cameras are its own buffers");
        for (camera, size) in cameras {
            device.write_buffer(camera, 0, size, &mut |out| out.fill(0)).expect("a write");
            device.flush_buffer(camera, 0, size).expect("a flush");
        }
        renderer.add_feature(Box::new(terrain));
        if let Some(after) = after {
            renderer.add_feature(after);
        }
        let target = device.create_image(&ImageDesc {
            label: "target",
            format: LIT,
            extent: EXTENT,
            mips: 1,
            layers: 1,
            usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
            memory: ImageMemory::Own,
            sharing: Sharing::Exclusive,
        });
        let graph = RenderGraph::new(device.clone(), &GraphDesc { jobs: 2, plans: 4 });
        Self {
            device: device.clone(),
            renderer,
            graph: graph.expect("a graph"),
            target: target.expect("a target"),
        }
    }

    pub fn terrain(&mut self) -> &mut Terrain {
        self.renderer.feature_mut::<Terrain>().expect("the terrain is registered")
    }

    /// Opens, prepares, declares, compiles and records a frame of the renderer, submits it
    /// but where `end` is `Torn`, and ends it as `end` says: its point where it was
    /// submitted, waited for.
    pub fn frame(&mut self, end: End, ctx: &mut JobContext<'_>) -> Result<Option<TimelinePoint>> {
        loop {
            match self.renderer.open()? {
                Opened::Ready => break,
                Opened::Wait(point) => {
                    assert!(self.device.wait_timeline(point, PATIENCE)?, "a region frees");
                }
                Opened::Unsubmitted => panic!("a region frees"),
            }
        }
        self.renderer.prepare()?;
        let mut frame = FrameDecl::new(1);
        let target = frame.import_image(&ImageImport {
            label: "target",
            image: self.target,
            mips: 1,
            layers: 1,
            sharing: Sharing::Exclusive,
            initial: on(ImageState::Undefined),
            last: on(ImageState::CopySource),
            handoff: None,
            ready: None,
        });
        let view = FrameView { target, extent: EXTENT, fraction: 1.0 };
        let recorded = self
            .renderer
            .declare(&mut frame, &view)
            .and_then(|_| self.graph.compile(frame))
            .and_then(|compiled| self.graph.record(compiled, ctx));
        let recorded = match recorded {
            Ok(recorded) if end != End::Torn => recorded,
            Ok(_) => {
                self.renderer.torn();
                self.terrain().torn();
                return Ok(None);
            }
            Err(error) => {
                self.renderer.torn();
                self.terrain().torn();
                return Err(error);
            }
        };
        let point = self.graph.submit(recorded)?;
        assert!(self.device.wait_timeline(point, PATIENCE)?, "the frame completes");
        self.renderer.submitted(point);
        if end == End::Submitted {
            self.terrain().submitted(point);
        }
        Ok(Some(point))
    }
}
