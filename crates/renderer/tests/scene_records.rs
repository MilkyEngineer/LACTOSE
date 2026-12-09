//! The scene's records against `README.md`, "The scene's shader interface": each record
//! built with distinct field values and each field read back at its offset; and the view
//! the cull is held to (`README.md`, "The cull"; "The scene's proof"): `ViewData::orbit`'s
//! camera is `CameraData::orbit`'s sample, and its planes are that camera's frustum.

use lactose_math::render::RenderPosition;
use lactose_math::{Scalar, Vec3};
use lactose_renderer::{
    CameraData, ClusterRecord, DrawEntry, LevelRecord, MaterialRecord, MeshRecord, PartRecord,
    Pipeline, PipelineRange, Projection, Slot, TagEntry, Vertex, ViewData,
};
use lactose_rhi_api::Extent;

/// The little-endian word at `offset`.
fn at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("four bytes"))
}

/// The little-endian `f32` at `offset`, as bits, so that a NaN compares too.
fn float_at(bytes: &[u8], offset: usize) -> f32 {
    f32::from_bits(at(bytes, offset))
}

#[test]
fn each_record_holds_its_fields_at_the_readmes_offsets() {
    let tag =
        TagEntry { slot: Slot::new(0x0102_0304), mesh: 0x1112_1314, skin: 0x2122_2324, scale: 1.5 };
    let bytes = tag.to_bytes();
    assert_eq!(
        [at(&bytes, 0), at(&bytes, 4), at(&bytes, 8)],
        [0x0102_0304, 0x1112_1314, 0x2122_2324]
    );
    assert_eq!(float_at(&bytes, 12), 1.5);

    let mesh = MeshRecord {
        radius: 2.25,
        levels: 3,
        flags: MeshRecord::SKINNED,
        vertex_first: 0x00ab_cdef,
    };
    let bytes = mesh.to_bytes();
    assert_eq!(float_at(&bytes, 0), 2.25);
    assert_eq!([at(&bytes, 4), at(&bytes, 8), at(&bytes, 12)], [3, 1, 0x00ab_cdef]);

    let level = LevelRecord { switch: 0.125, part_first: 70, parts: 2, clusters: 900 };
    let bytes = level.to_bytes();
    assert_eq!(float_at(&bytes, 0), 0.125);
    assert_eq!([at(&bytes, 4), at(&bytes, 8), at(&bytes, 12)], [70, 2, 900]);

    let part = PartRecord { pipeline: 13, cluster_first: 4000, clusters: 17, triangles: 1000 };
    let bytes = part.to_bytes();
    assert_eq!([at(&bytes, 0), at(&bytes, 4), at(&bytes, 8), at(&bytes, 12)], [13, 4000, 17, 1000]);

    let cluster = ClusterRecord {
        vertex_first: 0x0101_0101,
        index_first: 0x0202_0202,
        first_triangle: 0x0303_0303,
        triangles: 64,
        material: 0x0505_0505,
        pipeline: 15,
    };
    let bytes = cluster.to_bytes();
    let words = [0, 4, 8, 12, 16, 20].map(|offset| at(&bytes, offset));
    assert_eq!(words, [0x0101_0101, 0x0202_0202, 0x0303_0303, 64, 0x0505_0505, 15]);

    let material = MaterialRecord {
        base_colour: [0.1, 0.2, 0.3, 0.4],
        emissive: [5.0, 6.0, 7.0],
        alpha_cutoff: 0.5,
        metallic: 0.625,
        roughness: 0.75,
        normal_scale: -1.25,
        occlusion: 0.875,
        textures: [
            MaterialRecord::texture_word(16, 0),
            MaterialRecord::texture_word(17, 1),
            MaterialRecord::texture_word(0x00ff_ffff, 63),
            MaterialRecord::texture_word(19, 2),
        ],
        surface: 9,
    };
    let bytes = material.to_bytes();
    let floats =
        [0, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 44].map(|offset| float_at(&bytes, offset));
    assert_eq!(floats, [0.1, 0.2, 0.3, 0.4, 5.0, 6.0, 7.0, 0.5, 0.625, 0.75, -1.25, 0.875]);
    assert_eq!([48, 52, 56, 60].map(|offset| at(&bytes, offset)), material.textures);
    assert_eq!([at(&bytes, 64), at(&bytes, 68)], [9, 0], "the surface, and the reserved word");
}

