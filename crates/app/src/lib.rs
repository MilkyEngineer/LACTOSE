//! The assembly (architecture sections 2, 4 and 5.1): what turns every crate's
//! registration into an executor, a solver pool and the worlds, then runs them. This crate
//! is the timer root, the owner of the error policy, the place the `dyn` resources are
//! wired, the client's loop around the prediction world, the server's store of saved
//! regions, and the save path from the sync point to the slot. The thin binaries
//! (`app-headless` at milestone 1, `app-client` at milestone 2 with a local world,
//! `app-server` at milestone 4) link it and add what one build needs: a platform, a
//! renderer, a transport. No crate that renders, presents, pumps a window or plays sound is
//! named here, which is what keeps the server's denylist satisfiable (D83): the shown frame
//! of [`Shown`] drives the render side through `dyn` objects whose traits name
//! `lactose-rhi-api` and `lactose-present-api` alone, and the binary builds them (D162).
//!
//! The README is the contract. `tests/proof/` and `tests/headless.rs` are the milestone 1
//! proof, the latter with the headless binary's `main` and the SOUR test of the assembly;
//! `tests/spike.rs` is a compile-only sketch of what the milestone 1 netcode spike writes
//! against this surface. `tests/shown.rs` is the compile-only sketch of what
//! `lactose-app-client` writes against the shown frame, with criterion 3's (a) and (b) and
//! the frame's job, which run; `tests/frame/` is the rest of the shown frame's proof.
//!
//! Region streaming over the asset store (D175) is a facade: module `stream` holds its
//! final signatures, whose bodies are the lane `stream-impl`'s, and `README.md`,
//! "Streaming", its rules. Nothing else in this crate calls into it yet.

#![forbid(unsafe_code)]

mod assemble;
mod client;
mod crash;
mod game;
mod headless;
mod hold;
mod journal;
mod net_server;
mod policy;
mod runtime;
mod save;
mod server;
mod shown;
mod stream;
mod world;

pub use client::{Client, ClientError, ClientFrame, ClientOutput, build_client};
pub use crash::install_crash_hook;
pub use game::{CrateRegistration, Game};
pub use headless::{Headless, HeadlessConfig, RunReport};
pub use hold::{HOLD_LIMIT, RegionFault, RegionOut};
pub use journal::{
    JournalConfig, JournalRead, JournalStart, JournalState, JournalStop, MAX_WAITING_SEGMENTS,
    Replay, ReplayMismatch, ReplayReport, boundary_build_id, handshake, read_journal, replay,
};
pub use net_server::{
    DOCUMENT_DELAY_TICKS, NetFrame, NetOutput, NetPace, NetServer, NetServerConfig, NetServerError,
    NetStats, NetStop, RequestState, Seat, serve,
};
pub use policy::{ErrorPolicy, LOG_TARGET, Response, Source};
pub use runtime::{CATCH_UP_CAP, LOG_RETENTION, TICK_PERIOD, Workers, start_executor};
pub use save::{SaveEncode, SavedWorld, load};
pub use server::{
    FrameOutput, LifecycleFailures, Server, ServerError, ServerFrame, ServerSave, ServerStep,
    StepOutput, build_server,
};
pub use shown::{
    Draw, Finished, FrameCounts, FrameTime, JOIN_MARGIN, KindCounts, PresentLane, PresentReport,
    PresentSide, RECORD_RESERVATION, Region, RenderSide, Rendered, SHED_DEPTH, Shown, ShownError,
    ShownFlush, ShownFrame, ShownKept, ShownOutput, ShownStats, ShownStep, ShownStop, Stopped,
    Submitted, TARGETS, TargetIndex, build_shown, show_again,
};
pub use stream::{
    CookedWorld, HostProbe, RegionScene, SETTLE_LIMIT, StoredRegion, StreamBudget, StreamConfig,
    StreamFrame, StreamPace, StreamRefusal, StreamStats, Streamer, load_priority,
    simulation_loaders,
};
pub use world::{Start, WorldConfig};

