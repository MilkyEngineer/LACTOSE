# Unsafe in lactose-rhi-metal

Every `unsafe` block carries a `// SAFETY:` comment. This file states the invariants those
comments rely on. Architecture section 21 lists the reason for unsafe here: FFI to the Metal
framework, through `objc2-metal` 0.2.2 under `objc2` 0.5.3, whose driver calls that take a
pointer, an index or a count are `unsafe fn`, and two libdispatch calls the binding does not
declare; and FFI to Core Animation and AppKit for the window's layer, through
`objc2-quartz-core` 0.2.2 and `raw-window-metal` 1.0.0, with two calls of the C library
(`pthread_main_np`, `clock_gettime`), and to CoreGraphics for the layer's colour space, which
the binding does not declare; and, for the pipeline cache Metal keeps in a binary archive, two
getters and a constructor of Foundation through `objc2-foundation` 0.2.2 (`NSProcessInfo`,
`NSURL`) and two more calls of the C library (`confstr`, `geteuid`). No `unsafe` of this crate
is anything else: it has no `unsafe` data structure, its unit tests have none but driver calls
of these kinds and a stand-in window's (`surface.rs`: a handle no call dereferences, lent as a
`WindowHandle` and refused before any use, and the `Send` and `Sync` of the type that holds
it), and its integration tests forbid it. On every target but macOS the crate is empty and
forbids `unsafe`.

The methods of `MetalDevice` and its encoders are safe, and their callers forbid `unsafe`, so
no call they make may reach undefined behaviour through this crate's code. Each driver call is
reached only after the checks of the contract's "Every backend" column that guard it
(`crates/rhi-api/README.md`, "The rules"), made against the records (`src/records.rs`) as
rhi-null makes them. Three residuals are accepted (D158, D167) and are not this crate's to
close; the layer and the swapchain add none, since every call they make on a caller's behalf
is checked first (the README's "The swapchain"):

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
   Metal writes that report on the queue's completion thread after it sets the command
   buffer's status to completed, which a read of the queue may act on first by letting the
   buffer go, and it ends a queue's command buffers one at a time in commit order. So the
   device's last holder waits for each command buffer it keeps to complete, then commits an
   empty one to each queue it gave work and waits for that one to complete, before it lets
   go (`Shared::let_go`, `Shared::end_last`; the README's "Locks" gives what the M1 shows of
   that order, which Apple does not document).
3. **A pipeline cache's payload.** Once a request's bytes pass the seal's checks and hold this
   device's identity, their payload is handed to Metal as a binary archive
   (`newBinaryArchiveWithDescriptor:error:`), from the private file of "The binary archive"
   below. Metal's parse does not hold against damaged bytes: of files with 4 KiB of their GPU
   code inverted, the Metal spike saw a segmentation fault and a bus error
   (`docs/results/spike-metal-apple-m1-2026-11-17.md`, item 7). The checksum and the identity are
   no secret, so bytes framed by hand under them reach that parse; what keeps them out is the
   caller's duty the contract names, a file only the user can write (`crates/rhi-api/README.md`,
   "The pipeline cache"; verification row 256).

