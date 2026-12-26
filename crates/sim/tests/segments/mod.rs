//! Journals for the tests of their bytes: drawn from a seed, and read by a second reader
//! written from the README's text ("Journal replay", *The byte form* and *Reading*) with
//! nothing of `src/journal/` but the types it answers with. It shares no order of work with
//! the crate's own: it reads all the files first, parses what their numbers call for, and
//! judges after.

#![allow(dead_code, reason = "two test targets hold this module and each uses its part")]

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU64;
use std::sync::Arc;

use lactose_asset_api::{AssetFailure, AssetId, AssetVersion, VersionTable};
use lactose_bundle::{ComponentData, ComponentSchema, FieldLayout, Overlay, Record};
use lactose_core::{
    ComponentKey, ErrorKind, FieldId, NetId, PlayerId, PredictionKey, StableKey, Tick,
};
use lactose_ecs::{RegionId, RegionMode};
use lactose_math::Scalar;
use lactose_sim::journal::{
    self, Checkpoint, Journal, JournalEnd, JournalFrame, JournalHeader, JournalLoad, SessionId,
    SessionState,
};
use lactose_sim::{PlayerSample, ReadinessChange, RegionPolicy, SessionEvent, TimeScale};
use xxhash_rust::xxh64::xxh64;

// ---- Drawing ----

/// Words from a seed: the hash of a counter.
pub struct Draws {
    seed: u64,
    drawn: u64,
}

impl Draws {
    pub fn new(seed: u64) -> Self {
        Self { seed, drawn: 0 }
    }

    pub fn word(&mut self) -> u64 {
        self.drawn += 1;
        xxh64(&self.drawn.to_le_bytes(), self.seed)
    }

    /// Below `bound`, or zero for a bound of zero.
    pub fn below(&mut self, bound: usize) -> usize {
        (self.word() % bound.max(1) as u64) as usize
    }

    pub fn range(&mut self, len: usize) -> std::ops::Range<usize> {
        let (a, b) = (self.below(len + 1), self.below(len + 1));
        a.min(b)..a.max(b)
    }

    pub fn flip(&mut self) -> bool {
        self.word() & 1 == 1
    }

