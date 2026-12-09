//! The GPU scene's records (architecture section 12.4; the milestone 3 plan, decisions 5.6
//! and 5.7): what each persistent buffer holds for one instance, mesh, cluster or material,
//! and what the cull leaves for the compaction and the vertex stage, in the bytes the
//! shaders read. `README.md`, "The scene's shader interface", states each layout once for the
//! host and for Slang;
//! the constants here are the sizes and flags both sides agree on.
//!
//! [`SceneInstance`] holds the scatter's rule over the three streams that replaced
//! milestone 2's instance record (D161; `README.md`, "The swap").

use lactose_math::render::RenderPosition;
use lactose_present_api::RenderTransform;

use crate::cooked::StaticInstance;
use crate::scatter::{CellTransform, ScatterEntry, StagingRow, word};
use crate::slots::Slot;

/// One of the sixteen pipelines of a pass type (architecture section 12.5): the material
/// axes a cluster is drawn under, as four bits. The cull bins by it, and each pipeline has
/// a range of the compacted index buffer and one indexed indirect draw.
///
/// Milestone 3 draws the G-buffer's sixteen and no other pass type (decision 5.8).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Pipeline(u32);

impl Pipeline {
    /// The pipelines of one pass type, and the bins of the cull.
    pub const COUNT: usize = 16;
    /// The fragment stage discards below the material's alpha cut-off.
    pub const ALPHA_TESTED: u32 = 1;
    /// Neither face is culled, and a back face is shaded with its normal turned.
    pub const TWO_SIDED: u32 = 2;
    /// The vertex stage reads the skinning pre-pass's output and not the vertex pool. Set
    /// on every part of a mesh that has bones and on no part of one that has none.
    pub const SKINNED: u32 = 4;
    /// The vertex stage deforms the vertex (foliage). The bit is binned and drawn; the
    /// deformation itself is not milestone 3's.
    pub const VERTEX_DEFORMED: u32 = 8;

    /// The pipeline of `axes`, a union of the four bits, or `None` for a bit beyond them.
    #[must_use]
    pub const fn new(axes: u32) -> Option<Self> {
        if axes < Self::COUNT as u32 { Some(Self(axes)) } else { None }
    }

    /// The axes, which are also the pipeline's index among its pass type's sixteen: the
    /// number a part and a cluster record carry, and the index of its counters, its range
    /// and its draw's arguments.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }

    /// Whether the pipeline has `axis`, one of the four bits.
    #[must_use]
    pub const fn has(self, axis: u32) -> bool {
        self.0 & axis != 0
    }
}

/// A slot's line of the place stream: everything the cull reads of an instance, in 64
/// bytes (decision 5.7), and with [`InstanceTurn`] everything the vertex stage reads.
///
/// 64 bytes, little-endian: the previous position's cell as three `i32` (0) and offset as
/// three `f32` (12), the current position's cell (24) and offset (36), the scale (48), the
/// mesh (52), the flags (56) and the skin (60). The stream has one line for each slot,
/// dynamic slots first; the bytes of a line nothing has written are undefined.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct InstancePlace {
    /// Where the instance's origin is at fraction zero.
    pub previous: RenderPosition,
    /// Where it is at fraction one. A static instance's two positions are equal.
    pub current: RenderPosition,
    /// The uniform scale a vertex of the mesh is multiplied by before it is turned, above
    /// zero. One for every instance that came through extract or the remote upload: no
    /// row carries a scale.
    pub scale: f32,
    /// The index of the instance's [`MeshRecord`] in the mesh table, or
    /// [`NO_MESH`](Self::NO_MESH) while its mesh is not resident.
    pub mesh: u32,
    /// [`LIVE`](Self::LIVE), or zero.
    pub flags: u32,
    /// For an instance of a mesh with bones, the index of its first vertex in the
    /// skinning pre-pass's output, or [`NO_SKIN`](Self::NO_SKIN) until a palette of its
    /// own has been skinned. [`NO_SKIN`](Self::NO_SKIN) for every other instance.
    pub skin: u32,
}

impl InstancePlace {
    /// The bytes of a line, and the place stream's stride.
    pub const BYTES: u32 = 64;

