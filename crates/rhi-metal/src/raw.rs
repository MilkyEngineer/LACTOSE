//! The driver's objects as the backend holds them, and the device's creation: the adapter a
//! request names, the required set checked, the reported set read, a command queue and a
//! shared event for each queue of the layout.

use core::ops::Deref;
use core::ptr::NonNull;

use lactose_core::{Error, ErrorKind, Result};
use lactose_rhi_api::{
    Capabilities, DeviceInfo, DeviceRequest, QueueLayout, QueuePath, WORKGROUP_SIZE_MAX,
};
use objc2::mutability::IsRetainable;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::sel;
use objc2_foundation::{NSArray, NSError};
use objc2_metal::{
    MTLArgumentBuffersTier, MTLBuffer, MTLCommandBuffer, MTLCommandQueue, MTLComputePipelineState,
    MTLCopyAllDevices, MTLCreateSystemDefaultDevice, MTLDepthStencilState, MTLDevice, MTLEvent,
    MTLFence, MTLFunction, MTLGPUFamily, MTLHeap, MTLLibrary, MTLRenderPipelineState,
    MTLSamplerState, MTLSharedEvent, MTLTexture,
};

use crate::device::COMMAND_BUFFERS_MAX;

// `MTLCreateSystemDefaultDevice` returns no device to a process that has not linked
// CoreGraphics (Apple's documentation of the function), which nothing else here links.
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {}

/// A Metal object the backend shares between threads.
///
/// # Safety
///
/// The object may be used from any thread, concurrently, with no external lock, by the calls
/// the backend makes on it. The SDK headers mark most of these protocols `NS_SWIFT_SENDABLE`;
/// buffers, textures and heaps carry no mark and are argued by the calls made on them
/// (`SAFETY.md`, "Shared objects").
pub(crate) unsafe trait Shareable {}

macro_rules! shareable {
    ($($protocol:ident),+ $(,)?) => {
        $(
            // SAFETY: the SDK header marks the protocol `NS_SWIFT_SENDABLE`, or the backend's
            // calls on it are argued in `SAFETY.md`, "Shared objects".
            unsafe impl Shareable for ProtocolObject<dyn $protocol> {}
        )+
    };
}

shareable!(
    MTLDevice,
    MTLCommandQueue,
    MTLBuffer,
    MTLTexture,
    MTLHeap,
    MTLSamplerState,
    MTLRenderPipelineState,
    MTLComputePipelineState,
    MTLDepthStencilState,
    MTLEvent,
    MTLFence,
    MTLSharedEvent,
    MTLLibrary,
    MTLFunction,
);

/// A counted Metal object of a thread-safe protocol, sent and shared between threads.
pub(crate) struct Mtl<T: Shareable>(Retained<T>);

impl<T: Shareable> Mtl<T> {
    pub(crate) const fn new(object: Retained<T>) -> Self {
        Self(object)
    }
}

impl<T: Shareable> Deref for Mtl<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

// SAFETY: `Shareable`'s contract: the object may be used from any thread, and its count is
// atomic.
unsafe impl<T: Shareable> Send for Mtl<T> {}
// SAFETY: as `Send`'s: every method may be called from several threads at once.
unsafe impl<T: Shareable> Sync for Mtl<T> {}

/// A counted Metal object that is not thread-safe, used by one thread at a time: a command
/// buffer, a command encoder or a render pass's descriptor, which an encoder owns and its
/// submit borrows; and, behind the pipeline cache's lock, its binary archive and the
/// pipelines' descriptors, each given to the cache by the creation that made it.
pub(crate) struct Owned<T: ?Sized>(Retained<T>);

impl<T: ?Sized> Owned<T> {
    pub(crate) const fn new(object: Retained<T>) -> Self {
        Self(object)
    }
}

impl<T: ?Sized> Deref for Owned<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

// SAFETY: Apple lets a command buffer or a command encoder move between threads as long as one
// thread uses it at a time, and ties neither a binary archive nor a pipeline's descriptor to a
// thread; every `Owned` is reached through `&mut` of its encoder, by the creation that made it
// until the cache takes it, or under a lock (`SAFETY.md`, "Objects of one thread at a time"),
// and its count is atomic.
unsafe impl<T: ?Sized> Send for Owned<T> {}

/// A command buffer committed to a queue, its status read by the thread that reads the
/// queue's completion while its encoder's thread may still hold it.
pub(crate) struct Committed(pub(crate) Retained<ProtocolObject<dyn MTLCommandBuffer>>);

// SAFETY: a committed command buffer is encoded no more; the backend reads its `status`, its
// `error`, and its `GPUStartTime` and `GPUEndTime` alone, properties Metal sets from its own
// completion thread, which `MTLCommandBuffer.h` declares atomic (no `nonatomic`), as a
// completion handler, which runs on any thread, reads them; and calls `waitUntilCompleted`
// from the thread that reads a frame's GPU time, which encodes nothing and blocks that thread
// alone until Metal has ended the buffer (`SAFETY.md`, "Committed command buffers").
unsafe impl Send for Committed {}

