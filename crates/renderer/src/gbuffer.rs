//! The G-buffer and the geometry pass (architecture section 12.5; the milestone 3 plan,
//! decisions 5.2, 5.8 and 5.21; D177): the colour targets a surface is written to and lit
//! from inside one render pass, the surface sample they pack, the three pass types' pipeline
//! states, what a renderer with a G-buffer is made with and what its frame declares, and how
//! a provider draws into the same targets.
//!
//! **Status: facade.** `README.md`, "The geometry pass", "The G-buffer" and "Motion", is the
//! full statement. The plain data here is built: the targets, their formats and the pipeline
//! states are constants a dependent crate makes its own pipelines from. Every body that
//! decides anything is `todo!()`: `cull` writes the geometry pass, its sixteen pipelines
//! and the host functions their two stages transcribe (`MaterialRecord::sample`,
//! `GBufferTexel`'s three and `MotionView`'s three), `lighting` the rest.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: the bodies are `todo!()`; `cull` and `lighting` remove this with the \
              module's last one"
)]

use std::ops::Range;
use std::sync::Arc;

use lactose_core::Result;
use lactose_render_graph::{BufferId, BufferUse, FrameDecl, ImageId, PassId, RenderRecorder};
use lactose_rhi_api::{
    ColourTargetDesc, Compare, CookedShader, Cull, DepthDesc, Device, Extent, Format,
    GraphicsPipelineHandle, HeapSlot, WriteMask,
};

use crate::camera::CameraData;
use crate::cull::ViewData;
use crate::feature::FeatureView;
use crate::frame::{Renderer, RendererDesc};
use crate::pipeline::DEPTH;
use crate::records::{MaterialRecord, Pipeline};
use crate::scene::SceneDesc;

/// One of the three pass types of architecture section 12.5. With the sixteen material
/// axes of [`Pipeline`] they give the 48 graphics pipelines, all made at load; milestone 3
/// binds the G-buffer's sixteen alone (decision 5.8).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum PassType {
    /// Writes a surface to the G-buffer, in the geometry pass.
    GBuffer = 0,
    /// Writes depth alone, in a pass with no colour attachment. Nothing declares such a
    /// pass at milestone 3: it has no shadow and no cascade.
    DepthOnly = 1,
    /// Evaluates a surface and its lighting in one stage and writes the lit target alone,
    /// in the geometry pass, after the lighting's draw: its pipelines name the pass's six
    /// targets, as the lighting's does, so that they fit the one pass that has the depth.
    /// Nothing binds it at milestone 3, and `lactose-rhi-api` has no blend state yet: the
    /// sixteen are made without one and gain it with that crate's.
    Forward = 2,
}

impl PassType {
    /// The pass types.
    pub const COUNT: usize = 3;
    /// The pass types, in order.
    pub const ALL: [Self; 3] = [Self::GBuffer, Self::DepthOnly, Self::Forward];
    /// The graphics pipelines the axes give: sixteen for each pass type.
    pub const PIPELINES: u32 = (Self::COUNT * Pipeline::COUNT) as u32;

    /// The pass type's index: the number its pipelines are counted from, sixteen to a type.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The depth state of the pass type's pipelines: `Depth32Float`, tested `Less`, and
    /// written by all but [`Forward`](Self::Forward).
    #[must_use]
    pub const fn depth(self) -> DepthDesc {
        DepthDesc { format: DEPTH, compare: Compare::Less, write: !matches!(self, Self::Forward) }
    }
}

/// A colour attachment of the geometry pass, by its number: the lit target, then the five
/// targets of the G-buffer. Input `i` of the lighting stage is attachment `i` (rhi-api,
/// "Render passes and the local read"), so a target's number is also the input it is read
/// through.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Target {
    /// The lit target: the frame's own, [`FrameView::target`](crate::FrameView::target),
    /// in the caller's format. The lighting stage writes each texel a surface was drawn
    /// at and leaves the rest at the clear; no G-buffer pipeline writes it.
    Lit = 0,
    /// The base colour in red, green and blue, and the occlusion in alpha.
    Base = 1,
    /// The normal, octahedral, sixteen bits to a coordinate: two bytes of the target's four
    /// for each.
    Normal = 2,
    /// The emissive colour in red, green and blue, and the roughness in alpha.
    Emissive = 3,
    /// The motion in red and green, the metallic factor in blue and the shading model in
    /// alpha.
    Motion = 4,
    /// The distance from the eye along the view's forward axis, in metres. Zero where no
    /// surface was drawn.
    Distance = 5,
}

