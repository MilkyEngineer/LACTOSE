# lactose-physics-api

The physics interface: the components that describe a body, its collider and its joints and
the two the write-back writes; the command channel a kernel writes through a
`ChannelWriter<PhysicsCommands>` parameter; contact and trigger events; queries over the
stepped state; the trait a backend implements; the snapshot and restore the prediction
world rolls back with; and a region's static collision, one cooked asset bound into each
solver by reference. `lactose-physics-rapier` (QUARK) is the backend behind it.

| | |
|---|---|
| Tier | foundation |
| Determinism boundary | inside |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: implemented** against the naive ECS and proven against a test backend
(`tests/common/fake.rs`, which is also the backend lane's model of what the trait asks);
the surface is frozen once `lactose-physics-rapier` passes the conformance run. This file is
the contract the backend lane and the consumers meet, and every sentence under "Behaviour
the signatures cannot express" is one a dependent crate may rely on. Architecture
sections 4, 5.3, 6.1, 8.2, 8.3, 9.4, 9.7, 10, 15.1, 16 and 17 are the design; where this
file and the architecture disagree, the architecture wins and this file is wrong. Decision
D119 records the choices those sections left open and what the two design reviews changed;
D135 records the validity rules ("Validity" below).
`crates/ecs/README.md` and `crates/sim/README.md` are the contracts this crate builds on and never restates: what they
say about commands, channels, events, change marks, the structural log, snapshots, stages
and setup functions holds here unchanged.

**A region's collision is built** (D174). The items of `src/collision.rs`, the backend's
`bind_collision` and `unbind_collision`, `Physics`'s four `collision*` methods,
`PhysicsConfig::region_collision_bytes` and the conformance cases of a mesh are as the
contract under "A region's collision" below states them, and each test its table "What
holds each rule" names runs. `lactose-physics-rapier` binds a mesh and the test backend
binds one by reference; a backend that implements neither method binds none
(`a_backend_that_binds_no_mesh_refuses_the_bind_and_ignores_the_unbind`). A world whose
tables name no collision binds none, and its hashes are what they were before the
collision pass existed. The cook writes a region's from its static scenery's source exports
(`tools/cook/README.md`, "The collision kind"; lane `cook-collision`), and `lactose-app`'s
`simulation_loaders()` names the kind's loader.

Amending a signature is allowed in the change that needs it. Say so in the change
description and list what changed, because `physics-rapier`, `predict`, `anim`,
`present-api`, `net` and the game crates are written against this surface.
`tests/consumers.rs` is a sketch of what each of them writes, type-checked, with `app`'s
build run for every world kind: a change that breaks it is a signature change to list.

## Surface

| Item | Purpose |
|---|---|
| `Transform`, `Velocity` | The placement and motion of an entity: the simulation's transform components, what the write-back writes and what any system may write |
| `Teleported` | The last tick the body was placed without a sweep: the no-interpolate flag the write-back writes |
| `RigidBody`, `BodyType`, `locked_axes` | What the solver does with a body: type, mass, damping, gravity scale, locked axes, sleep |
| `Collider`, `Shape`, `ShapeKind`, `CollisionGroups` | The one collision primitive of an entity, its material, groups, event opt-in and impact threshold; alone, a fixed collider |
| `Joint`, `JointKind` | A joint between two bodies, as a row of its own |
| `BodyHandle`, `JointHandle` | The backend's handles, `derived` and untrusted: present exactly while the row is in the solver |
| `PhysicsExt`, `PhysicsCommands`, `PhysicsCommand` | The `PhysicsExt` methods on a `ChannelWriter<PhysicsCommands>` parameter: impulses, forces and teleports, recorded in `Stage::Input` or `Stage::Simulation` and applied by this tick's step in command order; the schedule refuses the parameter in `Stage::Physics` or `Stage::Post` |
| `ContactEvent`, `TriggerEvent`, `ContactPhase` | What the step emits for `Stage::Post`, indexed by the entity each is for; `Impact` is the damage phase |
| `Physics`, `PhysicsConfig` | The one resource: queries through `Res<Physics>` anywhere, the three systems through `ResMut<Physics>`; gravity and the worker reservation |
| `Ray`, `QueryFilter`, `RayHit`, `ShapeHit` | The queries' arguments and answers, keyed by `StableKey`, in `Scalar`s |
| `PhysicsBackend`, `BodyDesc`, `StepInput`, `StepOutput`, `BodyState` | The trait a backend implements and what it is given and gives back |
| `BackendCopy` | A copy of a backend's world, which `PhysicsBackend::copy` takes and `restore_copy` puts back, and which encodes to the backend's snapshot bytes: what a prediction slot holds (D143) |
| `setup`, `register_types`, `register_systems`, `sets::{SYNC, STEP, WRITE_BACK}` | What `app` adds to a `SimulationBuilder`, and the three sets this crate declares |
| `snapshot`, `restore`, `corrected`, `PhysicsSnapshot` | The physics world beside a `WorldSnapshot`, and how `predict` names what it corrected |
| `checkpoint`, `restore_checkpoint`, `SNAPSHOT_NAME`; `PhysicsBackend::identity` | The physics world as the bytes a journal checkpoint carries, restored into a fresh process; the name they stand under; and what a backend says of what wrote its bytes (D124, D201) |
| `conformance::{snapshot_restore, ConformanceReport, TICKS, SNAPSHOT_TICK, BODIES}` | The run a backend passes before this surface is frozen |
| `conformance::empty_restore` | The run that shows a backend emptied and restored to its empty world's bytes steps as a new one does (D124) |
| `Transform::validate`, `Velocity::validate`, `RigidBody::validate`, `Shape::validate`, `Collider::validate`, `Joint::validate`, `BodyDesc::validate`, `PhysicsCommand::validate` | Whether every backend accepts the value: the one implementation of the validity rules ("Validity" below), `Ok(())` or the first field that breaks a rule, applied by every backend and called by every crate that authors a body (D135) |
| `Invalid`, `Rule`, `UNIT_TOLERANCE` | Why a value is refused, as a field and a rule, shown as `` `Type::field` is not <rule> `` and an `InvalidData` error through `From`; the tolerance of the unit-quaternion rule |
| `conformance::validity` | The run that holds a backend to the validity rules on the rows it lists: each refused value refused with the predicate's message or ignored, its world unchanged; each accepted edge accepted; the same-body, step-input and query-parameter rules |
| `conformance::kinematic_velocity` | The run that holds a backend to what its step reports of a body put in or thawed as kinematic with a velocity, or made kinematic ("Bodies" below) |
| `CollisionMesh`, `CollisionMeshLoader` | A region's static collision: the simulation asset kind `physics::collision_mesh`, immutable once loaded, and the loader `app` registers with the store. `cast_ray` and `cast_sphere` are the queries of the asset alone, which the boom makes (D174) |
| `MeshSource`, `MeshSurface` | The mesh as the cook writes it and the loader decodes it: vertices, triangles and one surface; `validate`, the mesh rules; `encode` and `decode`, the cooked byte form both ways |
| `MeshBuilder`, `BuiltMesh`, `MeshHit` | The backend's half of the loader, and the structure it builds: what a solver binds, what a query of the asset asks, and the hash a recording test records of the build |
| `collision_name`, `collision_asset`, `collision_key` | How a region names its collision: the name the cook publishes it under, the asset a region's table is asked for, and the key it has in a solver, a hit and an event. Constants of the region, written |
| `PhysicsBackend::bind_collision`, `unbind_collision` | What the sync tells a backend of a region's collision: provided, refusing, so a backend that binds no mesh implements neither, and one that wraps another forwards both |
| `MeshVersion`, `BoundCollision`, `CollisionRefusal`, `CollisionStats`; `Physics::collision`, `collision_region`, `collision_refusal`, `collision_stats`; `PhysicsConfig::region_collision_bytes` | The reference a solver, a snapshot and a rollback carry in place of a mesh; what the solver holds for a region, whose key a hit names, why a region's collision is refused, and the budget in cooked bytes with its figures and its counter |
| `conformance::{region_collision, CollisionReport, mesh_queries, mesh_validity, terrain, holders}` and its constants | The runs a backend and its builder pass before a world binds a mesh: a region's collision bound, stepped on, reloaded, unloaded and restored by reference; the queries of the asset; the mesh rules through the loader; and, for tests alone, how many hold a mesh's built structure |

Hidden plumbing: none. The three systems live in a private module and `sets` is the only
way to order against them; the bookkeeping of `Physics` is private and "Snapshot and
restore" says what it holds so the implementation and the reviewer agree on it. The handle
constructors and accessors are `#[doc(hidden)]`: the backend's, not game code's.

## What each consumer needs, and where this surface gives it

| Consumer | Needs | Where |
|---|---|---|
| Game crates | A body as persistent plain data keyed by `StableKey` through the ECS: shape, mass properties, material, type, groups | `RigidBody`, `Collider` (with `Shape`, `CollisionGroups`, `material`) and `Transform` on the entity; a `Joint` on a row of its own |
| | What the step writes back, as declared writes | `Transform`, `Velocity` and `Teleported` through the write-back at the sync point that begins `Stage::Post`, `writes = [Transform, Velocity, Teleported]`; every other `Stage::Post` system reads them after it with no edge |
| | Impulses, forces, teleports | `physics.apply_impulse(..)` and the rest of `PhysicsExt` on a `physics: ChannelWriter<PhysicsCommands>` parameter, in `Stage::Input` or `Stage::Simulation`; the schedule refuses the parameter in `Stage::Physics` or `Stage::Post` ("Commands" below) |
| | Joint creation and removal | `cmd.spawn((Joint::new(..), OwnedBy { .. }))` and `cmd.despawn(joint)`: a joint is a row ("Joints" below) |
| | Moving a body from a kernel without a command | `Mut<Transform>`, `Mut<Velocity>`, `Mut<RigidBody>`, `Mut<Collider>` in `Stage::Input`, `Stage::Simulation` or `Stage::Post`: honoured at the next physics sync point ("The tick" below); never in `Stage::Physics` |
| | Contact and trigger events indexed by target, and a damage signal | `Events<ContactEvent>` and `Events<TriggerEvent>` in `Stage::Post`, `for_target(key)`; `ContactPhase::Impact` above `Collider::impact_threshold`, to a target whose own collider has `events` set |
| | Ray, shape cast and overlap from any stage, deterministic | `Res<Physics>` and its `cast_ray`, `cast_shape`, `overlap`; results in origin keys and `Scalar`s ("Queries" below) |
| | A derived handle, rebuilt on load | `BodyHandle` and `JointHandle`, written by the sync; `Option<&BodyHandle>` in a kernel says whether the entity is a live body, and nothing trusts the value |
| | A transform without physics | `Transform` and `Velocity` are this crate's for every entity; a crate that needs them and no physics depends on this crate for the types, which pull no backend |
| | Refusing authored data before it reaches a row, by the rules every backend applies | The `validate` of each type from a loader or the cooker, and the `Invalid` it names for the message ("Validity" below) |
| `physics-rapier` | The trait: bodies and joints by key, the step over a slice of commands, snapshot and restore as bytes and as a copy, queries | `PhysicsBackend`; `StepInput::commands` is `&[PhysicsCommand]`, so a backend's own test steps without a world; `StepOutput` takes the moved bodies and the events |
| | The blocking wait and the solver pool | The step calls `PhysicsBackend::step` inside `Job::block_in_place` with `PhysicsConfig::reserved_workers`; the pool is the backend's own, built by `app` with frame worker count minus the reservation threads, at least one, and passed to the backend's constructor |
| | Creation and removal of bodies as rows appear and disappear | The sync's: from the structural log, keyed by origin key, with the prediction-world rule and the region modes applied ("Bodies" below); the backend is told `create_body`, `remove_body`, `set_body`, `set_frozen` and holds no world-kind rule |
| | How a backend is registered | `app` writes the `setup` closure and `register_systems` ("The registration" below); the backend crate exports a constructor and registers no system |
| | The determinism obligations, and what is not yet shown | "The backend's obligations" below, and the `PhysicsBackend` docs |
| | The conformance test | `conformance::snapshot_restore` and `conformance::empty_restore`, called from the backend's test crate with each pool size and each layout; `conformance::kinematic_velocity` with each pool size |
| | What to refuse, where, and how to say it | `BodyDesc::validate` at `create_body`, `Joint::validate` at `create_joint`, the value's `validate` at each `set_*`, `PhysicsCommand::validate` on each command, and no rule of its own on those values; the same-body, step-input and query-parameter rules; `Invalid` into `Error` for the refusal ("Validity" below); `conformance::validity` from its test crate |
| `predict` | `snapshot` and `restore` beside `WorldSnapshot`, with the same identity rule, sized for the budget | `snapshot(world)` after `World::snapshot`, `restore(world, &snap)` after `World::restore`; `PhysicsSnapshot::size_in_bytes` ("Snapshot and restore" below) |
| | Re-simulation identical to the first run; corrections pushed to the solver | The snapshot carries the sync's pending work; `corrected(world, &keys)` after `restore` names the rows a correction wrote (stamped, under D122) |
| `anim` | Ragdoll bodies and sockets: a named place and the types | Bone rows with `RigidBody::kinematic()` and a capsule `Collider` owned by the character, `Joint` rows owned by a bone, `Mut<RigidBody>` to go limp, `&Transform` in `Stage::Post` for sockets; `tests/consumers.rs`, section 2. Limited joints wait on the backend's verification item |
| | Refusing a skeleton at load whose bodies a backend would refuse at every sync | `RigidBody::validate`, `Collider::validate` and `Joint::validate` on the rows `Bones::spawn` writes, `Transform::validate` on each rest, sample and socket pose, from `Skeleton::validate` and `Clip::validate`, with the `Invalid`'s text in the message ("Validity" below) |
| `sim` and SOUR | The systems placed, readers after them, a setup function for the pool | `register_systems` places `sets::SYNC` and `sets::STEP` in `Stage::Physics` and `sets::WRITE_BACK` first in `Stage::Post`; `setup` is the setup function; `Res<TickDelta>` is the step's delta |
| | Determinism as a contract on the backend; the conformance shape; the place for snapshot hashing | `PhysicsBackend` docs and "The backend's obligations"; `conformance::snapshot_restore` with its `LayoutConfig`; `PhysicsSnapshot::hash` and `ConformanceReport::physics_hash` |
| `present-api`, `net` | The transform to extract and replicate, and the no-interpolate flag | `Transform` is `extracted` and `replicated`; `Teleported` is `persistent, extracted, replicated` and holds a tick to compare with the last one covered (extract compares it with the tick of the state the render side draws a tick's placements from, its previous pass's tick unless that pass was of the same tick, and the presentation frame with its older snapshot's tick; zero never flags, and a pass at a tick earlier than the previous pass's flags every row: `crates/present-api/README.md`, "The no-interpolate flag"); `Velocity`, `RigidBody`, `Collider` and `Joint` are `replicated` |
| `persist` | What a save carries | The components above by their policies; handles are derived; no physics command is untaken between ticks ("Commands" below) |
| `physics-rapier`, `predict` and the cook's collision kind (lane `collision-impl`) | Every body it writes stated as a rule, and the test that holds each | "A region's collision" below and its table "What holds each rule"; `conformance::region_collision`, `mesh_queries` and `mesh_validity`, called from `tests/collision.rs` here and in `lactose-physics-rapier` |
| `predict` | A region's collision in a slot by reference; a rollback that restores no mesh | Nothing to call and no signature of `predict` changes: a slot's `PhysicsSnapshot` holds the backend's copy, which holds each bound mesh by a clone of its `Arc`, and this crate's `BoundCollision`s; `restore` puts back what the slot held, whatever the live world holds ("A region's collision", the snapshot bullet) |
| `terrain` (lane `terrain-design`) | The type its collision export is, and the rules the export must meet before it is cooked | `MeshSource`: vertices in simulation space, triangles, one `MeshSurface`; `MeshSource::validate`. The cook's collision kind encodes a region's one mesh with `MeshSource::encode` under `collision_name(region)`; a region's terrain and its scenery are one mesh, concatenated by the cook (lane `cook-collision`), which refuses a region cut finer than its density rule admits, so the export's spacing is chosen under that rule ("A region's collision", what a bound collision costs). A region's mesh has one `MeshSurface` and a heightfield carries none, so the export states its surface: `MeshSurface::default()`: `lactose-terrain`'s heights file names no surface and no convention for another exists (D184; `crates/terrain/README.md`, "The collision export"), and the parts of one region must agree or the cook refuses the region. The export is `HeightTile::collision`, at a spacing of one metre: a sheet of it counts at most 18 of the density rule's 32 boxes, whatever its heights, and 18 where it is near flat, as the generated heights are, and leaves 14 or more for the scenery that stands on it ("The spacing" there) |
| The boom (lane `boom`, in the client's presentation schedule) | The one immutable asset, queried with no world | `CollisionMesh::cast_sphere` and `cast_ray` on `&CollisionMesh`, read from a region's `PinnedTable` by `collision_asset(region)` or from an `AssetHandle<CollisionMesh>`; `CollisionMesh` is `Send + Sync`, has no `&mut` method and answers from every thread while solvers that hold it step ("A region's collision", the threads bullet) |
| `sim`, `persist`, `app` (lane `stream-design`) | When a region's collision enters a solver and leaves it, at a tick boundary, as recorded state; what the driver must do for it | Nothing to call: the region's table, which arrives in `TickInput::assets` or a `RegionBundle` and is installed at the input sync point, is the whole input, and the physics sync point of the same tick binds or unbinds. The table names `collision_asset(region)`, so the region's `AssetSet` does and the store's hold on the set keeps it resident ("A region's collision", the binding and the store bullets) |
| The cook (lane `collision-impl`'s kind, encoding and source export, under `cook-mesh`'s rule from a source to its kinds; lane `cook-collision`'s assembly of a region's mesh, as a module under `cook-region`'s step, and its density rule) | The collision kind's declared shape, and where a part's surface comes from | Kind `physics::collision_mesh`, `FORMAT_VERSION` 1, the ending `.collision`, the bytes `MeshSource::encode` writes, no dependency, one asset a region under `collision_name(region)` ("A region's collision", the cooked form; `tools/cook/README.md`, "The collision kind"). glTF carries no friction, restitution or collision groups, so a mesh source's export carries `MeshSurface::default()` unless `cook-mesh`'s rule comes to name a convention for stating another; every part of a region carries the same surface or the region is refused |
| `budgets` | The bound on a region's collision inside the boundary, its refusal as a value and a counter, and the figures to set its number from; what the figure does not bound | `PhysicsConfig::region_collision_bytes` in cooked bytes, the store's size of a version, beside the region's budget of host bytes by `AllocTag`, which stands outside the boundary and is not this crate's; `CollisionRefusal::OverBudget`; `CollisionStats::{refusals, cooked_bytes, largest}`; the test that provokes it is in the table below. The density of a mesh's triangles under a body, which the snapshot, the copy and the step grow with, is bounded by the cook's density rule (`tools/cook/README.md`, "Its density") and by nothing here. The cook holds the rule, and this crate its count and its two figures, `density_count`, `DENSITY_EDGE` and `DENSITY_LIMIT` ("A region's collision", the density count); the figures stand as D194 set them, beside this budget's number, `REGION_COLLISION_BYTES`; no loader and no bind reads them ("A region's collision", what a bound collision costs) |
| `game-sim` (lane `characters-sim`, criterion 5(a), D190) | 256 characters walking a cooked terrain's collision for 600 ticks, the hash equal on three platforms | A character's capsule is a row, a kinematic body its mover places by a `Transform` write; the terrain is its region's bound collision; `Physics::cast_ray` straight down, in `Stage::Simulation`, answers the collision's key and the ground's height from the last step, through a `QueryFilter` whose groups leave the characters' capsules out; a kinematic body and a collision make no contact pair, so the walk reads no contact. A collision holds a dynamic body up, and the contact's `other` is the collision's key, told from an entity by `Physics::collision_region`: `conformance::region_collision` asserts that, and no character does |
| The scalar decision | Nothing here depends on the width | "The scalar" below |

## The registration app and a backend write

`app` builds the solver pool outside the boundary, hands it to the backend crate's
constructor, and adds the result to the `SimulationBuilder` through this crate's setup
function and registration function. The backend crate registers no system: the sync, the
step and the write-back are this crate's, and the backend is only ever told things through
the trait.

```rust
use lactose_ecs::WorldKind;
use lactose_physics_api::{PhysicsBackend, PhysicsConfig};
use lactose_sim::{SimulationBuilder, TypeTable};

// lactose-physics-rapier exports:
//   pub fn backend(pool: rayon::ThreadPool) -> Box<dyn PhysicsBackend>
// and the pool's threads enter `ThreadClass::PhysicsSolver` in its start handler. `app`
// sizes the pool as `frame_worker_count - reserved_workers`, at least one thread.

fn build(kind: WorldKind, backend: Box<dyn PhysicsBackend>) -> lactose_core::Result<lactose_sim::Simulation> {
    let config = PhysicsConfig { reserved_workers: 2, ..PhysicsConfig::default() };
    let mut types = TypeTable::new();
    lactose_physics_api::register_types(&mut types)?;
    // ... every other crate's register_types ...
    SimulationBuilder::new(kind, types)
        .setup(move |world| lactose_physics_api::setup(world, backend, config))
        .systems(lactose_physics_api::register_systems)
        // ... every other crate's setup and register_systems ...
        .build()
}
```

For a region's collision (D174) `app` does two more things, both outside this
snippet. It registers one loader with its store, once a process, in every binary whose
worlds step or whose presentation runs the boom:
`ErasedLoader::new(CollisionMeshLoader::new(lactose_physics_rapier::mesh_builder()))`
beside every other kind's loader. And it sets `PhysicsConfig::region_collision_bytes`,
the same figure in every world of a session. Nothing is registered with a world: a
region's collision is no component, no resource and no system.

What a game crate orders: a `Stage::Physics` system that reads `Physics` or the contact
and trigger events goes in a set declared `.after(&[&lactose_physics_api::sets::STEP])`,
or the schedule fails to build on the conflict with the step. A `Stage::Post` system needs
no edge: the write-back is exclusive and runs at the stage's sync point before every other
system there. `app` orders any other exclusive `Stage::Post` system against
`sets::WRITE_BACK` with `Registration::order`.

## Behaviour the signatures cannot express

**Keys**

- Every key in this crate is an origin `StableKey`: what `StableKeyOf` yields, what the
  structural log records, what a query answers and what an event targets. A command may
  name a bound predicted body by its `Net` key: the ECS resolves it at apply. A
  `QueryFilter::exclude` or `Physics::is_body` may name one by its `Net` key once the sync
  has seen the bind: at every physics sync point the sync looks up the binds of its
  predicted bodies that have none yet (a bind is permanent, so a bound body is not looked
  up again and the cost does not grow with the bound bodies), so a key bound at this
  tick's input sync point resolves there from the physics sync point on, and not before.
  After a rollback, a bind made after the restore point resolves from the first
  re-simulated physics sync point on, since the world keeps binds across a restore. A
  placeholder in a command is resolved at apply by the ECS; one whose spawn was dropped
  names nothing and the command is dropped and logged at target `physics`.
- Nothing here names a row, chunk, handle index or worker. `BodyHandle` and `JointHandle`
  are opaque values the backend chose; game code tests their presence and never their
  value, nothing in this crate reads the columns back (the bookkeeping `Physics` carries is
  the truth), and a forged, edited or removed handle row changes nothing but what
  `Option<&BodyHandle>` tells a kernel.

**Bodies**

- A row is a *body* in the solver while it has `Transform` and at least one of `RigidBody`
  and `Collider`; with `RigidBody` it is a body of that type, with `Collider` alone it is a
  fixed collider in every world, which is what a primitive placed in a region is (a
  region's cooked scenery is its collision mesh, bound with no row: "A region's collision"
  below), so a replicated entity that moves carries a `RigidBody`. In a `Prediction` world a row
  with `RigidBody` and no `ClaimedBy` is a *proxy*: the sync hands the backend the
  *effective* body, the row's `RigidBody` with `body_type = Kinematic`, at creation and in
  every later `set_body`, and the backend holds no world-kind rule. A row that says `Fixed`
  is handed as it is, claimed or not: what stands on the server stands on a client too, so a
  backend that orders a pair by what stands (D203) orders it alike on both, and a write of
  its `Transform` places it there as here, with no sweep. The sync treats
  `ClaimedBy` added to or removed from a body row as a change of its `RigidBody`:
  `set_body(key, Some(&effective))`, kinematic while unclaimed unless it is `Fixed`, the
  row's type while claimed; the structural log records component additions and removals, so a
  claim or a release is seen in log order like any other presence change. A proxy is moved along
  its per-tick history by `lactose-predict`'s staged-state writes to its `Transform` row,
  which the sync pushes like any row write; predicted entities collide with static
  geometry, other predicted entities and proxies, are pushed by proxies and never push
  them (architecture section 9.4). A row with `RigidBody` or `Collider` and no `Transform`
  is skipped and logged.
- The sync creates the body at the first physics sync point at which the row is one
  (`PhysicsBackend::create_body` from the rows as they are then, the region's mode as
  `frozen`), removes it at the first at which it is not (`remove_body`), and adds or
  removes the `BodyHandle` row in the same call. Between the two, a change of the row's
  `RigidBody` or `Collider` (the value, or the component's presence while the other keeps
  the row a body) reaches the backend as `set_body` or `set_collider` with the new value or
  `None`, and the handle stays. So a ragdoll goes limp by writing `body_type` through
  `Mut<RigidBody>`, and a fixed collider becomes a body by `cmd.set(key,
  RigidBody::dynamic())`. A `create_body` or `create_joint` the backend refuses
  (`InvalidData`, with the `Invalid` the predicates name: "Validity" below) is logged and
  the row is retried when it changes.
- A body in a region whose mode is not `Simulated` is a fixed collider at its last pose
  (architecture section 9.7): the sync calls `set_frozen(key, true)` for every body of a
  region when its mode leaves `Simulated` and for a body moved into such a region, and
  `set_frozen(key, false)` followed by `set_velocity` from the row when the body is
  simulated again. A region's mode is read from the world at every sync, so a change made
  at the input sync point takes effect at the physics sync point of the same tick.
- The sync reads the structural log through a cursor and the changed rows through a mark,
  both its own, and keeps the one map between rows and the solver. When either is stale
  (a world restore without `physics_api::restore`, a whole-world load, `set_tick`, the
  2^30 stamp rebase) the sync diffs every row, in ascending key order, against that map:
  a row that is a body and not in the map is created, a key in the map whose row is not a
  body is removed, and every row in both is pushed through `set_body`, `set_collider`,
  `set_transform` and `set_velocity`, which the backend compares and ignores when equal,
  and its `BodyHandle` and the `JointHandle` of every joint kept are written back where the
  row lacks them. It never clears a solver whose log kept a body: sleep and warm starts
  survive wherever the rows agree. This crate keeps the bytes the backend wrote at `setup`;
  a sync whose structural log since its last pass, the pending entries a restore carried
  included, despawned every body the solver held removes them all, restores those bytes and
  creates from the rows by a full diff in ascending key order; a sync whose removals leave
  the solver empty restores the bytes and makes the next sync a full diff. When the cursor
  is stale the log since the last pass is what the log retains in the epoch that began
  after it, and a snapshot taken then carries it, so a client's full-frame rebuild after
  `set_tick` and a rollback to a slot taken just after `set_tick` both get a fresh solver.
  An unload made before `set_tick` lies in the earlier epoch and is not seen: the order
  this supports is `set_tick`, then the full frame. A world restore or a whole-world load
  logs no despawns, so neither triggers the reload by itself; the whole-world load must
  empty the solver itself when that API lands.
  So an empty solver is a fresh solver, and a world reloaded in place, in one frame (every
  region unloaded and loaded, which the log shows as `Despawned` then `Spawned` per key) or
  in two, has the physics state a fresh process loading the same rows has, bit for bit (D124;
  architecture section 15.5's first test). A `Spawned` entry for a key the bookkeeping holds
  re-inserts its handle row, so a same-frame reload of a region keeps `BodyHandle` and
  `JointHandle` present exactly while the row is in the solver. Waiting joints are kept
  by a reload and resolved by the full diff. A region's bound collision is no body: the
  rule counts bodies alone, and "A region's collision" below says what the sync does with
  the collisions whenever it restores those bytes.
- A `Velocity` is not required to be a body; a dynamic or kinematic body without one
  gains one at its first write-back, since the write-back adds the component.
- `written`, the record the sync compares `Transform` and `Velocity` row writes against,
  is replaced by every write-back with exactly what that write-back wrote; it never
  merges, so a sleeping body has no entry and a game write back to its last pose is pushed.
  Every row write that reaches the backend and every command wakes the body. A `Velocity`
  write on a kinematic body is ignored by the solver, whose kinematic velocity is the
  sweep's. The backend never mutates a solver body for an equal value.
- A body made kinematic is reported by the first step after it, moved or not, with the
  velocity it has there: the sweep's, zero but for the rounding of its pose where it stands.
  That is a dynamic body, a fixed one or a collider alone whose `RigidBody` now says so,
  whatever its row holds, which the backend is not told. So is a kinematic body put into the
  solver with a velocity that is not zero, and one thawed whose row has such a velocity,
  which the sync gives back, whether it was made kinematic before the freeze or during it.
  The row's was another solver's (a save's, a region's before its reload), or this one's
  from before the freeze or the change, and `Velocity` is persistent, replicated and hashed:
  a row that kept it would part the world from the one it was saved from, or from one loaded
  from its own save, until the body moves again. A proxy is such a body unless its row says
  `Fixed`: on the tick it enters a prediction world, before anything has swept it, its row reads
  zero and not the server's velocity, as it reads the sweep's whenever a step reports it. The
  rule goes no further. A fixed body, a collider alone and a body in a frozen region keep their rows'
  velocities unreported, the frozen dynamic one's for its thaw. A kinematic body the solver
  steps keeps in its row, until a step reports it or a resume puts it in again, a velocity
  that came any other way: one a game writes, one a frame writes to a proxy it does not
  move, and one a region brings when it is reloaded in one frame while the solver keeps
  another region's body. So write none there. And a kinematic body put in without a
  `Velocity` gains one only when a step first reports it, where a body made kinematic gains
  it at the next step: a row without one, or with one that is zero but for a sign, changed
  after a tick's step and saved on that tick, parts from its save on that component, so spawn
  with a `Velocity` what is to be made kinematic. A fixed body or a collider alone that is
  made dynamic in a simulated region starts at rest, whatever velocity its row kept, but a
  world loaded from a save taken between that change and the next step puts it in with the
  row's: write `Velocity::ZERO` with the change.

**The tick** (architecture sections 5.2, 5.3, 6.1 and 16)

Three systems, `worlds = [server, prediction]`: two in `Stage::Physics` in `sets::SYNC` and
`sets::STEP`, one in `Stage::Post` in `sets::WRITE_BACK`. In every tick, in this order:

1. The sync point that begins `Stage::Physics` applies the simulation stage's commands,
   channel entries included.
2. `physics_api::sync` (exclusive, `&mut World`, `ResMut<Physics>`,
   `ChannelTake<PhysicsCommands>`, `writes = [BodyHandle, JointHandle]`): region modes;
   then the collision pass, each loaded region in ascending `RegionId` order ("A region's
   collision" below);
   then the pending log entries a restore carried and the
   structural log since the cursor, in log order (or the full diff above when the cursor
   or mark is stale); then the union of the pending keys and the rows of `RigidBody`,
   `Collider`, `Transform`, `Velocity` and `Joint` changed since the mark, in ascending key
   order (the ECS yields them in storage order and the sync sorts), skipping a `Transform`
   or `Velocity` whose value equals what the last write-back wrote for that key; then the
   waiting joints in ascending key order; then the entries of its
   `ChannelTake<PhysicsCommands>` as this tick's command list. The cursor and the mark are
   then taken.
3. `physics_api::step` (once per tick, `Job`, `ResMut<Physics>`, `Res<TickDelta>`, two
   `EventWriter`s): inside `Job::block_in_place(config.reserved_workers, ..)`, the one
   sanctioned blocking wait, `PhysicsBackend::step` applies the command list in order and
   advances the world by `TickDelta`; then the step keeps what the backend reported and
   emits the contact events sorted ascending by (`target`, `other`, `phase`) and then the
   trigger events likewise. Systems in the stage that touch neither `Physics` nor the
   events run alongside it on the reserved workers. A system there that reads `Physics` or
   the events is in a set after `sets::STEP`, where `Res<Physics>` and the events are this
   tick's but the `Transform` and `Velocity` rows are the previous tick's; in
   `Stage::Physics` a write to a body the step reports is overwritten by the write-back,
   and one to a body it does not report (asleep, fixed, frozen) is pushed at the next sync;
   write a body's rows in `Stage::Physics` never.
4. `physics_api::write_back` (exclusive, first in `Stage::Post`, `writes = [Transform,
   Velocity, Teleported]`): at the sync point that begins `Stage::Post`, after the physics
   stage's commands have applied, for every `BodyState` the step reported, in ascending key
   order, writes `Transform` and `Velocity` through `World::get_mut` and `Mut::set_if_neq`,
   so only a row whose bytes changed is stamped, adds a missing `Velocity` through
   `World::insert`, and for a body the step placed without a sweep writes the tick into
   `Teleported` (through `set_if_neq`, adding the component where the row lacks it); it
   skips a reported key whose row a command despawned at this sync point. What it wrote
   replaces `written`. Readers there, extract and replication see this tick's state;
   `Changed<Transform>` passes the moved bodies and every other `Transform` write since the
   reader last ran. Per key rather than per column: the cost is in the moved bodies, not in
   every row that has a transform (measured on the naive ECS at 100k entities and 2,000
   moved bodies: 0.43 ms per tick against 3.2 ms for a `columns_mut` walk).

So a kernel in `Stage::Simulation` may write `Velocity` through `Mut` *and* record an
impulse: the sync sets the velocity, then the step adds the impulse, then steps. A
`Transform` write places a dynamic or fixed body there with no sweep (the write-back then
writes `Teleported`) and sets where a kinematic body sweeps to during the step;
`PhysicsExt::teleport` places any body there with no sweep. A write made in `Stage::Post`
after the write-back is seen by the next tick's sync and overrides what the step wrote; a
command cannot be recorded in `Stage::Post`: the schedule refuses the writer there
("Commands"). `Teleported` holds a
tick rather than a per-tick flag so that a frame which runs several ticks before its passes
(catch-up, re-simulation, a gather over several ticks) loses no teleport: extract and the
gather compare it with the last tick they covered, and zero means never.

**Commands**

- A command is recorded through a `physics: ChannelWriter<PhysicsCommands>` parameter in
  `Stage::Input` or `Stage::Simulation`, and the step applies this tick's commands in
  command order (the ECS's: execution order of the recording systems, then source key,
  then sequence). The sync takes the channel through a `ChannelTake<PhysicsCommands>`
  parameter, so a schedule with the writer on a system in `Stage::Physics` or
  `Stage::Post`, or a `Channel<PhysicsCommands>` reader after the sync, fails to build with
  `ScheduleError::ChannelAfterTaker`, naming the system, `physics_api::sync` and the
  channel: a command recorded there would land in the channel after the sync took it and
  reach no step, since the ECS clears every channel at the closing sync point of every run
  (D126). So the channel is empty between ticks, and no command is in a `SavePoint`, a
  `Journal`, a `PhysicsSnapshot` or the world hash because none is in flight there.
- A reaction to this tick's step that acts next tick is a row holding the decision, never
  the solver's numbers, and acts on another body through an event. Three rules bound it: a
  kernel reads its own row only; a game runs no exclusive system in the prediction world
  (`lactose-predict`'s build check); and in the prediction world a kernel runs only on a
  claimed row, so the kernel that records a predicted command runs on a claimed row, and a
  command an unclaimed row records is the server's alone, reaching the client as a
  correction. The shape is section 6.1's `sword_hit` and `apply_damage`, one tick later. A
  `ContactEvent` goes to its target, so a kernel reading `Events<ContactEvent>` in
  `Stage::Post` writes what it decided into a persistent component of its own row, in
  integer or discrete form (a reaction kind, a count, an `armed` flag, the other body's
  key; a transient component is zeroed at the input sync point first): a carrier of plain
  values through `Mut`, with no command and no archetype change; a carrier that keeps a key
  holds it in an `EntityRef` field, which the schedule refuses `Mut` on, and is written and
  cleared through `Commands::set` on its own row, the column spawned with the body. A
  `Stage::Simulation` kernel of the next tick emits an event keyed by each body the
  reaction acts on, carrying its own row's values, and clears the component; that body's
  `Stage::Simulation` kernel, ordered after the emitter, computes the command from its own
  row and the event and records it through its writer, so it is in this tick's channel when
  the sync takes it and lands at the step a post-stage command used to reach. The floats
  are never stored. The component is `replicated` when those kernels run in the prediction
  world, as `lactose-predict`'s build check requires of a persistent component, and it is
  compared by canonical bytes, which is why it holds no solver-derived scalar: a stored
  contact normal differs from the server's on every reaction and is corrected (D124). The
  delayed explosion is the model: the `Impact` arms the bomb's row in `Stage::Post`; the
  next tick's simulation kernel runs the overlap query, which returns keys, emits `Blast`
  from its own `Transform` to each and disarms the row, and each body's kernel takes the
  direction from its own `Transform` and records the impulse. Pushing the other body of a
  contact, which an `Impact` reaching only a collider with `events` set usually leaves
  without an event of its own: the carrier keeps `contact.other` in an `EntityRef` field
  and the next tick's kernel emits to it; the pushed body carries no column. A teleport
  decided in `Stage::Post` is a carrier too, recorded by the body that is teleported: the
  carrier keeps the portal's key, and the next tick's kernel on that body reads the exit's
  pose from a world resource a setup function fills from the level's cooked data, keyed by
  each portal's cooked `NetId` (section 7), constant for the session, or from a fixed
  destination of its own row, and records `physics.teleport` on itself (a portal spawned or
  moved at runtime is outside the recipe and its teleport reaches the client as a
  correction); the exit portal's kernel never records it, since the exit is no claimed row
  and its command would be the server's alone. A `Transform` written through
  `Commands::set` places a dynamic or fixed body and sweeps a kinematic one through
  whatever lies between. A `Commands::set` of a carrier on another row overwrites, so two
  reactions on one body in a tick keep one, and adds the column where it is absent. The
  cost is a replicated column on the reacting row, written and cleared per reaction,
  through `Mut` or through two `Commands::set`, and an event type, a kernel and an edge for
  the relay. The intent is then saved, hashed, replicated and snapshotted with the row,
  which is what a load, a replay and a rollback need.
- No command is untaken between ticks (D126, the first bullet), so section 15.5's first
  test holds for physics with no condition.
- A world that runs a system with a `ChannelWriter<PhysicsCommands>` and neither
  `physics_api::sync` nor a later-stage reader of the channel fails to build its schedule
  (`ScheduleError::ChannelWithoutConsumer`), and one that runs the sync and holds no
  `Physics` resource fails `run_tick` before anything runs
  (`ScheduleError::MissingResource`): `app` registers the systems and inserts the resource
  in every world that runs such systems, and a test does the same or records nothing.
- A command for a key that is not a body when the step runs is dropped and logged at
  target `physics`. An impulse or force on a kinematic, fixed or frozen body is dropped
  likewise, and so is a command whose value `PhysicsCommand::validate` refuses ("Validity"
  below). A `Teleport` works on every body.
- `ApplyForce` and `ApplyTorque` act for one step alone; a sustained force is recorded
  every tick.

**Events**

- `ContactEvent`s are emitted for pairs of solid colliders: `Started` and `Stopped`, when
  the pair begins and ends touching during the step, go to both sides of a pair if either
  of its colliders has `Collider::events` set; `Impact`, in every step whose normal
  impulse on the pair exceeds the target's `Collider::impact_threshold` (Rapier's
  `ContactForceEvent`, whose force threshold the backend converts), goes to a target only
  if the target's own collider has `events` set, whether or not the pair started or
  stopped in that step. `Started` may come from a speculative contact a little before the
  bodies meet, with an impulse near zero: a damage rule reads `Impact`. Each event is for
  one entity as `target`, at most one per (`target`, `other`, `phase`) per tick.
  `TriggerEvent`s for pairs with at least one sensor, likewise, `Started` and `Stopped`
  only, to both sides; a sensor has `events` set by `Collider::sensor`. A sensor pushes
  nothing and is pushed by nothing. Pairs that go on touching below the threshold emit
  nothing: a resting contact is found with a query. A pair of a body and a region's
  collision is a pair with a collider that is solid, has no `events` and is no entity: its
  events go to the body's side alone, with `other` the collision's key, and no event has a
  collision's key as `target` ("A region's collision" below).
- Readers are in `Stage::Post`, or in `Stage::Physics` after `sets::STEP`; the ECS rejects
  a reader ordered before the emitter. Events are cleared at the input sync point and are
  not in a snapshot.
- The emission order is a pure function of the step's result, not of the backend's
  iteration order, so two readers on two machines see one order.

**Queries**

- `Res<Physics>` answers from the state the last step left: in `Stage::Input` and
  `Stage::Simulation` the previous tick's step, in `Stage::Post` this tick's, and in
  `Stage::Physics` after `sets::STEP` this tick's. A row write, a spawn or a correction
  made this tick is not in the query's state until the next step; the row is.
- `cast_ray` and `cast_shape` answer the nearest hit among the colliders the filter admits,
  the lowest origin key among hits at exactly equal distance; `overlap` appends every
  admitted collider the shape overlaps in ascending origin-key order, each key once. A
  sensor is admitted only when `QueryFilter::sensors` is set. `QueryFilter::groups` is
  tested against each collider's `CollisionGroups` as two colliders are tested against
  each other: the query's membership must meet the collider's filter and the collider's
  membership the query's filter. A query the query-parameter rule refuses ("Validity"
  below) answers nothing. A region's bound collision is among the colliders, solid, under
  its key (`collision_key`), with its surface's groups; the key orders it among equal
  hits as an entity's does, and `QueryFilter::exclude` of it skips it.
- The answers depend on the backend's state and the query alone: equal on every machine,
  under every chunk layout and worker count, and from every worker that asks at once.
  `Physics` is `Sync` and the queries take `&self`.

**Joints**

- A `Joint` is a row. It is created in the solver at the first physics sync point at which
  the row exists and both `body_a` and `body_b` name rows that are bodies; until then it
  waits, and the sync retries the waiting joints at every sync point in ascending key
  order. A joint whose reference is empty (written empty at apply because it named a
  missing entity) is removed from the solver and not retried until its `Joint` row changes.
  The ECS empties no reference when an entity is despawned, so a joint whose body was
  despawned keeps naming that key and waits like any joint whose body is not a body, until
  a body of that key exists again (a region reload, a re-simulation); a joint is usually
  owned by one of its bodies and goes with it. Its `JointHandle` row is written when it is
  created and removed when it leaves the solver: when its row is despawned or loses
  `Joint`, when either body stops being a body (the backend removes the joints of a
  removed body; the joint then waits again), or when the `Joint` value changes, which
  removes and recreates it; a write of an equal value changes nothing.
- A joint between a frozen body and a simulated one is a joint to a fixed body. A joint
  whose bodies are in two regions is allowed within one process (architecture section 9.6
  keeps cross-region references weak, and this one is validated at every sync).
- Spawn a joint owned by one of its bodies (`OwnedBy`) so it migrates and despawns with
  it. Joint rows are `persistent, replicated`: a ragdoll's joints survive a save. They are
  owned by its bone rows, which are the server's alone, so the prediction world has
  none (D128).

**Validity** (architecture sections 8.2 and 16; D135)

- One set of rules says what a `Transform`, `Velocity`, `RigidBody`, `Shape`, `Collider`,
  `Joint`, `BodyDesc` and `PhysicsCommand` must be for a backend to accept it. The rules
  are stated here and implemented once, as the `validate` method of each type
  (`src/validity.rs`); every backend applies those methods and adds no rule of its own on
  those eight types, and every crate that authors a body (`lactose-anim`'s skeleton and clip loaders now; the
  cooker and a game's loaders when they exist) calls them at load, so one value is accepted
  or refused the same way, with the same words, by every caller. Three rules more, on what
  those values do not hold, are stated below and applied by every backend alike: the
  same-body rule, the step-input rule and the query-parameter rule. A rule reads the fields
  named below and nothing else: `RigidBody::body_type` and `can_sleep`, `Collider::groups`,
  `sensor`, `events` and `material`, `Joint::body_a` and `body_b` and a command's `body`
  are not read, and every value of theirs passes. Within a value every scalar a rule reads
  is checked finite before any bound, so a NaN is reported as not finite and never as out
  of a bound; the checks run in the order listed and the first failure is the answer.
  Every comparison is an IEEE comparison on `Scalar`s, equal on every host and at either
  scalar width.
- `Transform`: `translation` finite; `rotation` finite and unit. *Unit* means
  `(rotation.length_squared() - 1).abs() < UNIT_TOLERANCE` with `UNIT_TOLERANCE = 1e-6`,
  strict, so a rotation off by exactly the tolerance is refused; the negated identity is
  unit. A normalised quaternion is within a few units in the last place of one at either
  width. A product of rotations down a chain is normalised by the crate that writes the
  row (`lactose-anim`'s bone rows); the tolerance is no licence to skip that.
- `Velocity`: `linear` and `angular` finite; no bound on their size.
- `RigidBody`: `mass`, `linear_damping`, `angular_damping` and `gravity_scale` finite;
  `mass`, `linear_damping` and `angular_damping` zero or positive (`-0.0` is zero);
  `gravity_scale` of any sign; `locked_axes` with no bit outside
  `locked_axes::TRANSLATION | locked_axes::ROTATION`.
- `Shape`: `half_extents` and `radius` finite whatever the kind; then a sphere's `radius`
  positive; a capsule's `radius` positive and its `half_extents.y` zero or positive (zero
  is a sphere); a cuboid's `half_extents.x`, `.y` and `.z` each positive. A capsule's
  `half_extents.x` and `.z` and a cuboid's `radius` are read for finiteness alone.
- `Collider`: its `shape` as above; `offset` finite; `rotation` finite and unit;
  `friction`, `restitution`, `density` and `impact_threshold` finite and zero or positive,
  with no upper bound (a restitution above one passes). In that order: the shape, every
  scalar finite, the unit rotation, the bounds.
- `Joint`: `anchor_a`, `anchor_b`, `axis`, `limit_min` and `limit_max` finite whether the
  kind reads them or not; a revolute or prismatic joint's `axis` a direction: its squared
  length a normal finite number, at least `Scalar::MIN_POSITIVE`, so the zero vector, one
  whose squared length is subnormal or underflows to zero and one whose squared length
  overflows are refused; the length is otherwise free and the backend normalises. A
  fixed or spherical joint's `axis` is read for finiteness
  alone, so a zero axis passes there; when `limited`, `limit_min <= limit_max`, equal
  allowed, whatever the kind; an unlimited joint's limits are read for finiteness alone.
  The references are not read: that the two resolved ends are one body is the same-body
  rule below, on keys the predicate cannot see; an empty reference parks the joint and a
  reference to a non-body makes it wait ("Joints" above).
- `BodyDesc`: its `transform`, then its `body`, `collider` and `velocity` where present,
  each by its own rule, so two backends name one field for one description. That at least
  one of `body` and `collider` is present is the sync's promise, not a rule.
- `PhysicsCommand`: a `Teleport`'s `transform` as a `Transform`; an `impulse`, `point`,
  `torque` or `force` finite, with no bound on size; `ApplyImpulseAt` its `impulse` before
  its `point`.
- The same-body rule: `create_joint` refuses a joint whose `body_a` and `body_b` are one
  key, before it reads the joint's value, with `InvalidData` and the message
  `a joint between a body and itself`, so a same-body joint with a refused value is
  refused for its ends. It needs no value, so it comes first; the sync leaves it to the
  backend.
- The step-input rule: a step whose `dt` is not finite or not above zero, or whose
  `gravity` is not finite, steps nothing: no command is applied, nothing moves, nothing is
  reported, and the call is logged at target `physics`.
- The query-parameter rule: `cast_ray`, `cast_shape` and `overlap` answer nothing (`None`,
  no key appended) for a ray whose `origin` is not finite, a direction that does not
  normalise (`Vec3::try_normalize` fails: not finite, zero, or a length that underflows
  or overflows), a `max_distance` that is not finite or is negative, or a probe `Shape`
  or pose `Transform` its predicate refuses. A query's direction is unit by contract
  (`Ray`): one `try_normalize` refuses answers nothing, and any other non-unit direction is
  the caller's error, with an unspecified answer (the backends measure distance in units
  of it differently).
- The answer is `Ok(())` or an `Invalid { field, rule }`: `field` as `Type::field`, with
  the component after a dot when the rule is on one component of a vector
  (`Shape::half_extents.y`), the type being the one that holds the field (a collider's
  shape reports as `Shape::..`, a teleport's transform as `Transform::..`), and a
  command's own field as `PhysicsCommand::Variant::field`
  (`PhysicsCommand::ApplyImpulseAt::point`); `rule` one of
  `Finite`, `Unit`, `NonNegative`, `Positive`, `Direction`, `KnownBits` and `Ordered`.
  `Display` is `` `Type::field` is not <rule> `` (`` `Shape::radius` is not positive ``,
  `` `Joint::limit_min` is not at most `limit_max` ``), and `From<Invalid> for Error` is
  `InvalidData` with that text, so a backend's refusal and a loader's message agree to the
  character. `Invalid` is `Copy`, `Eq`, `Hash` and `std::error::Error`.
- What a backend does with a refused value: `create_body` applies `BodyDesc::validate` and `create_joint` `Joint::validate` before
  it touches anything and returns the `Invalid` as `InvalidData` with its message, its
  world and snapshot bytes unchanged, and the sync logs the refusal and retries the row
  when it changes ("Bodies" above); `set_body`, `set_collider`, `set_transform` and
  `set_velocity` apply the value's `validate` and ignore a refused value, logged at target
  `physics`, world unchanged; the step applies `PhysicsCommand::validate` to each command
  and drops a refused one, logged, whatever body it names, and applies the rest. No rule
  moves: the sync hands
  rows over unchecked as before and the backend refuses them as before; what D135 changed
  is that every backend, the test backend included, refuses one set of values with one
  message, and a loader can refuse them first.
- `conformance::validity` holds a backend to these rules on the rows its documentation
  lists: every refused row of each predicate's rules, and two-fault rows whose message
  shows the order, through `create_body`, `create_joint` and each `set_*`, with the
  snapshot bytes unchanged; each refused command in a step beside a valid one, the step's
  bytes and bodies equal to the valid one's alone; the same-body rule with a valid and a
  refused value; the step-input rule on zero, negative, NaN and infinite `dt` and
  non-finite gravity; the query-parameter rule on each refused parameter, a non-finite
  origin or pose by a NaN and by an infinite component; and the accepted edges. A backend
  that deviates on a value no row holds passes it, and no row asks a non-unit direction
  that normalises, whose answer the rule leaves unspecified.
- Three tightenings over what the backends refused before D135, all towards refusing
  more: every scalar of a value is finite, read by its kind or not (a NaN in a sphere's
  `half_extents`, a cuboid's `radius` or an unlimited joint's limits, which `lactose-anim`
  refused and the backends let through); a revolute or prismatic axis whose squared length
  is subnormal, which normalised short of unit (D135); and the test backend applies the same predicates
  and the same three rules as Rapier (before, it checked a body's transform, shape and
  mass, a joint's values, and `set_transform` alone), so a test written against it sees
  what the real backend does with a bad row.

**Snapshot and restore** (architecture section 10)

- `snapshot(world)` is taken between ticks at the point `World::snapshot` is, and
  `restore(world, &snap)` after `World::restore` of the matching world snapshot. The
  snapshot has two parts. The backend's part is its whole world as the backend's
  `PhysicsBackend::copy` (D143), a `Box<dyn BackendCopy>` whose `encode` writes the bytes
  `PhysicsBackend::snapshot` would have written of that world: the backend's whole world,
  with each collider's `Shape` value in place of the backend's shape serialisation, and
  each bound collision's `MeshVersion` in place of its mesh ("A region's collision"
  below). `restore` hands the copy to
  `PhysicsBackend::restore_copy`, which replaces the backend's world as a restore of those
  bytes would, shapes included, with no change flag, wake or mass update, and keeps
  nothing of the world it replaces; there is no `set_collider` replay and no
  fixed-collider reconciliation. A copy is refused when taken for what the backend's write
  would refuse of its world, so its `encode` cannot fail; a backend recognises its own copy
  by upcasting to `&dyn Any` and downcasting. The defaults of `copy` and `restore_copy` go
  through the bytes, so the test backend's snapshot is its bytes: the default accepts any
  copy whose bytes `restore` accepts, whichever backend took it; an override may refuse
  every copy it did not take (Rapier's refuses with `InvalidData` every copy but its own,
  the default's included), so a wrapper forwards both `copy` and `restore_copy` or
  neither. A copy need not weigh what the bytes do: Rapier's carries the world's history
  as well as the world (`crates/physics-rapier/README.md`, "The copy"). Holding a
  `Box<dyn BackendCopy>`, a `PhysicsSnapshot` is `Send + Sync` but neither `UnwindSafe`
  nor `RefUnwindSafe`, which it was while it held bytes: Rapier's shapes and workspaces
  are trait objects that are neither, so the copy cannot promise them. The byte form
  stays the backend's contract: `setup` keeps the empty world's bytes and the sync
  restores them into an emptied solver (D124), a journal checkpoint carries bytes, and
  `hash` is of the bytes. This crate's part is its bookkeeping and the sync's
  pending work: which rows are bodies with their handles and which of them are frozen,
  which rows are joints with the value and the bodies each was created from, the waiting
  joints, the region modes, the aliases and the predicted bodies not yet bound, `written`,
  the structural log entries after the sync's cursor in order, and the keys changed since
  its mark across the five columns with the columns each changed in; or, when the cursor or
  mark is stale, that a full diff is due. No command is carried: the channel is empty
  between ticks. `snapshot` records this crate's bookkeeping and what the next sync would see;
  `restore` puts them back, and the next sync processes the pending log entries before the
  log since the restore, and the union of pending and newly changed keys in key order, so
  a re-simulated tick's sync makes exactly the backend calls the first run's did, apart
  from the calls `corrected` adds.
- `restore`, in order: the backend's restore of the copy; then the carried bookkeeping
  replaces this crate's and a fresh cursor and mark are taken. The snapshot carries the
  resource's identity and the world's tick, and `restore` refuses, with `InvalidData`, a
  snapshot from another resource or a world whose tick is not the snapshot's: restore the
  world first. On any failure nothing changes and the next sync diffs every row
  ("Bodies").
- `corrected(world, &keys)`: `lactose-predict` writes a correction stamped (D122, which
  supersedes D119's unrecorded write for that crate: a `Changed<T>` reader sees a
  correction once, as it would a server change) and names the corrected body rows after
  `restore` and before the next step. The call remains the contract whether or not the
  writer stamps: the pending set, not the ECS's marks, is what the backend is promised,
  and the next sync reads their five columns as changed: `set_body` and `set_collider` with
  the rows' values, and `set_transform` and `set_velocity` where the row differs from what
  the last write-back wrote, so the backend, which compares, takes what differs from its
  state and ignores the rest. A correction written to a non-body is ignored. Rapier's
  internal solver state is not corrected (architecture section 9.4), so a corrected
  dynamic body's rows differ from the server's by rounding for as long as it is in contact,
  up to 7.5e-4 m for a body on static geometry or pushing one crate and by whole outcomes
  for bodies in contact with each other; `lactose-predict`'s tolerance decides whether to
  roll back and its rollback writes every fact (D124). A corrected `Transform` is pushed as
  a placement, so the re-simulated step reports the body `teleported` and the write-back
  sets the client's `Teleported`, which `lactose-predict` therefore never compares. A
  journal checkpoint carries this snapshot as bytes ("The checkpoint's bytes" below).
- `PhysicsSnapshot::size_in_bytes` is the backend's part. A prediction world holds at most 64
  fixed colliders and proxies together as rows (D139, architecture section 10); a region's
  cooked scenery is not among them: bound, it is one fixed collider in the bytes, with
  sixteen bytes where a shape would be and no vertex, triangle or node of its mesh, and
  the mesh's size is bounded by `PhysicsConfig::region_collision_bytes` instead (D174).
  What a mesh does add to the bytes and to a slot's copy is each body's contact state
  against it, which grows with the triangles within the body's reach ("A region's
  collision", what a bound collision costs). At the count of 64,
  with the spike's fifty thrown bodies, the physics snapshot took 135.2 µs and its restore
  180.6 µs on a quiet Apple M1 (the byte form's first quiet window,
  `1d8042e:docs/results/prediction-slot-apple-m1-2026-11-15.md`), over
  section 22's 100 µs before the world's part. A slot therefore holds the backend's world
  as a copy, and these bytes stay for the fresh solver, the journal checkpoint and the hash
  (D143). `size_in_bytes` and `hash` are of the bytes the backend would write, not of what
  the copy weighs: the first call of either encodes the copy once, at the cost of one
  backend write, and keeps the length and the hash, not the bytes. `hash` is what a
  recording test records beside the world hash, never folded into it (section 8.3, D145);
  the backend's serialisation was shown order-stable in nightly 43703297881
  (`docs/verification.md`). `ConformanceReport::physics_hash` reports it,
  `lactose-physics-rapier`'s SOUR test `the_conformance_run` records its first value.

**The checkpoint's bytes** (architecture section 15.5; D124, D201)

- `checkpoint(world)` writes what `snapshot(world)` holds in a form another process reads,
  and `restore_checkpoint(world, &bytes)` puts it into the `Physics` that process has just
  built, whose world holds the checkpoint's regions, rows and tables at the checkpoint's
  tick and has run no step. The next sync then makes the calls the recorded world's made and
  every step after it is that world's, on a solver pool of any size. `SNAPSHOT_NAME`,
  `physics::snapshot`, is the name the bytes stand under in a journal checkpoint's services
  (`journal::service_key` of it).
- Little-endian, with every count a `u32` and every map and set in ascending key order, so
  one state has one encoding and bytes that hold another order, a second NaN or an
  undefined flag are refused:

  | Part | Bytes |
  |---|---|
  | The form and its version | `LPC1` |
  | The backend's identity | a count and UTF-8, `PhysicsBackend::identity`: Rapier's is its crate, its version and the xxh64 of its patch under `vendor/` |
  | What the world steps under | gravity as three scalars, `region_collision_bytes` as a `u64` |
  | The tick | `u32` |
  | The backend's bytes | a count and `PhysicsBackend::snapshot`'s |
  | The bodies | a count; each its key, its handle's index and generation as two `u32`s, and flags: 1 frozen, 2 predicted and not bound yet |
  | The aliases | a count; each a `NetId` and the key it names |
  | The region modes | a count; each a region and 0 simulated, 1 frozen, 2 replicated |
  | What the last write-back wrote | a count; each a key, then translation, rotation, linear and angular velocity |
  | Whether the next sync diffs every row | 0 or 1 |
  | The log entries the next sync reads | a count; each a tick, 0 spawned, 1 despawned, 2 added, 3 removed or 4 moved, a key, and the region, the component or both regions |
  | The rows it reads as changed | a count; each a key and the columns: 1 `Transform`, 2 `Velocity`, 4 `RigidBody`, 8 `Collider`, 16 `Joint` |
  | The regions' collisions | a count; each a region, then 0 bound with the `MeshVersion` and the cooked length; 1 unreadable with the error kind's code; 2 over the budget with the length and the budget; 3 refused by the backend with the code and, behind a 1, the version it was refused at |
  | `CollisionStats::refusals` | `u64` |

  A key is 0 and a `NetId`, or 1 and a prediction key's player, input tick and ordinal.
- A restore refuses, with `InvalidData`, another identity, another gravity or budget, another
  tick and a `Physics` that has stepped. `PhysicsConfig::reserved_workers` is neither carried
  nor compared: it is the host's, and decides nothing a world holds. A restore binds each
  collision the bytes name from its region's table before it hands the backend its bytes,
  which name a mesh and hold none ("A region's collision"), and answers `NotFound` where
  the table does not read that version. It writes the `BodyHandle` rows, which loaded rows do
  not carry. After any refusal the solver is empty, as it was, and takes the right bytes.
- `checkpoint` refuses, with `Unsupported`, a world that holds a `Joint` row or whose solver
  holds a joint: such a world does not restore to step alike (`docs/verification.md`, "A
  world restored on the tick after a jointed body is frozen"), so the form has no joint in
  it, and the lane that lifts the refusal adds one under a new version. It also refuses a
  region's table changed since the physics sync that bound its collision, which an edit
  through `world_mut` between steps alone can make.
- The bookkeeping's parser neither panics nor asks for more than a small multiple of the
  bytes it is given, whatever they are. The backend's part is the backend's to read; what
  bytes no backend wrote do to Rapier is its README's ("Known gaps").

**The backend's obligations** (architecture sections 1, 2 and 8.2; the `PhysicsBackend`
docs restate them per method)

- Inside the boundary: `#![forbid(unsafe_code)]` except what section 21 grants it (nothing;
  its pool's threads enter `ThreadClass::PhysicsSolver` through `lactose_core`), the
  boundary `clippy.toml`, every float through its pinned math crates, no clock, no thread
  or worker identity, no thread-local or global state. Every map its math crates iterate
  on a result path is an insertion-ordered `IndexMap` with an unseeded `FxHasher32`, which
  Rapier's `enhanced-determinism` feature selects; `hashbrown` is that map's index table
  and `foldhash` is compiled but not on the path.
- For one sequence of calls with equal arguments it gives equal `StepOutput`s as sets,
  equal query answers and equal `snapshot` bytes under any thread count of its pool and
  whatever ran on those threads before. The thread count may change how long a step takes
  and nothing else. Rapier's determinism feature with its parallel solver is how
  `physics-rapier` meets this (every parallel site is ordered or sorted and the solver
  layout is calibrated to a constant worker count); Rapier's own tests check a tolerance,
  so bit identity across pool sizes is a design claim that SOUR's workers mode proves.
- The bytes of its empty world, which `setup` keeps and the sync restores whenever it has
  removed every body, restore to a world that steps as a newly built one does: no state
  outside the bytes, such as a handle counter or an arena's free list, survives a restore
  (`conformance::empty_restore`).
- Its step reports a body made kinematic, and one put in or thawed as kinematic with a
  velocity that is not zero, with the velocity the solver has ("Bodies" above, and
  `PhysicsBackend::step`), from the bytes and from a copy taken before that step too
  (`conformance::kinematic_velocity`).
- The obligation is section 2's, identical on x86-64 and aarch64; the verification items
  name the two known gaps of the pinned Rapier (platform-libm `sin_cos` on limited joints,
  the sign of zero in SIMD min/max). The `sin_cos` route is patched (D123); the sign of
  zero, measured through the conformance scene, the limited hinge and the spike's
  recorded scenes, showed no difference across the three CI platforms, which is evidence,
  not a proof (`docs/verification.md`). `matrixmultiply` selects kernels
  by CPU feature and is allowlisted as an explicit second exception beside `libm` because
  it is unreachable from the step: only multibody inverse kinematics reaches it, and the
  boundary lint file bans that entry point.
- Its `identity` names the solver behind it, the solver's version and what the solver was
  patched with, and says nothing of the host. Two backends of one identity are of one solver
  source, and no more is said: not that the solver's own dependencies are the same versions,
  nor the backend's code around it. In a journal the boundary build ID of its header covers
  those, `Cargo.lock` and the backend's crate being among its inputs
  (`crates/app/README.md`, "The session"), and a replay compares it first. A caller that
  hands `restore_checkpoint` bytes from anywhere else has the identity alone, and holds
  itself that the build that wrote them is its own.
- It validates every value it is given by this crate's predicates and adds no rule of its
  own on them, applies the same-body, step-input and query-parameter rules ("Validity"
  above), and never aborts on a row's bytes: a refused value is logged and the call does
  nothing, `create_body` and `create_joint` return the `Invalid` as `InvalidData`;
  `conformance::validity` holds it to this on the rows it lists. It compares before it mutates:
  an equal value changes nothing and wakes nothing. It converts what reaches a row, an event or a query answer to `Scalar` exactly,
  and never produces a NaN in a persistent column deliberately.
- The order of the lists in `StepOutput` is free; this crate sorts what is observable.
- A call for a key it does not hold does nothing and logs at target `physics`; it never
  panics on a key. `create_body` is never called for a key it holds.
- A backend that binds a region's collision meets "A region's collision" below: it holds
  the structure by `Arc` and never copies a mesh, so the shape its solver reads is the
  structure's own, in the live world, in a copy and after a restore; it states the
  collider's mass and computes none from the shape, writes a `MeshVersion` where its
  bytes would hold a mesh, and overrides `copy` and `restore_copy`; its builder meets
  `MeshBuilder`'s obligation. One that binds none implements neither method, and one that
  wraps another forwards `bind_collision`, `unbind_collision`, `copy` and `restore_copy`
  to it.

**A region's collision** (architecture sections 9.4, 10 and 13; D174. "What holds each
rule" below names the test that holds each sentence)

- **What it is.** A region's static collision, its terrain and its static scenery
  together, is one cooked asset of the simulation kind `physics::collision_mesh`:
  triangles in simulation space and one surface. It is no entity and no row: it has no
  `Collider`, no `Transform` and no `BodyHandle`, it is in no baseline, in no snapshot's
  rows and in no world hash's rows, and `Physics::body_count` does not count it. A world's
  solver has it *bound*, as one fixed collider at the origin, and a process holds one
  copy of it however many worlds, prediction slots and readers hold it. A `Collider` row
  stays what places a primitive, under the bound of 64 in a prediction world; a mesh is
  never a row's shape ("Not in this crate yet").
- **Its name.** A region has at most one collision, and names it by a rule and by no
  field: `collision_name(region)` is `regions/`, the region's ID as sixteen lowercase
  hexadecimal digits, `.collision` (`regions/000000000000002a.collision` for region 42),
  and `collision_asset(region)` is `AssetId::from_name` of it. The cook publishes the
  region's mesh under that name and lists it in the region's asset set; every reader asks
  a region's `PinnedTable` for that one reference. A region whose table does not hold it
  has no static collision. Nothing scans a table for the kind, and a `CollisionMesh`
  under any other ID is an asset like any other: readable through a table, bound into no
  solver.
- **The cooked form**, `FORMAT_VERSION` one, which `MeshSource::encode` writes and
  `MeshSource::decode` reads: little-endian, every field at its fixed width in the order
  listed, with no alignment and no padding; a scalar is its canonical bits (`Canonical`)
  at the width of the build's `Scalar` (S bytes). A preamble of two `u32`s, the format
  version and S; the surface's friction, then its restitution, each a scalar; the
  surface's `groups.membership`, then `groups.filter`, each a `u32`; the vertex count, a
  `u32`, then each vertex as three scalars (x, y, z); the triangle count, a `u32`, then
  each triangle as three `u32` indices. A mesh of V vertices and T triangles is
  `24 + 2S + 3SV + 12T` bytes: 40 + 24V + 12T at S = 8. It names no other asset, so its
  dependency list is empty. It holds no acceleration structure, no normal and no bound.
  It holds no `-0.0`: `encode` writes a `-0.0`, in a vertex's component or in the
  surface's friction or restitution, as `0.0`, and `decode` refuses a scalar that is one.
  A built structure's bounds are minima and maxima of the vertices' components, and
  which zero a minimum of `0.0` and `-0.0` gives can differ between x86-64 and AArch64 in
  the pinned crates (`lactose-physics-rapier`'s README, "Known gaps"), so a mesh holding
  both in one component could have a `structure_hash` of its host; with no `-0.0` in the
  form, no build is handed one.
  `decode` refuses another format version or S (`VersionMismatch`), and bytes that end
  inside a field, a count the remaining bytes cannot hold (before it allocates for it),
  bytes left over and a scalar that is `-0.0`, named by its field and a vertex's index
  (`InvalidData`), the first of them in the bytes' order; it reads integers and canonical
  bits alone, so a decode is bit-identical on every host. A change of scalar width is a
  cook change, as it is for every simulation asset.
- **The mesh rules**, which `MeshSource::validate` is the one implementation of, in this
  order, the first failure the answer, each an `InvalidData` naming what failed and the
  index of the vertex or triangle: the surface's friction, then its restitution, finite
  and zero or positive (`-0.0` is zero); at least one triangle; at most `u32::MAX`
  vertices and at most `u32::MAX` triangles; every component of every vertex finite and
  then at most `f32::MAX` in magnitude (past it a difference of two components can
  overflow, and an answer then holds a NaN whose bits are the host's; a cook's `f32`
  positions, widened, never reach it), in vertex order; then for each triangle in order,
  each index below the vertex count, and its three vertices three distinct points (no two
  equal in all three components, `-0.0` equal to `0.0`). Accepted: three distinct
  collinear points, a vertex no triangle names, two equal triangles, triangles that cross,
  a component of exactly `f32::MAX`, a restitution above one, any `groups`. The
  rules compare and compute nothing, so the answer is the same on every host. They are
  rules of the value, in which a `-0.0` is a zero like any other; `encode` validates
  first and appends nothing for a refused mesh, then writes each `-0.0` as `0.0`, so
  every byte string it writes loads.
- **The loader builds the structure; the cooker emits none.** `CollisionMeshLoader::load`
  is `decode`, then `InvalidData` for a dependency list that is not empty, then
  `validate`, then `MeshBuilder::build`, and the asset's `cooked_len` is the length of the
  bytes it was handed. It runs where a store runs loaders, on a `Background` worker, and
  is inside the determinism boundary on `SimulationAsset`'s obligation: equal bytes give
  an asset with an equal `structure_hash` and equal answers on every host. In a debug
  build it asserts first that its thread's floating-point control state is the
  deterministic one (`lactose_core::thread_class::fp::is_deterministic`), as the step
  does; a thread that entered its `ThreadClass` has it. The backend's half of the loader
  is two traits and one function: `MeshBuilder`, which the loader calls, `BuiltMesh`,
  which it returns, and the backend crate's `mesh_builder()`, which `app` hands to
  `CollisionMeshLoader::new`; an `impl MeshBuilder` is held to the boundary as an
  `impl Loader` of the kind is (`cargo xtask boundary`, D99). The build is
  where the floats are, so it is under architecture section 8.2 like the step it feeds,
  in the one crate that may name the solver's math; a structure in the cooked bytes would
  put the backend's layout in a pack, make a pack a function of the host that cooked it,
  and need a decoder that trusts it or a validator as costly as the build. A mesh the
  loader refuses fails its load, so the region's set never pins (`Readiness::Failed`,
  which the store's driver reports) and no world sees it.
- **The builder's obligation** (`MeshBuilder`, `BuiltMesh`; `lactose-physics-rapier`'s
  `mesh_builder()` is the one a shipped binary uses). It takes the vertices and triangles
  as given: no welding, no reordering, no orientation. For equal sources it returns
  structures with equal `structure_hash`es and equal answers, on every host, on whichever
  thread, whatever ran there before; every float goes through the backend's pinned math
  crates; it reads no clock, no randomness, no thread identity and no global state. It
  computes no mass, volume, centre or inertia of the mesh and no normal of a vertex or an
  edge ("The route to `acos`" below). It is handed what `decode` returned and `validate`
  accepted, so a source with no `-0.0`, and the obligation is for such a source. It
  refuses no mesh `validate` accepts for its content, and never panics on one. What it
  returns never changes: `BuiltMesh` has no interior mutability, no cache and no scratch
  space, and every method takes `&self`. No test here fails for a cache that changes no
  answer or for a lock, so a backend's README names the fields of its `BuiltMesh` type
  and what in its pinned crates shows they hold no interior mutability, re-checked when
  a pin moves, and the rest of this sentence is held by review.
- **When it is bound.** At every physics sync point, after the region modes and before
  the structural log or any row is read, the sync makes one pass, in ascending
  `RegionId` order, over the regions the world holds and the regions it holds a collision
  or a refusal for. A region's collision is *due* when the region is loaded, its table
  (`World::region_assets`) holds `collision_asset(region)`, the typed read of it
  succeeds, and the mesh's `cooked_len` is within the budget; the reference due is the
  `MeshVersion` of that asset and the version the table holds. Where what is bound
  differs from what is due (nothing against something, or another `MeshVersion`), the
  sync calls `unbind_collision(key)` for what is bound and then
  `bind_collision(key, version, surface, built)` for what is due, the region's unbind
  before its bind, region after region. A table that comes to read another version is
  therefore an unbind and a bind in one sync, and the solver never holds two versions of
  one region. The region's mode plays no part: a `Frozen` region's bodies are fixed
  colliders in the solver, and its collision is bound beside them, so a body of a
  `Simulated` neighbour rests on it across the border. No body method is ever called for
  a collision's key, and a collision is never frozen, thawed, moved or written back.
  So a collision enters a solver at the physics sync point of the tick whose input sync
  point installed the region's table, and leaves at the physics sync point of the tick
  in which the region was unloaded or its table replaced: at a tick boundary, from
  recorded state alone (a region's load, its unload and its table are inputs the journal
  holds: `TickInput::assets`, a `RegionBundle`'s assets), so every peer, every replay and
  every re-simulated tick binds and unbinds at the same tick. A driver that wants the
  collision in the solver when the region enters `Simulated` installs the table no later
  than that tick; nothing else is asked of it.
- **Refusals.** A loaded region whose table holds `collision_asset(region)` and whose
  collision is not bound holds a `CollisionRefusal`: `Unreadable(kind)`, the typed read
  failed (`Unsupported` for an entry published from the index because the binary
  registered no `CollisionMeshLoader`, `InvalidData` for an asset of another kind under
  the name); `OverBudget { cooked_len, budget }`; or `Backend(kind)`, `bind_collision`
  failed (`Unsupported` from a backend that binds none, `InvalidData` from one handed a
  structure it did not build). A `Backend` refusal is kept while the table reads the same
  version: the backend is asked again when the version changes or the region is loaded
  again, and each time the sync makes the solver fresh, which is after a collision pass
  that bound or unbound anything while the solver held no body, and after removals that
  left it empty ("The fresh solver" below), and not every tick. The refusal is then
  the same value, so it is not counted or logged again here, though a backend that logs
  its own refusal logs it again. A refusal is state, not an event:
  `Physics::collision_refusal(region)` answers it from the sync that found it until the
  sync that finds otherwise, `CollisionStats::refused` counts the regions that hold one,
  and `CollisionStats::refusals` adds one each time a region's refusal becomes a value it
  was not at the sync before (from none, or from another refusal), which is also when it
  is logged, once, at `WARN`, target `physics`, with the region and the refusal. An
  unloaded region holds none. A refused region has no static collision: bodies pass where
  it would be, nothing panics, and the refusal names a content or a configuration error.
- **A backend that wraps another** forwards `bind_collision`, `unbind_collision`, `copy`
  and `restore_copy` to it. The provided bodies answer for a wrapper that does not, and
  never reach the backend inside. Without the first two it binds no mesh: its regions
  hold `Backend(Unsupported)`, a value that is counted and logged and that a test over
  the wrapper sees. Without the last two its slots hold the bytes, whose restore across
  an unload or a reload is refused `NotFound` ("Snapshot and rollback" below). Each pair
  is forwarded whole or not at all (D143 for the copy), and all four are left to the
  provided bodies only by a test's wrapper whose worlds name no collision (`Twice` and
  `Deviant` in this crate's tests); `Flaky` in `lactose-predict`'s tests forwards all
  four. The provided `restore_copy` restores from bytes, which on Rapier may step on the
  solver pool (`lactose-physics-rapier`'s README, "A region's collision"), so a wrapper's
  restore belongs where blocking is allowed, as a step does.
- **The budget.** `PhysicsConfig::region_collision_bytes` bounds one region's mesh by its
  cooked length: a mesh is within it when `cooked_len <= region_collision_bytes`. It is the
  bound inside the determinism boundary that a region's collision has where the bound of 64
  bounds `Collider` rows and proxies (D139; the milestone 3 plan's decision 5.12). It is in
  cooked bytes because the check is the sync's and what it decides changes the simulation, so
  architecture section 8.2 requires a figure equal on every host: the cooked length is the
  store's size of a version (the length of the cooked bytes as a loader is handed them:
  `lactose-asset-api`, D173), known from a pack's index before any load, and the cook can
  refuse the same figure before it writes. It is not the region's memory budget. That one (the
  plan's decision 5.14) is in bytes of host memory by `AllocTag` and stands outside the
  boundary, `lactose-app`'s driver's (`StreamBudget::region_bytes`): the host bytes a built
  mesh occupies vary with the allocator and the platform, are counted there, and decide nothing
  in a tick. The figure's number is `REGION_COLLISION_BYTES` (D194), which a binary sets and
  the cook refuses a mesh over, chosen from the backend's measured host bytes a cooked byte
  (`lactose-physics-rapier`'s README, "A region's collision") so that a mesh within it fits the
  host budget. Like gravity, every peer of a session sets the same figure. `CollisionStats` is
  what a budget panel and a test read: `bound`, `cooked_bytes` (the sum over the bound meshes),
  `largest`, `refused`, `refusals`. The default, `u64::MAX`, bounds nothing.
- **What a bound collision costs.** Its vertices, triangles and nodes are held once a
  process, in host memory, however many worlds and slots hold it: a bound collision's
  bytes and its copy carry no vertex, triangle or node of the mesh, and a bind, a
  snapshot and a rollback clone an `Arc`. What grows in a solver is contact state: a
  body's contact state against a mesh grows with the triangles within its reach, about
  one manifold a triangle on Rapier, and so does the step. That state is in the
  snapshot's bytes and in a slot's copy, as a body's contacts with any collider are. So
  the bytes, the copy and the step grow with how finely a mesh is cut under the bodies,
  and with neither its extent nor its cooked length: `region_collision_bytes` does not
  bound them, and a small mesh cut fine under a crowd costs more than a large coarse
  one. The first review's probe measured it on Rapier (`density.rs`: one ground of 16 m
  by 16 m, built as a bound collision is, under 16 capsules and 16 balls settled for 120
  steps on one solver thread, 32 contact pairs throughout; Apple M1 at a load average of
  26 to 30, so the counts and bytes are exact and the times are a loaded machine's):

  | Cell | Triangles | Manifolds | Narrow phase, bytes | Its clone | A step |
  |---|---|---|---|---|---|
  | 2 m | 128 | 128 | 60,969 | 24 µs | 0.30 ms |
  | 1 m | 512 | 256 | 125,633 | 59 µs | 0.79 ms |
  | 0.25 m | 8,192 | 2,304 | 371,529 | 126 µs | 0.92 ms |
  | 0.125 m | 32,768 | 5,792 | 914,665 | 395 µs | 2.38 ms |
  | 0.0625 m | 131,072 | 19,718 | 3,255,928 | 1,401 µs | 3.73 ms |

  At cells of 0.25 m the clone of the 32 bodies' narrow phase alone was over architecture
  section 22's 100 µs on that machine. Into a full ring, fifty balls awake on a sheet at
  the density rule's limit, the take was still over it on a quieter M1, and asleep under
  it (`lactose-physics-rapier`'s README, the measurements).
  What bounds the density of a mesh's triangles is the cook's density rule (D174; the
  milestone 3 plan's decision 5.12): the cook refuses a region's collision of which a
  cube of edge 1.25 m, placed anywhere, meets more than 32 triangles' bounding boxes.
  The cube holds what a body whose box is up to 1 m across reaches on Rapier, so such a
  body holds at most 32 manifolds against one region (`lactose-physics-rapier`'s README,
  "What grows with a mesh", has the reach). Of the table's rows the rule admits the
  cells of 2 m and 1 m and refuses the three finer. The rule is the cook's, checked on
  the region's assembled mesh (`tools/cook/README.md`, "The collision kind") by this
  crate's count and figures ("The density count" below); the two figures are D194's. No
  loader and no bind reads them, so the rule is no input to a simulation, and this crate
  states the cost and enforces no density. The rule bounds a body's share and not a
  world's: a slot's cost over a mesh is its bodies near the mesh times that share, and
  the bound of 64 on rows in a prediction world bounds how many bodies meet a mesh
  there, not how many triangles each meets.
- **The density count.** `density_count(mesh: &MeshSource, edge: Scalar, limit: u32) ->
  DensityCount` counts `mesh`'s triangles' bounding boxes as the cook's density rule does:
  whether a cube of edge `edge`, placed anywhere, meets more than `limit` of them, and where.
  Where no cube does, `boxes` is the greatest number a cube meets, and `corner` the low corner
  of a cube that meets it: of the cubes the count compares that do, the least by x, then y,
  then z. Where one does, the count stops at the first such cube it compares, and `boxes` and
  `corner` are that cube's: more than `limit`, and not the greatest. So `boxes` is above
  `limit` exactly when a cube meets more than `limit`, and a `limit` of `u32::MAX` gives the
  greatest count of any mesh. The rule's figures are `DENSITY_EDGE`, 1.25 m, and
  `DENSITY_LIMIT`, 32, each a figure of the cook's rule (D194). The count reads neither: its
  caller gives it both. A triangle's box is closed, and so is the cube: a box is in the cube
  when, on every axis, its high side is at or above the cube's low corner and its low side is
  at or below the cube's far side, compared exactly and not as the sum rounds. Touching counts,
  as parry's `intersects` counts it. So the count is the rule's own, of the mesh as its
  vertices are written, and has no margin: the cook refuses what the rule's sentence refuses
  and nothing else, and the solver's count for a body whose box is up to 1 m across is never
  above the greatest count, since the cube holds that body's reach. A flat sheet laid along two
  axes, of square cells of 2 m, 1 m or 0.5 m, two triangles a cell, counts 8, 18 and 32
  wherever it is moved to, whether its vertices are exact in binary or round: the cube's far
  side falls at least a quarter of a metre inside a cell of each. A sheet of 0.25 m cells
  counts 98, and one of 0.125 m cells 288, where its vertices are exact; there the cube's far
  side touches a row of cells, and where the vertices round a row may stand off by the
  rounding, so the count is that or less. The cubes compared come from the boxes: for each box,
  in the triangles' order, the cubes that hold it and whose low corner's x is its high side, by
  y and then by z ascending. So at or under `limit` the answer is a function of the boxes and
  not of the triangles' order, and over it the cube found depends on that order. `corner`'s
  coordinates are high sides of boxes, and its y may be of a box the cube does not meet. Two
  earlier forms of the count are ruled out. A window wider than the cube and open on its far
  side: at 1.5 m a 0.5 m sheet whose vertices round let a fifth row in and counted 50, where
  the cube meets 32 (lane `cook-collision`'s finding and the planner's ruling on it). And a
  count of the greatest alone: it held every box's near boxes at once and counted a mesh far
  over the limit whole, so that 4,000 triangles of about 0.1 m scattered through a 2 m cube
  took 39 s to refuse, and a sphere of 8,100 triangles 5.5 s and 515 MB (the first review's
  finding and the planner's ruling on it). Its time grows with the boxes counted and, for each,
  with the boxes in the grid's cells about it and with the boxes in its slab on x once for each
  distinct height among them: a flat sheet has one height, and a surface whose heights differ
  has up to as many as the slab holds. A box's near boxes are found when it is counted, through
  a grid of cells in levels of doubling edge, each box at the level of its size, so one large
  triangle among small ones costs what a small one does. Triangles much longer than the cube's
  edge share the cells of their level whether they are near or not, and each is compared with
  every other there. Its memory is the grid and one box's near boxes. The count runs until the
  first cube over `limit`: a mesh that is dense throughout stops at one of its first boxes, and
  a mesh at or under `limit` is counted whole. In release on an Apple M1 at a load of about 5,
  at `DENSITY_LIMIT`: a flat 0.5 m sheet of 4,608 triangles took 18 ms, and of 131,072
  triangles, a region of 128 m, 0.62 s; a 1 m sheet of 32,768 triangles whose every vertex has
  its own height, as a terrain's has, took 0.26 s; 8,000 slivers 0.5 m apart took 10 ms at 4 m
  long and 0.36 s at 4 km; the scattered 4,000 triangles were refused in 1.2 ms, 64,000 of them
  in 40 ms, and the sphere of 8,100 in 3.9 ms, at a peak resident size of 3.5 MB, the mesh's
  own included. At a `limit` of `u32::MAX` every mesh is counted whole, and the greatest count
  of a dense one costs by nearly the cube of the triangles within a few metres: 1,000 of the
  scattered triangles took 0.88 s. No reader in the tree asks that of such a mesh. Its
  arithmetic is IEEE addition, subtraction, division, floor and comparison, so its answer is
  the same on every host. It is stated for a mesh `MeshSource::validate` accepts. It refuses
  nothing, and nothing in this crate calls it: its readers are the cook, which gives it
  `DENSITY_LIMIT` and refuses by the answer, and `lactose-physics-rapier`'s test of the rule in
  the solver (`src/density.rs`), which makes the cook's call.
- **Its key.** In a solver, in a query's hit and in an event's `other`, a region's
  collision is `collision_key(region)`: the cooked `Net` key of `xxh64`, seed zero, over
  the bytes `physics::region_collision` and the region's ID as eight little-endian bytes.
  It names no entity; `Physics::collision_region(key)` gives the region back for a bound
  collision's key and `None` for every other key, and `Physics::is_body` of it is false.
  No runtime, predicted or placeholder key equals it. A cooked entity's key equals it
  with the chance of a 63-bit hash collision, and the collision then has the key: while a
  collision is bound under a key a row with that key is no body. The collision pass
  removes the body such a row was before it binds (`remove_body`, the handle row with
  it), and afterwards the row is skipped and logged as a refused body is, and retried
  when it changes.
- **The fresh solver** (D124). "An empty solver is a fresh solver" counts bodies alone.
  The bytes kept at `setup` name no collision, so restoring them leaves the backend with
  nothing bound; whenever the sync restores them it binds again, in ascending region
  order and before it creates a body, each collision the pass of that sync left bound.
  It restores them also straight after a pass that bound or unbound anything while the
  solver held no body. So a solver that holds no body is the setup bytes' world with the
  bound collisions added in ascending region order, whatever order their regions came
  and went in, and a world reloaded in place, in one frame or two, with bodies or with
  none, has the physics state of a fresh process loading the same rows with the same
  tables (in Rapier, every byte but the broad phase's count of the steps taken, which no
  world hash reads): both bind every due collision in region order into a fresh solver and then
  create from the rows (architecture section 15.5's first test, which would otherwise
  fail for a world whose regions arrived out of order before its first body). A bind
  the backend accepted is accepted again whenever the key is free, which is the
  backend's obligation. While the solver holds a body, its state depends on the history
  of binds and unbinds as it does on the row history, and that history is recorded
  state.
- **Contacts, events and queries.** To every body, sensor and query a bound collision is
  a fixed collider at the origin that is solid, has `events` unset, and has the surface's
  friction, restitution and groups: a body rests on it, slides over it and sleeps on it
  as on a fixed collider, and is met from either side of a triangle. Events of a pair it
  is in go to the other side alone, under the rules of that side's own `Collider::events`
  and threshold, with `other` the collision's key; a sensor and a collision are a pair
  exactly when a sensor and a fixed collider are, and the trigger goes to the sensor's
  entity alone. No event's `target` is a collision's key and no `BodyState` is reported
  for one. When a collision is unbound, each pair it was in ends as a pair with a removed
  fixed collider ends, and a body that rested on it is awake at the next step. Queries
  admit it under its key with the surface's groups, from the step of the tick that bound
  it, as for any change a sync makes; a mesh is a surface with no inside, so a ray or a shape
  that starts beyond it hits it from that side, `RayHit::normal` and `ShapeHit::normal`
  point to the side the query came from, and a shape that touches no triangle overlaps
  nothing.
- **Snapshot and rollback carry the reference, never the mesh.** A `WorldSnapshot` holds
  the region's `PinnedTable`, which is handles. A `PhysicsSnapshot` holds, in the
  backend's part, the backend's copy, in which each bound collision is its key, its
  `MeshVersion` and a clone of the structure's `Arc`; and in this crate's part each
  region's `BoundCollision` or `CollisionRefusal` and the `refusals` count. Taking a
  snapshot copies no vertex, triangle or node; `PhysicsSnapshot::size_in_bytes` and
  `hash` are of bytes in which a bound collision is a fixed collider with the sixteen
  bytes of `MeshVersion::encode` where its shape would be, so two solvers that hold no
  body and differ only in the mesh under one key and version write equal bytes until a
  step, after which the broad phase holds each mesh's bounds, so the bytes then differ as
  the meshes' bounds do. The
  bytes and the copy do hold each body's contact state against a mesh, which grows with
  the triangles within the body's reach ("What a bound collision costs" above).
  `restore` hands the copy to `restore_copy` and takes the
  bookkeeping from the snapshot: it calls neither
  `bind_collision` nor `unbind_collision`, reads no table, builds nothing and copies no
  mesh, whatever the live world holds. After a rollback across an unload the solver
  holds the region's collision again, as the world restored beside it holds the region
  and its table, and the re-simulated unload unbinds it at the same tick; across a
  reload the slot's copy still holds the earlier version's structure, which its `Arc`
  kept alive whatever the store has unloaded since. The strong count of a structure is
  one for the asset, one for each solver that has it bound and one for each copy taken
  while it was bound, and nothing else: a backend keeps exactly one clone a world and one
  a copy, and no reader outside this crate can reach the `Arc` to keep another. The
  count shows that nothing was built again; it is of the structure the builder returned
  and cannot show that a backend did not copy what is inside it, so the backend's own
  test shows the shape its solver reads is the structure's own, by identity, in the live
  world, in a copy and after a restore ("What holds each rule", the backend's bind). A
  backend that binds a collision therefore overrides `copy` and
  `restore_copy`: the defaults go through the bytes, and `PhysicsBackend::restore` of
  bytes takes each mesh from the world being replaced (each collision the bytes name
  must be bound there under the same key with an equal `MeshVersion`, else `NotFound`
  and the world unchanged; a collision bound there that the bytes do not name is
  unbound). The one byte restore this crate makes is of the setup bytes, which name
  none. A journal checkpoint's bytes meet the constraint by `restore_checkpoint`, which
  binds each collision they name from its region's table first.
  `lactose-predict` changes no signature: a ring slot holds the two snapshots as before.
- **The asset's own queries.** `CollisionMesh::cast_ray` and `cast_sphere` ask one mesh
  with no world: what the boom calls in the presentation schedule and again at the late
  latch, on the `&CollisionMesh` behind an `AssetHandle<CollisionMesh>` it took from the
  region's pinned set by the ID of `collision_asset(region)`. They are
  in simulation space, apply no `CollisionGroups` (a caller that filters reads
  `surface()`), hit a triangle from either side, and answer nothing for a parameter the
  query-parameter rule refuses, a centre that is not finite, or a radius that is not
  finite and above zero. A sphere that starts touching answers a distance of zero. The
  answer depends on the mesh and the arguments alone: equal on every host, from every
  thread, while any world that has the mesh bound steps. This is the same structure the
  solvers hold, so there is no second copy of the collision for presentation.
- **Who holds it, and on which thread it is read.** One built structure is held by: the
  asset, which the store's published state, each `PinnedTable` naming it (a world's
  region resource, each `WorldSnapshot` of it, the driver's clones)
  and each `AssetHandle` keep alive; each solver that has it bound; and each backend copy
  a prediction slot holds. It is read by three kinds of reader at once: a stepping
  world's solver, on that world's solver pool during `step` and on the frame workers that
  ask `Res<Physics>`; a prediction world's solver, likewise on its own pool and workers;
  and the boom, on the presentation schedule's jobs and again at the late latch, which
  rechecks it with a few sphere casts (architecture section 5.3), through
  `&CollisionMesh` and never through a world, a `Physics` or a solver. Before any of
  them, the loader's build ran on one `Background` worker with the mesh visible to
  nobody else. The asset is immutable from the moment the loader returns it, which is
  before a store can publish it: its fields are private, its one constructor is the
  loader, it has no `&mut self` method, it is not `Clone`, `BuiltMesh` forbids interior
  mutability, and a holder has it by `Arc` or by shared reference, neither of which
  gives `&mut` while another holder exists; a backend binds by cloning the `Arc` and
  never writes through it. What is shared between threads is therefore read-only
  memory and the `Arc`'s reference count, which changes only when a holder is made or
  dropped: a bind, an unbind, a copy, a slot's eviction, a handle; never in a query, and
  never in a step. No engine code reads the count to decide anything, and none takes
  `&mut` through the `Arc` (`Arc::get_mut`, `Arc::make_mut`): the bans that hold this are
  in "What holds each rule". A test reads the count, through `conformance::holders`,
  only while every world that holds the mesh is driven from the reading thread and is
  between ticks; read beside a stepping world or a rollback on another thread it is a
  number that was true at some moment. A query or a step of a bound mesh takes no lock
  for it. Whichever holder lets go last frees the structure on its own thread, and
  nothing observable depends on which. The last holder is often not the unload: each
  prediction slot taken while the region was loaded holds the mesh, by its
  `WorldSnapshot`'s table and by its backend copy, until the ring evicts it, a ring's
  depth of ticks later, and the boom's handle holds it until the region's release reaches
  the render side. So the free may land on a slot's eviction, inside a tick, or on
  presentation, and nothing here moves it off a frame: that is accepted at the cost
  measured, a last drop of 0.5 to 1.8 µs at the median and 22 µs at the most for meshes
  of 8 thousand to a million triangles on an Apple M1 (`lactose-physics-rapier`'s
  README, "A region's collision"), and the free's time at the largest budgeted mesh on
  the three platforms is among the measurements owed there, since an allocator that
  returns the memory to the system may take longer. `lib.rs` asserts `CollisionMesh`,
  `dyn BuiltMesh`, `dyn MeshBuilder` and `CollisionMeshLoader` `Send + Sync`.
- **The store** (`lactose-asset`'s residency, D173, as written). The region's asset set
  names `collision_asset(region)`, so the driver's `AssetResidency::hold` on the set
  loads the mesh at the region's priority and keeps it resident, and `pinned(hold)` is
  `Ready` with the region's `PinnedTable` once every version of the set is published, the
  build included. Arrival is the driver journaling that table, the simulation installing
  it at an input sync point, and the physics sync point of that tick binding. Departure
  is the journaled unload and the physics sync point of its tick unbinding; the driver's
  `release(hold)` is independent of it, the store unloads the version by its own rule,
  and the structure is freed when the last handle and the last `Arc` are dropped, so a
  prediction slot that still holds it keeps it past the store's unload, as content the
  store no longer charges (D173). The store's budgets and this crate's are in one unit, a
  version's size. The renderer's `admit` and `release` (D172) are given the same pinned
  set and are asked nothing here: whether a region is shown and whether its collision is
  bound are independent. Every binary whose worlds step registers the loader, or its
  worlds refuse the region's collision (`Unreadable(Unsupported)`) where a peer's bind
  it; `app`'s one list of loaders is what keeps peers equal.
- **The route to `acos`** (`docs/verification.md`, the glamx row; D145). A triangle mesh
  reaches the platform library's `acos` and `cos` by two routes in the pinned crates, and
  both are closed by refusing what reaches them, by construction, before any world binds
  a mesh. *Mass:* parry diagonalises a trimesh's inertia through glamx's eigen
  decomposition. A mesh is never a row's shape, so no density meets one; a bound
  collision's collider has its mass stated zero, for which Rapier's
  `ColliderMassProps::mass_properties` answers the default without asking the shape
  (`rapier3d-f64` 0.36.0, `src/geometry/collider_components.rs`); it is attached to
  nothing whose mass is summed; the builder computes no mass property; and the backend
  never calls `Collider::volume` or `Collider::density` of a bound collision's collider,
  the two accessors that ask the shape for its mass properties whatever mass is stated
  (`src/geometry/collider.rs`; nothing in the pinned Rapier calls either). *Pseudo-normals:*
  `VectorExt::angle`'s `acos`, in `TriMesh::compute_pseudo_normals`, which parry calls
  only for a mesh built or flagged with `ORIENTED` or `FIX_INTERNAL_EDGES`, or changed
  after it has them (`parry3d-f64` 0.31.1, `src/shape/trimesh.rs`). The builder builds
  with `TriMeshFlags::empty()`, which builds the BVH and nothing else, and the structure
  is never changed. What this refuses is named under "Not in this crate yet": a mesh with
  mass, and internal edge correction. The platform-library trace of D145 over the build,
  a step with a sphere, a capsule and a cuboid in contact with a mesh, the three world
  queries and the asset's two, run on macOS before the first recorded scene over a mesh,
  reached no site but the broad phase's `log2`, which D145 closed
  (`lactose-physics-rapier`'s README, the trace).

What holds each rule. The test backend (`tests/common/fake.rs`) implements
`bind_collision` and `unbind_collision`, recorded in its call log, and overrides `copy`
and `restore_copy`
with a copy that holds each bound structure by a clone of its `Arc`, as every backend
that binds does: its default copy is the bytes, whose restore across an unload is refused
`NotFound`. The test builder, `Listed`, is beside it, so `lactose-predict`'s tests
include both by the path they already use. `Bare`, in
`tests/collision.rs`, is the test backend wrapped with what the trait requires forwarded
and neither collision method: the backend that binds no mesh.

| Rule | Test | Where |
|---|---|---|
| The name and the key are functions of the region alone; no entity key of the tests equals one | `a_region_names_its_collision_by_one_rule`, `a_collision_key_is_a_cooked_key_of_the_region_alone`, `a_region_names_its_collision_and_no_entity_shares_the_key` | `src/collision.rs`, `tests/collision.rs` |
| `MeshVersion` is sixteen bytes both ways | `a_mesh_version_is_sixteen_bytes_both_ways` | `src/collision.rs` |
| The default budget is `u64::MAX`, which bounds no mesh, so a world a test configures refuses none for its size | `the_default_budget_bounds_no_mesh` | `tests/collision.rs` |
| A backend that implements neither method binds nothing, keeps no reference and is unchanged; the provided bodies of a wrapper that forwards neither never reach the backend inside | `a_backend_that_binds_no_mesh_refuses_the_bind_and_ignores_the_unbind`, on `Bare`, whose call-log assertion fails if a call reaches the fake inside, which logs both | `tests/collision.rs` |
| A backend that wraps another forwards `bind_collision`, `unbind_collision`, `copy` and `restore_copy`: over the wrapper a region's collision is bound and not refused, and a rollback across its unload restores it from the slot | `a_wrapped_backend_binds_a_region_collision_and_rolls_it_back`, over `Flaky`, which forwards all four, in `lactose-predict`'s `tests/physics.rs` | `lactose-predict`, `tests/physics.rs` |
| A backend's builder is inside the boundary: a shipped `impl MeshBuilder` in a crate outside it is a finding of `cargo xtask boundary` (D99) | `a_mesh_builder_outside_the_boundary_is_reported` | `tools/xtask`, `src/boundary.rs` |
| The type-level promises: `Send + Sync`, the asset kind, the loader, the plain values, the three shape kinds | The assertions of `lib.rs` | `src/lib.rs` |
| The loader's thread is in the deterministic floating-point state | The `debug_assert!` at the head of `CollisionMeshLoader::load`, which every debug test that loads a mesh runs | `src/collision.rs` |
| The cooked form, field by field and at the stated byte counts | `the_cooked_form_is_the_stated_bytes`: an encoder written from the statement above gives `encode`'s bytes, and `decode` gives the value back | `tests/collision.rs` |
| The cooked form holds no `-0.0`: `encode` writes one as `0.0`, in a vertex's component, the friction and the restitution, and `decode` refuses each (`InvalidData`); a mesh whose source held one is the mesh of the source with `0.0` there, on three platforms | The `-0.0` rows of `conformance::mesh_validity`, through `the_loader_holds_the_mesh_rules` and `the_builder_holds_the_mesh_rules`; and `conformance::terrain`, whose source has `-0.0` in its origin vertex, in the recorded session below, which records its `structure_hash` | `tests/collision.rs` here and in `lactose-physics-rapier`; `tests/sour.rs` there |
| The mesh rules in their order, each pair of a triangle's three vertices compared and each component bounded by `f32::MAX` in either sign; the loader's order; nothing built for a refused mesh; every accepted edge built and hit, a component of exactly `f32::MAX` among them | `conformance::mesh_validity`, through `the_loader_holds_the_mesh_rules` (the test builder) and `the_builder_holds_the_mesh_rules` (Rapier's) | `tests/collision.rs` here and in `lactose-physics-rapier` |
| The asset's queries: both sides, edges and vertices, misses, a sphere that starts touching answering zero whichever way it moves, the refused parameters; asking changes nothing, in whatever order the list is asked; built again, the same structure | `conformance::mesh_queries`, through `a_mesh_answers_the_listed_queries` in both crates | the same two files |
| Bound exactly while the region is loaded and its table reads the asset, whatever the mode; in ascending region order, before any row call; no body call for the key | `a_collision_is_bound_while_its_region_is_loaded_and_its_table_reads_it`, on the call log | `tests/collision.rs` |
| Another version is an unbind then a bind in one sync | `a_reload_unbinds_the_old_version_and_binds_the_new_in_one_sync` | `tests/collision.rs` |
| The budget: a mesh one byte over is refused with the value and counted once, and the same mesh is bound in a world set up with a figure one byte larger; `CollisionStats`'s figures (the test `budgets` names for this budget) | `a_mesh_over_the_budget_is_refused_and_counted_once` | `tests/collision.rs` |
| `Unreadable` and `Backend` refusals by kind; a `Backend` refusal not asked again until the version changes, the region is loaded again or the solver is made fresh | `a_collision_that_cannot_be_read_or_bound_is_refused_by_kind` | `tests/collision.rs` |
| A row with a bound collision's key is no body | `a_row_with_a_bound_collision_key_is_no_body` | `tests/collision.rs` |
| The fresh solver: the setup bytes restored, then every bound collision in region order, then the bodies; with no body, after every pass that changed what is bound | `an_emptied_solver_gets_its_collisions_bound_again_in_region_order` and `collisions_bound_in_any_order_with_no_body_are_held_in_region_order`, on the call log; `a_reload_in_place_over_a_collision_is_a_fresh_process`, bit for bit on Rapier, with bodies and with none and the regions arriving in descending order, at a tick off the broad phase's eight-step cycle; `few_movers_among_many_after_a_reload_in_place_over_a_collision_are_a_fresh_process`, by world hashes on Rapier, where that cycle decides when the broad phase's optimiser runs | `tests/reload.rs` here and in `lactose-physics-rapier` |
| Events go to the other side alone; no target is a collision | `a_collision_sends_events_to_the_body_alone` | `tests/events.rs` |
| An unbind ends each pair the collision was in as a removed fixed collider's would, and a body that slept on it is awake at the next step | `an_unbind_ends_each_pair_and_wakes_the_body_that_rested_on_it`, on Rapier | `lactose-physics-rapier`, `tests/collision.rs` |
| A hit names the collision by its key; `collision_region`; `exclude`; the groups | `a_query_names_a_collision_by_its_key` | `tests/queries.rs` |
| A snapshot carries the reference; a restore binds nothing, reads no table and builds nothing; the holders' counts, read through `conformance::holders` between ticks on the thread that drives the world | `a_snapshot_carries_the_reference_and_a_restore_binds_nothing`; `conformance::region_collision` | `tests/snapshot.rs`; below |
| `refusals` is in the snapshot | `a_refusal_is_counted_once_across_a_rollback` | `tests/snapshot.rs` |
| On a real backend: bodies held up, the events, the queries across a reload and an unload, the resumed hashes, the holders' counts (nothing was built again), bytes that carry no vertex, triangle or node of a mesh, the byte restore's rule | `conformance::region_collision`, through `a_region_collision_is_equal_under_every_pool_size_and_layout` | `lactose-physics-rapier`, `tests/collision.rs` |
| Equal under every pool size where Rapier's parallel paths run: more than 64 pairs updated in a step and 256 or more manifolds in one pair, both read from the narrow phase and asserted, under pools of 1, 2, 3, 4 and 8 threads through a reload, a restored copy and a byte restore | `a_region_collision_is_equal_under_every_pool_size_where_the_parallel_paths_run` | `lactose-physics-rapier`, `src/parallel.rs` |
| A rollback over a region's collision restores no mesh, only its reference | `a_rollback_over_a_region_collision_restores_no_mesh` | `lactose-predict`, `tests/physics.rs` |
| The backend's bind: the mass stated zero, no flag, no pseudo-normal, no topology; no mesh copied: the bound collider's shape is the structure's own, `Arc::ptr_eq` of the collider's `shared_shape().0` and the shape the structure holds, in the live world, in a `copy()` and after `restore_copy`; another builder's structure refused | `a_bound_mesh_has_no_mass_and_no_flag`, `a_bound_mesh_is_the_structures_own_shape`, `another_builders_structure_is_refused`, which replaced `the_backend_binds_no_mesh_yet` | `lactose-physics-rapier`: unit tests in `src/`, which see the solver's collider set, and `tests/collision.rs` |
| Three readers at once. Four threads each run `conformance::mesh_queries` of one mesh in a loop, each from a `first` of its own so each asks in its own order, while a world that has the mesh bound steps, which steps once every reader has begun. Each reader also asks one ray between two readings of an epoch the stepping thread makes odd for the whole of each tick, and the test asserts that some ray was asked wholly inside a tick, which shows the queries ran while ticks did, though not that they ran beside the tick's own work, since a ray that wins a lock the tick takes while the tick waits for it counts: every value every thread returns equals the value one thread returned before any other started; the stepping world's hashes equal, tick for tick, those of the same run with no reader; and `structure_hash` and `holders` are afterwards what they were before. A cache that changes no answer, or any lock the tick takes, passes this test, and review holds that the query path takes none (`lactose-physics-rapier`'s `src/mesh.rs` holds no lock, cell or atomic): the backend's README states its structure's fields and what its pinned crates hold, and review holds the rest | `a_mesh_is_queried_from_four_threads_while_a_world_steps_on_it` | `lactose-physics-rapier`, `tests/collision.rs` |
| No engine code reads a structure's count to decide anything, takes `&mut` through a shared structure, or asks a bound collider's shape for its mass | Bans in the boundary `clippy.toml`, which is one text copied into every boundary crate and pinned by `tools/xtask`: `Arc::strong_count`, `Arc::get_mut`, `Arc::make_mut`, `SharedShape::make_mut`, `Collider::shape_mut`, `Collider::volume` and `Collider::density`, in the reference file, every crate's copy and the pinned list together; `conformance::holders` carries the one `#[expect]` for the count, and a test that needs another states why | `crates/core/clippy.toml` and its copies; `tools/xtask/src/boundary.rs` |
| A recorded session over a cooked mesh hashes equal on three platforms, in every SOUR mode: the world hashes, the physics hashes, `structure_hash` and `mesh_queries`' hash | `lactose_physics_rapier::sour::a_region_collision_is_recorded` and its `::physics` stream, listed in `tools/xtask/ci-policy.toml` in the same commit (D145) | `lactose-physics-rapier`, `tests/sour.rs` |
| The cook writes the kind in the stated bytes: a source's export encodes and loads; a region's one mesh is written under its name, its parts in an order that is a function of the sources, and parts whose surfaces differ are refused; a region's collision over the cook's density rule (`tools/cook/README.md`, "Its density") is refused at the cook | `a_source_exports_its_collision_in_the_stated_bytes`, `the_export_reads_the_finest_level_alone`, `the_export_offsets_each_clusters_triangles_to_its_own_vertices` and `the_export_leaves_out_a_triangle_of_two_equal_positions`, `collision-impl`'s. Lane `cook-collision`'s: `the_collision_kind_writes_a_region_mesh_under_its_name`, and the density rule's three tests: the cook's refusal of a region over the rule, by a mesh of equal triangles, `a_region_collision_over_the_density_rule_is_refused`; a level sheet at the limit that cooks wherever it is moved or turned about the vertical, `a_level_sheet_at_the_limit_cooks_wherever_it_is_moved_or_turned`; and the manifolds a ball of radius 0.5 m holds on a mesh at the rule's limit, counted in the solver and never above the figure, `a_body_holds_no_more_manifolds_than_the_density_rule_admits`; the count's own, in `src/density.rs` here | `tools/cook`, `tests/region.rs`; the count in the solver, `lactose-physics-rapier`, a unit test under its `src/`, `src/density.rs`, since no test outside that crate's `src/` can count a pair's manifolds in the backend's world |

**The scalar** (architecture section 16)

- Every quantity here is a `Scalar`, `Vec3` or `Quat` of `lactose_math`; no `f32` or `f64`
  appears in the surface. Every component is its scalars first, then a tail whose size is
  a multiple of eight bytes, and `lib.rs` asserts each size as `n * Scalar::BYTES + tail`,
  so no padding would change under a four-byte scalar. Milestone 1 decided the width, 64-bit,
  and builds no 32-bit branch (architecture section 16, D146).
- What a switch would change: `lactose-math`'s `Scalar` and the `Scalar::NAME` tag (`Scalar64` to
  `Scalar32`, a schema change every save and cook sees), and in `physics-rapier` the
  crates `rapier3d-f64` and `parry3d-f64` become `rapier3d` and `parry3d`. Nothing in this
  crate changes, and a backend converts between `Scalar` and its own float at the
  boundary of each call, exactly in either direction when the widths agree.

## Not in this crate yet

- A mesh as a `Collider` row's shape: a `ShapeKind::Mesh` with an `AssetRef<CollisionMesh>`
  field on `Shape`, for a mesh that moves, is instanced or belongs to an entity. Not built,
  by decision (D174): a region's cooked scenery is bound with no row, so nothing needs
  it yet. What it would cost when something does: a schema version bump of `Shape` and
  `Collider`, whose layout digest every pinned document and world hash holds; a mass rule,
  since a row's mass may come from its shape's density and a triangle mesh's mass
  properties reach the platform's `acos` and `cos` (`docs/verification.md`, the glamx
  row), so a mesh row's mass must be stated or the route patched first; and a transform
  for the mesh. `lib.rs` asserts `ShapeKind` has its three variants, so the change is made
  there with this paragraph in hand.
- More than one surface on a mesh (a material a triangle), a mesh's bounds, and internal
  edge correction for a body sliding over a flat seam between triangles: no consumer of
  milestone 3 asks, and the last needs the pseudo-normals the route above is closed
  against.
- A bound on how finely a mesh is cut. The contact state a body holds against a mesh, and with
  it the snapshot's bytes, a slot's copy and the step, grow with the triangles within the
  body's reach ("A region's collision", what a bound collision costs), and
  `region_collision_bytes` bounds a mesh's size, not its density. The bound is the cook's
  density rule (D174; the milestone 3 plan's decision 5.12), which lane `cook-collision` holds
  with its count: the cook refuses a region's collision of which a cube of edge 1.25 m, placed
  anywhere, meets more than 32 triangles' bounding boxes, at figures D194 set. No loader and no
  bind reads the rule, it is not one of the mesh rules of `MeshSource::validate`, and a mesh
  over it loads and binds as any other: this crate has no `PhysicsConfig` term and no
  `CollisionRefusal` for density. What would bring one is a mesh that reaches a store from a
  cook other than the tree's, which moves the check to the bind. The count the rule needs is in
  this crate, beside `MeshSource::validate` and not in it, with the rule's two figures as
  constants (`density_count`, `DENSITY_EDGE`, `DENSITY_LIMIT`): lane `cook-collision`'s
  amendment of this surface (architecture section 20). They are here so that the cook and the
  solver's test in `lactose-physics-rapier` read one count and one pair of figures, and a
  figure that moves moves both. Nothing a world runs calls the count or reads a figure: no
  loader, no bind, no `validate` and no `encode`. The count reads no figure and refuses
  nothing: its caller gives it the limit, so that it can stop at the first cube over it, and
  the refusal is the cook's.
- Several colliders on one body: child rows carrying `Collider` and a reference to the
  body, when a shape needs it. One collider per entity today.
- Continuous collision detection for fast projectiles: a `RigidBody` field with a schema
  bump, when the netcode spike's thrown objects show tunnelling. With it, a pair may start
  and stop in one step; the events' order key already tells the two apart.
- Lag compensation's history of transforms and colliders (architecture section 9.5):
  `net`'s, over the `Transform` and `Collider` rows, milestone 4.
- A fold of the snapshot bytes into the world hash: not built, by decision.
  `PhysicsSnapshot::hash` is recorded beside it (D145).
- A per-region body count and the contacts of one body between events: queries a game
  system has not asked for; `Physics::body_count` is the whole world's.

## Proof for milestone 1

The tests in `tests/`, each a nextest test over the real three systems and the test
backend of `tests/common/fake.rs` (which records every call, integrates velocities,
reports every moved body and snapshots its state as bytes), asserting on calls, counts,
orders, bytes and hashes and never on timing. The scenes named "probe" are the design
reviews' probes in their rewritten (round 2) form. `tests/sour.rs` records under SOUR,
which runs the package in workers, repeat, layout and chaos modes (`[harness]` in
`tools/xtask/ci-policy.toml`). What waits on the backend lane: the conformance run with
Rapier, and the size and time of Rapier's snapshot bytes.

| What | How |
|---|---|
| Bodies follow rows | `bodies.rs`: spawn, `cmd.set` of `RigidBody` and `Collider`, their removal, despawn, a move into a frozen region, a thaw, unload and load reach the backend as `create_body`, `set_body`, `set_collider`, `remove_body`, `set_frozen` and `set_velocity` in the stated order, handle rows present exactly meanwhile; the same calls under every `layout_mode` capacity, three seeds, one and four workers and two pool sizes; a refused body is retried when its row changes; a row without a `Transform` is skipped; a mode change freezes and thaws every body of the region once |
| The prediction rule | `bodies.rs`: a proxy is created kinematic, a claimed row with its type, a `Collider` row fixed and a `Fixed` one `Fixed`; a claim and a release are `set_body` with the effective body; a proxy's body change is handed kinematic; a `Fixed` row is handed `Fixed` through a claim, a release and a change of type to it, and placed by a `Transform` write; a server world hands the row's type |
| Row writes | `rows.rs`: a `Mut<Velocity>` write and an impulse in one tick are `set_velocity`, then the step with the command; a `Transform` write sweeps a kinematic body and places a dynamic one; the write-back is never pushed back (probe F with 200 bodies here, 2,000 in `cost.rs`); a `Stage::Post` write is pushed at the next tick, a sleeping body's write to its last pose included; a body without `Velocity` gains one; a `Stage::Physics` write is overwritten for a body the step reports and pushed at the next sync for one it does not; a standing row with a velocity, spawned or thawed as kinematic or made so, holds zero after the next step, and a fixed, a bare and a frozen row keep theirs until then |
| A kinematic body's velocity | `validity.rs`: `conformance::kinematic_velocity` with the test backend under two pool sizes, and ten backends that each break the rule one way (a body put in, thawed or made kinematic not reported, the last of every body, of a collider alone, of a dynamic one, or of one put in with no velocity; every body put in or thawed reported, the velocity it was given reported, what it was given left out of the bytes) each failing it; `lactose-physics-rapier`'s `conformance.rs`: the same run with Rapier, and its `reload.rs`: a world saved on the tick its kinematic body stops, reloaded in place or loaded by a fresh process, hashes at every tick as the one that went on, and so does a fresh process that loads a world whose thrown, fixed or bare body was made kinematic, saved on that tick or later |
| Commands | `commands.rs`: command order (execution order, source key, sequence) under three capacities, two seeds and one and four workers; a `ChannelWriter<PhysicsCommands>` in `Stage::Physics` after the step or in `Stage::Post` fails the build with `ChannelAfterTaker` naming the system, the sync and the channel; a command for a non-body or a missing key is dropped, one for a fixed collider reaches the backend; a dropped spawn's command is dropped (probe B without an input tick); a bound predicted body is named by its `Net` key from the physics sync point on, in commands, `is_body` and `QueryFilter::exclude` |
| Events | `events.rs`: the emission order per tick whatever order the backend reports in (two pool sizes); `Impact` in every touching step above the threshold to the target with `events`, never to one without; `Started` and `Stopped` to both sides; triggers to both sides; each seen once by a `Stage::Post` reader; readers in `Stage::Physics` without the edge and in `Stage::Simulation` fail to build |
| Queries | `queries.rs`: `cast_ray` ties to the lowest key, groups, sensors and exclusion; `cast_shape`; `overlap` appended ascending, each key once, whatever the backend's order; a `Stage::Physics` reader of `Physics` needs the edge after `sets::STEP`; an unordered `Stage::Post` reader of `Transform` reads this tick's rows (probe S1); another exclusive `Stage::Post` system builds only once `Registration::order` orders it (probe S2) |
| Joints | `joints.rs`: a joint waits for both bodies; a body's removal removes it and it waits, then a fixed collider takes it; a value change recreates it and an equal write does not; an emptied reference parks it until its row changes; a despawned body leaves it waiting for that key |
| Snapshot and restore | `snapshot.rs`: `conformance::snapshot_restore` with the test backend under two pool sizes, the production layout and SOUR's, one and four workers, every report equal, the resumed run's backend calls equal to the first run's, and the scene's pending work, velocity write, command, limp bone, freeze and thaw each seen in them; probe B: the re-simulated syncs make the first run's calls and the rows are equal; probe C: a correction is pushed only when named through `corrected`; the predict loop with spawns, despawns, moves, commands, a claim and a release, re-run equal apart from the corrected key's two equal-value pushes; a world restored alone is diffed without clearing and keeps running; the 2^30 rebase diffs without clearing (probe D); a snapshot taken before the first sync restores into a full diff; another resource's snapshot and another tick's are refused and change nothing; `NotFound` without `Physics`; a second `setup` is refused; a scene with pending work at many ticks, a predicted body bound mid-run and one never bound, re-simulated from seven restore points under four layouts, one and four workers and two pool sizes, makes the first run's calls and rows; the unbound-predicted set is carried, emptied by binds and never looked up for a bound body (`src/service.rs` unit test); the conformance run requires after every tick of both runs, and after the restore, that a snapshot's copy encodes the backend's bytes and that its size and hash are theirs, and a snapshot encodes its copy once, on the first call of `size_in_bytes` or `hash`, and takes it writing nothing (`src/service.rs` unit test, D143) |
| The write-back | `rows.rs`: only rows whose bytes changed are stamped; `Teleported` holds the teleport's tick across two further ticks (probe T); a key despawned at the post sync point is skipped; `cost.rs`: 100k entities with 2,000 moved bodies, the write-back stamping exactly the moved rows and the sync pushing none, the microseconds of both printed, and the sync of resting bodies by `Net`, bound predicted and unbound predicted keys; a body reported twice is written the same whichever copy comes first |
| The scalar | The size assertions in `lib.rs`; `types.rs`: no component's layout holds a raw float, every hashed one registers with the world hasher, the handles are `derived` |
| Validity | `src/validity.rs` unit tests: each rule of each predicate refused and its edges accepted (a rotation half the tolerance off unit, the negated identity, `-0.0` as zero, a negative gravity scale, every axis locked, a zero capsule half height, a restitution above one, a zero axis on a fixed or spherical joint, equal limits, the smallest direction an axis may be), the finite-before-bound order, the `BodyDesc` order, every `Rule` and `Invalid` text and the `InvalidData` conversion; `tests/validity.rs`: `conformance::validity` with the test backend under two pool sizes, and 25 backends that each break one rule (a skipped check, a rule of their own, a reordered check, the value before the same-body rule, any step input or query reach, a whole step dropped for one refused command) each failing it; `lactose-physics-rapier`'s `conformance.rs`: the same with Rapier; `lactose-anim`'s `bones.rs` and `format.rs`: `Skeleton::validate` and `Clip::validate` name the predicates' field and rule |
| SOUR | `sour.rs`: a server scene and a prediction scene with a rollback, 150 ticks each, the re-simulated ticks recorded again (the runner requires them equal); and the rolled-back scene ending with the straight run's hashes; the rollback tick holds a post-stage spawn, a despawn and `cmd.set` writes of a transform and a velocity, the tick after it records a command, and a claimed row records `Physics::body_count` and whether that despawned sphere is a body every tick, so a restore that dropped any part of the carried work changes a hash, a lost removal included although the test backend never moves a row for the ghost body |
| The checkpoint's bytes | `checkpoint.rs`: a fresh process that restores them makes the recorded world's next calls and leaves its rows and hashes, with a despawn, a write, a move, a removal and a spawn pending, a frozen region, a body named by its bound key and a region's collision, where one that loads the same rows alone does not; the same of a world no step has run in; each mismatch refused, a table that does not read the version found before the backend is told anything, a backend's own refusal leaving the solver empty, and the right bytes taken after each; a joint and a table that moved on refused at the taking; unit tests of `src/checkpoint.rs`: every record's bytes written out by hand, and every one-byte change of them refused or read as the state they encode. `physics-rapier`'s `checkpoint.rs`: taken falling, piling up on a mesh and settling, and stepped on for ninety ticks on pools of one and four, the world's hash, the physics hash and the rows equal every tick |
| Reload | `reload.rs`: a same-frame reload of every region removes every body, restores the empty world and then makes a fresh process's calls; a one-region reload keeps the solver and the handle rows; a two-frame reload restores at the unload and creates in key order at the load; removals that empty the solver restore it and make the next sync a full diff; a reload across a restore sees the carried despawns; `set_tick` then the full frame makes a fresh client's calls, a one-region reload across `set_tick` keeps the solver and its handle rows, and a rollback to a slot taken after `set_tick` repeats the fresh rebuild; an impulse recorded in `Stage::Simulation` of the reload tick is in that tick's step in the reloaded world and in a fresh process (D126); a post-stage reaction carried by a persistent row and turned into an impulse by the next tick's simulation stage lands at the same step, with equal steps and world hashes, on the straight, one-frame, fresh-process, restore and two-frame paths (D126); `snapshot.rs`: `conformance::empty_restore` with the test backend under two layouts; `lactose-physics-rapier`'s `reload.rs` and `conformance.rs`: the same with Rapier, world hashes equal to a fresh process, and a kinematic body swept through a touching crate by a `Transform` written in `Stage::Post` where a carried `Teleport` places it (D126) |
| The snapshot size | `cost.rs` prints `size_in_bytes` and `snapshot` time for 50 claimed bodies plus 0 to 10,000 statics; the test backend's bytes say nothing of Rapier's, which the backend lane measures against the 100 µs budget |
