//! The skinning pre-pass's input and rule (architecture section 12.4): a palette of bone
//! transforms for an instance, and what the pre-pass writes for one vertex, stated as a
//! function of the host.
//!
//! **Status: facade.** `README.md`, "Skinning", is the full statement; the bodies are
//! `skin`'s.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: every deciding body is `todo!()`; `skin` removes this with the module's \
              last one"
)]

use crate::records::{SkinVertex, Vertex};

/// One bone of a palette: the affine transform that takes a vertex of the mesh at rest to
/// where the bone carries it, in the mesh's own space. A palette has one for each of its
/// mesh's bones, in the order the mesh's skin names them.
///
/// 48 bytes, little-endian: twelve `f32`, the three rows of a 3 by 4 matrix, each row its
/// three coefficients then its translation.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BoneTransform {
    /// The rows: a position `p` moves to `(dot(rows[0].xyz, p) + rows[0].w, ...)`.
    pub rows: [[f32; 4]; 3],
}

impl BoneTransform {
    /// The bytes of a bone, and the palette buffer's stride.
    pub const BYTES: u32 = 48;

    /// The transform that moves nothing.
    pub const IDENTITY: Self =
        Self { rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]] };

    /// The bone's bytes, as the palette buffer holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 48] {
        todo!()
    }
}

impl SkinVertex {
    /// What the pre-pass writes for `vertex` under `palette`, in 32-bit floats:
    ///
    /// - `w[i] = weights[i] / 255`, and `b[i] = palette[joints[i]]`.
    /// - The position is the sum over the four influences, in order, of `w[i] * (b[i]
    ///   applied to the position)`, where applying takes each row's three products summed
    ///   left to right, then the translation.
    /// - The normal is the same sum with the translation left out, divided by its length;
    ///   where that length is zero, the vertex's own normal.
    /// - The texture coordinate is the vertex's.
    ///
    /// A device's shader may fuse or reorder the operations, so the pre-pass's output
    /// equals this within a bound `skin`'s test states, not bit for bit.
    ///
    /// # Panics
    ///
    /// Where a joint with a weight above zero is not in `palette`.
    #[must_use]
    pub fn apply(&self, vertex: &Vertex, palette: &[BoneTransform]) -> Vertex {
        todo!()
    }
}