    pub fn short(&mut self) -> u32 {
        self.word() as u32
    }

    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.word() as u8).collect()
    }

    /// At most `most` of what `draw` draws.
    fn some<T, C: FromIterator<T>>(
        &mut self,
        most: usize,
        mut draw: impl FnMut(&mut Self) -> T,
    ) -> C {
        let count = self.below(most + 1);
        (0..count).map(|_| draw(self)).collect()
    }

    fn option<T>(&mut self, draw: impl FnOnce(&mut Self) -> T) -> Option<T> {
        self.flip().then(|| draw(self))
    }

    fn region(&mut self) -> RegionId {
        RegionId(self.word())
    }

    fn player(&mut self) -> PlayerId {
        PlayerId(self.short())
    }

    fn net(&mut self) -> NetId {
        NetId::from_bits(self.word() | 1).unwrap()
    }

    fn origin(&mut self) -> PredictionKey {
        PredictionKey {
            player: self.player(),
            input_tick: Tick(self.short()),
            ordinal: self.short(),
        }
    }

    fn key(&mut self) -> StableKey {
        if self.flip() { StableKey::Net(self.net()) } else { StableKey::Predicted(self.origin()) }
    }

    fn mode(&mut self) -> RegionMode {
        [RegionMode::Simulated, RegionMode::Frozen, RegionMode::Replicated][self.below(3)]
    }

    fn table(&mut self) -> VersionTable {
        let mut table = VersionTable::new();
        for _ in 0..self.below(3) {
            let version = AssetVersion::from_bits(self.word() | 1).unwrap();
            table.set(AssetId::from_bits(self.word() | 1), version);
        }
        table
    }

    /// An overlay of a destroyed, a changed and a spawned row, or of fewer.
    fn overlay(&mut self) -> Overlay {
        let component = ComponentKey(self.word());
        let field = FieldLayout { id: FieldId(1), offset: 0, size: 4 };
        let schema = ComponentSchema::new(component, 1, 8, self.word(), [field]).unwrap();
        let data = ComponentData { component, bytes: self.bytes(8) };
        let cooked = self.word() >> 2;
        let mut records = vec![
            Record::Destroy { id: NetId::cooked(cooked | 1) },
            Record::AddComponent { id: NetId::cooked((cooked | 1) + 1), data: data.clone() },
            Record::Spawn {
                id: NetId::from_bits(1 + u64::from(self.short())).unwrap(),
                components: vec![data],
            },
        ];
        records.truncate(self.below(4));
        Overlay::new(self.word(), [schema], records).unwrap()
    }

    fn load(&mut self) -> JournalLoad {
        JournalLoad {
            seed: self.word(),
            mode: self.mode(),
            baseline_hash: self.word(),
            overlay: self.option(|draws| Arc::new(draws.overlay())),
            resources: self.some(2, |draws| ComponentData {
                component: ComponentKey(draws.word()),
                bytes: draws.some(12, |draws| draws.word() as u8),
            }),
            transient_resources: self.some(2, |draws| ComponentKey(draws.word())),
            assets: self.option(Self::table),
        }
    }

    pub fn session(&mut self) -> SessionId {
        SessionId(self.bytes(16).try_into().unwrap())
    }

    pub fn header(&mut self, session: SessionId) -> JournalHeader {
        JournalHeader {
            session,
            build: self.word(),
            game: self.word(),
            layout: self.word(),
            policy: RegionPolicy {
                activation_radius: self.short(),
                streaming_radius: self.short(),
                release_radius: self.short(),
            },
            pinned: self.some(3, Self::region),
            gravity: [0, -10, 3].map(|part| Scalar::from_i32(part).to_canonical_bits()),
            region_collision_bytes: self.word(),
        }
    }

    pub fn checkpoint(&mut self, tick: Tick) -> Checkpoint {
        Checkpoint {
            tick,
            next_net_id: NonZeroU64::new(self.word() | 1).unwrap(),
            binds: self.some(2, |draws| (draws.origin(), draws.net())),
            regions: self.some(2, |draws| (draws.region(), draws.load())),
            session: SessionState {
                claims: self.some(2, |draws| (draws.key(), draws.player())),
                anchors: self.some(2, |draws| (draws.key(), draws.short())),
                targets: self.some(2, |draws| (draws.key(), (draws.region(), draws.short()))),
                readiness: self
                    .some(2, |draws| (draws.player(), draws.some(3, |draws| draws.region()))),
                held_joins: self.some(2, |draws| (draws.player(), draws.region())),
                requested: self.some(3, Self::region),
            },
            services: self
                .some(2, |draws| (draws.word(), draws.some(20, |draws| draws.word() as u8))),
        }
    }

    pub fn frame(&mut self, tick: Tick) -> JournalFrame {
        // Most ticks of a session carry inputs alone.
        let rare = usize::from(self.below(8) == 0);
        JournalFrame {
            tick,
            time_scale: self.option(|draws| TimeScale { thousandths: draws.short() }),
            failures: self.some(2 * rare, |draws| AssetFailure {
                id: AssetId::from_bits(draws.word()),
                version: AssetVersion::from_bits(draws.word() & 1),
                kind: [ErrorKind::NotFound, ErrorKind::Io, ErrorKind::Platform][draws.below(3)],
            }),
            unloaded: self.some(2 * rare, Self::region),
            loaded: self.some(2 * rare, |draws| (draws.region(), draws.load())),
            assets: self.some(2 * rare, |draws| (draws.region(), draws.table())),
            modes: self.some(2 * rare, |draws| (draws.region(), draws.mode())),
            sessions: self.some(2 * rare, |draws| {
                let join = SessionEvent::Join { region: draws.region() };
                (draws.player(), if draws.flip() { join } else { SessionEvent::Leave })
            }),
            readiness: self.some(2 * rare, |draws| {
                let ready = draws.flip();
                let change =
                    if ready { ReadinessChange::Ready } else { ReadinessChange::Withdrawn };
                ((draws.player(), draws.region()), change)
            }),
            inputs: self.some(3, |draws| {
                let sample = PlayerSample {
                    input_tick: Tick(draws.short()),
                    substituted: draws.flip(),
                    sample: draws.some(12, |draws| draws.word() as u8),
                };
                (draws.player(), sample)
            }),
            hash: self.option(Self::word),
        }
    }

    /// A journal whose last segment holds `tail` frames, after `full` of sixty.
    pub fn journal(&mut self, session: SessionId, full: u32, tail: u32) -> Journal {
        let start = self.short() >> 1;
        Journal {
            header: self.header(session),
            checkpoint: self.checkpoint(Tick(start)),
            frames: (1..=full * journal::SEGMENT_TICKS + tail)
                .map(|offset| self.frame(Tick(start + offset)))
                .collect(),
        }
    }
}

