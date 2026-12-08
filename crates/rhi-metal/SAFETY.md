# Unsafe in lactose-rhi-metal

Every `unsafe` block carries a `// SAFETY:` comment. This file states the invariants those
comments rely on. Architecture section 21 lists the reason for unsafe here: FFI to the Metal
framework, through `objc2-metal` 0.2.2 under `objc2` 0.5.3, whose driver calls that take a
pointer, an index or a count are `unsafe fn`, and two libdispatch calls the binding does not
declare. No `unsafe` of this crate is anything else: it has no `unsafe` data structure, its
unit tests have no `unsafe`, and its integration tests forbid it. On every target but macOS
the crate is empty and forbids `unsafe`.

The methods of `MetalDevice` and its encoders are safe, and their callers forbid `unsafe`, so
no call they make may reach undefined behaviour through this crate's code. Each driver call is
reached only after the checks of the contract's "Every backend" column that guard it
(`crates/rhi-api/README.md`, "The rules"), made against the records (`src/records.rs`) as
rhi-null makes them. Three residuals are accepted (D158, D167) and are not this crate's to
close:

1. **The "Null alone" column.** A breach of a clause that column lists reaches the driver
   unchecked, but one: a draw that reads an input with no attachment of its index marked
   (`local-map`) is refused here too, since framebuffer fetch reads whatever attachment is
   at the index. A state has no counterpart in Metal: a transition records nothing, Metal's
   hazard tracking orders the uses of a tracked resource between the command encoders of one
   queue, and an image placed in a block, which is untracked, is ordered on its queue by the
   block's fence (D158). So a use in another state than the one recorded, a missing local
   read and a read of undefined contents give a wrong value, not a fault. Across queues only
   the caller's waits order a use; a use with no wait (`no-qfot`) races the other queue's,
   and what that gives is a wrong value or a torn image. rhi-null refuses each in every
   consumer's tests. On the M1, `cargo xtask gpu` runs every device test under Metal API
   validation and shader validation together, and fails on any line either writes; neither
   is a hazard checker, no canary shows a race between passes reported by either, and this
   crate claims no hazard proof. For those uses rhi-null is the check.
2. **A shader's code, and what a shader reaches through data alone.** An MSL source is
   compiled by Metal at run time and a metallib loaded by it, each refused as a value where
   Metal refuses it; the code is the cook's and is trusted. An address, a slot or sampler
   index in push bytes or a buffer, an indirect record's contents or a dispatch's counts may
   read or write past a resource, reach a buffer no pass declared, which is not resident
   (`useResource` is called for the declared ones alone), or race a host access. Metal shader
   validation reports such an access in tests: the Metal step of `cargo xtask gpu` runs
   `canary_metal_shader_validation_reports_a_read_past_a_buffer` first, a dispatch whose
   address in push bytes reads 4 bytes from offset 256 of a 258-byte buffer, and fails
   where the report `Invalid load in 'device' or 'constant' address space` is not heard.
   Shader validation writes its report once the command buffer completes, after the queue's
   event has passed it, so the device's last holder waits for each command buffer it keeps
   to complete before it lets go (`Shared::let_go`).
3. **A pipeline cache's payload.** This backend leaves a cache's payload empty and hands
   Metal no bytes of it: the seal and the identity are checked, and the payload is not read
   (D167). The third residual therefore reaches no driver call of this crate yet. The binary
   archive (verification row 263) is lane `metal-archive`'s; when it loads one from a file,
   the bytes Metal is given are this residual, and the guard is the caller's duty the
   contract names (`crates/rhi-api/README.md`, "The pipeline cache").

## The sites, by kind

### Shared objects (`raw.rs`)

- `Shareable` is an `unsafe trait`, implemented for the protocols Apple's "Metal objects and
  thread safety" lists as safe to use from several threads at once, with no external lock:
  the device, the command queue, buffers, textures, heaps, sampler states, render, compute
  and depth-stencil states, events, fences, shared events, libraries and functions. `Mtl<T>`
  is `Send` and `Sync` for those alone; every count of one is atomic.
- `retain` adds a count to a live object a reference borrows; `MTLCreateSystemDefaultDevice`
  and `MTLCopyAllDevices` return +1, which `Retained::from_raw` takes over once.

### Objects of one thread at a time (`raw.rs`, `encoder.rs`, `submit.rs`)

- A command buffer, a command encoder and a render pass's descriptor are `Owned`, which is
  `Send` and not `Sync`: Apple lets one move between threads while one thread at a time uses
  it. Each is reached through `&mut` of the encoder that made it, or under the queue's lock
  at a submit, never from two threads at once.

### Committed command buffers (`raw.rs`, `submit.rs`, `device.rs`)

