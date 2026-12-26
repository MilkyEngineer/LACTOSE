//! The byte form of a segment (`README.md`, "Journal replay", *The byte form*): one writer
//! and one reader for each record the README's tables name, in its order. The reader is a
//! parser of bytes nobody vouches for: every read is bounds-checked, a count is refused
//! where the bytes that remain cannot hold it before anything is allocated for it, and one
//! value has one byte form, so whatever it takes the writer gives back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use lactose_asset_api::{AssetFailure, AssetId, AssetVersion, VersionTable};
use lactose_bundle::{ComponentData, MAX_COMPONENT_BYTES, Overlay};
use lactose_core::{
    ComponentKey, Error, ErrorKind, NetId, PlayerId, PredictionKey, Result, StableKey, Tick, xxh64,
};
use lactose_ecs::{RegionId, RegionMode};
use lactose_math::Scalar;

use super::{
    Checkpoint, FORMAT_VERSION, JournalFrame, JournalHeader, JournalLoad, MAX_SEGMENT_BYTES,
    PRELUDE_BYTES, SEGMENT_TICKS, SessionId, SessionState,
};
use crate::input::{PlayerSample, SessionEvent};
use crate::readiness::ReadinessChange;
use crate::region::RegionPolicy;
use crate::time::TimeScale;

/// The first four bytes of every segment, in every format version.
const MAGIC: [u8; 4] = *b"LJRN";
/// Bit 0 of the prelude's flags: the segment that ends a journal cleanly.
const LAST: u32 = 1;
/// Where the prelude's checksum begins: what lies before it is under it.
const CHECKSUM_AT: usize = PRELUDE_BYTES - 8;

/// The fewest bytes a load takes: seed, mode, baseline hash, overlay length, two counts and
/// the table's option.
const LOAD_BYTES: usize = 8 + 1 + 8 + 8 + 4 + 4 + 1;
/// The fewest bytes a key takes: its tag and a `NetId`.
const KEY_BYTES: usize = 9;

fn invalid(message: impl Into<std::borrow::Cow<'static, str>>) -> Error {
    Error::new(ErrorKind::InvalidData, message)
}

fn too_long() -> Error {
    Error::new(
        ErrorKind::ResourceExhausted,
        format!("a journal segment is longer than {MAX_SEGMENT_BYTES} bytes"),
    )
}

/// What a segment's prelude says beside its magic, version and checksum.
#[derive(Clone, Copy, Debug)]
pub(super) struct Prelude {
    pub(super) session: SessionId,
    pub(super) number: u32,
    flags: u32,
    pub(super) first: Tick,
    pub(super) count: u32,
    pub(super) previous: u64,
}

impl Prelude {
    /// The prelude of a segment being written; `last` is the one flag there is.
    pub(super) fn new(
        session: SessionId,
        number: u32,
        last: bool,
        first: Tick,
        count: u32,
        previous: u64,
    ) -> Self {
        let flags = if last { LAST } else { 0 };
        Self { session, number, flags, first, count, previous }
    }

    /// Whether the segment is marked last, or `InvalidData` for a flag with no meaning.
    pub(super) fn last(&self) -> Result<bool> {
        match self.flags {
            0 => Ok(false),
            LAST => Ok(true),
            flags => Err(invalid(format!("a segment has flags {flags:#x}, one of no meaning"))),
        }
    }
}

