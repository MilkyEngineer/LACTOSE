//! The values of the G-buffer's and the lights' facade that are built: the targets, the
//! pipeline states of the three pass types, the grid's indices and the view a provider is
//! handed. Each is a number a shader, a pipeline or a provider is written against.

use std::f64::consts::PI;
use std::num::NonZeroU32;

use lactose_math::render::RenderPosition;
use lactose_math::{Scalar, Vec3};
use lactose_present_api::{Light, RenderTransform};
use lactose_render_graph::{BufferImport, FrameDecl, TransientImage};
use lactose_renderer::{
    ColourTargets, FeatureView, GBufferTexel, GeometryDraws, LightBin, LightHeader, LightRecord,
    LightSet, MaterialRecord, MotionView, PassType, Pipeline, PlacedLight, Pool, Projection,
    RenderFeature, SceneStats, SurfaceInput, SurfaceSample, Target, ViewData,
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

// ---- The lights, the bins and the standard model ----

fn scalar(x: f64) -> Scalar {
    Scalar::from_f64(x)
}

fn colour(rgb: [f64; 3]) -> Vec3 {
    Vec3::new(scalar(rgb[0]), scalar(rgb[1]), scalar(rgb[2]))
}

fn at(cell: [i32; 3], offset: [f32; 3]) -> RenderPosition {
    RenderPosition { cell, offset }
}

const UNTURNED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

fn placed(light: Light, position: RenderPosition, rotation: [f32; 4]) -> PlacedLight {
    PlacedLight { transform: RenderTransform { position, rotation }, light }
}

fn point_light(rgb: [f64; 3], intensity: f64, range: f64) -> Light {
    Light::point(colour(rgb), scalar(intensity), scalar(range))
}

fn spot_light(range: f64, inner: f64, outer: f64) -> Light {
    Light::spot(colour([1.0; 3]), scalar(2.0), scalar(range), scalar(inner), scalar(outer))
}

/// `LightRecord::of` by hand for each kind, and each light that lights nothing.
#[test]
fn a_record_is_its_light_by_hand() {
    let position = at([3, -2, 1], [0.5, -1.25, 31.0]);
    let point = placed(point_light([1.0, -0.5, 2.0], 3.0, 10.0), position, UNTURNED);
    let record = LightRecord::of(&point).expect("a point light");
    assert_eq!(record.position, position);
    assert_eq!(record.range, 10.0);
    // A channel below zero is zero; the rest times the intensity.
    assert_eq!(record.colour, [3.0, 0.0, 6.0]);
    assert_eq!((record.cone_scale, record.cone_offset), (0.0, 1.0));
    assert_eq!(record.direction, [0.0, 0.0, -1.0]);
    // A product past the largest `f32` is that.
    let bright = placed(point_light([1.0, 0.0, 0.0], 1.0e300, 1.0), position, UNTURNED);
    assert_eq!(LightRecord::of(&bright).expect("a light").colour[0], f32::MAX);

    // A spot: the cosines in 64-bit floats, then each rounded once.
    let spot =
        LightRecord::of(&placed(spot_light(5.0, 0.25, 0.5), position, UNTURNED)).expect("a spot");
    let scale = 1.0 / (0.25_f64.cos() - 0.5_f64.cos());
    assert_eq!(spot.cone_scale, scale as f32);
    assert_eq!(spot.cone_offset, (-0.5_f64.cos() * scale) as f32);
    assert_eq!(spot.direction, [0.0, 0.0, -1.0]);
    assert_eq!(spot.colour, [2.0; 3]);
    // A quarter turn about `+Y` turns `-Z` to `-X`, whatever the rotation's length.
    let half = std::f32::consts::FRAC_1_SQRT_2;
    for length in [1.0, 3.0, 0.01] {
        let turn = [0.0, half * length, 0.0, half * length];
        let spot = LightRecord::of(&placed(spot_light(5.0, 0.25, 0.5), position, turn))
            .expect("a turned spot");
        let expected = [-1.0, 0.0, 0.0];
        assert!((0..3).all(|a| (spot.direction[a] - expected[a]).abs() < 1.0e-6), "{length}");
    }
    // The outer angle clamped to `CONE_MAX`, and the inner to the outer.
    let wide = LightRecord::of(&placed(spot_light(5.0, 3.0, 3.0), position, UNTURNED))
        .expect("a wide spot");
    let outer = f64::from(LightRecord::CONE_MAX);
    assert_eq!(wide.cone_scale, 1.0e4);
    assert_eq!(wide.cone_offset, (-outer.cos() * 1.0e4) as f32);
    // An inner angle that is not a number is zero.
    let inner = LightRecord::of(&placed(spot_light(5.0, f64::NAN, 0.5), position, UNTURNED))
        .expect("a spot with no inner angle");
    assert_eq!(inner.cone_scale, (1.0 / (1.0 - 0.5_f64.cos())) as f32);

    let unlit: [(&str, Light, [f32; 4]); 14] = [
        ("no range", point_light([1.0; 3], 1.0, 0.0), UNTURNED),
        ("a range below zero", point_light([1.0; 3], 1.0, -1.0), UNTURNED),
        ("an infinite range", point_light([1.0; 3], 1.0, f64::INFINITY), UNTURNED),
        ("a range not a number", point_light([1.0; 3], 1.0, f64::NAN), UNTURNED),
        ("no intensity", point_light([1.0; 3], 0.0, 1.0), UNTURNED),
        ("an infinite intensity", point_light([1.0; 3], f64::INFINITY, 1.0), UNTURNED),
        ("no colour", point_light([0.0; 3], 1.0, 1.0), UNTURNED),
        ("a colour below zero", point_light([-1.0, 0.0, -2.0], 1.0, 1.0), UNTURNED),
        ("a colour not a number", point_light([1.0, f64::NAN, 1.0], 1.0, 1.0), UNTURNED),
        ("a rotation of no length", point_light([1.0; 3], 1.0, 1.0), [0.0; 4]),
        ("a rotation not a number", point_light([1.0; 3], 1.0, 1.0), [f32::NAN, 0.0, 0.0, 1.0]),
        ("a spot of no angle", spot_light(1.0, 0.0, 0.0), UNTURNED),
        ("a spot below zero", spot_light(1.0, 0.0, -0.5), UNTURNED),
        ("a spot not a number", spot_light(1.0, 0.0, f64::NAN), UNTURNED),
    ];
    for (what, light, rotation) in unlit {
        assert_eq!(LightRecord::of(&placed(light, position, rotation)), None, "{what}");
    }
}

/// The rule holds after the casts: a light whose range, or every channel of whose colour,
/// rounds to zero as an `f32` has no record, since it would light nothing and still take a
/// slot of the capacity and of each bin it reaches.
#[test]
fn a_light_that_rounds_to_nothing_has_no_record() {
    let position = at([0, 0, 0], [0.0, 0.0, 0.0]);
    let cases = [
        ("a range of 1e-50", point_light([1.0; 3], 1.0, 1.0e-50)),
        ("a range whose square is zero", point_light([1.0; 3], 1.0, 1.0e-30)),
        ("a colour of 1e-46", point_light([1.0e-46; 3], 1.0, 5.0)),
        ("an intensity of 1e-300", point_light([1.0; 3], 1.0e-300, 5.0)),
    ];
    for (what, light) in cases {
        assert_eq!(LightRecord::of(&placed(light, position, UNTURNED)), None, "{what}");
    }
    // One channel above zero as an `f32` is a record.
    let dim = point_light([1.0e-46, 0.0, 1.0], 1.0, 1.0);
    let record = LightRecord::of(&placed(dim, position, UNTURNED)).expect("a dim light");
    assert!(record.range > 0.0 && record.colour == [0.0, 0.0, 1.0], "{record:?}");
}

/// A range above the largest `f32` is the largest, as a colour's product is: a light whose
/// range is past every world lights everything, and does not vanish.
#[test]
fn a_range_past_f32_is_the_largest() {
    let position = at([0, 0, 0], [0.0, 0.0, 0.0]);
    let far = placed(point_light([1.0; 3], 1.0, 1.0e300), position, UNTURNED);
    assert_eq!(LightRecord::of(&far).expect("a light").range, f32::MAX);
}

/// The header's and a record's bytes, word by word.
#[test]
fn the_header_and_a_record_are_their_bytes() {
    let header = LightHeader { count: 7, ambient: [0.5, 0.25, 2.0], exposure: 3.0 };
    let bytes = header.to_bytes();
    let word = |bytes: &[u8], at: usize| -> [u8; 4] { bytes[at..at + 4].try_into().expect("4") };
    assert_eq!(word(&bytes, 0), 7_u32.to_le_bytes());
    assert_eq!(word(&bytes, 4), [0; 4]);
    for (at, value) in [(8, 0.5_f32), (12, 0.25), (16, 2.0), (20, 3.0)] {
        assert_eq!(word(&bytes, at), value.to_le_bytes(), "{at}");
    }
    assert_eq!(bytes[24..], [0; 8]);
    assert_eq!(bytes.len() as u32, LightHeader::BYTES);

    let record = LightRecord {
        position: at([1, -2, 3], [4.0, 5.0, 6.0]),
        range: 7.0,
        cone_scale: 8.0,
        colour: [9.0, 10.0, 11.0],
        cone_offset: 12.0,
        direction: [13.0, 14.0, 15.0],
    };
    let bytes = record.to_bytes();
    for (at, cell) in [(0, 1_i32), (4, -2), (8, 3)] {
        assert_eq!(word(&bytes, at), cell.to_le_bytes());
    }
    for n in 4..=15 {
        assert_eq!(word(&bytes, 4 * (n - 1)), (n as f32).to_le_bytes(), "{n}");
    }
    assert_eq!(word(&bytes, 60), [0; 4]);
    assert_eq!(bytes.len() as u32, LightRecord::BYTES);
}

/// The sRGB transfer function in 64-bit floats, to 255ths before the rounding.
fn display_f64(exposure: f64, radiance: f64) -> f64 {
    let x = (exposure * radiance.max(0.0)).min(1.0);
    let encoded = if x <= 0.003_130_8 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
    encoded * 255.0
}

/// `display` against the sRGB function in 64-bit floats: the same byte, but where the
/// 64-bit value is within a thousandth of a half, and the exposure before the encoding.
#[test]
fn the_display_is_the_srgb_function() {
    for exposure in [1.0_f32, 0.37, 2.5] {
        for k in 0..=6000 {
            let radiance = k as f32 / 4096.0;
            let header = LightHeader { count: 0, ambient: [0.0; 3], exposure };
            let [r, g, b, a] = header.display([radiance, radiance * 0.5, 0.0]);
            assert_eq!((b, a), (0, 255));
            for (byte, value) in [(r, radiance), (g, radiance * 0.5)] {
                let exact = display_f64(f64::from(exposure), f64::from(value));
                let near_half = (exact.fract() - 0.5).abs() < 1.0e-3;
                let off = (f64::from(byte) - exact.round()).abs();
                assert!(off == 0.0 || (near_half && off <= 1.0), "{exposure} {value}: {byte}");
            }
        }
    }
    let twice = LightHeader { count: 0, ambient: [0.0; 3], exposure: 2.0 };
    // 0.25 exposed is 0.5, 0.73536 encoded, 187.52 of 255; encoded first and then exposed,
    // it would be 255.
    assert_eq!(twice.display([0.25, 0.0, 1.0]), [188, 0, 255, 255]);
    assert_eq!(twice.display([f32::NAN, -1.0, f32::INFINITY]), [0, 0, 255, 255]);
}

/// The view the bins' and the model's tests are of: yawed and pitched, so that no axis of
/// the grid is the world's.
fn a_view(extent: Extent) -> ViewData {
    let projection = Projection { fov_y: 1.0, near: 0.1, far: 1000.0 };
    ViewData::orbit(at([2, 0, -1], [3.0, 1.5, -7.0]), 0.6, -0.35, 6.0, projection, extent, 1500.0)
}

/// Rows 0, 1 and 3 of the camera's matrix over its first three columns, and their
/// translations, in 64-bit floats.
fn rows(view: &ViewData) -> ([[f64; 3]; 3], [f64; 3]) {
    let m = view.camera.clip_from_cell.map(f64::from);
    let row = |r: usize| [m[r], m[4 + r], m[8 + r]];
    ([row(0), row(1), row(3)], [m[12], m[13], m[15]])
}

fn dot64(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A record's position relative to `cell`, in 64-bit floats.
fn relative64(position: RenderPosition, cell: [i32; 3]) -> [f64; 3] {
    let size = f64::from(RenderPosition::CELL_SIZE);
    core::array::from_fn(|a| {
        f64::from(position.cell[a] - cell[a]) * size + f64::from(position.offset[a])
    })
}

/// The point whose clip position is the centre of `pixel` at a clip `w` of `distance`:
/// the three equations of rows 0, 1 and 3 solved by Cramer's rule, which assumes nothing
/// of the rows' angles.
fn unprojected(view: &ViewData, extent: Extent, pixel: [u32; 2], distance: f64) -> [f64; 3] {
    let ([r0, r1, r3], [t0, t1, t3]) = rows(view);
    let x = (f64::from(pixel[0]) + 0.5) / f64::from(extent.width) * 2.0 - 1.0;
    let y = 1.0 - (f64::from(pixel[1]) + 0.5) / f64::from(extent.height) * 2.0;
    let rhs = [x * distance - t0, y * distance - t1, distance - t3];
    let det = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    let whole = det(r0, r1, r3);
    core::array::from_fn(|axis| {
        let swap = |row: [f64; 3], value: f64| {
            let mut row = row;
            row[axis] = value;
            row
        };
        det(swap(r0, rhs[0]), swap(r1, rhs[1]), swap(r3, rhs[2])) / whole
    })
}

/// `surface_point` of a pixel and its `w` against the point the matrix takes to that
/// pixel's centre at that `w`, solved in 64-bit floats, within the rounding of 32-bit ones.
#[test]
fn the_surface_point_is_the_pixel_s_centre_at_its_distance() {
    for extent in [Extent { width: 64, height: 36 }, Extent { width: 2560, height: 1440 }] {
        let view = a_view(extent);
        let eye = view.eye.map(f64::from);
        let (width, height) = (extent.width, extent.height);
        let pixels = [[0, 0], [width - 1, height - 1], [width / 3, 7], [5, height / 2]];
        for pixel in pixels {
            for distance in [0.1_f32, 0.15, 2.0, 37.5, 900.0] {
                let host = view.surface_point(extent, pixel, distance);
                let exact = unprojected(&view, extent, pixel, f64::from(distance));
                let bound = 1.0e-5 * (f64::from(distance) + dot64(eye, eye).sqrt());
                for axis in 0..3 {
                    let off = (f64::from(host[axis]) - exact[axis]).abs();
                    assert!(off < bound, "{extent:?} {pixel:?} {distance}: {host:?} {exact:?}");
                }
            }
        }
    }
}

/// `LightBin::of`: the pixel's centre inside its column's and its row's bounds, the rows
/// from the top, over extents that are and are not multiples of the grid.
#[test]
fn a_pixel_s_bin_holds_its_centre() {
    let extents = [(64, 36), (2560, 1440), (100, 37), (31, 17), (1, 1)];
    for (width, height) in extents {
        let extent = Extent { width, height };
        let (mut columns, mut rows) = (0_u64, 0_u64);
        for y in 0..height {
            for x in 0..width {
                let [column, row, slice] = LightBin::place(LightBin::of(extent, [x, y], 1.0));
                assert_eq!(slice, LightBin::slice(1.0));
                let ndc_x = (f64::from(x) + 0.5) / f64::from(width) * 2.0 - 1.0;
                let ndc_y = 1.0 - (f64::from(y) + 0.5) / f64::from(height) * 2.0;
                let xl = f64::from(column) / 16.0 - 1.0;
                let xr = f64::from(column + 1) / 16.0 - 1.0;
                let yt = 1.0 - f64::from(row) / 9.0;
                let yb = 1.0 - f64::from(row + 1) / 9.0;
                assert!(xl <= ndc_x && ndc_x < xr, "{extent:?} {x}: column {column}");
                assert!(yb < ndc_y && ndc_y <= yt, "{extent:?} {y}: row {row}");
                columns |= 1 << column;
                rows |= 1 << row;
            }
        }
        if width >= LightBin::COLUMNS && height >= LightBin::ROWS {
            assert_eq!((columns.count_ones(), rows.count_ones()), (32, 18), "{extent:?}");
        }
    }
    // The slice is the distance's.
    let extent = Extent { width: 64, height: 36 };
    assert_eq!(LightBin::of(extent, [0, 0], 0.1), LightBin::index(0, 0, 0));
    assert_eq!(LightBin::of(extent, [63, 35], 500.0), LightBin::index(31, 17, 23));
    assert_eq!(LightBin::of(extent, [63, 0], 0.25), LightBin::index(31, 0, 2));
}

/// `depths` at each slice's ends: each slice's `near` is the distance `slice` first puts in
/// it, its `far` the next one's `near`, and the first and last are open.
#[test]
fn a_slice_s_depths_are_its_ends() {
    assert_eq!(LightBin::depths(0), [0.0, LightBin::NEAREST]);
    assert_eq!(LightBin::depths(LightBin::SLICES - 1), [384.0, f32::MAX]);
    for slice in 0..LightBin::SLICES {
        let [near, far] = LightBin::depths(slice);
        assert!(near < far);
        assert_eq!(LightBin::slice(far.next_down()), slice, "{slice}");
        if slice > 0 {
            assert_eq!(LightBin::slice(near), slice, "{slice}");
            assert_eq!(LightBin::slice(near.next_down()), slice - 1, "{slice}");
            assert_eq!(LightBin::depths(slice - 1)[1], near, "{slice}");
        }
    }
}

/// A generator of the tests' own, so that the cases are the same on every run.
struct Cases(u64);

impl Cases {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) as f64 / u64::MAX as f64
    }

    fn within(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.next()
    }
}

