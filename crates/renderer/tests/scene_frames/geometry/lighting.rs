//! The lit frame on null (`README.md`, "The G-buffer's proof"): the binning's pass and the
//! geometry pass's declaration with the local read and the lights, criterion 1(a)'s count
//! with the lighting's one draw after the scene's and the providers', the same count over
//! the instances of `field-500k` without the lighting and with it, the plan's memory for
//! the five targets and the depth, the 50 pipelines made at load and none after, each stage
//! of the lighting held to its row, `with_g_buffer`'s and `lights`' refusals, the light
//! buffer and `Pool::Lights` after each hand-over, a region's own light buffer, and its
//! flush on memory that is not coherent.

use lactose_math::{Scalar, Vec3};
use lactose_present_api::Light;
use lactose_render_graph::TransientMemory;
use lactose_renderer::{
    LightBin, LightHeader, LightSet, LightStats, LightingShaders, PlacedLight, Pool,
};
use lactose_rhi_api::{Compare, Cull, DepthDesc};
use lactose_scene_gen::Field;

use super::*;
use crate::shared::field::{Content, moving_rows};

/// The lighting's seven stages as null takes them, each meeting its row of "The G-buffer's
/// shader interface": the depth-only pair, the forward pair, the binning, and the
/// lighting's pair. The fragment stages of the two pass types reach the heap of `device`.
fn lighting_stages(device: &dyn Device) -> [CookedShader; 7] {
    let cell = ConstantSlot { id: shader::CELL_SIZE_CONSTANT, ty: ConstantType::Float };
    let axes = ConstantSlot { id: shader::AXES_CONSTANT, ty: ConstantType::Uint };
    let [vertex, fragment] = g_buffer_stages(device);
    let depth_only = CookedShader { outputs: 0, ..fragment.clone() };
    let forward = CookedShader {
        push_bytes: shader::FORWARD_PUSH_BYTES,
        constants: vec![cell, axes],
        outputs: Target::LIT_MASK,
        ..fragment
    };
    let bin = CookedShader {
        push_bytes: shader::BIN_PUSH_BYTES,
        constants: vec![cell],
        workgroup: Some([shader::BIN_GROUP, 1, 1]),
        ..null_shader(ShaderStage::Compute)
    };
    let full_screen =
        CookedShader { push_bytes: 0, constants: Vec::new(), ..null_shader(ShaderStage::Vertex) };
    let lighting = CookedShader {
        push_bytes: shader::LIGHTING_PUSH_BYTES,
        constants: vec![cell],
        inputs: Target::G_BUFFER_MASK,
        outputs: Target::LIT_MASK,
        ..null_shader(ShaderStage::Fragment)
    };
    [vertex.clone(), depth_only, vertex, forward, bin, full_screen, lighting]
}

/// The description of a G-buffer with the lighting over `stages` and `lighting`, of
/// `lights` lights a frame.
fn lit<'a>(
    stages: &'a [CookedShader; 2],
    lighting: &'a [CookedShader; 7],
    lights: u32,
) -> GBufferDesc<'a> {
    let pair = |vertex, fragment| StagePair { vertex, fragment };
    let lighting = LightingShaders {
        depth_only: pair(&lighting[0], &lighting[1]),
        forward: pair(&lighting[2], &lighting[3]),
        bin: &lighting[4],
        lighting: pair(&lighting[5], &lighting[6]),
    };
    GBufferDesc { lighting: Some(lighting), lights, ..g_buffer(stages) }
}

/// A rig of a renderer `with_g_buffer` made with the lighting, of `lights` a frame.
pub(in crate::scene_frames) fn lit_rig(device: Arc<Logged>, lights: u32) -> Rig {
    lit_rig_with(device, lights, every_pipeline)
}

/// `lit_rig`, of the capacities `edit` makes.
pub(in crate::scene_frames) fn lit_rig_with(device: Arc<Logged>, lights: u32, edit: Edit) -> Rig {
    let stages = g_buffer_stages(&*device);
    let lighting = lighting_stages(&*device);
    Rig::made(device, edit, Some(&lit(&stages, &lighting, lights)))
}

/// The handle of the one pipeline `device` made labelled `label`, graphics or compute.
fn pipeline(lines: &[String], label: &str) -> String {
    let label = format!(" {label} ");
    let ours: Vec<&String> = lines.iter().filter(|line| line.contains(&label)).collect();
    assert_eq!(ours.len(), 1, "one pipeline labelled{label}: {lines:?}");
    handles(ours[0])[0].clone()
}

/// The light buffer the frame's lighting draw pushes, the region's.
pub(in crate::scene_frames) fn lights_of(frame: &Frame) -> String {
    let pass = frame.pass("cheddar::geometry");
    let pushed = pass.iter().rev().find_map(|line| line.strip_prefix("push_address 8 "));
    let pushed = pushed.expect("the lighting's push of the lights");
    pushed.rsplit_once(' ').expect("a buffer and an offset").0.to_owned()
}

/// What the geometry pass records after the scene's draws and the providers': the local
/// read, then the lighting's one draw of three vertices and one instance, its whole push
/// block before it.
fn lighting_draw(device: &Logged, frame: &Frame) -> Vec<String> {
    let mut extent = [0; 8];
    extent[..4].copy_from_slice(&EXTENT.width.to_le_bytes());
    extent[4..].copy_from_slice(&EXTENT.height.to_le_bytes());
    vec![
        "local_read".to_owned(),
        format!("bind_graphics_pipeline {}", pipeline(&device.graphics(), "cheddar::lighting")),
        "push_address 0 CAMERA 0".to_owned(),
        format!("push_address 8 {} 0", lights_of(frame)),
        format!("push_address 16 {} 0", named(device, "cheddar::bins")),
        format!("push_bytes 24 {extent:?}"),
        "draw 0..3 0..1".to_owned(),
    ]
}

