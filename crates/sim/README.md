# CURD (`lactose-sim`)

The deterministic simulation: what turns a `World`, a tick `Schedule` and an `Executor` into
a simulation that ticks, hashes, loads and unloads regions, and applies at the input sync
point what enters the boundary.

| | |
|---|---|
| Tier | foundation |
| Determinism boundary | inside |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: implemented.** Every behaviour below runs and is tested (the table at the end
names the tests), and the simulation tests record their hashes under SOUR. Little is
optimised: the world hash is sequential outside the crate's own pass, and the ECS run
forks each system's units over the workers (D137 part B). Every sentence under "Behaviour the signatures cannot express" is one a
dependent crate may rely on. Architecture sections 4, 5.1, 6, 8.2, 8.3, 9.1, 9.2, 9.3, 9.7, 11, 14, 15.2, 15.3
and 15.5 are the design; where this file and the architecture disagree, the architecture
wins and this file is wrong. Decision D118 records the choices those sections left open
and what the two design reviews changed. `crates/ecs/README.md` is the storage contract
this crate builds on and never restates: what it says about the input sync point, regions,
snapshots, exports and change tracking holds here unchanged.

**Streaming (D175) is implemented.** `RegionAtlas::from_layout`, `RegionUrgency`,
`RegionLifecycle::urgency` and `RegionLifecycle::take_resident_assets` run, and
`StreamingTarget` is registered by `register_types` and read by the lifecycle. The rules
under "Streaming" below are held by `tests/stream.rs`, every test of which runs. Nothing
that ran before D175 behaves differently.

**The session surface (D201) is built but for one part.** The journal's encoders and
reader, `Simulation::session_state`, `Simulation::restore_session` and the rule that a
`Leave` which cancels a held join reaches the applier run, by the rules of "Journal
replay" and "The input sync point" below. What is not built is the sync point's application
of `TickInput::readiness` (lane `hold`, "Readiness"): until it lands a frame's `readiness`
is left in the frame unread, a world's `PlayerReadiness` holds what a restore gave it and
nothing else, and no world whose journal is not replayed holds a player at a border.
`tests/session.rs` holds the sketches of what `net-scene` and `hold` write.

Amending a signature is allowed in the change that needs it. Say so in the change description
and list what changed, because `app`, `predict`, `net`, `persist`, `physics-api`, `anim`,
`input` and the game crates are written against this surface. `tests/consumers.rs` and
`tests/sour_glue.rs` are compile-only sketches of what each of them writes: a change that
breaks one is a signature change to list.

## Surface

| Item | Purpose |
|---|---|
| `TypeTable` | Registers every component and resource type once, for the registry and for the world hash; a crate's generated registration function fills it |
| `SimulationBuilder`, `Simulation` | A world of one `WorldKind` with what setup functions insert, its tick schedule, its pass schedules, its hashers and its region lifecycle; built once, run from the timer root |
| `SimulationBuilder::check` | A check over the world's registry and the systems registered for its kind, run at `build` before any schedule is built; its error fails the build |
| `Simulation::step`, `Step`, `TickInput` | One tick from one frame of input, the unit of everything that enters the boundary |
| `Simulation::run_passes`, `PassRun` | A frame's passes between ticks |
| `Simulation::save_point`, `SavePointRun`, `SavePoint` | The save copy of every loaded region at a sync point |
| `SimulationBuilder::binds` | The binds a world starts with: on a load, those of the saved world, bound before its first region loads (D142) |
| `RunError` | How a run fails: the error, and the simulation when nothing ran |
| `Stage`, `Pass`, `Registration`, `StageBuilder`, `sets::INPUT` | The four stages of the tick schedule, the two passes, how a registration function adds to them and how `app` orders other crates' sets, and the one set a consumer orders itself after at the sync point |
| `PlayerSample`, `InputApplier` | A player's quantised input for a tick, and the hook that writes the typed component |
| `SessionEvent`, `SessionApplier` | A player joining or leaving, and the hook that spawns, re-claims or despawns the player's entity |
| `TickInput::readiness`, `ReadinessChange`, `PlayerReadiness` | What each player's client has acknowledged, as a journaled input, and the record a `Server` world keeps of it for the game's mover (D201; applied from lane `hold` on) |
| `StagedState` | The hook `net` and `predict` fill at the sync point |
| `RegionBundle` | What a frame carries for a region that loads |
| `RegionControl`, `RegionAtlas`, `RegionCell`, `Within`, `RegionPolicy`, `StreamingAnchor` | Activation, streaming, release and pinned regions: the server's policy and its inputs |
| `RegionLifecycle`, `RegionRequest`, `RegionExport`, `LoadFailure`, `SessionFailure`, `AssetFailureEvent` | The lifecycle's state and outputs |
| `RegionAtlas::from_layout` | The atlas of a cooked world, from `lactose_bundle::RegionLayout` (D175) |
| `StreamingTarget` | A region a game system wants loaded ahead of any anchor: the frame-level request of verification row 84 (D175, facade) |
| `RegionUrgency`, `RegionLifecycle::urgency` | How urgently a requested region is wanted, from the priority and the distance of what wants it: what a streaming driver orders its loads by (D175, facade) |
| `ResidentAssets`, `RegionLifecycle::take_resident_assets` | The assets a loaded region's residents name beyond its table, for the driver to add to the region's set (D175, facade) |
| `Hashers`, `Simulation::world_hash`, `Simulation::hash` | The world hash of architecture section 8.3 |
| `RegionDigest`, `DigestRows`, `Differences`, `FieldDifference` | The field-level diff produced on a mismatch |
| `TickDelta`, `CurrentTick`, `TimeScale`, `TICK_RATE_HZ` | Time as the simulation sees it |
| `harness::{ChunkCapacity, layout_mode, layout_mode_of, run_recorded}` | What a simulation test under SOUR uses |
| `journal::{Journal, JournalHeader, Checkpoint, SessionState, JournalFrame, JournalLoad, SessionId}` | A journal in memory: what its world was built with, the state it starts from, and a frame a tick with its hash (D201) |
| `journal::{encode_start, encode_frames, segment_name, segment_checksum, JournalReader, JournalEnd, SEGMENT_TICKS, MAX_SEGMENT_BYTES, PRELUDE_BYTES, READ_FACTOR, FORMAT_VERSION}` | A journal on disk: numbered segment files, their bytes and bounds, the checksum that chains each to the one before, and the reader that says where a journal ends (D201) |
| `journal::service_key`, `Checkpoint::services` | The bytes of the services that hold state beside the rows, by the hash of a declared name (D124, D201) |
| `Simulation::session_state`, `Simulation::restore_session` | Every row a session wrote, the readiness record and the lifecycle's held joins and requests, taken for a checkpoint and restored by a replay (D201) |

Hidden plumbing, which the implementation may reshape: the input sync point's systems, in a
private module (`sim::begin_tick`, `sim::apply_frame_regions`, `sim::apply_sessions`,
`sim::apply_inputs`, `sim::apply_staged_state`, `sim::apply_region_policy`, and the save
pass's `sim::save_copy`), and the three private service resources they take (the frame
slot, the lifecycle slot, the save slot). No consumer can name a system or the lifecycle:
`sets::INPUT` is the only hook, and `Simulation::lifecycle` the only way to the lifecycle.

## What each consumer needs, and where this surface gives it

| Consumer | Needs | Where |
|---|---|---|
| `app` (headless, milestone 1) | Build from a registry, a kind, SOUR's layout and chaos, an executor, setup functions and registration functions; order other crates' sets | `TypeTable`; `SimulationBuilder::{new, layout, setup, systems, check, inputs, sessions, staged_state, regions, policy, log_retention, build}`; `Registration::order` from a registration function of `app`'s own; chaos is the executor builder's |
| | A `'static` task owning the world and schedules, paced by `TickPacer`, driving `Schedule::run_tick` | `Simulation` is `Send` and owns both; `step` drives `run_tick`, `run_passes` the passes; the task, every clock and the time scale it paces by are `app`'s ("The timer root" below) |
| | The overload ladder's inputs surfaced, not decided | `TickBudget::behind` from the pacer; `RegionPolicy::activation_radius` is the rung the ladder turns; decimation and join refusal are not here |
| | Pause and time scale as a replicated resource | `TickInput::time_scale`, mirrored into `TimeScale` (replicated) by the sync point |
| | Players joining and leaving as journaled inputs | `TickInput::sessions`, `SessionApplier` |
| Game crates | `TickDelta`, the tick | `Res<TickDelta>`, `Res<CurrentTick>` (or `Ctx::tick`); the time scale is not theirs to read |
| | Configuration resources; world-global persistent state | A setup function inserts configuration, `derived`; world-global persistent state is a region resource of a pinned region |
| | Add sets to the simulation stage without owning the stage list | `Registration::stage(Stage::Simulation).sets(..).add(..)`; the stages are `Input`, `Simulation`, `Physics`, `Post` |
| `physics-api`, `anim` | A place for the sync, the step and the write-back, and for what reads them; the solver pool | `Stage::Physics` for the exclusive sync at its sync point and the once-per-tick step with `Job`; `Stage::Post`, whose sync point runs the exclusive write-back first, for readers of stepped rows; `Stage::Simulation` for the sim skeleton's state machines; a setup function hands in the backend's service with the pool `app` built outside the boundary |
| `input` | How a per-tick batch of inputs reaches the sync point; where the typed write happens | `TickInput::inputs` as `PlayerSample` bytes by player; `InputApplier` beside the component's definition |
| `net-api`, `net` | Apply staged state at the sync point; the gather as a pass; spawn with the server's key and bind; sessions | `StagedState` on a client; `net-api`'s `net::gather` system, placed by `lactose_net_api::register_systems`, copies the rows changed since its `ChangeMark` and the structural log since its `LogCursor` into `GatherState`'s frame; `&mut World` inside the hook; `TickInput::sessions` on the server |
| `predict` | The deterministic step to re-run; snapshot, restore, horizon; the proxy update at the sync point | `step` with the ring's `TickInput`s; `world_mut()` between runs; `StagedState` in the prediction world; `StreamingAnchor` on the local player's entity; `app` runs `run_passes` on the prediction world too |
| `persist` | Save at a sync point into records; load through the one path an unload uses; a world that holds the save's binds before its first region loads | `save_point` → `SavePoint { tick, next_net_id, regions }`; `SimulationBuilder::{tick, next_net_id, binds}` plus `TickInput::loaded`; `RegionLifecycle::take_exports` on unload |
| Region lifecycle | Policy inputs and outputs as data, testable without `net` or `asset` | Inputs: `StreamingAnchor` rows, joins, `RegionPolicy`, `RegionAtlas`, pinned regions, `TickInput::{loaded, assets}`; outputs: `RegionLifecycle::{take_requests, take_exports, take_load_failures, take_session_failures, take_asset_failures}` and the modes on the world |
| The streaming driver (`app`, lane `stream-impl`) | The atlas of the cooked world; which region to load first when a budget holds loads back; the assets a region's residents name that its table lacks; the tick a spawn named one | `RegionAtlas::from_layout`; `RegionLifecycle::urgency` for each region it is loading; `RegionLifecycle::take_resident_assets`; `take_asset_failures`. It asks nothing of a store here: `take_requests` and `take_exports` are unchanged, and what it answers with is `TickInput::{loaded, assets, failures}` |
| `game-sim` (teleport and respawn, row 84) | A region loaded before the entity moves there, with no anchor near it; a way to tell when it is | A `StreamingTarget` on any row of a loaded region; `World::region_mode(region)` is `Some` once it loaded; the move and the removal of the target are the game's second phase ([sketch](#streaming)) |
| The world hash | `world_hash(region) -> u64`, per-type hashers from the erased registry, a diff on mismatch | `Simulation::world_hash`, `Hashers` filled by `TypeTable::register`, `RegionDigest::diff` |
| SOUR | Build from the session, run ticks, record a hash per tick, write the chaos log | `harness::layout_mode`, `harness::layout_mode_of`, `harness::run_recorded`, `Simulation::hash`; the glue is `tests/sour_glue.rs` |
| Journal replay (`app`) | One shape in memory and in bytes; a segment's bytes from the frames of sixty ticks, with no file access here; a reader it can drive from a task that awaits each file; the session state in one call each way; a key for a service's bytes; the checksum of the segment it just encoded, for the next one's `previous` | `journal::{Journal, encode_start, encode_frames, segment_name, segment_checksum}`; `JournalReader::{wants, give, finish}`; `Simulation::{session_state, restore_session}`; `journal::service_key` |
| The server with clients (`app`, lanes `server-net` and `hold`) | A journaled input for what a client acknowledged, several regions a tick for one player, that cannot displace a `Leave` | `TickInput::readiness`, keyed by player and region, applied after the sessions |
| `game-sim`'s mover (lane `net-scene`) | Whether a player's character may enter a region, read in a system, with one answer in a world with no client | `Res<PlayerReadiness>`, `PlayerReadiness::admits`; the builder inserts an empty record in every world |

