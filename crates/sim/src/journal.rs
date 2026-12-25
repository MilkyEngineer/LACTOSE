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
//!
//! Facade (D201): the shapes, the constants and the rules are final; the encoders, the
//! reader and the two `Simulation` calls that capture and restore session state are
//! `todo!()` until lane `journal` builds them.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: the encoders and the reader are todo!() until lane `journal` builds \
              them, which removes this"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use lactose_asset_api::{AssetFailure, VersionTable};
use lactose_bundle::{ComponentData, Overlay};
use lactose_core::{ComponentKey, NetId, PlayerId, PredictionKey, Result, StableKey, Tick, xxh64};
use lactose_ecs::{RegionId, RegionMode};
use lactose_math::ScalarBits;

use crate::input::{PlayerSample, RegionBundle, SessionEvent, TickInput};
use crate::readiness::ReadinessChange;
use crate::region::RegionPolicy;
use crate::time::TimeScale;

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

/// The length of a segment's fixed prelude, in bytes.
pub const PRELUDE_BYTES: usize = 56;

/// The longest segment, prelude included, in bytes: 256 MiB, the bound of one
/// `lactose-bundle` document. An encoder refuses to build a longer one and a reader
/// refuses one before reading its body; a segment whose frames carry more than this in
/// region loads is a write that failed.
pub const MAX_SEGMENT_BYTES: usize = 256 * 1024 * 1024;

/// The file name of segment `number` in a journal's directory: the number as ten decimal
/// digits, then `.journal` (`0000000000.journal`), so the names sort in segment order.
#[must_use]
pub fn segment_name(number: u32) -> String {
    format!("{number:010}.journal")
}

/// The key of a service's bytes in [`Checkpoint::services`]: the xxh64, seed zero, of the
/// service's declared name, as a component's key is of its own
/// (`lactose_core::ComponentKey::from_name`). The physics snapshot's is
/// `service_key("physics::snapshot")`, declared in `lactose-physics-api` (lane `journal`).
#[must_use]
pub const fn service_key(name: &str) -> u64 {
    xxh64(name.as_bytes(), 0)
}

/// A session's identity: 128 bits its recorder was given when the journal started, in
/// every segment of the journal. It tells a segment of this session from one a different
/// run left in the same directory and means nothing else: it is no secret, names no player
/// and no build, and enters no world.
///
/// Its source is the caller of `lactose_app::Server::start_journal`: the server binary
/// draws it from the entropy source it gives its network end (`lactose_net::random`), a
/// test or a recorded run gives it a constant or a seeded draw. Two sessions written into
/// one directory with one identity are read as one journal up to the first tick that does
/// not follow.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SessionId(pub [u8; 16]);

/// What a journal's world was built with, beside whose it is: everything that decides
/// hashed state and is in no frame (D201). A replay driver builds its world from the header
/// alone and refuses a journal it cannot honour: a `build` that is not its own, a `layout`
/// its store's cooked layout does not hash to, a pinned region the layout lacks.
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
    /// The content hash of the cooked `RegionLayout` the world's atlas was made from
    /// (`RegionLayout::content_hash`). The driver makes its atlas from its store's layout
    /// and refuses a journal whose hash differs.
    pub layout: u64,
    /// The region policy the world was built with. It does not change after the build
    /// until a frame carries a change, which no frame of this format does.
    pub policy: RegionPolicy,
    /// The pinned regions of `RegionControl::Anchored`.
    pub pinned: BTreeSet<RegionId>,
    /// Gravity, as the canonical bits of its three components in `x`, `y`, `z` order
    /// (`Scalar::to_canonical_bits`).
    pub gravity: [ScalarBits; 3],
    /// The region collision budget (`PhysicsConfig::region_collision_bytes`).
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
/// of the region's export against its cooked baseline), so a checkpoint is read back
/// through the one path a load takes. A journal of a session's start
/// ([`Checkpoint::start`]) has no region, no bind and no service bytes, and restores
/// nothing.
///
/// **What a checkpoint promises.** A replay from a checkpoint that is not a session's
/// start is bit-equal when the bytes of every service that holds state beside the rows are
/// in `services` and that service can restore itself to step as the recorded world did.
/// The physics solver cannot while a joint row exists: a world restored on the tick after
/// a jointed body is frozen steps apart from the live one in the last bits
/// (`docs/verification.md`, "A world restored on the tick after a jointed body is
/// frozen"). So the recorder refuses, with `Unsupported`, such a checkpoint of a world
/// that holds a `physics::joint` row, and a journal of such a world starts at the
/// session's start or not at all, until the lane that brings the first joint to a restored
/// world settles that row.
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
/// key) and with `ResourceExhausted` for one longer than [`MAX_SEGMENT_BYTES`].
pub fn encode_start(header: &JournalHeader, checkpoint: &Checkpoint) -> Result<Vec<u8>> {
    todo!()
}

