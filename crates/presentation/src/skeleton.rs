//! The render skeleton kind (`README.md`, "The render skeleton"): a skinned mesh's joints in
//! its skin's order, each with its parent, its rest and its inverse bind transform.

use lactose_asset_api::{Asset, AssetId, AssetKind, Loader};
use lactose_core::Result;
use lactose_physics_api::UNIT_TOLERANCE;
use lactose_renderer::{BoneTransform, Mesh};

use crate::bytes::{Reader, held, put_f32, refuse};

/// A joint's pose in its parent joint's space, or a top joint's in the asset's root space in
/// the engine's frame: a translation, then a rotation quaternion `x, y, z, w`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct JointPose {
    /// The translation, in metres.
    pub translation: [f32; 3],
    /// The rotation, a unit quaternion within `UNIT_TOLERANCE` of its squared length.
    pub rotation: [f32; 4],
}

impl JointPose {
    /// The pose that moves nothing.
    pub const IDENTITY: Self = Self { translation: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0] };

    /// Whether every value is finite.
    pub(crate) fn is_finite(&self) -> bool {
        self.translation.iter().chain(&self.rotation).all(|value| value.is_finite())
    }

    /// Whether the rotation's squared length, in 64-bit floats, is within `UNIT_TOLERANCE`
    /// of one.
    pub(crate) fn is_unit(&self) -> bool {
        let squared: f64 = self.rotation.iter().map(|&c| f64::from(c) * f64::from(c)).sum();
        (squared - 1.0).abs() <= UNIT_TOLERANCE.to_f64()
    }
}

/// One joint of a [`RenderSkeleton`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RenderJoint {
    /// The parent joint, an index below the joint's own, or `None` for a top joint.
    pub parent: Option<u16>,
    /// The joint's rest: parent-local, or a top joint's in the asset's root space, turned to
    /// the engine's frame.
    pub rest: JointPose,
    /// The inverse of the joint's place at rest in the mesh's space: a palette's entry is the
    /// joint's posed place times this.
    pub inverse_bind: BoneTransform,
}

/// A skinned mesh's skeleton as the pose reads it (`README.md`, "The render skeleton"):
/// its joints in the skin's order, so joint `i` is palette entry `i` and the skin vertices'
/// joint index `i`.
#[derive(Clone, PartialEq, Debug)]
pub struct RenderSkeleton {
    /// The joints, from one to `Mesh::BONES_MAX`, each after its parent.
    pub joints: Vec<RenderJoint>,
}

/// The bytes of one joint: the parent, the rest's seven floats and the inverse bind's twelve.
const JOINT_BYTES: u128 = 2 + 4 * 7 + 4 * 12;

/// The parent of a top joint, as the bytes write it.
const TOP: u16 = u16::MAX;

/// How far from the identity an entry of a joint's rest place times its inverse bind may be:
/// this in the turn, and this times one plus the place's farthest coordinate in the
/// translation. The mesh kind's bind tolerance (`tools/cook/README.md`, "The mesh kind").
pub(crate) const BIND_TOLERANCE: f64 = 1.0e-4;

impl RenderSkeleton {
    /// Holds the skeleton to `README.md`, "The render skeleton": `InvalidData`, naming the
    /// field and the joint.
    pub fn validate(&self) -> Result<()> {
        let refuse = |field: &str, what: String| refuse("render skeleton", field, what);
        let count = self.joints.len();
        if count == 0 || count > Mesh::BONES_MAX as usize {
            return Err(refuse("joints", format!("{count}, not one to `Mesh::BONES_MAX`")));
        }
        let mut places: Vec<Place> = Vec::with_capacity(count);
        for (index, joint) in self.joints.iter().enumerate() {
            if let Some(parent) = joint.parent
                && usize::from(parent) >= index
            {
                return Err(refuse(
                    "parent",
                    format!("joint {index}'s parent {parent}, not below its own index"),
                ));
            }
            if !joint.rest.is_finite() {
                return Err(refuse("rest", format!("joint {index}'s, a value not finite")));
            }
            if !joint.rest.is_unit() {
                return Err(refuse(
                    "rest",
                    format!("joint {index}'s rotation, not of unit length"),
                ));
            }
            if !joint.inverse_bind.rows.iter().flatten().all(|value| value.is_finite()) {
                return Err(refuse("inverse bind", format!("joint {index}'s, a value not finite")));
            }
            let rest = Place::of(joint.rest);
            let place = match joint.parent {
                None => rest,
                Some(parent) => places[usize::from(parent)].compose(rest),
            };
            if !place.binds(&joint.inverse_bind) {
                return Err(refuse(
                    "inverse bind",
                    format!("joint {index}'s does not invert its rest composed from the top"),
                ));
            }
            places.push(place);
        }
        Ok(())
    }