impl Target {
    /// The colour attachments of the geometry pass: what `with_g_buffer` asks of
    /// `Capabilities::colour_attachments`.
    pub const COUNT: usize = 6;
    /// The attachments, in order.
    pub const ALL: [Self; 6] =
        [Self::Lit, Self::Base, Self::Normal, Self::Emissive, Self::Motion, Self::Distance];
    /// The G-buffer's five, in order: attachments one to five.
    pub const G_BUFFER: [Self; 5] =
        [Self::Base, Self::Normal, Self::Emissive, Self::Motion, Self::Distance];
    /// The bytes of the G-buffer's five targets for one pixel: 4, 4, 8, 8 and 4.
    pub const G_BUFFER_BYTES: u32 = 28;
    /// The bytes of the depth attachment for one pixel.
    pub const DEPTH_BYTES: u32 = 4;
    /// The bits of `CookedShader::outputs` a G-buffer fragment stage has set, and of
    /// `CookedShader::inputs` the lighting stage has: attachments one to five.
    pub const G_BUFFER_MASK: u32 = 0b11_1110;
    /// The bit of `CookedShader::outputs` the lighting stage and a forward stage have set:
    /// attachment zero.
    pub const LIT_MASK: u32 = 0b1;

    /// The attachment's number in the geometry pass.
    #[must_use]
    pub const fn index(self) -> u32 {
        self as u32
    }

    /// The target's format: `lit`, the caller's, for [`Lit`](Self::Lit), and the
    /// G-buffer's own for the rest. The six are 32 bytes of colour for a pixel, which is
    /// what the M1 holds in a tile of 32 by 32: a change here that takes the colour past
    /// 32 bytes halves that tile and goes to the planner before it merges (`README.md`,
    /// "The G-buffer").
    #[must_use]
    pub const fn format(self, lit: Format) -> Format {
        match self {
            Self::Lit => lit,
            Self::Base => Format::Rgba8Srgb,
            Self::Normal => Format::Rgba8Unorm,
            Self::Emissive | Self::Motion => Format::Rgba16Float,
            Self::Distance => Format::R32Float,
        }
    }

    /// The label the target's transient image is declared under. The lit target is the
    /// caller's import and has the caller's label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lit => "cheddar::lit",
            Self::Base => "cheddar::base",
            Self::Normal => "cheddar::normal",
            Self::Emissive => "cheddar::emissive",
            Self::Motion => "cheddar::motion",
            Self::Distance => "cheddar::distance",
        }
    }

    /// Whether `lit` is a format a lit target may have: `Rgba8Unorm` or `Bgra8Unorm`. The
    /// lighting stage writes display-referred values, encoded by the stage itself, so an
    /// `Srgb` format would encode them twice, and a float target waits for the first pass
    /// that reads one (`README.md`, "The lit target").
    #[must_use]
    pub const fn lit_format(lit: Format) -> bool {
        matches!(lit, Format::Rgba8Unorm | Format::Bgra8Unorm)
    }
}

/// The colour targets of a pipeline, in the order a pass numbers them: what
/// `GraphicsPipelineDesc::colour` is given.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ColourTargets {
    /// The targets, of which the first `count` are the pipeline's.
    targets: [ColourTargetDesc; Target::COUNT],
    /// How many the pipeline has.
    count: usize,
}

impl ColourTargets {
    /// The targets of a pipeline of `pass` over a lit target of format `lit`.
    ///
    /// - For [`PassType::GBuffer`], all six: the lit target with an empty write mask and
    ///   the five of the G-buffer with every channel.
    /// - For [`PassType::DepthOnly`], none.
    /// - For [`PassType::Forward`], all six, as [`lighting`](Self::lighting) has them: the
    ///   lit target with every channel and the five of the G-buffer with an empty write
    ///   mask. A forward pipeline draws in the geometry pass, after the lighting's draw,
    ///   since no other pass has the depth, and a pipeline's colour targets are its
    ///   pass's.
    #[must_use]
    pub const fn of(pass: PassType, lit: Format) -> Self {
        let (lit_mask, rest_mask, count) = match pass {
            PassType::GBuffer => (WriteMask::NONE, WriteMask::ALL, Target::COUNT),
            PassType::DepthOnly => (WriteMask::NONE, WriteMask::NONE, 0),
            PassType::Forward => (WriteMask::ALL, WriteMask::NONE, Target::COUNT),
        };
        Self::masked(lit, lit_mask, rest_mask, count)
    }

    /// The targets of the lighting stage's pipeline: all six, the lit target with every
    /// channel and the five of the G-buffer with an empty write mask, since the stage
    /// reads each as an input.
    #[must_use]
    pub const fn lighting(lit: Format) -> Self {
        Self::masked(lit, WriteMask::ALL, WriteMask::NONE, Target::COUNT)
    }

