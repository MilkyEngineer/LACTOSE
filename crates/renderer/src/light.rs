//! Lights (architecture section 12.5; the milestone 3 plan, decisions 5.2 and 5.8; D177):
//! what a frame is given, the records the device reads, the bins a light is sorted into in
//! camera-cell-relative space after the latch, and the standard model a surface is lit by.
//!
//! `README.md`, "Lights", "The bins" and "The standard model", is the full statement. Each
//! rule is a host function here, which the binning's and the lighting's stages transcribe
//! in `shaders/modules/lactose/light.slang`.

use core::f32::consts::PI;
use std::sync::Arc;

use lactose_core::{Error, ErrorKind, Result};
use lactose_math::render::RenderPosition;
use lactose_present_api::{Light, LightKind, RenderTransform};
use lactose_rhi_api::{
    BufferHandle, ComputePipelineHandle, Device, Extent, GraphicsPipelineHandle,
};

use crate::cull::ViewData;
use crate::frame::Renderer;
use crate::gbuffer::SurfaceSample;
use crate::records::Pipeline;
use crate::scene::PoolUse;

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
        let mut bytes = [0; 32];
        bytes[..4].copy_from_slice(&self.count.to_le_bytes());
        for (at, value) in self.ambient.iter().chain([&self.exposure]).enumerate() {
            bytes[8 + 4 * at..12 + 4 * at].copy_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    /// The texel the lighting stage writes for a lit radiance of `radiance`: each channel
    /// `x = min(exposure * max(radiance, 0), 1)`, through the sRGB transfer function
    /// (`12.92 * x` at or below 0.0031308, and `1.055 * x^(1 / 2.4) - 0.055` above), times
    /// 255 and rounded to nearest; and an alpha of 255. In the order red, green, blue,
    /// alpha, whichever of the two formats the lit target has.
    #[must_use]
    pub fn display(&self, radiance: [f32; 3]) -> [u8; 4] {
        let channel = |radiance: f32| {
            // `max` takes zero for a radiance that is not a number.
            let x = (self.exposure * radiance.max(0.0)).min(1.0);
            let encoded =
                if x <= 0.003_130_8 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
            (encoded * 255.0).round() as u8
        };
        let [r, g, b] = radiance.map(channel);
        [r, g, b, 255]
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
    ///   has a component that is not finite or a squared length of zero, for a spot
    ///   whose outer angle is not finite or is not above zero, and where the range's
    ///   square, or every channel of the colour, is zero as an `f32`.
    /// - `position` is the transform's. `range` is the light's, as the nearest `f32`; a
    ///   range above the largest `f32` as that.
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
        let PlacedLight { transform, light } = *light;
        let positive = |x: f64| x.is_finite() && x > 0.0;
        let (range, intensity) = (light.range.to_f64(), light.intensity.to_f64());
        let color = light.color.to_array().map(|c| c.to_f64());
        let rotation = transform.rotation.map(f64::from);
        let length = rotation.iter().map(|c| c * c).sum::<f64>();
        if !positive(range)
            || !positive(intensity)
            || color.iter().any(|c| !c.is_finite())
            || !color.iter().any(|&c| c > 0.0)
            || rotation.iter().any(|c| !c.is_finite())
            || length == 0.0
        {
            return None;
        }
        let largest = f64::from(f32::MAX);
        let colour = color.map(|c| (c.max(0.0) * intensity).min(largest) as f32);
        // The rule again after the casts: a record that lights nothing would still take a
        // slot of the capacity and of each bin it reaches.
        let range = range.min(largest) as f32;
        if range * range <= 0.0 || !colour.iter().any(|&c| c > 0.0) {
            return None;
        }
        let (cone_scale, cone_offset, direction) = match light.kind {
            LightKind::Point => (0.0, 1.0, [0.0, 0.0, -1.0]),
            LightKind::Spot => {
                let outer = light.outer_angle.to_f64();
                if !positive(outer) {
                    return None;
                }
                let outer = outer.min(f64::from(Self::CONE_MAX));
                // `max` and `min` take zero for an inner angle that is not a number.
                let inner = light.inner_angle.to_f64().max(0.0).min(outer);
                let scale = 1.0 / (inner.cos() - outer.cos()).max(1e-4);
                let axis = turned(rotation, [0.0, 0.0, -1.0]);
                let norm = axis.iter().map(|c| c * c).sum::<f64>().sqrt();
                (scale as f32, (-outer.cos() * scale) as f32, axis.map(|c| (c / norm) as f32))
            }
        };
        Some(Self {
            position: transform.position,
            range,
            cone_scale,
            colour,
            cone_offset,
            direction,
        })
    }

    /// The record's bytes, as the light buffer holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 64] {
        let mut bytes = [0; 64];
        let words = self.position.cell.map(i32::to_le_bytes).into_iter().chain(
            [
                self.position.offset[0],
                self.position.offset[1],
                self.position.offset[2],
                self.range,
                self.cone_scale,
                self.colour[0],
                self.colour[1],
                self.colour[2],
                self.cone_offset,
                self.direction[0],
                self.direction[1],
                self.direction[2],
            ]
            .map(f32::to_le_bytes),
        );
        for (at, word) in words.enumerate() {
            bytes[4 * at..4 * at + 4].copy_from_slice(&word);
        }
        bytes
    }

    /// Where the light is, in metres from the centre of the cell `cell`: the cells'
    /// difference as integers, as `f32`, times the cell size, plus the offset
    /// (`RenderPosition::relative_to`). What a shader computes with the camera's cell, so
    /// that a light is exact however far the camera's cell is from the world's origin.
    #[must_use]
    pub fn relative(&self, cell: [i32; 3]) -> [f32; 3] {
        self.position.relative_to(cell)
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
        let m = &view.camera.clip_from_cell;
        let row = |r: usize| [m[r], m[4 + r], m[8 + r]];
        let (r0, r1, r3) = (row(0), row(1), row(3));
        let at = self.relative(view.camera.cell);
        let c: [f32; 3] = core::array::from_fn(|axis| at[axis] - view.eye[axis]);
        let (a, b, w, r) = (dot(r0, c), dot(r1, c), dot(r3, c), self.range);
        let rr = r * r;
        let [x, y, s] = LightBin::place(bin).map(|n| n as f32);
        let (xl, xr) = (x / 16.0 - 1.0, (x + 1.0) / 16.0 - 1.0);
        let (yt, yb) = (1.0 - y / 9.0, 1.0 - (y + 1.0) / 9.0);
        let (x2, y2) = (dot(r0, r0), dot(r1, r1));
        let out = |e: f32, outside: bool, bound: f32, length: f32| {
            outside && e * e > rr * (length + bound * bound)
        };
        let e = a - xl * w;
        if out(e, e < 0.0, xl, x2) {
            return false;
        }
        let e = a - xr * w;
        if out(e, e > 0.0, xr, x2) {
            return false;
        }
        let e = b - yt * w;
        if out(e, e > 0.0, yt, y2) {
            return false;
        }
        let e = b - yb * w;
        if out(e, e < 0.0, yb, y2) {
            return false;
        }
        let [near, far] = LightBin::depths(s as u32);
        !(w + r < near || w - r > far)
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

    /// The distance slice `s` begins at, for `s` from 1 to 23: `2^(s / 2 - 3) * (1 + 0.5 *
    /// (s % 2))`, each exact.
    fn begins(s: u32) -> f32 {
        let power = (s / 2) as i32 - 3;
        2f32.powi(power) * if s % 2 == 1 { 1.5 } else { 1.0 }
    }

    /// The depths `[near, far]` a slice spans, along the view's forward axis, in metres:
    /// `[0, 0.1875]` for slice 0, `[384, f32::MAX]` for slice 23, and for a slice `s`
    /// between, `near = 2^(s / 2 - 3) * (1 + 0.5 * (s % 2))` with `/` the integers', and
    /// `far` the `near` of the slice after. Each is exact.
    #[must_use]
    pub fn depths(slice: u32) -> [f32; 2] {
        match slice {
            0 => [0.0, Self::NEAREST],
            s if s >= Self::SLICES - 1 => [Self::begins(Self::SLICES - 1), f32::MAX],
            s => [Self::begins(s), Self::begins(s + 1)],
        }
    }

    /// The bin the lighting stage reads for a pixel of a target of `extent` whose
    /// G-buffer holds `distance`: column `(2 * pixel[0] + 1) * 16 / extent.width`, row
    /// `(2 * pixel[1] + 1) * 9 / extent.height`, each in integers, and
    /// [`slice`](Self::slice)`(distance)`. The pixel's centre is inside the column's and
    /// the row's bounds exactly, whatever the extent.
    #[must_use]
    pub fn of(extent: Extent, pixel: [u32; 2], distance: f32) -> u32 {
        let column = (2 * u64::from(pixel[0]) + 1) * 16 / u64::from(extent.width);
        let row = (2 * u64::from(pixel[1]) + 1) * 9 / u64::from(extent.height);
        // Below 32 and 18 for a pixel inside the extent.
        Self::index(column as u32, row as u32, Self::slice(distance))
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
        let n = self.normal;
        let v = normalize(core::array::from_fn(|axis| view.eye[axis] - point[axis]));
        let nv = dot(n, v).max(1e-4);
        let al = self.roughness.max(Self::ROUGHNESS_MIN);
        let al = al * al;
        let al2 = al * al;
        let cd = self.base_colour.map(|c| c * (1.0 - self.metallic));
        let f0 = self.base_colour.map(|c| 0.04 * (1.0 - self.metallic) + c * self.metallic);
        let mut sum = [0.0_f32; 3];
        for record in lights {
            let at = record.relative(view.camera.cell);
            let t: [f32; 3] = core::array::from_fn(|axis| at[axis] - point[axis]);
            let d2 = dot(t, t);
            let range2 = record.range * record.range;
            if d2 >= range2 {
                continue;
            }
            let length = d2.sqrt();
            let l = t.map(|c| c / length);
            let nl = dot(n, l);
            if nl <= 0.0 {
                continue;
            }
            let h = normalize(core::array::from_fn(|axis| l[axis] + v[axis]));
            let nh = dot(n, h).clamp(0.0, 1.0);
            let vh = dot(v, h).clamp(0.0, 1.0);
            let k = nh * nh * (al2 - 1.0) + 1.0;
            let d = al2 / (PI * k * k);
            let visibility = 0.5 / (nl * (nv * (1.0 - al) + al) + nv * (nl * (1.0 - al) + al));
            let grazing = (1.0 - vh).powi(5);
            let ratio = d2 / range2;
            let window = (1.0 - ratio * ratio).clamp(0.0, 1.0);
            let window = window * window;
            let toward = -dot(record.direction, l);
            let cone = (toward * record.cone_scale + record.cone_offset).clamp(0.0, 1.0);
            let cone = cone * cone;
            let falloff = window * cone * nl / d2.max(1e-4);
            for axis in 0..3 {
                let fresnel = f0[axis] + (1.0 - f0[axis]) * grazing;
                let reflected = cd[axis] / PI + d * visibility * fresnel;
                sum[axis] += reflected * record.colour[axis] * falloff;
            }
        }
        core::array::from_fn(|axis| {
            let ambient = header.ambient[axis] * self.base_colour[axis] * self.occlusion;
            self.emissive[axis] + ambient + sum[axis]
        })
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
        let open = self.open_region();
        let device = Arc::clone(self.device());
        let Some(lighting) = &mut self.lighting else {
            return Err(Error::new(ErrorKind::Unsupported, "a renderer with no lighting"));
        };
        if set.ambient.iter().any(|c| !c.is_finite() || *c < 0.0) {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "`LightSet::ambient`: each channel finite and zero or more",
            ));
        }
        if !set.exposure.is_finite() || set.exposure <= 0.0 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "`LightSet::exposure`: finite and above zero",
            ));
        }
        let given = u32::try_from(set.lights.len()).unwrap_or(u32::MAX);
        let Some(open) = open else {
            return Ok(LightStats { given, lit: 0, unlit: 0, dropped: given });
        };
        let mut stats = LightStats { given, lit: 0, unlit: 0, dropped: 0 };
        let mut records = Vec::with_capacity(set.lights.len().min(lighting.capacity as usize));
        for light in set.lights {
            match LightRecord::of(light) {
                None => stats.unlit += 1,
                Some(_) if stats.lit == lighting.capacity => stats.dropped += 1,
                Some(record) => {
                    records.push(record);
                    stats.lit += 1;
                }
            }
        }
        let header = LightHeader { count: stats.lit, ambient: set.ambient, exposure: set.exposure };
        lighting.write(&*device, open, &header, &records)?;
        lighting.given = Some(stats.lit);
        lighting.pool.refused += u64::from(stats.dropped);
        Ok(stats)
    }
}

