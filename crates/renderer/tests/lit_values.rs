//! The values of the G-buffer's and the lights' facade that are built: the targets, the
//! pipeline states of the three pass types, the grid's indices and the view a provider is
//! handed. Each is a number a shader, a pipeline or a provider is written against.

use std::num::NonZeroU32;

use lactose_render_graph::{BufferImport, FrameDecl, TransientImage};
use lactose_renderer::{
    ColourTargets, FeatureView, GBufferTexel, GeometryDraws, LightBin, LightRecord, LightSet,
    MaterialRecord, MotionView, PassType, Pipeline, Pool, RenderFeature, SceneStats, SurfaceInput,
    SurfaceSample, Target,
};
use lactose_rhi_api::{
    BufferHandle, BufferState, Compare, Cull, Extent, Format, QueueRole, Sharing, StateOn,
    WriteMask,
};

/// The G-buffer is five targets after the lit one, in formats the facade has had since
/// milestone 2, at 28 bytes a pixel.
#[test]
fn the_g_buffer_is_five_targets_of_28_bytes() {
    let lit = Format::Bgra8Unorm;
    let formats: Vec<Format> = Target::ALL.iter().map(|target| target.format(lit)).collect();
    assert_eq!(
        formats,
        [
            Format::Bgra8Unorm,
            Format::Rgba8Srgb,
            Format::Rgba8Unorm,
            Format::Rgba16Float,
            Format::Rgba16Float,
            Format::R32Float,
        ]
    );
    // No target is an integer format: MoltenVK warns of blending on every pipeline that
    // has one, and a device test fails on a driver's warning.
    assert!(!formats.contains(&Format::R32Uint));
    let bytes: u32 = Target::G_BUFFER.iter().map(|target| target.format(lit).texel_bytes()).sum();
    assert_eq!(bytes, Target::G_BUFFER_BYTES);
    assert_eq!(bytes, 28);
    for (at, target) in Target::ALL.iter().enumerate() {
        assert_eq!(target.index() as usize, at);
        assert!(target.label().starts_with("cheddar::"));
    }
    assert_eq!(Target::G_BUFFER, Target::ALL[1..]);
}

/// The lit target is one of the two 8-bit formats a present blits from with no
/// conversion of its own.
#[test]
fn the_lit_target_is_an_eight_bit_format() {
    assert!(Target::lit_format(Format::Rgba8Unorm));
    assert!(Target::lit_format(Format::Bgra8Unorm));
    for refused in [
        Format::Rgba8Srgb,
        Format::Bgra8Srgb,
        Format::Rgba16Float,
        Format::R32Uint,
        Format::R32Float,
        Format::Depth32Float,
    ] {
        assert!(!Target::lit_format(refused), "{refused:?}");
    }
}

/// A G-buffer pipeline writes the five and not the lit target; the lighting's writes the
/// lit target and reads the five, so no pipeline reads an attachment it writes. A forward
/// pipeline has the lighting's targets, since it draws in the same pass after it.
#[test]
fn a_pipeline_s_targets_are_its_pass_type_s() {
    let lit = Format::Rgba8Unorm;
    let g_buffer = ColourTargets::of(PassType::GBuffer, lit);
    let lighting = ColourTargets::lighting(lit);
    assert_eq!(g_buffer.as_slice().len(), Target::COUNT);
    assert_eq!(lighting.as_slice().len(), Target::COUNT);
    for target in Target::ALL {
        let at = target.index() as usize;
        let (written, read) = (g_buffer.as_slice()[at], lighting.as_slice()[at]);
        assert_eq!(written.format, target.format(lit));
        assert_eq!(read.format, target.format(lit));
        let is_lit = target == Target::Lit;
        assert_eq!(written.write_mask, if is_lit { WriteMask::NONE } else { WriteMask::ALL });
        assert_eq!(read.write_mask, if is_lit { WriteMask::ALL } else { WriteMask::NONE });
        // The stage's bit for the attachment is set on the side that writes it.
        assert_eq!(Target::G_BUFFER_MASK >> at & 1 == 1, !is_lit);
        assert_eq!(Target::LIT_MASK >> at & 1 == 1, is_lit);
    }
    assert!(ColourTargets::of(PassType::DepthOnly, lit).as_slice().is_empty());
    // The geometry pass is the one pass with the depth, so a forward pipeline is made for
    // its six attachments and writes the lit one alone.
    let forward = ColourTargets::of(PassType::Forward, lit);
    assert_eq!(forward, lighting);
    assert_eq!(forward.as_slice().len(), Target::COUNT);
    assert_eq!(forward.as_slice()[0].write_mask, WriteMask::ALL);
    assert!(forward.as_slice()[1..].iter().all(|target| target.write_mask == WriteMask::NONE));
}