## The registration a game crate writes

Types, resources and systems are registered by three functions, so that the registry and
the hash table cannot disagree, every resource a system names exists before the schedules
prepare, and no system is added that its types do not support:

```rust
use lactose_core::Result;
use lactose_ecs::{SystemSet, World};
use lactose_sim::{Registration, Stage, TypeTable};

pub static MOVEMENT: SystemSet = SystemSet::new("game_sim::movement");

/// Every component and resource of this crate, through `TypeTable::register::<T>()`.
pub fn register_types(types: &mut TypeTable) -> Result<()> {
    // types.register::<Health>()?; types.register::<Gravity>()?; ...
    Ok(())
}

/// Every resource and service a system of this crate names; world resources are `derived`.
pub fn setup(world: &mut World) -> Result<()> {
    // world.insert_resource(Gravity(..)); (the physics resource is `app`'s:
    // `lactose_physics_api::setup` in `app`'s setup closure)
    Ok(())
}

/// Every system of this crate, placed in its stage.
pub fn register_systems(registration: &mut Registration) {
    registration.stage(Stage::Simulation).sets(&[&MOVEMENT]);
    // registration.stage(Stage::Simulation).add(&APPLY_GRAVITY).add(&SWORD_HIT); ...
}
```

`app` calls every crate's `register_types` on one `TypeTable`, hands it to
`SimulationBuilder::new`, and adds every crate's `setup` with `SimulationBuilder::setup`
and `register_systems` with `SimulationBuilder::systems`, then one registration function of
its own for the `Registration::order` edges between crates' sets. A system whose `worlds`
exclude the builder's kind is skipped by `StageBuilder::add`, so one set of functions
serves the server, the client and the prediction world; a function that must differ by
kind reads `Registration::kind`.

## Behaviour the signatures cannot express

**Time**

- `TICK_RATE_HZ` is 60 and `TickDelta` is `Scalar::ONE / Scalar::from_u32(60)`, inserted by
  the builder in every world; the same bits on every target. `TickDelta` is never changed:
  time scale changes how often ticks run, never the delta.
- The time scale is `app`'s decision on the server and enters the world as an input:
  `TickInput::time_scale`, which `sim::begin_tick` writes into the `TimeScale` resource, so
  it is journaled and `lactose-predict`'s ring carries it. The world's `TimeScale` is a
  mirror: the pacer's scale is `app`'s own copy (on the server its decision, on a client
  the latest value `net` received), never read back from the world, and no game system
  reads it, since a paused world runs no system that could unpause it and the scale is not
  simulation state. The resource is `replicated` so that `net` carries it to clients, and
  `derived`. Because clients learn the scale from the world's mirror, a pause is entered
  by running one tick whose frame carries `time_scale: Some(PAUSED)` and then setting the
  server's pacer to zero, and left by setting the pacer first and putting `Some(scale)` in
  the next frame. `app` gives the pacer `f64::from(thousandths) / 1000.0`, outside the
  boundary; `sim` computes no float from it.
- `CurrentTick` is rewritten by `sim::begin_tick` from `World::tick` at every input sync
  point and read through `CurrentTick::get`; a write (a decoded value, or `world_mut`) is a
  bug the type cannot prevent, bounded to one tick. Between runs it equals
  `Simulation::tick`; `World::tick` is the source of truth.
- Nothing in this crate reads a clock. A step takes ticks, not time: the timer root owns
  `Instant`, `TickPacer` and the catch-up cap; `step` and `run_passes` are the deterministic
  bodies it calls.

**The timer root** (architecture sections 5.1 and 11) is `app`'s task, in outline
(`tests/consumers.rs` compiles it against `TickPacer`):

```rust
let period = Duration::from_secs(1) / TICK_RATE_HZ;
let mut pacer = TickPacer::new(Instant::now(), period, 4);
loop {
    let budget = pacer.poll(Instant::now()); // re-simulation does not share the cap (D122)
    for _ in 0..budget.ticks {
        simulation = simulation.step(&executor, next_frame()).await?;
    }
    simulation = simulation.run_passes(&executor).await?;   // once per frame, paused or not
    if budget.behind { /* server: climb the ladder; client: resync (section 11) */ }
    pacer.set_time_scale(f64::from(time_scale.thousandths) / 1000.0); // app's own value
    executor.sleep_until(budget.next_deadline).await?;
}
```

**Runs**

Every run takes the simulation by value and hands it back when it resolves, as
`Schedule::run_tick` does with the world, because the run shares the world with jobs on
other workers. A run that fails before anything ran hands the simulation back inside the
`RunError` (`simulation: Some`): the kind check of `save_point`, and `Schedule::prepare`,
which every run performs first (and `run_passes` for both passes before either runs) and
which a resource or service removed through `world_mut()` or by a hook can fail. Two
failures after something ran hand it back too, since the world survives them: `Gather`
prepared again after `Extract` ran (an extract system can remove what a gather system
names), the simulation then holding `Extract`'s work and not `Gather`'s; and a
`save_point` whose export failed, which changed nothing. After `Cancelled`, the executor
having shut down mid-run, the world is torn and `simulation` is `None`. A `RunError` never hands back the `TickInput`: a caller that retries keeps a clone
of the frame. `RunError` converts into `lactose_core::Error`, so `?` into a plain `Result`
drops the simulation as a plain error would; a caller that wants to keep it matches. Every
schedule is built and prepared at `build`, so a `ScheduleError` is a build error of kind
`InvalidData` carrying it, never a run error, unless the world was changed since.

`SimulationBuilder::check(f)` (D122) adds a check that `build` runs after every setup and
registration function and before any schedule is built or prepared. Each check, in the
order added, is called once with the world's registry and every system descriptor added
for the builder's kind, in the order added: this crate's six input systems first, then
those of the registration functions in the order their calls added them, across stages
and passes, then `sim::save_copy` on a server. The first error fails the build as
returned and the later checks do not run. `app` hands
`lactose_predict::check_prediction_reads` to the prediction world's builder. The six
exclusive systems of the input sync point are listed by name in
`lactose_predict::EXCLUSIVE_SYSTEMS`; renaming one changes that list in the same commit.

`Simulation::step(executor, input)` does the following, in this order, and nothing else:

1. On a `Client` world, `World::set_rollback_horizon(tick)` with the current tick, since it
   never rolls back; the prediction world's horizon is `lactose-predict`'s, and a `Server`
   world's is step 5 (D142).
