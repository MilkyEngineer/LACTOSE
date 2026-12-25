# lactose-predict

The client's prediction world (architecture sections 4, 9.4 and 10): the owner that steps
it ahead of the server with the local player's inputs, the ring of per-tick snapshots it
rolls back through, the hook that applies what the server staged at the input sync point,
and the reconciliation that compares the server's exact rows with what was predicted and
re-simulates from the first difference. Copy-on-write snapshots (COW) are not built (D139,
architecture section 10): a slot's cost is the physics backend's world, which they could not
share between slots.

| | |
|---|---|
| Tier | foundation |
| Determinism boundary | inside |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: implemented** (milestone 1). Every sentence under "Behaviour the signatures cannot
express" is one a dependent crate may rely on, and "Proof for milestone 1" names the test
that holds each. Architecture sections 5.1, 5.3, 6, 6.1, 7, 9.2, 9.4, 10, 11, 16 and 22 are the
design; where this file and the architecture disagree, the architecture wins and this file
is wrong. Decision D122 records the choices those sections left open and what the design
review changed. `crates/ecs/README.md` (snapshots, binds, the alias table, change stamps,
presentation-event keys), `crates/sim/README.md` (the step, the hook, the frame,
`world_mut`), `crates/physics-api/README.md` ("Snapshot and restore"),
`crates/input/README.md` (the applier, substitution) and `crates/net-api/README.md` (the
staged frame, the inbox, who reads what) are the contracts this crate builds on and never
restates.

Amending a signature is allowed in the change that needs it. Say so in the change
description and list what changed, because the client's `app`, `lactose-net`,
presentation and the milestone 1 netcode spike are written against this surface.
`tests/consumers.rs` is a compile-only sketch of what each of them writes: a change that
breaks one is a signature change to list.

## Surface

| Item | Purpose |
|---|---|
| `Predictor`, `LocalPlayer`, `DEFAULT_DEPTH` | The one owner of the prediction world: built from a `Prediction` simulation with the local player and its entity, stepped ahead, reconciled and run by value from the timer root |
| `Predictor::{step, reconcile, passes}`, `StepRun`, `ReconcileRun`, `PassesRun`, `PredictError` | The three runs, each a `Send` future that hands the predictor back; a failure before anything ran, or that left the world whole, hands it back inside the error |
| `Predictor::{simulation, simulation_mut, tick, local, set_local, ring, stats, set_depth, resync}` | What `app` reads and does between runs |
| `Ring`, `SlotBytes` | The rollback ring: its depth, its oldest tick (the horizon), its newest (the present), where it restarted, what it weighs by part |
| `PredictionHook` | The `StagedState` hook `Predictor::new` installs: the frames applied inside the tick, the proxies moved along their history, the claimed entities' facts recorded |
| `Reconciled`, `Correction`, `CorrectionCause`, `Divergence`, `ResyncReason` | What one reconciliation did: the ticks confirmed, every correction with its depth, cause, entities and divergence, the ticks re-simulated, and whether the world must resync |
| `PredictionTolerance`, `Predictor::set_tolerance` | How far a dynamic body's solver-written `Transform` and `Velocity` may differ from the server's and still agree: a scalar per kind, defaults in the type, set by `app` between runs |
| `PredictionStats`, `Absorbed` | The monotonic counters the milestone 1 spike records: ticks predicted and re-simulated, frames, corrections, mismatched fields and entities, substitutions, unechoed spawns, resyncs, slots without physics, the deepest correction, and what the tolerance absorbed (fields, and the largest difference per kind as canonical bits) |
| `check_prediction_reads`, `prediction_may_name`, `EXCLUSIVE_SYSTEMS` | The build check of D121: a prediction-world system may name only replicated, transient or derived components, and an exclusive one must be one of the engine's, by system key |
| `StagedRegion`, `register_types` | The one component of this crate: the region each proxy resided in after the frames last placed it, written by the hook alone (its field private, read through `region`) and read by its tombstone rule beside where the proxy resides now; `app` registers it for the prediction world, and `Predictor::new` refuses a registry without it |

Hidden plumbing: none. The record the hook fills and the predictor reads is a
crate-private service resource of the prediction world; the ring's slot is a private type,
so a snapshot's representation (a full copy of the world, and the physics world as
`lactose-physics-api` holds it) is
the implementation's. Everything public is keys, ticks, counts and the tolerance's scalars;
nothing reads a clock, every float goes through `lactose_math`, and the crate carries the
boundary `clippy.toml`.

## What each consumer needs, and where this surface gives it

| Consumer | Needs | Where |
|---|---|---|
| `app` (client, milestone 1 spike, then milestone 4) | One owner of the prediction world beside the replicated world, from the same registration functions, running ahead of the server from the start | `SimulationBuilder::new(WorldKind::Prediction, types)` with every crate's `register_types` (`lactose_predict::register_types` among them), `setup` and `register_systems` (`lactose_net_api::setup` for the inbox, `lactose_physics_api::setup` for physics), `.tick(Tick(accepted.tick.0 + lead))` and `.check(lactose_predict::check_prediction_reads)`, then `Predictor::new(simulation, LocalPlayer { player, entity }, depth)`; "The loop `app` writes" below |
| | Step ahead each frame with the local inputs; the frames the network thread delivered applied | `Predictor::step` with a `TickInput` carrying `inputs[local.player]` for the tick; the frames through `StagedInbox::push` on `simulation_mut().world_mut()` before the step, folded as for the replicated world but with each bundle's mode `Simulated` once its region's table is published, `Frozen` before; the step's hook pops them |
| | Compare, roll back, correct, re-simulate; know what it cost | `Predictor::reconcile` after the frame's steps: `Reconciled::{confirmed, corrections, resimulated, resync}`; the time measured around the call, outside the boundary, divided by `resimulated` |
| | The ring's depth from the budget and the measured per-tick cost; the horizon | `Predictor::set_depth`; `Ring::{depth, oldest, newest, rebuilt_at, len, bytes, slot_bytes}`; a frame older than the ring is `ResyncReason::TooOld` |
| | Resync when the world must be rebuilt or has fallen behind; a changed player entity | `Reconciled::resync`, `Predictor::resync(tick)`, then the server's full frame through the inbox; `Predictor::set_local` |
| | Extract on the prediction world every frame; the presentation events | `Predictor::passes` after `reconcile`; `simulation_mut().world_mut().take_present_events()` after it, handed to `ExtractState::publish` on the same world, reached through `lactose_present_api::extract_state(predictor.simulation_mut())`, which publishes the batch with the snapshot the pass wrote (`crates/present-api/README.md`, "Events and publication") |
| | Every cost the spike records as a value | `PredictionStats` and `Correction::divergence`: correction rate, rollback cost per tick, divergence; `Ring::bytes` for the snapshot size ("What the spike records" below) |
| `lactose-net` (milestone 4) | Which fields of a `StagedFrame` the prediction world reads, in what order, and what it does with each | "The hook" below; the prediction world applies every structural field as the replicated world does, without `RemoteSlot`, so it holds every relevant entity as a proxy |
| `lactose-net-host` (milestone 4) | A claimed entity whole in every frame that carries a row of it | The comparison treats a frame's exact rows for a claimed entity as its whole component set and removes what they do not name ("Reconciliation" below); a `StagedFrame::transient` statement beside every claimed spawn and every claimed entity's exact rows is what a claimed spawn and a correction give the entity its transient components from ("What a row built from the stream has") |
| `lactose-physics-api` | The call order a re-simulation keeps, and which keys `corrected` receives | "Physics" below: `World::snapshot` then `snapshot`; `World::restore` then `restore` at the same tick; corrections written stamped; `corrected` with the keys whose rows were written, before the next step |
| `lactose-input` | The local player's recorded samples re-applied through `PlayerInputApplier`; a substitution replacing one | "Inputs and re-simulation" below: the ring's `TickInput`s are re-passed to `step`; `PlayerInput::substitute` and `after_substitute` replace the recorded samples; `StreamingAnchor` beside the claim on the local player's entity so `player_entity` resolves |
| Presentation (milestone 2) | Events from mispredicted ticks cancelled and re-emitted ones deduplicated; which entities a correction moved | `take_present_events` after `reconcile`, which the ECS deduplicates and cancels against the delivered-events log that survives a restore; `Correction::entities` and `Divergence` for smoothing; the prediction world's extract takes the rows that have `ClaimedBy`, the copies that shadow the replicated world's (section 5.3; `crates/present-api/README.md`, "The extract set") |
| The build check (D121) | A prediction-world system that reads a component the server never corrects refused at build; an exclusive one that could read anything refused unless it is an engine's | `check_prediction_reads`, handed to the prediction world's builder as its check function ("The build check" below) |
| Game crates | Nothing to name: no game system names this crate. A proxy's region is the server's | The prediction world's filter is `ClaimedBy`, the world's own; predicted keys are the ECS's rule. A prediction system that moves a proxy with `Commands::move_to_region` gets a proxy the frames never confirm there: the frames' next spawn or move of it puts it back and no row of it does, a tombstone naming the region it moved into despawns it rather than keeps it ("The hook", item 6, and "Where the frames placed each proxy"), and an unload of that region takes it, after which the server's rows of it are skipped until a whole send or a full frame. A derived component a prediction system needs is added by a kernel of the game's that matches the rows lacking it ("What a row built from the stream has"). A predicted `Commands::despawn` or `Commands::move_to_region` of a claimed owner takes what the prediction world's `OwnedBy` edges say it owns, which may be a proxy the server has released ("Not in this crate yet") |

## The loop `app` writes

The timer root is `app`'s (`crates/sim/README.md`, "The timer root"); this is its client
half for the prediction world, with `tests/consumers.rs` compiling it against `TickPacer`,
keeping the predictor on every path that hands it back:

```rust
loop {
    // 1. Every frame the network thread delivered, into both inboxes; a refused frame
    //    enters nothing.
    // 2. The pacer, at the time scale of the frames due at the first new tick. The cap is
    //    for catch-up; re-simulation is bounded by the ring depth and does not count
    //    against it (D122).
    let budget = pacer.poll(Instant::now());
    // 3. The new ticks, each with the local player's sample for that tick and the fold of
    //    the frames due at it, which its hook pops: their time scale and region changes, as
    //    for the replicated world except that each `RegionRelevance::to_bundle` bundle's
    //    `mode` is set to `Simulated` where the server's is and its table is published, and
    //    `Frozen` otherwise, as an `Assets` or a `Mode` change leaves the two
    //    (`crates/net-api/README.md`): a prediction world runs its kernels and steps its
    //    bodies only in a `Simulated` region, and it is built under
    //    `RegionControl::Directed`, so the lifecycle loads that mode. The fold is made
    //    before every step: a frame first due at a later one is popped there, and what no
    //    fold read of it is lost with no resync. A time scale a later fold reads is set on
    //    the pacer too, and `next_deadline` read again unless the budget was `behind`.
    for _ in 0..budget.ticks {
        let next = Tick(predictor.tick().0 + 1);
        let mut input = fold(inbox.due(next));
        input.inputs.insert(local.player, sample(next).to_player_sample(next));
        predictor = match predictor.step(&executor, input).await {
            Ok(p) => p,
            Err(PredictError { error, predictor: Some(p) }) => { /* keep p, resync */ }
            Err(torn) => return Err(torn.into()),
        };
    }
    // 4. Reconcile what the steps' hook popped: compare, roll back, re-simulate.
    let started = Instant::now();
    let (p, reconciled) = match predictor.reconcile(&executor).await { /* as above */ };
    predictor = p;
    rollback_cost_per_tick = started.elapsed() / reconciled.resimulated.max(1);
    // 5. Extract, then the presentation events and the corrections to presentation.
    predictor = match predictor.passes(&executor).await { /* as above */ };
    let events = predictor.simulation_mut().world_mut().take_present_events();
    // 6. A world resync if one is due; a clock resync if the pacer is behind.
    if let Some(reason) = reconciled.resync { pacer.resync(now); predictor.resync(target)?; /* ResyncRequest */ }
    if budget.behind { pacer.resync(now); }
    executor.sleep_until(budget.next_deadline).await?;
}
```

The same registration functions serve the prediction world as the server: a system that
names `prediction` runs there over the rows that have `ClaimedBy`; `app` adds no system
of this crate's, since it has none. `app` builds the prediction world at the join tick
plus its clock sync's lead (`SimulationBuilder::tick`), so the first predicted ticks'
inputs reach the server in time; the full frame for the join tick is due at the first
step and rebuilds the world there ("Reconciliation" below).

## Behaviour the signatures cannot express

**Ownership and runs** (architecture sections 5.1 and 9.4; `crates/sim/README.md`,
"Runs")