    /// The first `count` attachments, the lit target under `lit_mask` and the rest under
    /// `rest_mask`.
    const fn masked(lit: Format, lit_mask: WriteMask, rest_mask: WriteMask, count: usize) -> Self {
        let mut targets = [ColourTargetDesc { format: lit, write_mask: lit_mask }; Target::COUNT];
        let mut at = 1;
        while at < Target::COUNT {
            let format = Target::ALL[at].format(lit);
            targets[at] = ColourTargetDesc { format, write_mask: rest_mask };
            at += 1;
        }
        Self { targets, count }
    }

    /// The targets, as a pipeline's description takes them.
    #[must_use]
    pub fn as_slice(&self) -> &[ColourTargetDesc] {
        &self.targets[..self.count]
    }
}

impl Pipeline {
    /// Which side a pipeline of these axes does not draw: neither with
    /// [`TWO_SIDED`](Self::TWO_SIDED), and the back without it.
    #[must_use]
    pub const fn cull(self) -> Cull {
        if self.has(Self::TWO_SIDED) { Cull::None } else { Cull::Back }
    }
}

/// What a surface is, at one fragment: the one value a surface's evaluation returns, the
/// G-buffer packs and the lighting consumes, on the deferred path and on the forward one
/// (`docs/proposals/artist-surfaces.md`). **Its fields, their order, types, units and
/// ranges are frozen** (decision 5.21, D177): a change is a cook break for every cooked
/// surface. It is never in a buffer, and no byte of a frame is its layout; a shader
/// declares it as the same fields in the same order (`README.md`, "The G-buffer's shader
/// interface"). The order frozen is the order the fields are declared in here, and the
/// type is `repr(C)` for that alone: its offsets then follow the declaration, so a build
/// can hold the order by them, as `tests/lit_consumers.rs` does.
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(C)]
pub struct SurfaceSample {
    /// The base colour, linear, each channel from zero to one.
    pub base_colour: [f32; 3],
    /// The coverage, from zero to one: what a pipeline with `Pipeline::ALPHA_TESTED`
    /// compares with the material's cut-off, and a forward stage's opacity. The stage
    /// discards, never the surface. The G-buffer does not hold it.
    pub alpha: f32,
    /// The shading normal: a unit vector along the world's axes, which are the axes of
    /// positions relative to any cell. A surface returns the front face's. On a back face
    /// of a two-sided pipeline the fragment stage reverses it once the surface has
    /// returned, as glTF asks of a double-sided material, so the normal the G-buffer packs
    /// and the lighting consumes is on the eye's side (`README.md`, "The standard
    /// surface").
    pub normal: [f32; 3],
    /// The perceptual roughness, from zero to one.
    pub roughness: f32,
    /// The emissive radiance, linear, each channel zero or more, in the unit the lit
    /// radiance is in before exposure.
    pub emissive: [f32; 3],
    /// The metallic factor, from zero to one.
    pub metallic: f32,
    /// How much of the ambient light reaches the surface, from zero to one.
    pub occlusion: f32,
    /// The shading model the lighting evaluates the sample under, below
    /// [`MODELS`](Self::MODELS). [`STANDARD`](Self::STANDARD) is the only one milestone 3
    /// has; the lighting stage shades any other as it.
    pub model: u32,
}

impl SurfaceSample {
    /// The standard model: Lambert's diffuse term and a GGX specular one
    /// (`README.md`, "The standard model").
    pub const STANDARD: u32 = 0;
    /// The shading models the G-buffer can name: a whole number a half float holds
    /// exactly.
    pub const MODELS: u32 = 2048;
}

/// What the standard surface reads at a fragment beside its material's record: its four
/// textures' samples, and the frame its normal texture is read in. Not frozen: what a
/// surface of the cooked switch reads is that surface's own, and
/// `docs/proposals/artist-surfaces.md` leaves it to the spike.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SurfaceInput {
    /// The base colour texture's sample: the colour, linear as the sampler of an sRGB
    /// format returns it, and the alpha.
    pub base: [f32; 4],
    /// The normal texture's sample as stored, each channel from zero to one.
    pub normal: [f32; 3],
    /// The surface texture's sample: occlusion, roughness and metallic.
    pub surface: [f32; 3],
    /// The emissive texture's sample, linear.
    pub emissive: [f32; 3],
    /// The frame, in the world's axes: the tangent, along which the texture coordinate's
    /// `u` grows; the bitangent, along which its `v` grows; and the unit normal the
    /// vertices' were interpolated to. All three are the front face's on either face: a
    /// surface is not told which face it is on, and the stage reverses the sample's
    /// normal on a back face. A shader derives the first two from the screen-space
    /// derivatives of the position and of the texture coordinate (`README.md`, "The
    /// standard surface"); a vertex has no tangent. The first two are zero where the
    /// texture coordinate does not vary.
    pub frame: [[f32; 3]; 3],
}