/// A segment under construction: the prelude without its checksum, then the body.
pub(super) struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    /// A segment with `prelude` and no body yet.
    pub(super) fn new(prelude: &Prelude) -> Self {
        let mut writer = Self { bytes: Vec::with_capacity(PRELUDE_BYTES) };
        writer.raw(&MAGIC);
        writer.u32(FORMAT_VERSION);
        writer.raw(&prelude.session.0);
        writer.u32(prelude.number);
        writer.u32(prelude.flags);
        writer.u32(prelude.first.0);
        writer.u32(prelude.count);
        writer.u64(prelude.previous);
        // The body's length, which `finish` writes.
        writer.u64(0);
        writer
    }

    /// The segment's bytes, its body's length and its checksum put into the prelude.
    pub(super) fn finish(mut self) -> Result<Vec<u8>> {
        self.within()?;
        let body = (self.bytes.len() - CHECKSUM_AT) as u64;
        self.bytes[CHECKSUM_AT - 8..CHECKSUM_AT].copy_from_slice(&body.to_le_bytes());
        // The checksum is of the prelude before it and then the body, which are contiguous
        // until it is put between them.
        let checksum = xxh64(&self.bytes, 0).to_le_bytes();
        self.bytes.splice(CHECKSUM_AT..CHECKSUM_AT, checksum);
        Ok(self.bytes)
    }

    /// `ResourceExhausted` once the segment cannot fit [`MAX_SEGMENT_BYTES`]. Asked after
    /// each part whose length no bound of its own holds, so a segment that is refused was
    /// never built many times longer than the bound.
    fn within(&self) -> Result<()> {
        if self.bytes.len() + 8 > MAX_SEGMENT_BYTES { Err(too_long()) } else { Ok(()) }
    }

    fn raw(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    fn u32(&mut self, value: u32) {
        self.raw(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.raw(&value.to_le_bytes());
    }

    /// A count of items; each takes at least one byte, so one no `u32` holds is over the
    /// bound of a segment.
    fn count(&mut self, count: usize) -> Result<()> {
        self.u32(u32::try_from(count).map_err(|_| too_long())?);
        Ok(())
    }

    /// The byte of an option, whose value follows a `true`.
    fn option(&mut self, some: bool) {
        self.u8(u8::from(some));
    }

    fn regions(&mut self, regions: &BTreeSet<RegionId>) -> Result<()> {
        self.count(regions.len())?;
        for region in regions {
            self.u64(region.0);
        }
        Ok(())
    }

    fn key(&mut self, key: StableKey) -> Result<()> {
        match key {
            StableKey::Net(id) => {
                self.u8(0);
                self.u64(id.to_bits());
            }
            StableKey::Predicted(key) => {
                self.u8(1);
                self.predicted(key);
            }
            StableKey::Placeholder(_) => {
                return Err(invalid("a placeholder key cannot travel in a checkpoint"));
            }
        }
        Ok(())
    }

    fn predicted(&mut self, key: PredictionKey) {
        self.u32(key.player.0);
        self.u32(key.input_tick.0);
        self.u32(key.ordinal);
    }

    fn table(&mut self, table: &VersionTable) -> Result<()> {
        self.count(table.len())?;
        for (id, version) in table.iter() {
            self.u64(id.to_bits());
            self.u64(version.to_bits());
        }
        Ok(())
    }

    /// Bytes under a `u32` length of at most [`MAX_COMPONENT_BYTES`].
    fn component(&mut self, bytes: &[u8]) -> Result<()> {
        let len = u32::try_from(bytes.len()).ok().filter(|&len| len <= MAX_COMPONENT_BYTES);
        let Some(len) = len else {
            return Err(invalid(format!(
                "a component of {} bytes is over the bound of {MAX_COMPONENT_BYTES}",
                bytes.len()
            )));
        };
        self.u32(len);
        self.raw(bytes);
        Ok(())
    }

    fn load(&mut self, load: &JournalLoad) -> Result<()> {
        self.u64(load.seed);
        self.u8(mode_byte(load.mode));
        self.u64(load.baseline_hash);
        let overlay = load.overlay.as_ref().map_or_else(Vec::new, |overlay| overlay.encode());
        self.u64(overlay.len() as u64);
        self.raw(&overlay);
        self.within()?;
        self.count(load.resources.len())?;
        for resource in &load.resources {
            self.u64(resource.component.0);
            self.component(&resource.bytes)?;
        }
        self.count(load.transient_resources.len())?;
        for key in &load.transient_resources {
            self.u64(key.0);
        }
        self.option(load.assets.is_some());
        if let Some(table) = &load.assets {
            self.table(table)?;
        }
        self.within()
    }

    fn loads(&mut self, loads: &BTreeMap<RegionId, JournalLoad>) -> Result<()> {
        self.count(loads.len())?;
        for (region, load) in loads {
            self.u64(region.0);
            self.load(load)?;
        }
        Ok(())
    }

    /// The header's part of segment zero's body.
    pub(super) fn header(&mut self, header: &JournalHeader) -> Result<()> {
        self.u64(header.build);
        self.u64(header.game);
        self.u64(header.layout);
        self.u32(header.policy.activation_radius);
        self.u32(header.policy.streaming_radius);
        self.u32(header.policy.release_radius);
        self.regions(&header.pinned)?;
        for bits in header.gravity {
            self.u64(canonical(bits)?);
        }
        self.u64(header.region_collision_bytes);
        Ok(())
    }

    /// The checkpoint's part of segment zero's body.
    pub(super) fn checkpoint(&mut self, checkpoint: &Checkpoint) -> Result<()> {
        self.u32(checkpoint.tick.0);
        self.u64(checkpoint.next_net_id.get());
        self.count(checkpoint.binds.len())?;
        for (&key, id) in &checkpoint.binds {
            self.predicted(key);
            self.u64(id.to_bits());
        }
        self.loads(&checkpoint.regions)?;
        self.session(&checkpoint.session)?;
        self.count(checkpoint.services.len())?;
        for (&key, bytes) in &checkpoint.services {
            self.u64(key);
            self.u64(bytes.len() as u64);
            self.raw(bytes);
            self.within()?;
        }
        Ok(())
    }

    fn session(&mut self, session: &SessionState) -> Result<()> {
        self.count(session.claims.len())?;
        for (&key, player) in &session.claims {
            self.key(key)?;
            self.u32(player.0);
        }
        self.count(session.anchors.len())?;
        for (&key, &priority) in &session.anchors {
            self.key(key)?;
            self.u32(priority);
        }
        self.count(session.targets.len())?;
        for (&key, &(region, priority)) in &session.targets {
            self.key(key)?;
            self.u64(region.0);
            self.u32(priority);
        }
        self.count(session.readiness.len())?;
        for (player, regions) in &session.readiness {
            self.u32(player.0);
            self.regions(regions)?;
        }
        self.count(session.held_joins.len())?;
        for (player, region) in &session.held_joins {
            self.u32(player.0);
            self.u64(region.0);
        }
        self.regions(&session.requested)
    }

    /// One frame of a later segment's body.
    pub(super) fn frame(&mut self, frame: &JournalFrame) -> Result<()> {
        self.u32(frame.tick.0);
        self.option(frame.hash.is_some());
        if let Some(hash) = frame.hash {
            self.u64(hash);
        }
        self.option(frame.time_scale.is_some());
        if let Some(scale) = frame.time_scale {
            self.u32(scale.thousandths);
        }
        self.count(frame.failures.len())?;
        for failure in &frame.failures {
            self.raw(&failure.to_bytes());
        }
        self.regions(&frame.unloaded)?;
        self.loads(&frame.loaded)?;
        self.count(frame.assets.len())?;
        for (region, table) in &frame.assets {
            self.u64(region.0);
            self.table(table)?;
        }
        self.count(frame.modes.len())?;
        for (region, &mode) in &frame.modes {
            self.u64(region.0);
            self.u8(mode_byte(mode));
        }
        self.count(frame.sessions.len())?;
        for (player, event) in &frame.sessions {
            self.u32(player.0);
            match event {
                SessionEvent::Join { region } => {
                    self.u8(0);
                    self.u64(region.0);
                }
                SessionEvent::Leave => self.u8(1),
            }
        }
        self.count(frame.readiness.len())?;
        for (&(player, region), change) in &frame.readiness {
            self.u32(player.0);
            self.u64(region.0);
            self.u8(match change {
                ReadinessChange::Withdrawn => 0,
                ReadinessChange::Ready => 1,
            });
        }
        self.count(frame.inputs.len())?;
        for (player, input) in &frame.inputs {
            self.u32(player.0);
            self.u32(input.input_tick.0);
            self.option(input.substituted);
            self.component(&input.sample)?;
        }
        self.within()
    }
}

/// The byte of a region's mode.
fn mode_byte(mode: RegionMode) -> u8 {
    match mode {
        RegionMode::Simulated => 0,
        RegionMode::Frozen => 1,
        RegionMode::Replicated => 2,
    }
}

/// `bits`, or `InvalidData` where they are not the canonical bits of the value they are.
fn canonical(bits: u64) -> Result<u64> {
    if Scalar::from_canonical_bits(bits).to_canonical_bits() == bits {
        Ok(bits)
    } else {
        Err(invalid(format!("gravity bits {bits:#018x} are not canonical")))
    }
}

/// A segment whose bytes are whole: its prelude and a reader over its body.
pub(super) struct Segment<'a> {
    pub(super) prelude: Prelude,
    pub(super) checksum: u64,
    pub(super) body: Reader<'a>,
}