    /// An instance holds the slot. Neither the cull nor the triangle pass draws a line
    /// without it.
    pub const LIVE: u32 = 1;

    /// The mesh of an instance whose mesh is not resident. The cull passes it over; the
    /// triangle pass, which reads no mesh, draws it.
    pub const NO_MESH: u32 = u32::MAX;

    /// The skin of an instance with nothing in the pre-pass's output.
    pub const NO_SKIN: u32 = u32::MAX;

    /// Reads a line from the bytes a readback of the place stream returned.
    #[must_use]
    pub fn from_bytes(bytes: &[u8; 64]) -> Self {
        let at = |i: usize| word(&bytes[4 * i..4 * i + 4]);
        let position = |first: usize| RenderPosition {
            cell: core::array::from_fn(|i| at(first + i).cast_signed()),
            offset: core::array::from_fn(|i| f32::from_bits(at(first + 3 + i))),
        };
        Self {
            previous: position(0),
            current: position(6),
            scale: f32::from_bits(at(12)),
            mesh: at(13),
            flags: at(14),
            skin: at(15),
        }
    }

    /// The line's bytes, as the stream holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 64] {
        let position = |p: &RenderPosition| {
            let cell = p.cell.map(i32::cast_unsigned);
            let offset = p.offset.map(f32::to_bits);
            [cell[0], cell[1], cell[2], offset[0], offset[1], offset[2]]
        };
        let tail = [self.scale.to_bits(), self.mesh, self.flags, self.skin];
        let words = position(&self.previous).into_iter().chain(position(&self.current)).chain(tail);
        let mut bytes = [0; 64];
        put_words(&mut bytes, words);
        bytes
    }

    /// Where the instance's origin is drawn at `fraction` for a camera in `cell`, in
    /// metres from the cell's centre, in 32-bit floats: each position relative to the
    /// cell's centre, `RenderPosition::relative_to(cell)`, then `p + (c - p) * fraction`
    /// on each axis, each operation rounded once and none contracted.
    ///
    /// The one statement of the centre: the cull's sphere is centred on it and the vertex
    /// stage draws about it, so an instance is never culled by a position it is not drawn
    /// at. It is milestone 2's `InstanceRecord::drawn`'s position.
    #[must_use]
    pub fn centre(&self, fraction: f32, cell: [i32; 3]) -> [f32; 3] {
        let from = self.previous.relative_to(cell);
        let to = self.current.relative_to(cell);
        core::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * fraction)
    }
}

/// A slot's line of the turn stream: the two rotations a frame draws an instance between.
/// The cull never reads it.
///
/// 32 bytes, little-endian: the previous rotation as four `f32`, `x y z w` (0), and the
/// current one (16).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct InstanceTurn {
    /// The rotation at fraction zero.
    pub previous: [f32; 4],
    /// The rotation at fraction one.
    pub current: [f32; 4],
}

impl InstanceTurn {
    /// The bytes of a line, and the turn stream's stride.
    pub const BYTES: u32 = 32;

    /// Reads a line from the bytes a readback of the turn stream returned.
    #[must_use]
    pub fn from_bytes(bytes: &[u8; 32]) -> Self {
        let at = |i: usize| f32::from_bits(word(&bytes[4 * i..4 * i + 4]));
        Self { previous: core::array::from_fn(at), current: core::array::from_fn(|i| at(4 + i)) }
    }

    /// The line's bytes, as the stream holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 32] {
        let mut bytes = [0; 32];
        put_words(&mut bytes, self.previous.into_iter().chain(self.current).map(f32::to_bits));
        bytes
    }

    /// The rotation drawn at `fraction`: `normalize(p + (c' - p) * fraction)`, where `c'`
    /// is the current rotation negated when its dot product with the previous one is
    /// negative. Milestone 2's `InstanceRecord::drawn`'s rotation.
    #[must_use]
    pub fn drawn(&self, fraction: f32) -> [f32; 4] {
        let p = self.previous;
        let mut c = self.current;
        if p[0] * c[0] + p[1] * c[1] + p[2] * c[2] + p[3] * c[3] < 0.0 {
            c = c.map(|component| -component);
        }
        let q: [f32; 4] = core::array::from_fn(|i| p[i] + (c[i] - p[i]) * fraction);
        let length = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        q.map(|component| component / length)
    }
}