/// The dot product of two vectors, in the order a shader's `dot` is written.
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `v` over its length.
fn normalize(v: [f32; 3]) -> [f32; 3] {
    let length = dot(v, v).sqrt();
    v.map(|c| c / length)
}

/// `v` turned by the quaternion `q`, `(x, y, z, w)`, of any length above zero: `q v q*`,
/// which is the turn of the unit quaternion times the squared length.
fn turned(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let [x, y, z, w] = q;
    let u = [x, y, z];
    let uv = u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let uu = u[0] * u[0] + u[1] * u[1] + u[2] * u[2];
    let cross = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    core::array::from_fn(|axis| (w * w - uu) * v[axis] + 2.0 * uv * u[axis] + 2.0 * w * cross[axis])
}

/// What a renderer made with the lighting holds of it, beside the G-buffer's: the two pass
/// types nothing binds, the lighting's and the binning's pipelines, each region's light
/// buffer, the bin table, and the lights' pool.
#[derive(Debug)]
pub(crate) struct LightingObjects {
    /// The depth-only pass type's pipelines, by `Pipeline::index`.
    pub(crate) depth_only: [GraphicsPipelineHandle; Pipeline::COUNT],
    /// The forward pass type's pipelines, by `Pipeline::index`.
    pub(crate) forward: [GraphicsPipelineHandle; Pipeline::COUNT],
    /// The lighting's pipeline.
    pub(crate) lighting: GraphicsPipelineHandle,
    /// The binning's pipeline.
    pub(crate) bin: ComputePipelineHandle,
    /// Each region's light buffer, by region.
    pub(crate) buffers: Vec<BufferHandle>,
    /// The bin table.
    pub(crate) bins: BufferHandle,
    /// `GBufferDesc::lights`.
    pub(crate) capacity: u32,
    /// The records of the set the open region was last given, where it was given one.
    pub(crate) given: Option<u32>,
    /// `Pool::Lights`.
    pub(crate) pool: PoolUse,
}

