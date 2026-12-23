//! The device: what every handle resolves to, the records and their locks, and the calls of
//! `Device`.

use core::any::Any;
use core::ops::{Deref, DerefMut};
use core::time::Duration;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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

use crate::archive::Cache;
use crate::convert;
use crate::encoder::{CommandBuffer, Gate, MetalEncoder};
use crate::heap::{self, Buffer, Heap, Sampler, Texture};
use crate::holders::Holders;
use crate::pipeline::{self, Reads};
use crate::raw::{self, Committed, Event, Mtl, QUEUE_NAMES, Queue, RAW_QUEUES, none, unsupported};
use crate::records::{
    BlockRec, BufferRec, ImageRec, PipelineRec, QUEUES, Records, Stamps, TimelineRec, queue_index,
    stale,
};
use crate::surface::{self, Surface, View};
use crate::swapchain::MetalSwapchain;
use crate::table::Table;
use crate::timing::{self, Decision, QueueView, Timed, TimedSubmit};
use crate::{lock, submit, wait};

/// The largest extent of a texture a side on every Apple family of the Metal 3 family, and
/// the most layers of an array texture ("Metal feature set tables").
pub(crate) const TEXTURE_SIDE_MAX: u32 = 16384;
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

    /// A drawable's texture as an image: one mip and one layer, in no block.
    pub(crate) fn drawable(
        texture: Mtl<Texture>,
        format: Format,
        extent: Extent,
        usage: ImageUsage,
    ) -> Self {
        Self {
            texture,
            view: None,
            block: None,
            format,
            extent,
            mips: 1,
            layers: 1,
            usage,
            memoryless_request: false,
            memoryless: false,
        }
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

/// A submit's command buffers, committed and not seen to end, and what they reach: each
/// object its encoders resolved, their gates and the events of its points. Kept so that no
/// destroy, reset or drop releases what a command buffer may still use, a destroy after a
/// loss among them: `useResource` does not retain what it is given (`MTLRenderCommandEncoder.h`),
/// and a loss stops no command buffer.
pub(crate) struct Flight {
    pub(crate) seq: u64,
    /// The submit's signals, by which `MetalDevice::gpu_time` names it once it has ended.
    pub(crate) signals: Vec<TimelinePoint>,
    pub(crate) buffers: Vec<Committed>,
    #[expect(dead_code, reason = "held for its drop, once the command buffers end")]
    pub(crate) reached: Vec<Arc<dyn Any + Send + Sync>>,
    #[expect(dead_code, reason = "held for its drop, once the command buffers end")]
    pub(crate) gates: Vec<Mtl<Gate>>,
}

/// One queue's submits not seen to end, in their stamps' order: what the device reads a loss
/// from.
type InFlight = VecDeque<Flight>;

/// What the records' lock guards: the records, each queue's command buffers in flight, which
/// a submit adds to in its hold after its commits and a read of the queue takes from, and
/// each queue's submits seen to end with their GPU intervals, which the same read adds to.
/// It reads as the records.
pub(crate) struct Held {
    records: Records,
    in_flight: [InFlight; RAW_QUEUES],
    timed: [Timed; RAW_QUEUES],
}

impl Deref for Held {
    type Target = Records;

    fn deref(&self) -> &Records {
        &self.records
    }
}

impl DerefMut for Held {
    fn deref_mut(&mut self) -> &mut Records {
        &mut self.records
    }
}

/// The most command buffers a command queue holds uncompleted. Each queue is opened with it
/// (`raw::open`), and the device refuses one more rather than ask Metal for it, which would
/// block until one completes: three frames in flight, each of up to 85 command buffers on a
/// queue, a submit's one and one for each of its encoders that recorded a command.
pub(crate) const COMMAND_BUFFERS_MAX: usize = 256;

/// What a device, its encoders and its submits share.
///
/// The locks, in the one order any call takes them: a queue's (`queues`) or the heap's
/// (`heap_state`), never both; then the records' (`records`); then one entry's, a handle's
/// in a table or a heap slot's (`slots`). The pipeline cache's (`cache`) and the surface's
/// (`surface`) are leaves, taken with no other held. Recording takes an entry's lock alone. No
/// lock but a queue's, the heap's or the pipeline cache's is held across a driver call, and none
/// across a wait or the caller's closure. A destroying call is one: the last count of a driver
/// object is dropped once the records', entry and slot locks are given up. `SAFETY.md`,
/// "Locks", lists the calls that take each.
pub(crate) struct Shared {
    pub(crate) device: Mtl<raw::Device>,
    pub(crate) caps: Capabilities,
    info: DeviceInfo,
    /// The command queue of each records queue: graphics, compute, and present, which a
    /// device with a surface alone gives the present role.
    pub(crate) raw_queues: [Mtl<Queue>; RAW_QUEUES],
    /// Each queue's own event: the stamp of the last submit whose command buffers all ended.
    pub(crate) events: [Mtl<Event>; RAW_QUEUES],
    /// Each command queue's command buffers the device made and has not given back: counted
    /// as an encoder's first command or a submit makes one, given back as an encoder lets an
    /// uncommitted one go, a refused submit lets its first go, or a read of the queue finds a
    /// submit's all ended. Never past [`COMMAND_BUFFERS_MAX`], so no call blocks in Metal. A
    /// buffer is given back once it has ended, though another read may still hold a count of
    /// it: a completed buffer still held takes no place in Metal's bound on the M1, which is
    /// measured, not documented (`SAFETY.md`, "Committed command buffers").
    live: [AtomicUsize; RAW_QUEUES],
    /// Taken by a submit through its checks, its driver calls and its hold after.
    pub(crate) queues: [Mutex<()>; QUEUES],
    heap_state: Mutex<HeapState>,
    pub(crate) heap: Heap,
    pub(crate) records: Mutex<Held>,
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
    pub(crate) cache: Cache,
    /// Whether a swapchain sized now takes copies into its drawables' usage: from the
    /// `swapchain-copies` feature, and turned off by `MetalDevice::set_swapchain_copies`.
    copies: AtomicBool,
    /// The window tests' switches (`MetalDevice::set_acquire_hook`,
    /// `MetalDevice::set_present_hook`).
    #[cfg(feature = "swapchain-copies")]
    switches: Switches,
    /// The layer the device presents to, if it was made with one ([`Self::surface`]). Last:
    /// dropped after every object above, it takes the layer out of its view and then lets the
    /// window go. The last holder that leaks the device takes it out first ([`Self::leak`]).
    /// Behind a leaf lock, taken by a swapchain's making and by that take, never by a frame, and
    /// held across no driver call.
    surface: Mutex<Option<Arc<Surface>>>,
}

/// The window tests' switches, each behind a leaf lock no driver call is made under.
#[cfg(feature = "swapchain-copies")]
#[derive(Default)]
struct Switches {
    /// Called inside each acquire, with no lock held, just before `nextDrawable`.
    acquire: Mutex<Option<Hook>>,
    /// Called inside each present, under the present queue's lock, before its commits.
    present: Mutex<Option<Hook>>,
}

/// A window test's call inside an acquire or a present.
#[cfg(feature = "swapchain-copies")]
pub(crate) type Hook = Arc<dyn Fn() + Send + Sync>;

impl Shared {
    pub(crate) fn records(&self) -> MutexGuard<'_, Held> {
        lock(&self.records)
    }

    /// A new holder of the device: an encoder.
    pub(crate) fn hold(self: &Arc<Self>) -> Arc<Self> {
        self.holders.hold();
        Arc::clone(self)
    }

    /// A holder's drop. The last waits for every queue to complete what it was given, as the
    /// contract's last drop waits for every submit, then for each command buffer it kept to
    /// end, then for one committed after all of them on each queue it gave work, so that
    /// shader validation's report of each is written first ([`Self::end_last`]). One made
    /// while the thread unwinds a panic with a submit pending leaks the device instead
    /// ([`Self::leak`]).
    ///
    /// After a loss it waits for nothing: a command buffer behind the one that failed waits
    /// for an event nothing will signal until the GPU's watchdog fails it too, about five
    /// seconds later. It reads whether every kept command buffer has ended, and where one has
    /// not, it leaks the device.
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
                self.leak();
                return;
            }
        }
        for queue in 0..RAW_QUEUES {
            let received = self.records().queues[queue].received;
            let _ = self.wait_queue(queue, received, None);
            if self.records().lost {
                break;
            }
            // The queue's event passes a submit as its last command buffer runs its signal,
            // before that buffer ends, and a read of the queue lets a buffer go once its
            // status reads completed, which Metal sets before it writes shader validation's
            // report of a fault among it. Each kept buffer is waited for to its end, then one
            // committed after all of them, so that no such report is left to be written after
            // the device's objects go, or after the process exits.
            for buffer in &self.kept(queue) {
                // SAFETY: a committed buffer; a wait blocks this thread alone.
                unsafe { buffer.waitUntilCompleted() };
            }
            if received > 0 {
                self.end_last(queue);
            }
            let _ = self.read_queue(queue);
        }
        if self.records().lost {
            let unended = (0..RAW_QUEUES)
                .flat_map(|queue| self.kept(queue))
                .any(|buffer| !ended(buffer.status()));
            if unended {
                self.leak();
            }
        }
    }

    /// Leaks the device, for its last holder, but for its surface (D195). What a command buffer
    /// reaches through the heap's argument buffer, the placeholder and the samplers, is the
    /// device's, and Metal keeps none of it for the command buffer, so every object of the
    /// device lives for the life of the process. No command buffer reaches the surface: one
    /// that draws or copies into a drawable's image was given it as an attachment or a copy's
    /// image, which Metal retains for it and a kept submit counts, and no heap slot names one,
    /// its usage holding no `SAMPLED`. So the layer leaves its view and the window is let go,
    /// as where nothing leaks (`Surface`'s drop), and nothing is waited for. The surface's count
    /// of the layer alone is leaked with the device, for a present left unended
    /// ([`Surface::keep_layer`]).
    fn leak(self: &Arc<Self>) {
        core::mem::forget(Arc::clone(self));
        // The swapchain, which alone keeps another count of the surface, gives it up before its
        // hold of the device, so this count is the last. It is dropped once the lock is given up.
        let surface = lock(&self.surface).take();
        if let Some(surface) = surface {
            surface.keep_layer();
        }
    }

    /// The device's surface, counted once more, if it was made with one: for the swapchain's
    /// making. A count kept must be given up before its keeper lets go of the device.
    pub(crate) fn surface(&self) -> Option<Arc<Surface>> {
        lock(&self.surface).clone()
    }

    /// Commits an empty command buffer to `queue` and waits for it to end. Metal ends a queue's
    /// command buffers one at a time, in the order they were committed: it sets one's status,
    /// writes shader validation's report of it, runs its completed handlers, and only then ends the
    /// next, and `waitUntilCompleted` returns once its buffer's handlers have run: what the M1
    /// shows, not what Apple documents (`README.md`, "Locks", the drop that waits). So once it
    /// returns, every command buffer committed to the queue before it has ended with its report
    /// written, those a read of the queue let go of among them. A queue whose bound of command
    /// buffers is all still kept gives none to commit; its last committed is then among the kept
    /// ones the caller waited for, which orders the rest the same way.
    ///
    /// Load-bearing for the gate's residency evidence: shader validation writes its report of
    /// a buffer's non-resident load as that buffer ends, so a test that returns before its last
    /// buffer has ended may pass with the report unwritten; the drop's wait for this buffer is
    /// what puts every report on standard error before the process exits.
    fn end_last(&self, queue: usize) {
        let _ = self.read_queue(queue);
        let Ok(buffer) = self.command_buffer(queue) else { return };
        {
            // Every commit is made under its queue's lock.
            let _queue = lock(&self.queues[queue]);
            buffer.commit();
        }
        // SAFETY: a committed buffer; a wait blocks this thread alone.
        unsafe { buffer.waitUntilCompleted() };
        drop(buffer);
        self.give_back(queue, 1);
    }

    /// The command buffers `queue` keeps, each counted once more, taken under the records'
    /// lock for a driver call made after it.
    fn kept(&self, queue: usize) -> Vec<Retained<CommandBuffer>> {
        self.records().in_flight[queue]
            .iter()
            .flat_map(|flight| &flight.buffers)
            .map(|buffer| buffer.0.clone())
            .collect()
    }

    /// The records queue a role's submits go to.
    pub(crate) fn queue_of(&self, role: QueueRole) -> usize {
        queue_index(self.caps.queues.serving(role))
    }

    /// Reads from the driver the stamp of the last submit to `queue` whose command buffers
    /// have all ended, and marks the device lost where a command buffer it kept ended in
    /// error. A submit's buffers are kept until the event has passed it and each has ended,
    /// so that the error of one is read wherever it is: those read are of the submits the
    /// event has passed and of the first it has not, whose error stops the event short of
    /// it. A later submit's error is read once the event reaches the one before it.
    ///
    /// No lock is held across a driver call (architecture section 3): the kept buffers are
    /// counted once more under the records' lock, their status read with none held, and the
    /// submits found ended taken out in a second hold. Their count is given back once this
    /// read's counts of them are dropped; another read, of this queue or of `gpu_time`, may
    /// hold counts of the same buffers past that, which is sound while a completed buffer
    /// takes no place in Metal's bound (the `live` field).
    pub(crate) fn read_queue(&self, queue: usize) -> Option<u64> {
        let value = raw::value(&self.events[queue]);
        let kept: Vec<(u64, Vec<Retained<CommandBuffer>>)> = self.records().in_flight[queue]
            .iter()
            .take_while(|flight| flight.seq <= value.saturating_add(1))
            .map(|flight| (flight.seq, flight.buffers.iter().map(|b| b.0.clone()).collect()))
            .collect();
        let mut failed = false;
        let mut contiguous = true;
        // The submits found ended, in their order, each with its GPU interval.
        let mut spans = Vec::new();
        for (seq, buffers) in &kept {
            let statuses: Vec<MTLCommandBufferStatus> =
                buffers.iter().map(|buffer| buffer.status()).collect();
            failed |= statuses.contains(&MTLCommandBufferStatus::Error);
            contiguous &= *seq <= value && statuses.into_iter().all(ended);
            if contiguous {
                spans.push((*seq, span(buffers)));
            }
        }
        if failed {
            self.mark_lost();
        }
        if let Some(&(through, _)) = spans.last() {
            let mut taken = Vec::new();
            {
                let mut held = self.records();
                let Held { in_flight, timed, .. } = &mut *held;
                let (in_flight, timed) = (&mut in_flight[queue], &mut timed[queue]);
                while let Some(flight) = in_flight.pop_front_if(|flight| flight.seq <= through) {
                    // At the front at this read's first hold, so its span was read: one kept
                    // since is stamped past `through`.
                    let span = spans.iter().find(|(seq, _)| *seq == flight.seq).and_then(|s| s.1);
                    let signals = flight.signals.clone();
                    timed.keep(TimedSubmit { signals, span });
                    taken.push(flight);
                }
            }
            let count = taken.iter().map(|flight| flight.buffers.len()).sum();
            drop(taken);
            drop(kept);
            self.give_back(queue, count);
        }
        Some(value)
    }

    /// Reads every queue's completed value, each queue the layout gives its own once.
    pub(crate) fn read_queues(&self) -> [Option<u64>; QUEUES] {
        let mut read = [None; QUEUES];
        read[0] = self.read_queue(0);
        if self.caps.queues.compute == QueuePath::Own {
            read[1] = self.read_queue(1);
        }
        if self.caps.queues.present == QueuePath::Own {
            read[2] = self.read_queue(2);
        }
        read
    }

    /// Reads from the driver, outside the records' lock, the value a timeline has reached, if
    /// its handle resolves. Every signal of a timeline is the device's, so the value is one a
    /// submit or a host signal gave it.
    pub(crate) fn read_timeline(&self, timeline: TimelineHandle) -> Option<(TimelineHandle, u64)> {
        let object = self.timelines.resolve(timeline)?;
        Some((timeline, raw::value(&object.event)))
    }

    /// Marks the device lost.
    pub(crate) fn mark_lost(&self) {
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

    /// Waits until `queue` has completed the submit stamped `seq`: as `wait_event`, and
    /// `Some(false)` at once on a device known lost.
    pub(crate) fn wait_queue(
        &self,
        queue: usize,
        seq: u64,
        deadline: Option<Instant>,
    ) -> Option<bool> {
        {
            let records = self.records();
            if records.queues[queue].known >= seq {
                return Some(true);
            }
            if records.lost {
                return Some(false);
            }
        }
        self.wait_event(&self.events[queue], seq, deadline)
    }

    /// The records after the queues' completed values are read and folded in.
    pub(crate) fn settled(&self) -> MutexGuard<'_, Held> {
        let read = self.read_queues();
        let mut records = self.records();
        records.fold(&read, &[]);
        records
    }

    /// Takes out the retired samplers no pending submit may read, to be released once the
    /// records' lock is given up. After a loss a submit stays pending, and its samplers are
    /// kept with the device.
    fn reap(state: &mut HeapState, records: &Records) -> Vec<Mtl<Sampler>> {
        let mut reaped = Vec::new();
        let retired = core::mem::take(&mut state.retired);
        for (stamps, sampler) in retired {
            if records.pending(&stamps) {
                state.retired.push((stamps, sampler));
            } else {
                reaped.push(sampler);
            }
        }
        reaped
    }

    /// A new command buffer of `queue`, counted, or `ResourceExhausted` where the device has
    /// [`COMMAND_BUFFERS_MAX`] of the queue's it has not given back: Metal would block for one
    /// more until one completes. Made in a pool of its own, so that the count the caller
    /// holds is the only one and its drop releases the buffer.
    pub(crate) fn command_buffer(&self, queue: usize) -> Result<Retained<CommandBuffer>> {
        // AcqRel, and Release in `give_back`: a read's sight of a submit's command buffers
        // ended, and the release of its own counts of them, happen before the call into Metal
        // their place allows; another read may release its counts later, which an ended
        // buffer's place in Metal's bound does not wait for (the `live` field).
        let counted = self.live[queue]
            .try_update(Ordering::AcqRel, Ordering::Acquire, |live| {
                (live < COMMAND_BUFFERS_MAX).then_some(live + 1)
            })
            .is_ok();
        if !counted {
            return Err(Error::new(
                ErrorKind::ResourceExhausted,
                format!(
                    "the {} command queue holds {COMMAND_BUFFERS_MAX} command buffers the device \
                     has not seen end",
                    QUEUE_NAMES[queue]
                ),
            ));
        }
        let made = objc2::rc::autoreleasepool(|_| self.raw_queues[queue].commandBuffer());
        made.ok_or_else(|| {
            self.give_back(queue, 1);
            none("commandBuffer")
        })
    }

    /// Gives back `count` command buffers of `queue` the device has let go of: each released
    /// uncommitted, or seen ended. Called once this read's counts of them are dropped; another
    /// read may still hold counts of ended ones (the `live` field).
    pub(crate) fn give_back(&self, queue: usize, count: usize) {
        if count > 0 {
            self.live[queue].fetch_sub(count, Ordering::Release);
        }
    }

    /// Whether a swapchain sized now takes copies into its drawables' usage.
    pub(crate) fn copies(&self) -> bool {
        // Relaxed: as `MetalDevice::set_swapchain_copies`'s.
        self.copies.load(Ordering::Relaxed)
    }

    /// The call each acquire makes just before `nextDrawable`, if the window tests set one.
    #[cfg(feature = "swapchain-copies")]
    pub(crate) fn acquire_hook(&self) -> Option<Hook> {
        lock(&self.switches.acquire).clone()
    }

    /// The call each present makes under the present queue's lock, if the window tests set
    /// one; read before the present takes the lock.
    #[cfg(feature = "swapchain-copies")]
    pub(crate) fn present_hook(&self) -> Option<Hook> {
        lock(&self.switches.present).clone()
    }

    /// Keeps a submit's command buffers, committed, and what they reach, in the hold after
    /// its commits.
    pub(crate) fn keep(records: &mut Held, queue: usize, flight: Flight) {
        records.in_flight[queue].push_back(flight);
    }

    /// One reading of `frame`'s GPU time (`MetalDevice::gpu_time`), after a read of every
    /// queue, in one hold of the records (`timing::decide`): the time, a refusal, or the
    /// command buffers to wait for where every submit kept is past its queue's event and some
    /// are not yet read as ended.
    fn read_frame(&self, frame: &[TimelinePoint]) -> Result<Reading> {
        let read = self.read_queues();
        let held = self.records();
        let queues: [QueueView<'_>; RAW_QUEUES] = core::array::from_fn(|queue| QueueView {
            name: QUEUE_NAMES[queue],
            passed: read[queue].unwrap_or(0),
            unended: held.in_flight[queue]
                .iter()
                .map(|flight| (flight.seq, &flight.signals[..]))
                .collect(),
            timed: &held.timed[queue],
        });
        Ok(match timing::decide(frame, &held.records, &queues)? {
            Decision::Time(time) => Reading::Time(time),
            Decision::Wait => Reading::Ending(
                held.in_flight
                    .iter()
                    .flatten()
                    .flat_map(|flight| &flight.buffers)
                    .map(|buffer| buffer.0.clone())
                    .collect(),
            ),
        })
    }
}

