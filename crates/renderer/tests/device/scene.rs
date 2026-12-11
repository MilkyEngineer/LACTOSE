//! The GPU scene on a Vulkan device (`README.md`, "The scene's proof"): the rows null cannot
//! hold, since null runs no shader. What the vacate, the scatter and the tag wrote is read
//! back through a copy of the place, turn and base streams; what the triangle pass drew,
//! through a copy of the target; what a texture's heap slot holds, through a draw of the
//! conformance suite's `sample.slang` that samples it in the frame that carries it.

use std::sync::Arc;

use lactose_asset_api::{Asset, AssetId, AssetRef, AssetVersion, UntypedHandle};
use lactose_core::Tick;
use lactose_ecs::{RegionId, WorldKind};
use lactose_input_host::LatestSample;
use lactose_math::render::RenderPosition;
use lactose_present_api::{InstanceRow, RenderTransform};
use lactose_render_graph::{
    BufferId, BufferImport, ColourUse, CopyPassDecl, FrameDecl, GraphDesc, ImageId, ImageImport,
    RenderGraph, RenderPassDecl,
};
use lactose_renderer::{
    CameraData, CameraLatch, FrameView, HeapLayout, InstancePlace, InstanceTurn, LatchedCamera,
    Material, MaterialRecord, MaterialTexture, Mesh, MeshCluster, MeshLevel, MeshPart, Opened,
    Pipeline, RegionArrival, Renderer, RendererDesc, SceneDesc, SceneInstance, SceneShaders,
    SceneStats, Shaders, StaticBlock, StaticInstance, Texture, TextureFormat, TextureUse, Vertex,
};
use lactose_rhi_api::{
    AddressMode, BufferCopy, BufferDesc, BufferHandle, BufferImageCopy, BufferState, BufferUsage,
    ColourTargetDesc, Cull, Device, Filter, Format, GraphicsPipelineDesc, GraphicsPipelineHandle,
    HeapSlot, ImageDesc, ImageHandle, ImageMemory, ImageState, ImageUsage, Load, MemoryClass,
    QueueRole, Rect, SamplerDesc, SamplerIndex, Sharing, StageDesc, StateOn, Viewport, WriteMask,
};
use lactose_task::JobContext;

use super::{
    BOOM, CLEAR, EXTENT, Kept, PIXEL_BYTES, PROJECTION, compare, cooked, make_device, placement,
    reference, surely,
};
use crate::common::{PATIENCE, TARGET, executor, in_job, instances, key, world_pass};

/// A cell `2^20` cells from the origin along `+X`: 2^26 metres, where a 32-bit float
/// holds a position to 8 metres.
const FAR: i32 = 1 << 20;

/// A cell past the integers a 32-bit float holds exactly, `2^24`: `2^25 + 1` rounds to
/// `2^25` as a float, so the cell and the next one are no longer told apart.
const EDGE: i32 = (1 << 25) + 1;

/// The heap of every test's scene.
const HEAP: HeapLayout = HeapLayout { caller: 2, transients: 2 };

fn id(name: &str) -> AssetId {
    AssetId::from_name(name)
}

fn handle<T: Asset>(name: &str, asset: T) -> UntypedHandle {
    UntypedHandle::new(id(name), AssetVersion::from_bits(1).expect("non-zero"), asset)
}

/// A material that samples `base` for its base colour, where given, with a linear sampler.
fn material(base: Option<&str>) -> Material {
    const LINEAR: SamplerDesc = SamplerDesc {
        magnify: Filter::Linear,
        minify: Filter::Linear,
        mip: Filter::Linear,
        address_u: AddressMode::ClampToEdge,
        address_v: AddressMode::ClampToEdge,
    };
    let mut textures = [None; 4];
    textures[TextureUse::BaseColour.index()] =
        base.map(|name| MaterialTexture { texture: AssetRef::new(id(name)), sampler: LINEAR });
    Material {
        surface: 0,
        base_colour: [1.0; 4],
        emissive: [0.0; 3],
        alpha_cutoff: 0.5,
        metallic: 0.0,
        roughness: 1.0,
        normal_scale: 1.0,
        occlusion: 1.0,
        textures,
    }
}

