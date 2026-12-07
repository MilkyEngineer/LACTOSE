# Milestone 3 plan: GPU-driven

Status: proposed, not approved, first draft. Written at main `3fc0413`, architecture revision 3.4,
on 8 December 2026, before milestone 2's exit. Milestone 2's lanes have merged, its measurement
commit is not yet chosen (D165), and two small lanes of its wait: `no-dozen`, which merges before
the head is chosen, and `cache-file`, which merges after the hash (D167). So milestone 2's measured
numbers are not all in. Where a decision here rests on one, section 5.20 names the number and its
row and says what the plan does on either side of it. No lane of this plan starts before the
measurement commit's hash is recorded, since until then only documents merge (D165). This plan maps
each milestone 3 criterion of architecture section 22, the section 22.1 decision due by milestone
3, and every `docs/verification.md` row that gates milestone 3, to a lane, the coordinator or the
owner. It orders the lanes and takes the decisions that order needs. It carries architecture
revision 3.5, which the milestone 2 plan's section 8 left to a planner's pass that has not run, and
proposes two `docs/decisions-log.md` entries and the verification row text that goes with them
(section 6). Section 8 says what this plan could not verify. Section 9 holds the four choices that
are the owner's, in the form the coordinator asks them in.

Conventions:

- A verification row is cited by its line number in `docs/verification.md` at `3fc0413` and by its
  opening words, since line numbers move.
- A name in code font such as `cull` is this plan's handle for a lane (section 3). Where it is also
  a crate's short name, the lane is that crate's.
- Cost is counted in agent runs, as `docs/plans/milestone-2.md` counts it. An implementation lane
  is seven: the lane, its review, about two fix rounds with a diff review each, and the merge.
  `reviewer-gpu` or `reviewer-concurrency` beside the first review adds one each (`docs/agents.md`,
  section 2). A third fix round this plan expects adds two. A small lane is five. A facade is six,
  and seven with a second reviewer. A spike that delivers a result file is seven. A planner's
  decision is three: the planner, its review and the coordinator's application. The totals are a
  floor.
- "The M1" is the development Mac, an Apple M1 on macOS 27.2.1. "The laptop" is the Windows laptop,
  and "the discrete GPU" is its RTX 4070 Laptop GPU, named to every run by `--adapter` (D166). "The
  work desktop" is the machine D165 admits for steering alone. "The desktop" is the owner's x86
  desktop, which had measured nothing at `3fc0413` (row 169).
- "The Vulkan drivers on the M1" are MoltenVK and KosmicKrisp, both of which the M1's merge gate
  runs (D154's addendum). "Metal" is `lactose-rhi-metal`, which this milestone builds.
- "The stand-in" is the discrete GPU, read in place of an RTX 3060-class part (decision 5.3).

## 1. The criteria

Section 22 gives milestone 3 four proofs, and section 22.1 one decision. Each proof is split where
its parts are proven in different places.

| # | Criterion | What proves it | Machine | File or run | Closed by |
|---|---|---|---|---|---|
| 1(a) | 500,000 instances, one indexed indirect draw per pipeline | Scene `field-500k` (decision 5.1) is held in the GPU scene. Null counts the frame's encoder calls: one `draw_indexed_indirect` with a count of one for each pipeline that has a cluster in the scene, at most 48, and no other draw outside a `RenderFeature` provider's passes. A build that draws per instance, per mesh or per cluster fails the count | CI, on null | `lactose-renderer`'s `integration` binary | `cull` |
| 1(b) | Through compacted index buffers | The compacted index buffer and the indirect arguments of each pipeline, read back through a copy, hold the triangles a reference cull on the host gives for the same latched view, compared as a set for each pipeline, at each camera station. Four mutations fail it: a frustum plane flipped, the level of detail off by one, a cluster's index base wrong, a pipeline's count dropped. The GPU is made to lag in one case, so a missing barrier or a missing residency call gives a wrong readback (D160, D161) | lavapipe on every pull request at 5,000 instances; the M1 on Metal and on both Vulkan drivers, and the discrete GPU, at 500,000 | `cargo xtask gpu`; result file `scene-500k` records the comparison's verdict beside the time | `cull`, `measure-m3` |
| 1(c) | The frame is the one drawn | The client's fixed-frame mode (the milestone 2 plan's decision 5.1) draws a reduced scene of 64 instances through the GPU scene, the cull and the G-buffer. A reference rasterised on the host from the mode's dump is compared at pixel centres, by that decision's margin | The M1 on Metal and on MoltenVK; the discrete GPU | Result file `triangle`, re-run on the milestone 3 frame under its own name, `scene-frame` | `lighting`, `measure-m3` |
| 2 | At most 2 ms GPU on RTX 3060-class at 1440p, on Vulkan | The GPU-driven path's time on `field-500k` (decisions 5.1 and 5.2): the median of sixty frames at each of three stations, each at or under 2 ms, on `lactose-rhi-vulkan`. Read on the stand-in and labelled as a faster part's; the class's own figure is carried (decision 5.3, question 1) | The discrete GPU, on mains power | `scene-500k` | `measure-m3`, the laptop's session |
| 3 | At most 4 ms GPU on M1-class at 1440p, on Metal | The same scene, stations and reading on `lactose-rhi-metal`, each station at or under 4 ms. The same frame on both Vulkan drivers on the M1 is recorded beside it and meets no criterion (decision 5.4) | The M1, in a quiet window | `scene-500k` | `measure-m3` |
| 4 | Regions persist across unload and reload | A recorded session under SOUR in which a region that holds every kind of overlay record is unloaded and reloaded through the store. Its persistent columns after the reload equal those before the unload, and the world hash at the session's last tick equals a control's in which the region stayed loaded and nothing in it was stepped meanwhile (decision 5.9). A save taken while the region is unloaded loads to the same columns | CI, on three platforms, in workers mode on a pull request and the full matrix nightly | `lactose-app`'s `integration` binary; the nightly's run id | `persist-stream`, `stream-impl` |
| 5(a) | Skinned characters on terrain: the simulation | A recorded session in which 256 characters walk a cooked terrain's collision for 600 ticks. The hash is equal on three platforms. Each character's root stays within the collision's tolerance of the terrain's surface, asserted against the cooked heights | CI, on three platforms | `lactose-app`'s `integration` binary | `collision-impl`, `terrain-impl`, `characters` |
| 5(b) | Skinned characters on terrain: the picture | The fixed-frame mode draws the same characters on the terrain. The skinning pre-pass's output, read back, equals the host's pose of each character's vertices within a stated bound, and `scene-frame`'s comparison holds over the characters and the terrain | The M1 on Metal; the discrete GPU | `scene-frame`; `cargo xtask gpu --client` | `skin`, `pose`, `characters` |
| 6 | Memory budgets per region, GPU and streaming, including the baseline-resident cost of overlay diffing (section 22.1) | A planner's decision that fixes each budget as a number, from result file `memory-m3` and against the floor the owner names (decision 5.14, question 3). Each budget is enforced by a refusal that a test provokes | The M1 and the laptop | `memory-m3`; the decision's entry | `measure-m3`, `budgets` |

Section 22 also names what milestone 3 delivers. Each has a proof, though no criterion counts it.

| Delivered | The proof it owes | Closed by |
|---|---|---|
| The GPU scene with cell plus offset | An instance placed 2^20 cells from the origin and one at the origin draw the same pixels under a camera in the same cell as each, on a device and against the host's reference | `scene-impl` |
| Cluster submission and culling | Criteria 1(a) and 1(b) | `cull` |
| Deferred tile-local lighting | On Metal the G-buffer's attachments are memoryless and the G-buffer and lighting are one render pass, which Metal API validation refuses if a memoryless attachment is stored or loaded. On Vulkan they are transient attachments read by the local read. The lit image of 16 lights over a reduced scene is compared with a reference shaded on the host at pixel centres. Under MoltenVK the local read restarts the Metal pass (D154), so tile memory is shown on Metal alone | `lighting` |
| Streaming regions with `persist`'s overlay against the cooked baseline | Criterion 4 | `stream-impl` |
| `terrain` | Criterion 5, and its clipmap's passes reaching the graph through `RenderFeature` with no edge the tiers file does not already allow | `terrain-impl` |
| Pose evaluation | Criterion 5(b) | `pose` |
| `rhi-metal` | The conformance suite's contract and output cases pass on the M1 under Metal API validation and Metal shader validation; criterion 3 | `metal` |
| Device-lost recovery, tested (section 19; re-gated to milestone 3 by D153) | A loss injected on null, and a real one from the Apple watchdog on the M1, each followed by a frame whose readback equals the frame before the loss (row 201) | `recovery` |

## 2. The verification rows

The 32 rows whose gate names milestone 3 at `3fc0413` each have an owner below, or are re-gated
with a reason. "Pass" is the coordinator's verification pass. Rows 258 and 261 are Done. Milestone
2's exit pass will re-gate to milestone 3 some of the rows it leaves open. The second table names
the ones this plan already knows a lane for, so that pass can cite it.