impl MaterialRecord {
    /// The standard surface, surface zero of the cooked switch: the sample a fragment of
    /// this material has. In 32-bit floats:
    ///
    /// - `base_colour` is the factor's first three times `input.base`'s, each clamped to
    ///   zero to one, and `alpha` the factor's fourth times `input.base`'s, clamped
    ///   likewise.
    /// - With `m = ((input.normal * 255 - 128) / 127)`, its `x` and `y` then multiplied by
    ///   `normal_scale`, and `[t, b, n] = input.frame`: `normal = normalize(m.x * t - m.y
    ///   * b + m.z * n)`, and `n` where that sum's squared length is not above zero. The
    ///   flat normal's texel, `128 128 255`, gives `n`. The green channel points against
    ///   `v`, as glTF's normal textures have it.
    /// - `roughness` is the factor times `input.surface[1]`, and `metallic` the factor
    ///   times `input.surface[2]`, each clamped to zero to one. `occlusion` is `1 +
    ///   occlusion * (input.surface[0] - 1)`.
    /// - `emissive` is the factor times `input.emissive`.
    /// - `model` is [`SurfaceSample::STANDARD`].
    ///
    /// The sample is the front face's. For a back face of a two-sided pipeline the stage,
    /// and a reference that follows it, then negates `normal`, each component, and changes
    /// nothing else: the texel is applied first and the result reversed.
    #[must_use]
    pub fn sample(&self, input: &SurfaceInput) -> SurfaceSample {
        todo!()
    }
}

/// One pixel of the G-buffer: the five targets' texels, as the device holds them. 28 bytes
/// (`Target::G_BUFFER_BYTES`).
///
/// | Target | Format | Holds |
/// |---|---|---|
/// | `Base` | `Rgba8Srgb` | The base colour through the sRGB transfer function, and the occlusion as a fraction of 255 |
/// | `Normal` | `Rgba8Unorm` | The octahedral normal, as the four bytes of one word: `x` in bits 0 to 15, `y` in bits 16 to 31 |
/// | `Emissive` | `Rgba16Float` | The emissive colour, and the roughness |
/// | `Motion` | `Rgba16Float` | The motion in `x` and `y`, the metallic factor, and the shading model as a whole number |
/// | `Distance` | `R32Float` | The distance along the view's forward axis in metres, above zero for a surface |
///
/// A cleared pixel is every word zero: a distance of zero, which no surface writes and the
/// lighting stage reads as "no surface". `README.md`, "The G-buffer", states each field's
/// rule once for the host and for the shader module every G-buffer stage writes through.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GBufferTexel {
    /// The `Base` target's four bytes: red, green, blue, alpha.
    pub base: [u8; 4],
    /// The `Normal` target's four bytes, as one word: red is bits 0 to 7, green bits 8 to
    /// 15, blue bits 16 to 23 and alpha bits 24 to 31, so a readback's four bytes are the
    /// word's, little-endian.
    pub normal: u32,
    /// The `Emissive` target's four half floats, as their bits.
    pub emissive: [u16; 4],
    /// The `Motion` target's four half floats, as their bits.
    pub motion: [u16; 4],
    /// The `Distance` target's float.
    pub distance: f32,
}

impl GBufferTexel {
    /// The cleared pixel: every word zero.
    pub const CLEARED: Self =
        Self { base: [0; 4], normal: 0, emissive: [0; 4], motion: [0; 4], distance: 0.0 };