/// A mesh of one level and one part of `clusters` clusters of material `material`, each a
/// quad of four vertices and two triangles.
fn mesh(material: &str, clusters: u32) -> Mesh {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for cluster in 0..clusters {
        let at = cluster as f32 * 0.01;
        for (x, y) in [(0.0, 0.0), (0.5, 0.0), (0.5, 0.5), (0.0, 0.5)] {
            vertices.push(Vertex {
                position: [x + at, y, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [x, y],
            });
        }
        indices.extend([0, 1, 2, 0, 2, 3]);
    }
    Mesh {
        radius: 2.0,
        bones: 0,
        levels: vec![MeshLevel { switch: 0.0, parts: 1 }],
        parts: vec![MeshPart { pipeline: Pipeline::new(0).expect("no axis"), clusters }],
        clusters: (0..clusters)
            .map(|_| MeshCluster { vertices: 4, triangles: 2, material: 0 })
            .collect(),
        materials: vec![AssetRef::new(id(material))],
        vertices,
        indices,
        skin: Vec::new(),
    }
}

/// A region's closed set named after `tag`: a material, sampling the texture `texture`
/// where given, a mesh of `clusters` clusters and a block of `instances` of the mesh.
fn set(
    tag: &str,
    texture: Option<Texture>,
    clusters: u32,
    instances: Vec<StaticInstance>,
) -> Vec<UntypedHandle> {
    let names = ["tex", "mat", "mesh", "block"].map(|what| format!("{tag}-{what}"));
    let mut assets = Vec::new();
    let base = texture.map(|texture| {
        assets.push(handle(&names[0], texture));
        names[0].as_str()
    });
    assets.push(handle(&names[1], material(base)));
    assets.push(handle(&names[2], mesh(&names[1], clusters)));
    let block = StaticBlock { meshes: vec![AssetRef::new(id(&names[2]))], instances };
    assets.push(handle(&names[3], block));
    assets
}

/// A static instance of the block's mesh at `transform`.
fn statics(transform: RenderTransform) -> StaticInstance {
    StaticInstance { transform, mesh: 0, scale: 1.0 }
}

/// The row of dynamic instance `n` of the mesh `mesh` at `transform`, not interpolated, so
/// that its line's previous placement is its current one.
fn dynamic(n: u64, mesh: &str, transform: RenderTransform) -> InstanceRow {
    InstanceRow { key: key(n), mesh: AssetRef::new(id(mesh)), transform, no_interpolate: true }
}

/// The scene's capacities, with `arrival_bytes` a frame.
fn capacities(statics: u32, arrival_bytes: u32) -> SceneDesc<'static> {
    let mut triangles = [0; Pipeline::COUNT];
    triangles[0] = 4096;
    SceneDesc {
        static_instances: statics,
        mesh_records: 8,
        clusters: 16,
        vertices: 64,
        index_bytes: 1024,
        skin_vertices: 0,
        materials: 4,
        textures: 4,
        texture_bytes: 1024,
        entries: 1024,
        triangles,
        skinned_vertices: 0,
        palette_bones: 0,
        arrival_bytes,
        texture_lanes: 1,
        heap: HEAP,
        shaders: None,
    }
}

/// The conformance suite's heap read, a draw over the whole of its own target that samples
/// one slot.
struct Sample {
    pipeline: GraphicsPipelineHandle,
    sampler: SamplerIndex,
    target: ImageHandle,
    pixels: BufferHandle,
}

/// A renderer with a scene on the test's device, its graph, its target, and where each
/// frame's copies land.
struct Rig {
    renderer: Renderer,
    graph: RenderGraph,
    input: LatestSample,
    target: ImageHandle,
    pixels: BufferHandle,
    /// The place, turn and base streams and the material table, each read back into a
    /// buffer of its own, with the bytes copied.
    backs: [(BufferHandle, u64); 4],
    sample: Sample,
    /// The dynamic lines, `D`.
    dynamic: u32,
    /// The rows the next frame's server pass writes.
    rows: Option<(u32, Vec<InstanceRow>)>,
}

