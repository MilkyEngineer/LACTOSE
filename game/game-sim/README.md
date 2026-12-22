# game-sim

The inside half of the game (architecture sections 3 and 8.1): gameplay that every world kind
registers and runs, held to every rule of section 8.2. At milestone 2 it holds the sketch game
the headless binary runs, moved out of the binary so that what a world registers is declared
inside the boundary and the recorded test runs the system that ships (D152; milestone 2 plan,
decision 5.18). At milestone 3 it holds the walk beside it, criterion 5(a)'s crowd over a cooked
terrain (D190; "The walk"). The game arrives at milestone 5 (section 22).

| | |
|---|---|
| Tier | game |
| Determinism boundary | inside; carries `clippy.toml`, a byte-identical copy of `crates/core/clippy.toml` |
| Unsafe | none, `#![forbid(unsafe_code)]` |

## What it holds

| Item | Contents |
|---|---|
| `Counter` | The sketch's counter, key `sketch::counter`, persistent and replicated: a `u32` under field ID 1 |
| `Orbit` | The mover of the client's local world (`crates/app/README.md`, "The mover of the local world"), key `sketch::orbit`, persistent and replicated: `centre` (`Vec3`, ID 1), `radius` (`Scalar`, ID 2), `period` (`u32` ticks, ID 3) and `phase` (`u32` ticks, ID 4) |
| `register_types` | A registration's `types`: registers `Counter` and `Orbit` |
| `register_systems` | A registration's `systems`: adds to `Stage::Simulation`, in the server and prediction worlds, `game_sim::count`, which adds one to every `Counter` each tick, wrapping, and `game_sim::orbit`, which writes the `Transform` of every row with an `Orbit` each tick (below) |
| `sessions` | A `Game`'s `sessions`: the session applier, which meets `crates/sim/README.md`'s contract ("What `SessionApplier::apply` must do"). A `Join` spawns the player's row in the join's region, under a key from `World::allocate_net_id`: a `Counter` at zero, `ClaimedBy` and `StreamingAnchor`. A `Leave` removes the claim and the anchor from that row and keeps the row |
| `scene`, `SCENE_ROWS`, `SCENE_PERIOD` | The client binary's `sessions`, the scene of decision 5.1's fixed-frame mode: a `Join` spawns `SCENE_ROWS` (seven) rows in the join's region, each under a key from `World::allocate_net_id`, with an `Orbit` round the origin at four metres of `SCENE_PERIOD` (420) ticks and phases a seventh of it apart, a `Transform` the first tick's `orbit` places, and a `MeshInstance` of the mesh `1`. Each join spawns them again; a `Leave` does nothing; no row is claimed or anchored |
| `walk` | The walk, with a registration and an applier of its own ("The walk") |
| `walk::Walker` | A walker's part in the walk, key `walk::walker`, persistent and replicated: `centre` (`Vec3`, ID 1), `index` (`u32`, ID 2), `phase` (`u32` ticks, ID 3) and `misses` (`u32`, ID 4). `cycle_tick(tick)` is its place in the schedule |
| `walk::register_types`, `walk::register_systems`, `walk::sessions` | The walk's `types` and `systems`, for a second `CrateRegistration` beside the sketch's, and its `Game`'s `sessions` |
| `walk::WALKERS`, `CELL`, `SIDE`, `RAY_HEIGHT`, `WALKER`, `CYCLE`, `WALK_TICKS`, `WAVE_TICK` | The crowd (256), its ground (cell (0, 0), 128 m), the mover's ray (from 16 m), the capsules' collision group (bit 0) and the schedule (300 ticks: 180 of walking, the wave at 200) |

## Rules a caller should know

- A game crate may name neither `lactose-app` nor `lactose-persist` (`crate-tiers.toml`), so
  the `CrateRegistration` and `Game` values are the binary's: `crates/app-headless/src/main.rs`
  builds them from the functions above, with `setup` and `migrations` both `None`. Where a game
  crate's registration value and its migration functions are declared is decided before
  milestone 5 (`docs/verification.md`).
- The component key keeps the `sketch::` prefix it had in the binary: it enters the world
  hash, so renaming it moves every recorded stream of the sketch. The system is named as
  architecture section 6.1 names a `game-sim` system; its name is in no hash.
- Both run in recorded tests of `crates/app/tests/headless.rs`, which link this crate.
  `a_recorded_headless_run` steps `game_sim::count`, its player spawned through an applier of
  the test's own. `a_recorded_join_leave_and_rejoin` runs the game as the binary ships it,
  `sessions` included, through a join, a leave and a second join with a sample every tick, and
  checks after every tick that the player resolves to one claimed row that holds the sample.
  The unrecorded tests of that file and the headless binary's own run call `sessions` too.
  `crates/app-client/tests/recorded.rs` runs `game_sim::orbit` and `scene` as the client binary
  ships them, a shown world beside the same world unshown.
