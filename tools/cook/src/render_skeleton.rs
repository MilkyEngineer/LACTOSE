//! The render skeleton kind (`README.md`, "The render skeleton kind"): the joints of the skin
//! a source's mesh nodes name, in the skin's order, each with its parent joint, its rest and
//! its inverse bind transform, as `lactose-presentation`'s `RenderSkeleton`.

use std::collections::BTreeMap;

use lactose_core::{Error, ErrorKind, Result};
use lactose_presentation::{JointPose, RenderJoint, RenderSkeleton};
use lactose_renderer::BoneTransform;

use crate::geometry::SkinSource;
use crate::gltf::{Document, Hierarchy};
use crate::mesh::Places;
use crate::space::{Affine, Pose, to_engine_frame, turn_to_engine_frame};

/// The ending of a cooked render skeleton's name, in place of the source's `.gltf`.
pub(crate) const RENDER_SKELETON: &str = ".render-skeleton";

/// The skin's joints as the render clips' reading needs them, beside the skeleton.
pub(crate) struct Joints {
    /// Each joint's node, in the skin's order.
    pub(crate) nodes: Vec<usize>,
    /// Each node's joint index, for the nodes that are joints.
    pub(crate) index: BTreeMap<usize, usize>,
    /// Of a top joint, the composition of every node above it, in the source's root space;
    /// `None` for a joint with a parent joint.
    pub(crate) above: Vec<Option<Pose>>,
    /// Each joint's own transform, as the source writes it.
    pub(crate) local: Vec<Pose>,
}

impl Joints {
    /// `pose`, a sample of joint `joint`'s own transform, as the kinds hold it: a top joint's
    /// composed with the nodes above it and turned to the engine's frame.
    pub(crate) fn placed(&self, joint: usize, pose: Pose) -> Pose {
        match self.above[joint] {
            None => pose,
            Some(above) => to_engine_frame(above.compose(pose)),
        }
    }

    /// The length of joint `joint`'s link at `pose`, a sample of its own transform: its
    /// pivot's distance from its parent joint's pivot, or a top joint's from the origin.
    pub(crate) fn link(&self, joint: usize, pose: Pose) -> f64 {
        let [x, y, z] = match self.above[joint] {
            None => pose.translation,
            Some(above) => above.compose(pose).translation,
        };
        (x * x + y * y + z * z).sqrt()
    }
}

/// The render skeleton of the skin `skin`, `index` in the source's skins, which the mesh
/// nodes name: refused, naming the node, for a joint listed twice, a joint listed before its
/// parent joint, and a node that is not a joint between a joint and its nearest joint above.
/// Each node composed is held to the glTF reader's rules (`Document::local`).
pub(crate) fn read(
    document: &Document,
    hierarchy: &Hierarchy,
    skin: &SkinSource,
    index: usize,
) -> Result<(RenderSkeleton, Joints)> {
    let mut joints = Joints {
        nodes: skin.joints.clone(),
        index: BTreeMap::new(),
        above: Vec::with_capacity(skin.joints.len()),
        local: Vec::with_capacity(skin.joints.len()),
    };
    for (joint, &node) in skin.joints.iter().enumerate() {
        if joints.index.insert(node, joint).is_some() {
            return Err(document.refuse(node, format!("listed twice in skin {index}'s joints")));
        }
    }
    let mut places = Places::new(document, hierarchy);
    let mut rendered = Vec::with_capacity(skin.joints.len());
    for (joint, &node) in skin.joints.iter().enumerate() {
        let local = document.local(node)?;
        // The nodes from the joint's parent up to its nearest joint above, or to the top.
        let mut between = Vec::new();
        let mut at = hierarchy.parent(node);
        let parent = loop {
            let Some(above) = at else { break None };
            if let Some(&parent) = joints.index.get(&above) {
                break Some(parent);
            }
            between.push(above);
            at = hierarchy.parent(above);
        };
        let (parent, above) = match parent {
            Some(parent) => {
                if let Some(&first) = between.first() {
                    return Err(Error::new(
                        ErrorKind::Unsupported,
                        format!(
                            "{}: not a joint of skin {index}, between its joint {} and the \
                             joint above it, {}: make it a joint, or apply it to its child",
                            document.label(first),
                            document.label(node),
                            document.label(joints.nodes[parent])
                        ),
                    ));
                }
                if parent > joint {
                    return Err(Error::new(
                        ErrorKind::Unsupported,
                        format!(
                            "{}: listed in skin {index}'s joints before its parent joint {}: \
                             list each joint after its parent",
                            document.label(node),
                            document.label(joints.nodes[parent])
                        ),
                    ));
                }
                (Some(parent), None)
            }
            None => {
                let mut above = Pose::IDENTITY;
                for &node in between.iter().rev() {
                    above = above.compose(document.local(node)?);
                }
                (None, Some(above))
            }
        };
        joints.above.push(above);
        joints.local.push(local);
        let rest = narrowed(joints.placed(joint, local));
        let world = places.world(node)?;
        let inverse_bind = inverse_in_engine_frame(world);
        // Below `Mesh::BONES_MAX`, 256, as the mesh kind's reading holds the skin.
        let parent = parent.map(|parent| parent as u16);
        rendered.push(RenderJoint { parent, rest, inverse_bind });
    }
    Ok((RenderSkeleton { joints: rendered }, joints))
}

/// `pose` as a kind holds it: its rotation made unit in 64-bit floats, and every value
/// narrowed once, a negative zero written as positive.
pub(crate) fn narrowed(pose: Pose) -> JointPose {
    let [x, y, z, w] = pose.rotation;
    let length = (x * x + y * y + z * z + w * w).sqrt();
    JointPose {
        translation: pose.translation.map(narrow),
        rotation: pose.rotation.map(|c| narrow(c / length)),
    }
}

/// `value` narrowed once to an `f32`, a negative zero written as positive.
pub(crate) fn narrow(value: f64) -> f32 {
    let narrowed = value as f32;
    if narrowed == 0.0 { 0.0 } else { narrowed }
}

/// The inverse of the place `world`, in the source's root space, turned half a turn to the
/// engine's frame: the linear part's inverse is its adjugate over its determinant, whose rows
/// are the crosses of its columns, and the translation is the inverse applied to the place's,
/// negated. In 64-bit floats, narrowed once.
fn inverse_in_engine_frame(world: Affine) -> BoneTransform {
    let [x, y, z, t] = world.columns.map(turn_to_engine_frame);
    let determinant = dot(x, cross(y, z));
    let rows = [cross(y, z), cross(z, x), cross(x, y)].map(|row| row.map(|c| c / determinant));
    BoneTransform {
        rows: rows.map(|row| {
            let [a, b, c] = row.map(narrow);
            [a, b, c, narrow(-dot(row, t))]
        }),
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
