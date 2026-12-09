//! The view the cull reads and the cull's rule (architecture section 12.4; the milestone 3
//! plan, decisions 5.5 and 5.6): frustum, distance and level of detail for one instance,
//! stated once as a function of the host in the 32-bit arithmetic the shader transcribes,
//! with the bound on what that arithmetic can get wrong; and the counters the cull leaves,
//! with the overflow rule as functions of them.
//!
//! **Status: partly built.** `README.md`, "The cull" and "The cull's outputs", is the full
//! statement. The bodies of [`ViewData`] are built (`scene-impl`), since the latch writes
//! the view; the cull's rule and those of [`CullCounts`] are `todo!()`, `cull`'s.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: the cull's bodies are `todo!()`; `cull` removes this with the \
              module's last one"
)]

use lactose_math::render::RenderPosition;
use lactose_math::{Scalar, Vec3};
use lactose_rhi_api::{Extent, IndexedIndirectArgs};

use crate::camera::{CameraData, Orbit, Projection};
use crate::records::{InstancePlace, Pipeline, PipelineRange};

/// What the latch writes to a frame's camera buffer when the renderer has a scene: the
/// camera, and what the cull needs of the same latched view. Its first 80 bytes are
/// [`CameraData`]'s, so the triangle pass and every provider read the camera as before.
///
/// 208 bytes, little-endian: the camera (0); the eye as three `f32` (80); the
/// level-of-detail scale (92); six planes of four `f32` each, in the order left, right,
/// bottom, top, near, far (96); the range (192); and twelve reserved bytes written as zero
/// (196).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ViewData {
    /// The camera, as [`CameraData::orbit`] gives it.
    pub camera: CameraData,
    /// The eye, in metres from the centre of the camera's cell.
    pub eye: [f32; 3],
    /// `1 / tan(fov_y / 2)`: what a radius over a distance is multiplied by to give a
    /// projected size, the fraction of half the view's height the radius covers.
    pub lod_scale: f32,
    /// The frustum's planes, each `(n.x, n.y, n.z, d)` with `n` a unit normal pointing
    /// into the frustum and `d` such that a point `p`, in metres from the centre of the
    /// camera's cell, is on the inner side where `dot(n, p) + d >= 0`. In the order left,
    /// right, bottom, top, near, far.
    pub planes: [[f32; 4]; 6],
    /// The distance from the eye beyond which an instance's origin is not drawn, in
    /// metres, above zero and at most [`RANGE_MAX`](Self::RANGE_MAX).
    pub range: f32,
}

impl ViewData {
    /// The bytes of the view, and of the camera buffer of a renderer with a scene.
    pub const BYTES: u32 = 208;

    /// The longest range, at which no instance is culled by distance: a renderer's range
    /// until [`Renderer::set_range`](crate::Renderer::set_range) gives another. Finite,
    /// with a finite square, so that the cull's arithmetic meets no infinity.
    pub const RANGE_MAX: f32 = 1.0e18;

    /// The view of the orbit camera [`CameraData::orbit`] computes from the same
    /// arguments, with `range` clamped to [`RANGE_MAX`](Self::RANGE_MAX).
    ///
    /// - `camera` is [`CameraData::orbit`]'s value, bit for bit.
    /// - `eye` is that function's eye, `pivot.offset - forward * boom`.
    /// - `lod_scale` is its focal length, `1 / tan(fov_y / 2)`.
    /// - The side planes pass through the eye, with the normals, before each is made unit,
    ///   `forward + right * (focal / aspect)` for the left, `forward - right * (focal /
    ///   aspect)` for the right, `forward + up * focal` for the bottom and `forward - up *
    ///   focal` for the top. The near plane has normal `forward` and passes through `eye +
    ///   forward * near`; the far plane has normal `-forward` and passes through `eye +
    ///   forward * far`.
    ///
    /// Computed in `lactose_math`'s scalars and narrowed to 32-bit floats at the end, as
    /// the camera is. The planes are the view's own numbers, narrowed once: the cull is
    /// held to them, not to the matrix.
    #[must_use]
    pub fn orbit(
        pivot: RenderPosition,
        yaw: f32,
        pitch: f32,
        boom: f32,
        projection: Projection,
        extent: Extent,
        range: f32,
    ) -> Self {
        let orbit = Orbit::new(pivot, yaw, pitch, boom, projection, extent);
        let Orbit { forward, up, right, eye, focal, aspect, near, far } = orbit;
        // A plane through `point` with the inward normal `normal`, as `(n, d)`.
        let plane = |normal: Vec3, point: Vec3| {
            let [x, y, z] = normal.to_array();
            [x, y, z, -normal.dot(point)].map(Scalar::to_f32)
        };
        let across = right * (focal / aspect);
        let along = up * focal;
        let planes = [
            plane((forward + across).normalize(), eye),
            plane((forward - across).normalize(), eye),
            plane((forward + along).normalize(), eye),
            plane((forward - along).normalize(), eye),
            plane(forward, eye + forward * near),
            plane(-forward, eye + forward * far),
        ];
        Self {
            camera: orbit.camera(pivot.cell),
            eye: eye.to_array().map(Scalar::to_f32),
            lod_scale: focal.to_f32(),
            planes,
            range: range.min(Self::RANGE_MAX),
        }
    }