pub(crate) type Device = ProtocolObject<dyn MTLDevice>;
pub(crate) type Queue = ProtocolObject<dyn MTLCommandQueue>;
pub(crate) type Event = ProtocolObject<dyn MTLSharedEvent>;

/// One more count of a live object of a protocol: `objc2` 0.5 retains a class's objects
/// through `ClassType::retain` alone.
pub(crate) fn retain<P: ?Sized + IsRetainable>(
    object: &ProtocolObject<P>,
) -> Retained<ProtocolObject<P>> {
    let pointer: *const ProtocolObject<P> = object;
    // SAFETY: the pointer is of a live object the reference borrows, and `IsRetainable` says
    // a further count of it is sound; `objc_retain` returns the pointer it was given.
    unsafe { Retained::retain(pointer.cast_mut()) }.expect("a live object's pointer is not null")
}

/// A shared event as the commands that wait for it and signal it take it.
pub(crate) fn as_event(event: &Event) -> &ProtocolObject<dyn MTLEvent> {
    ProtocolObject::from_ref(event)
}

/// The value an event has reached.
pub(crate) fn value(event: &Event) -> u64 {
    // SAFETY: a property read of a live event, which any thread may make.
    unsafe { event.signaledValue() }
}

/// The error of a call that fails for want of what the backend checks no further.
pub(crate) fn unsupported(what: impl Into<String>) -> Error {
    Error::new(ErrorKind::Unsupported, what.into())
}

/// The error of a driver call that returned no object: Metal gives no reason, and the cause
/// it documents for each is memory.
pub(crate) fn none(call: &str) -> Error {
    Error::new(ErrorKind::ResourceExhausted, format!("{call} returned no object"))
}

/// The error a driver call returned, as `InvalidData`: a library or a pipeline Metal refused.
pub(crate) fn refused(call: &str, error: &NSError) -> Error {
    Error::new(ErrorKind::InvalidData, format!("{call}: {}", error.localizedDescription()))
}

/// The command queues a device opens, one for each records queue: the graphics role's, the
/// compute role's own, and the present role's own, by which a device with a surface serves the
/// present role (`Capabilities::queues.present` `Own`) and which no other role's submit
/// reaches. A device with no surface reports the present role shared and leaves its queue
/// unused.
pub(crate) const RAW_QUEUES: usize = 3;

/// The command queues' names, by index, for a refusal.
pub(crate) const QUEUE_NAMES: [&str; RAW_QUEUES] = ["graphics", "compute", "present"];

/// The most entries the heap may have: Apple's limit of textures reachable through one tier 2
/// argument buffer ("Metal feature set tables", Apple6 and later).
pub(crate) const HEAP_SLOTS_MAX: u32 = 500_000;

/// What `open` makes.
pub(crate) struct Opened {
    pub(crate) device: Mtl<Device>,
    pub(crate) queues: [Mtl<Queue>; RAW_QUEUES],
    /// Each queue's own event, signalled to a submit's stamp by its last command buffer.
    pub(crate) events: [Mtl<Event>; RAW_QUEUES],
    pub(crate) caps: Capabilities,
    pub(crate) info: DeviceInfo,
}

/// Makes the device a request names against the required set, with its queues; with
/// `presents` for a device with a surface, whose present role a queue of its own serves.
pub(crate) fn open(request: &DeviceRequest, presents: bool) -> Result<Opened> {
    let device = adapter(request.adapter.as_deref())?;
    let name = device.name().to_string();
    let lacking = missing(&device);
    if !lacking.is_empty() {
        return Err(unsupported(format!("{name} lacks {}", lacking.join(", "))));
    }
    if request.heap_slots == 0 || request.samplers == 0 {
        return Err(unsupported("a heap or sampler table of no entries"));
    }
    if request.heap_slots > HEAP_SLOTS_MAX {
        return Err(unsupported(format!(
            "a heap of {} entries, past the {HEAP_SLOTS_MAX} one argument buffer reaches",
            request.heap_slots
        )));
    }
    // The table's samplers and its placeholder are all samplers an argument buffer holds.
    let samplers = device.maxArgumentBufferSamplerCount() as u64;
    if u64::from(request.samplers) + 1 > samplers {
        return Err(unsupported(format!(
            "{name}: maxArgumentBufferSamplerCount is {samplers}, below {}",
            u64::from(request.samplers) + 1
        )));
    }
    // Bounded: the device counts each queue's command buffers and refuses one past the bound,
    // where Metal would block the thread that asked for it (`device::COMMAND_BUFFERS_MAX`).
    let queue = || {
        device
            .newCommandQueueWithMaxCommandBufferCount(COMMAND_BUFFERS_MAX)
            .map(Mtl::new)
            .ok_or_else(|| none("newCommandQueueWithMaxCommandBufferCount:"))
    };
    let event = || device.newSharedEvent().map(Mtl::new).ok_or_else(|| none("newSharedEvent"));
    let queues = [queue()?, queue()?, queue()?];
    let events = [event()?, event()?, event()?];
    let caps = Capabilities {
        multi_draw_indirect: false,
        indirect_count: false,
        buffer_atomics_64: false,
        memoryless_colour: true,
        memoryless_depth: true,
        memoryless_survives_local_read: true,
        coherent_host_memory: true,
        queues: QueueLayout {
            compute: QueuePath::Own,
            present: if presents { QueuePath::Own } else { QueuePath::Shared },
        },
        heap_slots: request.heap_slots,
        samplers: request.samplers,
        colour_attachments: COLOUR_ATTACHMENTS,
        compute_groups: COMPUTE_GROUPS,
        viewport_extent: [VIEWPORT_EXTENT; 2],
        viewport_bounds: VIEWPORT_BOUNDS,
    };
    let info = DeviceInfo {
        backend: "metal",
        adapter: name,
        driver: format!("Metal 3, Apple family {}", apple_family(&device)),
    };
    Ok(Opened { device: Mtl::new(device), queues, events, caps, info })
}