/// The distance from each of bin `bin`'s six planes to `c`, positive inward, in 64-bit
/// floats, each side plane's normal made unit from its own components.
fn bin_distances(view: &ViewData, bin: u32, c: [f64; 3]) -> [f64; 6] {
    let ([r0, r1, r3], _) = rows(view);
    let [x, y, s] = LightBin::place(bin).map(f64::from);
    let plane = |row: [f64; 3], bound: f64, sign: f64| {
        let n: [f64; 3] = core::array::from_fn(|a| sign * (row[a] - bound * r3[a]));
        dot64(n, c) / dot64(n, n).sqrt()
    };
    let w = dot64(r3, c) / dot64(r3, r3).sqrt();
    let [near, far] = LightBin::depths(s as u32).map(f64::from);
    [
        plane(r0, x / 16.0 - 1.0, 1.0),
        plane(r0, (x + 1.0) / 16.0 - 1.0, -1.0),
        plane(r1, 1.0 - y / 9.0, -1.0),
        plane(r1, 1.0 - (y + 1.0) / 9.0, 1.0),
        w - near,
        far - w,
    ]
}

/// `LightRecord::bins` against the sphere tested against each of the bin's planes in
/// 64-bit floats: listed wherever that test reaches the bin by more than a millimetre,
/// and never where it misses by more. Many listed lights' centres are outside the bin, so
/// a rule that tests the centre alone fails.
#[test]
fn the_binning_s_rule_is_the_sphere_s() {
    let extent = Extent { width: 64, height: 36 };
    let view = a_view(extent);
    let ([_, _, r3], _) = rows(&view);
    let eye = view.eye.map(f64::from);
    let mut cases = Cases(5);
    let (mut listed, mut by_the_sphere_alone) = (0, 0);
    for _ in 0..48 {
        let ahead = cases.within(-2.0, 120.0);
        let side =
            [cases.within(-40.0, 40.0), cases.within(-25.0, 25.0), cases.within(-40.0, 40.0)];
        let metres: [f64; 3] = core::array::from_fn(|a| eye[a] + ahead * r3[a] + side[a]);
        let range = cases.within(0.05, 24.0);
        let size = f64::from(RenderPosition::CELL_SIZE);
        let cell = metres.map(|m| (m / size).round());
        let position = RenderPosition {
            cell: core::array::from_fn(|a| view.camera.cell[a] + cell[a] as i32),
            offset: core::array::from_fn(|a| (metres[a] - cell[a] * size) as f32),
        };
        let record = LightRecord {
            position,
            range: range as f32,
            cone_scale: 0.0,
            colour: [1.0; 3],
            cone_offset: 1.0,
            direction: [0.0, 0.0, -1.0],
        };
        let relative = relative64(position, view.camera.cell);
        let c: [f64; 3] = core::array::from_fn(|a| relative[a] - eye[a]);
        let r = f64::from(record.range);
        for bin in 0..LightBin::COUNT {
            let distances = bin_distances(&view, bin, c);
            let reaches = distances.iter().all(|&d| d > -r + 1.0e-3);
            let misses = distances.iter().any(|&d| d < -r - 1.0e-3);
            let rule = record.bins(&view, bin);
            assert!(!reaches || rule, "a light reaching bin {bin} is not listed: {record:?}");
            assert!(!misses || !rule, "a light missing bin {bin} is listed: {record:?}");
            if rule {
                listed += 1;
                by_the_sphere_alone += usize::from(distances.iter().any(|&d| d < 0.0));
            }
        }
    }
    assert!(listed > 1000 && by_the_sphere_alone > 100, "{listed} {by_the_sphere_alone}");
}

