//! The render skeleton's golden bytes (`README.md`, "The render skeleton"), written out by
//! hand from the README, independent of the encoder: the test fails where a byte changes
//! while `FORMAT_VERSION` stays one.

use lactose_asset_api::{Asset, AssetId, Loader};
use lactose_core::ErrorKind;
use lactose_presentation::{JointPose, RenderJoint, RenderSkeleton, RenderSkeletonLoader};
use lactose_renderer::BoneTransform;

use super::{HALF, MINUS_ONE, ONE, ZERO, assert_refused, word};

const MINUS_ONE_AND_A_HALF: [u8; 4] = [0, 0, 0xC0, 0xBF];

/// The bytes of one joint: the parent, the rest's seven floats, the inverse bind's twelve.
const JOINT_BYTES: usize = 78;

fn pose(translation: [f32; 3], rotation: [f32; 4]) -> JointPose {
    JointPose { translation, rotation }
}

/// Three joints: a top joint a metre up turned half a turn about `+Y`; its child half a
/// metre above it, unturned; and a branch beside that child, half a metre along the top
/// joint's `+X` and turned half a turn about `+Z`. Each inverse bind is the exact inverse of
/// the joint's rest composed from the top.
fn skeleton() -> RenderSkeleton {
    let joint =
        |parent, rest, rows| RenderJoint { parent, rest, inverse_bind: BoneTransform { rows } };
    RenderSkeleton {
        joints: vec![
            joint(
                None,
                pose([0.0, 1.0, 0.0], [0.0, 1.0, 0.0, 0.0]),
                [[-1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -1.0], [0.0, 0.0, -1.0, 0.0]],
            ),
            joint(
                Some(0),
                pose([0.0, 0.5, 0.0], [0.0, 0.0, 0.0, 1.0]),
                [[-1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -1.5], [0.0, 0.0, -1.0, 0.0]],
            ),
            joint(
                Some(0),
                pose([0.5, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]),
                [[1.0, 0.0, 0.0, 0.5], [0.0, -1.0, 0.0, 1.0], [0.0, 0.0, -1.0, 0.0]],
            ),
        ],
    }
}

/// [`skeleton`]'s bytes, field by field.
fn golden() -> Vec<u8> {
    let parent = |value: u16| value.to_le_bytes();
    [
        &word(1)[..], // the format version
        &word(3),     // the joint count
        // Joint 0.
        &parent(0xFFFF),
        &[ZERO, ONE, ZERO].concat(),             // rest translation
        &[ZERO, ONE, ZERO, ZERO].concat(),       // rest rotation
        &[MINUS_ONE, ZERO, ZERO, ZERO].concat(), // inverse bind, row 0
        &[ZERO, ONE, ZERO, MINUS_ONE].concat(),
        &[ZERO, ZERO, MINUS_ONE, ZERO].concat(),
        // Joint 1.
        &parent(0),
        &[ZERO, HALF, ZERO].concat(),
        &[ZERO, ZERO, ZERO, ONE].concat(),
        &[MINUS_ONE, ZERO, ZERO, ZERO].concat(),
        &[ZERO, ONE, ZERO, MINUS_ONE_AND_A_HALF].concat(),
        &[ZERO, ZERO, MINUS_ONE, ZERO].concat(),
        // Joint 2.
        &parent(0),
        &[HALF, ZERO, ZERO].concat(),
        &[ZERO, ZERO, ONE, ZERO].concat(),
        &[ONE, ZERO, ZERO, HALF].concat(),
        &[ZERO, MINUS_ONE, ZERO, ONE].concat(),
        &[ZERO, ZERO, MINUS_ONE, ZERO].concat(),
    ]
    .concat()
}

/// `skeleton` encoded and decoded: what `decode`, and so the loader, says of it.
fn decoded(skeleton: &RenderSkeleton) -> lactose_core::Result<RenderSkeleton> {
    RenderSkeleton::decode(&skeleton.encode())
}

#[test]
fn the_render_skeleton_is_its_golden_bytes_at_version_one() {
    assert_eq!(RenderSkeleton::FORMAT_VERSION, 1, "a new version rewrites this module's bytes");
    let skeleton = skeleton();
    let golden = golden();
    assert_eq!(golden.len(), 8 + 3 * JOINT_BYTES);
    assert_eq!(skeleton.encode(), golden);
    assert_eq!(RenderSkeleton::decode(&golden).unwrap(), skeleton);
}

#[test]
fn decode_inverts_encode_and_encode_inverts_decode() {
    let skeleton = skeleton();
    assert_eq!(decoded(&skeleton).unwrap(), skeleton);
    let golden = golden();
    assert_eq!(RenderSkeleton::decode(&golden).unwrap().encode(), golden);
    let one = RenderSkeleton { joints: skeleton.joints[..1].to_vec() };
    assert_eq!(decoded(&one).unwrap(), one);
}

#[test]
fn bytes_of_another_version_are_a_version_mismatch() {
    for version in [0, 2, u32::MAX] {
        let mut bytes = golden();
        bytes[..4].copy_from_slice(&word(version));
        let decoded = RenderSkeleton::decode(&bytes);
        assert_refused(decoded, ErrorKind::VersionMismatch, "format version");
    }
    // The version is read before the count: four bytes of another version are refused for
    // their version, not their length.
    assert_refused(RenderSkeleton::decode(&word(2)), ErrorKind::VersionMismatch, "format version");
}