/// What a frame left, read back once its point was reached.
struct Read {
    camera: LatchedCamera,
    pixels: Vec<[u8; 4]>,
    /// What the sample pass drew, where the frame had one.
    sampled: Option<Vec<[u8; 4]>>,
    /// Every line of the place and turn streams; a static line's base is zero.
    records: Vec<SceneInstance>,
    materials: Vec<u8>,
    stats: SceneStats,
}

impl Rig {
    fn new(device: &Arc<dyn Device>, dynamic: u32, statics: u32, arrival_bytes: u32) -> Self {
        let [scatter, vertex, fragment, tag, vacate] = [
            "renderer/scatter.cs_main",
            "renderer/triangle.vs_main",
            "renderer/triangle.fs_main",
            "renderer/tag.cs_main",
            "renderer/vacate.cs_main",
        ]
        .map(cooked);
        let shaders =
            Shaders { scatter: &scatter, vertex: &vertex, fragment: &fragment, target: TARGET };
        let desc =
            RendererDesc { instances: dynamic, rows: 16, regions: 2, shaders: Some(shaders) };
        let mut scene = capacities(statics, arrival_bytes);
        scene.shaders = Some(SceneShaders { tag: &tag, vacate: &vacate, skin: None, cull: None });
        let renderer = Renderer::with_scene(Arc::clone(device), &desc, &scene).expect("a renderer");
        let graph = RenderGraph::new(Arc::clone(device), &GraphDesc { jobs: 2, plans: 4 })
            .expect("a graph");
        let readback = |size| {
            let desc = BufferDesc {
                label: "scene, read back",
                size,
                usage: BufferUsage::COPY_DESTINATION,
                memory: MemoryClass::Readback,
                sharing: Sharing::Exclusive,
            };
            (device.create_buffer(&desc).expect("a readback"), size)
        };
        let target = |format| {
            let desc = ImageDesc {
                label: "target",
                format,
                extent: EXTENT,
                mips: 1,
                layers: 1,
                usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
                memory: ImageMemory::Own,
                sharing: Sharing::Exclusive,
            };
            device.create_image(&desc).expect("a target")
        };
        let lines = dynamic + statics;
        let backs = [
            readback(u64::from(lines) * u64::from(InstancePlace::BYTES)),
            readback(u64::from(lines) * u64::from(InstanceTurn::BYTES)),
            readback(u64::from(dynamic) * u64::from(SceneInstance::BASE_BYTES)),
            readback(u64::from(scene.materials) * u64::from(MaterialRecord::BYTES)),
        ];
        let (vertex, fragment) =
            (cooked("conformance/sample.vs_main"), cooked("conformance/sample.fs_main"));
        let colour = [ColourTargetDesc { format: Format::Rgba8Unorm, write_mask: WriteMask::ALL }];
        let pipeline = device
            .create_graphics_pipeline(&GraphicsPipelineDesc {
                label: "sample",
                vertex: StageDesc { shader: &vertex, constants: &[] },
                fragment: Some(StageDesc { shader: &fragment, constants: &[] }),
                colour: &colour,
                depth: None,
                cull: Cull::None,
            })
            .expect("the sample's pipeline");
        let sampler = device
            .create_sampler(&SamplerDesc {
                magnify: Filter::Nearest,
                minify: Filter::Nearest,
                mip: Filter::Nearest,
                address_u: AddressMode::ClampToEdge,
                address_v: AddressMode::ClampToEdge,
            })
            .expect("a sampler");
        let sample = Sample {
            pipeline,
            sampler,
            target: target(Format::Rgba8Unorm),
            pixels: readback(PIXEL_BYTES).0,
        };
        Self {
            renderer,
            graph,
            input: LatestSample::new(),
            target: target(TARGET),
            pixels: readback(PIXEL_BYTES).0,
            backs,
            sample,
            dynamic,
            rows: None,
        }
    }

    fn device(&self) -> &Arc<dyn Device> {
        self.renderer.device()
    }

    /// Opens a region, waiting for the point that frees one.
    fn open(&mut self) {
        loop {
            match self.renderer.open().expect("a timeline value") {
                Opened::Ready => return,
                Opened::Wait(point) => {
                    assert!(self.device().wait_timeline(point, PATIENCE).expect("a wait"));
                }
                Opened::Unsubmitted => panic!("a torn frame is followed by `torn`"),
            }
        }
    }