impl LightingObjects {
    /// Writes `header` and `records` to the start of region `region`'s light buffer and
    /// flushes them.
    pub(crate) fn write(
        &self,
        device: &dyn Device,
        region: u32,
        header: &LightHeader,
        records: &[LightRecord],
    ) -> Result<()> {
        let buffer = self.buffers[region as usize];
        let len =
            u64::from(LightHeader::BYTES) + records.len() as u64 * u64::from(LightRecord::BYTES);
        device.write_buffer(buffer, 0, len, &mut |bytes| {
            let (head, rest) = bytes.split_at_mut(LightHeader::BYTES as usize);
            head.copy_from_slice(&header.to_bytes());
            let (chunks, _) = rest.as_chunks_mut::<{ LightRecord::BYTES as usize }>();
            for (out, record) in chunks.iter_mut().zip(records) {
                *out = record.to_bytes();
            }
        })?;
        device.flush_buffer(buffer, 0, len)
    }

    /// What `prepare` does for the lights of region `region`, which it sealed: writes
    /// [`LightSet::NONE`]'s header where the region was given no set, and makes the set's
    /// records the pool's `used`.
    pub(crate) fn seal(&mut self, device: &dyn Device, region: u32) -> Result<()> {
        let lit = match self.given.take() {
            Some(lit) => lit,
            None => {
                let LightSet { ambient, exposure, .. } = LightSet::NONE;
                self.write(device, region, &LightHeader { count: 0, ambient, exposure }, &[])?;
                0
            }
        };
        self.pool.used = u64::from(lit);
        self.pool.peak = self.pool.peak.max(self.pool.used);
        Ok(())
    }
}