#[test]
fn bytes_shorter_or_longer_than_their_count_holds_are_refused() {
    let golden = golden();
    for length in 0..golden.len() {
        assert_refused(RenderSkeleton::decode(&golden[..length]), ErrorKind::InvalidData, "bytes");
    }
    let mut longer = golden.clone();
    longer.push(0);
    assert_refused(RenderSkeleton::decode(&longer), ErrorKind::InvalidData, "bytes");
    // A count the bytes cannot hold, refused before anything of its length is allocated.
    let mut counted = golden;
    counted[4..8].copy_from_slice(&word(u32::MAX));
    assert_refused(RenderSkeleton::decode(&counted), ErrorKind::InvalidData, "bytes");
}

#[test]
fn a_skeleton_of_no_joint_or_more_than_the_bones_a_mesh_holds_is_refused() {
    let none = [word(1), word(0)].concat();
    assert_refused(RenderSkeleton::decode(&none), ErrorKind::InvalidData, "joints");
    let top = RenderJoint {
        parent: None,
        rest: JointPose::IDENTITY,
        inverse_bind: BoneTransform::IDENTITY,
    };
    let most = RenderSkeleton { joints: vec![top; 256] };
    assert_eq!(decoded(&most).unwrap(), most);
    let past = RenderSkeleton { joints: vec![top; 257] };
    assert_refused(decoded(&past), ErrorKind::InvalidData, "joints");
}

#[test]
fn a_parent_at_or_past_its_joints_index_is_refused() {
    for (joint, parent) in [(0, 0), (1, 1), (1, 2), (2, 2), (2, 0xFFFE)] {
        let mut skeleton = skeleton();
        skeleton.joints[joint].parent = Some(parent);
        assert_refused(decoded(&skeleton), ErrorKind::InvalidData, "parent");
    }
}

#[test]
fn a_rest_not_finite_or_not_unit_is_refused() {
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut skeleton = skeleton();
        skeleton.joints[1].rest.translation[1] = value;
        assert_refused(decoded(&skeleton), ErrorKind::InvalidData, "rest");
        let mut skeleton = self::skeleton();
        skeleton.joints[2].rest.rotation[0] = value;
        assert_refused(decoded(&skeleton), ErrorKind::InvalidData, "rest");
    }
    // A squared length about `2e-6` from one is refused, and one about `6e-7` from it held:
    // `UNIT_TOLERANCE` is between them.
    let mut skeleton = skeleton();
    skeleton.joints[1].rest.rotation[3] = 1.0 + 1.0e-6;
    assert_refused(decoded(&skeleton), ErrorKind::InvalidData, "rest");
    skeleton.joints[1].rest.rotation[3] = 1.0 + 3.0e-7;
    assert_eq!(decoded(&skeleton).unwrap(), skeleton);
}

#[test]
fn an_inverse_bind_not_finite_or_not_its_rests_inverse_is_refused() {
    for value in [f32::NAN, f32::INFINITY] {
        let mut skeleton = skeleton();
        skeleton.joints[0].inverse_bind.rows[2][3] = value;
        assert_refused(decoded(&skeleton), ErrorKind::InvalidData, "inverse bind");
    }
    // The turn's tolerance is `1e-4`.
    let mut skeleton = skeleton();
    skeleton.joints[2].inverse_bind.rows[0][1] = 2.0e-4;
    assert_refused(decoded(&skeleton), ErrorKind::InvalidData, "inverse bind");
    skeleton.joints[2].inverse_bind.rows[0][1] = 5.0e-5;
    assert_eq!(decoded(&skeleton).unwrap(), skeleton);
    // The translation's is `1e-4` times one plus the place's farthest coordinate, 1.5 for
    // joint 1: `2.5e-4`.
    let mut skeleton = self::skeleton();
    skeleton.joints[1].inverse_bind.rows[1][3] = -1.5 + 2.0e-4;
    assert_eq!(decoded(&skeleton).unwrap(), skeleton);
    skeleton.joints[1].inverse_bind.rows[1][3] = -1.5 + 3.0e-4;
    assert_refused(decoded(&skeleton), ErrorKind::InvalidData, "inverse bind");
    // A joint's inverse bind inverts its rest composed from the top, not its rest alone:
    // joint 1's own rest is half a metre up, unturned.
    let mut skeleton = self::skeleton();
    skeleton.joints[1].inverse_bind =
        BoneTransform { rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -0.5], [0.0, 0.0, 1.0, 0.0]] };
    assert_refused(decoded(&skeleton), ErrorKind::InvalidData, "inverse bind");
}

#[test]
fn the_loader_holds_its_dependencies_to_none() {
    let golden = golden();
    assert_eq!(RenderSkeletonLoader.load(&golden, &[]).unwrap(), skeleton());
    let other = AssetId::from_name("a/render-skeleton");
    assert_refused(
        RenderSkeletonLoader.load(&golden, &[other]),
        ErrorKind::InvalidData,
        "dependencies",
    );
    // The bytes are read first: another version is refused for its version.
    let mut bytes = golden;
    bytes[..4].copy_from_slice(&word(2));
    let loaded = RenderSkeletonLoader.load(&bytes, &[]);
    assert_refused(loaded, ErrorKind::VersionMismatch, "format version");
}