    /// A frame prepared and then torn, as a frame whose submit failed is.
    fn torn(&mut self) {
        self.open();
        self.renderer.prepare().expect("the frame prepares");
        self.renderer.torn();
    }

    /// Opens, writes the rows given, prepares, declares with the streams and the material
    /// table read back and, where `sample` names a slot, the sample pass drawn after the
    /// renderer's passes; then records, latches at `pivot`, submits, waits and reads back.
    fn frame(
        &mut self,
        ctx: &mut JobContext<'_>,
        pivot: RenderPosition,
        sample: Option<u32>,
    ) -> Read {
        self.open();
        if let Some((tick, rows)) = self.rows.take() {
            world_pass(&self.renderer, WorldKind::Server, Tick(tick), true, &rows);
        }
        self.renderer.prepare().expect("the frame prepares");
        let mut decl = FrameDecl::new(1);
        let image = |decl: &mut FrameDecl<'_>, label, image| {
            decl.import_image(&ImageImport {
                label,
                image,
                mips: 1,
                layers: 1,
                sharing: Sharing::Exclusive,
                initial: on(ImageState::Undefined),
                last: on(ImageState::CopySource),
                handoff: None,
                ready: None,
            })
        };
        let readback = |decl: &mut FrameDecl<'_>, buffer| {
            decl.import_buffer(&BufferImport {
                label: "read back",
                buffer,
                sharing: Sharing::Exclusive,
                initial: on(BufferState::Undefined),
                last: on(BufferState::HostRead),
                ready: None,
            })
        };
        let target = image(&mut decl, "target", self.target);
        let view = FrameView { target, extent: EXTENT, fraction: 1.0 };
        let declared = self.renderer.declare(&mut decl, &view).expect("the frame declares");
        let scene = declared.scene.expect("a frame of a renderer with a scene");
        let sampled = sample.map(|slot| {
            let drawn = image(&mut decl, "sampled", self.sample.target);
            let colour = [ColourUse {
                image: drawn,
                mip: 0,
                layer: 0,
                load: Load::Clear([0.0; 4]),
                local_read: false,
            }];
            let slots = [HeapSlot(slot)];
            let pass = RenderPassDecl {
                label: "sample",
                colour: &colour,
                depth: None,
                sampled: &[],
                buffers: &[],
                slots: &slots,
            };
            let (pipeline, sampler) = (self.sample.pipeline, self.sample.sampler);
            decl.render_pass(&pass, move |recorder| {
                recorder.set_viewport(Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: EXTENT.width as f32,
                    height: EXTENT.height as f32,
                    near: 0.0,
                    far: 1.0,
                });
                recorder.set_scissor(Rect { x: 0, y: 0, extent: EXTENT });
                recorder.bind_pipeline(pipeline);
                // `sample.slang`'s block: the slot, the left and the right half's sampler,
                // the side.
                recorder.push_slot(0, HeapSlot(slot));
                recorder.push_bytes(4, &sampler.0.to_le_bytes());
                recorder.push_bytes(8, &sampler.0.to_le_bytes());
                recorder.push_bytes(12, &EXTENT.width.to_le_bytes());
                recorder.draw(0..3, 0..1);
            });
            (drawn, readback(&mut decl, self.sample.pixels))
        });
        let pixels = readback(&mut decl, self.pixels);
        let sources: [BufferId; 4] =
            [declared.places, declared.turns, declared.bases, scene.materials];
        let outs = self.backs.map(|(buffer, size)| (readback(&mut decl, buffer), size));
        let mut images: Vec<ImageId> = vec![target];
        images.extend(sampled.map(|(drawn, _)| drawn));
        let destinations: Vec<BufferId> = [pixels]
            .into_iter()
            .chain(sampled.map(|(_, out)| out))
            .chain(outs.iter().map(|&(out, _)| out))
            .collect();
        decl.copy_pass(
            &CopyPassDecl {
                label: "read back",
                image_sources: &images,
                image_destinations: &[],
                buffer_sources: &sources,
                buffer_destinations: &destinations,
            },
            move |pass| {
                let rect = Rect { x: 0, y: 0, extent: EXTENT };
                let whole = BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect };
                pass.copy_image_to_buffer(target, pixels, &[whole]);
                if let Some((drawn, out)) = sampled {
                    pass.copy_image_to_buffer(drawn, out, &[whole]);
                }
                for (source, (out, size)) in sources.into_iter().zip(outs) {
                    let all = BufferCopy { source_offset: 0, destination_offset: 0, size };
                    pass.copy_buffer(source, out, &[all]);
                }
            },
        );
        let compiled = self.graph.compile(decl).expect("the frame compiles");
        let recorded = self.graph.record(compiled, ctx).expect("the frame records");
        let latch = CameraLatch { pivot, input: &self.input, boom: BOOM, projection: PROJECTION };
        let camera = self.renderer.latch(&latch).expect("the latch");
        let point = self.graph.submit(recorded).expect("the frame submits");
        self.renderer.submitted(point);
        assert!(self.device().wait_timeline(point, PATIENCE).expect("a wait"), "the frame");
        let streams = self.backs.map(|(buffer, size)| self.read(buffer, size));
        let [places, turns, bases, materials] = streams;
        // A static line has no base: the copy reads `D` bases, `instances` pads the rest.
        assert_eq!(bases.len() as u64, u64::from(self.dynamic) * 40);
        Read {
            camera,
            pixels: self.pixels(self.pixels),
            sampled: sample.map(|_| self.pixels(self.sample.pixels)),
            records: instances(&places, &turns, &bases),
            materials,
            stats: self.renderer.scene_stats(),
        }
    }

    /// Frames at `pivot` until nothing is pending, at most `most`; the frames.
    fn carry(&mut self, ctx: &mut JobContext<'_>, most: usize) -> Vec<Read> {
        let mut frames = Vec::new();
        loop {
            frames.push(self.frame(ctx, RenderPosition::default(), None));
            if self.renderer.scene_stats().pending == 0 {
                return frames;
            }
            assert!(frames.len() < most, "carried within {most} frames");
        }
    }

    fn read(&self, buffer: BufferHandle, len: u64) -> Vec<u8> {
        let mut out = Vec::new();
        let device = self.device();
        device.invalidate_buffer(buffer, 0, len).expect("the invalidate");
        device
            .read_buffer(buffer, 0, len, &mut |bytes| out.extend_from_slice(bytes))
            .expect("the read");
        out
    }

    fn pixels(&self, buffer: BufferHandle) -> Vec<[u8; 4]> {
        self.read(buffer, PIXEL_BYTES).as_chunks::<4>().0.to_vec()
    }

    /// Destroys the renderer, its graph and what the test made beside them. Every frame was
    /// waited for.
    fn finish(self) {
        let device = Arc::clone(self.device());
        let Self { renderer, graph, target, pixels, backs, sample, .. } = self;
        drop(graph);
        drop(renderer);
        device.destroy_graphics_pipeline(sample.pipeline).expect("a destroy");
        device.destroy_sampler(sample.sampler).expect("a destroy");
        for buffer in [pixels, sample.pixels].into_iter().chain(backs.map(|(buffer, _)| buffer)) {
            device.destroy_buffer(buffer).expect("a destroy");
        }
        device.destroy_image(target).expect("a destroy");
        device.destroy_image(sample.target).expect("a destroy");
    }
}

