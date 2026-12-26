//! Journal replay (architecture section 15.5): a checkpoint plus the input journal, a debug
//! and replay tool and not the save system. This module holds the journal's one shape, in
//! memory and in bytes (D201); `lactose-app` holds the writer, the reader's file access and
//! the replay driver, since they need a store, the IO pool and a clock.
//!
//! A journal is a header, a checkpoint and one frame per tick after it:
//!
//! - The [`JournalHeader`] says whose journal it is and what its world was built with,
//!   which decides hashed state and is in no frame. A replay driver builds from it alone
//!   and refuses a journal it cannot honour.
//! - The [`Checkpoint`] is the state the frames start from, in a form that travels: every
//!   loaded region as the bundle that rebuilds it ([`JournalLoad`]), the server's binds
//!   (D142), the session state no save carries ([`SessionState`]) and the bytes of the
//!   services that hold state no row carries ([`Checkpoint::services`], D124). A journal
//!   of a session's start has an empty one.
//! - A [`JournalFrame`] records what [`TickInput`] carried: a table as its `VersionTable`
//!   (a replay pins it again from a store), a bundle by the baseline's content hash with
//!   the overlay, resources and transient keys it carried (the replay fetches the baseline
//!   by its hash), samples, sessions, readiness and failures verbatim, and beside them the
//!   world hash the recorder took after the tick.
//!
//! On disk a journal is numbered segment files, each written whole and once
//! ([`segment_name`], [`encode_start`], [`encode_frames`]), read back by a
//! [`JournalReader`]. `README.md`, "Journal replay", states the byte form field by field,
//! what a reader refuses and where a journal ends.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use lactose_asset_api::{AssetFailure, VersionTable};
use lactose_bundle::{ComponentData, Overlay};
use lactose_core::{
    ComponentKey, Error, ErrorKind, NetId, PlayerId, PredictionKey, Result, StableKey, Tick, xxh64,
};
use lactose_ecs::{RegionId, RegionMode};
use lactose_math::ScalarBits;

use crate::input::{PlayerSample, RegionBundle, SessionEvent, TickInput};
use crate::readiness::ReadinessChange;
use crate::region::RegionPolicy;
use crate::time::TimeScale;

mod bytes;

use bytes::{Opened, Prelude, Reader, Writer};

/// The version of the segment byte form this build writes and the only one it reads. A
/// journal replays on the build that wrote it, so no reader migrates an older form and the
/// form reserves nothing for a later one.
pub const FORMAT_VERSION: u32 = 1;

/// The ticks a full segment holds: sixty, one second of simulation at
/// [`TICK_RATE_HZ`](crate::TICK_RATE_HZ). Segment zero holds the header and the checkpoint
/// and no frame; segment *n* from one on holds the frames of ticks
/// `checkpoint.tick + (n - 1) * 60 + 1` to `checkpoint.tick + n * 60`, so a segment's ticks
/// are a function of its number. Only the segment that ends a journal cleanly holds fewer,
/// none included.
pub const SEGMENT_TICKS: u32 = 60;

/// The length of a segment's fixed prelude, in bytes. Its last eight are the segment's
/// checksum ([`segment_checksum`]).
pub const PRELUDE_BYTES: usize = 64;

/// The longest segment, prelude included, in bytes: 256 MiB, the bound of one
/// `lactose-bundle` document. An encoder refuses to build a longer one and a reader
/// refuses one before reading its body; a segment whose frames carry more than this in
/// region loads is a write that failed.
pub const MAX_SEGMENT_BYTES: usize = 256 * 1024 * 1024;

/// The most bytes a [`JournalReader`] asks the allocator for, for each byte of a segment it
/// is given, beside the list of the journal's frames, which doubles as it grows: the copy the
/// segment's checksum is taken of, and its records, the dearest of which is a map of the
/// smallest entries there are.
pub const READ_FACTOR: usize = 16;

