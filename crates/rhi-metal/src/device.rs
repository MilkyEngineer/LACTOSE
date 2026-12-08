//! The device: what every handle resolves to, the records and their locks, and the calls of
//! `Device`.

use core::time::Duration;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use lactose_core::{Error, ErrorKind, Result};
use lactose_rhi_api::{
    BufferDesc, BufferHandle, BufferUsage, Capabilities, ComputePipelineDesc,
    ComputePipelineHandle, Device, DeviceInfo, DeviceRequest, Encoder, Extent, Format,
    GraphicsPipelineDesc, GraphicsPipelineHandle, HeapSlot, ImageDesc, ImageHandle, ImageMemory,
    ImageUsage, MemoryBlockDesc, MemoryBlockHandle, MemoryClass, PipelineStats, Placement,
    QueuePath, QueueRole, Rule, SamplerDesc, SamplerIndex, Submit, Swapchain, SwapchainDesc,
    TimelineHandle, TimelinePoint,
};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSRange;
use objc2_metal::{
    MTLBuffer, MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandQueue, MTLComputePipelineState,
    MTLDepthStencilState, MTLDevice, MTLFence, MTLHazardTrackingMode, MTLHeap, MTLHeapDescriptor,
    MTLHeapType, MTLRenderPipelineState, MTLResourceOptions, MTLSamplerAddressMode,
    MTLSamplerDescriptor, MTLSharedEvent, MTLStorageMode, MTLTexture, MTLTextureType,
};

use crate::convert;
use crate::encoder::MetalEncoder;
use crate::heap::{self, Buffer, Heap, Sampler, Texture};
use crate::holders::Holders;
use crate::pipeline::{self, Cache, Reads};
use crate::raw::{self, Committed, Event, Mtl, Queue, RAW_QUEUES, none, unsupported};
use crate::records::{
    BlockRec, BufferRec, ImageRec, PipelineRec, QUEUES, Records, Stamps, TimelineRec, queue_index,
    stale,
};
use crate::table::Table;
use crate::{lock, submit, wait};

/// The largest extent of a texture a side on every Apple family of the Metal 3 family, and
/// the most layers of an array texture ("Metal feature set tables").
const TEXTURE_SIDE_MAX: u32 = 16384;
const TEXTURE_LAYERS_MAX: u32 = 2048;

/// A buffer as its handle resolves.
pub(crate) struct BufferObj {
    pub(crate) buffer: Mtl<Buffer>,
    pub(crate) size: u64,
    pub(crate) usage: BufferUsage,
    /// Its GPU address, where its usage holds `DEVICE_ADDRESS`; zero otherwise.
    pub(crate) address: u64,
}

impl BufferObj {
    /// Copies `bytes` into the buffer at `offset`. The caller has bounded the range by the
    /// buffer's size, checked the buffer is of shared storage (`Upload`), and holds it as a
    /// host access, which no other access overlaps.
    fn write(&self, offset: u64, bytes: &[u8]) {
        let at = self.buffer.contents().cast::<u8>();
        // SAFETY: a shared buffer's contents are host memory of its length for its life;
        // `offset + bytes.len()` is within it; no other host access of the range is in
        // progress (`host-overlap`), and a pending submit that writes the buffer was refused
        // (`pending`).
        unsafe {
            let at = at.as_ptr().add(usize::try_from(offset).unwrap_or(usize::MAX));
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
        }
    }

    /// Copies `len` bytes out of the buffer from `offset`. Bounded and held as `write`'s,
    /// of a `Readback` buffer.
    fn read(&self, offset: u64, len: u64) -> Vec<u8> {
        let len = usize::try_from(len).unwrap_or(usize::MAX);
        let mut bytes = vec![0; len];
        let at = self.buffer.contents().cast::<u8>();
        // SAFETY: as `write`'s; a pending submit that writes the buffer or changes its
        // state was refused, so nothing writes the range during the copy.
        unsafe {
            let at = at.as_ptr().add(usize::try_from(offset).unwrap_or(usize::MAX));
            core::ptr::copy_nonoverlapping(at, bytes.as_mut_ptr(), len);
        }
        bytes
    }
}

/// A memory block as its handle resolves: a placement heap images are placed in, and for
/// each queue the fence every command encoder of the queue that uses one of its images waits
/// for and updates (D158). A fence orders the encoders of one queue; the caller's timeline
/// points order a block's uses across queues.
pub(crate) struct BlockObj {
    heap: Mtl<ProtocolObject<dyn MTLHeap>>,
    pub(crate) fences: [Mtl<ProtocolObject<dyn MTLFence>>; RAW_QUEUES],
}

/// An image as its handle resolves.
pub(crate) struct ImageObj {
    pub(crate) texture: Mtl<Texture>,
    /// What a heap slot holds where it is not the texture itself: a two-dimensional view of
    /// layer zero of an array texture, every mip.
    view: Option<Mtl<Texture>>,
    /// The block it is placed in, kept while the image is, whose fence orders its uses.
    pub(crate) block: Option<Arc<BlockObj>>,
    pub(crate) format: Format,
    pub(crate) extent: Extent,
    pub(crate) mips: u32,
    pub(crate) layers: u32,
    pub(crate) usage: ImageUsage,
    /// Made with a memoryless request, honoured or not.
    pub(crate) memoryless_request: bool,
    /// The request was honoured.
    pub(crate) memoryless: bool,
}

impl ImageObj {
    pub(crate) fn mip_extent(&self, mip: u32) -> Extent {
        Extent {
            width: (self.extent.width >> mip.min(31)).max(1),
            height: (self.extent.height >> mip.min(31)).max(1),
        }
    }

    /// The texture a heap slot holds.
    pub(crate) fn sampled(&self) -> &Texture {
        self.view.as_deref().unwrap_or(&self.texture)
    }

    pub(crate) fn placed(&self) -> bool {
        self.block.is_some()
    }
}

/// A graphics pipeline as its handle resolves: what a pass and a draw check against, and
/// the state the pipeline object leaves to the encoder.
pub(crate) struct GraphicsObj {
    pub(crate) state: Mtl<ProtocolObject<dyn MTLRenderPipelineState>>,
    pub(crate) depth_state: Option<Mtl<ProtocolObject<dyn MTLDepthStencilState>>>,
    pub(crate) cull: objc2_metal::MTLCullMode,
    pub(crate) colour: Vec<Format>,
    pub(crate) depth: Option<Format>,
    /// Bit `i`: the fragment stage reads input `i`.
    pub(crate) inputs: u32,
    /// What the vertex stage and the fragment stage read.
    pub(crate) reads: [Reads; 2],
}