    /// What a G-buffer stage writes for `sample`, a motion of `motion` and a distance of
    /// `distance`, with every conversion rounded to nearest, ties to even:
    ///
    /// - `base`: each colour channel through the sRGB transfer function, times 255,
    ///   rounded; the occlusion times 255, rounded.
    /// - `normal`: with `n` the normal, `p = n.xy / (|n.x| + |n.y| + |n.z|)`; where `n.z`
    ///   is below zero, `p = (1 - |p.yx|) * s(p.xy)` with `s` one for a component at or
    ///   above zero and minus one below it. Each coordinate is `round((p * 0.5 + 0.5) *
    ///   65535)`, `x` in the word's bits 0 to 15 and `y` in bits 16 to 31. A stage writes
    ///   each byte `k` of the word to its channel as the float `(k + 0.25) / 255`, which a
    ///   device stores as `k` where its conversion rounds to nearest or truncates, as
    ///   Metal's does by its specification and D3D-class hardware's by its rule of 0.6 of
    ///   a unit: there no device's rounding is in this word. Vulkan's text allows either
    ///   neighbour, `k` or `k + 1`, so on a Vulkan device a readback holds the word and
    ///   the specification does not (`README.md`, "The G-buffer").
    /// - `emissive`: the three channels and the roughness, each as the nearest half
    ///   float, a channel above the largest finite half float as that.
    /// - `motion`: `motion`'s two components, each clamped to the finite half floats'
    ///   range, 65504 either way, then the metallic factor and the model, each as the
    ///   nearest half float. A model below [`SurfaceSample::MODELS`] is exact. The clamp
    ///   is the stage's: a point that was close to the earlier camera's plane has a motion
    ///   past that range, and no texel holds an infinity.
    /// - `distance`: `distance`.
    ///
    /// `alpha` is not held. A device may round its conversion to `Rgba8Srgb` or to a half
    /// float the other way at a tie, which `README.md`, "The lit image's reference",
    /// bounds.
    #[must_use]
    pub fn pack(sample: &SurfaceSample, motion: [f32; 2], distance: f32) -> Self {
        todo!()
    }

    /// The sample the lighting stage reads back: each field decoded exactly from its
    /// texel. A stage reads each channel `v` of the `Normal` target as the byte `round(v *
    /// 255)` and joins the four as [`normal`](Self::normal) has them. The normal is then,
    /// with `c` each sixteen-bit coordinate, `p = c / 65535 * 2 - 1`, `n = (p.x, p.y, 1 -
    /// |p.x| - |p.y|)`, `t = max(-n.z, 0)`, `n.xy -= s(n.xy) * t`, normalised, with `s` as
    /// [`pack`](Self::pack) has it. Its `alpha` is one. `None` for a pixel no surface
    /// wrote: a distance of zero.
    #[must_use]
    pub fn surface(&self) -> Option<SurfaceSample> {
        todo!()
    }

    /// The motion the pixel holds: the first two half floats of the `Motion` target.
    #[must_use]
    pub fn motion(&self) -> [f32; 2] {
        todo!()
    }
}

/// What the latch writes after [`ViewData`] in the camera buffer of a renderer with a
/// G-buffer: the camera the frame before latched, and how far the fraction moved since.
/// A geometry vertex stage reads it at byte [`ViewData::BYTES`] of the view it is pushed.
///
/// 88 bytes, little-endian: the camera before, as [`CameraData`]'s 80 bytes (0); the step
/// as an `f32` (80); and four bytes of zero (84).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MotionView {
    /// The camera the frame before this one latched; this frame's own in the first frame
    /// of a renderer and in the first after a frame that was torn.
    pub before: CameraData,
    /// How much of a tick passed between the frame before and this one, in fractions of
    /// a tick ([`step`](Self::step)); zero where `before` is this frame's own camera.
    pub step: f32,
}

impl MotionView {
    /// The bytes of the record.
    pub const BYTES: u32 = 88;
    /// The bytes of the camera buffer of a renderer with a G-buffer: the view, then this.
    pub const VIEW_BYTES: u32 = ViewData::BYTES + Self::BYTES;

    /// The step from a frame drawn at the fraction `before` to one drawn at `now`: `now -
    /// before` where that is above zero, and `now - before + 1` otherwise, which reads a
    /// fraction that did not rise as one tick's turn. The client's fixed-frame mode draws
    /// every frame at one fraction, a tick apart, and has a step of one.
    #[must_use]
    pub fn step(before: f32, now: f32) -> f32 {
        todo!()
    }

    /// The record's bytes, as the camera buffer holds them after the view.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 88] {
        todo!()
    }

    /// The motion a fragment holds: `now.xy / now.w - before.xy / before.w`, in clip
    /// space's units after the division, `x` right and `y` up, two to the target's whole
    /// width or height. `now` is the fragment's clip position, and `before` the position
    /// the same point of the same instance had in the frame before, each interpolated
    /// from the vertex stage's two outputs:
    ///
    /// - a vertex's `now` is `camera.clip(drawn.apply(vertex))` with `drawn` its
    ///   instance's `SceneInstance::drawn(fraction, camera.cell)`, the position the stage
    ///   writes;
    /// - its `before` is `self.before.clip(earlier.apply(vertex))`, with `earlier` the
    ///   instance's `SceneInstance::drawn(fraction - self.step, self.before.cell)`: the
    ///   same line of the place and turn streams, carried back below zero where the frame
    ///   before was drawn in the tick before.
    ///
    /// Zero where `before[3]` is not above zero. `vertex` is the vertex the stage read,
    /// so a skinned vertex's motion is its instance's and the camera's, and not its
    /// bones' (`README.md`, "Motion").
    #[must_use]
    pub fn motion(now: [f32; 4], before: [f32; 4]) -> [f32; 2] {
        todo!()
    }
}