#[test]
fn an_entry_and_a_vertex_read_back_from_their_bytes() {
    let mut bytes = [0; 16];
    for (index, word) in
        [0x0a0b_0c0d_u32, 0x1a1b_1c1d, 0x2a2b_2c2d, 0x3a3b_3c3d].into_iter().enumerate()
    {
        bytes[4 * index..4 * index + 4].copy_from_slice(&word.to_le_bytes());
    }
    let entry = DrawEntry::from_bytes(&bytes);
    assert_eq!(
        entry,
        DrawEntry {
            instance: 0x0a0b_0c0d,
            cluster: 0x1a1b_1c1d,
            vertex_first: 0x2a2b_2c2d,
            first_triangle: 0x3a3b_3c3d
        }
    );

    let vertex = Vertex { position: [1.0, -2.0, 3.5], normal: [0.0, 0.6, -0.8], uv: [0.25, 7.0] };
    let bytes = vertex.to_bytes();
    let floats: [f32; 8] = core::array::from_fn(|index| float_at(&bytes, 4 * index));
    assert_eq!(floats, [1.0, -2.0, 3.5, 0.0, 0.6, -0.8, 0.25, 7.0]);
    assert_eq!(Vertex::from_bytes(&bytes), vertex);
    // Every bit is carried, a NaN's payload and a negative zero's sign among them.
    let odd = Vertex {
        position: [f32::from_bits(0x7fc0_1234), -0.0, f32::MIN_POSITIVE],
        normal: [f32::INFINITY, f32::MAX, -f32::MIN_POSITIVE],
        uv: [1.0e-40, -1.0e30],
    };
    let back = Vertex::from_bytes(&odd.to_bytes());
    assert_eq!(back.to_bytes(), odd.to_bytes());
    assert_eq!(back.position.map(f32::to_bits), odd.position.map(f32::to_bits));
}

#[test]
fn the_ranges_lie_end_to_end_below_two_to_the_thirty_two_indices() {
    let zero = PipelineRange::table(&[0; Pipeline::COUNT]).expect("no index");
    assert!(zero.iter().all(|range| *range == PipelineRange { first_index: 0, capacity: 0 }));

    let triangles: [u32; Pipeline::COUNT] = core::array::from_fn(|index| 10 * index as u32 + 1);
    let table = PipelineRange::table(&triangles).expect("a small table");
    let mut first_index = 0;
    for (range, capacity) in table.iter().zip(triangles) {
        assert_eq!(*range, PipelineRange { first_index, capacity });
        first_index += 3 * capacity;
    }

    // `2^32 - 1` is three times this: the most triangles a buffer of indices below `2^32`
    // holds.
    let most = u32::MAX / 3;
    assert_eq!(3 * u64::from(most), u64::from(u32::MAX));
    let mut one = [0; Pipeline::COUNT];
    one[15] = most;
    let table = PipelineRange::table(&one).expect("2^32 - 1 indices");
    assert_eq!(table[15], PipelineRange { first_index: 0, capacity: most });
    let mut split = [0; Pipeline::COUNT];
    split[0] = most - 1;
    split[9] = 1;
    let table = PipelineRange::table(&split).expect("2^32 - 1 indices");
    assert_eq!(table[9], PipelineRange { first_index: u32::MAX - 3, capacity: 1 });
    assert_eq!(table[10], PipelineRange { first_index: u32::MAX, capacity: 0 });

    // One triangle more is `2^32 + 2` indices, however it is split; and the largest
    // capacities wrap nothing.
    let mut over = one;
    over[15] = most + 1;
    assert_eq!(PipelineRange::table(&over), None);
    let mut over = split;
    over[3] = 1;
    assert_eq!(PipelineRange::table(&over), None);
    assert_eq!(PipelineRange::table(&[u32::MAX; Pipeline::COUNT]), None);
    let mut halves = [0; Pipeline::COUNT];
    halves[1] = 1 << 31;
    halves[2] = 1 << 31;
    assert_eq!(PipelineRange::table(&halves), None);
}

/// One sample of the orbit camera, and the range.
#[derive(Clone, Copy, Debug)]
struct Pose {
    pivot: RenderPosition,
    yaw: f32,
    pitch: f32,
    boom: f32,
    projection: Projection,
    extent: Extent,
    range: f32,
}

impl Pose {
    fn view(&self) -> ViewData {
        ViewData::orbit(
            self.pivot,
            self.yaw,
            self.pitch,
            self.boom,
            self.projection,
            self.extent,
            self.range,
        )
    }

    fn camera(&self) -> CameraData {
        CameraData::orbit(self.pivot, self.yaw, self.pitch, self.boom, self.projection, self.extent)
    }
}

const WIDE: Projection = Projection { fov_y: 1.0, near: 0.1, far: 1000.0 };
const NARROW: Projection = Projection { fov_y: 0.6, near: 0.5, far: 300.0 };

