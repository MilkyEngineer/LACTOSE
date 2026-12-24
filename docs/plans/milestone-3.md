# Milestone 3 plan: GPU-driven

Status: approved by the owner on 8 December 2026, with the first option of each of section 9's
four questions, and applied by the merge that brought it to main, on `4f79c96` (section 6). It
is the second draft and answers the first reviews by `reviewer` and `reviewer-gpu`. Written at
main `3fc0413`, architecture revision 3.4, on 8 December 2026, before milestone 2's exit.
Milestone 2's lanes have merged, its measurement commit is not yet chosen (D165), and two small
lanes of its wait: `no-dozen`, which took D168 and merged at `4f79c96` before the head was
chosen, and `cache-file`, which merges after the hash (D167). So milestone 2's measured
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

Amended on 23 December 2026 with the owner's approval: `memory-m3` measures three worlds, each
alone, and the floors are held by a sum over them (section 4 and decision 5.14). The answer to
question 3 of section 9 had a run on the laptop show a PC's two figures whole. It now shows each of
the three worlds under them, and the three together are held by the sum, as the Mac's already were.

Amended again on 23 December 2026 on the owner's answer: the budgets' numbers come from the M1's
files alone. A PC's two floors hold by the same sum as the Mac's, and the laptop's run of
`memory-m3` stays owed as a row and is no condition of `budgets` (decision 5.14, D194). Lane
`budgets-impl` sets the numbers in the binaries before the record and builds the one region a
step takes in under the free pace, nine runs (section 3).

Milestone 3 exited on 24 December 2026. The verdicts, the nightly and what is carried to milestone 5
are D197's addendum of that day.

Amended by D195, on the owner's ruling of 14 December 2026: lane `metal-loss` joins queue R, six
runs, or seven with `reviewer-concurrency`, and the measurement commit holds it (sections 3 and
7). It lets the window of a lost Metal device go where the device's drop leaks.

Amended for the exit on 23 December 2026, on the owner's answer: milestone 3 exits on the M1's
files and on CI, no PC with a GPU being at hand. Criterion 2 and the discrete GPU's halves of
criteria 1(b), 1(c) and 5(b) are not read and are carried to milestone 5, and no verdict calls
them met (D197). Section 1's rows, section 4's sittings, decision 5.3 and section 7's steps 1,
6, 7 and 8 say so. Every other line that waits for the laptop's session, for the laptop's run
after a push, for a desktop's sitting or for the stand-in stands as the plan's record and holds
no exit.

One figure of this draft is not the tree's. The GPU review built the first draft's frame as a
native Metal program and ran it on the M1 under load. This plan calls it "the sketch" and quotes
it as steering: it is hand-written, it is not the engine, and it is in no result file. A new row
of section 6 carries its figures into `docs/verification.md`.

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
  floor, and section 3 gives the figure milestone 2's record makes this plan expect.
- "The M1" is the development Mac, an Apple M1 with 16 GiB on macOS 27.2.1
  (`docs/results/spike-metal-apple-m1-2026-11-17.md`, "Machine"). Its GPU has eight cores, by the
  GPU review's read of the machine; no file in the tree records the count. "The laptop" is the
  Windows laptop, and "the discrete GPU" is its RTX 4070 Laptop GPU, named to every run by
  `--adapter` (D166). Section 4 gives what was read of it on 8 December 2026. "The work desktop"
  is the machine D165 admits for steering alone. "The desktop" is the owner's x86 desktop, which
  had measured nothing at `3fc0413` (row 169).
- "The Vulkan drivers on the M1" are MoltenVK and KosmicKrisp, both of which the M1's merge gate
  runs (D154's addendum). "Metal" is `lactose-rhi-metal`, which this milestone builds.
- "The stand-in" is the discrete GPU, read in place of an RTX 3060-class part (decision 5.3).
  No PC with a GPU is at hand for milestone 3's exit, so the stand-in reads nothing in it.
  Whatever below waits for the laptop's session, for the laptop's run after a push, for a
  desktop's sitting or for the stand-in is not read in milestone 3, holds no exit, and is
  carried to the milestone its row of `docs/verification.md` names: 5 for criterion 2 and for
  the discrete GPU's halves of criteria 1(b), 1(c) and 5(b) (D197).
- "The sketch" is the GPU review's native Metal program, as above. Its figures are of frames
  submitted one at a time unless the text says otherwise.

## 1. The criteria

Section 22 gives milestone 3 four proofs, and section 22.1 one decision. Each proof is split where
its parts are proven in different places.

| # | Criterion | What proves it | Machine | File or run | Closed by |
|---|---|---|---|---|---|
| 1(a) | 500,000 instances, one indexed indirect draw per pipeline | Scene `field-500k` (decision 5.1) is held in the GPU scene. `lactose-rhi-null` keeps no call log, so a test-side wrapper over it counts the frame's encoder calls, as `Logged` does in `crates/render-graph/tests/common/mod.rs`: one `draw_indexed_indirect` with a count of one for each pipeline that has a cluster in the scene, at most 48, and no other draw but these: a `RenderFeature` provider's, in its own passes and inside the geometry pass; and in a lit frame the lighting's one `draw` of three vertices and one instance, after the local read (D177). The count is taken without the lighting and with it. A build that draws per instance, per mesh or per cluster fails the count | CI, on null | `lactose-renderer`'s `integration` binary; over `field-500k`'s instances, `scene_frames::geometry::lighting::a_frame_over_the_field_s_instances_draws_once_for_each_pipeline`, since the exit | `cull`; `lighting`, for the lit frame |
| 1(b) | Through compacted index buffers | Each pipeline's compacted index buffer is filled with a canary before the frame. After it, the buffer and the indirect arguments are read back through a copy, at each camera station. The arguments' index count is three times the triangles a reference cull on the host gives for the same latched view, and the drawn slots hold those triangles as a multiset, so a triangle written twice fails and so does a drawn slot the frame did not write (decision 5.5). The reference classifies with a stated margin, and an instance inside it may go either way, whole. Four logic mutations fail the comparison: a frustum plane flipped, the level of detail off by one, a cluster's index base wrong, a pipeline's count dropped. Sixteen hazards are named for the cull's chain in the table of `crates/renderer/README.md`, "The cull chain's hazards", and thirteen barrier mutations are built, rows 1, 2 and 16 of the README's table being one encoder line told apart by which producer lags, and rows 6 and 8 of it one Vulkan transition; each is run on the discrete GPU, its producer made to lag where it is a shader, and a mutant no device run in reach can fail is held by review, as the README's table marks it (decision 5.5, whose seven D172's list extends). Those between two dispatches may fail under KosmicKrisp on the M1, which is a record, not the proof; all thirteen are run on the discrete GPU, the build of rows 1, 2 and 16 once with each producer lagging, each beside its control, and a mutant no device run in reach can fail is recorded as held by review, as the README's table marks it. On Metal a missing residency call on a buffer the vertex stage reaches by address fails under Metal shader validation, not by a readback (row 18) | lavapipe on every pull request at 5,000 instances; the M1 on Metal and on both Vulkan drivers at 500,000; the barrier mutations under KosmicKrisp on the M1. The discrete GPU's half, the comparison at 500,000 and the thirteen mutations there, three with a producer lagging, is not read in milestone 3 and is carried to milestone 5 (D197) | `cargo xtask gpu`; `tools/xtask/barrier-mutations.py`; result file `scene-500k` records the comparison's verdict beside the time | `cull`, `measure-m3`; the discrete GPU's half, the laptop's session at milestone 5 |
| 1(c) | The frame is the one drawn | The client's fixed-frame mode (the milestone 2 plan's decision 5.1) draws a reduced scene of 64 instances through the GPU scene, the cull and the G-buffer. A reference rasterised on the host from the mode's dump is compared at pixel centres, by that decision's margin. The client runs on Metal once `metal-layer` has merged. Before that the same frame is a device test of `lactose-renderer` on Metal, with no window | The M1 on Metal and on MoltenVK. The discrete GPU's half is not read in milestone 3 and is carried to milestone 5 (D197) | Result file `triangle`, re-run on the milestone 3 frame under its own name, `scene-frame` | `lighting`, as a device test on Metal and under the M1's two Vulkan drivers; `client-stream`, in the client on Metal and under MoltenVK; `measure-m3` |
| 2 | At most 2 ms GPU on RTX 3060-class at 1440p, on Vulkan | The GPU-driven path's time on `field-500k` (decisions 5.1 and 5.2): the median of sixty frames at each of three stations, submitted one at a time after ten seconds of back-to-back frames, each station at or under 2 ms, on `lactose-rhi-vulkan`. The figure is the raw reading of decision 5.17. It is read on the stand-in and labelled with the part and its power limit; the class's own figure is carried (decision 5.3, question 1). **Not read in milestone 3, and carried to milestone 5** (D197): no PC with a GPU is at hand to run the frame, and no verdict of the exit calls this criterion met | The discrete GPU, on mains power, its power and thermal state sampled through the run | `scene-500k` | `measure-m3`, which builds the measurement; the laptop's session at milestone 5 |
| 3 | At most 4 ms GPU on M1-class at 1440p, on Metal | The same scene, stations and reading on `lactose-rhi-metal`, each station at or under 4 ms. The file is labelled as an M1's with an 8-core GPU and 16 GiB, and the 7-core part is carried with the class's figure (decision 5.3). The same frame on both Vulkan drivers on the M1 is recorded beside it and meets no criterion (decision 5.4) | The M1, in a quiet window, its thermal state read before and after | `scene-500k` | `measure-m3` |
| 4 | Regions persist across unload and reload | A recorded session under SOUR in which a region that holds every kind of overlay record an unload writes, six of section 15.2's seven, is unloaded and reloaded through the store. Its persistent columns after the reload equal those before the unload, and the world hash at the session's last tick equals a control's in which the region stayed loaded and nothing in it was stepped meanwhile (decision 5.9). A save taken while the region is unloaded loads to the same columns | CI: under SOUR on Linux on a pull request, and in the full matrix nightly, which compares the hashes on three platforms | `lactose-app`'s `integration` binary; the nightly's run id | `persist-stream`, `stream-impl` |
| 5(a) | Skinned characters on terrain: the simulation | A recorded session in which 256 characters walk a cooked terrain's collision for 600 ticks. The hash is equal on three platforms. Each character's root stays within the collision's tolerance of the terrain's surface, asserted against the cooked heights | CI: the assertions on three platforms on a pull request, and the hash compared on the three nightly | `lactose-app`'s `integration` binary | `collision-impl`, `terrain-impl`, `characters-sim` |
| 5(b) | Skinned characters on terrain: the picture | The fixed-frame mode draws the same characters on the terrain. The skinning pre-pass's output, read back, equals the host's pose of each character's vertices within a stated bound, and `scene-frame`'s comparison holds over the characters and the terrain | The M1 on Metal. The discrete GPU's half is not read in milestone 3 and is carried to milestone 5 (D197) | `scene-frame`; `cargo xtask gpu --client` | `skin`, `pose`, `characters-picture` |
| 6 | Memory budgets per region, GPU and streaming, including the baseline-resident cost of overlay diffing (section 22.1) | A planner's decision that fixes each budget as a number, from result file `memory-m3` and against the floor the owner names (decision 5.14, question 3). Each budget is enforced by a refusal that a test provokes | The M1; a PC's two floors by accounting (D194) | `memory-m3` and `region-cycle`; D194 | `measure-m3`, `budgets`, `budgets-impl` |

Section 22 also names what milestone 3 delivers. Each has a proof, though no criterion counts it.

| Delivered | The proof it owes | Closed by |
|---|---|---|
| The GPU scene with cell plus offset | An instance placed 2^20 cells from the origin and one at the origin draw the same pixels under a camera in the same cell as each, on a device and against the host's reference; and an instance and the camera in neighbouring cells past `2^25`, 0.3 m apart, draw as the reference does, which a shader that subtracts absolute positions fails and the same-cell case, under fast math, does not | `scene-impl` |
| Cluster submission and culling | Criteria 1(a) and 1(b) | `cull` |
| Deferred tile-local lighting | On Metal the G-buffer's attachments are memoryless and the G-buffer and lighting are one render pass, which Metal API validation refuses if a memoryless attachment is stored or loaded. On Vulkan they are transient attachments read by the local read. The lit image of 16 lights over a reduced scene is compared with a reference shaded on the host at pixel centres. Under MoltenVK the local read restarts the Metal pass (D154), so tile memory is shown on Metal alone | `lighting` |
| Streaming regions with `persist`'s overlay against the cooked baseline | Criterion 4 | `stream-impl` |
| `terrain` | Criterion 5, and its clipmap's passes reaching the graph through `RenderFeature` with no edge the tiers file does not already allow | `terrain-impl` |
| Pose evaluation | Criterion 5(b) | `pose` |
| `rhi-metal` | The conformance suite's contract and output cases pass on the M1 under Metal API validation and Metal shader validation. Its hazard readbacks run again under API validation alone, since shader validation hides a dropped fence and puts command buffers in series (decision 5.18). Criterion 3 | `metal-core`, `metal-suite` |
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
| 97 | Artist-defined surfaces behind fixed pipelines | `lighting-design`, `surface-dispatch`, a planner's decision | `SurfaceSample`'s layout frozen by the facade. The spike's file: no function table from the pinned Slang on either backend, and what the cooked switch costs the frame at 1, 16 and 128 surfaces and the pipelines' creation at 1, 16, 64 and 128, on Metal and on MoltenVK. The proposal declined as written (D193): on the M1 on Metal sixteen surfaces cost a frame that draws only the standard one 0.18 to 0.34 ms, over the 0.10 ms fixed before the run. Nothing is carried: the sort's effect at 64 is owed by a proposal that reopens it |
| 119 | Whole-component records against a field-level diff | `measure-m3`, then `budgets` | `region-cycle` records both sizes on the streaming scene. The decision says whether the diff gains a per-component rule |
| 127 | Client IO pool size | Re-gated to 5 | Read twice on the M1's four and four with no result: some arms' steps beside a read did not repeat within 0.25 ms. Half the cores stays; read again on milestone 5's heavier regions, with passes made to repeat first (decision 5.19) |
| 128 | Windows pack reads | Re-gated to 4 | A handle per pool thread against overlapped reads, on a Windows machine, with row 140's figure (decision 5.19) |
| 129 | Utility QoS and IO on Apple | `io-measure` | Done: beside a competing read the pool's threads drew every region as soon with their class as with none, which reads of 5 ms each would not have changed, and utility stays for want of a reason to change it. `setiopolicy_np` is no alternative, since it takes the class away |
| 132 | The store's frame-entry rule | `stream-impl` | The rule re-checked where `asset` drives the tables. `PinnedTable::pin` replaces `Cooked::pin` |
| 136 | SILO's load call against section 5.1's 0.5 ms slice | `residency-design`, `residency-impl` | Whether the store slices the baseline's decode and the version hash. The baseline, a mesh pool and a texture measured against the slice |
| 137 | Kinds a binary has no loader for | `residency-design` | Publication from the pack's index alone, an `asset-api` amendment (decision 5.11). Criterion 4 runs in a binary that links no renderer, so it is on that criterion's chain |
| 138 | SILO bounds no loads in flight | `residency-impl`, then `budgets` | A bound in bytes on loads in flight, `LoadPriority` binding, and the peak of `AllocTag::Io` and `AllocTag::Asset` in `memory-m3` |
| 139 | Mounted packs are never unmounted | `residency-impl`; its second half re-gated to 5 | Unloading a version and retiring a pack with residency. The dev session's descriptor count waits for the watch loop (decision 5.19) |
| 140 | Mount cost (D136) | Re-gated to 4 | The mount's cost on Linux and Windows, with the server, the first program there to mount a pack beside a world that steps (decision 5.19) |
| 141 | Lookups wait behind long steps | `residency-design` | Lookups off the lock, or long steps split. No lane calls a lookup from a frame-critical worker before this merges |
| 143 | The cooked pack set of a fresh process | Re-gated to 5 | The watch leaves the store naming what a fresh process would, with no shadowed version named in between (decision 5.19) |
| 144 | A region's current baseline | `stream-design`, `persist-stream`, `cook-region`, `stream-impl` | The cooked region layout: a region's baseline hash, seed and atlas cell. `app::load` runs migrate, rebase and bundle against it |
| 145 | The lookup path's linearisation point | `stream-impl`, `measure-m3` | The lock's contention on the streaming scene, recorded in `region-cycle` |
| 147 | A prediction world holds at most 64 fixed colliders | `collision-design`, `collision-impl`, `cook-collision`, then `budgets` | How cooked static scenery reaches a prediction world's solver outside the per-tick snapshot, and what replaces the bound (decision 5.12): for cooked scenery, the budget in cooked bytes and the cook's density rule (D174). `collision-impl` reads a slot over a mesh at the rule's limit, `cook-collision` holds the rule, and `budgets` sets the figures. Sections 9.4 and 10 change at `collision-design`'s merge |
| 159 | Binds across a save | `persist-stream` for the half gated 3 | The binds of a save whose sections are not all in memory travel beside the index. The corrupt-save half stays milestone 4's |
| 165 | glamx's symmetric eigen decomposition | `collision-design`, `collision-impl` | The route to `acos` and `cos` closed by a patch under section 8.2, or the feature refused, before a world binds a mesh: D174 adds no `ShapeKind::Mesh`, and a region's collision is bound with no row |
| 201 | Device-lost recovery | `recovery` | The recovery test on null and on the M1: at the renderer, where the scene's frame is read back before the loss and after the rebuild, and at `lactose-app-client`'s wiring, against a run that lost nothing. The watchdog's figure re-checked on Metal. The recovered client's frame with a scene on a device is `client-stream`'s, which gives the client a scene there. `recovery` built and tested it (D183): on `lactose-rhi-null`, and on the M1 on native Metal from the watchdog's loss, the renderer's frame read back after the rebuild equal byte for byte to the frame before the loss, and the client's frames from the second after the recovery equal to those of a run that lost nothing; the figure is re-checked at every Metal gate, about 5.05 s on the M1. A `VkDevice` lost by the watchdog stays owed |
| 202 | The device tests of milestone 2 are Vulkan's alone | `metal-core`, `metal-suite` | `lactose-rhi-metal` in `[test_support]` with the first, and the graph's and the renderer's device tests run on it with the second |
| 237 | A present that fails other than by `VK_ERROR_OUT_OF_DATE_KHR` | `swapchain` (milestone 2), `recovery` | Vulkan's backend takes the failure as `Presented::Stale`: shown by injection on branch `swapchain`, and cited. `recovery` injects the client's half, a `Stale` and an error from a swapchain wrapped in the test, on Vulkan and on Metal, and a loss at a present on Metal's layer, which fails a present in no other way. `recovery` injected the client's half on `VulkanDevice::headless` and `MetalDevice::headless`, and a loss at a present on Metal's layer, which stops the run, and the run recovers (D183) |
| 248 | Where macOS starts a frame-critical worker's paced job | Milestone 2's measurement, then the pass | This plan fixes no CPU frame budget on the M1 (decision 5.20). A placement proposal, if the rounds call for one, is owed before `measure-m3` reads a CPU figure as more than steering |
| 254 | The client's fault probe on x86 and on lavapipe | `metal-layer`, the laptop's session | `metal-layer` is the first change after milestone 2's exit that edits the client's present path. It checked the probe in, `tools/xtask/fault-probe.py`, and ran it on the M1 on native Metal, under MoltenVK and under KosmicKrisp; the runs on x86 and on lavapipe stay owed |
| 257 | `lactose-rhi-vulkan`'s device test `a_drop_while_unwinding` | `metal-suite` or `scene-impl`, whichever first edits `tests/device.rs` | The brief of that lane names it |
| 258 | `lactose-asset`'s test `locking::no_queued_read_runs_after_the_drop` | Done | |
| 261 | A FIFO's end of file on macOS | Done | |
| 262 | `lactose-app-client`'s `PipelineCache` trusts the directory | Lane `cache-file`, milestone 2's | Merges after the hash (D167). It is not counted in section 3 |
| 263 | `lactose-rhi-metal`'s private copy of the pipeline cache | Done | |

