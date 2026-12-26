//! The writer: what a server's core holds of its journal, the checkpoint and the header a
//! start records, and the background task that encodes a segment and replaces its file.
//!
//! One task at a time. A segment's prelude holds the checksum of the segment before it, and
//! a journal on disk has no gap, so a task starts when the one before it has ended well and
//! what is full meanwhile waits here. The step moves frames in and asks whether the task has
//! ended; it never waits for it.

use std::collections::VecDeque;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use lactose_asset_api::{AssetHandle, PinnedTable};
use lactose_bundle::{Baseline, RegionLayout};
use lactose_core::{Error, ErrorKind, Result, Tick, xxh64};
use lactose_ecs::{RegionId, RegionMode};
use lactose_io::Io;
use lactose_persist::{Loader, Migrations, RegionRecords};
use lactose_physics_api::{Physics, SNAPSHOT_NAME};
use lactose_sim::journal::{
    Checkpoint, JournalFrame, JournalHeader, JournalLoad, SEGMENT_TICKS, SessionId, encode_frames,
    encode_start, segment_checksum, segment_name, service_key,
};
use lactose_sim::{RegionAtlas, RegionControl, RegionPolicy, Simulation, TickInput};
use lactose_task::{Executor, Task, WorkerClass};
use tracing::debug_span;

use super::{JournalConfig, JournalState, MAX_WAITING_SEGMENTS, boundary_build_id};
use crate::game::Game;
use crate::policy::{ErrorPolicy, LOG_TARGET, Source};
use crate::server::{Failed, Server};
use crate::stream::StoredRegion;

/// What a journal's header and its checkpoint need of the build of the server that is not in
/// its world.
pub(crate) struct Origin {
    /// The hash of the game's name ([`game_hash`]).
    game: u64,
    layout: AssetHandle<RegionLayout>,
    migrations: Arc<Migrations>,
    /// Built with `Start::Fresh`, and no step has run its tick since.
    fresh: bool,
}

/// `JournalHeader::game` of `game`.
pub(crate) fn game_hash(game: &Game) -> u64 {
    xxh64(game.name.as_bytes(), 0)
}

/// A server's journal, whatever became of it.
pub(crate) struct Recorder {
    origin: Origin,
    journal: Journaling,
}

/// [`JournalState`], with the writer of a journal that is being written.
enum Journaling {
    Writing(Box<Writer>),
    /// `Off`, `Failed` or `Stopped`.
    Ended(JournalState),
}

/// A journal being written.
struct Writer {
    io: Io,
    directory: PathBuf,
    session: SessionId,
    /// The checkpoint's tick: with a segment's number it gives the segment's first tick.
    checkpoint: Tick,
    /// The checksum of the last segment that is on disk whole, and its number.
    previous: u64,
    written: u32,
    /// The segment after it: its task, which resolves to its checksum.
    in_flight: Option<Task<Result<u64>>>,
    /// Full segments behind the one in flight, in number order.
    waiting: VecDeque<Vec<JournalFrame>>,
    /// The frames in hand, fewer than [`SEGMENT_TICKS`].
    frames: Vec<JournalFrame>,
}

/// Why a journal failed: what `JournalState::Failed` says, and the error the policy gets.
struct Failure {
    segment: u32,
    error: Error,
}

impl Origin {
    pub(crate) fn new(
        game: &Game,
        layout: AssetHandle<RegionLayout>,
        migrations: Arc<Migrations>,
        fresh: bool,
    ) -> Self {
        Self { game: game_hash(game), layout, migrations, fresh }
    }
}

impl Recorder {
    pub(crate) fn new(origin: Origin) -> Self {
        Self { origin, journal: Journaling::Ended(JournalState::Off) }
    }

    pub(super) fn state(&self) -> JournalState {
        match &self.journal {
            Journaling::Writing(writer) => JournalState::Writing { next: writer.next() },
            Journaling::Ended(state) => *state,
        }
    }

    /// The record of `input`, which the step for `tick` is about to apply, where a journal
    /// is being written.
    pub(crate) fn frame(&self, tick: Tick, input: &TickInput) -> Option<JournalFrame> {
        matches!(self.journal, Journaling::Writing(_)).then(|| JournalFrame::record(tick, input))
    }