/// One slot's three records, as the host states the scatter's rule and the vertex stage's
/// over them: the place line, the turn line and, for a dynamic slot, the base, a
/// placement of 40 bytes in a stream of its own that the scatter alone reads and writes.
///
/// Milestone 2's instance record, split so that the cull reads one line of it (`README.md`,
/// "The swap"); the rule is unchanged.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SceneInstance {
    /// The slot's place line.
    pub place: InstancePlace,
    /// The slot's turn line.
    pub turn: InstanceTurn,
    /// The placement the slot held as current when its instance's first write of the
    /// current tick was scattered. A static slot has none: the base stream has a line for
    /// each dynamic slot alone.
    pub base: RenderTransform,
}

impl SceneInstance {
    /// The bytes of a base, and the base stream's stride: a placement's 40.
    pub const BASE_BYTES: u32 = 40;

    /// What the scatter does to the slot for an entry whose flags are `entry` and whose
    /// row is `row`, when `entry` is not [`ScatterEntry::FREE`], with the positions in the
    /// place line and the rotations in the turn line:
    ///
    /// 1. with [`ScatterEntry::TAKE_BASE`], the base becomes the current placement;
    /// 2. the previous placement becomes the base when `entry` has
    ///    [`ScatterEntry::HAS_BASE`] and `row` has no [`StagingRow::NO_INTERPOLATE`], and
    ///    the row's otherwise;
    /// 3. the current placement becomes the row's, and the place's flags become
    ///    [`InstancePlace::LIVE`].
    ///
    /// The base is never set to the row's. The mesh, the skin and the scale are left as
    /// they were: a [`TagEntry`] writes them. The scatter shader is this function, run
    /// once for each entry of a dispatch, in no order: no two entries of a dispatch name
    /// one slot.
    pub fn scatter(&mut self, entry: u32, row: &StagingRow) {
        if entry & ScatterEntry::TAKE_BASE != 0 {
            self.base =
                RenderTransform { position: self.place.current, rotation: self.turn.current };
        }
        let from_base =
            entry & ScatterEntry::HAS_BASE != 0 && row.flags & StagingRow::NO_INTERPOLATE == 0;
        let previous = if from_base { self.base } else { row.transform };
        self.place.previous = previous.position;
        self.turn.previous = previous.rotation;
        self.place.current = row.transform.position;
        self.turn.current = row.transform.rotation;
        self.place.flags = InstancePlace::LIVE;
    }

    /// What the scatter does to the slot for a [`ScatterEntry::FREE`] entry, and what a released
    /// block's run is cleared with: the place's flags become zero and nothing else
    /// changes.
    pub fn free(&mut self) {
        self.place.flags = 0;
    }

    /// What the scatter's tag dispatch does to the slot: the place's mesh, skin and scale
    /// become the entry's, and nothing else changes.
    pub fn tag(&mut self, entry: &TagEntry) {
        self.place.mesh = entry.mesh;
        self.place.skin = entry.skin;
        self.place.scale = entry.scale;
    }

    /// What an arrival writes for a block's instance whose mesh's record is at `mesh`:
    /// both positions the instance's, both rotations its rotation, its scale, `mesh`,
    /// [`InstancePlace::LIVE`] and [`InstancePlace::NO_SKIN`]. The base is the instance's
    /// placement and is written nowhere.
    #[must_use]
    pub fn of_static(instance: &StaticInstance, mesh: u32) -> Self {
        let placement = instance.transform;
        Self {
            place: InstancePlace {
                previous: placement.position,
                current: placement.position,
                scale: instance.scale,
                mesh,
                flags: InstancePlace::LIVE,
                skin: InstancePlace::NO_SKIN,
            },
            turn: InstanceTurn { previous: placement.rotation, current: placement.rotation },
            base: placement,
        }
    }