/// The bytes of segment `number`, from one on: the prelude, then `frames`, which are the
/// frames of ticks `first`, `first + 1` and on. `last` marks the segment that ends a
/// journal cleanly, the only one that may hold fewer than [`SEGMENT_TICKS`] frames, none
/// included.
///
/// Fails with `InvalidData` for a `number` of zero, for frames whose ticks do not ascend by
/// one from `first`, for more than [`SEGMENT_TICKS`] of them, and for fewer without
/// `last`; with `ResourceExhausted` for a segment longer than [`MAX_SEGMENT_BYTES`]. It
/// does not know the checkpoint's tick, so that `first` is the tick the number calls for is
/// the writer's to hold and the reader's to check.
pub fn encode_frames(
    session: SessionId,
    number: u32,
    first: Tick,
    frames: &[JournalFrame],
    last: bool,
) -> Result<Vec<u8>> {
    todo!()
}

/// Where a journal that was read ended. Each is a journal a replay runs: to its last
/// frame, and no further.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JournalEnd {
    /// At the segment its writer marked last: a session that stopped cleanly and lost no
    /// tick.
    Stopped,
    /// Before segment `number`, which no file holds: the process ended before it wrote
    /// the segment, or the segment's write failed. What lies past the gap is not read.
    Missing {
        /// The first number with no file.
        number: u32,
    },
    /// Before segment `number`, which carries another session's identity: a file an
    /// earlier run left in the directory.
    Foreign {
        /// The first number that is another session's.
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
/// **What ends a journal** (`give` returns `Ok` and `wants` turns `None`): no file for a
/// number from one on ([`JournalEnd::Missing`]); a segment whose session identity is not
/// segment zero's, whatever format version wrote it ([`JournalEnd::Foreign`]); the segment
/// marked last ([`JournalEnd::Stopped`]).
///
/// **What is refused** (`give` returns the error, `wants` turns `None` and `finish`
/// returns the same kind): no file for segment zero (`NotFound`); bytes that do not begin
/// with a segment's magic, a length or checksum that does not hold, a field outside its
/// bound, bytes left over, a number that is not the one asked for, a first tick that is
/// not the one the number calls for, frames that do not ascend by one, more than
/// [`SEGMENT_TICKS`] frames, or fewer in a segment not marked last (`InvalidData`); a
/// segment of this session in a format version that is not [`FORMAT_VERSION`]
/// (`VersionMismatch`); a segment longer than [`MAX_SEGMENT_BYTES`] (`ResourceExhausted`).
/// A damaged segment refuses the whole journal and is never taken as its end, so a replay
/// cannot pass on a recording that was cut short by damage.
#[derive(Debug, Default)]
pub struct JournalReader {
    journal: Option<Journal>,
    next: u32,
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
        todo!()
    }

    /// Takes the bytes of the segment [`wants`](Self::wants) named, or `None` when no file
    /// holds it. See the type for what ends a journal and what is refused. `InvalidData`
    /// when the reader wants nothing.
    pub fn give(&mut self, segment: Option<&[u8]>) -> Result<()> {
        todo!()
    }

    /// The journal read and where it ended, or the refusal. `InvalidData` while the reader
    /// still wants a segment.
    pub fn finish(self) -> Result<(Journal, JournalEnd)> {
        todo!()
    }
}
