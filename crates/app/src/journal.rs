//! The journal (architecture section 15.5; D201): the writer a server records with, the
//! reader's file access, the replay driver, and the boundary build ID a journal and the
//! handshake carry. The journal's shape, its bytes and the rules of reading one are
//! `lactose_sim::journal`'s; this module is what needs a world, a store, the IO pool or
//! the build. `README.md`, "The session", states each rule. [`handshake`] is a facade
//! until lane `server-net` builds it.

mod replay;
mod writer;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::task::{Context, Poll};

use lactose_core::{Error, ErrorKind, Result, Tick};
use lactose_io::Io;
use lactose_net_host::handshake::{BoundaryBuildId, CookedDataHash, Handshake};
use lactose_sim::journal::{
    Journal, JournalEnd, JournalReader, MAX_SEGMENT_BYTES, SessionId, segment_name,
};
use lactose_task::Executor;

use crate::game::Game;
use crate::server::{Server, ServerError};
use crate::stream::CookedWorld;
use crate::world::WorldConfig;

pub(crate) use writer::{Origin, Recorder};

/// The most full segments a journal's writer holds behind the one being written: ten, the
/// frames of ten seconds of ticks.
///
/// A segment is encoded and written only when the one before it has ended well, so a disk
/// slower than the tick leaves full segments waiting, each frame of which keeps its
/// overlays alive. The step that would make one more than this wait fails the journal
/// instead ([`JournalState::Failed`] with `ResourceExhausted`, through `Source::Journal`):
/// what the writer holds is never more than the segment in flight, this many waiting and
/// the frames in hand, which are fewer than sixty. Ten segments are ten seconds of ticks,
/// as long as the transport lets a client that fell silent stay
/// (`lactose_net_host::transport::CONNECTION_TIMEOUT`), and the eleventh is full eleven
/// seconds after the segment in flight was handed over with none waiting: a disk that
/// takes that long over one replace has failed for this purpose.
/// [`Server::stop_journal`] is under no such bound: it adds nothing and writes what waits.
pub const MAX_WAITING_SEGMENTS: usize = 10;

/// Where a server's journal goes and whose it is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct JournalConfig {
    /// The directory the segments are written into, one file each under
    /// `lactose_sim::journal::segment_name`. It must exist. Files already in it are not
    /// read, removed or refused. A reader ends this run's journal before the first whole
    /// one of them that is not its own, and is refused by one that is damaged, over-long
    /// or of this identity in another format version where it stands at the number this
    /// journal ends at (`lactose_sim::journal::JournalReader`). So a journal that must be
    /// read back is written into a directory that holds no file of an earlier run.
    pub directory: PathBuf,
    /// The session's identity, in every segment. The server binary draws it from the
    /// entropy source it gives its network end; a recorded run gives a constant.
    pub session: SessionId,
}

/// What a server's journal is doing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JournalState {
    /// No journal was started.
    Off,
    /// Frames are being recorded; `next` is the number of the segment the frames in hand
    /// will be written as.
    Writing {
        /// The next segment's number.
        next: u32,
    },
    /// The journal failed: the error went to the policy (`Source::Journal`, `Log`), no
    /// later segment is handed over, what waited is dropped and no frame is recorded.
    /// Every segment before `segment` is on disk whole. Whether `segment` itself is there
    /// is not known: a replace can fail after its rename, and a write that was in flight
    /// when the cap was passed may yet end. A reader says where the journal ends.
    Failed {
        /// The segment whose encoding or replace failed; or, where more than
        /// [`MAX_WAITING_SEGMENTS`] full segments came to wait, the one in flight then.
        segment: u32,
        /// The failure's kind: the encoder's or the replace's, or `ResourceExhausted` for
        /// the cap.
        kind: ErrorKind,
    },
    /// [`Server::stop_journal`] wrote the last segment: `segments` files in all, segment
    /// zero included.
    Stopped {
        /// How many segments the journal has.
        segments: u32,
    },
}