Beside these, Metal leaves files this crate does not remove: each binary archive it serialises
leaves a directory that grows with it (0.3 to 0.8 MB for one of a few pipelines, 2.6 MB for the
lit renderer's 58), with the pipelines' compiled code, in
`com.apple.gpuarchiver` under the per-user cache directory, after the process has ended ("The
binary archive").

## The sites, by kind

### Shared objects (`raw.rs`)

- `Shareable` is an `unsafe trait`, implemented for the protocols the backend uses from
  several threads at once with no external lock. `Mtl<T>` is `Send` and `Sync` for those
  alone; every count of one is atomic. The SDK's headers (macOS 27.2 SDK, `Metal.framework`)
  mark `NS_SWIFT_SENDABLE` the protocols `MTLDevice` (`MTLDevice.h`), `MTLCommandQueue`,
  `MTLEvent`, which `MTLSharedEvent` extends, `MTLFence`, `MTLLibrary`, `MTLFunction`
  (`MTLLibrary.h`), `MTLSamplerState`, `MTLRenderPipelineState`, `MTLComputePipelineState`
  and `MTLDepthStencilState`.
- `MTLBuffer`, `MTLTexture` and `MTLHeap` carry no mark, and are argued by the calls made on
  them once shared. On a buffer: `contents`, `gpuAddress` and `gpuResourceID`, properties
  fixed at its making, and the host copies through `contents` the records keep apart ("Objects
  and their memory"). On a texture: `gpuResourceID`, and
  `newTextureViewWithPixelFormat:textureType:levels:slices:`, which makes a new object and
  leaves the texture as it was. On a heap, which is a placement heap, untracked:
  `newTextureWithDescriptor:offset:`, at an offset the records placed under their lock, so two
  calls at once make textures over disjoint ranges. A placement heap keeps no allocation of
  its own to update, which is the argument; Apple's documentation states no lock for it
  either way, and no test shows a race of two such calls. Every other call on one of the three
  is made before it is shared, or by an encoder, as an argument.
- `retain` adds a count to a live object a reference borrows; `MTLCreateSystemDefaultDevice`
  and `MTLCopyAllDevices` return +1, which `Retained::from_raw` takes over once.

### Objects of one thread at a time (`raw.rs`, `encoder.rs`, `submit.rs`)

- A command buffer, a command encoder and a render pass's descriptor are `Owned`, which is
  `Send` and not `Sync`: Apple lets one move between threads while one thread at a time uses
  it. Each is reached through `&mut` of the encoder that made it, or under the queue's lock
  at a submit, never from two threads at once.
- The pipeline cache's `MTLBinaryArchive` is `Owned` too. The SDK (macOS 27.2,
  `MTLBinaryArchive.h`) neither marks the protocol `NS_SWIFT_SENDABLE` nor says that threads
  may use one at once, and ties it to no thread. Used so with no lock, by four threads that
  looked in it, compiled and added while a fifth serialised it, it ended in a segmentation
  fault inside Metal under API validation, in each of four runs by hand (the M1, macOS
  27.2.1). So every call that uses it is made under its lock (`Archive::held`, `archive.rs`):
  a creation's lookup and add, and the making of a new archive from it, on whichever thread
  makes the call. A pipeline state keeps no count of the archive it was found in.
- A pipeline's descriptor (`MTLRenderPipelineDescriptor`, `MTLComputePipelineDescriptor`) is
  `Owned` too, neither class being marked `NS_SWIFT_SENDABLE`, and is used by another thread than
  the one that made it: a write adds every kept one to its new archive. The creation fills it and
  gives it to the cache by value (`Cache::pipeline`), with nothing of its own that uses it left:
  the pool it was filled in has drained. Where the device keeps an archive, every use from there
  is under the archive's lock, by the creation and by any later write, and the lock's hold orders
  the one before the other. One that is not kept, and any on a device that keeps no archive, stays
  with the creation's thread, which drops it with no lock held. What it
  names is the shared functions, and the archive only while a call looks in it: it names none as
  the lock is given up, whether the creation or the write did what it was for or failed
  (`a_descriptor_is_used_under_the_lock_and_names_no_archive_after`), so no old archive lives
  through a kept descriptor. A write changes a descriptor whose pipeline another thread may be
  drawing with, under no lock of the archive's: the pipeline state keeps no count of its
  descriptor, so nothing reads it there (by its retain count, for a draw's and a kernel's, with
  and without API validation, on the M1, macOS 27.2.1).

### Committed command buffers (`raw.rs`, `submit.rs`, `device.rs`)

- A committed command buffer is `Committed`, `Send`: it is encoded no more, and the backend
  reads its `status`, its `error`, and its `GPUStartTime` and `GPUEndTime` alone, properties
  Metal sets from its completion thread, which `MTLCommandBuffer.h` declares atomic
  (`@property (readonly) MTLCommandBufferStatus status;`, `@property (nullable, readonly)
  NSError *error;` and `@property (readonly) CFTimeInterval GPUStartTime;`, `GPUEndTime`
  alike, with no `nonatomic`). `read_queue` reads them outside the records' lock, on counts
  it took under it, and the two times (`span`) only of a submit whose every command buffer
  read ended. Apple documents no order between a buffer's status and its times; on the M1
  none read zero, and none an end before its start, once its status read ended, in 4
  threads' 5,000 blits each (the concurrency review's probe P1) and in 170 readings of
  `gpu_time` (the GPU review's). A buffer whose `GPUEndTime` reads zero, which
  `MTLCommandBuffer.h` gives before its completion, is left out as unread. What
  `MetalDevice::gpu_time` reads is the numbers so kept (`Timed`), never a command buffer let
  go.
- `MetalDevice::gpu_time` calls `waitUntilCompleted` on the command buffers of a submit
  whose queue's event has passed it but which no read has yet seen end: committed, past
  their last command, so the wait returns once Metal's completion thread has run; it holds
  no lock and blocks the calling thread alone, and the clones it waits on are dropped before
  the second reading.
- The count of a queue's live command buffers (`Shared::live`) is given back once a read of
  the queue has seen a submit's buffers end and dropped its own counts of them, while
  another read, of the same queue or of `gpu_time`, may still hold counts of the same
  buffers. That is sound while a completed buffer still held takes no place in Metal's bound
  on a queue's command buffers, which Apple does not document: on the M1, 256 command
  buffers committed, completed and held, one more `commandBuffer` returns at once (the
  concurrency review's probe P2), which
  `completed_command_buffers_still_held_take_no_place_in_the_queues_bound` keeps asserting.
- A command encoder's `useResource` does not retain the resource (`MTLRenderCommandEncoder.h`,
  `MTLComputeCommandEncoder.h`), so a submit keeps with its committed command buffers an
  `Arc` of every buffer, image and pipeline its encoders recorded, and its gates and point
  events (`Flight`), until each of its command buffers has ended. A destroy after a loss,
  which no `pending` check refuses, releases the table's count alone.
- The device's last holder calls `waitUntilCompleted` on each command buffer it still keeps,
  committed, after waiting for each queue's event; the wait blocks that thread alone. It then
  commits an empty command buffer to each queue it gave work and waits for it (`end_last`),
  so that every buffer committed before has ended with shader validation's report of it
  written before the process can exit: the report is written at a buffer's completion, after
  a test's own wait for its point, and without this wait it was lost in 3 of 6 runs (the GPU
  review's `nodrain` mutant). It is load-bearing for the gate's evidence of residency
  (`README.md`, "Residency"). After a
  loss it waits for neither: it reads each kept command buffer's status, and where one has
  not ended it leaks the device (`mem::forget` of one count), so that the heap's argument
  buffer, its placeholder, the samplers and the queues, which a command buffer still on the
  GPU may reach and Metal keeps none of for it, live for the process. A drop while a panic
  unwinds with a submit pending leaks it too. Each takes the surface out and drops it, so that
  the window is let go, and leaks its count of the layer (D195): no heap slot names a drawable's
  image, whose usage never holds `SAMPLED`; one a command buffer draws or copies into it was
  given, so Metal retains the image for it, and the leaked submit counts it too; and a present's
  command buffer keeps its drawable until it has ended, but not the layer, which Apple does not
  say a present may outlive (`README.md`, "Loss").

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
- The render and compute pipeline states are made through `msg_send_id!`
  (`newRenderPipelineStateWithDescriptor:options:reflection:error:` and
  `newComputePipelineStateWithDescriptor:options:reflection:error:`) with a reflection
  out-parameter, which the binding types too narrowly: the descriptor, which retains the
  functions and, for a lookup, the array of the archive it looks in, and the options are live
  through the
  call, the reflection is written back as an owned object or none, and an error is returned
  as one. The options ask for the bindings and, with an archive to look in, for a failure
  where it lacks the pipeline (`FailOnBinaryArchiveMiss`), which is an error like any other.
  Each `MTLBinding` getter is called on a binding the reflection's array holds alive.
- A function constant's value points at a value of its type's size, and its index is the
  constant's own.
- An attachment's descriptor is taken at an index below the device's eight colour
  attachments, checked first.

### The binary archive (`archive.rs`)

- **No archive under shader validation.** Under it Metal's load of an archive that is sound
  without it ended in a segmentation fault, and of one written under it no pipeline was found
  again (the spike's item 7). So no `MTLBinaryArchive` is made, and none of the calls below
  is reached, unless as the device is made (`cache::shader_validation`)
  `MTL_SHADER_VALIDATION` is absent, empty or `0` and `METAL_DEVICE_WRAPPER_TYPE`, whose `4`
  and `5` turn it on whatever the first says, is absent, empty, `0` or `1`. The device's
  class does not tell: with both validators on it is API validation's.
  `an_archive_is_neither_opened_nor_serialised_under_shader_validation` hands such a device a
  real archive.
- **The identity's getters.** `NSProcessInfo`'s `processInfo` and `operatingSystemVersionString`,
  which any thread may read; and `MTLDevice`'s `architecture` (macOS 14), asked only of a device
  that answers the selector (`raw::architecture`), and its `name`. An older system's identity
  has an empty last part.
- **The directory.** `confstr` is called twice for the per-user temporary directory, with a
  null buffer of no bytes for the length and with a live buffer of that length, and its value
  is read up to the first NUL inside it. `TMPDIR` has no say in it.
  `DIRHELPER_USER_DIR_SUFFIX` can still move it to a directory inside that one, which the
  same check covers; a suffix of `..` was ignored. The directory is then checked by its own
  metadata, no link followed: a directory, the effective user's (`geteuid`, which takes
  nothing and cannot fail), with no permission for a group or for others. So no other account
  but root can replace, or put a link at, a name in it.
- **The copy Metal opens.** The payload is written to a file made with `O_CREAT | O_EXCL` and
  mode 0600 under a name another process cannot predict, checked once open to be a regular
  file of the user's with that mode and one link, and Metal is given its URL
  (`fileURLWithPath:isDirectory:` of a live string). `newBinaryArchiveWithDescriptor:error:` is
  given that descriptor, live through the call, and returns an archive or an error.
- **When the copy is removed.** As the call returns. On the M1 (macOS 27.2.1) Metal then has the
  file open and mapped, by `lsof` and `vmmap`; with the copy removed at once, every pipeline
  was found, at once, a second later and in a file of 6 MB with 200 pipelines looked up after
  the removal. A copy overwritten in place gave the same, so Metal showed no later read of
  those bytes there; Apple documents neither, and the removal, which leaves the file Metal
  holds as it was, is right whichever holds. An abort in between leaves the copy.
- **The file Metal writes.** `serializeToURL:error:` is given a file made the same way, in the
  directory checked again. Metal writes a file of mode 0644 beside it, inside the directory, and
  renames it over the name, with the mode of the file it replaces. A link at the name would
  end in a segmentation fault, which a name no one else can make, made first, keeps out. The
  result is opened with `O_NOFOLLOW | O_NONBLOCK`, checked by its metadata once open (regular,
  the user's, one link, at most 64 MiB), read to the length seen and removed.
- **No archive is serialised twice, and none that was in a file.** Metal answers a serialise of
  one that gained nothing since by moving the file it last read or wrote, which is gone, and
  fails; with other bytes at that name it moves those. One that gained a draw sharing a stage with
  one it holds it may fail to write, and leaves empty. So the archive looked in is never
  serialised: where one was added since (`Held::grown`, set under the lock of the lookup and the
  add), `Held::rebuilt` makes an empty archive, adds each kept descriptor to it with
  `binaryArchives` naming the one looked in, from which Metal takes the code, and that one is
  serialised and takes the other's place once its bytes are read back. A failure at any step
  leaves the archive looked in, its bytes and `grown` as they were.
- **What Metal leaves.** Each serialise that succeeds leaves a directory that grows with the
  archive, 0.3 to 0.8 MB for a few pipelines and 2.6 MB for the lit renderer's 58, in
  `com.apple.gpuarchiver`, under the per-user cache directory, after the process has ended. On
  the M1 (macOS 27.2.1), with each pipeline made before it is added, as here, neither a load, a
  lookup, an add nor a serialise Metal fails left one, and neither the archive's release, a
  drained pool nor the process's exit removed one; the archive's descriptor has a URL alone, which
  does not move it. The directory is Metal's, and this crate neither reads nor removes it.
- **What stays unguarded.** A program running as the same user, or as root, can write to the
  copy between the check and Metal's read, as it can to the caller's own file; nothing here
  defends against it, and a build signed with the hardened runtime has the same directory
  (verification rows 256 and 263).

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

### The layer (`surface.rs`)

- **The main-thread check.** `pthread_main_np` asks of the calling thread alone, and answers 1
  on the main thread only. `MetalDevice::new` makes it before the view is read and before any
  layer is made, and refuses a call off the main thread (`Unsupported`):
  `Layer::from_ns_view` panics off it, and AppKit's views are the main thread's.
- **Its making.** `Layer::from_ns_view` is given the `NSView` of the window's AppKit handle, on
  the main thread: the view lives as long as the window, whose `Arc` the surface holds until
  the layer has left the view, and the handle was read inside the caller's main-lane call,
  where `lactose-platform` lends it. `CAMetalLayer::new` takes no argument; `Layer::from_ca_layer`
  is given that new layer, which it retains.
- **Its properties.** `Surface::layer` casts the pointer `Layer` retains to a `CAMetalLayer`,
  which it is, borrowed no longer than the surface. Every property set is a plain set of the
  live layer inside an explicit `CATransaction` (the README's "The layer's threads", which
  gives the thread of each): the device a live `MTLDevice`, which the layer retains; the pixel
  format `BGRA8Unorm`, one of those the layer takes; the cap three, within the two to three it
  takes; and a drawable size the swapchain clamped to the largest texture. A read of
  `maximumDrawableCount` reads the live layer. A unit test sets the device to nil and back to
  the live `MTLDevice` the layer was made for, on a layer no view shows and no other thread
  uses.
- **Its colour space.** `objc2-quartz-core` 0.2.2 declares no `colorspace`, so `set_srgb` sends
  `setColorspace:` through `msg_send!`, with a pointer to `ColorSpace`, an opaque type whose
  `RefEncode` is `^{CGColorSpace=}`, the encoding Core Animation gives `CGColorSpaceRef`; `objc2`
  checks it against the method's under `debug_assertions`. The space is
  `CGColorSpaceCreateWithName` of `kCGColorSpaceSRGB`, CoreGraphics' constant, which returns
  one retained for the caller, or null, which is a panic: the space is released after the set,
  which retains it. A unit test reads it back with `colorspace`, which returns it unretained,
  and `CGColorSpaceCopyName`, whose name it releases after `CFEqual`.
- **The dispatch.** `removeFromSuperlayer` is sent through `msg_send!` to the layer, a live
  `CALayer` the closure holds, on the main thread: at once where the drop runs there, or in a
  block `dispatch::Queue::main().exec_async` runs there. The block owns the layer and the
  window's source, which it lets go after the layer has left the view, and is `Send` because
  both are: `raw-window-metal` releases a `Layer` on any thread, as Core Animation allows, and
  a `SurfaceSource` is `Send` and `Sync`. A layer no view shows, and a view's own layer, are not
  sent it. A device that leaks sends it as one that does not, and then forgets its count of the
  layer where the other releases it (`Surface::keep_layer`): the swapchain, which alone counts
  the surface beside the device, gives its count up before its hold of the device, so by the
  last holder's drop no thread is inside a call of the layer. A layer so kept stays
  `raw-window-metal`'s observer of the view's own layer, a weak reference of its own to it: each
  change of that layer's bounds or scale sets the kept one's, on the main thread, and the view's
  layer goes at the window's close with its observer registered, which that crate allows and
  `lactose-platform`'s window cases do.

### The drawable (`swapchain.rs`)

- `nextDrawable` is called on the live layer whose device, pixel format and drawable size are
  set, with no lock of the device held; it returns an owned drawable or nil. `texture` reads a
  property of that live drawable, and the texture is retained (`Mtl`) as an image's object:
  `MTLTexture` is argued as every texture is ("Shared objects"), and a drawable's is used only
  by the encoders of the present role, at the present queue's submits. The texture's count
  keeps the object alive for an encoder that recorded it; Core Animation reuses the memory only
  after the command buffer that presents the drawable has completed, and the handle is
  forgotten at the present, so a later submit that names it is refused (`destroyed`).
- `Drawable` is `Send`, not `Sync`: it is reached through `&mut` of the swapchain, which is
  `Send` and not `Sync`, by one thread at a time. Its count is atomic, and Metal releases a
  presented drawable on threads of its own.
- `presentDrawable:` is added to the present's last command buffer before its commit, under the
  present queue's lock, on a drawable acquired from this layer and not yet presented: the
  acquisition is taken out of the swapchain as it is presented, so a drawable is presented
  once.

### The handler (`swapchain.rs`, `display.rs`)

- `addPresentedHandler:` is given a block made by `block2::RcBlock` on a live drawable not yet
  presented. Metal copies the block, which owns by its counts what it captures, an `Arc` of the
  swapchain's record and the present's id, and calls it once on a thread of its own, passing
  the live drawable for the call; `presentedTime` reads a property of it. The handler holds the
  record and never the drawable, and the record outlives the swapchain as long as a handler
  holds it.
- The record is shared memory between Metal's thread and the swapchain's: a `Mutex` of a
  bounded queue, a leaf lock that neither side holds across another lock or a driver call, and
  under which neither allocates once the record is made. Its rules have no driver in them, so
  its unit tests run under Miri ("What Miri covers").
- `clock_gettime(CLOCK_UPTIME_RAW)` writes a `timespec` local to the call.

## Autorelease pools

Metal returns many objects autoreleased, the command buffers of `commandBuffer` among them, and
a thread of the caller's, such as an executor's worker, may have no pool, so an autoreleased
count would live as long as the thread. Every public entry point that calls the driver drains
a pool of its own (`objc2::rc::autoreleasepool`): `MetalDevice::new`, every method of `Device` but
those that call no driver, every method of an encoder and its drop, the submit, and
`MetalDevice::gpu_time`. A command buffer is made in a pool of its own (`Shared::command_buffer`),
so that the count its maker holds is its only one and the buffer is released with it. No `Retained`
made inside a pool is autoreleased into it by this crate, so none outlives its drain unowned.
The threads tests (`tests/threads.rs`) and `completed_command_buffers_are_released_on_a_bare_thread`
make and drop command buffers on threads with no pool and fail where one is kept.

## Locks

Every lock is a `std::sync::Mutex`, taken through `lock`, which passes a poisoning.

| Lock | Holds | Taken by |
|---|---|---|
| `Shared::queues[q]` | nothing: the order of a queue's commits | `submit`, from its timelines' reads to the last commit; a present, likewise on the present queue, with `addPresentedHandler:` and `presentDrawable:` on the last command buffer before its commit, and a present's walk of the records (`Records::release`), which gives the lock up with the point it could not decide; under the `swapchain-copies` feature, the present hook |
| `Shared::heap_state` | the samplers' objects and the retired ones | `write_heap_slot`, `clear_heap_slot`, `create_sampler`, `destroy_sampler`, and the device's making |
| `Shared::records` (`Held`) | every record, each queue's kept submits (`in_flight`), and each queue's latest 256 submits seen to end with their GPU intervals (`timed`) | every `Device` method that checks or updates a record; `read_queue`, twice, around its reads of status, the second adding the ended submits' intervals; `submit`'s checks and stamp, and the hold that keeps its command buffers; `MetalDevice::gpu_time`'s reading, once or twice, each after a read of the queues |
| a table entry's (`table.rs`) | one handle's object | an insert or a removal, after the records' hold that allocated or freed the handle; each resolve, by a `Device` method or an encoder |
| a heap slot's (`Shared::slots`) | one slot's image | a heap write, after its first records' hold; a pass that declares the slot, as it begins |
| the display-time record's (`Reports`) | each present's id and `presentedTime` since the last drain | a presented handler, on Metal's thread, to push one entry; `display_times`, to drain them. A leaf |
| the binary archive's (`Archive::held`) | the pipeline cache's `MTLBinaryArchive`, the bytes it last was in a file, whether it gained a pipeline since, and the descriptors of the pipelines it holds | `create_graphics_pipeline` and `create_compute_pipeline`, on a device that keeps an archive, after the stages' libraries are made: across the lookup, the compile of a pipeline not found and its add; `pipeline_cache`, across the making of a new archive, its serialise and its file. Held across those driver calls, with no other lock held or taken. A leaf |
| the switches' (`Switches`, under `swapchain-copies`) | the acquire hook and the present hook | `set_acquire_hook` and `set_present_hook`, and an acquire and a present to clone the hook before any other lock, never across its call. A leaf |
| the surface's (`Shared::surface`) | the count of the `Surface` the device was made with, until a drop that leaks takes it | `create_swapchain`, to look for it and to count it for the swapchain's life, and the last holder's drop that leaks, to take it out; no frame takes it, and it is never held across a call of the layer or the surface's own drop. A leaf |

The order is: a queue's lock or the heap's, never both and never two queues', the present
queue's among them; then the records'; then one entry's, a table's or a slot's, never two. The
display-time record's, the archive's, the switches' and the surface's locks are leaves, taken
under no other. An encoder takes one entry's lock alone, never the records'. A queue's lock is
held across the submit's encoding, its reads of its timelines' values (`read_timeline`), its
encoders' ending (`close`) and the event waits and signals it encodes, and across its commits,
which return at once. The heap's lock is held across a read of the queues (`read_queues`, or
`settled`), which reads each kept command buffer's status and each queue's event and drops the
submits found ended, and across a slot's or a sampler's write into the argument buffer and a
sampler's making. No lock is held across a wait, `nextDrawable` or the caller's closure, but
the present hook a window test sets to run under the present queue's lock, and neither the
records' lock nor an entry's or a slot's across a driver call, a status read of a command
buffer or the release of an object a drop may make last: what a hold takes out is dropped after
it. The count of a queue's live command buffers is an atomic (`Shared::live`), so that an
encoder's first command counts its buffer under no lock.

## What Miri covers

The nightly job runs the crate's unit tests under Miri on Linux (`rhi-metal-lib` in
`.github/workflows/nightly.yml`), where the modules with no driver in them are compiled for
tests: the records' fixed interleavings and their checks, the handle table's drops outside
its entry lock and a race of its generations on threads, the holders' count on threads,
through its weak memory, the waits' slices, the GPU-time reading's decision over the records
and each queue's kept intervals (`timing.rs`), the pipeline cache's identity and the rule for
shader validation (`cache.rs`), and the display-time record and its drain (`display.rs`). Miri
cannot load Metal, so nothing that reaches `objc2` runs under it: `Mtl`,
`Owned`, `Committed`, the heap's writes, the host copies, the encoders, the layer, the
drawables and their handlers, the binary archive (`archive.rs`), and the helpers of `pipeline.rs`
and `encoder.rs`, which are compiled on macOS alone. Those run on the M1 in `cargo xtask gpu`,
under Metal API validation and shader validation (the archive under API validation alone), where a
data race between two of this crate's threads is seen only if a validator or a
test's assertion meets it.
