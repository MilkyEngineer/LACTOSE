//! Lights (architecture section 12.5; the milestone 3 plan, decisions 5.2 and 5.8; D177):
//! what a frame is given, the records the device reads, the bins a light is sorted into in
//! camera-cell-relative space after the latch, and the standard model a surface is lit by.
//!
//! **Status: facade.** `README.md`, "Lights", "The bins" and "The standard model", is the
//! full statement. The records' sizes, the grid's numbers and a distance's slice are
//! built, since a shader and a buffer are sized by them; every other rule is a host
//! function with a `todo!()` body, which `lighting` writes and its shaders transcribe.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: the bodies are `todo!()`; `lighting` removes this with the module's \
              last one"
)]

use lactose_core::Result;
use lactose_math::render::RenderPosition;
use lactose_present_api::{Light, RenderTransform};
use lactose_rhi_api::Extent;

use crate::cull::ViewData;
use crate::frame::Renderer;
use crate::gbuffer::SurfaceSample;

/// A light and where its entity is drawn this frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PlacedLight {
    /// The entity's placement at the fraction the frame is declared at: what the caller
    /// interpolated from the snapshot's two transforms, as an instance's is. A light has
    /// no slot and the renderer interpolates nothing for it.
    pub transform: RenderTransform,
    /// The light, as the snapshot holds it.
    pub light: Light,
}

/// The lights of one frame, and the two numbers of the frame's lighting that are not a
/// light's.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LightSet<'a> {
    /// The lights. The renderer writes their records in this order and adds no order of
    /// its own: which light a full frame or a full bin leaves out is decided by it, so the
    /// caller hands them in ascending `StableKey` order.
    pub lights: &'a [PlacedLight],
    /// The ambient radiance, linear, each channel zero or more: what a surface reflects by
    /// its base colour and its occlusion whatever its normal. Milestone 3 has no sky and
    /// no probe.
    pub ambient: [f32; 3],
    /// What the lit radiance is multiplied by before it is encoded for the display, above
    /// zero.
    pub exposure: f32,
}

impl LightSet<'static> {
    /// What a frame given no set is lit by: no light, no ambient radiance and an exposure
    /// of one.
    pub const NONE: Self = Self { lights: &[], ambient: [0.0; 3], exposure: 1.0 };
}

/// What [`Renderer::lights`] did with a set.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct LightStats {
    /// The set's lights.
    pub given: u32,
    /// The records written: the frame's lights.
    pub lit: u32,
    /// The lights that light nothing and have no record ([`LightRecord::of`] gave `None`).
    pub unlit: u32,
    /// The lights left out because the frame's records were full, or because no region
    /// was open: the last of the set, in its order. Both causes are in this one count,
    /// and the caller knows which, since [`Renderer::open`] told it whether a region is
    /// open. The renderer's own counts, [`Pool::Lights`](crate::Pool::Lights)' `refused`
    /// and [`SceneStats::lights_dropped`](crate::SceneStats::lights_dropped), have the
    /// first cause alone.
    pub dropped: u32,
}

/// The head of a region's light buffer: what the binning and the lighting stage read
/// before the records.
///
/// 32 bytes, little-endian: the count of records as a `u32` (0), four bytes of zero (4),
/// the ambient radiance as three `f32` (8), the exposure as an `f32` (20), and eight bytes
/// of zero (24). The records follow at byte 32.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LightHeader {
    /// The records that follow.
    pub count: u32,
    /// [`LightSet::ambient`].
    pub ambient: [f32; 3],
    /// [`LightSet::exposure`].
    pub exposure: f32,
}

impl LightHeader {
    /// The bytes of the header.
    pub const BYTES: u32 = 32;

    /// The header's bytes, as the light buffer holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 32] {
        todo!()
    }

    /// The texel the lighting stage writes for a lit radiance of `radiance`: each channel
    /// `x = min(exposure * max(radiance, 0), 1)`, through the sRGB transfer function
    /// (`12.92 * x` at or below 0.0031308, and `1.055 * x^(1 / 2.4) - 0.055` above), times
    /// 255 and rounded to nearest; and an alpha of 255. In the order red, green, blue,
    /// alpha, whichever of the two formats the lit target has.
    #[must_use]
    pub fn display(&self, radiance: [f32; 3]) -> [u8; 4] {
        todo!()
    }
}

