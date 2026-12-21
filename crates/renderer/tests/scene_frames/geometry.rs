//! The geometry pass without the lighting, on null (`README.md`, "The G-buffer's proof"): the
//! pass's declaration, its draws, which are criterion 1(a)'s, and the head's pushes, read from
//! the logged encoder; the sixteen pipelines made at load and none after; `with_g_buffer`'s
//! refusals and a stage mutated in each column, with nothing left made; a provider's draws
//! alone and in a renderer's frame; and the motion record the latch writes after the view.

use lactose_renderer::graph::{BufferAccess, BufferUse, TransientImage};
use lactose_renderer::{
    CameraData, ColourTargets, CullCounts, FeatureView, GeometryDraws, LightRecord, MotionView,
    PassType, RenderFeature, StagePair, Target, ViewData,
};
use lactose_rhi_api::{
    BufferImageCopy, BufferTransition, Capabilities, Constant, ConstantSlot, ConstantType,
    ConstantValue, Format, GraphicsPipelineDesc, GraphicsPipelineHandle, HEAP_SET, HeapArray,
    HeapArrayKind, HeapForm, HeapSlot, HeapUse, ImageRange, ImageTransition, Rect, StageDesc,
    Submit,
};

use super::*;

pub(super) mod lighting;

/// A logged null of six colour attachments, the least `with_g_buffer` takes.
pub(super) fn six() -> Arc<Logged> {
    Logged::of(Capabilities { colour_attachments: 6, ..Capabilities::LEAST })
}

/// The G-buffer's two stages as null takes them, each meeting its row of "The G-buffer's
/// shader interface"; the fragment stage reaches the heap of `device`, as the cooked one
/// does.
pub(super) fn g_buffer_stages(device: &dyn Device) -> [CookedShader; 2] {
    let cell = ConstantSlot { id: shader::CELL_SIZE_CONSTANT, ty: ConstantType::Float };
    let axes = ConstantSlot { id: shader::AXES_CONSTANT, ty: ConstantType::Uint };
    let vertex = CookedShader {
        push_bytes: shader::GEOMETRY_PUSH_BYTES,
        constants: vec![cell, axes],
        ..null_shader(ShaderStage::Vertex)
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
    let fragment = CookedShader {
        push_bytes: shader::GEOMETRY_PUSH_BYTES,
        constants: vec![axes],
        outputs: Target::G_BUFFER_MASK,
        heap: Some(heap),
        ..null_shader(ShaderStage::Fragment)
    };
    [vertex, fragment]
}

/// The description of a G-buffer without the lighting over `stages`.
pub(super) fn g_buffer(stages: &[CookedShader; 2]) -> GBufferDesc<'_> {
    let g_buffer = StagePair { vertex: &stages[0], fragment: &stages[1] };
    GBufferDesc { g_buffer, lighting: None, lights: 0 }
}

/// The capacities of these tests: `culled`'s, and room for triangles of every pipeline.
pub(super) fn every_pipeline(scene: &mut SceneDesc<'_>) {
    culled(scene);
    scene.triangles = [256; Pipeline::COUNT];
}

/// A rig of a renderer `with_g_buffer` made on a logged null of six attachments.
fn g_buffer_rig() -> Rig {
    let device = six();
    let stages = g_buffer_stages(&*device);
    Rig::made(device, every_pipeline, Some(&g_buffer(&stages)))
}

/// Region 1's set, with a mesh of one part of each of `axes`' pipelines, named `axes{n}`;
/// a mesh of a skinned pipeline has a bone.
fn of_pipelines(axes: &[u32]) -> Vec<UntypedHandle> {
    r1(axes.iter().map(|&n| {
        let pipeline = Pipeline::new(n).expect("a pipeline's axes");
        let mut mesh = many("r1-mat", 2);
        mesh.parts[0].pipeline = pipeline;
        if pipeline.has(Pipeline::SKINNED) {
            mesh.bones = 1;
            mesh.skin = skin(mesh.vertices.len());
        }
        handle(&format!("axes{n}"), 1, mesh)
    }))
}

/// The one live buffer of `device` labelled `label`, as a logged line names it.
fn named(device: &Logged, label: &str) -> String {
    match device.labelled(label).as_slice() {
        [one] => one.clone(),
        many => panic!("one buffer labelled `{label}`, not {many:?}"),
    }
}

/// The handles a logged line names, in its order: `Handle(index v generation)` each.
fn handles(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("Handle(") {
        let end = at + rest[at..].find(')').expect("a closed handle") + 1;
        out.push(rest[at..end].to_owned());
        rest = &rest[end..];
    }
    out
}