/// The file name of segment `number` in a journal's directory: the number as ten decimal
/// digits, then `.journal` (`0000000000.journal`), so the names sort in segment order.
#[must_use]
pub fn segment_name(number: u32) -> String {
    format!("{number:010}.journal")
}

/// The checksum `segment`'s prelude carries, in its last eight bytes: what
/// [`encode_frames`] is given as `previous` for the segment after it. It reads the field
/// and verifies nothing, so it is for bytes an encoder of this module just returned.
/// `InvalidData` for bytes shorter than [`PRELUDE_BYTES`].
pub fn segment_checksum(segment: &[u8]) -> Result<u64> {
    let field = segment
        .get(PRELUDE_BYTES - 8..PRELUDE_BYTES)
        .and_then(|bytes| <[u8; 8]>::try_from(bytes).ok())
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "shorter than a segment's prelude"))?;
    Ok(u64::from_le_bytes(field))
}

/// The key of a service's bytes in [`Checkpoint::services`]: the xxh64, seed zero, of the
/// service's declared name, as a component's key is of its own
/// (`lactose_core::ComponentKey::from_name`). The physics snapshot's is
/// `service_key("physics::snapshot")`, declared in `lactose-physics-api`.
#[must_use]
pub const fn service_key(name: &str) -> u64 {
    xxh64(name.as_bytes(), 0)
}

/// A session's identity: 128 bits its recorder was given when the journal started, in
/// every segment of the journal. It tells a segment of this session from one a different
/// session left in the same directory, in whatever format version that one was written,
/// and means nothing else: it is no secret, names no player and no build, and enters no
/// world.
///
/// Its source is the caller of `lactose_app::Server::start_journal`: the server binary
/// draws it from the entropy source it gives its network end (`lactose_net::random`), a
/// test or a recorded run gives it a constant or a seeded draw. It need not differ between
/// two runs into one directory. What joins a journal's segments is the chain: every
/// segment from one on names the checksum of the segment before it (`previous`), so a
/// segment a different run left under the same identity does not follow, and the journal
/// ends before it ([`JournalEnd::Foreign`]). Two runs whose segments are equal byte for
/// byte up to some number are one journal up to it, which is what they are: the chain
/// does not tell a run from an earlier run it repeats, and only a directory with no file
/// of an earlier run says whose end a reader found ([`JournalEnd::Stopped`]).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SessionId(pub [u8; 16]);

/// What a journal's world was built with, beside whose it is: everything that decides
/// hashed state and is in no frame (D201). A replay driver builds its world from the header
/// alone and refuses a journal it cannot honour: a `build` that is not its own, a `game`
/// that is not the one it was handed, a `layout` its store's cooked layout does not hash
/// to, a pinned region the layout lacks.
///
/// A journal is of an `Anchored` server world, the only kind a session runs. It records no
/// tick rate and no solver period: the first is a constant of the build, and no solver
/// rebuilds at a period.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct JournalHeader {
    /// The session's identity.
    pub session: SessionId,
    /// The boundary build ID of the binary that recorded (architecture section 9.1), as
    /// `lactose_app::boundary_build_id` gives it. A replay refuses a journal whose ID is
    /// not its own, on every platform, which is what holds the ID equal across them.
    pub build: u64,
    /// Which game of that binary recorded: the xxh64, seed zero, of the UTF-8 bytes of
    /// `lactose_app::Game::name`. The build ID does not cover the binary's own crate,
    /// where the `Game` value is written, and one binary may hold several games whose
    /// registries are equal and whose session appliers are not; a replay with another of
    /// them would pass every other check of the header and hash apart at the first join.
    /// So a replay is handed a `Game` and refuses a journal whose `game` is not that
    /// game's, before any step.
    pub game: u64,
    /// The content hash of the cooked `RegionLayout` the world's atlas was made from
    /// (`RegionLayout::content_hash`). The driver makes its atlas from its store's layout
    /// and refuses a journal whose hash differs.
    pub layout: u64,
    /// The region policy in force at the checkpoint: the world's `RegionPolicy` resource
    /// as the recorder reads it when the journal starts, which is the builder's unless
    /// `lactose-app` changed it through `world_mut` since. No frame of this format carries
    /// a change of it, so nothing changes it while a journal is being written; the lane
    /// that first turns a radius during a session puts the change in the frame.
    pub policy: RegionPolicy,
    /// The pinned regions of the world's `RegionControl::Anchored`, which a layout does
    /// not hold.
    pub pinned: BTreeSet<RegionId>,
    /// Gravity, as the canonical bits of its three components in `x`, `y`, `z` order
    /// (`Scalar::to_canonical_bits`).
    pub gravity: [ScalarBits; 3],
    /// The region collision budget (`PhysicsConfig::region_collision_bytes`). It and
    /// gravity are read from the world's physics service when the journal starts.
    pub region_collision_bytes: u64,
}