fn normalize64(v: [f64; 3]) -> [f64; 3] {
    let length = dot64(v, v).sqrt();
    v.map(|c| c / length)
}

/// "The standard model" transcribed in 64-bit floats from the README's text.
fn lit64(
    sample: &SurfaceSample,
    point: [f32; 3],
    view: &ViewData,
    header: &LightHeader,
    lights: &[LightRecord],
) -> [f64; 3] {
    let n = sample.normal.map(f64::from);
    let point = point.map(f64::from);
    let v = normalize64(core::array::from_fn(|a| f64::from(view.eye[a]) - point[a]));
    let nv = dot64(n, v).max(1e-4);
    let al = f64::from(sample.roughness).max(f64::from(SurfaceSample::ROUGHNESS_MIN)).powi(2);
    let al2 = al * al;
    let (base, metallic) = (sample.base_colour.map(f64::from), f64::from(sample.metallic));
    let cd = base.map(|c| c * (1.0 - metallic));
    let f0 = base.map(|c| 0.04 * (1.0 - metallic) + c * metallic);
    let mut sum = [0.0; 3];
    for record in lights {
        let relative = relative64(record.position, view.camera.cell);
        let t: [f64; 3] = core::array::from_fn(|a| relative[a] - point[a]);
        let d2 = dot64(t, t);
        let range2 = f64::from(record.range).powi(2);
        if d2 >= range2 {
            continue;
        }
        let l = t.map(|c| c / d2.sqrt());
        let nl = dot64(n, l);
        if nl <= 0.0 {
            continue;
        }
        let h = normalize64(core::array::from_fn(|a| l[a] + v[a]));
        let (nh, vh) = (dot64(n, h).clamp(0.0, 1.0), dot64(v, h).clamp(0.0, 1.0));
        let d = al2 / (PI * (nh * nh * (al2 - 1.0) + 1.0).powi(2));
        let visibility = 0.5 / (nl * (nv * (1.0 - al) + al) + nv * (nl * (1.0 - al) + al));
        let window = (1.0 - (d2 / range2).powi(2)).clamp(0.0, 1.0).powi(2);
        let direction = record.direction.map(f64::from);
        let toward = -dot64(direction, l);
        let cone = (toward * f64::from(record.cone_scale) + f64::from(record.cone_offset))
            .clamp(0.0, 1.0)
            .powi(2);
        for a in 0..3 {
            let fresnel = f0[a] + (1.0 - f0[a]) * (1.0 - vh).powi(5);
            let reflected = cd[a] / PI + d * visibility * fresnel;
            sum[a] += reflected * f64::from(record.colour[a]) * window * cone * nl / d2.max(1e-4);
        }
    }
    core::array::from_fn(|a| {
        let ambient = f64::from(header.ambient[a]) * base[a] * f64::from(sample.occlusion);
        f64::from(sample.emissive[a]) + ambient + sum[a]
    })
}

