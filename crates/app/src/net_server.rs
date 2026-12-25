//! A server with clients (architecture sections 9.1, 9.3, 9.7 and 14; D201): a
//! [`Server`] over `lactose-net`'s server end. It owns the session half and the packer's
//! task, keeps the table from a player's key to its seat, turns connections into session
//! events and acknowledgements into readiness, answers the packer's cuts, and in a
//! recorded run does all of it at fixed points of its frame. `README.md`, "The session",
//! states each rule.
//!
//! Facade: every signature is final and every body is `todo!()` until lane `server-net`
//! builds it, which moves [`Server::request_state`] and [`Streamer::state`] beside the
//! other calls of their types.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: the bodies are todo!() until lane `server-net` builds them, which \
              removes this"
)]

use std::collections::BTreeSet;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Instant;

use lactose_core::{Error, ErrorKind, PlayerId, Result, StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_net::pack::JoinBudget;
use lactose_net::server::ServerNetwork;
use lactose_net_host::interest::{RelevancePolicy, SendBudget};
use lactose_net_host::transport::{ConnectionId, PlayerKey, Transport};
use lactose_sim::{RegionRequest, TimeScale};
use lactose_task::Executor;

use crate::game::Game;
use crate::server::{LifecycleFailures, Server, ServerError};
use crate::stream::{StreamRefusal, Streamer};

/// The ticks between a cut and the frame that hands its documents to the packer, in a
/// recorded run ([`NetPace::Recorded`]).
///
/// The delay is counted in ticks run, and a frame that runs none counts as one. Each
/// frame after the one that answered the cut adds to the document's count the ticks it
/// ran, or one where it ran none; the document is handed over at the fixed point (step 7)
/// of the first frame that brings the count to `DOCUMENT_DELAY_TICKS`, and that frame
/// waits there for a diff that has not ended. So where every frame runs a tick, a document
/// cut at tick `t` is handed over in the frame that runs tick `t + DOCUMENT_DELAY_TICKS`,
/// after that frame's last step; and a paused server, which runs no tick, hands it over
/// in the fourth frame after its cut, so that a resync asked of a paused server is
/// answered. The count is a function of the frames and their `now`, as the ticks are.
///
/// Four ticks are 66.7 ms, which is longer than the one region's diff on record (59.1 ms
/// for 100,000 entities in the dev profile, `docs/verification.md`, the binds row), so a
/// recorded frame that is due one document seldom waits for it, and it is a tenth of the
/// forty-two ticks a join's frame is in flight at the join budget. A join's documents are
/// made one after another by one task, so the frame that is due them waits for the last:
/// the delay buys a recorded run no time there, and what the run sends is the same.
pub const DOCUMENT_DELAY_TICKS: u32 = 4;

/// When a server with clients runs what it does off the tick.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum NetPace {
    /// A server's ordinary run. The packer's task runs as a background job
    /// (`Executor::spawn(WorkerClass::Background, ..)`): every frame that finds the task
    /// back from its last job starts one, whatever instant that job returned, and the job
    /// reads its own instant immediately before `PackerTask::run`, on its thread. A
    /// document is handed to the session by the first frame that finds its diff ended.
    Free,
    /// A recorded run: what each client is sent is a function of the frames, their `now`
    /// and the seeds, on any number of workers. The packer's task runs once a frame, at
    /// the frame's fixed point and with the frame's own `now`, as a job spawned the same
    /// way that the frame waits for; a document is handed over [`DOCUMENT_DELAY_TICKS`]
    /// after its cut, as that constant counts them.
    ///
    /// The promise holds under three conditions, of which [`serve`] checks the first and
    /// refuses a server that breaks it. The server streams under `StreamPace::Lockstep`:
    /// under `StreamPace::Free` the tick a region loads at follows the machine, and with
    /// it a held join's admission, a cut's `unavailable` and a request's end. The caller
    /// pumps the network half itself, at fixed points between frames and with instants
    /// of its own, never through a `NetworkThread`: a threaded run is not a function of
    /// its seeds (`crates/net/README.md`). And every client of the run that is a whole
    /// [`Client`](crate::Client) has a store that published all its content before the
    /// client's first frame (`README.md`, "The session", *A recorded client*), since the
    /// frame a client acknowledges a region in follows its store's answers and reaches
    /// `TickInput::readiness`.
    Recorded,
}

/// What a server with clients is built with, beside its world.
#[derive(Clone, Copy, Debug)]
pub struct NetServerConfig {
    /// Which regions a client is sent, by the region its own entity resides in.
    pub relevance: RelevancePolicy,
    /// The bandwidth one client is sent under.
    pub budget: SendBudget,
    /// The budget full frames are sent under, and how many clients hold it at once.
    pub join: JoinBudget,
    /// The region a new player joins in: the `region` of its `SessionEvent::Join`. Called
    /// once for each seat made, on the task that drives the frame, with the player the
    /// seat was given; a pure function, so that a recording names the same regions.
    pub join_region: fn(PlayerId) -> RegionId,
    /// When the work off the tick runs.
    pub pace: NetPace,
}