/// What the first four of the reader's checks make of a segment's bytes.
pub(super) enum Opened<'a> {
    /// Whole, in the format version this build reads.
    Whole(Segment<'a>),
    /// Of another format version, with the identity at the place it has in every one.
    OtherVersion(u32, SessionId),
}

/// Checks one to four of `JournalReader`, in their order, over `bytes`.
pub(super) fn open(bytes: &[u8]) -> Result<Opened<'_>> {
    if bytes.len() > MAX_SEGMENT_BYTES {
        return Err(too_long());
    }
    let Some((prelude, body)) = bytes.split_at_checked(PRELUDE_BYTES) else {
        return Err(invalid("a journal segment is shorter than its prelude"));
    };
    let mut fields = Reader { rest: prelude };
    if fields.take(MAGIC.len())? != MAGIC {
        return Err(invalid("not a journal segment"));
    }
    let version = fields.u32()?;
    let session = SessionId(fields.array()?);
    if version != FORMAT_VERSION {
        return Ok(Opened::OtherVersion(version, session));
    }
    let number = fields.u32()?;
    let flags = fields.u32()?;
    let first = Tick(fields.u32()?);
    let count = fields.u32()?;
    let previous = fields.u64()?;
    let length = fields.u64()?;
    let checksum = fields.u64()?;
    if length != body.len() as u64 {
        return Err(invalid(format!(
            "a journal segment says its body is {length} bytes and holds {}",
            body.len()
        )));
    }
    // The checksum lies between the two parts it is of, and the hash is of one slice.
    let mut covered = Vec::with_capacity(CHECKSUM_AT + body.len());
    covered.extend_from_slice(&prelude[..CHECKSUM_AT]);
    covered.extend_from_slice(body);
    if xxh64(&covered, 0) != checksum {
        return Err(invalid("a journal segment's checksum does not match its bytes"));
    }
    let prelude = Prelude { session, number, flags, first, count, previous };
    Ok(Opened::Whole(Segment { prelude, checksum, body: Reader { rest: body } }))
}