/// Poses that turn every way: level, looking down past a quarter of a turn's yaw, looking
/// up near the limit from a far cell with the pivot at a cell's edge and no boom, tall, and
/// square.
fn poses() -> [Pose; 5] {
    let origin = RenderPosition { cell: [0; 3], offset: [0.0; 3] };
    let wide = Extent { width: 1920, height: 1080 };
    [
        Pose {
            pivot: origin,
            yaw: 0.0,
            pitch: 0.0,
            boom: 4.0,
            projection: WIDE,
            extent: wide,
            range: 250.0,
        },
        Pose {
            pivot: RenderPosition { cell: [3, -2, 7], offset: [0.25, 1.5, -4.0] },
            yaw: 0.7,
            pitch: -0.3,
            boom: 6.5,
            projection: WIDE,
            extent: wide,
            range: ViewData::RANGE_MAX,
        },
        Pose {
            pivot: RenderPosition { cell: [-1000, 5, 1 << 20], offset: [31.0, -31.5, 12.0] },
            yaw: -2.9,
            pitch: 1.4,
            boom: 0.0,
            projection: NARROW,
            extent: Extent { width: 800, height: 1200 },
            range: 1.0e-3,
        },
        Pose {
            pivot: RenderPosition { cell: [1, 1, 1], offset: [-7.0, 0.5, 20.0] },
            yaw: 3.1,
            pitch: -1.5,
            boom: 12.0,
            projection: NARROW,
            extent: Extent { width: 1, height: 1 },
            range: f32::INFINITY,
        },
        Pose {
            pivot: origin,
            yaw: -1.0,
            pitch: 0.9,
            boom: 2.0,
            projection: WIDE,
            extent: Extent { width: 640, height: 480 },
            range: 1.0e30,
        },
    ]
}

#[test]
fn the_views_camera_is_the_cameras_sample_and_its_bytes_the_readmes() {
    for pose in poses() {
        let view = pose.view();
        let camera = pose.camera();
        let bytes = view.to_bytes();
        assert_eq!(bytes[..80], camera.to_bytes(), "{pose:?}");
        assert_eq!(view.camera, camera, "{pose:?}");

        assert_eq!([80, 84, 88].map(|offset| float_at(&bytes, offset)), view.eye);
        assert_eq!(float_at(&bytes, 92), view.lod_scale);
        for (index, plane) in view.planes.iter().enumerate() {
            let read: [f32; 4] =
                core::array::from_fn(|i| float_at(&bytes, 96 + 16 * index + 4 * i));
            assert_eq!(read, *plane, "{pose:?}: plane {index}");
        }
        assert_eq!(float_at(&bytes, 192), view.range);
        assert_eq!(bytes[196..], [0; 12], "the reserved bytes");

        // The range is what was given, clamped to `RANGE_MAX`.
        assert_eq!(view.range, pose.range.min(ViewData::RANGE_MAX), "{pose:?}");
    }
}

/// `a · b` in 64-bit floats.
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A corner of a frustum, and the indices of the three planes it lies on.
type Corner = ([f64; 3], [usize; 3]);

/// The eight corners of `pose`'s frustum in metres from the centre of the pivot's cell, in
/// 64-bit floats from `CameraData::orbit`'s statement, apart from `lactose_math`: the eye,
/// plus the forward times the near or the far distance, plus the right and the up times
/// that distance over the focal length, the right's times the aspect ratio. Each with the
/// planes it lies on: left or right, bottom or top, near or far.
fn corners(pose: &Pose) -> ([f64; 3], Vec<Corner>) {
    let (sin_y, cos_y) = f64::from(pose.yaw).sin_cos();
    let (sin_p, cos_p) = f64::from(pose.pitch).sin_cos();
    let forward = [-(cos_p * sin_y), sin_p, -(cos_p * cos_y)];
    let up = [sin_p * sin_y, cos_p, sin_p * cos_y];
    let right = [
        forward[1] * up[2] - forward[2] * up[1],
        forward[2] * up[0] - forward[0] * up[2],
        forward[0] * up[1] - forward[1] * up[0],
    ];
    let offset = pose.pivot.offset.map(f64::from);
    let boom = f64::from(pose.boom);
    let eye: [f64; 3] = core::array::from_fn(|axis| offset[axis] - forward[axis] * boom);
    let focal = 1.0 / (f64::from(pose.projection.fov_y) / 2.0).tan();
    let aspect = f64::from(pose.extent.width) / f64::from(pose.extent.height);
    let mut corners = Vec::new();
    for (distance, depth_plane) in [(pose.projection.near, 4), (pose.projection.far, 5)] {
        let distance = f64::from(distance);
        for (x, x_plane) in [(-1.0, 0), (1.0, 1)] {
            for (y, y_plane) in [(-1.0, 2), (1.0, 3)] {
                let across = x * distance * aspect / focal;
                let along = y * distance / focal;
                let corner = core::array::from_fn(|axis| {
                    eye[axis] + forward[axis] * distance + right[axis] * across + up[axis] * along
                });
                corners.push((corner, [x_plane, y_plane, depth_plane]));
            }
        }
    }
    (eye, corners)
}