    /// Reads whether the segment in flight has ended, and starts the next that waits. At each
    /// step, whether or not its tick will run, and at each frame, due tick or none, so that a
    /// failure shows from the first of either after the task reported it.
    pub(crate) fn poll(&mut self, executor: &Executor) {
        self.advance(|writer| writer.poll(executor));
    }

    /// Takes the frame of the step that has just run `simulation`'s tick, with its hash. The
    /// step ran its tick whatever comes of this: a hash that fails is the journal's failure.
    pub(crate) fn stepped(
        &mut self,
        executor: &Executor,
        frame: Option<JournalFrame>,
        simulation: &Simulation,
    ) {
        self.origin.fresh = false;
        let Some(mut frame) = frame else { return };
        self.advance(|writer| {
            let hash =
                debug_span!(target: LOG_TARGET, "journal_hash").in_scope(|| simulation.hash());
            frame.hash = Some(hash.map_err(|error| Failure { segment: writer.next(), error })?);
            writer.push(executor, frame)
        });
    }

    /// Runs `f` over the writer, if one is writing. A failure goes to the policy, and what
    /// waited goes with the writer: no later segment is handed over.
    fn advance(&mut self, f: impl FnOnce(&mut Writer) -> core::result::Result<(), Failure>) {
        if let Journaling::Writing(writer) = &mut self.journal
            && let Err(failure) = f(writer)
        {
            self.journal = Journaling::Ended(failed(&failure));
        }
    }
}

/// The policy's word on a failed journal, and the state after it. A journal is a session's,
/// so its failure is answered by the session's table on a server of any milestone: under an
/// earlier one it would stop a server whose world is whole.
fn failed(failure: &Failure) -> JournalState {
    ErrorPolicy::MILESTONE_4.decide(Source::Journal, &failure.error);
    JournalState::Failed { segment: failure.segment, kind: failure.error.kind() }
}

impl Writer {
    /// The number of the segment the frames in hand will be written as.
    fn next(&self) -> u32 {
        let ahead = self.waiting.len() + usize::from(self.in_flight.is_some());
        self.written + 1 + u32::try_from(ahead).expect("the waiting segments are capped")
    }

    /// The first tick of segment `number`.
    fn first(&self, number: u32) -> Tick {
        Tick(self.checkpoint.0.wrapping_add((number - 1).wrapping_mul(SEGMENT_TICKS) + 1))
    }

    /// The segment in flight, if it has ended: its checksum taken as the next one's
    /// `previous`, and the next that waits started.
    fn poll(&mut self, executor: &Executor) -> core::result::Result<(), Failure> {
        let Some(task) = &mut self.in_flight else { return Ok(()) };
        // Nobody is woken: the next step or frame looks again.
        let ended = Pin::new(task).poll(&mut Context::from_waker(Waker::noop()));
        match ended {
            Poll::Pending => Ok(()),
            Poll::Ready(result) => {
                self.ended(result)?;
                self.start_next(executor);
                Ok(())
            }
        }
    }

    fn ended(&mut self, result: Result<Result<u64>>) -> core::result::Result<(), Failure> {
        self.in_flight = None;
        let segment = self.written + 1;
        let previous = result.and_then(|written| written);
        self.previous = previous.map_err(|error| Failure { segment, error })?;
        self.written = segment;
        Ok(())
    }

    fn start_next(&mut self, executor: &Executor) {
        if let Some(frames) = self.waiting.pop_front() {
            self.start(executor, frames, false);
        }
    }

    /// Hands `frames`, the segment after the last written, to a task of its own.
    fn start(&mut self, executor: &Executor, frames: Vec<JournalFrame>, last: bool) {
        let (session, number, previous) = (self.session, self.written + 1, self.previous);
        let (first, io) = (self.first(number), self.io.clone());
        let path = self.directory.join(segment_name(number));
        self.in_flight = Some(executor.spawn(WorkerClass::Background, async move {
            let bytes = encode_frames(session, number, previous, first, &frames, last)?;
            drop(frames);
            replace(&io, path, bytes).await
        }));
    }