/// A compute pipeline as its handle resolves, with the workgroup its dispatches take.
pub(crate) struct ComputeObj {
    pub(crate) state: Mtl<ProtocolObject<dyn MTLComputePipelineState>>,
    pub(crate) workgroup: [u32; 3],
    pub(crate) reads: Reads,
}

/// A timeline as its handle resolves: its shared event, which a wait in progress keeps
/// alive past a destroy.
pub(crate) struct TimelineObj {
    pub(crate) event: Mtl<Event>,
}

/// A heap slot's entry: the image written to it, if any.
pub(crate) type SlotEntry = Option<(ImageHandle, Arc<ImageObj>)>;

/// What the heap's lock guards besides the order of the argument buffer's writes: the
/// sampler table's objects, and the samplers destroyed that a submit made before the destroy
/// may still read.
struct HeapState {
    samplers: Vec<Option<Mtl<Sampler>>>,
    retired: Vec<(Stamps, Mtl<Sampler>)>,
}

/// One queue's command buffers committed and not known complete, by the stamp of the
/// submit that committed them: what the device reads a loss from.
type InFlight = VecDeque<(u64, Vec<Committed>)>;

/// What a device, its encoders and its submits share.
///
/// The locks, in the one order any call takes them: a queue's (`queues`) or the heap's
/// (`heap_state`), never both; then the records' (`records`); then one entry's, a handle's
/// in a table or a heap slot's (`slots`), or a queue's command buffers in flight
/// (`in_flight`). Recording takes an entry's lock alone. No lock but a queue's or the
/// heap's is held across a driver call, and none across a wait or the caller's closure. A
/// destroying call is one: the last count of a driver object is dropped once the records',
/// entry and slot locks are given up.
pub(crate) struct Shared {
    pub(crate) device: Mtl<raw::Device>,
    pub(crate) caps: Capabilities,
    info: DeviceInfo,
    /// The command queue of each records queue the layout gives its own: graphics, compute.
    pub(crate) raw_queues: [Mtl<Queue>; RAW_QUEUES],
    /// Each queue's own event: the stamp of the last submit whose command buffers all ended.
    pub(crate) events: [Mtl<Event>; RAW_QUEUES],
    in_flight: [Mutex<InFlight>; RAW_QUEUES],
    /// Taken by a submit through its checks, its driver calls and its hold after.
    pub(crate) queues: [Mutex<()>; QUEUES],
    heap_state: Mutex<HeapState>,
    pub(crate) heap: Heap,
    pub(crate) records: Mutex<Records>,
    lost: AtomicBool,
    /// The device objects and encoders that hold the device (`hold`).
    holders: Holders,
    pub(crate) buffers: Table<BufferObj>,
    pub(crate) images: Table<ImageObj>,
    blocks: Table<BlockObj>,
    pub(crate) graphics: Table<GraphicsObj>,
    pub(crate) compute: Table<ComputeObj>,
    pub(crate) timelines: Table<TimelineObj>,
    /// Each heap slot's image, behind the slot's entry lock, which a pass that declares the
    /// slot resolves as it begins.
    pub(crate) slots: Box<[Mutex<SlotEntry>]>,
    cache: Cache,
}