/// Three pass types of sixteen pipelines: the 48 of architecture section 12.5.
#[test]
fn the_pass_types_and_the_axes_are_48_pipelines() {
    assert_eq!(PassType::ALL.len(), PassType::COUNT);
    assert_eq!(PassType::PIPELINES, 48);
    for (at, pass) in PassType::ALL.into_iter().enumerate() {
        assert_eq!(pass.index(), at);
        let depth = pass.depth();
        assert_eq!(depth.format, Format::Depth32Float);
        assert_eq!(depth.compare, Compare::Less);
        assert_eq!(depth.write, pass != PassType::Forward);
    }
    for axes in 0..Pipeline::COUNT as u32 {
        let pipeline = Pipeline::new(axes).expect("one of the sixteen");
        let two_sided = axes & Pipeline::TWO_SIDED != 0;
        assert_eq!(pipeline.cull(), if two_sided { Cull::None } else { Cull::Back });
    }
}

/// A bin's index and its place are each other's reverse, over the whole table.
#[test]
fn a_bin_s_index_and_place_round_trip() {
    assert_eq!(LightBin::COUNT, 32 * 18 * 24);
    assert_eq!(LightBin::BYTES, 128);
    assert_eq!(LightBin::TABLE_BYTES, 13_824 * 128);
    for bin in 0..LightBin::COUNT {
        let [column, row, slice] = LightBin::place(bin);
        assert!(column < LightBin::COLUMNS && row < LightBin::ROWS && slice < LightBin::SLICES);
        assert_eq!(LightBin::index(column, row, slice), bin);
    }
    assert_eq!(LightBin::index(0, 0, 1), LightBin::COLUMNS * LightBin::ROWS);
}

/// A slice begins at each power of two metres and at one and a half times each, from
/// 0.1875 m to 384 m, and the rule takes nothing below zero: the client's near plane, 0.1
/// m, and every distance below 0.125 m are slice 0 and not the last.
#[test]
fn a_slice_is_the_distance_s_bits() {
    let begins: [f32; 23] = [
        0.1875, 0.25, 0.375, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0,
        48.0, 64.0, 96.0, 128.0, 192.0, 256.0, 384.0,
    ];
    assert_eq!(begins.len() as u32, LightBin::SLICES - 1);
    assert_eq!(begins[0], LightBin::NEAREST);
    for (at, begin) in begins.into_iter().enumerate() {
        let slice = at as u32 + 1;
        assert_eq!(LightBin::slice(begin), slice, "{begin}");
        assert_eq!(LightBin::slice(begin.next_down()), slice - 1, "below {begin}");
    }
    let below_an_eighth = 0.125_f32.next_down();
    for near in [0.0, f32::from_bits(1), f32::MIN_POSITIVE, 0.01, 0.1, below_an_eighth, 0.125] {
        assert_eq!(LightBin::slice(near), 0, "{near}");
    }
    // These are distances whose `bits >> 22` is under 248: a rule that subtracts first,
    // in unsigned arithmetic, wraps and gives them the last slice.
    assert!(0.1_f32.to_bits() >> 22 < 248 && below_an_eighth.to_bits() >> 22 < 248);
    for far in [384.0_f32.next_up(), 1.0e6, f32::MAX, f32::INFINITY] {
        assert_eq!(LightBin::slice(far), LightBin::SLICES - 1, "{far}");
    }
}

/// The lights a frame is handed are a capacity chosen at load (decision 5.14): the
/// sixteenth pool of the report, after the scene's fifteen, with a count beside it.
#[test]
fn the_lights_are_the_sixteenth_pool() {
    assert_eq!(Pool::COUNT, 16);
    assert_eq!(Pool::ALL[Pool::COUNT - 1], Pool::Lights);
    assert_eq!(Pool::Lights as usize, Pool::COUNT - 1);
    assert_eq!(SceneStats::default().lights_dropped, 0);
}

