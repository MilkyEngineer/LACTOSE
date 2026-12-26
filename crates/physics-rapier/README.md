# lactose-physics-rapier (QUARK)

The physics backend: `lactose-physics-api`'s `PhysicsBackend` over Rapier (`rapier3d-f64`
0.36.0 with `enhanced-determinism`, `parallel` and `serde-serialize`, built from the patched
copy in `vendor/`, see `vendor/README.md`).

| | |
|---|---|
| Tier | backend |
| Determinism boundary | inside |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: implemented.** It passes `physics-api`'s conformance run for pools of one, two and
four threads under two layouts, `physics-api`'s scenes re-run over it, and the SOUR scenes
under `[harness]`, among them the conformance run with its physics bytes and a limited hinge
that reaches the patched `sin_cos` (D123), equal across linux-x64, windows-x64 and
macos-arm64 (nightly 43703297881). `crates/physics-api/README.md` and the trait's
documentation are the contract; everything they say a backend does holds here and is not
restated. This file states what they leave to the backend. Decision D119 is the design.

## The two public items

`mesh_builder() -> Box<dyn MeshBuilder>` is the second ("A region's collision" below;
D174). The first is
`backend(pool: rayon::ThreadPool) -> Box<dyn PhysicsBackend>`. `app` builds the pool, since
the boundary lint file bans here rayon's pool builders, Rapier's `configure_thread_pool` and
`clear_thread_pool` (a test that builds a pool lifts the ban on its one item). Off the pool,
rayon starts its global pool, sized by the core count, so the file also bans rayon's free
functions, iterator sources and bridges, the traits a parallel iterator of a crate's own is
written with, and the public functions of the pinned Rapier and parry found to run parallel
work outside `PhysicsPipeline::step`, the one function that runs on the pool it was handed.
The list is not provably complete: Rapier's and parry's public functions that run parallel
work outside `PhysicsPipeline::step`, beyond those listed, are not banned, nor is stepping a
world without a pool (one made by `PhysicsWorld::new`, or after `set_thread_pool(None)`).
`tests/global_pool.rs` holds at run time that a backend's life never starts the global pool.
Each
of the pool's threads enters `ThreadClass::PhysicsSolver` before the backend is returned (a refused
scheduling class is logged and the thread runs at its default priority).
Rapier's parallel work runs on that pool and nowhere else. The pool's size changes no output:
`tests/determinism.rs` and `tests/conformance.rs` compare one, two and four threads.

The step never waits on work that needs a pool thread to be woken outside rayon's guarantee.
Its waits are rayon's own, which run other work meanwhile and wake every thread they wait on,
or the staged solver's spin on a batch another thread is already running. One of rayon's waits
is for every thread of the pool: the narrow phase broadcasts to all of them when more than 64
contact pairs update. So every thread must be free to run rayon work: the pool is the backend's
alone, no job on it blocks outside rayon, and it is not built with `use_current_thread`.

The pinned Rapier queued the broad phase's deferred tree optimisation as a detached job and
blocked the stepping thread, a pool thread, on its result in a channel. rayon tries to wake a
thread for a job a pool thread pushes to its own deque but does not guarantee it; it relies on
the pushing thread to pop the job, which a thread blocked on a channel never does. So on a pool
of two or more threads a step could hang, and did, in the review's probes, on two and four
threads. The vendored copy runs that optimisation on the stepping thread where it was queued.
A one-thread pool ran it later in the step, at the join, and nothing reads the tree in
between, so the tree, every report and the snapshot bytes are unchanged (`vendor/README.md`).
`tests/pool.rs` steps a small scene, under the broadcast threshold, with every other thread of
the pool held.

What the contract says is logged (refused values, unknown keys, dropped commands) goes to
target `physics`; what only this backend logs (a refused scheduling class, a joint whose
bodies are not in the solver) goes to target `quark`.

## Calls are recorded, the step applies them

Every trait call between steps changes only a bookkeeping keyed by `StableKey`. The step
first applies it to Rapier in ascending key order (removed joints, removed bodies, bodies
created or changed, joints waiting for a handle), then the step's commands in the order the
input holds them, then steps. Rapier's arenas, islands and broad-phase tree are therefore
independent of the order of the calls between two steps (`tests/determinism.rs` builds the
same scene in different orders, with noise, and compares the bytes), but they are a function
of the row history (every create, remove, write and command, in order), not of the rows
alone. A body's results depend on every body the world holds: far-away awake bodies that
touch only each other can change them (`tests/determinism.rs` records it). On bodies it held
and removed they depend less than they did: later bodies take the freed arena slots, which
until D203 set the order of their pairs ("The order of a pair", below), and the pile of that
file now reports what it does without them. Bit equality is promised only between worlds
whose row histories are identical; two worlds holding different body sets or histories are
not bit-equal for the bodies they share ("Known gaps"). The history dependence is a property
of large contact graphs and of a solver that has freed its slots, not of every body: a
dynamic capsule on static geometry, one pushing a crate, one bumping a three-crate stack,
one pressing two crates against a wall and fifty thrown bodies interacting were bit-equal
over 900 to 1,800 ticks with far awake bodies present, arriving mid-run and awake
throughout; the 150-body pile first differed by 2.7 mm at tick 238 and by 346 mm at tick
400, and every body removed and recreated on the same solver differed from a fresh solver by
0.4 mm to 7.6 m (D124, read before the pairs were ordered by key). What a prediction world
meets is the solver state the rows do not carry (warm starts, manifolds, sleep), which
`lactose-predict` compares within a tolerance; the backend does not canonicalise.