/// The segments of `journal`, the last marked so.
pub fn segments(journal: &Journal) -> Vec<Vec<u8>> {
    let mut segments = vec![journal::encode_start(&journal.header, &journal.checkpoint).unwrap()];
    let mut rest = &journal.frames[..];
    let mut last = false;
    while !last {
        let number = segments.len() as u32;
        let (frames, after) = rest.split_at(rest.len().min(journal::SEGMENT_TICKS as usize));
        last = frames.len() < journal::SEGMENT_TICKS as usize;
        let first = Tick(journal.checkpoint.tick.0 + (number - 1) * journal::SEGMENT_TICKS + 1);
        let previous = journal::segment_checksum(&segments[segments.len() - 1]).unwrap();
        let session = journal.header.session;
        segments
            .push(journal::encode_frames(session, number, previous, first, frames, last).unwrap());
        rest = after;
    }
    segments
}

/// Gives a segment's prelude the length and the checksum its bytes have now, so that a
/// change inside it is met by what reads the field and not by the checksum.
pub fn seal(segment: &mut [u8]) {
    let Some(body) = segment.len().checked_sub(64) else { return };
    segment[48..56].copy_from_slice(&(body as u64).to_le_bytes());
    let covered = [&segment[..56], &segment[64..]].concat();
    segment[56..64].copy_from_slice(&xxh64(&covered, 0).to_le_bytes());
}

/// The crate's reader over files by number.
pub fn read(files: &[Option<Vec<u8>>]) -> Result<(Journal, JournalEnd), ErrorKind> {
    let mut reader = journal::JournalReader::new();
    while let Some(number) = reader.wants() {
        let file = files.get(number as usize).and_then(Option::as_deref);
        // A refusal is told twice, by the call that met it and at the end.
        if let Err(refusal) = reader.give(file) {
            assert_eq!(reader.wants(), None);
            assert_eq!(reader.finish().unwrap_err().kind(), refusal.kind());
            return Err(refusal.kind());
        }
    }
    reader.finish().map_err(|error| error.kind())
}

// ---- The second reader ----

/// The bytes of a segment not read yet. Every method answers `None` for what the text
/// refuses.
struct Text<'a>(&'a [u8]);

