//! The render clip kind (`README.md`, "The render clip"): one animation of a skinned mesh,
//! its keys as frames, cooked for one render skeleton in its joint order and count.

use lactose_asset_api::{Asset, AssetId, AssetKind, AssetRef, Loader};
use lactose_core::Result;
use lactose_renderer::Mesh;

use crate::bytes::{Reader, held, put_f32, refuse};
use crate::skeleton::{JointPose, RenderSkeleton};

/// One animation of a skinned mesh as the pose samples it (`README.md`, "The render
/// clip"): `frames` frames of `joints` samples each, the keys of its source unresampled.
#[derive(Clone, PartialEq, Debug)]
pub struct RenderClip {
    /// The render skeleton the clip is cooked for: its one dependency.
    pub skeleton: AssetRef<RenderSkeleton>,
    /// The frames: at least two, or one for a looping clip.
    pub frames: u32,
    /// The joints of a frame: the skeleton's, from one to `Mesh::BONES_MAX`.
    pub joints: u32,
    /// Whether the frame after the last is frame zero; a one-shot holds its last.
    pub looping: bool,
    /// Frame-major: frame `k`'s joint `j` is sample `k * joints + j`. A sample is in its
    /// joint's parent's space, or a top joint's in the asset's root space, turned to the
    /// engine's frame as its rest is.
    pub samples: Vec<JointPose>,
}

/// The bytes before the samples: the version, the skeleton, the two counts and the mark.
const HEADER_BYTES: usize = 21;

/// The bytes of one sample: a translation and a rotation.
const SAMPLE_BYTES: u128 = 4 * 7;

impl RenderClip {
    /// Holds the clip to `README.md`, "The render clip": `InvalidData`, naming the field.
    pub fn validate(&self) -> Result<()> {
        let refuse = |field: &str, what: String| refuse("render clip", field, what);
        let least = if self.looping { 1 } else { 2 };
        if self.frames < least {
            let what = if self.looping { "a looping clip's" } else { "a one-shot's" };
            return Err(refuse("frames", format!("{}, below {what} {least}", self.frames)));
        }
        if self.joints == 0 || self.joints > Mesh::BONES_MAX {
            return Err(refuse("joints", format!("{}, not one to `Mesh::BONES_MAX`", self.joints)));
        }
        if self.skeleton.id() == AssetId::NONE {
            return Err(refuse("skeleton", "none".to_owned()));
        }
        let count = u64::from(self.frames) * u64::from(self.joints);
        if self.samples.len() as u64 != count {
            let what = format!("{}, not frames times joints, {count}", self.samples.len());
            return Err(refuse("samples", what));
        }
        let joints = self.joints as usize;
        for (index, sample) in self.samples.iter().enumerate() {
            let at = || format!("frame {}'s joint {}", index / joints, index % joints);
            if !sample.is_finite() {
                return Err(refuse("samples", format!("{}: a value not finite", at())));
            }
            if !sample.is_unit() {
                return Err(refuse("samples", format!("{}: a rotation not of unit length", at())));
            }
        }
        Ok(())
    }

    /// The clip's cooked bytes (`README.md`, "The render clip").
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let length = HEADER_BYTES + self.samples.len() * SAMPLE_BYTES as usize;
        let mut out = Vec::with_capacity(length);
        out.extend_from_slice(&Self::FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&self.skeleton.id().to_bits().to_le_bytes());
        out.extend_from_slice(&self.frames.to_le_bytes());
        out.extend_from_slice(&self.joints.to_le_bytes());
        out.push(u8::from(self.looping));
        for sample in &self.samples {
            put_f32(&mut out, sample.translation.into_iter().chain(sample.rotation));
        }
        out
    }

    /// The clip `bytes` hold: `VersionMismatch` for another format version, and
    /// `InvalidData` for a looping byte other than 0 or 1, counts the bytes do not hold
    /// exactly, checked before anything is allocated, or a clip
    /// [`validate`](Self::validate) refuses.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut bytes = Reader::open::<Self>("render clip", bytes)?;
        let skeleton = AssetRef::new(AssetId::from_bits(bytes.u64()?));
        let [frames, joints] = [bytes.u32()?, bytes.u32()?];
        let looping = match bytes.u8()? {
            0 => false,
            1 => true,
            other => return Err(refuse("render clip", "looping", format!("the byte {other}"))),
        };
        let count = u128::from(frames) * u128::from(joints);
        bytes.rest(count * SAMPLE_BYTES)?;
        // Below the bytes' own length, so it fits a `usize`.
        let mut samples = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let translation = bytes.f32s()?;
            samples.push(JointPose { translation, rotation: bytes.f32s()? });
        }
        let clip = Self { skeleton, frames, joints, looping, samples };
        clip.validate()?;
        Ok(clip)
    }

    /// Joint `joint`'s sample in frame `frame`.
    pub(crate) fn sample(&self, frame: u32, joint: usize) -> JointPose {
        self.samples[frame as usize * self.joints as usize + joint]
    }
}

impl Asset for RenderClip {
    const KIND: AssetKind = AssetKind::from_name("presentation::render_clip");
    const FORMAT_VERSION: u32 = 1;
}

/// The loader of [`RenderClip`]: [`RenderClip::decode`], then the declared dependencies
/// held to the one render skeleton the bytes name. Whether the skeleton's joint count is the
/// clip's is checked where a rig is made ([`RenderRigs::insert`](crate::RenderRigs::insert)),
/// since the loader sees the skeleton's ID alone.
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderClipLoader;

impl Loader for RenderClipLoader {
    type Asset = RenderClip;

    fn load(&self, bytes: &[u8], dependencies: &[AssetId]) -> Result<RenderClip> {
        let clip = RenderClip::decode(bytes)?;
        held("render clip", dependencies, [clip.skeleton.id()])?;
        Ok(clip)
    }
}