/// The numbers a frame's lights and a shading model are bounded by, and the pixel no
/// surface wrote.
#[test]
fn the_bounds_and_the_cleared_pixel() {
    assert_eq!(LightRecord::MAX, 1024);
    assert_eq!(LightRecord::BYTES, 64);
    const { assert!(LightRecord::CONE_MAX < std::f32::consts::FRAC_PI_2) };
    assert_eq!(SurfaceSample::STANDARD, 0);
    assert_eq!(SurfaceSample::MODELS, 2048);
    let cleared = GBufferTexel::CLEARED;
    assert_eq!(cleared.distance.to_bits(), 0);
    assert_eq!((cleared.base, cleared.normal), ([0; 4], 0));
    assert_eq!((cleared.emissive, cleared.motion), ([0; 4], [0; 4]));
    let none = LightSet::NONE;
    assert!(none.lights.is_empty());
    assert_eq!((none.ambient, none.exposure), ([0.0; 3], 1.0));
}

/// A provider that draws nothing into the G-buffer.
struct Overlay;

impl RenderFeature for Overlay {
    fn label(&self) -> &str {
        "overlay"
    }

    fn declare<'f>(&'f self, _: &mut FrameDecl<'f>, _: &FeatureView) {}
}

/// A view made with a G-buffer names it and keeps the rest, and a provider that does not
/// override `geometry` adds no draw.
#[test]
fn a_view_with_a_g_buffer_and_a_provider_without_draws() {
    let extent = Extent { width: 64, height: 36 };
    let lit = Format::Rgba8Unorm;
    let mut frame = FrameDecl::new(1);
    let state = StateOn { state: BufferState::ShaderRead, queue: QueueRole::Graphics };
    let camera = frame.import_buffer(&BufferImport {
        label: "camera",
        buffer: BufferHandle::from_parts(0, NonZeroU32::MIN),
        sharing: Sharing::Exclusive,
        initial: state,
        last: state,
        ready: None,
    });
    let mut transient = |label, format| {
        frame.transient_image(&TransientImage { label, format, extent, mips: 1, layers: 1 })
    };
    let target = transient("target", lit);
    let depth = transient("depth", Format::Depth32Float);
    let targets = Target::G_BUFFER.map(|target| transient(target.label(), target.format(lit)));

    let plain = FeatureView::new(target, depth, camera, extent);
    assert_eq!(plain.g_buffer, None);
    let view = plain.with_g_buffer(targets);
    assert_eq!(view.g_buffer, Some(targets));
    assert_eq!(
        (view.target, view.depth, view.camera, view.extent),
        (target, depth, camera, extent)
    );

    let mut draws = GeometryDraws::new();
    Overlay.geometry(&mut frame, &view, &mut draws);
    assert_eq!(format!("{draws:?}"), "GeometryDraws { .. }");
}

/// A sample of every field, the values chosen so that each conversion's result is worked by
/// hand below.
fn a_sample() -> SurfaceSample {
    SurfaceSample {
        base_colour: [0.0, 1.0, 0.5],
        alpha: 0.3,
        normal: [1.0, 0.0, 0.0],
        roughness: 0.5,
        emissive: [0.0, 1.0e6, 1.0],
        metallic: 0.25,
        occlusion: 0.5,
        model: 3,
    }
}