/// What a device presents to.
enum Target {
    /// The window's view, read on the main thread.
    Window(View),
    /// A layer no window shows.
    Headless,
}

/// What one reading of a frame's GPU time found.
enum Reading {
    Time(Option<Duration>),
    /// The command buffers of the submits their queue's event has passed and no read has
    /// seen end: past their last command, ending.
    Ending(Vec<Retained<CommandBuffer>>),
}

/// Whether a command buffer of `status` has ended, completed or in error.
fn ended(status: MTLCommandBufferStatus) -> bool {
    matches!(status, MTLCommandBufferStatus::Completed | MTLCommandBufferStatus::Error)
}

/// The earliest GPU start and the latest GPU end over the command buffers of a submit's
/// encoders, all ended, in the host's seconds; `None` for a submit of its head alone. The
/// head (`submit.rs`), first, is left out: it waits for the submit's waits and signals its
/// encoders' gates, and its moment on the GPU, before the chain's start, is no work of the
/// submit's. A buffer whose `GPUEndTime` reads zero, which `MTLCommandBuffer.h` gives before
/// its completion, is left out too, as unread.
fn span(buffers: &[Retained<CommandBuffer>]) -> Option<(f64, f64)> {
    buffers
        .get(1..)
        .unwrap_or_default()
        .iter()
        .filter_map(|buffer| {
            // SAFETY: an ended command buffer, encoded no more; both are atomic properties
            // Metal sets (`SAFETY.md`, "Committed command buffers"). Apple documents no order
            // between its status and its times; on the M1 none read zero, and none an end
            // before its start, once the status read ended, in 4 threads' 5,000 blits each and
            // in 170 readings of `gpu_time` (the review of lane metal-suite).
            let (start, end) = unsafe { (buffer.GPUStartTime(), buffer.GPUEndTime()) };
            (end > 0.0).then_some((start, end))
        })
        .reduce(|(start, end), (s, e)| (start.min(s), end.max(e)))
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
    /// error. A pipeline cache in the request is checked against the device's identity, and its
    /// payload, a binary archive, opened by Metal from a private file that is gone when this
    /// returns; while the environment turns shader validation on, no archive is opened and one
    /// that is given is rejected (the README, "The pipeline cache").
    ///
    /// A request with a surface makes a `CAMetalLayer` the sublayer of its AppKit window's
    /// view, which the device's swapchain presents to, and gives the present role a command
    /// queue of its own (`Capabilities::queues.present` `Own`). It is called on the main
    /// thread, AppKit's; the layer is taken out of the view on the main thread once the
    /// last of the device, its encoders and its swapchain is dropped, at once where that is
    /// the main thread and from the main thread's queue otherwise (the README, "The layer's
    /// threads").
    ///
    /// # Errors
    ///
    /// `ErrorKind::Unsupported` for a surface whose window handle is unavailable or not
    /// AppKit's, or that is given off the main thread, each refused before any layer is made;
    /// where there is no Metal device; for a device without tier 2 argument buffers, the
    /// Metal 3 family or an Apple family (each one it lacks named in the message); for a heap
    /// or sampler table of no entries, a heap past 500,000 entries, or a sampler table that
    /// with its placeholder passes the device's `maxArgumentBufferSamplerCount`.
    /// `ErrorKind::NotFound` for an adapter no device's name contains.
    /// `ErrorKind::ResourceExhausted` where the driver makes no queue, event or argument
    /// buffer. A pipeline cache that fails a check starts the cache empty and is no error.
    pub fn new(request: DeviceRequest) -> Result<Self> {
        objc2::rc::autoreleasepool(|_| {
            let view = request.surface.as_ref().map(surface::read).transpose()?;
            Self::open(&request, view.map(Target::Window))
        })
    }

    /// Makes a device as [`new`](Self::new) does that presents to a `CAMetalLayer` no
    /// window shows, for tests that need a swapchain and no window, on any thread. Its
    /// swapchain's images reach no display, and it reports no display times.
    ///
    /// # Errors
    ///
    /// As [`new`](Self::new)'s; `ErrorKind::InvalidData` for a request that names a window,
    /// which is the caller's error.
    pub fn headless(request: DeviceRequest) -> Result<Self> {
        if request.surface.is_some() {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "a headless device of a request that names a window",
            ));
        }
        objc2::rc::autoreleasepool(|_| Self::open(&request, Some(Target::Headless)))
    }

    fn open(request: &DeviceRequest, target: Option<Target>) -> Result<Self> {
        let opened = raw::open(request, target.is_some())?;
        let surface = target.map(|target| match target {
            Target::Window(view) => Surface::on_view(view, &opened.device),
            Target::Headless => Surface::headless(&opened.device),
        });
        let caps = opened.caps;
        let heap = Heap::new(&opened.device, caps.heap_slots, caps.samplers)?;
        let (cache, start) =
            Cache::open(&opened.device, &opened.info.adapter, &request.pipeline_cache);
        let shared = Shared {
            device: opened.device,
            caps,
            info: opened.info,
            raw_queues: opened.queues,
            events: opened.events,
            live: [AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0)],
            queues: [Mutex::new(()), Mutex::new(()), Mutex::new(())],
            heap_state: Mutex::new(HeapState {
                samplers: (0..caps.samplers).map(|_| None).collect(),
                retired: Vec::new(),
            }),
            heap,
            records: Mutex::new(Held {
                records: Records::new(caps.heap_slots, caps.samplers, start),
                in_flight: [VecDeque::new(), VecDeque::new(), VecDeque::new()],
                timed: [Timed::new(), Timed::new(), Timed::new()],
            }),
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
            copies: AtomicBool::new(cfg!(feature = "swapchain-copies")),
            #[cfg(feature = "swapchain-copies")]
            switches: Switches::default(),
            surface: Mutex::new(surface.map(Arc::new)),
        };
        Ok(Self { shared: Arc::new(shared) })
    }

    /// Whether a swapchain sized after this call has copies in its drawables' usage, which
    /// the `swapchain-copies` feature turns on: off, its drawables are colour attachments
    /// alone and the layer `framebufferOnly`, as the contract names them, for a window test
    /// that presents as a shipped build does.
    #[doc(hidden)]
    #[cfg(feature = "swapchain-copies")]
    pub fn set_swapchain_copies(&self, on: bool) {
        // Relaxed: read by a later `create_swapchain` or `resize`, which the caller orders
        // after this call.
        self.shared.copies.store(on, Ordering::Relaxed);
    }

    /// Sets the call each acquire makes where it waits, just before `nextDrawable`, with no
    /// lock held, or takes it away. For the window tests' acquire held where it waits: the
    /// layer does not make `nextDrawable` wait out its bound on demand, since it vends
    /// drawables past its cap, held or not (the README's "The swapchain").
    #[doc(hidden)]
    #[cfg(feature = "swapchain-copies")]
    pub fn set_acquire_hook(&self, hook: Option<Arc<dyn Fn() + Send + Sync>>) {
        let before = core::mem::replace(&mut *lock(&self.shared.switches.acquire), hook);
        drop(before);
    }

    /// Sets the call each present makes under the present queue's lock, before its commits,
    /// or takes it away. For the window tests' present held inside its queue.
    #[doc(hidden)]
    #[cfg(feature = "swapchain-copies")]
    pub fn set_present_hook(&self, hook: Option<Arc<dyn Fn() + Send + Sync>>) {
        let before = core::mem::replace(&mut *lock(&self.shared.switches.present), hook);
        drop(before);
    }

    /// What the device holds, for the unit tests' calls below the contract.
    #[cfg(test)]
    pub(crate) fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// The GPU time of a frame (decision 5.17 of the milestone 3 plan): from the earliest GPU
    /// start to the latest GPU end over the command buffers of the encoders of the submits
    /// that signal `frame`'s points, each point naming the one submit that signals it. A frame
    /// of several submits is named by a point of each: one named by its last submit alone
    /// reads that submit's time, or `None` where the others overlap it. `None` where the
    /// interval overlaps the interval of another submit on either queue, whose time would be
    /// counted in it. A frame whose submits' encoders recorded no command reads zero.
    ///
    /// Read once the frame has ended and before the next is submitted: the device keeps the
    /// intervals of each queue's latest 256 submits seen to end, and a frame read while
    /// another submit runs, or is being made, is refused until that one ends. Each submit's
    /// first command buffer, which waits for its waits, is left out; Metal's interval of a
    /// command buffer leaves out a wait for an event at its start and the time queued behind
    /// another command buffer, and counts a wait in its middle (the plan's decision 5.17). Each
    /// encoder that recorded a command is a command buffer of its own, whose hand-off from the
    /// one before the interval counts, about 33 us each on the M1 (the README's "Records");
    /// the time of another process's work in the interval is not seen.
    ///
    /// # Errors
    ///
    /// `ErrorKind::InvalidData` for a frame of no points. `ErrorKind::NotFound` for a point
    /// that no submit the device keeps signals: a host signal's, one never signalled, or one
    /// of a submit let go past the 256; and for a frame that began before the end of a submit
    /// either queue let go past the 256, whose overlap is no longer known. [`Rule::Pending`]
    /// where a submit of the frame has not completed, or another submit on either queue has
    /// not, or is being made, whose interval is not yet known. `ErrorKind::DeviceLost`.
    pub fn gpu_time(&self, frame: &[TimelinePoint]) -> Result<Option<Duration>> {
        objc2::rc::autoreleasepool(|_| {
            let shared = &*self.shared;
            let ending = match shared.read_frame(frame)? {
                Reading::Time(time) => return Ok(time),
                Reading::Ending(ending) => ending,
            };
            for buffer in &ending {
                // SAFETY: a committed buffer of a submit its queue's event has passed, so past
                // its last command; a wait blocks this thread alone.
                unsafe { buffer.waitUntilCompleted() };
            }
            drop(ending);
            // Each buffer waited for has ended and reads so; one still ending is of a submit
            // kept since the first reading.
            match shared.read_frame(frame)? {
                Reading::Time(time) => Ok(time),
                Reading::Ending(_) => Err(Rule::Pending.refuse(
                    "the GPU time of a frame while a submit made as it was read is ending, whose \
                     interval the frame's may overlap",
                )),
            }
        })
    }

    fn records(&self) -> MutexGuard<'_, Held> {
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
        objc2::rc::autoreleasepool(|_| {
            self.shared.let_go();
        })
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
        objc2::rc::autoreleasepool(|_| {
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
            let address = if desc.usage.contains(BufferUsage::DEVICE_ADDRESS) {
                buffer.gpuAddress()
            } else {
                0
            };
            let object =
                BufferObj { buffer: Mtl::new(buffer), size: desc.size, usage: desc.usage, address };
            let handle = {
                let mut records = self.records();
                alive(&records)?;
                records.buffers.insert(BufferRec::new(desc.size, desc.memory))?
            };
            self.shared.buffers.insert(handle, Arc::new(object));
            Ok(handle)
        })
    }

    fn destroy_buffer(&self, buffer: BufferHandle) -> Result<()> {
        objc2::rc::autoreleasepool(|_| {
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
        })
    }

    fn buffer_address(&self, buffer: BufferHandle) -> Result<u64> {
        objc2::rc::autoreleasepool(|_| {
            let records = self.records();
            alive(&records)?;
            records.buffers.live(buffer, "a buffer")?;
            let object = self.shared.buffers.resolve(buffer).ok_or_else(|| stale("a buffer"))?;
            if !object.usage.contains(BufferUsage::DEVICE_ADDRESS) {
                return Err(Rule::Usage.refuse("the address of a buffer without DEVICE_ADDRESS"));
            }
            Ok(object.address)
        })
    }

    fn write_buffer(
        &self,
        buffer: BufferHandle,
        offset: u64,
        len: u64,
        fill: &mut dyn FnMut(&mut [u8]),
    ) -> Result<()> {
        objc2::rc::autoreleasepool(|_| {
            let (object, end) = self.host_access(buffer, offset, len, Access::Write)?;
            let lend = Lend { shared: &self.shared, buffer, start: offset, end };
            let mut bytes = vec![0; usize::try_from(len).unwrap_or(usize::MAX)];
            fill(&mut bytes);
            object.write(offset, &bytes);
            drop(lend);
            Ok(())
        })
    }

    fn read_buffer(
        &self,
        buffer: BufferHandle,
        offset: u64,
        len: u64,
        read: &mut dyn FnMut(&[u8]),
    ) -> Result<()> {
        objc2::rc::autoreleasepool(|_| {
            let (object, end) = self.host_access(buffer, offset, len, Access::Read)?;
            let lend = Lend { shared: &self.shared, buffer, start: offset, end };
            let bytes = object.read(offset, len);
            read(&bytes);
            drop(lend);
            Ok(())
        })
    }

    fn flush_buffer(&self, buffer: BufferHandle, offset: u64, len: u64) -> Result<()> {
        objc2::rc::autoreleasepool(|_| {
            // Checked as null checks it; shared storage is coherent, so nothing reaches the
            // driver.
            self.host_access(buffer, offset, len, Access::Flush).map(drop)
        })
    }

    fn invalidate_buffer(&self, buffer: BufferHandle, offset: u64, len: u64) -> Result<()> {
        objc2::rc::autoreleasepool(|_| {
            self.host_access(buffer, offset, len, Access::Invalidate).map(drop)
        })
    }

    fn create_image(&self, desc: &ImageDesc<'_>) -> Result<ImageHandle> {
        objc2::rc::autoreleasepool(|_| {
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
                    let storage = if memoryless {
                        MTLStorageMode::Memoryless
                    } else {
                        MTLStorageMode::Private
                    };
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
                records.images.insert(ImageRec::new(placed))?
            };
            self.shared.images.insert(handle, Arc::new(object));
            Ok(handle)
        })
    }

    fn destroy_image(&self, image: ImageHandle) -> Result<()> {
        objc2::rc::autoreleasepool(|_| {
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
            if rec.swapchain {
                return Err(Rule::Swapchain.refuse("a destroy of a swapchain's image"));
            }
            let placed = rec.placed;
            records.images.remove(image);
            if let Some(block) = placed.and_then(|block| records.blocks.get_mut(block)) {
                block.images -= 1;
            }
            drop(records);
            self.shared.images.remove(image);
            Ok(())
        })
    }

    fn image_memoryless(&self, image: ImageHandle) -> Result<bool> {
        objc2::rc::autoreleasepool(|_| {
            let records = self.records();
            alive(&records)?;
            records.images.live(image, "an image")?;
            let object = self.shared.images.resolve(image).ok_or_else(|| stale("an image"))?;
            Ok(object.memoryless)
        })
    }

    fn image_placement(&self, desc: &ImageDesc<'_>) -> Result<Placement> {
        objc2::rc::autoreleasepool(|_| {
            alive(&self.records())?;
            Self::check_image(desc)?;
            let made = Self::placed_descriptor(desc)?;
            let needs = self.shared.device.heapTextureSizeAndAlignWithDescriptor(&made);
            Ok(Placement { size: needs.size as u64, alignment: needs.align.max(1) as u64 })
        })
    }

    fn create_memory_block(&self, desc: &MemoryBlockDesc<'_>) -> Result<MemoryBlockHandle> {
        objc2::rc::autoreleasepool(|_| {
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
            let object = BlockObj { heap: Mtl::new(heap), fences: [fence()?, fence()?, fence()?] };
            let handle = {
                let mut records = self.records();
                alive(&records)?;
                records.blocks.insert(BlockRec { size: desc.size, images: 0 })?
            };
            self.shared.blocks.insert(handle, Arc::new(object));
            Ok(handle)
        })
    }

    fn destroy_memory_block(&self, block: MemoryBlockHandle) -> Result<()> {
        objc2::rc::autoreleasepool(|_| {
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
        })
    }

    fn write_heap_slot(&self, slot: HeapSlot, image: ImageHandle) -> Result<()> {
        objc2::rc::autoreleasepool(|_| self.heap_write(slot, Some(image)))
    }

    fn clear_heap_slot(&self, slot: HeapSlot) -> Result<()> {
        objc2::rc::autoreleasepool(|_| self.heap_write(slot, None))
    }

    fn create_sampler(&self, desc: &SamplerDesc) -> Result<SamplerIndex> {
        objc2::rc::autoreleasepool(|_| {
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
        })
    }

    fn destroy_sampler(&self, sampler: SamplerIndex) -> Result<()> {
        objc2::rc::autoreleasepool(|_| {
            let shared = &*self.shared;
            let mut state = lock(&shared.heap_state);
            let index = sampler.0 as usize;
            {
                let mut records = shared.settled();
                if !records.samplers.get(index).copied().unwrap_or(false) {
                    return Err(
                        Rule::Destroyed.refuse(format!("sampler {} is not live", sampler.0))
                    );
                }
                if !records.lost && records.any_pending() {
                    return Err(
                        Rule::Pending.refuse("a sampler destroyed while a submit is pending")
                    );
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
        })
    }

    fn create_graphics_pipeline(
        &self,
        desc: &GraphicsPipelineDesc<'_>,
    ) -> Result<GraphicsPipelineHandle> {
        objc2::rc::autoreleasepool(|_| {
            alive(&self.records())?;
            let start = Instant::now();
            let (object, stages) = pipeline::graphics(&self.shared, desc)?;
            let handle = {
                let mut records = self.records();
                alive(&records)?;
                pipeline::count(&mut records.stats, start, stages);
                records.graphics.insert(PipelineRec::default())?
            };
            self.shared.graphics.insert(handle, Arc::new(object));
            Ok(handle)
        })
    }

    fn create_compute_pipeline(
        &self,
        desc: &ComputePipelineDesc<'_>,
    ) -> Result<ComputePipelineHandle> {
        objc2::rc::autoreleasepool(|_| {
            alive(&self.records())?;
            let start = Instant::now();
            let (object, stages) = pipeline::compute(&self.shared, desc)?;
            let handle = {
                let mut records = self.records();
                alive(&records)?;
                pipeline::count(&mut records.stats, start, stages);
                records.compute.insert(PipelineRec::default())?
            };
            self.shared.compute.insert(handle, Arc::new(object));
            Ok(handle)
        })
    }

    fn destroy_graphics_pipeline(&self, pipeline: GraphicsPipelineHandle) -> Result<()> {
        objc2::rc::autoreleasepool(|_| {
            let mut records = self.shared.settled();
            let rec = records.graphics.live(pipeline, "a graphics pipeline")?;
            if !records.lost && records.pending(&rec.stamps) {
                return Err(Rule::Pending.refuse("a pipeline destroyed under a pending submit"));
            }
            records.graphics.remove(pipeline);
            drop(records);
            self.shared.graphics.remove(pipeline);
            Ok(())
        })
    }

    fn destroy_compute_pipeline(&self, pipeline: ComputePipelineHandle) -> Result<()> {
        objc2::rc::autoreleasepool(|_| {
            let mut records = self.shared.settled();
            let rec = records.compute.live(pipeline, "a compute pipeline")?;
            if !records.lost && records.pending(&rec.stamps) {
                return Err(Rule::Pending.refuse("a pipeline destroyed under a pending submit"));
            }
            records.compute.remove(pipeline);
            drop(records);
            self.shared.compute.remove(pipeline);
            Ok(())
        })
    }

    fn pipeline_cache(&self) -> Result<Vec<u8>> {
        objc2::rc::autoreleasepool(|_| {
            alive(&self.records())?;
            self.shared.cache.seal(&self.shared.device)
        })
    }

    fn pipeline_stats(&self) -> PipelineStats {
        self.records().stats
    }

    fn create_timeline(&self, initial: u64) -> Result<TimelineHandle> {
        objc2::rc::autoreleasepool(|_| {
            alive(&self.records())?;
            let event =
                self.shared.device.newSharedEvent().ok_or_else(|| none("newSharedEvent"))?;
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
        })
    }

    fn destroy_timeline(&self, timeline: TimelineHandle) -> Result<()> {
        objc2::rc::autoreleasepool(|_| {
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
                        let promises = submit
                            .signals
                            .iter()
                            .any(|p| p.timeline == timeline && p.value > known);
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
        })
    }

    fn timeline_value(&self, timeline: TimelineHandle) -> Result<u64> {
        objc2::rc::autoreleasepool(|_| {
            let object = {
                let records = self.records();
                alive(&records)?;
                records.timeline(timeline)?;
                self.shared.timelines.resolve(timeline).ok_or_else(|| stale("a timeline"))?
            };
            let value = raw::value(&object.event);
            let mut records = self.records();
            if self.shared.timelines.resolve(timeline).is_some_and(|now| Arc::ptr_eq(&now, &object))
            {
                records.fold_timeline(timeline, value);
                records.settle();
            }
            Ok(value)
        })
    }

    fn signal_timeline(&self, point: TimelinePoint) -> Result<()> {
        objc2::rc::autoreleasepool(|_| {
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
        })
    }

    fn wait_timeline(&self, point: TimelinePoint, timeout: Duration) -> Result<bool> {
        objc2::rc::autoreleasepool(|_| {
            let deadline = wait::deadline(timeout);
            let (object, was_lost) = {
                let records = self.records();
                records.timeline(point.timeline)?;
                let object = self
                    .shared
                    .timelines
                    .resolve(point.timeline)
                    .ok_or_else(|| stale("a timeline"))?;
                (object, records.lost)
            };
            // After a loss a point already reached returns true, at once. Reached is what the
            // event holds, read with no lock held: every value it holds was given it by a command
            // buffer that ran or by a host signal, and a point reached before the loss but not yet
            // folded into the records is reached all the same.
            if was_lost {
                return if raw::value(&object.event) >= point.value {
                    Ok(true)
                } else {
                    Err(lost())
                };
            }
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
        })
    }

    fn create_encoder(&self, queue: QueueRole, label: &str) -> Result<Box<dyn Encoder>> {
        objc2::rc::autoreleasepool(|_| {
            // Read first: a read gives back the queue's ended command buffers, which the new
            // encoder's recording may need, and a recording call reads nothing.
            self.shared.read_queue(self.shared.queue_of(queue));
            alive(&self.records())?;
            let _ = label;
            Ok(Box::new(MetalEncoder::new(&self.shared, queue)?) as Box<dyn Encoder>)
        })
    }

    fn submit(&self, queue: QueueRole, submit: Submit<'_>) -> Result<()> {
        submit::submit(&self.shared, queue, submit)
    }

    fn create_swapchain(&self, desc: &SwapchainDesc) -> Result<Box<dyn Swapchain>> {
        objc2::rc::autoreleasepool(|_| {
            alive(&self.records())?;
            if self.shared.surface().is_none() {
                return Err(unsupported("a swapchain of a device made with no surface"));
            }
            let made = MetalSwapchain::new(&self.shared, desc.extent)?;
            Ok(Box::new(made) as Box<dyn Swapchain>)
        })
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use lactose_rhi_api::{
        BufferCopy, BufferDesc, BufferUsage, HEAP_SLOTS_DEFAULT, Message, MessageSink,
        SAMPLERS_DEFAULT, Sharing,
    };
    use objc2::rc::Weak;

    use super::*;

    /// The patience of a step that must return.
    const PATIENCE: Duration = Duration::from_secs(20);

    struct Silent;

    impl MessageSink for Silent {
        fn message(&self, message: &Message<'_>) {
            panic!("the device sent {message:?}");
        }
    }

    fn request() -> DeviceRequest {
        DeviceRequest {
            adapter: std::env::var("LACTOSE_GPU_ADAPTER").ok(),
            surface: None,
            heap_slots: HEAP_SLOTS_DEFAULT,
            samplers: SAMPLERS_DEFAULT,
            pipeline_cache: Vec::new(),
            messages: Arc::new(Silent),
        }
    }

    fn device() -> MetalDevice {
        MetalDevice::new(request()).expect("a Metal device of the required set")
    }

    /// The bound the backend opens its queues with is Metal's: a thread that asks a queue
    /// holding [`COMMAND_BUFFERS_MAX`] command buffers for one more blocks until one is
    /// released. The device's count refuses that one before Metal is asked.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn metal_blocks_a_command_buffer_past_the_queues_bound() {
        let device = device();
        let shared = Arc::clone(&device.shared);
        let mut held: Vec<_> = objc2::rc::autoreleasepool(|_| {
            (0..COMMAND_BUFFERS_MAX)
                .map(|_| shared.raw_queues[0].commandBuffer().expect("a command buffer"))
                .collect()
        });
        let (made, heard) = mpsc::channel();
        let asking = Arc::clone(&shared);
        std::thread::spawn(move || {
            objc2::rc::autoreleasepool(|_| drop(asking.raw_queues[0].commandBuffer()));
            let _ = made.send(());
        });
        // A second is long past what an unblocked call takes; a loaded machine can only make
        // the call later, never sooner.
        let early = heard.recv_timeout(Duration::from_secs(1));
        assert!(early.is_err(), "Metal made one past the bound of {COMMAND_BUFFERS_MAX}");
        held.pop();
        heard.recv_timeout(PATIENCE).expect("Metal made none once one was released");
        drop(held);
    }

    /// What `read_queue`'s and `gpu_time`'s counts rest on, which Apple does not document: a
    /// command buffer that has completed takes no place in its queue's bound while a count of
    /// it is still held, so a read that gives back the count of buffers another thread still
    /// holds lets no call block in Metal.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn completed_command_buffers_still_held_take_no_place_in_the_queues_bound() {
        let device = device();
        let shared = Arc::clone(&device.shared);
        let held: Vec<_> = objc2::rc::autoreleasepool(|_| {
            (0..COMMAND_BUFFERS_MAX)
                .map(|_| shared.raw_queues[0].commandBuffer().expect("a command buffer"))
                .collect()
        });
        for buffer in &held {
            buffer.commit();
        }
        for buffer in &held {
            // SAFETY: a committed buffer; a wait blocks this thread alone.
            unsafe { buffer.waitUntilCompleted() };
            assert_eq!(buffer.status(), MTLCommandBufferStatus::Completed);
        }
        let (made, heard) = mpsc::channel();
        let asking = Arc::clone(&shared);
        std::thread::spawn(move || {
            objc2::rc::autoreleasepool(|_| drop(asking.raw_queues[0].commandBuffer()));
            let _ = made.send(());
        });
        // Patience, not a bound on the time: an unblocked call returns at once.
        let made = heard.recv_timeout(PATIENCE);
        drop(held);
        assert!(made.is_ok(), "Metal blocked one past {COMMAND_BUFFERS_MAX} completed and held");
    }

    /// A submit stamped and committed on another thread is in no list a reading takes its
    /// intervals from until that thread's next hold keeps it: a frame read in that window is
    /// refused as pending, not read as though nothing ran beside it.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn gpu_time_refuses_a_frame_beside_a_submit_stamped_and_not_kept() {
        let device = device();
        let timeline = device.create_timeline(0).expect("a timeline");
        let frame = TimelinePoint { timeline, value: 1 };
        let none: &mut [Box<dyn Encoder>] = &mut [];
        let submit = Submit { encoders: none, waits: &[], signals: &[frame] };
        device.submit(QueueRole::Graphics, submit).expect("the submit");
        assert!(device.wait_timeline(frame, PATIENCE).expect("the wait"));
        assert_eq!(device.gpu_time(&[frame]).expect("the reading"), Some(Duration::ZERO));
        // Stamped as a submit on the compute queue is, with no keep: its command buffers would
        // be running. Never received, so the device's drop waits for nothing of it.
        device.shared.records().stamp(1, &[], &[]);
        let read = device.gpu_time(&[frame]);
        assert!(
            read.as_ref().is_err_and(|error| Rule::of(error) == Some(Rule::Pending)),
            "{read:?}"
        );
    }

    /// A frame's GPU time is its encoders' command buffers' interval exactly: the submit's
    /// head, which Metal times a moment before the chain starts, adds nothing to it.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn gpu_time_is_the_interval_of_the_encoders_command_buffers_alone() {
        let device = device();
        let desc = BufferDesc {
            label: "timed",
            size: 1 << 20,
            usage: BufferUsage::COPY_SOURCE.union(BufferUsage::COPY_DESTINATION),
            memory: MemoryClass::Device,
            sharing: Sharing::Exclusive,
        };
        let from = device.create_buffer(&desc).expect("a buffer");
        let to = device.create_buffer(&desc).expect("a buffer");
        let timeline = device.create_timeline(0).expect("a timeline");
        for value in 1..=8 {
            let mut chain = Vec::new();
            let encoders: Vec<_> = (0..2)
                .map(|_| {
                    let mut encoder =
                        device.create_encoder(QueueRole::Graphics, "timed").expect("an encoder");
                    let copy =
                        BufferCopy { source_offset: 0, destination_offset: 0, size: 1 << 20 };
                    encoder.copy_buffer(from, to, &[copy]);
                    let any: &dyn Any = &*encoder;
                    let metal = any.downcast_ref::<MetalEncoder>().expect("a Metal encoder");
                    chain.push(raw::retain(&**metal.command_buffer.as_ref().expect("a buffer")));
                    encoder
                })
                .collect();
            let done = TimelinePoint { timeline, value };
            let mut encoders = encoders;
            let submit = Submit { encoders: &mut encoders, waits: &[], signals: &[done] };
            device.submit(QueueRole::Graphics, submit).expect("the submit");
            assert!(device.wait_timeline(done, PATIENCE).expect("the wait"));
            let read = device.gpu_time(&[done]).expect("the reading").expect("a lone frame");
            for buffer in &chain {
                // SAFETY: a committed buffer; a wait blocks this thread alone.
                unsafe { buffer.waitUntilCompleted() };
            }
            // SAFETY: ended command buffers, as `span` reads them.
            let times: Vec<_> = chain
                .iter()
                .map(|buffer| unsafe { (buffer.GPUStartTime(), buffer.GPUEndTime()) })
                .collect();
            let start = times.iter().map(|time| time.0).fold(f64::INFINITY, f64::min);
            let end = times.iter().map(|time| time.1).fold(0.0, f64::max);
            let own = Duration::try_from_secs_f64(end - start).expect("an interval");
            assert_eq!(read, own, "frame {value}: the reading against its encoders' interval");
            drop(encoders);
        }
    }

    /// A frame read on a lost device is refused as lost, though its submit was read ended
    /// before the loss.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn gpu_time_on_a_lost_device_is_refused() {
        let device = device();
        let timeline = device.create_timeline(0).expect("a timeline");
        let frame = TimelinePoint { timeline, value: 1 };
        let none: &mut [Box<dyn Encoder>] = &mut [];
        let submit = Submit { encoders: none, waits: &[], signals: &[frame] };
        device.submit(QueueRole::Graphics, submit).expect("the submit");
        assert!(device.wait_timeline(frame, PATIENCE).expect("the wait"));
        assert_eq!(device.gpu_time(&[frame]).expect("the reading"), Some(Duration::ZERO));
        // As a command buffer that ended in error marks it (`read_queue`): the only loss
        // Metal gives otherwise is its watchdog's, about 8 s of a submit held on a wait.
        device.shared.mark_lost();
        let read = device.gpu_time(&[frame]);
        assert_eq!(read.map_err(|error| error.kind()), Err(ErrorKind::DeviceLost));
    }

    /// A lost device whose drop leaks lets its surface go at once and keeps the layer (D195), here
    /// with its last holder the swapchain, which keeps a count of the surface of its own, and the
    /// command buffers it left unended are ended by the watchdog, under the leaked device, with
    /// the surface gone and the layer alive: read from counts of them kept past the drop, which
    /// nothing but this test has. The times are printed.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn a_lost_device_that_leaks_lets_its_surface_go() {
        use objc2::rc::{Weak, autoreleasepool};
        use objc2_quartz_core::{CAMetalLayer, CATransaction};

        /// The submits behind the one the watchdog fails first.
        const BEHIND: usize = 2;

        /// Whether the layer is alive, past the flush of the implicit transaction that its
        /// making opened on this thread, which has no run loop, and which holds the layer.
        fn alive(layer: &Weak<CAMetalLayer>) -> bool {
            CATransaction::flush();
            autoreleasepool(|_| layer.load().is_some())
        }

        let device = MetalDevice::headless(request()).expect("a headless Metal device");
        let extent = Extent { width: 64, height: 64 };
        let swapchain = device.create_swapchain(&SwapchainDesc { extent }).expect("a swapchain");
        let gate = TimelinePoint { timeline: device.create_timeline(0).expect("one"), value: 1 };
        let submit = |waits: &[TimelinePoint]| {
            let submit = Submit { encoders: &mut [], waits, signals: &[] };
            device.submit(QueueRole::Graphics, submit).expect("the submit");
        };
        let start = Instant::now();
        submit(&[gate]);
        for _ in 0..BEHIND {
            submit(&[]);
        }
        let kept = device.shared.kept(0);
        assert_eq!(kept.len(), 1 + BEHIND, "one command buffer a submit of no encoders");
        assert!(device.wait_timeline(gate, PATIENCE).is_err() && device.is_lost(), "the loss");
        let lost = start.elapsed();
        let (surface, layer) = {
            let surface = device.shared.surface().expect("a headless layer");
            (Arc::downgrade(&surface), Weak::new(surface.layer()))
        };
        drop(device);
        assert!(surface.upgrade().is_some(), "the swapchain holds the device and its surface");
        drop(swapchain);
        let dropped = start.elapsed();
        let unended = kept.iter().filter(|buffer| !ended(buffer.status())).count();
        assert!(unended > 0, "every command buffer had ended, and the drop leaked nothing");
        assert!(surface.upgrade().is_none(), "the leaked device kept its surface");
        assert!(alive(&layer), "the drop that leaks released the layer");
        let mut ends = [None; 1 + BEHIND];
        while ends.contains(&None) {
            assert!(start.elapsed() < 3 * PATIENCE, "a kept command buffer never ended");
            for (end, buffer) in ends.iter_mut().zip(&kept) {
                if end.is_none() && ended(buffer.status()) {
                    assert_eq!(buffer.status(), MTLCommandBufferStatus::Error, "completed");
                    *end = Some(start.elapsed());
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(alive(&layer), "the layer went before the kept command buffers had ended");
        let ends = ends.map(Option::unwrap_or_default);
        eprintln!(
            "after the gated submit, the loss was seen at {lost:?}, the device was dropped, \
             {unended} command buffers unended, by {dropped:?}, and the watchdog had ended \
             each by {ends:?}"
        );
    }

    /// A completed submit's command buffers are released on a thread with no autorelease
    /// pool, as an executor's worker has none: once its encoder is dropped and its queue
    /// read, no count of them is left. Before the backend made its pools, Metal's autoreleased
    /// counts kept every one alive for the life of such a thread.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn completed_command_buffers_are_released_on_a_bare_thread() {
        let released = std::thread::spawn(|| {
            let device = device();
            let desc = BufferDesc {
                label: "released",
                size: 16,
                usage: BufferUsage::COPY_SOURCE.union(BufferUsage::COPY_DESTINATION),
                memory: MemoryClass::Device,
                sharing: Sharing::Exclusive,
            };
            let from = device.create_buffer(&desc).expect("a buffer");
            let to = device.create_buffer(&desc).expect("a buffer");
            let timeline = device.create_timeline(0).expect("a timeline");
            let mut encoder =
                device.create_encoder(QueueRole::Graphics, "released").expect("an encoder");
            let copy = BufferCopy { source_offset: 0, destination_offset: 0, size: 4 };
            encoder.copy_buffer(from, to, &[copy]);
            let weak = {
                let any: &dyn Any = &*encoder;
                let metal = any.downcast_ref::<MetalEncoder>().expect("a Metal encoder");
                let buffer = metal.command_buffer.as_ref().expect("a command buffer");
                Weak::new(&**buffer)
            };
            let done = TimelinePoint { timeline, value: 1 };
            let mut encoders = [encoder];
            let submit = Submit { encoders: &mut encoders, waits: &[], signals: &[done] };
            device.submit(QueueRole::Graphics, submit).expect("the submit");
            assert!(device.wait_timeline(done, PATIENCE).expect("the wait"));
            drop(encoders);
            let start = Instant::now();
            while weak.load().is_some() && start.elapsed() < PATIENCE {
                device.shared.read_queues();
                std::thread::sleep(Duration::from_millis(10));
            }
            weak.load().is_none()
        })
        .join()
        .expect("the thread");
        assert!(released, "a completed submit's command buffer is alive on a bare thread");
    }
}
