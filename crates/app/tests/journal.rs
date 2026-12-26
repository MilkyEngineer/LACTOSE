//! The journal's writer, the reader's walk and what a replay refuses (README, "The
//! session"; D201), over a server that loads no region: what a segment holds is
//! `lactose-sim`'s to test, and here a frame is told by its tick, its hash and its time
//! scale. `walk` records and replays a session that streams, with contacts live and what a
//! replay asks of its store, and `restored` one whose checkpoint holds what a session loses
//! when a region unloads.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Wake, Waker};

use lactose_anim::Clip;
use lactose_app::{
    CookedWorld, CrateRegistration, Game, JournalConfig, JournalState, MAX_WAITING_SEGMENTS,
    ReplayMismatch, ReplayReport, Server, ServerError, Start, StreamPace, Workers, WorldConfig,
    boundary_build_id, build_server, read_journal, replay, start_executor,
};
use lactose_asset::{PackBuilder, RegionBaseline, Storage, Store};
use lactose_asset_api::{
    AssetCatalog, AssetId, AssetSet, AssetVersion, CookedAsset, ErasedLoader, LoadPriority,
    Readiness, UntypedHandle, VersionTable,
};
use lactose_bundle::{Baseline, LayoutEntry, RegionLayout};
use lactose_core::{ErrorKind, NetId, PlayerId, PredictionKey, Result, StableKey, Tick, xxh64};
use lactose_ecs::{RegionConfig, RegionId, RegionMode, World};
use lactose_io::{Io, IoConfig};
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{Joint, JointKind, Transform};
use lactose_sim::journal::{
    Checkpoint, Journal, JournalEnd, JournalLoad, MAX_SEGMENT_BYTES, SEGMENT_TICKS, SessionId,
    segment_name,
};
use lactose_sim::{RegionAtlas, RegionCell, RegionControl, RegionPolicy, TickInput, TimeScale};
use lactose_task::Executor;

mod restored;
pub(crate) mod walk;

/// Full segments and their ticks, in the arithmetic of these tests.
const FULL: u32 = SEGMENT_TICKS;

static QUIET: Game = Game { name: "quiet", crates: &[COUNTED], order: None, sessions: None };

/// How many worlds this process has built of a game with [`COUNTED`].
static BUILT: AtomicU32 = AtomicU32::new(0);

/// A registration whose setup counts the worlds built.
const COUNTED: CrateRegistration = CrateRegistration {
    name: "the count of worlds",
    types: |_| Ok(()),
    setup: Some(count_world),
    systems: |_| {},
    migrations: None,
};