impl Frame {
    /// The lines of the render pass labelled `label`, from its `begin_render_pass` to its
    /// `end_pass`, both included.
    fn pass(&self, label: &str) -> &[String] {
        let begin = format!("begin_render_pass {label} ");
        let first = self.find(label, |line| line.starts_with(&begin));
        let length = self.lines[first..].iter().position(|line| line == "end_pass");
        &self.lines[first..=first + length.expect("the pass's end")]
    }
}

/// The parts of a logged `begin_render_pass` line: its colour, its depth, its slots and
/// its buffers.
fn declared(line: &str) -> [&str; 4] {
    let colour = line.split_once(" colour ").expect("colour").1;
    let (colour, depth) = colour.split_once(" depth ").expect("depth");
    let (depth, slots) = depth.split_once(" slots ").expect("slots");
    let (slots, buffers) = slots.split_once(" buffers ").expect("buffers");
    [colour, depth, slots, buffers]
}

/// The lines a renderer's geometry pass records for its draws, worked from "The geometry
/// pass": for each pipeline of `axes`, ascending, its bind and the index buffer's, the
/// head whole before the first and the vertices' address where `SKINNED` changes, and one
/// indexed indirect draw at its offset of the arguments.
fn scene_draws(device: &Logged, pipelines: &[String], axes: &[u32], fraction: f32) -> Vec<String> {
    let buffer = |label| named(device, label);
    let (compacted, arguments) = (buffer("cheddar::compacted"), buffer("cheddar::arguments"));
    let mut out = Vec::new();
    let mut before = None;
    for &n in axes {
        let pipeline = Pipeline::new(n).expect("axes");
        out.push(format!("bind_graphics_pipeline {}", pipelines[n as usize]));
        out.push(format!("bind_index_buffer {compacted} 0"));
        let skinned = pipeline.has(Pipeline::SKINNED);
        let pool = buffer(if skinned { "cheddar::skinned" } else { "cheddar::vertex-pool" });
        match before {
            None => {
                out.push("push_address 0 CAMERA 0".to_owned());
                for (at, label) in
                    [(8, "cheddar::entry-table"), (16, "cheddar::places"), (24, "cheddar::turns")]
                {
                    out.push(format!("push_address {at} {} 0", buffer(label)));
                }
                out.push(format!("push_address 32 {pool} 0"));
                out.push(format!("push_address 40 {} 0", buffer("cheddar::clusters")));
                out.push(format!("push_address 48 {} 0", buffer("cheddar::materials")));
                let mut tail = [0; 8];
                tail[..4].copy_from_slice(&fraction.to_le_bytes());
                out.push(format!("push_bytes 56 {tail:?}"));
            }
            Some(was) if was != skinned => out.push(format!("push_address 32 {pool} 0")),
            Some(_) => {}
        }
        before = Some(skinned);
        let offset = CullCounts::draw_offset(pipeline);
        out.push(format!("draw_indexed_indirect {arguments} {offset} 1 20"));
    }
    out
}

/// The handles of the G-buffer's sixteen pipelines, by `Pipeline::index`, in the order
/// `device` made them.
fn g_buffer_pipelines(device: &Logged) -> Vec<String> {
    let made = device.graphics();
    let ours = made.iter().filter(|line| line.contains(" cheddar::g-buffer "));
    ours.map(|line| handles(line)[0].clone()).collect()
}

/// The commands of a geometry pass that bind, push or draw, with the camera's handle,
/// the pass's first buffer, written `CAMERA`.
fn draws_of(pass: &[String]) -> Vec<String> {
    let camera = handles(declared(&pass[0])[3])[0].clone();
    let drawn = ["bind_", "push_", "draw", "local_read"];
    let kept = pass.iter().filter(|line| drawn.iter().any(|prefix| line.starts_with(prefix)));
    kept.map(|line| line.replace(&camera, "CAMERA")).collect()
}

/// Criterion 1(a), with the head's pushes: a frame draws one indexed indirect draw of a
/// count of one for each pipeline with a resident part, in ascending order, and no other
/// draw; the head is pushed whole before the first, and the vertices' address alone again
/// where `SKINNED` changes, over unskinned and skinned pipelines interleaved. A frame
/// before any mesh is resident draws nothing and pushes nothing.
#[test]
fn a_frame_draws_once_for_each_pipeline_with_a_resident_part() {
    run(|ctx| {
        let mut rig = g_buffer_rig();
        let empty = ok(rig.frame(ctx));
        let draws = draws_of(empty.pass("cheddar::geometry"));
        assert_eq!(draws, Vec::<String>::new(), "no resident mesh");
        // Pipelines 2, 3 and the rest have no resident part; 1 follows 0 with the same
        // pool, and 4, 8 and 12 change it each.
        let axes = [0, 1, 4, 8, 12];
        ok(rig.renderer.admit(&arrival(1, &of_pipelines(&axes))));
        rig.fraction = 0.375;
        let frames = rig.carry(ctx, 8);
        let last = frames.last().expect("a frame");
        let pipelines = g_buffer_pipelines(&rig.device);
        assert_eq!(pipelines.len(), Pipeline::COUNT);
        let want = scene_draws(&rig.device, &pipelines, &axes, 0.375);
        assert_eq!(draws_of(last.pass("cheddar::geometry")), want);
        // No draw of the frame is outside the geometry pass: there is no triangle pass.
        let drawn = last.lines.iter().filter(|line| line.starts_with("draw"));
        assert_eq!(drawn.count(), axes.len(), "{:?}", last.lines);
        assert!(!last.lines.iter().any(|line| line.starts_with("begin_render_pass cheddar::tri")));
    });
}