/// A point light of `range` and `colour` at `offset` from the centre of `cell`.
fn a_point(cell: [i32; 3], offset: [f32; 3], range: f32, colour: [f32; 3]) -> LightRecord {
    LightRecord {
        position: at(cell, offset),
        range,
        cone_scale: 0.0,
        colour,
        cone_offset: 1.0,
        direction: [0.0, 0.0, -1.0],
    }
}

/// Each channel of `host` within a ten-thousandth of `exact`'s.
fn close(what: &str, host: [f32; 3], exact: [f64; 3]) {
    for a in 0..3 {
        let off = (f64::from(host[a]) - exact[a]).abs();
        assert!(off <= 1.0e-4 * exact[a].abs() + 1.0e-6, "{what}: {host:?} {exact:?}");
    }
}

/// `SurfaceSample::lit` against the model in 64-bit floats: a dielectric, a metal, a
/// grazing view, a light just inside its range and one at it, a light in another cell,
/// and a spot past its outer angle, between its two and inside its inner one.
#[test]
fn the_standard_model_against_64_bit_floats() {
    let view = a_view(Extent { width: 64, height: 36 });
    let cell = view.camera.cell;
    let point = [view.eye[0] - 3.0, view.eye[1] - 1.0, view.eye[2] - 4.0];
    let to_eye = normalize64(core::array::from_fn(|a| f64::from(view.eye[a] - point[a])));
    let facing = to_eye.map(|c| c as f32);
    let header = LightHeader { count: 0, ambient: [0.02, 0.03, 0.05], exposure: 1.0 };
    let dielectric = SurfaceSample {
        base_colour: [0.6, 0.4, 0.2],
        alpha: 1.0,
        normal: facing,
        roughness: 0.5,
        emissive: [0.0, 0.01, 0.0],
        metallic: 0.0,
        occlusion: 0.75,
        model: SurfaceSample::STANDARD,
    };
    let metal = SurfaceSample { metallic: 1.0, roughness: 0.3, ..dielectric };
    // A normal at right angles to the view, leaned a thousandth toward it.
    let across = normalize64([to_eye[2], 0.0, -to_eye[0]]);
    let grazing = normalize64(core::array::from_fn(|a| across[a] + 1.0e-3 * to_eye[a]));
    let grazing = SurfaceSample { normal: grazing.map(|c| c as f32), ..dielectric };
    // Lights about the point, in the camera's cell and one in the next cell along `x`.
    let near = |offset: [f32; 3]| -> [f32; 3] { core::array::from_fn(|a| point[a] + offset[a]) };
    let mut other_cell = a_point(cell, near([2.0, 1.0, 0.0]), 6.0, [2.0, 5.0, 1.0]);
    other_cell.position.cell[0] += 1;
    other_cell.position.offset[0] -= RenderPosition::CELL_SIZE;
    let lights = [
        a_point(cell, near([1.0, 2.0, 2.5]), 8.0, [4.0, 3.0, 2.0]),
        a_point(cell, near([-1.5, 0.5, 2.0]), 5.0, [1.0, 1.0, 6.0]),
        other_cell,
        // Just inside its range: the window is small and not zero.
        a_point(cell, near([0.0, 0.0, 2.97]), 3.0, [50.0; 3]),
    ];
    let none = dielectric.lit(point, &view, &header, &[]);
    for (what, sample) in [("dielectric", dielectric), ("metal", metal), ("grazing", grazing)] {
        close(
            what,
            sample.lit(point, &view, &header, &lights),
            lit64(&sample, point, &view, &header, &lights),
        );
        for light in &lights {
            let alone = std::slice::from_ref(light);
            close(
                what,
                sample.lit(point, &view, &header, alone),
                lit64(&sample, point, &view, &header, alone),
            );
        }
    }
    // Each light adds to the dielectric, the one just inside its range among them.
    for light in &lights {
        let alone = dielectric.lit(point, &view, &header, std::slice::from_ref(light));
        assert!(alone.iter().zip(none).any(|(l, n)| *l > n), "{light:?}");
    }
    // At its range a light adds nothing: `d2` is the range's square exactly.
    let at_range = a_point(cell, near([0.0, 0.0, 2.0]), 2.0, [50.0; 3]);
    assert_eq!(dielectric.lit(point, &view, &header, &[at_range]), none);
    // The ambient is the base colour's and the occlusion's whatever the normal.
    for normal in [[0.0, 0.0, 1.0], [0.0, -1.0, 0.0], facing] {
        let turned = SurfaceSample { normal, ..dielectric };
        assert_eq!(turned.lit(point, &view, &header, &[]), none);
    }
    let expected: [f32; 3] = core::array::from_fn(|a| {
        dielectric.emissive[a]
            + header.ambient[a] * dielectric.base_colour[a] * dielectric.occlusion
    });
    assert_eq!(none, expected);

    // A spot two metres along the normal, its axis turned by `angle` from the point: past
    // its outer angle, between its two, and inside its inner one.
    let flat = SurfaceSample { normal: [0.0, 0.0, 1.0], ..dielectric };
    let (inner, outer) = (0.3_f64, 0.6_f64);
    let scale = 1.0 / (inner.cos() - outer.cos());
    let unlit = flat.lit(point, &view, &header, &[]);
    for (angle, reaches) in [(0.9_f64, false), (0.45, true), (0.1, true)] {
        let spot = LightRecord {
            cone_scale: scale as f32,
            cone_offset: (-outer.cos() * scale) as f32,
            direction: [angle.sin() as f32, 0.0, -angle.cos() as f32],
            ..a_point(cell, near([0.0, 0.0, 2.0]), 6.0, [30.0; 3])
        };
        let host = flat.lit(point, &view, &header, &[spot]);
        close(&format!("a spot at {angle}"), host, lit64(&flat, point, &view, &header, &[spot]));
        assert_eq!(host != unlit, reaches, "{angle}");
    }
}