- `game_sim::orbit` is a function of the row and the tick. With `t` the tick being run
  (`Ctx::tick`): `step = (t + phase) mod period`, the addition wrapping; `angle = TAU × step /
  period`, both made `Scalar` before the division; `(sin, cos) = Scalar::sin_cos(angle)`;
  the translation `centre + radius × (cos, 0, sin)` and the rotation
  `Quat::from_rotation_y(angle)`. It writes `lactose_physics_api::Transform` and nothing else,
  never `Teleported`, so the row is interpolated; a period of zero leaves the row where it is.
  No state accumulates, so a rollback, a save and a load, and a full pass place the row where
  an unbroken run does; at the tick's wrap the row jumps unless `period` divides 2^32. A row
  with `Orbit` has no body. Its arithmetic is `lactose-math`'s alone.
- Its dependencies are `lactose-anim` (the walkers' machine), `lactose-asset-api` (an
  `AssetRef`), `lactose-core`, `lactose-ecs`, `lactose-math`, `lactose-physics-api`,
  `lactose-present-api` (`MeshInstance`, `Light` and `CameraRig`), `lactose-reflect` and
  `lactose-sim`, all admitted to a boundary crate without an allowlist entry.

## The walk

256 walkers walk, stand and wave over one region's cooked terrain (D190). The scene is
`walkers` of `tools/scene-gen`, and criterion 5(a) of the milestone 3 plan is its recorded
session, in `crates/app/tests/characters.rs`.

- **Registration.** A `Game` lists the sketch's registration and the walk's, in either order,
  with `walk::sessions` as its applier. The walk needs the sketch's: its applier spawns the
  player's `Counter` through `sessions`, and `game_sim::move_walkers` is ordered after
  `game_sim::orbit`, since both write `Transform` in `Stage::Simulation` and a schedule orders
  two writers. A world with the walk's registration alone fails to build. `orbit` is
  `pub(crate)` for that order and is otherwise as it was; no recorded stream of the sketch
  moves.
- **Its key is `walk::walker`**, not under `sketch::`, whose keys are those the binary's
  components had. It enters the hash, so it is permanent, as the group `WALKER` is.
- **Content is spawned once.** A `Join` spawns the player's row at every join, and then, where
  the join's region holds no `Walker`, the region's content: the walkers in index order,
  sixteen lights and the camera's target, each under a key from `World::allocate_net_id`. A
  `Leave` despawns none of it.
- **The ground is constants.** A world tells an applier no metres, so `CELL` and `SIDE` state
  the square, and the session's module holds them equal to what the scene cooks. A join in
  another region spawns the crowd at the same places, where its rays miss. If that region's
  table lacks the walk's assets the join is not refused: the world's asset failures, one for
  each asset the rows name, are what report it.
- **The schedule is a function of the row and the tick.** At `cycle_tick` a walker walks below
  180, stands from there, and is asked to wave at 200. It goes round a circle of two metres in
  four cycles, a step on each walking tick alone; its x, z and yaw follow from the steps taken,
  so a rollback, a load and a full pass give it those an unbroken run does. Its y is the
  mover's, and differs on the tick of a load ("A load", below).
- **The trigger is set only in idle.** A trigger is spent by the next advance that tries
  transitions, whether one takes it or not, and `walk` has no transition for the wave. So the
  wave is asked for twenty ticks after the walk's end, and its ninety end before the next
  cycle.
- **The mover.** `game_sim::drive_walkers` writes flag 0 and trigger 0, in
  `lactose_anim::sets::DRIVE`. `game_sim::move_walkers` then casts `Physics::cast_ray` straight
  down from `RAY_HEIGHT` at the walker's new x and z and writes the hit as its translation. The
  body is kinematic and its capsule's lowest point is the root. The ray's `QueryFilter` leaves
  the group `WALKER` out, so a ray that starts over a capsule passes through it. The mover's
  write stands through the solver's step: nothing else moves a kinematic body.
- **A miss** is a ray that hits nothing or anything but its region's collision
  (`collision_key`), on a tick on which that collision is bound (`Physics::collision`). The
  walker keeps its y, takes its x and z, and counts it in `misses`, which is hashed. A region
  whose collision was refused or is not in its table has none bound, so its walkers keep their
  y and count nothing: `Physics::collision_refusal` is what reports a refusal, and the session
  asserts at every counted tick that the collision is bound.
- **A load** costs one tick of the ground. A query answers from the last step's state, and the
  mover runs before the physics sync that binds the collision, so on the tick that loads its
  region a walker takes its x and z and keeps the y of its row: the one it was spawned or
  saved with. No miss is counted, since every load has such a tick. So after a resume, against
  the world that was not reloaded, y may differ for that tick and `Velocity`, which the solver
  takes from two ticks' roots, for that one and the next; every discrete column is equal
  throughout, `misses` among them. The world hashes are equal from the third tick.
