# LACTOSE Decisions Log

`docs/architecture.md` states what is decided. This log records why: for each decision with a
non-obvious reason, or one that reversed an earlier default, the rationale, the review finding
that drove it, and what it replaced. Where no reason is recorded in the architecture document,
its earlier revisions or the reviews, the entry says so.

Notation: R1-n is finding n of `docs/reviews/review-1-revision-1.md`; R2-n is finding n of
`docs/reviews/review-2-revision-2.md`; R3-n is finding n of `docs/reviews/review-3-revision-3.1.md`.
Revision 1 is commit `a29af04`, revision 2 `f65d2b6`, revision 3 `4c7b609`, revision 3.1 (the
editorial split) `d58492a`, revision 3.2 `0ac9fd0`, revision 3.3 the commit that carries
D140. Section references (§) are to the current `docs/architecture.md` (revision 3.3) unless
a revision is named. "Recorded in revision 3.1" marks rationale the author supplied during the
editorial pass rather than one taken from a review.
`docs/reviews/traceability.md` maps every finding to where it is addressed.

## 1. Goals and scope

**D1. Determinism is an engineering property, not a prediction guarantee** (§1 goal 2, §2, §9.4)
- Why: bit-exactness pays only when a predicted entity's inputs are identical on both machines,
  and they are not: the client world holds kinematic proxies with different contents and
  insertion history, corrections arrive quantised, and the simulation reads unreplicated state
  (transient columns, contacts, warm-start, timers). What it does buy is zero corrections for
  solo traversal through static geometry when keys match and comparison happens in quantised
  space, plus SOUR, replays and desync debugging. Revision 3.1 therefore reconciled in quantised
  space, with a milestone 4 criterion of a replay hash plus a correction rate. The threshold,
  fewer than one correction per minute during solo traversal over static geometry at 100 ms
  round trip with 1% loss, is the case where bit-exact determinism should yield near-zero
  corrections, so it is the test that determinism is doing its job (recorded in revision 3.1).
  Revision 3.2 reconciles at full precision instead: lost inputs alone exceeded the threshold,
  so inputs carry redundant history and the client simulates the quantised value it sent, and
  once corrections carry every simulation-read field at full precision, comparing in quantised
  space is redundant (R3-17, D77).
- Driven by: R2-7, which disagreed with the framing R1-8 introduced; R3-17 for full-precision
  reconciliation.
- Replaced: revision 2's "cross-architecture determinism is a product requirement" and its
  milestone 4 criterion "x86 server, ARM client, hashes equal"; revision 3.1's reconciliation in
  quantised space (R3-17). Revision 1 had cross-architecture determinism as a non-goal.

**D2. No fixed player cap** (§1 goal 6, §2, §9.1, §9.7)
- Why: a user decision for revision 3 (recorded in revision 3.1). Bounding server cost by active
  entities (through `Frozen` regions) and per-client cost by relevance makes the cap a
  deployment parameter rather than an architectural one. Thirty-two clients in milestone 4 is
  enough to exercise relevance sets and priority accumulators beyond the trivial case while
  fitting a CI runner.
- Driven by: no finding; the user's decision. R3-13 later made the activation radius and the
  join cap the explicit deployment parameters (§9.7, D78).
- Replaced: four-player co-op (revisions 1 and 2); milestone 4's four clients became thirty-two.

**D3. Intel Macs are a non-goal** (§1)
- Why: their argument buffer tier cannot hold the bindless heap (revision 2 §10.1).
- Driven by: R1-12 ("Intel Mac argument buffer limits").
- Replaced: revision 1 supported macOS through MoltenVK without an architecture limit.

**D4. Tracing and reflection from day one** (§3)
- Why: Goal 1 cannot be measured without tracing (revision 2 §3). A type that cannot be
  reflected cannot be serialised, replicated, snapshotted or shown in a future editor
  (revision 2 §3); serialisation and replication need the registry (revision 1 §2).
- Driven by: no finding.

**D72. No Bevy** (§2 Language)
- Why: a user decision at the start (recorded in revision 3.1). The gap analysis found Bevy
  lacks access-derived ordering, a unified work-stealing pool, fibers or continuation
  scheduling, a frame graph with aliasing, cache-sized chunking, immutable assets, parallel
  serialisation and late-latching, and its wgpu backend blocks the render-graph and GPU-driven
  goals.
- Driven by: no finding.

## 2. Identity and ECS

**D5. Process-local `EntityId`; every stored reference is a `StableKey`** (§7, §2 Identity)
- Why: process-local IDs from a block table differ between server and client, because the
  table's state depends on the order regions requested blocks; every ID-keyed rule (RNG, command
  order, physics insertion, sorted reductions) then diverges even with bit-exact floats.
  Per-player reserved blocks forced remapping of predicted IDs already held in components,
  history and sent inputs, and could run out mid-fight. Cooked entities derive `NetId` from
  placement so clients know it without a message. Revision 3.2 makes the stable key an enum
  (`Net`, `Predicted`, `Placeholder`) used by every reference, relationship, render slot, event
  target and RNG key, because references keyed by `NetId` alone made predicted spawns
  unreferenceable and invisible for a round trip, and switching the RNG and ordering key at bind
  mispredicted every random outcome. The server records a predicted spawn's prediction key as
  its permanent origin key, the ordinal is the spawning command's position in the tick's total
  command order, a spawn the server never echoes is destroyed when the processed-input
  acknowledgement passes its input tick, and the alias table is part of the prediction snapshot
  (R3-1). `NetId` doubles as the persistent ID (D7).
- Driven by: R2-1, R3-1, R3-12.
- Replaced: revision 2's 64-bit IDs allocated in 4096-index blocks from a persistent block
  table, with per-player reserved blocks the server confirms or remaps; revision 3.1's three
  identities (`EntityId`, `NetId`, `PersistentId`) with `NetId`-only references and prediction
  keys as a temporary substitute (R3-1, R3-12).

**D6. `EntityId` carries no region bits and is `NonZeroU64`** (§7)
- Why: an 8-bit region in the ID meant an entity could not cross a region boundary without a
  new ID invalidating every reference, and capped regions at 256 (R1-5). `NonZero` makes
  `Option` free (R2-24).
- Driven by: R1-5, R2-24.
- Replaced: revision 1's 32-bit index, 24-bit generation, 8-bit region.

**D7. `NetId` is the persistent ID: cooked from (scene, authored placement GUID, child path), runtime from one server counter at command apply** (§7, §15.5)
- Why: an ID taken from the source asset's GUID collides when a prefab is placed twice or has
  children; a global counter mutated by spawning systems serialises them unless it is assigned
  at apply (R2-12). The placement GUID is authored because placement-index IDs were fragile
  (R3-4). Revision 3.2 drops the separate `PersistentId`: a persistent counter separate from the
  `NetId` counter made the post-load discrete-state test fail by construction, because `NetId`
  was not persisted while RNG streams and ordering are keyed by it, and two server counters were
  redundant (R3-12).
- Driven by: R2-12, R3-4, R3-12. R1-15 had recommended the GUID.
- Replaced: revision 2's GUID-derived cooked IDs and a server counter in global resources;
  revision 3.1's separate `PersistentId` from (scene, placement, child path) with its own server
  counter.

**D8. Typed reference fields remapped on load** (§7, §15.4)
- Why: once references stopped being serialised as `PersistentId` and `AssetId` (a revision 1
  rule that revision 2 dropped), the bulk-copy fast path copied raw `EntityId`s and handles
  into a new process.
- Driven by: R2-12.
- Replaced: revision 2's plain bulk copy.
- Addendum (D142, lane binds-design, 2026-11-15): no load remaps the references of the rows it
  loads. An `EntityRef` holds an origin key and an `AssetRef` an `AssetId`, each the same on
  every machine and loaded as exported; the one exception is an owner, written as its `NetId`
  and resolved at a load. The binds a load makes rewrite a bound `Net` key already stored in the
  world, as every bind does.

**D9. Components are `NoUninit + CheckedBitPattern`** (§6, §2 Component data)
- Why: padding bytes made a raw-byte hash nondeterministic (R1-6). `AnyBitPattern` then banned
  `bool`, enums, `Option`, `NonZero` and niche IDs, pushing gameplay code to hand-encode `u8`
  against Goal 3; only untrusted bytes (saves and network input) need validation. `NoUninit`
  implies `Copy`, so handles cannot be refcounted and asset lifetime comes from region asset
  sets (R2-24). Because `NoUninit` forbids the padding that ordinary field orders create, the
  `#[component(key = ...)]` attribute reorders fields by alignment and inserts padding fields
  the registry zeroes and skips, and data-carrying enums are verified against the pinned
  `bytemuck` before they are permitted (R3-24).
- Driven by: R1-6, R2-24, R3-24.
- Replaced: revision 1's plain `#[repr(C)]` structs; revision 2's `NoUninit + AnyBitPattern`;
  revision 3.1's manual padding (R3-24).

**D10. Per-row change ticks, a structural change log and per-consumer read state** (§6, §2 Change tracking)
- Why: per-column, per-chunk ticks amplified sparse writes about 100 times in replication
  (R1-10). A per-row dirty bit carries no time, so extract (every tick) and clients with
  different acknowledged ticks cannot share it: whoever clears it first hides the change from
  everyone else (R2-3). A tick per row lets each consumer read rows newer than its own read
  state, at 4 bytes per row per tracked column. `set_if_neq` keeps equal rewrites out of the
  stream; slices take an explicit dirty range because whole-column slices otherwise bypass
  tracking (R2-19). Saves do not need change tracking because they diff against the cooked
  baseline (R2-3). R2-3's single last-seen tick per client, with no per-packet bookkeeping,
  cannot represent partial sends under a bandwidth cap, so replication keeps a per-client,
  per-entity acked tick (R3-3, D76). The coarse chunk tick is written once at dispatch because a
  split job writing it was a data race; despawns had no row to carry a tick, hence the
  structural change log; the tick unit is the simulation tick, clamped forward periodically
  (R3-7).
- Driven by: R1-10, R2-3, R2-19, R3-3, R3-7.
- Replaced: revision 1's per-column, per-chunk ticks; revision 2's per-row dirty bitmask read by
  replication, extract and persistence; revision 3.1's one last-seen tick per client, per-write
  coarse chunk tick and no structural log (R3-3, R3-7).

**D11. 16 KiB chunks, with SOUR varying capacity** (§6, §8.3)
- Why: the size is borrowed from Unity DOTS; a wrong size costs only performance, provided SOUR
  varies capacity.
- Driven by: R2-30, R2-15.
- Replaced: revision 2's open spike "chunk size per archetype versus fixed 16 KiB", removed in
  revision 3.

**D12. Owned entities migrate with their owner** (§6)
- Why: inventory as entities, plus region-owned entities, plus weak cross-region references,
  stranded a player's inventory in the region they left when it unloaded.
- Driven by: R2-12.

**D13. `Replicated` region mode written only at the input sync point** (§6, §9.2)
- Why: client regions that receive server state need a mode in which only replication writes
  rows (R1-14), and nothing may write simulation rows concurrently with systems or extract
  (R2-21).
- Driven by: R1-14, R2-21.
- Replaced: revision 2's `Replicated` mode in which replication wrote rows with no defined
  point.

**D73. A worked system API that the week-one facade implements** (§6.1, §20)
- Why: the week-one facade freezes the API in practice, so without a specification every agent
  would invent one. Continuation completion forces per-entity kernels, and exclusive systems,
  cross-entity writes, physics writes, event emission, command order and the key hash were
  undecided (R3-2). The `worlds` declaration selects where a system runs and the prediction
  world injects its own filter (R3-5, D32).
- Driven by: R3-2, R3-5.
- Replaced: nothing; revision 3.1 had no system API section.

## 3. Runtime model

**D14. Fork-join closures and `'static` futures as separate primitives** (§5.1)
- Why: a stackless async task cannot fork children that borrow its locals with a non-blocking
  parent, because the parent future can be dropped or forgotten while children still hold the
  borrows. The sound alternatives were unsafe at the call site, children only inside the
  parent's poll, or blocking.
- Driven by: R1-1.
- Replaced: revision 1's `Scope::spawn` of futures borrowing the parent's stack.

**D15. Systems complete by continuation; a waiting opener helps only its own scope** (§5.1)
- Why: a worker that steals unrelated work while waiting on a join nests a whole stolen system
  on its stack (worst case the physics step), and can pick up background work that nothing
  preempts. Both lengthen the critical path. Rayon has the same property. Child jobs come from a
  per-worker bump arena reset when the scope closes, because Rust has no stack allocation for an
  unbounded child count, and the opener records a deque watermark at scope open so it never runs
  older unrelated work (R3-25).
- Driven by: R2-2, R3-25.
- Replaced: revision 2's opener that "steals other work until the join counter reaches zero",
  with steal priority own frame-critical, others' frame-critical, then background; R2-2's
  stack-allocated child jobs (R3-25).

**D16. Unconditional abort and a closure-only scope** (§5.1)
- Why: Cargo ignores `panic = "abort"` for tests and benches, Miri and loom unwind, and a panic
  in a `std::thread` worker unwinds only that thread. Without a guard a panicking child leaves
  the counter above zero and the opener hangs, and an opener that unwinds frees a frame others
  still borrow. A guard-object scope is unsound under `mem::forget`. Blocking waits on a worker
  hang in SOUR's one-worker mode instead of failing. The panic hook is installed by the binaries
  only, because a global abort hook broke `#[should_panic]` and property-test shrinking; a test
  that expects an abort runs the binary in a subprocess (R3-23).
- Driven by: R2-9, R3-23.
- Replaced: revision 2's "a panic in any task aborts the process after writing a crash dump",
  which relied on the panic profile; revision 3.1's global abort hook (R3-23).

**D17. Worker classes on performance and efficiency cores; split-on-steal** (§5.1)
- Why: physical cores minus one puts frame-critical tasks on efficiency cores at two to three
  times the latency on Apple Silicon and Intel hybrid CPUs, and macOS offers only QoS, not
  pinning. A fixed 50 to 200 microsecond batch target conflicts with Goal 1: a 300 µs system
  split in two adds more to the critical path than fifteen 20 µs tasks on idle workers. The
  0.5 ms background yield keeps background work from stalling frame-critical joins (R2-2).
  Frame-critical workers equal the performance-core count on every platform because physical
  cores minus one places frame-critical work on efficiency cores on hybrid x86 as well; the
  fallback applies only where no core-type information exists. Two background threads on
  homogeneous CPUs are enough to keep asset decode and compression flowing without
  oversubscribing frame-critical workers; the OS scheduler handles the small overcommit at low
  priority (both recorded in revision 3.1).
- Driven by: R2-23, R2-2.
- Replaced: revision 2's one worker per physical core minus one, two deques per worker, and 50
  to 200 µs batches.
- Addendum (D153, lane eco-qos, 2026-11-24): on Windows `ThreadClass::Background` opts its
  thread into execution-speed throttling (EcoQoS) after setting its priority, and every other
  class hands the thread's throttling back to the system (both masks 0), so a later `enter` of
  another class undoes it, where on Linux the lowered priority stays. No class opts out of
  throttling (the control bit set, the state bit clear): that would hold frame workers at
  high QoS while the game is minimised or covered, which the system's own heuristics lower.
  A refusal is an error of kind `Platform` whose message names the call refused, priority or
  throttling, with the system's error code, both when both fail; both are attempted whatever
  the other does. A reset that Windows 10 before version 1709 refuses as an unknown
  information class is not reported, since such a thread is already under the system's
  management: only the background threads, whose steering is missing there, warn.
  `ThreadClass::Io` sets its priority and resets the throttling state to the system's, as
  the other classes do, until a measurement says otherwise: Windows' EcoQoS is held on mains
  power too, stricter than the utility QoS the class has on macOS, and an IO thread's work
  between blocking calls is the latency from a completed read to its waiter. Rules out an
  opt-out for the frame classes, a background setting that outlives the class on Windows,
  and a log line from every thread on a system that has no such setting. The two open
  questions, Io's EcoQoS and an opt-out under gamepad-only play, are a verification row of
  gate none, each with the run that decides it.

**D18. Timer root, present thread, futures for main-thread requests, time scale** (§5.1, §11)
- Why: with no coordinator and a main thread that only pumps events, something must wake at tick
  deadlines, cap catch-up and pace frames. A worker waiting synchronously on a main-thread job
  while the main thread blocks in present (FIFO present, or `nextDrawable` for up to a second)
  on a frame that needs that worker deadlocks. Slow motion affects every player under a global
  time scale, and pause in multiplayer needed a defined meaning. The catch-up cap stops a hitch
  spiralling into ever-longer frames, and four ticks (about 67 ms) is the largest cap that keeps
  a frame under the display interval on the target hardware (recorded in revision 3.1). Beyond
  the cap time is never slowed: a client re-syncs its clock and resends inputs, because slowing
  a client's time made it fall behind the server and cascade into corrections, and a server
  climbs the overload ladder (D78), because slowing time was its only overload response and
  slowed it for everyone. Clock sync is expressed in simulation time, and catch-up and
  re-simulation ticks share the cap (R3-20).
- Driven by: R2-22, R3-20.
- Replaced: revision 2's "fixed 60 Hz on its own cadence" and a main thread that pumps events
  and presents frames; revision 2 had also dropped revision 1's main-thread lane; revision 3.1's
  slowing of simulation time beyond the cap (R3-20).

**D19. Sync point count fixed per schedule; system sets; locks inside RHI backends** (§3, §5.2)
- Why: revision 1's "exactly four sync points", ordering without system sets, and a `Mutex`
  rule contradicted by Vulkan queue submission were inconsistencies.
- Driven by: R1-22.
- Replaced: revision 1's four fixed sync points, pairwise `before`/`after` constraints and no
  lock exception.

**D20. Stable system keys and a total command order** (§5.2, §7)
- Why: (system order, entity ID) is not a total order: one system can issue several commands for
  one entity and several sources can target one entity, so ties fell to task order. Registration
  order became semantic, so a client with extra systems or a `cfg`-gated plugin changed results;
  the same held for system IDs in RNG keys. Spawns had no ID yet. Revision 3.2 applies commands
  in the stage's execution order first, then (source stable key, per-invocation sequence),
  because applying in key order rather than execution order made a later-running system's
  removal land before an earlier system's addition (R3-2).
- Driven by: R2-14, R3-2.
- Replaced: revision 2's topological sort keyed on registration order and command order (system
  order, entity ID); revision 3.1's key-only order (R3-2).

**D21. Exclusive, internally parallel extract into a staging ring** (§5.3)
- Why: extract cannot overlap the next tick if it reads chunks the tick writes (R1-19). A
  serial 1 ms extract fails whenever everything is dirty (region load, rollback, origin rebase,
  device loss): at the review's estimate of 20 to 40 ns per dirty row, 1 ms covers about 25k to
  50k rows. Writing straight into the GPU scene races up to three frames in flight. A row that
  stopped moving still needs its previous transform set, hence rows dirty in either of the last
  two ticks (R2-18).
- Driven by: R1-19, R2-18.
- Replaced: revision 1's extract overlapping simulation; revision 2's "serial phase, budgeted
  at one millisecond", uploading directly to the GPU scene.

**D74. A vetted deque, loom on the latch and sleep protocol, spans per system and per range** (§5.1, §20)
- Why: loom cannot model a deque, so the deque is `crossbeam-deque`, loom models only the latch
  and the sleep-and-wake protocol, and aarch64 stress tests cover the weak-memory behaviour loom
  does not model. Per-job spans cost more than the jobs, so spans are emitted per system and per
  stolen range and finer levels compile out (R3-23).
- Driven by: R3-23; R2-9 for wider loom coverage.
- Replaced: revision 3.1's per-job spans.

## 4. Determinism

**D22. The boundary is a crate boundary** (§3, §4, §8.1)
- Why: the boundary was drawn per system but clippy configuration is per crate; `net` held both
  RTT measurement (needs `Instant`) and rollback (bans it); `nav`'s deterministic half was
  placed in two different crates; terrain collision came from a backend crate outside the
  boundary. The `[boundary]` list in `crate-tiers.toml` is the authoritative statement and the
  architecture references it, because the prose and the file disagreed and some crates had no
  tier; the file gained leaf and game sections, `game-content` joined the boundary, the `ecs` to
  `task` edge was reworded, and the world hash and bulk copy are generated into `sim` (R3-15).
- Driven by: R2-20, R3-15.
- Replaced: revision 2's boundary of "`net` prediction and rollback, the deterministic half of
  `nav`, and every `game` simulation system"; revision 3.1's boundary list restated in prose
  (R3-15).

**D23. Chunk, row and worker indices unreachable; reductions through combinators** (§5.2, §8.2)
- Why: results depended on chunk layout (reductions in chunk order, per-chunk command buffers,
  scratch keyed by chunk index), and a client builds regions in a different order from the
  server (R1-3). Tests cannot prove "never a semantic key", so it is enforced by construction;
  scratch "keyed by entity range" was meaningless because a chunk's rows do not form an ID range
  (R2-15). Float addition is not associative, so no order-independent float combiner exists:
  float sums use an exact accumulator, and a reduction that needs stable-key order is declared
  `ordered` and pays a parallel sort in finalize rather than a serial one. Finalize may open a
  scope, and dependents are released as range jobs (R3-11).
- Driven by: R1-3, R2-15, R3-11.
- Replaced: revision 1's reductions in chunk index order and scratch keyed by chunk index;
  revision 2's entity-ID-sorted reductions and scratch keyed by entity range; revision 3.1's
  "order-independent combiner" (R3-11).

**D24. Counter-based RNG keyed by (region seed, tick, system key, stable entity key)** (§8.2)
- Why: per-entity keys remove dependence on chunk layout (R1-3); keys must be the same on every
  machine (R2-1); a counter-based generator has no state, so a snapshotted "RNG state" was
  inconsistent (R2-14). The stable entity key is the origin key: the `NetId`, or the
  `PredictionKey` the server records permanently for a predicted spawn, because switching the
  key at bind mispredicted every random outcome (R3-1, D5).
- Driven by: R1-3, R2-1, R2-14, R3-1.
- Replaced: revision 1's region-local stream seeded from region seed and tick; revision 2's key
  of (region seed, tick, system ID, entity ID); revision 3.1's `NetId` key with the prediction
  key as a temporary substitute (R3-1).

**D25. Float rules for `min`, `max`, NaN, `powi` and the FP control register** (§8.2, §5.1)
- Why: `f32::min` and `max` may return either input for ±0, and x86 and AArch64 differ; NaN sign
  and payload are nondeterministic and leak through `total_cmp`, `to_bits`, `copysign` and
  `is_sign_negative`; `powi` is documented as precision-nondeterministic. MXCSR and FPCR are
  per-thread state that audio, codec and driver code sharing the workers may change.
- Driven by: R2-11.
- Replaced: revision 2's rules, which allowed SIMD `min` and `max` and did not cover signed zero,
  NaN sign, `powi` or the control register.

**D26. Fused multiply-add permitted; the x86-64-v3 pin enforced by `compile_error!`** (§8.2)
- Why: rustc never contracts on stable, so "FMA contraction is disabled by compiler flags" named
  flags that do not exist (R1-8). Fused multiply-add is correctly rounded and identical on both
  ISAs; the hazard is `wide` and glam choosing fused or unfused by target feature, which makes
  the pin load-bearing. The pin is silently dropped when `RUSTFLAGS` or
  `CARGO_ENCODED_RUSTFLAGS` is set or cargo runs outside the workspace, hence the
  `compile_error!` (R2-11). The pin is set through target-specific rustflags in
  `.cargo/config.toml`, never the environment variable, because `RUSTFLAGS` replaces them; build
  scripts and proc macros may not depend on boundary crates because they compile for the host
  without the pinned target features (R3-23).
- Driven by: R1-8, R2-11, R3-23.
- Replaced: revision 1's compiler-flag claim; revision 2's ban on `mul_add`.

**D27. `math` does not use glam; one `libm`** (§8.2, §4)
- Why: parry's determinism feature turns on glamx `scalar-math` and `libm`, and Cargo applies
  that to every user of the same glam version in a build, so a glam-based `math` computes
  differently in a single-crate test build than in the shipped app. glam's SIMD dot product sums
  in a different order on SSE2 and NEON. Two `libm` versions would break agreement between
  simulation and physics on transcendentals.
- Driven by: R2-11; R1-7 for sharing Rapier's `libm`.
- Replaced: revision 2's `math` with no statement about glam.

**D28. Runtime CPU detection banned only where it selects different numerics** (§8.2)
- Why: `libm` itself detects x86 features at runtime, so a blanket ban banned the crate the
  document mandates; all of its paths are correctly rounded.
- Driven by: R2-11.
- Replaced: revision 2's "no runtime CPU feature detection in boundary crates or their
  dependencies".

**D29. `world_hash` as an order-independent fold of per-entity hashes** (§8.3, §8.1)
- Why: hashing raw `repr(C)` bytes included padding (R1-6); hashing columns in storage order
  makes correct code fail layout mode (R2-15). Revision 3.1 hashed through reflection in `NetId`
  order, which cost tens of milliseconds, so revision 3.2 hashes each entity with a
  monomorphised per-type hasher generated into `sim` and folds the results through an
  order-independent combiner at sync points, which needs no sort (R3-19).
- Driven by: R1-6, R2-15, R3-19.
- Replaced: revision 1's hash over all chunk data; revision 2's field-by-field hash in storage
  order; revision 3.1's sorted reflection hash in `NetId` order on every tick (R3-19).

**D30. Identity-preserving layout perturbations, a chaos mode, a Haswell-masked run** (§8.3)
- Why: revision 2's shuffled insertion and region-load order changed the IDs entities received,
  so ID-ordered behaviour changed legitimately and produced false failures. One versus N workers
  on 4-vCPU CI runners finds far less than a seeded chaos schedule (R2-15). The Haswell-masked
  run is part of the architecture matrix R2-11 asked for. The full matrix exceeded the
  pull-request budget, so a pull request runs workers mode and one layout capacity and the rest
  runs nightly (R3-19). Layout and chaos are runtime options on the world and executor builders,
  with a recorded job log, because `cfg(test)` and Cargo features cannot reach dependencies
  (R3-28).
- Driven by: R1-3, R2-15, R2-11, R3-19, R3-28.
- Replaced: revision 2's layout mode (shuffled insertion, forced compaction, different region
  load order) and a two-runner architecture mode.

**D31. Stable clippy and `cargo-deny` instead of a custom lint crate** (§8.3)
- Why: a custom lint crate would require nightly, against the stable toolchain decision (R1-9;
  revision 2 §7.4). Clippy never lints dependencies, so `cargo-deny` allowlists them (R2-11).
  Miri runs on nightly as the one exception to the stable-toolchain rule, because Miri needs
  nightly (R3-23).
- Driven by: R1-9, R3-23.
- Replaced: revision 1's `determinism` lint crate.

**D75. Resolved feature sets compared per binary and included in the build ID** (§8.3, §9.1)
- Why: Cargo resolves features per build, so a client-only feature could change boundary
  numerics invisibly, and a lockfile-only build ID cannot see it. CI dumps
  `cargo tree -e features` for the boundary dependencies of each shipped binary and of the SOUR
  test crate and requires them identical, the SOUR test crate's dependency set mirrors the
  server binary, and the resolved feature set is part of the boundary build ID (R3-9).
- Driven by: R3-9; R2-11 for feature unification.
- Replaced: revision 3.1's lockfile-only build ID.

## 5. Networking and snapshots

**D32. A separate client prediction world** (§9.4, §2 Netcode)
- Why: region modes apply per region, so a `Simulated` client region ran every system on every
  entity while replication also wrote those rows: two writers per row. Snapshotting whole
  regions plus a Rapier clone every tick cost plausibly 5 to 20 MB per tick across a ring of up
  to 40. The server had nothing to resync a client area from. Revision 3.2 specifies how the
  prediction world runs, because its system selection, its coexistence with the replicated
  world, presentation's collision queries and re-emitted events were unspecified: systems
  declare their worlds and the prediction world injects a predicted-only filter, the prediction
  copy of the local player shadows the replicated copy, static collision is an immutable shared
  asset, presentation events deduplicate across rollback, proxies follow per-tick history kept
  in the ring, and Rapier's internal solver state is not corrected (R3-5).
- Driven by: R2-6, R3-5; R1-18 for predicted entities colliding only with static geometry and
  each other.
- Replaced: revision 2's predicted active area of client-simulated regions; revision 1's
  prediction region.

**D33. Ring depth derived from the re-simulation budget; rebuild from replicated state** (§9.4)
- Why: a 12-tick ring is 200 ms, short of real round trips (R1-18). A correction k ticks deep
  costs k times (systems, physics step, snapshot) in one frame, so the cap must come from the
  budget and the measured per-tick cost; nothing derived revision 2's 40-tick cap (R2-6).
- Driven by: R1-18, R2-6.
- Replaced: revision 1's 12-entry ring; revision 2's RTT-sized ring capped at 40 ticks with
  "requests a full area snapshot".

**D34. Copy-on-write snapshots in `lactose-predict`, built only if measured necessary** (§23 COW, §10, §22)
- Why: not built up front. With a prediction world holding only predicted entities, a full copy
  of its mutable columns is small. R2-6 asked for copy-on-write from day one; the author kept it
  measured because the smaller world removes the cost that motivated it (recorded in
  revision 3.1). It is built only if the milestone 1 measurement of prediction-world snapshot
  cost exceeds its budget.
- Driven by: R2-6, whose day-one recommendation is rejected for this reason.
- Replaced: "copy-on-write chunk snapshots, a later optimisation" in `lactose-sim` (revisions 1
  and 2).

**D35. Staged network data and a presentation-side interpolation buffer** (§9.2, §9.3)
- Why: nothing defined when received inputs and state were applied, so they could race systems
  and extract. Interpolating 20 to 30 Hz snapshots needs a per-entity buffer sampled about
  100 ms in the past; writing replicated rows directly steps visibly, and interpolating into
  rows every tick dirties every remote entity every tick (R2-21). A predicting client must run
  slightly ahead and adjust its tick rate by one to three percent as RTT changes (R2-22). The
  interpolation buffer is owned by `net` because it is network state outside the boundary and
  sampled per frame; the presentation schedule reads it through a `net-api` resource rather than
  having it copied into the presentation snapshot at extract, as R2-21 had proposed (recorded in
  revision 3.1).
- Driven by: R2-21, R2-22.
- Replaced: revision 2's "send rate 20 to 30 Hz, interpolated on the client" with no staging
  point, input policy or clock sync.

**D36. Lag compensation covers NPCs** (§9.5)
- Why: in PvE co-op the targets that need rewinding are NPCs. The 250 millisecond cap covers a
  200 ms round trip plus one send interval; beyond it the server stops rewinding and the client
  is told, so a high-latency player cannot hit targets that moved a quarter second ago (recorded
  in revision 3.1).
- Driven by: R2-21.
- Replaced: revision 2's "player transforms and colliders only".

**D37. Proxies in the past are an accepted limitation** (§9.4)
- Why: kinematic proxies sit about half a round trip plus the interpolation delay in the past
  while the local player is ahead, so co-op pushing fights; the review asked for this to be
  named with a mitigation, which is tentative presentation until confirmed.
- Driven by: R2-21.

**D38. Handshake includes a protocol hash over replicated and boundary types, a boundary build ID and a cooked-data hash** (§9.1, §6, §7)
- Why: "schema hash plus `net` version" let builds with different gameplay code, Rapier, glamx
  or `libm` versions, or different cooked simulation data, connect and silently mispredict.
  Revision 3.2 hashes only replicated and boundary component types, keyed by explicit component
  keys, because registration-order type IDs differ between client and server, whose presentation
  types differ by design, so a registry-wide schema hash would refuse every connection (R3-8).
  The build ID includes the resolved feature set (R3-9, D75).
- Driven by: R2-30, R3-8, R3-9.
- Replaced: revision 2's registry schema hash and `net` crate version; revision 3.1's
  registry-wide schema hash and lockfile-only build ID (R3-8, R3-9).

**D39. The server holds a player at a region boundary until the client is ready** (§14)
- Why: accepting a correction storm instead was considered and rejected (revision 2 §8).
- Driven by: R1-14.
- Replaced: revision 1, which did not specify client gating.

**D40. Snapshot contents; the server never rolls back** (§10)
- Why: a chunk copy misses state outside chunks: Rapier body sets, contact manifolds, warm-start
  impulses, island sleep state, joints, the relationship reverse index and in-flight command
  buffers; restoring chunks without the physics world produces different results (R1-4).
  Snapshots are per world, and only the prediction world is rolled back (R2-1). The
  counter-based RNG has no state to snapshot (R2-14). Revision 3.2 adds the
  prediction-to-network alias table (R3-1, D5), proxy history and the presentation event log
  used for deduplication (R3-5, D32) to the prediction snapshot.
- Driven by: R1-4, R2-1, R2-14, R3-1, R3-5.
- Replaced: revision 1's "a chunk copy and takes microseconds"; revision 2's `snapshot(area)`
  including the block cursor and RNG state.

**D76. A replication gather phase and per-client, per-entity acknowledgement** (§9.3)
- Why: a single last-seen tick per client cannot represent partial sends under a bandwidth cap,
  and the server had no defined read phase. A gather phase, exclusive and parallel like extract,
  copies advanced rows and the structural log into a per-tick staging buffer that per-client
  packing reads off the critical path; each client has a per-entity acked tick and a ring of
  packet-to-entity lists, so an acknowledgement advances exactly the entities it covered;
  entities travel under short per-connection handles, and destroyed entities as tombstones from
  the structural log (R3-3).
- Driven by: R3-3.
- Replaced: one last-seen tick per client and "no per-packet bookkeeping" (R2-3, D10).

**D77. Redundant inputs, quantised client inputs and full-precision reconciliation** (§2 Netcode, §9.2, §9.4)
- Why: lost inputs alone exceeded the milestone 4 correction threshold, so each input packet
  carries the last N inputs, and the client quantises inputs before simulating so it simulates
  exactly the value the server receives. Comparing in quantised space was redundant once
  corrections carry every simulation-read field at full precision, so reconciliation compares
  per field at full precision (R3-17).
- Driven by: R3-17; R2-7 earlier (D1).
- Replaced: revision 3.1's quantised-space comparison and inputs without redundancy.

**D78. A server capacity model: activation radius, archetype-owned chunks and an overload ladder** (§9.7, §6, §5.1, §9.3)
- Why: per-region chunks fragmented storage when players scattered, and the only overload
  response was slowing time for everyone. Chunks belong to archetypes and region membership is a
  component, so scattered players add rows, not mostly-empty chunks; a region is `Simulated`
  within an activation radius of any player; the overload ladder shrinks the radius, decimates
  outer-ring non-player systems by tick parity and refuses joins, and server time is never
  slowed. Server IO has its own blocking pool so region publish latency does not grow with
  player count, packets are parsed on a dedicated network thread at frame-critical priority, an
  entity entering a `Frozen` or unloaded region is frozen at the boundary, and asset publish
  timing is journaled as an input (R3-13, R3-20).
- Driven by: R3-13, R3-20.
- Replaced: revision 3.1's region-owned chunks and catch-up slowdown as the server's overload
  response.

**D79. Interest management in the first networking deliverable** (§2 Netcode, §22)
- Why: "from day one" meant designed into the first network code rather than bolted on, and
  milestone 4 is the first networking deliverable; the wording was clarified (recorded in
  revision 3.1).
- Driven by: no finding.

## 6. Rendering and presentation

**D41. Grid cell plus offset in the GPU scene; a typed render space** (§12.4)
- Why: camera-relative positions produced at extract change for every instance whenever the
  camera moves, so every tick would rewrite every instance's transforms (500k instances times
  about 96 bytes is about 48 MB per tick). The cell difference is small, so subtracting in the
  shader is precise in f32. A distinct type prevents implicit conversion from simulation
  scalars.
- Driven by: R2-4.
- Replaced: revision 2's camera-relative 32-bit positions produced at extract.

**D42. One indexed indirect draw per pipeline over a compacted index buffer** (§12.4, §2 Draw submission)
- Why: Metal has no indirect-count (R1-12). On MoltenVK, multi-draw-indirect runs a CPU loop
  encoding one Metal draw per command, and emulated indirect-count still encodes the maximum
  draw count, so zero-instance draws cost CPU encode and GPU front-end time proportional to the
  maximum every frame. R2-5 prescribed one indirect draw per pipeline with programmable vertex
  pulling over fixed-size clusters, which behaves the same on every backend and needs no
  indirect-count. Revision 3.2 reverses the vertex-pulling part of that prescription:
  non-indexed cluster draws lost post-transform vertex reuse at roughly five times the vertex
  work, so the cull pass compacts surviving clusters' triangles into one 32-bit index buffer per
  pipeline over a global vertex pool and issues one indexed indirect draw per pipeline. Skinned
  instance bounds are inflated, foliage deforms in the vertex shader, and LOD is per instance in
  stage one (R3-21).
- Driven by: R2-5, R3-21; R1-12 earlier.
- Replaced: revision 1's multi-draw indirect with count buffers; revision 2's zero-instance
  draws as the primary path; revisions 3 and 3.1's fixed-vertex-count clusters with degenerate
  padding (R3-21).

**D43. Native Metal in milestone 3; `rhi-api` unstable until the Metal spike** (§2 Graphics, §12.1, §20)
- Why: the GPU-driven path is CPU-bound on MoltenVK (R2-5). Freezing `rhi-api` after Vulkan
  alone means Metal's residency, argument buffers, heaps and indirect command buffers force
  breaking changes later (R2-10).
- Driven by: R2-5, R2-10.
- Replaced: revision 2's macOS through MoltenVK with native Metal "second", and every `-api`
  frozen once its first backend passed conformance.

**D44. Slang emits MSL and metallib directly; pipeline caches persisted** (§12.2, §2 Shaders)
- Why: SPIR-V to Metal at cook time needs Apple's `metal` compiler, which does not run on Linux.
  MoltenVK converts SPIR-V itself, so cooked metallibs serve `rhi-metal`. Drivers compile at
  pipeline creation on every backend, so "no runtime shader compilation" was false. Metal offers
  only non-returning 64-bit atomic min and max, from Apple8 (M2); M1 has none, hence the
  stage-three capability gate.
- Driven by: R2-27; R1-12 for choosing a shader toolchain at all.
- Replaced: revision 2's metallibs produced from SPIR-V at cook time and "no runtime shader
  compilation".

**D45. Metal backends handle aliasing and residency explicitly** (§12.1)
- Why: automatic hazard tracking does not cover heap-aliased transients or argument-buffer
  resources, which need residency calls.
- Driven by: R2-27.
- Replaced: revision 2's "the backend emits barriers or relies on Metal's hazard tracking".

**D46. Deferred lighting with the G-buffer in tile memory** (§12.5, §12.1)
- Why: the uber-shader needed a lighting architecture (R1-23). On tile-based GPUs an off-chip
  G-buffer costs about 150 MB per frame at 1440p, about 9 GB/s of M1's 68 GB/s, so the RHI
  gained memoryless attachments and pass-local reads, which a "what all APIs share" rule had
  excluded (R2-28).
- Driven by: R1-23, R2-28.
- Replaced: revision 2's deferred G-buffer with no tile-memory requirement.

**D47. Pass type is a permutation axis; 96 pipelines created at load** (§12.5)
- Why: fixed axes are a hard constraint of GPU-driven batching and of MoltenVK's per-pipeline
  compile cost (revision 2 §10.5). The material axes omitted pass variants; the review estimated
  about 64 to 80 graphics pipelines (R2-28). Motion vectors are a G-buffer target rather than a
  pass type, because a motion-vector pass doubled geometry work (R3-21), so the axes give 48
  graphics pipelines. The budget of 96 leaves headroom for post-processing, compute, UI and
  debug pipelines, kept small because MoltenVK compiles each at creation (recorded in
  revision 3.1).
- Driven by: R1-23, R2-28, R3-21.
- Replaced: revision 2's four material axes only; revision 3.1's motion-vector pass type, which
  gave 64 pipelines (R3-21).

**D48. Late-latch the full orbit transform; the camera rig is presentation** (§5.3, §13)
- Why: latching rotation alone turns a third-person orbit camera about the wrong point (about
  40 cm off-centre on a fast flick) and keeps a stale, collision-shortened boom. "The yaw
  actually displayed" is unknowable when input is sampled, so input carries absolute yaw and
  pitch. CPU light binning in view space and pre-latch cascades are invalid after the latch, and
  mouse rotation per frame is unbounded, hence world-space GPU binning, padding and a clamped
  delta. Revision 3.2 bins lights in camera-cell-relative space because "world space" read as
  absolute 32-bit positions, pads only CPU cascade fitting because GPU culling reads the latched
  buffer, and rechecks boom collision at latch time because it was evaluated before the latch
  (R3-29).
- Driven by: R1-11, R2-17, R3-29.
- Replaced: revision 2's rotation-only latch, camera collision in the simulation and inputs
  stamped with the displayed yaw; revision 1's camera and view matrices patched before
  recording; revision 3.1's world-space light binning and culling pad (R3-29).

**D49. Render slots in a renderer-owned side table** (§12.4)
- Why: as a derived column in simulation chunks, a rollback restored chunks but not the
  renderer, leaking or aliasing slots, and a CPU slot column contradicted the GPU-side free
  list. Revision 3.2 allocates slots on the CPU in the renderer's slot table, because the CPU
  must know slot indices to write updates and the GPU free list still contradicted a CPU slot
  table (R3-29); slots are keyed by `StableKey` (R3-1) and freed from the structural change log
  (R3-7).
- Driven by: R2-18, R3-29.
- Replaced: revision 2's render instance slots as a `derived` column; revision 3.1's GPU free
  list (R3-29).

**D50. A presentation interface crate, snapshot and schedule** (§13, §5.3)
- Why: gameplay could depend only on foundation crates and none described presentation, so it
  could not spawn VFX, play audio, drive UI or emit debug draw. During the overlap nothing was
  safe to read for camera smoothing, UI animation, the audio listener, markers or per-frame pose
  evaluation, without which skinned characters judder on 120 and 144 Hz displays. Presentation
  owns pose evaluation and the renderer owns skinning: pose evaluation is CPU work on the
  presentation snapshot per frame and skinning is a GPU compute pre-pass, so splitting by where
  the work runs keeps `presentation` free of RHI types (recorded in revision 3.1).
- Driven by: R2-16.
- Replaced: revision 2's "the render side holds no CPU mirror of simulation data".

**D51. A null RHI backend** (§12.1)
- Why: graph tests, and a server binary that must not link Vulkan, need a headless RHI.
- Driven by: R2-26.

**D80. Remote transforms upload through the staging ring; a triple-buffered presentation snapshot** (§5.3)
- Why: the client's dominant render data path, remote entities, bypassed the specified pipeline,
  and interpolation needs three snapshot buffers so a frame can interpolate between two while
  extract writes a third. The presentation schedule samples the interpolation buffer each frame
  through a lock-free `net-api` resource (a seqlock per entity with a batch sampling call) and
  uploads remote transforms through the same staging ring as extract; the client's replicated
  world runs no simulation systems (R3-14).
- Driven by: R3-14; R2-16 earlier.
- Replaced: revision 3.1's double-buffered snapshot and unspecified remote upload.

## 7. Assets and persistence

**D52. Asset versions are inputs; hot reload is server-coordinated and tick-stamped** (§8.2, §14)
- Why: an atomic pointer swap is observable mid-tick (R1-14); in multiplayer, simulation assets
  must change at the same tick on every machine (R2-30).
- Driven by: R1-14, R2-30.
- Replaced: revision 1's publication by atomic pointer swap.

**D53. `io` is a foundation crate with a blocking-pool reference backend** (§4, §14)
- Why: kqueue is not completion-based file IO on macOS and io_uring is unavailable in Docker CI
  (R1-16). As a backend crate, `io` made the edges `asset` to `io` and `persist` to `io`
  illegal (R2-20).
- Driven by: R1-16, R2-20.
- Replaced: revision 1's io_uring, IOCP and kqueue behind one completion API; revision 2's `io`
  as a backend crate.

**D54. Transient means written before read every tick; accumulated state is persistent** (§15.1)
- Why: a loaded process started with default transient columns and a fresh physics world, so the
  save/load comparison passed only for a world at rest. Animation phase drives hit frames and
  body velocity lives only inside Rapier, so neither is a cache; a falling boulder would stop
  mid-air after a load. Transient columns are zeroed by the ECS at the input sync point every
  tick and the scheduler checks statically that every reader is ordered after a declared writer,
  because R2-13's poison test detected almost nothing (R3-22).
- Driven by: R2-13, R3-22.
- Replaced: revision 2's transient as "default-initialised on load", with velocity caches and
  animation phase as examples; revision 3.1's poison test (R3-22).

**D55. Typed save records; a patched baseline keeps runtime entities** (§15.2)
- Why: (PersistentId, field ID, value) entries cannot express runtime spawns, destroyed cooked
  entities, added or removed components, or region moves, and "drops the rest" on a patched
  baseline deleted every runtime-spawned entity, players included. A cooked entity that moves
  between regions becomes `Destroy` in the source region and `SpawnFromBaseline` with its
  current fields in the destination, because a move recorded only in the source region lost the
  entity (R3-4).
- Driven by: R2-12, R3-4; R1-15 earlier.
- Replaced: revision 2's field-value overlay entries and its drop rule; revision 3.1's
  `SetField` region moves (R3-4).

**D56. A save copies persistent columns only** (§10, §15.3)
- Why: a full rollback snapshot of every area, including a physics clone a save never
  serialises, stalls all players for milliseconds.
- Driven by: R2-13.
- Replaced: revision 2's "snapshot every active area"; revision 1's claim that the snapshot "is
  a chunk copy and takes microseconds".

**D57. The save/load test reloads in place** (§15.5)
- Why: comparing hashes at the save tick cannot catch a component wrongly marked transient
  (R1-15). Comparing a loaded process with an un-reloaded original compares different states (no
  manifolds, warm-start or sleep state), so both sides reload (R2-13). The comparison of the
  fresh process against the un-reloaded original, bit-exact for discrete state, holds only
  because `NetId`s and the server counter are persisted (R3-12, D7).
- Driven by: R1-15, R2-13, R3-12.
- Replaced: revision 1's hash equality at T; revision 2's comparison at T+K against the
  original.

**D81. Region overlays reach clients on relevance; the record format lives in `bundle`** (§9.3, §15.2, §4, §14)
- Why: clients built regions from the unmodified cooked baseline and would show destroyed trees,
  so the server sends a region's overlay, or a digest the client verifies, when the region
  becomes relevant, and the client applies it before uploading any static instance. `persist`
  could not reach the baseline under the tier rule, so the record format moved into the
  foundation crate `bundle`, shared by `cook`, `asset`, `persist` and `net`. A region's asset
  set includes the assets of migrated resident entities (R3-4).
- Driven by: R3-4.
- Replaced: revision 3.1's overlay that never left the server.

**D129. The `persist` facade: what sections 4, 9.3, 15.2, 15.3, 15.4, 15.5 and 19 left open** (§4, §9.3, §15.1, §15.2, §15.3, §15.4, §15.5, §19, `lactose-persist`, `lactose-ecs`, `lactose-bundle`, `lactose-reflect`, `lactose-net-api`)
- Why: the facade is written before its implementation so `app`, the game crates' migrations,
  the journal tooling and the section 15.5 tests build against the final surface; each choice
  below is one the sections did not settle, and each is a contract in
  `crates/persist/README.md`.
  - *The diff writes a changed baseline component whole, never `SetField`, for the migration
    rule's sake alone.* Section 15.2 lists both for a changed row and decides neither, and
    either is one rule per state (D101). A migration step is an opaque function over a value's
    fields by ID, so the loader cannot know which fields a step reads, and a layout change
    always comes with a re-cook, so the old baseline value a partial record would need is gone;
    a whole value is the one thing a step can run on. The costs, accepted at milestone 1: the
    unchanged fields of a changed component travel with it, which `net` sends uncompressed (a 1
    KiB component with one 8-byte field changed, over 1,000 rows, is a 1.04 MB overlay against
    27 KB with `SetField`, a factor of 38 that grows with component size), and a content patch
    to a field the save never touched does not reach an entity whose component the save
    touched, since `Overlay::rebase` keeps an `AddComponent` whole and it overwrites the
    patched row. A verification row measures both on the milestone 3 scenes and decides a
    per-component rule and a partial-value migration rule; `SetField` stays in the format and
    the loader, and `Migrations::migrate_overlay` refuses it under a changed version or digest
    with `Unsupported`.
  - *A save carries a layout digest beside each type's schema, and equal versions with
    different digests are refused.* A document's `ComponentSchema` (key, version, size,
    top-level field ID, offset and size) is equal across a reorder inside a nested `#[value]`
    struct, renumbered enum discriminants and a same-size type change, so the fast path would
    reinterpret the old bytes silently, and `World::load_region` has the same blind spot.
    `LayoutDigest` is xxh64 over the layout part of `TypeInfo::write_schema` (after the key,
    version, role, persistence and tracking bytes) with two changes: the Rust name of a
    `Struct` or `Enum` field is replaced by an empty tag, so renaming a `#[value]` type, an
    enum or a field is free, and a primitive's tag stays; and each enum variant's name is
    written beside its value, in declaration order, so a permutation of discriminants among the
    variants is seen, and a variant rename or a reorder of the variants' declarations is a
    version bump with a step that changes nothing. It sees all three changes and not a tracking
    flag. `RegionRecords::layouts` carries one per type a section holds bytes of;
    `Migrations::migrate` takes it, and on equal versions an equal digest is the fast path and
    a different one `VersionMismatch`. What no digest sees is a change of meaning under an
    unchanged layout (a field's unit; one `#[value]` struct replaced by another of the same
    layout, or one enum by another of the same size with the same (name, value) pairs in the
    same order; one primitive by another of the same tag), which only a version bump and a step
    carry. Rules out trusting the document schema, a loader that relies on the container's
    schema hash, and a silent permutation of variants.
  - *A transient type is taken by presence, never by value, and a persistence change is
    restored from a zero value or dropped, with no new field.* `Migrations::migrate` returns
    the all-zero value of the registry's size for a type whose persistence is `Transient`,
    whatever the document's schema, digest and bytes, with no version check and no step;
    `migrate_overlay` never reads a transient component's bytes (kept under an equal schema, so
    the `Arc` is returned; zeroed under a changed one). A type now transient is restored zeroed
    (`Loader::migrate` moves a resource to the transient keys). A type now persistent is
    restored from a zero value by two rules, since a document records which resources were
    transient and not which components were: a transient key joins the resources as the
    all-zero value at the registry's layout and no step runs; a component is read by the
    persistent rule from the schema and digest it was saved under, so a type made persistent
    must have kept the version and layout it was saved under, or have the steps from that
    version, which run over the all-zero old value; `Loader::bundle` validates the result like
    any value. A type now `derived` is dropped: a component leaves its spawn record and its own
    records are dropped whole, and an overlay left with no record becomes `None`, since a
    derived value is rebuilt on load and the build declared it so. A removed transient type is
    `NotFound` like any removed type, since the document does not record persistence. Rules out
    a layout change to a type that stays transient breaking a save.
  - *A migration is a plain function per (type, version read), run in version order over the
    value's fields by ID; the loader assembles by the registry's layout and refuses what a step
    left unset or left over.* The binary keeps no historical layouts (§15.4), so a step is
    typed on neither version; it sees `FieldValues`. A document version above the build's and a
    missing step are `VersionMismatch`; the value is validated through `TypeInfo::validate`
    after the chain; a type the registry lacks is `NotFound`, never dropped. Rules out closures
    and stateful migrations, implicit defaults for a field a step left unset, and silent drops
    of a removed type (a persistence change is the stated exception above); a removed, renamed,
    split or merged type has no step today and is named as additive.
  - *Every value this crate writes is canonical, and the policy table refuses what the world
    hasher refuses; a saved value is at most 16 KiB.* The ECS exports memory bytes; `persist`
    rewrites every `lactose_math::Scalar` leaf to its canonical bits (D105), as the hash does;
    `SchemaTable::from_registry` refuses a raw float or a foreign scalar tag with
    `Unsupported`, as `TypeTable::register` does, and a saved type over `MAX_COMPONENT_BYTES`
    with `InvalidData`, which the ECS caps for components and not for resources, so
    registration gains the same refusal (below).
  - *`SchemaHash` is over the saved types' key, version, role, persistence and layout digest,
    ascending by key.* Tracking and derived types change nothing; it is the container's
    shortcut and a tool's line, never what the loader relies on.
  - *A region's records are the overlay with the seed, the persistent resources with their
    schemas, the transient resource keys and the layout digests beside it, in one canonical
    form.* `Overlay` has a field for none of them (`docs/verification.md`);
    `RegionRecords::check` is the form (no empty overlay as `Some`, the hash equal to the
    overlay's, every list ascending, the transient keys disjoint from the resources' types,
    schemas one-to-one with resources, digests exactly the carried types), produced by every
    builder and refused by every writer and decoder, so equal state gives equal records, except
    that records migrated from an older build keep the saved bytes of a now-transient
    component, which no loader reads. The relevance message is
    `RegionRecords::to_relevance(table)`, built by the server's `app` from the same records a
    save holds, behind a normal `net-api` dependency, so the `Cooked` rule and the
    canonicalisation exist once; the message leaves the digests and resource schemas behind,
    both ends sharing a build by the handshake's protocol hash. Rules out a second `None` rule
    in `app` and raw resources in the message.
  - *The container's shape is types; a region is a section written and read on its own; the
    bytes are the implementation's within stated invariants.* A preamble stating the
    header-and-index block's length, the block hashed on its own, no whole-file hash, each
    section one zstd frame hashed on its own with its index entry stating its offset, sizes and
    hash, and its content stating the region, seed and baseline hash the entry states, so
    `decode_section` refuses a section that disagrees with its entry;
    `RegionRecords::encode_section` per region on a worker, the one builder of an
    `EncodedSection` (read through `entry()` and `bytes()`), and `Container::assemble`
    afterwards; `Container::index_len`, `index` over a prefix and `decode_section` over one
    section's bytes, so a streaming load reads the front of the file and the sections it wants,
    and a damaged section leaves the others readable (§19). Caps before allocation as
    `lactose-bundle` does; `decode(encode(c)) == c`; bytes deterministic within a build and not
    across builds; `CONTAINER_FORMAT_VERSION` moves with any change. Rules out a whole-file
    hash, a whole-slice-only API and serial encoding of every section.
  - *Nothing in this crate runs on a thread or touches a file.* The save copy is `sim`'s pass
    on frame-critical workers; the diff, the section and the assembly are pure functions `app`
    runs as background tasks; the slot write is `app`'s through `io`. Rules out an executor or
    an `io` dependency here.
  - *The loader validates before anything loads, and a mismatched baseline hash means rebase
    first.* `Loader::bundle` refuses the mismatch rather than rebasing, since the dropped
    records need a cross-region pass the crate does not have yet; `RegionRecords::rebase` is
    the per-section step.
  - *A save carries no asset table and no region mode.* Both are resolved or decided outside
    the boundary (§14; `Directed` control or the policy) and the world hash covers both (§8.3),
    so section 15.5's hash equality between a save and its load holds under the condition that
    the load resolves the same table (one store, no publish between the save and the load) and
    the policy's mode; carrying an optional table and mode per section is deferred to milestone
    3 with `lactose-asset`.
  - *Cross-crate additions, for the implementation lane and the lanes named:* `lactose-ecs`
    exports its `bulk::schema_of` as `pub fn document_schema(info: &TypeInfo) ->
    ComponentSchema`, the one derivation of a document's schema, which
    `SchemaTable::from_registry` calls; `lactose-bundle` exports its schema-table encoder and
    decoder (`write_table`, `read_table`) for the container's resource schema table;
    `lactose-bundle`'s `ComponentSchema` gains the layout digest (a format bump) and
    `World::load_region` compares it, after which `RegionRecords::layouts` goes and a cooked
    column's same-size change is caught at the sync point too; a committed record per
    registration set of each saved type's version and `LayoutDigest` (a `Registry::dump` with
    the digest beside each type will do), compared per type by a test that fails when a type's
    digest changed and its version did not, and on a field ID reused (§15's "CI rejects ID
    reuse"), the guard that keeps a version bump from being forgotten; registration
    (`TypeTable::register` or `WorldBuilder`) refuses a non-derived resource over
    `MAX_COMPONENT_BYTES` where it refuses components; `[harness]` gains `lactose-persist` when
    its reload tests land.
  - Named and deferred: field-level records and the migration of partial values (the milestone
    3 row); the re-homing pass after `rebase` (milestone 3); the slot write through `io` and
    the disk-full and corrupt-save policies (§19, milestone 4); declared type drops, renames
    and cross-type steps; a section's list of transient component keys; the region's asset set
    beyond the baseline's and the streamed baseline (milestone 3); a pinned table and mode per
    section; the compression level and the measured save cost; a serde bridge in `reflect`,
    which no save needs.
- What the design reviews changed (r1: 2 serious, 6 minor defects, 4 design findings; `61ca11f`
  was the facade before it): the layout digest per section and the refusal on equal versions;
  transient types by presence; the 16 KiB cap stated and the registration refusal named; the
  relevance message from the records through `to_relevance`; the schema hash over layout parts;
  the schema-table export named; `RegionRecords::check` and the refusals; the per-section
  container with a prefix-readable index; the rationale rested on migration with both costs
  stated and the verification row at milestone 3; the table-and-mode condition; the refused
  migration shapes named; r2 (5 minor): the persistence-change rules, the digest's empty struct
  and enum tags, the section's content agreeing with its entry behind `entry()` and `bytes()`,
  the transient keys disjoint from the resources; r3 (3 minor): a now-persistent component read
  from its saved version and a now-persistent resource zeroed with no step, an emptied overlay
  `None`, variant names in the digest so a permutation is seen and a variant rename is a bump,
  the test rows one change per case; r4 (3 minor): this entry made one text with the crate's,
  the exception to equal records named (migrated records keep a now-transient component's saved
  bytes), the digest's test rows pinned to the variants' names swapped over unchanged values
  and a declaration reorder named as a bump; r5 (1 minor): the declaration reorder pinned by a
  test row, and what no digest sees of an enum stated as the same (name, value) pairs in the
  same order.
- Driven by: milestone 1, the `persist` facade brief and its design reviews r1 to r5
  (2026-10-18 to 2026-10-24).
- Addendum (lane persist-impl, 2026-10-25): implemented. Every todo!() is replaced; the one
  public change is D134's `RegionRecords::rebase(&mut self, patched, schemas)`. `[harness]`
  lists `lactose-persist`, whose reload tests (four in `tests/reload.rs`, one in
  `tests/physics.rs` over `physics-api`'s test backend, included by path, bit-equal with its
  twin) record under SOUR and agree under workers, repeat, layout (rows 1, 7, 64, 16 KiB) and
  chaos (seeds 1 to 3). What the facade left to the implementation: a section is one zstd frame
  at level 3 with zstd's checksum off (the entry's xxh64 covers the frame) and the content size
  on; the resource schema table is written by this crate byte for byte as `lactose-bundle`'s
  crate-private `write_table` writes one, `tests/format.rs` holding the two equal until bundle
  exports it; `SchemaTable`'s derivation is held equal to the ECS's by the loader's acceptance
  in `tests/roundtrip.rs` until the ECS exports `document_schema`; `diff` refuses a baseline
  persistent column saved in another schema than the table's (`InvalidData`; `Loader::bundle`
  says `VersionMismatch` for it and for a derived column the diff accepts); `assemble` refuses
  a header of another format (`VersionMismatch`); a persistent component's `SetField` under a
  changed version or digest is `Unsupported`, while a transient type's `SetField` is dropped
  when its schema differs and kept when it is equal, its value loading zeroed either way.
  D133's invariant is what `from_export` rests on: in `tests/diff.rs` 200 seeded histories of
  legal writes, unloads and reloads over two regions keep the world a forest with `from_export`
  never failing, every unload's records reload (each edge a reload breaks is a row's edge to a
  live entity of the other region whose chain returns to the row; 10 in the 200), and a restart
  in either order loads and round-trips exactly. The level, measured on an Apple M1 (release,
  median of 7, load 3.9 to 3.5) over a 100k-row region of four small components: levels 1 and 3
  within 5% of each other in size (level 1 smaller on float noise, larger on structured
  values), level 3 at most 22.6 ms; levels 6, 9 and 19 cost 3 to 270 times more for no gain.
  Mutation checks: each change kind of the diff, each of `check`'s canonical-order refusals,
  the block and section hashes and their seeds, both caps, the index order and prefix read, a
  skipped or reordered migration step, the scalar canonicalisation of a spawned, gained or
  resource value on the save and the load, the transient `SetField` rule, the reuse of an
  unchanged overlay, both baseline-schema refusals, a runtime owner dropped or refused by the
  diff, and each part of D134's rebase (the re-diff, the patched rows as the base, the kept
  overlay as what is applied, the owner, derived and transient rules, `Destroy`, a persistent
  `SetField`'s write, the `check` and the schema precondition) each fail a test. The
  cross-crate additions above (ecs `document_schema`, bundle's table codec export and digest,
  the committed version-and-digest guard, the 16 KiB registration refusal) remain for their
  lanes.
- Addendum (lane data-path, 2026-11-15; review rounds 1 and 2): the whole-project review of
  milestone 1, findings D3, D4 and D5, with review round 1. A container's sections are checked
  against each other and against the header by `Container::check_sections(header, sections)`,
  which takes the header and each section's `RegionRecords` and needs no `Container`. An entity
  resides in a section when the section spawns it (`Spawn` or `SpawnFromBaseline`) or holds
  records other than a `Destroy` for a cooked row of its baseline; the check refuses, with
  `InvalidData` naming the `NetId` and the regions, one `NetId` resident in two sections, and a
  runtime `NetId` spawned at or above the header's `next_net_id`. `Container::decode` runs it
  after every section decodes and before anything is built, and `encode` before writing, so
  `decode(encode(c)) == c` whenever `encode` succeeds; `insert`, `assemble` and `decode_section`
  do not run it. A writer that assembles encoded sections runs it over the records first: app's
  `encode_save` does so before it spawns a task, so a refused save writes nothing and the slot
  keeps the last good save (the failure is `Source::Save`, logged). A world's own export can
  fail it today: a server world accepts a direct spawn under a runtime `NetId` at or above its
  counter and leaves the counter (verification row "A `Server` world's direct spawn under a
  runtime `NetId`"). The check walks each overlay's records in their canonical order: they
  ascend by `NetId`, and runtime IDs sort below cooked ones (the cooked bit is the high bit), so
  the highest runtime ID is the last record before the cooked tail; persist's
  `tests/container.rs` pins that order. Its cost against `index` plus `decode_section`, release,
  median of 9: +1-3% on 100k spawns in one or two sections, and +7-11% on two sections whose
  100k cooked rows all changed (load 9.75 13.13 18.63 to 9.13 12.95 18.53). The case that needs
  a baseline, a section that spawns a cooked `NetId` from the baseline while another section's
  baseline holds that row unchanged and does not destroy it, is refused by `app::load` before
  any world exists; a home region with no section in the file is not checked until the region
  store (milestone 3). A reference to a runtime id at or above the counter (an `EntityRef`, an
  owner) is not checked: the container has no field kinds, and the effect is an alias, not a
  failed load. Registration refuses a field with an ID of zero bytes (`PlainArray<_, 0>`, an
  empty `#[value]` struct, an array of them), at any depth, naming the type and the field, in
  `StructInfo::check`, since a document schema states each field by a non-empty range; a tag
  type and `Padding<0>` still register, and the ECS's `schema_of` panic and the nameless
  `from_registry` failure are no longer reachable from a registered type. Migrate, then rebase
  onto the re-cooked baseline, then bundle is proven for a type the cooked baseline carries
  (`Health` cooked at version 1 and 2, `tests/migrate.rs`): the result equals the native version
  2 save and loads a world of the same hash and export; `app::load` runs it once the store names
  a region's current baseline (D136). Mutation checks: the zero-byte arm, each `check_sections`
  call, the counter's use of the last runtime record, the residency of changed rows and app's
  baseline check each fail their tests.
- Addendum (D142, lane binds-design, 2026-11-15): `Loader::binds` reads a saved world's binds
  from its sections; the container format is unchanged. Implemented by the lane `binds-impl`.
- Addendum (lane schema-digest, 2026-11-16; review round 1): the cross-crate additions, built.
  `lactose-bundle`'s `ComponentSchema` carries the layout digest (`new` takes it,
  `layout_digest` reads it; part of equality and of the bytes) at bundle format 2, a format-1
  document refused with `VersionMismatch`; `write_table` and `read_table` are exported and
  `lactose-persist` writes and reads its resource schema table through them. `lactose-ecs`
  exports `document_schema(info) -> Result<ComponentSchema>` (a `Result`, since a derived
  resource may exceed what `ComponentSchema::new` takes) and `LayoutDigest`, moved from persist
  because the digest is now part of the schema the ECS derives; persist re-exports it, and the
  digest's bytes are unchanged. `World::load_region` compares the digest, so a same-size layout
  change at one version is refused in a cooked column and in an overlay, naming the type and
  "without a version bump"; persist's diff and `Loader::bundle` refuse such a baseline column
  first. `RegionRecords::layouts` is gone, and `Migrations::migrate` and
  `Migrations::migrate_overlay` lose their digest arguments, the digest being in the schema they
  already take. Two format versions follow, as D129 implies: `CONTAINER_FORMAT_VERSION` 1 to 2
  and `lactose-asset`'s `RegionBaseline::FORMAT_VERSION` 1 to 2. `WorldBuilder::build` refuses a
  persistent or transient resource over `MAX_COMPONENT_BYTES` with `InvalidData` naming it,
  since a save's schema table holds the schema of every resource that is not `derived`. The
  committed version-and-digest record stays schema-guard's: `SchemaTable::schemas()` mapped to
  (component, schema version, layout digest) is what the loader compares, and `Registry::dump`,
  filtered on its policy, gives the retired field IDs. The spike's recorded hashes moved at its
  snapshot frames alone (frame 1 and each resync), through `crates/app/tests/spike.rs`'s
  `Full::encode`, which writes the region baseline's content hash that format 2 changes: spike
  digest 8db4551c007e6410 to b6a4efa4db9780a4 over 7,200 lines, equal in PR, layout and chaos
  modes; no world hash moved.
- Addendum (lane schema-guard, 2026-11-16; review rounds 1 and 2): the committed
  version-and-digest record, built. `crates/app/tests/schema_record.rs` derives, for the
  engine's registration set (`Game::types()` of a game with no crate), every saved type from
  `SchemaTable::schemas()` (key, schema version, layout digest; `derived` types are not in it)
  and the registry's `TypeInfo` (name, role, policy, field IDs with names and type tags, nested
  `#[value]` structs and arrays of them included, and retired IDs), and compares it with
  `crates/app/tests/schema_record/engine.txt`. One set is recorded: the engine's, which every
  game's set contains; the headless binary's set adds one milestone 1 stand-in and is not
  recorded, and each game binary's set gains a file of its own when it ships (milestone 5). The
  test fails, naming the type, on a digest moved at an unchanged version (both digests named)
  and on a version that fell, for transient types as for persistent ones: no load reads a
  transient type's version, but one made persistent is read from the version and digest it was
  saved under, so a layout change made while it was transient breaks the older saves once it is
  persistent unless a version marks it. Section 15's "CI rejects ID reuse" is three cases, at
  every depth: a recorded ID that names a field of another name, a recorded ID that left the
  fields without being retired, and a retired ID no longer retired; a nested struct's IDs are
  compared while the field holding it holds a struct of the same name or the type's digest is
  unchanged. A field's identity is its ID and name: a type change under one ID and name is a
  layout change, governed by the digest and the version, as a `FieldValues` step rewrites a
  field under its ID, except a `#[value]` struct or enum replaced by one of the same layout,
  which no digest sees; the names are what tell a reuse of the same type from a rename, which
  the digest cannot. A new type, a removed one, a version that rose with any digest and a new
  field fail only until the record is rewritten by
  `LACTOSE_SCHEMA_RECORD=update cargo nextest run -p lactose-app --test integration
  schema_record::`, which
  refuses to write while any of the failures above stands, refuses a record that would not read
  back as the build's, and writes a missing record whole; `LACTOSE_SCHEMA_RECORD=rename` also
  takes a new name under a recorded ID whose type is unchanged as a rename. The record writes a
  field holding a `#[value]` struct as `struct Name` (an array of them `[struct Name; N]`), so
  its parser refuses an ID under a field that holds none; it also refuses an ID both a field and
  retired. The record is compared with LF line endings. Field IDs are read through the accessors
  `Registry::dump` is written from rather than from its text, which nests structs on one line.
  No engine crate has a `register_migrations` yet and `Game::migrations` folds only the game's
  crates, so the first step an engine type needs adds that registration point beside
  `Game::types`' engine list (a transient type's bump needs none until it is made persistent).
  Proof: a same-size swap of `physics::velocity`'s two `Vec3` fields without a bump,
  `anim::bone_link`'s ID 3 given to a new field of its type without being retired (the digest
  unchanged), a same-size swap inside `CollisionGroups`, and `CollisionGroups` renamed with its
  two IDs' names swapped (the digest unchanged) each fail naming the type and are refused by the
  update; the velocity swap with `version = 2` rewrites that type's line alone. The record at
  the merge holds 16 types, 13 persistent and 3 transient. No public signature, manifest or
  recorded SOUR line changed.

**D130. The `io` facade: what sections 4, 5.1, 8.2, 9.7, 15.3, 19 and 20 left open** (§3, §4, §5.1, §8.2, §9.7, §14, §15.3, §19, §20, §21, `lactose-io`, `lactose-core`, `lactose-task`)
- Why: the facade is written before its implementation so `asset`, `app`'s save path, `cook`
  and the server build against the final surface; each choice below is one the sections did not
  settle, and each is a contract in `crates/io/README.md`. The first review (D1, S1 to S4, D3,
  M1 to M9) changed the decode's place, the replace's ordering, failure kinds and return type,
  and three names; the second (N1 to N4) fixed how the decode slices, bounded zstd's window,
  and made the replace's sweep per directory and per process.
  - *Every request is a future that submits at its first poll, resolves once to all of what was
    asked or an error, and is cancelled by drop.* Section 5.1 gives `'static` futures cancelled
    by drop and decides nothing else. A not-started request never runs and has no side effect;
    a started one finishes on the pool thread and discards its result there, so a dropped
    replace never tears a slot and a dropped read never leaks a buffer; the drop never blocks.
    Lazy submission matches the executor's own futures and costs an unpolled future nothing but
    its allocation: its span too is created at the first poll. The cost, accepted: concurrency
    is one task per request, since `task` has no join; a loop that awaits futures one after
    another runs them one after another. Rules out eager submission and a completion handle
    API.
  - *One FIFO queue, no priority, no ordering between requests but through the caller, except
    that replaces of one path run in submission order.* Section 9.7 sizes the pool and says
    nothing of order. `LoadPriority` in `asset-api` orders what SILO submits; milestone 3's IO
    budget decides whether a request carries a priority. Rules out a priority queue at
    milestone 1.
  - *The pool is half the cores on client and server alike.* Section 9.7 states the server's
    rule; the client has none. `IoConfig::for_topology` is `(performance +
    efficiency).div_ceil(2).max(1)` for both (`IoConfig::for_platform` applies it to the
    platform's topology), and `app` may set the count with `IoConfig::new`; `IoConfig` is
    `#[non_exhaustive]` so a later setting adds no breakage. A verification row measures the
    client at milestone 3.
  - *A range is read and decoded as one request at the interface: the pool reads and checks the
    stored frame, and the decode runs in the `ReadAt` future's own poll, on the background
    worker that polls it, as streaming zstd in slices that yield at section 5.1's 0.5 ms.*
    Section 5.1 gives asset decode to the background workers; the review measured a decode at
    1.3 to 12 times an uncached read of its range and 24 to 44 times a warm one (zstd 0.13.3,
    levels 3 and 19, 256 KiB to 32 MiB ranges, on an M1), which on the pool would be CPU
    outside the executor's core count, without a yield, keeping a pool thread from queued
    saves. `docs/verification.md` section 3 requires only the one request, and the signatures
    do not change: a backend with a hardware decoder still completes the whole request. Before
    the decoded buffer is allocated the pool requires the stored range to be exactly one zstd
    frame (`find_frame_compressed_size` equal to its length), not a skippable one, whose
    content size is `decoded_len`; the decode checks its count. Within a slice the stream is
    given about 64 KiB of output at a time, never the whole decoded buffer: with room for the
    whole content and the whole frame as input, zstd takes its single-pass shortcut and decodes
    the frame in one call, which the second review measured at 54 to 75 ms for a 32 MiB frame
    of compressible code (levels 19 and 3, machine load about 16). Decoding in steps makes zstd
    decode through a window buffer of its own, up to the smaller of the frame's window and its
    content size; the context's `WindowLogMax` is set to 27 explicitly, so that buffer is at
    most 2^27 bytes and the bound is this crate's, not zstd's default, and a frame whose window
    exceeds 2^27 is `InvalidData`. The window buffer and the context are allocated by zstd's
    own `malloc`, outside the global allocator, so they are not charged to `AllocTag::Io` and
    are not among the crate's fallible allocations; zstd failing to allocate them is
    `ResourceExhausted`, and every other zstd error is `InvalidData`. `tools/cook` must not
    compress with a window log above 27. Rules out decoding on the pool, a `read` followed by a
    separate decompress call, concatenated or skippable frames, and frames with a window above
    2^27.
  - *Buffers are allocated by the pool under `AllocTag::Io`, exactly the size asked, and owned
    by the caller.* Loaders take `&[u8]` and build the asset, so the read buffer is a
    transient. `MAX_READ_BYTES` (1 GiB) caps each request, not the pool; a range is checked
    against the file's current size, and for an encoded read against the frame's header before
    the decoded buffer is allocated, and every one of the crate's own buffers is allocated with
    `try_reserve_exact`, so a corrupt index is an error value and never an abort (section 19).
    zstd's window buffer and context during a decode are outside this: zstd allocates them
    itself, and its failure to is `ResourceExhausted` too. `read_file` reads exactly the size
    it checked and probes one more byte: a file that changes size while it is read is
    `InvalidData`, and the caller retries. Rules out caller-provided buffers at milestone 1 and
    a retry inside `io`.
  - *The atomic replace is one request that takes `Vec<u8>` and hands it back on failure,
    ordered per path, with its failure modes by kind.* Section 15.3 names the steps and not the
    failures. A replace creates its temporary `<name>.<token><counter>.tmp` in the same
    directory (`"."` for a bare file name) with `create_new`, trying the next counter on
    `AlreadyExists` a bounded number of times, writes, syncs (`F_FULLFSYNC` on Apple), renames,
    and on Unix syncs the directory. The token is eight hex digits taken once per process from
    `std`'s randomly keyed `RandomState` over the process id and the time, and the counter
    eight more. A failure before the rename keeps the previous content and removes the
    temporary: `StorageFull`, `NotFound` (a missing directory, created by `app` at startup, not
    retried) or `Io`; every failure after the rename is `Io`, with the new content in place and
    its durability unknown, so `NotFound` and `StorageFull` always mean the slot is untouched.
    Replaces of one path, as spelled, through one `Io` run in submission order, dropped or not,
    through a per-path waitlist that never blocks a pool thread: the first review showed a
    dropped, started older save landing after a newer one that resolved `Ok`. Two spellings of
    one path, or two `Io`s, are unordered with each other: the last rename wins and neither
    fails because of the other. The first replace into a directory through an `Io`, keyed as
    spelled, sweeps it once, removing every `<any>.<sixteen hex digits>.tmp` whose token is not
    this process's: the leftovers of a crash or of an earlier run, of any name. It never
    removes a temporary of this process, so no replace removes another's, which the second
    review showed happening under two spellings and between two `Io`s when the sweep was per
    path. Two processes writing into one directory are unsupported, since one's sweep may
    remove the other's temporary. `Replace` resolves to `Result<(), ReplaceFailed>`, whose
    `bytes` are the caller's, unchanged and uncopied, so a retry after a full disk needs no
    second copy. Rules out partial-visibility windows, cross-volume failures, temporaries that
    accumulate, an older save overtaking a newer one, and one replace removing another's
    temporary within a process.
  - *The pool's threads are a new class, `ThreadClass::Io`, created through
    `Platform::spawn_thread`.* Section 5.1 names only workers and the platform, present and
    network threads. Utility priority like `Background`, as its own class so a platform that
    pins by class and index never puts an IO thread on a background worker's core; each thread
    under `AllocTag::Io` for its life; it makes file system calls and decodes nothing.
    `Io::start` takes `&dyn Platform` and keeps nothing of the executor; a request's future is
    woken through its `Waker`, so `block_on` and any poll loop drive it. Rules out
    `std::thread` in `io` and a dependency on `Executor`.
  - *The cooker uses the same futures through `Executor::block_on`.* No second, blocking API;
    outputs are written whole with `replace`. Rules out a sync facade.
  - *Backends sit behind a private `Backend` trait (section 20); the blocking pool is the
    reference and io_uring and IOCP are named places; the crate forbids `unsafe` and keeps
    `SAFETY.md` for the completion backends.* On Windows the blocking backend's synchronous
    handles serialise the reads on one `File`; this is stated, and a milestone 3 row decides
    between a handle per pool thread and IOCP. Rules out an `io-api` crate and `unsafe` in the
    reference backend.
  - *Errors: each request lists the kinds it can return.* A system call's error maps through
    `From<std::io::Error>`, with `Unsupported` (`ENOTSUP` from `F_FULLFSYNC`) and `Network` (a
    network file system's timeout) made `Io`, since `app` has no file policy for either; a zstd
    error is mapped from its code, never through `From`. Rules out a kind `app` cannot act on.
  - *One span per request at target `io`, level `INFO`*, created at the first poll, entered on
    the pool thread for the work and in each decode slice, with the names and fields the README
    tables (`io.open` carries `file` from its creation). `io` has no codename, so its target is
    the role name: an exception to section 19's "Log targets are the codenames", with the
    precedent of `physics` for `physics-api`'s contract (D119). Rules out a codename for a
    crate without one.
- Driven by: milestone 1, the `io` facade brief and its design reviews r1 and r2 (2026-10-24).
- Addendum (lane io-impl, 2026-10-25; fix rounds 1 to 4): `lactose-io` is implemented behind
  the facade's surface, by the blocking backend on every platform, with no signature change.
  - Replaces of one path are ordered by a waitlist in the queue, keyed by `Path` equality (so
    `d/./a` and `d/a/` are `d/a`; `./d/a` is another key).
    - A replace of a keyed path waits there. The thread that finishes or skips the one before
      it moves it to the back of the FIFO queue, so it starts after every request first polled
      while it waited.
    - No pool thread waits. A cancelled request is skipped before it starts.
    - `stop` cancels the queue and every waitlist outside the lock.
    - `join` holds the thread list's lock across the joins, so every `shutdown` called at once
      returns only after every thread has exited. `shutdown` is therefore never called from a
      pool thread, which runs the wakers of the requests it completes: behind a `shutdown`
      already joining that thread it hangs, and alone it joins the thread it runs on, which
      panics on Unix (and so aborts a binary) and hangs on Windows.
  - A replace renames over a final symbolic link: the path becomes a regular file and the
    target is unchanged.
  - Error kinds are confined per request.
    - A system call's error maps through `From<std::io::Error>`, and any kind outside the
      request's README list becomes `Io` with its source kept. A `NotFound` from
      `create_dir_all` is therefore `Io`.
    - A `read_dir` entry removed mid-listing is left out.
  - Refused before submission:
    - a length above `MAX_READ_BYTES` is `ResourceExhausted`, checked first;
    - an overflowing range is `InvalidData`;
    - an empty encoded range is `InvalidData`.
    A zero-length `read_at` resolves empty without submitting, even on a stopped pool. A
    refused request still has its span, with `error` recorded.
  - The pool checks a stored range before reserving the decoded buffer: zstd's frame magic,
    `find_frame_compressed_size == len`, and `get_frame_content_size == Some(decoded_len)`.
  - The future decodes with a `DCtx` set to `WindowLogMax(27)`.
    - Each `decompress_stream` call is given at most 64 KiB of output and at most 64 KiB of the
      stored range. The input bound keeps a crafted frame of millions of empty or one-byte
      blocks from being one long call.
    - Output goes into progressively zero-filled spare capacity (`OutBuffer::around_pos`; the
      uninitialised `WriteBuf` would need `unsafe`).
    - The decode yields after 0.5 ms with a self-wake.
    - zstd's memory-allocation code is `ResourceExhausted`; every other zstd error is
      `InvalidData`.
  - The temporary token is a `RandomState` hash of the process id and the first-use time,
    truncated to 32 bits. The counter is process-wide. `create_new` tries 16 names, then gives
    `Io`.
  - Proof: 54 tests under nextest.
    - The proofs that hold a pool thread, or watch a replace's steps, use `#[cfg(test)]` hooks
      of the pool. The sync functions report each sync themselves, so a replace that skips one
      shows a step fewer.
    - The integration tests' allocator records the largest block asked of it. That needs one
      `unsafe impl GlobalAlloc` in `tests/requests.rs`, argued in the crate's `SAFETY.md`; the
      library keeps `#![forbid(unsafe_code)]`. That test binary runs under Miri only with Tree
      Borrows, because of `core`'s tag trailer (`crates/core/SAFETY.md`).
    - Each of these mutations fails at least one test:
      - removing the waitlist;
      - removing the skip of a dropped queued request;
      - removing the output or input step bound;
      - ignoring the sweep's token check;
      - removing the temporary or directory sync;
      - moving the read_file cap after the allocation;
      - releasing a waitlisted replace to the front;
      - joining without the lock.
    - `StorageFull` is tested where `LACTOSE_IO_SMALL_FS` names a small file system; it was run
      on an 8 MiB APFS disk image.
  - zstd is a normal dependency of `lactose-io`, and so of `lactose-app`, so both build
    zstd-sys's C code. Their cross-target clippy on the Mac uses stand-in `CC_<target>` and
    `AR_<target>` scripts.
  - Measured on the M1, macOS 14.7.4:
    - At load averages 6.99 7.94 9.22: the pool's threads run at `QOS_CLASS_UTILITY`, relative
      priority 0. `sync_all` on a directory returns `Ok` on APFS (the data volume and a disk
      image) and on HFS+ and exFAT (fskit) disk images, and `Io::replace` into each resolves
      `Ok`.
    - At load averages 4.42 6.76 8.86 to 3.56 6.38 8.66, the longest decode poll, over three
      runs:
      - 0.75 ms for a frame of 10M empty blocks (82.8 ms before the input bound);
      - 0.95 ms for the same frame decoding to 1 MiB;
      - 0.84 ms for one-byte blocks (2.5 ms before);
      - 0.61 ms for 32 MiB of level-3 text.

**D131. The `app` facade: what sections 2, 5.1, 9.2, 11, 14, 15.3, 16, 18 and 19 left open** (§2, §3, §4, §5.1, §9.2, §9.3, §11, §14, §15.2, §15.3, §16, §18, §19, §22, `lactose-app`, `lactose-io`, `lactose-persist`, `lactose-predict`, `lactose-sim`, `lactose-task`)
- Why: the facade is written before the headless binary, the milestone 1 netcode spike and the
  SOUR test of the assembly so each is written against the final surface; each choice below is
  one the sections did not settle, and each is a contract in `crates/app/README.md`. The first
  review (A to O) changed the time-scale path, added the store of saved regions, removed the
  slot writer in favour of `Io::replace`, and returned the lifecycle's refusals to the caller;
  the second (S1, M1 to M4) reconciled the store against the world after each step, made the
  step that carries a pause the last of its frame, advanced the clock estimate by the ticks the
  client's pacer granted, and made a content resync once per failing frame.
  - *A game crate registers as a `static` of function pointers (`CrateRegistration`), listed in
    `Game::crates`; every `TypeTable` of the process is built by `Game::types` from the same
    list in the same order, engine crates first.* Section 18 forbids code before `main` and
    section 9.1 needs one protocol hash on both ends; a function pointer carries no state into
    a save and the dev-profile restart rebuilds from the same functions. Rules out inventory
    registration, trait objects with state, and per-kind type lists.
  - *One executor per process, built by `start_executor`; one solver pool per world, sized
    `frame_worker_count() - reserved_workers` (at least one), built with an `exit_handler` the
    world's `shutdown` waits on.* Section 16 sizes the pool from the executor; rayon's
    `ThreadPool::drop` returns before its threads exit, so a shutdown that joins workers must
    count solver exits itself. Rules out a shared pool across worlds at milestone 1 (milestone
    4 decides for a client's two worlds) and dropping a world as its shutdown.
  - *The timer root's constants are the assembly's: `CATCH_UP_CAP` four, `LOG_RETENTION` 120,
    pinned `LOG_RETENTION >= CATCH_UP_CAP`; a pacer's first tick is due at its build instant
    and a loop resyncs it before its first frame.* Section 11 names the cap; the retention
    bound is what a rollback across a frame's catch-up needs; the pacer's documented first
    deadline means a paced run that did not poll since the build would start behind. Rules out
    a cap or retention per world.
  - *A time scale reaches the server's pacer by direction: nonzero at `set_time_scale`, zero
    after the step that carries it; the step that carries a zero, pending or the frame
    callback's own, is the last of its frame, and a frame with a pending zero and no tick owed
    runs that one tick; a zero set while an unpause is pending on a paused world cancels it
    with no tick; on a client the fold sets the pacer before the poll.* A pause must reach the
    world before the ticks stop (the world's mirror reads it) and no tick may run after it,
    however many ticks the frame owed; an unpause must make a tick due before any tick can
    carry it; with one path for both, one direction cannot be proved. Rules out the pacer
    reading the world's mirror after the step for both directions, a frame stepping the rest of
    its budget past a pause, and a scale the frame callback sets unpausing the server.
  - *A server keeps the saved state of every region that is not loaded (`Server::kept`), from a
    loaded save or an unload's export diffed once, and reconciles it after every step against
    the world the step left: each export diffed against the baseline its region had when it was
    exported, every region loaded after the step out of the store, every region not loaded out
    of the baselines. It answers a `Load` of a kept region from the store, a frame's own
    `loaded` entry for a kept region lends only its mode and asset table, and a save point
    holds loaded and kept regions alike; an export that cannot be diffed fails the step with
    the server gone.* Under `Anchored` the lifecycle, not the caller, decides what is loaded,
    and section 15.2 saves what the world holds: without the store a region unloaded between
    two saves, or saved but not loaded at the first frame, is lost. The sync point loads a
    frame's bundles before the region policy runs, so a region can load and unload again in one
    step (a join whose player leaves in the step that loads the saved neighbourhood), and under
    `Directed` a reload bundle can be refused after its region's unload: a store reconciled
    against the frame loses both. The diff at unload is the only time the export and its
    baseline are both at hand, and a server that lost a region's saved state must not be saved.
    Rules out refusing `Start::Loaded` under `Anchored`, re-exporting kept regions per save,
    reconciling the store against `frame.loaded`, a frame entry discarding saved state (a
    cooked reset is a named future call), and handing back a server missing a region.
  - *`Start::Loaded` takes a `SavedWorld`, the one shape `load` produces, `save_point` yields
    and `encode_save` encodes.* A save can start a server with no file between, and the records
    are kept at the registry's schemas (`Loader::migrate` at load) so a kept region is re-saved
    without a reload. Rules out a load that produces bundles, and a container decoded per
    region at the first step.
  - *The lifecycle's load, session and asset failures are returned in the output of the step
    that reported them and logged at `warn`; they are not errors of the run.* Section 14 makes
    a refused load a reported event and the tick carries on; a SOUR test asserts there were
    none. Rules out swallowing them in the frame and turning them into a `Stop`.
  - *A client's resync target is stated once: the last clock estimate advanced by the ticks the
    client's own pacer granted since it was taken, or the hint (`Behind`'s server tick,
    `TooOld`'s frame tick) if later, plus the lead; a cooked-content failure in the fold is a
    content resync at the world's own tick with the pacer untouched, once per failing frame
    tick, reported for the resync request.* A stale estimate must never put the world behind a
    frame the inbox holds, which would repeat the resync every frame; the pacer's grants
    already follow a replicated pause and slow motion, which wall time does not, so the target
    no longer overshoots the server after either. Section 14 makes a client-only asset failure
    a request for a resync, not a divergence, so the clock is right and only the content is
    retried, and a failing frame that stays queued through a pause must not repeat it. Rules
    out `Source::Cooked → Stop`, a clock resync for a content failure, and advancing the
    estimate by wall time.
  - *The error policy is a value, `ErrorPolicy::respond(source, error) -> Response`, a table at
    milestone 1: `Stop` for the executor, a load, the server and an unkept prediction failure;
    `Resync` for a kept prediction failure and a cooked failure; `Log` for a save.* Section 19
    gives `app` the policy; a table a test reads is the smallest shape that is also the
    milestone 4 extension point (kinds read then). Rules out responses chosen at the call site.
  - *The slot is written with `lactose_io::Io::replace` and nothing in `app` wraps it;
    `Headless` starts the one `Io`, creates the save directory at start, and shuts the pool
    down before the executor.* Section 15.3 gives the atomic replace to `io` (D130); a wrapper
    would restate its contract and drift. Rules out a `write_slot` in `app` and `std::fs` on a
    worker.
  - *A replay executor is for step-driven runs only; `Headless::run` refuses one.* A recorded
    log is followable only by the same sequence of runs; a paced loop interleaves steps and
    passes by wall time. Rules out replaying a paced run.
  - *`app` logs at target `app`, an exception to section 19 like `io` (D130) and `physics`
    (D119).* The assembly has no codename, and `EnvFilter` matches a directive's target by
    prefix, so the engine's codename would select every `lactose_*` crate's default-target
    events. Rules out a section 23 row for the assembly and the module path as the target.
  - *Cooked content comes from a `Cooked` stand-in (`baseline` by hash, `table` by region,
    `pin`) until `lactose-asset` lands at milestone 3, when `load`, `build_server`,
    `build_client`, `Headless::start` and the fold change signature with it, listed then.* The
    headless app and the spike need three calls and no store. Rules out a milestone 1
    dependency on the asset store's traits.
- Driven by: milestone 1, the `app` facade brief and its reviews r1 and r2 (2026-10-24).
- Addendum (lane app-impl, 2026-11-14; review rounds 1 to 3): the facade is implemented with no
  public item changed. A paused TickPacer still pays the tick it owed when it stopped, so the
  server's frame resyncs the pacer before polling while `time_scale()` is zero, and the
  client's step 3 does the same while its pacer runs at zero; the README states both. A
  `Start::Loaded` under `Anchored` queues every saved pinned region for the first step
  (`RegionMode::Frozen`), as `Directed` queues every region: a pinned region is simulated
  whenever the server runs, so a resumed world matches the one that was never saved, tick for
  tick (section 15.5). A table whose pin fails at a store answer is no refusal: the region
  loads `Frozen` with no table, logged at `warn`, and takes one through `TickInput::assets`, as
  a region with no table does, while its `Load` request stays visible to the store's driver; a
  region queued at `build_server` is never requested, so there a pin failure, or a saved pinned
  region with no table under `Anchored`, fails the build (`NotFound`, or the pin's error); a
  stored state `Loader::bundle` cannot bundle is a `LoadFailure`, which the lifecycle does not
  retry, so the caller recovers it with its own `loaded` entry. An event the game's session
  applier fails is a `SessionFailure` in `StepOutput::failures` (lactose-sim, below), so
  `failures.is_empty()` means nothing was refused. The SOUR test of the assembly runs a sketch
  whose player is a dynamic body its input steers, so the solver pool and the input applier
  enter the hash, and it fails unless the last sample was applied and the body moved. The
  milestone 1 proof is tests/proof and tests/headless.rs; 17 mutations of the behaviour (the
  pause ending its frame, the cancelled unpause, both paused resyncs, rate zero as paused, the
  tick that carries a pending pause, the store reconciled against the world, the pre-step
  baseline of a refused reload, the clock target by granted ticks, TooOld's hint, one content
  resync per failing frame tick, the input applier, the pinned regions queued at a resume, the
  store answer's pin failure loading with no table, the applier's refusal reported, and the
  build's pin failure failing the build under `Anchored` and under `Directed`) are each caught.
  `lactose-app` is a `[harness]` package and `lactose-app-headless` a feature root; the binary
  installs `tracing-subscriber`'s `fmt` subscriber to stderr (features `fmt`, `std`), exits 2
  when its final save fails, and the release profile sets `panic = "abort"`.
- lactose-sim (D131 review): `RegionLifecycle::apply_sessions` reports an event
  `SessionApplier::apply` fails as a `SessionFailure { tick, player, error }` with the
  applier's error, beside its `curd` warning; the event is still skipped. `SessionFailure`'s
  doc and `crates/sim/README.md` say so. No signature changed.
- Addendum (lane app-client-fix, 2026-11-14; review rounds 1 and 2; the whole-project review's
  S1, S2, S5 and C1): a prediction world is built `Directed`. `lactose-sim`'s builder refuses an
  `Anchored` world that is not a `Server`, and `build_client` refuses it earlier, before the
  solver pool starts, with its own message. A prediction world's region is `Frozen` until its
  table is published and `Simulated` after: `app` folds a bundle `Simulated` when the relevance
  carries a table and `Frozen` when it does not, a `RegionChange::Assets` sets it `Simulated`,
  and a full frame or an `Irrelevant` drops a pending mode with its table. The cost: a region
  the server holds `Frozen` with its table published is simulated by the client's prediction
  world, because `RegionChange` carries no mode. Each update corrects a claimed entity there,
  since the server sends a claimed entity whole in every packet (`lactose-net-host`'s whole-send
  rule, section 9.4; 58 corrections in 60 frames in the proof's harness, which follows that
  rule); a sender of changed rows alone would leave it uncorrected until the next full frame. A
  mode variant is a `lactose-net-api` change, decided before `lactose-net`'s packer sends region
  changes (docs/verification.md, section 4). The client's resync hint is
  `StagedInbox::accepted_tick`: the reason's frame was accepted, so the hint is never before the
  reason's tick. `app` alone takes the prediction world's lifecycle failures, once per frame
  after `reconcile`, and logs them at target `app`. A refusal is a repeat, dropped unlogged,
  only if its tick and region were reported since the last `Predictor::resync`; that set is
  cleared after every resync (frame steps 1, 2 and 8), because a rollback re-passes recorded
  bundles, so a refusal repeats, and a re-simulation can refuse a bundle its first application
  loaded. A reported refusal or an asset failure is a content resync at the world's own tick,
  reported in `ClientOutput::resync` (section 14: a client-side asset failure requests a
  resync). This supersedes, for this crate, D118's "A prediction world's asset failures are
  `predict`'s to take": `crates/sim/README.md` and `crates/predict/README.md` say so, and D118
  stands as history. Each solver pool's `start_handler` enters `ThreadClass::PhysicsSolver`
  before any job, independent of the backend; `lactose_physics_rapier::backend` enters it again
  for a pool built without the handler, and entering the class a thread is already in is
  harmless. The floating-point assertions run in debug builds only: `lactose-physics-api`'s step
  asserts the deterministic state before and after the backend's step, on the executor worker
  the step ran on, and `lactose-physics-rapier` asserts it inside its pool's `install`, on the
  solver thread that steps; the other solver threads' state is set once at thread start and is
  not re-checked (`crates/physics-rapier/README.md`, Known gaps).
- Addendum (lane spike-net, 2026-11-15; review rounds 1 and 2): the milestone 1 netcode spike
  (`crates/app/tests/spike.rs`) measured the whole-send rule (D121, section 9.4) with its own
  packer: fifty claimed bodies cost a mean 12.4 kB per update (worst 20.4 kB), about 371 kB/s at
  30 Hz, eleven times the `SendBudget` default of 1,100 B per packet at 30 pps; a lone claimed
  character costs 456 B. Per thrown body per update, 397 B: 292 B of payload (Transform 56,
  Velocity 48, RigidBody 40, Collider 144, Lifetime 4) and 105 B of 21-byte row headers;
  Transform and Velocity with their headers are 146 B (37%). A Transform-and-Velocity-only send
  would be about 7.3 kB in an update carrying all fifty (20.4 kB whole) and about 4.6 kB on the
  mean, still 4 to 7 times the budget, so `lactose-net`'s packer must budget whole sends across
  updates or split them. The spike's correction figures were taken with every claimed body in
  every update, unbudgeted, so they are not what `lactose-net` will see: under a budget each
  body is compared about a tenth as often. The data does not reopen D121. Open, for the planner:
  whether a whole send must carry components that do not change while the entity is claimed
  (RigidBody, Collider). A whole-world `Client::hash` comparison is meaningful only when every
  dynamic entity in the prediction world is claimed or static; the spike compares a column (the
  carrier) where it is not.
- Addendum (D142, lane binds-design, 2026-11-15): `build_server` gives a `Start::Loaded` world
  the saved world's binds; `load` refuses a save whose sections bind one origin twice.
  Implemented by the lane `binds-impl`.

**D136. The `asset` facade, and the change it makes to `asset-api`'s store contract: what sections 4, 5.1, 8.2, 14, 15.2, 18, 19 and 20 left open** (§3, §4, §5.1, §8.2, §9.7, §14, §15.2, §18, §19, §20, §22, `lactose-asset`, `lactose-asset-api`, `lactose-bundle`, `lactose-io`, `lactose-task`, `lactose-app`, `lactose-persist`, `tools/cook`)
- Why: the facade is written before its implementation so the cooker's skeleton, the milestone
  3 `app` and `persist` build against the final surface; each choice below is one the sections
  did not settle, and each is a contract in `crates/asset/README.md`. The design review (r1:
  S1, M1 to M7) found that the store's rule for failures changed `asset-api`'s merged contract
  and that the reference store met neither the old text nor the new; it also changed how a
  cycle's failures are decided and what a mount retries. Its second round (r2: N1, N2) found
  that the suite's check of that rule asserted nothing of a store that reloads by itself, and
  that the order-independence of a load's failure holds only while the index stands still.
  - *The pack is SILO's own format, owned by `lactose-asset`, written by `PackBuilder` and read
    by `Store::mount`: a payload area, an index sorted by asset ID that holds each asset's
    version, `CookedHeader` and explicit range, and a 24-byte trailer whose last eight bytes
    are the same in every format version.* Section 15.2 puts the record format in `bundle` and
    names no pack, and `bundle` fixes baselines and overlays only. The writer lives with the
    reader because the conformance harness and the cooker both need it, a backend crate cannot
    dev-depend on the leaf cooker, `bundle` is inside the boundary, where a compressor is a
    determinism review and a pack is not simulation data, and `asset-api` is the interface
    another store implements over another container. The cooker, a leaf, names `lactose-asset`
    for it. The builder compresses, so `io`'s three frame rules (one frame, its content size, a
    window of at most 2^27; D130) are met in one place for every writer, and it keeps a frame
    only when it is shorter than the bytes. A pack holds one version of an asset; offsets are
    explicit so milestone 3's streaming writer needs no new format; the index is hashed and a
    payload is checked by its version when loaded; a mount is one open and two reads, so a
    restart's cost follows the index and never the payloads (section 18). An index length is
    checked against the file before it is read, so one past the file is `InvalidData` whatever
    its size. `add` takes an ID again when the content has the same version, since equal
    baselines of two regions are one asset, and refuses another version, which is where two
    names that hash to one ID surface. Rules out a pack format in `bundle` or `asset-api`,
    compression in the cooker, several versions of one asset in a pack, and a mount that reads
    payloads.
  - *A cooked pack reaches a running store by `Store::mount`, called by whoever knows the
    cooker ran; "newest" is the version in the mounted pack with the latest place, and a place
    is taken by the call, in call order.* Section 14 makes versions unordered and D98 makes
    "newest" a fact about the store's index. Mount order is a fact about the store alone: no
    counter in the pack, no clock, no ledger. The place is the call's, not the completion's, so
    mounts in flight at once name what mounts in turn name, and no named version depends on
    which read finished first; which version is current still follows the loads, as it must. A
    watched directory needs an `io` request that does not exist yet (D130; milestone 2). Rules
    out a cook sequence or timestamp in the pack, a manifest read by the store at milestone 1,
    unmounting, and completion-ordered mounts.
  - *Hot reload is following: an asset whose newest version was asked for, by name or as a
    declared dependency, is followed; a mount asks again for the followed assets it renamed,
    for those whose named version failed for a reason of the source when the mounted pack holds
    that version and is where it is now read, and, transitively, for the followed assets that
    had failed for one of either.* `asset-api` lets a store load "the new current version of an
    asset it has already loaded". One rule covers a new version, a fixed version of a failed
    asset, an intact copy of one whose pack was damaged or unreadable, an asset first named by
    a later pack, and the dependants any of these had failed, so the driver watches
    `generation` and requests nothing again. A failure is of the source when another pack
    holding the version might load it: every failure of the read (`Io`, `ResourceExhausted`,
    `InvalidData` for a range past the file or a stored range that is not one frame,
    `Cancelled`) and content that does not hash to its version. It is of the version when the
    same content would fail from any pack: `Unsupported`, `VersionMismatch`, and a loader
    refusing bytes that hash to the version; a mount that does not rename such an asset does
    not read it again, so a stale cooked format is not re-read at every mount of a dev session.
    Rules out reload driven by the caller, reload of assets loaded only by exact version, a
    retry of every failure at every mount, and a damaged pack that a later intact copy does not
    repair (review M3).
  - *D136 changes `asset-api`'s merged contract (D99): while `generation` is unchanged, `get`,
    `newest` and `resolve` answer as they did; a recorded failure stays the answer until the
    outcome of a later load replaces it; a change of the index changes no answer by itself.*
    D99's text said a failure "stays the answer until a later request retries", that `newest`
    is `Failed` "only when ... the load of the version the index names has failed", that the
    current version "changes only by a publication", and that answers stand while the
    generation does. For a store whose loads take time these cannot all hold: a retry in
    flight, or a newly named version in flight, would have to turn `Failed` into `Pending` with
    nothing published and nothing failed. Both stores also made a published version current
    without a publication, and the reference store answered `Pending` after a cook with the
    generation unmoved, against the text as it stood (review S1). The generation's promise is
    the one kept, because a driver's loop is built on it and it is what lets a region not be
    resolved every frame; the other sentences are amended to it in
    `crates/asset-api/src/store.rs`. `newest`'s failure is that of the last load to end of a
    version the index named when it ended, whoever requested it, or of the last request that
    found the index naming none. The current version changes when a version is published while
    named, or when a request for the newest version or a store's own reload finds the named
    version published. No lookup sees a change the generation does not show, nor the reverse
    (the next point). The generation moves on every recorded failure, a failed retry and a
    repeated request for an unnamed asset included, so every retry ends in a move and a caller
    that retries and waits never waits for ever; for the same reason a driver retries on a
    decision and never every frame. Rules out `Pending` during a retry, a generation that moves
    when a load is accepted, and a driver that requests again on every move.
  - *"No lookup sees a change the generation does not show, nor the reverse" is one
    linearisation point: a store changes an answer and moves its generation in a single step
    that every reader sees whole or not at all.* SILO at milestone 1 reads every lookup and the
    generation under its one lock, so nothing changes now. A milestone 3 backend that takes
    lookups off that lock keeps its published state as one immutable snapshot behind an atomic
    swap, or behind a seqlock, with the generation a field of the snapshot; loads that end
    build the next snapshot under a writer's lock and swap it in. Per-asset locks beside a
    separate counter cannot meet the rule in either order: with the counter moved first, a
    reader can see the new generation over the old answer and then wait for a move that never
    comes; with the answer changed first, a reader can see a new answer under the generation it
    read before. The caller's protocol alone (read the generation, look up, look again when it
    moves) needs less: a counter moved both before and after each change would serve it, and
    would still change an answer between two equal reads of the generation, against
    `generation`'s own promise and the comparison the suite makes. `docs/verification.md` has
    the milestone 3 row. Rules out per-asset locks with a separate generation counter, and a
    generation kept outside the state it counts.
  - *The conformance suite states the contract and the reference store is one store that passes
    it: six checks are added, 21 in all, the reference store is brought to them, and what stays
    the store's own is named in the trait.* Pinned for every store: a cook that renames an
    asset changes no answer by itself; a retry that fails again moves the generation; an exact
    request of a published version changes nothing, also when the index names it; the end of a
    load of the named version answers `newest` whoever asked; `AssetId::NONE` names no asset, a
    request for it does nothing and a lookup of it is `Failed` with `NotFound`; and a load
    reports its first failing dependency in ascending ID order before anything of its own, a
    cycle by the same rule, in every order of requests. The first is checked whatever the
    generation does, because a store that reloads by itself may have moved it by the time the
    suite looks: each answer of an asset somebody asked the newest version of is the one from
    before the cook or the newly named version, never `Pending` in between, and exactly the one
    from before while the generation stands still; an asset nobody asked the newest version of
    is compared outright, since no store loads anything of it at a cook. Compared only under an
    unmoved generation, as the check first was, it passed a store that forgot a failure at a
    cook and moved its generation (review r2, N1). `crates/asset-api/tests/conformance.rs` runs
    the suite against seven stores that each break one of these rules: each fails exactly one
    of the 21 checks, on that check's own message, and each of the six checks fails at least
    one of them. Two break the first rule, one whose generation stands still at the cook, as
    the reference store's did, and one whose generation moves; one reports its highest failing
    dependency where the rule is the lowest. Left to the store, and said so in the trait:
    whether and when it reloads once the index names another version (the reference never; SILO
    at a mount), whether it goes on to an asset's other dependencies once one has failed (the
    reference stops; SILO asks for all when it accepts the load), the order of loads under a
    priority, and the failures only IO can cause. The reference store's walk over dependencies
    became a loop: recursing per link, it overflowed a 2 MiB stack at ten thousand links
    (review M6). Rules out a reference store that is the contract by itself, a divergence
    between two stores that neither the suite nor the trait names, and a check that binds a
    store only while its generation stands still.
  - *The store owns its loads: `Store::new(executor, io, loaders)`, one
    `WorkerClass::Background` task per load under `AllocTag::Asset`, registered under the
    store's lock and spawned outside it, no budget and no order among loads at milestone 1,
    `Store::settled` as the one wait, cancellation by dropping the last handle.*
    `crates/io/README.md` already has SILO spawn a task per load, and `task` has no join. A
    load's future can be dropped inside `Executor::spawn`, on the calling thread, when the
    executor has shut down, and the guard that records it as `Cancelled` takes the lock: a
    spawn under the lock would deadlock on it (review M1). `LoadPriority` is recorded and
    orders nothing until milestone 3's budgets exist. A wait is needed by tools, tests and a
    start that must not step before its content is in; a frame loop needs none. Load tasks hold
    no handle, so the last handle dropped cancels them, and every accepted load ends,
    `Cancelled` after a shutdown, so the wait always resolves. Rules out a driver future `app`
    polls, a blocking wait, a per-request handle before residency, a shutdown method, and a
    spawn under the store's lock.
  - *A load waits for every dependency to end before it reports, and reports the first of: no
    pack holds it (`NotFound`); its first failed dependency in ascending ID order (that
    dependency's kind); no loader for its kind (`Unsupported`, with nothing read); the read's
    failure; `ErasedLoader::load`'s. Loads that wait for each other in a cycle are decided
    together, once every member's read and loader and every dependency outside the cycle have
    ended.* A failure is journaled, so for an index that does not change while the load is in
    flight its kind depends on neither the order of the requests nor which task finished first.
    Each member of a cycle fails for its first failed dependency, the other members counting as
    failed: with that dependency's kind if it is outside the cycle, with the kind decided for
    it if it is a member, and with `InvalidData` where following first failed dependencies
    comes back round. Decided member by member, as each load's own waits ended, a member's kind
    depended on whether its neighbour had already failed (review M2). A mount that resolves
    while a load is in flight is the exception, because it changes what the load waits for:
    where a dependency's named version fails and a pack that renames the dependency to a good
    version is being mounted, the dependant is recorded failed and then asked for again by the
    mount's transitive rule if the dependency's load ends first, and waits for the new version
    and is published with no failure recorded if the mount resolves first. Both orders end with
    the dependant published; one of them records, and so journals, a failure (review r2, N2).
    Every walk over dependencies (accepting a load, finding a cycle, a mount's transitive rule,
    `resolve`) is a loop over a work list, since a dependency chain is as long as a cook makes
    it. Rules out first-to-finish reporting, a cycle member decided alone, a recursion per
    dependency, and a claim of order-independence across a mount.
  - *A load yields before its loader's call and cannot yield inside it.* Section 5.1's 0.5 ms
    slice holds for the decode (`io`, D130) and not for `ErasedLoader::load`, which hashes the
    content and decodes it in one synchronous call by `asset-api`'s design (D99). The store's
    own kind is the first to exceed it: a region baseline of 100,000 rows takes 7.3 ms for the
    one call (review M7). Nothing loads a baseline through the store before milestone 3, where
    it is decided. Rules out a second hash pass in the store and an asynchronous loader trait
    before that decision.
  - *The region baseline is an asset kind of this crate, content-addressed:
    `RegionBaseline::name(content_hash)` is its declared name, `RegionBaseline::id` the ID of
    that name; it declares no dependencies; `RegionBaseline::lookup(catalog, content_hash)`
    reads it.* A save's records, a relevance message and `app`'s `Cooked::baseline` name a
    baseline by `Baseline::content_hash`, which is not an `AssetVersion`; deriving the name
    from the hash makes "the baseline with this hash" the newest version of one ID in every
    store, with no second index and no trait amendment. The name is in the one namespace of
    asset names, so the cooker's collision check covers it with the name `name` returns. The
    kind lives here because `persist`'s one backend edge is to this crate (`crate-tiers.toml`)
    and because the asset must hand out the `Arc<Baseline>` a `RegionBundle` takes, which
    `AssetHandle` does not expose. It declares no dependencies so that a save's load and an
    unload's diff read a baseline without its region's assets. Which baseline a region has now
    is the cooked region layout's, at milestone 3. Rules out a name-addressed baseline per
    region, the region's asset set as the baseline's dependencies, `impl Asset for Baseline` in
    `bundle`, and a name the cooker rebuilds.
  - *SILO logs at target `silo`: one span per mount and one per load, the load's created by the
    request that accepted it, as a root span, with publication an event inside it.* Section 19
    gives a codenamed crate its codename (the brief said `asset`; the architecture wins). A
    request is a non-blocking call that does no work of its own: a span per request would be a
    span per call that does nothing, and a load span parented to its requester would hold a
    frame's span open for the length of a load. Rules out target `asset`, a span per request,
    and a load span that is a child of its requester.
  - *Milestone 1 wires nothing into `app`: `Cooked` stays (D131), and a binary may bridge its
    three calls over a store loaded before the first step.* The bridge is three lookups
    (`crates/asset/tests/sketch.rs`), possible because `Store::settled` exists. Rules out an
    `app` dependency on `lactose-asset` before milestone 3.
- Driven by: milestone 1, the `asset` facade brief and its design reviews r1 and r2
  (2026-11-14).
- Replaced: D99's wording of `Readiness::Failed`, of `AssetCatalog::newest`, of the rule for an
  asset's current version and of `generation`; the reference store's reading of the index at
  each `newest`, its single move for a repeated request of an unnamed asset, its exact request
  that made a published version current, its `Pending` for the empty ID and its recursive walk.
- Addendum (lane asset-impl, 2026-11-14; fix rounds 1 to 3): implemented. What the
  implementation settled:
  - One lock holds the store's whole state, and nothing runs under it but the store's own map
    work. Every change is one critical section (a step). It collects its effects (trace records,
    wakers, values it lets go of, task handles, spawns) and carries them out after the release
    in that order. Wakers are cloned, replaced and dropped outside the lock, and every span and
    event (`silo.load`, `silo.publish`, failures, `silo.search`) is emitted after it. Every
    lookup and the generation are read under the lock, which is the linearisation point. A
    subscriber must not call the store; another thread may observe a change before the
    subscriber is told of it.
  - A load owns its task. `Store`, `Mount` and `Settled` share one handle. Its last drop marks
    the store closed under the lock and drops every load's task after the release, so a queued
    load is never polled again. A load task holds only a weak handle. It checks under the lock
    that the store is open at its first poll, before it submits its read, and again after its
    yield, before the loader call; the publishing step also reads `closed`. A guard passed into
    the task future as an argument (not a local, so a future dropped before its first poll still
    drops it) records the load as `Cancelled` when the executor drops the task. So every
    accepted load ends. After the last handle's drop returns, no load task polled for the first
    time submits a read, no load that has not passed its check calls its loader, and nothing is
    published. A loader call already past its check may still run, and its result is dropped.
    The drop never blocks while the caller keeps an `Executor` handle of its own. The window
    between a run's spawn and its hand-off to the closed store is closed by the first check
    alone, which no test isolates.
  - Settling: each accepted load takes a sequence number. A wait's mark is the next number at
    its first poll, and the wait resolves when no load below the mark is still in flight. A load
    that rule 2 renews keeps its number.
  - Failure causes: `Absent` (no pack held it); `Version` (the loader refused intact bytes, or
    there is no loader for the kind, which ends inside the accepting call with no read);
    `Source` (the read failed, or `InvalidData` whose bytes do not hash to the claimed version,
    i.e. damage); `Dependency(id)`. Rule 3 re-asks dependants recorded as failed for a
    dependency the mount asked for, transitively. A mount seeds rule 3 with every followed asset
    it renamed to a version that is loading.
  - Rule 2 re-reads only `Source` failures. For a load still in flight whose own steps failed
    for their source, when a mount since its acceptance put the version in another pack:
    - if the new entry's header (kind and dependency list) equals the old one, the load reads
      again from that pack as the same load: it keeps its sequence number and its waits, and
      records no failure;
    - if the header differs (damage that only the version's hash caught), the load ends failed
      and is renewed in the same step, whatever asked for it (an exact request as much as a
      followed asset's named version). The renewal is a load of the newer entry at the ended
      load's priority, with the trace cause "renew"; it keeps the ended load's sequence number,
      so `Settled` still waits, and it is accepted before what waited for the version looks
      again. Between the two, the failure is the version's answer (the generation moves) and
      dependants stay `Pending`. The old header's dependencies stay followed, which changes no
      answer.
    - The store therefore ends where a store new to the process over the same mounts ends
      (`Unsupported` for a kind with no loader, `Ready` when the new dependency list resolves).
  - Cycles: a load blocked on dependencies is examined only once no load it reaches is still
    running. The search's memo ("behind") records its target, the target's sequence number and
    the mount count, and holds only while that same load's own steps run and no mount has
    renamed since. Holders are not requeued when the target ends: the target is evaluated then,
    and its own search reaches any cycle through it; requeueing would make head-first chains
    quadratic. The named version of an asset is indexed (one map entry per mounted asset,
    updated at each mount), so a walk step reads it in log time. Strongly connected components
    are found by an iterative Tarjan, so 100,000-link chains need no deep stack. Only sink
    components are decided. Each member fails for its lowest failed dependency, other members
    counting as failed, with that dependency's kind, or `InvalidData` where the
    lowest-dependency path comes back round. The searches of a 2,000-link chain ending link by
    link visit at most 8 loads per link (about 3.5 tail first, 4.6 head first), counted by the
    TRACE event `silo.search`, whose visits count is a diagnostic, not a contract.
  - Pack decoding runs under `AllocTag::Asset` and read buffers under `AllocTag::Io`. The
    trailer is checked in this order: magic, version, reserved word, then the index length
    against the file and against `MAX_READ_BYTES`. The index is checked hash first, and its
    count against the remaining bytes before anything is reserved.
  - io's pool keeps under `AllocTag::Io` what its thread allocates for itself, its
    swept-directory set (one entry per directory replaced into), until the pool stops. The drop
    test compares against that baseline, not zero.
  - The three 100,000-link tests need a 240 s bound under load, under nextest's 300 s kill.
  - A held test loader keeps its background worker, since a loader's call is not sliced. A test
    that needs another load's steps to run while a call is held names its worker count.
- Addendum (lane asset-mount-flake, 2026-11-15; review rounds 1 and 2):
  `a_failed_and_a_dropped_mount_leave_their_place_empty_and_change_nothing` failed on CI (run
  43618087733, first attempt, ubuntu-latest) at its assertion that a mount polled once is
  `Pending`. An `io` request is submitted at its future's first poll, which then looks for the
  result, and a mount's first poll makes its open and both reads that way in turn: a poller
  descheduled between submit and look at each of the three finds each done, and the mount
  resolves at that poll. A 5 ms sleep inserted there failed that test and
  `a_mount_polled_once_and_dropped_mounts_nothing`, as they were, on every run. Both now run the
  store on a one-thread pool held before it starts (`Env::held_store`, a `HeldStore` no pattern
  can split), so the first poll is `Pending` on any schedule, and the first checks the
  generation at the drop, before the release; `crates/asset/README.md` states the rule.
  `a_mount_dropped_after_one_poll_mounts_its_pack_only_if_that_poll_resolved_it`, on a pool left
  to run, checks the dropped mount only after a later mount has resolved on the pool's one
  thread. `dropping_the_last_handle_cancels_every_load_and_never_blocks` settles to at most its
  `AllocTag::Io` baseline, since on macOS a mutex's first lock on the pool thread can leave a
  block in that baseline. `lactose-io`'s
  `an_encoded_read_whose_stored_bytes_arrived_before_the_stop_still_decodes` keeps its
  first-poll `Pending`: even with its stored bytes in, a 4 MiB decode would have to end within
  one 0.5 ms slice, about 7.8 GiB/s, six times the best measured.
- Addendum (lane ricotta, 2026-11-16; review rounds 1 to 3): the cooked pack set of a fresh
  process is a naming rule (D147): the regular files directly in a directory whose names end in
  `.pack`, mounted in byte order of their names, listed by `lactose_asset::pack_set` and its
  future `PackSet`, the two items the rule adds to the surface. A fresh process mounts every
  member or does not run. The store's contract is unchanged.

## 8. Physics and animation

**D58. One physics world per server process, determinism and parallel together, pinned exactly** (§16, §2 Physics)
- Why: Rapier since v0.35 combines its determinism feature with its parallel solver (re-checked
  per `docs/verification.md`). Per-area worlds with merge and split lose contact manifolds,
  warm-start, sleep state and joints on every merge, raise spurious contact events, couple
  unrelated players and thrash without hysteresis. Rapier shipped five breaking releases in
  2026, including snapshot format breaks, so any version bump is a protocol and replay break.
- Driven by: R2-8, superseding R1-7's serial-per-world recommendation.
- Replaced: revision 2's one serial physics world per active area; revision 1's engine-driven
  island solving.

**D59. Simulation scalar is a `math` newtype, 64-bit by default, decided in milestone 1** (§2 World coordinates, §8.2, §16)
- Why: R2-8 asked for the precision to be decided by a test at maximum extent, arguing that f32
  gives about 0.5 mm at ±6 km while f64 costs about twice the solver arithmetic and memory on
  NEON. 64-bit stays the default because half a millimetre at the map edge is within Rapier's
  tolerance but marginal, so the safer default is kept until the test decides (recorded in
  revision 3.1). A type alias exposed every platform-library transcendental, so `Scalar` is a
  newtype; switching precision is a Rapier crate switch, not a one-line change; and the 64-bit
  cost that matters is the client's rollback re-simulation on NEON, which sets ring depth, so
  the milestone 1 test measures that loop (R3-10).
- Driven by: R2-8, R3-10.
- Replaced: revision 2's fixed 64-bit positions and 64-bit Rapier build; revision 1's f32 math;
  revision 3.1's type alias (R3-10).
- Addendum (D146, the scalar decision, 16 November 2026): decided. 64-bit stays: on upstream 32-bit
  Rapier the walk scene at x = 6 km differs from the same scene at the origin by 157.75 mm,
  against the rule's one millimetre, and the 32-bit branch is not built.

**D60. `physics-rapier` is inside the boundary** (§8.1, §16)
- Why: R1-7 required it together with sharing Rapier's `libm`; no further reason is recorded.
- Driven by: R1-7.
- Replaced: revision 1, whose physics section put Rapier inside the boundary but whose
  boundary list named only "`physics-api` consumers".

**D61. Animation logic and a sim skeleton inside the boundary** (§17)
- Why: climbing, hit frames, root motion and spreading fire are simulation (R1-13). Melee hit
  volumes, hand and foot placement, IK grabs, weapon sockets and ragdolls need bone transforms
  inside the boundary; otherwise combat feels detached from the animation, or someone reads
  render-side poses and breaks determinism (R2-25).
- Driven by: R1-13, R2-25.
- Replaced: revision 1's animation blending and particles outside the boundary; revision 2's
  animation logic inside without bones.

**D82. The physics step is the one sanctioned blocking wait** (§16, §5.1, §9.7)
- Why: "frame-critical workers park" was not a mechanism and contradicted the rule that workers
  never block. A physics stage job calls into the solver's rayon pool, sized to the
  performance-core count minus the workers reserved for render recording and non-physics
  systems; its threads get QoS and floating-point state through the `thread_class` helper; the
  stage is a barrier only for systems that depend on physics; bodies in `Frozen` regions are
  fixed colliders; milestone 1 measures the stall the step imposes on render recording (R3-6).
- Driven by: R3-6; R2-8 earlier (D58).
- Replaced: revision 3.1's parking of frame-critical workers during the physics phase.

## 9. Workflow, tiers and milestones

**D62. One dependency rule, in `crate-tiers.toml`** (§3)
- Why: CLAUDE.md, the principles and the layout stated three different rules and forbade edges
  the design needs (`asset` to `io`, `persist` to `io`, `ui` to `renderer` and `render-graph`,
  `debug-ui` to `platform`).
- Driven by: R1-2, R2-20.
- Replaced: revision 1's "dependency direction is strictly downward"; revision 2's rule stated
  differently in three places.

**D63. ID and handle types live in `core`, which may `unsafe impl` generic plain-data types** (§4, §21)
- Why: `PersistentId` sat in backend `persist` although `sim` needs it; a generic `Handle<T>`
  needs a manual `unsafe impl` because bytemuck derives reject generic structs, and only `core`
  may contain unsafe code. Since revision 3.2 there is no separate `PersistentId`: `core` holds
  `StableKey` with `NetId` and `PredictionKey` (D5, D7), and the `thread_class` helper (D84).
- Driven by: R2-20.
- Replaced: revision 2's `PersistentId` in `persist` and `Handle<T>` in `asset-api`.

**D64. `dyn` resources wired by `app`** (§4)
- Why: the tier rule forces physics, asset and network access through `dyn`, contradicting the
  claim that the RHI is the only place for boxed trait objects.
- Driven by: R2-20.
- Replaced: revision 2's "the RHI is the one place where a boxed trait object per subsystem is
  the right design".

**D65. No `task-api`, no `ecs` interface split** (§4)
- Why: spawning is generic and queries monomorphise, so neither can sit behind a trait object.
- Driven by: R1-17.
- Replaced: revision 1's `task-api` crate.

**D66. Vertical slices, three tracks, a week-one facade and a milestone 1 netcode spike** (§20, §22)
- Why: interface-first with one crate per task deadlocks on backend-driven crates (R1-17).
  Netcode was validated last although it shapes every milestone 1 structure; `persist` and `sim`
  depended on crates scheduled later; independent render work was serialised; `ecs` blocked the
  other agents (R2-10). Revision 3.2 moves `asset-api`, `bundle`, `reflect`, the tagged
  allocator and the facade into milestone 0 because the three tracks shared dependencies no
  milestone listed, adds pass conditions to the milestone proofs because most had none,
  schedules the native Metal spike and fixes the `task` agent's inputs before assignment
  (R3-18). The netcode spike runs over a throwaway transport with fifty claimed dynamic bodies
  (R3-17).
- Driven by: R1-17, R2-10, R3-17, R3-18.
- Replaced: revision 1's interface-first rule for every subsystem with one crate per task;
  revision 2's single-track milestones with `persist` in milestone 1, `asset-api` in 3, `input`
  in 5 and netcode only in 4; revision 3.1's measurements without thresholds (R3-18).

**D67. Milestone 0 proves makespan over critical-path length** (§22)
- Why: milestone 0 should prove critical-path latency (R1-20), which Goal 1 sets as the target.
  "Within 10% of its theoretical bound" named no bound, DAG or machine, and CI noise alone
  exceeds 10%; spawn time is off the critical path while wake and steal latency are on it
  (R2-23).
- Driven by: R1-20, R2-23.
- Replaced: revision 1's "task system saturates cores"; revision 2's "within 10%" and "task
  spawn under 100 ns".

**D68. A prescribed dev profile, split game crates, a measured 30-second loop** (§18)
- Why: the 30-second budget is credible only with opt-level 1 game crates, line-tables-only
  debug info and a fast linker per platform; Windows exceeds it without `lld-link`. Registration
  machinery is a known compile-time sink if it grows deep; the review recommended generated
  functions over life-before-main without giving a separate reason for that choice. `game-ai` is
  the fourth game crate: R2-29 asked for at least four, and AI behaviour is the largest
  independently compilable slice of gameplay and is inside the boundary (recorded in
  revision 3.1).
- Driven by: R2-29.
- Replaced: revision 2's "build time is measured in milestone 1 and mitigated before it exceeds
  thirty seconds".

**D69. State-preserving restart rather than dylib reload** (§18)
- Why: it reuses machinery the engine needs anyway and avoids the ABI hazards of dynamic
  library reloading in Rust (revision 1 §14).
- Driven by: no finding.

**D70. An error policy and tested device-lost recovery** (§3, §19)
- Why: "panic aborts" with no policy meant agent code would `unwrap` IO, asset, network and GPU
  errors; a client-only asset failure is a determinism input; with no CPU mirror, device loss
  had no recovery path.
- Driven by: R2-26; R1-21 for a panic policy.
- Replaced: revision 2, which had no error policy.

**D71. `tools/cook` may contain unsafe code** (§21)
- Why: FFI to Slang and compression libraries.
- Driven by: R2-20.

**D83. An `app` library, three thin binaries and a server denylist** (§2 Binaries, §4, §12.5, `crate-tiers.toml`)
- Why: one `app` crate linked every client backend into the Linux server, and VFX ownership was
  ambiguous. `app` is a library and `app-client`, `app-server` and `app-headless` are thin
  binaries; CI denies the server binary rendering, presentation, platform, audio and UI crates;
  passes from `ui`, `terrain` and `debug-ui` reach the graph through the renderer's
  `RenderFeature` pass-provider trait, registered by the client binary; GPU VFX simulation lives
  in the renderer (R3-16).
- Driven by: R3-16.
- Replaced: revision 3.1's single `app` crate.
- Addendum (D153, lane server-closure, 2026-11-18): the denylist binds `lactose-app`'s closure
  from milestone 2 (the milestone 2 plan, decision 5.11). `cargo xtask tiers` holds the crates
  that every `[assembly]` crate (today `lactose-app`) reaches through normal and build
  dependencies, at any depth, to `[server_denylist]` whether or not `lactose-app-server`
  exists, as the server's own check would hold them through the assembly once it exists. A
  render-side edge of `app` fails when it is added rather than when the server arrives at
  milestone 4, and renaming `app`'s package does not empty the check while the tier file lists
  it. A dev-dependency is not held. This holds build edges as well as the normal ones D153's
  bullet first named, since the server's check follows build edges through `app`. The server
  binary's own closure is checked as before once it exists, and an assembly crate's chain
  that the server's finding already shows after its first step is not reported twice.
  `crate-tiers.toml`'s comment on `[server_denylist]` and its header line on assembly crates
  state the rule.

**D84. The unsafe list names crates, not globs; a `thread_class` helper in `core`** (§21, §5.1)
- Why: the `rhi-*` glob exempted the interface crate `rhi-api`, and thread setup needs FFI in
  crates not on the list. `rhi-api` and `rhi-null` are not exempt, `platform` is added for
  present-thread QoS and window handles, and `audio` and `physics-rapier` use the safe
  `core::thread_class` helper instead of their own `unsafe` (R3-28).
- Driven by: R3-28.
- Replaced: revision 3.1's `rhi-*` glob.

**D85. A revision marker in `CLAUDE.md`, checked against HEAD** (`CLAUDE.md`)
- Why: a stale copy of `CLAUDE.md` reached a review session through the harness (R3-27).
- Driven by: R3-27.

**D86. Console assumptions kept out of milestone 0 interfaces; a tagged allocator from milestone 0** (§4, §22; verification §3)
- Why: interfaces written in milestone 0 would otherwise hard-code desktop assumptions (R3-30).
- Driven by: R3-30.

**D87. Proc-macro crates and an `xtask` leaf crate in the tier file** (§4, `crate-tiers.toml`)
- Why: the tier check fails any crate missing from the file, and the `#[component]` and
  `#[system]` macros need crates of their own. `lactose-reflect-macros` and `lactose-ecs-macros`
  are foundation crates outside the boundary, since they compile for the host. `lactose-xtask`
  is the leaf crate that carries the tier check, the boundary lint and feature-tree checks and
  the SOUR mode runner, so CI logic is Rust that runs the same on every platform.
- Driven by: milestone 0 foundation.

**D88. Allocator tagging: a fixed tag per subsystem, one trailing tag byte, a thread-local current tag** (§22.1, `lactose-core::alloc`)
- Why: budgets need live bytes per subsystem, and a free can happen on any thread under any
  scope. Each allocation stores its tag in one byte after the block, found again from the
  layout the caller passes back, so frees are charged back correctly without a side table
  and page-aligned buffers waste nothing (a header before the block would cost a full
  alignment; foundation review, finding 10). The
  current tag is a const-initialised thread-local set by `TagScope` and carried across threads
  by the executor. It is the one thread-local inside the boundary; no simulation result can
  observe it, and §8.2 names it as the one exception. Counters belong to the allocator instance, so tests need no global state.
- Driven by: the "allocator tagging scheme" item of §22.1, due in milestone 0.

**D89. `EntityRef` is the plain-data form of an optional `StableKey`; `EntityId` has no ordering** (§7, `lactose-core::id`)
- Why: components must be padding-free plain data, and a Rust enum with payloads of different
  sizes is not. `StableKey` stays the ergonomic enum; `EntityRef` encodes `Option<StableKey>`
  in four `u32` words with a canonical-encoding check on load and receive, and all-zero as the
  empty reference. `EntityId` implements neither `Ord` nor `PartialOrd`, so it cannot become an
  ordering rule by accident. This removes the dependence on `bytemuck_derive` support for
  data-carrying enums for references. The check rejects placeholders, which mean something
  only inside the command buffer that issued them.
- Driven by: milestone 0 foundation; verification §2 (`bytemuck_derive` claim).

**D90. The `task` surface: `'static` graph nodes, an explicit job context, typed thread lanes** (§5.1, `crates/task/README.md`)
- Why: three choices keep the executor's public API free of `unsafe` obligations for callers.
  Graph nodes are `Arc<dyn GraphNode>` and own or share their data, so dropping a `GraphRun`
  future can never leave jobs borrowing freed memory; `ecs` carries the declared-access
  argument that makes its nodes sound. Fork-join is reached through a `JobContext` passed to
  each job, not a free function over thread-local state, and `scope` takes `&mut self`, so
  "inside a job only" and "never nested" are compile errors rather than debug assertions. A
  lane is typed over state that never leaves its thread, so the main thread's window and the
  present thread's surface need not be `Send`. The foundation review tightened four points:
  `Scope` is neither `Send` nor `Sync`, so a child cannot fork into its parent's scope from
  another worker; a run takes its `Graph` by value and hands it back, so two runs can never
  share counters; `JobContext::slot` gives reductions lock-free per-slot partial storage and is
  documented as never a semantic key; and `block_in_place` with a reserved-worker count is the
  §16 physics wait, with dedicated threads created through `Executor::platform`.
- Driven by: milestone 0 foundation; §20 requires these signatures before the task is assigned.

**D91. Thread-locals are banned through `std::thread::LocalKey`** (§8.3, boundary `clippy.toml`)
- Why: on the pinned toolchain a local `#[expect(clippy::disallowed_macros)]` does not reach
  `thread_local!`, so the one sanctioned exception (D88) could only have been made crate-wide.
  Banning the type the macro declares gives the same coverage with an exception scoped to one
  function.
- Driven by: milestone 0 foundation.
- Replaced: the `disallowed-macros` entry of revision 3.2.

**D92. The milestone 0 makespan threshold is measured against the scheduling lower bound** (§22, `crates/task/README.md`)
- Why: revision 3.2 divided makespan by critical-path length. On the wide-shallow shape that
  ratio is large for any scheduler, an ideal one included: a thousand independent jobs on
  eight workers take at least total work divided by eight, many times the longest single
  job. The denominator is now the larger of the duration-weighted critical path and total
  work divided by worker count, which no scheduler can beat, so 1.0 is ideal on every shape
  and the 1.25 and 1.5 thresholds mean the same thing on all three.
- Driven by: foundation review, finding 6.
- Replaced: revision 3.2's critical-path-only denominator.

**D93. An assembly tier, game-to-game edges and test-support crates** (§3, §4, `crate-tiers.toml`)
- Why: `lactose-app` assembles a runtime from backend crates, which the backend rule forbade a
  backend crate to do; it is now the one `[assembly]` crate, may depend on foundation, backend
  and game crates, and may be named only by leaf crates. Game crates may depend on each other
  (`game-sim` reads `game-content`), and backend crates may not depend on game crates.
  `[test_support]` (today `lactose-rhi-null`) lists crates any crate may dev-depend on; all
  other dev-dependencies obey the normal rules. `[exceptions]` lifts backend-to-backend edges
  only. A path dependency must be a workspace member.
- Driven by: xtask lane review, findings 8 and 11.
- Replaced: `lactose-app` in `[backend]`; "game crates may depend on foundation crates only".

**D94. Proc-macro crates carry the boundary lint file** (§8.3, `tools/xtask/ci-policy.toml`)
- Why: `lactose-reflect-macros` and `lactose-ecs-macros` are outside the boundary because they
  compile for the host, but the code they write is compiled inside boundary crates. They carry
  a byte-identical copy of `crates/core/clippy.toml`, and `cargo xtask boundary` checks the
  copies and that the reference file still bans a required minimum.
- Driven by: xtask lane review, findings 13 and 19.

**D95. The boundary dependency allowlist lives in `crate-tiers.toml` and covers the whole closure** (§3, §8.2)
- Why: §3 makes `crate-tiers.toml` the only statement of which crate may depend on which, and
  cargo-deny cannot express an allowlist per depending crate. Every third-party crate a
  boundary crate compiles through normal and build edges, at any depth and through any
  workspace crate, must be allowlisted there; `cargo xtask boundary` enforces it, and
  `deny.toml` keeps the workspace-wide rules (sources, licences, advisories, duplicate versions).
- Driven by: xtask lane review, findings 14 and 15.
- Replaced: revision 3.2's cargo-deny allowlist.

**D96. The SOUR run configuration is a versioned environment schema, and each run records the configuration it applied** (§8.3, `tools/xtask`)
- Why: layout and chaos are runtime options, so the runner passes one configuration per test
  process in `LACTOSE_SOUR_*` variables. A malformed environment is an error, never a fallback
  to production, and each test records the configuration its world and executor builders
  report, which the runner checks against what it launched, so a mode cannot pass without
  running. Chaos runs always write their execution log; the runner keeps the logs of runs
  that disagreed.
- Driven by: milestone 0 xtask lane and its review, findings 5 to 7.

**D97. Components are laid out by the author and checked by the compiler; arrays are `PlainArray`; the attribute writes `CheckedBitPattern` itself** (§6, §21, `lactose-reflect`)
- Why: a proc macro cannot evaluate alignment and hidden padding fields break struct literals,
  so `#[component]` emits per-field `offset_of!` assertions and `Padding<N>` has zero as its
  only value. bytemuck 1.25.2 treats `[T; N]` as plain data only for `T: Pod`, so
  `lactose-core::PlainArray` carries the `unsafe impl`s. `bytemuck_derive` 1.12.1 does not
  forward its crate path to the nested `AnyBitPattern` derive, so its struct derive compiles
  only where `bytemuck` is a direct dependency; the attribute writes the impl instead. Because
  an attribute below ours, or a raw-identifier spelling such as `r#repr`, can change the type
  after the macro read it, the expansion asserts size, alignment, every field offset, the
  exact field list and the exact field types against the final type, and enums get the
  equivalent checks. `Reflect` stays a safe trait: `Schema<T>` takes size, alignment and
  validity from `T`, so `validate` is a proof for `T::SCHEMA` and registry lookups and nothing
  else is. Field types carry a stable type tag and structs a retired-ID list, so a schema dump
  diff can reject field-ID reuse. Data-carrying enums are supported by the pinned bytemuck
  but not reflected: nothing in milestones 0 or 1 needs them.
- Driven by: milestone 0 reflect lane and its two adversarial reviews; verification §2.
- Replaced: revision 3.2's field reordering and inserted padding; bare `[T; N]` fields.

**D98. Asset versions are content hashes; dependencies are by ID** (§14, `lactose-asset-api`)
- Why: a cooker-assigned counter needs a ledger and can publish different bytes under one
  version after a clean cook or on a second machine, which a server and client would not
  detect. A hash of the cooked header and bytes cannot, and needs no order because "newest" is
  a fact about the store's index. Dependencies name an `AssetId`, never a version, so a
  published version means the same thing whichever dependency version is loaded.
- Driven by: asset-api lane review, finding 3.

**D99. The asset store is two traits, and boundary code reads simulation kinds through a pinned table** (§4, §8.2, §14)
- Why: "newest" and "resolve" depend on load timing, so they live on a catalogue trait that
  boundary worlds never receive; exact-version access is the only store a boundary world
  holds, which makes the rule structural instead of a lint. `resolve` returns the dependency
  closure so a pinned table holds everything a region can reach, and a publication generation
  counter avoids re-resolving every region every tick. Loaded assets are `Arc`-backed handles,
  because a shared `dyn` store cannot lend borrows from a table it publishes into; boundary
  reads borrow from a region's `PinnedTable` and touch no atomic. Loaders run outside the
  boundary, so kinds the simulation reads are marked and their loaders constrained.
- Driven by: milestone 0 asset-api lane and its review, findings 5, 6 and 11.
- Addendum (lane xtask-policy, 2026-11-15; review rounds 1 to 3): the obligation is checked, by
  name. Outside the boundary, shipped code may neither declare a kind (`impl SimulationAsset`)
  nor implement `Loader` for one: a `type Asset` naming a kind a boundary crate declares (by
  last path segment, of the self type for a qualified path), naming a type parameter of the impl
  (`<L as Loader>::Asset` included), or not written in the impl's body is a
  `cargo xtask boundary` finding, unless compiled only for tests or a dev-only feature. A token
  scan: a kind or trait under another name (`use ... as`, a type alias, a projection such as
  `<Self as Decodes>::Kind`), or a loader a macro writes, is not seen (verification row
  "Enforcing that the loader of a simulation-read asset kind", review round 1 F3 and F4, round 2
  R1 and R2).

**D100. `typed_plain_data!` in `lactose-core`** (§21)
- Why: bytemuck cannot derive `Pod` for a struct with a non-`Pod` marker parameter, and
  `asset-api` forbids `unsafe`. The macro writes the struct and the impls together and accepts
  no attribute, so no caller can change the representation and the unsafe text stays in core.
  A core type alias was rejected: the orphan rule would stop `asset-api` implementing the
  `reflect` field traits for its own reference type.
- Driven by: milestone 0 asset-api lane.

**D101. Bundle documents are canonical in bytes and in meaning, self-describing, and end in their own xxh64** (§9.3, §15.2, §15.4, `lactose-bundle`)
- Why: one trailing hash is integrity check, baseline content hash and overlay digest.
  Allowing several record sets for one region state would make the digest depend on the code
  path that produced it, so each state has exactly one. Carrying field layouts lets an old
  save be decoded by field ID without the binary keeping every historical layout. Rebase
  drops every record that is no longer valid against the patched baseline and returns them,
  since the literal "drops only `SetField`" left records naming entities that no longer exist.
- Driven by: asset-api lane review, findings 1, 2 and 4.
- Replaced: revision 3.2's "drops only `SetField` records whose target no longer exists".

**D102. Cooked identity hashes authored GUIDs only** (§7, `lactose-bundle`)
- Why: hashing a name-derived scene key would orphan every save when a scene file is renamed.
- Driven by: asset-api lane review, finding 9.

**D103. Stable `u8` codes for `ErrorKind`** (§19, `lactose-core`)
- Why: an asset failure that affects simulation is a journaled, tick-stamped event, which
  needs an encoding that does not change when the enum gains a kind.
- Driven by: asset-api lane review, finding 8.

**D104. `math` min, max and clamp: numeric order refined by -0 < +0, NaN absorbing** (§8.2, `lactose-math`)
- Why: §5.2 uses `math` min and max as order-independent reductions, which needs them
  commutative and associative on every input. A bare compare-and-select returns a different
  operand depending on which side the NaN is on. The rule is IEEE 754-2019 minimum and
  maximum; `clamp(x, lo, hi)` is `x.max(lo).min(hi)` and never panics.
- Driven by: milestone 0 math lane.

**D105. Canonical bits collapse every NaN and keep negative zero; `sqrt` and fused multiply-add use the hardware instruction; `libm` is pinned exactly** (§8.2, `lactose-math`)
- Why: negative zero is observable through arithmetic, so collapsing it would let two different
  states hash equal. `sqrt` and `mul_add` are correctly rounded, so only the route matters:
  under the x86-64-v3 pin they compile to one instruction, whereas `libm::fma` on x86-64
  selects through CPU detection at run time. `Scalar::mul_add` is `inline(never)`, because an
  inlined copy is compiled with the caller's target features and a caller built without the
  pin (a doctest, for one) would call the platform `fma`; the float `mul_add` methods are on
  the boundary ban list for the same reason. `libm` is pinned to one exact version with only
  its `arch` feature: its releases change transcendental algorithms, so a bump is a
  determinism change that regenerates the golden table.
- Driven by: milestone 0 math lane and its review, findings 1 and 7; verification §2.

**D106. Float reductions use an exact superaccumulator, and reducers are sealed** (§5.2, `lactose-math::ExactSum`)
- Why: a fixed-point `i128` must quantise inputs and saturate, and saturation is not
  associative. A 2240-bit integer in units of the smallest subnormal holds every finite sum
  exactly and rounds once, so the result is the correctly rounded true sum for any order and
  grouping, at 288 bytes per partial per scalar lane. `Reducer` is sealed and `Min`/`Max`
  accept only `Scalar` and primitive integers, because a reducer carries a determinism
  contract (a tie-breaking `Ord` would make the result depend on order) that a game crate
  must not be able to implement wrongly.
- Driven by: milestone 0 math lane and its review, finding 4.

**D107. Executor futures resolve to `Result`, and resolution means quiescent** (§5.1, `lactose-task`)
- Why: a future that never resolves after shutdown hangs its waiter, so `GraphRun`, `Task` and
  `Sleep` resolve to `Cancelled`. `lactose-ecs` frees or reuses world state when a run
  resolves, so a run that resolved while one of its units was still executing would race it:
  a run counts its executing jobs, a job registers and reads the closing flag in one atomic
  step, and the run resolves only at zero. A unit already past its shutdown check may still
  start; it finishes before the resolution. A job cannot wait for its own run.
- Driven by: milestone 0 task lane, first review (hang after shutdown) and second review,
  finding 2.
- Addendum (lane `writers-flake`, 2026-11-25): *a graph run that resolves with the graph holds
  no reference to it.* CI run 45554176534 at ae02509, a doc-only push, failed
  `lactose-renderer`'s `writers::rows_written_from_several_jobs_are_each_read_once`: after the
  run resolved and the test dropped the graph, `Arc::into_inner` found the sink still held by
  the graph's node. A run's entries hold an `Arc` of the run's state, and with it every node;
  the job that left the run last resolved it from inside `run_range`, and its entry was dropped
  only after `run_range` returned, so a caller woken at once could take the graph back, drop it
  and look before that worker dropped the node. A job that left earlier had the same window, up
  to its own drop. The run's state now keeps what its future waits on, the ordinal, the
  quiescence word and the completion slot, in an `Arc` of its own (`RunControl`): a job leaves
  through that reference and drops its entry's reference to the state first
  (`Quiesce::leave`), so every job's reference to the graph is gone before the last job leaves,
  and every such drop happens before the resolution by `Quiesce::exit`'s order, as the jobs'
  writes do. Shutdown's sweep holds a weak reference to the control, not to the graph. The job
  that releases the roots on the caller's thread borrows the caller's graph and takes no
  reference. A resolution waits for nothing it did not wait for before. The promise is for `Ok`
  alone: after `Cancelled`, work that shutdown left queued may hold the graph's nodes until it
  is dropped. Three tests hold it, each failing a mutant of its own. `tests/graph.rs`'s
  `a_run_that_resolves_holds_no_reference_to_the_graph` polls the run with a waker that holds
  the resolving worker inside its wake until the test has dropped the graph and looked; it
  failed 5 of 5 at ae02509 and 20 of 20 with the entry's reference dropped after the
  resolution (M1). The exhaustive loom model
  `a_run_resolves_only_when_its_jobs_have_dropped_the_graph` has two jobs hold the graph
  through a value whose drop also makes a `Relaxed` store, and the main thread, woken by the
  job that finds the run quiet, reads every such store `Relaxed` before it reads the count:
  loom's `Arc::strong_count` synchronizes with the drops it counts, so the count alone shows
  the order of `leave`'s two steps and not that the drops happen before the resolution. It
  fails a `leave` that unregisters before it drops (M2, which the native test passes, since
  the last job still drops first) and an `exit` lowered to `Release` (M4) or `Relaxed` (M5),
  each run beside it as a `weakened_` variant; the older quiescence model passes M4 and M5.
  On the `Cancelled` path shutdown's `Quiesce::close` may be the resolver, and the jobs'
  writes happen before the resolution by its order: the loom model
  `a_cancelled_run_resolves_after_its_jobs_writes`, bounded at five preemptions, has two jobs
  that may enter make a `Relaxed` write each while the main thread closes, and whoever finds
  the run quiet must see every write of a job that entered; it fails a `close` lowered to
  `Release` (M7) or `Relaxed` (M6), as `weakened_` variants and applied to `close` itself.
  `executor::sweep_tests` holds the sweep, through a pause point compiled only into the
  crate's own tests, after it upgrades a run whose last finalize is past its shutdown check,
  while the run resolves with the graph and the test drops it; it failed 20 of 20 with the
  sweep's map back at `Weak` of the run's state (M3) and passed 200 of 200. On the M1 beside
  eight CPU-bound loops, the renderer test at ae02509 failed 3 of 6,000 nextest stress runs at
  load averages 14 to 59, each with the CI's message, and 20 of 20 with a 2 ms sleep between
  `run_range`'s return and the entry's drop, the node then dropped on a `whisk-frame-` worker
  after the test looked; with the fix it passed 3,000 of 3,000 at load 44 to 53, and 50 of 50
  with the same sleep.

**D108. Scope-open routing replaces the deque watermark** (§5.1, `lactose-task`)
- Why: a watermark cannot stop work pushed to an opener's deque after the scope opened (a
  released dependent, a woken task) from sitting above it, where the opener would run it or
  strand it while parked. Entries carry their scope's tag and anything that is not a child of
  the open scope goes to the frame injector. A parked opener gives up its run permit, so it
  does not consume a `block_in_place` reservation; an opener with children on its deque
  announces itself before parking and a freed permit unparks it.
- Driven by: milestone 0 task lane, first review (scope-wait deadlock, reservation consumed by
  a parked opener) and second review, finding 1.
- Addendum (lane task-flake2, 2026-10-11): `a_parked_opener_does_not_use_up_the_reservation`
  failed on Windows CI (run 38126882535) with a correct pool. It asserted that a child finished
  inside a 100 ms wall-clock window during `block_in_place(1)`, which a descheduled physics
  thread (the thieves finish every child first) or a descheduled permit holder misses; the old
  test with the physics thread held 600 ms fails with the CI message. The rewritten
  `block_in_place` tests synchronise on events: a unit or child begun before the block holds
  its worker until the block is in place; in the reservation and all-openers tests the block
  begins only once every other worker is held mid-range or inside one of its children; and a
  block that reserves workers lasts until the work it is owed has run, bounded at 60 s. The
  parked-opener test runs both orders: the opener parks before the block, or parks inside it
  after the thieves gave way, where the permit it gives up under the closed gate must reach an
  idle worker. The all-openers test begins the block with both openers held inside one of their
  own children and checks that at most one child admitted under the closed gate runs at once.
  The reservation test skips each worker's first unit after the block began, the one it may
  have been admitted to before, so `peak <= reserved` and nothing running with nothing reserved
  hold on any schedule; it relies on roots released in node order into the FIFO injector. Each
  of the three rewritten tests fails under a mutation of the code it covers: a parked opener
  keeping its permit; a permit freed under the closed gate waking no idle worker, or the opener
  releasing without telling anyone; a graph worker or an opener never giving way mid-range; a
  gate that ignores the reservation.
- Addendum (lane task-gate-wake, 2026-10-18): review round 2's two gaps are closed. A new test
  holds a thief at the closed gate beside the opener's single-fork children and then needs
  every worker at once: it fails when opening the gate wakes nobody (M10). Every graph run in
  `block_in_place.rs` is bounded, so a gate that keeps its reservation (M12) fails the
  recovery, gate and reservation tests with a message instead of hanging them. Most other tests
  that wait on a wake-up, a timer or shutdown are bounded the same way
  (`tests/common::must_finish`); the plain `block_on`s that remain end at nextest's
  slow-timeout, 5 x 60 s (`.config/nextest.toml`), which every nextest run and SOUR now use.
  The push and steal-split wakes (`WorkerLocal::push`, `split_stolen`) had no test because no
  work is lost without them, only parallelism; the wake-up tests in `graph.rs` and `scope.rs`
  release work with every worker asleep and need all of them at once, and fail without either
  wake (M11, M11b, M11c), and with a message when an injector submission wakes nobody (M13).
  The end-of-block flag the counting tests read is ordered by SeqCst fences: a worker admitted
  by `Gate::over_limit`'s relaxed read of the reopened gate could otherwise read it stale and
  count a unit as running during the block (seen under Miri on the pre-fence text; the fences
  rest on the SeqCst fence rule). Of the mutations tried only M9 (a freed permit not unparking
  openers) survives; the openers' own re-check covers it.

**D109. Wake policy: park after 50 µs, keep one, wake one per extra entry** (§5.1, `lactose-task`)
- Why: measured on an M1. A longer spin or an extended rescan before parking bought no wake
  latency and cost idle CPU; a releasing worker that keeps one entry and wakes nobody for it
  saves a wake-up per fan-out. A 3 ms lingering spinner reached a P99 of 14.7 µs but burned
  99% of a core and was not adopted. Wake latency at tick start is bounded below by the
  operating system's park and unpark (verification, section 4).
- Driven by: milestone 0 task lane benchmarks.

**D110. The sleep protocol uses `fence(SeqCst)`** (§5.1, `lactose-task::sleep`)
- Why: the protocol is a store-then-load on both sides (announce then re-check; push then read
  sleepers), which needs a total order. loom 0.7.2 models `SeqCst` loads and stores as
  `AcqRel`, so a version written with `SeqCst` accesses could not be checked; with explicit
  fences loom explores the orderings that matter and the models fail when a fence is removed.
- Driven by: milestone 0 task lane; verification section 2, loom limits.

**D111. Worker counts: classes above the slowest are frame-critical, capped by usable hardware threads** (§5.1, `lactose-task::Platform`)
- Why: a three-class CPU has no single "performance" class, and a process confined by affinity
  or a container must not start a worker per physical core. `Platform::hardware_threads`
  carries the limit (default `None`: take the topology as given), so the builder never
  overrides a console platform's fixed topology. One thread is left for the platform thread.
- Driven by: milestone 0 task lane, first review (Windows topology) and second review,
  finding 6.

**D112. Shutdown joins unless called on one of the executor's own workers; the execution log is read, not taken** (§5.1, `lactose-task::Executor`)
- Why: a worker cannot join itself, so there shutdown does everything else and the workers
  exit on their own; D107 makes resolution, not the join, the point of quiescence. A worker of
  a different executor joins normally. `execution_log` replaced `take_execution_log` because
  SOUR writes the log of every chaos run (D96) and a failing test must still be able to read
  it afterwards.
- Driven by: milestone 0 task lane, second review, finding 7.

**D113. Two wake-latency criteria: tick start under 20 µs, push from an idle pool under 35 µs** (§22, `lactose-task`)
- Why: the wake-latency spike (`docs/results/spike-wake-apple-m1-2026-10-06.md`) showed that
  on an idle M1 every wake primitive, QoS class and real-time policy lands at P99 24 to 29 µs,
  because the cost is the cores leaving deep idle, not the scheduler; only a thread waking
  every 150 µs or less removes it, at 1.3 to 1.9% of a core and an unmeasured power cost. A
  known deadline is different: the timer keeper can step its timed park and spin the last
  50 µs, so the latency that decides tick timing can meet 20 µs. The push criterion is set
  at what the operating system gives, and no warm sleeper or heartbeat is adopted; a
  pre-warm in the lead-up to a tick deadline may return as a builder option once power can
  be measured. macOS lengthens every timed wait by a leeway proportional to the timeout, so a
  single `park_timeout` to a deadline is never acceptable in the keeper.
- Driven by: milestone 0 wake-latency spike; owner decision 2026-10-10.

**D114. The ECS facade: what section 6.1 left open** (§6, §6.1, `lactose-ecs`)
- Why: the facade is written before its implementation so every dependent crate builds
  against the final surface; each choice below is one the section's prose or example did not
  settle, and each is in `crates/ecs/README.md` as a contract.
  - *Events are emitted through a typed `EventWriter<E>` parameter, not `cmd.event(..)`.*
    The schedule must know every emitter of `E` to order every `Events<E>` reader after them,
    or a reader's view would depend on scheduling; a method call on `Commands` is invisible
    to the `#[system]` macro, and an attribute listing the emitted types would be a second
    declaration that can disagree with the body. The 6.1 example changes accordingly.
  - *Predicted keys come from `ClaimedBy` and `World::set_input_tick`.* A spawn commanded
    from an entity the player has claimed gets `Predicted(player, input tick, ordinal)` with
    the ordinal counted among that player's spawns in the tick's command order, and the
    spawned entity inherits the claim, so a bomb's shrapnel is predicted as the bomb was. The
    same rule on the server and the client gives the same key without a message; the input
    tick is the one fact the netcode supplies, at the input sync point. `ClaimedBy` doubles as
    the prediction world's filter, since a claimed entity is exactly a predicted one.
  - *A placeholder is an RNG key.* `ctx.rng(bomb)` in the example keys a draw by an entity
    whose origin key is assigned only at apply; the draw is keyed by the invoking entity's
    origin key and the placeholder's spawn index instead, which both machines agree on.
  - *Stages are declared on the builder; sets are statics with `after` lists; exclusive
    systems run at the sync point that begins their stage; a system without a component
    parameter runs once per tick* (refined by the review: once per region if it has a
    `Ctx`). The sync-point count is then fixed per schedule as section 5.2 requires, and a
    shared registration function serves every world kind because `add` skips a system whose
    worlds exclude the builder's kind.
  - *`World::spawn` takes the key; only `Commands::spawn` assigns one.* Replication and
    prediction insert entities under the server's key; a hidden policy in the direct method
    would be a second key source.
  - *Regions, the snapshot and bulk row copy are the ECS's; the world hash and the overlay
    diff are `sim`'s and `persist`'s.* Kernels must skip rows in `Replicated` and `Frozen`
    regions and the prediction filter is a storage property, so region mode lives with
    storage; what needs the registry and the baseline (hashing with per-type hashers, diffing
    into records) stays where section 8.1 put it, over `World::columns_erased` and
    `World::export_region`.
  - *Service resources are `Res<dyn Trait>` through `World::insert_service`,* unreflected
    and outside hashing, saving and snapshots, so an `-api` crate's trait object needs no
    registry entry.
  - *Change consumers hold a `ChangeMark` or `LogCursor` carrying the world's epoch; a stale
    one yields `None`.* A restore or load must force a full pass (§6), and a value the
    consumer cannot mistake for progress is the way to force it.
  - *`Schedule::run_tick` is an `async fn` taking `&mut World` and `&Executor`.* The timer
    root is a task on a worker, where `block_on` is a debug assertion; the implementation
    lends the world to the run's graph nodes on the strength of the `GraphRun` resolution
    guarantee (`crates/ecs/SAFETY.md`). Superseded by the review: the world is taken by
    value (below).
  - *Bundles are tuples only.* A blanket `impl Bundle for T: Component` is rejected by
    coherence beside tuple impls, because `Component` is a foreign trait.
  - *`StableKeyOf` dereferences to `StableKey`;* `*key` where a plain key is needed. The
    macro makes every parameter binding mutable so the example's `vel.y -= ..` and
    `cmd.spawn(..)` compile as written.
  - *`RegionRes<T>` is read-only in kernels.* The kernels of one region run on many workers;
    region resources are written through `World::update_region_resource` at a sync point or by
    a reduction's finalize through a world resource.
- What the design review changed (9 blocking, 16 serious, 9 minor findings; `aa3f05d` was
  the facade before it): `run_tick` takes the world by value and hands it back, because a
  dropped or forgotten future would otherwise leave jobs writing through a dead borrow, and
  `run_pass` runs a schedule between ticks for extract and the gather; a `Job` parameter
  gives once-per-tick, exclusive and finalize code the executor's job context, so parallel
  exclusive passes and the physics step's `block_in_place` can be written without `unsafe`
  outside `ecs`; a system with no component parameter but a `Ctx` runs once per `Simulated`
  region, which gives it a region, a seed and a spawn target; `ResMut` and `Job` are
  rejected in anything that runs more than once per tick, two parameters on one component
  are rejected, and so is `Mut` on a world-maintained or reference-bearing component; the
  tick is settable and never rebased, stamps are; a predicted origin key is persisted as
  `PredictedOrigin` so it survives a save and a region overlay; the predicted-key rule gained
  the input-tick-slot rule, the clearing of input ticks at the sync point and the
  `prediction`-worlds condition, and `World::spawn` gives a `Predicted` key its origin
  component; channels resolve placeholders through `CommandChannel::remap`; `Changed<T>` is
  exact through a (tick, position) stamp and allowed on tracked columns only, since a
  chunk-tick fallback made it layout-dependent; the alias table and the delivered
  presentation-event keys survive `restore`, the present-event key gained a sequence, and
  the snapshot covers every column and resource; `Query::for_each` and `referrers` are in
  key order so exclusive code that spawns per match is layout-independent; marks and cursors
  are ordered and `is_current` tests a mark; a region load no longer starts an epoch;
  `load_region` takes baseline and overlay together so a reloaded region does not collide
  with a cooked entity that moved out of it; exports carry the seed and region resources;
  `ColumnMut::write` passes the keys and records a row set; `SystemDescriptor::new` is
  `unsafe`, since the schedule's soundness rests on the table it takes. Deferred as additive
  attribute flags: the overload ladder's decimation (§9.7) and `ordered` or per-region
  reductions (§5.2).
- What the second review round changed (0 blocking, 7 serious, 10 minor; `a0b2ac4` was the
  facade between the rounds): the descriptor carries the finalize function's access table
  separately, since a flat table could not tell a finalize's `ResMut` from the kernel's; the
  predicted ordinal is a hash of the spawning invocation (source origin key, system key,
  spawn index) rather than a position in the command order, because one spawn the client
  cannot reproduce shifted every later key of the player, and only systems that run in both
  the server and the prediction world produce predicted keys; the boundary lint file bans
  `JobContext::slot` and `ChildContext::slot`, since `Job` would otherwise hand game code
  the worker index; the alias rule is two data parameters on one component or `Without`
  beside any, so `Changed<T>` beside `&T` is allowed; a restore puts change stamps back
  verbatim and a correction written without recording leaves them alone, so a re-simulated
  tick's `Changed` filters see what the first run saw; stored references hold origin keys
  and exports write them as stored, so a reference to a predicted entity round-trips and
  the hash is unchanged by a load; a region's seed and persistent resources travel beside
  the overlay, since `Overlay` cannot carry them, and `load_region` loads into a region the
  caller created; `Schedule::prepare` runs the world-dependent checks by reference, as
  `run_tick` cannot hand the world back on an error; a closing sync point applies the last
  stage's buffers so a snapshot point never has a pending buffer; a `ChangeMark` is a point
  in the stamp order so a direct write after it is newer than it; `World::query` and
  `columns_mut` refuse the components `get_mut` refuses; `set_rollback_horizon` tells the
  world what it may prune; events order as commands do; `worlds` omitted means
  `[server, prediction]`; `QueryItems` is sealed; the `unsafe` block of the expansion is
  spanned at the call site and the finalize's hidden fetches are `unsafe fn`; section 21
  names the expansion.
- Driven by: milestone 0, the ECS facade and its two design-review rounds (2026-10-10).

**D115. The boundary check resolves features as a workspace build does** (§8.3, `tools/xtask`)
- Why: `cargo xtask boundary` computed each boundary crate's third-party closure from a
  `cargo metadata --all-features` graph. With `lactose-ecs` depending on `lactose-task` that
  resolution selected `lactose-task/loom`, a feature only the loom CI job enables, and
  reported 28 crates (`loom`, `tracing-subscriber`, `cc`, ...) that no boundary build
  compiles; `valuable` had already been allowlisted as the same artefact. The metadata is now
  resolved without `--all-features`: the union of what every member asks of its dependencies,
  which is what the shipped binaries compile once they exist and what `cargo xtask features`
  compares. The declared-edge checks (tiers, direct allowlists) read manifests and are
  unaffected. `crossbeam-deque`, `crossbeam-epoch` and `crossbeam-utils` are the real
  additions to the closure and are allowlisted with their review.
- Driven by: milestone 0, the ECS facade.

**D116. Keep the first timer-woken task only when the injector is empty** (§5.1, `lactose-task`)
- Why: measured on the M1 at 60 Hz, the keeper that fires a tick deadline already resumed
  the timer root in 4,947 of 5,000 deadlines; the cost lay on its own path. It unparked a
  sleeper that found the task gone (P50 3.6 µs, P99 12.9 µs), and it split the due timers
  into a new map, allocating on every tick (P50 2.9 µs, P99 21 µs). A worker that fires
  timers on its way to its next job now keeps the first frame-critical task they wake on its
  own deque and wakes nobody for it, as D109 keeps a released node, and due timers are taken
  out one at a time. It keeps only while the frame-critical injector is empty: the review of
  the first version showed that otherwise a worker woken for a queued task spends that
  task's wake-up on the timer's task (P99 2 ms for the queued task), and a task whose timer
  is due whenever its poll returns is kept on every pass and starves the queue, which on a
  one-worker topology (D111) is the whole frame pool. A worker already announced as about
  to sleep keeps nothing, because nothing orders its push before its permit check; a loom
  variant that does keep deadlocks. In interleaved A/B runs tick start went from P50 about
  12 µs and P99 41 to 44 µs to P50 3 to 5 µs and P99 23 to 30 µs, and process CPU at 60 Hz
  from 0.0147 to 0.0103 s/s. The 20 µs criterion is not yet shown on this machine, which
  alternates between a state where the fixed keeper measures P99 under 6 µs and one where
  it measures 22 to 25 µs (`docs/verification.md`).
- Addendum (lane task-small, 2026-10-11): the wake order is stated and the order of the tasks is
  not. A worker that fires timers wakes the ones due when it looks in deadline order, ties in
  registration order; workers that fire at the same time interleave theirs (the review measured
  56 to 150 global inversions per 4,000 wake-ups on four firing workers, none within one). A woken
  task is scheduled by the rule above, and a `Sleep` first polled after its deadline resolves at
  that poll. `sleep_until_resolves_at_its_deadline` asserted that three tasks on two workers
  finished in deadline order and failed under load on macOS CI (run 38081901338): a task polled
  late resolves in poll order, and a late worker that finds two timers due keeps one task and
  queues the other for a sleeper that can run it first. The test keeps its other assertions;
  `due_timers_wake_in_deadline_order` (one firing worker held past every deadline) and
  `a_later_timer_does_not_hold_an_earlier_one_back` (the keeper re-arms for a new earliest
  deadline) prove the contract without depending on scheduling, and each fails under the
  mutation of the code it covers.
- Addendum (lane `gate-task`, 2026-11-25): *a kept task taken over the limit goes back to the
  queue.* A worker that took its run permit before a `block_in_place` closed the gate polled
  any task it then took, a kept one included, though it put a job and the rest of a range
  back. It now puts the task back at the back of its pool's queue, unpolled and waking nobody,
  and gives its permit up at its next check of the gate. The keep is unchanged; only a kept
  task's poll waits for a permit within the limit, on whichever worker holds one, which is
  where its locality is lost and where nothing was owed it: the worker that kept it is on its
  way to the gate, and it was kept only because the queue was empty, so nothing queued is
  passed. Held by `pool::tests::a_task_kept_from_its_timer_at_a_closed_gate_goes_back_to_the_queue`.
- Driven by: the D113 tick-start criterion; the keeper fix round and its review.

**D117. The naive ECS implementation: what the facade left to it** (§6, `lactose-ecs`)
- Why: the implementation lane met the facade's contract and had to settle what it did not
  say; three review rounds (1 blocking, 3 serious, 8 minor; then 2 blocking, 5 serious, 5
  minor, two of them regressions of the first fix round; then a verification round) shaped
  the answers. Each is a contract a consumer may rely on.
  - *Run model.* A run is one graph node; the world moves in and out through an uncontended
    mutex. `Job` needs a `JobContext`, which only a graph job provides.
  - *Storage is safe code.* `Ctx` holds no `&World`; values that may hold placeholders stay
    typed until apply. The crate's `unsafe` is `SystemDescriptor::new` and the hidden
    finalize plumbing.
  - *Claim timing.* Whether a spawn's source has `ClaimedBy` is read when its kernel runs.
  - *Ordinal bytes.* The predicted ordinal hashes the source key (tag byte, then words), the
    system key (u64) and the spawn index (u32), little-endian, xxh64 seed 0.
  - *References and binds.* Direct `spawn` and `insert` keep references to entities not yet
    live; only command apply empties them. `bind` rewrites stored references from the Net
    key to the origin key, in rows and in region resources, and refuses a Net key that names
    a live entity. A restore does the same rewrite for binds made after its snapshot, except
    for a Net entity the restore revives, which keeps its references and which
    `lactose-predict` despawns again. A predicted entity a restore removes is recorded as
    despawned at the snapshot tick, so the rollback horizon prunes its alias.
  - *NetIds and unloads.* `allocate_net_id` skips ids already in use; `unload_region` keeps
    aliases.
  - *Transient writers: `writes = [T, ..]`.* A transient column's declared writers are
    `Mut` on it or a `writes` declaration, which also declares writes through `Commands` or
    `&mut World` for conflicts (against readers and `Mut`, not against another declaration).
    On an exclusive system the writes land at its sync point and satisfy readers ordered
    after it in that stage; on any other system they land at the next sync point and satisfy
    readers from the next stage on. A declaration is trusted, never checked; an exclusive
    system declares nothing implicitly. The first fix round had counted every exclusive
    system as a writer of every column, which let any input system defeat the check.
  - *Transient presence.* It travels with exports: `ExportedRow::transient` for components,
    `RegionRows::transient_resources` for region resources; `persist` encodes presence and
    ignores values; `load_region` stores a transient component zeroed and the loader
    re-inserts transient resources with `insert_region_resource_zeroed`; the input sync
    point zeroes transient columns and transient region resources.
  - *Region resource writes.* Only through `update_region_resource`, which runs a closure on
    a copy, validates and canonicalises the result and keeps the old value on `InvalidData`;
    no `&mut` to stored bytes is handed out, so stored bytes are always a valid value.
    `region_resource_mut` of the facade is removed.
  - *Stamps across the wrap.* Stamps are compared relative to the current tick, valid
    because every 2^30 ticks (tick 0 included) older stamps are clamped to 2^30 ticks old,
    so every stored stamp is less than 2^31 ticks old; a pass's first window in an epoch
    opens 2^31 ticks back; `set_tick` moves stamps onto the new clock by their age; a new
    chunk's column ticks are its first row's, and no zero sentinel is stored (the sentinel
    the first fix round kept won the relative comparison above tick 2^31).
  - *Presentation events.* A batch orders ticks by their age at the take; a pass numbers its
    emissions from 2^31; a cancelled key re-emitted before it is taken is neither cancelled
    nor delivered again.
  - *Schedules.* A `Schedule` serves one world, tied by its first successful `prepare`; a
    set belongs to one stage; a resource removed mid-run skips the systems that name it,
    logged; `Changed` in `World::query` means after this point one tick back; a finalize
    asserts at compile time that its system exists and is a reduction.
- Driven by: milestone 0, the ECS implementation lane and its reviews (2026-10-10).
- Addendum (D142, lane binds-design, 2026-11-15): the counter moves past a runtime `NetId` given
  by a spawn, a load or a bind; `load_region` refuses a baseline that carries
  `ecs::predicted_origin`; `World::insert_resource` does not build for a type that holds an
  `EntityRef`. Implemented by the lane `binds-impl`.

**D118. The `sim` facade: what sections 4, 6, 8.2, 8.3, 9.1, 9.7, 11, 14 and 15 left open** (§4,
§5.2, §6, §6.1, §8.2, §8.3, §9.1, §9.7, §10, §11, §14, §15.3, §16, `lactose-sim`, `lactose-ecs`)
- Why: the facade is written before its implementation so `app`, `predict`, `net`, `persist`,
  `physics-api`, `anim`, `input` and the game crates build against the final surface; each
  choice below is one the sections did not settle, and each is a contract in
  `crates/sim/README.md`.
  - *The timer root lives in `app`; `sim` provides clockless runs.* Section 11 gives the root
    tick deadlines, catch-up and pacing, and `task` gives it `TickPacer`; a boundary crate may
    read no clock. `Simulation::step` runs one tick from one frame, trims the structural log to
    a retention (a ring of one log cursor per step, trimmed to the oldest; a consumer further
    behind does a full pass) and, on the server, drains the presentation events;
    `Simulation::run_passes` runs a frame's passes (extract, then the gather) once per frame,
    paused or not, on the server and on both client worlds, so edits between ticks are still
    extracted and replicated, the prediction world's local player is extracted every frame, and
    a gather covers every tick since the last frame; re-simulation calls `step` alone, so
    extract never runs against a discarded tick. Every run takes the simulation by value and
    hands it back, as `Schedule::run_tick` does with the world; a run that fails before anything
    ran (the kind check, `prepare`, which `run_passes` performs for both passes first) hands it
    back inside `RunError`, never the frame. Rules out a `sim`-owned loop with injected clocks,
    and passes inside the step.
  - *One `TickInput` per tick is the unit of everything that enters the boundary*: the time
    scale, asset failures, directed unloads, region bundles (each with its first asset table),
    asset tables, directed mode changes, sessions and players' inputs, applied in that order.
    Every keyed field is a map, so a frame cannot hold two entries for one key and assembly
    order decides nothing. The journal is the sequence of frames and `predict`'s ring stores one
    per tick. Rules out any between-tick call that changes simulation state (`world_mut` is
    unjournaled: tests only, and `app`'s `RegionPolicy`).
  - *Sessions are server inputs.* `TickInput::sessions` carries `Join { region }` and `Leave`
    per player; a `SessionApplier` the game or `app` implements spawns the player's entity, or
    re-claims the one the game keeps for the player across saves (found by a persistent
    component of the game's), adding `ClaimedBy` and `StreamingAnchor`, or despawns it,
    resolving it from world state and never from a side table. A `Join` whose region is not
    loaded is held as an anchor position until the region loads, counting from its own frame's
    bundle check, so the join itself brings its region in; a `Join` for a region the atlas lacks
    is refused and reported; a `Leave` cancels a held join. A save carries no session state, so
    on a load every player joins again; a journal records the joined players, held joins and
    requested regions at its checkpoint. Clients learn of players through staged state. Rules
    out a player table in `sim` and unjournaled `ClaimedBy`/anchor writes.
  - *Players' inputs are bytes plus a typed hook.* `PlayerSample::sample` is the input
    component's plain-data bytes, journaled verbatim; `InputApplier` (beside the component in
    `lactose-input`) decodes and writes them after `sim` has called `World::set_input_tick` with
    the slot being filled. Chosen because the ECS has no erased row write and `sim` must not
    define the input component.
  - *Staged network state and the proxy update are one hook*, `StagedState`, filled by `net`
    (client) or `predict` (prediction world); the server's default does nothing. In the
    prediction world `predict` also writes `StreamingAnchor` on the local player's entity so the
    appliers' lookup resolves; under `Directed` it has no policy effect.
  - *The three hooks are `dyn` service resources taken as `ResMut<dyn Trait>` by exclusive
    systems*, because input ticks and transient columns are cleared inside `run_tick` at the
    sync point, so nothing applied between ticks survives. The sync point's systems are private
    and `sets::INPUT` is the only thing a consumer orders itself after; the lifecycle is held
    under a type no system can name.
  - *Setup functions insert what systems name.* `SimulationBuilder::setup` runs after `sim`'s
    own inserts and before any registration function and the prepares, one per crate, so `build`
    can prepare every schedule and a missing resource is a build error. World resources are
    configuration or session state and must be `derived`: `build` refuses any other policy among
    the resource types the `TypeTable` knows, since world resources are neither hashed nor
    saved; simulation state that is hashed or saved is a component or a region resource, and
    world-global persistent state is a resource of a pinned region. The 6.1 example's `Gravity`
    and `TotalMass` are therefore `derived`. The physics backend's solver pool, which section 16
    sizes by the worker count, is built by `app` outside the boundary and handed to the backend
    through a setup function.
  - *Time scale enters through the frame.* `TickInput::time_scale` is `app`'s decision on the
    server, mirrored into the `derived, replicated` `TimeScale` resource by the sync point so it
    is journaled and replicated; the pacer's scale is `app`'s own copy (on a client, `net`'s
    latest value) and no game system reads the resource, so a paused world can be unpaused. A
    pause is entered by one tick whose frame carries `PAUSED` and then the pacer, and left by
    the pacer first and the next frame. Rules out `Res<TimeScale>` in game code and an
    unjournaled `world_mut` write.
  - *Four fixed stages*: `Input` (the sync point: `sim`'s six exclusive systems first,
    consumers' exclusive systems after `sets::INPUT`), `Simulation`, `Physics` (the
    once-per-tick step with `Job`, writing back through `Commands`), `Post`; the same count in
    every world kind. Sets are declared per stage through `Registration::stage(..).sets(..)`, so
    `game-sim` adds sets without owning the stage list. Two crates that both add exclusive
    systems to one pass, or after `sets::INPUT`, do not name each other: `app` orders their sets
    with `Registration::order`, through the new `ScheduleBuilder::order` of `lactose-ecs`, an
    edge between two sets added by the assembler, which must agree with the stage order.
  - *Two passes, one fixed stage each*: `Extract` then `Gather`, filled through
    `Registration::pass(..)`, skipped when no system of the kind was added; the save copy is a
    third, internal pass run on demand by `save_point`, one child per region over
    `World::export_region`, server only (single-player runs a `Server` world in-process).
  - *Region control is `Anchored` on the server and `Directed` elsewhere.* Anchored: the regions
    of rows with `StreamingAnchor` and of held joins are the positions; `RegionAtlas` gives
    cells; Chebyshev distance; three radii in `RegionPolicy`, `release >= streaming >
    activation` enforced at build and clamped at run time: within activation → `Simulated` once
    loaded with a table, within streaming → requested and kept `Frozen`, outside release →
    unloaded and a pending request cancelled (`RegionRequest::Cancel`); the gap between
    streaming and release is the hysteresis. Pinned regions are always wanted and never
    released, so world-global persistent state has a home that is simulated whenever the server
    runs. A bundle for a region neither pinned, nor requested, nor within the release radius is
    refused. The policy runs last at the sync point so it sees the sessions' spawns. Directed:
    the frame says what unloads, loads and which mode; the client's, the prediction world's and
    the test's mode. No table waits for a region (a bundle brings its first), so nothing about
    regions lives outside the world and the frames; the lifecycle's remaining state is
    server-only session state that the server never rolls back, section 10's list is unchanged,
    and the journal records it at its checkpoint. Rules out a player-positions input and an
    unjournaled region load.
  - *Unload and save are one path*: both produce `RegionExport { region, rows: RegionRows }` on
    the server (every row is bound at apply, so the export cannot fail); off the server an
    unload does not export. `persist` diffs the export into the overlay, which is also what the
    server sends on relevance. A refused bundle changes nothing: resources, transient keys and
    the overlay are validated before `create_region`.
  - *The hash is two-level and additive*: field hash (xxh64 seeded by field ID over the field's
    stream, possibly empty, for every top-level ID'd field), row hash (seeded by component key
    over the key bytes and the field hashes; a type with no ID'd field hashes its key alone, so
    presence counts), column sum by wrapping addition (no sort), region hash over seed, mode,
    asset table, columns ascending by key and resources ascending by key; `Simulation::hash`
    over the tick and the regions. The digest is keyed by row with its field hashes and
    reproduces the region hash exactly, so a mismatch is explained field by field, a marker
    component included.
  - *The typed entry point survives the erased registry through `TypeTable`*: one
    `register::<T>()` per type does `Registry::register` and, for persistent and transient
    types, monomorphises `T::visit` under the hashing visitor; raw floats are refused at
    registration by layout kind and the scalar is trusted by its `Field::NAME` tag at
    registration and by `TypeId` in the visitor. A game crate writes three functions:
    `register_types`, `setup`, `register_systems`.
  - *Time*: `TickDelta` is `1 / 60` through `lactose_math`, derived, never changed;
    `CurrentTick` is a derived resource mirroring `World::tick`, rewritten every tick and read
    through `get`; a write is a bug the type cannot prevent, bounded to one tick.
  - *SOUR*: `harness::layout_mode(ChunkCapacity, seed)` is the layout-mode policy (permute and
    split from the seed; the chunk order by capacity, reversed for seven rows and the 16 KiB
    slab and shuffled otherwise, so the matrix covers both orders under the runner's fixed
    seeds; `Bytes` other than 16 KiB is `Unsupported` rather than silently the slab); chaos mode
    is every `ChaosConfig` flag plus `record`, built by the test's glue; `run_recorded` records
    `(tick, hash)` after every step; test crates include the protocol module by `#[path]` and
    dev-depend on `lactose-task` until the protocol module moves, after which one test-support
    crate outside the boundary, `lactose-harness`, holds the glue; `[harness]` lists `lactose-sim`
    until `lactose-app-headless` exists.
  - *`lactose-ecs` re-exports `Executor`*, which reaches every boundary crate; the boundary lint
    file bans what a boundary crate must not do with it (`frame_worker_count`, `slot_count`,
    `spawn`, `run_graph`, `platform`, `sleep_until`, `execution_log`), so what a boundary crate
    can do with it is run a schedule, block on a future, and build or shut down an executor;
    `ecs` opts out at its one `run_graph` call.
- What the two design reviews changed (round 1: 2 blocking, 11 serious, 13 minor; round 2: 0
  blocking, 3 serious, 8 minor; `edc7eec` was the facade before them and `6845b2f` between
  them): setup functions; sessions as inputs with a held join as an anchor position and the
  policy last; maps for every keyed frame field; a bundle's first table and no pending tables;
  no export off the server; the release radius and `Cancel`; the row-keyed digest; world
  resources must be `derived`; time scale through the frame; `run_passes` apart from `step`;
  `RunError` with the simulation; log retention; a journal that can rebuild a region and, with
  its checkpoint, the session state a save does not carry; the executor bans; private systems
  and lifecycle; one stage per pass, with `ScheduleBuilder::order` and `Registration::order` so
  the assembler orders two crates' sets; pinned regions as the home of world-global persistent
  state; a frame's joins counted in its bundle check and a join outside the atlas reported;
  unloads before loads; the chunk order by capacity; the server's presentation drain in `step`.
- Implementation (the lane and its fix rounds; one review round found 2 serious and 5 minor, the
  next found two minor items, a test gap and a precondition, applied before the merge):
  - A `Leave` cancels a held `Join` without reaching the applier, and a newer `Join` replaces a
    held one.
  - An edge between two sets of a pass absent from the kind is ignored; an edge before
    `sets::INPUT` is a `Cycle`.
  - An unload that cannot export keeps the region.
  - `Release` follows every server unload under either control, except a region the same frame
    loads again.
  - The world hash checks coverage through the world's registry.
  - `Executor::chaos_config` reports the chaos seed and is banned in the boundary lint file.
  - The policy's cost follows the rings: `RegionAtlas::within` walks the cells within the radius
    when that is fewer than the atlas's regions, and the loaded set is read once per sync point
    (the first implementation was O(anchors × atlas), caught by the review).
  - The input component is `transient` with an exclusive writer, never `derived`, since a stale
    sample would drive the simulation from unsaved, unhashed state (the facade's README had
    allowed `derived`; the review's mid-run journal replay diverged on it).
  - `run_passes` prepares `Gather` again after `Extract` and hands the simulation back on
    failure; an export failure in `save_point` also hands it back.
  - `RegionLifecycle::restore_session_state` is how a replay driver restores the held joins and
    requested regions a journal records.
  - The streaming radius is clamped to at least one.
  - A prediction world's asset failures are `predict`'s to take, and `predict` strips them from
    re-simulated frames.
- Driven by: milestone 1, the `sim` facade brief, its two design reviews and the
  implementation's reviews (2026-10-10).
- Addendum (lane sour-evidence, 2026-11-14; review round 1):
  `harness::layout_mode_of(&LayoutConfig) -> Result<(ChunkCapacity, u64)>` inverts
  `layout_mode`: `(Production, 0)` for the default, `(capacity, seed)` only when the
  configuration equals `layout_mode(capacity, seed)` in every field, and `InvalidData` for any
  other, so a world built with a perturbation dropped fails its test before it records and the
  runner fails the run. Every glue reports its world's layout through it rather than reading
  `chunk_rows` and `seed` alone, and a test writes one `applied` line per world whose hash it
  records (net-api's and net-host's client worlds included), which refines D96's one recorded
  configuration per test; the runner holds each to the launched configuration. The review's
  mutations that dropped the perturbations in `lactose-app`'s assembly and forced the client
  worlds to the default layout both fail layout mode.
- Addendum (lane xtask-policy, 2026-11-15; review rounds 1 to 3): *What SOUR runs is tied to the
  tree.* `cargo xtask boundary` requires `[harness] packages` to be exactly the packages whose
  sources include the harness protocol by `#[path]`. `cargo xtask sour run` requires the tests
  that recorded in its baseline run to be exactly `[harness] tests` in
  `tools/xtask/ci-policy.toml`: a listed test that recorded nothing (renamed, ignored, deleted)
  and a recording test not listed are findings naming the entry to change. A branch that adds,
  renames or removes a recording test or a harness package edits those lists in the same commit
  (review X4).
- Addendum (D142, lane binds-design, 2026-11-15): `SimulationBuilder::binds`; a `Server` world's
  horizon is set after the run, to the tick after it; `Journal::binds`. Implemented by the lane
  `binds-impl`.

**D119. The `physics-api` facade: what sections 4, 6.1, 9.4, 9.7, 10, 15.1 and 16 left open**
(§4, §5.3, §6.1, §8.2, §8.3, §9.4, §9.7, §10, §15.1, §16, §17, `lactose-physics-api`,
`lactose-ecs`)
- Why: the facade is written before the backend so `physics-rapier`, `predict`, `anim`,
  `present-api`, `net` and the game crates build against the final surface; each choice below is
  one the sections did not settle, and each is a contract in `crates/physics-api/README.md`.
  - *A body is a row, and the sync makes the solver follow rows.* A row is a body while it has
    `Transform` and a `RigidBody` or a `Collider`; a `Collider` alone is a fixed collider in
    every world (cooked static scenery), so a replicated entity that moves carries a
    `RigidBody`. An exclusive system at the physics sync point replays the structural log
    through a cursor and the changed rows of `RigidBody`, `Collider`, `Transform`, `Velocity`
    and `Joint` through a change mark, and tells the backend `create_body`, `remove_body`,
    `set_body`, `set_collider`, `set_transform`, `set_velocity`, `set_frozen`; it keeps the one
    map between rows and the solver, which the derived `BodyHandle` and `JointHandle` columns
    mirror and nothing trusts. A stale cursor or mark means a full diff of every row against
    that map, never a cleared solver, so sleep and warm starts survive the 2^30 stamp rebase and
    a world restore without a physics restore wherever the rows agree. Rules out the backend
    reading the world, bodies created by channel commands, a body table outside rows, and
    `clear`.
  - *Row writes are physics input; the channel carries what a row cannot hold.* A
    `Mut<Velocity>` or `Mut<Transform>` write in a kernel, or a `Commands::set` of them from
    `Stage::Input`, `Stage::Simulation` or `Stage::Post`, is honoured at the next physics sync
    point (a dynamic or fixed body is placed with no sweep, a kinematic body sweeps during the
    step); the write-back's own writes are recognised by value against the record of the last
    write-back, which every write-back replaces, and skipped. `cmd.physics()`, since D126 a
    `ChannelWriter<PhysicsCommands>` parameter, carries impulses, forces and `teleport` only.
    The section 6.1 `apply_gravity` kernel therefore works on a
    body. In `Stage::Physics` nothing but the write-back writes a body's `Transform` or
    `Velocity`, and a reader there after the step sees this tick's queries and events but the
    previous tick's rows; readers of stepped rows go in `Stage::Post`. Rules out `set_velocity`,
    `move_kinematic` and `set_body_type` commands, and leaves one stated hazard instead of a
    silent one.
  - *Three systems, not one.* The exclusive sync at the physics sync point; the once-per-tick
    step beside whatever else runs in `Stage::Physics`, which calls the backend inside
    `Job::block_in_place` with the reservation `app` chose; and an exclusive write-back first in
    `Stage::Post`, writing every moved body's `Transform` and `Velocity` per key through
    `get_mut` and `set_if_neq`, so only rows whose bytes changed are stamped and the cost is in
    the moved bodies (0.43 ms per tick for 2,000 moved bodies among 100k rows on the naive ECS,
    against 3.2 ms for a `columns_mut` walk and 1.6 ms for `Commands::set`). Every other
    `Stage::Post` system runs after it with no edge, as after any exclusive system; `app` orders
    other exclusive `Stage::Post` systems against it. Rules out an exclusive step (nothing could
    run alongside), a step that reads columns (a once-per-tick system cannot), and a write-back
    through `Commands::set`.
  - *The physics channel is not cleared at the input sync point.*
    `CommandChannel::CLEAR_AT_INPUT` (default true) is false for `PhysicsCommands`; the sync
    takes the channel at every physics sync point, so a command recorded in `Stage::Input` or
    `Stage::Simulation` applies at this tick's step and one recorded in `Stage::Physics` or
    `Stage::Post` (contact-driven impulses, portal teleports) at the next, in command order.
    `World::channel` reads a channel between ticks without taking it, so the consumer of such a
    channel can snapshot what it has not taken; a restore drops every channel. Untaken commands
    are not in a save or a journal, dropped on load and replay as solver state is; a world that
    records them without a `Physics` resource grows the channel, so `app` inserts one wherever
    such systems run. Rules out a game-side carrier component for contact-driven commands.
  - *Joints are rows.* A `Joint` component with `EntityRef` bodies, spawned owned by one body,
    saved, replicated and snapshotted with the row, created in the solver when both bodies are
    bodies and waiting otherwise; a joint with an emptied reference is removed and not retried
    until its row changes. Rules out joint identities minted by the channel, which no save or
    snapshot would carry.
  - *One `Physics` resource rather than `dyn PhysicsQuery` beside `dyn PhysicsBackend`.* The
    concrete `Physics` wraps the `Box<dyn PhysicsBackend>`; queries take `&self` through
    `Res<Physics>`, the three systems take `ResMut<Physics>`, so the schedule sees every
    conflict (a `Stage::Physics` reader of `Physics` or the events is in a set after
    `sets::STEP`, or the build fails). Rules out two resources aliasing one solver and a lock on
    the hot path.
  - *The blocking wait is this crate's; the pool is the backend's.* The backend never touches
    the executor; `app` builds the pool outside the boundary with frame worker count minus the
    reservation threads, at least one, hands it to the backend crate's constructor, and the
    backend to `physics_api::setup` from a `SimulationBuilder::setup` closure.
    `StepInput::commands` is a plain slice, so a backend's own test steps without a world. Rules
    out a `Job` or an ECS parameter type in the trait and any `lactose-task` edge from the
    backend.
  - *`Transform` and `Velocity` are defined here*, translation plus rotation and no scale, as
    the simulation's transform components for every entity; a crate that needs a transform and
    no physics depends on this crate for the types, which pull no backend. `Teleported` holds
    the last tick a body was placed without a sweep, section 5.3's no-interpolate flag as a tick
    rather than a per-tick mark, so a frame that runs several ticks before its passes loses no
    teleport; extract and the gather compare it with the last tick they covered.
  - *Prediction world: a `RigidBody` row without `ClaimedBy` is a proxy, handed to the backend
    as the effective body with `body_type = Kinematic`; `ClaimedBy` added to or removed from a
    body row is a change of its `RigidBody`, kinematic while unclaimed, the row's type while
    claimed; the backend holds no world-kind rule.* A proxy is moved along its per-tick history
    by `lactose-predict`'s writes to its `Transform` row; predicted entities collide with static
    geometry, other predicted entities and proxies, are pushed by proxies and never push them.
    Rules out proxies absent from the physics world and a proxy status fixed at creation.
  - *Frozen is per body, derived from region modes by the sync*: a body in a region whose mode
    is not `Simulated` is a fixed collider at its last pose; back in `Simulated`,
    `set_frozen(false)` then the row's velocity.
  - *A physics snapshot is the backend's whole world plus the sync's pending work.* The bytes
    are the backend's whole world, with each collider's `Shape` value (an asset reference once
    meshes exist) in place of the backend's shape serialisation; `restore` rebuilds shapes from
    those values while deserialising, with no change flag, wake or mass update; there is no
    `set_collider` replay and no fixed-collider reconciliation. The crate's part carries the
    bookkeeping and what the next sync would see: the log since the cursor, the keys changed
    since the mark, the channel's untaken commands, or that a full diff is due; `restore` puts
    it back after `World::restore`, so a re-simulated tick's sync makes exactly the backend
    calls the first run's did. `corrected(world, keys)` names the rows `predict` wrote without
    recording. The "50 claimed bodies plus N statics" measurement decides how many statics a
    prediction world may hold. Rules out rebuilding from the handle columns, a fresh cursor and
    mark at restore, bodies-only bytes spliced into a solver whose arena, BVH and contact graph
    hold the statics too, and shapes replayed through setters that disturb the solver.
  - *Events are sorted by this crate; `Impact` is the damage phase.* `Started` and `Stopped` go
    to both sides of a pair if either collider has `events`; `Impact`, in every step whose
    normal impulse exceeds the target's `impact_threshold`, goes to a target only if the
    target's own collider has `events`; a tick's events are emitted in ascending (target, other,
    phase) order whatever the backend's order; `Started` may be speculative, so damage reads
    `Impact`. Queries are pure functions of the backend state with ties to the lowest key and
    `overlap` in key order.
  - *The backend's determinism obligation.* Equal outputs, answers and bytes under any pool size
    and whatever ran before, with every `set_*` a no-op on an equal value and every value
    validated. The obligation is section 2's, identical on x86-64 and aarch64; the verification
    items name the two known gaps of the pinned Rapier (platform-libm `sin_cos` on limited
    joints, the sign of zero in SIMD min/max), which the backend lane closes before SOUR's
    architecture mode gates; until then the property is unproven, not excused.
  - *Every component is its scalars then an eight-byte-multiple tail*, sizes asserted for both
    scalar widths; a field added later takes the next free ID and never renumbers another;
    switching the scalar changes `lactose-math`, the `Scalar64` tag and the backend's crate
    names only.
  - *The conformance run is a function of this crate* (`conformance::snapshot_restore`, with a
    `LayoutConfig`) that a backend's test calls once per pool size and layout and compares; its
    scene sets an input tick every tick, spawns from a claimed kernel, carries pending work of
    every kind across the snapshot, repeats every post-restore event in the first run at the
    same ticks, and reports the physics bytes' hash until the order-stability item decides.
  - Named and deferred: cooked collision meshes (`ShapeKind::Mesh` with an
    `AssetRef<CollisionMesh>`, a schema bump; the snapshot then carries the reference), compound
    colliders, CCD, lag-compensation history, hashing the snapshot bytes, per-region body counts
    and contacts of a body.
- What the first design review changed (1 blocking, 10 serious, 8 minor; `50ee157` was the
  facade before it): the snapshot carries the bookkeeping and the pending work instead of a
  fresh mark and cursor; `corrected`; proxies as kinematic bodies; the exclusive write-back and
  the step without `Commands`; `StepInput::commands` as a slice; the layout parameter, the
  richer scene and the physics hash in the conformance run; `Impact` and the impact threshold;
  `CLEAR_AT_INPUT` and `World::channel` in the ECS; the five-column scan; the `written`
  semantics; hidden handle accessors; the full diff instead of `clear`; the sketch's set order;
  `Teleported`; the validation contract; `Collider::events` and `material`; the solver-thread
  invariant.
- What the second design review changed (0 blocking, 3 serious, 8 minor; `a263cd7` was the
  facade between the rounds): the effective body by value in place of a proxy flag, with a claim
  or release as a `RigidBody` change; whole-world bytes with `Shape` values in place of
  bodies-only bytes with a `set_collider` replay and fixed-collider reconciliation; `Teleported`
  as a persistent tick in place of a transient flag; `Impact` only to targets with `events`; no
  edge for `Stage::Post` readers; the input tick and the claimed spawn in the conformance scene;
  the §9.4 text; section 2's cross-architecture obligation stated as unproven rather than
  scoped; the save, journal and no-`Physics` sentences for the channel; `Collider` IDs kept; the
  despawned-key skip in the write-back.
  - Backend dependencies, proposed for the backend lane (the closure resolved for rapier3d
    0.36.0 with `enhanced-determinism`, `parallel` and `serde-serialize`): direct
    `rapier3d-f64`, `parry3d-f64`, `nalgebra`, `glamx`, `glam`, `simba`, `wide`, `num-traits`,
    `rayon`, `serde` and a byte format (`postcard` or `bincode`, shown to be a fixed function of
    the value); transitive `approx`, `arrayvec`, `bitflags`, `byteorder`, `downcast-rs`,
    `either`, `ena`, `equivalent`, `foldhash`, `hash32`, `hashbrown`, `heapless`, `indexmap`,
    `log`, `matrixmultiply`, `nalgebra-macros`, `num-complex`, `num-derive`, `num-integer`,
    `num-rational`, `ordered-float`, `profiling`, `profiling-procmacros`, `rawpointer`,
    `rayon-core`, `rstar`, `serde_arrays`, `serde_core`, `serde_derive`, `slab`, `smallvec`,
    `stable_deref_trait`, `static_assertions`, `thiserror`, `thiserror-impl`, `typenum` and the
    host-only `autocfg`; `matrixmultiply` is the explicit second exception beside `libm`
    (kernels selected by CPU feature, unreachable from the step, with
    `Multibody::inverse_kinematics` banned in the boundary lint file); `deny.toml` denies
    multiple versions of the math crates and glam's `fast-math` and `core-simd` features, since
    `enhanced-determinism` itself enables `scalar-math`, `libm` and `nostd-libm`.
- Implementation (the lane and its fix rounds; the first review found 1 serious and 5 minor, the
  second 2 minor, the third nothing):
  - The sync reads the structural log in order against the rows as they are, then the keys
    changed in the five columns in key order, carrying for each pending key the columns it
    changed in, so a re-simulated tick's sync repeats the first run's calls.
  - It keeps the frozen bodies and each joint's value and bodies, reads region modes through the
    new `World::region_mode` (a lookup, not an entity count), and drops commands naming no body
    before the step.
  - Keys named through `corrected` get `set_body` and `set_collider` with the rows' values, and
    `set_transform` or `set_velocity` only where the row differs from what the last write-back
    wrote; the backend's own equality check filters the rest.
  - A joint whose body was despawned keeps its reference, because the ECS empties none on a
    despawn, and waits for that key.
  - `lactose-sim` now seeds its log-cursor ring with the log's end at build; it used to trim the
    first step's entries at the end of that step, which made tick 2's physics sync a full diff.
  - The feature-tree check compares a harness package that is no shipped binary on the packages
    it shares with each root before it, by name, requiring the same version and features, and
    keeps the full comparison for shipped binaries, since two harness packages always differ by
    themselves and their dev-dependencies (section 8.3 amended); `lactose-physics-api` is listed
    under `[harness]`.
  - Predicted-origin bodies with no alias yet are kept in a set carried with the sync state and
    only those are looked up at a sync point; a bind is permanent, so a bound body's alias stays
    until the body is removed and the cost no longer grows with the bound bodies (50,000 resting
    bodies: 1.34 ms with bound predicted keys against 1.28 ms with `Net` keys, from 7.69 ms when
    the first implementation rebuilt the alias map from every predicted body each tick, caught
    by the review); a body or event the backend reports twice is ordered by value after its key,
    so the copy kept does not depend on the backend's order.
  - A `Stage::Physics` write to a body the step reports is overwritten by the write-back, and
    one to a body it does not report is pushed at the next sync, so game code writes a body's
    rows there never.
  - After a rollback, a bind made after the restore point resolves from the first re-simulated
    physics sync point on, since the world keeps binds across a restore (D114).
  - SOUR's prediction scene carries the conformance scene's pending work at the rollback tick
    and records the physics bookkeeping as well as the rows: a claimed test row holds
    `Physics::body_count` and whether the body despawned on the rollback tick is still a body,
    rewritten every tick in `Stage::Post`. A restore that drops any part of the carried work, a
    lost structural-log removal included, therefore changes a recorded hash even where the test
    backend moves no row; all six restore mutations the reviews wrote fail `cargo xtask sour run
    --pr` on its own.
  - `lactose-physics-api` may depend on `tracing`.
  - Measured at 100k entities with 2,000 moved bodies (release build, load average about 3.5):
    sync 0.96 ms, write-back 0.42 ms; the two column scans (`changed_since` over `Transform` and
    `Collider`, about 0.75 ms together) wait on the chunk-skipping item in the verification
    list.
- Backend (`lactose-physics-rapier`, the lane and its three review rounds, the third clean):
  - Mass: the backend recomputes a body's mass properties when it inserts it and when an update
    wakes it, so a command in the same tick sees the new mass (Rapier otherwise does it after
    the tick's commands).
  - Logs: what the `PhysicsBackend` contract says is logged goes to target `physics`; what only
    this backend logs (a joint whose bodies are not in the solver, a refused solver thread
    class) goes to `quark`.
  - Joints: the axis is checked only for revolute and prismatic joints; limits out of order are
    refused for every kind; physics-api's validation doc and test backend state and apply the
    same rules.
  - History: results do not depend on the order of calls between two steps, but they are a
    function of the row history (every create, remove, write and command, in order), not of
    the rows alone. A body's results depend on every body the world holds or held: far-away
    awake bodies that touch only each other can change them (a pile beside a distant 40-ball
    pile first differs at tick 238; beside far balls teleported every 25 ticks, at tick 274,
    keyed above or below, on 1 and 4 threads; bouncing or sleeping far balls changed nothing
    in 400 ticks), and so do bodies stepped once and removed, whose freed arena slots later
    bodies take. Bit equality holds only between worlds with identical row histories. Reading
    the patched Rapier 0.36.0 points to the cause: all awake bodies are solved as one island,
    and constraint order comes from world-wide structures (BVH traversal order, the contact
    graph's single edge vector with swap_remove, solver-body slots in the awake island, the
    colour buckets); not confirmed by experiment. Rebuilding Rapier's sets in key order on
    every membership change moved the history dependence rather than removing it (a rebuild
    discards contacts, warm-starting and islands); rebuilding every step removed it in every
    case tried, at about 1.3 ms per step plus a cold-contact step (about 3.7 ms against
    1.2 ms) at 2,000 bodies, but would not remove the dependence on far bodies that are
    present, which are part of the current rows. Canonical results per island would need
    Rapier to solve islands separately in a canonical order.
  - Dependency policy: every boundary `clippy.toml` also bans `MultibodyJointSet::insert` and
    `insert_kinematic` (a multibody's mass assembly above five degrees of freedom reaches
    `matrixmultiply`). `cargo xtask features` fails if any boundary package's Rust sources
    (outside the package's own top-level `target` directory and `.git`) test
    `feature = "default"`, `CARGO_FEATURE_DEFAULT` or `CARGO_CFG_FEATURE`, the condition under
    which folding a redundant `default` is sound; the pinned Cargo (1.99.0) gives build scripts
    `CARGO_CFG_FEATURE` with `default` in the list when it is on. A text heuristic: a name
    built at run time or a walk of `env::vars()` is not caught.
  - `rapier3d-f64` 0.36.0 is built from `vendor/` with one six-line patch, the first case of
    D123.
- Driven by: milestone 1, the `physics-api` facade brief, its two design reviews and the
  implementation's reviews
  (2026-10-10).
- Addendum (lane xtask-policy, 2026-11-15; review rounds 1 to 3): *The routes to the platform
  float library through Rapier's math.* `lactose-physics-rapier`'s allowlist is cut to bytemuck,
  postcard, rapier3d-f64, rayon, serde and tracing; glam, glamx, nalgebra, num-traits,
  parry3d-f64, simba and wide are on `transitive`. Under the resolved features simba computes
  transcendentals through the libm crate (`libm_force`), and so does glam except its `%`
  operator and its Euclidean division and remainder, which call the platform `fmod`; glam's
  vector `min` and `max` are compare-and-select only under its `scalar-math` feature (parry's
  `enhanced-determinism` turns it on through glamx), and `cargo xtask features` fails any
  compared build that compiles glam for the target without it (a host copy, which a build script
  or proc macro would link, is not checked; none exists today). glamx's 3x3 eigen decompositions
  and its SVDs call the standard library's `acos`, `cos`, `sin` and `atan2`, and num-complex's
  `Complex`, which nalgebra re-exports, goes through num-traits' `Float` to the standard
  library. The boundary lint file bans, with `allow-invalid`: simba's
  `RealField::{max, min, copysign, is_sign_positive, is_sign_negative}`,
  `SimdRealField::simd_copysign` and `SimdSigned::{is_simd_positive, is_simd_negative}`;
  num-traits' `Signed::{is_positive, is_negative}` and the types `Float` and `Real`; glam's
  `copysign`, `is_negative_bitmask` and `is_negative_mask` on all seven f32 and f64 vectors, and
  their `rem_euclid` and `div_euclid`, which call the platform `fmod` as `%` does and follow
  section 8.2's ban on the scalar forms; `num_complex::Complex` and its 30 float methods;
  glamx's `SymmetricEigen3`, `SymmetricEigen3A`, `DSymmetricEigen3`, `Svd2`, `DSvd2`, `Svd3`,
  `Svd3A`, `DSvd3` and `MatExt::{symmetric_eigen, symmetric_eigenvalues, svd}`; approx's
  `UlpsEq::{ulps_eq, ulps_ne}` (glamx's rotations compare NaN bits); and simba's `WideF32x4`,
  `WideF32x8` and `WideF64x4`, whose lane min and max differ between x86-64 and aarch64 on
  signed zero and NaN. `f32`/`f64` `asinh`, `acosh` and `atanh` are banned too. The rest of
  glam's and glamx's float methods are the libm crate or compare-and-select (found by `nm` on a
  probe calling every public float method); `%` is an operator no lint sees, and its question is
  a verification item. `tools/xtask/tests/boundary_lints.rs` runs clippy over one line per route
  banned through these crates and requires each refused, at the lock's versions (review X2,
  round 1 F1 and F5). Rapier's `RevoluteJoint::angle` (`asin`) and parry's `VectorExt::angle`
  (`acos`) are banned too, pinned in `tools/xtask` but not proven by that test, whose probe does
  not compile Rapier (review round 2). Calls inside Rapier and parry that reach the platform
  library (glamx's 3x3 eigen decomposition from parry's `MassProperties` sum and convex hull,
  `Bvh::optimize_incremental`'s `log2`, joint constraints' `sin`, trimesh pseudo-normals, soft
  bodies) are not reachable by a boundary lint; they are listed for the planner and in the
  verification row "`lactose-physics-api` (D119) is implemented".

**D120. The `input` facade: what sections 4, 5.3, 6.1, 8.2 and 9.2 left open** (§3, §4, §5.3,
§6.1, §8.1, §8.2, §9.1, §9.2, §15.1, `lactose-input`, `lactose-input-host`, `lactose-ecs`)
- Why: the facade is written before its implementation so `app`, `predict`, `net`, presentation
  and the game crates build against the final surface; each choice below is one the sections did
  not settle, and each is a contract in `crates/input/README.md` or
  `crates/input-host/README.md`.
  - *Input is two crates, split at the boundary.* `lactose-input` (the sample, its byte image,
    the applier, the redundancy window) is inside the determinism boundary: the floats a kernel
    reads from a sample (`aim`, `world_movement`, `radians`, `to_vec2`) are computed there,
    under the boundary lint file and the boundary build ID, with no dependency a boundary crate
    does not already have, and `PlayerInput` is therefore a boundary component type the section
    9.1 protocol hash covers. `lactose-input-host` (raw samples, the quantiser, the
    latest-sample slot, sources, mapping) is outside, and no boundary crate may depend on it;
    the one thing that crosses is the integer sample its quantiser produces. Rules out a crate
    that straddles the boundary (§3) and a path lint to police it.
  - *The sample is twenty bytes of integers and the sample bytes are the component bytes.*
    `PlayerInput` (`input::player_input`, `transient`) holds a movement vector in sixteen bits
    per axis, absolute yaw (`u16`, wrapping) and pitch (`i16`, a quarter turn each way) in
    1/65536 of a turn, and three 32-bit action sets (`held`, `pressed`, `released`); its
    `repr(C)` image is `PlayerSample::sample`, the journal's bytes and the wire's, with no
    version byte, since the component's schema version is covered by the protocol hash. A
    journal replays on the build that wrote it; the checkpoint records no schema. Rules out a
    separate wire struct, floats in the sample, and a derived value in the image.
  - *`validate` enforces what kernels rely on*: the pitch limit, no `i16::MIN` axis, the unit
    disc plus the quantiser's rounding (`x² + y² <= AXIS_SCALE² + 2·AXIS_SCALE`), `pressed ⊆
    held`, `released ∩ held = ∅`. `net` must validate every received image and treat a failure
    as lost, so a forged image never reaches a frame. Rules out diagonal speed and an edge every
    tick from a modified client.
  - *`aim` is computed, never stored.* Section 6.1's `input.aim` becomes `input.aim()`: a `Vec3`
    from the two angles through `lactose_math` (`sin_cos`, products in a stated order) at read
    time, so a client and the server derive identical bits from identical bytes and no float the
    client computed enters the journal. `world_movement` and `Yaw::rotation` likewise. Rules out
    a `Vec3` field the server would have to trust or re-verify.
  - *The world frame is right-handed, `+Y` up, yaw zero facing `-Z`, positive yaw turning left
    (`Quat::from_rotation_y`), positive pitch up.* Every direction a kernel reads from a sample
    comes from `aim`, `world_movement` and `Yaw::rotation`, so the convention lives in one
    place; the camera rig uses the same one; glTF assets face `+Z`, so the cooker turns them
    half a turn about `+Y` so a character faces `-Z` at yaw zero (RICOTTA's rule, milestone 1
    asset track). Rules out each game crate re-deriving directions.
  - *Edges are the client's.* `pressed = held.without(previous_held)` and `released =
    previous_held.without(held)` are computed once by the `Quantiser`, which holds the previous
    `held` and runs once per tick (so catch-up ticks from one frame carry no repeated edge), and
    travel in the sample; the server and a replay keep no button history and a sample is a pure
    value. `throw` in 6.1 becomes `input.pressed.contains(Action::Throw)`. Rules out server-side
    edge detection and per-player state in the applier.
  - *Named bits and generic bits share one 32-bit mask.* Bits `0..16` (`0..Actions::GAME_FIRST`)
    are the engine's: `0..5` are `Jump`, `Throw`, `Interact`, `Sprint`, `Crouch`, and `5..16` are
    reserved for actions the engine names later (`Action` is non-exhaustive). Bits `16..32` are
    the game's, assigned by the milestone 5 action map: bit `k` is `GAME_FIRST + k`. Naming more
    adds variants and changes no encoding (corrected by the implementation, below).
  - *The applier writes with `World::insert`* and finds the player's entity through the ECS
    claim index: `World::claimed(player)` yields the rows with `ClaimedBy { player }` in
    ascending origin-key order, from an index the world maintains wherever `ClaimedBy` enters or
    leaves a row and carries in a snapshot, and `player_entity` is the first of them that
    carries `StreamingAnchor`, so a lookup costs the player's claims and never a scan
    (`World::query` today visits every live entity: 5.4 ms per lookup at 100k rows). Never
    cached: a side table is what `sim` forbids and a rollback would leave it stale. A player
    with no entity yet (a held join) is `Ok(())`, not an error. A row keeps the component across
    ticks and reads `IDLE` on a tick without a sample.
  - *The transient column's declared writer is an empty exclusive system*
    `input::player_input_writer` in `sets::APPLY`, `Stage::Input`, after `sim::sets::INPUT`,
    declaring `writes = [PlayerInput]`: the write happened inside `sim::apply_inputs`, and the
    declaration is what lets a kernel in `Stage::Simulation` take `&PlayerInput` (confirmed on
    the real ECS by the review: without it, `TransientBeforeWriter`).
  - *The redundancy window is a tick-indexed window of eight samples,* `SampleHistory`, the same
    type on both ends: the client inserts each tick (`insert`) and packs `iter()`; the server
    inserts every packet entry through `insert_bounded(consumed, ..)`, which stores only ticks
    in `(consumed, consumed + CAPACITY]`, so an entry off the wire can neither move the window
    away from the ticks still to come nor resurrect an applied tick; the first delivery of a
    tick wins; ticks compare by wrapping difference. `REDUNDANT_SAMPLES = 8` is not part of any
    schema; `net` may amend it and may keep a deeper buffer of its own.
  - *Substitution and its repair are pure functions.* `PlayerInput::substitute` refines §9.2's
    "replaced by the previous input": the previous applied sample with `pressed` and `released`
    cleared, `IDLE` for a player with none. `after_substitute(applied)` recomputes the edges of
    the first delivered sample after a substitute against `applied`, the last substitute
    applied, replacing the ones the client computed against its own lost sample (`pressed =
    held.without(applied.held)`, `released = applied.held.without(held)`), so the swallowed
    press fires and no release or re-press of an action no applied sample held can; what it
    costs is a tap, or a release and re-press, wholly inside the gap. `net` applies it once and
    the journal records the applied bytes. When a tick counts as lost, the jitter window and
    telling the client are `net`'s; `net` sets `PlayerSample::substituted`.
  - uantisation is one host-side step,* `Quantiser::next`: floats to integers with stated
    rounding, the movement clamped to the unit disc, the pitch to its limit, the yaw wrapped
    into a turn; a `RawSample::latched` set, which `hold` adds to and only `Quantiser::next`
    clears, makes a tap pressed and released between two polls one tick of held, so a sub-tick
    tap reaches a sample; the client simulates the quantised value it sends (§9.2). The raw
    sample combines sources instead of overwriting them: `begin_frame` empties `held` and the
    movement each frame, sources `hold` (union), `offer_movement` (the larger magnitude wins)
    and `turn` (the yaw is wrapped into `[-PI, PI)` after every delta, so an accumulated `f32`
    yaw never grows coarser than a sample unit).
  - *`LatestSample` is a sequence-locked slot holding the raw sample,* published by the input
    task and read by the late latch without locking. Publish: compare-exchange (`Acquire`) the
    sequence from even to odd, then `fence(Release)`, then the words `Relaxed`, then store the
    next even value (`Release`), so a publisher may wait for a publisher, never for a reader,
    two publishers cannot interleave, and the fence orders the word writes after the sequence
    was taken (without it a single publisher tears under the memory model). Read: load the
    sequence `Acquire`, the words `Relaxed`, `fence(Acquire)`, reload the sequence, retry on
    mismatch or odd. It holds the raw floats because the latch wants the freshest rotation and
    the quantisation step is far below a frame's resolution.
  - *Milestone 5 gets named places only:* `sources::Source::poll(&mut self, raw: &mut
    RawSample)` and an empty `mapping` module in `lactose-input-host`; nothing touches a device
    or a clock.
- What the design reviews changed (round 1: 1 blocking, 2 serious, 8 minor; round 2: 3 minor, the seqlock's release fence, replaced rather than unioned edges after a substitute, and the latched tap; `36a7083` was the facade
  before it): the crate split at the boundary and `lactose-input` inside it; the ECS claim index
  and `player_entity(&World, ..)` over it; `validate`'s four rules and `net`'s duty to validate;
  the CAS seqlock contract; `insert_bounded`; `after_substitute`; the `Quantiser`; the glTF
  half-turn and `Yaw::rotation`; the raw sample's frame start and combining rules and the
  wrapped yaw; the `released` field; `Ok(())` for a player without an entity.
- Implementation (milestone 1; the first review found 3 minor, the second none): every
  `todo!()` of `lactose-input` is replaced with no signature change; `lactose-input-host` is still
  the facade. `SampleHistory` is a ring indexed relative to its newest slot, so it is correct
  across the `u32` wrap for any `CAPACITY`. The README's "the lookup costs the player's claims,
  not the world" is proved by the answer among 100,000 rows and zero allocations under the tagged
  global allocator in the test binary; the time is measured by an ignored test and reported: 46 ns
  per lookup at 1,000 other rows and 51 ns at 100,000 (release, Apple M1, 64 players, 2,000
  rounds; load averages 2.80 2.31 2.44 before, 3.87 2.56 2.53 after). `World::insert` allocates
  twice per call even when overwriting (the erased copy), so the applier costs two allocations
  per sample; the applier itself adds none. `Actions::GAME_FIRST` (16) is a fixed constant: bits
  below it are the engine's, named by `Action` or reserved, and the game's bit `k` is
  `GAME_FIRST + k`, so naming more engine actions never renumbers a game's bits; the facade's
  "bits `5..32` are the game's" contradicted "naming more adds variants and changes no encoding"
  and is corrected above. The game has 16 bits; a bit past 31 is ignored by `with_bit` and false
  from `contains_bit`. `lactose-input` joins `[harness]` in `tools/xtask/ci-policy.toml`, and
  CI's release step runs its golden bits.
- Implementation of `lactose-input-host` (milestone 1): every `todo!()` is replaced with no
  public signature change. The quantiser computes each value in `f64` from the exact widening
  of the `f32`, through IEEE basic operations and exact ones (`floor`, `round`, the casts) only,
  with no library function, so one raw sample gives the same integers on every target: the
  length in `f64`, where no square of an `f32` overflows; the yaw as the fraction of
  `yaw / TAU` (one rounding, in `[0, 1]`; 1.0 is taken modulo a turn) rather than an `fmod`
  reduction. A non-finite stick component (NaN or infinite) counts as zero, per component, in
  `offer_movement` and in the quantiser, so `(inf, 0.5)` quantises to `(0, 16384)`; the facade
  stated NaN only. `turn` sums in `f64`, wraps against the `f32` `PI` and only rounds a sum
  already in range; a sum that rounds up to the `f32` `PI` is taken a turn back from the `f64`
  sum and rounded once, to the `f32` -PI or the `f32` just above it, whichever is nearer. A
  non-finite delta counts as zero; of the current angles, assigned through the public fields,
  a non-finite yaw and a NaN pitch count as zero and an infinite pitch is clamped to its limit,
  as the quantiser does, so both angles are in range after any `turn`. Each turn rounds the yaw
  to `f32`, so a run of turns drifts from the exact sum by up to half an `f32` ulp (about 0.0012
  units) per turn, harmless to determinism because the client simulates the value it sends.
  `LatestSample`'s sequence is 64 bits, so it never wraps; a reader waits only while a publish
  is in flight (six stores), which a descheduled publisher can stretch to a scheduling quantum,
  spinning and then yielding. The lock is written once over a private `Memory` trait, so the
  loom models (feature `loom`, `cargo test -p lactose-input-host --features loom --release`) run
  the shipped `publish` and `read` over loom's atomics: one publisher and a reader, two
  publishers and a reader (which also asserts both publishes took the lock), preemption bound
  2, pass; the same models without the publisher's `fence(Release)` find a torn read (kept as
  `should_panic` models), as do the reader's acquire fence removed, the final sequence store
  relaxed and the reader's first load relaxed (both models), and the CAS relaxed (the
  two-publisher model); a publisher that drops its sample on contention fails the
  two-publisher model. The hardware stress test (1,000,000 publishes per publisher, three
  readers, a checksum word) passed 20 of 20 and does not detect the missing release fence on an
  M1; Miri's weak-memory emulation does, on the shipped stress tests, so nightly Miri covers the
  `Native` atomics and loom covers the protocol. `tests/golden.rs` pins the images of 16 raw
  samples and the angles of six turn sequences, generated on aarch64.
- Driven by: milestone 1, the `input` facade brief and its first design review (2026-10-10).

**D121. The `net-api` facade and the `net-host` split: what sections 4, 5.3, 8.1, 8.2, 9.1, 9.2,
9.3, 9.4 and 14 left open** (§4, §5.3, §6, §8.1, §8.2, §9.1, §9.2, §9.3, §9.4, §9.5, §10, §11,
§14, §15.2, `lactose-net-api`, `lactose-net-host`, `lactose-ecs`, `lactose-reflect`,
`lactose-sim`)
- Why: the facade is written before `lactose-net` so that the milestone 1 netcode spike, `app`,
  `predict`, presentation and `persist` build against the final surface; each choice below is
  one the sections did not settle, and each is a contract in `crates/net-api/README.md` or
  `crates/net-host/README.md`.
  - *Two crates at the boundary, as `input`.* `lactose-net-api`, inside: the staged frame and
    its inbox, the gather and its frame, the relevance message, the `RemoteSlot` component and
    lag compensation's place, under the boundary lints and the build ID. `lactose-net-host`,
    outside and absent from `[boundary_internal]`: quantisation, the handshake, the transport,
    packets and handles, per-client interest, the interpolation buffer, clock sync and the
    control messages. What crosses into the simulation is the staged frame, which the network
    thread builds from what the host crate decodes. Rules out a module-split lint (a
    `disallowed-types` entry fires only in type position; a struct literal or an inferred result
    slips) and a host crate a boundary crate could name.
  - *One staged frame per server tick, shared by `Arc`, through an inbox in the world; a frame's
    control fields enter the `TickInput` of the step whose hook pops it.* The network thread
    builds a `StagedFrame` per server tick; `app` pushes it into each client world's
    `StagedInbox` between runs (the call is `#[must_use]`; the inbox refuses a frame not after
    the newest tick it ever accepted, so no row goes back in time across frames, and under the
    receiver rules below it never has to) and folds `due(t)` for `t` the tick the next step will
    run (`Simulation::tick` + 1, the tick the hook receives, since the step advances the world
    before the sync point) into that step's `TickInput`: the time scale (the last `Some`), and
    region changes per region in frame order with the later winning, except that `Irrelevant`
    then `Relevant` is an unload plus a load; a full frame first discards the step's earlier
    region changes, then unloads every loaded region, so the step loads exactly what the full
    frame names. The client's worlds are built at, or `set_tick` to, the tick `JoinAccepted`
    names. Every keyed field is a map; rows live in one arena and reading allocates nothing.
    Rules out a channel inside the world (an mpsc `Receiver` is `!Sync`; a `Mutex<Receiver>`
    takes no lock through `get_mut`, but it still puts a channel in a world and lets the hook
    see a frame before `app` has folded its region changes), folding every pending frame into
    one step (which lost unloads), and folding `due(Simulation::tick())` (which lost every frame
    that arrived in time).
  - *A staged spawn is an upsert when its key is live; the hook despawns nothing; a change of
    claim is a spawn.* A region becoming relevant loads its rows by bundle and the stream spawns
    them; a full frame spawns entities the client holds; a claim change must reach the
    interpolation slot. So a spawn of a live key writes each component whole (so an equal value
    does not dirty the row) and sets or removes `RemoteSlot`; a full frame reloads every region
    through the `TickInput`; the network thread clears its handle mirror and slots before a full
    frame. Rules out a spawn that refuses a live key and a hook that despawns what a frame omits
    (it would remove cooked rows with no replicated component).
  - *Moves and component removals are frame fields.* `StagedFrame::moves` from the gather's
    `Moved` entries, applied after the spawns and before the rows through
    `World::move_to_region`; `StagedFrame::removed` from the `Removed` entries of replicated
    components, applied after the moves and before the rows (a row of the same frame re-adds the
    component), through `World::remove` per registered type until the ECS's `remove_erased`; the
    wire names the region each quantised position is relative to; an entity moving out of the
    client's set leaves with a tombstone. Rules out learning a move from `InRegion` (derived and
    world-owned) or from a row (a move changes none), and a client that keeps a removed
    component's last value forever.
  - *Rows are whole images keyed by origin key; precision is a flag, not a second path.* The
    network thread dequantises before staging; `exact` marks the full-precision rows of claimed
    entities (the reconciliation record) against the dequantised rows of proxies; the resync and
    late-join message is a `StagedFrame` with `full`. Rules out per-field deltas and separate
    reconciliation and snapshot types.
  - *The gather decides full or incremental first, then selects by stamp through the ECS's
    erased `changed_since`.* `net::gather` is an exclusive `Pass::Gather` system taking `Job`
    and `ResMut<GatherState>`; it first decides from `World::is_current(mark)` and
    `StructuralLog::since` on a copy of the cursor; only an incremental gather skips chunks by
    column tick before any fork, forks over the rest with `fork_range`, selects rows with
    `ErasedColumn::changed_since(mark)` exactly as a typed consumer would, appends the
    structural log since its cursor, sorts by (region, key, component), and merges into the
    frame `app` has not taken; a full pass takes every row of every replicated column with no
    chunk skipped, replaces the packer's mirror, voids every client's acked ticks and is
    followed by a resync, never a resend from the frame alone; `app` takes the frame between
    runs. `SimulationBuilder::log_retention` must be at least the catch-up cap, or every gather
    after a catch-up frame is full; `build` cannot check it. Rules out a tick comparison (which
    re-sent every row of the last tick), a strict-after one (which lost direct writes), and
    detecting staleness inside the scan (which set `full` on a frame that had skipped chunks).
  - *The packer keeps a mirror; a claimed entity is whole in every packet that carries it.* A
    delta frame holds only changed rows, and whole sends, resends and section 9.4's every-field
    updates need the rest, so the packer keeps every replicated row of every relevant region,
    built from the first full frame and every later one: rows replace, `Despawned` removes the
    entity, `Removed` drops the row, `Moved` re-homes, and a full frame replaces the mirror (it
    carries no structural entries, so an entity despawned in the gap would otherwise be resent
    as a spawn). Rules out amending 9.4.
  - *Handles are assigned on the server and mirrored on the client under the receiver's rules.*
    A sixteen-bit index and generation (the generation comparison wrapping); every spawn carries
    its handle, the client records it with `insert`, releases on the tombstone, and clears when
    it stages a full frame; a ring of 64 packets and an acknowledgement window of 32. The
    receiver stages a server packet only if its tick is after the newest frame it staged and
    drops any other whole, unacknowledged, so the server resends it; from a resync request or
    the join until the full frame it stages nothing, drops every packet not after the full
    frame's tick, and clears its mirror and slots only then; the server clears the client's
    handles on a resync and re-enters every relevant entity. With these, the inbox's
    newest-ever-accepted rule holds by construction. Rules out a client that assigns, which
    drifts under release timing and reordering, and a full frame on the reliable channel
    overtaken by later deltas and refused.
  - *Interpolation slots travel through the staged spawn and `RemoteSlot`; the sampler takes
    slots; the sequence lock is atomics only with stated orderings; the teleport is a tick.* The
    writer stores the odd sequence, a release fence, the words, the even sequence with release;
    a reader loads the sequence with acquire, the words, an acquire fence, the sequence again (a
    relaxed first load tore on aarch64, acquire did not); `ReceivedState::teleported` is the
    `Teleported` value so a teleport is told under any arrival order, and the sampler holds on
    either side of it. Rules out a key-to-slot directory and a boolean teleport computed at
    arrival.
  - *The protocol hash covers replicated and hashed types plus the protocol constants; its
    per-type encoding is `lactose-reflect`'s `TypeInfo::write_schema`; a type registered on one
    side only is derived and unreplicated, or the handshake refuses.* Section 9.1's "boundary
    component types" is not knowable from the registry; what must agree is what crosses the wire
    and what a desync digest compares. Rules out hashing the dump string and a covered set that
    a presentation type on one side would break.
  - *The transport sees connections as events; quantisation goes through `lactose_math` with its
    limits stated; control messages travel on a reliable ordered channel `net` builds over the
    datagrams.* `JoinAccepted` carries the player and the start tick; `OverlayRequest` follows a
    digest mismatch; the readiness hold moves simulation state and enters the server tick as a
    journaled input at milestone 4 (`SessionEvent::Ready { region }` or a `TickInput` field),
    `ClientInterest::ready` being the network's copy only.
  - *`app` moves `net`'s data in and out of the world between runs.* `StagedInbox` and
    `GatherState` are service resources and not world state.
  - Named and deferred: an erased row write and removal in the ECS (`World::insert_erased`,
    `World::remove_erased`, `World::spawn_erased`), which the upsert, the removal and milestone
    4's generic hook are written against; the packer and every byte encoding; the clock-sync
    estimator; the lag history's shape; the region-origin table; a `lactose-predict` build check
    that prediction-world systems read only replicated or derived components.
- What the first design review changed (2 blocking, 7 serious, 9 minor; `2b54eed` was the facade
  before it): the split into `net-api` and `net-host`; the upsert and the full-frame reload
  instead of a despawn step; `StagedFrame::moves`; `ErasedColumn::changed_since` in the ECS and
  the gather by stamp; `ConnectionHandles::{insert, clear}`; `StagedInbox::due`, the fold rule,
  the start tick and `#[must_use]`; the newest-ever-accepted rule; the packer's mirror and whole
  claimed entities; the exact sequence-lock orderings; the skip-then-`fork_range` strategy with
  its numbers; the retention rule; the quantisation caveats; `teleported: Tick`; the readiness
  hold as a journaled input; `JoinAccepted`, `OverlayRequest` and the reliable channel; the
  one-sided-registration rule and `TypeInfo::write_schema`; the `Mutex::get_mut` and resync
  corrections.
- What the second design review changed (1 blocking, 2 serious, 3 minor, three of them
  introduced by the first fix; `f398b98` was the facade before it): the fold tick, which had
  dropped every frame that arrived in time; the receiver rules and the resync sequencing;
  `StagedFrame::removed`; the full frame's fold; the gather's decision first and the mirror
  replaced; claims as spawns of a live key; failed entries logged and skipped; the wrapping
  generation.
- Implementation of `lactose-net-api` (milestone 1; the first review found 2 serious and 4 minor,
  the second 3 minor in documentation, applied at the merge). `StagingFrame::merge` applies the
  newer frame's structural entries to the older pending rows: a row of an entity it despawned, or
  of a component it removed, is dropped, and a row of an entity it moved is re-homed to the
  entity's new region. Of two rows for one (key, component), the row with the later tick wins,
  and on equal ticks the newer frame's. A full older frame stays full and keeps `structural`
  empty. So a frame not taken, merged with the next, equals the frame one gather over both
  windows produces. `finish` puts a frame in canonical order (region, key, component), with the
  newest tick winning, and rebuilds the arena, so equality of finished frames is equality of
  content; `StagedFrame` compares by content, not by arena layout. The gather forks over the
  kept chunks with one `OnceLock` cell per chunk, joined in chunk order, so the frame is
  independent of layout and worker count; it measured 0.46 ms median on 4 workers and 0.61 ms
  on one (release, 100k entities by 20 components, 4,000 changed rows), and a full gather of
  2M rows 190 to 215 ms. Tick order in `StagedInbox` and `push_row` wraps, matching the world's
  tick. `StagedFrame::push_row` (`#[must_use]`) refuses a row older than or equal to the one
  held, a row from a tick after the frame's, and a row of another length than the one held; the
  receiver checks each row's length against the registry before it pushes it, so a held row is
  overwritten in place and the arena never grows with the packets.
  `StagedInbox::oldest_after(tick)` is the tick of the oldest queued frame after `tick`, the
  first one `due(tick)` leaves out; `lactose-predict`'s `Behind` reads it. `StagedInbox::reset`
  empties the inbox and forgets its accepted tick: a re-join, whose ticks may lie before the old
  session's, resets the inbox of every client world it moves with `set_tick` ("built at, or
  `set_tick` to" above), the receiver restarts its newest staged tick, and frames of the old
  session not yet pushed are dropped, never pushed after the reset. A `Behind` or `Divergence`
  resync does not reset. `RegionRelevance::to_bundle` checks the overlay against the baseline
  whether it was carried (`Full`) or cached (`Digest`). The decision "current cursor, stale
  mark" is defensive: every epoch change resets the structural log too, so the public API never
  reaches it, and it is held by a unit test. `lactose-net-api` is listed under `[harness]` in
  `tools/xtask/ci-policy.toml`; its SOUR test replicates a scene with cooked baseline rows, a
  bound predicted spawn, untaken frames merged, a region unloaded and reloaded, and a claim and
  its release, asserts that every hook path ran, and records server hash, frame digest and
  client hash per frame.
- Implementation of `lactose-net-host` (milestone 1; four review rounds, 2026-10-18): Region
  leave (lactose-predict review round 4, N1): of the two options, lactose-net-host's packer
  sends tombstones, and the fold is unchanged. A region leaving a client's set is sent as
  `Irrelevant` stamped at T, and every entity of the client's set residing in it leaves with a
  tombstone at T. The tombstones release handles and interpolation slots on both ends, which
  nothing else does. When one step folds `Relevant` then `Irrelevant` into no load, the
  tombstone still takes out an entity the frames moved into the region. The packer names an
  entity of a region (spawn, row or move) only once the reliable channel has delivered that
  region's `RegionRelevance` and while the region is still relevant; a full frame's regions
  count as delivered. The receiver merges each region change, in arrival order, into the first
  frame it stages at or after the change's tick. When one frame would hold two changes of one
  region, it stages a frame holding only the changes before the second and drops the packet
  unacknowledged, so the fold sees an unload and then a load. A move between two named regions
  is sent as the move plus a whole resend, because the step may unload the old region first. A
  whole send is a spawn of every mirror component, a move to the entity's region, because the
  hook's upsert does not move a live entity, and a removal of every replicated component the
  mirror records as removed, because the upsert removes nothing and a removal not yet
  acknowledged when a move, a claim or a loss puts the entity back on the whole path would
  otherwise stay on the client until a full frame (review r1, B1). A claimed entity is sent as
  exact rows of every replicated component and the removals since its acknowledged tick in
  every packet, and the receiver checks a whole packet before it stages any of it, so a delta
  frame holding an exact row of an entity holds every replicated component the server's entity
  has at that tick. Re-entry while a tombstone is owed waits for the tombstone's
  acknowledgement and takes a new handle.
  - Tombstone causes (review r1, B2; an interface amendment of lactose-net-api under section
    20): `Tombstone` gains `cause: TombstoneCause`, `Destroyed` or `Left`. A destruction names
    the region the entity was destroyed in. An entity alive on the server that leaves the
    client's set gets a `Left` tombstone naming the region it resides in: the leaving region on
    a region leave, the region it moved into on a move into a region the packer may not name.
    The tombstone owed follows the entity (review r2, N1 and N2; review r3, N5): a later
    tombstone of the entity, `Left` or `Destroyed`, replaces an owed `Left` one, and an entity
    that owes a tombstone, re-entering or not, leaves again at every move with a `Left`
    tombstone naming the region it moved into, and enters that region if the packer names it,
    its whole send and move following the tombstone's acknowledgement; the acknowledgement of a
    packet carrying a replaced tombstone releases nothing. The invariant these rules keep: an
    owed `Left` tombstone names the region the server has the entity in, at every tick. A
    region leave names the region left, where the entity resides; a move out of the client's
    set names the region moved into; a move of an entity owing a tombstone, held (re-entering)
    or not, into a named region or an unnameable one, names the region moved into; a region
    named again moves nothing, and a resync starts the interest over; a destruction replaces it
    with a `Destroyed` tombstone. The model packer asserts the invariant every tick. The hook,
    in the replicated and the prediction world, skips a `Left` tombstone of an entity residing
    in the region the tombstone names (in the prediction world, one the frames also placed
    there: D122's addendum of 2026-10-18), which settles the entity: that region's unload is
    still to come, or the packer names the region and the entity enters again. Without the
    skip, a tombstone applied after the client loaded the region again despawned the entity the
    load placed, and the re-entry spawn restored only its replicated components, so the cooked
    unreplicated rows were lost until a full frame. The receiver keeps the key of each handle a
    staged `Left` tombstone released, until a spawn reuses the handle's slot or a full frame
    clears the mirror, and stages a later tombstone under that handle other than the one it
    staged; so an entity the hook kept for a `Left` tombstone, which the server destroys or
    moves to a region the client does not hold before it sees that tombstone acknowledged, is
    despawned (review r2, N1). This is a rule lactose-net's receiver keeps; the generation
    keeps the handle unambiguous. The review proposed skipping only when the region was loaded
    after the tombstone's tick, which needs the fold to keep a load tick per region; the rule
    taken needs nothing new, and review r2 found that neither rule is safe without the
    tombstone following the entity. In the case of lactose-predict review round 4, N1, the
    entity resides in the region it came from, so the tombstone still applies.
    `ClientInterest::leave` takes the `Tombstone` (review r1, M4).
  - `TickHeader::ack` is `Option<AckField>`: `None` before the sender has received anything,
    since a field always acknowledges its `latest` (review r1, S1). `AckField::received` builds
    the field one staged packet at a time, so its bits name only packets of the current lap
    (review r1, M8).
  - With these rules the modelled client converges to the server's relevant regions under
    churn, loss, reordering, duplication, region toggling, claims and resyncs, with a cooked
    region that leaves the client's set for short spells while its entities change rows, depart
    (destroyed, or moved to a region the packer does not name) wherever a tombstone of them
    reaches the client, and come back, every cooked entity the server has in that region
    keeping its unreplicated rows on the client unless its departure reached the client (the
    lane's sweep in fix round 3 of lactose-net-host: 0 failures in 199 seeds at 20 % loss,
    delays of 1 to 8 ticks and a lag of 6, and in 60 seeds at each of four other link settings;
    993 departures, 376 returns, and 206 returned entities checked with their cooked rows). The
    hook skips, as entries the world refuses, spawns and moves into a region the popping step
    folds into no load; these are expected under region toggling and settled by the region's
    own changes. Accepted costs: a claimed entity in a leaving region gets a `Left` tombstone,
    and so does a claimed entity that moves into a region the packer may not name yet (an
    object the player claimed crossing into an undelivered region, the player's entity crossing
    faster than the region's `RegionRelevance` is delivered); lactose-predict reconciles either
    as the entity's destruction, so the prediction world destroys it for about a round trip,
    until the packer names the region and the claimed re-entry spawn re-creates it from its
    replicated components (review r2, N3), and a claimed cooked entity in a region that flaps
    loses its unreplicated rows in the prediction world until a full frame. A cooked entity
    whose departure reached the client (a `Left` tombstone naming a region other than the one
    the client holds it in, staged and applied) comes back, when it returns to a region the
    packer names, by its re-entry spawn with its replicated components alone; its unreplicated
    cooked rows return with its region's next load or a full frame. That includes an entity
    re-entering under an owed `Left` tombstone that moves between two named regions before the
    server sees the tombstone acknowledged, which a client holding it in the old region
    despawns; one that moves out and back before the client stages its departure keeps them,
    since the tombstone owed names the region it came back to (review r3, N5). Open for
    lactose-net: a tombstone reaches the client only under a handle it holds, or one a staged
    `Left` tombstone released. An entity a region's load placed on the client (cooked or in the
    overlay) whose handle the client does not hold (the packer holds no record of it for that
    client, having never held it or having forgotten it on seeing its tombstone acknowledged,
    or the spawn under its current handle is not staged) stays on the client, if the server
    destroys it or moves it to a region the client does not hold, until the region unloads or a
    full frame. That includes a load whose state predates a tombstone the client staged first,
    since a datagram stamped later can overtake the region changes on the reliable channel. In
    the prediction world, a proxy a prediction system moved into a region the packer has not
    named was kept by the hook for a `Left` tombstone naming that region; closed by D122's
    addendum of 2026-10-18 (`StagedRegion`, the region each proxy resided in after the frames
    last placed it, restored by every rollback), which leaves only a region load's rows, before
    the packer names the region again, settled by where they reside, so one a prediction system
    moved into the region a later `Left` tombstone names is kept (`lactose-predict`'s accepted
    residual) (review r2, N1, prediction world). A tombstone that names the key while the
    entity's whole send is unacknowledged would close the case of a record whose handle the
    client lacks; the rest needs the packer to know what a region's load places. A load naming
    a key still live elsewhere on the client is refused. Rotations do not round-trip exactly;
    the rates are measurements (verification row 91), and nothing relies on a value being
    stable.
- Driven by: milestone 1, the `net-api` facade brief and its two design reviews (2026-10-10).

**D122. The `predict` facade: what sections 5.1, 7, 9.2, 9.4, 10, 11 and 22 left open** (§5.1, §5.3,
§6, §7, §9.2, §9.4, §10, §11, §16, §22, `lactose-predict`, `lactose-ecs`, `lactose-sim`,
`lactose-task`, `lactose-net-api`, `lactose-net-host`, `lactose-physics-api`)
- Why: the facade is written before its implementation so the client's `app`, `lactose-net`,
  presentation and the milestone 1 netcode spike build against the final surface; each choice below
  is one the sections did not settle, and each is a contract in `crates/predict/README.md`.
  - *`predict` owns the prediction `Simulation` and runs by value.* `Predictor::{step, reconcile,
    passes}` take the predictor and hand it back, as the simulation's runs do, because a run shares
    the world with jobs on other workers; a failure whose world survived (before anything ran, a
    step whose hook did not run, a re-simulation that stopped) hands it back inside `PredictError`
    with the ring trimmed to the world's tick, `None` after `Cancelled`. `new` refuses a world that
    is not `Prediction` or lacks a `StagedInbox`, and fixes whether the world has `Physics`; `step`
    refuses when that changed or when the hook did not run, which catches a `dyn StagedState`
    inserted over it; `resync` reinstalls the hook, the repair. Rules out a `&mut self` API over an
    `Option<Simulation>`, which could express a torn world only by poisoning, and a hook silently
    replaced or irreparably replaced.
  - *Frames are applied by the hook inside the tick; reconciliation runs between runs after the
    frame's steps.* `PredictionHook`, installed by `Predictor::new`, pops the frames due at its tick
    (section 9.2: staged state is applied at the input sync point and only there), applies every
    structural field as the replicated world's hook does without `RemoteSlot` so the prediction
    world holds every relevant entity as a proxy, writes each proxy's `Transform`, `Velocity` and
    `Teleported` as that tick's position, binds every predicted origin, keeps `ClaimedBy` and
    `StreamingAnchor` on the player's own entity (`LocalPlayer::entity`, held once in the
    predictor's record and replaced between runs by `set_local`; the hook itself holds nothing)
    before and after the frames, despawns a predicted spawn of the local player whose input tick the
    acknowledgement has passed, and records the claimed entities' facts; `reconcile` reads the
    record, never the inbox. Rules out a driver that writes rows between runs and a hook that cannot
    be replayed.
  - *A ring slot is the world snapshot after the tick, the physics snapshot beside it (or none,
    counted, if it failed), the `TickInput` that produced it, the frames popped at it (the proxies'
    per-tick history of section 10) and a record of every replicated component of every claimed
    entity as bytes, read through `World::get_erased`.* A frame's facts are compared at the slot of
    the frame's tick and nowhere else; a fact whose region that slot lacks is skipped, the region
    being the fact's or the one the predictor last knew the entity in. The predictor remembers the
    region of every entity the local player has claimed from its first fact or record until the
    server's tombstone or release fact for it, never dropping one for the ring's age and keeping
    them across a resync, so a claimed entity the client despawned too early is re-spawned by its
    next fact however long the server left it unchanged; the map is bounded by the server's live
    claims. A rollback restores the slot, writes the facts there, tells the physics what was
    corrected, re-takes the slot (keeping no physics snapshot when the slot had none, since the
    physics was not restored and a snapshot then would hold a later tick's solver state) and
    re-simulates to the present from the ring's inputs with the frames replayed, comparing again at
    every later tick a frame has facts for, in frame order. A call first finds the newest full frame
    it popped; every frame popped before it is from before the restart whatever its tick, and
    contributes no correction point, substitution or `TooOld`. The ring is a window of `depth`
    slots, the oldest the horizon; a frame older than it is a resync (section 9.4) unless it is from
    before the ring's restart. Rules out comparing against the live world, comparing at a later slot
    (one correction per frame for a round trip), a ring that confirmation must drain, and a map of
    known entities that the ring's age prunes.
  - *Corrections are written stamped.* A correction is a change of state, the server's, and a
    `Changed<T>` reader in the re-simulated ticks sees it once, so a derived component a prediction
    system maintains from a replicated one follows the correction; written without recording it
    never would (a cache from `Changed<Position>` stayed at the mispredicted value through thirty
    re-simulated ticks in the review's probe), and the build check lets prediction systems read
    derived components. This reverses, for this crate, D114's "a correction written without
    recording leaves them alone" and supersedes, for this crate, D119's "`lactose-predict` corrected
    the rows without recording the writes": `crates/physics-api/README.md` and the `corrected` doc
    say so, and D119 stands as history. `ColumnMut::write` without recording stays in the ECS for
    any other consumer. `physics_api::corrected` is still called with the written keys, the contract
    the backend lane was given and the one the sync's pending set serves whatever the writer's
    stamping; with stamped writes the sync's fresh mark after `restore` would see them regardless.
  - *Re-simulation does not share the catch-up cap.* A rollback's re-simulation completes to the
    present in the `reconcile` that detects it, bounded by the ring depth; it costs the client no
    ticks of lead while the depth times the per-tick cost `app` measured fits the frame
    re-simulation budget, which is what `set_depth` is for: `app` sizes the depth from that budget
    divided by the measured cost, under its own cap. `DEFAULT_DEPTH` is 60, a placeholder and not a
    sized value; with a depth `app` has not sized, a rollback to the oldest slot can overrun the
    frame, and the ticks the pacer then finds due are catch-up under the cap. Sharing the cap would
    cost lead on every correction: a correction's depth is about a round trip plus margin, more than
    four ticks at 100 ms, the convergence storm after a dynamic-body correction corrects on
    consecutive frames, and clock sync's three percent could not restore the lost lead (the review's
    probe: one tick lost per frame at 60 fps for any correction of four or more ticks). Sections 5.1
    and 11 are amended; `app` passes zero to `TickPacer::poll` until `lactose-task` drops the
    parameter; `TickBudget::behind` keeps its meaning, catch-up alone beyond the cap, a clock resync
    and never a world resync.
  - *Full precision means canonical bytes per field, no tolerance.* A fact is a claimed entity's
    presence, region, claim, a component's presence, or its bytes; fields compare over every ID'd
    field of the schema, scalar leaves by canonical bits. The same build on the same bytes gives the
    same bits, so a difference is a different input. Rapier's uncorrected solver state makes a
    corrected dynamic body differ again for a few ticks; those are counted as corrections, and a
    tolerance is a milestone 4 decision against the spike's baseline. `Divergence` is counts of
    entities and fields; a magnitude across mixed units means nothing and this crate computes no
    float.
  - *A substituted tick replaces the ring's sample and re-simulates from the tick before; every
    unsubstituted tick after a substituted one is repaired through `after_substitute` once a frame
    at or after it is processed, found by input tick since a frame spans several ticks;
    substitutions and repairs apply in ascending tick, are skipped at or before the ring's restart
    or when their frame was popped before the call's newest full frame, a repair whose preceding
    substitution was skipped is skipped too, and they are `TooOld` when the tick before them
    precedes the horizon.*
  - *A full frame is a rebuild and `resync` is a restart.* Both set `Ring::rebuilt_at`; while the
    ring holds that slot, a frame for an earlier tick is from before the restart: its facts and
    substitutions are skipped and its tick confirmed, checked before the horizon, so a resync is one
    resync and a join is one rebuild. Of several full frames in one call only the newest restarts
    the ring. The rebuild tick's own sample is lost and the local inputs between the full frame's
    tick and the restart are not in the rebuilt state, so the first frame at or after the restart
    corrects once. `resync` also reinstalls the hook and keeps the known regions. `app` builds the
    prediction world at the join tick plus its lead.
  - *The local player's entity is an explicit `LocalPlayer::entity`, replaced by `set_local`.*
    `StreamingAnchor` is derived and unreplicated, and the lowest claimed key is not reliably the
    player's (cooked ids sort above runtime ids). `JoinAccepted` should carry it, and a change at a
    re-join is a `net` control message (below).
  - *The build check of D121 is a pure function in `predict`, run at the prediction world's build
    through a check function `app` hands the builder.* It refuses any component a prediction-world
    system names, in its kernel or finalize table, that is persistent and not replicated (`OwnedBy`
    and `PredictedOrigin` among them), and any exclusive prediction-world system whose
    `SystemDescriptor::key` is not in `EXCLUSIVE_SYSTEMS`, the engine's exclusive systems that run
    there by system key (`sim::begin_tick`, `sim::apply_frame_regions`, `sim::apply_sessions`,
    `sim::apply_inputs`, `sim::apply_staged_state`, `sim::apply_region_policy`,
    `input::player_input_writer`, `physics_api::sync`, `physics_api::write_back`), since `&mut
    World` shows no table and a set name can be joined by any system; an engine crate that adds or
    renames one changes the list in the same commit; test-support scenes (physics-api's conformance
    `input_tick`) are not shipped and not listed. Resources are not judged: world resources are
    derived by `sim`'s rule; region resources are corrected only by relevance, a `net` item.
  - *Every cost the spike records is a value:* `Reconciled`, `Correction`, `Divergence` and
    `PredictionStats`; `app` measures time around `reconcile` and divides.
  - *The implementation lane starts only when what it is written against runs:* the four erased row
    methods of `lactose-ecs` below, `lactose-net-api`'s `StagedInbox`, and `lactose-input`'s
    `substitute`, `after_substitute`, `player_entity` and `PlayerInputApplier`. No typed fallback
    exists.
  - Named and deferred: `SimulationBuilder::check`, `JoinAccepted::entity`, `TickPacer::poll`
    without its parameter, forwarded inputs, a dynamic-body tolerance, per-tick region resources and
    a replicated `OwnedBy`, the visual blend, copy-on-write snapshots or a cap on the statics a
    prediction world holds as rows (the review measured a full-copy `World::snapshot` at 134 to 149
    µs and 2.43 MB with 10,000 statics as rows, over the 100 µs budget before physics).
- What the first design review changed (1 blocking, 6 serious, 9 minor; `a89817a` was the facade
  before it): the erased ECS precondition in place of a typed fallback; stamped corrections;
  re-simulation outside the cap; comparison at the frame's slot only; the repair rule by input tick;
  the restart rule before the horizon and for substitutions; `resync` as a restart; the anchor in a
  rebuild and after the frames; `set_local` and the lead at join; the inbox precondition and the
  hook-ran and physics-presence checks; the exclusive allowlist; the sketch's setups and hand-backs;
  the slot without physics; the dropped scalar error. What the second review changed (2 serious, 7
  minor; `cebd949`): the allowlist by system key in place of set names; the known regions bounded by
  the server's facts in place of the ring's age; the newest-full-frame-first rule; the skipped
  repair after a skipped substitution; the no-lead-cost condition and `DEFAULT_DEPTH` as a
  placeholder; physics-api's contract text; `resync` reinstalling the hook; one copy of `local`; the
  re-taken slot without physics.
- Implementation of the ECS and simulation preconditions (lane ecs-erased; the first review found
  3 minor, the second none): `World::{get_erased, insert_erased, remove_erased, spawn_erased}` in
  `lactose-ecs` and `SimulationBuilder::check` in `lactose-sim`. The erased methods share the typed
  paths' validation and index maintenance; a registered resource key is `InvalidData`;
  `insert_erased` writes only when the bytes differ, so an equal write stamps nothing; a
  placeholder in a reference field is refused by name ("placeholder reference in `<field>`"), where
  a typed write stores the empty reference, because erased bytes come from the wire or a recorded
  slot; a refused write, typed or erased, leaves the point unchanged (typed `insert` now checks the
  registry before the point moves). `check` may be called more than once; checks run in the order
  added at `build`, after the setup and registration functions and before any schedule is built or
  prepared, each given the world's registry and every system of the builder's kind in add-call
  order (sim's six input systems first, `sim::save_copy` last on a server); the first error fails
  the build as returned. `StageBuilder` has no public constructor, so a registration function adds
  only through the builders it is handed, which the order `check` sees relies on.
  `lactose_predict::check_prediction_reads` is still `todo!()`, so the tests use local check
  functions. Generic code (the erased writes, the reference walkers) trusts `FieldKind::EntityRef`:
  a type that declares that kind without being an `EntityRef` is read and rewritten as one.
- `TickPacer::poll` without its parameter (lane task-small): `poll(now)` counts catch-up alone
  under the per-frame cap, the test `catch_up_is_capped` replaces
  `catch_up_is_capped_and_shares_the_cap_with_resimulation`, and the timer-root sketches of
  `lactose-sim` and `lactose-predict` call it without the zero; the deferred item is closed.
- Driven by: milestone 1, the `predict` facade brief and its two design reviews (2026-10-10 and
  2026-10-11).
- Addendum (lane predict, 2026-10-18): `lactose-predict` is implemented behind the facade's
  surface, plus D124's `PredictionTolerance`, `Predictor::set_tolerance` and
  `PredictionStats::absorbed`.
  - Comparison: one private function, `compare` in `crates/predict/src/compare.rs`. Every field
    with an ID is compared by canonical bytes; `Scalar`-tagged leaves at any depth compare by
    canonical bits, with NaN folded and negative zero distinct. Full precision except a dynamic
    body's `Transform` and `Velocity` within `PredictionTolerance` (D124).
  - `Teleported` of a claimed entity is never recorded, never compared and never written by a
    correction. A corrected `Transform` reaches the backend as a placement, which the
    write-back reports as a client-side teleport while the server's flag is unchanged;
    comparing it would correct every correction again a frame later. Proxies' `Teleported` is
    still written by the hook from dequantised rows.
  - What a correction writes: `writes` in `crates/predict/src/fact.rs`. A fact's component is
    written where it differs, is absorbed, or is missing; an agreeing one is left as
    `insert_erased` would leave an equal value, so every fact at k is written in effect, the
    absorbed ones included.
  - The known region map learns only from facts, never from the ring's record, so an entity
    only the prediction world believes claimed is never re-spawned. Each full frame replaces it
    with its claimed spawns less its tombstones; resync keeps it until that frame (review round
    1, N3).
  - The hook records a move, removal, exact row or tombstone of an entity that is not live as a
    fact, which reconciliation keeps only for a claimed or known entity.
  - A release fact matches when the key is absent from slot T's record, which holds only
    claimed entities.
  - *The hook applies a claim change at once.* A delta frame's claimed spawn, and its release
    of a claimed entity, are recorded as facts and also applied in a predicted tick, as a full
    frame applies them. A claim inserts `ClaimedBy`, or spawns the entity claimed with the
    components a correction writes, never `Teleported` or a transient component. A claim of a
    live unclaimed entity into a region the world lacks is not applied by the hook: if slot T
    lacks the region too, the comparison skips the claim and the entity stays a proxy; if T
    holds it, the correction at T writes the claim and the move, and the entity leaves with the
    region when it unloads. A release removes `ClaimedBy` and upserts the components. The
    frame's later entries and the step's later frames then find the entity as the server has
    it. A re-simulated tick does not apply them again: the correction wrote the claim, at T or,
    for a fact kept there (next bullet), at the popped tick a, and a later fact (a tombstone, a
    move) may have changed the entity since. An entry the hook refuses is logged at warn in the
    predicted tick that popped its frame and at debug when a re-simulation replays it, so a
    rollback does not repeat the warning; a sender-defect row is skipped silently in a
    re-simulation. (Review round 1, B1; review round 2, N1 and N2; review round 5, N1 and N2;
    review round 6, N2.)
  - *Facts kept at the tick their region loads.* A fact that places a claimed entity in a
    region its comparison slot lacks (T, or the restart r for a band frame) while the popped
    tick a holds it (a claimed spawn or move by its region, or a removal or exact rows of an
    absent entity by its known region; app folds a frame's region changes into the step that
    pops it) is compared at slot a and kept with that slot while the ring holds it. Every later
    call compares it again, and every rollback that re-simulates a writes it, because a
    correction at T could not place the entity and a re-simulation never re-applies a claim
    change. A later fact about the entity, for a tick at or before its newest kept slot,
    follows it there, unless it places the entity in a region that slot lacks and its own
    popped tick holds; then it is kept at its own popped tick by the same rule, and the entity
    has kept facts at two ticks. A fact that follows is folded in, so the entity's kept facts
    stay one statement the slot can agree with: a claimed spawn, release or tombstone replaces
    the earlier facts; a move sets their region; rows replace a spawn's components, or earlier
    rows and removals; a removal drops a component; only a claimed spawn, release or tombstone
    follows a release or tombstone. Kept facts come first at their tick and are dropped by a
    full frame and by resync. What the tolerance absorbed of them counts once: a claimed spawn
    or rows folded in later count what they state, a move or removal folded in counts nothing
    again. A fact naming a region neither the slot it is compared at nor slot a holds is
    skipped and logged at warn, whether or not the entity has kept facts. That is a sender
    defect, or a region made irrelevant again before either slot was taken: frames popped in
    one step fold a Relevant then Irrelevant change into no load, and an irrelevant region's
    entities leave without tombstones. Its region is neither compared nor written: an absent
    entity is not spawned, a present one is not moved and stays where it was, in both worlds,
    until a full frame, and a claimed spawn's components are compared and written for an entity
    the slot records; a claim of a live unclaimed entity into such a region is not applied. A
    fact that follows kept facts is folded in without its region, so a rollback through the
    kept slot still places the entity: a move is dropped, and a claimed spawn takes the region
    the kept facts name, or is dropped after a kept release or tombstone. Accepted limits: the
    entity is placed at a, after step a; a fact for a tick before a writes an older server
    state at a; kept facts are bounded by the ring's depth times the entities kept; a kept
    release does not re-spawn the proxy when a rollback re-simulates from before a (the proxy
    is absent from re-simulated ticks a to a2 - 1, where a2 is the release frame's popped tick,
    and the replay respawns it at a2). Why: before this, a claimed spawn into such a region was
    lost by any rollback through a, a swap in one frame kept neither entity, a move into the
    region never happened, and a spawn the server destroyed before a stayed forever (review
    round 2, B1, present at 8a744fd and 8c50c50); without the fold, two kept facts disagreed
    and caused a correction at a in every call; without the region test on a followed slot, a
    second region change of a kept entity caused a correction at a in every call, growing to
    the ring's depth (review round 3, B1), and a followed fact into a region neither slot held
    did the same (round 3, S1); a followed fact naming such a region was folded into the kept
    statement, so the next rollback through the kept slot lost the entity (review round 4, S1).
  - *Band frames are reconciled at the restart slot.* A frame popped after the call's newest
    full frame with a tick before the ring's restart has its facts resolved and learned, its
    facts other than exact rows compared with the restart slot's record and written there as a
    correction with cause `Mismatch`, in frame order before the facts of a frame for that tick,
    and its exact rows dropped: the first later frame that carries the entity restates every
    component (section 9.4), while a tombstone, move, removal, claim or release is never
    restated, and a row written at the restart would be stale and corrected forward again.
    Frames popped before the newest full frame stay skipped whole, band substitutions too. This
    narrows "a fact is compared at the slot of the frame's tick and nowhere else" (review round
    1, B2).
  - *A claimed spawn and a delta frame's exact rows for one claimed entity are whole-entity
    statements.* A recorded component the statement does not name is a mismatch with no field
    and the correction removes it; `Teleported` and unrecorded components are outside the
    statement. The row rule rests on D121's "a claimed entity is whole in every packet that
    carries it" and the receiver staging a packet whole or not at all, named in predict's
    README as the sentence net-host's implementation holds and net-api's frame contract should
    carry, with the cost of a partial send stated (review round 1, S1).
  - *A replicated transient component is admitted by design and never reconciled.* The macro,
    the gather and the protocol hash admit `transient, replicated`; the prediction world's hook
    writes one to a proxy; a claimed entity's is never recorded, compared or corrected, because
    the next tick's sync point zeroes it before anything reads it and one computed against
    proxies would mismatch at every frame; its exact rows are skipped without a log. The record
    is every replicated persistent component of every claimed entity (review round 1, N2).
  - A rollback that fails part way still counts in `PredictionStats` the frames and corrections
    it made before the failure (review round 1, N5).
  - The SOUR scene records under a sequence number (after each step and each reconcile), since
    a correction changes the hash of an already-predicted tick; the harness protocol's
    `Record::tick` is documented as the record's position in the test's sequence (a simulation
    tick for a straight run). No architecture amendment.
  - D124 in predict: `PredictionTolerance` (`DEFAULT` 2e-3 m, 2e-3 per quaternion component,
    2e-2 m/s, 2e-2 rad/s), `Predictor::set_tolerance`, and `PredictionStats::absorbed: Absorbed
    { fields, translation, rotation, linear, angular }`, holding the maxima as canonical bits
    so the stats keep `Eq` and `Hash`. Each frame's facts count once in `absorbed`, at their
    last comparison.
  - Open, for review round 6's N3 (a sender defect only): the comparison warns on a malformed
    or unregistered component of a kept fact in every call while the ring holds its tick, and
    twice for any fact when popped.
  - Measured (release, Apple M1, test backend, load averages 8.70 15.57 15.74 before and after,
    two runs), for 50 claimed bodies:

    | Statics | World snapshot | Physics snapshot | Predicted tick | Re-simulated tick |
    |---|---|---|---|---|
    | 0 | 87 kB, 5.3–5.5 µs | 14.6 kB, 3.3–3.5 µs | 74 µs | 78–80 µs |
    | 1,000 | 390 kB, 28–29 µs | 306 kB, 49 µs | 193–210 µs | 221–291 µs |
    | 10,000 | 3.06 MB, 333–380 µs | 2.92 MB, 707–723 µs | 1.6–1.8 ms | 1.8–1.9 ms |

    The record is 14.4 kB in each case. A re-simulated tick costs about a predicted tick.
- Addendum (lane predict-proxy-region, 2026-10-18; fix rounds 1 and 2, 2026-10-24): *Where the
  frames left each proxy is a column.* The hook kept a proxy a prediction system had moved,
  through `Commands::move_to_region`, into a region the server could not name, for the `Left`
  tombstone naming that region, because its rule read where the proxy resides (D121's
  implementation addendum, review r2 of `lactose-net-host`, N1, prediction world). Of the
  options, (a) is taken: `StagedRegion`, a `derived` component of `lactose-predict` whose
  `region` is private and read through `StagedRegion::region`, registered through
  `lactose_predict::register_types` and required by `Predictor::new` (`NotFound` otherwise),
  records the region each proxy resided in after the staged frames last placed it. The hook
  writes it, in a predicted tick and a replay alike: a proxy is spawned with it among its
  components (the spawn's region, so the row is born in its final archetype), and it is
  rewritten after an upsert, a frame's move and a release with where the entry left the proxy,
  `World::region_of` after the attempt: the entry's region, or the region the proxy stayed in
  when the world lacks the entry's (the step's fold took that region's `Relevant` and
  `Irrelevant` together). The region it stayed in, not the entry's: the `Left` tombstone the
  server owes for the leave names the region the server has the entity in, so a later `Left`
  naming where the proxy stayed means the server moved the entity back there while owing one,
  and the proxy is that region's to settle, its unreplicated rows kept; recording the entry's
  region despawned such a proxy where the server has it and lost a cooked row's unreplicated
  components to the re-entry spawn (review r1 of this change, S1). A correction of a release
  rewrites it the same way, and also moves the entity where the releasing spawn has it, as the
  hook's predicted-tick release did: the move holds the entity where the server released it
  through the re-simulated ticks before the releasing frame is re-popped, so a region change
  replayed between takes it along, and that frame's upsert restates it there, since a replay
  never re-applies the claim change itself. It is never written to a claimed entity, whose
  region is predicted by its own kernels and reconciled by facts. The tombstone rule skips a
  `Left` tombstone only when the entity resides in the region it names and resided there after
  the frames last placed it; a proxy a prediction system moved into that region is despawned,
  as the replicated world despawns its copy. A proxy no frame has placed (a region load's row
  until the server names the region) has no `StagedRegion` and is settled by where it resides,
  as before. Cost: eight bytes per proxy per slot in `SlotBytes::world`; per frame, one read
  and a write when it differs per proxy upsert, move and release, one read per `Left` tombstone
  of a live proxy, and nothing per rollback, since the column rides in the snapshot; measured
  with the review's probe (4,000 proxies in one frame, release profile, medians of seven runs,
  load averages 2 to 18), the spawn step 2.3 ms before the change and 2.9 ms spawned with the
  placement (7.3 ms when it was inserted after the spawn), the upsert step 2.1 to 2.5 ms, a
  move of every proxy into another region 1.4 to 2.2 ms, a `Left` of every proxy skipped 0.82
  to 1.0 ms and despawning 1.5 to 1.6 ms. D126 is unchanged: the record is a row, and the
  hook's service resource holds nothing new. Section 9.4's comparison is unchanged: a derived
  component is not in the record. Rules out refusing a prediction-world move of an unclaimed
  entity at command apply (the ECS's, a dropped command the game could not see, and a game may
  move a proxy the server will confirm a round trip later), reverting a prediction system's
  move from the structural log (hook-local, and a restore clears the log, so a replay would
  differ from the first run), and stamping a region load's rows at their load (an archetype
  change per loaded row once per load, for the one case left open: a row a region's reload
  placed while its earlier `Left` tombstone is still owed, the region named again before the
  server sees that tombstone acknowledged, within about a round trip of the leave and longer
  when a packet carrying it is lost, moved by a prediction system into a region the server then
  moves the entity into and cannot name, within that window; a kick the local player's input
  drives, the shipped kind, cannot reach it without a lost packet; with one, or with a move the
  server makes of its own within the window, it can). No architecture amendment. Held by
  `tests/hook.rs` (a `[server, prediction]` kernel's kick on an input edge, the kicked proxy
  despawned by the `Left` naming the region while a frame-placed one is kept, hash for hash
  after a rollback through it; the fallback; a frame's move the world refused leaving a cooked
  row placed where it stayed, kept with its `Diary` by the `Left` naming that region through
  the re-entry spawn, and a proxy a prediction system kicked before the refused move placed in
  the kicked-into region and kept by the `Left` naming it (review r2 of this change, m1: the
  rule "place only on a successful move" fails it); the placement through spawn, move, upsert
  and release and its correction; the release's correction holding the released entity where
  the server released it through a re-simulated unload of that region, hash for hash with a run
  that had the release in time) and `tests/check.rs` (the registry refusal).
- Addendum (lane predict-claim-replay, 2026-10-24; fix rounds 1 and 2, 2026-10-24): *A repeated
  substitution report is skipped, so no later rollback loses a reconciled claim change.* Review
  r2 of the proxy region found (P1) that a rollback in a later call, to a slot before a claim
  change an earlier call reconciled, loses the change. A re-simulated tick never re-applies a
  claim or release (the hook, item 2), and only kept facts are written again by later
  rollbacks. A lost claim heals at the entity's next exact rows. A lost release does not: the
  entity stays claimed, and the server's proxy rows of it are skipped as a sender's defect
  until a full frame. The trigger is a substitution reported again in a later frame, which
  rolled back to its tick again. Decided: (a) `lactose-predict` skips a repeated report, with
  no point, no count and no repair armed again. A repeat is a tick a call already acted on as
  substituted, in an earlier frame of the same call or in an earlier call. The predictor keeps
  those ticks in its own state, not in the ring, together with the newest restart (a full
  frame's or `resync`'s), at or before which every substitution and repair is skipped. Each is
  remembered while the ring holds its slot or for ten seconds of ticks after it (a private
  constant, `10 * TICK_RATE_HZ`), whichever is longer; a full frame and `resync` forget the
  ticks, since their restart covers them. The check runs before the horizon check, so a repeat
  whose slots have left the ring is skipped, not `TooOld`. The window does not depend on the
  depth, which `app` sizes by CPU (D122): the sender repeats a substitution until it sees
  acknowledged a packet that carried it, and the client acknowledges every packet it stages, so
  the repeats end about a round trip plus the client's send interval after the first, later
  only while every packet from the client is lost. It costs one `Tick` per substitution in the
  window. (b) net-api states when a substitution is reported: in the first frame accepted at or
  after its tick (unless a full frame at or after it comes first, or the frame holds region
  changes alone), and possibly repeated until the server sees a packet carrying it
  acknowledged. With frames accepted in ascending tick, every correction point a later call can
  make restores a slot at or after every claim change an earlier call reconciled: a first
  report (every earlier frame that carries an entity fact is for a tick before it), a repair
  (due with the first frame at or after its tick), a re-substitution (below; in the frame that
  first reports the tick before it, whose point is older), a mismatch at a later frame's tick,
  a band fact at the restart, and a kept fact (written again by every rollback). So (a) and (b)
  close P1 without keeping claim facts at their slots. A sender that breaks (b) by reporting t
  − 1 after t: the repair of t that the late report arms falls on a tick already substituted,
  so it substitutes t again, continuing t − 1's substitute, with cause `Substituted`, and arms
  the repair of t + 1; the world ends as the server's inputs run, and the next repeat of t is
  skipped. Rejected: keeping every claim-changing fact at its slot and writing it at every
  rollback; larger, and needed only if (b) cannot be promised. Recognising a repeat by (b)
  itself (t in a frame after one at or after t); it drops a sender's late first reports, which
  existing ring tests use to drive rollbacks. Marking the ring's sample and refusing a local
  sample marked substituted in `step`; the ring forgets the mark when it trims, and `step`'s
  contract stays as it was. Residual limit: a repeat later than ten seconds after its tick,
  once its slot has left the ring, reads as a first report and is `TooOld`, a resync, never a
  rollback. So is a repair or first report due only once its previous slot has left the ring,
  as any frame older than the ring is. Held by tests/substitution.rs: q1, q2 and q4 under (b);
  a repeat within and across calls counted once; a repeat past its previous tick's slot, past
  its own slot, and past a full frame's restart slot skipped; a repeat at the default depth
  skipped up to ten seconds of ticks after its tick and `TooOld` one tick later; a repeat at a
  depth above the window skipped later than the window while the ring holds its slot; a
  repaired tick first reported after a frame of region changes alone, across calls and in one
  call; t − 1 reported after t, with and without the repair of t + 1 made in a call between; a
  substitution at or before a resync's restart skipped, after the restart's slot left the ring
  too. The review's original q1 and q2, first reported in frame 17 after the claim's frame 14
  was reconciled, break (b) and are the shape it excludes.
- Addendum (lane predict-repair-skip, 2026-10-24; fix rounds 1 and 2, 2026-10-24): *A
  substitution or repair whose replacement equals the ring's sample byte for byte is no
  correction point.* Review r2 of the repeated report noted (item 5) that such a replacement
  cost a re-simulation, and a resync past the ring, while changing nothing. Examples are the
  substitute of `moving(1)` with no action held, or a repair whose edges already match the
  substitute before it. Decided: `lactose-predict` compares the replacement's sample bytes with
  the ring's, and an equal one makes no point. Nothing is restored or re-simulated on its
  account, and `Reconciled` reports no correction for it. Slot *t* already ran that sample, so
  the replacement is no reason to roll back; a fact the tolerance absorbed stays absorbed, as
  without it (a rollback from *t* − 1 would write every fact at *t* − 1, the absorbed ones
  included, D124). A rollback from another point re-simulates the tick with its unchanged
  sample. The tick is still acted on. A first report is counted in
  `PredictionStats::substitutions` and kept among the substitutions acted on, so a repeat is
  skipped. It arms the repair after it. The slot's `PlayerSample::substituted` mark is written.
  That mark changes no tick by a rule now stated in `lactose-sim` (the `InputApplier` and
  `PlayerSample::substituted` docs and its README): of the entry, what `apply` writes depends
  on `sample.sample` and `sample.input_tick` alone, never on `sample.substituted`, nor on state
  the applier keeps between calls; the mark is the journal's. A later replacement of the same
  tick is judged by its own bytes: a re-substitution once the tick before it changed, or a
  repair armed again. Past the ring, equality is not known: the sample of *t* − 1 left with its
  slot and the predictor keeps none past it. The client's redundancy window (eight ticks) is
  `net`'s and the packet record is `net-host`'s, outside the boundary. So a substitution or
  repair whose *t* − 1 is before the horizon is `TooOld` whatever its bytes, as before, and the
  review's s3 shape still resyncs. Rejected: remembering, beside each substitution acted on,
  the substitute it wrote, so that a repair due after its previous slot left the ring could be
  judged. It would decide a single tick at the horizon, the one whose oldest slot is the
  substituted tick itself, at the cost of new state. In the ring, a repeat whose previous slot
  is unchanged now equals what the first report wrote, so q1, q2, q4 and the repeat tests whose
  previous slot the ring holds hold the skip by the substitutions count alone. A repeat whose
  previous slot has left the ring fails without the skip on a `TooOld` resync. The
  depth-above-the-window test, which pops its repeat when the ring's oldest slot is the
  substituted tick, is the one that review r2's M16 (forgetting by the window alone) fails, on
  a `TooOld` resync. Tests that forced a rollback with a substitution by the sample the player
  sent anyway now change the sample's yaw alone, which no test system reads. Held by
  tests/substitution.rs: an equal substitution and an equal repair re-simulate nothing
  (`Reconciled::resimulated` and `PredictionStats::ticks_resimulated`), the hash is unchanged
  and equal to a run of the server's inputs, and the substitution is counted once with its
  repeat skipped; an equal substitution is substituted again once the tick before it changes;
  an equal repair past the ring is `TooOld` with nothing changed; the applier writes the same
  world for samples marked substituted as unmarked. Held by tests/physics.rs: an equal
  substitution at the tick after an absorbed fact leaves it absorbed, nothing pushed. Also held
  by tests/ring.rs and the two rollback tests of tests/hook.rs.

**D123. A third-party crate is built from a patched copy only under `vendor/`, by one rule
for every crate, checked by `cargo xtask vendor`** (§8.2, §8.3, §9.1, §16, §20,
`crate-tiers.toml`, `deny.toml`, `.gitattributes`, `docs/agents.md`, `tools/xtask`)
- Why: the Rapier backend needed one route moved from the platform library to `libm` (the
  angular joint limit's `sin_cos` in `joint_constraint_helper.rs`, six changed lines) and no
  document said whether a boundary crate may be patched, so the lane vendored the crate and
  proposed a rule. Patching is admitted because the alternative, refusing `Joint::limited`,
  drops a feature `anim`'s ragdoll needs for a six-line fix, and a git fork would move source
  out of the repository and past `deny.toml`'s `unknown-git = "deny"`.
  - *One mechanism, every crate.* `[patch.crates-io]` applies to every user of the crate in
    the workspace, inside the boundary or not, so the mechanism and its check are
    workspace-wide; admission differs: inside the boundary a patch fixes a section 8.2 route
    and is reviewed as a determinism review, like a new allowlist name; elsewhere it fixes a
    defect that blocks a milestone criterion; never a feature. A crate is patched at one
    version only, and no `[patch]`, `[source]` or `paths` setting lives anywhere but the root
    manifest, since cargo honours one in `.cargo/config.toml` silently.
  - *Fifty changed lines, comments included; never the manifest records; a build script if
    it must; no `unsafe`; a notice on every change.* The cap the lane brief used; it
    separates a fix from a fork. The sign of zero in SIMD `min` and `max` (about 26 sites
    over rapier, parry, simba and wide) is what it excludes, and that stays a verification
    item for SOUR's architecture mode, not a patch. `Cargo.toml`, `Cargo.toml.orig`,
    `Cargo.lock` and `.cargo_vcs_info.json` stay upstream's so the version, features,
    dependencies and closure the allowlist review saw do not move; a build script may be
    patched because `libm` selects its paths in `configure.rs` and cannot be refused, and
    such a patch is reviewed as a change to what every target compiles. The `LACTOSE patch:`
    comment is the notice Apache-2.0 section 4(b) asks of a modified file, and counting it
    keeps the cap the diff's line count.
  - *The record is what `cargo vendor` writes plus a patch file, and the check re-derives
    it.* `.cargo-checksum.json` carries every upstream file's sha256 and the archive's, in
    the format cargo itself reads; the patch is a unified diff `git apply` consumes. Offline
    the check reverses the patch on a copy, hashes and compares; that proves the copy against
    its record only, since a rewritten hash in the record passes it, so online the check
    re-derives the record from the crates.io archive with `cargo vendor` from a shadow
    manifest and requires equality. Rules out a diff quoted in prose (the lane's README), a
    checksum in prose, and a tool that applies patches at build time (cargo has no hook; the
    tree must exist before `cargo metadata`).
  - *`cargo-deny` sees the name but not the advisories.* Probed on cargo-deny 0.20.2: `bans`,
    `licenses` and `sources` match a patched crate by name and version; `advisories` skips it
    as a path source (`smallvec` 1.6.0, RUSTSEC-2021-0003: reported from the registry, silent
    when vendored and patched). The check runs `cargo deny check advisories` over the same
    shadow manifest, pinned as the root `[workspace.dependencies]` entry pins it and resolved
    against a copy of the workspace lock, and its exit status decides.
  - *The build ID hashes the vendored files.* A patched crate's `Cargo.lock` entry has
    neither `source` nor `checksum`, so section 9.1 hashes the vendored directory as it
    hashes the boundary crates' sources: that names what the binary compiled whether or not
    the check ran, where an archive checksum plus a patch would stay equal for a tampered
    record until the online step caught it. `.gitattributes` marks `vendor/**` `-text` so a
    Windows checkout hashes the same bytes.
  - *A dependency, not a member.* Cargo does not make a patch path a member, but
    `exclude = ["vendor"]` states it, so no workspace lint, format or test runs over the copy
    and `[profile.dev.package."*"]` applies as to the registry build. Cargo caps no lints on a
    path source, so the copy's own warnings show in a clippy run; `-D warnings` reaches the
    selected packages only, so they fail nothing.
  - *Reported upstream by the owner, dropped at the first bump that carries it.* A patch
    nobody reports is a fork by instalments. Rapier's master still called the inherent
    `sin_cos` on 2026-10-11.
  - Rules out: a git fork; a patch over the cap; a patch to a manifest record; a vendored
    copy with no patch; prose as the record; a per-boundary mechanism; a patch declared
    anywhere but the root manifest.
- What the proposal's review changed (0 blocking, 3 serious, 5 minor, 2 process): the shadow
  manifest's `[workspace]` table, pinning and command, and cargo-deny's exit status as the
  verdict; the online re-derivation of the record; cargo configuration files and non-member
  path packages outside `vendor/` as findings; the one-version rule and `package` keys; the
  determinism review in the binding text; the file list in place of "under `src/`"; the
  notice; the row 83 replacement; the check as its own lane before Rapier; the owner files
  the upstream report.
- Driven by: the `physics-rapier` lane (2026-10-10), its report's proposed rule and the review
  brief's vendored-patch item; the planner's and the reviewer's probes (2026-10-11).
- Addendum (lane physics-rapier S5, 2026-10-18): the rapier3d-f64 patch carries a second
  change, admitted as a defect blocking the milestone 1 physics criteria on pools above one
  thread: the broad phase's deferred optimisation runs on the stepping thread (two files,
  sixteen changed lines in all; D124's S5 addendum).
- Replaced: nothing stated; the lane brief's "prefer the patch if it is under fifty lines,
  else refuse".
- What the check's two reviews changed (round 1: 1 blocking, 4 serious, 4 minor; round 2:
  2 serious, 4 minor). Cargo reads nothing the check does not: an `include` key in a cargo
  configuration file, a cargo configuration file or `.cargo` directory committed as a
  symbolic link, one git tracks under a directory the file walk skips, a config alias that
  passes `--config` or `-Z`, any `--config` in a workflow or script, and a line that sets
  `CARGO_HOME` are findings (`cargo xtask boundary` refuses the `include` key and the link
  too). git is the authority on what a patch touches (`git apply --numstat`); a hunk git
  places at an offset or with fuzz is refused in both directions, and the record with the
  patch applied forward must equal the copy byte for byte. The graph is read with every
  feature on. Nothing lives directly under `vendor/` but the copies, their patches and
  `README.md`. An added line holds at most 200 characters and none of `unsafe`,
  `no_mangle`, `export_name`, `link_section`, `link_name`, `naked`, `asm`, `global_asm`,
  `naked_asm`, `include`, `include_str` or `include_bytes` as a whole identifier, with or
  without `!`; a hunk's added lines hold no `path` attribute and no out-of-line `mod name;`.
  A patch never touches a file that holds `unsafe`, before or after it, so no added line
  sits inside an upstream `unsafe` block. A patch may change a build script but never
  create one (`build.rs`, or what the manifest's `package.build` names). A token scan cannot
  see unsafe code reached through macros the crate already has, or through a build
  script's output; review is what covers those.

**D124. The physics solver holds state the rows do not carry: reconciliation compares a
dynamic body's solver-written rows within a tolerance that gates the rollback, `Teleported`
of a claimed entity is never compared, an empty solver is a fresh solver, and a journal
checkpoint carries the physics snapshot** (§1, §2, §9.4, §10, §15.5, §16, §22,
`lactose-predict`, `lactose-physics-api`, `lactose-physics-rapier`, `lactose-sim`)
- Why: the client's prediction world is not bit-equal to the server for a dynamic body
  however good the inputs, and D122's "no tolerance" would correct what is not a
  misprediction and then correct its own corrections. The source is not, in the scenes
  prediction meets, the far-body and arena history of D119 (a capsule on static geometry,
  one pushing a crate, one bumping a stack, one pressing crates against a wall and fifty
  thrown interacting bodies were bit-equal with far bodies awake throughout; the 150-body
  pile and a solver that has freed its slots were not); it is the solver state the rows do
  not carry, warm starts, manifolds and sleep, which the client's solver reaches by another
  path after a correction, a claim in contact and a rebuild. The planner's and the
  reviewers' probes (`docs/verification.md`) bound it: after a correction a body on static
  geometry or pushing one crate differs by up to 7.5e-4 m for as long as it is in contact,
  and bodies in contact with each other by whole outcomes; a fresh solver against the
  continued one by 1.5 mm to 1.6 m; at 20 Hz a bit-exact rule costs 8 to 200 rollbacks per
  misprediction and the tolerance one, or 7 to 16 after a misprediction while a stack of
  claimed crates moves and 22 to 35 after a claim mid-bump.
  - *The backend keeps its history dependence.* Canonical results per island need Rapier
    to solve islands separately in a canonical order, which the pinned version cannot and
    no fifty-line patch adds (D123), and no solve order carries solver state across a
    correction, a claim or a rebuild; a rebuild every step discards exactly that state at
    1.3 ms a step plus a cold-contact step (D119). Rules out canonicalisation in
    `physics-rapier`, a second engine and a physics world per island.
  - *A tolerance on the solver-written rows of a dynamic body gates the rollback; the
    rollback is D122's.* `Transform` and `Velocity` of a claimed entity whose `RigidBody`
    is `Dynamic` at the compared slot or the one before (the compared slot alone when the
    record has no earlier one) agree by canonical bytes or, failing that, when each scalar
    leaf is within `PredictionTolerance` (2e-3 m, 2e-3 per quaternion component, 2e-2 m/s
    and 2e-2 rad/s by default; `app` sets them through `Predictor::set_tolerance`). The
    measured margins over the largest absorbed residual are 80 times for a lone body, 2.7
    for a body pushing one crate, 1.7 and 1.8 for a rolled ball, 1.05 for a crate claimed
    mid-push and none for a moving stack, so the defaults bound what is corrected rather
    than guarantee an absorbed residual; a residual at the margin costs one correction, not
    a storm, while the next frames fall below it, which every single-contact case did; the
    scalar decision re-measures the defaults and the spike doubles one whose single-contact
    absorbed maximum exceeds half of it, a condition the probes already meet for translation
    and rotation, so those two are expected to go to 4e-3 (a pixel at five metres on a 1440p
    display at 60 degrees of view, and 4 mm at the rim of a body of 0.5 m radius); the owner
    kept 2e-3 so that the spike measures the shipped path first. Every other field,
    kinematic and fixed bodies' rows included, agrees by canonical bytes only, and a NaN
    leaf agrees with an equal NaN and nothing else. A frame makes a correction point when
    any fact does not agree, and the rollback then writes every fact at *k*, the absorbed
    ones included, as D122 says: writing them is what converges (a moving stack 7 to 16
    corrections against 18 to 34 when only mismatching components were written, a derived
    integer 1 against 72 to 83). Rules out a tolerance on every field, a tolerance on
    discrete fields, a rollback that leaves absorbed facts as predicted, an authority-only
    rule that applies physics facts without comparing them, and a quantised comparison grid.
  - *`Teleported` of a claimed entity is never recorded, compared or corrected.* It is the
    client's own no-interpolate flag: `physics-rapier` reports a body whose transform was
    written as `teleported` and the write-back sets the tick, so a correction's placement
    set it on the client alone and every corrected `Transform` was a second correction one
    frame later; no boundary system reads it. A defect of D122 found by reading. A proxy's
    `Teleported` is still written by the hook as its position for the tick.
  - *A replicated field derived from a solver-written value compares by bytes and is
    corrected; a game keeps such state integer.* The correction converges because the
    rollback writes every fact at *k*; a derived replicated scalar would mismatch on every
    frame while a contact lasts. The build check cannot see it, so section 9.4 states it.
  - *The spike records what the tolerance absorbed and claims a body in contact.*
    `PredictionStats::absorbed` holds the largest absorbed difference per kind as canonical
    bits and the count of absorbed fields, so milestone 4 re-sets the defaults from
    measurement; the spike runs the character as a dynamic capsule and as a kinematic body
    (a kinematic body and its queries were bit-exact under every history), its fifty
    claimed bodies thrown and interacting, and a claim of a crate being pushed and of a
    stack being bumped, the case that storms.
  - *Claimed dynamic bodies in contact with each other are corrected every few frames
    until they settle, under any rule.* A three-crate stack was corrected 7 to 16 times in
    200 frames after a misprediction while it moved, 22 to 35 times in 167 frames when
    claimed mid-bump, and once when corrected or claimed at rest; the divergence is
    physical, so no tolerance holds it and no canonical solve would either. The lever is
    the claim: `net`'s policy at milestone 4 claims a thrown object with its throw, releases
    it once it rests or touches an unclaimed body, and never claims a body in contact with
    another dynamic one.
  - *An empty solver is a fresh solver.* `sim`'s in-place reload and a client's full-frame
    rebuild unload and load every region in one frame, which the sync sees as `Despawned`
    then `Spawned` per key and leaves untouched, so the solver kept its whole state, the
    reloaded world equalled the untouched twin and not a fresh process (a stack mid-bump by
    3.9e-3 to 1.1e-2 m, a 75-body pile with joints across two regions by 1.24 to 1.40 m),
    and section 15.5's first test did not hold with physics (D57 intended both sides equal);
    the handle rows were lost besides. `physics-api` keeps the bytes the backend wrote at
    `setup`; a sync whose structural log since its last pass, the pending entries a restore
    carried included, despawned every body the solver held removes them all, restores those
    bytes and creates from the rows by a full diff in ascending key order; a sync whose
    removals leave the solver empty restores the bytes and makes the next sync a full diff;
    a `Spawned` entry for a key the bookkeeping holds re-inserts its handle row. Measured
    through the sync bit-equal to the fresh process on the one-frame and the two-frame path,
    the stack and the pile with its joints. D119's "never clears the solver" narrows to a
    solver whose log kept a body. Rules out amending section 15.5's first test to a
    tolerance, and a trigger on the solver being empty after a sync alone, which the
    one-frame path never reaches.
  - *A journal checkpoint carries the physics snapshot.* A checkpoint that drops solver
    state replays equal only until the first contact, since the replay's solver is fresh
    (1.5 mm to 1.6 m against the continued one); the milestone 4 replay criterion is met
    from a checkpoint that restores the snapshot after the regions and before the first
    step, or from a session's start. `PhysicsSnapshot` carries an `Arc<()>` identity
    compared by pointer, for the ring, and `sim` cannot name `physics-api`, so
    `journal::Journal` gains `services`, keyed by the xxh64 of a service's declared name
    (never a `TypeId`) to opaque bytes `app` fills and hands back, and `physics-api` gains
    the byte form, carrying a format version, the backend's identity (name, Rapier version,
    the D123 patch set's hash), the `PhysicsConfig`, the tick, the backend's bytes and the
    bookkeeping, and its restore into a fresh `Physics` at the checkpoint's tick, which
    refuses a mismatch with `InvalidData` and rebuilds the handle rows: the journal tooling
    lane's, sized at the milestone 1 scale first. `sim` never reads the bytes and the
    journal is not hashed state.
  - *SOUR needs nothing.* Its modes vary threads, layout and schedule under one row
    history, which is where bit equality holds and what `tests/determinism.rs` shows; the
    sign-of-zero item and the snapshot-hash item stand as they are.
  - *Risk, not this decision's:* on a four-thread pool a small scene stepped in 39 ms at worst,
    most 1,800-tick runs took 20 to 100 ms and 41 of 300 took 0.4 to 4.4 s, against 19 to 30 ms
    on one thread (whose own worst run was 319 ms and worst step 14.5 ms), and it once hung in
    Rapier's deferred broad-phase optimisation; the D123 patch (second hunk) runs that pass on
    the stepping thread, and `crates/physics-rapier/tests/pool.rs` steps a small scene, under
    the narrow phase's 64-pair broadcast threshold, with every other pool thread held.
  - Named and deferred: the defaults re-set at milestone 1 (scalar) and 4 (spike); `net`'s
    claim policy; the snapshot's byte form, `services` and their size; the full diff's cost
    on a server-sized reload.
- Driven by: the D119 History addendum, the planner's probes and the proposal's three design
  reviews, whose probes supplied the claim-start, in-contact, derived-field, fresh-load,
  far-awake and through-the-sync reload measurements and the candidate trigger; accepted by
  the owner with the defaults kept at 2e-3/2e-3/2e-2/2e-2 and the spike deciding any doubling
  (`docs/proposals/physics-history-reconciliation.md`, 2026-10-11).
- Addendum (lane physics-rapier S5, 2026-10-18): S5 closed. The four-thread hang was Rapier's
  deferred broad-phase optimisation. The stepping thread, a pool worker, queued it with
  `rayon::spawn` and joined it later in the step with a blocking `mpsc::recv`, a wait outside
  rayon. rayon tries to wake a thread for a job a pool thread pushes to its own deque but does
  not guarantee it; it relies on the pushing thread to pop the job itself, which a thread
  blocked in `recv` never does. The step hung with every other thread asleep and the job
  stealable: once in the D124 review; in the S5 review's five-scene probe, in 4 of 9 unpatched
  runs and in 4 of 12 unpatched processes of its walk scene on six two-thread pools in a row
  (load 1.4-16; at load 33-41 the same probe did not hang in 9); and every time with every
  other pool thread held (`crates/physics-rapier/tests/pool.rs`, which fails in 20 s
  unpatched). A second D123 hunk runs the pass on the stepping thread. It is in
  `BroadPhaseBvh::take_deferred_optimize`, because `solve.rs` holds `unsafe`. The patched build
  hung in none of ten runs of the five-scene probe. Reports and snapshot bytes for thirteen
  scenes on one, two and four threads equal the unpatched one-thread build's. The step never
  waits on work that needs a pool thread to be woken outside rayon's guarantee. Its waits are
  rayon's own, which run other work meanwhile and wake every thread they wait on, or the staged
  solver's spin on a batch another thread is already running. It still uses every thread of the
  pool, because the narrow phase broadcasts above 64 updating contact pairs. So the solver pool
  must be the backend's alone: no job on it may block outside rayon, and it must not be built
  with `use_current_thread`. On that condition the prediction world's pool need not stay at one
  thread, and the spike's step watchdog is not needed for this hang. The D124 review's
  four-thread tails (41 of 300 runs at 0.4-4.4 s) did not recur as a four-thread effect:
  patched, at load 4-10, runs of 400 ms or more were 2 of 600 on four threads and 6 of 600 on
  one, and the D124 review's own binary gave 0 of 600 runs from 100 ms at load 5. They are not
  attributed.
- Addendum (lane physics-api D124, 2026-10-18): implemented in physics-api (b5634dd, fix round
  b07339b). `setup` keeps the backend's snapshot of its empty world and fails as that snapshot
  fails. A sync whose log since its last pass despawns every body the solver held removes them
  all in ascending key order, restores those bytes and runs the full diff; that log includes
  the pending entries a restore carried, and on a stale cursor it is the log retained in the
  epoch since the pass. A sync whose removals leave the solver empty restores the bytes and
  sets `diff_all`. A `Spawned` entry, and the full diff, write back the handle row of a key the
  bookkeeping holds. When the sync's cursor is stale (`set_tick`, a world restore without a
  physics restore, a whole-world load, the 2^30 rebase), its reload test reads the log the
  world retains in the epoch that began after its last pass, and a physics snapshot taken then
  carries that log. So a client's re-join (`set_tick`, then the full frame) and a rollback to a
  slot taken after `set_tick` get a fresh solver, and the full diff writes back the
  `BodyHandle` and `JointHandle` of every body and joint it keeps. An unload made before
  `set_tick` lies in the earlier epoch and is not seen: the supported order is `set_tick`, then
  the full frame. A log trimmed past the cursor is read as far as it is retained. A world
  restore or a whole-world load logs no despawns, so neither triggers the reload by itself; the
  whole-world load must empty the solver itself when that API lands. Waiting joints are kept
  and resolved by the full diff. `conformance::empty_restore` checks the backend obligation
  that the empty world's bytes restore to a world that steps as a new one does. The untaken
  commands are closed by D126: a run's closing sync point clears every channel, so none is in
  flight at a save, a reload or a snapshot, and a writer of the channel in or after the sync's
  stage is a schedule build error.
- Addendum (lane spike-net, 2026-11-15; review rounds 1 and 2): the milestone 1 netcode spike
  (`crates/app/tests/spike.rs`) gives no case for doubling the defaults. Its correction rates
  are driven by proxy blocking before a claim (claim scene), by solver-history departure (thrown
  scene) and by contact onset (claim on approach), and doubling every default cut them 16%, 0%
  and 4%. The one isolated contact, a claim made on approach, is not a residual at the margin:
  its first contact tick corrects at 57 times a default because a resting body's sleep state is
  solver state the rows do not carry. Its absorbed maxima (translation 65%, rotation 57%, linear
  96%, angular at the tolerance) take translation and rotation from facts corrected at that
  onset, since `PredictionStats::absorbed` counts a field within tolerance of a fact that
  mismatched in another; in facts that agreed they are 14%, 14%, 96% and at the tolerance. The
  decision waits on a sleep-state rule for claimed bodies and a re-measure
  (docs/verification.md, rows "The reconciliation tolerance (D124)" and "A claimed body's sleep
  state"). A lone predicted character corrects only around a join (once, the full frame's stale
  start) and a resync (9 times around the clock script's stall), never otherwise. "A residual at
  the margin costs one correction, not a storm" fails for fifty contact bodies once the client's
  solver history departs from the server's: 30 to 95 corrections every cycle for the rest of the
  session (row "Solver history departure"). A 39-tick correction (after a 40-tick outage, with
  the recovering FULL never dropped) over fifty contact bodies costs 535 to 769 µs per
  rolled-back tick at the median, 21 to 30 ms per correction on an Apple M1, which exceeds a
  frame; the worst single sample was 22.5 ms per tick at load 19 to 25. A correction-depth or
  cost cap belongs to predict's milestone 4 review.
- Addendum (D146, the scalar decision, 16 November 2026): the scalar stays 64-bit, the width the
  defaults were set under and the spike measured them at, so the scalar decision re-measures
  and re-sets none of them. Of "the defaults re-set at milestone 1 (scalar) and 4 (spike)"
  only milestone 4's is left, after the sleep-state rule for claimed bodies.
- Replaced: section 2's and 9.4's "at full precision" without qualification; D122's "Full
  precision means canonical bytes per field, no tolerance" for the solver-written rows of a
  dynamic body, its "a tolerance for dynamic bodies is decided at milestone 4" and its
  "this crate computes no float"; D119's "never a cleared solver" for a solver whose log
  despawned every body it held or whose removals emptied it (the two clauses of this
  decision's reload rule); `crates/sim/README.md`'s "dropped at a checkpoint, as solver
  state is".

**D125. Linkers in CI and dev builds, and the Windows jobs: lld-link on Windows, clippy and the
release golden vectors beside the Windows test build** (§18, §20, `.cargo/config.toml`,
`.github/workflows/ci.yml`)
- Why: check (windows-latest) took 889 s of its 900 on main f70c25f (run 38128490654) and grew
  508, 466, 552, 606, 680, 754 s, a timeout, then 889 s across successive merges, about a
  minute per crate merged; section 20's budget is fifteen minutes per run.
- *Windows links with lld-link.* `.cargo/config.toml` sets `linker = "rust-lld"` for
  x86_64-pc-windows-msvc. rust-lld ships in the sysroot of the pinned x86_64-pc-windows-msvc
  1.99.0 toolchain (`lib/rustlib/x86_64-pc-windows-msvc/bin`); rustc puts that directory on the
  linker's PATH and drives it as lld-link (`-flavor link`) with the MSVC library paths, so the
  runners need no install step. Only the linker is set; the x86-64-v3 pin stays the only rust
  flags, and RUSTFLAGS is never set.
- *Linux and macOS.* x86_64-unknown-linux-gnu needs no entry: rustc links it with its bundled
  lld by default since 1.90. mold was not taken: lld already covers what section 18 asks, and
  mold would need an install on every runner and developer machine. macOS keeps Apple's linker.
- *Scope.* Section 18 asks for a fast linker in dev builds, but cargo has no per-profile linker
  key: the setting covers every profile, build scripts, proc-macros and doctests on the target.
  Accepted: lld-link is a production linker, and the release golden vectors link as the debug
  tests do.
- *Why it is not the whole fix.* The Windows test build runs 1.4 to 2.3 times Linux's, about as
  much in the early phase, which links almost nothing (190 s of the 9m56s build in run
  38128490654), as in the late phase, which links the test binaries (407 s); the linker's share
  is estimated small (linking was 4.3% of the test build's core-seconds on an M1 with
  ld-prime). The rest is rustc on the Windows runner.
- *Clippy and the release golden vectors move beside the Windows test build.* They run in
  windows-lint-release, "clippy and release tests (windows-latest)", and check (windows-latest)
  skips both. With both moved the check job is estimated at about 12.6 minutes, a margin of
  about 2.4 warm. The cost is a second Windows runner per run: its setup plus a cache restore
  and save, about 1 to 1.5 Windows minutes on top of the 2.3 the moved steps took. rust-cache
  keys caches by job ID, so the two Windows jobs never restore or overwrite each other's cache,
  and no job may set `shared-key`.
- *Cold runs and the cache.* The linker is part of every unit's fingerprint, so the first run
  after the change rebuilds every dependency, an estimated 2 to 3 minutes more, which may hit
  the timeout; both Windows jobs set `cache-on-failure: true`, so a run that times out late in
  its build saves what it built. rust-cache saves only when its key missed, so a run on a new
  key that fails or is cancelled before its build finishes leaves a partial entry that later
  runs restore and never replace, until Cargo.lock, a manifest, `.cargo/config.toml` or the
  toolchain changes; recovery is `gh cache list --key v0-rust-check-Windows` then `gh cache
  delete <key>`. A push that changes the cache key is pushed alone, and nothing follows it
  until its Windows check run completes.
- *Next lever, due now.* The margin covers one or two more crate merges. One integration-test
  binary per crate is the next CI lane: lactose-ecs's 22 test binaries built as one took 5.2 s
  instead of 14 (M1, -j4, CARGO_INCREMENTAL=0).
- Driven by: the Windows CI timeout of run 38126882535 and the CI link lane with two review
  rounds (2026-10-11).

**D126. No channel carries entries across a tick boundary: a run's closing sync point
clears every channel, the physics channel included; a channel is written through a
`ChannelWriter<C>` parameter and taken through a `ChannelTake<C>` parameter of an
exclusive system, and the schedule refuses a writer in or after its taker's stage and a
reader after it; a reaction to the step that acts next tick is a row holding the decision,
relayed by an event when it acts on another body** (§6.1, §10, `lactose-ecs`,
`lactose-physics-api`, `lactose-physics-rapier`, `lactose-sim`)
- Why: a `PhysicsCommand` recorded after the step waited in the channel for the next tick's
  sync, since D119 made `PhysicsCommands` opt out of clearing and a `ChannelEntry` carries no
  tick. A save copies rows and so lost it; `sim`'s one-frame in-place reload kept the world
  and so kept it, and the D124 sync handed it to the rebuilt solver (p2, r3: the reloaded
  world and the fresh process differ from the first step). The two-frame reload dropped it
  only because the unload tick's step found no body. The channel's contents between ticks
  were simulation state outside the rows: unsaved, unhashed, dropped by a restore, kept by
  a reload, and carried by `physics-api` in its own snapshot for the one path it could. And
  the schedule could see neither the write, an extension method on `Commands` with no
  target, so a kernel in any stage compiled and ran with it, nor the take, a `World` method
  any exclusive system could call.
  - *Every channel is cleared at the closing sync point of a run; the input sync point
    asserts them empty.* `CommandChannel::CLEAR_AT_INPUT`, `StoredChannel::clear_at_input`
    and `World::channel` are removed. Command buffers and channels are then empty at every
    tick boundary by construction (channels are written only inside runs; a clear at the
    input sync point alone left post-stage entries in the store through the saves,
    snapshots and passes between ticks, and a second clear there would hide a future write
    path the assertion exposes), so a save, a checkpoint, a snapshot and the world hash see
    the whole state that the next step reads, and sections 3, 10 and 15.3 have no
    exception. Rules out tick stamps on entries (which would fix the first test of section
    15.5 and leave the fourth conditional), an input-stage mover in `physics-api` with its
    public set, app edge and tenth entry in `lactose_predict::EXCLUSIVE_SYSTEMS`, a `sim`
    rule that clears channels when every region unloads (the wrong trigger: the sync
    empties when every body it held is despawned, which a frame that keeps a body-less
    region loaded does without unloading every region), and a channel section in the save.
  - *A channel write and a channel take are system parameters, and the schedule places
    them.* `ChannelWriter<C>` is a `SystemParam` with `AccessKind::WriteChannel` on the
    channel, allowed in every kind of system and in a finalize; its entries wait in a sink
    of the invocation, as an `EventWriter`'s do, and are appended to the invocation's buffer
    inside the invocation's block, after its `Commands` and before the empty-output check,
    so a spawn's placeholder resolves as before and a kernel whose only output is an entry
    keeps it. `ChannelTake<C>` is a `SystemParam` with `AccessKind::TakeChannel`, held by an
    exclusive system alone, fetched by `run_exclusive`'s pre-loop, which removes the store
    from the world before lending it, and yielding the entries (`iter`, `len`, `is_empty`,
    `into_entries`); `World::take_channel` is removed, so a take cannot be forgotten or made
    outside a run, and is skipped only with its system, which the skip logs at `error`
    naming the system and the channels its table takes; `check_table` refuses the parameter
    outside an exclusive system, twice on one channel, or beside `Channel<C>` or
    `ChannelWriter<C>` on one channel (`InvalidParameter`). `check_channels`, after
    `check_events`, refuses a writer of `C` in the stage of a taker of `C` or a later one,
    by stage index, since the writer's entries apply at its stage's closing sync point
    whatever orders the two systems, and a reader or a second taker of `C` placed after the
    taker, which would find it empty (`ScheduleError::ChannelAfterTaker { system, taker,
    channel }`), and a writer that no later stage takes or reads
    (`ScheduleError::ChannelWithoutConsumer { writer, channel }`). `Commands::channel` and
    `PhysicsExt for Commands` go; `PhysicsExt` is the six recording methods on
    `ChannelWriter<'_, PhysicsCommands>`, `PhysicsWriter` goes with no alias,
    `physics_api::sync` takes `ChannelTake<PhysicsCommands>`, and section 6.1's `throw_bomb`
    takes `physics: ChannelWriter<PhysicsCommands>`. A command recorded after the step is
    then a build error in every build, as an event read before its emitter is. Rules out a
    channel write through `Commands` from any stage, a public `World::take_channel`, and a
    trusted declaration on either side (`channels = [C]` on the writer, `takes = [C]` on the
    taker), which an undeclared call would compile past.
  - *The closing sync point checks nothing.* It clears every channel after the closing
    apply: a taker's channel is empty by construction, since the take is a fetch, and a
    channel with readers alone holds what its readers saw. The per-run set of taken
    channel types, the plan's taker set, the `warn`, the debug assertion and the subprocess
    abort test of the earlier rounds go. The input sync point's debug assertion that every
    channel is empty is the one runtime check.
  - *`PhysicsCommands` is an ordinary channel.* The sync takes it alone; `SyncState` loses
    `pending_commands` and `PhysicsSnapshot` carries the structural-log entries and changed
    keys only. A world reloaded in place, in one frame or two, and a fresh process loading
    the same rows take the same commands at every tick, which with D124's fresh solver is
    what section 15.5's first test needs, and its fourth test is no longer broken by a lost
    command, since nothing is in flight at the save; its remaining difference with contacts
    is the solver's warm state, D124's tolerance, so the test is not hash equality with
    Rapier. No test records after the step, since no schedule can, so every test runs in
    debug and CI changes nothing.
  - *A reaction to the step that acts next tick is a row holding the decision, never a
    solver number, relayed by an event.* A kernel reads its own row only, a game runs no
    exclusive system in the prediction world (D121), and a prediction-world kernel runs on
    claimed rows alone, so the shape is section 6.1's `sword_hit` and `apply_damage` one
    tick later, with the command recorded by a claimed row: a post-stage kernel writes a
    persistent component of its own row in integer or discrete form (a kind, a count, an
    `armed` flag through `Mut`; the other body's key in an `EntityRef` field through
    `Commands::set`, since the schedule refuses `Mut` on a reference-bearing component); a
    simulation-stage kernel of the next tick emits an event keyed by each body it acts on,
    carrying its own row's values, and clears the component; that body's simulation kernel,
    ordered after the emitter, computes the command from its own row and records it through
    its writer, in this tick's channel, at the step a post-stage command reached. The
    carrier components are `replicated` when those kernels run in the prediction world
    (D121's check) and so compared by bytes, which a stored contact normal would fail on
    every reaction (D124). The delayed explosion is the model: armed by the `Impact`, the
    overlap query's keys relayed with the bomb's position, each body's direction from its
    own row. A teleport decided after the step is a carrier too, the portal's key, recorded
    by the teleported body's own kernel from an exit pose in a world resource a setup
    function fills from the level's cooked data, keyed by each portal's cooked `NetId` and
    constant for the session, or in a fixed destination of its own row (a portal spawned or
    moved at runtime is outside the recipe, its teleport a correction on the client), never
    by the exit's kernel, which runs on the server alone: a `Transform` write places a
    dynamic or fixed body and sweeps a kinematic one through what lies between (s2: a
    kinematic cube's `Commands::set` threw a touching crate 18 m; the `Teleport` command
    left it). A command an unclaimed row records reaches the client as a correction. The
    body acted on carries no column; a `Commands::set` of a carrier on another row
    overwrites and is not the recipe. Reverses D119's "Rules out a game-side carrier
    component for contact-driven commands", whose convenience cost the three properties
    above. Rules out a predict tolerance for carrier columns. Deferred: an engine-provided
    persistent carrier column consumed by a `physics_api` simulation-stage system, if a game
    needs one; never a channel that survives the sync point.
  - *The D124 lane merged first with the gap recorded; one lane follows, one branch over
    `ecs`, `physics-api` and `physics-rapier` with a doc comment in `sim`, called out as an
    interface amendment under section 20, in three commits that each build: the ECS
    additions, the physics switch, the removals with the closing clear; the entry goes into
    section 9 before D127.* The B1 fix is what `Predictor::resync` needs and an ECS surface
    change is not a physics fix round; an ECS-only branch would leave `physics-api` on main
    uncompilable. `ecs-macros`, `predict`, `net-api` and `input` change nothing.
- Driven by: the D124 round-1 review's S1 (probes p2 and r3), the fix lane's analysis of
  option (a), the planner's reading of the tree, the D126 design reviews' probes q1 to q4,
  s1, s2, r1, r2, r3a to r3d, r4a to r4c, r5a to r5b and r6a to r6b, and the owner's
  acceptance of option (f) with the structural check folded in
  (`docs/proposals/untaken-commands.md`, 2026-10-18).
- Replaced: D119's "The physics channel is not cleared at the input sync point" and its
  "Rules out a game-side carrier component for contact-driven commands", its "the
  channel's untaken commands" among what the physics snapshot carries, and its
  "`cmd.physics()` carries impulses, forces and `teleport` only" as a name; §6.1's
  `cmd.physics().apply_impulse(bomb, ..)` on a `Commands` parameter, its "physics command
  buffer" and its "takes the commands recorded since the previous step"; §10's "the physics
  sync's pending work" where it meant commands, and its "Command buffers are empty at
  snapshot points by construction" without channels; the D124 addendum's "Open: commands
  untaken at the save survive a one-frame reload (S1)"; `crates/ecs/README.md`'s
  non-clearing channel and `World::channel` sentences, its "every buffer empty" without
  channels, its "events, channels and input ticks cleared", its surface row without the
  writer and take parameters and its rejects list without `ChannelTake`;
  `crates/ecs/SAFETY.md`'s access-table paragraph without the channel parameters;
  `crates/physics-api/README.md`'s "Commands" bullets, its `cmd.physics()` rows, "from any
  stage", "applied by the next tick's step", "grows the channel without bound", the
  `Commands` test row and the lane's "until S1 is decided"; `crates/sim/README.md`'s "with
  the untaken `PhysicsCommands`" and "clears events, channels and input ticks".
- Addendum (implementation, 2026-10-18): implemented in three commits (the ECS parameters and
  placement check; the physics-api writer and take; the closing clear and the removals) and one
  fix round. Two README sentences the proposal did not list were corrected because the closing
  clear made them false: `crates/ecs/README.md`'s `run_pass` sentence and
  `crates/sim/README.md`'s `run_passes` parenthesis, both now "nothing is zeroed and no event
  is cleared at its first sync point, and its closing sync point clears every channel, as every
  run's does". The first form built a channel sink per parameter on every invocation, which
  cost every per-entity system 30 to 40 % per row (review round 1); an invocation now allocates
  event, presentation-event and channel sinks only when its table has a parameter of that kind.
  Per-entity dispatch of a system with none (100k rows, release, best of 7x5 ticks, three
  interleaved rounds on an M1, load about 7 to 8): 120.9 to 121.2 ns and 6 allocations per row
  before D126, 164.4 to 164.8 ns and 8 with the first form, 69.2 to 69.7 ns and 2 after the
  fix; review round 2 reproduced 69.7 to 73.3 against 122.8 to 127.6. No test guards the
  allocation count, since counting needs an allocator hook, which is unsafe code section 21
  does not allow in `lactose-ecs`.

**D127. Heavy local commands take one of a few machine-wide slots: `cargo xtask heavy`** (§20, `tools/xtask`)
- Why: concurrent agent worktrees each build in their own target directory, so nothing bounded
  their heavy gates; load averages reached 60 to 113 during one lane's gates, which slowed
  every agent and made timings noise.
- *The slot.* `heavy` takes one of N machine-wide slots (default 2): `File::try_lock` on
  `slot-<i>.lock` in `temp_dir()/lactose-heavy`, polled every 200 ms and released by the OS
  when xtask exits however it exits; taking a slot refreshes the lock file's times, since macOS
  deletes temp files untouched for three days. The wrapped program inherits stdio, and its exit
  status passes through.
- *Nesting.* The holder writes a `<pid>-<nanos>` token to `slot-<i>.owner`, clears it when it
  lets the slot go, and sets `LACTOSE_HEAVY_SLOT=<i>:<token>`. A nested `heavy` runs inside the
  slot only while that slot is locked and holds that token, so a wrapped loop of wrapped
  commands never deadlocks. A stale or forged value bypasses the bound only in the microseconds
  between a new holder's lock and its token write, and only when the previous holder was killed
  by a signal and so left its token; agents stop wrapped commands with TaskStop, which ends the
  whole process group.
- *A protocol across commits.* Every worktree runs its own commit's xtask, so the directory,
  file names, default count and variable change only by a cut-over the coordinator announces;
  `--slots` is a per-machine convention, and CI never uses `heavy`.
- Driven by: the xtask heavy lane with two review rounds (2026-10-18).

**D128. The `anim` facade: what sections 6.1, 13, 15.1, 16 and 17 left open** (§5.3, §6.1, §8.2, §9.4, §13, §14, §15.1, §15.2, §16, §17, §22, `lactose-anim`)
- Why: the facade is written before its implementation so `game-sim`, the milestone 1 netcode
  spike's predicted character, `predict`, `net`, presentation and the cooker build against the
  final surface; each choice below is one the sections did not settle, and each is a contract
  in `crates/anim/README.md`.
  - *The phase is a `u32` fraction of its clip in units of `1 / 2^32`*, advanced by an integer
    rate per tick: the speed taken to Q16.16 once (toward zero, clamped; a speed below one
    Q16.16 unit gives rate zero), then `ceil(2^32 × q / (duration_ticks × 2^16))` in 128-bit
    integers, clamped to `u32::MAX`; wrapping for a loop, saturating at `END` for a one-shot.
    The ceiling makes a one-shot of `d` ticks end on tick `d`, a mark at `f / d` cross on tick
    `f` and a loop wrap on tick `d` until the ceiling's lead sums to a rate (the first early
    wrap comes after at least `2^32 / (d − 1)` ticks: at 60 Hz, 452 hours at `d = 60`, 191
    hours at `d = 600`, 2.78 hours at the shortest among loops up to two minutes); the
    fixed-point speed makes both scalar widths compute one rate. `AnimState` is integers only,
    so a predicted character's state compares with the server's by bytes and needs no
    tolerance; a crossing is reported exactly once per pass over a mark (`phase_crossed`,
    section 6.1's test, takes a `Phase`; the entry phase counts on the entry tick only when the
    entry set it, never when a `keep_phase` transition kept it, so a walk-to-run transition
    does not double a footstep; a tick the advance holds, its machine or clip missing, is
    marked held and reports no crossing and no entry, so a hold does not repeat the last
    advance's marks; the one exception is a hold on the tick that entered the initial state,
    which is not marked held, so that tick reports the entry and its entry phase once and the
    held ticks after it report nothing); a re-cooked clip with another sample count leaves a
    stored phase valid. Rules out a scalar phase (a tolerance question on every replicated
    character), a frame-indexed phase (a re-cook changes a save's meaning) and a truncated rate
    (a tick late on every duration that is not a power of two, and a different tick under each
    scalar width).
  - *Parameters are a persistent, replicated component the game writes and the advance reads*:
    eight scalar values, level flags, and triggers consumed by the first advance that tries
    transitions after they were set, so a trigger fires at most one transition; the bits are
    checked. Persistent because a parameter holds like an animator's parameter and a transient
    column would need a declared game writer every tick for the schedule to build; replicated
    because the kernel that reads it runs in the prediction world (D121). A value derived from
    a solver-written row is quantised to an integer grid first (`AnimParams::quantise`), D124's
    rule, or taken from the input; the two sides' values then differ only when a grid midpoint
    lies between the two quantities, a rare and ordinary correction. Rules out an event-driven
    machine, a transient parameter column and an unquantised speed parameter (a mismatch on
    every absorbed residual).
  - *The sim pose is root-local, transient and extracted*: for an animated character evaluated
    in `Stage::Simulation` from the state and the clips alone, valid for the whole tick, placed
    by whichever root `Transform` the reader holds (`SimPose::world`), so one evaluation serves
    hit volumes in the simulation stage, the stepped root in the post stage and presentation's
    interpolated root; for a limp character written by the ragdoll fit in the server world's
    `Stage::Post`, so its pose exists there from `sets::FIT` on and is empty before, and is
    empty all tick in a prediction world; transient so it is zeroed, hashed (SOUR catches a
    layout-dependent evaluation) and never saved; extracted so presentation reads the sim
    bones, fitted or evaluated, from the snapshot. Rules out a world-space pose, a derived
    pose, a resource and a persistent fitted pose (a second solver-derived replicated field).
  - *Sixteen sim bones at most, sockets as offsets.* A pose of eight-byte scalars is 904 bytes,
    under the ECS's 1 KiB warning; hips, spine, chest, head, limbs, hands and feet fit; a
    socket composes on demand. Rules out a variable-length pose and a bone per socket.
  - *The pose drives kinematic bone rows through `Commands::set` in `Stage::Post`; limp,
    dynamic bone rows drive the pose through `BoneMoved` events, and the fit composes the
    bodiless bones onto their fitted parents.* A kernel reads its own row only, so the
    cross-row paths are commands and events; writing the bones after the write-back puts no
    `Transform` writer in the stage the game moves the root in, and the bodies lag the root by
    one step either way. The sweep declares no write of `Transform`: its commands apply at the
    closing sync point, so a declaration would order every `Stage::Post` reader of `Transform`
    against it for nothing and falsify physics-api's no-edge rule. Two colliders touch only
    when each one's filter meets the other's membership, so the bone collider rule is on the
    group set, not on one collider: over a skeleton's bodies the OR of the memberships and the
    OR of the filters share no bit (checked at load), every skeleton's bones use the one bone
    group set the game keeps, and a bone's filter excludes the character capsule's membership;
    `Joint` has no contacts flag and groups are per collider, not per pair. The bone rows are
    what `physics-api`'s consumer sketch anticipated: `Transform`, a kinematic `RigidBody`, a
    `Collider`, `OwnedBy` and a `BoneLink`, joints as `Joint` rows owned by the bone row. Rules
    out bones evaluating themselves, a once-per-tick or exclusive writer, bodies as a
    physics-side feature, and a fit that leaves the clip pose on the hands and feet.
  - *Bone rows are the server's alone, in every session.* `Bones::spawn` and `Bones::set_limp`
    are called from server-only systems and the three `Stage::Post` systems declare `worlds =
    [server]`, so the rows' keys are runtime `NetId`s with no claim, `predict`'s destruction of
    an unechoed predicted spawn and the full frame's unload never meet them, the prediction
    world has none, predicted queries hit capsules only (the server's hit test, which sees the
    bones, is authoritative), and a limp local character's pose is empty in prediction and
    ragdolled by presentation as a remote one is. A limp local character's root, moved by a
    server-only system with the claim kept, would be a correction with a re-simulation on every
    frame it moves, the storm D124 rejects; so by default the server keeps the root still while
    the character is limp (the motion lives in the pose and in presentation, and moving the
    root to the hips is part of getting up, deferred), or a game releases the local player's
    claim while it is limp so the root follows the server's proxy rows
    (`crates/predict/README.md`, the hook row). `Bones` stays replicated because the evaluation
    that reads it runs in the prediction world; its value is the server's alone. The rows are
    not to go on the wire: sent, they would be the solver-derived replicated state D124 forbids
    (a kinematic bone's `Transform` is `SimPose::world` of a root whose residual the tolerance
    absorbed, with the write-back's `Velocity` beside it), at about 150 KB a tick per client
    for 200 characters (computed from `net-host`'s documented sizes). The mechanism is
    `lactose-net-api`'s `Unreplicated` marker, skipped by the gather and left out of the region
    relevance message by `lactose-persist`, both proposed below; until they land, `Bones` is
    not used in a networked session, since a bone row's components replicate today like any
    row's; the milestone 1 spike's character has none. Rules out predicted bone rows (they need
    exemptions from `predict`'s unechoed-spawn destruction and the full frame's unload, and a
    way to spawn the rows of a character that arrives with `Bones`), replicating bone rows
    under the root's tolerance and keeping a character with bones kinematic in prediction.
  - *Six sets, one of them the game's.* `DRIVE` is declared by this crate and holds the game's
    parameter writers, since a set has `after` edges only; `ADVANCE`, `EVALUATE` in
    `Stage::Simulation` and `REPORT`, `FIT`, `BONES` in `Stage::Post` are the chains a game
    orders itself after (the three `Stage::Post` sets are empty in a prediction world); the
    schedule refuses an unordered game system that touches the crate's components; a
    `Stage::Post` reader of `Transform` needs no edge.
  - *Three simulation asset kinds with pure-decoder loaders, the byte form named only.* `Clip`
    (samples per bone, a root track, events, cooked for one skeleton), `StateMachine` (states
    playing clips at a finite non-negative speed, ordered transitions with conjunctive
    conditions, cuts, timed blends and restarts, phase kept or set on entry) and `Skeleton`
    (bones parents-first with roles, rest poses and ragdoll bodies under the collider rule;
    sockets); each validates at load; the cooker fixes the bytes with the implementation lane.
    Rules out a machine authored in Rust (section 18) and a per-tick bone-name match.
  - *Root motion is an output the movement system applies*: `RootMotion` per tick in the
    character's space at the tick's start (the root track's difference turned back by the yaw
    already turned, the wrap handled likewise), `apply` composing it onto a kinematic root,
    `velocity` replacing a dynamic root's horizontal and yaw velocity with what covers it and
    keeping the rest of the row's velocity, the vertical being the game's (gravity, jumps), so
    the solver turns the body with no placement and no `Teleported`; this crate declares no
    write of `Transform` or `Velocity`. Rules out anim moving the root, a clip-start-space
    displacement (wrong for any clip that turns) and a velocity that overwrites the fall the
    solver accumulated.
  - *The advance is one fixed sequence per tick*: machine lookup (a hold if missing), enter the
    initial state if unset or out of range, end a blend it cannot continue, clip lookup (a hold
    if missing), at most one transition tried before the phase moves, tick count (clearing the
    held mark), rate (with `speed_param`) and blend, root motion, events in the order passed,
    triggers cleared when transitions were tried; a hold marks the state held and changes
    nothing else, except that a hold on the tick that entered the initial state does not mark
    it, so the entry is reported on that tick; `Finished` is taken the tick after `END`.
  - *The 0.5 ms for 200 characters is the evaluation alone*, measured by `tests/cost.rs`:
    release, 200 sixteen-bone characters without `Bones`, a cross-fade on half,
    `SimPose::evaluate` alone and `Simulation::step` against the same world whose characters
    lack `SimPose`, one and four workers, with load averages; the step difference is the
    criterion, and the bone commands with a body on every bone are a third figure outside it
    (review r1 measured 0.25 to 0.28 µs per bone command at 3,200 bones, about a third of
    D119's 0.8 µs at 100k rows).
  - Named and deferred: blend spaces, layers and additive clips, IK, getting up from a ragdoll
    (the root moved to the hips included), bone rows in a networked session (`net-api`'s
    marker and its gather skip, `persist`'s relevance filter), bone rows in the
    prediction world (a predicted ragdoll and predicted hits on bones), `Joint::contacts`,
    remote phase interpolation (`net-host`), clip compression, the SOUR test and `[harness]`
    entry, `tracing` at target `anim`.
- Driven by: milestone 1, the `anim` facade brief and its reviews r1 (2026-10-18), r2 and r3
  (2026-10-24).
- Addendum (implementation, lane anim-impl, 2026-10-24; fix rounds 1 and 2 and review rounds 1
  to 3, 2026-10-24): implemented. What the implementation settled:
  - The cooked byte form, `FORMAT_VERSION` 1 for `Clip`, `StateMachine` and `Skeleton`:
    - Little-endian; every field at its fixed width in the order listed below the README's
      statement of the form ("Assets"), with no alignment and no padding. That order is not
      always the declaration order: `StateMachine::initial` comes first, a `Transition`'s
      conditions come last, and a `Shape`'s kind comes before its extents.
    - A scalar is its canonical bits at the build's scalar width S; a `Vec3` is three scalars,
      a `Quat` four (x, y, z, w), a pose its translation then its rotation.
    - An asset reference is its `u64` ID; a `bool` is one byte, 0 or 1; an optional index is
      `0xFF` (`0xFFFF` for a state); a list is a `u32` count before its elements.
    - Every asset begins with two `u32`s: the format version and S.
    - Enums are tag bytes. Every field of `BoneBody` and the collider is written.
    - A loader refuses:
      - another version or S (`VersionMismatch`);
      - a truncation, a count the remaining bytes cannot hold (checked before allocating),
        trailing bytes, a non-0/1 bool, an unknown tag, or a dependency list other than the
        assets the bytes name (`InvalidData`);
      - then whatever `validate` refuses.
    - The decode reads integers and canonical bits alone, so it is bit-identical on every host.
    - `crates/anim/tests/format.rs` holds an encoder written from the README statement, plus
      golden bytes for one asset of each kind written by hand. In the golden assets every two
      neighbouring fields of one width hold different values in at least one asset, and every
      condition tag, a transition from any state, a sphere and a cuboid, two body types and a
      limited revolute joint appear. So a mistake shared by the encoder and the decoder is
      caught: a swap of `duration_ticks` and `frames`, or of a joint's two anchors, made in
      both, fails the test. tools/cook's processors must match both.
  - Validation:
    - `Skeleton::validate` refuses a `BoneBody` the physics backend would refuse at every sync:
      - mass and damping ≥ 0; known locked-axes bits;
      - positive sphere and capsule radii, a non-negative capsule half height and positive
        cuboid extents;
      - a unit collider rotation; non-negative friction, restitution, density and threshold;
      - a non-zero revolute or prismatic axis; min ≤ max limits.
    - These rules are physics-rapier's conversion checks as of this commit, since physics-api's
      validity statement names only NaNs, non-unit quaternions and negative extents. They are
      to be replaced by physics-api's predicates when it states them.
    - A bone row's rotation is the product of rotations each held to the unit tolerance on its
      own, so its error grows with depth past that tolerance. `Bones::spawn` and
      `anim::drive_bones` therefore normalise the rotation of every transform they write to a
      bone row, so the row's `Transform` is accepted too. This is a correctly rounded square
      root and four divisions through `lactose_math`, which section 8.2 permits. It changed the
      bone-row bits of the server-crowd SOUR scene (291 of its 300 tick hashes, from tick 10
      on); no other scene's hashes moved.
    - `Clip::validate` refuses a root track whose entry zero is not the identity. The track is
      in the character's space at the clip's start: `root_motion` turns each translation back
      by the yaw since entry zero, and the wrap adds the last entry's yaw as the cycle's turn.
      A turned entry zero would turn the translation of every motion by its yaw, one-shots
      included, as well as add it to the cycle's turn. The translation is refused with it, for
      the same space.
    - `StateMachine::validate` finds repeated state keys by sorting, so a 65,534-state machine
      validates in O(n log n).
  - A transition into a state whose clip is missing or of the wrong kind stands. The tick ends
    as an entry-tick hold:
    - the row is not marked held, `ticks_in_state` stays zero, `RootMotion::ZERO` is written
      and nothing is emitted;
    - the triggers are consumed, since the transitions were tried;
    - the entry, and a set entry phase as crossed, are reported once;
    - no `ClipEvent` fires, the clip's events not being there, so an authored event at the
      entry phase is not emitted for that entry;
    - later ticks hold until the clip is present, and the first advance then passes (entry
      phase, phase].
  - This keeps "entered" a once-per-entry signal whether or not the asset is loaded.
  - `Bones::spawn` is called at most once per owner per tick: the `Bones` it reads is the row
    as of the last sync point.
  - `Phase::rate`'s ceiling consequences (a one-shot of `d` ticks at `END` on tick `d`,
    `from_fraction(f, d)` crossed on tick `f`) are stated for `d` up to 2^16 ticks, 18.2
    minutes at 60 Hz. At 2^16 + 1 the one-shot is a tick early.
  - Measured cost (M1, release, one run, load averages 3.81 4.45 4.42 before and 3.10 4.23 4.34
    after; taken before the bone-row normalisation, which adds one square root and four
    divisions per animated bone row per tick):
    - (a) `SimPose::evaluate` for 200 characters, half blending: median 157.8 µs, best 150.9 µs
      per tick.
    - (b) the `SimPose` share of `Simulation::step`: 196.9 µs at one worker and 189.3 µs at
      four, inside section 22's 0.5 ms.
    - (c) a body on every bone (3,200):
      - this crate's share with no physics (bone commands, report scan, apply): 1,372.3 µs at
        one worker and 1,380.8 µs at four, about 0.43 µs a body;
      - over the physics test backend with its contact search off: 3,331.2 µs and 3,382.1 µs,
        the difference being physics-api's sync and write-back and the backend's bookkeeping.
      - Neither is Rapier, so no conclusion on a 4 ms tick before a Rapier run.
    - The x86 desktop is not yet measured.
  - Root motion applied tick by tick drifts by about one unit in the last place per tick
    applied (11 ulps after 60 ticks, 258 after 600, at eight-byte scalars). The README states
    this bound instead of an exact end.

**D132. The boundary's workspace closure, its tests, and its bans on the outside world** (§8.2, §8.3, `crate-tiers.toml`, `tools/xtask`, every boundary crate's `clippy.toml`, `lactose-reflect`, `lactose-asset-api`)
- Why: the io facade's review (D130, finding D2) found that `lactose-io`, added to an
  allowlisted crate (`asset-api`), reached five boundary crates unreported, since `cargo xtask
  boundary` judged only direct workspace edges; and a boundary crate could reach files, the
  environment and the network through std itself, which no lint banned. The reviews of the fix
  (round 1: S1, S2, M3 to M7; round 2: four minors) widened the bans, refused dev edges and
  closed the scan's blind spots.
  - *Every workspace crate a boundary crate reaches through normal and build edges, at any
    depth, through crates outside the boundary, is a boundary crate or one
    `[boundary_internal]` lets that crate name.* A boundary crate on the way is not passed
    through: its own reach is judged as its own, so `task`, which `ecs` alone may name, reaches
    every crate that depends on `ecs` without a finding, and a refused crate behind `task` is
    `ecs`'s finding. Rules out judging direct edges only.
  - *A boundary crate's tests are held to the same rule.* Section 8.2 says "directly or at any
    depth", and the tests run under SOUR. A workspace dev-dependency must be one the crate may
    compile, a `[test_support]` crate or one of `[boundary_internal] dev`, which names
    `lactose-task` for the SOUR executor. What such a crate compiles is judged at depth against
    the same list; a boundary crate a test names is not a test root, its reach being its own.
    Cargo never compiles a dependency's dev-dependencies, so only the crate's own dev edges are
    followed. Rules out leaving workspace dev edges to the tier check, which let a test read
    files through `io` with no annotation while the same test must `#[expect]` `std::fs`.
    Third-party crates a test compiles are still judged at the direct edge only
    (`[boundary_third_party.direct]` `dev`).
  - *The boundary lint file bans the std routes out.* It bans:
    - `std::fs`: its free functions, the `Path` methods that touch the file system, `File`,
      `OpenOptions`, `DirBuilder` and the platform extensions;
    - `std::env`: every function;
    - `std::net`: the socket types, the Unix sockets and `to_socket_addrs`;
    - `std::process::Command` and standard input;
    - what the process learns of itself: `process::id`, `parent_id`, `IsTerminal::is_terminal`,
      the working directory behind `path::absolute`, `available_parallelism` and
      `Backtrace::capture`.

    Clippy matches items, not modules, so each route is its own entry, and `cargo xtask
    boundary` requires a sample of them. Thread creation outside an executor is banned too (the
    addendum below). Rules out a module-level ban, which clippy cannot express.
  - *A crate of `[boundary_internal] any` outside the boundary (`reflect` and `asset-api`
    today, `present-api` once it exists) carries a `clippy.toml` whose file, environment,
    subprocess and network entries are exactly the reference's.* It compiles into every
    boundary crate, so a `std::fs::read` in it is D2 without `io`. The check selects those
    entries by path prefix, compares them entry by entry as parsed TOML, and a unit test holds
    the prefixes to the reference's entries that cite section 8.2. The float and executor bans
    are not required of it. It is held to the attribute, `[lints]` and `.clippy.toml` checks a
    boundary crate is. Rules out a byte-identical copy, which would impose the float bans, and
    moving the crates into `[boundary]`.
  - *`#[expect]` on one item is the only way to lift a boundary lint, in a boundary crate, a
    crate of `[lint_file_carriers]` or a crate of `[boundary_internal] any`.* An `allow` or
    `warn` on an item is now a finding too, since only an expectation fails once the item no
    longer needs it. The scan knows the lints' old names (`clippy::disallowed_method`,
    `clippy::disallowed_type`), which clippy still honours, and ignores comments inside an
    attribute. It reads every file a `#[path]` names (also inside `cfg_attr`), resolved against
    the including file's directory, wherever it lives: the SOUR protocol in `tools/xtask`
    reaches seven boundary crates' tests that way (anim, input, net-api, physics-api,
    physics-rapier, predict, sim). A named file the scan cannot read is a finding. The
    protocol's items expect the bans, and the `mod protocol` declarations outside the boundary
    (in `tools/xtask`, in `net-host`'s tests and in `app`'s tests) allow the expectations left
    unfulfilled there.
- Addendum (lane boundary-thread-ban, 2026-10-25; fix rounds 1 and 2, 2026-10-25): *No thread
  creation outside an executor.* A thread the executor does not run is outside its determinism
  and chaos model wherever the code that starts it lives. The boundary lint file now bans:
  - the standard library's routes: `thread::spawn`, `Builder::spawn`, `spawn_scoped` and
    `spawn_unchecked`, `Scope::spawn`, and `thread::scope`, banned as the scope its threads
    start in;
  - `lactose_task::Platform::spawn_thread`;
  - the pool builders (section 16: the solver pool is built outside the boundary and handed to
    the backend): rayon's `ThreadPoolBuilder::build`, `build_global` and `build_scoped`,
    `ThreadPool::new`, and Rapier's `configure_thread_pool`;
  - the routes found to start rayon's global pool, which is sized by the core count:
    - Rapier's `clear_thread_pool`;
    - rayon's free functions (`spawn`, `spawn_fifo`, `join`, `join_context`, `scope`,
      `scope_fifo`, `in_place_scope`, `in_place_scope_fifo`, `broadcast`, `spawn_broadcast`,
      `current_num_threads`), its iterator sources and bridges, and the prelude traits' methods
      that make or drive a parallel iterator;
    - under disallowed-types, `rayon::iter::plumbing`'s `Producer`, `UnindexedProducer`,
      `ProducerCallback`, `Consumer` and `UnindexedConsumer`, the traits a parallel iterator of
      a crate's own is written with;
    - the public functions of the pinned Rapier (0.36.0) and parry (0.31.1) found to run
      parallel work outside `PhysicsPipeline::step`, the one function Rapier runs on the pool
      it was handed: `PhysicsWorld::detect_collisions`, `CollisionPipeline::step`,
      `BroadPhaseBvh::update`, `CCDSolver::find_first_impact` and `solve_continuous`,
      `SoftBodySet::sync_particle_positions`, `SoftBodyBuilder::volumetric` and
      `volumetric_with`; parry's `Bvh::refit_parallel`, `refit_without_resolve_parallel`,
      `insert_or_update_batch_partially_parallel` and `traverse_bvtt_single_tree_parallel`,
      `PersistentQueryDispatcher::contact_manifolds`,
      `contact_manifolds_composite_shape_shape`, `contact_manifolds_trimesh_shape` and
      `contact_manifolds_trimesh_shape_shapes`, and `volume_mesh`.

  rayon's adaptors and consumers are left out because they need a parallel iterator. rayon's
  own are banned at their sources, and one of a crate's own must name the consumer traits in
  the bounds of its `drive` methods, which the lint catches. It does not catch them in an impl
  header, a glob import or an expression path, none of which makes an iterator without those
  bounds. `yield_now`, `yield_local` and `max_num_threads` build no registry and are left out
  too.

  The worker index and the core count are banned beside the executor's, though they start no
  thread: rayon's `current_thread_index` (free and on `ThreadPool`) as `JobContext::slot` is
  (the worker index is not a semantic key), and `lactose_task::Platform::topology` and
  `hardware_threads` (the core count is not a simulation input). `cargo xtask boundary`
  requires them by name.

  The section-16 and rayon entries carry `allow-invalid`, since only `physics-rapier` and `ecs`
  name those crates. So `cargo xtask boundary` requires every listed thread route by name
  (`THREAD_ROUTES`), and two ties keep that list honest:
  - a unit test holds the list to the reference's entries that say a boundary crate creates no
    thread or cite section 16;
  - the check holds every reference entry under `rayon::`, `rapier3d_f64::`, `parry3d_f64::` or
    `std::thread::` to that list or to a short list of the entries there that start no thread,
    whatever its reason says; an entry under `lactose_task::` is tied by its reason alone.

  A crate of `[boundary_internal] any` carries the standard library's entries alone. Tests that
  build the solver pool or need a thread lift the ban on their one item.

  Asset-api's `conformance` feature compiles library code: the conformance suite and
  `ReferenceStore`, whose concurrency check starts threads. It is not a test, so a new
  `crate-tiers.toml` table, `[dev_only_features]`, holds it to dev-dependency edges. `cargo
  xtask tiers` reports a normal or build edge that turns it on, a `[features]` value forwarding
  to it (`name/feature` or `name?/feature`, under the dependency's rename), the crate's
  `default` turning it on, and a listed feature the crate does not declare, and holds any
  feature of the crate that turns it on to the same rule.

  Not closed:
  - Rapier's and parry's public functions that run parallel work outside
    `PhysicsPipeline::step`, beyond those listed. They were found by reading the pinned
    sources, so the list is not provably complete and a version bump needs the search again.
  - A world stepped without a pool: one made by `new`, or after the backend's own
    `set_thread_pool(None)`. `lactose-physics-rapier`'s `tests/global_pool.rs` holds the
    backend at run time: a backend's life (stepped, snapshotted, restored, stepped) leaves
    rayon's global pool unbuilt.
  - Raw platform thread and thread-pool calls (`libc::fork`, `libc::pthread_create`, Win32
    `QueueUserWorkItem`, and the thread-pool and timer-queue calls core's windows-sys features
    expose). They need `unsafe`, so only `lactose-core` could reach them.

  Rules out banning `ThreadPool`'s methods, which run on the handed pool, and a module-level
  ban, which clippy cannot express.
- Driven by: the io facade's review (D130, finding D2) and the boundary-closure reviews r1 to
  r3 (2026-10-24).
- Addendum (lane xtask-policy, 2026-11-15; review rounds 1 to 3): *The whole lint file is
  pinned, each entry in its table, and the lists are tied to their sources.* Every entry of
  `crates/core/clippy.toml` is in `THREAD_ROUTES`, `NOT_THREAD_ROUTES` or `REQUIRED_LINT_PATHS`
  (the rest, in the file's order), and `PINNED_TYPES` names those that belong under
  `disallowed-types`; the reference's (table, path) pairs must equal the pinned ones: a ban
  deleted from the reference and every copy is a finding, so is one moved to the other table,
  where clippy no longer applies it, and so is one added without being pinned (review X3, round
  1 F2). A boundary crate's direct `normal` and `dev` lists hold only crates its manifest names;
  a crate reached only through others is vetted on `transitive` (review X2). `[unsafe_crates]`
  must equal the table of architecture section 21 (review X5). The pin covers `rustdocflags` as
  it covers `rustflags`, and `RUSTDOCFLAGS` is refused where `RUSTFLAGS` is (verification row
  "`cargo xtask boundary` should check that `rustdocflags`").

**D133. Ownership is a forest the ECS keeps over the live world; an owner in another region, or in none, is a saved state; a load breaks a cycle it would close** (§6, §15.2, `lactose-ecs`, `lactose-bundle`, `lactose-persist`)
- Why: the persist implementation's review found three ownership states `World::insert` accepts
  and `Overlay::new` refuses (an entity that owns itself, two that own each other, a row owned
  by a cooked entity of its region that has moved away), so a save of the region failed for as
  long as the state lasted and a failing unload export left `app` with no server; a quarter of
  the reviewer's random histories reached one. The invariant every save, unload and relevance
  message rests on is that a region's export is always an overlay and an overlay a region
  exported always loads; it is settled by putting the ownership rules in the world, keeping the
  format's rules a subset of them, and having the load resolve what a write cannot see.
  - *The ownership graph of the live world is a forest, kept at every path that adds an edge or
    merges two keys.* The chain of an entity is itself, its owner, its owner's owner, over live
    entities, ending at the first with no owner or whose owner is not live, keys compared as
    origin keys. A write of `OwnedBy { owner }` to `k` is refused if `k` is on `owner`'s chain
    (`owner == k` included): `InvalidData` from `insert`, `insert_erased`, `spawn` and
    `spawn_erased` with nothing changed, not even the point; dropped and logged at command
    apply like a write that fails validation. A key merge that would close a cycle, the rewrite
    of a stored `Net` reference to its predicted origin at `bind`, at `restore` for a bind made
    since the snapshot, or at the despawn of a bound `Net` entity, writes that reference empty
    in place instead and logs it, so `bind` never fails on ownership. One lookup per link at a
    write, a bind or a rekey. `OwnedBy` is the attachment hierarchy (`anim`'s bones,
    `physics-api`'s joints), so a forest is what every walker up the chain may rely on. Rules
    out accepting cycles and guarding every walker (the ECS's own `despawn` and
    `move_to_region` already terminate over one), a relocating `OwnedBy` write, and a `bind`
    refused for ownership: on the server a fresh `NetId` cannot close a cycle, and on a client
    the server has already bound.
  - *The world sees live entities only, so a load resolves what a write could not see.* An
    unloaded region's owner edges are in its document, not in the world, so an accepted write
    can close a cycle through them (P in A given to X in B, X given to E in A, B unloaded, E
    given to P); and a client holds each region's edges as of its relevance document, so two
    honest documents can close a cycle between them with a server that was a forest at every
    step. `load_region` therefore walks the document's rows, under the keys the load will give
    them, and the live world together once the keys are known and before any bind or spawn, and
    spawns without a per-row walk. A cycle among the document's own rows, through its records
    or its baseline's `ecs::owned_by` column, is refused whole, since no honest export contains
    one: a region's rows are all live and a forest when exported. A cycle through a live entity
    outside the document is broken: the document row on it whose owner is a live entity outside
    the document, the smallest such key, loads without `OwnedBy`, as an `OwnershipChange {
    owner: None }` would load it, logged at `casein` with both keys; rows are walked in
    ascending key order with each break applied before the next walk, so the result is a
    function of the document and the live world under every layout. The document row's edge is
    emptied and never a live entity's, because a region load must not write another region's
    rows (replication, the hash and `Changed` readers would see it). The broken edge is then a
    plain fact of the world: the row's export writes the cleared owner, so the next save,
    unload or relevance document carries it, an in-place reload and a fresh process break the
    same edge and hash equal (§15.5), and a reload of the export breaks nothing. Two load
    orders of the same documents can empty different edges; each is deterministic, and the
    order is an input (a frame's regions, ascending at the sync point), which is what §8
    requires; no order is more right than another, since the documents together were not a
    forest. On a client `OwnedBy` is neither replicated nor corrected (`net-api`), so its edges
    are as fresh as each region's last document, and a break there is logged and lasts until the
    region's next document. The ECS reads those edges in every world: `despawn` and
    `move_to_region`, direct and at command apply, take the tree, which this entry's first text
    overlooked when it said no engine crate reads a replicated entity's `OwnedBy` on a client
    (both staged-state hooks did, through those two methods). A client's hooks and
    `lactose-predict`'s corrections therefore apply each tombstone and each move to the one
    entity it names (`World::despawn_alone`, `World::move_alone_to_region`, which a `Server`
    world refuses, so that no despawn and no move leaves an owned entity behind where a region
    is exported; D141). A direct write on a server could store such an owner until D141's rule
    for a server's `OwnedBy` was implemented (lane stream-impl); a server now stores no owner
    its export cannot write, on a direct write, at command apply or at a load, and an owner that
    returns inside the window takes back what the rule stored under its `Net` key. What still
    walks a client's edges is a prediction system's own `Commands::despawn` or
    `Commands::move_to_region` (`docs/verification.md`); a game that needs the server's
    ownership on a client needs `OwnedBy` replicated, a `net-api` change. Rules out a table of
    unloaded entities' edges consulted at writes (it would need persistence and could not see a
    client's stale documents), refusing a load an honest history produced, and an
    order-independent rule that would rewrite live rows of other regions.
  - *An owned entity need not reside in its owner's region; writing `OwnedBy` moves nothing.*
    D12 is a rule for `move_to_region` and `despawn`, which take the tree; an entity given to
    an owner elsewhere stays until that owner next moves, and an owner's region may unload
    while what it owns stays loaded, as the ECS README already promised. `OwnedBy` is then a
    weak cross-region reference, and the one reference a save does not write as stored: every
    other `EntityRef` field is exported and loaded as the origin key it holds, where an owner is
    exported as its `NetId` and stored at a load as the origin key that `NetId` names in the
    loading world, through the document's own rows or the world's binds. It reloads to the owner
    the export read, in either region order or with the owner's region left unloaded, in a world
    that holds the owner's bind, which a server started from a save does for every entity of the
    save before its first region loads (D142). Section 15.2 says a departed row is `Destroy`
    alone, so `Overlay::new` no longer refuses an owner the overlay destroys; whether an owner
    exists was always the applier's. Rules out the bundle reading a `Destroy` as a death.
  - *The format keeps its self-owner and cycle checks.* They are judged from the records alone,
    refuse hostile bytes before any load, and are a subset of the world's rules, since a cycle
    among one overlay's records is a cycle among live entities of the region. The bundle README
    says a new ownership judgement must be one the world refuses too. Rules out a format rule
    the world does not enforce.
  - *The invariant is stated once, in `crates/ecs/README.md` (Regions, "Writing `OwnedBy` moves
    nothing"): the world accepts no ownership state the format refuses, the format refuses no
    state the world accepts, and every document an honest export made loads, a cross-region
    cycle broken as above; so a region's export is always an overlay and an overlay a region
    exported always loads.* `persist`'s README cites it instead of listing the checks.
  - *As implemented:* the walk runs before a direct write's stamp, so a refusal leaves the
    point where it was; `load_region`'s walk runs once the load keys are known (owners resolve
    through them) and before any bind or spawn, applies its breaks to the rows it will spawn,
    and the spawns walk nothing; a break is logged at `warn` once the load's spawns have
    succeeded, where a dropped command logs at `debug`; a key merge empties the closing
    reference without a stamp, as the rekey itself is unstamped; a row without
    `PredictedOrigin` whose `Net` id is bound is refused, since an honest export of a bound
    entity carries it; a spawn refused at apply binds nothing and uses no `NetId` (the bind
    follows the spawn and the counter returns, predicted or not); no format version bump, since
    accepted documents encode as before and the decoder accepts more. Proof:
    `crates/ecs/tests/ownership.rs` under every layout, with seeded random histories (300 per
    owner mode, spread over the layouts) in which every export is an overlay and every reload
    and restart loads; a deep chain of 8000 owners loads within five times the time of a flat
    document of 8000 rows, where a per-row walk takes over 200 times as long;
    `crates/bundle/tests/format.rs`.
- What the implementation's review changed (1 blocking, 2 serious, 4 minor; `5ed559e` was the
  branch before it): the forest had been kept over live entities with `load_region` refusing
  any cycle through them, which made a server's own save of a region, and a client's documents
  of two regions, fail to load after legal histories (three commands and an unload; 74 to 160
  of 2000 random histories); loads now break the cycle at the document row, and key merges
  empty the closing reference, which also closed the restore gap the first text had stated; a
  row whose `Net` id is bound is refused whole; the load's per-row walk, which made a deep
  chain quadratic, is gone (a chain of 8000 rows loads in 18.7 ms against 17.7 ms flat, linear
  from 1000, at load averages near 120 on an M1); a refused predicted spawn no longer keeps its
  bind.
- Driven by: persist implementation review r1, F1, and its probe; the ECS ownership
  implementation's reviews r1, F1 to F7, and r2, N1 and N2 (2026-10-25).
- Replaced: `Overlay::new`'s refusal of an owner the overlay destroys (D101's implementation);
  the ECS's acceptance of a self-owner and a cycle, which D114 and D117 did not mention; the
  first text's `load_region` refusal of a cross-region cycle and its refused `bind`.

**D134. A rebased section is the diff of its state: `RegionRecords::rebase` takes the schema table** (§15.2, §15.4, `lactose-persist`, `lactose-bundle`)
- Why: the persist implementation's review found that `Overlay::rebase` rewrites a migrated
  entity the patch made a row as an `AddComponent` per component it carries and a
  `RemoveComponent` per column it lacks, a valid overlay for the patched baseline but not the
  record set `from_export` gives the same state: an `AddComponent` equal to the patched value,
  a `RemoveComponent` of a derived column (which also strips the loaded entity of it), a zeroed
  `AddComponent` of a transient the row has, and a `RemoveComponent` of `ecs::owned_by` where
  the diff writes `OwnershipChange`. Two record sets for one state is what D101 forbids: the
  digest would depend on the path, the client's cache by digest would miss, and the store would
  hold a set no export makes.
  - *The signature changes to `rebase(&mut self, patched: &Baseline, schemas: &SchemaTable) ->
    Result<Vec<Record>>`.* The canonical set is `from_export`'s rule, which needs the table for
    canonical scalar bytes and each type's persistence; a rebase without it cannot be
    canonical. The records must pass `check` (`InvalidData` otherwise) and be at the table's
    schemas and digests, as `Loader::migrate` leaves them (`VersionMismatch` otherwise), the
    records unchanged on any failure, since the applier writes fields and the diff compares
    bytes in the table's layout; a section of an old save is migrated, then rebased, then
    bundled. Rules out naming `rebase` an exception to "equal state gives equal records".
  - *The rule is apply-then-diff.* `Overlay::rebase` keeps and drops as §15.2 says; the kept
    overlay is applied to the patched rows into the export's form (the owner from
    `OwnershipChange`, else the row's `ecs::owned_by` column; persistent components, a
    `SetField` written into the patched value; transient components by presence; a derived
    column is the baseline's) and diffed against `patched` by the one diff. Equal state gives
    equal records by construction and a later rule of the diff needs no mirror. Equal means
    equal once canonical: another NaN payload in the patch is the saved NaN, and negative zero
    is a value of its own. Rules out a post-pass that enumerates the diff's rules, and a diff
    over the old baseline, which would re-emit every component the patch changed and undo the
    patch.
  - *`Overlay::rebase` is unchanged, and named as valid rather than canonical.* The bundle
    cannot know the ownership key, and its `RemoveComponent(ecs::owned_by)` loads to the right
    state, the column removed and then the `OwnershipChange` applied in record order. Rules out
    a hidden ownership key in `bundle`. Named and deferred: ownership as a row property of the
    baseline at milestone 3 with RICOTTA, which removes the column and the special cases; a
    shared `Overlay::apply_to` for `load_region` and this rebase.
  - *A patch whose cooked ownership closes a cycle with a saved `OwnershipChange` within one
    region is refused at `load_region`, since the cycle lies within the document (the cook and
    the save contradict); one that crosses regions is broken by the load like any other (D133).
    Neither is repaired by `rebase`; the re-homing pass (milestone 3) is the place to decide
    it.*
- Driven by: persist implementation review r1, F4, and the fix round's stop on the signature;
  review r2, N1 and N2 (2026-10-25). Implemented in persist-impl fix rounds 1b and 1c:
  `tests/rebase.rs`.
- Replaced: D129's `RegionRecords::rebase(&mut self, patched: &Baseline)`.

**D135. One set of validity rules for physics values, stated and implemented in `physics-api`** (§8.2, §16, §17, `lactose-physics-api`, `lactose-physics-rapier`, `lactose-anim`)
- Why: the rules a body, collider, joint, transform, velocity and command must meet were held
  in three places, each a little different: `physics-rapier`'s `convert.rs`, the test backend,
  and `anim`'s `Skeleton::validate`, which the anim implementation review (round 2, finding D1)
  called a copy to be replaced. The test backend checked a body's transform, shape and mass, a
  joint's values, and `set_transform` alone, so a test written against it accepted rows Rapier
  refuses. anim refused a NaN in a field the kind does not read; the backends did not.
  - *The rules are stated once, in `physics-api`'s README, and implemented once as `validate`
    on each value (`Transform`, `Velocity`, `RigidBody`, `Shape`, `Collider`, `Joint`,
    `BodyDesc`, `PhysicsCommand`), answering `Ok` or the first field that breaks a rule as
    `Invalid { field, rule }`.* A backend applies these and adds no rule of its own on those
    eight types; a crate that authors a body calls them at load. Rules out a backend-specific
    rule a loader cannot know, and a message that differs by caller.
  - *Three rules on what those values do not hold are `physics-api`'s too, and every backend
    applies them alike:* a joint whose two ends are one key is refused at `create_joint` first,
    before its value is read, with the message `a joint between a body and itself`; a step
    whose `dt` is not finite and above zero, or whose gravity is not finite, steps nothing; a
    query with a non-finite origin, a direction that does not normalise, a non-finite or
    negative `max_distance`, or a probe shape or pose its predicate refuses answers nothing.
    Rapier's behaviour was the reference. Rules out a test backend that steps or answers where
    the real one does not.
  - *Every scalar a value holds is finite, read by its kind or not.* A NaN in a sphere's
    `half_extents`, a cuboid's `radius` or an unlimited joint's limits is refused everywhere,
    as anim already did. Rules out a value that is accepted until a kind change makes it read.
  - *A revolute or prismatic axis is a direction when its squared length is a normal finite
    number (at least `Scalar::MIN_POSITIVE`).* A subnormal square passes `try_normalize` but
    normalises short of unit length, and the backend would build its frame about another axis.
    Rules out an axis accepted by one test and mis-built by the solver.
  - *The unit tolerance is `1e-6` on the squared length, strict, as one exported constant.* A
    normalised quaternion is within a few ulps at either width; a crate normalises what it
    composes before writing it (anim's bone rows). Rules out a per-crate tolerance.
  - *A joint's references and a command's body are not read by a predicate.* The same-body rule
    is on resolved keys and stays the backend's; the sync's parking and waiting rules stand.
    Rules out a predicate that needs a world.
  - *No rule moves.* The backend still refuses at create (`InvalidData` with the `Invalid`'s
    message), ignores at `set_*` and drops a refused command while applying the rest; the sync
    hands rows over unchecked. What changes is that every backend, the test backend included,
    refuses one set with one message, and a loader can refuse first. `conformance::validity`
    holds a backend to this on the rows it lists (every check of every predicate, two-fault
    order rows compared by message, the three rules above, the accepted edges); a deviation on
    a value no row holds passes it.
  - *The error is a plain `Copy` value with a `Display` and a `From` into `InvalidData`,* not
    an enum of fields. Its field is `Type::field`, or `PhysicsCommand::Variant::field` for a
    command's own field. A loader prefixes context (`bone 1: `) and the text stays the
    backend's. Rules out two error shapes for one refusal.
- Driven by: the anim implementation review, round 2, finding D1; the brief `physics-validity`;
  the physics-validity reviews r1 (S1, S2, M1 to M5) and r2, m1 to m4 (2026-10-25).

**D137. ECS hot paths behind the same surface, measured at 100k rows; forking over chunks next** (§6, §8.2, §22, `lactose-ecs`, `lactose-sim`)
- Why: the first measurement of a milestone 1 tick through `Simulation::step`, 100,064 rows in
  four archetypes over sixteen regions (`crates/sim/tests/cost.rs`, ignored, release), took
  94 ms against the 4 ms target. `World::query` visited every live entity, `Events::for_target`
  scanned every event of its type per row, the typed `insert` overwrite boxed its value, every
  per-entity invocation allocated its slots, output and sinks, and `World::region` walked the
  entity table.
  - *`World::query` visits the archetypes its filter admits and checks `Changed` per row.* Its
    order is still ascending origin key. A unit test counts the rows it visits, at a size that
    shrinks under Miri so the crate's Miri run keeps it. Rules out a query whose cost is the
    world's size.
  - *A typed `insert` of a component without an `EntityRef` field, other than `ClaimedBy`, is a
    copy in place and allocates nothing.* An indexed component (a reference or the claim)
    keeps the path that copies the old value to unindex it. `crates/input/tests/lookup.rs`
    asserts the input applier, and the same inserts made directly, allocate nothing. Rules out
    an applier that allocates per player per tick.
  - *Each event type keeps an index of (target, emission position), keyed by the target's
    origin key and by the `Net` key bound to it when the event was emitted, sorted after each
    emitting system.* `for_target` is a binary search, and reads in emission order. Rules out a
    per-row scan of every event.
  - *A per-entity invocation that emits and commands nothing allocates nothing.* Its slots,
    output and buffers are reused across rows, resources are lent as one shared slice, and
    sinks are cursors. Per-region and once-per-tick invocations still allocate their slots.
    `crates/ecs/tests/alloc.rs` holds it by counting allocations at two world sizes. A vector
    is reused across lifetimes by collecting an emptied vector in place, which std does not
    guarantee. The test holds that reuse; correctness does not depend on it. Rules out
    allocation per row.
  - *`World::region` counts a region's rows from the region columns.*
  - *Each sync point carries a span at target `casein`*, so the cost test can report it.
  - *Time is measured and reported, never asserted.* Result: 41 ms per tick on one core
    (Apple M1, load about 7), the hash of all sixteen regions 16 ms. The remaining time is
    per-row invocation overhead. Forking per-entity runs over chunks comes next, with a
    per-chunk kernel path; SOUR layout and chaos modes must hold its hashes, and
    `lactose-ecs` should join `[harness]` with it.
  - *No public signature changed.*
- Driven by: the first cost measurement of a milestone 1 tick (`crates/sim/tests/cost.rs`);
  the ECS hot paths part A review, rounds 1 and 2 (2026-11-14).
- Addendum (lane ecs-kernel, 2026-11-14; review rounds 1 and 2): *Part B, first half: a
  per-entity system runs a kernel over the rows of one unit.* The `#[system]` expansion emits
  `Kernel::each`, which takes each parameter's column once per unit and loops over the unit's
  rows. A unit is a chunk, or under `split_batches` a range of one chunk's rows, cut after each
  row with probability one in three, drawn from (seed, tick, system, archetype, chunk). The run
  makes every unit before any runs: on each issued chunk it tests the column tick of every
  `Changed` column against the window, then writes the coarse tick of each column the system
  writes, skipped or not; a chunk that fails the test has no unit. For the rest it builds the
  `Changed` selection from the row stamps, splits each written column among the units with
  `split_at_mut` and lends each read column as the same range. Every parameter that takes
  something from a unit checks its table entry once per unit: a component column (optional or
  not) its component and the lent length, a `RegionRes` its region resource, and an output sink,
  `Res`, `Events` or `Channel` its own parameter's kind and target, so a kernel that takes what
  was prepared for one entry as another type panics before it reads a row;
  `crates/ecs/tests/obligation.rs` holds a kernel for each kind, each run in a child process.
  Filters, the row's key and its context take nothing per entry, and `Kernel::run` still checks
  only the kind of each prepared value. Outputs are kept per row and merged after the last unit
  by (source, finalize) (D117); partials are merged by `Reducer::merge`; nothing is kept per
  worker. `World::changed_since` and `ErasedColumn::changed_since` skip a chunk whose column
  tick is not after the mark. `crates/ecs/tests/units.rs` holds the run's skip and
  `World::changed_since`'s by the counts of `casein` trace events, and runs the `Changed`
  scenario under `split_batches` at eight seeds over two regions, comparing the key, region and
  value of every row the filter passes with the unsplit run; `crates/ecs/tests/pass.rs` holds a
  pass's reader seeing a write one point after its window; the `ErasedColumn` skip is held only
  by the equality tests of `erased.rs`. `Rng::keyed` and the predicted ordinal hash the same
  bytes from a stack buffer, so a row that draws from `Ctx::rng` allocates nothing, and part A's
  vector reuse across lifetimes is gone. `SystemDescriptor::new`'s obligation names
  `kernel.each` and is positional: entry N of a table describes parameter N of each entry point.
  No `unsafe` was added and no public signature changed. Result on the Apple M1 under shared
  load (7 to 33), paired runs: the one-core tick 10.2 to 18.6 ms against 39.7 to 62.5 ms for the
  binaries before; the physics sync 0.32 to 0.46 ms against 0.91 to 1.27 ms. The run is still
  one graph node, so 7·T₄ − T₁ is 61 to 77 ms against the 24 ms that steers. Forking the units
  over workers (lending stays per table entry with checked casts, `crates/ecs/SAFETY.md`), and
  `lactose-ecs` joining `[harness]`, come next.
- Addendum (lane ecs-fork, 2026-11-15; review rounds 1 and 2 and a concurrency review): *Part B,
  second half: each system a graph node whose units fork over workers.* Each system that is not
  exclusive is now a node of a `lactose-task` graph (`crates/ecs/src/node.rs`), beside a node
  for each sync point and, per stage, a merge node for each event type the stage both emits and
  reads. A node's `units` makes the kernel path's units (a chunk, a random range of one under
  `split_batches` drawn from (seed, tick, system, archetype, chunk), a region, or one unit) and
  writes each written column's coarse tick once, one element at a time. Its `run` never draws,
  and keeps each unit's outputs in a slot owned by the node and indexed by unit. Its `finalize`
  merges them in unit order on one thread, runs the reduction's finalize and hands outputs,
  commands and events on in the order D117 fixes (units in unit order, sources by key, emitters
  by plan position), whatever order the jobs finished in. Events are buffered per system and
  merged by plan index in the merge node or at the next sync point; resources are lent as
  references and none is removed; stamps are entered by plan position at the sync point. A sync
  point holds the world alone and takes, once per allocation, the raw pointers the stage's nodes
  reach columns, column ticks, row stamps, resources and event lists through (`StageView`).
  Lending stays per table entry with checked casts, and soundness rests on the schedule's
  conflict sets (`crates/ecs/SAFETY.md`). Every lock is taken with `try_*`, so a node that runs
  outside its phase panics; the order of one stage's systems, and of a reader against its merge,
  rests on the edges alone, which `check_conflicts` and `check_events` validate. Every job
  debug-asserts the floating-point state. A system node's `run` opens no span of its own; the
  executor's per-range span, named after the system, is the per-system zone (architecture 5.1).
  `lactose-ecs` joined `[harness]`, and its tests run on SOUR's session executor.
  `crates/ecs/tests/fork.rs` holds exactly-once units, the D117 order and, for each of its two
  layouts, a recorded proof that units split across workers, on one worker and on four under
  chaos seeds with forced splits; a merge in completion order fails it under every chaos seed.
  SOUR's hash comparison cannot see a deterministic order change, so `tests/events.rs` holds the
  order against literal values, for the in-stage merge and for the next sync point. The cost
  scene at 2,000 rows records under SOUR (`lactose_sim::cost::scene`). Result on the Apple M1,
  before and after binaries built in separate target directories and run alternately, three
  rounds each, at load 17.15 → 11.88 (1 min): T₁ 9.72–9.92 → 10.15–10.61 ms, T₄ 9.71–10.13 →
  3.31–4.16 ms, 7·T₄ − T₁ 58.0–61.2 → 13.1–18.5 ms against the 24 ms that steers. `ordered`
  reductions remain milestone 5 (verification row "`ordered` reductions").

**D138. Milestone 0's unshown criteria are exit conditions of milestone 1** (§5.1, §20, §22, `lactose-task`, `docs/results`)
- Why: milestone 1's lanes began with part of section 22's milestone 0 proof not shown, and no
  decision recorded it. On the developer's Apple M1 the two checked-in runs of the benchmark
  (`docs/results/whisk-apple-m1-2026-10-09.md` at `00f1f3d`,
  `docs/results/whisk-apple-m1-2026-10-10.md` at `8cf544c`) pass the makespan ratio (at most 1.139
  at P50 and 1.206 at P99, against 1.25 and 1.5), the wake from an idle pool (P99 32.8 and 30.4 µs
  against 35) and the steal (P99 125 and 167 ns against 1 µs). They fail tick start: P99 24.5 and
  29.9 µs at 60 Hz against 20, with P50 3.7 and 2.8 µs and none of 5,000 deadlines over 1 ms. The
  quiet machine is the slower of the two states the keeper shows, and the cause is not known
  (D116). At `3264406` no x86 desktop had run the benchmark, so the x86 half of every criterion
  was unshown.
  Five verification rows gated at milestone 0 are open: the wake and tick-start rows, the
  wall-clock log of samples over 1 ms, the first run of the Linux and Windows topology parsers on
  real hardware, and Windows efficiency-core steering. Loom and Miri pass nightly.
  - *Milestone 1 was not held for them.* The criteria prove the executor. Nothing a milestone 1
    lane builds depends on an x86 figure or on the 10 µs between the measured tick start and its
    criterion: each consumer measures its own cost. Rules out reading milestone 0 as closed.
  - *Each is an exit condition of milestone 1.* It closes by a result file under `docs/results`,
    or by an owner decision that restates it, recorded as an addendum here.
  - *The x86 half closes in one session on the owner's desktop* at main's head, which the owner
    runs before the plan is approved: the benchmark and `lactose-task`'s tests. The files it
    writes pass or fail makespan, wake, tick start and steal on x86, and the topology it prints
    closes the parsers' row.
  - *Tick start gets one bounded attempt.* One lane on `lactose-task`, after the x86 numbers,
    finds what separates the two machine states or shows a keeper that meets 20 µs at P99 on a
    quiet M1 for at most 1.5% of a core. This reopens D113's rejection of a warm sleeper for the
    keeper alone; its power cost is recorded with the attempt. One hypothesis it tests, not
    confirmed: the keeper spins the last 50 µs, and a final timed park that ends late by the
    deep-idle exit the wake spike measured (P99 24 to 29 µs) passes the deadline. The same lane
    logs the wall-clock time of every sample over 1 ms. If the attempt fails, the criterion is
    restated at the 35 µs of the wake criterion in the next architecture revision, with the
    attempt recorded, as the owner decided on 14 November 2026. Rules out a second attempt,
    and a criterion that stays failed and unrecorded.
  - *Windows efficiency-core steering is re-gated to milestone 2*, where the first Windows client
    runs asset work beside frame work. It needs hybrid x86 hardware to measure.
- Driven by: the whole-project review at `6ed8461` (no milestone 1 plan; milestone 0's failed
  criterion carried without a record); `docs/plans/milestone-1.md`.
- Replaced: nothing. It records what was done without a record.
- Addendum (D151, 2026-11-16): *the x86 half leaves milestone 1's exit, and the keeper's attempt
  no longer waits for it.* The owner closed milestone 1 on the Mac. The session on the owner's
  desktop runs in milestone 2's one desktop sitting, beside milestone 1's own x86 session, and
  the x86 half of each criterion is settled there: a pass, or a remedy the planner brings to the
  owner. Its rows are gated at milestone 2. The M1's half of each stays an exit condition of
  milestone 1. The lane of the bounded attempt runs before the x86 numbers, on the M1 under
  macOS 14.7 and before that machine is upgraded. An x86 failure found in the sitting joins
  D151's finding and opens no second attempt. The rule is otherwise as decided: one attempt, or
  tick start restated at 35 µs.
- Addendum (lane `keeper`, 2026-11-16; milestone 1 exit, 2026-11-16): *the attempt did not
  reach 20 µs, so tick start is restated at 35 µs at P99 on macOS and Linux.* The hypothesis
  was wrong. On a probe build, 43 of
  the keeper's 3,020 park exits (1.4%) came from a timed wait that passed the deadline, and the
  P99 of the park's exit lateness over all its exits was 4.6 µs, while the task's P99 was
  26.5 µs. Timing probes place the lost time after the park, in one stall of about 13 to 28 µs
  on the keeper's first access past its L1 cache after the deadline (not confirmed by hardware
  counters; the review's probe saw no page fault, and a 256 KiB buffer's first read after the
  deadline stalls where its second does not). Reading one line of such a buffer on every turn of
  a 200 µs spin is meant to take that stall before the deadline: in two interleaved A/B blocks
  of the benchmark it gave P99 18.25 to 21.04 µs against 23.29 to 24.38 µs as shipped, for 0.25%
  of a core at 60 Hz and 4.4% at a 2 ms period, and a 300 µs spin gave 12.1 and 21.0 µs for 1.3%
  of a core. That is not the under 6 µs of D116's fast state, so what separates the two states
  is not found; D116 saw both at similar load. None holds 20 µs, so none ships, and D113's
  rejection of a warm sleeper stands. A longer spin without the reads does nothing: on the
  probe build, 2,000 deadlines a spin, 50 to 1,000 µs gave P99 29.6 to 32.5 µs. That sweep
  steers only. The lane's report gives one load average a spin, 1.81 to 3.14, beside figures
  of which two (50 and 500 µs) its surviving dumps, quoted here, do not repeat, so no load is
  recorded for these figures; and its 50 µs point, the shipped spin, gave 31.1 µs where the
  shipped benchmark gave 23.29 to 24.38 µs above. Within the sweep the comparison holds. Rules
  out a second attempt, as decided.
  - Replaced: on macOS and Linux, D113's tick-start figure, which becomes 35 µs at P99 at 60 Hz,
    and D113's premise that a stepped park with a 50 µs spin meets 20 µs; D144's "macOS and
    Linux keep 20 µs".

**D139. The milestone 1 plan: how its criteria are judged, what is re-gated, and the decisions that came due** (§5.2, §8.3, §9.4, §10, §12.1, §14, §15.4, §16, §18, §20, §22, §22.1, §23, `docs/plans/milestone-1.md`)
- Why: no document mapped section 22's milestone 1 criteria, or the verification rows that gate
  milestone 1, to a lane or an owner. Four criteria had nothing proving them, criterion 1 had
  been measured only on four performance cores, and several rows waited on decisions nobody had
  been asked to take. `docs/plans/milestone-1.md` is the map and gives each decision's reasons;
  these are the decisions.
  - *Each criterion keeps its own workload.* The 100k tick is the scene of
    `crates/sim/tests/cost.rs`, without physics and without the world hash; the physics phase is
    measured on its own scene; the composed tick is recorded and is not a criterion. Rules out
    reading the 4 ms as a tick with the 3 ms physics phase inside it.
  - *Criterion 1 is proven by a direct run on eight performance cores*, the owner's desktop: the
    median tick on eight frame workers at most 4 ms, one worker for each of eight performance
    cores as the executor counts them. On the M1 a projection steers and proves nothing:
    S + (T₁ − S)/8 at most 4 ms, T₁ and T_N the median tick on one and on N frame workers in one
    sitting, and S = (N·T_N − T₁)/(N − 1). On the M1 that is 7·T₄ − T₁ at most 24 ms. Rules out a
    projection standing as proof while a machine with eight performance cores is in reach.
  - *The parallel runner is two lanes, the per-chunk kernel path first, then chunks as the units
    of a graph node, released as one range that splits on steal.* Both conform to sections 5.2
    and 6 as written, and a unit's outputs live in storage the node owns, indexed by chunk. Rules
    out a scope per system, partials folded in chunk order and buffers pooled by worker slot.
  - *The netcode spike runs in one process over a seeded link and a scripted clock, and SOUR's
    architecture mode over the bytes both ends record is its x86 server.* The link delays below a
    tick and reorders within one, and the client's clock drifts, wakes late and steps by script,
    since a live link adds those and not only jitter. Rules out a second binary and a two-machine
    session, unless the bytes differ between platforms.
  - *The 32-bit scalar branch is built only if a probe on upstream 32-bit Rapier passes the
    precision half of section 16's rule.* Rules out a second vendored Rapier and a scalar switch
    in `lactose-math` built to test a rule the arithmetic says it fails.
  - *Copy-on-write snapshots are not built* (D34's condition): the cost of a slot is Rapier's
    serialisation of colliders and bodies, about 0.6 µs each to write and about 1.1 µs for a
    fixed collider to restore, which copy-on-write in `lactose-predict` cannot share. A prediction
    world holds at most 64 fixed colliders and proxies together as rows. Milestone 3 must design
    how cooked static scenery reaches the solver outside the per-tick snapshot, since
    `physics-api`'s snapshot carries the backend's whole world today (section 10, D119).
  - *The bundle's layout digest lands in milestone 1*, before the cooker: it changes the bytes
    of every baseline and overlay, and every test that pins them moves with it.
  - *The Haswell-masked run stays in section 8.3 and gates milestone 4*, with architecture mode's
    move to every pull request. Until then the nightly prints each runner's CPU model and flags.
  - *A region's asset set at milestone 1 is `Baseline::assets`.* The assets of residents the
    baseline does not hold, and a declared spawnable set, are milestone 3's, with
    `lactose-persist`'s deferral.
  - *Edit-to-playing at milestone 1 is measured on the headless binary's sketch game*, by an edit
    in the binary's crate and an edit in `lactose-app`, read against the slower. Section 22.1's
    build-time mitigation is decided only if that floor is over thirty seconds.
  - *The RHI spike is milestone 1's: a throwaway program, never checked in, that walks section
    12.1's list under MoltenVK on the M1.* Its result file marks each "no" as MoltenVK's or as a
    design question, and the conformant reference run under lavapipe is milestone 2's, with the
    Vulkan backend's first Linux job. `lactose-rhi-api`'s facade and `lactose-rhi-null` move to
    milestone 2, behind its MoltenVK, KosmicKrisp and native Metal spikes, so the facade is
    written once with every spike's result; the next revision moves `rhi-null` in section 22.
    Rules out a facade and a null backend with no consumer, written before the spikes that amend
    them, and FFI code outside section 21's crates.
  - *A measurement that proves a criterion is a file under `docs/results`* with its machine,
    date, commit, topology and load, written by `cargo xtask measure`.
  - *Re-gated*: the physics phase's stall on render recording to milestone 2; how a re-spawned
    body presents to milestone 2; the directory sync on other file systems to milestone 4;
    `ordered` and per-region reductions to milestone 5. Durability after a power loss is stated
    as each platform's contract and is not measured.
- Driven by: the whole-project review at `6ed8461` (its findings on the missing plan, the
  unproven criteria, the unrecorded measurements, the bundle digest, the asset set and the
  Haswell run); the owner's decision of 14 November 2026 to plan before revision 3.3, and the
  owner's answers of the same day (the desktop has eight or more performance cores; criterion 1
  is the tick without the physics phase; the netcode spike runs in one process; `rhi-api` and
  `rhi-null` move to milestone 2; tick start is restated at 35 µs if the keeper's attempt
  fails).
- Replaced: nothing in `docs/architecture.md` until the next revision, which states what
  criterion 1's tick excludes, the spike's sentence and the sentences
  `docs/plans/milestone-1.md` section 8 lists.
- Addendum (lane measure, 2026-11-15; review rounds 1 to 3): *`cargo xtask measure` is the
  command that writes them.* `--all` runs every measurement and a name runs one
  (`tools/xtask/src/measure.rs`). Each writes `<measurement>-<machine>-<UTC date>.md`, and a
  `.json` where it printed figures, with the header of the plan's section 4. A measurement that
  fails to run is reported, the rest still run, and the command exits 2. A threshold a file
  states, the task benchmark's pass and FAIL verdicts included, is never a failure of the
  command. A test's figures are its standard-output lines `measure: <name> <value>`, the only
  contract between test and command, so a test also runs by hand; a test that prints none, or a
  line that does not read, fails its measurement. N is the performance cores the platform
  reports or, on a part that reports no core types, its physical cores, at most eight;
  `LACTOSE_MEASURE_WORKERS` overrides it with a count above zero, empty is unset, and the header
  records it. `--short` cuts repetitions and marks its files `-short`; `headless-120` and
  `edit-to-playing` are neither cut nor marked. Edit-to-playing edits a detached worktree of
  HEAD under the target directory, never the developer's tree, so it measures HEAD and its
  Commit row carries no `-dirty`; the worktree's own target directory, 1.4 to 2.2 GiB, is kept
  for the next run's warm build. In the cost tests a system's time is the sum of its graph
  node's range spans, which is work and not wall time on several workers, and a node's last
  range also holds its `finalize` and the `units` of the nodes it releases, so per-system
  figures overlap by them; an exclusive system's is its `casein` span, inside its sync point's
  node. Every figure the lane's runs printed was taken on the M1 under agent load; they steer
  and prove nothing.
- Addendum (lane spike-net-file, 2026-11-15; review rounds 1 and 2): *criterion 7's result
  file.* `cargo xtask measure spike-net` runs the netcode spike's eight ten-minute replays
  (every `ten_minutes_of_` test of `crates/app/tests/spike.rs` except the claim on approach,
  which the milestone 1 plan leaves unrecorded) in release, one `cargo nextest run --retries 0`
  each, and writes one pair of files. Each replay prints its report as one JSON object; the
  files carry its values as figures `<scene>.<clock>.<key>` (the clock `clock_script` or
  `server_clock`, nested keys joined by dots, an array as its JSON text), each float the printed
  value bit for bit (serde_json's `float_roundtrip`), and the replay's seconds from its first
  line of output to its report as `<scene>.<clock>.wall_s`. Each report counts
  `server_frozen_ticks`, the server frames from the region's load to the end in which any loaded
  region was not `Simulated` or the spike's region was not loaded, and
  `prediction_fixed_and_proxies`, the most fixed colliders and proxies the prediction world
  held, over all its regions, after a client frame; the measurement fails, naming the replay and
  its count and writing no file, unless every replay's `server_frozen_ticks` is 0, so that no
  correction rate is a server-`Frozen` region's (section 9.4), and every
  `prediction_fixed_and_proxies` is at most 64 (plan decision 5.5). The header's "Server's
  regions" and "Prediction bound" rows, written only after those checks, state both. `--short`
  keeps the dynamic capsule on each clock, about 27 s of the eight's 234 s on the M1 under load:
  a replay is ten minutes of ticks however it runs, and the cut leaves the runners' short job
  inside its 120 minutes with room (an uncut run is estimated at 6.5 to 9.5 minutes on a runner
  from run 43659357193's rollback timings, 1.7x and 2.4x the M1's), so the workflow is
  unchanged. Every measured test also runs with `--retries 0`, and a figure name printed twice
  fails its measurement. This amends the "lane measure" addendum: for `spike-net` the contract
  is the report's one JSON object, and its replays run on the spike's four workers whatever
  `LACTOSE_MEASURE_WORKERS` says, as its header states; and its two counts are the one place the
  command fails on a figure: they decide whether the file stands, not whether criterion 7 is
  met, so the rule that a threshold a file states never fails the command still holds for every
  criterion's figures.

**D140. Architecture revision 3.3: the project review's findings against the document, and the milestone 1 plan's rulings written in** (§1 goal 7, §2 Graphics, §3, §4, §8.1, §8.2, §8.3, §9.4, §10, §12.1, §13, §14, §15.1, §16, §18, §20, §22, §22.1, §23)
- Why: the whole-project review at `6ed8461` found sentences of the architecture that the
  tree, the tier file or the process in force contradict, and D139 took decisions the
  document did not yet state. `docs/plans/milestone-1.md` section 8 lists both, each with its
  recommendation, and the owner approved it on 14 November 2026. Finding ids below are the
  ones that plan uses. The revision edits `docs/architecture.md` for each and changes no code.
  - *The server links no RHI backend, the null one included* (§2 Graphics, §12.1; finding
    C2). `[server_denylist]` in `crate-tiers.toml` names `lactose-rhi-null` and the tier check
    enforces it, while sections 2 and 12.1 still gave the null backend to the server. The null
    backend is for tests and graph unit tests. Rules out an `app-server` edge to
    `lactose-rhi-null`, and a null backend shaped by what a server needs.
  - *`rhi-null` is milestone 2's* (§22; D139 and the owner's answer of 14 November 2026). It
    leaves row 1 for row 2, beside `rhi-api`, whose facade it implements.
  - *A crate other crates are written against gets a facade first, and its implementation and
    each backend are lanes of their own* (§1 goal 7, §20; finding C10). This is the process of
    `docs/agents.md` and of every facade decision since D114. An interface crate a backend
    implements is frozen once its first backend passes its conformance suite, a null or test
    backend not counting, and every such crate ships a suite: `physics-api`, `asset-api`,
    `rhi-api`, and `net-host` for `net`'s transports, due with `net` at milestone 4. A lane is
    one crate, or one change whose brief names the crates it crosses. D66's reason, that
    interface-first with one crate per task deadlocks on backend-driven crates (R1-17), no
    longer holds: a facade is reviewed, not frozen, its backend's lane amends it in the same
    change (section 20), and it freezes only on a real backend's conformance run. Rules out
    one task owning an interface and its first backend, interface-first for three named
    crates only, a conformance suite owed by `net-api`, and `rhi-api` frozen on `rhi-null`.
  - *A derived value is rebuilt after a load by the system that owns it* (§15.1; finding D7
    of the review). No `on_load` hook exists in `lactose-ecs`, `lactose-sim` or
    `lactose-persist`; the physics sync writes its handles, and a loaded row holds the
    baseline's value or none until its owner runs. Rules out a load hook.
  - *A prediction world's region is `Frozen` until its asset table is published and
    `Simulated` after, never `Replicated`* (§9.4; finding S1 and the client fix round's
    reviews). Kernels run and bodies step only in a `Simulated` region, so a prediction world
    loaded `Replicated` predicted nothing. `app` directs the modes from the frames it folds;
    the activation policy runs on the server alone. A region the server holds `Frozen` with
    its table published is simulated on the client all the same, because `RegionChange`
    carries no mode, and only a frame that carries rows of an entity the client predicts
    there corrects that entity. The server sends a claimed entity whole on each update,
    changed or not (section 9.4's reconciliation rule and `lactose-net-host`'s whole-send
    rule, D121), so each update corrects it while the server holds the region `Frozen`; a
    sender of changed rows alone would leave it uncorrected until the next full frame. A mode
    variant is a `lactose-net-api` change, decided before `lactose-net`'s packer sends region
    changes. Rules out a prediction world under the activation policy, reading a
    server-`Frozen` region as mirrored, and a packer that sends a claimed entity only when
    its rows change.
  - *A NaN in a persistent column is asserted in debug builds by the world hasher, when it
    hashes a persistent type, and by the save's serialiser, when it diffs a live world's
    export* (§8.2; finding C1). The sentence stays and gains its place. Rules out a check at
    every write, a scan of the persistent columns at a sync point, and an assertion at a
    decode: a NaN a document or a frame carries is the writing build's defect, which the
    reading build's next hash or save asserts. The assertion is not in the code yet; it lands
    with the lane that carries binds across a save, which edits both crates.
  - *The naming rule covers modules, constants and statics, and test code is held to it* (§3,
    §23; finding C9, part b). A test or bench target is a thing you run and may carry a
    codename (`tests/sour.rs`, `benches/whisk.rs`); nothing declared inside one does, a test
    function included. Rules out a test-glue exception. The renames are a lane's: `struct
    Sour` in nine test files, `SOUR_GAME`, `sour_frames`, `sour_run`,
    `a_headless_run_under_sour` with its session string, the systems `sour_drive` and
    `sour_move` with their labels, `lactose-persist`'s `tests/sour` module and the five
    `silo_*` functions of `crates/io/tests/sketch.rs`.
  - *The Haswell-masked run stays in section 8.3 and gates milestone 4* (§8.3; finding X6,
    D139). Until it is wired the nightly prints each runner's CPU model and feature flags
    beside its hashes, and a comparison that differs between two x86 hosts wires it at once.
    Rules out striking the run.
  - *How milestone 1's criteria are read* (§22; D139). The 100k tick runs on eight frame
    workers, one for each of eight performance cores: physical cores of the fastest class on
    a hybrid part, eight physical cores on a part that reports no core types. It excludes the
    physics phase and the world hash. The netcode spike runs in one process over a seeded
    link and a scripted client clock, and its x86 server and aarch64 client are SOUR's
    architecture mode over the hashes and packet bytes both ends record. The table's row
    keeps its words; a paragraph under the table gives the reading.
  - *The physics phase's stall on render recording is measured at milestone 2* (§16; D139).
    Nothing records a frame before `render-graph` exists.
  - *Milestone 1 measures the floor of edit-to-playing* (§18, §22.1; D139). No game crate
    exists before milestone 5, so milestone 1 measures an edit in the headless binary's crate
    and one in `app`, read against the slower. The build-time mitigation is decided at
    milestone 1 only if that floor is over thirty seconds, and asked again at milestone 5 on
    the game crates. Rules out closing the question on a floor.
  - *A region's asset set is the baseline's assets, those of resident entities the baseline
    does not hold, and a spawnable set the baseline declares* (§14; finding D6 of the review,
    D139). A spawn that names an asset outside the table is a tick-stamped asset failure.
    Until streaming lands in milestone 3 the set is the baseline's alone. Rules out a runtime
    spawn or a migrant whose assets no table holds, and a silent miss. How `persist` reads the
    residents' references, where the baseline declares the spawnable set and how a table is
    resolved again when a resident migrates in are milestone 3's.
  - *Copy-on-write snapshots are not built, and a prediction world holds at most 64 fixed
    colliders and proxies together as rows* (§9.4, §10, §13, §23; D139). A slot's cost is
    dominated by the backend's bytes. The bound keeps a slot's take inside section 22's
    100 µs budget; it is a content rule that nothing enforces, and the milestone 1 slot
    measurement, proxies included, confirms it or changes it. Milestone 3 designs how cooked
    static scenery reaches the prediction world's solver outside the per-tick snapshot, which
    is when section 13's shared shapes reach that world.
  - *A measurement that proves a criterion is a file under `docs/results`, written by
    `cargo xtask measure`* (§4, §20; D139). Rules out a criterion proven by a number in a
    verification row or a lane's report.
  - *Section 20's Miri sentence names what the nightly runs*: `core`, `task` over each deque,
    `ecs`, `input-host` and `net-host`.
  - *Not changed.* Section 22's milestone 0 tick-start criterion waits for the one bounded
    attempt of D138. Section 8.3's sentence on hashing `physics-api::snapshot` bytes is
    amended by the merge that records them. The status line and section 8.1 name the
    revision.
- Driven by: the whole-project review at `6ed8461` (its findings C1, C2, C9, C10, S1 and X6,
  and findings D6 and D7 of its D-series); D139 and `docs/plans/milestone-1.md`, section 8;
  the owner's answers of 14 November 2026; the client fix round's reviews, for what a
  server-`Frozen` region costs a client; the revision's own review, whose probes placed the
  NaN assertion.
- Replaced: D51's "a server binary that must not link Vulkan" as a reason for the null
  backend; D83's denylist is the rule. D66's vertical slices for backend-driven crates, with
  section 20's interface-first rule for `asset-api`, `input` and `present-api` alone and its
  "every `-api` ships a conformance suite"; D66's three tracks, week-one facade and netcode
  spike stand. Section 22's placing of `rhi-null` in milestone 1. Supersedes D82's "milestone
  1 measures the stall the step imposes on render recording". Section 18's "measured per
  platform in milestone 1" (D68) becomes a floor at milestone 1 and the game crates at
  milestone 5. Supersedes D34's "It is built only if the milestone 1 measurement of
  prediction-world snapshot cost exceeds its budget" and its premise that a full copy is
  small: a slot's cost is the backend's bytes, which copy-on-write cannot share, so a slot
  over budget changes the bound, not the representation. D81's asset set is widened, not
  reversed. Section 15.1's `on_load`, a hook that was never built.
- Addendum (lane c9b-renames, 2026-11-15): *the renames are done.* The glue struct of the SOUR
  tests of `lactose-anim`, `lactose-input`, `lactose-net-api`, `lactose-net-host`,
  `lactose-physics-api`, `lactose-physics-rapier` and `lactose-predict`, and of
  `lactose-persist`'s shared module, is `SessionSetup`, since physics-api's shared test module
  already names its own type `Harness` in three of those files (`lactose-sim` keeps the
  `Harness` it had); `lactose-persist`'s `tests/sour` module is `tests/glue`. `lactose-anim`'s
  systems are `drive_anim` and `apply_root_motion` and their set `test::movement`, and its clips
  `crowd/walk`, `crowd/run` and `crowd/jump`. `lactose-app`'s `SOUR_GAME`, `sour_frames`,
  `sour_run` and `a_headless_run_under_sour` are `STEERED_GAME`, `steered_frames`,
  `recorded_run` and `a_recorded_headless_run`, its session string and `[harness] tests`
  following. The five functions of `crates/io/tests/sketch.rs` are `store_*`, and
  `lactose-asset`'s test helper `silo_events` is `store_events`. The clip names moved the two
  anim scenes' recorded hashes, since their asset ids are in the region's pinned asset table,
  which the world hash encodes (section 8.3), and nothing else; the label renames moved no hash.

**D141. What a client world gets from the stream: one entity per tombstone and move, and a claimed entity's transient components by key** (§6, §9.3, §9.4, §15.1, `lactose-ecs`, `lactose-net-api`, `lactose-predict`, `lactose-anim`)
- Why: the whole-project review of milestone 1 found two ways a client's row differs from the
  server's entity that no frame corrects. S3: `OwnedBy` is persistent and not replicated, so a
  client holds edges as old as each region's document, while `World::despawn` and
  `World::move_to_region`, which both staged-state hooks called, take the tree; a tombstone or a
  move of a former owner took a released item with it on the client alone (the probe: the server
  has the item live in region 7; the prediction world has it gone, or moved to region 2 with the
  owner), and no later row brought it back. S4: a row the stream builds holds replicated
  components only, a region document also restores transient presence (D129), and a kernel runs
  on a row only if the row has every component it names; so `anim::advance` and
  `anim::evaluate`, which name `RootMotion` and `SimPose`, never ran on a claimed character
  built by a claimed spawn, a late echo or a correction's re-spawn, and two test suites hid it
  by sending unreplicated components as values in a join frame. Each choice below is a contract
  in the four crates' READMEs, written as a facade before the lane `stream-impl`.
  - *A client's hooks and corrections apply a tombstone or a move to the one entity it names,
    and the two methods that do it are a client's alone.* `World::despawn_alone` and
    `World::move_alone_to_region` do to one entity, in a `Client` or a `Prediction` world, what
    `despawn` and `move_to_region` do, leaving what it owns in place with its `OwnedBy` as
    written: a reference to an entity that is not live, or an owned entity in another region
    than its owner. Both hooks, in a full and a delta frame, in a predicted tick and a replay,
    an upsert's and a release's move, `lactose-predict`'s corrections and its despawn of an
    unechoed predicted spawn call them and never the cascading forms. Nothing is lost: the
    server's structural log holds a `Despawned` or a `Moved` entry for every entity of a tree,
    and the packer turns each into an entry of its own. It costs the wire nothing, the save path
    nothing (no document changes, and D133's break of a cycle at a client's load stands) and the
    rollback nothing (two ordinary logged writes, snapshotted and replayed entry by entry). A
    `Server` world refuses both with `Unsupported`, before it looks at the key or the region and
    with nothing changed. A despawn is a death where an unload keeps the owner's alias: after
    `despawn_alone` of a bound predicted origin the next rollback horizon, which a server sets
    at every step, prunes the alias, the owned row's `OwnedBy` then names no `NetId`, and the
    row's region cannot be exported, so it never unloads, the save fails, and D133's rule that a
    region's export is always an overlay breaks (the review's probe, under every layout; an
    unload of the owner's region and the cascading `despawn` never reach that state). A server
    is the one kind that exports, and nothing on a server applies another world's log; a client
    exports nothing, and there the reference dangles as any may until its owner returns.
    Accepted: the entries of one tree may arrive in different frames, since a cap makes sends
    partial, so an owned entity outlives its owner on the client by that interval; an unechoed
    spawn's own unechoed spawns go at their own input ticks; and an owned entity that a region
    document placed and whose handle the client does not hold stays after its owner's tombstone
    until the region unloads or a full frame, the open item of `lactose-net-host` that the
    cascade hid when the edge happened to be fresh. Rules out the cascade on any path that
    applies the server's statements; a switch on the world's kind inside `despawn` (a
    `[server, prediction]` kernel's `Commands::despawn` must mean one thing in both worlds);
    keeping a despawned owner's alias for as long as a reference names it, as an unload does (it
    would also have closed the direct-write hole of the next bullet, but an alias would be held
    as long as a stale edge lasts, in every kind, a server could drop an owner from under what
    it owns, against §6, and the stored origin would differ from the `Net` key a fresh process
    stores, since no save carries a dead entity's bind); and unlinking the owned entities before
    the owner's despawn (it would write rows the server did not).
  - *A server stores no `OwnedBy` its export cannot write.* The export writes an owner as a
    `NetId`, so a stored owner that is a predicted origin needs its alias for as long as it is
    stored, and the horizon prunes a despawned origin's alias. Command apply empties a reference
    to an entity that is not live; a direct write does not. `World::insert`, `insert_erased`,
    `spawn` and `spawn_erased`, and `load_region` for an owner outside its document, keep a
    reference to a missing entity and store a bound `Net` key as its predicted origin, also when
    that entity has been despawned. So on the code this entry was written against a `Server`
    world reaches, without the alone forms, the state they are refused for: an `OwnedBy` written
    or loaded with a despawned predicted owner before the horizon passes, or written with a
    predicted origin that has no alias, is a row whose region cannot be exported (the review's
    probes and the architect's, under every layout; the seeded histories of
    `crates/ecs/tests/ownership.rs` fail as soon as they pass a server's per-step horizon; no
    shipped server code writes `OwnedBy` directly, and sim never loads between a despawn and the
    next horizon). The rule, in a `Server` world, on those five paths, for `OwnedBy` alone: an
    owner that is a despawned predicted entity whose alias the world still holds is stored as
    its `Net` key; an owner that is a predicted origin with no alias, live or not, is refused
    with `InvalidData` and nothing changed; every other owner is stored as before, an unloaded
    one under its origin, whose alias an unload keeps, and an owner that the same document loads
    under the key the load gives it. The `Net` key is what the export writes and what a fresh
    process that loads the save stores, so no stored byte depends on when the horizon passes,
    and a load inside the window, which stored the origin where a fresh process stores the `Net`
    key, agrees with it (§15.5). With the refusal of the alone forms, D133's invariant then
    holds on every path of a server. It is `OwnedBy`'s rule alone because no other reference is
    exported through a `NetId`: every other reference field is exported as stored, and a
    replicated one must hold on a client the bytes the server holds. It is a server's rule alone
    because a server is the one kind that exports and a despawned entity never returns there; on
    a client an entity the hook despawned may return, and its origin key is what the return is
    found by. Rules out keeping a despawned owner's alias while a reference names it (the bullet
    above); rewriting the references to a despawned origin when its alias is pruned, the inverse
    of a bind (the stored bytes would change as the horizon passes, so a save taken inside the
    window and its fresh load would differ until the next step, and a write that names an origin
    with no alias would still be stored); emptying the reference as command apply does (a direct
    write cannot tell a despawned plain `Net` owner from an unloaded one, so the rule would hold
    for predicted owners alone); and the rule on every reference or in every kind (a client's
    replicated row must store the predicted origin the server stores, whether or not the client
    has bound it).
  - *`OwnedBy` stays persistent and not replicated.* Replicating it would not close S3 by
    itself: sends are partial, so an owner's tombstone can arrive before the row that removes an
    edge, and a cascade would still take the released entity. What it would cost: a `StableKey`
    image for every owned entity on every whole send and in every packet of a claimed one; the
    protocol hash, its pins and every recording made under them; and three things designed
    first. A row can arrive before the removal that makes it legal, so `insert_erased` refuses
    it under D133's forest, the hook skips it and a claimed entity's correction is refused at
    every frame. A client would write the column from two sources, a document's owner resolved
    through the client's binds and a row's stored origin key, which disagree for an owner whose
    bind the client lacks until the binds decision settles finding D1. And `OwnedBy` would join
    the reconciliation record. A static assertion in `lactose-net-api` pins the policy, so a
    change of the flag meets this entry. Rules out replicating `OwnedBy` at milestone 1; it
    stays the named change for a game that reads the server's ownership on a client (D122,
    D133).
  - *Open: a prediction system's own cascade.* A `[server, prediction]` kernel's
    `Commands::despawn` or `Commands::move_to_region` of a claimed owner still takes, at apply,
    what the prediction world's edges say it owns, a document's and those predicted commands
    wrote: a proxy the server released is gone from the prediction world, or moved to a region
    the frames never placed it in, until a whole send or a full frame (the replicated world,
    which runs no system, keeps it), and an entity the server gave the owner since is missed. A
    tombstone does not end it: `owned_by` lists by the stored key, so an owner the hook
    despawned alone and that returns, by a re-entry spawn, which carries its origin key, or by a
    region's next document, owns again what a stale edge says it owns, whatever the ring's
    depth; only a bound owner spawned again under its bare `Net` key, which no hook does, owns
    it again only while its alias lives. No shipped system despawns or moves an owner, and the
    spike's thrown bodies own nothing. The one candidate known, the ECS's, is that in a
    prediction world the cascade stops at an entity the local player has not claimed. It is a
    switch on the world's kind at command apply: taking it would reverse, for the predicted
    path, this entry's rule that `Commands::despawn` means one thing in both worlds, on the
    ground §9.4 gives for kernels (a prediction world predicts claimed rows only). No candidate
    without a switch is known, since stopping at unclaimed entities in every kind would change
    what a server's despawn takes. Decided with a replicated `OwnedBy`, before a game predicts
    an owner's despawn or region move (`docs/verification.md`).
  - *A claimed entity's unreplicated transient components travel as a statement by key, in the
    frame.* `StagedFrame::transient` maps an origin key to the set of the entity's components
    that are transient and not replicated: the server's entity has exactly these. Presence and
    never a value, since such a column is zero at every input sync point on both machines. The
    packer keeps each entity's set in its mirror from `StagingFrame::transient`, which the
    gather fills (a `Spawned` log entry names no component, so the packer cannot derive it), and
    puts a statement, the empty set included, beside every spawn whose slot is `None` and beside
    every claimed entity's exact rows; so a frame that states a claimed entity's replicated
    components states its transient ones, and `lactose-predict` builds or corrects the entity
    from that frame alone, a re-spawn from exact rows included. Bounded: a set names a component
    once, and only registered components that are transient and not replicated, at most as many
    as the registry holds (three in the engine); the receiver refuses a packet whose statement
    names any other and a hook skips such a key. Deterministic: read by key and never by chunk
    or row, held in ordered maps, applied in ascending component key order, and inserted as zero
    bytes, which registration guarantees valid for a transient type. On the wire one bit per
    such type, in the registry's key order, is enough; the encoding is `lactose-net`'s. The
    protocol hash does not move: no registered type changes, the candidate types and their order
    follow from the covered types' key, persistence and tracking, and `PROTOCOL_VERSION` names a
    framing that does not exist yet, so the engine pin in
    `crates/app/tests/proof/registration.rs` and `lactose-net-host`'s pins stand. Rules out a
    list on `StagedSpawn` (a frame's exact rows need the statement too, and a new field would
    break every constructor in five crates' tests and the spike written beside this round, where
    a frame's field breaks none); zeroed images among a spawn's components, as a document
    carries presence (904 zero bytes a frame for one sim pose, and a component list whose
    entries mean two things); a statement of every transient component, replicated ones included
    (two statements that can disagree); and a value on the wire.
  - *The statement is for where kernels run, and it is exact.* In a client's worlds a kernel
    runs on the rows the local player has claimed in the prediction world and nowhere else. The
    prediction world's hook and corrections alone read the statement. Wherever they act on a
    claimed spawn or on a frame's exact rows (a full frame's spawn, a claim applied at once to
    an entity that was not claimed, a correction's write or re-spawn) they leave the entity with
    the transient components stated: a named one the row lacks inserted zeroed; a named one it
    has left untouched, since the input applier, which runs before the hook, or a kernel may
    have written it this tick; an unreplicated one the statement does not name removed; and a
    replicated transient one that the spawn's components or the exact rows do not name removed
    as a recorded component is. A frame that holds no statement for an entity states nothing of
    its unreplicated transient components and they are left as they are, so every frame built
    before this entry, the spike's stand-in packer's among them, behaves as it did. A statement
    travels with its fact: exact rows folded into a kept claimed spawn replace its statement
    when their frame holds one, and keep it otherwise. The replicated world's hook does not read
    it and a proxy gets none: each would be a column in every ring slot for no kernel. This
    narrows D122's addendum ("never `Teleported` or a transient component"): never `Teleported`,
    and a transient component by presence alone. Rules out an additive statement that never
    removes (a transient component the client has and the server does not would run a kernel on
    one side at every tick, corrected at every frame and never converging), and applying it to
    proxies or in the replicated world.
  - *Presence is written, never compared.* It is not in the ring's record, so a difference in
    presence alone is no correction point; every correction that writes an entity's claimed
    spawn or exact rows writes its presence, and a rollback writes every fact at its tick, so
    the first correction a difference causes removes it. A difference in presence alone causes
    none: where the kernels that match a component write nothing recorded (`anim::evaluate`
    writes `SimPose` alone), a `[server]`-only system that removes it from a claimed entity is
    not followed until a full frame, whose spawn of the entity applies the statement, or a
    correction something recorded causes, while the entity stays claimed. Presence in the
    record, compared as a component's presence is, is the fix if a game needs it, at one lookup
    per claimed entity, tick and transient type. Applying a statement at once in a predicted
    tick is ruled out: it would put an older server tick's presence on a newer predicted state.
    A transient component that only a client system adds to a claimed entity does not outlast a
    correction: such a component is `derived`.
  - *A hook writes replicated components alone.* A component of a spawn, or a row, that the
    registry lacks or holds as unreplicated is a sender's defect, logged and skipped, in a full
    frame as in a delta frame, where before a full frame's spawn wrote whatever it carried.
    Rules out the way the gap was hidden: `lactose-predict`'s test join frame sent the derived
    `Trail`, and `lactose-anim`'s sent `RootMotion` and `SimPose` as values.
  - *A derived component is added by the system that owns it.* It is never stated, as a save
    carries none for a runtime entity (D129, §15.1). A prediction system that needs one adds it
    with a kernel over the rows lacking it (`Without<T>`, `Commands::set`, no `writes = [T]`,
    which the schedule refuses beside `Without<T>`), in every world its readers run in, with the
    value computed from the row as it is rather than a default, since a `Changed` reader has
    already passed the write that made the row; a reader in the adder's own stage sees the
    component a tick later and takes `Option` if it cannot lose that tick. `lactose-predict`'s
    README states the rule.
  - *`lactose-anim` adds no kernel.* The review proposed one over the rows lacking `RootMotion`
    or `SimPose` in the interim. There is no interim: the statement and the hook's use of it
    land together, and no packer ships before `lactose-net`. And it would be wrong: whether a
    character has `SimPose` is the game's choice (one without it is not evaluated), which a
    kernel cannot tell from a loss, and both are hashed columns that a `[server, prediction]`
    kernel would add to a server row spawned without them. Static assertions pin the two as
    transient and not replicated.
- What the design reviews changed. The first (1 serious, 5 minor; `d93066a` was the facade
  before it): the two methods refused in a `Server` world, where the first text ruled a kind
  check out on the ground that the state they leave is one the world already accepts, which the
  review's probe showed false on a server; `owned_by` stated by the stored key, and with it that
  an owner's return revives a stale edge; the candidate for the predicted cascade named as the
  kind switch it is; the case in which presence does not converge; amendment A4 narrowed to a
  frame that holds a statement; and the fold of exact rows that carry no statement. The second
  (2 minor, one of them a hole already on main; `eeda771`): the rule for a server's `OwnedBy`,
  since a direct write reached the unexportable state without the alone forms; and a full frame
  as what follows a presence change.
- To measure with `net`'s packer: the statement's bits per claimed entity per packet; the
  gather's reads at a region load, at most one `World::get_erased` per spawned entity and
  unreplicated transient type.
- Proof, for the lane `stream-impl`: the review's two probes as tests,
  `a_released_item_survives_its_former_owners_tombstone` (in `lactose-net-api` and
  `lactose-predict`) and `a_claimed_spawn_carries_its_transient_components`, with the rows of
  "Proof for D141" in the three READMEs. In `crates/ecs/tests/ownership.rs`:
  `the_alone_forms_are_refused_in_a_server_world`; the seeded save and load histories pass a
  server's per-step horizon, `set_rollback_horizon(tick + 1)`, after each operation (they fail
  on the code before the rule, at a write that names a despawned predicted owner), with a
  `despawn_alone` and a `move_alone_to_region` operation that are refused in them and an
  operation that despawns an entity and names it as an owner before the horizon;
  `a_server_stores_no_owner_it_cannot_export` (the four direct paths, by either key, inside the
  window and after it, a live unbound owner, an unloaded one, and a client's worlds unchanged);
  `a_load_inside_the_window_stores_what_a_fresh_process_stores`;
  `despawn_alone_leaves_what_the_entity_owned` and `move_alone_moves_one_entity` in `Client` and
  `Prediction` worlds.
- Driven by: the whole-project review of milestone 1 (2026-11-14), findings S3 and S4 and their
  probes; `docs/plans/milestone-1.md`, lane `stream-design`; its three design reviews
  (2026-11-15; the third found nothing to change).
- Replaced: D133's "no engine crate reads a replicated entity's `OwnedBy` on a client"; D122's
  addendum "never `Teleported` or a transient component" for a claimed spawn; the cascading
  calls in both hooks' contracts (D121, D122); architecture §9.3's "applied through
  `move_to_region`".
- Addendum (D142, lane binds-design, 2026-11-15): a server's step passes the horizon over its
  own despawns when it ends, so on a server the window of the rule's first clause is the rest of
  the despawning step, or the whole of the next step for a despawn through `world_mut()` between
  steps.
- Addendum (lane stream-impl, 2026-11-15; review rounds 1 and 2): implemented in `lactose-ecs`,
  `lactose-net-api`, `lactose-predict` and `lactose-anim`.
  - Where the server's rule holds:
    - On the four direct writes, through `World::exportable_owner`, before the equal-bytes test.
    - At command apply: a predicted origin with no alias is dropped and logged as a cycle is; a
      dead owner is emptied, as any reference to a dead entity is.
    - At `load_region`, for an owner outside the document. That is an `OwnershipChange`'s owner
      and equally the document's own `ecs::owned_by` component, which a load stores as it stores
      the record's. In every kind of world, a load refuses with `InvalidData`, nothing changed,
      a component that names a key other than a `NetId`.
  - D141 assumed that a despawned entity never returns inside the window. It may: by `spawn` or
    `spawn_erased` under either key, by a predicted spawn at command apply whose alias is held,
    or by a load of its region. A `Server` world then rekeys what the rule stored under the
    `Net` key to the origin, so the tree follows the owner again and the stored bytes equal a
    fresh process's after the horizon.
  - A bind made while the origin is despawned inside the window, a re-bind of the held pair
    among them, rewrites nothing, so the rule survives it.
  - While the owner is dead and its alias held, `owned_by` and `referrers` under either key list
    nothing for a row the rule rewrote.
  - The presence rules live in a private `presence` module of `lactose-predict`. They run in
    ascending registry key order, for claimed entities only. A statement key that is not a
    transient unreplicated component is logged and dropped: a warning live, a debug line in a
    replay.
  - The fold: a Claimed or Rows fact with no statement inherits the kept whole fact's statement,
    and Rows folded into a kept Claimed replace its statement.
  - `moves_apply_once_and_an_owned_entity_follows_its_owner` (`lactose-net-api`) is replaced by
    `moves_apply_once_each_to_the_entity_it_names`.
  - The spike's digest stays 8db4551c007e6410 until `net`'s packer sends statements.

**D142. Binds across a save: a world that starts from a save holds the save's binds before its first region loads; the `NetId` counter stays above every runtime `NetId` a world is given; no world resource holds an entity reference** (§6, §7, §8.3, §10, §15.4, §15.5, `lactose-persist`, `lactose-sim`, `lactose-ecs`, `lactose-app`)
- Why: the whole-project review of milestone 1 (finding D1) found that a fresh process which
  leaves an owner's region unloaded stores another `OwnedBy` than the process that saved, when
  the owner has a predicted origin, and hashes apart from it until that region loads. An owner
  is exported as its `NetId` and stored at a load as the origin key that `NetId` names in the
  loading world; the saving world holds the bind of an unloaded predicted entity, and nothing
  gave it to a fresh one (the probe: `Net(n)` and 0xc1c0746bb48b2e63 against `Predicted(k)` and
  0x94c4c025045e97dd, converging once the owner's region loads; the control with a plain `Net`
  owner matches). Under `Anchored` a partial load is the normal resume, a journal replay from a
  checkpoint loads the same way, and D141's rule for a server's `OwnedBy` reads the same binds
  at a direct write. Two rows were open beside it: what a bind or a restore does to a reflected
  world resource, and a server world's direct spawn above its counter. Each choice below is a
  contract in the four crates' READMEs, written as a facade before the lane `binds-impl`.
  - *A saved world's binds are read from its sections, and a world that starts from it is built
    with them.* `Loader::binds(sections)` gives the prediction key and `NetId` of every entity
    the sections hold with a predicted origin, from each record that carries
    `ecs::predicted_origin` (a `Spawn`; a `SpawnFromBaseline` or an `AddComponent` for a
    predicted entity bound to a cooked ID). `SimulationBuilder::binds` binds them at `build`, in
    ascending prediction-key order, before anything is inserted. `build_server` does both for a
    `Start::Loaded`, over every saved region, queued or kept; `load` makes the call once so a
    spliced save fails before any world exists. A save always held them, entity by entity, as
    the component D114 persists; what was missing was the load's use of them before its first
    region. Reading them at the build keeps them equal to the regions the start is given, since
    a `SavedWorld`'s regions are a public map. Rules out carrying the binds in `SavePoint` and
    the container header: a second copy of what every section states, which a reader must hold
    equal to the sections or trust over them, a format bump with new golden bytes and an ECS
    call to enumerate the bind table, for nothing the sections lack while every section is in
    memory; it is the named change for a store that is not (milestone 3). Rules out binding from
    `app` through `world_mut()` (an unjournaled edit a replay driver would repeat by
    convention), a `TickInput` field (the binds are start state like the tick and the counter,
    and a checkpoint would still need its own copy), relying on the convergence at the owner's
    load (`Directed` reaches it in its first frame, `Anchored` may never), and writing the owner
    as stored (a bundle format change that still leaves the fresh process without the binds
    D141's rule reads).
  - *Which binds: the bind of every entity the save holds, loaded or kept, and no other.* Not
    only those a saved reference names: D141 refuses, in a `Server` world, a direct `OwnedBy`
    write whose owner is a predicted origin with no bind, so a world missing the bind of an
    unloaded entity that no row names yet differs from the one that saved at the first such
    write. Not the bind of a despawned entity: no section holds it, and no server holds it past
    the end of the step that despawned it, or of the next step for a despawn through
    `world_mut()` between steps, an unjournaled edit. Rules out per-section owner origins: they
    restore the stored bytes of loaded rows and not the table a direct write reads, and need an
    export field, a section change and the relevance message.
  - *Between steps a server holds no bind of an entity despawned in a step.* `Simulation::step`
    on a `Server` world ends with `World::set_rollback_horizon` at the tick after the one it
    ran, in place of the call before the run with the current tick, which left the binds of a
    tick's despawns for the whole of the next. A server never rolls back, so nothing there waits
    on them. With them gone, and no unjournaled edit since the last step, a server's binds
    between steps are exactly those of the entities that exist, live or in the kept state of an
    unloaded region, which is what a save point's sections hold; a test holds the two equal
    after every step. Before it, a save taken the tick after a despawn started a process without
    a bind the original held for one more tick, in which a load or a direct write naming the
    despawned entity stored what the fresh process stored otherwise. An entity despawned through
    `world_mut()` between steps keeps its bind until the next step ends, and a save taken in
    between starts a process without it; no shipped server path despawns that way. The cost is
    `lactose-physics-api`'s: its sync removes the alias of a predicted body despawned after the
    tick's physics sync point through its linear fallback. A `Client` world keeps the call
    before the run. Rules out carrying the last tick's despawned binds with their ticks (a
    format field for state that lives one tick) and passing the horizon at the save point alone
    (the server that saved and a twin that did not would differ).
  - *The journal's checkpoint carries the binds.* `Journal::binds` is `Loader::binds` over the
    server's save point, loaded and kept regions alike, since a checkpoint is the save copy of
    the loaded regions; the replay driver builds with them. Rules out reading them from the
    journal's later loads: a region unloaded at the checkpoint may never load in the journal.
  - *The container format does not change.* `CONTAINER_FORMAT_VERSION` stays 1, no golden byte
    and no pinned digest moves, and a save written before this entry loads as it is.
  - *A cooked baseline carries no predicted origin.* `World::load_region` refuses a baseline
    with an `ecs::predicted_origin` column, as it refuses `ecs::in_region` in a document: a
    prediction key names a player's input, no cook writes one, and with the refusal every bind a
    load makes comes from a record, which makes the sections' binds exact. Rules out reading
    baselines in `Loader::binds`.
  - *A client's worlds.* Nothing there is saved, exported or replayed: `save_point` is
    `Unsupported` off the server, an unload there exports nothing, and a prediction world keeps
    its bind table across a restore. A client learns its binds from the stream and from each
    region document's rows; an owner a document names whose bind the client lacks is stored
    under its `Net` key until the bind arrives, when `bind` rewrites it. The relevance message
    carries no binds; a replicated `OwnedBy` decides whether it should (`docs/verification.md`).
  - *The counter stays above every runtime `NetId` a world is given.* `allocate_net_id` hands
    out the counter's value and moves it on; a runtime `NetId` that enters by a direct spawn, a
    row of a load or a bind moves the counter to one past it when it is not already above; a
    refused spawn, load or bind moves nothing; no switch on the kind. In a `Server` world the
    counter is then above the runtime ID of every live entity and every bind, an allocation
    never returns an ID in use or one an unloaded or despawned entity had, and the world's own
    export never fails `Container::check_sections`. A `restore` puts the counter back while the
    binds stay, which matters to nothing: only a server allocates, and it never restores. Rules
    out refusing such a key: client worlds spawn under the server's runtime IDs with a counter
    they never move, so a refusal needs a switch on the kind, and on a server it would fire only
    for tests and tools that spawn directly, for no state the advance does not also make
    saveable. The lane `binds-impl` implements it: the rule covers `bind`, and the two tests
    that pin today's behaviour are in `lactose-persist` and `lactose-app`.
  - *No reflected world resource holds an entity reference, and `World::insert_resource` does
    not build for one.* The world keeps the references of rows and region resources as origin
    keys across a bind and a restore. It cannot for a world resource, which it stores as the
    typed value and hands out by `&mut`. `World::insert_resource::<T>` therefore carries an
    inline `const` assertion over `T::SCHEMA`, a `const fn` walk of the layout through nested
    `#[value]` structs and arrays, that fails the build of any call whose `T` holds an
    `EntityRef`. It covers every insert of a reflected resource as one: for a registered type or
    an unregistered one, at build or from a hook or an exclusive system later, in a world
    `lactose-sim` built or any other. `World::insert_service` takes any `'static` type and
    stores it under the same `TypeId`, where `resource`, `resource_mut`, `Res` and `ResMut` read
    it; a reflected type inserted that way is a service, which the assertion does not see and
    whose keys are its owner's to keep. No signature changes and nothing runs. The assertion is
    evaluated where the call is instantiated, so a build and every test run report it, with the
    call, and `cargo check` and clippy do not. The same type stays legal as a region resource
    (`insert_region_resource` and its erased forms), whose references the world does keep. Rules
    out the check at `SimulationBuilder::build` that this entry's first text had (it saw only
    the registered types present after the setup functions); a `Result` from `insert_resource`
    (it returns `Option<T>`, and every caller would change for a programming error); a refusal
    in `#[resource]` (one type can be a region resource, where a reference is legal); and
    rewriting world resources as region resources are rewritten (a visitor stored with every
    resource in the ECS's resource paths, which still leaves a write through `ResMut` or
    `resource_mut` as written).
  - Named and deferred: the binds beside the index for a store that does not hold every section
    in memory (milestone 3); what a save with a damaged section binds (milestone 4); the binds
    of entities that leave a server without a despawn, decided with `Server::forget`.
- What the design reviews changed. The first (6 minor findings; `2796d34` was the facade before
  it): the exception for a despawn through `world_mut()` stated wherever the rule is; the
  world-resource refusal moved from `SimulationBuilder::build` to `World::insert_resource`, at
  compile time; architecture §7's "remapped on load" corrected; two `events.rs` tests named
  among those the counter rule moves; the milestone 3 store named in `lactose-app`'s README. The
  second (2 minor; `95b14cb`): `World::insert_service` named as outside the refusal, which
  covers every insert through `insert_resource` and not every way a reflected type reaches the
  resource map; "no load remaps a reference" narrowed to the rows a load loads, since the binds
  a load makes rewrite `Net` keys stored elsewhere.
- To measure with the lane `binds-impl`: `Loader::binds` and the builder's binds at 100k
  entities with a predicted origin; the physics sync's fallback for a predicted body despawned
  after the tick's physics sync point.
- Proof, for the lane `binds-impl`: the rows of "Proof for D142" in the four READMEs. The
  review's probe and its control as
  `a_fresh_process_that_leaves_a_predicted_owners_region_unloaded_hashes_equal` and
  `an_owner_with_a_net_key_in_an_unloaded_region_hashes_equal`
  (`crates/persist/tests/reload.rs`);
  `a_resume_that_keeps_a_predicted_owners_region_matches_the_world_never_saved`
  (`crates/app/tests/proof/store.rs`);
  `a_journal_from_a_checkpoint_with_a_predicted_owner_unloaded_replays_the_hashes` and
  `a_server_holds_no_bind_of_an_entity_despawned_in_a_step` (`crates/sim/tests`);
  `a_save_points_binds_are_the_worlds` and `the_binds_of_a_saved_world_are_what_its_loads_bind`
  (`crates/persist/tests/binds.rs`); `a_runtime_net_id_given_directly_moves_the_counter_past_it`
  (`crates/ecs/tests/binds.rs`);
  `a_world_resource_that_holds_an_entity_reference_does_not_build`
  (`crates/ecs/tests/compile_fail.rs`).
- Checked before the lane: the review's probe with the fresh world given the sections' binds
  first stores `Predicted(k)` and hashes 0x94c4c025045e97dd, the original's. The first design
  review's candidate implementation stays equal for 70 ticks with the binds and differs for 39
  without; the server's horizon at the end of the step moves no recorded hash. The const
  assertion was built in scratch tests: accepted over `Reflect::SCHEMA`, refused with E0080 at
  `cargo build`, silent at `cargo check`.
- Driven by: the whole-project review of milestone 1 (2026-11-14), finding D1, its probe and
  control; `docs/plans/milestone-1.md`, lane `binds-design`; the data-path review's row on a
  direct spawn above the counter; the world-resource clause of the row "ECS implementation gaps
  after its reviews (D117)"; the design's two reviews (2026-11-15).
- Replaced: D133's "like any `EntityRef`"; D8's remap on load of the rows a load loads, which no
  load performs; D117's pass over IDs in use as the counter's only rule; D118's horizon before
  the run for a `Server` world; D141's "sim never loads between a despawn and the next horizon"
  as a description of the code before this entry.
- Addendum (lane binds-impl, 2026-11-15; review rounds 1 and 2): implemented as the four
  READMEs' facade stated, in `lactose-ecs`, `lactose-sim`, `lactose-persist` and `lactose-app`;
  `Simulation` implements `Debug`. The NaN assertion of section 8.2 is in `lactose-sim`'s field
  hasher for persistent types only and at `lactose-persist`'s live-world entry points only; the
  fixture's NaN is gone and the canonical-form proofs run on values decoded through a migration
  step, or as `should_panic` in a debug build. A NaN a decoded section brings in loads as it is,
  as section 8.2 states. The reflected accessors do not refuse an entry with no clone function:
  of the paths that read or take a world resource, `World::resource`, `resource_mut` and
  `remove_resource` take `T: Resource`, where a refusal would hold, but the `Res<T>` and
  `ResMut<T>` parameters and `World::service` and `service_mut` take `T: ?Sized` and serve
  services too, so without specialization it could not hold there. Mutations each fail named
  tests: the binds applied after the first region loads (the journal replay test among them, by
  its owner before the first step), `Loader::binds` accepting one key under two `NetId`s, no
  counter move in `bind`, no server horizon at the end of a step, no NaN assertion in the
  hasher. The spike digest stays 8db4551c007e6410 and no recorded hash moves in the lane's runs
  of SOUR's ten variants. Measured (dev profile, Apple M1, load 21.18 20.79 26.07 /
  19.81 20.51 25.95): `Loader::binds` over one region of 100,000 entities with a predicted
  origin 99.6 ms median, the builder's binds 125.8 ms at `build`, beside 59.1 ms for that
  region's `RegionRecords::from_export`. The physics sync's fallback is not taken in the spike's
  thrown scene (1,150 removals of a predicted body: 1,100 through the alias, 50 unbound, no
  scan), whose despawn runs before the step's physics sync point; the 2,000-body scenes remove
  no body. tick-100k, reload-100k and headless-120 match the base at equal load (tick-100k t1/tn
  10014.3/3253.5 µs at load 6.47 against 10106.3/3272.8 at 7.73; reload.step 400.1 against
  394.5 ms; headless hash unchanged).

**D143. The prediction slot holds the backend's world as a copy, not as bytes; criterion 5 keeps its 100 µs and is measured again** (§8.3, §10, §15.5, §16, §20, §22, §23, `lactose-physics-api`, `lactose-physics-rapier`, `lactose-predict`, `docs/plans/milestone-1.md`)
- Why: the quiet window on the Apple M1 at `bef3455` put the prediction-world snapshot at
  140.8 µs against section 22's 100 µs (`docs/results/prediction-slot-apple-m1-2026-11-15.md`):
  the world's 5.6 µs and the physics world's 135.2 µs, on the spike's thrown scene, fifty
  claimed bodies among five fixed colliders and 59 proxies, the 64 D139 admits. The restore was
  193.0 µs, where section 10 said about 92. D139 sized the bound from fifty bodies that touched
  nothing. The spike's bodies in flight hold 263 contact pairs, and Rapier's bytes carry a
  manifold for each. A probe at `1d8042e` (`docs/plans/criterion-5-proposal.md`, section 2)
  splits the backend's write: the narrow phase 36%, the collider set 27%, three quarters of
  that the encode, decode and exchange that Rapier's private fields force on the shape swap,
  the bodies 18%, the broad phase, the islands and the bookkeeping the rest. The spike's own 59
  proxies add about 35 µs of a snapshot that is 41 µs over, and the probe, under load, put the
  fifty claimed bodies alone at 106 µs, so no bound that admits the spike's scene brings the
  bytes inside the budget. The cost is serialising a world that never leaves the process.
  - *A slot holds the backend's world as a copy the backend makes.* The Rapier backend's copy
    is a clone of every set and of its bookkeeping, built by destructuring its world with no
    field left out, so that a field a bump adds fails the build. A collider's shape is shared
    with the live world, since a shape is immutable once built. A backend with nothing cheaper
    copies its bytes. Rules out a slot that pays for an encoding nobody reads, and a patch to
    the vendored crate.
  - *A copied slot costs its take and the drop of the slot it evicts.* A ring at its depth
    drops one slot for each it takes, and a re-simulated tick drops the slot it replaces; a
    copy is some 789 allocations where the bytes were one. The probes ran under load and their
    figures are estimates: on the criterion's scene a take of 29.3 to 29.9 µs and a drop of the
    evicted copy of 26.1 to 27.5 µs, where the write took 134 µs, so a copied slot of about
    65 µs, the drop of its physics copy counted and the world snapshot's not timed; a restore
    from a copy of 44 µs where the byte restore took 177 µs; about 60 µs off each re-simulated
    tick; and at a hundred thrown bodies a copied slot over 100 µs. They steer and prove
    nothing. Dropping the evicted slot elsewhere than on the predicting thread is not decided
    here: it would be a job.
  - *The interface, item by item.* New in `lactose-physics-api`: the trait `BackendCopy`, a
    copy of a backend's world, with one method, `fn encode(&self, out: &mut Vec<u8>)`, which
    appends the bytes `PhysicsBackend::snapshot` would have written of that world, so that a
    snapshot reaches the encoder without the backend; it returns nothing and panics on a broken
    invariant, and panics abort. On `PhysicsBackend`,
    `fn copy(&self) -> Result<Box<dyn BackendCopy>>` and
    `fn restore_copy(&mut self, copy: &dyn BackendCopy) -> Result<()>`, with `lactose-core`'s
    `Result`, the crate's own error type, as the trait's other methods have, and default bodies
    that go through `snapshot` and `restore`. A backend recognises its own copy by upcasting to
    `&dyn Any` and `downcast_ref`, never by `type_id()` on the box. Kept in signature and
    changed in cost: `PhysicsSnapshot::size_in_bytes` and `PhysicsSnapshot::hash`, whose first
    call encodes the copy once and keeps the length and the hash, not the bytes, and is
    documented as costing one write. `SlotBytes`, `Ring::slot_bytes` and `Ring::bytes` report
    the bytes the backend would write, which is no longer what a slot holds, and say so;
    `Ring::bytes` on a ring of sixty costs sixty writes the first time, about 8 ms on the
    criterion's scene, and nothing that ships calls it. The doc comments of
    `PhysicsBackend::snapshot`, of the free `snapshot` and `restore` and of
    `ConformanceReport::snapshot_bytes` change. No bytes accessor is added: `PhysicsSnapshot`
    has none, a checkpoint is taken of a live world, and the byte form of a snapshot is the
    journal tooling lane's (the row "The journal checkpoint's physics snapshot (D124)").
  - *A copy is validated when it is taken, so those accessors stay infallible.* The backend's
    copy refuses what its write refuses of the world's data, a collider whose shape it did not
    build, so a take fails where it fails today and the slot is taken without its physics and
    counted (D122). No public call can put such a shape in a Rapier world, so two tests hold
    the refusal: one in the backend, through its crate-private collider set, and
    `lactose-predict`'s take through a test backend that refuses. What else the write can
    refuse, postcard's encoder and the collider image's layout against the pinned crate,
    depends on the build and not on the world: the backend's round-trip test holds it, and a
    deferred encode that met it is a broken invariant. Rules out a fallible `size_in_bytes` and
    `hash`, which would move the failure to where nothing can act on it and change
    `Ring::bytes`, `Ring::slot_bytes` and `ConformanceReport` with them.
  - *The byte form stays, with its contract.* The bytes `physics-api` keeps from setup and
    restores into an emptied solver (D124), the journal checkpoint (section 15.5) and the
    physics hash (section 8.3) are the backend's bytes, as D119 defined them. The bytes of a
    copy are the backend's bytes at the tick it was taken, and the conformance run holds that
    after every tick.
  - *A restore from a copy builds a fresh physics pipeline, collision pipeline and CCD solver*,
    as a restore from bytes does. Rules out a restore that keeps the live pipeline: its solver
    keeps caches keyed by the island manager's epoch, which a restored world can repeat, and
    the first review's probe of one diverged in 6 of 52 restores.
  - *This amends a frozen interface.* `lactose-physics-api` froze when the Rapier backend
    passed its conformance run (section 20). The amendment is the list above: one trait with
    one method, two trait methods with default bodies, two accessors whose first call costs a
    write, and doc comments, with no signature of an existing item changed. It is made in the
    change that needs it, and called out here.
  - *Section 22's 100 µs stands, and the copied slot is measured in a second quiet window*, at
    the first commit of main that holds the lane:
    `cargo xtask measure prediction-slot rollback-seven-ticks`, whose two files replace the
    measurement commit's for criteria 5 and 7. The cost test takes into a full ring first: it
    holds as many taken slots as the ring is deep, and each part's timer includes the drop of
    what that part evicts, so the record's drop lands in the record's figure. Rules out today's
    measurement, which drops each snapshot after its timers and would never see an eviction.
  - *D139's bound of 64 fixed colliders and proxies stands until that measurement*, which
    confirms it or changes it. The reading of criterion 5 is the plan's, now in section 22: the
    world snapshot and the physics snapshot of one slot, with the drop of the world snapshot
    and the physics snapshot the ring evicts for it, on the spike's thrown scene at the bound,
    the slot's record and its restore recorded beside it.
  - *If the copied slot is over 100 µs on the quiet M1, the budget comes back to the owner
    once.* Rules out a second lane on the slot's cost in milestone 1.
  - *Not decided here*: the slot's record of the claimed entities, 54.4 µs of every take, which
    the criterion does not read (a row gates it at milestone 4); what enforces the bound, which
    stays milestone 3's; CCD across a copy, which the backend never enables and no proof
    reaches.
- Driven by: the quiet window's result files (`1d8042e`); the second review of lane `measure`,
  which found the claimed bodies' contact graph and the shape exchange under the cost; the
  planner's probe; the proposal's first review, which found the eviction, D140's rule and the
  extent of the interface, and whose probe took the copy through joints, sleep and a replaced
  shape; the owner's answer of 15 November 2026, which chose the copy over a restated budget
  and a smaller claim.
- Replaced: D139's "about 0.6 µs each to write and about 1.1 µs for a fixed collider to
  restore" as the whole cost of a slot. D140's "A slot's cost is dominated by the backend's
  bytes." and its "a slot's cost is the backend's bytes, which copy-on-write cannot share": a
  slot's cost is the backend's world, as sections 10 and 23 now say. D140's "The bound keeps a
  slot's take inside section 22's 100 µs budget": the bound is not what holds it. D140's "so a
  slot over budget changes the bound, not the representation": the spike's own 59 proxies add
  about 35 µs of a snapshot that is 41 µs over, and a probe under load put its fifty claimed
  bodies alone at 106 µs, so no bound that admits the spike's scene brings the bytes inside the
  budget, and an over-budget slot changes its representation. D119's "The bytes are the
  backend's whole world" as what a slot holds; the bytes and their contract stand for what
  leaves the process. Section 10's "its restore, about 92 µs at that count". In
  `docs/plans/milestone-1.md`, decision 5.5's "The cost is Rapier's serialisation of each fixed
  collider" and "At 64 the take is about 76 µs and the restore about 92 µs", which the plan now
  marks.
- Addendum (lane slot-copy, 2026-11-15; review rounds 1 and 2): *the copy as built.*
  `lactose-physics-api` adds the trait `BackendCopy: Any + Send + Sync` with
  `fn encode(&self, out: &mut Vec<u8>)`, and `PhysicsBackend` adds
  `fn copy(&self) -> Result<Box<dyn BackendCopy>>` and
  `fn restore_copy(&mut self, copy: &dyn BackendCopy) -> Result<()>`, defaulted through
  `snapshot` and `restore`: the default copy holds the bytes, and the default restore of any
  other copy encodes it and restores those bytes, so it accepts any copy whose bytes this
  backend's `restore` accepts, whichever backend took it. Rapier's `restore_copy` refuses with
  `InvalidData` every copy but its own, the default's included, so a wrapper forwards both
  methods or neither. A backend recognises its copy by upcasting to `&dyn Any` and downcasting.
  `PhysicsSnapshot` holds the copy, which makes it neither `UnwindSafe` nor `RefUnwindSafe`: the
  supertraits do not compile for Rapier's copy, whose shapes, contact workspaces and
  narrow-phase query dispatcher are trait objects that are neither, so the loss is stated, and
  `Send + Sync` stays asserted at compile time. `size_in_bytes` and `hash` encode the copy once
  into a `OnceLock` of length and hash and keep no bytes. Rapier's copy clones every set of
  `PhysicsWorld` whole and the bookkeeping, the world destructured with every field named,
  shapes shared; a take refuses a shape the backend did not build with the write's error; a
  restore from a copy clones it back and builds a fresh physics pipeline, collision pipeline and
  CCD solver. A whole clone carries what the bytes do not: the narrow phase's pool of up to
  2,048 retired contact pairs, which a restore from bytes empties and a restore from a copy
  keeps, and each arena's freed slots at full size, so a copy weighs the world's history as well
  as the world: after a block of 300 balls scattered, retiring 2,026 pairs, and was removed
  beside fifty thrown in a walled box, 1.88 MB in 2,504 allocations against 138 kB of bytes,
  taken in 189 µs and dropped in 111 µs where the write took 179 µs (the review's probe
  `slot_copy_review_history`, load averages 9.98 24.83 27.45); emptying the pool on a clone
  would be a vendored optimisation, which architecture section 8.2 does not admit, and
  criterion 5's scene holds 75 to 86 retired pairs. `crates/physics-rapier/tests/copy.rs` holds
  the copy against the bytes and the live run from every point of a jointed scene, and on a
  scene that churns its pairs holds a copy restored on another pool size, restored twice, and
  restored into the backend that stepped on from it, on pools of 1, 2 and 4. Under agent load on
  the M1 (load averages 10.14 29.34 35.38), taken into a full ring of 60 with each part's
  eviction inside its timer: snapshot 111.7 µs (world 14.5, physics 97.2), record 83.5 µs,
  restore 102.0 µs (world 18.5, physics 83.2), rollback of seven ticks 3393.9 µs; the first
  `Ring::bytes` on a full ring 18.9 ms, later calls 0.6 µs. These include the eviction drop,
  which the figures before the lane never timed. The spike's `client_frame` samples
  `Ring::bytes` every 30 frames, about 11 ms a call on the thrown replays (1,258 calls, 13.6 s,
  in a ten-minute server-clock replay, the review's probe), which lands in the replay's `wall_s`
  and in no rollback timer. Memory per slot under the tagged allocator on
  `crates/physics-rapier/tests/memory.rs`'s scene (fifty thrown balls among 5 fixed colliders
  and 59 proxies, not the criterion's scene), counted under a tag the test thread alone holds,
  which the test asserts is unchanged by asking the size and hash and returns exactly to its
  start when the slots drop: the physics snapshot holds 433 kB in 621 allocations where its
  bytes are 193 kB; the world snapshot 87 kB in 99 allocations. The spike's four recording tests
  record the same hashes (digest 8db4551c007e6410 over 7,200 lines) in PR, layout and chaos
  modes. The quiet-window measurement that proves criterion 5 is still to be taken.
- Addendum (the second quiet window, 2026-11-15):
  `cargo xtask measure prediction-slot rollback-seven-ticks spike-net` on the Apple M1 at
  `c50b688`, the first commit of main that holds lane `slot-copy`, with every track stopped. The
  copied slot taken into a full ring of 60, each part's eviction inside its timer (load averages
  2.96 2.75 5.85): snapshot 90.0 µs (world 11.2, physics 78.9), record 61.5 µs, restore 76.5 µs
  (world 14.6, physics 62.0), the first `Ring::bytes` on a full ring 16.3 ms; a seven-tick
  rollback on the thrown scene 2,713.7 µs, 387.7 µs a tick. Criterion 5 is met: the budget stays
  100 µs and the bound 64, and nothing returns to the owner. The two files replace the first
  window's, which stay at `1d8042e`, and `spike-net` is written for the first time.

**D144. On Windows the keeper waits on a high-resolution timer beside a wake event and spins the last 500 µs, and tick start there is held to 1 ms at P99** (§5.1, §21, §22, `lactose-task`, `docs/plans/milestone-1.md`)
- Why: on Windows the timer root started ticks up to a whole tick late. An i7-12650H laptop on
  Windows 11, the owner's test box, which proves no criterion, ran the benchmark at `bef3455`
  (`docs/results/whisk-laptop-windows-2026-11-15.md`): tick start at 60 Hz was P50 4.3 ms and
  P99 15.9 ms against 20 µs, and at a 2 ms period 4,998 of 5,000 deadlines were over 1 ms late.
  The cause is in the pinned standard library (1.99.0, `library/std/src`).
  `std::thread::park_timeout` on Windows is `WaitOnAddress` (`sys/sync/futex/windows.rs`) with
  its timeout rounded up to whole milliseconds (`dur2timeout`, `sys/pal/windows/mod.rs`), and
  that wait ends on the system's timer tick, 15.6 ms by default. `Condvar::wait_timeout` and the
  channels' `recv_timeout` end in the same call, so the standard library has no timed wait on
  Windows that another thread can end and that is finer than the tick. `std::thread::sleep` is
  finer, a high-resolution waitable timer, and nothing can end it. Two probes on the laptop
  (`docs/plans/windows-timer-proposal.md`; 1,000 samples a row, each row twice, 10 to 46% of the
  processor busy with other work) measured each: a `park_timeout` of 0.5 to 10 ms lasted about
  16 ms whatever was asked, and the high-resolution timer overshot by about half a millisecond
  at the median whatever was asked. Under the stepped wait of `Sleep::park` to a fixed 60 Hz
  schedule, with the shipped 50 µs spin, a deadline was passed by P50 7.9 ms and P99 15.7 to
  15.8 ms as shipped, by P50 0.78 to 0.81 ms and P99 2.0 ms with `timeBeginPeriod(1)` held, and
  by P50 0.30 ms and P99 1.0 to 1.1 ms with the timer in place of the park. No spin threshold up
  to 2 ms brought any of them under 35 µs at P99; only a keeper that never waited was under
  20 µs.
  - *On Windows the keeper's step is a wait on a high-resolution waitable timer and on a wake
    event.* Each frame-critical worker has both, in a `TimedPark` that the pool makes when it is
    built and closes in its `Drop`, after the last handle to the executor and the last worker,
    so no waker can reach a closed handle; an event a worker closed on its own exit could be set
    after it was closed. A waker that has claimed a sleeper's bit sets that worker's event and
    unparks it through one function, `Sleep::wake_claimed`, and a waker that claimed nothing
    sets no event. A late signal costs one more trip round `Sleep::park`'s loop, as a late park
    token does: the cleared bit stays the wake-up. Under loom the timed park waits on a flag
    that an unpark does not satisfy, and the models' wakers call the same function, so a waker
    that skips the event fails the keeper hand-off model. The code is in `lactose-task`, which
    adds the `Win32_System_Threading` and `Win32_Security` features of `windows-sys` and no
    package. Rules out the coarse wait through `std::thread::sleep` in slices, which no waker
    can end, so a push or an earlier deadline that needs the keeper waits out a slice; and
    `timeBeginPeriod(1)`, which is worse on every figure, holds a 1 ms clock interrupt for the
    process's life, and which Windows 11 does not guarantee to a process whose window is
    minimised or occluded.
  - *The Windows keeper spins the last 500 µs; the step stays 0.6 everywhere.* On the laptop,
    with the timer, that threshold took the median from 0.30 ms to under a microsecond and P99
    to 0.49 to 0.59 ms, with at most 1 deadline of 1,000 over 1 ms late and 685 to 769 within
    35 µs, for 0.77 to 1.11% of one core at 60 deadlines a second while the frame workers are
    otherwise idle. That is inside the 1.5% of a core D138 allowed the keeper's attempt on the
    M1, read as an increment over the 50 µs build. 1,000 µs lowered no P99 and no count over
    1 ms that both runs agree on; 1,500 µs lowered P99 in both (589 to 570 and 493 to 333 µs)
    and raised the count over 1 ms in both (0 to 1, 1 to 2); with the timer they cut the
    deadlines over 35 µs by 45 to 64% and 22 to 64%, for 1.5 to 2.0% of a core, at or over that
    allowance. 2,000 µs cost 6.9 to 7.7% of a core and still left 56 to 103 deadlines of 1,000
    over 35 µs. Rules out a Windows keeper that spins to the criterion.
  - *Tick start on Windows is held to 1 ms at P99, at 60 Hz.* It is set at what the operating
    system gives, as D113 set the push criterion. Lateness does not accumulate
    (`TickPacer::poll`), and no consumer of tick start in milestone 1 depends on it (D138);
    frame pacing's own figure on Windows is decided with the first Windows client. macOS and
    Linux keep 20 µs, and D138's attempt and its restatement at 35 µs stand for them. Rules out
    a criterion on Windows that only a whole core can meet.
  - *The lane confirms the threshold on the real executor.* The probes emulate the loop on one
    thread at normal priority. The lane's branch holds a commit with the Windows threshold at
    50 µs directly before the one that sets 500 µs. After the merge is pushed, the laptop runs
    the benchmark at the merge's first parent, at the lane's 50 µs commit and at the merge. If
    the merge's process CPU at 60 Hz is more than 0.015 s a second above the 50 µs commit's,
    which is 1.5% of a core, or its P99 is not under 1 ms, a follow-up commit on main sets the
    Windows threshold back to 50 µs and the benchmark's to 2 ms, recorded as an addendum here,
    and Windows is held to 2 ms at P99. The desktop's file is the proof either way.
  - *It is a lane of its own in milestone 1, `timer-windows`, not D138's one attempt.* The M1's
    miss is under 10 µs for a cause nobody knows; Windows' is 15 ms for a known one. Rules out
    spending `keeper`'s attempt on it, and a Windows session whose timer rows fail whatever the
    machine is.
  - *A Windows session writes its `whisk` file at the first commit of main that holds the lane
    and, if one is made, that follow-up.* Every other file of session B stands at the
    measurement commit.
  - *The wake from a parked pool on Windows is another cause and is not decided.* The laptop's
    P50 145.9 µs has no timed wait on its path. Its makespan rows were taken after gaps of a
    tick, not of 1 ms, which the lane's before and after on the laptop shows. A probe is
    briefed, and a decision comes due if the desktop's Windows file fails either.
- Driven by: the Windows laptop's result files at `bef3455` and its two timer probes; the
  proposal's first review, which showed that an event the worker owned could be set after the
  worker closed it and that the loom models did not cover the event; the owner's answers of 15
  November 2026 (the desktop boots Windows and another system; fix the wait in milestone 1, spin
  the last 500 µs and hold Windows to 1 ms at P99).
- Replaced: on Windows, D113's tick-start figure, which becomes 1 ms at P99 at 60 Hz, and D113's
  premise that a stepped park with a 50 µs spin meets 20 µs, which holds only where a timed park
  can be asked for less than a millisecond; D138's reading of the x86 session's tick start on
  Windows, and its "rules out a second attempt", which does not cover a lane for this known
  cause. Nothing of D113 or D138 on macOS or Linux.
- Addendum (lane timer-windows, 2026-11-15; review rounds 1 and 2): built as decided, in
  `lactose-task` alone. `TimedPark` (`crates/task/src/sync.rs`) has three forms: on Windows outside
  loom and Miri an auto-reset event and a `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION` timer that is not
  manual-reset, the timer set before every wait and both waited on with `WaitForMultipleObjects`;
  elsewhere and under Miri `std::thread::park_timeout`; under loom an `AtomicBool` swapped on both
  sides, because loom's modification order is partial and lets a swap read past a plain store. Only
  the frame-critical pool's `Sleep` holds them (`Sleep::with_timed_parks`), since only its workers
  park with a deadline; the background pool and the gate's openers hold none. Every wake of a
  worker that may be in the idle protocol goes through `Sleep::wake_worker`, which sets the
  worker's event and then unparks it: at the pool's four claiming sites (`announce_entry`;
  `Pool::wake`, whether or not its claim succeeds; `Pool::open_gate` and `Shared::shut_down`, each
  of which claims every sleeper and then wakes every worker once) and at the models' eight call
  lines. Without that, a worker another waker had claimed waited on Windows until that waker set
  its event (review round 1: on an emulation of the Windows wait, with the claimer held 1.5 s
  between its claim and its wake, a 20 ms timer fired 1.38 s late; under 2 ms with the fix). A
  spare signal costs one trip round `Sleep::park`. That a woken worker sees the claim rests on the
  kernel: `SetEvent` after the claim's `SeqCst` read-modify-write, and the wait that the signal
  ends before the `SeqCst` bit load, which Microsoft documents as barriers and loom cannot check.
  Failure to make a worker's handles is logged once per pool; a failed call is logged once per
  worker, naming the call and what it costs. The lane's commit `580910d` holds the 50 µs spin on
  Windows, and `f0b965c` sets 500 µs; the review rounds' fixes are `08ca8dd` and `c5ff381`. On the
  M1 the benchmark at `7b2e2e8` and at `f0b965c`, at load 3.55 6.15 9.94 and 4.21 8.26 12.06
  before, differs by noise only: 60 Hz timer P99 22.3 and 26.0 µs, wake P99 30.3 and 30.9 µs, and
  process CPU 0.0107 and 0.0109 s a second at 60 Hz, equal at the wake and 2 ms rows. On the
  Windows laptop all 86 `lactose-task` tests passed at the lane's two commits (brief 5, part 1),
  and at `f0b965c` (brief 5, part 2):
  - with the old wait put back (no timed park), only the defect test failed, at a median of
    13.5 ms;
  - with `SetEvent` skipped, three hour-away tests failed at 60 s, and
    `a_later_timer_does_not_hold_an_earlier_one_back` was killed at 300 s.

  Since review round 1 that last test fails at `LIMIT` on the emulation, and
  `sleep::tests::a_claim_ends_a_timed_park_an_hour_from_its_deadline`, which claimed before its
  sleeper reached the wait, pauses first; both are still to re-run on the laptop. Since review
  round 2 the shutdown hour-away test fails at `LIMIT` on the emulation when `Shared::shut_down`'s
  loop only unparks, which it did not while a `wake_all` before that loop also set the event. On
  the Windows laptop (brief 5, part 3: `cargo xtask measure whisk` as `laptop-windows`, two
  interleaved rounds of `7b2e2e8`, `580910d` and `f0b965c`, on mains power with other work running
  and the processor 54 to 62% idle), the 60 Hz timer P99 was 15832.5 and 15740.7 µs at `7b2e2e8`,
  706.9 and 862.7 µs at `580910d`, and 533.0 and 502.9 µs at `f0b965c`; the P50 was 4420.4 and
  4388.6, 200.4 and 255.3, and 6.4 and 6.2 µs. `f0b965c`'s 60 Hz process CPU was 0.02481 and
  0.02224 s a second against `580910d`'s 0.01433 and 0.01866, 0.0105 and 0.0036 above, both under
  0.015, so neither condition of the rule holds: the spin stays at 500 µs and the figure at 1 ms.
  At 2 ms the spin costs more: 0.229 and 0.199 s a second against 0.105 and 0.090. The wake and
  makespan rows moved with the machine's other load, not the tree. These are `f0b965c`'s figures;
  the review rounds' commits `08ca8dd` and `c5ff381` add a `SetEvent` on no path a measured phase
  takes, beyond a timer that registers while its keeper is awake and still holds the watch.

**D145. The physics hash is recorded beside the world hash and never folded into it; the platform-library sites inside Rapier and parry are settled by what the backend builds and what the recorded scenes reach** (§8.2, §8.3, §10, §16, §22, `lactose-physics-api`, `lactose-physics-rapier`, `lactose-app`, `docs/plans/milestone-1.md`)
- Why: nightly 43703297881 closed criteria 2, 3 and 7 and left three things open (`b2e2a41`):
  which of the platform-library sites that `nm -u` found inside Rapier and parry the recorded
  scenes reach; whether the snapshot contract's deserialisation claims hold; and section 8.3's
  new sentence that `PhysicsSnapshot::hash` may join the world hash.
  `docs/plans/physics-evidence-proposal.md` holds the trace, the reading and the figures; these
  are the decisions.
  - *The physics hash is recorded beside the world hash.* A recording test that steps a backend
    records `PhysicsSnapshot::hash` of each world it steps as a stream of its own, under its own
    name, at every tick, and SOUR compares it in every mode. `Simulation::hash` and
    `Simulation::world_hash` stay functions of rows. The world hash is a region's, and the
    backend's bytes are the whole world's. The bytes are a function of the row history
    (section 16), and `Simulation::hash` is compared between worlds whose histories differ by
    design: the netcode spike's baseline counts the ticks at which the prediction world's hash
    equals the server's (35,197 of 35,553 for the dynamic capsule under the clock script,
    `docs/results/spike-net-apple-m1-2026-11-15.md`), and a folded hash makes that count zero in
    every scene. A fold would also move 8,711 of the 10,334 lines the nightly recorded at
    `c50b688`, the spike's digest and the headless binary's hash, and put a backend write on
    every hashed tick: about 215 µs on the spike's thrown scene and 69 ms beside the
    physics-phase scene's 50,000 fixed boxes (a probe under load). Rules out a hook in
    `lactose-sim` for a service's hash, a second rows-only hash, and one number for a world's
    whole state: a caller that wants one hashes the two itself.
  - *The recording lands in milestone 1, in tests alone*: lane `physics-records`, over the three
    scenes of `lactose-physics-rapier`'s SOUR test, the spike's four and the headless run. The
    backend's obligation of equal bytes on x86-64 and aarch64 (D119) is frozen and rests on one
    value, the conformance run's; the nightly is the only place it is measured. A difference
    between platforms in a physics stream where the rows agree is a finding and returns to the
    planner.
  - *The broad phase's `log2` is accepted.* All nine recorded scenes that step Rapier reach it,
    through `Bvh::optimize_incremental`, and reach no other platform function from a step. Its
    two values decide one rounded count. For every leaf count from 1 to 20,000,000 the rounded
    expression stays 2.4e-7 or more from a boundary, and one ulp of `log2` moves it by less than
    9.6e-17, so the count is the same for any `log2` within 2.5e9 ulp. Rules out a patch and a
    recorded scene for it.
  - *glamx's eigen decomposition is accepted for milestone 1 and gated to milestone 3.* No
    recorded scene and none of the backend's tests reaches it. The backend gives a body one
    collider or a unit ball's mass, never both, and builds a ball, a capsule or a cuboid, so no
    sum and no shape keeps its result. One transition reaches it, a `RigidBody` row that gains
    an offset or tilted `Collider`, and `Rapier::update` rebuilds the mass from zero in the same
    call: the scene's bytes are unchanged with `acos` and `cos` perturbed. A test owed by
    `physics-records` pins that order: a body that gains an offset, tilted collider reports,
    from that tick on, the states of a body created with it. The body is pushed (an impulse and
    a torque impulse) in the tick it gains the collider and lands on a floor, so that a dropped
    closing rebuild fails it as a kept sum does. The lane that adds `ShapeKind::Mesh` or a
    second collider on a body closes the route first, by a patch of glamx under section 8.2 or
    by refusing the feature. Rules out the patch in milestone 1, which builds nothing that keeps
    the result.
  - *The joint motor's `sin`, the soft-body solver, the trimesh pseudo-normals,
    `RevoluteJoint::angle` and `VectorExt::angle` are accepted as unreachable.* The `sin` is the
    target of an angular motor on a joint that touches a multibody link, not a locked or limited
    axis. The backend inserts impulse joints without motors, three shapes and no soft body; the
    lint file bans the multibody inserts and both `angle` functions; a snapshot that holds a
    multibody joint or a soft body is refused; a write and a copy refuse a shape the backend did
    not build. Among boundary crates only `lactose-physics-rapier` may name `rapier3d-f64`, and
    it exposes `backend(pool)` alone.
  - *A lane that widens what the backend builds owes the trace.* A shape kind, a second collider
    on a body, a joint motor, a multibody joint, a soft body or CCD: the lane runs the
    platform-library trace over its tests and closes each site they newly reach, by a patch
    under D123 or by refusing the feature, before a recorded scene is its only net.
  - *The snapshot contract's deserialisation claims are closed.* No custom collider
    `Deserialize` was needed: the shapes are exchanged inside an image of the collider set's
    serde layout, and Rapier's sets derive `Deserialize`, with no hand-written impl in the
    closure that calls a Rapier method, so decoding calls no setter. Three tests hold the claims
    and fail under a restore mutated to wake a body or to replay a shape. No path a milestone 1
    binary runs restores a world that holds a body from bytes: a slot restores the backend's
    copy (D143), and the fresh solver restores the empty world's bytes (D124). The first such
    restore is the journal checkpoint's, at milestone 4.
- Driven by: nightly 43703297881 and `b2e2a41`; the planner's trace of the platform library's
  callers on aarch64-apple-darwin, its arithmetic over the leaf counts, its perturbation probe
  and its two mutations of the byte restore; the owner's answer of 16 November 2026, which chose
  the recording from milestone 1.
- Replaced: section 8.3's "so `PhysicsSnapshot::hash` may now join the world hash" (`b2e2a41`).
  D119's "hashing the snapshot bytes" among its deferred items, as a join. D119's "until then
  the property is unproven, not excused" for the sites this entry accepts; for the sign of zero
  in SIMD `min` and `max` it stands.
- Addendum (lane physics-records, 2026-11-16; review rounds 1 and 2): built as decided, in tests
  alone. Eight of the nine recording tests that step Rapier open a second recorder named
  `<test>::physics`; `the_conformance_run` keeps its one value. `lactose-physics-rapier`'s
  server, prediction and hinge scenes and the headless run record `PhysicsSnapshot::hash` of the
  world they step after every tick, the prediction scene its re-simulated ticks again. The
  spike's four record one value per frame, as the plan's row asks, not a stream per world at
  every tick: xxh64 with seed zero of the server world's snapshot hash then the prediction
  world's once the client exists, each as eight little-endian bytes; the prediction world's
  other ticks within a frame are not recorded, and a divergence names the frame, not the world.
  A test that steps only `lactose-physics-api`'s test backend records none: its bytes are a
  function of its rows. Under a chaos seed each stream writes the test's one execution log under
  its own name; the ten-minute replays compute no physics hash; the harness protocol needed no
  change. `sour run` checks only that listed names record and recording names are listed, so
  `tools/xtask/ci-policy.toml` states the rule beside the eight names: a recording test that
  steps Rapier records and lists its `::physics` stream in the same commit. Every line the
  existing names record stayed byte-identical (11,019 lines), the spike's digest over its four
  world streams (7,200 lines), b6a4efa4db9780a4, among them. The whole `lactose_app::spike::`
  prefix now digests to 154cd02de43ac688 (14,400 lines); the four world streams are the prefix's
  names not ending in `::physics`. A sleep-counter mutation at tick 60, which moves no row at
  that tick, failed every physics stream at tick 60 (the spike's at frame 55); only the server
  and prediction scenes' world streams differed, from tick 65, and no spike frame record. The
  streams add about 0.7 to 1.3 s of test time a launch (the lane's and the review's measures,
  Apple M1, load averages 7.6 to 11.4), most of it the thrown scene, below the proposal's
  trigger of 3 s a launch (`docs/plans/physics-evidence-proposal.md`, section 3.5).

**D146. The simulation scalar is 64-bit: 32 bits fails the precision half of section 16's rule at x = 6 km, and the 32-bit branch is not built** (§2 World coordinates, §16, §22, `lactose-math`, `lactose-anim`, `lactose-physics-api`, `lactose-predict`, `lactose-sim`, `docs/plans/milestone-1.md`)
- Why: section 16 adopted 32 bits only if positional error at the map edge stayed under one
  millimetre over a ten-minute standard scene and every SOUR mode passed, and D139 built the
  32-bit branch only if a probe on upstream 32-bit Rapier passed the precision half. The
  probe's file and the measured 64-bit rollback loop, the two inputs D139's plan named, are on
  main. `docs/plans/scalar-decision.md` holds the evidence and the consequences row by row;
  these are the decisions.
  - *64 bits stays, and milestone 1's criterion "Scalar decided by the section 16 rule" is
    met.* On upstream `rapier3d` 0.36.0 the walk scene, stepped 36,000 ticks, differs from the
    same scene at the origin by 157.75 mm at (6000, 0, 6000), 94.38 mm at (6000, 0, 0) and
    120.84 mm at (12000, 0, 12000), against one millimetre
    (`docs/results/scalar-precision-apple-m1-2026-11-14.md`, Apple M1, `017823e`, one thread;
    the run is deterministic, so load moves no figure). The 6 km pairs differ by 88.14 mm and
    34.07 mm before the walker first comes within Rapier's 2 cm prediction distance of a
    block, so no contact makes the error. The same pairs on `rapier3d-f64` stay at or under
    0.032 mm, in y alone and alike at 6 km and 12 km: the scene's own sensitivity, which
    bounds what it adds. The error is a speed bias of the 32-bit position sum, not the random
    walk of about 27 mm the plan expected: a straight walk drifts 1.14 mm per metre walked at
    1,024 m, 6.09 mm at 6 km and 13.69 mm at 12 km, so the closed square's figures are lower
    bounds. Rules out running the rule's SOUR half, which is moot, and a second run of the
    precision half.
  - *The rule is read at x = 6 km, and this entry sets no map extent.* No document states
    one; D59's ±6 km is the nearest figure, a coordinate's distance, so that (6000, 0, 6000)
    is the corner of a map twelve kilometres across. The plan's 8 km was not read: the
    probe's first run included it and its control failed, and the second took 12 km in its
    place. 8 km lies in 6 km's binade, [4,096, 8,192) m, where a 32-bit position has the same
    0.49 mm spacing. 32 bits exceeds the millimetre at every distance measured from 1,024 m
    to 12 km, at 1,024 m on the straight walk alone, and 64 bits is measured to 12 km. Rules
    out reading the entry as a bound on the map: a coordinate past 12 km lies outside the
    measurement, not outside the scalar, which is spaced 1.8e-12 m at 12 km by arithmetic.
  - *The 32-bit branch is not built.* No 32-bit `Scalar` in `lactose-math`, no second vendored
    Rapier, no second golden table, no 32-bit quantiser bounds and no SOUR run in 32 bits. The
    layouts that hold at either width (D119, D128) stay as they are. Rules out a 32-bit
    configuration kept building beside the 64-bit one.
  - *The cost half is recorded and decides nothing.* The contact solver is SIMD in both
    precisions: two 64-bit lanes per NEON instruction where 32 bits would run four (the
    probe's file, "Row 41"), and four per AVX instruction on x86-64-v3, as many as 32 bits
    would run there, since `rapier3d` 0.36.0 refuses `simd8` beside `enhanced-determinism`
    and `parry3d` 0.31.1 then selects `WideF32x4` (each crate's `src/lib.rs`). In 64 bits, on
    the quiet Apple M1: at `c50b688` a seven-tick rollback of the spike's thrown scene, fifty
    claimed bodies, takes 2,713.7 µs, 387.7 µs a re-simulated tick
    (`docs/results/rollback-seven-ticks-apple-m1-2026-11-15.md`), and the prediction-world
    snapshot 90.0 µs against section 22's 100 µs
    (`docs/results/prediction-slot-apple-m1-2026-11-15.md`); at `bef3455` the physics phase at
    2,000 awake bodies takes 1,954.3 µs against 3 ms
    (`docs/results/physics-phase-apple-m1-2026-11-15.md`). Every milestone 1 budget that
    physics enters is met in 64 bits on the M1. The x86 desktop's figures are session B's and
    change nothing here: the precision half is arithmetic, and on x86-64-v3 the lane argument
    for 32 bits is absent. No 32-bit loop was timed, so what 32 bits would save is not known,
    and none is owed: the rule does not weigh cost. Rules out a cost argument reopening the
    rule.
  - *An unchanged scalar re-sets nothing.* `lactose-net-host`'s position quantiser round-trips
    exactly for every value under the 64-bit scalar, so a 32-bit scalar's bound of 2^24 units
    does not apply, and the rotation quantiser's measured non-idempotence stands, with nothing
    relying on a stable value. The reconciliation tolerance's defaults (D124) were set and
    measured under the 64-bit scalar: the scalar decision re-measures none, and their re-set
    from the spike's figures is milestone 4's, after the sleep-state rule for claimed bodies.
    The golden bits and the hashes pinned under the 64-bit scalar stand.
  - *Decision 5.4's cost condition is moot, and the scalar sets no ring-depth trigger.* The
    plan made the branch worth its cost only if the 64-bit rollback loop left the ring
    shallower than the deepest correction the spike records. That was written for a probe that
    passed, and under section 16 a 32-bit scalar cannot be adopted while the precision half
    fails, whatever the ring's depth. Read to the letter the condition would hold: the spike's
    deepest correction is 39 ticks, after its scripted 40-tick outage, which need 15.1 ms at
    387.7 µs a tick and 17.9 to 19.0 ms at the replays' medians, against a 16.7 ms tick. No
    ring is sized yet: no document gives the frame re-simulation budget a figure, and
    `lactose-app` builds its predictor at the placeholder depth of sixty. A shallow ring is
    `lactose-predict`'s question at its milestone 4 review, where the slot's record, the claim
    policy and a cap on a correction's depth come before the width; the verification row "The
    frame re-simulation budget has no figure" records the depths for it. Rules out a ring
    depth, an estimate of what 32 bits would save, or session B reopening the scalar.
  - *What brings a 32-bit scalar back is a design.* One that keeps simulation coordinates
    small, origin rebasing per region for example, is proposed and then run against section
    16's rule again. Rules out a second run of the rule at the same coordinates.
- Driven by: lane `scalar-probe`'s result file and its review, whose own straight walk the
  file's agrees with; the measurement commit's `physics-phase` file at `bef3455`; the second
  quiet window's files at `c50b688` (D143's second addendum); the review of
  `docs/plans/scalar-decision.md`, on which the cost condition was set aside and the ring's
  depth left to `lactose-predict`; the owner's approval of 16 November 2026.
- Replaced: D59's "decided in milestone 1" and its "the safer default is kept until the test
  decides". Section 2's "64-bit by default, decided finally by a milestone 1 precision and
  performance test at full map extent" and section 16's paragraph on the scalar to be decided.
  D124's "the scalar decision re-measures the defaults" and, among its deferred items, "the
  defaults re-set at milestone 1 (scalar)". In `docs/plans/milestone-1.md`: decision 5.4's
  sentence "The owner is then asked whether to commission the branch", its cost condition
  against the deepest correction the spike records, which is moot because the precision half
  failed; its second distance, 8 km, and its expectation of "about 27 mm as a random walk";
  and its open question 5, the reference map's extent. The plan now marks each.

**D147. The cooker's skeleton: one kind cooked from glTF by the cooker's own reader, sim bones marked in the source, the half turn in one function, and the cooked pack set as a naming rule in `lactose-asset`** (§2, §5.3, §14, §17, §20, §21, `tools/cook`, `lactose-asset`, `lactose-anim`, `lactose-app`)
- Why: milestone 1's `ricotta` lane cooks one kind end to end, and D136 left the cooked pack set
  of a fresh process, a manifest or a naming rule, to the cooker lane. `tools/cook/README.md`
  states each of the cooker's choices as the contract; `crates/asset/README.md`, "Mounting",
  states the pack set.
  - *The cooked pack set is a naming rule, and `lactose-asset` states and lists it.* It is every
    regular file directly in the cooked directory whose name ends in `.pack`, mounted in
    ascending byte order of the names (`Io::read_dir`'s order; `lactose_asset::pack_set`), so
    where two packs hold one asset the store names the version of the last name. A re-cook
    replaces its pack at the same path, so its name keeps its rank in the order. Milestone 2's
    directory watch must leave the store naming what a fresh process mounting the set would
    name, with no version the set shadows named in between; how (one call that mounts the
    changed set and resolves at once, or an unmount) is milestone 2's to decide. A fresh process
    mounts every member of its set or does not run: a failed mount leaves its place empty for
    good, so a process that went on without one member would name versions the cook did not
    mean it to; the caller reports the pack that failed and stops, since the store is not told
    which mounts make a set. The set and its order are a function of the directory's names
    alone: no ledger (D98), the same name and bytes from every cook of the same sources, one
    listing for a fresh process, nothing shared for two cooks to race on. `pack_set` and its
    named future `PackSet` sit beside `Store::mount` and `Mount`, a small addition to the
    implemented surface (section 20), because the rule's consumers, `app` and milestone 2's
    watch, cannot name the cooker, a leaf, and the watch holds a listing in flight in its own
    state. Rules out a manifest (cook history, a second write not atomic with the pack, a lost
    update when two cooks run at once), a sequence number in file names (a ledger),
    modification-time order (a clock), completion-ordered mounts (D136), a copy of the rule in
    each consumer, and running on part of a set. The store's contract is unchanged.
  - *The reader is the cooker's own, over serde_json, of the JSON form alone.* A skeleton's rest
    poses are its nodes' transforms, so no buffer is read (inverse bind matrices included) and a
    `.glb` is refused by name and by magic; a `.gltf` or `.glb` ending in another case is refused
    with its rename, and a name that is only an ending is refused, so that an asset's name is
    the same on every file system and never empty. Objects are the only supported form and a
    name is a string: an object written as an array, or a name written as an object, is refused,
    and a key written twice in the mark is refused naming its path, so a source's meaning never
    rests on field order, on a second spelling, or on which of two values a parser keeps. The
    reader is linear in the nodes: a cycle is a node the walk from the roots does not reach.
    `float_roundtrip` makes every number correctly rounded; no output but an error's wording
    depends on a JSON object's key order.
  - *The source marks its sim bones*, under the one key `extras.lactose`: `{"bone": {role,
    body}}` or `{"socket": {}}`, unknown keys refused. Marked nodes in preorder are the bones;
    a bone's parent is its nearest marked ancestor, and the unmarked nodes between are composed
    into its parent-local rest; where the document has skins a bone is one of their joints; a
    second root and a 17th bone are refused naming the node. Rules out choosing bones by name
    pattern or by a role table the cooker would guess, and a side file per source.
  - *A scale other than one on any composed node is refused, uniform or not, a negative factor
    included*: `BonePose` holds no scale. Baking a uniform scale into rest translations is exact,
    but body values and a clip's samples are authored in the same scaled unit and would need the
    same factor, which milestone 1 does not carry; the refusal tells the artist to apply the
    scale before export. Rules out baking scale in milestone 1.
  - *The half turn about +Y is one function, `space::to_engine_frame`*, exact, applied to what is
    in the asset's root space: a skeleton's root bone rest alone (every other rest, socket
    offset, collider offset and joint anchor is in a bone's space and turns with the root); a
    clip's root bone samples and root track, when the clip processor lands.
  - *The cooker's encoder is held to anim's golden bytes, and every cooked skeleton is loaded
    back through `SkeletonLoader` before it is published*; one test round-trips every role,
    shape, body type and joint kind, and one reads every name of the schema as its value.
    Storage is zstd at level 3.
- Driven by: the brief `ricotta`; the ricotta reviews r1 (B1, S1, S2, M1 to M6), r2 (N1 to
  N5) and r3, and their fix rounds (2026-11-16).

**D148. Every tracked text file outside `vendor/` has LF line endings, in the index and in
every checkout made or refreshed under the rule: `.gitattributes` sets `* text=auto eol=lf`,
`vendor/**` stays `-text`, a kind that is not text is named `binary`, and one script checks
it at every merge and on CI's three hosts** (§8.2, §9.1, §20, `.gitattributes`,
`tools/xtask/line-endings.sh`, `.github/workflows/ci.yml`, `docs/agents.md`)
- Why: a Windows checkout under `core.autocrlf=true` gave every file outside `vendor/` CRLF,
  and code that reads a tracked file failed on it twice: the edit-to-playing anchors of
  `cargo xtask measure` on the Windows runner (run 43654643980 at `d7274b2`, repaired by
  `9790ce4`), and the schema guard's comparison of its record, found at review (`d6efc8b`).
  `.gitattributes` held `vendor/** -text` alone (D123), so each reader owed its own tolerance
  and only the Windows jobs checked it, after a push. `docs/plans/eol-decision.md` holds the
  evidence; these are the decisions.
  - *One rule for the repository.* `* text=auto eol=lf`: git stores a text file with LF and
    checks it out with LF whatever `core.autocrlf` says. None of the 870 tracked files held
    CRLF in the index at `437fcf6`, so `git add --renormalize .` changed no blob. Probed on
    git 2.39.5 under `core.autocrlf=true`: the 622 files outside `vendor/` check out LF, and
    the 248 under it are unchanged.
  - *The reason is the hashes that must agree between hosts.* Section 9.1's boundary build ID
    hashes the boundary crates' sources, a Windows client must compute the ID its Linux
    server computes, and D123 made the bytes equal for `vendor/` alone. The cooker's text
    sources will need the same once a cooked format embeds source text, and so will
    milestone 2's golden files if they are compared as bytes. A reader of a tracked file
    owes no tolerance of CRLF from a checkout.
  - *`vendor/**` stays `-text`, on the last line; D123 is unchanged.* `cargo xtask vendor`
    already requires it to be the last line that reaches `vendor/`, and passes with the rule
    above it.
  - *A kind of file that is not text is named `binary` in the change that adds its first
    file.* `text=auto` leaves the choice to git's reading of the content, and a file it takes
    for text is rewritten on `git add`. None was tracked at `437fcf6`, so none is named.
  - *The check is one script, `tools/xtask/line-endings.sh`, which `merger` runs at every
    merge and CI's check job on the three hosts.* It reads git's own listing of each tracked
    file (`git ls-files --format`, git 2.38 or later). Outside `vendor/` it accepts a file
    under `text=auto eol=lf` whose index and working tree are LF, and a file under `-text`
    that git reads as binary. It refuses the rest: CRLF in the index or the working tree, a
    file git reads as binary whose kind no line names, a `-text` or `binary` line that
    reaches a text file, and any other attribute, which a later line or the rule line's
    removal gives. Outside `vendor/`, a symbolic link, a submodule and a text file missing
    from the checkout are refused as well, since git lists no line endings for them; no link
    or submodule was tracked at `4d60326`. Under `vendor/` it asks only for `-text`. It
    cannot see a file that is not text and that git took for text. Its first run on the
    Windows runner is the proof of the rule. It is a script, not Rust in `cargo xtask`, so
    that the Windows run waits for no build and the lane's proof runs the file CI runs.
  - *The CRLF tolerance in code stays.* `measure`'s whole-line anchors, the schema guard's
    normalising read, `repository_file` in `tools/xtask/tests/workspace.rs`, the workflow
    reader of `miri.rs` and `vendor.rs`'s handling of `\r`, each with its own test. A checkout
    not yet refreshed and a hand copy can still carry CRLF.
  - *One push, made alone, and one refresh of each older checkout.* rust-cache hashes
    `.cargo/config.toml` and `rust-toolchain.toml` byte for byte, so the Windows jobs' cache
    key changes once (D125). A checkout or worktree made before the rule under
    `core.autocrlf=true` keeps its CRLF until, with nothing uncommitted and no merge in
    progress, `git rm --cached -r -q :/` and `git reset --hard` check every file out again.
    `git add --renormalize`, `git checkout`, `git checkout-index -f -a` and `git reset
    --hard` alone do not.
  - Rules out: `eol=lf` for named paths, whose list nothing would check; every reader
    tolerating CRLF, which cannot make two hosts' hashes agree; `* -text`, which would leave
    LF in the index to a check alone; `core.autocrlf=false` in the workflows, which reaches
    no other clone; a check written into the workflow alone, which `merger` cannot run; an
    `.editorconfig`; removing the tolerance in code.
- Driven by: CI run 43654643980 and lane `measure-crlf`; the first review of the schema
  guard; the probes of `docs/plans/eol-decision.md` at `437fcf6` and its review, which
  narrowed what the check accepts; the owner's approval of 16 November 2026.
- Replaced: nothing stated. `.gitattributes` held the vendor line alone.

**D149. Milestone 1's exit rows: a float remainder inside the boundary is `math`'s, and what no milestone 1 criterion reads is gated at the milestone that reads it** (§5.1, §8.2, §9.3, §10, §14, §18, §22, `lactose-math`, `lactose-net-api`, `lactose-predict`, `lactose-asset`, `lactose-task`, `docs/plans/exit-rows.md`)
- Why: the coordinator's verification pass for milestone 1's exit, at `10cf89e`, found two rows
  gated at milestone 1 that no decision settled and six whose remainder no lane, session or
  decision owned. `docs/plans/exit-rows.md` holds the evidence; these are the decisions.
  - *A float remainder inside the boundary is `Scalar`'s `%` or `Scalar::rem_euclid`, which are
    the `libm` crate's `fmod`. The `%` and `%=` operators on `f32` and `f64`, and the `Rem` and
    `RemAssign` of glam's vectors and simba's SIMD types, are banned in boundary crates.* They
    call the platform `fmod`, which is the stated reason of section 8.2's bans on `rem_euclid`
    and `div_euclid` and the reason `lactose-math` takes its remainder from `libm`, under
    golden bits generated on aarch64 that CI holds on x86-64 Linux and Windows. `fmod` is
    exact, so on a conforming platform library a breach changes no bit: the ban keeps the
    boundary off a library the build does not pin, and its gap is a rule that review holds, not
    a known divergence. At `6f0508a` a reading of the boundary crates' sources and tests finds
    no float `%` outside `lactose-math`'s tests of `Scalar`, and the trace of D145 saw no
    `fmod` from a physics step in a recorded scene. Rules out accepting `%` on `fmod`'s
    exactness, which would leave one platform function trusted inside the boundary and two bans
    without their reason; and a measurement of `fmod` on the CI targets, which nothing would
    read.
  - *The lint is owed at milestone 4, with architecture mode's move to every pull request, and
    it holds the forms it sees.* On the pinned 1.99.0 `clippy::modulo_arithmetic` refuses `%`
    and `%=` on a float value, a constant divisor included, and on signed integers, and passes
    unsigned ones and two constants of one sign, which the compiler folds; it does not see a
    float `%` whose left operand is a reference (`&f64 % f64`, which a closure over `iter()`
    computes), `Rem::rem` or `rem_assign` called as a function, a generic `T: Rem` used at a
    float, or the `Rem` and `RemAssign` of glam's vectors and simba's `AutoSimd` (probes
    outside the tree). `disallowed-methods` on `core::ops::Rem::rem` and
    `core::ops::RemAssign::rem_assign` sees the calls, and `lactose-physics-rapier`, the one
    boundary crate that can name glam or simba, gets a check of its `src` for the operator;
    the reference and generic forms, and the operator in that crate's tests, stay with
    review. Until the lints and the check exist a review holds the whole ban. Rules out a lane
    for it in milestone 1, where no criterion's proof reaches a float `%`; and reading the
    lint, once built, as the whole ban's proof.
  - *The replication gather is timed at milestone 4, with `net`'s packer.* Milestone 1 holds
    the gather path by the netcode spike's mirror check and gives its time no criterion and
    no budget. Whether `World::columns_erased` needs an allocation-free iterator is decided
    from the gather's time on the milestone 4 server; the vector it fills is also what the
    layout mode reorders. Rules out a gather measurement in milestone 1, and reading the
    plan's "the spike measures the gather path" as a timing.
  - *A prediction ring's memory is read when `app` sizes the ring, at milestone 4.* The
    estimate at 10,000 statics is retired: section 10 admits 64 fixed colliders and proxies,
    and what replaces that bound is milestone 3's. A slot's memory on the criterion's scene
    is not owed to the prediction-snapshot criterion, which reads time. Rules out both
    measurements in milestone 1.
  - *SILO's remainders go where a reader first waits.* The mount cost on Linux and Windows
    x86-64 goes to milestone 2's watch loop, the first mount made beside a reader. Whether
    the index's insert leaves the lock, and whether lookups leave it or long steps are split,
    go to milestone 3's streaming design, since `app` takes no dependency on `lactose-asset`
    before it (D136). A lane that calls a lookup from a frame-critical worker sooner owes
    that decision first.
  - *The Windows keeper's unmeasured list is milestone 2's*, read where the first Windows
    client's frame pacing is decided (D144). The desktop boots Windows, so the row keeps its
    closer and its gate: the desktop's Windows `whisk` file at the first commit of main that
    holds the lane and at D144's follow-up if one is made, read against 1 ms, or 2 ms after the
    follow-up.
  - *The linux-x64 runner's edit-to-playing file is checked in as a runner's*, from the
    `measure` workflow's run at the measurement commit. It is the edit-to-playing criterion's
    file on Linux unless session B runs there (`docs/plans/milestone-1.md`, decision 5.9).
    The desktop boots Windows, so no Windows runner's file is owed.
- Driven by: exit step 4 of `docs/plans/milestone-1.md` and the coordinator's pass for it;
  the review of lane `xtask-policy`, which found the `%` route; the planner's reading of the
  boundary crates' sources and its clippy probe on the pinned toolchain; the plan's first
  review, which found the forms `clippy::modulo_arithmetic` does not see and simba's remainder;
  the owner's answer of 16 November 2026, which left the lint at milestone 4.
- Replaced: D119's addendum's "`%` is an operator no lint sees", which holds for
  `disallowed-methods` only (the `clippy.toml` and `crate-tiers.toml` comments that repeat it
  change with the lint's lane); in `docs/plans/milestone-1.md`, section 2's "The spike measures
  the gather path". In section 8.2 nothing: its bans stand and gain one.

**D150. Each package's integration tests are one test binary, except a file that shares
process state; the nightly Miri filters name modules that Miri compiles** (§20, `tools/xtask`,
`.github/workflows/nightly.yml`, every package with integration tests)
- Why: D125's next lever. Each integration-test target is a binary to link, and CI's Windows
  check job was near its limit with 179 of them.
  - *One binary per package.* A package with more than one integration test file builds them as
    one target, `integration`. Its root `tests/integration.rs` declares every other file of
    `tests/` as a module (`autotests = false`). A package with one test file keeps it as a
    target under its own name. A file whose name holds a codename (CLAUDE.md, Names) is declared
    under a name for what it holds, with `#[path]` (`#[path = "sour.rs"] mod recorded;`).
  - *A test file that shares process state stays a binary of its own, with its reason.* The
    tests of one target share a process under `cargo test` and `cargo miri test`; nextest alone
    gives each test its own process. A test file stays separate when it installs what a process
    has one of (a `#[global_allocator]`, the tracing subscriber); measures what is one per
    process (its CPU time, rayon's global pool); asserts when a file lock is let go, which a
    process another test spawns holds until its exec; or is a target that a tool builds alone.
    Each is listed under its reason in `[test_targets]` `separate` of
    `tools/xtask/ci-policy.toml`: 25 targets at the merge. Review found the subscriber case when
    the selection of `lactose-ecs`'s nightly Miri entry failed under Miri in review, and the
    others under plain `cargo test`.
  - *What `cargo xtask boundary` enforces.* It reports a package with more than one test target
    outside the list; a list entry that names no test target; a file of `tests/` that cargo
    would make a target of (`tests/*.rs`, `tests/*/main.rs`) and that no test target compiles;
    and a module of a test target whose name holds a codename. It walks each target's module
    tree as rustc resolves it, each file relative to the file that declares it, through inline
    modules. Whether a file needs a process of its own is not checked; the list holds what
    review found.
  - *The nightly Miri job divides a binary by libtest filter.* Each filter of an entry must be
    `<module>::`. The module must be declared at the root of a test target the entry selects,
    and no `cfg` naming `miri` may compile it out: not on its declaration, not at the top of its
    file, not at the top of the root. A module renamed, removed or compiled out under Miri
    therefore fails the check, instead of the filter silently selecting nothing; a single test
    may still be gated or ignored under Miri. Of a `[miri_split]` package's targets, one entry
    runs a target whole, or exactly two entries divide it, one naming filters and the other
    skipping each with `--skip`. `lactose-ecs` runs in four entries: `erased_rows::` of the lib
    and `integration`; `ownership`, `alloc`, `channel_skip` and `units` whole; the lib and
    `integration` with `--skip erased_rows::`; and the doc tests.
  - *Figures.* Integration-test targets went from 179 to 46. nextest's suites went from 206 to
    73, and its testcases from 2003 to 1863: the support modules' own tests, once compiled into
    every binary that declared them, are now compiled once. Normalised, no test was lost. A cold
    `cargo nextest run --workspace --no-run -j4 --locked` (`CARGO_INCREMENTAL=0`, a fresh target
    directory, Apple M1, one run each, back to back) took 3 min 05 s at the base and 2 min 24 s
    at the merged shape, by cargo's own figure. The base run started at load 2.59; the merged
    run started at 8.41 and reached 76.07 by its end. The figure is indicative only; the Windows
    check job's time on the first CI runs after the merge decides.
- Addendum (milestone 1 exit, 2026-11-16): *the check jobs' times after the merge.* The merge's
  own run failed and `d7a0088` fixed it. The four runs of main since, 43827738169,
  43855576989, 43868030471 and 43872419194 (`d7a0088`, `eca4e0f`, `8941997`, `4ffcd62`),
  restored every check job's cache by a full match. In minutes and seconds, the Windows check
  took 9:08, 9:04, 9:38 and 7:20, the macOS check 6:07, 5:38, 8:23 and 7:28, and the Ubuntu
  check 5:38, 3:48, 5:40 and 5:15. The median of the three most recent is 9:04 on Windows,
  7:28 on macOS and 5:15 on Ubuntu; of all four, 9:06, 6:47.5 and 5:26.5. Before the merge the
  Windows check took 11:39, 11:22 and 9:30 (runs 43781979172, 43795852109 and 43799365983, of
  which the first and the last were full matches): the median of the three most recent is
  26 s under the last full match before the merge, and the conversion's gain on the Windows
  runner is no larger than the runs' own spread. No check job's median passes ten minutes, so
  the milestone 2 plan's (branch `milestone-2-plan`) question 6, which its decision 5.15 asks
  only when one does, is not due. The Windows check's test step, mostly its build, took 8:15,
  8:14, 8:44 and 6:24 in those four runs and its doctests 9 to 14 s, against each check job's
  15-minute timeout; `.github/workflows/ci.yml`'s header carries the figures, and the code
  and workflows cite D150, not D125, since `4b08871`.

**D151. Milestone 1 closes on the Mac: criterion 1 is met by the M1's run on four performance cores, and the x86 half of milestones 0 and 1 is settled in milestone 2's desktop sitting** (§20, §22, `lactose-task`, `docs/plans/milestone-1.md`, `docs/plans/close-on-mac.md`, `docs/results`)
- Why: milestone 1's exit waited on two sittings at the owner's x86 desktop, session A for the
  x86 half of milestone 0's criteria (D138) and session B for criterion 1's proof and the x86
  figures of the other timing criteria (D139). Neither has run. The M1's files are in. At
  `bef3455` its 100k tick takes 10,193.0 µs on one frame worker and 3,344.6 µs on four, against
  4 ms (`docs/results/tick-100k-apple-m1-2026-11-15.md`); criteria 4, 6 and 9 are met there,
  and criterion 5 at `c50b688`. A labelled laptop, an i7-12650H with six performance cores on
  Windows 11, ran `cargo xtask measure --all` at `bef3455` with other work on it. It proves no
  timing criterion; its hashes equal the M1's. It misses where the M1 passes. The owner chose
  to close milestone 1 on the Mac. `docs/plans/close-on-mac.md` holds the evidence; these are
  the decisions.
  - *Criterion 1 is met on the M1 by a direct run: T₄, the median tick on four frame workers,
    is at most 4 ms.* A tick inside the budget on fewer performance cores than the criterion
    grants meets a budget stated for eight. The reading assumes that more frame workers never
    lengthen the tick. The M1's T₁ and T₄ show four workers do not lengthen it against one;
    nothing shows it from four to eight, or on x86. The projection steers as before and is no
    part of the proof. Rules out holding milestone 1 for a machine with eight performance
    cores; and the projection standing as proof on any machine, which D139 ruled out and this
    does not bring back.
  - *Sessions A and B leave milestone 1's exit and run in milestone 2's one desktop sitting*,
    each at the commit milestone 1's plan gives it. Session A passes or fails milestone 0's
    makespan, wake, tick start and steal on x86 and prints the desktop's topology. Session B
    gives the x86 figures of criteria 1, 4, 6 and 9 and compares the headless run's hash.
    Milestone 1's timing criteria are proven by the M1's files, and the desktop's part of each
    row that waited on a session is gated at milestone 2. Criterion 9 is met at the exit on the
    M1's file, 1.56 s against 30; its other platforms' figures are session B's, and Linux has a
    runner's file unless session B runs there (D149). The exit's reviewer reads criteria 1 and
    9 as met as restated, by this decision. Rules out a milestone 1 exit that waits on the
    desktop, and an x86 half that no milestone owns.
  - *The laptop's misses are a finding, gated at milestone 2.* At `bef3455`: the 100k tick
    4,689.9 µs on six frame workers, projected to eight 4,231.6 µs, against 4 ms; the physics
    phase 4,028.4 µs against 3 ms; the wake from an idle pool 236.4 µs at P99 against 35; the
    makespan ratio up to 6.576 at P99 against 1.5. Its prediction slot, 235.5 µs, is of the
    byte form D143 replaced, which the plan records on x86 against no budget. The desktop
    sitting settles each miss: a pass there, or a remedy the planner brings to the owner. Rules
    out reading a labelled, loaded laptop as a failed criterion, and reading it as nothing.
  - *`keeper` runs now, on the M1 under macOS 14.7, before the Mac is upgraded and without
    session A's numbers.* D138's rule otherwise stands: one bounded attempt, or tick start
    restated at 35 µs. A failure of milestone 0's criteria found on x86 in the sitting goes to
    the finding, not to `keeper`. Rules out a second attempt after the x86 numbers.
  - *Section 20 keeps both machines and says whose sitting is whose, and section 22 states the
    reading of criterion 1 with its assumption.* The criterion's words in the milestone table
    do not change.
- Driven by: the owner's answer of 16 November 2026 to the coordinator's question on how
  milestone 1 closes, "Close on the Mac", and the owner's answer of the same day on criterion 9
  at the exit, "Mac now, rest at the sitting"; the M1's and the labelled laptop's result files
  at `bef3455`; the coordinator's rulings of that day on what else the first answer left open;
  the document's first review, which found the plan sentences the first draft left standing and
  the assumption the draft's section 22 sentence left out.
- Replaced: D139's "Criterion 1 is proven by a direct run on eight performance cores". In
  `docs/plans/milestone-1.md`: the heading and sentences of decision 5.1 that 5.1 now names;
  section 4's "Its run of the 100k tick on eight frame workers is criterion 1's proof" and, of
  a failure in session A, its "goes to `keeper`"; section 5's exception for a desktop with
  fewer than eight performance cores; and exit step 1. For the x86 half, D138's "Each is an
  exit condition of milestone 1", and its "after the x86 numbers", both by the addendum there.
  In section 20 and section 22 nothing: each gains a sentence. D144's rule for the desktop's
  Windows `whisk` file stands, and is met at milestone 2.
- Addendum (the milestone 2 plan's re-base, 2026-11-17): *the desktop reads one commit at a sitting,
  and milestone 1's half is read first.* The owner's answers at the re-base. Sessions A and B run in
  a sitting of their own, as soon as the M1's re-run after its upgrade is on main and before
  milestone 2's first crate lane merges. They run at that re-run's commit, not at the three commits
  milestone 1's plan and D144 gave them: `cargo xtask measure --all` writes every file of both, the
  WHISK file among them, and any commit from `0ec2d90` on holds `timer-windows` and `keeper`. The
  desktop's recorded hashes are an emitted file, compared with the linux-x64 file of the nightly at
  that commit by `cargo xtask sour compare`; no digest is used. Session C stays at milestone 2's
  measurement commit, where the same command writes milestone 1's files again. A miss is brought to
  the owner when the first sitting's files are in. Rules out three old commits built under each
  system the desktop boots, and an x86 miss of milestone 1 found when milestone 2 is over. Replaced:
  this entry's "milestone 2's one desktop sitting, each at the commit milestone 1's plan gives it",
  and D144's commit for the desktop's Windows `whisk` file.

**D152. What a world registers is held to section 8.2 wherever it is declared, in a boundary crate or a crate that carries the lint file; a system that writes hashed state is declared in a library and runs in a recorded test; architecture revision 3.4** (§3, §8.1, §8.3, §22, `CLAUDE.md`, `tools/xtask`, `tools/xtask/ci-policy.toml`, `game-sim`, `lactose-app-headless`, `lactose-present-api`, `lactose-presentation`, `lactose-renderer`, `lactose-app-client`, `docs/plans/milestone-1.md`, `docs/plans/milestone-2.md`)
- Why: section 3 makes the determinism boundary a crate boundary, and nothing tied what a world
  registers to the boundary's crates. `lactose-app-headless`'s sketch game declared a persistent
  replicated component, a tick-stage system and a session applier outside every boundary lint; the
  follow-up project review patched the system to read the clock, every check passed, and three runs
  printed three hashes (X1). Lane `exit-tooling` built the check (`87c2c77`, `7094406`, merged at
  `a561b36`). This entry is the rule that check enforces, what review holds beyond it, and what
  milestone 2's crates do about it.
  - *What a world registers is held to every rule of section 8.2, those that review holds included,
    whichever side its crate is on.* That is a `#[system]`, a pass system included, a `#[component]`
    or `#[resource]` that is not `derived`, an implementation of `SessionApplier`, `InputApplier` or
    `StagedState`, a hand-written `impl Reflect`, and the setup and migration functions of a
    `CrateRegistration`. Each is declared in a `[boundary]` crate, in a crate listed under
    `[lint_file_carriers]`, which carries a byte-identical copy of the boundary `clippy.toml`, or in
    test code alone. A lint file is not section 8.2: float `%`, global mutable state and the RNG's
    keying are held by review, and the review of this rule's first text put a float `%` into the
    carrier's system and passed every gate. Rules out a carrier that keeps the lints and breaks the
    rules, and "a pass system of an outside crate writes no hashed column" as the bar, which the
    project review proposed and no tool can check of an exclusive system.
  - *What the tool enforces, and what it does not see.* `cargo xtask boundary` reports the first
    four kinds in the shipped sources of a crate that is neither a boundary crate nor a carrier. It
    matches attributes and traits by the last segment of their path as written, so one brought in
    under another name, written by a macro the crate's source does not spell out, or inside a
    `cfg_attr`, is not seen. It does not see a setup or a migration function, nor which stage a
    system is registered in. Review holds those, and a verification row carries the extension that
    would lift the first.
  - *A carrier stays outside the boundary.* The dependency allowlist does not bind it, so review
    holds what its declared code calls. Its other code is outside, and where that code must reach
    the outside world it takes a local `#[expect]` with its reason. Rules out moving a binary or a
    foundation crate into `[boundary]` to declare a component.
  - *A system that writes a hashed column is declared in a library, and runs on rows in a test that
    links that library and records through the session (X2).* A test comes under SOUR's modes only
    by taking its configuration from the harness session and recording through it, whichever package
    holds it. A copy of a system in test code is not that system, and a test can run a binary's
    system only as a copy: that is how the patched sketch passed. The project review asked for "a
    test that steps a world records through the session"; some thirty test files at `a561b36`
    step a world and record nothing, each asserting one behaviour, so the rule is stated of systems,
    as the review's X4 applied it to the bone systems. No tool reports a system that no recorded
    test runs: review does. Rules out a package-level check, which would need an exemption list and
    add no mode.
  - *The sketch game moves into `game-sim`, and no binary is a carrier.* The rule is false of one
    system at `a561b36`: `sketch::count` is declared in the headless binary, and
    `lactose_app::headless::a_recorded_headless_run` runs a copy. The milestone 2 plan's lane
    `sketch` moves the sketch's component, system and session applier into `game-sim`, a
    `[boundary]` crate that `crate-tiers.toml` already names, which both binaries and the recorded
    tests link. The mover of the client's local world is written there too. The binaries keep the
    `CrateRegistration` and `Game` values, whose types a game crate may not name and which the rule
    does not list. The headless binary's migration function is empty, so by choice it passes
    `migrations: None` and leaves the carriers in that lane, where it could have stayed one for a
    function that does nothing; the client binary is never one. The sketch's session applier runs in
    no recorded test after the move, since the test spawns through an applier of its own: the
    sentence above is of systems, and a verification row carries the applier's recorded run. Rules
    out a library target in each binary's package, each a carrier and a `[harness]` package, and the
    boundary's bans on a client's window code.
  - *Milestone 2's other crates.* `lactose-present-api` declares the presentation components and
    extract's pass system, and joins the carriers with its facade: the merged check refused that
    facade as the milestone 2 plan first wrote it (the review of `exit-tooling`, S1).
    `lactose-presentation` does not join: section 8.1 puts presentation outside, its schedule runs
    on the snapshot, and the boundary file bans the float methods it is written with.
    `lactose-renderer` declares no system: extract's sink hands its slot table the structural log's
    despawns and a restore's reconciliation. Rules out the boundary's float bans on presentation and
    render code.
  - *A pass system leaves the world hash as it found it.* It runs once a frame with the whole world,
    whether or not a tick ran, so it writes no hashed column and nothing a tick's systems read. No
    tool checks that; the lane that adds a pass system proves it with a recorded test, extract's
    first. Rules out a hash that depends on how many frames were drawn.
  - *Section 22 says what milestone 0's zstd load is, and that the eight-core tick is no frame
    budget (the exit review's N4 and N6).* The two loads are tasks of the background class. On the
    M1 they run on the efficiency cores; on a hybrid part under Windows that steering is an open
    verification item; on a part with no efficiency cores they are two low-priority threads beside
    the frame workers, the harder case, and the desktop's first file says which part it is. The
    composed tick with the physics phase takes 5,772.5 µs on the M1's four frame workers and
    projects to 4,433.1 µs on eight, and no criterion reads it.
  - *Milestone 1's exit is recorded* in `docs/plans/milestone-1.md`, section 7, and in one sentence
    of section 22: its steps 1 to 7 were complete at `a561b36` on 16 November 2026 UTC, on the Apple
    M1 under macOS 14.7.4.
  - *The marker moves to architecture 3.4*, since `CLAUDE.md` gains the rule. The milestone 2 plan's
    own rulings are revision 3.5's.
- Driven by: the follow-up project review at `4ffcd62` (X1, X2); the review of lane `exit-tooling`
  (S1), whose probe showed the merged check refusing the milestone 2 plan's `present-api` facade;
  the exit's criteria review at `8941997` (N4, N6); the review of the milestone 2 plan's re-base,
  whose probes showed that a test cannot link a binary's system and that a float `%` in a carrier
  passes every gate; `docs/plans/milestone-2.md`, decision 5.18.
- Replaced: section 8.3's "`[lint_file_carriers]` in `tools/xtask/ci-policy.toml` lists the three";
  section 22's "two background zstd threads", and its placing of `game-sim` wholly in milestone 5;
  the first site of milestone 1's edit-to-playing measurement (`docs/plans/milestone-1.md`, decision
  5.9), which follows the sketch's system into `game-sim`.
- Addendum (lane sketch, 2026-11-18; review rounds 1 to 3): *the sketch game is `game-sim`'s,* at
  `game/game-sim` as architecture section 4 lays out the game crates (the brief named
  `crates/game-sim`; the architecture wins; the workspace members gain `game/*`). It exposes
  `Counter`, `register_types`, `register_systems` and `sessions`, an `fn() -> Box<dyn
  SessionApplier>`, so that `Some(game_sim::sessions)` is a `Game::sessions`, whose type is
  `Option<fn() -> Box<dyn SessionApplier>>`. Only the component key enters the world hash, so
  `Counter` keeps `sketch::counter`; the system is `game_sim::count` (section 6.1), its name in no
  hash, and every SOUR PR-mode hash of 3075ad0 is unchanged. The applier meets
  `crates/sim/README.md`'s contract and runs in the recorded test
  `a_recorded_join_leave_and_rejoin`, which checks the claim and the anchor after every tick. That
  test supersedes two texts of `docs/plans/milestone-2.md` as they stand at 3075ad0: decision 5.18's
  bullet at lines 819-823, "The sketch's session applier moves with it and runs in no recorded test:
  `crates/app/tests/headless.rs` spawns through an applier of its own. Section 8.3's sentence is of
  systems, so nothing is broken, and the applier is under the boundary's lints in `game-sim`; a row
  carries its recorded run. Routing the test's spawn through the shipped applier in this lane would
  risk the recorded stream for no criterion.", and plan row `sketch`'s acceptance sentence at line
  178, "The report says that the session applier runs in no recorded test: the test spawns through
  its own applier." — the shipped applier is recorded by a test of its own, and the recorded stream
  of `a_recorded_headless_run` did not move. The headless binary holds the registration value,
  `GAME_SIM` named `game-sim`, and `GAME`, with `setup` and `migrations` both `None`, and is no
  carrier; `[lint_file_carriers]` is the two proc-macro crates and `lactose-present-api`.
  `crates/app/README.md` and `CrateRegistration`'s rustdoc say the same. Where a game crate's
  registration value and migrations are declared stays verification row 201's decision.
  Edit-to-playing's sketch edit is in `game-sim` from milestone 2 (architecture section 18).

**D153. The milestone 2 plan: how its criteria are read, which machine proves each, the order the render track is built in, and what is re-gated** (§4, §5.1, §5.3, §12.1, §12.2, §12.3, §12.4, §13, §14, §16, §18, §19, §20, §22, `crate-tiers.toml`, `tools/xtask`, `docs/plans/milestone-2.md`)
- Why: section 22 gives milestone 2 seven proofs and names no workload, machine or order for
  them; none of the crates it delivers existed at `a561b36`; twenty-six verification rows gated
  the milestone. `docs/plans/milestone-2.md` is the map and gives each decision's reasons; these are
  the decisions.
  - *The triangle is the client binary's frame, in a fixed-frame mode.* `lactose-app-client`
    steps a fixed clock and scripted input, extracts a local world each frame and draws
    instanced triangles at the extracted transforms through passes the render graph compiled
    and recorded, on a hardware Vulkan driver on Windows and under MoltenVK on macOS. It dumps
    what it drew; a CPU reference rasterised from the dump is compared with the offscreen
    target's readback, in result file `triangle`. Rules out a triangle drawn by a test program
    beside the graph, and a reference that guesses what was drawn.
  - *Extract's 1 ms is the median of extract's pass on N frame workers, at 50,000 rows moved every
    tick among 100,000*, writing the current transform to the device's mapped staging ring in
    render space, where the render side keeps the previous one (D157), and filling the
    presentation snapshot with a stated count of presented rows; the null backend's figure
    and the ring's memory type are recorded beside it. It is read on a quiet Apple M1 and on the
    x86 desktop. Rules out a criterion met on null alone or without the snapshot.
  - *Remote upload's 1 ms is the median frame of ten seconds paced at 144 Hz*: one batch sample
    of 5,000 slots, the conversion to render space and the write to the ring, with one writer
    pushing every slot at 30 Hz and a submit each frame. P99 is recorded. Rules out a figure with
    no writer, or with a ring that never frees.
  - *The minimal renderer is the render slot table, the staging ring, its scatter into a
    persistent instance buffer in the cell-plus-offset format, triangles drawn by instance, the
    latched camera buffer and `RenderFeature`.* The scatter and the format are milestone 3's,
    pulled forward so that the ring's row is final. The GPU scene's meshes and materials,
    cluster submission, culling, deferred lighting, skinning and device-lost recovery stay
    milestone 3's. Rules out a staging format that milestone 3 would rewrite.
  - *The presentation schedule at milestone 2 is interpolation, the camera rig's orbit and boom,
    the remote sample and upload, and event delivery.* Boom collision and pose evaluation are
    milestone 3's, the visual blend of a correction and the shadowing of the replicated copy
    milestone 4's, UI animation, the audio listener and markers milestone 5's. Rules out stubs
    for crates that do not exist.
  - *`rhi-api`'s facade follows the native Metal spike alone*, a throwaway program on the M1,
    never checked in. MoltenVK's open cost figures are taken through `rhi-vulkan` by
    `cargo xtask measure gpu-cost`, since a cost is reported or budgeted and changes no
    signature. Rules out a second throwaway Vulkan program. This replaces D139's order, the
    facade behind three spikes.
  - *Every command that reads or writes a swapchain image is submitted by the present thread, on
    a present queue no other thread submits to, in a family that can draw and present, where the
    device offers one; otherwise the roles share the graphics queue.* Under MoltenVK the
    drawable is taken inside such a submit, on the calling thread with the queue held, and a
    present that blocks holds its queue on any driver. The offscreen target is two images or
    more. The present thread holds one at a time, the newest the frame has finished. The frame
    renders only into one the present thread does not hold, after the timeline value the present
    thread signals when its read of it is done, and from undefined, so nothing crosses back. A
    finished target crosses to the present queue by a semaphore and an ownership transfer or by
    concurrent sharing, and is drawn or blitted into the swapchain image. Rules out a frame
    worker blocked on a drawable, a frame submit waiting behind a present, a frame waiting on
    the present thread through its target, and switching off MoltenVK's synchronous submits.
  - *Slang is one pinned release, which the cooker runs as `slangc` and refuses any other, and
    one command installs it on a host.* The cook checks what it emitted: the non-uniform
    decoration on every access through the heap, and one location for each fragment output on
    both targets; Slang's warnings are errors. SPIR-V and MSL are cooked on every host with equal
    bytes. A metallib is cooked on macOS by the cook's own call of `metal`, as MSL 3.1 for macOS
    14, which is thereby the oldest client. Rules out a Slang taken from a host's SDK, a check
    that reads the source alone, and FFI to Slang before process starts cost the cook something.
  - *One command runs the device tests by one rule: `cargo xtask gpu --driver <name>`.* It
    counts the debug messenger, both Metal validations' lines and MoltenVK's own; the Khronos
    layer is pinned on every host; each run has a canary for each validator, in a process of
    its own, and a silent canary or any other message fails it. A device test is an ignored
    test the command selects, a missing device fails the run, and each test compares against a
    reference computed on the
    CPU. lavapipe runs them on every pull request on linux-x64. Rules out a checked-in image
    and a run that passes because no validator was on.
  - *A hazard is proven by the evidence its class has.* A tracked resource: a synchronisation
    validation message. The host and the GPU: a wrong readback with the GPU made to lag.
    Aliasing, reads through the heap, indirect and index buffers, ownership transfers and
    memory that is not coherent: the null backend's rules, each held by a mutation, since no
    machine in reach shows them. Rules out a proof that cannot fail where it runs, and a run
    that showed nothing recorded as an answer.
  - *No GPU runner.* Hardware runs are the M1's at every merge of a GPU crate, as an extra gate
    under MoltenVK and the validators, the Windows laptop's devices after each such push, and
    the desktop's at the measurement commit. Rules out a paid hosted runner and a self-hosted
    runner on a public repository.
  - *`lactose-app` drives the render side through `present-api` and `rhi-api`, and
    `lactose-app-client` wires the backends.* `cargo xtask tiers` applies `[server_denylist]` to
    `lactose-app`'s closure through normal and build dependencies whether or not the server
    binary exists (D83's addendum). Rules out a feature of `lactose-app` that turns backend
    edges on, and a denylist that first bites at milestone 4.
  - *`lactose-rhi-vulkan` joins `[test_support]`*, so the graph and the renderer run on a device
    in their own tests. Five crates get a facade first: `rhi-api`, `render-graph`, `renderer`,
    `platform`, `present-api`. Rules out a backend-to-backend exception for tests.
  - *`rhi-api` freezes as section 20 says, at the Vulkan backend's first pass of the suite.* A
    later lane amends it in the change that needs it, called out at its merge, as section 20
    allows and D143 did. A planner's decision at the exit records what is frozen, what was
    amended and what `rhi-metal` may still amend. Rules out a freeze by silence, and a decision
    for each amendment.
  - *A crate added from milestone 2 on follows D150, each check job is two, by package group, and
    no check job's median over its three most recent warm runs of main passes ten of its fifteen
    minutes.* The Windows check's stood at 9:13 at the plan's re-base, before the split; a new
    crate goes into the group the rule above `[check_groups]` in `tools/xtask/ci-policy.toml`
    names. Rules out crate lanes pushed onto a job at its timeout, a budget read from one run, and
    runs made again to read it.
  - *The physics phase's stall on render recording is recorded with no threshold* and sets
    `lactose-app`'s default reservation. Rules out a threshold nobody set.
  - *Re-gated*: the directory watch, with its dev session and the mount cost on Linux and
    Windows, to milestone 3; the artist-surfaces decision to milestone 3, where a G-buffer pass
    and `rhi-metal` exist; the mesh and texture load against the 0.5 ms slice to milestone 3;
    device-lost recovery's test to milestone 3; the visual blend of a correction to milestone 4.
- Driven by: architecture section 22 and its exit step in `docs/plans/milestone-1.md`; the RHI
  spike's result (`docs/results/spike-rhi-apple-m1-2026-11-15.md`); the plan's probes of 16
  November 2026 and its two first reviews, whose probes found the empty denylist check, the
  Windows check's real time, MoltenVK's drawable and Slang's three mismatches; the owner's
  ruling of that day that the plan be drafted ahead of milestone 1's exit; the owner's
  answers of 16 and 17 November 2026; and the plan's re-base at `a561b36`, which took D150,
  D151 and D152.
- Replaced: D139's "`lactose-rhi-api`'s facade and `lactose-rhi-null` move to milestone 2,
  behind its MoltenVK, KosmicKrisp and native Metal spikes", in its order alone. D136's and
  D147's placing of the directory watch in milestone 2. Section 20's "on a GPU runner nightly".
  Section 22's placing of the scatter and the cell-plus-offset format wholly in milestone 3,
  and of the client `app` wholly in milestone 4: the client binary arrives at milestone 2 with
  a local world. The status line of `docs/proposals/artist-surfaces.md`. Revision 3.5
  restates each. Section 22's placing of `game-sim` is D152's to replace.

**D154. The Apple interim path until native Metal is MoltenVK; KosmicKrisp is measured beside it on the development Mac, which moves to macOS 27.2.1** (§2 Graphics, §5.1, §12.1, §20, §22, §22.1, `lactose-rhi-vulkan`, `docs/results`)
- Why: section 22.1 asks for the interim path by milestone 2, and section 22 for a MoltenVK and
  a KosmicKrisp spike behind it.
  - *MoltenVK carries section 12.1's list.* Under MoltenVK 1.4.2 on the M1 every item of the RHI
    spike ran with a GPU-side use read back exact, clean under the Khronos layer, Metal API
    validation and Metal shader validation
    (`docs/results/spike-rhi-apple-m1-2026-11-15.md`). What it does not offer, `rhi-api` reports
    as capabilities: whether an attachment of a given usage can be memoryless, whether a
    memoryless attachment keeps its contents across a local read, and indirect count.
  - *Two costs of the path are accepted for one milestone, and one shape it showed is adopted
    for every backend.* Its local read restarts the Metal pass, so the G-buffer in tile memory
    is not shown on Apple before `rhi-metal`. GPU-assisted validation does not run under it, so
    that runs under lavapipe and on the laptop. It takes the drawable inside the submit of any
    command that reads or writes a swapchain image, on the calling thread with the queue held;
    so every such command is the present thread's, on a queue of its own (D153).
  - *KosmicKrisp is measured, not adopted.* It is built on Metal 4, which needs macOS 26 or later
    (Mesa's driver documentation); on macOS 14.7.4 its driver in Vulkan SDK 1.4.363.1 enumerated no
    device. The owner moves the development Mac to macOS 27.2.1 on 17 November 2026, after milestone
    1's criteria were proven and reviewed on macOS 14.7.4 and before milestone 2's first lane, so
    milestone 1 closes on the system its figures were taken on and every milestone 2 figure on the
    M1 is of one system. `rhi-vulkan`'s conformance suite, the swapchain's cases and `cargo xtask
    measure gpu-cost` then run under KosmicKrisp beside MoltenVK, on one machine, with timings.
    Section 22's "KosmicKrisp ... recorded" is those files. A case that fails under it is recorded
    and fails no merge.
  - *MoltenVK stays the driver the M1's gate runs under.* The decision is taken before anything
    has run under KosmicKrisp. MoltenVK also runs on macOS 14 and 15, the oldest of which the
    cook targets. And the path lasts one milestone: `rhi-metal` lands in milestone 3 and carries
    the GPU-driven path, which MoltenVK cannot (D42, D43). A switch of the gate's driver is an
    addendum here, brought to the owner if KosmicKrisp passes every output case of the suite and
    offers a memoryless attachment kept across a local read, GPU-assisted validation that runs,
    or a drawable taken outside a submit.
  - *The upgrade re-bases the M1's figures.* Every M1 result file of milestones 0 and 1 was
    taken on macOS 14.7. The WHISK benchmark and `cargo xtask measure --all` run again in a
    quiet window straight after the upgrade, and the RHI spike's program is run again by its
    file's commands. A figure that crosses a milestone 1 criterion there is a finding for the
    owner; milestone 1 is not reopened. A fix that changes measured code after the upgrade is
    measured on macOS 27.2.1, and its file says so. After it no machine in reach runs macOS 14.
  - Rules out: a gate under a driver nothing has run on; a second gate driver at every merge; a
    KosmicKrisp record taken on a hosted runner's virtual GPU, without timings.
- Driven by: architecture section 22.1; the RHI spike; the plan's probe of 16 November 2026 and
  the GPU review's reading of MoltenVK 1.4.2's source; the owner's answers: on 16 November 2026,
  that the Mac is upgraded at milestone 1's exit; on 17 November, that its system is macOS 27.2.1.
- Replaced: sections 2 and 12.1, which leave the interim path open between the two; revision
  3.5 names it.
- Addendum (the owner's ruling, 19 November 2026, at `vulkan`'s review): **the M1's gate is
  both drivers.** On the M1, `cargo xtask gpu` with no `--driver` runs the Vulkan step under
  MoltenVK, with Metal API and shader validation, and under KosmicKrisp, without them, and a
  failure under either fails it; the rule of "A case that fails under it is recorded and fails
  no merge" ends. KosmicKrisp passed every output case it runs at `vulkan`'s merge and runs
  GPU-assisted validation, which brought the question. The reasons, from reviewer-gpu's review
  of `vulkan`, section 2: each driver catches a removed barrier the other misses, MoltenVK the
  local read's by its pixels and KosmicKrisp the one between two dispatches, which Metal's
  serial compute encoder orders under MoltenVK; KosmicKrisp is not clean under Metal's
  validation, its queue aborting under API validation and its heap's textures not resident
  under shader validation, where MoltenVK is; so gating on both, KosmicKrisp without Metal's
  validation, catches the most, and KosmicKrisp alone would lose the local read's catch and the
  run under Metal's validation. MoltenVK stays the interim path and runs on macOS 14 and 15;
  GPU-assisted validation runs under KosmicKrisp alone (`gpu --gpu-assisted`), since it fails
  in MoltenVK's SPIRV-Cross. Rules out: KosmicKrisp alone as the gate; KosmicKrisp under
  Metal's validation.

**D155. Crash reporting until a build leaves the owner's machines is the panic hook's text report, shared by every engine binary through `lactose-app`; minidumps and symbol upload are decided at milestone 5** (§3, §5.1, §19, §21, §22.1, `lactose-app`, `lactose-app-headless`, `lactose-app-client`)
- Why: section 22.1 asks for crash reporting, minidumps and symbol upload, by milestone 2, and
  milestone 2 adds a second binary and the first calls into a graphics driver.
  - *The hook is `lactose-app`'s.* It was the headless binary's
    (`crates/app-headless/src/main.rs`), and that binary's README and the verification row "The
    milestone 1 crash hook" gave its successor to `lactose-platform`, which `[server_denylist]`
    denies the server. `lactose-app` is what every engine binary links, and the hook is safe
    code. RICOTTA keeps the hook it has (`tools/cook/src/main.rs`): a tool does not link the
    assembly.
  - *The report is text*: the thread, the panic and a forced backtrace, to stderr and to a file
    in a directory the binary names. A directory that cannot be written costs the file alone
    (`docs/verification.md`, section 3). A subprocess test holds the abort path.
  - *A hardware fault is read from the operating system's report.* macOS writes one by default.
    Windows keeps a local dump once Windows Error Reporting's `LocalDumps` key is set, which is
    off by default and needs an administrator; the owner sets it on the laptop and the desktop.
    The validation layers and these are what diagnose a fault inside a driver call on the
    owner's machines.
  - *No minidump writer, no monitor process and no symbol upload are built.* A writer that
    catches a hardware fault runs in a signal handler, and section 21 admits `unsafe` for that
    in no crate every binary links, or in a second process, which is a monitor to build and
    ship. An upload needs a service and a symbol store, and nothing reads either before a build
    goes to a tester.
  - Rules out: a hook in a crate the server cannot link; a spend on a crash service before
    there is a tester.
- Driven by: architecture section 22.1; `crate-tiers.toml`; the owner's answer of 16 November 2026.
- Replaced: section 22.1's "Crash reporting: minidumps and symbol upload" by milestone 2, which
  moves to milestone 5; sections 3 and 5.1's "crash dump", which revision 3.5 states as
  the text report; the row's and the headless README's "`lactose-platform` ... whose hook
  replaces this one".
- Addendum (lane crash-hook, 2026-11-23; review rounds 1 and 2): built.
  `lactose_app::install_crash_hook(binary: &'static str, dir: Option<PathBuf>)` installs the panic
  hook, and every engine binary calls it first in `main` (`crates/app/README.md`, "The crash
  hook"). It asserts at startup that `binary`, which names the file, is one non-empty path
  component. On a panic on any thread it takes a lock it never releases, so that a second thread's
  panic waits for the abort and the report is the first panic's. While it holds that lock it takes
  `std`'s backtrace lock alone, inside `std`'s capture and symbol lookup, where no user code runs
  and the engine's allocator takes no lock, so no thread that waits on the hook or holds a lock the
  panicking thread waits on can hold it; a panic inside the hook makes `std` abort before the hook
  runs again. It captures a backtrace with `Backtrace::force_capture`; writes to stderr `<binary>
  crashed`, `thread: <name>` and the panic's location and message, before anything else that can
  stall, since formatting the backtrace reads its symbols from the executable's files; then
  `backtrace:` and the backtrace; then, when `dir` is `Some`, creates the directory with its
  parents and writes the whole report, the same bytes, to a new file in it,
  `<binary>-<YYYYMMDD>T<HHMMSS>.<mmm>Z-<process id>.txt` in UTC, opened with `create_new`, so that
  two crashes in one directory never share a name, no report replaces another, and the files sort
  by time; a file whose write failed is removed; then one line on stderr, naming the file, or the
  path that failed with its error; then `std::process::abort`, in every profile. A directory or a
  file that cannot be created or written costs the file alone, and is never a second panic. `None`
  writes stderr alone (`docs/verification.md`, section 3, the writable disk). It is `std` alone: no
  `unsafe`, no signal handler, no dependency added.
  - *Stderr is written through a duplicate of its handle* (`AsFd` or `AsHandle`, then
    `try_clone_to_owned`), never through `std`'s stderr lock. Review round 1 found that the lock
    deadlocks the hook: a thread that panics inside `eprintln!` holds the stderr lock while its hook
    waits for the first panic's, and a thread waiting inside `eprintln!` on a lock the panicking
    thread holds keeps the stderr lock until the abort, which hung the milestone 1 hook and
    RICOTTA's too. Review round 2 found the same hang where the duplicate fails and the hook fell
    back to the locked stderr: a full descriptor table (EMFILE), itself a common cause of a panic.
    So the hook duplicates the handle at the panic, which follows a stderr redirected since
    install, and keeps a second duplicate made at install for a panic whose own duplicate fails;
    with neither it writes no stderr and goes on to the file. The reserve costs one descriptor or
    handle for the life of the process. On Windows a process with no console has a null stderr,
    which `std` copies without duplicating; a write to it fails and writes nothing, as `std`'s
    stderr does there, so the report of such a process is its file. The costs: what other threads
    write to stderr meanwhile can interleave with the report on the terminal, and on a Windows
    console that is not UTF-8 non-ASCII text prints in the console's code page, since a raw handle
    bypasses `std`'s conversion for the console; the file is written whole and in UTF-8.
  - *RICOTTA keeps a hook of its own*, since a tool does not link the assembly: the same report on
    stderr alone, the same never-released lock, so that two threads that panic at once print one
    report, and the same two duplicates.
  - *The headless binary's directory* is the environment variable `LACTOSE_CRASH_DIR`, or `crash`
    in the working directory when it is unset or empty, created only when a panic needs it: a run
    that does not panic leaves nothing. The rule is the binary's, not `lactose-app`'s, since a
    binary that runs on a player's machine will name a per-user directory.
  - *The test-only panic path is an environment variable, `LACTOSE_TEST_PANIC`* (the binary's
    `src/test_hook.rs`). Set and not empty, it replaces the run's frame callback with one that
    panics on its first call, on the frame worker that runs the timer root, before any tick:
    plainly; or, with `stderr-held`, while another thread is inside `eprintln!` and panics there a
    second later; or, with `stderr-blocked`, holding a lock another thread waits on inside
    `eprintln!`; or, on unix, with `stderr-blocked-emfile`, the same with the descriptor table
    filled first. Unset or empty, the binary's paths are the ones it had. An environment variable
    leaves the argument grammar untouched and needs no build of its own, which a cargo feature on a
    feature root (`[feature_roots]`) would; the binary itself carries the lock cases, not an
    example or a second binary, so that the test runs the headless binary's own wiring, the call
    first in `main` and the directory rule; and the panic is where an engine panic happens, inside
    a job under the abort-on-unwind guard, so the test shows the hook reporting before the guard
    and the report naming a worker (`whisk-frame-<n>`). It makes no state reachable that a panic
    would not: it is the process's own abort.
  - *The proof* is `crates/app-headless/tests/crash.rs`, which runs the binary in a subprocess and
    kills a run that has not exited in 30 s: the exit is SIGABRT on unix and
    `STATUS_STACK_BUFFER_OVERRUN` (0xC0000409) on Windows; the report is on stderr, with the
    thread, the message and a backtrace with frames, naming the timer root on unix; the file holds
    the same bytes and carries the child's process ID; the default directory is `crash` under the
    working directory; a directory below a regular file and, on unix and for a user other than
    root, a read-only directory cost the file alone; both lock cases report and abort, and each
    hung until killed on the hook before review round 1; on unix, with the descriptor limit
    lowered to 256 and the table full, the lock case still reports on stderr, the line names the
    file that could not be created, and the run aborts, where the hook before review round 2 hung
    until killed; a run with the variable unset or empty exits 0 and creates no directory.
    `lactose-app`'s unit tests hold the name's UTC date, the refusal to replace a file, the
    removal of a file whose write failed, and the binary name's check. Tests install no hook
    (D16).
  - *Not covered*: on Linux, a panic in a foreign library's thread-exit destructor after `std`'s
    thread cleanup may make `std::thread::current` panic inside the hook, which `std` aborts with no
    report. It is unverified and not built around. A stderr closed at startup and opened later has
    no reserve; `std` reopens a closed descriptor 2 at startup on unix.
  - *The M1 keeps a system report of a Rust abort.* On macOS 27.2.1, ReportCrash wrote one `.ips`
    (`EXC_CRASH`, `SIGABRT`) under the user's DiagnosticReports for each abort of the test's
    subprocess. The laptop's and the desktop's `LocalDumps` setting is the owner's to record
    (verification row 190).
  - *The crossing*: `crates/persist/tests/diff.rs`'s two imports and the migration step that only
    its `cfg(debug_assertions)` test uses moved into that test, and a release build of
    `lactose-persist`'s tests prints no warning.

**D156. On macOS tick start is held to 50 µs at P99** (§22, `lactose-task`, `docs/results`)
- Why: the development Mac moved to macOS 27.2.1 on 17 November 2026 (D154), and the M1's re-run
  there fails D138's 35 µs with the executor's code unchanged: at 60 Hz, P99 34.6 to 38.3 µs and
  P50 6.5 to 8.7 µs in four full runs (`docs/results/whisk-apple-m1-2026-11-17.md`, `-run2`,
  `-run3` and `-at-0ec2d90`), against 24.4 to 29.9 µs and 2.6 to 3.7 µs in the four files of
  macOS 14.7.4. The remeasurement of 17 November 2026 at `d290812`
  (`docs/results/whisk-apple-m1-2026-11-17-at-d290812.md` and its two suffixed files), with the
  system daemon of the first evening idle, gave P99 24.3, 27.6 and 30.3 µs and P50 2.7 to 3.6 µs.
  While the daemon was busy, the cost of work that starts after an idle gap rose, and more with the
  gap: against the file at `0ec2d90` the process's CPU per event rose 8 to 9 µs at a 2 ms period
  and 28 to 34 µs at 60 Hz, and the 2 ms period, whose timed waits end as the 60 Hz period's do,
  moved by 2 to 3 µs at P99 and not at the median. With it idle the 60 Hz row's median is macOS
  14.7.4's again and its P99 within 0.4 µs of that system's files, so its load explains most of
  the miss; the rest of the rise stayed, CPU per event 7 to 8 µs over that file at 2 ms and 13 to
  16 µs at 60 Hz, and the 2 ms period's P99 at 26.5 to 33.8 µs; and one run of three reached
  30 µs. It was busy re-checking a third-party login agent that relaunched a helper every two
  minutes, and it is busy again whenever such a loop runs.
  - *The figure is what the operating system gives*, as D113 set the push criterion and D138 this
    one. 50 µs is the worst full run on macOS 27.2.1, 38.3 µs, plus the 7.7 µs between the best
    and worst runs of the shipped keeper on macOS 14.7.4 (22.2 to 29.9 µs), rounded up to the
    next 5 µs.
  - *No consumer needs 35 µs.* Lateness does not accumulate (`TickPacer::poll`), 50 µs is 0.3% of
    a tick, and Windows is held to 1 ms (D144).
  - *Linux keeps 35 µs and Windows 1 ms.* Neither has a figure that says otherwise; the desktop's
    first sitting gives them (D151).
  - *The files of macOS 14.7.4 stay milestone 1's proof*, and milestone 1 is not reopened (D154).
  - *It is read again at milestone 2's measurement commit.* If the M1's file there is under
    30 µs, the planner proposes 35 µs again.
  - Rules out: another attempt at the keeper for this cause in milestone 2, the lead-up warm spin
    staying D113's builder option; reading the criterion on macOS as a regression gate finer
    than about 12 µs, since a quiet window's file is read against the last one
    (`docs/plans/milestone-2.md`, section 9).
- Driven by: the quiet window of 17 November 2026 (`097f489`);
  `docs/proposals/tick-start-macos-27.md`; the owner's ruling of 17 November 2026; the
  remeasurement at `d290812`.
- Replaced: on macOS, the 35 µs of D138's addendum for tick start.

**D157. `lactose-present-api`: what a world holds for presentation, what extract gives the renderer's sink and the snapshot, and how a frame's events are published** (§5.3, §6.1, §8.1, §9.4, §12.4, §13, `lactose-present-api`, `lactose-predict`)
- Why: sections 5.3 and 13 name the presentation components, extract and the snapshot and leave
  their shapes open, and the milestone 2 plan's decisions 5.2, 5.5 and 5.18 fix where extract is
  declared and what the renderer may not declare. The facade settles the rest.
  - *The four components are authored state.* `MeshInstance`, `Light`, `Decal` and `CameraRig`
    are `persistent, replicated, extracted` and none is `derived`: a baseline and a save hold
    them and a client receives them. They hold `lactose_math` quantities, integers and asset
    references typed by uninhabited markers of this crate, which a reader re-types by ID. Rules
    out a `derived` presentation component, a raw float in hashed state, and a dependency on the
    crates that own the mesh, material, sound and effect types.
  - *A world holds the authored camera rig alone*: the pivot offset and the boom's rest length.
    Yaw and pitch are the input sample's and the boom's length this frame is presentation's. The
    camera pivot of section 5.3 is `CameraRig::pivot_of` the interpolated transform. Rules out a
    camera component or resource that presentation writes into a world, and a pivot field in
    the snapshot.
  - *A request carries where it happens*, in simulation space, so presentation needs no row of
    the origin entity. `DebugShape` is a tick's only way to the debug-draw buffer, and a shape
    is drawn until presentation acquires a snapshot of another tick, or a cut. Rules out an
    engine enumeration of sounds (section 6.1's `AudioRequest::Footstep`), a request that needs
    its origin alive at delivery, and a debug-draw resource in a world.
  - *Extract is one exclusive pass system that takes the world by shared reference, and no
    other system reaches its state.* It is `present::extract` in every world kind and
    `lactose_predict::EXCLUSIVE_SYSTEMS` lists its key. Its `ExtractState` is held in a service
    resource of a type private to the crate, which `setup` inserts and only `present::extract`
    names: a system that names `Res<ExtractState>` or `ResMut<ExtractState>` does not build
    (`MissingResource`). `app` reaches the state through `extract_state(&mut Simulation)`,
    between runs; it takes the `Simulation` because an exclusive system holds the `World`. It
    writes no column, resource, event, log entry or stamp; `present-impl` proves that with a
    recorded test whose hashes are equal before and after a pass and equal to the same scene
    with no pass run. Rules out a tick system that reads what a pass did, installs an output,
    runs a pass or publishes; extract clearing a dirty bit or keeping a "last extracted"
    column; and a system in the renderer.
  - *The extract set is by world kind.* A `Server` world: every row. A `Prediction` world: the
    rows with `ClaimedBy`. A `Client` world: every row, with no `Transform` or `Teleported`
    copied and no row written to the sink. Rules out remote transforms through extract (section
    5.3) and a prediction world's proxies drawn twice.
  - *The sink is given current placements, the removals and the full-pass signal; it draws a
    tick's placements from one base.* A row is the key, the mesh, the placement in render space
    and a no-interpolate flag. The sink keeps, per key and kind, a previous placement, a
    current one and a base: the placement it held as current when the first pass of the
    current tick began, at its `begin` for that kind whose tick differs from the tick of the
    `begin` before it for that kind, the tick before's state. At a `begin` whose tick is
    earlier than that one's, it drops every base of the kind and takes none until the next
    tick. A write sets the previous placement to the base and the current to the row's; a
    flagged write, or one for a key with no base, sets both to the row's and leaves the base
    alone. That costs the sink one more placement per key and kind. A row a tick moved is
    written once more after the next tick so the two become equal. The flag compares
    `Teleported` with the pass's covered tick, the tick of the base, which carries over a pass
    of the same tick, and is set on every row of a pass at a tick earlier than the previous
    pass's. So a rollback in a frame with no step is drawn from the tick before to the
    corrected state, as the snapshot's pair is, also after a teleport the tick flagged; one
    after a resync to an earlier tick finds no base and is shown at once, as its snapshot,
    which takes the place of a cut, is; a correction that sets `Teleported` at the tick it
    re-simulates is shown at once by both outputs; and the two agree on a row that is an
    instance and a presented row whenever every pass is published and acquired, but for a key
    new to the sink and an edit between ticks. Removals are the structural log's despawns and
    losses of `Transform`, `MeshInstance` or `ClaimedBy` since the previous pass. A pass is
    full when an output was installed, the mark is not current or the log cursor is stale.
    Rules out a keyed table in extract, a previous transform read from a world that holds one,
    a corrected placement drawn from where the frame before showed it, from a teleport the
    correction undid or from a state of a later tick than the world's, and a renderer system
    that reads the structural log (the plan's decision 5.18).
  - *The snapshot holds presented rows, not instances*: rows with an extracted component other
    than `Transform`, `Teleported` and `MeshInstance`, each with every extracted component it
    has. A row that is only a mesh and a transform goes to the sink alone. Rules out copying
    every transform twice a tick (the plan's decision 5.2 foresaw the choice) and a snapshot of
    differences.
  - *Exactly three buffers, in safe Rust.* The reader holds its last pair, the writer the third;
    when the writer needs a buffer and none is free it takes back the newest published
    snapshot, which the reader does not hold. A lock is held for the exchange alone. An
    acquire returns the newest published snapshot and the one it follows: the newest the
    channel had when it was published, or for a snapshot that took another's place what that
    one followed, or once acquired the older of its pair; or the reader's newer one when the
    channel no longer has that. A reader that acquires every publication gets the two newest
    published. An acquire stops publishing what was published before its newer snapshot. One
    made while a pass writes the latest publication, which it took back, returns the reader's
    newer snapshot twice and lets the older go, so the next pass finds a buffer free: with
    three buffers that pair is forced, and holding the older instead would leave a reader that
    always acquires there with no later snapshot. A reader at the pass rate whose acquire falls
    inside a pass's span, between its taking a buffer and its publication, gets that pair every
    second acquire and sees every second snapshot: motion stays forward and every such pair is
    flagged, so it is a stutter, never a wrong draw, and a frame that acquires after `publish`
    gets none; `frame-design` settles when the reader acquires. A snapshot is a cut when a full
    pass in a `Server` or `Client` world wrote it, when its tick is earlier than the tick of the
    snapshot published last in any kind (a prediction world resynchronised to an earlier
    tick), or when it takes the place of a cut. The exchange keeps a mark at the last
    snapshot published that is a cut by its own cause, and marks every snapshot published a
    cut until an acquire returns one published at or after the mark; a snapshot marked so
    does not move it. So a reader blends nothing across a cut, even one taken back unseen,
    though the newer snapshot it gets may be of a later pass than the cut's, and the mark is
    passed by the third acquire after it that follows a publication, whatever the reader's
    cadence. An unpublished snapshot a later pass updates keeps a cut and a full mark. A full
    pass in a prediction world, of the tick of the snapshot published last, takes that
    snapshot's place and follows what it followed: a rollback in a frame with no step gives
    the pair (S_{t-1}, S_t'), not (S_t, S_t'). Rules out an `unsafe` lock-free buffer in a
    crate section 21 does not list, a fourth buffer for a slow reader (a fourth would remove
    the window pair; architecture 5.3's triple buffer stands unless `frame-design` shows the
    stutter matters), a pass that waits for a frame, a one-tick pair at every misprediction, a
    pair interpolated backwards in time, a reader that never sees a later snapshot, and a cut
    that marks every snapshot for good.
  - *`app` publishes a frame's events with its snapshot*, through `ExtractState::publish`
    (reached by `extract_state`) after `Simulation::run_passes` and
    `World::take_present_events`. Events travel beside the snapshots: each emission is in
    exactly one frame's batch. With no writer installed, or once the reading half is dropped,
    the batch is dropped. Rules out extract taking the events, which is a write to the world,
    events lost with a skipped snapshot, and events accumulating for a reader that is gone.
  - *View-models and the debug-draw buffer are the render side's.* `ViewModels` is a table of
    `derived` resource types that no world registers; `DebugDraw` is a plain buffer. Rules out
    a view-model in a world, written from outside the boundary (D152).
- Driven by: architecture sections 5.3, 6.1, 8.1, 9.4 and 13; D152; the milestone 2 plan,
  decisions 5.2, 5.5 and 5.18; `crates/ecs/README.md`, `crates/sim/README.md`,
  `crates/physics-api/README.md`; review rounds 1 to 4 of the facade.
- Replaced: section 5.3's "holds previous and current transforms, camera pivot, presentation
  components and events" and "Remote entities are not in it"; section 6.1's example line
  `AudioRequest::Footstep`; the plan's decision 5.2, "the write of the previous and current
  transform to the staging ring"; D153's "writing the previous and current transform to the
  device's mapped staging ring in render space" and its copy in the plan's section 11.
- Addendum (lane present-impl, 2026-11-18; review rounds 1 to 4): *implemented, with no public
  signature changed.* Extract reads a chunk's columns together through `World::chunks` (`ChunkRef`),
  added to `lactose-ecs` as the facade allowed, and forks a job per chunk. Every pass at a tick
  other than the previous pass's calls the sink's `begin` and `end`, with nothing between them when
  it has nothing to write, so the ticks of the sink's `begin`s are extract's pass ticks and the
  sink's base drop falls at exactly the passes extract flags as earlier-tick; review round 1 found
  that a pass that called nothing after a still tick hid a resync from the sink (RSS, RSS3, RSSR).
  The earlier-tick rule has three parts, none redundant: the snapshot's cut keeps the frame from
  drawing backward; the sink's base drop keeps a rollback after a resync from being drawn from a
  base of before it; extract's flag states on the row that it is not interpolated, which is all a
  sink that keeps no base has. A sink's `write` runs on several workers at once and never waits for
  a ring region, a fence or another job; a row it cannot take is dropped and counted, and written
  again only as it would have been without the drop (the settling write, a change, a full pass). The
  triple buffer is safe Rust under one `Mutex`, with `Arc::get_mut` keeping the written buffer
  unshared, so it carries no `unsafe`. The lock is held for a constant-time exchange of buffer
  handles and event batches: `publish` links a list node it allocated before taking the lock, and
  the batches are folded, in time linear in the events, and dropped outside it. No loom model or
  Miri run covers it; architecture section 3 names the lock. A reader that stops acquiring costs
  memory, one batch per publication with an event; what it receives when it returns is
  `frame-design`'s decision.
- Addendum (lane `snapshot-order`, 2026-11-26; D164; review round 1): *the fill keeps its
  places as a hint.* `ExtractState` keeps the presented rows' places from the pass that last
  sorted them, in ascending key order, each a key, the index of its chunk among that pass's
  presented chunks and its row in the chunk. A pass that writes a snapshot, and an idle pass
  whose log holds an entry, checks every place against the key its chunk holds there and the
  places' count against the presented rows, and sorts the places again from the chunks when
  either check fails. The places are one sort of distinct positions, so as many as there are
  rows, each holding its key, are every row once and in key order. A place says where a row
  is and never what it holds: each copied column is read from the row's chunk at every pass,
  since a row can keep its chunk and its row while its archetype changes, and no byte of the
  snapshot depends on a place (architecture section 8.2). An archetype change that keeps a
  row's chunk and row, and a move to another region, the region being a column of the chunk,
  keep the place. Under SOUR's layout modes, which permute rows at every sync point, a pass
  sorts wherever a permutation moved a presented row: 1,409 to 1,551 sorts over 1,682 passes,
  1,553 of which wrote, in the lane's unit tests. The fill reads the places only through the
  order `settle` returns for the pass's chunks, so a fill from places not settled on them does
  not compile, and `PresentSnapshot::fill`, crate-private, takes each row's key with its bytes
  in one call, so the two cannot part. The copy walks the presented rows once for each copied
  component, so it grows with the rows times the components: twelve more `extracted`
  components, each on one row, took the half from 107 to 139 µs at 5,000 rows in the review's
  probe. The buffers stay whole as D157 chose, and no public signature changed.

**D158. `lactose-rhi-api`'s facade: a refused call is a value that names its rule, null checks every rule and a device backend every rule whose breach would be undefined behaviour, a GPU fault or an abort, with two stated residuals; a device backend's records are guarded by one short lock that recording does not take; states are the caller's, on queues named by role; a pass declares what it reaches; the present role is reached through the swapchain alone; and the facade takes a side on each of the native Metal spike's three conflicts until the freeze** (§3, §5.1, §12.1, §12.2, §19, §20, §21, `lactose-rhi-api`, `lactose-rhi-null`, `lactose-rhi-vulkan`, `lactose-rhi-metal`, `lactose-render-graph`, `lactose-renderer`, `lactose-platform`, `lactose-app`, `tools/cook`)
- Why: section 12.1 lists what the interface holds and not its shape. The RHI spike's fourteen
  points and the native Metal spike's three more say what it must expose, and the Metal spike's
  list what it must not. The facade is unstable (D43), and the freeze decision at `vulkan`'s
  merge keeps or amends every item here (the milestone 2 plan's decision 5.13).
  - *Backends are `dyn` objects and each is its own constructor.* `Device` is `Send + Sync`;
    `Encoder` and `Swapchain` are `Send` and not `Sync`; all three are object-safe (D64, plan
    decision 5.11). A handle is a `lactose-core` handle, an index and a generation. The facade
    has no constructor: each backend exports a function over `DeviceRequest`, and null's also
    takes the `Capabilities` it reports. A handle another device issued is refused by null,
    whose devices draw generations from one count for the process; on a device it resolves to
    nothing, and is refused as stale, or to a live resource of that device under every check of
    the call. Rules out: a consumer generic over a backend; a factory trait before a second
    caller needs one, which recovery after a loss may at milestone 3; a generation base for each
    device in `lactose-core`'s handle table, which keeps two devices' handles apart only until a
    table reuses an index.
  - *A refused call is a value, and no call's arguments reach undefined behaviour.* A call that
    breaks a rule a backend checks returns an error of kind `InvalidData` whose source names one
    of 22 rules, by the names the two result files gave them, and `Rule::of` finds it through
    any error that wraps it. Null checks every rule. A device backend checks every clause whose
    breach on a device would be undefined behaviour in the process, a GPU fault or an abort
    inside the driver, Metal API validation's asserts included: a stale handle, at its call or
    at the submit of an encoder that recorded it; a destroy, a reset or a resize under a pending
    submit of any queue, a host access to a buffer a pending submit writes, a destroy of an
    image a slot holds, of a block an image is placed in, or of a sampler while a submit made
    before it is pending; host ranges, overlapping host access, and a destroy or a submit that
    writes a buffer under one; every use outside a usage, a pass's attachments and a pipeline's
    formats; the bounds of host ranges, heap slots, placements, push constants, copy regions,
    the scissor, the viewport against the device's limits, the index buffer and the indices a
    direct draw reads, indirect arguments with their alignment, a dispatch's counts against the
    device's limit, and a swapchain extent with a zero dimension; a slot or an address pushed
    that the pass did not declare, a declared slot that is empty, and one written since its pass
    began; a memoryless attachment stored or kept; a slot written under a pending declaration,
    and a submit that declares a slot whose write is in progress; the rules of a timeline
    semaphore; an unreported capability, and a SPIR-V module that declares a capability or an
    extension the device did not enable; a submit to the present role; a present whose submit is
    not released within its bound; the swapchain's order; and every `encoding` clause. A draw of
    an empty range, a dispatch of a zero count and an indirect draw of no records record
    nothing. What a device keeps for its checks is a few records, each cheap beside the driver
    call it guards (the crate's README, "What a device backend keeps"). The methods are safe
    Rust and must be: their callers are crates that forbid `unsafe` (section 21), which is why
    no call may reach undefined behaviour, not a licence for one to. Two residuals are accepted,
    and each device backend's `SAFETY.md` names both. The first is the clauses left to null,
    whose breach on a device gives a wrong image, a stale read or a race between passes: null
    catches them in every consumer's tests, and the validators of plan decision 5.10 catch them
    on a GPU. The second is a shader's code and what a shader reaches through data alone. A
    shader's code is the cook's and is trusted. A backend checks a module's form: its magic and
    version, and on SPIR-V its `OpCapability` and `OpExtension` instructions against what the
    device enabled (`capability`, every backend that takes SPIR-V; a Metal target declares none,
    and Metal's compiler refuses what the GPU cannot run). What a malformed module does, and
    what a shader reaches through data alone (an address, a slot number or a sampler index held
    in push bytes or a buffer, an indirect record's contents or a dispatch's counts), may fault
    the GPU or race a host access. The cook's checks guard it, and Metal shader validation and
    Vulkan's GPU-assisted validation catch it in tests; a placeholder image in every empty slot,
    resident wherever a pass reaches the heap, and a placeholder sampler in every free entry of
    the sampler table turn a stale number into a wrong image. Rules out: `unsafe fn` on the
    traits; a panic for a misuse, which a test could not name; a device backend that tracks
    every command's state, which is a second null on the recording path; a safe call that a
    caller's arguments alone drive into undefined behaviour, a shader's code and what it reaches
    through data alone excepted, which are the second residual.
  - *What a device backend keeps for its checks is guarded by one short lock, which recording
    does not take.* Its handle tables, its stamps and counts, and the host accesses in progress
    on each buffer are reached by several threads at once on the per-frame path, the extract
    sink's jobs through `write_buffer` among them. A call holds the lock once for its checks and
    the updates they permit, for a submit a walk over the handles it names, and never across a
    wait, a driver call or a caller's closure. Where a call must make a driver call or run the
    caller's closure between its check and its effect (a host lend, a host signal, a heap
    write), its first hold sets a mark that every conflicting check refuses, and a second hold
    clears it and decides nothing; every submit takes a second hold after its driver call, under
    its queue's lock, to record that its queue's driver has received it and, where the call
    failed, to drop its promises and its points. A present's walk also covers the points its
    submit depends on, and is made again after a wait for a point it could not decide, a wait
    made with no lock held. A driver value a check needs is read before the lock and folded, in
    the hold, into the greatest value the records know its timeline has reached, which every
    check takes; `wait_timeline` and `timeline_value` take a hold after their driver call to
    fold in what they saw. A queue's lock is taken before the record's and kept through the
    driver's submit; the heap's is taken before a slot's first hold and kept through its
    descriptor write and its second hold. A recording call resolves a handle, or a declared
    slot's image as its pass begins, through a lock on that one entry alone, in a table whose
    entries do not move while the device lives, and the encoder keeps a count of what it
    resolved until its reset. Section 3 names these locks among those it permits. Each device
    backend's `SAFETY.md` lists them in their order: a queue's lock or the heap's, then the
    record's, then an entry's, and never two queue locks. Rules out: a check and the update it
    permits in two holds with nothing to refuse what falls between them, which lets a destroy, a
    host access or another submit through; a queue's lock around the driver's submit alone,
    which stamps points out of the driver's order; the record's lock held as a reader across a
    recording driver call, which stops every recording thread behind one waiting update and runs
    a validator's message, the caller's sink, under it; a set of host ranges that takes no lock,
    which is either bounded, a refusal a consumer must keep under at a count the facade cannot
    know, or a lock-free list with a reclamation of its own; a lock held while `fill` or `read`
    runs; a slot's record changed before its descriptor write without a mark, which lets a
    submit walk the new record and reach the old descriptor; a table that moves its entries as
    it grows, under a recording thread's lookup; a driver value read under the record's lock,
    which with the Khronos validation layer waits for the layer's queue thread to retire the
    work it shows, and through it for the GPU, with every caller of the lock behind it.
  - *Capabilities are required or reported, and nothing is enabled.* A device that lacks the
    required set is not created. The reported set is one value for the device's life, and a call
    that needs a field reported `false` is refused by every backend. A backend turns on whatever
    its driver offers. The RHI spike's required set loses runtime descriptor arrays: the heap is
    a fixed array and the cook refuses a module that declares one (plan decision 5.8). It gains
    `shaderInt64` and `shaderStorageImageReadWithoutFormat`, which Slang declares for an address
    held as a 64-bit integer and for the local read, and `drawIndirectFirstInstance`, which an
    indirect record's `first_instance` needs. The heap's and the sampler table's capacities are
    the request's, `HEAP_SLOTS_DEFAULT` and `SAMPLERS_DEFAULT` for milestone 2's cooked shaders.
    `compute_groups`, `viewport_extent` and `viewport_bounds` are the driver's limits on a
    dispatch's counts and on a viewport's size and edges, at least Vulkan's least (65535 in each
    dimension; 4096; -8192 to 8191), which `Capabilities::LEAST` holds, so null catches on the
    M1 a dispatch or a viewport only a device at that least would break; `rhi-metal`, for which
    Metal publishes none, reports what MoltenVK reports for the same GPU, which hands both to
    Metal unchanged, but for `viewport_bounds`: on an Apple GPU `rhi-metal` and `vulkan` report
    at most -16384 to 16383, the range the facade's GPU review saw the M1 honour, since past a
    far edge near 24,576, inside MoltenVK's -32768 to 32767, the M1 draws nothing.
    `memoryless_colour` is reported for a colour attachment whose usage holds `INPUT`, the
    G-buffer's, which is the image MoltenVK keeps from lazily allocated memory. Rules out: a
    list of features a caller enables; a capability that changes after creation.
  - *Queues are named by role, and two queues are ordered by timeline points alone.* Graphics,
    compute and present; the layout reports which roles have a queue of their own, and decides
    only whether a change of state between two roles is an ownership transfer. Submits to one
    queue run in the order the calls return, and a submit may be held by every earlier one to
    its queue, as null holds it. A submit takes its queue's lock before its walk of the records
    and keeps it through the driver's submit, so a queue's points grow in the order its driver
    receives them; a driver's submit that fails after the walk has its point signalled by a
    batch with no work, every Vulkan signal at all stages, submitted before the lock is let go,
    never from the host, which would count the queue's earlier pending submits complete; it
    drops the failed submit's promises and points, and should the batch fail too, the queue's
    next submit passes the point. A submit that changes a resource's state or owner while a
    pending submit of another queue uses it waits for a point that submit signals. For every
    rule that names a pending submit, null counts a submit pending until the caller has seen a
    point that it, a later submit to its queue, or a submit that waits for such a point,
    signals. A device backend's pending is completion, read from the driver before the lock and
    folded into what the device knows the queue's own timeline has reached: an internal timeline
    semaphore every Vulkan submit signals, or an internal shared event `rhi-metal` encodes
    before the caller's signals, and where that is behind, the caller's points that the submit
    and the later submits of its queue signal, compared with the values the device knows
    reached, which hold every point the caller has seen through `wait_timeline` or
    `timeline_value`; on Metal that comparison rests on an order of events Apple does not
    document, which verification re-checks. No backend refuses a call as pending once the caller
    has seen a point the submit signals. Rules out: a queue family or a queue index in the
    interface; a submit that waits for a point only a later submit to its own queue signals; a
    null whose submits are complete as soon as their waits are reached, under which a caller
    that frees before it waits passes every test; a completion handler or a command buffer's
    status as a device's record of completion, both of which trail the point the host has seen
    on the M1; a failed submit's point signalled from the host; a failed submit's points kept
    for that comparison, which a host signal of them makes count the queue's earlier pending
    submits complete; a wait for the queue to idle under its lock, which hangs on a submit
    waiting for the caller's host signal.
  - *States are the caller's.* A transition names the state and queue a resource is in and the
    ones it goes to, is recorded on an encoder and takes effect at the submit, in submission
    order. A transition from `Undefined` matches any state, takes the resource for its queue and
    discards an image's contents. A transition to the state a resource is in changes no state
    and, in a writing state, orders the uses before it with those after it; a resource a pass or
    a copy wrote is used by a later pass or copy only after a transition. Dispatches of one
    compute pass run in recording order, each seeing the buffer writes before it; draws of one
    render pass are not ordered through buffers. A transfer between two queues is recorded on
    both sides; a resource made for concurrent use has no owner. No device backend tracks a
    state: Vulkan derives its barriers from the two states, and Metal ignores them but for
    placed images, whose every use it fences. Rules out: state a device backend tracks, which
    has no order while encoders record on several threads; a transition implied by a pass; an
    order between two passes that write one resource implied by their order alone.
  - *A pass declares what it reaches.* Every render and compute pass names the heap slots its
    shaders may index and the buffers they may reach through an address, each buffer with the
    exact state it is in, on every backend whether it uses the declaration or not. A slot or an
    address handed to a shader through the facade goes through a typed push, which every backend
    checks against the declaration, and a declared slot that is empty is refused at a draw or
    dispatch on every backend. A pass resolves each declared slot's image as it begins, and the
    submit refuses one written since (`heap-layout`, every backend): on Metal the pass made the
    old image resident. `rhi-metal` also makes its placeholder image resident on every encoder
    of a pass that reaches the heap. Rules out: a declaration optional on Vulkan, which the
    Metal backend would then be the first to miss; a check of what a shader reaches through data
    alone, which no backend sees and the second residual covers; a slot write seen by a pass
    that began before it, under which the argument buffer names an image no encoder made
    resident.
  - *The local read is one call with no argument, and input i is colour attachment i.* A
    pipeline does not read input i and write colour target i. Rules out: a mapping table from
    inputs to attachments, which framebuffer fetch does not have; a barrier the caller
    parameterises.
  - *Memoryless is a request beside a transient usage.* The device says whether it honoured it,
    and an image made with the request is never stored and never loaded with `Load::Keep`,
    honoured or not, since Metal asserts on both: every backend refuses either. Rules out: a
    creation that fails where the device has no such memory; a store or a load the caller
    chooses by the outcome.
  - *Aliasing is a placement and one call.* Images are placed in a block at an offset, every
    block takes any image `image_placement` accepts, two alias when their byte ranges overlap,
    and `Encoder::alias` says an image begins. Images that alias are used on one queue. On Metal
    a placed image is untracked at every use, and `rhi-metal` fences every encoder that uses
    one, not the alias call alone. Rules out: a fence or a barrier object in the interface;
    aliases across queues, which Metal's fence does not order.
  - *An encoder is its own pool, submitted once between resets; recording cannot fail, and a
    submit takes all or nothing.* What a recorded command breaks is found at the submit, and a
    device backend that finds a breach while recording records nothing more into its driver's
    command buffer. A recording call between a submit and the reset records nothing and changes
    nothing the submit runs, and a second submit with no reset between is refused. A draw of an
    empty range, a dispatch of a zero count and an indirect draw of no records record nothing on
    every backend, since Metal API validation asserts on them. A refused submit leaves its
    encoders recorded, changes no state and signals nothing; a submit with no encoders waits and
    signals. A fence is a timeline point a submit signals. Rules out: a result from each
    recording call; a pool object; a binary fence or semaphore in the interface; a command
    buffer committed twice, which native Metal cannot do.
  - *Host memory is lent for a call.* `write_buffer` and `read_buffer` lend exactly the range
    asked for to a closure, by memory class, and flush and invalidate are always called. A
    destroy of a buffer under a host access, a submit that writes a buffer under one, and a host
    access to a buffer a pending submit writes are refused on every backend, so the bytes lent
    are never ones the device may be writing: whichever of the host call and the submit takes
    the record's lock first, the other is refused. Rules out: a mapped pointer or a slice that
    outlives the call, which null could not give without `unsafe`; a caller that skips the flush
    where memory is coherent; a check of a pending writer made when a host call begins alone,
    which a submit made during the call passes.
  - *Timelines keep a timeline semaphore's rules on every backend.* A submit's signal is greater
    than any value the timeline has reached, been given by a host signal or been promised, and
    than any value the same submit waits for on it, and a submit signals a timeline only where
    every pending signal of it is from its own queue or from a submit it waits for. A host
    signal is greater than the timeline's value and less than every value a pending submit will
    signal to it; it is refused where such a submit does not wait, on that timeline, for a value
    greater than the timeline's and no greater than the host's, and while another host signal of
    the timeline is in progress, and a submit that signals a timeline is refused while a host
    signal of it is in progress unless it waits for that signal's value. No value is 2^31 or
    more from the timeline's, from a marked host signal's, or from a value a pending submit
    waits for or signals on it. A promise is pending until the timeline's value reaches it, not
    until its submit completes. The timeline's value in these checks is the greatest the device
    knows it has reached: every value a check read from the driver before the lock, folded in by
    its hold; a host signal's, once its driver call has succeeded; and what `wait_timeline` and
    `timeline_value` saw. Every value a timeline is signalled to is known, a pending promise or
    a marked host signal's, so no check reads under the lock. The record keeps each timeline's
    waits and promises in one list, no longer than the submits with one pending, from which a
    failed submit's are dropped and never folded in. Rules out: a host signal checked against
    the values reached and promised alone, which lets it pass a pending promise; a wait the
    timeline has already met counted as holding its submit back; a promise retired with its
    submit, which on Metal completes before its signal lands; a timeline's value taken from a
    check's own read, alone or with the host's signals, which misses a host signal made, or a
    promise another call saw reached, after the read, and lets a later signal land below it; a
    failed submit's promises folded into the known value, which refuses a retry of its point;
    the least pending wait alone, which passes a new wait 2^31 below a greater one; a refusal of
    a host signal below a pending promise that waits for it, which is how the host releases a
    submit made before its wait is met.
  - *The present role is reached through the swapchain alone.* `Swapchain::present` is a submit
    and a present in one call, on the object one thread holds, and `Device::submit` refuses the
    present role. `acquire` takes no timeout and returns within the backend's bound. One image
    is acquired at a time. A present is made only once its submit is released: each of its waits
    reached, or promised by a released submit whose driver call has returned, and on a shared
    graphics queue every earlier submit there too; a submit's own promise, or one of a submit
    that depends on it, never meets its wait, so a walk that comes back to a submit it is still
    deciding leaves the point undecided. `present` holds for that within `acquire`'s bound and
    is then refused as pending, with nothing submitted. A present is pending until the driver no
    longer reads its image: on Vulkan until its present fence signals, and a Vulkan device made
    with a window requires `VK_KHR_swapchain_maintenance1` or `VK_EXT_swapchain_maintenance1`,
    with its feature and the instance's surface maintenance extension, since a queue's idle wait
    does not cover a present. `resize` waits, within `acquire`'s bound, for the swapchain's own
    presents, and the caller's wait before it is for its own points alone. A suboptimal surface
    is shown, never `Stale`. An extent with a zero dimension is refused, and at an empty surface
    `create_swapchain` makes a swapchain with no images and `resize` leaves the swapchain stale,
    both with no driver call. Under MoltenVK each fetch of the drawable made while none is held
    waits up to about one second for each image of the swapchain; after a timeout its submit
    fetches again at each use of the image, and its present twice more, so `present` returns
    within about three seconds for each image, or more; on other drivers its bound is the
    driver's, which each device backend's README names. The present thread draws the offscreen
    target into the swapchain image, sampling it through a heap slot; a copy is not offered,
    since Metal's does not convert between formats. The offscreen target is two images or more,
    and the frame takes one back only after the point the present thread signals. Rules out: a
    submit to the present queue from any other thread; a caller's acquire timeout; a blit to the
    swapchain image; a single offscreen image; a Vulkan swapchain with no present fence; a
    `resize` that leaves the present fence to the caller, which the facade gives no way to wait
    for; a suboptimal surface reported as `Stale`, which resizes every frame where the surface
    and the swapchain differ; a present behind a wait that no signal has been made or submitted
    for, which breaks VUID-vkQueuePresentKHR-pWaitSemaphores-03268 on Vulkan and, on a shared
    queue, holds the present behind another thread's host wait; a walk that counts a submit it
    reaches again as released, which passes a present behind a submit the host releases on the
    timeline it signals; a present that waits under its queue's lock, which on a shared queue
    holds back the submit that signals its point; a queue's returned submits recorded lazily in
    its next walk, under which the frame's last submit, the one a present usually waits for,
    never counts as submitted; `create_swapchain` refused at an empty surface, which a correct
    caller cannot avoid, since the window can be minimised after it reads the size.
  - *The surface is in the device's request.* A window is any type that lends
    `raw-window-handle` 0.6's two handles and is `Send + Sync`, held behind an `Arc`; a backend
    reads the handles once, in its constructor, on the calling thread, and drops the `Arc` in
    the surface's destroy, with the device, keeping no clone elsewhere. A device has one
    swapchain. Rules out: a backend that names `lactose-platform`; a raw handle kept in a
    request; a surface made after the device, which Vulkan needs when it chooses the present
    family.
  - *No backend defers a destroy.* A destroy under a pending submit is refused on every backend,
    and the caller waits for the timeline point that frees the resource. The submit checks every
    handle and then stamps each, in one hold of the record's lock, with its point; a resource
    keeps the last stamp of each queue whose submits name it, three at most, and a refused
    submit stamps nothing. A destroy makes the handle stale at once, on every thread; what it
    resolved to stays alive while a call or an encoder that resolved it before the destroy holds
    the count the backend took with the lookup, and the driver's object is released with the
    last. The device lives until the `Device` object, every encoder and the swapchain are
    dropped; those drops block until their submits complete and are made off the frame workers,
    and a drop while a panic unwinds leaks what is pending instead. A drop that finds nothing
    pending waits for no submit, no present and no thread of the caller's, so it may be made on
    the main thread. Rules out: a deletion queue inside a backend; a reference a caller holds
    that keeps a resource alive. A backend's own count of the calls and encoders that resolved a
    handle before its destroy is not one: it decides when the driver's object is released, never
    whether the destroy is accepted.
  - *The cooked shader format is the facade's.* `CookedShader::encode` writes it and `decode`
    reads no other version. It names the heap's form: a fixed array in one parameter block, in
    set 1, the images at binding 0 and the samplers at binding 1, each with its capacity, which
    a pipeline's creation compares with the device's. The cook checks the SPIR-V's capabilities
    against the list the crate's README names, each enabled by the required set: `Shader`,
    `PhysicalStorageBufferAddresses`, `Int64`, `ShaderNonUniform`,
    `SampledImageArrayNonUniformIndexing`, `InputAttachment`, `StorageImageReadWithoutFormat`.
    `DrawParameters`, `RuntimeDescriptorArray` and `Int64Atomics` are outside it: the cook
    refuses `SV_VertexID` and `SV_InstanceID`, which Slang lowers differently to SPIR-V and MSL,
    and a shader reads `SV_VulkanVertexID` and `SV_VulkanInstanceID`, whose ids are the same on
    every backend; a shader with 64-bit atomics waits for milestone 3, which selects it by
    `buffer_atomics_64` and gives the cooked format a field that names the capability. A backend
    that takes SPIR-V scans a module's `OpCapability` and `OpExtension` instructions at a
    pipeline's creation, against the list and `SPV_KHR_physical_storage_buffer`, and refuses one
    the device did not enable; a Metal target declares none, and Metal's compiler refuses what
    the GPU cannot run. Null makes pipelines from `SpirV` and runs none of it. Rules out: a
    format for each backend; reflection at load; a runtime descriptor array; a vertex id that
    differs by backend; a module handed to a driver that did not enable what it declares.
  - *The pipeline cache is sealed by the facade and stored by the caller.* A magic number, a
    version, the backend's identity, the length and a checksum; bytes that fail it start the
    cache empty and never fail the constructor. Rules out: a backend that opens the caller's
    file; a driver's own header check as the only guard, which both spikes saw crash.
  - *A backend sends no message of its own.* The sink carries warnings and errors from a
    validator or the driver, a clean run sends none, and what a validator writes to standard
    error alone is read by the command that runs the tests. A sink runs inside the backend's
    driver calls, perhaps under a queue's lock or the heap's, and makes no call to the device.
    Rules out: an information level, under which "no message" could not be a test; a sink that
    calls the device.
  - *The suite is a table of cases by name.* Each is a contract case, which null passes too, or
    an output case, which only a device can; a case that provokes a rule names it; and a third
    mark says whether a device backend runs a refusal case, which it does for the 61 of the
    rules every backend checks, named in the crate's tests. Five race cases start two calls at
    once on two threads and catch a check split from its update when something falls between
    them; a device backend's records are a type of its own that makes no driver call, and its
    tests run the same interleavings under Miri with many seeds and under stress, with fixed
    interleavings among them for the windows a driver read leaves before the lock and a host
    signal leaves between its holds, each asserting after every hold that the known value is at
    most the driver's. The harness is in `lactose-rhi-api` behind a dev-only feature (plan
    decision 5.12). Rules out: a device run of a case whose breach there is a wrong image, which
    proves nothing; a stored reference image; a count of device-run cases in place of their
    names.
  - *Conflict 1, section 12.1's "residency calls where the backend needs them": the facade has
    none.* The pass's declaration is what `rhi-metal` makes its `useResource` calls from (the
    Metal result's item 2 and point 5). Rules out: a call a Vulkan or a null backend would
    accept and ignore.
  - *Conflict 2, section 12.1 and D45's "explicitly rather than relying on automatic hazard
    tracking": a declared resource is tracked, and placed images alone are explicit.* A resource
    a pass declares is made resident on that pass's encoder, which brings it under Metal's
    tracking; that is why a declared buffer's state is exact. Aliased transients are untracked,
    and `rhi-metal` fences every use of them, waiting on the block's fence before and updating
    it after every encoder that uses one (item 4). The facade exposes no choice of tracking.
    Rules out: an untracked `rhi-metal` with fences of its own for everything, which no spike
    showed; a fence at the alias call alone, under which a transient written in one pass and
    read in the next is unordered.
  - *Conflict 3, D43's indirect command buffers: not in `rhi-api`.* An indexed indirect draw is
    the draw path on every backend, one record a call where multi-draw is not reported. Whether
    `rhi-metal` may later add a GPU-encoded form as an amendment is the freeze decision's. Rules
    out: a command object one backend alone can fill.
- Driven by: architecture section 12.1; the milestone 2 plan's `rhi-api` row and decisions 5.6,
  5.8 and 5.10 to 5.13; `docs/results/spike-rhi-apple-m1-2026-11-15.md`, "What `rhi-api` must
  expose"; `docs/results/spike-metal-apple-m1-2026-11-17.md`, "The RHI spike's fourteen points",
  "What `rhi-api` must expose, and must not" and "Against the architecture"; the facade's
  reviews, its GPU reviews and its concurrency reviews; `lactose-platform`'s GPU review; D43,
  D45, D64, D150 and D153.
- Replaced: section 12.1's "residency calls where the backend needs them" and "Metal backends
  handle aliased transients and argument-buffer residency explicitly rather than relying on
  automatic hazard tracking", which this merge amends, with the plan's section 8 row that quoted
  them; section 3's list of the locks it permits, which this merge extends; D45's premise for
  argument-buffer resources, D45 standing for aliased transients; D43's "indirect command
  buffers" as something `rhi-api` would hold; the RHI result's point 1 where it puts runtime
  descriptor arrays in the required set; the plan's decision 5.17 and `graph-impl` row where a
  readback's hazard is shown by a wrong readback, which every backend now refuses.
- Addendum (lane `rhi-null`, 2026-11-18; review rounds 1 to 4): amended at `rhi-null`'s fix rounds 1
  to 4, from the reviews of `rhi-null` and the package `graph`'s round named for it. The rules the
  contract gains or tightens:
  - `pending`, every backend: `write_buffer` of a buffer a pending submit writes, and
    `read_buffer` and `invalidate_buffer` of one a pending submit writes or changes the state
    of, are refused. A transition into `HostRead` is the barrier that makes the device's
    writes visible to the host, and an invalidate made before it lands would be taken for the
    one after. A barrier touches no bytes, so a submit that only transitions a buffer holds no
    host write back. A device keeps, for each buffer and queue, the last submit that writes it
    and the last that writes it or changes its state.
  - `no-qfot` binds a use, not only a change: a submit that uses a resource while a pending
    submit of another queue wrote it or changed its state or owner waits for a point that
    submit, or a later one of its queue, signals, directly or through the submits it waits
    for. A write with no transition, a transition with no write, and an alias call each
    count as a change. It binds `Concurrent` resources, an `Exclusive` resource moved to
    another queue by a transfer, and an `Exclusive` one moved by a transition from
    `Undefined`, in every submit that uses the resource. An acquire is such a use: its own
    submit waits for the release, directly or through the submits it waits for. An acquire,
    a take from `Undefined` or a wait in an earlier submit of its queue orders no later
    submit. Null alone refuses it.
  - A transition from `Undefined` ends a release no acquire met and takes the resource with no
    transfer: its contents are undefined, a buffer's as an image's, and an acquire of that
    release is refused (`no-qfot`, null).
  - rhi-api's "States" gives Vulkan's transition from `Undefined` a source scope of every
    stage and every write access (`ALL_COMMANDS`, `MEMORY_WRITE`), where it said only that the
    scope covers every earlier use on the queue. A re-take from `Undefined` may follow a write
    on its own queue: the attachment store of a frame no present read, or of a torn frame
    whose submit wrote the target before it failed, which this scope covers and an execution
    dependency alone does not (`reviewer-gpu` on `frame-design`, G2: under syncval on one
    queue, source access 0 gave one write-after-write error for each dropped frame, and
    `MEMORY_WRITE` none). Null tracks states, not availability, so no null case is owed; the
    evidence is the output case `retake_after_a_store_on_one_queue_is_clean`, whose body
    arrives with `rhi-vulkan`: a pass stores a colour attachment, a later submit on the same
    queue takes the image from `Undefined` and clears it, the readback equals the clear
    colour exactly, and the run raises no validation message.
  - `state`, every backend: a pass that declares one buffer in two states is refused, not
    merged.
  - `usage`, every backend: a transition of an image into a state its usage does not allow,
    and a graphics pipeline of more colour targets than `colour_attachments`
    (VUID-VkPipelineRenderingCreateInfo-colorAttachmentCount-09533).
  - `bounds`, every backend: a buffer-image copy whose buffer offset is not a multiple of the
    texel (VUID-vkCmdCopyBufferToImage-dstImage-07975 and -07978, and their image-to-buffer
    counterparts), and two regions of one copy call that write one byte of the destination
    buffer or one texel of the destination image (VUID-vkCmdCopyBuffer-pRegions-12482,
    VUID-vkCmdCopyBufferToImage-pRegions-12483, VUID-vkCmdCopyImageToBuffer-pRegions-12485,
    and their `VkCopy*Info2` forms), checked from the regions and the format.
  rhi-api's "Buffers and host access" says that `MemoryClass::Device` is filled by a copy or
  by a pass that declares it `ShaderWrite`, as `renderer`'s facade asked (D161, ask (b)); the
  contract case `device_buffer_written_by_a_pass_is_read_after_it` holds that null accepts
  such a pass and a later `ShaderRead` and copy of the buffer.
  The signatures changed: `CookedShader::encode` and `seal_cache` return `Result<Vec<u8>>` and
  no longer panic; `encode` refuses, naming the broken precondition, every shader `decode`
  would refuse, and `seal_cache` refuses, `InvalidData`, an identity of 4 GiB or more, which its
  four-byte length cannot hold. Nothing outside `lactose-rhi-api` and `lactose-rhi-null` calls
  either. The conformance `Harness` gains `device_with_cache`, which starts a device from cache
  bytes, so the cache cases check `pipeline_stats().cache` for bytes loaded, rejected and
  absent. A case that needs a loss returns `Skipped` where the harness cannot lose a device, as
  `Harness::lose` says, and `drop_that_is_not_the_last_returns_at_once` holds on every backend
  that a drop that is not the device's last returns while a submit is held. The suite has 168
  cases, 142 of them contract cases, and a device backend runs 64 of its refusal cases.
- Addendum (lane `shader-format`, 2026-11-18): the cooked shader format's version 2
  (`COOKED_SHADER_VERSION` 2) carries three facts a backend needs and version 1 did not: the
  renderer review's S2 (Metal takes a compute stage's workgroup from the host), and
  `reviewer-gpu`'s G11 (Metal and Vulkan need each constant's type) and G3 (a vertex and
  fragment pair that does not match reaches VUID-RuntimeSpirv-OpEntryPoint-08743 through a
  safe call). `crates/rhi-api/README.md`, "Pipelines and the cooked shader format", states
  each; the cook reflects each from the SPIR-V (`tools/cook/README.md`, "The checks").
  - *Each constant's type.* `ConstantSlot { id: u32, ty: ConstantType }`, in place of
    `bytes`, with `ConstantType` one of `Bool`, `Int`, `Uint` and `Float`. A `Constant` is
    `{ id: u32, value: ConstantValue }`, in place of raw bytes, with `ConstantValue` one of
    `Bool(bool)`, `Int(i32)`, `Uint(u32)` and `Float(f32)`: a value of another type than its
    slot's (`ConstantValue::ty`), an id the shader does not declare and an id given twice are
    `InvalidData` at pipeline creation, so a `uint` constant given an `f32` fails there, not
    in the shader. A `ConstantValue` is equal to and hashes as another of the same type and
    the same bits, so `Constant` keeps `Eq` and `Hash`, and the pipeline descs keep `Eq`.
    The bytes are the backend's:
    Metal takes each value as the `MTLDataType` of its type, a `Bool` as a one-byte `.bool`;
    the Vulkan backend writes each map entry in four bytes, a `Bool` widened to a `VkBool32`
    of 0 or 1 (VUID-VkSpecializationMapEntry-constantID-00776). The cook refuses any other
    type, by name: a 64-bit integer by its type, and a `half`, a 16-bit integer or a `double`
    by the capability it declares (`Float16`, `Int16`, `Float64`). It holds the MSL's
    `constant <type>` of each `[[function_constant(i)]]` to the SPIR-V's type. Rules out raw
    bytes, which let a value of another type through as one of the right length.
  - *The workgroup.* `CookedShader::workgroup: Option<[u32; 3]>`, `Some` in the compute stage
    alone: the SPIR-V's `OpExecutionMode LocalSize`, which Metal takes at dispatch as
    `threadsPerThreadgroup` and the MSL does not state, so the cook holds it to Slang's
    reflection's `threadGroupSize`. `LocalSizeId` is refused, since a Vulkan device takes it
    under `maintenance4` alone (VUID-RuntimeSpirv-LocalSizeId-06434), and so is an id
    decorated `BuiltIn WorkgroupSize`, which would set the workgroup in place of `LocalSize`.
    The bound is fixed and portable, not a capability: each dimension 1 to
    `WORKGROUP_SIZE_MAX`, (128, 128, 64), and their product at most
    `WORKGROUP_INVOCATIONS_MAX`, 128, Vulkan's least limits (VUID-RuntimeSpirv-x-06429,
    -y-06430, -z-06431, -x-06432). Apple's feature set tables give 1024 threads per
    threadgroup on Apple4 to Apple11 (the M1 is Apple7) and 512 on Apple2 and Apple3, so the
    bound is within every family's; a pipeline's own limit is its
    `maxTotalThreadsPerThreadgroup`, which the Metal backend checks. A capability would let a
    shader cook that a conformant device cannot run, for no milestone 2 shader: the scatter's
    is (64, 1, 1). Rules out a workgroup the host passes with each dispatch.
  - *The varyings.* `CookedShader::varyings: Vec<Varying>`, `Varying { location: u32,
    component: ComponentType, count: u32 }`, `ComponentType` one of `Float`, `Int` and
    `Uint`, all 32-bit: the vertex stage's outputs and the fragment stage's inputs, the
    built-ins aside, ascending by location, each below `VARYING_LOCATIONS`, 16, with a count of
    1 to 4, and none in a compute stage. A fragment stage's are those its code reads, which
    is the SPIR-V's interface; Metal ignores a `[[stage_in]]` field the code never reads. The
    cook refuses a `Component` decoration, which would place two varyings in one location.
  - *The components.* Vulkan's least `maxVertexOutputComponents` and
    `maxFragmentInputComponents`, 64, count an interface's built-ins as well as its varyings
    (VUID-RuntimeSpirv-Location-06272): `reviewer-gpu`'s round-1 G1 had the validation layer
    refuse sixteen `float4` beside `Position`, 68 components. The format does not carry the
    built-ins, so the cook counts each stage's interface, four components for each location
    up to the highest varying's and each built-in's own (`Position` and `FragCoord` four,
    `FrontFacing` one), and refuses a stage above 64, naming the count; the review's probes
    are its tests, 68 and 65 refused and 64 cooked. `VARYING_LOCATIONS` stays 16, the most
    that 64 components allow with no built-in: a lower bound would refuse stages every device
    runs, such as one with a varying at location 15 and no built-in, and the count already
    refuses those some device cannot run. Rules out a count in the format, which would have
    to carry the built-ins.
  - *Interpolation.* The cook refuses `centroid` and `sample` interpolation (the `Centroid`
    decoration, and the `SampleRateShading` capability `sample` declares) until an
    attachment can be multisampled: Slang writes `centroid` as Metal's
    `[[center_perspective]]`, so under multisampling the targets would sample at different
    points. Comparing each varying's interpolation across the two targets comes with the
    first multisampled attachment. Interpolation is not part of the varyings' match.
  - *One copy of each rule.* `CookedShader::check(&self) -> Result<()>` holds every rule of
    the format's fields, and `encode` and `decode` apply it; `check_varyings(vertex:
    &CookedShader, fragment: &CookedShader) -> Result<()>` holds the varyings rule. A device
    backend calls both before its driver sees a stage, and `lactose-rhi-null` calls them in
    place of copies of its own. For a `uint` read as an `int`, `check_varyings` is the only
    guard: Vulkan's validation layer does not report one and Metal makes the pipeline.
  - *The format's rule.* `check` refuses (`InvalidData`) a compute stage without a
    workgroup, a workgroup outside the compute stage, a dimension of zero or a size past the
    bound, varyings in the compute stage, and varyings out of ascending order, at a location
    of 16 or more, or of a count outside 1 to 4; `decode` refuses a tag or a type code
    outside the format's.
  - *The varyings rule*, `check_varyings`, at `create_graphics_pipeline`: each varying the
    fragment stage reads is one the vertex stage writes, at the same location, of the same
    component type and the same count, or the pipeline is `InvalidData`, naming the location
    and what is written there. A varying written and not read is allowed. It is the
    intersection of Vulkan's "Interface Matching" (VUID-RuntimeSpirv-OpEntryPoint-08743 and
    -07754, a wider output allowed under `maintenance4`) and Metal's, which refuses a wider
    output, another component type and a location not written, and accepts a `uint` read as
    an `int` (on the M1, macOS 27.2.1).
  The suite has 174 cases, 146 of them contract cases. `constant_of_another_length_is_refused`
  is renamed `constant_the_shader_does_not_declare_is_refused`, since a length no longer
  exists. `cooked_shader_forged_under_a_valid_checksum_is_refused` writes each breach into a
  valid encoding under a new checksum, as a writer that skipped `check` would, and `decode`
  refuses each. It, `constant_of_another_type_is_refused`,
  `workgroup_outside_its_stage_or_bounds_is_refused` and
  `varying_the_vertex_stage_does_not_write_is_refused` are the new contract cases, each run
  by a device too, naming no rule. `dispatch_runs_workgroups_of_the_shaders_size` and
  `specialised_constant_of_each_type_is_read_back` are the new output cases, their bodies
  `vulkan`'s: the first shows a dispatch uses the cooked workgroup, the second reads back a
  value of each type, the proof of the `VkBool32` widening and of each `MTLDataType`. A
  device backend still runs 64 refusal cases. `lactose-rhi-null` refuses each breach, each
  check with a build without it that fails a test. `cargo xtask gpu` still takes each
  constant's `MTLDataType` from the MSL: it is given the code `ricotta --code` writes, which
  `--cooked` carries between runners, not the pack, and the cook holds the MSL's types to
  the format's.
- Addendum (lane `vulkan`, fix rounds 1, 1b and 2, 2026-11-23): amended at `vulkan`'s review.
  - *Graphics on the `Compute` role is refused on every layout* (`Rule::Encoding`, "Every
    backend"): a render pass and a copy of a depth or stencil image recorded on a `Compute`
    encoder, where compute shares the graphics queue (`Shared`) included; a graphics
    pipeline's bind and a draw need a render pass, so the scope rule refuses them there. A
    caller writes the same calls on every layout, so null and CI, where no compute-only
    family exists, refuse what a desktop device's compute-only family cannot run. The
    contract case is `graphics_on_a_compute_encoder_is_refused`, run by every backend, whose
    render pass and copies fail it where the role's check is removed; the roles row says Vulkan's compute queue is a family that computes and does not
    draw where one exists, else another family that computes, else a second queue of the
    graphics family. A backend may still choose a family that does not draw for compute.
  - *A flush and an invalidate are checked as a write and a read are* ("Every backend"):
    `flush_buffer` of a buffer that is not `Upload` and `invalidate_buffer` of one that is not
    `Readback` are refused `Rule::Usage`, and either over a range a write or a read in
    progress holds is refused `Rule::HostOverlap`. Neither is itself a host access in
    progress: each is checked under the records' lock and holds no range for its driver
    call, so nothing is refused for one running, on null and on a device alike. The cases are
    `host_access_outside_the_memory_class_is_refused` and `overlapping_host_access_is_refused`,
    extended.
  - *A stage's code must declare its entry point.* A backend refuses (`InvalidData`) a stage
    whose module declares no entry point of the stage's name and execution model.
    `CookedShader::check` stays of the format's fields alone, since code is per target.
  - *The race cases lead one round each way* (`Lead`, `Orders` in the suite's kit): each case
    whose two outcomes depend on which call wins forces each order once, then runs free rounds
    and prints the orders they reached, the second call's thread spawned first in every other
    free round. The led rounds check both outcomes on every run; the free rounds of
    `submit_racing_a_host_access_refuses_one` may stay with the write first on KosmicKrisp
    for a whole run, whichever thread starts first: in five runs of its 24 free rounds, the
    submit came first in 17 of 120 on KosmicKrisp, in none in two of the runs, and in 18 of
    120 on MoltenVK, in every run.
  - *Output cases.* `dispatch_runs_workgroups_of_the_shaders_size` dispatches (3, 2, 2) groups
    over bounds of (24, 8, 4), so a larger size in y or z than the module's shows;
    `sampler_filters_as_described` samples eight texels 32 apart at each pixel's centre over
    the target's side (`SV_Position` in the shader, exact, not an interpolated varying), so
    every linear weight is a multiple of 1/16, which the least `subTexelPrecisionBits` Vulkan
    allows, 4 bits, holds, and holds each sample within 1.5;
    the triangle cases leave out half a pixel at each edge, as
    their doc says, not a whole one.
  The suite has 175 cases, 147 of them contract cases.
- Addendum (lane `rhi-repeat`, 2026-11-23): one transition call names each subresource once.
  The cause is finding G1 of the render graph's first review: the graph made one
  `transition_images` call of a closing change and a hand-off release of one image, and one
  `transition_buffers` call of a take and a release of one buffer. Null applied a call's
  elements in order and accepted them, while `rhi-vulkan` sends a call as one
  `vkCmdPipelineBarrier2`, whose elements the specification leaves unordered: "Each member of
  pMemoryBarriers, pBufferMemoryBarriers, and pImageMemoryBarriers defines a separate memory
  dependency" (`VkDependencyInfo`), and each dependency's first scope holds the operations
  "that occurred earlier in submission order" than the command ("Pipeline Barriers").
  - *The rule* (`lactose-rhi-api`'s "States", `Rule::State` and the two calls' docs): one
    call's elements take effect together, not in order, and each element's `from` is the
    state before the call. A call names an image's subresource in at most one element and a
    buffer in at most one. A call that names one twice, by two ranges of one image that share
    a subresource or by one buffer, is refused `Rule::State` on every backend, a transition
    from or to `Undefined` and one whose `from` is on another role counted as any other.
    Ranges of one image that share no subresource are not a repeat, so a mip chain's
    per-level transitions stay one call. A change of two steps is two calls, which their
    stages order. No `Rule` variant is added; the rules table lists the clause under "Every
    backend".
  - *The check, on both backends.* rhi-null and `rhi-vulkan` refuse a repeat at the call,
    before they record any of it, as their bounds and usage refusals there do, and so refuse
    the encoder's submit. Each compares every element with every earlier one: images by
    handle and by `ImageRange::overlaps`, buffers by handle. `ImageRange::overlaps` is the one
    public item the lane adds, a `const` method in `lactose-rhi-api`: whether two ranges share
    a mip and a layer, computed in `u64` so no end wraps, and false for a range of no mips or
    no layers. It is a method on the range, not a function of the `conformance` module,
    because a backend's own code needs it and that module is behind a feature the backends'
    libraries do not enable. `rhi-vulkan` checks before it skips an element to `Undefined`,
    which it records nothing for, so it refuses what null refuses. One caller on main named a
    resource twice: the suite's
    `acquire_in_a_later_submit_than_the_wait_for_its_release_is_refused` took an image from
    `Undefined` and released it in one call, and a buffer likewise. Each is now two calls.
  - *Why a device backend checks it.* `Rule`'s doc has a device backend check a breach that
    is undefined behaviour on the host, a GPU fault or a driver abort, and leave a wrong image
    to null. A repeat breaks the same valid usage as a wrong `from`: an unordered layout change
    breaks `VUID-VkImageMemoryBarrier2-oldLayout-01197`, and a release unordered with a change
    or a take breaks the acquire's rule ("Applications must not execute an acquire operation
    on any resource where it has been modified in any way other than a matching release
    operation"). That a repeat gives only a wrong image is not established:
    - The specification leaves a breach of valid usage undefined, "and may include program
      termination" ("Valid Usage"), and it "may also result in device loss" ("Lost Device").
      Its sentence that incorrect usage "does not affect the integrity of the operating
      system, the Vulkan implementation, or other applications" protects those, not this
      application's device, and is no ground.
    - The drivers whose source is public would give a wrong image. RADV's `radv_barrier` takes
      the union of every element's source scope, makes each image element's transition in
      array order, then the union of the destinations, so a repeat there is the chain in
      order. ANV walks the image elements in array order too, and says of invalid auxiliary
      data of a single-sampled image that it "doesn't hang as far as we can tell but rendering
      corruption can occur".
    - NVIDIA's drivers and AMD's Windows driver publish nothing.
    - No device has run a repeat that it could see: MoltenVK encodes no GPU work for a
      layout change, and KosmicKrisp has one queue.

    The check keeps no state and costs one comparison of each pair of a call's elements, so
    `rhi-vulkan` makes it rather than leave the repeat to residual 1 on source reading alone.
  - *What the validators hear* (layer 1.4.363, on MoltenVK and on KosmicKrisp alike, from the
    GPU review's probes). Core validation reads a call's elements in order, and hears an
    element whose `oldLayout` an earlier element changed: the same change twice is
    `VUID-VkImageMemoryBarrier2-oldLayout-01197`. Synchronisation validation reads them
    together, and hears a later element whose source scope does not hold an earlier write: an
    image's layout change racing a copy's write (`SYNC-HAZARD-WRITE-AFTER-WRITE`, on the second
    element), or, for a buffer's change and then another, the next copy reading it
    (`SYNC-HAZARD-READ-AFTER-WRITE`, at that copy). Neither hears a take from `Undefined` and
    then a change, and, on MoltenVK, neither hears a change or a take and then a release;
    KosmicKrisp shares one queue and makes no release. Nothing relies on a layer hearing a
    repeat, and no device test sends one: both backends refuse it before it is recorded.
  - *The cases* (`states.rs`). Three refuse `state` on every backend:
    - `transition_naming_a_subresource_twice_is_refused`: six chains of one subresource. They
      are a change and then another; a change and then a release; a take and then a release;
      a change to the state the subresource is in, then a change; a change to `Undefined`,
      then a take; and a change and then one to `Undefined`, which a device records nothing
      for. Where compute shares the graphics queue a seventh chain starts on the compute
      role, as an acquire does where compute has a queue of its own (G1's form B, an acquire
      and then a release). Then a change and another with another image's element between.
    - `transition_of_overlapping_ranges_is_refused`: a whole image with its last subresource,
      one mip of both layers with one layer of every mip, and the first two mips with the
      last two.
    - `transition_naming_a_buffer_twice_is_refused`: a take and then a change; a take and then
      a release; where compute shares the graphics queue, a take on the compute role and then
      a change; and a take and a change with another buffer's element between.

    `transitions_of_disjoint_mips_in_one_call_pass` runs everywhere. It makes one call with an
    element for each mip and one of a second image; one with an element for each of the first
    two mips and each layer of the last; one back, the second mip's element before the
    first's and the second layer's before the first's; one of two buffers; then a transition
    of the whole image, accepted only where every element took effect.

    Each check is shown to matter, by mutants of `ImageRange::overlaps` and of each backend's
    loop, run against rhi-null's tests and against the four cases on MoltenVK and KosmicKrisp:
    - removing the image check fails the first two cases, and removing the buffer check the
      third;
    - comparing each element with the one before only fails the first case for an image and
      the third for a buffer;
    - leaving out an element to `Undefined`, or one from it, fails the first case, and so
      does `rhi-vulkan` checking after it skips an element to `Undefined`;
    - leaving out an element whose `from` is on another role (an acquire) fails the first case
      for an image and the third for a buffer, where compute shares the graphics queue: under
      null's set and on KosmicKrisp, not on MoltenVK, whose compute has a queue of its own;
    - comparing only elements that stay on one queue fails the first case for an image and
      the third for a buffer;
    - comparing ranges for equality, or for one holding the other on each axis, fails the
      second case;
    - either comparison of `overlaps` made `<=`, one axis alone, and dropping the handle
      comparison fail `transitions_of_disjoint_mips_in_one_call_pass`.

    Dropping `overlaps`' test of an empty range changes no backend, whose bounds check refuses
    an empty range first; it, and ends computed in `u32`, fail `lactose-rhi-api`'s test of
    `overlaps`.

    The render graph's repeats are the other half of G1, `graph-impl`'s to split.
  - *A wait credits only the signal it waits for* (finding G9 of the render graph's second
    review, after its G5). The timeline rule read "a submit it waits for" as a wait for any
    point that submit signals, and null and `rhi-vulkan` credited all of that submit's
    signals. So a compute submit signalling `c = 1` and `f = 1`, then a graphics submit
    waiting for `c = 1` and signalling `f = 2`, were both accepted. On Vulkan that pair is
    undefined behaviour (`VUID-VkSubmitInfo2-semaphore-03882`): "Semaphore signal operations
    defined by a single VkSubmitInfo or VkSubmitInfo2 or VkBindSparseInfo structure are
    unordered with respect to other semaphore signal operations defined within the same
    structure" ("Implicit Synchronization Guarantees").
    - *The rule* (`lactose-rhi-api`'s "Timelines", the rules table, `Rule::Timeline`,
      `Device::submit`, `TimelinePoint` and `Submit::signals`): a submit signals a timeline
      only where every pending signal of it is from the submit's own queue, from a submit
      whose signal of that timeline it waits for, or from a submit earlier on its queue than
      one whose signal, of any timeline, it waits for. Waits count in turn, and so does a
      signal the host has seen reached.
    - The credit to earlier submits holds by signal operation order, in the note of
      "Implicit Synchronization Guarantees": "all semaphore signal operations contained in
      any given batch are guaranteed to happen-after all semaphore signal operations
      contained in any previous batches"; "no ordering guarantee is provided between the
      semaphore signal operations defined within a single batch".
    - *Both backends' check.* A wait for a point of a submit still orders that submit's
      commands and everything earlier on its queue, as before. The latest submit of a queue
      that a submit is ordered after is credited for a timeline only where a wait, of the
      submit or of one it is ordered after, names that timeline at or above the pending
      signal. Null and `rhi-vulkan` hold the same rule, each with a records test of the same
      name, `a_wait_orders_only_the_signal_it_waits_for`, over the same shapes.
      `rhi-vulkan`'s also refuses a signal beside a submit that the host has seen complete by
      one of its signals but not by the other.
    - *The cases* (`timelines.rs`), each skipped where compute shares the graphics queue:
      - `signal_after_a_wait_for_another_signal_of_its_submit_is_refused` is the pair, refused
        `timeline` everywhere and accepted once `f = 1` is reached; then, with `f = 1` from
        the host, the compute submit signalling `c = 1` and `f = 2` and the graphics submit
        waiting for `c = 1` and `f = 1` and signalling `f = 3`, refused, since a wait below
        the pending signal orders it no more than none;
      - `wait_for_a_signal_orders_its_submit_before_a_signal_of_that_timeline` is the
        graphics submit waiting for `f = 1`, accepted;
      - `wait_for_a_signal_orders_the_earlier_submits_of_its_queue` is `f = 1` and `c = 1`
        as two compute submits in that order and the graphics submit waiting for `c = 1`,
        accepted.

      Crediting the whole waited submit again fails the first case and both records tests.
      Dropping the credit of earlier submits fails the third case and both records tests.
      Crediting a wait below the pending signal, or any wait of its timeline, fails the first
      case and both records tests (the second review's D1).
    - *The callers.* No caller on main at 28010ec submits two signals, so none relied on the
      wider credit. The callers read were rhi-api's suite and tests, rhi-null's and
      `rhi-vulkan`'s tests and canary, the renderer, the render graph and `lactose-app`'s
      tests. `graph-impl` at 99659d5 makes the one two-signal submit, a frame's last, and
      waits for the frame point itself.
  - *Null keeps a promise pending until the caller has seen it* (the GPU review's second
    round, G6, on main before this lane). Null took promises from the submits it had not
    run, so a compute submit with no gate signalling `f = 1`, then a graphics submit
    signalling `f = 2` with no wait, were accepted whenever null ran the first at once; on a
    device either may land first (03882). It takes them now from the submits the caller has
    not seen, as its lifetimes do, in a submit's check and a host signal's.
    `timeline_signalled_from_two_queues_before_the_first_is_seen_is_refused` holds it, null
    alone since a device refuses the pair only while the compute submit is in flight, and
    `rhi-vulkan`'s device test `signal_beside_another_queues_promise_in_flight_is_refused`
    holds a lagging compute submit in flight and is refused. Either check given back its old
    set of submits fails the case. Null stays more lenient than a device in two places, both
    since it keeps no value the caller has seen of a timeline: once the caller has seen one
    point of a submit, null counts its other promises reached, since they land together
    there; and it takes the 2^31 limit from the value it has run a timeline to, so a signal
    2^31 above a point null has run but the caller has not seen is accepted, where a device
    with that point in flight refuses it (the third round, G14; null's test
    `a_signal_2_31_above_a_value_the_caller_has_not_seen_is_accepted` states the shape).
    "Queues by role" now says no backend refuses a call "as a pending submit" once the caller
    has seen a point the submit signals.
  - *A failed submit keeps its promises* (the GPU review's second round, G5, on main before
    this lane; a safe call driven into 03882, which the RHI safety ruling's item 11 closes
    while `lactose-rhi-api` is unstable). `rhi-vulkan` dropped a failed driver submit's
    waits and signals in the hold after its call, and the README invited the caller to
    signal the points from the host. A submit of another queue already credited through
    either then lost its order: W on compute behind a gate signals `g = 1`; X on compute
    signals `c = 1`; N on graphics, between X's two holds, waits for `c = 1` and signals
    `g = 2`; X fails, the host signals `c = 1`, N runs, and W's `g = 1` lands on a semaphore
    at 2. A failed submit now stays in the records, marked: its promises stay pending and
    nothing orders them, so every signal of their timelines from a submit is refused, and
    every host signal of them not below a promise, or below one but meeting none of the
    failed submit's waits, until its stamp and its waits are known reached; its waits order
    nothing more; then it leaves, its promises not folded in. A host signal below the
    promise that meets one of its waits is accepted, as for a live promise, since a failed
    submit that waits for its own timeline is released by nothing else. The batch with no
    work already brings the queue's own value to the stamp after the queue's earlier
    submits. The caller lets the promises go by seeing, through `wait_timeline` or
    `timeline_value`, each of the failed submit's waits and a point of a later submit to its
    queue; `signal_timeline` reads only its own timeline, so a host signal alone never
    learns them, and a call that reads every queue (`submit`, `heap_write`, `host_access`,
    `create_sampler`, a destroy) learns the stamp once the batch with no work has run.
    While the failed submit is kept, `destroy_timeline` refuses (`pending`) a timeline it
    signals, and one it waits for until its stamp is known reached; and `settle` completes
    nothing through a failed submit's promise, which counts as reached once its timeline is
    gone. No device test can make a driver call fail; records tests on the README's
    interleaving model hold the order, through the failed submit's promise and through its
    wait, and the third round's edges: the caller's recipe, a promise of a removed timeline,
    the cover and the credit at the top each taking no failed wait, and a failed submit
    waiting for its own timeline released by the host. Dropping the points at once, letting
    a failed submit leave before its waits are reached or before its stamp is, ordering
    through its promise, ordering through its waits in the cover or at the top alone,
    refusing a host signal below its promise, letting its own queue signal past it, counting
    its promise of a removed timeline as completing its queue, and keeping it for ever each
    fail at least one of them.
  The suite has 183 cases, 155 of them contract cases. The device refusal list in
  `lactose-rhi-api`'s README has 69 cases, the three repeat cases among them; it read 64
  where it held 65 before this lane.
- Addendum (lane `swapchain`, 2026-11-24): the display-time report D162 asks of the
  swapchain, and a presenting device's own present path.
  - *Present ids and display times* (`lactose-rhi-api`'s "The display-time report"):
    `PresentId(pub u64)` and `DisplayTime { present: PresentId, shown: Instant }`, plain
    data, and two methods of `Swapchain`: `last_present(&self) -> Option<PresentId>` and
    `display_times(&mut self, into: &mut Vec<DisplayTime>) -> bool`. Each present the
    swapchain takes, `Presented::Shown` or `Stale`, has the next id from one; a `resize`
    does not restart it, and a refused present or one that returns `DeviceLost` takes none.
    `display_times` appends to the caller's buffer the reports that arrived since its last
    call, oldest first, each id once at most and in increasing order, and allocates nothing
    once that buffer has room, so the present thread keeps one buffer across frames; it never
    waits and reaches no queue, and is called on the thread that presents between that
    thread's other calls of the swapchain, since every Vulkan source's read is externally
    synchronised with the acquire and the present. It returns `false`, appending nothing,
    where the device has no source, an answer fixed at the swapchain's creation, so a caller
    tells "nothing shown yet" from "never says". The first form, `display_times(&mut self)
    -> Option<Vec<DisplayTime>>`, allocated on the present thread at every call that had
    reports; `frame-impl`, its first consumer, had not been written. A present the display
    never took is left out or reported, and each backend's README says which; a caller takes
    a present as displayed once its id or a later one is reported. The contract case is
    `present_ids_count_up_and_display_times_follow_them`. The suite has 186 cases,
    158 of them contract cases.
  - *The present thread's hold* (`lactose-rhi-api`'s "The present thread"): the present
    thread names a finished target in a command for the span of one present call, and
    between its calls its heap slot may keep the last target's image until a call names
    another or `close`; the frame takes the image back by the point that call reports. On
    null, `frame_submits_complete_while_a_present_holds_its_queue` holds the present thread
    inside `present`, its queue's lock taken, while another thread's graphics submits
    complete, where present has a queue of its own; where it shares the graphics queue a
    frame submit waits for that lock, by design. A one-thread test,
    `a_present_the_display_holds_lets_the_frame_finish_other_targets_and_refuses_its_own`,
    holds the display's read of the image while the frame's other targets complete.
  - *The backends.* Null takes ids and returns `false`. `rhi-vulkan` reads
    `VK_GOOGLE_display_timing` on a window's swapchain on macOS, where the driver offers it,
    which is MoltenVK: every present chains `VkPresentTimesInfoGOOGLE` with its id's low 32
    bits, and a report's `actualPresentTime`, on the host clock `CLOCK_UPTIME_RAW`, is moved
    onto `Instant` by a pairing of the two clocks at the swapchain's creation, the host read
    bracketed by two `Instant` reads within 10 µs where one of 100 reads is, so within 5 µs;
    otherwise the narrowest read is paired with its bracket's midpoint, so the pairing's
    error is at most half that bracket. MoltenVK 1.4.2 reports a
    present the display never took with its handler's time, which the backend cannot tell
    apart; its README says so. A headless surface, KosmicKrisp, lavapipe and every other
    system return `false`. The call reads the driver's history into a buffer of 64 entries,
    again while the driver says more are held, at most 256 entries a call, and keeps each
    call's entries: MoltenVK takes off every entry it writes, so `ash`'s wrapper, which
    counts and then fills and throws a fill away on `VK_INCOMPLETE`, would lose a report
    that landed between its two calls. The entries are sorted, the reported and repeated
    ones dropped, by a function the unit tests hold with no driver, across the ids' 32-bit
    wrap and a read that meets its guard. Measured on a window under MoltenVK 1.4.2 at
    60 Hz, in `lactose-platform`'s window case, before the signature changed: each id once
    and in order, the call's longest 0.04 ms against a bound of 5 ms the case holds at every
    call, a present shown a median 48 ms after its call returned and reported a median 2 ms
    after, and no report of a replaced swapchain lost; at fix round 1's head the same case, with
    the new signature, gave each id once and in order, the call's longest 0.021 ms, a present
    shown a median 46.8 ms after its call returned and reported a median 3.2 ms after, at most
    34.5 ms, and no report lost; at fix round 2's head, the call's longest 0.051 ms, a present
    shown a median 47.8 ms after its call returned and reported a median 2.3 ms after, at most
    66.1 ms, and no report lost.
  - *Swapchain images that copy, for tests* (`lactose-rhi-vulkan`'s feature
    `swapchain-copies`): the contract's swapchain images stay colour attachments alone; the
    feature, which only a dev-dependency turns on, adds copies from and to them where the
    surface allows both, so a window test reads a swapchain image back. A hidden switch it
    adds, `VulkanDevice::set_swapchain_copies`, turns them off for later swapchains, so a
    window test also presents with the usage a shipped build has, and shows a present that
    copies such an image refused with `Rule::Usage`. It is no change to
    `lactose-rhi-api`. `crate-tiers.toml`'s `[dev_only_features]` names it, so `cargo xtask
    tiers` refuses a library that turns it on from its normal dependencies.
  - *A presenting device's present path* (`conformance::Harness::device`'s doc): the
    harness's device made to present may report a present path other than the capability
    set's, since its surface decides which family presents. `rhi-vulkan`'s device on a
    headless surface gives present a queue of its own where the set's device shares the
    graphics queue, so `present_behind_an_unmet_wait_is_refused` reads the device's own
    `capabilities().queues.present`. `VulkanDevice::headless(DeviceRequest)` is that device,
    a public constructor of `rhi-vulkan` for tests that need a swapchain with no window:
    `InvalidData` for a request that names a window, and `Unsupported` on a driver with no
    `VK_EXT_headless_surface`, which KosmicKrisp is.
  - *A swapchain image's lifetime* (`rhi-vulkan`): every image object of a swapchain holds
    the driver swapchain's owner, so an encoder or a pending submit that names an image keeps
    the driver swapchain past a `resize` or the swapchain's drop, which retire it; the
    device keeps the object of an image a pending submit names, so an encoder dropped while
    a panic unwinds, which waits for nothing, does not let the driver swapchain go before
    that submit completes; the owner destroys it once the last holder goes, after its
    present fences. The drop waits for no batch of the present queue: its semaphores go to
    the device behind its stamp. A drop that cannot see its presents end leaks the device,
    and the records keep its mark, so a second `create_swapchain` is refused. No contract change.
- Addendum (lane `swapchain-late`, 2026-11-25; `reviewer-gpu`'s G3 and G4 at the swapchain's fix
  round 4, and the lane's fix rounds 1 to 3): *no semaphore of the swapchain is destroyed with a
  signal unwaited or pending, and no encoder of a submit the driver refused waits for it.* No public
  signature changed; one sentence of `resize`'s contract is added (below).
  - *Acquire semaphores (G3).* An acquire semaphore whose batches fail with the device not lost, a
    present's submit and the empty batch after it or the swapchain's empty batch alone, stays
    signalled, since a failed `vkQueueSubmit2` leaves its semaphores as they were. It was marked
    abandoned and destroyed at the drop with the acquire's signal possibly pending, which no
    valid-usage rule names (VUID-vkDestroySemaphore-semaphore-05149 is of batches) and the Vulkan
    guide's "Swapchain Semaphore Reuse" forbids. Now the image's next present waits for it, and
    `resize` and the drop each wait for every acquire semaphore no batch has waited for, with an
    empty batch each. A `resize` whose batch fails is refused with the driver's error before it
    gives up the driver swapchain that signalled the semaphore; a drop whose batch fails leaks the
    device, as one that unwinds a panic with an acquire unwaited already did, and the records keep
    the swapchain's mark. The review's smallest fix, an empty batch after a submit's failure, was
    already the present's retry; the case left was that batch failing too. A unit-test hook,
    `submit::FAILING`, fails a thread's next driver submits out of host memory, after the
    `submit::SPARED` it lets through:
    `an_acquire_semaphore_whose_batch_failed_is_waited_for_by_a_later_one` and
    `a_drop_whose_batch_for_an_acquire_failed_leaks_the_device`, device tests of `cargo xtask gpu`
    on a headless surface, hold the fix. Under MoltenVK 1.4.2 a scratch build that restores the
    abandoned mark at the present fails the first, and one that restores it at the sweep fails both.
  - *Present semaphores.* A present the driver did not take, out of memory, whose empty batch for
    the image's present semaphore failed too, left the batch's stamp unrecorded, so a `resize`
    destroyed that semaphore under the present's own pending submit, which signals it
    (VUID-vkDestroySemaphore-semaphore-05149, the review's G1). The stamp `resize` waits for and the
    drop hands over is now that submit's; the swapchain is stale, so the image is not presented
    again before. `a_present_semaphore_whose_batch_failed_outlives_the_submit_that_signals_it` holds
    the submit behind released slow work, on the present role's own queue and on the graphics queue
    (a host point cannot hold it: a present's submit is made only once released). It asserts that
    the chain keeps the submit's stamp, which holds whether or not the work is done by then, and
    that the `resize`, retried while refused `pending` for up to ten bounds as `resize`'s contract
    tells a caller to, returns only once the present queue has reached the stamp, the layer silent.
    Under MoltenVK 1.4.2 a scratch build without the fix fails it at the chain's stamp ("the chain's
    unsignalled 0 is short of the present's stamp 1"), with and without a two-second pause after the
    stamp is read, by which the work is done and neither the layer nor the queue's value would tell
    (the second review's G6); before that assertion was added it failed by the layer's 05149 on each
    layout, the graphics queue's run alone. The work is left at its size, about 160 ms of copies on
    the M1, so that the layer's half still sees the submit pending there.
  - *A refused submit's encoders.* Where a submit's driver call fails out of memory, or a command
    buffer's end fails, and the empty batch after it fails too, the submit's stamp is reached only
    by a later batch of its queue, and its encoders' drops waited for it with no bound: on a present
    queue of its own, until the next present (the review's G2). By the spec's "VkResult Return
    Codes", out-of-memory errors "do not modify any currently existing Vulkan objects", so the
    command buffers never became pending: the encoders are marked, and their drop and reset wait for
    nothing. `the_encoder_of_a_submit_the_driver_refused_drops_at_once` drops one on a thread of its
    own, bounded at ten seconds, with a message; under MoltenVK 1.4.2 a scratch build whose drop
    ignores the mark fails it with that message, the drop held until the next present.
  - *A `resize` refused with a driver's error.* It has given up any acquired image, and leaves the
    swapchain either as it was, with its extent and images, to be acquired from again, or stale.
    `Swapchain::resize`'s "Errors" gains one sentence, a doc amendment of D158's contract text: "A
    driver's error (`ErrorKind::ResourceExhausted` among them) has given up any acquired image, and
    leaves the swapchain either as it was or stale until a later `resize`." The backends are made to
    agree (the review's G9): `rhi-null` gives the acquired image up before it makes the new images,
    and forgets those it made where its image table fills part-way;
    `a_resize_refused_by_a_full_image_table_gives_up_the_acquired_image` fills the table from a
    test, and a build that keeps the image, or that leaves the images made, fails it. `rhi-vulkan`
    gives the image up, with an empty batch for its acquire semaphore, whatever driver call fails,
    the waits for its presents' fences and for the batch after a present the driver did not take
    included. A unit-test hook, `Fail::Wait`, fails the wait for the presents' fences out of host
    memory: `a_resize_whose_wait_fails_gives_up_the_acquired_image` holds that path, the give-up's
    batch succeeding and failing, on both layouts, and a build that returns the wait's error before
    the give-up fails it (the third review's G11). It is stale with no images where
    `vkCreateSwapchainKHR` fails. No caller in the workspace relied on null keeping the image: each
    returns a `resize`'s driver error.
  - *The frame submit's test (G4).*
    `a_frame_submit_pending_on_a_swapchain_image_keeps_it_past_a_resize_or_the_drop` wrote the
    acquired image on a graphics encoder with nothing ordering the write after the acquire, so it
    rested on MoltenVK's and lavapipe's acquire completing first, and its proof was the layer's
    silence alone. No safe call orders it: rhi-api keeps a swapchain image to `Present` encoders,
    and `Device::submit` refuses the present role. The test moves to `src/swapchain.rs`'s unit
    tests, where the host waits for an empty batch that waits for the acquire before the write is
    submitted, and it asserts what the layer's silence stood for: the image's object and its driver
    swapchain kept while the submit is pending, across a `resize` and across the drop with a second
    swapchain made, let go once the submit is known complete, and no message after. A build whose
    image objects hold no count of their driver swapchain, the build the test was written against,
    fails it, and with that assertion taken out the layer reports
    `VUID-vkDestroySwapchainKHR-swapchain-01282`, as at the swapchain's first review.
    `an_encoder_dropped_unwinding_leaves_its_pending_image_to_the_device` waits for its acquire the
    same way; `a_drop_behind_a_held_submit_on_the_shared_queue_lets_a_swapchain_be_made_again` keeps
    its unordered write, which leaves the drop an empty batch behind the held submit, so that it
    still fails a drop that waits for its last batch.

**D159. `lactose-platform`: one window whose `Arc` is its lifetime, the two pumps over `lactose-task`'s lanes, a close and a resize as states, and a present thread over the caller's state** (§3, §4, §5.1, §21, `lactose-platform`, `crates/app/README.md`, `crates/task/README.md`)
- Why: section 4 gives the crate four nouns and section 5.1 two threads, and the milestone 2
  plan's decisions 5.6 and 5.11 fix that every submit touching a swapchain image is the present
  thread's and that `lactose-app` reaches no denylisted crate. The facade settles the rest.
  - *A client binary alone names the crate.* `lactose-app` and the renderer hold
    `lactose_task::Lane<S>` over a state of their own, a graphics backend takes the window as
    `raw-window-handle` 0.6's two traits, and the window's reports reach `app` as a
    `WindowReports` the binary adapts. The crate depends on `lactose-core`, `lactose-task` and
    `raw-window-handle`, pinned at 0.6.2 by the line `rhi-api` carries. Rules out a trait here
    that `app` or the renderer implements, a dependency on `lactose-rhi-api`, a backend that
    names the platform crate, and `winit` in a signature.
  - *One window, described at `event_pump` and opened by `EventPump::run`.* An event loop
    lends what makes a window only inside its own callbacks, and a lane's state is `'static`,
    so the window is not a main-lane request: `run` opens it before it drains a call, and
    every call is lent a `MainThread` that has it. Rules out a window made by a lane call, a
    window before `run`, a second window, and a second pump in a process (`Unsupported`).
  - *The window's `Arc` is its lifetime, and `run` returns when `exit` has been called and the
    window is let go.* The pump destroys the window on the main thread once `MainThread::exit`
    has been called and the last `Arc<Window>` it handed out is dropped, which it decides by
    `Arc::try_unwrap` on its own `Arc`, never by a count, so no `Weak` upgrades to a destroyed
    window, and never by `Arc::into_inner`, which drops the pump's `Arc` when it fails. Until
    then it pumps events and drains calls, and from `exit` it also wakes every 50 ms to look. A
    backend that keeps the `Arc` until its surface is destroyed therefore has a live window at
    every use, with no `unsafe` contract on the caller, and whatever a driver asks of the
    window's thread while a swapchain is made, resized or destroyed off it is answered, because
    the main thread never waits for another thread while it pumps. The cost is stated: a leaked
    `Arc<Window>`, or a path that never calls `exit`, is a pump that never returns, and it warns
    once a second. So `exit` is the first step of every shutdown, queued without a wait by a
    guard whose `Drop` queues it, and destroys nothing while an `Arc` is held; and what reads
    the window's reports holds a `WindowReports`, which holds no `Arc`. When `run` returns, by
    value or by error, `close_requested` turns `true`, before the lane closes, so a task whose
    call came back `Cancelled` reads the close; the lane's wake ignores an event loop that has
    ended, even after the lane is closed, since `exit` is queued from destructors and
    `Lane::run` wakes after it releases the queue; after an error or a panic that unwinds out of
    `run` the window is left to the end of the process. Rules out destroying the window at
    `exit` under a live surface, a pump that joins the present thread or waits for a worker, a
    blocking wait anywhere in the surface, deciding the last drop by `Arc::strong_count` or
    `Arc::into_inner`, and a `run` that returns and leaks the window to end a stalled shutdown.
  - *The handles are lent on the main thread alone, on every operating system.* Elsewhere
    each method returns `HandleError::Unavailable`, on Windows and Linux as on macOS, so the
    device is made inside a main-lane call on all three and a mistake fails on the machine
    that makes it. Rules out a constructor called with a window on a worker, and a client
    whose start differs by operating system.
  - *A close and a resize are states of the window, not events.* `Window::size` is the
    drawable area in physical pixels as of the newest resize delivered to the main thread,
    one whole value a read; `Window::close_requested` turns `true` at the first request, or
    when `run` returns, and stays. Both are atomic reads from any thread, `Relaxed` since
    they publish nothing, and `Window::reports` gives both as a `WindowReports`,
    `Clone + Send + Sync`, which holds no `Arc<Window>` and so keeps nothing open. A resize
    and a close wake no one: whoever waits for one polls on a timer. A close request closes
    nothing and ends nothing: the client winds down, `exit` first. The reader of a resize
    decides against the size it last asked a swapchain for, since the surface may give
    another extent and the swapchain's own stale report arrives in either order with this
    one; an empty size, which Windows gives a minimised window, presents nothing.
    `MainThread::is_minimised` reports what a request to minimise came to. Rules out an
    event queue or a callback in this crate at milestone 2, a platform that resizes a
    swapchain or ends the process, a close that can be declined, and a report of macOS's
    Quit or a session's end, which end the process as the operating system ends any.
    Device sources and the event stream they need are milestone 5's.
  - *The present thread is generic over the caller's state and names no submit.*
    `present_thread` moves a `Send + 'static` state onto a thread of class `Present`, made
    through the `Platform` it is given, and returns the `Lane` that is the only way to it; a
    call is the caller's closure, lent `&mut S`. Decision 5.6's rule is held by a type the
    caller already has: a swapchain that is `Send` and not `Sync`, moved into the state, is
    used by the present thread alone. The thread has no clock and no loop of its own; it runs
    the calls in order, one at a time, and parks. A platform that drops the thread's body
    unrun makes `present_thread` return `Cancelled`, not hang. What it asks of
    `lactose-rhi-api` is that crate's own rules: a swapchain that is `Send`, whose acquire,
    present and resize take `&mut self`; a present that makes its submit on the calling
    thread; an acquire and a present that return within a bound, since a call that never
    returns is a stop that never completes; a device whose methods any thread may call, so
    the swapchain is made on the present thread; and a backend that reads the handles in its
    constructor alone and keeps the source's `Arc` until its surface is destroyed. Rules out
    a submit or present type in this crate, a frame loop on the present thread, coalescing or
    dropping of calls here, and a second way to the state.
  - *Back-pressure is a lane call's resolution*: the frame keeps at most one present in
    flight. The timer root paces the frame (section 5.1), and a call that presented nothing
    paces nothing. A call's return says its submit was taken, not that its target or its
    image is free. Rules out back-pressure in this crate, a bounded lane, and a present
    queued for every frame.
  - *Stopping hands the state back as a future, and no thread is joined.* `PresentThread::stop`
    never waits: it queues the take of the state on a hand-back lane and then a stop call on the
    present lane, so its order is the lanes' own and no flag is shared between threads: the stop
    call sets the present thread's own, a thread-local the body clears when it starts, since a
    platform may run a body on a thread that ran another. The thread runs its last drain, drops
    its pump, drains the hand-back lane once and exits. `stop` is the supported path, and a drop
    is for unwinding and signals nothing. A join would deadlock against the window's lifetime,
    since the state holds what holds the window. The shutdown a client keeps: `exit` first and
    not awaited; presents and frame submits stopped, and signalled from the host every point a
    pending submit waits on that no submit made will signal: what the host owes, and the points
    of a submit that failed or will now not be made; a last present-thread call that signals in
    the same way the points of a present of its own that was refused, waits within a bound for
    the points its presents signalled and drops the swapchain, a drop no caller bounds, which
    waits for the submits that use its images and so returns once those points are signalled;
    `stop`, which hands back a state with nothing of the window in it; on a thread of its own,
    made through `Executor::platform` since it may block and no worker may, the device's last
    points waited for within a bound, and every encoder and `Device` clone but one dropped; the
    last handed back and dropped in a main-lane call, which then waits for nothing; `run`
    returns, and `main` awaits the root and shuts the executor down. A bound that expires is
    logged and the next step taken, under the pump's warning, save that after an expired step-4
    bound the last `Device` is dropped on step 4's thread, never in a main-lane call, so a drop
    that blocks holds that thread and no worker, and the main thread goes on answering;
    MoltenVK's observation of the view is then removed off the view's thread, which is accepted,
    since the view's layer is not replaced during a shutdown. After an error from `run` the
    steps run with no pump and their main-lane calls resolve to `Cancelled`, and `main` waits
    for them within a bound: it awaits the root on a thread of its own, made through
    `Executor::platform`, which sends the root's result on a channel, and past the bound it logs
    on `pail` and returns `run`'s error with the root neither dropped nor shut down, and the
    process ends with it, as it does with the leaked window; how it ends is `lactose-app`'s
    choice. If the platform makes no thread for step 4, its error ends the step and the device
    is dropped on the calling worker, where its drop may block. Rules out a `join`, a `Drop`
    that blocks, a blocking wait on a worker, a flag shared between threads beside the lanes, a
    main-lane call that waits on the GPU, a host signal after the swapchain's drop, which waits
    for it, leaking the last `Device` after an expired bound, a teardown after `run` returns a
    value, and a root dropped on the main thread, or awaited there without a bound, after an
    error from `run`.
  - *`ClientPlatform` is `StdPlatform`'s topology and thread creation.* A client's worker
    counts are the headless binary's on the same machine. What it may add is the operating
    system's treatment of a presenting thread, for `ThreadClass::Present` alone, which
    `platform-impl` decides and no caller relies on. Rules out affinity, a second topology
    query, and a platform value that must be made on the main thread.
  - *A caller's mistake panics and the operating system's refusal is a value.* `event_pump`
    off the main thread panics on every operating system; a refused window or a failed event
    loop is `ErrorKind::Platform`; a lane call that will not run is `Cancelled`. Rules out a
    pump that works off the main thread on one operating system and not on another.
  - *The lanes' locks are on the present path, and section 3 says so.* The plan builds both
    pumps over `LanePump`, which has two locks: the lane's queue, held to push a call and to
    take what is queued, and each call's reply, held to store or take its result or the
    awaiting task's waker; neither is held while a call runs or while a waker is woken.
    The frame keeps at most one call to the present thread in flight and queues at most one
    a frame, section 3 permits the two on the per-frame path outside systems, and
    `crates/task/README.md` names both locks with every call that takes them.
    The crate adds no lock of its own on per-frame work: the reports are atomics, and the
    main lane's wake under winit 0.30 is its event-loop proxy, which is `Send + Sync` for a
    `Send` payload. Rules out a second queue beside the lane, and a lock held while a call
    runs.
  - *The facade forbids `unsafe`.* Section 21 lists the crate for the present thread's
    quality of service and the window handles; `SAFETY.md` names the three invariants the
    implementation's `unsafe`, if any, will rest on.
- Driven by: architecture sections 3, 4, 5.1 and 21; D18, D90; the milestone 2 plan's row
  `platform` and decisions 5.6 and 5.11 (D153); `lactose-rhi-api`'s surface source (D158);
  `crates/task/README.md`, "Lanes"; the four review rounds of `platform` (general,
  concurrency and GPU).
- Replaced: section 4's "winit window, surface, event pump, present thread"; section 3's
  paragraph on locks, which gains two sentences; D90's "the present thread's surface need not
  be `Send`", since the state a present thread owns is `Send` and is moved onto it;
  `crates/app/README.md`'s "`app-client` passes the platform crate's instance at milestone 4".
- Addendum (lane platform-impl, 2026-11-23): implemented over winit on macOS and Windows,
  with no public signature changed and no `unsafe` in the library; on Linux it builds and
  is linted, and runs one test.
  - *winit is pinned exactly*, `=0.30.13` in the root `Cargo.toml`, with its default features
    off and `rwh_06` on: the contract rests on that version's behaviours (`docs/verification.md`)
    and the handles are `raw-window-handle` 0.6's. On Linux the platform crate adds `x11` alone:
    winit builds there only with a window system's backend, and X11's libraries are loaded at run
    time (`x11-dl`), so the crate builds and lints in CI's Linux job with no system library
    installed; Wayland waits for a milestone that runs on Linux. It is outside the determinism
    boundary and carries no patch, so `cargo xtask vendor` has nothing of it to check. The window
    tests take, on macOS, `objc2` 0.5, `objc2-app-kit` 0.2 and `objc2-foundation` 0.2, the versions
    winit builds on, and on Windows the workspace's `windows-sys`; none adds a package to the lock.
  - *The handles are winit's, forwarded.* `Window`'s `HasWindowHandle` and `HasDisplayHandle`
    compare the calling thread with the pump's and return `HandleError::Unavailable` on any other;
    on the main thread they return winit's borrowed handles. No handle is made from a raw one, so
    section 21's listing of the crate for the window handles needs no `unsafe`.
  - *The present thread has no treatment beyond `ThreadClass::enter`*, which `ClientPlatform`
    makes every thread enter before its body runs; a class the operating system refuses warns on
    `pail` and the thread runs. Windows' multimedia class scheduler, the one further treatment
    either system offers an unprivileged thread, would be the library's first `unsafe` and a
    dependency, and no milestone 2 measurement asks for it. The library forbids `unsafe`.
  - *The wakes.* The main lane's is winit's event-loop proxy, a user event sent by `send_event`,
    whose refusal once the loop has ended is ignored. The present lane's is `lactose-task`'s:
    `parking_lane` and `ParkingPump` are new there (`crates/task/src/parking.rs`), a lane drained by
    the thread that made it, which parks in `ParkingPump::wait` until a call is queued. Its wake is
    a flag the queueing thread swaps, with release ordering, before it unparks the lane's thread,
    which parks until it swaps the flag back, with acquire ordering. An unpark alone was lost: a
    present call that parks, on a channel or a fence's wait, takes the token, and a call queued
    meanwhile waited for the next wake. The window test of a blocking present call found it, and
    `present::a_call_queued_while_a_call_parks_runs_after_it` fails with the unpark alone. The wake
    is `lactose-task`'s, not the platform crate's, because a sleeper's wake is the executor's to
    synchronise and to model (checklist 7, and this decision's "no flag shared between threads
    beside the lanes"), and loom is a feature of that crate alone: the model
    `a_parked_lane_loses_no_wake_to_a_call_that_parks` calls the shipped `wait` at a preemption
    bound of three and fails, as a deadlock, with the unpark alone and with the flag alone, which
    its two `weakened_*` models check beside it. The release and acquire orderings are deliberate,
    and nothing relies on them: the queue's lock orders the calls. `lactose-platform` keeps no
    atomic or park for the wake.
  - *The pump.* A flag of the crate's makes a second `event_pump` `Unsupported` before winit is
    reached, and winit's own refusal of a second event loop maps to the same. After `exit` the pump
    takes the window by `Arc::try_unwrap`; while another `Arc<Window>` is held it looks again
    every 50 ms, and warns on `pail` once a second with the count held. Once it has dropped the
    window it waits up to a second for winit's report that the window is destroyed, then warns and
    ends the loop. `run` returns `Platform` when the operating system's loop ends before the window
    is let go, which on macOS is the application's own `stop:`; winit's loop on Windows ends only
    through its `exit`. A panic out of `run` leaves the window to the end of the process
    (`mem::forget`). A size is one `AtomicU64`, width and height packed, and a close one
    `AtomicBool`, both relaxed: a read is never torn and orders nothing else.
  - *The window tests' runner rule.* `tests/window.rs` is a test binary with its own `main`
    (`harness = false`, and `[test_targets] separate` in `tools/xtask/ci-policy.toml`): each case is
    the binary run again as a subprocess whose main thread is the case's, under a deadline its
    parent keeps, and the binary answers enough of the test harness's arguments for `cargo nextest`
    to list and run it. Every case is ignored, so CI lists them (thirteen on macOS, twelve
    elsewhere) and runs none, and no case passes where no window opens; a machine with a display
    runs them by `cargo nextest run -p lactose-platform --test window --run-ignored only`. Whether
    GitHub's macOS and Windows runners, which have a desktop session, can open the window is
    untried, since a lane cannot push: a job that runs that command on each would make the M1's and
    the laptop's runs CI's.
  - *`unsafe` in the tests alone.* Both test binaries are `#![deny(unsafe_code)]`. In the window
    binary one module, `os`, allows it: a close sent as the close button sends it, the
    application's own stop, whether the window is shown, and the present thread's scheduling read
    back. Both binaries share a second, `tests/thread_cpu.rs`, which reads the calling thread's
    CPU clock, so that an idle pump's cost is bounded by the thread's own time and not by a
    loaded machine's wall clock (`crates/platform/SAFETY.md`, "In the tests").
  - *Nightly Miri* runs the tests that open no window, `-p lactose-platform --lib --test
    integration`, under four seeds: the present thread's stop and drop under queuing threads, the
    lane's close before the hand-back, its wake under a call that parks, and the torn-size read;
    the present thread's CPU test is ignored there, since it reads a clock through the operating
    system.
  - Replaced: `crates/platform/README.md`'s "The windowing library" of "Not in this crate yet", by
    a paragraph under its signature rule; its sentence on the frame's pacing, by the text of
    `frame-design`'s merge (its section 6(g)).

**D160. `lactose-render-graph`'s facade: a frame is declared afresh in graph order, a plan names no handle, an import states both its ends, a recording job owns its encoder and its recorders, and the crate takes no lock** (§3, §5.3, §12.3, `lactose-render-graph`, `crates/rhi-api/README.md`, `crates/task/README.md`)
- Why: section 12.3 fixes what the graph derives and what its cache hashes, and the milestone 2
  plan's row `graph` fixes its scope. They leave open how a pass is declared, what an import
  says, whose the transients are, what a recorder may touch, what recording jobs share, and what
  "inside its lifetime window" means. The facade settles each for the lanes written against it:
  `graph-impl`, `renderer` and `frame-design`.
  - *A frame is a value declared afresh, and the graph is three calls.* `FrameDecl` borrows no
    graph and reaches no device. `compile`, `record` and `submit` each consume what the one
    before returned, and the latch is the caller's write through the device between `record` and
    `submit`. `RenderGraph` and `RecordedFrame` are `Send + Sync + 'static`, so they wait in a
    world's resource or behind the `dyn` object `lactose-app` drives (decision 5.11). Rules out
    a retained graph edited in place, a builder that borrows the graph, a latch call or a camera
    type in this crate, and one call that records and submits.
  - *A declaration and a plan name ids, and handles stay in the declaration.* An id is a number
    in declaration order. The key hashes no handle, no `ready` point, no clear value, no slot
    list and no recorder, so a frame that draws into another target, and a history's swap,
    compile to the plan the last frame used, and a hit makes nothing on the device. The key
    hashes each use under the list it is declared in, and a hit compares what was hashed, so a
    collision compiles again and two declarations that differ only in a use's list never share a
    plan. The cache holds `GraphDesc::plans` plans and evicts the one least recently returned.
    The view count is hashed by itself and instances nothing: the caller declares each view's
    passes. Rules out a plan for each handle, a hit decided by the hash alone, and a cache
    without a cap.
  - *Declaration order is graph order.* A pass sees each resource as the passes declared before
    it left it, and every write is taken as partial. The edges the graph derives therefore all
    point forward, their stable topological order is declaration order, and the graph leaves out
    the culled passes and moves none. Section 3's "Declare access, never order" binds systems,
    whose registration order is accidental and whose order the scheduler derives; a frame's
    declaration is one caller's deliberate sequence, the order a pass is declared in is the
    order its uses are read in, and the edges are still derived from access alone, with a
    renderer that declares from a map declaring in key order. Rules out resource versions,
    ordering constraints between passes, a declaration in which a reader comes before its
    writer, and, at milestone 2, a compile that reorders independent passes.
  - *A use is a state.* A pass declares attachments, sampled imports, buffers by access and copy
    sides. The graph tracks one state for a whole image and one access of a buffer in a pass,
    and derives every transition, the same-state one between two writers across a frame's edge
    included, where an import's first use in the frame is in the writing state its `initial`
    names, both halves of a transfer, each attachment's store action, and the `PassReach` of
    D158: the declaration's slots as given, and each buffer declared read or written with its
    exact state. An index or an indirect buffer is brought to its state and is not in the reach.
    The heap is the caller's. Rules out a pass that names a state, a transition or a
    `PassReach`, a state for each subresource at milestone 2, and a graph that writes heap
    slots.
  - *A pass is kept when it writes an import, or a transient a kept pass later uses.* A readback
    is a buffer import that ends in `HostRead`. Rules out a flag that exempts a pass from
    culling, and culling by whether anything reads an import.
  - *An import states both its ends.* `initial` is the caller's word, which null checks. `last`
    is reached whether or not a pass used the import. `handoff` says where a user that is not
    the graph takes the image next, and the graph records the release half where that is a
    transfer. `ready` is a point for a use the graph did not make, which every submit of the
    frame that names the import waits for, not the first alone; a wait for a point already
    reached costs no GPU wait. A buffer imported from `Undefined` keeps its bytes on the queue
    `initial` names. An import is never an image made with a memoryless request, since every
    import's attachments are stored. The graph orders its own frames, since it alone knows which
    queue a pass ran on: each submit that uses an import another queue's submit, of the frame or
    an earlier one, wrote or changed the state or owner of waits for a point that submit, or a
    later submit to its queue, signals, a `sampled` import counted as a use, and so does a
    submit that changes an import another queue's submit of an earlier frame used. That wait
    orders an `Exclusive` image imported from `Undefined`, which moves to another queue with no
    transfer, as it orders a `Concurrent` import. A heap slot holding an image the frame does
    not declare has no pending write or change by another queue, or the image is declared in
    `sampled`. A target released toward the present role and taken back from `Undefined` by a
    later frame is accepted whether or not the present thread acquired it, since a transition
    from `Undefined` ends a release no acquire met and leaves the contents undefined, a buffer's
    as an image's; null ends the release already, and rhi-api's "States" gains the sentence
    through the `rhi-null` lane under decision 5.13. Rules out a graph that tracks an import's
    state from frame to frame by handle, a graph that records on another thread's encoder, a
    `ready` point waited for by one submit of the frame alone, and an import the frame leaves
    wherever its last pass put it.
  - *A transient is an image of its plan.* It is made on the miss that compiles the plan,
    destroyed after the plan is evicted and its last frame has completed, and undefined when
    each frame begins. Its memory is the plan's choice: memoryless only where the device reports
    the request honoured and the image is one pass's attachment; else placed by first fit in the
    plan's blocks, with the alias call recorded every frame; else memory of its own. A transient
    is never sampled and never leaves the graphics queue. The graph does not judge a read before
    the first write: null refuses it (`undefined-read`), and a graph that takes every write as
    partial cannot tell. Rules out a pool of transients shared between plans, transient buffers,
    a transient in a heap slot before the bindless heap exists (milestone 3), and a second
    undefined-read rule beside null's.
  - *The window of section 12.3 is the frame.* On a device whose compute role has a queue of its
    own, a compute pass runs there when it shares no resource with a graphics-role pass of the
    frame, a `Concurrent` import excepted that neither pass writes and both need in the state
    its `initial` names, so that no transition of it falls inside the frame before both uses.
    What crosses frames is an import's `initial` and `last`, a transfer at the frame's edge.
    Render and copy passes are the graphics role's, and the graph never submits to the present
    role. The wait under another queue's write or change binds `graph-impl` with no rule of
    null's behind it until `rhi-api` amends `no-qfot` to refuse a use under another queue's
    pending write or change of state or owner, an amendment the `rhi-null` lane makes under
    decision 5.13, and the facade stands without that amendment. Rules out a pass that chooses
    its queue, compute-queue work whose output a graphics pass reads in the same frame, and a
    `Concurrent` resource changed on one queue and then used on another with no wait between.
  - *A frame's submits are the runs of graph order by queue, and it has one point.* A frame
    whose commands are all for one queue is one `Device::submit`, so a refusal there changes
    nothing. The point is a value of one timeline of the graph's, signalled by the frame's last
    submit, which waits for each submit the graph made to another queue since its last
    frame-point submit, and for that submit's point where it is on another queue, and a point
    reached covers every earlier frame. One point a frame makes the last submit wait for the
    frame's compute work, so at milestone 2 no compute work overlaps graphics across the frame's
    end; a trailing submit with no encoder that signals the point is a later milestone's.
    `submit` waits for nothing and returns a device's error unchanged, so `Rule::of` names the
    rule. An error after the frame's first submit leaves the frame torn, and the error does not
    say which submit failed, so the caller takes every error as torn: it imports the frame's
    imports next from `Undefined` and resets each `History` the frame imported. A torn frame's
    planned last submit is never made, so the graph's next `submit` first makes it in the torn
    frame's place with no encoders, to the queue it was planned for: it waits as that submit
    would have, for each submit the torn frame made to another queue and for the last frame
    point where another queue signalled it, and signals the torn frame's point, which is then
    reached like any other and waited for by the ordinary rules; the torn frame's encoders and
    plan are held until it is seen reached. Where that submit is refused, the new frame is not
    submitted, the graph is as before, still owing it, and the caller has the error. A drop
    after a torn frame with no `submit` since makes it, then waits as a drop does, but not while
    the thread unwinds. `submit` still waits for nothing: that submit waits on the device's
    queue. Rules out a point for each import or each queue at milestone 2, a retry of a failed
    submit inside the graph, a wait in `submit`, an error type that tells a torn frame from a
    refused one, a point that is never signalled, and a wait for a point that nothing signals.
  - *A recording job owns its encoder and the recorders of its passes.* `record` forks the jobs
    in one scope of the caller's `JobContext`; each is a run of consecutive passes, at most
    `GraphDesc::jobs` a submit. A recorder is `FnOnce + Send`, called once by the job that owns
    it, through a type that offers the commands of its kind of pass over ids and cannot
    transition, alias, begin, end or reset. A recorder does not wait, for another recorder, a
    lock or a point. A recorder that names an id its pass did not declare for that use fails
    `record`, and so does a copy pass's recorder that writes one destination in two calls:
    rhi-api needs a transition between two copies into one resource, a recorder cannot record
    one, and one call takes every region it needs. No two regions of one call write one byte or
    texel, which Vulkan forbids (`VUID-vkCmdCopyBuffer-pRegions-12482`,
    `VUID-vkCmdCopyBufferToImage-pRegions-12483`, `VUID-vkCmdCopyImageToBuffer-pRegions-12485`);
    `bounds` refuses it once the `rhi-null` lane amends rhi-api under decision 5.13. Each kept
    pass has one span, target `gouda`. An encoder is reused only after its frame's point is seen
    reached, read and never waited for. The jobs share, read only, what the declaration copied,
    the plan and the device. The crate takes no lock and has no `unsafe`: its `Sync` cell for
    encoders and recorders is a `Mutex` that is never locked, `Sync` because every value it
    holds is `Send`, and reached through `get_mut` and `into_inner` alone. `std::sync::SyncView`
    (unstable `exclusive_wrapper`) does this job, `Sync` for any value, and replaces the cell
    once it is stable. The locks a frame takes are a device backend's (D158); the scope takes
    none. Section 3 is not amended. Rules out a recorder lent the encoder, recorders shared
    between jobs, a lock of the graph's on the per-frame path, a recorder that waits, a copy
    recorder that records its own transition, recording off the frame-critical workers, and a
    wait for the device in `record`.
  - *`History` is a value over two imports of the caller's.* Its owner swaps the halves after a
    submit, resets it after a failed one, and a frame with no previous half has a key of its
    own. Rules out resources that a graph or a plan keeps from frame to frame.
  - *The drop waits, but while the thread unwinds.* `RenderGraph`'s drop waits, with no bound,
    until every submit it made has completed, off the frame-critical workers. A drop made while
    the thread unwinds a panic does not wait: it makes no destroy a pending submit would refuse,
    and leaks what is pending, as `rhi-api`'s drops do, so a test that fails holding a pending
    frame fails instead of hanging. After a torn frame with no `submit` since, the drop first
    makes the submit in the torn frame's place; where that is refused, it waits for every point
    it can see signalled, drops its encoders, which waits for their submits unless the device is
    lost, and destroys what no pending submit uses, and on null, which counts a submit pending
    until its point is seen, it leaks what the torn frame's submits that signal no point used.
    Rules out a drop that leaks what a pending submit uses outside an unwind, but for a torn
    frame's where the submit in its place was refused, a drop that waits while the thread
    unwinds, and one that gives up.
  - *The crate is outside the determinism boundary.* It has no `StableKey` and no entity,
    nothing it reports is fed back into a world, and its one ordering rule is the caller's
    declaration order. A plan is a function of the declaration and the device, so two runs
    submit the same commands. Rules out a system inside the boundary that names the crate, and a
    result that depends on a thread or on the order a hash map iterates in.
- Driven by: architecture sections 3, 5.1, 5.3, 12.1, 12.3 and 20; the milestone 2 plan's rows
  `graph`, `graph-impl`, `renderer`, `renderer-impl` and `frame-design` and decisions 5.1, 5.4,
  5.6, 5.10, 5.11, 5.13, 5.15, 5.17 (D153) and 5.18; `crates/rhi-api/README.md` (D158), "Handles
  and lifetimes", "Queues by role", "The present thread", "Buffers and host access", "Images and
  memoryless requests", "Aliased transients", "States", "What a pass declares", "Recording and
  submitting" and "Timelines"; `crates/task/README.md`, "Scopes" and "Workers"; the two spike
  results of milestone 2; the facade's three reviews of rounds 1 and 2 (`reviewer`,
  `reviewer-gpu`, `reviewer-concurrency`); D43, D45, D150 and D159.
- Replaced: section 12.3's "The graph derives order", where it is read as a graph that reorders
  passes, and its "imported initial states" as all that an import adds to the key; this merge
  amends both sentences. Nothing of D158 is replaced: the amendment named above, the `no-qfot`
  use rule, `bounds` over overlapping copy regions, the re-take from `Undefined` that ends a
  release no acquire met, and `read_buffer`'s wait for a pending change of state, adds to its
  rules, is made by the `rhi-null` lane under decision 5.13, and is not made by this merge.
- Addendum (lane `graph-impl`, 2026-11-24; round one, its review's two fix rounds, the device
  round and its fix round): *implemented, proved on null and on the M1, with no public
  signature changed.* Every `todo!()` of the facade is written, and the crate README's rows of
  "What `graph-impl` proves
  on null", its surface-level proofs and the tests of recording itself run under
  `QueueLayout::ONE` and `SEVERAL` through a test device that wraps null to keep each submit's
  commands and each destroy; each fails under a build that drops what it proves. What the
  README left to the implementation is settled so:
  - *One transition call never names a resource twice.* A call's elements are not ordered with
    one another on a device (one `vkCmdPipelineBarrier2` on Vulkan), so a resource's chain of two
    transitions at the frame's end (a closing change and then the release toward `handoff`, a
    take from `Undefined` and then a release, a closing acquire and then a release) is cut into
    two calls in that order. The first review found five such chains in one call each; the
    tests' logging device refuses a submit whose encoder had such a call, whatever the device
    under it checks. Rhi-api states the rule, and which backend checks it, in lane `rhi-repeat`.
  - *Under several queues each submit of a frame waits for the last submit the graph made to the
    other queue before the frame, where it made one, and the frame's last submit also for the
    frame point before where that was signalled from the other queue.* The wait for the other
    queue's point does not imply this one, though one submit signalled both: the signals of one
    submit are unordered with one another on Vulkan, so only a wait for the frame point itself
    keeps the frame timeline's values growing (VUID-VkSubmitInfo2-semaphore-03882). Null orders
    by a wait only the signal it waits for, and refuses a frame point's signal without that wait
    while the frame before is pending (`timeline`, rhi-api's "Timelines"), so the tests hold the
    frame before pending: after a frame that ended on the compute queue, the next frame's last
    submit and a torn frame's replacement each wait for the frame point itself, and a build
    without the wait is refused, on null and on `rhi-vulkan`. Within a frame, a submit
    that changes a resource waits for another queue's earlier submit that used it, one that uses
    a resource waits for another queue's earlier submit that wrote or changed it, and the last
    waits for each other queue's last. Across frames the wait for the other queue's last submit
    covers every earlier frame's pending use, write and change there. Null credits a submit with
    its own waits alone, as rhi-api's "States" says, so a wait in an earlier submit of the queue,
    the frame before's last among them, orders no later one: a frame that ends on the graphics
    queue after a pending compute write, then a frame that reads the write, is the case, and a
    test holds it, as one holds a reader behind an earlier submit of its own queue. The cost is
    that, where a graph has used both queues, no submit of a frame starts before the other
    queue's last submit of the frame before has completed, so no work of one queue overlaps the
    other's across the frame's end; a frame all of whose work is on one queue, on a graph
    that has used no other, makes neither wait. Round one's wait in every submit for the frame
    point before drained even an all-graphics plan's queue at every frame's end. Under the queue
    rule the wait for a write or change adds nothing to the wait before a change, since a submit
    that follows another queue's write or change in the frame changes the resource itself; it is
    kept as the README states it. Under one queue a frame waits for nothing of its own: queue
    order covers it. Rules out a wait a frame's caller supplies for the graph's own submits.
  - *Each queue has a timeline of the graph's.* Every submit signals its queue's next value, and
    the last also signals the frame point; a frame's waits are those values, its imports' `ready`
    points and, as below, the frame point before. Rules out one timeline for every queue's points;
    the frame timeline alone is signalled from either queue, each signal ordered after the one
    before: on one queue by submission order, across queues by the last submit's wait for it.
    Under several queues only the frame's last submit waits for the frame point before, and only
    where that point was signalled from the other queue; under `QueueLayout::ONE` nothing waits
    for it.
  - *A torn frame's replacement waits for the last submit made to the other queue and the frame
    point before, wherever that was signalled,* the waits the torn frame's last submit would have
    made, so the torn point is not reached before the torn frame's made submits, and any later
    frame point is above it.
  - *Placed transients go first fit into one block a plan sizes to what it holds,* the highest end
    of its placements; the README's "lowest-numbered block" is then block 0 for every placement. A
    device refuses a block past its largest allocation, and `compile` returns that
    `ResourceExhausted`, though two blocks would hold the plan; verification's row on the largest
    plan measures it.
  - *A buffer imported from `Undefined` that crosses queues is taken on the queue its import names,
    which keeps its bytes, then moved:* two transitions where several queues serve the roles.
  - *Encoders are held free by role and pending by frame value;* `compile`, `record` and `submit`
    read the frame timeline once and reset and free those whose frame's point is reached. A null
    encoder reset while pending is refused, and its drop then waits for the submit. The graph
    never resets one early: a refusal for `pending` is a debug assertion, and a release build
    holds that encoder pending for a later reclaim rather than drop it on a frame-critical worker.
    The tests run their jobs under a bounded wait, so a build that resets one early fails in
    seconds, with a message, rather than at nextest's kill.
  - *Each kept pass is recorded inside one span,* `trace_span!(target: "gouda", "pass", label)`,
    opened on the worker that records it; a culled pass opens none.
  - *Left to later lanes.* Lane `rhi-repeat`: the one-call rule above. `rhi-metal`:
    the plan's one block is suspected to order, under D158's fence for each block, every encoder
    that uses a placed transient after every earlier one, whether or not their bytes overlap; it
    measures that, and the remedy, where it is so, is a block for each group of transients that
    share bytes. `rhi-vulkan`'s `alias` is a barrier from every command to every command, correct
    and wider than the pair of images needs.
  - *The device round.* `tests/device.rs` runs the graph on `rhi-vulkan` under `cargo xtask gpu`,
    which lists it beside `rhi-vulkan`'s tests: each test in a process of its own, under the
    Khronos layer 1.4.363's core, thread-safety and synchronisation validation with the
    load-after-store setting, and under MoltenVK with Metal's API and shader validation, whose
    canaries each run hears first; a test passes only where neither the layer, the driver nor
    Metal speaks. On the M1 under MoltenVK 1.4.2 (compute on a family of its own) and KosmicKrisp
    (compute sharing the graphics queue), by class of hazard (decision 5.17):
    - Frames on both queues read back what each pass wrote: words a compute pass writes on its
      own queue, staged on the graphics queue by one copy and read back by another, and a
      target filled in a colour of its frame's and read, its readback ending each frame on the
      compute queue, which is not its last user's where compute has a queue of its own. A
      build that drops every image transition out
      of a colour attachment, or every buffer transition out of `CopyDestination`, is reported
      by the layer (`SYNC-HAZARD-READ-AFTER-WRITE`).
    - A build that drops every buffer transition out of `ShaderWrite`, the transfers across
      queues among them, passes every device test with the words read back right, and fails 13
      tests on null. Under rhi-api the layer's synchronisation validation at 1.4.363 tracks no
      shader access at all: none through a device address, which is every shader access to a
      buffer under rhi-api; none through a descriptor array, since it skips every binding of
      more than one descriptor; none through any descriptor unless
      `syncval_shader_accesses_heuristic` is set, which is off by default. Nor does it report a
      missing ownership transfer that a semaphore orders. Null's state rule and a readback are
      the proof for a buffer a shader uses (verification, the row on the layer and shader
      accesses).
    - The five chains of two transitions above, toward the present role, are clean, and the
      three image chains toward the compute queue. A chain is two calls only where its
      hand-off's queue is not its last use's: under MoltenVK, where present shares the graphics
      queue, the two buffer chains and the image chains toward compute are two, and a build that
      puts a frame's-end chain in one call is refused there (`state`); under KosmicKrisp, one
      queue, every chain is one.
    - A host write under a pending reader is what the reader reads, a wrong readback, and one
      after the frame's point is not; a host read or invalidate under a pending writer is
      refused (`pending`). Each test that makes the GPU lag checks that its point is not reached
      when it looks.
    - An encoder is reset only after its frame's point; a build that reclaims every encoder at
      once fails four tests where `rhi-vulkan` refuses the reset (`pending`,
      `VUID-vkResetCommandPool-commandPool-00040`).
    - Under several queues, a frame after one that ended on the compute queue waits for its
      point, clean under synchronisation validation; a build without that wait is refused by
      `rhi-vulkan` (`timeline`) in two tests. A torn frame, `[draw, compute, draw]` whose compute
      submit is refused for an undeclared slot while the frame before lags, is finished by the
      next: the frame timeline's values grow by one a frame, the torn point is reached while
      the next frame lags, so by the submit made in its place, which a build without that submit
      fails, and its encoders are held until it. Under one queue a frame is one submit and is
      never torn.
    - A depth transient of one pass orders two triangles as a CPU reference does over more than
      3,000 pixels: `Memoryless` under MoltenVK, and `Placed` in the plan's one block under
      KosmicKrisp, which reports no memoryless depth.
    - The cross-queue waits' cost, as host wall time, since rhi-api has no timestamp query, over
      six frames of a lagging pass on each queue with two frames in flight, in five runs under
      MoltenVK at one-minute loads of 2.3 to 3.3: compute alone 1,571 to 1,576 ms, graphics
      alone 1,574 to 1,578 ms, both on one graph 3,143 to 3,156 ms, and both on two graphs, one
      for each queue, that wait for nothing across queues, 3,155 to 3,162 ms, a ratio of 0.99 to
      1.00, each frame's lag checked. MoltenVK ran the two queues' work one after the other with
      no wait between them, so the cost is unpriced on the M1 and the figure discharges nothing.
      `reviewer-gpu` measured, at the device round's review, one lagging dispatch on each queue
      with no graph and no waits: 256 ms alone and 511 ms for both under MoltenVK, and under
      native Metal about 260 ms wall for both, the queues overlapping almost fully, and not at
      all when each encoder declared a shared buffer read-write. The serialisation is
      MoltenVK's, by a mechanism suspected and not shown (`encodeGPUAddressableBuffers` marks
      every buffer with a device address read-write in each encoder). The price is owed to a
      device that overlaps queues, the desktop's, and to `rhi-metal` (verification, the row on
      the waits' cost).
    - Two images placed at one offset of one block share every byte under MoltenVK's defaults,
      and under KosmicKrisp's (4,096 of 4,096 pixels; a placement of 16,512 bytes aligned to
      128), so an aliasing result on the M1 is evidence of aliasing.
    - A buffer moved into `HostRead` or out of it between two families: `rhi-vulkan` recorded
      the transfer into `HostRead` with the host stage in its acquire's destination, and the one
      out of it with the host stage in its release's source, which Vulkan forbids between two
      families (`VUID-VkBufferMemoryBarrier2-srcStageMask-03851`); null accepts both. The fix
      round fixes it in `rhi-vulkan`, in this branch: such a transfer is one release and one
      acquire, neither naming the host, the release out of `HostRead` with no source stage, the
      acquire into it with every command as its destination, and then, in a later call, a
      barrier on the acquiring family alone from every write to the host's read, which the unit
      test `the_hosts_barrier_follows_an_acquire_into_host_read_in_a_call_of_its_own` holds; on
      the M1's coherent memory a build without it passes the cases. It adds two contract cases
      to rhi-api's conformance suite, `transfer_into_host_read_is_read_back` and
      `transfer_out_of_host_read_is_copied`, skipped where compute shares the graphics queue,
      which a build without the fix fails by the layer's 03851; the suite has 185 cases, 157 of
      them contract cases. `rhi-vulkan`'s device tests then pass 160 and skip 45 under MoltenVK
      1.4.2, pass 147 and skip 57 under KosmicKrisp, and pass 142 and skip 57 under KosmicKrisp
      with GPU-assisted validation, none failing. The graph's tests end a readback on a queue
      other than its last user's, and move one out of `HostRead` on the other queue the next
      frame (verification, the row on a transfer into `HostRead`, closed with this merge).
    Not run here: lavapipe cannot run on the M1, so the `gpu (lavapipe)` job runs at the merge
    what is written to run on one queue (the frames, the five chains, the host accesses, the
    encoders, the depth transient, which it places, and the alias probe) and says the four
    several-queue tests are skipped. The desktop sitting runs the five chains toward a present
    family of its own and the several-queue path on a compute family without graphics, which no
    device in reach has.
  - *Left to later lanes from the device round.* A lane that leans on a clean validation run
    over shader accesses, BRIE's heap, CREAM's culling, FROTH's VFX and extract's scatter among
    them, takes a clean run as no evidence and proves its hazards by null's state rule and a
    readback. The waits' cost is the desktop sitting's and `rhi-metal`'s to price.
  It closes no verification row of the load-after-store setting or of a desktop's or
  `gpu-probe`'s. The crate gains `tracing` (a workspace dependency) and `lactose-rhi-null` as a
  dev-dependency, and `tests/spans.rs` is a test binary of its own, listed in
  `tools/xtask/ci-policy.toml`'s `[test_targets] separate`. The device round adds
  `lactose-rhi-vulkan` as a dev-dependency, the crate's `device` tests to `cargo xtask gpu`'s list
  and a nightly Miri entry of its recording tests (`--test integration -- recording::`, seeds
  0..4: 9 tests, 4 min 46 s in all at loads from 19.15 to 4.88 on the M1, and 5 to 9 minutes
  at loads of 19 to 44 in the lane's earlier runs; the whole crate under one seed took 14
  minutes on a loaded M1).

**D161. `lactose-renderer`'s facade: the writers append and the renderer resolves, kind by kind, a region of the ring is held until its frame's point, the scatter's rule is a function of the host, and the crate takes no lock** (§3, §5.3, §12.4, §12.5, `lactose-renderer`, `crates/render-graph/README.md`, `crates/rhi-api/README.md`, `crates/present-api/README.md`)
- Why: sections 5.3, 12.4 and 12.5 fix what the render side keeps, and the milestone 2 plan's
  decision 5.4 fixes the minimal renderer's scope. They leave open where the slot table changes
  and on which thread, what the writers share with the renderer, how the ring is kept from a
  frame in flight and what it does when it is full, what the scatter is told and where D157's
  base lives, how a failed frame is recovered from, and how a provider's passes reach the frame.
  The facade settles each for the lanes written against it: `renderer-impl`, `presentation`,
  `frame-design`, `frame-impl` and `slang`.
  - *The renderer is one value beside the graph, and a frame is six calls of it.* `Renderer`
    owns the ring, the instance buffer, the pipelines and the slot table. A frame is `open`, the
    writers, `prepare`, `declare`, `latch`, and `submitted` or `torn`; a frame that failed is
    followed by `open` as any other is. The caller owns the `RenderGraph` and the `FrameDecl`,
    imports its target, and compiles, records and submits; `declare` adds the scatter, the
    triangle pass and each provider's passes to the caller's declaration, and its borrow of the
    renderer ends with `RenderGraph::record`. `Renderer` is `Send + Sync + 'static`, and every
    call that changes it takes `&mut self` but `declare(&'f self)`, whose one change is one
    atomic word: the frame's extent, which is also the mark that the prepared frame is
    declared, stored with one compare-exchange from zero once the arguments are checked, so
    that of two `declare` calls exactly one succeeds. `latch` takes the extent from it. So the
    renderer waits in a world's resource or behind the `dyn` object `lactose-app` drives
    (decision 5.11). Rules out a renderer that owns
    the graph or submits, a trait in this crate that `lactose-app` must name, a system declared
    by this crate, and a frame the renderer drives.
  - *A slot is keyed by the kind of its instance's world and the instance's `StableKey`, and the
    table changes in `prepare` and `torn` alone.* A renderer shows at most one world of each
    kind: two of one kind would share its slots, and each one's full pass would free the other's
    instances. `prepare` applies the region's passes kind by kind, in the order of `WorldKind`'s
    variants (`Server`, `Client`, `Prediction`), and in begin order within a kind, which the
    program fixes: one sink per world begins and ends its passes in turn. At most one remote
    batch follows the `Client` passes, as a `Client` pass that is not full: the region's last,
    and only where it is whole, no note of a `Client` pass (a `begin`, an `end` or a removed
    key) lies after its opening, and the `Client` kind is not lost. A region left by a frame
    that did not prepare, or by a refused `prepare`, holds several frames' batches, and the
    others are left out, so that no batch is applied over the removals of a later frame's
    `Client` pass, nor, where a frame breaks its ordering and overlaps its `Client` pass and
    its batch, over that pass's, in either order of their beginnings; a lost `Client` kind
    applies none, since a loss has no place in the region to order it by. A batch that is
    not applied, whichever the reason, counts its written rows in `FrameStats::remote_rows`
    alone, and `dropped` counts only rows a writer could not write. In a pass, removed keys
    free their slots, rows of held instances keep theirs, a full pass then frees every slot of
    its kind it did not write, which is the reconciliation after a restore, a rollback or a
    load, and only then do new instances take the lowest free slot, in ascending key order. So
    a load that replaces a kind's key set needs no slots beyond `RendererDesc::instances`
    where no kind applied after it frees slots in the same frame; rows that a later kind's
    sweep would have made room for are unplaced and counted, and the next full pass places
    them. The table is a function of
    each kind's passes, each as its tick, its fullness, its removed keys and its set of rows,
    and of which kinds are lost, whichever kind's pass began first. Rules out a slot column in
    a world, a lookup by `EntityId`, a slot that follows an entity across a restore by its id, a
    slot number that depends on the chunk layout, the worker count, the order of `write`
    batches or which thread began first, a table changed on a writer's thread, and an older
    remote batch replayed over a newer removal. A key held under two kinds holds two
    slots: the prediction world's copy shadowing the replicated one is milestone 4's (decision
    5.5).
  - *The writers append, and the renderer resolves.* `ExtractSink`, the `InstanceSink` of D157,
    and `RemoteWriter` leave rows and notes in the open region: a row goes to the device through
    `Device::write_buffer` with its key and mesh beside it in the host's memory, and a note is a
    pass's `begin`, its `end` or a removed key. Nothing reaches the slot table or a submit
    before `prepare`. A `write` reserves its rows with one atomic addition, sends to the device
    the part of its reservation that lies in the region, makes one device call, waits for
    nothing, allocates nothing and never fails. Rules out a sink that allocates slots or takes a
    lock on extract's jobs, a concurrent map, a channel, any read of the ring on the host, and a
    resolve inside extract's measured pass: its cost is `prepare`'s, on the render side's job,
    and `renderer-impl` reports it as steering at 50,000 incremental rows, at a full pass of
    100,000 and at a load that replaces 100,000 keys, which `reviewer`'s round-1 model put at 18
    to 20 ms on one worker.
  - *What is shared is atomics, and the crate takes no lock.* The sinks and the renderer share
    one private state: a word that says which region is open, under which open generation, and
    how many passes are open on it, the generation in its high 32 bits, never zero, the
    region's index in the next 16 and the count in the low 16; each region's 64-bit cursor,
    which never wraps, and its
    counts, which saturate; what is left beside each row, its open generation among it; and a
    renderer-wide record of kinds lost and rows dropped while no region is open, which `prepare`
    takes with a swap and `open` never resets. Every such field is an atomic; a `StableKey` and
    an `AssetRef` go into words through public conversions, so the crate has no cell and no
    `unsafe`. A pass's `begin` and `prepare`'s sealing change the one word, so they cannot both
    succeed: `prepare` is refused while a pass is open, and a pass that begins after the sealing
    is lost. `open`'s store of the word is `Release`, which also orders the previous
    `prepare`'s reads of the region before the new use's writes; a `begin`'s compare-exchange
    is `Acquire` on success; a pass's `end`, and a sink's drop with a pass open, give back the
    count with a `Release` subtraction; every change of the word between `open`'s store and
    the sealing is a read-modify-write, so the sealing's `Acquire` compare-exchange reads every
    give-back; and a reservation is a `Relaxed` addition. `prepare` skips an entry of another
    generation, so an index a writer reserved and did not fill is never read as an earlier
    use's, and the entries start at a generation `open` never gives. A sink dropped with a pass
    open leaves the pass lost and, where its `begin` took a count, gives it back after the lost
    mark; only a pass whose `begin` took a count gives one back. The renderer's declared word is
    the one shared atomic outside that state, set with a `Relaxed` compare-exchange, since
    every other call reaches it through `&mut self`. The remote writer
    borrows the renderer mutably, so no `prepare` runs beside it, and its batch takes no count:
    a writer passed to `mem::forget` leaves a batch with no end note, which is left out whole
    and counted as any batch that is not applied.
    The frame orders two things: the `Client` world's pass ends before the frame's remote batch
    begins, and no pass is open during `prepare`. The only locks a call takes are a device
    backend's on its records (D158). Section 3 is not amended. Rules out a `Mutex`, an `RwLock`,
    a condition variable or a channel in this crate, and a wait of the crate's on the per-frame
    path. `renderer-impl` owes a loom model of the word and the cursors, through a `sync` shim
    behind the crate's own `loom` feature, with the crate in xtask's `LOOM_MODELS`, and Miri
    over the staging state's tests; an argument in place of the model is not enough.
  - *The ring is regions, one a frame, and the renderer never waits for one.*
    `RendererDesc::regions` regions, each buffers of its own: its rows, its frame's batch, the
    draw's arguments and a camera buffer. A region is free, open, sealed, or held until the
    point its frame was `submitted` with is reached, which `open` learns from
    `Device::timeline_value`. With none free `open` returns `Opened::Wait(point)` and the frame
    waits, off the frame-critical workers and outside extract's pass, where the cost tests of
    decisions 5.2 and 5.3 leave the wait out of their median. Each region is buffers of its own
    because null judges `unflushed` by buffer. Rules out a ring with one cursor that wraps under
    frames in flight, a wait in the sink or in `prepare`, a region opened before its frame's
    point is reached, and one camera buffer for every frame in flight.
  - *A full region drops and counts, and a pass whose notes did not fit loses its kind for the
    frame.* A row with no room, written with no region open or refused by the device is dropped
    and counted in the next `prepare`'s `FrameStats`, an extract pass's also by kind
    (`dropped_in`, as `unplaced_in` counts rows that found no free slot). A pass whose `begin`,
    `end` or removed key had no room, or that began with no region open, is lost: `prepare`
    applies nothing of its kind's passes, frees the kind's slots, forgets its bases and reports
    it (`lost`), and the frame brings a full pass of that kind's world about with
    `ExtractState::set_sink`, as it does for its dropped and unplaced rows. A remote batch with
    no room is left out whole and frees nothing, its written rows counted in `remote_rows` and
    those with no room in `dropped`, and a lost `Client` kind applies no batch;
    after a full or a lost `Client` pass in the same frame the remote instances are missing
    until the next frame's batch. Rules out a sink
    that blocks, fails or grows the ring, a pass applied in part, and an instance left drawn
    after its removal was lost.
  - *The row is the placement and one flag.* `StagingRow` is 48 bytes: D41's cell, offset and
    rotation, and `NO_INTERPOLATE`. The key and the mesh go to the slot table and never to the
    device. Decision 5.4's condition for moving the scatter to milestone 3 is not met: the
    scatter is specified from the row, a batch's entry and the instance record alone, and a
    later milestone's instance data is keyed by slot and reaches the GPU scene beside the ring.
    `StagingRow` is final; `InstanceRecord`, the instance buffer's layout, is milestone 2's,
    and milestone 3's GPU scene may change it, with the scatter's rule and the scatter and
    vertex shaders in the same change. Rules out a row that carries a slot, a key or a mesh,
    and a staging format milestone 3 rewrites.
  - *The scatter's rule is a function of the host, and a dispatch names each slot once.*
    `InstanceRecord::scatter` and `free` are the rule and the shader is their transcription;
    `InstanceRecord::drawn`, `CellTransform::apply` and `CameraData::clip` are the vertex
    stage's. A record is 128 bytes: the previous placement, the current one, D157's base and a
    `LIVE` flag. The base lives on the device: `prepare` decides on the host, for each entry,
    whether the write is its instance's first of the tick (`TAKE_BASE`) and whether a base
    counts (`HAS_BASE`), by present-api's lazy form with its count of drops, and the scatter
    carries it out. The builder makes one run of entries for each applied pass, resolves two
    rows of one instance to the later row and counts the other, and asserts in every build that
    no run names a slot twice; a run is split into dispatches at
    `min(compute_groups[0], u32::MAX / 64) * 64` entries, computed in `u64`, since the product
    alone overflows `u32` under MoltenVK and on a desktop. The workgroup size, 64, is the
    cook's to hold, and `CookedShader` carries it as `workgroup` since the format's version 2
    (rhi-api's ask (c); D158's addendum of lane `shader-format`), so `Renderer::new` refuses
    another. Rules out a host copy of every
    placement, a scatter that resolves duplicates on the device, an order between two entries
    of one dispatch, and an assertion a release build drops.
  - *The triangle pass is one indexed indirect draw of every slot below the table's extent.*
    One built-in triangle, `SV_VulkanInstanceID` as the slot, a record without `LIVE` placed at
    `(2, 2, 2, 1)`, outside the clip volume, a transient `Depth32Float` and a palette colour by
    slot. Cells are subtracted as `uint` and reinterpreted as `int` before anything becomes a
    float, since a signed overflow is undefined in MSL. Every buffer is reached through an
    address in a 32-byte push block, the fragment stage's being 0 or 32 bytes, with no heap.
    Each push block is an entry-point `uniform` parameter, which Slang places at Metal buffer
    index 0 whatever else the module declares, and the cook refuses a block at another index;
    a block declared as a module global takes its place among the globals. Each placement is
    declared as arrays of 4-byte scalars, and no vector or matrix member sits at an offset its
    standard alignment does not allow (the camera's column-major `float4x4` at 0 and `int3` at
    64), valid under Vulkan's standard layout with no `scalarBlockLayout`; and the cell size is
    the
    vertex stage's one specialisation constant, which the host sets from
    `RenderPosition::CELL_SIZE`. Each pass declares its buffers one by one. The draw, the camera
    and the instance buffer are declared only where the table's extent is above zero, the
    instance buffer also in a frame with a scatter, which keeps the scatter on the graphics
    queue, and the rows only where an entry is not `FREE`, so that null refuses no frame for
    reading what nothing wrote. The instance buffer is imported from `ShaderRead`, the state
    every frame leaves it in, and from `Undefined` only in the renderer's first frame and the
    first after `torn`. `declare` refuses an extent beyond `Capabilities::viewport_extent`.
    Rules out culling, a draw for each instance, a capability beyond rhi-api's required set,
    and a cell size written in two places.
  - *The camera is one statement and the latch one call.* `CameraData::orbit` computes the
    buffer's 80 bytes from the pivot, the yaw, the pitch, the boom, the projection and the
    extent, in section 5.3's world frame. `latch` reads `LatestSample` once, inside the call,
    and writes the camera buffer of the frame's region, between `record` and `submit` (D160),
    at the frame's one extent, the `FrameView::extent` `declare` stored: `CameraLatch` carries
    no extent, and `latch` refuses a frame that was not declared. Rules out a latch that gates
    a submit or waits for a device, a camera a recorder reads, one camera buffer that two
    frames share, an aspect ratio that is not the viewport's, a second extent for one frame,
    and the boom's recheck at the latch (decision 5.4).
  - *Pipelines are made in `new`, from shaders the caller decoded.* `Renderer::new` holds each
    `CookedShader`'s reflection to the interface as far as the format carries it, and refuses a
    mismatch by name, the scatter's workgroup size among it since the format's version 2
    (D158's addendum of lane `shader-format`). The renderer opens no
    file: the cache file is the client binary's, written from `Device::pipeline_cache` once
    `new` has returned. `RendererDesc::shaders: None` makes a renderer that stages and prepares
    and declares nothing, which the cost tests are made with. Rules out a pipeline made in a
    frame, the renderer naming `lactose-asset` or a path, and a second type for the cost tests.
  - *A torn frame gives up the instance buffer and nothing else.* Of the renderer's buffers a
    submit writes the instance buffer alone. `torn` frees every slot and forgets every base,
    the next batch begins by freeing every record a slot was ever given, and the next frame
    declared imports the instance buffer from `Undefined`; the instances return as extract's
    full passes and the remote batch write them. The torn frame's region is held until the
    point of the next `submitted`, since the graph signals a torn frame's point with its next
    submit (D160); where only torn frames hold the regions, `open` returns
    `Opened::Unsubmitted` and the caller submits a frame with no pass. Rules out a host copy of
    the instance buffer, a torn batch run again, a region freed with no point, and a record a
    torn frame left being drawn.
  - *A provider declares after the renderer, into the caller's declaration.*
    `RenderFeature::declare` is given the `FrameDecl` and a `FeatureView` of the target, the
    depth, the camera buffer and the extent, in registration order. `FeatureView::new` builds
    one, so that a provider tests its `declare` on null with no renderer, and a later milestone
    that adds a field keeps it. Module `graph` re-exports what a provider names from
    `lactose-render-graph`, since `crate-tiers.toml` gives `lactose-terrain` and
    `lactose-debug-ui` this crate and not that one. Rules out a provider that writes the camera
    or the instance buffer, a registry in a foundation crate, and an exception added to
    `crate-tiers.toml` by this merge.
  - *The drop waits for the last point it was told, but while the thread unwinds.* It then
    destroys what it made; a destroy the device refuses under a pending submit is logged under
    `cheddar` and the object is leaked. The renderer is dropped after the graph that submitted
    its frames, off the frame-critical workers. Rules out a drop that waits while the thread
    unwinds, and one that destroys under a pending submit.
  - *The crate is outside the determinism boundary and declares nothing a world registers.* It
    has no component, resource, system or applier, and nothing it reports is fed into a world.
    Three things depend on how `write` batches fell, and each is counted: which rows a full
    region drops, which kind is lost when a region has no room, and which of two duplicate rows
    is kept. Rules out a system inside the boundary that names the crate, and a slot or a flag
    that depends on a thread or on the order a hash map iterates in.
- Driven by: architecture sections 3, 5.1, 5.3, 12.1 to 12.5, 13, 20 and 21; the milestone 2
  plan's rows `renderer`, `renderer-impl`, `presentation`, `frame-design`, `frame-impl`, `slang`,
  `extract-50k` and `remote-upload-5k` and decisions 5.1, 5.2, 5.3, 5.4, 5.5, 5.11, 5.13, 5.14
  and 5.18; `crates/present-api/README.md` (D157), "What a pass gives the sink", "What the sink
  keeps" and "Full and incremental passes"; `crates/render-graph/README.md` (D160),
  "Declaring", "Imports", "Queues", "Submission" and "Errors and drops";
  `crates/rhi-api/README.md` (D158), "Threads", "States", "Buffers and host access",
  "Timelines", "Pipelines and the cooked shader format", "The pipeline cache" and "Handles and
  lifetimes"; the two spike results of milestone 2; the facade's three round-1 and three
  round-2 reviews; D41,
  D43, D48, D49, D136, D150 and D153.
- Replaced: section 12.4's "keyed by `StableKey`", where it is read as the key alone, and its
  "freed from the structural change log", where it is read as the renderer reading the log;
  this merge amends the sentence. Nothing of D157, D158 or D160 is replaced.
- Addendum (lane `renderer-impl`, 2026-11-24; round one, the null half): *implemented and
  proved on null, with no public signature changed.* Every `todo!()` of the facade is written;
  the crate README's proof table runs on null where its row needs no shader to run, each line
  failed by the build the table names, and the device rows are left to the device round.
  What the README left to the implementation is settled so:
  - *The base rule is a count of each kind's ticks.* Each kind keeps the tick of its last
    applied pass and an epoch that a `begin` of another tick advances; a `begin` of an earlier
    tick also marks the epoch dropped. A slot keeps the epoch it was given in and the epoch its
    base was last taken in. An entry of a world pass is `0` in a dropped epoch or on a slot
    given in this epoch, `HAS_BASE` where the base was taken in this epoch, and
    `TAKE_BASE | HAS_BASE` otherwise, which takes it; a remote entry is `0`. A lost kind and a
    torn frame forget the kind's last tick, so its next `begin` is compared with none. This is
    the eager sink of present-api's proof row, kept per slot in place of per key, and its
    sixteen sequences hold it: a build that sets `HAS_BASE` in a dropped tick, or takes the
    base at every write, fails them (`tests/sequences.rs`).
  - *A pass applies in four steps:* its removed keys, its rows of held instances in ascending
    key order, a full pass's sweep of the kind's held slots it did not write, then its new
    instances in ascending key order, each at the lowest free slot. A slot freed and given
    again in one pass takes the new instance's entry alone. Each slot carries the run numbers
    of its last write, free, gift and naming, so a run's checks are by stamp and not by set,
    and `close_run` asserts that a run names each slot once before it splits the run into
    dispatches. Of a pass's or batch's rows that name one instance, sorted by key and then by
    region index, the last is kept.
  - *A pass with no region open marks the renderer-wide record,* which `prepare` takes with a
    swap after its sealing. A mark made between the sealing's compare-exchange and the swap is
    reported by that `prepare`, one early, as the README allows; the loom models accept the
    loss in either sealing and hold that it is reported by exactly one. The record keeps each
    kind's dropped rows and the rows with no kind, and no total: `FrameStats::dropped` is
    their sum as the sealing takes them, so no frame's `dropped_in` exceeds its `dropped`,
    though the lost bit may come a frame before its rows (fix round 1; a total kept apart,
    taken between two of a writer's additions, failed the loom model that holds it), and
    never after them: the swap takes the rows first and the lost kinds last, a kind's rows
    added with `Release` and swapped with `Acquire` (fix round 2;
    `a_kinds_rows_are_never_taken_before_its_loss`, which fails with the loss swapped first).
  - *A tick is earlier than the last by present-api's `tick_before`:* the wrapping
    difference from the last is at least 2^31, so a tick exactly 2^31 back is earlier and
    drops the bases (fix round 1; `model::a_resync_exactly_half_the_ring_back_drops_the_bases`).
  - *The frame's declaration names what its batch reads.* The instance buffer is imported from
    `Undefined` while it is fresh, at the first frame and after a torn frame forgot every slot,
    and from `ShaderRead` after; the region's entries only when the batch has one, its rows only
    when an entry reads a row, and the draw's vertices, indices and arguments only when the
    table's extent is above zero. So no first frame reads what no submit wrote, and a build that
    declares the instance buffer or the rows in every frame is refused by null
    (`undefined-read`). A frame of a renderer made with shaders that was opened, prepared
    and not declared, and that `submitted` is called on, forgets its slots as a torn frame
    does, so the instance buffer
    is fresh again: no submit of the frame wrote what its batch applied.
  - *`Renderer::new` refuses a description whose batch bound is past `u32::MAX`,* with
    `InvalidData`, before it makes a buffer (fix round 1; fix round 2's
    `graph::new_refuses_a_batch_bound_past_u32_max_first`). `instances + 2 * rows` bounds a
    batch, and `BatchRange` names an entry by a `u32`. Round one let such a description through
    on the reasoning that its batch needs regions of 2^31 rows, which no device makes; that was
    wrong: `instances` near 2^32 with a few rows reaches the bound after a torn frame, whose
    run frees every slot index ever given, and the batch's check was a panic, which aborts a
    binary, not a refusal of the frame. With the refusal at `new` the check is an assertion
    that cannot fail.
- Addendum (lane `renderer-impl`, 2026-11-24; the device round): *proved on the M1's two
  Vulkan drivers, with no public signature changed.* What it settled:
  - *The shaders.* `shaders/modules/lactose/renderer.slang` declares the records as the crate
    README's "Records" table gives them, and `shaders/renderer/scatter.slang` and
    `triangle.slang` transcribe `InstanceRecord::scatter` and `free`, and `drawn`,
    `CellTransform::apply` and `CameraData::clip`. Each push block is an entry-point `uniform`
    parameter: the cooked MSL of the scatter and of the vertex stage takes it at
    `[[buffer(0)]]`, and the fragment stage's SPIR-V has no `PushConstant` variable and its
    MSL no buffer argument. The cells are subtracted as `uint`, reinterpreted as `int`, then
    converted. Every access through a physical-storage-buffer pointer in the cooked SPIR-V is
    `Aligned 4`, and the cooked MSL's entry is three scalar `uint`s, so a dispatch's entries
    pointer, `first * 12`, is never claimed more aligned than it is.
  - *The device tests* are the `device` module of the `integration` binary, one
    `DEVICE_TESTS` entry. Each reads the instance buffer back through a copy pass into a
    `Readback` buffer that it invalidates before the read, and compares each image with a
    reference computed on the CPU at decision 5.1's quarter-pixel margin, the three counts
    printed and none wrong. A frame is held in flight two ways, behind a gate on its
    target's import that the host signals after the later frame's writes, and behind a
    dispatch of about a second at its head (the conformance suite's `store.slang`); the
    tests of the ring and of the camera run both.
  - *The proof table, amended* (`reviewer-gpu`'s round-1 list): a row for the scatter's
    dispatches, a batch of two runs whose records are each the host's rule, failed by four
    builds the null half could not fail (the entries read from the batch's first, a count
    of one too many, the groups rounded down, no rows address); row 12's failing build is
    one that ignores `LIVE`, with `(0, 0, 0, 0)` kept as the reason for `(2, 2, 2, 1)`, and
    one that draws `live` instances, not `extent`; row 13's, one that pushes a fraction of
    1. Row 8's two rows of an instance are 2^15 apart in the region: the builder sorts a
    pass's rows by key, so a batch that kept both would hold them in adjacent entries, and
    the build without the resolution, which has no use for the sort, keeps region order.
  - *The barrier mutations* (`reviewer-gpu`'s G5): the barrier between two dispatches of the
    scatter is the one that matters, and its test is 65,536 slots freed by one run and given
    by the next. Dropped in a scratch copy of `lactose-rhi-vulkan`'s encoder, with one
    invocation in 64 of the scatter's `FREE` path spinning 2^22 rounds, it fails that test
    under KosmicKrisp in four runs of four, at a slot above 50,000 each time, and the lag
    with the barrier kept passes it in four of four; without the lag it passes, and under
    MoltenVK, whose serial compute encoder orders the dispatches, it passes with the lag.
    No shipped shader lags, so `cargo xtask gpu` cannot fail the mutation by itself.
    Dropping the scatter-to-vertex transition or the one across frames leaves other
    imports' transitions from `Undefined` before the same pass, full execution
    dependencies. Across frames that is all a write after a read needs, so that mutation is
    correct by the specification; the scatter-to-vertex one drops the memory dependency on
    the instance buffer alone, which desktop drivers carry out as a global cache operation,
    so its survival would not show the barrier unneeded. The script for the three is left
    for the desktop.

**D162. The shown frame in `lactose-app`: two traits of its own over `-api` types, extract after the frame before is taken back, the frame's job one closure run as a job on all the frame-critical workers but one, three states and a frame that waits for the frame before until a margin before the next tick's deadline and defers past it, two targets with at most one present call a frame and no worker behind a present, the timer root the pacer and, on two frame-critical workers or more, no tick behind the render side, and no lock of its own** (§3, §5.1, §5.3, §8.1, §8.3, §9.7, §11, §16, §19, `lactose-app`, `lactose-task`, `game-sim`, `crates/present-api/README.md`, `crates/rhi-api/README.md`, `crates/platform/README.md`, `crates/render-graph/README.md`, `crates/renderer/README.md`, `crates/task/README.md`)
- Why: section 5.3 fixes the tick at 60 Hz from the timer root, extract as exclusive, the overlap of
  a frame's record with the next ticks, and a present thread that holds no frame. The milestone 2
  plan's decisions 5.1, 5.5, 5.6, 5.11, 5.16 and 5.18 fix the local world, the presentation
  schedule, the offscreen targets, the `-api` boundary, the reservation and where what a world
  registers is declared. D157 to D161 each left the frame a list: when the reader acquires and what
  a paused one receives, which image the present thread holds between its presents, where the frame
  waits for a region, what it does with a frame's counts, whether extract may begin before the
  submit, how `lactose-app` reaches the calls, the order of drops, and whether pacing needs a
  display's refresh. The facade settles each for the lanes written against it: `frame-impl`,
  `presentation`, `swapchain` and `measure-m2`. It amends D131's surface by adding to it: the module
  `shown`, `WorldConfig::shown()`, `Source::Render` and `ErrorPolicy::MILESTONE_2`. It changes no
  function and no field D131 fixed, and one type, by adding to it: `Source`, an enum that is not
  `#[non_exhaustive]`, gains the variant `Render`, so a `match` that names every variant gains an
  arm, and none is written outside `lactose-app`. `crates/app/README.md` is the contract: it marks
  the shown frame a facade, and its three sentences that had `app-client` arrive at milestone 4 now
  have it arrive at milestone 2, with a local world that is shown.
  - *A shown world is a `Server` world and a render side, built by `build_server`'s path.*
    `build_shown` takes `build_server`'s arguments, a `Box<dyn RenderSide>` and the present thread's
    lane, and adds three installs and nothing else: the `lactose-sim` builder option that leaves the
    world's presentation events for the frame, the snapshot channel's writing half, and the render
    side's sink. `Shown` owns the `Server` and the render side; every run takes it by value and
    hands it back, as a `Server`'s runs do, and `server` and `server_mut` lend what a `Server`
    offers by reference. `lactose-present-api`'s registration joins `lactose-app`'s engine lists for
    every kind with `frame-impl`: a world with no output installed runs extract's pass and writes
    nothing, so the headless world and the shown one are one registration. Rules out a second
    assembly path for the local world (decision 5.1), a world kind for a world that is shown, a
    render side that a world's registration names, and a `Server` taken apart to be drawn.
  - *`lactose-app` declares the two traits it drives, over `-api` types.* `RenderSide`
    (`present_queue`, `open`, `sink`, `present`, `draw`, `submit`) and `PresentSide` (`present`,
    `close`) are `lactose-app`'s, and name types of `lactose-rhi-api`, `lactose-present-api`,
    `lactose-ecs` and `lactose-task` alone. The binary implements both, over the graph, the renderer
    and the presentation schedule and over the swapchain, and hands them over as `dyn` objects,
    which is D64's wiring. Decision 5.11's "through `-api` traits" is read as traits over `-api`
    types. Neither `-api` crate can hold them, because each trait names types of both: a
    `PresentFrame` and an `InstanceSink` beside a `TimelinePoint`, an `Extent` and an `ImageHandle`.
    An edge from `lactose-present-api` to `lactose-rhi-api` would put the device's interface under
    every boundary crate that names the former, which `[boundary_internal]` lets any of them do; the
    other edge would put the ECS and the simulation under every device backend. A `dyn` call is made
    a constant number of times a frame, beside the sink's one a chunk, so nothing criterion 4 reads
    crosses for each row. `RenderSide` is `Any`, so a binary takes its own object back as its own
    type after `stop`, and `Send` is all it is asked: the object is moved between one owner at a
    time and never shared, so an implementor may hold a `Cell` and needs no lock. Rules out a third
    `-api` crate for one caller and one implementor, a `Shown` generic over its render side, a trait
    of `lactose-renderer` or `lactose-render-graph` that `lactose-app` names, a feature of
    `lactose-app` that turns backend edges on, a `Sync` bound on an object nothing shares, and a
    call across the boundary for each row.
  - *A frame is the ticks, the wait for the frame before, the state, the passes and a render task,
    in that order.* `Shown::frame` runs `Server::frame`'s first half, the ticks; awaits the render
    task in flight up to the frame's limit, and takes back what it owned if it resolves by then;
    decides the frame's state; and, unless the frame waits, changes the sink where one is owed, runs
    `Simulation::run_passes` once, takes the gathered frame and the world's presentation events,
    publishes, spawns the render task on a frame-critical worker and resolves without awaiting it.
    The limit is the next tick's deadline, which the pacer gave with the ticks
    (`TickBudget::next_deadline`), less `JOIN_MARGIN`, 2 ms. The await is raced with
    `Executor::sleep_until(limit)`, the task polled first at each wake. A frame whose limit has
    passed when its ticks are done, which is every frame that is behind, polls the task once and,
    where it has not resolved, is busy at once with the task still held: `Sleep::poll` answers a
    passed deadline before it registers a timer. A frame that reaches its limit with the render task
    unresolved is busy: it has run its ticks, and it defers its passes as a frame that waits for a
    region does, publishes nothing, starts no render task and reports `Rendered::Busy`, which
    `ShownStats::busy` counts. So the frame waits for the render side no later than its limit, short
    of the bound the bullet on the three states gives. That the wake at the limit comes on time is
    the executor's to give, by the width of the bullet on the frame's job. The frame reads no clock
    and asks for no deadline of its own: the next tick's deadline and a timed wake are all a redraw
    as soon as the task resolves needs. What wakes the driving task from the wait is the render
    task's join slot or the executor's timer, which a frame-critical worker fires when it looks for
    work, or else the keeper, the one sleeping worker parked until the earliest deadline. That is
    the wake the root's own sleep to the tick's deadline has, exposed as that sleep is, since while
    every frame-critical worker is inside a job no timer fires; and the wait makes the exposure
    greater, a limit falling inside the record of the frame before, and a frame drawn in the middle
    of a period running its record across the next deadline. `reviewer-concurrency` measured it in
    the review of this decision's fourth draft, on `lactose-task` as it is, with four frame-critical
    workers and a stand-in record of 17.5 ms whose fan-out fills them (a debug build, load averages
    of 10 to 16): the ticks started 13.3 to 13.7 ms late at P99 with the wait and 4.5 to 10.1 ms
    with the look, and the limit's own wake came 7.07 ms late at the median inside a fan-out of four
    children of 10 ms, where with a worker idle it came 0.005 ms late. So the frame's job and what
    it forks leave one frame-critical worker out, which fires the timers, is the keeper while it
    sleeps and runs the root. The `now` a caller passes is the executor's clock, `Instant::now()`
    read just before the call: the limit is in that `now`'s time base and `Sleep` compares it with
    the clock. One `Sleep` serves the wait, so a period whose render task is still in flight when
    the ticks are done has two timers, the frame's and then the root's, and every other period the
    root's alone. The margin is what the frame may still need after its limit, in two parts. A timed
    wake may be late by what D144 allows one on Windows, 1 ms, where the laptop measured 503 to 863
    µs at P99; D156 allows 50 µs on macOS. That is the keeper's wake with a worker idle to keep it,
    which the width gives; the margin does not cover a wake kept behind jobs, and a larger margin
    lowers such a lateness only by what it adds. And the task is polled first, so a late wake that
    finds it resolved is followed by the passes, which criterion 4 holds to 1 ms at 50,000 dirty
    rows. It is a constant, as `RECORD_RESERVATION` is, and a follow-up commit changes it and
    nothing else if `frame-pace` shows it wrong. The render task runs the frame's job (one
    `SnapshotReader::acquire`, `RenderSide::present`, and `RenderSide::draw` where the frame draws);
    then, where the present role shares the graphics queue, the await of the present call in flight;
    then `RenderSide::submit`, from its own poll, which is the latch and the submit with nothing of
    `lactose-app`'s between them; then the present protocol's one decision. The overlap of section
    5.3 is that task beside the ticks of the frames that begin while it runs, and it is the only
    overlap. Extract is exclusive by order and by no lock: one task owns the `Simulation` and awaits
    each of its runs, and a pass starts only after the last render task was taken back, resolved, so
    no frame reads the snapshot buffer or the ring region a pass is writing (criterion 3(a)).
    Extract of the next frame therefore begins only after this frame is submitted, though
    `lactose-renderer` allows it from `prepare` on: the render side is one object with one owner at
    a time, and a pass beside `record` would write through the sink while the rest of the object is
    lent to recording jobs. The order's cost is pictures: while a record outlasts a tick period, or
    on a shared queue a submit is held for a present call, the frame that begins draws as soon as
    the task resolves and is busy if its limit comes first. So a record a little over the period
    costs a picture now and then, each frame drawing a little later in its period until one meets
    its limit. `reviewer-gpu` ran the order on MoltenVK with a queue of its own and a margin of 2
    ms, ten seconds a run, in the review of this decision's third draft: a record of 17 ms showed
    56.8 pictures a second, one of 18 ms 53.7 and one of 20 ms 48.4, and 56.7, 53.7 and 48.2 run
    again as the wait is written; `reviewer`'s model gives 56.7, 53.4 and 48.0 at the margin of 2
    ms. Every tick of those runs started within half a millisecond of its deadline at P99, by the
    probe's own timed wake and not the executor's keeper, so they say nothing of a record whose jobs
    fill the workers. Two variants were weighed. A plain look, one poll after the ticks and no wait,
    was the third draft. It needs no timed wake and no margin, and a tick is late for it by less,
    its record reaching the next deadline only by what it overruns the period, but it draws only at
    a tick's deadline, so the same records cost every second picture on either queue layout, 30.0 a
    second in each of those runs. It is not taken. It remains as what a frame does once its limit
    has passed, and as what every frame does on an executor of one frame-critical worker, which has
    no worker to keep a limit: in `reviewer-concurrency`'s run there the limit won none of 100 waits
    and the wait was a join, 301 of 600 frames drawing past their limit and their passes overrunning
    the next deadline 278 times, by up to 15.9 ms, against 26 times by 0.79 ms at most for the look,
    at the same 54.3 pictures a second. On one worker a tick whose deadline falls inside the
    record's job waits for the job under either form, and the pacing this decision states is for two
    frame-critical workers or more. A join that waited with no limit was the second draft, and is
    withdrawn: it showed 56.9, 53.8 and 48.6 pictures a second and started its ticks 17.5 to 20.4 ms
    late at P99, and with the hold of the bullet on the targets it slowed the world's time whenever
    a present call outlasted `CATCH_UP_CAP` periods: `reviewer`'s model ran 4 ticks a second through
    present calls of one second, against 60. That is against section 5.1, "neither slows time", and
    section 9.7, "Server time is never slowed". The wait moves no invariant: it changes when a frame
    decides and never what it may decide, and a busy frame does only what a waiting frame did. No
    pass runs while a method of the render side is in flight, since the wait ends with the task
    taken back resolved, before the passes, or with the task untouched and no pass run. Publications
    and acquires alternate. The structural log and the events are read within `log_retention` ticks,
    by the one count that bounds a wait for a region, and no tick runs during the wait, so the count
    a frame decides on is what it was when its ticks ended. And nothing hashed depends on the wait,
    the ticks a frame runs being fixed before it begins. What the wait costs is in the picture: a
    frame that waited draws at the `FrameTime` it was given, so its world is older than its fraction
    says by the wait, a period less the margin at most; its camera is not, the latch being taken at
    the submit. Rules out a pass beside a record, a render side shared between the driving task and
    a recording job, a lock that makes extract exclusive, a tick that waits for a record or for a
    present call within the bound where a second frame-critical worker exists, a wake at the limit
    left to a worker inside the record, a frame that awaits its own record before the next tick, a
    wait for the frame before that outlasts the next tick's deadline, and a deadline or a clock of
    the frame's own.
  - *`Shown::step` is the step-driven form, and neither form reads a clock.* `step` is for the
    fixed-frame mode of decision 5.1, a recorded test and a replayed log: the join of a frame in
    flight, `Server::step`, the state, the passes, the render task, and that task's join before it
    resolves, at the caller's `FrameTime` and extent. It awaits with no limit wherever the paced
    form awaits up to its own, and asks the executor for no timer, so a step is never busy and
    `Rendered::Busy` is the paced form's alone; on a shared queue its render task holds its submit
    and drops a held frame as a paced frame's does, and its frame is shed by the same decision. Its
    graph runs and its jobs start in a fixed order, so a replayed log follows them,
    `Executor::run_job` being recorded as a run of one node; an await of a present call starts no
    run and moves none. The paced form interleaves a render task with the next ticks by wall time
    and is not replayable, as `Headless::run` is not. The paced form's `FrameTime::fraction` is `1 −
    (next_deadline − now) / period`, clamped to `[0, 1]` and one while the world is paused, from the
    pacer after the frame's poll; `now` is the caller's. The fraction is the weight of the pair's
    newer state over the whole pair, whatever its two ticks are: `lactose-renderer` draws `p + (c -
    p) * fraction`, `lactose-presentation` interpolates by the same weight, and nothing rescales it
    for a pair that spans several ticks. Rules out a clock read inside the frame, a fixed-frame mode
    driven through the paced form, a step that defers, and a fraction the render side computes from
    a clock of its own.
  - *The frame's job is one closure run as a job, on all the frame-critical workers but one, by a
    primitive asked of `lactose-task`.* `open`, `present` and `draw` take a `JobContext`, since the
    graph's `record` and the presentation schedule fork from one, and the task that calls them is in
    no job. The frame gets one from `Executor::run_job(job) -> JobRun<R>`, with `F: FnOnce(&mut
    JobContext<'_>) -> R + Send + 'static` and `R: Send + 'static`, where `JobRun<R>` is a future of
    `Result<R>`: the closure is queued at the call and run once, as one job on a frame-critical
    worker, never inside the call, and the future resolves to what it returned. Where a task on a
    frame-critical worker calls it, the job may run on that worker once the task's poll has
    returned, or on another that takes it sooner. The task moves the render side, the snapshot's
    reading half and what it asks into the closure and takes them back in its value. So the frame
    holds the render side and a `JobContext` together with no lock, no `Sync` bound, no world and no
    system, and nothing a world registers is declared for the frame in any crate (D152, decision
    5.18). In `lactose-task`'s model the primitive is a graph run of one node with one unit, less
    `GraphNode`'s `&self` and `Sync`, which make an owner that moves its state in and out take a
    lock or write `unsafe`. The job has its own `JobContext`, scratch and abort guard, and may open
    scopes one after another. It is taken only by a frame-critical worker that holds a run permit,
    so while `block_in_place` holds the gate it runs within the reservation or waits, and a job
    parked on its own scope's latch holds no permit. The jobs the primitive starts, and the children
    their scopes fork, occupy `Executor::run_job_width()` frame-critical workers at most at any
    moment: the count of them less one, and one where there is one. A worker is occupied from the
    moment it takes such a job until the closure returns, and for as long as it runs such a job's
    child. With two frame-critical workers or more, one is therefore always in no such job: it takes
    graph jobs and tasks as today, fires the due timers and is the keeper while it sleeps, so a
    timed wake is late by the keeper's wake, or by what is left of a job or a poll that is not the
    frame's job's. The width is a count beside the run permit and not the gate, which counts every
    kind of work: a worker without a permit polls no task, so a gate closed at the width would have
    the keeper fire the timer on time and the root it woke wait for a permit behind the record's
    children. `RECORD_RESERVATION` leaves the record a worker while the physics step blocks; the
    width leaves the ticks and the timers one while the record runs. It parks nobody, is scheduling
    and nothing else, and has no knob. Its cost is the record's throughput: a fan-out that would
    fill W workers takes W/(W − 1) as long. That is with a worker that has a scope of such work open
    running that scope's children itself, under the place it holds, parking only when none is left
    to start and looking for them again after every wake before it parks again, which the opener's
    loop as it is does not do: an opener that parked beside its children would cost a second worker,
    W/(W − 2), 31.5 ms for the stand-in's record where it is 22.2 ms, and on two workers, where its
    place is the whole width, the job would never return. The stand-in record of the bullet on the
    frame's order, 17.5 ms, becomes 22.2 ms where its fan-out is cut for three workers and 31.5 ms
    where it stays four children, 45 and 32 pictures a second at most where it drew 49.5 to 50.6
    with its ticks 13.3 to 13.7 ms late at P99. A record that leaves a worker idle of itself pays
    nothing, 54.7 to 54.8 pictures a second in the same review with its ticks 0.013 ms late at the
    median, and nor does one that fits its period on one worker fewer; the binary makes its graph
    with `GraphDesc::jobs` no greater than the width. `reviewer-concurrency` ran the stand-in cut by
    hand so that one worker stayed out, on `lactose-task` as it is, in the review of this decision's
    fifth draft: on four workers the record took 21.73 ms and the frame drew 43.6 pictures a second,
    its ticks 0.001 to 0.004 ms late at the median, where with every worker in the record it drew
    54.7 to 55.0 with its ticks 13.6 to 13.9 ms late at P99; uncut it drew 30.0. Nothing implements
    the width, so what its mechanism costs is unmeasured, and the stand-in is not the renderer's
    record, whose recording jobs no run has timed: the lane that makes the width records the
    lateness of a timed wake inside a fan-out that fills it, and `frame-pace` reads each tick's
    lateness beside the record's greatest width, the most frame-critical workers inside the frame's
    job at one moment. Three other answers were weighed. Timers fired inside a long job: a root
    woken between a range's units would wait on the firing worker's deque behind its share, and
    running it inline would nest a scope. A width the render side keeps for itself: a parked opener
    fires no timer, so it costs two workers, and nothing checks it. Recording jobs bounded near a
    millisecond, which measured as good as a free worker: a recording job is a run of passes the
    plan cuts and a recorder is one call of the binary's, so neither `lactose-app` nor
    `lactose-task` can bound one. The job is never split; a worker that takes it while the gate is
    closed puts it back unstarted, as the rest of a range is put back; and it has no `finalize`.
    `JobRun` resolves `Ok` once the closure and every scope it opened have returned, and `Cancelled`
    only when shutdown began before the job started, the closure then dropped unrun; a job that
    started finishes and hands its value back, shutdown or not, which is a rule a graph run of one
    node does not have; and dropping `JobRun` cancels nothing. That is section 5.1's "Resolution
    means quiescent" for a job. The lane that makes the primitive adds `JobRun` to that sentence's
    futures, an amendment of its own merge, and holds the race the rule turns on in a loom model
    through the shipped functions: a worker taking the job against shutdown beginning, the future
    `Ok` or `Cancelled` and never both, the closure run or dropped exactly once, and `Ok` only after
    every scope it opened has closed. Further models hold the width, in three configurations: a
    width of one; a width of two with two such jobs in flight, on three workers, so that a worker
    which holds no place tries to raise the count; and a width of two with one such job on three
    workers whose scope forks a range, the worker that puts a half of it back held until that half
    has run, so that a half left queued beside a parked opener is a deadlock the model reports. They
    hold the count never above it; an entry queued while the count is below it taken, and one queued
    while the count is at it taken once the count is lowered, with no wake-up lost in either; no
    child left queued while its opener is parked; and no worker inside one such job running another
    scope's entry or another such job. That lane's merge amends section 5.1 for the width in two
    places, whatever way it keeps it: the split bullet of "Scheduling mechanics" and, for how the
    opener of such a job finds its children, "Fork-join inside a job only". One allocation a call is
    that lane's target, which an entry of its own can meet and a graph run of one node does not, and
    its locks are at most a graph run's: the run registry at its start and its end, and the
    completion slot at its start, at its end and at each poll. It runs untagged as a graph job does,
    and is in an execution log as the one job of a run of one node, so a replay follows it. It may
    not be used for a wait in the closure other than its own scopes, since a job that blocks keeps
    its run permit and `block_in_place` stays the physics step's alone; for a world's work outside
    its schedule, nothing inside the determinism boundary being a task; or for what a graph is for.
    The second of those this merge holds by lint, before the method exists:
    `lactose_task::Executor::run_job` is disallowed beside `run_graph` and `spawn` in
    `crates/core/clippy.toml` and its fourteen copies, and joins the list `cargo xtask boundary`
    pins. A lane on `crates/task` makes the primitive, an implementation lane read by `reviewer` and
    `reviewer-concurrency`, before `frame-impl` starts; this merge edits nothing in that crate. The
    same lane makes a `LaneCall` polled after it resolved panic, as a `GraphRun` does, where today
    it keeps the waker and stays `Pending` for ever: on a shared queue three places may poll the
    frame's one call, and a slip that polls it twice then fails with a message and does not hang. A
    paced frame starts two such jobs at most: the one that asks `open`, and the frame's job.
    `lactose-presentation` is given no system that runs on a world, so it joins no carrier list: its
    schedule is called by the binary's object inside the frame's job. `crates/app/tests/shown.rs`
    runs the shape over a stand-in built on a graph of one node, whose mutex is the lock the
    primitive removes and which `frame-impl` deletes. A first design, a world of the frame's own
    whose one system called through a `dyn` trait into `lactose-app` and the binary, is withdrawn:
    that system would have shipped in a lint-file carrier with a body no lint file reads, which D152
    forbids and no gate would catch. Rules out a `#[system]`, or anything else a world registers,
    declared for the frame in any crate; a lock around the render side to reach a job; a `Sync`
    bound the route forces; a job a boundary crate starts outside a schedule; a frame's job on every
    frame-critical worker; a gate closed at the width in place of a count of its own; and a job
    opened in place inside a task's poll, which no execution log could replay and a step-driven
    run's driver thread could not make.
  - *A frame draws, waits or is hidden, a frame waits where the frame before it is still on the
    render side at its limit, and nothing of `lactose-app` waits for a region.* A frame draws when
    the window has an area and a region is open to extract's writers; it is hidden when the window
    has none; it waits when the render side answers `Region::Wait`. And a frame of any window waits
    where the frame before it is still on the render side at the frame's limit. It is then busy: the
    render task had not resolved by the limit, or, where the present role shares the graphics queue,
    the frame had to ask `open` and a present call was still in flight then. `RenderSide::open`
    never waits: the frame asks again, in a job, at its next call, and hands the point to its caller
    in `Rendered::Waited`, for a caller that may wait off the workers, as the fixed-frame mode's
    driver thread waits for each frame's own point. A frame that waits, for a region or busy, runs
    its ticks and nothing else: no pass, no gather, no publication, no acquire, no render task. It
    may wait while the ticks its world has run since its last passes are at most `log_retention −
    CATCH_UP_CAP`, 116 at the defaults and 1.9 s at real time, so that the frame after has run at
    most `log_retention`, which is what a step keeps of the structural log. Past that it defers for
    nothing: it awaits the render task in flight with no limit, and on a shared queue the present
    call before it asks `open`, which is the one place where the frame itself holds a tick for the
    render side; and where no region is open it is starved, and hidden until `open` answers `Ready`.
    A starved frame is hidden whatever `open` answers, an error the policy logs included: it runs
    its passes with the sink detached, is counted as torn and as hidden where its `open` failed, and
    reports `Rendered::Hidden` with `deferred` `None`, so an `open` that keeps failing cannot hold
    the passes. A hidden frame detaches the sink, runs its passes, publishes, acquires and runs the
    presentation schedule on real time, and draws, submits and presents nothing; the first frame
    that draws again installs a new sink, so its pass is full. Waiting, and not hiding, is the
    answer to a device that is behind, because a frame that hid owes a full pass and a `cut` in the
    snapshot when it draws again. Of the two answers `crates/renderer/README.md` leaves a frame with
    nothing to draw into, this is neither: the frame does not prepare, and its writers do not run.
    The deferral's reason is one more variant of `Rendered`, in `ShownOutput::deferred` beside
    `Waited` and `Torn`, and not a type of its own: a frame defers for one reason at a time, a
    caller already matches that field, and one count, `ShownStats::busy`, serves `frame-pace`. One
    variant covers both causes, since each means the frame before is still on the render side and a
    caller does the same for either, nothing until its next frame; `joined` is `None` where the task
    was unresolved, and a later frame reports that task's frame. Rules out a wait for a timeline
    point on a frame-critical worker, a thread that waits for regions, a region written for a window
    that shows nothing, rows dropped at a full region as the ordinary answer to a slow device, a
    world's time slowed by a record or by a present call within the bound, and a structural log that
    grows while a device is behind or while `open` fails.
  - *The reader acquires once in every frame that published, and in no other.* Publications and
    acquires alternate strictly in all three states. So no acquire falls inside a pass's span and no
    pair is a window pair: the triple buffer of section 5.3 stands and no fourth buffer is asked
    for. And no backlog of event batches forms behind a reader that stopped. A hidden window
    publishes, acquires and delivers. A waiting frame, busy or not, publishes nothing, and its
    world's events stay in the world's queue, those of `log_retention` ticks at most, for the
    publication that follows; the render task in flight beside a busy frame acquires once, for its
    own frame's publication. Every event is delivered once, in the frame that publishes it, and none
    is dropped or capped. A shown `Server` world's events reach the frame through the `lactose-sim`
    builder option that `crates/present-api/README.md` names as owed; without it a shown world
    delivers none, and nothing else changes. Rules out a reader on a clock of its own, a cap or a
    drop of events after a pause, a fourth buffer, and an acquire in a frame that published nothing.
  - *A new sink is how the frame asks a world for a full pass, in four cases.* The frame installs
    `RenderSide::sink()` afresh, before the passes of the next frame that draws: when the last frame
    that ran its passes was hidden; when a frame since the world's last full pass was torn; when a
    drawn frame's counts say the world's kind was lost; and when they say rows of that kind were
    dropped or unplaced and that frame's own pass was not a full one. The exception in the fourth is
    a world the renderer was not sized for: a full pass that left rows out is not mended by another,
    and a new sink after every such frame would cut the snapshot every frame, so the frame logs it
    and draws what fits, and a later frame whose pass was not full and whose counts are stale asks
    again. The remote batch's counts need nothing, its next batch writing every remote instance
    again. Rules out counts that are read and dropped, a reset in every frame of a world that does
    not fit, and a frame that goes on after a lost kind with no full pass.
  - *Exactly two offscreen targets, and at most one present call a frame: decided once at the submit
    where the present role has a queue of its own; and where it shares the graphics queue, awaited
    before the submit, with a frame so held dropped after it; and a frame shed where the count of
    finished pictures on their way to the display rises to three, the reports after any frame that
    queued no present passed over.* `TARGETS` is `OFFSCREEN_TARGET_IMAGES_MIN`, and the protocol can
    use no third. A target is an index whose image the render side makes at the frame's extent and
    makes again when the extent changes. A frame draws into the target the last queued present call
    did not name, with `Draw::ready` the point of the present side's last read of that target, which
    the render side gives as the import's `ready`: no present reads what the frame writes, and every
    submit of the frame that uses the image waits for that read. Where the present role has a queue
    of its own, the render task looks once at the call in flight, after the frame's submit. If it
    has returned, or none was made, its report is kept and, unless the frame is shed, one call is
    queued for the target just finished; if it has not, nothing is queued, that frame is never
    shown, and the next frame draws into the same target. Where the present role shares the graphics
    queue (`Capabilities::queues.present`, which `RenderSide::present_queue` reports once, at the
    build), a present's driver call holds the queue's lock, and a submit made meanwhile would wait
    behind it on a frame-critical worker. So there no method of the render side that reaches a
    queue, `submit` and `open` with its empty submit, is called while a present call is in flight.
    The render task awaits the call before its submit, which parks no worker and holds no run
    permit: that is the hold. The driving task starts no job that asks `open` while a call is in
    flight: it awaits the call up to the frame's limit, under the one timer of the wait for the
    frame before, and the frame is busy if the call has not returned by then, the call awaited with
    no limit only past the bound on deferring and in `Shown::step`. That wait takes the same limit,
    and is not left a look, for three reasons. One rule serves both waits for the frame before. A
    look there would be busy more often than it was in the third draft, since the wait takes a task
    back later in its period and the call that task queued is younger when the frame meets it. And
    the frames it bites are already short of pictures: the first, the one after a torn frame and the
    one after a `Wait`. In `reviewer-gpu`'s runs 23% to 36% of the frames whose task had resolved
    found a present call in flight with the GPU saturated, 8% under a drift of 0.1%, and 0 or 1 of
    600 at the display's own rate. What follows that wait is a job the margin does not count, so the
    tick after such a frame may start late by the job, and no probe has run it. The present thread
    reaches the queue only inside a call, and a call is queued only after a frame's submit or by
    `stop`, so the render side takes the queue's lock with no present holding it. After the submit
    comes the decision a queue of its own makes, made after the hold. A frame whose submit was not
    held queues one call, unless it is shed. A frame whose submit was held, the call still in flight
    when its job returned, is submitted and queues none, whatever the awaited call reported: it is
    never shown, and the next frame draws into the same target. `Rendered::Drew::held` and
    `ShownStats::held` count those frames. On either layout `drawn` less `queued` is the frames
    dropped, which on a shared queue is `held` and `shed` together, and the frames never shown are
    `drawn` less `shown`, since a queued call may still show nothing. What the drop sheds is a
    present call that blocks for a whole refresh: a held frame that was shown would be a picture as
    old as its hold, queued behind the call that held it, and every later call would block as long.
    `reviewer-gpu` ran this order in the review of this decision's second draft: MoltenVK 1.4.2 on
    the M1, both roles on one `VkQueue`, a 60 Hz panel, frames at 60 Hz. Every age in those runs is
    the latch's at the return of its present call, which shows a call that blocked and nothing of an
    image that waits. With held frames shown and a look in place, one present call stalled for 40 ms
    left the calls after it blocked to the end of a ten-second run in 7 runs of 8, the latch 11.7 to
    16.6 ms old at the median when its present call returned, and in 5 of the 7 `held` read 9 or
    less, so no count showed it. With no stall and a frame period of 16.60 ms, 0.4% shorter than the
    display's, 604 to 664 of about 1,202 frames were held in each of three runs of twenty seconds,
    the latch 16.19 to 16.40 ms old; at 16.65 ms, 0.1% shorter, 1,637 and 1,647 of 3,602 in two runs
    of a minute, the latch 15.67 and 15.85 ms old. With held frames dropped as well, the stall cost
    1 or 2 frames in 5 runs of 6 and 20 in the sixth, the latch 0.28 to 0.34 ms old in 4 and 4.03
    and 7.98 ms in the others, the last a phase of the present call which that run had from its
    first second; the 0.4% drift cost 3 frames in each of three runs, the latch 4.98 to 5.83 ms old,
    where a queue of its own dropped 3 at 5.49 ms; and the 0.1% drift cost 2, at 3.74 ms. With the
    GPU near saturation and frames 4% faster than the panel, the order showed 52.1 to 52.6 frames a
    second against 51.6 to 52.7 on a queue of its own. The first tick's lateness was 0.00 ms at the
    median and at P99 in every run with the look. So with the drop no call stays blocked. That does
    not show that no image waits, and one does. A FIFO swapchain of three images has one on the
    display and one waiting while the third is still free, so a waiting image costs every later
    picture a refresh and blocks no call; two waiting block the next call, the drop acts only once
    that block has grown to a whole period, sheds one image, and two wait again at once. In the
    review of the third draft `reviewer-gpu` read the time each image reached the display
    (`VK_GOOGLE_display_timing`). With frames 0.1% faster than the display the latch was 49 to 65 ms
    old at the display from the first dropped frame on, 54.4 ms at the median over a minute on a
    shared queue and 54.9 ms on a queue of its own, against a floor of 22 to 31 ms in the same
    sitting, where its age at the return read 5.9 and 6.5 ms and 2 frames were dropped in the minute
    on each. At the display's own rate one image stayed waiting from start to end in 3 runs of 4,
    37.3 to 40.6 ms at the display against 24.0 ms in the fourth, with 0.12 to 0.22 ms at the return
    in all four. So the drop bounds the swapchain's queue at its image count less one and does not
    empty it, on either layout. A shedding rule bounds what the drop leaves, where the swapchain
    reports display times; `reviewer-gpu` measured it on the M1 in the review of this decision's
    fourth draft, and no other device has run it. Its signal is `PresentReport::waiting`: the
    present side's count, taken as a call begins, before its waits and its acquire, of the presents
    it made before that call that are finished on the device, their `read` reached by one read of
    the timeline's value, and that the swapchain's display-time report has not named as displayed,
    neither them nor a later one; `None` where the swapchain reports no display time. Presents are a
    frame period apart, so a count of k says that a picture presented k frames ago is finished and
    has still not reached the display. Only finished presents are counted because a saturated GPU
    delays every present's display with no image waiting behind another, and a frame dropped there
    relieves nothing: `reviewer-gpu` ran a drop after any call that blocked over 1 ms, and with the
    GPU saturated it showed 25.1 and 34.0 pictures a second where the drop alone showed 50.3 to
    50.5. What the count reads on the M1 that review took, under MoltenVK 1.4.2 and native Metal, at
    60 Hz with three images: one at the floor, the latch 16.5 to 33.0 ms old at the display; two in
    the floor's top band, 32.9 to 35.4 ms, with no image waiting behind another, at 8.8 to 9.8% of
    the calls of a run that sweeps the frames' phase against the refresh; two with one image
    waiting, 33 to 50 ms; three with two, 49.5 to 65.0 ms, where the present call blocks; and never
    none while the GPU keeps up, the path to the display being 16.5 ms at its least. At the
    protocol's decision a frame that would queue a call queues none where the count rose to
    `SHED_DEPTH`, three: the last report reads that or more and the one before it read less. It is
    submitted and dropped as a held frame is, and `Rendered::Drew::shed` and `ShownStats::shed`
    count it. A report is read by the first decision after its call returned and by no other; a
    frame dropped for a call still in flight was the frame left out, and that call's report sheds
    nothing; a held frame is dropped as held and not counted shed. The rule acts on the rise and not
    on the level, so that a shed which relieved nothing is not repeated. And the next `SHED_DEPTH`
    reports that carry a count after a shed are passed over, changing neither what is kept of the
    last report nor whether one rose: a shed frame presented nothing, so the calls after it count
    one present fewer, and its gap would read as the count falling and then rising. Without that the
    rule feeds on its own sheds wherever the level sits at the depth. At a depth of two on the M1,
    whose floor reads two in its top band, the rise alone shed 63 frames a minute with no image
    waiting at any point, about 58 of them for the gap of the shed before, and 302 in 34.4 s with
    the frames' phase held in the band; with the reports passed over it shed 9 a minute, and none
    after the first at the held phase. The cost is this: where a shed relieved nothing, because a
    device's path to the display is that long, the count does not read below the depth again and the
    rule stays off, so a backlog on that floor meets the drop alone, as the run at a depth of two
    under drift shows, one shed and then the latch 32.4 to 65.2 ms old. Where the reports stopped,
    the count sheds once and then grows. Every other frame that queues no present leaves the same
    gap and sets the same pass-over, the count not depending on why a present is missing: a frame
    dropped for a call in flight, and a frame that drew nothing, having waited for a region or been
    busy, hidden or torn. Where it is set follows from which calls were queued before the gap. A
    call whose return is still to be taken when a frame queues none is one: its report was counted
    before the gap, is read as the report before the next and never as a rise, and the `SHED_DEPTH`
    reports after it are passed over. With no call's return still to be taken the pass-over is set
    at that frame. A frame that was busy behind a render task cannot reach the protocol's state,
    which that task owns, and the task queues its call after the gap: the pass-over is set where the
    task is taken back, the report of the call it queued being the first passed over. A pass-over is
    set and never added to, and a frame that drew nothing answers a rise as a shed does, so one rule
    serves every gap and one rise leaves out one frame. Where such frames come within `SHED_DEPTH`
    calls of one another every report is passed over and the rule is off, each of them having left a
    present out as a shed would. `reviewer-gpu` ran both at a depth of three in the review of this
    decision's fifth draft, on the M1 with each report counted two refreshes late so that its floor
    read three. The rise alone shed 480 frames in 40 s. With the reports passed over the rule shed
    5, at start-up and 4 that were forced, each followed by three counts of two, then three, and by
    no further shed. A forced drop that set no pass-over was followed by one shed and no more, one
    that set it by none, and at the M1's own level no shed followed a drop. So the passing over is
    measured at a depth of two and of three, the three on a floor made by delaying the reports. The
    probe's forced drops had no call in flight. One frame of the run that set the pass-over was held
    for a call in flight, on a shared queue, and went through the frame's order at a level of four,
    above the depth, where the count shows no gap: it shows the order harmless there, and not that
    it covers a gap. In the review of the sixth draft `reviewer-gpu` replayed three orders over that
    run's counts by call, at its three drops at the depth: with no pass-over, and with one set
    before the report of the call the frame was dropped for is read, a shed follows each drop three
    calls later, as the run that set none measured; set after that report, none. No GPU run has made
    the order on a queue of its own, and `frame-impl` holds it by tests over scripted reports. For a
    frame that drew nothing the order is the replay's reasoning and no run's, and for a frame busy
    behind a render task it is reasoning from the count's definition alone. A shed takes a refresh
    off the age of every picture after it, so the rule turns the latch's age at the display back
    where it passes three frame periods, 50 ms at 60 Hz, whatever the image count, and how far that
    is above a device's floor depends on its path to the display. On the M1 under the 0.1% drift it
    shed 3 frames a minute, where the drift owes 3.6, and held the latch at 33.0 to 49.7 ms at the
    display, 40.9 ms at the median, 41.2 ms on a queue of its own and 39.7 ms on native Metal, where
    the drop alone left 40.7 to 65.0 ms, 53.7 ms at the median. It shed nothing at the floor, and
    nothing with the GPU saturated, the count reading two at most there. Its steady state is one
    image waiting, and not the floor: under drift, once the drift has left an image waiting, the
    count read two at 99.7% of the calls or more, against a floor of 16.6 to 35.4 ms, and at the
    display's own rate one stall of 40 ms left an image waiting for the rest of the run, the latch
    31.1 ms old before it and 47.7 ms after. So on the M1 the rule costs a constant refresh after
    any disturbance, 15 ms at the median, which is the trade against a depth of two. A depth of two
    is weighed and not taken. It is the last refresh, and the count cannot tell the M1's floor from
    an image waiting: the floor reads two over its top band, and its P99, 34.2 to 34.9 ms, is over
    two frame periods. With the rise alone it held the latch at the floor, 16.7 to 34.9 ms, by
    shedding 101 frames in the minute; with the reports passed over it turns itself off under drift.
    A depth of three has a period of slack above the floor's top. The depth that fits is the
    device's own, two where the path to the display is well under a period and four where the floor
    reaches three: `frame-pace`'s floor run gives it, and a rule that reads the floor in place of a
    constant is not built. Where no display time is reported no frame is shed and the drop is the
    whole rule, and what remains is what was measured: under drift the latch 49 to 65 ms old at the
    display against a floor of 22 to 31 ms, two refreshes, about 33 ms; and at the display's own
    rate one waiting image in 3 runs of 4. No count of the frame's shows it. The swapchain's image
    count is the backend's choice, as D158 has it: `SwapchainDesc` carries the extent alone and
    `Swapchain::image_count` reports what was made, 3 under MoltenVK and 2 when asked for its least.
    A swapchain of two never reaches a count of three and bounds itself by blocking every frame, 2.7
    ms at the display's rate, the latch 32 to 48 ms old under drift; whether a backend that reports
    no display time should ask for its surface's least count is the swapchain lane's to settle from
    `frame-pace`. The report the rule reads is asked of `lactose-rhi-api`'s `Swapchain`, to lane
    `swapchain`, as an amendment of D158 with that lane's merge: optional, `None` where the device
    gives none, and per present, by present id, the time the image reached the display, read on the
    thread that presents by a method that never waits. Its sources are `VK_GOOGLE_display_timing` on
    MoltenVK, the id chained on every present, `presentedTime` on Metal, and `VK_EXT_present_timing`
    where a device offers it. `VK_KHR_present_id` with `VK_KHR_present_wait` is a source only where
    a run shows that its completion follows the display, which the extension does not promise. The
    run is a swept floor run on a display of fixed rate, and the test its grid: with the period the
    display's reported refresh, refined by a fit to the reported times of five parts in ten thousand
    at most, 99 in 100 of them lie within a tenth of a period of one phase, where MoltenVK's display
    times kept one phase within 0.07 ms and its completions lay over the whole period. The fit is
    bounded because half the frames' own period is a thousandth longer than the refresh, and a
    period fitted freely to times that follow the frames lands there; the review took its period
    from the display times, which a device whose one source is the pair lacks. In the review of the
    sixth draft `reviewer-gpu` made the test with the reported refresh, offline, over the times of
    three of its runs: the display times passed, 99.9 to 100% of them within the tenth, and the
    wait's completions were refused at 25.6 to 30.0%, where a fit left free passed them at 99.9%. A
    display at 59.94 Hz reported as 60, emulated in the same review, has the floor run's frames at
    exactly half its true rate, where they do not sweep, and the bounded test refuses both sources,
    at 24.4% and 25.6%: safe for the pair, and wrong for a source that follows the display, which
    `frame-pace`'s count of the floor run's sweeps shows. The run polls the wait at an interval
    under the test's tolerance, since a poll made only as each call begins is timed by the frames
    whatever the source does. MoltenVK completes the wait when the present's command buffer does,
    31.7 to 48.5 ms before the display, and a count made from it read none at all 1,800 calls where
    the count from display times read two at 1,751. A present the display never took is not
    reported, or is reported so that the caller can tell, where the driver allows either: Metal
    does, such a present's `presentedTime` being zero, and MoltenVK 1.4.2 does not, reporting it
    with a reading of its own clock, which the swapchain's README then states. By its source, and by
    no run, MoltenVK also reports nothing for a present whose swapchain was destroyed before the
    present reached the display, so a window resized at every frame may shed one frame and leave
    `frame-pace` no ages until the resize ends. The count needs neither, taking a present as
    displayed once its id or a later one is reported; `frame-pace` needs them told apart, and where
    the driver cannot it drops such ages by their size. The time is on the host's monotonic clock in
    a form the caller can compare with an `Instant`. The report's delay on the M1 is under a
    millisecond by MoltenVK and under two by Metal, so the count is one too many only for a call
    that begins within that of a refresh. A device whose report arrives a refresh late reads one too
    many at every call, and the rule then acts as a depth of two would; the swapchain's README
    states its report's delay and which instant its time is. A count that rises by two at once is
    shed once and stays a level above the depth until it falls by itself, and a rule that sheds for
    as long as each shed lowers the count is the variant if a device shows the case, and so is one
    that arms again on a rise above the level a shed left, which would answer a backlog on a floor
    at the depth and which no run has tried. `SHED_DEPTH` is a constant a follow-up commit changes.
    Dropping only the second frame held in a row was weighed and is not taken: it was not run with
    the look or under drift, its latch after a stall was no younger (0.28 to 7.46 ms), and it asks
    the protocol for a count of frames held in a row that nothing else reads. Two other places for a
    shared queue's submit were weighed. Through the present lane it would wait for the same present
    call, the lane running one call at a time, and would be a second call a frame where section 3
    permits one, with the render side moved to the present thread, the latch made there, and a
    closed lane dropping the render side on the caller's worker. On a thread of its own it would
    wait for the present's driver call alone, at the cost of a thread section 5.1 does not list, a
    lane's two locks a frame that section 3 does not permit, and the render side moved across for
    every submit; and with held frames dropped and busy frames deferred it wins nothing the hold
    lacks, and does nothing for an image that waits in the swapchain. In the same runs, with the GPU
    near saturation, the thread showed 54.7 to 55.7 frames a second, the latch 30.6 ms old at the
    median and its first tick 9.0 ms late at the median, against the hold's 52.1 to 52.6, 10.0 to
    10.2 ms and no tick late; and on native Metal under one lock, a stand-in for a driver whose
    present waits outside the queue's lock, the hold showed 53.6 to 55.4 and the thread 55.2 to
    55.7, with no tick late under either. No reviewer asks for the thread. What would reopen it is
    `frame-pace` from a shared-queue device with a display, a hold much longer than the part of its
    present call under the queue's lock, and it is a plan change. `PresentSide::present` names the
    finished image in one submit, which waits for the frame's point and signals a point of the
    present side's own; between calls no command of the present side names a target. That is the
    answer to `crates/rhi-api/README.md`'s "which image the present thread holds between its
    presents": none in a command, and in its heap slot the last target's, which keeps that image
    from being destroyed and does nothing else, until a call names another for the index or `close`.
    Before it puts another image in a slot the present side waits, within its bound, for the last
    read it reported, and reports no read if that is not reached: a new image can arrive with no
    resize before it, when the extent goes E1, E2, E1 and the frame at E2 was dropped or torn.
    `close` waits likewise; past its bound the slot is left, and the target it holds is freed with
    the device. A call that reports no read, or fails otherwise than by a lost device, made no
    submit that names the image and leaves none recorded, so the present thread never acquires a
    release it skipped. The frame leans on two rules of D160's item 7: a re-take from `Undefined`
    ends a release no acquire met, (c), which `crates/rhi-api/README.md`, "States", states ("ends a
    release no acquire met and takes the resource with no transfer") and null does; and a submit
    that uses an image another queue's pending submit changed waits for it, (a), which the import's
    `ready` gives. A re-take after a frame no present read, or after a torn frame, follows a write
    on the frame's own queue, that frame's attachment store, where every re-take before this
    decision followed a present's read. Where the roles have two queues a frame's release makes its
    write available; on one queue nothing does, and a torn frame that wrote the target and released
    nothing leaves the write on either layout. So a Vulkan backend's barrier from undefined carries
    the write in its source scope on every layout, every stage and every write access
    (`ALL_COMMANDS`, `MEMORY_WRITE`), which "States" says as well ("Vulkan gives such a transition a
    source scope of every stage and every write access") and which `rhi-vulkan` owes; the
    conformance suite's output case `retake_after_a_store_on_one_queue_is_clean` holds it there
    under synchronisation validation. Null tracks states and not availability and cannot show it.
    The shared queue's drop makes the case an everyday one, a store and then a re-take on one queue
    for every held frame, as a shed frame makes it one on either layout, and the same runs show that
    it bites: under the Khronos layer's synchronisation and thread-safety validation, a source scope
    of every stage and no access was reported as `SYNC-HAZARD-WRITE-AFTER-WRITE`, 10 errors over 93
    dropped frames and 1 after 1, and with `MEMORY_WRITE` nothing was reported in three runs, every
    readback exact (540, 598 and 1201 frames). So the lane holds one call at most; presents on the
    device are bounded by the swapchain's images and frames by the renderer's regions; and every
    wait the protocol puts on the device is for a point that a submit already taken will signal, so
    `lactose-app` owes no host signal, under the watchdog or at shutdown. On either layout a
    finished target the present thread was too slow for is dropped, not shown late: at its submit on
    a queue of its own, and after its hold on a shared one. An image that waits in the swapchain
    behind another is shown late all the same, by a refresh for each image ahead of it; the drop
    does not reach those, and the shedding rule bounds them at one where display times are reported.
    Rules out a third target, a queue of finished frames, a frame the present thread was too slow
    for shown late on any layout, a swapchain that held frames fill, a claim about the swapchain's
    queue read from the latch's age at the return of its present call, a shed on a present the GPU
    has not finished, a shed repeated while the count stays where it was, a shed armed by the gap of
    a frame before it that queued no present, whatever the reason, a display time taken from a wait
    that completes before the display, a rule that waits on the device to count, a frame-critical
    worker waiting for a queue's lock behind a present on any layout, a target's state shared
    between two threads, a present whose submit waits on a host signal, and a command of the present
    thread that names a target between calls.
  - *The timer root paces the frame. Neither the render side nor the present thread paces a tick,
    and where the present role shares the graphics queue a present call holds one render task and
    never a worker.* The binary's root sleeps to the tick's deadline and calls `Shown::frame`, as a
    loop around `Server::frame` does. A record that outlasts the period holds no tick on an executor
    of two frame-critical workers or more: the frame waits for its render task only until its limit,
    a margin before the next tick's deadline, short of the bound on deferring, and the frame's job
    leaves a worker out to wake the root and start the tick. On one frame-critical worker a tick
    whose deadline falls inside the record's job waits for the job, 9.3 to 10.4 ms at the median in
    `reviewer-concurrency`'s run. Where the present role has a queue of its own a present that
    blocks holds no frame: its caller holds a future and queues nothing behind it. At milestone 2 a
    frame is therefore a tick's: 60 a second at real time, drawn at a fraction near zero, which is
    the state of the tick before the newest, and a faster display repeats frames. A frame that
    waited for the frame before draws later in its period at the same fraction. The surface carries
    a frame between two ticks as it is, an idle pass and the same pair at a later fraction; what is
    not built is the second deadline, a display's refresh, which `lactose-platform` does not report
    and no milestone 2 row reads. So section 5.3's "Render runs as fast as the display allows" is
    met by the surface and not yet by a binary, and no sentence of the architecture is amended.
    Where the present role shares the graphics queue, a present call still in flight holds one
    frame's submit, as the bullet on the targets has it, for what is left of that call, its wait for
    a swapchain image included. `RenderSide::submit` is called after the hold, so the latch is still
    the last thing before the submit and its sample the newest then; and since a held frame is never
    shown, every picture shown was submitted with no hold. Through the limit the hold delays no
    tick: a frame that begins meanwhile waits until its limit and is then busy. Only a call that
    outlasts the bound on deferring, 1.9 s at the defaults and real time, reaches a tick.
    `acquire`'s bound of about a second is within it; a MoltenVK present with no drawable, about
    three seconds an image or more, is not. Past the bound the frame awaits each call with no limit,
    its ticks waiting with it, and what follows is the two reviewers' models' and no measurement.
    Through calls of three seconds the frame waits about 2.6 s on average at each call; the pacer
    then runs what is owed at the cap, in bursts of about 120 ticks, which spend the bound again;
    and the world runs at about two thirds of real time, about 42 ticks a second (`reviewer`'s model
    42.2, `reviewer-concurrency`'s 39.8 to 40.9), against 60 through calls of two seconds in the
    first and 1,200 ticks of 1,201 through calls of one second in the second. The pacer drops no
    debt: what is owed grows while the calls stall, by about 18 ticks a second in `reviewer`'s
    model, and is run back at the cap once they recover. A world that must ride out longer calls may
    raise `WorldConfig::log_retention`, the bound being `log_retention − CATCH_UP_CAP` ticks, so
    that 240 covers calls of 3.9 s; that costs memory and no tick, the structural log and the events
    of as many ticks being kept, and read in one pass and one publication. The default stays 120. So
    a window whose presents stall costs a shared queue its pictures, a call's bound at a time, and
    its world's pace only where a call outlasts the bound on deferring; the answer is a hidden
    frame, and `lactose-platform` reports no occlusion yet. Section 5.1's "the one sanctioned
    blocking wait on a worker" stands as written: no frame-critical worker waits behind a present on
    any layout. D153 rules out "a frame submit waiting behind a present", and that rule applies
    where the device offers the present role a queue of its own, as D153's first sentence sets.
    Where the device offers none, D153 has the roles share the graphics queue, "a present that
    blocks holds its queue on any driver", and something of the frame gives way whichever thread
    submits. This decision chooses what: the picture of the frame whose submit was held and the
    passes of the frames that begin meanwhile; never a frame-critical worker and, within the bound,
    never a tick. Which devices in reach share the queue is `gpu-probe`'s to record: MoltenVK on the
    M1 does not, giving four families that present, and the laptop's and the desktop's are not yet
    read. Null runs the order on every layout, and `frame-pace` gives the hold's size and the
    latch's two ages on each device that shares (`docs/verification.md`, the row on which queue
    families present). The frame names no use that needs a tick or a frame to start within 35 µs of
    its deadline on macOS: a frame that starts late takes its fraction from `now`, so D156's 50 µs
    stands (`docs/proposals/tick-start-macos-27.md`). Rules out a frame paced by `acquire` or by a
    present call's return, a tick that waits for the render side within the bound where a second
    frame-critical worker exists, a frame-critical worker blocked behind a present on any layout, a
    timer thread or a clock for the render side, and a refresh deadline that nothing reports.
  - *The keeper's unmeasured list on Windows is read: three items are measured and two stay
    re-gated, the spin's power with a count of the periods that spin twice.* The frame uses the
    keeper at a frame worker's priority, since the root's sleep and the frame's wait end on the
    keeper, a worker the frame's job leaves out, while the record of the frame before on the other
    workers and the present thread compete with it, and a 1 ms period under a minimised window,
    since a hidden frame still runs its ticks at their deadlines. Both go to a new result file,
    `frame-pace`, which `measure-m2` writes on the M1 and on Windows from a shown run of the client
    binary of ten seconds or more, and on Windows from the same run minimised. It records, for each
    paced frame, the lateness of its first tick's start against the deadline the root slept to; how
    long the call of `Shown::frame` took, which shows a frame that waited; whether it drew, waited
    for a region, was busy or hid; whether its present was queued, whether its submit was held and
    whether it was shed; the record, from the start of the frame's job to `draw`'s return; the
    record's greatest width, the most frame-critical workers inside the frame's job at one moment,
    by the entry and the return of each recorder, of each closure the render side forks and of the
    writer's closure that `lactose-presentation`'s `upload` calls from the jobs it forks in
    `present`, which the binary stamps as it stamps a recorder, and by the slot that ran it, the
    job's own worker counted from the job's start to `draw`'s return; the record's longest job, the
    longest of those closures, which is a figure of the record's cost alone; the time
    `RenderSide::submit` took; and on a shared queue the hold, the time from `draw`'s return to
    `submit`'s entry. It records each present call in three parts, taken by the binary's present
    side: its own waits, for its last read and for the resize; the acquire; and the driver's submit
    and present, which is the part under the queue's lock; and the `waiting` each call reported. And
    it records the latch's age twice, the render side stamping each latch and `Finished::point`
    joining it to its present. The first is its age at the display, from the swapchain's
    display-time report by present id: `VK_GOOGLE_display_timing`'s `actualPresentTime` on MoltenVK,
    `presentedTime` on Metal, `VK_EXT_present_timing` where a device offers it, and
    `VK_KHR_present_id` with `VK_KHR_present_wait` only where the swapchain's README shows from a
    run that its completion follows the display. An age below half the floor run's median is dropped
    and counted, MoltenVK reporting a present the display never took with its own clock's time. It
    is read against the run's own floor, the same binary in the same sitting with its frames a
    thousandth slower than half the display's rate, so that no image waits behind another and the
    frames' phase against the refresh is swept: at exactly half the rate the M1 read one phase a
    run, 29.9, 21.4 and 22.3 ms, where floors swept at 60 Hz read 17.6 to 35.4 ms, 34.2 to 34.9 ms
    at P99, and the floor run as specified here 17.0 to 35.1 ms, 34.7 ms at P99. The display's rate
    is the display mode's exact figure, not one rounded to whole hertz and not a swapchain's
    fallback: MoltenVK 1.4.2 reports its refresh from an integer, `NSScreen.maximumFramesPerSecond`,
    where the mode gives none. A rate taken a thousandth fast, as 59.94 Hz taken as 60, puts the
    floor run's frames at exactly half the true rate, the one phase above. So the file records the
    rate and its source, and how many times the floor run swept, by the latches' phase against a
    refresh fitted freely to the display times; a run that swept fewer than twice is no floor, is
    recorded as that, and is made again with its frames set from the fitted refresh. Both of those
    runs last a minute or more, so that the sweep covers the phase several times. The second is its
    age at the return of the present call, as the present side stamps it; where the swapchain
    reports no display time the file says so and has the second alone. It reports the P50 and P99 of
    each, the greatest `waiting` and the share of the calls that reported two or more, the greatest
    width any record reached, the counters of `Shown::stats`, `busy` and `shed` among them, and the
    frames that reported `behind`, beside the device's queue layout, the count of frame-critical
    workers and the width. It records what moves those figures as well: the load averages before and
    after the run, the swapchain's image count, whether a validation layer was on, and the display's
    state; each row is run once on a quiet machine. A device that reports display times is flagged
    where its greatest `waiting` stayed at none or one through a run whose present calls blocked,
    the acquire or the driver's submit and present taking over a millisecond at P90, since its
    report may then not follow the display. The median is read beside it and is not the key: a run
    whose queue filled late read 0.29 ms at the median and 1.94 ms at P90, where no run with no
    image waiting read over 0.37 ms at P90. Which call blocks is the driver's: MoltenVK 1.4.2's
    acquire never waits, and it takes the drawable inside its submit. A saturated GPU holds the
    count down as well, so the flag is a question, which the floor run answers on a display of fixed
    rate by how far the reported times lie from one phase of the refresh, the bounded grid test,
    given beside the period a free fit lands on; where that test refuses a source and the floor run
    did not sweep, the refusal says nothing of the source, and the run made again from the fitted
    refresh does. The lateness is read against D144's 1 ms and D156's 50 µs as a finding for the
    planner and never as a failed criterion: those are criteria of a tick's start with idle workers.
    Four readings are fixed. On every layout, a submit whose P99 is as long as the P99 of a
    present's driver call waited behind one on a worker, which the frame's order rules out on a
    shared queue and only a driver that serialises its queues can cause on two: the same defect, and
    reported. On a shared queue, a hold much longer than the part of the present call under the
    queue's lock is what a thread for the submit would remove, and is the figure that reopens that
    question. The latch's age at the display is read against the swept floor, the run's median
    against the floor's P99: a median above it is an image that waits behind another, which under
    the shedding rule is the steady state and is recorded, and a median more than a refresh above
    it, or a greatest `waiting` above `SHED_DEPTH`, is a finding that questions the rule or its
    report's delay. On the M1's runs that reading told every backlog from every run without one,
    35.6 ms or more against 33.6 ms or less at a floor's P99 of 34.2 to 34.9 ms, where a refresh
    above the floor's median missed three backlogs of four. The share of the calls at a `waiting` of
    two or more is recorded beside it and is not the reading: a run whose phase sits in the floor's
    top band reads two at every call with no image waiting, and the ages check the count from
    outside it. The floor's own P99 against two frame periods says whether the device could take a
    depth of two; the age at the return is the sign of a call that blocks, and a low one says
    nothing of a backlog. And `busy` is read beside the record's P99, and the lateness beside the
    record's greatest width and by what the frame before did: busy frames beside a record whose P99
    is under a period less the margin are not the record's; a lateness beside a greatest width equal
    to the count of frame-critical workers says that the width was not held, in the record or in the
    upload's jobs before it, or that the binary has one such worker, a finding `JOIN_MARGIN` does
    not mend, a larger margin lowering it only by what it adds, and one the record's longest job
    cannot show, since a worker that drains a range or runs its scope's children looks for no work
    between closures and fires no timer; and with no such record, a lateness above zero after a
    frame that waited is what changes `JOIN_MARGIN`. Everything else is recorded with no threshold.
    The frame uses the `SetEvent` for each frame worker that `Pool::open_gate` makes, in the
    overlap, which goes to `record-stall`'s Windows rows as the time from each `block_in_place`'s
    end to the record's next job on a worker that was parked. It does not use a wait asked once for
    the time left less a fixed margin: that item is a shape of the keeper's own wait
    (`docs/plans/windows-timer-proposal.md`, section 5, part B), and the frame's wait to its limit
    is not it. The frame adds a second deadline to the periods whose render task is still in flight
    when the ticks are done, kept by the keeper's wait as D144 built it, and asks no finer wake than
    D144 measured, the margin allowing that wake D144's whole millisecond, with a worker idle to
    keep it; the keeper's shape stays re-gated to the change that gives the frame a display's
    refresh as a deadline. The spin's power cost is more than milestone 1's in those periods, the
    keeper spinning the last 500 µs before each of two deadlines: `frame-pace` records the frames
    that waited, no milestone 2 criterion reads power, and its measurement stays re-gated with the
    keeper's shape. Rules out a threshold nobody set, a count read without what moves it, a present
    call timed whole where its parts answer different questions, a backlog read from the age at the
    return, and a measurement of a wait that no frame asks for.
  - *The reservation for a frame's record is one frame worker.* `RECORD_RESERVATION` is one, and
    `WorldConfig::shown()` gives it to the physics configuration, until `record-stall` is read at a
    reservation of one and of two (decision 5.16); a follow-up commit changes the constant and
    nothing else. Rules out a default chosen before the file, and a reservation a binary sets by
    hand.
  - *A render side's error tears the frame, and a lost device stops the run with the world kept.*
    `Source::Render` joins the policy, and `ErrorPolicy::MILESTONE_2`, which `build_shown` builds
    with, is the first table that reads an error's kind: `DeviceLost` is `Stop`, with
    `ShownKept::Shown`, the world whole; every other kind is `Log`. A frame the policy logged is
    torn: a new sink is owed, no present is queued, and the next frame asks for a region again. A
    present call's error, or one the lane cancelled, is a present skipped; on a shared queue it is
    met where the call's report is taken, and the frame held for that call is dropped as any held
    frame is. A render task decides its own errors with a copy of the policy, and a `Stop` it met
    reaches the caller where its frame is taken back: the `step` that started it, the first `frame`
    that takes it back, or `flush`. Recovery from a lost device is section 19's, which names no
    milestone for it, and is not built. Under `MILESTONE_1` the new source is `Stop` whatever the
    kind. Rules out a run that ends on a refused frame, a world dropped with its device, and
    recovery written before a device backend exists.
  - *`Shown::stop` is step 2 of the platform's shutdown, the binary does the rest, and a failed run
    does not convert into a plain error.* `stop` joins the frame in flight, awaits the present call
    in flight, makes `PresentSide::close` the lane's last call, which empties the present side's
    heap slots and drops the swapchain, and resolves with the `Server` and the render side. The
    binary then stops the present thread, waits within a bound for the last frame's point and drops
    the render side on a thread made through `Executor::platform`, the graph before the renderer,
    shuts the world down, and drops the last of the device in a main-lane call
    (`crates/platform/README.md`, "Shutdown"). On a lost device the same order ends at once, every
    wait returning and every drop succeeding. `stop` resolves `Cancelled` only when the executor
    shut down first with a frame in flight; with none it touches no executor. An executor's shutdown
    cancels every registered task at once, on the thread that called it, before it cancels the
    timers and joins the workers. So a frame suspended in a wait when the shutdown begins is dropped
    there, unpolled, with its `Server`, and resolves nothing; a render task suspended at its hold is
    dropped there with the render side; and a task inside a poll finishes the poll, its render side
    then dropped on a worker. The present thread drops a task only where its reply to a call lands
    between the shutdown's flag and that sweep, the waking thread being the one that cancels a task
    woken after the shutdown began. Such a drop waits for the device inside a present call, with the
    present thread's stop behind it, and it is the exception. Only a frame polled after the shutdown
    began resolves, `Cancelled` with nothing kept, whichever of the two reports it, the render
    task's join or the frame's own `Sleep`: a frame driven through `Executor::block_on`, or a root
    caught inside a poll. `reviewer-concurrency` showed each by probe in the review of this
    decision's fourth draft. The order above never meets any of it, `stop` coming before the
    executor's shutdown. `stop` is the one path on which the facade says where the render side is
    dropped: nowhere, since it hands it back. A `Shown` or a run future that is dropped drops the
    render side where the drop lands: the dropping thread, or the frame-critical worker that
    finishes the frame's job or the render task's poll. There the drop waits for the device while
    submits are pending, and `PresentSide::close` is never called. So `ShownError` does not convert
    into `lactose_core::Error`, unlike `ServerError`: `?` would drop what a failed run kept on the
    root's worker, and a caller matches `kept` and ends what it holds with `stop`. `build_shown`'s
    failure drops its two objects on the calling thread, which may be a worker: a render side
    through which nothing was submitted waits for nothing. Rules out a drop of the render side on a
    frame-critical worker on the path `stop` gives a binary, a `?` that discards what a failed run
    kept, a wait with no bound, and a host signal owed at exit. It does not rule out a binary that
    drops a `Shown`: no type can.
  - *A shown world's hashes are the unshown world's.* This is criterion 3(c), and five things keep
    it. There is one assembly path. Nothing the render side says reaches a world, and nor does how
    long it takes: its answers, and whether its task has resolved or a present call has returned by
    a frame's limit, decide whether a pass runs now, later in the frame or some frames later and
    whether a sink is installed, and no value of its is written to a column, a resource or a
    `TickInput`. A pass leaves the hash as it found it (D152), so passes run later, or with another
    sink, or with none, move no hash. The presentation events' queue is outside every region, so
    leaving the events for the frame moves none either, which the `lactose-sim` option must keep.
    And the frame's jobs are no system and touch no world. The frame orders no entity: a key it
    passes on is a `StableKey` in the sink's rows and the snapshot's, and a target is an index below
    two. Criterion 3's tests are `frame-impl`'s: (a) and (b) in `lactose-app`'s `integration`
    target, module `shown`, over a render side with no device, asserting order and never time, (a)
    through each state and a busy frame, (b) through the paced form on an executor of its own with
    two frame workers or more, each of its two waits bounded at ten seconds with a message that
    names the side that never arrived, the bound kept by a clock that is no worker's and never by
    the executor's timers, which no worker fires while every frame worker is stuck, and recording no
    hash; (c) in `lactose-app-client`'s `integration` target, module `recorded`, because that
    package alone may name the real render side in normal code, with the render side on
    `lactose-rhi-null`. The package joins `[harness]` and `[feature_roots]` when `frame-impl` adds
    it. Rules out a copy of the wiring or the mover in test code, a hash that depends on a device or
    on how long it took, a test that hangs where it should fail, and a recorded test in a package
    that cannot link what ships.
  - *The mover of the local world is `game_sim::orbit`.* A component, `Orbit`, of key
    `sketch::orbit`, persistent and replicated, with a centre, a radius, a period in ticks and a
    phase in ticks, under field IDs 1 to 4; and a system for each entity in `Stage::Simulation`, in
    server and prediction worlds, that writes `lactose_physics_api::Transform` from the row and the
    tick with `lactose-math`'s arithmetic alone: the angle is a full turn times `(tick + phase) mod
    period` over `period`, the translation is the centre plus the radius along that angle in the
    horizontal plane, the rotation is about the vertical axis by it, and a zero period leaves the
    row. No state accumulates, so a rollback, a save and a load, and a full pass place a row where
    an unbroken run does. `frame-impl` writes it in `game-sim`, where the binary and criterion
    3(c)'s test link it; the fixed-frame scene is seven rows of seven phases. `game-sim` gains
    `lactose-math` and `lactose-physics-api` for it, and `lactose-present-api`, for `MeshInstance`,
    if the scene enters by the sketch's session applier; each edge is allowed (`[boundary]`, and
    `[boundary_internal]`'s `any`). The physics sync reads every changed `Transform`, so it visits
    each `Orbit` row every tick and finds no body, which at seven rows costs nothing to speak of.
    Rules out a mover declared in the binary, one that integrates a velocity, and a row moved by the
    render side.
  - *This merge adds no `lactose-app-client`.* No device backend and no `lactose-presentation`
    exists at this merge, and `lactose-platform`, `lactose-render-graph` and `lactose-renderer` are
    facades, so a `main` could construct nothing; and a `lactose-app-*` package joins
    `[feature_roots]` in the change that adds it, where an empty one would pass a comparison that
    means something only for a binary that ships. `crates/app/tests/shown.rs` is the binary's code
    against the surface, compile-only but for the shape of the frame's job, which runs over a
    stand-in for `Executor::run_job`: both traits written over the graph, the renderer and the
    swapchain as merged, the wiring, the paced loop, the fixed-frame mode's driver and the shutdown.
    `crates/app/README.md`, "What `lactose-app-client` wires", is the list `frame-impl` builds from.
    Rules out a crate whose only content is a manifest.
  - *`lactose-app` adds no lock of its own, no atomic and no channel to the frame.* The render side
    and the protocol's state are moved between the task that drives the frame, the render task and
    the one job either is running, and are never shared: the driving task owns `Shown`, the render
    task owns the render side from its spawn until a frame takes it back, resolved, the present
    thread owns the `Box<dyn PresentSide>`, and a call and its reply are all that cross to it. The
    locks a frame takes are the snapshot channel's (D157), three times in one order and so never
    contended here, a device backend's (D158) and the lane's two (D159), each of which section 3
    permits by name; and `lactose-task`'s own, which section 3 neither permits nor lists: the task
    registry at the render task's spawn and at its finish; the task's join slot, at the task's
    finish and at each poll of a frame's wait, which may leave the driving task's waker there for
    one wake more, as step 3's wait may leave it in a present call's reply slot; the timer's lock,
    at each poll of the wait's own `Sleep` before its deadline and where it fires, resolves or is
    dropped, in a period whose render task is still in flight when the ticks are done; and for each
    job the run registry and the run's completion slot, at its start as at its end and at each poll,
    as every tick's graph runs have taken the last two since milestone 1. A spawn and a join each
    frame are new with this frame, and so is that second timer. Whether section 3 should name the
    executor's internal locks is a question this merge puts to the planner. Rules out a mutex around
    the render side, a flag shared with the present thread, and a lock of `lactose-app`'s own on the
    per-frame path.
  - *What is not built, and what asks for each.* A frame between ticks at a display's deadline, with
    a `now` of its own, so that a picture drawn late in a period carries that in its fraction: the
    change that makes `lactose-platform` report a refresh. A shedding rule at the swapchain's floor,
    which needs a depth read against the device's own floor or the time each image became ready, and
    any rule where the device reports no display time; a present mode or an image count the caller
    chooses is `lactose-rhi-api`'s to add if `frame-pace` asks. A record on every frame-critical
    worker: a width the binary chooses, or timers fired from inside a long job, asked of
    `lactose-task` if `frame-pace` shows a record that needs the worker. A pass run alone: a frame
    that waits defers the replication gather with the rest, which a local world does not miss and a
    shown server with clients would, and `lactose-sim` runs the passes as one schedule. A save point
    of a world while it is shown: `Server::save_point` takes the server by value. A shown client's
    two worlds through one render side: milestone 4, with `FrameCounts` by kind already. Recovery
    from a lost device. A second look at the present call, at the frame's start, where the present
    role has a queue of its own: what `frame-pace` asks for if it shows frames dropped on a quiet
    machine on a display at least as fast as the frame; it queues a dropped frame's target then,
    keeps one call a frame and shares no state, where a present queued the moment the last call
    returns would share a target's state between two tasks. A submit thread for a shared queue: a
    plan change that no measurement in reach asks for, reopened by `frame-pace` from a shared-queue
    device with a display if its hold is much longer than the part of its present call under the
    queue's lock. An occluded window's frames hidden by the binary: `lactose-platform` reports no
    occlusion. The overload ladder's render half. Rules out building any of them on a guess before
    the row that needs it.
- Driven by: architecture sections 3, 5.1, 5.3, 8.1, 8.2, 8.3, 9.7, 11, 16 and 19; the milestone 2
  plan's rows `frame-design`, `frame-impl` and `measure-m2`, criteria 1, 3 and 4, and decisions 5.1,
  5.5, 5.6, 5.11, 5.16 and 5.18; `docs/verification.md`'s rows on the physics phase stall, the
  keeper's timed wait on Windows, the queue families that present and the reader that stops
  acquiring; `crates/present-api/README.md` (D157), "The triple buffer", "Events and publication",
  "The registration and the frame `app` writes" and "Not in this crate yet";
  `crates/rhi-api/README.md` (D158), "The present thread", "The swapchain", "States", "Timelines",
  "Handles and lifetimes", "The heap and the sampler table" and "Device loss";
  `crates/platform/README.md` (D159), "A client binary, by thread", "The present thread and its
  pump" and "Shutdown"; `crates/render-graph/README.md` (D160), "What each consumer needs",
  "Imports", "Submission" and "Errors and drops", and item 7 of D160's package;
  `crates/renderer/README.md` (D161), "What `frame-design` must still decide", "Regions", "Writers"
  and "Errors and drops"; `crates/task/README.md`, "Graphs", "Scopes", "Workers", "Lanes" and
  "Chaos"; `crates/sim/README.md`, "Runs" and "The world hash"; D64, D83, D125, D131, D136, D144,
  D149, D150, D152, D153 and D156; `docs/proposals/tick-start-macos-27.md`; and the three reviews of
  the design's first draft, by `reviewer`, `reviewer-concurrency` and `reviewer-gpu`, whose findings
  withdrew the frame's own world, the conversion of a failed run into a plain error and a submit
  behind a present on a worker; and the three reviews of its second draft, by the same three, whose
  findings withdrew the join that waits for the render task, for one look, and the showing of a
  frame whose submit was held, for its drop; and the three reviews of its third draft, by the same
  three, whose findings gave the look its wait, up to a margin before the next tick's deadline, and
  showed by the display's own times what the drop leaves in the swapchain, from which the shedding
  rule is proposed; and the three reviews of its fourth draft, by `reviewer-diff`,
  `reviewer-concurrency` and `reviewer-gpu`, whose findings left one frame-critical worker out of
  the frame's job, measured the shedding rule on the M1 and had the reports after a shed passed
  over, and took `VK_KHR_present_wait` out of the display-time report's sources where its completion
  does not follow the display; and the three reviews of its fifth draft, by the same three, whose
  findings had an opener take its own scope's children under the width, had a dropped frame set the
  pass-over as a shed frame does, and had `frame-pace` read the record's greatest width and key its
  flag on the call of the present path that blocks; and the three reviews of its sixth draft, by the
  same three, whose findings had a parked opener look for its scope's children again after every
  wake, had every frame that queues no present set the pass-over, and had `frame-pace` take the
  display mode's exact rate, count its floor run's sweeps and key its flag on a P90.
- Replaced: nothing of D131, whose surface is added to. The milestone 2 plan's decision 5.11,
  "through `-api` traits", and its row `frame-design`, "The traits of `present-api` and `rhi-api`",
  where they are read as traits declared in those crates, and that row's "two offscreen targets or
  more, of which the present thread holds the newest finished one", where it is read as held between
  calls: this merge amends those sentences. Four sentences of merged READMEs, each amended by the
  change that next touches its crate, the facade standing with them as they are:
  `crates/render-graph/README.md`'s "the one lock-free way to hold `&mut RenderGraph` and `&mut
  JobContext` together", a system with a `Job` parameter, `Executor::run_job` being the frame's way
  and a second; its and `crates/renderer/README.md`'s trait that "belongs to a foundation crate",
  the trait being `RenderSide`, `lactose-app`'s; the renderer's "which the frame waits for off the
  frame-critical workers", the frame asking again at its next call instead; and
  `crates/rhi-api/README.md`'s "The present thread holds one at a time, the newest the frame has
  finished", which is so for the span of a call, in a command, its heap slot holding the last
  target's image between calls. No sentence of the architecture is replaced, and nothing of D153 or
  of D157 to D161.
- Addendum (lane task-job, 2026-11-23): built. `Executor::run_job`, `JobRun` and
  `Executor::run_job_width` in `lactose-task`, with the signatures of `crates/app/README.md`'s
  ask, and a `LaneCall` polled after it resolved panics ("a lane call is not polled after it
  resolved"), as a `JobRun` does ("a job run is not polled after it resolved"). What D162 left to
  the lane, and how each was settled:
  - *No name.* `run_job` takes none. Its span is target `whisk`, named `run_job`: the frame is its
    one caller, and a name passed by the caller would tell nothing apart.
  - *Its place in an execution log* is a record of a new kind, `Job` (3), whose key is the job's
    ordinal, drawn from the counter that numbers graph runs, so that runs and jobs are numbered in
    the order the program starts them; its index is 0 and its units `0..1`. The log's version
    stays 1: the kind is new, no record changed, and a log is read by the build that wrote it. A
    replay hands the job to the worker the log names, as it does a graph run's job.
  - *The completion slot reuses nothing.* `JobSlot` (`src/job_run.rs`) is one mutex over the
    job's stage (the closure, then the value, then taken), the future's waker and whether the
    future was dropped. The worker takes the closure out under it, runs it unlocked, and stores the
    value under it; the future takes the value under it; whichever of the two comes second drops
    the value. A queued job that shutdown sweeps is dropped under the abort guard on the sweeping
    thread, its closure first and its `Cancelled` stored after, so the future never resolves
    `Cancelled` before the closure is gone. Its locks are the slot's alone: at the call (below),
    at the take, at the store, at each poll, when the future is dropped unresolved, and once or
    twice in a cancel at shutdown. Every closure, value and waker is dropped or woken outside
    it, a waker that a poll replaces too: a foreign waker's drop may run anything, the slot's
    own calls included. A job does not enter the run registry.
  - *Queued against shutdown.* A submission and shutdown's sweep are a store-buffering pair: a
    submitter queues its entry, issues a `fence(SeqCst)` and reads the flag, and sweeps the
    queues itself if the flag is up; shutdown raises the flag, issues a `fence(SeqCst)` and
    sweeps. `ShutdownFlag` (`src/shutdown.rs`) holds both halves, and `submit_job`,
    `submit_task` and `submit_range` queue through its `queue`, which the model calls; what
    they hand it, the push and the sweep, the model copies. What holds each submission's own
    sweep is a pool test of its own, for a job, a task and a graph's range: a hook that only
    the crate's native tests compile, and not the loom build, sets the flag between the push
    and the read, on the test's own executor, whose one frame-critical worker a job holds, and
    the entry is gone by the time the call that queued it returns, a job's and a task's future
    resolved `Cancelled` by then. Against `crossbeam-deque`'s injector, whose push is a
    `SeqCst` compare-exchange and whose empty steal issues its own `fence(SeqCst)`, and against
    the stand-in deque's lock, the two fences are margin; against the model's queue they carry
    the pair.
  - *How the pool keeps the width* is the README's way, with two queues of the frame-critical
    pool's that hold such work alone (`crossbeam-deque` injectors, one for jobs and one for
    children), and one atomic word that is the count of occupied places and a flag a job holds. A
    worker with no place raises the word by a compare-exchange only while the count is below the
    width and, for a job, the flag is down; it lowers it with a `fetch_sub`, then a `fence(SeqCst)`,
    then reads the queues and wakes an idle worker if one could take from them now. A worker that
    queues such work tells the scope's opener when it is not the opener, then issues a
    `fence(SeqCst)`, then reads the word and wakes an idle worker if a place is free: the
    store-buffering pair of D162's note, each side's write before its read of the other's word,
    with a `SeqCst` fence between them. The opener takes its scope's children from the children's
    queue under its job's place, and the scope wait asks it, after every wake that leaves the scope
    unfinished, whether that queue holds any before it parks again (`Opener::look` in
    `src/gate.rs`; a deque's opener answers no, since only it pushes there). A worker running such
    a child splits what is left of it while the children's queue is empty, the rule a deque's
    range follows with its deque, and pushes the half there. A worker that takes a job while
    `block_in_place` wants it parked puts it back unstarted and gives its place up, which wakes a
    worker for it. The pool's look for visible work counts the two queues only while the word
    admits a worker with no place; a replay places such work by the log and leaves the word alone.
  - *Two such jobs in flight run one after the other.* The flag a job raises keeps a second job
    queued until the first's closure has returned, whatever places are free. So every queued child
    is a child of the one scope that is open, no worker that holds no place has to check an entry's
    scope, and a worker inside one such job never meets another scope's entry or another job; the
    opener asserts it of every child it takes. The frame never has two.
  - *One allocation a call*, as the target: the `Arc` cell that holds the slot, under
    `AllocTag::Task`, on the calling thread. Where std's mutex allocates at its first lock, as on
    Apple targets, the cell's mutex is a second; the call locks it once at once, so that that
    allocation is the task tag's too and is made there. Beside those, a job costs a share of a block
    of the jobs' queue, and a child a share of a block of the children's queue, one block per 63
    entries (`tests/job_alloc.rs`: on the M1, 2,540 allocations for 1,260 calls beside
    `block_on`'s, 2,520 of them the task tag's, and 320 for 20,160 children). The closure runs
    untagged, as a graph job does.
  - *The ban's entry drops `allow-invalid`.* clippy refuses a boundary crate's call, shown once
    with a call added to `lactose-sim` and taken out again: "use of a disallowed method
    `lactose_task::Executor::run_job`", with the entry's reason. With the method in place the entry
    needs no `allow-invalid`: without it clippy says nothing in a boundary crate that links
    `lactose-task` (`lactose-sim`, `lactose-ecs`) or in one that does not (`lactose-math`), and an
    entry whose path does not exist, tried as `run_jobx`, makes clippy print "does not refer to a
    reachable function" in a crate that links it, which `allow-invalid` would have hidden. That
    print is a warning that `-D warnings` does not deny, so it is a sign and not a gate; `cargo
    xtask boundary` still pins the entry by name. Dropped in `crates/core/clippy.toml` and its
    fourteen copies alike; no other entry of the file changed.
  - *loom 0.7.2, as the lane found it.* A plain store on one thread and a read-modify-write of the
    same atomic on another are ordered only in part: a later load, on the storing thread too, may
    read the value the read-modify-write wrote, which no modification order allows, and the width's
    models reported deadlocks that cannot happen. The models' queues push by a `fetch_or`
    into a word of slots, a read-modify-write, and a take is one compare-exchange. Dropping a loom `Arc`
    while a deadlock's panic unwinds panics again inside loom and aborts the test binary, so the
    models that are meant to deadlock share their state through `std::sync::Arc`. An unpark of a
    loom thread that is blocked on a mutex or a join makes it runnable and saves no token.
  - *The proof.* The loom models, each beside the weakened variants that fail it at its bound,
    in `src/models.rs`, module `jobs`: the completion slot against a dropped `JobRun`, exhaustive
    (a worker that keeps the value of a dropped future, and a dropper that leaves it in the slot,
    fail it); a worker taking the job against shutdown, at five preemptions (a cancel that
    resolves before the closure is dropped, and a sweep that forgets the job, fail it); the width
    at two preemptions in three configurations: a width of one on two workers, the main thread
    queueing two jobs while the workers run, failed by the push fence or the leave fence
    dropped, by acquire-release fences and by a count read and raised in two steps; a width of
    two with two jobs on three workers, failed by a job that raises the count as a child does
    and ignores the flag; and a width of two with one job on three workers whose range's half is
    held, failed by the opener's loop as it was, which does not look after a wake; a job queued
    at a width of two while a worker gives back a child's place it took for nothing, at two
    preemptions, failed by the push fence or the leave fence dropped and by acquire-release
    fences; a child that only the wake of a holder's `leave` can deliver, at one, failed by a
    `leave` that leaves the children out of what it checks; and a job and a task queued through
    `ShutdownFlag::queue` against shutdown's flag and sweep, at one, failed by a submission that
    does not read the flag after queueing, by its fence dropped and by the sweep's fence dropped.
    The model's sweep reads a queue before it empties it, as a steal from an empty
    `crossbeam-deque` injector writes nothing; a sweep that always wrote would hide the missing
    fence. Each bound is the smallest that fails every variant of its model, found with
    `LOOM_MAX_PREEMPTIONS` from one. In the two configurations of three workers the jobs are
    queued before the workers start, which keeps their searches within minutes; there, the
    leave fence dropped fails nothing, since a worker that lowers the count always finds what
    was queued long before, and the count raised in two steps needs three preemptions, past
    the bound. Five terms are copies in the models, since loom cannot run `WorkerLocal` or
    `Shared`; the module's doc names each with the native test that holds it: `idle`'s look, by
    a job queued as the one frame-critical worker goes idle, 5,000 times with the gaps swept
    across the window before it sleeps; `WideChildren::look`, by an opener that parked taking
    the halves queued after it parked, over rounds until five sent a part off the opener, and
    the split rule, by a range that reaches a second worker; `WideChildren::park`, by the
    width's occupancy with the opener parked; `JobCell::run`'s flag, by a job taken after
    shutdown began; and the submissions' push and sweep, by the three pool tests above. By
    order, in `src/executor/job_tests.rs`: a job's scope forking `frame_worker_count()` children and one
    more, held, beside a task's `sleep_until` and a graph run that complete meanwhile, on four
    workers and on two, where every child runs on the job's own worker; the opener parked
    beside a full width, its place kept, with a second job held back; a second job waiting
    beside a first that leaves room in the width, by the flag alone; a job queued while the gate
    holds the other worker, still queued once that worker, woken for it, sleeps again; one
    worker. In `tests/jobs.rs`: where the job runs and never inside the call, shutdown before
    and after the start (the job released once a job queued on a clone resolves `Cancelled`),
    the reservation, who drops the value, the job queued as the worker goes idle, and a child
    that crosses to another worker, which the nightly Miri entry runs. A job taken at a closed
    gate is put back, one taken after shutdown began never starts, and a job, a task and a
    range queued as shutdown begins are swept by their own submission, in `src/pool.rs`; a
    record and a replay under chaos with a `run_job` between two graph runs, in
    `tests/chaos.rs`. Each test that review rounds 1 and 2 asked for fails against the mutant
    it was asked for. The suite, its 39 models and variants with the 25 of `jobs`, took 390 s of
    wall time on the M1 in release (`cargo test -p lactose-task --features loom --release`, load
    averages 17.51 before and 14.74 after), against 303 s at 3.7 before the three models of
    review round 1, which with their variants take under a second of it at their bounds (0.97 s,
    at a load of 6.2, for them and three older variants together): the rest is the load of
    other agents' builds. Its longest models are the two width configurations of three workers;
    the nightly job's runner has fewer cores, and its sixty minutes also hold
    `lactose-input-host`'s and `lactose-net-host`'s models.
- Addendum (lane `task-alloc-flake`, 2026-11-24): `tests/job_alloc.rs`'s
  `a_job_allocates_its_cell_and_a_child_a_share_of_a_queue_block` failed under load with a
  correct pool, through two costs that are paid once and that its warm-up of 252 jobs did not
  always pay. A frame-critical worker's scope arena allocates its chunk and its list of chunks
  at the first scope the worker opens that forks, and the scheduler chooses which worker takes
  a job, so a worker that took none of the warm-up's jobs paid them in a measured window. A
  frame-critical worker locks the timers' mutex whenever it goes idle. Where std's mutex is a
  pthread mutex, as on Apple targets, that mutex is allocated at its first lock by any thread,
  once on each thread that races to it, and under load no worker may have gone idle before the
  windows. The warm-up now runs until every frame-critical worker has opened a scope that
  forks, and then waits once on a sleep, whose registration takes that first lock on the test
  thread. The window that measures what a mutex's first lock costs is counted under the task
  tag, so that it holds the test thread's allocations alone. A second cell per call, an
  allocation per fork and one per stolen child each still fail the test. How often the old
  test failed depends on the machine's state. The lane's figures, beside eight CPU-bound loops:
  the old test failed 100 of 600 runs at load 24 to 35, and the new one passed 1,000 nextest
  stress runs at load 23 to 27 and, after review round 1, 500 more at load 17 to 26. The
  reviewer's: main's unchanged test passed 1,500 nextest runs at load 28 to 35, and only an
  instrumented copy reproduced the arena's cost, in 6 of 1,200 runs.
- Addendum (lane `frame-impl`, 2026-11-25; round one): *the frame in `lactose-app` is
  implemented, with no public signature changed.* Every `todo!()` of `src/shown.rs` is written,
  and the app README's status lines say so. What D162 left to the implementation is settled so:
  - *`held` is the call's state when the frame's job returned.* On a shared queue the hold
    awaits the present call before `submit`; it looks once at the call, and a frame is
    `held`, and dropped, where that look finds the call still out. The race between the
    job's return and the call's is not observable from outside, so the test that holds a
    frame retries with a doubling release delay until one frame is held, and asserts that
    every try before it queued its call.
  - *A render task whose job a shutdown dropped unrun resolves `Cancelled` itself.* The job's
    closure held the render side, so nothing is handed back; a paced frame met by a shutdown
    fails with `Cancelled` and `ShownKept::Nothing`, whether the task's join or the frame's
    `Sleep` reports it.
  - *A full pass is known by the sink's freshness, not by the pass's rows.* A new sink is owed
    in the README's four cases and no second reset follows a full pass that left rows out.
  - *`lactose_present_api::setup` runs after `lactose_physics_api::setup`*, beside its
    `register_types` after `lactose_anim`'s and its `register_systems` after
    `lactose_anim::register_systems`, for every world kind. The four components it registers
    are in every world's registry, so `tests/schema_record/engine.txt` gains them, and the
    engine's `ProtocolHash`, which covers them, moves from 0x1458_0671_8FB1_1F86 to
    0xB439_7FA7_135F_B2DE (`tests/proof/registration.rs`, verification row 98). No world
    hash that SOUR records moved.
  - *`Shown::stop` logs a render-side error it ends with at `warn`*, and hands the render side
    back.
  - *The width of `run_job` is counted at a moment.* On three frame workers the frame's job
    and its children occupy two workers at most at any moment, but which worker is the second
    may change within one scope, so section 6 asserts the peak of children running at once
    against `run_job_width()` and that two children that wait for each other meet on two
    threads; it does not assert that the children ran on two distinct threads in all
    (`crates/task/README.md`, "The width").
  - *The mover is `game-sim`'s `Orbit`*, a function of the tick alone: no state accumulates,
    so a rollback, a load and a full pass place a row where an unbroken run does. `game-sim`
    gains `lactose-math` and `lactose-physics-api` and moves from the base group of
    `tools/xtask/ci-policy.toml` to the physics group. `game-sim` spawns no row with a mesh
    for the headless binary: the tests' session applier spawns the three rows with
    `MeshInstance` and `Orbit`, so that the headless binary's recorded stream is unchanged.
  What holds it is the README's "Proof for the shown frame": section 5 of `tests/shown.rs`
  (criterion 3(a) and (b)) and section 6 (`run_job` on two frame workers and on three), and
  `tests/frame/`, the states, the waits of a paced frame, the protocol, the shedding rule and
  the ends of a run, over a render side and a present side with no device that log their
  calls and answer as each test scripts. Every wait is bounded at ten seconds by a clock that
  is no worker's.
- Addendum (lane `frame-impl`, 2026-11-25; round two): *the binary `lactose-app-client` is
  built, with no public signature of `lactose-app` changed.* It joins `[feature_roots]` and
  `[harness]` in `tools/xtask/ci-policy.toml`. What D162 and decision 5.1 left to it is
  settled so:
  - *The swapchain is made beside the device, in the same main-lane call* ("What
    `lactose-app-client` wires", step 2), at the window's size, and handed to `wire`, which
    the binary and the tests on null share (steps 4 to 6). The present side resizes at its
    first call and at each change of the frame's extent, behind its last read, and rewrites
    a target's heap slot, behind the same wait, whenever the image is not the one the slot
    holds, so an extent that changed and came back with the frames between dropped still
    rewrites it.
  - *The present side reads each target through heap slots 0 and 1* (`HEAP`), one per
    target, with a sampler of its own, and signals a timeline of its own as each present's
    `read`. The device is asked for `HEAP_SLOTS_DEFAULT` and `SAMPLERS_DEFAULT`, the
    capacities the cooked shaders are compiled for.
  - *`PresentReport::waiting` is the present side's count*: of the presents made before the call,
    those whose read is reached and that no display-time report has named, neither they nor
    a later one; `None` where the swapchain has no source of display times.
  - *The fixed-frame mode waits for each step's point*, within ten seconds, so that every
    step draws, and a step that does not draw fails the run. Its scene is `game-sim`'s,
    `game_sim::scene`, the client's `sessions`: a join spawns seven rows a seventh of a
    420-tick period apart on a circle of four metres, each with `MeshInstance`. The last
    frame is held to the CPU reference at a margin of a quarter of a pixel, whose reasoning
    is `reference::MARGIN`'s documentation; the counts are the reference's.
  - *The binary logs the device and its queue layout at start*, and its `Outcome` counts
    the frames queued, held, shed, dropped and busy. On the M1 MoltenVK's window device
    gives the present role a queue of its own and KosmicKrisp's shares the graphics queue,
    so both layouts run there without forcing.
  - *`tools/cook/tests/shader.rs` lists the client's shader*, since a shader added under
    `shaders/` changes the cook's fixed list.
  What holds it is `lactose-app-client`'s README, "What proves it", and the app README's
  table of what that package holds: criterion 3(c) on null under SOUR; the run on null on
  each queue layout through drawn, hidden, held and dropped frames, the extent going E1,
  E2, E1, and present calls that make no submit, refused nothing; the present side alone on
  null; the count over scripted reports; criterion 1 on the M1 under both drivers with each
  validator's canary and its four mutations; and both queue layouts under synchronisation
  validation, by a probe whose presents are slowed, with no message. Two findings were left,
  both closed in fix round 1 and fix round 2:
  `cargo xtask features` failed, since the window's dependencies ask `bitflags`'s `std` in
  the boundary's tree (verification row 232), and `Renderer::drop` waited on a timeline the
  graph's drop destroyed, which logged a `warn` at every clean shutdown. Criterion 1 on the
  laptop is owed, the owner's.
- Addendum (lane `frame-impl`, 2026-11-25; fix round 1): *round one's two reviews are closed,
  with one change of behaviour and no public signature changed.*
  - *A frame with no window leaves a starvation as it found it.* It asks nothing, so it is no
    answer from `open`; before, it ended the starvation, and the next frame with a window
    that found no region open deferred again for up to the bound. A frame busy after a
    starved one, before it asks, defers within the bound as any frame does, and the frame
    after it is starved still; the app README says both.
  - *What the reviews found untested is under test*: a frame busy at step 2 behind a task
    whose own frame was dropped for a call still out; a limit that arrives while step 2
    waits for a held `draw`, and while step 3 waits for a present call held on a shared
    queue, which the executor's timer ends; criterion 3(a)'s check over the draw's return
    as well as its start; section 6's children on threads other than the job's, at most
    `width - 1` at once; a run of shedding frames, bounded at four frames a call. Each fails
    under the reviewers' mutant for it, save section 6's new bound: the breach it is for frees
    the job's place while its opener parks, and the one mutant of the width tried fails the
    peak's assertion before it.
  - *The held render task's gate is held where `lactose-app` can break it*: the protocol test
    runs the physics step's `block_in_place` on every tick beside the held task. What is left
    is `lactose-task`'s (the row after 241).
  - *`bitflags` is pinned with `std` in `lactose-physics-rapier`*, through the workspace,
    provisionally: the window's dependencies ask `std` in any root that links a window, so a
    boundary crate asks it too and every root's boundary tree is alike (verification row
    232). `crate-tiers.toml` lists it among the crate's direct dependencies.
- Addendum (lane `frame-impl`, 2026-11-25; fix round 2): *round two's two reviews are closed;
  no public signature of `lactose-app` changed, and `lactose-app-client`'s `Waiting` is no
  longer public.*
  - *Criterion 1 holds the records to what extract handed the renderer.* The render side
    records each call extract makes into its sink and mirrors what the sink keeps
    (`crates/present-api/README.md`, "What the sink keeps"). At the fixed-frame mode's last
    frame the records the device's scatter wrote below the slot table's extent are held to
    those placements, liveness slot for slot and a live record's previous and current
    placements bit for bit; the scene's seven instances must be live; the reference is
    rasterised from the placements, not from the records read back, and each instance must
    be surely drawn at some pixel. A record above the extent was never written: it is neither
    copied nor read. The scatter writing nothing or two slots swapped, a join suppressed and
    a scene of six rows each fail it, as decision 5.1's four mutations do, under both of the
    M1's drivers with the validators.
  - *Null keeps what it would refuse pending.* The tests' device answers `timeline_value` on a
    present's read timeline with what a wait last saw, so each read stays pending until a
    wait sees it; the render side's take-back of a target, the present's wait for the frame
    and a slot's write each then meet a pending submit, and null refuses each without its
    wait. The present's wait is shown on `ClientPresent` alone, since the render side's own
    call observes its frame's point right after the submit. A gate timeline signalled from
    the host was not used: null holds a present whose wait is undecided for a second and
    then refuses it, so a gate let go later races that bound.
  - *The shutdown keeps the platform's order on every path that made a device.* `exit` is
    queued as the frames end, and before step 5 on a start that failed after the device was
    made (fix round 3); both failed waits of the fixed-frame mode stop the world; the render
    side's drop, step 4, runs on a thread of its own within ten seconds. Past that bound what
    the drop holds keeps the window and the pump never returns, so in either mode the run
    logs the error and ends the process with status 1, its teardown not run (since fix round
    3; the paced mode stayed open before it, under the pump's warning, to be killed).
  - *The fixed-frame mode counts its frames as the paced mode does*, queued, held, shed and
    dropped, so round two's claim that `Outcome` counts them holds in both modes; `busy` is
    zero in the fixed-frame mode, whose steps are joined. A step waits for its own frame's
    point and not for the present call before it, so most fixed frames find that call still
    out, and how many varies from run to run: one run of criterion 1 on the M1 at fix round
    3, 600 frames, queued 73 and dropped 527 under MoltenVK, and queued 300 and held 300
    under KosmicKrisp (load 17.02 22.42 20.16 before, 13.58 21.29 19.81 after). Across this
    lane's and the reviewers' runs MoltenVK queued 67 to 241 of 600 and KosmicKrisp 300 to
    348, so no split is a baseline.
  - *`Renderer::drop` waits for nothing* (`lactose-renderer`, edited by this lane under its
    brief): the graph's drop, before it, waits for the last frame's point and destroys the
    timeline, and the renderer's wait on that destroyed timeline logged a `warn` at every
    clean shutdown. A test on null finds a clean shutdown logs nothing on any thread, and
    fails with the wait restored.
  - *The present side holds heap slots 0 and 1*, with no allocator at milestone 2;
    `crates/renderer/README.md` says so beside "no stage uses the heap". A resize that fails
    with a driver's error forgets the acquired image, as `Swapchain::resize` says; `close`
    destroys its sampler and logs each refused destroy.
  - *`bitflags`'s pin is kept*: `crate-tiers.toml` lists it among `lactose-physics-rapier`'s
    direct dependencies, and `cargo xtask features` and `cargo xtask boundary` pass
    (verification row 232).
  Not shown here: a GPU that hangs, in either mode, since no device here hangs on demand (a
  unit test shows the bounded drop, and the exit is read, not run); a frame torn after its
  submit, on a device; and a run that mounts a pack set.
- Addendum (lane `frame-impl`, 2026-11-25; fix rounds 3 and 4): *round three's three reviews
  and round four's found the branch ready to merge, and their minors are closed; `Wired`
  gains a public field of a new type, `PresentBarrier`, and no other public signature
  changed.*
  - *A call that fails after its acquire keeps the acquired image* for the next call, unless
    the device is lost: a present refused by any rule, as `Swapchain::present` says ("After
    either refusal the image is still the acquired one"), and, since fix round 4, a present
    encoder that cannot be made. A refusal as pending is the next call's to retry and any
    other error fails the frame. After the acquire only a lost device gives the image up;
    before it, a resize's driver error does, as `Swapchain::resize` says.
  - *Past step 4's bound the process ends in either mode*, since what the drop holds keeps
    the window and a close no longer ends the pump; `exit` is queued before step 5 on a
    start that failed after the device was made.
  - *`Wired::barrier` is a `PresentBarrier`*, which the shutdown does not need: its one
    method, `passed`, queues a no-op on the present lane, which runs once every earlier call
    has been replied to, and exposes nothing else of the lane. The null tests await it,
    after the present calls' last swapchain call, before they name a step, so no name rests
    on the present thread's pace (reviewer-concurrency's `reply-late` probe passes).
  - *What the tests now hold*: a present refused by `Rule::State`, and a present encoder
    refused once, each followed by a call that presents the same image
    (`refused-present-forgotten`, the old arm, fails the first; the code before fix round 4
    fails the second); a heap slot written anew after a call that made no present waits for
    the last read, not the one before it (`slot-wait-stale`); a target's make refused at a
    change of extent tears that frame alone and every target is destroyed
    (`r3-m3-slot-kept`); a clean shutdown logs no warning on any thread
    (`r3-close-warns-on-its-thread`); the lag test runs on both layouts; the records are
    held to the placements by their bits. The bounded waits of both test packages read their
    bound before they poll the wait, so the two limit tests of `lactose-app` fail whenever
    the limit's timer wakes nothing (`timer-never-wakes`: both fail at the bound in each of
    10 iterations, load 21.89 19.60 18.94 before and 20.49 19.67 19.03 after).
- Addendum (lane `measure-m2`, 2026-11-26; round one, as fix rounds one, three and four leave
  it): *`cargo xtask measure` gains `extract-50k`, `remote-upload-5k` and `record-stall`*, the
  ignored tests `extract::cost_of_extract_at_50k_dirty_rows`,
  `upload::cost_of_the_remote_upload_of_5k` and `stall::the_record_beside_the_physics_phase`
  of `lactose-app-client`'s `integration` target, selected by module path (D150). Times are
  printed, never asserted. What the plan left to the lane is settled so:
  - *A measurement on a device runs on the pinned driver with no layer.* The tool's
    environment for it clears the inherited variables `cargo xtask gpu` clears (`CLEARED` and
    `CLEARED_PREFIXES` in `tools/xtask/src/vulkan.rs`), points the loader at the driver
    `--driver` names (MoltenVK on macOS, the system's elsewhere) and disables every implicit
    layer; `--adapter` chooses the GPU by name. `cargo xtask gpu` runs the two device tests
    short under its validators, whose figures it discards; a device message fails either run.
  - *The header is read from `vulkaninfo`*, run under that same environment: the device, its
    driver, the API versions, the loader, and the ring's memory type as the rule of
    `lactose-rhi-vulkan` picks it from the device's types. No surface reports the type the
    ring's buffer was given (verification, the row after 245). The SDK's directory is
    written `<sdk>`, so a file names no directory of the machine.
  - *`--no-device` leaves the device measurements out of `--all`*, and the `measure` workflow
    passes it: its runners have no Vulkan device.
  - *`lactose-net-host`'s reader counts its retried reads*: the reader's `retried_reads`
    counts the reads a write overlapped, each once, by one `Relaxed` add made on a retried
    read alone, so a read that is not retried costs what it did; and its `bytes` is the slots'
    footprint (`InterpolationReader`). Row 102's figures read them. A unit test drives the
    reload path's count deterministically, the stress test holds the count to at most one a
    read, and one reader racing a writer on one slot over 2,000,000 pushes is counted at least
    once.
  - *`record-stall` reads the physics phase from the spans*, by a tracing subscriber the test
    installs: from the first entry into `physics_api::sync`, `step` or `write_back`, matched
    by name in the executor's node spans and `lactose-ecs`'s system spans, to the last exit,
    so the phase is all three. Each record is one `run_job`, as the shown frame runs its own,
    on `ClientRender` over null, timed from the job's start, with its start wait from
    `run_job`'s call beside it; the record loop ends when the stepping thread does, so a tick
    that panics ends the test. The Windows item of row 21 needs a stamp inside `lactose-task`,
    which this round does not add.
  - *`extract-50k`'s parts are differences of medians*, signed, so noise larger than a part
    reads below zero rather than as nothing. Its figure a dirty row (`w1.dirty_row_ns`) is the
    one-worker median of the ring alone over the moved rows: the snapshot part copies every
    presented row on every pass after a tick, whatever the dirty count. The 10,000 presented
    rows are the lane's choice, the plan naming no count (`presented.chosen_by`).
  - *A timed pass, record or tick is timed inside its bounded future*, from its first poll, so
    the keeper thread `bounded` spawns is outside the time.
  - *`remote-upload-5k` records each frame's mode.* Each job first times a fixed chain of
    dependent `black_box` multiply-adds (safe code, no FFI), and each frame is classed by its
    chain against the fastest seen across the paced and the unpaced run: `full` under 1.25
    times it, `reduced` under twice, `half` at twice or more. The bands are relative to that
    fastest chain, not to a core's rated clock. The file flags a run whose unpaced control has
    under half its frames `full` (`calibration.flag`): a fastest chain the busy control cannot
    hold. A run slowed throughout, under Low Power Mode or a thermal limit, has a slow fastest
    chain and a control nearly all `full` against it, which no band read against the run's own
    chains can tell. The file gives each band's share of the frames and its medians of the
    frame, the batch call, the conversion and the write beside the overall ones, and an
    unpaced control, the same frames back to back with no timer. On the M1 a light job paced
    at 144 Hz on a frame-critical worker (`USER_INTERACTIVE` QoS) runs much of a run on an
    efficiency core or at a lower clock, and the paced median follows the share of those
    frames, whatever the load (review r1's S1 and C1).
- Addendum (lane `measure-m2`, 2026-11-26; round two, as its fix round leaves it): *`cargo
  xtask measure` gains `gpu-cost` and `triangle`*; `frame-pace` and `record-stall`'s Windows
  item are not built. What the plan left to the lane is settled so:
  - *`gpu-cost` runs once under each of the host's drivers*, MoltenVK and then KosmicKrisp on
    macOS with no `--driver`, each driver's pair of files named and headed for it
    (`gpu-cost-<driver>-<machine>-<date>`). It is the ignored test
    `gpu::cost_of_draws_and_pipelines` of `lactose-app-client`'s `integration` target, run
    with every layer off as the other device measurements are. The record runs on a thread
    named `record`, the submit on the test's, and each way's figures name both threads.
  - *Source-cold is a source the command writes for each run.* `cargo xtask measure` writes
    `salted.slang`, 96 pairs of entries each folding a link-time constant into its own
    literal, and its link module giving that constant a salt from the clock, cooks it with the
    pinned Slang before the test's window opens, and hands the test the cooked directory
    (`LACTOSE_MEASURE_SALTED`); each driver's run has its own salt, so neither driver's cache
    nor the system's shader cache has seen its code. Specialisation-cold is
    `shaders/measure/cost.slang` under 96 values of a specialisation constant both stages use
    whole, salted for the run from 32 bits of `RandomState`'s hasher. Cold means cold in the
    Vulkan pipeline cache: Metal's per-user shader cache sits below it, whose hits the
    pipeline cache's feedback cannot show, so under KosmicKrisp a set is new to it only as its
    salt's values are unlikely to have been drawn before. The reloaded set is a second device
    started from the first's cache bytes making the source-cold set again. Each set records
    the stage hits and misses the device counted. `cargo xtask gpu` runs the test short under
    its validators without the salted source, so the source-cold set is skipped there.
  - *The engine's shaders are cooked once a run* (`slang::cook`, which `cargo xtask gpu` now
    shares) into `target/measure/shaders`, for `gpu-cost` and `triangle` together.
  - *`triangle` is criterion 1's file, not a test.* Under each of the host's drivers it runs
    each canary of `cargo xtask gpu`'s plain validators in a process of its own, and under
    MoltenVK Metal API validation's through the Metal script, then the client binary, built
    in release, `--fixed 600`, under the environment `cargo xtask gpu` gives its tests. Each
    is judged by `vulkan::judge`, decision 5.10's rule. The run also fails without an
    `Outcome` line, without the comparison, with a slot of no pixel surely its colour, or
    with a line logged at warn or above. The file records each canary's word, the
    `Outcome`'s figures and the criterion, `met` or why not. The split of the frames that
    drew between queued, held, shed and dropped is named as one run's. The measurement
    fails after writing its files where the criterion is not met. It presents, so it needs
    an unlocked screen and a display held awake. A host with no layer pinned for it
    (Windows) cannot run it, so criterion 1 on Windows (verification row 243) needs a
    Windows pin in `tools/xtask/vulkan-layer.toml` first.
  - *`lactose-rhi-vulkan` gains `Timestamps`*, an addition to the surface D163 gives the
    crate, outside `lactose-rhi-api`: a pass's GPU time is a cost, and a cost changes no
    signature of the facade. `VulkanDevice::create_timestamps(role, count)` makes a timestamp
    query pool for one queue role, reset on the host. `Timestamps::write(encoder, index)`
    records, outside any pass, the reset and write of one timestamp into an encoder of that
    role, and the encoder holds the pool until its submit completes. `Timestamps::read()`
    gives each in nanoseconds of the GPU's clock, `None` until written and made available.
    `Timestamps::valid_bits()` gives the queue's valid bits; with none, a write records
    nothing and `gpu-cost` gives host time alone and says so. `Timestamps::elapsed(earlier,
    later)` subtracts two reads modulo the valid bits, so a pair the clock wrapped between
    reads its span; a reused timestamp reads its previous write until the GPU runs the new
    write's reset, which `read`'s doc and `SAFETY.md` say. Both M1 drivers may latch a
    timestamp at a boundary of a Metal pass near its write, not where the queue's order puts
    it. MoltenVK writes it as a Metal pass of its own: with the first in an encoder of its own
    and the second in a render pass's encoder after the pass, in one submit or with the first
    in a submit of its own, it latched the second at a quarter point of a 21 ms pass in some
    rounds (0.24 or 0.75 of the host's time). KosmicKrisp read that pass in every layout
    tried, and around a dispatch it read under 0.12 ms with both writes in the dispatch's
    encoder. The layout `gpu-cost` uses is each write in an encoder submitted alone, the
    work's submit between them, each submit waiting on the one before; the device tests
    `timestamps_around_a_lagging_dispatch_read_its_lag` and
    `timestamps_in_submits_around_a_lagging_render_pass_read_its_lag` hold it under both
    drivers, both around work timed on the device to last about 100 ms (lane `lag-hold`), the
    second over 16 rounds, each read between 0.8 of its own round's host time less 2 ms and
    that host time, a band a quarter-point latch fails once a round lasts 40 ms on the host,
    which each round is held to first. The
    pair reads the work with the queue's handoffs between the three submits, which
    `gpu-cost`'s `clear` set, a render pass with its clear alone, reads by itself. MoltenVK
    makes a result available in the command buffer's completion handler, about 1.6 ms after a
    wait sees the submit's signal, so a reader polls `read`.
  - *`record-stall`'s Windows item needs more than a hook.* Both of its instants are inside
    `lactose-task`: the end of `Pool::open_gate` and the first job a worker runs after a
    park. `gate::Hook` and the pool's hooks compile only in `lactose-task`'s own unit tests
    (`cfg(all(test, not(feature = "loom")))`). `record-stall` is a test of
    `lactose-app-client`, which links `lactose-task` as an ordinary dependency and reaches
    none of them. A stamp it can read is a public, always-compiled surface of `lactose-task`
    (two process-wide hooks, each a `Relaxed` load where it is reached), or the same surface
    behind a cargo feature, which unifies across the workspace's builds. Either is an
    interface decision for `lactose-task`, so row 21's Windows item stays owed.
- Addendum (lane `measure-m2`, 2026-11-26; round three, as fix rounds two, three and four
  leave it): *`cargo xtask measure` gains `frame-pace`*. What the plan left to the lane is
  settled so:
  - *The stamps are the client binary's own, behind one flag.* `lactose-app-client --stamps
    FILE` (with `--time-scale THOUSANDTHS` and `--minimised`, each refused beside `--fixed`)
    takes every instant the file reads into a list behind one lock and writes it when the run
    ends, one line a stamp. Each site loads one process-wide `AtomicBool`, `Relaxed`, first
    and takes nothing while it is unset; nothing is `unsafe`. The stamps are a private module
    of `lactose-app-client`, and no public item of `lactose-app` is added: the frame is
    stamped in the closure the binary hands `Shown::frame`, the job, `draw`, the submit and
    its latch in the binary's render side, the present call's parts, its driver call's start
    and the display times in its present side, and the writer's closure where the binary hands
    it to `lactose-presentation`'s `upload`. A recorder is stamped by a tracing layer on
    `lactose-render-graph`'s `pass` span, installed only when the run takes stamps
    (`install_log`), so a run without them installs the plain log alone. `install_log` must be
    the process's first subscriber and returns whether it was: the file records `info
    recorders installed` or `absent`, a run whose recorders are absent warns and reads its
    width and longest job as unread, and the binary exits 1 where a subscriber was set before
    it. The binary stamps `JOIN_MARGIN` and `SHED_DEPTH` into the file, and the tool reads
    them from there. A file without `JOIN_MARGIN` says so (`unread: no join_margin_ns`), so
    that it does not read as a run in which no join waited to its limit; a file without
    `SHED_DEPTH` says so too (`unread: no shed_depth`), which stops reading 3's comparison
    with `SHED_DEPTH`, and nothing more.
  - *The floor run's scale is whole thousandths*, as `lactose-sim`'s `TimeScale` holds it: the
    greatest below half the display's rate in ticks, `floor(1000 × rate / 2 × 0.999 ×
    TICK_PERIOD)`, 499 at 60 Hz (0.499, not the plan's 0.4995), so its frames are two
    thousandths slower than half the rate and sweep a refresh in about 8.3 s; TICK_PERIOD's
    truncation to whole nanoseconds gives 998 at 120 Hz.
  - *The display's rate is read on macOS alone*, by `tools/xtask/display/rate.swift`: every
    active display, the main one marked, each with its mode's rate
    (`CGDisplayModeGetRefreshRate`), its display link's nominal period and its screen's
    greatest frames a second; the file takes the main display's mode unless it is zero, then
    its link's, and lists the others. No floor run is made for either of two causes, which
    `floor` names. Off macOS `lactose-rhi-vulkan` has no host clock to pair display times with
    (`host_clock` is `None` there), so the swapchain reports none, and on Windows and Linux
    the file prints "no floor: the swapchain reports no display times"; on macOS, where the
    script fails, it prints "no floor: the display's rate is unread". The latch is then read
    against no floor: a refresh fitted to the real-time run's display times is a multiple of
    the refresh wherever the display is faster than that run's 60 Hz frames, so none is taken
    from it. The refresh a swapchain reports (`VK_GOOGLE_display_timing`'s `refreshDuration`)
    is not recorded: `lactose-rhi-api` does not expose it.
  - *The grid test is D162's*: the display mode's refresh refined by a least-squares line
    through the floor run's display times against their rounded indices, its period bounded to
    five parts in 10,000 of the mode's; it holds where 99 in 100 of the display times lie
    within a tenth of that period of one phase, and is refused where the free fit lands
    outside the bound or more lie further. The free fit's refresh and its distance from the
    mode's in parts per 10,000 are given beside it. The sweeps are the latches' phase against
    the free fit, unwrapped, and a floor run that swept fewer than twice is made again
    (`floor_again`) with its frames set from that fit.
  - *Width is counted by thread, not by slot*: the job's thread from the job's start to
    `draw`'s return and every other thread inside a recorder or a closure, merged per thread
    and swept; the executor names no slot to a closure that does not ask.
  - *Reading 1 counts the submits that began during a present's driver call*, each submit
    stamped from its call to its return and each driver call from its start to its return, and
    gives the count and those submits' figures beside it (`submit.began_during_driver`,
    `submit.began_during`, and the others `submit.began_outside`). A submit that began before
    a driver call and ran on into it meets the call by its own length, and on a serialising
    driver it is the call that would wait, so it is the submit's own cost. It is counted on
    every queue layout, as D162 reads it on every layout: on two queues a driver that
    serialises its queues can make a submit wait too. On a shared queue the reading is a
    defect to report where the P99 of the submits begun during a driver call is as long as the
    driver call's. On two queues beginning during one is no wait by itself, a submit's cost
    there being its own encoding, but those submits may have waited, and the reading is a
    defect to report only where their P99 exceeds the P99 of the submits begun outside one by
    more than the latter's spread from P50 to P99, the submit's own variation in the same run;
    the excess is a figure (`submit.began_during.excess_p99_us`), written as under where it is
    negative. A long submit begun outside a driver call is the submit's own cost and is
    recorded, which under MoltenVK 1.4.2 is the driver's encoding inside `vkQueueSubmit2`
    (review r3: none of 3,601 submits overlapped a present call).
  - *A present call's parts sum to it*: its own waits (both timeline waits, the resize, and
    the encoder's drop at the call's end, which waits for the present's submit and so for the
    frame's GPU work and the blit), the acquire, the record (the encoder's creation and the
    blit's recording), the driver's call (`Swapchain::present`: the wait for the image's
    last-present fence, then the submit and the present under the queue's lock) and the rest.
    The drop's wait has no bound; this lane times it and changes nothing of it (review r3's G6
    is another lane's).
  - *The lateness is read at its P99*, against D156's 50 µs and D144's 1 ms as criteria read
    at P99 (review r3's S2), with the count of frames over the criterion a figure beside it,
    and each lateness is split into the timer's wake (the deadline to `Shown::frame`'s call)
    and the engine's start (that call to the first tick). The frame before a late one is
    classed by what it deferred (`first`, `busy`, `waited`, `torn`, `nothing_joined`), or by
    its return: `joined_at_limit` where its call returned at or after this frame's deadline
    less `JOIN_MARGIN`, so that its join waited the whole margin, and `joined` where it
    returned sooner. The lateness after a `joined_at_limit` frame is the `JOIN_MARGIN`
    reading.
  - *Reading 3 counts the presents not yet displayed*: `undisplayed`, each earlier present's
    own display time against the call's start, is read against `SHED_DEPTH`; `waiting`, which
    also counts presents displayed and not yet reported, is given beside it. A display report
    earlier than its present's return (MoltenVK files a reading of its own clock for a
    drawable with no presented time) is dropped by that order and counted; a present with no
    report kept is counted missing, those dropped by that order and a run's last presents
    among them, display times being read at the next call's start. A run with no display times
    reads its latch phase as unread for that reason. The latch's median age at the display
    depends on the latches' phase against the refresh, which the file gives (`latch_phase`).
  - *What the file cannot read is said in its header*: whether the window was occluded,
    `lactose-platform` forwarding none of winit's `WindowEvent::Occluded`, and whether another
    client drew; and why a driver reports no display times: `lactose-rhi-vulkan` reads them
    from `VK_GOOGLE_display_timing` alone, D162 admits `VK_EXT_present_timing` and
    `VK_KHR_present_wait`'s completions only once a run shows they follow the display, and
    KosmicKrisp offers neither of the first two. Reading the occlusion is owed by whichever
    lane forwards `WindowEvent::Occluded` from `lactose-platform` (review r3's G10).
  - *The minimised run is made on Windows alone*, the platform `MainThread::set_minimised` is
    asked of before the first frame.
- Addendum (lane `present-encoder`, 2026-11-26; review r3's G6, as its fix round two leaves it):
  *the present call keeps its encoders.* The part named above as the encoder's drop at the call's
  end is gone. `ClientPresent` holds each submitted encoder with the read its submit signals. As a
  call begins, once `reached` has been read, every one whose read is reached is reset and kept free;
  the call records into a free one, or into the oldest, reset behind the bound's wait, or makes one
  where none is free, and a pending encoder is never dropped by a call. The side holds four at most
  in all (`ENCODERS`): a call that holds four submitted, none reached, waits within `PRESENT_WAIT`
  for the oldest one's read before its acquire, and a timeout presents nothing. Four is reasoned and
  not measured: a present waits on the device for its frame's point, that frame waits for the read
  of the call before last, or, for a new image, which waits for no read, the side waits for that
  read itself before the slot's write, and the renderer's two regions open a frame only once the
  point of the frame two submits before it is reached, so where every call presents at most three
  reads are pending as a call begins. A kept encoder holds what it recorded until its reset: the
  target, the swapchain image and through it the swapchain, a retired one after a resize among them;
  the reset at each call's head lets those go once the read is reached. A new image's heap slot is
  written behind the read of the last present that declared that slot, and not behind the last read,
  which the other target's present renews each call: with the GPU behind by more than
  `PRESENT_WAIT`, a slot that waited for the last read was never written and its target never
  presented (review r1's G3). A present that submitted nothing gives its encoder back reset, kept
  free; on a lost device every encoder is reset, which a lost device accepts, and dropped. So a
  call's `waits` are the resize's, the slot's and the bound's, none for its own submit, and its
  `record` includes the encoders' resets. `close`, after its bounded wait for the last read, drops
  the encoders, then empties the heap slots and drops the swapchain, whose drop is bounded: past the
  bound a pending encoder's drop waits for its submit with no bound in `lactose-rhi-vulkan`,
  accepted on the close path, which runs on the present thread after the host has signalled every
  point it owes (`crates/platform/README.md`, "Shutdown", step 2), and the slots are then emptied
  behind every submit. Neither `lactose-rhi-vulkan` nor `lactose-rhi-api` changed. `cargo xtask gpu
  --client` runs the release client on a window under each driver's validators, as shipped and with
  each present lagged by extra passes (`--extra-present-passes`, 100 under MoltenVK and 200 under
  KosmicKrisp) so that calls begin with their oldest read pending, and fails a lagged run in which
  none did; against a side that resets an encoder one read early, with `lactose-rhi-vulkan`'s
  refusal of a pending reset removed, its lagged run failed under both drivers
  (`VUID-vkResetCommandPool-commandPool-00040`) and its plain run passed (review r1's G1). The side
  counts the resets of an encoder it read as reached that the device refused, and logs the count at
  its close beside the pending figure; the gate fails any run whose count is above zero, so that the
  same side with that refusal kept fails its lagged run under both drivers too, where the refusal
  was silent (263 refused in 135 calls under MoltenVK, 369 in 214 under KosmicKrisp; its plain run
  refused none and passed; review r2's G4). KosmicKrisp's lag stays at 200: its figure there was 17
  to 81 of 209 to 247 calls over six runs, and 300 and 400 passes, three runs each, left 2 calls of
  110 to 170 with their oldest read pending, the frame finding the GPU busy for 129 to 188 of 301
  frames (review r2's G2). A screen locked before a client run fails that run, unrun, and the gate
  exits 3 only where such runs are its only failures, else as failed; the lock is read again after
  each run and named with it (review r2's G1). `cargo xtask measure frame-pace` in the lane's
  alternated runs on the M1 (not the record), three pairs per driver, each run in its own hold of
  the GPU lock, the before arm being `713aaf3` with cddd606's `present.rs` and a no-op
  `set_extra_passes`, and the after arm `713aaf3`, on the built-in display at the main display's
  mode of 60.000000 Hz with no other display, as each run's file records, no other agent's GPU or
  window run beside it, the lock being held, and whether another client of the GPU was drawing not
  read (review r2's G7), at P50, the range over the three runs of each arm: under MoltenVK 1.4.2 the
  waits fell from 591.7 to 702.9 µs to 0 µs and the record from 54.3 to 69.3 µs to 20.8 to 23.0 µs,
  while the acquire (132.9 to 181.4 µs, then 146.3 to 149.4 µs) and the driver's call (376.5 to
  473.1 µs, then 384.5 to 406.0 µs) stayed, the whole call from 1,174.3 to 1,377.6 µs to 567.7 to
  594.9 µs; under KosmicKrisp vulkan-sdk-1.4.363 the waits from 926.2 to 1,583.0 µs to 0 µs, the
  record, most of it the pool's creation (its destruction, the encoder's drop, timed among the waits
  in the before arm), from 1,127.1 to 1,312.5 µs to 69.5 to 160.6 µs and the driver's call from
  356.6 to 436.8 µs to 122.1 to 317.9 µs, the whole call from 2,947.8 to 13,551.9 µs to 352.0 to
  894.6 µs, the top before being the run whose acquire was 10,324.2 µs, and 2,947.8 to 3,691.0 µs
  without it. KosmicKrisp's acquire is not read as the change's: it was 372.0 µs, 922.3 µs and
  10,324.2 µs at P50 in the runs before and 157.9 to 393.6 µs after, and in three pairs at
  `b83f823`, which timed the resets at the call's head as its rest and not its record, 328.4 to
  5,020.0 µs before and 333.2 to 3,790.0 µs after, near 4 to 5 ms in both arms of one pair. Under
  MoltenVK one frame of 3,600 was shed by D162's rule in two runs before and two after, and none
  dropped; the call's greatest was 7,552.5 to 15,652.8 µs before, its waits', and 1,559.8 to
  14,047.6 µs after, its driver's call's. Every call presented, and under KosmicKrisp one frame of
  3,600 was held in two runs before and none after. Load averages from 3.22 4.13 4.78 at the lowest
  to 6.30 5.40 5.40 at the highest across the twelve runs.

**D163. `lactose-rhi-vulkan` without a window, and the Vulkan step of `cargo xtask gpu`** (§12.1, §20, §21, `lactose-rhi-vulkan`, `lactose-rhi-api`, `tools/xtask`, `crate-tiers.toml`)
- Why: the milestone 2 plan's lane `vulkan`, under its decisions 5.7, 5.10, 5.12 and D158.
  - *The loader is opened at run time* (`ash` =0.38.0 with `loaded`, which brings `libloading`
    0.8.9): a process with no loader gets `Unsupported` from `VulkanDevice::new`, and CI's
    check job builds and lints the crate on hosts with no Vulkan SDK.
  - *One `VkDeviceMemory` per resource* not placed in a block, of the type its class prefers.
    No suballocator until a measurement asks for one. An allocation past its type's heap or
    `maxMemoryAllocationSize`, and a buffer past `maxBufferSize`, are refused
    `ResourceExhausted` before the driver, as null refuses a buffer past its bound. An alias
    call records a global memory barrier, every command's writes to every later access: an
    image's barrier from `Undefined` is scoped to its own range and leaves the ending image's
    writes unordered against the new one's, where the aliasing rule wants a memory dependency.
  - *The heap is held to the driver's support.* At creation the device asks
    `vkGetDescriptorSetLayoutSupport` of the heap's set and of the input attachments', and
    checks `maxPerStageUpdateAfterBindResources` and the sampler table with its placeholder
    against `maxSamplerAllocationCount`; a request past them is `Unsupported`, and a sampler
    that would reach the device's count, those retired under a pending submit included, is
    `ResourceExhausted`. MoltenVK 1.4.2 on the M1 supports at most 1211 slots and samplers in
    the set, one below its `maxPerSetDescriptors` of 1212, so 1147 slots beside 64 samplers,
    which a device test holds it to; KosmicKrisp a million: the renderer's heap must fit the
    first.
  - *Completion is learned through waits.* A queue's or a timeline's progress is read with a
    wait of no time on each value the records await, never `vkGetSemaphoreCounterValue`:
    synchronisation validation of layer 1.4.363 takes a counter read as the host seeing every
    batch complete, and then hears no hazard across submits or queues (row 211).
  - *Teardown.* The messengers' sink is a leaked box freed after the instance is destroyed,
    and the loader is released after it. The last holder of a device, unwinding with work
    pending, leaks the device whole, sink and loader included; with nothing pending it tears
    down as any last holder does. An encoder dropped while unwinding with its submit pending
    hands its pools to the device, whose last holder destroys them once the device is idle.
    No destroying driver call is made under the records', an entry's or a slot's lock.
  - *The records are tested without a driver.* Their interleavings of a driver read and its
    hold are unit tests against a model driver, fixed in order, with a race of host signals on
    threads and the handle table's drops and generations, run under Miri nightly with four
    seeds. A stale read folded at a late hold and a wait that reaches two submits of one
    queue fix the two folds that keep the greater value. The holders' count is a type of its
    own (`Holders`), whose test on threads has each holder store `Relaxed` to a cell of its
    own and the last load the other's, so that only the count orders them: with the decrement
    weakened to `Relaxed`, or the fence removed, Miri's weak memory fails it on 16 seeds of
    16. The test has no `unsafe`, so the crate's is its FFI and the thread-safety canary's
    driver call alone. Nothing that reaches `ash` runs under Miri.
  - *Compute's own queue* is a family that computes and does not draw, else another family that
    computes, else a second queue of the graphics family. Present shares the graphics queue
    until the swapchain gives it one.
  - *`memoryless_survives_local_read` is reported `false`* on every driver: no query answers it,
    and MoltenVK loses depth there. `false` costs a caller a split, never a wrong image.
  - *An Apple GPU's viewport bounds* are clamped to -16384 to 16383 by vendor id (row 183).
  - *Pipelines take the cooked format's version 2* (D158's `shader-format` addendum): each
    stage is held to `CookedShader::check` and a graphics pair to `check_varyings` before the
    driver sees it, and its module must declare an `OpEntryPoint` of the stage's name and
    execution model, or the stage is `InvalidData`; each given constant is a four-byte map entry, a `Bool` widened to a
    `VkBool32` of 0 or 1, which an unwidened one-byte entry shows only through the layer's
    VUID-VkSpecializationMapEntry-constantID-00776 (it reads back right on MoltenVK); and a
    compute stage whose `workgroup` is not the one `LocalSize` its module states for its entry
    point is refused `InvalidData`, since Vulkan runs workgroups of the module's size alone.
  - *The validation layer is loaded as an implicit layer*, from a copy of its manifest that names
    its library by its absolute path, with `VK_LAYER_PATH` set to an empty directory. A layer
    forced through `VK_INSTANCE_LAYERS` or `VK_LOADER_LAYERS_ENABLE`, or found twice, makes the
    loader warn through the debug messenger, which decision 5.10's rule counts. Its settings are
    `VK_KHRONOS_VALIDATION_*` variables, each written into the run's file. Before setting its
    own, a run removes the inherited families `VK_KHRONOS_VALIDATION_*`, `VK_LAYER_*` (the
    layer's settings under its manifest's other names, and the layer paths), `VK_LOADER_*`,
    `MVK_*`, `MESA_*` and `MTL_*`, and by name the loader's driver and layer variables,
    `DYLD_LIBRARY_PATH`, `METAL_DEVICE_WRAPPER_TYPE` and the tests' `LACTOSE_*` three, and
    writes the names it removed into its file; a driver's other variables are not cleared. A
    listed canary the run does not answer fails it, and a canary may say it is skipped and
    why.
  - *The pin* is `tools/xtask/vulkan-layer.toml`, SDK 1.4.363.1: on Linux the archive by LunarG's
    published SHA-256 and the layer's library by its own, unpacked into `target/vulkan-sdk/`; on
    the Mac the installed SDK, refused unless its layer library's SHA-256 is the pin's.
  - *The GPU-assisted form* turns core and synchronisation validation off, as the layer advises
    beside it, and filters `WARNING-Setting-Limit-Adjusted`, the layer's note of the features it
    turns on for its instrumentation. It has two canaries: a shader's read past a buffer through
    its address, and a draw that samples slot `heap_slots`, one past the heap, by an index in
    push bytes. It does not run under MoltenVK 1.4.2, whose SPIRV-Cross fails on the layer's
    instrumented shaders; it runs under KosmicKrisp.
  - *A driver's own lines are counted*: MoltenVK's `[mvk-error]` and `[mvk-warn]` at
    `MVK_CONFIG_LOG_LEVEL=2`, Mesa's `MESA: error` and `MESA: warning`, and any `WARNING: ` line.
    Mesa's banner for a driver that is not conformant is turned off: it is about no call.
  - *The load-after-store check has a canary* (row 211): a target stored by one render pass and
    kept by the next with no transition, heard as `SYNC-HAZARD-READ-AFTER-WRITE` and silent with
    `syncval_load_op_after_store_op_validation` off. *Synchronisation across queues has one*: a
    target a lagging graphics submit stores, taken from `Undefined` on the compute queue with no
    semaphore, heard as `SYNC-HAZARD-WRITE-RACING-WRITE`, and skipped, saying so, where compute
    shares the graphics queue. *Across two submits of one queue*, which every device runs, so
    lavapipe's one queue too: a buffer a lagging submit copies into, taken from a state it is
    not in and copied into again by a second submit made while the first is in flight, heard
    as `SYNC-HAZARD-WRITE-AFTER-WRITE`. Both are silent with a counter read restored.
  - *Thread-safety validation's canary is a unit test* (`src/canary.rs`): no safe call can race
    a queue, so it waits the graphics queue idle through `ash` with no lock on one thread, under
    a dispatch of about two seconds, and submits through the safe API from another 300 ms
    later, heard as `UNASSIGNED-Threading-MultipleThreads-Write` under MoltenVK and
    KosmicKrisp. The submit is made only while the dispatch is pending, checked by a wait of
    no time on the point it signals; where the dispatch ended before the pause, as it may on
    a CPU driver, the lag is doubled and the race tried again, four times at most, and then
    the canary fails as "the lag ended before the pause", not as a validator unheard. The race
    is undefined behaviour for the driver, so a watchdog aborts the process after 30 seconds,
    which the run records as the canary failed: an abort, not an exit, since an exit runs the
    layer's teardown of the live device, which takes the layer's locks and hangs where a
    stuck thread holds one (reviewer-concurrency's stand-in, a thread parked in the layer's
    callback, under a watchdog cut to 3 seconds: an abort ended the process at 4.0 seconds on
    MoltenVK and 3.9 on KosmicKrisp, signal 6, while an exit on MoltenVK was still running
    when the probe killed it at 60). *Each device
    test's process has a deadline* (`DEADLINE`, 120 seconds), past which `cargo xtask gpu`
    kills it and records it failed, `past its deadline of 120 s`, so that a hung driver fails
    one test and not the run: the longest device test on the M1 takes 2.9 seconds
    (`dispatch_beyond_the_group_limit_is_refused` under MoltenVK), a margin of forty times
    for a loaded machine and a CPU driver, with the canary's 30-second watchdog inside it.
    `cargo xtask
    gpu` runs the library's ignored unit tests of its `canary` module beside the
    `integration` binary's, so that no other ignored unit test runs as a device test.
  - *The M1's gate is both drivers* (the owner's ruling of 19 November 2026, D154's addendum):
    `cargo xtask gpu` with no `--driver` runs the Metal step, then the Vulkan step under
    MoltenVK with Metal API and shader validation and under KosmicKrisp without them, every
    step runs and a failure of any fails the run. Under Metal's validation each test that
    does not skip must print both validators' banners, which shows them loaded in its process, and Metal must
    write no report of shader validation's, no assertion of API validation's and no other
    line of the system log, where API validation's warnings go. Metal's shader validation has a
    canary in the MoltenVK step: a dispatch's read past a buffer, whose report (`Invalid load
    in 'device' or 'constant' address space`) the judge must hear from the test's process and
    accepts there alone; with `MTL_SHADER_VALIDATION_REPORT_TO_STDERR` unset it is unheard and
    the run fails, where the banners alone would pass. A run clears inherited `MTL_*`
    variables and `METAL_DEVICE_WRAPPER_TYPE`, so KosmicKrisp's runs without. `--gpu-assisted` with no `--driver` runs
    KosmicKrisp alone, and `--driver <name>` runs one driver, for development. A removed
    barrier between two dispatches of one pass, which MoltenVK's serial compute encoder hides,
    fails the gate through KosmicKrisp (`dispatches_of_one_pass_see_each_others_writes`, shown
    by mutation); no storage binding is added to the contract for it.
  - *`[test_support]`* (decision 5.12): any crate's tests may name the backend. A boundary
    crate's test that names it is still refused, since it reaches `lactose-rhi-api`, which
    `[boundary_internal]` does not allow at any depth (`cargo xtask boundary`, a test against the
    real tier file).
- Rejected: `VK_INSTANCE_LAYERS` (the loader's warning is a counted message); Ubuntu's own layer
  package (1.3.275, decision 5.10); a suballocator now; a `Capabilities` field for
  `subTexelPrecisionBits`, which only a test would read: the sampler case samples at each
  pixel's centre over the target's side (`SV_Position`, exact), where each linear weight is a
  multiple of 1/16, which Vulkan's least, 4 bits, holds, and holds each sample within 1.5;
  a public, hidden method for the thread-safety canary's unlocked call,
  which would be a safe function able to race a queue; KosmicKrisp under Metal's validation,
  which it does not pass for its own defects; a storage binding in the contract so that a
  removed dispatch barrier shows under MoltenVK, whose serial compute encoder hides it, since
  KosmicKrisp's run shows it.
- Addendum (lane `nightly-ga-heap`, 2026-11-24): the GPU-assisted form runs in the layer's
  safe mode (`gpuav_safe_mode`), with the shader sanitizer, which safe mode also turns on,
  held off, so the run checks what it checked before. Safe mode skips an access its
  instrumentation finds invalid and still reports it; without it the access is made (the
  layer's own negative tests turn it on "or they will crash", `tests/unit/gpu_av_positive.cpp`
  at `vulkan-sdk-1.4.363.1`). The nightly of 23 November 2026 showed the heap canary's process
  under lavapipe failing with nothing written after the test's start line, its exit status not
  recorded. The likely cause, by the layer's source and Mesa 26.0.8's: lavapipe lays slot
  `heap_slots` out as the sampler table's first descriptor, its sampling-function pointer null,
  and the CPU's read through it ends the process before the layer reads its report back. The
  evidence also fits the layer's error record written from a fragment shader under llvmpipe,
  a path no other canary takes there, which safe mode would not cure. The next nightly
  decides: the heap canary heard means safe mode was the cure; a failure again names its
  signal in the run's `ended with` line, with the tail of its output. Under KosmicKrisp the
  counts and the canaries' messages are unchanged. A device test that fails now has its exit
  status, or the signal that killed it, and the last 40 lines of its output in the run's file;
  the job's log has the same and the test's whole output. Rejected: the heap canary skipped
  under lavapipe, which leaves lavapipe's run with no canary of the heap; safe mode under
  lavapipe alone, since an invalid access made on any driver reads what it should not, and
  the setting changes nothing the M1's run reports.

## 10. Review history

- **Revision 1** (`a29af04`): the design baseline.
- **Review 1** (`docs/reviews/review-1-revision-1.md`): 24 findings, 6 blocking, 15 serious,
  3 minor.
- **Revision 2** (`f65d2b6`) addressed the first review: unsound scoped async spawning, a
  contradictory dependency rule, chunk-layout-dependent determinism, snapshots missing physics
  state, region bits in entity IDs, padding in hashed bytes.
- **Review 2** (`docs/reviews/review-2-revision-2.md`): 30 findings, 6 blocking, 22 serious,
  2 minor, after checking Rapier, MoltenVK and Rust float claims against upstream sources.
- **Revision 3** (`4c7b609`) addressed the second review: process-local IDs used as
  cross-machine keys, help-while-waiting lengthening the critical path, a single dirty bit
  shared by many consumers, camera-relative positions rewriting the whole GPU scene, MoltenVK's
  CPU-side multi-draw loop, and a predicted area with two writers per row; plus the float rules,
  the save overlay, the transient policy, presentation access, the orbit camera, extract
  mechanics, tier contradictions, network staging, time and pacing, worker classes, component
  trait bounds, the sim skeleton, error handling, the shader toolchain, tile memory, build
  settings and the protocol hash.
- **Editorial split of revision 3** (revision 3.1, `d58492a`): the architecture document was
  split into `docs/architecture.md`, this log and `docs/verification.md`, with no decision changed.
  `docs/reviews/traceability.md` maps every finding of both reviews to where it is addressed.
- **Review 3** (`docs/reviews/review-3-revision-3.1.md`): 30 findings against revision 3.1, 4
  blocking, 19 serious, 7 minor.
- **Revision 3.2** (`0ac9fd0`) addressed the third review. The six most significant changes: a
  `StableKey` enum with server-recorded origin keys, so predicted spawns can be referenced and
  rendered (R3-1, D5); a worked system API that the week-one facade implements (R3-2, D73);
  per-client, per-entity acknowledged ticks behind a replication gather phase (R3-3, D76); region
  overlays sent to clients on relevance, cooked moves as `Destroy` plus `SpawnFromBaseline`, and
  `NetId` doubling as the persistent ID (R3-4, R3-12, D7, D81); a server capacity model with
  archetype-owned chunks and an overload ladder that never slows time (R3-13, R3-20, D78); and a
  compacted index buffer with one indexed indirect draw per pipeline, reversing R2-5's vertex
  pulling (R3-21, D42). The rationale first recorded in revision 3.1 and the revision 3.2 decision
  table were later folded into the entries above (D72 to D86 added), and
  `docs/reviews/traceability.md` was regenerated over all three reviews.
- **Whole-project review** at `6ed8461` (14 November 2026, not checked in): one blocking and
  seven serious findings, read by seam across the tree and the documents.
  `docs/plans/milestone-1.md` maps its findings to lanes, and D138 and D139 record the plan's
  decisions.
- **Revision 3.3** (the commit that carries D140) settled what that review found against the
  architecture and wrote in the plan's rulings: the server links no RHI backend, and
  `rhi-null` moves to milestone 2; facade first with each backend a lane of its own replaces
  vertical slices; a prediction world's region modes; where the NaN assertion fires; how
  milestone 1's criteria are read; and copy-on-write snapshots are not built. Its review
  (not checked in) found nothing blocking, 4 serious and 9 minor findings, all answered
  before the commit.
- **Follow-up project review** at `4ffcd62` (16 November 2026, not checked in), milestone 1's exit
  step 7: every finding minor or a note once verified. Lanes `exit-docs` and `exit-tooling` fixed
  what was a lane's, and D152 and `docs/plans/milestone-2.md` took the rest.
- **Revision 3.4** (the commit that carries D152) followed milestone 1's exit: what a world
  registers is held to section 8.2 wherever it is declared, in a boundary crate or a crate that
  carries the boundary lint file; a system that writes hashed state is declared in a library and
  runs in a recorded test; and section 22 records the exit and two readings of its criteria. Its two
  reviews (not checked in) found nothing blocking, 2 serious and 12 minor findings, all answered in
  the text applied.

**D164. Criteria 4 and 5 of milestone 2 on the M1: the snapshot's fill sorts once and keeps its
order, the cost scene presents 5,000 rows, and the remote upload is read on performance cores**
(§2, §5.1, §5.3, §21, §22, `lactose-present-api`, `lactose-task`, `docs/plans/milestone-2.md`)
- Why: lane `measure-m2`'s first runs on the M1 put both criteria over 1 ms, and their reviews
  found one cause in the engine and one in the operating system. Extract's pass took a median of
  1.72 ms on four workers, on the device and on null: 1.08 ms of it the snapshot's fill at 10,000
  presented rows and 0.65 ms the ring at 50,000 dirty rows, 27 ns a row on one worker, inside
  D21's 20 to 40. The remote upload's median was 0.39 ms in one run and 1.83 ms in the next with
  the code unchanged.
  - *A copy of the presented rows at every pass after a tick is D157's; the sorts are not.* D157
    chose a whole state in three buffers and ruled out a snapshot of differences, so a pass that
    follows a tick leaves its buffer whole. `present-impl`'s fill also builds a list of rows for
    each column and sorts it, and sorts the keys again: 70 to 77% of its time at 10,000 rows in
    the proposal's review, and little where the rows lie in key order, as in the scene of
    verification row 192. The fill sorts the presented rows' places once, by key, and keeps the
    sorted places for the next pass. A pass checks each place against its chunk's key as it copies
    and sorts again only when a place no longer holds its key or the count of presented rows
    changed. No public signature changes. The lane is `snapshot-order`.
  - *A kept place is a hint, never a key.* It says where a row is, not what it holds: the columns
    a row is copied from are read from its chunk at every pass, since a row can keep its chunk
    and its row while its archetype changes. No byte of the snapshot depends on a place. The
    buffer equals the one a fill that keeps nothing writes, and the lane's test holds that under
    every layout mode SOUR runs. Section 8.2's rule on chunk and row indices stands.
  - *The cost scene presents 5,000 rows, half of them moved, their keys interleaved across
    chunks.* The count follows the diagnosis and not the figure: the fill that keeps its order
    holds the criterion at 10,000 rows too, and the file prints its part there. 5,000 is criterion
    5's count, the only count of presented rows a criterion of section 22 names, and of another
    kind: a client's remote rows copy no transform. No document counts milestone 3's lights or
    its characters, and its plan restates the count if its scene presents more. The layout is
    stated because `present-impl`'s fill cost 2.6 times less where the keys lay in chunk order.
  - *Criterion 4 keeps its 1 ms and its snapshot.* D162's join margin counts on the passes within
    it, and the plan's decision 5.2 rules out a criterion read without the snapshot.
  - *Criterion 5 is a cost, read on performance cores.* It is the share of a 144 Hz frame the
    upload takes on the cores a frame's work runs on. The test's frame holds nothing else, 0.3 ms
    of work every 6.9 ms, and macOS started it on an efficiency core at reduced clock in more than
    half of a slow run's frames. The job took 0.32 to 0.34 ms on a performance core at full clock,
    0.55 to 0.65 ms on one at reduced clock and 1.4 to 1.9 ms on an efficiency core at reduced
    clock. The criterion reads the median of the frames whose job began and ended on a performance
    core, at whatever clock, with their share of the run. The class is read from the system, so no
    bound is chosen after the data; the time of a calibration chain cannot stand in for it, since
    a performance core at reduced clock and an efficiency core read alike. The quiet window's run
    is the one run. With under a tenth of its frames on performance cores it judges nothing.
  - *The cost tests run in the foreground task role.* From a terminal a process has
    `TASK_UNSPECIFIED`, where user-interactive QoS is clamped to priority 31 (verification row
    78). `lactose-task` gives measurement two safe calls, the role and the class of the calling
    thread's core, and section 21's entry says so. The lane is `measure-role`.
  - *Section 2 says what the engine does, not what macOS grants.* "Frame-critical workers on
    performance cores" was false of 804 to 1,106 of 1,440 jobs in the slow runs. The workers ask
    by class, and where a frame's job starts is measured.
  - *Where a frame runs is measured before the engine acts.* In a stand-in of the proposal's
    review, plain threads and not the executor, a job in the foreground role after 3 ms of work
    on three other threads began on a performance core in every frame of six runs; alone, or in
    the unspecified role, it did not. A phase of `lactose-task`'s benchmark repeats the four cases
    through the executor, in five interleaved rounds or more, before milestone 3 fixes a frame
    budget on the M1 (verification).
  - Rules out: criterion 4 read on the ring alone; a snapshot of differences, which D157 ruled out
    and this keeps out; a row's columns kept beside its place; a run made again for where its
    frames ran; a band whose bound is set after its data; a spin that holds the clock, which costs
    a core at all times and did not hold the cores in the lane's review; the time-constraint
    policy on the frame's workers, under which a thread that spins is demoted
    (`docs/results/spike-wake-apple-m1-2026-10-06.md`); a work interval for the frame, which the
    SDK gives to audio alone; a parallel workgroup before the placement rounds; a criterion
    restated for the M1.
- Driven by: lane `measure-m2`'s runs, and the three reports of their first review, `reviewer`'s,
  `reviewer-concurrency`'s and `reviewer-gpu`'s; `docs/proposals/extract-and-upload-on-the-m1.md`
  and the probes of its review; the owner's ruling.
- Replaced: the 10,000 presented rows of `present-impl`'s cost test and that scene's key order
  (verification row 192, the crate README's proof row "Cost"); in the plan's decision 5.3, the
  median over all frames as the figure criterion 5 reads; section 2's "Frame-critical workers on
  performance cores".

**D165. Milestone 2's sittings: the measurement commit holds every lane that changes a measured
input and is recorded once the Windows pin has passed on the work desktop, the owner's Windows
machines sit from 7 December 2026, the Khronos layer is pinned on Windows as installed, and the
gate's wake is read from two debug spans** (§5.1, §20, §21, §22, `lactose-task`, `tools/xtask`,
`docs/plans/milestone-2.md`)
- Why: the exit pass's audit of main at `ad1a99d` found no measurement commit named, no result file
  of milestone 2 on main, the laptop unable to run criterion 1 for want of a pinned layer, and row
  21's Windows item unmeasurable for want of a stamp. The plan's section 4 named the sittings and
  not their order, and its session C was one command where the rows owe the desktop the device tests
  and the barrier mutations too. The owner then had no Windows machine until 7 December 2026, and
  lent a work desktop for early runs.
  - *The measurement commit holds every lane that changes a measured input.* It is the head of main
    at which `check`, the `measure` workflow and the Windows pin run last, once main holds
    `present-encoder`, `park-stamp` and `layer-windows`, and the fix round of each defect the commit
    waits for. A measured input is anything a measurement builds, runs or computes a figure with,
    among them the crates under `crates/` and `game/`, `tools/cook` and `tools/xtask`, the Slang and
    layer pins, `shaders/`, `vendor/`, the manifests and `Cargo.lock`, `rust-toolchain.toml`,
    `.cargo/config.toml`, `.config/nextest.toml` and `.gitattributes`; where the list is short the
    definition holds. `tools/xtask` is one: it times `edit-to-playing`, computes `frame-pace`'s
    figures, cooks the shaders and sets every device run's environment. A file is the record at that
    commit. A file of a later commit is the record as `-at-<commit>` only where the diff changes no
    measured input its measurement reads; otherwise the owner's ruling names the record. A figure a
    measurement gave before the commit is steering: it stays in its row, proves no criterion and
    stands for no file of record. A row that asks a machine for a run and names no commit is closed
    by that machine's run and records the commit it ran at. Two sittings keep commits of their own:
    the desktop's first, at `a539d60`; and `eco-qos`'s runs, at `a75596b` and its first parent.
  - *The commit is recorded once the Windows pin has passed, and the pin's first run is the work
    desktop's.* No line of `lactose-rhi-vulkan` had run on a Windows driver, and the owner's laptop
    and desktop are out of reach until 7 December 2026. The work desktop runs the backend on AMD's
    Windows driver first, by hand and with no validator, then the pin, on its RX 9060 XT, and after
    the pin the laptop's and session C's commands, as rehearsal. The pin has passed when four
    conditions hold: the tool takes the installed layer, each canary is heard, seven under the plain
    validators and two under GPU-assisted validation, no case of either gate run fails, and the
    measured runs of a short run of `triangle`, `gpu-cost`, `frame-pace` and `rhi-conformance` hear
    no message. The pin passes at the commit itself: the commit its report names is the commit
    recorded, and a pass at another commit does not count. The owner ruled the order of the three:
    the lanes the commit holds merge first, `check` and `measure` run at that head, and the pin runs
    there last, so that the owner's remote session is spent once where it can be. The coordinator
    dispatches `measure` there, and the nightly where its schedule has not run there: the owner
    allowed those two dispatches on main for the measurement commit and a moved one, and for nothing
    else. The coordinator chooses that head once the work desktop's early runs have sent their last
    report, and holds main from the start of `check` there until the hash is recorded: while the
    hold stands nothing merges to main but documents, which are the files under `docs/` and the
    `*.md` files, and nothing is pushed to it, a document neither. A push made against the hold
    moves the commit to the new head: `check`, `measure` and the pin run there, each again where it
    had run. The commit waits for a defect that an early run of the work desktop's finds, or that
    `check`, `measure` or the pin fails on: it is a fix round of the lane whose code it is,
    whichever crate that is. A run that fails ends the hold, and so does such a defect reported
    while it stands: once the fix round has merged the head is chosen again, and the three run there
    in the same order. The owner ruled that the commit does not wait for a defect that only the work
    desktop's rehearsal finds and that fails none of the pin's four conditions, and accepted the
    cost: where such a defect touches a measured input the laptop's session meets it again, and a
    file written after its fix is steering until the owner rules which is the record. Its fix round
    merges outside the hold: before the head is chosen, or after the hash is recorded, as a lane
    that merges after the commit does. One that fails one of the four, found before the hash is
    recorded, is the pin's failure: the coordinator records on the first message of the pin run's
    report, sent before the rehearsal starts, so this covers only a defect reported before that
    recording. The owner may rule a failed case the machine's, and the pin passed with it, only
    where the case presents into the remote session: never the layer's check, a canary or a message.
    The laptop's gate runs that case first, and a failure of it there is a defect of a measured
    input and moves the commit. The hash is recorded once `check` and the `measure` workflow are
    green at the commit and the pin has passed at it.
  - *The work desktop is steering.* It is no machine the criteria name, and it is not the owner's
    own. Its measurements' files carry the machine name `work-desktop-windows`, or
    `work-desktop-windows-igpu` on its integrated Radeon, and are never the record: none is checked
    in, no run of its closes a row, and a figure of its is quoted in the row it steers. It has no
    hybrid part, its windows are a remote session's, and its endpoint scanning is in every figure.
    Its controls stand, PowerShell's execution policy among them: no command asks for an exception
    to one or overrides one, and a step a control refuses is reported as the machine's. Its reports
    name no host, user or domain.
  - *The sittings at the commit run in one order, and each is read before the next.* The M1's quiet
    window, as soon as the commit is recorded; then, from 7 December 2026, the laptop's session,
    opened once, and session C. A criterion that misses on the M1 needs an engine lane, and a
    sitting taken before that lane is steering. A defect of a measured input that only NVIDIA's or
    Intel's driver shows is found after the M1's hour: it moves the commit to its fix, and the hour
    runs again there or the owner rules that its files stand. Where the laptop's session finds the
    defect, the moved commit is recorded as the first is, with the laptop's own gate and short run
    at the moved head standing for the pin: the owner ruled so, the work desktop is not needed, and
    the hold runs from `check` at that head to the hash's recording. The laptop's record at the
    moved commit follows the M1's hour there, or the owner's ruling that the M1's files stand. A
    defect that only session C's driver shows moves the commit as the laptop's does, and the laptop
    sits again there for its record. Whether session C then sits again at the moved head or its
    files stand, and what stands for the pin there, is one question, the owner's to rule when it
    arises: the laptop's gate cannot show the fix of a defect that only session C's driver shows,
    and if session C's files stand, nothing at the moved commit exercises the fix on the driver that
    showed it. The owner's desk time comes last and once. The desktop's first sitting waits for the
    machine alone. The nightly of the exit is the first at or after the measurement commit whose
    four `sour` jobs pass; another job's failure in that run is a finding in its own row.
  - *Windows takes the layer as installed.* `vulkan-layer.toml` pins the SHA-256 of the SDK's
    `VkLayer_khronos_validation.dll`, read on the development Mac out of LunarG's installer, which
    is fetched by the digest LunarG publishes and never run. The owner installs the SDK on each
    Windows machine, the work desktop among them. The tool checks the installed manifest's version
    and then the file's digest. A digest that differs is a finding: no session re-pins, and a second
    pin is the owner's to approve. The run takes the system's loader and drivers. This is D153's
    "pinned on every host" on the host it did not reach.
  - *A run names its implicit layers, on every host.* A run sets the exclusive
    `VK_IMPLICIT_LAYER_PATH`: the tool's layers directory where it validates and an empty directory
    where it measures. `VK_ADD_IMPLICIT_LAYER_PATH` and `VK_LOADER_LAYERS_DISABLE=~implicit~` go. On
    Windows the first let the registry's implicit layers into a validated run, and the second made
    the loader warn for each layer it disabled, which a measured run hears as a message and fails
    on.
  - *`rhi-conformance` is a measurement.* `cargo xtask measure rhi-conformance` runs the gate's
    Vulkan step and writes the file criterion 2 names, under a header of its own that names the
    adapter, the device and the validators, with no path of the machine in it. `cargo xtask gpu`
    keeps its report under the target directory.
  - *The gate's wake is read from two debug spans.* `lactose-task` emits `open_gate`, around
    `Pool::open_gate` at a `block_in_place`'s end, and `park`, around every wait a worker makes
    without a permit: the idle protocol's, whatever the worker's look saw, and a scope opener's on
    its latch, which an opening wakes too. Both are at debug level under target `whisk`.
    `record-stall`'s subscriber reads them and gives, for each worker parked across an opening, the
    time from the opening's start to its wake. 5.1's compile-out is not built. Until it is, the two
    spans are in every build, at about 1 ns each with no debug listener. When it is built, it is set
    where `record-stall`'s build does not inherit it. A listener's callbacks for `park` run on a
    worker that is going to sleep or has just been woken. They must return promptly and never call
    into the executor; one that waits delays that worker's wake and loses none, since the latch's
    wait checks again once the span is entered, a `run_job` scope's opener looks again where its
    children are queued, and the idle wait parks only while its sleeper bit is unclaimed.
    `open_gate`'s callbacks for the span's creation and for its entry run with the gate still
    closed, and every frame worker the gate holds waits for them. Section 21's entry for `task`
    stands.
  - *The laptop's four hardware questions are not shown.* No test makes any of the four misuses on a
    device: the ownership case always performs the transfer, the backend takes coherent memory
    wherever a device offers it, the cook refuses an undecorated heap index, and null's rule alone
    holds the wrong layout. The gate's runs on the laptop are criterion 2's evidence there and
    answer none of the four. Each sitting of the laptop and the desktop records its devices' queue
    families and memory types. Null's rules and the cook's check stand (decision 5.17).
  - *The client's fault probe is re-gated.* `frame-impl`'s probe build is in no checkout. Session C
    runs criterion 1 and `cargo xtask gpu --client` for the row of that lane's runs on x86, and the
    probe's paced runs and lavapipe's half move to a row gated at milestone 3.
  - *The exit reads every row gated at milestone 2.* Section 2 lists the 26 gated at `a561b36`; 85
    are gated at `ad1a99d`. Step 4 reads them all.
  - Rules out: a measurement commit named before a lane that changes a measured input has merged, or
    before `lactose-rhi-vulkan` has run on a Windows driver; a merge to main while the hold stands
    that is not a document's, and a push to main while it stands; the commit's head chosen before
    the work desktop's early runs have sent their last report; the Windows pin counted as passed at
    a commit other than the one recorded, or on a ruling that the layer's check, a canary or a
    message was the machine's; the commit made to wait for a defect that only the work desktop's
    rehearsal found and that fails none of the pin's four conditions; a commit that a defect of the
    laptop's session moved made to wait for the work desktop, and the laptop's record taken at a
    moved commit before the M1's hour has run there or the owner has ruled that its files stand; a
    command that overrides a control of the work desktop's; a file of the work desktop's as the
    record, checked in, or closing a row; a sitting of the laptop or the desktop before 7 December
    2026; a file at another commit cited as the record where the diff changes what its measurement
    reads; a sitting at the measurement commit on the laptop or the desktop before the M1's files
    are read, the parts B, C and E that record a moved commit apart; a layer on Windows taken
    unchecked from whatever the machine has, and a pin changed by the session that found it wrong; a
    download the tool unpacks out of an installer; an implicit layer of the machine's in a validated
    or a measured run; a public hook in `lactose-task` for row 21's stamp, and a cargo feature for
    it; a probe program written for row 150's four questions; a lane for the client's fault probe
    before the exit; a window measurement run on a system `lactose-platform` has not been run on.
- Driven by: the exit pass's audit at `ad1a99d`; `docs/proposals/milestone-2-sittings.md`, its probe
  of LunarG's installer and its ten reviews; `reviewer-gpu`'s reading for row 34; lane
  `park-stamp`'s reviews, for the opening's length and for a listener; the owner's rulings on its
  five questions, on the sittings' order, on 26 November 2026 on the order of the three runs and on
  the rehearsal, and on 28 November 2026 on a commit the laptop's session moves and on the
  coordinator's dispatch of `measure` and the nightly; the work desktop's inventory, from its own
  agent session.
- Replaced: in the plan's section 2, row 150's four hardware questions as "probed on the laptop's
  devices"; in its section 3, the measurement commit as "the first commit of main that holds
  `frame-impl` and `measure-m2`", "a measured crate", and two of the spike's open questions as
  "Probed on the laptop's devices"; in its section 4, `cargo xtask gpu --driver <name>` as what
  writes `rhi-conformance`, the laptop's session as "the same command, and `cargo xtask gpu --driver
  system`", session C as `cargo xtask measure --all` alone, the quiet window's `caffeinate -i -s
  -d`, and the window measurements "skipped" on a system that is not a client platform; in its
  section 5, the owner's actions with no date and no work desktop; in its section 7, step 3's "a
  nightly" and step 4's "every row of section 2"; in D162's addendum of `measure-m2`, round two, the
  two forms of a stamp it names, two process-wide hooks and the same behind a cargo feature; in
  `tools/xtask`'s runs, `VK_ADD_IMPLICIT_LAYER_PATH` and `VK_LOADER_LAYERS_DISABLE=~implicit~`.
- Addendum (lane `laptop-gate`, 2026-12-07; as fix rounds one and two and its last commit leave it):
  *the gate's first runs on NVIDIA's Windows driver, and CI's lavapipe at Mesa 26.2.4, found four
  failures: three were the tests' and one the engine's.* The laptop's early runs at `81e979b`,
  steering on its RTX 4070 under NVIDIA's driver 610.78, heard every canary and failed three tests
  of the gate under the plain validators and five under GPU-assisted validation. CI's lavapipe jobs
  failed two tests from 3 December 2026. The lane (head `827b035`) fixes the four causes, and two
  decisions of the coordinator's are recorded with them:
  - *A rounding tie in the local read's cases.* `conformance::local_read_sees_what_the_pass_wrote`
    and `conformance::memoryless_g_buffer_is_lit_in_its_pass` read 127 on NVIDIA's driver where they
    expect 128. `shaders/conformance/gbuffer.slang` wrote 0.5 into an 8-bit UNORM target, which is
    127.5, a tie a driver may round either way. The shader now writes 128/255. The defect was the
    tests'.
  - *A pipeline cache case that was invalid usage.* `device::cache_that_fails_a_check_starts_empty`
    sealed garbage behind the driver's own header as a good cache and handed it to the driver, and
    NVIDIA's driver warned through the messenger ("PipelineCache: unable to load pipeline cache
    entry"). A cache's initial data must be bytes `vkGetPipelineCacheData` returned, at the size it
    returned (VUID-VkPipelineCacheCreateInfo-initialDataSize-00768 and -00769), and the layer checks
    neither. The case is removed, not excused: every case left hands the driver nothing or its own
    bytes, and a message heard in the test fails it. No test hands a driver bytes it did not write.
    The defect was the test's.
  - *A pipeline cache's header cut short, which the engine refused.* lavapipe of Mesa 26.2.4 to
    26.2.6 returns 20 bytes of its 32-byte header (Mesa `ec071eb2`); `2e189872` fixes it, picked as
    `0a7188e8` for 26.2.7 and as `d04517d8` for 26.3.0. `lactose-rhi-vulkan` refused a payload
    shorter than the header, so a cache the driver itself had returned started empty, as `Rejected`,
    and `conformance::sealed_cache_round_trips` and `device::cache_that_fails_a_check_starts_empty`
    failed under lavapipe. The header is now checked as far as the payload holds it: its stated
    length, its version, its vendor and its device whole, and its cache identifier over the bytes
    held. The driver is handed only bytes that pass the seal's checksum under its own identity and
    whose header, as far as the payload holds it, names the device. The defect was the engine's.
    Unit tests hold the check; its run on the driver is the lavapipe jobs' first after the lane's
    merge (row 179).
  - *The seal's checksum is no secret.* Bytes framed as a seal by hand, or through
    `lactose_rhi_api::seal_cache`, which is public, pass it and reach the driver once their header
    names it, and only they can break 00768 or 00769 (`crates/rhi-vulkan/SAFETY.md`). Closing that
    needs a keyed seal, which is not built (row 256).
  - *GPU-assisted validation holds a host's wait behind later work on a device that is not
    integrated.* With its post-processing of descriptor indexing on
    (`gpuav_post_process_descriptor_indexing`; the Khronos layer at `vulkan-sdk-1.4.363.1`), the
    layer follows each command buffer on such a device with a submit of its own and a fence. It
    retires a submit only once every such fence of its queue has signalled, a later submit's among
    them (`QueueSubState::Retire`), and it returns from a host's wait or read of a timeline only
    once the submit that reached the value is retired (`Semaphore::RetireWait`). So a host's wait
    returns there only after work submitted after its point has run, and no lag can be seen to hold
    after one. `lactose-render-graph`'s
    `device::a_torn_frame_is_finished_by_the_next_and_its_point_is_reached` and
    `device::the_waits_across_the_queues_are_measured` failed so on the RTX 4070, under GPU-assisted
    validation alone and with their lags sized on the device: a wait lasted 1.95 s behind a lag
    sized at 1 s. The work desktop's RX 9060 XT failed both at `08f1fb7`, before lane `lag-hold`
    sized the lags, where its integrated Radeon passed both; it has not run them since. On the M1,
    whose GPU is integrated, the review of `lag-hold` found no such hold. The defect was the tests'.
  - *The two tests probe the host's waits.* Two lagging submits of the wait's queue, the second
    behind the first's point, and at once a wait for the first; then, both reached, the lag alone
    and a wait for it, which times one lag on the device as it runs. The waits are held by later
    work where the second point is reached when the host reads it and the wait lasted one and a half
    times the lag alone or more. The lag is measured, not taken as sized: on the RTX 4070 a wait
    held behind lags sized at 250 ms lasted 416 ms. A fast GPU or a lag sized short moves neither
    side of the rule; a loaded host or the GPU's own variance moves it, within the bounds
    `crates/render-graph/README.md` gives ("Proof").
  - *A check is skipped in part under GPU-assisted validation alone.* Where a check after a wait
    finds a lag not held, the probe finds the waits held, and the layer's
    `VK_KHRONOS_VALIDATION_GPUAV_ENABLE` is `true`, the test says it skipped that check in part,
    with both figures. `cargo xtask gpu` sets that variable, `true` or `false`, for every Vulkan
    run, which a unit test of `tools/xtask` holds. Where the probe finds the waits not held, or held
    with GPU-assisted validation off, the test fails: a hold with it off is the engine's or the
    driver's, and an over-wait the review injected fails both tests under the plain validators on
    the M1. The torn frame's test probes on every run. The figure of the waits probes a queue only
    where a check after a wait on it fails, once for each queue, and leaves the probes' time out of
    its figures.
  - *Post-processing stays on in the gate.* The coordinator's decision. It runs core validation's
    descriptor checks on each heap slot a shader used (`ValidateBindingDynamic`): the view's type
    and format against the shader's use, its layout, and the sampler's fit to the image. Core
    validation leaves a binding that is partially bound or updated after bind, as the heap's are, to
    GPU-assisted validation (`ValidateBindingOnGPU`). A slot's bounds, and that it was written and
    its resource not destroyed, are instrumented apart from it (`descriptor_checks`) and are caught
    without it. Turned off for a whole run, it would end the hold and lose those checks of a slot on
    every device. Turned off for the two tests alone, which sample no heap slot, it would lose
    nothing and leave no part to skip. That needs validator settings of one test in the gate, which
    applies one set to every test of a run: about 15 to 25 lines of `tools/xtask`, considered and
    not built. It is the fallback if the probe misreads on the RTX 4070 or the RX 9060 XT at the
    measurement commit, where the probe's held branch runs for the first time (row 255): on the M1
    GPU-assisted validation runs under KosmicKrisp alone, where compute shares the graphics queue
    and both tests skip, as they do on lavapipe's one queue.
  - *CI's lavapipe is not pinned, on purpose.* The coordinator's decision. The lavapipe jobs name
    their runner as ubuntu-26.04 and install the archive's current `mesa-vulkan-drivers`, whatever
    it is; the nightly's probe and each run's file name the Mesa that ran. Ubuntu's package went
    from 26.0.8-1ubuntu0.3 to 26.2.4-1ubuntu1~26.04.1 between the nightly of 1 December 2026 (run
    46735890208, green) and that of 3 December (run 47011710642), on one version of the image,
    20261122.9.1. The nightlies of 3 to 6 December failed `gpu (lavapipe, GPU-assisted)` on the two
    cache tests at `81e979b`, and the three pushes of 7 December failed `gpu (lavapipe)` on them.
    The move found a defect of the engine's that a pinned package would have kept from CI. The log
    holds no rule for the package's next move, and this addendum adds none: the move is read from
    the probe, and a run it fails at the measurement commit ends the hold, as any failed run does
    (D165).
  - Rules out: a device test that hands a driver bytes it did not write; a check after a host's wait
    excused with GPU-assisted validation off, or where the probe does not find the waits held;
    post-processing turned off for a whole run of the gate; a pin of `mesa-vulkan-drivers` in the
    lavapipe jobs.
- Addendum (the owner's ruling, 2026-12-08, before the sittings at `dfd276d`; lane `lag-first`):
  `lactose-rhi-api`'s `LagRate` at `dfd276d` ends its timing on a first run of 400 ms or more, so
  one stall of the host or the driver in that run sizes a device test's lag short, and the lag can
  end before the test's check (`gpu (lavapipe)` of `ci` run 47976834015; docs/verification.md, the
  row of lane `lag-first`). `triangle` and `rhi-conformance` run that code, so the defect is one of
  a measured input, and its fix merges after the measurement commit. A failure at `dfd276d` with its
  signature, one line `a lag's timing run: N rounds in T` at the first rounds with T of 400 ms or
  more followed by `a lag's rounds timed from N: N rounds in T`, is run again once in the same
  sitting, and the run again stands; both runs and the failing log are recorded in row 250. Any
  other failure, and a second failure, is this decision's as written. The merge of lane `lag-first`
  changes a measured input of `triangle` and `rhi-conformance`: a file of either taken at a later
  commit is the record as `-at-dfd276d` only by the owner's ruling.

**D166. The laptop's Intel UHD Graphics lacks the Vulkan backend's required set and leaves milestone
2: the laptop's record is its RTX 4070's alone** (§12.1, §20, §22, `lactose-rhi-vulkan`,
`docs/plans/milestone-2.md`, `docs/verification.md`)
- Why: the plan gave the laptop two GPUs, an RTX 4070 and an Intel integrated one it expected and
  had not seen. The second had a gate run, four measurements under a machine name of its own and a
  client run in the laptop's session, as the first run of `lactose-rhi-vulkan` on Intel's Windows
  driver (the plan's section 4; D165). The laptop's early runs of 7 December 2026 at `81e979b`,
  steering, were the first look at it, and the owner ruled the same day.
  - *The backend refuses the device, as its contract says.* It is an Intel UHD Graphics on Intel's
    driver 101.4255, which reports Vulkan 1.3.240 and does not offer
    `VK_KHR_dynamic_rendering_local_read`; `vulkaninfo` lists the extension for the RTX 4070 alone.
    The local read is in the required set, and a device that lacks the required set is not created
    (D158; `crates/rhi-api/README.md`, "Capabilities"; `crates/rhi-vulkan/README.md`, "The adapter";
    section 12.1). Under `cargo xtask gpu --driver system` with `--adapter` naming it, no device was
    made: 200 device tests failed under the plain validators and 194 under GPU-assisted validation,
    on the backend's `Unsupported`, "Intel(R) UHD Graphics lacks
    VK_KHR_dynamic_rendering_local_read", and no canary was heard. The refusal names the native
    device, not its Direct3D 12 twin.
  - *It leaves milestone 2, and the required set stands.* The owner's ruling of 7 December 2026. No
    gate run, measurement or client run of milestone 2 is made on it, and no file is written for it.
    The machine name `laptop-windows-intel` is not used. The laptop's session runs its RTX 4070
    alone. Wherever a decision, the plan or a row says the laptop's devices, its GPUs or each of
    them, it now reads the RTX 4070. The plan's sections 3, 4, 5 and 10 and the rows are edited to
    say so. `docs/proposals/milestone-2-sittings.md` and the plan's section 6 are records and stay
    as they were written.
  - *No criterion loses its proof.* Criterion 1's proof on Windows was always the RTX 4070's
    `triangle` file (the owner's answer 2), and the integrated GPU's files were labelled data. What
    milestone 2 no longer has is a run on Intel's Windows driver, and an integrated GPU on Windows
    in the record. No row waits for either. An integrated GPU still runs under GPU-assisted
    validation on the M1, and on the work desktop's integrated Radeon as steering, which this
    decision does not touch.
  - *Every run on the laptop names the RTX 4070.* The loader still lists the Intel. With no adapter
    named, `lactose-rhi-vulkan` takes the loader's first device and refuses where it lacks the
    required set; it does not pass on to the next. So `cargo xtask gpu` and `cargo xtask measure`
    take `--adapter` there, as they did, and a device test run by `cargo nextest`, as
    `lactose-platform`'s window cases are, takes `LACTOSE_GPU_ADAPTER`. Which device the laptop's
    loader lists first is not recorded. Whether the backend, asked for no adapter, should pass over
    a device it refuses is a design question this decision does not take (row 259).
  - Rules out: a gate run, a measurement, a client run or a file of milestone 2 on the laptop's
    Intel UHD Graphics, or on its Direct3D 12 twin in its place; the machine name
    `laptop-windows-intel`; the required set lowered, or a path without the local read, to admit it;
    a driver of Intel's installed on the laptop to bring it into milestone 2's record; its refusal
    counted as a failure of the laptop's gate, which is the RTX 4070's; a run on the laptop that
    makes a device and names no adapter.
- Driven by: the laptop's early runs of 7 December 2026 at `81e979b`, its third message; the owner's
  ruling of the same day.
- Replaced: in D165, "only NVIDIA's or Intel's driver shows", which reads NVIDIA's driver alone, and
  the laptop's "devices" in what its sitting records; in the plan's section 3, lane `vulkan`'s suite
  "on each of the laptop's devices", `gpu-probe`'s `vulkaninfo` "for each of its devices" and the
  laptop's gate "on each of its devices" after a push; in its section 4, the laptop's "RTX 4070
  laptop GPU and, it is expected, an Intel integrated one", the gate "on each GPU chosen by
  `--adapter`" as "the first run of `lactose-rhi-vulkan` on NVIDIA's and on Intel's Windows driver",
  "the same four again on the integrated GPU under a machine name of its own" and `cargo xtask gpu
  --client` "on each GPU"; in its decisions 5.13 and 5.17, "the laptop's devices"; in its section
  10, the laptop's second device as expected and not listed; in the rows, "each of the laptop's
  GPUs", "the laptop's devices" and the layer's check "on NVIDIA's driver and Intel's".

**D167. The pipeline cache's facade takes no key: `seal_cache` and `open_cache` freeze as they are,
a cache's payload is the third stated residual of `lactose-rhi-api`'s facade, its guard is a duty
of the caller's that `lactose-app-client` does not yet meet, no key that a file alone holds is
built, and whether the client's file takes a key the operating system holds is decided before a
build leaves the owner's machines** (§3, §12.1, §20, §21, `lactose-rhi-api`, `lactose-rhi-null`,
`lactose-rhi-vulkan`, `lactose-rhi-metal`, `lactose-app-client`, `lactose-platform`,
`docs/plans/milestone-2.md`, `docs/verification.md`, `.claude/agents/reviewer-gpu.md`)
- Why: the seal of D158 is a checksum, and bytes framed to pass it reach the driver, which Vulkan
  allows only for bytes the driver wrote (row 256; D165's addendum of lane `laptop-gate`). The row
  left it to the freeze decision of plan decision 5.13 to say whether `seal_cache` and `open_cache`
  take a key. The planner's proposal answers it ahead of the exit, revised after its review
  (`docs/proposals/pipeline-cache-key.md`), and the owner approved it on 8 December 2026.
  - *No key needs the facade.* A key at the caller's file changes neither the facade, a backend nor
    the suite, and it stops every writer a key in the facade would. So `seal_cache`, `open_cache`,
    `CacheIdentity` and `DeviceRequest::pipeline_cache` freeze as they are, at seal version 1, and
    the freeze decision cites this entry. The format carries a version, and another version starts
    a cache empty, so a keyed version 2 stays open to section 20's amendment in the change that
    needs it, at one cold start. A key does not make the call sound either: safe code that holds
    it seals what it likes.
  - *A key that a file alone holds is not built.* Copying the file copies the key. Against another
    account it stops what the file's place and the client's checks stop. Against a cache the player
    was given it is friction: the download brings a key file with it.
  - *A key the operating system holds is milestone 5's decision.* It is the one key that stops a
    writer nothing else stops. A cache that a player downloads and places passes a private
    directory, since its owner put it there, and one crafted file passes the seal on every machine
    with that GPU and driver, since the identity is no secret. A download cannot carry a secret
    that the player's own store holds. On a macOS build signed with the hardened runtime such a key
    would also refuse a same-user program's file, for Vulkan's cache. It is decided before a build
    leaves the owner's machines, at the client's file and through `lactose-platform`, with what
    that build's plan knows and today does not: which platforms ship, whether the macOS build is
    so signed, where a shipped build keeps its shaders and who may choose them, and how each store
    binds a secret (row 256).
  - *On Windows, on Linux and under the unsigned macOS development client, a program running as
    the user has more than the cache gives.* It can start the client with shaders and a cache of
    its choosing, and it can have the Vulkan loader load a library into the client. No key and no
    directory stops it, and none is asked to.
  - *A cache's payload is the third residual.* A backend hands its driver a payload once the seal,
    the backend's identity and the driver's own header pass, and trusts it then as the driver's
    own, as a shader's code is trusted as the cook's. A driver's cache is the compiled form of
    those shaders. The seal keeps out what it kept out: a corrupt, a truncated, a stale and a
    foreign file.
  - *The guard is a duty of the caller's, and the client does not meet it yet.* The caller is to
    keep the file where only the user it runs as can write. `lactose-app-client` reads
    `pipeline-cache.bin` in the working directory, or any path `--cache` names, as it finds it.
    Two defects of its file handling are mended by a lane after the hold: `store` writes through a
    link planted at its temporary file's fixed name, and `load` never returns from a FIFO
    (milestone 3). Before a build leaves the owner's machines, the client writes through a
    temporary file it creates new, opens no link, reads only a regular file of bounded length,
    starts empty from a file or a directory that is not the user's or that another can write,
    keeps its default in the user's local cache directory, and reads no cache when elevated (row
    256, milestone 5, with the per-user directory D155 expects). No document states the guard as
    met until it is.
  - *`lactose-rhi-metal` names its private copy's directory itself.* Metal reads the path after
    the backend's check, so the copy rests in the per-user temporary directory the system gives
    the process, created new and readable by the user alone. `DeviceRequest` gains no field for it:
    the request has thirty construction sites in seven crates and no default. That guards against
    another account, and not against a same-user program (milestone 3).
  - *Narrowing `seal_cache` closes nothing.* A lint could hold it to the backends and the suite, as
    CI holds other rules over named crates, and it cannot be `unsafe` in a crate that forbids
    `unsafe` (section 21). Neither stops bytes framed by hand. The door is
    `DeviceRequest::pipeline_cache`, a public field of bytes, and the file behind it.
  - *A stated residual is no review finding.* `reviewer-gpu`'s item 11 calls a safe call that an
    argument drives into a valid-usage breach unsound whatever its docs ask, which is how G5
    arose. The item excepts D158's two residuals and this entry's, and no other. A breach is
    inside one only where the input that reaches it passes every check the residual names, and
    the backend's `SAFETY.md` names that residual. A check the residual names that is missing,
    weakened or skipped is a finding: a residual covers what passes its checks, not the checks
    failing. So is a guard that is neither kept nor held open by a verification row whose gate
    has not passed. The owner approves that edit of the agent's definition with this entry.
  - *What reopens the facade's question.* A second caller of the facade that stores caches of its
    own. A cache meant for an installation that did not write it needs a publisher's signature and
    a new decision, not this key.
  - Rules out: a key on `seal_cache` or `open_cache`, or in `DeviceRequest`, at the freeze; a key
    that a file alone holds; a secret key compiled into a binary; `unsafe fn seal_cache`; a field
    of `DeviceRequest` that names `lactose-rhi-metal`'s private directory; a document that states
    the caller's guard as kept while row 256 is open; in a build that has left the owner's
    machines, a cache file read from a directory another account can write, or read by an elevated
    client.
- Driven by: verification row 256; `reviewer-gpu`'s finding G5 on lane `laptop-gate`;
  `docs/proposals/pipeline-cache-key.md` and its review.
- Replaced: in D158's title, "with two stated residuals", and in its text, "Two residuals are
  accepted, and each device backend's `SAFETY.md` names both", which read three; in D158's "Rules
  out", the exception to "a safe call that a caller's arguments alone drive into undefined
  behaviour", which a cache's payload joins as the third residual; in D165's addendum of lane
  `laptop-gate`, "Closing that needs a keyed seal, which is not built (row 256)"; in row 256,
  "**Open**: closing it needs a keyed seal, a MAC under a secret the installation holds, since
  narrowing `seal_cache` stops no bytes written to the cache's file. A key changes `seal_cache`
  and `open_cache`", "Owed at the exit: the decision on `rhi-api`'s freeze (plan decision 5.13)
  says whether the two freeze as they are or take a key" and "The seal itself is a lane's after
  the hold", and its gate, 2, which is 5; in `crates/rhi-api/README.md`, "Two residuals are
  accepted (D158), and each device backend's `SAFETY.md` names both"; in
  `crates/rhi-vulkan/SAFETY.md`, "Two residuals are accepted (D158)"; in
  `.claude/agents/reviewer-gpu.md`, item 11's rule with no exception.
- Addendum (lane `cache-file`, 2026-12-08; as its fix round one leaves it): `lactose-app-client`'s
  `store` writes through a file it creates new beside the cache, under a 64-bit name drawn per call
  from the process's random hasher keys, removes it on failure and renames it over the cache; `load`
  opens with `O_NOFOLLOW | O_NONBLOCK` (libc's values) on Unix and `FILE_FLAG_OPEN_REPARSE_POINT` on
  Windows and reads only a regular file, without the reparse-point attribute on Windows, of at most
  64 MiB, by the opened file's metadata. The bound is set against row 15's 1,500,043 bytes for 96
  pipelines under MoltenVK. The Windows constants are written in the source, not taken from
  windows-sys's `Win32_Storage_FileSystem`, which would split the feature roots' boundary trees. The
  manifest gains libc on Unix, already locked, so the push is made alone (D125). The client now logs
  its device's `PipelineStats` once the pipelines are made. The directory's owner, its place, the
  elevated case and the Windows oplock wait on the open and the rename stay row 256's.

**D168. Under `system` on Windows every Vulkan run of `cargo xtask` disables Mesa's Dozen, and
`lactose-rhi-vulkan`'s messenger sends no sink the loader's notice of a driver so disabled** (§12.1,
`lactose-rhi-vulkan`, `lactose-rhi-api`, `tools/xtask`, `docs/plans/milestone-2.md`)
- Why: in a short `measure` run on the Windows laptop at `f26d1b9`,
  `conformance::pending_encoder_drop_waits_for_its_submit` passed and still failed rhi-conformance's
  plain gate. Its process wrote `MESA: error: ID3D12DeviceFactory::CreateDevice failed` to standard
  error, which the gate counts as the driver's message. In the record that fails the fourth of the
  pin's conditions (D165). The owner ruled on 8 December 2026 that a run goes without the driver
  that wrote it, and the same day chose, of lane `no-dozen`'s options for the loader's notice, to
  drop it in the backend's messenger.
  - *Dozen is not a driver a run asks for.* It is Mesa's Vulkan driver layered on Direct3D 12, in
    Microsoft's Direct3D mapping layers package, which the loader searches beside the registry. It
    lists a D3D12 twin of each adapter and of WARP, the twin `--adapter`'s rules work around. Every
    process a Windows run under `system` starts on the loader, `vulkaninfo`'s among them, now has
    `VK_LOADER_DRIVERS_DISABLE=*dzn_icd.*`. The loader compares the glob, ignoring case, with each
    driver manifest's file name, `dzn_icd.<arch>.json` on every architecture Mesa builds Dozen for
    (`LoaderInterfaceArchitecture.md` and `loader_icd_scan`, loader 1.4.363), and honours it from
    1.3.234. A manifest the glob matches is skipped before its library is loaded (the scan's
    `continue` comes before `loader_scanned_icd_add`), so no code of Dozen's runs and it can write
    no line. With the variable set for one process on the laptop, the loader listed the native
    devices alone; its 100 enumerations with no `MESA` line tell nothing apart, since 100 without
    the variable had none as well. An older loader ignores the variable and lists
    Dozen, so `--adapter`'s rules for a layered device stand. macOS, Linux and every other driver
    are unchanged.
  - *The loader announces what it disabled.* At 1.4.363 `loader_icd_scan` logs
    `Driver "<file>" ignored because it was disabled by env var 'VK_LOADER_DRIVERS_DISABLE'`
    at its warning level, which reaches a debug-utils messenger as a warning of the general type
    with the id `Loader Message`. `vkCreateInstance` makes the messengers chained in its `pNext`
    before it scans for drivers, so the backend's messenger hears the notice once for each
    manifest the glob matches that the loader has parsed. The parse comes first and skips, with a
    notice at its info level that a messenger of warnings and errors does not hear, a manifest
    whose `library_arch` is another width than the process's, so a 64-bit process probably hears
    one notice, for `dzn_icd.x64.json`, if the package's `dzn_icd.x86.json` names its width; the
    laptop counts them. The drop holds however many arrive. Every message counts (milestone 2's
    plan decision 5.10), so the variable alone would fail every device test of a Windows run. On
    the M1, with KosmicKrisp disabled by the same variable, the case above sent the notice and
    failed with "1 messages a clean run does not send". For the same reason no run sets
    `VK_LOADER_LAYERS_DISABLE`.
  - *This one notice is the environment's choice, not a call's fault.* It reports a variable the
    harness set before the process began. It is neither a misuse by the code under test nor a fault
    of a driver that ran, and counting it measures the harness. So `disabled_driver` in
    `crates/rhi-vulkan/src/raw.rs` keeps it from the sink, and nothing else: a warning of the general
    type and no other type bit, the id `Loader Message`, and the text exactly as above around a
    file name with no `"`. Any text a character away reaches the sink, and so does the loader's
    notice of a driver `VK_LOADER_DRIVERS_SELECT` left out, which no run sets: on the M1 the case
    above, with `VK_LOADER_DRIVERS_SELECT=*MoltenVK*`, still heard
    `Driver "libkosmickrisp_icd.json" ignored because not selected by env var 'VK_LOADER_DRIVERS_SELECT'`
    and failed, while with KosmicKrisp disabled it now passes with no message. Every sink that
    counts, the gate's, the suite's and the client's, is behind the messenger, so none needs a
    rule of its own.
  - *A reworded notice fails runs and hides nothing.* A loader that words the notice otherwise
    sends it on to the sink. Every Windows run under `system` then fails on a message the report
    names, and the fix is to this predicate, reviewed. Nothing a validator or a driver sends carries
    the loader's id and this text, so the drop cannot hide a message about the code under test.
- Rules out: the variable unset under `system` on Windows; a sink, the gate's judge or a test that
  discounts the notice by a rule of its own; a drop matched on part of the text, on the id alone,
  on the variable's name alone or at any severity; dropping the loader's notice of
  `VK_LOADER_DRIVERS_SELECT` or of a layer; a run that sets `VK_LOADER_LAYERS_DISABLE`; refusing a
  run whose loader is older than 1.3.234.
- Driven by: the laptop's early runs at `f26d1b9`, its fourth and fifth messages; the owner's
  rulings of 8 December 2026; lane `no-dozen`.
- Replaced: in `crates/rhi-api/README.md`, "Messages", "goes to the request's sink, from the
  constructor's start to the device's drop", which now excepts the notice; in
  `crates/rhi-vulkan/README.md`, `VulkanDevice::new`'s "its sink takes every warning and error of
  the validation layer, the loader and the driver through the debug messenger"; in the plan's
  decision 5.10, "What is counted", "Every message from four sources: the Vulkan debug messenger".

**D169. Architecture revision 3.5: the Apple path, the present thread and the crash report as the milestone 2 plan ruled them, and how milestone 3's criteria are read** (§2 Graphics, §3, §5.1, §8.1, §12.1, §14, §20, §22, §22.1, `CLAUDE.md`, `docs/plans/milestone-2.md`, `docs/plans/milestone-3.md`)
- Why: the milestone 2 plan left its rulings to reach the architecture in revision 3.5, a
  planner's pass that did not run, so at `3fc0413` section 2 still called MoltenVK and
  KosmicKrisp spikes to come, section 12.1 said the same, section 5.1 gave the present thread
  one duty of its two, sections 3 and 5.1 promised a crash dump the binaries do not write,
  section 20 named a GPU runner nobody hosts, section 22's table still placed the scatter, the
  cell-plus-offset format and the client binary a milestone late, and section 22.1 still owed
  crash reporting at milestone 2. Milestone 3's lanes read those sentences. This entry writes
  in D153, D154 and D155 where they touch them, section 14's sentence on textures as D170
  re-gates it, and section 22's paragraph on how milestone 3's criteria are read (D170).
  - *The revision is cut short of the milestone 2 plan's section 8.* The sentences that wait for
    a figure or a record of milestone 2's exit go out with that exit, as the next revision.
    Rules out an architecture that states a milestone 2 figure before its file exists.
  - *The marker moves with the status and section 8.1's sentence, as one unit.*
- Driven by: `docs/plans/milestone-2.md`, section 8; `docs/plans/milestone-3.md`, section 6;
  D153's and D155's "Replaced", which leave these sentences to this revision.
- Replaced: section 2's and section 12.1's "spiked in milestone 2"; sections 3's and 5.1's
  "crash dump", and section 5.1's "The binaries" where the cooker keeps its own hook; section
  20's "on a GPU runner nightly"; section 22's placing of the scatter and the cell-plus-offset
  format wholly in milestone 3 and of the client binary wholly in milestone 4, by the paragraph
  under the table; section 14's "block-compressed textures" as the cooker's output before
  milestone 5 (D170); section 22.1's crash reporting at milestone 2.

**D170. The milestone 3 plan: how its criteria are read, which machine proves each, what stands in for an RTX 3060, the order the GPU scene, native Metal, streaming and the world are built in, and what is re-gated** (§5.3, §9.4, §10, §12.1, §12.4, §12.5, §13, §14, §15, §19, §20, §22, §22.1, `docs/plans/milestone-3.md`)
- Why: section 22 gives milestone 3 four proofs and names no scene, no triangle count, no light
  count and no reading of "GPU"; it names a class of GPU of which no part was on hand; section
  22.1 owes memory budgets by this milestone; 32 verification rows gated it at `3fc0413`.
  `docs/plans/milestone-3.md` is the map and gives each decision's reasons; these are the
  decisions.
  - *The criterion's scene is `field-500k`, at 1,000,000 triangles a station*: 500,000
    instances, 450,000 static cooked instances from IO and 50,000 rows moved every tick through
    extract and the scatter, 64 meshes of three authored levels of detail chosen by projected
    size, three camera stations of which two draw 1,000,000 triangles within a tenth and one
    draws none. The weight is the scene generator's parameters. A native Metal sketch of the
    first draft's 2,000,000 triangles read about 5.0 to 5.1 ms on the M1 under load, and no
    weight was measured inside 4 ms. The weight stands while the frame reads 2.0 to 3.6 ms on
    Metal at each drawing station; a reading outside that band is the owner's, with the curve.
    Rules out a criterion met with every instance outside the frustum, or with none moving, and
    a count tuned after a miss with nobody asked.
  - *The GPU time is the frame's with no light in the scene*: the scatter, the cull, the
    compaction, the G-buffer's draws and the lighting pass over an empty grid, at 2560 by 1440
    offscreen, the median of sixty frames at each station. The lighting pass is inside because
    it is the engine's frame. The frame under 256 lights is recorded. Rules out a figure for
    the cull alone and one from a frame that stores the G-buffer.
  - *"RTX 3060-class" is read on the Windows laptop's RTX 4070 Laptop GPU at an 85 W power
    limit, as a stand-in, at 2 ms, and the class's own figure is carried at milestone 5.* The
    stand-in has more shader cores than a desktop RTX 3060 12 GB, half its power, and about
    256 GB/s of memory bandwidth against about 360, and its standing against the class was not
    measured. A pass does not show the class, and a miss is the owner's to rule on. The M1's
    file is an 8-core part's, and the 7-core part's figure is carried in the same row. Rules out
    a budget scaled by a ratio nobody measured.
  - *Vulkan is read on a discrete GPU and Metal on the M1.* The M1's frame under MoltenVK and
    KosmicKrisp is recorded and meets no criterion, and both drivers stay in the M1's merge gate
    through milestone 3: KosmicKrisp alone catches a removed barrier between two dispatches
    there, and the cull is a run of dispatches (D154's addendum). Rules out 4 ms read under a
    Vulkan driver.
  - *One draw for each pipeline is counted through a test-side wrapper over null, and the
    compacted buffers are compared as multisets with a reference cull on the host*, which
    computes in f64 and classifies with a margin the renderer's facade derives, over a buffer
    filled with a canary. Four logic mutations fail the comparison. Seven barrier mutations
    cover the cull's chain, and each is run with the GPU made to lag, under KosmicKrisp on the
    M1 and on the discrete GPU. Rules out a count read off a capture, a set that passes a
    triangle written twice, and a barrier held proven on a driver that orders the work itself.
  - *Culling is stage one.* No shader declares 64-bit atomics; a workgroup adds up its survivors
    and makes one 32-bit atomic add for each pipeline; the 32-bit bound is checked at load. A
    compacted buffer has a fixed capacity, and an overflow is clamped, counted and reported.
    Every slot below the drawn count is written in that frame. Rules out a GPU fault as the
    overflow's signal, and an overflow that draws an earlier frame's indices.
  - *Static cooked instances arrive as a region's block of slots and never pass through
    `Renderer::prepare`; the compacted index names a surviving cluster and a vertex within it;
    the cull reads at most one 64-byte line for each instance; `fullDrawIndexUint32` joins the
    required set; the cull's outputs are one set with a barrier across frames.* All are
    recommendations to the renderer's facade, which decides them.
  - *Milestone 3's renderer has no shadow, one view, no transparent pass, no decal, no GPU VFX,
    uncompressed textures and authored levels of detail.* All 48 graphics pipelines are created
    at load.
  - *A region persists when its persistent columns, compared key by key after an unload and a
    reload through the store, equal those before*, in a recorded session whose region holds each
    overlay record kind and a migrated resident, with a control session that hashes equal.
  - *Streaming runs in the headless binary and the client's local world.* The hold at a region
    boundary is milestone 4's.
  - *A kind the binary has no loader for is published from the pack's index*, an `asset-api`
    amendment. Rules out a server that decodes client art.
  - *A region's static collision is one immutable cooked asset bound into a solver by
    reference*, shared with the boom's query; a snapshot carries the reference; the bound of 64
    stays for `Collider` rows. A recommendation to `physics-api`'s facade, which decides it and
    writes sections 9.4's and 10's amendment.
  - *The memory budgets' shape is fixed now and their numbers by a planner's decision from
    result file `memory-m3`*, against a floor of a Mac with 8 GB of unified memory, and a PC
    with 16 GB of RAM and an 8 GB discrete card. No 8 GB Mac was on hand, so its floor holds by
    accounting. Each budget has a refusal a test provokes.
  - *Test content is generated in the tree by `cargo xtask scene`.* Rules out a third-party
    model in a public repository.
  - *`lactose-rhi-metal` starts from `rhi-api` as merged, has no facade lane and is built as two
    lanes; its device tests join the Metal step of `cargo xtask gpu`*, in two passes, the second
    under Metal API validation alone, since shader validation hides a dropped fence.
  - *Each backend reads GPU time itself, on frames submitted one at a time.* On Metal the
    frame's time runs from the earliest GPU start to the latest GPU end over its command
    buffers. On Vulkan it is read from timestamps written inside the frame's submit on a driver
    that passes both timestamp tests so, and otherwise from row 247's bracket with the empty
    frame's floor recorded beside it. A criterion reads the raw figure. Rules out a figure
    taken with frames in flight, and a floor subtracted on an assumption.
  - *Six facades come first*: the renderer's GPU scene, the renderer's lighting, `asset-api`'s
    residency, streaming over `sim`, `persist`, `app` and `bundle`, `physics-api`'s collision
    mesh, and `terrain`.
  - *Artist surfaces are decided after the lighting lane, on a spike's file.*
  - *Re-gated*: 64-bit atomics to milestone 5, with culling's stage three; the re-homing pass
    after a rebase, the streaming pack writer, block-compressed textures and a mesh simplifier
    to milestone 5.
- Driven by: architecture section 22 and the milestone 2 plan's exit step 8; D154's addendum,
  D158, D160, D161, D164 to D167; `docs/results/spike-metal-apple-m1-2026-11-17.md`; the plan's
  two first reviews and the GPU review's native Metal sketch of 8 December 2026, which is
  steering and in no result file; the machines on hand that day.
- Replaced: section 14's block-compressed textures as the cooker's output at milestone 3, which
  revision 3.5 restates (D169). Section 22's row 3 stands as written.