    /// The view's bytes, as the camera buffer holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 208] {
        let mut bytes = [0; 208];
        bytes[..80].copy_from_slice(&self.camera.to_bytes());
        let floats = self.eye.into_iter().chain([self.lod_scale]);
        let floats = floats.chain(self.planes.into_iter().flatten()).chain([self.range]);
        // The twelve reserved bytes stay zero.
        for (at, float) in floats.enumerate() {
            bytes[80 + 4 * at..84 + 4 * at].copy_from_slice(&float.to_le_bytes());
        }
        bytes
    }

    /// The cull's rule for one instance (stage one of architecture section 12.4): `None`
    /// where the instance is not drawn, or the index of the level of detail it is drawn
    /// at. `radius` is the instance's mesh's and `switches` are its levels' switches,
    /// finest first.
    ///
    /// In 32-bit floats, each operation rounded once, sums left to right:
    ///
    /// 1. A place without [`InstancePlace::LIVE`] is not drawn.
    /// 2. `c = place.centre(fraction, camera.cell)` and `r = radius * place.scale`.
    /// 3. `t = c - eye` and `d2 = t.x * t.x + t.y * t.y + t.z * t.z`. Where `d2 > range *
    ///    range` the instance is not drawn: the distance cull is of the origin, not of
    ///    the bound.
    /// 4. For each plane `(n, d)`, where `n.x * c.x + n.y * c.y + n.z * c.z + d < -r` the
    ///    instance is not drawn: its bounding sphere is wholly outside the plane.
    /// 5. `s = r * lod_scale`. The level is the first `i` with `s * s >= switches[i] *
    ///    switches[i] * d2`, which is the first whose switch is at most the projected size
    ///    `s / sqrt(d2)`; with none, the instance is not drawn.
    ///
    /// There is no division and no square root. Every product is finite, so there is no
    /// infinity or NaN, for an instance its cooked values allow (a radius at most
    /// [`Mesh::RADIUS_MAX`](crate::Mesh::RADIUS_MAX), a scale at most
    /// [`StaticInstance::SCALE_MAX`](crate::StaticInstance::SCALE_MAX) and a switch at most
    /// [`MeshLevel::SWITCH_MAX`](crate::MeshLevel::SWITCH_MAX), which `validate` holds) in
    /// a view of finite numbers whose eye is within `2^38` metres of its cell and whose
    /// `lod_scale` is below `2^31`, as a `fov_y` of `1e-9` radians or more gives: `s * s`
    /// is at most `2^122`, and `d2` is below `2^80` for any two cells, so `switches[i] *
    /// switches[i] * d2` is below `2^88` at that switch's bound, whatever the range and
    /// whichever steps a device runs. So a device whose compiler fuses or reorders the
    /// operations differs from this function by rounding alone, which
    /// [`margin`](Self::margin) bounds.
    ///
    /// That the instance's mesh is resident, and that an instance of a mesh with bones
    /// has been skinned, are the caller's to hold: the shader tests the place's `mesh` and
    /// `skin` before it reads a mesh record.
    #[must_use]
    pub fn cull(
        &self,
        place: &InstancePlace,
        fraction: f32,
        radius: f32,
        switches: &[f32],
    ) -> Option<u32> {
        todo!()
    }

    /// The margins of decision 5.5 for one instance, in metres, one for each boundary
    /// ([`CullMargin`]). Each is `64 * ulp(m)`, with `m` the largest
    /// magnitude among 64 and the coordinates of the instance's two positions relative to
    /// the camera's cell, and, for a plane, that plane's `d` and the scaled radius, or,
    /// for the distance, the eye's three coordinates. `ulp(m)` is the gap between `m` and
    /// the next 32-bit float above it. So a far plane's `d` widens its own margin alone.
    ///
    /// A reference that evaluates [`cull`](Self::cull)'s rule exactly, from the same
    /// stored values, may differ from a device's outcome only for an instance within a
    /// boundary's margin of it: a plane's signed distance within that plane's of `-r`,
    /// the origin's distance from the eye within the distance's of the range, or of a
    /// level's switch distance `r * lod_scale / switch` (`README.md`, "The margin").
    #[must_use]
    pub fn margin(&self, place: &InstancePlace, radius: f32) -> CullMargin {
        todo!()
    }
}