- A call with a value equal to the one recorded does nothing. Equality is bitwise on the
  canonical bits, so `0.0` and `-0.0` differ.
- Validation is `physics-api`'s, with no rule of this crate's own on the values it is
  given (`crates/physics-api/README.md`, "Validity"; D135): `BodyDesc::validate` at
  `create_body`, `Joint::validate` at `create_joint`, the value's `validate` at each
  `set_*`, `PhysicsCommand::validate` on each command, and `Shape::validate` and
  `Transform::validate` on a restored shape. A refused value returns the `Invalid` as
  `InvalidData`, with its message, from a creating call, is logged and ignored by a setting
  call, and is dropped from a step, whose other commands apply; the bookkeeping is
  unchanged either way. It applies `physics-api`'s three rules on what those values do not
  hold: a joint between a body and itself is refused first, before its value is read, with
  the message `a joint between a body and itself`; a step whose `dt` is not finite and
  above zero, or whose gravity is not finite, steps nothing; a query with a non-finite
  origin, a direction that does not normalise, a non-finite or negative `max_distance`, or
  a probe shape or pose its predicate refuses, answers nothing. A query's direction is
  unit by contract: this backend passes it to Rapier as given, so distances are in units
  of its length, and a non-unit one is the caller's error. `conformance::validity`
  holds this backend to these rules on the rows it lists, under one and four solver
  threads.
- Every honoured write and command wakes the body. A kinematic body ignores velocity
  writes ("What a step reports" says when its row loses one); a dynamic body in a frozen
  region keeps the velocity it was given for when it thaws.
- A frozen body, and a collider without a `RigidBody`, is a fixed Rapier body at its last
  pose.
- `create_joint` needs both bodies held (`NotFound` otherwise); the joint reaches Rapier at
  the next step. Removing either body removes the joint from the backend too; the sync
  creates it again when the rows still want it.
- Body and joint handles are xxh64 of the key with a seed per kind. They are names only: no
  arena slot follows from them.

## How the rows map onto Rapier

- **Body type.** `Dynamic` is dynamic, `Kinematic` is position-based kinematic (its
  velocity is the one implied by the poses it is given), `Fixed`, a frozen body and a bare
  collider are fixed.
- **Mass.** A body with a collider takes `RigidBody::mass` as the collider's mass when it is
  positive, the collider's `density` otherwise. A body without a collider takes `mass` (one
  when it is zero) as a solid unit ball's.
- **Contact material.** `friction` and `restitution` go to Rapier as they are, combined by
  Rapier's default rule (the average). `material` and `impact_threshold` stay in the
  bookkeeping; Rapier never sees them.
- **Collision groups.** `membership` and `filter` are Rapier's interaction groups, tested
  in `And` mode: a pair interacts when each one's membership meets the other's filter.
- **Keys.** Rapier's `user_data` on every body, collider and joint is the key's code: a tag
  (network, predicted, placeholder) above the key's own bits. The codes ascend as the keys
  do and none is zero. A collider's has the top bit set beside the code, which no key uses,
  unless the collider stands ("The order of a pair"); every reader here takes the key without
  the bit (`collider_key` in `src/convert.rs`).
- **Joints.** `Fixed`, `Spherical`, `Revolute` and `Prismatic` are Rapier's joints of the same
  name, anchored at `anchor_a` and `anchor_b` on the joint's `axis`; `limited` sets the
  `limit_min`/`limit_max` limits on the free axes (all three angular axes of a spherical
  joint).

## The order of a pair

The solver keeps a contact's memory in the frame of its pair's first collider and takes contacts
in an order that follows the pairs', so which of two colliders is first, and which pair came
first, is in the result. Rapier decides neither by anything two worlds share: the vendored patch
(`vendor/README.md`, D203) sorts the pairs new in a step by their colliders' `user_data`, the
lower first in each, and this crate writes there what the order is to be:

- **What stands is first**, whatever the two keys are: a collider without a `RigidBody` row, a
  region's mesh, and a body whose row says `Fixed`. The solver moves none of them, and none is
  the one that is claimed or joined late.
- **Of two that move, the lower key is first.** A kinematic body moves. So does a frozen one:
  a region that freezes and thaws a body changes neither its collider nor its pairs' order.

No two live colliders have one `user_data`, since each key has one collider, so the sort has no
ties. The order is set when a pair begins and the pair keeps it until its two colliders part.
A body changed between fixed and dynamic has its collider's `user_data` written at the next step,
and only the pairs that begin from then on go by it.

## A collider that leaves

Rapier gives each touching pair a solver colour, marked as taken on both bodies, and does not
take the mark back when one of the colliders is removed, so a body would keep a colour for every
collider ever removed from under it, and the order its later contacts are solved in would be of
its history. Every removal here, a body's, a bound mesh's and a replaced collider's, goes one way
(`take_out` in `src/backend.rs`): the collider is made a sensor, the narrow phase is told, which
ends its contacts as it ends those of two colliders that part and gives their colours back, and
then it is removed. All of it happens inside one call, before the step's own work, so no query,
command, copy or snapshot ever meets the sensor, and no overlap begins with it. A step reports
the end as `physics-api` says it does: `Stopped`, once to each side, when the two touched and
either collider has `events` at that time.

## What a step reports

