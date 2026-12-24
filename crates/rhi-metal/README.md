# lactose-rhi-metal

The native Metal backend of `lactose-rhi-api`: a device made against the contract's required
set on an Apple GPU of the Metal 3 family with tier 2 argument buffers, reporting what it offers
of the optional set, that checks every rule of the contract's "Every backend" column before the
driver call the rule guards, and presents to a `CAMetalLayer` in an AppKit window's view. It
runs on macOS alone; on every other target the crate is empty. Test support: the render crates
may run their tests on a device through it (decision 5.12 of the milestone 2 plan).

| | |
|---|---|
| Tier | backend, `[test_support]` and `[server_denylist]` in `crate-tiers.toml` |
| Determinism boundary | outside; a boundary crate's test may not name it (`cargo xtask boundary`) |
| Unsafe | yes, FFI to the Metal framework (architecture section 21); see `SAFETY.md` |

**Status: implemented.** `crates/rhi-api/README.md` is the contract, and this file states only
what the contract leaves to the backend.

## The public items

| Item | What it is |
|---|---|
| `MetalDevice::new(DeviceRequest)` | A device on the Metal device whose name contains the request's `adapter`, or on the system's default, with a heap and sampler table of the sizes the request asks for. With a surface, made on the main thread, a `CAMetalLayer` made the sublayer of the window's view, which the swapchain presents to, and the present role served by a queue of its own ("The layer's threads", "Queues by role"). `Unsupported` for a surface whose window handle is unavailable or not AppKit's, or given off the main thread, each before any layer is made; where there is no Metal device; for a device without tier 2 argument buffers, the Metal 3 family or an Apple GPU family, each one it lacks named; for a heap or a sampler table of no entries, a heap past 500,000 entries (Apple's limit of textures one tier 2 argument buffer reaches), or a sampler table that with its placeholder passes the device's `maxArgumentBufferSamplerCount`. `NotFound` for an adapter no device's name contains. `ResourceExhausted` where Metal makes no queue, event or argument buffer. A pipeline cache that fails a check starts empty and is no error |
| `MetalDevice::headless(DeviceRequest)` | A device as `new` makes it that presents to a `CAMetalLayer` no view shows, made on any thread: its drawables reach no display, so its swapchain reports no display times, is never empty and never `Stale`. For tests that need a swapchain and no window: the suite's swapchain cases (`tests/conformance.rs`) and this crate's own. `InvalidData` for a request that names a window, which is the caller's error; otherwise `new`'s errors. Shaped as `VulkanDevice::headless` is, so that a harness builds one `DeviceRequest` for either backend; a window in it is refused rather than ignored, so that no test believes it presents to a window it does not |
| `MetalDevice::set_swapchain_copies(&self, bool)`, `MetalDevice::set_acquire_hook(&self, Option<Arc<dyn Fn() + Send + Sync>>)`, `MetalDevice::set_present_hook(..)` | Hidden, under the `swapchain-copies` feature, which `crate-tiers.toml`'s `[dev_only_features]` keeps out of everything that ships: the window tests' switches. The feature adds both copies to a swapchain's image usage, for a readback, and `set_swapchain_copies(false)` takes them out of a swapchain sized after it, as `VulkanDevice::set_swapchain_copies` does. The hooks are a call each acquire makes just before `nextDrawable`, with no lock held, and one each present makes under the present queue's lock before its commits, so that a test holds either where it would wait |
| `MetalDevice::gpu_time(&self, &[TimelinePoint]) -> Result<Option<Duration>>` | The GPU time of a frame (decision 5.17 of the milestone 3 plan): from the earliest GPU start to the latest GPU end (`GPUStartTime`, `GPUEndTime`) over the command buffers of the encoders of the submits that signal the frame's points, or `None` where that interval overlaps the interval of another submit on either queue. Each point names the one submit that signals it, so a frame of several submits is named by a point of each, as the render graph's `last_frame_points` gives them; a frame named by its last submit's point alone reads that submit's time, or `None` where the frame's other submits overlap it. Each submit's head, the command buffer that waits for its waits, is left out. A frame whose encoders recorded no command has no command buffer to read and reads zero. It is read once the frame has ended and before another submit is made, as a criterion's frames are submitted one at a time: a frame read while a submit of it, or another on either queue, is pending or being made is refused (`pending`), since the other's interval is not known; a submit whose queue's event has passed it but which no read has yet seen end is waited for. The device keeps each queue's latest 256 submits seen to end, as their signals and intervals, not their command buffers; a point none of them signals, a host's signal among them, is `NotFound`, as is a frame that began before the end of a submit either queue let go past the 256, since whether that one overlaps it is no longer known. `InvalidData` for a frame of no points; `DeviceLost` after a loss. Metal's interval leaves out a wait for an event at a command buffer's start and the time queued behind another, and counts a wait in its middle; another process's work in the interval is not seen. Each command buffer of the chain adds a floor to the reading ("Records", the floor per encoder) |

`MetalDevice` is a `Device`; its encoders are `Box<dyn Encoder>`. Its sink is sent nothing:
Metal API validation and shader validation write to standard error, where `cargo xtask gpu`
counts every line.


## What the device makes

- **The required set.** The device must offer tier 2 argument buffers (each entry a
  `gpuResourceID`), the Metal 3 family and an Apple GPU family, for framebuffer fetch. The
  reported set is fixed by that: memoryless colour and depth, a memoryless attachment that
  survives a local read, coherent host memory; no multi-draw indirect, no indirect count and
  no 64-bit buffer atomics. The limits are Apple's for every Apple family: eight colour
  attachments, and a viewport extent of 16384 and bounds of -16384 to 16383 in x and y
  (verification row 183, probed by `viewport_at_the_far_bound_draws_in_x_and_in_y`). The
  threadgroups of a dimension are those of the widest workgroup the contract allows there
  whose threads stay below 2^32: 33554431 in x and in y, of a workgroup 128 wide, and
  67108863 in z, of one 64 deep. A grid of 2^32 threads or more in a dimension ran nothing
  on the M1, with no report and no loss; `dispatch_at_the_group_limit_runs_its_last_group_in_each_dimension`
  runs each limit to its last group. `DeviceInfo` names the backend `metal`, the device and
  `Metal 3, Apple family <n>`, its highest.
