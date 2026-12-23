//! The latched orbit camera (architecture section 5.3, D48): the one buffer a frame's
//! shaders read that is written after every pass is recorded, from the snapshot's pivot,
//! the newest yaw and pitch and the boom length (`README.md`, "The camera and the latch").

use lactose_input_host::LatestSample;
use lactose_math::render::RenderPosition;
use lactose_math::{Scalar, Vec3};
use lactose_rhi_api::Extent;

/// A perspective projection, without its aspect ratio, which is the target's.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Projection {
    /// The vertical field of view in radians, between zero and pi.
    pub fov_y: f32,
    /// The distance of the near plane in metres, above zero. It maps to depth zero.
    pub near: f32,
    /// The distance of the far plane in metres, above `near`. It maps to depth one.
    pub far: f32,
}

/// What [`Renderer::latch`](crate::Renderer::latch) is given. It carries no extent: the
/// aspect ratio is that of the frame's one extent, the `FrameView::extent` the frame was
/// declared with.
#[derive(Clone, Copy, Debug)]
pub struct CameraLatch<'a> {
    /// The point the camera orbits: the camera rig's pivot from the presentation
    /// snapshot, interpolated to the frame's time by the presentation schedule.
    pub pivot: RenderPosition,
    /// Where the newest input is published. The latch reads it once, inside the call,
    /// and takes the yaw and the pitch of what it read.
    pub input: &'a LatestSample,
    /// The distance from the pivot back to the eye in metres, zero or more: the boom
    /// length the caller's collision found for the sample `input` holds. The latch does
    /// not check it again: the recheck at the latch (architecture section 5.3) is the
    /// caller's, made before this call.
    pub boom: f32,
    /// The projection.
    pub projection: Projection,
}

/// The camera buffer's contents: what a vertex shader of the frame reads through the
/// camera's address.
///
/// 80 bytes, little-endian: `clip_from_cell` as sixteen `f32` in column-major order (0),
/// the cell as three `i32` (64), and four reserved bytes written as zero (76).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CameraData {
    /// The matrix that takes a position in metres from the centre of [`cell`](Self::cell)
    /// to clip space, as a column vector: column `c`, row `r` at index `4 * c + r`. Clip
    /// space is the device's: `x` right, `y` up, depth from zero at the near plane to one
    /// at the far plane.
    pub clip_from_cell: [f32; 16],
    /// The camera's cell: the pivot's. A shader subtracts it from an instance's cell, as
    /// integers, before anything becomes a float (architecture section 12.4).
    pub cell: [i32; 3],
}

impl CameraData {
    /// The bytes of the camera buffer.
    pub const BYTES: u32 = 80;

    /// The orbit camera of architecture section 5.3, in the world frame that section
    /// states and `lactose-input` derives its directions in: right-handed, `+Y` up, yaw
    /// zero facing `-Z`, positive yaw turning left, positive pitch looking up.
    ///
    /// - The forward direction is
    ///   `(-sin(yaw) * cos(pitch), sin(pitch), -cos(yaw) * cos(pitch))`.
    /// - The eye is `pivot - forward * boom`, the camera looks along `forward`, and its
    ///   up direction is the one in the plane of `forward` and `+Y` with a positive `Y`.
    ///   That direction is `(sin(pitch) * sin(yaw), cos(pitch), sin(pitch) * cos(yaw))`,
    ///   and at a pitch of a quarter turn either way, up is
    ///   `(sin(yaw), 0, cos(yaw)) * sign(pitch)`, its limit.
    /// - The cell is `pivot.cell`, and positions are taken relative to its centre, so the
    ///   result does not change when the pivot and every instance move by the same whole
    ///   number of cells.
    /// - The projection is `projection` at the aspect ratio `extent.width /
    ///   extent.height`.
    ///
    /// Computed in `lactose_math`'s scalars and narrowed to 32-bit floats at the end.
    /// Equal arguments give equal bits on one machine; nothing rests on two machines
    /// agreeing.
    #[must_use]
    pub fn orbit(
        pivot: RenderPosition,
        yaw: f32,
        pitch: f32,
        boom: f32,
        projection: Projection,
        extent: Extent,
    ) -> Self {
        Orbit::new(pivot, yaw, pitch, boom, projection, extent).camera(pivot.cell)
    }