- **Bodies.** Every body that was moving before the step or after it (awake and dynamic, or
  kinematic with a non-zero velocity), every body a write placed or swept, every body made
  kinematic since the last step, from a dynamic or a fixed one or a collider alone, and
  every kinematic body put into the solver or thawed since then with a velocity that is not
  zero: once, in key order. Rapier is never given that velocity; it waits in the
  bookkeeping, as the change of type does, and so in the bytes, for the step that reports
  the body. A body that came to rest in the step is reported once more, with its zero
  velocity. But a kinematic body that stands at a turned pose is mostly reported at every
  step, with a velocity of 1e-14 to 1e-10: Rapier takes it from two equal poses, and the
  products it forms of them do not always cancel. `teleported` is set for a body whose
  transform was written since the last step.
- **Contacts.** `Started` and `Stopped` go to both sides. The point is the deepest contact
  of the pair in world space and the normal points away from the target; a `Stopped` event
  carries zeros. `Impact` comes from Rapier's contact-force events (with Rapier's own
  threshold at zero) and goes to each side whose own collider has `events`, is not a
  sensor, and whose `impact_threshold` the pair's total impulse exceeds.
- **Triggers.** Sensor pairs, to both sides.
- Events are sorted by (target, other, phase, then the event's canonical bits) and kept once
  per (target, other, phase), so neither the solver's threads nor its pair order reach them.

## Queries

Over the state the last step left (Rapier's broad-phase tree is updated at the end of the
step). The tree finds candidates, the exact test decides, the answer is the least
(distance, key), and `overlap` returns keys in ascending order. Sensors are skipped unless
the filter asks for them; groups use the same `And` test as contacts; the excluded key is
compared with the one in the collider's `user_data`.

## The snapshot bytes

`b"LPR2"`, then the postcard encoding of: the bookkeeping, gravity, the integration
parameters, the island manager, the broad phase, the narrow phase, the rigid-body set, the
collider set, the impulse-joint set, the multibody-joint set and the soft-body set, in that
order. Where a region's collision was unbound since the last step, its key and the bodies that
parted from it follow, for the next step to report. The tag was `LPR1` before a collider's
`user_data` said whether it stands (D203); bytes under it are refused.

- **Its identity.** `PhysicsBackend::identity` is `rapier3d-f64 0.36.0, patch set ` and the
  xxh64 of `vendor/rapier3d-f64-0.36.0.patch` as sixteen hexadecimal digits. A bump renames
  the patch, so the build fails until the constant beside it is read again. A journal
  checkpoint carries it (`crates/physics-api/README.md`, "The checkpoint's bytes").
- **Shapes as values.** Rapier serialises a collider's shape through parry's
  `SharedShape`. The collider set is encoded with Rapier's own derive, decoded into an image
  of its layout whose shape type is a parameter, and each shape replaced by the `Shape` value
  it was built from; restore runs the exchange backwards. Postcard is not self-describing,
  so the image is correct exactly when it matches the pinned Rapier's field order and types;
  a unit test reads a collider set back byte for byte, and a Rapier bump that changes the
  layout fails it.
- **A fixed function of the value.** postcard writes integers as varints, floats as their
  eight little-endian bytes, sequences and maps in iteration order, and nothing else: no
  padding, pointers, capacities or hash seeds. Every map in the encoded state iterates in
  a stored order (`IndexMap` with a fixed hasher under `enhanced-determinism`, Rapier's
  arenas, `BTreeMap` in the bookkeeping), so equal values give equal bytes. The bookkeeping
  stores row values as their plain-data bytes and keys as their codes.
- **Equal bytes need equal histories.** Rapier's arenas keep their free lists, so two worlds
  with the same bodies reached through different removals encode differently. Within one
  run, and across a restore, the bytes are equal (`tests/snapshot.rs`,
  `tests/conformance.rs`).
- **Restore** decodes the bytes into a new world with a fresh physics pipeline, collision
  pipeline and CCD solver (Rapier marks all three `serde(skip)`), hands it the pool, and
  checks that the bookkeeping and the world name each other: every handle the bookkeeping
  holds is in the world under its key, and the world holds nothing else. Bytes that fail
  any step return `InvalidData` and leave the backend as it was.
- **What Rapier's own deserialisation does.** Every field Rapier marks `serde(skip)` comes
  back as its default: the pipelines' and solvers' workspaces, the narrow phase's and broad
  phase's per-update buffers, the previous step's contact clusters (rebuilt from the
  encoded current ones at the next update), the joint sets' per-step queues and assembly
  epochs (reset, which forces the next step to rebuild its joint assembly), the island
  manager's solve groups and sleep-scan buffers, and the rigid-body set's default fixed
  body. Restoring is exact because the backend writes to Rapier only at the start of a
  step: whenever a snapshot is taken, the last step has drained every per-step queue, and
  what is left at its default is a workspace or a cache the next step rebuilds. One such
  cache does not come back equal, the joint assembly after a jointed body is frozen ("Known
  gaps"). The argument is checked by tests, not proven for every Rapier path: CCD, contact clustering,
  multibody joints and soft bodies are never used by this backend and are not covered.

## The copy

What a prediction slot holds (D143): `PhysicsBackend::copy` clones every set of Rapier's
`PhysicsWorld` whole, and the bookkeeping, built by destructuring `PhysicsWorld` with every
field named, so that a field a Rapier bump adds fails the build. The pipelines and the CCD
solver are left out, as the bytes leave them out. A whole clone carries more than the bytes
do ("What it weighs" below).

- **Shapes are shared.** A collider's `SharedShape` is an `Arc`, and a shape is never
  changed once built (`set_collider` builds a new one), so the copy shares each shape with
  the world it was taken of and with every other copy. Rapier clones the `Arc`, never the
  shape, wherever it clones what holds one: the derived `Clone` of `Collider`,
  `ColliderBuilder` and `ColliderSet`, `ColliderBuilder::build` and `Collider::copy_from`
  (`rapier3d-f64` 0.36.0, `src/geometry/collider.rs` and `collider_set.rs`). In this
  backend those are the copy, which clones the collider set, and `restore_copy`, which
  clones the copy's set into the new world and then drops the world it replaces: one
  more holder of each shape while both exist, then one fewer. A step, a query and a
  contact clone none. Two routes take `&mut` through a `SharedShape`, and would copy a
  shared shape whole to do it (`SharedShape::make_mut`): `Collider::shape_mut`, which
  this backend never calls, and the soft-body deformation, which it never reaches.
- **Refused when taken.** The copy refuses, with the write's `InvalidData`, a collider whose
  shape this backend did not build, which is what the write refuses of the world's data; it
  checks every collider's shape, a capsule by rebuilding it. What else the write can refuse
  (postcard's encoder, the collider image's layout against the pinned Rapier) depends on the
  build, which the round-trip test holds, so the copy's `encode` panics on it.
- **Encoded through the write.** The copy's bytes come from the same encoder as the
  backend's, over the copy's parts instead of the live world's, so they are the bytes the
  backend wrote when the copy was taken (`physics-api`'s conformance run checks it after
  every tick).
- **Restored with fresh workspaces.** `restore_copy` clones the copy's parts into a new world
  with a fresh physics pipeline, collision pipeline and CCD solver on the backend's pool, as a
  restore from bytes builds: the solver keeps caches keyed by the island manager's
  active-set epoch, which a restored world can repeat, and a restore that kept the live
  pipeline stepped apart in 6 of 52 restores of the first review's probe. Every copy but
  this backend's own is refused with `InvalidData`, the world unchanged, the copy
  `PhysicsBackend`'s default takes included, so a wrapper over this backend forwards both
  `copy` and `restore_copy` or neither. No check of the bookkeeping against the world is
  made, since a copy is never read from outside.
- **What it weighs.** The copy is larger than the bytes and takes many allocations where the
  bytes took one, so a ring of copies pays for each take and for the drop of the slot it
  evicts. It also weighs the world's history, which the bytes never carried: the narrow
  phase keeps a pool of up to 2,048 retired contact pairs for reuse, about 486 bytes and one
  allocation each, which the bytes skip, so a restore from bytes empties it and a restore
  from a copy clones it back into the live world, where it survives every rollback; and each
  arena keeps its freed slots at full size, where the bytes encode them compactly. On a
  fresh world the copy is cheaper than the write; on a churned one it is not. In the first
  review's probe `slot_copy_review_history` (fifty balls thrown in a walled box, beside which
  a block of 300 floating balls scattered, retiring 2,026 pairs, and was removed; load
  averages 9.98 24.83 27.45), the plain scene's copy held 274 kB in 511 allocations
  against 127 kB of bytes, taken in 25.1 µs and dropped in
  11.8 µs where the write took 132 µs; the churned world's held 1.88 MB in 2,504
  allocations against 138 kB of bytes, taken in 188.7 µs and dropped in 110.7 µs where the
  write took 179.2 µs. Criterion 5's scene holds 75 to 86 retired pairs. The pool is
  upstream Rapier's, and emptying it on a clone would be a vendored optimisation, which
  architecture section 8.2 does not admit (D143). `tests/memory.rs` counts a slot under the
  tagged allocator; `SlotBytes` reports the bytes the backend would write, not this.

`tests/copy.rs` holds that a backend restored from a copy steps as one restored from the
bytes and as the run it was taken from, from every point of a 420-tick scene, twelve ticks
on, on pools of one, two and four threads: joints of every kind made and removed, sleeping
bodies woken by a write and by a body dropped on them, a shape replaced while older copies
share the old one, and copies restored newest first into the live backend. A restore that
keeps the live pipeline fails it. On a second scene that churns its contact pairs (bodies
dropped and removed every few ticks, a tower of eighty boxes removed whole and rebuilt,
joints made and removed, freezes, type switches and shape swaps), the same file holds that
a copy taken on one pool size restores on the others, that one copy restored twice into a
backend steps the same both times and still encodes its bytes, and that a copy taken, the
backend stepped on, and the copy restored steps as the first time. Neither scene freezes a body
at a joint on a tick where that parts the two ("Known gaps").

## A region's collision

`crates/physics-api/README.md`, "A region's collision", is the contract (D174), and its
table "What holds each rule" names the tests. `mesh_builder()` builds the structure below,
and the backend implements `bind_collision` and `unbind_collision`. What the contract
leaves to this backend:

- **The structure** is a parry `TriMesh` over the source's vertices and triangles as
  given, made by `TriMesh::with_flags` with `TriMeshFlags::empty()`: the bounding volume
  tree and nothing else. No flag is ever set and the mesh is never changed afterwards, so
  it holds no pseudo-normal, no topology and no connected component, and no vertex is
  merged or removed. The builder computes no mass property. These two are what close the
  route to `acos` (`physics-api`'s README, "The route to `acos`"), and
  `a_bound_mesh_has_no_mass_and_no_flag` fails when either is lost. The backend never
  calls `Collider::volume` or `Collider::density` of the bound collider, which ask the
  shape for its mass properties whatever mass is stated.
- **The structure's fields.** The `BuiltMesh` type holds two fields and no other: the
  mesh as a `SharedShape`, whose `Arc` holds the `TriMesh`, and the structure's hash,
  computed once at the build. A field added later is named here with the reason it is
  immutable. Neither holds interior mutability at the pin (`parry3d-f64` 0.31.1): a
  `TriMesh` is its `Bvh`, the vertices and the indices as plain vectors, three `Option`s
  that stay `None` and the flags (`src/shape/trimesh.rs`); a `Bvh` is plain vectors of
  nodes, parents and leaf indices with its optimisation state
  (`src/partitioning/bvh/bvh_tree.rs`); neither file names a `Cell`, a lock, an atomic or
  a `OnceLock`, and what a contact or a query needs for scratch lives in the caller's
  workspace, never in the shape. The contract's four-thread test compares answers and
  hashes, so it does not fail for a cache that changes no answer or for a lock: this
  paragraph is re-checked, in the same commit, whenever the parry or the Rapier pin
  moves, and review holds a change to the type.
- **The build's thread.** `mesh_builder()` takes no pool and starts no thread: `build`
  runs on the thread that called the loader, a store's `Background` worker, and makes no
  rayon call, so it never starts the global pool (`tests/global_pool.rs` runs the build
  and the asset's two queries).
- **The bind** is one solid collider whose shape is the structure's own `SharedShape`, a
  clone of its `Arc` and never of the mesh, at the origin, with the surface's friction,
  restitution and groups, no active event and the solver's default pair types, its mass
  stated zero, on a fixed body or on none. `a_bound_mesh_is_the_structures_own_shape`
  holds the sharing by identity: `Arc::ptr_eq` of the bound collider's
  `shared_shape().0` and the structure's shape, in the live world, in a `copy()` and
  after `restore_copy`. The backend keeps one clone of the `Arc<dyn BuiltMesh>` it was
  handed a world and one a copy, which is the count `conformance::holders` reads: that
  count shows nothing was built again, and cannot show that no mesh was copied, which
  the identity test does. A test reads either count only while every world that holds
  the mesh is driven from the reading thread and is between ticks. A structure that is
  not this builder's is refused with `InvalidData`.
- **The bytes.** A bound collision is written as its key and its `MeshVersion`'s sixteen
  bytes where a collider's shape would be, and a restore from bytes takes the structure
  from the world it replaces: Rapier's decoder builds every shape it reads anew, so the
  slot is decoded as a ball of radius zero that stands in for it, and the collider the
  live world has bound under the key at that version, whose shape is the structure's own
  `Arc`, is put in its place, its change flags as the bytes record them (a collider not
  yet stepped on since its bind has all set, one stepped on has none). Bytes that record a
  collider stepped on, restored into a world that has not stepped since its bind, take
  one stepped alone in a world of its own on the solver pool, so that restore waits for
  the pool as a step does and belongs where blocking is allowed; only the provided
  `restore_copy` of a wrapper that does not forward it reaches that case in shipped code,
  by the concurrency review's reading.
  Writing the bytes while a collision is bound clones the collider set once, for the
  stand-in's slot, which shares the mesh: under 1 µs in release on row 147's sheet
  (below). A world that has never bound a collision writes the bytes it wrote before the
  collision existed, byte for byte: every recorded `::physics` stream of the scenes before
  it is unchanged.
- **The copy** ("The copy" above) holds each bound structure by a clone of its `Arc`.
- **What grows with a mesh.** No vertex, triangle or node is in the bytes or in a copy.
  The narrow phase is in both (`src/snapshot.rs`), and against a triangle mesh it holds
  about one manifold for each triangle the broad phase pairs with a body, so the bytes,
  the copy and the step grow with the triangles within the bodies' reach: 128 manifolds
  and 61 kB of narrow phase under 32 bodies on 2 m cells, 19,718 and 3.26 MB on 62 mm
  cells, in the first review's probe (`physics-api`'s README, "What a bound collision
  costs", has the table and the load). What bounds the density is the cook's density
  rule (D174; the milestone 3 plan's decision 5.12): the cook refuses a region's
  collision of which a cube of edge 1.25 m, placed anywhere, meets more than 32
  triangles' bounding boxes. parry lists a body's triangles by bounding box: the body's
  axis-aligned box, loosened by the prediction distance, 0.02 m with no contact skin and
  no soft CCD, which this crate sets on no collider, and grown on each side by a tenth of
  its extent, at most 0.1 m (`parry3d-f64` 0.31.1,
  `src/query/contact_manifolds/contact_manifolds_trimesh_shape.rs`). It keeps a manifold
  for each triangle listed. So a body whose box is 1 m across reaches 1.24 m, which the
  cube holds, and has at most 32 manifolds against one region; the box of a body that is
  no ball widens as the body turns, and its reach with it. No bind here reads the rule.
  The cook holds it, by `lactose-physics-api`'s count and figures (`density_count`,
  `DENSITY_EDGE`, `DENSITY_LIMIT`), and the test that ties that count to the solver's is
  a unit test here, `a_body_holds_no_more_manifolds_than_the_density_rule_admits` in
  `src/density.rs`: balls of radius 0.5 m, stepped by the backend alone on meshes the count
  puts at exactly the limit, a 0.5 m sheet on the lattice, off it, and moved by an offset
  its vertices round, and 32 equal triangles, hold no more manifolds in one pair than the
  limit, and on the equal triangles exactly the limit; the sheets reach it too, under a ball
  centred on a vertex. The count is the cube's own, so the cube's edge over the reach is all
  that keeps the solver's count at or below it, and a second mesh holds that: a sheet whose
  cells are half the cube's edge and 1/1024 m, 0.6259765625 m, so that two of them are 1/512 m
  over the edge, counts 18, and no ball on it holds more than 18. A ball centred on a
  vertex meets a fourth cell a side once its reach is two cells, so the test fails for any
  reach more than 1/512 m over the cube's edge. With the prediction distance raised from
  0.02 to 0.035 or to 0.05, or with `DENSITY_EDGE` set to 1.22 m or to 0.875 m, the sheet's
  cells following it, the sheet still counts 18, a ball on one of its vertices holds 32, and
  the test fails. The test makes the cook's call, with `DENSITY_LIMIT`. The two figures are
  D194's.
- **`structure_hash`** is `xxh64`, seed zero, of the `TriMesh`'s postcard encoding at the
  pin (`parry3d-f64` 0.31.1 with its `serde-serialize` feature), taken once at the build:
  the `Bvh` first, its nodes in storage order (each wide node's two halves, a node's
  `mins` and `maxs` as three `f64`s each and its `children` and `data` as integers in
  postcard's varint form), its parents, its leaf node indices, its incremental
  optimisation state and its free wide nodes; then the vertices as stored, three `f64`s
  each, and the triangles as three integers each; then the three `Option`s, each `None`,
  and the flags, empty. So a difference in any float the build computed, or in the
  tree's shape, changes it. A change of the parry pin that changes that encoding changes
  the hash, and the recorded session's `structure_hash` with it.
- **The measurements**, printed and not asserted, each run by hand (the ignored
  `a_built_mesh_holds_its_host_bytes_and_is_freed_in_a_time` in `tests/memory.rs` and
  `fifty_balls_at_rest_on_a_sheet_at_the_density_limit_and_on_a_primitive` in
  `src/cost.rs`). What the budget is set from: the host bytes a cooked byte of a built
  mesh occupies, and the build's time a triangle. The free's time at the largest budgeted
  mesh, on the three platforms: the last holder of a structure may be a prediction slot
  evicted inside a tick, or presentation, and nothing moves the free off a frame
  (`physics-api`'s README, "Who holds it"), which is accepted at the cost below and is
  not yet known for an allocator that hands the memory back to the system at once. And,
  on a quiet machine into a full ring, a slot's take and the step over a mesh at the
  limit of the cook's density rule, 32 triangles' bounding boxes in a cube of edge
  1.25 m: fifty balls of radius 0.5 m at rest on a flat sheet at 0.5 m, which is at that
  limit, beside the same balls on a primitive (the milestone 3 plan's row
  `collision-impl`). D194 kept the rule's two figures from that reading; the rule
  is the cook's and its count `lactose-physics-api`'s, and the reading needs no count.

  On an Apple M1, in release (`--release`), at load
  averages of 13.09, 17.94 and 18.10 before and 12.92, 17.82 and 18.06 after, one flat
  grid of 0.5 m cells a row, the host bytes counted on the test thread's tag from before
  the load to after it, the build and the last drop the median of eleven runs, five for
  the two largest:

  | Triangles | Cooked bytes | Host bytes live | A cooked byte | Build | A triangle | Last drop, median and most |
  |---|---|---|---|---|---|---|
  | 8,192 | 199,744 | 1,445,176 | 7.24 | 2.25 ms | 0.274 µs | 0.5 and 0.9 µs |
  | 32,768 | 792,640 | 5,773,624 | 7.28 | 10.17 ms | 0.310 µs | 1.8 and 2.6 µs |
  | 131,072 | 3,158,080 | 23,081,272 | 7.31 | 43.49 ms | 0.332 µs | 2.4 and 2.7 µs |
  | 524,288 | 12,607,552 | 92,299,576 | 7.32 | 193.07 ms | 0.368 µs | 2.7 and 2.9 µs |
  | 1,048,352 | 25,195,264 | 184,545,016 | 7.32 | 392.69 ms | 0.375 µs | 3.0 and 3.2 µs |

  About 7.3 host bytes a cooked byte, and 0.27 to 0.38 µs a triangle to build. The figure
  budgeted is `REGION_COLLISION_BYTES` (D194), between the table's second row and its
  third, and the largest mesh is the probe's largest; its free took 3.2 µs at the most here,
  and the free on linux-x64 and windows-x64 is not measured yet. The take's reading, three runs
  in release at load averages of 13 to 18 on the M1's eight cores, which is not quiet, so a
  quiet reading may be under these figures: the balls settle and are all awake from tick 11 to
  tick 32 and all asleep from tick 33, and the ring is full from the first take. On the sheet,
  3,200 triangles, each ball holds 32 manifolds, the rule's limit, and 6 contact points: 1,600
  manifolds and 300 points in 50 pairs, and 408,369 snapshot bytes. Awake, a take's median was
  87.5, 103.6 and 83.6 µs and a step's 103.7, 151.6 and 99.6 µs; asleep, a take's 44.6, 44.2
  and 44.5 µs and a step's 8.1, 7.7 and 8.0 µs. On a cuboid floor, 50 manifolds and 50 points,
  95,991 bytes: awake, a take's median 17.4, 16.6 and 16.5 µs and a step's 37.7, 37.7 and 37.5
  µs; asleep, 16.0, 15.2 and 15.9 µs and 6.5, 6.4 and 6.7 µs. A first set at load averages of
  38.20, 23.16 and 19.69 read an awake take of 100.1 to 105.8 µs on the sheet and 19.0 to 21.6
  µs on the floor, and a later set at 8.26, 6.47 and 9.84 one of 85.9, 85.9 and 88.5 µs on the
  sheet and 16.3, 16.8 and 15.9 µs on the floor. So a slot's take over a sheet at the rule's
  limit, while the balls are awake, is a median take of 84 to 104 µs at loads 8 to 18, and 100
  to 106 at 38, none of them quiet, against architecture section 22's 100 µs: a finding whose
  quiet re-read is a row of `docs/verification.md` (D194), and the manifolds and not the
  contact points carry it: 32 times the floor's manifolds and 6 times its points cost 5 to 6
  times its take. One write of the backend's bytes took at the median 195.8 to 208.5 µs awake
  and 180.4 to 181.7 µs asleep on the sheet, 408,369 bytes, against 50.9 to 51.8 µs and 50.9 to
  51.2 µs on the floor, 95,991 bytes: the gap follows the bytes, which the sheet's 1,600
  manifolds against the floor's 50 make. While a collision is bound the write also clones the
  collider set once for the stand-in's slot, which shares the mesh, so the clone costs about
  the same on both scenes: the later set timed one clone a tick, 0.88 µs at the median on the
  sheet and 1.00 µs on the floor in each of its three runs, under 1% of the write. A prediction
  slot is a copy (D143) and writes no bytes.

  The concurrency review's earlier probe (one flat grid a row, built and dropped on a
  performance core of an Apple M1 at a load average of about 20):

  | Triangles | Host bytes live | Build | Last drop, median | Collider-set clone |
  |---|---|---|---|---|
  | 8,192 | 1,445,136 | 1.9 ms | 0.5 µs | 0.17 µs |
  | 32,768 | 5,773,584 | 9.1 ms | 1.1 µs | 0.42 µs |
  | 131,072 | 23,081,232 | 39.9 ms | 1.8 µs | 0.46 µs |
  | 524,288 | 92,299,536 | 177 ms | 1.6 µs | 0.38 µs |
  | 1,048,352 | 184,544,976 | 308 ms | 1.3 µs | 0.42 µs |

  A clone of the collider set does not grow with the mesh, and the probe's last drop was
  22 µs at the most. Not measured: x86-64, Windows and Linux, where the free of 185 MB may
  take milliseconds, and an efficiency core.
- **The build is sequential.** At the pin parry's build of a `TriMesh` with no flag
  (`TriMesh::with_flags`, the binned `Bvh` build and its refit) makes no rayon call and
  reaches no `libm` function, by the concurrency review's reading; the trace below is
  what shows it at run time.
- **The trace** of D145, on macOS, before the first recorded scene over a mesh, at load
  averages of 2.32, 3.43 and 8.25: an interposer of sixteen functions of the platform
  maths library, the seven the integration test binary imports (`acos`, `cos`, `exp`,
  `fmod`, `log2`, `pow` and `sin`) among them, one test a process. The tests traced:
  `recorded::a_region_collision_is_recorded`, whose terrain scene steps spheres, capsules
  and cuboids in contact with a mesh; every test of `tests/collision.rs`, the build, the
  asset's two queries and, in `the_world_queries_meet_a_bound_mesh`, the world's three
  over a bound mesh; `reload::a_reload_in_place_over_a_collision_is_a_fresh_process`; the
  unit tests `a_bound_mesh_has_no_mass_and_no_flag` and
  `a_bound_mesh_is_the_structures_own_shape`; and `tests/global_pool.rs`. Every call is
  `log2`, from `optimization_config` through `Bvh::optimize_incremental` of the broad
  phase inside `detect_collisions`, the site D145 closed for every leaf count up to twenty
  million: a bound collision is one more leaf. The build, the bind and the queries reach
  no function of the library, and nothing calls `acos` or `cos`: the routes D174 refuses
  are not reached. The control, `recorded::a_server_scene`, which binds no mesh, reaches
  the same site and no other. After the first review the same interposer ran over the unit
  test `a_byte_restore_puts_the_structures_own_shape_where_the_bytes_name_it`, which takes
  the stand-in's lone step once, and over `lactose-predict`'s
  `a_rollback_over_a_region_collision_restores_no_mesh` and
  `a_wrapped_backend_binds_a_region_collision_and_rolls_it_back`: the first made 80 calls,
  every one `log2` from `optimization_config` under `Bvh::optimize_incremental`, called by
  the broad phase's update or its deferred optimisation inside `detect_collisions`, the
  same site; the two of `lactose-predict` called no function of the library.

## Known gaps

- **A kinematic body goes by its key** ("The order of a pair"). What rests on a platform is
  first or second in its pair as the two keys fall, so where the keys differ between two ends
  the order does (`a_kinematic_platform_is_ordered_by_key` in `src/pairs.rs`). A `Fixed` row has
  no such gap: `physics-api`'s sync gives a prediction world's backend a kinematic body for a
  row no claim holds, but not for one that says `Fixed`, so it stands on both ends.
- **A body changed between fixed and dynamic keeps its pairs' order until they part**, where a
  world that met it as it is now has the other
  (`a_body_that_changes_kind_keeps_its_pairs_order_until_they_part` in `src/pairs.rs`).
- **What the patch does not order.** Pairs that end in one step leave the narrow phase in the
  order of their arena slots, and each takes the last pair's place, so after pairs have ended
  the order of those left can still be of the world's history, and so can the solver's islands
  and warm starts. Two worlds with other histories are therefore near and not equal
  (`distant_awake_bodies_change_what_the_pile_reports` in `tests/determinism.rs`). Nor are the
  pairs of a sensor that is made solid sorted: the narrow phase turns its overlaps into
  contacts itself, the last met first, where a collider that was solid when it met the same
  bodies has the first met first
  (`a_sensor_made_solid_has_its_pairs_from_the_last_met_to_the_first` in `src/pairs.rs`). Each
  of those pairs still has its two sides in the order above.
- **A restored world can step apart from the live one after a jointed body is frozen**, in the
  last bits and from the next tick on. Rapier reuses the last step's joint assembly while
  nothing it watches has changed (`reusable` in
  `src/dynamics/solver/staged_island_solver/joints.rs` of the vendored crate), and the assembly
  holds the frame of a joint at a fixed body in world space, from that body's pose
  (`transform_to_solver_body_space` in `src/dynamics/joint/generic_joint.rs`). The step that
  takes a freeze rounds the pose once more after the assembly is made, so the live world keeps a
  frame that a restored one, which has no assembly and makes it anew, does not get. Neither the
  bytes nor the copy carries the assembly
  (`a_restored_world_steps_apart_after_a_jointed_body_is_frozen` in `tests/copy.rs`, ignored, and
  `docs/verification.md`). No thaw was seen to do it.
- **The sign of zero in `min` and `max`** (architecture section 8.2): `f64::max` and the
  `wide` SIMD lanes can return zeros of different sign on x86-64 and AArch64. No patch under
  fifty lines closes it. The conformance scene, the limited hinge, which runs the limit
  clamps, and the spike's four recorded scenes, among them the claim in contact, produced no
  difference across the three CI platforms (nightly 43703297881). That is evidence for these
  scenes, not a proof (`docs/verification.md`).
- **Snapshot cost** (`tests/cost.rs` with `--release`, printed, not asserted; Apple M1,
  load average about 5). Fifty dynamic bodies beside fixed colliders:

  | Fixed colliders | Bytes | Write | Restore |
  |---|---|---|---|
  | 0 | 64,860 | 32 µs | 45 µs |
  | 25 | 95,597 | 47 µs | 66 µs |
  | 50 | 125,972 | 61 µs | 83 µs |
  | 75 | 156,347 | 76 µs | 100 µs |
  | 100 | 187,846 | 92 µs | 127 µs |
  | 1,000 | 1,299,298 | 654 µs | 1,225 µs |

  Restore reaches the 100 µs budget at about 75 fixed colliders beside 50 bodies; write stays
  under it to about 100. Each fixed collider adds about 1.2 kB, 0.6 µs to write and 1.0 to
  1.2 µs to restore. Of its bytes about 700 are the fixed Rapier body a collider without a
  `RigidBody` is attached to; attaching every such collider to one shared fixed body would
  save them. Rapier's own encoding of its sets is most of the bytes.
  These fifty bodies touch nothing. Bodies thrown together cost more than the fixed colliders
  beside them: the spike's fifty among 64 fixed colliders and proxies take 135.2 µs to snapshot
  and 180.6 µs to restore on a quiet Apple M1, a third of the write their 263 contact pairs,
  of which 77 touch (the byte form's first quiet window,
  `1d8042e:docs/results/prediction-slot-apple-m1-2026-11-15.md`; D143). A
  prediction slot therefore holds the copy ("The copy" above), not these bytes.
- **The step's tail** (`tests/cost.rs` with `--release`, printed, not asserted; Apple M1,
  load averages 4 to 10). The walk scene of `tests/support` (a capsule walking a square over
  a floor and five blocks), 100 runs of 1,800 ticks per pool size, six rounds: the median run
  took 16 to 50 ms on one thread and 21 to 42 ms on four, about 3 µs a step more on four.
  Runs from 400 ms, 6 of 600 on one thread and 2 of 600 on four, came in bursts with the
  machine's load; none hung.
- **The solver threads' floating-point state is set once, at thread start** (architecture
  section 5.1), and not re-checked on every thread per step. Nothing but the step runs on the
  pool: the backend owns it, rayon's pool builders and Rapier's `configure_thread_pool` are
  banned inside the boundary (`clippy.toml`), and `tests/global_pool.rs` checks that rayon's
  global pool never starts. Nothing in the pinned dependency closure writes the control
  register (`ldmxcsr`, `_mm_setcsr`, `msr fpcr`, `fesetround`, `fesetenv`, `_controlfp`),
  which is re-checked at each bump. `step` asserts the state in debug builds inside the
  pool's `install`, which runs inline on the solver thread that steps: that thread only,
  not the other solver threads (the narrow phase's broadcast, the parallel solver's jobs).
- A snapshot that decodes and passes the check but whose Rapier state is otherwise
  inconsistent (bytes not written by this backend) can make a later Rapier call panic.
- `MultibodyJointSet::insert` and `insert_kinematic`, and `Multibody::inverse_kinematics` and
  its two delta variants, are banned in every boundary `clippy.toml`: a multibody's mass
  assembly above five degrees of freedom and inverse kinematics reach `matrixmultiply`, whose
  kernels are chosen by CPU feature. The backend uses impulse joints only.