    /// Where the slot's instance is drawn at `fraction` for a camera in `cell`:
    /// [`InstancePlace::centre`], [`InstanceTurn::drawn`] and the scale. `None` for a
    /// place without [`InstancePlace::LIVE`].
    #[must_use]
    pub fn drawn(&self, fraction: f32, cell: [i32; 3]) -> Option<DrawnInstance> {
        if self.place.flags & InstancePlace::LIVE == 0 {
            return None;
        }
        let transform = CellTransform {
            position: self.place.centre(fraction, cell),
            rotation: self.turn.drawn(fraction),
        };
        Some(DrawnInstance { transform, scale: self.place.scale })
    }
}

/// Where an instance is drawn: a placement relative to the camera's cell, and a scale.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DrawnInstance {
    /// The origin and the rotation.
    pub transform: CellTransform,
    /// The scale.
    pub scale: f32,
}

impl DrawnInstance {
    /// A vertex of the instance's mesh, moved: `transform.apply(vertex * scale)`, the
    /// scale multiplied into each component first.
    #[must_use]
    pub fn apply(&self, vertex: [f32; 3]) -> [f32; 3] {
        self.transform.apply(vertex.map(|component| component * self.scale))
    }
}

/// An entry of a frame's tag batch: the mesh, the skin and the scale a dynamic slot's
/// place line takes. The renderer writes one for a slot whose instance is new, whose mesh
/// changed, came or went, or whose skin was allocated or freed, and none otherwise.
///
/// 16 bytes, little-endian: the slot (0), the mesh (4), the skin (8) and the scale (12).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TagEntry {
    /// The slot whose line is written.
    pub slot: Slot,
    /// The line's mesh: a [`MeshRecord`]'s index, or [`InstancePlace::NO_MESH`].
    pub mesh: u32,
    /// The line's skin, or [`InstancePlace::NO_SKIN`]. An entry that changes the line's
    /// mesh carries [`InstancePlace::NO_SKIN`], or the first vertex of a range of the new
    /// mesh's vertex count that the same frame's pre-pass writes; never the range the old
    /// mesh held.
    pub skin: u32,
    /// The line's scale.
    pub scale: f32,
}

impl TagEntry {
    /// The bytes of an entry.
    pub const BYTES: u32 = 16;

    /// The entry's bytes, as the upload holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 16] {
        let mut bytes = [0; 16];
        put_words(&mut bytes, [self.slot.index(), self.mesh, self.skin, self.scale.to_bits()]);
        bytes
    }
}

/// A mesh's record in the mesh table: what the cull reads of an instance's mesh before it
/// reads a level. The mesh's [`LevelRecord`]s follow it, finest first, and its
/// [`PartRecord`]s follow those; an instance's `mesh` is this record's index.
///
/// 16 bytes, little-endian: the radius as an `f32` (0), the level count (4), the flags
/// (8) and the mesh's first vertex in the vertex pool (12).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MeshRecord {
    /// The radius of a sphere about the mesh's origin that holds every vertex of every
    /// level, in metres at a scale of one; for a mesh with bones, in every pose
    /// (`README.md`, "Cooked kinds").
    pub radius: f32,
    /// The mesh's levels, from one to [`Mesh::LEVELS_MAX`](crate::Mesh::LEVELS_MAX).
    pub levels: u32,
    /// [`SKINNED`](Self::SKINNED), or zero.
    pub flags: u32,
    /// The index of the mesh's first vertex in the vertex pool, which the cull subtracts
    /// from a cluster's first vertex to place it in a skinned instance's output.
    pub vertex_first: u32,
}

impl MeshRecord {
    /// The bytes of a record. A level record and a part record are as long, and the three
    /// share the mesh table.
    pub const BYTES: u32 = 16;

    /// The mesh has bones: its instances are drawn from the skinning pre-pass's output.
    pub const SKINNED: u32 = 1;

    /// The record's bytes, as the table holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 16] {
        let mut bytes = [0; 16];
        put_words(&mut bytes, [self.radius.to_bits(), self.levels, self.flags, self.vertex_first]);
        bytes
    }
}

