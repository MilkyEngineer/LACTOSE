//! The values of the G-buffer's and the lights' facade that are built: the targets, the
//! pipeline states of the three pass types, the grid's indices and the view a provider is
//! handed. Each is a number a shader, a pipeline or a provider is written against.

use std::num::NonZeroU32;

use lactose_render_graph::{BufferImport, FrameDecl, TransientImage};
use lactose_renderer::{
    ColourTargets, FeatureView, GBufferTexel, GeometryDraws, LightBin, LightRecord, LightSet,
    PassType, Pipeline, RenderFeature, SurfaceSample, Target,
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
            Format::R32Uint,
            Format::Rgba16Float,
            Format::Rgba16Float,
            Format::R32Float,
        ]
    );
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
/// lit target and reads the five, so no pipeline reads an attachment it writes.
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
    let forward = ColourTargets::of(PassType::Forward, lit);
    assert_eq!(forward.as_slice().len(), 1);
    assert_eq!(forward.as_slice()[0].format, lit);
    assert_eq!(forward.as_slice()[0].write_mask, WriteMask::ALL);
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