| Row | Opening words | Owner | What closes it |
|---|---|---|---|
| 36 | Apple M1 lacks 64-bit atomics | Re-gated to 5 | No shader of milestone 3 declares 64-bit atomics: the compaction's counters are 32-bit (decision 5.6). The row waits for culling's stage three |
| 66 | A region's asset set beyond its baseline's | `stream-design`, `cook-region`, `persist-stream` | How `persist` reads residents' `AssetRef`s, where the baseline declares its spawnable set, the table resolved again on a migration, and a failure reaching both ends at one tick. The `lactose-bundle` format change carries its version rule and golden bytes |
| 68 | The store traits have no residency, unload or budget methods | `residency-design`, `residency-impl` | The amended traits, their conformance cases, and the store's bodies |
| 84 | `lactose-sim` (D118) is implemented and reviewed | `stream-design` | Whether `sim` gains a frame-level request for a region a game system wants ahead of any anchor, decided with the sketch in `game-sim`. The hash's cost over regions is SOUR's and is recorded by `region-cycle` |
| 97 | Artist-defined surfaces behind fixed pipelines | `lighting-design`, `surface-dispatch`, a planner's decision | `SurfaceSample`'s layout frozen by the facade. The spike's file: the cooked switch against a function table on Metal and on MoltenVK at 1, 16 and 128 surfaces, and the sort's effect at 64. The proposal adopted or declined |
| 119 | Whole-component records against a field-level diff | `measure-m3`, then `budgets` | `region-cycle` records both sizes on the streaming scene. The decision says whether the diff gains a per-component rule |
| 127 | Client IO pool size | `io-measure` | The pool's size on the M1's four and four, under the streaming scene |
| 128 | Windows pack reads | `io-measure` | A handle per pool thread against overlapped reads, on the laptop |
| 129 | Utility QoS and IO on Apple | `io-measure` | Whether utility QoS throttles the pool's reads, against `setiopolicy_np` |
| 132 | The store's frame-entry rule | `stream-impl` | The rule re-checked where `asset` drives the tables. `PinnedTable::pin` replaces `Cooked::pin` |
| 136 | SILO's load call against section 5.1's 0.5 ms slice | `residency-design`, `residency-impl` | Whether the store slices the baseline's decode and the version hash. The baseline, a mesh pool and a texture measured against the slice |
| 137 | Kinds a binary has no loader for | `residency-design` | Publication from the pack's index alone, an `asset-api` amendment (decision 5.11). Criterion 4 runs in a binary that links no renderer, so it is on that criterion's chain |
| 138 | SILO bounds no loads in flight | `residency-impl`, then `budgets` | A bound in bytes on loads in flight, `LoadPriority` binding, and the peak of `AllocTag::Io` and `AllocTag::Asset` in `memory-m3` |
| 139 | Mounted packs are never unmounted | `residency-impl`, `watch` | Unloading a version and retiring a pack with residency. The dev session's descriptor count under the watch loop |
| 140 | Mount cost (D136) | `watch` | The mount's cost on Linux and Windows, in the watch loop's dev session |
| 141 | Lookups wait behind long steps | `residency-design` | Lookups off the lock, or long steps split. No lane calls a lookup from a frame-critical worker before this merges |
| 143 | The cooked pack set of a fresh process | `watch` | The watch leaves the store naming what a fresh process would, with no shadowed version named in between |
| 144 | A region's current baseline | `stream-design`, `cook-region`, `stream-impl` | The cooked region layout: a region's baseline hash, seed and atlas cell. `app::load` runs migrate, rebase and bundle against it |
| 145 | The lookup path's linearisation point | `stream-impl`, `measure-m3` | The lock's contention on the streaming scene, recorded in `region-cycle` |
| 147 | A prediction world holds at most 64 fixed colliders | `collision-design`, `collision-impl` | How cooked static scenery reaches a prediction world's solver outside the per-tick snapshot, and what replaces the bound (decision 5.12). Sections 9.4 and 10 change at the lane's merge |
| 159 | Binds across a save | `persist-stream` for the half gated 3 | The binds of a save whose sections are not all in memory travel beside the index. The corrupt-save half stays milestone 4's |
| 165 | glamx's symmetric eigen decomposition | `collision-design`, `collision-impl` | The route to `acos` and `cos` closed by a patch under section 8.2, or the feature refused, before `ShapeKind::Mesh` is registered in a world |
| 201 | Device-lost recovery | `recovery` | The recovery test on null and on the M1. The watchdog's figure re-checked on Metal |
| 202 | The device tests of milestone 2 are Vulkan's alone | `metal` | `lactose-rhi-metal` in `[test_support]`, and the graph's and the renderer's device tests run on it |
| 237 | A present that fails other than by `VK_ERROR_OUT_OF_DATE_KHR` | `recovery` | The failure injected, on Vulkan and on Metal's layer |
| 248 | Where macOS starts a frame-critical worker's paced job | Milestone 2's measurement, then the pass | This plan fixes no CPU frame budget on the M1 (decision 5.20). A placement proposal, if the rounds call for one, is owed before `measure-m3` reads a CPU figure as more than steering |
| 254 | The client's fault probe on x86 and on lavapipe | `metal-layer`, the laptop's session | `metal-layer` is the first change after milestone 2's exit that edits the client's present path. Its brief names the probe |
| 257 | `lactose-rhi-vulkan`'s device test `a_drop_while_unwinding` | `metal` or `scene-impl`, whichever first edits `tests/device.rs` | The brief of that lane names it |
| 258 | `lactose-asset`'s test `locking::no_queued_read_runs_after_the_drop` | Done | |
| 261 | A FIFO's end of file on macOS | Done | |
| 262 | `lactose-app-client`'s `PipelineCache` trusts the directory | Lane `cache-file`, milestone 2's | Merges after the hash (D167). It is not counted in section 3 |
| 263 | `lactose-rhi-metal`'s private copy of the pipeline cache | `metal-archive` | `SAFETY.md`, the owner-and-mode test, and when the copy is removed |

Rows gated at milestone 2 with a half that waits for `rhi-metal` or for the GPU scene. Each stays
milestone 2's to close or re-gate; this plan names where the waiting half lands.

| Row | Opening words | Lands in | The waiting half |
|---|---|---|---|
| 18 | Native Metal | The freeze decision, then `metal` | What `rhi-metal` may still amend (decision 5.16) |
| 183 | The viewport bounds an Apple GPU honours | `metal` | `viewport_bounds` reported by `rhi-metal`, probed in x and in y |
| 184 | Metal's event order | `metal` | The order re-checked with `rhi-metal`'s own encoders |
| 188 | The hosted macOS runners' Metal device | `metal` | Whether CI runs `rhi-metal`'s device tests (decision 5.20) |
| 218 | The waits across queues | `metal` | The waits priced on Metal. If the compute role's queue costs more than it saves, the cull runs in the graphics role |
| 219 | The persistent instance buffer is in device-only memory | `metal` | A private buffer with `gpuAddress`, made resident on both encoders |
| 220 | `Renderer::prepare` resolves a frame's rows on one worker | `scene-design` | Static cooked instances never pass through `prepare` (decision 5.7) |
| 223 | `rhi-metal` sets a stage's push bytes | `metal` | The first device run of the triangle pass under Metal shader validation |
| 225 | With the GPU made to lag, a dropped scatter-to-vertex barrier | `metal` | The same drop on Metal, where the residency call is the hazard's only guard |
| 247 | GPU timestamps on the M1's drivers | `metal`, `measure-m3` | `rhi-metal`'s own reading of GPU time, and the laptop's driver under the two timestamp tests |

## 3. The lanes

No lane starts before the measurement commit's hash is recorded (D165). Revision 3.5 and the two
decision entries are documents, so the coordinator may apply them during the hold, once the owner
has approved this plan. `lactose-rhi-metal` and `lactose-terrain` are already in
`crate-tiers.toml`, in the backend tier, the first in `[server_denylist]` and the second with its
edge to `lactose-renderer` under `[exceptions]`. Each joins a group of `[check_groups]` in
`tools/xtask/ci-policy.toml` in its first lane (D153). Six facades are written before their
bodies: `renderer`'s twice, `asset-api`'s, one over `sim`, `persist`, `app` and `bundle`,
`physics-api`'s and `terrain`'s. `rhi-metal` gets none: `crates/rhi-api/README.md` is its contract
(decision 5.16). Each row below is the size of a brief.

