# lactose-rhi-metal

The native Metal backend of `lactose-rhi-api`, with no window yet: a device made against the
contract's required set on an Apple GPU of the Metal 3 family with tier 2 argument buffers,
reporting what it offers of the optional set, that checks every rule of the contract's "Every
backend" column before the driver call the rule guards. It runs on macOS alone; on every other
target the crate is empty. Test support: the render crates may run their tests on a device
through it (decision 5.12 of the milestone 2 plan).

| | |
|---|---|
| Tier | backend, `[test_support]` and `[server_denylist]` in `crate-tiers.toml` |
| Determinism boundary | outside; a boundary crate's test may not name it (`cargo xtask boundary`) |
| Unsafe | yes, FFI to the Metal framework (architecture section 21); see `SAFETY.md` |

**Status: implemented without a surface.** Nothing presents: a request with a surface is
refused, and the swapchain is lane `metal-layer`'s. The GPU-time reading is declared and not
built. `crates/rhi-api/README.md` is the contract, and this file states only what the contract
leaves to the backend.

## The public items

| Item | What it is |
|---|---|
| `MetalDevice::new(DeviceRequest)` | A device on the Metal device whose name contains the request's `adapter`, or on the system's default, with a heap and sampler table of the sizes the request asks for. `Unsupported` for a request with a surface; where there is no Metal device; for a device without tier 2 argument buffers, the Metal 3 family or an Apple GPU family, each one it lacks named; for a heap or a sampler table of no entries, a heap past 500,000 entries (Apple's limit of textures one tier 2 argument buffer reaches), or a sampler table that with its placeholder passes the device's `maxArgumentBufferSamplerCount`. `NotFound` for an adapter no device's name contains. `ResourceExhausted` where Metal makes no queue, event or argument buffer. A pipeline cache that fails a check starts empty and is no error |
| `MetalDevice::gpu_time(&self, &[TimelinePoint]) -> Result<Option<Duration>>` | The GPU time of a frame (decision 5.17 of the milestone 3 plan): from the earliest GPU start to the latest GPU end over the command buffers of the submits that signal the frame's points, or `None` where that interval overlaps a command buffer of another submit. **Not built:** its body is `todo!()`, no test reaches it, and the body, with the keeping of each submit's command buffers past its completion that it reads, is lane `metal-suite`'s |

`MetalDevice` is a `Device`; its encoders are `Box<dyn Encoder>`. Its sink is sent nothing:
Metal API validation and shader validation write to standard error, where `cargo xtask gpu`
counts every line.

What lane `metal-layer` adds for a surface, named here and not built: `MetalDevice::new`
taking a request whose `surface` names a window, whose view's `CAMetalLayer` the device
presents to on the present role, which shares the graphics queue; the swapchain of the
contract's "The swapchain" over that layer's drawables, with `acquire`, `present` and
`resize`; and the present thread's rules for the layer, which AppKit changes on the main
thread alone. Until then `Harness::device` with `presents` and every swapchain case get
`Unsupported`.

## What the device makes

- **The required set.** The device must offer tier 2 argument buffers (each entry a
  `gpuResourceID`), the Metal 3 family and an Apple GPU family, for framebuffer fetch. The
  reported set is fixed by that: memoryless colour and depth, a memoryless attachment that
  survives a local read, coherent host memory; no multi-draw indirect, no indirect count and
  no 64-bit buffer atomics. The limits are Apple's for every Apple family: eight colour
  attachments, a viewport extent of 16384 and bounds of -16384 to 16383 in x and y
  (verification row 183, probed by `viewport_at_the_far_bound_draws_in_x_and_in_y`), and
  2^30 threadgroups a dimension, MoltenVK's figure on the M1, since Apple's tables state no
  limit below 2^32 - 1. `DeviceInfo` names the backend `metal`, the device and
  `Metal 3, Apple family <n>`, its highest.
- **Queues by role.** Two `MTLCommandQueue`s: the graphics role's, and the compute role's own
  (`QueuePath::Own`); the present role shares the graphics queue. Command buffers of one
  queue may run at once, so a submit chains its command buffers with events (`submit.rs`):
  each encoder's waits for a gate the submit's head signals once its timeline waits are met,
  and for the one before it to end; the last waits for the queue's own `MTLSharedEvent` to
  reach the stamp before its own, then signals it to its stamp and the submit's points. The
  queue's event therefore reaches a stamp once that submit and every submit before it on the
  queue have ended, and what the device counts as pending is completion. Submits commit in
  stamp order under the queue's lock.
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
  pipeline's workgroup is its module's.
- **Encoders.** One command buffer an encoder, recorded on the caller's thread with no lock
  but one table entry's for each handle. A render or compute pass makes its command encoder
  at its first draw or dispatch, and applies the pass's pipeline, viewport, scissor, push
  bytes and heap at each draw or dispatch where they changed; a render pass with no draw
  makes one at its end only to clear and store an attachment. The copies between two passes
  share one blit encoder. Metal API validation warns of an encoder with no work and of state no draw
  uses, and the gate counts every line, so none is made.
- **Residency.** A pass's `PassReach` becomes `useResource` on its command encoder as it is
  made: each declared buffer read or written, and each declared slot's texture read, at the
  pass's stages; the encoder waits for the fence of each block whose image the pass uses. A
  buffer reached through an address no pass declared is not resident (`SAFETY.md`, the second
  residual).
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
- **Loss** is a value: the device reads each kept command buffer's status as its queue's
  event passes it, and one that ended in error marks the device lost; every call after is
  `DeviceLost`.

## Locks

`Shared::records` holds every record (`src/records.rs`). The order is: a queue's lock or the
heap's, never both and never two queues'; then the records'; then one entry's, a handle's in a
table or a heap slot's. Recording takes one entry's lock alone, once for each handle between
resets, and never the records'. No lock is held across a wait or the caller's closure: a host
write and read lend their range under the records' lock, copy with none held, and clear the
range in a second hold.

The drop that waits is the device's last holder's (the device or an encoder): it waits for
each queue's event to pass its last submit, then for each command buffer it keeps to complete,
so that shader validation's reports, which Metal writes as a command buffer completes, are
written before the device's objects go.

## Tests

Every test that makes a device is ignored by a plain run, which may have no Metal device of the
required set. `cargo xtask gpu`'s Metal step runs every ignored test of the `integration`
binary in a process of its own, under Metal API validation and shader validation together,
shader validation's canary first (`tools/xtask/README.md`, "GPU runs"); it runs none on a
device of another set, such as the hosted runners' (verification row 188), and says so.

- `tests/conformance.rs`: every case of `lactose-rhi-api`'s suite, one test each, under the
  capabilities the device reports. The contract cases make their pipelines of the suite's
  MSL stand-ins (`Harness::shader_target`). A case of a check null alone makes, a case that
  needs a device loss, a window or a SPIR-V module, and the case of compute sharing the
  graphics queue are skipped and say why. The output cases say they skipped: their shaders
  cooked for Metal and their readbacks are lane `metal-suite`'s.
- `tests/device.rs`: the device's facts, sent nothing when clean; a request outside what the
  device offers refused (a heap or a sampler table of no entries, a heap past 500,000, a
  sampler table past the device's, an adapter no device has); the suite's cooked `copy` and
  `triangles` stages making their pipelines both as MSL and as metallib; the viewport at its
  bounds in x and in y (row 183); and shader validation's canary, a read past a buffer
  through an address in push bytes, whose report the Metal step must hear.
- In `src/`: the records' checks and fixed interleavings (`records.rs`), the handle table's
  drops outside its entry lock and a race of its generations on threads (`table.rs`), the
  holders' count (`holders.rs`), the waits' slices (`wait.rs`), a constant's size, the write
  mask and the cache's seal (`pipeline.rs`), and a dispatch's limit, an integer clear, a
  copy's rows and the overlap of two regions (`encoder.rs`). Nightly runs these under Miri
  ("What Miri covers" in `SAFETY.md`).

## Records

The M1 (macOS 27.2.1, Xcode 27.2), by `cargo xtask gpu --driver system --only metal` and by
the gate, `cargo xtask gpu`, alike: Metal API validation and shader validation together,
every line on standard error counted.

| Tests | Passed | Skipped | Failed |
|---|---|---|---|
| The suite's 186 cases | 111 contract cases | 75: 31 null alone, 28 output cases, 9 no window, 4 no loss, 2 SPIR-V, compute sharing the graphics queue | 0 |
| The device's own 5 | 5 | 0 | 0 |

The case of a dispatch at the `compute_groups` limit dispatches 4,194,304 groups in each
dimension above that, as the suite does on every backend, and says so.