impl Shared {
    pub(crate) fn records(&self) -> MutexGuard<'_, Records> {
        lock(&self.records)
    }

    /// A new holder of the device: an encoder.
    pub(crate) fn hold(self: &Arc<Self>) -> Arc<Self> {
        self.holders.hold();
        Arc::clone(self)
    }

    /// A holder's drop. The last waits for every queue to complete what it was given, as the
    /// contract's last drop waits for every submit; one made while the thread unwinds a panic
    /// with a submit pending leaks the device instead, which keeps every object a command
    /// buffer in flight may use for the life of the process.
    pub(crate) fn let_go(self: &Arc<Self>) {
        if !self.holders.let_go() {
            return;
        }
        if std::thread::panicking() {
            let pending = {
                let records = self.settled();
                records.any_pending() && !records.lost
            };
            if pending {
                core::mem::forget(Arc::clone(self));
                return;
            }
        }
        for queue in 0..RAW_QUEUES {
            let received = self.records().queues[queue].received;
            let _ = self.wait_queue(queue, received, None);
            // The queue's event passes a submit as its last command buffer runs its signal,
            // before that buffer ends. Each kept buffer is waited for to its end, so that
            // nothing of Metal's for it, shader validation's report of a fault among it, is
            // left to run after the device's objects go.
            let left: Vec<Retained<ProtocolObject<dyn MTLCommandBuffer>>> =
                lock(&self.in_flight[queue])
                    .iter()
                    .flat_map(|(_, buffers)| buffers)
                    .map(|buffer| buffer.0.clone())
                    .collect();
            for buffer in &left {
                // SAFETY: a committed buffer; a wait blocks this thread alone.
                unsafe { buffer.waitUntilCompleted() };
            }
            let _ = self.read_queue(queue);
        }
    }

    /// The records queue a role's submits go to.
    pub(crate) fn queue_of(&self, role: QueueRole) -> usize {
        queue_index(self.caps.queues.serving(role))
    }

    /// Reads from the driver, with no lock held but the in-flight list's, the stamp of the
    /// last submit to `queue` whose command buffers have all ended, and marks the device lost
    /// where a command buffer it kept ended in error: one of a later submit, whose error
    /// stops the queue's event short of it, or one of a submit the event has passed. A
    /// submit's buffers are kept until the event has passed it and each has ended, so that
    /// the error of one is read wherever it is.
    pub(crate) fn read_queue(&self, queue: usize) -> Option<u64> {
        let value = raw::value(&self.events[queue]);
        let ended = |buffer: &Committed| {
            matches!(
                buffer.0.status(),
                MTLCommandBufferStatus::Completed | MTLCommandBufferStatus::Error
            )
        };
        let mut done = Vec::new();
        let left: Vec<Retained<ProtocolObject<dyn MTLCommandBuffer>>> = {
            let mut in_flight = lock(&self.in_flight[queue]);
            while in_flight
                .front()
                .is_some_and(|(seq, buffers)| *seq <= value && buffers.iter().all(ended))
            {
                done.extend(in_flight.pop_front().map(|(_, buffers)| buffers));
            }
            in_flight.iter().flat_map(|(_, buffers)| buffers).map(|b| b.0.clone()).collect()
        };
        let failed = |buffer: &ProtocolObject<dyn MTLCommandBuffer>| {
            buffer.status() == MTLCommandBufferStatus::Error
        };
        if done.iter().flatten().any(|buffer| failed(&buffer.0)) || left.iter().any(|b| failed(b)) {
            self.mark_lost();
        }
        Some(value)
    }

    /// Keeps a submit's command buffers, committed, until its stamp is read.
    pub(crate) fn keep(&self, queue: usize, seq: u64, buffers: Vec<Committed>) {
        lock(&self.in_flight[queue]).push_back((seq, buffers));
    }

    /// Reads every queue's completed value, each queue the layout gives its own once.
    pub(crate) fn read_queues(&self) -> [Option<u64>; QUEUES] {
        let mut read = [None; QUEUES];
        read[0] = self.read_queue(0);
        if self.caps.queues.compute == QueuePath::Own {
            read[1] = self.read_queue(1);
        }
        read
    }

    /// Reads from the driver, with no lock held, the value a timeline has reached, if its
    /// handle resolves. Every signal of a timeline is the device's, so the value is one a
    /// submit or a host signal gave it.
    pub(crate) fn read_timeline(&self, timeline: TimelineHandle) -> Option<(TimelineHandle, u64)> {
        let object = self.timelines.resolve(timeline)?;
        Some((timeline, raw::value(&object.event)))
    }

    /// Marks the device lost.
    fn mark_lost(&self) {
        let mut records = self.records();
        records.lost = true;
        // Release: `is_lost` promises nothing about what else it sees; every call that acts
        // on a loss reads the records'.
        self.lost.store(true, Ordering::Release);
    }

    /// Whether a read of every queue finds the device lost.
    fn loss_seen(&self) -> bool {
        self.read_queues();
        self.records().lost
    }

    /// Waits until `event` reaches `value`, or `deadline` passes: `Some(true)` when reached,
    /// `Some(false)` for a loss seen during the wait, `None` at the deadline.
    pub(crate) fn wait_event(
        &self,
        event: &Event,
        value: u64,
        deadline: Option<Instant>,
    ) -> Option<bool> {
        wait::until(
            deadline,
            |given| {
                // SAFETY: the event lives through the call; a wait blocks this thread alone.
                let reached =
                    unsafe { event.waitUntilSignaledValue_timeoutMS(value, wait::millis(given)) };
                reached.then_some(true)
            },
            || self.loss_seen().then_some(false),
        )
    }

    /// Waits until `queue` has completed the submit stamped `seq`: as `wait_event`.
    pub(crate) fn wait_queue(
        &self,
        queue: usize,
        seq: u64,
        deadline: Option<Instant>,
    ) -> Option<bool> {
        if self.records().queues[queue].known >= seq {
            return Some(true);
        }
        self.wait_event(&self.events[queue], seq, deadline)
    }

    /// The records after the queues' completed values are read and folded in.
    pub(crate) fn settled(&self) -> MutexGuard<'_, Records> {
        let read = self.read_queues();
        let mut records = self.records();
        records.fold(&read, &[]);
        records
    }

    /// Takes out the retired samplers no pending submit may read, to be released once the
    /// records' lock is given up.
    fn reap(state: &mut HeapState, records: &Records) -> Vec<Mtl<Sampler>> {
        let mut reaped = Vec::new();
        let retired = core::mem::take(&mut state.retired);
        for (stamps, sampler) in retired {
            if records.pending(&stamps) && !records.lost {
                state.retired.push((stamps, sampler));
            } else {
                reaped.push(sampler);
            }
        }
        reaped
    }

    /// A new command buffer of `queue`.
    pub(crate) fn command_buffer(
        &self,
        queue: usize,
    ) -> Result<Retained<ProtocolObject<dyn MTLCommandBuffer>>> {
        self.raw_queues[queue].commandBuffer().ok_or_else(|| none("commandBuffer"))
    }
}

/// The error of every call that reaches a lost device.
pub(crate) fn lost() -> Error {
    Error::new(ErrorKind::DeviceLost, "the Metal device is lost")
}

/// Refuses a call on a lost device.
pub(crate) fn alive(records: &Records) -> Result<()> {
    if records.lost { Err(lost()) } else { Ok(()) }
}

/// The end of `len` bytes from `offset` in a resource of `size` bytes, or the refusal of a
/// range that leaves it.
pub(crate) fn range(offset: u64, len: u64, size: u64, what: &str) -> Result<u64> {
    match offset.checked_add(len) {
        Some(end) if end <= size => Ok(end),
        _ => {
            Err(Rule::Bounds.refuse(format!("{what}: {len} bytes from {offset}, in {size} bytes")))
        }
    }
}

/// The native Metal backend's device: an Apple GPU of the required set, reporting what it
/// offers of the optional one, every rule of the contract's "Every backend" column checked
/// before the driver call it guards.
pub struct MetalDevice {
    shared: Arc<Shared>,
}

