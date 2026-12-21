//! The render clip's golden bytes (`README.md`, "The render clip"), written out by hand from
//! the README, independent of the encoder: the test fails where a byte changes while
//! `FORMAT_VERSION` stays one.

use lactose_asset_api::{Asset, AssetId, AssetRef, Loader};
use lactose_core::ErrorKind;
use lactose_presentation::{JointPose, RenderClip, RenderClipLoader};

use super::{FOUR_FIFTHS, HALF, ONE, QUARTER, THREE_FIFTHS, ZERO, assert_refused, word};

/// The render skeleton the clips are cooked for: each byte of its ID distinct.
const SKELETON: u64 = 0x0102_0304_0506_0708;

/// The bytes before the samples: the version, the skeleton, the two counts and the mark.
const HEADER_BYTES: usize = 21;

/// The bytes of one sample.
const SAMPLE_BYTES: usize = 28;

fn pose(translation: [f32; 3], rotation: [f32; 4]) -> JointPose {
    JointPose { translation, rotation }
}

/// Frame zero of both clips: three joints at the rests of `cooked/skeleton.rs`'s skeleton.
fn first() -> [JointPose; 3] {
    [
        pose([0.0, 1.0, 0.0], [0.0, 1.0, 0.0, 0.0]),
        pose([0.0, 0.5, 0.0], [0.0, 0.0, 0.0, 1.0]),
        pose([0.5, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]),
    ]
}

/// A one-shot of two frames: in its second the top joint a quarter metre along `+Z` and
/// joint 1 turned about `+X` by the quaternion `(0.6, 0, 0, 0.8)`.
fn one_shot() -> RenderClip {
    let second = [
        pose([0.0, 1.0, 0.25], [0.0, 1.0, 0.0, 0.0]),
        pose([0.0, 0.5, 0.0], [0.6, 0.0, 0.0, 0.8]),
        pose([0.5, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]),
    ];
    RenderClip {
        skeleton: AssetRef::new(AssetId::from_bits(SKELETON)),
        frames: 2,
        joints: 3,
        looping: false,
        samples: [first(), second].concat(),
    }
}

/// A looping clip of one frame: the pose it holds.
fn looping() -> RenderClip {
    RenderClip {
        skeleton: AssetRef::new(AssetId::from_bits(SKELETON)),
        frames: 1,
        joints: 3,
        looping: true,
        samples: first().to_vec(),
    }
}

/// The header of a clip of [`SKELETON`].
fn header(frames: u32, joints: u32, looping: u8) -> Vec<u8> {
    [
        &word(1)[..],            // the format version
        &SKELETON.to_le_bytes(), // the render skeleton
        &word(frames),           // the frame count
        &word(joints),           // the joint count
        &[looping],              // looping
    ]
    .concat()
}

/// The samples of [`first`], written out.
fn first_bytes() -> Vec<u8> {
    [
        [ZERO, ONE, ZERO, ZERO, ONE, ZERO, ZERO], // joint 0: translation, rotation
        [ZERO, HALF, ZERO, ZERO, ZERO, ZERO, ONE], // joint 1
        [HALF, ZERO, ZERO, ZERO, ZERO, ONE, ZERO], // joint 2
    ]
    .concat()
    .concat()
}

/// [`one_shot`]'s bytes, field by field.
fn one_shot_golden() -> Vec<u8> {
    let second = [
        [ZERO, ONE, QUARTER, ZERO, ONE, ZERO, ZERO],
        [ZERO, HALF, ZERO, THREE_FIFTHS, ZERO, ZERO, FOUR_FIFTHS],
        [HALF, ZERO, ZERO, ZERO, ZERO, ONE, ZERO],
    ]
    .concat()
    .concat();
    [header(2, 3, 0), first_bytes(), second].concat()
}

/// [`looping`]'s bytes.
fn looping_golden() -> Vec<u8> {
    [header(1, 3, 1), first_bytes()].concat()
}

/// `clip` encoded and decoded: what `decode`, and so the loader, says of it.
fn decoded(clip: &RenderClip) -> lactose_core::Result<RenderClip> {
    RenderClip::decode(&clip.encode())
}

#[test]
fn the_render_clips_are_their_golden_bytes_at_version_one() {
    assert_eq!(RenderClip::FORMAT_VERSION, 1, "a new version rewrites this module's bytes");
    for (clip, golden) in [(one_shot(), one_shot_golden()), (looping(), looping_golden())] {
        let samples = clip.samples.len();
        assert_eq!(golden.len(), HEADER_BYTES + SAMPLE_BYTES * samples);
        assert_eq!(clip.encode(), golden);
        assert_eq!(RenderClip::decode(&golden).unwrap(), clip);
    }
    assert_eq!(one_shot_golden().len(), 189);
    assert_eq!(looping_golden().len(), 105);
}

#[test]
fn decode_inverts_encode_and_encode_inverts_decode() {
    for (clip, golden) in [(one_shot(), one_shot_golden()), (looping(), looping_golden())] {
        assert_eq!(decoded(&clip).unwrap(), clip);
        assert_eq!(RenderClip::decode(&golden).unwrap().encode(), golden);
    }
}