impl<'a> Text<'a> {
    fn bytes(&mut self, len: u64) -> Option<&'a [u8]> {
        let len = usize::try_from(len).ok()?;
        let taken = self.0.get(..len)?;
        self.0 = &self.0[len..];
        Some(taken)
    }

    /// A little-endian integer of `width` bytes.
    fn number(&mut self, width: u64) -> Option<u64> {
        let bytes = self.bytes(width)?;
        Some(bytes.iter().rev().fold(0, |number, &byte| number << 8 | u64::from(byte)))
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.number(1)? as u8)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(self.number(4)? as u32)
    }

    fn u64(&mut self) -> Option<u64> {
        self.number(8)
    }

    fn list<T>(&mut self, mut item: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let mut list = Vec::new();
        for _ in 0..self.u32()? {
            list.push(item(self)?);
        }
        Some(list)
    }

    fn map<K: Ord, V>(
        &mut self,
        entry: impl FnMut(&mut Self) -> Option<(K, V)>,
    ) -> Option<BTreeMap<K, V>> {
        let list = self.list(entry)?;
        let ascends = list.windows(2).all(|pair| pair[0].0 < pair[1].0);
        ascends.then(|| list.into_iter().collect())
    }

    fn flag(&mut self) -> Option<bool> {
        let byte = self.u8()?;
        (byte <= 1).then_some(byte == 1)
    }

    fn option<T>(&mut self, value: impl FnOnce(&mut Self) -> Option<T>) -> Option<Option<T>> {
        if self.flag()? { value(self).map(Some) } else { Some(None) }
    }

    fn region(&mut self) -> Option<RegionId> {
        self.u64().map(RegionId)
    }

    fn player(&mut self) -> Option<PlayerId> {
        self.u32().map(PlayerId)
    }

    fn regions(&mut self) -> Option<BTreeSet<RegionId>> {
        Some(self.map(|text| Some((text.region()?, ())))?.into_keys().collect())
    }

    fn origin(&mut self) -> Option<PredictionKey> {
        let (player, input_tick, ordinal) = (self.player()?, Tick(self.u32()?), self.u32()?);
        Some(PredictionKey { player, input_tick, ordinal })
    }

    fn key(&mut self) -> Option<StableKey> {
        match self.u8()? {
            0 => NetId::from_bits(self.u64()?).map(StableKey::Net),
            1 => self.origin().map(StableKey::Predicted),
            _ => None,
        }
    }

    fn mode(&mut self) -> Option<RegionMode> {
        let modes = [RegionMode::Simulated, RegionMode::Frozen, RegionMode::Replicated];
        modes.get(usize::from(self.u8()?)).copied()
    }

    fn table(&mut self) -> Option<VersionTable> {
        let entries = self.map(|text| Some((text.u64()?, text.u64()?)))?;
        let mut table = VersionTable::new();
        for (id, version) in entries {
            if id == 0 {
                return None;
            }
            table.set(AssetId::from_bits(id), AssetVersion::from_bits(version)?);
        }
        Some(table)
    }

    /// A component's or a sample's bytes, of at most 16 KiB.
    fn component(&mut self) -> Option<Vec<u8>> {
        let len = self.u32()?;
        if len > 16 * 1024 { None } else { self.bytes(len.into()).map(<[u8]>::to_vec) }
    }

    fn load(&mut self) -> Option<JournalLoad> {
        let (seed, mode, baseline_hash, length) =
            (self.u64()?, self.mode()?, self.u64()?, self.u64()?);
        let overlay = match self.bytes(length)? {
            [] => None,
            document => Some(Arc::new(Overlay::decode(document).ok()?)),
        };
        let resources = self.list(|text| {
            Some(ComponentData { component: ComponentKey(text.u64()?), bytes: text.component()? })
        })?;
        let transient_resources = self.list(|text| text.u64().map(ComponentKey))?;
        let assets = self.option(Self::table)?;
        Some(JournalLoad {
            seed,
            mode,
            baseline_hash,
            overlay,
            resources,
            transient_resources,
            assets,
        })
    }

    fn loads(&mut self) -> Option<BTreeMap<RegionId, JournalLoad>> {
        self.map(|text| Some((text.region()?, text.load()?)))
    }

    fn start(&mut self, session: SessionId) -> Option<(JournalHeader, Checkpoint)> {
        let (build, game, layout) = (self.u64()?, self.u64()?, self.u64()?);
        let policy = RegionPolicy {
            activation_radius: self.u32()?,
            streaming_radius: self.u32()?,
            release_radius: self.u32()?,
        };
        let pinned = self.regions()?;
        let gravity = [self.u64()?, self.u64()?, self.u64()?];
        if gravity.iter().any(|&b| Scalar::from_canonical_bits(b).to_canonical_bits() != b) {
            return None;
        }
        let region_collision_bytes = self.u64()?;
        let header = JournalHeader {
            session,
            build,
            game,
            layout,
            policy,
            pinned,
            gravity,
            region_collision_bytes,
        };
        let tick = Tick(self.u32()?);
        let next_net_id = NonZeroU64::new(self.u64()?)?;
        let binds = self.map(|text| Some((text.origin()?, NetId::from_bits(text.u64()?)?)))?;
        let regions = self.loads()?;
        let claims = self.map(|text| Some((text.key()?, text.player()?)))?;
        let anchors = self.map(|text| Some((text.key()?, text.u32()?)))?;
        let targets = self.map(|text| Some((text.key()?, (text.region()?, text.u32()?))))?;
        let readiness = self.map(|text| Some((text.player()?, text.regions()?)))?;
        let held_joins = self.map(|text| Some((text.player()?, text.region()?)))?;
        let requested = self.regions()?;
        let services = self.map(|text| {
            let (key, length) = (text.u64()?, text.u64()?);
            Some((key, text.bytes(length)?.to_vec()))
        })?;
        let session = SessionState { claims, anchors, targets, readiness, held_joins, requested };
        let checkpoint = Checkpoint { tick, next_net_id, binds, regions, session, services };
        Some((header, checkpoint))
    }

    fn frame(&mut self) -> Option<JournalFrame> {
        let tick = Tick(self.u32()?);
        let hash = self.option(Self::u64)?;
        let time_scale = self.option(Self::u32)?.map(|thousandths| TimeScale { thousandths });
        let failures = self.list(|text| {
            let (id, version, code) = (text.u64()?, text.u64()?, text.u8()?);
            Some(AssetFailure {
                id: AssetId::from_bits(id),
                version: AssetVersion::from_bits(version),
                kind: ErrorKind::from_u8(code)?,
            })
        })?;
        let unloaded = self.regions()?;
        let loaded = self.loads()?;
        let assets = self.map(|text| Some((text.region()?, text.table()?)))?;
        let modes = self.map(|text| Some((text.region()?, text.mode()?)))?;
        let sessions = self.map(|text| {
            let (player, join) = (text.player()?, !text.flag()?);
            let event = if join {
                SessionEvent::Join { region: text.region()? }
            } else {
                SessionEvent::Leave
            };
            Some((player, event))
        })?;
        let readiness = self.map(|text| {
            let (player, region, ready) = (text.player()?, text.region()?, text.flag()?);
            let change = if ready { ReadinessChange::Ready } else { ReadinessChange::Withdrawn };
            Some(((player, region), change))
        })?;
        let inputs = self.map(|text| {
            let (player, input_tick) = (text.player()?, Tick(text.u32()?));
            let (substituted, sample) = (text.flag()?, text.component()?);
            Some((player, PlayerSample { input_tick, substituted, sample }))
        })?;
        Some(JournalFrame {
            tick,
            time_scale,
            failures,
            unloaded,
            loaded,
            assets,
            modes,
            sessions,
            readiness,
            inputs,
            hash,
        })
    }
}