/// A level of detail's record in the mesh table.
///
/// 16 bytes, little-endian: the switch as an `f32` (0), the index of the level's first
/// part in the mesh table (4), its part count (8) and its cluster count (12).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LevelRecord {
    /// The projected size at and above which the level is drawn
    /// ([`ViewData::cull`](crate::ViewData::cull)).
    pub switch: f32,
    /// The index of the level's first [`PartRecord`] in the mesh table.
    pub part_first: u32,
    /// The level's parts, one for each pipeline it has a cluster in.
    pub parts: u32,
    /// The level's clusters over all its parts: the entries an instance drawn at the
    /// level takes.
    pub clusters: u32,
}

impl LevelRecord {
    /// The bytes of a record.
    pub const BYTES: u32 = 16;

    /// The record's bytes, as the table holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 16] {
        let mut bytes = [0; 16];
        put_words(&mut bytes, [self.switch.to_bits(), self.part_first, self.parts, self.clusters]);
        bytes
    }
}

/// A part's record in the mesh table: the clusters of one level that one pipeline draws.
///
/// 16 bytes, little-endian: the pipeline's index (0), the index of the part's first
/// cluster in the cluster table (4), its cluster count (8) and its triangle count (12).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PartRecord {
    /// The pipeline's index, [`Pipeline::index`].
    pub pipeline: u32,
    /// The index of the part's first [`ClusterRecord`] in the cluster table.
    pub cluster_first: u32,
    /// The part's clusters, which are consecutive in the cluster table.
    pub clusters: u32,
    /// The triangles of all of them: what an instance drawn at the level reserves in the
    /// pipeline's range.
    pub triangles: u32,
}

impl PartRecord {
    /// The bytes of a record.
    pub const BYTES: u32 = 16;

    /// The record's bytes, as the table holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 16] {
        let mut bytes = [0; 16];
        put_words(&mut bytes, [self.pipeline, self.cluster_first, self.clusters, self.triangles]);
        bytes
    }
}

/// A cluster's record in the cluster table: at most
/// [`CLUSTER_TRIANGLES`](crate::shader::CLUSTER_TRIANGLES) triangles over at most
/// [`CLUSTER_VERTICES`](crate::shader::CLUSTER_VERTICES) vertices of its own.
///
/// 24 bytes, little-endian, six `u32`: the first vertex (0), the first index (4), the
/// first triangle within the part (8), the triangle count (12), the material (16) and the
/// pipeline's index (20).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ClusterRecord {
    /// The index of the cluster's first vertex in the vertex pool.
    pub vertex_first: u32,
    /// The index of the cluster's first local index in the index pool, a byte each, three
    /// to a triangle.
    pub index_first: u32,
    /// The triangles of the part's clusters before this one: where the cluster's first
    /// triangle falls in what its instance reserved for the part.
    pub first_triangle: u32,
    /// The cluster's triangles, at least one.
    pub triangles: u32,
    /// The index of the cluster's [`MaterialRecord`] in the material table.
    pub material: u32,
    /// The pipeline's index, its part's.
    pub pipeline: u32,
}

impl ClusterRecord {
    /// The bytes of a record, and the cluster table's stride.
    pub const BYTES: u32 = 24;

    /// The record's bytes, as the table holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 24] {
        let words = [
            self.vertex_first,
            self.index_first,
            self.first_triangle,
            self.triangles,
            self.material,
            self.pipeline,
        ];
        let mut bytes = [0; 24];
        put_words(&mut bytes, words);
        bytes
    }
}

/// An entry of the cull's entry table: one surviving cluster of one instance. The
/// compaction runs one workgroup for each entry, and an index of the compacted buffer names
/// an entry and a vertex of its cluster ([`DrawEntry::index`]).
///
/// 16 bytes, little-endian, four `u32`: the instance's slot (0), the cluster (4), the first
/// vertex (8) and the first triangle (12).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DrawEntry {
    /// The slot of the instance drawn.
    pub instance: u32,
    /// The index of the cluster's [`ClusterRecord`].
    pub cluster: u32,
    /// The index of the vertex the cluster's local index zero names: in the vertex pool,
    /// or, for an instance of a mesh with bones, in the skinning pre-pass's output.
    pub vertex_first: u32,
    /// The cluster's first triangle in its pipeline's range of the compacted buffer,
    /// counted in triangles from the range's start. It may lie at or past the range's
    /// capacity (`README.md`, "The cull's outputs").
    pub first_triangle: u32,
}