/// Runs `body` in a job with the test's device, then drops the device's last holder and
/// fails the test on any message the layer or the driver sent.
fn run(test: &str, body: impl FnOnce(&mut JobContext<'_>, &Arc<dyn Device>) + Send + 'static) {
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

fn on<S>(state: S) -> StateOn<S> {
    StateOn { state, queue: QueueRole::Graphics }
}

/// A pivot in cell `cell`, at its centre.
fn pivot(cell: i32) -> RenderPosition {
    RenderPosition { cell: [cell, 0, 0], offset: [0.0; 3] }
}

// ---- The rows ----

/// The first frame of a scene, and the first after a torn first frame, place a dynamic
/// instance: its line reads back `LIVE`, and every other line of the `D + S` reads back
/// with no flag. The place stream is imported from `Undefined` in every frame, so the
/// first frame's vacate over every line is what defines the flags the triangle pass reads
/// (`README.md`, "A frame with a scene"). A build that records the first vacate after the
/// scatter's placements clears the placed line.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn a_scenes_first_frame_places_after_vacating_every_line() {
    run("a_scenes_first_frame_places_after_vacating_every_line", |ctx, device| {
        for torn_first in [false, true] {
            let mut rig = Rig::new(device, 4, 8, 4096);
            if torn_first {
                rig.torn();
            }
            let at = placement([0; 3], [0.25, 0.0, 0.0], 0.0);
            rig.rows = Some((1, vec![dynamic(1, "absent", at)]));
            let read = rig.frame(ctx, pivot(0), None);
            let flags: Vec<u32> = read.records.iter().map(|record| record.place.flags).collect();
            assert_eq!(flags.len(), 12);
            assert_ne!(flags[0] & InstancePlace::LIVE, 0, "torn first {torn_first}: {flags:?}");
            assert!(
                flags[1..].iter().all(|&flags| flags == 0),
                "torn first {torn_first}: {flags:?}"
            );
            // Its mesh is not resident: the tag the frame wrote is `NO_MESH`.
            assert_eq!(read.records[0].place.mesh, InstancePlace::NO_MESH);
            assert_eq!(read.stats.unresolved, 1);
            rig.finish();
        }
    });
}

/// Tags under held instances: dynamic instances 1 and 2 of a mesh not yet admitted and 3
/// of one never admitted, then the mesh's region admitted under an `arrival_bytes` that
/// carries it over several frames, then released. Each frame's place stream read back:
/// each line of the mesh `NO_MESH` until the frame whose readback holds the mesh's
/// records, the mesh's record from then on, `NO_MESH` again in the frame after the
/// release; instance 3's `NO_MESH` throughout. `SceneStats::retags` counts one walk at the
/// arrival and one at the departure, and none in a frame with neither; the block's lines
/// are `LIVE` while held and read back with no flag after the release.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn tags_follow_a_mesh_in_and_out_under_held_instances() {
    run("tags_follow_a_mesh_in_and_out_under_held_instances", |ctx, device| {
        let mut rig = Rig::new(device, 4, 4, 96);
        let rows = [(1, "t-mesh", 0.0), (2, "t-mesh", 0.5), (3, "never", 1.0)]
            .map(|(n, mesh, x)| dynamic(n, mesh, placement([0; 3], [x, 0.0, 0.0], 0.0)));
        rig.rows = Some((1, rows.to_vec()));
        let first = rig.frame(ctx, pivot(0), None);
        let tags =
            |read: &Read| -> Vec<u32> { read.records[..3].iter().map(|r| r.place.mesh).collect() };
        assert_eq!(tags(&first), [InstancePlace::NO_MESH; 3]);
        assert_eq!((first.stats.retags, first.stats.unresolved), (0, 3));
        let idle = rig.frame(ctx, pivot(0), None);
        assert_eq!(idle.stats.retags, 0, "no walk in a frame with no arrival");
        let block: Vec<StaticInstance> =
            (0..2).map(|i| statics(placement([i, 0, 0], [0.0; 3], 0.0))).collect();
        let assets = set("t", None, 6, block);
        let admitted = rig
            .renderer
            .admit(&RegionArrival { region: RegionId(1), assets: &assets })
            .expect("admitted");
        let held = admitted.block.expect("a block");
        let frames = rig.carry(ctx, 32);
        assert!(frames.len() > 2, "the mesh is carried over several frames: {}", frames.len());
        let mut whole = None;
        for (at, read) in frames.iter().enumerate() {
            let tags = tags(read);
            assert_eq!(tags[2], InstancePlace::NO_MESH, "frame {at}");
            match whole {
                None if tags[..2] == [InstancePlace::NO_MESH; 2] => {
                    assert_eq!(read.stats.retags, 0, "frame {at}");
                }
                None => {
                    // The mesh table's first record, the mesh's, is in this frame's readback
                    // of the streams' frame: the tag names it.
                    assert_eq!(tags[..2], [0, 0], "frame {at}");
                    assert_eq!((read.stats.retags, read.stats.unresolved), (1, 1), "frame {at}");
                    whole = Some(at);
                }
                Some(_) => {
                    assert_eq!(tags[..2], [0, 0], "frame {at}");
                    assert_eq!(read.stats.retags, 1, "frame {at}");
                }
            }
        }
        assert!(whole.is_some_and(|at| at > 0), "the mesh is tagged once whole: {whole:?}");
        let last = frames.last().expect("a frame");
        let first_static = held.first.index() as usize;
        for line in first_static..first_static + 2 {
            assert_ne!(last.records[line].place.flags & InstancePlace::LIVE, 0, "line {line}");
        }
        rig.renderer.release(RegionId(1)).expect("released");
        let after = rig.frame(ctx, pivot(0), None);
        assert_eq!(tags(&after), [InstancePlace::NO_MESH; 3]);
        assert_eq!((after.stats.retags, after.stats.unresolved), (2, 3));
        for line in first_static..first_static + 2 {
            assert_eq!(after.records[line].place.flags, 0, "line {line} after the release");
        }
        let idle = rig.frame(ctx, pivot(0), None);
        assert_eq!(idle.stats.retags, 2, "no walk in a frame with no departure");
        rig.finish();
    });
}