/// The binning's commands in `frame`, from its bind to its dispatch, with the frame's
/// camera, the geometry pass's first buffer, written `CAMERA`; and whether they come
/// before the geometry pass.
fn binning(device: &Logged, frame: &Frame) -> (Vec<String>, bool) {
    let bind = format!("bind_compute_pipeline {}", pipeline(&device.computes(), "cheddar::bin"));
    let first = frame.find("the binning", |line| *line == bind);
    let length = frame.lines[first..].iter().position(|line| line.starts_with("dispatch"));
    let lines = &frame.lines[first..=first + length.expect("the binning's dispatch")];
    let geometry = frame
        .find("the geometry pass", |line| line.starts_with("begin_render_pass cheddar::geometry "));
    let camera = handles(declared(&frame.lines[geometry])[3])[0].clone();
    (lines.iter().map(|line| line.replace(&camera, "CAMERA")).collect(), first < geometry)
}

/// Criterion 1(a) in a lit frame: the scene's draws as in the frame without the lighting,
/// one indexed indirect draw for each pipeline with a resident part, then one local read
/// and one draw of three vertices and one instance, the lighting's, its whole block pushed;
/// no other draw. A frame before any mesh is resident draws the lighting alone. The binning
/// dispatches its 216 groups before the pass, over the camera, the lights and the table.
#[test]
fn a_lit_frame_draws_each_pipeline_once_then_reads_locally_and_lights_once() {
    run(|ctx| {
        let mut rig = lit_rig(six(), 4);
        let empty = ok(rig.frame(ctx));
        let lighting = lighting_draw(&rig.device, &empty);
        assert_eq!(draws_of(empty.pass("cheddar::geometry")), lighting, "no resident mesh");
        let axes = [0, 1, 4, 8, 12];
        ok(rig.renderer.admit(&arrival(1, &of_pipelines(&axes))));
        rig.fraction = 0.375;
        let frames = rig.carry(ctx, 8);
        let last = frames.last().expect("a frame");
        let pipelines = g_buffer_pipelines(&rig.device);
        let mut want = scene_draws(&rig.device, &pipelines, &axes, 0.375);
        want.extend(lighting_draw(&rig.device, last));
        assert_eq!(draws_of(last.pass("cheddar::geometry")), want);
        let drawn = last.lines.iter().filter(|line| line.starts_with("draw"));
        assert_eq!(drawn.count(), axes.len() + 1, "{:?}", last.lines);
        let reads = last.lines.iter().filter(|line| *line == "local_read");
        assert_eq!(reads.count(), 1);

        let (bin, before) = binning(&rig.device, last);
        let groups = LightBin::COUNT / shader::BIN_GROUP;
        assert_eq!(groups, 216);
        let want = [
            bin[0].clone(),
            "push_address 0 CAMERA 0".to_owned(),
            format!("push_address 8 {} 0", lights_of(last)),
            format!("push_address 16 {} 0", named(&rig.device, "cheddar::bins")),
            format!("push_address 24 {} 0", named(&rig.device, "cheddar::counters")),
            format!("dispatch {:?}", [groups, 1, 1]),
        ];
        assert_eq!(bin, want);
        assert!(before, "the binning is recorded before the geometry pass");
    });
}

/// The counters' life in a lit frame, on the declarations alone: written by the cull's pass,
/// which zeroes them, read by the compaction, written again by the binning, which adds the
/// bins that overflow, and then copied into the region's report, before the geometry pass; a
/// transition before each. Null runs no stage, so the report it reads back counts no bin; and
/// a frame with no lighting copies them after the compaction.
#[test]
fn the_binning_adds_to_the_counters_between_the_compaction_and_the_report() {
    run(|ctx| {
        for lighting in [true, false] {
            let mut rig = if lighting {
                lit_rig(six(), 40)
            } else {
                let device = six();
                let stages = g_buffer_stages(&*device);
                Rig::made(device, every_pipeline, Some(&g_buffer(&stages)))
            };
            if lighting {
                let forty = vec![(vec![light(0.0, 0.5); 40], 1.0)];
                hand_over(&mut rig, forty, vec![Ok(stats(40, 40, 0, 0))]);
            }
            let frame = ok(rig.frame(ctx));
            let counters = named(&rig.device, "cheddar::counters");
            let states: Vec<&str> = frame
                .lines
                .iter()
                .filter(|line| line.starts_with(&format!("transition_buffer {counters} ")))
                .map(|line| {
                    let to = line.rsplit_once("state: ").expect("a state").1;
                    to.split_once(',').expect("a queue").0
                })
                .collect();
            let want: &[&str] = if lighting {
                &["ShaderWrite", "ShaderRead", "ShaderWrite", "CopySource", "ShaderRead"]
            } else {
                &["ShaderWrite", "ShaderRead", "CopySource", "ShaderRead"]
            };
            assert_eq!(states, want, "lighting {lighting}: {:?}", frame.lines);

            let to = |state: &str| {
                let state = format!("state: {state}, queue: Graphics }}");
                frame.lines.iter().rposition(|line| {
                    line.starts_with(&format!("transition_buffer {counters} "))
                        && line.ends_with(&state)
                })
            };
            let compaction =
                frame.find("the compaction", |line| line.starts_with("dispatch_indirect "));
            let copied = format!("copy_buffer {counters} ");
            let report = frame.find("the report", |line| line.starts_with(&copied));
            let geometry = frame.find("the geometry pass", |line| {
                line.starts_with("begin_render_pass cheddar::geometry ")
            });
            let mut order = vec![compaction];
            if lighting {
                let pipeline = pipeline(&rig.device.computes(), "cheddar::bin");
                let bind = format!("bind_compute_pipeline {pipeline}");
                order.extend([
                    to("ShaderWrite").expect("the binning's transition"),
                    frame.find("the binning", |line| *line == bind),
                ]);
            }
            order.extend([to("CopySource").expect("the copy's transition"), report, geometry]);
            assert!(order.is_sorted(), "lighting {lighting}: {order:?} {:?}", frame.lines);

            rig.open();
            let read = rig.renderer.cull_report().expect("a report");
            assert_eq!((read.frame, read.bins_overflowed), (1, 0), "lighting {lighting}");
            let counted = rig.renderer.scene_stats().bin_overflow_frames;
            assert_eq!(counted, 0, "lighting {lighting}: a frame that overflowed no bin");
        }
    });
}

