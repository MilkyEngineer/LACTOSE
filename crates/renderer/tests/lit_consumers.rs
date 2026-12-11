//! Compile-only: what each lane written against the G-buffer's and the lights' facade
//! writes, type-checked and never run, since every deciding body is `todo!()`. One section
//! for each consumer of `README.md`, "What each consumer of the G-buffer needs". They pin
//! the surface: a change that breaks one is a signature change to list.

#![allow(dead_code, unused_variables, missing_docs, clippy::too_many_arguments)]

use std::mem::offset_of;
use std::sync::Arc;

use lactose_core::{Result, StableKey};
use lactose_present_api::{Light, PresentFrame, RenderTransform, TransformPair};
use lactose_render_graph::{BufferId, FrameDecl, ImageId, PassId};
use lactose_renderer::{
    ColourTargets, CullCounts, DeclaredFrame, FrameView, GBufferDesc, GBufferFrame, GBufferTexel,
    LIT_TOLERANCE, LightBin, LightHeader, LightRecord, LightSet, LightStats, LightingFrame,
    LightingShaders, MaterialRecord, MotionView, PassType, Pipeline, PlacedLight, Pool, PoolUse,
    Renderer, RendererDesc, SceneDesc, StagePair, SurfaceInput, SurfaceSample, Target, ViewData,
};
use lactose_rhi_api::{
    ColourTargetDesc, CookedShader, DepthDesc, Device, Extent, Format, PipelineStats,
};

// --- `cull`: the geometry pass alone, one draw for a pipeline ----------------------------

/// `cull` makes its renderer with the G-buffer's two stages and no lighting: the frame
/// then ends at the G-buffer, cleared and drawn, which is the frame `cull` reads on
/// `rhi-metal` before `lighting` exists.
fn a_renderer_that_draws_the_g_buffer(
    device: Arc<dyn Device>,
    desc: &RendererDesc<'_>,
    scene: &SceneDesc<'_>,
    g_buffer: StagePair<'_>,
) -> Result<Renderer> {
    Renderer::with_g_buffer(
        device,
        desc,
        scene,
        &GBufferDesc { g_buffer, lighting: None, lights: 0 },
    )
}

/// Criterion 1(a) on null: the geometry pass is the frame's `triangles`, and the draws it
/// records are one indexed indirect draw of one record for each pipeline that has a part
/// of a resident mesh, read at that pipeline's offset of the arguments.
fn the_draws_of_a_frame(declared: &DeclaredFrame) -> Option<(PassId, [u32; Pipeline::COUNT])> {
    let scene = declared.scene?;
    let g_buffer: GBufferFrame = scene.g_buffer?;
    assert_eq!(g_buffer.geometry, declared.triangles);
    let offsets = core::array::from_fn(|at| {
        let pipeline = Pipeline::new(at as u32).expect("one of the sixteen");
        CullCounts::draw_offset(pipeline)
    });
    Some((g_buffer.geometry, offsets))
}

/// A G-buffer target read back by a copy pass of the test's: naming it keeps it.
fn a_target_to_read_back(g_buffer: &GBufferFrame, target: Target) -> (ImageId, Format, u32) {
    let at = target.index() as usize - 1;
    let format = target.format(Format::Rgba8Unorm);
    (g_buffer.targets[at], format, format.texel_bytes())
}

// --- `lighting`: the lit frame and its reference -----------------------------------------

fn a_lit_renderer(
    device: Arc<dyn Device>,
    desc: &RendererDesc<'_>,
    scene: &SceneDesc<'_>,
    g_buffer: StagePair<'_>,
    lighting: LightingShaders<'_>,
) -> Result<(Renderer, PipelineStats, PipelineStats)> {
    let before = device.pipeline_stats();
    let made = GBufferDesc { g_buffer, lighting: Some(lighting), lights: 256 };
    let renderer = Renderer::with_g_buffer(Arc::clone(&device), desc, scene, &made)?;
    // The 48, the lighting's and the binning's were made at load: the difference of the two
    // readings is what `surface-dispatch` and `measure-m3` record.
    let after = device.pipeline_stats();
    assert!(after.pipelines - before.pipelines >= u64::from(PassType::PIPELINES) + 2);
    Ok((renderer, before, after))
}