/// Cell plus offset: a static instance in cell `2^20` along `+X` and a dynamic instance in
/// the origin cell, each at the same offset and turn, drawn by the triangle pass under a
/// camera in the same cell as each. The two images are equal, and each is the CPU
/// reference of `SceneInstance::drawn` for its instance alone. With `D` seven, the static
/// line's slot, seven, takes slot zero's colour. A build that computes the centre from
/// absolute positions in 32-bit floats rounds the far instance's offset to 8 metres.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn an_instance_far_from_the_origin_draws_as_one_at_the_origin() {
    run("an_instance_far_from_the_origin_draws_as_one_at_the_origin", |ctx, device| {
        let offset = [0.3, -0.2, 0.0];
        let mut rig = Rig::new(device, 7, 1, 4096);
        let assets = set("far", None, 1, vec![statics(placement([FAR, 0, 0], offset, 0.4))]);
        let admitted = rig
            .renderer
            .admit(&RegionArrival { region: RegionId(1), assets: &assets })
            .expect("admitted");
        assert_eq!(admitted.block.expect("a block").first.index(), 7);
        rig.rows = Some((1, vec![dynamic(1, "far-mesh", placement([0; 3], offset, 0.4))]));
        rig.carry(ctx, 8);
        let origin = rig.frame(ctx, pivot(0), None);
        let far = rig.frame(ctx, pivot(FAR), None);
        assert_eq!(origin.camera.data.clip_from_cell, far.camera.data.clip_from_cell);
        assert_eq!(far.camera.data.cell, [FAR, 0, 0]);
        let alone = |read: &Read, line: usize, camera: &CameraData| {
            reference(&read.records[line..=line], camera, 1.0)
        };
        let expected = alone(&origin, 0, &origin.camera.data);
        assert!(surely(&expected, 0) > 100, "the instance is in view");
        compare("at the origin", &origin.pixels, &expected);
        compare("far", &far.pixels, &alone(&far, 7, &far.camera.data));
        assert!(origin.pixels == far.pixels, "the far image is the origin's");
        assert!(origin.pixels.iter().any(|&pixel| pixel != CLEAR));
        rig.finish();
    });
}