/// Criterion 1(a) over its own scene: the 500,000 instances of `field-500k` are held, 450,000
/// static ones of one arrival and 50,000 moving rows of a server's pass, each of a resident
/// mesh, and the frame draws one indexed indirect draw of a count of one for each pipeline
/// of the field and no other; in a lit frame, the lighting's one draw beside them.
#[test]
fn a_frame_over_the_field_s_instances_draws_once_for_each_pipeline() {
    run(|ctx| {
        let content = Content::new(Field::field_500k());
        let block = content.cooked.block(&content.placements).expect("the field's block");
        let mut assets = content.cooked.handles().to_vec();
        assets.push(handle("field/block", 1, block));
        let rows = moving_rows(&content);
        let (dynamic, statics) = (50_000, 450_000);
        let parts = content.meshes.iter().flat_map(|(_, mesh)| &mesh.parts);
        let axes: BTreeSet<u32> = parts.map(|part| part.pipeline.index()).collect();
        let axes: Vec<u32> = axes.into_iter().collect();
        assert_eq!(axes, [0, 1, 2, 3], "opaque and alpha-tested, one-sided and two-sided");

        for lights in [None, Some(4)] {
            let device = six();
            let stages = g_buffer_stages(&*device);
            let lighting = lighting_stages(&*device);
            let desc = match lights {
                Some(lights) => lit(&stages, &lighting, lights),
                None => g_buffer(&stages),
            };
            let capacities = |scene: &mut SceneDesc<'_>| {
                culled(scene);
                let shaders = scene.shaders.expect("the scene's stages");
                *scene = content.scene(shaders, statics, 1 << 17, [1 << 16; Pipeline::COUNT]);
            };
            let mut rig = Rig::made_over(device, dynamic, capacities, Some(&desc));
            ok(rig.renderer.admit(&arrival(1, &assets)));
            rig.rows = Some((1, rows.clone()));
            let frames = rig.carry(ctx, 8);
            let last = frames.last().expect("a frame");
            let memory = rig.renderer.memory();
            let held = [Pool::DynamicSlots, Pool::StaticSlots].map(|pool| memory.pool(pool).used);
            assert_eq!(held, [dynamic, statics].map(u64::from), "the instances held");
            assert_eq!(rig.renderer.scene_stats().unresolved, 0, "each moving row has its mesh");

            let pipelines = g_buffer_pipelines(&rig.device);
            let mut want = scene_draws(&rig.device, &pipelines, &axes, 1.0);
            if lights.is_some() {
                want.extend(lighting_draw(&rig.device, last));
            }
            assert_eq!(draws_of(last.pass("cheddar::geometry")), want, "lights: {lights:?}");
            let drawn = last.lines.iter().filter(|line| line.starts_with("draw"));
            assert_eq!(drawn.count(), axes.len() + usize::from(lights.is_some()));
        }
    });
}

/// The providers' draws in a lit frame: after the scene's, in registration order, and
/// before the local read and the lighting's draw.
#[test]
fn a_lit_frame_records_the_providers_before_the_local_read() {
    run(|ctx| {
        let mut rig = lit_rig(six(), 4);
        let first = Provider::new(&*rig.device, 3, false);
        let second = Provider::new(&*rig.device, 4, false);
        let mut providers = first.recorded();
        providers.extend(second.recorded());
        rig.renderer.add_feature(Box::new(first));
        rig.renderer.add_feature(Box::new(second));
        ok(rig.renderer.admit(&arrival(1, &of_pipelines(&[0]))));
        let frames = rig.carry(ctx, 8);
        let last = frames.last().expect("a frame");
        let pipelines = g_buffer_pipelines(&rig.device);
        let mut want = scene_draws(&rig.device, &pipelines, &[0], 1.0);
        want.extend(providers);
        want.extend(lighting_draw(&rig.device, last));
        assert_eq!(draws_of(last.pass("cheddar::geometry")), want);
    });
}