impl DrawEntry {
    /// The bytes of an entry, and the entry table's stride.
    pub const BYTES: u32 = 16;

    /// Reads an entry from the bytes a readback of the entry table returned.
    #[must_use]
    pub fn from_bytes(bytes: &[u8; 16]) -> Self {
        let at = |i: usize| word(&bytes[4 * i..4 * i + 4]);
        Self { instance: at(0), cluster: at(1), vertex_first: at(2), first_triangle: at(3) }
    }

    /// The index the compaction writes for vertex `vertex` of the cluster of entry
    /// `entry`: `entry << INDEX_VERTEX_BITS | vertex`, with `vertex` the low seven bits of
    /// the cluster's local index (decision 5.7). The vertex stage draws vertex
    /// `vertex_first + vertex` of the entry's instance.
    ///
    /// The entry table holds at most [`ENTRIES_MAX`](crate::shader::ENTRIES_MAX) entries,
    /// so no index is `u32::MAX`, the value a device may keep for primitive restart.
    #[must_use]
    pub const fn index(entry: u32, vertex: u32) -> u32 {
        entry << crate::shader::INDEX_VERTEX_BITS | vertex & (crate::shader::CLUSTER_VERTICES - 1)
    }

    /// The entry an index of the compacted buffer names.
    #[must_use]
    pub const fn index_entry(index: u32) -> u32 {
        index >> crate::shader::INDEX_VERTEX_BITS
    }

    /// The vertex of its cluster an index of the compacted buffer names.
    #[must_use]
    pub const fn index_vertex(index: u32) -> u32 {
        index & (crate::shader::CLUSTER_VERTICES - 1)
    }
}

/// A material's record in the material table: the standard surface's parameters and the
/// heap slots of its textures (architecture section 12.5's material ID and bindless
/// parameter block). What the fragment stage does with them is `lighting-design`'s.
///
/// 72 bytes, little-endian: the base colour as four `f32` (0), the emissive colour as
/// three (16), the alpha cut-off (28), the metallic factor (32), the roughness factor
/// (36), the normal scale (40), the occlusion strength (44), four texture words (48), the
/// surface (64) and four reserved bytes written as zero (68).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MaterialRecord {
    /// The base colour's factor, linear, `r g b a`.
    pub base_colour: [f32; 4],
    /// The emissive colour's factor, linear.
    pub emissive: [f32; 3],
    /// The alpha below which an alpha-tested pipeline discards.
    pub alpha_cutoff: f32,
    /// The metallic factor.
    pub metallic: f32,
    /// The roughness factor.
    pub roughness: f32,
    /// What the normal texture's `x` and `y` are multiplied by.
    pub normal_scale: f32,
    /// How far the occlusion texture darkens, from zero to one.
    pub occlusion: f32,
    /// A word for each [`TextureUse`](crate::TextureUse), in its order: the heap slot in
    /// the low 24 bits and the sampler's index in the high 8
    /// ([`texture_word`](Self::texture_word)). A use the material has no texture for holds
    /// the renderer's default for it, so a shader samples every use without a branch.
    pub textures: [u32; 4],
    /// Which surface of the cooked switch evaluates the material. Zero, the standard
    /// surface, is the only one milestone 3 has.
    pub surface: u32,
}

impl MaterialRecord {
    /// The bytes of a record, and the material table's stride.
    pub const BYTES: u32 = 72;

    /// The bits of a texture word that hold the heap slot.
    pub const SLOT_BITS: u32 = 24;

    /// A texture word: `slot | sampler << 24`. The renderer refuses a heap whose slots
    /// reach `2^24`, and a sampler's index is below the device's sampler table, which a
    /// pipeline's creation holds to the cooked stages' 64 entries.
    #[must_use]
    pub const fn texture_word(slot: u32, sampler: u32) -> u32 {
        slot | sampler << Self::SLOT_BITS
    }