impl MetalDevice {
    /// Makes a device on the Metal device `request.adapter` names by a part of its name, or
    /// on the system's default, with a heap and sampler table of the sizes it asks for. Its
    /// sink is sent nothing: Metal API validation and shader validation write to standard
    /// error. A pipeline cache in the request is checked against the device's identity and
    /// opened, and its payload, which this backend leaves empty, is not read.
    ///
    /// # Errors
    ///
    /// `ErrorKind::Unsupported` for a request with a surface, which this backend does not
    /// present to yet; where there is no Metal device; for a device without tier 2 argument
    /// buffers, the Metal 3 family or an Apple family (each one it lacks named in the
    /// message); for a heap or sampler table of no entries, a heap past 500,000 entries, or a
    /// sampler table that with its placeholder passes the device's
    /// `maxArgumentBufferSamplerCount`. `ErrorKind::NotFound` for an adapter no device's
    /// name contains. `ErrorKind::ResourceExhausted` where the driver makes no queue, event
    /// or argument buffer. A pipeline cache that fails a check starts the cache empty and is
    /// no error.
    pub fn new(request: DeviceRequest) -> Result<Self> {
        let opened = raw::open(&request)?;
        let caps = opened.caps;
        let heap = Heap::new(&opened.device, caps.heap_slots, caps.samplers)?;
        let (cache, start) = Cache::open(&opened.info.adapter, &request.pipeline_cache);
        let shared = Shared {
            device: opened.device,
            caps,
            info: opened.info,
            raw_queues: opened.queues,
            events: opened.events,
            in_flight: [Mutex::new(VecDeque::new()), Mutex::new(VecDeque::new())],
            queues: [Mutex::new(()), Mutex::new(()), Mutex::new(())],
            heap_state: Mutex::new(HeapState {
                samplers: (0..caps.samplers).map(|_| None).collect(),
                retired: Vec::new(),
            }),
            heap,
            records: Mutex::new(Records::new(caps.heap_slots, caps.samplers, start)),
            lost: AtomicBool::new(false),
            holders: Holders::new(),
            buffers: Table::new(),
            images: Table::new(),
            blocks: Table::new(),
            graphics: Table::new(),
            compute: Table::new(),
            timelines: Table::new(),
            slots: (0..caps.heap_slots).map(|_| Mutex::new(None)).collect(),
            cache,
        };
        Ok(Self { shared: Arc::new(shared) })
    }

    /// The GPU time of a frame (decision 5.17 of the milestone 3 plan): from the earliest GPU
    /// start to the latest GPU end over the command buffers of the submits that signal
    /// `frame`'s points, each point naming the one submit that signals it. `None` where that
    /// interval overlaps a command buffer of another submit on either queue, whose time would
    /// be counted in it.
    ///
    /// Not yet built: its body, and the keeping of each submit's command buffers past its
    /// completion that it reads, are lane `metal-suite`'s, and no test reaches it.
    ///
    /// # Errors
    ///
    /// `ErrorKind::NotFound` for a point that no kept submit signals; a submit that has not
    /// completed is refused ([`Rule::Pending`]); `ErrorKind::DeviceLost`.
    pub fn gpu_time(&self, frame: &[TimelinePoint]) -> Result<Option<Duration>> {
        let _ = (&self.shared, frame);
        todo!("the GPU-time reading is lane metal-suite's")
    }

    fn records(&self) -> MutexGuard<'_, Records> {
        self.shared.records()
    }

    /// Writes a heap slot, or empties it, in the two holds the contract names, under the
    /// heap's lock.
    fn heap_write(&self, slot: HeapSlot, image: Option<ImageHandle>) -> Result<()> {
        let shared = &*self.shared;
        let _heap = lock(&shared.heap_state);
        let index = slot.0 as usize;
        let read = shared.read_queues();
        let resolved = {
            let mut records = self.records();
            alive(&records)?;
            records.fold(&read, &[]);
            if index >= records.slots.len() {
                return Err(Rule::Bounds.refuse(format!(
                    "slot {} of a heap of {}",
                    slot.0,
                    records.slots.len()
                )));
            }
            let resolved = match image {
                None => None,
                Some(image) => {
                    records.images.live(image, "an image")?;
                    let object = shared.images.resolve(image).ok_or_else(|| stale("an image"))?;
                    if !object.usage.contains(ImageUsage::SAMPLED) {
                        return Err(Rule::Usage.refuse("a slot written with an image not SAMPLED"));
                    }
                    Some((image, object))
                }
            };
            records.begin_slot_write(index, image)?;
            resolved
        };
        let texture = resolved.as_ref().map(|(_, object)| object.sampled());
        // SAFETY: the heap's lock is held; the texture's image is counted by the slot from
        // the first hold, so no destroy releases it while the slot holds it (`pending`); the
        // first hold refused a write of a slot a pending submit declares.
        unsafe { shared.heap.write_slot(slot.0, texture) };
        // The image the slot held may be its last count: it is dropped after the slot's lock.
        let replaced = core::mem::replace(&mut *lock(&shared.slots[index]), resolved);
        drop(replaced);
        self.records().end_slot_write(index, image);
        Ok(())
    }

    /// Refuses an image description no device honours, and one this device cannot make.
    fn check_image(desc: &ImageDesc<'_>) -> Result<()> {
        check_image(desc)?;
        let extent = desc.extent;
        if extent.width > TEXTURE_SIDE_MAX
            || extent.height > TEXTURE_SIDE_MAX
            || desc.layers > TEXTURE_LAYERS_MAX
        {
            return Err(unsupported(format!(
                "an image past {TEXTURE_SIDE_MAX} texels a side or {TEXTURE_LAYERS_MAX} layers"
            )));
        }
        if convert::format(desc.format).is_none() {
            return Err(unsupported(format!("an image of {:?}", desc.format)));
        }
        Ok(())
    }

    /// The descriptor of a texture of `desc`, of `storage`.
    fn descriptor(
        desc: &ImageDesc<'_>,
        storage: MTLStorageMode,
    ) -> Result<Retained<objc2_metal::MTLTextureDescriptor>> {
        let format = convert::format(desc.format)
            .ok_or_else(|| unsupported(format!("an image of {:?}", desc.format)))?;
        Ok(heap::descriptor(
            format,
            desc.extent,
            desc.mips,
            desc.layers,
            convert::texture_usage(desc.usage),
            storage,
        ))
    }

    /// The descriptor of a texture placed in a block: private and untracked, as the block's
    /// placement heap is.
    fn placed_descriptor(
        desc: &ImageDesc<'_>,
    ) -> Result<Retained<objc2_metal::MTLTextureDescriptor>> {
        let made = Self::descriptor(desc, MTLStorageMode::Private)?;
        made.setHazardTrackingMode(MTLHazardTrackingMode::Untracked);
        Ok(made)
    }
}

impl Drop for MetalDevice {
    fn drop(&mut self) {
        self.shared.let_go();
    }
}