impl ViewData {
    /// The position a pixel's distance stands for, in metres from the centre of the
    /// camera's cell: what the lighting stage rebuilds from the `Distance` target, since a
    /// local read reaches colour attachments and never the depth.
    ///
    /// With `r0`, `r1` and `r3` rows 0, 1 and 3 of `camera.clip_from_cell` over its first
    /// three columns (`r3` is the view's forward axis), and the pixel's centre in clip
    /// space `x = (pixel[0] + 0.5) / extent.width * 2 - 1`, `y = 1 - (pixel[1] + 0.5) /
    /// extent.height * 2`:
    ///
    /// `eye + distance * (r3 + x * r0 / dot(r0, r0) + y * r1 / dot(r1, r1))`
    ///
    /// in 32-bit floats. The G-buffer's distance is the clip position's `w` the vertex
    /// stage computed, carried as a varying, so the result is the fragment's position but
    /// for rounding.
    ///
    /// What it asks of the matrix: `r0`, `r1` and `r3` are orthogonal, and `r3` has a
    /// length of one, so that `w` is the distance along it in metres; and the projection
    /// is centred, with no jitter and no off-centre frustum, either of which adds a
    /// multiple of row 3 to row 0 or row 1. [`ViewData::orbit`] and the latch write such a
    /// matrix and no other. A jittered projection brings its offset to `x` and `y` here
    /// and in the stage, which is a change of this function and of no record.
    #[must_use]
    pub fn surface_point(&self, extent: Extent, pixel: [u32; 2], distance: f32) -> [f32; 3] {
        todo!()
    }
}

/// A vertex stage and the fragment stage it is drawn with.
#[derive(Clone, Copy, Debug)]
pub struct StagePair<'a> {
    /// The vertex stage.
    pub vertex: &'a CookedShader,
    /// The fragment stage.
    pub fragment: &'a CookedShader,
}

/// What a renderer with a G-buffer is made with, beside its scene
/// ([`Renderer::with_g_buffer`]).
#[derive(Clone, Copy, Debug)]
pub struct GBufferDesc<'a> {
    /// The G-buffer pass type's two stages, each specialised sixteen times by
    /// [`AXES_CONSTANT`](crate::shader::AXES_CONSTANT). Each declares a push block of
    /// [`GEOMETRY_PUSH_BYTES`](crate::shader::GEOMETRY_PUSH_BYTES); the fragment stage's
    /// `outputs` are [`Target::G_BUFFER_MASK`] and its `inputs` zero.
    pub g_buffer: StagePair<'a>,
    /// The lighting, and with it the other two pass types. With `None` the geometry pass
    /// clears the lit target and draws the G-buffer over it, with no local read and no
    /// lighting draw, and the renderer makes the G-buffer's sixteen pipelines alone:
    /// `cull`'s frame, before `lighting` (`README.md`, "The geometry pass").
    pub lighting: Option<LightingShaders<'a>>,
    /// The lights a frame holds, at most [`LightRecord::MAX`](crate::LightRecord::MAX):
    /// the records of each region's light buffer. Zero where `lighting` is `None`. A
    /// capacity chosen at load (decision 5.14), which
    /// [`Pool::Lights`](crate::Pool::Lights) reports with what it turned away.
    pub lights: u32,
}

/// The stages of the lighting, and of the two pass types nothing binds at milestone 3.
#[derive(Clone, Copy, Debug)]
pub struct LightingShaders<'a> {
    /// The depth-only pass type's stages. The fragment stage is a part of the eight
    /// pipelines with `Pipeline::ALPHA_TESTED` alone; the other eight have no fragment
    /// stage. Its `outputs` and `inputs` are zero.
    pub depth_only: StagePair<'a>,
    /// The forward pass type's stages. The fragment stage declares a push block of
    /// [`FORWARD_PUSH_BYTES`](crate::shader::FORWARD_PUSH_BYTES); its `outputs` are
    /// [`Target::LIT_MASK`] and its `inputs` zero.
    pub forward: StagePair<'a>,
    /// The binning: a compute stage of workgroup `(BIN_GROUP, 1, 1)` and a push block of
    /// [`BIN_PUSH_BYTES`](crate::shader::BIN_PUSH_BYTES).
    pub bin: &'a CookedShader,
    /// The lighting's two stages: a vertex stage with no push block, and a fragment stage
    /// with one of [`LIGHTING_PUSH_BYTES`](crate::shader::LIGHTING_PUSH_BYTES), `outputs`
    /// of [`Target::LIT_MASK`] and `inputs` of [`Target::G_BUFFER_MASK`].
    pub lighting: StagePair<'a>,
}