- **Queues by role.** Three `MTLCommandQueue`s: the graphics role's, the compute role's own
  (`QueuePath::Own`), and the present role's own, which no other role's submit reaches. A
  device with a surface reports the present role `Own` (D153): every Metal command queue can
  draw and present, so the third queue is architecture section 5.1's present queue no other
  thread submits to, and a frame's submits on the graphics queue never wait behind a present
  or its queue's lock, as `lactose-platform`'s
  `a_present_that_holds_its_queue_lets_frame_submits_complete` shows. A device with no
  surface reports it `Shared`, and its third queue takes no submit, since the present role is
  reached through the swapchain alone. A finished target crosses to the present role by the
  timeline wait the contract names, with no ownership transfer, which Metal has none of; each
  block has a fence for each of the three queues. Command buffers of one queue may run at
  once, as far as Apple documents, so a submit chains its command buffers
  with events (`submit.rs`): each encoder's waits for a gate the submit's head signals once
  its timeline waits are met, and for the one before it to end; the last waits for the
  queue's own `MTLSharedEvent` to reach the stamp before its own, then signals it to its
  stamp and the submit's points. The queue's event therefore reaches a stamp once that
  submit and every submit before it on the queue have ended, and what the device counts as
  pending is completion. Submits commit in stamp order under the queue's lock. On the M1
  Metal's own order holds without the chain: with its waits removed, no point of
  verification row 184's layouts was reached early in 90 rounds under either validator mode
  or none, where signalling the point from the host at the commit reached 90 of 90 early,
  and every test of this crate passed. The chain is a guard for a GPU that runs a queue's
  command buffers at once, unverified on the M1, and no test here fails without it.
- **The queues' bound.** Each queue is made with `newCommandQueueWithMaxCommandBufferCount:`
  at 256 command buffers (`COMMAND_BUFFERS_MAX`), four times Metal's default. Metal blocks a
  thread that asks a queue holding that many for one more, as
  `metal_blocks_a_command_buffer_past_the_queues_bound` shows on the M1, so the device asks it
  for none past the bound: it counts each queue's command buffers, an encoder's from its
  first command and a submit's head, and gives a place back when it releases one uncommitted
  or reads that a submit's have all ended. Past 256 an encoder's first command fails the
  encoder with `ResourceExhausted`, which its submit returns, and a submit whose head the
  queue cannot hold is refused with `ResourceExhausted`, before the queue's lock, changing
  nothing. A place comes back once a read of the queue sees the command buffer end, which
  may follow a wait for its submit's point by a moment, so a caller at the bound waits for
  an earlier submit and retries.
- **Memory.** A `Device` buffer is of private storage, an `Upload` or `Readback` buffer of
  shared storage, which the host reads and writes through its contents with no flush.
  `buffer_address` is the buffer's `gpuAddress`. A block is a placement `MTLHeap` of private,
  untracked storage, and an image placed in it a texture at the records' offset; each block
  has an `MTLFence` for each queue, which every command encoder of that queue that uses one
  of its images waits for at its start and updates at its end, since Metal does not track a
  placed image (D158). Across queues the caller's timeline points order a block's uses. An
  image not placed is a texture of private storage, tracked, or of memoryless storage where
  asked for (`TRANSIENT`).
- **The heap and the sampler table** are one tier 2 argument buffer of shared storage: an
  array of `MTLResourceID`, the slots' entries and then the samplers'. A slot holds its
  image's texture, or a two-dimensional view where the image is not one, and an empty slot
  and a free sampler entry the placeholder's. Every sampler is made with
  `supportArgumentBuffers`. A pass binds the argument buffer at buffer index 1 and its push
  bytes, with `setBytes`, at index 0, for a stage whose pipeline reads them.
