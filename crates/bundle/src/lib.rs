//! The region bundle format shared by the cooker, the asset store, saves and the network:
//! cooked identity, [`Baseline`] rows, [`Overlay`] records and the [`RegionLayout`] of a
//! cooked world, with one canonical binary encoding each.
//!
//! Foundation tier, inside the determinism boundary. See `README.md`.
//!
//! # Encoding
//!
//! The documents share a frame:
//!
//! | Bytes | Contents |
//! |---|---|
//! | 4 | magic: `LBAS` for a baseline, `LOVL` for an overlay, `LLAY` for a region layout |
//! | 2 | the format version of that kind of document |
//! | 2 | zero |
//! | ... | the body, laid out as [`Baseline`], [`Overlay`] and [`RegionLayout`] describe |
//! | 8 | xxh64, seed zero, of every preceding byte |
//!
//! Every integer is little-endian and every count is a `u32`. A document has exactly one
//! encoding, and a decoder accepts nothing else, so the trailing hash is both an integrity
//! check and the document's content hash. Compression is applied outside, by `io` and
//! `persist`.
//!
//! Each kind of document has a format version of its own, which moves when that kind's
//! bytes do and not otherwise ([`BASELINE_FORMAT_VERSION`], [`OVERLAY_FORMAT_VERSION`],
//! [`LAYOUT_FORMAT_VERSION`]). A decoder refuses every other version of its kind with
//! `ErrorKind::VersionMismatch`. Format 2 of the baseline and of the overlay added the
//! layout digest to each schema ([`ComponentSchema::layout_digest`]), and format 3 of the
//! baseline its spawnable set; a document of an older format is refused, and is re-cooked
//! or re-saved.
//!
//! Component and field bytes are opaque here: this crate stores them under their
//! [`ComponentKey`] and [`FieldId`](lactose_core::FieldId), with the [`ComponentSchema`]
//! that says how large they are and where each field lies, and never interprets them.
//! [`write_table`] and [`read_table`] are the schema table's encoding, for a container
//! that carries schemas beside its documents.

#![forbid(unsafe_code)]
#![deny(clippy::modulo_arithmetic)]

mod baseline;
mod codec;
mod identity;
mod layout;
mod overlay;
mod schema;

pub use baseline::{Archetype, Baseline, BaselineRow, Column};
pub use identity::{AuthoredGuid, cooked_net_id};
use lactose_core::ComponentKey;
pub use layout::{LayoutEntry, RegionLayout, RegionLayoutLoader};
pub use overlay::{Overlay, Record};
pub use schema::{ComponentSchema, FieldLayout, read_table, write_table};

/// The format version of a [`Baseline`] document that this build writes and reads.
///
/// Format 2 added the layout digest to each schema of the schema table. Format 3 added the
/// spawnable set ([`Baseline::spawnable`]) after the asset set (D175), with the golden
/// bytes of `tests/format.rs` and a test that a format-2 baseline is refused;
/// `lactose_asset::RegionBaseline`'s cooked format is this constant. A baseline of another
/// format is `ErrorKind::VersionMismatch` and is re-cooked; nothing converts one.
pub const BASELINE_FORMAT_VERSION: u16 = 3;

/// The format version of an [`Overlay`] document that this build writes and reads.
///
/// Format 2 added the layout digest to each schema of the schema table. It does not move
/// with the baseline's: an overlay names its baseline by content hash and holds none of
/// its bytes, so a save's sections and a relevance message keep their bytes across the
/// baseline's format 3 (`README.md`, "Formats").
pub const OVERLAY_FORMAT_VERSION: u16 = 2;

/// The format version of a [`RegionLayout`] document. Format 1 is its first.
pub const LAYOUT_FORMAT_VERSION: u16 = 1;

// What the contract promises at the type level, so that no change loses it silently: the
// documents cross threads (a store's loader makes one on a background worker and a world
// reads it at a sync point), and the three versions are the ones `README.md` states.
const _: () = {
    const fn send_sync<T: Send + Sync>() {}
    send_sync::<Baseline>();
    send_sync::<Overlay>();
    send_sync::<RegionLayout>();
    send_sync::<RegionLayoutLoader>();
    assert!(BASELINE_FORMAT_VERSION == 3);
    assert!(OVERLAY_FORMAT_VERSION == 2);
    assert!(LAYOUT_FORMAT_VERSION == 1);
};

/// The largest component value a document may carry, in bytes. A component row must fit
/// one 16 KiB chunk (architecture section 6).
pub const MAX_COMPONENT_BYTES: u32 = 16 * 1024;

/// The largest encoded document, in bytes: 256 MiB. A decoder refuses anything longer
/// before reading it, and a constructor refuses to build what no decoder would accept.
///
/// Decoding allocates at most eight times the encoded length (see `README.md`), so this
/// is also a bound on what decoding an untrusted document can cost. A caller that expects
/// far smaller documents, such as `net` receiving an overlay, should apply its own smaller
/// limit to the byte length before calling `decode`.
pub const MAX_DOCUMENT_BYTES: usize = 256 * 1024 * 1024;

/// The bytes of one component of one entity, exactly as the component is laid out in
/// memory. Their length is the element size of the component's [`ComponentSchema`] in the
/// same document.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ComponentData {
    /// The component.
    pub component: ComponentKey,
    /// The component's bytes.
    pub bytes: Vec<u8>,
}