Rows gated at milestone 2 with a half that waits for `rhi-metal` or for the GPU scene. Each stays
milestone 2's to close or re-gate; this plan names where the waiting half lands.

| Row | Opening words | Lands in | The waiting half |
|---|---|---|---|
| 18 | Native Metal | The freeze decision, then `metal-core` | What `rhi-metal` may still amend (decision 5.16). The decision is D196, written at this milestone's exit; `metal-core` did not wait for it |
| 183 | The viewport bounds an Apple GPU honours | `metal-core` | `viewport_bounds` reported by `rhi-metal`, probed in x and in y |
| 184 | Metal's event order | `metal-suite` | The order re-checked with `rhi-metal`'s own encoders |
| 188 | The hosted macOS runners' Metal device | `metal-suite` | Whether CI runs `rhi-metal`'s device tests (decision 5.20) |
| 218 | The waits across queues | `metal-suite` | The waits priced on Metal. The price moves no pass of milestone 3: the cull shares buffers with the frame's graphics passes and runs in the graphics role whatever the waits cost (D160, decision 5.20) |
| 219 | The persistent instance buffer is in device-only memory | `metal-suite` | A private buffer with `gpuAddress`, made resident on both encoders |
| 220 | `Renderer::prepare` resolves a frame's rows on one worker | `scene-design` | Static cooked instances never pass through `prepare` (decision 5.7) |
| 223 | `rhi-metal` sets a stage's push bytes | `metal-suite` | The first device run of the triangle pass under Metal shader validation |
| 225 | With the GPU made to lag, a dropped scatter-to-vertex barrier | `metal-suite` | The same drop on Metal, where the residency call is the hazard's only guard and its removal is shown under Metal shader validation |
| 226 | A fragment stage that reads nothing of the push block | `metal-suite` | Native Metal's pipeline made from a fragment stage with a block of 0 bytes beside the vertex stage's 32 |
| 247 | GPU timestamps on the M1's drivers | `metal-suite`, `measure-m3` | `rhi-metal`'s own reading of GPU time, and the laptop's driver under the two timestamp tests in both layouts (decision 5.17) |

## 3. The lanes

No lane starts before the measurement commit's hash is recorded (D165). Revision 3.5 and the two
decision entries are documents, so the coordinator may apply them during the hold, once the owner
has approved this plan. `lactose-rhi-metal` and `lactose-terrain` are already in
`crate-tiers.toml`, in the backend tier, the first in `[server_denylist]` and the second with its
edge to `lactose-renderer` under `[exceptions]`. Each joins a group of `[check_groups]` in
`tools/xtask/ci-policy.toml` in its first lane (D153). Six facades are written before their
bodies: `renderer`'s twice, `asset-api`'s, one over `sim`, `persist`, `app` and `bundle`,
`physics-api`'s and `terrain`'s. `rhi-metal` gets none: `crates/rhi-api/README.md` is its contract,
and the few public items of its own are listed in `metal-core`'s brief and read as an interface at
its first review (decision 5.16). Each row below is the size of a brief. The Needs column is what
a brief is written from: it names every lane whose merge a proof of the row requires.

**Queue R, native Metal.** It needs nothing of the other queues, and criterion 3 waits for it.

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `metal-core` | `lactose-rhi-metal` without a window, against `rhi-api` as merged: the required set as the facade's table names it for Metal, the reported set, queues by role, buffers with `gpuAddress`, images, samplers made with `supportArgumentBuffers`, the heap as a tier 2 argument buffer, pipelines from the cook's metallib, an encoder per thread, each pass's `PassReach` turned into `useResource` calls, the fence around every use of a placed transient (D158), memoryless requests, the local read as framebuffer fetch, timelines over `MTLSharedEvent`, indirect draws and dispatch, copies, a loss as a value. The binding is `objc2-metal` at the version `Cargo.lock` already holds (decision 5.16). `SAFETY.md` names D158's two residuals and D167's one. The crate joins `[test_support]`, and the Metal step of `cargo xtask gpu` runs its device tests (decision 5.18). The brief lists the crate's own public items: the constructor, the GPU-time reading and what `metal-layer` will add for a surface. With `reviewer-gpu` and `reviewer-concurrency`; a third fix round is expected | The hash recorded | The suite's contract cases on the M1 under Metal API validation and Metal shader validation. `SAFETY.md`. Rows 183 and 202's first half | 11 |
| `metal-suite` | The suite's output cases on Metal. One new output case, which `rhi-vulkan` passes in the same change: indirect arguments and an index buffer, both written by a compute pass whose submit is made to lag, read by an indexed indirect draw. The spike drew from arguments the host wrote (its item 5); arguments and indices a compute pass writes were not tried. The existing case `dispatch_indirect_reads_its_counts` is run on Metal: the spike's "Not shown" lists an indirect dispatch. The GPU-time reading of decision 5.17 over a frame's command buffers. The graph's and the renderer's device tests on Metal. With `reviewer-gpu`; a third fix round is expected | `metal-core` | The output cases under both validators, and the hazard readbacks again under Metal API validation alone (decision 5.18). The proof says which pass each guard's removal fails in. Under shader validation: a missing residency call on a heap slot or on a buffer reached by address, which no readback shows (row 18). Under API validation alone, by a readback: a dropped fence, a heap slot rewritten while a pending frame reads it, a lagging writer's output read early. In either pass, by a readback: a sampler made without `supportArgumentBuffers`. The reading's two tests (decision 5.17). The graph's and the renderer's device tests pass on Metal. Rows 184, 202's second half, 218, 219, 223, 225, 226, and 247's Metal half. The measurement D160 leaves to this lane; the block per group of transients that share bytes is decision 5.22's, and no lane of this milestone builds it | 10 |
| `metal-layer` | The swapchain over `CAMetalLayer`: the drawable cap, a nil `nextDrawable`, a resize, an occluded window, present on the present thread alone (section 5.1, D153, D159). `lactose-app-client` wires Metal on macOS and still runs on a Vulkan driver when a run asks for one. `lactose-platform`'s window cases and the swapchain's window cases run on Metal. The client's fault probe (row 254). With `reviewer-gpu` and `reviewer-concurrency` | `metal-suite` | Criterion 1 of milestone 2, the triangle, on Metal under both validators. The window cases, as subprocesses. A present that blocks stalls neither the event pump nor a worker, by the test that shows it on Vulkan | 9 |
| `metal-archive` | The pipeline cache on Metal: a binary archive in a private copy whose directory the backend names itself, in the user's temporary directory, created new and readable by the user alone (D167). No archive is opened or serialised while shader validation is on. The identity the spike names is compared before the facade's length and checksum. Small, with `reviewer-gpu` | `metal-suite` | Row 263: `SAFETY.md`, the owner-and-mode test, the copy's removal. A damaged archive, a foreign identity and a truncated file each leave the pipelines built from the metallib. A second process that reloads a good archive with fail-on-miss finds every pipeline (the spike's item 7) | 6 |
| `metal-loss` | A Metal device whose last drop leaks lets its window go first (D195 and its addendum): at both places `Shared::let_go` forgets its count, the layer leaves its view and the window's count is released, on the main thread, the surface's count of the layer stays leaked with the device, and nothing waits. Everything a command buffer may reach stays leaked. `crates/rhi-api/README.md` gains the sentence that no drop after a loss keeps the window, a change to what a backend must do that D195 records, shown on native Metal and not for `lactose-rhi-vulkan`. `lactose-rhi-vulkan`'s `a_drop_while_unwinding_with_a_submit_pending_keeps_the_messengers_sink` takes its own panic alone, in a commit of its own. A `VkDevice` lost under MoltenVK and `wait_timeline` after a loss there are not this lane's. Small, with `reviewer-gpu`; a shape that holds a lock across `nextDrawable` or `detach`, or needs `unsafe` beyond the driver's calls, adds `reviewer-concurrency` and a seventh run, and a leaf lock held across neither does not | `recovery`, `metal-layer` | The verification row "A lost Metal device whose drop leaks keeps its surface": `lactose-platform`'s window case with a graphics submit left unended behind the failed one, which at the lane's base fails on the window's count, on the view's layers and on a pump that does not return; the same case run past the watchdog's end of the unended buffer, with evidence that it ended, and through a resize, to a pump that returns by itself; a test of the place that leaks while a panic unwinds. The M1's gate, the Metal step and both Vulkan drivers | 6 |

