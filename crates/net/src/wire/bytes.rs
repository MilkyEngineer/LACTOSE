//! The byte-level rules every datagram and message shares: a cursor over bytes nobody
//! vouches for, and the sink an encoder writes to.

use lactose_core::{
    ComponentKey, Error, ErrorKind, NetId, PlayerId, PredictionKey, Result, StableKey, Tick,
};
use lactose_ecs::RegionId;
use lactose_net_host::packet::EntityHandle;

const KEY_NET: u8 = 0;
const KEY_PREDICTED: u8 = 1;

pub(super) fn invalid(message: &'static str) -> Error {
    Error::new(ErrorKind::InvalidData, message)
}

/// Fails unless `items` is strictly ascending, and so names nothing twice.
pub(super) fn ascending<T: Ord>(
    items: impl IntoIterator<Item = T>,
    message: &'static str,
) -> Result<()> {
    if items.into_iter().is_sorted_by(|a, b| a < b) { Ok(()) } else { Err(invalid(message)) }
}

/// A cursor over the bytes of one datagram or one message. Every read is checked against
/// what remains, and so is every count, so nothing is allocated on the word of a count.
pub(super) struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    pub(super) fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let (taken, rest) = self.rest.split_at_checked(len).ok_or_else(ends_early)?;
        self.rest = rest;
        Ok(taken)
    }

    /// Everything that is left.
    pub(super) fn remainder(&mut self) -> &'a [u8] {
        core::mem::take(&mut self.rest)
    }

    pub(super) fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (taken, rest) = self.rest.split_first_chunk().ok_or_else(ends_early)?;
        self.rest = rest;
        Ok(*taken)
    }

    pub(super) fn u8(&mut self) -> Result<u8> {
        self.array().map(u8::from_le_bytes)
    }

    pub(super) fn i8(&mut self) -> Result<i8> {
        self.array().map(i8::from_le_bytes)
    }

    pub(super) fn u16(&mut self) -> Result<u16> {
        self.array().map(u16::from_le_bytes)
    }

    pub(super) fn i16(&mut self) -> Result<i16> {
        self.array().map(i16::from_le_bytes)
    }

    pub(super) fn u32(&mut self) -> Result<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub(super) fn i32(&mut self) -> Result<i32> {
        self.array().map(i32::from_le_bytes)
    }

    pub(super) fn u64(&mut self) -> Result<u64> {
        self.array().map(u64::from_le_bytes)
    }

    pub(super) fn tick(&mut self) -> Result<Tick> {
        self.u32().map(Tick)
    }

    pub(super) fn region(&mut self) -> Result<RegionId> {
        self.u64().map(RegionId)
    }

    pub(super) fn component(&mut self) -> Result<ComponentKey> {
        self.u64().map(ComponentKey)
    }

    pub(super) fn handle(&mut self) -> Result<EntityHandle> {
        Ok(EntityHandle { index: self.u16()?, generation: self.u16()? })
    }

    pub(super) fn net_id(&mut self) -> Result<NetId> {
        NetId::from_bits(self.u64()?).ok_or_else(|| invalid("zero is not a network ID"))
    }

    pub(super) fn prediction_key(&mut self) -> Result<PredictionKey> {
        Ok(PredictionKey {
            player: PlayerId(self.u32()?),
            input_tick: self.tick()?,
            ordinal: self.u32()?,
        })
    }

    pub(super) fn key(&mut self) -> Result<StableKey> {
        match self.u8()? {
            KEY_NET => self.net_id().map(StableKey::Net),
            KEY_PREDICTED => self.prediction_key().map(StableKey::Predicted),
            _ => Err(invalid("a key's tag is not listed")),
        }
    }

    /// The `count` entries that follow, each at least `least` bytes long: refused, before
    /// anything is allocated for them, if the bytes that remain could not hold them.
    pub(super) fn list<T>(
        &mut self,
        count: usize,
        least: usize,
        mut entry: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<Vec<T>> {
        if count.checked_mul(least).is_none_or(|len| len > self.rest.len()) {
            return Err(invalid("a count exceeds the bytes that follow it"));
        }
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            entries.push(entry(self)?);
        }
        Ok(entries)
    }

    /// Fails if anything is left over.
    pub(super) fn finish(self) -> Result<()> {
        if self.rest.is_empty() { Ok(()) } else { Err(invalid("bytes follow the last field")) }
    }
}

fn ends_early() -> Error {
    invalid("the bytes end inside a field")
}

/// What an encoder writes to: the bytes, or their count alone.
pub(super) trait Sink {
    fn bytes(&mut self, bytes: &[u8]);

    fn u8(&mut self, value: u8) {
        self.bytes(&[value]);
    }

    fn u16(&mut self, value: u16) {
        self.bytes(&value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.bytes(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }

    /// Writes a list's count in one byte. Fails for a longer list.
    fn count_u8(&mut self, count: usize) -> Result<()> {
        self.u8(u8::try_from(count).map_err(|_| too_long())?);
        Ok(())
    }

    /// Writes a count or a length in two bytes. Fails for a longer one.
    fn count_u16(&mut self, count: usize) -> Result<()> {
        self.u16(u16::try_from(count).map_err(|_| too_long())?);
        Ok(())
    }

    /// Writes a count or a length in four bytes. Fails for a longer one.
    fn count_u32(&mut self, count: usize) -> Result<()> {
        self.u32(u32::try_from(count).map_err(|_| too_long())?);
        Ok(())
    }

    fn handle(&mut self, handle: EntityHandle) {
        self.u16(handle.index);
        self.u16(handle.generation);
    }

    fn prediction_key(&mut self, key: PredictionKey) {
        self.u32(key.player.0);
        self.u32(key.input_tick.0);
        self.u32(key.ordinal);
    }

    /// Fails for a placeholder, which means something inside one command buffer alone.
    fn key(&mut self, key: StableKey) -> Result<()> {
        match key {
            StableKey::Net(id) => {
                self.u8(KEY_NET);
                self.u64(id.to_bits());
            }
            StableKey::Predicted(key) => {
                self.u8(KEY_PREDICTED);
                self.prediction_key(key);
            }
            StableKey::Placeholder(_) => return Err(invalid("a placeholder key never travels")),
        }
        Ok(())
    }
}

fn too_long() -> Error {
    invalid("a list is longer than its count's type holds")
}

impl Sink for Vec<u8> {
    fn bytes(&mut self, bytes: &[u8]) {
        self.extend_from_slice(bytes);
    }
}

/// A sink that keeps the count alone.
#[derive(Default)]
pub(super) struct Length(pub(super) usize);

impl Sink for Length {
    fn bytes(&mut self, bytes: &[u8]) {
        self.0 += bytes.len();
    }
}

/// Runs `write` over `out`, and leaves `out` as it was if it fails.
pub(super) fn append(
    out: &mut Vec<u8>,
    write: impl FnOnce(&mut Vec<u8>) -> Result<()>,
) -> Result<()> {
    let start = out.len();
    write(out).inspect_err(|_| out.truncate(start))
}