/// The client hands each frame its lights between `open` and `prepare`: the snapshot's
/// rows in ascending key order, each at the placement the frame's fraction draws it at.
fn the_lights_of_a_frame(
    renderer: &mut Renderer,
    frame: &PresentFrame<'_>,
    drawn: impl Fn(&TransformPair) -> RenderTransform,
) -> Result<LightStats> {
    let lights: Vec<PlacedLight> = frame
        .newer()
        .rows::<Light>()
        .filter_map(|(key, light): (StableKey, Light)| {
            let pair = frame.transform(key)?;
            Some(PlacedLight { transform: drawn(&pair), light })
        })
        .collect();
    let set = LightSet { lights: &lights, ambient: [0.02; 3], exposure: 1.0 };
    let stats = renderer.lights(&set)?;
    assert_eq!(stats.given, stats.lit + stats.unlit + stats.dropped);
    Ok(stats)
}

/// The host's reference for one pixel of the lit image: the surface the reference's
/// rasteriser found at the pixel's centre, through the G-buffer's packing and back, lit by
/// every record. On a back face of a two-sided pipeline the stage reverses the sample's
/// normal once the surface has returned, and so does the reference.
fn a_reference_pixel(
    view: &ViewData,
    extent: Extent,
    pixel: [u32; 2],
    material: &MaterialRecord,
    input: &SurfaceInput,
    front: bool,
    distance: f32,
    header: &LightHeader,
    records: &[LightRecord],
) -> [u8; 4] {
    let mut sample: SurfaceSample = material.sample(input);
    if !front {
        sample.normal = sample.normal.map(|axis| -axis);
    }
    let texel = GBufferTexel::pack(&sample, [0.0; 2], distance);
    let Some(read) = texel.surface() else { return header.display([0.0; 3]) };
    let point = view.surface_point(extent, pixel, texel.distance);
    header.display(read.lit(point, view, header, records))
}

/// A pixel passes where each channel is within the tolerance of the reference's.
fn within_tolerance(device: [u8; 4], reference: [u8; 4]) -> bool {
    device.iter().zip(reference).all(|(&d, r)| d.abs_diff(r) <= LIT_TOLERANCE)
}

/// The records a frame's lights became, as the reference reads them.
fn the_records(lights: &[PlacedLight]) -> Vec<LightRecord> {
    lights.iter().filter_map(LightRecord::of).collect()
}

/// The bin table against the rule: a readback of `LightingFrame::bins` holds, for each
/// bin, the lights the rule lists, ascending, up to the bin's capacity.
fn a_bin_against_the_rule(view: &ViewData, records: &[LightRecord], bin: u32, read: &LightBin) {
    let listed: Vec<u32> =
        (0..records.len() as u32).filter(|&at| records[at as usize].bins(view, bin)).collect();
    let held = read.count.min(LightBin::LIGHTS) as usize;
    let [column, row, slice] = LightBin::place(bin);
    let [near, far] = LightBin::depths(slice);
    let bytes: u64 = LightBin::TABLE_BYTES;
}

/// The bin a pixel reads, by the host.
fn the_bin_of_a_pixel(extent: Extent, pixel: [u32; 2], texel: &GBufferTexel) -> u32 {
    LightBin::of(extent, pixel, texel.distance)
}

/// What the frame added for the lighting.
fn the_lighting_of_a_frame(declared: &DeclaredFrame) -> Option<(BufferId, BufferId, PassId)> {
    let lighting: LightingFrame = declared.scene?.g_buffer?.lighting?;
    Some((lighting.lights, lighting.bins, lighting.bin))
}

fn lighting_stages<'a>(
    depth_only: StagePair<'a>,
    forward: StagePair<'a>,
    bin: &'a CookedShader,
    lighting: StagePair<'a>,
) -> LightingShaders<'a> {
    LightingShaders { depth_only, forward, bin, lighting }
}

// --- `skin`: a skinned vertex's motion ---------------------------------------------------

/// The pre-pass's output is the vertex a skinned pipeline's stage reads, for both of the
/// stage's positions: `skin` keeps no pose of the frame before.
fn the_motion_of_a_fragment(motion: &MotionView, now: [f32; 4], before: [f32; 4]) -> [f32; 2] {
    let step: f32 = MotionView::step(0.75, 0.25);
    let bytes: [u8; 88] = motion.to_bytes();
    MotionView::motion(now, before)
}

