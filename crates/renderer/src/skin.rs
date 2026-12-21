//! The skinning pre-pass's input and rule (architecture section 12.4): a palette of bone
//! transforms for an instance, and what the pre-pass writes for one vertex, stated as a
//! function of the host.
//!
//! **Status: built.** `README.md`, "Skinning", is the full statement.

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
        let mut bytes = [0; 48];
        let (words, _) = bytes.as_chunks_mut::<4>();
        for (out, value) in words.iter_mut().zip(self.rows.iter().flatten()) {
            *out = value.to_le_bytes();
        }
        bytes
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
    /// An influence of weight zero adds nothing, whichever joint it names.
    ///
    /// A device's shader may fuse, reorder and approximate the operations (Metal compiles
    /// it with fast math), so the pre-pass's output equals this within a bound, not bit for
    /// bit. Of each position component, `32 · 2^-24 · S`, where `S` is the sum over the
    /// influences of `w[i]` times the absolute values of that component's three products
    /// and translation. Of each normal component, `48 · 2^-24 · |N| / |n|`, where `n` is the
    /// summed normal before it is divided and `N` the vector whose components are the
    /// same sums of absolute values. Where `|N|` is zero the normal is the vertex's own on
    /// both; a vertex whose `|n|` is below `2^-12 · |N|`, zero among them, is left out, since
    /// its fallback may go either way. `README.md`, "Skinning", derives both.
    ///
    /// # Panics
    ///
    /// Where a joint with a weight above zero is not in `palette`.
    #[must_use]
    pub fn apply(&self, vertex: &Vertex, palette: &[BoneTransform]) -> Vertex {
        let mut position = [0.0_f32; 3];
        let mut normal = [0.0_f32; 3];
        for (&joint, &weight) in self.joints.iter().zip(&self.weights) {
            if weight == 0 {
                continue;
            }
            let bone = palette.get(usize::from(joint)).expect("a weighted joint is in the palette");
            let w = f32::from(weight) / 255.0;
            for (row, (p, n)) in bone.rows.iter().zip(position.iter_mut().zip(&mut normal)) {
                let [a, b, c, t] = *row;
                let [x, y, z] = vertex.position;
                *p += w * (a * x + b * y + c * z + t);
                let [x, y, z] = vertex.normal;
                *n += w * (a * x + b * y + c * z);
            }
        }
        let [x, y, z] = normal;
        let length = (x * x + y * y + z * z).sqrt();
        let normal = if length == 0.0 { vertex.normal } else { normal.map(|n| n / length) };
        Vertex { position, normal, uv: vertex.uv }
    }
}