/// The standard model's three floors against `lit64`: a roughness of zero (a metal's
/// highlight, its half vector a tenth of a radian from the normal), a normal facing a tenth
/// away from the eye, and a light half a centimetre from the surface. Without its floor
/// each reads far from the 64-bit model, which keeps them.
#[test]
fn the_model_s_three_floors_against_64_bit_floats() {
    let view = a_view(Extent { width: 64, height: 36 });
    let cell = view.camera.cell;
    let point = [view.eye[0] - 3.0, view.eye[1] - 1.0, view.eye[2] - 4.0];
    let to_eye = normalize64(core::array::from_fn(|a| f64::from(view.eye[a] - point[a])));
    let across = normalize64([to_eye[2], 0.0, -to_eye[0]]);
    let header = LightHeader { count: 0, ambient: [0.02, 0.03, 0.05], exposure: 1.0 };
    let base = SurfaceSample {
        base_colour: [0.6, 0.4, 0.2],
        alpha: 1.0,
        normal: to_eye.map(|c| c as f32),
        roughness: 0.5,
        emissive: [0.0; 3],
        metallic: 0.0,
        occlusion: 1.0,
        model: SurfaceSample::STANDARD,
    };
    let near = |offset: [f64; 3]| -> [f32; 3] {
        core::array::from_fn(|a| (f64::from(point[a]) + offset[a]) as f32)
    };
    // Roughness zero: a metal, the eye along the normal, the half vector 0.1 rad off it.
    let h: [f64; 3] =
        core::array::from_fn(|a| 0.1_f64.cos() * to_eye[a] + 0.1_f64.sin() * across[a]);
    let hv = dot64(h, to_eye);
    let l: [f64; 3] = core::array::from_fn(|a| 2.0 * hv * h[a] - to_eye[a]);
    let smooth = SurfaceSample { roughness: 0.0, metallic: 1.0, ..base };
    let light = a_point(cell, near(l.map(|c| 2.0 * c)), 6.0, [3.0; 3]);
    let exact = lit64(&smooth, point, &view, &header, &[light]);
    let unlit = lit64(&smooth, point, &view, &header, &[]);
    assert!(exact[0] - unlit[0] > 1.0e-3, "the light reaches the highlight");
    close("roughness zero", smooth.lit(point, &view, &header, &[light]), exact);
    // A normal a tenth away from the eye, lit along it.
    let away = normalize64(core::array::from_fn(|a| across[a] - 0.1 * to_eye[a]));
    let leaning = SurfaceSample { normal: away.map(|c| c as f32), ..base };
    let light = a_point(cell, near(away.map(|c| 2.0 * c)), 6.0, [3.0; 3]);
    close(
        "a normal facing away",
        leaning.lit(point, &view, &header, &[light]),
        lit64(&leaning, point, &view, &header, &[light]),
    );
    // A light half a centimetre from the surface, along its normal.
    let light = a_point(cell, near(to_eye.map(|c| 0.005 * c)), 1.0, [1.0; 3]);
    close(
        "a light within a centimetre",
        base.lit(point, &view, &header, &[light]),
        lit64(&base, point, &view, &header, &[light]),
    );
}