    /// The camera's bytes, as the buffer holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 80] {
        let mut bytes = [0; 80];
        let words = self.clip_from_cell.map(f32::to_le_bytes).into_iter();
        for (at, word) in words.chain(self.cell.map(i32::to_le_bytes)).enumerate() {
            bytes[4 * at..4 * at + 4].copy_from_slice(&word);
        }
        bytes
    }

    /// A position relative to the cell's centre, in clip space: `clip_from_cell * (x, y,
    /// z, 1)`, in 32-bit floats, each row summed left to right. What the vertex shader
    /// writes as its position.
    #[must_use]
    pub fn clip(&self, position: [f32; 3]) -> [f32; 4] {
        let m = &self.clip_from_cell;
        let [x, y, z] = position;
        core::array::from_fn(|r| m[r] * x + m[4 + r] * y + m[8 + r] * z + m[12 + r])
    }
}

/// The orbit camera of one sample in `lactose_math`'s scalars, before anything is narrowed:
/// what [`CameraData::orbit`] and [`ViewData::orbit`](crate::ViewData::orbit) are both
/// computed from, so the camera drawn with and the view the cull is held to are one sample.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Orbit {
    /// The direction the camera looks along, unit.
    pub(crate) forward: Vec3,
    /// The up direction, unit, in the plane of `forward` and `+Y`.
    pub(crate) up: Vec3,
    /// `forward × up`.
    pub(crate) right: Vec3,
    /// The eye, in metres from the centre of the pivot's cell.
    pub(crate) eye: Vec3,
    /// `1 / tan(fov_y / 2)`.
    pub(crate) focal: Scalar,
    /// `extent.width / extent.height`.
    pub(crate) aspect: Scalar,
    /// The near plane's distance.
    pub(crate) near: Scalar,
    /// The far plane's distance.
    pub(crate) far: Scalar,
}

impl Orbit {
    /// The orbit of [`CameraData::orbit`]'s arguments, as that function states it.
    pub(crate) fn new(
        pivot: RenderPosition,
        yaw: f32,
        pitch: f32,
        boom: f32,
        projection: Projection,
        extent: Extent,
    ) -> Self {
        let (sin_y, cos_y) = Scalar::from_f32(yaw).sin_cos();
        let (sin_p, cos_p) = Scalar::from_f32(pitch).sin_cos();
        // `PlayerInput::aim`'s formula, each product rounded once.
        let forward = Vec3::new(-(cos_p * sin_y), sin_p, -(cos_p * cos_y));
        let up = Vec3::new(sin_p * sin_y, cos_p, sin_p * cos_y);
        let right = forward.cross(up);
        let [x, y, z] = pivot.offset.map(Scalar::from_f32);
        let eye = Vec3::new(x, y, z) - forward * Scalar::from_f32(boom);

        let focal = Scalar::ONE / (Scalar::from_f32(projection.fov_y) * Scalar::HALF).tan();
        let aspect = Scalar::from_u32(extent.width) / Scalar::from_u32(extent.height);
        let (near, far) = (Scalar::from_f32(projection.near), Scalar::from_f32(projection.far));
        Self { forward, up, right, eye, focal, aspect, near, far }
    }

    /// The camera, narrowed, for a pivot in `cell`.
    pub(crate) fn camera(&self, cell: [i32; 3]) -> CameraData {
        let Self { forward, up, right, eye, focal, aspect, near, far } = *self;
        let depth = far / (near - far);
        // The rows of clip space: x along the right, y along the up, depth from zero at the
        // near plane to one at the far, and w the distance along the forward.
        let row = |axis: Vec3, scale: Scalar| {
            let [x, y, z] = (axis * scale).to_array();
            [x, y, z, -(axis.dot(eye) * scale)]
        };
        let mut rows = [
            row(right, focal / aspect),
            row(up, focal),
            row(-forward, depth),
            row(forward, Scalar::ONE),
        ];
        rows[2][3] += near * depth;
        let clip_from_cell = core::array::from_fn(|i| rows[i % 4][i / 4].to_f32());
        CameraData { clip_from_cell, cell }
    }
}

/// What a latch wrote.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LatchedCamera {
    /// The camera buffer's contents for the frame.
    pub data: CameraData,
    /// The yaw the latch read, in radians.
    pub yaw: f32,
    /// The pitch the latch read, in radians.
    pub pitch: f32,
}