/// The session state a world holds and no save carries: every row a session wrote and what
/// the lifecycle and the readiness record hold (D201). All of it is `derived` or a service,
/// so it is in no region's records, and all of it decides hashed state, so a checkpoint
/// records it and a replay restores it before its first step
/// ([`Simulation::session_state`](crate::Simulation::session_state),
/// [`Simulation::restore_session`](crate::Simulation::restore_session)).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct SessionState {
    /// Every row with `ClaimedBy`, by the row's key, with the player: a player's character
    /// and every row that inherited its claim.
    pub claims: BTreeMap<StableKey, PlayerId>,
    /// Every row with [`StreamingAnchor`](crate::StreamingAnchor), with its priority.
    pub anchors: BTreeMap<StableKey, u32>,
    /// Every row with [`StreamingTarget`](crate::StreamingTarget), with the region it
    /// wants and its priority.
    pub targets: BTreeMap<StableKey, (RegionId, u32)>,
    /// The world's readiness record
    /// ([`PlayerReadiness::records`](crate::PlayerReadiness::records)).
    pub readiness: BTreeMap<PlayerId, BTreeSet<RegionId>>,
    /// The joins held for a region not loaded.
    pub held_joins: BTreeMap<PlayerId, RegionId>,
    /// The regions requested and not yet loaded.
    pub requested: BTreeSet<RegionId>,
}

