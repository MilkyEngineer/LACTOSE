//! The version check in pieces, for a store that hashes a large asset in slices
//! (architecture section 5.1; D173).
//!
//! **Status: facade.** `residency-impl` writes the three bodies over a streaming form of
//! the xxh64 that [`CookedHeader::version_of`] uses; the one-shot form is
//! `lactose_core::xxh64`, and its rounds are private to that crate.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: every deciding body is `todo!()`; `residency-impl` removes this with \
              the module's last one"
)]

use lactose_core::Result;

use crate::pipeline::CookedHeader;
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
        todo!()
    }

    /// Feeds the next piece of the content.
    pub fn update(&mut self, piece: &[u8]) {
        todo!()
    }

    /// Ends the check: `version`, as proof, if `header` and the content fed hash to it,
    /// and otherwise `ErrorKind::InvalidData`, the failure
    /// [`ErasedLoader::load`](crate::ErasedLoader::load) gives for the same content.
    pub fn finish(self, header: &CookedHeader, version: AssetVersion) -> Result<CheckedVersion> {
        todo!()
    }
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
