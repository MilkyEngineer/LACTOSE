# The assembly (`lactose-app`)

What turns every crate's registration into an executor, a solver pool and the worlds, and
then runs them: the timer root, the owner of the error policy, the place the `dyn`
resources are wired, the client's loop around the prediction world, the frame of a world
that is shown, the server's store of saved regions, and the save path from the sync point
to the slot. The thin binaries link it: `app-headless` at milestone 1, `app-client` at
milestone 2 with a local world that is shown, and `app-server` at milestone 4, when
`app-client` gains its replicated world.

| | |
|---|---|
| Tier | assembly |
| Determinism boundary | outside |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: implemented.** Every public signature is the facade's (D131, and D162 for the
shown frame), unchanged, and its body is implemented; the proof below runs. Every sentence under
"Behaviour the signatures cannot express" is one a dependent crate may rely on and the
implementation must meet. Architecture sections 2, 3, 4, 5.1, 5.2, 8.3, 9.2, 9.3, 9.7,
11, 14, 15.2, 15.3, 16, 18, 19, 20 and 22 are the design; where this file and the
architecture disagree, the architecture wins and this file is wrong. Decision D131
records the choices those sections left open. `crates/sim/README.md`,
`crates/task/README.md`, `crates/predict/README.md`, `crates/net-api/README.md`,
`crates/net-host/README.md`, `crates/persist/README.md`, `crates/io/README.md`,
`crates/physics-api/README.md`, `crates/physics-rapier/README.md`,
`crates/input/README.md` and `crates/anim/README.md` are the contracts this crate builds on
and never restates: what they say about runs, the sync point, the pacer, the predictor's
loop, staged frames and the fold, the container, the atomic replace, the solver pool and
the registration functions holds here unchanged.

**Status of streaming: implemented (D175).** Module `stream` streams regions over the
asset store: `CookedWorld`, `Streamer`, `RegionScene`, `StoredRegion`, the budgets, the
refusals and the counts. "Streaming" below is the contract, "What `stream-impl` changes"
lists each older signature of this crate the lane changed, and "Proof for D175" names the
test that holds each rule. `Server`, `Client`, `Shown` and `Headless` run over a
`CookedWorld`; the trait `Cooked` is gone, and every test of `tests/stream.rs` runs.
`crates/asset-api/README.md` (D173), `crates/renderer/README.md` (D172),
`crates/bundle/README.md` and the "Streaming" blocks of `crates/sim/README.md` and
`crates/persist/README.md` are the contracts it builds on.

**Status of the shown frame: implemented.** Module `shown`, `WorldConfig::shown`,
`Source::Render` and `ErrorPolicy::MILESTONE_2` are D162's, which adds to D131's surface.
It changes no function and no field D131 fixed, and one type, by adding to it: `Source`,
an enum that is not `#[non_exhaustive]`, gains the variant `Render`, so a `match` that
names every variant gains an arm, and none is written outside this crate. Every signature
of theirs is D162's, unchanged, and lane `frame-impl` wrote their bodies. The blocks from
"The shown frame" to "What D162 asks of other crates" are the contract they meet, and
"Proof for the shown frame" says what holds it. Architecture sections 3, 5.1, 5.3, 8.1, 8.3, 11, 16 and 19 and the milestone 2
plan's decisions 5.1, 5.5, 5.6, 5.11, 5.16 and 5.18 are their design. They build on
`crates/present-api/README.md` and
`crates/rhi-api/README.md`, which this crate names, and, behind the two objects the binary
hands it, on `crates/render-graph/README.md`, `crates/renderer/README.md` and
`crates/platform/README.md`, which it may not name (`crate-tiers.toml`,
`[server_denylist]`; decision 5.11).

**Status of the session (D201): the journal is implemented, and the rest is a facade.**
Module `journal` holds the journal's writer, its reader, the replay driver and the boundary
build ID; "Proof for the journal" names what holds them. The handshake and modules
`net_server` and `hold` are the final signatures of what milestone 4's session adds beside
them: a server with clients and its seats, a request's state, and what a client with two
worlds adds to `Client`. Their bodies are `todo!()` and the lanes `server-net` and
`client-worlds` write them. `ErrorPolicy::MILESTONE_4`, its five sources and
`Response::Disconnect` are implemented. "The session" below is the contract, and
`tests/session.rs` the sketch of what each lane writes against it. D201 changes one type
by adding to it, as D162 did: `Source` gains five variants and `Response` one, and
`ClientOutput` three fields, which a frame leaves empty until `client-worlds`. No recorded
stream moves: nothing that stood calls a new body.

D142 changed no signature of this crate: `build_server` and `load` do what the bullet
"Binds" under "Saves and loads" states, and "Proof for D142" names the tests that hold it.

Amending a signature is allowed in the change that needs it. Say so in the change
description and list what changed, because `app-headless`, the milestone 1 netcode spike,
the SOUR test of the assembly, `app-client` from milestone 2 and, from milestone 4,
`app-server` and `net` are written against this surface. `tests/headless.rs` holds the
binary's `main` (which `crates/app-headless` is) and the SOUR test of the assembly,
`tests/spike.rs` is a compile-only sketch of the spike's loop, and `tests/shown.rs` is one
of the client binary's wiring and of `frame-impl`'s tests: a change that breaks one is a
signature change to list.

## Surface

| Item | Purpose |
|---|---|
| `CrateRegistration`, `Game` | What a game crate contributes, as function pointers (its generated `register_types`, `setup`, `register_systems`, `register_migrations`), and the game as the binary hands it over: every crate in call order, the game's own ordering edges, its session applier |
| `Workers`, `start_executor` | What the assembly decides for the executor beyond the builder's defaults (SOUR's workers and chaos modes, a replay, the platform), and the one place an executor is built |
| `CATCH_UP_CAP`, `LOG_RETENTION`, `TICK_PERIOD` | The timer root's constants: four ticks per frame, the structural-log retention every world is built with, the tick period every pacer is built with |
| `WorldConfig`, `Start` | What the assembly decides for one world (layout, region control, policy, physics, retention), and where a server world starts: fresh, or from a saved world |
| `build_server`, `Server` | A server world between runs: the simulation, its pacer, the schema table, the time scale, the baseline of every loaded region, the store of every saved region that is not loaded (`kept`); `step` for an unpaced tick, `frame` for one frame of the timer root, `resync` for the pacer, `save_point` and `encode_save` for a save, `relevance` for a region's relevance message, `shutdown` to drop the world and wait for its solver threads |
| `ServerStep`, `ServerFrame`, `ServerSave`, `StepOutput`, `LifecycleFailures`, `FrameOutput`, `ServerError` | The server's runs in flight; what a step produced (the lifecycle's requests and its load, session and asset refusals); what a frame produced (ticks, `behind`, the next deadline, the gathered frame, every step's requests and refusals); and how a run fails with the server kept or gone |
| `build_client`, `Client` | A client's prediction world between runs: the predictor, its pacer, the lead, the sample history; `push` for a staged frame, `clock` for an estimate, `frame` for one frame of the timer root's client half, `shutdown` |
| `ClientFrame`, `ClientOutput`, `ClientError` | The client's frame in flight, what it produced (ticks, `behind`, the next deadline, the reconciliation, the rollback's wall time, a resync, the presentation events), and how it fails |
| `ErrorPolicy`, `Source`, `Response`, `LOG_TARGET` | The policy as a table from where an error came from to what the assembly does with it; the `tracing` target everything here logs at, `app` |
| `SavedWorld`, `load` | Every region's saved state at one tick, each a `StoredRegion`, which is what a container decodes to and what a save point yields; the load path from the slot's bytes to a `Start::Loaded` |
| `SaveEncode` | A save being encoded on background tasks; the bytes then go to `lactose_io::Io::replace`, which nothing here wraps |
| `install_crash_hook` | The panic hook every engine binary installs first in `main`: a text report to stderr, then to a file in the directory the binary names, then the abort ("The crash hook" below) |
| `HeadlessConfig`, `Headless`, `RunReport` | The headless app: the executor, the IO pool and one server world, stepped from a test or run at tick rate by a tool, saved to a slot, shut down in order |
| `WorldConfig::shown`, `RECORD_RESERVATION` | The configuration of a world that is shown, and the physics reservation a frame's record is left with while the step blocks: one, until `record-stall` reports |
| `JOIN_MARGIN`, `SHED_DEPTH` | How long before the next tick's deadline a paced frame stops waiting for the frame before it, 2 ms; and the count of finished pictures still on their way to the display, taken as a present call begins, at which the frame after that call is shed: three, as `reviewer-gpu` measured it on the M1. `frame-pace` reads both |
| `build_shown`, `show_again`, `Shown` | A shown world between runs: a `Server` built by `build_server`'s path with extract's outputs installed, and the render side driven beside it; `step` for one tick and its frame, joined; `frame` for one paced frame; `flush` to join the frame in flight; `stop` to end the render side, take the world's extract outputs out and hand both back; `show_again` to show the world `stop` handed back through a new render side, with no world assembled again; `server` and `server_mut` for what a `Server` offers by reference; `stats` |
| `RenderSide`, `PresentSide`, `PresentLane` | The two traits the assembly drives the render side through, which name no backend (decision 5.11): the object the binary builds over the device, the graph, the renderer and the presentation schedule; the state of the present thread, over the swapchain; and the lane to it |
| `TARGETS`, `TargetIndex`, `Region`, `FrameTime`, `Draw`, `KindCounts`, `FrameCounts`, `Submitted`, `Finished`, `PresentReport` | What crosses those traits, all plain data: the two offscreen targets by index; whether a region is open, or the point that frees one; the frame's time and fraction; what a frame draws into; a drawn frame's counts by world kind; what a submit left; what one present call reads, and what it did |
| `ShownStep`, `ShownFrame`, `ShownFlush`, `ShownStop`, `Rendered`, `ShownOutput`, `ShownStats`, `Stopped`, `ShownError`, `ShownKept` | The shown world's runs in flight; what a frame did on the render side (drew, hid, waited for a region, was busy, was torn); what a paced frame produced; the counters since the build; what `stop` hands back; and how a run fails, with what survived it |
| `Source::Render`, `ErrorPolicy::MILESTONE_2` | The render side as a source of errors, and the table a shown world is built with: a lost device stops the run, and any other error tears the frame or skips the present |

Hidden plumbing, which the implementation may reshape: the solver pool's construction and
the exit count a world waits on (`runtime::solver_pool`, `runtime::SolverExit`); the
pending time scale, the scale the last step carried, the bundles queued for the next step
and the migrations inside `Server`; the clock estimate with the ticks granted since it was
taken, the lead, the pending resync, the newest frame tick whose fold failed and the tick
the last frame's steps started from inside `Client`; the frame in flight or the idle render
side, the snapshot's reading half, the present role's queue path, the present call in
flight, each target's last read and the flags of the frame's state inside `Shown`
(`shown::Flight`, `shown::Side`); the bit inside `ErrorPolicy` that says which milestone's
table it is.

| `CookedWorld`, `simulation_loaders` | The cooked world a binary runs, which replaces `Cooked`: the store by its residency surface and the region layout; and the one list of the engine's loaders every binary whose worlds step registers (D175, facade) |
| `Streamer`, `StreamFrame`, `StoredRegion` | The streaming driver of one server world: a region's load from the store, its unload as the save's diff, the records of the regions not loaded, and each loaded region offered to a scene (D175, facade) |
| `StreamConfig`, `StreamBudget`, `StreamPace`, `SETTLE_LIMIT`, `HostProbe`, `load_priority` | What the assembly decides for a world's streaming: the budgets, how host memory is read, whether a step waits for the driver; the longest one such wait lasts; and the store's priority for a region's urgency (D175; `load_priority` and the constant implemented) |
| `StreamRefusal`, `StreamStats` | Each request the driver could not meet as a value, and the counts beside it (D175, facade) |
| `RegionScene` | What a shown world's render side is to the driver: a region's arrival and departure at the GPU scene, and whether the scene was made anew (D175; `stream-impl` makes it a supertrait of `RenderSide`) |

| Item (D201; the first four rows are implemented, the others a facade but where a row says so) | Purpose |
|---|---|
| `JournalConfig`, `Server::start_journal`, `Server::stop_journal`, `Server::journal`, `JournalState`, `JournalStart`, `JournalStop`, `MAX_WAITING_SEGMENTS` | The journal's writer: where a server's segments go and whose they are, the checkpoint and segment zero at the start, a frame and a hash a step, sixty frames a segment handed to the IO pool one after another, how many may wait for a slow disk, the short last segment of a clean stop, and what the journal is doing |
| `read_journal`, `JournalRead` | A directory's segments given to `lactose_sim::journal::JournalReader` in number order: the journal and where it ended, or the reader's refusal |
| `replay`, `Replay`, `ReplayReport`, `ReplayMismatch` | The replay driver: a world built from a journal's header alone, its checkpoint restored, every frame stepped over a store and every hash compared; the first tick that differs as a value |
| `boundary_build_id` | The boundary build ID of this binary, embedded at build time: what a journal's header and the handshake carry |
| `handshake` | The three values a binary presents and checks, the build value folded with gravity and the region collision budget |
| `serve`, `NetServer`, `NetServerConfig`, `NetPace`, `DOCUMENT_DELAY_TICKS` | A `Server` over `lactose-net`'s server end: the frame of a server with clients, and the fixed points a recorded run does its work at |
| `NetFrame`, `NetStop`, `NetOutput`, `NetServerError`, `NetStats`, `Seat` | That frame in flight and what it produced, the stop that hands the server back, how it fails, the sizes of its tables, and the seat a player's key names |
| `RequestState`, `Streamer::state`, `Server::request_state` | What the streaming driver holds of a region, so that a join into a region whose load ended is ended |
| `Client::replicated`, `Client::rejoin`, `Client::out`, `Client::own_region`, `Client::stopped`, `HOLD_LIMIT`, `RegionFault`, `RegionOut` | A client's replicated world, a new session over its worlds, the regions it plays without and why, the region its own character stands in, and the limit of the hold |
| `ClientOutput::request`, `ClientOutput::ready`, `ClientOutput::held` | What a client's frame owes the server: the one request for a full frame with its reason, the acknowledgement of each region loaded in both worlds, and the frame the hold keeps |
| `ErrorPolicy::MILESTONE_4`, `Source::{Replicated, Region, Section, Journal, Net}`, `Response::Disconnect` | The policy's table for a session (implemented) |

Hidden plumbing D201 adds: none that is public. `ErrorPolicy` holds a second private bit,
which says whether the table has a session's rows.

## What each consumer needs, and where this surface gives it

| Consumer | Needs | Where |
|---|---|---|
| Lane `journal` | Every signature it fills in this crate and in `lactose-sim`, the order of a start, what a step records, when a segment is handed over and what a failed write does, what a replay builds from and refuses, the build script it adds and the check that holds a member's build script to its manifest | Module `journal`; "The session", *The journal's writer*, *Reading and replaying*, *The boundary build ID*; `tests/journal.rs`, `tests/build_id.rs` |
| Lane `server-net` | The frame of a server with clients in order, the seat rules, what a recorded run fixes, the driver's query, the handshake's values and the line it logs of them, and the policy's row for a drop | Module `net_server`, `handshake`; "The session", *A server with clients*, *Seats*, *A request's state*; `tests/session.rs`, section 2 |
| Lane `client-worlds` | The replicated world and its steps, the pool, the hold and its limit, a region's tries and the holds they take on the store, the four faults and a region's standing, what is acknowledged and what is asked, each as a row of one table, the model of that table it ports over the real client, and the one older signature it changes | Module `hold`, `ClientOutput`; "The session", *A client's two worlds*, *A region's content*; `tests/content.rs`; `crates/asset-api/README.md`, "Residency", *A hold on a table*; `tests/session.rs`, section 3 |
| Lane `hold`; `game-sim`'s mover (`net-scene`) | Readiness as the frame's field and the record a system reads; who puts the entries in | `crates/sim/README.md`, "Readiness"; "The session", *Seats*, *Readiness*; `crates/sim/tests/session.rs` |
| Lane `save-paths` | A source for a saved section that cannot load, `Log` under every table; what is counted once; what a caller of its own steps reads of it | `Source::Section`; "Saves and loads", *A corrupt save*, *A section that cannot load*, *A save that fails*; `tests/proof/damaged_save.rs`, `tests/proof/failed_save.rs`, `tests/frame/saved.rs` |
| Lane `server-regions` | That a frame of joins with no readiness holds nobody, so its recorded stream stands | `crates/sim/README.md`, "Readiness", *Which worlds hold*; `tests/session.rs`, section 4 |
| `lactose-app-server` (lane `server-bin`) | The order of a server's start and stop with its journal on, and what its transport is made with | `handshake`, `build_server`, `Server::start_journal`, `serve`, `NetServer::stop`, `Server::stop_journal`; `tests/session.rs`, section 5 |
| `lactose-app-client` (lane `client-bin`) | The relay between the client end and `Client`, the world presentation reads remote entities from, a re-join, and how a `Stop` says why | `Client::push`, `ClientOutput::{request, ready, held}`, `Client::replicated`, `Client::rejoin`, `Client::stopped`; `tests/session.rs`, section 3 |
| `tools/swarm` (lane `swarm`) | The handshake of the build a bot was made from, with no world built | `handshake`; `tests/session.rs`, section 6 |
| Lane `session-ci` | A journal read on a host that did not write it, replayed, and the first tick that differs | `read_journal`, `replay`, `ReplayReport`; `tests/session.rs`, section 7 |
| `stream-impl` | Every signature it fills and every older one it changes, with the order of a region's load, the thread of each call and the test that holds each rule | Module `stream`; "Streaming", "What `stream-impl` changes", "Proof for D175" |
| The renderer (`scene-impl`, then `stream-impl`; `lactose-app-client`'s object) | When an arrival is offered, with what, from which task, when a refused one is offered again, how a held region takes a later table, that no arrival is offered which a version would refuse, what a readmission needs of the texture pools, what happens after a lost device | `RegionScene`, called from `Streamer::sync_scene` in the scene's turn, where `prepare` could be called; `admit` returns `Admission::bytes`; "Streaming", *The scene* |
| The store (`residency-impl`) | That no step of it runs on a frame's thread, how often `pinned` is asked, who releases what and when | "Streaming", *Threads*, *Holds*, *Looks* and *Failures*: `hold` and `release` on background tasks; `pinned` once at a hold's name and again in a poll whose generation is not the one of that hold's last look; `newest` of each asset of a hold that answered `Failed`; a task that may return a hold's name never dropped; a new hold's name taken before the hold it replaces is released |
| `collision-impl` | That a region's table is installed no later than the tick the region enters `Simulated`, and its loader registered in every binary whose worlds step | A region enters with its table in its bundle, always; `simulation_loaders` and `StreamRefusal::Loader` |
| `persist-stream`, `cook-region` | Which of their calls the driver makes, in which order, on which worker | "Streaming", *A region's load* and *Saves* |
| `io-measure` (rows 127 and 129) | A streaming load whose bytes in flight it can bound and whose peak it can read, with nothing of the driver in the way | The driver sets no budget of the store's and submits no read: `lactose_asset_api::Budgets` through the binary's `set_budgets`, `ResidencyStats::in_flight_peak` |
| `measure-m3`'s `region-cycle` | A 100,000-row region unloaded and reloaded sixty times in an `Anchored` headless world the measurement holds in process; the unload's diff and the reload's stage and bundle as times it can read; the longest store step; the contention of the store's locks | An `Anchored` headless world whose `StreamingTarget` or anchor it moves; `StreamStats::{unloaded, entered, hold_longest, release_longest, looks}`; the pure calls timed directly (`crates/persist/README.md`, consumers) |
| `measure-m3`'s `memory-m3` | What a readmission costs a shown world that streams, on a device: the bytes it queues again, the frames its region's static instances go undrawn, the texture pool's slots and bytes across it, the scene's longest turn. Two readings the null tests leave to it: the frames until nothing of the cooked `streaming` migrant's destination is pending, and that a region held back while a shared table moves is drawn in every frame ("Proof for D175", cases (b) and (a) of the scene's turn) | `StreamStats::{readmitted, readmitted_bytes, admitted_bytes, turn_longest, refused_scene}` through `Server::stream`; the renderer's `RegionStatus::pending` and `MemoryReport`, which the measurement reads through `ClientRender::renderer()`; "Streaming", *The scene* |
| `budgets` (decision 5.14) | Each budget's shape, its refusal as a value and a counter, where its number is set; what the texture pool's headroom is for | `StreamBudget`, `StreamRefusal::{Regions, HostBytes, Store, Scene}`, `StreamStats::refused_*`; `WorldConfig::stream`; "Streaming", *Budgets*, which states the headroom rule and ends with the numbers and what they are held to (D194) |
| `game-sim` (row 84) | To want a region ahead of any anchor, with nothing of this crate named | `lactose_sim::StreamingTarget` (`crates/sim/README.md`, "Streaming"); the driver answers the request it causes like any other |
| `app-headless` (milestone 1) | Start an executor, an IO pool and a server world from the game's registrations, run N ticks at tick rate, report the hash, save, shut down in order; `main` returns the first fatal error | `Headless::{start, run, hash, save, shutdown}`, `RunReport`; the policy's `Stop` is `main`'s `Err` |
| | The same from a save, losing no saved region | `load` before any world exists, `Start::Loaded`, the store ("Saves and loads" below) |
| Every engine binary | A panic reported as text to stderr and to a file, and the process aborted, in every profile | `install_crash_hook`, first in `main` ("The crash hook" below) |
| A SOUR test of the assembly | Build from the session's workers, layout and chaos; one unpaced tick at a time with the hash after each and every refusal visible; the chaos log at the end | `Workers::{frame_workers, chaos}`, `WorldConfig::layout`, `Headless::{step, hash, shutdown}`, `StepOutput::failures`; the glue is `tests/headless.rs`, section 4 |
| The milestone 1 netcode spike, server side | Step the server once per frame with the sessions and inputs its jitter buffer released; take the gathered frame for its packer; the player's entity after a join; a full frame for the join over the table the server simulates with | `Server::frame` with a frame callback, `FrameOutput::gathered`, `Server::simulation` with `lactose_input::player_entity`, `Server::relevance` and `Server::time_scale` into a `StagedFrame::resync` |
| The spike, client side | Build the prediction world on `JoinAccepted`; queue staged frames; one frame with a scripted sample; the last eight samples to send; a resync to request; the rollback cost and correction count to record | `build_client`, `Client::{push, frame, history}`, `ClientOutput::{reconciled, rollback, resync}` |
| | Pace by its own round-trip estimate until `net` computes one | `Client::clock` with a `ClockEstimate` it fills by hand |
| Game crates (milestone 5; the sketches now) | Register once and be built into every world kind, with no code of theirs running before `main` and nothing a dev-profile restart cannot redo | `CrateRegistration` as a `static` of function pointers; `Game::crates` in call order; `Game::sessions` for the player's entity |
| | Order their own sets against another crate's, the engine's included, without owning a stage list | `Game::order`; a game crate names `lactose_input::sets::APPLY`, `lactose_physics_api::sets::WRITE_BACK` and `lactose_anim::sets::ADVANCE` directly, since it depends on those crates |
| `persist` | Its pure calls placed on threads: one diff per exported region and one encode per region on background workers, the assembly once they resolve; the loader run before any world exists with the registry the world will have; the records' baseline by hash; the records of an unloaded region kept until it loads again; the saved world's binds read from every region's records and given to the builder before any region loads (D142) | `Server::save_point`, `Server::encode_save`, `load`, `Server::baseline`, `Server::kept`, `build_server` with `Start::Loaded` |
| `io` | The pool started once by `app` with the binary's platform, the save directory created at startup, the slot written as one `Io::replace`, the pool shut down before the executor | `Headless::{start, save, shutdown}`; "Saves and loads" below |
| The store's driver (`asset` at milestone 3, `net` at milestone 4) | Every `Load` the lifecycle issues, told which ones the server answers itself; the region's table resolvable for either; a `Release` when a region's export is in the store | `StepOutput::requests`, `FrameOutput::requests`, `Server::kept`; "Saves and loads" below |
| `asset` (milestone 3) | The store a world streams from, by its residency surface, and the region layout | `CookedWorld`, `simulation_loaders`; "Streaming" |
| `lactose-app-client` (milestone 2; `frame-impl`) | Build a local world that is shown from the game's registrations and two objects of its own, with no backend named below it; run one paced frame from its root; know what each frame did | `build_shown` with `WorldConfig::shown()`, a `Box<dyn RenderSide>` and a `PresentLane`; `Shown::frame`, `ShownOutput`, `Shown::stats`; "The shown frame", "What `lactose-app-client` wires" |
| | Write its render side over the graph and the renderer, and its present side over the swapchain, with every contract stated | `RenderSide`, `PresentSide` and the values they pass; "The render side", "The targets and the present thread"; `tests/shown.rs`, sections 1 and 2 |
| | End with frames in flight, and after a lost device, in the order `lactose-platform` gives, with no `?` able to drop the render side on its root's worker | `Shown::stop`, `Stopped`, `ShownError::kept`, which a caller matches since the error does not convert; "Errors", "Shutdown" |
| The fixed-frame mode of decision 5.1 | One tick and one frame at a time, with a time, an extent and a sample of its own; every frame drawn; the last target's bytes and the frame's values to dump | `Shown::step` with a `FrameTime` and an extent; `Rendered::Drew::point` to wait for; `Stopped::render` taken back by `Any`; `tests/shown.rs`, section 4 |
| `frame-impl`'s tests of criterion 3 | A render side with no device that logs and blocks where the test says; a shown world and the same world unshown, stepped alike; the hash after each tick | `RenderSide` and `PresentSide` implemented by a test; `Shown::step`, `Shown::server`, `Server::step`; "Determinism of a shown world"; `tests/shown.rs`, section 5, and `tests/frame/` |
| `lactose-renderer`, `lactose-render-graph` and `lactose-presentation`, behind the binary's object | A job's context for the record and for the presentation schedule's forks, with no lock and no `Sync` asked of the object; the sink installed and replaced at the right frames; one extent a frame; the target's last read as a point; no pass of extract between `prepare` and the next open region; no submit behind a present on a worker; the drop off the workers, the graph first | `RenderSide::{open, present, draw}` take `&mut JobContext`, lent by `Executor::run_job`; "The frame's three states", "Counts, torn frames and resets"; `Draw`; "The shown frame"; "The targets and the present thread"; `Stopped::render` |
| `lactose-platform`'s present thread, and the `swapchain` lane | The state its thread owns, declared by the frame; one call in flight; a last call that drops the swapchain; no host signal owed | `PresentSide` as the `S` of `present_thread`, `PresentLane`; "The targets and the present thread"; `Shown::stop` |
| `measure-m2` | What to time and count for `frame-pace` and `record-stall`, what to record beside the counts, and the reservation to vary | `ShownOutput`, `Rendered` with `queued`, `held`, `shed` and `Busy`, `Shown::stats`, `PresentReport::waiting`; `JOIN_MARGIN` and `SHED_DEPTH`; `WorldConfig::physics` beside `RECORD_RESERVATION`; "Pacing" |
| `game-sim` (the mover; `frame-impl`) | What to write so that the local world moves, with the binary declaring nothing a world registers | "The mover of the local world" |
| `app-server`, `net`, and `app-client`'s replicated world (milestone 4) | The places named now and the signatures that will change | `Client` gains the replicated world; `build_client` loses `entity`; `Workers::platform` already takes the platform crate's `ClientPlatform`, from milestone 2; `Server::relevance` already takes the executor; a shown client's two worlds; "Not in this crate yet" |
| The error policy (architecture section 19) | One place that decides, as a value a test can read | `ErrorPolicy::MILESTONE_1`, `ErrorPolicy::MILESTONE_2`, `Source`, `Response`; "Errors" below |

## The registration a game crate writes

A game crate exposes its generated functions, and nothing runs before `main` (architecture
section 18). It may name neither this crate nor `lactose-persist` (`crate-tiers.toml`), so it
writes no `CrateRegistration` (`game/game-sim` is the one there is):

```rust
use lactose_core::Result;
use lactose_sim::{Registration, SessionApplier, TypeTable};

pub fn register_types(types: &mut TypeTable) -> Result<()> { Ok(()) }
pub fn register_systems(registration: &mut Registration) {}
pub fn sessions() -> Box<dyn SessionApplier> { todo!() }
```

The binary holds the registration value, lists the crates and hands the game to the assembly
(`tests/headless.rs`, section 3, is the headless binary's `main` in full). A binary declares
nothing a world registers, so it passes no setup and no migration function (architecture
section 8.1, D152); where a game crate's registration value and its migrations are declared
is decided before milestone 5 (`docs/verification.md`):

```rust
use lactose_app::{CrateRegistration, Game, Headless, HeadlessConfig, Start, Workers, WorldConfig};

static GAME_SIM: CrateRegistration = CrateRegistration {
    name: "game-sim",
    types: game_sim::register_types,
    setup: None,
    systems: game_sim::register_systems,
    migrations: None,
};

static GAME: Game = Game {
    name: "sketch",
    crates: &[GAME_SIM],   // in call order; game-ai and game-content follow at milestone 5
    order: None,           // the game's own `Registration::order` edges
    sessions: Some(game_sim::sessions), // `None` drops and logs every session event
};

fn main() -> lactose_core::Result<()> {
    let config = HeadlessConfig {
        workers: Workers::default(),
        world: WorldConfig::headless(),
        start: Start::Fresh,
        saves: Some("saves".into()),
        packs: None, // a cooked directory, for a world that streams ("Streaming")
        budgets: Budgets::UNBOUNDED, // the store's over it: a binary's are `STREAMED`
    };
    let mut app = Headless::start(&GAME, config)?;
    let report = app.run(600, Box::new(|_tick| lactose_sim::TickInput::default()))?;
    println!("{:#018x}", report.hash);
    app.shutdown();
    Ok(())
}
```

## Behaviour the signatures cannot express

**Registration** (architecture sections 5.2, 6.1 and 18; `crates/sim/README.md`, "The
registration a game crate writes")

- Every `TypeTable` of the process is built by `Game::types`, a fresh one per world and per
  load, in this order and no other: `TypeTable::new()`; `lactose_input::register_types`,
  `lactose_net_api::register_types`, `lactose_physics_api::register_types`,
  `lactose_anim::register_types`, `lactose_present_api::register_types`,
  `lactose_predict::register_types`; then every
  `Game::crates` entry's `types` in list order. Every world kind is built from the same
  function of the same list, the engine's prediction-only and client-only types included,
  so the protocol hash of architecture section 9.1 is the same on the client and the
  server and a save written by one world of the process loads in any other. Registration
  order changes no hash (`crates/sim/README.md`, "The world hash"), so the order is for the
  log and the error message alone: a failing `types` fails `Game::types` with the crate's
  `name` in the message.
- Every world, whatever its kind, gets the same setup functions in this order:
  `lactose_net_api::setup`; `lactose_physics_api::setup(world, backend, config.physics)`
  with the backend built for this world ("The executor and the solver pool" below);
  `lactose_present_api::setup`; then every crate's `setup` that is `Some`, in list order.
  The same registration functions in this order: `lactose_input::register_systems`,
  `lactose_net_api::register_systems`, `lactose_physics_api::register_systems`,
  `lactose_anim::register_systems`, `lactose_present_api::register_systems`; every crate's
  `systems` in list order; `Game::order` if `Some`; then the assembly's own ordering
  function, which holds the edges between engine crates' sets and is empty at milestone 1
  (no two engine crates place an exclusive system in one stage or pass). The edges a game
  needs against the engine's sets are the game's own, in `Game::order`: an exclusive
  `Stage::Input` set after `lactose_input::sets::APPLY`, an exclusive `Stage::Post` set
  against `lactose_physics_api::sets::WRITE_BACK`, a parameter writer before
  `lactose_anim::sets::ADVANCE`. `StageBuilder::add` skips a system whose `worlds` exclude
  the kind, so one set of functions serves every world.
- Every world gets `SimulationBuilder::inputs(Box::new(PlayerInputApplier::new()))`. A
  server world gets `sessions(game.sessions())` when `Game::sessions` is `Some`, and the
  builder's default otherwise. A prediction world gets
  `check(lactose_predict::check_prediction_reads)` and no session applier; its staged-state
  hook is the predictor's (`Predictor::new` installs it). Nothing else is added: the
  replicated world's hook is `lactose-net`'s and the replicated world is not built here
  yet.
- `WorldConfig` goes into the builder as `layout`, `regions`, `policy` and `log_retention`;
  `physics` goes to the backend's setup. `log_retention` below `CATCH_UP_CAP` is refused at
  build with `InvalidData`, since the builder cannot check it and this crate owns the cap.
  `build_client` refuses `regions` other than `Directed` with `InvalidData` before anything
  is built: a prediction world loads the regions the frames name, in the mode its fold gives
  them ("The client's frame" below). `lactose-sim`'s builder refuses an `Anchored` world
  that is not a `Server` as well; `build_client`'s check refuses it earlier, before the
  solver pool starts, with its own message. A `Start::Loaded` sets `tick` and `next_net_id`
  from the saved world; `Start::Fresh` leaves the builder's defaults.
- A function pointer is the registration's shape because the dev profile's restart rebuilds
  the worlds from the same functions with nothing to re-create, because every world of a
  process is built from the same set, and because nothing a registration holds can reach a
  save. A crate that needs state at registration keeps it in a resource its `setup`
  inserts.

**The executor and the solver pool** (architecture sections 5.1 and 16; D111)

- `start_executor` is `Executor::builder()` with each `Some` field of `Workers` applied
  (`frame_workers`, `background_workers`, `chaos`, `replay`, `platform`), then `build`. A
  binary builds one executor; every world of the process runs on it. `Executor` is a
  handle: `Headless` holds one, a `Server` or `Client` holds none and is handed `&Executor`
  at every run, so the executor outlives every world it steps.
- `Workers::replay` is for step-driven runs: a recorded log is followable only by the same
  sequence of runs, and a paced run interleaves steps and passes by wall time.
  `Headless::run` refuses an executor built with a replay (`Unsupported`, before anything
  runs); `Headless::step` and the SOUR glue replay as `lactose_sim::harness` does.
- Each world gets its own solver pool and its own backend, built beside the world by
  `build_server` or `build_client`: `rayon::ThreadPoolBuilder` with
  `executor.frame_worker_count() - config.physics.reserved_workers` threads, at least one,
  named `solver-<n>`, never `use_current_thread`, with a `start_handler` that enters
  `ThreadClass::PhysicsSolver` on each thread before it takes work (the deterministic
  floating-point state, and the scheduling class best effort: a refusal is logged at `warn`
  and the thread runs on) and an `exit_handler` that counts the threads as they exit;
  `lactose_physics_rapier::backend(pool)`, which enters the class again on every thread, for
  a pool built without this handler (entering the class a thread is already in is harmless):
  the handler adds entry before any job, independent of the backend. A one-worker executor
  (SOUR's workers mode) gets a one-thread pool. Two worlds in one process (the spike) have
  two pools; milestone 4 decides whether a client's two worlds share one. The count is what
  `Server::shutdown` and `Client::shutdown` wait on ("Shutdown" below): rayon's
  `ThreadPool::drop` terminates the pool and returns before its threads have exited.
- A `Platform` is the binary's: `Workers::platform` is `None` for the headless binary and
  `StdPlatform` is used, for the executor and the IO pool alike; `app-client` passes the
  platform crate's `ClientPlatform` from milestone 2, whose topology is `StdPlatform`'s
  (`crates/platform/README.md`, "`ClientPlatform`").
- A shown world is built with `WorldConfig::shown()`, which is `headless()` with
  `physics.reserved_workers` set to `RECORD_RESERVATION`: the frame-critical workers that
  stay awake while the tick's physics step blocks on the solver pool, which is what the
  record of the frame before has left in the overlap (architecture sections 5.3 and 16).
  It is one, which is `lactose-physics-api`'s own default, until the result file
  `record-stall` reports at one and at two (the milestone 2 plan, decision 5.16; D153). A
  follow-up commit changes the constant and nothing else if the file shows it wrong. The
  solver pool's size follows it, as above.

**The timer root** (architecture sections 5.1 and 11; `crates/sim/README.md`, "The timer
root")

- Every pacer is `TickPacer::new(now, TICK_PERIOD, CATCH_UP_CAP)` with `now` the instant
  the world is built, so its first tick is due at that instant: a poll at the build instant
  yields one tick. `Server::resync(now)` is `TickPacer::resync(now)`, after which the next
  tick is due one period after `now` and nothing is owed; `Headless::run` calls it at its
  start, and a loop calls it before its first `frame` after any gap in which it did not
  poll (steps, a save), since the pacer otherwise catches the gap up at the cap with
  `behind` set. `CATCH_UP_CAP` is four in every shipped configuration and `LOG_RETENTION`
  (120) is at least it, pinned at compile time.
- `Server::frame(executor, now, frames)` does the following, in this order, and nothing
  else: `pacer.poll(now)`, preceded by `pacer.resync(now)` while `time_scale()` is zero
  (a pacer stopped with a tick owed still pays it out, which would run a tick on a paused
  world, and an unpause owes from the last paused frame on), the budget's ticks taken as
  one when it owes none and a zero scale is pending ("Time scale" below); for each tick,
  `frames(next)` with `next` the tick about to run (`Tick(tick().0 + 1)`), and
  `Server::step` with what it returns, its requests and refusals appended to the
  output's, or an end to the frame's stepping on
  `None`, the due ticks not run being forgotten (the pacer counted them) and nothing else
  changing, and the same end after a step that carried a zero scale, pending or the
  callback's own, so no tick runs with the world paused; `Simulation::run_passes` once,
  whether or not a tick ran and whether or not the scale is zero; then `GatherState::take`,
  through `lactose_net_api::gather_state`, into the `FrameOutput`. The caller sleeps until
  `next_deadline` with `Executor::sleep_until` and calls again. The frame callback runs on
  the task that drives the frame, a frame-critical worker, between steps, so what it
  drains (a jitter buffer, a session queue) is read in tick order and never concurrently
  with a step; it must not block, and `None` is for ending a bounded run at its last tick
  and nothing else, since the ticks it forgets are simulation time lost.
- `Server::step(executor, frame)` is one `Simulation::step` with `frame`, nothing paced
  and no pass run, and it is the whole of what `Headless::step` and a SOUR test do per
  tick. Both paths apply the same edits to the frame before stepping, in this order: a
  pending time scale replaces `frame.time_scale`; every bundle queued for this step goes
  into `frame.loaded`; a `frame.loaded` entry for a region the store holds is replaced by
  the stored state, the entry lending its `mode` and its `assets` ("Saves and loads"
  below). After the step, both paths reconcile the store against the world the step left,
  never against the frame, in this order: diff every export the lifecycle made into the
  store against the baseline its region had when it was exported ("Saves and loads"
  below); record the baseline of every bundle in `frame.loaded` whose region is not among
  `take_load_failures()`; remove from the store every region `World::regions` holds after
  the step, and from the baselines every region it does not; answer every `Load` request
  for a kept region by queuing its bundle for the next step; and take the requests and
  the load, session and asset failures into the `StepOutput`, logging each failure at
  `warn` with the region or player and the kind. A frame's output holds every step's
  requests and failures in step order. Nothing is consumed silently, an event the game's
  session applier fails included (`lactose-sim` reports it as a `SessionFailure`): a SOUR
  test asserts `StepOutput::failures.is_empty()` after every tick.
- `behind` is reported in `FrameOutput` and `RunReport`, never acted on here: the overload
  ladder is not in this crate yet. A frame that steps zero ticks still runs the passes and
  still reports a `next_deadline` one period ahead while paused.
- The timer root's task: `Headless::run` spawns the loop on a frame-critical worker
  (`Executor::spawn` with `WorkerClass::FrameCritical`), the task owning the server for
  the run, and drives it from the calling thread with `Executor::block_on`; it runs on
  whichever frame-critical worker picks it up, as architecture section 5.1 says, and its
  sleeps are the timers' (D113). `Headless::step` is driven by `block_on` from the calling
  thread with no task of its own: the thread that owns a `Headless` is never a worker. The
  spike and the milestone 4 binaries write their own loop around `Server::frame` and
  `Client::frame` and may spawn it the same way.

**Time scale** (architecture section 11; `crates/sim/README.md`, "Time")

- The scale is the assembly's decision on the server, and it reaches the pacer by
  direction, because a pause must reach the world before the ticks stop and an unpause
  must make a tick due before any tick can carry it. `Server::set_time_scale(scale)`
  records `scale` for the next step, by either path, to carry as `TickInput::time_scale`
  in place of what the frame callback put there; a `scale` equal to `Server::time_scale`
  with none pending is dropped. Nonzero: the pacer paces by `thousandths / 1000` from the
  call and `Server::time_scale` is `scale` at once, so a paused server has ticks due at
  its next `frame` and the first of them carries the unpause. Zero: the pacer and
  `Server::time_scale` change only after the step that carried it, a `frame` whose poll
  owes no tick runs that one tick for it, and under `frame` the step that carries a zero,
  pending or the callback's own, is the frame's last, the rest of its budget forgotten as
  after `None`, so however many ticks the frame owed (a 30 Hz loop, a 2x scale, a
  catch-up), no tick runs after the pause. A zero set while a nonzero scale is pending
  and the world's mirror is already zero (a paused server's unpause taken back before any
  step carried it) cancels the pending scale and puts the pacer and `Server::time_scale`
  back to zero, and no tick runs for it. After any step that carried a scale, by either
  path and from either origin (a pending scale or the callback's own entry), the pacer and
  `Server::time_scale` are that scale. So between runs, with no scale pending,
  `Server::time_scale` equals the world's mirror; with a nonzero one pending it is that
  scale; with a zero pending it is the scale the pacer still paces by. For a pause:
  `set_time_scale(PAUSED)`, the next frame runs exactly one tick, which carries
  `Some(PAUSED)`, the world's mirror reads `PAUSED`, then the pacer is at zero and no tick
  is due; for an unpause: `set_time_scale(REAL_TIME)`, the pacer is at one, the next
  frame's first due tick carries `Some(REAL_TIME)` and the mirror reads it. Under `frame`,
  a scale the callback puts in `time_scale` itself is carried and mirrored the same way but
  cannot unpause, since no tick is due while paused: a loop that pauses and resumes calls
  `set_time_scale`. The passes still run once per frame while paused. A pause whose frame
  owed no tick runs its one tick ahead of the pacer's schedule, so the schedule drifts by
  at most one tick per pause, which nothing catches up.
- On a client the scale is never decided: the fold before each step reads the newest due
  frame's `time_scale` that is `Some` into that step's `TickInput` and into the pacer,
  times the clock estimate's `rate_thousandths / 1000`; the first step's fold is made
  before the poll. So a replicated pause due by the first step stops the ticks at the frame
  that folds it (the frame carrying the pause stays queued, since `StagedInbox::due` does
  not pop, and the hook applies it at the next step's sync point), and a replicated unpause
  makes ticks due at the frame that folds it, the first of which carries `Some(REAL_TIME)`
  and pops both frames. A scale first due at a later step of a frame that catches up enters
  the world at that step and paces from the frame's `next_deadline` on. The ticks the poll
  granted still run, past a pause too, where a server's frame ends at it: a client that
  stopped there would stand at the server's paused tick with its lead gone.

**The client's frame** (architecture sections 9.2, 9.4 and 14; `crates/predict/README.md`,
"The loop `app` writes"; `crates/net-api/README.md`, "The staged frame")

- `Client::push(frame)` is `StagedInbox::push` on the prediction world's inbox, between
  runs; `false` is logged and enters nothing. The replicated world's inbox is `net`'s at
  milestone 4, when `push` pushes into both.
- The clock target of a resync with a hint `h` (step 8's, or none) is stated once and used
  by every resync below: the last clock estimate's `server_tick` advanced by the ticks this
  client's pacer granted since the estimate was taken (the sum of every poll's budget), or
  `h` if that is later or there is no estimate, plus the lead; with neither an estimate nor
  a hint, the world's own tick. The pacer paces by the replicated scale times the estimate's
  rate, so the granted ticks follow the server's through a pause or slow motion, and the
  target does not overshoot the server by the pause's length or the ticks slow motion did
  not run, as wall time would; the pacer drops what it owes beyond the cap, so a client that
  fell behind lands short, and the hint lifts it. Step 8's hint is the newest tick the inbox
  ever accepted (`StagedInbox::accepted_tick`), never before the reason's tick, whose frame
  it accepted: a tick the server has reached, and at or beyond every frame queued, where the
  reason's tick (`Behind`'s `server` is the oldest queued frame after the present) can land
  short of frames already queued and resync again at the next frame. A stale estimate or a
  stall therefore never puts the world behind a frame the inbox already holds, and one
  resync covers what queued during it.
- `Client::frame(executor, now, sample)` does the following, in this order, and nothing
  else:
  1. A pending clock resync (a `snap` from `clock`, or the kept failure of the previous
     frame): `pacer.resync(now)`, then `Predictor::resync` to the clock target with no
     hint.
  2. The first step's fold, from `StagedInbox::due(next)` for `next = tick() + 1`: the
     newest due frame's `time_scale` that is `Some` into the input and into the pacer
     ("Time scale" above), and each due frame's `regions` as `crates/net-api/README.md`
     states: `Irrelevant` removes
     any pending `loaded`, `assets` and `modes` entry and inserts `unloaded`; `Relevant`
     inserts `loaded` through `RegionRelevance::to_bundle(baseline, None, table)` with
     `baseline` from `RegionBaseline::lookup` over the store and `table` the message's
     table through `PinnedTable::pin`, or `None`, its `mode` then set to `Simulated` where the
     message's `mode` is `Simulated` and it carries a table, and `Frozen` otherwise:
     `to_bundle` gives the replicated world's mode, the prediction world runs its kernels
     and steps its bodies only in a `Simulated` region, and a region enters `Simulated` only
     once its table is published (architecture section 14; `build_client` requires
     `Directed`, under which the lifecycle loads the mode the bundle names); `Assets`
     inserts the table pinned; `Mode` changes the server's mode of the region, which the
     client keeps for every region the frames made relevant, and is dropped for a region the
     step leaves unloaded; after either, the region's mode is `Simulated` where the
     server's last one is and a table is published by then, whichever of the two came
     first, and `Frozen` otherwise; a `full` frame first clears what earlier due frames
     folded and puts every region of `World::regions` in `unloaded`. A region the server
     holds `Frozen` while it has its table (inactive under `Anchored`, or by a `Directed`
     frame's mode) is therefore frozen in the client's prediction world too, and nothing the
     server sends of it corrects anything there. A region whose baseline the store answers
     `Pending` is left out of the fold; one it answers `Failed` fails the fold (`Source::Cooked`).
     The client remembers the newest frame tick whose fold failed and resyncs once per
     failing frame tick: when the newest failing due frame is newer than the remembered
     tick, the failure is logged (`Source::Cooked`, `Resync`), its tick remembered, and
     unless step 1 resynced this frame the world is resynced at its own tick with the pacer
     untouched: a content resync, reported in the output so the full frame that follows
     retries the region (architecture section 14). A failing frame folded again, as one that
     stays queued through a pause is every frame, is left out again and resyncs nothing, so
     a pause does not send a `ResyncRequest` per frame.
  3. `pacer.poll(now)`, preceded by `pacer.resync(now)` while the pacer is paced at zero,
     as the server's frame does, its budget's ticks added to the estimate's granted count.
  4. One `Predictor::step` per due tick, each with the fold of the frames due at its own
     tick, which are the frames its hook pops: step 2's in the first, and in each one after
     it a fold made as step 2's just before the step. Each step's hook leaves no due frame
     queued, so no frame is folded into two steps and none is popped unread. When a later
     step's fold read a scale and the budget is not `behind`, `next_deadline` is read again
     at that scale, by a poll at the same `now`, which grants nothing. A later step's fold
     that fails is logged and remembered as step 2's is, and its content resync is step 8's,
     not one between two steps: `Predictor::resync` restarts the record, and with it would go
     every frame the earlier steps popped and step 5 has yet to reconcile. The local
     player's sample for `next` is `history.get(next)` when the history holds one, else
     `sample(next)`, inserted: a tick predicted before a backward
     resync is predicted again with the sample the server was sent, since
     `SampleHistory::insert` keeps the first and the packet carries the history. `sample`
     runs on the task that drives the frame and must not block.
  5. `Predictor::reconcile`, its wall time measured around the await; then the prediction
     world's lifecycle failures, which `app` alone takes on a client:
     `take_load_failures`, `take_session_failures` (empty while the fold carries no
     session event) and `take_asset_failures`, each logged at `warn` as the server's are
     ("Errors" below). A rollback re-applies a step's recorded input, and with it a refused
     bundle, which the lifecycle reports again; it can also refuse a bundle its first
     application loaded, when a correction made live an entity the bundle's overlay holds.
     The client keeps the tick and region of every refusal it reported since the last
     `Predictor::resync` (steps 1, 2 and 8 clear them); a refusal with a kept tick and
     region is a repeat and is dropped unlogged, every other is reported, so a refusal is
     reported once and none is lost.
  6. `Predictor::passes`.
  7. `take_present_events`.
  8. If `Reconciled::resync` is `Some`: `pacer.resync(now)`, then `Predictor::resync` to
     the clock target, with the hint the clock target names above. Otherwise, if step 5
     reported a refused bundle or took an asset failure, or a fold of step 4 failed for a
     frame newer than the remembered one, and neither step 1 nor step 2 resynced this
     frame, the world is resynced at its own tick with the pacer untouched: a content
     resync, as step 2's, reported so the full frame that follows retries the region
     (architecture section 14: a client-side asset failure requests a resync). It also
     restarts the ring after the refusal, so no later rollback re-applies it. No asset
     failure reaches a client today: the fold sets no `TickInput::failures`, and `predict`
     strips them from the ticks it re-simulates.
  9. If the budget was `behind`: `pacer.resync(now)`.

  A kept failure of any run resolves with the client kept (`ClientError::client` is
  `Some`) and a clock resync marked: the policy's response is `Resync`, the caller calls
  `frame` again, and that frame performs it in step 1 and reports it.
- `ClientOutput::resync` is `Some(tick)` only for a frame that resynced the world, by step
  1, 2 or 8 (a clock resync, a fold that failed, a reconciliation behind or too old, or a
  refused bundle or asset failure), and `tick` is where the world now stands: the caller
  sends a `ResyncRequest` for it. `events` is what `take_present_events` returned;
  `reconciled` is what `reconcile` returned, moved; `rollback` is the wall time of the
  reconcile await, zero when nothing was re-simulated.
- `Client::clock(estimate)` sets the lead to `lead_ticks` rounded up, the pacer's scale
  to the world's `TimeScale` times `rate_thousandths / 1000`, keeps the estimate with its
  granted count at zero, and on `snap` marks a clock resync for the next frame's step 1.
  `build_client` takes the lead the caller chose, since no estimate exists at the join.
- `Client::history` holds the last `REDUNDANT_SAMPLES` samples by tick, filled by `frame`
  and never by the caller; the caller encodes it into every input packet.

**The shown frame** (architecture sections 3, 5.1, 5.3 and 11; the milestone 2 plan,
decisions 5.1, 5.5, 5.6 and 5.11; D162; `crates/present-api/README.md`, "The registration
and the frame `app` writes")

**Status: implemented.** This block and the ones after it, down to "Errors", are what
`frame-impl` made true; the rows of "Errors" and "Shutdown" that name a shown world are
theirs too. Each sentence is one a dependent crate may rely on.

- A shown world is a `Server` world that is drawn: milestone 2's local world, the kind the
  headless binary runs (decision 5.1). `build_shown` builds it by `build_server`'s path,
  from the same arguments, and adds three things and nothing else: the `lactose-sim`
  builder option that leaves a `Server` world's presentation events for the frame ("What
  D162 asks of other crates"); the writing half of `lactose_present_api::snapshot_channel`,
  installed with `ExtractState::set_snapshot`; and `RenderSide::sink()`, installed with
  `ExtractState::set_sink`. None of the three is hashed state ("Determinism of a shown
  world"). `frame-impl` adds `lactose_present_api::{register_types, setup,
  register_systems}` to this crate's engine lists, for every world kind, after
  `lactose_anim`'s entry in each: "Registration" above states the lists as they are before
  that change and changes with it, as does `tests/schema_record/engine.txt`. A world with
  no output installed runs extract's pass and writes nothing
  (`crates/present-api/README.md`), so the headless world and the shown one are one
  registration.
- `Shown` owns that `Server` and the render side: the `Box<dyn RenderSide>` and the
  `PresentLane` the binary built. Every run takes `Shown` by value and hands it back, as a
  `Server`'s runs do. Between runs `Shown::server` and `Shown::server_mut` give what a
  `Server` offers by reference: the time scale, `resync`, the hash, the store, `relevance`,
  `encode_save`. The world's runs take a `Server` by value and are not among them: `step`
  and `frame` are `Shown`'s own, and a save point of a world while it is shown is not here
  yet ("Not in this crate yet"). The world's extract outputs are the frame's: `build_shown`
  and `show_again` install them, `Shown::stop` takes them out, and a caller that installs a
  sink or a writer itself breaks the frame's count of full passes.
- `Shown::frame(executor, now, frames, window)` is one paced frame. It does the following,
  in this order, and nothing else:
  1. **The ticks.** `Server::frame`'s first half, unchanged: the poll with its resync
     while paused, the budget, and `frames(next)` and `Server::step` for each tick ("The
     timer root" above). The render task in flight, if any, runs beside these ticks: it is
     that of the last frame that started one. That is the overlap of architecture section
     5.3, and the only one. (`Server::frame` is this half and step 4's passes and gather,
     back to back.)
  2. **The wait for the frame before.** It awaits the render task in flight, up to the
     frame's *limit*: the next tick's deadline, which the pacer gave in step 1
     (`TickBudget::next_deadline`), less `JOIN_MARGIN`, 2 ms. The await is raced with
     `Executor::sleep_until(limit)`, and the task is polled first at each wake. If the
     task resolves first, the frame takes back what the task owned, and what that task's
     frame did is `ShownOutput::joined`. If the limit comes first, this frame is *busy*
     ("The frame's three states"): it runs nothing more and resolves with `deferred` as
     `Some(Rendered::Busy)`, a margin before the next tick is due. So the frame itself
     waits no later than its limit. That the wake at the limit comes on time is the
     executor's to give, and rests on a worker the frame's job never takes (*One worker
     stays out of the frame's job*, below). A frame whose limit has passed when its ticks
     are done looks once and waits for nothing: its sleep resolves at its first poll,
     since `Sleep::poll` answers a passed deadline before it registers a timer. That is
     every frame that is behind, whose next deadline is its own `now`, and a frame whose
     ticks overran. On an executor of one frame-critical worker every frame looks so,
     whatever its limit (the same bullet). Past the bound on deferring, and only there,
     the frame awaits the task with no limit. Once the task is taken back, and until step
     5, no tick's stage and no method of the render side is in flight but the ones the
     steps name.
  3. **The state.** The frame *draws*, *waits* or is *hidden* ("The frame's three
     states"). Deciding may take one job (`Executor::run_job`; "The render side"), which
     calls `RenderSide::open`, when no region is known to be open. Where the present role
     shares the graphics queue that job is started only with no present call in flight.
     The task awaits the call up to the same limit, under step 2's timer, and takes its
     report when it returns; if the limit comes first, the frame is busy as in step 2, and
     the call is awaited with no limit only past the same bound ("The targets and the
     present thread").
  4. **The passes**, unless the frame waits. The sink is changed where the state or the
     last frame's counts ask for it ("Counts, torn frames and resets"); then
     `Simulation::run_passes` once, whether or not a tick ran; `GatherState::take` into
     `ShownOutput::world.gathered`; `World::take_present_events`; and
     `ExtractState::publish` with that batch.
  5. **The render task**, unless the frame waits. It is spawned on a frame-critical worker
     (`Executor::spawn`, `WorkerClass::FrameCritical`) and owns the render side, the
     snapshot's reading half, the lane and the protocol's state until it resolves. It
     runs:
     1. the frame's job, one call of `Executor::run_job` ("The render side"), in which:
        `SnapshotReader::acquire`, once; `RenderSide::present` with the acquired frame and
        the frame's time; and, where the frame draws, `RenderSide::draw` with the target,
        the extent and the target's last read;
     2. where the frame drew and the present role shares the graphics queue, the hold: the
        await of the present call in flight, if any;
     3. where the frame drew, `RenderSide::submit`, from the task's own poll: the latch
        and the submit, with nothing of this crate's between them;
     4. where it submitted, the present protocol's one decision ("The targets and the
        present thread"): at most one call queued on the lane, and none awaited after it.
        A frame whose submit was held queues none, and nor does a frame that is shed.
  6. `frame` resolves with the world's half as `Server::frame` reports it, `joined`, and
     `deferred` where the frame waited. It does not wait for the render task it started.
- So extract is exclusive (architecture section 5.3). The passes of a frame run after its
  ticks have resolved and before a tick of the next frame starts, since one task owns the
  `Simulation` and awaits each of its runs; and they run with no method of the render side
  in flight, since the frame took the last render task back, resolved, before them. A
  render task's job reads the snapshot and seals the region only after its own frame's
  `publish`, and the next pass begins only after that task was taken back. So no frame
  reads the snapshot buffer or the ring region extract is writing (the milestone 2 plan,
  criterion 3(a)), by order, with no lock held across either.
- So the next frame's extract begins only after this frame is submitted.
  `crates/renderer/README.md` allows it from `prepare` on ("What `frame-design` must still
  decide"); the frame does not take that, because the render side is one object with one
  owner at a time, and a pass that ran beside `record` would write through the sink while
  the rest of the object is lent to recording jobs. What the order costs is pictures. What
  a record may cost a tick's start is not the order's but the workers': whether one is
  left to wake the root while the record runs (*One worker stays out of the frame's job*,
  below). While a record outlasts the tick period, or on a shared queue a submit is held
  for a present call, the frame that begins waits for the task until its limit. It draws
  as soon as the task resolves, and it is busy if the limit comes first: it has run its
  ticks and draws nothing. So a record a little over the period costs a picture now and
  then, and not every second one: each frame draws a little later in its period than the
  one before, until one meets its limit. `reviewer-gpu` ran this order on MoltenVK with a
  queue of its own and a margin of 2 ms, ten seconds a run (the review of D162's third
  draft). A record of 17 ms showed 56.8 pictures a second, one of 18 ms 53.7 and one of 20
  ms 48.4; run again as step 2 is written, in the review of the fourth draft, 56.7, 53.7
  and 48.2. A join that waited with no limit showed 56.9, 53.8 and 48.6 and started its
  ticks 17.5 to 20.4 ms late at P99; a look that waited for nothing showed 30.0 at each.
  `reviewer`'s model, at the margin of 2 ms, gives the wait 56.7, 53.4 and 48.0. In the
  probe's runs with the wait every tick started within half a millisecond of its deadline
  at P99. That lateness is the probe's own timed wake and not the executor's keeper, so
  those runs show what the order does to the pictures, and say nothing of a record whose
  jobs fill the frame-critical workers, which is the bullet named above. The ticks are
  what a `Server` world may not give up: beyond the cap on catch-up a server "climbs the
  overload ladder" and does not slow time (architecture section 5.1), and "Server time is
  never slowed" (section 9.7).
- **The limit, and what wakes the frame.** The limit is an instant the pacer already has,
  the next tick's deadline, less a constant. No deadline between ticks is asked for and no
  display's refresh: a frame that draws as soon as its render task resolves needs the next
  tick's deadline and a timed wake, and nothing else. The frame reads no clock for it. The
  executor's timer keeps the instant, and `Sleep` reads the executor's clock where it is
  polled (`crates/task/README.md`, "Workers"). So the `now` a caller passes is that
  clock's: `Instant::now()`, read just before the call, as the root reads it. The limit is
  in the time base of that `now`, and `Sleep` compares it with the clock. A caller whose
  `now` runs behind the clock has every limit already passed, so every frame looks; one
  whose `now` runs ahead waits until that instant on the clock, which bounds nothing. What
  wakes the driving task from the wait is the render task's join slot, when the task
  resolves, or that timer. The timer is fired by a frame-critical worker when it looks for
  work, or by the keeper, the one sleeping worker that parks only until the earliest
  deadline. It is the wake the root's own sleep to the tick's deadline has, and it is
  exposed as that sleep is: a worker inside a job looks for no work, so while every
  frame-critical worker is inside one, no timer fires until one of them is done. The
  exposure is the same in kind and greater in size, and the wait adds to it twice. A limit
  falls inside the record of the frame before, where a look needed no wake at all. And a
  frame that draws in the middle of a period has its record run across the next tick's
  deadline, which a look's record reaches only by what it overruns the period. The next
  bullet is what bounds both. On a shared queue the present call's reply slot wakes step
  3's wait in the same way. One `Sleep` serves both waits of a frame. It is among the
  timers from its first pending poll until it fires, resolves or is dropped, and it takes
  the timer's lock at each poll before its deadline, where it fires, at the poll that
  resolves it and where it is dropped unfired (`Sleep::poll`); the wait polls it at each
  of its wakes. So a period whose render task is still in flight when the ticks are done
  has two timers, the frame's and then the root's, and every other period has the root's
  alone. A frame suspended in either wait when the executor shuts down is dropped there
  and then, unpolled, with its `Server`, on the thread that called the shutdown, and
  resolves nothing. Only a frame that is polled after the shutdown began hears of it, from
  the join or from the `Sleep`, and resolves `Cancelled` with `ShownKept::Nothing`
  ("Shutdown").
- **One worker stays out of the frame's job.** A timer is fired by a worker that looks for
  work, and a worker inside a job looks for none. A tick's job ends within the tick. A
  frame's job is the record: it may fork onto every frame-critical worker and outlast the
  period, and with the wait above it runs across the limit of the frame after it and,
  where that frame drew in the middle of its period, across the next deadline as well. So
  the limit bounds how long a frame waits and not when a tick starts, and the executor
  must keep a worker for that:
  - *What a record that fills the workers does.* `reviewer-concurrency` measured it on
    `lactose-task` as it is, with four frame-critical workers, in the review of D162's
    fourth draft (a debug build, load averages of 10 to 16). A limit set 3 ms into a
    fan-out that filled the four workers woke 7.07 ms late at the median where the fan-out
    was four children of 10 ms (7.36 to 7.96 ms at P99), 2.1 to 2.8 ms late where it was a
    range of 2,000 units of 20 µs (8.45 to 8.50 ms at P99), and 0.06 to 0.08 ms late where
    it was forty children of 1 ms (0.66 to 0.77 ms at P99). With three workers idle it
    woke 0.005 ms late (0.018 to 0.043 ms at P99). Paced, over 600 frames with a stand-in
    record of 17.5 ms (3 ms on one worker, a fan-out of 14 ms on four, 0.5 ms of submit),
    the wait drew 49.5 to 50.6 pictures a second and started its ticks 3.5 to 4.0 ms late
    at the median, 13.3 to 13.7 ms at P99; the look drew 30.0 and started them 1.2 ms
    late, 4.5 to 5.2 ms at P99. With the fan-out as a range the wait's ticks were as late
    at P99 and the look's 6.0 to 10.1 ms. So the look already cost ticks under such a
    record, and the wait costs more: it puts the record across deadlines the look kept
    clear. `JOIN_MARGIN` does not mend it, since a larger margin lowers that lateness only
    by what it adds, and removes it only as the look.
  - *The width.* The jobs `Executor::run_job` starts, and the children their scopes fork,
    occupy `Executor::run_job_width()` frame-critical workers at most at any moment: the
    count of them less one, and one where there is one. `lactose-task` is asked for it
    with `run_job` ("What D162 asks of other crates", *The width*), as a count beside the
    run permit: `RECORD_RESERVATION` leaves the record a worker while the physics step
    blocks, and the width leaves the ticks and the timers a worker while the record runs.
    With two frame-critical workers or more, one of them is at every moment inside no such
    job. It takes graph jobs and tasks as today, fires the due timers where it looks for
    work and is the keeper while it sleeps; the root a timer wakes is polled there, and
    the tick's jobs start there. A timed wake is then late by the keeper's wake (D144,
    D156), or by what is left of a job or a poll that is not the frame's job's: a tick's
    or a pass's own job, which the root awaits in any case, or a render task's poll that
    calls `submit`.
  - *What it costs.* The record's throughput. A fan-out that would fill every
    frame-critical worker takes W/(W − 1) as long on W of them: four thirds at four, eight
    sevenths at eight, and at two it runs on one. The stand-in above, whose fan-out is 56
    ms of work, goes from 17.5 ms to 22.2 ms where the fan-out is cut for three workers (3
    ms, 18.7 ms and 0.5 ms), and to 31.5 ms where it stays four children of 14 ms, three
    at once and the fourth after them. That is with the job's own worker running its
    scope's children itself, under the place it holds, which the ask requires ("What D162
    asks of other crates", *The width*). An opener that parked beside them would leave the
    fan-out W − 2 workers: the stand-in's 56 ms would take 28 ms on four and the record
    31.5 ms where it is 22.2 ms, and on two the record would never end. A frame that waits
    draws one picture a record at most: 45 a second at 22.2 ms and 32 at 31.5 ms, where
    the stand-in with no width drew 49.5 to 50.6 with its ticks late as above.
    `reviewer-concurrency` ran such a record in the review of D162's fifth draft, on
    `lactose-task` as it is, cut by hand so that the opener ran one share itself and one
    worker stayed out, with 14 ms of fan-out for each worker. On four workers the record
    took 21.73 ms and the frame drew 43.6 pictures a second; uncut, 31.02 ms and 30.0; on
    three workers 24.06 ms and 39.9; on two 31.01 ms and 30.0. Its ticks started 0.001 to
    0.004 ms late at the median, and 0.013 to 1.3 ms at P99, a tail that a control with
    three workers idle and three cores spinning showed as well. With every worker in the
    record the same stand-in drew 54.7 to 55.0 and started its ticks 5.4 to 5.8 ms late at
    the median, 13.6 to 13.9 ms at P99. And a limit set 3 ms into the fan-out woke 0.001
    to 0.006 ms late at the median and at P90 with a worker kept out, on two, three and
    four workers, against 7.03 ms with none. A record that leaves a worker idle of itself
    pays nothing: in the same review a stand-in whose record ran on one worker drew 54.7
    to 54.8 pictures a second with its ticks 0.013 ms late at the median, and 2.6 to 4.9
    ms at P99 where the look read 1.0 to 2.9 ms in the same sitting. And a record that
    still fits the period on one worker fewer loses no picture. So the binary makes its
    graph with `GraphDesc::jobs` no greater than the width ("The render side", *The
    frame's job*).
  - *One frame-critical worker.* The width is one and no worker is free, so nothing keeps
    the limit. In `reviewer-concurrency`'s runs on one worker the limit won none of 100
    waits, and the wait was a join: 301 of 600 frames drew past their limit and their
    passes overran the next deadline 278 times, by up to 15.9 ms, where a look's overran
    it 26 times, by 0.79 ms at most. Both drew 54.3 pictures a second. So where
    `Executor::frame_worker_count()` is one, step 2 is the look: the frame polls the
    render task once when its ticks are done, and is busy if the task has not resolved.
    Step 3's wait stands there, since no job of the frame's runs during it and the one
    worker keeps the timer. Under either form a tick whose deadline falls inside the
    record's job waits for the job, 9.3 to 10.4 ms at the median in those runs and 17.4 ms
    at P99: one worker cannot run a record and start a tick at once. The pacing this file
    states is for two frame-critical workers or more. The frame's invariants hold at one
    as at any count, since none of them depends on a time.
  - *What is not measured.* The width's mechanism: nothing implements it, so what a queue
    of the pool's and a count at every take cost is unmeasured, and the lane that makes it
    records the lateness of a timed wake inside a fan-out that fills the width ("What D162
    asks of other crates"). Its effect is measured on the stand-in alone, by a record cut
    by hand (*What it costs*), in debug builds, on a machine that ran a GPU suite beside
    it. And the record: the stand-in is not the renderer's. Milestone 2's scene is seven
    rows and no run has timed its recording jobs, so whether a real record has the
    stand-in's shape, a fan-out that fills the workers for most of a period, is not known.
    `frame-pace` reads both ("Pacing").
- **The margin.** `JOIN_MARGIN` is the time the frame may still need between its limit and
  the next tick's deadline, and it has two parts. After a wake at the limit the frame does
  nothing more: it resolves, and the root sleeps for what is left. But the task is polled
  first at each wake, so a wake that comes late and finds the task resolved is followed by
  the frame's passes. The wake may be late by what D144 allows a timed wake on Windows, 1
  ms, where the laptop measured 503 to 863 µs at P99; on macOS D156 allows 50 µs. That is
  the keeper's wake, with a worker idle to keep it, which the width gives; the margin does
  not cover a wake kept behind jobs. The passes are held to 1 ms for 50,000 dirty rows by
  criterion 4 of the milestone 2 plan. The two sum to 2 ms, which is also the margin
  `reviewer-gpu`'s probe ran. What the margin costs is the pictures of the records that
  end inside it: such a frame is busy, and the picture is drawn a period later. A job that
  asks `open` after a wait is not counted in the margin. It follows a wait only where a
  torn frame was taken back, or a present call returned, near the limit, and the next tick
  may then start late by the job's time, as after any overrun ("Pacing"). The margin is a
  constant, as `RECORD_RESERVATION` is. `frame-pace` reads the lateness of each frame's
  first tick by what the frame before it did and beside the record's greatest width, and a
  follow-up commit changes the constant and nothing else if the file shows the margin
  wrong; a lateness beside a record that was on every frame-critical worker at once does
  not show that ("Pacing"). It does not scale with the world's time scale: at a scale
  where the tick period is shorter than the margin, every frame's limit has passed, and
  every frame looks.
- **The plain look is the variant weighed.** D162's third draft had step 2 poll the render
  task once, after the ticks, and wait for nothing. It needs no timed wake and no margin.
  Its record starts at a deadline and reaches the next only by what it overruns the
  period, so a tick is late for it by less than for the wait, and not by nothing, where
  the record's jobs fill the workers (the bullet above). But it draws only at a tick's
  deadline, so a record that runs a little over the period costs every second picture on
  either queue layout, 30.0 a second in the runs above where the wait shows 48.4 to 56.8.
  It is not taken. It remains as what a frame does once its limit has passed, and as what
  every frame does on an executor of one frame-critical worker. A larger margin moves
  every frame toward it, which is the answer if `frame-pace` shows that the keeper's wake
  costs ticks on some machine. A join that waited with no limit was the second draft's and
  is withdrawn (D162).
- `Shown::step(executor, frame, time, window)` is the step-driven form, for the
  fixed-frame mode of decision 5.1, a recorded test and a replayed log: the join of a
  frame in flight, if any; `Server::step` with `frame`; steps 3 to 5 at `time` and
  `window`; then the join of the render task it started, before it resolves. Nothing of a
  step's frame overlaps the next step. It awaits with no limit wherever the paced form
  awaits up to its own: the task in flight at its start, the present call before a job
  that asks `open` on a shared queue, and the task it started. So a step is never busy,
  and `Rendered::Busy` is the paced form's alone. It asks the executor for no timer. On a
  shared queue a step's render task holds its submit as a paced frame's does, and a held
  frame is dropped: where a present call outlasts a step, the next step waits for the call
  and its frame is not shown, and the one after it is. A step's frame is shed as a paced
  frame's is, by the same decision. The gathered frame is taken and dropped, as the
  headless binary drops it. The graph runs and the jobs a step starts are in a fixed order
  (the step's runs; the job that asks `open`, where no region is known open; the passes'
  runs; the frame's job), so a program that gets the same answers from its render side
  starts the same runs in the same order, which is what a replayed log follows,
  `Executor::run_job` being recorded as a run of one node (`crates/task/README.md`,
  "Chaos"; `Workers::replay`; "What D162 asks of other crates"). An await of a present
  call starts no run and moves none. The paced form interleaves a render task with the
  next ticks by wall time and is not replayable, as `Headless::run` is not.
- The frame's time. Neither form reads a clock. `FrameTime::now` is `frame`'s `now`.
  `FrameTime::fraction` is `1 − (next_deadline − now) / period`, clamped to `[0, 1]`, with
  `next_deadline` the pacer's after the frame's poll and `period` the tick period at the
  world's time scale; it is one while the world is paused. So it is zero at the newest
  tick's deadline and one a period later, and a frame that is behind draws at one. The
  step form takes the caller's `FrameTime` as it is and reads no pacer. The fraction is of
  one tick period, and it is the weight of the pair's newer state over the whole pair,
  whatever the pair's two ticks are: `lactose-renderer` draws `p + (c - p) * fraction`,
  `lactose-presentation` interpolates by the same weight, and nothing rescales it. So
  after a frame that waited or caught up, the pair spans several ticks and the picture
  covers them in one period. A frame that waited in step 2 draws at the same `FrameTime`
  as one that did not. The wait is not added, since the frame has no clock to read it
  from, so such a picture's world is older than its fraction says by the wait, which is a
  period less the margin at most. Its camera is not: the latch is taken at the submit. A
  frame given a `now` of its own between two ticks would carry the wait in its fraction
  ("Not in this crate yet").
- `Shown::flush` joins the frame in flight, awaiting its render task, and resolves with
  what it did; a present call that frame queued may still be in flight. `Shown::stats` is
  the counters since the build.

**The frame's three states** (architecture section 5.3; `crates/renderer/README.md`,
"Regions"; `docs/verification.md`, the row on a reader that stops acquiring)

- A frame *draws* when the window has an area and a region is open to extract's writers.
  It is *hidden* when the window has none (`window` is `None` or has a zero dimension), or
  when it is starved (below). Otherwise it *waits*, for a region. And a frame of any
  window waits where the frame before it is still on the render side at the frame's
  limit: it is *busy* (below).
- Whether a region is open is what the render side last said: `Submitted::region` of the
  last frame that drew, else the answer of `RenderSide::open`. A frame whose window has an
  area calls `open`, in a job of its own (`Executor::run_job`), when the last answer was
  not `Ready`: in the first frame, after a frame that was torn, and after each `Wait`. `open`
  never waits, and nothing of this crate waits for a region's point: the frame asks again
  at its next call. The point is in `Rendered::Waited` for a caller that may wait off the
  workers, as the fixed-frame mode's driver thread does for each frame's own point.
- A frame that draws runs steps 4 and 5 in full.
- A frame that waits runs its ticks and nothing else: no pass, no gather, no publication,
  no acquire, no render task. `ShownOutput::deferred` is `Some(Rendered::Waited(point))`,
  or `Some(Rendered::Busy)` for a busy frame, and `world.gathered` is empty. The world's
  presentation events stay in its queue, and the structural log keeps what the passes have
  not read. Waiting, and not hiding, is the answer to a device that is behind: a frame
  that hid would detach the sink, and the frame that drew again would need a full pass,
  every instance written again and a `cut` in the snapshot
  (`crates/present-api/README.md`, "The triple buffer").
- A frame is *busy* when the render task in flight has not resolved by the frame's limit
  (step 2), or when, on a shared queue, step 3 must ask `open` and a present call is still
  in flight at the limit ("The targets and the present thread"). It waits as a frame with
  no region does and reports `Rendered::Busy`, and `ShownStats::busy` counts it; `joined`
  is `None` where the task was unresolved, and a later frame reports that task's frame.
  This is the frame's half of what keeps the render side from slowing a world's time
  (architecture sections 5.1 and 9.7): the frame waits for a record that outlasts the
  period, or for a submit held for a present call, no later than its limit, and what they
  cost is the pictures of the frames that meet their limit meanwhile. The other half is
  the executor's, a worker left to start the tick while the record runs ("The shown
  frame", *One worker stays out of the frame's job*). No invariant of the frame moves. A
  busy frame does only what a waiting frame already did, and the wait before it changes
  when a frame decides, never what it may decide:
  - No pass runs while a method of the render side is in flight. The wait ends in one of
    two ways and there is no third. Where the task resolved, the frame took it back before
    its passes, as a look did. Where the limit came first, the task stays in flight,
    untouched, and the frame runs no pass.
  - Publications and acquires alternate. A busy frame publishes nothing and acquires
    nothing, and the task in flight acquires once, for its own frame's publication. A
    frame that draws after a wait publishes once, after the task it waited for has
    acquired.
  - The structural log and the events are read within `log_retention` ticks. One count, of
    the ticks since the last passes, bounds a wait for either reason (below). The wait of
    step 2 falls inside one frame, after that frame's ticks, and no tick runs during it.
    So the count a frame decides on is what it was when its ticks ended, the bound is
    still 116 ticks, and 116 and the cap of 4 still sum to `log_retention`.
  - Nothing hashed depends on a deferral, or on the wait. A pass run later in a frame, or
    some frames later, moves no hash, and the ticks a frame runs depend on `now` and the
    frame callback alone, both fixed before the wait begins ("Determinism of a shown
    world").
- A frame defers its passes, for a region or for the frame before it, only while the world
  has run at most `WorldConfig::log_retention − CATCH_UP_CAP` ticks since its last passes:
  116 at the defaults, which is 1.9 s at real time. The frame after such a one has then
  run at most `log_retention`, which is what a step keeps of the structural log
  (`crates/sim/README.md`, "Runs", step 3), so no consumer that reads the log once a pass
  finds its cursor stale because a frame waited. Past that the frame defers for nothing.
  It awaits the render task in flight with no limit, as `Shown::step` does, and on a
  shared queue the present call before it asks `open`: the one place where the frame
  itself holds a tick for the render side, and the frame after it is late as after any
  overrun ("Pacing"). And where no region is open it is *starved*: it is hidden, and so is
  every frame after it until `open` answers `Ready`, each of them with a window asking
  first. A frame with no window asks nothing, and leaves the starvation as it found it.
- A starved frame is hidden whatever `open` answers, an error the policy logs included: it
  runs its passes with the sink detached and its job with no `draw`, as a hidden frame
  does, and never defers for a region. It reports `Rendered::Hidden`, with
  `ShownOutput::deferred` `None`; where its `open` failed it is counted in
  `ShownStats::torn` as well as in `hidden`. A frame after a starved one may still be busy
  (below), before it asks: it defers within the bound as any frame does, and the frame
  after it is starved still. So an `open` that keeps failing cannot hold the passes: the world's events and
  its structural log are read within `log_retention` ticks whatever the render side says.
- A frame that is hidden runs its ticks; then step 4 with the sink detached
  (`ExtractState::set_sink(None)`, at the first such frame); then step 5 with no `draw`,
  no `submit` and no present call. The snapshot is written and published, the events are
  delivered, and the presentation schedule runs on real time (architecture section 11),
  every frame. No region is written, so none fills while the window is away: of the two
  answers `crates/renderer/README.md` leaves a frame with nothing to draw into, this is
  neither. The frame does not prepare and its writers do not run. The first frame that
  draws again installs a new sink first, so its pass is full.
- The reader acquires in every frame that published and in no other, so publications and
  acquires alternate strictly, in all three states. An acquire therefore never falls inside
  a pass's span and no pair is a window pair (`crates/present-api/README.md`, "The triple
  buffer"): the triple buffer stands, and no fourth buffer is asked for. And no backlog of
  event batches forms behind a reader that stopped. A hidden window acquires and delivers.
  A waiting frame publishes nothing, and its events wait in the world, those of
  `log_retention` ticks at most, for the publication that follows. A process stopped in a
  debugger publishes nothing either. Every event is delivered, in the frame that publishes
  it, and none is dropped or capped.

**The render side** (the milestone 2 plan, decision 5.11; D64;
`crates/render-graph/README.md`, "What each consumer needs";
`crates/renderer/README.md`, "What `frame-design` must still decide")

- `RenderSide` and `PresentSide` are declared here, in `lactose-app`, and name types of
  `lactose-rhi-api`, `lactose-present-api`, `lactose-ecs` and `lactose-task` alone. The
  binary implements both over crates this crate may not name and hands them over as `dyn`
  objects. That is how decision 5.11's "through `-api` traits" is read: traits over `-api`
  types. They are in neither `-api` crate because each trait names both crates' types (a
  `PresentFrame` and an `InstanceSink` beside a `TimelinePoint`, an `Extent` and an
  `ImageHandle`). An edge from `lactose-present-api` to `lactose-rhi-api` would put the
  device's interface under every boundary crate that names `lactose-present-api`; the
  other edge would put the ECS and the simulation under every device backend. One caller
  and one implementor do not earn a third crate.
- A method of `RenderSide` is never called while another is, nor while a pass of the world
  runs: the sink it gave and the object never run at once. The object has one owner at a
  time: the task that drives the frame between frames, the render task from its spawn to
  its join, and a job for the span of the closure the object was moved into. `Send` is all
  the trait asks, since the object is moved and never shared: an implementor may hold a
  `Cell` and needs no lock (`tests/shown.rs`, section 6, implements it for such a type).
- **The frame's job.** `open`, `present` and `draw` take a `JobContext`, since the graph's
  `record` and the presentation schedule fork from one, and the task that calls them is in
  no job. The frame gets one from `Executor::run_job(job)`, which `lactose-task` is asked
  for ("What D162 asks of other crates"): the closure runs once, as one job on a
  frame-critical worker, with that job's `JobContext`, and the future resolves to what it
  returned. The task moves the render side, the snapshot's reading half and what it asks
  into the closure, and takes them back, with the answers, in the closure's value. So the
  frame holds the render side and a `JobContext` together with no lock, no `Sync` bound,
  no world and no system: nothing a world registers is declared for the frame, in this
  crate or in any other (D152; the milestone 2 plan, decision 5.18). The job is taken by a
  worker that holds a run permit, as a graph's job is, so while the physics step blocks it
  runs on the workers `RECORD_RESERVATION` leaves awake, and what it forks is its own
  scope's. The job and what it forks occupy `Executor::run_job_width()` frame-critical
  workers at most, one fewer than there are, so that a worker is left for the timers and
  the ticks ("The shown frame", *One worker stays out of the frame's job*). An object over
  `lactose-render-graph` is therefore made with `GraphDesc::jobs` no greater than that
  width: recording jobs beyond it run after the first ones and not beside them. A paced
  frame starts two such jobs at most: the one that asks `open`, started by the task that
  drives the frame, and the frame's job, started by the render task. `submit` takes no
  context and is called from the render task's own poll. `lactose-presentation` is given
  no system that runs on a world, so it joins no carrier list: its schedule is called by
  the binary's object inside the frame's job. Until the primitive exists,
  `tests/shown.rs`, section 6, runs this shape over a stand-in built on a graph of one
  node, which `frame-impl` deletes.
- What each method owes, beside its doc comment, written for an object over
  `lactose-renderer` and `lactose-render-graph`:
  - `open` answers `Ready` or `Wait` and nothing else. It meets `Opened::Unsubmitted`
    itself, with the empty submit the renderer's "Regions" names (a declaration with no
    pass, compiled, recorded and submitted, then `Renderer::submitted` with its point), and
    answers what `Renderer::open` says after it.
  - `sink` gives a sink for one world's passes. A pass names its world's kind.
  - `present` is the presentation schedule on the acquired pair (decision 5.5):
    interpolation, the camera rig, the remote sample, the delivery of the frame's events.
    It writes no region and reaches no device queue, since a hidden frame calls it too:
    the remote sample's rows wait in the object and are uploaded in `draw`, where the
    object lends the renderer to `RemoteWriter`.
  - `draw` is the remote batch, `Renderer::prepare`, the declaration into the target's
    image at the frame's extent, with the import's `ready` the point `Draw::ready` gives,
    then `RenderGraph::compile` and `record`. It returns the frame's counts by kind. It
    makes the target's image where the index has none or has one of another extent. It
    makes no submit.
  - `submit` is `Renderer::latch`, `RenderGraph::submit` and `Renderer::submitted`, then
    `Renderer::open` for the next frame, which never waits. It and `open`'s empty submit
    are the only calls of the object that reach a device queue, which is what the frame
    orders against a present where the roles share one ("The targets and the present
    thread").
  - `present_queue` is `Capabilities::queues.present` of the device the object submits
    to, asked once, at the build. The frame names no device and cannot check the answer:
    an object that answers `Own` over a device whose roles share a queue puts its own
    submit behind a present, on a worker.
  - After an error from `draw` or `submit` the object has ended the frame as
    `Renderer::torn` and the graph's torn frame do, before it returns.
- The frame's values (`crates/renderer/README.md`, "What `frame-design` must still
  decide"). This crate decides the target's index, the frame's one extent, which is the
  window's when the frame's call began, the time and the fraction. The binary's object
  decides the rest and keeps it: the target's format, the projection, the boom, the mesh,
  and in the fixed-frame mode the sample its `LatestSample` holds, which the binary
  publishes before each step.
- A `dyn` call is made a constant number of times a frame: `open`, `present`, `draw`,
  `submit` and one present call at most, beside the sink's one call a chunk
  (`crates/present-api/README.md`). Nothing criterion 4 reads crosses the boundary for
  each row (decision 5.11).

**The targets and the present thread** (the milestone 2 plan, decision 5.6;
`crates/rhi-api/README.md`, "The present thread", "The swapchain" and "States";
`crates/platform/README.md`, "The present thread and its pump")

- A frame draws into one of exactly `TARGETS` offscreen targets, two
  (`OFFSCREEN_TARGET_IMAGES_MIN`). A target is an index. Its image is the render side's,
  made at the frame's extent in the first `draw` that names the index, and made again when
  `Draw::extent` is not its image's. The image replaced is kept until `Draw::ready` and
  the point of the frame that last drew it are both reached (`Device::timeline_value`, read
  in a later `draw`) and the device takes its destroy. The device refuses one while a heap
  slot holds the image (`pending`; `crates/rhi-api/README.md`, "Handles and lifetimes"),
  and the present side's slot lets go of an image at the first call that names another for
  the same index, and at `close`. Until then the slot keeps the last target's image from
  being destroyed and does nothing else: no command names the image.
- The present side writes a slot only behind a wait for its own last `read`. A slot is
  written only once no pending pass declares it (`crates/rhi-api/README.md`, "The heap and
  the sampler table"). The pass that last declared a target's slot is in the last submit
  that named the target, and the last `read` this side reported covers it, since its
  submits signal one timeline in order. So before it puts another image in a slot it
  waits for that point, within its bound, and reports `read: None` if the point is not
  reached, as for any call that could not present. The resize's wait is for the same
  point, but a new image can arrive with no resize before it: the extent went from E1 to
  E2 and back, and the frame at E2 was dropped or torn, so the call carries the extent the
  present side last asked for and an image it has not seen. `lactose-app-client`'s
  `tests/present.rs` shows that case on `lactose-rhi-null`, every present's read kept
  pending, where a slot written with no wait is refused (`uuwp-used`).
- The present thread reads a finished target in one call, and between calls no command of
  its own names one. That is the frame's answer to `crates/rhi-api/README.md`'s "which
  image the present thread holds between its presents": none in a command, and in its
  heap slot the last target's, as above. `PresentSide::present` names
  `finished.image` in one submit, which waits on the device for `finished.point` and
  signals a point of the present side's own timeline, `PresentReport::read`. The frame
  takes the target back by that point and by nothing else: a call's return frees nothing.
- The protocol's state is `Side`'s: `call`, the one present call in flight and the target
  it names; and `read[target]`, the `read` of the last call that named the target and
  reported one. One task owns it at a time. Nothing is shared with the present thread but
  the call and its reply.
- A frame draws into the target the last queued call did not name, and into target zero
  before any call, with `Draw::ready` that target's `read`. No call in flight names that
  target, so its last read is known when the frame begins and no present reads what the
  frame writes. Every submit of the frame that uses the image waits for `ready`: the render
  side imports it from `Undefined` with that point as the import's `ready`
  (`crates/render-graph/README.md`, "Imports").
- **Where the present role has a queue of its own** (`RenderSide::present_queue` is
  `QueuePath::Own`), the render task looks once at the call in flight, after the frame's
  submit. If it has returned, or none was made, its report is kept (its `read` where it
  gave one, `shown` counted, and `waiting`) and, unless the frame is shed (below), one
  call is queued for the target just finished, `Finished { target, image, extent, point }`
  with the image and the point `submit` returned; `Rendered::Drew::queued` is `true`. If
  it has not returned, nothing is queued and `queued` is `false`: that frame is never
  shown and the next frame draws into the same target. The frame's submit waits for no
  present, since the two queues are apart.
- **Where the present role shares the graphics queue** (`QueuePath::Shared`), a present's
  driver call holds the queue's lock (D158), and no frame-critical worker may wait behind
  one (architecture section 5.1; D153). So no method of the render side that reaches a
  queue is called while a present call is in flight. Before `RenderSide::submit` the
  render task awaits the call in flight, if any, and takes its report: that is the *hold*.
  The await is of the call's future: no worker waits and no run permit is held. Before a
  job that asks `open`, which may make the empty submit, the task that drives the frame
  awaits the call as well, up to the frame's limit ("The shown frame", step 3): it takes
  the report of a call that has returned, and where one is still in flight at the limit,
  the frame is busy and starts no job ("The frame's three states"); it awaits the call
  with no limit only past the bound on deferring, and in `Shown::step`. The present thread
  reaches the queue only inside a call, and a call is queued only after a frame's submit,
  or by `stop`, so when the render side takes the queue's lock no present holds it. After
  the submit comes the decision a queue of its own makes, made here after the hold. A
  frame whose submit was not held queues one call for the target just finished, unless it
  is shed (below), and `Rendered::Drew::queued` is `true`. A frame whose submit was held
  (`Rendered::Drew::held`: the call was still in flight when the frame's job returned)
  queues nothing, whatever the awaited call reported: `queued` is `false`, the frame is
  never shown, and the next frame draws into the same target ("Pacing" says why). The hold
  is for the whole of that call, its wait for a swapchain image included, and not for the
  driver's present alone. An error the awaited call reports is decided before the submit,
  and the submit is made whatever the response: on a lost device `submit` returns at once,
  and the frame's `Stop` reaches the caller when the frame is taken back.
- **Step 3 waits to the same limit as step 2, and is not left a look.** Where the roles
  share a queue, the frame before is on the render side until its present call has
  returned, and one rule for both waits is one thing to hold: a frame waits for the frame
  before until its limit, and is busy past it. A look there would be busy more often than
  it was in D162's third draft, since step 2's wait takes a task back later in its period
  than a look at the deadline did, and the call that task queued is younger when step 3
  meets it. And the frames it bites are already short of pictures: `open` is asked in the
  first frame, after a torn frame and after a `Wait`, and a `Wait` comes when the device
  is behind. In `reviewer-gpu`'s runs with the GPU saturated, 23% to 36% of the frames
  whose task had resolved had a present call in flight; under a drift of 0.1%, 8%; at the
  display's own rate, 0 or 1 of 600. The wait asks for no second timer, the limit's
  `Sleep` serving both. What follows it is a job, whose time the margin does not count
  ("The shown frame", *The margin*), so the tick after such a frame may start late by the
  job. No probe has run step 3 with a wait: the reasons above are reasoning,
  `frame-impl`'s null test of the shared queue holds the order ("Proof for the shown
  frame"), and `frame-pace` reads the lateness after such frames.
- **A frame is shed where the present side's count rises to `SHED_DEPTH`** ("Pacing", *The
  shedding rule*, says why, and what it costs). Each report carries
  `PresentReport::waiting`: how many of the presents made before that call were, as the
  call began, finished on the device and not yet displayed, or `None` where the swapchain
  reports no display time. `Side` keeps three things of the reports: whether the last one
  read below `SHED_DEPTH`; whether the one taken since the last decision *rose* to it,
  reading `SHED_DEPTH` or more where the one before it read below; and how many of the
  reports after the last frame that queued no present are still to be passed over. At the
  decision, a frame that would queue a call, with no earlier call in flight on a queue of
  its own and not held on a shared one, queues none where the report rose. `SHED_DEPTH` is
  three. The frame is submitted and dropped as a held frame is: the next frame draws into
  the same target, `Rendered::Drew::shed` is `true`, `queued` is `false` and
  `ShownStats::shed` counts it. A report is read by the first decision after its call
  returned and by no other, so a rise sheds one frame. A shed frame queued no present, so
  the calls after it count one present fewer until its gap has left what they count: for
  as many calls as the count's level, which is `SHED_DEPTH` calls where the level sits at
  the depth. Those reports are passed over: the next `SHED_DEPTH` reports that carry a
  count change neither what `Side` keeps of the last one nor whether one rose, so a shed
  frame's own gap is never read as the count falling, and the rule is not armed again by
  its own shed. Where the level is above the depth the gap outlasts them, and the calls
  left read at the depth or above and change nothing. After them the rule reads as before:
  a count that stays at the depth sheds no more until one has read below it and a later
  one has risen. Every other frame that queues no present leaves the same gap, and one
  rule serves them all: a frame dropped for a call still in flight, held or not queued at
  its submit, and a frame that drew nothing, having waited for a region or been busy,
  hidden or torn. The count does not depend on why a present is missing. What the rule
  needs of each is which calls were queued before the gap. A call whose return is still to
  be taken when a frame queues none is one: its count was taken before the gap. So that
  call's report sheds nothing, being read as the report before the next and never as a
  rise, and it is passed over only where an earlier pass-over is still counting. Once that
  call's return is taken, whatever it brought, the pass-over is set as a shed sets it: the
  next `SHED_DEPTH` reports that carry a count, which are those of the calls queued after
  the gap, are passed over. Where no call's return is still to be taken, the pass-over is
  set at that frame. So a dropped frame sets it at the return of the call it was dropped
  for, and a frame busy at step 3 at the return of the call it waited behind. A frame that
  waited for a region, a hidden frame and a torn one set it at once, or with a call still
  out at that call's return, which the next decision takes on a queue of its own, and the
  next hold or step 3's wait on a shared one. A frame busy at step 2 cannot reach `Side`,
  which the render task in flight owns. That task reads the report it takes as any other,
  and it makes its decision at its end, which had not come at the busy frame's limit, so a
  call it queues is queued a frame late and after the gap. `Shown` keeps that such a frame
  passed, and where the task is taken back the pass-over is set there, the report of the
  call that task queued being the first passed over; unless that task's own frame queued
  none behind a call still out, where the rule above has the gap already. A pass-over is
  set and never added to, so a run of such frames, as a hidden window's, passes over the
  `SHED_DEPTH` reports after its last. Where such frames keep coming within `SHED_DEPTH`
  calls of one another, as where every other frame is busy behind a record longer than its
  period, every report is passed over and the rule is off. Each of those frames left a
  present out as a shed would have, so the rule owes nothing there; that is reasoning, and
  no run's. And a rise is answered by the first frame after it that queues no present,
  whatever the reason: a frame that drew nothing clears it as a shed does, so a rise that
  step 3's wait took in a frame which then drew nothing sheds no later frame. A report
  whose `waiting` is `None` changes nothing and is not among the reports passed over, and
  a call that failed brings none; so where the swapchain reports no display time no frame
  is shed, and the drop above is the whole rule.
- So at most one present call is in flight and at most one is queued a frame (architecture
  section 3; D159), and the lane never grows. On either layout that is back-pressure and
  not pacing: a present call that outlasts a frame costs pictures. On a shared queue it
  also holds one render task, and with it the passes of the frames that begin meanwhile,
  and no tick within the bound on deferring.
- **The present thread never acquires a release it skipped.** A frame's submit releases
  its target toward the present role whether or not a call will be queued for it. The
  release is skipped when no call was queued, or when the call returned having made no
  submit (`read: None`). No later call names that frame: a call names the `Finished` it was
  given; a later call for the same index is queued only after a later frame's submit, which
  released the image afresh; and a call that made no submit leaves nothing recorded
  (`PresentSide::present`). The frame's next re-take of the target from `Undefined` ends
  the skipped release (`crates/render-graph/README.md`, "What each consumer needs"; D160,
  item 7 (c)).
- A call that could not present is no error. No swapchain image within `acquire`'s bound,
  a stale swapchain, a resize or a present refused as pending: the call reports `read:
  None` and the next call tries again. `Presented::Stale` is a submit that was taken:
  `read: Some`, `shown: false`. The present side resizes at the start of a call, when the
  swapchain said it was stale or `finished.extent` is not the extent it last asked for,
  after a wait, within a bound of its own, for the points its presents signalled
  (`crates/rhi-api/README.md`, "The swapchain"). It does not compare the swapchain's own
  extent, which is only about the one asked for. At a surface with no area the swapchain
  stays stale and the call reports `read: None`; the frame is hidden by then, or by its
  next call.
- An error of a call, other than `DeviceLost`, tells the frame that no submit named the
  image, and the frame keeps the target's older `read` (`PresentSide::present`). A backend
  owes the mapping that keeps this true: on Vulkan a failure of the driver's present after
  its submit was taken, a lost surface or an out of memory, is `DeviceLost` or a taken
  `Presented::Stale`, never another error. It is `rhi-vulkan`'s and `swapchain`'s to hold.
- Presents in flight on the device are bounded by the swapchain's images: a call presents
  only an image `acquire` gave it, `acquire` gives none while every image is in flight, and
  one call runs at a time. Frames in flight on the device are bounded by the render side's
  regions, through `Region::Wait` (`crates/renderer/README.md`, "Regions").
- Every wait the protocol puts on the device is for a point that a submit already taken
  will signal. A frame's submits wait for a `read`, which a call reports only once its
  submit was taken; a present's submit waits for a frame's point, which `submit` returns
  only for a frame it submitted. So no submit waits on a signal the host owes, nothing
  here meets the watchdog on an unmet host wait (architecture section 5.3), and at shutdown
  this crate owes no host signal (`crates/platform/README.md`, "Shutdown", step 2). A torn
  frame's point is the graph's to signal, with its next submit or at its drop
  (`crates/render-graph/README.md`, "Errors and drops").
- When the present thread is slower than the frame, a finished target is dropped, not
  shown late, on either layout. The decision is made once a frame: at the frame's submit
  on a queue of its own, and after the hold on a shared one. Where the display takes
  images at least as fast as frames finish, a call has returned by the next submit, and
  every frame is queued with no hold. Where it does not, frames are dropped, every second
  one or more where a call outlasts a frame; on a shared queue each dropped frame was held
  first, and the frames that met their limit during its hold were busy. That is a present
  call the frame was too fast for. An image that waits in the swapchain behind another
  blocks no call and is shown late all the same, by a refresh for each image ahead of it;
  the drop does not reach those, and the shedding rule bounds them where the swapchain
  reports display times ("Pacing", *The drop* and *The shedding rule*).
  `ShownStats::drawn`, `queued`, `held`, `shed`, `busy` and `shown` say what happened, and
  `frame-pace` records them ("Pacing").

**Threads, and what each owns** (architecture sections 3 and 5.1;
`crates/platform/README.md`, "A client binary, by thread")

| Thread | What it runs of the shown frame | What it owns |
|---|---|---|
| The task that drives the frame: the timer root, on whichever frame-critical worker polls it, or a step-driven run's driver thread through `Executor::block_on` | Steps 1 to 4 and 6: it awaits the world's runs, awaits the render task up to the frame's limit and takes it back once it has resolved, starts the job that asks `open` (only with no present call in flight, where the roles share a queue, a call it awaits up to the same limit), changes the sink, publishes and spawns | `Shown`: the `Server`, and between frames the render side and the protocol's state |
| Frame-critical workers | The jobs of the ticks and of the passes; the job that asks `open` and the frame's job, and what `open`, `present` and `draw` fork from their contexts, the graph's recording jobs among them, on all of the workers but one at any moment (`Executor::run_job_width`); the render task's own polls, which call `submit` and touch the lane. No worker waits for a present: a poll that finds a call in flight on a shared queue returns `Pending` | Nothing between jobs. The render task owns the render side and the protocol's state from its spawn to its join, and a job owns what was moved into its closure until it returns |
| The present thread | `PresentSide::present` and `close`, one call at a time, through the lane's pump | The `Box<dyn PresentSide>`: the swapchain, its encoder, its timeline, its heap slots |
| The solver pool's threads | The physics step, while all but `RECORD_RESERVATION` of the other frame-critical workers are parked | The backend's own |
| A thread of the binary's, made through `Executor::platform` | The drop of `Stopped::render` | That object, from `stop` on |
| The main thread | Nothing of the frame: the window's pump. The binary reads the window's extent and its close through `lactose_platform::WindowReports` | The window |

State that more than one of them touches, and the rule for each:

- The world's `Simulation`: one owner, the driving task; every run takes it by value.
- The snapshot channel: a pass's job writes the writer's buffer, the driving task
  publishes, the frame's job acquires. Its lock is D157's, taken once by the pass, once by
  `publish` and once by `acquire`, in that order in every frame, so here it is never
  contended.
- The renderer's open region: written by the passes' jobs through the sink, sealed and
  read by the render side's methods. Never at once: a pass runs only after the last render
  task was taken back and before the next is spawned.
- The render side and the protocol's state: moved between the driving task, the render
  task and the one job either is running, never shared. No lock and no atomic of this
  crate's: a move rides the task's join slot or the job's completion slot, which are
  `lactose-task`'s (below).
- The graphics queue, where the present role shares it: reached by the render side's
  `open` and `submit` and by the present side's `present` and `close`. Never at once, by
  order: a call is queued only after a frame's submit, and `open` and `submit` are called
  only with no call in flight. The queue's lock is the backend's (D158), and between
  those four it is then never contended.
- A target's image: a `Copy` handle on both sides. Whose turn it is to use it is the
  protocol's, by the two points of "The targets and the present thread".
- The device, an `Arc<dyn Device>` of the binary's: used by the render side's methods, by
  the present side on the present thread and by a step-driven run's driver thread
  (`wait_timeline`). Its synchronisation is the backend's (D158).
- The present call: the lane's queue and the call's reply slot (D159).

The locks a frame takes are these, and none is this crate's own.

- Permitted on the per-frame path by architecture section 3, by name: the snapshot
  channel's, three times as above; a device backend's, inside the render side's and the
  present side's methods and the sink's writes (`crates/rhi-api/README.md`, "Threads");
  and the lane's two (D159). The queue's is taken once, when a call is queued. The reply
  slot's is taken when the call's result is stored and at each poll of the call by the
  task that holds it: at each wake where a task awaits it, which the render task's hold
  and `stop` do with no limit and a frame's step 3 up to its own. A frame that is busy
  at step 3 leaves the driving task's waker in the slot, and the present thread then
  wakes that task once, when the call returns, as the join slot's does.
- `lactose-task`'s own, which section 3 neither permits nor lists. The task registry, one
  map for the whole executor that every background spawn shares, is taken at the render
  task's spawn and at its finish. The task's join slot is taken when the task completes
  and at each poll of the join: at each wake of a frame's wait, and once where a frame
  only looks. A busy frame leaves the driving task's waker in the slot, and that task is
  then woken once when the render task resolves: a root asleep on its timer is polled,
  finds its sleep pending and sleeps on. And for each job (`Executor::run_job`), as for
  each graph run of the ticks and of the passes, the run registry is taken at its start
  and its end, and the run's completion slot at its start, at its end and at each poll of
  its future. Every tick of milestone 1 already takes the last two, and the timer's lock;
  a spawn and a join each frame are new with this frame, and so is the timer's lock for a
  frame's own `Sleep`, taken at each poll of the sleep before its deadline and where it
  fires, resolves or is dropped, in a period whose render task is still in flight when its
  ticks are done.

Whether section 3 should name the executor's internal locks is a question for the
planner, which D162's merge raises: today they are neither permitted nor listed. This
crate adds no lock of its own, no atomic and no channel to the per-frame path.

**Pacing** (architecture sections 5.1, 5.3 and 11; D144, D156; `docs/verification.md`,
the row on the keeper's timed wait on Windows)

- The timer root paces the frame and nothing else does. The binary's root sleeps until
  `ShownOutput::world.next_deadline` with `Executor::sleep_until` and calls `Shown::frame`
  again, as a loop around `Server::frame` does. Neither the render side nor the present
  thread paces a tick. A frame waits for the render task in flight only until its limit, a
  margin before the next tick's deadline ("The shown frame", step 2), and the frame's job
  leaves a frame-critical worker free to wake the root and start the tick (*One worker
  stays out of the frame's job*, there). So a record that outlasts the period holds no
  tick, on an executor of two frame-critical workers or more. A present that blocks holds
  none either, since its caller holds a future and queues nothing behind it, and no frame
  waits for a display. Where the present role shares the graphics queue a present call
  still in flight holds one frame's submit, and no worker and no tick (below). The one
  exception is a frame past the bound on deferring ("The frame's three states").
- At milestone 2 a frame is therefore a tick's: one frame at each tick deadline, 60 a
  second at real time, drawn at a fraction near zero, which is the state of the tick before
  the newest. A display faster than that repeats frames.
- The surface carries a faster frame as it is. A call of `Shown::frame` between two
  deadlines owes no tick, runs an idle pass, which writes nothing where nothing was edited,
  acquires the same pair and draws it at a later fraction. What is not here is the second
  deadline, a display's refresh: `lactose-platform` reports none
  (`crates/platform/README.md`, "Not in this crate yet") and no milestone 2 row reads one.
  The 144 Hz of the plan's decision 5.3 is a cost test's timer and not the client's frame.
  "Not in this crate yet" names it.
- A frame is late when the task that drives it is late: by the keeper's wake, or by ticks,
  passes or a job that asks `open` that overrun the period. No frame waits for the render
  task past its limit while frames may defer: a record that outlasts the period, and a
  submit held for a present call, cost pictures ("The shown frame"). A record makes a
  frame late another way where it leaves no worker to wake the root: on an executor of one
  frame-critical worker, where a tick whose deadline falls inside the record's job waits
  for the job, and wherever the width asked of `lactose-task` is not held (*One worker
  stays out of the frame's job*, there). `frame-pace` reads it (below). The wait for the
  render task ends a margin before the deadline; where that wait's own wake is late by
  more than the margin leaves, or a job follows it, the next tick starts late by the
  rest, and the pacer treats it as any late frame. Past the bound on deferring a frame
  awaits the render side with no limit and is late by that wait. The pacer counts what is
  then owed and the frame runs it at the cap, as a server's does.
- **Where the present role shares the graphics queue** (`Capabilities::queues.present` is
  `QueuePath::Shared`; the row of `docs/verification.md` on which queue families present),
  a submit made while a present's driver call holds the queue's lock waits behind it
  (D158). No frame-critical worker does: the frame's submit, and `open`, are made only
  with no present call in flight. The render task awaits the call before its submit, which
  parks no worker and holds no run permit, and the driving task starts no job that asks
  `open` while one is in flight ("The targets and the present thread"). So the physics
  step stays the one sanctioned blocking wait on a worker (architecture section 5.1), and
  no frame-critical worker waits behind a present on any layout. D153 rules out "a frame
  submit waiting behind a present", and that rule applies where the device offers the
  present role a queue of its own, as D153's first sentence sets. Where the device offers
  none, D153 has the roles share the graphics queue, "a present that blocks holds its
  queue on any driver", and something of the frame gives way whichever thread submits.
  D162 chooses what: the picture of the frame whose submit was held, and the passes of the
  frames that begin meanwhile; never a frame-critical worker and, within the bound on
  deferring, never a tick. What the hold changes:
  - *The latch.* `RenderSide::submit` is called after the hold, so the sample it latches
    is the newest at the submit, as on a queue of its own. No held frame is shown, so
    every picture shown was submitted with no hold, and its world is older than its camera
    by its record alone, as on a queue of its own.
  - *The pace.* The hold delays one render task and, through the frame's limit, no tick:
    a frame that begins while a submit is held waits until its limit and is then busy
    ("The frame's three states"). A hold lasts for what is left of one present call, which
    lasts as long as the present side's bounded waits, `acquire`'s bound of about a second
    and the driver's present allow (`crates/rhi-api/README.md`, "The swapchain"). Only a
    call that outlasts the bound on deferring, 1.9 s at the defaults and real time,
    reaches a tick.
  - *The drop.* A held frame is submitted and never shown: the decision a queue of its own
    makes at its submit, made here after the hold. What the drop sheds is a present call
    that blocks for a whole refresh. Shown, a held frame would be a picture as old as its
    hold, queued behind the call that held it, and every later call would block as long.
    `reviewer-gpu` ran the frame's order on MoltenVK with both roles on one queue, frames
    at the display's 60 Hz (the review of D162's second draft); every age in these runs is
    the latch's at the return of its present call. With held frames shown and a look in
    place, one present call stalled for 40 ms left the calls after it blocked for the rest
    of the run in 7 runs of 8: the latch was 11.7 to 16.6 ms old at the median, against
    0.13 to 1.67 ms on a queue of its own after the same stall. With no stall at all, a
    frame period 0.1% and 0.4% shorter than the display's ended with 45% to 55% of all
    frames held and the latch 15.7 to 16.4 ms old. With held frames dropped, the same
    stall cost 1 or 2 frames in 5 runs of 6 and 20 in the sixth, the latch 0.28 to 0.34 ms
    old in 4 of the 6 and 4.0 and 8.0 ms in the others; and the drift cost 2 or 3 frames a
    run, the latch 3.7 to 5.8 ms old, where a queue of its own dropped 3 at 5.5 ms. No
    tick started late in any of these runs. D162 records them. They show that with the
    drop no call stays blocked. They do not show that no image waits.
  - *What the drop leaves.* An image that waits in the swapchain and blocks nothing, on
    either queue layout. A FIFO swapchain of three images has one on the display and one
    waiting while the third is still free, so one waiting image costs every later picture
    a refresh and no call blocks. Two waiting images block the next call; the drop acts
    only once that block has grown to a whole period, sheds one image, and two wait again
    at once. `reviewer-gpu` measured it in the review of the third draft, by the time each
    image reached the display (`VK_GOOGLE_display_timing` on MoltenVK). With frames 0.1%
    faster than the display, the latch was 49 to 65 ms old at the display from the first
    dropped frame on, 54.4 ms at the median over a minute on a shared queue and 54.9 ms on
    a queue of its own, against a floor of 22 to 31 ms in the same sitting; its age at the
    return read 5.9 and 6.5 ms at the median, and 2 frames were dropped in the minute on
    each. At the display's own rate one image stayed waiting from start to end in 3 runs
    of 4: 37.3 to 40.6 ms at the display against 24.0 ms in the fourth, with 0.12 to 0.22
    ms at the return in all four. What bounds the images that wait is the shedding rule
    (below), where the swapchain reports display times, and nothing where it does not.
  - *A present that stalls.* A window whose presents stall, as an occluded one's may,
    costs a shared queue its pictures: each call holds one frame for the call's bound, the
    frames that begin meanwhile are busy, and the held frame is dropped. It costs no tick
    while each call returns within the bound on deferring, as one bounded by `acquire`'s
    second does. Under MoltenVK a present with no drawable may take about three seconds
    for each image, or more (`crates/rhi-api/README.md`, "The swapchain"). That is past
    the bound, and the frame then awaits each call with no limit, its ticks waiting with
    it. What follows is the two reviewers' models' and no measurement, since nothing of
    the frame runs yet. Through calls of three seconds, `reviewer`'s model had the frame
    wait 2.6 s on average at each call; the pacer then ran what was owed at the cap, in
    bursts of about 120 ticks, which spend the bound again; and the world ran 42.2 ticks a
    second, about two thirds of real time. `reviewer-concurrency`'s model gave 39.8 to
    40.9. Through calls of two seconds `reviewer`'s ran 60, and through calls of one
    second `reviewer-concurrency`'s ran 1,200 ticks of 1,201. The pacer drops no debt:
    what is owed grows while the calls stall, by about 18 ticks a second in that model,
    and is run back at the cap once they recover, 381 owed ticks after twenty seconds of
    such calls all run by the end of the row. A world that must ride out longer calls may
    raise `WorldConfig::log_retention`: the bound is `log_retention − CATCH_UP_CAP` ticks,
    so 240 covers calls of 3.9 s at real time. That costs memory and no tick. A step keeps
    that many ticks of the structural log, and a frame that deferred that long leaves the
    world's events of as many ticks for one publication and as many ticks of the log for
    one pass, whose consumers read them at once. The default stays 120, the timer root's.
    The answer to a window that shows nothing is a hidden frame (`window: None`), which
    makes no submit and queues no call; `lactose-platform` reports no occlusion for the
    binary to act on ("Not in this crate yet").
  - *The counts.* `Rendered::Drew::held` and `ShownStats::held` count the frames whose
    submit was held, each of them dropped, and `shed` counts the frames shed. On either
    layout `drawn` less `queued` is the frames dropped; on a shared queue that is `held`
    and `shed` together. A queued call may still show nothing (no image acquired, a stale
    swapchain, an error, a lane that closed), so the frames never shown are `drawn` less
    `shown`. `ShownStats::busy` counts the frames that deferred their passes behind a
    render task or a present call. None of these shows a picture that was shown late. The
    latch's age at the return of its present call shows a call that blocked, and only its
    age at the display shows an image that waited (`frame-pace`, below).
- **The shedding rule, on either layout.** The frame bounds what a swapchain keeps waiting
  only where the swapchain reports when each image reached the display, which `rhi-api`'s
  `Swapchain` is asked for ("What D162 asks of other crates").
  - *The signal.* `PresentReport::waiting` is the present side's count, taken as a call
    begins, before its waits and its acquire: of the presents it made before that call,
    those that are finished on the device, their `read` reached by one read of
    `Device::timeline_value`, and that the swapchain's report has not named as displayed,
    neither them nor a later one. Presents are a frame period apart, so a count of *k*
    says that a picture presented *k* frames ago is finished and has still not reached the
    display. A present still behind the GPU is not counted. A saturated GPU delays every
    present's display with no image waiting behind another, and a frame dropped there
    relieves nothing, since its GPU work runs all the same. That is what a present call's
    block cannot tell apart: `reviewer-gpu` ran a drop after any call that blocked over 1
    ms, and with the GPU saturated it showed 25.1 and 34.0 pictures a second where the
    drop alone showed 50.3 to 50.5.
  - *What the count reads on the M1.* `reviewer-gpu` took the count in the review of
    D162's fourth draft, on MoltenVK 1.4.2 and on native Metal, at 60 Hz with a swapchain
    of three images, beside the age at the display of the present before each call. It
    reads one at 16.5 to 33.0 ms, which is the floor, no image waiting behind another. It
    reads two at 32.9 to 35.4 ms, the floor's top band, still with no image waiting: 8.8
    to 9.8% of the calls of a run that sweeps the frames' phase against the refresh. It
    reads two at 33 to 50 ms with one image waiting, and three at 49.5 to 65.0 ms with
    two, where the present call blocks. It never reads none while the GPU keeps up, since
    the path to the display is 16.5 to 17.9 ms at its least, about a frame period or more.
    So the count reads one more than the images that wait behind another, the picture in
    its own last refresh before the display being counted with them, and one more again in
    the floor's top band; and a swapchain of three images blocks where the count reads
    three. With the GPU saturated it read none to two.
  - *The rule.* At step 5's decision, a frame that would queue a call queues none where
    the count rose to `SHED_DEPTH`: the last report reads `SHED_DEPTH` or more and the one
    before it read less ("The targets and the present thread"). `SHED_DEPTH` is three. A
    finished picture three frames old with the display still ahead of it has two more
    behind it, and every later picture waits as long until a frame is left out. The rule
    acts on the rise and not on the level, so that a shed which relieved nothing is not
    repeated; and the `SHED_DEPTH` reports after a shed are passed over, since a shed
    frame presented nothing and its gap reads as one picture fewer in each of them ("The
    targets and the present thread"). Without that the rule feeds on its own sheds
    wherever the level sits at the depth. `reviewer-gpu` ran the rise alone at a depth of
    two on the M1, whose floor reads two in its top band. With no image waiting at any
    point it shed 63 frames in a minute, about 58 of them for the gap of the shed before;
    and with the frames' phase held in the band, 302 in 34.4 s, at 15 a second in 22 of
    those seconds. With the reports passed over it shed 9 in the minute, one or two at
    each crossing of the band, and one and then none in 25.3 s at the held phase. At a
    depth of three under drift it shed 3 a minute with or without. The cost: where a shed
    relieved nothing, because a device's path to the display is that long, the count does
    not read below the depth again and the rule stays off, so a backlog that then builds
    on that floor meets the drop alone. The run at a depth of two under drift shows it:
    one shed, at 10 s, and then the latch 32.4 to 65.2 ms old at the display, 52.6 ms at
    the median, which is the drop's own figure. A count that stays at the depth because
    the reports stopped sheds once as well, or not at all where the reports passed over at
    its start were the only ones below the depth, and then grows with each call to the
    present side's bound, where it has one, and sheds nothing more; a window resized at
    every frame may be that case under MoltenVK, by its source and not by a run
    ("What D162 asks of other crates", *A present the display never took*). A frame
    dropped for a call in flight leaves the same gap as a shed frame and sets the same
    pass-over, once that call's report is in, and so does every other frame that queues no
    present ("The targets and the present thread"). `reviewer-gpu` ran both at a depth of
    three in the review of D162's fifth draft: on the M1, with each report counted two
    refreshes late so that the floor read three, the ages staying real, and a shed or a
    drop forced every ten seconds for 40 s. The rise alone fed on its own sheds, 480 of
    them, 12 a second, the counts around each reading two, three, two, two, two, three.
    With the reports passed over it shed 5, at start-up and the 4 forced, each followed by
    three counts of two, then three, and by no further shed. A forced drop that set no
    pass-over was followed by one shed, three calls later, and by nothing more; one that
    set it was followed by none, in a run that shed once, at start-up, and held one frame
    of its own beside the 4 forced; and at the M1's own level, where the count reads two,
    no shed followed a drop that set none. On that floor at three a backlog that built
    after the first shed was not shed, the latch 38.7 to 64.9 ms old and 53.4 ms at the
    median, which is the cost stated above. So the passing over is measured at a depth of
    two and of three, the three on a floor made by delaying the reports, since MoltenVK
    did not honour a later `desiredPresentTime` to lengthen the path itself. The probe's
    forced drops had no call in flight, so what it passed over were the three reports
    after each drop. The frame passes over the same three by starting after the report of
    the call the frame was dropped for, whose count was taken before the gap. One frame of
    the run that set the pass-over was held for a call in flight, on a shared queue, and
    went through that order at a level of four, above the depth, where the count shows no
    gap: it shows that the order does no harm there, and not that it covers a gap.
    `reviewer-gpu` replayed three orders over that run's counts by call, in the review of
    the sixth draft, at its three drops at the depth. With no pass-over at a drop a shed
    follows each, three calls later, which is what the run that set none measured; with
    the pass-over set before the report of the call the frame was dropped for is read, the
    same three sheds, that report being counted as the first passed over and the gap's
    last report read as the count falling; and with it set after that report, none. No GPU
    run has made the order on a queue of its own, and `frame-impl` holds it over scripted
    reports ("Proof for the shown frame"). A frame that drew nothing leaves the same gap,
    the count not depending on why a present is missing, and sets the same pass-over ("The
    targets and the present thread", which gives the order for each). That is the replay's
    reasoning: no run has made such frames on a floor at the depth, and for a frame busy
    at step 2, whose gap lies before the call the late task queues, the order is reasoning
    from the count's definition alone.
  - *What it gives.* A shed takes a refresh off the age of every picture after it. So the
    rule turns the latch's age at the display back where it passes three frame periods, 50
    ms at 60 Hz, whatever the swapchain's image count; how far that is above a device's
    floor depends on the device's path to the display. `reviewer-gpu` ran it on the M1 in
    the same review, with frames 0.1% faster than the display, a minute a run. On a shared
    queue 3 frames were shed and the latch was 33.0 to 49.7 ms old at the display, 40.9 ms
    at the median; on a queue of its own the median was 41.2 ms, on native Metal 39.7 ms,
    and with the reports after a shed passed over 41.0 ms. The drop alone dropped 2 and
    left 40.7 to 65.0 ms, 53.7 ms at the median. The drift itself owes a tenth of a
    percent of 3,600 frames a minute. A run that swept the floor shed none. Keyed on the
    count, a block that is the GPU's sheds nothing: with the GPU saturated the count read
    two at most, on both layouts. What the rule holds is not the floor. Its steady state
    is one image waiting behind another: under drift, once the drift has left an image
    waiting, the count read two at 99.7% of the calls or more and the latch was 32.8 to
    49.7 ms old, against the floor's 16.6 to 35.4 ms, in every run at this depth, on both
    layouts and on native Metal. The native Metal run read one for its first 14 s, until
    its drift left an image waiting, and two at 76% of its calls in all. And at the
    display's own rate one stall of 40 ms left an image waiting for the rest of the run,
    the latch 31.1 ms old before it and 47.7 ms after. So on the M1 the rule costs a
    constant refresh, 15 ms at the median, after any disturbance, where the drop alone
    leaves 27 to 29 ms. That is the trade against a depth of two.
  - *A depth of two is weighed and not taken.* It is the last refresh, and it would hold
    the M1 at its floor if the count could tell the floor from an image waiting. It cannot
    there: the floor reads two over its top band with no image waiting, about 9% of a
    sweep, and the floor's P99, 34.2 to 34.9 ms, is over two frame periods, 33.3 ms.
    `reviewer-gpu` ran it both ways. With the rise alone it held the latch at 16.7 to 34.9
    ms under drift, 26.1 ms at the median, by shedding 101 frames in the minute where the
    drift owes 3.6, and at the floor it shed 63 a minute that relieved nothing. With the
    reports after a shed passed over it turns itself off under drift: one shed, and then
    the drop alone. A depth of three has a period of slack above the floor's top. The
    depth that fits is the device's own: two where the path to the display is well under a
    period, four where the floor reaches three. `frame-pace`'s floor run gives it for each
    device, and a rule that reads the floor in place of a constant is not built ("Not in
    this crate yet").
  - *Where no display time is reported,* `waiting` is `None`, no frame is shed, and the
    drop is the whole rule. What remains is what `reviewer-gpu` measured: under drift the
    latch 49 to 65 ms old at the display against a floor of 22 to 31 ms, two refreshes,
    about 33 ms; and at the display's own rate one waiting image in 3 runs of 4, 37.3 to
    40.6 ms against 24.0 ms. The drop bounds the queue at the swapchain's image count less
    one, so a swapchain of more images keeps more. No count of the frame's shows any of
    it, and `frame-pace` cannot see it there: the file says that the device reports no
    display time.
  - *The swapchain's image count is the backend's choice,* as D158 has it: `SwapchainDesc`
    carries the extent alone, and `Swapchain::image_count` reports what was made. MoltenVK
    gave 3, and 2 when asked for its least. The frame asks for no count. The rule reads
    the pictures on their way, which bounds a picture's age at the display whatever the
    image count is from three up. A swapchain of two never reaches a count of three. It
    bounds itself by blocking: its present call then blocks every frame, 2.7 ms at the
    display's rate in `reviewer-gpu`'s run, with the latch 32 to 48 ms old under drift.
    Whether a backend that reports no display time should ask for its surface's least
    count is the swapchain lane's to settle from `frame-pace`, which records the count.
  - *What is measured and what is not.* The count's readings, the depth and the rule are
    `reviewer-gpu`'s on the M1, under MoltenVK and native Metal, at 60 Hz with three
    images. No other device has run them, and `frame-pace` reads each one after it. The
    report's delay there is under two milliseconds: MoltenVK's report came 0.61 to 0.65 ms
    after the refresh at P50 and 0.81 to 0.91 ms at P99, Metal's 0.50 to 0.53 ms and 0.56
    to 0.73 ms, 1.72 ms at most, and none out of order. So the count is one too many only
    for a call that begins within that time of a refresh. A device whose report arrives a
    refresh late reads one too many at every call, and the rule then acts as a depth of
    two would, with its cost; the swapchain's README states its report's delay, and which
    instant its time is. The exclusion of the report of a call that a frame was dropped
    for never acted at this depth, in any run; it acted 3 and 26 times at a depth of two
    with the GPU saturated. A count that rises by two at once, as after a stall on a
    swapchain of more than three images, is shed once and stays a level above the depth
    until it falls by itself. A rule that sheds for as long as each shed lowers the count
    is the variant, if a device shows the case; and so is one that arms again on a rise
    above the level a shed left, which would answer a backlog on a floor at the depth, and
    which no run has tried. `SHED_DEPTH` is a constant, and a follow-up commit changes it
    and nothing else.
- Two other places for a shared queue's submit were weighed. *Through the present lane*:
  the lane runs one call at a time, so the submit would wait for the same present call;
  and it would be a second call a frame where architecture section 3 permits one (D159),
  with the render side moved to the present thread for it, the latch made there, and a
  lane closed under it dropping the render side on the caller's worker. *On a thread of
  its own*: the submit would wait for the present's driver call alone; but it asks for a
  thread architecture section 5.1 does not list, a lane's two locks a frame that section 3
  does not permit, and the render side moved across for every submit. And it wins nothing
  the hold lacks, once held frames are dropped and busy frames defer; and it does nothing
  for an image that waits in the swapchain, which the thread would queue as the hold does.
  In `reviewer-gpu`'s runs on MoltenVK, whose present waits inside the queue's lock, with
  the GPU near saturation, the thread showed 54.7 to 55.7 frames a second, the latch 30.6
  ms old at the median when its present call returned, and its first tick started 9.0 ms
  late at the median; the hold showed 52.1 to 52.6, the latch 10.0 to 10.2 ms old, and no
  tick late. On a stand-in for a driver whose present waits outside the lock, the hold
  showed 53.6 to 55.4 frames a second and the thread 55.2 to 55.7, the latch 8.9 to 10.1
  ms and 9.9 to 10.2 ms old, with no tick late under either. Awaiting the call adds
  nothing to the surface but `present_queue`, `held` and `Rendered::Busy`. The figures of
  these runs are ages at the return of the present call. What would reopen the thread is
  `frame-pace` from a shared-queue device with a display ("Not in this crate yet").
- `frame-pace` is the result file the frame asks of `measure-m2`, on the M1 and on
  Windows, from a run of `lactose-app-client` of ten seconds or more, shown, and on
  Windows also minimised (`MainThread::set_minimised`). It records, for each paced frame:
  the lateness of its first tick's start against the deadline the root slept to, taken in
  the frame callback; how long the call of `Shown::frame` took, taken by the root, which
  shows a frame that waited in step 2; whether the frame drew, waited for a region, was
  busy or hid; whether its present was queued, whether its submit was held and whether it
  was shed; and, taken by the binary's render side, the record, which is the time from the
  start of the frame's job to `draw`'s return, the record's greatest width, which is the
  most frame-critical workers inside the frame's job at one moment, the job's own worker
  counted from the job's start to `draw`'s return and every other for as long as it is
  inside a recorder, a closure the object forks or the writer's closure that
  `lactose-presentation`'s `upload` calls from the jobs it forks in `present`
  (`RemoteWriter::write`, which the binary stamps as it stamps a recorder), taken from the
  entry and the return of each by the slot that ran it, the record's longest job, which is
  the longest of those closures by the same stamps, the time `RenderSide::submit` took
  and, on a shared queue, the hold, which is the time from `draw`'s return to `submit`'s
  entry. It records each present call in three parts, taken by the binary's present side:
  its own waits (for its last read, and the resize), the acquire, and the driver's submit
  and present, which is the part under the queue's lock; and the `waiting` each call
  reported. And it records the latch's age twice. The render side stamps each latch and
  `Finished::point` joins it to its present. The first row is the age at the display: the
  swapchain's report gives the time each present reached the display, by present id, and
  the present side keeps each id beside its call ("What D162 asks of other crates"). Its
  source is `VK_GOOGLE_display_timing`'s `actualPresentTime` on MoltenVK, `presentedTime`
  on Metal, `VK_EXT_present_timing` where a device offers it, and `VK_KHR_present_id` with
  `VK_KHR_present_wait` only where the swapchain's README shows from a run that its
  completion follows the display ("What D162 asks of other crates"); a device with none of
  these reports no display time. An age at the display below half the floor run's median
  is dropped and counted: MoltenVK reports a present the display never took with its own
  clock's time, which read 1 to 8 ms on the M1 where the path's least is 16.5 ms. The
  second row is the age at the return of the present call, as the present side stamps it.
  Where the swapchain reports no display time the file says so and has the second row
  alone. The first row is read against the run's own floor: the same binary in the same
  sitting with its frames a thousandth slower than half the display's rate (at 60 Hz, a
  time scale of 0.4995), where no image waits behind another and the frames' phase against
  the refresh sweeps about every 17 s. A floor at exactly half the rate reads one phase
  and not the floor: on the M1, whose panel and host clock did not drift apart within a
  run, three such runs read 29.9, 21.4 and 22.3 ms, each within 0.3 ms, where floors swept
  at 60 Hz read 17.6 to 35.4 ms, 25.0 to 26.5 ms at the median and 34.2 to 34.9 ms at P99,
  and the floor run as it is specified here read 17.0 to 35.1 ms, 27.3 ms at the median
  and 34.7 ms at P99. The display's rate is the display mode's exact figure, not one
  rounded to whole hertz and not a swapchain's fallback, and the file records it and where
  it came from, beside the refresh a swapchain reports where it reports one. MoltenVK
  1.4.2 reports its refresh from the mode's rate and, where the mode gives zero, as a
  built-in panel's does, from `NSScreen.maximumFramesPerSecond`, an integer and the
  panel's greatest (`MVKSwapchain.mm`, as `reviewer-gpu` read it in the review of D162's
  sixth draft). A rate taken a thousandth fast, as 59.94 Hz taken as 60 is, puts the floor
  run's frames at exactly half the true rate, which is the one phase above; taken half as
  far out, the sweep takes 33 s and a minute covers the phase under twice. So the file
  records how many times the floor run swept: how often the latches' phase went round the
  refresh fitted to the display times, a fit left free here, since times that follow the
  frames show no sweep at all. A run that swept fewer than twice is no floor and is
  recorded as that, with no reading made against it, and it is made again with its frames
  set from the fitted refresh: a display whose rate was misreported then sweeps, and a
  source that follows the frames still does not. Both of its runs last a minute or more,
  so that the sweep covers the phase several times and a drift between the frames and the
  display, where a display has one, has time to show. The file reports the P50 and P99 of
  the lateness, of the record, of the record's longest job, of the submit's time, of the
  hold, of each part of the present call, with its P90, and of the latch's two ages; the
  greatest `waiting`, the share of the calls that reported two or more, and the count of
  the ages dropped; the greatest width any record reached, and how many records reached
  `Executor::frame_worker_count()`; the counters of `Shown::stats`, `busy` and `shed`
  among them; and the frames that reported `behind`, beside the device's `QueueLayout`,
  `Executor::frame_worker_count()` and `Executor::run_job_width()`. It records what moves
  those figures as well: the load averages before and after the run, the swapchain's image
  count, whether a validation layer was on, and the display's state (its refresh rate,
  whether the window was occluded, whether another client was drawing). Each row is run
  once on a quiet machine. A device that reports display times is flagged where its
  greatest `waiting` stayed at none or one through a run whose present calls blocked: the
  acquire, or the driver's submit and present, took over a millisecond at P90. The median
  is read beside it and is not the key, since it misses a run whose queue filled late: in
  one of `reviewer-gpu`'s for D162's fifth draft, 20 s under drift with no frame shed, the
  present call read 0.29 ms at the median and 1.94 ms at P90, where behind a full queue it
  read 3.2 ms or more at the median and with no image waiting 0.37 ms at P90 at most. Its
  report may then not follow the display, as `VK_KHR_present_wait`'s does not on MoltenVK.
  Which call blocks is the driver's. MoltenVK 1.4.2's acquire never waits, 0.30 ms at most
  in `reviewer-gpu`'s runs for D162's fifth draft: it takes the drawable inside
  `vkQueueSubmit2`, at the first use of the image, where behind a full queue the submit
  took 3.1 ms at the median and 16.7 ms at most in one run, and the whole present call 9.6
  ms at the median in another; a present call that waited for no image left the latch 0.09
  to 0.24 ms old at its return, by the median of each run. Other drivers wait in the
  acquire or in the present. A saturated GPU holds the count down as well, so the flag is
  a question and no verdict. The floor run answers it on a display of fixed rate: the file
  gives how far the reported times lie from one phase of the refresh, the grid test of the
  ask ("What D162 asks of other crates"), which read 0.07 ms at most on the M1, and beside
  that bounded result the period a free fit lands on. Where the bounded test refuses a
  source and the floor run did not sweep, the refusal says nothing of the source yet: the
  frames may have sat at half the display's true rate, as on a display at 59.94 Hz taken
  as 60, where the bounded test refuses a source that follows the display with one that
  does not. The run made again from the fitted refresh says which. The lateness is read
  against D144's 1 ms on Windows and D156's 50 µs on macOS. Those are criteria of a tick's
  start with idle workers, so a figure over one in a shown run is a finding for the
  planner and no failed criterion. Four readings are fixed, and everything else is
  recorded with no threshold:
  - On every layout, the submit's P99 is read beside the P99 of the present call's third
    part. A submit that took as long as a present's driver call waited behind one on a
    worker. Where the roles share a queue the frame's order rules that out; where they do
    not, only a driver that serialises its queues inside itself can cause it, which no
    capability reports. It is the same defect on either, and it is reported.
  - On a shared queue, the hold is read against the present call's third part. A hold much
    longer than the part under the queue's lock is what a thread for the submit would
    remove, and is the figure that reopens that question.
  - The latch's age at the display is read against the swept floor: the run's median
    against the floor's P99. A median above the floor's P99 is an image that waits behind
    another. On the M1 that reading told `reviewer-gpu`'s runs apart: those with an image
    waiting read 35.6 ms or more against a floor's P99 of 34.2 to 34.9 ms, and those with
    none 33.6 ms or less, where the reading of D162's fourth draft, a refresh above the
    floor's median, missed three backlogs of four. Under the shedding rule one waiting
    image is the steady state ("The shedding rule", *What it gives*), so there it is
    recorded and is no finding. A median more than a refresh above the floor's P99, or a
    greatest `waiting` above `SHED_DEPTH`, is a finding, and questions the rule or its
    report's delay. The share of the calls that reported a `waiting` of two or more is
    recorded beside it, with no threshold: 99.7 to 99.9% with one image waiting on the M1,
    against 8.8 to 9.8% in a sweep at 60 Hz, its frames 0.1% slower than the display, and
    none in the floor run at 0.4995, which presents at every second refresh and read none
    at 1,588 calls and one at 210, its top band. It is not the reading, for two reasons. A
    run at the display's exact rate whose phase sits in the floor's top band reads two at
    every call with no image waiting, 32.7 to 34.3 ms in two runs. And the ages check the
    count from outside it: where a source does not follow the display the count is wrong,
    and its share with it. The floor's own P99 against two frame periods says whether the
    device could take a depth of two: 34.2 to 34.9 ms against 33.3 ms on the M1, which
    could not. The age at the return is read as the sign of a call that blocks: near a
    whole refresh at the median, a present waits for an image at every frame. A low age at
    the return says nothing of a backlog.
  - `busy` is read beside the record's P99, and the lateness of each frame's first tick
    beside the record's greatest width and by what the frame before did. Busy frames
    beside a record whose P99 is under a period less the margin are not the record's: on a
    shared queue they are the hold's or step 3's, and on a queue of its own they point at
    the wake. The greatest width covers the whole of the frame's job, `present` with
    `draw`: the jobs `lactose-presentation`'s `upload` forks in `present` are stamped at
    the writer's closure, so a width that was not held there shows as one not held in the
    record does. A lateness beside a greatest width equal to
    `Executor::frame_worker_count()` says that no worker was left to wake the root while
    the record ran: the width was not held, or the binary has one frame-critical worker.
    That is a finding for `lactose-task` or for the binary's worker count, and
    `JOIN_MARGIN` does not mend it, since a larger margin lowers it only by what it adds.
    The record's longest job does not show it, and is a figure of the record's cost alone:
    a worker fires timers only where it looks for work, and one that drains a range or
    runs its scope's children goes from one closure to the next without looking, so that
    in `reviewer-concurrency`'s range of 20 µs units the limit woke 8.5 ms late at P99
    beside closures of 20 µs each. With no such record, the lateness of a frame's first
    tick after a busy frame is the keeper's wake less the margin, and after a frame that
    drew following a wait it is what the passes ran past the margin. A figure above zero
    in either of those two is what changes `JOIN_MARGIN`. None of the three is a failed
    criterion.
- The frame names no use that needs a tick or a frame to start within 35 µs of its deadline
  on macOS, which is what `docs/proposals/tick-start-macos-27.md` asks a milestone 2 design
  to say if it has one. A frame that starts late takes its fraction from `now`, so the
  lateness moves what is drawn by that share of a period, 50 µs being three thousandths of
  one, and breaks nothing. D156's 50 µs stands.

The keeper's unmeasured list on Windows (`docs/verification.md`; D144, D153), read against
this frame:

| Item | Does the frame use it | What follows |
|---|---|---|
| The keeper at a frame worker's priority | Yes. The root's sleep, and the frame's wait to its limit, end on the keeper: with two frame-critical workers or more, a worker the width keeps out of the frame's job. The record of the frame before on the other workers, the present thread and, on a shared queue, a present's driver call compete with it for a processor, which no milestone 1 run had | `frame-pace`: the lateness of each frame's first tick, beside the record's greatest width, in a shown run on Windows |
| A wait asked once for the time left less a fixed margin | No. That item is a shape of the keeper's own wait (`docs/plans/windows-timer-proposal.md`, section 5, part B: one wait for the time left less a margin, then a spin), and the frame's wait to its limit is not it. The frame adds a second deadline to some periods, kept by the keeper's wait as D144 built it, and asks no finer wake than D144 measured: `JOIN_MARGIN` allows that wake D144's whole millisecond, with a worker idle to keep it | `frame-pace` on Windows: the lateness of the ticks that follow a frame's wait. The keeper's shape stays re-gated to the change that gives the frame a display's refresh as a deadline, which is the first to ask for a shorter wait |
| The spin's power cost | More than milestone 1 did, in some periods. A period whose render task is still in flight when its ticks are done has two deadlines, the frame's limit and the tick's, and the keeper spins the last 500 µs before each; every other period has one, shown or not | Recorded and not gated: `frame-pace` gives the frames that waited, each a second deadline. No milestone 2 criterion reads power, and its measurement stays re-gated with the wait above |
| The `SetEvent` for each frame worker that `Pool::open_gate` makes at the end of each `block_in_place` | Yes. In the overlap the record's jobs run on the reserved workers while the physics step blocks, and the gate's reopening is what gives the record its other workers back | `record-stall` on Windows, at a reservation of one and of two: beside the record phase's time, the time from each `block_in_place`'s end to the record's next job on a worker that was parked |
| A 1 ms period under a minimised window | Yes. A hidden frame still runs its ticks at their deadlines | `frame-pace`, the minimised run on Windows, recorded with no threshold; a frame that reports `behind` there is a finding for the planner |

**Counts, torn frames and resets** (`crates/renderer/README.md`, "What `frame-design` must
still decide" and "Writers"; `crates/present-api/README.md`, "The triple buffer")

- A new sink, `ExtractState::set_sink(Some(render.sink()))`, is how the frame asks a world
  for a full pass. It is installed in step 4, before the passes, of the next frame that
  draws, in four cases and no other, and `ShownStats::resets` counts each:
  1. the last frame that ran its passes was hidden;
  2. a frame since the world's last full pass was torn;
  3. a drawn frame's counts say the world's kind was lost (`KindCounts::lost`);
  4. a drawn frame's counts say rows of the world's kind were dropped or unplaced, and
     that frame's own pass was not a full one.
- Case 4's exception is a world the renderer was not sized for. A full pass that leaves
  rows out is not mended by another, and a new sink after every such frame would cut the
  snapshot every frame. The frame logs it at `warn` and draws what fits. A later frame
  whose pass was not full and whose counts are stale asks again, which is how the frame
  finds that the world fits once more. A lost kind is always answered, since it shows
  nothing until a full pass. `RendererDesc::rows` and `instances` are the binary's to size
  so that a full pass of every world shown fits one region (`crates/renderer/README.md`,
  "Regions").
- A full pass of a `Server` world publishes a `cut`: the frame after a reset blends
  nothing, once.
- The counts read are those of the world's kind (`FrameCounts::of`): at milestone 2,
  `server`. The remote batch's dropped and unplaced rows are in no kind's counts and need
  nothing: the next batch writes every remote instance again.
- A frame is torn when a method of the render side returns an error the policy logs
  ("Errors"). From `open`: nothing ran, the frame defers its passes as a frame that waits
  does, and `deferred` is `Some(Rendered::Torn)`; unless the frame is starved, when it is
  hidden and runs its passes, is counted in `torn` and in `hidden`, and reports
  `Rendered::Hidden` ("The frame's three states"). From `present`: `draw` is not called, and
  the open region keeps the frame's pass for the next `prepare`. From `draw` or `submit`:
  the object has ended the frame as torn. In each case the frame asks for a region again at
  its next call, a new sink is owed, no present is queued and `ShownStats::torn` counts
  it.
- An error a present call returns is a present skipped: the target's `read` is unchanged
  and a later frame queues again. A lane call that resolves `Cancelled`, because the
  present thread is gone, is the same. On a shared queue the error is met where the call's
  report is taken: at the hold before a submit, or at step 3's wait before a job that
  asks `open`. The submit is made, and its frame, having been held, is dropped as any
  held frame is. A call that returned an error, or was cancelled, brings no count:
  the report after it has none before it to rise from, and sheds nothing.

**Determinism of a shown world** (architecture sections 8.1 and 8.3; the milestone 2 plan,
criterion 3; D152)

- A shown world's hash after every tick is the hash of the world `build_server` builds from
  the same arguments and steps with the same frames: with the render side attached or not,
  on any backend, in every SOUR mode. What keeps it so:
  - One assembly path. `build_shown` is `build_server` and three installs; no registration,
    setup, applier or hook differs.
  - Nothing the render side says reaches a world, and nor does how long it takes. Its
    answers, and whether its task has resolved or a present call has returned by a frame's
    limit, decide whether a pass runs now, later in the frame or some frames later and
    whether a sink is installed, and nothing else: no value of its is written to a column,
    a resource or a `TickInput`. The ticks a paced frame runs depend on `now` and the
    frame callback alone, and are done before the frame waits for anything of the render
    side; a step-driven run's, on its steps.
  - A pass leaves the hash as it found it (D152; `lactose-present-api` shows it for
    extract). So passes run some frames later, or with another sink, or with none, move no
    hash. `ExtractState`, the snapshot's writer and the sink are a service's, in no column.
  - The presentation events' queue and the keys a world has delivered are outside every
    region (`crates/sim/README.md`, "The world hash"). So leaving them for the frame, and
    taking them some frames later, moves no hash; the `lactose-sim` option must keep that.
  - The frame's jobs are no system and touch no world: what they are handed is the render
    side and the snapshot's reading half. `Executor::run_job` is in an execution log as a
    run of one node, which a replay follows as it follows a graph's, and in no hash, save
    or recorded stream.
  - The frame orders no entity. A key it passes on is a `StableKey` in the sink's rows and
    the snapshot's, as `lactose-present-api` makes them; a target is an index below two.
- Criterion 3's tests, which `frame-impl` writes:
  - (a) and (b) are in this package's `integration` target, module `shown`, over a render
    side with no device (`tests/shown.rs`, section 5, over `tests/frame/support.rs`).
    (a): a sink and a render side that log their calls, a system of the tick that logs its start, and a frame callback; over
    paced frames and stepped ones, through each of the three states and through a busy
    frame, no tick's system starts between a pass's `begin` and its `end`, and no
    `present` or `draw` is called between a pass's `begin` and the `publish` after it.
    (b): frame N's `draw` waits at a barrier until a system of tick N+1 has started, and
    that system waits until `draw` has started, through `Shown::frame`, since `step` joins
    before it resolves. The frame that begins while `draw` is at the barrier may be busy,
    and the test asserts nothing of what it deferred. Each of the two waits is bounded, at
    ten seconds, and past its bound fails the test with a message that names the side that
    never arrived, so a regression fails and does not hang to the runner's timeout. The
    bound is kept by a clock that is no worker's, a thread of the test's own or a
    barrier's own timeout, and never by the executor's timers, which only a
    frame-critical worker that looks for work fires: the failure the bound is for leaves
    none. The
    test builds an executor of its own, of two frame workers or more, since one worker
    cannot hold both, and records no hash. Each asserts on order and never on time: the
    bound is a failure's and no assertion reads a duration.
  - (c) is in `lactose-app-client`'s `integration` target, module `recorded`. That package
    alone may name the real render side in normal code, so the test steps the wiring that
    ships, and the mover in `game-sim`, with no copy of either (D152). It steps one world
    with `Shown::step`, the render side on `lactose-rhi-null`, and the same world with
    `Server::step`, and SOUR finds the hashes equal in every mode. On null a breach of (a)
    on the real ring is a refusal as well (`host-overlap`, `unflushed`, `pending`). The
    package joins `[harness]` with the test and `[feature_roots]` as a binary that ships,
    so `cargo xtask features` compares its boundary tree in full with its
    dev-dependencies included: they may add nothing to it (`docs/verification.md`).

**What `lactose-app-client` wires** (the milestone 2 plan, decisions 5.1, 5.6, 5.11 and
5.18; `crates/platform/README.md`, "A client binary, by thread")

The package is `frame-impl`'s. D162 adds no manifest for it: no device backend and no
`lactose-presentation` exists at D162's merge, and `lactose-platform`,
`lactose-render-graph` and `lactose-renderer` are facades, so a `main` could construct
nothing; and a `lactose-app-*` package joins `[feature_roots]` in the change that adds it
(`tools/xtask/ci-policy.toml`), where an empty one would pass a comparison that means
something only for the binary that ships. The package is a library target that holds the
two objects and the wiring, and a `main` that calls it, so that criterion 3(c)'s test links
what ships. It declares nothing a world registers (decision 5.18). `tests/shown.rs`,
sections 1 to 4, is its code against this surface. In `main`'s order:

1. `lactose_platform::event_pump`, and the guard that queues `exit`; `start_executor` with
   `Workers::platform` the platform's `ClientPlatform`.
2. In a main-lane call, the window (`MainThread::window`), the device made from its
   handles, and the device's `Swapchain`.
3. The cooked pack set (`lactose_asset::pack_set`, D136), the cooked shaders and the
   pipeline cache file.
4. `RenderGraph::new`, `Renderer::new` or, where `wire` is given a `SceneDesc`,
   `Renderer::with_scene`, the presentation schedule and the `LatestSample`
   the latch reads: the fields of its `RenderSide`.
5. Its `PresentSide` over the swapchain, moved to the present thread with
   `lactose_platform::present_thread`, whose lane is the `PresentLane`.
6. `build_shown(&executor, &GAME, WorldConfig::shown(), start, cooked, render, lane)`.
7. The root, spawned on a frame-critical worker as `Headless::run` spawns its loop:
   `sleep_until` the deadline; the window's extent and its close, read through
   `WindowReports`; `Shown::frame`; the output to its log and its counters. A frame that
   fails is matched on `ShownError::kept` and ended by what it kept, never passed up with
   `?`, which the type does not allow ("Errors").
8. The shutdown ("Shutdown" below), on every path.

A paced run whose frame fails with `DeviceLost` and keeps `ShownKept::Shown` is not shut
down. The binary recovers ("Recovery" below): steps 2 to 5 of the platform's shutdown for
the lost device with no `exit` queued, the device made again by the closure that made it
at step 2 here, steps 4 and 5 again on the new device, and `show_again` in place of step
6. The root of step 7 is spawned again over the `Shown` that gives. A run does so at most
`lactose_app_client::RECOVERIES` times. The fixed-frame mode does not recover: a step
whose device is lost did not draw, which fails the mode.

The fixed-frame mode of decision 5.1 replaces step 7 with a driver thread of the binary's
own, never a worker: `Executor::block_on(shown.step(..))` with a `TickInput` and a
`FrameTime` of the mode's own, a fixed extent and a fixed sample; then
`Device::wait_timeline` for the frame's point, within a bound, so that a region is free at
every step and every tick's frame is drawn. A step that did not draw fails the mode. Its
render side copies the target to a buffer in a pass of the frame's own declaration, after
the triangles and before the hand-off, so the image read is the one the graph rendered
before the present thread's draw, and no target is taken back from the present role to
read it: an image taken back so has no defined contents (`crates/rhi-api/README.md`,
"States"; D160, item 7 (c)). After the last step, `Shown::stop`, and the binary takes its
own object back as its own type (`RenderSide: Any`) for the buffer and for the dump of the
instance transforms, the fraction and the camera.

**The mover of the local world** (the milestone 2 plan, decisions 5.1 and 5.18)

Specified here, written by `frame-impl` in `game-sim`, and linked there by the binary and
by criterion 3(c)'s test.

- A component, beside `Counter`:

  ```rust
  #[component(key = "sketch::orbit", persistent, replicated)]
  pub struct Orbit {
      #[field(id = 1)]
      pub centre: Vec3,
      #[field(id = 2)]
      pub radius: Scalar,
      /// Ticks to go round once. Zero leaves the row where it is.
      #[field(id = 3)]
      pub period: u32,
      /// Ticks added to the world's tick: where on the circle the row is.
      #[field(id = 4)]
      pub phase: u32,
  }
  ```

- A system for each entity, in `Stage::Simulation`:
  `#[system(name = "game_sim::orbit", worlds = [server, prediction])]`
  `fn orbit(ctx: Ctx, orbit: &Orbit, transform: Mut<Transform>)`. With `t` the tick being
  run (`Ctx::tick`): `step = (t + phase) mod period`, the addition wrapping;
  `angle = TAU × step / period`, with `step` and `period` made `Scalar` before the
  division; `(sin, cos) = Scalar::sin_cos(angle)`;
  `translation = centre + radius × (cos, 0, sin)`;
  `rotation = Quat::from_rotation_y(angle)`. It writes `lactose_physics_api::Transform`
  every tick and nothing else, never `Teleported`, so the row is interpolated. A row with
  `Orbit` has no body.
- It is a function of the row and the tick, with no state that accumulates: a rollback, a
  save and a load, and a full pass place the row where an unbroken run does. (At the
  tick's wrap the row jumps unless `period` divides 2^32.) Its arithmetic is
  `lactose-math`'s alone, under the boundary's lints.
- `game-sim` gains dependencies for it, beside `lactose-core`, `lactose-ecs`,
  `lactose-reflect` and `lactose-sim`: `lactose-math`, and `lactose-physics-api` for
  `Transform`. It gains `lactose-present-api` too, for `MeshInstance`, if the scene enters
  by the sketch's session applier and not by a cooked baseline (below). Each edge is
  allowed: the first two are `[boundary]` crates and the third is in `[boundary_internal]`'s
  `any` (`crate-tiers.toml`).
- The physics sync reads every `Transform` row changed since its mark
  (`crates/physics-api/README.md`), so it visits each `Orbit` row every tick and finds no
  body. At the scene's seven rows that costs nothing to speak of; a scene of many such
  rows would have the sync skip a row with no body first.
- It is registered by `game_sim::register_types` and `game_sim::register_systems`, beside
  what is there. That changes `game-sim`'s saved types and may move the recorded streams of
  the tests that link `game-sim`, which `frame-impl` records again in the commit that adds
  it.
- The fixed-frame scene is seven rows, each with `Orbit`, `Transform` and `MeshInstance`,
  of seven phases and one period. How they enter the world, a cooked baseline of the pack
  set or the sketch's session applier, is `frame-impl`'s; the binary registers nothing.

**How each call of the frame is honoured**

`lactose-app` itself calls `lactose-present-api` and `lactose-task`, and holds
`lactose-rhi-api`'s values. Every call that reaches a device is made by the binary's two
objects, as `tests/shown.rs` writes them, through `lactose-renderer`,
`lactose-render-graph` and `lactose-rhi-api`. The backend columns are drawn from the tables
cited, which hold the evidence for each.

| Call of the frame | What it calls | Null | Native Metal | Vulkan (MoltenVK on the M1) | Cited |
|---|---|---|---|---|---|
| Step 4's pass: the sink's `write` | `write_buffer` on the open region, disjoint ranges at once | Fills the range; refuses an overlap (`host-overlap`) | A write into the buffer's contents | A write into the mapping | renderer, "How each call is honoured" (a writer's `write`), "Writers" |
| Step 4's pass and `publish`; the job's `acquire` | No device: the channel's exchange under its lock | The same on every backend | | | present-api, "The triple buffer", "Events and publication" |
| The job that asks `open`, and the frame's job | `Executor::run_job`: no device. One closure queued to the frame-critical workers, which with what it forks occupies `Executor::run_job_width()` of them at most, and its value handed back | The same on every backend | | | task, "Graphs" and "Scopes", as they hold for a run of one node; "What D162 asks of other crates" |
| `RenderSide::open` | `Renderer::open`: `timeline_value` | The counter | `MTLSharedEvent`'s value | The semaphore's counter | renderer, "How each call is honoured" (`open`), "Regions" |
| `RenderSide::open` after torn frames with none prepared | A declaration with no pass through `RenderGraph::{compile, record, submit}`, then `Renderer::submitted`; made with no present call in flight where the roles share a queue | Checks every command in order, applies the states, completes when its waits are reached | Command buffers enqueued in slice order; `encodeSignalEvent` | `vkQueueSubmit2` with timeline semaphores | graph, "Declaring", "How each call is honoured" (`submit`); renderer, "Regions" |
| `RenderSide::present` | No device: the presentation schedule on the pair | The same on every backend | | | present-api, "A frame's transforms"; decision 5.5 |
| `RenderSide::draw`: the target's image | `create_image`, exclusive, a colour attachment that is sampled; `destroy_image` of the one replaced, after `timeline_value` | Usage and a state for each subresource; refuses a destroy while pending or while a slot holds the image (`pending`) | `makeTexture`; the object released | An image; the object destroyed | rhi-api, "How each call is honoured" (`create_image`, `destroy_image`), "Handles and lifetimes" |
| `RenderSide::draw`: the target's import | `FrameDecl::import_image`: from `Undefined` on the graphics role, `ready` the present's `read`, left a colour attachment, handed off to the present role for a sampled read | States tracked from the declaration; the transition from `Undefined` ends a release no acquire met; where the roles have two queues, a submit that uses the image with no wait for `ready` is refused (`no-qfot`), and on one queue nothing is refused and nothing needs to be | No layouts and no ownership: the transfer's two halves are nothing; the wait is `encodeWaitForEvent` | A barrier from undefined, its source scope every stage and every write access ("Two rules of the layers below"); a release toward the present family where the roles have two queues | graph, "Imports", "What each consumer needs", "How each call is honoured" (`record`: around each pass); rhi-api, "States", "The present thread"; D160, item 7 (a) and (c) |
| `RenderSide::draw`: the remote batch, `Renderer::prepare`, `Renderer::declare` | As the renderer's rows for a writer's `write`, `prepare` and `declare` | As those rows | As those rows | As those rows | renderer, "How each call is honoured" |
| `RenderSide::draw`: `RenderGraph::compile`, `record` | As the graph's rows for `compile` and `record` | As those rows | As those rows | As those rows | graph, "How each call is honoured" |
| `RenderSide::submit`: `Renderer::latch` | `write_buffer`, `flush_buffer` on the frame's camera buffer | Judged at the submit, after the write | A write into shared memory | A write into the mapping | renderer, "How each call is honoured" (`latch`); graph, "A frame, by step" |
| `RenderSide::submit`: `RenderGraph::submit`, `Renderer::submitted`, `Renderer::open` | `Device::submit` for each of the frame's submits, with its waits, the import's `ready` among them, and its signals, the frame's point among them; `timeline_value`. Made with no present call in flight where the roles share a queue | Checks every command in order, applies the states, completes when its waits are reached; pending until the caller sees its point | Command buffers enqueued in slice order; `encodeWaitForEvent`, `encodeSignalEvent` | `vkQueueSubmit2` with timeline semaphores | graph, "How each call is honoured" (`submit`), "Submission"; rhi-api, "Timelines" |
| The present call: `Lane::run`, and a task's look at its `LaneCall` after a submit on a queue of its own, or, where the roles share a queue, the render task's await of it before a submit and the driving task's before a job that asks `open` | No device: the lane's queue and the call's reply slot; the call runs on `lactose-platform`'s present thread | The same on every backend | | | task, "Lanes"; platform, "The present thread and its pump" |
| `PresentSide::present`: the resize | `wait_timeline` for its own points, within a bound; `Swapchain::resize` | Images with no window | A `CAMetalLayer`, its bounds and `contentsScale` the view's | A swapchain; the present fence of each present waited for by `resize` within `acquire`'s bound | rhi-api, "The swapchain", "How each call is honoured" (`create_swapchain`, `acquire`, `present`, `resize`) |
| `PresentSide::present`: `Swapchain::acquire` | The acquire, bounded by the backend | An acquire that can be made to return `None` | `nextDrawable`, which has its own one-second limit | An acquire with a finite timeout | The same |
| `PresentSide::present`: the encoder | `Encoder::reset` of each kept encoder whose `read` is reached, as the call begins and behind its waits; at the bound of kept encoders, `wait_timeline` for the oldest one's `read`, within a bound; `create_encoder` on the present role where none is free; `transition_images`, the acquire half of the hand-off; `write_heap_slot` for a target's image it has not seen, behind `wait_timeline` for the `read` of the last present that declared its slot, within a bound; the pass that samples the target into the acquired image | A command list; a reset refused (`pending`) until the caller has seen the encoder's submit complete; the state and owner of each subresource, applied at the submit in order; an acquire with no equal release is refused (`no-qfot`); the image for each slot, and a write refused while a pending pass declares the slot (`uuwp-used`) | A command buffer made on first use; nothing for the transition; a render command encoder, `useResource` for the declared slot's texture; a write of the texture's resource id into the argument buffer | A command pool and one command buffer, the pool reset for each reuse; the acquire across families; `vkCmdBeginRendering`; an update-after-bind descriptor write | rhi-api, "The present thread", "States", "The heap and the sampler table", "How each call is honoured" |
| `PresentSide::present`: `Swapchain::present` | A submit and a present in one call, the submit waiting for the frame's point and signalling `read` | Completes when its waits are reached; refused (`pending`) past the bound with nothing submitted | `encodeWaitForEvent`, `encodeSignalEvent`; `present(drawable)` before the commit | `vkQueueSubmit2`, then `vkQueuePresentKHR` after the submit | rhi-api, "The swapchain", "Timelines" |
| `PresentSide::close` | `wait_timeline` for its last `read`, within a bound; the drop of the encoders it keeps, each of which waits for its submit; `clear_heap_slot`; the swapchain's drop, which is bounded | The slot emptied; refuses while a pending pass declares it (`uuwp-used`), and the slot then keeps its image, whose destroy is refused (`pending`) until the device goes | The placeholder's id written; the layer let go | Each encoder's pool freed once its submit completes, with no bound; the placeholder written; the swapchain destroyed, behind its present fences for three bounds at most | rhi-api, "The heap and the sampler table", "Handles and lifetimes"; platform, "Shutdown", step 2 |
| A step-driven run's wait for a frame's point | `Device::wait_timeline` with a bound, on the driver thread | A counter and a condition variable | `MTLSharedEvent`: a listener, a wait with a timeout | A timeline semaphore | rhi-api, "Timelines", "How each call is honoured" |
| The drop of `Stopped::render` | `RenderGraph`'s drop, then `Renderer`'s, then `destroy_image` for each target | Refuses a destroy while pending | The objects released | The objects destroyed | graph and renderer, "Errors and drops"; rhi-api, "Handles and lifetimes" |
| Any of them on a lost device | `ErrorKind::DeviceLost`, and after it every wait returns at once and every drop succeeds | A flag its own call sets | A command buffer's error status | `VK_ERROR_DEVICE_LOST` | rhi-api, "Device loss" |

Two rules of the layers below that the frame leans on:

- **The re-take from `Undefined` ends a release no acquire met** (D160, item 7 (c)).
  `crates/rhi-api/README.md`, "States", says so: a transition from `Undefined` "ends a
  release no acquire met and takes the resource with no transfer, its contents undefined",
  and "an acquire of that release is then refused". Null does it, as
  `crates/render-graph/README.md`, "What each consumer needs", states. The frame makes
  such a re-take whenever a finished target was not queued, or its call made no submit. On
  native Metal there is no ownership and nothing to end; on Vulkan it is a barrier from
  undefined on the releasing queue.
- **Such a re-take follows a write on the frame's own queue.** Before D162 every re-take
  followed a present's read. A re-take after a frame no present read (one dropped, at its
  submit on a queue of its own or after its hold on a shared one; one whose call made no
  submit; one whose present was skipped), or after a torn frame whose submit wrote the
  target, follows that frame's own attachment store: a write after a write. Where the
  roles have two queues a frame's release makes its write available. On one queue nothing
  is recorded for the hand-off, and a torn frame that wrote the target and released
  nothing leaves the write on either layout. So the barrier from undefined carries the
  earlier write in its source scope on every layout, which "States" says as well: "Vulkan
  gives such a transition a source scope of every stage and every write access
  (`ALL_COMMANDS`, `MEMORY_WRITE`): the earlier use on its own queue may be a write, an
  attachment a dropped or torn frame stored, and not only a read." `rhi-vulkan` owes the
  barrier, and the suite's output case `retake_after_a_store_on_one_queue_is_clean` holds
  it there under synchronisation validation (`crates/rhi-api/README.md`, "The conformance
  suite"). Null tracks states and not availability, so it cannot show the defect. A shared
  queue's drop makes the case an everyday one: every held frame is a store and then a
  re-take on one queue. `reviewer-gpu` ran the frame's order with the drop on MoltenVK,
  both roles on one queue, under the Khronos layer's synchronisation and thread-safety
  validation (the review of D162's second draft). With a source scope of every stage and
  no access, the layer reported the write after a write: 10 errors over 93 dropped frames
  in one run and 1 after 1 in another. With `MEMORY_WRITE` in the scope it reported
  nothing in three runs, and every readback was exact (540, 598 and 1201 frames).
  `frame-impl` owes the same run through the shipped frame, once a Vulkan backend can run
  it, with held frames, a call that makes no submit and a torn frame in it. The layer does
  not report a re-take after a present's read whose barrier names too narrow a source
  stage, which `reviewer-gpu`'s probe ran unreported: that order rests on Vulkan's rules
  for the barrier's every-stage source, and a clean one-queue run is no evidence of it.
- **A submit that uses an image another queue's pending submit changed waits for it**
  (D160, item 7 (a)). The graph makes every submit that names an import wait for the
  import's `ready`, and the frame gives the present's `read` as that point, so no submit of
  a frame is refused for it. A wait for a point already reached costs no GPU wait.

**What D162 asks of other crates**

Named in their smallest form. None is made by the facade's change; the signatures above
stand without any of them, and `frame-impl` cannot write the bodies without the first two.
Without the third no frame is shed and `frame-pace` has no age at the display.

- `lactose-sim`: a builder option, `SimulationBuilder::keep_present_events(self) -> Self`,
  after which a `Server` world's step leaves its presentation events in the world's queue
  for a caller that takes them after each frame's passes; and `crates/sim/README.md`,
  "Runs", step 4, saying so. The default is today's. It changes no hashed state. Without
  it a shown world delivers no event and nothing else here changes.
- `lactose-task`: one job for a task that is in none. The job and what it forks leave one
  frame-critical worker out (*The width*, below). A lane on `crates/task` makes it before
  `frame-impl` starts; D162's change edits nothing in that crate.

  ```rust
  impl Executor {
      /// Runs `job` once, as one job on a frame-critical worker, and resolves to what it
      /// returned.
      pub fn run_job<F, R>(&self, job: F) -> JobRun<R>
      where
          F: FnOnce(&mut JobContext<'_>) -> R + Send + 'static,
          R: Send + 'static;

      /// How many frame-critical workers the jobs `run_job` starts, and the children
      /// their scopes fork, occupy at most at any moment: `frame_worker_count()` less
      /// one, and one where that is one. A constant of the executor.
      pub fn run_job_width(&self) -> u32;
  }

  /// A job in flight. `Send` where `R` is.
  #[must_use = "futures do nothing unless awaited"]
  pub struct JobRun<R> { /* private */ }

  impl<R: Send + 'static> Future for JobRun<R> {
      type Output = lactose_core::Result<R>;
  }
  ```

  What the frame relies on, as the sentences `crates/task/README.md` would carry:
  - *A job like any other.* The closure is queued when `run_job` is called, as a graph run
    starts at the call, and a frame-critical worker runs it once: never inside the call,
    and never a background worker. Where a task on a frame-critical worker calls it, the
    job may run on that worker, once the task's poll has returned, or on another that
    takes it sooner. A caller that is no worker, as the thread that drives a stepped run
    is, never runs it. It is one job as one call of `GraphNode::run` with one unit is. It
    has that job's `JobContext`, whose `slot` is the worker's; the job scratch is reset
    when it returns; one abort-on-unwind guard wraps it; it may open scopes one after
    another, and their children are its own. It is one entry and never split. A worker
    that takes it while the gate is closed puts it back unstarted, as the rest of a range
    is put back. It has no `finalize`.
  - *The gate and the reservation.* A worker takes it only while it holds a run permit, as
    it takes a graph's job. So while `block_in_place` holds the gate it starts on a worker
    the reservation leaves awake, or waits for the gate; a job that is running when a
    block begins finishes; and one parked on its own scope's latch holds no permit.
  - *The width.* The jobs `run_job` starts, and the children their scopes fork, occupy
    `run_job_width()` frame-critical workers at most at any moment, counted over all such
    jobs together: `frame_worker_count()` less one, and one where that is one. A worker is
    occupied from the moment it takes such a job until the closure has returned, whether
    it is running the closure, running a child of one of its scopes, parked on a scope's
    latch or waiting for the gate; and for as long as it runs a child of such a job that
    it took from elsewhere. A worker with a scope of such work open runs that scope's
    children itself, under the place it holds: while one of them is still to be started it
    takes that one and does not park, the gate letting it run. One that parked and was
    woken looks for its scope's children again before it parks again, whatever woke it. So
    no child of its scope waits queued while its opener could start it, and where the
    width is one they all run on the job's own worker. So with two frame-critical workers
    or more, at every moment one of them is occupied by no such job: it takes graph jobs
    and tasks as today, fires the due timers where it looks for work, and is the keeper
    while it sleeps. A timed wake is then late by the keeper's wake, or by what is left of
    a job or a poll that is no such job's. The width parks nobody and spins nobody: a
    worker that may not take such work looks past it, takes whatever else there is, and
    sleeps as any idle worker does. An entry queued while fewer than the width are
    occupied is taken, and one queued while the width is full is taken once a worker
    leaves it, with no wake-up lost in either case. Under `block_in_place` the gate
    applies first, as now: a worker needs a run permit to take anything. A worker the
    width counts may hold none, as when it is parked on its latch or waits for the gate.
    It is scheduling and nothing else: an execution log records what ran where, and a
    replay follows the log. How two such jobs in flight at once share the width, side by
    side or one after the other, is the lane's, and the frame does not rely on it, since
    it never has two: the job that asks `open` is awaited before a render task is spawned,
    and a render task is taken back before the next `open`. Their safety is not the lane's
    to choose: a worker inside one such job runs the children of the scope it has open and
    nothing else of such work, never a child of another scope and never another such job,
    which would nest a scope (architecture section 5.1, "Fork-join inside a job only").
    There is no knob. Every `run_job` job is so counted, this crate being the one caller.
  - *Why a count beside the run permit, and one way to keep it.* The gate cannot be the
    width. It counts every kind of work: a worker without a run permit takes no job and
    polls no task. A gate closed at the width while the frame's job runs would leave the
    keeper to fire the timer on time and the root it woke to wait for a permit behind the
    record's children, which is the lateness the width is there to remove. So the pool
    counts the workers such work occupies, beside the permits. One way, which the lane may
    replace: such a job, the children of its scopes, the upper half a thief splits off and
    the rest a worker puts back go on a queue of the pool's that holds such work alone,
    each entry tagged with the scope that forked it as a deque's entries are, and never on
    a worker's own deque, so that no thief takes one blind. A worker that holds no place
    takes from that queue only after raising the count while it is below the width, and
    lowers it when the entry is done. The job's own worker keeps its place from the job's
    start to the closure's return. A worker with a scope of such work open takes that
    scope's children from the queue under the place it holds, with no raise of the count,
    before it parks: never another scope's entry and never a job, and it parks on the
    latch only when none of its scope's children is queued. An entry of its scope that is
    queued after it parked, the half of a range or what a worker put back, wakes it, and
    it reads the queue for its scope's entries again after every wake, before it parks
    again. The opener's loop as it is does not: once `wait_for_children` has found no
    child of its own to run, it parks again at every wake without looking, which would
    swallow that wake and leave the half queued beside a parked opener. No wake-up would
    be lost by it, since the worker that lowers the count wakes a sleeper for the half,
    but the fan-out would be back on the other places alone. Without the take an opener
    would look for its children on its own deque, as it does today, find none and park: on
    two frame-critical workers, where its place is the whole width, no worker could take
    them and the job would never return, and on four the fan-out would have the two other
    places alone. The pool's look for visible work counts that queue only while the count
    is below the width; and a worker that lowers the count with the queue not empty wakes
    a sleeper, the one side's push before its read of the count meeting the other's
    lowering before its read of the queue. That pair is a store-buffering pattern: each
    side writes one word and then reads the other, so each needs a `SeqCst` fence between
    its write and its read, or `SeqCst` operations on both words, and release with acquire
    loses the wake-up. And a range needs a split rule of its own: `drain_range` splits
    what is left of a range when its worker's own deque is empty, which is always so once
    the halves go to a queue of the pool's. The lane holds four things in loom models
    through the shipped functions, in three configurations: a width of one; a width of two
    with two such jobs in flight, on three workers, so that a worker which holds no place
    tries to raise the count and the first of the four means something; and a width of two
    with one such job on three workers, whose scope forks a range of two units or more.
    The four: the count never exceeds the width; an entry queued while the count is below
    the width is taken, and one queued while the count is at the width is taken once it is
    lowered, with no wake-up lost in either; no child stays queued while its opener is
    parked on the latch, the gate being open; and no worker inside one such job runs
    another scope's entry or another such job. In the third configuration the worker that
    takes the range and puts a half back is held until that half has run, so that a half
    left queued beside a parked opener is a deadlock loom reports: left free, that worker
    would take the half itself where it lowers the count, and the model would end clean.
    Under loom 0.7.2 a model whose reader is the main thread, its writer spawned, may
    explore one execution, so a model counts only beside weakened variants of the shipped
    orderings that fail it. Architecture section 5.1 gains the width with that lane's
    merge, as an amendment of its own. It is owed in two places, whatever way the lane
    takes: the split bullet of "Scheduling mechanics", for the width and for where the
    halves of such a job's range go, and "Fork-join inside a job only", for how the opener
    of such a job finds its children. The way sketched here departs from both, for such
    work alone: from "the thief pushes one half to its own deque", and from an opener's
    deque that "holds only its own children", which then holds none of them.
  - *What was weighed for it, and what the lane shows.* Timers fired inside a long job: a
    root woken between a range's units would go onto the firing worker's own deque behind
    its share (`keep_woken_task`), and running it inline would nest a scope. A width the
    render side keeps for itself by forking one child fewer: an opener parked on its latch
    fires no timer either, so it costs two workers and not one, it rules out a forked
    range, and nothing checks it; `reviewer-concurrency` reached that park in the executor
    as it is, in 1 record of 300 that forked every share, the limit then 7.03 ms late.
    Bounding the record's jobs near a millisecond, which `reviewer-concurrency`'s runs
    showed to be as good as a free worker: a recording job is a run of consecutive passes
    that the plan cuts, and a recorder is one call of the binary's, so neither this crate
    nor `lactose-task` can bound one. What the lane shows, beside the loom models: by
    order and never by a time, each wait bounded by a thread of the test's own, that with
    a `run_job` job whose scope forks `frame_worker_count()` children and one more, each
    held where it begins, a task's `sleep_until` resolves and a graph run started
    meanwhile completes while they are still held, which an executor that keeps no width
    fails, every worker being held, where a job that forks only as many as the width
    passes on any executor, as `reviewer-concurrency`'s cut records did on the executor as
    it is; the same on an executor of two frame-critical workers, where every child of the
    job's scope runs on the job's own worker while the other fires the timer and completes
    the graph run; the same with the opener parked on its latch, on three frame-critical
    workers or more, where the scope forks one child fewer than the width, each of them
    has begun on another worker before the scope's body returns and is held there, and a
    second `run_job` job started once the opener has parked does not begin before a child
    is released, the timer resolving and the graph run completing meanwhile: the count is
    full with the parked opener in it, whatever way the lane shares two jobs, and the test
    sees the park by a count of parked openers kept under `cfg(test)`, as
    `Pool::sleepers()` shows the idle protocol's; that on an executor of one
    frame-critical worker the width is one and a job's children run on its own worker;
    and, as figures with no threshold, the lateness of a timed wake set inside a fan-out
    that fills the width, for the three shapes `reviewer-concurrency` ran ("The shown
    frame", *One worker stays out of the frame's job*), which is also the first measure of
    what the queue and the count cost.
  - *What the future says.* `JobRun` resolves `Ok(value)` once the closure has returned,
    which is after every scope it opened has closed: no child of it is executing or ever
    will, and what they and the closure wrote happens before the resolution. A job that
    started finishes and hands its value back, shutdown or not. It resolves `Cancelled`
    when shutdown began before the job started; the closure is then dropped unrun, under
    the abort guard, on the thread that discards the queued work. Dropping `JobRun` does
    not cancel the job, and its value is then dropped by the worker that ran it or by the
    thread that dropped the future, whichever comes last. This is architecture section
    5.1's "Resolution means quiescent" for a job, with a rule of its own for a job that
    started, which a graph run of one node does not have. So the lane that makes `run_job`
    adds `JobRun` to that sentence's futures, as an amendment of its own, and holds the
    race the rule turns on in a loom model through the shipped functions: a worker taking
    the job against shutdown beginning. The future resolves `Ok` or `Cancelled` and never
    both, the closure is run or dropped exactly once, and `Ok` comes only after every
    scope it opened has closed.
  - *What it costs.* One allocation a call is the lane's target, which an entry of the
    lane's own can meet and a graph run of one node does not. Its locks are at most the
    ones a graph run takes: the run registry at its start and its end, and the completion
    slot at its start, at its end and at each poll.
  - *Tags and spans.* It runs untagged unless the closure enters a tag, as a graph job
    does, and has one span, target `whisk`.
  - *Chaos.* In an execution log it is the one job of a run of one node: it takes a run
    ordinal as `run_graph` does, its scopes' children are recorded as that job's, and a
    replay needs a program that calls `run_graph` and `run_job` in the same order.
  - *A lane call polled after it resolved.* Asked of the same lane, and not of `run_job`:
    a `LaneCall` polled again after it returned `Ready` panics, as a `GraphRun` does,
    where today it keeps the waker and stays `Pending` for ever. On a shared queue the
    frame holds one call that three places may poll (step 3's wait, the render task's hold
    and `stop`), and a slip that polls one twice then fails with a message and does not
    hang.

  What it may not be used for:
  - A wait in the closure for anything but its own scopes. A job that blocks keeps its
    run permit, which under the gate is a reserved one; `block_in_place` stays the
    physics step's alone (architecture section 5.1).
  - A world's work outside its schedule. A system reaches a job through its schedule and
    its `Job` parameter; nothing inside the determinism boundary is a task, and nothing
    there calls this. The boundary's lint file holds it: `lactose_task::Executor::run_job`
    is disallowed in every boundary crate, beside `run_graph` and `spawn`
    (`crates/core/clippy.toml`, with the list `cargo xtask boundary` pins). D162's own
    change adds that entry, before the method exists. Until it does the entry stands
    under `allow-invalid`, which would also hide an entry whose path never comes to exist.
    So the lane that makes the method shows once, in its proof, that clippy refuses a
    boundary crate's call of `Executor::run_job` by the path the entry names.
  - What a graph is for: work with units, dependencies or a `finalize` is a `GraphNode`.

  Why this and nothing smaller. It is `run_graph` over one node of one unit, less
  `GraphNode`'s `&self` and `Sync`, which make an owner that moves its state in and out
  take a lock or write `unsafe`; it adds no capability a graph run lacks, and one limit a
  graph run does not have, the width. A job opened in place inside a task's poll, with no
  queue and no future, was weighed and is not asked for: a task's poll is in no execution
  log, so its scopes' children could not be replayed, and a step-driven run's driver
  thread is no worker and has no slot. This crate is its one caller, twice a frame at
  most.
- `lactose-rhi-api`, by lane `swapchain`: an optional display-time report on `Swapchain`,
  added with that lane's merge as an amendment of D158. The facade was unstable then
  (architecture section 20) and is frozen since (D196), and D162's change edits nothing in
  that crate. What the report is, in its smallest form:
  - *A present has an id.* Each present the swapchain takes, `Presented::Shown` or
    `Stale`, has an id the caller learns at that call's return, increasing by one from the
    swapchain's first; a `resize` does not restart it. The backend gives the driver that
    id with every present, none left out. On MoltenVK that is `VkPresentTimesInfoGOOGLE`
    chained to every `vkQueuePresentKHR`, with `desiredPresentTime` zero, since any other
    value schedules the present. Without the chain every report carries id zero: a run of
    `reviewer-gpu`'s so made read 601 reports, all of id zero, and a count of nine or more
    at 592 of 600 calls.
  - *A report by id.* One method that never waits and reaches no queue gives the reports
    that arrived since its last call, oldest first: for each, the present's id and the
    time its image reached the display. Each id is reported once at most and in order. It
    is called on the thread that presents, between that thread's other calls of the
    swapchain: every Vulkan source's read is externally synchronised on the swapchain with
    the acquire and the present (`vkGetPastPresentationTimingGOOGLE`,
    `vkWaitForPresentKHR`, `vkAcquireNextImageKHR`, `VkPresentInfoKHR::pSwapchains`), so a
    read from another thread is invalid whichever of them the driver blocks in, and
    thread-safety validation reports it. A driver that keeps a bounded history is drained
    within it: MoltenVK keeps 60 reports and overwrites the oldest, and a read as each
    call begins is far inside that. A report lost all the same is covered by a later one,
    since the count takes a present as displayed once its own id or a later one is
    reported.
  - *A present the display never took* (one discarded at a `resize`, or replaced) is
    either not reported, a report of a later id telling the caller so, or reported so that
    the caller can tell it from one displayed. The count needs neither in particular: it
    takes a present as displayed once its id or a later one is reported, and a present
    counted so that was never displayed does no harm. `frame-pace` needs them told apart,
    since such a report's time is no display time and puts a false age at the bottom of
    its first row. Metal tells them apart: `presentedTime` is zero for such a present (one
    and two presents in two of `reviewer-gpu`'s runs), and the backend leaves it out.
    MoltenVK 1.4.2 cannot: it replaces a zero `presentedTime` with a reading of its own
    clock (`MVKImage.mm`), and in every run the window's first one or two presents read 1
    to 8 ms at the display, under the path's least of 16.5 ms. That is allowed there, the
    swapchain's README states it, and `frame-pace` drops such ages by their size
    ("Pacing"). MoltenVK 1.4.2 also loses the reports of a swapchain destroyed before its
    presents reach the display: it keeps the reports by `VkSwapchainKHR`, and records none
    for an image whose swapchain is gone (`MVKImage.mm`, `endPresentation`). The count
    covers such a present once a later id is reported. Through a live resize that replaces
    the swapchain at every frame none may be until the resize ends, so the count climbs,
    at most one frame is shed, the count grows with each call after it to the present side's
    bound, and `frame-pace` has no ages for those frames. That is read from the source
    and is suspected: no run has made the resize. Two answers were named and neither is
    asked for: a backend that reads a replaced swapchain's reports before it destroys it,
    once its presents complete, which is this lane's; or a count that takes every present
    made before the last `resize` as displayed, which is the binary's present side's.
  - *The time is on the host's monotonic clock,* in a form the caller can compare with an
    `Instant` it read. An `Instant` cannot be made from a raw clock value, so the form is
    the lane's: an offset from an `Instant` the backend read beside the driver's clock,
    for one, with the error of that pairing stated. MoltenVK's `actualPresentTime` is
    Metal's `presentedTime` in nanoseconds, on the mach host clock, which `Instant` reads
    on macOS; a pairing's error is the gap between its two reads, 0.008 to 0.031 ms in
    `reviewer-gpu`'s probe.
  - *`None` where the device gives none.* Whether a swapchain reports at all is known from
    its creation, as an `Option`, a capability or a method that answers `None`, so that a
    caller tells "nothing has reached the display yet" from "this device never says".
    `lactose-rhi-null` reports none. The sources are `VK_GOOGLE_display_timing`'s
    `actualPresentTime` on MoltenVK, which 1.4.2 offers; `CAMetalDrawable.presentedTime`
    on Metal; and `VK_EXT_present_timing` where a device offers it, at the stage
    `IMAGE_FIRST_PIXEL_OUT` or `IMAGE_FIRST_PIXEL_VISIBLE` (the SDK has it at 1.4.363, and
    MoltenVK 1.4.2 does not offer it). `VK_KHR_present_id` with `VK_KHR_present_wait` is a
    source only where the swapchain's README shows, from a run, that the wait's completion
    follows the display. The run is a floor run as `frame-pace` makes it, on a display of
    fixed rate: the frames a thousandth slower than half the display's rate, so that their
    phase against the refresh sweeps, for a minute or more. The test is the grid. Its
    period is the display's refresh as the system reports it, refined by a fit to the
    reported times that moves it by five parts in ten thousand at most; and 99 in 100 of
    the reported times lie within a tenth of that period of one phase. The bound on the
    fit is what makes it a test: half the frames' own period is a thousandth longer than
    the refresh, and a period fitted freely to times that follow the frames lands there
    and finds them on one phase. Times that follow the display do, an image reaching the
    glass at a refresh and at no other time: MoltenVK's display times kept one phase
    within 0.07 ms over the 1,789 presents of such a run of `reviewer-gpu`'s, in the
    review of D162's fifth draft, and within 0.012 ms in a run under drift. Completions
    that follow the frames do not: `VK_KHR_present_wait`'s lay up to 8.3 ms either side in
    the same runs, the whole period. The review took its period from the display times,
    16.6668 ms in the floor run, which a device whose one source is the pair does not
    have; so the period here is the reported refresh. `reviewer-gpu` made the test in that
    form in the review of the sixth draft, offline, over the times of three of those runs
    and the reported 16.666666 ms: the display times passed, 99.9 to 100% of them within
    the tenth, and the wait's completions were refused at 25.6 to 30.0%, where a fit left
    free within three parts in a thousand passed the same completions at 99.9%, on the
    frames' period or on half of it. Where the bounded fit finds no phase, as on a display
    whose rate varies or is not the rate reported, the pair is no source. A display at
    59.94 Hz reported as 60 is that case, emulated in the same review from the floor run's
    times. The frames sit at exactly half the true rate and do not sweep; the times of
    both sources lie on one phase of the true refresh, which the bound excludes; and the
    bounded test refuses both, the display times at 24.4% and the completions at 25.6%,
    where a free fit passes both. That is safe for the pair, which is refused, and wrong
    for a source that does follow the display, which `frame-pace` meets in its own grid
    reading: its count of the floor run's sweeps shows the run for what it was ("Pacing").
    The extension promises no such thing ("There is no requirement for any precise timing
    relationship between the presentation of the image to the user and the update of the
    presentId value"). MoltenVK completes the wait when the present's command buffer
    completes, 31.7 to 48.5 ms before the display in `reviewer-gpu`'s run and 38.75 ms at
    the median: a count made from it read none at all 1,800 calls where the count from
    display times read two at 1,751, so no frame would be shed and `frame-pace`'s first
    row would leave out the swapchain's queue. Where it is a source, "never waits" is a
    poll with a timeout of zero for each outstanding id, on the thread that presents, and
    the time is the poll's: late by up to the gap between polls, which is a frame period
    where it is polled only as a call begins. The grid run therefore polls at an interval
    under its tolerance, 0.25 ms in a run of `reviewer-gpu`'s for the fourth draft: polled
    only as each call begins, the poll's time is that call's start, which follows the
    frames whatever the source does, and the test would refuse a source that follows the
    display. A device with none of these answers `None`.
  - *What its README states.* Which instant the time is: the refresh at which the image is
    on the glass, as the first two sources give it, or which stage of the third, since
    what the count reads at a device's floor differs by a refresh between an early stage
    and a late one. How late a report may arrive after that instant, since the shedding
    rule counts a picture as on its way until its report is in: under a millisecond on
    MoltenVK and under two on Metal, as `reviewer-gpu` measured ("Pacing", *The shedding
    rule*). How a present the display never took is reported. How the time compares with
    an `Instant`, and within what error. Where the source is `VK_KHR_present_wait`, the
    grid run that makes it one, with what it read against the tenth of a period and the
    interval it polled at, and that its time is a poll's. A report costs the caller no
    wait and no lock held across a driver call that blocks; the README states the bound
    within which the report's call returns, and the lane holds it at every call of a run
    in which each present call waits for an image, the report being called on the thread
    that presents, between its presents.
  - *What uses it.* The binary's present side alone, on the present thread: it counts
    `PresentReport::waiting` from the reports and its own timeline's value ("Pacing", *The
    shedding rule*), and gives `frame-pace` each present's display time beside the
    `Finished::point` it presented. The count is that side's code, and `lactose-rhi-null`
    reports nothing for it to count, so `frame-impl` holds it by a test over scripted
    reports ("Proof for the shown frame"). `lactose-app` names none of it: the trait
    `PresentSide` and `PresentReport::waiting` are all it sees. The signatures are the
    swapchain lane's to choose; the items above are what the frame needs of them.
- `lactose-app`, by `frame-impl`: `lactose-present-api`'s three registration functions in
  the engine lists ("The shown frame").
- Sentences of other READMEs that leave a choice to `frame-design` become references to
  D162 in the change that next touches each, with five readings to carry over.
  `crates/render-graph/README.md` names a system with a `Job` parameter beside a `ResMut`
  of a `dyn` trait as the one lock-free way to hold the graph and a `JobContext` together,
  and it and `crates/renderer/README.md` say that trait belongs to a foundation crate: the
  frame's way is `Executor::run_job`, a second lock-free one with no system and no world,
  and the trait is `RenderSide`, this crate's. The renderer's "A frame, by step", step 1,
  has the frame wait for a region's point off the frame-critical workers: the frame asks
  again at its next call, and no thread waits. `crates/rhi-api/README.md`, "The present
  thread", has the present thread hold one target at a time, the newest the frame has
  finished: no command of the present side's names a target between its calls, and its
  heap slot may hold the last target's image until a call names another for the index or
  `close`. `crates/render-graph/README.md` owes a test that recording runs in parallel on
  "at least two frame-critical workers", and `crates/presentation/README.md` has `upload`
  write its forked rows "at once": inside a job that `Executor::run_job` started the forks
  have the width, so they run side by side on three frame-critical workers or more and one
  after another on two, on the job's own worker, and a test that needs two at once there
  needs three workers, or a context that is no such job's. `crates/presentation/README.md`
  has the frame acquire the pair "in its own task": the acquire is made inside the frame's
  job, which that task starts (step 5). The frame stands with those sentences as they
  are.

**Errors** (architecture sections 3, 14 and 19)

- `ErrorPolicy::respond(source, error)` is the whole policy and it is a table. Milestone 1:

  | `Source` | `Response` |
  |---|---|
  | `Executor` | `Stop` |
  | `Load` | `Stop` |
  | `Server { kept: true }`, `Server { kept: false }` | `Stop` |
  | `Prediction { kept: true }` | `Resync` |
  | `Prediction { kept: false }` | `Stop` |
  | `Save` | `Log` |
  | `Section` | `Log` |
  | `Cooked` | `Resync` |

  `Section` is a row of every table, since a world built with any of them may start from a
  save: one region stays out and the world runs ("Saves and loads", *A section that cannot
  load*). A server failure stops whether or not the world was kept, because a server never rolls
  back and a prepare failure means an unjournaled edit removed what a system names: there
  is no state to go back to. A cooked-content failure in a client's fold resyncs because
  architecture section 14 makes a client-only asset failure a request for a resync rather
  than a divergence: the world keeps its tick (a content resync) and the full frame that
  follows retries the region. `Stop` means the run that failed ends with the error and the
  error reaches the binary's `main`, which returns it; the runtime's abort on panic is
  separate and unconditional. The milestone 1 table reads no `ErrorKind`.
- `ErrorPolicy::MILESTONE_4` (D201) is milestone 2's rows and a row for each source a
  session adds. It is what a server with clients and a client with two worlds are built
  with, and from the first lane that routes one of these sources, every world.

  | `Source` | `ErrorKind` | `Response` |
  |---|---|---|
  | `Replicated { kept: true }` | any | `Resync` |
  | `Replicated { kept: false }` | any | `Stop` |
  | `Cooked` | any | `Resync`, as before: a region's first failure |
  | `Region { own: false }` | any | `Log`: the region's second failure, and the client plays without it |
  | `Region { own: true }` | any | `Stop` |
  | `Save` | any | `Log`, as before |
  | `Load` | any | `Stop`, as before |
  | `Section` | any | `Log`, as before |
  | `Journal` | any | `Log` |
  | `Net` | `Network` | `Disconnect` |
  | `Net` | any other | `Stop` |

  The four paths of architecture section 19 are rows of it. *A network drop* is an end
  the transport reported (`Ended::Transport`), made an error of kind `Network` from
  `Source::Net`: `Disconnect`, which on a server is the leave of that connection's seat
  and on a client the end of its session, with the worlds kept. An end a peer or this
  side asked for (`Ended::Peer`, `Ended::Local`) is no error and reaches no policy. *A
  reconnect* is a seat taken, or a new join where the seat is gone ("The session",
  *Seats*), and `Client::rejoin` on the client. *A full disk* is `StorageFull` from
  `Source::Save`, and from `Source::Journal`: logged, and the server runs on, with its
  last save in the slot and its journal ending before the failed segment ("Saves and
  loads", *A save that fails*). *A corrupt save* is an error from `Source::Load`, which
  starts no world, where the front or the bytes of a section are not what was written, and
  from `Source::Section`, where one region stays out and its section is carried unchanged
  into the next save, where they are and the section cannot load ("Saves and loads", *A
  corrupt save*). None of the three rows reads the kind: the source decides them. The first
  sketch of this table named `Source::Input` and `Response::Refuse`. Neither exists: an
  input a client sent wrongly is refused in `lactose-net` and never reaches this crate, and
  a join is refused by the transport's caps until milestone 5's overload ladder.
- `ErrorPolicy::MILESTONE_2` is what `build_shown` builds with: milestone 1's
  rows, and one source more, the first whose response reads the error's kind.

  | `Source` | `ErrorKind` | `Response` |
  |---|---|---|
  | `Render` | `DeviceLost` | `Stop` |
  | `Render` | any other | `Log` |

  `Source::Render` is an error from a method of the `RenderSide`, or the result of a
  present call. `Log` tears the frame or skips the present ("Counts, torn frames and
  resets") and the next frame runs. `Stop` on a lost device ends the run with `ShownError
  { kept: ShownKept::Shown(..) }`: the world is whole, and the binary calls `Shown::stop`,
  which ends in order on a lost device because every wait there returns at once and every
  drop succeeds (`crates/rhi-api/README.md`, "Device loss"). A binary that recovers gives
  the `Server` that `stop` hands back to `show_again`, with a render side made on a new
  device ("Recovery"). Under `MILESTONE_1`, `Source::Render` is `Stop` whatever the kind. A
  render task decides its own errors with a copy of the policy. A `Stop` it met reaches
  the caller where its frame is taken back: as the error of the `step` that started the
  task, of the first `frame` that takes the task back, or of `flush`. `stop`
  logs it and goes on.
- Every response is logged at `LOG_TARGET` with the source and the error before it is
  acted on. The lifecycle's load, session and asset failures are not errors of a run. On a
  server they are returned in the `StepOutput` of the step that reported them and in the
  frame's output, logged per event at `warn`, and the tick carries on; what to do with a
  refusal is the caller's. On a client they are the prediction world's, taken in step 5 of
  the frame and logged at `warn`, never returned (`ClientOutput` has no failures field): a
  refusal or an asset failure becomes a resync, reported in `ClientOutput::resync`.
- `ServerError` and `ClientError` convert into `lactose_core::Error`, so `?` into a plain
  `Result` drops the world as a plain error would; a caller that wants the world matches.
  After `Cancelled` (the executor shut down mid-run) the world is gone and `server` or
  `client` is `None`; so is the server after a step whose unload export could not be
  diffed into the store ("Saves and loads" below).
- `ShownError` is a shown run's failure: the error, and what survived it. An error
  of the world's own run is decided by the rows above as a `Server`'s is, and the render
  side changes none of them. `ShownKept::Shown` is the world and the render side, after an
  error the world's run survived or a render side's `Stop`. `ShownKept::Render` is the
  render side alone, ended as `Shown::stop` ends it, when the world did not survive and the
  executor did. `ShownKept::Nothing` is after `Cancelled`: the world and the render side
  were dropped with the tasks that held them. `ShownError` does not convert into
  `lactose_core::Error`, unlike `ServerError`: `?` into a plain `Result` would drop `kept`
  where it stands, which in a root task is a frame-critical worker, where a render side's
  drop waits for the device ("Shutdown"). A caller matches `kept` and ends what it holds
  with `Shown::stop`, as `tests/shown.rs`, section 3, does. `lib.rs` holds the missing
  conversion at compile time.

**Streaming** (architecture sections 9.7, 14, 15.2 and 15.4; the milestone 3 plan,
decisions 5.9, 5.10, 5.11 and 5.14; D172, D173, D174, D175)

**Status: implemented.** Each sentence is one a dependent crate may rely on; "Proof for
D175" names what holds it.

- **Where it runs.** A world streams when its `WorldConfig::regions` is `Anchored` over
  `RegionAtlas::from_layout(&cooked.layout)`: the headless binary's world over a cooked
  directory, whose atlas `Headless::start` writes (*What `stream-impl` changes*), and the
  client's local world as `lactose-app-client`'s `wire` builds it over a `CookedWorld` and a
  scene (decision 5.10). The client binary's own run is such a world given `--packs`, and
  `Directed` without it (`crates/app-client/README.md`, "Usage"). The
  lifecycle of `lactose-sim` decides what is wanted, from the anchors, the pinned regions
  and the `StreamingTarget`s; the driver answers. Under `Directed` a world loads what its
  frames carry, as before D175, and the driver's part is the records of the regions that
  unload and the regions of a `Start::Loaded` (*A caller's bundles*). A prediction world
  and a `Client` world have no driver (*The remote client*, below).
- **A region's load, in order.** `request(region, urgency)` records the request and does
  no more. Each step below begins from `Streamer::poll`, on the task that drives the
  frame; what runs elsewhere says so.
  1. A poll starts the request (*A poll*, *Budgets*). A region not in the layout is
     `StreamRefusal::Load` (`NotFound`). Otherwise the driver takes a hold on the baseline
     alone, the set of the one ID `RegionBaseline::id(entry.baseline)`, at
     `load_priority(urgency)`: `AssetResidency::hold` runs on a `WorkerClass::Background`
     task and the driver keeps the task until it has the `HoldId` (*Holds*).
  2. `pinned(hold)` answers `Ready`: the baseline is the table's one handle, downcast to
     `RegionBaseline`.
  3. On a background task: the region's records, which are its `StoredRegion::Section`
     decoded (`EncodedSection::decode`), its `StoredRegion::Records`, or, where the driver
     stores nothing for it, `RegionRecords::cooked(region, entry.seed, entry.baseline)`;
     then `Loader::stage(&records, &baseline)`: migrate, rebase onto the layout's baseline
     if the records name another, and the region's asset set, which is the baseline's
     set, its spawnable set and the assets the records' residents name.
     `StagedRegion::dropped` is counted and logged at `warn`, a count for each region.
     The load reads the stored state and changes nothing of it (*Saves*). Records are staged
     on their own region's baseline alone. Stored records whose `region` is not the region
     being loaded are not staged: the load ends as `StreamRefusal::Load` (`InvalidData`) and
     the stored state is kept, in a load of the driver's own and for a caller's entry alike
     (*A caller's bundles*). `Loader::stage` cannot tell another region's baseline from the
     records' own, so the driver holds the rule.
  4. A second hold, on that set with the baseline's ID in it, taken the same way; the
     first is released once the second's task has returned its name, so the baseline is
     resident from step 2 until the region's last hold goes, which is what an unload's
     diff needs.
  5. `pinned` of the second hold answers `Ready` with the region's `PinnedTable`. A table
     with an index-only handle of a kind `simulation_loaders` names is
     `StreamRefusal::Loader`. A section's saved table that is not this table is counted
     (`StreamStats::tables_moved`) and logged at `info`; the region loads with the
     store's. A resume from an in-memory `SavedWorld`, whose regions are records and not
     sections, is neither compared nor counted: it loads with the store's table too, and
     nothing says whether that table moved. On a background task:
     `Loader::bundle(&staged.records, baseline, mode, Some(pinned))`, `mode` being `Frozen`
     under `Anchored`, where the policy decides from then on, and `Simulated` for a
     `Start::Loaded` region under `Directed`.
  6. The `poll` that finds the bundle built keeps it in the load, and that poll or a
     later one puts it into `TickInput::loaded` when its turn comes (*What a step takes
     in*). So a region the driver loads never enters a tick without the table of its whole
     set, and never before every asset of the set is published and resident (decision
     5.11; the plan's proof for `stream-impl`).
  7. After the step the driver is told what the sync point did with the bundle.
     `accepted(region, baseline)`: the region is loaded, its stored state leaves
     `Streamer::stored`, and the scene is offered it from its next turn.
     `refused(region)`, for a bundle the sync point refused (a `LoadFailure`: a request
     cancelled in the same frame, *The cooked-home check*): the load ends, its holds are
     released, the stored state is as it was, and the region is not offered again while
     the request stands. The world's `LoadFailure` is the report, and the driver adds no
     refusal of its own.
  A step that fails ends the load: a hold's failure as *Failures* says, anything else as
  `StreamRefusal::Load` with the error's kind, logged at `warn`, the region's holds
  released; a task whose handle answers `Cancelled`, the executor shutting down, is that
  case with that kind. The lifecycle keeps the region requested and does not ask again; a
  `Cancel` and a new `Load`, which the policy issues when the region leaves and re-enters
  the ring, try again. The holds of a new try are new holds: each answers `Pending`
  while what it retries is in flight, and never the failure that ended the try before
  (*Failures*, *A retry*).
- **A poll.** `poll` does four things, in this order.
  1. It reads `AssetCatalog::generation`, once, before any look. Read after the looks, a
     publication made between a look and the read would be recorded as seen by a hold
     that was looked at before it, no later move would come for it, and the hold would
     never be looked at again.
  2. It starts the requests that wait, as *Budgets* allows with the driver as it stood
     when the poll was called: in *Order*, each start counting against the budgets for
     the next. So of two requests made between two polls the more urgent is served,
     whichever was made first, and what a poll starts or refuses is decided before the
     poll takes anything a task finished. A request for a region whose unload's diff is
     still running is passed over, neither started nor refused, until those records are
     kept.
  3. It works the regions in ascending `RegionId` order: for each it takes what the
     region's tasks finished, looks at each hold of the region that is owed a look
     (*Looks*), and moves the load on.
  4. It puts into the frame the bundles its step takes in (*What a step takes in*).
  A poll blocks on nothing and awaits no task. What it leaves in a frame is a function of
  which work had ended when it and the polls before it ran, never of the order in which
  the work that ended between two polls did.
- **What a step takes in** (D194). A region enters whole, and its rows are applied one by
  one on one thread at the sync point, so a step that took in every region whose load had
  ended was as long as their number made it. `StreamBudget::entering` is how many a poll
  puts into its frame.
  - The poll that finds a load's bundle built keeps it in the load, with the region's
    holds, its table and its baseline. Once the poll has worked every region, it puts the
    first `entering` of the kept bundles into the frame in *Order*, by the urgency each
    load has now. So a region that is ready later and is more urgent enters before one
    that waited, and an urgency that rises moves a kept region forward. The rest stay kept
    for a later poll. Taken in the walk of step 3 instead, the lowest `RegionId` would
    enter first, and a player who joins could wait for the region it stands in.
  - A wait's poll puts in all of them, whatever the number: every poll under `Lockstep`,
    and those of the first step from a save under either pace, which the server tells the
    driver. So a step that waits ends with none kept.
  - Neither counted nor held back: a bundle a caller put into the frame, a replacement
    built for one, a later table, a failure. A load that ends in an error ends in the poll
    that finds the error.
  - A kept region is loading in every other respect. It is resident, for the budget and
    for the store. Its request stands, so the server tells the driver its urgency after
    each step. The driver is not `settled` while one is kept, and a save writes its stored
    state. A `Cancel`, a caller's entry for the region and the driver's end release its
    holds as any load's, its bundle dropped in the task that releases. Its try is over
    (*Budgets*): the store can refuse it nothing more.
  - Under `Free` the frame of a step that failed before its sync point goes into the next
    step's (*The wait's bound*), whose own poll adds its number to it.
  - `StreamStats::waiting_to_enter` is the regions kept, a gauge. The number refuses
    nothing, so it has no counter. Zero is no number: no region would ever enter, and
    `build_server` refuses it as `InvalidData`. It counts regions and no time: it bounds
    neither a region's own rows nor the step that lets a region go, whose tick is state:
    the lifecycle's policy lets go of one a tick (`crates/sim/README.md`, *One region a
    tick*).
- **Order.** Where the driver orders regions (the starts of a poll, the regions a step takes
  in, the admissions of each step of a scene's turn) the greater `RegionUrgency` comes first,
  then the lower `RegionId`. A region's urgency is the one the driver last had for it: its
  request's, or that of the latest `urgency` call made while the region waited or loaded. The
  lifecycle reports no urgency for a loaded region (`RegionLifecycle::urgency` is `Some`
  exactly for a requested one), so a loaded region keeps the urgency it loaded with until it
  unloads: among loaded regions the scene's order is the order they were wanted in, not where
  the anchors are now, and a widening's hold is taken at `load_priority` of that urgency.
- **Looks.** The driver calls `pinned(hold)` once when it takes a hold's name, and again
  for a live hold in each poll whose generation, read in step 1, is not the one read in
  step 1 of the poll of that hold's last look; and at no other time: not after a scene's
  refusal and not after a lost device, since it keeps each loaded region's `PinnedTable`
  (verification, the row on `pinned`'s cost; `StreamStats::looks`). A look that answers
  `Failed` is followed, in that poll, by `AssetCatalog::newest` of each asset of the
  hold's set and, where none of them answers `Pending`, by a second `pinned` of the hold,
  whose answer is the one the driver acts on (*Failures*). Under `Lockstep` each step's
  wait also reads `AssetResidency::stats`, once (*Determinism*). Every one of these is a
  lookup and waits for nothing (D173).
- **Holds.** A `HoldId` is plain data and a hold has no owner but the driver, so a name
  that is lost keeps its content resident for the store's life. Six rules keep each one.
  - *A task that may return a name is never dropped.* Dropping a task cancels it only at
    a point where it is suspended, and `hold` has none, so the hold of a dropped task
    would stand with no name. Where the driver stops wanting a hold whose task is in
    flight (a `Cancel`, a load that ends, a raised hold that its load's next step makes
    unneeded, the driver's end) the task moves into the background task that releases,
    which awaits it and releases the name it returns. A raised hold is made unneeded
    twice: a raised baseline hold still in flight when the stage ends, since step 4 takes
    the set's hold from the stage's answer, and a raised set hold still in flight when
    the world accepts the region's bundle, since the region then keeps the table it
    entered with.
  - *A hold's tasks await nothing but each other.* The body of a task that takes a hold
    is the one `hold` call. The body of a task that releases is one `release` call for
    each name it was given, a replaced hold's among them, after the hold tasks the rule
    above moved into it. Neither awaits anything else: no load, no lookup, no timer. So
    each ends once a background worker has run it and the store's lock has let its step
    in, whatever the loads it asked for do, and a wait for the driver's own tasks is
    never a wait for IO (*The wait's bound*).
  - *One hold task for a region at a time.* A step that would take another hold for a
    region (step 4 of a load, an urgency that rose, a widening) waits for the region's
    task in flight to return its name. An urgency that rose twice meanwhile, or two
    widenings, are then one hold: at the latest priority, on the widest set. Step 4
    waits for no raised baseline hold: that task has moved into a release (the first
    rule), and the baseline's own hold stays until the set's hold has returned its name.
  - *A new hold before the release of the one it replaces.* Where a hold takes another's
    place (step 4, a risen urgency, a widening), the older is released only after the
    newer's task has returned its name. Released first, the store would cancel a waiting
    load that the older hold alone wanted and drop the result of one that had started
    (D173, "Cancelling"), and the newer hold would have it accepted again behind its
    equals: a raised priority would delay the load it was raised for. A widening keeps
    the older hold longer still (*Widening*).
  - *A loaded region's own hold is released by its unload alone*: when the unload's
    records are kept (*An unload is the save's code path*), or at the driver's end. No
    failure and no refusal releases it.
  - *The driver's end releases everything.* `Streamer` implements `Drop`, so this holds
    on every path a driver is lost by: `Server::shutdown`, a step whose `ServerError`
    gives no server back, a test that returns or unwinds. The drop spawns one detached
    background task on the executor the driver kept from `Streamer::new`, moves into it
    every name the driver holds and every task that may return one, the releases in
    flight among them, and waits for nothing; the task awaits those releases to their
    end, since dropping one would cancel it at its await, then the hold tasks, and
    releases each name. On an executor that has
    shut down the task is dropped where it is spawned and releases nothing: the store's
    own end, which the binary runs after its worlds, frees what those holds kept.
  A region is *resident*, and counts against `StreamBudget::regions`, from the poll that
  starts its load until the poll in which the driver hands its last hold to a release.
- **Later tables.** A loaded region's hold follows the store. When its `pinned` comes to
  answer `Ready` with another table than the region has (a version published since), the
  driver puts that table into `TickInput::assets` for the region: the publish event of
  architecture section 9.3, stamped by the tick it enters. A `Pending` between two tables
  changes nothing: the region keeps the table it has.
- **Widening** (verification, the row on a region's asset set). After each step the
  driver takes `RegionLifecycle::take_resident_assets`. For each entry, `widen` adds the
  assets to the set the region wants and takes a hold on that wider set, at
  `load_priority` of the region's urgency (*Order*), keeping the region's own hold beside
  it. When the wider hold answers `Ready`, its table goes to the world as a later table,
  the wider hold becomes the region's own, and only then is the hold before it released,
  so every version the region's table names is resident throughout. An entry that arrives
  while a wider hold's task is in flight widens the wanted set again, and the next hold
  is taken as *Holds* says. A wider hold that fails (*Failures*) is released, the wanted
  set goes back to the set of the region's own hold, and the region keeps its table: the
  entries that were pending together fail together, an asset the store could have given
  among them, as a region whose set names one missing asset does not load at all. Under
  `Lockstep` each step waits a widening out, so entries of two steps never pend together.
  An entry for a region that is not loaded, or that the driver holds no table for (*A
  caller's bundles*), is dropped. Between the tick a resident arrived and the tick the
  wider table enters, a typed read of the asset through the region's table fails as
  architecture section 14 says a read outside the table does, which the simulation has
  already reported for a spawn (`crates/sim/README.md`, "Streaming").
- **Failures** (architecture section 14). A look's `Failed` is acted on only when it
  was read after every load of the hold's set had ended. `pinned` names the lowest failed
  asset so far, and while an asset of the set with a lower ID is still loading the name
  could change, so an answer acted on at once would follow the order loads ended in.
  - *The rule.* Where a look answers `Failed`, the driver asks `AssetCatalog::newest` of
    each asset of the hold's set, in that poll. If any answers `Pending`, the driver
    does nothing more with the hold in that poll and waits for the generation, which
    moves with every publication and every recorded failure (D173), to look again. If
    none does, each asset's load had ended when that asset was asked, and the driver
    calls `pinned` a second time and acts on that answer as on any look, whatever it
    is. The first answer is never acted on: a lower asset's failure recorded between it
    and the `newest` calls would leave it naming the higher asset, with nothing
    `Pending` left to say so. A hold has *failed* when the second answer is `Failed`.
    That answer is a function of the content: the lowest failed asset of the set, with
    the failure the store gives that asset by the content alone (D173, "What the store
    decides"). A hold can also fail for a dependency its set lacks, once every member is
    current (`crates/asset-api/README.md`, "Residency", *What a set reaches*). That takes
    a version made current again without the dependency, and so an index that moved: no
    `Lockstep` session meets it. Under `Free` it is a failure like any other. The load
    of such a dependency is the hold's own, from the hold's step or from the later step
    in which its set came to lack it (*A hold's own loads*, in that README), and the
    hold is `Pending` while it is in flight. So the `Failed` the driver acts on is that
    load's outcome, or a failure of the step that asked for it, and never one recorded
    before the hold's own step. That holds too of an asset behind a dependency that was
    already current without it, which no call asks for: the set comes to lack it in the
    step that publishes what reaches it, and the store asks for it at that step's end
    (*The ask at a step's end*, in that README). So a region's next try retries such an
    asset as well, though its first hold is taken after the last try's were released,
    with the versions those holds alone kept unloaded by then, and nothing of the
    driver's has to ask for an asset by name.
  - *A retry.* A hold taken to try again is `Pending` while what it retries is in
    flight, and so is a hold that takes its place meanwhile (*Holds*): D173 as amended
    with this decision (`crates/asset-api/README.md`, "Residency", *A hold's own
    loads*). Its step asks again for every member and every dependency its set lacks
    then, and the store asks at the end of a later step for what the set comes to lack in
    it (*The ask at a step's end*, in that README), so a try is a retry of whatever
    failed the one before. Before the amendment `pinned` and `newest` both kept the
    failure of the try before until the retry ended. The look made when the retry's name
    arrived then passed the rule above, the load ended as it had before, and its release
    cancelled the retry: a region the store's memory budget had refused once never
    loaded, and no refusal said so, its variant and its kind being unchanged. The rule
    above cannot close that, since `newest` of the retried asset is the old failure and
    not `Pending`; the store can, since it knows which loads a hold waits for.
  - *The two rules overlap, and both stand.* A store that meets the amendment answers
    `Failed` for a hold only once every load the hold waited for has ended, so there the
    `newest` calls find nothing `Pending` and the second `pinned` repeats the first. The
    driver makes them all the same. They cost lookups on a failed look alone, and they
    keep the order of two failures out of a frame over a store that answers `pinned` by
    `resolve`'s rule alone. Neither store answers so since lane `residency-amend` brought
    both to the amendment.
  - The `AssetFailure` goes into `TickInput::failures` of the frame of that poll, which
    the sync point stamps with its tick for both ends. Each distinct failure goes there
    once for a region while the region stays wanted or loaded, so a retry that fails as
    before adds nothing.
  - A failed hold of a region's load ends the load and releases its holds.
    `ResourceExhausted` is `StreamRefusal::Store`, the store's own budget, and is tried
    again (*Budgets*); any other kind is `StreamRefusal::Load`.
  - A failed wider hold of a loaded region is released and adds no refusal: the region is
    loaded and keeps its table (*Widening*).
  - A loaded region's own hold keeps its versions published, so D173 gives it one way to
    come to answer `Failed`: a change of the index makes an older version of an asset it
    reaches current again, without a dependency that was unloaded meanwhile, and that
    dependency's load fails, or the store refuses it in the step that asks for it. While
    the load is in flight the hold is `Pending`, whatever failure was recorded for the
    dependency before: the load is the hold's own from the step in which its set came to
    lack the dependency (`crates/asset-api/README.md`, "Residency", *A hold's own
    loads*), and the region keeps its table as through any `Pending` between two tables.
    The failure is reported as above, the hold is kept and the region keeps its table;
    the hold answers `Ready` again, with a later table, once the dependency is current.
    A failure recorded before the step in which the set came to lack the dependency
    never reaches such a hold. That holds too where its set comes to reach, through a
    version made current, an asset that was already current without a dependency: no
    call asks for that dependency, the store asks for it at that step's end (*The ask at
    a step's end*, in that README), and its load is the hold's own in the same way. No
    `Lockstep` session meets either.
- **Budgets** (decision 5.14). Four refusals, each a value (`StreamRefusal`), a counter
  (`StreamStats::refused_*`), one `warn` when it is reported and a test that provokes it.
  - *Regions resident at once*, `StreamBudget::regions`: the regions the driver holds
    anything of the store for (*Holds*). A request past it is `Regions` and waits. The
    count compared is the one at the poll's start, a finished diff not yet taken back
    among it, and one for each load the poll has started. `StreamStats::resident_peak` is
    the highest it came to: 41 over `field-500k`'s walk in `memory-m3`, where 36 regions
    are loaded at the most.
  - *A region's host bytes by tag*, `StreamBudget::region_bytes`, read through
    `StreamConfig::probe`. Under each tag, `live` is the probe's reading less the floor
    the driver sampled when it was built, and zero where the reading is below the floor;
    `limit` is `region_bytes[tag]` times the regions resident and one, and `u64::MAX`
    where the product is greater (`saturating_sub`, `saturating_mul`). A load starts
    only while `live <= limit` under every tag, so a tag whose budget is `u64::MAX`
    refuses nothing however many regions are resident. Otherwise `HostBytes`, naming the
    first tag over in `AllocTag::ALL`'s order with both numbers, and the request waits.
    The allocator charges a process and not a region, so the rule reads the regions' sum,
    and reads it when a load starts and at no other time: it brakes the next start and
    caps nothing a started load then takes. The region whose load is refused is the next
    to ask, not the one that grew; the baseline counts under `AllocTag::Asset` while its
    region is resident. A tag's bytes hold a part that does not grow with the regions, so
    the least budget that refuses no start is the greatest, over the states a start is
    tried in, of `live` over the regions resident and one, of which `memory-m3` records
    those at its settled readings; a start tried while assets decode meets more.
    With no probe the rule is not applied.
  - *Bytes of loads in flight*, and bytes resident: the store's
    (`lactose_asset_api::Budgets`), set by the binary on a background task where it
    builds the store. Their refusal reaches the driver as a hold's failure: `Store`.
  - *The GPU's capacities* are the renderer's (`SceneDesc`): `Scene`. The texture pool's two
    capacities carry headroom for a readmission. A released texture keeps its slot and its
    bytes until a later `open` (D172), so a region released and admitted again in one turn
    holds its own textures twice until then. `Textures` and `TextureBytes` are no lower than
    `memory-m3`'s high-water mark of each plus the largest region's own textures. No scene of
    milestone 3 has a texture, so the two pools hold the renderer's defaults (D194), and the
    first pack that has one sets them by the rule. A readmission refused for want of it leaves
    the region loaded and unheld, counts one `Scene` refusal, and is offered again in later
    turns, one refused region a turn (*The scene*). It is admitted in the first of its turns
    that finds the room, which the freeing of its old textures gives back unless a region
    offered before it has taken it: a more urgent one in that turn, or any in a turn between. A
    reload that moves several held regions' tables at once is outside the rule: a readmission
    may be refused then, and its region is offered again.
  - *When a refused request is tried again.* Every poll tries each waiting request, in
    *Order*. `Regions` starts at the first poll that finds room. `HostBytes` reads the
    probe again at each poll, since a reading falls for reasons the driver does not see.
    `Store` ended its load, and the store would refuse the same hold again while its
    charge stands, so the request starts again, from its first hold, only once the
    driver has *let something go*: once it has taken back the task of a release that
    can have lowered the charge the refusal met. Two kinds of release count. One is the
    release of a region's last holds, another's or the request's own from before the
    refused try: an unload's, or those of a load that was cancelled, that the sync point
    refused, or that failed otherwise than as `Store`.
    The other is the release of a wider hold that failed otherwise than for the store's
    memory. A release counts when its task is taken back in the poll that started the
    refused hold's task or in a later one: one that ended before the refused hold was
    asked for had freed what it freed already. The request starts at the first poll
    called after the driver has taken back such a release and the release of the
    refused load's own holds. A release that freed too little starts one try, which the
    store refuses and the driver does not report again. The new try's holds are new
    holds, `Pending` while what they retry is in flight (*Failures*, *A retry*).
  - *A refused try's part charge.* A try the store refuses for memory holds a part of
    its charge from its first accepted load until its release: a region's baseline,
    where the store refused the region's own set. A request whose try met that charge
    can have been refused by it alone, and the release that gives it back is none that
    counts above. So the request is owed a try, once. A *refused try* is a region's load
    that ended as `Store`, or a wider hold that failed with `ResourceExhausted`, from
    the start of its first hold's task to the poll that takes back the release of its
    holds. Two *overlap* when each began before the other's release was taken back.
    - A `Store` request whose last try overlapped a refused try of another region's is
      *owed a try*: one, however many it overlapped, and from the last of them. The
      request *comes to be owed* at the poll that takes back the last of the releases
      of the refused tries that try overlapped and of its own holds. A try made after
      the first of those releases alone would meet the part charge of the others.
    - Owed tries start one at a time, each from its request's first hold, in the order
      their requests came to be owed: the earlier poll first and, among the requests one
      poll left owed, in *Order* as the poll that starts the try finds it. A try starts
      at the first poll, called after the one that left its request owed, that finds no
      other request's owed try in flight: the one before it has its bundle built, or has
      ended and had its release taken back.
    - A request owed again, its owed try having overlapped a refused try, comes to be
      owed at a later poll and so starts behind every request already owed. *Order*
      alone would not do: a more urgent request refused at every try would start again
      ahead of a less urgent one each time, and that one would wait without end.
    - A try that overlapped no refused try is owed nothing, and its request waits as
      above.

    So two regions the store refused together are tried again one after the other, and
    the second finds what room the first left: a region that fits is not kept out by
    the part charge of one that does not. Neither starts the other's again, since no
    two owed tries overlap. An owed try can still overlap a refused try that a new
    request or a release that counts started, or a refused wider hold, and is then owed
    again by the same rule, behind the requests already owed. Every owed try answers to
    one of those, and each of those gives any one waiting request at most one. An owed
    try waits for each of the tries ahead of it for as long as that one's load takes,
    and for none of them twice. Under `Lockstep` the store refuses nothing for memory,
    and none of this runs.
  - *What does not start it.*
    - The release of holds the store refused for memory, as a release that counts: the
      request's own, another region's load that ended as `Store`, a wider hold that
      failed with `ResourceExhausted`. Such a release gives back only what its own try
      charged after that try began, a region's baseline among it. Counted, it would
      start the same refusal again at every poll: for one region by its own release,
      and for two by each other's. What it owes a request that met its part charge is
      the one try above, and no more. So the store's `unloaded` and `cancelled`
      counters are not the trigger either, since such a release moves them.
    - A hold released because another took its place (*Holds*): its successor keeps
      everything it kept.
    - What the driver does not see: memory that a holder outside the driver lets go, or
      that `set_budgets` adds.

    A `Store` request waits through those until the driver next lets something go, or
    until a `Cancel` and a new `Load`, which are a new request. At milestone 3 no holder
    outside the driver releases anything (*The remote client*) and a binary sets the
    store's budgets once, where it builds the store ("Not in this crate yet").

    *The worst case* is a release that counts at every step: a resident that names a
    missing asset at each tick widens its region's set, and each wider hold fails as
    `NotFound` and is released. Every waiting `Store` request then makes one try a
    step, and each of those tries can leave each other waiting request owed one more,
    made one at a time (*A refused try's part charge*). The store refuses them and the
    driver reports none again. That cost is bounded by the step rate and is no loop: a
    try starts only on a release the driver made for another reason, or, once, on the
    end of a refused try it overlapped.
  - *When a refusal is reported.* When it arises, and again only when its variant, its
    tag or its kind changes while the request stands: a `HostBytes` whose numbers alone
    moved is not reported twice.
  - The driver unloads nothing to make room: under `Anchored` the policy alone unloads, one
    region a tick. A region on its way out is resident until then and through its diff, so a
    request refused for the count waits a tick for each region that has to go first. Such a
    wait ends: a tick lets a region go for as long as there is one nothing keeps, and none is
    let loose by a wait. What stands is a refusal of more regions than the number, all kept.
    `StreamBudget::UNBOUNDED` refuses nothing.
  - *The numbers* are D194's, each a constant beside its type, and a binary sets every one:
    `StreamBudget::ONE_ANCHOR`, the driver's; `Budgets::STREAMED` of `lactose-asset-api`, the
    store's; `REGION_COLLISION_BYTES` of `lactose-physics-api`, a region's collision.
    `WorldConfig::budgeted` sets the first and the last with the binary's probe, and
    `HeadlessConfig::budgets` carries the second. They are one anchor's: at a jump it has 61
    regions resident, the 36 it keeps on a walk with the 25 about where it lands, which is
    under its `regions`. That is so by either way there is to jump, a `StreamingTarget` until
    the ring is loaded and then the move, or a leave with a join elsewhere. It passes the
    number only where it crosses a border or jumps again while the jump is under way: a region
    refused then loads as those behind it leave. A second jump begun as the first ends has 22
    of its 25 regions refused, and the last of them starts once 22 of the 36 have left, a
    tick each. The headless binary, which
    admits one player, is given the same numbers.
  - *A server's numbers* are `StreamBudget::THIRTY_TWO_ANCHORS`, which a server that admits
    thirty-two players sets as `WorldConfig::stream`'s `budget` after `budgeted`. Each is from
    a figure of the measurement `server-regions` (`docs/results/README.md`), read over
    `field-500k` on an Apple M1 in the lane that made it, as steering for the record. Two
    paces are read, both in a process that holds the foreground task role. At a server's own,
    asleep between its ticks, most steps run on an efficiency core at about 1 GHz, and one
    that runs on a performance core mostly finds it clocked down to about the same. The system
    decides that and may decide otherwise: of five runs of the same measurement one had its
    steps on a performance core at 3.0 GHz to the end, and one until its routes had begun.
    What is said here of a server's own pace is of the slow clock. On a busy core, kept
    turning between the ticks, every step runs on a performance core at 3.0 GHz:
    - `regions` is 144, the whole of a grid of twelve regions a side. Players apart hold all
      of it (`routes.apart.regions_most`), and a grid of that size is refused none of it
      however they stand. A region resident costs a server 142 KB of host memory, 108 KB
      `Untagged` and 34 KB `Asset`, and of a step 2.2 µs on a busy core and 14 µs at the
      server's own pace: 0.3 and 2.0 ms for all of them. It is a grid's number more than a
      player's: on a wider one thirty-two players apart keep up to 36 each, 1,152, whose share
      of a step is 2.5 ms on a busy core and the whole tick at the server's own pace, so a
      wider world reads it again first.
    - `region_bytes` keeps one anchor's 8 MiB of `AllocTag::Asset`, and no other tag has a
      share. The share is asked as a load starts, of what is live by the regions resident and
      one. At no start of the measurement was that over 40 KB (`least_share_a_region`), since
      content that many regions hold is spread over them. It is most with few regions in and
      much content alive, which is the first player back after everyone has left: until the
      content of those who left is freed, more than 8 MiB of it in all refuses that player's
      first region, once and as a value, and the region loads when it is.
    - `entering` stays one a step. The step that takes a region in is 1.4 ms at the median on
      a busy core and 4.6 on the routes at the server's own pace. Thirty-two players who join
      in one tick have the whole grid after 148 ticks. Each player's own region is asked for
      first and mostly enters among the first, but not always: 43 regions have been in before
      the last player's own. On the routes no region entered later than 22 ticks after it was
      asked for, where a player at 16 m a second takes 960 to cross one.
    - What leaves has no number here: the lifecycle lets one region go a tick
      (`crates/sim/README.md`, *One region a tick*), which is a count and no time. At the
      server's own pace that step is 3.8 ms at the median in a world of 36 regions and 6.0 in
      one of 120, 12.2 there at the worst, where six in one step were 10.9 and 12.4. On a busy
      core it is 1.0 and 1.9, where six were 2.2 and 2.7. In the larger world most of it is
      not the region's: what a region releases moves the store's generation, and the poll
      after that looks at the hold of every region loaded (*Looks*). Where the parts were
      timed, that was 3.9 of 6.5 ms, and the export and the unload 1.1. On the routes a region
      stayed 2 ticks at the median after nothing kept it and 12 at the most, and the whole
      grid leaves in 144.

    The store's `Budgets::STREAMED` is not raised with them. Its 96 MiB are 699 KB of cooked
    content for each of 144 regions, and `field-500k`'s are 26. Content whose regions all
    carry the 1 MiB of collision `REGION_COLLISION_BYTES` allows passes it at 96 regions, and
    the store then refuses the rest (`StreamRefusal::Store`).
  - *A recorded session's.* It is a `Lockstep` world with no probe, which every build of a
    world refuses otherwise (`InvalidData`, *Determinism*), over a store whose memory is
    unbounded. So `resident_bytes` and `region_bytes` do not hold in it, and `entering` does
    not either, since a wait's poll takes in every region. What may hold is a function of what
    it simulates: `regions`, the store's window, and `region_collision_bytes`, which is an
    input to the simulation and the same for every peer. No session SOUR records sets one.
  - *What the numbers are held to.* A `regions` budget no smaller than the regions one anchor
    keeps loaded, or that anchor's ring stays part loaded for as long as it stays. The store's
    memory budget unbounded in every `Lockstep` session (*Determinism*), so that its number for
    that budget is enforced under `Free`, the pace of every binary, and no recorded session
    runs inside it. The texture pool's headroom above. And two things no budget of the driver's
    counts: the bytes of the sections a session carries unread from its save
    (`StoredRegion::Section`), which are host memory from `load` until each region is wanted;
    and the records of every region the session has unloaded (`StoredRegion::Records`), which
    it keeps until that region's load is accepted.
- **Priority.** `load_priority` maps the urgency the lifecycle reports
  (`RegionLifecycle::urgency`) to the store's `LoadPriority`. After each step the driver
  reads the urgency of each region that waits or is loading and calls `urgency`; a mapped
  value that rose is a second hold and then a release of the first (*Holds*), a value
  that fell is left. A priority orders the store's starts. It decides no tick's contents
  under `Lockstep` (*Determinism*).
- **An unload is the save's code path** (architecture section 15.2). The lifecycle
  exports a region at the sync point of the tick that unloads it, one a tick under
  `Anchored`. After that step
  `unloaded(export)` starts `RegionRecords::from_export(&export, &baseline, &schemas)` on
  a background task, against the baseline the region loaded over, which the region's hold
  keeps resident. When the task resolves the records are kept as `StoredRegion::Records`
  with the table the region had; then, and not before, the region's holds are released,
  on a background task. Released first, the store would unload the baseline while the
  diff still reads it through its handle: a handle keeps its content alive (D173), so
  those bytes would be alive and charged to no budget for as long as the diff ran. Until
  the records are kept the driver is not `settled`, a request for the region does not
  start and a save point waits, so the region's records are read by no one before they
  are whole, and every reader sees the export of that one tick. A diff that fails loses
  the region's saved state: the next `poll` returns the error and the server ends, gone,
  as a failed diff ends it today. The function is the one a save point runs for a loaded
  region, so an unloaded region's section and a saved region's are the same bytes for the
  same rows.
  - *A region loaded again before its records are kept.* One sync point can unload a
    region and load it again: under `Directed`, a frame that names the region in
    `TickInput::unloaded` and carries a caller's bundle for it, a resync. `accepted`
    then follows that export's `unloaded` (the order of "What `stream-impl` changes"),
    and finds the diff running. The rule is by diff: every diff of a region that is
    running when `accepted` is called for the region is *superseded*, there and for
    good, and a superseded diff's records are dropped when it ends and never kept,
    whatever is loaded then. The frame replaced the state the diff reads: `stored`
    never holds a loaded region, the world's rows are the region's saved state, and a
    save point diffs them as it does any loaded region's, so the region is written
    once. It is not decided by what is loaded when the diff ends. Under `Free` a
    second frame can unload the region again while the first diff still runs; the two
    diffs then end in either order, and the first one's records, of the state before
    the resync, are dropped in both. A region has at most one diff that is not
    superseded, since two unloads of it have an `accepted` between them. The release
    of the holds the unloaded region had goes on after a superseded diff as it does
    after records are kept, and the driver is not `settled` until it has returned. A
    superseded diff that fails loses nothing: it is logged at `warn`, the release goes
    on all the same, and the server does too.
- **Saves** (`crates/persist/README.md`, "Streaming"). `load` reads the front of the
  file: `Container::index_len` and `index`, `ContainerIndex::binds` for the saved world's
  binds, and `Container::carry` for every entry, which checks each section's length and
  hash and decompresses nothing. It fetches no baseline.
  - *What is stored.* `Streamer::stored` is the saved state of every region the world has
    not loaded. It changes at two points and no other. A region leaves it at `accepted`,
    after the step whose sync point loaded the region. A region enters it when its
    unload's records are kept. A load reads the stored state and changes nothing of it,
    so a request, a load in progress, a `Cancel`, a load that failed, a bundle in a frame
    that has not stepped and a bundle the world refused all leave it as it was: a
    `Section` stays the `Section` the file gave, byte for byte.
  - *A save point waits for the unloads' diffs alone.* It takes the diffs that have
    ended and awaits the others by their tasks' handles, the superseded among them. It
    keeps the records of each diff that no `accepted` superseded and drops the records
    of each that one did (*An unload is the save's code path*), whichever order they
    ended in, so a region loaded again is written from the world's rows and a region
    unloaded again from its last unload's records. Keeping a diff's records, or
    dropping them, is one act wherever it is done, so the save point also starts that
    region's release, on a background task as a poll would have, and does not await it:
    the next poll takes the release's task back. It does not wait for `settled`: it polls no
    frame, starts and ends no load, looks at no hold and moves no bundle. So a save
    made while a load is in flight returns without it, and that region's stored state
    is in the file.
  - Then it writes: for each loaded region its export diffed, as today; for each
    `StoredRegion::Records` its records; each with the region's table
    (`RegionRecords::encode_section_with`); and each `StoredRegion::Section` as it is.
    `Container::check_sections` runs over the records the session holds. A journal's
    `Checkpoint::binds` is `Container::binds` over the sections written.
  - A section that cannot load is found when its region is wanted, as
    `StreamRefusal::Load` for that region alone, or as the world's `LoadFailure`, which the
    server gives the policy as `Source::Section` ("Saves and loads", *A section that cannot
    load*); before D175 `load` found it before any world existed.
- **The cooked-home check.** `load` no longer finds a cooked entity that one section
  spawns from the baseline while its home region, with no section in the file, still has
  it as a row: that takes every baseline of the layout. The world refuses the second of
  the two regions when it loads (`LoadFailure`); `refused` ends that load, and the region
  is not offered again while the request stands. A region with a section is then told to
  the policy as `Source::Section`.
- **A start from a save.** `build_server` gives the driver the saved world's regions as
  its stored state and requests, at `RegionUrgency::PINNED`, each saved pinned region
  under `Anchored` and every saved region under `Directed`. The first step that runs the
  simulation waits for the driver to be `settled`, under either pace and inside
  `SETTLE_LIMIT`, so those regions enter with the first tick after the save as they would
  have stepped on unsaved. Where one of them has not entered, refused or failed, the step
  fails, the server kept and nothing stepped, with the kind of the lowest such region's
  refusal (`ResourceExhausted` for a budget's, `Unsupported` for `Loader`, `Load`'s own),
  and the next attempt is the first step again: a world started from a save does not step
  without the bundle of each region the save had loaded, and what `load` refused before any
  world existed is refused here now. A bundle that entered and that the world refuses at the
  sync point fails no step ("Saves and loads", *A section that cannot load*, *The
  exception*). This replaces three milestone 1 rules
  (verification, the row on the store's frame-entry rule): no kept region loads `Frozen`
  with no table to wait for one; a pinned saved region's table need not be published
  before the build, only before the first step ends its wait; and the server still
  answers a stored region's `Load` itself, now with a table always.
- **A caller's bundles** (`Directed`; "Saves and loads"). A frame may carry bundles of
  the caller's own in `TickInput::loaded`, with a table or with none, as before D175.
  - `poll` leaves an entry it did not put there as it is unless the driver stores the
    region. Then the entry is replaced by the stored state, the entry lending its mode,
    its baseline and its table. The replacement is built in that poll, on the task that
    drives the frame, as `Server::step` builds it today: `EncodedSection::decode` where
    the stored state is a section, `Loader::stage(&records, &entry.baseline)`, then
    `Loader::bundle(&staged.records, entry.baseline, entry.mode, entry.assets)`, the
    table as the entry has it, `None` included. So a `Directed` session's frames and
    hashes are what they were before D175.
  - The driver takes no hold for such a region, stages no set for it and does not widen
    its table: a caller that carries its own bundles answers for their tables. Holding no
    table for it, the driver offers it to no scene.
  - A stored state that does not decode, stage or bundle is `StreamRefusal::Load`: the
    entry leaves the frame and the stored state is kept. Before D175 that case was a
    `LoadFailure` in `LifecycleFailures::loads`.
  - An entry for a region the driver is loading itself ends that load first, as `cancel`
    does: the caller's bundle is the one the frame carries.
  - An entry for a region whose unload's diff is still running waits for the records:
    `poll` takes it out of the frame, and the first poll that finds the records kept,
    which is the poll that keeps them unless a save point did, builds its replacement
    and puts it into the frame that poll was given. The driver is not `settled` while an
    entry waits so. Under `Lockstep` the replacement therefore enters the frame the
    entry came in, the step having waited; under `Free` it is a later one, so a test
    that names the tick a region loads at runs `Lockstep`.
  - After the step `accepted` or `refused` is called for the entry as for any bundle.
- **The scene** (D172; `crates/renderer/README.md`, "Arrival and departure" and "The
  scene's concurrency"). The world never waits for the scene: a region enters a tick when
  its set is pinned, and is offered to the scene afterwards, in the scene's turn. Nothing
  a turn records is read by `poll`, by `settled` or by a budget, so the scene decides
  nothing a frame holds.
  - *The scene's turn* is one step more in `Shown::frame`, between its steps 3 and 4, in
    a frame that draws: `Streamer::sync_scene(&mut *render)`, called by the task that
    drives the frame. There the last render task has been taken back, so the frame
    before is submitted or torn; `open` has answered `Ready`, so a region is open; and no
    pass of extract has begun. That is where `Renderer::prepare` could be called, which is
    where D172 allows `admit` and `release`, and each takes effect at this frame's
    `prepare`. The task that drives the frame owns the render side by value there, so
    the turn cannot run beside the render task's `draw`, whose `prepare` it is, nor
    beside a pass, which step 4 starts afterwards. That ownership, a move and a `&mut`,
    is the whole rule; there is no lock. A frame that waits, is busy or is hidden has no
    turn, and its regions are offered in the next frame that draws; a scene behind a
    hidden window keeps what it held when it was hidden and is given nothing more.
  - *What the driver decides from.* For each region the scene holds, the driver keeps the
    `PinnedTable` it gave. Each loaded region has a current table: the one it entered
    with, or the latest that went into `TickInput::assets` for it. A turn is decided from
    those two alone, before any call that could be refused; the scene is asked nothing
    but its `epoch`. A region is loaded, for the scene, from its `accepted` to its
    `unloaded`: it is offered only after the tick that loaded it, so its overlay is
    applied before any static instance of it is uploaded (architecture section 9.3). Two
    tables *disagree* when they name one asset at two versions. The renderer holds an
    asset once and refuses, with `VersionMismatch`, an arrival whose table disagrees with
    a region it holds (D172), so the driver never makes such a call.
  - *A turn, in order.*
    1. `RegionScene::epoch` is read. When it has moved, or when the driver holds no epoch
       of this scene, which is so before a world's first turn and after `show_again` gave
       the world a new render side ("Recovery"), the scene holds nothing: the driver
       forgets what it gave. Nothing is loaded twice and the store is not asked.
    2. Every region the scene holds that is no longer loaded is released.
    3. Each held region whose current table is not the table the scene was given either
       *moves* or is *held back*. It is held back when its current table disagrees with
       the current table of another held region, or with the table the scene was given
       for a region that is held back; the second half is applied until it holds back no
       further region, which ends, since it only ever adds one. A region held back is not
       released. The scene holds it and draws it whole at the table it was given, and
       the turn reports `StreamRefusal::Scene` (`VersionMismatch`) for it, once.
    4. Every region that moves is released, all of them before any is admitted, and each
       is then admitted with its current table, in *Order*. No frame is prepared between
       a region's release and its admit. By step 3 a moved region's table agrees with
       every table the scene then holds, so only a pool, or the table itself, can refuse
       it.
    5. Loaded regions the scene does not hold are admitted, each with its current table,
       `PinnedTable::handles()`, the set whole and closed under dependencies as the store
       pinned it. The turn's candidates are every such region never offered to this scene
       at its current table and, of those a pool refused in an earlier turn, one: the one
       whose last refusal is the oldest, and of several refused in one turn the first in
       *Order*, among those whose current table disagrees with no table the scene holds
       when the step begins. A pool-refused region whose table disagrees with one then
       is passed over for that choice, which goes to the next oldest: it keeps the age
       of its refusal, and the turn reports `Scene` (`VersionMismatch`) for it, once. The
       candidates are offered together, in *Order*: a refused region is offered ahead of
       every less urgent arrival of its turn, and a full pool costs one `admit` a frame
       beyond the arrivals'. A candidate whose current table disagrees with a table the
       scene holds at that point is passed over with no call: `Scene`
       (`VersionMismatch`), once. Where that is the turn's pool-refused candidate, an
       arrival admitted ahead of it having brought the other version, the turn offers no
       other in its place.
  - *A refusal is that region's alone*, is reported once, and leaves the region loaded
    and stepping. What follows depends on its kind.
    - `ResourceExhausted`: a pool is full. A refusal is whole (D172), so the scene holds
      nothing of the region. It is offered again as step 5 says: in its turn among the
      regions a pool refused, one a turn, and in *Order* among that turn's candidates.
      A turn whose step 5 begins with its table in disagreement with one the scene
      holds is not its turn: the next oldest takes it.
    - `VersionMismatch`: the driver's own, with no call. The region is offered, or moves,
      in the first turn its table disagrees with none: when the other region's table has
      moved too, or that region has left. A region a pool had refused before that is
      offered in its turn among the pool's, by the age of that refusal.
    - Any other kind (`InvalidData`, `Unsupported`): `admit` refused the table itself,
      and would again. The region is not offered until its table moves or the scene is
      made anew.
    The driver never admits a region with an older table than its current one: a region
    is in the scene at the table it was given, or not at all.
  - *What the scene draws meanwhile.* Of a region held back: everything, at the table it
    was given, so a resident's asset beyond that table, or a reloaded version, is not in
    the scene until the region moves. Of a region that moved: the renderer queues again
    the bytes of each asset of its table that no other held region names, so the region's
    own static instances are undrawn until frames have carried them again, and what it
    shares with a held region stays drawn. Of a region refused: nothing of its own; an
    asset another held region names stays drawn for that region.
  - *Why no turn repeats.* A region is released only in a turn that admits it at once
    with a table the scene's other regions agree with, so no turn releases a region to
    have a version refuse it, and a region held back costs no call at all. Two regions
    that share an asset and whose tables move at different polls: at the turn after the
    first move that region is held back, drawn, at its older table; once the second
    region's hold has answered at the store's newer state its table names the same
    version, the two agree, and both move in one turn. Tables disagree only between a
    publication and the look that follows it at every hold that names the asset; the
    looks of *Looks* end that, with no call on the scene.
  - *A readmission's room.* A region that moves is released and admitted in one turn, and the
    renderer frees a released texture's slot and bytes only at the first `open` after every
    frame that listed the slot has reached its point; an arrival of the same texture meanwhile
    takes another slot and another image (D172). So in that turn the scene's `Textures` and
    `TextureBytes` pools hold the region's own textures twice. Where they have no room for
    that, the admit is refused for the pool (`ResourceExhausted`) and the scene holds nothing
    of the region until a later turn admits it, the turn after that `open` at the earliest; its
    own static instances are undrawn for those frames and for the frames that then carry them.
    Buffer ranges are freed at the release and need no second room. The room is a budget's to
    give and no condition of correctness: the two pools' headroom rule is *Budgets*', and
    without the room a move costs a longer gap and one `Scene` refusal. It does not by itself
    keep the region out: the region is a candidate again in its turn (step 5), ahead of every
    less urgent arrival of that turn, and is admitted in the first such turn that finds the
    room. Room that a region offered before it has taken is a full pool's refusal, as any
    region's is. The entry that would take the release out of a move, an arrival that extends a
    held region, is no lane's in milestone 3 ("Not in this crate yet").
  - An admission's time is the frame's: `admit` writes no buffer and waits for nothing,
    and makes an image for each texture new to the scene (D172). A turn admits every
    region it owes. What that costs is counted: `StreamStats::turn_longest` is the
    longest turn on the frame's task, `admitted_bytes` sums what each `admit` returned,
    the bytes the arrival queued, and `readmitted` and `readmitted_bytes` are the part
    that followed a moved table. `memory-m3` records what that costs on a device: the
    scene's longest turn, the bytes a readmission queues again and the frames its
    region's static instances go undrawn, which the renderer's `RegionStatus::pending`
    shows, with the ring full. `stream-impl` proves the same counts over the renderer on
    null ("Proof for D175"). `scene-frame` has no streaming and `region-cycle` no scene
    (verification, the row on a readmission's cost).
  - A region's collision is nothing the driver calls (D174): the table the region
    enters with is the whole input, and the physics sync point of that tick binds it.
- **Threads, and what each owns.** The task that drives the frame owns the `Streamer`
  inside its `Server`, calls every method of it, and makes the store's lookups
  (`generation`, `pinned`, `newest`, and `stats` in a `Lockstep` wait). Background
  workers run the store's steps and the pure work, one task for each, whose result comes
  back through the task's join handle; `poll` looks at a handle and never awaits one.
  One piece of pure work is the exception, and only under `Directed`: the replacement
  of a caller's entry for a region the driver stores is decoded, staged and bundled in
  `poll`, on the frame's task, as `Server::step` built it before D175 (*A caller's
  bundles*), so that the entry enters the frame it came in. The store's own workers and
  the IO pool decode and read (D173). What crosses threads: into a task, `Arc`s of
  immutable values
  (a baseline, records, a section, the schema table, the migrations), the
  `Arc<dyn AssetResidency>`, an `AssetSet`, a `HoldId`, an export by value; out of a
  task, a `HoldId`, a `StagedRegion`, a `RegionBundle`, a `RegionRecords` or an error, by
  value. Nothing mutable is shared, and the driver adds no lock, atomic or channel. A
  hold's name exists in one place at a time: the task that takes it, then the driver's
  entry for the region, then the task that releases it (*Holds*). The last reference to
  large content is dropped off the frame's task. The bundle of a region that is let go
  while it waits to enter, whose rows are the region's, an unloaded region's baseline, and at
  the driver's end its tables, its baselines and its `Arc` of the store, move into the
  task that releases. A table a later one replaced cannot go at once: the world holds a
  clone of it until the sync point of the step that carries its successor, and drops
  that clone there, on the frame's task. A step that fails before its sync point drops
  nothing: the world still holds the older table, and the server hands what the polls
  put into that frame to the next step's (*The wait's bound*). So the driver keeps a
  replaced table until the first poll that finds in its `input`, at the poll's start and
  before it adds an entry, no `assets` entry the driver made for the table's region.
  `assets` holds one entry a region, and the driver's leaves a frame in two ways. A sync
  point takes it, and drops the world's clone of the replaced table there; a failed step
  leaves it in `input`. Or the driver replaces it in a frame that has not stepped, with a
  second later table for the region: the new entry stands in its place from that poll, so
  the wait passes to it, and the table the world still holds stays kept. At that first
  poll the driver moves the replaced table into a background task, where the drop is the
  last. The table of an entry the driver replaced never reached the world: the driver
  takes it out of `input` and moves it into a background task in the poll that replaces
  it. The clone the driver keeps of the table a scene was given goes the same way when
  the region moves from it or leaves the scene: the driver drops no table on the frame's
  task. At the driver's end the rule is kept for the driver's clones alone. The task that
  releases is given them with the names, and drops the tables and the baselines after its
  last release and the store's `Arc` after those. The world holds its own clone of each
  loaded region's table and is dropped by whoever ends the server; nothing orders that
  drop against the task, so which of the two drops a table last is not stated, and no
  frame follows either.
- **Determinism** (architecture sections 8.1 and 8.2). A region's entry and its unload
  happen at a tick boundary and are recorded state: the bundle in `TickInput::loaded`,
  the table in `TickInput::assets`, the failure in `TickInput::failures`, the lifecycle's
  export, each keyed by `RegionId` and holding rows by `StableKey`. The hash therefore
  sees which regions are loaded, their modes, seeds, tables and rows, and through them
  the tick each arrival and each unload took effect. It never sees a `HoldId`, a
  `LoadPriority`, a budget's gauge, a counter, the generation, the order in which loads
  or tasks ended inside the wait for a frame, or which thread ran anything: none of them
  is in a frame.
  - Under `StreamPace::Free` the tick a region enters depends on the machine: on when its
    bundle is ready, and on how many more urgent ones wait with it (*What a step takes
    in*). The frames are then the session's recorded input, and a replay of the journal's
    frames reproduces the session with no streaming driver, fetching the tables and the
    baselines the journal names from a store, by version and by content hash.
  - Under `StreamPace::Lockstep` a step waits for `settled`, polling into the one frame.
    `settled` holds once no request waits that the next poll would start, every load
    that began has put its bundle into a frame or has ended, every hold answered `Ready`
    or `Failed` at its last look with that answer in a frame, every unload's records are
    kept, or dropped for a superseded diff (*An unload is the save's code path*), no
    caller's entry waits for an unload's records (*A caller's bundles*), and no task of
    the driver's is in flight, a release among them; so a widened set's table, too,
    enters with the tick after the one that reported the resident. Between two polls of
    the wait the step sleeps a millisecond on the executor's timer
    (`Executor::sleep_until`): the store gives a driver a generation to read and nothing
    that wakes it (D173), and a session that waits so is not paced. The wait also wakes
    when a task of the driver's own ends: it polls those handles with its own waker and
    races them against the timer, and a poll that spawns a task wakes that waker once, so
    the wait polls again at once and the new task's handle is in the race. Only the
    store's publications wait out a timer round.
  - *What the wait makes of its polls.* A frame holds maps, `poll` starts requests in
    *Order* and works regions in ascending `RegionId` order, and a failure is acted on
    only when it is final (*Failures*). When the wait ends, the step sorts the failures
    its polls added to `TickInput::failures` by asset ID, then version with none first,
    then the kind's code, behind the caller's own entries, which keep their order; and it
    sorts the refusals it reports by region. So the frame a step runs with, and what the
    step reports, are a function of the requests made and the content, not of the order
    work ended in: two sessions whose IO ends in different orders run the same frames
    and hash equal. A refusal is recorded like the arrival it withholds. With
    `probe: None`, which request a full `regions` budget refuses is a function of the
    world's own state (`RegionUrgency`, then `RegionId`); a session inside its budgets
    never reads a priority at all. A SOUR session runs `Lockstep` with no probe.
  - *What `Lockstep` asks of the store.* A `Lockstep` session has two preconditions,
    which are the binary's to meet.
    1. The store's index is fixed before anything is asked of the store: no `mount`
       and no `retire` after the store's first `request`, `request_newest` or `hold`,
       whoever makes it. While a version the index newly names is loading, a hold
       answers `Ready` with the table it has, and a change of the index moves no
       generation by itself (D173), so `settled` cannot see that load coming and the
       tick its table enters would follow the machine. The session's first hold is too
       late a mark: an asset that a request made current before a mount renamed it is
       `Ready` at the older version for the first hold that names it, and then at the
       newer. `Headless::start` awaits every mount before it asks the store for
       anything, the layout included, and before it builds the world.
    2. The store's memory budget refuses nothing (`MemoryBudget::UNBOUNDED`, as a store
       starts with), which `StreamConfig::check_store` asks of whoever makes the store:
       the store refuses by the order calls reach its lock, which follows thread timing,
       the driver's `hold` calls running on background tasks. The IO window may be set,
       since at a load's acceptance it refuses by the load's size alone and otherwise
       only orders starts. It is set before the session's first hold and not changed
       during it: a window made smaller refuses the loads that wait to start and are
       larger than it, and none that has started (D173, "Setting the budgets"), so what
       a change refuses would follow which loads had started.

    SOUR's sessions run so. Of the budgets a recorded session can therefore hold a
    `Regions` refusal alone. `HostBytes` needs a probe, and `build_server` and
    `build_shown` refuse a `Lockstep` world that has one (`InvalidData`), since what the
    process holds is the allocator's and the machine's. That refusal and the store's for
    memory are provoked under `Free`: `the_region_budget_refuses_by_tag` and
    `a_stores_refusal_is_reported_once_and_tried_again` record no hash under SOUR, and
    assert the value, the counter, the one report and the retry. The directory watch
    (milestone 5) mounts and retires in a running session and so will run under `Free`
    alone. Criterion 4, criterion 5(a) and `collision-impl`'s recorded session run
    `Lockstep` within both preconditions.

    `Headless::start` and the client's `run`, which make the store of a world, refuse a
    `Lockstep` world a finite memory budget before they start it (`InvalidData`,
    `StreamConfig::check_store`). That holds for the store each builds, as it builds it, and
    is no promise for every `CookedWorld`: a session over a store its caller made and that
    breaks either precondition is not refused at its start. It runs and waits as before, and
    its frames are then its recorded input, as under `Free`: the claim is lost, and nothing
    else. The driver cannot refuse it there: it sees a store through D173's traits, which
    give no lookup of the budgets or of the index.

    *What the wait checks.* A broken precondition can leave a mark, and each `Lockstep`
    step's wait looks for both (`stream-impl` builds it, in the crate-private wait of
    `Server::step`).
    - *The second precondition.* The driver reads `ResidencyStats::refused_resident`
      when it is built, and each wait reads it once more: one `stats` a step. A reading
      above the first is a load the memory budget refused during the session, whoever
      asked for it, and `StreamStats::lockstep_memory_refusals` is the difference.
    - *The first.* A later table from a loaded region's own hold (*Later tables*) was
      asked for by nobody: over an index fixed before anything was asked of the store,
      a hold's table never changes, and a widening's table comes from its wider hold.
      So the index moved after the store's first request or hold.
      `StreamStats::lockstep_unasked_tables` counts each such table, and the driver
      counts it where it takes the table, in a poll.

    When either counter has risen at the end of a wait, the wait logs once at `error`
    under the crate's `LOG_TARGET`, naming the precondition and the region or the
    count, and then `debug_assert!`s that it had not risen. So a test, which is built
    with debug assertions, fails at that step, and a release build goes on with the
    log, the counter and the claim lost. How the test fails follows who drives the
    step. Where `Server::step` is driven on the caller's own thread, as `Headless::step`
    drives it through `Executor::block_on`, the assertion's panic unwinds to the caller
    and a test can expect it. Where the step runs inside a task of the executor, as
    under `Headless::run`, a panic aborts the process (`crates/task/README.md`, the
    abort-on-unwind guard): the test fails, and none can expect the panic. So the test
    of these checks drives `Server::step` as `Headless::step` does, under `Executor::block_on`
    on its own thread, over a server that `build_server` made on a store the test holds.
    `Headless::start` refuses the memory budget and gives no way to its store, so
    neither precondition can be broken through a `Headless`. Both counters stay zero under `Free`,
    where neither is read or counted. The checks see what happened and not what could: a
    mount that renames nothing a loaded region names, a memory budget that is set and
    has refused nothing, and a window changed while no load waited leave no mark, and
    a wider hold's table that names another version of an asset its region already had
    passes as the widening's. They decide nothing a frame holds.

    *A `Free` session records no hash under SOUR.* Nothing outside a test can hold that:
    SOUR's runner is given a test's name, its ticks and its hashes, and nothing of the
    world that made them. It is held where a test opens a recorder. Each helper of a
    test crate that calls `Session::recorder` for a world built through this crate
    asserts first that the world's `WorldConfig::stream.pace` is `Lockstep`:
    `tests/headless.rs`, `tests/cost.rs` and `tests/spike.rs` here, `tests/recorded.rs`
    in `lactose-app-client`, and each helper a lane adds. `stream-impl` owes the
    assertion in the helpers that exist when it adds the field, and its review looks for
    a recorder opened without one; a lane that adds a helper later owes the same line.
  - *The wait's bound.* One wait lasts at most `SETTLE_LIMIT`, sixty seconds. Past it the
    step fails with `ErrorKind::ResourceExhausted`, the server kept and nothing stepped,
    and the error's text names each region waited for and what its load waits on: a
    hold's task, a hold `Pending` since which generation, the stage or the bundle, an
    unload's diff, a release. (`lactose_core::ErrorKind` has no kind for a time limit,
    and `Cancelled` already means that the executor is going.) What the wait's polls had
    put into the frame, bundles, tables and failures, is kept by the server and goes
    first into the next step's frame, as a frame's queued input is handed back today; a
    later step waits again from where the driver stands. The bound is the first step's
    from a save as well. When the executor shuts down inside a wait, the sleep answers
    `Cancelled` and the step ends with it, the server gone, as any run does.
  - A shown world's hash is the headless world's ("Determinism of a shown world"): the
    scene decides nothing a frame holds.
- **Criterion 4's control** (decision 5.9). Decision 5.9 has the lane first find what the
  hash can see of a reload. Of the two findings it names, the first is not made and the
  second is, for two things. The test answers both in its content and its setup, which is
  5.9's remedy as far as a control can apply it, and says so.
  - The first finding is not made: a transient column's zeroing on reload does not reach
    the hash. The ECS zeroes every transient column and every transient region resource,
    of every region whatever its mode, at each input sync point, before the exclusive
    systems that load a frame's bundles; a streamed region loads only there, its
    transients stored zeroed; and a hash is taken at a tick's end. So at the tick of its
    reload a region that stayed loaded and one that just loaded hold the same zeros, and
    the tick's systems then write both alike. (A load between two ticks, hashed before
    the next sync point, does differ; that is section 15.5's in-place reload, not
    streaming's.)
  - The second is made: something of a region's own differs between the two sessions
    and reaches the hash.
    - Its asset table, which the hash folds. A reloaded region's is resolved from its
      baseline and its records; a region that stayed loaded has every widening of its
      history.
    - The solver's history, which the hash does not fold. The solver holds the region's
      bodies throughout in the control and loses and regains them in the streamed world,
      and its results follow every body it holds or held (architecture section 16;
      verification, the row on Rapier's determinism). That departs every body of the
      world, whether or not the region is stepped again.

    Derived columns, which a load rebuilds, are a function of hashed rows:
    `lactose-persist`'s reload test
    (`a_reload_in_place_a_fresh_process_and_an_untouched_twin_hash_equal`) holds a world
    reloaded in place to an untouched twin at every stepped tick.
  - *What the test fixes in answer*: five conditions, each its content or its setup.
    1. Each asset that widened the set is still named by a resident at the unload, as
       decision 5.9's migrated resident is.
    2. No asset is published at a new version between the unload and the reload, which
       `Lockstep` asks of the whole session (*Determinism*, the first precondition).
    3. No persistent region resource, and no field written in place, names an asset
       beyond the baseline's two sets: a save's reader sees both and the live reader
       sees neither (`crates/sim/README.md`, "Streaming", the one rule for which fields
       name a region's assets).
    4. Nothing of the region enters the physics backend: no body, no collider and no
       bound collision.
    5. The control's wider release radius keeps no other region loaded that the streamed
       world lets go, the hash folding which regions are loaded: the test's atlas holds
       no region the two policies treat differently at a tick it compares, and the test
       asserts that the two worlds' loaded regions (`World::regions`) are equal at each
       such tick before it compares the hashes.
  - The control is then decision 5.9's as written: the same rows, inputs, systems and
    store, `Lockstep`, under a `RegionPolicy` whose `release_radius` alone is wider, so
    that the region stays loaded and `Frozen` while the streamed world has it unloaded.
    Both sessions step the region again after its reload, from the same tick, with a
    system that writes its persistent columns. The two hashes, each the session's whole
    hash over every loaded region (`Simulation::hash`), are equal at two ticks: one after
    the reload at which the region is `Frozen` in both, and the session's last.
  - Not shown: a region with bodies, unloaded and reloaded, against a control that kept
    it. No lane of milestone 3 owes it (verification, the row on a streamed region's
    bodies).
- **The remote client.** `Client`'s fold reads the same store by its catalogue: a
  `Relevant` message's baseline is `RegionBaseline::lookup(&*cooked.store, hash)` and its
  table `PinnedTable::pin(&*cooked.store, &table)`, each after the request that starts
  its load (`request_newest`, `request`), made from a background task. `Pending` leaves
  the region out of the fold and is no error; `Failed` is `Source::Cooked`, as a `Cooked`
  error is today. Nothing of a `Client` world unloads store content at milestone 3: a
  hold on an exact table, and the hold of a player at a boundary, are milestone 4's
  (decision 5.10; D201: `crates/asset-api/README.md`, "Residency", *A hold on a
  table*, and "The session", *A region's content*, below).

**What `stream-impl` changes** (the signatures of this crate that D175 replaces; each is
a change to list, and each caller is in this repository)

| Item | Today | From `stream-impl` |
|---|---|---|
| `Cooked` | The trait a binary implements over in-memory content | Removed. `tests/headless.rs`, `tests/spike.rs` and `tests/proof/` cook their content into a store, or pass `CookedWorld::empty()` where their frames carry their own bundles |
| `load` | `load(game, container, cooked: &dyn Cooked) -> Result<SavedWorld>` | `load(game: &Game, container: &[u8]) -> Result<SavedWorld>`: the index, the binds and every section carried; no baseline |
| `SavedRegion` | `{ records, baseline }` | Removed; `StoredRegion` takes its place |
| `SavedWorld` | `regions: BTreeMap<RegionId, Arc<SavedRegion>>` | `regions: BTreeMap<RegionId, StoredRegion>`, and a new field `binds: BTreeMap<PredictionKey, NetId>`, which `build_server` gives the builder in place of `Loader::binds` over records it no longer holds |
| `WorldConfig` | Five fields | A sixth, `stream: StreamConfig`; `WorldConfig::headless()` and `shown()` set `StreamConfig::UNBOUNDED`, whose pace is `Free`. Every test of this crate that records under SOUR, or that names the tick a region loads or unloads at, sets `StreamPace::Lockstep`, and each helper that opens a SOUR recorder asserts it (*A `Free` session records no hash under SOUR*) |
| `build_server`, `build_shown`, `build_client` | Last content argument `cooked: Arc<dyn Cooked>` | `cooked: CookedWorld`, in the same position. `build_server` gives `Streamer::new` the executor it is built with |
| `HeadlessConfig`, `Headless::start` | `start(game, config, cooked)` | `HeadlessConfig` gains `packs: Option<PathBuf>`, a cooked directory; `start(game, config)` builds a `lactose_asset::Store` with `simulation_loaders()`, lists the directory with `lactose_asset::pack_set` on the IO pool it started, mounts every member in the set's order and awaits every `Mount` before it asks the store for anything, the layout's request included, and before it builds the world, waits for the layout on the starting thread and shuts the store down after the world. With `None` the world is built over `CookedWorld::empty()`. Where `config.world.regions` is `Anchored`, `start` replaces its atlas with `RegionAtlas::from_layout` of the layout it waited for and keeps its pinned set, since a caller writes the config before any layout is read. An `Anchored` world with no directory is refused as an empty atlas is (`InvalidData`). D194 adds `budgets: Budgets`, set on the store before it is mounted or asked for anything, and refused with a finite memory under `Lockstep` |
| `Server::kept` | `&BTreeMap<RegionId, Arc<SavedRegion>>` | `&BTreeMap<RegionId, StoredRegion>`: `Streamer::stored` |
| `Server::baseline` | From the server's own map | Unchanged in signature: `Streamer::baseline` |
| `Server`, new | | `Server::stream(&self) -> StreamStats` |
| `Server::step`, `Server::frame` | Answer a kept region's `Load` from `kept`; diff an unload inline | Before `Simulation::step`: `Streamer::poll`, once under `Free`, and under `Lockstep` (and at the first step from a save) until `settled` or `SETTLE_LIMIT`; then the failures the wait's polls added are sorted behind the caller's. A `Lockstep` wait also checks the two preconditions (*What the wait checks*). After the step, in this order: `unloaded` for each export of a region that was loaded when the step began; `accepted` or `refused` for each bundle of the frame; `unloaded` for each export of a region the step itself loaded; `cancel` and `request` for the lifecycle's requests, in their order; `urgency` for each region that waits or is loading; `widen` for each `take_resident_assets` entry. A step that fails before the simulation ran keeps what the driver put into its frame for the next step's. Signatures unchanged |
| `StepOutput`, `FrameOutput` | `requests`, `failures` | A new field on each, `refusals: Vec<StreamRefusal>`: what the step's polls reported, by region, and for one region as they arose. A stored region whose caller's bundle cannot be built is one of these (`Load`) and no longer a `LoadFailure` of `failures.loads` |
| `Server::save_point`, `Server::encode_save` | Records of every region | Wait for the unloads' diffs alone, by their handles, and never for `settled`; no poll, no load started or ended, no bundle moved. The records of each diff are kept, or dropped for a diff that `accepted` superseded, and that region's release is started and not awaited. Sections with tables; stored sections carried. Signatures unchanged |
| `Server::shutdown` | The world dropped, its solver threads waited for | The same, the driver dropped with the world: `Streamer`'s `Drop` releases every hold on every path a server is lost by (*Holds*), so `shutdown` adds no call and waits for no release |
| `RenderSide` | `Any + Send` | `Any + Send + RegionScene`: three methods more for `lactose-app-client`'s object and for `tests/shown.rs`'s. `admit` returns `Admission::bytes` |
| `Shown::frame`, `Shown::step` | Steps 1 to 6 | One step more, the scene's turn, between steps 3 and 4 of a frame that draws. `ShownOutput` gains `refusals: Vec<StreamRefusal>` for the scene's. Signatures unchanged |
| `Source::Cooked` | A `Cooked` call failed in the client's fold | A store lookup answered `Failed` there |

`stream-impl` also adds `lactose-asset` to this crate's dependencies, for
`RegionBaseline` and `Store`: a manifest and lock change, pushed alone (D125). The
facade changes no manifest.

**Saves and loads** (architecture sections 15.2, 15.3, 15.5 and 19; D129, D175, D201;
`crates/persist/README.md`; `crates/io/README.md`)

- The store. A server holds the saved state of every region that is not loaded, in
  `Server::kept`, which is the driver's `Streamer::stored`: a `StoredRegion::Section`, a
  section of the save the session started from, which nothing has read, or a
  `StoredRegion::Records`, the diff of an unload's export this process made. What enters it
  and what leaves it, and when, is "Streaming", *Saves*, *What is stored*, and *An unload is
  the save's code path*. No region is both loaded and kept, and no region a save or an
  unload produced is lost between saves: a diff that fails would lose one, so it ends the
  server with `ServerError::server` `None`, and a server that lacks a region is never handed
  back to be saved.
- Reloads from the store. A kept region's `Load` is the driver's ("Streaming", *A region's
  load*). A start from a save waits at its first step for every region it must load, every
  saved region under `Directed` and every saved pinned region under `Anchored` ("Streaming",
  *A start from a save*). A region unloaded through `TickInput::unloaded` comes back when a
  frame names it in `loaded` (next bullet).
- A frame's own `loaded` entry for a region the store holds loads the stored state: the
  entry lends its `mode`, its `baseline` and its `assets`, `None` included; its `overlay`,
  `resources` and `transient_resources` are dropped, and that is logged at `info`
  ("Streaming", *A caller's bundles*). A stored state that cannot be built is
  `StreamRefusal::Load` at that step, the entry dropped and the stored state kept. The rule
  is in that direction because a saved region must not be lost by a caller that loads it
  fresh, which under `Directed` is the only way to ask for it back; a reset to the cooked
  state is "Not in this crate yet".
- Binds (D142). A server built `Start::Loaded` starts with every bind of the save,
  `SavedWorld::binds`, which `build_server` hands to `SimulationBuilder::binds` beside the
  saved tick and counter, so the world holds the bind of every saved entity with a predicted
  origin before any region loads. From a file they are the block's, beside the index, and no
  section is read for them; from a save point they are those of the records and of the
  sections still carried, joined. A save writes an owner as its `NetId`, and a region loads
  to the bytes its export read only in a world that holds its owners' binds: without them a
  row whose owner resides in a region left in the store loads under the owner's `Net` key,
  where the server that saved holds its predicted origin, and the resumed world hashes apart
  from the one never saved until a player comes near enough for that region to load, which
  is the normal resume under `Anchored` (`crates/persist/README.md`, "Binds";
  `crates/sim/README.md`, "Saves and loads"). One prediction key bound to two `NetId`s, or
  one `NetId` to two keys, is `InvalidData`: of a file at `load`, before any world exists, of
  a live world at its save point, the server kept.
- `Server::save_point` is `Simulation::save_point`, by value, then one
  `WorkerClass::Background` task per exported region running
  `RegionRecords::from_export(&export, &baseline, &schemas)` with the region's
  `Server::baseline`, and beside them every kept region's stored state, shared: a
  `SavedWorld` at the save's tick holding every region, loaded or kept, and every bind.
  What it waits for is "Streaming", *Saves*. A loaded region with no recorded baseline (one
  created through `Simulation::world_mut`) is `NotFound`; a failed export or diff hands the
  server back unchanged. A `SavedWorld` is also what `load` produces and what
  `Start::Loaded` takes, so a save point can start a server with no file between.
- `Server::encode_save(executor, saved)` first runs `Container::check_sections` over the
  header and the records the session holds, on the calling thread, since `assemble` never
  reads them: a save with a runtime `NetId` at or above the counter, which the world's own
  export never holds since the world keeps its counter above every runtime `NetId` it is
  given (D142), or with one entity held by two regions, fails there with no task spawned.
  A carried section is not in that check, which would have to decode it. The save that wrote
  it checked it against that save's other regions; against this session's records a world's
  own exports hold nothing of it, since the world has had the file's counter and its binds
  from the start and allocates no `NetId` the section holds. What can is a direct spawn
  through `Simulation::world_mut` under a `NetId` of a region the store still keeps, a bound
  one of a region that was refused among them: it is saved, and from then on the world
  refuses the second of the two regions wanted, also in a build that could read the section.
  Game code spawns under allocated `NetId`s. Then one
  `WorkerClass::Background` task per region encodes the records with the region's table, or
  takes a `StoredRegion::Section` as it is, and once every task resolved
  `Container::assemble` writes the sections in ascending region order. The future fails as
  `lactose-persist` fails and writes nothing. The world is not touched: the encode runs
  beside the next frame.
- `Server::schemas` is `SchemaTable::from_registry(types.registry())` built once at
  `build_server`, so every save and relevance message of the world is written with the
  table the world was built with. `Server::baseline(region)` is the baseline of the bundle
  that loaded the region, while it is loaded.
- The slot is written with `lactose_io::Io::replace(slot, bytes)` and nothing here wraps
  it: its contract (`crates/io/README.md`, "The atomic replace") is the slot's contract,
  the order of replaces per path, the `ReplaceFailed` that hands the bytes back and the
  error table included. `Headless::start` starts the one `Io` of the process with the
  binary's platform and `IoConfig::for_platform`, and creates `HeadlessConfig::saves` with
  `Io::create_dir_all` when it is `Some`, so a save never fails `NotFound` for a missing
  directory the binary meant to have; `Headless::shutdown` shuts the pool down before the
  executor, as `io` requires.
- `load(game, bytes)` runs on the calling thread before any world exists and reads the
  front of the file and nothing of what a section holds: `Container::index_len` and
  `Container::index`, `ContainerIndex::binds`, and `Container::carry` for every entry, which
  checks the section's length and its hash and decompresses nothing. It decodes no section,
  migrates none and fetches no baseline. The result's `tick` and `next_net_id` are the
  builder's; its `regions` are the store's, each a `StoredRegion::Section`. A save carries
  no session state, so every player joins again through `TickInput::sessions`, and under
  `Anchored` the regions they stand in come back from the store as the policy requests them.
- *A corrupt save* is met at one of three places, by what is damaged.
  - *At `load`, which starts no world*: a front that cannot be read (a file that is no
    save, one of another container format, a block whose hash does not hold, a file cut
    inside it), binds that contradict each other, and a section that is not the bytes its
    entry states, by length or by hash. The last is refused for the whole file and not for
    its region, although the other sections could be read: bytes that changed since they
    were written are a fault of the file, and `carry` hands on no section it cannot vouch
    for. The error names what is damaged, the region where it is a section; the policy hears
    `Source::Load`, `Stop`; the first error ends the load with nothing built.
  - *When its region is wanted, which keeps that region out alone*: a section whose hash
    holds and which cannot load, by the driver's refusal or, where the driver built its
    bundle, by the world's at the sync point: the next bullet.
  - Two faults that `load` refused before D175 are met at the last of the three, since they
    show only in what the sections hold. *A counter that is not above a runtime `NetId` of a
    section* loads: the world moves its counter past the `NetId` when the region does, and
    refuses the region only if the `NetId` was allocated to another entity before that.
    *One entity held by two sections* loads until both regions are wanted, and the world
    refuses the second. No world's own save holds either, but for the direct spawn that
    `encode_save`'s bullet names.
- *A section that cannot load.* It does not decode, migrate, rebase or bundle, or the
  baseline the layout names for its region, or an asset its residents need, is in no pack
  or fails to load: the driver ends that region's load as `StreamRefusal::Load`. Or it holds
  what the world cannot take in beside what it has, an entity of another region that is
  loaded: the world refuses the bundle at the sync point, a `LoadFailure`. Either way the
  server gives the policy the error as `Source::Section`: `Log` under every table.
  - *Where.* In the one wait every step makes, and after the simulation's step, which every
    driver of a server runs too: so under `Server::step` and `Server::frame` for a caller of
    its own, `Headless::step` and `Headless::run`, and a shown server's steps and frames
    alike, whether or not the caller reads `StepOutput`. A wait that fails and keeps the
    server has reported too. One that loses the server, by an unload's diff that failed or
    by the executor shutting down, drops what its polls refused: the driver's log line is
    all there is of it, and the run ends with the wait's own error.
  - *Which.* A `Load` refusal, or a `LoadFailure`, of a region whose stored state is a
    `StoredRegion::Section`. A cooked region's is not, there being no section, nor is a
    `StoredRegion::Records`': those were made by this process at its own registry's schemas
    and were never in a file, so what refuses them is no damage to a save. Each of those two
    stays what it was, a value in the step's output and a line in the log. Nor are
    `StreamRefusal`'s other variants, which refuse a budget or a loader and say nothing of
    the section, or `Cancelled`, the executor shutting down. Nor, under `Anchored`, is the
    `LoadFailure` of a region that is not requested when the step ends: a caller's entry for
    a region nobody is near is refused for the region ("not wanted") and not for the
    section, and a region the same step cancelled has nobody waiting for it. A caller's
    entry for a region inside the release radius that was never requested is passed over
    with them, whatever refused it.
  - *Once a request.* A refused request stands and is not tried again, so the policy hears
    of the region once, however many steps follow. When the region has left the ring and is
    wanted again that is a new request: the section is read again, in case what was missing
    has been published, and reported again if it is refused again. Under either control
    each entry a frame carries for the region asks anew and is reported anew, also while
    the region's request stands.
  - *What the world does.* The region stays out, requested and not loaded; the world steps
    on and loads the regions around it. A join into it stays held, as one into any region
    that has not loaded does (`crates/sim/README.md`, "The input sync point").
    The stored state stays as `load` carried it, so the next save writes the section and
    its entry byte for byte as the file had them, but for where in the file it lies, and a
    server started from that save refuses it the same. A build that can read it, or a pack
    that holds what it lacked, loads it with nothing lost.
  - *Its binds stand.* They are the block's, read before any section, and a section that
    cannot load takes none of them back: the world holds `predicted origin -> NetId` for
    each, an owner in the region is read by its predicted key from a region that did load,
    as the world that saved it read it, although the owner itself is not there, and the
    next save's block states the same list. Dropping them would load such a row under the
    owner's `Net` key, a value no unsaved world held, and lose the binds for the build that
    can read the section. Where the block's list for a region is not the section's own, the
    block's is what the world holds from its start; the section's decode compares the two
    and is refused (`InvalidData`), so the region stays out as any other, and the next save
    carries the block's list. The two are never merged.
  - *The exception is a region the first step waits for* ("Streaming", *A start from a
    save*): every saved region under `Directed`, a saved pinned one under `Anchored`. The
    policy hears `Source::Section` for it as for any other, and where it was the driver that
    refused it the step then fails, `Source::Server { kept: true }`, `Stop`, naming the
    region, as often as it is tried. Where it was the world, the first step returns `Ok` and
    the world steps on without the region: the wait had the bundle it waited for, and the
    step has run when the refusal is known, so there is no server at the save's tick to hand
    back. A caller that must have every such region reads `failures.loads` of that step.
- *A save that fails* leaves the world as it was, and the server steps on, with one
  exception beside the executor's shutdown: a save point that finds the diff of an unload
  failed ("Streaming", *Saves*) has lost that region's state, and hands no server back.
  `Headless::save(slot)` is the save point, the encode and the replace in turn from the
  calling thread, each blocked on. A failed save copy is `Source::Server`, `Stop`: the
  error is returned. A failed encode or replace is `Source::Save`, `Log`: the error is
  returned, and the bytes a `ReplaceFailed` hands back are dropped, since a tool retries by
  saving again.
  - *Before the slot is renamed over*, a full disk (`StorageFull`) as any other failure: the
    slot holds the previous save byte for byte, and a later save into it is an ordinary save.
    The temporary is removed as well as it can be: where the removal fails too it stays,
    with the disk space it took, until the first replace into the directory of the next
    process sweeps it (`crates/io/README.md`, "The atomic replace").
  - *After it*, when the directory's sync fails: the new save is in the slot, whole, and
    whether it outlasts a loss of power is unknown. The kind is `Io`, which other failures
    have too, so a caller that must know which save the slot holds asks
    `lactose_io::DurabilityUnknown::is_cause_of(&error)`; the policy's log line says that the
    slot "was replaced but syncing its directory failed: its durability is unknown". Saving
    again is the remedy for both.

**Relevance** (architecture section 9.3; `crates/net-api/README.md`)

- `Server::relevance(executor, region)` is `World::export_region(region)`, then
  `RegionRecords::from_export(&export, &baseline, &schemas)?.to_relevance(stamp, mode,
  assets)` with the region's `Server::baseline`, `stamp` the world's tick, `mode` the
  region's (`World::region_mode`) and `assets` the table the world holds for the region
  (`World::region_assets(region).map(|pinned| pinned.table().clone())`), or `None` if none
  has entered: the client builds the region over the assets the server simulates it with,
  never over a table the caller resolved separately. On the calling thread, between runs,
  for the one client the spike has, the executor unused. `NotFound` for a region that is
  not loaded or whose baseline was never recorded. Milestone 4 moves the diff to a
  background task and shares one message between the clients a region becomes relevant to
  in the same frame, with this signature.

**Shutdown**

- `Server::shutdown` and `Client::shutdown` drop the world, which drops `Physics` and its
  backend, which terminates the solver pool; then they wait until every solver thread has
  exited, on the count the pool's `exit_handler` raises. Dropping a world without them
  terminates the pool and does not wait: rayon's `ThreadPool::drop` returns before the
  threads are gone. Neither is called from a worker or a solver thread.
- `Headless::shutdown` is `Server::shutdown`, then `Executor::execution_log` read (D112:
  read, not taken), then `Io::shutdown`, then `Executor::shutdown`, which joins the
  workers. After a run tore the world there is no server and `Server::shutdown` is
  skipped: the torn world's solver pool is terminated when that world drops and is not
  waited for. The binaries do the same for every world they hold, then the pool, then the
  executor. A world dropped while its run is in flight is dropped when the run's jobs
  finish (`crates/sim/README.md`, "Runs"); nothing here holds a world across a shutdown.
- A shown world ends in the order `crates/platform/README.md`, "Shutdown", gives
  a client. `Shown::stop` is that order's step 2. It joins the frame in flight; awaits the
  present call in flight; queues `PresentSide::close` as the last call on the present
  thread and awaits it, so the swapchain is dropped there; drops the lane; takes the
  world's sink and snapshot writer out and drops them where it is polled, so that the
  `Server` it hands back holds nothing of the render side or of its device; and hands back
  the `Server` and the render side. Once it is called no present is queued and no frame is
  submitted, and this crate owes no host signal ("The targets and the present thread").
  The binary then awaits `PresentThread::stop`; waits within a bound for the last frame's
  point and drops `Stopped::render` on a thread of its own made through
  `Executor::platform`, the graph before the renderer, since those drops wait for the
  device and no worker may; calls `Server::shutdown`; drops what else holds the device,
  the last of it in a main-lane call; and shuts the executor down. `stop` is awaited by
  the task that drives the frame, or through `Executor::block_on`. With a frame in flight,
  a `stop` called after the executor was shut down resolves `Cancelled` with nothing
  handed back, since the join of that frame's render task is what the executor cancelled.
  What a shutdown does to a frame it meets under way follows from its order
  (`crates/task/src/pool.rs`, `shut_down`): it sets its flag, wakes the workers, and at
  once cancels every registered task, on the thread that called it, before it cancels the
  timers and joins the workers. A task suspended at that moment is dropped there,
  unpolled. So a timer root suspended in step 2's wait or in step 3's, in `Shown::step` or
  in `stop`, is dropped on the thread that called the shutdown, with its `Server` and
  whatever else it holds: it is never polled again, it resolves nothing, and no
  `ShownError` is made. A render task suspended at its hold is dropped there too, with the
  render side. A task that is inside a poll when the shutdown begins finishes that poll: a
  render task then resolves with a sound render side, which is dropped on a worker, by
  that task's completion or by the worker that finishes the frame's job. The present
  thread drops a task only where its reply lands between the flag and that sweep: a task
  woken after the shutdown began is cancelled, and its future dropped, by the thread that
  woke it, and such a drop waits for the device inside a present call, with
  `PresentThread::stop` waiting behind it. That window is narrow, and it is the exception.
  Only a frame that is polled after the shutdown began resolves at all: one driven through
  `Executor::block_on`, whose driver is no task of the executor's, or a root caught inside
  a poll. It learns of the shutdown from the render task's join, where that task was
  suspended and the sweep cancelled it, or from its own `Sleep`, where the task was inside
  a poll. From either it resolves `Cancelled` with `ShownKept::Nothing`, the `Server`
  dropped where the frame was polled, and the render side where its task or its job was
  dropped, as above. The order above never meets any of it, since `Shown::stop` comes
  before the executor's shutdown. With no frame in flight `stop` touches no executor: it
  awaits the present thread alone and hands both back. The binary shuts the executor down
  last.
- `Shown::stop` is the one end this crate gives a shown world, and the one path on which
  it says where the render side is dropped: nowhere, since `stop` hands it back. A `Shown`
  that is dropped, or a run future of one, drops the render side where the drop lands.
  That is the dropping thread when no frame is in flight, or when the frame's render task
  is suspended at an await, since the drop cancels the task and drops its future there. It
  is the frame-critical worker that finishes the frame's job, or the render task's poll,
  when one is running. Wherever it lands, the drop waits for the device for as long as
  submits are pending (`crates/rhi-api/README.md`, "Handles and lifetimes"), which on a
  worker is a wait with its run permit held; and `PresentSide::close` is never called, so
  the swapchain is dropped wherever the present thread's state is. No type stops a binary
  from dropping a `Shown`. What the surface does is keep `?` from doing it unasked:
  `ShownError` does not convert ("Errors").
- `build_shown`'s failure drops the two objects it was handed on the calling thread, which
  may be the root's worker, since a binary may build inside its root task. A render side
  through which nothing was submitted waits for nothing when it drops; a caller whose
  render side has submits pending builds where a drop may wait.

**Recovery** (architecture section 19; D183)

- `show_again(server, render, present)` shows again a world that `Shown::stop` handed
  back, through a render side and a present lane made on a new device. It is
  `build_shown`'s tail over a `Server` that exists: it asks `render.present_queue()`, makes
  a new `snapshot_channel`, installs the writing half and `render.sink()`, and gives a
  `Shown` whose next pass that writes the sink is full. It calls no other method of
  `render` and makes no call on `present`: the first frame asks for a region.
  `build_shown` is `build_server`'s path and then this tail, one private function that
  both call, so there is still one assembly path, and no world is assembled again.
- The `Shown` it gives is decided by `ErrorPolicy::MILESTONE_2` and defers its passes
  within the bound `build_shown` computed, which the `Server` keeps. Its `ShownStats` and
  its count of ticks unpassed start at zero, as a built one's do: the counters are since
  the build or the last `show_again`. A first pass is full whatever ticks ran unpassed
  before the stop, so a count that starts again defers nothing it may not.
- It tells the streaming driver that the scene is a new one. The driver's record of the
  scene's epoch is cleared, so the next turn's step 1 forgets what it gave and the turn
  admits every loaded region to the new object, each with the table the driver kept, with
  no look at the store (*A turn, in order*). The new object's `epoch` may read what the
  lost one's read: the driver compares the count within one object's life, and a binary
  carries no count from the object it dropped to the one it made.
- A region the lost scene held at an older table, held back, is offered at its current
  table like any other, and is passed over while that table disagrees with one the new
  scene holds. So the new scene is the one a first start with these regions loaded would
  hold, and not a copy of the lost one.
- It touches no hashed state. A world stopped and shown again steps to the hashes of one
  that was never stopped ("Determinism of a shown world").
- It refuses, with `InvalidData`, a `Server` that `build_shown` did not build: a world
  from `build_server` does not leave its presentation events for a frame. A refusal drops
  the three objects on the calling thread, as `build_shown`'s failure drops its two.
- `Shown::stop` takes the two outputs out before it resolves, on the path that hands a
  `Server` back. A sink holds its renderer's device (`crates/renderer/README.md`, "A sink
  outlives its renderer"). Left installed, the kept world would hold the lost device until
  `show_again` replaced the sink, and the device's last drop, which the platform's
  "Shutdown" gives a main-lane call, would land there, after the next device was made on
  the same window. `stop` drops the sink where it is polled while the render side it came
  from is still alive, so that drop frees nothing of the device and waits for nothing.
- The order of a recovery is the binary's (`crates/app-client/README.md`, "Recovery"):
  `Shown::stop`; `PresentThread::stop`; the render side dropped on a thread of its own;
  the lost device's last reference dropped and the next device made, in one main-lane
  call; the two objects made again; `show_again`. No `exit` is queued. This crate makes no
  device, counts no recovery and reads no error's kind beyond the policy's.

**The session** (architecture sections 9.1, 9.3, 9.7, 14, 15.5 and 19; the milestone 4
plan, decisions 5.2, 5.3, 5.8, 5.9, 5.15, 5.16 and 5.17; D201)

**Status: the journal and the policy's table are implemented, and the rest is a facade.**
Modules `journal`, `net_server` and `hold`, the five sources and the response
`ErrorPolicy::MILESTONE_4` adds, and three fields of `ClientOutput` are D201's. Every body
but the journal's and the table's is `todo!()`, and no path that stood before reaches one.
Each rule below is a sentence the lane that builds it names in a test; the lane is named at
the head of each block. `crates/sim/README.md`, "Readiness" and "Journal replay",
`crates/net/README.md`, "The server end", `crates/net-api/README.md`, "The staged frame",
and `crates/asset-api/README.md`, "Residency", *A hold on a table*, are the contracts this
block builds on and does not restate. `tests/session.rs` is the sketch of what each lane
writes against it.

- **The journal's writer** (implemented).
  - *Start.* `Server::start_journal(executor, io, config)` runs between two steps. It
    takes the checkpoint, builds the header, encodes segment zero
    (`lactose_sim::journal::encode_start`) and waits for its `Io::replace` into
    `config.directory`, under `segment_name(0)`. The server it resolves to is journaling.
  - *The header* is read from the world as it stands at the start, and not from the
    `WorldConfig` the server was built with, so that it describes the world its frames
    ran in. `config.session`. `boundary_build_id()`. The game: the xxh64, seed zero, of
    the UTF-8 bytes of `Game::name` of the game the server was built from, which
    `build_server` keeps. The content hash of the cooked layout
    (`RegionLayout::content_hash`). The world's `RegionPolicy` resource. The pinned set
    of the lifecycle's `RegionControl::Anchored`. And, from the physics service's
    configuration, the canonical bits of gravity and `region_collision_bytes`.
  - *What does not change while it writes.* No frame carries a `RegionPolicy`, and a
    replay builds with the header's for every frame, so nothing changes that resource
    while a journal is being written. Nothing in this crate changes it at milestone 4.
    The overload ladder's climb would, and is milestone 5's (D199): the lane that builds
    it owes the journal a word for the change.
  - *The checkpoint.* The tick and the counter are the server's. A server built with
    `Start::Fresh` that has run no step records `Checkpoint::start`: nothing is loaded,
    bound, claimed or held, and its solver is as the driver's own will be. This is the
    journal the server binary writes. Any other server records four things. The regions
    are a save point's exports (`Server::save_point`'s path), each made a `JournalLoad`
    as a save makes a region's record, with the mode and the table the world holds for
    it. The binds are those of the loaded regions and of the kept ones, as `encode_save`
    reads them (D142). The session state is `Simulation::session_state`. And the one
    service is the physics snapshot's bytes under `service_key("physics::snapshot")`,
    recorded whether or not a region is loaded, since a solver that has stepped holds
    state beside the rows.
  - *The snapshot's byte form* is `lactose-physics-api`'s (`checkpoint` and
    `restore_checkpoint`; its README, "The checkpoint's bytes"): this crate hands the bytes
    over and back and reads none of them. The service restores them into the driver's world
    after its regions load, and refuses bytes of another backend, version, gravity, region
    collision budget or tick. The bytes are taken before the save point: they are what
    refuses a world that holds a joint, and a refusal then has changed nothing.
  - *Refused at the start*, with the server handed back and no file written: a journal
    where one was started before, which is to say `Server::journal()` is not `Off`,
    whatever became of that journal (`InvalidData`); a world whose atlas does not hold
    exactly the regions of the cooked layout, each at its cell, since the header would
    name a layout the world was not built from (`InvalidData`); a `Directed` world
    (`Unsupported`); a world that holds a `physics::joint` row, where the checkpoint is
    not `Checkpoint::start`, which restores nothing and is refused for no row
    (`Unsupported`; `crates/sim/README.md`, "Journal replay", *What a checkpoint
    promises*). A failure of the save point, of the encoding or of the replace is the
    start's error and goes to no policy: nothing was promised yet.
  - *A start that failed* started no journal. Its error hands the server back, with
    `Server::journal()` still `Off`, and the start may be tried again, into that
    directory or another. One failure loses the server, and `ServerError::server` is then
    `None`: that of the checkpoint's save point where `save_point` itself would lose it,
    which is where the diff of a region that unloaded failed or the executor ended inside
    it. No policy hears of either, so the binary that called says what became of it. A
    replace that failed after its rename may have left a segment zero behind, which the
    next start into the directory overwrites.
  - *A frame.* Each `Server::step` of a journaling server that ran its tick records the
    frame the sync point applied: the caller's frame after the streaming driver put its
    loads, tables and unloads into it, as `JournalFrame::record`, and after the step the
    world hash as the frame's `hash`. A step that failed before its tick ran records
    nothing, so the frames in hand are consecutive ticks.
  - *What a frame costs the tick* is that record and one `Simulation::hash`, which is
    serial and runs on the calling thread, between two steps: 12.4 ms at the median
    for 116,001 rows in 16 regions on the M1 (`docs/verification.md`, the row on
    `lactose-sim`'s world hash), most of a tick at that size. A journaling server pays
    it on every tick, and the hash is all but the whole of the price. Over the scene
    `walkers` with one player standing, 278 rows, a step at the median takes 0.46 ms
    without a journal and 0.90 ms with one, P99 0.57 to 0.59 and 1.02 to 1.05 ms, and
    the hash alone 0.43 ms: the record is about 0.01 ms
    (`walk::measure_a_recording_step`, 3,600 steps each way a run, two runs, flat out
    and not at 60 Hz, release, Apple M1, load averages 3.83 6.24 7.51 before and
    3.73 6.02 7.39 after). The `net-32` measurement, which runs with the journal on,
    reads the hash as a span of its own beside the step
    (`docs/plans/milestone-4.md`).
  - *A segment.* Sixty frames in hand are a full segment. One background task at a time
    (`Executor::spawn(WorkerClass::Background, ..)`) encodes a segment (`encode_frames`,
    given the checksum of the segment before it, which is `segment_checksum` of those
    bytes) and hands the bytes to `Io::replace`, under the next number. The step does
    not wait for it, though it can wait for a load that is queued behind it (*Whose
    pool*). A segment's task starts when the one before it has ended well and
    not sooner: its prelude holds the checksum the one before it ended with, and a
    journal on disk holds no gap. In that scene a segment of a standing player is 2,824
    bytes, of a walking one 4.5 to 4.8 kB, and the one that streams all 16 regions in
    391,672, their tables; a session's start is 192 bytes, and a checkpoint at tick 150
    with the 16 regions loaded and contacts live 771,573, of which the solver's bytes are
    384,212.
  - *What waits.* A disk slower than the tick leaves full segments waiting, each frame
    of which keeps its overlays alive. Each step, and each `Server::frame` whether or not
    a tick is due, looks whether the one in flight has ended and hands over the next: a
    paused server whose frames go on writes what waits, and one that is given no frame
    writes it at `stop_journal`. At most `MAX_WAITING_SEGMENTS`, ten, wait behind the one
    in flight. The step whose frame would make an eleventh wait fails the
    journal instead: the error, of kind `ResourceExhausted`, goes to the policy as
    `Source::Journal`, the state is `Failed` with the number of the segment in flight,
    and what waited is dropped. So the writer never holds more than the segment in
    flight, ten that wait and the frames in hand, which are fewer than sixty. Ten
    segments are ten seconds of ticks, as long as the transport lets a client that fell
    silent stay (`CONNECTION_TIMEOUT`), which a compile-time assertion holds the
    constant to. The eleventh is full eleven seconds after the segment in flight was
    handed over with none waiting, so that is how long one replace may take before the
    journal fails. On the M1's disk no segment waited: stepped flat out, at about 1,100
    ticks a second, the measurement above found one in flight at most. A disk a test
    holds back gives ten.
  - *Whose pool.* The pool `start_journal` is given has a thread to spare, or is the
    journal's own. A pool runs one request a thread, and a replace that stands still, as
    on a disk that answers nothing, keeps its thread for as long as it stands. Where the
    store reads its packs through a pool with no other thread, every region's read is
    queued behind that replace. Under `Lockstep` the step that waits for such a load waits
    with it, and at `SETTLE_LIMIT`, sixty seconds, the step fails with
    `ResourceExhausted`, the server kept; under `Free` no step waits and the loads come
    late. That the journal fails at its cap, eleven seconds in, frees no thread.
    `IoConfig::for_platform` gives half the cores the platform names, which on a host
    of four vCPUs is one thread: a server there starts a pool of one thread for its journal,
    `IoConfig::new(NonZero::<u32>::MIN)`, beside the store's.
  - *A write that failed.* An encoding or a replace that fails goes to the policy as
    `Source::Journal`, which answers `Log`. The table asked is `ErrorPolicy::MILESTONE_4`
    whatever the server was built with: a journal is a session's, and an earlier
    milestone's table would stop a server whose world is whole. A world hash that fails
    after a tick is a failure of the segment the frame would have gone into. The writer
    hands over no later segment, drops what waited and records no later frame, and the
    server runs on.
    `Server::journal()` is `JournalState::Failed { segment, kind }` from the first step or
    frame after the task reported it. Every segment before `segment` is on disk whole, and
    the journal holds no gap. Whether `segment` itself is there is not known: a replace
    can fail after its rename, which leaves the new file in place, and a write that was
    in flight when the cap was passed may yet end. A reader says where the journal ends:
    at `segment` or the one after it, as `Missing`, or as `Foreign` where a file of an
    earlier run stands at that number (*The files it finds*).
  - *A clean stop.* `Server::stop_journal(executor)` waits for the segment in flight,
    writes every full segment that waited, in number order and each when the one before
    it has ended well, then writes the frames in hand as one more segment, marked last
    and holding fewer than sixty frames, none if the last full segment took them all,
    and waits for it. No segment it writes holds more than sixty frames. It resolves to
    the server and `JournalState::Stopped { segments }`. A write that fails in it goes
    to the policy as in a step, and the state is `Failed`. A journal that was not
    writing resolves to the state it was in. It has no bound in time: over a disk that
    never answers it never resolves, and a binary that must exit bounds it itself. The
    future owns the server, so a binary that gives up on it drops the server with it,
    and past its bound the binary exits the process without `Io::shutdown`: that call
    waits for the IO pool's thread, which is stuck in the same replace. With the server
    goes its world. So a binary that saves as it ends saves first, `save_point` with
    `encode_save` and its replace, and stops the journal after it.
  - *Any other end.* `Server::shutdown`, a crash or a kill writes nothing more: the
    frames in hand and the segments that waited are lost. `shutdown` drops the writer's
    task, and a task that is dropped is cancelled: an encoding that had not begun never
    runs, and one under way may not reach its replace, so a segment that was handed
    over can be lost with them. A replace the IO pool already holds ends on its own,
    its result unread. The journal still ends at a whole segment, the last whose
    replace ended (`JournalEnd::Missing`): a segment is written whole or not at all
    (`Io::replace`), so no end leaves a torn one. A binary that wants its last frames
    calls `stop_journal` before `shutdown`.
  - *The files it finds.* The writer reads, removes and refuses nothing in the
    directory, and overwrites number by number. What an earlier run left there beyond
    this journal's end, a reader meets at the number this journal ends at. A whole
    segment of another identity, or of this identity and not the next of this journal's
    chain, ends the journal there as `JournalEnd::Foreign`, every frame before it kept.
    A file that is damaged or over-long, or of this identity in another format version,
    refuses the read (`crates/sim/README.md`, "Journal replay", *Reading*: one order of
    checks, and *What the order costs*). And one leftover no check can tell from this
    journal: where this run repeats an earlier run byte for byte, as a recorded run under
    a constant identity is meant to, the earlier run's later segments follow this run's
    last in the chain, and a reader takes them. The frames it returns are true of both
    runs, but `Stopped` then says the earlier run stopped cleanly and nothing of this
    one. So a journal that must be read back is written into a directory that holds no
    file of an earlier run, which is also what proves whose end a reader reports: lane
    `server-bin` gives each run of the binary a directory of its own, and lane
    `session-ci` reads only directories its own job made.
  - *What crosses threads.* A segment's sixty frames are moved into its task and freed
    there. Each frame's bundles hold `Arc<Overlay>`s the world shares, read and never
    written. The bytes are moved to the IO pool's job, which frees them. The task's
    handle is the server's: `stop_journal` awaits it, and `shutdown` drops it, which
    cancels the task (*Any other end*).
- **Reading and replaying** (implemented; lane `session-ci` runs it across hosts).
  - `read_journal(io, directory)` gives a `JournalReader` each segment's bytes in number
    order through `Io::open` and one `File::read_at` of the length the open found, a file
    that does not exist as `None`, until the reader wants no more. A file longer than
    `MAX_SEGMENT_BYTES` is refused by that length (`ResourceExhausted`) with none of it
    read. It resolves to the journal and its `JournalEnd`, or to the reader's
    refusal, by the reader's one order of checks (`crates/sim/README.md`, "Journal
    replay", *Reading*). Any other failure of a read is the future's error.
  - `replay(executor, game, cooked, journal)` is the replay driver. It builds one
    `Server` world from the header alone, through the path every world of `game` takes:
    `Anchored` over the atlas of `cooked`'s layout with the header's pinned set, the
    header's policy, gravity and region collision budget, the checkpoint's tick, counter
    and binds. It builds no streaming driver: the frames carry what loaded, and the
    requests the lifecycle issues are taken and dropped.
  - *The checkpoint restored*, before the first step and in this order. Every region
    from its `JournalLoad`, through `Simulation::world_mut`: created with the seed and
    the mode the load recorded, loaded from its baseline with the overlay, and its
    resources and its table put in, as `restored()` of `crates/sim/tests/persist.rs`
    does. The lifecycle's own load would make every region `Frozen`, whatever mode it
    was recorded in, so the driver does not go through it; this is the one edit of a
    world behind its simulation that `lactose-sim` allows this crate. Then the session
    state (`Simulation::restore_session`), then each service's bytes to the service its
    key names.
  - *The store step.* Before each frame the driver requests from `cooked`'s store, by
    exact version (`request`), every baseline and every table entry the frame names,
    and waits until each is resident; the checkpoint's regions are asked for the same
    way before they are restored. A `JournalLoad` names its baseline by content hash
    alone, which gives the asset's ID, and the table it carries, which every load of the
    streaming driver's names the baseline in, gives the version; a load without one asks
    for the version the store's index has. The frame is then rebuilt with them and stepped
    once. The store must have a loader for every kind `simulation_loaders` names: an asset
    of such a kind that it holds by its index alone is refused as one it lacks, since a
    world would refuse it where the recorder's did not.
    The driver unloads nothing: its requests are standing claims for the store's life,
    which is one replay's. It takes no hold on a table, since it lets nothing go.
  - *Compared.* After each step the world hash is compared with the frame's, where the
    frame holds one. The replay stops at the first that differs, which is
    `ReplayReport::mismatch` and no error.
  - *What a pass is.* A replay passed where `mismatch` is `None`, `equal` is the number
    of frames the session is known to have run after its checkpoint, `unhashed` is zero,
    and `read_journal` gave `JournalEnd::Stopped`. Each is needed. A journal of no frame
    has no mismatch and an `equal` of zero, a frame without a hash was compared with
    nothing, and the report says nothing of the segments a journal lost at its end. Lane
    `session-ci` asserts the four, with the ticks its job ran for the number.
  - *Refused before any step,* by the first of these that applies: a header whose
    build ID is not `boundary_build_id()` (`VersionMismatch`); a header whose `game` is
    not the hash of `game`'s name (`InvalidData`), since one build can hold two games
    whose registries are equal and whose rules are not; a layout whose content hash is
    not the header's, or that lacks a pinned region (`InvalidData`); a service key no
    service of this build answers to (`Unsupported`); a checkpoint that lacks the physics
    snapshot and is not `Checkpoint::start` of tick zero, the only one the writer records
    without it (`InvalidData`).
  - *Refused at the step that needs it:* a baseline or a table version the store does
    not hold, and a baseline whose content hash is not the one the journal names
    (`NotFound`). A store that lacks what a journal names is a refusal and never a hash
    that differs.
  - *Which binary replays.* A journal is replayed by the binary that wrote it:
    `lactose-app-server`, started with a `replay` argument, the journal's directory and
    the packs. It holds the `Game` values the header's `game` names one of, and picks
    that one; and it is built from the feature tree `cargo xtask features` holds, since
    `[feature_roots]` lists every `lactose-app-*` package. `cargo xtask session replay
    <journal> <packs>` builds and runs that binary. It links no driver into
    `lactose-xtask`, which would be another binary, with another feature tree and no
    `Game`. The build ID does not cover the binary's own crate (below), so the command
    replays with the binary of the tree it is run in. `replay` is built and tested in
    process here; the binary's argument and the command are lane `server-bin`'s.
- **The boundary build ID** (implemented, `build.rs`; architecture section 9.1).
  - `boundary_build_id()` is a value embedded when `lactose-app` is built, by a build
    script of this crate. It is the xxh64, seed zero, of a stream made of every input
    file in ascending byte order of its path. The path is relative to the workspace
    root, with `/` between its parts. Each file adds its path's length as a
    little-endian `u32`, the path, the file's length as a little-endian `u64` and the
    file's bytes as they are on disk.
  - *The inputs:* `Cargo.lock`, the root `Cargo.toml`, `crate-tiers.toml`,
    `rust-toolchain.toml` and `.cargo/config.toml`; of every boundary member, its
    `Cargo.toml`, the build script that manifest names if it names one (*A build script
    is named*) and every file under its `src/`; and every file under `vendor/`. Below
    those roots a file or directory whose name begins with a dot is skipped.
  - *A boundary member* is a member of the workspace that is a root, or that a
    boundary member's manifest names in a `[dependencies]` or `[build-dependencies]`
    table. The roots are the crates `crate-tiers.toml`'s `[boundary]` list names, and
    `lactose-app` itself. A target's tables and optional entries count; dev-dependencies
    do not. Today that is twenty-five crates. Twelve are the listed crates that exist.
    Six more are what those are built from: `lactose-asset-api`, `lactose-ecs-macros`,
    `lactose-present-api`, `lactose-reflect`, `lactose-reflect-macros` and
    `lactose-task`. Then `lactose-app`, and six more that it is built from:
    `lactose-asset`, `lactose-io`, `lactose-net`, `lactose-net-host`, `lactose-persist`
    and `lactose-rhi-api`. A listed crate that is no member yet adds nothing.
  - *Why the first six.* A crate from a registry is covered by its checksum in
    `Cargo.lock`. A workspace member has none there, as a vendored crate has none, and
    the component and system macros, the reflection the schemas come from and the
    executor are compiled into the boundary. Architecture section 9.1 named the boundary
    crates and `vendor/` alone, and D201 amended it.
  - *Why `lactose-app`.* This crate orders what the boundary crates do not: a world's
    setup and the order its appliers and systems are registered in (`assemble`), what
    the streaming driver puts into a frame, and the replay driver itself. Two builds
    whose boundary crates are byte-equal and whose `lactose-app` differs can step one
    journal to two hashes. So the crate is a root, and what it is built from comes with
    it by the one rule and not by a list of which of them could matter.
  - *What an equal ID says, and what it does not.* Equal inputs give an equal ID, and
    an equal ID says the inputs were byte-equal. It says nothing of four things. The
    binary's own crate, with its `Game` values and its `main`: which is why a header
    names its game and a journal is replayed by the binary that wrote it. A crate the
    binary links that is no member: `lactose-app-client`, `lactose-app-headless`,
    `lactose-platform`, `lactose-presentation`, and `lactose-renderer` with its
    backends, among them. The features chosen for a binary, which `cargo xtask
    features` holds equal over `[feature_roots]`. And the environment a build ran in,
    `RUSTFLAGS` among it.
  - *Equal across platforms.* The ID names no target, host, path or flag, and the set of
    members is read from the manifests alone. Every input outside `vendor/` is LF in
    every checkout and every file under `vendor/` is checked out as it was committed
    (`.gitattributes`: `* text=auto eol=lf`, `vendor/** -text`), so the bytes are the
    same on the three CI hosts. A build made with `RUSTFLAGS` set carries the ID of
    its tree all the same, which is one reason nothing sets it.
  - *The resolved feature set* is in the ID through the manifests that decide it, and
    is equal between shipped binaries because `cargo xtask features` requires it. A
    build script cannot read what Cargo resolved for the binary it will be linked into.
    So two binaries of one tree that the features gate would refuse carry one ID.
  - *An uncommitted tree.* The ID asks nothing of git and knows no dirty state. An
    uncommitted edit of an input changes the ID exactly as its commit would, an edit of
    anything else changes nothing, and a stray file under an input root changes it. So a
    developer's server and client built from one tree connect, and a journal replays on
    the tree that wrote it and on none with an input edited. The price is a
    developer's. The inputs are wide: all of this crate's `src/` and of the six crates
    it is built from, comments and `#[cfg(test)]` modules included. So a client rebuilt
    alone no longer joins a server left running after most edits of `lactose-app`, of
    the network end, the store, the IO or the saves: both are rebuilt or neither is.
    In the thirty days before D201, 106 commits touched what the eighteen crates before
    `lactose-app` give the ID, and 69 more touched only what the seven it adds give.
    An edit of the renderer, the platform, a binary's own crate, a README or a test
    moves nothing, unless `Cargo.lock` moves. The price is accepted: an ID that left
    this crate out would let two builds that order a world differently join.
  - *What the build script tells Cargo* (`cargo:rerun-if-changed`). It names each
    member's `src/` and `vendor/` as directories, which Cargo scans whole, so that a
    file added under one reruns the script; a list of the files it found would not. It
    names each single input file and each manifest it read the member set from. And it
    names no path that does not exist: Cargo reruns a script on every build over a path
    that is missing, so a member whose manifest names no build script has none named.
    So, with the rule below, the ID is never older than an edit of the tree, and a build
    with nothing changed does not rerun the script. Watched today are the five single
    files, `vendor/`, the `src/` of each boundary member, the build scripts of
    `lactose-task` and of this crate, and the `Cargo.toml` of every member of the
    workspace, a boundary member or not. Cargo judges a file by its modification time: a
    file put in place with a time before the last build, as a copy that keeps times does,
    is not seen, by this script as by every crate Cargo compiles. *What follows.* In a
    target that was built into before, one ID can cover two sources. A boundary file is
    put in place with an older time, and nothing is rebuilt; then another input is
    edited, the script runs and hashes both, and the crate the first file belongs to is
    still the old object. So a replay that is evidence, as the milestone's across hosts
    is, is of a binary built into an empty target; a CI job's fresh checkout builds into
    one. A run takes 47 ms at
    the median of 20, and the first after a pause 55 to 62 ms, with the files in the
    system's cache (Apple M1, load averages 3.7 to 5.7; with nothing cached it is not
    measured). Its two build-dependencies, with theirs, build in 2.6 to 4.8 s on an empty
    target (load average 11).
  - *A build script is named.* A member's build script is an input where its manifest
    names it, `build = "build.rs"` under `[package]`, and the script reads the path from
    there. Cargo's default, a `build.rs` it finds beside a manifest that names none, is
    not read: a member that gained such a file with no edit of its manifest would
    change what is built and rerun nothing, since no missing path may be named, and the
    ID would stay old until another input moved. So `cargo xtask boundary` fails a
    workspace member that holds a `build.rs` beside a manifest that does not name it. A
    build script then enters, moves or leaves with an edit of a manifest, which is an
    input and is named to Cargo. Two members have one, `lactose-task` and this crate, and
    both name it.
  - *What the build script is built from.* It reads the manifests with `toml` and
    hashes with `xxhash-rust`, as `[build-dependencies]` of this crate: a build script
    takes no boundary crate (`crate-tiers.toml`), so it cannot use `lactose_core::xxh64`.
    Both are also this crate's dev-dependencies: `tests/build_id.rs` compiles the script as
    a module and runs it over trees of its own.
- **The handshake, gravity and the collision budget** (lane `server-net`).
  - `handshake(game, config, cooked)` is the three values a binary of `game` presents
    and checks: `ProtocolHash::of` the game's registry, the cooked data hash it is
    given, and the build value.
  - *The build value* is the xxh64, seed zero, of forty bytes: `boundary_build_id()`,
    the canonical bits of `config.physics.gravity`'s `x`, `y` and `z`, and
    `config.physics.region_collision_bytes`, each a little-endian `u64`.
  - *Where a client's worlds take them from.* Both of a client's worlds are built with
    the `WorldConfig::physics` its binary was given, as a server's world is. Nothing
    sends either value.
  - *What refuses a client whose values differ.* The transport, at the handshake, as it
    refuses another build: the build values differ. The server's `app` never hears of
    the connection.
  - *What a person is told.* The refusal names the build value alone, so a client that
    differs in gravity only is told "another build". Both ends therefore log their own
    plain build ID, the canonical bits of their gravity and their collision budget, at
    `info`, and a person reads from the two lines which of the three differed. The
    server logs its line once, when `serve` puts it over its transport, since a
    transport yields a server no event for a dial it refused. The client logs its line
    where its session ends with
    `DisconnectReason::Refused(Refusal::Mismatch(HandshakeMismatch::Build { .. }))`.
    Lane `server-net` builds the first and lane `client-worlds` the second.
  - A journal's header holds the plain build ID and the two values apart, since a replay
    builds with them.
  - *The cooked data hash* is a parameter. No crate produces one today; the lane that
    builds this names the producer.
- **A server with clients** (lane `server-net`; `crates/net/README.md`, "The server
  end").
  - `serve(game, server, config, transport)` makes the server end
    (`lactose_net::server::server`) with the game's wire schema, the atlas of the
    server's cooked layout and `config`'s policy and budgets. It keeps the session half
    and the packer's task and returns the network half, which the caller gives to a
    network thread or pumps itself. Before it returns it tells the session the scale
    the server runs at (`ServerSession::time_scale`, from the server's next tick),
    since a gathered frame carries none, and it logs the handshake's plain values
    (above). It refuses, with the server shut down, a world that is not an `Anchored`
    `Server` world (`InvalidData`), and `NetPace::Recorded` over a server that does not
    stream under `StreamPace::Lockstep` (`InvalidData`).
  - The journal is the server's: a binary calls `build_server`, `start_journal`, then
    `serve`. At its end it calls, in this order, `NetServer::stop`, the network half's
    pump until it is `closed`, `stop_journal`, `Server::shutdown`, `Io::shutdown` and
    `Executor::shutdown` last (lane `server-bin`). `stop_journal` has no bound in time,
    so the binary bounds it where it must exit, and past that bound it exits the process
    without `Io::shutdown` (*A clean stop*).
  - **The server's frame.** `NetServer::frame(executor, now)` does the following, in
    this order, and nothing else:
    1. A look at the packer's job, where one is out, which waits for nothing: a job
       that has come back `Cancelled` ends the frame as *An executor that shut down*
       says, before anything is polled. Then `ServerSession::poll`, and each event in
       order (*Events*, below). What an event puts into a frame goes into the first
       tick this frame runs, or the next frame's if it runs none.
    2. *Held joins.* For each seat whose join has not applied, in player order: if
       `Server::request_state` of its region is `Ended`, the join is ended (*A join
       that cannot load*).
    3. The pacer's poll, as `Server::frame`. For each tick due: the tick's inputs
       (`ServerSession::inputs`), the pending session events and readiness in the first
       of them, then `Server::step`.
    4. After each step, between runs, *admissions*. A seat's join has applied when the
       step of the tick that carried it, or a later one, ends with the join's region
       loaded: a join is applied at the first sync point that finds its region loaded.
       Each such seat is admitted (`ServerSession::admit`) with the player's own
       entity. It is resolved from world state, as a session applier resolves it:
       the row `World::claimed` gives for the player that also carries
       `StreamingAnchor`, the lowest key where a game gave a player two. A join the
       lifecycle or the applier refused (a `SessionFailure` of that tick), or that left
       its player without such a row, is ended with `EndReason::JoinEnded`, its seat
       removed and a `Leave` for its player put into the next tick.
    5. After the last step: each asset failure the steps reported
       (`ServerSession::failure`); then what the steps changed of a region other than
       its relevance (`ServerSession::region`, each stamped with the tick that changed
       it), in tick order and within a tick in ascending `RegionId` order, a region's
       `Irrelevant` before its table and its table before its mode. `Irrelevant` is
       handed over for every region a step of this frame unloaded, one that a later
       step of the same frame loaded again included: the packer must take the region
       from every client before it cuts it anew, and the relevance radius may be wider
       than the radius the server keeps regions in. A table and a mode are handed over
       for a region the tick that changed them left loaded. Then the gather, handed to
       the session (`ServerSession::gathered`). A frame that ran no tick hands over
       nothing.
    6. *Cuts.* Each `Cut` event of step 1 is answered (`ServerSession::cut`), in the
       order the events came, with `unavailable` the regions of the request the world
       does not hold. The tick the call returns is the documents' stamp. Each region's
       export is taken there, on the calling thread, once for a region and a stamp
       however many requests name it. A region whose export fails has no document: it
       is refused in step 7, where its document would have been due, and its error
       logged.
    7. *Documents that are due* are handed over (`ServerSession::document`), in
       ascending order of request and then of region; one whose making failed, or
       whose export failed in step 6, is refused instead (`ServerSession::refuse`) and
       its error logged.
    8. *The packer's task* (`PackerTask::run`), as a job of its own: a future spawned
       on the background class (`Executor::spawn(WorkerClass::Background, ..)`) that
       owns the task and returns it, under either pace. Then
       `ServerSession::backlog()` is read (*The backlog*).
    9. *New documents.* One task at a time makes documents, on the same class. Where
       the one before it has returned, step 9 spawns it, after step 8 spawned the
       packer's job, over every export that waits: step 6's, and those of a frame that
       found the task out. It makes a `RegionRelevance` of each, in ascending order of
       stamp and then of region (`RegionRecords::from_export`, then `to_relevance` with
       the stamp, the region's mode and its table), one `Arc` for all the requests of
       its region and stamp, puts each where step 7 finds it as it is made, and awaits
       `lactose_task::yield_now` between two. A document is one diff that yields
       nowhere inside, 59.1 ms in the dev profile, and the background class is one
       queue in spawn order over as few as one worker. So a packer's job that a later
       frame spawns runs behind the document under way and before the next: the packer
       waits for one document at the most. A task for each document would put that job
       behind a whole join's documents, and every client's datagrams with it.
  - *Under `NetPace::Free`* a document is due once it is made, whatever the task that
    made it has left to make. Step 8 starts a job in every frame that finds the
    packer's task back from its last job, whatever instant that job returned:
    `Packer::due` is `None` with no connection admitted and knows nothing of an
    admission, a cut or a document handed over since. The job reads its own `now`
    immediately before `run`, on its thread. A frame that finds the task still out
    starts none and waits for none. `NetOutput::next_deadline` is the pacer's deadline,
    as `FrameOutput::next_deadline`. So the packer runs once a frame at most, and once
    a tick where the caller sleeps until that deadline, which is as often as a send
    interval can use it: a connection is sent a state datagram only when a frame was
    gathered since its last.
  - *The backlog.* Of step 8's readings the frame keeps, over each run of sixty
    frames, the lowest value of each of the two figures; where a
    run's lowest is higher than the lowest of the run before, both figures are logged
    at `warn`. A packer and a network half that keep up bring each figure back to its
    floor within a second; one that falls behind raises the floor, and is logged once a
    second while it does.
  - *Under `NetPace::Recorded`* a document is due by a count and not by its task. Each
    frame after the one that answered its cut adds the ticks it ran, or one where it
    ran none, and the document is due in step 7 of the first frame that brings the
    count to `DOCUMENT_DELAY_TICKS`; step 7 waits for a document that is not made, by
    awaiting the task that makes it, which it spawns first where the document's export
    waits still. Where every frame runs a tick, that is the frame that runs tick
    `t + DOCUMENT_DELAY_TICKS` for a cut at `t`. A paused server runs no tick and hands
    the document over in the
    fourth frame after its cut, so a resync asked of it is answered and its client does
    not stall out. Step 8 runs the task once in every frame, with the frame's own
    `now`, as a job the frame waits for. So the session half is given the same calls in
    the same order, and the packer the same instants, whatever the workers do: what a
    client is sent is a function of the frames, their `now` and the seeds. Four ticks
    are longer than the one region's diff on record, so a frame that is due one
    document seldom waits for it. They are not longer than a join's documents, which
    are made one after another: each frame before the fourth waits for its packer's
    job behind one document at the most, and the frame that is due the documents waits
    for the last of them, about half a second in all for nine on one worker, by
    arithmetic and no reading. The delay buys a recorded run no time there, and what
    the run sends is the same.
  - *What `Recorded` asks.* Three things, of which `serve` checks the first. The server
    streams under `StreamPace::Lockstep`: under `StreamPace::Free` the tick a region
    loads at follows the machine, and with it a held join's admission, a cut's
    `unavailable` and a request's `Ended`. The caller pumps the network half itself, at
    fixed points between frames and with instants of its own, and never through a
    `NetworkThread`, whose run is no function of its seeds (`crates/net/README.md`).
    And each whole `Client` of the run meets *A recorded client*, below.
  - *A closed end.* Step 1 ends by reading `ServerSession::closed()`. If it is true
    the frame does nothing more and fails with an error of kind `Cancelled` from `Source::Net`,
    which is `Stop`, with the server kept: the network half was dropped or closed,
    which only the caller does while the server runs, and no client can be sent
    anything. The poll has read the last events by then, and they enter no tick. The
    caller ends as after any `Stop`. `closed()` is also `true` once the packer's task
    is dropped, which an executor's shutdown does to a job that is out: step 1 looks at
    the job first so that such a frame has the one answer below.
  - *An executor that shut down.* Where the packer's job, at step 1's look or where
    the frame waits for it, or a task the frame waited for, comes back `Cancelled`,
    the frame fails with that kind and no server
    (`NetServerError::server` is `None`): the packer's task was dropped with its job,
    and the server underneath is dropped with what is left, as after a cancelled run.
    A binary shuts its executor down last, so none of its runs meets this.
  - `NetOutput::session_ticks` holds each tick of the frame whose sync point applied a
    `Join` or a `Leave`, and each tick `cut` returned for a request with `full` set. A
    join's documents are exported at the second, which is later than the first.
  - *A stop.* `NetServer::stop(executor)` ends every connection with `EndReason::Left`
    and closes the end (`ServerSession::shutdown`), takes the packer's task back from
    its job, awaits the task that makes documents where it is out, drops what it made
    and what waited for it, and resolves to the
    `Server`. No `Leave` enters a frame: the world keeps its players' rows, as a world
    that stops does. The caller pumps the network half until it is `closed`, which
    sends the ends.
  - *The server underneath* is read through `NetServer::server` and never borrowed
    mutably: a caller that stepped it or set its scale behind the session would leave
    the packer a tick or a scale short. So a server with clients takes no save point.
  - *What crosses threads.* A region's export is moved into its task and freed there.
    The document is an `Arc<RegionRelevance>` the task returns; the server holds it
    until it is handed over, and the packer and every client's channel share it after.
    The packer's task is moved into its job, a future spawned on the background class,
    and comes back in the job's value; while it is out the server calls nothing on it.
    `NetServer::stop` awaits both kinds of task and drops what they return.
- **Seats: who a player is** (lane `server-net`; decision 5.8).
  - A player's key names a seat while the server holds one for it, and no one
    otherwise. The table from a key to a seat is this crate's, outside the determinism
    boundary: it is in no save, no journal and no hash, and a key is never logged.
  - *Events.* An event that names a player (`Ready`, `Unready`, `Resync`) is dropped
    where its connection does not hold that player's seat when the event is read:
    `ServerSession::poll` drops what a replaced connection says only from the poll after
    the one that replaced it, so within one batch the seat is this crate's test.
    `Connected` with a key that holds no seat makes one. The seat is given the
    next `PlayerId` of a count that starts at one and gives no number twice in a
    session. `SessionEvent::Join` for `config.join_region(player)` and
    `ReadinessChange::Withdrawn` for that player and region enter the next tick, so the
    player is held from its first tick. The connection is admitted in step 4 of the
    frame whose tick applies the join.
  - *A join and a leave before a tick.* The frame's map holds one session event a
    player. Where `Connected` and then `Disconnected` of a new key are both read before
    a tick runs, the `Leave` replaces the `Join`. The sync point applies a `Leave` that
    finds no row and no held join, which does nothing, and the `Withdrawn` that came
    with the join finds no join and is dropped (`crates/sim/README.md`, "Readiness").
    The seat is gone and its number is not given again.
  - *A seat taken.* `Connected` with a key that holds a seat gives the seat to the new
    connection, with its `PlayerId` and its character. No session event enters a tick
    for it, and a journal holds none. The old connection is ended first, in both cases
    and by this crate (`ServerSession::end(old, EndReason::SeatTaken)`), before anything
    is asked for the new one. `admit` ends the old one only where it admits the new,
    and it is ignored for a connection the session has reported ended: a new connection
    whose `Disconnected` is in the same batch would leave the old one admitted for a
    player whose seat that end then removes. If the seat's join has applied, the new
    connection is then admitted at once, with the player's own entity resolved again
    from the world by step 4's rule; where the player has no such row any more, the new
    connection is ended with `EndReason::JoinEnded`, the seat removed and a `Leave` put
    into the next tick. If the join is still held, the new connection waits for it as
    the old one did. In both cases the player's readiness is withdrawn through the
    frame: `Withdrawn` enters the next tick for every region in
    `PlayerReadiness::of(player)`, and every `Ready` of that player still pending
    becomes `Withdrawn`.
  - *The old connection's end* is no leave: its `Disconnected` finds a seat it no longer
    holds and changes nothing, then and when its timeout would have passed.
  - *A leave, a timeout, a drop.* `Disconnected` for the connection that holds a seat
    removes the seat and puts `SessionEvent::Leave` for its player into the next tick,
    whatever ended it. After that the key names no one, and a connection that presents
    it joins as a new player. Where the transport reported the end
    (`Ended::Transport`), it is first given to the policy as an error of kind `Network`
    from `Source::Net`, which answers `Disconnect`: the same leave, logged.
  - *Readiness.* `Ready` and `Unready` put `ReadinessChange::Ready` and `Withdrawn` for
    the event's player and region into the next tick. The map holds one entry for a
    player and a region, so of two events of one frame the later stands; one from a
    connection that does not hold its player's seat never reaches it (*Events*). At a
    resync the packer reports `Unready` for each region that was ready, and the server
    adds nothing. A `Resync` event is counted and answered by the packer alone.
  - *A join that cannot load* (decision 5.15). A join whose region's request has ended
    (`RequestState::Ended`) is ended: at `Connected`, when the region's state is
    already `Ended`, with `EndReason::JoinEnded` and no seat and no session event; and
    in step 2 of a later frame, for a held join, with `EndReason::JoinEnded`, the seat
    removed and a `Leave` for its player in the next tick. The `Leave` takes the join's
    anchor out of the ring, the lifecycle cancels the request, and the next join asks
    again. The driver retries nothing.
  - *A leave returns every table to its size.* `NetStats` are gauges: after a player's
    `Leave` has applied and its documents were handed over or refused, each stands where
    it stood before that player's `Connected`.
  - *An error of a session call* (`inputs`, `cut`) is `Source::Net` with the call's
    kind, which is not `Network`: `Stop`. Such a failure is an order this crate kept
    wrong and no client's doing.
- **A request's state** (lane `server-net`).
  - `Streamer::state(region)` and `Server::request_state(region)` read what the driver
    holds of a region, as of its last poll: `Idle`, `Loading`, `Loaded`, or `Ended` with
    the kind of the refusal that ended the load (`StreamRefusal::Loader`,
    `StreamRefusal::Load`). A budget's refusal is `Loading`: its request waits.
  - *A kept region's reset* is not in milestone 4 (D201). An entity leaves a server's
    world without a despawn in three ways, and the bind of one that had a predicted
    origin would then outlive it: a kept region's record is discarded; a region is
    replaced in one frame under `Directed` by a bundle that lacks the entity; an export
    a driver took is discarded. No path of this milestone does any of the three. The
    driver keeps each unload's export until its region loads again and discards none,
    the in-place reload replaces a region with its own state, and a client's worlds
    need no bind removed. So `Server::forget`, and the call `lactose-ecs` would gain to
    remove a bind, are not built: the milestone that has a caller builds both. The rule
    they will hold stands (D201; `docs/verification.md`, "Binds across a save", part
    3). Such an entity is live nowhere and kept nowhere, so its bind is removed and
    every reference stored under its predicted key is stored under its `NetId`, which
    is what a process started from the server's next save holds (D142).
- **A client's two worlds** (lane `client-worlds`; architecture sections 9.2, 9.4 and
  14). The rules below restate four older texts of this file, which stand until that
  lane's merge rewrites them: `Client::push` and steps 2, 5 and 8 of "The client's
  frame", and "Streaming", *The remote client*. That merge also removes the two
  bullets of "Not in this crate yet" on the reason of a resync and the replicated world.
  - `build_client` builds the replicated world (`WorldKind::Client`, `Directed`) beside
    the prediction world, from the same configuration, at `accepted.tick`, with
    `lactose_net_api::ReplicatedHook` as its hook, as `JoinAccepted` and
    `crates/net-api/README.md` say. The join's full frame has that tick, and the rule
    of the full frame below sets the world one tick back for it, so that the step for
    `accepted.tick` is the one that applies it. It loses its `entity` parameter, which
    is `accepted.entity`: the one signature of this crate that lane changes.
  - *The solver pool.* The two worlds do not share one. No physics system runs in a
    `WorldKind::Client` world, so the replicated world's backend is given a pool of one
    thread that never wakes, and the prediction world keeps the pool `build_client`
    sizes today. `Client::shutdown` waits for both pools' threads to exit.
  - *The replicated world's steps.* It steps once for each server tick, in order, up to
    the newest tick its inbox has accepted, and at most `CATCH_UP_CAP` ticks a client
    frame; what it still owes it steps in the frames that follow. Its fold is made
    before every step, from the frames due at that step, as the prediction world's is.
    It is stepped before the prediction world.
  - *It skips no tick but to a full frame.* When its inbox holds a full frame whose
    tick is not the tick after the world's, the world's tick is set to the tick before
    the newest such frame's (`World::set_tick`), between runs, and its next step pops
    that frame with every frame queued before it. Two cases meet it. A full frame more
    than one tick ahead, after a resync or a hold: the ticks passed over carried
    nothing a full frame does not replace, and stepping them would keep a join's or a
    resync's regions from the world, and their acknowledgement from the server, by a
    quarter of the wait. And a full frame at the world's own tick, which is a join's:
    the world is built at, or by `rejoin` set to, `accepted.tick`, which is that
    frame's tick, and it steps only up to the newest tick its inbox has accepted, so
    without the rule the frame would wait in the inbox until a later one came. So in
    every case the step that applies a full frame is the step for that frame's tick. A
    full frame's tick is never zero: a server's first step runs tick one.
  - *What the cap leaves.* The frames a hold kept behind its full frame are deltas, and
    the replicated world steps each: a hold of `HOLD_LIMIT` leaves three hundred ticks.
    The cap is four a client frame and one new tick arrives in each, so the world gains
    three a frame and is level after a hundred client frames. Lane `client-worlds`
    measures that against the frame and decides whether the cap stands
    (`docs/verification.md`, "The client's replicated world steps once per server
    tick").
  - *`Client::push`.* Every frame enters at once, between runs. A frame whose tick is
    not after the newest this client was pushed is refused, logged, and `false`. An
    accepted frame goes into the hold if the hold keeps a frame or the frame is `full`,
    and into both inboxes otherwise; while a full frame waits in the prediction world's
    inbox, the frame waits behind it for that inbox (*The hold*). A frame the hold
    takes, and one that waits, is accepted: `true`. An accepted frame is read where it
    is pushed, held or not, for two things: where the player's own character is (*The
    player's own region*), and what it says of each region's content, which is rows 1 to
    6 of *The table*, below.
  - *The hold.* A full frame is kept out of both inboxes, with every frame pushed after
    it, in order. It waits for the regions row 9 of the table names. It ends in the
    first `Client::frame` that finds it waiting for none, or `HOLD_LIMIT` passed since
    the `now` of the first `Client::frame` that found the frame held. The held frames
    are then pushed in their order: all of them into the replicated world's inbox, and
    the full frame alone into the prediction world's. The prediction world pops a full
    frame in a step of its own. The frames behind it enter that world's inbox once it
    has popped the full frame, and a re-join or a newer full frame drops them as it
    drops held ones. `ClientOutput::held` is the held frame's tick while the hold
    stands, and says nothing of the frames that wait behind a full frame the hold has
    let go.
  - *A full frame is the last frame of its step,* in either world. The replicated world
    steps one server tick a step, and its step that pops a full frame pops it with the
    frames queued before it and none after (*It skips no tick but to a full frame*). The
    prediction world is ahead of the server, so every frame in its inbox is due at its
    next step, and one step would pop a full frame and the frames behind it together. A
    sync point loads its bundles in ascending region order, whichever frame each came
    from (`crates/sim/README.md`, "Regions"). So where an entity moved between the full
    frame's stamp and that of a `Relevant` behind it, for a lower region, the later
    document was loaded first and the full frame's own was the one refused: a second
    failure for a region whose content is sound, where the frame is the one its first
    failure asked for (`a_full_frame_is_the_last_frame_of_its_step`; the order is that
    of `two_documents_that_place_one_entity_are_resynced_once` in `lactose-net-host`'s
    tests). So while a full frame is in the prediction world's inbox the client pushes
    nothing into that inbox behind it. The frames wait in the client, in their order:
    those the hold kept behind the full frame, and those pushed since. They are pushed
    after the first step of that world that leaves its inbox empty, which is the step
    that popped the full frame, since it was the newest frame there: between two steps
    of one client frame where the pacer grants several, and before the next frame's
    steps otherwise. The price is one step: the frames behind a full frame reach the
    prediction world a step after it, which is a client frame later where the pacer
    grants one. The frames queued before a full frame are popped with it, as they were,
    and it replaces them. A frame that waits was read for content where it was pushed,
    as a held one is (rows 1 to 6). It is a frame and no change a world keeps: the full
    frame's step drops what the world keeps and not the frames behind it. A resync of
    the prediction world keeps them as it keeps its inbox, and step 8's hint counts
    them: it is the newest tick `push` accepted for that world, in its inbox or waiting,
    so one resync still lands at or beyond every frame the client holds for it. Nothing
    of `crates/net-api/README.md`, "The staged frame", moves. With the full frame last
    in its step, *A step that pops several frames* leaves no entry of that frame out for
    a frame behind it, and a `Mode` behind a full frame reaches the world a step later,
    after the frame's loads and in the server's order (row 13).
  - *A second full frame.* A full frame pushed while the hold keeps one replaces it and
    every frame held before it, and its limit starts again. A full frame pushed while
    frames wait behind an earlier one for the prediction world's inbox drops them from
    that wait, where it is pushed; the replicated world's inbox keeps them, and its step
    that pops the new frame replaces them. What the replaced and the dropped frames said
    of a region's content was read where each was pushed, and the new frame is read as
    any full frame is (rows 1 and 2).
  - *A re-join.* `Client::rejoin(accepted, lead)` is a new session over the worlds the
    client holds, between runs. Both inboxes are reset, the hold is emptied, whatever it
    kept, the frames that wait behind a full frame for the prediction world's inbox are
    dropped, and the newest tick `push` compares with is forgotten, so the join's full
    frame is accepted whatever its tick. The replicated world's tick is set to
    `accepted.tick`, as `build_client` builds it, and the join's full frame sets it one
    back as it does there. The prediction world is resynced to `accepted.tick + lead`,
    with `accepted.player` and `accepted.entity` as its local player. The pacer is
    resynced at the next frame, the clock estimate is dropped and step 5's record is
    cleared. What it does to a region's content is row 16. `Client::stopped` is cleared,
    and `Client::own_region` is `None` until the join's full frame is pushed.
  - *A recorded client.* A recorded run with a whole `Client` in it is a function of
    its inputs only where the client's store published all the content the run names
    before the client's first frame, and lets none of it go: its index is fixed and
    its memory budget refuses nothing, as *What `Lockstep` asks of the store* asks for
    a server. Every lookup then answers `Ready` in the first frame that looks, by the
    rule of *A lookup*, whenever a try's task returns. A run in which a client's
    content fails or arrives late is not such a function: the frame a lookup answers
    in follows the store's work, and `ClientOutput::ready` carries it to
    `TickInput::readiness`. A test of those paths records nothing under SOUR.
  - **A region's content.** What a client does with one region's content, from the push
    of a frame that names the region to both worlds' folds, is one state machine a
    region. Its states are *A region's standing*, its events are the rows of *The
    table*, and each cell says what becomes of the region's tries and their holds, of
    its standing, of the request for a full frame and of what each world folds. The
    bullets from here to the table are its terms. Those after it, down to *What the
    table promises*, say why and add no rule. `tests/content.rs` is a model of the
    table over plain values, with no store and no world: its client is written from the
    rows, each sequence the reviews of D201 found is a script of it, and its seeded
    runs hold *What the table promises* after every push and every frame. Lane
    `client-worlds` ports it over the real client. The port is a unit test under `src/`,
    which reads a region's standing and tries. Where the model lists several requests of
    one frame, the client gives the one *The request* names.
  - *A document* is one `Relevant` of one region. Its region and its `stamp` name it,
    as they name it to the server in `ClientReady`.
  - *A try* is what the client holds for one change of one region: the holds one
    background task takes on the client's store, and the one answer the client keeps
    for them. A **document try** is a `Relevant`'s. It is a hold on the set of the
    region's one baseline asset (`AssetResidency::hold`, of `RegionBaseline::id` of the
    document's hash) and, where the document carries a table, a hold on that table
    (`AssetResidency::hold_table`; `crates/asset-api/README.md`, "Residency", *A hold
    on a table*). A document whose `assets` is `None` has the baseline's hold alone, and
    the bundle built from it has `assets` `None`: no empty table is held in its place,
    which would answer `Ready` and run the region `Simulated`. An **`Assets` try** is an
    `Assets`'s: one hold on its table. It stands behind the document try its region had
    when its frame was pushed, and its name is its region and that frame's tick. A
    region has one document try at the most, its newest, and one `Assets` try at the
    most, the newest behind that document: these are **the region's** tries. A try that
    is the region's no longer is **over**, and a try that is over is never the region's
    again.
  - *A try's task.* A try's holds are taken by one background task
    (`Executor::spawn(WorkerClass::Background, ..)`), spawned where the try begins. It
    owns a clone of the store's handle and nothing of the client, and returns the
    holds' names: a hold is a step of the store, which may wait behind another step. The
    client keeps the task until it has returned and never drops it: a task that is
    dropped is cancelled, and one still queued would then take no hold at all. The
    client places no claim (`request`, `request_newest`), so it counts none and never
    calls `unload`.
  - *A lookup* of a try is made in each `Client::frame` while the try is its region's
    and has not answered. Once the task has returned it is `pinned` of the try's holds:
    `Ready` when each is, `Failed` when one is, `Pending` otherwise; and a baseline that
    is `Ready` is checked as `RegionBaseline::lookup` checks one, so an asset of another
    kind, or a baseline of another content hash, is `Failed` with
    `ErrorKind::InvalidData`. Before that it is what the store answers without the holds
    (`RegionBaseline::lookup`, `PinnedTable::pin`) where that is `Ready`, and `Pending`
    otherwise. So content that is published already answers in the first frame that
    looks, whenever the task returns, and a `Failed` is taken from a hold alone. An
    answer of `Ready` or `Failed` is taken once and kept with the try, a `Ready` with
    the handles it holds: a try that has answered is not looked up again, so no later
    step of the store changes what a region is loaded from.
  - *A region's standing* is one of four, and the count of its failures follows from
    it. **`Clear`**: none counted. **`Asked`**: one, and no full frame pushed since. A
    full frame alone tries the region. **`Retried`**: one, and a full frame pushed
    since. Its next failure puts it out. **`Out`**, with a `RegionFault`: two.
    `Client::out` holds exactly the regions that are `Out`, each with its fault. A
    region no frame has named is `Clear`. The four names are this text's and the
    model's: the facade shows a standing through `Client::out` and nowhere else.
  - *What a world holds.* Each world **holds** a region from the document try whose
    document it loaded, and **shows** one table for it: the document's own, which may
    be none, and then that of the newest `Assets` try it folded. A region an earlier
    change of the same step loads counts as held (rows 12 and 13), and what the step
    folded over a load its sync point refuses goes with it. A world's step reads
    the frames due at it in order. A full frame among them replaces every frame before
    it: the step unloads every region the world holds and drops every change the world
    keeps, before the frame's own changes are read. An `Irrelevant` unloads its region
    and drops what the world keeps of it. A change a world **keeps** waits in that
    world: each of its later steps reads what it keeps of a region before the frames
    due, oldest first, and stops at the first that waits still, with every later change
    of the region it reaches kept behind that one, in order. A kept change has no limit;
    one kept for `HOLD_LIMIT` is logged at `warn`, once, with its region. A change a
    world **leaves out** is folded by no step of that world, then or later, and is no
    failure by itself.
  - *The table.* A frame holds one change a region, and rows 2 to 6 read it where the
    frame is pushed; row 1 reads a full frame for every region it does not name. Rows 7
    to 15 and 17 are read in each `Client::frame`, in this order: the lookups (7, 8),
    the hold (9), each step of the replicated world and then of the prediction world
    (10 to 13, and 15 at the step's end), the releases (17). Row 14 is what rows 8, 9
    and 11 mean by a failure. In a cell, `→` is a change of standing, and a cell with
    none leaves the standing as it is. **Begins a document try**: the try is the
    region's from then, and the region's earlier tries, of both kinds, are over. **The
    tries are over**: the region has none from then. **Asks**: the frame's
    `ClientOutput::request` (*The request*). "Nothing" is no try, no hold, no change of
    standing and no request.

    | | When | `Clear` | `Asked` | `Retried` | `Out` |
    |---|---|---|---|---|---|
    | 1 | A full frame is pushed that does not name the region | The tries are over. | `→ Retried`. The tries are over. | The tries are over. | `→ Retried`, so the region leaves `Client::out`. The tries are over. |
    | 2 | A `Relevant` is pushed in a full frame | Begins a document try. | `→ Retried`. Begins a document try. | Begins a document try. | Out by `Limit`: begins a document try, which the hold does not wait for (row 9) and no world folds (row 11); it is looked up for row 7. Out by another fault: nothing, and each world leaves the document out. |
    | 3 | A `Relevant` is pushed outside a full frame | Begins a document try. | Nothing, and each world leaves the document out. | Begins a document try. | As row 2. |
    | 4 | An `Assets` is pushed | Where the region has a document try: begins an `Assets` try behind it, which is the region's `Assets` try from then; the `Assets` try before it is over; the document try stands, with every hold it has. Where it has none: nothing, and each world leaves the change out. | Nothing, and each world leaves the change out. | As `Clear`. | Nothing, and each world leaves the change out. |
    | 5 | A `Mode` is pushed | Nothing (row 13). | Nothing (row 13). | Nothing (row 13). | Nothing (row 13). |
    | 6 | An `Irrelevant` is pushed | The tries are over. | `→ Clear`. The tries are over. | `→ Clear`. The tries are over. | `→ Clear`, so the region leaves `Client::out`. The tries are over. |
    | 7 | A lookup of one of the region's tries answers `Ready` | Kept with the try. | Kept with the try. | Kept with the try. | Out by `Limit`, and the try is the document try: `→ Asked`, so the region leaves `Client::out`; asks, with `Divergence`. Otherwise kept with the try. |
    | 8 | A lookup of one of the region's tries answers `Failed` | A failure, `Lookup` (row 14). | Kept with the try, and no failure. | A failure, `Lookup` (row 14). | Out by `Limit`: the tries are over, and the region stays out. A region out by another fault has no try. |
    | 9 | The hold reaches `HOLD_LIMIT` while it waits for the region. It waits for a region that the held full frame names with a document, while that document's try is the region's and has not answered and the region is `Clear` or `Retried` | A failure, `Limit` (row 14). The try stands and its loads go on. | Not waited for. | A failure, `Limit` (row 14). The try stands and its loads go on. | Not waited for. |
    | 10 | A world's step reaches a `Relevant` whose try is over | The world leaves it out. | The world leaves it out. | The world leaves it out. | The world leaves it out. |
    | 11 | A world's step reaches a `Relevant` whose try is the region's | By the try's answer. None yet: the world keeps the change. `Ready`: the bundle is built from the document and the answer's handles (`RegionRelevance::to_bundle`) and the step's sync point loads it; the world then holds the region from this try and shows the document's table. A bundle that cannot be built is a failure, `Bundle`, and a load the sync point refuses is a failure, `Refused` (row 14); the world leaves the document out. | The world leaves it out. | As `Clear`. | The world leaves it out. |
    | 12 | A world's step reaches an `Assets` | The world leaves it out where its try is over, or where the world does not hold the region from the document try it stands behind. Otherwise by the try's answer. None yet: the world keeps the change. `Ready`: folded (`TickInput::assets`), and the world shows its table. | The world leaves it out. | As `Clear`. | The world leaves it out. |
    | 13 | A world's step reaches a `Mode` | Folded where the world holds the region; kept behind a change of the region the world keeps; dropped otherwise. | As `Clear`. | As `Clear`. | As `Clear`. |
    | 14 | A failure: a `Failed` of row 8, the limit of row 9, a bundle or a refusal of row 11 | `→ Asked`. The error goes to the policy as `Source::Cooked`, which answers `Resync`. Asks: with `AssetFailure` for `Lookup`, with `Divergence` for the other three. The tries stand. A world that alone holds the region from the region's document try unloads it at its next step; a region both worlds hold stays as they hold it. | No row counts a failure here. | `→ Out` with the fault. The error goes to the policy as `Source::Region`. Asks, with `Divergence`, where the fault is `Refused` by the prediction world, whose refusal resynced it; for the other faults, and for a refusal by the replicated world, nothing is asked. The tries are over, but for `Limit`, where they stand. A world that alone holds the region from the region's document try unloads it at its next step. | No row counts a failure here. |
    | 15 | A step ends with both worlds holding the region from the region's document try, for the first time for that try | Acknowledged: `ClientOutput::ready` of the frame holds `ClientReady` with the region and the document's stamp. | No world loads a region that is `Asked` (row 11). | Acknowledged, as `Clear`. `→ Clear`. | No world loads a region that is `Out` (row 11). |
    | 16 | A re-join (`Client::rejoin`) | The hold is emptied, both inboxes are reset and the frames that wait behind a full frame are dropped, so what they held of the region is gone, and each world drops what it keeps. The standing, the tries and what each world holds stand, until the join's full frame is pushed and read as any full frame is (rows 1 and 2). | As `Clear`. | As `Clear`. | As `Clear`: the region stays in `Client::out`. |
    | 17 | A try is over, no world holds a region from it or shows its table, and every try this client has begun has had its task return | The try's holds are released (`AssetResidency::release`), each once, by a detached background task spawned in the first frame that finds all three so. | As `Clear`. | As `Clear`. | As `Clear`. |
    | 18 | The client ends (`Client::shutdown`, or its drop) | Every try is over. Each try's holds are released by a detached task that first awaits the try's own task where that has not returned. | As `Clear`. | As `Clear`. | As `Clear`. |

  - *Why holds, and why at the push.* A hold's `Failed` never carries a failure recorded
    before the hold was taken: taking it retries a version that failed, and its answer
    is `Pending` while that retry is in flight. So the one more try a failed region is
    given is answered by its own load and not by the failure that asked for it, and so
    is the try of a region that left relevance and came back. Read without a hold, the
    old failure stays the answer until the retry ends. And a hold keeps resident the
    versions the server named, whatever the client's own index says is current, and
    lets them go when the region does; what those versions declare is loaded as the
    index names it, which is a limit (`crates/asset-api/README.md`, "Residency", *A hold
    on a table*, *What a table hold does not pin*). A try begins where its frame is
    pushed, held or not, so that nobody has to ask for a region's content later and the
    hold has only to wait.
  - *Why a try is a document's* (rows 10 and 11). A frame is read for content where it
    is pushed and folded later: by the prediction world after the hold, and by the
    replicated world as much as three hundred ticks after that. A region can leave and
    come back between the two, so a world can reach a `Relevant` whose region has a
    newer document by then. Loaded from "the region's try" it would be built from the
    newer document's table, which `to_bundle` does not check, or fail as a `Bundle`
    fault the region did not earn. So a document is loaded from its own try or not at
    all, and one whose try is over is left out. The other form, an answer kept until
    both worlds have folded the document, was not taken: it keeps holds for a document
    the server has taken back, and loads in one world a region that world unloads a
    few steps later. What the replicated world then does between the two documents is
    nothing new. It never held the region from the first, so the region was never
    acknowledged from it (row 15), and the server names no entity of a region outside a
    full frame before that acknowledgement. A full frame's own spawns into a region its
    step left out are entries into a region the world has not loaded, which the hook
    logs and skips (`crates/net-api/README.md`, "The staged frame").
  - *Tried by a full frame alone, and where that ends* (rows 2, 3 and 4). A region that
    is `Asked` has asked for a full frame, which replaces whatever a frame before it
    said: a `Relevant` or an `Assets` pushed before that frame is neither tried nor
    folded, and is no failure. The rule ends where a full frame is pushed, named in it
    or not: from `Retried` the region is tried as any region is, so an `Assets` in the
    frame behind the full frame that retried it gets its try and is folded, and the
    region does not stay on a table the server has replaced. Standing is read where a
    frame is pushed, so a full frame tries the regions that were not out when it was
    pushed. One that comes back from the limit while the frame is held (row 7) is
    `Asked`: that frame's fold leaves it out, and the full frame it asked for tries it.
  - *A full frame that does not name a region* (row 1) ends the region's tries, and
    each world unloads the region in the step that pops the frame. It says one of two
    things, which the client cannot tell apart. The region left the client's relevance,
    and the frame replaced the `Irrelevant` that would have said so. Or the server left
    the region out of a frame that would have named it, because its document was
    refused or the frame did not fit, and sends its `Relevant` again later as it does
    any region's. For the first, an `Irrelevant`'s answer is right: a clear count. For
    the second that answer never ends, since the frame may be the one the region's own
    failure asked for: a client on which the region's content is broken then asks for a
    full frame at every entry (`a_region_left_out_of_every_full_frame_goes_out`).
    Leaving a count of one and clearing a region that is out, the review's fix by the
    letter, never ends either where two such regions stand: the full frame one asks for
    clears the other (`two_regions_left_out_do_not_clear_each_other`). And leaving a
    region that is out where it is loses the first case: a region that left by a full
    frame and came back would stay out, with no `Irrelevant` left to clear it. So such
    a frame leaves a region that has a count at one, with a full frame behind it,
    whatever the count was: its next `Relevant` is its last try, and its failure asks
    for nothing, but where it is the prediction world's refusal (*Every resync of the
    prediction world has its request*).
  - *What clears a count.* The acknowledgement (row 15) and an `Irrelevant` (row 6), and
    nothing else: not the full frame a failure asked for, not a full frame that does not
    name the region, and not a re-join. A region out by the limit whose content came
    after all goes back to `Asked` (row 7), which clears nothing: its next failure puts
    it out again.
  - *Why the document's holds stay through an `Assets`* (row 4). An `Assets` replaces
    what a region shows and nothing of what it was loaded from. Were it a try that took
    the document try's place, the first widening of a region would release its
    baseline's hold, the store would let the baseline go, and the next resync would
    read it again while its full frame was held
    (`an_assets_change_keeps_the_baseline_held`). So an `Assets` try stands beside the
    document try. A region's holds are its document try's and its `Assets` try's, with
    those of an earlier `Assets` try for as long as a world shows its table (row 17);
    and a newer `Relevant`, the region's leaving, its going out and the client's end
    end all of them, whether or not an `Assets` was ever folded
    (`a_table_never_folded_is_let_go_with_its_region`). The hold on the document's own
    table is kept with the baseline's and is not the first `Assets`'s to replace: a
    world that has yet to load the document, which the replicated world may be for a
    hundred frames, builds its bundle from that table
    (`a_documents_own_table_stays_with_its_baseline`). The price is that after a hot
    reload the versions of a document's first table stay resident until the region's
    next document.
  - *Why an `Assets` with no answer is kept* (row 12). A widening names an asset the
    client usually lacks, so no answer yet is the common case. Dropped, the region would
    stay on its old table, or `Frozen` where it had none. A `Mode` behind it waits with
    it, so the two are folded in the server's order.
  - *In both worlds or in neither* (row 14). A region one world alone holds is never
    acknowledged, and its entities would be shown or predicted on one side only. So
    where a failure finds one world holding the region from the document that failed,
    that world unloads it at its next step, and the other never loads it: the region is
    `Asked` or `Out`, and row 11 leaves the document out, which for the replicated
    world may be three hundred ticks later. A region both worlds hold when a failure is
    counted, which an `Assets` that failed leaves, stays as they hold it until the full
    frame the failure asked for. One state is outside the rule: a re-join drops what
    the replicated world had yet to fold, so a region the prediction world alone had
    loaded stays so until the join's full frame is folded.
  - *Every refusal counts* (row 11). A sync point that refuses a region's bundle is a
    `Refused` fault whatever the cause, a world that holds one of the bundle's entities
    in another region among them. The client cannot tell that cause: the error is
    `InvalidData` with a message, and a test of its own after the step finds the entity
    gone where the same step's hook applied its tombstone. Such a refusal can only be of
    a `Relevant` outside a full frame. A full frame is the last frame of the step that
    pops it, in either world (*A full frame is the last frame of its step*); that step
    unloads every region before it loads any, and the frame's documents are cut at one
    stamp, in which no entity is in two regions. A region that is `Asked` is tried by a
    full frame alone, so this refusal is a region's first failure wherever the full
    frame that answers names the region: it asks for a resync, and that frame cannot
    meet the cause again. It is a second failure in one corner: the region is `Retried`
    because a full frame did not name it (row 1), and its next `Relevant`, outside a
    full frame, meets the cause. The region is then out until its next `Irrelevant`, or
    until the next full frame that does not name it, which gives it one more try
    (`a_second_refusal_outside_a_full_frame_puts_a_region_out`).
  - *Every resync of the prediction world has its request* (row 14). A refusal by the
    prediction world's sync point resyncs that world (*The resync a failure makes*),
    which empties its ring and clears its record: the world then predicts from what it
    has until a full frame rebuilds it, and `app` is to ask for that frame
    (`crates/predict/README.md`, `Predictor::resync`). A resync with no request leaves
    the world waiting for a frame nobody sends. So a region's second failure asks, with
    `Divergence`, where it is the prediction world's refusal, although the region goes
    out and the frame that answers tries nothing of it. The other three faults enter no
    world and a refusal by the replicated world rolls nothing back, so for those a
    second failure asks for nothing
    (`every_resync_of_the_prediction_world_has_its_request`). Where the region is the
    player's own, the frame stops and gives no output (*`Stop`*); a stopped client runs
    nothing until `rejoin`, which resyncs the prediction world again, and the join's
    full frame rebuilds it. No form was found that has neither the stale world nor the
    request and adds no state: the resync is what keeps a rollback from applying the
    refused bundle again, and `lactose-predict` has no call that takes one bundle out of
    its ring. The rule brings back a loop, with a bound. A region whose document the
    prediction world refuses every time, and which the server leaves out of every full
    frame, goes round: the full frame its refusal asked for does not name it, so it has
    one more try (row 1); it enters again, is refused, goes out and asks; and that frame
    does not name it either. The loop costs one full frame for each time the region
    enters again. A region a full frame left out enters again no sooner than
    `CUT_RETRY_TICKS` later, one second, and the server cuts one full frame a client
    asked for in `RESYNC_SPACING_TICKS` at the most, five seconds (`lactose-net`), so it
    is one full frame in five seconds as the two stand. It needs both defects at once,
    and the prediction world to be the one that refuses: the replicated world steps
    first, so a document both would refuse is refused there wherever that world is
    level, which resyncs nothing. Either defect alone is quiet. A region the prediction
    world refuses and the full frames name asks twice and is out, and the second frame
    tries nothing of it. A region left out whose fault is a `Lookup`, the common one, a
    `Bundle` or the replicated world's refusal asks once, goes out at its second failure
    and asks no more, whatever full frames follow
    (`a_region_refused_and_left_out_costs_one_full_frame_an_entry`,
    `a_region_left_out_of_every_full_frame_goes_out`).
  - *Out by the limit* (rows 7 to 9). The limit is no proof of a damaged file, since a
    store may only be slow. So a region out by `Limit` keeps its tries, whose loads go
    on, and a `Relevant` pushed for it begins a try that no world folds. When its
    document try answers `Ready` the client asks for one more full frame and the region
    is `Asked`: that frame tries it once, and a failure then puts it out again, by
    whichever fault. A `Failed` ends the tries and leaves the region out.
  - *A budget's refusal is a failure* (row 8). A lookup that answers `Failed` with
    `ErrorKind::ResourceExhausted`, the client's store refusing a version for its
    memory budget, is a `Lookup` failure as any other `Failed` is. This is meant. A
    server's driver waits and tries such a region again ("Streaming", *Failures*),
    since a server cannot run without a region and its own unloads free the budget. A
    client has no step that waits on a budget, and what frees its budget is the regions
    the server takes from it. Its one more try is the full frame's, whose new holds
    retry the load a round trip later. A client whose budget refuses then too plays
    without the region, and the fault's error keeps the kind, so a caller tells a
    budget from a damaged file where `Stop` reports it.
  - *Why a release waits for every task* (row 17). A release that runs before a newer
    hold of the same content is taken cancels a load the newer try wants, or lets go
    content a world is about to load. Before its task returns a try answers from what
    is resident (*A lookup*), which may be resident by an older try's holds alone.
    Moving the older task into the newer try's task, as the streaming driver does for
    one region's holds, covers a try that took another's place
    (`a_release_waits_for_the_newer_holds`). It does not cover a try that took nobody's
    place and still reads what an older one holds: a region that leaves and comes back
    in one frame, or a region that leaves as another is widened to a version of its
    table (`a_release_waits_for_every_try_begun`). So no release is spawned while any
    try's task is out, and none needs a task moved into it but at the client's end. A
    task is one step of the store, so the wait is as long as the background queue is,
    and a release that waits keeps memory and nothing else. Nothing bounds the wait but
    a frame that finds no try's task out. Lane `client-worlds` logs or counts the
    longest wait and the most tries waiting (`docs/verification.md`, the row on the
    session's constants).
  - *What a release cannot wait for.* One sequence is outside row 17, and no rule of
    the client closes it. A release is spawned and has not run. A `Relevant` is then
    pushed that names content the release is about to let go, and its try answers
    `Ready` in the same frame by the store's answer without holds. The release runs,
    the store lets the content go, and the try's own holds, taken after it, read it
    again: a second read and, while a world still shares the first copy, a second copy,
    until the region's next try. Nothing is shown from wrong content: the answer kept
    the handles it was given. Waiting for the holds before an answer would close it and
    would make the frame a lookup answers in follow the executor, which *A recorded
    client* rules out (`a_region_back_while_its_release_is_on_its_way_is_read_twice`).
  - *What the table promises,* and the model holds after every push and every frame. No
    hold outlives what it was taken for: once every task has returned, a try that is
    over, and that no world holds a region from or shows the table of, is released in
    that frame, and after the client's end no hold is live. None is released that a
    shown or tried region needs: the holds of a region's tries are live, and what a
    world holds of a region, its baseline and the table it shows, is resident, but in
    the sequence of *What a release cannot wait for*. A world loads a document from
    that document's own try, and a document is acknowledged once. A failure is counted
    once a try, and only for what failed: a hold's own `Failed`, a limit that passed, a
    bundle that cannot be built, a refusal. A region is `Asked` or `Retried` after one
    failure at the least and `Out` after two. A full frame's own document is never
    refused for an entity a document behind it placed. A frame asks where a row asks
    and nowhere else: at a region's first failure, at a second that is the prediction
    world's refusal, and where a region out by the limit has its content answer (rows 7
    and 14), so every resync a refusal makes of the prediction world has its request.
    Both worlds hold a region from one document or neither holds it, with three
    exceptions that end by themselves. While one world has yet to fold what the other
    folded: the replicated world after a hold, and the prediction world for the frames
    that wait behind a full frame, or that a newer full frame dropped, until that frame
    is folded. For the one step row 14 allows. From a re-join to the fold of its full
    frame. And once the server has nothing more to send and every load has ended: each
    region it has sent and not taken back is either held by both worlds from its newest
    document with its newest table and mode, and acknowledged, or `Out`; a region it
    has taken back is held by neither world and has no try; no region is `Asked`, and
    the client asks for nothing more; no hold is live but those of the regions' tries;
    and a client whose content is sound has counted no failure and asked for no full
    frame at all.
  - *The player's own region.* `Client::own_region` is read from the frames where they
    are pushed, held or not, in order. A spawn whose key is `JoinAccepted::entity`, in
    a full frame or in any other, sets it to the spawn's region, so a character that
    is despawned and spawned again elsewhere is followed. A `moves` entry for the
    entity sets it to the entry's region, after the frame's own spawn where one frame
    holds both. A tombstone of the entity, and a full frame that holds no spawn of it,
    leave it where it was: the frames have said nothing newer of where the player is.
    It is `None` until a session's first such spawn, and again from `rejoin`. A world
    cannot say it, since a region that failed holds no character there.
  - *`Stop`.* The policy's answer to `Source::Region { own: true }` is `Stop`, and it is
    asked for in two places, once a frame at most. At a region's second failure, where
    the region is `own_region` then. And last in every `Client::frame`, where
    `own_region` is in `Client::out` and the frame has not stopped for it already:
    this finds a character the frames moved or spawned into a region that is out, and
    a re-join's full frame that spawns it into one. The frame fails with the client
    kept and an error of the kind the region's second failure had, which the client
    keeps with the entry, or for the limit an error of kind `NotFound` that names the
    limit. `Client::stopped` then says which region and which fault, so a caller tells
    a failure from the limit by a value. A stopped client runs nothing more:
    `Client::frame` on it fails again with an error of the same kind, until `rejoin`
    clears it.
  - *The request.* `ClientOutput::request` is the one `ResyncRequest` a frame owes,
    with the tick the prediction world stands at. Its reason is
    `ResyncReason::AssetFailure` with the store's failure for a `Lookup` fault (row
    14); `ResyncReason::Divergence { region }` for the other three faults, and for the
    one more full frame a region out by the limit asks for (row 7); and
    `ResyncReason::BehindCatchUp` for every resync of the clock. Where a frame has
    several causes, a region's failure is named before the clock, and the lowest
    region first: one full frame answers them all, since each region that asked is
    `Asked` when it is pushed, or out, which that frame does not try.
  - *The resync a failure makes.* A refusal by the prediction world's sync point
    resyncs that world at its own tick with the pacer untouched, as step 8 of "The
    client's frame" does today. It restarts the ring, so that no rollback applies the
    refused bundle again, and it clears step 5's record of what was reported. The
    other three faults enter no world and a refusal by the replicated world rolls
    nothing back: they resync no world. `ClientOutput::resync` is `Some` where the
    prediction world was resynced, by the clock or by a refusal, and
    `ClientOutput::request` is `Some` in every such frame, a refusal that puts its
    region out included (*Every resync of the prediction world has its request*), and
    in each frame a row asks with the worlds left as they stand (rows 7 and 14).
  - *A run that failed is not a refusal.* A step that refused a bundle ran. A run of
    the replicated world that fails with the world kept is `Source::Replicated { kept:
    true }`, which answers `Resync` as a kept failure of the prediction run does: the
    next frame's step 1 resyncs the pacer and the prediction world to the clock target,
    and its request, with `BehindCatchUp`, brings the full frame. The replicated world
    itself is left as it stands until that frame replaces what it holds.
  - *Counted once, and across the resync.* A failure is counted once for the try it
    failed on: after it the region is `Asked` or `Out`, and no row counts a failure
    there. A refusal a rollback repeats before the resync is step 5's repeat, dropped
    as today, and a frame that stays queued through a pause and is folded again adds
    nothing. The count is not that record: no resync clears it, which is what ends the
    resync a failing region asked for at every full frame.
  - *Failures the server stamped.* Each `StagedFrame::failures` entry goes into
    `TickInput::failures` of the step whose hook pops its frame, in both worlds. An
    asset failure a world takes at step 5 is such a stamp: it is logged and asks for no
    resync, so step 8's clause for an asset failure goes. A failure of the client's own
    store is the `Lookup` fault.
  - *The policy.* A client is built with `ErrorPolicy::MILESTONE_4`. A failed run of
    the replicated world is `Source::Replicated`, decided as `Source::Prediction` is.
  - *What crosses threads.* A frame is an `Arc<StagedFrame>` the hold and both inboxes
    share, with the frames that wait behind a full frame, read and never written. A
    try's holds are taken, and released, on background tasks that own a clone of the
    store's handle and nothing of the client; the client keeps a try's task until it
    returns and never drops one that has not (*A try's task*). What a lookup answers is
    the store's own `Arc`, which the try keeps with its answer, both worlds share once
    each has loaded it, and the last of the three to let go frees. Each world's solver
    pool is its backend's, with its own count of threads that have exited.
- **The policy's table at milestone 4** is `ErrorPolicy::MILESTONE_4`'s doc and
  "Errors", above. From the first lane that routes a session's source, every world is
  built with it: its rows for the sources of milestones 1 and 2 are theirs, unchanged.

**Logging** (architecture sections 19 and 23)

- Everything this crate logs is at target `LOG_TARGET`, `"app"`: the crate's role name, an
  exception to section 19's codename rule like `io` and `physics` (D119, D130), since the
  assembly has no codename and `EnvFilter` matches a directive's target by prefix, so the
  engine's codename `lactose` would also select every `lactose_*` crate's default-target
  events. The policy's responses at `error` for `Stop`, `warn` for `Resync` and `Log`; the
  lifecycle's failures at `warn`; a frame's entry replaced by the store at `info`; a
  refused `push` at `debug`; a frame's `behind` at `debug`.

**The headless app** (architecture section 2)

- `Headless::start(game, config, cooked)` is `start_executor`, `Io::start`,
  `Io::create_dir_all` of `config.saves` when `Some`, then `build_server`; a failure of a
  later step shuts the earlier ones down before returning. `Headless::run(ticks, frames)`
  is `Server::resync(now)` and then the timer root above with `frames` wrapped to return
  `None` once `ticks` ticks have run, so the run ends at exactly `ticks`; the `RunReport`
  counts the ticks, the frames (the last included), the frames reported `behind`, and
  holds `Server::hash` after the last tick. What a frame produced is dropped (the gathered
  frame) or logged at `debug` (requests) and `warn` (refusals). `Headless::step(frame)` is
  one `Server::step` from the calling thread, returning its `StepOutput`. After a run tore
  the world, `server()` is `None`, `tick()` is the tick it was torn at, and `hash`, `step`,
  `run` and `save` fail with `Cancelled`.
- A `Headless` is built on the thread that owns it and every method is called from that
  thread; none is called from a worker (`block_on` on a worker is a debug assertion).

## The crash hook

`install_crash_hook(binary, dir)` installs the process's panic hook (architecture section
5.1, D155). Every engine binary calls it first in `main`, before its subscriber and before
anything that can panic; RICOTTA keeps a hook of its own, since a tool does not link the
assembly, and takes its lock and writes stderr the same way. It is safe code over `std`
alone: no signal handler, no minidump, no second process. `binary` names the report's file,
so the call asserts, at startup, that it is one non-empty path component: no separator, no
root, not `.` or `..`. On a panic, on any thread, the hook:

1. takes a lock it never releases, so that a panic on another thread waits for the abort
   and the report is the process's first panic's. While it holds this one it takes `std`'s
   backtrace lock alone, inside `std`'s capture and symbol lookup, where no user code runs
   and the engine's allocator takes no lock, so no thread that waits on the hook's lock or
   holds one the panicking thread waits on can hold it. A panic inside the hook makes `std`
   abort before the hook runs again;
2. captures a backtrace with `Backtrace::force_capture`, whatever `RUST_BACKTRACE` says;
3. writes to stderr `<binary> crashed`, `thread: <name>` (`<unnamed>` for a thread without
   one) and the panic's location and message as `std` prints them, before anything else
   that can stall: formatting the backtrace reads its symbols from the executable's files;
4. writes to stderr `backtrace:` and the backtrace;
5. when `dir` is `Some`, creates the directory with its parents and writes the whole report,
   the same bytes as steps 3 and 4, to a new file in it,
   `<binary>-<YYYYMMDD>T<HHMMSS>.<mmm>Z-<process id>.txt`, in UTC, so that two crashes in
   one directory never share a name and the files sort by time; the file is opened with
   `create_new`, so no report replaces another, and a file whose write failed is removed;
6. writes one line to stderr: `<binary>: the crash report is in <path>`, or `<binary>: no
   crash report file at <path>: <error>` naming the directory or the file that failed;
7. calls `std::process::abort`, in every profile.

Stderr is written through a duplicate of its handle, never through `std`'s stderr lock: a
thread that panics inside `eprintln!` holds that lock while its own hook waits for the
first, and a thread waiting inside `eprintln!` on a lock the panicking thread holds would
hold it until the abort, so a hook that took it would hang. The hook duplicates the handle
at the panic, so that a stderr redirected since install is followed, and keeps a second
duplicate made at install for a panic whose own duplicate fails: a full descriptor table
(EMFILE), itself a common cause of a panic, or on Windows a full handle quota. With neither,
the hook writes no stderr and goes on to the file. The reserve costs one descriptor or
handle for the life of the process. On Windows a process with no console has a null stderr,
which `std` copies without duplicating; a write to it fails and writes nothing, as `std`'s
stderr does there, so such a process's report is its file. The cost: what other threads
write to stderr while the hook runs can interleave with the report on the terminal, and on
a Windows console that is not UTF-8 non-ASCII text (a message, a path) prints in the
console's code page, since a raw handle bypasses `std`'s conversion for the console; the
file is written whole and in UTF-8. A directory that cannot be created or written, or a
file that cannot be written, costs the file alone: the failure is that one line, never a
second panic, and the abort follows (`docs/verification.md`, the writable disk). `None`
writes stderr alone. The directory is the binary's to choose (`crates/app-headless/README.md`
gives the headless binary's), and the hook does not resolve it: a relative path is taken
against the working directory at the panic, so a binary that changes its working directory
passes an absolute one.

Limits. A hardware fault, a signal and a stack overflow never reach a panic hook; they are
read from the operating system's own report (D155). A panic whose payload's `Display`
panics aborts in `std` before the hook runs. The hook names the thread through
`std::thread::current`; on Linux, a panic in a foreign library's thread-exit destructor
after `std`'s thread cleanup may make that call panic inside the hook, which `std` then
aborts with no report: unverified, and not built around. Tests never install the hook
(D16), so `#[should_panic]` and a property test's shrinking keep unwinding; a test that
expects an abort runs a binary in a subprocess, as `crates/app-headless/tests/crash.rs`
does.

## The saved-type record

`tests/schema_record/engine.txt` records every type the engine's registration set saves
(`Game::types()` of a game with no crate, which every game's set contains): its key, schema
version and layout digest as `SchemaTable::schemas()` gives them, its role and persistence
policy, its field IDs with their names and type tags (a field holding a `#[value]` struct
written `struct Name`, an array of them `[struct Name; N]`, so the record says which fields
hold IDs of their own), nested `#[value]` structs and arrays of them included, and its
retired IDs. `derived` types are not saved and are not in it. The headless binary's set
adds one milestone 1 stand-in type and has no record; a game binary's set gets its own file
beside this one when it ships (milestone 5). `tests/schema_record.rs` derives the record
from the build and fails, naming the type, on a type whose digest moved while its version
did not (raise the version and register the step; a transient type needs the step only once
it is made persistent) and on a version that fell, transient types included: no load reads
a transient type's version, but one made persistent later is read from the version and
digest it was saved under, so each of its layouts needs a version of its own
(`crates/persist/README.md`, "Migrations"). It fails too on a reused field ID: a recorded
ID that now names a field of another name, a recorded ID that left the fields without being
retired, and a retired ID no longer retired, at every depth (a nested struct's IDs are
compared while the field holding it holds a struct of the same name or the type's digest is
unchanged). A field whose type changes under its ID and name is a layout change, which the
digest and version govern, except a `#[value]` struct or enum replaced by one of the same
layout, which no digest sees (D129). Any other difference (a new type, a removed one, a
version that rose with any digest, a new field) fails until the record is rewritten in the
commit that makes the change, with
`LACTOSE_SCHEMA_RECORD=update cargo nextest run -p lactose-app --test integration schema_record::`.
The command refuses to write while any of the failures above stands, and when what it would
write would not read back as the build's record (a key or type tag a line cannot hold); a
missing record is written whole, which is how a set's first record is made, so the record's
diff is what review reads. A rename keeps its ID and costs no bump, but the record cannot
tell it from an ID given to a new field of the same type; `LACTOSE_SCHEMA_RECORD=rename` in
place of `update` takes a new name under a recorded ID whose type is unchanged as a rename.
The record is compared with LF line endings, so a checkout that gives it CRLF checks the
same. No engine crate has a `register_migrations` yet and `Game::migrations` folds only the
game's crates, so the first step an engine type needs adds that registration point beside
`Game::types`' engine list.

## Not in this crate yet

- The bodies of the session's surface (D201): each is `todo!()` until its lane, as "The
  session" names it, but the journal's. Lane `server-net`: `serve` and the frame of a
  server with clients,
  `handshake` and `Streamer::state`. Lane `client-worlds`: the replicated world, the
  hold, a region's tries by the table of *A region's content*, what
  `ClientOutput::request`, `ready` and `held` carry, and the port of `tests/content.rs`
  over the real client.
- The reset of a kept region to its cooked state, and with it the call `lactose-ecs`
  would gain to remove a bind: no path of milestone 4 discards a kept record, so
  neither is built ("The session", *A kept region's reset*; D201).
- A producer of the cooked data hash a handshake carries: `handshake` takes it as a
  parameter and no crate computes one. Lane `server-net` names the producer.
- A reload of a kept region under `Directed` by name rather than by a frame's `loaded`
  entry: no caller needs one. And the removal of the bind of an entity that a region
  replaced in one frame under `Directed` held and the replacing bundle lacks: no server
  path replaces a region with another state ("The session", *A kept region's reset*).
- The replay of a journal by a binary, and the command that runs it: lane `server-bin`
  ("The session", *Which binary replays*).
- A journal whose checkpoint is not a session's start, over a world that holds a
  joint, and a journal for a `Directed` world: both refused ("The session", *Refused at
  the start*). The first waits for a restore that steps as the live world does
  (`docs/verification.md`, the row of the frozen joint); no lane needs the second.
- A save of a server with clients: `NetServer` gives no path to `Server::save_point`,
  and the server binary writes no save at milestone 4, so that its next start is a new
  world (decision 5.8).
- `Source::Input` and `Response::Refuse`, which an earlier text of "Errors" named: an
  input is refused in `lactose-net`, and a join's refusal is milestone 5's overload
  ladder.
- The reason of a resync in `ClientOutput` (clock or content), so the caller can send
  `ResyncReason::AssetFailure` for a content resync: the spike sends `BehindCatchUp` for
  every resync at milestone 1.
- The replicated world (`WorldKind::Client`) beside the prediction world: built by
  `build_client` with `lactose_net_api::ReplicatedHook` as its hook (milestone 4);
  `Client::push` then pushes into both inboxes and `Client::frame` steps both, the
  replicated world first. `build_client` loses its `entity` parameter when
  `JoinAccepted::entity` lands (proposed with D122).
- An arrival that extends a region the scene holds. The renderer refuses `admit` for a
  held region (D172), so a widened set or a later table is a release and an admit in one
  turn: the region's own static instances are undrawn until they are carried again, and
  its own textures need room a second time ("Streaming", *The scene*, *A readmission's
  room*). An entry that takes more assets for a held region, and one that moves a held
  asset to a reloaded version, are the renderer's to add; the driver's call site is one
  place, `Streamer::sync_scene`. No lane of milestone 3 builds either entry. `memory-m3`
  records what a readmission costs, and by its reading the next plan does not ask the
  renderer for them (D194).
- A `Store` refusal tried again on the store's own reading, for memory that a holder
  outside the driver lets go or that a raised budget adds: the driver tries again when
  it has let something go itself, and once more where its try overlapped another
  refused try, whose release it does not otherwise count ("Streaming", *Budgets*). No
  holder outside the driver releases anything at milestone 3, and a binary sets the
  store's budgets once. A driver that reads `ResidencyStats::unloaded` and `cancelled`
  for this starts a refusal again at every poll, the refused try's own release moving
  both; what would serve is a refusal that says how much it lacked, or a hold the store
  refuses whole, which are D173's to give.
- A game crate's own simulation asset kinds in `simulation_loaders`' check: no game
  crate declares one. When one does, `CrateRegistration` gains the loaders it needs.
- A region's host bytes attributed to that region: the allocator charges tags for the
  process. The region budget bounds the regions' sum ("Streaming", *Budgets*);
  D194 set the budget by tag and asks for no scope a region.
- A section read from the file when its region is wanted: a session holds each
  section it has not read as its compressed bytes, since a save replaces the file the
  section would be read from.
- A layout published during a session, and so a region's baseline re-cooked under a
  running world: a session keeps the layout it started with.
- The re-homing pass for the records a rebase drops (`StagedRegion::dropped`):
  milestone 5; they are counted and logged.
- The hold of a player at a ring's boundary until the region ahead is loaded, and
  streaming in a `Client` world from the tables it is sent: milestone 4 (decision
  5.10).
- The overload ladder (architecture section 9.7): `FrameOutput::behind` is its input;
  turning `RegionPolicy::activation_radius`, decimation and join refusal are milestone 4's.
- The input task of architecture section 9.2 (the dedicated network thread, the jitter
  buffer, substitution with `PlayerInput::substitute`): `net`'s at milestone 4; the spike
  writes its own and feeds the result through the frame callback.
- `Server::relevance` on a background task and shared between clients (the signature is
  final); `ServerError` and `ClientError` carrying a `Source` of their own.
- The slot listing and the load's reads through `Io::read_dir` and `Io::open`: `load`
  takes the bytes, which the binary reads with `Io::read_file` or `std::fs` at milestone 1.
- The bodies of the shown frame, `lactose-app-client`, criterion 3's tests and the mover:
  lane `frame-impl` ("Proof for the shown frame").
- A frame between ticks with a display's refresh as its deadline. `Shown::frame` carries
  such a frame as it is ("Pacing"); the deadline is what is missing, and
  `lactose-platform` reports no display's refresh. Drawing as soon as a render task
  resolves does not wait for it: step 2 does that within the tick's own period ("The shown
  frame"). What the refresh deadline would add is a frame whose `now` is its own, so that
  a picture drawn late in a period carries that in its fraction, and pictures faster than
  ticks. The keeper's wait asked once less a margin, and the measurement of the spin's
  power, are re-gated to the change that adds it (`docs/verification.md`).
- A shedding rule at the swapchain's floor, and any rule where the device reports no
  display time. The rule sheds at a constant count, three, which on the M1 leaves one
  image waiting behind another, a refresh above the floor, where display times are
  reported ("Pacing", *The shedding rule*). The last refresh needs a depth read against
  the device's own floor, which `frame-pace` measures and the frame does not, or the time
  each image became ready, which nothing reports. A device that reports nothing leaves the
  drop alone, with the residue "Pacing" states. A present mode other than the surface's
  default, and an image count the caller chooses, are `lactose-rhi-api`'s to add if
  `frame-pace` asks (`crates/rhi-api/README.md`, "Not in this crate yet").
- A record on every frame-critical worker. The frame's job leaves one out ("The shown
  frame", *One worker stays out of the frame's job*). A width the binary chooses, or
  timers fired from inside a long job, would give it back; neither is asked of
  `lactose-task` until `frame-pace` shows a record that needs the worker.
- A pass run alone. A frame that waits defers every pass, the replication gather among
  them. A local world's gathered frame goes nowhere; a listen server that is shown needs
  its gather every frame whatever the device does, and `lactose-sim` runs the passes as one
  schedule. The change that shows a server with clients asks for the split.
- A save point of a world while it is shown: `Server::save_point` takes the server by
  value and `Shown` lends it by reference. No milestone 2 row saves a shown world; the
  change that needs it adds the run to `Shown`, which joins the frame in flight first.
- A shown client's two worlds (milestone 4): the prediction world and the replicated world
  through one render side, each with a sink and a snapshot channel of its own, in the frame
  `crates/present-api/README.md` writes for them. `Shown` is one `Server` world;
  `FrameCounts` is by kind already.
- Recovery where less than `ShownKept::Shown` was kept: `show_again` takes the `Server`
  that `Shown::stop` handed back, and a failure that kept the render side alone, or
  nothing, ends the run ("Recovery").
- A second look at the present call, where the present role has a queue of its own: what
  `frame-pace` asks for if it shows frames dropped on a quiet machine, on a display at
  least as fast as the frame ("The targets and the present thread"). The smaller form is
  `reviewer-gpu`'s, from the review of D162's first draft: a look at the frame's start, by
  the task that owns the protocol's state. If the call has returned and the last frame
  was dropped, that frame's target is queued then, the frame draws into the other target
  and queues nothing at its own submit, so one call is still queued a frame and nothing
  is shared. A present queued the moment the last call returns is the larger form, and
  needs a target's state shared between two tasks, which nothing here has.
- A submit thread, where the present role shares the graphics queue: a thread outside the
  frame-critical workers that makes the frame's submit and waits for the queue's lock
  itself, so that a frame is held for a present's driver call alone. It asks for a thread
  architecture section 5.1 does not list and a lane's locks that section 3 does not permit
  a frame, so it is a plan change. No measurement in reach asks for it: with held frames
  dropped and busy frames deferred, the hold did as well as the thread or better in
  `reviewer-gpu`'s runs, by the latch's age at the return of its present call
  ("Pacing"). What would reopen it is `frame-pace` from a
  shared-queue device with a display: a hold much longer than the part of its present call
  under the queue's lock.
- An occluded window's frames hidden by the binary: `lactose-platform` reports no
  occlusion. Until it does, a window whose presents stall costs a shared queue its
  pictures, for a call's bound each, and its world's pace only where a call outlasts the
  bound on deferring: the world then ran at about two thirds of real time through calls of
  three seconds in the reviewers' models, the debt kept and run back afterwards
  ("Pacing").
- The overload ladder's render half: `ShownStats` and `FrameOutput::behind` are its
  inputs, and nothing acts on either.
- Everything else a client binary adds: milestone 4.
- An edge against the replication gather: `net::gather` is in no `SystemSet`, so a game's
  exclusive `Pass::Gather` system cannot be ordered against it with `Registration::order`
  until `net-api` names a set; no game crate has one at milestone 1.

## Proof for D175

The first table is `tests/stream.rs` and `src/stream.rs`, by test name, each run with no
`#[ignore]`. The second is what `stream-impl` owed beside them, since each needs a world that
steps, a renderer or a device: its last column names the test that holds a row, or says the
row is still owed. The third is what its brief holds it to beside the tests.

| Test | The rule it fails without | Runs from |
|---|---|---|
| `a_load_priority_is_the_anchors_priority_over_the_nearness`, `a_load_priority_never_inverts_an_urgency` (`src/stream.rs`) | `load_priority`'s mapping and its order | today |
| `a_region_does_not_enter_before_its_set_is_pinned` | A region enters only with the table of its whole set: one asset delayed holds the region back, and the bundle carries the table. Under `Free`: under `Lockstep` a delayed asset delays the step, not the region | today |
| `the_order_loads_end_in_does_not_reach_a_lockstep_frame` | *Determinism*: five steps over three regions under a `regions` budget of two (a shared asset, a widening of two regions, a failing asset in each of two regions in one wait, an unload and reload, a budget's refusal), run twice, the holds of one region answering last in the one run and the other's in the other. The gate shows the two orders differed; every step's whole frame (`loaded` by seed, mode, baseline hash, overlay digest, resources and table; `assets`; `failures`; `unloaded`) and what the wait reported are equal | today |
| `the_regions_budget_refuses_the_least_urgent_and_tries_again` | `Regions` as a value and a counter; `request` only records, so the more urgent request loads whichever was made first; the refusal is reported once and the request starts when a region goes | today |
| `regions_ready_at_one_poll_enter_one_a_poll_in_order`, `a_nearer_region_ready_later_enters_before_a_farther_one_that_waited`, `an_urgency_that_moves_reorders_the_regions_that_wait`, `the_number_is_the_regions_a_poll_takes_in` (`tests/stream/entering.rs`) | *What a step takes in*: `StreamBudget::entering` of the ready bundles a poll, in *Order* by the urgencies of that poll and not by `RegionId` or by who waited longest; a region that waits is resident and unsettled, and `StreamStats::waiting_to_enter` counts it | today |
| `a_lockstep_poll_and_an_unbounded_one_take_in_every_ready_region` (`tests/stream/entering.rs`), `the_first_step_from_a_save_holds_no_ready_region_back` (`src/server.rs`), `a_first_step_from_a_save_takes_in_every_saved_region_and_the_next_steps_one_each` (`tests/proof/store.rs`) | *What a step takes in*: a wait's polls take in every ready region whatever the number, those of a first step from a save among them under `Free` | today |
| `an_error_among_ready_regions_ends_in_the_poll_that_finds_it`, `a_callers_bundles_a_table_and_a_failure_are_neither_counted_nor_held_back` (`tests/stream/entering.rs`) | *What a step takes in*: what is no bundle of the driver's own neither waits for the number nor uses it | today |
| `a_region_that_waits_to_enter_is_let_go_as_a_loading_one`, `a_cancelled_regions_bundle_is_not_dropped_on_the_calling_thread` (`tests/stream/entering.rs`) | *Holds* and *Threads*, for a region that waits to enter: a `Cancel`, a caller's entry and the driver's end each release its holds, and its bundle is dropped in the task that releases | today |
| `a_step_takes_in_at_least_one_region_and_the_next_is_named_as_waiting_to_enter` (`src/server.rs`) | A world whose step takes in no region is not built; the text of a wait's error names a region that waits to enter | today |
| `a_lockstep_world_with_a_probe_is_refused` (`src/server.rs`), `headless_start_refuses_a_probe_under_lockstep` (`tests/headless.rs`), `a_shown_lockstep_world_with_a_probe_is_refused` (`tests/frame/ends.rs`) | *Determinism*: a `Lockstep` world is built only without a probe, and a `Free` one is built with one | today |
| `the_highest_count_is_the_one_a_start_was_compared_at` | *Budgets*: a load started in the poll that takes back a finished diff is compared at a count with that diff's region in it; `resident_peak` is that count, and a budget one lower refuses the start in the same poll | today |
| `the_region_budget_refuses_by_tag` | `HostBytes` from the floor, naming the tag; a reading below the floor is zero; the probe is read again at each poll; a `u64::MAX` budget refuses nothing with a region resident. Under `Free`: a recorded session has no probe | today |
| `a_stores_refusal_is_reported_once_and_tried_again` | The store's own memory budget refuses one asset of a region's set (`set_budgets` on the store; the test's gate refuses nothing): the hold's `ResourceExhausted` is `Store` and enters `TickInput::failures` once; the refused load's own release starts no try; the region is held again after the driver lets another region go; and with the retried load kept in flight in the store over many polls, `newest` still the old failure, the retry is neither reported nor cancelled, and the region enters when the load ends. Under `Free`: a `Lockstep` session's store refuses nothing for memory | today |
| `a_region_with_no_loader_or_no_layout_entry_is_refused` | `Loader` for an index-only simulation kind; `Load` (`NotFound`) outside the layout | today |
| `the_loader_list_names_every_simulation_kind_of_the_engine` | `simulation_loaders` has one loader for each simulation kind of the engine and the layout's. Whichever of `stream-impl` and `collision-impl` merges second adds the collision mesh's loader to the list and takes this test's ignore off | today |
| `a_scene_follows_the_loaded_regions` | The world does not wait for the scene; a region is offered only once the world has loaded it, in *Order*; a pool's refusal is one region's and is offered again, in its turn and in *Order* among that turn's candidates; a widened set is a release and an admit in one turn, and a region whose readmission a pool refuses is unheld and never admitted with its older table; the bytes each admission queued are counted; a new epoch admits every region again with no look at the store; an unloaded region is released | today |
| `an_unload_keeps_its_records_and_the_region_loads_from_them` | The diff is owed before the driver is settled; a request waits for the records; a stored region stays stored through a load, a bundle in a frame and a bundle the world refused, and leaves at `accepted` alone; the holds end with the driver's drop | today |
| `the_drivers_store_steps_run_on_background_workers_and_the_longest_are_kept` (`tests/stream/steps.rs`) | *Threads*: every step of the store the driver makes, `hold` and `release` among them, on a `Background` worker and none on the thread that polls, as a client's frame thread does (verification, the row on a store step on the frame thread); the driver asks for no asset by name; `StreamStats::hold_longest` at least the time the test measured with two holds in the gate and no more than the whole wait from their request, and `release_longest` filled | today |
| `the_driver_looks_once_per_hold_recorded_and_per_move_and_live_hold` (`tests/stream/steps.rs`) | *A poll*, *Failures* (verification, the row on `pinned`'s cost): `StreamStats::looks` is the `pinned` calls the store saw; one generation read a poll and none at a look; no look while the generation stands, and one at each live hold when it moved by one or by two; a `Failed` answer followed by `newest` of each asset of the set and one more `pinned` of the same hold | today |
| `a_replaced_table_is_kept_by_its_region_until_a_poll_finds_no_entry_then_dropped_off_the_frame` (`tests/stream/drops.rs`) | *Drops*: a table the driver replaces is kept by its region, not by the step, while the world may still hold it (D1); a poll frees it only when the input it is given holds no entry equal to the table the driver made, a check made before the poll adds its own (N2); an entry the world never took is dropped when a later poll replaces it, and the table the world holds stays kept; every table the driver frees is dropped on a `Background` worker and none on the thread that polls (C23) | today |

| Owed by `stream-impl` | What it holds | Test |
|---|---|---|
| Criterion 4, under SOUR, `Lockstep`: a region with one of each overlay record kind and a resident that migrated in with an asset its baseline does not name is unloaded and reloaded; its persistent columns are equal key by key, and the hash over every loaded region equals the control's of "Streaming", *Criterion 4's control*, at a tick after the reload at which the region is `Frozen` in both and at the last tick, both sessions having stepped the region again from the same tick, which the test asserts; nothing of the region enters the physics backend; the two worlds' loaded regions are asserted equal at both ticks before the hashes are compared; the test states the five conditions; and a save taken while the region is unloaded loads, in a second world over the same store, to the same persistent columns, key by key (the plan's criterion 4, its last sentence) | The unload and reload path end to end; that widening a live region and staging its records give one set; the zeroing rule; that a reloaded region steps as one that stayed loaded does | `an_unloaded_region_reloads_to_the_hash_of_a_control_that_kept_it` (`tests/stream/reload.rs`), streams `::streamed` and `::control` |
| Two recorded sessions over one cooked world, the store's answers gated to end in opposite orders, hash equal at every tick; at least one wait of each takes more than one poll, counted; and in one wait of each the lower of two failures lands inside a look | *Determinism* | `two_lockstep_sessions_whose_store_answers_in_opposite_orders_hash_equal` (`tests/stream/recorded.rs`), streams `::a_last` and `::b_last` |
| The scene's turn over `lactose_renderer::Renderer` on the null backend, through `lactose-app-client`'s `RegionScene` object, in that crate's tests, which name `lactose-rhi-null` already; `lactose-app` does not, and gains no edge for it (the scene of `tests/stream.rs` frees what it releases at once and holds no pool, so it can show none of the three). (a) Two regions share an asset; the store publishes a new version of it and one region's table moves a poll before the other's: no turn makes an `admit` that answers `VersionMismatch`, the first region stays held (no release of it before the turn), and both regions move in the one turn after the second table moves; that its static instances are drawn in every frame meanwhile is `memory-m3`'s to show, on a device. (b) The cooked `streaming` scene's migrant, placement 9, moved from its home `(-3, -4)` into `(-2, -4)`, whose sets do not name its mesh: the destination's set widens in a pool with room, `StreamStats::widened` up by one, one release and one admit of it in a turn, `readmitted_bytes` equal to that admission's bytes, and no `AssetFailure`, at an `arrival_bytes` of 65,536; the frames until the region's `RegionStatus::pending` is zero are `memory-m3`'s, on a device, through `ClientRender::renderer()` and `Renderer::region`. (c) A region whose own textures take more than half of the texture pool is widened: its readmission is refused for the pool's bytes, the region is held by no scene, one `Scene` is counted and reported, and a later turn, after the `open` that frees the released textures, admits it, counted in `readmitted`. Case (a) is a `Free` session, its index moving. The reviewer's probes `probe_d175_*` (`crates/renderer/tests/scene_frames.rs` at the review's commit) show the rig | *The scene*: a region held back, *A readmission's room*; the headroom rule of *Budgets* | `a_scene_that_leaves_the_present_side_no_slots_is_refused` (`lactose-app-client`, `tests/streaming.rs`) holds `with_scene`'s refusal; `two_regions_whose_shared_texture_moves_a_poll_apart_move_in_one_turn_with_no_refusal` (a) and `the_streaming_migrant_widens_its_destination_which_is_readmitted_in_one_turn` (b) and `a_readmission_refused_for_a_late_freed_texture_is_admitted_in_a_later_turn` (c) (`lactose-app-client`, `tests/scene_turns.rs`), on `lactose-rhi-null` through `ClientRender::with_scene` and `build_shown`; (b) moves the migrant between two steps with `World::move_to_region`, through `Shown::server_mut` |
| A shown world under `Lockstep` whose scene refuses every admission hashes equal at every tick to a headless world; and in `tests/shown.rs` a flag in the test's render side shows that `admit` never runs while a render task holds the side | Nothing a turn records reaches `poll`, `settled` or a budget; the turn's ownership rule | `a_lockstep_shown_world_whose_scene_refuses_every_admission_hashes_as_a_headless_one` (`tests/shown.rs`), its scripted render side's flag around each call |
| The store's generation moved inside `pinned`, just after it answers `Pending` (the test's gate does it): the region still enters | *A poll*, step 1 | `a_generation_moved_inside_pinned_still_lets_the_region_enter` (`tests/stream/holds.rs`) |
| `cancel` while the first hold's task is gated, then `ResidencyStats::holds` is zero; an urgency that rises while a load waits leaves `ResidencyStats::cancelled` unchanged; a driver dropped while a hold's task is gated leaves no hold, nor one dropped while a cancelled load's release awaits that task; a raised hold still in flight when the stage ends, or when the world accepts the region, is released, and so are those of 200 rounds whose urgencies rise at every poll; a server lost to a failed step leaves none | *Holds* | `a_cancel_while_the_first_hold_is_gated_leaves_no_hold`, `an_urgency_that_rises_while_a_load_waits_cancels_nothing`, `a_driver_dropped_while_a_hold_is_gated_leaves_no_hold`, `a_region_requested_while_a_release_waits_in_the_store_is_held_and_enters`, `a_driver_dropped_while_a_cancelled_loads_release_waits_leaves_no_hold`, `a_raised_baseline_hold_in_flight_when_the_stage_ends_is_released`, `a_raised_set_hold_in_flight_at_the_accept_is_released`, `urgencies_that_rise_at_every_poll_of_many_loads_leave_no_hold` (`tests/stream/holds.rs`); `a_server_lost_to_a_failed_step_leaves_no_hold` (`tests/proof/store.rs`) |
| Two assets of one hold's set fail, in either order: the failure that enters the frame is the lower ID's both times, and it enters once. And with the test's gate set to answer as a store before D173's amendment does, the lower asset's load ended by the gate inside the first `pinned`, after that call has read its answer: the first answer names the higher asset, no `newest` is `Pending`, and the failure that enters is still the lower ID's, from the second `pinned` | *Failures*, *The rule* | `two_failures_of_one_hold_enter_once_as_the_lower_ids_in_either_order`, `a_lower_failure_that_ends_inside_the_first_look_still_enters` (`tests/stream/failures.rs`) |
| The scene's order, on the scene of `tests/stream.rs` with a pool for one region: a region a pool refused that is more urgent than a newly loaded one is offered before it in its turn; of two regions refused in one turn the first in *Order* is offered first, the other in the next turn; a full pool costs one `admit` a turn beyond the arrivals'; and of two regions a pool refused, the older one's table in disagreement with a held region's when a turn's step 5 begins, that turn makes no call for it, reports its `VersionMismatch` once and offers the other | *The scene*, step 5 | `a_pool_for_one_region_offers_one_refused_region_a_turn_by_age_and_order`, `a_refused_region_whose_table_disagrees_is_passed_over_for_the_next_oldest` (`tests/stream/scene_order.rs`) |
| A `Store` request whose driver lets nothing go is not held again, whatever the polls: the refused load's own release starts no try, the count of `hold` calls at the test's gate unchanged over a hundred polls. Two regions the store refuses in tries that overlap are each tried once more, one after the other, in *Order* since one poll left both owed, the second starting only after the first's release is taken back, and then neither again, the count unchanged over a hundred polls more; where the second fits once the first's part charge is given back, it enters on that try (R1 of the third diff review: a budget that holds a loaded region and one of the two, the first refused at its own set with its baseline charged, the second refused at its first hold meanwhile). A region refused alone is owed no try. C2 of the fourth concurrency review: of two regions owed together, the first in *Order* refused again at its owed try, which a refused wider hold overlapped, starts its next try only after the other's, and the other enters. C5: a request whose try overlapped two refused tries is owed one try, started after the later of their two releases is taken back. An unload, another region's cancelled load, and a wider hold that failed for a missing asset each start one try; a retry refused as before is not reported again. So does the unload of the region asked for itself, whose last holds keep it out until their release is back, whether its refusal is looked at before that or after, on the driver and in a world's steps. A release taken back before the refused hold was asked for starts nothing, one taken back in the poll that asks for it starts one try, and that of a raised hold starts none | *Budgets*, *When a refused request is tried again*, *A refused try's part charge*, *What does not start it* | `each_release_that_counts_starts_one_try_and_nothing_else_does` (N2), `two_regions_refused_in_overlapping_tries_are_each_tried_once_more_in_order` (R1, and a region's failure entered once over its two refused tries), `a_request_owed_again_starts_behind_one_owed_before_it` (C2), `a_try_that_overlapped_two_refused_tries_is_owed_one_after_the_later_release` (C5), `a_regions_own_unload_starts_its_refused_request_again`, `a_regions_own_unload_taken_back_before_its_refusal_is_looked_at_counts`, `a_region_its_own_last_holds_kept_out_enters_in_a_worlds_steps`, `a_release_taken_back_before_the_refused_hold_was_asked_for_starts_nothing`, `a_release_taken_back_in_the_poll_that_asks_for_the_refused_hold_counts`, `the_release_of_a_raised_hold_starts_no_try` (`tests/stream/retries.rs`) |
| Under `Directed`, one frame that unloads a loaded region and carries a caller's bundle for it: after the step and the diff, `stored` does not hold the region, the holds the region had are released, and a save writes the region once. Under `Free`, with that diff gated, a second frame that unloads the region again: with the two diffs ended in either order, `stored` holds the second unload's records, and a save made between the two ends writes those. And a caller's entry that arrives while a diff is gated: the driver is not `settled` until the replacement is in a frame, and under `Lockstep` it is the entry's own frame | *An unload is the save's code path*; *A caller's bundles* | `a_directed_frame_that_unloads_a_region_and_carries_its_bundle_keeps_no_records` (C17), `a_callers_entry_during_a_gated_diff_loads_the_saved_state_in_its_own_lockstep_frame` and `a_callers_entry_during_a_gated_diff_keeps_the_driver_unsettled_until_its_frame` (C18), `two_diffs_of_a_region_keep_the_later_unload_when_the_superseded_one_ends_first` and `two_diffs_of_a_region_keep_the_later_unload_when_it_ends_first` (C24) (`src/server.rs`) |
| The wait's checks, in a `Lockstep` session over a store the test holds, whose steps the test drives as `Headless::step` does, `Server::step` under `Executor::block_on` on the test's own thread, so that the assertion's panic unwinds to the test; in a task of the executor it would abort the process. A store whose memory budget refuses a load: `lockstep_memory_refusals` is the count, the log names the second precondition, and in a build with debug assertions the step panics (the test expects the panic there, and the counter otherwise). A mount that publishes a new version of a loaded region's asset: `lockstep_unasked_tables` is one, likewise, whether or not the region is being widened. And C22 of the third concurrency review: an asset made current by a request, a mount that renames it, and only then the session's first hold, which reads the older version and then the newer; `lockstep_unasked_tables` is one. A widening's table, and a `Free` session with either, count nothing | *What the wait checks* | `a_lockstep_wait_that_reads_a_memory_refusal_logs_counts_and_asserts`, `a_lockstep_wait_that_takes_a_later_table_nobody_asked_for_logs_counts_and_asserts`, `a_mount_between_a_request_and_the_first_hold_counts_the_holds_later_table`, `a_free_session_counts_neither_check`, `a_widenings_table_counts_nothing_and_a_widened_regions_own_later_table_counts_one` (`tests/stream/checks.rs`) |
| The wait, as a unit test of its crate-private function with a short limit: a gate that never opens fails inside the limit with `ResourceExhausted`, the server kept, the region and what it waits on named; what the polls had put into the frame is in the next step's; an executor shut down inside the wait ends it with `Cancelled`. No test waits sixty seconds | *The wait's bound* | `a_wait_that_never_settles_fails_after_its_limit_and_keeps_the_server` (`src/server.rs`) holds the bound, the kind, the server kept and the region named; `a_wait_that_runs_out_carries_its_frame_into_the_next_step` the carry, and `an_executor_shut_down_inside_the_wait_ends_it_with_cancelled` the shutdown (`src/server.rs`) |
| A save made while a load is gated returns, and the file holds that region's stored section byte for byte; a save made while an unload's diff is gated waits for it, holds its records, and has started that region's release: `ResidencyStats::holds` falls with no poll between | *Saves* | `a_save_made_while_a_load_is_gated_writes_the_stored_section_as_it_was`, `a_save_made_while_a_diff_is_gated_waits_for_it_and_starts_the_release` (`src/server.rs`) |
| A `Server` step's failures, two in one wait ending in either order, are in the same order in `TickInput::failures` and in the journal's bytes | *What the wait makes of its polls* | `the_failures_a_wait_met_enter_sorted_not_in_the_order_it_met_them` (`tests/stream/failures.rs`): two failures in one wait, met in either order, enter the frame sorted. The journal's bytes are owed: no journal is written yet, so there are none to compare |
| A `Directed` world's frames and hashes are what they were before D175: SOUR's sorted unique hash lines are `cmp`-equal to the merge's before it, or each difference is explained | *A caller's bundles* | `cargo xtask sour run --pr` at the merge |
| A save through a file whose regions never loaded are carried, resumed, and equal to the session that went on | *Saves*, *A start from a save* | `a_save_through_a_file_whose_regions_never_loaded_carries_them_and_resumes_equal` (`tests/proof/store.rs`) |
| In `lactose-app-client`'s tests, with no device: the cooked block of a region of `field-500k`, as the driver offers it to the scene from a store with the client's loaders, equals, byte for byte, `StaticBlock::encode` of the block `lactose-scene-gen`'s builder makes of that region's placements (D178): `tests/streaming.rs`, `a_cooked_block_through_the_store_equals_the_builders`, over three regions, the layout's first, middle and last. The cook's half, every region against the builder, is `lactose-scene-gen`'s `region::each_region_of_field_500k_cooks_to_the_builders_block`. That a region admitted, released and admitted again draws the same pixels, the frame read back, is `lactose-renderer`'s `device::recovery::a_region_released_and_admitted_again_draws_what_it_drew` (`tests/device/recovery.rs`), on Metal and on the Vulkan step (`docs/verification.md`, the row on a held region whose set widens) | *The scene* | `a_cooked_block_through_the_store_equals_the_builders` (`lactose-app-client`, `tests/streaming.rs`) |
| One anchor under `StreamBudget::ONE_ANCHOR` is refused no region across a walk of five borders and one jump, by either way there is to jump, and the driver's count comes to 61 and no more; a second jump begun as the first ends is refused 22, once each, and has them as the first's leave | *Budgets*, *The numbers* | `one_anchor_is_refused_nothing_across_a_walk_and_a_jump`, `an_anchor_that_joins_as_one_leaves_is_refused_nothing`, `a_second_jump_waits_for_the_first_ones_regions_and_no_longer` (`tests/proof/one_anchor.rs`) |
| Thirty-two scripted players under `StreamBudget::THIRTY_TWO_ANCHORS` are refused no region apart, together or between the two; a grid of one region more is refused that one, once, and a share below what the regions hold refuses a start, each as a value from a server that steps on | *Budgets*, *A server's numbers* | `the_servers_budgets_refuse_nothing_over_the_short_routes`, `one_region_more_than_the_servers_budget_is_refused_as_a_value`, `a_share_below_what_the_regions_hold_is_refused_as_a_value` (`tests/server_regions.rs`) |
| A region's share of `AllocTag::Asset` refuses through a binary's own probe over the allocator it installs, and the binary's own share refuses the same world nothing | *Budgets* | `the_share_of_a_region_refuses_through_the_binarys_probe`, `the_binarys_own_budgets_refuse_nothing_of_two_players_regions` (`lactose-app-headless`, `src/main.rs`) |
| The store's budgets are set before the first load, the layout's: a byte under its size refuses it and its size does not; a `Lockstep` world with a finite memory budget is refused before anything is started | *Budgets*, *What `Lockstep` asks of the store* | `headless_start_sets_the_budgets_before_the_layouts_load`, `headless_start_refuses_a_memory_budget_under_lockstep` (`tests/headless.rs`); `a_runs_store_has_its_budgets_before_the_layouts_load`, `a_run_over_packs_is_budgeted_and_a_lockstep_one_is_refused` (`lactose-app-client`, `src/run.rs`) |
| Every test of `tests/` that implements `Cooked` today, over a store | "What `stream-impl` changes" | `tests/packed.rs` cooks the proof's content into a pack; `tests/proof`, `tests/headless.rs`, `tests/spike.rs`, `tests/shown.rs`, `tests/frame` and `tests/cost.rs` run over it or over `CookedWorld::empty()` |
| Stored records whose `region` is not the region loading are not staged: the load ends as `StreamRefusal::Load` (`InvalidData`) and the stored state is kept, in a load of the driver's own and for a caller's entry alike | *A region's load*, step 3 | `stored_records_that_name_another_region_are_refused_and_kept`, `a_callers_entry_over_records_that_name_another_region_is_refused_and_kept` (`tests/proof/store.rs`) |
| `Headless::start` over a cooked directory of two packs, `Anchored`, its atlas the layout's, every pack mounted before the store is asked for anything (the start logs no warning of the store's); an `Anchored` world with no directory refused; the headless binary's argument parse, and one subprocess run with `--packs` | "What `stream-impl` changes", the row `HeadlessConfig` | `headless_start_over_a_cooked_directory_streams_from_its_layout`, `headless_start_refuses_an_anchored_world_with_no_directory` (`tests/headless.rs`); `the_command_line_parses_as_its_usage_states`, `a_malformed_command_line_is_refused` and `a_run_over_packs_streams_the_joined_region` (`lactose-app-headless`) |

| Held by `stream-impl`'s brief and its review | Where |
|---|---|
| Only lookups on the frame's task, and of pure work only the inline replacement of a caller's entry under `Directed`; the store's steps on `WorkerClass::Background` tasks alone; a handle polled with a no-op waker or the wait's own, never `block_on` on a worker | *Threads* |
| A hold task's body is the one `hold` call and a release task's one `release` for each name, a replaced hold's among them, with nothing awaited but the hold tasks moved into a release; no task that may return a name is dropped; one hold task for a region; a new hold's name arrives before the release of the hold it replaces; a loaded region's own hold is released by its unload alone; `Drop` moves every name, every hold task and every release in flight into one detached background task, which awaits those releases before its own | *Holds* |
| The generation read once in a poll, before any look; a `Failed` acted on only from the second `pinned`, read after `newest` of every asset of the set answered something other than `Pending`; failures sorted after the wait, each distinct failure once for a region | *A poll*, *Failures*, *What the wait makes of its polls* |
| The wait races the driver's own handles against the timer, and a poll that spawns a task wakes the wait's waker, so that only the store's publications wait a timer round: a crate-private choice, measured at about a millisecond a stage otherwise. `server::tests::a_wait_wakes_when_the_drivers_tasks_end_not_at_its_timer` holds it, with five seconds between the timer's polls; `a_bundle_spawned_alone_in_its_poll_wakes_the_wait` and `a_release_spawned_alone_in_its_poll_wakes_the_wait` hold the bundle's wake and the release's, each the only spawn of its poll | *Determinism* |
| The last reference to an unloaded region's baseline and, at the driver's end, its tables, baselines and its `Arc` of the store, dropped in the task that releases and not on the frame's task. A replaced table kept until the first poll that finds in its `input`, at the poll's start and before it adds an entry, no `assets` entry the driver made for the table's region, a failed step leaving the entry in `input`, and then moved into a background task. D1 of the fourth diff review: a step that fails before its sync point and a poll that then replaces the entry with a third table, after which the first table is still kept, the second is moved in that poll, and the first is moved only by the poll after the step that carried the third; the driver drops no table on the frame's task. At the driver's end, the tables and baselines dropped after the last release and the store's `Arc` last, in that one task | *Threads* |
| The stream tests under an executor from `ExecutorBuilder::chaos` (`shuffle_steals`, `inject_yields`) with `--stress-count`, at one worker and at four, `uptime` recorded before and after; Miri and stress for any atomic or `unsafe` the lane adds, which the contract says is none | *Threads* |
| `Headless::start` awaits every `Mount` before it asks the store for anything, the layout's request included, and before the world is built; SOUR's sessions run the store with `MemoryBudget::UNBOUNDED`, and with the IO window set before the first hold and never changed; the wait's two checks, each an `error` log, a counter and a `debug_assert!`; every helper that opens a SOUR recorder for a world of this crate's asserts `StreamPace::Lockstep` first | *What `Lockstep` asks of the store*, *What the wait checks* |
| The collision mesh's loader: in `simulation_loaders()` from whichever of `stream-impl` and `collision-impl` merges second | `the_loader_list_names_every_simulation_kind_of_the_engine` |

## Proof for a damaged save and a failed one

"Saves and loads", *A corrupt save* to *A save that fails*. The policy's calls are counted by
the events `ErrorPolicy::decide` logs, and no test follows how long a load takes.
`tests/proof/damaged_save.rs` but where a row names another file.

| Test | The rule it fails without |
|---|---|
| `a_section_that_cannot_load_keeps_its_region_out_and_is_carried_into_the_next_save` | *A section that cannot load*, for five damages: bytes that decode to nothing, a schema no migration reaches, a record its baseline refuses, a baseline and an asset no pack holds. A player joins into the region; the refusal reaches the policy once over the steps that follow and with a second player beside it; the region stays out, the world steps on and loads the regions around it; the section's bytes, its entry and its binds are the same in the next save, from which a second server starts and does the same |
| `a_damaged_region_asked_for_again_is_reported_again` | *Once a request*: a second visit is a second report, and leaving is none |
| `a_frames_entry_for_a_damaged_region_is_reported_anew` | *Once a request*: under `Anchored`, while the region's request stands refused, each entry a frame carries for it is one more report, and the steps between are none |
| `the_refusal_of_a_cooked_region_or_of_kept_records_is_no_sections` | *Which*: a cooked region's load refused and that of a region stored as records are values, and the policy is not asked |
| `a_damaged_section_the_first_step_waits_for_is_reported_and_fails_the_step` | *The exception*, the driver's refusal: one report, and the step fails with the server kept as often as it is tried |
| `a_section_the_world_refuses_is_reported_and_carried_too` | *A corrupt save*, the third place, and one entity held by two sections: a splice that `encode_save` writes and `load` carries; the world refuses the second region at the sync point, the policy hears of it once a visit, and the next save has the section, its entry and its binds as they were |
| `a_first_step_whose_section_the_world_refuses_reports_it_and_steps_on` | *The exception*, the world's refusal, with both regions pinned and under `Directed`: one report, `Ok`, and the world steps on without the region |
| `a_saved_region_that_nobody_wants_is_no_sections_failure` | *Which*: a caller's entry for a saved region outside every ring is a `LoadFailure`, the policy is not asked, and the region loads when a player joins it |
| `a_load_the_shutdown_cuts_off_is_no_sections_failure` | *Which*: the loads of whole sections cut off by the executor's shutdown are refused as `Cancelled`, and the policy is not asked |
| `the_headless_steps_and_runs_report_a_damaged_section_too`, `a_shown_server_reports_a_section_that_cannot_load_and_draws_on` (`tests/frame/saved.rs`) | *Where*: `Headless::step`, `Headless::run`, a shown server's steps and its paced frames, beside the `Server::step` of the rows above |
| `a_front_or_a_hash_that_does_not_hold_fails_the_load` | *At `load`*: seven damages, each with its kind, the part the error names, one `Source::Load` that answers `Stop` and no `Source::Section` |
| `a_region_that_stays_out_keeps_its_binds` | *Its binds stand*: the bind is in the world before any step and after the refusal, an owner in the region that is out is read by its predicted key from the pinned region, and two saves in a row state the same list |
| `a_block_list_that_is_not_its_sections_is_the_worlds_and_the_region_stays_out` | *Its binds stand*, the block's list and not the section's |
| `a_full_disk_is_logged_and_leaves_the_slot_and_the_server` (`tests/proof/failed_save.rs`) | *A save that fails*, before the rename: `StorageFull`, `Log`, the slot the previous save byte for byte, no temporary, the server stepping on, a later save into the slot. The pool's hook fails the temporary's sync (`crates/io/README.md`, "Verification") |
| `a_directory_sync_that_fails_is_told_from_a_save_that_is_not_in_the_slot` (`tests/proof/failed_save.rs`) | *A save that fails*, after the rename: the new save is in the slot, the log line says that its durability is unknown, and `DurabilityUnknown::is_cause_of` tells it from an `Io` failure that left the slot |
| `every_table_logs_a_saved_section_that_cannot_load` (`tests/session.rs`) | `Source::Section` is `Log` under each table, whatever the kind |

## Proof for D190

Criterion 5(a) of the milestone 3 plan: `game-sim`'s walk (`game/game-sim/README.md`, "The
walk") over the scene `walkers` of `tools/scene-gen`, in `tests/characters.rs`. The scene and
the walker's simulation assets are cooked in memory, written as one pack and streamed under
`Lockstep` by an `Anchored` world that pins the walkers' region, inside both of its
preconditions: the one mount is before the first request, and the budgets are unbounded.

| Test | The rule it fails without |
|---|---|
| `the_walkers_walk_the_cooked_terrain_for_600_ticks`, recorded under SOUR with its `::physics` stream | 600 counted ticks after three in which the region loads, each step reporting no failure and no refusal. At each counted tick: 256 walkers, each row whole; each root in the walkers' square and within `16 · 2^-52 · S` of `HeightTile::height` of the cooked heights (`game/game-sim/README.md`, "The bound"); each translation bit for bit what the mover wrote, read by a probe of the test's ahead of the solver's sync, so that the solver moved none; each walking walker facing the step it took; no state held; no miss; each state the schedule's, but for the 84 walkers at or past their cycle's wave tick at the first counted one, 82 of which were spawned past it and never asked for that wave: theirs is held to the schedule from their next cycle, at most 100 ticks in, so 4,180 of the 153,600 walker-ticks are not. The region's table holds the mesh, the skeleton, the machine and its three clips, through the scene source's `assets` key |
| `the_walks_square_is_the_cooked_regions` | The walk's ground, which is constants, is the cooked layout's entry and the cooked tile's origin and side |
| `a_resumed_walk_goes_on_as_the_one_it_was_saved_from`, not recorded, as no resume in this crate's tests is | Architecture section 15.5's fourth bullet for this world: saved, and resumed with the walkers' region pinned beside the world that goes on, every discrete column is equal at every tick, `Walker::misses` among them, and x, z and the yaw are the same bits. y may differ on the first tick, which casts before the region's collision is bound, by what the ground can rise under one step; it is equal after, and the world hash from the third tick. Two saves of one run, the second on the tick of a walker's last step, whose row holds a `Velocity` the resumed solver never had |
| `a_join_elsewhere_spawns_a_crowd_that_misses` | A second crowd is its own region's, whatever another region holds, and a ray that hits another region's collision is a miss, which keeps y, takes x and z, and is counted; the region's table lacks the walker's assets, and the step's asset failures name the three |
| `a_walker_whose_ground_is_unbound_counts_no_miss`, `a_walker_whose_ground_is_refused_counts_no_miss` | `Walker::misses` counts only where the walker's own region's collision is bound: not where that is gone from the table while another region's is bound, and not where it is refused. y is kept, and x and z are taken |
| `a_second_join_spawns_no_second_crowd` | The region's content is spawned once; the player's row at each join |

## Proof for the journal

What holds "The session"'s blocks *The journal's writer*, *Reading and replaying* and *The
boundary build ID* (D201). The journal's bytes, the reader's eight checks, a session's state
and the solver's bytes are proved where they live: `crates/sim/README.md`, "Journal replay",
and `crates/physics-api/README.md`, "The checkpoint's bytes". The tests of `tests/journal.rs`
run over a server that loads no region and a pool of one thread, which a test holds back by
a waker that does not return; `tests/journal/walk.rs` and `tests/journal/restored.rs` over
the scene `walkers`, streamed under `Lockstep`.

| Test | The rule it fails without |
|---|---|
| `walk::a_streamed_session_replays_from_its_start_and_from_a_checkpoint_with_contacts_live`, recorded under SOUR with its `::physics` stream | The milestone 4 plan's criterion 2 in process. 220 ticks under the activation radius 1, the streaming radius 2 and the release radius 2 with a corner region pinned: all 16 regions load, all but the pinned one unload with their records, one a tick, and load again, two players join, leave and join again, one with a `StreamingTarget`, and a stack of boxes falls on the terrain among 256 walkers. One server journals from its start, and one, whose every hash is the first's, from tick 150, two boxes having lain on the ground and on one another for ten ticks. Each journal, read back, replays over a store that never streamed to the hash of every tick |
| `walk::a_replay_builds_its_world_from_the_header_and_the_whole_checkpoint` | The replay's world is the header's and the checkpoint's: another gravity, collision budget, activation radius or pinned set in the header, a table that enters in a frame, and a checkpoint without its anchors or with another `NetId` counter, each hash apart |
| `restored::a_session_replays_with_its_region_resources_a_held_join_and_an_owner_unloaded` | A session in which a region with a persistent and a transient resource unloads with a predicted row that then comes to own one elsewhere, journaled from its start and from the tick whose join waits for its region: each journal replays to the hash of every tick, the checkpoint's session state is the simulation's, and the resources a frame loads, the resources, the binds, the held join and the targets a checkpoint holds and the policy's release radius each hash apart when they are changed or left out |
| `journal::replay::tests::a_replays_world_has_the_headers_policy` | The replayed world's `RegionPolicy` is the header's, the streaming radius with it, which no hash shows: it decides requests, which a replay drops |
| `journal::replay::tests::a_frame_with_every_field_set_is_the_input_a_replay_steps` | A frame with each of its fields set, a load's among them, comes back equal through the input the replay builds and `JournalFrame::record`. It is what holds the fields no hash sees: the asset failures, the time scale, the readiness until lane `hold` applies it, and the modes and the unloads, which an `Anchored` world drops. A field added to a frame, a load, an input or a bundle fails its build |
| `walk::a_server_started_from_a_save_is_journaled_before_its_first_step`, not recorded, as no resume in this crate's tests is | A server started from a save has a checkpoint of no region and of its solver, and its frames load the saved regions with their records |
| `a_journal_holds_every_frame_with_its_hash_in_segments_of_sixty`, `a_stop_on_a_full_segment_writes_an_empty_last_one` | Each frame with its input and its hash, the header's eight values read from the world, a fresh server's checkpoint, the segments' names and number; nothing recorded after a stop |
| `two_recordings_of_one_run_are_the_same_bytes` | A journal is a function of its run |
| `a_journal_that_starts_after_a_step_holds_the_solver_as_its_one_service` | The solver's bytes are recorded with no region loaded |
| `a_failed_replace_fails_the_journal_and_the_server_runs_on`, `a_failed_replace_in_a_stop_fails_the_journal_and_keeps_the_server` | `Failed` with the segment and the replace's own kind, no later segment, no gap before it, and every step after it returns |
| `a_disk_held_back_waits_for_no_frame_and_fails_the_journal_at_the_cap` | With a disk that answers nothing 719 steps return, ten segments behind the one in flight, and the 720th and those after it return too, the journal `Failed` with `ResourceExhausted` |
| `a_paused_server_writes_what_waits_frame_by_frame` | Six segments that a held disk left waiting land after the disk answers, in frames that run no tick |
| `a_stop_writes_what_is_in_flight_and_what_waits_in_order` | A stop is pending while the disk answers nothing, and then writes the one in flight, ten that waited and the frames in hand |
| `a_shutdown_waits_for_no_segment_and_leaves_a_whole_one_last` | `Server::shutdown` returns with a replace that has not ended, and the journal ends at a whole segment |
| `server::tests::a_step_that_fails_before_its_tick_is_not_journaled` | A step that fails with the server kept records nothing |
| `a_start_that_failed_is_tried_again`, `a_world_no_header_describes_starts_no_journal`, `a_world_that_holds_a_joint_starts_no_journal_from_a_checkpoint` | Each refusal of a start with its kind, the server handed back, `Off`, and no file written; a fresh server's journal is refused for no row |
| `a_read_that_fails_is_no_end_of_a_journal` | A file that is not there ends a journal, and any other failure of a read is the read's error |
| `a_file_longer_than_any_segment_is_refused_unread` | The bound is asked of the file's length before a buffer is asked for |
| `a_replay_stops_at_the_first_hash_that_differs_and_counts_the_rest` | `ReplayReport`'s five fields, and a frame out of its tick refused |
| `what_a_header_names_and_a_replay_cannot_honour_is_refused_before_a_world` | The six refusals of a header and a checkpoint, each with its kind, in their order, with no world built and no path in a message |
| `a_replay_whose_store_lacks_what_a_frame_names_ends_with_the_stores_error` | A baseline that is not there or hashes otherwise, a table's version that is not there, and an asset held by its index alone: `NotFound` |
| `a_replay_builds_its_world_with_the_checkpoints_binds` | The binds reach the world's builder |
| `tests/build_id.rs` | The ID over small trees: its inputs and no other file, their order, the members a manifest makes, what Cargo is told, one ID for two checkouts at two paths, no path outside the tree in an ID or an error, and the embedded value the one of this workspace |

## Proof for the shown frame

The shown frame is implemented, over `Executor::run_job`. What holds it, and by what:

| What | How |
|---|---|
| The surface names no backend | `lactose-app`'s normal dependencies gain `lactose-present-api` and `lactose-rhi-api`, both foundation crates; `cargo xtask tiers` and `cargo xtask boundary` hold `[server_denylist]` over its normal and build closure. `lactose-render-graph`, `lactose-renderer` and `lactose-input-host` are dev-dependencies, for `tests/shown.rs` alone |
| The types the contract promises | `lib.rs`, at compile time: `Shown`, every run future, `ShownOutput`, `ShownError` and `Stopped` are `Send`; `Box<dyn RenderSide>` is `Send + 'static`, which is what a task and a job's closure ask of what is moved into them, and `Sync` is not asked (section 6 of `tests/shown.rs` implements the trait for a type that holds a `Cell`); `Box<dyn PresentSide>` is `Send + 'static`, the present thread's state; `ShownError` does not convert into `lactose_core::Error`, held by an assertion that fails to build if it does; every value that crosses a trait is `Copy`; `TARGETS` is two or more and `TargetIndex` admits exactly the indices below it; `RECORD_RESERVATION` is one or more; `JOIN_MARGIN` is above zero and below `TICK_PERIOD`; `SHED_DEPTH` is two or more |
| `RenderSide` can be written over the graph and the renderer as merged | `tests/shown.rs`, section 1: `present_queue` from the device's capabilities; `open` with the empty submit after torn frames; `sink`; `present`; `draw` (the target made or replaced, the remote batch, `prepare`, the import from `Undefined` with `ready`, compile, record, and `torn` on each failing path); `submit` (the latch, the submit, `submitted`, the next `open`); and the drop in order. Compile-only |
| `PresentSide` can be written over `lactose-rhi-api`'s swapchain | Section 2: the resize behind its wait, a slot written behind its wait whenever the image is not the one it holds, the acquire, an encoder that a call which submits nothing drops, the present with its wait and its signal, `Stale` as a submit that was taken, `close` behind its wait with a slot left where the clear is refused. Compile-only |
| The binary's wiring and its shutdown type-check | Section 3: `build_shown`; the root's loop around `Shown::frame` with a window's extent; every arm of `ShownKept`, in one function that a failed frame and a failed step both end through, with no `?` on a `ShownError`; `Shown::stop` through to the render side's drop on a thread of the platform's. Section 4: the fixed-frame mode's driver around `Shown::step`, and the render side taken back as its own type. Compile-only |
| Criterion 3(a) | Section 5, `criterion_3a_no_tick_or_draw_runs_inside_a_pass`, over the render side and the sink with no device of `tests/frame/support.rs` and a system of the tick that logs its start: over stepped frames through each state (drawn, hidden, waited, torn at `open` and at `draw`) and paced ones (drawn, hidden, and a frame busy behind a held `draw`), no tick's system starts between a pass's `begin` and its `end`, no `present` or `draw` is called there, the next `present` after a pass reads a snapshot of the pass's tick or later, no `draw` comes before that `present`, and no pass begins between a `draw` and its return, so a `draw` held at its gate across the busy frame is seen. The publication is no call of a side, so the log places it by the `present` that reads it |
| Criterion 3(b) | Section 5, `criterion_3b_a_frame_s_draw_overlaps_the_next_tick`, on an executor of two frame workers: frame N's `draw` waits until a system of tick N+1 has started, and that system waits until the `draw` has, through `Shown::frame`; each wait bounded at ten seconds by its condition variable's own timeout, with a message naming the side that never arrived; what the frame that begins meanwhile deferred is not asserted; no hash is recorded |
| The frame's job needs no lock, no world and no `Sync` | Section 6, `the_frame_job_is_one_job_with_the_render_side_moved_in_and_out_on_two_workers` and `..._on_three_workers`, under chaos, every range split, steals shuffled and yields injected. A render side that is `Send` and not `Sync` is moved into a closure that `Executor::run_job` runs as one job; `RenderSide::open` is called with the job's context and forks through it, disjoint `&mut` chunks in one scope and a range in a second, each unit exactly once; the object and the answer come back in the closure's value; from a task spawned on a frame-critical worker, which then calls `submit` from its own poll, and again through `block_on`; neither job runs on the thread that drives the test; the render side leaves by value, as its own type. On two frame workers the width is one and the job's own worker runs every child; on three it is two, two children that wait for each other meet on two threads, no more than two children run at any moment (which worker is the second may change within a scope), and no more than one at any moment on a thread other than the job's, whose worker holds its place from the job's take to its return, running a child or parked on a scope's latch |
| The three states and their resets | `tests/frame/states.rs`: each state's order of calls on each queue layout (drawn, hidden, waited, torn at `open`, at `draw` and at `submit`, and the counters after them); the four cases of a new sink, and no second reset after a full pass that left rows out; the bound on deferring for a region, a starved frame hidden with its passes run and no sink, and one whose `open` fails hidden and counted torn; a frame with no window between starved frames, which asks nothing and leaves the next frame starved; the presentation events of every tick since the last frame that ran its passes, handed to that frame; a shown world and the same world unshown, stepped alike through drawn, waited, hidden and torn frames, with equal hashes at every tick |
| The waits of a paced frame | `tests/frame/pacing.rs`, on two frame workers with a `draw` held and the pacer resynchronised so that the frame's limit is an hour ahead, a second past, or 150 ms ahead: a task that resolves before the limit is joined in that frame, which runs its passes and reports it in `joined`; one in flight at the limit leaves the frame busy, its ticks run, no pass, no publication and no method of the render side called, and a later frame reports it; a limit that arrives while the frame waits, at step 2 for a held `draw` and at step 3 for a present call held on a shared queue, ends the wait by the executor's timer and leaves the frame busy, no sooner than the limit; a frame behind, or with its limit passed, looks once and is busy at once; on one frame worker every frame looks so; past the bound on deferring a frame awaits the frame before with no limit; the fraction at a deadline, half a period on, behind, and while paused, unchanged by a wait in step 2 |
| The protocol | `tests/frame/protocol.rs`, with a present side whose calls the test holds and a check over each run's log: no target drawn while a call names it, from its frame's submit to its return; on a shared queue no `open` and no `submit` in that span; every `ready` the last `read` of its target, a call that reported no read keeping nothing. On a queue of its own `queued: false` while a call is in flight. On a shared queue a frame that must ask `open` busy at a passed limit with no `open` called, and asking when the call returns before its limit; a frame `held` where its job returned with the call out, submitted once it returns and not queued, its target drawn again by the next frame (the release is retried with a doubling delay until one frame is held, since the race between the job's return and the hold cannot be observed from outside); `stop` with a render task held; and a render task suspended at its hold beside the ticks of three busy frames and a job of `run_job` whose units wait for those ticks |
| The shedding rule | `tests/frame/shedding.rs`, on each layout, with a present side that reports the counts it is told: no shed while `waiting` is `None` or below `SHED_DEPTH`; a rise sheds one frame, not queued, counted in `shed` and not in `held`; the `SHED_DEPTH` reports after a shed passed over, a report with no count and a failed call not among them, and a later rise shedding again; a count held high after its rise shedding no more until it has read below the depth and risen again; no shed on the first report after a failed call; the reports after a dropped frame (own queue) and a held one (shared) passed over; the same after a waited, a hidden and a torn frame, with no call out and with one; a frame torn at its draw with a call out; a run of hidden frames passing over the reports after its last and no more; a frame busy at step 2, where the passes over begin with the report of the call the late task queued, or follow the report of the call that task's own frame was dropped for; on a shared queue one busy at step 3; a rise taken at step 3 before a frame that waited, shedding nothing. Each gap is tested with the README's pattern (the depth before it, `SHED_DEPTH` reports below after it, then two at it), which an order one report early or one late fails |
| A world shown again | `tests/frame/again.rs` (D183): `stop` after a lost device resolves with the world's sink dropped and the render side it came from alive, the `Server` at the tick it stood at; `show_again` over it with a new render side asks for a sink and no more, its counters at zero, and on each queue layout its first pass that writes the sink is full and the next is not; a world stopped and shown again twice steps to the hashes of one that lost nothing, at every tick; a world `build_server` built is refused with `InvalidData`, nothing asked of the render side and the side dropped; under the streaming driver the first turn after `show_again` admits the loaded region to the new scene, whose `epoch` reads what the lost one's read, with no look at the store and no readmission counted, and the turn after admits nothing. A moved epoch is `tests/shown.rs`'s `a_scene_follows_the_loaded_regions`. The recovery over a device is `lactose-app-client`'s `tests/recovery.rs` |
| The ends of a run | `tests/frame/ends.rs`: the policy's two rows; a lost device from `open`, from `draw` and from a present report, which keeps the world, and `stop` after it, `close` last; `stop` with a frame and a call in flight on each layout, every call awaited and `close` last; `stop` after a shutdown with no frame in flight, which closes, and with one, which is `Cancelled`; a paced frame driven through `block_on` and met in its wait by a shutdown, `Cancelled` with nothing kept, once with the render task suspended at its hold and once inside a poll; a root task met in its wait by a shutdown, dropped unpolled on the thread that shut the executor down, having resolved nothing |

Every wait of these tests is bounded, at ten seconds, with a message that names what never
arrived, kept by a condition variable's timeout or a thread of the test's own and never by
the executor's timers, since the failures the bounds are for leave no worker to fire one.
A run of shedding frames is bounded at four frames for each call it asks for, and fails
naming the calls queued.
Tests that install the tick's hook take one lock, so that two never share it.

What `lactose-app-client` holds of the shown frame (its README, "What proves it"):

| What | How |
|---|---|
| Criterion 3(c) | `lactose-app-client`'s `tests/recorded.rs`, `a_shown_world_on_null_hashes_as_the_world_unshown`, a `[harness]` test with its `::physics` stream: the binary's wiring with `game-sim`'s scene on `lactose-rhi-null` with one queue, 48 steps through drawn, hidden and held frames and the extent going E1, hidden, E2, E1, beside the same world built by `build_server` and stepped by `Server::step`; the hashes are equal at every tick and the shown world's are recorded. The shown world built without the game's sessions fails it |
| The run on null | `tests/null.rs`, on one queue and on several: the extent E1, hidden, E2, E1, every frame drawn and queued; presents stalled over E1, E2 and E1, which holds frames on one queue and drops them on two, and sheds none; the stall let go and frames queued again; with every second present call making no submit, the targets it named taken back from `Undefined`; nothing refused and no message. Every target made is destroyed, and with a target's make refused at a change of extent that frame is torn and every target still destroyed; with every present's read kept pending, a frame that takes a target back waits for its last read; the fixed-frame mode's readback holds the scene's seven instances, and reads no last frame at another extent; a clean shutdown logs nothing on any thread. A lost device ends the next step with `DeviceLost` and the run shuts down. A busy frame is not reached on null through this wiring, whose steps are joined; a waited frame and one torn by a refused submit are reached in `tests/packs.rs` alone, through a device that holds the timelines and refuses a frame's submit; `tests/frame/` drives each over a render side with no device |
| The present side | `tests/present.rs`: `ClientPresent` alone on null, the swapchain resized at the first call and at each change of extent and at no other, and each image a slot held let go once its successor's read is reached; with what null would refuse kept pending, the present's wait for the frame and a slot's wait for the last read; a present refused, as pending or by another rule, or whose encoder cannot be made, made by the next call with the same image; a slot written anew after a call that made no present, behind the last read; a resize's driver error forgetting the acquired image; `close` destroying its sampler |
| The count | `src/present.rs`'s unit tests: the count over scripted display-time reports and timeline values |
| Criterion 1 on the M1 | The binary's fixed-frame mode, 600 frames, read back: the records the device's scatter wrote held to the placements extract handed the renderer, the scene's seven instances live and each surely drawn, and the last frame held to the CPU reference rasterised from those placements at a quarter of a pixel, under MoltenVK and KosmicKrisp with the Khronos layer, and under MoltenVK with Metal API and Metal shader validation, each validator's canary heard in a process of its own beside it; a dropped draw, a vertex moved one pixel, a skipped clear, two instances swapped, a scatter that writes nothing, a scatter that swaps two slots, a join suppressed and a scene of six rows each fail it. Run by hand (`docs/verification.md`); the Windows laptop's run is owed |
| Both queue layouts under synchronisation validation | On the M1 KosmicKrisp's window device serves the present role from the graphics queue and MoltenVK's gives it a queue of its own, so each layout runs without forcing. A probe build of a scratch copy, whose present calls each sleep 40 ms, every 13th making no submit, and whose every 97th draw is torn, ran paced for 20 s under the layer's synchronisation and thread-safety validation: on one queue frames were held, and on two dropped, beside calls that made no submit and torn frames, with no message (`docs/verification.md`) |

A render task suspended at its hold leaves the gate to the physics step's `block_in_place`
at `RECORD_RESERVATION`: `tests/frame/protocol.rs`,
`a_held_render_task_leaves_the_workers_to_the_ticks_and_a_job`, runs the ticks of three busy
frames beside the held task, each tick's physics step calling `block_in_place` at the
reservation `WorldConfig::shown` sets, and a job's units that wait for those ticks; a hold
that blocks its worker until the call returns fails it at its bound. What is left is
`lactose-task`'s own: its count of run permits when a held task is woken during a step.

## Proof for D142

Each row is a test of `tests/proof/`, by its name, and the sentence it holds.

| Test | What it holds | File |
|---|---|---|
| `a_resume_that_keeps_a_predicted_owners_region_matches_the_world_never_saved` | Under `Anchored`, with a pinned region A and a region B that no player is near: a bound entity with a predicted origin in B owns a row of A, and B has unloaded into the store. `save_point`, `encode_save`, `load`, `Start::Loaded`. The resumed server holds the owner's bind before its first step, loads A at the first step with the row's `OwnedBy` the predicted origin, and equals the server that was never saved in hash and counter at each of K ticks, B staying in the store of both; a `Join` near B then loads it from the store in both and they stay equal. The same through a `SavedWorld` with no file. With the builder's binds taken out the resumed server differs at its first tick, which is the failure the test names | `store.rs` |
| `the_binds_of_a_save_point_are_the_stores_and_the_worlds` | `Loader::binds` over a save point's regions holds the bind of an entity in a loaded region and of one in a kept region, and nothing else; after the step that despawns one, neither the world nor the next save point holds its bind | `store.rs` |
| `a_save_whose_sections_bind_one_origin_twice_fails_at_load` | A splice of two sections that each spawn an entity with one predicted origin under two `NetId`s: `load` is `InvalidData` naming the key, both `NetId`s and both regions, with nothing built; `build_server` given the same regions as a `SavedWorld` fails the same way | `cross_section.rs` |
| `a_direct_runtime_spawn_above_the_counter_saves_and_loads` | Replaces `a_direct_runtime_spawn_above_the_counter_fails_the_encode_and_the_last_save_stays`, which pins the behaviour D142 ends: the save encodes, its header's counter is above the spawned `NetId`, and it loads to a server whose next allocation is not that `NetId` | `cross_section.rs` |

## Proof for milestone 1

Every row below runs. `tests/proof/` is one test binary with a module per area (the
registration, the server's frame and time scale with the refusals and relevance, the store
and its baselines, the client's frame); `tests/headless.rs` holds the headless app's rows,
the policy table and `a_recorded_headless_run`, the SOUR test of the assembly, which the
runner records under every mode since `lactose-app` is a `[harness]` package; the
`Server::shutdown` row is a unit test in `src/server.rs`. Every pacer runs over a stand-in
clock: instants computed from one base and never read between frames, so a test's tick
counts do not depend on the machine's load. `tests/spike.rs` compiles the spike's loop
against the surface. `lib.rs` pins at compile time that
`CrateRegistration` and `Game` are `Copy + Send + Sync + 'static`, that every
configuration, saved world, world, run future, output and save future is `Send`, and that
`CookedWorld`, `StoredRegion` and `StreamFrame` are `Send + Sync`.

What the tests prove, each asserting on counts, orders, bytes and hashes and never on
timing:

| What | How |
|---|---|
| The registration order | A game of three sketch crates whose functions record their calls: types, setups and systems in the stated order, each kind alike; a failing `types` names its crate; a frame's sample reaches the player's entity (`lactose_input::player_entity`), so the input applier is installed |
| A headless run is a function of its frames | `Headless::step` for N ticks and `Headless::run` for N ticks with the same frames hash equal; two executors with different worker counts hash equal; a SOUR run under workers, layout and chaos modes, of the sketch with player 1 as a dynamic body its input steers, which fails unless the last sample was applied and the body moved; `run` on a replay executor is `Unsupported` before any tick |
| The frame | A frame callback that records the ticks it was asked for sees consecutive ticks; `None` stops the frame at its tick and the passes still run; `behind` is reported when more than the cap is owed; a poll at the build instant owes one tick and a run after a gap starts with none owed |
| Time scale, server | With the real `TickPacer` over a stand-in clock, at 60 Hz frames, at 30 Hz frames and at a 2x scale (frames owing two ticks): after `set_time_scale(PAUSED)` the next frame runs exactly one tick whose `TickInput` carries `Some(PAUSED)`, the mirror reads `PAUSED`, `time_scale()` reads `PAUSED` after that step and not before, and the following frames run no tick; a callback's own `Some(PAUSED)` in the first of two due ticks ends the frame after that tick; after `set_time_scale(REAL_TIME)` `time_scale()` reads `REAL_TIME` at once, the next frame runs ticks and the first carries `Some(REAL_TIME)`; on a paused server, `set_time_scale(REAL_TIME)` then `set_time_scale(PAUSED)` in one gap runs no tick and leaves `time_scale()` and the mirror at `PAUSED`, and `PAUSED` then `REAL_TIME` in one gap on a running server runs ticks with the mirror at `REAL_TIME`; between runs with no scale pending `time_scale()` equals the mirror; the same through `step`; a pause carried by `step` on a new server, or in a frame that is behind, leaves the next frame no tick, and a pause pending on a frame owing nothing is carried by one tick; a repeated scale is dropped; over 50 pause cycles the schedule drifts by at most one tick per pause |
| Time scale, client | A due frame carrying `Some(PAUSED)` pauses the pacer at the fold and the frame runs no tick and pops nothing; a later frame carrying `Some(REAL_TIME)` makes ticks due at its fold, the first step carries `Some(REAL_TIME)` and the hook pops both frames; a new client paced at rate zero, or whose first due frame carries a pause, runs no tick; a pause first due at the second, third or last step of a frame that catches up is that step's: the frame's granted ticks run, the mirror reads `PAUSED`, ten frames after it run no tick, and the server's next frame ends it, while one due at the first step (the control) runs none of the ticks owed; a half and a double scale due at the second or last step, alone or as the end of a pause at an earlier one, is the mirror's, and the frame's `next_deadline` is one period at that scale, before which no tick is due and at which one is |
| The fold before each step | A client that runs no frame for four periods, or six with a lead of two, then takes the queued frames in one of `CATCH_UP_CAP` ticks: a region the server unloads or loads (its table resident) in the frame due at the first step (the control), the second, the third or the last is unloaded, or loaded `Simulated` with its table, with no resync then or in twenty frames after; an `Irrelevant` and a `Relevant` of one region at two steps apply in the steps' order, both ways round, with no bundle refused, a table one step after its region makes it `Simulated`, and a full frame at the second step loads exactly its regions; a fold that fails at the second or last step is logged once and resyncs the content once, at the world's own tick after the steps, the pacer's deadline unchanged, and the row the first step's frame corrected keeps its correction; two folds that fail in one frame, the first step's among them or not, are logged twice and resync once |
| The store | A region unloaded under `Directed` is in `kept` after the step and not in `baselines`; a frame that loads it fresh loads the stored state with the frame's mode and table, `info` logged; a `save_point` after the unload holds it; under `Anchored`, a saved world of N regions with one pinned, started `Loaded`, loads the pinned region at the first step, reports no refusal, and after a `Join` into a saved region the lifecycle's `Load` is answered from the store at the next step and the region leaves `kept`; a world resumed that way matches the one that was never saved, counter and hash, at every tick; such a resume fails at `build_server` with `NotFound` when the pinned region has no table and with the pin's error when its pin fails, and under `Directed` a pin failure at the build fails it while a missing table loads the region with none; a save after K ticks holds every one of the N regions; join then leave: a saved world of 25 regions started `Loaded` under `Anchored`, a `Join` whose `Load`s the store answers, and the player's `Leave` in the step that loads the 25 bundles, so every bundle is accepted, the first region unloaded again in that step and the others one a step after it: all 25 are in `kept` once the last has left, none in the baselines, and a save then holds all 25; under `Directed`, a region unloaded and reloaded in one frame whose reload bundle is refused is in `kept` with its export's records and not in the baselines, and one whose reload is accepted is loaded, not kept, with the reloading bundle's baseline; an unload whose diff fails (a region created through `Simulation::world_mut`, no baseline) fails the step with `NotFound` and `server: None`; a kept region whose table cannot be pinned at a store answer is no refusal: it loads `Frozen` with no table and takes one through `TickInput::assets`; a region is never both loaded and kept |
| Baselines | A region loaded, unloaded and saved is diffed against the bundle it was loaded with, also when its reload in the same frame is refused; a refused bundle records nothing; a reload records the reloading bundle's baseline |
| Save and load | `save_point`, `encode_save`, `Io::replace` into a temporary directory, `load`, a `Start::Loaded` headless app stepped K ticks against the original stepped K more: equal hashes; the same through a `SavedWorld` with no file; a section whose hash does not hold fails at `load`; a failed replace leaves the previous file ("Proof for a damaged save and a failed one" has both paths whole); `tests/proof/cross_section.rs`: a direct runtime spawn above the counter moves the counter past it, so the save encodes and loads and the next server allocates above it, and a splice of a section spawning a cooked entity from the baseline with a home section that leaves the row unchanged (frozen) or changes it (simulated) loads, and the world refuses the second of the two regions at the first step, while each play's own save loads |
| Refusals | A bundle for a loaded region is a `LoadFailure` in `StepOutput::failures` and in `FrameOutput::failures`; a session event the applier refuses, or a `Join` for a region the atlas lacks under `Anchored`, and an asset failure the frame carries appear the same way; `is_empty` otherwise |
| The client's frame | Over the proof's game: a full frame folded loads exactly its regions; a kept failure keeps the client and the next frame resyncs on entry and reports it; `clock` with `snap` resyncs at the next frame; a fold whose `Cooked` fails resyncs at the world's own tick with the pacer's deadline unchanged, and a failing frame that stays queued through a 120-frame pause resyncs once, not per frame, while a newer failing frame resyncs again; `build_client` under `Anchored` is `InvalidData`; after a backward resync the re-predicted ticks step with the history's samples and the sampler is not called; a stale estimate with `Behind` resyncs to at least `server + lead`, and `TooOld` to at least its `frame + lead`; an estimate taken, then a replicated pause of 120 frames and an unpause, then a resync with no hint lands at the estimate plus the ticks the pacer granted plus the lead, not the pause's length further; the history holds the last eight samples |
| The fold's mode | A server and a client in one process, the server sent each tick the claimed entity's exact rows and the samples the client predicted with: after the join's full frame is folded the region is `Simulated`, the claimed counter stands ahead of the server's by exactly the ticks the client leads by, and the only correction in 60 frames is the first frame of the fold's tick restoring that tick (the full frame carries the join's rows, which the fold places `lead` ticks later); the same over 240 frames with the player a dynamic body falling onto a fixed slab, which rests at the server's height; a relevance message with no table folds the region `Frozen`, and the frame that brings the table as `RegionChange::Assets` makes it `Simulated`; a full frame after the table, or an `Irrelevant` between the table and a `Relevant` with none, in one fold, leaves the region `Frozen` with no table; a region the server holds `Frozen` with its table published folds `Frozen`, the client's counter stands where the server's does and no frame of 60 corrects it; a `Mode` behind an `Irrelevant` and a `Relevant` of one step applies, one for a region not loaded or behind an `Irrelevant` alone is dropped, and one ahead of a full frame of the step gives way to that frame's document; the mode is the same whichever of the table and the server's mode comes first |
| The resync hint | A client that misses 12, and 25, frame periods while their frames queue, then takes them all: exactly one resync, to at or beyond the newest queued frame plus the lead, and the world at or beyond each later frame's tick plus the lead for twenty frames after |
| A refused bundle on the client | A frame naming the loaded region `Relevant` again, older than the world and with a row the prediction did not make: the step refuses the bundle and the rollback re-applies it, one `warn` is logged and the frame reports a content resync at the world's own tick; the frame runs half a period late and the next, on the period, still owes its tick (the content resync left the pacer); five later frames each roll back and log nothing; a refusal in a frame whose fold failed for another region is not resynced twice, and a later frame's rollback from the restart re-applies it without a second `warn`; two loaded regions refused at one tick log two `warn`s; a refusal kept from a frame whose fold failed, a clock resync back before its tick and the same region refused at the same tick again log a second `warn` and resync, and so do a refusal reported in a frame older than a ring of depth two, the reason's resync back before its tick and the same region refused at the same tick again; a refusal only a rollback makes (a correction makes live, before the tick a region's bundle loaded at, an entity that bundle's overlay holds) logs one `warn` and resyncs the content; an asset failure stepped into the prediction world by hand resyncs the content once (a unit test in `src/client.rs`: the fold sets no `TickInput::failures`, so no frame reaches this path today) |
| Relevance | The message's `assets` is the world's table for the region, and `None` before one entered |
| The policy | Each source's response, and that a `Stop` reaches the `Result` of the run that failed |
| Shutdown | A chaos run's log is read after the world is dropped and before the executor is shut down; after `Server::shutdown` the solver pool's exit count equals its thread count, with the probe's slow `exit_handler` |
| The solver pool's threads | Every thread of a three-thread pool ran the `start_handler` before its broadcast job (a unit test in `src/runtime.rs`); the floating-point half cannot be observed from a safe test, since no safe code leaves the deterministic state and a new thread starts in it here, so removing `enter` from the handler passes. `lactose-physics-api`'s step asserts the deterministic state, in debug builds, before and after the backend's step: the executor worker the step ran on, not a solver thread; `lactose-physics-rapier` asserts it inside its pool's `install`, on the solver thread that steps |