/// The state a journal's frames start from, at its tick, in a form that travels.
///
/// It holds no row bytes of its own: a loaded region is the [`JournalLoad`] that rebuilds
/// it, which the recorder makes as a save makes a region's record (`lactose-persist`'s diff
/// of the region's export against its cooked baseline). The replay driver does not hand
/// them to the lifecycle, whose load under `Anchored` forces `Frozen`: before its first
/// step it creates each region through `Simulation::world_mut` with the seed and the mode
/// recorded, loads the baseline with the overlay, and inserts the resources and the table,
/// as `restored` of `tests/persist.rs` does. A journal of a session's start
/// ([`Checkpoint::start`]) has no region, no bind and no service bytes, and restores
/// nothing.
///
/// **What a checkpoint promises.** A replay from a checkpoint that is not a session's
/// start is bit-equal when the bytes of every service that holds state beside the rows are
/// in `services` and that service can restore itself to step as the recorded world did,
/// with three exceptions.
///
/// - The physics solver cannot restore itself while a joint row exists: a world restored
///   on the tick after a jointed body is frozen steps apart from the live one in the last
///   bits (`docs/verification.md`, "A world restored on the tick after a jointed body is
///   frozen"). So the recorder refuses, with `Unsupported`, such a checkpoint of a world
///   that holds a `physics::joint` row, and a journal of such a world starts at the
///   session's start or not at all, until the lane that brings the first joint to a
///   restored world settles that row.
/// - Change stamps are not in a checkpoint. A load stamps every row it places at the
///   current tick, so on the first replayed tick a system that reads `Changed<T>` or
///   `Added<T>` sees every row of every restored region, where the recorded world saw the
///   rows that tick changed. A server system that reads either and writes hashed state
///   replays apart from such a checkpoint. No system that ships does.
/// - A `derived` component or resource that is not in [`SessionState`] is not restored.
///   The engine's are rebuilt by the systems that own them before anything reads them; a
///   game's that is not rebuilt from persistent state within the first replayed tick
///   replays apart.
///
/// A journal of a session's start has none of the three, since it restores nothing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Checkpoint {
    /// The tick the state is of: the journal's first frame is for the tick after it.
    pub tick: Tick,
    /// The runtime `NetId` counter at the tick (`SavePoint::next_net_id`).
    pub next_net_id: core::num::NonZeroU64,
    /// Every bind the server's world held at the tick: one for each entity with a
    /// predicted origin, in the loaded regions and in the regions that were not loaded
    /// then, whose saved state the server's store held. The recorder reads them from the
    /// records of all of those regions, as a save's are read
    /// (`lactose_persist::Loader::binds` over the server's save point), and the replay
    /// driver builds its simulation with them
    /// ([`SimulationBuilder::binds`](crate::SimulationBuilder::binds)) before it loads the
    /// checkpoint's regions. Without them a row whose owner resided in an unloaded region
    /// loads under the owner's `Net` key where the recorded world held its predicted
    /// origin, and the replay hashes apart from its first tick (D142). Empty when no
    /// entity of the recorded world had a predicted origin, as at a fresh server's start.
    pub binds: BTreeMap<PredictionKey, NetId>,
    /// Every region loaded at the tick, as the bundle that rebuilds it: its seed, the mode
    /// in force, the baseline by content hash, the overlay of its rows against that
    /// baseline, its region resources and the asset table in force.
    pub regions: BTreeMap<RegionId, JournalLoad>,
    /// The session state at the tick.
    pub session: SessionState,
    /// What each service that holds state beside the rows gave at the tick, by
    /// [`service_key`]: opaque here, written and read back by `lactose-app`, which hands
    /// each back to its service after the regions load and before the first step. Not
    /// hashed state. A replay driver refuses, with `Unsupported`, a key no service of its
    /// build answers to. The physics snapshot is the one entry of milestone 4.
    pub services: BTreeMap<u64, Vec<u8>>,
}

impl Checkpoint {
    /// The checkpoint of a session's start: `tick` and `next_net_id` as the world was
    /// built with, and nothing else.
    #[must_use]
    pub fn start(tick: Tick, next_net_id: core::num::NonZeroU64) -> Self {
        Self {
            tick,
            next_net_id,
            binds: BTreeMap::new(),
            regions: BTreeMap::new(),
            session: SessionState::default(),
            services: BTreeMap::new(),
        }
    }
}

/// A header, the checkpoint the frames start from, and every frame after it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Journal {
    /// Whose journal it is and what its world was built with.
    pub header: JournalHeader,
    /// The state the journal starts from, at its tick.
    pub checkpoint: Checkpoint,
    /// One frame per tick after the checkpoint, ascending and without a gap.
    pub frames: Vec<JournalFrame>,
}

