//! The error policy (architecture sections 3 and 19): what the assembly does with an
//! `Error` from each subsystem. Subsystems return `Result`; this is the one place that
//! decides.

use lactose_core::{Error, ErrorKind};

/// The `tracing` target of everything this crate logs: `app`, the crate's role name, an
/// exception to the codename rule of architecture section 19 like `io` and `physics`
/// (D119, D130). The assembly has no codename of its own, and the engine's, `lactose`, is
/// a prefix of every `lactose_*` module path: `EnvFilter` matches a directive's target by
/// prefix, so `lactose=debug` would also enable every crate's default-target events. A
/// target no module path starts with can be selected on its own.
pub const LOG_TARGET: &str = "app";

/// Where an error came from, as the policy distinguishes them. A run's `kept` says whether
/// the world came back with the error (`RunError::simulation`, `PredictError::predictor`
/// are `Some`), which is what decides between a resync and a stop.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Source {
    /// Starting the executor or the IO pool, or `Cancelled` from one of the executor's
    /// tasks or sleeps: the executor is shutting down.
    Executor,
    /// A server world's run: `step`, `run_passes`, `save_point` or the hash.
    Server {
        /// Whether the simulation came back with the error.
        kept: bool,
    },
    /// The prediction world's run: `step`, `reconcile`, `passes` or the hash.
    Prediction {
        /// Whether the predictor came back with the error.
        kept: bool,
    },
    /// Encoding a save (`encode_section`, `assemble`) or the slot's `Io::replace`. The slot
    /// keeps its previous save, unless `lactose_io::DurabilityUnknown` is the error's cause:
    /// the new save is then in the slot.
    Save,
    /// Reading a save at start: its index, its binds and its sections carried, each checked
    /// against its entry's length and hash.
    Load,
    /// A store lookup that answered `Failed` in a client's fold, for the baseline or the
    /// asset table of a region a frame made relevant: the client-only asset failure of
    /// architecture section 14.
    Cooked,
    /// The render side of a shown world: a method of its `RenderSide`, or a present call
    /// on the present thread (`README.md`, "The shown frame"). A device loss arrives here
    /// as an error of kind `DeviceLost` (architecture section 19).
    Render,
    /// The replicated world of a client: its `step`, its passes or its hash (`README.md`,
    /// "The session"). Like `Prediction`, a kept world resyncs and a torn one stops: the
    /// resync is the prediction world's, at the next frame and to the clock target, and
    /// the full frame it asks for is what brings the replicated world back. A bundle its
    /// sync point refused is no failed run: that is a region's failure.
    Replicated {
        /// Whether the simulation came back with the error.
        kept: bool,
    },
    /// A region a client could not load for the second time, after the one resync a failed
    /// region is given: its lookup answered `Failed`, the hold reached its limit, its bundle
    /// could not be built, or a world's sync point refused it. The first failure is
    /// [`Cooked`](Self::Cooked). The policy does not read which of the four it was: the
    /// client keeps it ([`Client::out`](crate::Client::out),
    /// [`Client::stopped`](crate::Client::stopped)).
    Region {
        /// Whether the region is the one the player's own character stands in.
        own: bool,
    },
    /// A saved section that cannot load, found when its region is wanted: the driver's
    /// refusal of that region's load (`StreamRefusal::Load`), or the world's of its bundle at
    /// the sync point (`LoadFailure`), while the driver's stored state of the region is a
    /// section carried from a file (`StoredRegion::Section`, D175). Reported once for each
    /// request of the region and each entry a caller's frame carries for it, whatever failed:
    /// the section's decode, its migration or its bundle, an asset it needs, or an entity of
    /// it that another loaded region holds. A region whose stored state is
    /// `StoredRegion::Records`, which this process made, or that has none is not reported
    /// here (`README.md`, "Saves and loads", *A section that cannot load*).
    Section,
    /// The journal's writer: encoding a segment or its `Io::replace`.
    Journal,
    /// The network end: an error from the transport or from a call on a session, on a
    /// server for one connection, on a client for its one connection.
    Net,
}

/// What the policy does with an error.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Response {
    /// Log it at [`LOG_TARGET`] and carry on: nothing the simulation holds was changed by
    /// the failure.
    Log,
    /// Log it, keep the world, and resync: the prediction world is resynced and a full
    /// frame is requested. A clock resync moves the pacer and the world to the clock target
    /// (`README.md`, "The client's frame"); a content resync keeps the world's own tick,
    /// since the clock was not wrong.
    Resync,
    /// Log it and stop: the run that failed ends with the error, which reaches the binary's
    /// `main`. Startup failures are these, and so is every failure of a server world, since
    /// a server never rolls back and a prepare failure means an unjournaled edit removed
    /// what a system names.
    Stop,
    /// Log it and treat the connection it came from as over; everything else runs on. The
    /// transport has already ended that connection: the error is its report. On a server
    /// the connection's seat is removed and its player leaves in the next frame, as after
    /// any other end (`README.md`, "The session", *Seats*). On a client the session is
    /// over and the binary decides whether to connect again. Milestone 4's, for
    /// [`Source::Net`] alone.
    Disconnect,
}

/// The policy: a table from [`Source`] to [`Response`], one per milestone. The milestone 1
/// table reads no error kind; milestone 2's reads `DeviceLost` from the render side;
/// milestone 4's also reads `Network` from the network end (the drop-and-reconnect path).
/// The disk-full path (`StorageFull` on a save) and the corrupt-save path (`InvalidData`
/// and `VersionMismatch` on a load, or on a section) are rows that read no kind: the
/// source decides them (architecture section 19; `README.md`, "Errors"). [`Source::Section`]
/// is `Log` under every table, since any world may be started from a save.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ErrorPolicy {
    /// Whether the table has milestone 2's row for the render side: the default is
    /// milestone 1's.
    shown: bool,
    /// Whether the table has milestone 4's rows for a session's sources.
    session: bool,
}

