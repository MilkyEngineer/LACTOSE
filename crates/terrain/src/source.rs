//! The heights a scene source names (`README.md`, "The heights file"): one rectangle of
//! samples on the metre lattice for a whole scene, in the byte form the generator writes
//! and the cook reads, and the cut from it to one region's tile.

use lactose_core::Result;

use crate::tile::HeightTile;

/// The cells of a region grid a [`HeightSource`] covers: a rectangle of whole cells.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct CellRect {
    /// The cell of least x and least z, as a scene source's `cell` is: its x along the
    /// world's x, its y along the world's z.
    pub first: [i32; 2],
    /// How many cells the rectangle spans along x and along z, each at least one.
    pub count: [u32; 2],
}

/// A scene's heights: a rectangle of samples on the metre lattice, `extent[0] + 1` along
/// x by `extent[1] + 1` along z, from the world's `(origin[0], origin[1])` to
/// `(origin[0] + extent[0], origin[1] + extent[1])`, both edges included. A value of
/// this type is valid: [`new`](Self::new) and [`decode`](Self::decode) are the only ways
/// to one.
///
/// - Sample `(i, j)` is the height, the world's y in metres, at `x = origin[0] + i` and
///   `z = origin[1] + j`, stored at index `j * (extent[0] + 1) + i`.
/// - A sample is an `f32`, finite and at most
///   [`HEIGHT_MAX`](crate::HEIGHT_MAX) in magnitude. A `-0.0` is accepted here and cut
///   as `0.0`.
/// - Each extent is at least one, and no sample's x or z is beyond
///   [`COORDINATE_MAX`](crate::COORDINATE_MAX) either way.
///
/// It is the file a scene source's `terrain` key names, and the one form heights cross
/// from their writer to the cook in: bits, never a decimal (`README.md`, "The heights
/// file").
#[derive(Clone, PartialEq, Debug)]
pub struct HeightSource {
    origin: [i32; 2],
    extent: [u32; 2],
    samples: Vec<f32>,
}

impl HeightSource {
    /// The file's first eight bytes.
    pub const MAGIC: [u8; 8] = *b"heights\0";

    /// The file's version, the four bytes after [`MAGIC`](Self::MAGIC).
    pub const VERSION: u32 = 1;

    /// The bytes of the file's head, before the first sample: the magic (0), the version
    /// (8), the origin's x and z (12, 16) and the extent along x and along z (20, 24),
    /// each integer four bytes, little-endian.
    pub const HEAD_BYTES: usize = 28;

    /// What a heights file's name ends in. The cook reads the file because a scene
    /// source names it, and holds the name to this ending.
    pub const ENDING: &'static str = ".heightfield";

    /// Heights of `samples` from `origin`, over `extent`.
    ///
    /// # Errors
    ///
    /// `ErrorKind::InvalidData`, the first of these the answer: an extent of zero; a
    /// rectangle that reaches beyond [`COORDINATE_MAX`](crate::COORDINATE_MAX); a sample
    /// count other than `(extent[0] + 1) * (extent[1] + 1)`; then, in sample order and
    /// naming the sample's index, a sample that is not finite or is over
    /// [`HEIGHT_MAX`](crate::HEIGHT_MAX) in magnitude.
    pub fn new(origin: [i32; 2], extent: [u32; 2], samples: Vec<f32>) -> Result<Self> {
        todo!()
    }

    /// The world's x and z of sample `(0, 0)`, in metres.
    #[must_use]
    pub fn origin(&self) -> [i32; 2] {
        todo!()
    }

    /// The rectangle's length along x and along z, in metres and in cells of the lattice.
    #[must_use]
    pub fn extent(&self) -> [u32; 2] {
        todo!()
    }

    /// The samples, row by row, sample `(i, j)` at index `j * (extent[0] + 1) + i`.
    #[must_use]
    pub fn samples(&self) -> &[f32] {
        todo!()
    }

    /// The file's bytes: the head, then each sample's bits, little-endian. What
    /// `cargo xtask scene` writes; equal values give equal bytes on every host.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        todo!()
    }

    /// The heights `bytes` hold: the reverse of [`encode`](Self::encode), bit for bit.
    ///
    /// # Errors
    ///
    /// `ErrorKind::InvalidData` for bytes that end inside the head or do not begin with
    /// [`MAGIC`](Self::MAGIC), for a length that is not the head and four bytes for each
    /// sample the extent states, refused before anything is allocated for the samples,
    /// and for whatever [`new`](Self::new) refuses. `ErrorKind::VersionMismatch` for
    /// another version.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        todo!()
    }

    /// The cells the heights cover of a grid of regions `side` metres on a side: what
    /// the cook holds a scene source's regions against, since each cell the heights
    /// cover must be a region the source lists (`README.md`, "The cut").
    ///
    /// # Errors
    ///
    /// `ErrorKind::InvalidData`, naming the rule, for a side that
    /// [`region_side`](crate::region_side) would refuse of the same number, and for a
    /// rectangle that is not whole cells: an origin or an extent, on either axis, that
    /// is not a multiple of `side`.
    pub fn cells(&self, side: u32) -> Result<CellRect> {
        todo!()
    }

    /// The tile of the region at `cell`, in a grid of regions `side` metres on a side,
    /// or `None` for a cell the heights do not cover. The cut copies: sample `(i, j)` of
    /// the tile is the source's sample at the same world point, its bits unchanged but
    /// for a `-0.0`, which is cut as `0.0`. So the tiles of two neighbouring cells hold
    /// equal bits along the edge they share, and the cut is the same on every host:
    /// nothing is computed.
    ///
    /// # Errors
    ///
    /// As [`cells`](Self::cells), for the same `side`.
    pub fn tile(&self, cell: [i32; 2], side: u32) -> Result<Option<HeightTile>> {
        todo!()
    }
}