impl Server {
    /// Starts a journal at the server's tick, between two steps.
    ///
    /// It takes the checkpoint, builds the header, encodes segment zero and waits for its
    /// `Io::replace`. The header is read from the world as it stands, not from the
    /// `WorldConfig` it was built with: the pinned set from the lifecycle's
    /// `RegionControl::Anchored`, the policy from the world's `RegionPolicy` resource,
    /// gravity and the collision budget from the physics service's configuration; the
    /// layout hash is the content hash of the cooked layout, the game is the hash of
    /// [`Game::name`] of the game the server was built from, which `build_server` keeps,
    /// and the build is [`boundary_build_id`].
    ///
    /// A server built with `Start::Fresh` that has run no step records
    /// `Checkpoint::start`. Any other records a save point of every loaded region, each
    /// made a `JournalLoad` as a save makes its record; the binds of the loaded and the
    /// kept regions; `Simulation::session_state`; and the physics snapshot's bytes under
    /// `service_key("physics::snapshot")`, whether or not a region is loaded.
    ///
    /// From the next step on, each step that ran its tick records the frame it applied,
    /// with what the streaming driver put into it, and the world hash after it; a step
    /// that failed before its tick ran records nothing. Every sixty frames are a full
    /// segment, which a background task encodes and hands to `Io::replace` once the
    /// segment before it has ended well; the step itself waits for neither, and at most
    /// [`MAX_WAITING_SEGMENTS`] full segments wait. Each step, and each [`Server::frame`]
    /// whether or not a tick is due, hands over at most one that waited, so a paused server
    /// whose frames go on writes what it has. While a journal is being written nothing
    /// changes the world's `RegionPolicy`, which no frame carries.
    ///
    /// **`io` is a pool with a thread to spare, or one of the journal's own.** A replace
    /// that stands still keeps its thread for as long as it stands, and what is queued
    /// behind it waits, whoever asked. Where the server's store reads through a pool whose
    /// every thread is kept so, as the one thread that `IoConfig::for_platform` gives a host
    /// of four vCPUs can be, no region's read ends. Under `StreamPace::Lockstep` the step
    /// that waits for a load waits with it, and fails once
    /// [`SETTLE_LIMIT`](crate::SETTLE_LIMIT), sixty seconds, has passed; under `Free` the
    /// loads come late. The journal failing at its cap frees no thread.
    ///
    /// Resolves to the server, journaling. A start that fails has started no journal, and
    /// goes to no policy. Its error hands the server back, [`Server::journal`] still `Off`,
    /// so that the start may be tried again, unless the checkpoint's save point lost the
    /// server as [`Server::save_point`] can, where the diff of a region that unloaded
    /// failed or the executor ended inside it. Then [`ServerError::server`](crate::ServerError) is
    /// `None`. It fails with `InvalidData` if a journal was started before, which is to say the
    /// state is not `Off`, whatever became of that journal; `InvalidData` if the world's
    /// atlas is not the one the cooked layout makes, since the header would then name a
    /// layout the world was not built from; `Unsupported` for a `Directed` world, which a
    /// header cannot describe, and for a checkpoint that is not `Checkpoint::start` of a
    /// world that holds a `physics::joint` row (`lactose-sim`'s README, "Journal replay");
    /// as the save point, the encoding or the replace fails.
    pub fn start_journal(
        self,
        executor: &Executor,
        io: Io,
        config: JournalConfig,
    ) -> JournalStart<'_> {
        let run = async move { Ok(self.begin_journal(executor, io, config).await?) };
        JournalStart { run: Box::pin(run) }
    }

    /// Stops the journal cleanly: waits for the segment in flight, writes every full
    /// segment that waited, in number order and each when the one before has ended well,
    /// then writes the frames in hand as the last segment, marked last and short, with
    /// none if the last full one took them all, and waits for it. No segment it writes
    /// holds more than sixty frames. Resolves to the server and
    /// [`JournalState::Stopped`], or to the state the journal was in if it was not
    /// writing. A failed write is the policy's, as in a step, and the state is `Failed`.
    /// It has no bound in time: over a disk that never answers it never resolves, and a
    /// binary that must exit bounds it itself. The future owns the server, so giving up on
    /// it drops the server, and a binary past its bound exits the process without
    /// `Io::shutdown`, which waits for the IO pool's thread, stuck in the same replace. A
    /// binary that saves as it ends saves before it calls this.
    ///
    /// [`Server::shutdown`] does not call it. It drops the writer's task with what waited:
    /// an encoding that had not begun never runs and one under way may not reach its
    /// replace, so a segment that was handed over can be lost. The journal still ends at a
    /// whole segment, the last whose replace ended (`JournalEnd::Missing`), since a
    /// replace leaves a whole file or none.
    pub fn stop_journal(self, executor: &Executor) -> JournalStop<'_> {
        JournalStop { run: Box::pin(async move { Ok(self.end_journal(executor).await) }) }
    }

    /// What the journal is doing, as of the last step or frame: a segment's failure shows
    /// here from the first of either after its task reported it.
    #[must_use]
    pub fn journal(&self) -> JournalState {
        self.recorder().state()
    }
}