/// A seat: a player the server holds, and the connection that speaks for it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Seat {
    /// The player, an identity of this session: given to the seat when it is made, the
    /// next of a count that starts at one and never gives a number twice.
    pub player: PlayerId,
    /// The connection that holds the seat now.
    pub connection: ConnectionId,
    /// The player's own entity, from the tick its join applied; `None` while the join is
    /// held for its region, when the connection is not yet admitted.
    pub entity: Option<StableKey>,
}

/// What a server with clients holds, for a test of its tables and for the binary's
/// print: every figure a gauge, back at its value before a player once that player has
/// left.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct NetStats {
    /// Seats held, those whose join waits among them.
    pub seats: usize,
    /// Seats whose join waits for its region.
    pub joining: usize,
    /// Cut requests answered whose documents are not all handed over or refused.
    pub cuts: usize,
    /// Documents in the making or made and not yet handed over, each counted once
    /// however many requests share it.
    pub documents: usize,
}

/// A [`Server`] with clients.
pub struct NetServer {
    _private: (),
}

/// Puts `server` over a server end made of `transport`: `lactose_net::server::server`
/// with the game's wire schema, the atlas of the server's cooked layout and `config`'s
/// policy and budgets. Returns the server with clients and the network half, which the
/// caller gives to a network thread or pumps itself; the session half and the packer's
/// task stay inside.
///
/// The transport was made with [`handshake`](crate::handshake)'s three values, so no
/// connection it reports was built from another protocol, other cooked data, another
/// boundary build, another gravity or another collision budget. Its caps on connections,
/// in all and for one address, are its own configuration: the server makes a seat for
/// every connection the transport reports whose key holds none.
///
/// Before it returns, the session is told the scale the server runs at
/// (`ServerSession::time_scale`, from the server's next tick): a gathered frame carries
/// none, so a server put over its transport while paused or scaled would otherwise leave
/// its clients at the default. And the server's plain boundary build ID, the canonical
/// bits of its gravity and its collision budget are logged once, at `info`: a transport
/// yields a server no event for a dial it refused, so this line is the server's half of
/// what a person compares when a client is refused for its build value
/// ([`handshake`](crate::handshake)).
///
/// Fails with the server shut down as [`Server::shutdown`] does and the transport
/// dropped, as [`show_again`](crate::show_again) fails: `InvalidData` for a world that is
/// not a `Server` world under `Anchored` control, since the packer measures relevance on
/// the atlas; `InvalidData` for [`NetPace::Recorded`] over a server that does not stream
/// under `StreamPace::Lockstep`, as `build_server` refuses a `Lockstep` world with a
/// probe; as `lactose_net::server::server` refuses the budgets; as the game's registry
/// fails to give the wire schema.
pub fn serve<T: Transport>(
    game: &Game,
    server: Server,
    config: NetServerConfig,
    transport: T,
) -> Result<(NetServer, ServerNetwork<T>)> {
    todo!()
}

impl NetServer {
    /// One frame of a server with clients at `now`: `README.md`, "The session", *The
    /// server's frame*, in that order and nothing else. Resolves to the server and what
    /// the frame did, or to [`NetServerError`].
    pub fn frame<'a>(self, executor: &'a Executor, now: Instant) -> NetFrame<'a> {
        todo!()
    }

    /// The server underneath, for its tick, its hash, its world, its streaming counts and
    /// its journal's state. There is no `&mut` to it: a caller that stepped it, or set
    /// its scale, behind the session would leave the packer a tick or a scale short.
    #[must_use]
    pub fn server(&self) -> &Server {
        todo!()
    }

    /// `Server::set_time_scale`, and the session told: every client is sent the scale
    /// from the next tick on (`ServerSession::time_scale`).
    pub fn set_time_scale(&mut self, scale: TimeScale) {
        todo!()
    }

    /// The seat `key` names, while the server holds one for it.
    #[must_use]
    pub fn seat(&self, key: PlayerKey) -> Option<Seat> {
        todo!()
    }

    /// What the server holds.
    #[must_use]
    pub fn stats(&self) -> NetStats {
        todo!()
    }

    /// Ends the session and hands the server back, for its journal's stop and its
    /// shutdown. `ServerSession::shutdown` ends every connection with `EndReason::Left`
    /// and closes the end; the packer's task is taken back from its job, if it is out,
    /// and dropped with the session half; the task that makes documents is awaited where
    /// it is out, and what it made is dropped with what waited for it. No `Leave` enters a
    /// frame: the world keeps its players' rows, as a
    /// world that stops does. The caller goes on pumping the network half until it is
    /// `closed`, which sends the ends.
    pub fn stop(self, executor: &Executor) -> NetStop<'_> {
        todo!()
    }
}