/// The lit pass's declaration: the frame's target cleared to `CLEAR` and no local read,
/// the five transients cleared to zero and each a local read; and the renderer's eight
/// buffers, then the light buffer and the bin table, each once and read.
#[test]
fn the_lit_pass_reads_the_five_locally_and_names_the_lights_once() {
    run(|ctx| {
        let mut rig = lit_rig(six(), 4);
        ok(rig.renderer.admit(&arrival(1, &of_pipelines(&[0]))));
        let frames = rig.carry(ctx, 8);
        let last = frames.last().expect("a frame");
        let pass = last.pass("cheddar::geometry");
        let [colour, _, _, buffers] = declared(&pass[0]);
        let clear = format!("Clear({:?}), false)", shader::CLEAR);
        let zero = format!("Clear({:?}), true)", [0.0_f32; 4]);
        assert_eq!(colour.matches(&clear).count(), 1, "{colour}");
        assert_eq!(colour.matches(&zero).count(), 5, "{colour}");
        assert_eq!(colour.matches("true").count(), 5, "{colour}");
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
            "cheddar::lights",
            "cheddar::bins",
        ];
        assert_eq!(labels, want);
        assert_eq!(buffers.matches("ShaderRead").count(), want.len(), "{buffers}");
        assert_eq!(handles(buffers)[8], lights_of(last));
    });
}

/// The plan's memory for the five targets and the depth, in that order, of a lit frame on
/// a null whose memoryless attachments survive the local read where `survives`; the
/// caller's copy pass reads `kept` back where it names one.
fn memory(survives: bool, kept: Option<Target>) -> [Option<TransientMemory>; 6] {
    let capabilities = Capabilities {
        colour_attachments: 6,
        memoryless_colour: true,
        memoryless_depth: true,
        memoryless_survives_local_read: survives,
        ..Capabilities::LEAST
    };
    let mut rig = lit_rig(Logged::of(capabilities), 4);
    rig.open();
    ok(rig.renderer.prepare());
    let mut decl = FrameDecl::new(1);
    let target = decl.import_image(&ImageImport {
        label: "target",
        image: rig.target,
        mips: 1,
        layers: 1,
        sharing: Sharing::Exclusive,
        initial: on(ImageState::Undefined),
        last: on(ImageState::CopySource),
        handoff: None,
        ready: None,
    });
    let view = FrameView { target, extent: EXTENT, fraction: 1.0 };
    let declared = ok(rig.renderer.declare(&mut decl, &view));
    let g_buffer = declared.scene.and_then(|scene| scene.g_buffer).expect("a G-buffer");
    let readback = kept.map(|kept| {
        let buffer = ok(rig.device.create_buffer(&BufferDesc {
            label: "kept",
            size: 4096,
            usage: BufferUsage::COPY_DESTINATION,
            memory: MemoryClass::Readback,
            sharing: Sharing::Exclusive,
        }));
        let id = decl.import_buffer(&BufferImport {
            label: "kept",
            buffer,
            sharing: Sharing::Exclusive,
            initial: on(BufferState::Undefined),
            last: on(BufferState::HostRead),
            ready: None,
        });
        let source = g_buffer.targets[kept.index() as usize - 1];
        let copy = CopyPassDecl {
            label: "kept",
            image_sources: &[source],
            image_destinations: &[],
            buffer_sources: &[],
            buffer_destinations: &[id],
        };
        decl.copy_pass(&copy, move |pass| {
            let rect = Rect { x: 0, y: 0, extent: Extent { width: 1, height: 1 } };
            let one = BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect };
            pass.copy_image_to_buffer(source, id, &[one]);
        });
        buffer
    });
    let depth = declared.depth;
    let compiled = ok(rig.graph.compile(decl));
    let plan = compiled.plan();
    let mut images = g_buffer.targets.to_vec();
    images.push(depth);
    let memory = core::array::from_fn(|at| plan.transient(images[at]));
    drop(compiled);
    rig.renderer.torn();
    if let Some(buffer) = readback {
        ok(rig.device.destroy_buffer(buffer));
    }
    memory
}

/// The G-buffer is never stored where it is memoryless: where the device's memoryless
/// attachments survive the local read, the plan gives the five targets and the depth no
/// memory; where they do not, it gives each memory; and a caller's copy pass that reads one
/// target is a kept use, which gives that target memory and leaves the rest memoryless.
#[test]
fn the_g_buffer_is_memoryless_where_it_survives_the_local_read() {
    let memoryless = Some(TransientMemory::Memoryless);
    assert_eq!(memory(true, None), [memoryless; 6]);
    for (at, held) in memory(false, None).into_iter().enumerate() {
        assert!(held.is_some() && held != memoryless, "{at}: {held:?}");
    }
    let kept = memory(true, Some(Target::Normal));
    for (at, held) in kept.into_iter().enumerate() {
        if at == Target::Normal.index() as usize - 1 {
            assert!(held.is_some() && held != memoryless, "the kept target: {held:?}");
        } else {
            assert_eq!(held, memoryless, "{at}");
        }
    }
}