/// The pass's declaration, as the backend is handed it: six colour attachments, the
/// frame's target cleared to `CLEAR` and the five transients of `Target::G_BUFFER`'s
/// order and formats cleared to zero, none a local read; the depth cleared to one; the
/// scene's listed slots; and the renderer's ten buffers once each, in "The geometry
/// pass"'s order and uses.
#[test]
fn the_geometry_pass_is_declared_with_six_attachments_and_its_buffers_once() {
    run(|ctx| {
        let mut rig = g_buffer_rig();
        ok(rig.renderer.admit(&arrival(1, &of_pipelines(&[0]))));
        let frames = rig.carry(ctx, 8);
        let last = frames.last().expect("a frame");
        let pass = last.pass("cheddar::geometry");
        let [colour, depth, slots, buffers] = declared(&pass[0]);
        let images = handles(colour);
        assert_eq!(images.len(), Target::COUNT);
        assert_eq!(images[0], format!("{:?}", rig.target));
        let made = rig.device.images();
        for (image, target) in images[1..].iter().zip(Target::G_BUFFER) {
            let found = made.iter().rev().find(|(_, _, handle)| format!("{handle:?}") == *image);
            let (label, format, _) = found.expect("a transient the graph made");
            assert_eq!((label.as_str(), *format), (target.label(), target.format(TARGET)));
        }
        let clear = format!("Clear({:?}), false)", shader::CLEAR);
        let zero = format!("Clear({:?}), false)", [0.0_f32; 4]);
        assert_eq!(colour.matches(&clear).count(), 1, "{colour}");
        assert_eq!(colour.matches(&zero).count(), 5, "{colour}");
        assert!(!colour.contains("true"), "no local read without the lighting: {colour}");
        assert_eq!(depth, "Some(Clear(1.0))");
        // The two defaults and the region's texture, from `texture_first`.
        let first = HeapLayout { caller: 2, transients: 2 }.texture_first();
        assert_eq!(slots, format!("{:?}", [first, first + 1, first + 2].map(HeapSlot)));
        let labels: Vec<String> = handles(buffers)
            .iter()
            .map(|buffer| rig.device.label(buffer).expect("a buffer the device made"))
            .collect();
        let want = [
            "cheddar::camera",
            "cheddar::entry-table",
            "cheddar::places",
            "cheddar::turns",
            "cheddar::vertex-pool",
            "cheddar::skinned",
            "cheddar::clusters",
            "cheddar::materials",
        ];
        assert_eq!(labels, want);
        assert_eq!(buffers.matches("ShaderRead").count(), want.len(), "{buffers}");
        // The index and the arguments are no stage's reach, so not the backend's: the
        // graph holds the draws' uses to them, which `draws_of` reads.
        let compacted = named(&rig.device, "cheddar::compacted");
        let arguments = named(&rig.device, "cheddar::arguments");
        assert!(pass.contains(&format!("bind_index_buffer {compacted} 0")));
        assert!(
            pass.iter()
                .any(|line| line.starts_with(&format!("draw_indexed_indirect {arguments} ")))
        );
    });
}

