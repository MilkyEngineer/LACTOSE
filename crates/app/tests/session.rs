//! What the lanes of milestone 4 write against the session surface of `lactose-app`
//! (D201), one section a lane, and the table of `ErrorPolicy::MILESTONE_4`, which runs.
//!
//! Sections 1 to 7 are compile-only: they are type-checked and never run, since every
//! body they reach is `todo!()` until its lane builds it. They pin the signatures
//! `README.md`, "The session", promises: a change that breaks one is a signature change to
//! list. Section 8 runs: the policy's table is implemented.
//!
//! Lanes `hold` and `net-scene` write against `lactose-sim` alone (`TickInput::readiness`,
//! `PlayerReadiness`), and their sketch is `crates/sim/tests/session.rs`.

#![forbid(unsafe_code)]
#![allow(dead_code, unused_variables, missing_docs, clippy::too_many_arguments)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Instant;

use lactose_app::{
    Client, ClientError, CookedWorld, DOCUMENT_DELAY_TICKS, ErrorPolicy, Game, JournalConfig,
    JournalState, MAX_WAITING_SEGMENTS, NetPace, NetServerConfig, NetStats, RegionFault, RegionOut,
    ReplayReport, RequestState, Response, Seat, Server, Source, Start, WorldConfig,
    boundary_build_id, build_server, handshake, read_journal, replay, serve,
};
use lactose_asset_api::{AssetResidency, AssetSet, HoldId, LoadPriority, Readiness, VersionTable};
use lactose_core::{Error, ErrorKind, PlayerId, Result, Tick, xxh64};
use lactose_ecs::RegionId;
use lactose_input::PlayerInput;
use lactose_io::Io;
use lactose_net::Ended;
use lactose_net::client::{ClientEvent, ClientSession};
use lactose_net::pack::JoinBudget;
use lactose_net::server::ServerNetwork;
use lactose_net::thread::NetworkHalf;
use lactose_net::transport::Wait;
use lactose_net_host::handshake::{CookedDataHash, Handshake};
use lactose_net_host::interest::{RelevancePolicy, SendBudget};
use lactose_net_host::transport::{PlayerKey, Transport};
use lactose_sim::journal::{JournalEnd, SessionId};
use lactose_sim::{SessionEvent, Simulation, TickInput, TimeScale};
use lactose_task::Executor;

// 1. Lane `journal`: a server records from where it stands, stops cleanly, and what it
// wrote is read back and replayed to equal hashes.

async fn journal_lane(
    executor: &Executor,
    game: &Game,
    io: Io,
    server: Server,
    cooked: CookedWorld,
    frames: Vec<TickInput>,
) -> Result<ReplayReport> {
    let config = JournalConfig { directory: PathBuf::from("journal"), session: SessionId([7; 16]) };
    let directory = config.directory.clone();
    let mut server = server.start_journal(executor, io.clone(), config).await?;
    for frame in frames {
        let (next, _output) = server.step(executor, frame).await?;
        server = next;
        // A segment whose write failed went to the policy, which logs it; the server
        // runs on, and the state names the first segment that may not be on disk. A disk
        // that left more than the cap of full segments waiting failed the journal too.
        if let JournalState::Failed { segment, kind } = server.journal() {
            let slow = kind == ErrorKind::ResourceExhausted;
            let waiting: usize = MAX_WAITING_SEGMENTS;
            break;
        }
    }
    let (server, state) = server.stop_journal(executor).await?;
    let clean = matches!(state, JournalState::Stopped { .. });
    server.shutdown();

    let (journal, end) = read_journal(&io, directory).await?;
    assert_eq!(end, JournalEnd::Stopped);
    assert_eq!(journal.header.build, boundary_build_id().0);
    // The header names the game that recorded: a replay handed another refuses.
    assert_eq!(journal.header.game, xxh64(game.name.as_bytes(), 0));
    let report = replay(executor, game, cooked, journal).await?;
    assert!(report.mismatch.is_none());
    Ok(report)
}