/// Section 12.4's rule, that the vertex stage subtracts the camera's cell from the
/// instance's as integers before anything becomes a float: the camera in cell [`EDGE`],
/// 31.85 metres along `+X`, and a static instance in the next cell, 31.85 metres back,
/// so the two are 0.3 metres apart, as in the test above. The image is the CPU reference
/// of `SceneInstance::drawn` for the instance alone. A stage that takes either position
/// as a float first loses the cells' difference, 64 metres, and draws the instance off
/// the target. The same-cell test above cannot hold the rule: where the camera and the
/// instance share a cell, fast math may cancel the two cells' products exactly.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn an_instance_in_the_next_cell_past_a_floats_integers_draws_from_the_cells_difference() {
    let name =
        "an_instance_in_the_next_cell_past_a_floats_integers_draws_from_the_cells_difference";
    run(name, |ctx, device| {
        let mut rig = Rig::new(device, 7, 1, 4096);
        let at = placement([EDGE + 1, 0, 0], [-31.85, -0.2, 0.0], 0.4);
        let assets = set("edge", None, 1, vec![statics(at)]);
        let admitted = rig
            .renderer
            .admit(&RegionArrival { region: RegionId(1), assets: &assets })
            .expect("admitted");
        assert_eq!(admitted.block.expect("a block").first.index(), 7);
        rig.carry(ctx, 8);
        let eye = RenderPosition { cell: [EDGE, 0, 0], offset: [31.85, 0.0, 0.0] };
        let read = rig.frame(ctx, eye, None);
        assert_eq!(read.camera.data.cell, [EDGE, 0, 0]);
        let expected = reference(&read.records[7..=7], &read.camera.data, 1.0);
        assert!(surely(&expected, 0) > 100, "the instance is in view");
        compare("the next cell", &read.pixels, &expected);
        rig.finish();
    });
}

