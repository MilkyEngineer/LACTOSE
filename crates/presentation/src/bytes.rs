//! What the two render kinds' byte forms share (`README.md`, "The render kinds"): the
//! renderer's conventions for a cooked kind (`crates/renderer/README.md`, "Cooked kinds"),
//! written again here, since the renderer's own are private to it.

use core::fmt::Display;

use lactose_asset_api::{Asset, AssetId};
use lactose_core::{Error, ErrorKind, Result};

/// A refusal of a kind's `validate`: `InvalidData`, naming the kind and the field.
pub(crate) fn refuse(kind: &str, field: &str, what: impl Display) -> Error {
    Error::new(ErrorKind::InvalidData, format!("the {kind}'s {field}: {what}"))
}

/// Refuses `declared`, a cooked header's dependencies in ascending order, unless it is the
/// set of `named`, the assets the value names.
pub(crate) fn held(
    kind: &str,
    declared: &[AssetId],
    named: impl IntoIterator<Item = AssetId>,
) -> Result<()> {
    let mut named: Vec<AssetId> = named.into_iter().collect();
    named.sort_unstable();
    named.dedup();
    if named == declared {
        return Ok(());
    }
    let what = format!("{} declared, not the {} the bytes name", declared.len(), named.len());
    Err(refuse(kind, "dependencies", what))
}

/// Appends each value's bits, four little-endian bytes each.
pub(crate) fn put_f32(out: &mut Vec<u8>, values: impl IntoIterator<Item = f32>) {
    for value in values {
        out.extend_from_slice(&value.to_bits().to_le_bytes());
    }
}

/// A cursor over one kind's cooked bytes: a read of a field the bytes end inside is
/// `InvalidData`.
pub(crate) struct Reader<'a> {
    kind: &'static str,
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    /// A reader past the format version, which must be `T`'s, `VersionMismatch` otherwise.
    /// The version is read before any count, so bytes of another version are never refused
    /// for their length.
    pub(crate) fn open<T: Asset>(kind: &'static str, bytes: &'a [u8]) -> Result<Self> {
        let mut reader = Self { kind, bytes };
        let version = reader.u32()?;
        if version != T::FORMAT_VERSION {
            let what = format!("the {kind}'s format version: {version}, not {}", T::FORMAT_VERSION);
            return Err(Error::new(ErrorKind::VersionMismatch, what));
        }
        Ok(reader)
    }

    /// `InvalidData` unless exactly `length` bytes remain: a count the bytes cannot hold, or
    /// bytes left over. Called before anything of that length is allocated.
    pub(crate) fn rest(&self, length: u128) -> Result<()> {
        if self.bytes.len() as u128 == length {
            return Ok(());
        }
        let what = format!("{} bytes after the header, not {length}", self.bytes.len());
        Err(refuse(self.kind, "bytes", what))
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let Some((head, rest)) = self.bytes.split_first_chunk::<N>() else {
            return Err(refuse(self.kind, "bytes", "an end inside a field"));
        };
        self.bytes = rest;
        Ok(*head)
    }

    pub(crate) fn u8(&mut self) -> Result<u8> {
        self.take::<1>().map(|[byte]| byte)
    }

    pub(crate) fn u16(&mut self) -> Result<u16> {
        self.take().map(u16::from_le_bytes)
    }

    pub(crate) fn u32(&mut self) -> Result<u32> {
        self.take().map(u32::from_le_bytes)
    }

    pub(crate) fn u64(&mut self) -> Result<u64> {
        self.take().map(u64::from_le_bytes)
    }

    /// `N` `f32`s from their bits as they are: no float is parsed, so a decode is the same on
    /// every host.
    pub(crate) fn f32s<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut values = [0.0; N];
        for value in &mut values {
            *value = f32::from_bits(self.u32()?);
        }
        Ok(values)
    }
}
