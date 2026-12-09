//! The version check in pieces, for a store that hashes a large asset in slices
//! (architecture section 5.1; D173).
//!
//! The hash is a streaming form of the xxh64 that [`CookedHeader::version_of`] uses. The
//! one-shot form is `lactose_core::xxh64`, whose rounds are private to that crate; the
//! constants and rounds below are the same algorithm's, and the tests compare the two at
//! every cut.

use lactose_core::{Error, ErrorKind, Result};

use crate::pipeline::{CookedHeader, version_with};
use crate::version::AssetVersion;

/// [`CookedHeader::version_of`] computed over content that arrives in pieces.
///
/// [`ErasedLoader::load`](crate::ErasedLoader::load) hashes the whole content in one call,
/// which for a large asset is longer than a background worker's slice. A store that
/// yields between pieces makes one of these, feeds it the content in order with
/// [`VersionCheck::update`], and ends with [`VersionCheck::finish`]; the
/// [`CheckedVersion`] that gives is what
/// [`ErasedLoader::load_checked`](crate::ErasedLoader::load_checked) takes in place of
/// hashing again.
///
/// The pieces may be of any lengths, empty ones included, and however the content is cut
/// the result is that of `version_of` over the whole. An `update` costs time linear in its
/// piece and allocates nothing; the store chooses the piece from the slice and the
/// measured rate. What the value holds is hidden and changeable.
pub struct VersionCheck {
    /// The four accumulators of xxh64, the bytes carried to the next stripe, and the
    /// content's length so far.
    accumulators: [u64; 4],
    carry: [u8; 32],
    carried: usize,
    length: u64,
}

impl VersionCheck {
    /// A check that has seen no content yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            accumulators: [P1.wrapping_add(P2), P2, 0, 0_u64.wrapping_sub(P1)],
            carry: [0; 32],
            carried: 0,
            length: 0,
        }
    }

    /// Feeds the next piece of the content.
    pub fn update(&mut self, piece: &[u8]) {
        self.length += piece.len() as u64;
        let mut rest = piece;
        if self.carried > 0 {
            let taken = rest.len().min(STRIPE - self.carried);
            self.carry[self.carried..self.carried + taken].copy_from_slice(&rest[..taken]);
            self.carried += taken;
            rest = &rest[taken..];
            if self.carried < STRIPE {
                return;
            }
            let carry = self.carry;
            self.stripe(&carry);
            self.carried = 0;
        }
        let (stripes, tail) = rest.as_chunks::<STRIPE>();
        for stripe in stripes {
            self.stripe(stripe);
        }
        self.carry[..tail.len()].copy_from_slice(tail);
        self.carried = tail.len();
    }

    fn stripe(&mut self, stripe: &[u8; STRIPE]) {
        for (lane, accumulator) in self.accumulators.iter_mut().enumerate() {
            *accumulator = round(*accumulator, word(&stripe[lane * 8..]));
        }
    }

    /// The xxh64, seed zero, of everything fed.
    fn digest(&self) -> u64 {
        let [v1, v2, v3, v4] = self.accumulators;
        let mut hash = if self.length >= STRIPE as u64 {
            let mut hash = v1
                .rotate_left(1)
                .wrapping_add(v2.rotate_left(7))
                .wrapping_add(v3.rotate_left(12))
                .wrapping_add(v4.rotate_left(18));
            for accumulator in self.accumulators {
                hash = (hash ^ round(0, accumulator)).wrapping_mul(P1).wrapping_add(P4);
            }
            hash
        } else {
            P5
        };
        hash = hash.wrapping_add(self.length);
        // The bytes after the last whole stripe are exactly the ones carried.
        let mut tail = &self.carry[..self.carried];
        while tail.len() >= 8 {
            hash ^= round(0, word(tail));
            hash = hash.rotate_left(27).wrapping_mul(P1).wrapping_add(P4);
            tail = &tail[8..];
        }
        if tail.len() >= 4 {
            let half = u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]);
            hash ^= u64::from(half).wrapping_mul(P1);
            hash = hash.rotate_left(23).wrapping_mul(P2).wrapping_add(P3);
            tail = &tail[4..];
        }
        for &byte in tail {
            hash ^= u64::from(byte).wrapping_mul(P5);
            hash = hash.rotate_left(11).wrapping_mul(P1);
        }
        hash ^= hash >> 33;
        hash = hash.wrapping_mul(P2);
        hash ^= hash >> 29;
        hash = hash.wrapping_mul(P3);
        hash ^= hash >> 32;
        hash
    }

    /// Ends the check: `version`, as proof, if `header` and the content fed hash to it,
    /// and otherwise `ErrorKind::InvalidData`, the failure
    /// [`ErasedLoader::load`](crate::ErasedLoader::load) gives for the same content.
    pub fn finish(self, header: &CookedHeader, version: AssetVersion) -> Result<CheckedVersion> {
        if version_with(header, self.digest()) == version {
            Ok(CheckedVersion(version))
        } else {
            Err(Error::new(ErrorKind::InvalidData, "cooked content does not hash to its version"))
        }
    }
}

/// The bytes xxh64 consumes at once, as four `u64` lanes.
const STRIPE: usize = 32;

const P1: u64 = 0x9E37_79B1_85EB_CA87;
const P2: u64 = 0xC2B2_AE3D_27D4_EB4F;
const P3: u64 = 0x1656_67B1_9E37_79F9;
const P4: u64 = 0x85EB_CA77_C2B2_AE63;
const P5: u64 = 0x27D4_EB2F_1656_67C5;

const fn round(accumulator: u64, input: u64) -> u64 {
    accumulator.wrapping_add(input.wrapping_mul(P2)).rotate_left(31).wrapping_mul(P1)
}

/// The little-endian `u64` at the start of `bytes`, which holds at least eight.
fn word(bytes: &[u8]) -> u64 {
    let mut word = [0; 8];
    word.copy_from_slice(&bytes[..8]);
    u64::from_le_bytes(word)
}

impl Default for VersionCheck {
    fn default() -> Self {
        Self::new()
    }
}

/// A version that some content was shown to hash to, by [`VersionCheck::finish`] and by
/// nothing else.
///
/// It is the proof [`ErasedLoader::load_checked`](crate::ErasedLoader::load_checked)
/// asks for, so that a store cannot skip the check by leaving a call out. It does not
/// carry the content: the store hands `load_checked` the header it finished with and the
/// bytes it fed, whole.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CheckedVersion(pub(crate) AssetVersion);

impl CheckedVersion {
    /// The version the content hashed to.
    #[must_use]
    pub fn version(self) -> AssetVersion {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use lactose_core::xxh64;

    use super::VersionCheck;

    /// The streaming digest is the one-shot xxh64 at every length around the stripe and
    /// tail boundaries, however the content is cut.
    #[test]
    fn the_digest_is_xxh64_at_every_length_and_cut() {
        let content: Vec<u8> =
            (0..300_u32).map(|n| (n.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        for length in 0..content.len() {
            let whole = xxh64(&content[..length], 0);
            for piece in [1, 3, 8, 31, 32, 33, 100, 300] {
                let mut check = VersionCheck::new();
                for chunk in content[..length].chunks(piece) {
                    check.update(chunk);
                }
                assert_eq!(check.digest(), whole, "{length} bytes in pieces of {piece}");
            }
        }
    }
}
