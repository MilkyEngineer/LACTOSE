//! The heights a scene source names (`README.md`, "The heights file"): one rectangle of
//! samples on the metre lattice for a whole scene, in the byte form the generator writes
//! and the cook reads, and the cut from it to one region's tile.

use lactose_core::{Error, ErrorKind, Result};

use crate::tile::{HeightTile, invalid, sample_rule, side_rule, within_lattice, word};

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
        let count = Self::check_head(origin, extent)?;
        if samples.len() as u64 != count {
            return Err(invalid(format!(
                "heights over {extent:?} hold {count} samples, not {}",
                samples.len()
            )));
        }
        for (index, &sample) in samples.iter().enumerate() {
            if let Some(rule) = sample_rule(sample) {
                return Err(invalid(format!("the heights' sample {index} {rule}")));
            }
        }
        Ok(Self { origin, extent, samples })
    }

    /// The rules of the head, in their order: each extent above zero, then the rectangle
    /// inside the lattice. Answers the sample count the extent states.
    fn check_head(origin: [i32; 2], extent: [u32; 2]) -> Result<u64> {
        for (axis, length) in ["x", "z"].into_iter().zip(extent) {
            if length == 0 {
                return Err(invalid(format!("the heights' extent along {axis} is zero")));
            }
        }
        for ((axis, first), length) in ["x", "z"].into_iter().zip(origin).zip(extent) {
            if !within_lattice(i64::from(first), u64::from(length)) {
                return Err(invalid(format!(
                    "heights from {origin:?} over {extent:?} reach beyond `COORDINATE_MAX` \
                     on {axis}"
                )));
            }
        }
        // Each extent is at most 2^31 inside the lattice, so the product is a `u64`.
        Ok((u64::from(extent[0]) + 1) * (u64::from(extent[1]) + 1))
    }

    /// The world's x and z of sample `(0, 0)`, in metres.
    #[must_use]
    pub fn origin(&self) -> [i32; 2] {
        self.origin
    }

    /// The rectangle's length along x and along z, in metres and in cells of the lattice.
    #[must_use]
    pub fn extent(&self) -> [u32; 2] {
        self.extent
    }

    /// The samples, row by row, sample `(i, j)` at index `j * (extent[0] + 1) + i`.
    #[must_use]
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// The file's bytes: the head, then each sample's bits, little-endian. What
    /// `cargo xtask scene` writes; equal values give equal bytes on every host.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(Self::HEAD_BYTES + 4 * self.samples.len());
        bytes.extend_from_slice(&Self::MAGIC);
        bytes.extend_from_slice(&Self::VERSION.to_le_bytes());
        bytes.extend_from_slice(&self.origin[0].to_le_bytes());
        bytes.extend_from_slice(&self.origin[1].to_le_bytes());
        bytes.extend_from_slice(&self.extent[0].to_le_bytes());
        bytes.extend_from_slice(&self.extent[1].to_le_bytes());
        for sample in &self.samples {
            bytes.extend_from_slice(&sample.to_bits().to_le_bytes());
        }
        bytes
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
        if bytes.len() < Self::HEAD_BYTES {
            return Err(invalid(format!(
                "a heights file of {} bytes ends inside its head of {}",
                bytes.len(),
                Self::HEAD_BYTES
            )));
        }
        if bytes[..8] != Self::MAGIC {
            return Err(invalid("a heights file does not begin with `heights\\0`".into()));
        }
        let version = word(bytes, 8);
        if version != Self::VERSION {
            return Err(Error::new(
                ErrorKind::VersionMismatch,
                format!("a heights file of version {version}, not {}", Self::VERSION),
            ));
        }
        let origin = [word(bytes, 12) as i32, word(bytes, 16) as i32];
        let extent = [word(bytes, 20), word(bytes, 24)];
        let count = Self::check_head(origin, extent)?;
        // A head may claim more than a `u64` of samples; that length is refused as any is.
        let expected = count.saturating_mul(4).saturating_add(Self::HEAD_BYTES as u64);
        if bytes.len() as u64 != expected {
            return Err(invalid(format!(
                "a heights file over {extent:?} is {expected} bytes, not {}",
                bytes.len()
            )));
        }
        let samples = bytes[Self::HEAD_BYTES..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&chunk| f32::from_bits(u32::from_le_bytes(chunk)))
            .collect();
        Self::new(origin, extent, samples)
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
        if let Some(rule) = side_rule(side) {
            return Err(invalid(format!("the region side {side} {rule}")));
        }
        let mut first = [0; 2];
        let mut count = [0; 2];
        for axis in 0..2 {
            let name = ["x", "z"][axis];
            let origin = i64::from(self.origin[axis]);
            let extent = self.extent[axis];
            if origin.rem_euclid(i64::from(side)) != 0 {
                return Err(invalid(format!(
                    "the heights' origin on {name}, {origin}, is not a multiple of the \
                     region side {side}"
                )));
            }
            if !extent.is_multiple_of(side) {
                return Err(invalid(format!(
                    "the heights' extent along {name}, {extent}, is not a multiple of the \
                     region side {side}"
                )));
            }
            // Inside `COORDINATE_MAX`, so an `i32`.
            first[axis] = origin.div_euclid(i64::from(side)) as i32;
            count[axis] = extent / side;
        }
        Ok(CellRect { first, count })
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
        let cells = self.cells(side)?;
        let mut from = [0; 2];
        for axis in 0..2 {
            let offset = i64::from(cell[axis]) - i64::from(cells.first[axis]);
            if offset < 0 || offset >= i64::from(cells.count[axis]) {
                return Ok(None);
            }
            // The tile's first sample, counted from the source's, on this axis.
            from[axis] = offset as usize * side as usize;
        }
        let row = self.extent[0] as usize + 1;
        let side = side as usize;
        let mut samples = Vec::with_capacity((side + 1) * (side + 1));
        for j in 0..=side {
            let start = (from[1] + j) * row + from[0];
            // Bits copied, a `-0.0` written as `0.0`: nothing is computed.
            samples.extend(
                self.samples[start..=start + side]
                    .iter()
                    .map(|&sample| if sample == 0.0 { 0.0 } else { sample }),
            );
        }
        HeightTile::new(cell, side as u32, samples).map(Some)
    }
}