impl ErrorPolicy {
    /// Milestone 1: every startup and server failure stops, a kept prediction failure
    /// resyncs, a torn one stops, a save failure is logged (the slot keeps its previous
    /// save unless `Io::replace` failed after its rename), and a cooked-content failure in
    /// a client's fold resyncs at the world's own tick, so the full frame that follows
    /// retries the region (architecture section 14).
    ///
    /// It reads no error kind, so `Source::Render`, which no milestone 1 run produces, is
    /// `Stop` under it. `Source::Section` is `Log`: one region stays out and the world runs.
    pub const MILESTONE_1: Self = Self { shown: false, session: false };

    /// Milestone 2: milestone 1's table, and for `Source::Render` the first response that
    /// reads an error's kind. `DeviceLost` is `Stop`: the frame ends with the world kept
    /// (`ShownKept::Shown`), which a binary that recovers stops and shows again on a new
    /// device (`show_again`, `README.md`, "Recovery"). Every other kind is `Log`: the frame
    /// is torn or the present skipped, every world shown gets a full pass, and the next frame
    /// runs. What a shown world is built with (`build_shown`).
    pub const MILESTONE_2: Self = Self { shown: true, session: false };

    /// Milestone 4 (D201): milestone 2's table, and a row for each source a session adds.
    /// What a server with clients and a client with two worlds are built with.
    ///
    /// | Source | Response |
    /// |---|---|
    /// | `Replicated { kept: true }` | `Resync`, as a kept failure of the prediction run is: the next frame resyncs the pacer and the prediction world to the clock target and asks for a full frame; the replicated world is left as it stands until that frame replaces what it holds |
    /// | `Replicated { kept: false }` | `Stop` |
    /// | `Cooked` | `Resync`, as before: a region's first failure, which asks for the one resync the region is given |
    /// | `Region { own: false }` | `Log`: the region's second failure; the client plays without it and asks for nothing more, but for the full frame a refusal by the prediction world owes that world, which it resynced |
    /// | `Region { own: true }` | `Stop`: the client has no character to show |
    /// | `Save` | `Log`, as before, whatever the kind: `StorageFull` is the disk-full path, and the server runs on with its last save in the slot |
    /// | `Load` | `Stop`, as before, whatever the kind: a save whose front cannot be read, or a section of which is not the bytes its entry states, starts no world |
    /// | `Section` | `Log`, as under every table: the region stays out and its section is carried unchanged into the next save |
    /// | `Journal` | `Log`: the writer hands over no later segment and the server runs on |
    /// | `Net`, kind `Network` | `Disconnect` |
    /// | `Net`, any other kind | `Stop` |
    ///
    /// Under milestone 1's and milestone 2's tables every source a session adds is `Stop`,
    /// as `Render` is under milestone 1's: no run of those milestones produces one.
    /// `Section` is no session's: a world of any milestone's table meets it.
    pub const MILESTONE_4: Self = Self { shown: true, session: true };

    /// The response to `error` from `source`: the table is the contract.
    #[must_use]
    pub fn respond(&self, source: Source, error: &Error) -> Response {
        match source {
            Source::Executor | Source::Load | Source::Server { .. } => Response::Stop,
            Source::Prediction { kept: true } | Source::Cooked => Response::Resync,
            Source::Prediction { kept: false } => Response::Stop,
            Source::Save | Source::Section => Response::Log,
            // The rows of a session, read under milestone 4's table alone.
            Source::Replicated { .. } | Source::Region { .. } | Source::Journal | Source::Net
                if !self.session =>
            {
                Response::Stop
            }
            Source::Replicated { kept: true } => Response::Resync,
            Source::Replicated { kept: false } | Source::Region { own: true } => Response::Stop,
            Source::Region { own: false } | Source::Journal => Response::Log,
            Source::Net => {
                if error.kind() == ErrorKind::Network {
                    Response::Disconnect
                } else {
                    Response::Stop
                }
            }
            // The first row that reads an error's kind.
            Source::Render if self.shown => {
                if error.kind() == ErrorKind::DeviceLost {
                    Response::Stop
                } else {
                    Response::Log
                }
            }
            Source::Render => Response::Stop,
        }
    }
}

impl ErrorPolicy {
    /// [`respond`](Self::respond), logged at [`LOG_TARGET`] with the source and the error
    /// before the caller acts on it: `error` for `Stop`, `warn` for `Resync` and `Log`.
    pub(crate) fn decide(&self, source: Source, error: &Error) -> Response {
        let response = self.respond(source, error);
        match response {
            Response::Stop => {
                tracing::error!(target: LOG_TARGET, ?source, ?response, %error, "an error stops the run");
            }
            Response::Resync | Response::Log | Response::Disconnect => {
                tracing::warn!(target: LOG_TARGET, ?source, ?response, %error, "an error the run survives");
            }
        }
        response
    }
}

/// Where a world's run failure came from: the executor when it was cancelled (the executor
/// shut down), otherwise the world, kept or not.
pub(crate) fn run_source(error: &Error, kept: bool, world: fn(bool) -> Source) -> Source {
    if error.kind() == ErrorKind::Cancelled { Source::Executor } else { world(kept) }
}