**Queue R, native Metal.** It needs nothing of the other queues, and criterion 3 waits for it.

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `metal` | `lactose-rhi-metal` without a window, against `rhi-api` as merged: the required set as the facade's table names it for Metal, the reported set, queues by role, buffers with `gpuAddress`, images, samplers made with `supportArgumentBuffers`, the heap as a tier 2 argument buffer, pipelines from the cook's metallib, an encoder per thread, each pass's `PassReach` turned into `useResource` calls, the fence around every use of a placed transient (D158), memoryless requests, the local read as framebuffer fetch, timelines over `MTLSharedEvent`, indirect draws and dispatch, copies, a loss as a value. `SAFETY.md` names D158's three residuals. The crate joins `[test_support]`. `cargo xtask gpu` gains the driver name `metal` (decision 5.18). The suite gains two output cases, which `rhi-vulkan` passes in the same change: indirect arguments written by a compute pass whose submit is made to lag, and an indirect dispatch (the Metal spike's "Not shown"). A reading of a command buffer's GPU time, exported as `rhi-vulkan` exports `Timestamps` (decision 5.17). With `reviewer-gpu`; a third fix round is expected | The hash recorded | The suite's contract and output cases on the M1 under Metal API validation and Metal shader validation. Each silent failure the spike lists fails a test when its guard is removed: a missing residency call, a sampler without `supportArgumentBuffers`, a heap slot rewritten while a pending frame reads it, a dropped fence. The graph's and the renderer's device tests pass on Metal. Rows 183, 184, 202, 218, 219, 223, 225, and 247's Metal half. The block per group of transients that share bytes, if the measurement D160 leaves to this lane calls for it | 10 |
| `metal-layer` | The swapchain over `CAMetalLayer`: the drawable cap, a nil `nextDrawable`, a resize, an occluded window, present on the present thread alone (section 5.1, D153, D159). `lactose-app-client` wires Metal on macOS and still runs on a Vulkan driver when a run asks for one. `lactose-platform`'s window cases and the swapchain's window cases run on Metal. The client's fault probe (row 254). With `reviewer-gpu` and `reviewer-concurrency` | `metal` | Criterion 1 of milestone 2, the triangle, on Metal under both validators. The window cases, as subprocesses. A present that blocks stalls neither the event pump nor a worker, by the test that shows it on Vulkan | 9 |
| `metal-archive` | The pipeline cache on Metal: a binary archive in a private copy whose directory the backend names itself, in the user's temporary directory, created new and readable by the user alone (D167). No archive is opened or serialised while shader validation is on. The identity the spike names is compared before the facade's length and checksum. Small, with `reviewer-gpu` | `metal` | Row 263: `SAFETY.md`, the owner-and-mode test, the copy's removal. A damaged archive, a foreign identity and a truncated file each leave the pipelines built from the metallib | 6 |

**Queue G, the GPU scene.** Criteria 1 to 3 wait for it.

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `scene-design` | Architect: `lactose-renderer`'s surface for the GPU scene. The cooked mesh, material and texture kinds and the crate that declares them. The global vertex pool, the cluster and level-of-detail tables, and their allocation with a region's arrival and departure. The instance record of the GPU scene, which may change `InstanceRecord` with the scatter's rule and both shaders in one change (D161). Static cooked instances as a region's block (decision 5.7). How one indexed draw's vertex stage finds its instance (decision 5.7). The cull's outputs: each pipeline's compacted index buffer, its capacity and its overflow (decision 5.6), and the indirect arguments. The skinning pre-pass's inputs and output. The heap's use by materials, and the protocol between a plan's transients and the heap that `crates/render-graph/README.md` leaves to milestone 3. What the renderer reports of its memory, by pool. The entry a recovery rebuilds through. With `reviewer-gpu` | The hash recorded | Every signature final, every body `todo!()`. The decision entry. Each record's layout stated once for the host and for Slang, as the README's "Records" table does | 7 |
| `scene-gen` | `cargo xtask scene <name> <dir>`: authored sources written from a seed, byte for byte the same on every host (decision 5.15). `field-500k`, its reduced forms, the characters and the terrain's heights. Small | `scene-design` | Two runs give equal bytes. The cooker cooks each scene | 5 |
| `cook-mesh` | `tools/cook`: meshes from glTF into pool-ready vertex streams, clusters and authored levels of detail, with skin weights; materials; uncompressed textures (decision 5.8). The asset's dependencies and the cycle check the cook's README leaves to the first kind that has any | `scene-design` | Golden bytes for each kind. Each refusal on a mutated source. A mesh pool and a texture measured against the 0.5 ms slice (row 136's two) | 7 |
| `scene-impl` | The bodies: pools, tables, the GPU scene's buffers, the slot table's region blocks, the heap's material slots, the memory report. With `reviewer-gpu` | `scene-design` | The cell-plus-offset proof of section 1. A region's block arrives and leaves with every pool back at its count. Each rule of the facade fails a test when removed. Hazards are proven by null's state rule and a readback with the GPU made to lag, never by a clean validation run (D160) | 8 |
| `cull` | The cull's compute pass per view from the latched view, stage one: frustum, distance and level of detail per instance. The binning by pipeline, the compaction, the indirect arguments, one indexed indirect draw for each pipeline, into a G-buffer that holds what `scene-frame` reads. The reference cull on the host. With `reviewer-gpu`; a third fix round is expected | `scene-impl` | Criteria 1(a) and 1(b), with their mutations. An overflow of a compacted buffer is clamped, counted and reported, and draws nothing past the buffer. The cull's time on the M1 as steering | 10 |
| `lighting-design` | Architect: the G-buffer's layout and `SurfaceSample` (row 97), position rebuilt from a colour target since Metal's fetch reads colour attachments, motion vectors as a target (section 12.5), the light records and their binning in camera-cell-relative space after the latch, the lighting pass over the local read, the uber-shader's material evaluation as a cooked switch of one surface, and `FeatureView` with the G-buffer for a `RenderFeature` provider. With `reviewer-gpu` | `scene-design` merged | As `scene-design`. `SurfaceSample`'s layout frozen | 7 |
| `lighting` | The bodies: the G-buffer pass, the binning, the lighting pass, memoryless attachments on Metal and transient ones on Vulkan. The 48 graphics pipelines created at load (section 12.5). With `reviewer-gpu` | `lighting-design`, `cull` | The tile-local proof of section 1. Criterion 1(c). The count of pipelines created, and the time to create them on each driver, in `scene-500k`'s header | 8 |
| `skin` | The skinning compute pre-pass, the palette's upload beside the ring, skinned clusters through the same compaction, bounds inflated by the skeleton's reach. With `reviewer-gpu` | `cull`, `cook-mesh` | The pre-pass's output equals the host's skinning of the same palettes, by readback. A character posed at its reach is not culled while any vertex is in view | 8 |
| `recovery` | Device-lost recovery: who makes the device again, which is the closure `lactose-app-client` made it with unless the lane shows a trait is needed (D158). Assets uploaded again, the GPU scene rebuilt from region data, a full extract. A present's failure injected (row 237). With `reviewer-gpu` | `cull`, `stream-impl` | Rows 201 and 237 | 8 |
| `surface-dispatch` | Spike, with a result file: the cooked switch against a Slang function table on Metal and on MoltenVK at 1, 16 and 128 surfaces, the G-buffer pass's time and the pipelines' creation time, and the sort by surface at 64 (the proposal's three rows). Then a planner's decision adopts or declines `docs/proposals/artist-surfaces.md` | `lighting`, `metal` | The file, and the decision's entry and amendments | 7 and 3 |

**Queue S, streaming and persistence.** Criterion 4 waits for it.

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `residency-design` | Architect: `lactose-asset-api`'s amendment. Residency, unloading, releasing a region's set, cancelling a request, a budget in bytes and `LoadPriority` binding, with `io`'s IO budget type (rows 68, 138). Publication of a kind the binary has no loader for (decision 5.11, row 137). Lookups off the lock or long steps split (row 141). Whether the store slices the baseline's decode and the version hash (row 136). Retiring a pack (row 139) | The hash recorded | The amended traits and their conformance cases, bodies `todo!()`. The decision entry | 6 |
| `residency-impl` | `lactose-asset` and `lactose-io` against it. With `reviewer-concurrency`, for the store's lock | `residency-design` | The conformance cases. A budget refused, a load cancelled, a version unloaded while a handle is held, each by a test. The baseline's load against the slice. Rows 68, 136, 138, 139's first half, 141 | 8 |
| `stream-design` | Architect, one change over `lactose-sim`, `lactose-persist`, `lactose-app` and `lactose-bundle`. The cooked region layout (row 144). A region's asset set beyond its baseline's and the spawnable set the baseline declares (row 66). The streaming ring driven by the store: per-anchor priority, a streaming budget, and the frame-level request of row 84. Unloading as the save's code path (section 15.2), the reload against a baseline the store streams, and the binds beside the index (row 159). `Cooked` replaced by the store's traits, with each signature that changes listed (`crates/app/README.md`). How a client's region arrival reaches the renderer's region block | `residency-design` merged, `scene-design` merged | As above, for four crates. The format changes named, each with its version rule | 6 |
| `cook-region` | `tools/cook`: a scene source into regions. Baselines, the region layout, each region's static instance block and asset set. The `lactose-bundle` format change | `stream-design`, `cook-mesh` | Golden bytes. A region whose set omits a resident's asset is refused at the cook | 7 |
| `persist-stream` | `lactose-persist`: the overlay against a streamed baseline, a section's asset table, residents' assets, the binds beside the index, and `load` through migrate, rebase and bundle against the region's current baseline | `stream-design`, `residency-impl` | Section 15.5's test, "unload and reload a region; persistent columns match", for each record kind. Golden bytes for the container's change. Rows 66, 144 and 159's half | 7 |
| `stream-impl` | `lactose-sim` and `lactose-app`: the ring over the store, in the headless binary and in the client's local world, where a region's arrival and departure reach the GPU scene. With `reviewer-concurrency` | `persist-stream`, `cook-region`, `residency-impl`, `scene-impl` | Criterion 4. Rows 132 and 145. A region never enters `Simulated` before its set is published (section 14), by a test that delays one asset | 8 |
| `io-measure` | The three IO rows, as measurements under the streaming scene. Small | `stream-impl` | Rows 127, 128 and 129, each with a ruling or a re-gate | 5 |
| `watch` | The directory watch (D153's re-gate): `io`'s request, the store's follow, the cooker's part. Off every criterion's chain, and last in its queue | `residency-impl`, `cook-region` | Rows 139's second half, 140 and 143 | 7 |

**Queue W, the world.** Criterion 5 waits for it.

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `collision-design` | Architect: `lactose-physics-api`'s `ShapeKind::Mesh` and the `CollisionMesh` kind, as its README sketches them. How a region's cooked static collision reaches each world's solver outside the per-tick snapshot, and what replaces the bound of 64 (decision 5.12, row 147). The route to `acos` (row 165). The one immutable asset the boom reads (section 13). With `reviewer-concurrency`, for an asset three readers share | The hash recorded | The amended facade and its conformance cases. The decision entry. The amendment text for sections 9.4 and 10 | 7 |
| `collision-impl` | `lactose-physics-rapier`, `lactose-predict` and the cook's collision kind. A third fix round is expected, since the proof is a hash on three platforms | `collision-design`, `stream-design` | The conformance cases. A recorded session over a cooked mesh hashes equal on three platforms, in every SOUR mode. A rollback over a region's collision restores no mesh, only its reference. Rows 147 and 165 | 9 |
| `terrain-design` | Architect: `lactose-terrain`. Cooked height tiles, the clipmap's passes as a `RenderFeature` provider, the collision it exports as a region's `CollisionMesh`. With `reviewer-gpu` | `lighting-design`, `collision-design` | The facade. The clipmap's centre converts through the render-space type (section 12.4) | 7 |
| `terrain-impl` | The bodies and the cook's terrain processor. With `reviewer-gpu` | `terrain-design`, `lighting`, `collision-impl` | The terrain drawn equals a reference from the cooked heights at pixel centres. The collision's heights equal the drawn heights at the clipmap's finest level | 8 |
| `pose` | `lactose-presentation`'s pose evaluation: the render skeleton and clip kinds, their cook from glTF, and the palette handed to the renderer's skinning input | `scene-design`, `cook-mesh` | A pose equals a reference evaluated in the test from the clip's keys. The pose's cost for 256 characters as steering. Nothing of it is read by the simulation (section 17) | 7 |
| `boom` | Boom collision in the presentation schedule, against the static collision asset. Small | `collision-impl` | The boom shortens against a cooked wall and never reads a world that is stepping | 5 |
| `characters` | The proof scene: the sketch in `game-sim` walks 256 characters over the terrain, and the client draws them. With `reviewer-gpu` | `skin`, `pose`, `terrain-impl`, `stream-impl` | Criteria 5(a) and 5(b) | 8 |

**Queue M, measurement and the exit.**

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `measure-m3` | `cargo xtask measure` gains `scene-500k`, `scene-frame`, `region-cycle` and `memory-m3` (section 4), with a file for each driver. A header gains the machine's memory, the GPU's dedicated memory and, on a laptop, its power source. With `reviewer-gpu` | `cull`, `lighting`, `metal`, `stream-impl`, `characters` | Each measurement runs on the M1 and writes a file the checks of `docs/results/README.md` accept. A run on battery, or with the GPU's reading of time failing its own test, writes no criterion file | 8 |
| `budgets` | A planner's decision: section 22.1's budgets as numbers, and rows 119 and 138's rulings | `memory-m3` on the M1 and the laptop | The entry and its amendments, and each budget's refusal named by test | 3 |
| The exit | Section 7's steps: the files, the criteria review by `reviewer` and `reviewer-gpu`, the project review the owner opted into, and their fix round | Every queue drained | Section 7 | about 12 |

**Order.** Queues R, G, S and W start together once the hash is recorded: `metal`, `scene-design`,
`residency-design` and `collision-design` need nothing but that.

| Queue | Lanes | Runs |
|---|---|---|
| R | `metal`, `metal-layer`, `metal-archive` | 25 |
| G | `scene-design`, `scene-gen`, `cook-mesh`, `scene-impl`, `cull`, `lighting-design`, `lighting`, `skin`, `recovery`, `surface-dispatch` and its decision | 78 |
| S | `residency-design`, `residency-impl`, `stream-design`, `cook-region`, `persist-stream`, `stream-impl`, `io-measure`, `watch` | 54 |
| W | `collision-design`, `collision-impl`, `terrain-design`, `terrain-impl`, `pose`, `boom`, `characters` | 51 |
| M | `measure-m3`, `budgets`, the exit | 23 |
| | | 231 |

The longest chain is `scene-design`, `scene-impl`, `cull`, `lighting`, `terrain-impl`,
`characters`, `measure-m3`, the exit: 69 runs one after another. The second is
`residency-design`, `residency-impl`, `stream-design`, `persist-stream`, `stream-impl`,
`characters`. `stream-design` waits for two facades, so `scene-design` and `residency-design` are
briefed first. `watch`, `io-measure`, `boom`, `metal-archive` and `surface-dispatch` are on no
criterion's chain, and the coordinator fills free slots with them.

**Rules that bind every lane of this plan.**

- A lane that records, submits or synchronises GPU work is reviewed by `reviewer-gpu` beside
  `reviewer` at its first review, and one that shares memory between threads by
  `reviewer-concurrency` (`docs/agents.md`).
- Each merge of a GPU crate runs the M1's gate first: `cargo xtask gpu` under MoltenVK and under
  KosmicKrisp, and under `metal` from `metal`'s merge on (decision 5.18). The runs hold the
  session's GPU lock and never overlap a window test.
- A hazard on a resource a shader reaches through data alone is proven by null's state rule and
  by a readback with the GPU made to lag. A clean validation run is no evidence of it (D160). On
  Metal the guard is the residency call, and its removal must fail a test.
- Every rule a facade states fails a test when it is removed.
- A crate's integration tests are one binary (D150). A new cooked kind carries golden bytes and a
  format version. A format that changes carries its version rule.
- A system that writes hashed state is declared in a library and runs in a recorded test (section
  8.3). Criteria 4 and 5(a) are such tests.
- A lane amends an interface in the change that needs it, and its merge calls the amendment out
  (section 20). After `metal` merges, an amendment of `rhi-api` lands with both device backends
  passing the suite.
- No lane reads a milestone 2 figure that is not yet on main as more than steering (decision
  5.20).

## 4. Machines, workloads and result files

The machines are milestone 2's. No RTX 3060 is among them.

| Machine | What it can show | What it cannot |
|---|---|---|
| The M1: Apple M1, four performance and four efficiency cores, macOS 27.2.1, with Xcode and the pinned Vulkan SDK's MoltenVK and KosmicKrisp. Its memory size is recorded nowhere in the tree at `3fc0413` | Criterion 3: it is the class section 22 names. `rhi-metal` under Metal API validation and Metal shader validation. A G-buffer in tile memory. A real device loss, from the GPU watchdog. The Vulkan frame under two drivers, as a record. Agents run on it, so every lane's device tests do | A discrete GPU. Timing outside a quiet window. A missing barrier between two GPU uses by pixels, since Metal orders tracked resources itself (the milestone 2 plan, section 4) |
| The laptop: Intel i7-12650H, six performance and four efficiency cores, an RTX 4070 Laptop GPU on NVIDIA's driver 610.78 at `3fc0413`, Windows 11, driven through its own agent session. Its Intel UHD Graphics is refused by the backend and is not run (D166) | Criterion 2, as the stand-in. Vulkan on a discrete GPU. GPU-assisted validation. A write-combined ring. Pack reads on Windows (row 128) | The class's own figure: it is a faster part than an RTX 3060, and its power limit is the laptop's. A figure taken on battery. An integrated GPU |
| The work desktop, as D165 admits it: steering alone, under the machine name `work-desktop-windows`, nothing of its checked in, no row closed by it, its reports naming no host, user or domain | The GPU-driven path on a second vendor's Windows driver before the laptop's session, and that session's commands rehearsed | The record. A criterion. A window that is not a remote session's |
| The desktop: the owner's. Its CPU, its GPU and its second system are unknown until its first sitting (row 169) | Nothing this plan counts on. If its first sitting names a GPU of RTX 3060's class or slower, the carried row of decision 5.3 is its to close | Anything without the owner at it |
| linux-x64 runner: lavapipe | Criterion 1(b) at 5,000 instances on every pull request. The suite's new cases. Criteria 4 and 5(a) | Timing. Tile memory. A vendor's driver |
| windows-x64 runner: no Vulkan driver | The build, the lints, null. Criteria 4 and 5(a) | Any device call |
| macos-arm64 runner: Xcode, a virtual GPU | Cooking metallibs. Criteria 4 and 5(a). Whether it can run `rhi-metal`'s device tests is row 188's answer (decision 5.20) | Timing |

**What this plan needs to know of the work desktop.** It assumes nothing of that machine's GPU.
Row 252 and D165 record an AMD part and its driver as they stood when the machine was lent, and
this plan reads no figure against either. Before a lane's steering run is sent there, the
coordinator records five things in row 252: whether the machine is still lent; its GPU, its
driver's version and its dedicated memory as they then stand; whether that driver offers the
facade's required set, the local read among them; whether it has a usable timestamp period on
the graphics queue's family; and whether D165's rule still binds it unchanged. A 2560 by 1440
offscreen target needs no window, so the remote session bounds nothing the steering run reads.

**Three kinds of sitting produce every file a criterion rests on.**

- *The M1's quiet window*: `scene-500k` on Metal, then on MoltenVK and on KosmicKrisp;
  `scene-frame`; `region-cycle`; `memory-m3`. One commit, nothing else running, load recorded.
- *The laptop's session*: `scene-500k`, `scene-frame`, `region-cycle` and `memory-m3` on the
  discrete GPU, on mains power, with `--adapter`, under the Windows pin D165 set.
- *CI*: criteria 1(a), 1(b) at 5,000 instances, 4 and 5(a).

The files are taken at one commit, which the exit names as D165 named milestone 2's. Whether its
hold is repeated is asked when that commit is chosen, not here.

| Measurement | Workload | Read against |
|---|---|---|
| `scene-500k` | `field-500k` (decision 5.1) at 2560 by 1440, offscreen. Sixty frames at each of three stations after a warm-up of sixty. The frame's GPU time with no light in the scene, by the device's own clock (decisions 5.2 and 5.17), with the same frame under 256 lights, the triangles each station draws, the cull's verdict against the host's reference, the pipelines created and their creation time recorded beside it | 2 ms on the stand-in on Vulkan (criterion 2). 4 ms on the M1 on Metal (criterion 3). Nothing under MoltenVK, KosmicKrisp or lavapipe |
| `scene-frame` | The client's fixed-frame mode over the reduced scene, and over the characters on the terrain | Criteria 1(c) and 5(b): the comparison holds or the file is not written |
| `region-cycle` | A region of 100,000 rows, each overlay record kind among them, unloaded and reloaded sixty times in the headless binary. The unload's diff, the reload's decode and apply, the baseline's resident bytes, the overlay's size whole-component and field-level (row 119), the lookup lock's contention (row 145), the hash's cost over the loaded regions (row 84) | No criterion: criterion 4 is a test. It feeds `budgets` |
| `memory-m3` | `field-500k` with the streaming ring full, the characters and the terrain. The peak of each `AllocTag`, the renderer's report by pool, the graph's placed block, each compacted buffer's high-water mark against its capacity, the loads in flight | The floor of question 3, by `budgets` |

A file is checked in as `docs/results/README.md` rules, with its machine, date, commit, topology,
workers, load, driver and adapter. A file from the stand-in says so in its first line.

## 5. Decisions this plan takes

Each is a recommendation the owner approves with the plan. Each names what would change it. Four
of them rest on a choice that is the owner's, and section 9 asks it.

**5.1 The criterion's scene is `field-500k`.** Section 22 counts instances and names no scene. The
scene holds 500,000 instances on a jittered grid at 4 m spacing, a square of about 2.8 km. 450,000
are static cooked instances, which reach the GPU scene from IO as their regions' blocks (section
5.3). 50,000 are rows that move every tick and reach it through extract and the scatter, the
count milestone 2's extract criterion moves (D153). There are 64 meshes, each with three authored
levels of detail of 1,024, 128 and 16 triangles, drawn through four of the G-buffer's sixteen
pipelines. Three camera stations are read. `near` stands in the field at eye height, where about
20,000 instances survive the cull. `far` looks down the field from above, where about 125,000
survive at the coarsest level and distance culling takes the rest. `away` looks out of the field,
where none survives, and reads the path's floor. `near` and `far` each draw 2,000,000 triangles
within a tenth, and the file records the count the reference cull gives. `scene-gen` fixes the
seed and the stations' poses to give those counts. The scene has no skinned instance and no
terrain: criterion 5 has its own. This rules out a criterion met on a scene whose instances are
all outside the frustum, one met on instances that never move, and a triangle count nobody
stated. What would change it: `cull`'s steering on the M1 putting 2,000,000 triangles far from
either budget in either direction. The owner is then asked with the measured curve; no lane
moves the count.

**5.2 The GPU time is the frame's, with no light in the scene.** The frame is the scatter of the
50,000 moved rows, the cull, the compaction, the G-buffer's draws and the lighting pass over an
empty light grid, into a 2560 by 1440 offscreen target. It is read as the median of sixty
frames at each station, and each station is held to the budget. The lighting pass's fixed cost
is inside the figure because it cannot be taken out: on a tile-based GPU the G-buffer and the
lighting are one render pass, shaded tile by tile, and no clock separates them (section 12.5).
The discrete GPU reads the same frame so that the two figures mean one thing. The same frame
under 256 lights is recorded beside it under no budget, since no document counts milestone 3's
lights (D164). The present thread's blit is outside the figure. This rules out a figure for the
cull alone, which no resolution would bear on, and a figure from a frame that stores the
G-buffer, which the engine never draws on Metal. What would change it: the owner reading the
budget as the lit frame's (question 2). The 256 lights then move inside the figure, section 22's
paragraph says so, and nothing else in this plan moves.

**5.3 "RTX 3060-class" is read on the stand-in, and the class's own figure is carried.** No RTX
3060 is on hand, and the desktop's GPU is unknown (row 169). The discrete GPU is a faster part by
its maker's own ordering; this plan quotes no ratio, because none was measured on this workload.
A miss at 2 ms on a faster part fails the criterion. A pass shows the path meets 2 ms on Vulkan
on a discrete GPU, and does not show the class. So criterion 2 is closed on the stand-in's file,
labelled, as milestone 1 closed on the M1's files with its x86 half carried (D151), and a new row
holds the class's figure open at milestone 5. The file's header records the GPU's power limit and
that the laptop ran on mains. This rules out a criterion called met for a class no file names,
and a budget scaled by a ratio taken from elsewhere. What would change it: the desktop's first
sitting naming a GPU of the class or slower, which then reads criterion 2 itself; or the owner's
answer to question 1.

**5.4 "On Vulkan and Metal" is Vulkan on a discrete GPU and Metal on the M1.** Each budget is read
on the backend its machine ships with. The M1's frame under MoltenVK and under KosmicKrisp is
recorded in `scene-500k` and meets no criterion. One indexed indirect draw for each pipeline needs
no multi-draw (D42), so both drivers are expected to run it, with the G-buffer out of tile memory
under MoltenVK (D154); nothing in the tree has shown it, and D154 says MoltenVK cannot carry the
path as the product's. What they cost is a fact worth having when the interim path's retirement
is decided. Both drivers stay in the M1's gate through milestone 3 (question 4). They are the
only hardware on which an agent can run `lactose-rhi-vulkan` before a laptop's session, and
KosmicKrisp alone runs GPU-assisted validation on the M1 (D154's addendum). A test of the frame
that a driver cannot run is named in that driver's row and skipped by name under it, and the
Vulkan frame's first hardware is then the work desktop's steering run and the laptop's session.
This rules out 4 ms read under a Vulkan driver on the M1, and a Vulkan backend that reaches
hardware only at a sitting. What would change it: `rhi-metal` passing every device test both
drivers run, with a nightly lavapipe run under GPU-assisted validation judged enough.

**5.5 One draw for each pipeline is counted, and the compacted set is compared.** Null counts
encoder calls, so criterion 1(a) is a test in CI and not a reading of a capture. The reference
cull is host code in the renderer's tests, written from the facade's rule and not from the
shader. Sets are compared, not orders, because the compaction's order is the GPU's. This rules
out a draw count read off a debugger and a cull checked by looking. What would change it:
nothing this plan foresees.

**5.6 Culling is stage one, and the compaction's capacity is a budget.** Milestone 3 culls by
frustum, distance and level of detail for each instance (section 12.4). Hierarchical-Z,
meshlets and the visibility buffer are stages two and three and are not built. The compaction
counts with 32-bit atomics: a pipeline's triangles in a frame are far under 2^32, so no shader
of milestone 3 declares 64-bit atomics, and row 36 waits for stage three. Each pipeline's
compacted index buffer has a fixed capacity, set at load from section 22.1's GPU budget. A frame
whose survivors exceed it draws what fits, counts the rest and reports the count; it never
writes past the buffer and never reallocates in the frame. This rules out a buffer sized by the
worst case of every instance at its finest level, and a GPU fault as the overflow's signal. What
would change it: `cull` finding that a 32-bit counter per pipeline contends enough to matter on
the M1, in which case the counter is split per workgroup, still at 32 bits.

**5.7 Static cooked instances arrive as a region's block, and the index carries the instance.**
Two questions are `scene-design`'s first, and this plan recommends an answer to each. Static
instances take a contiguous run of slots for their region, allocated when the region arrives
and freed when it leaves, with no hashing by key and no pass through `Renderer::prepare`. That
call took 21.4 ms on one worker for 100,000 replaced keys as steering on a loaded M1 (rows 220
and 238), and a region's arrival must not cost a frame. The compacted index is not a bare index
into the vertex pool, since one draw for a pipeline has no instance of its own. It names a
surviving cluster and a vertex within it, and the vertex stage reads the cluster's instance and
vertex base from the table the cull wrote and reads the vertex through the pool's address, as
milestone 2's vertex stage reads its instance record: the cook already refuses a vertex input
that is not a built-in (`tools/cook/README.md`). Post-transform reuse holds within a cluster.
This rules out a transformed vertex buffer written each frame and a per-instance draw. What would
change it: the architect showing a form with fewer indirections that still gives one draw.

**5.8 What milestone 3's renderer leaves out.** Section 22 names the GPU scene, cluster
submission, culling and deferred tile-local lighting. So milestone 3 builds no shadow and no
cascade, one view, no forward transparent pass and no transparency sort, no decal, no GPU VFX,
and no post-processing. All 48 graphics pipelines are created at load, as section 12.5 rules,
and only the G-buffer's draw. Textures are uncompressed: block-compressed formats are not in
`rhi-api` and wait for content. Levels of detail are authored, so the cook holds no mesh
simplifier. Whether the instance record carries a scale and a material override is
`scene-design`'s, since it owns the record. This rules out a renderer built ahead of its
milestone (section 20). What would change it: criterion 5(b) failing for want of one of these,
which the `characters` lane reports before it builds it.

**5.9 A region persists when its persistent columns survive, and a control session agrees.** The
test is section 15.5's. The region holds one of each overlay record kind of section 15.2 before
it is unloaded: a spawn, a spawn from the baseline, a destroy, a component added, one removed,
one changed, which the diff writes whole today (row 119), and an ownership change, and one
resident that migrated in with an asset its baseline does not name. The unload writes records
by the save's code path. The reload reads the baseline through the store and applies the overlay. Persistent columns are compared before and
after, key by key. A control session keeps the region loaded and steps nothing in it while the
other has it unloaded, and the two hash equal at the last tick. This rules out a test that
compares a region with itself after a round trip of bytes alone, and one whose region holds only
baseline rows. What would change it: `stream-design` finding that a transient column's zeroing on
reload reaches the hash, or that the hash folds something of a region's own state that differs
between the two sessions. The control then does the same to its region, and the test says so.

**5.10 Streaming at milestone 3 runs in the headless binary and in the client's local world.** No
server binary exists before milestone 4. Section 14's hold of a player at a boundary until the
client is ready is milestone 4's, with `net`. A teleport or respawn into an unloaded region
stays two-phase in the game, and `stream-design` decides whether `sim` gains a request for it
(row 84). What would change it: nothing short of moving `app-server` forward.

**5.11 A kind the binary has no loader for is published from the pack's index.** The headless
binary links no renderer and resolves a region's set that names meshes and textures (row 137).
Loaders that keep nothing would put client art's decode into a server. So `residency-design`
amends `asset-api` to publish such a kind from the index alone: its identity, version and
dependencies, and no bytes read. What would change it: the architect finding that a set's
resolution needs a fact only the asset's body holds.

**5.12 A region's static collision is one immutable cooked asset, bound into a solver by
reference.** This plan recommends it to `collision-design`. The asset is loaded by the store and
shared by handle among the stepping world's solver, a prediction world's solver and the boom's
query, so presentation never touches a mutating world (section 13). It enters a solver when its
region enters `Simulated` and leaves at the unload, at a tick boundary, as part of the region's
recorded state. A snapshot and a rollback carry the reference and never the shapes, so their
cost does not grow with the mesh. The bound of 64 stays for `Collider` rows, and cooked scenery
is bounded by the region's collision budget in bytes instead (decision 5.14). The route to
`acos` and `cos` (row 165) is closed before `ShapeKind::Mesh` is registered in any world: by a
patch under section 8.2 where the route is reached, and by building cooked meshes without the
feature that computes pseudo-normals where it is not needed. Whether the cooker emits the
acceleration structure or the loader builds it under section 8.2 is the facade's, and a hash
equal on three platforms is the proof either way. This rules out static scenery as rows, a
snapshot that copies a mesh, and a second copy of the collision for presentation. What would
change it: the hash differing between platforms with the route closed, which is a finding for
the owner and stops `collision-impl`.

**5.13 Criterion 5 is 256 characters.** They are one skinned mesh of 64 bones under one render
skeleton, walking a terrain of one region's tiles. With the camera rig and 16 lights the scene
presents under 5,000 rows, so D164's count for the snapshot stands and is not restated. The
simulation side is `anim`'s sim skeleton and a state machine the sketch builds in code; cooked
state machines wait for `game-content`. This rules out a criterion met by one character. What
would change it: the owner wanting a crowd, which restates D164's count first.

**5.14 The budgets get their shape now and their numbers from a file.** Section 22.1 owes memory
budgets by milestone 3. Their shape is decided here, so lanes can build the refusals. The GPU
budget is a set of fixed capacities chosen at load: instance slots, the vertex and index pools,
each pipeline's compacted buffer, the heap's slots, the texture pool. A region's budget is in
bytes of host memory by `AllocTag`, its resident baseline counted in it, since an unload's diff
needs the baseline resident. The streaming budget is the regions resident at once and the bytes
of loads in flight. Each has a refusal that is a value and a counter, and a test that provokes
it. The numbers are a planner's decision, `budgets`, taken from `memory-m3` on the M1 and the
laptop against the floor the owner names (question 3), before the exit. This rules out budgets
guessed before anything was measured, and budgets that nothing enforces. What would change it:
the owner moving the numbers to milestone 5, which amends section 22.1's row and leaves the
shape and the refusals here.

**5.15 Test content is generated in the tree.** The repository is public, and no third-party
model enters it. `cargo xtask scene` writes glTF and scene sources from a seed, and the cooker
cooks them, so every proof runs the cooker's real path. What would change it: the owner
supplying content under a licence the repository can carry.

**5.16 `rhi-metal` starts from the facade as merged, not from the freeze decision.**
`crates/rhi-api/README.md` already takes a side on the Metal spike's three conflicts (D158), and
section 20 lets a lane amend an interface in the change that needs it. The freeze decision is a
record, owed at milestone 2's exit (D153): what is frozen, what was amended, what `rhi-metal`
may still amend. `metal`'s brief cites it if it exists and does not wait for it. The backend
gets no facade lane, because its public surface is its constructor. Its binding to Metal is
named in its brief from the spike's program, which was never checked in, and any new dependency
is called out at its merge. This rules out a second design pass over a contract two backends
already meet. What would change it: the freeze decision reopening a signature, which `metal`
then rebases onto.

**5.17 Each backend reads GPU time itself.** `rhi-api` has no query, and gains none.
`lactose-rhi-vulkan` exports `Timestamps`, read in the layout milestone 2 proved on the M1 (row
247). `lactose-rhi-metal` exports a command buffer's GPU start and end, and the criterion's
frame is submitted as a command buffer of its own. Each reading has a test that times work of a
known length on the device, and a criterion file is written only where that test passes. A new
row holds what Metal's interval includes. This rules out a host clock around a submit and a
wait. What would change it: Metal's interval failing its test on the M1, in which case
`measure-m3` reads the counter sample buffers at stage boundaries instead and the row says so.

**5.18 One command runs Metal's device tests: `cargo xtask gpu --driver metal`.** It is D153's
rule with one more name. On the M1 the gate's order is `metal`, `moltenvk`, `kosmickrisp`. Under
`metal` the run sets Metal API validation and Metal shader validation, and a test that opens a
binary archive runs in a pass of its own without shader validation, since the spike found an
archive unsafe under it. What would change it: nothing this plan foresees.

**5.19 Re-gated.** Row 36 to milestone 5, with stage three. The re-homing pass after a rebase
(`crates/persist/README.md`) to milestone 5, with content patches: until then a record the
rebase drops is logged and discarded. The streaming pack writer (`crates/asset/README.md`) to
milestone 5: `field-500k`'s pack fits in memory. Block-compressed textures and a mesh simplifier
to milestone 5. The hold at a region boundary stays milestone 4's.

**5.20 Milestone 2's open numbers, and what this plan does on either side of each.**

- *Extract's time at 50,000 moved rows* (`extract-50k`; rows 16 and 192). `field-500k` moves the
  same 50,000. Met or restated, the scene's count stays: criteria 2 and 3 read the scatter's GPU
  time, which extract's time on the host does not enter.
- *Pipeline creation cost under MoltenVK and KosmicKrisp* (`gpu-cost`; rows 15 and 34). Either
  way one test creates all 48 pipelines and every other test creates what it draws with. If
  that one test takes over a minute under a driver, it runs under that driver nightly alone.
- *The conformance run on the laptop, and the freeze decision* (row 18). Clean: `metal` cites
  the record. A defect: its fix is milestone 2's, and `metal` rebases onto it (decision 5.16).
- *The placement rounds on macOS* (row 248). This plan fixes no CPU frame budget on the M1; its
  timed criteria are GPU time. Under a tenth on efficiency cores: nothing moves. Over a tenth:
  the placement proposal the row asks of the planner is owed before `measure-m3` reads any CPU
  figure as more than steering, and no lane waits for it.
- *The waits across queues* (rows 218 and 255). The cull shares the instance buffer and the
  compacted buffers with the frame's graphics passes, so by D160's rule it runs in the graphics
  role whatever the waits cost. No pass of the criterion's frame runs in the compute role.
- *`Renderer::prepare` on a quiet machine* (rows 220 and 238). Decision 5.7 keeps static
  instances out of it at any figure. If the quiet figure for 50,000 rows among 100,000 is over a
  60 Hz frame, the forked form D161 allows is `scene-impl`'s first task; if not, it is not built.
- *Timestamps on the laptop's driver* (row 247). They pass the two tests: `scene-500k` uses
  them. They fail: no criterion file is written on the laptop and the owner is asked then.
- *The hosted macOS runner's Metal device* (row 188). Argument buffers tier 2 on an Apple GPU
  family: the `gpu` job gains a `metal` step. Otherwise CI builds and lints `rhi-metal` and its
  device tests are the M1's gate alone.
- *The check jobs' medians* (D153). Under ten minutes: `rhi-metal` and `terrain` join a group.
  Over: a small lane splits the group first, outside this plan's count.
- *The desktop's first sitting* (row 169). It names a GPU, which decides who closes the carried
  row of decision 5.3.

**5.21 Artist surfaces are decided after `lighting`, on a file.** `lighting-design` freezes
`SurfaceSample`, which the proposal asks for before the first cooked surface. `lighting` builds
material evaluation as a cooked switch of one surface, which is right whether the proposal is
adopted or declined. The spike measures the switch against the function table, and a planner's
decision follows (row 97, D153). This rules out adopting the proposal on its argument alone.
What would change it: the spike failing to build a function table under MoltenVK at all, which
answers the question for that backend.

## 6. Text for the coordinator (exact)

Every OLD below occurs exactly once in its file at `3fc0413`, and an OLD or a NEW may span lines.
Revision 3.5's entry is D168 and the plan's is D169; if another decision is applied first, each
moves up by one, here and wherever sections 1 to 9 cite them. All of it is documents, so it may be
applied during D165's hold. It is applied at the owner's approval of this plan, in one step, with
the owner's four answers. Where an answer other than the recommended one changes a text, the
change is given beside it.

Revision 3.5 is cut short of the milestone 2 plan's section 8. It carries the rulings of D153 to
D155 that a lane of milestone 3 reads, and milestone 3's own reading. The rest of that list
names a figure or a record that milestone 2's exit produces: the two "measured in milestone 2"
sentences of section 5.3, section 20's sentence on when `rhi-api` freezes and its sentence on
the desktop's sittings, sections 12.2, 12.4 and 19 on what milestone 2 built, and section 22's
paragraph on how milestone 2 exited. Those go out with the exit's record, as the next revision.

### Architecture revision 3.5

Ten amendments to `docs/architecture.md` and one line of `CLAUDE.md`. `CLAUDE.md` is the owner's
file: its line is proposed here and applied only on the owner's approval. The marker is one
unit. The status, section 8.1's "At revision 3.4" and `CLAUDE.md`'s marker line are applied
together or not at all.

**The status.** `docs/architecture.md`, line 7. OLD:

~~~
Status: design baseline, revision 3.4, after three adversarial reviews and an editorial pass;
revision 3.3 settles what the whole-project review of milestone 1 found against this document
and writes in the rulings of `docs/plans/milestone-1.md`: how milestone 1's criteria are read,
what moves to later milestones, and the workflow in force; revision 3.4 follows milestone 1's
exit and states where what a world registers may be declared (D152). Every section is a decision,
~~~

NEW:

~~~
Status: design baseline, revision 3.5, after three adversarial reviews and an editorial pass;
revision 3.3 settles what the whole-project review of milestone 1 found against this document
and writes in the rulings of `docs/plans/milestone-1.md`: how milestone 1's criteria are read,
what moves to later milestones, and the workflow in force; revision 3.4 follows milestone 1's
exit and states where what a world registers may be declared (D152); revision 3.5 writes in the
Apple path, the present thread and the crash report as the milestone 2 plan ruled them (D153 to
D155) and how milestone 3's criteria are read (D169). Every section is a decision,
~~~

**Section 8.1.** Line 597. OLD:

~~~
At revision 3.4
~~~

NEW:

~~~
At revision 3.5
~~~

**`CLAUDE.md`, the marker.** Line 3. OLD:

~~~
Revision marker: architecture 3.4.
~~~

NEW:

~~~
Revision marker: architecture 3.5.
~~~

**Section 2, the Graphics row.** Line 57. OLD:

~~~
Native Metal backend in milestone 3 for Apple Silicon. MoltenVK and KosmicKrisp spiked in milestone 2 as interim Apple paths.
~~~

NEW:

~~~
Native Metal backend in milestone 3 for Apple Silicon. Until it lands the Apple path is MoltenVK, with KosmicKrisp measured beside it (D154).
~~~

**Section 5.1, the present thread.** Line 272. OLD:

~~~
- The platform thread pumps OS events. A dedicated present thread calls present so a blocking
  `nextDrawable` or FIFO present never stalls the event pump or a worker.
~~~

NEW:

~~~
- The platform thread pumps OS events. A dedicated present thread calls present so a blocking
  `nextDrawable` or FIFO present never stalls the event pump or a worker. It also submits every
  command that reads or writes a swapchain image, on a present queue no other thread submits to
  where the device offers a family that can draw and present, and on the graphics queue
  otherwise. The frame renders into one of two or more offscreen targets, never the one the
  present thread holds (D153).
~~~

**Section 5.1, the panic hook.** Line 312. OLD:

~~~
The binaries install a panic hook that writes a crash dump and
calls `abort`.
~~~

NEW:

~~~
The binaries install `lactose-app`'s panic hook, which writes a
text report and calls `abort`; minidumps are decided at milestone 5 (D155).
~~~

**Section 12.1, the first sentence.** Line 1055. OLD:

~~~
Thin, explicit, modern, with every claimed common feature verified in the milestone 2 spike.
~~~

NEW:

~~~
Thin, explicit, modern, with every claimed common feature verified by the RHI spike under
MoltenVK and the native Metal spike before the facade was written (D153, D158).
~~~

**Section 12.1, the Apple path.** Line 1074. OLD:

~~~
Apple path: MoltenVK encodes one Metal draw per multi-draw-indirect command on the CPU, so it
cannot carry the GPU-driven path. Milestone 2 spikes MoltenVK and KosmicKrisp and records
indirect-draw behaviour and pipeline creation cost. Native Metal lands in milestone 3.
~~~

NEW:

~~~
Apple path: MoltenVK encodes one Metal draw per multi-draw-indirect command on the CPU, and its
local read restarts the Metal pass, so it does not carry the GPU-driven path as the product's.
It is the interim path, with KosmicKrisp measured beside it (D154). Native Metal lands in
milestone 3 as `lactose-rhi-metal` and is the client's backend on macOS from then. Both Vulkan
drivers stay in the development Mac's merge gate through milestone 3 (D169).
~~~

For question 4's second option the last sentence reads "KosmicKrisp stays in the development
Mac's merge gate through milestone 3 (D169)." For its third it is left out.

**Section 20, conformance.** Line 1415. OLD:

~~~
RHI conformance runs under lavapipe on Linux CI and
  on a GPU runner nightly.
~~~

NEW:

~~~
RHI conformance runs under lavapipe on Linux CI on every pull
  request. No GPU runner is hosted: hardware runs are the development Mac's at every merge of a
  GPU crate and the Windows laptop's after each such push (D153), and from milestone 3 the Mac's
  runs include `lactose-rhi-metal` (D169).
~~~

**Section 22, milestone 3's reading.** Line 1526, the end of the paragraph on milestone 1's
criteria. OLD:

~~~
and its SOUR half is run only if its precision half passes, which it did not (section 16,
D146).
~~~

NEW:

~~~
and its SOUR half is run only if its precision half passes, which it did not (section 16,
D146).

Milestone 3's criteria are read as follows (D169). The 500,000 instances are those of one cooked
scene: 450,000 static cooked instances, which reach the GPU scene from IO, and 50,000 rows that
move every tick and reach it through extract and the scatter. The GPU time is the frame's with
no light in the scene: the scatter, the cull, the compaction, the G-buffer's draws and the
lighting pass over an empty light grid, into a 2560 by 1440 offscreen target, read on the
device's own clock as the median of sixty frames at each of three camera stations, two of which
draw 2,000,000 triangles. The same frame under 256 lights is recorded and meets no budget. Metal
is `lactose-rhi-metal` on an Apple M1, held to 4 ms. Vulkan is `lactose-rhi-vulkan` on a discrete
GPU under Windows, held to 2 ms. No RTX 3060-class part was on hand: the figure is an RTX 4070
Laptop GPU's, a faster part's, and the class's own figure is carried in `docs/verification.md`.
The frame under MoltenVK and KosmicKrisp is recorded and meets no criterion. One indexed
indirect draw for each pipeline is counted on the null backend, and the compacted buffers are
compared with a reference cull on the host. A region persists when its persistent columns,
compared after an unload and a reload through the store, equal those before, in a recorded
session whose region holds each kind of overlay record. Skinned characters on terrain are 256
characters walking a cooked terrain's collision in a recorded session, drawn through the
skinning pre-pass.
~~~

For question 2's second option, "with no light in the scene" becomes "with 256 lights in the
scene", "over an empty light grid" becomes "over their grid", and the sentence "The same frame
under 256 lights is recorded and meets no budget." is left out. For question 1's second option
the two sentences from "No RTX 3060-class part" read "No RTX 3060-class part was on hand: the
figure is an RTX 4070 Laptop GPU's, held to 1.5 ms in its place." For its third they are left
out. For its fourth they are left out and section 22's row 3 names the part.

**Section 22.1, crash reporting.** Line 1536. OLD:

~~~
| Crash reporting: minidumps and symbol upload | 2 |
~~~

NEW:

~~~
| Crash reporting: minidumps and symbol upload (D155) | 5 |
~~~

For question 3's third option, section 22.1's row "Memory budgets per region, GPU, streaming,
including the baseline-resident cost of overlay diffing | 3 |" becomes "Memory budgets per region,
GPU, streaming, including the baseline-resident cost of overlay diffing: their shape and refusals
by 3, their numbers by 5 | 3 and 5 |".

### Decision entry: revision 3.5

```
**D168. Architecture revision 3.5: the Apple path, the present thread and the crash report as the milestone 2 plan ruled them, and how milestone 3's criteria are read** (§2 Graphics, §5.1, §8.1, §12.1, §20, §22, §22.1, `CLAUDE.md`, `docs/plans/milestone-2.md`, `docs/plans/milestone-3.md`)
- Why: the milestone 2 plan left its rulings to reach the architecture in revision 3.5, a
  planner's pass that did not run, so at `3fc0413` section 2 still called MoltenVK and
  KosmicKrisp spikes to come, section 12.1 said the same, section 5.1 gave the present thread
  one duty of its two, section 5.1 promised a crash dump the binaries do not write, section 20
  named a GPU runner nobody hosts, and section 22.1 still owed crash reporting at milestone 2.
  Milestone 3's lanes read those sentences. This entry writes in D153, D154 and D155 where they
  touch them, and adds section 22's paragraph on how milestone 3's criteria are read (D169).
  - *The revision is cut short of the milestone 2 plan's section 8.* The sentences that wait for
    a figure or a record of milestone 2's exit go out with that exit, as the next revision.
    Rules out an architecture that states a milestone 2 figure before its file exists.
  - *The marker moves with the status and section 8.1's sentence, as one unit.*
- Driven by: `docs/plans/milestone-2.md`, section 8; `docs/plans/milestone-3.md`, section 6.
- Replaced: section 2's and section 12.1's "spiked in milestone 2"; section 5.1's "crash dump";
  section 20's "on a GPU runner nightly"; section 22.1's crash reporting at milestone 2.
```

### Decision entry: the plan's rulings

```
**D169. The milestone 3 plan: how its criteria are read, which machine proves each, what stands in for an RTX 3060, the order the GPU scene, native Metal, streaming and the world are built in, and what is re-gated** (§5.3, §9.4, §10, §12.1, §12.4, §12.5, §13, §14, §15, §19, §20, §22, §22.1, `docs/plans/milestone-3.md`)
- Why: section 22 gives milestone 3 four proofs and names no scene, no triangle count, no light
  count and no reading of "GPU"; it names a class of GPU of which no part was on hand; section
  22.1 owes memory budgets by this milestone; 32 verification rows gated it at `3fc0413`.
  `docs/plans/milestone-3.md` is the map and gives each decision's reasons; these are the
  decisions.
  - *The criterion's scene is `field-500k`*: 500,000 instances, 450,000 static cooked instances
    from IO and 50,000 rows moved every tick through extract and the scatter, 64 meshes of three
    authored levels of detail, three camera stations of which two draw 2,000,000 triangles and
    one draws none. Rules out a criterion met with every instance outside the frustum, or with
    none moving.
  - *The GPU time is the frame's with no light in the scene*: the scatter, the cull, the
    compaction, the G-buffer's draws and the lighting pass over an empty grid, at 2560 by 1440
    offscreen, the median of sixty frames at each station on the device's own clock. On a
    tile-based GPU the G-buffer and the lighting are one render pass and no clock separates
    them. The frame under 256 lights is recorded. Rules out a figure for the cull alone and one
    from a frame that stores the G-buffer.
  - *"RTX 3060-class" is read on the Windows laptop's RTX 4070 Laptop GPU as a stand-in, at
    2 ms, and the class's own figure is carried at milestone 5.* A miss on the faster part fails
    the criterion; a pass does not show the class. Rules out a budget scaled by a ratio nobody
    measured.
  - *Vulkan is read on a discrete GPU and Metal on the M1.* The M1's frame under MoltenVK and
    KosmicKrisp is recorded and meets no criterion, and both drivers stay in the M1's merge gate
    through milestone 3. Rules out 4 ms read under a Vulkan driver.
  - *One draw for each pipeline is counted on null, and the compacted buffers are compared with a
    reference cull on the host*, as sets, with four mutations and one case with the GPU made to
    lag. Rules out a count read off a capture.
  - *Culling is stage one.* No shader declares 64-bit atomics. A compacted buffer has a fixed
    capacity, and an overflow is clamped, counted and reported. Rules out a GPU fault as the
    overflow's signal.
  - *Static cooked instances arrive as a region's block of slots and never pass through
    `Renderer::prepare`; the compacted index names a surviving cluster and a vertex within it.*
    Both are recommendations to the renderer's facade, which decides them.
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
    result file `memory-m3`*, against a floor of 8 GB of unified memory and an 8 GB discrete
    card. Each budget has a refusal a test provokes.
  - *Test content is generated in the tree by `cargo xtask scene`.* Rules out a third-party
    model in a public repository.
  - *`lactose-rhi-metal` starts from `rhi-api` as merged and has no facade lane; each backend
    reads GPU time itself; `cargo xtask gpu --driver metal` runs its device tests.*
  - *Six facades come first*: the renderer's GPU scene, the renderer's lighting, `asset-api`'s
    residency, streaming over `sim`, `persist`, `app` and `bundle`, `physics-api`'s collision
    mesh, and `terrain`.
  - *Artist surfaces are decided after the lighting lane, on a spike's file.*
  - *Re-gated*: 64-bit atomics to milestone 5, with culling's stage three; the re-homing pass
    after a rebase, the streaming pack writer, block-compressed textures and a mesh simplifier
    to milestone 5.
- Driven by: architecture section 22 and the milestone 2 plan's exit step 8; D154's addendum,
  D158, D160, D161, D164 to D167; `docs/results/spike-metal-apple-m1-2026-11-17.md`, "Not
  shown"; the machines on hand on 8 December 2026.
- Replaced: nothing. Section 22's row 3 stands as written.
```

The entry's third, fourth, second and thirteenth bullets follow questions 1, 4, 2 and 3. For an
answer other than the first, the bullet takes that option's words from section 9.

### Verification rows

Row 36's change is anchored on its opening words. The seven new rows are appended to the table
that holds row 263. Every other row of section 2 changes when its lane merges.

~~~
--- the row "Apple M1 lacks 64-bit atomics": replace its gate cell ---
5. Re-gated from 3 (D169): no shader of milestone 3 declares 64-bit atomics, the compaction's counters being 32-bit; the row waits for culling's stage three

--- new row ---
| The class's own figure for milestone 3's GPU budget (D169): section 22 holds the GPU-driven path to 2 ms on an RTX 3060-class part, no such part was on hand, and criterion 2 is closed on the Windows laptop's RTX 4070 Laptop GPU, a faster part, in result file `scene-500k`. A pass there does not show the class. Owed: `scene-500k` on an RTX 3060 or a slower discrete GPU, by the same command, at the commit of the laptop's file or a later one. The desktop's first sitting says whether its GPU is such a part | 5 |

--- new row ---
| What a Metal command buffer's GPU interval includes (D169): `lactose-rhi-metal` reads GPU time as a command buffer's GPU start and end, and milestone 3's criterion on the M1 is read from it. Not known on the M1 under macOS 27.2.1: whether the interval holds time the buffer waited behind another, whether a render pass's tile shading is all inside it, and how it compares with counter samples at stage boundaries. Lane `metal`'s test times a dispatch and a render pass made to last about 100 ms on the device, as the timestamp tests of `lactose-rhi-vulkan` do, and a criterion file is written only where it passes | 3 |

--- new row ---
| Indirect arguments written by the GPU, on Metal (D169): the native Metal spike drew from an indirect buffer the host wrote, and its "Not shown" lists arguments a compute pass writes, as the cull's does. Owed by lane `metal`: the suite's output case in which the compute pass's submit is made to lag and the draw still reads its arguments, with the buffer made resident on both encoders, on Metal and on every Vulkan driver the gate runs; and the same case with the residency call removed, which must fail | 3 |

--- new row ---
| A compacted index buffer's overflow (D169): each pipeline's buffer has a fixed capacity, and a frame whose survivors exceed it draws what fits and reports the rest. Owed by lane `cull`: the clamp shown by a readback with a canary past the buffer, on null and on a device; the counter reported through the renderer; and `memory-m3`'s high-water mark for each pipeline on `field-500k`, from which the capacities are set | 3 |

--- new row ---
| The memory of the machines milestone 3 budgets against (D169): no result file's header records a machine's memory or a GPU's dedicated memory at `3fc0413`, and the development Mac's size is written nowhere in the tree. Lane `measure-m3` adds both to the header, and `memory-m3` is read against the floor the owner named | 3 |

--- new row ---
| The M1's Vulkan drivers on the GPU-driven frame (D169): one indexed indirect draw for each pipeline needs no multi-draw, so MoltenVK and KosmicKrisp are expected to run milestone 3's frame, and nothing has shown it. Lanes `cull` and `lighting` record, for each driver, each device test it cannot run and why, and `scene-500k` its time. A test a driver cannot run is skipped by name under that driver. The list is read when the interim path's retirement is decided | 3 |

--- new row ---
| The laptop's power state in a GPU figure (D169): the stand-in for milestone 3's discrete GPU is a laptop's, whose power limit follows its power source and its firmware's mode. Lane `measure-m3` records the power source and writes no criterion file on battery. Not known: whether the limit holds steady over a run of sixty frames, and what limit the driver reports | 3 |
~~~

For question 1's third or fourth option the first new row is left out.

### Other text

Decision 5.19's re-gates change one sentence each in `crates/persist/README.md` (the re-homing
pass) and `crates/asset/README.md` (the streaming pack writer), where "milestone 3" becomes
"milestone 5". `crates/present-api/README.md` says `Decal` reaches the GPU scene at milestone
3: decision 5.8 leaves decals out, and that sentence changes with `lighting-design`.
`crates/rhi-api/README.md` cites the recovery row as "verification row 192" in two places; the
row is 201 at `3fc0413`, and `recovery` cites it by its opening words. Each of these is a lane's
edit or the coordinator's, after the hold.

## 7. The exit

Milestone 3 exits when these have happened, in this order.

1. A measurement commit exists, named as D165 named milestone 2's. The M1's quiet window and the
   laptop's session have run on it, and `scene-500k`, `scene-frame`, `region-cycle` and
   `memory-m3` are on main for each.
2. Every queue of section 3 has drained, so section 22's delivers are on main.
3. The `gpu (lavapipe)` job is green on main with the suite's new cases. A nightly at or after
   the measurement commit whose `sour` jobs pass has compared criteria 4 and 5(a) equal on three
   platforms. The run ids are in the rows.
4. The owner has approved `budgets`, and the artist-surfaces decision is taken.
5. The coordinator's pass has left every row of `docs/verification.md` whose gate names
   milestone 3 Done or re-gated.
6. A `reviewer` and a `reviewer-gpu` read each criterion of section 1 against its test and its
   file. They report one verdict for each: met; met as restated, naming the decision; met on the
   stand-in, for criterion 2; or not met. They re-run what they can on the M1.
7. The owner rules on every "not met": another lane, or a restatement recorded in the decisions
   log. Whether a project review reads the seams at that commit is asked then.
8. The owner is asked whether MoltenVK and KosmicKrisp leave the M1's gate, with each driver's
   record.
9. The planner writes the milestone 4 plan.

## 8. What this plan could not verify

- Nothing was run. No probe was written. Every statement about Metal is the native Metal spike's
  file or a decision entry's, and every figure quoted is a row's.
- That MoltenVK and KosmicKrisp run milestone 3's frame. D154 says MoltenVK cannot carry the
  GPU-driven path, and decision 5.4 reads that of the product, not of a test. A new row holds it.
- That 2,000,000 triangles is the right weight for `field-500k`. No measurement of this engine
  bears on it. It is a choice, stated so that it can be attacked, and decision 5.1 says who
  moves it.
- How much faster the stand-in is than an RTX 3060. No ratio is quoted. That an RTX 3060 was sold
  with 8 GB as well as 12 GB, and the smallest M1 with 8 GB, is from memory of the makers'
  published lists and was not checked against a source.
- The development Mac's memory, the laptop GPU's dedicated memory and its power limit. None is in
  the tree.
- The work desktop as it now stands. Section 4 lists what the coordinator records before using it.
- Every milestone 2 number of decision 5.20.
- What a Metal command buffer's GPU interval includes. Criterion 3's reading rests on a test
  `metal` has yet to write.
- Whether decision 5.7's index, which names a cluster and a vertex within it, is an amendment of
  section 12.4's "over a global vertex pool". `scene-design` says so in its decision entry if it
  is.
- Where parry computes pseudo-normals and whether a cooked mesh can do without them. Decision
  5.12 takes it from row 165's text.
- The line numbers of section 2. Milestone 2's exit pass will move them; the opening words hold.
- The run counts. `metal` may prove to be two lanes, and `stream-design` crosses four crates in
  one change. The total of 231 is a floor.
- The READMEs of `lactose-predict`, `lactose-io`, `lactose-anim` and `lactose-bundle` were read
  at the lines that name milestone 3, not whole. `lactose-rhi-metal` and `lactose-terrain` do not
  exist yet and have no README.
- Whether the rest of the milestone 2 plan's section 8 list is rightly left to the exit. Three
  of its items name no figure: the pinned Slang, the denylist's reach and the minimal renderer.
  A reviewer may want them in this revision.

## 9. Questions for the owner

Each stands alone. The first option of each is the plan's recommendation.

```json
{
  "questions": [
    {
      "header": "3060 class",
      "question": "Milestone 3 holds the GPU-driven path to 2 ms on an 'RTX 3060-class' GPU at 1440p, but no RTX 3060 is on hand. The machines are the Apple M1, the Windows laptop with an RTX 4070 Laptop GPU, and the work desktop, which runs as steering only. Your own desktop's GPU is not recorded anywhere in the repository. The laptop's GPU is a faster part than an RTX 3060, so a miss on it would fail the criterion but a pass would not show the class. How should the plan read 'RTX 3060-class'?",
      "multiSelect": false,
      "options": [
        {
          "label": "Stand-in, class carried (Recommended)",
          "description": "Close the criterion on the laptop's RTX 4070 at the full 2 ms, label the file as a faster part's, and keep a verification row open at milestone 5 for a run on a 3060-class part. This follows milestone 1, which closed on the M1 with its x86 half carried."
        },
        {
          "label": "Stand-in, tighter budget",
          "description": "Hold the laptop's RTX 4070 to 1.5 ms and call the criterion met for the class. It closes at milestone 3, on a ratio that no measurement in the repository supports."
        },
        {
          "label": "Wait for a 3060",
          "description": "The criterion stays open until an RTX 3060-class GPU is on hand, for instance in your desktop. Milestone 3 cannot exit before that file exists."
        },
        {
          "label": "Rename the reference part",
          "description": "Amend the architecture to name the RTX 4070 Laptop GPU at 2 ms as the reference. This raises the lowest GPU the engine is measured against."
        }
      ]
    },
    {
      "header": "GPU budget",
      "question": "The architecture's criterion reads '500k instances through compacted index buffers with one indexed indirect draw per pipeline, at most 2 ms GPU on RTX 3060-class and 4 ms on M1-class at 1440p'. It does not say whether lighting is inside the budget, and no document says how many lights the scene has. On a tile-based GPU such as the M1's, the G-buffer and the lighting are one render pass, so the lighting pass's fixed cost cannot be timed apart from the draws. The plan fixes the scene at 500,000 instances and 2,000,000 drawn triangles. What should the 2 ms and 4 ms cover?",
      "multiSelect": false,
      "options": [
        {
          "label": "Frame without lights (Recommended)",
          "description": "The scatter, cull, compaction, G-buffer draws and the lighting pass over an empty light grid. The same frame with 256 lights is recorded beside it under no budget."
        },
        {
          "label": "Frame with 256 lights",
          "description": "The same frame lit by 256 lights must fit the budget. It is harder to meet, and it fixes a light count that no document states today."
        }
      ]
    },
    {
      "header": "Memory floor",
      "question": "The architecture owes memory budgets per region, for the GPU and for streaming by milestone 3. The plan fixes their shape now and takes their numbers from a measurement before the milestone exits, but a budget needs a ceiling, and no document names the smallest machine the engine must fit. The development Mac's memory size is not recorded in the repository either. Which floor should the budgets be set against?",
      "multiSelect": false,
      "options": [
        {
          "label": "8 GB floor (Recommended)",
          "description": "A Mac with 8 GB of unified memory and a discrete card with 8 GB. That is the smallest M1 and a size the RTX 3060's class includes, so the budgets match the parts the criteria name."
        },
        {
          "label": "16 GB floor",
          "description": "A Mac with 16 GB of unified memory and a discrete card with 12 GB. The budgets are looser, and the smallest M1 is then outside what the engine promises."
        },
        {
          "label": "Numbers at milestone 5",
          "description": "Record usage at milestone 3 and fix the numbers at milestone 5 with the game's content. The budgets' shape and their refusals are still built now. This amends the architecture's table of later decisions."
        }
      ]
    },
    {
      "header": "M1 Vulkan",
      "question": "Once the native Metal backend merges, each merge of a GPU crate would run the device tests three times on the M1, one after another: on Metal, on MoltenVK and on KosmicKrisp. About twelve such merges are planned. MoltenVK is the Apple path 'until native Metal' (D154), and both Vulkan drivers are in the M1's merge gate today because MoltenVK runs Metal's validators and only KosmicKrisp runs GPU-assisted validation there. They are also the only hardware on which an agent can run the Vulkan backend between laptop sessions. Which Vulkan drivers should stay in the M1's gate during milestone 3?",
      "multiSelect": false,
      "options": [
        {
          "label": "Keep both (Recommended)",
          "description": "Metal, MoltenVK and KosmicKrisp at every GPU-crate merge through milestone 3. Whether either leaves is asked at the milestone's exit, with each driver's record."
        },
        {
          "label": "Keep KosmicKrisp only",
          "description": "MoltenVK leaves the gate once the client runs on Metal. GPU-assisted validation stays; the headless swapchain tests, which skip under KosmicKrisp, then run on no Vulkan hardware on the M1."
        },
        {
          "label": "Metal only",
          "description": "Both Vulkan drivers leave the gate when the Metal window lane merges. The Vulkan backend then reaches hardware only on the laptop and, as steering, on the work desktop."
        }
      ]
    }
  ]
}
```