/// What one tick's [`TickInput`] carried, as recorded; the fields mirror it, in its
/// application order, with the tick before them and the hash after.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct JournalFrame {
    /// The tick the input was applied for.
    pub tick: Tick,
    /// The time scale from this tick on, if the frame set it.
    pub time_scale: Option<TimeScale>,
    /// The asset failures, verbatim.
    pub failures: Vec<AssetFailure>,
    /// The regions unloaded through the frame.
    pub unloaded: BTreeSet<RegionId>,
    /// The bundles that loaded, by region.
    pub loaded: BTreeMap<RegionId, JournalLoad>,
    /// The tables that entered, by region: the publish events of architecture section 9.3
    /// as journaled.
    pub assets: BTreeMap<RegionId, VersionTable>,
    /// The mode changes through the frame.
    pub modes: BTreeMap<RegionId, RegionMode>,
    /// The sessions, verbatim.
    pub sessions: BTreeMap<PlayerId, SessionEvent>,
    /// The readiness, verbatim.
    pub readiness: BTreeMap<(PlayerId, RegionId), ReadinessChange>,
    /// The players' inputs, verbatim.
    pub inputs: BTreeMap<PlayerId, PlayerSample>,
    /// The world hash after the tick ([`Simulation::hash`](crate::Simulation::hash)), which
    /// the recorder writes once the step has run; `None` from
    /// [`record`](JournalFrame::record), and in a frame whose hash the recorder could not
    /// take. A replay compares every hash a journal holds and counts the frames without
    /// one; the writer of `lactose-app` records one for every tick.
    pub hash: Option<u64>,
}

/// A bundle that loaded: everything it carried but the baseline, which the replay fetches
/// by its content hash.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct JournalLoad {
    /// The seed the region was created with.
    pub seed: u64,
    /// The mode the bundle carried.
    pub mode: RegionMode,
    /// The baseline's content hash (`Baseline::content_hash`).
    pub baseline_hash: u64,
    /// The overlay, or `None` for a cooked-state load.
    pub overlay: Option<Arc<Overlay>>,
    /// The persistent region resources the bundle carried.
    pub resources: Vec<ComponentData>,
    /// The transient region resources, by key.
    pub transient_resources: Vec<ComponentKey>,
    /// The table the bundle carried, as a `VersionTable`.
    pub assets: Option<VersionTable>,
}

impl JournalLoad {
    /// The record of `bundle`: what a frame holds for a region that loads, and what a
    /// checkpoint holds for a region loaded at its tick, from the bundle that would
    /// rebuild it.
    #[must_use]
    pub fn record(bundle: &RegionBundle) -> Self {
        Self {
            seed: bundle.seed,
            mode: bundle.mode,
            baseline_hash: bundle.baseline.content_hash(),
            overlay: bundle.overlay.clone(),
            resources: bundle.resources.clone(),
            transient_resources: bundle.transient_resources.clone(),
            assets: bundle.assets.as_ref().map(|table| table.table().clone()),
        }
    }
}

impl JournalFrame {
    /// The record of `input`, applied for `tick`, with no hash yet.
    #[must_use]
    pub fn record(tick: Tick, input: &TickInput) -> Self {
        let loaded = input
            .loaded
            .iter()
            .map(|(&region, bundle)| (region, JournalLoad::record(bundle)))
            .collect();
        Self {
            tick,
            time_scale: input.time_scale,
            failures: input.failures.clone(),
            unloaded: input.unloaded.clone(),
            loaded,
            assets: input
                .assets
                .iter()
                .map(|(&region, table)| (region, table.table().clone()))
                .collect(),
            modes: input.modes.clone(),
            sessions: input.sessions.clone(),
            readiness: input.readiness.clone(),
            inputs: input.inputs.clone(),
            hash: None,
        }
    }
}

/// The bytes of segment zero: the prelude, then `header` and `checkpoint`
/// (`README.md`, "Journal replay", gives every field). The writer hands them to
/// `Io::replace` under [`segment_name`]`(0)` and waits for the replace before it journals a
/// tick, so a journal with any frame on disk has its start there.
///
/// Fails with `InvalidData` for a checkpoint whose keys cannot travel (a `Placeholder`
/// key), for gravity bits that are not canonical and for a region resource longer than
/// `lactose_bundle::MAX_COMPONENT_BYTES`; with `ResourceExhausted` for one longer than
/// [`MAX_SEGMENT_BYTES`]. Its prelude's `previous` is zero.
pub fn encode_start(header: &JournalHeader, checkpoint: &Checkpoint) -> Result<Vec<u8>> {
    let mut writer = Writer::new(&Prelude::new(header.session, 0, false, checkpoint.tick, 0, 0));
    writer.header(header)?;
    writer.checkpoint(checkpoint)?;
    writer.finish()
}