- **Pipelines** are made from MSL, compiled by Metal at run time as MSL 3.1, or from a
  metallib, each refused as `InvalidData` where Metal refuses it, with every function
  constant given. Each pipeline is made with its reflection, and keeps for each stage whether
  it reads buffer index 0 or 1 (`MTLBinding`'s `isUsed`), so a draw or dispatch binds only
  what its pipeline reads: Metal API validation warns of a binding no stage uses. A compute
  pipeline's workgroup is its module's. Both kinds are made from a descriptor, which names the
  binary archive to look in ("The pipeline cache").
- **Encoders.** One command buffer an encoder, recorded on the caller's thread with no lock
  but one table entry's for each handle. A render or compute pass makes its command encoder
  at its first draw or dispatch, and applies the pass's pipeline, viewport, scissor, push
  bytes and heap at each draw or dispatch where they changed; a render pass with no draw
  makes one at its end only to clear and store an attachment. The copies between two passes
  share one blit encoder. Metal API validation warns of an encoder with no work and of state
  no draw uses, and the gate counts every line, so none is made.
- **Residency.** A pass's `PassReach` becomes `useResource` on its command encoder as it is
  made: each declared buffer read or written, and each declared slot's texture read, at the
  pass's stages; the encoder waits for the fence of each block whose image the pass uses. A
  buffer reached through an address no pass declared is not resident (`SAFETY.md`, the second
  residual). A missing `useResource` is reported by shader validation on the M1 (macOS
  27.2.1), and the gate fails on the report: with a render encoder's call for its declared
  buffers removed, shader validation writes `Invalid load in 'device' or 'constant' address
  space ... executing vertex function` with the buffer `resident:No` in
  `address_is_read_in_a_shader`, in the case of an indexed indirect draw after a lagging
  dispatch, which reads its vertices by address, and in every one of the renderer's 14 device
  tests, whose vertex stage reads the instance buffer the scatter writes; with a compute
  encoder's removed, `Invalid store ... executing compute function` in
  `dispatch_indirect_reads_its_counts` and in all 14 again; with a render encoder's call for
  a declared slot's texture removed, `Texture is not resident or MTLResourceUsage flags
  specified in useResource does not match shader usage of texture` in
  `heap_is_sampled_past_slot_zero`. A readback shows a removal in some tests only, and
  fewer under API validation alone (the render encoder's buffers: 8 of the renderer's 14
  under both, 1 under API validation alone; the textures': none under API validation alone),
  so the report is the evidence, not a readback. Shader validation writes its report as
  Metal completes the command buffer, after the test's own wait for its point, so a process
  hears it only if it outlives that write: the device's last drop commits an empty command
  buffer to each queue it gave work and waits for it (`end_last` in `src/device.rs`), which
  guarantees the write for a test that passes or unwinds, and is load-bearing for this
  evidence. Without it the report was lost in 3 of 6 runs, or printed after the run's
  result. The GPU review of `metal-core` ran before that wait was added, heard no report from
  the same removals, and read D45's premise as failing on macOS 27.2; the wait explains the
  reversal. A test whose failure aborts the process first is evidence by its readback alone:
  the renderer's texture-slot test fails its assertion on an executor's worker, which aborts
  the process (status 134) before the device drops, so the removed texture call fails its
  readback under both validators with no report; with the assertion off, the same run writes
  the report, with every pixel wrong.
- **The local read** is framebuffer fetch: a fragment stage reads the attachment at its index
  as `[[color(n)]]`, and `local_read` records nothing. A draw whose pipeline reads an input
  with no attachment of its index marked is refused (`local-map`), which this backend checks
  though the contract leaves it to null, since framebuffer fetch reads whatever attachment is
  there.
- **Transitions** record nothing: Metal's hazard tracking orders a tracked resource's uses
  on a queue, and the blocks' fences a placed image's. The checks of every backend are made.
- **Timelines** are `MTLSharedEvent`s; a host signal is `setSignaledValue`, a host wait
  `waitUntilSignaledValue:timeoutMS:`, in slices, between which a loss the device has seen ends
  the wait.
- **Indirect draws and dispatches** read one record from the buffer at the offset given; a
  count above one is refused (`capability`), since the device reports no multi-draw
  indirect.
- **Loss** is a value, as the contract's "Device loss" states: the device reads each kept
  command buffer's status as its queue's event passes it, and one that ended in error marks
  the device lost; every call after is `DeviceLost`, but these. A `wait_timeline` after a
  loss returns `true` at once for a point the timeline has reached and `DeviceLost` for any
  other. Reached is the timeline's event's own value, read with no lock held, not the value
  the records know: every value the event holds was given it by a command buffer that ran
  or by a host signal, and a point reached before the loss but not yet folded into the
  records is reached all the same. On the M1 the GPU's watchdog fails a submit whose wait it
  reaches unmet in about five seconds (one held 2 s survives), and the suite's loss cases
  lose the device so (`lose` in `tests/conformance.rs`).
  `the_watchdog_lets_a_submit_held_2_s_complete_and_loses_one_held_for_ever` re-checks both
  at every gate, on each Apple GPU and macOS the Metal step runs on, and holds the loss to
  between 4 and 10 s from the submit: five losses on the M1 under macOS 27.2.1, by hand at
  load averages 58 to 34, took 5.046 to 5.054 s (verification row 201). The device's drop
  after a loss leaks the device, and lets its window go, where a kept command buffer has not
  ended ("Locks", the drop that waits): every live resource in its tables, once for each device
  lost, so a process that recovers by making new devices leaks a full set each time. The leak is
  narrowed no further: what an unended command buffer may reach is any image a heap slot names,
  through the argument buffer's resource IDs, and any buffer through an address in push bytes or
  in another buffer, none of which Metal keeps for the command buffer, so the narrower set is
  the device's live resources again; and a wait for the unended buffers instead would hold the
  drop for the watchdog's five seconds more after each loss. The watchdog fails every buffer
  behind the failed one, and all of them together: 2 and 6 submits behind one that failed 5.04
  to 5.10 s after its commit each ended in error 10.00 to 10.01 s after it (the M1, macOS
  27.2.1).
- **The window is not leaked, and the layer is** (D195). A drop that leaks, after a loss or
  while a panic unwinds, takes the surface out of the device and drops it: the layer leaves
  its view and the window is let go, on the main thread, as where nothing leaks ("The layer's
  threads"), and the drop still waits for nothing. The surface's count of the layer alone is
  kept, leaked with the device, at both places and for every layer: the layer and the
  drawables it pools, for each drop that leaks. The pool is as many as were out at once,
  which `maximumDrawableCount` does not bound ("The swapchain") and the client's four
  presents pending do (`ENCODERS` in `lactose-app-client`), and stays that size while the
  layer lives: a probe at 3840 by 2160 read 102 MB for three, 135 MB for four and 203 MB for
  six (the M1, macOS 27.2.1). An unended command buffer reaches nothing else of the surface:
  - No heap slot names a drawable's image. Its usage is `COLOUR`, with the two copies' under
    the `swapchain-copies` feature, and `write_heap_slot` refuses an image whose usage does not
    hold `SAMPLED`. A command buffer that draws or copies into one was given it as a pass's
    attachment or a copy's image, which Metal retains for it, and the leaked submit counts
    the image too, for good, as it does each image a kept present drew into.
  - A present left unended keeps its drawable until its command buffer has ended, which after
    a loss is the watchdog's five seconds at most, and lets it go then, though the leaked
    submit still counts the command buffer. A drawable does not keep its layer. Neither is in
    Apple's documentation; the M1 shows both (macOS 27.2.1;
    `an_unended_present_keeps_its_drawable_and_not_its_layer`). Nor does Apple say what a
    present does whose layer is gone, or that it is safe, so the drop that leaks keeps the
    layer: the present ends on a live layer no view shows, as `MetalDevice::headless` presents,
    and as `lactose-platform`'s case of a drop while a thread unwinds ends one.

## The pipeline cache

A cache's payload is an `MTLBinaryArchive`: the pipelines the device made or found, compiled, as
Metal serialised them (`src/archive.rs`). A pipeline is looked for in it first, and one it lacks
is compiled and added.

- **The identity** it is sealed under is five parts with a NUL between two: the tag
  `lactose-rhi-metal`, the system's version string (`NSProcessInfo`), the device's name, its
  highest Apple GPU family and its architecture's name (`MTLDevice.architecture`). An archive
  holds code one system's compiler made for one GPU, and Metal does not promise to refuse
  another's. `open_cache` checks the request's bytes, their length, their checksum and then
  their identity, before any of them reach a file or Metal. The system's string follows the
  user's language in an app bundle with localisations, so a change of language there costs one
  cold start; a binary outside a bundle, as the client is now, always gets the English one.
- **Under shader validation there is no archive**: none is made, opened, added to or written.
  Metal can crash as it opens one then, and of one it wrote then the next process finds no
  pipeline (the Metal spike's item 7). Shader validation counts as on unless
  `MTL_SHADER_VALIDATION` is absent, empty or `0` and `METAL_DEVICE_WRAPPER_TYPE`, whose `4`
  and `5` turn it on whatever the first says, is absent, empty, `0` or `1`, both read once as
  the device is made; any other value of either may be on. `pipeline_cache` then gives the
  seal of an empty payload. A caller that stores it over a warm cache loses that cache.
- **The private directory.** Metal opens and writes an archive by a file's name alone, so
  whoever can change the file between the seal's check and Metal's read chooses what Metal
  parses. The files go in the per-user temporary directory, asked of the C library
  (`confstr`, `_CS_DARWIN_USER_TEMP_DIR`) and never of `TMPDIR`, which is the environment's
  to set. `DIRHELPER_USER_DIR_SUFFIX` can still move it to a directory inside that one, which
  the same check covers. It must be a directory and no link, the effective user's, with no
  permission for anyone else; the directories above it are not checked. Where it is not, the
  device is made and keeps no archive for its life, and `pipeline_cache` is an error of kind
  `Io`, so that a caller keeps the cache it has.
- **The copy.** An opened payload is written to a file made new there (`O_CREAT | O_EXCL`), of
  mode 0600, named with the process's id and 64 random bits, and read by Metal from it. The
  copy is removed as soon as the archive is made, before the constructor returns: Metal keeps
  the file open, and found every pipeline of a 6 MB archive with the copy removed, or
  overwritten in place, before the first lookup (M1, macOS 27.2.1; `SAFETY.md`, "The binary
  archive"). So a second device of the process, made while the first lives or after it was
  lost and leaked, has a copy of its own, already gone. A process killed or aborted between
  the two leaves its copy behind, readable by its user alone; the system clears the directory
  in its own time, and no process here removes another's.
- **Hits and misses.** On a device started from an archive (`Loaded`, of a payload that is not
  empty), each pipeline is first asked for with `MTLPipelineOptionFailOnBinaryArchiveMiss`: made,
  its stages are `stage_hits`; refused, they are `stage_misses`, and the pipeline is compiled and
  added. Metal looks for the pipeline's functions and not for the pipeline, so one never added is
  a hit where the archive holds the code of each: a draw of a held vertex stage and no fragment
  stage, say. On any other device nothing is counted, since Metal says nothing.
- **Writing.** Metal does not write an archive that gained nothing since it was last in a file:
  it moves that file to the new name, and fails where it is gone. Nor can Metal be relied on to
  write an archive that was in a file and gained a draw sharing a stage with one it holds.
  Whether it does depends on the code, and on whether a process with no validator had compiled
  that code before (M1, macOS 27.2.1); where it fails, the archive is left empty. So the archive
  looked in is never written. A new one is made of the pipelines this device made or found, their
  code taken from the old, and takes its place once it is written. The device keeps the bytes it
  was given or last wrote, in memory, and gives them back until a pipeline is added, so a cold
  device that has written its cache looks for each pipeline too, and only one not found is added.
  The new archive goes to a second such file, which is read back without following a link (a
  regular file of the user's under one name, of at most 64 MiB) and removed. Before a device
  makes its first pipeline its cache is the seal of an empty payload, which starts another
  `Loaded`, holding nothing.
- **What a write keeps** is what this device made or found, and no more: a pipeline the cache
  held and the device never asked for leaves it then, so a cache does not grow with each edit
  of a shader. Two configurations that share one cache file and each miss a pipeline drop
  each other's at each write. The device keeps the descriptor of each creation for this, a
  destroyed pipeline's and one made twice among them: about 52 KB of memory each on the M1, 3
  MB for the lit renderer's 58, which a device that makes and destroys pipelines without end
  would run out of.
- **What Metal leaves behind.** Each archive it writes leaves a directory on the disk after the
  process has ended, in `com.apple.gpuarchiver` under the per-user cache directory. It grows
  with the archive: 0.3 to 0.8 MB for one of a few pipelines, 2.6 MB for the lit renderer's 58
  (M1, macOS 27.2.1). It is Metal's: no option or order of release was found that has
  Metal remove it or put it elsewhere, and this backend does not touch it. A start that finds
  every pipeline writes nothing and leaves none, and neither does a write that Metal fails.
- **What fails.** Bytes that fail a check, an archive Metal refuses, one given under shader
  validation, and one there is no private directory to open from all start the cache
  `Rejected`, with no message and no error. A pipeline Metal will not add is made all the
  same, and the next process compiles it again. A write that fails is an error of kind `Io`,
  which holds Metal's domain and code and not its text, since that names files under the user's
  directories; it leaves the archive and the kept bytes as they were, and the next call makes
  its archive anew. Past 64 MiB the error is `ResourceExhausted`, naming the size, at every call
  of that device, each of which writes the archive again: the caller keeps the file it has, and
  each start compiles what that file lacks until a device makes fewer pipelines.
- **Against Apple's advice.** `MTLBinaryArchive.h` recommends against updating an archive at run
  time in a shipping app, for what damage, storage and errors kept in it then ask for, and for
  archives filled in development and shipped as an asset. This backend does it all the same:
  nothing else in Metal gives a cache whose hits are known, which the contract counts, and the
  pipelines are the engine's own, made from cooked libraries. Where any of it fails the pipelines
  are compiled from their libraries, through the cache the system keeps for every app, as they
  would be with no archive.

The archive's cost beside the compile, by the lane's probe on the M1: 0.5 to 0.9 ms to open one
of 43 kB, 0.03 to 0.5 ms for a pipeline found, 0.06 ms to add one just made, and as much to add
one again to a new archive, its code taken from the old; 8 to 18 ms to write one of 43 to 54 kB,
0.5 s one of 3.6 MB and 0.8 s one of 6 MB. A write of the lit renderer's 58 pipelines, 3.8 MB,
takes 0.29 to 0.31 s with the new archive's making (three runs, the release build, load average
8).

## The layer's threads

AppKit changes a view on the main thread alone. Core Animation takes a layer's property set on
any thread inside a transaction, but a set on a thread that runs no run loop, as the present
thread does not, opens an implicit transaction that nothing commits, which Core Animation warns
of on standard error as the thread ends: a driver line, which fails a window case (decision
5.10). So every set is made in an explicit `CATransaction` of its own, with actions disabled
(`commit` in `src/surface.rs`); on the main thread it nests in the run loop's. The window
cases on Metal heard no such warning.

| Of the layer | Set | Read |
|---|---|---|
| Its making, as the sublayer of the window's view (`raw-window-metal`'s `Layer::from_ns_view`) | `MetalDevice::new`, on the main thread, which it checks with `pthread_main_np` before the view is read: off it the request is `Unsupported`, with no layer made | — |
| `device`, `pixelFormat` (`BGRA8Unorm`), `colorspace` (sRGB), `maximumDrawableCount` (3), `allowsNextDrawableTimeout` (true) | Once, at the device's making: on the main thread, or for `headless` the caller's | By Core Animation, at each `nextDrawable`; the cap and the colour space by unit tests, from the device's thread |
| `framebufferOnly`, `drawableSize` | `framebufferOnly` true at the making; then both by `create_swapchain` and `resize`, on the thread that holds the swapchain: the main thread for its making in the client, then the present thread | By Core Animation, at each `nextDrawable` |
| `bounds`, `contentsScale` | By `raw-window-metal`'s observer of the view, on the main thread: the view's bounds, and its window's backing scale | By `create_swapchain` and `resize`, on the thread that holds the swapchain: the main thread for its making in the client, then the present thread; inside the transaction that sets the size, for the empty-surface rule alone ("The swapchain"); the extent is the caller's, from `lactose-platform`'s window |
| Its place in the view | Taken out by `removeFromSuperlayer`, on the main thread, as the device's last holder drops: at once where that is the main thread, and otherwise from the main queue (`dispatch`), which runs once the main thread returns to its run loop | — |

A drawable does not keep its layer ("Loss"), but Core Animation keeps one it was given a change
of until the transaction is committed, so the layer's last release, which removes
`raw-window-metal`'s observers, may come after the surface's, up to 4 ms after it in three
drops on the M1, and on another thread, as its drop allows. The surface keeps the window's
`Arc` until the layer has left the view. A device whose drop leaks lets its surface go in the
same way (D195), so the table's last row holds of it too, but its count of the layer is kept:
the layer stays an observer of the view's own layer, which sets its `bounds` and
`contentsScale` on the main thread, until that goes with the window, before its observer, as
`raw-window-metal` allows. `lactose-platform`'s
`a_device_dropped_off_the_main_thread_detaches_its_layer_there` drops the device on another
thread while a main-lane call holds the main thread, and finds the layer in the view until that
call returns and gone after.

## The swapchain

The contract's "The swapchain" over the layer's drawables (`src/swapchain.rs`), on the present
role's queue. A device has one swapchain at a time; a second is refused (`swapchain`).

- **The drawable cap** is three, `maximumDrawableCount`, read back from the layer by
  `the_layer_holds_the_drawable_cap_the_swapchain_reports`, and `image_count` reports it once
  the drawables are sized, zero before. Three is the layer's default and the most it takes: the
  present thread draws into one drawable while one is on the glass and one waits for the next
  refresh. With two, each `nextDrawable` behind a queued present waits for the shown one to be
  replaced, a refresh. On the M1 (macOS 27.2.1) the cap does not bound what the layer vends:
  with drawables taken through `nextDrawable` alone, each presented and kept, or held
  unpresented, on a window and on a layer no view shows, under Metal's validators and with
  none, the layer gave a fourth drawable and more, about 7.7 ms apart, and none was nil.
- **`nextDrawable`** waits for a drawable, and returns nil after about a second with none free,
  since `allowsNextDrawableTimeout` stays true; that is the bound `acquire` states. It was not
  measured: no run here made it wait past 31 ms, held drawables, a minimised, ordered out or
  covered window, and three presents in flight among them. In the window case's 131 presents
  at 60 Hz an acquire took a median 13 ms. A nil is `Acquired::None`, never `Stale`: the layer
  is as it was, and the next `acquire` asks again, with no rebuild.
  `a_nil_drawable_is_none_and_the_next_acquire_gives_an_image` takes the layer's device away,
  which makes `nextDrawable` return nil at once, finds `Acquired::None`, gives the device back
  and finds an image at the next acquire; the timeout's nil is not made on the M1.
- **No lock across it.** `acquire` calls `nextDrawable` with no lock of the device held, and
  takes the records' only after it returns, to record the image's handle.
  `lactose-platform`'s `an_acquire_held_where_it_waits_holds_no_lock_and_the_frame_goes_on`
  holds the present thread at that call with the acquire hook while a main-lane call answers
  and the frame's submits complete on the graphics queue; since the layer cannot be made to
  wait on demand, the hook stands where the wait would.
- **The image** is the drawable's texture under a handle of the device's, the caller's from its
  acquire to its present and at no other time: the present, a `resize` and the swapchain's drop
  forget it, after which a submit that names it is refused (`destroyed`); a destroy of it is
  refused (`swapchain`), and an encoder of another role that names it is refused at its submit
  (`present-queue`). Its usage is a colour attachment alone, the layer `framebufferOnly`, as the
  contract names a swapchain's images; the `swapchain-copies` feature adds both copies and turns
  `framebufferOnly` off, for the window tests' readback.
- **The format** is `Format::Bgra8Unorm`, the layer's `BGRA8Unorm`, and the layer's `colorspace` is
  sRGB (CoreGraphics' `kCGColorSpaceSRGB`, set in `configure` of `src/surface.rs`), so that Core
  Animation matches the bytes a present writes from sRGB to the display's colour space, as MoltenVK
  does for the Vulkan backend's `SRGB_NONLINEAR`. A new layer's colour space is nil, under which the
  bytes would reach a wide-gamut panel unmatched; on the M1 (macOS 27.2.1) the set of `BGRA8Unorm`
  already makes it sRGB, read back before any colour space is set, so the explicit set changes
  nothing there and holds the layer so where a release's default differs. The client's present pass
  copies its lit target, whose bytes the lighting stage wrote through the sRGB transfer function
  (`lactose-renderer`'s `LightHeader::display`), so the image holds sRGB-encoded bytes in a UNORM
  format, as the contract's swapchain image does.
  `the_layer_is_colour_matched_from_srgb` reads the colour space back from a headless layer.
- **Present** is the present role's submit, on the present queue. It walks the records as
  `lactose-rhi-vulkan`'s present does (`Records::release`): once the submit is released it is
  stamped and chained, and under the queue's lock the drawable's presented handler and
  `presentDrawable:` are added to its last command buffer before the commit, which Metal takes
  of both before the commit alone. A submit not released within a second is refused `pending`,
  with nothing submitted and the image still acquired. A point the walk finds undecided is
  waited for on its event, and once reached is folded into the records, as `wait_timeline`
  folds one, so that the next walk finds it decided: a point whose promise has completed is
  decided by its timeline's known value alone.
  `a_present_behind_a_completed_promise_sleeps_until_its_point` holds a present behind such a
  point for 500 ms and finds its thread on the CPU for under 100 ms of it. It returns `Shown` once committed;
  Core Animation shows the drawable once that command buffer has completed.
- **Resize** waits, within a second, for the present queue's event to pass the swapchain's last
  present, so that every command buffer that presents one of its drawables has completed: from
  then the driver no longer reads its images, which are Core Animation's to show and take back,
  and this device's no more. That is enough, because a drawable keeps the size it was vended
  at: a `drawableSize` set later sizes the next drawable alone, never one Core Animation holds.
  Then it gives up the acquired drawable unpresented, and sets `drawableSize` and
  `framebufferOnly`. Past the second it is refused `pending`, changing nothing.
- **An empty surface** is a layer a window shows whose bounds, times its `contentsScale`, are
  under a pixel either way, read inside the transaction that would set the size. A swapchain
  made or resized at one sets nothing, has no images, and is `Stale` from `acquire` until a
  `resize` finds the surface not empty, with no driver call. That is the only `Stale`: a layer
  whose bounds differ from its `drawableSize`, of a window resized, minimised or occluded,
  presents `Shown`, the layer scaling its contents, and a resize follows the platform's report
  of the size.

## The display-time report

The six items the contract's "The display-time report" asks of each backend:

- **The source:** each presented drawable's `presentedTime`, read by a presented handler
  (`addPresentedHandler:`), added to the drawable before its present, which Metal calls on a
  thread of its own once the display has taken the drawable or passed it over. The handler holds
  the swapchain's record and never the drawable, so that no drawable is held past its present: a
  queue of the latest 64 ids and times behind a leaf lock (`src/display.rs`), which
  `display_times` drains. A device made by `headless` answers `false`: nothing displays its
  drawables.
- **The instant:** `presentedTime`, the host time at which the drawable was shown on the glass,
  in seconds of `CLOCK_UPTIME_RAW`, the clock of `mach_absolute_time` and `CACurrentMediaTime`
  and `Instant`'s on macOS. The swapchain pairs the two clocks at its making as
  `lactose-rhi-vulkan` does: the host clock is read between two `Instant`s, again until the two
  are within 10 µs or for 100 reads, and the narrowest read is paired with its bracket's
  midpoint.
- **How late a report may arrive:** in the window runs on the M1 at 60 Hz, a present was shown a
  median 46.5 ms after its call returned, about three refreshes, and reported a median 3.4 to
  3.6 ms after it was shown, at most 78 ms. Past 64 reports undrained the oldest are let go.
- **A present the display never took:** its `presentedTime` is zero, which the backend leaves
  out, so it is never reported; nor is a report that arrives after a greater id was handed out.
  A caller takes a present as displayed once its id or a later one is reported. On the M1 one
  to six of a new layer's first six presents were not reported, in every run, and in 9 of 12
  runs two to four of the last before a resize to another size; every handler of theirs that
  was read was called with a zero. A window that other windows cover wholly has none of its
  presents reported, though each succeeds: 0 of 131 in each of three runs, 8.2 to 8.5 ms
  apart where a visible window's are 16.7 ms apart, and every handler that was read was
  called with a zero.
- **The error against `Instant`:** the pairing's, at most half its bracket, 5 µs where the
  10 µs bound was met; a double's seconds lose under a nanosecond more at any uptime below
  2^23 s, about 97 days; past it the loss doubles with each doubling of the uptime.
- **The bound:** `display_times` makes no driver call and never waits: it drains the record under
  its leaf lock, which a handler holds only to push an entry, and appends in increasing id,
  allocating only while its own buffer or the caller's grows. Its bound is 5 ms, as Vulkan's;
  the longest of the window run's 140 calls took 0.003 ms.

## Locks

`Shared::records` holds every record (`src/records.rs`) and each queue's submits in flight. The
order is: a queue's lock or the heap's, never both and never two queues', the present queue's
among them; then the records'; then one entry's, a handle's in a table or a heap slot's. The
display-time record's lock, the test switches', the surface's and the binary archive's are leaves,
taken under no other and holding none. The surface's is held to count the surface for a
swapchain's life, as it is made, or to take it out of a device that leaks, and across no driver
call: no frame takes it. The archive's is held across the driver calls that use it, since threads
that share an `MTLBinaryArchive` with no lock crash inside Metal under API validation
(`SAFETY.md`, "Objects of one thread at a time"): a pipeline's lookup, its compile and its add,
and the making of a new archive and its serialise. So a device that keeps an archive makes its
pipelines one at a time (48 small compute pipelines on four threads took 254 to 335 ms, and 101 to
117 ms on a device with none, on the M1), and a thread that makes one waits while another writes
the cache; making a pipeline is setup, and no frame records or submits under this lock. A stage's
library is made before it is taken.
Recording takes one entry's lock alone, once for each handle between resets, and never the
records'; the count of a queue's command buffers is an atomic. A queue's lock is held across a
submit's encoding and its commits, a present's `presentDrawable:` among them, and the heap's
across a read of the queues, which reads command buffers' status and drops the submits found
ended, and across a sampler's making. No lock is held across a wait, `nextDrawable` or the
caller's closure, but the present hook of the `swapchain-copies` feature, which a window test
sets to run under the present queue's lock, and neither the records' lock nor an entry's across
a driver call or a read of a command buffer's status: a host write and read lend their range
under the records' lock, copy with none held, and clear the range in a second hold.
`SAFETY.md`, "Locks", lists each lock and the calls that take it.

The drop that waits is the device's last holder's (the device or an encoder): it waits for
each queue's event to pass its last submit, then for each command buffer it keeps to complete,
then commits an empty command buffer to each queue it gave work and waits for that one to
complete, so that every report of shader validation's is written before the device's objects
go and before the process can exit. Metal writes a command buffer's report on the queue's
completion thread after it sets the buffer's status to completed and before it runs the
buffer's completed handlers, and `waitUntilCompleted` returns once those have run; a read of
the queue lets a buffer go as soon as its status reads completed, so a buffer the drop no
longer keeps may still have its report to write. Metal ends a queue's command buffers one at
a time, in the order they were committed, so the empty one's end follows every report of the
queue's. Each is what the M1 shows under both validators (macOS 27.2.1), and none is in
Apple's documentation, which says only that a completed status comes before the completed
handlers (`MTLCommandBuffer.h`): an exit right after a status read completed lost the report
in every run, a wait for the buffer or for one committed after it heard it in every run, and
a later command buffer's wait on one queue returned only after an earlier one's completed
handler, held 300 ms, had returned. After a loss it waits for none of these, since a command
buffer behind the failed one waits for an event nothing signals until the watchdog fails it
too: the drop reads each kept command buffer's status once and returns. Where one has not
ended, it leaks the device, every object of it and its count of the layer, for the life of the
process, since what a command buffer reaches through the heap's argument buffer is the device's
and Metal keeps none of it for the command buffer; the window it lets go ("Loss").

## Tests

Every test that makes a device is ignored by a plain run, which may have no Metal device of the
required set. `cargo xtask gpu`'s Metal step runs every ignored test of the `integration`
binary and then of the library in a process of its own, under Metal API validation and shader
validation together, API validation's canary first and shader validation's second, then the
render graph's and the renderer's device tests on this backend (`tools/xtask/README.md`, "GPU
runs"); it runs none on a device of another set, such as the hosted runners' (verification
row 188), and says so. Shader validation serialises the GPU's work, which hides a dropped
fence or wait, so the readbacks whose writer lags and the GPU time of work of a known length
run a second time under API validation alone (`METAL_API_ALONE` in `tools/xtask`): the
suite's `declared_reader_follows_a_lagging_writer` and
`indirect_draw_reads_indices_and_arguments_a_lagging_dispatch_wrote`, and of
`tests/device.rs` the aliases of one block, the heap slot under a pending frame, the point
signalled after lagging work, `gpu_time_reads_work_of_a_known_length` and
`gpu_time_reads_none_for_a_frame_the_other_queue_overlapped`; and the suite's
`indirect_draw_reads_indices_and_arguments_a_dispatch_of_its_submit_wrote`, whose draw
follows its dispatch in one submit as a frame's cull and draw do, which Metal's tracking of
the indirect and index buffers alone orders. Of the aliases test, API validation alone is
the reliable guard of a dropped wait for a block's fence: under both validators the GPU
review's mutant was caught in 3, 1, 1 and 0 of 8 rounds over four runs, under API
validation alone in 8 of 8. The renderer's cull at each station runs a second time too,
after the renderer's binary's pass: a workgroup-memory race the shader compiler once put in
its MSL is hidden by shader validation (`lactose-renderer`'s README, "The scene's shader
interface"). And what needs a binary archive, which is not made under shader validation, runs
again there: the suite's `sealed_cache_round_trips`,
`cache_corrupt_truncated_or_foreign_starts_empty` and `warm_cache_hits_every_stage`, the four
of `tests/archive.rs` and the two of `src/archive.rs` that have something to show of one, and
the renderer's pipelines made cold and warm.

- `tests/conformance.rs`: every case of `lactose-rhi-api`'s suite, one test each, under the
  capabilities the device reports. The contract cases make their pipelines of the suite's
  MSL stand-ins (`Harness::shader_target`), the output cases theirs of the suite's cooked
  stages. The swapchain's cases present to a layer no window shows (`MetalDevice::headless`),
  which has no display-time source. A case of a check null alone makes, a case that needs a
  SPIR-V module, and the case of compute sharing the graphics queue are skipped and say why,
  as is the case
  of the validators' canaries, whose canaries are Vulkan's. The loss cases lose the device by
  the GPU's watchdog: a submit waits for a point nothing signals, and the harness waits for
  its signal until the device is lost. The case of a draw that reads an input with no
  attachment of its index marked runs under a harness that says the backend renders nothing
  (`RendersNothing`), so that the suite asks for the refusal this backend makes.
- `tests/device.rs`: the device's facts, sent nothing when clean; a request outside what the
  device offers refused (a heap or a sampler table of no entries, a heap past 500,000, a
  sampler table past the device's, an adapter no device has); the suite's cooked `copy` and
  `triangles` stages making their pipelines both as MSL and as metallib, and a metallib that
  does not start with `MTLB` refused; the viewport at its bounds in x and in y (row 183); a
  dispatch at the `compute_groups` limit in each dimension, to its last group; API
  validation's canary, a dispatch of a kernel that reads a buffer at an index no call binds,
  whose abort and assertion the Metal step must hear; shader validation's canary, a read
  past a buffer through an address in push bytes, whose report the Metal step must hear;
  the GPU time of a lone lagging dispatch and of a frame of two submits around a gap the
  host holds, each read between its known length and the host's time, two frames in flight
  read as `None` and a frame alone after them read as a time, a graphics frame a lagging
  compute submit overlaps read as `None` under API validation alone and the two as one
  frame read as a time (under shader validation, which runs the queues one at a time, the
  two read end to end), a frame of no
  points refused and one of no work read as zero, a frame read beside a submit pending on
  either queue refused, and the window of 256 submits on either queue, past which the
  oldest point and a frame that may overlap what was let go are `NotFound`;
  two images placed at one offset of one block, each in turn aliased, cleared, drawn by a
  lagging fragment stage and copied out, in one command buffer and in two, every texel its
  own colour (the blocks' fences alone order them); a write of a heap slot under a pending
  frame that samples it refused, and the frame's every pixel the image it was recorded with;
  and a point signalled after lagging work, by a later submit of no encoders, after a clear
  and a copy, or after a second dispatch, reached only once the work's value can be read
  (verification row 184), which on the M1 holds by Metal's own order with or without the
  chain ("Queues by role"); and the GPU's watchdog, a submit gated 2 s by a host signal
  completing with the device not lost and one gated by nothing lost within 4 to 10 s, its
  time printed (row 201, "Loss").
- `tests/threads.rs`: command buffers released on threads with no autorelease pool, 300
  encoders each dropped, reset or refused at its submit with none submitted (Metal's
  autoreleased counts kept each such buffer for the thread's life, and the 65th blocked); a
  queue held at its bound, whose next encoder and next submit are refused, not blocked, and
  whose submits are taken again once a place comes back; and 2,000 submits from four threads
  on both queues, each waiting for a point of the other queue, none lost.
- `tests/archive.rs`, over the suite's cooked metallibs: a second process, given the first's
  cache, finds every one of its six pipelines (draws into one target, with depth and into two,
  two kernels, and one given a constant) and misses the last with another constant, which a
  third process finds in what the second wrote, each child with `TMPDIR` set to a directory
  others can read; a loaded cache that gains a draw sharing a stage with one it holds, by its
  vertex stage, its colour format or its write mask, and then a second, written each time and
  every pipeline found in it, and a draw with no fragment stage counted as one; a cache with a
  byte flipped, cut short, or sealed under an identity with
  any one of its five parts changed starts `Rejected`, the six pipelines made from their
  metallibs and a dispatch read back; the first 1,000 bytes of an archive, sealed again, which
  Metal refuses, start it `Rejected` too, in a child; four threads that make pipelines while
  another writes the cache over and over, the last cache holding every one; and under shader
  validation, an archive another process wrote not opened, and none written.
- In `src/`: the records' checks and fixed interleavings (`records.rs`), the handle table's
  drops outside its entry lock and a race of its generations on threads (`table.rs`), the
  holders' count (`holders.rs`), the waits' slices (`wait.rs`), the cache's identity, each of
  its parts told from the others, and the values of the two variables that count as shader
  validation on (`cache.rs`), the private directory's and file's owner, mode and kind, with a
  taken name, a link, a directory others can reach and another user's refused, and the bound
  of what is read back (`archive.rs`), a constant's size, the write mask and what a lookup
  asks of Metal (`pipeline.rs`), and a dispatch's limit, an integer clear, a copy's rows and
  the overlap of two regions (`encoder.rs`), and the GPU-time reading's decision over the
  records and each queue's kept intervals (`timing.rs`): a frame's span, each refusal, the
  pending submit on either queue, a submit stamped and not yet kept, the overlap from the
  other queue and the window on both; and on a device, Metal's blocking past a queue's bound,
  a completed submit's command buffers released on a thread with no pool, completed command
  buffers still held taking no place in a queue's bound (`SAFETY.md`, "Committed command
  buffers"), the GPU time of the encoders' command buffers alone, the head left out, a frame
  beside a submit stamped and not kept refused, a lost device's reading refused, and a lost
  device with two submits left unended behind the failed one, whose drop lets its surface go
  at once and whose command buffers, counted past the drop, the watchdog then ends in error,
  the times printed (`device.rs`); the archive's files, one a load and one a write that has
  something to write, each gone once Metal has read or written it, over two devices alive at
  once and a third made after one was lost and leaked, and none made for bytes that fail a
  check, in a directory others can reach or under shader validation; what a cache is sealed
  under, and the reflection of a pipeline found; the archive's lock held at each use of a
  descriptor, which names no archive after a creation or a write, done or failed; a write that
  fails, by its directory or by Metal, after which the next holds every pipeline made or
  found; and an archive's errors, which name no path (`archive.rs`); the display-time record's
  drain, a present the display never took left out, each report once in increasing id, and the
  latest 64 kept (`display.rs`); a window that is not AppKit's, or a request off the main
  thread, refused before any layer is made (`surface.rs`); and on a device, the drawable cap
  read back from the layer, each present submitted on the present queue and none on the
  graphics queue, and an unended present that keeps its drawable and not its layer
  (`swapchain.rs`). The nightly job runs those of `records.rs`, `table.rs`, `holders.rs`,
  `wait.rs`, `timing.rs`, `cache.rs` and `display.rs` under Miri on Linux ("What Miri covers"
  in `SAFETY.md`).
- The window: `lactose-platform`'s `tests/window.rs` runs its swapchain cases on this
  backend's window device too, under Metal's validators, six of them its own: an acquire
  held where `nextDrawable` would wait, which holds no lock; a present that holds its queue,
  beside which the frame's submits complete; the device dropped off the main thread, whose
  layer leaves the view on it; a device lost and made again on its window; and two whose drop
  leaks, keeps the layer and lets the window go, after a loss and while a panic unwinds
  (`crates/platform/README.md`, "Proof").

## Records

The M1 (macOS 27.2.1, Xcode 27.2), by the gate, `cargo xtask gpu --only metal`, at lane
`metal-layer` on 14 December 2026: Metal API validation and shader validation together, every
line on standard error counted.

| Tests | Passed | Skipped | Failed |
|---|---|---|---|
| The suite's 191 cases | 154: 125 contract cases, the 4 loss cases and the 9 swapchain cases on a layer no window shows among them, and 29 output cases | 37: 31 null alone, 2 SPIR-V, 2 a capability not reported (indirect count, creation feedback), compute sharing the graphics queue, the validators' canaries | 0 |
| The device's own 17 | 17 | 0 | 0 |
| The threads' 5 | 5 | 0 | 0 |
| The library's 8 on a device | 8 | 0 | 0 |
| This crate's 8 of `METAL_API_ALONE` again, under API validation alone | 8 | 0 | 0 |
| The render graph's 12 device tests | 12 | 0 | 0 |
| The renderer's 22 device tests | 21 | 1: the frame's GPU time at each station and weight, a measurement run by name | 0 |
| The renderer's cull at each station, of `METAL_API_ALONE`, again under API validation alone | 1 | 0 | 0 |

The case of a dispatch at the `compute_groups` limit dispatches 4,194,304 groups in each
dimension above that, as the suite does on every backend, and says so.

The floor per encoder of `gpu_time` (decision 5.17 asks for it beside a raw reading): one
dispatch of no lag a command buffer, with no validator, median of 15, read 83 us for one,
120 us for 2, 180 us for 4, 381 us for 8, 625 us for 16 and 1.15 ms for 32, against 161 us
for 32 dispatches in one encoder: about 33 us a command buffer of the chain, so a frame of
16 to 32 jobs carries 0.6 to 1.2 ms of its reading as floor (the GPU review of lane
`metal-suite`, `probe_gpu_time_floor_by_encoders`). After the GPU idles the reading grows:
the head's hand-off to the first encoder read 0.39 to 0.69 ms, and a 100 ms dispatch after
300 ms idle read 108 ms; the GPU's clock after idle is the suspected cause.