/// What the README says a reader makes of `files`, by number.
pub fn read_by_the_text(files: &[Option<Vec<u8>>]) -> Result<(Journal, JournalEnd), ErrorKind> {
    let mut journal: Option<Journal> = None;
    let mut chain = [0; 8];
    for number in 0.. {
        let ended = |journal: Option<Journal>, end| Ok((journal.expect("zero was read"), end));
        let Some(bytes) = files.get(number as usize).and_then(Option::as_ref) else {
            if number == 0 {
                return Err(ErrorKind::NotFound);
            }
            return ended(journal, JournalEnd::Missing { number });
        };
        if bytes.len() > 256 * 1024 * 1024 {
            return Err(ErrorKind::ResourceExhausted);
        }
        if bytes.len() < 64 || !bytes.starts_with(b"LJRN") {
            return Err(ErrorKind::InvalidData);
        }
        let (prelude, body) = bytes.split_at(64);
        let word = |at: usize| u32::from_le_bytes(prelude[at..at + 4].try_into().unwrap());
        let session = SessionId(prelude[8..24].try_into().unwrap());
        let foreign = journal.as_ref().is_some_and(|journal| journal.header.session != session);
        if word(4) != 1 {
            if foreign {
                return ended(journal, JournalEnd::Foreign { number });
            }
            return Err(ErrorKind::VersionMismatch);
        }
        let whole = prelude[48..56] == (body.len() as u64).to_le_bytes()
            && prelude[56..] == xxh64(&[&prelude[..56], body].concat(), 0).to_le_bytes();
        if !whole {
            return Err(ErrorKind::InvalidData);
        }
        if foreign || (journal.is_some() && prelude[40..48] != chain) {
            return ended(journal, JournalEnd::Foreign { number });
        }
        chain.copy_from_slice(&prelude[56..]);
        let (flags, first, count) = (word(28), word(32), word(36));
        let mut text = Text(body);
        let read = match &mut journal {
            None => text
                .start(session)
                .filter(|(_, checkpoint)| {
                    [word(24), flags, count] == [0; 3]
                        && prelude[40..48] == [0; 8]
                        && first == checkpoint.tick.0
                })
                .map(|(header, checkpoint)| {
                    journal = Some(Journal { header, checkpoint, frames: Vec::new() });
                }),
            Some(journal) => {
                let calls_for =
                    i64::from(journal.checkpoint.tick.0) + i64::from(number - 1) * 60 + 1;
                let shape = word(24) == number
                    && flags <= 1
                    && i64::from(first) == calls_for
                    && (count == 60 || (count < 60 && flags == 1));
                shape
                    .then(|| (0..count).map(|_| text.frame()).collect::<Option<Vec<_>>>())
                    .flatten()
                    .filter(|frames| {
                        (calls_for..).zip(frames).all(|(tick, frame)| tick == frame.tick.0.into())
                    })
                    .map(|frames| journal.frames.extend(frames))
            }
        };
        if read.is_none() || !text.0.is_empty() {
            return Err(ErrorKind::InvalidData);
        }
        if flags == 1 {
            return ended(journal, JournalEnd::Stopped);
        }
    }
    unreachable!("some number has no file")
}