/// One light, as the device reads it.
///
/// 64 bytes, little-endian: the position's cell as three `i32` (0) and offset as three
/// `f32` (12), the range (24), the cone's scale (28), the colour as three `f32` (32), the
/// cone's offset (44), the direction as three `f32` (48), and four bytes of zero (60).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LightRecord {
    /// Where the light is.
    pub position: RenderPosition,
    /// The distance in metres at and beyond which the light adds nothing, above zero.
    pub range: f32,
    /// What the cosine of the angle from the light's axis is multiplied by: zero for a
    /// point light.
    pub cone_scale: f32,
    /// The light's colour times its intensity: linear, in candela, each channel zero or
    /// more and one at least above zero.
    pub colour: [f32; 3],
    /// What is added to the scaled cosine: one for a point light.
    pub cone_offset: f32,
    /// The unit axis a spot shines along, in the world's axes: the entity's local `-Z`,
    /// turned by its rotation. `(0, 0, -1)` for a point light.
    pub direction: [f32; 3],
}

impl LightRecord {
    /// The bytes of a record.
    pub const BYTES: u32 = 64;
    /// The most lights a frame holds: the bound on `GBufferDesc::lights`. Four times the
    /// 256 the plan's decision 5.2 records a frame under.
    pub const MAX: u32 = 1024;
    /// The largest half-angle a spot's cone has, in radians: a hundredth below a quarter
    /// turn.
    pub const CONE_MAX: f32 = 1.560_796_3;

    /// The record of a placed light, or `None` for one that lights nothing.
    ///
    /// - `None` where the range or the intensity is not finite or is not above zero,
    ///   where a colour channel is not finite or none is above zero, where the rotation
    ///   has a component that is not finite or a squared length of zero, and for a spot
    ///   whose outer angle is not finite or is not above zero.
    /// - `position` is the transform's. `range` is the light's, as the nearest `f32`.
    /// - `colour` is each channel of `color`, a channel below zero as zero, times
    ///   `intensity`, as the nearest `f32`; a product above the largest `f32` as that.
    /// - A point light has a `cone_scale` of zero, a `cone_offset` of one and a
    ///   `direction` of `(0, 0, -1)`.
    /// - A spot has the `direction` `(0, 0, -1)` turned by the rotation and made unit.
    ///   With `o` the outer angle clamped to at most [`CONE_MAX`](Self::CONE_MAX) and `i`
    ///   the inner angle clamped to zero at least and `o` at most: `cone_scale = 1 /
    ///   max(cos(i) - cos(o), 1e-4)` and `cone_offset = -cos(o) * cone_scale`.
    ///
    /// The cosines are the host's, and nothing compares them with a device's: a device
    /// and a reference both read the record.
    #[must_use]
    pub fn of(light: &PlacedLight) -> Option<Self> {
        todo!()
    }

    /// The record's bytes, as the light buffer holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 64] {
        todo!()
    }

    /// Where the light is, in metres from the centre of the cell `cell`: the cells'
    /// difference as integers, as `f32`, times the cell size, plus the offset
    /// (`RenderPosition::relative_to`). What a shader computes with the camera's cell, so
    /// that a light is exact however far the camera's cell is from the world's origin.
    #[must_use]
    pub fn relative(&self, cell: [i32; 3]) -> [f32; 3] {
        todo!()
    }

    /// The binning's rule: whether the light is listed in bin `bin` of `view`. In 32-bit
    /// floats, each operation rounded once.
    ///
    /// With `r0`, `r1` and `r3` rows 0, 1 and 3 of `view.camera.clip_from_cell` over its
    /// first three columns (of a camera `CameraData::orbit` made, `r3` is the unit forward
    /// axis and the three are at right angles), `c = self.relative(view.camera.cell) -
    /// view.eye`, `a = dot(r0,
    /// c)`, `b = dot(r1, c)`, `w = dot(r3, c)`, `r = self.range`, and the bin's column
    /// `x`, row `y` and slice `s` ([`LightBin::place`]):
    ///
    /// 1. The left bound is `xl = x / 16 - 1` and the right `xr = (x + 1) / 16 - 1`. With
    ///    `e = a - xl * w`, the light is out where `e < 0` and `e * e > r * r * (dot(r0,
    ///    r0) + xl * xl)`. With `e = a - xr * w`, it is out where `e > 0` and `e * e > r *
    ///    r * (dot(r0, r0) + xr * xr)`.
    /// 2. The top bound is `yt = 1 - y / 9` and the bottom `yb = 1 - (y + 1) / 9`. With
    ///    `e = b - yt * w`, the light is out where `e > 0` and `e * e > r * r * (dot(r1,
    ///    r1) + yt * yt)`. With `e = b - yb * w`, it is out where `e < 0` and `e * e > r *
    ///    r * (dot(r1, r1) + yb * yb)`.
    /// 3. With `[near, far]` the slice's depths ([`LightBin::depths`]), the light is out
    ///    where `w + r < near` or `w - r > far`.
    ///
    /// It is listed where no step puts it out. Each test is of the light's sphere against
    /// one plane of the bin, so a light may be listed in a bin it does not reach, never
    /// the reverse but by rounding: there is no division by a computed value and no square
    /// root. `README.md`, "The bins", bounds what the rounding can change in the image.
    #[must_use]
    pub fn bins(&self, view: &ViewData, bin: u32) -> bool {
        todo!()
    }
}