fn count_world(_: &mut World) -> Result<()> {
    BUILT.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

// ---- The disk ----

/// An IO pool of one thread, the executor and a directory of the test's own, removed when
/// dropped, so by a test that panics as well.
pub(crate) struct Disk {
    pub(crate) executor: Executor,
    pub(crate) io: Io,
    root: PathBuf,
}

impl Disk {
    pub(crate) fn new() -> Self {
        Self::over(start_executor(Workers::default()).unwrap())
    }

    /// A pool beside `executor`.
    pub(crate) fn over(executor: Executor) -> Self {
        static CALLS: AtomicU32 = AtomicU32::new(0);
        let call = CALLS.fetch_add(1, Ordering::Relaxed);
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("journal")
            .join(format!("{}-{call}", std::process::id()));
        let config = IoConfig::new(NonZero::<u32>::MIN);
        let io = Io::start(executor.platform().as_ref(), config).unwrap();
        executor.block_on(io.create_dir_all(root.clone())).unwrap();
        Self { executor, io, root }
    }

    /// The directory `name`, made.
    pub(crate) fn directory(&self, name: &str) -> PathBuf {
        let directory = self.root.join(name);
        self.executor.block_on(self.io.create_dir_all(directory.clone())).unwrap();
        directory
    }

    /// Joins the executor's threads, and drops the pool and the directory.
    fn end(self) {
        self.executor.clone().shutdown();
    }

    /// Holds the pool back: its one thread stays in the waker of a request that has ended
    /// until the guard is dropped, a failed assertion included, and whatever is asked of the
    /// pool meanwhile waits.
    fn hold_back(&self) -> Held {
        let gate = Arc::new(Gate::default());
        let waker = Waker::from(Arc::clone(&gate));
        // A poll submits the request and only then keeps the waker, so the thread may end the
        // request in between: that poll is ready, no waker is called, and another request is
        // made. One that is pending has the waker, and its end calls it. The request lives
        // until the thread is held, since dropping it takes the waker back.
        let _listing = loop {
            let mut listing = Box::pin(self.io.read_dir(self.root.clone()));
            if listing.as_mut().poll(&mut Context::from_waker(&waker)).is_pending() {
                break listing;
            }
        };
        let mut state = gate.state();
        while !state.entered {
            state = gate.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        drop(state);
        Held(gate)
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[derive(Default)]
struct Gate {
    state: Mutex<GateState>,
    changed: Condvar,
}

#[derive(Default)]
struct GateState {
    entered: bool,
    open: bool,
}

impl Gate {
    fn state(&self) -> MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Wake for Gate {
    fn wake(self: Arc<Self>) {
        let mut state = self.state();
        state.entered = true;
        self.changed.notify_all();
        while !state.open {
            state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// The pool held back: dropping it lets the thread go on.
#[must_use = "the pool goes on where the guard is dropped"]
struct Held(Arc<Gate>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.state().open = true;
        self.0.changed.notify_all();
    }
}

// ---- The server ----

const SESSION: SessionId = SessionId([7; 16]);

fn config(directory: &Path) -> JournalConfig {
    JournalConfig { directory: directory.to_path_buf(), session: SESSION }
}

/// A layout of one region, which nothing wants, and a store with no asset.
fn quiet_cooked() -> CookedWorld {
    let entry = LayoutEntry { region: 1, x: 0, y: 0, seed: 1, baseline: 0x5eed };
    let layout = RegionLayout::from_entries([entry]).unwrap();
    let version = AssetVersion::from_bits(1).unwrap();
    let layout = UntypedHandle::new(RegionLayout::ID, version, layout);
    CookedWorld { layout: layout.downcast().unwrap(), ..CookedWorld::empty() }
}

/// An `Anchored` world over [`quiet_cooked`]'s region, with no anchor and nothing pinned, so
/// that it streams nothing, and every other value of the header unlike a default.
fn quiet_world() -> WorldConfig {
    let mut world = WorldConfig::headless();
    let atlas = RegionAtlas::from_layout(&quiet_cooked().layout).unwrap();
    world.regions = RegionControl::Anchored { atlas, pinned: BTreeSet::new() };
    world.policy = RegionPolicy { activation_radius: 1, streaming_radius: 2, release_radius: 2 };
    world.physics.gravity = Vec3::new(Scalar::HALF, -Scalar::TWO, Scalar::ONE);
    world.physics.region_collision_bytes = 12_345;
    world.stream.pace = StreamPace::Lockstep;
    world
}

fn quiet(executor: &Executor) -> Server {
    of(executor, quiet_world())
}

fn of(executor: &Executor, world: WorldConfig) -> Server {
    build_server(executor, &QUIET, world, Start::Fresh, quiet_cooked()).unwrap()
}

fn started(disk: &Disk, server: Server, directory: &Path) -> Server {
    let start = server.start_journal(&disk.executor, disk.io.clone(), config(directory));
    disk.executor.block_on(start).map_err(Box::new).expect("the journal starts")
}

/// A start that fails, the server handed back with its journal as it was.
fn refused(disk: &Disk, server: Server, directory: &Path) -> (Server, ErrorKind) {
    let was = server.journal();
    let start = server.start_journal(&disk.executor, disk.io.clone(), config(directory));
    let ServerError { error, server } =
        disk.executor.block_on(start).err().expect("the start is refused");
    let server = server.expect("a start that failed keeps the server");
    assert_eq!(server.journal(), was);
    (server, error.kind())
}

/// The input of `tick`: every seventh carries a scale, so frames differ.
fn input(tick: u32) -> TickInput {
    let time_scale =
        tick.is_multiple_of(7).then_some(TimeScale { thousandths: 500 + tick % 1_000 });
    TickInput { time_scale, ..TickInput::default() }
}

/// `ticks` steps, and the hash after each.
fn run(disk: &Disk, mut server: Server, ticks: u32) -> (Server, Vec<u64>) {
    let mut hashes = Vec::new();
    for _ in 0..ticks {
        let frame = input(server.tick().0 + 1);
        let step = server.step(&disk.executor, frame);
        server = disk.executor.block_on(step).map_err(Box::new).expect("the step").0;
        hashes.push(server.hash().unwrap());
    }
    (server, hashes)
}

fn stopped(disk: &Disk, server: Server) -> (Server, JournalState) {
    let stop = server.stop_journal(&disk.executor);
    disk.executor.block_on(stop).map_err(Box::new).expect("a stop keeps the server")
}

/// Steps until the journal is no longer being written: what a task did shows at a step. The
/// disk has 25 seconds, in fewer steps than fill the segments that may wait, so that a slow
/// one does not fail the journal at its cap.
fn until_ended(disk: &Disk, mut server: Server) -> Server {
    for _ in 0..500 {
        server = run(disk, server, 1).0;
        if !matches!(server.journal(), JournalState::Writing { .. }) {
            return server;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("the journal is {:?} still", server.journal());
}

pub(crate) fn read(disk: &Disk, directory: &Path) -> Result<(Journal, JournalEnd)> {
    disk.executor.block_on(read_journal(&disk.io, directory))
}

/// The files of `directory`, by name.
fn files(directory: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (entry.file_name().into_string().unwrap(), std::fs::read(entry.path()).unwrap())
        })
        .collect()
}

/// `journal` holds the frames of the first ticks after its checkpoint, each with the input
/// it was stepped with and the hash its step ended at.
#[track_caller]
fn holds(journal: &Journal, hashes: &[u64]) {
    let checkpoint = journal.checkpoint.tick.0;
    let recorded: Vec<_> =
        journal.frames.iter().map(|frame| (frame.tick.0, frame.time_scale, frame.hash)).collect();
    let stepped: Vec<_> = (checkpoint + 1..)
        .zip(hashes)
        .map(|(tick, &hash)| (tick, input(tick).time_scale, Some(hash)))
        .collect();
    assert_eq!(recorded, stepped);
}

/// `server` given up, and what it ran on ended.
fn end(disk: Disk, server: Server) {
    server.shutdown();
    disk.end();
}

// ---- What is written ----

#[test]
fn a_journal_holds_every_frame_with_its_hash_in_segments_of_sixty() {
    let disk = Disk::new();
    let directory = disk.directory("a");
    let server = started(&disk, quiet(&disk.executor), &directory);
    assert_eq!(server.journal(), JournalState::Writing { next: 1 });
    let (server, hashes) = run(&disk, server, 2 * FULL + 10);
    assert_eq!(server.journal(), JournalState::Writing { next: 3 });
    let (server, state) = stopped(&disk, server);
    assert_eq!(state, JournalState::Stopped { segments: 4 });
    assert_eq!(server.journal(), state);

    let written = files(&directory);
    assert_eq!(Vec::from_iter(written.keys().cloned()), Vec::from_iter((0..4).map(segment_name)));
    let (journal, end_) = read(&disk, &directory).unwrap();
    assert_eq!(end_, JournalEnd::Stopped);
    holds(&journal, &hashes);

    // The header is the world's, and the checkpoint a fresh server's start.
    let (header, world) = (&journal.header, quiet_world());
    assert_eq!(header.session, SESSION);
    assert_eq!(header.build, boundary_build_id().0);
    assert_eq!(header.game, xxh64(b"quiet", 0));
    assert_eq!(header.layout, quiet_cooked().layout.content_hash());
    assert_eq!(header.policy, world.policy);
    assert_eq!(header.pinned, BTreeSet::new());
    let gravity = world.physics.gravity;
    let bits = [gravity.x, gravity.y, gravity.z].map(Scalar::to_canonical_bits);
    assert_eq!(header.gravity, bits);
    assert_eq!(header.region_collision_bytes, 12_345);
    let fresh = Checkpoint::start(Tick(0), NonZero::new(1).unwrap());
    assert_eq!(journal.checkpoint, fresh);

    // The server runs on, and records nothing more.
    let (server, _) = run(&disk, server, FULL);
    assert_eq!(server.journal(), state);
    assert_eq!(files(&directory), written);
    end(disk, server);
}

#[test]
fn a_stop_on_a_full_segment_writes_an_empty_last_one() {
    let disk = Disk::new();
    let directory = disk.directory("a");
    let server = started(&disk, quiet(&disk.executor), &directory);
    let (server, hashes) = run(&disk, server, FULL);
    let (server, state) = stopped(&disk, server);
    assert_eq!(state, JournalState::Stopped { segments: 3 });
    let (journal, end_) = read(&disk, &directory).unwrap();
    assert_eq!(end_, JournalEnd::Stopped);
    holds(&journal, &hashes);
    // A stop of a journal that is not writing is its state again.
    let (server, again) = stopped(&disk, server);
    assert_eq!(again, state);
    end(disk, server);
}

#[test]
fn two_recordings_of_one_run_are_the_same_bytes() {
    let disk = Disk::new();
    let recorded = ["a", "b"].map(|name| {
        let directory = disk.directory(name);
        let server = started(&disk, quiet(&disk.executor), &directory);
        let (server, _) = run(&disk, server, FULL + 3);
        let (server, state) = stopped(&disk, server);
        assert_eq!(state, JournalState::Stopped { segments: 3 });
        server.shutdown();
        files(&directory)
    });
    assert_eq!(recorded[0], recorded[1]);
    disk.end();
}

#[test]
fn a_journal_that_starts_after_a_step_holds_the_solver_as_its_one_service() {
    let disk = Disk::new();
    let directory = disk.directory("a");
    let (server, _) = run(&disk, quiet(&disk.executor), 5);
    let server = started(&disk, server, &directory);
    let (server, hashes) = run(&disk, server, FULL + 1);
    let (server, state) = stopped(&disk, server);
    assert_eq!(state, JournalState::Stopped { segments: 3 });
    let (journal, _) = read(&disk, &directory).unwrap();
    assert_eq!(journal.checkpoint.tick, Tick(5));
    assert_eq!(journal.checkpoint.services.len(), 1);
    holds(&journal, &hashes);
    let report = replayed(&disk, journal).unwrap();
    assert_eq!(report, equal(5, FULL + 1));
    end(disk, server);
}

// ---- A disk that fails, or is slow ----

#[test]
fn a_failed_replace_fails_the_journal_and_the_server_runs_on() {
    let disk = Disk::new();
    let directory = disk.directory("a");
    let server = started(&disk, quiet(&disk.executor), &directory);
    // No replace puts a file where a directory stands.
    let taken = directory.join(segment_name(2));
    std::fs::create_dir(&taken).unwrap();
    let (server, hashes) = run(&disk, server, 2 * FULL);
    assert_eq!(server.journal(), JournalState::Writing { next: 3 });
    let server = until_ended(&disk, server);
    let JournalState::Failed { segment: 2, kind } = server.journal() else {
        panic!("the replace of segment 2 failed: {:?}", server.journal());
    };
    assert_ne!(kind, ErrorKind::ResourceExhausted, "the replace's own kind");

    // No later segment is handed over, and nothing of a frame is kept.
    let (server, _) = run(&disk, server, 2 * FULL);
    assert_eq!(server.journal(), JournalState::Failed { segment: 2, kind });
    let (server, state) = stopped(&disk, server);
    assert_eq!(state, JournalState::Failed { segment: 2, kind });
    std::fs::remove_dir(&taken).unwrap();
    let names = Vec::from_iter(files(&directory).into_keys());
    assert_eq!(names, [segment_name(0), segment_name(1)]);
    let (journal, end_) = read(&disk, &directory).unwrap();
    assert_eq!(end_, JournalEnd::Missing { number: 2 });
    holds(&journal, &hashes[..FULL as usize]);

    // The journal's end is its server's: another is refused, whatever became of the first.
    let (server, kind) = refused(&disk, server, &disk.directory("b"));
    assert_eq!(kind, ErrorKind::InvalidData);
    end(disk, server);
}

#[test]
fn a_failed_replace_in_a_stop_fails_the_journal_and_keeps_the_server() {
    let disk = Disk::new();
    let directory = disk.directory("a");
    let server = started(&disk, quiet(&disk.executor), &directory);
    std::fs::create_dir(directory.join(segment_name(1))).unwrap();
    let (server, _) = run(&disk, server, 10);
    let (server, state) = stopped(&disk, server);
    assert!(matches!(state, JournalState::Failed { segment: 1, .. }), "{state:?}");
    assert_eq!(server.journal(), state);
    end(disk, server);
}

/// A disk that answers nothing: every step returns, eleven segments' ticks and more, and the
/// step whose frame would make an eleventh segment wait fails the journal instead.
#[test]
fn a_disk_held_back_waits_for_no_frame_and_fails_the_journal_at_the_cap() {
    let disk = Disk::new();
    let directory = disk.directory("a");
    let server = started(&disk, quiet(&disk.executor), &directory);
    let held = disk.hold_back();
    let cap = u32::try_from(MAX_WAITING_SEGMENTS).unwrap();
    // One segment in flight, the cap of them waiting, and a frame short of one more.
    let (server, hashes) = run(&disk, server, (cap + 2) * FULL - 1);
    assert_eq!(server.journal(), JournalState::Writing { next: cap + 2 });
    let (server, _) = run(&disk, server, 1);
    let failed = JournalState::Failed { segment: 1, kind: ErrorKind::ResourceExhausted };
    assert_eq!(server.journal(), failed);
    let (server, _) = run(&disk, server, FULL);
    assert_eq!(server.journal(), failed);

    // The segment in flight may be on disk or not, and nothing after it is.
    drop(held);
    let (journal, end_) = read(&disk, &directory).unwrap();
    let JournalEnd::Missing { number: number @ (1 | 2) } = end_ else { panic!("{end_:?}") };
    holds(&journal, &hashes[..((number - 1) * FULL) as usize]);
    end(disk, server);
}

#[test]
fn a_stop_writes_what_is_in_flight_and_what_waits_in_order() {
    let disk = Disk::new();
    let directory = disk.directory("a");
    let server = started(&disk, quiet(&disk.executor), &directory);
    let held = disk.hold_back();
    // One in flight, the most that may wait, and a frame short of one more: a stop is
    // under no cap.
    let cap = u32::try_from(MAX_WAITING_SEGMENTS).unwrap();
    let (server, hashes) = run(&disk, server, (cap + 2) * FULL - 1);
    let mut stop = Box::pin(server.stop_journal(&disk.executor));
    let polled = stop.as_mut().poll(&mut Context::from_waker(Waker::noop()));
    assert!(matches!(polled, Poll::Pending), "the disk has answered nothing");
    drop(held);
    let (server, state) = disk.executor.block_on(stop).map_err(Box::new).expect("the stop");
    assert_eq!(state, JournalState::Stopped { segments: cap + 3 });
    let (journal, end_) = read(&disk, &directory).unwrap();
    assert_eq!(end_, JournalEnd::Stopped);
    holds(&journal, &hashes);
    end(disk, server);
}

/// The disk falls behind, the server is paused, the disk answers again: no tick is due, and
/// each frame hands over a segment that waited, until all are on disk.
#[test]
fn a_paused_server_writes_what_waits_frame_by_frame() {
    const WAITED: u32 = 6;
    let disk = Disk::new();
    let directory = disk.directory("a");
    let server = started(&disk, quiet(&disk.executor), &directory);
    let held = disk.hold_back();
    let (mut server, hashes) = run(&disk, server, WAITED * FULL + 5);
    server.set_time_scale(TimeScale::PAUSED);
    // The tick that carries the pause, by a step: a frame may owe more than that one.
    let frame = TickInput::default();
    let paused = disk.executor.block_on(server.step(&disk.executor, frame));
    server = paused.map_err(Box::new).expect("the step").0;
    let tick = server.tick();
    drop(held);
    let last = directory.join(segment_name(WAITED));
    let mut frames = 0;
    while !last.exists() {
        assert!(frames < 2_000, "{:?} are on disk", files(&directory).keys());
        frames += 1;
        let mut none_due = |_: Tick| -> Option<TickInput> { panic!("a paused server ran a tick") };
        let framed = server.frame(&disk.executor, std::time::Instant::now(), &mut none_due);
        let (next, output) = disk.executor.block_on(framed).map_err(Box::new).expect("the frame");
        server = next;
        assert_eq!((output.ticks, server.tick()), (0, tick));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(frames >= WAITED - 1, "a frame hands over one segment at most: {frames}");
    let (journal, end_) = read(&disk, &directory).unwrap();
    assert_eq!(end_, JournalEnd::Missing { number: WAITED + 1 });
    holds(&journal, &hashes[..(WAITED * FULL) as usize]);
    end(disk, server);
}

/// A server shut down with a segment in flight, others waiting and frames in hand: the
/// shutdown waits for none of them, and the journal ends at a whole segment.
#[test]
fn a_shutdown_waits_for_no_segment_and_leaves_a_whole_one_last() {
    let disk = Disk::new();
    let directory = disk.directory("a");
    let server = started(&disk, quiet(&disk.executor), &directory);
    let held = disk.hold_back();
    let (server, hashes) = run(&disk, server, 3 * FULL + 5);
    server.shutdown();
    drop(held);
    let (journal, end_) = read(&disk, &directory).unwrap();
    let JournalEnd::Missing { number: number @ (1 | 2) } = end_ else { panic!("{end_:?}") };
    holds(&journal, &hashes[..((number - 1) * FULL) as usize]);
    disk.end();
}

// ---- A start refused ----

#[test]
fn a_start_that_failed_is_tried_again() {
    let disk = Disk::new();
    let (directory, missing) = (disk.directory("a"), disk.root.join("missing"));
    let (server, kind) = refused(&disk, quiet(&disk.executor), &missing);
    assert_eq!(kind, ErrorKind::NotFound);
    assert_eq!(server.journal(), JournalState::Off);
    let server = started(&disk, server, &directory);
    let (server, hashes) = run(&disk, server, 3);

    // One journal a server, whatever its state.
    let other = disk.directory("b");
    let (server, kind) = refused(&disk, server, &other);
    assert_eq!(
        (kind, server.journal()),
        (ErrorKind::InvalidData, JournalState::Writing { next: 1 })
    );
    let (server, _) = stopped(&disk, server);
    let (server, kind) = refused(&disk, server, &other);
    assert_eq!(kind, ErrorKind::InvalidData);
    assert_eq!(files(&other), BTreeMap::new());
    holds(&read(&disk, &directory).unwrap().0, &hashes);
    end(disk, server);
}

#[test]
fn a_world_no_header_describes_starts_no_journal() {
    let disk = Disk::new();
    let directory = disk.directory("a");
    let mut directed = quiet_world();
    directed.regions = RegionControl::Directed;
    let (server, kind) = refused(&disk, of(&disk.executor, directed), &directory);
    assert_eq!(kind, ErrorKind::Unsupported);
    server.shutdown();

    let mut another = quiet_world();
    let mut atlas = RegionAtlas::new();
    atlas.insert(RegionId(1), RegionCell { x: 1, y: 0 }).unwrap();
    another.regions = RegionControl::Anchored { atlas, pinned: BTreeSet::new() };
    let (server, kind) = refused(&disk, of(&disk.executor, another), &directory);
    assert_eq!(kind, ErrorKind::InvalidData);
    assert_eq!(files(&directory), BTreeMap::new());
    end(disk, server);
}

/// A joint's row in `server`'s world, put there behind its simulation.
fn join_bodies(server: &mut Server) {
    let world = server.simulation_mut().world_mut();
    let region = RegionId(1);
    world.create_region(RegionConfig { id: region, seed: 1, mode: RegionMode::Frozen }).unwrap();
    let [a, b, joint] = [(); 3].map(|()| StableKey::Net(world.allocate_net_id().unwrap()));
    for body in [a, b] {
        world.spawn(body, region, (Transform::at(Vec3::ZERO),)).unwrap();
    }
    world.spawn(joint, region, (Joint::new(JointKind::Spherical, a, b),)).unwrap();
}

#[test]
fn a_world_that_holds_a_joint_starts_no_journal_from_a_checkpoint() {
    let disk = Disk::new();
    let directory = disk.directory("a");
    let (mut server, _) = run(&disk, quiet(&disk.executor), 1);
    join_bodies(&mut server);
    let (server, kind) = refused(&disk, server, &directory);
    assert_eq!(kind, ErrorKind::Unsupported);
    assert_eq!(files(&directory), BTreeMap::new());
    server.shutdown();

    // A fresh server's checkpoint restores nothing, and is refused for no row.
    let mut server = quiet(&disk.executor);
    join_bodies(&mut server);
    let server = started(&disk, server, &directory);
    end(disk, server);
}

// ---- Read back ----

/// A read that fails other than by a file that is not there is the read's error, and no
/// journal's end.
#[test]
fn a_read_that_fails_is_no_end_of_a_journal() {
    let disk = Disk::new();
    let directory = disk.directory("a");
    let server = started(&disk, quiet(&disk.executor), &directory);
    let (server, _) = run(&disk, server, 1);
    let (server, _) = stopped(&disk, server);
    let last = directory.join(segment_name(1));
    std::fs::remove_file(&last).unwrap();
    assert_eq!(read(&disk, &directory).unwrap().1, JournalEnd::Missing { number: 1 });
    std::fs::create_dir(&last).unwrap();
    assert!(read(&disk, &directory).is_err());
    let empty = disk.directory("b");
    assert_eq!(read(&disk, &empty).unwrap_err().kind(), ErrorKind::NotFound);
    end(disk, server);
}

/// A file longer than any segment is refused by its length, before any of it is read: the
/// answer is this crate's and names the number, where the reader's would name neither.
#[test]
fn a_file_longer_than_any_segment_is_refused_unread() {
    let disk = Disk::new();
    let directory = disk.directory("a");
    let server = started(&disk, quiet(&disk.executor), &directory);
    let (server, _) = run(&disk, server, 1);
    let (server, _) = stopped(&disk, server);
    let over = MAX_SEGMENT_BYTES as u64 + 1;
    let last = std::fs::File::create(directory.join(segment_name(1))).unwrap();
    last.set_len(over).unwrap();
    drop(last);
    let error = read(&disk, &directory).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::ResourceExhausted);
    assert!(error.message().starts_with(&format!("segment 1's file is {over} bytes")), "{error}");
    end(disk, server);
}

// ---- Replayed ----

pub(crate) fn equal(checkpoint: u32, frames: u32) -> ReplayReport {
    ReplayReport {
        checkpoint: Tick(checkpoint),
        last: Tick(checkpoint + frames),
        equal: frames,
        unhashed: 0,
        mismatch: None,
    }
}

fn replayed(disk: &Disk, journal: Journal) -> Result<ReplayReport> {
    disk.executor.block_on(replay(&disk.executor, &QUIET, quiet_cooked(), journal))
}

/// A journal of `ticks` ticks of the quiet server, read back.
fn recorded(disk: &Disk, ticks: u32) -> Journal {
    let directory = disk.directory("recorded");
    let server = started(disk, quiet(&disk.executor), &directory);
    let (server, _) = run(disk, server, ticks);
    let (server, _) = stopped(disk, server);
    server.shutdown();
    read(disk, &directory).unwrap().0
}

#[test]
fn a_replay_stops_at_the_first_hash_that_differs_and_counts_the_rest() {
    let disk = Disk::new();
    let mut journal = recorded(&disk, 20);
    assert_eq!(replayed(&disk, journal.clone()).unwrap(), equal(0, 20));

    journal.frames[4].hash = None;
    let expected = ReplayReport { equal: 19, unhashed: 1, ..equal(0, 20) };
    assert_eq!(replayed(&disk, journal.clone()).unwrap(), expected);

    let was = journal.frames[9].hash.unwrap();
    journal.frames[9].hash = Some(!was);
    let mismatch = Some(ReplayMismatch { tick: Tick(10), recorded: !was, replayed: was });
    let expected = ReplayReport { last: Tick(10), equal: 8, unhashed: 1, mismatch, ..equal(0, 20) };
    assert_eq!(replayed(&disk, journal.clone()).unwrap(), expected);

    // Frames no reader gives: a tick missing between two.
    journal.frames.remove(3);
    assert_eq!(replayed(&disk, journal).unwrap_err().kind(), ErrorKind::InvalidData);
    disk.end();
}

/// Each value of a header this build, this game or this store cannot honour refuses the
/// journal, with the kind README gives it, and builds no world.
#[test]
fn what_a_header_names_and_a_replay_cannot_honour_is_refused_before_a_world() {
    type Edit = fn(&mut Journal);
    let build: Edit = |journal| journal.header.build ^= 1;
    let game: Edit = |journal| journal.header.game ^= 1;
    let layout: Edit = |journal| journal.header.layout ^= 1;
    let pinned: Edit = |journal| {
        journal.header.pinned.insert(RegionId(9));
    };
    let service: Edit = |journal| {
        journal.checkpoint.services.insert(1, Vec::new());
    };
    // No session's start, and nothing of the solver.
    let solver: Edit = |journal| journal.checkpoint.tick = Tick(5);
    let disk = Disk::new();
    let journal = recorded(&disk, 2);
    // The first that applies is the answer: each case also has every later case's fault.
    let cases = [
        (build, ErrorKind::VersionMismatch, "build"),
        (game, ErrorKind::InvalidData, "game"),
        (layout, ErrorKind::InvalidData, "layout"),
        (pinned, ErrorKind::InvalidData, "pins region 9"),
        (service, ErrorKind::Unsupported, "service"),
        (solver, ErrorKind::InvalidData, "physics::snapshot"),
    ];
    let built = BUILT.load(Ordering::Relaxed);
    for (at, &(edit, kind, says)) in cases.iter().enumerate() {
        let mut alone = journal.clone();
        edit(&mut alone);
        let mut with_later = journal.clone();
        cases[at..].iter().for_each(|(edit, ..)| edit(&mut with_later));
        for edited in [alone, with_later] {
            let error = replayed(&disk, edited).unwrap_err();
            assert_eq!(error.kind(), kind, "{says}: {error}");
            assert!(error.message().contains(says), "{says}: {error}");
            // No refusal says where a tree or a store is.
            assert!(!error.message().contains('/'), "{error}");
        }
    }
    assert_eq!(BUILT.load(Ordering::Relaxed), built, "a refused journal builds no world");
    assert_eq!(replayed(&disk, journal).unwrap(), equal(0, 2));
    assert_eq!(BUILT.load(Ordering::Relaxed), built + 1);
    disk.end();
}

/// A checkpoint's binds are given to the world's builder, which refuses two of one entity.
#[test]
fn a_replay_builds_its_world_with_the_checkpoints_binds() {
    let disk = Disk::new();
    // From a tick on, so that the checkpoint holds the solver a bind is held beside.
    let directory = disk.directory("a");
    let (server, _) = run(&disk, quiet(&disk.executor), 1);
    let (server, _) = run(&disk, started(&disk, server, &directory), 2);
    stopped(&disk, server).0.shutdown();
    let mut journal = read(&disk, &directory).unwrap().0;
    let entity = NetId::from_bits(9).unwrap();
    journal.checkpoint.next_net_id = NonZero::new(10).unwrap();
    let origin = |ordinal| PredictionKey { player: PlayerId(1), input_tick: Tick(1), ordinal };
    journal.checkpoint.binds.insert(origin(0), entity);
    assert_eq!(replayed(&disk, journal.clone()).unwrap(), equal(1, 2));
    journal.checkpoint.binds.insert(origin(1), entity);
    assert_eq!(replayed(&disk, journal).unwrap_err().kind(), ErrorKind::InvalidData);
    disk.end();
}

// ---- What a replay asks of its store ----

/// A store over one pack: region 1's empty baseline, a clip, and under the ID of the hash
/// 7 a baseline that hashes otherwise. With `loaders` or the ones of a baseline alone.
fn small_store(disk: &Disk, loaders: Vec<ErasedLoader>) -> (Arc<Store>, u64) {
    let baseline = Arc::new(Baseline::from_rows(AssetSet::new(), [], []).unwrap());
    let (id, cooked) = RegionBaseline::cook(&baseline);
    let mut pack = PackBuilder::new();
    pack.add(id, &cooked, Storage::Raw).unwrap();
    pack.add(RegionBaseline::id(7), &cooked, Storage::Raw).unwrap();
    pack.add(clip(), &CookedAsset::new::<Clip>(vec![1, 2, 3], []), Storage::Raw).unwrap();
    let path = disk.directory("store").join("small.pack");
    disk.executor.block_on(disk.io.replace(path.clone(), pack.finish().unwrap())).unwrap();
    let store = Store::new(disk.executor.clone(), disk.io.clone(), loaders).unwrap();
    disk.executor.block_on(store.mount(path)).unwrap();
    (Arc::new(store), baseline.content_hash())
}

fn clip() -> AssetId {
    AssetId::from_name("journal_test/clip")
}

/// A frame of a journal names a baseline and a table's assets by their exact versions: what
/// the store lacks of either ends the replay, no world stepped with another in its place.
#[test]
fn a_replay_whose_store_lacks_what_a_frame_names_ends_with_the_stores_error() {
    let disk = Disk::new();
    let journal = recorded(&disk, 1);
    // No loader for a clip, as a store that is not a simulation's has none: the pack's index
    // publishes it, and a world that asked for it would be refused where the recorder's was
    // not.
    let (store, baseline) = small_store(&disk, Vec::new());
    store.request_newest(clip(), LoadPriority::default());
    disk.executor.block_on(store.settled());
    let Readiness::Ready(published) = store.newest(clip()) else {
        panic!("the pack names the clip");
    };
    assert!(published.is_index_only());
    let named = VersionTable::from_iter([(clip(), published.version())]);
    let stale = VersionTable::from_iter([(clip(), AssetVersion::from_bits(1).unwrap())]);
    let loading = |hash, assets: Option<VersionTable>| {
        let mut journal = journal.clone();
        let load = JournalLoad {
            seed: 1,
            mode: RegionMode::Frozen,
            baseline_hash: hash,
            overlay: None,
            resources: Vec::new(),
            transient_resources: Vec::new(),
            assets,
        };
        journal.frames[0].loaded.insert(RegionId(1), load);
        let cooked = CookedWorld { store: store.clone(), ..quiet_cooked() };
        disk.executor.block_on(replay(&disk.executor, &QUIET, cooked, journal))
    };
    let empty = VersionTable::new();
    assert_eq!(loading(baseline, Some(empty)).unwrap(), equal(0, 1), "what it has is loaded");

    let cases = [
        ("no such baseline", baseline ^ 1, None),
        ("another baseline under its name", 7, None),
        ("no such version", baseline, Some(stale)),
        ("an asset by its index alone", baseline, Some(named)),
    ];
    for (what, hash, table) in cases {
        let error = loading(hash, table).err().unwrap_or_else(|| panic!("{what}: replayed"));
        assert_eq!(error.kind(), ErrorKind::NotFound, "{what}: {error}");
    }
    disk.end();
}