/// `with_g_buffer` given the lighting makes all 48 and the lighting's and the binning's at
/// load, 34 beyond the sixteen of the G-buffer alone: the depth-only sixteen, of no colour
/// target and a fragment stage for the eight with `ALPHA_TESTED` alone; the forward
/// sixteen, of the lighting's six targets and a depth that is not written; the lighting's,
/// with no cull and a depth that always passes; and the binning's. Frames make none after.
#[test]
fn the_fifty_pipelines_are_made_at_load_and_none_after() {
    run(|ctx| {
        let unlit = g_buffer_rig();
        let mut rig = lit_rig(six(), 4);
        let (lit_stats, unlit_stats) = (rig.device.pipeline_stats(), unlit.device.pipeline_stats());
        assert_eq!(lit_stats.pipelines - unlit_stats.pipelines, 34);
        assert_eq!(rig.device.graphics().len() - unlit.device.graphics().len(), 33);
        assert_eq!(rig.device.computes().len() - unlit.device.computes().len(), 1);
        let cell = Constant {
            id: shader::CELL_SIZE_CONSTANT,
            value: ConstantValue::Float(RenderPosition::CELL_SIZE),
        };
        let made = rig.device.graphics();
        for (pass, label) in
            [(PassType::DepthOnly, "cheddar::depth-only"), (PassType::Forward, "cheddar::forward")]
        {
            let ours: Vec<&String> =
                made.iter().filter(|line| line.contains(&format!(" {label} "))).collect();
            assert_eq!(ours.len(), Pipeline::COUNT, "{label}");
            let colour = ColourTargets::of(pass, TARGET);
            let colour: Vec<_> =
                colour.as_slice().iter().map(|target| (target.format, target.write_mask)).collect();
            for (line, pipeline) in ours.iter().zip((0..).map_while(Pipeline::new)) {
                let axes = Constant {
                    id: shader::AXES_CONSTANT,
                    value: ConstantValue::Uint(pipeline.index()),
                };
                let fragment = match pass {
                    PassType::DepthOnly if !pipeline.has(Pipeline::ALPHA_TESTED) => None,
                    PassType::DepthOnly => Some(vec![axes]),
                    _ => Some(vec![cell, axes]),
                };
                let want = format!(
                    "{label} {:?} colour {colour:?} depth {:?} vertex {:?} fragment {fragment:?}",
                    pipeline.cull(),
                    Some(pass.depth()),
                    [cell, axes],
                );
                assert_eq!(line.split_once(' ').expect("a handle").1, want);
            }
        }
        let lighting = made.iter().find(|line| line.contains(" cheddar::lighting "));
        let colour = ColourTargets::lighting(TARGET);
        let colour: Vec<_> =
            colour.as_slice().iter().map(|target| (target.format, target.write_mask)).collect();
        let depth =
            DepthDesc { format: Format::Depth32Float, compare: Compare::Always, write: false };
        let want = format!(
            "cheddar::lighting {:?} colour {colour:?} depth {:?} vertex [] fragment {:?}",
            Cull::None,
            Some(depth),
            Some([cell]),
        );
        let lighting = lighting.expect("the lighting's pipeline");
        assert_eq!(lighting.split_once(' ').expect("a handle").1, want);
        let bin = rig.device.computes();
        let bin = bin.iter().find(|line| line.contains(" cheddar::bin "));
        let bin = bin.expect("the binning's pipeline");
        assert_eq!(bin.split_once(' ').expect("a handle").1, format!("cheddar::bin {:?}", [cell]));

        let computes = rig.device.computes();
        ok(rig.renderer.admit(&arrival(1, &of_pipelines(&[0, 5]))));
        rig.carry(ctx, 8);
        for _ in 0..100 {
            ok(rig.frame(ctx));
        }
        assert_eq!(rig.device.graphics(), made, "no graphics pipeline is made after load");
        assert_eq!(rig.device.computes(), computes, "no compute pipeline is made after load");
        assert_eq!(rig.device.pipeline_stats().pipelines, lit_stats.pipelines);
    });
}

/// `make_with` of a lit G-buffer on `device`, with the lighting's stages edited by `edit`
/// first.
fn with_lighting(
    device: Arc<Logged>,
    lights: u32,
    edit: impl FnOnce(&mut [CookedShader; 7]),
) -> Result<Renderer> {
    let stages = g_buffer_stages(&*device);
    let mut lighting = lighting_stages(&*device);
    edit(&mut lighting);
    make_with(device, every_pipeline, Some(&lit(&stages, &lighting, lights)))
}