/// A light of the largest range, as `LightRecord::of` makes one past `f32`: `bins` lists it
/// in every bin, as the sphere tested in 64-bit floats reaches each, and the model lights a
/// point with it as `lit64` does, with no value that is not a number, wherever the light
/// is. The range's square is infinite in 32-bit floats, and the stages' arithmetic takes it.
#[test]
fn the_bins_and_the_model_at_the_largest_range() {
    let view = a_view(Extent { width: 64, height: 36 });
    let cell = view.camera.cell;
    let point = [view.eye[0] - 3.0, view.eye[1] - 1.0, view.eye[2] - 4.0];
    let header = LightHeader { count: 0, ambient: [0.02, 0.03, 0.05], exposure: 1.0 };
    let past = point_light([4.0, 3.0, 2.0], 1.0, 1.0e300);
    let mut light = LightRecord::of(&placed(past, at(cell, [0.0; 3]), UNTURNED)).expect("a light");
    assert_eq!(light.range, f32::MAX);
    let eye = view.eye.map(f64::from);
    for (what, offset) in [
        ("near the point", [point[0] + 1.0, point[1] + 2.0, point[2] + 2.5]),
        ("behind the eye", [view.eye[0] + 30.0, view.eye[1], view.eye[2] + 40.0]),
        ("far ahead", [point[0] - 400.0, point[1], point[2] - 600.0]),
    ] {
        light.position = at(cell, offset);
        let relative = relative64(light.position, cell);
        let c: [f64; 3] = core::array::from_fn(|a| relative[a] - eye[a]);
        let r = f64::from(light.range);
        for bin in 0..LightBin::COUNT {
            let reaches = bin_distances(&view, bin, c).iter().all(|&d| d > -r + 1.0e-3);
            assert!(reaches && light.bins(&view, bin), "{what}: bin {bin} is not listed");
        }
        let toward = normalize64(core::array::from_fn(|a| f64::from(offset[a] - point[a])));
        let sample = SurfaceSample {
            base_colour: [0.6, 0.4, 0.2],
            alpha: 1.0,
            normal: toward.map(|c| c as f32),
            roughness: 0.5,
            emissive: [0.0; 3],
            metallic: 0.0,
            occlusion: 1.0,
            model: SurfaceSample::STANDARD,
        };
        let shaded = sample.lit(point, &view, &header, &[light]);
        assert!(shaded.iter().all(|c| c.is_finite()), "{what}: {shaded:?}");
        let none = sample.lit(point, &view, &header, &[]);
        assert!(shaded.iter().zip(none).all(|(l, n)| *l > n), "{what}: the light adds");
        close(what, shaded, lit64(&sample, point, &view, &header, &[light]));
    }
}