- **The walk reads no contact.** A kinematic body and a bound collision make no contact pair,
  and the bound below does not depend on that: it is the ray's arithmetic alone.

### The bound

A root's height is within `16 · 2^-52 · S` of `HeightTile::height` at the root's x and z,
where `S = |Y0| + M + side · D`: `Y0` the ray's start, `M` the tile's greatest height in
magnitude, `D` the greatest difference of two samples a metre apart, and `side` the tile's
cells along an edge. This is criterion 5(a)'s "collision's tolerance". It is not a tolerance
of the collision, whose triangles are the tile's own samples: it is the roundings of two ways
to evaluate one plane, counted from the code in units of `2^-52`.

- **What is exact.** A bound collision has the identity pose. Both triangles of a cell have a
  normal whose y is 1 in magnitude, so parry's `d` is one and `toi` is its `t`; the hit's x and
  z are the ray's; and the ray's inclusive test of a triangle agrees with the tile's choice of
  one, or on the diagonal gives the neighbour's plane, equal there to the same roundings.
- **How it is counted.** Each operation adds half a unit of its own result, and the errors it
  is given are carried on; products of errors are dropped. It assumes the triangles' vertices
  in the order `HeightTile::collision` lists them, `v00` first, which the solver's build keeps;
  parry's dot product summed x, y, z; `|Y0| > M`, which the session asserts; and no fused
  multiply-add, of which neither path has one.
- **The cast**: `ap.y = Y0 - h00` and each sum of `t = ap · n` over it are at most
  `0.5 (|Y0| + M)`, three in all; the sample differences in `n.x` and `n.z`, their products and
  the one sum they can enlarge are at most `4D`; and `Y0 - t` is a height, `0.5M`. Together
  `1.5 |Y0| + 2M + 4D`.
- **`HeightTile::height`** at this origin: the subtractions that make `fx` and `fz` are exact,
  since `u` and `v` are x and z; a weight and its product carry one unit of the sample it
  weights, and the weights sum to one, so `M`; and each of the two sums adds `0.5M`. Together
  `2M`. A tile whose origin has a negative coordinate also rounds `u` or `v`, and the cast its
  `ap`, which is under `(side + 1) · D` more: that is what the term `side · D` of `S` is for,
  and this square does not use it.
- **The sum** is `1.5 |Y0| + 4M + 4D`, under `2.75 S`; with the walk's heights it is 1.46
  units. The constant 16 stays far above it, so that it need not be counted again for a change
  in the order of an operation, and is still 1.7e-13 m.

The session prints the worst of its 153,600 roots: 0.504 units, 5.3e-15 m, on the M1, where
`S` is 47.6 m.

### Proof

| What | Where |
|---|---|
| Criterion 5(a): 600 ticks over the cooked terrain, each root in the square, within the bound and bit for bit where its mover put it, each walker facing the step it took, each state at its schedule's ticks, no miss, no asset failure | `crates/app/tests/characters.rs`, `the_walkers_walk_the_cooked_terrain_for_600_ticks`, recorded under SOUR with its `::physics` stream |
| `CELL` and `SIDE` are the scene's | The same file, `the_walks_square_is_the_cooked_regions` |
| A load: after a save and a resume every discrete column equals the world's that went on at every tick, x, z and the yaw bit for bit, y within a step's rise on the first tick and equal after it, the world hash from the third; for two saves, the second on the tick of a walker's last step | The same file, `a_resumed_walk_goes_on_as_the_one_it_was_saved_from` |
| A join in another region spawns a crowd there though the first region holds one, and each of its rays, which meets the first region's ground, is a miss: y kept, x and z taken, `misses` one more; the asset failures name the three assets | The same file, `a_join_elsewhere_spawns_a_crowd_that_misses` |
| A walker whose region's collision is not bound keeps its y and counts nothing, though another region's is bound, and where its own is refused | The same file, `a_walker_whose_ground_is_unbound_counts_no_miss`, `a_walker_whose_ground_is_refused_counts_no_miss` |
| A second player's join spawns no second crowd | The same file, `a_second_join_spawns_no_second_crowd`; `walk::tests::the_content_is_spawned_once_and_a_leave_keeps_it` |
| Walkers are spawned in index order, no two at one place in the schedule, and the camera's target is in the square | `walk::tests::a_join_spawns_the_player_and_then_the_walkers_in_index_order` |
| The capsule's lowest point is the root | `walk::tests::a_walkers_capsule_stands_on_its_root` |
| Every path is inside the square; a walker moves on its walking ticks alone, and faces the way it walks | `walk::tests::every_path_is_inside_the_square`, `a_walker_moves_on_its_walking_ticks_alone`, `a_walker_faces_the_way_it_walks` |
| The lights are over the square, at the ray's height | `walk::tests::the_lights_are_over_the_square` |