/// Each of the lighting's stages is held to its row of "The G-buffer's shader interface":
/// one mutation for each column, the kind, the push block, a constant missing, retyped or
/// extra, the heap where the row has none, the inputs, the outputs and the workgroup, each
/// refused with `InvalidData` before anything is made.
#[test]
fn a_lighting_stage_that_misses_its_row_is_refused_and_nothing_is_made() {
    type Mutation = (&'static str, usize, fn(&mut CookedShader));
    let mutations: [Mutation; 40] = [
        ("depth-only vertex: kind", 0, |s| s.stage = ShaderStage::Fragment),
        ("depth-only vertex: push bytes", 0, |s| s.push_bytes = shader::FORWARD_PUSH_BYTES),
        ("depth-only vertex: no axes", 0, |s| s.constants.truncate(1)),
        ("depth-only vertex: axes a float", 0, |s| s.constants[1].ty = ConstantType::Float),
        ("depth-only vertex: the heap", 0, |s| {
            s.heap = Some(HeapUse { form: HeapForm::FixedArray, set: HEAP_SET, arrays: vec![] });
        }),
        ("depth-only vertex: an output", 0, |s| s.outputs = 1),
        ("depth-only fragment: kind", 1, |s| s.stage = ShaderStage::Vertex),
        ("depth-only fragment: push bytes", 1, |s| s.push_bytes = 0),
        ("depth-only fragment: the cell size", 1, |s| {
            s.constants.insert(0, ConstantSlot { id: 0, ty: ConstantType::Float });
        }),
        ("depth-only fragment: no axes", 1, |s| s.constants.clear()),
        ("depth-only fragment: an output", 1, |s| s.outputs = Target::LIT_MASK),
        ("depth-only fragment: an input", 1, |s| s.inputs = 1 << 1),
        ("depth-only fragment: a workgroup", 1, |s| s.workgroup = Some([1, 1, 1])),
        ("forward vertex: kind", 2, |s| s.stage = ShaderStage::Compute),
        ("forward vertex: push bytes", 2, |s| s.push_bytes = shader::FORWARD_PUSH_BYTES),
        ("forward vertex: a third constant", 2, |s| {
            s.constants.push(ConstantSlot { id: 2, ty: ConstantType::Uint });
        }),
        ("forward fragment: push bytes", 3, |s| s.push_bytes = shader::GEOMETRY_PUSH_BYTES),
        ("forward fragment: no cell size", 3, |s| {
            s.constants.remove(0);
        }),
        ("forward fragment: the five", 3, |s| s.outputs = Target::G_BUFFER_MASK),
        ("forward fragment: an input", 3, |s| s.inputs = Target::G_BUFFER_MASK),
        ("forward fragment: a workgroup", 3, |s| s.workgroup = Some([1, 1, 1])),
        ("bin: kind", 4, |s| s.stage = ShaderStage::Vertex),
        ("bin: push bytes", 4, |s| s.push_bytes = shader::GEOMETRY_PUSH_BYTES),
        ("bin: no cell size", 4, |s| s.constants.clear()),
        ("bin: axes", 4, |s| s.constants.push(ConstantSlot { id: 1, ty: ConstantType::Uint })),
        ("bin: the cell size a uint", 4, |s| s.constants[0].ty = ConstantType::Uint),
        ("bin: the workgroup", 4, |s| s.workgroup = Some([shader::BIN_GROUP * 2, 1, 1])),
        ("bin: the heap", 4, |s| {
            s.heap = Some(HeapUse { form: HeapForm::FixedArray, set: HEAP_SET, arrays: vec![] });
        }),
        ("lighting vertex: kind", 5, |s| s.stage = ShaderStage::Fragment),
        ("lighting vertex: push bytes", 5, |s| s.push_bytes = shader::LIGHTING_PUSH_BYTES),
        ("lighting vertex: the cell size", 5, |s| {
            s.constants.push(ConstantSlot { id: 0, ty: ConstantType::Float });
        }),
        ("lighting vertex: an output", 5, |s| s.outputs = 1),
        ("lighting fragment: kind", 6, |s| s.stage = ShaderStage::Vertex),
        ("lighting fragment: push bytes", 6, |s| s.push_bytes = shader::GEOMETRY_PUSH_BYTES),
        ("lighting fragment: no cell size", 6, |s| s.constants.clear()),
        ("lighting fragment: axes", 6, |s| {
            s.constants.push(ConstantSlot { id: 1, ty: ConstantType::Uint });
        }),
        ("lighting fragment: four inputs", 6, |s| s.inputs = Target::G_BUFFER_MASK & !(1 << 5)),
        ("lighting fragment: the five written", 6, |s| s.outputs = Target::G_BUFFER_MASK),
        ("lighting fragment: the heap", 6, |s| {
            s.heap = Some(HeapUse { form: HeapForm::FixedArray, set: HEAP_SET, arrays: vec![] });
        }),
        ("lighting fragment: a workgroup", 6, |s| s.workgroup = Some([1, 1, 1])),
    ];
    for (what, stage, mutate) in mutations {
        let device = six();
        let refused = with_lighting(device.clone(), 4, |stages| mutate(&mut stages[stage]));
        let kind = refused.err().map(|error| error.kind());
        assert_eq!(kind, Some(ErrorKind::InvalidData), "{what}");
        assert_eq!((device.live(), device.creates()), ([0; 5], 0), "{what}");
    }
    // The unmutated seven are taken, so each refusal above is its mutation's.
    ok(with_lighting(six(), 4, |_| {}));
}

/// `with_g_buffer` with the lighting refuses `lights` above `LightRecord::MAX` and takes
/// none and the most. A create made to fail at each of the renderer's creates, the
/// lighting's pipelines and buffers among them, leaves nothing made.
#[test]
fn with_g_buffer_refuses_the_lighting_s_rows_and_leaves_nothing_made() {
    let device = six();
    let refused = with_lighting(device.clone(), LightRecord::MAX + 1, |_| {});
    assert_eq!(refused.err().map(|error| error.kind()), Some(ErrorKind::InvalidData));
    assert_eq!((device.live(), device.creates()), ([0; 5], 0));
    drop(ok(with_lighting(six(), 0, |_| {})));
    let device = six();
    drop(ok(with_lighting(device.clone(), LightRecord::MAX, |_| {})));
    let creates = device.created().len() as u64;
    assert!(creates > 50, "{creates}");
    for at in 1..=creates {
        let device = six();
        device.fail_at(Some(at));
        let refused = with_lighting(device.clone(), LightRecord::MAX, |_| {});
        assert!(refused.is_err(), "create {at}");
        assert_eq!(device.live(), [0; 5], "create {at}");
    }
}

/// A point light of `range` at `x` metres along the camera's cell's `x` axis.
pub(in crate::scene_frames) fn light(x: f32, range: f64) -> PlacedLight {
    let one = Scalar::from_f64(1.0);
    let position = RenderPosition { cell: [0; 3], offset: [x, 0.0, 0.0] };
    PlacedLight {
        transform: RenderTransform { position, rotation: [0.0, 0.0, 0.0, 1.0] },
        light: Light::point(Vec3::new(one, one, one), one, Scalar::from_f64(range)),
    }
}

/// The header and the records the frame's light buffer holds, read from the bytes the
/// host wrote to the buffer its lighting draw pushes.
pub(in crate::scene_frames) fn held(
    device: &Logged,
    frame: &Frame,
) -> (LightHeader, Vec<[u8; 64]>) {
    let bytes = device.written_to(&lights_of(frame));
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("a word"));
    let float = |at: usize| f32::from_bits(word(at));
    let header = LightHeader {
        count: word(0),
        ambient: [float(8), float(12), float(16)],
        exposure: float(20),
    };
    assert_eq!(header.to_bytes()[..], bytes[..32], "the header's other bytes are zero");
    let records = (0..header.count as usize)
        .map(|at| bytes[32 + 64 * at..96 + 64 * at].try_into().expect("a record"))
        .collect();
    (header, records)
}