/// What the contract promises at the type level, pinned so the implementation cannot lose
/// it without a compile error: a registration is a value a game crate can put in a
/// `static` and every binary can copy; the configurations and a saved world cross into the
/// task that starts the worlds; the server and the client are owned by the timer root's
/// task, which runs on whichever frame-critical worker picks it up; every run future, every
/// output and the save future are `Send` for the same reason; the cooked-content stand-in
/// is shared with background tasks. For the shown frame: the shown world, its run futures
/// and what `stop` hands back are `Send` like the server's; the render side is `Send +
/// 'static`, which is what the task and the job it is moved into ask, and `Sync` is not
/// asked of it (`tests/shown.rs`, section 6, implements the trait for a type that is not);
/// the present side is the `Send + 'static` state of the present thread; a shown run's
/// failure does not convert into `lactose_core::Error`, since `?` would then drop what it
/// kept; every value that crosses to the job or to the present thread is plain data; the
/// frame has the two targets rhi-api's minimum names; the margin of a frame's wait is
/// inside a tick period; and no frame is shed at a count of one.
const _: () = {
    const fn send<T: Send>() {}
    const fn send_sync<T: Send + Sync + ?Sized>() {}
    const fn copy<T: Copy + Send + Sync + 'static>() {}
    copy::<CrateRegistration>();
    copy::<Game>();
    send::<Workers>();
    send_sync::<WorldConfig>();
    send_sync::<Start>();
    send_sync::<SavedWorld>();
    send::<Server>();
    send::<Client>();
    send::<Headless>();
    send::<ServerStep<'_>>();
    send::<ServerFrame<'_>>();
    send::<ServerSave<'_>>();
    send::<ClientFrame<'_>>();
    send::<SaveEncode>();
    send::<StepOutput>();
    send::<LifecycleFailures>();
    send::<FrameOutput>();
    send::<ClientOutput>();
    copy::<ErrorPolicy>();

    const fn moved<T: Send + 'static>() {}
    send::<Shown>();
    send::<ShownStep<'_>>();
    send::<ShownFrame<'_>>();
    send::<ShownFlush>();
    send::<ShownStop>();
    send::<ShownOutput>();
    send::<ShownError>();
    send::<Stopped>();
    moved::<Box<dyn RenderSide>>();
    moved::<Box<dyn PresentSide>>();
    copy::<TargetIndex>();
    copy::<Region>();
    copy::<Draw>();
    copy::<Finished>();
    copy::<Submitted>();
    copy::<PresentReport>();
    copy::<KindCounts>();
    copy::<FrameCounts>();
    copy::<Rendered>();
    copy::<ShownStats>();
    send_sync::<FrameTime>();
    assert!(TARGETS >= 2);
    assert!(TargetIndex::new(TARGETS - 1).is_some() && TargetIndex::new(TARGETS).is_none());
    assert!(RECORD_RESERVATION >= 1);
    // A frame's limit falls inside its own period: after its start, so a frame on time
    // waits at all, and before the next deadline, so the wait ends before a tick is due.
    assert!(!JOIN_MARGIN.is_zero() && JOIN_MARGIN.as_nanos() < TICK_PERIOD.as_nanos());
    // The picture presented a frame ago is on its way at any swapchain's floor.
    assert!(SHED_DEPTH >= 2);

    // `ShownError: !Into<lactose_core::Error>`. Both impls below apply to a type that
    // converts, and the marker then cannot be inferred, which fails the build.
    trait NoPlainError<Marker> {
        const HOLDS: () = ();
    }
    impl<T: ?Sized> NoPlainError<()> for T {}
    impl<T: Into<lactose_core::Error>> NoPlainError<u8> for T {}
    let () = <ShownError as NoPlainError<_>>::HOLDS;

    // Streaming (D175). The cooked world is cloned into every world of a binary and
    // its store is called from background tasks; the driver moves with the `Server`
    // that owns it, between the workers that poll the timer root, and is never
    // shared; a stored region is shared with the task that encodes or decodes it; the
    // configuration, a refusal and the counts are plain data. `RegionScene` is asked
    // for nothing: it is reached through the `&mut` of the one task that owns the
    // render side, whose own bound is `Send`.
    send_sync::<CookedWorld>();
    send::<Streamer>();
    send_sync::<StoredRegion>();
    send_sync::<StreamFrame>();
    copy::<StreamConfig>();
    copy::<StreamBudget>();
    copy::<StreamPace>();
    copy::<StreamRefusal>();
    copy::<StreamStats>();
    copy::<HostProbe>();
    // An unbounded budget refuses nothing under any tag, and a pinned region's loads are
    // at the store's highest priority: none outranks them, though a source of priority 15
    // or more in a region's own cell shares that priority.
    assert!(StreamBudget::UNBOUNDED.regions == u32::MAX);
    let mut tag = 0;
    while tag < StreamBudget::UNBOUNDED.region_bytes.len() {
        assert!(StreamBudget::UNBOUNDED.region_bytes[tag] == u64::MAX);
        tag += 1;
    }
    assert!(load_priority(lactose_sim::RegionUrgency::PINNED).0 == u8::MAX);
    // One wait for the driver is bounded, at the sixty seconds the suites give a load:
    // long enough for a recorded session's loads, and short enough that a load which
    // never ends fails with its region named before a test runner gives up on the process.
    assert!(SETTLE_LIMIT.as_secs() == 60 && SETTLE_LIMIT.as_nanos() > TICK_PERIOD.as_nanos());

    // The session (D201). A server with clients is owned by the timer root's task as a
    // `Server` is, and so are its run futures and its output; its failure converts into
    // `lactose_core::Error` as a server's does. A journal's futures move with the task
    // that awaits them, and the one that reads borrows nothing, so a tool may spawn it.
    // The configurations, a seat, the states and a replay's report are plain data; a
    // configuration of a server with clients is copied into the task that builds it.
    send::<NetServer>();
    send::<NetFrame<'_>>();
    send::<NetStop<'_>>();
    send::<NetOutput>();
    send::<NetServerError>();
    send::<JournalStart<'_>>();
    send::<JournalStop<'_>>();
    moved::<JournalRead>();
    send::<Replay<'_>>();
    send_sync::<JournalConfig>();
    copy::<NetServerConfig>();
    copy::<NetPace>();
    copy::<NetStats>();
    copy::<Seat>();
    copy::<RequestState>();
    copy::<JournalState>();
    copy::<ReplayReport>();
    copy::<ReplayMismatch>();
    copy::<RegionFault>();
    copy::<RegionOut>();
    // A hold ends before a transport gives its client up, and lasts longer than a frame;
    // a recorded document is handed over in a later tick than its cut, so the diff has a
    // tick at the least to run in.
    assert!(HOLD_LIMIT.as_secs() == 5 && HOLD_LIMIT.as_nanos() > TICK_PERIOD.as_nanos());
    assert!(HOLD_LIMIT.as_nanos() < lactose_net_host::transport::CONNECTION_TIMEOUT.as_nanos());
    assert!(DOCUMENT_DELAY_TICKS >= 1);
    // A journal's writer gives a disk up when the full segments that wait hold the ticks
    // of as long as the transport lets a silent client stay: the most segments whose ticks
    // fit in that time.
    let segment = lactose_sim::journal::SEGMENT_TICKS as u128 * TICK_PERIOD.as_nanos();
    let timeout = lactose_net_host::transport::CONNECTION_TIMEOUT.as_nanos();
    assert!(MAX_WAITING_SEGMENTS as u128 * segment <= timeout);
    assert!((MAX_WAITING_SEGMENTS as u128 + 1) * segment > timeout);
};