    /// Takes one frame; the sixtieth in hand makes a segment, which starts if none is in
    /// flight and waits otherwise.
    fn push(
        &mut self,
        executor: &Executor,
        frame: JournalFrame,
    ) -> core::result::Result<(), Failure> {
        self.frames.push(frame);
        if self.frames.len() < SEGMENT_TICKS as usize {
            return Ok(());
        }
        self.waiting.push_back(std::mem::take(&mut self.frames));
        // A segment that ended while the step ran is not in flight.
        self.poll(executor)?;
        if self.in_flight.is_none() {
            self.start_next(executor);
        }
        if self.waiting.len() > MAX_WAITING_SEGMENTS {
            let segment = self.written + 1;
            let waiting = self.waiting.len();
            return Err(Failure {
                segment,
                error: Error::new(
                    ErrorKind::ResourceExhausted,
                    format!(
                        "{waiting} full journal segments wait for the write of segment {segment}"
                    ),
                ),
            });
        }
        Ok(())
    }

    /// Writes everything held: what is in flight, what waits, then the frames in hand,
    /// marked last. How many segments the journal has.
    async fn finish(mut self, executor: &Executor) -> core::result::Result<u32, Failure> {
        let mut last = false;
        loop {
            if let Some(task) = &mut self.in_flight {
                let result = task.await;
                self.ended(result)?;
            }
            if !self.waiting.is_empty() {
                self.start_next(executor);
            } else if !last {
                last = true;
                let frames = std::mem::take(&mut self.frames);
                self.start(executor, frames, true);
            } else {
                return Ok(self.written + 1);
            }
        }
    }
}

/// Puts `bytes`, a segment, whole at `path`, and gives its checksum.
async fn replace(io: &Io, path: PathBuf, bytes: Vec<u8>) -> Result<u64> {
    let checksum = segment_checksum(&bytes)?;
    io.replace(path, bytes).await.map_err(|failed| failed.error)?;
    Ok(checksum)
}

impl Server {
    /// [`start_journal`](Self::start_journal), with the tick of a failure.
    pub(super) async fn begin_journal(
        self,
        executor: &Executor,
        io: Io,
        config: JournalConfig,
    ) -> core::result::Result<Self, Box<Failed>> {
        let header = match self.journal_header(config.session) {
            Ok(header) => header,
            Err(error) => return Err(self.intact(error)),
        };
        let checkpoint = self.tick();
        let (mut server, start) = if self.recorder().origin.fresh {
            let start = Checkpoint::start(checkpoint, self.simulation().world().next_net_id());
            (self, Start { checkpoint: start, loads: Vec::new() })
        } else {
            self.journal_checkpoint(executor).await?
        };
        let migrations = Arc::clone(&server.recorder().origin.migrations);
        let schemas = Arc::clone(server.schemas());
        let (task_io, path) = (io.clone(), config.directory.join(segment_name(0)));
        let task = executor.spawn(WorkerClass::Background, async move {
            let checkpoint = start.checkpoint(&Loader::new(&schemas, &migrations))?;
            let bytes = encode_start(&header, &checkpoint)?;
            drop(checkpoint);
            replace(&task_io, path, bytes).await
        });
        match task.await.and_then(|written| written) {
            Ok(previous) => {
                server.recorder_mut().journal = Journaling::Writing(Box::new(Writer {
                    io,
                    directory: config.directory,
                    session: config.session,
                    checkpoint,
                    previous,
                    written: 0,
                    in_flight: None,
                    waiting: VecDeque::new(),
                    frames: Vec::with_capacity(SEGMENT_TICKS as usize),
                }));
                Ok(server)
            }
            Err(error) => Err(server.intact(error)),
        }
    }