    /// The skeleton's cooked bytes (`README.md`, "The render skeleton").
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.joints.len() * JOINT_BYTES as usize);
        out.extend_from_slice(&Self::FORMAT_VERSION.to_le_bytes());
        // At most `BONES_MAX` joints in a skeleton that passes `validate`.
        out.extend_from_slice(&(self.joints.len() as u32).to_le_bytes());
        for joint in &self.joints {
            out.extend_from_slice(&joint.parent.unwrap_or(TOP).to_le_bytes());
            put_f32(&mut out, joint.rest.translation.into_iter().chain(joint.rest.rotation));
            put_f32(&mut out, joint.inverse_bind.rows.into_iter().flatten());
        }
        out
    }

    /// The skeleton `bytes` hold: `VersionMismatch` for another format version, and
    /// `InvalidData` for bytes of another length than their count's, or a skeleton
    /// [`validate`](Self::validate) refuses.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut bytes = Reader::open::<Self>("render skeleton", bytes)?;
        let count = bytes.u32()?;
        bytes.rest(u128::from(count) * JOINT_BYTES)?;
        let mut joints = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let parent = match bytes.u16()? {
                TOP => None,
                parent => Some(parent),
            };
            let translation = bytes.f32s()?;
            let rotation = bytes.f32s()?;
            let rows = [bytes.f32s()?, bytes.f32s()?, bytes.f32s()?];
            joints.push(RenderJoint {
                parent,
                rest: JointPose { translation, rotation },
                inverse_bind: BoneTransform { rows },
            });
        }
        let skeleton = Self { joints };
        skeleton.validate()?;
        Ok(skeleton)
    }
}

impl Asset for RenderSkeleton {
    const KIND: AssetKind = AssetKind::from_name("presentation::render_skeleton");
    const FORMAT_VERSION: u32 = 1;
}

/// The loader of [`RenderSkeleton`]: [`RenderSkeleton::decode`], with no dependency.
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderSkeletonLoader;

impl Loader for RenderSkeletonLoader {
    type Asset = RenderSkeleton;

    fn load(&self, bytes: &[u8], dependencies: &[AssetId]) -> Result<RenderSkeleton> {
        let skeleton = RenderSkeleton::decode(bytes)?;
        held("render skeleton", dependencies, [])?;
        Ok(skeleton)
    }
}

/// A joint's place in 64-bit floats: the turn's rows and the translation.
#[derive(Clone, Copy)]
struct Place {
    turn: [[f64; 3]; 3],
    translation: [f64; 3],
}

impl Place {
    /// The place `pose` gives, its rotation made unit in 64-bit floats.
    fn of(pose: JointPose) -> Self {
        let [x, y, z, w] = pose.rotation.map(f64::from);
        let length = (x * x + y * y + z * z + w * w).sqrt();
        let [x, y, z, w] = [x / length, y / length, z / length, w / length];
        Self {
            turn: [
                [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
                [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
                [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
            ],
            translation: pose.translation.map(f64::from),
        }
    }

    /// `child` placed in the space of `self`.
    fn compose(self, child: Self) -> Self {
        let turn = core::array::from_fn(|row| {
            core::array::from_fn(|column| {
                (0..3).map(|k| self.turn[row][k] * child.turn[k][column]).sum()
            })
        });
        let translation = core::array::from_fn(|row| {
            (0..3).map(|k| self.turn[row][k] * child.translation[k]).sum::<f64>()
                + self.translation[row]
        });
        Self { turn, translation }
    }

    /// Whether `inverse` inverts the place: their product the identity within
    /// [`BIND_TOLERANCE`].
    fn binds(&self, inverse: &BoneTransform) -> bool {
        let reach = 1.0 + self.translation.iter().fold(0.0_f64, |most, c| most.max(c.abs()));
        let entry = |row: usize, column: usize| f64::from(inverse.rows[row][column]);
        (0..3).all(|row| {
            (0..4).all(|column| {
                let mut product: f64 = (0..3).map(|k| self.turn[row][k] * entry(k, column)).sum();
                let (one, tolerance) = if column == 3 {
                    product += self.translation[row];
                    (0.0, BIND_TOLERANCE * reach)
                } else {
                    (if row == column { 1.0 } else { 0.0 }, BIND_TOLERANCE)
                };
                (product - one).abs() <= tolerance
            })
        })
    }
}