// --- `surface-dispatch`: the switch's one caller and what it returns ---------------------

/// The spike changes what evaluates a material and nothing after it: the sample it
/// returns, the packing and the lighting stay.
fn the_spike_keeps(material: &MaterialRecord, input: &SurfaceInput) -> (u32, SurfaceSample) {
    let sample = material.sample(input);
    assert!(sample.model < SurfaceSample::MODELS);
    (material.surface, sample)
}

/// `SurfaceSample` is frozen (decision 5.21, D177): these eight fields, of these types,
/// in this order, and no other. A field added, removed, renamed or retyped fails this
/// function's build, and a field moved fails the assertions after it: the order frozen is
/// the type's declaration, which a shader's struct follows, and the type is `repr(C)` so
/// that its offsets are that order. It is 56 bytes of 4-byte scalars, in no buffer.
fn the_sample_s_eight_fields(sample: SurfaceSample) -> SurfaceSample {
    let SurfaceSample {
        base_colour,
        alpha,
        normal,
        roughness,
        emissive,
        metallic,
        occlusion,
        model,
    } = sample;
    let (base_colour, alpha): ([f32; 3], f32) = (base_colour, alpha);
    let (normal, roughness): ([f32; 3], f32) = (normal, roughness);
    let (emissive, metallic): ([f32; 3], f32) = (emissive, metallic);
    let (occlusion, model): (f32, u32) = (occlusion, model);
    SurfaceSample { base_colour, alpha, normal, roughness, emissive, metallic, occlusion, model }
}

const _: () = {
    assert!(size_of::<SurfaceSample>() == 56);
    assert!(offset_of!(SurfaceSample, base_colour) == 0);
    assert!(offset_of!(SurfaceSample, alpha) == 12);
    assert!(offset_of!(SurfaceSample, normal) == 16);
    assert!(offset_of!(SurfaceSample, roughness) == 28);
    assert!(offset_of!(SurfaceSample, emissive) == 32);
    assert!(offset_of!(SurfaceSample, metallic) == 44);
    assert!(offset_of!(SurfaceSample, occlusion) == 48);
    assert!(offset_of!(SurfaceSample, model) == 52);
};

// --- `measure-m3`: what `scene-500k` records ----------------------------------------------

fn the_frame_s_bytes(lit: Format) -> (u32, u32, u32, u64) {
    assert!(Target::lit_format(lit));
    let colour: u32 = Target::ALL.iter().map(|target| target.format(lit).texel_bytes()).sum();
    // The pass's colour is what the M1 holds in a tile of 32 by 32, with none to spare.
    assert_eq!(colour, 32);
    (Target::G_BUFFER_BYTES, colour, Target::DEPTH_BYTES, LightBin::TABLE_BYTES)
}

/// The lights' capacity against what a frame was handed and what the renderer turned
/// away since it was made (decision 5.14), as `memory-m3` and `budgets` read them.
fn the_lights_pool(renderer: &Renderer) -> (PoolUse, u64) {
    let pool: PoolUse = renderer.memory().pool(Pool::Lights);
    let dropped: u64 = renderer.scene_stats().lights_dropped;
    (pool, dropped)
}

// --- `recovery`: the G-buffer's renderer made again --------------------------------------

/// The pipelines are the new device's; the G-buffer is the plan's and the lights are the
/// next frame's, so nothing else is carried over.
fn recover(
    device: Arc<dyn Device>,
    desc: &RendererDesc<'_>,
    scene: &SceneDesc<'_>,
    g_buffer: &GBufferDesc<'_>,
) -> Result<Renderer> {
    Renderer::with_g_buffer(device, desc, scene, g_buffer)
}

// --- `terrain-design` and `terrain-impl`: a provider that draws into the G-buffer -------

/// Written against `lactose_renderer::graph` and `lactose-rhi-api` alone, as
/// `crate-tiers.toml` holds `lactose-terrain` to.
mod provider {
    use lactose_renderer::graph::{
        BufferAccess, BufferId, BufferImport, BufferUse, FrameDecl, PassId,
    };
    use lactose_renderer::{
        ColourTargets, FeatureView, GeometryDraws, PassType, Pipeline, RenderFeature, shader,
    };
    use lactose_rhi_api::{
        BufferState, Constant, CookedShader, Device, Format, GraphicsPipelineDesc,
        GraphicsPipelineHandle, HeapSlot, QueueRole, Sharing, StageDesc, StateOn,
    };