/// [`ViewData::margin`]'s margins for one instance, in metres, one for each boundary of
/// the cull's rule.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CullMargin {
    /// Each plane's, in [`ViewData::planes`]' order.
    pub planes: [f32; 6],
    /// The distance's: the range's boundary and every level's switch's.
    pub distance: f32,
}

/// The cull's counters, as a frame leaves them: what the cull's groups reserved, what
/// found no entry, and how many instances were drawn.
///
/// 144 bytes, little-endian `u32`s: the triangles reserved for each pipeline (0), the
/// triangles left unplaced for each pipeline (64), the entries asked for (128), the
/// instances drawn (132), and eight reserved bytes written as zero (136).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct CullCounts {
    /// For each pipeline, by [`Pipeline::index`], the triangles of every cluster that
    /// took an entry: where the next reservation in the pipeline's range would begin. It
    /// may exceed the range's capacity.
    pub reserved: [u32; Pipeline::COUNT],
    /// For each pipeline, the triangles of every surviving cluster that took no entry
    /// because the entry table was full. Zero while `entries` is within the table.
    pub unplaced: [u32; Pipeline::COUNT],
    /// The clusters of every instance drawn: the entries the frame asked for. It may
    /// exceed the table's capacity.
    pub entries: u32,
    /// The instances the cull's rule drew.
    pub instances: u32,
}

impl CullCounts {
    /// The bytes of the counters.
    pub const BYTES: u32 = 144;

    /// The bytes of the arguments buffer: the compaction's dispatch counts as three `u32`
    /// (0), four bytes of zero (12), then an `IndexedIndirectArgs` for each pipeline.
    pub const ARGUMENT_BYTES: u32 = 16 + 16 * IndexedIndirectArgs::BYTES;

    /// Where `pipeline`'s draw arguments begin in the arguments buffer.
    #[must_use]
    pub const fn draw_offset(pipeline: Pipeline) -> u32 {
        16 + pipeline.index() * IndexedIndirectArgs::BYTES
    }

    /// Reads the counters from the bytes a readback returned.
    #[must_use]
    pub fn from_bytes(bytes: &[u8; 144]) -> Self {
        todo!()
    }

    /// The entries written to a table of `capacity`: `min(entries, capacity)`. Every one
    /// of them was written by the frame the counters are of.
    #[must_use]
    pub fn placed(&self, capacity: u32) -> u32 {
        todo!()
    }

    /// The triangles `pipeline` draws from `range`: `min(reserved, range.capacity)`. Every
    /// index below three times this in the range was written by the frame the counters
    /// are of, and no index at or above three times the capacity was written at all.
    #[must_use]
    pub fn drawn(&self, pipeline: Pipeline, range: PipelineRange) -> u32 {
        todo!()
    }

    /// The triangles of `pipeline` that survived the cull and are not drawn: `reserved -
    /// drawn + unplaced`. With [`drawn`](Self::drawn) it sums to the triangles of the
    /// pipeline's surviving clusters, whatever overflowed (decision 5.6).
    #[must_use]
    pub fn dropped(&self, pipeline: Pipeline, range: PipelineRange) -> u32 {
        todo!()
    }

    /// The clusters that survived the cull and took no entry: `entries - placed`.
    #[must_use]
    pub fn clusters_dropped(&self, capacity: u32) -> u32 {
        todo!()
    }

    /// What the finish writes as `pipeline`'s draw: `3 * drawn` indices, one instance,
    /// `range.first_index`, a base vertex of zero and a first instance of zero.
    #[must_use]
    pub fn arguments(&self, pipeline: Pipeline, range: PipelineRange) -> IndexedIndirectArgs {
        todo!()
    }

    /// What the finish writes as the compaction's dispatch counts for a table of
    /// `capacity`: `(COMPACT_ROW, max(1, ceil(placed / COMPACT_ROW)), 1)`.
    #[must_use]
    pub fn compaction(&self, capacity: u32) -> [u32; 3] {
        todo!()
    }
}

/// The counters of the latest frame whose cull the host has read back, and what the
/// overflow rule made of them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct CullReport {
    /// Which frame the counters are of: the count of frames the renderer had submitted
    /// with a cull when this one was, this one included.
    pub frame: u64,
    /// The counters, as the frame's copy of them read.
    pub counts: CullCounts,
    /// For each pipeline, [`CullCounts::drawn`] against the renderer's range.
    pub drawn: [u32; Pipeline::COUNT],
    /// For each pipeline, [`CullCounts::dropped`] against the renderer's range.
    pub dropped: [u32; Pipeline::COUNT],
    /// [`CullCounts::clusters_dropped`] against the renderer's entry table.
    pub clusters_dropped: u32,
}