/// Refuses an image description no device honours.
fn check_image(desc: &ImageDesc<'_>) -> Result<()> {
    let usage = desc.usage;
    let never = |what: &str| Err(Rule::Usage.refuse(format!("an image {what}")));
    let extent = desc.extent;
    if extent.width == 0 || extent.height == 0 || desc.mips == 0 || desc.layers == 0 {
        return never("with a zero extent, mip count or layer count");
    }
    if desc.mips > u32::BITS - extent.width.max(extent.height).leading_zeros() {
        return never("with more mips than its extent has");
    }
    if usage == ImageUsage::EMPTY {
        return never("with no usage");
    }
    let colour = usage.contains(ImageUsage::COLOUR);
    let depth = usage.contains(ImageUsage::DEPTH);
    if colour && depth {
        return never("both a colour and a depth attachment");
    }
    if colour && desc.format.is_depth() {
        return never("a colour attachment of a depth format");
    }
    if depth && !desc.format.is_depth() {
        return never("a depth attachment of a colour format");
    }
    if usage.contains(ImageUsage::INPUT) && !colour {
        return never("an input that is no colour attachment");
    }
    if usage.contains(ImageUsage::TRANSIENT) {
        let attachment = ImageUsage::COLOUR.union(ImageUsage::DEPTH).union(ImageUsage::INPUT);
        if usage.bits() & !attachment.union(ImageUsage::TRANSIENT).bits() != 0 {
            return never("TRANSIENT with a use other than an attachment's");
        }
        if !colour && !depth {
            return never("TRANSIENT and no attachment");
        }
        if desc.mips != 1 || desc.layers != 1 {
            return never("TRANSIENT with more than one mip or layer");
        }
    }
    if desc.memory == ImageMemory::Memoryless && !usage.contains(ImageUsage::TRANSIENT) {
        return never("with a memoryless request and no TRANSIENT");
    }
    Ok(())
}

impl Device for MetalDevice {
    fn info(&self) -> &DeviceInfo {
        &self.shared.info
    }

    fn capabilities(&self) -> &Capabilities {
        &self.shared.caps
    }

    fn is_lost(&self) -> bool {
        // Pairs with `mark_lost`'s store, though nothing is read through it.
        self.shared.lost.load(Ordering::Acquire)
    }

    fn create_buffer(&self, desc: &BufferDesc<'_>) -> Result<BufferHandle> {
        alive(&self.records())?;
        if desc.size == 0 {
            return Err(Rule::Usage.refuse("a buffer of no bytes"));
        }
        let max = self.shared.device.maxBufferLength() as u64;
        if desc.size > max {
            return Err(Error::new(
                ErrorKind::ResourceExhausted,
                format!("a buffer of more than the device's {max} bytes"),
            ));
        }
        let options = match desc.memory {
            MemoryClass::Device => MTLResourceOptions::MTLResourceStorageModePrivate,
            MemoryClass::Upload | MemoryClass::Readback => {
                MTLResourceOptions::MTLResourceStorageModeShared
            }
        };
        let length = usize::try_from(desc.size).unwrap_or(usize::MAX);
        let buffer = self
            .shared
            .device
            .newBufferWithLength_options(length, options)
            .ok_or_else(|| none("newBufferWithLength:options:"))?;
        let address =
            if desc.usage.contains(BufferUsage::DEVICE_ADDRESS) { buffer.gpuAddress() } else { 0 };
        let object =
            BufferObj { buffer: Mtl::new(buffer), size: desc.size, usage: desc.usage, address };
        let handle = {
            let mut records = self.records();
            alive(&records)?;
            records.buffers.insert(BufferRec::new(desc.size, desc.memory))?
        };
        self.shared.buffers.insert(handle, Arc::new(object));
        Ok(handle)
    }

    fn destroy_buffer(&self, buffer: BufferHandle) -> Result<()> {
        let mut records = self.shared.settled();
        let rec = records.buffers.live(buffer, "a buffer")?;
        if !records.lost {
            if !rec.host.is_empty() {
                return Err(Rule::HostOverlap.refuse("a buffer destroyed during a host access"));
            }
            if records.pending(&rec.stamps) {
                return Err(Rule::Pending.refuse("a buffer destroyed under a pending submit"));
            }
        }
        records.buffers.remove(buffer);
        drop(records);
        self.shared.buffers.remove(buffer);
        Ok(())
    }

    fn buffer_address(&self, buffer: BufferHandle) -> Result<u64> {
        let records = self.records();
        alive(&records)?;
        records.buffers.live(buffer, "a buffer")?;
        let object = self.shared.buffers.resolve(buffer).ok_or_else(|| stale("a buffer"))?;
        if !object.usage.contains(BufferUsage::DEVICE_ADDRESS) {
            return Err(Rule::Usage.refuse("the address of a buffer without DEVICE_ADDRESS"));
        }
        Ok(object.address)
    }

    fn write_buffer(
        &self,
        buffer: BufferHandle,
        offset: u64,
        len: u64,
        fill: &mut dyn FnMut(&mut [u8]),
    ) -> Result<()> {
        let (object, end) = self.host_access(buffer, offset, len, Access::Write)?;
        let lend = Lend { shared: &self.shared, buffer, start: offset, end };
        let mut bytes = vec![0; usize::try_from(len).unwrap_or(usize::MAX)];
        fill(&mut bytes);
        object.write(offset, &bytes);
        drop(lend);
        Ok(())
    }

    fn read_buffer(
        &self,
        buffer: BufferHandle,
        offset: u64,
        len: u64,
        read: &mut dyn FnMut(&[u8]),
    ) -> Result<()> {
        let (object, end) = self.host_access(buffer, offset, len, Access::Read)?;
        let lend = Lend { shared: &self.shared, buffer, start: offset, end };
        let bytes = object.read(offset, len);
        read(&bytes);
        drop(lend);
        Ok(())
    }

    fn flush_buffer(&self, buffer: BufferHandle, offset: u64, len: u64) -> Result<()> {
        // Checked as null checks it; shared storage is coherent, so nothing reaches the
        // driver.
        self.host_access(buffer, offset, len, Access::Flush).map(drop)
    }

    fn invalidate_buffer(&self, buffer: BufferHandle, offset: u64, len: u64) -> Result<()> {
        self.host_access(buffer, offset, len, Access::Invalidate).map(drop)
    }