/// The bytes of the records of `lights`, as `LightRecord::of` makes them.
pub(in crate::scene_frames) fn records(lights: &[PlacedLight]) -> Vec<[u8; 64]> {
    lights.iter().map(|light| LightRecord::of(light).expect("a light").to_bytes()).collect()
}

/// The four counts of `Pool::Lights`, and `SceneStats::lights_dropped`, which is asserted
/// equal to the pool's `refused`.
fn counts(renderer: &Renderer) -> (u64, u64, u64, u64) {
    let pool = renderer.memory().pool(Pool::Lights);
    assert_eq!(renderer.scene_stats().lights_dropped, pool.refused, "the two counts");
    (pool.capacity, pool.used, pool.peak, pool.refused)
}

/// The next frame of `rig` calls `lights` with each of `sets` in turn, `ambient` and
/// `exposure` theirs, and checks each call's result against `results`.
pub(in crate::scene_frames) fn hand_over(
    rig: &mut Rig,
    sets: Vec<(Vec<PlacedLight>, f32)>,
    results: Vec<std::result::Result<LightStats, ErrorKind>>,
) {
    rig.before_prepare = Some(Box::new(move |renderer: &mut Renderer| {
        for ((lights, exposure), want) in sets.iter().zip(results) {
            let set = LightSet { lights, ambient: [0.25, 0.5, 0.125], exposure: *exposure };
            let got = renderer.lights(&set).map_err(|error| error.kind());
            assert_eq!(got, want);
            counts(renderer);
        }
    }));
}

pub(in crate::scene_frames) fn stats(given: u32, lit: u32, unlit: u32, dropped: u32) -> LightStats {
    LightStats { given, lit, unlit, dropped }
}

/// The light buffer after `lights` and `Pool::Lights` after each step: a frame given no set
/// is lit by `LightSet::NONE`; a set's unlit light has no record; a second set replaces
/// the first; a set past the capacity drops its last lights and counts them refused; two
/// orders give two orders; a refused set leaves the frame with the set it had; and a set
/// handed over with no region open drops every light and moves neither count.
#[test]
fn the_light_buffer_holds_the_frame_s_last_set_and_the_pool_counts_it() {
    run(|ctx| {
        let mut rig = lit_rig(six(), 4);
        let none = LightHeader { count: 0, ambient: [0.0; 3], exposure: 1.0 };
        let header = |count| LightHeader { count, ambient: [0.25, 0.5, 0.125], exposure: 2.0 };
        assert_eq!(counts(&rig.renderer), (4, 0, 0, 0));
        let frame = ok(rig.frame(ctx));
        assert_eq!(held(&rig.device, &frame), (none, Vec::new()), "no set");
        assert_eq!(counts(&rig.renderer), (4, 0, 0, 0));

        let (a, b, c, d, e) =
            (light(1.0, 5.0), light(2.0, 6.0), light(3.0, 7.0), light(4.0, 8.0), light(5.0, 9.0));
        let unlit = light(6.0, 0.0);
        hand_over(&mut rig, vec![(vec![a, unlit, b], 2.0)], vec![Ok(stats(3, 2, 1, 0))]);
        let frame = ok(rig.frame(ctx));
        assert_eq!(held(&rig.device, &frame), (header(2), records(&[a, b])), "an unlit light");
        assert_eq!(counts(&rig.renderer), (4, 2, 2, 0));

        // A second set replaces the first; past the capacity, its last lit light is dropped.
        let past = vec![e, a, unlit, b, c, d];
        hand_over(
            &mut rig,
            vec![(vec![c], 2.0), (past, 2.0)],
            vec![Ok(stats(1, 1, 0, 0)), Ok(stats(6, 4, 1, 1))],
        );
        let frame = ok(rig.frame(ctx));
        assert_eq!(held(&rig.device, &frame), (header(4), records(&[e, a, b, c])), "past");
        assert_eq!(counts(&rig.renderer), (4, 4, 4, 1));

        // Two orders.
        for order in [vec![b, a], vec![a, b]] {
            hand_over(&mut rig, vec![(order.clone(), 2.0)], vec![Ok(stats(2, 2, 0, 0))]);
            let frame = ok(rig.frame(ctx));
            assert_eq!(held(&rig.device, &frame), (header(2), records(&order)), "{order:?}");
            assert_eq!(counts(&rig.renderer), (4, 2, 4, 1));
        }

        // A refused set alone: the frame keeps the set it had, none.
        let invalid = Err(ErrorKind::InvalidData);
        hand_over(&mut rig, vec![(vec![a, b, c, d, e], 0.0)], vec![invalid]);
        let frame = ok(rig.frame(ctx));
        assert_eq!(held(&rig.device, &frame), (none, Vec::new()), "a refused set");
        assert_eq!(counts(&rig.renderer), (4, 0, 4, 1));
        // After a set: the frame keeps it, and no count moves for the refused one.
        let sets = vec![(vec![a, b, c, d, e], 2.0), (vec![a], f32::NAN), (vec![a], f32::INFINITY)];
        hand_over(&mut rig, sets, vec![Ok(stats(5, 4, 0, 1)), invalid, invalid]);
        let frame = ok(rig.frame(ctx));
        assert_eq!(held(&rig.device, &frame), (header(4), records(&[a, b, c, d])), "kept");
        assert_eq!(counts(&rig.renderer), (4, 4, 4, 2));

        // With no region open, every light is dropped and neither count moves.
        let set = LightSet { lights: &[a, b, c, d, e, a], ambient: [0.0; 3], exposure: 1.0 };
        assert_eq!(ok(rig.renderer.lights(&set)), stats(6, 0, 0, 6));
        assert_eq!(counts(&rig.renderer), (4, 4, 4, 2));
        let frame = ok(rig.frame(ctx));
        assert_eq!(held(&rig.device, &frame), (none, Vec::new()), "no region open");
        assert_eq!(counts(&rig.renderer), (4, 0, 4, 2));
    });
}