/// A run in flight, owning the server until it resolves.
type Run<'a, T> = Pin<Box<dyn Future<Output = core::result::Result<T, ServerError>> + Send + 'a>>;

/// [`Server::start_journal`] in flight: resolves to the server.
#[must_use = "futures do nothing unless awaited"]
pub struct JournalStart<'a> {
    run: Run<'a, Server>,
}

impl Future for JournalStart<'_> {
    type Output = core::result::Result<Server, ServerError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.run.as_mut().poll(cx)
    }
}

/// [`Server::stop_journal`] in flight: resolves to the server and the journal's state.
#[must_use = "futures do nothing unless awaited"]
pub struct JournalStop<'a> {
    run: Run<'a, (Server, JournalState)>,
}

impl Future for JournalStop<'_> {
    type Output = core::result::Result<(Server, JournalState), ServerError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.run.as_mut().poll(cx)
    }
}

/// Reads the journal in `directory`: each segment's file in number order through
/// `Io::open` and one read of the length the open found, given to a
/// `lactose_sim::journal::JournalReader`, until the reader wants no more. A file longer
/// than `lactose_sim::journal::MAX_SEGMENT_BYTES` is `ResourceExhausted` with none of it
/// read. A file that does not exist is the reader's `None`; any other failure of an open or
/// a read is its own error. Resolves to the journal and where it ended, or to the
/// reader's refusal, by the one order of checks the reader states. The future owns its
/// handle to the pool and borrows nothing.
pub fn read_journal(io: &Io, directory: impl Into<PathBuf>) -> JournalRead {
    let (io, directory) = (io.clone(), directory.into());
    let run = async move {
        let mut reader = JournalReader::new();
        while let Some(number) = reader.wants() {
            match read_segment(&io, directory.join(segment_name(number)), number).await {
                Ok(segment) => reader.give(Some(&segment))?,
                Err(error) if error.kind() == ErrorKind::NotFound => reader.give(None)?,
                Err(error) => return Err(error),
            }
        }
        reader.finish()
    };
    JournalRead { run: Box::pin(run) }
}

/// The bytes of segment `number` at `path`, or the failure of its open or its read. A file
/// longer than any segment is refused by its length, with none of it read: the reader would
/// refuse it for that before anything else.
async fn read_segment(io: &Io, path: PathBuf, number: u32) -> Result<Vec<u8>> {
    let file = io.open(path).await?;
    if file.size() > MAX_SEGMENT_BYTES as u64 {
        return Err(Error::new(
            ErrorKind::ResourceExhausted,
            format!(
                "segment {number}'s file is {} bytes, longer than {MAX_SEGMENT_BYTES}",
                file.size()
            ),
        ));
    }
    file.read_at(0, file.size()).await
}

/// A journal and where it ended, or the reader's refusal.
type Read = Result<(Journal, JournalEnd)>;

/// [`read_journal`] in flight.
#[must_use = "futures do nothing unless awaited"]
pub struct JournalRead {
    run: Pin<Box<dyn Future<Output = Read> + Send>>,
}

impl Future for JournalRead {
    type Output = Result<(Journal, JournalEnd)>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.run.as_mut().poll(cx)
    }
}