    fn create_image(&self, desc: &ImageDesc<'_>) -> Result<ImageHandle> {
        alive(&self.records())?;
        Self::check_image(desc)?;
        let device = &self.shared.device;
        let memoryless = desc.memory == ImageMemory::Memoryless;
        let (texture, block) = match desc.memory {
            ImageMemory::Placed { block, offset } => {
                let size = {
                    let records = self.records();
                    records.blocks.live(block, "a memory block")?.size
                };
                let object =
                    self.shared.blocks.resolve(block).ok_or_else(|| stale("a memory block"))?;
                let made = Self::placed_descriptor(desc)?;
                let needs = device.heapTextureSizeAndAlignWithDescriptor(&made);
                let alignment = needs.align.max(1) as u64;
                if offset % alignment != 0 {
                    return Err(Rule::Bounds.refuse(format!(
                        "a placement at {offset}, not a multiple of {alignment}"
                    )));
                }
                range(offset, needs.size as u64, size, "a placement")?;
                let at = usize::try_from(offset).unwrap_or(usize::MAX);
                // SAFETY: the descriptor is private and untracked, as the placement heap is;
                // the range from `offset` of the texture's size is within the heap, at the
                // texture's alignment, as checked above.
                let texture = unsafe { object.heap.newTextureWithDescriptor_offset(&made, at) }
                    .ok_or_else(|| none("newTextureWithDescriptor:offset:"))?;
                (texture, Some((block, object)))
            }
            ImageMemory::Own | ImageMemory::Memoryless => {
                let storage =
                    if memoryless { MTLStorageMode::Memoryless } else { MTLStorageMode::Private };
                let made = Self::descriptor(desc, storage)?;
                let texture = device
                    .newTextureWithDescriptor(&made)
                    .ok_or_else(|| none("newTextureWithDescriptor:"))?;
                (texture, None)
            }
        };
        let view = if desc.usage.contains(ImageUsage::SAMPLED) && desc.layers > 1 {
            let mips = NSRange::new(0, desc.mips as usize);
            // SAFETY: the texture is live, of the view's format; the ranges are within it.
            let view = unsafe {
                texture.newTextureViewWithPixelFormat_textureType_levels_slices(
                    texture.pixelFormat(),
                    MTLTextureType::MTLTextureType2D,
                    mips,
                    NSRange::new(0, 1),
                )
            };
            Some(Mtl::new(view.ok_or_else(|| none("newTextureViewWithPixelFormat:..."))?))
        } else {
            None
        };
        let object = ImageObj {
            texture: Mtl::new(texture),
            view,
            block: block.as_ref().map(|(_, object)| Arc::clone(object)),
            format: desc.format,
            extent: desc.extent,
            mips: desc.mips,
            layers: desc.layers,
            usage: desc.usage,
            memoryless_request: memoryless,
            memoryless,
        };
        let handle = {
            let mut records = self.records();
            alive(&records)?;
            let placed = block.as_ref().map(|(handle, _)| *handle);
            if let Some(handle) = placed {
                records.blocks.live_mut(handle, "a memory block")?.images += 1;
            }
            records.images.insert(ImageRec { stamps: [0; QUEUES], slots: 0, placed })?
        };
        self.shared.images.insert(handle, Arc::new(object));
        Ok(handle)
    }

    fn destroy_image(&self, image: ImageHandle) -> Result<()> {
        let mut records = self.shared.settled();
        let rec = records.images.live(image, "an image")?;
        if !records.lost {
            if rec.slots > 0 {
                return Err(Rule::Pending.refuse("an image a heap slot holds, destroyed"));
            }
            if records.pending(&rec.stamps) {
                return Err(Rule::Pending.refuse("an image destroyed under a pending submit"));
            }
        }
        let placed = rec.placed;
        records.images.remove(image);
        if let Some(block) = placed.and_then(|block| records.blocks.get_mut(block)) {
            block.images -= 1;
        }
        drop(records);
        self.shared.images.remove(image);
        Ok(())
    }

    fn image_memoryless(&self, image: ImageHandle) -> Result<bool> {
        let records = self.records();
        alive(&records)?;
        records.images.live(image, "an image")?;
        let object = self.shared.images.resolve(image).ok_or_else(|| stale("an image"))?;
        Ok(object.memoryless)
    }

    fn image_placement(&self, desc: &ImageDesc<'_>) -> Result<Placement> {
        alive(&self.records())?;
        Self::check_image(desc)?;
        let made = Self::placed_descriptor(desc)?;
        let needs = self.shared.device.heapTextureSizeAndAlignWithDescriptor(&made);
        Ok(Placement { size: needs.size as u64, alignment: needs.align.max(1) as u64 })
    }

    fn create_memory_block(&self, desc: &MemoryBlockDesc<'_>) -> Result<MemoryBlockHandle> {
        alive(&self.records())?;
        if desc.size == 0 {
            return Err(Rule::Usage.refuse("a memory block of no bytes"));
        }
        // SAFETY: `new` of a descriptor class, whose `init` takes no argument.
        let made = unsafe { MTLHeapDescriptor::new() };
        made.setType(MTLHeapType::Placement);
        made.setStorageMode(MTLStorageMode::Private);
        made.setHazardTrackingMode(MTLHazardTrackingMode::Untracked);
        made.setSize(usize::try_from(desc.size).unwrap_or(usize::MAX));
        let device = &self.shared.device;
        let heap = device.newHeapWithDescriptor(&made).ok_or_else(|| {
            Error::new(
                ErrorKind::ResourceExhausted,
                format!("newHeapWithDescriptor: no heap of {} bytes", desc.size),
            )
        })?;
        let fence = || device.newFence().map(Mtl::new).ok_or_else(|| none("newFence"));
        let object = BlockObj { heap: Mtl::new(heap), fences: [fence()?, fence()?] };
        let handle = {
            let mut records = self.records();
            alive(&records)?;
            records.blocks.insert(BlockRec { size: desc.size, images: 0 })?
        };
        self.shared.blocks.insert(handle, Arc::new(object));
        Ok(handle)
    }

    fn destroy_memory_block(&self, block: MemoryBlockHandle) -> Result<()> {
        let mut records = self.records();
        let rec = records.blocks.live(block, "a memory block")?;
        if !records.lost && rec.images > 0 {
            return Err(
                Rule::Pending.refuse("a memory block destroyed while an image is placed in it")
            );
        }
        records.blocks.remove(block);
        drop(records);
        self.shared.blocks.remove(block);
        Ok(())
    }

    fn write_heap_slot(&self, slot: HeapSlot, image: ImageHandle) -> Result<()> {
        self.heap_write(slot, Some(image))
    }

    fn clear_heap_slot(&self, slot: HeapSlot) -> Result<()> {
        self.heap_write(slot, None)
    }