// 2. Lane `server-net`: a server put over a server end, a recorded run's frames with the
// network half pumped by hand, the seat a key names, the tables' sizes, and the query of
// a request's state. `serve` refuses `NetPace::Recorded` over a server that does not
// stream under `StreamPace::Lockstep`.

fn join_region(player: PlayerId) -> RegionId {
    RegionId(u64::from(player.0) % 4)
}

/// What `NetworkThread::spawn` takes: the network half `serve` hands back, over a
/// transport the thread can sleep in.
fn half<H: NetworkHalf>(half: &H) {}

async fn server_net_lane<T: Transport>(
    executor: &Executor,
    game: &Game,
    server: Server,
    transport: T,
    relevance: RelevancePolicy,
    budget: SendBudget,
    join: JoinBudget,
    key: PlayerKey,
    scale: TimeScale,
) -> Result<Server> {
    let config = NetServerConfig { relevance, budget, join, join_region, pace: NetPace::Recorded };
    let (mut net, mut network): (_, ServerNetwork<T>) = serve(game, server, config, transport)?;

    // A recorded run: the caller's own instants, the network half pumped between frames.
    let mut now = Instant::now();
    for _ in 0..=DOCUMENT_DELAY_TICKS {
        let _due = network.pump(now);
        let (next, output) = net.frame(executor, now).await?;
        net = next;
        now = output.next_deadline;
        // What `net-32` reads as "every tick that applies a join or a leave".
        let heavy: &BTreeSet<Tick> = &output.session_ticks;
    }

    // A key names a seat while the server holds one; a leave returns every table to its
    // size.
    let seat: Option<Seat> = net.seat(key);
    let stats: NetStats = net.stats();
    // A join into a region whose load ended is ended: the driver's query.
    let ended = matches!(net.server().request_state(RegionId(3)), RequestState::Ended { .. });
    net.set_time_scale(scale);

    let server = net.stop(executor).await?;
    while !network.closed() {
        now = network.pump(now);
    }
    Ok(server)
}

// 3. Lanes `client-worlds` and `client-bin`: the relay between the client end and the
// client's two worlds. The binary owns the session half; `Client` is told what arrived
// and says what to send.

const TRY_PRIORITY: LoadPriority = LoadPriority(u8::MAX);

/// A document try, as `Client` begins one for a `Relevant` it is pushed (`README.md`, "The
/// session", *A region's content*): from one background task, a hold on the set of the one
/// baseline asset and, where the document carries a table, a hold on that table. Its
/// lookup is `Pending` through a retry, never the failure before the try. A try that is
/// over is released by a rule of its own (row 17 of the table) and never by the try that
/// took its place: `over` stands for one that rule has found.
fn try_lane(
    store: &dyn AssetResidency,
    baseline: &AssetSet,
    table: Option<&VersionTable>,
    over: Option<(HoldId, Option<HoldId>)>,
) -> Result<(HoldId, Option<HoldId>)> {
    let held = (
        store.hold(baseline, TRY_PRIORITY),
        table.map(|table| store.hold_table(table, TRY_PRIORITY)),
    );
    let ready = matches!(store.pinned(held.0), Some(Readiness::Ready(_)))
        && held.1.is_none_or(|table| matches!(store.pinned(table), Some(Readiness::Ready(_))));
    if let Some((old_baseline, old_table)) = over {
        store.release(old_baseline)?;
        if let Some(old_table) = old_table {
            store.release(old_table)?;
        }
    }
    Ok(held)
}