/// The first tick at which a replay's world hash was not the recording's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ReplayMismatch {
    /// The tick.
    pub tick: Tick,
    /// The hash the journal holds for it.
    pub recorded: u64,
    /// The hash the replay's world had after it.
    pub replayed: u64,
}

/// What a replay did.
///
/// **A replay passed** where four things hold together: `mismatch` is `None`; `equal` is the
/// number of frames the session is known to have run after its checkpoint; `unhashed` is
/// zero; and [`read_journal`] said `JournalEnd::Stopped` of the journal. No field alone says
/// it. A journal of no frame has no mismatch, a frame without a hash was compared with
/// nothing, and the report knows nothing of the segments a journal lost at its end.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ReplayReport {
    /// The checkpoint's tick: the replay's first step ran the tick after it.
    pub checkpoint: Tick,
    /// The last tick the replay ran: the journal's last frame, or the tick of `mismatch`.
    pub last: Tick,
    /// The frames whose hash was compared and found equal.
    pub equal: u32,
    /// The frames that held no hash, run and not compared.
    pub unhashed: u32,
    /// The first difference, at which the replay stopped; `None` when every hash the
    /// journal holds was reproduced.
    pub mismatch: Option<ReplayMismatch>,
}

/// Replays `journal` over `cooked` and compares every hash it holds: the replay driver.
///
/// It builds a `Server` world from the header alone, through the assembly path every
/// world of `game` takes: `Anchored` over the atlas of `cooked`'s layout with the header's
/// pinned set, the header's policy, gravity and region collision budget, the checkpoint's
/// tick, counter and binds. It builds no streaming driver: the frames carry what loaded,
/// and the requests the lifecycle issues are taken and dropped. It restores the
/// checkpoint before its first step: each region through `Simulation::world_mut`, created
/// with the seed and the mode its `JournalLoad` recorded, loaded from its baseline with
/// the overlay, its resources and its table put in, since the lifecycle's own load would
/// make it `Frozen`; then the session state (`Simulation::restore_session`); then each
/// service's bytes. And then, frame by frame: the store step, which requests from
/// `cooked`'s store, by exact version, every baseline and table entry the frame names
/// and waits until each is resident; the frame rebuilt with them; one step; the hash
/// compared. It stops at the first hash that differs. It unloads nothing: its requests
/// are standing claims for the store's life.
///
/// **Refused**, before any step, as the future's error, by the first of these that
/// applies: a header whose build ID is not [`boundary_build_id`] (`VersionMismatch`); a
/// header whose `game` is not the hash of `game`'s [`Game::name`] (`InvalidData`), since
/// one build can hold two games whose registries are equal and whose rules are not; a
/// layout whose content hash is not the header's, or that lacks a pinned region
/// (`InvalidData`); a service key no service of this build answers to (`Unsupported`); a
/// checkpoint that is no session's start and lacks the physics snapshot (`InvalidData`).
/// And at the step that needs it: a baseline or a table version the store does not hold,
/// or a baseline whose content hash is not the one the journal names (`NotFound`). A
/// store that lacks what a journal names is a refusal and never a hash that differs. A
/// hash that differs is no error: it is the report's `mismatch`.
pub fn replay<'a>(
    executor: &'a Executor,
    game: &Game,
    cooked: CookedWorld,
    journal: Journal,
) -> Replay<'a> {
    Replay { run: Box::pin(replay::run(executor, *game, cooked, journal)) }
}

/// [`replay`] in flight.
#[must_use = "futures do nothing unless awaited"]
pub struct Replay<'a> {
    run: Pin<Box<dyn Future<Output = Result<ReplayReport>> + Send + 'a>>,
}

impl Future for Replay<'_> {
    type Output = Result<ReplayReport>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.run.as_mut().poll(cx)
    }
}