**Queue G, the GPU scene.** Criteria 1 to 3 wait for it.

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `scene-design` | Architect: `lactose-renderer`'s surface for the GPU scene. The cooked mesh, material and texture kinds and the crate that declares them. The global vertex pool, the cluster and level-of-detail tables, and their allocation with a region's arrival and departure. The level-of-detail rule, by projected size, and the cull's arithmetic with the bound on its error that the reference cull takes as its margin (decision 5.5). The instance record of the GPU scene, which may change `InstanceRecord` with the scatter's rule and both shaders in one change (D161); the cull reads at most one 64-byte line of it for each instance (decision 5.7). Static cooked instances as a region's block, and the entry a test or the stream places a block through (decision 5.7). How one indexed draw's vertex stage finds its instance, with `fullDrawIndexUint32` in the required set or a bound on the entries a pipeline holds (decision 5.7). The cull's outputs: each pipeline's compacted index buffer, its capacity and its overflow rule (decision 5.6), the indirect arguments, and whether they are one set or one for each frame in flight (decision 5.7). The skinning pre-pass's inputs and output. The heap's use by materials, and the protocol between a plan's transients and the heap that `crates/render-graph/README.md` leaves to milestone 3. What the renderer reports of its memory, by pool. The entry a recovery rebuilds through. With `reviewer-gpu`, whose review runs the sketch again with the facade's record at the plan's weight (decision 5.1) | The hash recorded | Every signature final, every body `todo!()`. The decision entry. Each record's layout stated once for the host and for Slang, as the README's "Records" table does | 7 |
| `scene-gen` | `lactose-scene-gen` in `tools/scene-gen`, a leaf library in `[test_support]`, and `cargo xtask scene <name> <dir>`, which runs its binary (decision 5.15, D178): authored sources written from a seed, byte for byte the same on every host. The generator of `field-500k` and its reduced forms, with the scene's weight as named parameters: the seed, the instance count and spacing, each level's triangle count and switch threshold, the distance cull's range and each station's pose (decision 5.1). The mesh sources, which the command writes. The scene as values: its placements, in the order a block holds them, and its stations. The builder a test places a scene with: its meshes are the generated sources cooked through an entry this lane adds to `tools/cook`, which cooks sources held in memory by the code `cook` runs, and its static block is made of the placements it is handed, a value that passes `StaticBlock::validate`. The block's bytes are `StaticBlock::encode` of that value, and `encode` is `cook-region`'s. Each cook lane after it adds its own source to the crate as a module: `cook-region` the scene source and its regions, `pose` the characters, `terrain-impl` the heights | `scene-design`, `cook-mesh` | Each source's bytes hash to a digest checked in, on each CI host. Each parameter moves the source it names and no other. The generated mesh sources cook, from the directory the command wrote and in memory, to the same names, IDs and versions. A block the builder makes passes `StaticBlock::validate`. The cook of a later source is proven by the lane that cooks it | 7 |
| `cook-mesh` | `tools/cook`: meshes from glTF into pool-ready vertex streams, clusters and authored levels of detail, with skin weights; materials; uncompressed textures (decision 5.8). The rule by which one source cooks to several kinds, which this lane owns: each `.gltf` cooks to what it holds, by `tools/cook/README.md`'s "Several kinds from one source" (D176): a source with no mesh to its sim skeleton alone, as at milestone 1, and one with a mesh to its mesh, materials and textures and, where a node carries the skeleton's mark, its skeleton; `pose`, `collision-impl` and `terrain-impl` each add a kind under the rule and do not change it. The asset's dependencies and the cycle check the cook's README leaves to the first kind that has any | `scene-design` | Golden bytes for each kind. Each refusal on a mutated source. One source gives its sim skeleton and its mesh, each with the bytes it has alone. A mesh pool and a texture measured against the 0.5 ms slice (row 136's two) | 7 |
| `scene-impl` | The bodies: pools, tables, the GPU scene's buffers, the slot table's region blocks and the entry that places one, the heap's material slots, the memory report. The amendment of `rhi-api` that verification row 278 asks for: `fullDrawIndexUint32` in the required set, its probe and refusal in `lactose-rhi-vulkan`, and the suite's case over `2^24`. With `reviewer-gpu` | `scene-design` | The cell-plus-offset proof of section 1, with the camera and an instance in neighbouring cells past `2^25` (D172's addendum). A region's block arrives and leaves with every pool back at its count. Each rule of the facade fails a test when removed. A hazard is proven by the evidence its class has, as the rules below give it, never by a clean validation run (D160) | 8 |
| `cull` | The cull's compute pass per view from the latched view, stage one: frustum, distance and level of detail per instance. The binning by pipeline, the compaction, the indirect arguments, one indexed indirect draw for each pipeline, in the geometry pass of D177, which this lane writes without the lighting: `Renderer::with_g_buffer`, the pass, the G-buffer's sixteen pipelines from two cooked stages with the surface switch they call, the host functions those stages transcribe and the latch's `MotionView`. The lane's first commit is the suite's case for that pass, from `reviewer-gpu`'s probe: six colour attachments in the G-buffer's formats, five read through the local read, each input compared exactly, passed by null and by both device backends in that change; and with it `rhi-vulkan` reports `colour_attachments` as the least of the four limits a pass's colour outputs and its inputs are held to. The reference cull on the host. `field-500k`'s static instances are placed through `scene-impl`'s block entry by the builder of `lactose-scene-gen`, which the renderer names as a dev-dependency and its integration tests alone can call; the builder's meshes are the generated sources cooked by the cook's code (D178); their cooked form through the store is `stream-impl`'s and `measure-m3`'s (decision 5.1). The stations' fitting: the poses and the distance cull's range that give decision 5.1's triangle count under the facade's level-of-detail rule, checked in as the generator's defaults. With them this lane turns on `lactose-scene-gen`'s test `station::each_station_counts_by_the_cull`, which is ignored until `ViewData::cull` has its body: it runs on `field-500k` and holds each station to the count the fitting gives (D178). The thirteen barrier mutations of D172's sixteen hazards, which extend decision 5.5's seven, added to `tools/xtask/barrier-mutations.py`. With `reviewer-gpu`; a third fix round is expected | `scene-impl`, `cook-mesh`, `scene-gen`, `lighting-design` | Criteria 1(a) and 1(b), with their logic mutations. Each barrier mutation's verdict under KosmicKrisp on the M1, and the script ready for the laptop's session. The overflow rule of decision 5.6, by its canary test, on null and on a device. The suite's new case on null, on Metal and under both Vulkan drivers on the M1, and `colour_attachments` over limits that differ, by a test of the function that reads them. Each rule of a stage this lane writes that a target's readback shows, on a device, in the frame without the lighting (`crates/renderer/README.md`, "The G-buffer's proof"): each of the five targets against `GBufferTexel::pack`, the normal target of the leaning quads on the front face, mirrored and on the back face, the motion target, and the alpha test's discard. The curve of decision 5.1: the frame's time at four weights, on Metal if `metal-suite` has merged, and never read against the band under a Vulkan driver on the M1 | 10 |
| `lighting-design` | Architect: the G-buffer's layout and `SurfaceSample` (row 97), position rebuilt from a colour target since Metal's fetch reads colour attachments, motion vectors as a target (section 12.5), the light records and their binning in camera-cell-relative space after the latch, the lighting pass over the local read, the uber-shader's material evaluation as a cooked switch of one surface, and `FeatureView` with the G-buffer for a `RenderFeature` provider. The lit target's format and the G-buffer's bytes for each pixel, stated: they bound tile memory on Apple and set the round trip through memory on a discrete GPU. With `reviewer-gpu` | `scene-design` merged | As `scene-design`. `SurfaceSample`'s layout frozen | 7 |
| `lighting` | The bodies `cull` leaves (D177): the lights' hand-over and their records, the binning, and the local read and the lighting's one draw inside the geometry pass, with which the graph gives the G-buffer memoryless attachments on Metal and transient ones on Vulkan. The other 32 of the 48 graphics pipelines, so that all are created at load (section 12.5). The lit image's reference on the host. With `reviewer-gpu` | `lighting-design`, `cull`, `metal-suite` | The tile-local proof of section 1, on Metal, in a frame whose plan reports the five targets and the depth memoryless: no pass reads a target back there, since a readback is a kept use that stores it. Criterion 1(a)'s count in the lit frame. Criterion 1(c) as a device test on Metal and under the M1's two Vulkan drivers: the reduced scene of 64 instances, its materials emissive alone, exact against the host's reference. The client's run is `client-stream`'s. The count of pipelines created, and the time to create them on each driver, cold and warm, with the cache's hits and misses, in `scene-500k`'s header. The whole frame's curve on Metal, read against decision 5.1's band | 8 |
| `skin` | The skinning compute pre-pass, the palette's upload beside the ring, skinned clusters through the same compaction, bounds inflated by the skeleton's reach. With `reviewer-gpu` | `cull`, `cook-mesh`, `pose` | The pre-pass's output equals the host's skinning of the same palettes, by readback, on the generated character. A character posed at its reach is not culled while any vertex is in view. A posed character whose instance and camera are still writes a motion of zero, by the motion target's readback (D177) | 8 |
| `recovery` | Device-lost recovery: who makes the device again, which is the closure `lactose-app-client` made it with, called again, with no trait (D158, D183). `lactose-app` gains `show_again`, which shows a kept world through a new render side, and `Shown::stop` takes the world's extract outputs out: an interface amendment (D183). Assets uploaded again, the GPU scene rebuilt from region data, a full extract. A present's failure injected (row 237). With `reviewer-gpu` | `cull`, `stream-impl`, `metal-suite`, `metal-layer` | Rows 201 and 237: the recovery on null and on Metal, at the renderer with the scene's frame read back and at the client's wiring against a run that lost nothing; the present's failure at the client on Vulkan and on Metal, and by a loss on Metal's layer | 8 |
| `surface-dispatch` | Spike, with a result file. The pinned Slang builds no function table for either backend: a dynamic interface call comes out as a `switch` in the MSL and in the SPIR-V, so nothing competes with the cooked switch (decision 5.21). The lane reads the switch alone, on Metal and on MoltenVK: `scene-500k`'s frame with every pixel on the standard surface at 1, 16 and 128 surfaces, and its pipelines' creation time at 1, 16, 64 and 128, with the switch's functions new to Metal and again from the cache. No other surface is drawn and no sort is measured. Then a planner's decision adopts or declines `docs/proposals/artist-surfaces.md`: it declined it as written (D193), and the proposal's divergence row is not carried | `lighting`, `metal-suite` | The file, and the decision's entry and amendments | 7 and 3 |

**Queue S, streaming and persistence.** Criterion 4 waits for it.

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `residency-design` | Architect: `lactose-asset-api`'s amendment. Residency, unloading, releasing a region's set, cancelling a request, a budget in bytes and `LoadPriority` binding, with the IO budget type, which D173 puts in `lactose-asset-api` (rows 68, 138). Publication of a kind the binary has no loader for (decision 5.11, row 137). Lookups off the lock or long steps split (row 141). Whether the store slices the baseline's decode and the version hash (row 136). Retiring a pack (row 139) | The hash recorded | The amended traits and their conformance cases, bodies `todo!()`. The decision entry | 6 |
| `residency-impl` | `lactose-asset`, and `lactose-asset-api`'s reference store and `VersionCheck`, against it; `lactose-io` is unchanged (D173). With `reviewer-concurrency`, for the store's lock | `residency-design` | The conformance cases. A budget refused, a load cancelled, a version unloaded while a handle is held, each by a test. The baseline's load against the slice. Rows 68, 136, 138, 139's first half, 141 | 8 |
| `stream-design` | Architect, one change over `lactose-sim`, `lactose-persist`, `lactose-app` and `lactose-bundle`. The cooked region layout (row 144). A region's asset set beyond its baseline's and the spawnable set the baseline declares (row 66). The streaming ring driven by the store: per-anchor priority, a streaming budget, and the frame-level request of row 84. Unloading as the save's code path (section 15.2), the reload against a baseline the store streams, and the binds beside the index (row 159). `Cooked` replaced by the store's traits, with each signature that changes listed (`crates/app/README.md`). How a client's region arrival reaches the renderer's region block | `residency-design` merged, `scene-design` merged | As above, for four crates. The format changes named, each with its version rule | 6 |
| `cook-region` | `tools/cook`: a scene source into regions. Baselines, the region layout, each region's static instance block and asset set. The step from a scene source to its regions is this lane's, stated in `tools/cook/README.md` (D181): a placement is in the region of its cell, `floor(x / side)` and `floor(z / side)` in 64-bit floats, among the regions the source declares, each named by its GUID's hash; a later lane adds what a region cooks to as a part, a module under the step and an entry of its list of parts, whose asset joins the region's set, as `cook-collision` adds a region's collision (D174). The `lactose-bundle` format change. The scene source's format is this lane's, stated in `tools/cook/README.md`: it carries each placement so that the cook holds the bits the generator held, in the generator's order (D178). `cargo xtask scene` gains the scene source of `field-500k` and of the streaming scene, each written by a module of `lactose-scene-gen` | `stream-design`, `cook-mesh`, `scene-gen` | Golden bytes. A region whose set omits a resident's asset is refused at the cook. The generated scene sources cook. Each region's cooked block equals byte for byte the block `lactose-scene-gen`'s builder makes of that region's placements (`crates/renderer/README.md`, "Cooked kinds"). The streaming scene has one migrant whose asset its destination's sets omit, and every other mover's asset is in each region's sets (D181) | 7 |
| `persist-stream` | `lactose-persist`: the overlay against a streamed baseline, a section's asset table, residents' assets, the binds beside the index, and a region's load through migrate, rebase and bundle against its current baseline, `Loader::stage` then `Loader::bundle` (D175) | `stream-design`, `residency-impl` | Section 15.5's test, "unload and reload a region; persistent columns match", for each record kind. Golden bytes for the container's change. Rows 66, 144 and 159's half | 7 |
| `stream-impl` | `lactose-sim` and `lactose-app`: the ring over the store, in the headless binary and in the client's local world, where a region's arrival and departure reach the GPU scene. With `reviewer-concurrency` | `persist-stream`, `cook-region`, `residency-impl`, `scene-impl` | Criterion 4. Rows 132 and 145. A region never enters `Simulated` before its set is published (section 14), by a test that delays one asset. A cooked region's block of `field-500k`, arriving through the store, equals byte for byte the block `lactose-scene-gen`'s builder makes of that region's placements for the same seed | 8 |
| `io-measure` | The two IO rows the M1 can read, as one measurement under the streaming scene. Small | `stream-impl` | Rows 127 and 129, each with a ruling or a re-gate | 5 |

**Queue W, the world.** Criterion 5 waits for it.

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `collision-design` | Architect: `lactose-physics-api`'s `ShapeKind::Mesh` and the `CollisionMesh` kind, as its README sketches them. How a region's cooked static collision reaches each world's solver outside the per-tick snapshot, and what replaces the bound of 64 (decision 5.12, row 147). The route to `acos` (row 165). The one immutable asset the boom reads (section 13). With `reviewer-concurrency`, for an asset three readers share | The hash recorded | The amended facade and its conformance cases. The decision entry. The amendment text for sections 9.4 and 10 | 7 |
| `collision-impl` | `lactose-physics-rapier`, `lactose-predict` and the cook's collision kind: its encoding and a source's export. A region's assembly is `cook-collision`'s (D174). A third fix round is expected, since the proof is a hash on three platforms | `collision-design`, `stream-design`, `cook-mesh`, `scene-gen` | The conformance cases. A recorded session over a cooked mesh hashes equal on three platforms, in every SOUR mode. A rollback over a region's collision restores no mesh, only its reference. Row 147's reading: a slot's take and a step with fifty balls of radius 0.5 m at rest on a flat sheet at 0.5 m, which is at the density rule's limit (decision 5.12), beside the same balls on a primitive. Rows 147 and 165 | 9 |
| `cook-collision` | `tools/cook`: a region's collision. The assembly of a region's one mesh, as a module under `cook-region`'s step, from the parts cook modules register, with its entry in the region's set (D174). The scenery's part, from `collision-impl`'s export: the static placements of the meshes the scene source's `collision` key lists (D174's addendum). The cook's density rule and its count, checked on the assembled mesh (decision 5.12). `cargo xtask scene` gains a floor and a wall in two regions. Small | `cook-region`, `collision-impl`, `scene-gen` | The generated regions cook, each to one mesh under its name, with golden bytes. A region over the density rule is refused at the cook, by a mesh of equal triangles. A ball of radius 0.5 m on a mesh at the rule's limit holds no more manifolds than the rule's figure, counted in the solver | 5 |
| `terrain-design` | Architect: `lactose-terrain`. Cooked height tiles, the clipmap's passes as a `RenderFeature` provider, the collision it exports as a part of a region's `CollisionMesh` (D174), at a spacing the cook's density rule admits (decision 5.12). With `reviewer-gpu` | `lighting-design`, `collision-design` | The facade. The clipmap's centre converts through the render-space type (section 12.4) | 7 |
| `terrain-impl` | The bodies and the cook's terrain processor, which registers the terrain's export as a part of its region's collision (D174). `cargo xtask scene` gains the terrain's heights. With `reviewer-gpu` | `terrain-design`, `lighting`, `collision-impl`, `cook-collision`, `scene-gen` | The terrain drawn equals a reference from the cooked heights at pixel centres. The collision's heights equal the drawn heights at the clipmap's finest level. The generated heights cook | 8 |
| `pose` | `lactose-presentation`'s pose evaluation: the render skeleton and clip kinds, their cook from glTF, and the palette handed to the renderer's skinning input, which is `scene-design`'s. No architect designs the two kinds, so the brief names each kind's cooked format as a contract its golden bytes hold, and the first review reads them as an interface. `cargo xtask scene` gains the characters: one skinned mesh, its skeleton and its clips | `scene-design`, `cook-mesh`, `scene-gen` | Golden bytes for both kinds, with a format version each. A pose equals a reference evaluated in the test from the clip's keys. The pose's cost for 256 characters as steering. Nothing of it is read by the simulation (section 17). The generated characters cook | 7 |
| `anim-bytes` | The simulation's side of the characters as bytes. `tools/cook` gains public encoders for `lactose-anim`'s clip and state machine kinds beside the skeleton's, each held to anim's golden bytes (D147). The walker's sim clips, one for each render clip and of its length in ticks, and the state machine over them are values built in code (decision 5.13), encoded, and given as cooked assets that no source holds. No processor reads a clip or a machine from a source. Added by the owner on 21 December 2026 | `pose` | Each encoder writes anim's golden bytes, and what it writes loads through its loader with its dependencies. The walker's machine, clips and sim skeleton pin as one table in which each state's clip is the skeleton's, by ID and bone count. No existing asset's bytes, version or ID moves, and no digest | 3 |
| `boom` | Boom collision in the presentation schedule, and its recheck at the late latch for the sample the latch uses (architecture section 5.3; D174's addendum of 22 December 2026), against the static collision asset. Small | `collision-impl`, `cook-collision` | The boom shortens against a cooked wall, in the schedule and at the latch for the latch's own sample, and never reads a world that is stepping | 5 |
| `characters-sim` | The proof scene's simulation. `scene-gen` gains the scene `walkers`: the terrain's sixteen regions, with the walker's mesh, skeleton and state machine in one region's spawnable set, the last two through the scene source's optional region key `assets`, which the cook gains. The walk is a module of `game-sim` beside the sketch, with its own registration and session applier: 256 walkers, each a kinematic capsule whose mover places it from a ray cast down onto its region's collision, 16 lights and the camera rig (D190) | `anim-bytes`, `terrain-impl` | Criterion 5(a) in `lactose-app`'s `integration` binary under SOUR: the recorded session, each root within D190's bound of `HeightTile::height`, and the hash equal on three platforms in the first scheduled nightly at or after the merge (`docs/verification.md`) | 7 |
| `client-stream` | The client's own run streams: with `--packs` its world is `Anchored` over the layout, its store has the simulation's loaders and the renderer's, and its render side holds a scene, through `wire` given a scene description, the scene whose cases `stream-impl` proved on null through `ClientRender::with_scene` (D182). The scene draws through the cull, the G-buffer and the lighting with the world's lights, the terrain's feature is registered, and the client's cooked shader set holds every stage the renderer's descriptions take, the skinning's among them. The recovered client's frame with a scene on a device (D183). `scene-gen` gains the scene `reduced`. With `reviewer-gpu` | `skin`, `terrain-impl`, `stream-impl`, `metal-layer` | Criterion 1(c) in the client, on Metal and under MoltenVK, over a reduced scene of 64 instances whose materials are emissive alone (D177) | 8 |
| `characters-picture` | The proof scene's picture: the client runs the walk as a second game, chosen by a flag, over the `walkers` pack and a pack of the walker's simulation assets that `scene-gen --pack` writes. It holds the walker's rig in a table, poses each walker in `present`, and hands the palettes to the renderer between `open` and `prepare` (D186). With `reviewer-gpu` | `characters-sim`, `client-stream`, `skin`, `pose` | Criterion 5(b), on Metal and on a Vulkan driver: the skinning pre-pass's output against the host's pose within `skin`'s bound, and the fixed-frame comparison over the characters and the terrain within `LIT_TOLERANCE` (D177) | 8 |

**Queue M, measurement and the exit.**

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `measure-m3` | `cargo xtask measure` gains `scene-500k`, `scene-frame`, `region-cycle` and `memory-m3` (section 4), with a file for each driver and `--backend metal` for a measurement that runs on `rhi-metal` (decision 5.18). `scene-500k` reads `field-500k` in its cooked form, through the store. The Vulkan reading's two layouts, with the graph's amendment that lends a caller its submit's first and last encoder (decision 5.17). A header gains the machine's memory, the GPU's dedicated memory, an Apple GPU's core count, and the power and thermal fields of section 4. With `reviewer-gpu` | `cull`, `lighting`, `metal-suite`, `metal-layer`, `stream-impl`, `characters-picture` | Each measurement runs on the M1 and writes a file the checks of `docs/results/README.md` accept. No criterion file is written on battery, where the GPU's reading of time fails its own test, on Metal where a frame's interval overlapped another's, or where any sample taken during the run shows a thermal or power cap that was not active at its start (section 4) | 8 |
| `budgets` | A planner's decision: section 22.1's budgets as numbers, the texture pool's headroom among them, and whether the next plan asks the renderer for an arrival that extends a held region (decision 5.14, D175); rows 119 and 138's rulings; and what bounds a region's collision: its figure in cooked bytes and the density rule's two figures (D174, decision 5.12) | `memory-m3` and `region-cycle` on the M1 (D194: the laptop's run is a row and no condition), and `collision-impl`'s reading for row 147 | The entry and its amendments, and each budget's refusal named by test | 3 |
| `budgets-impl` | Sets D194's numbers where a binary builds its world, under the free pace: the tagged allocator and the host probe in both binaries, the driver's and the store's budgets, the collision figure at the cook and in a world's config, and the client's ceiling set with 256 lights. `HeadlessConfig` gains the store's budgets and the client's options the probe. Builds the regions a step takes in: a third number of the driver's budget, one in both binaries, the pick by the driver's order, and nothing held back in a step that waits | `budgets`, approved by the owner (D194) | A test that 64 regions refuse one anchor nothing across a walk and a jump; the region share provoked under `AllocTag::Asset` through a binary's probe; the cook's refusal of a collision over 1 MiB and of an asset over the store's window; every pack's set at or under the ceiling; tests that regions whose loads ended together enter one a step under the number, the most urgent first, and all in one frame in lockstep and at the first step from a save; `memory-m3`'s three worlds and `region-cycle` read again under the budgets with no refusal and no overflow, before the record; SOUR's hashes unmoved | 9 |
| The exit | Section 7's steps: the files, the criteria review by `reviewer` and `reviewer-gpu`, the project review the owner opted into, and their fix round | Every queue drained | Section 7 | about 12 |

**Order.** Queues R, G, S and W start together once the hash is recorded: `metal-core`,
`scene-design`, `residency-design` and `collision-design` need nothing but that.

| Queue | Lanes | Runs |
|---|---|---|
| R | `metal-core`, `metal-suite`, `metal-layer`, `metal-archive`, `metal-loss` | 42 |
| G | `scene-design`, `scene-gen`, `cook-mesh`, `scene-impl`, `cull`, `lighting-design`, `lighting`, `skin`, `recovery`, `surface-dispatch` and its decision | 80 |
| S | `residency-design`, `residency-impl`, `stream-design`, `cook-region`, `persist-stream`, `stream-impl`, `io-measure` | 47 |
| W | `collision-design`, `collision-impl`, `cook-collision`, `terrain-design`, `terrain-impl`, `pose`, `anim-bytes`, `boom`, `characters-sim`, `client-stream`, `characters-picture` | 74 |
| M | `measure-m3`, `budgets`, `budgets-impl`, the exit | 32 |
| | | 275 |

The longest chain is `scene-design`, `scene-impl`, `cull`, `lighting`, `terrain-impl`,
`client-stream`, `characters-picture`, `measure-m3`, `budgets`, `budgets-impl`, the exit: 89 runs
one after another, since the exit waits
for the owner's approval of `budgets` and for the record, which follows `budgets-impl` (section 7,
D194). `cook-mesh` and `lighting-design` run beside
`scene-impl` and end before it by the model, so their edges to `cull` do not lengthen the chain.
`scene-gen` gained an edge to `cook-mesh` and two runs at its brief, after `cook-mesh` and
`scene-impl` had merged: its builder cooks the generated sources through the cook (D178). The
model's dates for merged lanes are history, so this edge is counted from the merges: `scene-gen`
holds `cull` for seven runs where the plan had five, beside `lighting-design`, and the chain
gains at most two. The second is `metal-core`, `metal-suite`, `metal-layer`: 30 runs, which
`recovery`, `client-stream` and `measure-m3` wait for, and `client-stream` cannot start before run
41 of the first. The third is `residency-design`, `residency-impl`, `persist-stream`, `stream-impl`.
`stream-design` waits for two facades, so `scene-design` and `residency-design` are briefed
first. `io-measure`, `boom`, `metal-archive` and `surface-dispatch` are on no criterion's
chain, and the coordinator fills free slots with them. `metal-loss` is on no criterion's chain
either, and the record waits for it (D195): by the model it runs beside `budgets-impl`, six
or seven runs against nine, so the longest chain stays 89 runs.

**The static block is a builder's in `lactose-scene-gen`, and `cook-region` stays off `cull`'s
chain.** `cull` proves criteria 1(a) and 1(b) on `field-500k` before any region is cooked. Its
tests place the 450,000 static instances through `scene-impl`'s block entry, from the builder of
`lactose-scene-gen`, the test-support crate that holds `scene-gen`'s generator (decision 5.15,
D178). The builder is library code, so `cook-region`'s and `stream-impl`'s tests call the
function `cull`'s tests call. It makes the block of the placements it is handed, as a value that
passes `StaticBlock::validate`, and knows no region: which placements make a region is
`cook-region`'s rule. The block's bytes are `StaticBlock::encode` of that value: `cook-region`
writes `encode`, and adds nothing to the builder for it. Its meshes are the generated sources
cooked by the cook's code, so the meshes `cull` counts are the ones a pack holds. The other
choice adds `cook-region` to `cull`'s Needs. By the model `cook-region` ends at run 21, behind
`stream-design` and `cook-mesh`, and `scene-impl` at run 15. So that choice starts `cull` six
runs later and takes the longest chain from 72 to 78. It also puts the streaming facade, one
change over four crates, ahead of the first figure on the cull. The builder is `scene-gen`'s
work and is counted in its row. Its risk is a cooked block that differs from the builder's, and
three proofs close it: `cook-region` holds each region's cooked block to the builder's,
`stream-impl` compares the two byte for byte through the store, and `scene-500k` reads the
cooked form.

**A region's collision is assembled by a lane of its own, `cook-collision`.** A region's static
collision is one asset, its terrain's export and its placed scenery together (D174). The
assembly needs the placements, which are `cook-region`'s output, and the encoding and a source's
export, which are `collision-impl`'s. So it follows both as a small lane, and neither waits for
the other. By the model it starts after run 23 and ends at run 28, five runs before
`terrain-impl` can start, and `boom` follows it. It adds five runs, and the longest chain stays
72. The first other choice adds `cook-region` to `collision-impl`'s Needs and no lane. That
starts `collision-impl` after run 21, so the hash on three platforms, for which decision 5.12
may stop the lane, is known at run 30 and not at run 23, and three runs of slip in `cook-region`
hold `terrain-impl` where seven do here. It also adds the assembly, the density rule and a scene
source to the lane this plan already expects to overrun. The second moves the assembly into
`cook-region`, which then waits for `collision-impl`'s encoding: `stream-impl` starts nine runs
later, and criterion 4 waits for a hash that has nothing to do with streaming. What would change
it: `cook-collision` proving to be more than a small lane, which leaves the first other choice
no later on any date but the hash's.

**`characters` is three lanes: `characters-sim`, `client-stream` and `characters-picture`.** The
row held three pieces of work under two kinds of review: the walk and criterion 5(a), which no
GPU touches, the client's streamed scene and criterion 1(c) in the client, and the walkers'
picture, criterion 5(b). Its brief came to about 1,300 lines, and by the conventions' model the
work is 23 runs where the row had 8. `characters-sim` and `client-stream` start from one base
once `terrain-impl` and `skin` have merged. They share no crate but `tools/scene-gen`, where each
adds a scene by one registration line, and `characters-sim` is the one lane in `lactose-app`.
`characters-picture` starts from both merges. The cut adds 15 runs, and the longest chain goes
from 72 to 80. The first other choice is one lane in three phases with a review at each phase's
end. By the same model it is 21 runs, every one of them on the chain, which goes to 85, and one
context holds the whole brief. The second is `characters-sim` beside one client lane in two
phases: 22 runs and a chain of 79, for a lane that waits in mid-flight on the other's merge,
since the picture registers the walk the simulation's lane writes. What would change it: one free
track where there are two when `terrain-impl` merges, which leaves the count and puts all three
lanes on the chain.

**The floor against what milestone 2 spent.** 275 is a floor, by the conventions' model.
Milestone 2's plan counted the same way: 186 runs over 24 lanes and about 23 of documents, "about
200", and "about 240 if a third of the lanes take four or five" rounds
(`docs/plans/milestone-2.md`, section 3). Its record stood at about 485 on 8 December 2026, with
its exit still to run: the coordinator's files since 17 November hold 181 briefs for a lane, a
fix round, an architect or a planner, 52 for a merge, and 252 review reports. That is 2.3 times
the plan's 209. Three things made the difference, and each is in this plan too.

- A lane with two specialist reviewers drew far more than the model's four reviews: `rhi-api` 19
  reports, `frame-design` 18, `rhi-null` and `platform` 12 each, `vulkan` and `graph` 9 each.
- A facade took up to seven rounds where the model has two.
- 24 lanes ran that the plan did not name. Most followed a first run on a window, on the laptop
  or in the gate.

So this plan expects about 630 runs, and about 205 on its longest chain, by milestone 2's ratio.
Both are estimates: the count is of files and not of runs, milestone 2 is not over, and nothing
shows the ratio carries. The owner plans usage by the expected figure and not by the floor.

**Rules that bind every lane of this plan.**

- A lane that records, submits or synchronises GPU work is reviewed by `reviewer-gpu` beside
  `reviewer` at its first review, and one that shares memory between threads by
  `reviewer-concurrency` (`docs/agents.md`).
- Each merge of a GPU crate runs the M1's gate first: `cargo xtask gpu` with no `--driver`, which
  is the Metal step and then the Vulkan step under MoltenVK and under KosmicKrisp. From
  `metal-core`'s merge on the Metal step runs `rhi-metal`'s device tests (decision 5.18). The
  runs hold the session's GPU lock and never overlap a window test.
- A hazard is proven by the evidence its class has (D153, D160), and a clean validation run is
  evidence of none of these.
  - A resource a shader reaches through data alone: null's state rule, held by a mutation.
  - A barrier between two dispatches: its mutation with the GPU made to lag, which fails under
    KosmicKrisp on the M1 and on the discrete GPU (D154's addendum).
  - A barrier on an index buffer, an indirect buffer or a device address: its mutation with the
    lag on the discrete GPU. Synchronisation validation tracks none of the three, lavapipe runs
    each dispatch to completion, and MoltenVK's serial compute encoder and Metal's own tracking
    order the rest (row 225).
  - A residency call on Metal: Metal shader validation. Without it the stale read shows in some
    runs only, so a readback is not evidence of it (row 18).
  - A fence, and a slot rewritten while a pending frame reads it, on Metal: a readback under
    Metal API validation alone, since shader validation hides the first (decision 5.18).
- Every rule a facade states fails a test when it is removed.
- `cook-mesh` owns the cook's rule from a source to its kinds. A later cook lane adds its kind
  as a module under that rule, and its source as a module of `lactose-scene-gen` beside
  `scene-gen`'s, which `cargo xtask scene` then writes with no change to `tools/xtask` (D178).
  `cook-region` owns the step from a scene source to its regions, and a later lane adds what a
  region cooks to as a module under that step, as `cook-collision` adds a region's collision
  (D174). The milestone 2 plan's rule on shared files stands with that reading: one lane at a
  time edits `lactose-app`, and two lanes in flight in `tools/cook`, `tools/scene-gen` or
  `tools/xtask/src` share a registration line each and nothing else, merged in the order the
  coordinator gives.
- A crate's integration tests are one binary (D150). A new cooked kind carries golden bytes and a
  format version. A format that changes carries its version rule.
- A system that writes hashed state is declared in a library and runs in a recorded test (section
  8.3). Criteria 4 and 5(a) are such tests.
- A lane amends an interface in the change that needs it, and its merge calls the amendment out
  (section 20). After `metal-core` merges, an amendment of `rhi-api` lands with both device
  backends passing the suite. `scene-impl` amends `rhi-api`: `fullDrawIndexUint32` joins the
  required set (D172's addendum, verification row 278). Its case,
  `indices_of_2_24_and_above_reach_the_shader`, passed on `lactose-rhi-null`, on
  `lactose-rhi-metal`, and on `lactose-rhi-vulkan` under MoltenVK and KosmicKrisp on the M1;
  lavapipe runs it at the first CI run after the merge, and `desktop-windows` and the laptop
  at their next sittings.
- No lane reads a milestone 2 figure that is not yet on main as more than steering (decision
  5.20).

## 4. Machines, workloads and result files

The machines are milestone 2's. No RTX 3060 is among them.

| Machine | What it can show | What it cannot |
|---|---|---|
| The M1: Apple M1, four performance and four efficiency cores, an 8-core GPU, 16 GiB of unified memory, no fan, macOS 27.2.1, with Xcode and the pinned Vulkan SDK's MoltenVK and KosmicKrisp. The memory is in the two spike result files' headers. The GPU's core count and the absence of a fan are the GPU review's read of the machine and are in no file; `measure-m3`'s header gains the count | Criterion 3, on the 8-core part: the smallest M1 has seven GPU cores and 8 GB, and its figure is carried (decision 5.3). `rhi-metal` under Metal API validation and Metal shader validation. A G-buffer in tile memory. A real device loss, from the GPU watchdog. A removed barrier between two dispatches, under KosmicKrisp (D154's addendum). The Vulkan frame under two drivers, as a record. Agents run on it, so every lane's device tests do | A discrete GPU. Timing outside a quiet window, or after it has warmed past its thermal limit. An 8 GB machine. A missing barrier on an index buffer, an indirect buffer or a device address: Metal orders tracked resources itself, MoltenVK's compute encoder is serial, and no layer tracks those three (row 225) |
| The laptop: Intel i7-12650H, six performance and four efficiency cores, 16 GB of RAM of which Windows sees 15.71 GiB, an RTX 4070 Laptop GPU on NVIDIA's driver 610.78, Windows 11 on its stock Balanced plan, driven through its own agent session. Read on 8 December 2026, idle, on mains. The GPU has 8,188 MiB. Its power limit stood at 85 W, with a default of 80 W and a range of 5 to 105 W. Its memory clock was 8,001 MHz, about 256 GB/s (a 128-bit bus, by spec pages). The laptop is hybrid: the integrated GPU drives the panel, and the RTX renders through it, as in every run so far. The maker's performance mode was not read. The Intel UHD Graphics is refused by the backend and is not run (D166) | Criterion 2, as the stand-in. Vulkan on a discrete GPU. GPU-assisted validation. A removed barrier on an index buffer, an indirect buffer or a device address, with the GPU made to lag. A write-combined ring. Pack reads on Windows (row 128, at milestone 4) | The class's own figure. A desktop RTX 3060 12 GB draws 170 W and has a 192-bit bus at 360 GB/s, by third-party spec pages, so the stand-in has more shader cores, half the power and less memory bandwidth. Its standing against the class is unmeasured on any workload of this engine, and this plan quotes no ratio. A figure taken on battery, or under a power or thermal cap. An integrated GPU |
| The work desktop, as D165 admits it: steering alone, under the machine name `work-desktop-windows`, nothing of its checked in, no row closed by it, its reports naming no host, user or domain | The GPU-driven path on a second vendor's Windows driver before the laptop's session, and that session's commands rehearsed | The record. A criterion. A window that is not a remote session's |
| The desktop: the owner's. Its CPU, its GPU and its second system are unknown until its first sitting (row 169) | Nothing this plan counts on. If its first sitting names a GPU of RTX 3060's class or slower, the carried row of decision 5.3 is its to close | Anything without the owner at it |
| linux-x64 runner: lavapipe | Criterion 1(b) at 5,000 instances on every pull request. The suite's new case. Criteria 4 and 5(a) | Timing. Tile memory. A vendor's driver |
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
  `scene-frame`; `region-cycle`; `memory-m3`. One commit, nothing else running, load recorded,
  `pmset -g therm` and the low-power mode read before and after. `scene-500k` on Metal runs
  first. Each scenario that reads a GPU time starts after 120 s with the GPU idle and takes its
  reading within about three minutes of load: a fanless M1 read 10 to 15% longer past its third
  minute of load with no warning from `pmset` (D170's second addendum).
- *The laptop's session*, which milestone 3's exit does not wait for and milestone 5 runs
  (D197). Two of its four files carry the criteria; `region-cycle` and `memory-m3` prove none
  there, and each is read at the milestone its own row names, in this session or before it.
  It runs `scene-500k`, `scene-frame`, `region-cycle` and `memory-m3` on the
  discrete GPU, on mains power, with `--adapter`, under the Windows pin D165 set. Before them,
  the two timestamp tests in both layouts (decision 5.17). With them, the thirteen barrier
  mutations of D172's list, which extends decision 5.5's seven, each beside its control, by
  `tools/xtask/barrier-mutations.py`.
- *CI*: criteria 1(a), 1(b) at 5,000 instances, 4 and 5(a).

The files are taken at one commit, which the exit names as D165 named milestone 2's. Whether its
hold is repeated is asked when that commit is chosen, not here.

The laptop also runs after `cull`'s push, as D153 rules for every push that touches a GPU crate.
That run reads decision 5.1's curve on the discrete GPU as steering, and the barrier mutations
for the first time. A station over 2 ms there is reported to the owner with the curve, since
nothing has yet measured the discrete side at all. No such run is recorded: no file and no row
holds a run by a PC with a GPU of a commit later than milestone 2's measurement commit, and the
curve and the mutations are first read on a discrete GPU at the laptop's session (D197).

| Measurement | Workload | Read against |
|---|---|---|
| `scene-500k` | `field-500k` (decision 5.1) in its cooked form at 2560 by 1440, offscreen. At each of three stations, ten seconds of frames submitted back to back, without waiting for one to complete, so that the GPU's clocks and temperature settle. Then, with no pause, sixty frames at that station. Each is prepared and recorded while the one before it is on the GPU, and submitted when that one has completed, so that nothing lies between a frame's completion and the next frame's submit but the wait's return and the reading. On Metal the GPU is kept at work in the ten seconds and in the sixty frames alike, and the ten seconds' frames are submitted as the sixty are: from a frame's submit a filler keeps compute dispatches in flight on the graphics queue, each waiting for that frame's completion, the host waits for those in flight before the next submit, and a frame whose interval another submit overlaps has no figure and fails the reading (decision 5.17). The frame's GPU time with no light in the scene, by the device's own clock: the raw figure, the reading's layout, the idle interval beside each median (the time from one submit to the next less the first frame's GPU time, as its median and its maximum), on Metal the fillers each interval held, as their median and their least, and on a bracketed Vulkan reading the empty frame's floor beside it (decisions 5.2 and 5.17). Beside it: the same frame under 256 lights, with the largest count a light bin holds and how many bins hold more than 31 (decision 5.14); the triangles each station draws, with each pipeline's range of the compacted buffer and the entry table at their high-water mark against their capacity (row 267, on a compacted index buffer's overflow); the cull's verdict against the host's reference; the lit target's format and the G-buffer's bytes for each pixel; each transient of the frame's plan by its memory, and each block's bytes (decision 5.22); the pipelines created and their creation time, cold and warm, with the cache's hits and misses, a Metal archive's reload with fail-on-miss, and on Vulkan the creation feedback's time for each stage | 2 ms on the stand-in on Vulkan (criterion 2). 4 ms on the M1 on Metal (criterion 3). Nothing under MoltenVK, KosmicKrisp or lavapipe |
| `scene-frame` | The client's fixed-frame mode over the reduced scene, and over the characters on the terrain | Criteria 1(c) and 5(b): the comparison holds or the file is not written |
| `region-cycle` | A region of 100,000 rows, among them rows of every record an unload writes, their counts in the file, unloaded and reloaded sixty times in an `Anchored` headless world the measurement holds in process. An unload writes six of section 15.2's seven kinds and never `SetField`: a changed component is written whole, as `AddComponent` (D129, decision 5.9). The unload's diff, the reload's decode and apply, the baseline's resident bytes, the overlay's size whole-component, as the unload wrote it, and field-level, the same changes encoded as `SetField` by the measurement (row 119), the lookup lock's contention (row 145), the hash's cost over the loaded regions (row 84) | No criterion: criterion 4 is a test. It feeds `budgets` |
| `memory-m3` | Three worlds, each a process of its own and a section of the one file: `field-500k` streamed about one anchor; `walkers`, which is the characters on the terrain; and `streaming`, for its migrant. No scene holds the three and none is built: each budget bounds one pool, one tag's bytes for a region or one count of the store (decision 5.14), so the file says that no process held its worlds together and that a sum of its sections is an accounting. Every frame is the client's own, 2560 by 1440 and offscreen; the camera stations are `scene-500k`'s, and so are the cull's marks a capacity is read from (row 267, on a compacted index buffer's overflow). In each section: each `AllocTag`'s bytes when the streaming driver is built, with one region resident and no other, at each later reading and at their peak, with the regions loaded beside each, and the greatest, over the readings and not the peak, of the bytes over the first divided by the regions loaded and one, rounded up, which is the least budget for a region that refuses no start there; the store's charged and in-flight peaks, with the cooked bytes it held of each kind; the renderer's report by pool and the terrain's, the graph's placed block and the client's own images, their sum as one device's set; each compacted buffer's high-water mark against its capacity, as its own frames drew; and on Metal the process's peak footprint as the system reports it, beside the tags' sum, or why it could not be had. In the first, the anchor then walks a closed square of sixteen region borders, so that regions it let go return: the most regions loaded and the most the driver's gauge counted, how many regions' records the session then keeps, and the highest static slot a region's block reached in that order of arrival, beside the pool's peak. In the third, the anchor crosses a region border with the ring full, and the migrant widens the set of a region the scene holds, which is released and admitted again (D175): the bytes that readmission queues again, the frames its static instances go undrawn, the texture pool's slots and bytes across it, and the scene's longest turn on the frame's task, as steering | The floor of question 3, by `budgets`. The texture pool's headroom, and whether the renderer is asked for an arrival that extends a held region (decision 5.14) |

A file is checked in as `docs/results/README.md` rules, with its machine, date, commit, topology,
workers, load, driver and adapter. A file from the stand-in says so in its first line, with the
part's name and its power limit. A file from the M1 names its GPU's core count and its memory.

**A GPU figure records the power and thermal state it was taken in.** A laptop's GPU and a
fanless M1 both slow under a cap that no frame time names. `measure-m3` adds these fields.

- On the laptop, sampled before the run, through it and after it: the GPU's power limits
  (default, current and maximum; this driver prints no enforced limit, and the current ceiling
  is its nearest), its power draw, its graphics and memory clocks, its performance state, the
  reasons its clocks were held, and its temperature. A draw read at idle is the query waking the
  GPU and is not recorded.
- On the laptop, once: the power source, the Windows power mode, the maker's performance mode,
  whether the panel is driven by the integrated GPU, and the driver's version. The maker's mode
  is unknown today. The owner reads it in the maker's own tool at the session, and the file
  records it.
- On the M1, before and after: the thermal state by `pmset -g therm`, and the low-power mode.

No criterion file is written when any sample taken during the run shows a thermal or power cap
that was not active at its start, or when the laptop is on battery. The run is repeated after
the machine cools.

## 5. Decisions this plan takes

Each is a recommendation the owner approves with the plan. Each names what would change it. Four
of them rest on a choice that is the owner's, and section 9 asks it.

**5.1 The criterion's scene is `field-500k`, at 500,000 triangles a station.** Section 22
counts instances and names no scene. The scene holds 500,000 instances on a jittered grid at 4 m
spacing, a square of about 2.8 km. 450,000 are static cooked instances, which reach the GPU scene
from IO as their regions' blocks (section 5.3). 50,000 are rows that move every tick and reach it
through extract and the scatter, the count milestone 2's extract criterion moves (D153). There
are 64 meshes, each with three authored levels of detail of 1,024, 128 and 16 triangles, drawn
through four of the G-buffer's sixteen pipelines. A level is chosen by the instance's projected
size, by a rule `scene-design` states, and not by a distance tuned to a count. Three camera
stations are read. `near` stands in the field at eye height and draws all three levels. `far`
looks down the field from above and draws the coarsest level alone, and distance culling takes
the rest. `away` looks out of the field, where none survives, and reads the path's floor. `near`
and `far` each draw 500,000 triangles within a tenth, and the file records the triangles and
the survivors the reference cull gives. The scene has no skinned instance and no terrain:
criterion 5 has its own.

The weight is fixed on the one piece of evidence there is, and that is a sketch's. The first
draft fixed 2,000,000 triangles a station. The sketch drew that frame on the M1 under load, with
128-byte instance records, and read these medians of sixty frames submitted one at a time, in
milliseconds:

| Station, as the sketch ran it | Survivors | Triangles | Frame | Cull | Vertex stage | Fragment stage |
|---|---|---|---|---|---|---|
| `far`, the coarsest level out to 1,500 m | 111,603 | 1,785,648 | 5.11 | 1.14 | 1.87 | 1.24 |
| `near`, the finest level out to 150 m, as the first draft's counts implied | 20,159 | 2,250,288 | 5.06 | 1.10 | 2.21 | 0.79 |
| `near`, the levels switching at 20 m and 80 m | 127,515 | 2,097,696 | 5.04 | 1.16 | 2.20 | 0.75 |
| `away` | 0 | 0 | 1.76 | 1.09 | 0.01 | 0.24 |
| `near` at 20 m and 80 m, with 16 lights in every 16-pixel tile | 127,521 | 2,097,232 | 7.42 | 1.13 | 2.19 | 3.17 |

So 2,000,000 triangles read about 5.0 to 5.1 ms, a quarter over criterion 3's budget, and 16
lights on every pixel add 2.4 ms. No weight has been measured inside 4 ms: the sketch has no run
between no triangles and 1,785,648. A straight line from `away` to each drawing station puts
1,000,000 triangles at about 3.3 ms at `near` and 3.6 ms at `far`. That is this plan's
arithmetic and not a measurement, and the fragment stage follows coverage more than triangles,
so it may fall less than the line says. The review suggested 1,200,000 to 1,500,000, which the
same line puts at 4.0 to 4.6 ms at `far` until the cull reads less. This plan takes the weight
the line puts inside the budget without a saving nobody has built. The cull's 1.1 ms is paid at
every weight: it is 500,000 records of 128 bytes at the M1's memory rate, and the review puts a
cull that reads one 64-byte line for each instance about 0.7 ms lower (decision 5.7). The sketch
is hand-written, untextured and without motion vectors, and the review expects the engine's
frame to be heavier than it, that saving apart. Nothing has measured the discrete side. The
review's estimate from memory bandwidth puts the first draft's frame near 2 ms there and not far
below it.

The weight is `scene-gen`'s parameters and no lane's constant: the seed, the instance count and
spacing, each level's triangle count and switch threshold, the distance cull's range, and each
station's pose. `cull` fits the poses and the range to the count under the facade's rule,
starting from the sketch's values, and checks them in as the generator's defaults. The same
parameters give the curve: the frame's time at 500,000, 1,000,000, 1,500,000 and 2,000,000
triangles a station, each loaded with its own capacity (decision 5.6).

The weight moved once. The plan fixed 1,000,000 triangles on the sketch's line, and the engine's
frame is heavier than the sketch's, as the review expected. At `cull`, in the release profile and by
`scene-500k`'s method, `far` read 4.29 to 4.31 ms at 966,080 triangles before the lighting pass is
in the frame. The excess is fragment work the sketch did not have: the alpha test's discard in half
the pipelines, 0.54 ms; the tangent frame, 0.27; the four texture reads, 0.22. With no material at
all the whole frame would still read 3.6 to 3.7 ms, so no change to the stage keeps that weight.
With no row moved the frame reads 2.74 ms at 499,984 triangles, 3.77 to 3.86 at 966,080 and 4.88 to
4.92 at 1,500,000; the 50,000 moved rows add 0.43 to 0.53 ms and the sketch's lighting pass 0.33.
The owner moved the count to 500,000 triangles on 13 December 2026 (D170's second addendum), where
that line puts the whole frame at 3.50 to 3.60 ms, and `scene-gen`'s range and poses are fitted to
it. Half the first weight is the floor: under it the scene is another scene. The figures are the
verification row's.

The weight stands while the frame reads inside a band on Metal on the M1: 2.0 to 3.6 ms at each
drawing station, from half of criterion 3's budget to nine tenths of it. Under the band the scene
proves little. Over it the criterion's file has less than a tenth to spare for what a steering run
does not show. By the line above, the first weight sat at the band's top with 128-byte records and
well inside it with the 64-byte line, which is why decision 5.7 asks for the line. The band is read
up to four times, by `scene-500k`'s method (section 4), and never under a Vulkan driver on the M1,
whose local read stores the G-buffer (D154). A reading is the band's only under five conditions. It
is `scene-500k`'s method. Nothing else is running, as in the quiet window. The review's sketch at
the plan's first weight, run before and after it in the same hold, reads `far` within a twentieth of
its 3.949 ms of 9 December 2026. The GPU is kept at work between frames, by the fillers that
decision 5.17 describes. Until the owner's ruling of 13 December 2026 the condition was an idle
median of at most 1.4 ms, the longest under which the still frame was read not to move, and the
moved frame moved under it. And the reading is built in the release profile, as `cargo xtask
measure` builds. Any other reading is steering. It is recorded raw beside the sketch's, no ratio
corrects it, and it moves nothing. A hold is built to pass the control: about three minutes of load
on the GPU and no more, begun after 120 s with the GPU idle. The machine moves the figure by more
than the tenth the band's top leaves under the criterion. The sketch read 5.09 to 5.77 ms on 12
December at load averages of 9 to 39, three to five tenths over, and on a quiet M1 with no fan a
hold of seven minutes read 10 to 15% longer from its third minute, with no thermal warning. Once
`scene-500k` has a file from a quiet window, that measurement is the control in the sketch's place.

- At `scene-design`'s first review. `reviewer-gpu` runs the sketch again with the facade's
  record at the plan's weight. It costs no run, and it comes before any lane builds on the
  record.
- At `cull`, on `rhi-metal`, if `metal-suite` has merged. The lighting pass is not yet in the
  frame, so only the band's top binds. The sketch's `away` puts that pass at 0.33 ms with the
  facade's record, so a reading within 0.33 ms of the top foretells one over it at `lighting`. It
  read over the top, and the count moved.
- At `lighting`, on `rhi-metal`, on the whole frame. `lighting` needs `metal-suite`. It is the
  first reading at 500,000 triangles, where the arithmetic puts the frame at the band's top. Over
  it, the weight is at its floor and does not move again: the owner chooses between a fragment
  stage that does no work for a texture a material lacks, sized at `lighting`'s first review, and
  criterion 3. That review's early sign read `far` at 3.70 to 3.82 ms at 499,984 triangles, over the
  top, and sized the stage's saving at 0.07 ms at the most, which does not close it and is not
  taken. Before any choice the owner ruled, on 13 December 2026: the lane's fix round reads the band
  at both drawing stations, and beside it a reading of whether the moved frame's excess is GPU work
  or the GPU idling while the host prepares, and criterion 3, the band, the fragment stage and the
  G-buffer stay as they are until the owner has it. It read `far` at 3.69 to 3.96 ms and `near` at
  3.59 to 3.70 ms, and by the rule fixed before the holds the excess is GPU work. The figures are
  the verification row's on the weight of `field-500k`, and the owner is asked again with them.
- At `band-fillers`, on `rhi-metal`, in the loop that keeps the GPU at work between frames. It is
  the fourth reading, by the owner's ruling of 13 December 2026. The owner had the rows' cost read
  by stage first, and that reading found 0.19 ms of `far`'s excess and 0.48 ms of `near`'s in the
  loop and not in the frame: the host prepares for longer than the frame runs, and the GPU's clocks
  fall while it waits (decision 5.17). It puts `near` at 3.3 ms and `far` at 3.60 to 3.64 ms with
  the wait filled. The band closes where every one of three rounds at each drawing station reads
  under 3.65 ms: the top is read to the band's own tenth, a judgement made knowing the figure. A
  round at 3.65 ms or over goes to the owner, with the scatter's row carrying the previous placement
  sized at 0.125 ms, and moves nothing. It was read on 13 December 2026: `far` at 3.509 to
  3.543 ms and `near` at 3.203 to 3.241 ms, every round under 3.65 ms, the sketch's `far` at
  3.938 ms before and 3.957 ms after, so the band closes. The figures are the verification
  row's on the weight of `field-500k`.

A reading outside the band stops no lane. The owner is asked with the curve, and the count
moves by a decision and by no lane. This rules out a criterion met on a scene whose instances
are all outside the frustum, one met on instances that never move, a triangle count nobody
stated, and a count tuned after a miss with nobody asked. What would change it: a reading
outside the band, or the owner's answer to question 2.

**5.2 The GPU time is the frame's, with no light in the scene.** The frame is the scatter of the
50,000 moved rows, the cull, the compaction, the G-buffer's draws and the lighting pass over an
empty light grid, into a 2560 by 1440 offscreen target. It is read as the median of sixty
frames at each station, each submitted after the one before it has completed, after ten seconds
of frames back to back (decision 5.17). Each station is held to the budget. The lighting pass is
inside the figure because it is the engine's frame: the engine draws no G-buffer without it, and
on a tile-based GPU the two are one render pass (section 12.5). It could be taken out. The M1
samples its counters at stage boundaries alone, so no counter separates the two, but a
difference does: the sketch's `away` station reads the whole fragment stage of a frame that
draws nothing, its clear, its lighting and its store, at 0.24 ms. The discrete GPU reads the
same frame so that the two figures name one frame; what each backend's clock adds to it is
decision 5.17's. The lit target's format and the G-buffer's bytes for each pixel are
`lighting-design`'s to state and `scene-500k`'s to record: a 16-bit float target against an
8-bit one is about 0.25 ms of store on the M1 by the review's figure, and the bytes bound tile
memory on Apple and set the round trip through memory on a discrete GPU. The same frame under
256 lights is recorded beside it under no budget, since no document counts milestone 3's lights
(D164). The present thread's blit is outside the figure. This rules out a figure for the cull
alone, which no resolution would bear on, and a figure from a frame that stores the G-buffer,
which the engine never draws on Metal. What would change it: the owner reading the budget as the
lit frame's (question 2). The 256 lights then move inside the figure and section 22's paragraph
says so. How many of the 256 reach a pixel is then the scene's to fix. At 16 a pixel the
sketch's lights add 2.4 ms, which with `away`'s 1.76 ms is over the budget before a triangle is
drawn.

**5.3 "RTX 3060-class" is read on the stand-in, and the class's own figure is carried.** No RTX
3060 is on hand, and the desktop's GPU was unknown when this was written (row 169). Its sittings
of 9 December 2026 name an AMD Radeon RX 9060 XT, whose standing against an RTX 3060 on this
frame was not measured. No PC with a GPU is at hand for the exit either, so milestone 3 does
not read the stand-in: criterion 2 is not read, no verdict calls it met, and it is carried to
milestone 5, where the laptop's session reads it as this decision says (D197). The stand-in is
an RTX 4070 Laptop
GPU at an 85 W power limit, with 8 GB at about 256 GB/s (a 128-bit bus, by spec pages), as
section 4 records. A desktop RTX 3060 12 GB draws 170 W and has about 360 GB/s, by third-party
spec pages. So the stand-in has more shader cores, half the power and less memory bandwidth,
and the sketch's cull is bound by memory bandwidth (decision 5.1). Which of the two is faster
on this frame is not known, and this plan quotes no ratio. So neither outcome on the stand-in
settles the class. A pass shows the path meets 2 ms on Vulkan on a discrete GPU. A miss is a
miss on the stand-in: the criterion is not called met, and the owner rules with the figures
whether it is carried, waits for a card, or the frame is made lighter. Criterion 2 is closed on
the stand-in's file, labelled with the part and its power limit, when that file exists. Until
then it is not read, and no verdict calls it met (D197). Milestone 3 closes with it carried
whole, to the session at milestone 5 that reads it, much as milestone 1 closed on the
M1's files with its x86 half carried (D151). The same holds on the other side. The M1 on hand
has eight GPU cores and 16 GiB, and the smallest M1 has seven and 8 GB, so criterion 3's file is
labelled an 8-core part's. Decision 5.1's band is the 8-core part's too: a frame at its top
there is about 4.1 ms on seven cores for the stages that core count bounds, so the carried row
may fail on the 7-core part. One new row holds both class figures open at milestone 5: an RTX
3060 or a slower card, and the 7-core M1. The file's header records the power and thermal
fields of section 4. This rules out a criterion called met for a class no file names, and a
budget scaled by a ratio taken from elsewhere. What would change it: the desktop's first
sitting naming a GPU of the class or slower, which then reads criterion 2 itself; or the
owner's answer to question 1.

**5.4 "On Vulkan and Metal" is Vulkan on a discrete GPU and Metal on the M1.** Each budget is read
on the backend its machine ships with. The M1's frame under MoltenVK and under KosmicKrisp is
recorded in `scene-500k` and meets no criterion. One indexed indirect draw for each pipeline needs
no multi-draw (D42). Row 15's `gpu-cost` drew one indirect draw over a compacted buffer under
both drivers, and row 34 reads MoltenVK's encoding of it as one Metal indirect draw whose
arguments the GPU reads when it executes. What is unshown is narrower: arguments and indices
that a compute pass wrote, read by a draw; the frame at 500,000 instances; and the local read in
it, with the G-buffer out of tile memory under MoltenVK (D154). D154 says MoltenVK cannot carry
the path as the product's. What the two cost is a fact worth having when the interim path's
retirement is decided. Both drivers stay in the M1's gate through milestone 3 (question 4), for
four reasons. They are the only hardware on which an agent can run `lactose-rhi-vulkan` before a
laptop's session. KosmicKrisp alone catches a removed barrier between two dispatches of one pass
on the M1, which MoltenVK's serial compute encoder orders, and the cull is a run of dispatches
(D154's addendum). KosmicKrisp alone runs GPU-assisted validation on the M1. MoltenVK alone puts
Metal's validators over the Vulkan backend, catches the local read's removed barrier by pixels,
and runs the 17 headless swapchain tests that skip under KosmicKrisp. A test of the frame that a
driver cannot run is named in that driver's row and skipped by name under it, and the Vulkan
frame's first hardware is then the work desktop's steering run and the laptop's session. This
rules out 4 ms read under a Vulkan driver on the M1, and a Vulkan backend that reaches hardware
only at a sitting. What would change it: `rhi-metal` passing every device test both drivers run,
the dispatch barriers' mutations failing on some run an agent can start, and a nightly lavapipe
run under GPU-assisted validation judged enough.

**5.5 One draw for each pipeline is counted, and the compacted buffers are compared as
multisets.** `lactose-rhi-null` keeps no log of calls: the crate exports its device, its control
and its surface. So criterion 1(a) counts through a test-side wrapper over null's encoder, as
`lactose-render-graph`'s tests do with `Logged`, and it is a test in CI and not a reading of a
capture. The reference cull is host code in the renderer's tests, written from the facade's rule
and not from the shader, and it computes in f64 from the same latched view the GPU read. Each
pipeline's drawn triangles are compared with the reference's as a multiset, not as a set and not
in order: the compaction's order is the GPU's, and a set would pass a cluster written twice. The
arguments' index count is three times the reference's triangle count, and the buffer is filled
with a canary before the frame so that an unwritten slot inside the drawn range shows. The host
and the GPU disagree on an instance within rounding of a frustum plane, a level's threshold or
the distance cull's range, and compilers contract floating-point arithmetic differently. At
fixed stations an exact comparison would then be green on one driver and red on another. So the
reference classifies with a margin. `scene-design` derives it as the bound on the cull's f32
error at the scene's far corner and states it with the cull's arithmetic. The review's estimate
is 1e-3 m scaled by distance, against an f32 step of about 1.2e-4 m at 2 km. An instance inside
the margin may go either way, and its triangles match one of the two outcomes whole.

Seven barrier mutations are named beside the four logic mutations, one for each hazard of the
cull's chain: the counters' reset to the cull; the scatter to the cull; the cull to the
compaction's indirect dispatch; the compaction to the draw's index fetch; the cull to the
indirect draw's arguments; the cull's entry table to the vertex stage, which reads it through an
address; and the compacted buffers from one frame to the next. `cull` adds them to
`tools/xtask/barrier-mutations.py`. Each runs with the GPU made to lag, beside its control.
Those between two dispatches that share a pass are expected to fail under KosmicKrisp on the M1.
All seven are run on the discrete GPU, at the laptop's run after `cull`'s push and again at its
session. A mutation that survives there is recorded as a survivor, and its survival does not
show the barrier unneeded (row 225). This rules out a draw count read off a debugger, a cull
checked by looking, and a barrier held proven by a readback on a driver that orders the work
itself. What would change it: the facade giving the cull's chain other hazards than these seven,
in which case the list is the facade's.

**5.6 Culling is stage one, and the compaction's capacity is a budget.** Milestone 3 culls by
frustum, distance and level of detail for each instance (section 12.4). Hierarchical-Z, meshlets
and the visibility buffer are stages two and three and are not built. The compaction counts with
32-bit atomics, so no shader of milestone 3 declares 64-bit atomics, and row 36 waits for stage
three. A workgroup adds up its survivors in its own shared memory and makes one atomic add for
each pipeline. That is the baseline and not a fallback, and it needs no capability: subgroup
arithmetic is not in the required set and is not used. The 32-bit bound is checked at load:
the slots that can name a mesh, times its largest level's triangles, times three, is under 2^32,
or its region is refused. Those slots are the dynamic ones alone for a mesh with bones, which no
cooked block names, and every slot for any other (D194's addendum). `field-500k` gives 1.5e9. Each
pipeline's compacted index buffer has a fixed capacity, set at load. A frame whose survivors exceed
it draws what fits, counts the rest and reports the count; it never writes past the buffer and never
reallocates in the frame.

Every slot below the drawn count is written in that frame. A cluster that straddles the capacity
writes the triangles that fit. So the drawn range never covers a slot that holds an earlier
frame's index, whose entry may name a cluster that a departed region freed. This plan takes that
rule over ending the draw at the straddler's offset. Both are sound. The first needs nothing but
the offset each cluster already reserved, and it keeps the accounting exact to the triangle. The
test fills the whole buffer with a canary before the frame. It asserts that no drawn slot holds
the canary, that every drawn triangle is in the reference, that drawn plus reported equals the
reference's total, and that nothing past the buffer changed.

The capacity was provisional until D194 set it: the reference's count at the heaviest
station plus a quarter, set by `cull`. Each weight of the curve loads with its own reference's
count plus a quarter, and a point with a non-zero overflow count is void. `budgets` sets no
capacity under `field-500k`'s recorded high-water mark, so the timing files taken before it
stand. This rules out a buffer sized by the worst case of every instance at its finest level, a
GPU fault as the overflow's signal, and an overflow that draws an earlier frame's indices. What
would change it: the architect choosing an allocation in which no cluster can straddle the
capacity.

**5.7 Static cooked instances arrive as a region's block, and the index carries the instance.**
Five questions are `scene-design`'s first, and this plan recommends an answer to each. Static
instances take a contiguous run of slots for their region, allocated when the region arrives
and freed when it leaves, with no hashing by key and no pass through `Renderer::prepare`. That
call took 21.4 ms on one worker for 100,000 replaced keys as steering on a loaded M1 (rows 220
and 238), and a region's arrival must not cost a frame. That holds for its static instances. Its
rows are the step's own cost: every region whose load had ended entered one step, about 1.4 ms a
region on the M1, and under the free pace a step now takes in one (D194, lane `budgets-impl`). A
region whose own rows pass a frame is the verification row's on a step of the store. The
compacted index is not a bare index
into the vertex pool, since one draw for a pipeline has no instance of its own. It names a
surviving cluster and a vertex within it, and the vertex stage reads the cluster's instance and
vertex base from the table the cull wrote and reads the vertex through the pool's address, as
milestone 2's vertex stage reads its instance record: the cook already refuses a vertex input
that is not a built-in (`tools/cook/README.md`). Post-transform reuse holds within a cluster.
The sketch drew 2,250,288 triangles through this form on native Metal.

The cull reads at most one 64-byte line for each instance. The fields it needs sit in one half
of the record or in a stream of their own, because the sketch's cull is bound by the bytes it
reads: 1.1 ms for 500,000 records whose cull fields lie in both halves of 128 bytes (decision
5.1). The index form needs values at or above 2^24. At 128 local vertices an entry past 131,071
gives one, and the sketch's stations held 111,000 to 128,000 entries. Below
`fullDrawIndexUint32` a device may stop at 2^24 less one, and the feature is not in `rhi-api`'s
required set at `3fc0413`. So `scene-design` adds it to the required set, with the suite's
probe on each driver of the gate, or bounds the entries a pipeline holds; this plan recommends
the first. The value 0xFFFFFFFF is never an index, since it is the restart value. The cull's
outputs are one set, with a barrier from one frame's draw to the next frame's cull, and not a
set for each frame in flight. A set for each frame multiplies the frame's largest GPU buffers
inside section 22.1's budget, and the sketch found that frames in flight bought nothing on the
M1: 5.11 ms one at a time against 5.12 ms between frames in flight. That barrier is the seventh
mutation of decision 5.5. This rules out a transformed vertex buffer written each frame, a
per-instance draw, and a cull whose time is set by fields it does not read. What would change
it: the architect showing a form with fewer indirections that still gives one draw.

**5.8 What milestone 3's renderer leaves out.** Section 22 names the GPU scene, cluster
submission, culling and deferred tile-local lighting. So milestone 3 builds no shadow and no
cascade, one view, no forward transparent pass and no transparency sort, no decal, no GPU VFX,
and no post-processing. All 48 graphics pipelines are created at load, as section 12.5 rules,
and only the G-buffer's draw. Textures are uncompressed: block-compressed formats are not in
`rhi-api` and wait for content. Levels of detail are authored, so the cook holds no mesh
simplifier. Whether the instance record carries a scale and a material override is
`scene-design`'s, since it owns the record. This rules out a renderer built ahead of its
milestone (section 20). What would change it: criterion 5(b) failing for want of one of these,
which the `characters-picture` lane reports before it builds it.

**5.9 A region persists when its persistent columns survive, and a control session agrees.** The
test is section 15.5's. The region holds one of each overlay record kind of section 15.2 before
it is unloaded: a spawn, a spawn from the baseline, a destroy, a component added, one removed,
one changed, which the diff writes whole today (row 119), and an ownership change, and one
resident that migrated in with an asset its baseline does not name. The unload writes records
by the save's code path. The reload reads the baseline through the store and applies the
overlay. Persistent columns are compared before and after, key by key. A control session keeps
the region loaded and steps nothing in it while the other has it unloaded, and the two hash
equal at the last tick. This rules out a test that compares a region with itself after a round
trip of bytes alone, and one whose region holds only baseline rows. What would change it:
`stream-design` finding that a transient column's zeroing on reload reaches the hash, or that
the hash folds something of a region's own state that differs between the two sessions. The
control then does the same to its region, and the test says so.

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
recorded state. A snapshot and a rollback carry the reference and never the shapes, so they
copy no part of the mesh. They do copy each body's contact state against it, which grows with
the triangles in the body's reach, a manifold for each, as the step does (D174). The bound of
64 stays for `Collider` rows. Cooked scenery is bounded twice instead. Its size is bounded by
the region's collision budget, in bytes of the cooked asset, beside decision 5.14's budget of
host memory (D174). Its density is bounded at the cook, which refuses a region's collision of
which a cube of edge 1.25 m, placed anywhere, meets more than 32 triangles' bounding boxes. The
cube holds the reach of a body of diameter up to 1 m, and the solver gives a body one manifold for
each triangle whose box meets its reach, so 32 is the most such a body holds against one
region's collision. The cook's count is never below the solver's. A loader and a bind refuse no
mesh for its density, so the rule is no input to a simulation. `budgets` sets the rule's two
figures beside the budget's: 1.25 m and 32 stand, and the budget is 1 MiB (D194). The route to
`acos` and `cos` (row 165) is closed before `ShapeKind::Mesh` is registered in any world: by a
patch under section 8.2 where the route is reached, and by building cooked meshes without the
feature that computes pseudo-normals where it is not needed. Whether the cooker emits the
acceleration structure or the loader builds it under section 8.2 is the facade's, and a hash
equal on three platforms is the proof either way. This rules out static scenery as rows, a
snapshot that copies a mesh, and a second copy of the collision for presentation. The density
rule rules out a least triangle size, which equal triangles pass, and a cap on manifolds in the
solver, which would change the simulation. What would change it: the hash differing between
platforms with the route closed, which is a finding for the owner and stops `collision-impl`;
and, for the density rule, a mesh that reaches a store from a cook other than the tree's, which
moves the check to the bind as a term of `PhysicsConfig`.

**5.13 Criterion 5 is 256 characters.** They are one skinned mesh of 64 bones under one render
skeleton, walking a terrain of one region's tiles. With the camera rig and 16 lights the scene
presents under 5,000 rows, so D164's count for the snapshot stands and is not restated. The
simulation side is `anim`'s sim skeleton and a state machine the sketch builds in code; cooked
state machines wait for `game-content`. The clips its states name are built in code with it, and
both reach a store as bytes, through encoders `anim-bytes` adds to the cooker. This rules out a
criterion met by one character. What would change it: the owner wanting a crowd, which restates
D164's count first.

**5.14 The budgets get their shape now and their numbers from a file.** Section 22.1 owes memory
budgets by milestone 3. Their shape is decided here, so lanes can build the refusals. The GPU
budget is a set of fixed capacities chosen at load: instance slots, the vertex and index pools,
each pipeline's compacted buffer, the heap's slots, the texture pool, and the lights a frame is
handed (D177). A size that a record's layout fixes is no capacity, since no file can move it. A
light bin holds 31 indices and its count word holds the whole count: no counter reports a bin over
31, `scene-500k` records the largest count under 256 lights, and `budgets` says from it whether
the next plan asks the renderer for a report. A region's budget is in
bytes of host memory by `AllocTag`, its resident baseline counted in it, since an unload's diff
needs the baseline resident. The streaming budget is the regions resident at once and the bytes
of loads in flight. Each has a refusal that is a value and a counter, and a test that provokes
it. The numbers are a planner's decision, `budgets`, taken from `memory-m3` and `region-cycle` on
the M1 against the floor the owner names (question 3), before the exit (D194).

The texture pool's two capacities carry headroom, and `budgets` owns the rule (D175). The
renderer refuses an arrival for a region it holds, and a released texture keeps its slot and
its bytes until a later frame (D172). So a held region whose asset set widens is released and
admitted again whole in one turn of the scene, and until the old textures are freed the pool
holds that region's own textures twice. `budgets` sets the pool's slots and its bytes no lower
than `memory-m3`'s high-water mark of each plus the largest region's own textures. A lane that
builds a streaming scene before `budgets` merges sizes the pool by the same rule over its own
content. A readmission refused all the same is the GPU budget's refusal: its region stays
loaded and stepping, undrawn, and is offered again in later turns, one refused region a turn.
The entry that would remove the cost, an arrival that extends a region the renderer holds, is
no lane's in this milestone: no criterion reads it, and nothing has measured what it would
save. `memory-m3` records what a readmission queues again and how many frames its region's
static instances go undrawn, and `budgets` says from that whether the next plan asks the
renderer for the entry. What would change it: the headroom not fitting question 3's floor, or
a criterion's file holding a frame in which a readmission leaves a region undrawn. Either
brings the entry forward as a design round of the renderer's own before `budgets`, and the
owner is asked for its runs then.

The floor this plan recommends has three figures. A Mac with 8 GB of unified memory, the
smallest M1. A PC with 16 GB of RAM. A discrete card with 8 GB. The PC's two are the laptop's
own, 15.71 GiB visible to Windows and 8,188 MiB on the card. A run there would show each section
of `memory-m3`'s file under them, and none is waited for: the owner ruled on 23 December 2026 that
the numbers come from the M1's files alone, so the PC's two hold by the accounting below, as the
Mac's does, and the laptop's run stays owed as a row (D194). No process holds that file's three
worlds (section 4),
so on either platform the three together are held to the floor by one accounting: the bytes each
capacity asks for; for each tag its bytes when the streaming driver is built, and over them the
greater of its budget and `memory-m3`'s figure, both taken at the regions budgeted; and what no
budget bounds, each at its reading or at a bound `budgets` states. It holds for the milestone's
content and for none heavier: a region's host budget is read when a load starts, and caps
nothing a started load then takes. The Mac's is not on hand: the M1 has 16 GiB, so the 8 GB
floor holds by that accounting alone, the sum set against 8 GB less a reserve `budgets` states
for the system, and no run shows it.
The carried row of decision 5.3 names the 7-core, 8 GB M1 for that reason. Host memory and the
card are separate floors on a PC, since a region's and the streaming budgets are bytes of host
memory and the GPU budget is the card's. The RTX 3060 Laptop GPU has 6 GB and carries the
class's name. This plan leaves it outside the floor: no 6 GB card is on hand, so a 6 GB floor
would rest on accounting on both platforms, and the desktop card has no part under 8 GB.
Question 3's second option takes it in.

This rules out budgets guessed before anything was measured, and budgets that nothing enforces.
What would change it: the owner moving the numbers to milestone 5, which amends section 22.1's
row and leaves the shape and the refusals here.

**5.15 Test content is generated in the tree.** The repository is public, and no third-party
model enters it. `cargo xtask scene` writes glTF and scene sources from a seed, and the cooker
cooks them, so every proof runs the cooker's real path. The generator is a crate of its own,
`lactose-scene-gen` in `tools/scene-gen` (D178). It is a leaf, since its builder calls the cook,
and a test-support crate, so that a test of any crate outside the determinism boundary places
what the command writes. It reaches the cook through a source's bytes alone, so a mesh it hands
a test is the cook's. The one cooked value it makes itself is a static block, which
`cook-region` and `stream-impl` hold to the cooked one. `cargo xtask scene` runs its binary, as
`cargo xtask gpu` runs `ricotta`, so the CI driver links none of it. Its bytes are the same on
every host by its own rule, which its README states and a digest checked in holds on each CI
host. A scene source's format is its reader's: `cook-region` states it in
`tools/cook/README.md`, and its writer is a module of the generator over the placements
`scene-gen` fixed. What would change it: the owner supplying content under a licence the
repository can carry.

**5.16 `rhi-metal` starts from the facade as merged, not from the freeze decision.**
`crates/rhi-api/README.md` already takes a side on the Metal spike's three conflicts (D158), and
section 20 lets a lane amend an interface in the change that needs it. The freeze decision is a
record, owed at milestone 2's exit (D153): what is frozen, what was amended, what `rhi-metal`
may still amend. `metal-core`'s brief cites it if it exists and does not wait for it. The
backend gets no facade lane. Its contract is `rhi-api`'s, and the public items of its own are
few: its constructor, the GPU-time reading of decision 5.17, and what `metal-layer` adds for a
surface over `CAMetalLayer`. `metal-core`'s brief lists them, and its first review reads them
as an interface. Its binding to Metal is `objc2-metal` 0.2.2 under `objc2` 0.5.3, which
`Cargo.lock` already holds through `objc2-quartz-core`. The spike was a Swift program and names
no Rust binding. A move to `objc2-metal` 0.3 means `objc2` 0.6 across the workspace; that is a
change of its own and not this lane's. Any other new dependency is called out at its merge.

The backend is two lanes. `metal-core` builds it and passes the contract cases. `metal-suite`
passes the output cases and owns the hazard proofs, the reading and the other crates' device
tests on Metal. As one lane it was a whole backend with a suite case, a timing export and two
crates' device tests, and milestone 2's lanes of that size drew 9 to 19 review reports each
(section 3). This rules out a second design pass over a contract two backends already meet, and
a lane whose review cannot finish. What would change it: the freeze decision reopening a
signature, which `metal-core` then rebases onto.

**5.17 Each backend reads GPU time itself, on frames submitted one at a time.** `rhi-api` has no
query, and gains none. A criterion's frame is submitted after the frame before it has completed
on the GPU, after ten seconds of frames back to back, or on Metal of the filled loop below. With
frames in flight a reading is not the
frame's. The sketch read a command buffer's interval at 9.67 to 9.74 ms with three frames in
flight, against 5.11 ms one at a time, and the counter samples at stage boundaries grew the same
way. The spacing between frames in flight was 5.12 ms, so reading one at a time costs no
accuracy at that load. The measured frame keeps the client's recording: its jobs, an encoder
for each, and as many command buffers as that gives.

A frame submitted late is not the frame's reading either. The M1's GPU lowers its clocks while it
idles. Lane `cull`'s frame at `far` read 3.78 to 4.48 ms with each frame submitted as the one before
it completed, and 8.37 to 9.51 ms with 10 to 100 ms of host time between frames, every stage about
doubled; `away`, which draws nothing, read about 1.5 ms either way (reviewer-gpu's review of lane
`cull`, 12 December 2026, steering). So nothing lies between a frame's completion and the next
frame's submit but the wait's return and the reading: a frame is prepared and recorded while the one
before it is on the GPU. The idle interval, the time from one submit to the next less the first
frame's GPU time, is recorded beside each median, so that a reading taken between gaps shows as one.
The ten seconds run at each station and end where its sixty frames begin. They stay ten: in one hold
the same frame read 3.78 to 4.48 ms after two seconds and 5.12 to 5.24 ms after ten, and a warm-up
shortened after a reading is a method tuned to a miss. The idle interval the M1 bears was bounded by
two readings at the first weight, and neither holds at 500,000 triangles. In the release profile the
frame with no row moved read the same with up to 1 ms added before each submit, at idle medians up
to 1.42 ms. With the 50,000 rows moved the host prepared a frame in 5.2 to 5.4 ms, the loop's own
idle median was 0.95 to 1.15 ms, and a loop with fillers read within 0.02 ms of it (the verification
row on the weight of `field-500k`). At 500,000 triangles the frame is shorter and the host is not:
the GPU waits 1.2 to 1.5 ms a frame, a filled loop read 0.19 ms shorter at `far` and 0.48 ms at
`near`, and 1 ms added before each submit read 5.9 to 6.4 ms against 3.6 ms filled (reviewer-gpu's
stage reading of 13 December 2026, steering). So on Metal `scene-500k`'s loop keeps the GPU at work
in what the host leaves between a frame's completion and the next frame's submit (D170's third
addendum). From a frame's submit a filler thread keeps four compute dispatches of about 0.2 ms in
flight on the graphics queue, each waiting for that frame's completion. When the next frame is
recorded and the one before it has completed, the host stops the thread, waits for the dispatches in
flight, reads the completed frame's GPU time and submits. The ten seconds run the same loop. No
filler overlaps a frame: the reading below gives no figure for a frame whose interval overlaps
another submit's, and a frame with no figure fails the reading. Lane `band-fillers` builds the loop
in `lactose-renderer`'s device test, and `measure-m3` builds `scene-500k`'s from it. On Metal the
file records the fillers each interval held and marks no station at 1.4 ms. On Vulkan the loop is
the committed one: no reading says a discrete GPU slows while it waits. Idling has only ever
lengthened a frame, so a figure read without the fillers can be too long and not too short. The
figure is a release build's: the same loop built at `profile.dev.opt-level=3` read 0.3 ms longer
with the rows moved.

On Metal the frame's time runs from the earliest GPU start to the latest GPU end over the
command buffers of the submits the caller names. `lactose-rhi-metal` exports that reading, and
it gives no figure for a frame whose interval overlaps another submit's. It compares the
frame's interval with every command buffer the device committed in that time; another
process's work is excluded by the quiet window, not by the reading. The sketch measured what an
interval holds on macOS 27.2. It leaves out the time queued behind another buffer, on the same
queue or on a second one. It leaves out a wait for an event at the buffer's start. It includes
a wait in the buffer's middle. Tile shading is all inside it. Apple documents none of this, so
the reading has two tests: one times work of a known length, and one submits two frames in
flight and shows that the reading refuses the overlap.

On Vulkan `lactose-rhi-vulkan` exports `Timestamps`, and a driver is read in one of two
layouts. In the first, both timestamps are written inside the frame's own submit, before its
first pass and after its last. In the second, each write has a submit of its own and each
submit waits on the one before: the bracket milestone 2 proved on the M1's drivers, which latch
a timestamp at a Metal pass boundary (row 247). The bracket's figure includes the queue's
hand-offs between its three submits. A driver that passes both timestamp tests in the first
layout is read in it, and the laptop's driver is put to them before its session. Any other
driver is read in the bracket, with the empty frame's figure in the same layout recorded beside
the frame's, as `gpu-cost`'s `clear` set records it: 0.378 ms under MoltenVK and 0.306 ms under
KosmicKrisp (row 15). The first layout needs the graph to lend a caller its submit's first and
last encoder outside any pass, since `Timestamps::write` takes an encoder and a pass's recorder
reaches none. That is an amendment of `lactose-render-graph`, made by `measure-m3` in its own
change (section 20).

The criterion reads the raw figure, with the floor recorded beside it and never subtracted. A
net figure assumes the hand-offs cost the same around a loaded frame as around an empty one,
which nothing has shown, and a raw figure can only overstate. A miss that the floor would cover
goes to the owner with both figures. A criterion file is written only where the reading's tests
pass. This rules out a host clock around a submit and a wait, a figure taken with frames in
flight, and two figures that differ by a hand-off nobody recorded. What would change it: Metal's
interval failing its tests on the M1, in which case `measure-m3` reads the counter sample
buffers at stage boundaries under the same rule and the row says so.

**5.18 `rhi-metal`'s device tests join the Metal step of `cargo xtask gpu`.** The command
already has a Metal step. It makes pipeline states from the cooked MSL and metallibs, it runs
alone under `--only metal`, and D154's addendum puts it before the Vulkan step. `--driver` names
a Vulkan driver, and the tree's own tests hold that `--driver metal` is refused
(`tools/xtask/src/main.rs`). Both stand. From `metal-core`'s merge the Metal step also runs
`rhi-metal`'s device tests, and from `metal-suite`'s the graph's and the renderer's on Metal.
It runs them in two passes. The first sets Metal API validation and Metal shader validation,
and it is the pass in which a missing residency call fails. The second sets API validation
alone. It runs the hazard readbacks, which are a dropped fence, a heap slot rewritten while a
pending frame reads it, and a lagging writer. The spike found a dropped fence hidden under
shader validation, and found command buffers put in series by it, so a test that needs a lag
sees none in the first pass. The second pass also runs every test that opens a binary archive,
since the spike found an archive unsafe under shader validation. A measurement on `rhi-metal`
is named by `cargo xtask measure --backend metal`, which `measure-m3` adds. On the M1 the gate
is the Metal step, then MoltenVK, then KosmicKrisp. `metal-suite` records the gate's wall time
for each of the three, which no file in the tree holds. The coordinator's merge records put
each Vulkan driver's step at about 19 to 26 minutes at milestone 2's last merges, and a merge's
whole gate on the M1 at about three hours. The Metal step's time is not known. What would
change it: nothing this plan foresees.

**5.19 Re-gated.** Row 36 to milestone 5, with stage three. The re-homing pass after a rebase
(`crates/persist/README.md`) to milestone 5, with content patches: until then a record the
rebase drops is logged and discarded. The streaming pack writer (`crates/asset/README.md`) to
milestone 5: `field-500k`'s pack fits in memory. Block-compressed textures and a mesh simplifier
to milestone 5. The hold at a region boundary stays milestone 4's.

The directory watch to milestone 5, by the owner on 23 December 2026, when its lane `watch` was
about to be briefed; queue S held it at 7 runs. It is on no criterion's chain. No program mounts a
pack after its start, scenes are generated and cooked whole, and a session keeps the layout and the
baselines it started with (D175), so nobody would yet use what it shows. Milestone 4 would open the
client's half again, since a hot reload is coordinated by the server (architecture section 8.2).
Rows 139's second half and 143 go with it. Row 140's figures on Linux and Windows go to milestone 4.

Row 128, pack reads on Windows, to milestone 4, by the owner on 23 December 2026: no Windows machine
is at hand to read it on, and a comparison nobody can run is not written ahead of it. `io-measure`
keeps rows 127 and 129, and what it builds runs on Windows too.

Row 127, the client's IO pool size, to milestone 5, on 23 December 2026: in both of `io-measure`'s
runs some arms' steps beside a read did not repeat within 0.25 ms, and by its rule that is no
result, so four threads are shown neither to cost a frame nor to cost it nothing. The client keeps
half its cores, and the question waits for milestone 5's regions, heavier by their textures and
terrain. The passes did not repeat for a reason that was not the regions': the arms beside a
competing process repeated within 0.13 ms, and steps beside no read drifted by up to 0.44. So
milestone 5 first makes its passes repeat, by a calibration chain as `remote-upload-5k` has or by
another hold on the clock, or the rule gives no result again.

**5.20 Milestone 2's open numbers, and what this plan does on either side of each.**

- *Extract's time at 50,000 moved rows* (`extract-50k`; rows 16 and 192). `field-500k` moves the
  same 50,000. Met or restated, the scene's count stays: criteria 2 and 3 read the scatter's GPU
  time, which extract's time on the host does not enter.
- *Pipeline creation cost under MoltenVK and KosmicKrisp* (`gpu-cost`; rows 15 and 34). Either
  way one test creates all 48 pipelines and every other test creates what it draws with. If
  that one test takes over a minute under a driver, it leaves that driver's gate. It then runs
  under that driver by hand, at each queue's end and at the exit's sitting on the M1: CI runs
  neither driver, and the M1 runs no nightly.
- *The conformance run on the laptop, and the freeze decision* (row 18). Clean: `metal-core`
  cites the record. A defect: its fix is milestone 2's, and `metal-core` rebases onto it
  (decision 5.16).
- *The placement rounds on macOS* (row 248). This plan fixes no CPU frame budget on the M1; its
  timed criteria are GPU time. Under a tenth on efficiency cores: nothing moves. Over a tenth:
  the placement proposal the row asks of the planner is owed before `measure-m3` reads any CPU
  figure as more than steering, and no lane waits for it.
- *The waits across queues* (rows 218 and 255). The cull shares the instance buffer and the
  compacted buffers with the frame's graphics passes, so by D160's rule it runs in the graphics
  role whatever the waits cost. No pass of the criterion's frame runs in the compute role, and
  `metal-suite` prices the waits on Metal for the record alone.
- *`Renderer::prepare` on a quiet machine* (rows 220 and 238). Decision 5.7 keeps static
  instances out of it at any figure. If the quiet figure for 50,000 rows among 100,000 is over a
  60 Hz frame, the forked form D161 allows is `scene-impl`'s first task; if not, it is not built.
  At `scene-impl` the figure with a scene was taken loaded alone, as steering (verification
  row 220): medians of 5.1 to 14.5 ms at loads of 6.9 to 9.5, and up to 16.7 ms at a load near
  35, beside 5.6 to 12.7 ms with no scene in the same runs. `scene-impl` did not build the
  forked form; the quiet figure with a scene is owed with row 220's, and this rule reads it.
- *Timestamps on the laptop's driver* (row 247). They pass the two tests with both writes in
  the frame's own submit: `scene-500k` reads that layout. They pass in the bracket alone: it
  reads the bracket, with the empty frame's floor beside it (decision 5.17). They fail in both:
  no criterion file is written on the laptop and the owner is asked then.
- *The hosted macOS runner's Metal device* (row 188). Argument buffers tier 2 on an Apple GPU
  family: the `gpu` job's Metal step runs `rhi-metal`'s device tests. Otherwise CI builds and
  lints `rhi-metal` and its device tests are the M1's gate alone.
- *The check jobs' medians* (D153). Under ten minutes: `rhi-metal` and `terrain` join a group.
  Over: a small lane splits the group first, outside this plan's count.
- *The desktop's first sitting* (row 169). It names a GPU, which decides who closes the RTX
  3060's half of the carried row of decision 5.3.

**5.21 Artist surfaces are decided after `lighting`, on a file.** `lighting-design` freezes
`SurfaceSample`, which the proposal asks for before the first cooked surface. `cull` builds
material evaluation as a cooked switch of one surface, which is right whether the proposal is
adopted or declined. The spike was to measure the switch against the function table, and a
planner's decision follows (row 97, D153). This rules out adopting the proposal on its argument
alone. What would change it: the spike failing to build a function table under MoltenVK at all,
which answers the question for that backend. None could be built for either backend
(23 December 2026, by hand, before the lane): Slang 2026.20, the pin, lowers a dynamic interface
call to a `switch` in the MSL and in the SPIR-V alike and emits no table. So the dispatch is the
cooked switch, and the spike reads the switch alone: what 16 and 128 surfaces cost the frame and
the pipelines' creation. The decision followed the file (D193): declined as written. On the M1 on
Metal sixteen surfaces cost a frame that draws only the standard one 0.18 to 0.34 ms, over the
0.10 ms fixed before the run. Section 12.5's sentence stands, the switch keeps its one case, and
nothing is carried to milestone 5.

**5.22 D160's one block stays through milestone 3.** On native Metal a block has a fence for each
queue, and every command encoder that uses an image placed in the block waits for it and updates
it (D158). The GPU review of `metal-suite` measured the cost. Two lagging render passes on 8 by 8
placed images that share no bytes read 60.9 to 61.4 ms of GPU time in one block, against 30.6 to
31.2 ms with a block each (D179). The fence costs a frame only where two passes use placed
transients that share no bytes. Those are transients alive together: one that begins after another
has ended takes its bytes wherever they are the lowest that fit, and the two are then ordered
under any layout. No frame of this milestone has the case on Metal. The lit frame's G-buffer
targets and its depth are attachments of one pass and memoryless there (section 12.5; section 1,
"Deferred tile-local lighting"), so its plan makes no block. A frame that draws the G-buffer
without the lighting, as `cull`'s does, places the targets for one pass alone. A test's copy of a
target follows the pass that wrote it under any layout. So `scene-500k` on Metal reads a frame
with no fence in it, and it cannot decide the question D179 left to it. Its header records each
transient's memory and each block's bytes, so the file shows that. A block in the criterion's
frame on Metal would mean the figure may carry the fence's order, which can only lengthen it: a
station that misses the budget in such a file goes to the planner with the record before the miss
is read. The remedy is D160's, a block for each group of transients that share bytes. It is owed
with the first frame in which two passes use placed transients that share no bytes on Metal, by
the lane that declares that frame or a small lane beside it, with the review's layout as its
device test (verification, "On native Metal a block's fence orders", gated at milestone 5). On
Vulkan a block is an allocation and orders nothing. The graph's `alias` call is a barrier for one
image, recorded only where bytes are shared, and the remedy changes none. This rules out a lane
now for a cost no frame of milestones 3 or 4 pays, and a criterion figure read as showing that one
block is free. What would change it: a frame of this milestone on Metal in which two passes use
placed transients that share no bytes. The remedy is then a small lane before `measure-m3`'s
criterion file, six runs with `reviewer-gpu`.

## 6. Text for the coordinator (exact)

Every OLD below occurs exactly once in its file at `3fc0413`, and an OLD or a NEW may span lines.
The same holds at main `4f79c96`, which has branch `no-dozen` merged: that branch took D168 and
changed none of `docs/architecture.md`, `CLAUDE.md` and `docs/verification.md`, so no OLD here
meets a hunk of it. Revision 3.5's entry is therefore D169 and the plan's is D170. Only section 6
cites either number. If another decision is applied first, each moves up by one, and the plan's
is replaced first, D170 and then D169, since the other order merges the two. All of it is
documents, so it may be applied during D165's hold. It is applied at the owner's approval of this
plan, in one step, with the owner's four answers. Where an answer other than the recommended one
changes a text, the change is given beside it.

Revision 3.5 is cut short of the milestone 2 plan's section 8. It carries the rulings of D153 to
D155 that a lane of milestone 3 reads, and milestone 3's own reading. The rest of that list
names a figure or a record that milestone 2's exit produces: the two "measured in milestone 2"
sentences of section 5.3, section 20's sentence on when `rhi-api` freezes and its sentence on
the desktop's sittings, sections 12.2, 12.4 and 19 on what milestone 2 built, and section 22's
paragraph on how milestone 2 exited. Those go out with the exit's record, as the next revision.
Three sentences that wait for no figure are in the cut, because a lane of milestone 3 reads each
and a decision already replaced it: section 3's crash dump (D155), section 22's placing of the
scatter, the cell-plus-offset format and the client binary (D153), and section 14's
block-compressed textures (D170).

### Architecture revision 3.5

Twelve amendments to `docs/architecture.md` and one line of `CLAUDE.md`. Three are new in this
draft: section 3's, section 14's, and the first paragraph that section 22's amendment adds.
`CLAUDE.md` is the owner's file: its line is proposed here and applied only on the owner's
approval. The marker is one unit. The status, section 8.1's "At revision 3.4" and `CLAUDE.md`'s
marker line are applied together or not at all.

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
D155) and how milestone 3's criteria are read (D170). Every section is a decision,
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

**Section 3, errors are values.** Line 124. OLD:

~~~
aborts the process after a crash
dump.
~~~

NEW:

~~~
aborts the process after a text
report (D155).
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
calls `abort`. Tests do not install the hook, so `#[should_panic]` and property-test shrinking
~~~

NEW:

~~~
The engine's binaries install `lactose-app`'s panic hook, which
writes a text report and calls `abort`, and the cooker keeps a hook of its own, since a tool
does not link `lactose-app`; minidumps are decided at milestone 5 (D155). Tests do not install
the hook, so `#[should_panic]` and property-test shrinking
~~~

**Section 12.1, the first sentence.** Line 1055. OLD:

~~~
Thin, explicit, modern, with every claimed common feature verified in the milestone 2 spike.
~~~

NEW:

~~~
Thin, explicit, modern, with every claimed common feature verified by the RHI spike under
MoltenVK and by the native Metal spike before the facade was written, and held on each backend
by `lactose-rhi-api`'s conformance suite (D153, D158).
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
It is the interim path, with KosmicKrisp measured beside it: KosmicKrisp is built on Metal 4,
which needs macOS 26 or later (D154). Native Metal lands in milestone 3 as `lactose-rhi-metal`
and is the client's backend on macOS from then. Both Vulkan drivers stay in the development
Mac's merge gate through milestone 3 (D170).
~~~

For question 4's second option the last sentence reads "KosmicKrisp stays in the development
Mac's merge gate through milestone 3 (D170)." For its third it is left out.

**Section 20, conformance.** Line 1415. OLD:

~~~
RHI conformance runs under lavapipe on Linux CI and
  on a GPU runner nightly.
~~~

NEW:

~~~
RHI conformance runs under lavapipe on Linux CI on every pull
  request. No GPU runner is hosted: hardware runs are the development Mac's at every merge of a
  GPU crate, the Windows laptop's after each such push, and the desktop's at the measurement
  commit (D153). From milestone 3 the Mac's runs include `lactose-rhi-metal` (D170).
~~~

**Section 14, the cooker's formats.** Line 1154. OLD:

~~~
- The cooker emits runtime formats only: cluster-ready mesh pools, block-compressed textures,
  resolved material blocks, compiled shaders, collision, region bundles.
~~~

NEW:

~~~
- The cooker emits runtime formats only: cluster-ready mesh pools, textures, block-compressed
  from milestone 5 and uncompressed until then (D170), resolved material blocks, compiled
  shaders, collision, region bundles.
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

The table's rows 3 and 4 are read with two placings moved (D153). The scatter and the
cell-plus-offset format are milestone 2's, with the minimal renderer, and the GPU scene they
feed is milestone 3's. The client binary is milestone 2's, with a local world, and the networked
client and the server binary are milestone 4's.

Milestone 3's criteria are read as follows (D170). The 500,000 instances are those of one cooked
scene: 450,000 static cooked instances, which reach the GPU scene from IO, and 50,000 rows that
move every tick and reach it through extract and the scatter. The GPU time is the frame's with
no light in the scene: the scatter, the cull, the compaction, the G-buffer's draws and the
lighting pass over an empty light grid, into a 2560 by 1440 offscreen target. It is read on the
device's own clock, on frames submitted one at a time, as the median of sixty frames at each of
three camera stations, two of which draw a triangle count the plan fixes and the result file
records. The same frame under 256 lights is recorded and meets no budget. Metal is
`lactose-rhi-metal` on an Apple M1, held to 4 ms. Vulkan is `lactose-rhi-vulkan` on a discrete
GPU under Windows, held to 2 ms. No RTX 3060-class part was on hand: the figure is an RTX 4070
Laptop GPU's at an 85 W power limit, whose standing against the class was not measured, and the
class's own figure is carried in `docs/verification.md`. The M1's figure is an 8-core part's,
and a 7-core part's is carried with it. The frame under MoltenVK and KosmicKrisp is recorded and
meets no criterion. One indexed indirect draw for each pipeline is counted on the null backend,
and the compacted buffers are compared as multisets with a reference cull on the host. A region
persists when its persistent columns, compared after an unload and a reload through the store,
equal those before, in a recorded session whose region holds each kind of overlay record an
unload writes (D129).
Skinned characters on terrain are 256 characters walking a cooked terrain's collision in a
recorded session, drawn through the skinning pre-pass.
~~~

The paragraph names no triangle count, so question 2's first three options leave it as written.
For its fourth, "with no light in the scene" becomes "with 256 lights in the scene", "over an
empty light grid" becomes "over their grid", and the sentence "The same frame under 256 lights
is recorded and meets no budget." is left out. For question 1's second option the sentence from
"No RTX 3060-class part" reads "No RTX 3060-class part was on hand: the figure is an RTX 4070
Laptop GPU's at an 85 W power limit, held to 1.5 ms in its place." For its third it reads "No
RTX 3060-class part was on hand, and the Vulkan figure waits for one." For its fourth it is left
out, and in section 22's row 3, line 1488, "at most 2 ms GPU on RTX 3060-class and" becomes "at
most 2 ms GPU on an RTX 4070 Laptop GPU at an 85 W power limit and". The sentence on the M1's
figure stands under every answer.

**Section 22.1, crash reporting.** Line 1536. OLD:

~~~
| Crash reporting: minidumps and symbol upload | 2 |
~~~

NEW:

~~~
| Crash reporting: minidumps and symbol upload (D155) | 5 |
~~~

For question 3's fourth option, section 22.1's row "Memory budgets per region, GPU, streaming,
including the baseline-resident cost of overlay diffing | 3 |" becomes "Memory budgets per region,
GPU, streaming, including the baseline-resident cost of overlay diffing: their shape and refusals
by 3, their numbers by 5 | 3 and 5 |".

### Decision entry: revision 3.5

```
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
```

### Decision entry: the plan's rulings

```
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
```

The entry's third bullet follows question 1, its first and second question 2, its thirteenth
question 3 and its fourth question 4. For an answer other than the first, the bullet takes that
option's words from section 9. For question 1's fourth option the entry's last sentence,
"Section 22's row 3 stands as written.", becomes "Section 22's row 3's 'RTX 3060-class', which
revision 3.5 restates as the part read (D169).", and D169's "Replaced" gains "section 22's row
3's 'RTX 3060-class' (D170);" before its last item.

### Verification rows

Row 36's change is anchored on its opening words. The ten new rows are appended to the table
that holds row 263. A new row cites another by its opening words, as the file does. Every other
row of section 2 changes when its lane merges.

~~~
--- the row "Apple M1 lacks 64-bit atomics": replace its gate cell ---
5. Re-gated from 3 (D170): no shader of milestone 3 declares 64-bit atomics, the compaction's counters being 32-bit; the row waits for culling's stage three

--- new row ---
| The classes' own figures for milestone 3's GPU budgets (D170): section 22 holds the GPU-driven path to 2 ms on an RTX 3060-class part and to 4 ms on an M1-class part. No RTX 3060 was on hand, and criterion 2 is closed in result file `scene-500k` on the Windows laptop's RTX 4070 Laptop GPU at an 85 W power limit: 8 GB at about 256 GB/s (a 128-bit bus, by spec pages), against a desktop RTX 3060 12 GB's 170 W and 360 GB/s by third-party spec pages. Which is faster on this frame was not measured, so a pass there does not show the class. Criterion 3 is closed on an M1 with an 8-core GPU and 16 GiB, and the smallest M1 has seven GPU cores and 8 GB. Owed: `scene-500k` on an RTX 3060 or a slower discrete GPU, and on a 7-core M1, by the same command, at the commit of the criterion's files or a later one. The desktop's first sitting says whether its GPU is such a part | 5 |

--- new row ---
| A Metal command buffer's GPU interval with frames in flight (D170): `lactose-rhi-metal` reads a frame's GPU time from the earliest GPU start to the latest GPU end over the frame's command buffers, and milestone 3's criterion on the M1 is read from it. A native Metal sketch on the M1 under macOS 27.2, as steering and in no result file, found that an interval leaves out the time a buffer queued behind another on the same queue or on a second one, leaves out a wait for an event at the buffer's start, includes a wait in its middle, and holds all of a render pass's tile shading: in frames submitted one at a time the first-to-last counter sample at stage boundaries equalled it. With three frames in flight the same frame's interval read 9.67 to 9.74 ms against 5.11 ms one at a time, and the counter samples grew the same way, so a reading taken with frames in flight is about twice the frame. Apple documents none of it. Owed by lane `metal-suite`: the reading gives no figure for a frame whose interval overlaps another submit's; one test times a dispatch and a render pass made to last about 100 ms on the device, and one submits two frames in flight and shows the overlap refused; a criterion file is written only where both pass, from frames submitted one at a time | 3 |

--- new row ---
| Indirect arguments and indices written by the GPU, on Metal (D170): the native Metal spike drew an indexed indirect draw from arguments the host wrote (its item 5). Arguments and indices that a compute pass writes, as the cull's and the compaction's do, were not tried, and its "Not shown" lists an indirect dispatch. On Metal an indirect buffer and an index buffer are arguments of the draw, which Metal makes resident and tracks itself, so no residency call guards them. Owed by lane `metal-suite`: one new output case of the suite, in which a compute pass whose submit is made to lag writes the indirect arguments and the index buffer that an indexed indirect draw reads, passing on Metal and on every Vulkan driver the gate runs; the existing case `dispatch_indirect_reads_its_counts` run on Metal; and, for a buffer the vertex stage reaches by address, the residency call removed, which must fail under Metal shader validation, since the row "Native Metal" found that a readback does not show it | 3 |

--- new row ---
| A compacted index buffer's overflow (D170): each pipeline's buffer has a fixed capacity, and a frame whose survivors exceed it draws what fits and reports the rest. Every slot below the drawn count is written in that frame: a cluster that straddles the capacity writes the triangles that fit, since a slot left unwritten inside the drawn range holds an earlier frame's index, whose entry may name a cluster a departed region freed. Owed by lane `cull`: a test on null and on a device that fills the whole buffer with a canary before the frame and asserts that no drawn slot holds it, that every drawn triangle is in the reference, that drawn plus reported equals the reference's total, and that nothing past the buffer changed; the counter reported through the renderer; the provisional capacity, the reference's count at the heaviest station plus a quarter; and `memory-m3`'s high-water mark for each pipeline on `field-500k`, under which the budgets' decision sets no capacity | 3 |

--- new row ---
| The memory milestone 3 budgets against (D170): the development Mac has 16 GiB, in the two spike result files' headers alone, and no measurement's header records a machine's memory, a GPU's dedicated memory or an Apple GPU's core count at `3fc0413`. The Windows laptop read 15.71 GiB of RAM visible and 8,188 MiB on its RTX 4070 Laptop GPU on 8 December 2026, in no file. No Mac with 8 GB is on hand, so a floor of 8 GB of unified memory holds by accounting and no run shows it. Lane `measure-m3` adds the three fields to the header, `memory-m3` is read against the floor the owner named, and the budgets' decision states the reserve it leaves the system under the Mac's floor | 3 |

--- new row ---
| The M1's Vulkan drivers on the GPU-driven frame (D170): result file `gpu-cost` drew one indirect draw over a compacted buffer under MoltenVK and under KosmicKrisp, and the pinned MoltenVK encodes it as one Metal indirect draw whose arguments the GPU reads when it executes. Not shown under either: indirect arguments and indices that a compute pass wrote, read by a draw; milestone 3's frame at 500,000 instances; the local read in that frame, with the G-buffer out of tile memory under MoltenVK (D154). Lanes `cull` and `lighting` record, for each driver, each device test it cannot run and why, and `scene-500k` its time. A test a driver cannot run is skipped by name under that driver. Lane `metal-suite` records the wall time of the M1's gate for each of its three steps, which no file in the tree holds: the coordinator's merge records put each Vulkan driver's step at about 19 to 26 minutes at milestone 2's last merges, and the Metal step has not run. The list and the times are read when the interim path's retirement is decided | 3 |

--- new row ---
| The power and thermal state behind a GPU figure (D170): the stand-in for milestone 3's discrete GPU is a laptop's, and a laptop's GPU and the M1 both slow under a cap that no frame time names. On 8 December 2026 the laptop's GPU read, idle and on mains under NVIDIA's driver 610.78: a power limit of 85 W, the current ceiling, with a default of 80 W and a range of 5 to 105 W; a maximum graphics clock of 3,105 MHz; a memory clock of 8,001 MHz; Windows' stock Balanced plan; the panel driven by the integrated GPU. That driver prints no enforced limit, and a draw read at idle was the query waking the GPU. The maker's performance mode was not read. Lane `measure-m3` records, on the laptop, before a run, through it and after it: the power limits, the draw, the graphics and memory clocks, the performance state, the reasons the clocks were held, and the temperature; once: the power source, the Windows power mode, the maker's performance mode, whether the integrated GPU drives the panel, and the driver's version; on the M1, before and after: the thermal state and the low-power mode. A workload warms up for ten seconds of frames back to back before it reads. No criterion file is written on battery, or when any sample taken during the run shows a thermal or power cap that was not active at its start. Not known: whether the limit holds over a run, and which mode the maker's tool was in | 3 |

--- new row ---
| The weight of `field-500k` against 4 ms on Metal (D170): no measurement of this engine holds the scene's frame time, and no weight has been measured inside the budget. A native Metal sketch of the plan's first draft, hand-written, on the M1 under load, as steering and in no result file, read frames submitted one at a time at about 5.0 to 5.1 ms with 1,785,648 to 2,250,288 triangles drawn, at 1.76 ms with none drawn, of which the cull was 1.1 ms over 128-byte instance records, and at 7.42 ms with 16 lights in every 16-pixel tile. A straight line between its runs puts 1,000,000 triangles at about 3.3 to 3.6 ms, which is arithmetic and no run. The plan fixes 1,000,000 triangles at each drawing station and holds the weight to a band of 2.0 to 3.6 ms on Metal. The band is read at the first review of lane `scene-design`, by the sketch with the facade's record; at lane `cull` on `lactose-rhi-metal`, where lane `metal-suite` has merged; and at lane `lighting` on the whole frame; never under a Vulkan driver on the M1. A reading outside the band goes to the owner with the frame's time at 500,000, 1,000,000, 1,500,000 and 2,000,000 triangles, and no lane moves the count. Nothing has measured the frame on a discrete GPU, and the laptop's run after lane `cull`'s push reads the same four weights as steering | 3 |

--- new row ---
| The cull chain's barriers (D170): the GPU-driven frame's hazards are of kinds no validator tracks, an index buffer, an indirect buffer and a device address, and of a kind MoltenVK's serial compute encoder and Metal's own tracking order themselves. Seven mutations each remove one barrier: the counters' reset to the cull; the scatter to the cull; the cull to the compaction's indirect dispatch; the compaction to the draw's index fetch; the cull to the indirect draw's arguments; the cull's entry table to the vertex stage, which reads it through an address; the compacted buffers from one frame to the next. Lane `cull` adds them to `tools/xtask/barrier-mutations.py`. Owed: each run with the GPU made to lag, beside its control, under KosmicKrisp on the M1, where those between two dispatches of one pass are expected to fail, and on the laptop's discrete GPU after lane `cull`'s push and at the laptop's session. A mutation that survives is recorded as a survivor and does not show its barrier unneeded, as the row "With the GPU made to lag, a dropped scatter-to-vertex barrier" rules | 3 |

--- new row ---
| The bracket's hand-offs in a criterion's GPU time (D170): `lactose-rhi-vulkan`'s `Timestamps` are read on the M1's drivers with each write in a submit of its own, as the row "GPU timestamps on the M1's drivers" rules, and that reading includes the queue's hand-offs between three submits: result file `gpu-cost`'s `clear` set reads an empty pass at 0.378 ms under MoltenVK and 0.306 ms under KosmicKrisp. Against 2 ms on the laptop's driver the hand-off is unmeasured. Owed before the laptop's session: the two timestamp tests on NVIDIA's driver with both writes inside the work's own submit, and with each in a submit of its own. Where the first passes, criterion 2 is read in it, through an amendment of `lactose-render-graph` that lends a caller its submit's first and last encoder, made by lane `measure-m3`. Otherwise it is read in the bracket, with the empty frame's figure in the same layout recorded beside it. The criterion reads the raw figure either way, and a miss the floor would cover goes to the owner with both | 3 |
~~~

For question 1's third or fourth option the first new row keeps its sentences on the M1 alone:
criterion 2 is then not closed on a stand-in. For question 2's second option the eighth new
row's "fixes 1,000,000 triangles at each drawing station and holds the weight to" becomes "takes
as the weight the largest of four that lane `cull`, or lane `lighting` if lane `metal-suite`
has not merged by then, reads inside". For its third, "1,000,000" becomes "2,000,000" in that
phrase. For question 3's second option the fifth new row's last clause also names a 6 GB card.

### Other text

Decision 5.19's re-gates change `crates/persist/README.md` in two places, line 342 and the list
"Not in this crate yet", where the re-homing pass is named, and `crates/asset/README.md` in
one, the streaming pack writer: "milestone 3" becomes "milestone 5".
`crates/present-api/README.md` says `Decal` reaches the GPU scene at milestone 3: decision 5.8
leaves decals out, and that sentence changes with `lighting-design`. `crates/rhi-api/README.md`
cites the recovery row as "verification row 192" in three places, lines 1072, 1231 and 1612 at
`3fc0413`; the row is 201 there, and `recovery` cites it by its opening words. Branch `no-dozen`
changes that README in one hunk at line 1093, which holds none of the three. Each of these is a
lane's edit or the coordinator's, after the hold.

## 7. The exit

Milestone 3 exits when these have happened, in this order.

1. A measurement commit exists, named as D165 named milestone 2's, and holds lane `budgets-impl`,
   so each file is read under the budgets (D194), and lane `metal-loss`, which changes
   `lactose-rhi-metal`, a measured input (D195). The M1's quiet window has run
   on it, and `scene-500k`, `scene-frame`, `region-cycle` and `memory-m3` are on main for the
   M1. The laptop's session is no part of this exit: what it reads is carried to milestone 5
   (D197).
2. Every queue of section 3 has drained, so section 22's delivers are on main.
3. The `gpu (lavapipe)` job is green on main with the suite's new case. A nightly at or after
   the measurement commit whose `sour` jobs pass has compared criteria 4 and 5(a) equal on three
   platforms. The run ids are in the rows.
4. The owner has approved `budgets`, and the artist-surfaces decision is taken. The second is
   done: declined as written (D193).
5. The coordinator's pass has left every row of `docs/verification.md` whose gate names
   milestone 3 Done or re-gated.
6. A `reviewer` and a `reviewer-gpu` read each criterion of section 1 against its test and its
   file. They report one verdict for each: met; met as restated, naming the decision; met on the
   8-core part, for criterion 3; not read and carried to milestone 5; or not met. Criterion 2 and
   the discrete GPU's halves of criteria 1(b), 1(c) and 5(b) get that one and no other (D197),
   so 1(b), 1(c) and 5(b) each get two verdicts, the M1's half and the carried one. They check
   that each timed file was read from frames submitted one at a time, and that no sample taken
   during its run shows a thermal or power cap that was not active at its start. They re-run
   what they can on the M1.
7. The owner rules on every "not met": another lane, or a restatement recorded in the decisions
   log. A criterion not read is no miss and is not ruled on here (D197). A miss on the stand-in
   is ruled on when it is read, with the figures, the reading's floor among them
   (decisions 5.3 and 5.17). Whether a project review reads the seams at that commit is asked
   then.
8. The owner is asked whether MoltenVK and KosmicKrisp leave the M1's gate, with each driver's
   record, and with what MoltenVK's staying owes, a lane for a `VkDevice` lost under it (D195):
   what each caught, what each skipped, and the gate's wall time for each step, which
   `metal-suite` recorded. The question also says that, until a PC with a GPU runs it, the two
   drivers and CI's lavapipe are the only places `lactose-rhi-vulkan` runs the frame (D197).
9. The planner writes the milestone 4 plan.

## 8. What this plan could not verify

- This plan ran nothing. The one run behind it is the GPU review's sketch: a hand-written Metal
  program on the M1 under load, in no result file. Every other statement about Metal is the
  native Metal spike's file or a decision entry's, and every other figure is a row's.
- That any weight of `field-500k` meets 4 ms on Metal. No weight has been measured inside the
  budget. Decision 5.1's 1,000,000 triangles rest on a straight line between the sketch's runs,
  and the review expects the engine's frame to be heavier than the sketch's.
- Anything of the frame on a discrete GPU. The review's estimate from memory bandwidth is not a
  measurement, and 2 ms may bind before 4 ms does. The first figure is the laptop's run after
  `cull`'s push.
- Where the stand-in stands against an RTX 3060. No ratio is quoted. The desktop card's 170 W,
  its bus and its 360 GB/s, both parts' shader core counts, the stand-in's 128-bit bus and the
  6 GB laptop part are from third-party pages the first review cites. No page of the maker's
  own was found for the laptop part. The stand-in's other figures are the 8 December read of
  the machine, and its 256 GB/s is that read's memory clock on that bus.
- The laptop maker's performance mode. It was not read, and the owner reads it at the session.
  Whether the 85 W limit holds over a run is not known either.
- The M1's GPU core count and its lack of a fan. Both are the GPU review's read of the machine,
  and no file in the tree records either. A 7-core M1 and a Mac with 8 GB are not on hand.
- What a Metal command buffer's GPU interval holds, beyond one build. Apple documents none of
  it, and the sketch measured it on macOS 27.2 alone.
- Whether the laptop's driver passes the timestamp tests with both writes inside one submit,
  and what its hand-off costs if it does not.
- Whether `fullDrawIndexUint32` must be enabled to use an index at or above 2^24 on a device
  whose limit already reports 2^32 less one. It is a reading of the specification, and
  `scene-design` settles it.
- The Metal step's wall time in the M1's gate. Nothing has run it. Each Vulkan driver's step
  takes about 19 to 26 minutes by the coordinator's merge records, which no file in the tree
  holds, and `metal-suite` records all three.
- The run counts. Milestone 2's actual figure is a count of the coordinator's files and not of
  runs, its exit has not run, and those files are outside the repository. The expected 600 is
  that ratio applied to a floor.
- That MoltenVK and KosmicKrisp run milestone 3's frame. Row 15 shows one indirect draw over a
  compacted buffer under both, and a new row holds the rest.
- The work desktop as it now stands. Section 4 lists what the coordinator records before using it.
- Every milestone 2 number of decision 5.20.
- Whether decision 5.7's index, which names a cluster and a vertex within it, is an amendment of
  section 12.4's "over a global vertex pool". `scene-design` says so in its decision entry if it
  is.
- Where parry computes pseudo-normals and whether a cooked mesh can do without them. Decision
  5.12 takes it from row 165's text.
- The line numbers of section 2. Milestone 2's exit pass will move them; the opening words hold.
- Branch `no-dozen` merged at `4f79c96` with a fix round after `3210acf`. Every OLD was checked
  again there, and occurs once.
- The READMEs of `lactose-predict`, `lactose-io`, `lactose-anim` and `lactose-bundle` were read
  at the lines that name milestone 3, not whole. `lactose-rhi-metal` and `lactose-terrain` do not
  exist yet and have no README.
- Whether the rest of the milestone 2 plan's section 8 list is rightly left to the exit. Three
  of its items name no figure: the pinned Slang, the denylist's reach and the minimal renderer.
  The first review held that they contradict nothing milestone 3 reads, and they stay out.

## 9. Questions for the owner

Each stands alone. The first option of each is the plan's recommendation. The laptop's figures
in question 1 are those read on 8 December 2026 (section 4).

```json
{
  "questions": [
    {
      "header": "3060 class",
      "question": "Milestone 3 holds the GPU-driven path to 2 ms on an 'RTX 3060-class' GPU at 1440p, but no RTX 3060 is on hand. The only discrete GPU on hand, the Windows laptop's RTX 4070 Laptop GPU, read on 8 December: an 85 W power limit (range 5 to 105 W), and 8 GB at about 256 GB/s (a 128-bit bus, by spec pages). A desktop RTX 3060 12 GB draws 170 W and has 360 GB/s, by third-party spec pages. So the laptop part has more shader cores, half the power and less memory bandwidth, and nothing has measured which is faster on this frame. The same gap exists on the Apple side: the M1 on hand has an 8-core GPU and 16 GB, and the smallest M1 has 7 cores and 8 GB. Your own desktop's GPU is not recorded anywhere in the repository. How should the plan read 'RTX 3060-class'?",
      "multiSelect": false,
      "options": [
        {
          "label": "Stand-in, class carried (Recommended)",
          "description": "Close the criterion at the full 2 ms on the laptop's RTX 4070, in a file labelled with the part and its 85 W limit. Keep a verification row open at milestone 5 for a run on an RTX 3060 or a slower card, and on a 7-core M1. A pass does not show the class, and a miss comes back to you with the figures. This follows milestone 1, which closed on the M1 with its x86 half carried."
        },
        {
          "label": "Stand-in, tighter budget",
          "description": "Hold the laptop's RTX 4070 to 1.5 ms and call the criterion met for the class. It closes at milestone 3, but on a ratio that nothing measured supports and that the memory-bandwidth figures do not suggest."
        },
        {
          "label": "Wait for a 3060",
          "description": "The criterion stays open until an RTX 3060-class GPU is on hand, for instance in your desktop. Milestone 3 cannot exit before that file exists."
        },
        {
          "label": "Rename the reference part",
          "description": "Amend the architecture to name the RTX 4070 Laptop GPU at an 85 W limit, at 2 ms, as the reference. This replaces the class with the one part on hand, and nothing shows whether that part is slower or faster than the one named today."
        }
      ]
    },
    {
      "header": "GPU budget",
      "question": "The architecture's criterion reads '500k instances through compacted index buffers with one indexed indirect draw per pipeline, at most 2 ms GPU on RTX 3060-class and 4 ms on M1-class at 1440p'. It names no triangle count and no light count. The plan's first draft fixed 2,000,000 drawn triangles. The GPU reviewer then built that frame as a hand-written Metal sketch and ran it on the M1 (8-core GPU) under load. It read about 5.0 to 5.1 ms without lights, 7.4 ms with 16 lights on every pixel, and 1.8 ms with nothing drawn, of which the cull alone is 1.1 ms reading 128-byte records. That is a sketch's figure, not the engine's, and nothing has been measured on a discrete GPU. No weight has been measured inside 4 ms; a straight line between the sketch's runs puts 1,000,000 triangles at about 3.3 to 3.6 ms, and about 0.7 ms lower if the cull reads one 64-byte line for each instance, which the plan asks of the renderer's design; without it the far station sits at the band's top (3.6 ms). What should the 2 ms and 4 ms cover?",
      "multiSelect": false,
      "options": [
        {
          "label": "Unlit, 1,000,000 triangles (Recommended)",
          "description": "The frame without lights, at 1,000,000 drawn triangles a station, fixed now. The same frame with 256 lights is recorded under no budget. The weight is checked on Metal up to three times as the lanes land, and a reading outside 2.0 to 3.6 ms comes back to you with a measured curve."
        },
        {
          "label": "Unlit, weight by band",
          "description": "The frame without lights, with no count fixed now. The cull lane, or the lighting lane if the Metal backend has not merged by then, measures 500,000, 1,000,000, 1,500,000 and 2,000,000 triangles on Metal, and the plan takes the largest that reads at or under 3.6 ms. The 4 ms criterion is then very likely met, and what the milestone proves is the count."
        },
        {
          "label": "Unlit, 2,000,000 triangles",
          "description": "The first draft's weight, kept. On the sketch's evidence it misses 4 ms on the M1 unless the engine's frame is about a fifth faster than the sketch, so expect a restatement at the exit."
        },
        {
          "label": "Lit, 256 lights",
          "description": "The frame lit by 256 lights must fit the budget. It fixes a light count that no document states today. The sketch's lights alone added 2.4 ms at 16 a pixel, so it is likely to miss on the M1 at any weight."
        }
      ]
    },
    {
      "header": "Memory floor",
      "question": "The architecture owes memory budgets per region, for the GPU and for streaming by milestone 3. The plan fixes their shape now and takes their numbers from a measurement before the milestone exits, but a budget needs a ceiling, and no document names the smallest machine the engine must fit. The machines on hand are the M1 with 16 GB, and the laptop with 16 GB of RAM and an 8 GB card. No 8 GB Mac is on hand, so an 8 GB floor for the Mac would hold by adding up measured usage, not by a run. On a PC the RAM and the card are separate floors. Which floor should the budgets be set against?",
      "multiSelect": false,
      "options": [
        {
          "label": "8 GB floor (Recommended)",
          "description": "A Mac with 8 GB of unified memory, the smallest M1, held by accounting. A PC with 16 GB of RAM and an 8 GB card, which are the laptop's own sizes, so a run there shows them. The 6 GB RTX 3060 Laptop GPU is left outside: the desktop RTX 3060 has no part under 8 GB, and no 6 GB card is on hand."
        },
        {
          "label": "6 GB card floor",
          "description": "As the first option, but the card's floor is 6 GB, which takes in the RTX 3060 Laptop GPU. The Mac's floor and the card's then both hold by accounting alone, and the GPU budget is a quarter tighter."
        },
        {
          "label": "16 GB floor",
          "description": "A Mac with 16 GB of unified memory, and a PC with 16 GB of RAM and an 8 GB card. Every floor is a machine on hand, so runs show them all. The smallest M1 is then outside what the engine promises."
        },
        {
          "label": "Numbers at milestone 5",
          "description": "Record usage at milestone 3 and fix the numbers at milestone 5 with the game's content. The budgets' shape and their refusals are still built now. This amends the architecture's table of later decisions."
        }
      ]
    },
    {
      "header": "M1 Vulkan",
      "question": "Once the native Metal backend merges, each merge of a GPU crate would run the device tests three times on the M1, one after another: on Metal, on MoltenVK and on KosmicKrisp. About fourteen such merges are planned. Today each Vulkan driver's step takes about 19 to 26 minutes at a merge, and a merge's whole M1 gate about three hours; the Metal step's time is not known until the Metal lane records it. Both Vulkan drivers are in the M1's gate today for different catches (D154). MoltenVK puts Metal's validators over the Vulkan backend and catches a removed barrier on a pass's local read. KosmicKrisp alone runs GPU-assisted validation there, and it alone catches a removed barrier between two compute dispatches on the M1. Milestone 3's cull is a run of such dispatches. The two are also the only hardware on which an agent can run the Vulkan backend between laptop sessions. Which Vulkan drivers should stay in the M1's gate during milestone 3?",
      "multiSelect": false,
      "options": [
        {
          "label": "Keep both (Recommended)",
          "description": "Metal, MoltenVK and KosmicKrisp at every GPU-crate merge through milestone 3. Whether either leaves is asked at the milestone's exit, with each driver's catches and the gate's measured time."
        },
        {
          "label": "Keep KosmicKrisp only",
          "description": "MoltenVK leaves the gate once the client runs on Metal. The M1 keeps the dispatch-barrier catch and GPU-assisted validation. It loses Metal's validators over the Vulkan backend, the local read's barrier caught by pixels, and the 17 headless swapchain tests, which skip under KosmicKrisp."
        },
        {
          "label": "Metal only",
          "description": "Both Vulkan drivers leave the gate when the Metal window lane merges. The M1 loses everything the second option loses, and also GPU-assisted validation and its only catch of a removed barrier between dispatches, unless the Metal backend is made to encode concurrent dispatches, which nothing decides. The Vulkan backend then reaches hardware only on the laptop and, as steering, on the work desktop."
        }
      ]
    }
  ]
}
```