    fn create_sampler(&self, desc: &SamplerDesc) -> Result<SamplerIndex> {
        let shared = &*self.shared;
        let mut state = lock(&shared.heap_state);
        let (index, reaped) = {
            let records = shared.settled();
            alive(&records)?;
            let reaped = Shared::reap(&mut state, &records);
            (records.samplers.iter().position(|live| !live), reaped)
        };
        drop(reaped);
        let Some(index) = index else {
            return Err(Error::new(ErrorKind::ResourceExhausted, "the sampler table is full"));
        };
        // The table's samplers, those retired that a pending submit may still read, and the
        // placeholder are all live: Metal's count of samplers an argument buffer may hold
        // bounds them together.
        let live = state.samplers.iter().flatten().count() + state.retired.len() + 1;
        let max = shared.device.maxArgumentBufferSamplerCount();
        if live >= max {
            return Err(Error::new(
                ErrorKind::ResourceExhausted,
                format!(
                    "{live} samplers live, the device's {max} at most, until a retired one is reaped"
                ),
            ));
        }
        let made = MTLSamplerDescriptor::new();
        made.setMagFilter(convert::filter(desc.magnify));
        made.setMinFilter(convert::filter(desc.minify));
        made.setMipFilter(convert::mip_filter(desc.mip));
        made.setSAddressMode(convert::address(desc.address_u));
        made.setTAddressMode(convert::address(desc.address_v));
        made.setRAddressMode(MTLSamplerAddressMode::ClampToEdge);
        let sampler = Mtl::new(heap::sampler(&shared.device, &made)?);
        let at = u32::try_from(index).unwrap_or(u32::MAX);
        // SAFETY: the heap's lock is held, and the sampler lives until its entry is written
        // again and no submit that may read it is pending (`retired`).
        unsafe { shared.heap.write_sampler(at, Some(&sampler)) };
        state.samplers[index] = Some(sampler);
        self.records().samplers[index] = true;
        Ok(SamplerIndex(at))
    }

    fn destroy_sampler(&self, sampler: SamplerIndex) -> Result<()> {
        let shared = &*self.shared;
        let mut state = lock(&shared.heap_state);
        let index = sampler.0 as usize;
        {
            let mut records = shared.settled();
            if !records.samplers.get(index).copied().unwrap_or(false) {
                return Err(Rule::Destroyed.refuse(format!("sampler {} is not live", sampler.0)));
            }
            if !records.lost && records.any_pending() {
                return Err(Rule::Pending.refuse("a sampler destroyed while a submit is pending"));
            }
            records.samplers[index] = false;
        }
        // SAFETY: the heap's lock is held; the placeholder lives as long as the device.
        unsafe { shared.heap.write_sampler(sampler.0, None) };
        if let Some(object) = state.samplers[index].take() {
            // A submit stamped before the entry held the placeholder may read it: it waits
            // for those, past which every submit reads the placeholder.
            let reaped = {
                let records = self.records();
                let stamps = records.next_stamps().map(|next| next - 1);
                state.retired.push((stamps, object));
                Shared::reap(&mut state, &records)
            };
            drop(reaped);
        }
        Ok(())
    }

    fn create_graphics_pipeline(
        &self,
        desc: &GraphicsPipelineDesc<'_>,
    ) -> Result<GraphicsPipelineHandle> {
        alive(&self.records())?;
        let start = Instant::now();
        let object = pipeline::graphics(&self.shared, desc)?;
        let handle = {
            let mut records = self.records();
            alive(&records)?;
            pipeline::count(&mut records.stats, start);
            records.graphics.insert(PipelineRec::default())?
        };
        self.shared.graphics.insert(handle, Arc::new(object));
        Ok(handle)
    }

    fn create_compute_pipeline(
        &self,
        desc: &ComputePipelineDesc<'_>,
    ) -> Result<ComputePipelineHandle> {
        alive(&self.records())?;
        let start = Instant::now();
        let object = pipeline::compute(&self.shared, desc)?;
        let handle = {
            let mut records = self.records();
            alive(&records)?;
            pipeline::count(&mut records.stats, start);
            records.compute.insert(PipelineRec::default())?
        };
        self.shared.compute.insert(handle, Arc::new(object));
        Ok(handle)
    }

    fn destroy_graphics_pipeline(&self, pipeline: GraphicsPipelineHandle) -> Result<()> {
        let mut records = self.shared.settled();
        let rec = records.graphics.live(pipeline, "a graphics pipeline")?;
        if !records.lost && records.pending(&rec.stamps) {
            return Err(Rule::Pending.refuse("a pipeline destroyed under a pending submit"));
        }
        records.graphics.remove(pipeline);
        drop(records);
        self.shared.graphics.remove(pipeline);
        Ok(())
    }

    fn destroy_compute_pipeline(&self, pipeline: ComputePipelineHandle) -> Result<()> {
        let mut records = self.shared.settled();
        let rec = records.compute.live(pipeline, "a compute pipeline")?;
        if !records.lost && records.pending(&rec.stamps) {
            return Err(Rule::Pending.refuse("a pipeline destroyed under a pending submit"));
        }
        records.compute.remove(pipeline);
        drop(records);
        self.shared.compute.remove(pipeline);
        Ok(())
    }

    fn pipeline_cache(&self) -> Result<Vec<u8>> {
        alive(&self.records())?;
        self.shared.cache.seal()
    }

    fn pipeline_stats(&self) -> PipelineStats {
        self.records().stats
    }

    fn create_timeline(&self, initial: u64) -> Result<TimelineHandle> {
        alive(&self.records())?;
        let event = self.shared.device.newSharedEvent().ok_or_else(|| none("newSharedEvent"))?;
        // SAFETY: a new event no submit or wait has seen yet.
        unsafe { event.setSignaledValue(initial) };
        let object = TimelineObj { event: Mtl::new(event) };
        let handle = {
            let mut records = self.records();
            alive(&records)?;
            records.timelines.insert(TimelineRec { known: initial, mark: None })?
        };
        self.shared.timelines.insert(handle, Arc::new(object));
        Ok(handle)
    }