/// A cursor over a segment's bytes.
pub(super) struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let Some((taken, rest)) = self.rest.split_at_checked(len) else {
            return Err(invalid("a journal segment ends inside a field"));
        };
        self.rest = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("take returned N bytes"))
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(u8::from_le_bytes(self.array()?))
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    /// The number of items that follow, each of at least `least` bytes, which is not zero.
    fn count(&mut self, least: usize) -> Result<usize> {
        let count = self.u32()? as usize;
        match count.checked_mul(least) {
            Some(len) if len <= self.rest.len() => Ok(count),
            _ => Err(invalid(format!("a count of {count} is more than the bytes that follow"))),
        }
    }

    /// A byte that is 0 or 1: an option's, whose value follows a 1, or a flag.
    fn bit(&mut self) -> Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            byte => Err(invalid(format!("an option or a flag is {byte}, not 0 or 1"))),
        }
    }

    /// A counted map, whose keys ascend strictly.
    fn map<K: Ord, V>(
        &mut self,
        least: usize,
        mut entry: impl FnMut(&mut Self) -> Result<(K, V)>,
    ) -> Result<BTreeMap<K, V>> {
        let mut map = BTreeMap::new();
        for _ in 0..self.count(least)? {
            let (key, value) = entry(self)?;
            if map.last_key_value().is_some_and(|(last, _)| *last >= key) {
                return Err(invalid("the keys of a journal's map do not ascend"));
            }
            map.insert(key, value);
        }
        Ok(map)
    }

    fn regions(&mut self) -> Result<BTreeSet<RegionId>> {
        let mut regions = BTreeSet::new();
        for _ in 0..self.count(8)? {
            let region = self.region()?;
            if regions.last().is_some_and(|last| *last >= region) {
                return Err(invalid("the regions of a journal's set do not ascend"));
            }
            regions.insert(region);
        }
        Ok(regions)
    }

    fn region(&mut self) -> Result<RegionId> {
        Ok(RegionId(self.u64()?))
    }

    fn player(&mut self) -> Result<PlayerId> {
        Ok(PlayerId(self.u32()?))
    }

    fn net_id(&mut self) -> Result<NetId> {
        NetId::from_bits(self.u64()?).ok_or_else(|| invalid("zero is no network ID"))
    }

    fn predicted(&mut self) -> Result<PredictionKey> {
        Ok(PredictionKey {
            player: self.player()?,
            input_tick: Tick(self.u32()?),
            ordinal: self.u32()?,
        })
    }

    fn key(&mut self) -> Result<StableKey> {
        match self.u8()? {
            0 => Ok(StableKey::Net(self.net_id()?)),
            1 => Ok(StableKey::Predicted(self.predicted()?)),
            tag => Err(invalid(format!("a key has the tag {tag}, of no key that travels"))),
        }
    }

    fn mode(&mut self) -> Result<RegionMode> {
        match self.u8()? {
            0 => Ok(RegionMode::Simulated),
            1 => Ok(RegionMode::Frozen),
            2 => Ok(RegionMode::Replicated),
            byte => Err(invalid(format!("a region's mode is {byte}, which is none"))),
        }
    }

    fn table(&mut self) -> Result<VersionTable> {
        let mut table = VersionTable::new();
        let mut last = AssetId::NONE;
        for _ in 0..self.count(16)? {
            // `NONE` is the least ID, so an entry for it does not ascend either.
            let id = AssetId::from_bits(self.u64()?);
            if id <= last {
                return Err(invalid("a table's entries do not ascend from the first asset ID"));
            }
            let version = AssetVersion::from_bits(self.u64()?)
                .ok_or_else(|| invalid("zero is no asset version"))?;
            table.set(id, version);
            last = id;
        }
        Ok(table)
    }

    fn component(&mut self) -> Result<Vec<u8>> {
        let len = self.u32()?;
        if len > MAX_COMPONENT_BYTES {
            return Err(invalid(format!(
                "a component of {len} bytes is over the bound of {MAX_COMPONENT_BYTES}"
            )));
        }
        Ok(self.take(len as usize)?.to_vec())
    }

    /// Bytes under a `u64` length.
    fn long(&mut self) -> Result<&'a [u8]> {
        let len = self.u64()?;
        match usize::try_from(len) {
            Ok(len) => self.take(len),
            Err(_) => Err(invalid("a journal segment ends inside a field")),
        }
    }

    fn load(&mut self) -> Result<JournalLoad> {
        let seed = self.u64()?;
        let mode = self.mode()?;
        let baseline_hash = self.u64()?;
        let overlay =
            match self.long()? {
                [] => None,
                // Every refusal of a whole segment's fields is `InvalidData`, an overlay of
                // another format version's among them.
                bytes => Some(Arc::new(Overlay::decode(bytes).map_err(|error| {
                    invalid(format!("a journal's overlay: {}", error.message()))
                })?)),
            };
        let count = self.count(12)?;
        let mut resources = Vec::with_capacity(count);
        for _ in 0..count {
            let component = ComponentKey(self.u64()?);
            resources.push(ComponentData { component, bytes: self.component()? });
        }
        let count = self.count(8)?;
        let mut transient_resources = Vec::with_capacity(count);
        for _ in 0..count {
            transient_resources.push(ComponentKey(self.u64()?));
        }
        let assets = if self.bit()? { Some(self.table()?) } else { None };
        Ok(JournalLoad {
            seed,
            mode,
            baseline_hash,
            overlay,
            resources,
            transient_resources,
            assets,
        })
    }

    fn loads(&mut self) -> Result<BTreeMap<RegionId, JournalLoad>> {
        self.map(8 + LOAD_BYTES, |reader| Ok((reader.region()?, reader.load()?)))
    }

    /// The header's part of segment zero's body, of the session `session`.
    pub(super) fn header(&mut self, session: SessionId) -> Result<JournalHeader> {
        Ok(JournalHeader {
            session,
            build: self.u64()?,
            game: self.u64()?,
            layout: self.u64()?,
            policy: RegionPolicy {
                activation_radius: self.u32()?,
                streaming_radius: self.u32()?,
                release_radius: self.u32()?,
            },
            pinned: self.regions()?,
            gravity: [canonical(self.u64()?)?, canonical(self.u64()?)?, canonical(self.u64()?)?],
            region_collision_bytes: self.u64()?,
        })
    }

    /// The checkpoint's part of segment zero's body.
    pub(super) fn checkpoint(&mut self) -> Result<Checkpoint> {
        Ok(Checkpoint {
            tick: Tick(self.u32()?),
            next_net_id: core::num::NonZeroU64::new(self.u64()?)
                .ok_or_else(|| invalid("a checkpoint's next network ID is zero"))?,
            binds: self.map(20, |reader| Ok((reader.predicted()?, reader.net_id()?)))?,
            regions: self.loads()?,
            session: self.session()?,
            services: self.map(16, |reader| Ok((reader.u64()?, reader.long()?.to_vec())))?,
        })
    }

    fn session(&mut self) -> Result<SessionState> {
        Ok(SessionState {
            claims: self.map(KEY_BYTES + 4, |reader| Ok((reader.key()?, reader.player()?)))?,
            anchors: self.map(KEY_BYTES + 4, |reader| Ok((reader.key()?, reader.u32()?)))?,
            targets: self.map(KEY_BYTES + 12, |reader| {
                Ok((reader.key()?, (reader.region()?, reader.u32()?)))
            })?,
            readiness: self.map(8, |reader| Ok((reader.player()?, reader.regions()?)))?,
            held_joins: self.map(12, |reader| Ok((reader.player()?, reader.region()?)))?,
            requested: self.regions()?,
        })
    }

    /// One frame of a later segment's body.
    fn frame(&mut self) -> Result<JournalFrame> {
        let tick = Tick(self.u32()?);
        let hash = if self.bit()? { Some(self.u64()?) } else { None };
        let time_scale =
            if self.bit()? { Some(TimeScale { thousandths: self.u32()? }) } else { None };
        let count = self.count(AssetFailure::ENCODED_LEN)?;
        let mut failures = Vec::with_capacity(count);
        for _ in 0..count {
            let failure = AssetFailure::from_bytes(&self.array()?);
            failures.push(failure.ok_or_else(|| invalid("an asset failure of no known kind"))?);
        }
        Ok(JournalFrame {
            tick,
            time_scale,
            failures,
            unloaded: self.regions()?,
            loaded: self.loads()?,
            assets: self.map(12, |reader| Ok((reader.region()?, reader.table()?)))?,
            modes: self.map(9, |reader| Ok((reader.region()?, reader.mode()?)))?,
            sessions: self.map(5, |reader| {
                let player = reader.player()?;
                let event = match reader.u8()? {
                    0 => SessionEvent::Join { region: reader.region()? },
                    1 => SessionEvent::Leave,
                    byte => return Err(invalid(format!("a session event is {byte}, of none"))),
                };
                Ok((player, event))
            })?,
            readiness: self.map(13, |reader| {
                let key = (reader.player()?, reader.region()?);
                let change = match reader.u8()? {
                    0 => ReadinessChange::Withdrawn,
                    1 => ReadinessChange::Ready,
                    byte => return Err(invalid(format!("a readiness is {byte}, of none"))),
                };
                Ok((key, change))
            })?,
            inputs: self.map(13, |reader| {
                let player = reader.player()?;
                let sample = PlayerSample {
                    input_tick: Tick(reader.u32()?),
                    substituted: reader.bit()?,
                    sample: reader.component()?,
                };
                Ok((player, sample))
            })?,
            hash,
        })
    }

    /// Appends the `count` frames of a later segment's body to `frames`, the first for
    /// `first` and each for the tick after the one before it.
    pub(super) fn frames(
        &mut self,
        first: Tick,
        count: u32,
        frames: &mut Vec<JournalFrame>,
    ) -> Result<()> {
        debug_assert!(count <= SEGMENT_TICKS, "checked against the prelude");
        for offset in 0..count {
            let frame = self.frame()?;
            if first.0.checked_add(offset) != Some(frame.tick.0) {
                return Err(invalid(format!(
                    "a journal's frame {offset} from tick {} is for tick {}",
                    first.0, frame.tick.0
                )));
            }
            frames.push(frame);
        }
        Ok(())
    }

    /// `InvalidData` unless every byte was read.
    pub(super) fn finish(self) -> Result<()> {
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err(invalid(format!("{} bytes follow a journal segment's body", self.rest.len())))
        }
    }
}