async fn client_lane(
    executor: &Executor,
    mut client: Client,
    session: &mut ClientSession,
    sample: &mut (dyn FnMut(Tick) -> PlayerInput + Send),
    lead: u32,
) -> Result<Client> {
    let mut events = Vec::new();
    let mut joined = false;
    loop {
        // Read before the poll: the one poll after the end is closed returns its last
        // events, an `Ended` with `SeatTaken` among them, and nothing comes after it.
        let over = session.closed();
        session.poll(&mut events);
        for event in events.drain(..) {
            match event {
                ClientEvent::Connected => {}
                // The first acceptance built the client; a later one is a new session
                // over the same worlds, and empties the hold.
                ClientEvent::Accepted(accepted) if joined => client.rejoin(accepted, lead)?,
                ClientEvent::Accepted(_) => joined = true,
                // Every frame at once: `Client` holds a full frame, and the frames behind
                // it, until its regions have answered.
                ClientEvent::Frame(frame) => {
                    let accepted: bool = client.push(frame);
                }
                // The drop-and-reconnect path: an end the transport reported is an error
                // of kind `Network`, which the policy answers `Disconnect`.
                ClientEvent::Ended(Ended::Transport(_)) => {
                    let dropped = Error::new(ErrorKind::Network, "the connection dropped");
                    let response = ErrorPolicy::MILESTONE_4.respond(Source::Net, &dropped);
                    assert_eq!(response, Response::Disconnect);
                }
                ClientEvent::Ended(Ended::Peer(_) | Ended::Local(_)) => {}
            }
        }
        if over {
            break;
        }

        let now = Instant::now();
        if let Some(estimate) = session.clock(now) {
            client.clock(estimate);
        }
        match client.frame(executor, now, &mut *sample).await {
            Ok((next, output)) => {
                client = next;
                for ready in output.ready {
                    session.ready(ready);
                }
                if let Some(request) = output.request {
                    session.resync(request);
                }
                let loading: Option<Tick> = output.held;
            }
            Err(ClientError { error, client: Some(kept) }) => {
                // `Stop` where the player's own region is out, which every frame tests:
                // the client says which region and which fault. The caller ends, as here,
                // or dials again and calls `rejoin`, which clears it.
                if let Some(RegionOut { region, fault }) = kept.stopped() {
                    let limit = fault == RegionFault::Limit;
                    session.leave();
                    kept.shutdown();
                    return Err(error);
                }
                // Any other kept failure is the policy's `Resync`, as before.
                client = kept;
            }
            Err(ClientError { error, client: None }) => return Err(error),
        }

        // Presentation reads remote entities from the replicated world.
        let remote: &Simulation = client.replicated();
        let own: Option<RegionId> = client.own_region();
        let out: &BTreeMap<RegionId, RegionFault> = client.out();
    }
    Ok(client)
}

// 4. Lane `server-regions`: nothing of this surface. A headless frame of joins carries no
// readiness, so its world holds nobody and its recorded stream is the one it was.

fn server_regions_lane(joins: u32) -> TickInput {
    let mut frame = TickInput::default();
    for player in 0..joins {
        let player = PlayerId(player);
        frame.sessions.insert(player, SessionEvent::Join { region: join_region(player) });
    }
    assert!(frame.readiness.is_empty());
    frame
}

// 5. Lane `server-bin`: the binary's root. The handshake's three values go to the
// transport it makes; the world is built, its journal started, and then it is served.

async fn server_bin_lane<T: Transport + Wait>(
    executor: &Executor,
    game: &Game,
    world: WorldConfig,
    cooked: CookedWorld,
    data: CookedDataHash,
    io: Io,
    journal: JournalConfig,
    net: NetServerConfig,
    listen: impl FnOnce(Handshake) -> Result<T>,
) -> Result<()> {
    let transport = listen(handshake(game, &world, data)?)?;
    let server = build_server(executor, game, world, Start::Fresh, cooked)?;
    let server = server.start_journal(executor, io, journal).await?;
    let (mut served, network) = serve(game, server, net, transport)?;
    half(&network);
    for _ in 0..3 {
        let (next, output) = served.frame(executor, Instant::now()).await?;
        served = next;
    }
    let server = served.stop(executor).await?;
    let (server, state) = server.stop_journal(executor).await?;
    server.shutdown();
    Ok(())
}

// 6. Lane `swarm`: a bot presents the handshake of the build it was made from and builds
// no world for it.

fn swarm_lane(game: &Game, world: &WorldConfig, data: CookedDataHash) -> Result<Handshake> {
    handshake(game, world, data)
}

// 7. Lane `session-ci`: a journal written on one host is read on another and replayed;
// the first tick whose hash differs is the job's failure.