/// What one frame of a server with clients produced.
pub struct NetOutput {
    /// Ticks run this frame, after the cap.
    pub ticks: u32,
    /// The cap was hit with ticks still owed, as `FrameOutput::behind`.
    pub behind: bool,
    /// When the caller next calls [`NetServer::frame`]: the pacer's deadline, as
    /// `FrameOutput::next_deadline`, under either pace. The packer's own instant is no
    /// part of it: under `Free` the task is out when the frame ends, and the next frame
    /// starts it again whatever it answered.
    pub next_deadline: Instant,
    /// The lifecycle's requests the server's driver did not answer, as
    /// `FrameOutput::requests`.
    pub requests: Vec<RegionRequest>,
    /// The lifecycle's failures of this frame's ticks, as `FrameOutput::failures`. Each
    /// asset failure among them was handed to the session for every client.
    pub failures: LifecycleFailures,
    /// The streaming driver's refusals, as `FrameOutput::refusals`.
    pub refusals: Vec<StreamRefusal>,
    /// The ticks of this frame that count as applying a join or a leave (the owner's
    /// "every tick that applies a join or a leave"): each tick whose sync point applied a
    /// `Join` or a `Leave`, and each tick `ServerSession::cut` returned for a full
    /// frame's request, which is where a join's documents are exported.
    pub session_ticks: BTreeSet<Tick>,
}

/// How a run of a server with clients fails: the error, and the server when its world
/// survived. Decided as [`ServerError`] is, and `None` in the same cases. Converts into
/// [`Error`].
///
/// Two cases are its own. `None`, with an error of kind `Cancelled`, where the packer's
/// job or a task the frame waited for came back `Cancelled`: the executor shut down, the
/// packer's task was dropped with its job, and a server with clients has no other; the
/// server underneath is dropped with what is left, as after a cancelled run. `Some`, with
/// an error of kind `Cancelled` from `Source::Net` (`Stop`), where the frame found the
/// session closed (`ServerSession::closed`) after its first step's poll: the network half
/// was dropped or closed, which only the caller does while the server runs. That frame
/// ran no tick and the events its poll read entered none; the caller ends as after any
/// `Stop`, with [`NetServer::stop`]. A session is also closed once the packer's task is
/// dropped, so a frame looks at the packer's job before it polls, and one whose job came
/// back `Cancelled` is the first case and never this one.
pub struct NetServerError {
    /// What failed.
    pub error: Error,
    /// The server with clients, if its world survived the failure.
    pub server: Option<NetServer>,
}

impl fmt::Debug for NetServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NetServerError")
            .field("error", &self.error)
            .field("kept", &self.server.is_some())
            .finish()
    }
}

impl fmt::Display for NetServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for NetServerError {}

impl From<NetServerError> for Error {
    fn from(failed: NetServerError) -> Self {
        failed.error
    }
}

/// [`NetServer::frame`] in flight, owning the server until it resolves.
#[must_use = "futures do nothing unless awaited"]
pub struct NetFrame<'a> {
    run: Pin<Box<dyn Future<Output = Framed> + Send + 'a>>,
}

/// What a frame of a server with clients resolves to.
type Framed = core::result::Result<(NetServer, NetOutput), NetServerError>;

impl Future for NetFrame<'_> {
    type Output = core::result::Result<(NetServer, NetOutput), NetServerError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.run.as_mut().poll(cx)
    }
}

/// [`NetServer::stop`] in flight: resolves to the server underneath.
#[must_use = "futures do nothing unless awaited"]
pub struct NetStop<'a> {
    run: Pin<Box<dyn Future<Output = core::result::Result<Server, ServerError>> + Send + 'a>>,
}

impl Future for NetStop<'_> {
    type Output = core::result::Result<Server, ServerError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.run.as_mut().poll(cx)
    }
}

/// What the streaming driver holds of a region: the answer of [`Streamer::state`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum RequestState {
    /// Not wanted: never requested, cancelled, or unloaded since.
    Idle,
    /// Wanted and not yet in the world: the request waits (a budget's refusal is a wait),
    /// its load is in flight, or its bundle is in a frame the world has yet to accept.
    Loading,
    /// In the world: the sync point accepted its bundle.
    Loaded,
    /// The load ended and is not tried again while the request stands
    /// (`StreamRefusal::Loader`, `StreamRefusal::Load`): a `Cancel` and a new request try
    /// again, which is what the region's leaving the ring and entering it again does.
    Ended {
        /// The kind the refusal carried: `Unsupported` for a missing loader.
        kind: ErrorKind,
    },
}

impl Streamer {
    /// What the driver holds of `region`, as of the last [`poll`](Self::poll). Reads the
    /// driver's own tables and starts nothing.
    #[must_use]
    pub fn state(&self, region: RegionId) -> RequestState {
        todo!()
    }
}

impl Server {
    /// [`Streamer::state`] of the server's driver; [`RequestState::Idle`] for a server
    /// that has none (a `Directed` world).
    #[must_use]
    pub fn request_state(&self, region: RegionId) -> RequestState {
        todo!()
    }
}