    /// The header of a journal that starts now, or why this server starts none.
    fn journal_header(&self, session: SessionId) -> Result<JournalHeader> {
        let Recorder { origin, journal } = self.recorder();
        if !matches!(journal, Journaling::Ended(JournalState::Off)) {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "a journal of this server was started before",
            ));
        }
        let simulation = self.simulation();
        let RegionControl::Anchored { atlas, pinned } = simulation.lifecycle().control() else {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "a journal's header describes an `Anchored` world, and this one is `Directed`",
            ));
        };
        if !is_atlas_of(atlas, &origin.layout) {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "the world's atlas is not the one its cooked layout makes",
            ));
        }
        let world = simulation.world();
        let policy = world.resource::<RegionPolicy>().expect("the builder inserts the policy");
        let physics = world.service::<Physics>().expect("the assembly sets physics up").config();
        let gravity = physics.gravity;
        Ok(JournalHeader {
            session,
            build: boundary_build_id().0,
            game: origin.game,
            layout: origin.layout.content_hash(),
            policy: *policy,
            pinned: pinned.clone(),
            gravity: [gravity.x, gravity.y, gravity.z].map(|axis| axis.to_canonical_bits()),
            region_collision_bytes: physics.region_collision_bytes,
        })
    }

    /// The checkpoint of a server that has run, or that starts from a save. The physics
    /// snapshot comes first: it is what refuses a world no checkpoint can hold, and it
    /// refuses with nothing taken.
    async fn journal_checkpoint(
        self,
        executor: &Executor,
    ) -> core::result::Result<(Self, Start), Box<Failed>> {
        let physics = match lactose_physics_api::checkpoint(self.simulation().world()) {
            Ok(physics) => physics,
            Err(error) => return Err(self.intact(error)),
        };
        let session = self.simulation().session_state();
        let (server, saved) = self.saved(executor).await?;
        let world = server.simulation().world();
        let mut loads = Vec::new();
        for (region, stored) in saved.regions {
            // A region the driver keeps is not loaded: the checkpoint has its binds alone.
            let Some(mode) = world.region_mode(region) else { continue };
            let StoredRegion::Records { records, .. } = stored else {
                unreachable!("a save point exports every loaded region's records")
            };
            let baseline = server.baseline(region).expect("the save point diffed against it");
            loads.push(Loaded {
                region,
                records,
                baseline: Arc::clone(baseline),
                mode,
                assets: world.region_assets(region).cloned(),
            });
        }
        let checkpoint = Checkpoint {
            binds: saved.binds,
            session,
            services: [(service_key(SNAPSHOT_NAME), physics)].into(),
            ..Checkpoint::start(saved.tick, saved.next_net_id)
        };
        Ok((server, Start { checkpoint, loads }))
    }

    /// [`stop_journal`](Self::stop_journal).
    pub(super) async fn end_journal(mut self, executor: &Executor) -> (Self, JournalState) {
        let recorder = self.recorder_mut();
        let state = recorder.state();
        let Journaling::Writing(writer) =
            std::mem::replace(&mut recorder.journal, Journaling::Ended(state))
        else {
            return (self, state);
        };
        let state = match writer.finish(executor).await {
            Ok(segments) => JournalState::Stopped { segments },
            Err(failure) => failed(&failure),
        };
        self.recorder_mut().journal = Journaling::Ended(state);
        (self, state)
    }

    /// A failure between two steps, which keeps the server.
    fn intact(self, error: Error) -> Box<Failed> {
        Box::new(Failed { error, tick: self.tick(), server: Some(self) })
    }
}

/// A checkpoint whose regions are still the records a save would hold.
struct Start {
    checkpoint: Checkpoint,
    loads: Vec<Loaded>,
}

/// A loaded region at the checkpoint's tick: its records, and what the world holds beside
/// them.
struct Loaded {
    region: RegionId,
    records: Arc<RegionRecords>,
    baseline: Arc<Baseline>,
    mode: RegionMode,
    assets: Option<PinnedTable>,
}

impl Start {
    /// The checkpoint, each region the record of the bundle that rebuilds it.
    fn checkpoint(self, loader: &Loader<'_>) -> Result<Checkpoint> {
        let Self { mut checkpoint, loads } = self;
        for Loaded { region, records, baseline, mode, assets } in loads {
            let bundle = loader.bundle(&records, baseline, mode, assets)?;
            checkpoint.regions.insert(region, JournalLoad::record(&bundle));
        }
        Ok(checkpoint)
    }
}

/// Whether `atlas` holds exactly the regions of `layout`, each at its cell.
fn is_atlas_of(atlas: &RegionAtlas, layout: &RegionLayout) -> bool {
    atlas.len() == layout.entries().len()
        && layout.entries().iter().all(|entry| {
            atlas
                .cell(RegionId(entry.region))
                .is_some_and(|cell| (cell.x, cell.y) == (entry.x, entry.y))
        })
}