/// The bytes of segment `number`, from one on: the prelude, then `frames`, which are the
/// frames of ticks `first`, `first + 1` and on. `previous` is the checksum of segment
/// `number - 1` as it was encoded ([`segment_checksum`]), which the prelude carries: a
/// writer therefore encodes a journal's segments one after another, in number order.
/// `last` marks the segment that ends a journal cleanly, the only one that may hold fewer
/// than [`SEGMENT_TICKS`] frames, none included.
///
/// Fails with `InvalidData` for a `number` of zero, for frames whose ticks do not ascend by
/// one from `first`, for more than [`SEGMENT_TICKS`] of them, for fewer without `last`,
/// and for a sample or a region resource longer than
/// `lactose_bundle::MAX_COMPONENT_BYTES`; with `ResourceExhausted` for a segment longer than [`MAX_SEGMENT_BYTES`]. It
/// does not know the checkpoint's tick or the segment before, so that `first` is the tick
/// the number calls for and `previous` the checksum of the segment before are the writer's
/// to hold and the reader's to check.
pub fn encode_frames(
    session: SessionId,
    number: u32,
    previous: u64,
    first: Tick,
    frames: &[JournalFrame],
    last: bool,
) -> Result<Vec<u8>> {
    let invalid = |message: String| Err(Error::new(ErrorKind::InvalidData, message));
    if number == 0 {
        return invalid("segment zero holds the header and the checkpoint, no frame".into());
    }
    let count = u32::try_from(frames.len()).unwrap_or(u32::MAX);
    if count > SEGMENT_TICKS || (count < SEGMENT_TICKS && !last) {
        return invalid(format!(
            "{} frames for a segment of {SEGMENT_TICKS}, marked last: {last}",
            frames.len()
        ));
    }
    let mut writer = Writer::new(&Prelude::new(session, number, last, first, count, previous));
    for (offset, frame) in (0..count).zip(frames) {
        if first.0.checked_add(offset) != Some(frame.tick.0) {
            return invalid(format!(
                "frame {offset} of a segment from tick {} is for tick {}",
                first.0, frame.tick.0
            ));
        }
        writer.frame(frame)?;
    }
    writer.finish()
}

/// Where a journal that was read ended. Each is a journal a replay runs: to its last
/// frame, and no further.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JournalEnd {
    /// At the segment its writer marked last: a session that stopped cleanly and lost no
    /// tick. Whose session is not in the bytes: where a run repeated an earlier run byte
    /// for byte and ended sooner, the earlier run's later segments follow in the chain
    /// and this is that run's stop. A directory that held no file of an earlier run is
    /// what proves the last run stopped.
    Stopped,
    /// Before segment `number`, which no file holds: the process ended before it wrote
    /// the segment, or the segment's write failed. What lies past the gap is not read.
    Missing {
        /// The first number with no file.
        number: u32,
    },
    /// Before segment `number`, which is not this journal's: it carries another session's
    /// identity, or it is whole and its `previous` is not the checksum of the segment read
    /// before it. A file an earlier run left in the directory.
    Foreign {
        /// The first number that is not this journal's.
        number: u32,
    },
}