/// `with_g_buffer` makes the sixteen pipelines at load, each from the two stages with its
/// axes and the cell size, the G-buffer pass type's targets, depth and the pipeline's
/// cull; frames make none after.
#[test]
fn the_sixteen_pipelines_are_made_at_load_and_none_after() {
    run(|ctx| {
        let mut rig = g_buffer_rig();
        let made = rig.device.graphics();
        let ours: Vec<&String> =
            made.iter().filter(|line| line.contains(" cheddar::g-buffer ")).collect();
        assert_eq!(ours.len(), Pipeline::COUNT);
        let colour = ColourTargets::of(PassType::GBuffer, TARGET);
        let colour: Vec<_> =
            colour.as_slice().iter().map(|target| (target.format, target.write_mask)).collect();
        let cell = Constant {
            id: shader::CELL_SIZE_CONSTANT,
            value: ConstantValue::Float(RenderPosition::CELL_SIZE),
        };
        for (line, pipeline) in ours.iter().zip((0..).map_while(Pipeline::new)) {
            let axes = Constant {
                id: shader::AXES_CONSTANT,
                value: ConstantValue::Uint(pipeline.index()),
            };
            let want = format!(
                "cheddar::g-buffer {:?} colour {colour:?} depth {:?} vertex {:?} fragment {:?}",
                pipeline.cull(),
                Some(PassType::GBuffer.depth()),
                [cell, axes],
                Some([axes]),
            );
            assert_eq!(line.split_once(' ').expect("a handle").1, want);
        }
        ok(rig.renderer.admit(&arrival(1, &of_pipelines(&[0, 5]))));
        rig.carry(ctx, 8);
        assert_eq!(rig.device.graphics(), made, "no pipeline is made after load");
    });
}

/// `make_with` of a G-buffer on `device`, with `stages` edited by `edit` first.
fn with_stages(device: Arc<Logged>, edit: impl FnOnce(&mut [CookedShader; 2])) -> Result<Renderer> {
    let mut stages = g_buffer_stages(&*device);
    edit(&mut stages);
    make_with(device, every_pipeline, Some(&g_buffer(&stages)))
}