- `Predictor::new` takes a `WorldKind::Prediction` simulation between runs that holds a
  `StagedInbox` (`lactose_net_api::setup` inserted it); any other kind is `InvalidData`
  and a missing inbox `NotFound`, and the simulation is dropped with the error, as a
  wrong build would be. It replaces whatever `dyn StagedState` service the world holds
  (a builder's `staged_state` included) with a [`PredictionHook`], inserts the record
  the hook fills, which holds `local` (the one copy; the hook holds nothing), takes the
  ring's first slot at the simulation's current tick, and calls
  `World::set_rollback_horizon` with it. If the world holds a `Physics`
  resource then, every slot carries a physics snapshot and every restore restores it; a
  world without one rolls back its rows alone. Whether the world holds `Physics` is fixed
  at `new`: a `step` after it changed resolves to `InvalidData` with the predictor handed
  back, since a `Physics` the ring does not snapshot would be silently never restored.
- Every run takes the predictor by value and hands it back when it resolves, because the
  simulation's runs do and for the same reason: a run shares the world with jobs on other
  workers. A failure before anything ran (`step` without the local player's sample, a
  `RunError` with its simulation, a restore the ECS or the physics refused) hands the
  predictor back inside `PredictError`; after `Cancelled` the world is torn and `predictor`
  is `None`. `PredictError` converts into `lactose_core::Error`, so `?` into a plain
  `Result` drops the predictor as a plain error would; `app` matches instead and keeps
  it, as the sketch does. A future dropped mid-run drops the world when the run's jobs
  finish, as the simulation's does.
- A failure during a re-simulation (a re-simulated step refused by `Schedule::prepare`, a
  restore refused) hands the predictor back inside `PredictError` with the world at the
  tick the failure left it; the ring drops every slot after that tick, so
  `Ring::newest()` is `Predictor::tick()` still. `PredictionStats` counts the frames and
  the corrections the call made before the failure. `app` treats it as a resync. After
  `Cancelled` nothing is handed back.
- The hook must run in every step: it writes the tick it ran at into the record, and a
  `step` whose tick the hook did not write resolves to `InvalidData` with the predictor
  handed back, the slot taken, so a `dyn StagedState` inserted over the hook through
  `simulation_mut()` is caught at the next step rather than reconciling nothing forever;
  `resync` reinstalls the hook, and is the repair.
- Between runs `app` does, through `simulation_mut()`, exactly what it does to the
  replicated world: pushes frames into the `StagedInbox`, reads `World::regions` for the
  fold, takes the presentation events and the lifecycle's load and asset failures. Any other
  write to simulation state there is an unjournaled edit the ring does not hold: the next
  rollback undoes it.
- The order within a frame is push, the new ticks, each folded then stepped, reconcile,
  passes. `resync` drops the frames popped and not yet reconciled, so a content resync a
  later tick's fold asks for waits for `reconcile`. Frames pushed after the last step of a
  frame are popped by the next frame's first step and reconciled after it. `reconcile`
  reconciles every frame the hook popped since the last call and nothing else; it never pops
  the inbox itself. `passes` runs after `reconcile`, so extract never sees a tick a rollback
  discarded (re-simulation calls `step` alone).
- `set_local(local)` replaces the player and entity between runs: from the next tick the
  hook keeps the claim and the anchor on the new entity and removes `StreamingAnchor`
  from the old one if it is live, so `player_entity` resolves to the new key. A changed
  player takes effect with the rebuild that follows a re-join (the full frame reloads
  every region, so rows claimed under the old player are gone). The server tells the
  client the player's entity on join (`JoinAccepted::entity`, proposed in D122) and again
  when it changes, a control message of `net`'s at milestone 4.

**The ring** (architecture sections 9.4 and 10)

- A slot is taken after every step, every re-simulated step and every correction, at the
  world's current tick, so between runs `Ring::newest()` is `Predictor::tick()`, the
  present. It holds: the world snapshot (`World::snapshot`: every column with its stamps,
  the entity table, the resources, the regions with their modes, seeds and tables, the
  input-tick table, the relationship index); the physics snapshot taken right after it
  (`physics_api::snapshot`: the backend's whole world and the sync's pending work, with a
  region's collision in it as its key, its version and a clone of the built mesh's `Arc`,
  never the mesh: D174), if the
  world has physics; the `TickInput` that produced the tick, as `app` handed it to `step`;
  the staged frames the hook popped in that step, oldest first, which are the proxies'
  per-tick history of section 10; and the record: every entity that carries `ClaimedBy`
  for the local player after the tick, with its region and the bytes of each of its
  replicated persistent components as stored (reference fields hold origin keys),
  `Teleported` aside ("Reconciliation" below), which a frame's exact rows for that tick
  are compared against. Derived and transient components are not
  in the record. A derived one the server never sends. A transient one it sends when the
  component is `replicated` (the macro, the registry, the protocol hash and the gather
  all admit `transient, replicated`), and the hook writes it to a proxy as any row; but a
  claimed entity's transient component is never recorded or compared, and its value is
  never written: the
  input sync point zeroes every transient column before the tick's writer runs, so a
  value corrected at slot *T* is gone before anything in tick *T* + 1 reads it, and one
  computed against proxies, which lag the server by half a round trip by design, would
  differ at every frame and roll the world back for nothing. An exact row of a transient
  component is skipped without a log, as a value; what it states is that the component is
  present, and presence is what a correction writes ("What a row built from the stream
  has"; D141). The record is read through
  `World::get_erased` per claimed entity and recorded type, so it costs the claimed
  entities, never a scan of the world's chunks.
- The ring keeps the newest `depth` slots and drops the oldest when a newer one is taken;
  `depth` is at least two (the present and one tick to return to; `InvalidData`
  otherwise), `DEFAULT_DEPTH` is sixty, a placeholder and not a sized value, and
  `set_depth` applies at once. `app` derives the depth from the frame re-simulation
  budget divided by the per-tick cost it measured, under its own cap (section 9.4): a
  rollback to the oldest slot then fits the budget, which is the condition under which
  a correction costs no lead ("Inputs and re-simulation" below).
- The oldest slot's tick is the horizon: after every step, correction, `set_depth` and
  `resync` the predictor calls `World::set_rollback_horizon` with it, so the ECS prunes the
  delivered presentation-event keys and the aliases of despawned predicted entities below
  it. A frame for a tick before the horizon cannot be reconciled and is a resync
  (`ResyncReason::TooOld`), as section 9.4 says of corrections deeper than the ring.
- `Ring::rebuilt_at` is the tick the ring last restarted at (the step that applied a full
  frame, or a `resync`), `Some` while the ring still holds that slot: frames for earlier
  ticks are from the band before the restart and are reconciled at that slot, their exact
  rows dropped ("Reconciliation", rule 2).
- If `physics_api::snapshot` fails after a step ran, the slot is taken without its
  physics part, logged and counted (`PredictionStats::slots_without_physics`); a rollback
  to such a slot restores the world alone, and the physics then diffs every row against
  its bookkeeping and converges rather than matches (`crates/physics-api/README.md`,
  "Snapshot and restore"). A slot taken again right after a restore from it (a
  correction's re-take of slot *k*, "Reconciliation" below) keeps `None` when it had
  none: the physics was not restored to that tick, and a snapshot taken then would hold
  the present's solver state under an older tick.
- `Ring::bytes()` and `slot_bytes(tick)` report the world snapshot's, the physics snapshot's
  and the record's bytes. The physics part is what the backend would write of the world the
  slot holds, not what the slot holds: the first call for a slot encodes its copy once, the
  cost of one backend write, and later calls cost nothing more; nothing that ships calls them.
  What a slot holds in memory is counted under `lactose-core`'s tagged allocator
  (`crates/physics-rapier/tests/memory.rs`). The budget is 100 µs for the world snapshot and
  the physics snapshot of one slot (section 22), and a prediction world holds at most 64 fixed
  colliders and proxies together as rows (D139, architecture section 10), a content rule
  nothing here enforces. A region's cooked scenery is not among them: it is the region's
  collision, of which a slot holds one `Arc` clone and one fixed collider's state and no
  vertex, triangle or node, and whose size is bounded by
  `PhysicsConfig::region_collision_bytes` (D174). What a slot holds of the bodies' contacts
  against it is not fixed: it grows with the triangles within the bodies' reach, about one
  manifold a triangle, as the step does, so a slot's take over a finely cut mesh is a cost the
  100 µs budget has not been measured against (`crates/physics-api/README.md`, "A region's
  collision", what a bound collision costs), and the density is bounded at the cook and by
  nothing here: the cook's density rule refuses a region's collision of which a cube of edge
  1.25 m, placed anywhere, meets more than 32 triangles' bounding boxes. The cook holds the
  rule, and its two figures are D194's. The rule bounds a body's share and not a world's, and
  what a slot over a mesh is held to is a row of `docs/verification.md`, from the reading of a
  slot's take over a mesh at the rule's limit (`lactose-physics-rapier`'s README, the
  measurements: on an M1, in release, fifty balls awake on a sheet at the limit had a median
  take of 84 to 104 µs at loads 8 to 18, and 100 to 106 at 38, and asleep 44.2 to 44.6 µs; no
  load was quiet, and a quiet reading may be under these). On a quiet Apple M1 the slot of the
  spike's thrown scene at the bound of 64, its physics part as the backend's bytes, took 140.8
  µs to snapshot, 135.2 µs of it the physics snapshot, and 193.0 µs to restore (the byte form's
  first quiet window, `1d8042e:docs/results/prediction-slot-apple-m1-2026-11-15.md`): over the
  budget. The physics part of a slot is therefore a copy the backend makes (D143). Taken into a
  full ring, each part's eviction inside its timer, the copied slot took 90.0 µs to snapshot,
  the sum of its parts' medians over 200 rounds, and 76.5 µs to restore, the median of 200
  rounds, in the second quiet window (`docs/results/prediction-slot-apple-m1-2026-11-15.md` at
  `c50b688`): criterion 5 is met. `crates/predict/tests/cost.rs` times `World::snapshot` and
  `physics_api::snapshot` with the physics test backend, for fifty claimed dynamic bodies plus
  0 to 10,000 statics, and says nothing of Rapier's cost. No signature holds a snapshot and the
  slot is private, so what a slot holds changes nothing here.

**The hook** (architecture sections 6, 9.2 and 9.4; `crates/sim/README.md`, "The input
sync point"; `crates/net-api/README.md`, "The staged frame")

- `sim::apply_staged_state` calls `PredictionHook::apply(world, tick)` once per tick after
  the inputs have been applied. In a predicted tick it pops every frame due at `tick` from
  the world's `StagedInbox` (`pop_through(tick)` until `None`) and records each with the
  tick it popped it at; in a re-simulated tick it applies the frames the ring's slot holds
  for the tick, in the same order, and pops nothing. It writes `tick` into the record as
  the tick it ran at. It takes every frame due before it applies any, and leaves out an
  entry that a later frame of the tick unmakes ("What a later frame of the step unmakes"
  below). It does, for each frame, oldest first, in this order and nothing else:
  1. A full frame is a rebuild, applied whole as the replicated world's hook applies a
     frame (`crates/net-api/README.md`, "What the replicated world's hook does"): each
     spawn an upsert or a `World::spawn` under `StagedSpawn::key` with every replicated
     component,
     then `World::bind(origin, net)` if `origin` is `Some`; `ClaimedBy { local }` inserted
     where `slot` is `None` and removed where it is `Some`, and `StreamingAnchor` inserted
     beside the claim on `LocalPlayer::entity`; where `slot` is `None`, the entity's
     transient components brought to what the frame states of it, a spawned row born with
     them ("What a row built from the stream has"; D141); never `RemoteSlot`;
     where `slot` is
     `Some`, `StagedRegion` among the spawn's components (the spawn's region) or, for a
     live key, set to where the upsert left the entity; then moves (an unclaimed entity's
     `StagedRegion` set to where the move left it), removals,
     every row (exact or not, claimed or not) and tombstones. `app`'s fold unloaded and
     reloaded every region in the same step. The record notes the rebuild at `tick`;
     nothing of the frame is compared. The rebuild tick's own sample was not applied (the
     applier ran before this hook spawned the row) and the local inputs between the full
     frame's tick and the rebuild tick are not in the rebuilt state: the first frame at
     or after the rebuild tick corrects the difference, once; a claimed entity's spawn,
     claim, release, move, removal or tombstone the server sent between the full frame's
     tick and the rebuild tick is applied at the rebuild tick ("Reconciliation", rule 2).
  2. In a delta frame, each spawn in ascending `NetId` order: `World::bind(origin, net)`
     if `origin` is `Some` and has no alias, whoever's prediction it was, since a proxy
     keyed by another player's predicted origin needs its alias too. Then, if `slot` is
     `Some` and the key is not live: `World::spawn` under the key with every component
     and its `StagedRegion`, the spawn's region, among them (so the row is born in its
     final archetype; a frame naming the component itself, which no server does, has it
     skipped as any unreplicated component of a spawn is: D141), a proxy, without `RemoteSlot` or `ClaimedBy`. If `slot`
     is `Some` and the key is live
     and not claimed: an upsert, each component written whole so an equal value does not
     dirty the row, except `Transform`, `Velocity` and `Teleported`, which are written as
     this tick's proxy position (item 5), and its `StagedRegion` set to where the upsert
     left it (the spawn's region, or the region it stayed in when the world lacks that
     one: item 3).
     If `slot` is `None` (the server has it
     claimed): a fact for the reconciliation, and the claim applied as a full frame
     applies it: `ClaimedBy { local }` inserted on the live key and, where that claims an
     entity that was not claimed, its transient components brought to what the frame
     states of it (D141), its other components left to
     the correction (not if the claim names a region the world lacks: if slot *T* lacks
     it too, the comparison skips the claim and the entity stays a proxy; if *T* holds it,
     the correction at *T* writes the claim and the move, and the entity leaves with the
     region when it unloads), or, if the key is not live, `World::spawn` under it
     with the components a correction writes and the claim (neither writes `Teleported`
     to a claimed entity, and a transient component reaches one as presence, zeroed,
     never as a value: "What a row built from the stream has"; D141). If `slot`
     is `Some` and the key is live and
     claimed (the server released it): a fact, and `ClaimedBy` removed and the components
     upserted as for an unclaimed entity, its `StagedRegion` set to where the upsert left
     it. The claim change is applied at once so that the
     frame's later entries, and the later frames of the step, find the entity as the
     server has it: a claimed entity's entries are facts, a released one's are written as
     a proxy's. In a re-simulated tick the claim change is not applied again: the
     correction at *T* wrote it (at *a*, for a fact kept there: "Reconciliation"), and a
     later fact (a tombstone, a move) may have changed the entity since, which the replay
     must not undo. So no rollback of a later call may restore a slot before a claim
     change that a frame an earlier call reconciled made: none does while the server keeps
     net-api's reporting rule ("Substitution" under "Reconciliation", a repeated report).
  3. Each move in ascending key order: `World::move_alone_to_region` (D141) for a
     live unclaimed entity
     not already there, and its `StagedRegion` set to where the move left it: the move's
     region, or the region it stayed in when the world lacks the move's (the step's fold
     took that region's `Relevant` and `Irrelevant` together, so the move is refused with
     `NotFound`). The region it stayed in, not the move's: the `Left` tombstone the server
     owes for the leave names the region the server has the entity in, so a later `Left`
     naming where the proxy stayed means the server moved the entity back there while
     owing one (the leave's tombstone lost or replaced before it was sent), and the proxy
     is that region's to settle (item 6), its unreplicated rows kept; recording the move's
     region instead despawned such a proxy where the server has it and lost a cooked
     row's unreplicated components to the re-entry spawn (review r1 of this change, S1).
     A fact for a claimed one or one that is not live. "Claimed" here and in items 4 to 6
     is the entity as item 2 left it.
  4. Each removal in ascending (key, component) order: `World::remove_erased` of the
     component from a live unclaimed entity; a fact for a claimed one or one that is not
     live.
  5. Each row in ascending (key, component) order. A dequantised row (`exact: false`) of
     a live unclaimed entity: `Transform`, `Velocity` and `Teleported` are written as the
     proxy's position for this tick, so the kinematic body sweeps there during this
     tick's step (a `Fixed` one is placed there, as on the server) and the physics sync
     pushes the write like any row write
     (`crates/physics-api/README.md`, "Bodies"); any other component is written whole as
     an upsert writes it. A proxy no row names this tick keeps its row: it rests where it
     was last put. An exact row (`exact: true`) of a claimed entity or of one that is not
     live: a fact, the frame's exact rows of one entity together as one, never written by
     the hook (a transient component's among them). A dequantised row of an entity that is not live is skipped (its spawn
     was lost and the server resends it); a dequantised row of a claimed entity, or an
     exact row of a live unclaimed one, is a defect of the sender, logged in the predicted
     tick and skipped.
  6. Each tombstone in ascending key order: `World::despawn_alone` of a live unclaimed
     entity (D141), unless the tombstone is `TombstoneCause::Left` and the entity
     resides in the region it names and resided there after the frames last placed it
     (its `StagedRegion`; where it resides, for an entity no frame has placed), where the
     server has it, which settles it: that
     region's unload is still to come, or the server names the region and the entity enters
     again, and a later move or destruction comes as another tombstone of the key
     (`crates/net-api/README.md`, "The staged frame"). A proxy a prediction system moved
     into the region the tombstone names is not settled by it and is despawned, as the
     replicated world despawns its copy: the server has the entity elsewhere, and the
     tombstone is the last the server sends of it once acknowledged ("Where the frames
     placed each proxy" below). A fact for a claimed one or one that
     is not live, whatever its cause. A claimed one stays live until a correction writes the
     fact, so where a later frame of the step releases the same key the hook despawns the
     old entity and spawns the proxy whole: an upsert would leave it the old one's rows.
  A move, removal or exact row of an entity that is not live is a fact so that one the
  prediction world despawned too early is re-spawned by it; the reconciliation keeps such
  a fact only for an entity it knows the server claimed (below) and drops the rest, the
  rows of a proxy whose spawn was lost among them.
  7. `acked_input`, if `Some`: every live entity whose origin key is
     `Predicted { player: local, .. }` with an input tick before the acknowledgement and no
     alias is despawned now, alone (`World::despawn_alone`; D141): what it owns
     that is itself such a spawn goes by this rule at its own input tick, and what it owns
     that the server has, a proxy or a claimed entity that a predicted command gave it, is
     not the client's to destroy (architecture section 7: a predicted spawn
     the server never echoes is destroyed when the acknowledgement passes its input tick;
     "passes" is strictly after, so the frame of the spawn's own tick, which carries its
     echo, is never too late). An echo that arrives later anyway, as a claimed spawn of a
     key that is not live, is a fact and spawns the entity at once (item 2), and the
     correction at that frame's tick spawns it there.
  8. `substituted` and `acked_input` are recorded for the reconciliation.
- What a later frame of the step unmakes (D200; `crates/net-api/README.md`, "A step that
  pops several frames"). The step's sync point has loaded each region as the newest of its
  frames left it, so an entry of an earlier frame that `lactose_net_api::StepChanges` names
  a region for is neither written nor recorded as a fact, for a proxy and for a claimed
  entity alike. It is no fact because a fact about a region slot *T* lacks is compared and
  kept at the tick its frame was popped at (rule 2 of "Reconciliation"), whose slot holds
  the region as the newer document placed it: kept there, a claimed spawn raised the entity
  the document left out. What is lost is the correction of the ticks before the region left,
  which end with the region. A tombstone left out still ends what the server's frames
  claimed: the predictor makes a fact of it ("The rule of the kept facts"). A left-out spawn
  binds its `NetId` only where its predicted key is live, which is the server's echo of the
  player's own spawn, so item 7 does not despawn it as one never echoed; the exact rows a
  frame of the step holds of an entity whose last claim was left out are skipped and are no
  defect of the sender. A re-simulated tick applies the slot's frames over the slot's loads
  and asks the same rule of the world it has, so it leaves out what its first run left out
  but where a correction has put the entity in another region. With one frame a step nothing
  is left out. Each is logged at debug.
- Before and after the frames, the hook ensures the local player's own entity
  (`LocalPlayer::entity`), if live, carries `ClaimedBy { local }` and `StreamingAnchor`,
  inserting what is missing, and that no other entity carries `StreamingAnchor`: whatever
  path made the row live (a rebuild, a bundle, a correction, a `set_local`),
  `lactose_input::player_entity` resolves from the next tick on, and the input applier
  writes the sample at the same sync point, before this hook runs.
- Every move and every despawn the hook makes is of the one entity named (D141):
  `World::move_alone_to_region` for a frame's move, an upsert's and a release's,
  `World::despawn_alone` for a tombstone and an unechoed spawn, in a full frame and a delta
  frame, in a predicted tick and a replay. The prediction world holds `OwnedBy` edges as
  each region's document stated them, and those its own predicted commands wrote; the
  server may have released or given entities since, and its log names every entity of a
  tree it despawned or moved, each of which reaches the hook as an entry of its own
  (`crates/net-api/README.md`, "One entity per entry"). The cascading `World::despawn` and
  `World::move_to_region` took a released item with its former owner, in this world
  alone, and no later row brought it back, since a row of an entity that is not live is
  skipped.
- The hook writes replicated components alone (D141): a spawn's component, or a
  row, that the registry lacks or holds as unreplicated is a defect of the sender, logged
  and skipped with the rest of the spawn applied, in a full frame as in a delta frame. A
  transient component reaches a claimed entity as presence and a derived one through the
  system that owns it ("What a row built from the stream has"), never as a value a frame
  carries.
- An entry that fails (a spawn into a region the world has not loaded, a move the world
  refuses, bytes a component's validation rejects) is logged at target `predict` and
  skipped (at warn in the predicted tick that popped the frame, at debug when a
  re-simulation replays it, so a rollback does not repeat the warning), never returned as
  the hook's error: the rest of the frame applies. The hook's own error is logged by
  `sim` at target `curd` and the tick runs.
- `app` reads `time_scale` and `regions` of the same frames, for the `TickInput` of the
  step whose hook pops them, as the replicated world does; a frame's region bundles are
  therefore in the ring's `TickInput` for that tick, and a re-simulation reloads them.

**Where the frames placed each proxy** (architecture sections 9.4 and 10; D121's
addendum, review r2 of `lactose-net-host`, N1, prediction world)

- `StagedRegion` is the region a proxy resided in after the staged frames last placed it:
  the entry's region when the world could put the proxy there, else the region it stayed
  in (item 3 above: where the server's next `Left` names it if the server moves the entity
  back while owing one). The hook writes it, in a predicted tick and a replay alike: a
  proxy is spawned with it among its components (the spawn's region), and it is rewritten
  after an upsert, a frame's move and a release with where the entry left the proxy
  (`World::region_of` after the attempt); a correction that writes a release rewrites it
  the same way, beside the move the hook's release made ("Reconciliation", step 2).
  Nothing else writes it, and the hook never writes it to an entity the server has claimed
  for the local player, whose region is predicted by its own kernels and reconciled by
  facts; one that carries it from before its claim keeps a stale value nothing reads until
  the release restates it. A rewrite is made only when the recorded region differs.
- It is a `derived` column of the prediction world: never replicated, extracted, hashed or
  saved; in every ring slot and restored by every rollback with the rest of the world,
  which is what section 10 and D126 require of state that outlives a tick (a row, never
  hook-local state); not in the record, so the comparison of section 9.4 never reads it
  and no correction is ever caused by it. It costs one component per proxy in every slot
  (`size_of::<StagedRegion>()`, eight bytes, in `SlotBytes::world`), one guarded write per
  proxy entry a frame carries (an upsert, a move, a release: a read of the component and a
  write when it differs; a spawn carries it, so the row is born in its final archetype),
  and one read per tombstone of a live proxy beside the `region_of` the rule already read.
  A rollback does nothing extra: the column rides in the snapshot. Measured with the
  reviewer's probe (4,000 proxies in one frame, release profile, the step's ring snapshot
  included, medians of seven runs on an arm64 laptop with other builds running, load
  averages 5 to 18 for the review's figures and 2 to 12 for the fix round's): the spawn
  step 2.3 ms before the change, 7.3 ms with the placement inserted after the spawn (an
  archetype change per fresh row), 2.9 ms spawned with it; the upsert step 2.1 to 2.5 ms;
  a move of every proxy into another region, which rewrites every placement, 1.4 to 2.2
  ms; a `Left` tombstone of every proxy skipped 0.82 to 1.0 ms and despawning 1.5 to 1.6
  ms; an empty step about 85 µs either way. A burst cost: a join, a resync and a region
  entry spawn proxies in bulk, a tick's frame carries a few.
- Why: a proxy's residence (`World::region_of`) is the server's region unless a
  prediction system moved the proxy with `Commands::move_to_region`, which the frames never
  confirm (no shipped engine system does; a game's system in `worlds = [server,
  prediction]` can, through a command naming any key). The tombstone rule of item 6 read
  the residence, so such a proxy was kept for a `Left` tombstone naming the region it was
  moved into (the server moved the entity there and could not name the region); the server
  sends nothing more of the entity once that tombstone is acknowledged, and the proxy stayed
  in the prediction world until the region unloaded or a full frame, while the replicated
  world, which runs no systems, despawned its copy. The rule now requires the residence and
  the placement to be the tombstone's region, so the proxy is despawned, and a proxy the
  frames placed there is kept as before (B2 of review r1 of `lactose-net-host`: a load
  after the tombstone's tick holds the cooked rows a despawn would lose). The alternative
  of refusing a prediction-world move of an unclaimed entity at command apply is the
  ECS's, named and not taken: a change outside this crate for a case no shipped system
  reaches, a dropped command the game could not see, and a game may move a proxy knowing
  the server will confirm it a round trip later.
- A proxy no frame has placed has no `StagedRegion`, and the rule treats where it resides
  as the server's region, as before. Such a proxy is a region load's row (cooked or from
  the overlay) until the server names the region and the packer sends every entity residing
  in it whole, about a round trip after the load; the hook does not stamp loaded rows,
  since it cannot tell which rows a load placed without a scan of the world or a structural
  log a restore clears, and nothing the server sends names such a row until it enters.
  Accepted, and the one case this does not close: a row a region's reload placed while its
  earlier `Left` tombstone is still owed (the region named again before the server sees
  that tombstone acknowledged: within about a round trip of the leave, longer when a packet
  carrying it is lost, since it is resent only once its record expires), moved by a
  prediction system into a region the server then moves the entity into and cannot name,
  within that window; the `Left` tombstone the receiver stages under the released handle
  then names where the proxy resides and it is kept. A kick the local player's input
  drives, the shipped kind, cannot reach it without a lost packet (it is predicted no
  earlier than the reload, the server applies it a lead later, and the acknowledgement
  arrives about a round trip after the leave); with one, or with a move the server makes
  of its own within the window, it can. Closing it needs the loaded rows stamped at their
  load, an archetype change per loaded row once per load, which is not worth paying for a
  case that needs the same unshipped system and that race.

**What a row built from the stream has** (architecture sections 9.4 and 15.1; D129; D141)

- A region document gives a row every persistent component and the presence of every
  transient one (D129). The stream gives a row its replicated components and, when the
  local player has it claimed, the presence of its transient ones. So an entity the hook
  or a correction builds with no document behind it (a claimed spawn of a key that is not
  live, a late echo, a correction's re-spawn, a proxy's spawn) has, of each component the
  server's entity has, by the component's policy:

  | Policy | On a claimed entity | On a proxy |
  |---|---|---|
  | persistent, replicated | Its exact value. `Teleported` aside, which a full frame alone writes to a claimed entity: no delta frame's claimed spawn and no correction does, and the physics write-back adds it where a body lacks it | Its dequantised value |
  | transient, replicated | Present where the claimed spawn's components or the frame's exact rows name it: zeroed, and its value never written but by a full frame, which writes every row | Its value, as any row |
  | transient, not replicated | Present, zeroed, where the frame's `StagedFrame::transient` statement names it | Absent until the entity is claimed: the claim is a spawn, and its frame carries the statement |
  | persistent, not replicated | Absent, and no prediction system may name it ("The build check") | Absent |
  | derived | Absent until the system that owns it adds it | The same |

- Transient components are present on a claimed entity as the server states them. A
  kernel runs on a row only if the row has every component it names, and the build check
  lets a prediction system name a transient one; without them a claimed entity the stream
  built is never run by such a kernel (`lactose-anim`'s advance and evaluation name
  `RootMotion` and `SimPose`, so such a character's `AnimState` would stand still and be
  corrected at every frame). A statement of an entity's transient components is made by a claimed
  spawn or by a frame's exact rows of the entity: the transient components among the
  spawn's components or among those rows, which are the replicated ones, and the set
  `StagedFrame::transient` holds for the entity's key, if it holds one, which are the ones
  that are not replicated (`crates/net-api/README.md`, "Transient presence"). Wherever the
  hook or a correction acts on such a statement (a full frame's spawn with `slot: None`, a
  delta frame's claim applied at once to an entity that was not live or not claimed, a
  correction's write of a claimed spawn or of a frame's exact rows, a re-spawn from
  either) it leaves the entity with the transient
  components stated, by these rules, in ascending component key order (a re-spawn that a
  move or a removal fact makes carries neither components nor presence, and the entity's
  claimed spawn or exact rows of the same frame, written after it, bring both):
  1. A transient component the statement names and the row lacks is inserted zeroed: the
     registry's size in zero bytes through `World::insert_erased`, or among the spawn's
     components, so that a spawned row is born in its final archetype. The all-zero value
     is valid for every transient type, since registration refuses a type for which it is
     not, and it is what the input sync point leaves in the column on both machines.
  2. A named one the row has is left as it is and never written: the input applier, which
     runs before the hook, or a kernel may have written it this tick.
  3. A replicated transient component the row has that the spawn's components, or the
     frame's exact rows, do not name is removed, as a recorded component is.
  4. When the frame holds a `transient` statement for the entity, each unreplicated
     transient component the row has that the statement does not name is removed. When it
     holds none, nothing is stated of them and the row's are left as they are: a frame a
     test or a stand-in packer built without statements behaves as before D141.
  A key of a statement that is not a registered component, transient and not replicated,
  is a defect of the sender, logged and skipped. Rules 3 and 4 mean a transient component
  that a client system alone adds to a claimed entity does not outlast the next
  correction: a component only the client has is `derived`. A release leaves the entity's
  transient components as they are, and the hook gives a proxy no unreplicated transient
  component and reads no statement of one: no kernel runs on a proxy, and each would be a
  column in every ring slot. One a proxy has from a region document, or from the time it
  was claimed, stays.
- Presence is not in the record and is never compared, so a difference in presence alone
  is no correction point. It is written with every correction that writes the entity's
  claimed spawn or exact rows, and a rollback writes every fact at its tick, so the first
  correction after a difference removes it; a kernel that ran on one side only shows
  through the replicated components it writes. A difference in presence alone never causes
  that correction, though. Where the kernels that match a component write nothing recorded
  (`anim::evaluate` writes `SimPose` alone), a `[server]`-only system that removes it from
  a claimed entity is not followed until a full frame, or a correction something recorded
  causes, while the entity stays claimed: every delta frame states the entity without it,
  no recorded component differs, and the client goes on running the kernel on a component
  the server's entity no longer has. A full frame does follow it, since its spawn of the
  entity applies the statement (the hook, item 1). A statement
  travels with its fact: a kept fact keeps it, and exact rows folded into a kept claimed
  spawn replace its statement with theirs when their frame holds one, and keep it
  otherwise, as they replace its components ("Reconciliation"). Recording presence would
  make it a correction point of its own, at one `World::get_erased` per claimed entity and
  transient type in every slot; it is the fix if a game needs one, and is not built ("Not
  in this crate yet").
- A derived component that is not replicated is never sent, a hook skips one a frame
  carries as a value, and a save or a relevance document carries none for an entity
  spawned at run time (D129): the system that owns the value rebuilds it (architecture
  section 15.1). For a component `T` that a prediction system needs, that is a kernel of
  the owning crate over the rows lacking it: `Without<T>` beside the components the value
  derives from, and `Commands::set(key, value)`, with no `writes = [T]`, which the schedule
  refuses beside `Without<T>` and the command does not need, since it applies at a sync
  point, where no system runs. Three things make it hold on a row a
  correction re-spawned. It declares every world the systems that need `T` run in,
  `[server, prediction]` when the server's rows can lack `T` too, as a runtime entity's do
  after a load. It writes the value the owner would hold for the row as it is, not a
  default: a `Changed` reader has already passed the write that made the row, because a
  correction's stamp falls in the window of the first re-simulated tick, when the row does
  not have `T` yet. And its command applies at the sync point that ends its stage, so a
  kernel in a later stage finds `T` in the same tick and one in its own stage a tick
  later; a system that cannot lose that tick takes `Option<&T>` or `Option<Mut<T>>` and
  computes without it. The engine's own derived components follow the rule from exclusive
  systems: the physics sync writes `BodyHandle` on the rows whose bodies it creates, and
  this crate's hook writes `StagedRegion`.

**Reconciliation** (architecture section 9.4)

- `reconcile` takes the frames the hook popped since the last call, oldest first. A call
  first finds the newest full frame it popped; every frame popped before it is from
  before the restart (rule 2) whatever its tick, and contributes no correction point,
  substitution or `TooOld`. For a frame of server tick *T* popped at prediction tick *a*
  (never before *T*: the hook pops frames due at or before its tick), the rules apply in
  this order:
  1. The call's newest full frame drops every slot before *a* and sets `Ring::rebuilt_at`
     to *a*; *T* is confirmed; nothing is compared; its `substituted` is ignored.
  2. A frame popped before the call's newest full frame is from before the ring's restart:
     the rebuild superseded it, so its facts and substitutions are skipped and *T* is
     confirmed. While `Ring::rebuilt_at` is `Some(r)`, a frame popped after that full frame
     with *T* before *r* is from the band between the full frame's tick and the restart:
     the hook applied its proxies and its claim changes, but slot *T* is gone, so its
     facts are resolved and learned as any frame's, its facts other than exact rows join
     the facts at slot *r* (or are kept, below), in frame order and before those of a frame for *r* itself, are
     compared with slot *r*'s record and, where one does not match, written at *r* as a
     correction with cause `Mismatch` (a tombstone, move, removal, claim or release is
     never restated by a later frame), and its exact rows are dropped, since the first later
     frame that carries the entity restates every component (section 9.4) and a row written
     at *r* would be stale by *r* − *T* ticks and corrected forward again. Its substitutions
     are skipped, as is any substitution or repair at a tick at or before *r*, and *T* is
     confirmed. Band frames are not older than the ring in any sense that matters.
  3. Otherwise a frame with *T* before `Ring::oldest()` is `ResyncReason::TooOld { frame:
     T, oldest }`: this and every later frame of the call are discarded unreconciled, and
     `app` resyncs.
  4. Otherwise the frame's facts are compared, below.
- The facts of a frame, each about one entity the server has or had claimed for the local
  player: a spawn with `slot: None` (the entity exists, claimed, in this region, and its
  recorded components are exactly these, with these exact bytes); a spawn of a live
  claimed entity with `slot: Some` (released, in this region, with these dequantised
  components); the
  frame's exact rows for one entity, together (its recorded components are exactly
  these, with these bytes: the server sends a claimed entity whole in every frame that
  carries a row of it, below); a move (this region); a removal (this component is
  absent); a tombstone (the entity is gone). A claimed spawn and a frame's exact rows also
  state the entity's transient components, which a correction writes with the fact and
  the comparison never reads ("What a row built from the stream has"; D141). A
  fact is compared at slot *T*, a band
  frame's at the restart slot *r* (rule 2), with one exception, the kept facts. A fact
  that places its entity in a region that slot lacks and slot *a* holds (a claimed
  spawn's or move's region; for a removal or exact rows, the region the slot records the
  entity in, or, for one absent from it, the region the predictor knows it in) is compared
  at slot *a* instead: the frame's region changes load at the tick it was popped at (`app`
  folds them into that step's `TickInput`), a correction at *T* could not place the entity,
  and the hook applied a claim at *a*. A slot lacks a region too when a step after it, up to
  *a*'s, loaded the region again: the server states a fact of a tick after the region
  returned to it, the client's step that loaded the new document came a lead later, and slot
  *T* holds the region as it was before it left, whose entities end at that load with
  whatever a correction wrote of them (`Ring::loaded_since`). A document a step refused,
  one for a region it had loaded, is no such load. Nor does a reload concern an entity that
  was not in the region: one that slot *T* records there, and that the slots show elsewhere
  or gone before each step that ended the region (`Ring::taken_since`), lived through it, so
  what the server states of it at *T*, a claim, a move, rows or a removal, is compared at
  *T*, from where the replay takes it out of the region again. At slot *a* a past tick's rows
  would set a walking player back to where it was then, and a claim or a move would take it
  back into the region. An entity that slot *T* records elsewhere, or not at all, a correction
  at *T* would place in the region the load ends, so a claim of it there and a move there are
  kept at *a*; its rows are compared in the region the slot has it in. Such a fact is kept
  with slot
  *a* while the ring holds it,
  compared there again by every later call and written there by every rollback that
  re-simulates *a*, since a re-simulated tick never re-applies a claim change (the hook,
  item 2) and a later frame for a tick before *a* makes a correction point before it. A
  later fact about the same entity for a tick at or before the newest slot it is kept
  at follows it there, unless it places the entity in a region that slot lacks and the
  slot of the tick its own frame was popped at holds: then it is kept at that tick by
  the same rule, and the entity has kept facts at two ticks. A fact that follows is
  folded in so that the entity's kept facts stay one statement the slot can agree with:
  a claimed spawn, release or tombstone replaces its earlier facts; a move sets the
  region they name; exact rows replace a claimed spawn's components, or earlier rows and
  removals; a removal drops the component from a claimed spawn or rows; and only a
  claimed spawn, release or tombstone follows a release or tombstone, since the server
  states nothing else about an entity it no longer claims. Two facts are not compared at
  slot *a* at all. One is the tombstone of an entity a later frame of step *a* raised again
  as a proxy (the region it left by is named again, or the server moved it where the
  client looks), or that step *a* left out.
  Slot *a* is taken after the whole step and holds that proxy, and nothing after *a* spawns
  it again, so written there the tombstone would lose it for as long as the server has
  nothing new to say of its presence. It ends what is kept of the entity at *a*, and then goes
  where any fact does, to its own slot *T* or to an older step's slot that still keeps
  something of the entity, from either of which a replay reaches the spawn; and where
  *a* is the only slot it has (a band frame popped in the step of its own full frame) it is
  dropped, with what the step stated of the entity before it. The other is a
  release behind which the step popped a later frame, by the same rule: slot *a* holds what
  the whole of step *a* made of the entity, and where the step's later frames ended, moved
  or wrote the proxy, which is no fact, a release written there would undo it with no
  replay to follow. (A release in the step's last frame, for tick *a* itself, is compared at
  slot *a*: a replay of that step leaves the claim change to the slot's facts.) Kept facts
  come before those of a frame for their slot's own tick and are dropped by a full frame and
  by `resync`.
  What the tolerance absorbed of them counts once, in the call that popped them: a
  claimed spawn or exact rows folded in later count what they state, a move or removal
  folded in counts nothing again. A fact about an entity absent from the record of the
  slot it is compared at is a mismatch (the entity is spawned there) if its region (the
  spawn's or move's, else the region the predictor last knew it in) is loaded in that
  slot. A fact that names a region neither the slot it is compared at nor slot *a* holds
  is skipped and logged at warn, whether or not the entity has kept facts. Every region a
  frame names is relevant to the client by that frame's own region changes at the latest,
  and those load in the step that pops it, so this is a sender defect, or a region made
  irrelevant again before either slot was taken: frames popped in one step fold a
  `Relevant` then `Irrelevant` change of a region into no load
  (`crates/net-api/README.md`, the fold), and a band frame's region may be gone by the
  restart. A fact of a region that its slot holds, that a later step loaded again and that is
  gone by *a* is compared at its slot, where it ends with the region, and is logged at warn
  as that. An irrelevant region's entities leave with `Left` tombstones naming it, stamped
  at the tick it left (D121 and its addendum; `crates/net-api/README.md`, "The staged
  frame"), so an entity the frames moved into a region made relevant and irrelevant again in
  one step, which resides in the region it came from, is taken out by its tombstone. A
  claimed entity in a leaving region, or one that moves into a region the server may not
  name yet, is reconciled as destroyed, and is re-created by the claimed re-entry spawn
  about a round trip later. Its region is not compared and not
  written: an absent entity is not spawned (the replicated world's hook refuses the same
  spawn, and the entity arrives with the first later fact compared at a slot that holds
  its region), a present one is not moved and stays where it was, in both worlds, until its
  tombstone, and a claimed spawn's components are compared and written for an entity the
  slot records; a claim of a live unclaimed entity into such a region is not applied. A
  fact that follows kept facts is folded in without its region, so a rollback through the
  kept slot still places the entity: a move is dropped, and a claimed spawn takes the
  region the kept facts name, or is dropped after a kept release or tombstone, which name
  none (the entity is absent from that slot's record). The map of known regions below
  learns the region all the same, so an entity the prediction world despawns too early is
  not re-spawned until a fact names a loaded region. The predictor knows the region of
  every entity the local player has claimed, from the first fact that named it (a claimed
  spawn or move, a row or removal of an entity the hook found claimed) until a frame that
  holds the server's tombstone or release of it is reconciled, and every full frame it
  reconciles replaces the map with that frame's claimed spawns less its tombstones, since a
  full frame states every entity the server has claimed for the player. A spawn with a slot
  of an entity the map holds is a release whatever the hook found: a claim the step left out
  and an entity the prediction world despawned too early have nothing claimed in the world,
  and the server's claim ends all the same. The ring's record does
  not teach it, so an entity only the prediction world believes claimed is never
  re-spawned; an entry is never dropped for the ring's age, so an entity the prediction
  world despawned too early is re-spawned by its next fact however long the server left
  it unchanged. `resync` keeps the entries until the full frame it requests replaces
  them. The map is bounded by the server's claims for the player at its last full frame
  plus those claimed since; an entry whose tombstone or release was lost lasts until the
  next full frame.
- The kept facts' known limits, accepted:
  1. An entity a kept fact spawns or moves into its region is placed at *a*, after
     step *a*: it cannot exist in a region before the region loads, so one step of its
     own evolution is lost, and later frames correct it.
  2. A fact for a tick before *a* that is compared at *a* writes an older server state
     there; the frames for ticks after *a* correct it at their own slots.
  3. A fact is kept while the ring holds its tick, so the kept facts are bounded by the
     ring's depth times the entities kept.
  4. A kept release does not re-spawn the proxy when a rollback re-simulates from before
     *a*: the proxy is absent from the re-simulated ticks *a* to *a2* − 1, where *a2* is
     the tick the release's frame was popped at (*a2* is never before *a*), and the
     replay of that frame respawns it at *a2* (the hook, item 2: the spawn of a key that
     is not live). Claimed bodies re-simulate without the proxy for those ticks, which
     later frames correct. Nothing persists wrongly: a release kept at an older slot than
     *a2* is followed by the replay of step *a2*, which applies the frames behind it too,
     and one is kept at slot *a2* itself only with no frame of its step behind it.
  5. Whether an entity had left a region before a reload of it is read from the slots as they
     are. Where the correction at *T* changes its path so that it is still there at the
     reload, the replay ends it with the region, and it is absent until the server next
     states it: its rows, a move or a claim re-spawn it.
- The rule of the kept facts, which holds each time a frame has been classified: of an entity
  the server's frames no longer have claimed, the newest fact kept at the tick the frame was
  compared at or later is its release or its tombstone. A tombstone the step left out is one
  too, though the hook wrote nothing by it: `State::resolve` makes a fact of it if the map of
  known regions held the entity. At its own tick, or at an older slot that keeps something of
  the entity, it ends the claimed entity, and the replay goes on through step *a*, whose
  document places the entity again as the first run did. At slot *a* it ends what is kept and
  is not compared, so the entity the document placed there stands. `State::keep` asserts the
  rule at every frame, in a build with debug assertions.
- What follows from that rule. A rollback that writes a kept claim goes on to write the
  release or tombstone after it, where that is kept or in the call that compares it. A later
  call's frames are of later ticks, and a fact kept at an older one agrees by then with the
  slot it was written in, so no rollback starts there again and gives the player back an
  entity the server has taken. That needs the sender's rule for `substituted`
  (`crates/net-api/README.md`), since a tick first told as substituted after the call that
  compared a release rolls the world back to before it; and it needs a claim the world can
  take. One whose component bytes are no value of the component
  (`lactose_reflect::TypeInfo::validate`) is refused by the world each time it is written
  and so agrees with no slot: every later call rolls back to it, and a release compared at
  its own tick by an earlier call is not written again. Neither the hook nor the predictor
  checks the bytes beyond their length. It is the receiver's duty: it refuses the packet
  that carries them (`crates/net-host/README.md`, "The receiver stages a packet whole or not
  at all").
- A fact matches when the record of the slot it is compared at agrees: the entity
  present with `ClaimedBy` (absent, for a tombstone; absent from the record, for a
  release: the record holds the claimed entities alone, so a released entity present
  unclaimed and one absent read alike, and the hook's next frames treat both as a
  proxy; a re-simulated tick asks the world itself of a tombstone of an entity the player
  had claimed, since a replay claims nothing and the entity a kept claim's slot ends may
  stand there as the proxy a document placed, which a `Left` tombstone naming its region
  does not take), in that region, with that component present (absent, for a removal) and equal field by field, and, for a
  claimed spawn or a frame's exact rows, with no recorded component the fact does not
  name: one is a mismatch with no field, as a missing component is. Fields are
  compared over every field with an ID in the component's schema, by canonical bytes: an
  integer, `bool`, enum, identity newtype, entity reference or asset reference as its
  memory bytes (storage holds origin keys on both machines, so a reference compares as
  bytes), and a scalar leaf (`FieldKind::Scalar` with `lactose_math`'s tag, at any depth
  of a `#[value]` struct or array) by its canonical bits, so one NaN is one value and
  negative zero is its own. Full precision, with one exception: a `Transform` or
  `Velocity` whose canonical bytes differ still agrees, for an entity whose `RigidBody`
  is `Dynamic` at slot *T* or at slot *T* - 1 (the fact's `RigidBody` if the frame
  carries one, else the record's; *T* alone when the record has no slot *T* - 1 for the
  entity), when every scalar leaf is within the predictor's `PredictionTolerance` for its
  kind (translation, rotation, linear, angular), since the physics solver holds state the
  rows do not carry and the client's solver reached its state by another path
  (architecture section 16, D124); a NaN leaf agrees with an equal NaN and with nothing
  else. Every other field, the rows of kinematic and fixed bodies included, agrees only by
  canonical bytes, since the same build on the same bytes produces the same bits.
  `Teleported` of a claimed entity is the client's own no-interpolate flag: never
  recorded, never compared, never written. The tolerance decides whether the frame makes
  a correction point and nothing else: a rollback writes every fact at *k*, the absorbed
  ones included. A field within tolerance that is not bit-equal is counted in
  `PredictionStats::absorbed`, with the largest difference per kind as canonical bits, and
  is not a mismatch. A row whose length is not the registry's element size for its
  component, or whose component the registry lacks or holds as unreplicated, is a defect
  of the sender: logged, skipped; an exact row of a replicated transient component is not
  a defect and is skipped silently ("The ring" above).
- Why `Teleported` is outside the record: a corrected `Transform` reaches the backend as
  a placement, which the write-back reports as a teleport at the client's tick while the
  server's flag is unchanged, so comparing it would correct every correction again a
  frame later. An exact row of it is skipped without a log, a whole-entity statement
  neither names nor removes it, and an entity a correction re-spawns gets every other
  component of its fact. Which components a comparison reads and which a correction
  writes are each decided in one private function (`compare` in `src/compare.rs`, with
  the tolerance, and `writes` in `src/fact.rs`).
- What this crate relies on from `lactose-net-host` (D121; `crates/net-host/README.md`,
  "Interest and the packer" and "Handles and packets"): an entity the receiving player has
  claimed is sent whole in every packet that carries it, and the receiver stages a packet
  whole or drops it whole, so a delta frame that holds an exact row of a claimed entity
  holds every replicated component the server's entity has at *T*. The comparison above
  reads a frame's exact rows for a claimed entity as its whole component set because of
  this sentence, and a partial send would strip the entity of a component the server has
  until the next frame re-adds it (`RigidBody` among them: the backend would drop and
  recreate the body). net-host's implementation holds it by test; net-api's "The staged
  frame" should state it.
- Substitution (architecture section 9.2; `crates/input/README.md`, "Redundancy and
  substitution"), in ascending input tick, substitutions and repairs together: a
  substituted tick *t* replaces the ring's sample for *t* with the sample of slot *t* − 1
  (as replaced, if that tick was substituted too) through `PlayerInput::substitute`, and
  *t* − 1 is a correction point with cause `Substituted` (unless the replacement equals
  the sample, below). For every input tick *u* that is
  not substituted and whose *u* − 1 is, once a frame with *T* at or after *u* has been
  processed, the ring's sample for *u* becomes its own sample through
  `PlayerInput::after_substitute` with slot *u* − 1's sample as replaced, and *u* − 1 is a
  correction point with cause `Repaired` (unless the replacement equals the sample,
  below); a frame spans every tick since the previous
  frame, so *u* is found by the tick, never by the frame. A due repair of a *u* already
  substituted (first reported before *u* − 1, which net-api's rule excludes) substitutes
  *u* again instead, continuing *u* − 1's sample as replaced, with cause `Substituted`,
  and the repair of *u* + 1 is due in its turn. A substitution or repair at a tick at or
  before the newest restart (a full frame's or `resync`'s: `Ring::rebuilt_at` while the
  ring holds it, remembered as long as a repeat is, below) is skipped, as the frame's
  facts are, and a
  repair whose *u* − 1 substitution was skipped (by that rule, or because its frame was
  popped before the call's newest full frame) is skipped too; otherwise one whose *t* − 1
  is before the horizon is `TooOld`. `lactose-net`'s sender names a tick for 32 ticks and
  no longer (`SUBSTITUTED_WINDOW_TICKS`), so the oldest point a first report asks for is 32
  ticks before its frame's tick: a ring of sixty holds it while the newest tick is up to 27
  past the frame's, and a shallower ring, or a longer lead, answers `TooOld` as before. The
  client's own redundancy window is `net`'s and is not touched.
- A replacement equal to the ring's sample byte for byte is no correction point: the
  substitute of a sample that continues the one before it with no edge (`moving(1)` with
  no action held), or the repair of a sample whose edges already match the substitute
  before it. Slot *t* already ran that sample, so the replacement is no reason to roll
  back; a fact the tolerance absorbed stays absorbed, as without it (a rollback from
  *t* − 1 would write every fact at *t* − 1, the absorbed ones included). None is made,
  and `Reconciled` reports no correction and no re-simulated tick on its account. The tick
  is still acted on: a substitution is counted in `PredictionStats::substitutions`,
  remembered as a repeat is (below), and arms the repair after it, and the sample's
  `PlayerSample::substituted` mark is written as for any replacement. That mark changes
  no tick by `lactose-sim`'s rule for `InputApplier`: of the entry, what `apply` writes
  depends on `sample` and `input_tick` alone, never on the mark, which is the journal's. A rollback from another
  point re-simulates the tick with its unchanged sample, and a later replacement of the same tick (a re-substitution once
  *t* − 1 has changed, a repair armed again) is judged by its own bytes. Equality is
  known only while the ring holds slot *t* − 1: this crate keeps no sample past its slot
  (the client's redundancy window is `net`'s, eight ticks; the packet record is
  `net-host`'s, outside the boundary), so a substitution or repair whose *t* − 1 is
  before the horizon is `TooOld` whatever its bytes.
- A repeated report is skipped, with no correction point, no count and no repair armed
  again: a tick a call already acted on as substituted, in an earlier frame of the same
  call or in an earlier call. The predictor remembers those ticks in its own state, not
  in the ring: each while the ring holds its slot or for ten seconds of ticks after it
  (`10 * TICK_RATE_HZ`), whichever is longer. A full frame and `resync` forget them all,
  since their restart is at or after each and skips the repeats; the restart is
  remembered as long. The check comes before the horizon, so a repeat whose slots have
  left the ring is skipped, not `TooOld`. The window does not depend on the depth, which
  `app` sizes by CPU: the server repeats a substitution in every packet until it sees one
  of them acknowledged, and for 32 ticks at the most (`SUBSTITUTED_WINDOW_TICKS`;
  `crates/net-api/README.md`, "The staged frame"), and the client acknowledges every
  packet it stages, so the repeats end about a round trip plus the client's send interval
  after the first, and 32 ticks after the tick, well inside the window, while every packet
  from the client is lost. A repeat later than the window is none of that sender's: once
  its slot has left the ring, it reads as a first report and is `TooOld`: a resync, never
  a rollback. A repeat that rolled back
  again would re-simulate, without them, the claims and releases an earlier call
  reconciled after *t* − 1, which a re-simulated tick never re-applies (the hook, item 2)
  and no later frame restates: a release lost so leaves the entity claimed, and the
  server's proxy rows of it skipped as a sender's defect, until a full frame (review r2
  of the proxy region, P1). A first report is held to the same bound by net-api's rule,
  which the wire's form lets a sender keep whatever it owes and `lactose-net`'s receiver
  holds each frame to (`crates/net/README.md`, "The receiver"): it is in the first frame
  accepted at or after its tick or in none, so every frame an earlier call
  reconciled that carries an entity fact is for a tick before *t* (a frame of region
  changes alone carries none, and a report at or before a full frame's restart is
  skipped), and slot *t* − 1, the point, holds what their claim changes made. Every other
  point of a later call does too: its frames are for later ticks than an earlier call's,
  a repair of *u* is due with the first frame at or after *u*, which no earlier call
  reconciled, a re-substitution of *u* comes in the frame that first reports *u* − 1,
  whose point is older, and kept facts are written again by every rollback.
- The rollback. The correction point *k* is the oldest tick over the call's frames at
  which a fact does not match, or the tick before one whose sample a replacement changed.
  Then, in this order:
  1. `World::restore` of slot *k*, then `physics_api::restore` of its physics snapshot at
     the same tick (skipped for a slot taken without one).
  2. Every fact at *k* is written, stamped, the absorbed ones included, of the components
     the record holds alone (`Teleported` excepted, and a transient component's value): a
     component's bytes through `World::insert_erased`, which adds the component if the
     row lacks it and stamps the row when the bytes differ; a missing entity through
     `World::spawn_erased` with every component and `ClaimedBy` (`StreamingAnchor` too
     for the local player's entity); a tombstoned one despawned and a moved one moved,
     each alone (`World::despawn_alone`, `World::move_alone_to_region`: the server states
     every entity of an owned tree by a fact or a proxy entry of its own; D141);
     an entity a claimed spawn or a frame's exact rows state left with the transient
     components stated, zeroed where one is added ("What a row built from the stream
     has"; D141); a
     claim inserted, or removed with the entity moved where the releasing spawn has it,
     its components written and its `StagedRegion` set to where that left it (what the
     hook's release did in the predicted tick; the move holds the entity where the server
     released it through the re-simulated ticks before the releasing frame is re-popped,
     so a region change replayed between takes it along, and that frame's upsert restates
     it there, since a replay never re-applies the claim change itself); a removed
     component removed,
     and so is every recorded
     component a claimed spawn or the frame's exact rows for the entity do not name,
     through `World::remove_erased`. A component equal to the
     server's is written as `insert_erased` writes an equal value: not at all. Facts are
     written in the order the hook recorded them: frame order, then spawns, moves,
     removals, rows and tombstones, each ascending by key; never in chunk order. A stamp
     is right: a correction is a change of state, the
     server's, and a `Changed<T>` reader in the re-simulated ticks sees it once, as it
     would a server change, so a derived component a prediction system maintains from a
     replicated one (a cache of a position, a dead flag from health) follows the
     correction instead of holding the mispredicted value until the row next changes.
     This reverses D114's "a correction written without recording" for this crate; the
     ECS keeps `ColumnMut::write` without recording for any consumer that wants it.
  3. `physics_api::corrected(world, keys)` with every entity whose rows were written: the
     physics contract this crate keeps for the backend, which makes the next sync push
     the written rows' five columns; with stamped writes the sync's fresh mark after
     `restore` would see the rows anyway, and the backend ignores an equal value.
  4. Slot *k* is taken again, so it holds the corrected state and a later rollback to *k*
     restores it without re-correcting. Its physics part is taken again too, unless slot
     *k* had none: then it stays `None`, since step 1 did not restore the physics and a
     snapshot now would hold the present's solver state under *k*.
  5. Every tick *j* from *k* + 1 to the present is re-simulated: `Simulation::step` with
     slot *j*'s `TickInput`, its `failures` stripped (the first application stamped them)
     and its sample as replaced, the hook replaying slot *j*'s frames; slot *j* taken
     again; and, if a later frame of the call has facts at *j*, those compared there and,
     where one does not match, written as in steps 2 to 4 without a restore, counted as a
     further correction with its own depth. The world ends at the tick it started at.
  6. The horizon is set from the ring's oldest slot.
- `Reconciled::confirmed` is the newest *T* processed; `frames` counts them; `resimulated`
  is the present minus *k*, once, zero without a correction; `corrections` lists every
  correction in tick order, each with the entities whose facts were written (ascending)
  and its `Divergence`: how many entities and fields differed. `PredictionStats`
  accumulates all of it.
- After the frames, a frame queued in the inbox whose tick is after the present means the
  prediction world has fallen behind the server: `ResyncReason::Behind { server, present }`
  with the oldest such tick. A queued frame at or before the present is only waiting for
  the next step (none ran this frame) and means nothing. Clock sync keeps the prediction
  world ahead (section 9.2); this is the backstop. The oldest such tick is
  `StagedInbox::oldest_after(present)`, read after the prediction world's steps, whether
  or not a frame for the present is still queued.
- `Predictor::resync(tick)`: `World::set_tick(tick)` (between runs; it fails during a run
  as `set_tick` does), the ring emptied and a fresh first slot taken at `tick` with
  `Ring::rebuilt_at` set to `tick`, the horizon set there, the record cleared, the hook
  reinstalled over whatever `dyn StagedState` the world holds, the known regions kept
  until the requested full frame replaces them (a tombstone or release drops one
  before), `resyncs` counted. The frames still
  queued in the inbox (the ones that made a `Behind`) are then from the band before the
  restart (rule 2): reconciled at the restart's slot with their exact rows dropped, not
  `TooOld`, so one resync is one resync and a tombstone, claim or release among them is
  not lost. `app` then requests a full frame, which rebuilds the world through
  the inbox and the `TickInput` as any full frame does; until it arrives the world predicts
  from what it has. A `Behind` or `Divergence` resync keeps the inbox. A re-join (a new
  `JoinAccepted`) also resets it: `app` drops the old session's frames not yet pushed and
  calls `StagedInbox::reset` through `predictor.simulation_mut().world_mut()` beside the
  resync (`lactose-net-api`).
- The ECS asks this crate to despawn a `Net` entity a restore revives, one live at the
  snapshot and despawned before a bind to its key (`crates/ecs/README.md`, "Snapshots and
  bulk copy"). It cannot arise here: a spawn's key is `StagedSpawn::key`, the origin key,
  so an entity with a predicted origin is never live under its `Net` key and no bind can
  name a live `Net` entity. The replay of the frame that tombstoned the entity despawns
  it again regardless.
- Rapier's internal solver state is not corrected (section 9.4), so a corrected dynamic
  body's rows differ from the server's by rounding for as long as it is in contact: a body
  on static geometry or pushing one crate by up to 7.5e-4 m and 5.3e-3 m/s, which the
  tolerance absorbs (one correction per misprediction against 8 to 200 without it); claimed
  bodies in contact with each other by whole outcomes, so a three-crate stack of claimed
  crates was corrected 7 to 16 times in 200 frames after a misprediction while it moved,
  22 to 35 times in 167 frames after a claim mid-bump, and once at rest (D124). Writing
  every fact at *k*, the absorbed ones included, is what makes those corrections converge.
  The spike records the corrections and the largest absorbed difference per kind, and
  milestone 4 re-sets the defaults from them; `net`'s claim policy claims a thrown object
  with its throw and releases it at rest.
- The two ends hold different solver histories after a late join or a resync, since a full
  frame carries rows and no solver state. The backend keeps one part of that history out of
  its results (D203): which of two colliders is first in their pair, and which of a step's new
  pairs comes first, follow their keys, with what stands first, and not the order a world met
  them in (`crates/physics-rapier/README.md`, "The order of a pair"). That keeps the two ends
  near each other and does not make them equal. It rests on a key naming one body on both
  ends, which a spawn's origin key does too (above). Two gaps of the rule reach a client. A
  kinematic body goes by its key and does not stand, and the prediction world holds every body
  no claim covers as a kinematic one, but for a `Fixed` row, which stands on both ends. And a
  body changed between fixed and dynamic keeps its pairs' order until they part. Where the keys
  fall that way the contact is remembered in the frame of the body that moves, or the two ends
  order the pair differently, and a claimed body in it can be corrected for as long as the two
  touch. What still counts ten corrections or more in ten minutes in some runs, a walk
  at one or two metres a second, a join pressed along a standing box and pushed crates, is
  counted by `crates/app/tests/spike/departure/order.rs`.

**Physics** (`crates/physics-api/README.md`, "Snapshot and restore")

- Every slot's physics snapshot is taken right after its world snapshot, between runs;
  every restore is `World::restore` then `physics_api::restore` at the same tick, the
  world first; every correction's row writes are followed by `physics_api::corrected`
  with the keys of every entity whose rows were written, before the next step. A
  re-simulated tick's sync then makes the calls the first run's did, apart from what the
  correction adds. A world without `Physics` at `Predictor::new` skips all three.
- A proxy's position for a tick is written by the hook at the sync point (item 5 above)
  and pushed by the physics sync as a kinematic sweep, or as a placing for a `Fixed` row; a
  claimed entity's correction is pushed by the sync with no sweep.
- A region's collision in a rollback (D174) changes nothing of this crate's surface: a
  slot's two snapshots carry the region's table, which is handles, and the backend's
  copy, which holds each bound mesh by a clone of its `Arc`; `World::restore` then
  `physics_api::restore` put back what the slot held, across a region's unload or its
  collision's reload, with no bind, no table read and no build
  (`crates/physics-api/README.md`, "A region's collision").
  `a_rollback_over_a_region_collision_restores_no_mesh` in `tests/physics.rs` holds it,
  over the physics test backend and its test builder: a rollback across a reload and
  across an unload calls the builder no more, leaves each mesh's holders
  (`conformance::holders`, read between ticks on the driving thread) what the contract
  states, makes no `bind_collision` or `unbind_collision` call of its own, and
  re-simulates to the hashes of the first run. Beside it,
  `a_wrapped_backend_binds_a_region_collision_and_rolls_it_back`, over the tests' wrapper
  `Flaky`, which forwards `bind_collision`, `unbind_collision`, `copy` and `restore_copy`,
  binds through the wrapper, unloads, and rolls back across the unload: a backend that
  wraps another forwards the four, or a region's collision is refused through it.

**Inputs and re-simulation** (architecture sections 5.1, 9.2 and 11; `crates/input/
README.md`, "The applier")

- `step`'s `TickInput` must carry `inputs[local.player]` whose `input_tick` is the tick
  the step runs (`Predictor::tick() + 1`); otherwise `InvalidData` with the predictor
  handed back, since the input tick is what gives a predicted spawn the key the server
  derives (`crates/ecs/README.md`, "Keys"). The sample is written by the world's input
  applier (`PlayerInputApplier`, installed by `app`), inside the tick, before the hook.
- A re-simulated tick re-passes the ring's `TickInput` to `Simulation::step`: the same
  sample bytes through the same applier, the same region bundles (an `Arc` each), the same
  time scale, with `failures` stripped. The prediction world's lifecycle outputs have one
  owner, `app` (`crates/app/README.md`, "The client's frame", step 5), never this crate:
  it takes the load failures and the asset failures through
  `simulation_mut().lifecycle_mut()` once per frame, after `reconcile`. The ring never
  replays an asset failure, but it re-passes a recorded bundle, so a bundle the lifecycle
  refused is refused again at each re-simulation of its tick, and one it loaded can be
  refused there when a correction made live an entity its overlay holds: `app` reports a
  refusal unless it reported that tick and region since the ring last restarted, and resyncs
  the content, which restarts the ring after it.
- A rollback's re-simulation runs to the present in the `reconcile` that detects it,
  always: a world left at an older tick would be extracted and presented there. Its length
  is bounded by the ring depth, and it does not count against the catch-up cap of
  sections 5.1 and 11 (D122 amends them): a correction costs the client no ticks of lead
  while the depth times the per-tick cost `app` measured fits the frame's re-simulation
  budget, which is what `set_depth` is for. `DEFAULT_DEPTH` is a placeholder, not a sized
  value: with a depth `app` has not sized, a rollback to the oldest slot can overrun the
  frame, and the ticks the pacer then finds due are catch-up under the cap. Sharing the
  cap would cost lead on every correction, since a correction's depth is about a round
  trip plus margin, more than the cap at 100 ms, and the convergence storm above corrects
  on consecutive frames; the lead would decay to a world resync faster than clock sync's
  three percent could restore it. `TickPacer::poll` therefore takes no re-simulation
  ticks, and `TickBudget::behind` keeps its meaning: catch-up alone owed more than the
  cap, a clock resync (`TickPacer::resync`), never a world resync.

**Presentation** (architecture sections 5.3, 9.4 and 10)

- The ECS keeps the delivered presentation-event keys across a restore and prunes them
  below the horizon this crate sets; a re-emission in a re-simulated tick is not delivered
  again and a delivered key whose tick was re-simulated without re-emitting it is reported
  cancelled (`crates/ecs/README.md`, "Commands and events"). `app` takes
  `World::take_present_events` after `reconcile` and `passes`, once per frame, and hands
  the batch to the prediction world's `ExtractState::publish`
  (`lactose_present_api::extract_state`), which delivers it to presentation with the
  snapshot the pass wrote: `emitted` to play, `cancelled` to stop.
- A correction's `entities` and `Divergence` go to presentation beside the batch, for the
  visual blend of a corrected entity's jump; a predicted interaction with a proxy is
  presented tentatively until the frame that confirms it (section 9.4), which is the first
  `Reconciled::confirmed` at or after its tick without a correction naming the entity.
- Extract runs on the prediction world through `passes`, after `reconcile`. A restore
  starts a new epoch, so extract's mark is stale after a rollback and its next pass is a
  full one; a correction is stamped besides, so extract sees it either way. A full pass
  in a prediction world writes the claimed rows again and marks no cut, unless its tick is
  earlier than the one shown. `reconcile` runs every frame and ticks are fewer than
  frames, so a rollback usually lands in a frame with no step, and its pass is of the tick
  already shown: there the published snapshot of that tick is replaced, and the render
  side draws each row the pass writes from the placement it held when the tick began, so
  the local player is drawn from the state at the tick before to where the corrected run
  puts it, over what is left of the tick, also after a teleport the tick showed at once
  (`crates/present-api/README.md`, "What the sink keeps" and "Events and publication"). A
  `resync` to a tick earlier than the one shown makes the next pass flag every row and
  publish a cut, and the render side drop the placements it draws a tick from, so a
  rollback at that tick before the next step is shown at once as well; one to the tick
  shown or a later one changes no row and is drawn as a rollback. The prediction world's
  claimed entities, the rows with `ClaimedBy`, are its extract set and shadow the
  replicated world's copies for extract and the render slot table (section 5.3).

**The build check** (D121; architecture section 9.4)

- `prediction_may_name(info)` is the rule: a component a prediction-world system may name
  is replicated, transient or derived; a persistent component that is not replicated is
  refused, because the server never sends it, no correction ever touches it, and a
  prediction system reading it diverges silently. `OwnedBy` and `PredictedOrigin` are
  persistent and not replicated, so a prediction system naming either is refused; a game
  that needs ownership in the prediction world needs `OwnedBy` replicated, an ECS item.
- `check_prediction_reads(registry, systems)` applies it to every descriptor whose `worlds`
  include the prediction world, over every component its access table and its finalize's
  access table name (`&T`, `Mut<T>`, `Option<&T>`, `Option<Mut<T>>`, `With<T>`,
  `Without<T>`, `Changed<T>`, `writes = [T]`), and fails with `InvalidData` naming the
  first system and component that break it, or a component the registry lacks. An
  exclusive system reads anything through `&mut World`, which no table shows, so one whose
  `worlds` include the prediction world must have its `SystemDescriptor::key` in
  `EXCLUSIVE_SYSTEMS` or it is refused by name. The list is the engine's exclusive
  systems that run there, each reviewed for what it reads: `sim::begin_tick`,
  `sim::apply_frame_regions`, `sim::apply_sessions`, `sim::apply_inputs`,
  `sim::apply_staged_state` and `sim::apply_region_policy` (`crates/sim/README.md`, "The
  input sync point"), `input::player_input_writer`, `physics_api::sync`,
  `physics_api::write_back` and `present::extract`, `lactose-present-api`'s pass system,
  which takes the world by shared reference and writes nothing to it
  (`crates/present-api/README.md`, "Extract"). A key is the xxh64 of the declared name,
  which the schedule
  rejects a collision of, so a look-alike system in a listed set passes nothing; an
  engine crate that adds or renames one changes the list in the same commit, and a game
  crate never runs an exclusive system in the prediction world. Test-support scenes are
  not shipped and are not listed: `physics-api`'s conformance scene has an exclusive
  `input_tick` system, and a test of this crate that builds that scene does not run the
  check. A system whose `worlds` exclude the prediction world is not judged.
- It runs at the prediction world's build: `app` hands it to the builder through
  `SimulationBuilder::check`, which runs it after the registration functions and before
  the schedules prepare, so a refused system is a build error with that error. It
  cannot live in `lactose-ecs`'s schedule (the ECS has no persistence policy to read) or
  in `xtask` (the rule needs the parameter types resolved).
- Not judged: resources. A world resource is `derived` by `sim`'s build rule. A region
  resource is corrected only by the relevance message (replicated resources are not
  gathered), so a prediction system reading a persistent region resource the server
  mutates diverges; that is a `net` item for milestone 4, named in "Not in this crate
  yet".

**What the spike records** (architecture section 22, milestone 1)

- Correction rate: `PredictionStats::corrections` differenced over the time `app`
  measures, or over `frames_reconciled`.
- Rollback cost per tick: the time `app` measures around `reconcile`, divided by
  `Reconciled::resimulated`, for the calls where it is not zero.
- Divergence: `Correction::divergence` per correction, `PredictionStats::{mismatched_fields,
  mismatched_entities, deepest_correction}` over the run.
- Snapshot cost: `Ring::bytes` and `slot_bytes` for the size; the time from
  `tests/cost.rs` and the backend lane's run ("The ring" above).
- Substitutions, unechoed spawns and slots without physics: their counters, which the
  milestone 4 threshold reads beside the correction rate.
- What the tolerance absorbed: `PredictionStats::absorbed`, the fields and the largest
  difference per kind, under the tolerance `app` set (`PredictionTolerance::DEFAULT` from
  `Predictor::new`; `set_tolerance` between runs applies from the next `reconcile`). Each
  frame's facts count once, at their last comparison: a tick a rollback re-simulates
  counts against its re-simulated slot.

## Not in this crate yet

- `JoinAccepted::entity`, in `lactose-net-host`, so `app` learns the player's entity from
  the server rather than from the game; proposed in D122, with the control message that
  carries a changed entity at milestone 4.
- Forwarding nearby players' inputs into the prediction world (section 9.4, "later"): the
  same `PlayerSample` per player in the `TickInput`; nothing here changes.
- The tolerance's defaults re-set from the spike's `absorbed` figures, and `net`'s release of
  a thrown object at rest: milestone 4. The scalar decision re-sets none: the scalar stays
  64-bit, the width the defaults were set under (D146).
- Region resources corrected per tick, and `OwnedBy` replicated: `net`'s and the ECS's,
  milestone 4; until then a prediction system that reads one the server mutates is the
  game's hazard, and one that names `OwnedBy` is refused.
- A predicted cascade over stale edges. The hook and the corrections follow no `OwnedBy`
  edge (D141), but a prediction system's own `Commands::despawn` or
  `Commands::move_to_region` of a claimed owner takes, at command apply, what the
  prediction world's edges say the owner owns: a region document's, as old as the
  document, and those predicted commands wrote. So it takes a proxy the server released
  after the document, which no fact restores (the proxy is gone from the prediction world,
  or resides in a region the frames never placed it in, until a whole send or a full
  frame), and it misses an entity the server gave the owner since, which the server's own
  entry then corrects or applies. An owner the hook despawned alone and that returns, by
  a re-entry spawn or a region's next document, owns again what a stale edge says it owns:
  `World::owned_by` lists by the stored key, which a returning owner spawns under (a bound
  owner's is its predicted origin, which the spawn carries), so the tombstone does not end
  the hazard, whatever the ring's depth. Decided with a replicated `OwnedBy`, before a game
  predicts an owner's despawn or region move (`docs/verification.md`). The one candidate
  known is the ECS's: in a prediction world the cascade stops at an entity the local player
  has not claimed, since a proxy is the server's to destroy or move. That is a switch on
  the world's kind at command apply, so taking it would reverse, for the predicted path,
  D141's rule that `Commands::despawn` means one thing in both worlds; no candidate without
  a switch is known, since stopping at unclaimed entities in every kind would change what
  a server's despawn takes.
- Transient presence in the record. A difference in presence alone is no correction point,
  and never causes one ("What a row built from the stream has"): a claimed entity's
  transient components change on the client only where a full frame, a claim or a
  correction writes a statement, so a `[server]`-only system that adds or removes one is
  not followed until a full frame, or a correction something recorded causes, while the
  entity stays claimed. Presence in the record, compared like a component's presence, is
  the fix
  if a game needs it. Applying a statement at once in a predicted tick is ruled out: the
  frame is for an older server tick than the tick that pops it, and it would put that
  tick's presence on a newer predicted state.
- The visual blend of a correction: presentation's, milestone 2, from `Correction`.
- The lag-compensation tick the client saw: a field of the input sample's schema version 2
  at milestone 4; nothing here.
- Copy-on-write snapshots: not built (D139). The cap on what a prediction world holds as rows,
  64 fixed colliders and proxies together, is a content rule nothing enforces (architecture
  section 10). For cooked scenery a region's collision replaces it (D174).
- `StagedRegion` on a region load's rows before the server names the region: the hook
  does not stamp them, and a `Left` tombstone of such a row is settled by where it resides
  ("Where the frames placed each proxy", the accepted case).

## Proof for milestone 1

Each row is held by the tests named; the comparison's golden cases are unit tests in
`src/compare.rs`, the rest integration tests in `tests/`.

| What | How |
|---|---|
| The ring (`tests/ring.rs`, `tests/resync.rs`, `tests/physics.rs`) | Under three layouts (production, one row and three rows a chunk) and one to four workers: a prediction world rolled back to each slot in turn by a substitution that changes the sample's yaw alone, which no system of the test reads, and re-simulated with the ring's inputs hashes equal to the straight run after every rollback; the slot's record equals the claimed entities' replicated rows read back through `get_erased`, plus the applied frames' payload; `oldest` and `newest` track the depth; `set_depth` drops and moves the horizon; a frame older than the ring is `TooOld` and nothing changed; a slot taken without physics restores the world alone, is counted, and keeps no physics part when taken again |
| The comparison (`src/compare.rs`, `tests/corrections.rs`, `tests/claims.rs`, `tests/physics.rs`) | Golden cases over a component with a nested struct of scalars, a scalar, an array of scalars, an integer, a `bool` and padding: equal bytes match; each field kind differing is one field, wherever inside it; a scalar leaf's NaN with another payload matches, negative zero does not; padding is not compared; a wrong row length is skipped; `Teleported` is never compared. Over a world: a missing component, entity, region or claim is a mismatch with no field; a fact is compared at slot `T`, and one whose region neither slot `T` nor the slot of the tick it was popped at holds is skipped, whether or not it follows kept facts, a present entity left in its region and a claimed spawn's components still corrected for an entity the slot records; a recorded component a frame's exact rows or a claimed spawn do not name is a mismatch, removed by one correction, and a frame with no row of the entity removes nothing; a transient replicated component's exact row is neither compared nor written, and the hook writes a proxy's; a dynamic body's `Transform` within tolerance agrees and the frame makes no correction, one past it is a mismatch, a kinematic body's agrees by bytes only, a body dynamic at *T* - 1 and kinematic at *T* takes the tolerance, one with no slot *T* - 1 is judged at *T*, a NaN leaf agrees with an equal NaN only, `Teleported` differing is not a mismatch and is not written at a correction, a rollback writes the absorbed facts too (the physics test backend records the pushes), and `absorbed` holds the largest absorbed difference per kind |
| Corrections (`tests/corrections.rs`, `tests/physics.rs`) | A claimed entity whose frame differs is corrected at its tick, stamped, and the re-simulated ticks hash equal to a run that had the server's rows from that tick on, under three layouts; a `Changed`-driven derived cache follows the correction; the backend received pushes for the written key alone (the physics test backend records calls); a corrected `Transform` and the server's unchanged `Teleported` make no second correction; a despawned-too-early entity is re-spawned in its last known region; two frames with facts at two ticks correct once at the older and once at the newer with the right depths; facts are written in frame order under every layout; a rollback that fails part way counts the corrections it made |
| Substitution (`tests/substitution.rs`, `tests/physics.rs`) | A substituted tick replaces the sample and re-simulates from the tick before; the repair of the first unsubstituted tick after it is found by tick in a later call; both counted; a substitution at or before the restart is skipped, as is one in a frame popped before the call's newest full frame, each with the repair that depended on it, and one before the horizon is `TooOld`; two consecutive substitutions continue the replaced sample; the re-simulated world equals a run that had the substitute from the start; a report repeated in three frames of one call and again in the next is one substitution, one rollback and one repair, and a repeat whose previous tick left the ring is skipped, not `TooOld`; a claim and a release reconciled in a call before a repeat of a substitution reported first at or before their frame survive it, the released entity following the server's proxy rows (q1, q2 and q4 of review r2 of the proxy region, each under net-api's rule); a repeat after its own slot left the ring, or after a full frame whose restart left it, is skipped, for ten seconds of ticks after its tick and, at a depth above that, while the ring holds its slot, and one later, with its slot gone, is `TooOld` (s3, s4 and s8 of review r1 of the repeated report); a repaired tick first reported after a frame of region changes alone is a first report, across calls and in one call (s1, s2); a substitution of *t* − 1 first reported after *t*'s substitutes *t* again and arms the repair after it again, and the world equals a run of the server's inputs (s6); a substitution at or before a resync's restart, a repeat of one acted on before it included, is skipped, after the restart's slot left the ring too; a substitution whose substitute equals the sample, and a repair equal to its own sample in a later call, re-simulate nothing (`Reconciled::resimulated` and the change in `PredictionStats::ticks_resimulated` both zero) and change no hash, the substitution counted and its repeat skipped; such a substitution substituted again once the tick before it changes (outside net-api's rule) is acted on, and the world equals a run of the server's inputs; an equal repair whose previous slot has left the ring is `TooOld` with nothing changed (s3 of review r1 of the repeated report); an equal substitution at the tick after a fact the tolerance absorbed leaves that fact absorbed, nothing pushed to the backend; the applier writes the same world for a run of samples marked substituted as for the same run unmarked |
| The hook (`tests/hook.rs`, `tests/claims.rs`, `tests/physics.rs`, `tests/regions.rs`, `tests/logs.rs`, `tests/check.rs`) | Frames applied in the stated order: proxies spawned, moved, upserted, removed, tombstoned, a `Left` tombstone of a proxy residing in the region it names and placed there by the frames skipped and one naming another region applied, a proxy kept so despawned by the entity's later tombstone, `Left` or `Destroyed`, and replayed by a re-simulation; a proxy a prediction system kicked into another region (a `[server, prediction]` kernel's `Commands::move_to_region` on an input edge) despawned by a `Left` tombstone naming that region while one the frames placed there is kept, the same after a rollback through the kick and the tombstone, hash for hash with the straight run; a proxy no frame placed settled by where it resides; a frame's move the world refused leaving a cooked row placed where it stayed, so a `Left` naming that region keeps it with its unreplicated `Diary` through the re-entry spawn while one naming the refused region despawns it; `StagedRegion` following the join frame's spawn, a move, an upsert and a release, the release's placement and move surviving the correction a rollback makes of it, and absent from a claimed entity; the release's correction holding the released entity where the server released it through the re-simulated ticks, an unload of that region replayed between the release's tick and the tick the frame was popped at taking the entity, hash for hash with a run that had the release before the unload; a prediction world built without `register_types` refused by `Predictor::new` with `NotFound` naming the function; a proxy's `Transform` written for the tick and swept by the sync; a full frame rebuilds, resets the ring, inserts the claim and the anchor, and the first frame at or after the rebuild tick corrects once; a claimed entity's rows are not written by the hook; a defect row is skipped; an unechoed predicted spawn is despawned at the frame after its input tick and not at that tick's frame, and a late echo spawns it at once and is corrected at its tick; a claimed spawn it applies to a key that is not live carries neither `Teleported` nor a transient component's value, its replicated transient component present and zeroed; a claim of a live proxy into a region the world lacks is not applied, before or after a rollback, while one into a loaded region survives it; an entry the world refuses, a spawn's component that is not a replicated one and a statement's key that is not a transient unreplicated component each warn once, not again when rollbacks replay its tick, which log a skipped component at debug, and an exact row behind a claim the step left out does not warn, while one behind a later claim and its release does, and rows of a region loaded again and gone warn that it is gone, not that no slot held it (`tests/logs.rs`); a claim followed in the same reconciliation window by a tombstone, a move or a row, and a release followed by a move or a removal, end as they do across two windows, hash for hash, and an entity released so follows the server's proxy rows; the local entity carries its claim and anchor and `set_local` moves them; `player_entity` resolves; a hook replaced through `simulation_mut` fails the next step with the predictor kept |
| A step that pops several frames (`tests/steps.rs`; D200) | Frames for three ticks popped in one step and in three leave the same entities, rows and claims, after that step, after a later frame and 36 ticks on, for a proxy and for a claimed entity: a full frame that places an entity in a region, the region's leave and its return from a newer document that lacks it; a delta frame's spawn before the same two, with a rollback through the step that popped them, whose re-simulated tick leaves the spawn out as its first run did; and an older frame's rows, removal or tombstone of an entity the newer document places, through the same rollback; and a full frame that places an entity, its end (its region leaves, or a tombstone where the full frame claimed it) and its return as a proxy in another region: with a correction at the slot the full frame restarted the ring at and without one, the proxy is live with the components of its last spawn alone. A claim, a move and a frame's rows of a tick before the client's step that reloaded their region, popped after it, hold in the region that step loaded, and so do a removal, a release and the rows that follow, after a rollback through that step too, whether the region left and returned in one step or in two, once or twice, in the step that popped the statement, or with the load at the slot after the statement's or at that slot itself; a statement of a region loaded again and gone again raises nothing. Where the player's own entity or another claimed one had left the region before its reload, or entered it after, a claim, a move, rows, a removal and a release of a tick before the reload, agreeing with the slot or not, make the corrections and leave the state, step by step, of a run whose region was never reloaded; and what is stated of an entity in a region the client had it enter only after the reload holds there. An entity released in a step and then destroyed, left, moved, written, stripped of a component, raised again or claimed again by a later frame of it is what those frames made of it, with a correction of an older tick in the same call, without one and in a later call, and behind a full frame of the step too, whether that frame or a later one claimed it. An entity the server handed through two regions, loaded in two steps, and then released, or ended and raised, in the second is a proxy, or gone, after a later call corrects a tick before both, and takes its next row as one. A release ends the claim the server's frames stated though the hook found nothing claimed: behind a full frame whose claim the step left out, a removal beside the release takes nothing from the proxy a later frame of the step wrote (seed 453 of `lactose-net-host`'s closed loop), and an entity the prediction world despawned too early, stated once more and then released in one step, ends a proxy, as in two; a release in the last frame of a step whose earlier frame is corrected stands, for a client with no lead (seed 738); a tombstone the step left out ends the claim it was of, and rows of the key raise nothing after the proxy a document placed for it has gone; and exact rows of a tick before a document the step refused, for a region it had loaded, are compared at their own tick. An entity a document placed, its claim and its tombstone popped in one step or three, the client having despawned it first or not, is gone after a correction of another entity replays the slot the claim is kept at, and after a later call replays it again. A claim kept at an earlier step ends with a tombstone the step left out: where the client's own crossing took the entity into the region the tombstone names, which returns in that step from a document that has the entity, where the document behind the tombstone is one the step refused, and where a correction takes the entity out of the claim's region before that region ends. The echo of the player's own spawn into a region a later frame of the step takes out binds the entity and does not end it as unechoed, and a frame a step ends the same |
| Resync (`tests/resync.rs`) | A frame left in the inbox after the steps with a tick after the present is `Behind`, one at or before it is not; `resync` empties the ring, sets the tick, the horizon and `rebuilt_at`, reinstalls the hook over one inserted through `simulation_mut`, keeps the known regions, the queued frames are band frames rather than `TooOld`, and the next full frame rebuilds; a re-join resets the inbox beside it; a full frame replaces the known regions, so an entity whose tombstone was lost is not brought back; a claimed entity's tombstone, claim, release or spawn in the band before the restart is applied by one correction at the restart, a tombstone after the band at its own tick, and a band row alone makes no correction while the first frame at or after the restart corrects once |
| Kept facts (`tests/regions.rs`) | A region the step that pops the frame loads, which slot `T` lacks: a claimed spawn into it is live and agrees, and survives a rollback through the popped tick in the same call and in a later one, with no correction after; a claimed entity moved into it is moved there, and again by a rollback; a swap in one frame destroys the old entity and keeps the new; a later frame for a tick before the load follows the spawn, folded in: its rows correct once at the popped tick and survive a rollback, a removal, a move, a release and a tombstone end as the server has them, and none of them repeats a correction in later calls; a later move for a tick before the load into a region the kept slot lacks and its own popped tick loads is kept at that tick, so a rollback through both writes the spawn at the first and the move at the second, and two such moves of a claimed entity end in the second region, while the same move for a tick after the kept one is compared at its own slot; a band frame's spawn into such a region is kept at the tick it was popped at; what the tolerance absorbed of a kept fact is counted once however often it is compared, and a move folded into it later does not count it again; a move or claimed spawn naming a region neither slot holds is folded in without its region, so a rollback through the kept slot keeps the entity where it was, with the claim's components, and a claim after a kept tombstone does not undo it; a spawn kept at one tick and its move kept at a later one, followed by a tombstone, rows or a release for a tick before both, end as the server has them after a rollback through both |
| Presentation (`tests/presentation.rs`) | A rollback over a tick that emitted an event: the re-emission is not delivered again, an event not re-emitted is cancelled, both in the batch `app` takes after `reconcile`; extract's pass after a rollback is full |
| The check (`tests/check.rs`) | A kernel naming a persistent unreplicated component in a `[server, prediction]` system is refused with its names, `Without<T>` too; the same system `[server]` only passes; transient and derived pass; the finalize's table is judged; an exclusive prediction-world system outside `EXCLUSIVE_SYSTEMS` is refused, one in a set named like an engine's under an unlisted name is refused, and `physics_api::sync` passes by key; the tests' prediction world, physics included, builds with the check |
| Cost (`tests/cost.rs`) | Asserted: a slot's world and physics bytes grow with the statics, its record does not. Measured by an ignored test, run by hand in release: bytes and microseconds of `World::snapshot` and `physics_api::snapshot` for fifty claimed bodies plus 0, 1,000 and 10,000 statics with the test backend, the record's bytes, a predicted tick, and a rollback of seven ticks per re-simulated tick, against the 100 µs budget; the numbers are in D122's addendum |
| SOUR (`tests/sour.rs`) | A prediction scene with the physics test backend, 150 ticks, seventeen frames one to five ticks late with corrections of a claimed entity and a body, proxy rows, and substitutions repaired in the same frame and the next: every step and every reconciliation recorded under a sequence number (a correction changes a predicted tick's hash, so a tick cannot key the record), equal under every mode, ending with the hash of the straight run given the same rows and samples |

## Proof for D141

Each row is a test, by the name given, and the sentence of D141 it holds. The first and
the fifth are the two proofs the milestone 1 plan names, the whole-project review's probes
S3 and S4 as tests; `a_derived_component_is_added_by_its_system` is the second half of the
S4 probe. The test game's join frame (`tests/common/mod.rs`) carries no `Trail`: one that
did hid the gap by sending a derived component as a value.

| Test | What it holds | File |
|---|---|---|
| `a_released_item_survives_its_former_owners_tombstone` | The prediction world loads a region document in which an item is `OwnedBy` an owner, both proxies. The server releases the item, which no frame carries, and destroys the owner: one tombstone, the owner's. After the step the owner is gone and the item is live in its region with every component the document gave it; the server's next row of the item is written; and a rollback through the tombstone's tick ends hash for hash with the straight run. With `World::despawn` in the hook the item is gone and its row skipped | `tests/hook.rs` |
| `a_released_item_stays_when_its_former_owner_moves` | The same document; a frame moves the owner to another loaded region, as a move and again as an upsert naming that region. The owner resides there with its `StagedRegion`; the item resides, and is placed, where it was | `tests/hook.rs` |
| `a_correction_takes_the_one_entity_its_fact_names` | A claimed owner with an owned entity by a document's edge. A tombstone fact of the owner, and in a second run a move fact: the correction despawns or moves the owner alone, and the owned entity is where it was after the re-simulation | `tests/corrections.rs` |
| `an_unechoed_spawn_is_despawned_alone` | A predicted spawn the server never echoes, to which a predicted command gave a proxy: when the acknowledgement passes its input tick the spawn is despawned and counted, and the proxy is live; a second unechoed spawn it owns goes at its own input tick | `tests/hook.rs` |
| `a_claimed_spawn_carries_its_transient_components` | A delta frame's claimed spawn of a key that is not live, with a replicated transient component among its components and a `transient` statement naming an unreplicated one: the row is born with both, zeroed, in the predicted tick, and a `[server, prediction]` kernel that names both runs on it from that tick; after the correction at the frame's tick and the re-simulation the same, and the world hashes equal to a run in which a region document placed the row (D129). With no statement in the frame the row has the replicated one alone and the kernel never runs, which is the gap the statement closes | `tests/claims.rs` |
| `a_late_echo_carries_its_transient_components` | An unechoed predicted spawn despawned at the acknowledgement, then its echo with a statement: spawned at once with the stated components, zeroed, and again by the correction at the echo's tick | `tests/hook.rs` |
| `a_respawn_from_exact_rows_carries_its_transient_components` | A claimed entity the prediction world despawned too early is re-spawned by a frame's exact rows with the frame's statement: the stated components are present, zeroed, and the kernel that names them runs in every re-simulated tick | `tests/corrections.rs` |
| `a_claim_of_a_live_proxy_brings_its_transient_components` | A proxy the stream spawned, which has none, claimed by a spawn with a statement: it has the stated components after the predicted tick, after the correction at the frame's tick and after a later rollback through it; one a region document gave it that the statement does not name is removed; a claim into a region the world lacks changes nothing | `tests/claims.rs` |
| `a_statement_is_exact_and_writes_no_value` | The local player's `PlayerInput`, written by the applier before the hook, has the same bytes after a full frame's upsert and after a correction whose statement names it; an unreplicated transient component the statement does not name is removed and one named and absent inserted zeroed, in ascending key order (the structural log's order under every layout); with no statement none is removed; a replicated transient component a frame's exact rows do not name is removed; a key that is not a transient unreplicated component is skipped and logged; a release leaves all of them | `tests/corrections.rs`; the log in `tests/logs.rs`, `a_statement_key_that_is_not_a_transient_unreplicated_component_warns` |
| `a_difference_in_presence_alone_is_no_correction_point` | A frame whose statement differs from the row only in presence makes no correction and re-simulates nothing, and neither does any later delta frame that differs only so (the limit "What a row built from the stream has" states: a `[server]`-only removal is not followed until a full frame, or a correction something recorded causes); the next frame with a component that differs makes one, after which the entity has the stated components; and in a second run a full frame alone, with nothing recorded differing, leaves the entity with them | `tests/corrections.rs` |
| `a_kept_claimed_spawn_keeps_its_statement_under_rows_that_carry_none` | Exact rows from a frame with no statement, folded into a kept claimed spawn, replace its components and keep its statement, so a rollback through the kept slot re-spawns the entity with the stated components, hash for hash with the straight run; rows from a frame that holds a statement replace it | `tests/regions.rs` |
| `a_proxy_gets_no_unreplicated_transient_component` | A statement of an entity the frame does not state claimed changes nothing, in a delta frame and a full frame, and `SlotBytes::world` is what it is without the statement | `tests/hook.rs` |
| `a_spawn_writes_replicated_components_alone` | A full frame's spawn and a delta frame's proxy spawn that carry a derived and an unreplicated transient component as values: the row has neither, both are logged once in the predicted tick and at debug in a replay, and the rest of the spawn applies | `tests/hook.rs`, `tests/logs.rs` |
| `a_derived_component_is_added_by_its_system` | The test game adds `Trail` with a `Without<Trail>` kernel that computes it from `Position`. A cart a correction re-spawns has no `Trail` at the correction's slot and has it, equal to its corrected `Position`, after the next tick; the `Changed<Position>` cache follows the server's later moves; the build check passes the kernel | `tests/corrections.rs`, `tests/check.rs` |
