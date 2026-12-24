//! The interface the renderer's three cooked shaders are written against: the scatter's
//! compute stage and the triangle pass's vertex and fragment stages. `README.md`, "The
//! shader interface", is the full statement; the numbers both sides must agree on are the
//! constants here. [`Renderer::new`](crate::Renderer::new) holds each cooked shader's
//! reflection to them as far as the cooked format carries it: the stage, the push block's
//! bytes, the heap, the constants, the inputs and the outputs, and the scatter's workgroup,
//! which the format carries as `CookedShader::workgroup`.
//!
//! Every buffer is read through a device address in the pass's push-constant block, and
//! a shader reads `SV_VulkanVertexID` and `SV_VulkanInstanceID`
//! (`crates/rhi-api/README.md`, "Pipelines and the cooked shader format").

use lactose_rhi_api::{CookedShader, Format};

/// The scatter's workgroup size: a compute stage of `local_size (64, 1, 1)`. A dispatch
/// of `n` entries runs `ceil(n / 64)` groups, and an invocation whose index is `n` or more
/// does nothing.
///
/// `CookedShader::workgroup` carries the size, and `Renderer::new` refuses a scatter whose
/// workgroup is not `(SCATTER_GROUP, 1, 1)`; on native Metal the backend passes it with each
/// dispatch.
pub const SCATTER_GROUP: u32 = 64;

/// The bytes of the scatter's push-constant block: the addresses of the place stream (0),
/// the turn stream (8), the base stream (16), the region's first row (24) and the
/// dispatch's first entry (32), the dispatch's entry count as a `u32` (40), and four bytes
/// of zero (44).
pub const SCATTER_PUSH_BYTES: u32 = 48;

/// The bytes of the triangle pass's push-constant block, which its vertex stage
/// declares: the addresses of the place stream (0), the turn stream (8), the camera
/// buffer (16) and the triangle's first vertex (24), the frame's fraction as an `f32`
/// (32), and four bytes of zero (36). The fragment stage reads nothing of it, and its
/// cooked block is zero bytes or this.
pub const TRIANGLE_PUSH_BYTES: u32 = 40;

/// The id of the vertex stage's one specialisation constant: the cell size in metres, an
/// `f32` of four bytes, which the renderer sets to `RenderPosition::CELL_SIZE` when it
/// makes the pipeline, so that the shader's cell is the host's by construction.
pub const CELL_SIZE_CONSTANT: u32 = 0;

/// The built-in triangle every instance is drawn as at milestone 2, in the instance's own
/// space, in metres: three vertices of three `f32` each, twelve bytes a vertex, in a
/// buffer the vertex stage reads through its address by `SV_VulkanVertexID`. Anticlockwise
/// seen from `+Z`; the pipeline culls neither face.
pub const TRIANGLE: [[f32; 3]; 3] = [[0.0, 0.5, 0.0], [-0.5, -0.5, 0.0], [0.5, -0.5, 0.0]];

/// The colours of the triangle pass: the fragment stage writes `PALETTE[slot % 7]`, each
/// channel divided by 255, to colour attachment zero, where `slot` is
/// `SV_VulkanInstanceID` handed on from the vertex stage without interpolation. No entry
/// is the clear colour, so a readback tells a drawn pixel from an empty one, and seven
/// instances in the first seven slots are seven colours.
pub const PALETTE: [[u8; 4]; 7] = [
    [255, 0, 0, 255],
    [0, 255, 0, 255],
    [0, 0, 255, 255],
    [255, 255, 0, 255],
    [255, 0, 255, 255],
    [0, 255, 255, 255],
    [255, 255, 255, 255],
];

/// What the triangle pass clears its colour target to: opaque black.
pub const CLEAR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// The cooked shaders the renderer makes its pipelines from, and the format of the
/// target they draw into. Each is one the cooker wrote for the device's backend, decoded
/// by the caller with `CookedShader::decode`; the renderer opens no file.
#[derive(Clone, Copy, Debug)]
pub struct Shaders<'a> {
    /// The scatter: a compute stage with a push block of [`SCATTER_PUSH_BYTES`], no heap
    /// and no specialisation constant, cooked at a workgroup of [`SCATTER_GROUP`].
    pub scatter: &'a CookedShader,
    /// The triangle pass's vertex stage: a push block of [`TRIANGLE_PUSH_BYTES`], no
    /// heap, and the one constant [`CELL_SIZE_CONSTANT`].
    pub vertex: &'a CookedShader,
    /// The triangle pass's fragment stage: a push block of zero bytes or of
    /// [`TRIANGLE_PUSH_BYTES`], no heap, no constant, no input attachment, and colour
    /// attachment zero as its one output.
    pub fragment: &'a CookedShader,
    /// The format of the colour target every frame's [`FrameView`](crate::FrameView)
    /// names. The fragment stage writes values a `Rgba8Unorm` target holds exactly.
    pub target: Format,
}