async fn session_ci_lane(
    executor: &Executor,
    game: &Game,
    io: &Io,
    directory: PathBuf,
    cooked: CookedWorld,
) -> Result<()> {
    let (journal, end) = read_journal(io, directory).await?;
    let report = replay(executor, game, cooked, journal).await?;
    match report.mismatch {
        None if end == JournalEnd::Stopped && report.unhashed == 0 => Ok(()),
        None => Err(Error::new(ErrorKind::InvalidData, "the journal did not end at a clean stop")),
        Some(differs) => Err(Error::new(
            ErrorKind::InvalidData,
            format!(
                "tick {}: recorded {:016x}, replayed {:016x}",
                differs.tick.0, differs.recorded, differs.replayed
            ),
        )),
    }
}

// 8. The policy's table (D201), which lanes `save-paths` (`Section`), `journal`
// (`Journal`), `server-net` (`Net`) and `client-worlds` (`Replicated`, `Region`) route
// their errors through.

fn error(kind: ErrorKind) -> Error {
    Error::new(kind, "a test's error")
}

const KINDS: [ErrorKind; 11] = [
    ErrorKind::NotFound,
    ErrorKind::InvalidData,
    ErrorKind::VersionMismatch,
    ErrorKind::Io,
    ErrorKind::StorageFull,
    ErrorKind::Network,
    ErrorKind::DeviceLost,
    ErrorKind::ResourceExhausted,
    ErrorKind::Unsupported,
    ErrorKind::Cancelled,
    ErrorKind::Platform,
];

const SESSION_SOURCES: [Source; 7] = [
    Source::Replicated { kept: true },
    Source::Replicated { kept: false },
    Source::Region { own: true },
    Source::Region { own: false },
    Source::Section,
    Source::Journal,
    Source::Net,
];

#[test]
fn milestone_four_answers_each_source_of_a_session() {
    let policy = ErrorPolicy::MILESTONE_4;
    for kind in KINDS {
        let error = error(kind);
        assert_eq!(policy.respond(Source::Replicated { kept: true }, &error), Response::Resync);
        assert_eq!(policy.respond(Source::Replicated { kept: false }, &error), Response::Stop);
        assert_eq!(policy.respond(Source::Region { own: false }, &error), Response::Log);
        assert_eq!(policy.respond(Source::Region { own: true }, &error), Response::Stop);
        assert_eq!(policy.respond(Source::Section, &error), Response::Log);
        assert_eq!(policy.respond(Source::Journal, &error), Response::Log);
        let net = if kind == ErrorKind::Network { Response::Disconnect } else { Response::Stop };
        assert_eq!(policy.respond(Source::Net, &error), net);
    }
}

#[test]
fn milestone_four_keeps_every_earlier_row() {
    let earlier = [
        Source::Executor,
        Source::Load,
        Source::Server { kept: true },
        Source::Server { kept: false },
        Source::Prediction { kept: true },
        Source::Prediction { kept: false },
        Source::Save,
        Source::Cooked,
        Source::Render,
    ];
    for kind in KINDS {
        let error = error(kind);
        for source in earlier {
            assert_eq!(
                ErrorPolicy::MILESTONE_4.respond(source, &error),
                ErrorPolicy::MILESTONE_2.respond(source, &error),
                "{source:?} with {kind:?}"
            );
        }
        // The disk-full path and the corrupt-save path read no kind: a save's failure is
        // logged and a load's stops, whatever it was.
        assert_eq!(ErrorPolicy::MILESTONE_4.respond(Source::Save, &error), Response::Log);
        assert_eq!(ErrorPolicy::MILESTONE_4.respond(Source::Load, &error), Response::Stop);
    }
}

#[test]
fn the_earlier_tables_stop_at_every_source_of_a_session() {
    for policy in [ErrorPolicy::MILESTONE_1, ErrorPolicy::MILESTONE_2, ErrorPolicy::default()] {
        for kind in KINDS {
            for source in SESSION_SOURCES {
                assert_eq!(policy.respond(source, &error(kind)), Response::Stop);
            }
        }
    }
}