2. Puts `input` where the sync point systems take it, and runs the tick schedule with
   `Schedule::run_tick`. The first stage's sync point is the input sync point: the ECS
   zeroes transient columns and clears events and input ticks (every channel is already
   empty, cleared at the previous run's closing sync point, D126), then the exclusive
   systems of `Stage::Input` run, this crate's six first (below), then every other
   exclusive system placed there, then the stages' systems. The tick advances by one.
3. Trims the structural change log of the entries older than the builder's
   `log_retention` (120 ticks by default): the step keeps a ring of one
   `StructuralLog::cursor` per step, seeded with the log's end at `build` so the first
   steps' entries are kept like every later step's, and trims to the oldest with
   `World::trim_structural_log`, which ignores a cursor made stale by a restore, a load or
   the stamp rebase, so those heal on their own. A consumer whose `LogCursor` has fallen
   further behind gets `None` from `StructuralLog::since` and does a full pass; no consumer
   trims the log itself. The retention must be at least the timer root's catch-up cap: a frame
   that runs several ticks trims before its passes run, so a consumer that reads the log once
   per frame (`net-api`'s replication gather) finds its cursor stale at every gather after a
   catch-up frame if the retention is below the cap. `build` cannot check it, since the cap is
   `app`'s.
4. On a `Server` world, takes and drops the presentation events, so the queue does not
   grow (architecture section 9.4) whatever drives the steps, unless the world was built
   with `SimulationBuilder::keep_present_events`, the option of a `Server` world that is
   shown (D162): its caller takes them after each frame's passes
   (`World::take_present_events`) and bounds the ticks it runs between two takes. Every
   other kind leaves them for `predict` or presentation.
5. On a `Server` world, `World::set_rollback_horizon` with the tick after the one just run
   (D142). A server never rolls back and an entity it despawned never returns, so the step
   ends by passing the horizon over every despawn up to and including its own tick, and the
   world drops the bind of each despawned entity that had a predicted origin: between steps
   a server holds no bind of an entity despawned in a step, and one despawned through
   `world_mut()` between steps, an unjournaled edit, keeps its bind until the next step ends
   ("Saves and loads", the binds of a save). The delivered presentation-event keys the same
   call prunes are those of the events step 4 dropped, or a shown world's caller took. A `Client` world keeps step 1: it
   exports and saves nothing, so nothing there rests on when a despawned entity's bind goes.
6. Resolves with the simulation at the new tick.

`Simulation::run_passes(executor)` prepares the `Pass::Extract` and `Pass::Gather`
schedules, then runs each with `Schedule::run_pass`, in that order and only if a system
was registered for it (the tick does not advance, nothing is zeroed and no event is cleared
at its first sync point, and its closing sync point clears every channel, as every run's
does). The timer root
calls it once per frame after the frame's ticks, paused or not, on the server and on both
client worlds: what was edited between ticks is still extracted and replicated, and the
prediction world's local player is extracted every frame (section 9.4). A gather therefore
covers every tick since the last frame, up to the catch-up cap, and `net`'s staging buffer
is per frame rather than per tick. `lactose-predict`'s re-simulation calls `step` alone, so
extract never runs against a discarded tick.

- The futures are `Send`; they are driven by the task that owns the simulation. A future
  dropped mid-run drops the simulation when the run's jobs finish.
- A `Client` world runs this crate's systems and nothing of the game (architecture section
  5.3): its step is the sync point, the empty stages and nothing else. A `Prediction` world
  runs the systems that name `prediction`.
- A world has no region until a bundle loads. A region created directly through
  `world_mut()` is an unjournaled edit: tests, and in `app` its replay driver alone, which
  rebuilds there the regions of a journal's checkpoint before its first step ("Journal
  replay"), an edit the journal itself holds. Everything written through `world_mut()` is
  unjournaled; beside that restore `app` changes the `RegionPolicy` there, never while a
  journal is being written, and nothing else of the world's state, and moves `net`'s
  frames through `lactose_net_api`'s
  `StagedInbox` and `gather_state`, which reach service resources and not world state.

**The input sync point** (architecture sections 6, 9.1, 9.2 and 14)

This crate's six exclusive systems are in `sets::INPUT`, placed first in `Stage::Input`,
and ordered among themselves by `after` edges. Their order is fixed in every world:

1. `sim::begin_tick`: `CurrentTick` takes the world's tick; `TimeScale` takes the frame's
   `time_scale` when it is `Some`.
2. `sim::apply_frame_regions`: the frame's `failures`, then under `Directed` its `unloaded`,
   then `loaded`, `assets` and, under `Directed`, `modes`. "Regions" below gives the rules.
3. `sim::apply_sessions`: on a `Server` world, each held `Join` whose region is now loaded
   and each entry of `TickInput::sessions`, in ascending `PlayerId` order, through
   `SessionApplier::apply`; on any other kind the frame's sessions are dropped and logged,
   since a client learns of players through staged state. Then, from lane `hold` on, the
   frame's `readiness` in ascending key order ("Readiness" below), in the same system, so
   the sync point keeps its six.
4. `sim::apply_inputs`: for each entry of `TickInput::inputs` in ascending `PlayerId`
   order, `World::set_input_tick(player, input_tick)`, then `InputApplier::apply`. Without
   an applier (the builder's default) every input is dropped and logged, after its input
   tick is set.
5. `sim::apply_staged_state`: `StagedState::apply(world, tick)`. The default does nothing.
   A `Prediction` world's `dyn StagedState` is replaced after build by
   `lactose_predict::Predictor::new`, which owns the simulation from then on and reinstalls
   the hook at `resync` (D122).
6. `sim::apply_region_policy`: under `Anchored`, the policy ("Regions" below); under
   `Directed`, nothing. Last, so it sees the sessions' spawns.

A crate that must act at the sync point after all of that places an exclusive system in
`Stage::Input` in a set declared `.after(&[&lactose_sim::sets::INPUT])`. Nothing can be
ordered before `sets::INPUT`: two unordered exclusive systems in one stage are a schedule
error, this crate's edges already order its own, and a `Registration::order` edge whose
`after` is `sets::INPUT` is a `ScheduleError::Cycle` at `build`. Two crates that both add exclusive
systems to one pass, or after `sets::INPUT`, do not name each other: `app` orders their
sets through `Registration::order(before, after)`, which adds the edge to the schedule
that declares the sets (the tick schedule across any of its stages, or the one pass that
holds both); a set no schedule declares, or two sets declared in different schedules, is
`ScheduleError::UnknownOrderedSet`, an edge against the stage order a `Cycle`, both at
`build`. A pass none of whose systems runs in the world's kind does not exist in that
world, and an edge between two of its sets orders nothing there, so one ordering function
serves every kind. An error from any hook is logged at target `curd` and that entry is
skipped; the tick runs.

A `TickInput` is applied field by field in the order its fields are declared, each map in
ascending key order. Every keyed field is a map, so a frame cannot hold two entries for one
key; `failures` is a list applied in frame order and is not state. The frame for tick *T*
is the one passed to the step that runs *T*; `lactose-predict` re-simulates by passing the
ring's frames again, in order, and a replay passes the journal's.

What `SessionApplier::apply` must do, on the server: for `Join { region }`, spawn the
player's entity in `region` through `World::spawn` with a key from
`World::allocate_net_id`, or re-claim the entity the game keeps for the player across saves
(found by a persistent component of the game's, such as a saved player identity), in
either case adding `ClaimedBy { player }` and `StreamingAnchor` among the game's
components; for `Leave`, despawn that entity, or remove the claim and the anchor and leave
the game's row for the next join, resolving it from world state: the row with `ClaimedBy`
for the player that also carries `StreamingAnchor`, never a side table. A save carries no
session state, so on a load every player joins again. A `Join` is applied at the first
sync point at which its region is loaded, which may be later than its frame: until then
the lifecycle holds it and its region counts as the player's position for activation. A
`Join` for a region the atlas lacks, under `Anchored`, is refused and reported as a
`SessionFailure` of kind `NotFound` (`take_session_failures`), neither held nor applied. An
event the applier fails is skipped and reported the same way, with the applier's error. A
`Leave` is applied at once, and one that finds a held join cancels it and reaches the
applier as every `Leave` does (D201). A player may hold a row from an earlier join and a
second join held for another region, and a leave that stopped at the held join would leave
that row claimed and anchored with no one behind it. So an applier's `Leave` for a
player with no claimed row does nothing and returns `Ok`, which is part of what
`SessionApplier::apply` must do. And it keeps no state between calls that a call's writes
depend on: what `apply` writes is a function of the world, `player` and `event`. Such state
would be in no save and no checkpoint, so a session resumed or replayed from one would write
otherwise and hash apart. A newer `Join` replaces a held one. Held joins are
journaled, since they came through a frame, and not snapshotted, which is fine on the
server, the only kind that honours them.

What `InputApplier::apply` must do, beside the component `lactose-input` defines: decode
`sample.sample` with the component's `CheckedBitPattern`, resolve the player's entity from
world state as the session applier does, and write the value with `World::insert` or
`World::get_mut`. In the prediction world that lookup resolves because `lactose-predict`
writes `StreamingAnchor` on the local player's entity beside its claim, where under
`Directed` it has no policy effect. The component is `transient`: the input sync point
zeroes it, then the applier writes it, and the applier's crate adds an exclusive system
of its own in a set after `sets::INPUT` that declares `writes = [Sample]`, so that its
readers have a declared writer. It is never `derived`: a derived value is neither hashed
nor saved, so a stale sample (a player who left while the game kept the row) would drive
the simulation from state no save, journal or hash holds. The same applier serves the
server, the prediction world and a replay. Of the entry, what `apply` writes depends on
`sample` and `input_tick` alone, never on `PlayerSample::substituted`, nor on state the
applier keeps between calls; beside them it reads the world and the player as above. The
mark is the journal's: `lactose-predict` does not re-simulate a substitute equal to the
sample it ran.

What `StagedState::apply` may do: on a client, everything received, through `World::spawn`
with the server's key, `World::bind`, `World::insert`, `World::columns_mut` or
`Mut::set_if_neq` so that an equal value does not dirty a row, `World::move_alone_to_region`
for an entity the server moved between regions, `World::remove` for a component the server
removed, and `World::despawn_alone` for a tombstone, each for the one entity the frame
names, since a client's `OwnedBy` edges are as old as each region's document (D141); in the
prediction world, the proxies' positions for the tick from their per-tick history. On the
server it is the default and does nothing.

**Regions** (architecture sections 6, 9.7 and 14)

`sim::apply_frame_regions` applies, in this order, logging every refusal at target `curd`:

1. Each `TickInput::failures` entry becomes an `AssetFailureEvent { tick, failure }` in the
   lifecycle, in frame order, for `app` and `net` to take: the tick-stamped event of
   section 14. The lifecycle does nothing else with it; policy is outside.
2. Under `RegionControl::Directed`, each `unloaded` region, ascending, is unloaded as
   described below if loaded, else logged; before this frame's bundles, so a resync that
   replaces a region takes one frame. A frame may unload many, and this crate bounds none:
   the count is that of whoever writes the frame, for a client's worlds the server's, whose
   relevance the frame follows. Under `Anchored` the list is ignored and logged.
3. Each `TickInput::loaded` bundle, ascending by region. It is refused with a `LoadFailure`,
   and nothing changes, if the region is loaded already (`InvalidData`); under `Anchored`,
   if the region is absent from the atlas (`NotFound`) or neither pinned, nor requested,
   nor within the release radius of an anchor, this frame's `Join` regions counted as
   anchors (`InvalidData`, "not wanted"); if the overlay was made against another baseline
   (`VersionMismatch`, `Overlay::check_against`); or if a resource is not a registered
   persistent resource whose bytes validate, or a transient key is not a registered
   transient resource (`VersionMismatch` for a schema the registry disagrees with,
   `InvalidData` otherwise). Everything is checked before `World::create_region`, and
   `World::load_region` validates before it mutates, so a refused bundle leaves no row, no
   log entry and no bind. Accepted, it is `create_region` with the bundle's seed and, under
   `Directed`, its mode (under `Anchored`, `Frozen`); `load_region(baseline, overlay)`;
   `insert_region_resource_erased` for each resource, `insert_region_resource_zeroed` for
   each transient key, and `set_region_assets` for the bundle's table if it has one. Under
   `Anchored` the region is then no longer requested.
4. Each `TickInput::assets` table, ascending by region: `World::set_region_assets` if the
   region is loaded after step 3, replacing the one it has (a hot reload, tick-stamped by
   the frame; the mode does not change for it); otherwise dropped and logged. Nothing
   waits for a region: a bundle brings its first table in `RegionBundle::assets`.
5. Under `Directed`, each `modes` entry, ascending, is applied with `World::set_region_mode`
   if the region is loaded, else logged. Under `Anchored` the list is ignored and logged,
   and so is a bundle's `mode`.

`sim::apply_region_policy` does nothing under `Directed`. Under
`RegionControl::Anchored { atlas, pinned }`:

- The radii are read from the `RegionPolicy` resource and clamped: the streaming radius to
  at least one, the activation radius to at most `streaming_radius - 1`, the release radius
  to at least `streaming_radius`, each clamp logged. `build` requires `release_radius >= streaming_radius > activation_radius`
  and `streaming_radius >= 1`; the clamp keeps the invariant when the overload ladder turns
  `activation_radius` at run time.
- The anchors are the regions of every row that has `StreamingAnchor`, whatever the
  region's mode, plus the region of every held `Join`. The active set is every region of
  the atlas within the activation radius of an anchor's cell, the wanted set every region
  within the streaming radius, the kept set every region within the release radius, each
  by `RegionCell::distance` (the larger axis distance) through `RegionAtlas::within`; every
  pinned region is in all three sets, whatever the anchors. The policy's cost follows the
  rings, not the atlas: each set costs the cells within its radius of each anchor, and the
  loaded set is read once per sync point.
- Of the loaded regions not in the kept set, the one with the lowest `RegionId` is unloaded
  (below), and no other in that tick: *One region a tick* follows this list. Each requested
  region not in the kept set, ascending, is no longer requested and gets a
  `RegionRequest::Cancel`; a bundle for it that still arrives is refused. Each wanted
  region not loaded and not requested, ascending, gets a `RegionRequest::Load` and is
  requested until its bundle loads or the request is cancelled; so every pinned region is
  requested at the first sync point and never released.
- Each loaded region, ascending, is set `Simulated` if it is in the active set and
  `World::region_assets` is `Some`, else `Frozen`. So a region enters `Simulated` only
  when its bundle is loaded and its asset table has entered, and leaves it at the sync
  point after its last anchor moves out of the activation radius; a pinned region is
  `Simulated` as soon as its table has entered. The gap between the streaming and release
  radii is the lifecycle's hysteresis: an anchor jittering on a border loads and unloads
  nothing. The overload ladder's own hysteresis is `app`'s, on `activation_radius`.
- World-global persistent state, which belongs to no player's surroundings (a world-wide
  quest flag, an economy), is a region resource of a pinned region: hashed and saved with
  it, and simulated whenever the server runs.
- Because the streaming radius exceeds the activation radius, an entity in a `Simulated`
  region can only cross into a loaded region, where the ECS freezes it with the region
  (section 9.7). A command that names an unloaded region is dropped and logged by the ECS
  (D117); a teleport or respawn into an unloaded region is a two-phase operation the game
  performs ("Not in this crate yet").
- With no anchor, no held join and no pinned region, every loaded region is unloaded, one a
  tick, and nothing is requested, so a server loads its first region only once a player joins: the
  headless app and tests use `Directed`, a `Join`, or a pinned region.

*One region a tick.* A tick lets go of at most one region under `Anchored`, since a step that
let six of a few hundred rows go passed a quarter of a server's tick (D194). The lowest
`RegionId` goes. The others stay loaded in the mode every region outside the activation radius
has, `Frozen`, and are exported at their own unload and not before.
The rule bounds a count and promises no time: what one region's unload costs follows its rows,
and the step it falls in holds whatever else the caller does for a region that left
(`crates/app/README.md`, *A server's numbers*).

- *Judged anew.* Which regions wait is recorded nowhere: the next tick reads its own anchors,
  targets, held joins and pinned regions and lets the lowest of what they do not keep go. One
  that is kept again by then stays, with no load and no export. So a checkpoint's replay
  unloads the same regions at the same ticks from the regions the checkpoint holds. A save
  holds a region that waits as it holds any loaded one. A world started from the save
  requests what its own anchors want, so it loads such a region only once one wants it, and
  hashes apart from the world that went on until that one has let the region go, as over any
  region that the release radius alone keeps.
- *What is no unload is not bounded.* A tick cancels every request the kept set lost and makes
  every one the wanted set gained. A region that enters and one that leaves in one tick do not
  wait for each other: the tick pays for both.
- *No region waits for ever.* A region waits one tick for each lower one that nothing keeps,
  and the atlas is finite, so with the anchors at rest the wait ends within as many ticks as
  the atlas has regions. Anchors that move let more loose: the wait is without end only if
  lower regions are let loose at one a tick for as long, which is a border that leaves six
  behind crossed every six ticks. A player at 16 m a second crosses one of 256 m in 960, so
  thirty-two of them let loose about one region in five ticks. A region whose export fails stays
  loaded, is tried again each tick, and does not hold back those above it.
- *A region that waits is loaded.* Whoever counts loaded regions counts it, a driver's budget
  among them, for one tick more for each region before it.

An unload, under either control: on a `Server` world, `World::export_region` into a
`RegionExport`, then `World::unload_region`, then a `RegionRequest::Release`. The export fails
for one thing only, a row that `World::spawn` or `World::spawn_erased` put under a `Predicted`
key nothing has bound, since a server binds what a command spawns and stores no owner without a
`NetId` (D141): the region then stays loaded, with an error logged. A region the same frame
unloads and loads again (a one-frame resync under `Directed`) is replaced, and its
`Release` is withdrawn once the bundle loads. On a world that is not `Server` an unload
does not export, and `take_exports` is always empty there.

- The lifecycle's own state (what is requested, held joins, its outputs) is server-only
  session state, which the server never rolls back; it is not in a snapshot, and
  architecture section 10's list of what a restore keeps is unchanged. A journal records it
  with its checkpoint, since a save does not. A prediction world under `Directed` rebuilds
  what it loaded from the ring's frames; its lifecycle holds load failures, which a
  re-simulation of the refusing tick makes again since the ring re-passes its bundles, and
  which a re-simulation can also make for a bundle its first application loaded, and asset
  failures; `app` alone takes both, once per frame after `reconcile`, and reports a refusal
  unless it reported that tick and region since the ring last restarted
  (`crates/app/README.md`, "The client's frame"). A frame's `failures` are stamped each time
  the frame is applied, so `predict` strips `failures` from the frames it re-simulates: the
  first application stamped them.
- An unload's `RegionExport` is what a save of that region would hold: rows in ascending
  `NetId` order, reference fields as stored, the seed and the persistent resources, with the
  transient components and resources listed by key. `lactose-persist` diffs it against the
  baseline into the overlay of section 15.2 and keeps the result as the region's records
  until the region loads again. The overlay is also what section 9.3 sends a client on
  relevance: the server's `app` runs `persist`'s diff on the export and `net` sends the
  overlay; the client builds a `RegionBundle` from it without diffing.
- `RegionAtlas::insert` refuses a region or a cell already placed; `within` yields the
  regions within the radius in ascending `RegionId` order, the centre's region included,
  at a cost of the smaller of the atlas and the (2r + 1)² cells within radius r.

<a id="streaming"></a>
**Streaming** (architecture section 14; D175; `tests/stream.rs` holds each rule, ignored
until the lane named there)

The lifecycle neither names nor reads a store. A driver outside the boundary
(`lactose-app`'s `Streamer`) answers its requests from one, and everything the driver
decides by (a priority, a budget, the order its loads finished in) stays outside. What
this crate adds for it is three reads of the lifecycle and one component.

- `RegionAtlas::from_layout(layout)` inserts every entry of a cooked layout as
  `RegionId(entry.region)` at `RegionCell { x, y }`, and is the one reading of the
  layout's integers as those types. A layout that decoded never makes it fail.
- `StreamingTarget { region, priority }` is read where the anchors are, at
  `sim::apply_region_policy` under `Anchored`. For each row of a loaded region that has
  one, every region of the atlas within the streaming radius of `region`'s cell joins the
  wanted set and every region within the release radius joins the kept set, exactly as
  for an anchor residing in `region`; none joins the active set. A bundle for a region
  within the release radius of a target's cell is wanted, as one within that of an
  anchor is (step 3 of `sim::apply_frame_regions`). So a target's region and its ring
  load `Frozen` and stay loaded with no anchor near, and unload, one a tick, from the sync
  point after the last target and anchor that kept them is gone. A target whose region the atlas
  lacks is logged at target `curd` and wants nothing. Under `Directed` a target has no
  effect. A target a system adds in tick `T` is read at the sync point of tick `T + 1`.
- A target is session state, `derived` like `StreamingAnchor`: not saved, not hashed, not
  replicated, and absent after a load. The game's own persistent record of what it is
  waiting for is the truth, and the game's system writes the target from it each tick it
  is wanted, which is what restores it after a load. The teleport stays two-phase in the
  game: phase one records the destination and adds the target; phase two, in a later
  tick, sees the destination loaded, moves the entity (`Commands::move_to_region`) and
  removes the target. The entity's own `StreamingAnchor` activates the region at the
  next sync point. A move commanded before the region is loaded is still dropped and
  logged by the ECS (D117).

  ```rust,ignore
  // Phase one, where the game decides the teleport: a persistent record and the target.
  cmd.insert(key, PendingTeleport { to });
  cmd.insert(key, StreamingTarget::new(to, 0));

  // Phase two, an exclusive system of the game at a sync point of a later tick.
  if world.region_mode(pending.to).is_some() {
      world.move_to_region(key, pending.to)?;
      world.remove::<StreamingTarget>(key)?;
      world.remove::<PendingTeleport>(key)?;
  } else if world.get::<StreamingTarget>(key).is_none() {
      // After a load: the record is saved, the target is not.
      world.insert(key, StreamingTarget::new(pending.to, 0))?;
  }
  ```

  The sketch is the shape `game-sim` writes, not a compiled system.
- `RegionLifecycle::urgency(region)` is `Some` exactly for a requested region. Its value
  is the greatest `RegionUrgency` over the sources within the release radius of the
  region at the last sync point: each `StreamingAnchor` row at its region's cell with the
  anchor's priority, each held `Join` at its region's cell with priority zero, each
  `StreamingTarget` row at its target's cell with the target's priority; a pinned region
  is `RegionUrgency::PINNED`. `RegionUrgency`'s order is priority first, then the nearer.
  `PINNED` is the greatest value, at or above every other: a source of priority
  `u32::MAX` in the region's own cell equals it, and no priority is reserved.
- A priority decides nothing inside the boundary: the wanted, kept and active sets, every
  mode and every hash are the same at every priority, and the lifecycle only reports it.
- `RegionLifecycle::take_resident_assets()`, on a `Server` world: at every input sync
  point, after the frame's bundles and tables, the lifecycle reads the structural log's
  entries since the previous sync point. For each entity a `Spawned` entry put in a
  loaded region that has a table, each a `Moved` entry moved into one, and each that
  gained a component by an `Added` entry, it reads the asset references the entity's
  persistent components hold at any depth (the gained component's alone for `Added`).
  Each ID that is not `AssetId::NONE` and that the region's table does not name joins
  one `ResidentAssets { tick, region, assets }` for that region and sync point; the
  entries come out in sync-point order and ascending by region within one. An entity
  already despawned or moved on when the sync point reads the entry is passed over.
- One rule decides which fields name a region's assets, for this reader and for a save's
  (`lactose_persist::RegionRecords::assets`): the fields a save writes, which are those
  of persistent components and of persistent region resources. A transient or a derived
  component is read by neither; an asset one names is the game's to keep inside the
  region's table, and a read of it outside the table fails as section 14 says, with no
  event. So a region that stays loaded and one that reloads from its records come to the
  same set for the same residents. This reader is the narrower of the two in what it
  sees, not in what it reads: it learns of a value from the structural log, so a region
  resource, and a field written in place, widen a reload's set and not the live one
  ("Not in this crate yet"). A test that compares a reloaded region's table with one
  that stayed loaded, as criterion 4's control does, keeps both out of what it names
  beyond the baseline's set.
- A spawn, or a gained component, that names such an asset is the tick-stamped asset
  failure of section 14: one `AssetFailureEvent` for each ID, ascending, stamped with the
  sync point's tick, its failure `{ id, version: None, kind: NotFound }`, taken with the
  frame's own through `take_asset_failures`. An entity that moved in is none: its assets
  were in the table of the region it left. The entity stays where it is either way; a
  read of the asset through the region's table fails until a table that names it enters
  through `TickInput::assets`, which is the driver's answer.
- A world that is not `Server` reports no resident assets: its regions carry the tables
  its server's regions have. The stamped failure reaches a client as any asset failure
  does, through `TickInput::failures` at the tick the server stamped (`net`, milestone 4).
- What the hash sees of streaming is what `Simulation::hash` already covers: which regions
  are loaded and, for each, its mode, seed, asset table and rows. So the tick at which a
  bundle, a table or an unload entered is in the hash, and each enters as recorded input:
  a `TickInput`, which a journal holds. What it never sees: a `RegionRequest`, an urgency,
  a priority, a `ResidentAssets`, a `StreamingTarget` or an anchor, and the order in which
  the entries of one frame were produced, since `TickInput::{loaded, assets, unloaded}` are
  keyed by `RegionId` and applied ascending. Two sessions given equal frames are equal at
  every tick whatever each one's driver did between frames; what makes the frames equal
  when IO completes in another order is the driver's rule (`crates/app/README.md`,
  "Streaming").

**Saves and loads** (architecture sections 15.2 and 15.3)

- `save_point` runs the save pass, whose one system `sim::save_copy` forks one child per
  loaded region over `World::export_region` and collects the results in ascending
  `RegionId` order into `SavePoint { tick, next_net_id, regions }`; the simulation comes
  back unchanged with it, the tick does not advance. It is the same export an unload makes.
  World resources are not in it ("The world hash" below says why), and neither is session
  state: a save carries no players, held joins or requests, so on a load every player
  joins again. On a world that is not `Server` the run resolves at once to `Unsupported`
  with the simulation inside: a client never exports, and single-player runs a `Server`
  world in-process with a local client. An export that fails (a row without a bound
  `NetId`, which only a direct `world_mut()` spawn can leave on a server) fails the run with
  that error and the simulation inside, unchanged, since an export reads and writes
  nothing. An unload that cannot export keeps the region loaded and logs the error rather
  than lose its state.
- The binds of a save (architecture section 7; D142). A save writes an owner as
  its `NetId`, the one reference it does not write as stored, and `World::load_region`
  stores the origin key that `NetId` names in the world it loads into: the key of the
  document's own row, or what the world's binds say. So a region loads to the bytes its
  export read only in a world that already holds the bind of every owner its rows name;
  and a `Server` world also reads its binds at a direct write of `OwnedBy`, where an owner
  that is a predicted origin with no bind is refused (D141).
  A world that starts from a save therefore starts with the save's binds,
  `SimulationBuilder::binds`: one for every entity with a predicted origin in any saved
  region, loaded at the save point or kept unloaded, which `lactose-persist` reads from
  the regions' records (`Loader::binds`: each such entity's record carries its
  `PredictedOrigin`), bound at `build` in ascending prediction-key order before anything
  is inserted. That is every bind the saving world held. Between steps, with no
  unjournaled edit since the last, a `Server` world holds a bind for exactly the entities
  with a predicted origin that reside in a loaded region or in the kept state of one that
  is not loaded (an unload's export, or a section of the save the world started from): it
  starts with the save's binds, binds at command apply and at a load, an unload keeps the
  binds of what it exports, and step 5 of `step` drops the bind of what was despawned. So
  a fresh process, an in-place reload and the world that was never saved store the same
  owners and refuse the same writes, whichever regions each has loaded: under `Directed`,
  where the first frame loads every saved region, and under `Anchored`, where a resume
  loads the pinned regions and the rest stay in `app`'s store until a player comes near.
  Two cases fall outside it. An entity despawned through `world_mut()` between steps, an
  unjournaled edit, keeps its bind until the next step ends. And an entity that leaves
  the world without a despawn keeps its bind for good, since an unload is not a death:
  one that a region replaced in one frame under `Directed` (unloaded and loaded again by
  one frame) held and the replacing bundle lacks, or one of an export its driver
  discards. A process started from a later save has no such bind, so a row that still
  names such an entity as its owner loads there under the `Net` key. No shipped path does
  either: the in-place reload of architecture section 15.5 replaces a region with its own
  state, a server under `Anchored` loads from its store and from cooked state alone, and
  `app` keeps every export (`docs/verification.md`). Every kind takes binds the same way,
  and only a server needs them: a client's worlds learn theirs from the stream and from
  the rows of each region document, export nothing and are never saved or replayed, and a
  prediction world keeps its bind table across a restore.
- A load is
  `SimulationBuilder::tick(saved.tick).next_net_id(saved.next_net_id).binds(binds)`, with
  the binds of the bullet above, and then,
  for each saved region, a `RegionBundle` in a frame, under `Directed` or when the policy
  wants it. A cooked region's persistent region resources come from the caller in
  `RegionBundle::resources`: empty until the bundle format carries them
  (`docs/verification.md`, the seed-and-resources-beside-the-overlay item). The ECS stamps
  loaded rows at the current point and logs them as spawned; no epoch starts. Change
  consumers see a loaded region as new rows.

**The world hash** (architecture section 8.3)

The hash covers every persistent and transient column of the region and every persistent
and transient region resource, and the region's seed, mode and asset table; derived columns
and resources are excluded, and so is everything outside the region (world resources, the
structural log, change stamps, the entity table). World resources are therefore neither
hashed nor saved: simulation state that is hashed or saved is a component or a region
resource, world-global persistent state a resource of a pinned region, and a world
resource is configuration or session state. `build` enforces it by refusing, with
`InvalidData`, any world resource present after the setup functions whose policy is not
`derived`, probing every resource type the `TypeTable` registered; the check runs at build
and covers the types the table knows, so a resource of an unregistered type, or one
inserted after build by a hook or an exclusive system, is the inserting crate's bug. The
6.1 example's `Gravity` and `TotalMass` are therefore `derived`.

A world resource holds no entity reference either (D142). The ECS keeps the
references of rows and of region resources as origin keys: it rewrites a stored `Net` key
at the bind that makes it an alias and again at a restore, for a bind made since the
snapshot. It cannot do that for a world resource, which it stores as the typed value and
hands out by `&mut` (`World::resource_mut`, `ResMut`), so a bind and a restore leave a
world resource as its writer left it: one that held a `Net` key bound later would keep
it where every row holds the origin key, and a restore would put back whatever the
snapshot held. No engine resource holds a reference, and none may. The refusal is the
ECS's and not this crate's, so that it covers every insert: `World::insert_resource` does
not build for a type whose layout holds an `EntityRef` at any depth
(`crates/ecs/README.md`, "Snapshots and bulk copy"), whether or not the type is
registered and whether a setup function, a hook or an exclusive system inserts it.
`build` therefore checks nothing for it. A reflected type handed to
`World::insert_service` instead is a service, which that assertion does not see and
whose keys are its owner's to keep. State that names an entity is a component, or a
region resource, of a pinned region when it belongs to none.

The hash is a pure function of that state: identical under every chunk layout, worker
count, archetype history and registration order, on x86-64 and aarch64. The encoding, bit
for bit:

- *Key bytes*: a row's origin key as the sixteen memory bytes of `EntityRef::new(key)`
  (tag `u32` little-endian, 1 `Net` or 2 `Predicted`, then three `u32` words); a region
  resource uses the sixteen zero bytes of `EntityRef::NONE`. A placeholder never reaches
  storage.
- *Leaf bytes*: `Reflect::visit` under the hashing visitor appends, to the stream of the
  top-level field ID each leaf is reported under: `bytes` verbatim (integers, `bool`, enums
  and the identity newtypes are little-endian memory bytes on every supported target); a
  `scalar` as its `canonical_bits()` as a `u64` little-endian, so every NaN is one value and
  negative zero keeps its sign; an `entity_ref` as its sixteen bytes; an `asset_ref` as its
  `asset_id()` as a `u64` little-endian. A raw `f32` or `f64` never appears: registration
  refuses it. A NaN in a persistent type's scalar is a defect of the build that wrote it
  (architecture section 8.2): a debug build asserts on one here, naming the field (D142),
  and a release build hashes it as the one NaN; a transient or derived type's NaN is hashed
  without an assertion. The streams are built in a scratch buffer the hasher is handed, so a row
  allocates nothing.
- *Field hash*: `xxh64` with the field ID as the seed over that field's stream, for every
  top-level field with an ID in declaration order, its stream possibly empty.
- *Row hash*: `xxh64` with the component key as the seed over the key bytes, then every
  field's ID as a `u16` little-endian and its field hash as a `u64` little-endian. A type
  with no field with an ID hashes its key bytes alone, so its presence counts.
- *Column sum*: the wrapping sum of the row hashes of every row of the region that has the
  component, with the row count. Addition is the order-independent combiner: no sort.
- *Resource hash*: the row hash of the resource's value under the `NONE` key bytes.
- *Region hash*: `xxh64` with the region ID as the seed over: the seed as a `u64`; the mode
  as a `u8` (0 `Simulated`, 1 `Replicated`, 2 `Frozen`); the asset table as a `u8` presence
  flag, then if present its entry count as a `u32` and each `(AssetId, AssetVersion)` as
  two `u64`s in ascending ID order; then every hashed component some row of the region has,
  in ascending component key order, as its key, its row count as a `u32` and its column
  sum; then every hashed resource of the region in ascending key order, as its key and its
  resource hash. Everything little-endian. A component no row has is absent, so the hash
  does not depend on which other types are registered.
- *Simulation hash* (`Simulation::hash`): `xxh64` with seed zero over the current tick as
  a `u32` and, for every loaded region in ascending ID order, its ID and its region hash as
  `u64`s. A world with no region hashes the tick alone. This is what a SOUR test records.
- Transient columns hash whatever the tick left in them; they are zeroed at the next input
  sync point. Their presence is part of the archetype and so of the hash, as the ECS
  README says of exports.
- `TypeTable::register::<T>` builds a hasher for a persistent or transient `T` by
  monomorphising `T::visit` under the visitor, and none for a derived `T`. It refuses,
  with `Unsupported`, a hashed `T` whose layout holds `FieldKind::Float` anywhere, or a
  `FieldKind::Scalar` field whose type tag is not `lactose_math::Scalar`'s `Field::NAME`;
  the visitor's `scalar<S>` additionally asserts that `S` is `lactose_math::Scalar` by
  `TypeId`, which a wrong tag cannot pass. The hasher trusts that one scalar type and no
  other (`lactose_reflect::ScalarField`).
- `RegionDigest` holds every hashed row and resource by (origin key, component key) with
  its field hashes in field order, an empty list standing for a row whose type has no
  field with an ID, and the seed, mode and asset table; `RegionDigest::hash` recomputes the
  region hash from them and equals `world_hash` of the same state, so a digest explains the
  hash it stands for. `diff` yields every row present on one side only (`field: None`) and
  every field whose hash differs or exists on one side only, ascending; `encode` is one
  canonical byte encoding and `decode` accepts exactly it, so a digest can cross machines.
- `world_hash` fails with `NotFound` for a region that is not loaded, and with
  `Unsupported` for a hashed column of a type the hashers do not cover, which cannot happen
  in a world built by the `TypeTable` they came from.

**SOUR** (architecture section 8.3; `tools/xtask/src/harness/protocol.rs`)

- `harness::layout_mode(capacity, seed)` is the layout mode: `permute_rows` and
  `split_batches` on, drawn from the seed, and the chunk iteration order chosen by the
  capacity so that the matrix covers both orders whatever seeds the runner hands out
  (today one fixed seed per variant): `ChunkOrder::Reversed` for `ChunkCapacity::Rows(7)`
  and `Bytes`, `ChunkOrder::Shuffled` by the seed for every other `Rows(n)`, so `Rows(1)`
  and `Rows(64)`. `Rows(n)` sets `chunk_rows`, `Bytes(16384)` is the production capacity
  under the same perturbations, `Production` is `LayoutConfig::default()` whatever the
  seed, since the runner's production variant means the builder's defaults. Any other byte
  capacity is `Unsupported`, since the ECS has one slab size: a test under a capacity the
  storage cannot apply fails rather than running something else. Chaos mode is the
  executor builder's `ChaosConfig` with `shuffle_steals`, `inject_yields`, `force_split`
  and `record` on and the seed; that type is `lactose-task`'s, so the test's glue builds
  it.
- `harness::layout_mode_of(layout)` inverts `layout_mode`: `(Production, 0)` for the
  default, `(capacity, seed)` when the layout equals `layout_mode(capacity, seed)` in every
  field, and `InvalidData` for any other layout, such as a layout-mode configuration with
  a perturbation dropped. A test reports its world's layout through it, so a world that
  keeps the capacity and seed but not the perturbations fails before it records, and the
  runner fails the run.
- `harness::run_recorded` steps once per frame, records `(tick, Simulation::hash())` after
  every step, runs no pass (a `Server` world's presentation events are drained by the step
  itself), and hands the simulation back; it uses `Executor::block_on`, so it is called
  from the test's main thread.
- The glue between the runner's `Session` and this crate is `tests/sour_glue.rs`, compiled
  against the real protocol module and the real executor builder. Until the protocol
  module moves into a foundation crate outside the boundary, a test crate includes it with
  `#[path = "../../../tools/xtask/src/harness/protocol.rs"] mod protocol;` (its unit tests
  come along and run there too) and lists `lactose-task` under `[dev-dependencies]`, which
  the boundary allowlist permits; once it moves, the glue lives in one test-support crate
  outside the boundary, `lactose-harness`, that every simulation test crate dev-depends on,
  so the `#[expect]`s below live in one place. The `applied` line reports the worker count
  from `Executor::frame_worker_count`, the layout from `World::layout` through
  `layout_mode_of` (`Rows(n)` as `rows:n:seed`, `Bytes(16384)` as `bytes:16384:seed`,
  `Production` as `production`), and the chaos seed from `Executor::chaos_config`, so all
  three are what the builders report rather than what the session asked for. A test with
  several worlds writes one `applied` line per world whose hash it records; the runner
  holds every one to the launched configuration. `tests/glue` is the glue
  as the recording tests (`sour.rs`, `cost.rs`) use it.
- Every simulation test records this way, in this crate and in every other package that
  has one; each such package is listed under `[harness]` in `tools/xtask/ci-policy.toml`,
  which `cargo xtask boundary` holds to the packages that include the protocol module. The
  assembly's recorded run is `lactose-app`'s `tests/headless.rs`; `lactose-app-headless`
  is a feature root of section 8.3 and has no tests.
- The boundary lint file bans, on the re-exported `Executor`, what a boundary crate must
  not do with it: `frame_worker_count` and `slot_count` (worker identity), `spawn`,
  `run_graph` and `platform` (arbitrary work and threads), `sleep_until` (a clock),
  `execution_log` (scheduling history) and `chaos_config` (scheduling configuration). What
  a boundary crate can do with it is run a
  schedule, block on a future, and build or shut down an executor. The glue and the
  timer-root sketch opt out item by item with `#[expect]`, since they are `app`'s and the
  test's code, outside the step. The physics backend's solver pool, which section 16 sizes
  by the worker count, is built by `app` outside the boundary and handed to the backend
  through a setup function.

**Readiness** (architecture section 14; D201; applied from lane `hold` on)

- `TickInput::readiness` maps a player and a region to `ReadinessChange::Ready` or
  `Withdrawn`. It is a field of its own and not a `SessionEvent`: `sessions` holds one
  event a player a tick, a client acknowledges several regions in one tick, and an
  acknowledgement in that map could displace the same player's `Leave`.
- It is applied in step 3 of the sync point, after the frame's sessions, in ascending
  `(PlayerId, RegionId)` order, on a `Server` world. On any other kind the entries are
  dropped and logged at target `curd`, as sessions are.
- The world keeps a record a player: the set of regions the player's client has
  acknowledged. An entry for a player with no record makes one, empty, before it is
  applied; `Ready` adds its region to the set and `Withdrawn` removes it. So a
  `Withdrawn` for a player with no record leaves an empty record, which is how a server
  marks a player as held from its first tick: it puts one beside the player's `Join`.
- A `Leave` removes the player's record, whether or not it found a row. The sessions are
  applied first, so a frame's entries for a player whose `Leave` is in the same frame find
  no join and are dropped.
- An entry for a player with no applied join, no held join and no record is dropped and
  logged, and makes no record. A player has an applied join while a row carries
  `ClaimedBy` for it and `StreamingAnchor`. A record outlives a `Join` that replaces a held
  one, and it outlives the player's row: a game that despawns a character and spawns it
  again leaves the record, and an entry that arrives in between is applied to it, so a
  `Ready` sent once in that gap is not lost. Only a `Leave` removes a record.
- An entry may name any region, loaded or not, in the atlas or not: the record is a set
  of identifiers and is checked against nothing.
- `PlayerReadiness::admits(player, region)` is `true` for a player with no record and for a
  region in the player's record, and `false` otherwise.
- **Which worlds hold.** A world holds a player at a border only once a frame's readiness
  has named that player. A world whose frames carry none (the headless binary, every test
  recorded before the field, a prediction world, a replicated world) has no record and
  holds nobody, so the field moves no recorded stream. There is no switch on the builder
  and no field in a journal's header: a replay holds exactly the players its frames name.
- The record is the service `PlayerReadiness`, inserted empty by the builder in every world
  and read by a system as `Res<PlayerReadiness>`. It is session state, like a claim: not saved,
  not hashed, not replicated, in no prediction snapshot. What it decides is hashed, so it
  enters only through the frame, is journaled with it, and a checkpoint records it
  (`SessionState::readiness`).
- This crate holds no character. The hold itself is the game's mover's (`game-sim`,
  lanes `net-scene` and `hold`): it stops a claimed character at the border of a region
  that is not loaded or that `admits` refuses, by a test of the region under the position
  a step would reach, so a character already past a border is not moved back.

**Journal replay** (architecture section 15.5; D201)

A journal is a debug and replay tool and not the save system. `journal::Journal` is a
`JournalHeader`, a `Checkpoint` and one `JournalFrame` a tick after it, in memory; on disk
it is numbered segment files. This crate holds the shapes, the bytes and the reader's
rules, with no file access; `lactose-app` holds the writer, the reader's files and the
replay driver (`crates/app/README.md`, "The session").

*The header.* What the world was built with decides hashed state and is in no frame, so
the header records it: the session's identity, the boundary build ID, which game of that
build recorded, the content hash of the cooked region layout, the region policy, the pinned
set, gravity as canonical bits and the region collision budget. A replay driver builds from
the header alone and refuses a journal it cannot honour. A journal is of an `Anchored`
`Server` world. The header records no tick rate, which is a constant of the build, and no
solver period, since no solver rebuilds at one.

*The game* is `JournalHeader::game`, the xxh64, seed zero, of the UTF-8 bytes of
`lactose_app::Game::name`. The build ID does not cover a binary's own crate, where its
`Game` values are written, and one binary may hold two games whose registries are equal and
whose session appliers are not. A replay is handed a `Game` and refuses a journal whose
`game` is not that game's, before any step, so that such a replay is a refusal and not a
hash that differs at the first join.

*The session's identity* is `SessionId`, 128 bits the recorder's caller gives. Every
segment carries it, at a place that is the same in every format version. It tells this
session's segments from those another session left in the directory and means nothing
else. It need not differ between two runs into one directory: a recorded run gives a
constant.

*The chain.* Every segment from one on carries `previous`, the checksum of the segment
before it as that segment was written. A reader follows the chain, so the segments it
takes are one run's: a segment that another run left under the same identity does not
name the segment before it, and the journal ends there. Segment zero's own checksum would
not do in its place: two runs from one start with one identity write segment zero to the
same bytes, and their later segments would join wherever the first ticks fit, which they
always do, a segment's ticks being a function of its number. Two runs whose segments are
equal byte for byte up to some number are one journal up to it, which is what they are.
So the chain does not tell a run from an earlier run it repeats byte for byte, which a
recorded run under a constant identity is meant to do. Where the later run died after
segment 3, the earlier run's segments from 4 on follow in the chain, and the reader takes
them and answers `Stopped`. Every frame it returns is true of both runs. What `Stopped`
does not prove is that the last run into the directory stopped: a directory that held no
file of an earlier run proves that, and nothing in the bytes can
(`crates/app/README.md`, "The session", *The files it finds*).

*The checkpoint* is the state the frames start from, in a form that travels:

- `tick` and `next_net_id`, as a save point holds them.
- `binds`, the server's bind table at the tick (D142): the bind of every entity with a
  predicted origin, in the loaded regions and in the regions unloaded then, read from the
  records of the server's save point as a save's are read ("Saves and loads"). The driver
  builds its simulation with them through `SimulationBuilder::binds`, so that a row whose
  owner resided in an unloaded region loads to the bytes the recorded world held.
- `regions`, every loaded region as the `JournalLoad` that rebuilds it: the seed, the mode
  in force, the baseline's content hash, the overlay of its rows against that baseline,
  its region resources and the asset table in force. The recorder makes each as a save
  makes a region's record. The driver does not hand them to the lifecycle, whose load
  under `Anchored` forces `Frozen`: before its first step it creates each region through
  `Simulation::world_mut` with the seed and the mode recorded, loads the baseline with the
  overlay, and inserts the resources and the table, as `restored` of `tests/persist.rs`
  does. That is the one edit through `world_mut` a replay makes, and it is in the journal.
- `session`, the `SessionState`: every `ClaimedBy`, `StreamingAnchor` and
  `StreamingTarget` row by its key, the readiness record, the held joins and the
  requested regions. `Simulation::session_state` takes it between runs and changes
  nothing. `Simulation::restore_session` restores it once, after the regions are loaded
  and before the first step: it fails with `NotFound`, having written nothing, if a row
  it names is not in the world, and with `Unsupported` on a world that is not `Server`;
  state that contradicts the world otherwise (a requested region that is loaded, a held
  join outside the atlas) is not checked. Every row is recorded, not one a player: a row
  that inherited its claim, a second anchor and a target all decide what the policy loads.
- `services`, a map from `journal::service_key(name)`, the xxh64 of a service's declared
  name, to the bytes `app` took from that service at the tick. This crate does not read
  them and they are not hashed state. The driver hands each back to its service after the
  regions load and before the first step, and refuses a key no service of its build
  answers to. The physics snapshot is the one entry of milestone 4: the solver holds
  state the rows do not carry, and a replay without it hashes equal only until the first
  contact.

A journal of a session's start has `Checkpoint::start`: no region, no bind, no service
bytes, an empty session state. It replays with no checkpoint to restore, and it is the
journal the server binary writes.

*What a checkpoint promises.* A replay from a checkpoint that is not a session's start
hashes equal at every tick when every service that holds state beside the rows is in
`services` and restores to step as the recorded world did, with three exceptions. A journal
of a session's start has none of them, since it restores nothing.

- *A joint.* The physics solver does not restore to step alike while a joint exists: a
  world restored on the tick after a jointed body is frozen steps apart from the live one
  in the last bits (`docs/verification.md`, "A world restored on the tick after a jointed
  body is frozen"). So a recorder refuses, with `Unsupported`, a checkpoint that is not a
  session's start of a world that holds a `physics::joint` row, and a journal of such a
  world starts at the session's start. Nothing that ships makes a joint row. The lane that
  brings the first joint to a world that is restored settles that row and lifts the
  refusal.
- *Change stamps.* They are not in a checkpoint. A load stamps every row it places at the
  current tick, so on the first replayed tick a system that reads `Changed<T>` or
  `Added<T>` sees every row of every restored region, where the recorded world saw the rows
  that tick changed. A server system that reads either and writes hashed state replays
  apart from such a checkpoint. No system that ships does; the lane that writes the first
  says so here and records the stamps or refuses the checkpoint.
- *`derived` state outside `SessionState`.* It is not restored. The engine's is rebuilt by
  the systems that own it before anything reads it. A game's `derived` component or
  resource that is not rebuilt from persistent state within the first replayed tick
  replays apart.

*A frame* is `JournalFrame::record(tick, &input)`: `TickInput` field for field in its
application order, with tables as `VersionTable`s and bundles as `JournalLoad`s
(`JournalLoad::record`). The recorder then writes `hash`, the world hash after the tick.
A replay compares every hash a journal holds.

*Segments.* Segment *n* is the file `journal::segment_name(n)`: ten decimal digits, then
`.journal`. Each is written whole and once.

- Segment zero holds the header and the checkpoint and no frame.
- Segment *n* from one on holds the frames of ticks `checkpoint.tick + (n - 1) * 60 + 1`
  to `checkpoint.tick + n * 60`: `SEGMENT_TICKS` is sixty, one second. A segment's ticks
  are a function of its number.
- Only the segment that ends a journal cleanly holds fewer than sixty frames, none
  included, and it is marked last.
- Every segment from one on names the checksum of the segment before it (*The chain*), so
  a journal's segments are encoded one after another, in number order.
- A segment is at most `MAX_SEGMENT_BYTES`, 256 MiB. Sixty ticks whose region loads carry
  more are a write that failed.

*The byte form.* Every integer is little-endian. A count is a `u32` and is checked against
the bytes that remain before anything is allocated for it. Every map and set is written
in ascending key order, and a reader refuses one that is not strictly ascending.

| Bytes | Field | Bound |
|---|---|---|
| 0..4 | magic, `LJRN` | exact |
| 4..8 | format version, `u32` | `FORMAT_VERSION`, 1 |
| 8..24 | session identity | any |
| 24..28 | segment number, `u32` | the number its name gives |
| 28..32 | flags, `u32`: bit 0 is "last" | other bits zero; never set in segment zero |
| 32..36 | first tick, `u32`: the checkpoint's tick in segment zero, the first frame's tick after | the tick the number calls for |
| 36..40 | frame count, `u32` | zero in segment zero; from segment one on at most 60, and under 60 only when last |
| 40..48 | `previous`, `u64`: the checksum of the segment before | zero in segment zero; bytes 56..64 of segment *n* - 1 in segment *n* |
| 48..56 | body length, `u64` | the bytes that follow, at most `MAX_SEGMENT_BYTES - 64` |
| 56..64 | checksum: xxh64, seed zero, of bytes 0..56 and then the body | exact |

The prelude is `PRELUDE_BYTES`, 64. The magic, the format version and the session identity
keep their place in every format version, so a reader tells another session's segment
whatever version wrote it. `journal::segment_checksum` reads bytes 56..64 of a segment an
encoder returned, for the next segment's `previous`.

Three rules hold of every body, so that one value has one byte form. An option is one
byte, 0 for none and 1 for some, and the value follows only a 1. A flag is one byte, 0 or
1. A reader refuses any other byte in either place, the hash's, the time scale's, a
table's and `substituted`'s among them. And a table's entries ascend by asset ID with none
of them `AssetId::NONE`: a `VersionTable` drops that entry when it is set, so no encoder
is handed one, and a reader that took it would read two byte strings as one table, so it
refuses the entry.

The body of segment zero, in order:

| Field | Form |
|---|---|
| build ID | `u64` |
| game | `u64` |
| layout hash | `u64` |
| policy | three `u32`: activation, streaming and release radius |
| pinned | count, then each `RegionId` as `u64` |
| gravity | three `u64`, the canonical bits of `x`, `y`, `z`; an encoder and a reader refuse bits that are not canonical, those `Scalar::from_canonical_bits` then `to_canonical_bits` does not give back |
| region collision budget | `u64` |
| checkpoint tick | `u32`, equal to the prelude's first tick |
| `next_net_id` | `u64`, not zero |
| binds | count, then each: player `u32`, input tick `u32`, ordinal `u32`, `NetId` `u64` |
| regions | count, then each: `RegionId` `u64` and a load (below) |
| claims | count, then each: a key (below) and the player `u32` |
| anchors | count, then each: a key and the priority `u32` |
| targets | count, then each: a key, the wanted `RegionId` `u64` and the priority `u32` |
| readiness | count, then each: player `u32`, a count, then each `RegionId` `u64` |
| held joins | count, then each: player `u32` and `RegionId` `u64` |
| requested | count, then each `RegionId` `u64` |
| services | count, then each: key `u64`, length `u64`, the bytes |

A key is one byte, 0 for `Net` then the `NetId` as `u64`, or 1 for `Predicted` then
player, input tick and ordinal as `u32`. A `Placeholder` never resides in a world and is
refused by the encoder and by the reader.

A load is: seed `u64`; mode, one byte, 0 for `Simulated`, 1 for `Frozen`, 2 for
`Replicated`; baseline hash `u64`; overlay length `u64`, zero for none, then
`Overlay::encode`'s bytes; resources, a count, then each as key `u64`, length `u32` of at
most `lactose_bundle::MAX_COMPONENT_BYTES`, and the bytes; transient resources, a count,
then each key `u64` in the order the bundle held them; the table, an option of a count
and each asset as ID `u64` and version `u64`.

The body of a later segment is its frames, each in order: tick `u32`; hash, an option of a
`u64`; time scale, an option of a `u32`; failures, a count, then each as
`AssetFailure::to_bytes`, in frame order; unloaded, a count and each `RegionId`; loaded, a
count, then each `RegionId` and a load; assets, a count, then each `RegionId` and a table;
modes, a count, then each `RegionId` and one byte; sessions, a count, then each player
`u32` and one byte, 0 for `Join` then its `RegionId`, 1 for `Leave`; readiness, a count,
then each player `u32`, `RegionId` `u64` and one byte, 0 for `Withdrawn`, 1 for `Ready`;
inputs, a count, then each player `u32`, input tick `u32`, a flag for `substituted`,
length `u32` of at most `MAX_COMPONENT_BYTES`, and the sample's bytes.

*Reading.* `JournalReader` takes segments in number order from zero and has no file
access: `wants` names a number, `give` takes that file's bytes or `None` for no file,
`finish` returns the journal and its `JournalEnd`.

- A journal **ends** before the first number from one on with no file (`Missing`), before
  the first segment that is not its own (`Foreign`), and at the segment marked last
  (`Stopped`). Each is a journal a replay runs, to its last frame. What lies past a gap or
  a foreign segment is not read. A journal is **refused**, as an error and with no
  journal, where there is no segment zero (`NotFound`) and where a segment's bytes are
  refused.
- **One order of checks.** The bytes of a segment are judged by the checks below, in this
  order, and the first that applies is the answer.
  1. Longer than `MAX_SEGMENT_BYTES`: refused, `ResourceExhausted`, whoever wrote it.
  2. Shorter than the prelude, or not begun with the magic: refused, `InvalidData`.
  3. A format version that is not `FORMAT_VERSION`. Its checksum cannot be checked, so the
     identity alone decides: segment zero, or a later segment with segment zero's
     identity, is refused (`VersionMismatch`); a later segment with another identity ends
     the journal (`Foreign`).
  4. A body length that is not the bytes after the prelude, or a checksum that does not
     hold: refused, `InvalidData`. This is a damaged segment. It refuses whichever run
     wrote it, since no field of it can be believed, its identity included.
  5. From segment one on, an identity that is not segment zero's: ends the journal
     (`Foreign`).
  6. From segment one on, a `previous` that is not the checksum of the segment read before
     it: ends the journal (`Foreign`). The segment is whole, and another run wrote it.
  7. Anything else that does not hold: a number that is not its name's, a `previous` in
     segment zero that is not zero, a first tick that is not the one its number calls
     for, a flag with no meaning, an option's or a flag's byte that is neither 0 nor 1,
     gravity bits that are not canonical, a table entry for `AssetId::NONE`, a field
     outside its bound, a map or set out of order, bytes left over, a frame or the
     flag for the last in segment zero, and from segment one on frames that do not
     ascend by one, more than sixty frames, fewer in a segment not marked last:
     refused, `InvalidData`.
  8. Marked last: ends the journal (`Stopped`).
- **What the order costs.** A damaged segment refuses the journal and is never taken as
  its end, so a replay cannot pass on a recording that damage cut short. A whole segment
  of another session, or of another run of this one, ends it instead, since a second run
  into one directory leaves the first run's higher numbers there. The price: a damaged or
  over-long file that an earlier run left at the number where this journal ends refuses a
  journal that is good, and so does a leftover of the same identity in another format
  version. The remedy is a directory with no file of an earlier run
  (`crates/app/README.md`, "The session", *The files it finds*).

- **What it costs to be wrong.** No bytes make the reader panic. For a segment of *n* bytes
  it asks the allocator for at most `READ_FACTOR` (16) times *n* in all, what it gives
  back among them, beside the journal's list of frames, which doubles as it grows. The
  copy the checksum is taken of is one *n* of it; the dearest records are maps of the
  smallest entries, at 11 times their bytes. So the longest segment there may be, which
  only a recorder that loaded 256 MiB in a second writes, is read in at most 4 GiB.

A journal replays on the build that wrote it: the checkpoint records no schema, the
header's build ID is the guard, and the byte form reserves nothing for a later version.
`tests/persist.rs` replays journals from checkpoints across a run, through their bytes,
with a small driver of its own.

## Not in this crate yet

- The overload ladder itself: `app` climbs it on `TickBudget::behind` and turns
  `RegionPolicy::activation_radius`; decimation by tick parity is an ECS attribute flag
  when first needed (`docs/verification.md`); join refusal is `net`'s.
- A teleport or respawn as one operation: it stays two-phase in the game (D175). What
  `sim` gives it is `StreamingTarget`, the request for a region ahead of any anchor
  ("Streaming" above); a move commanded before the region is loaded is dropped and logged
  by the ECS (D117).
- A resident asset named by a field written in place, or by a persistent region
  resource: `take_resident_assets` reads the structural log, and neither a write to an
  `AssetRef` field of a component an entity already has nor a write to a resource leaves
  an entry there. A save writes both, so the set of a region that reloads names the
  asset and the live region's table does not. Until a game needs it, a system that
  changes which asset an entity names does so by `Commands::insert` of the whole
  component, which the log sees as `Added`, or names an asset of the region's spawnable
  set; and a region resource names only assets of that set. Reading the change ticks of
  every column and every resource that holds an `AssetRef`, at every sync point, is what
  it would cost.
- Section 14's hold of a player at a region boundary until the client acknowledges
  readiness: the field, the record and their rules are here ("Readiness"); the sync
  point's application is lane `hold`'s, and the hold itself is the game's mover's.
- A fold of `physics-api::snapshot` bytes into the world hash: not built, by decision. A
  recording test records `PhysicsSnapshot::hash` beside this crate's hash (architecture
  section 8.3, D145).
- The journal's writer, the reader's files and the replay driver: `lactose-app`'s. The
  digest tool that compares two digests across machines is not built.
- A streaming budget: the driver's, outside the boundary (`crates/app/README.md`,
  "Streaming"). The lifecycle requests every region the policy wants and never holds one
  back; `StreamingAnchor::priority` and `RegionLifecycle::urgency` are what the driver
  orders by.

## Proof for D201

| Test | What it holds | File |
|---|---|---|
| `a_journal_with_every_record_has_these_bytes` | Two segments written out by hand from "The byte form", every record of it in them once: the encoders write them and both readers read them | `journal.rs` |
| `every_directory_of_these_segments_ends_or_is_refused_as_the_text_says` | The eight checks and their order: every directory of up to four files drawn from good, foreign, unchained, damaged, short, other-version and missing segments, read alike by `JournalReader` and by a second reader written from this file (`tests/segments`) | `journal.rs` |
| `a_journal_ends_before_a_gap_or_a_foreign_segment_and_is_refused_at_a_damaged_one` | Every frame before a missing segment, another session's and one whose chain names another; a refusal for a segment cut short and for a change of any one byte | `journal.rs` |
| `a_whole_segment_that_breaks_a_rule_is_refused` | The seventh check, a clause at a time | `journal.rs` |
| `an_encoder_refuses_what_no_reader_would_take`, `a_segment_over_the_bound_is_refused_on_both_sides` | The encoders' refusals, and the bound at its last byte | `journal.rs` |
| `no_first_segment_breaks_the_reader`, `no_later_segment_breaks_the_reader`, `the_dearest_segments_stay_under_the_cap` | 100,000 changed segments of each kind from a seed, after `hostile_corpus.txt`: no panic, no more memory than `READ_FACTOR` says, the second reader's answer, and what is read encodes to the bytes it was read from | `hostile.rs` |
| `a_checkpoint_with_a_target_claims_and_readiness_live_replays_equal` | A checkpoint in mid-session replays, through its bytes, every hash and every lifecycle output of sixty ticks; without its readiness, claims, targets or anchors it does not. Records under SOUR | `persist.rs` |
| `session_state_that_names_no_row_restores_nothing` | `restore_session` is all or nothing, and `Unsupported` off a server | `persist.rs` |
| `a_leave_cancels_a_held_join`, `a_leave_under_a_held_second_join_leaves_no_claimed_row` | The `Leave` rule | `sync_point.rs` |

`LACTOSE_HOSTILE_SEGMENTS` gives the harness of `hostile.rs` another number of segments
and `LACTOSE_HOSTILE_SEED` others than those every run has.

## Proof for D175

Each row is a test, by its name, and the sentence it holds. Each runs, with no `#[ignore]`;
none records under SOUR, since what they hold is session state the hash never sees.
The recorded proof of streaming is `lactose-app`'s (`crates/app/README.md`, "Streaming").

| Test | What it holds | File | Runs from |
|---|---|---|---|
| `a_higher_priority_outranks_any_distance_and_the_nearer_wins_a_tie` | `RegionUrgency`'s order, and `PINNED` at or above every other value | `src/stream.rs` | today |
| `an_atlas_reads_a_cooked_layout` | `from_layout` gives the atlas `insert` would, for entries given out of order and for no entry | `tests/stream.rs` | `cook-region` |
| `a_streaming_target_loads_its_region_frozen_ahead_of_any_anchor` | Row 84: a target on a marker row of a pinned region requests its region's streaming ring once, the ring loads `Frozen` and stays loaded with no anchor, unloads once the target is removed, and a target the atlas lacks wants nothing | `tests/stream.rs` | today |
| `a_requested_region_reports_its_best_source` | `urgency` for a pinned region, a held join, a region at distance one and one not requested; a target's higher priority beats a nearer anchor; two runs that differ only in priority have equal hashes and equal modes at every tick | `tests/stream.rs` | today |
| `a_resident_that_names_an_asset_beyond_the_table_is_reported` | Row 66's live half: a spawn naming an asset its region's table lacks is one `ResidentAssets` entry and one failure stamped with the sync point's tick; a resident that moved in is in the entry and is no failure; `NONE`, an asset the table names and an asset only a transient component names are left out; nothing is reported twice, and nothing once a table names it | `tests/stream.rs` | today |

## Proof for D142

Each row is a test, by its name, and the sentence it holds. The first two are the
whole-project review's probe D1 and its control at this crate's level; `lactose-persist`
runs them through a container's bytes and `lactose-app` under `Anchored`. A test that
records under SOUR is added to `[harness] tests` in `tools/xtask/ci-policy.toml` in the
commit that adds it.

| Test | What it holds | File |
|---|---|---|
| `a_row_owned_from_an_unloaded_region_reloads_to_the_same_owner` | Two regions under `Directed`; an entity with a predicted origin in the second, bound; a cooked row of the first given to it; a save point; the second region unloads. The original reloads the first region in place from the save point's export. A fresh simulation is built with the tick, the counter and the binds read from both exports (each bound entity's `PredictedOrigin`) and loads the first region alone. Before any step and after each of K steps the row's `OwnedBy` is the predicted origin in both and the hashes are equal; then the second region loads in both and they stay equal. Built without the binds, the fresh simulation holds the owner's `Net` key and another hash, which is the failure the test names | `persist.rs` |
| `an_owner_with_a_net_key_in_an_unloaded_region_reloads_alike` | The control: the same history with an owner whose origin key is its `Net` key. Equal with the binds and without them, so the difference above is the bind | `persist.rs` |
| `a_simulation_built_with_binds_holds_them_before_its_first_step` | `World::alias` gives each bound `NetId` before any step and no entity is live under either key; the binds are bound before any setup function runs; a second `binds` call replaced the first; the load of a region whose row carries a bound origin binds nothing new and loads the row under the origin key; a `Prediction` and a `Client` world take binds the same way | `persist.rs` |
| `two_predicted_origins_bound_to_one_net_id_fail_the_build` | `InvalidData` from `build`, with `World::bind`'s message | `refusals.rs` |
| `a_journal_from_a_checkpoint_with_a_predicted_owner_unloaded_replays_the_hashes` | A run under `Anchored` with a checkpoint taken while the owner's region is unloaded and the owned row's region loaded: the journal's `binds` hold the owner's bind, read from the export the unload left; the replay driver builds with them and reproduces every hash and output. With `binds` emptied the replay differs at its first tick | `persist.rs` |
| `a_server_holds_no_bind_of_an_entity_despawned_in_a_step` | A bound entity with a predicted origin despawned by a command: `World::alias` is `None` once the step has resolved, in the step that despawned it. One whose region the step unloaded keeps its bind. One despawned through `world_mut()` between steps keeps its bind through the next step and has none once that step has resolved. A `Client` world's step still sets the horizon to its current tick before the run, so the bind of an entity its hook despawned outlives the step | `runs.rs` |

## Proof for milestone 1

The tests in `tests/`, each a nextest test that asserts on counts, orders and hashes and
never on timing. `tests/sour.rs`, `tests/cost.rs` and one test of `tests/persist.rs` record under SOUR, which runs the
package in workers, repeat, layout and chaos modes; `tests/common/mod.rs` is a small game
written as a game
crate writes it, the hooks `app`, `input` and `net` write, and a driver that answers the
lifecycle as `app` and `persist` would.

| What | How |
|---|---|
| A step is a function of its frames | `layout.rs`: two simulations stepped with equal frames hash equal every tick; `sync_point.rs`: a frame assembled in reversed order is one input |
| The sync point order | `sync_point.rs`: test hooks record the calls: regions, then sessions, then inputs, then staged state, then the policy; players ascend, regions ascend; a frame's fields apply in declaration order; a held `Join` is applied the sync point its region loads; a `Join` and its region's bundle in one frame load and apply in that frame |
| The hash encoding | `hash.rs`: golden hashes for a small registry, pinned and checked against a reimplementation over another xxh64; layout mode and registration order change nothing (`layout.rs`: nor worker count); a derived column and a world resource change nothing; a transient value, a region resource, the seed, the mode, the table and a marker component's presence each change it; the registration refusals |
| The digest | `hash.rs`: `digest(..).hash() == world_hash(..)`; one field changed gives one difference; a marker component on one side gives a row difference; `decode(encode(d)) == d`, and nothing else decodes |
| Activation | `regions.rs`, `sync_point.rs`: a join, then an anchor moving, loads and simulates the regions within the radii, freezes the ring, keeps the release ring, cancels outside it and unloads there one region a tick, the lowest first and the rest judged anew, a lower one let loose later going first and one that cannot be exported passed over, with hysteresis on a border; a pinned region is simulated with no anchor; a late table; the clamps, a zero streaming radius included; the exports equal a save of those regions; a region replaced in one frame is not released; on a 65,536-region atlas with 64 anchors the requests are exactly the union of the rings; `within` agrees with its definition, walking or scanning |
| Save and load | `persist.rs`: `save_point`, a new simulation from it through frames with every player joining again, an in-place reload and an untouched twin, `K` ticks each: equal hashes; the same with the save taken while a player who left has its row kept; an unload and reload keeps every persistent column; a journal replayed by a small driver reproduces the hashes, from tick zero and from checkpoints across the run with `restore_session_state`, one taken while regions wait to leave among them |
| Orders | `runs.rs`: two crates' exclusive systems in one pass and after `sets::INPUT` fail to build unordered and run in the order `Registration::order` gives; the edges the schedules refuse, one before `sets::INPUT` included |
| Refusals | `refusals.rs`, `runs.rs`, `sync_point.rs`: a bundle against another baseline, a second bundle for a loaded region, an unwanted bundle, a bad resource, a document schema the registry disagrees with, a table for an unloaded region, a frame's `modes` and `unloaded` under `Anchored`, a `Join` for a region outside the atlas, a non-`derived` world resource at build: each refused as stated, nothing changed, the tick runs, the failure is reported |
| Runs | `runs.rs`: a removed resource fails the next run with the simulation inside the error, and `run_passes` prepares both passes first and `Gather` again after `Extract`, handing the simulation back; `save_point` off the server likewise; `Cancelled` hands nothing back; the log is trimmed to the retention and a lagging consumer sees `None`; the server drains presentation events, and one built with `keep_present_events` leaves them for its caller with its hash unmoved |
| The build check | `check.rs`: one call per build after every registration function, checks in the order added, with every system of the kind in registration order on a server, a prediction and a client world; a failing check's error fails the build before the schedule prepares and stops the later checks; a passing check leaves the hashes unchanged |
| SOUR | `sour.rs`: the program of `tests/common` for 300 ticks, built from the session and recording `(tick, hash)` after every step; `cost.rs`: the milestone 1 cost scene at 2,000 rows for 30 ticks, likewise, its per-entity units forked over the session's workers |