/// Each stage is held to its row of "The G-buffer's shader interface": one mutation for
/// each column, the kind, the push block, a constant missing, retyped or extra, the heap
/// on the vertex stage, the inputs, the outputs and the workgroup, each refused with
/// `InvalidData` before anything is made.
#[test]
fn a_g_buffer_stage_that_misses_its_row_is_refused_and_nothing_is_made() {
    type Mutation = (&'static str, usize, fn(&mut CookedShader));
    let mutations: [Mutation; 17] = [
        ("vertex: kind", 0, |s| s.stage = ShaderStage::Fragment),
        ("vertex: push bytes", 0, |s| s.push_bytes = shader::TRIANGLE_PUSH_BYTES),
        ("vertex: no axes", 0, |s| s.constants.truncate(1)),
        ("vertex: axes a float", 0, |s| s.constants[1].ty = ConstantType::Float),
        ("vertex: a third constant", 0, |s| {
            s.constants.push(ConstantSlot { id: 2, ty: ConstantType::Uint });
        }),
        ("vertex: the heap", 0, |s| {
            s.heap = Some(HeapUse { form: HeapForm::FixedArray, set: HEAP_SET, arrays: vec![] });
        }),
        ("vertex: an input", 0, |s| s.inputs = 1),
        ("vertex: an output", 0, |s| s.outputs = 1),
        ("vertex: a workgroup", 0, |s| s.workgroup = Some([1, 1, 1])),
        ("fragment: kind", 1, |s| s.stage = ShaderStage::Vertex),
        ("fragment: push bytes", 1, |s| s.push_bytes = 0),
        ("fragment: the cell size", 1, |s| {
            s.constants.insert(0, ConstantSlot { id: 0, ty: ConstantType::Float });
        }),
        ("fragment: no axes", 1, |s| s.constants.clear()),
        ("fragment: an input", 1, |s| s.inputs = 1 << 1),
        ("fragment: the lit target", 1, |s| s.outputs = Target::G_BUFFER_MASK | Target::LIT_MASK),
        ("fragment: four targets", 1, |s| s.outputs = Target::G_BUFFER_MASK & !(1 << 5)),
        ("fragment: a workgroup", 1, |s| s.workgroup = Some([1, 1, 1])),
    ];
    for (what, stage, mutate) in mutations {
        let device = six();
        let refused = with_stages(device.clone(), |stages| mutate(&mut stages[stage]));
        let kind = refused.err().map(|error| error.kind());
        assert_eq!(kind, Some(ErrorKind::InvalidData), "{what}");
        assert_eq!((device.live(), device.creates()), ([0; 5], 0), "{what}");
    }
    // The unmutated pair is taken, so each refusal above is its mutation's.
    let device = six();
    ok(with_stages(device.clone(), |_| {}));
}

/// `make_with` of a G-buffer on `device` with `target` as the lit target's format and
/// the scene's and the G-buffer's descriptions edited.
fn refused_by(
    device: Arc<Logged>,
    target: Format,
    edit: impl FnOnce(&mut SceneDesc<'_>),
    lights: u32,
) -> Option<ErrorKind> {
    let [scatter, vertex, fragment] = null_shaders();
    let shaders = Shaders { scatter: &scatter, vertex: &vertex, fragment: &fragment, target };
    let desc = RendererDesc { instances: D, rows: 64, regions: 2, shaders: Some(shaders) };
    let [tag, vacate] = stages();
    let mut scene = capacities(4096);
    scene.shaders = Some(SceneShaders { tag: &tag, vacate: &vacate, skin: None, cull: None });
    every_pipeline(&mut scene);
    edit(&mut scene);
    let stages = g_buffer_stages(&*device);
    let g_buffer = GBufferDesc { lights, ..g_buffer(&stages) };
    let made = Renderer::with_g_buffer(device.clone(), &desc, &scene, &g_buffer);
    let refused = made.err().map(|error| error.kind());
    if refused.is_some() {
        assert_eq!((device.live(), device.creates()), ([0; 5], 0), "{refused:?}");
    }
    refused
}

/// One description for each row of "The G-buffer's errors" that is `cull`'s, each refused
/// before anything is made: the scene with no shaders, or none for the cull; `lights`
/// above `LightRecord::MAX`, and not zero without the lighting; a device of fewer than six
/// colour attachments; a lit target's format `Target::lit_format` refuses. Then a
/// pipeline's create made to fail, the first, the ninth and the last of the sixteen,
/// after which nothing is left made.
#[test]
fn with_g_buffer_refuses_each_row_and_leaves_nothing_made() {
    let invalid = Some(ErrorKind::InvalidData);
    let unsupported = Some(ErrorKind::Unsupported);
    let no_shaders = |scene: &mut SceneDesc<'_>| scene.shaders = None;
    assert_eq!(refused_by(six(), TARGET, no_shaders, 0), invalid, "no scene shaders");
    let no_cull = |scene: &mut SceneDesc<'_>| {
        if let Some(shaders) = &mut scene.shaders {
            shaders.cull = None;
        }
    };
    assert_eq!(refused_by(six(), TARGET, no_cull, 0), invalid, "no cull");
    let many = LightRecord::MAX + 1;
    assert_eq!(refused_by(six(), TARGET, |_| {}, many), invalid, "lights above the most");
    assert_eq!(refused_by(six(), TARGET, |_| {}, 1), invalid, "lights without the lighting");
    let four = Logged::new();
    assert_eq!(four.capabilities().colour_attachments, 4);
    assert_eq!(refused_by(four, TARGET, |_| {}, 0), unsupported, "four attachments");
    for format in [Format::Rgba8Srgb, Format::Bgra8Srgb, Format::Rgba16Float] {
        assert!(!Target::lit_format(format));
        assert_eq!(refused_by(six(), format, |_| {}, 0), unsupported, "{format:?}");
    }
    assert_eq!(refused_by(six(), Format::Bgra8Unorm, |_| {}, 0), None);

    // The sixteen pipelines are the G-buffer's, the last graphics pipelines a renderer
    // that is made creates.
    let device = six();
    drop(ok(with_stages(device.clone(), |_| {})));
    let kinds = device.created();
    let graphics: Vec<u64> =
        (1..).zip(&kinds).filter(|(_, kind)| **kind == "graphics").map(|(at, _)| at).collect();
    let ours = &graphics[graphics.len() - Pipeline::COUNT..];
    for at in [ours[0], ours[8], ours[15]] {
        let device = six();
        device.fail_at(Some(at));
        let refused = with_stages(device.clone(), |_| {}).err().map(|error| error.kind());
        assert_eq!(refused, Some(ErrorKind::ResourceExhausted), "create {at}");
        assert_eq!(device.created().last(), Some(&"graphics"), "create {at}");
        assert_eq!(device.live(), [0; 5], "create {at}");
    }
}

/// A provider in the geometry pass: a pipeline of the G-buffer pass type made from the
/// two stages, and a buffer of its own that its draw reaches by an address, named to the
/// pass with a heap slot. Its draw pushes the camera's address at 0 and `marker` at 56.
struct Provider {
    pipeline: GraphicsPipelineHandle,
    buffer: BufferHandle,
    marker: u8,
    /// The caller's slot its draw samples.
    slot: HeapSlot,
    /// Whether it names the camera to the pass, which a provider does not.
    names_camera: bool,
}

impl Provider {
    fn new(device: &dyn Device, marker: u8, names_camera: bool) -> Self {
        let [vertex, fragment] = g_buffer_stages(device);
        let cell = Constant {
            id: shader::CELL_SIZE_CONSTANT,
            value: ConstantValue::Float(RenderPosition::CELL_SIZE),
        };
        let axes = Constant { id: shader::AXES_CONSTANT, value: ConstantValue::Uint(0) };
        let colour = ColourTargets::of(PassType::GBuffer, TARGET);
        let desc = GraphicsPipelineDesc {
            label: "provider",
            vertex: StageDesc { shader: &vertex, constants: &[cell, axes] },
            fragment: Some(StageDesc { shader: &fragment, constants: &[axes] }),
            colour: colour.as_slice(),
            depth: Some(PassType::GBuffer.depth()),
            cull: Pipeline::new(0).expect("no axis").cull(),
        };
        let pipeline = device.create_graphics_pipeline(&desc).expect("a provider's pipeline");
        let buffer = device
            .create_buffer(&BufferDesc {
                label: "provider",
                size: 64,
                usage: BufferUsage::DEVICE_ADDRESS,
                memory: MemoryClass::Upload,
                sharing: Sharing::Exclusive,
            })
            .expect("a provider's buffer");
        let zeros = |out: &mut [u8]| out.fill(0);
        device.write_buffer(buffer, 0, 64, &mut { zeros }).expect("the buffer's bytes");
        // One of `HeapLayout::caller`'s two, which the client gave the provider.
        let slot = HeapSlot(u32::from(marker & 1));
        device.write_heap_slot(slot, sampled(device)).expect("the provider's slot");
        Self { pipeline, buffer, marker, slot, names_camera }
    }

    /// What `RenderFeature::geometry` adds, the same alone and in a renderer's frame.
    fn draws<'f>(
        &'f self,
        frame: &mut FrameDecl<'f>,
        view: &FeatureView,
        draws: &mut GeometryDraws<'f>,
    ) {
        let own = frame.import_buffer(&BufferImport {
            label: "provider",
            buffer: self.buffer,
            sharing: Sharing::Exclusive,
            initial: on(BufferState::Undefined),
            last: on(BufferState::ShaderRead),
            ready: None,
        });
        if self.names_camera {
            draws.buffer(BufferUse { buffer: view.camera, access: BufferAccess::Read });
        }
        draws.buffer(BufferUse { buffer: own, access: BufferAccess::Read });
        draws.slot(self.slot);
        let (pipeline, camera, marker) = (self.pipeline, view.camera, self.marker);
        draws.record(move |recorder| {
            recorder.bind_pipeline(pipeline);
            recorder.push_address(0, camera, 0);
            recorder.push_address(8, own, 0);
            recorder.push_bytes(56, &[marker, 0, 0, 0, 0, 0, 0, 0]);
            recorder.draw(0..3, 0..1);
        });
    }

    /// The commands its draw records, with the camera's handle written `CAMERA`.
    fn recorded(&self) -> Vec<String> {
        vec![
            format!("bind_graphics_pipeline {:?}", self.pipeline),
            "push_address 0 CAMERA 0".to_owned(),
            format!("push_address 8 {:?} 0", self.buffer),
            format!("push_bytes 56 {:?}", [self.marker, 0, 0, 0, 0, 0, 0, 0]),
            "draw 0..3 0..1".to_owned(),
        ]
    }
}