/// What a frame's `declare` added for the G-buffer, by ids.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct GBufferFrame {
    /// The G-buffer's five transients, in [`Target::G_BUFFER`]'s order.
    pub targets: [ImageId; 5],
    /// The geometry pass. [`DeclaredFrame::triangles`](crate::DeclaredFrame::triangles) is
    /// this pass in such a frame, which has no triangle pass.
    pub geometry: PassId,
    /// The lighting's part, where the renderer has its stages.
    pub lighting: Option<LightingFrame>,
}

/// What a frame's `declare` added for the lighting, by ids.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct LightingFrame {
    /// The region's light buffer: the header, then the frame's records.
    pub lights: BufferId,
    /// The bin table.
    pub bins: BufferId,
    /// The binning's pass.
    pub bin: PassId,
}

/// What a provider's draws into the G-buffer reach and how they are recorded, collected
/// by [`RenderFeature::geometry`](crate::RenderFeature::geometry) before the renderer
/// declares the geometry pass. A provider cannot declare a pass of its own that writes the
/// G-buffer and have it lit: the targets would be stored between the two passes, which is
/// the frame the engine does not draw on Metal (decision 5.2).
pub struct GeometryDraws<'f> {
    /// The buffers the providers' draws use, beyond the renderer's own.
    buffers: Vec<BufferUse>,
    /// The heap slots the providers' draws sample, beyond the scene's textures.
    slots: Vec<HeapSlot>,
    /// The providers' recorders, in the order they were given.
    recorders: Vec<GeometryRecording<'f>>,
}

/// A provider's recorder, boxed: one allocation a frame for each.
type GeometryRecording<'f> = Box<dyn FnOnce(&mut GeometryRecorder<'_, '_>) + Send + 'f>;

impl<'f> GeometryDraws<'f> {
    /// No draw: what the renderer hands the first provider, and what a provider's test
    /// hands its own [`geometry`](crate::RenderFeature::geometry).
    #[must_use]
    pub fn new() -> Self {
        Self { buffers: Vec::new(), slots: Vec::new(), recorders: Vec::new() }
    }

    /// Declares a geometry pass of these draws alone into `frame`, under `label`: the six
    /// colour attachments, `view.target` and the five of `view.g_buffer`, each cleared,
    /// and `view.depth` cleared to one; the camera buffer, `view.camera`, with
    /// `BufferAccess::Read`, as the renderer's own pass names it; then the buffers and the
    /// slots the draws named. No scene's draw, no local read and no lighting. For a
    /// provider's test, on a declaration of its own with no renderer; the renderer's
    /// frame declares its geometry pass itself.
    ///
    /// So a provider's draws push the camera's address in this pass and in a renderer's
    /// frame alike, and the provider names the camera in neither ([`buffer`](Self::buffer)).
    ///
    /// # Panics
    ///
    /// Where `view.g_buffer` is `None`: the test made its view with
    /// [`FeatureView::with_g_buffer`].
    pub fn declare(self, frame: &mut FrameDecl<'f>, view: &FeatureView, label: &str) -> PassId {
        todo!()
    }

    /// Adds a buffer the provider's draws use to the geometry pass's declaration: `Read`
    /// for one a stage reaches by an address, `Index` and `Indirect` for a draw's. The
    /// buffer is the provider's own: one it imported into the same frame.
    ///
    /// A provider names only its own buffers. The camera buffer,
    /// [`FeatureView::camera`](crate::FeatureView::camera), is the pass's already, `Read`, in
    /// every frame of a renderer with a G-buffer and in
    /// [`declare`](Self::declare)'s pass: a draw pushes its address without naming it. A
    /// pass names a buffer once, so the camera named here, or any buffer named twice or
    /// one the renderer's pass names, fails the frame's compile
    /// (`crates/render-graph/README.md`).
    pub fn buffer(&mut self, buffer: BufferUse) {
        todo!()
    }

    /// Adds a heap slot the provider's draws sample to the geometry pass's `slots`. The
    /// slot is one of [`HeapLayout::caller`](crate::HeapLayout::caller)'s, which the
    /// client gave the provider and the provider keeps in `SampledRead` for the pass.
    pub fn slot(&mut self, slot: HeapSlot) {
        todo!()
    }