/// `pack` against values worked by hand: each channel at its ends, the sRGB function at
/// one half, the ties that round to even, the normal's two halves and its bytes in their
/// order, and a motion and an emissive channel past a half float's range.
#[test]
fn a_texel_is_its_sample_packed_by_hand() {
    let texel = GBufferTexel::pack(&a_sample(), [70_000.0, -1.0e9], 12.5);
    // 0.5 through the sRGB function is 0.73536, 187.52 of 255; an occlusion of 0.5 is
    // 127.5 of 255, a tie, to 128.
    assert_eq!(texel.base, [0, 255, 188, 128]);
    // [1, 0, 0]: `x` is 65535, `y` the centre's 32767.5, a tie, to 32768, in the high half.
    assert_eq!(texel.normal, 0x8000_ffff);
    assert_eq!(texel.normal.to_le_bytes(), [0xff, 0xff, 0x00, 0x80]);
    // 1.0e6 is past the largest finite half float, 0x7bff; one is 0x3c00, a half 0x3800.
    assert_eq!(texel.emissive, [0x0000, 0x7bff, 0x3c00, 0x3800]);
    // The motion clamped to 65504 either way; a quarter is 0x3400 and three 0x4200.
    assert_eq!(texel.motion, [0x7bff, 0xfbff, 0x3400, 0x4200]);
    assert_eq!(texel.motion(), [65504.0, -65504.0]);
    assert_eq!(texel.distance, 12.5);

    let below = |normal| GBufferTexel::pack(&SurfaceSample { normal, ..a_sample() }, [0.0; 2], 1.0);
    // Straight ahead is the centre of both halves.
    assert_eq!(below([0.0, 0.0, 1.0]).normal, 0x8000_8000);
    // Straight behind folds to the corner.
    assert_eq!(below([0.0, 0.0, -1.0]).normal, 0xffff_ffff);
    // [0.6, 0, -0.8]: p is [3/7, 0], folded to [1, 4/7]; 4/7 * 0.5 + 0.5 of 65535 is
    // 51491.78, 0xc924.
    assert_eq!(below([0.6, 0.0, -0.8]).normal, 0xc924_ffff);

    // The half float's ties: 1 + 2^-11 is between 0x3c00 and 0x3c01 and rounds to the even
    // one, 1 + 3 * 2^-11 between 0x3c01 and 0x3c02 and rounds up; 2^-25 is half the least
    // subnormal and rounds to zero, 3 * 2^-25 to two of them.
    let emissive = [1.0 + 2f32.powi(-11), 1.0 + 3.0 * 2f32.powi(-11), 2f32.powi(-25)];
    let texel = GBufferTexel::pack(&SurfaceSample { emissive, ..a_sample() }, [0.0; 2], 1.0);
    assert_eq!(texel.emissive[..3], [0x3c00, 0x3c02, 0x0000]);
    let emissive = [3.0 * 2f32.powi(-25), 2f32.powi(-24), 2f32.powi(-14)];
    let texel = GBufferTexel::pack(&SurfaceSample { emissive, ..a_sample() }, [0.0; 2], 1.0);
    assert_eq!(texel.emissive[..3], [0x0002, 0x0001, 0x0400]);
}