    /// The record's bytes, as the table holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 72] {
        let factors =
            [self.alpha_cutoff, self.metallic, self.roughness, self.normal_scale, self.occlusion];
        let floats = self.base_colour.into_iter().chain(self.emissive).chain(factors);
        // The surface, then the reserved word, zero.
        let tail = self.textures.into_iter().chain([self.surface, 0]);
        let mut bytes = [0; 72];
        put_words(&mut bytes, floats.map(f32::to_bits).chain(tail));
        bytes
    }
}

/// A vertex of the vertex pool, and of the skinning pre-pass's output: the one vertex
/// format (`README.md`, "The scene's shader interface").
///
/// 32 bytes, little-endian, eight `f32`: the position (0), the normal (12) and the
/// texture coordinate (24).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Vertex {
    /// The position in the mesh's own space, in metres.
    pub position: [f32; 3],
    /// The unit normal in the mesh's own space.
    pub normal: [f32; 3],
    /// The texture coordinate, `u` right and `v` down from the texture's first texel.
    pub uv: [f32; 2],
}

impl Vertex {
    /// The bytes of a vertex, and the stride of the vertex pool and of the pre-pass's
    /// output.
    pub const BYTES: u32 = 32;

    /// Reads a vertex from the bytes a readback returned.
    #[must_use]
    pub fn from_bytes(bytes: &[u8; 32]) -> Self {
        let at = |i: usize| f32::from_bits(word(&bytes[4 * i..4 * i + 4]));
        Self {
            position: core::array::from_fn(at),
            normal: core::array::from_fn(|i| at(3 + i)),
            uv: core::array::from_fn(|i| at(6 + i)),
        }
    }

    /// The vertex's bytes, as a pool holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 32] {
        let floats = self.position.into_iter().chain(self.normal).chain(self.uv);
        let mut bytes = [0; 32];
        put_words(&mut bytes, floats.map(f32::to_bits));
        bytes
    }
}

/// A vertex of the skin pool: the bones that move the vertex beside it in the vertex
/// pool, and how much each does.
///
/// 8 bytes: four joints, a byte each (0), and four weights, a byte each (4).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SkinVertex {
    /// The bones, as indices into the instance's palette. An influence whose weight is
    /// zero names bone zero.
    pub joints: [u8; 4],
    /// The weights over 255, which sum to 255.
    pub weights: [u8; 4],
}

impl SkinVertex {
    /// The bytes of a skin vertex, and the skin pool's stride.
    pub const BYTES: u32 = 8;
}

/// A pipeline's range of the compacted index buffer: one of the sixteen records of the
/// range table, which the renderer writes once, when it is made.
///
/// 8 bytes, little-endian: the range's first index in the buffer (0) and its capacity in
/// triangles (4).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PipelineRange {
    /// The index of the range's first index: the sum of three times the capacity of every
    /// pipeline before it. The draw's `first_index`.
    pub first_index: u32,
    /// The triangles the range holds, `SceneDesc::triangles` for the pipeline.
    pub capacity: u32,
}

impl PipelineRange {
    /// The bytes of a record.
    pub const BYTES: u32 = 8;

    /// The range table of a compacted buffer whose pipelines hold `triangles` triangles
    /// each, by [`Pipeline::index`]: the ranges lie end to end in that order, with no gap.
    /// `None` where the buffer would hold `2^32` indices or more.
    #[must_use]
    pub fn table(triangles: &[u32; Pipeline::COUNT]) -> Option<[Self; Pipeline::COUNT]> {
        // In 64 bits, where sixteen ranges of `u32::MAX` triangles cannot wrap.
        let indices = triangles.iter().map(|&capacity| 3 * u64::from(capacity)).sum::<u64>();
        if indices > u64::from(u32::MAX) {
            return None;
        }
        let mut first_index = 0;
        Some(triangles.map(|capacity| {
            let range = Self { first_index, capacity };
            // Below `2^32` with every range before it, as their sum is.
            first_index += 3 * capacity;
            range
        }))
    }
}

/// Writes `words` into `out` from its start, four little-endian bytes each.
fn put_words(out: &mut [u8], words: impl IntoIterator<Item = u32>) {
    for (at, word) in words.into_iter().enumerate() {
        out[4 * at..4 * at + 4].copy_from_slice(&word.to_le_bytes());
    }
}