/// An image of one texel a copy wrote, in `SampledRead` on the graphics queue, with the
/// submit that left it there complete: what a provider keeps in a slot it names.
fn sampled(device: &dyn Device) -> ImageHandle {
    let queue = QueueRole::Graphics;
    let extent = Extent { width: 1, height: 1 };
    let image = device
        .create_image(&ImageDesc {
            label: "provider",
            format: TARGET,
            extent,
            mips: 1,
            layers: 1,
            usage: ImageUsage::SAMPLED.union(ImageUsage::COPY_DESTINATION),
            memory: ImageMemory::Own,
            sharing: Sharing::Exclusive,
        })
        .expect("a provider's image");
    let source = device
        .create_buffer(&BufferDesc {
            label: "provider's texel",
            size: 4,
            usage: BufferUsage::COPY_SOURCE,
            memory: MemoryClass::Upload,
            sharing: Sharing::Exclusive,
        })
        .expect("a texel's buffer");
    device.write_buffer(source, 0, 4, &mut |out| out.fill(7)).expect("the texel");
    let mut encoder = device.create_encoder(queue, "provider").expect("an encoder");
    encoder.transition_buffers(&[BufferTransition {
        buffer: source,
        from: on(BufferState::Undefined),
        to: on(BufferState::CopySource),
    }]);
    let range = ImageRange { mip: 0, mips: 1, layer: 0, layers: 1 };
    let image_to = |from, to| ImageTransition { image, range, from: on(from), to: on(to) };
    encoder.transition_images(&[image_to(ImageState::Undefined, ImageState::CopyDestination)]);
    let whole =
        BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect: Rect { x: 0, y: 0, extent } };
    encoder.copy_buffer_to_image(source, image, &[whole]);
    encoder.transition_images(&[image_to(ImageState::CopyDestination, ImageState::SampledRead)]);
    let timeline = device.create_timeline(0).expect("a timeline");
    let done = TimelinePoint { timeline, value: 1 };
    let submit = Submit { encoders: &mut [encoder], waits: &[], signals: &[done] };
    device.submit(queue, submit).expect("the texel's submit");
    assert!(device.wait_timeline(done, PATIENCE).expect("a wait"));
    image
}