/// Reads a journal from its segments' bytes, in number order: a state machine with no
/// file access, driven by `lactose_app::read_journal` or by a test with bytes of its own.
///
/// The caller asks [`wants`](Self::wants) for a number, [`give`](Self::give)s the bytes of
/// the file [`segment_name`] names for it, or `None` when there is no such file, and
/// repeats until `wants` is `None`; [`finish`](Self::finish) is the journal.
///
/// A segment ends the journal (`give` returns `Ok` and `wants` turns `None`) or refuses it
/// (`give` returns the error, `wants` turns `None` and `finish` returns the same kind).
/// No file for segment zero refuses it (`NotFound`), and no file for a number from one on
/// ends it ([`JournalEnd::Missing`]). **The bytes of a segment are judged by these checks,
/// in this order, and the first that applies is the answer:**
///
/// 1. Longer than [`MAX_SEGMENT_BYTES`]: refused, `ResourceExhausted`, whoever wrote it.
/// 2. Shorter than [`PRELUDE_BYTES`], or not begun with the magic: refused, `InvalidData`.
/// 3. A format version that is not [`FORMAT_VERSION`]. Its checksum cannot be checked, so
///    the identity alone decides, at the place it has in every version: segment zero, or a
///    later segment with segment zero's identity, is refused (`VersionMismatch`); a later
///    segment with another identity ends the journal ([`JournalEnd::Foreign`]).
/// 4. A body length that is not the bytes after the prelude, or a checksum that does not
///    hold: refused, `InvalidData`. This is a damaged segment, and it refuses whichever
///    run wrote it, since no field of it can be believed.
/// 5. From segment one on, an identity that is not segment zero's: ends the journal
///    (`Foreign`).
/// 6. From segment one on, a `previous` that is not the checksum of the segment read
///    before it: ends the journal (`Foreign`). It is whole, and another run wrote it.
/// 7. Anything else that does not hold: a number that is not the one asked for, a
///    `previous` in segment zero that is not zero, a first tick that is not the one the
///    number calls for, a flag with no meaning, an option's or a flag's byte that is
///    neither 0 nor 1, gravity bits that are not canonical, a table entry for
///    `AssetId::NONE`, a field outside its bound, a map or set out of order, bytes left
///    over, a frame or the flag for the last in segment zero, and from segment one on
///    frames that do not ascend by one, more than [`SEGMENT_TICKS`] frames, or fewer in a
///    segment not marked last: refused, `InvalidData`.
/// 8. Marked last: ends the journal ([`JournalEnd::Stopped`]).
///
/// So a damaged segment refuses the whole journal and is never taken as its end, and a
/// replay cannot pass on a recording that was cut short by damage. The price is stated: a
/// damaged or over-long file that an earlier run left at the number where this journal
/// ends refuses a journal that is good, and so does a file of the same identity in
/// another format version. The remedy is a directory with no file of an earlier run
/// (`crates/app/README.md`, "The session", *The files it finds*).
///
/// No bytes make it panic, and none make it ask for more memory than [`READ_FACTOR`]
/// states: a count is refused where the bytes that remain cannot hold it, before anything
/// is allocated for it.
#[derive(Debug, Default)]
pub struct JournalReader {
    /// The segments read so far, once segment zero is.
    journal: Option<Journal>,
    /// The number of the segment wanted next.
    next: u32,
    /// The checksum of the segment read last: the next one's `previous`.
    checksum: u64,
    /// Where the journal ended, or why it was refused.
    end: Option<Result<JournalEnd>>,
}

impl JournalReader {
    /// A reader that wants segment zero.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of the segment the reader takes next, or `None` once the journal has
    /// ended or been refused.
    #[must_use]
    pub fn wants(&self) -> Option<u32> {
        self.end.is_none().then_some(self.next)
    }