#[test]
fn bytes_of_another_version_are_a_version_mismatch() {
    for version in [0, 2, u32::MAX] {
        let mut bytes = one_shot_golden();
        bytes[..4].copy_from_slice(&word(version));
        assert_refused(RenderClip::decode(&bytes), ErrorKind::VersionMismatch, "format version");
    }
    assert_refused(RenderClip::decode(&word(2)), ErrorKind::VersionMismatch, "format version");
}

#[test]
fn bytes_shorter_or_longer_than_their_counts_hold_are_refused() {
    for golden in [one_shot_golden(), looping_golden()] {
        for length in 0..golden.len() {
            let decoded = RenderClip::decode(&golden[..length]);
            assert_refused(decoded, ErrorKind::InvalidData, "bytes");
        }
        let mut longer = golden;
        longer.extend_from_slice(&ZERO);
        assert_refused(RenderClip::decode(&longer), ErrorKind::InvalidData, "bytes");
    }
    // Counts whose product no bytes could hold, after a header alone: refused before
    // anything of their length is allocated.
    for (frames, joints) in [(u32::MAX, u32::MAX), (u32::MAX, 256), (2, u32::MAX)] {
        let bytes = header(frames, joints, 0);
        assert_refused(RenderClip::decode(&bytes), ErrorKind::InvalidData, "bytes");
    }
}

#[test]
fn a_clip_of_too_few_frames_is_refused() {
    // A one-shot needs two frames; a looping clip one.
    for (frames, looping) in [(1, false), (0, false), (0, true)] {
        let mut clip = one_shot();
        clip.frames = frames;
        clip.looping = looping;
        clip.samples.truncate(3 * frames as usize);
        assert_refused(decoded(&clip), ErrorKind::InvalidData, "frames");
    }
}

#[test]
fn a_clip_of_no_joint_or_more_than_the_bones_a_mesh_holds_is_refused() {
    let mut clip = looping();
    clip.joints = 0;
    clip.samples.clear();
    assert_refused(decoded(&clip), ErrorKind::InvalidData, "joints");
    for (joints, held) in [(256, true), (257, false)] {
        let mut clip = looping();
        clip.joints = joints;
        clip.samples = vec![JointPose::IDENTITY; joints as usize];
        if held {
            assert_eq!(decoded(&clip).unwrap(), clip);
        } else {
            assert_refused(decoded(&clip), ErrorKind::InvalidData, "joints");
        }
    }
}

#[test]
fn a_looping_byte_other_than_zero_or_one_is_refused() {
    for byte in [2, 0x80, 0xFF] {
        let mut bytes = looping_golden();
        bytes[20] = byte;
        assert_refused(RenderClip::decode(&bytes), ErrorKind::InvalidData, "looping");
    }
}

#[test]
fn a_clip_of_no_skeleton_is_refused() {
    let mut clip = one_shot();
    clip.skeleton = AssetRef::new(AssetId::NONE);
    assert_refused(decoded(&clip), ErrorKind::InvalidData, "skeleton");
}

#[test]
fn a_sample_not_finite_or_not_unit_is_refused() {
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut clip = one_shot();
        clip.samples[4].translation[2] = value;
        assert_refused(decoded(&clip), ErrorKind::InvalidData, "samples");
        let mut clip = one_shot();
        clip.samples[5].rotation[3] = value;
        assert_refused(decoded(&clip), ErrorKind::InvalidData, "samples");
    }
    let mut clip = looping();
    clip.samples[1].rotation[3] = 1.0 + 1.0e-6;
    assert_refused(decoded(&clip), ErrorKind::InvalidData, "samples");
    clip.samples[1].rotation[3] = 1.0 + 3.0e-7;
    assert_eq!(decoded(&clip).unwrap(), clip);
}

#[test]
fn a_value_whose_samples_are_not_frames_times_joints_is_refused() {
    // Bytes cannot say this, their length being their counts'; a value can.
    let mut clip = one_shot();
    clip.samples.pop();
    assert_refused(clip.validate(), ErrorKind::InvalidData, "samples");
    let mut clip = looping();
    clip.samples.push(JointPose::IDENTITY);
    assert_refused(clip.validate(), ErrorKind::InvalidData, "samples");
}

#[test]
fn the_loader_holds_its_dependencies_to_the_skeleton() {
    let golden = one_shot_golden();
    let skeleton = AssetId::from_bits(SKELETON);
    assert_eq!(RenderClipLoader.load(&golden, &[skeleton]).unwrap(), one_shot());
    let other = AssetId::from_bits(SKELETON + 1);
    for dependencies in [&[][..], &[other], &[skeleton, other], &[skeleton, skeleton]] {
        let loaded = RenderClipLoader.load(&golden, dependencies);
        assert_refused(loaded, ErrorKind::InvalidData, "dependencies");
    }
}