/// The boundary build ID of this binary (architecture section 9.1), embedded when
/// `lactose-app` was built: equal in every binary built from one tree, on every platform.
///
/// **What it claims, exactly.** Equal inputs give an equal ID, and an equal ID says the
/// inputs below were equal byte for byte. It says nothing of what is not an input: the
/// binary's own crate, where its `Game` values and its `main` are written; a crate the
/// binary links that is no member below; the features a binary chose, which the
/// features gate holds over `[feature_roots]`; and the environment of the build. A
/// journal's header names its game beside the ID for the first of those
/// (`JournalHeader::game`), by name: a binary that changes what one of its games does
/// with no input changed replays an older journal to a mismatch and not to a refusal.
///
/// It is the xxh64, seed zero, of a stream made of every input file in ascending byte
/// order of its path, the path relative to the workspace root with `/` between its parts.
/// Each file adds its path's length as a little-endian `u32`, the path's bytes, the file's
/// length as a little-endian `u64` and the file's bytes, exactly as they are on disk. The
/// inputs are: `Cargo.lock`, the root `Cargo.toml`, `crate-tiers.toml`,
/// `rust-toolchain.toml` and `.cargo/config.toml`; of every member, its `Cargo.toml`, the
/// build script that manifest names if it names one and every file under its `src/`; and
/// every file under `vendor/`. A file or directory whose name begins with a dot is skipped
/// below those roots.
///
/// A member is a crate of the workspace that `crate-tiers.toml`'s `[boundary]` list
/// names; `lactose-app` itself, whose source orders a world's setup, registrations and
/// appliers; or a crate that a member's manifest names in a `[dependencies]` or
/// `[build-dependencies]` table, a target's tables and optional entries included and
/// dev-dependencies not. So the members are the boundary, this crate, and every crate of
/// the workspace either is built from, read from the manifests alone, so the set is one
/// on every host. A registry crate is covered by its checksum in `Cargo.lock`; a
/// workspace member has none there, as a vendored crate has none.
///
/// It asks nothing of git and knows no "dirty" state: an uncommitted edit of an input
/// changes the ID as a commit of it would, and an edit of anything else changes nothing.
///
/// Cargo judges a file by its modification time, so in a target that was built into before
/// one ID can cover two sources: an input put in place with a time older than the last
/// build stays out of the compiled crates, and the next input that is edited has the script
/// read both. A replay that is to be evidence is of a binary built into an empty target.
/// `README.md`, "The session", states what follows from each choice.
#[must_use]
pub fn boundary_build_id() -> BoundaryBuildId {
    BUILD_ID
}

/// What the build script of this crate computed (`build.rs`).
const BUILD_ID: BoundaryBuildId = match u64::from_str_radix(env!("LACTOSE_BOUNDARY_BUILD_ID"), 16) {
    Ok(id) => BoundaryBuildId(id),
    Err(_) => panic!("the build script writes sixteen hexadecimal digits"),
};

/// The handshake a binary of `game` presents and checks: the protocol hash of the game's
/// registry, the cooked data hash it was given, and for the build value
/// [`boundary_build_id`] folded with the two values of `config.physics` that decide
/// hashed state and that no other value of the handshake covers.
///
/// The build value is the xxh64, seed zero, of forty bytes: the boundary build ID, the
/// canonical bits of gravity's `x`, `y` and `z`, and `region_collision_bytes`, each as a
/// little-endian `u64`. So a server's transport refuses, at the handshake and as a build
/// mismatch, a client whose worlds would be built with another gravity or another
/// collision budget, and a client's worlds take both from the binary's own `config`, as a
/// server's do. A journal's header holds the plain build ID and the two values apart.
///
/// A refusal names the build value alone, which says "another build" of a client that
/// differs in gravity only. So both ends log their own plain build ID, gravity and
/// collision budget, and a person reads from the two lines which of the three differed:
/// the client where its session ends refused for the build value
/// (`Refusal::Mismatch(HandshakeMismatch::Build { .. })`), and the server once, when it
/// is put over its transport ([`serve`](crate::serve)), since a transport yields a server
/// no event for a dial it refused.
///
/// Fails as the game's registry fails to build. Lane `server-net` builds it and the
/// server's log line; lane `client-worlds` the client's.
#[expect(unused_variables, reason = "facade: lane `server-net` builds the body")]
pub fn handshake(game: &Game, config: &WorldConfig, cooked: CookedDataHash) -> Result<Handshake> {
    todo!()
}