    /// Made with its pipeline and its heap slots, when the client starts.
    struct Terrain {
        pipeline: GraphicsPipelineHandle,
        heights: HeapSlot,
        tiles: lactose_rhi_api::BufferHandle,
    }

    /// The provider's pipeline: the G-buffer pass type's targets and depth, over the lit
    /// target's format, and stages that write all five targets.
    fn pipeline(
        device: &dyn Device,
        vertex: &CookedShader,
        fragment: &CookedShader,
        constants: &[Constant],
        lit: Format,
    ) -> lactose_core::Result<GraphicsPipelineHandle> {
        let axes = Pipeline::new(0).expect("no axis");
        device.create_graphics_pipeline(&GraphicsPipelineDesc {
            label: "terrain",
            vertex: StageDesc { shader: vertex, constants },
            fragment: Some(StageDesc { shader: fragment, constants }),
            colour: ColourTargets::of(PassType::GBuffer, lit).as_slice(),
            depth: Some(PassType::GBuffer.depth()),
            cull: axes.cull(),
        })
    }

    impl RenderFeature for Terrain {
        fn label(&self) -> &str {
            "terrain"
        }

        fn declare<'f>(&'f self, frame: &mut FrameDecl<'f>, view: &FeatureView) {}

        fn geometry<'f>(
            &'f self,
            frame: &mut FrameDecl<'f>,
            view: &FeatureView,
            draws: &mut GeometryDraws<'f>,
        ) {
            let camera = view.camera;
            let tiles = import_tiles(frame, self.tiles);
            draws.buffer(BufferUse { buffer: tiles, access: BufferAccess::Read });
            draws.slot(self.heights);
            // The recorder borrows the provider until the frame is recorded.
            draws.record(move |pass| {
                pass.bind_pipeline(self.pipeline);
                pass.push_address(0, camera, 0);
                pass.push_address(8, tiles, 0);
                pass.push_slot(16, self.heights);
                pass.draw(0..6, 0..64);
            });
        }
    }

    /// The provider's own import, as any pass's.
    fn import_tiles(frame: &mut FrameDecl<'_>, tiles: lactose_rhi_api::BufferHandle) -> BufferId {
        let state = StateOn { state: BufferState::ShaderRead, queue: QueueRole::Graphics };
        frame.import_buffer(&BufferImport {
            label: "terrain tiles",
            buffer: tiles,
            sharing: Sharing::Exclusive,
            initial: state,
            last: state,
            ready: None,
        })
    }

    /// The provider's own test, on null with no renderer: its draws collected and
    /// declared as a pass of their own, over the ids the test declared.
    fn provider_draws_alone<'f>(
        terrain: &'f Terrain,
        frame: &mut FrameDecl<'f>,
        view: FeatureView,
        targets: [lactose_renderer::graph::ImageId; 5],
    ) -> PassId {
        let view = view.with_g_buffer(targets);
        let mut draws = GeometryDraws::new();
        terrain.geometry(frame, &view, &mut draws);
        draws.declare(frame, &view, "terrain alone")
    }

    /// A provider's push block is its own, whole: the recorder above pushes every byte
    /// its stages read, the camera's address among them, and reads nothing of the
    /// renderer's head, which is pushed only before a resident mesh's first draw. What
    /// the two share is the bound, the least any backend's block holds.
    const BLOCK_MAX: u32 = lactose_rhi_api::PUSH_BYTES_MAX;
    const _: () = assert!(shader::GEOMETRY_PUSH_BYTES <= BLOCK_MAX);
}

/// The states a pipeline of each pass type is made with.
fn the_states(lit: Format) -> [(Vec<ColourTargetDesc>, DepthDesc); 3] {
    PassType::ALL.map(|pass| (ColourTargets::of(pass, lit).as_slice().to_vec(), pass.depth()))
}

/// A frame of a renderer with a G-buffer is declared as any other.
fn declare<'f>(
    renderer: &'f mut Renderer,
    decl: &mut FrameDecl<'f>,
    view: &FrameView,
) -> Result<DeclaredFrame> {
    renderer.declare(decl, view)
}