- A committed command buffer is `Committed`, `Send`: it is encoded no more, and the backend
  reads its `status` and its error alone, properties Metal sets from its completion thread
  and that a completion handler, which runs on any thread, reads.
- The device's last holder calls `waitUntilCompleted` on each command buffer it still keeps,
  committed, after waiting for each queue's event; the wait blocks that thread alone.

### Events (`raw.rs`, `device.rs`)

- `signaledValue` is read, and `waitUntilSignaledValue:timeoutMS:` called, on an event a
  count keeps alive; a wait blocks the calling thread alone, for the bound it is given.
- `setSignaledValue` is called on a new event before any submit or wait has seen it, and as a
  host signal whose value the records have checked grows past every value the timeline was
  signalled to and is below every pending promise (`timeline`).

### The heap and the sampler table (`heap.rs`, `device.rs`)

- The heap is a tier 2 argument buffer of shared storage, an array of `MTLResourceID`
  entries, the slots' and then the samplers'. `Heap::write` writes one entry at an index
  inside it. `write_slot` and `write_sampler` are `unsafe fn`: the caller holds the device's
  heap lock, which serialises every write of the buffer, the texture or sampler written lives
  until its entry is written again and no submit that may read it is pending, and the
  records refused a write of a slot a pending submit declares (`uuwp-used`). A sampler's
  entry is written back to the placeholder's only once every submit made before its destroy
  has completed, and its sampler retired then.
- Every sampler is made with `supportArgumentBuffers`, so its `gpuResourceID` may be written.
  The placeholder texture and sampler, written into every empty entry at the device's making
  before any submit, live as long as the device.
- A texture descriptor's sizes, mips and layers are counts above zero within the device's
  limits, which `check_image` checked for a caller's image.

### Objects and their memory (`device.rs`)

- A buffer's host write and read copy through `contents()` of a buffer of shared storage,
  host memory of its length for its life, inside a range the caller bounded by its size,
  while the records hold that range as a host access no other overlaps (`host-overlap`), and
  after they refused a pending submit that writes the buffer (`pending`). No reference into
  the contents outlives a copy.
- An image placed in a block is made by `newTextureWithDescriptor:offset:` with a private,
  untracked descriptor, as the placement heap is, at an offset the records placed inside the
  block with the texture's size and alignment. A view is made of a live texture, of a format
  the view's description allows, over ranges inside it.
- An object is released in the drop of its last count: a table's entry, and an encoder's
  `Arc` for each object it recorded, kept until its submit is seen complete. A destroy while a
  submit that names the object is pending is refused (`pending`), so the GPU is done with
  each object before its release.

### Pipelines (`pipeline.rs`)

- A metallib's bytes are copied by `dispatch_data_create`, given a null queue and
  destructor, and the data object is handed to `newLibraryWithData:error:` through
  `msg_send_id!`, which the binding does not declare, then released once.
- The render and compute pipeline states are made through `msg_send_id!` with a reflection
  out-parameter, which the binding types too narrowly: the descriptor or function and the
  options are live through the call, the reflection is written back as an owned object or
  none, and an error is returned as one. Each `MTLBinding` getter is called on a binding the
  reflection's array holds alive.
- A function constant's value points at a value of its type's size, and its index is the
  constant's own.
- An attachment's descriptor is taken at an index below the device's eight colour
  attachments, checked first.

### Recording (`encoder.rs`)

- Each command is recorded after the checks its rules name, in the scope it needs (a render
  encoder inside a render pass, with a pipeline of the pass's formats bound; a compute
  encoder inside a compute pass, with a pipeline bound; a blit encoder outside a pass), with
  every resource it names held by the encoder and every range inside its resource.
- `setBytes` is given the pass's push bytes, at most `PUSH_BYTES_MAX`, live for the call;
  `setBuffer` the heap's argument buffer, which lives as long as the device. They are set
  for a stage only where the pipeline's reflection reads them.
- An indexed draw reads indices the checks bounded inside the index buffer; an indirect draw
  or dispatch reads one record inside its buffer at an offset of the alignment Metal asks. What
  the records hold is the second residual.
- A copy's regions are inside both resources, and two regions of one copy do not write one
  byte or texel twice.

## What Miri covers

Nightly runs the crate's unit tests under Miri: the records' fixed interleavings and their
checks, the handle table's drops outside its entry lock and a race of its generations on
threads, the holders' count on threads, through its weak memory, the waits' slices, and the
helpers of `pipeline.rs` and `encoder.rs` that call no driver. Those are this crate's state that has no driver in it. Miri cannot load Metal,
so nothing that reaches `objc2` runs under it: `Mtl`, `Owned`, `Committed`, the heap's writes,
the host copies and the encoders. Those run on the M1 in `cargo xtask gpu`, under Metal API
validation and shader validation, where a data race between two of this crate's threads is
seen only if a validator or a test's assertion meets it.