#[test]
fn the_views_planes_bound_its_cameras_frustum() {
    for pose in poses() {
        let view = pose.view();
        let (eye, corners) = corners(&pose);
        for (index, plane) in view.planes.iter().enumerate() {
            let [x, y, z, _] = plane.map(f64::from);
            let length = (x * x + y * y + z * z).sqrt();
            assert!(
                (length - 1.0).abs() < 1e-6,
                "{pose:?}: plane {index}'s normal is {length} long"
            );
        }
        let eye_size = eye.iter().fold(0.0_f64, |most, c| most.max(c.abs()));
        for (corner, on) in &corners {
            // The corner is the drawn camera's: it projects to the edge of clip space.
            let [cx, cy, cz, cw] = view.camera.clip(corner.map(|c| c as f32)).map(f64::from);
            let ndc = [cx / cw, cy / cw, cz / cw];
            let expected = [
                if on[0] == 0 { -1.0 } else { 1.0 },
                if on[1] == 2 { -1.0 } else { 1.0 },
                if on[2] == 4 { 0.0 } else { 1.0 },
            ];
            for axis in 0..3 {
                let off = (ndc[axis] - expected[axis]).abs();
                assert!(off < 2e-3, "{pose:?}: corner {corner:?} projects to {ndc:?}");
            }

            // On its three planes, and on the inner side of the other three, within what
            // the narrowing of the plane's four numbers costs at the corner's size.
            let size = corner.iter().fold(1.0 + eye_size, |most, c| most.max(c.abs()));
            let tolerance = 1e-6 * size;
            for (index, plane) in view.planes.iter().enumerate() {
                let [x, y, z, d] = plane.map(f64::from);
                let distance = dot([x, y, z], *corner) + d;
                if on.contains(&index) {
                    assert!(
                        distance.abs() <= tolerance,
                        "{pose:?}: corner {corner:?} is {distance} from plane {index}, which it is on"
                    );
                } else {
                    assert!(
                        distance >= -tolerance,
                        "{pose:?}: corner {corner:?} is {distance} outside plane {index}"
                    );
                }
            }
        }
        // The eye is on the four side planes, ahead of none of them.
        for (index, plane) in view.planes[..4].iter().enumerate() {
            let [x, y, z, d] = plane.map(f64::from);
            let distance = dot([x, y, z], eye) + d;
            assert!(
                distance.abs() <= 1e-6 * (1.0 + eye_size),
                "{pose:?}: plane {index}: {distance}"
            );
        }
    }
}

/// `ViewData::orbit`'s doc, step by step in `lactose_math`'s scalars: the planes are the
/// view's own numbers narrowed once, and not a matrix's, so every bit is the statement's.
#[test]
fn the_views_numbers_are_its_own_narrowed_once() {
    for pose in poses() {
        let view = pose.view();
        let (sin_y, cos_y) = Scalar::from_f32(pose.yaw).sin_cos();
        let (sin_p, cos_p) = Scalar::from_f32(pose.pitch).sin_cos();
        let forward = Vec3::new(-(cos_p * sin_y), sin_p, -(cos_p * cos_y));
        let up = Vec3::new(sin_p * sin_y, cos_p, sin_p * cos_y);
        let right = forward.cross(up);
        let [x, y, z] = pose.pivot.offset.map(Scalar::from_f32);
        let eye = Vec3::new(x, y, z) - forward * Scalar::from_f32(pose.boom);
        let focal = Scalar::ONE / (Scalar::from_f32(pose.projection.fov_y) * Scalar::HALF).tan();
        let aspect = Scalar::from_u32(pose.extent.width) / Scalar::from_u32(pose.extent.height);
        let near = Scalar::from_f32(pose.projection.near);
        let far = Scalar::from_f32(pose.projection.far);

        let narrow = |v: Vec3| v.to_array().map(Scalar::to_f32);
        assert_eq!(view.eye, narrow(eye), "{pose:?}");
        assert_eq!(view.lod_scale, focal.to_f32(), "{pose:?}");

        let plane = |n: Vec3, point: Vec3| {
            let [x, y, z] = narrow(n);
            [x, y, z, (-n.dot(point)).to_f32()]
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
        assert_eq!(view.planes, planes, "{pose:?}");
    }
}