    fn destroy_timeline(&self, timeline: TimelineHandle) -> Result<()> {
        let read = self.shared.read_queues();
        let value = self.shared.read_timeline(timeline);
        let mut records = self.records();
        records.fold(&read, value.as_slice());
        records.timeline(timeline)?;
        if !records.lost {
            let named = records.queues.iter().any(|queue| {
                queue.submits.iter().any(|submit| {
                    let waits = submit.seq > queue.known
                        && submit.waits.iter().any(|p| p.timeline == timeline);
                    let known = records.timelines.get(timeline).map_or(0, |rec| rec.known);
                    let promises =
                        submit.signals.iter().any(|p| p.timeline == timeline && p.value > known);
                    waits || promises
                })
            });
            if named {
                return Err(Rule::Pending.refuse(
                    "a timeline destroyed while a pending submit waits for or signals it",
                ));
            }
        }
        records.timelines.remove(timeline);
        drop(records);
        self.shared.timelines.remove(timeline);
        Ok(())
    }

    fn timeline_value(&self, timeline: TimelineHandle) -> Result<u64> {
        let object = {
            let records = self.records();
            alive(&records)?;
            records.timeline(timeline)?;
            self.shared.timelines.resolve(timeline).ok_or_else(|| stale("a timeline"))?
        };
        let value = raw::value(&object.event);
        let mut records = self.records();
        if self.shared.timelines.resolve(timeline).is_some_and(|now| Arc::ptr_eq(&now, &object)) {
            records.fold_timeline(timeline, value);
            records.settle();
        }
        Ok(value)
    }

    fn signal_timeline(&self, point: TimelinePoint) -> Result<()> {
        let object = {
            let read = self.shared.read_timeline(point.timeline);
            let mut records = self.records();
            alive(&records)?;
            records.fold(&[None; QUEUES], read.as_slice());
            records.begin_host_signal(point)?;
            self.shared.timelines.resolve(point.timeline).ok_or_else(|| stale("a timeline"))?
        };
        // SAFETY: the count keeps the event alive; the value grows past every value the
        // timeline has, has been given or been promised, as the first hold checked.
        unsafe { object.event.setSignaledValue(point.value) };
        let mut records = self.records();
        if self
            .shared
            .timelines
            .resolve(point.timeline)
            .is_some_and(|now| Arc::ptr_eq(&now, &object))
        {
            records.end_host_signal(point, true);
        }
        Ok(())
    }

    fn wait_timeline(&self, point: TimelinePoint, timeout: Duration) -> Result<bool> {
        let deadline = wait::deadline(timeout);
        let object = {
            let records = self.records();
            records.timeline(point.timeline)?;
            alive(&records)?;
            self.shared.timelines.resolve(point.timeline).ok_or_else(|| stale("a timeline"))?
        };
        match self.shared.wait_event(&object.event, point.value, deadline) {
            Some(true) => {
                let mut records = self.records();
                if self
                    .shared
                    .timelines
                    .resolve(point.timeline)
                    .is_some_and(|now| Arc::ptr_eq(&now, &object))
                {
                    records.fold_timeline(point.timeline, point.value);
                    records.settle();
                }
                Ok(true)
            }
            // A loss seen during the wait: a point reached before it is still reached.
            Some(false) if raw::value(&object.event) >= point.value => Ok(true),
            Some(false) => Err(lost()),
            None => Ok(false),
        }
    }

    fn create_encoder(&self, queue: QueueRole, label: &str) -> Result<Box<dyn Encoder>> {
        alive(&self.records())?;
        let _ = label;
        Ok(Box::new(MetalEncoder::new(&self.shared, queue)?))
    }

    fn submit(&self, queue: QueueRole, submit: Submit<'_>) -> Result<()> {
        submit::submit(&self.shared, queue, submit)
    }

    fn create_swapchain(&self, desc: &SwapchainDesc) -> Result<Box<dyn Swapchain>> {
        alive(&self.records())?;
        let _ = desc;
        Err(unsupported("a swapchain of a device made with no surface"))
    }
}

impl MetalDevice {
    /// The first hold of a host access: its checks, and for a write or a read its range
    /// held, which a [`Lend`] clears. A flush or an invalidate holds none.
    fn host_access(
        &self,
        buffer: BufferHandle,
        offset: u64,
        len: u64,
        access: Access,
    ) -> Result<(Arc<BufferObj>, u64)> {
        let mut records = self.shared.settled();
        alive(&records)?;
        let rec = records.buffers.live(buffer, "a buffer")?;
        let (class, what) = match access {
            Access::Write => (MemoryClass::Upload, "a host write"),
            Access::Read => (MemoryClass::Readback, "a host read"),
            Access::Flush => (MemoryClass::Upload, "a flush"),
            Access::Invalidate => (MemoryClass::Readback, "an invalidate"),
        };
        if rec.memory != class {
            return Err(Rule::Usage.refuse(format!("{what} of a buffer that is not {class:?}")));
        }
        let end = range(offset, len, rec.size, what)?;
        if rec.host.overlaps(offset, end) {
            return Err(Rule::HostOverlap.refuse(format!("{what} over a host access in progress")));
        }
        if access == Access::Write && records.pending(&rec.writers) {
            return Err(Rule::Pending.refuse("a host write of a buffer a pending submit writes"));
        }
        if matches!(access, Access::Read | Access::Invalidate) && records.pending(&rec.changed) {
            return Err(Rule::Pending.refuse(format!(
                "{what} of a buffer a pending submit writes or changes the state of"
            )));
        }
        let object = self.shared.buffers.resolve(buffer).ok_or_else(|| stale("a buffer"))?;
        if matches!(access, Access::Write | Access::Read) {
            records.buffers.live_mut(buffer, "a buffer")?.host.add(offset, end);
        }
        Ok((object, end))
    }
}

/// What a host access is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Access {
    /// `write_buffer`, of an `Upload` buffer.
    Write,
    /// `read_buffer`, of a `Readback` buffer.
    Read,
    /// `flush_buffer`, of an `Upload` buffer.
    Flush,
    /// `invalidate_buffer`, of a `Readback` buffer.
    Invalidate,
}

/// A host lend in progress: its range, removed by the second hold when the lend ends,
/// however the caller's closure ends.
struct Lend<'a> {
    shared: &'a Shared,
    buffer: BufferHandle,
    start: u64,
    end: u64,
}

impl Drop for Lend<'_> {
    fn drop(&mut self) {
        let mut records = self.shared.records();
        // After a destroy the handle resolves to nothing, and the hold changes nothing.
        if let Some(rec) = records.buffers.get_mut(self.buffer) {
            rec.host.remove_one(self.start, self.end);
        }
    }
}