/// The colour attachments of a render pass on every Apple family ("Metal feature set tables").
const COLOUR_ATTACHMENTS: u32 = 8;

/// The threadgroups of a dispatch in each dimension the backend reports: as many as keep the
/// thread position in the grid within 32 bits for the widest workgroup the contract allows in
/// that dimension, `floor((2^32 - 1) / WORKGROUP_SIZE_MAX[d])`. A shader reads the position as
/// a `uint`; Apple's tables state no limit on the groups below `2^32 - 1`.
pub(crate) const COMPUTE_GROUPS: [u32; 3] = [
    u32::MAX / WORKGROUP_SIZE_MAX[0],
    u32::MAX / WORKGROUP_SIZE_MAX[1],
    u32::MAX / WORKGROUP_SIZE_MAX[2],
];

/// The largest viewport on an Apple family: its largest render target, 16384 texels a side
/// on Apple3 and later ("Metal feature set tables").
const VIEWPORT_EXTENT: u32 = 16384;

/// The viewport bounds an Apple GPU honours (`docs/verification.md`, the row of the viewport
/// bounds an Apple GPU honours): the M1 drew nothing for a viewport whose far edge in x passed
/// about 24,576, so the backend reports -16384 to 16383, as `lactose-rhi-vulkan` does there.
const VIEWPORT_BOUNDS: [i32; 2] = [-16384, 16383];

/// The device `adapter` names by a substring of its name, or the system's default.
fn adapter(adapter: Option<&str>) -> Result<Retained<Device>> {
    let Some(asked) = adapter else {
        // SAFETY: a plain call; the device returned is +1, as its name's `Create` says.
        let device = unsafe { Retained::from_raw(MTLCreateSystemDefaultDevice()) };
        return device.ok_or_else(|| unsupported("no Metal device"));
    };
    // SAFETY: a plain call; the array returned is +1, as its name's `Copy` says.
    let all: Retained<NSArray<Device>> = unsafe {
        let array: NonNull<NSArray<Device>> = MTLCopyAllDevices();
        Retained::from_raw(array.as_ptr()).ok_or_else(|| unsupported("no Metal device"))?
    };
    let names: Vec<String> = all.iter().map(|device| device.name().to_string()).collect();
    all.iter().find(|device| device.name().to_string().contains(asked)).map(retain).ok_or_else(
        || {
            Error::new(
                ErrorKind::NotFound,
                format!("no Metal device's name contains `{asked}`: {}", names.join(", ")),
            )
        },
    )
}

/// What the device lacks of the required set, by name.
fn missing(device: &Device) -> Vec<&'static str> {
    let mut lacking = Vec::new();
    if device.argumentBuffersSupport() != MTLArgumentBuffersTier::MTLArgumentBuffersTier2 {
        lacking.push("argument buffers tier 2");
    }
    if !device.supportsFamily(MTLGPUFamily::Metal3) {
        lacking.push("the Metal 3 family");
    }
    if !device.supportsFamily(MTLGPUFamily::Apple1) {
        lacking.push("an Apple GPU family");
    }
    lacking
}

/// The highest Apple family the device supports, by its number: tried past the binding's
/// last, since a family's value is 1000 and its number.
pub(crate) fn apple_family(device: &Device) -> i64 {
    (1..=20)
        .rev()
        .find(|number| device.supportsFamily(MTLGPUFamily(1000 + number)))
        .map_or(0, |number| number as i64)
}

/// The name of the device's GPU architecture, or nothing on a system older than macOS 14,
/// whose devices have none.
pub(crate) fn architecture(device: &Device) -> String {
    if !device.respondsToSelector(sel!(architecture)) {
        return String::new();
    }
    // SAFETY: a getter the device answers, asked just above, and the name of what it returned.
    unsafe { device.architecture().name() }.to_string()
}