/// `surface` reads back what `pack` wrote: each field exactly where its texel holds it, the
/// normal within the rounding of its sixteen bits, and no surface at a distance of zero.
#[test]
fn a_texel_reads_back_as_its_sample() {
    let texel = GBufferTexel::pack(&a_sample(), [0.5, -0.25], 3.0);
    let read = texel.surface().expect("a distance above zero is a surface");
    assert_eq!(read.base_colour[..2], [0.0, 1.0]);
    // The texel's 188 decoded: ((188 / 255 + 0.055) / 1.055)^2.4.
    assert!((read.base_colour[2] - 0.502_886_5).abs() < 1.0e-6);
    assert_eq!(read.alpha, 1.0);
    assert_eq!((read.roughness, read.metallic, read.occlusion), (0.5, 0.25, 128.0 / 255.0));
    assert_eq!(read.emissive, [0.0, 65504.0, 1.0]);
    assert_eq!(read.model, 3);
    assert_eq!(texel.motion(), [0.5, -0.25]);
    let normals: [[f32; 3]; 7] = [
        [1.0, 0.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
        [0.6, 0.0, -0.8],
        [-0.48, 0.6, 0.64],
        [-0.48, -0.6, -0.64],
    ];
    for normal in normals {
        let texel = GBufferTexel::pack(&SurfaceSample { normal, ..a_sample() }, [0.0; 2], 1.0);
        let read = texel.surface().expect("a surface").normal;
        let off = (0..3).map(|a| (read[a] - normal[a]).abs()).fold(0.0, f32::max);
        assert!(off < 1.0e-4, "{normal:?} read back as {read:?}");
    }
    assert_eq!(GBufferTexel::CLEARED.surface(), None);
    assert_eq!(GBufferTexel { distance: 0.0, ..texel }.surface(), None);
}

/// A material's record and its four samples, the frame the world's axes.
fn a_material() -> MaterialRecord {
    MaterialRecord {
        base_colour: [0.5, 2.0, 1.0, 0.5],
        emissive: [2.0, 3.0, 4.0],
        alpha_cutoff: 0.5,
        metallic: 2.0,
        roughness: 0.8,
        normal_scale: 2.0,
        occlusion: 0.25,
        textures: [0; 4],
        surface: 0,
    }
}

/// The texel of three bytes, as a sampler of a `Rgba8Unorm` texture returns it.
fn texel(bytes: [u8; 3]) -> [f32; 3] {
    bytes.map(|b| f32::from(b) / 255.0)
}

fn an_input(normal: [u8; 3]) -> SurfaceInput {
    SurfaceInput {
        base: [1.0, 1.0, 0.25, 1.0],
        normal: texel(normal),
        surface: [0.5, 0.5, 0.75],
        emissive: [0.5, 1.0, 0.0],
        frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    }
}

/// The standard surface against values worked by hand: each factor, the clamps, the
/// occlusion's strength, and the normal texture's lean along `u`, against `v` for green,
/// and with the scale on `x` and `y` alone.
#[test]
fn the_standard_surface_by_hand() {
    let sample = a_material().sample(&an_input([128, 128, 255]));
    assert_eq!(sample.base_colour, [0.5, 1.0, 0.25]);
    assert_eq!(sample.alpha, 0.5);
    // A roughness of 0.8 times 0.5; a metallic of 2 times 0.75, clamped.
    assert_eq!((sample.roughness, sample.metallic), (0.4, 1.0));
    // 1 + 0.25 * (0.5 - 1).
    assert_eq!(sample.occlusion, 0.875);
    assert_eq!(sample.emissive, [1.0, 3.0, 0.0]);
    assert_eq!(sample.model, SurfaceSample::STANDARD);
    // The flat texel gives the interpolated normal.
    assert_eq!(sample.normal, [0.0, 0.0, 1.0]);

    // 255 128 128 is `m = [1, 0, 0]`, scaled to 2, along the tangent.
    let along_u = a_material().sample(&an_input([255, 128, 128]));
    assert_eq!(along_u.normal, [1.0, 0.0, 0.0]);
    // 128 255 128 is `m = [0, 1, 0]`, against the bitangent: green points against `v`.
    let along_v = a_material().sample(&an_input([128, 255, 128]));
    assert_eq!(along_v.normal, [0.0, -1.0, 0.0]);
    // 255 128 255 is `m = [1, 0, 1]`, scaled to `[2, 0, 1]`: the scale is not on `z`.
    let leaning = a_material().sample(&an_input([255, 128, 255])).normal;
    let expected = [2.0 / 5f32.sqrt(), 0.0, 1.0 / 5f32.sqrt()];
    assert!((0..3).all(|a| (leaning[a] - expected[a]).abs() < 1.0e-6), "{leaning:?}");
    // No tangent or bitangent where the texture coordinate does not vary: a lean along
    // `u` sums to no length, and the sample's normal is the interpolated one.
    let flat =
        SurfaceInput { frame: [[0.0; 3], [0.0; 3], [0.0, 0.0, 1.0]], ..an_input([255, 128, 128]) };
    assert_eq!(a_material().sample(&flat).normal, [0.0, 0.0, 1.0]);
    // Each channel clamped below as above.
    let dark =
        MaterialRecord { base_colour: [-1.0, 0.5, 0.5, -1.0], roughness: -1.0, ..a_material() };
    let sample = dark.sample(&an_input([128, 128, 255]));
    assert_eq!((sample.base_colour[0], sample.alpha, sample.roughness), (0.0, 0.0, 0.0));
}

/// The step and the motion by hand: a fraction that rose, one that did not, the
/// fixed-frame mode's, and a point that was behind the earlier camera.
#[test]
fn the_motion_and_its_step_by_hand() {
    assert_eq!(MotionView::step(0.25, 0.75), 0.5);
    assert_eq!(MotionView::step(0.75, 0.25), 0.5);
    assert_eq!(MotionView::step(0.5, 0.5), 1.0);
    assert_eq!(MotionView::step(0.0, 1.0), 1.0);
    // [1, 0.5] / 2 less [0.5, 0.5] / 1.
    assert_eq!(MotionView::motion([1.0, 0.5, 0.3, 2.0], [0.5, 0.5, 0.1, 1.0]), [0.0, -0.25]);
    assert_eq!(MotionView::motion([1.0, 0.5, 0.3, 2.0], [0.5, 0.5, 0.1, 0.0]), [0.0, 0.0]);
    assert_eq!(MotionView::motion([1.0, 0.5, 0.3, 2.0], [0.5, 0.5, 0.1, -1.0]), [0.0, 0.0]);
    assert_eq!(MotionView::motion([1.0, 0.5, 0.3, 2.0], [0.5, 0.5, 0.1, f32::NAN]), [0.0, 0.0]);
}