// The GPU scene's stages (`README.md`, "The scene's shader interface"). **Status: facade.**
// The numbers are final; the shaders are `scene-impl`'s (`tag`, `vacate`), `cull`'s (`reset`,
// `cull`, `finish`, `compact`) and `skin`'s. The geometry pass's stages are below, over the
// block [`GEOMETRY_PUSH_BYTES`] fixes.

/// The most triangles a cluster has, and the compaction's workgroup size: a compute stage
/// of `local_size (64, 1, 1)`, one workgroup for an entry and one invocation for a
/// triangle of its cluster.
pub const CLUSTER_TRIANGLES: u32 = 64;

/// The most vertices a cluster has: `2^INDEX_VERTEX_BITS`. The vertex pool and the
/// skinning pre-pass's output each end with this many vertices no mesh holds, so that a
/// local index a cook never wrote reads a vertex and no other buffer.
pub const CLUSTER_VERTICES: u32 = 128;

/// The bits of a compacted index that name a vertex of its cluster. The bits above name
/// the entry (`DrawEntry::index`).
pub const INDEX_VERTEX_BITS: u32 = 7;

/// The most entries an entry table holds, so that no compacted index is `u32::MAX`:
/// `2^(32 - INDEX_VERTEX_BITS) - 1`.
pub const ENTRIES_MAX: u32 = (1 << (32 - INDEX_VERTEX_BITS)) - 1;

/// The cull's workgroup size: a compute stage of `local_size (64, 1, 1)`, one invocation
/// for a slot. The group sums its demands in shared memory and makes one atomic add for
/// the entries and one for each pipeline it has a triangle in (decision 5.6).
pub const CULL_GROUP: u32 = 64;

/// The width of the compaction's dispatch in workgroups. The finish writes the counts
/// `(COMPACT_ROW, max(1, ceil(n / COMPACT_ROW)), 1)` for `n` placed entries, so that
/// neither exceeds 65535, the least `Capabilities::compute_groups`, at
/// [`ENTRIES_MAX`]; the workgroup `(x, y)` compacts entry `y * COMPACT_ROW + x` and does
/// nothing where that is `n` or more.
pub const COMPACT_ROW: u32 = 1024;

/// The skinning pre-pass's workgroup size: a compute stage of `local_size (64, 1, 1)`, one
/// invocation for a vertex.
pub const SKIN_GROUP: u32 = 64;

/// The bytes of the tag dispatch's push-constant block: the address of the place stream's
/// first line (0), the address of the dispatch's first [`TagEntry`](crate::TagEntry) (8),
/// the dispatch's entry count as a `u32` (16), and four bytes of zero (20). A stage of
/// workgroup `(SCATTER_GROUP, 1, 1)`.
pub const TAG_PUSH_BYTES: u32 = 24;

/// The bytes of the vacate dispatch's push-constant block: the address of the place
/// stream's first line (0), the run's first slot (8) and its length (12), each a `u32`. A
/// stage of workgroup `(SCATTER_GROUP, 1, 1)`.
pub const VACATE_PUSH_BYTES: u32 = 16;

/// The bytes of the reset dispatch's push-constant block: the address of the counters (0).
/// A stage of workgroup `(1, 1, 1)`, dispatched as one group.
pub const RESET_PUSH_BYTES: u32 = 8;

/// The bytes of the cull dispatch's push-constant block: the addresses of the view (0),
/// the place stream (8), the mesh table (16), the cluster table (24), the counters (32)
/// and the entry table (40); the dispatch's first slot (48) and slot count (52), each a
/// `u32`; the frame's fraction as an `f32` (56); the entry table's capacity as a `u32`
/// (60). A stage of workgroup `(CULL_GROUP, 1, 1)`.
pub const CULL_PUSH_BYTES: u32 = 64;

/// The bytes of the finish dispatch's push-constant block: the addresses of the counters
/// (0), the range table (8) and the arguments (16); the entry table's capacity as a `u32`
/// (24), and four bytes of zero (28). A stage of workgroup `(1, 1, 1)`, dispatched as one
/// group.
pub const FINISH_PUSH_BYTES: u32 = 32;

/// The bytes of the compaction's push-constant block: the addresses of the entry table
/// (0), the cluster table (8), the index pool (16), the range table (24), the compacted
/// buffer (32) and the counters (40); the entry table's capacity as a `u32` (48), and four
/// bytes of zero (52). A stage of workgroup `(CLUSTER_TRIANGLES, 1, 1)`.
pub const COMPACT_PUSH_BYTES: u32 = 56;