impl RenderFeature for Provider {
    fn label(&self) -> &str {
        "provider"
    }

    fn declare<'f>(&'f self, _: &mut FrameDecl<'f>, _: &FeatureView) {}

    fn geometry<'f>(
        &'f self,
        frame: &mut FrameDecl<'f>,
        view: &FeatureView,
        draws: &mut GeometryDraws<'f>,
    ) {
        self.draws(frame, view, draws);
    }
}

/// `provider`'s draws declared alone through `GeometryDraws::declare` on `device`, over
/// a view of a test's own target, depth, camera and G-buffer, recorded and submitted; the
/// lines recorded.
fn alone(
    device: &Arc<Logged>,
    provider: &Provider,
    ctx: &mut JobContext<'_>,
) -> Result<Vec<String>> {
    let mut graph = RenderGraph::new(device.clone(), &GraphDesc { jobs: 2, plans: 4 })?;
    let image = device.create_image(&ImageDesc {
        label: "target",
        format: TARGET,
        extent: EXTENT,
        mips: 1,
        layers: 1,
        usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
        memory: ImageMemory::Own,
        sharing: Sharing::Exclusive,
    })?;
    let camera = device.create_buffer(&BufferDesc {
        label: "camera",
        size: u64::from(MotionView::VIEW_BYTES),
        usage: BufferUsage::DEVICE_ADDRESS,
        memory: MemoryClass::Upload,
        sharing: Sharing::Exclusive,
    })?;
    let zeros = MotionView::VIEW_BYTES.into();
    device.write_buffer(camera, 0, zeros, &mut |out| out.fill(0))?;
    let mut frame = FrameDecl::new(1);
    let target = frame.import_image(&ImageImport {
        label: "target",
        image,
        mips: 1,
        layers: 1,
        sharing: Sharing::Exclusive,
        initial: on(ImageState::Undefined),
        last: on(ImageState::CopySource),
        handoff: None,
        ready: None,
    });
    let camera_id = frame.import_buffer(&BufferImport {
        label: "camera",
        buffer: camera,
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
    let targets =
        Target::G_BUFFER.map(|target| transient(&mut frame, target.label(), target.format(TARGET)));
    let view = FeatureView::new(target, depth, camera_id, EXTENT).with_g_buffer(targets);
    let mut draws = GeometryDraws::new();
    provider.draws(&mut frame, &view, &mut draws);
    draws.declare(&mut frame, &view, "provider's test");
    let compiled = graph.compile(frame)?;
    let recorded = graph.record(compiled, ctx)?;
    let point = graph.submit(recorded)?;
    assert!(device.wait_timeline(point, PATIENCE)?);
    let lines = device.take_submitted().concat();
    let begin = lines.iter().find(|line| line.starts_with("begin_render_pass provider's test "));
    let begin = begin.expect("the provider's pass");
    let named: Vec<String> = handles(declared(begin)[3]);
    assert_eq!(named, [format!("{camera:?}"), format!("{:?}", provider.buffer)], "{begin}");
    assert_eq!(declared(begin)[2], format!("{:?}", [provider.slot]));
    let colour = declared(begin)[0];
    assert!(!colour.contains("true"), "no local read without the lighting: {colour}");
    let ours = ["bind_", "push_", "draw"];
    let kept = lines.iter().filter(|line| ours.iter().any(|prefix| line.starts_with(prefix)));
    Ok(kept.map(|line| line.replace(&format!("{camera:?}"), "CAMERA")).collect())
}

/// A provider that pushes the camera's address and names no camera, recorded alone through
/// `GeometryDraws::declare` and in a renderer's frame with no resident mesh, where the
/// renderer pushes nothing of its own; one that names the camera, refused in both as a
/// buffer named twice; two providers in a renderer's frame after the scene's draws, in the
/// order they were added, their buffers and slot after the renderer's in the declaration.
#[test]
fn a_provider_draws_in_the_geometry_pass_alone_and_in_a_renderer_s_frame() {
    run(|ctx| {
        // Alone.
        let device = six();
        let provider = Provider::new(&*device, 1, false);
        assert_eq!(ok(alone(&device, &provider, ctx)), provider.recorded());
        let naming = Provider::new(&*device, 2, true);
        let refused = alone(&device, &naming, ctx).err().map(|error| error.kind());
        assert_eq!(refused, Some(ErrorKind::InvalidData), "the camera named twice");

        // In a renderer's frame with no resident mesh.
        let mut rig = g_buffer_rig();
        let first = Provider::new(&*rig.device, 3, false);
        let want = first.recorded();
        rig.renderer.add_feature(Box::new(first));
        let frame = ok(rig.frame(ctx));
        assert_eq!(draws_of(frame.pass("cheddar::geometry")), want);

        // Two, after the scene's draws.
        let second = Provider::new(&*rig.device, 4, false);
        let mut want_second = second.recorded();
        rig.renderer.add_feature(Box::new(second));
        ok(rig.renderer.admit(&arrival(1, &of_pipelines(&[0]))));
        let frames = rig.carry(ctx, 8);
        let last = frames.last().expect("a frame");
        let pass = last.pass("cheddar::geometry");
        let pipelines = g_buffer_pipelines(&rig.device);
        let mut all = scene_draws(&rig.device, &pipelines, &[0], 1.0);
        all.extend(want);
        all.append(&mut want_second);
        assert_eq!(draws_of(pass), all);
        let [_, _, slots, buffers] = declared(&pass[0]);
        let named = handles(buffers);
        assert_eq!(named.len(), 10, "the renderer's eight, then each provider's own: {buffers}");
        let labels = named[8..].iter().map(|buffer| rig.device.label(buffer));
        assert!(labels.into_iter().all(|label| label.as_deref() == Some("provider")));
        assert!(slots.ends_with("HeapSlot(1), HeapSlot(0)]"), "{slots}");

        // One that names the camera, in a renderer's frame.
        let mut rig = g_buffer_rig();
        let naming = Provider::new(&*rig.device, 5, true);
        rig.renderer.add_feature(Box::new(naming));
        let refused = rig.frame(ctx).err().map(|error| error.kind());
        assert_eq!(refused, Some(ErrorKind::InvalidData), "the camera named twice");
    });
}

/// The camera buffer of a renderer with a G-buffer holds the view and then the motion
/// record: `MotionView::VIEW_BYTES`, the record at `ViewData::BYTES`. The first frame's
/// `before` is its own camera with a step of zero; a later frame's is the camera the
/// frame before latched, with `MotionView::step` of the two fractions, carried over a
/// tick where the fraction fell; after a torn frame it is the frame's own again.
#[test]
fn the_latch_writes_the_motion_record_after_the_view() {
    run(|ctx| {
        let mut rig = g_buffer_rig();
        let cameras = rig.device.labelled("cheddar::camera");
        assert_eq!(cameras.len(), 2, "a camera buffer for each region");
        // The camera the frame wrote: the region's whose bytes changed.
        let mut seen: Vec<Vec<u8>> = cameras.iter().map(|_| Vec::new()).collect();
        let mut written = |rig: &Rig| -> Vec<u8> {
            let now: Vec<Vec<u8>> =
                cameras.iter().map(|camera| rig.device.written_to(camera)).collect();
            let changed = now.iter().zip(&seen).position(|(now, was)| now != was);
            let bytes = now[changed.expect("the latch wrote a camera")].clone();
            seen = now;
            bytes
        };
        let camera_of = |bytes: &[u8]| CameraData {
            clip_from_cell: std::array::from_fn(|at| {
                f32::from_le_bytes(bytes[4 * at..4 * at + 4].try_into().expect("four"))
            }),
            cell: std::array::from_fn(|at| word(bytes, 16 + at).cast_signed()),
        };
        let motion = |bytes: &[u8]| bytes[ViewData::BYTES as usize..].to_vec();
        let own = |bytes: &[u8]| MotionView { before: camera_of(bytes), step: 0.0 }.to_bytes();

        // The first frame.
        rig.fraction = 0.75;
        ok(rig.frame(ctx));
        let one = written(&rig);
        assert_eq!(one.len(), MotionView::VIEW_BYTES as usize);
        assert_eq!(motion(&one), own(&one));
        // A later frame under a moved camera, at a fraction that fell: a tick's turn.
        rig.boom = 6.0;
        rig.fraction = 0.25;
        ok(rig.frame(ctx));
        let two = written(&rig);
        assert_ne!(two[..80], one[..80], "the camera moved");
        let step = MotionView::step(0.75, 0.25);
        assert_eq!(step, 0.5);
        assert_eq!(motion(&two), MotionView { before: camera_of(&one), step }.to_bytes());
        // A fraction that rose.
        rig.boom = 8.0;
        rig.fraction = 0.5;
        ok(rig.frame(ctx));
        let three = written(&rig);
        let step = MotionView::step(0.25, 0.5);
        assert_eq!(motion(&three), MotionView { before: camera_of(&two), step }.to_bytes());
        // After a torn frame, the frame's own camera.
        rig.torn_frame();
        rig.boom = 5.0;
        ok(rig.frame(ctx));
        let four = written(&rig);
        assert_ne!(four[..80], three[..80], "the camera moved");
        assert_eq!(motion(&four), own(&four));
    });
}