    /// Takes the bytes of the segment [`wants`](Self::wants) named, or `None` when no file
    /// holds it. See the type for what ends a journal and what is refused. `InvalidData`
    /// when the reader wants nothing.
    pub fn give(&mut self, segment: Option<&[u8]>) -> Result<()> {
        let Some(number) = self.wants() else {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "a segment was given to a journal that has ended",
            ));
        };
        let judged = match segment {
            Some(bytes) => self.judge(number, bytes),
            None if number == 0 => {
                Err(Error::new(ErrorKind::NotFound, "the journal has no segment zero"))
            }
            None => Ok(Some(JournalEnd::Missing { number })),
        };
        match judged {
            Ok(end) => {
                self.end = end.map(Ok);
                Ok(())
            }
            Err(error) => {
                // A refused journal is no journal: nothing of it is held on to.
                self.journal = None;
                self.end = Some(Err(Error::new(error.kind(), error.message().to_owned())));
                Err(error)
            }
        }
    }

    /// The journal read and where it ended, or the refusal. `InvalidData` while the reader
    /// still wants a segment.
    pub fn finish(self) -> Result<(Journal, JournalEnd)> {
        match (self.end, self.journal) {
            (Some(Ok(end)), Some(journal)) => Ok((journal, end)),
            (Some(Err(refusal)), _) => Err(refusal),
            _ => Err(Error::new(
                ErrorKind::InvalidData,
                format!("the journal still wants segment {}", self.next),
            )),
        }
    }

    /// The type's checks over the bytes of segment `number`, in their order: `None` for a
    /// segment taken with another to follow, and the end of the journal otherwise.
    fn judge(&mut self, number: u32, bytes: &[u8]) -> Result<Option<JournalEnd>> {
        let foreign = Ok(Some(JournalEnd::Foreign { number }));
        let own =
            |session| self.journal.as_ref().is_none_or(|journal| journal.header.session == session);
        let segment = match bytes::open(bytes)? {
            Opened::OtherVersion(version, session) if own(session) => {
                return Err(Error::new(
                    ErrorKind::VersionMismatch,
                    format!(
                        "segment {number} has format version {version}; this build reads \
                         {FORMAT_VERSION}"
                    ),
                ));
            }
            Opened::OtherVersion(..) => return foreign,
            Opened::Whole(segment) => segment,
        };
        if !own(segment.prelude.session) {
            return foreign;
        }
        if self.journal.is_some() && segment.prelude.previous != self.checksum {
            return foreign;
        }
        let last = self.take(number, segment.prelude, segment.body)?;
        self.checksum = segment.checksum;
        // A segment's frames end within the ticks, so its number is far from the last.
        self.next = number + 1;
        Ok(last.then_some(JournalEnd::Stopped))
    }

    /// The seventh check, and what it passes put into the journal: whether the segment is
    /// marked last.
    fn take(&mut self, number: u32, prelude: Prelude, mut body: Reader<'_>) -> Result<bool> {
        let invalid = |message: String| Err(Error::new(ErrorKind::InvalidData, message));
        if prelude.number != number {
            return invalid(format!("segment {number} says it is segment {}", prelude.number));
        }
        let last = prelude.last()?;
        let Some(journal) = &mut self.journal else {
            if last || prelude.count != 0 || prelude.previous != 0 {
                return invalid(
                    "segment zero is marked last, holds a frame or names a segment before it"
                        .into(),
                );
            }
            let header = body.header(prelude.session)?;
            let checkpoint = body.checkpoint()?;
            body.finish()?;
            if prelude.first != checkpoint.tick {
                return invalid(format!(
                    "segment zero names tick {} and its checkpoint is of tick {}",
                    prelude.first.0, checkpoint.tick.0
                ));
            }
            self.journal = Some(Journal { header, checkpoint, frames: Vec::new() });
            return Ok(false);
        };
        if prelude.count > SEGMENT_TICKS || (prelude.count < SEGMENT_TICKS && !last) {
            return invalid(format!(
                "segment {number} holds {} frames of {SEGMENT_TICKS}, marked last: {last}",
                prelude.count
            ));
        }
        let before = u64::from(number - 1) * u64::from(SEGMENT_TICKS);
        let first = u64::from(journal.checkpoint.tick.0) + before + 1;
        if u64::from(prelude.first.0) != first {
            return invalid(format!(
                "segment {number} begins at tick {} and its number calls for {first}",
                prelude.first.0
            ));
        }
        journal.frames.reserve(prelude.count as usize);
        body.frames(prelude.first, prelude.count, &mut journal.frames)?;
        body.finish()?;
        Ok(last)
    }
}
