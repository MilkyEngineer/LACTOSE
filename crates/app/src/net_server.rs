//! A server with clients (architecture sections 9.1, 9.3, 9.7 and 14; D201): a
//! [`Server`] over `lactose-net`'s server end. It owns the session half and the packer's
//! task, keeps the table from a player's key to its seat, turns connections into session
//! events and acknowledgements into readiness, answers the packer's cuts, and in a
//! recorded run does all of it at fixed points of its frame. `README.md`, "The session",
//! states each rule.
//!
//! Facade: every signature is final and every body is `todo!()` until lane `server-net`
//! builds it, which moves [`Server::forget`], [`Server::request_state`] and
//! [`Streamer::state`] beside the other calls of their types.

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
/// recorded run ([`NetPace::Recorded`]): a document cut at tick `t` is handed over after
/// the step of tick `t + DOCUMENT_DELAY_TICKS`, at that frame's fixed point, and the frame
/// waits there for a diff that has not ended.
///
/// Four ticks are 66.7 ms, which is longer than the one region's diff on record (59.1 ms
/// for 100,000 entities in the dev profile, `docs/verification.md`, the binds row), so a
/// recorded frame seldom waits, and it is a tenth of the forty-two ticks a join's frame
/// is in flight at the join budget.
pub const DOCUMENT_DELAY_TICKS: u32 = 4;

/// When a server with clients runs what it does off the tick.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum NetPace {
    /// A server's ordinary run. The packer's task runs as a background job, started by a
    /// frame whenever the task is back and due, with the instant its own thread reads
    /// immediately before the call; a document is handed to the session by the first
    /// frame that finds its diff ended.
    Free,
    /// A recorded run: what each client is sent is a function of the frames, their `now`
    /// and the seeds, on any number of workers. The packer's task runs once a frame, at
    /// the frame's fixed point and with the frame's own `now`, and the frame waits for
    /// it; a document is handed over exactly [`DOCUMENT_DELAY_TICKS`] after its cut.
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
/// Fails with the server shut down as [`Server::shutdown`] does and the transport
/// dropped, as [`show_again`](crate::show_again) fails: `InvalidData` for a world that is
/// not a `Server` world under `Anchored` control, since the packer measures relevance on
/// the atlas; as `lactose_net::server::server` refuses the budgets; as the game's
/// registry fails to give the wire schema.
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
    /// and dropped with the session half; every document still in the making is awaited
    /// and dropped. No `Leave` enters a frame: the world keeps its players' rows, as a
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
    /// When the caller next calls [`NetServer::frame`]: the pacer's deadline, or the
    /// instant the packer is next due if that is earlier and the pace is `Free`.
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

    /// Resets an unloaded region the server keeps to its cooked state, between runs. The
    /// region's kept record (its last unload's export, or its section of the save the
    /// server started from) is dropped, so its next load is its baseline alone. Every
    /// entity of that record with a predicted origin is from then on live nowhere and
    /// kept nowhere, and the world is left as a process started from the server's next
    /// save would hold it: the bind of each is removed, and every reference stored under
    /// its predicted key is stored under its `NetId` instead (D142). `Ok(true)` if a
    /// record was dropped, `Ok(false)` if the server kept none for the region.
    ///
    /// Fails, changing nothing: `InvalidData` for a region that is loaded, whose load is
    /// in flight or whose unload's diff has not ended; `Unsupported` while a journal is
    /// writing, since the binds are the world's and a journal holds no edit made between
    /// two frames; and with the decoding's own error for a record that cannot be read.
    pub fn forget(&mut self, region: RegionId) -> Result<bool> {
        todo!()
    }
}