    /// Adds the provider's draws: `recorder` is called once, on the job that records the
    /// geometry pass, after the scene's draws and before the local read, in the order the
    /// providers were registered. It finds the push block as the draws before it left it
    /// and may leave it as it likes: it pushes every byte its own stages read, the
    /// camera's address among them, and relies on none it did not push. The renderer
    /// pushes its head only before a resident mesh's first draw, so a frame with no
    /// resident mesh, and [`declare`](Self::declare)'s pass, have pushed nothing.
    pub fn record(&mut self, recorder: impl FnOnce(&mut GeometryRecorder<'_, '_>) + Send + 'f) {
        todo!()
    }
}

impl Default for GeometryDraws<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for GeometryDraws<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeometryDraws").finish_non_exhaustive()
    }
}

/// The geometry pass, as a provider's recorder sees it: the calls that draw, and no other.
/// It has no local read, viewport or scissor: the pass has one local read, the renderer's,
/// and draws over its whole extent.
///
/// Every pipeline it binds is made with [`ColourTargets::of`]`(PassType::GBuffer, lit)`
/// and [`PassType::depth`], and its fragment stage writes all five targets through the
/// shader module the renderer's own stages use (`README.md`, "The G-buffer").
pub struct GeometryRecorder<'a, 'r> {
    /// The pass's recorder.
    recorder: &'a mut RenderRecorder<'r>,
}

impl GeometryRecorder<'_, '_> {
    /// As `RenderRecorder::bind_pipeline`.
    pub fn bind_pipeline(&mut self, pipeline: GraphicsPipelineHandle) {
        todo!()
    }

    /// As `RenderRecorder::bind_index_buffer`.
    pub fn bind_index_buffer(&mut self, buffer: BufferId, offset: u64) {
        todo!()
    }

    /// As `RenderRecorder::push_bytes`.
    pub fn push_bytes(&mut self, offset: u32, bytes: &[u8]) {
        todo!()
    }

    /// As `RenderRecorder::push_address`.
    pub fn push_address(&mut self, offset: u32, buffer: BufferId, byte_offset: u64) {
        todo!()
    }

    /// As `RenderRecorder::push_slot`.
    pub fn push_slot(&mut self, offset: u32, slot: HeapSlot) {
        todo!()
    }

    /// As `RenderRecorder::draw`.
    pub fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        todo!()
    }

    /// As `RenderRecorder::draw_indexed`.
    pub fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        todo!()
    }

    /// As `RenderRecorder::draw_indexed_indirect`.
    pub fn draw_indexed_indirect(
        &mut self,
        arguments: BufferId,
        offset: u64,
        count: u32,
        stride: u32,
    ) {
        todo!()
    }

    /// As `RenderRecorder::draw_indexed_indirect_count`, on a device that reports
    /// `Capabilities::indirect_count`. With it the recorder passes on every draw a render
    /// pass has; the renderer's own draws use none with a count on the device.
    pub fn draw_indexed_indirect_count(
        &mut self,
        arguments: BufferId,
        offset: u64,
        count: BufferId,
        count_offset: u64,
        max_count: u32,
        stride: u32,
    ) {
        todo!()
    }
}

impl std::fmt::Debug for GeometryRecorder<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeometryRecorder").finish_non_exhaustive()
    }
}

impl Renderer {
    /// A renderer with a GPU scene whose frame draws it through the cull into the
    /// G-buffer, and with `g_buffer.lighting` lights it there: [`Renderer::with_scene`]'s,
    /// the geometry pipelines, and with the lighting its pipelines, each region's light
    /// buffer and the bin table. Every pipeline is made here, at load (architecture
    /// section 12.5): the G-buffer's sixteen, and with the lighting the other 32, the
    /// lighting's one and the binning's one.
    ///
    /// # Errors
    ///
    /// What [`Renderer::with_scene`] returns. `ErrorKind::InvalidData`, naming the field,
    /// for a scene with no shaders or no cull's stages, for `lights` above
    /// [`LightRecord::MAX`](crate::LightRecord::MAX) or not zero with no lighting, and for
    /// a cooked stage that does not meet the interface. `ErrorKind::Unsupported` for a
    /// device that reports fewer than [`Target::COUNT`] colour attachments, and for a lit
    /// target's format, `Shaders::target`, that [`Target::lit_format`] refuses. What the
    /// device returns for a pipeline or a buffer. After an error nothing is left made.
    pub fn with_g_buffer(
        device: Arc<dyn Device>,
        desc: &RendererDesc<'_>,
        scene: &SceneDesc<'_>,
        g_buffer: &GBufferDesc<'_>,
    ) -> Result<Self> {
        todo!()
    }
}