/// One bin of the bin table: the lights that reach one cell of a grid fixed to the view.
///
/// The grid is [`COLUMNS`](Self::COLUMNS) by [`ROWS`](Self::ROWS) across the target and
/// [`SLICES`](Self::SLICES) deep, whatever the target's extent. 128 bytes, little-endian
/// `u32`s: the count (0), then the lists (4).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct LightBin {
    /// How many of the frame's lights the binning's rule lists in the bin. It may exceed
    /// [`LIGHTS`](Self::LIGHTS): that many and no more are in `lights`.
    pub count: u32,
    /// The first [`LIGHTS`](Self::LIGHTS) of them, as indices of the frame's records,
    /// ascending. The words from `min(count, LIGHTS)` on are undefined.
    pub lights: [u32; 31],
}

impl LightBin {
    /// The grid's columns, left to right.
    pub const COLUMNS: u32 = 32;
    /// The grid's rows, top to bottom.
    pub const ROWS: u32 = 18;
    /// The grid's slices, near to far.
    pub const SLICES: u32 = 24;
    /// The bins of the table.
    pub const COUNT: u32 = Self::COLUMNS * Self::ROWS * Self::SLICES;
    /// The lights a bin lists.
    pub const LIGHTS: u32 = 31;
    /// The bytes of a bin.
    pub const BYTES: u32 = 4 * (1 + Self::LIGHTS);
    /// The bytes of the bin table.
    pub const TABLE_BYTES: u64 = Self::COUNT as u64 * Self::BYTES as u64;
    /// The distance at which slice one begins, in metres. A slice begins at each power of
    /// two and at one and a half times each from there on, and the last has no far bound.
    pub const NEAREST: f32 = 0.1875;

    /// The index of the bin at `column`, `row` and `slice`: `(slice * ROWS + row) *
    /// COLUMNS + column`.
    #[must_use]
    pub const fn index(column: u32, row: u32, slice: u32) -> u32 {
        (slice * Self::ROWS + row) * Self::COLUMNS + column
    }

    /// The column, row and slice of bin `bin`, the reverse of [`index`](Self::index).
    #[must_use]
    pub const fn place(bin: u32) -> [u32; 3] {
        [bin % Self::COLUMNS, bin / Self::COLUMNS % Self::ROWS, bin / (Self::COLUMNS * Self::ROWS)]
    }

    /// The slice a distance is in: `min(max(bits >> 22, 248) - 248, 23)`, with `bits` the
    /// distance's 32 bits as an unsigned integer. The `max` comes before the subtraction,
    /// so nothing goes below zero: `bits >> 22` is under 248 for every distance below
    /// 0.125 m, where the client's near plane, 0.1 m, is, and a stage that subtracted
    /// first would wrap them to the last slice. For every value whose sign bit is clear
    /// the rule is the same with `bits >> 22` as a signed integer.
    ///
    /// So slice 0 is every distance below [`NEAREST`](Self::NEAREST), slice 1 runs from
    /// there to 0.25 m, slice 2 to 0.375 m, and slice 23 is every distance from 384 m. No
    /// logarithm and no rounding: a host and a device agree on every distance above zero,
    /// which is every distance a surface writes. The zero a clear writes, whose sign bit
    /// is clear, is slice 0, and the lighting reads no bin for it. A value with its sign
    /// bit set, negative zero among them, is no surface's, and neither is one that is not
    /// a number. Here each of those has the last slice; a stage that shifts a signed
    /// integer gives slice 0 to the ones with the sign bit set; and no caller relies on
    /// either.
    #[must_use]
    pub const fn slice(distance: f32) -> u32 {
        let from_nearest = (distance.to_bits() >> 22).saturating_sub(248);
        if from_nearest < Self::SLICES - 1 { from_nearest } else { Self::SLICES - 1 }
    }

    /// The depths `[near, far]` a slice spans, along the view's forward axis, in metres:
    /// `[0, 0.1875]` for slice 0, `[384, f32::MAX]` for slice 23, and for a slice `s`
    /// between, `near = 2^(s / 2 - 3) * (1 + 0.5 * (s % 2))` with `/` the integers', and
    /// `far` the `near` of the slice after. Each is exact.
    #[must_use]
    pub fn depths(slice: u32) -> [f32; 2] {
        todo!()
    }

    /// The bin the lighting stage reads for a pixel of a target of `extent` whose
    /// G-buffer holds `distance`: column `(2 * pixel[0] + 1) * 16 / extent.width`, row
    /// `(2 * pixel[1] + 1) * 9 / extent.height`, each in integers, and
    /// [`slice`](Self::slice)`(distance)`. The pixel's centre is inside the column's and
    /// the row's bounds exactly, whatever the extent.
    #[must_use]
    pub fn of(extent: Extent, pixel: [u32; 2], distance: f32) -> u32 {
        todo!()
    }
}

