//! What the scatter is given: the staging ring's row and a batch's entry, each in the bytes
//! the shaders read (`README.md`, "Formats"). What it leaves, and its rule as a function of
//! the host, is [`SceneInstance`](crate::SceneInstance)'s.
//!
//! The rule is stated here once, in Rust, so that the shader `slang` writes, the batch
//! `renderer-impl` builds and the reference a device test compares against are three
//! readings of one text.

use lactose_present_api::{InstanceRow, RenderTransform};

use crate::slots::Slot;

/// One row of the staging ring: the placement an instance has now, in the cell-plus-offset
/// format of D41. The ring's final format (the milestone 2 plan, decision 5.4): a later
/// milestone adds buffers beside the ring, not fields to its row.
///
/// 48 bytes, little-endian: the cell as three `i32` (0), the offset from the cell's centre
/// as three `f32` in metres (12), the rotation as four `f32`, `x y z w` (24), the flags
/// (40), and four reserved bytes written as zero (44).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct StagingRow {
    /// The placement.
    pub transform: RenderTransform,
    /// [`NO_INTERPOLATE`](Self::NO_INTERPOLATE), or zero.
    pub flags: u32,
}

impl StagingRow {
    /// The bytes of a row, and the ring's stride.
    pub const BYTES: u32 = 48;

    /// The row's placement is a jump and not a movement: the scatter sets the previous
    /// placement to the row's as well.
    pub const NO_INTERPOLATE: u32 = 1;

    /// The row a writer puts in the ring for `row`: its transform, and
    /// [`NO_INTERPOLATE`](Self::NO_INTERPOLATE) when `row.no_interpolate` is set. The key
    /// and the mesh are not in the ring: a writer hands them to the slot table beside it.
    #[must_use]
    pub fn of(row: &InstanceRow) -> Self {
        let flags = if row.no_interpolate { Self::NO_INTERPOLATE } else { 0 };
        Self { transform: row.transform, flags }
    }

    /// The row's bytes, as the ring holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 48] {
        let mut bytes = [0; 48];
        put_placement(&mut bytes[..40], &self.transform);
        bytes[40..44].copy_from_slice(&self.flags.to_le_bytes());
        bytes
    }
}

/// One entry of a batch: what the scatter does to one slot.
///
/// 12 bytes, little-endian: the slot (0), the row (4) and the flags (8), each a `u32`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ScatterEntry {
    /// The slot whose record the entry writes. No other entry of its dispatch names it.
    pub slot: Slot,
    /// The index of the row the entry reads, counted from the first row of the frame's
    /// region. Zero, and not read, for a [`FREE`](Self::FREE) entry.
    pub row: u32,
    /// [`FREE`](Self::FREE) alone, or any of [`TAKE_BASE`](Self::TAKE_BASE) and
    /// [`HAS_BASE`](Self::HAS_BASE).
    pub flags: u32,
}

impl ScatterEntry {
    /// The bytes of an entry.
    pub const BYTES: u32 = 12;

    /// The slot was freed: the scatter clears the record's flags and reads no row.
    pub const FREE: u32 = 1;

    /// The record's base is taken first, from its current placement: the entry is the
    /// instance's first write in a tick.
    pub const TAKE_BASE: u32 = 2;

    /// The record's base counts for this write: the previous placement becomes the base,
    /// unless the row says [`StagingRow::NO_INTERPOLATE`]. Clear for a new instance, for a
    /// remote instance, and in a tick whose first pass dropped the bases.
    pub const HAS_BASE: u32 = 4;

    /// The entry's bytes, as the batch holds them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 12] {
        let mut bytes = [0; 12];
        for (at, word) in [self.slot.index(), self.row, self.flags].into_iter().enumerate() {
            bytes[4 * at..4 * at + 4].copy_from_slice(&word.to_le_bytes());
        }
        bytes
    }
}

/// A placement relative to the centre of a camera's cell: what a vertex is moved by.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CellTransform {
    /// The instance's origin, in metres from the cell's centre.
    pub position: [f32; 3],
    /// The rotation, a unit quaternion `x y z w`.
    pub rotation: [f32; 4],
}

impl CellTransform {
    /// A vertex of the instance's mesh, moved: `position + rotate(rotation, vertex)`,
    /// with the rotation applied as `v + 2 * cross(q.xyz, cross(q.xyz, v) + q.w * v)`.
    #[must_use]
    pub fn apply(&self, vertex: [f32; 3]) -> [f32; 3] {
        let [x, y, z, w] = self.rotation;
        let axis = [x, y, z];
        let inner = cross(axis, vertex);
        let inner = core::array::from_fn(|i| inner[i] + w * vertex[i]);
        let outer = cross(axis, inner);
        core::array::from_fn(|i| self.position[i] + (vertex[i] + 2.0 * outer[i]))
    }
}

/// The entries one dispatch of the scatter runs over: a run of a batch's entries, none of
/// which names a slot another names.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct BatchRange {
    /// The index of the run's first entry in [`ScatterBatch::entries`].
    pub first: u32,
    /// How many entries the run holds, at least one.
    pub count: u32,
}

/// The batch of the frame [`Renderer::prepare`](crate::Renderer::prepare) last prepared:
/// every entry the frame's scatter runs, and the dispatches it runs them in.
///
/// The entries are the bytes the renderer uploaded, kept on the host so that a test on a
/// device that runs no shader can hold the batch to its rule (`README.md`, "The batch").
#[derive(Clone, Copy, Debug)]
pub struct ScatterBatch<'a> {
    /// Every entry, the dispatches' runs one after another.
    entries: &'a [ScatterEntry],
    /// The dispatches, in the order the scatter pass records them.
    dispatches: &'a [BatchRange],
}

impl<'a> ScatterBatch<'a> {
    /// The batch of `entries` run as `dispatches`. The renderer's plumbing.
    pub(crate) const fn new(entries: &'a [ScatterEntry], dispatches: &'a [BatchRange]) -> Self {
        Self { entries, dispatches }
    }

    /// Every entry of the batch: the dispatches' runs, one after another.
    #[must_use]
    pub const fn entries(&self) -> &'a [ScatterEntry] {
        self.entries
    }

    /// The dispatches, in the order the scatter pass records them. Their runs do not
    /// overlap and together cover [`entries`](Self::entries).
    #[must_use]
    pub const fn dispatches(&self) -> &'a [BatchRange] {
        self.dispatches
    }

    /// The entries of one dispatch.
    ///
    /// # Panics
    ///
    /// If `range` reaches past the batch's entries, which no range of
    /// [`dispatches`](Self::dispatches) does.
    #[must_use]
    pub fn run(&self, range: BatchRange) -> &'a [ScatterEntry] {
        &self.entries[range.first as usize..(range.first + range.count) as usize]
    }
}

/// `a x b`, each component `a1 * b2 - a2 * b1` in that order.
pub(crate) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Writes a placement's 40 bytes into `out`.
pub(crate) fn put_placement(out: &mut [u8], transform: &RenderTransform) {
    let position = &transform.position;
    let words = position
        .cell
        .map(i32::to_le_bytes)
        .into_iter()
        .chain(position.offset.into_iter().chain(transform.rotation).map(f32::to_le_bytes));
    for (at, word) in words.enumerate() {
        out[4 * at..4 * at + 4].copy_from_slice(&word);
    }
}

/// The `u32` of four little-endian bytes.
pub(crate) fn word(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}