/// `lights`' refusals: a renderer with no lighting, `Unsupported`; an ambient channel that
/// is not finite or is below zero and an exposure that is not finite or not above zero,
/// `InvalidData`, each moving no count.
#[test]
fn lights_refuses_each_row() {
    run(|ctx| {
        let mut unlit = g_buffer_rig();
        unlit.before_prepare = Some(Box::new(|renderer: &mut Renderer| {
            let refused = renderer.lights(&LightSet::NONE).err().map(|error| error.kind());
            assert_eq!(refused, Some(ErrorKind::Unsupported));
        }));
        ok(unlit.frame(ctx));
        let mut rig = lit_rig(six(), 4);
        rig.before_prepare = Some(Box::new(|renderer: &mut Renderer| {
            let lights = [light(1.0, 5.0)];
            let sets = [
                ([f32::NAN, 0.0, 0.0], 1.0),
                ([0.0, f32::INFINITY, 0.0], 1.0),
                ([0.0, 0.0, -0.5], 1.0),
                ([0.0; 3], 0.0),
                ([0.0; 3], -1.0),
                ([0.0; 3], f32::NAN),
                ([0.0; 3], f32::INFINITY),
            ];
            for (ambient, exposure) in sets {
                let set = LightSet { lights: &lights, ambient, exposure };
                let refused = renderer.lights(&set).err().map(|error| error.kind());
                assert_eq!(refused, Some(ErrorKind::InvalidData), "{ambient:?} {exposure}");
                assert_eq!(counts(renderer), (4, 0, 0, 0));
            }
        }));
        ok(rig.frame(ctx));
        assert_eq!(counts(&rig.renderer), (4, 0, 0, 0));
    });
}

/// One light buffer for each region: the first frame held by a gate, so that the second
/// opens region 1, and each frame given its own set. Each frame's lighting draw pushes its
/// own region's buffer, and each buffer holds its own frame's set, so a frame in flight
/// never reads the next frame's lights.
#[test]
fn a_frame_in_the_second_region_is_lit_from_its_own_buffer() {
    run(|ctx| {
        let mut rig = lit_rig(six(), 4);
        ok(rig.frame(ctx));
        let (a, b) = (light(1.0, 5.0), light(2.0, 6.0));
        let header = |count| LightHeader { count, ambient: [0.25, 0.5, 0.125], exposure: 2.0 };
        let recorded = |lines| Frame {
            tables: Vec::new(),
            lines,
            fresh: false,
            heap: Vec::new(),
            tags: Vec::new(),
        };
        hand_over(&mut rig, vec![(vec![a], 2.0)], vec![Ok(stats(1, 1, 0, 0))]);
        let gate = TimelinePoint { timeline: ok(rig.device.create_timeline(0)), value: 1 };
        let (first, _, _) = ok(rig.submit(ctx, |_| {}, Some(gate)));
        let one = recorded(rig.device.take_submitted().concat());
        assert!(!ok(rig.device.wait_timeline(first, Duration::ZERO)), "the first frame is held");
        hand_over(&mut rig, vec![(vec![b, a], 2.0)], vec![Ok(stats(2, 2, 0, 0))]);
        let (second, _, _) = ok(rig.submit(ctx, |_| {}, None));
        let two = recorded(rig.device.take_submitted().concat());
        ok(rig.device.signal_timeline(gate));
        assert!(ok(rig.device.wait_timeline(second, PATIENCE)));
        assert_ne!(lights_of(&one), lights_of(&two), "two regions, two light buffers");
        assert_eq!(held(&rig.device, &one), (header(1), records(&[a])), "region 0's frame");
        assert_eq!(held(&rig.device, &two), (header(2), records(&[b, a])), "region 1's frame");
    });
}

/// A lit frame on a null whose host memory is not coherent, which refuses a submit that
/// reads a range written and not flushed: with no set, where the light buffer holds the
/// header `prepare` writes, and with one.
#[test]
fn a_lit_frame_flushes_its_lights_on_memory_that_is_not_coherent() {
    run(|ctx| {
        let device = Logged::of(Capabilities {
            colour_attachments: 6,
            coherent_host_memory: false,
            ..Capabilities::LEAST
        });
        let mut rig = lit_rig(device, 4);
        ok(rig.frame(ctx));
        hand_over(&mut rig, vec![(vec![light(1.0, 5.0)], 2.0)], vec![Ok(stats(1, 1, 0, 0))]);
        ok(rig.frame(ctx));
    });
}