/// The heap: a material whose base colour samples a texture and whose other uses are
/// absent. The texture, two texels of `Rgba8Unorm`, is sampled through its slot by a draw
/// after the renderer's passes in the frame that carries it, the first after the
/// two that carry the defaults, its left half the first
/// texel and its right half the second; the material table read back names the
/// texture's slot for the base colour, the flat normal's for the normal and white's for
/// the other two, each with its sampler; then the region is released and the frames run
/// until the slot is cleared, with nothing the layer or the driver says.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn a_texture_is_sampled_through_its_slot_in_the_frame_that_carries_it() {
    run("a_texture_is_sampled_through_its_slot_in_the_frame_that_carries_it", |ctx, device| {
        let mut rig = Rig::new(device, 2, 1, 4096);
        let [left, right] = [[40, 120, 200, 255], [210, 30, 90, 255]];
        let texture = Texture {
            format: TextureFormat::Rgba8Unorm,
            width: 2,
            height: 1,
            mips: 1,
            texels: [left, right].concat(),
        };
        // The defaults' texels, one a frame through the one lane of a mip, first.
        let defaults = rig.carry(ctx, 4);
        assert_eq!(defaults.len(), 2, "the white texture, then the flat normal");
        let at = placement([0; 3], [0.0; 3], 0.0);
        let assets = set("heap", Some(texture), 1, vec![statics(at)]);
        rig.renderer
            .admit(&RegionArrival { region: RegionId(1), assets: &assets })
            .expect("admitted");
        // The defaults hold the first two of the textures' slots; the texture, the next.
        let slot = HEAP.texture_first() + 2;
        let read = rig.frame(ctx, pivot(0), Some(slot));
        assert_eq!(read.stats.pending, 0, "carried in one frame");
        let sampled = read.sampled.expect("the sample pass");
        let half = EXTENT.width as usize / 2;
        for (at, pixel) in sampled.iter().enumerate() {
            let expected = if at % (EXTENT.width as usize) < half { left } else { right };
            assert_eq!(*pixel, expected, "pixel {at}");
        }
        let words: [u32; 4] = core::array::from_fn(|usage| {
            let at = 48 + 4 * usage;
            u32::from_le_bytes(read.materials[at..at + 4].try_into().expect("a word"))
        });
        let mask = (1 << MaterialRecord::SLOT_BITS) - 1;
        let first = HEAP.texture_first();
        assert_eq!(words.map(|word| word & mask), [slot, first + 1, first, first], "{words:x?}");
        let sampler = |word: u32| word >> MaterialRecord::SLOT_BITS;
        assert!(sampler(words[1]) == sampler(words[2]) && sampler(words[2]) == sampler(words[3]));
        assert_ne!(sampler(words[0]), sampler(words[1]), "the texture's own sampler");
        rig.renderer.release(RegionId(1)).expect("released");
        for _ in 0..4 {
            rig.frame(ctx, pivot(0), None);
        }
        rig.finish();
    });
}