/// The head of the geometry pass's push-constant block, which every pipeline's vertex
/// stage declares: the addresses of the view (0), the entry table (8), the place stream
/// (16), the turn stream (24), the vertices (32), the cluster table (40) and the material
/// table (48); the frame's fraction as an `f32` (56), and four bytes of zero (60). The
/// vertices are the vertex pool's, or the skinning pre-pass's output for a pipeline with
/// `Pipeline::SKINNED`. Every stage of the G-buffer and depth-only pass types declares
/// this block and no more; a forward fragment stage's goes on
/// ([`FORWARD_PUSH_BYTES`]).
pub const GEOMETRY_PUSH_BYTES: u32 = 64;

/// The bytes of the skinning pre-pass's push-constant block: the addresses of the vertex
/// pool (0), the skin pool (8), the frame's palettes (16) and the pre-pass's output (24);
/// then, each a `u32`, the dispatch's first vertex in the vertex pool (32), in the skin
/// pool (36) and in the output (40), its first palette record (44), its vertex count (48),
/// and four bytes of zero (52). A stage of workgroup `(SKIN_GROUP, 1, 1)`.
pub const SKIN_PUSH_BYTES: u32 = 56;

// The geometry pass's and the lighting's stages (`README.md`, "The G-buffer's shader
// interface"). **Status: facade.** The numbers are final; the G-buffer's two stages are
// `cull`'s and the rest are `lighting`'s.

/// The id of the specialisation constant every stage of the three pass types declares: the
/// pipeline's axes, `Pipeline::index`, a `u32`. The renderer makes each pass type's sixteen
/// pipelines from one cooked vertex stage and one cooked fragment stage by setting it, so a
/// stage tests an axis as a constant and a driver compiles the branch away.
pub const AXES_CONSTANT: u32 = 1;

/// The bytes of a forward fragment stage's push-constant block: the geometry pass's head,
/// then the addresses of the region's light buffer (64) and of the bin table (72), and the
/// target's width (80) and height (84) in pixels, each a `u32`, by which the stage finds
/// its pixel's bin. Nothing binds a forward pipeline at milestone 3.
pub const FORWARD_PUSH_BYTES: u32 = 88;

/// The binning's workgroup size: a compute stage of `local_size (64, 1, 1)`, one invocation
/// for a bin. The dispatch is `(ceil(LightBin::COUNT / 64), 1, 1)`, which is `(216, 1, 1)`.
pub const BIN_GROUP: u32 = 64;

/// The bytes of the binning's push-constant block: the addresses of the view (0), the
/// region's light buffer (8), the bin table (16) and the cull's counters (24).
pub const BIN_PUSH_BYTES: u32 = 32;

/// The bytes of the lighting stage's push-constant block, which its fragment stage
/// declares: the addresses of the view (0), the region's light buffer (8) and the bin
/// table (16), and the target's width (24) and height (28) in pixels, each a `u32`. The
/// renderer pushes all of it before the lighting's draw, whatever the draws before left.
pub const LIGHTING_PUSH_BYTES: u32 = 32;

/// The cooked compute stages a renderer with a GPU scene is made from, beside
/// [`Shaders`]. Each is held to its push block's size, to no heap and no constant, and to
/// its workgroup, as [`Shaders::scatter`] is.
#[derive(Clone, Copy, Debug)]
pub struct SceneShaders<'a> {
    /// The tag dispatch of the scatter's pass: a push block of [`TAG_PUSH_BYTES`].
    pub tag: &'a CookedShader,
    /// The vacate dispatch of the scatter's pass: a push block of [`VACATE_PUSH_BYTES`].
    pub vacate: &'a CookedShader,
    /// The skinning pre-pass: a push block of [`SKIN_PUSH_BYTES`]. With `None` the frame
    /// has no pre-pass and no instance of a mesh with bones is drawn.
    pub skin: Option<&'a CookedShader>,
    /// The cull and the compaction. With `None` the frame has neither, and the triangle
    /// pass draws every live slot, static slots among them, as milestone 2 drew them.
    pub cull: Option<CullShaders<'a>>,
}

/// The four stages of the cull's two passes.
#[derive(Clone, Copy, Debug)]
pub struct CullShaders<'a> {
    /// The cull pass's first dispatch: a push block of [`RESET_PUSH_BYTES`].
    pub reset: &'a CookedShader,
    /// The cull: a push block of [`CULL_PUSH_BYTES`].
    pub cull: &'a CookedShader,
    /// The cull pass's last dispatch: a push block of [`FINISH_PUSH_BYTES`].
    pub finish: &'a CookedShader,
    /// The compaction: a push block of [`COMPACT_PUSH_BYTES`].
    pub compact: &'a CookedShader,
}