impl SurfaceSample {
    /// The least perceptual roughness the standard model evaluates: a rougher or equal
    /// surface is shaded at its own.
    pub const ROUGHNESS_MIN: f32 = 0.045;

    /// The standard model: the radiance a surface at `point` sends to the eye of `view`,
    /// under `header`'s ambient radiance and every record of `lights`. `point` is in
    /// metres from the centre of the camera's cell. Before exposure: [`LightHeader::display`]
    /// makes the texel.
    ///
    /// In 32-bit floats, sums in the records' order:
    ///
    /// - `n` is the normal, `v = normalize(view.eye - point)`, `nv = max(dot(n, v),
    ///   1e-4)`, `al = max(roughness, ROUGHNESS_MIN)^2`, `cd = base_colour * (1 -
    ///   metallic)`, and `f0 = 0.04 * (1 - metallic) + base_colour * metallic`.
    /// - For each record, `t = record.relative(view.camera.cell) - point` and `d2 = dot(t,
    ///   t)`. A record with `d2 >= range * range` adds nothing. `l = t / sqrt(d2)` and `nl
    ///   = dot(n, l)`; a record with `nl <= 0` adds nothing.
    /// - `h = normalize(l + v)`, `nh = saturate(dot(n, h))`, `vh = saturate(dot(v, h))`.
    /// - `D = al^2 / (pi * (nh^2 * (al^2 - 1) + 1)^2)`, `V = 0.5 / (nl * (nv * (1 - al) +
    ///   al) + nv * (nl * (1 - al) + al))`, `F = f0 + (1 - f0) * (1 - vh)^5`.
    /// - The window is `w = saturate(1 - (d2 / range^2)^2)^2`, which is zero at the range
    ///   with a slope of zero. The cone is `c = saturate(dot(direction, -l) * cone_scale +
    ///   cone_offset)^2`.
    /// - The record adds `(cd / pi + D * V * F) * colour * (w * c * nl / max(d2, 1e-4))`.
    ///
    /// The result is `emissive + header.ambient * base_colour * occlusion` plus that sum.
    /// `alpha` is not read. A `model` other than [`STANDARD`](Self::STANDARD) is shaded as
    /// it. The bins are not read: the lighting stage sums a pixel's bin in the same order,
    /// and a light the bin does not list adds nothing here but by rounding (`README.md`,
    /// "The bins"), so a reference sums every record.
    #[must_use]
    pub fn lit(
        &self,
        point: [f32; 3],
        view: &ViewData,
        header: &LightHeader,
        lights: &[LightRecord],
    ) -> [f32; 3] {
        todo!()
    }
}

/// How far a channel of the lit image may be from the reference's, in 255ths, at a pixel
/// the reference is compared at: one for the rounding of the texel, and one for what the
/// device's rasteriser, its interpolation and its `pow` and `sqrt` round another way
/// before it (`README.md`, "The lit image's reference").
pub const LIT_TOLERANCE: u8 = 2;

impl Renderer {
    /// Hands over the lights the frame is lit by: their records, written in the set's
    /// order after a [`LightHeader`] into the open region's light buffer. Called between
    /// [`open`](Self::open) and [`prepare`](Self::prepare), on the render side's job; the
    /// last set a frame is given is the one it is lit by, whole, and a frame given none is
    /// lit by [`LightSet::NONE`]. Nothing is kept from one frame to the next: the caller
    /// gives every frame its lights, from the snapshot it draws.
    ///
    /// A light that lights nothing has no record and is counted in `unlit`. Lights beyond
    /// the frame's capacity (`GBufferDesc::lights`) are left out, the last of the set
    /// first, and counted in `dropped`; with no region open every light is. The `dropped`
    /// of a call made with a region open, which is what the capacity left out, is added
    /// to [`Pool::Lights`](crate::Pool::Lights)' `refused` and to
    /// [`SceneStats::lights_dropped`](crate::SceneStats::lights_dropped), which are equal
    /// at every moment. A call made with no region open adds to neither, since no
    /// capacity turned its lights away, and neither does a call that returns an error.
    /// The pool's `used` is the records of the set the last prepared frame is lit by.
    ///
    /// # Errors
    ///
    /// `ErrorKind::Unsupported` on a renderer with no lighting. `ErrorKind::InvalidData`,
    /// naming the field, for an ambient channel that is not finite or is below zero and
    /// for an exposure that is not finite or is not above zero; the frame then keeps the
    /// set it had.
    pub fn lights(&mut self, set: &LightSet<'_>) -> Result<LightStats> {
        todo!()
    }
}
