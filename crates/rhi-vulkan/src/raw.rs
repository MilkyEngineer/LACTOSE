//! The driver objects every other object of a device holds: the loader, the instance, the
//! messenger, the device and its queues; the choice of adapter and queues; the required set
//! and the reported one (`lactose-rhi-api`'s README, "Capabilities").

use core::ffi::{CStr, c_void};
use core::mem::ManuallyDrop;
use core::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ash::vk;
use lactose_core::{Error, ErrorKind, Result};
use lactose_rhi_api::{
    Capabilities, DeviceInfo, DeviceRequest, Format, ImageUsage, Message, MessageSink,
    MessageSource, QueueLayout, QueuePath, Severity,
};

use crate::convert::{self, image_usage};
use crate::surface::{Surface, Target};

/// The vendor id of Apple's GPUs.
const APPLE: u32 = 0x106B;

/// The viewport bounds an Apple GPU honours, whatever MoltenVK reports (verification row
/// 183): the M1 reports -32768 to 32767 and draws wrongly past -16384 to 16383.
const APPLE_VIEWPORT_BOUNDS: [i32; 2] = [-16384, 16383];

/// The driver error of a call, as the contract's kinds name it.
pub(crate) fn driver(result: vk::Result, call: &str) -> Error {
    let kind = match result {
        vk::Result::ERROR_DEVICE_LOST => ErrorKind::DeviceLost,
        vk::Result::ERROR_OUT_OF_HOST_MEMORY
        | vk::Result::ERROR_OUT_OF_DEVICE_MEMORY
        | vk::Result::ERROR_OUT_OF_POOL_MEMORY
        | vk::Result::ERROR_FRAGMENTED_POOL
        | vk::Result::ERROR_TOO_MANY_OBJECTS => ErrorKind::ResourceExhausted,
        vk::Result::ERROR_FEATURE_NOT_PRESENT
        | vk::Result::ERROR_EXTENSION_NOT_PRESENT
        | vk::Result::ERROR_LAYER_NOT_PRESENT
        | vk::Result::ERROR_INCOMPATIBLE_DRIVER
        | vk::Result::ERROR_FORMAT_NOT_SUPPORTED => ErrorKind::Unsupported,
        _ => ErrorKind::Platform,
    };
    Error::new(kind, format!("{call}: {result:?}"))
}

/// One queue the device made: its driver handle, its family, whether the family draws, and
/// the timeline semaphore every submit to it signals.
pub(crate) struct Queue {
    pub(crate) queue: vk::Queue,
    pub(crate) family: u32,
    pub(crate) graphics: bool,
    pub(crate) timeline: vk::Semaphore,
    /// Its family's `timestampValidBits`: zero where it writes no timestamps.
    pub(crate) timestamp_bits: u32,
}

/// The memory types the device allocates from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MemoryTypes {
    pub(crate) properties: [vk::MemoryPropertyFlags; vk::MAX_MEMORY_TYPES],
    /// The largest allocation of each type: its heap's size, and no more than
    /// `maxMemoryAllocationSize`.
    pub(crate) largest: [u64; vk::MAX_MEMORY_TYPES],
    /// `maxBufferSize`.
    pub(crate) buffer_max: u64,
    pub(crate) count: u32,
    /// The types a memory block takes, which every colour and depth image accepts.
    pub(crate) block: Option<u32>,
    /// The lazily allocated type of a memoryless colour attachment, and of a depth one.
    pub(crate) lazy_colour: Option<u32>,
    pub(crate) lazy_depth: Option<u32>,
    pub(crate) non_coherent_atom: u64,
}

/// What a memory class prefers of a type, best first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Want {
    /// Device-local, not host-visible where the device offers one.
    Device,
    /// Host-visible, coherent where offered.
    Upload,
    /// Host-visible, cached and coherent where offered.
    Readback,
}

impl MemoryTypes {
    /// The type of `bits` a resource of `want` takes: never a lazily allocated one.
    pub(crate) fn choose(&self, bits: u32, want: Want) -> Option<u32> {
        use vk::MemoryPropertyFlags as P;
        let tiers: &[(P, P)] = match want {
            Want::Device => &[
                (P::DEVICE_LOCAL, P::HOST_VISIBLE),
                (P::DEVICE_LOCAL, P::empty()),
                (P::empty(), P::empty()),
            ],
            Want::Upload => {
                &[(P::HOST_VISIBLE | P::HOST_COHERENT, P::empty()), (P::HOST_VISIBLE, P::empty())]
            }
            Want::Readback => &[
                (P::HOST_VISIBLE | P::HOST_CACHED | P::HOST_COHERENT, P::empty()),
                (P::HOST_VISIBLE | P::HOST_COHERENT, P::empty()),
                (P::HOST_VISIBLE | P::HOST_CACHED, P::empty()),
                (P::HOST_VISIBLE, P::empty()),
            ],
        };
        tiers.iter().find_map(|&(has, lacks)| {
            (0..self.count).find(|&at| {
                let props = self.properties[at as usize];
                bits & (1 << at) != 0
                    && props.contains(has)
                    && !props.intersects(lacks)
                    && !props.contains(P::LAZILY_ALLOCATED)
            })
        })
    }

    pub(crate) fn coherent(&self, at: u32) -> bool {
        self.properties[at as usize].contains(vk::MemoryPropertyFlags::HOST_COHERENT)
    }

    pub(crate) fn host_visible(&self, at: u32) -> bool {
        self.properties[at as usize].contains(vk::MemoryPropertyFlags::HOST_VISIBLE)
    }
}

/// The driver's own objects. Every object of the device holds it, so the device is
/// destroyed after the last of them.
pub(crate) struct Raw {
    /// The loader, kept open while any of its functions may be called: closed after the
    /// instance is destroyed, and never on the leak path, where the instance lives on.
    entry: ManuallyDrop<ash::Entry>,
    pub(crate) instance: ash::Instance,
    pub(crate) physical: vk::PhysicalDevice,
    pub(crate) device: ash::Device,
    debug: Option<(ash::ext::debug_utils::Instance, vk::DebugUtilsMessengerEXT)>,
    /// The sink the messengers' callback reaches through their user data, freed after the
    /// instance is destroyed.
    sink: Sink,
    pub(crate) queues: Vec<Queue>,
    pub(crate) memory: MemoryTypes,
    pub(crate) properties: vk::PhysicalDeviceProperties,
    /// What a device made with a surface presents through.
    pub(crate) presents: Option<Presents>,
    /// Whether `hostQueryReset` is on: offered, it is turned on for `Timestamps` alone.
    pub(crate) host_query_reset: bool,
    /// Set by a drop that unwinds a panic with work maybe in flight, or by a swapchain's
    /// drop whose presents may not have ended: what may be in the GPU's or the presentation
    /// engine's use is then leaked, never destroyed under it.
    leaking: AtomicBool,
}

impl Raw {
    /// Whether drops leak rather than destroy.
    pub(crate) fn leaking(&self) -> bool {
        // Relaxed: set once, and never cleared. The reads that must see it are ordered after
        // the store without this load's help. The leaked swapchain's driver swapchain is
        // dropped after its `Arc`'s release sequence, since the swapchain's drop gives up its
        // chain's count after the store. What `Shared::left` holds is drained by the last
        // holder's `let_go` after `Holders::let_go`'s release decrements and acquire fence,
        // since the store comes before its own holder's `let_go`; that `let_go` reads it
        // there too. An image object another thread drops before it sees the flag may
        // destroy its views, and a plain image its image and memory: nothing pending names
        // them.
        self.leaking.load(Ordering::Relaxed)
    }

    pub(crate) fn leak(&self) {
        self.leaking.store(true, Ordering::Relaxed);
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        // On the leak path the instance and its messengers live on, so the sink and the
        // loader they reach do too: neither is freed.
        if self.leaking() {
            return;
        }
        // SAFETY: every object made from the device holds this `Raw` and is gone, and the
        // last holder of the device waited for the device to idle; the messenger and the
        // instance outlive what was made from them, and are destroyed last. No messenger
        // names the sink once the instance is destroyed, and no function of the loader is
        // called after it.
        unsafe {
            for queue in &self.queues {
                self.device.destroy_semaphore(queue.timeline, None);
            }
            self.device.destroy_device(None);
            if let Some(presents) = &mut self.presents {
                presents.surface.destroy();
            }
            if let Some((utils, messenger)) = &self.debug {
                utils.destroy_debug_utils_messenger(*messenger, None);
            }
            self.instance.destroy_instance(None);
            self.sink.free();
            ManuallyDrop::drop(&mut self.entry);
        }
    }
}

/// What a device made with a surface presents through: the surface, the swapchain's
/// functions, and `VK_GOOGLE_display_timing`'s where the device offers it and a window
/// shows the surface.
pub(crate) struct Presents {
    pub(crate) surface: Surface,
    pub(crate) swapchain: ash::khr::swapchain::Device,
    pub(crate) timing: Option<ash::google::display_timing::Device>,
}

/// The sink the messengers' callback reaches through their user data: the allocation of a
/// box, taken with `Box::leak`, so that its address and its provenance hold from the
/// instance's creation, whose `pNext` names it, to its destruction. Dropped, it leaks;
/// only `free` frees it.
struct Sink(NonNull<Arc<dyn MessageSink>>);

// SAFETY: a `Sink` owns its `Arc` as a `Box` would, and `MessageSink` is `Send + Sync`.
unsafe impl Send for Sink {}
// SAFETY: as above; the callback reads it through a shared reference alone.
unsafe impl Sync for Sink {}

impl Sink {
    fn new(sink: Arc<dyn MessageSink>) -> Self {
        Self(NonNull::from(Box::leak(Box::new(sink))))
    }

    /// The messengers' user data.
    fn user(&self) -> *mut c_void {
        self.0.as_ptr().cast()
    }

    /// Frees the sink.
    ///
    /// # Safety
    ///
    /// No instance or messenger that names it lives, and it is freed once.
    unsafe fn free(&self) {
        // SAFETY: the pointer is a leaked box's, freed once, by the caller's promise.
        drop(unsafe { Box::from_raw(self.0.as_ptr()) });
    }
}

/// What the constructor learned of the adapter: the driver objects, the set it reports,
/// the queue layout's queues by role and what identifies it.
pub(crate) struct Opened {
    pub(crate) raw: Arc<Raw>,
    pub(crate) caps: Capabilities,
    pub(crate) info: DeviceInfo,
    /// The index in `Raw::queues` of each role's queue: graphics, compute, present.
    pub(crate) roles: [usize; 3],
    /// The vendor, the device and the cache identifier, for the sealed cache.
    pub(crate) cache_identity: Vec<u8>,
}

/// The text of the loader's notice that `VK_LOADER_DRIVERS_DISABLE` kept a driver's manifest
/// out, before and after the manifest's file name (loader 1.4.363, `loader_icd_scan`).
const DISABLED_DRIVER: [&str; 2] =
    ["Driver \"", "\" ignored because it was disabled by env var 'VK_LOADER_DRIVERS_DISABLE'"];

/// Whether a message is the loader's notice of a driver `VK_LOADER_DRIVERS_DISABLE` kept out,
/// in the exact form the loader sends it: a warning of the general type alone, the loader's id,
/// and the text around a file name with no `"` (D168). The variable is the environment's
/// choice, which `cargo xtask` makes on Windows, and no call's fault; a notice another loader
/// words otherwise is not this one, and reaches the sink.
fn disabled_driver(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    kind: vk::DebugUtilsMessageTypeFlagsEXT,
    id: &str,
    text: &str,
) -> bool {
    let [head, tail] = DISABLED_DRIVER;
    severity == vk::DebugUtilsMessageSeverityFlagsEXT::WARNING
        && kind == vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
        && id == "Loader Message"
        && text
            .strip_prefix(head)
            .and_then(|rest| rest.strip_suffix(tail))
            .is_some_and(|file| !file.contains('"'))
}

/// The messenger's callback: every warning and error of the validation layer, the loader or
/// a driver that reports through it, sent to the request's sink, but the loader's notice of a
/// driver the environment disabled (`disabled_driver`, D168), which is sent nowhere.
unsafe extern "system" fn on_message(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    kind: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    user: *mut c_void,
) -> vk::Bool32 {
    if data.is_null() || user.is_null() {
        return vk::FALSE;
    }
    // SAFETY: the loader passes callback data valid for the call; its strings are null or
    // NUL-terminated (VUID-VkDebugUtilsMessengerCallbackDataEXT-pMessage-parameter).
    let (id, text) = unsafe {
        let data = &*data;
        let string = |at: *const core::ffi::c_char| {
            if at.is_null() { String::new() } else { CStr::from_ptr(at).to_string_lossy().into() }
        };
        (string(data.p_message_id_name), string(data.p_message))
    };
    if disabled_driver(severity, kind, &id, &text) {
        return vk::FALSE;
    }
    // SAFETY: `user` is the address of the sink in `Raw` or `Partial`, freed only after
    // the instance and its messengers are destroyed, and never while they live (`Sink`).
    let sink = unsafe { &*user.cast::<Arc<dyn MessageSink>>() };
    let severity = if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
        Severity::Error
    } else {
        Severity::Warning
    };
    let source = if kind.contains(vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION) {
        MessageSource::Validation
    } else {
        MessageSource::Driver
    };
    let message = Message { source, severity, id: &id, text: &text };
    // A panic must not unwind into the driver; the sink's panic is a test's failure, and
    // the abort reports it.
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sink.message(&message))).is_err() {
        std::process::abort();
    }
    vk::FALSE
}

pub(crate) fn unsupported(what: impl Into<String>) -> Error {
    Error::new(ErrorKind::Unsupported, what.into())
}

/// The features of the required set the adapter lacks, by name.
fn missing(
    core: &vk::PhysicalDeviceFeatures,
    v12: &vk::PhysicalDeviceVulkan12Features<'_>,
    v13: &vk::PhysicalDeviceVulkan13Features<'_>,
    local: &vk::PhysicalDeviceDynamicRenderingLocalReadFeaturesKHR<'_>,
) -> Vec<&'static str> {
    let required = [
        ("bufferDeviceAddress", v12.buffer_device_address),
        ("descriptorBindingPartiallyBound", v12.descriptor_binding_partially_bound),
        (
            "descriptorBindingSampledImageUpdateAfterBind",
            v12.descriptor_binding_sampled_image_update_after_bind,
        ),
        (
            "descriptorBindingUpdateUnusedWhilePending",
            v12.descriptor_binding_update_unused_while_pending,
        ),
        (
            "shaderSampledImageArrayNonUniformIndexing",
            v12.shader_sampled_image_array_non_uniform_indexing,
        ),
        ("timelineSemaphore", v12.timeline_semaphore),
        ("synchronization2", v13.synchronization2),
        ("dynamicRendering", v13.dynamic_rendering),
        ("dynamicRenderingLocalRead", local.dynamic_rendering_local_read),
        ("independentBlend", core.independent_blend),
        ("shaderInt64", core.shader_int64),
        ("shaderStorageImageReadWithoutFormat", core.shader_storage_image_read_without_format),
        ("drawIndirectFirstInstance", core.draw_indirect_first_instance),
        ("fullDrawIndexUint32", core.full_draw_index_uint32),
    ];
    required.iter().filter(|(_, on)| *on == vk::FALSE).map(|(name, _)| *name).collect()
}

/// The adapter's name, as the driver reports it.
fn name(properties: &vk::PhysicalDeviceProperties) -> String {
    properties
        .device_name_as_c_str()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The queue families a device takes: the graphics family, and the compute queue's family
/// and index where it has a queue of its own. A family that computes and does not draw
/// first; then another family that computes; then a second queue of the graphics family.
fn families(families: &[vk::QueueFamilyProperties]) -> Option<(u32, Option<(u32, u32)>)> {
    let has = |at: usize, flags: vk::QueueFlags| families[at].queue_flags.contains(flags);
    let both = vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE;
    let graphics = (0..families.len()).find(|&at| has(at, both) && families[at].queue_count > 0)?;
    let other = |at: usize| at != graphics && families[at].queue_count > 0;
    let compute = (0..families.len())
        .find(|&at| {
            other(at) && has(at, vk::QueueFlags::COMPUTE) && !has(at, vk::QueueFlags::GRAPHICS)
        })
        .or_else(|| (0..families.len()).find(|&at| other(at) && has(at, vk::QueueFlags::COMPUTE)))
        .map(|at| (at as u32, 0))
        .or_else(|| (families[graphics].queue_count > 1).then_some((graphics as u32, 1)));
    Some((graphics as u32, compute))
}

/// The present role's queue on a device made with a surface: a queue other than the
/// graphics and compute queues, in a family that draws and can present to the surface
/// (`presents`), in a family other than the graphics family first, then a further queue of
/// the graphics family. `Some(None)` where there is none and the graphics family presents,
/// so the roles share the graphics queue; `None` where no family serves.
fn present_queue(
    families: &[vk::QueueFamilyProperties],
    graphics: u32,
    compute: Option<(u32, u32)>,
    presents: &[bool],
) -> Option<Option<(u32, u32)>> {
    // The queues the graphics and compute roles take of a family.
    let taken = |family: u32| {
        u32::from(family == graphics) + u32::from(compute.is_some_and(|(f, _)| f == family))
    };
    let fits = |family: u32| {
        let at = family as usize;
        presents[at]
            && families[at].queue_flags.contains(vk::QueueFlags::GRAPHICS)
            && families[at].queue_count > taken(family)
    };
    let count = families.len() as u32;
    let own = (0..count)
        .find(|&family| family != graphics && fits(family))
        .or_else(|| fits(graphics).then_some(graphics))
        .map(|family| (family, taken(family)));
    match own {
        Some(queue) => Some(Some(queue)),
        None => presents[graphics as usize].then_some(None),
    }
}

/// The device extensions a swapchain needs, of the forms `has` finds: `VK_KHR_swapchain`
/// and `VK_EXT_swapchain_maintenance1`, else its `KHR` form, whose structures are the same.
/// Each form needs the instance's surface maintenance of its own form, which `surface`
/// says were enabled, `EXT` first.
fn swapchain_extensions(
    has: impl Fn(&CStr) -> bool,
    surface: [bool; 2],
) -> Option<[&'static CStr; 2]> {
    let maintenance = [ash::ext::swapchain_maintenance1::NAME, KHR_SWAPCHAIN_MAINTENANCE1]
        .into_iter()
        .zip(surface)
        .find(|&(name, enabled)| enabled && has(name))?
        .0;
    has(ash::khr::swapchain::NAME).then_some([ash::khr::swapchain::NAME, maintenance])
}

/// `VK_KHR_surface_maintenance1`, which `ash` 0.38 does not name; its structures are the
/// `EXT` form's, of the same values.
const KHR_SURFACE_MAINTENANCE1: &CStr = c"VK_KHR_surface_maintenance1";
/// `VK_KHR_swapchain_maintenance1`, as above.
const KHR_SWAPCHAIN_MAINTENANCE1: &CStr = c"VK_KHR_swapchain_maintenance1";

/// How many colour attachments a pass may have: the least of the four limits a pass's colour
/// outputs and its inputs are held to. A pass of the G-buffer's form writes each attachment
/// from the fragment stage and reads all but the first as an input attachment, and Vulkan's
/// least for each of the four is 4 (the GPU review of `lighting-design`, G3).
fn colour_attachments(limits: &vk::PhysicalDeviceLimits) -> u32 {
    limits
        .max_color_attachments
        .min(limits.max_fragment_output_attachments)
        .min(limits.max_per_stage_descriptor_input_attachments)
        .min(limits.max_descriptor_set_input_attachments)
}

/// A viewport bound rounded inward to a whole texel.
fn bounds(range: [f32; 2], vendor: u32) -> [i32; 2] {
    let low = range[0].ceil() as i32;
    let high = range[1].floor() as i32;
    if vendor == APPLE {
        [low.max(APPLE_VIEWPORT_BOUNDS[0]), high.min(APPLE_VIEWPORT_BOUNDS[1])]
    } else {
        [low, high]
    }
}

/// The memory requirements of an image the device would make, without making it.
fn image_requirements(
    device: &ash::Device,
    format: Format,
    usage: ImageUsage,
) -> vk::MemoryRequirements {
    let info = image_info(format, vk::Extent2D { width: 64, height: 64 }, 1, 1, image_usage(usage));
    let request = vk::DeviceImageMemoryRequirements::default().create_info(&info);
    let mut out = vk::MemoryRequirements2::default();
    // SAFETY: `info` is a valid 2D image's description for a format the device offers as
    // an attachment (checked by the caller), and `out` has no chain.
    unsafe { device.get_device_image_memory_requirements(&request, &mut out) };
    out.memory_requirements
}

/// The description of a 2D image the device makes.
pub(crate) fn image_info(
    format: Format,
    extent: vk::Extent2D,
    mips: u32,
    layers: u32,
    usage: vk::ImageUsageFlags,
) -> vk::ImageCreateInfo<'static> {
    vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(convert::format(format))
        .extent(vk::Extent3D { width: extent.width, height: extent.height, depth: 1 })
        .mip_levels(mips)
        .array_layers(layers)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(usage)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
}

/// Opens the loader, makes the instance with its messenger, picks the adapter the request
/// names, checks the required set and makes the device with every reported capability on.
pub(crate) fn open(request: &DeviceRequest, target: Option<Target>) -> Result<Opened> {
    // The window's handles are read here, on the constructor's thread, and never again.
    let chosen = target.map(crate::surface::read).transpose()?;
    // SAFETY: loading the system's loader library runs its initialisers, which the loader
    // documents as safe to run in any process.
    let entry = unsafe { ash::Entry::load() }.map_err(|error| {
        Error::new(ErrorKind::Unsupported, format!("no Vulkan loader: {error}"))
    })?;
    // SAFETY: a query with no layer named.
    let offered = unsafe { entry.enumerate_instance_extension_properties(None) }
        .map_err(|e| driver(e, "vkEnumerateInstanceExtensionProperties"))?;
    let has = |name: &CStr| offered.iter().any(|e| e.extension_name_as_c_str() == Ok(name));
    let mut extensions = Vec::new();
    let portability = has(ash::khr::portability_enumeration::NAME);
    if portability {
        extensions.push(ash::khr::portability_enumeration::NAME.as_ptr());
    }
    let debug = has(ash::ext::debug_utils::NAME);
    if debug {
        extensions.push(ash::ext::debug_utils::NAME.as_ptr());
    }
    // The forms of surface maintenance enabled, `EXT` first.
    let mut surface_maintenance = [false; 2];
    if let Some(chosen) = &chosen {
        let required = [
            ash::khr::surface::NAME,
            ash::khr::get_surface_capabilities2::NAME,
            chosen.extension(),
        ];
        for name in required {
            if !has(name) {
                return Err(unsupported(format!(
                    "a surface without the instance extension {}",
                    name.to_string_lossy()
                )));
            }
            extensions.push(name.as_ptr());
        }
        // Either form of surface maintenance, both where both are offered: the
        // swapchain's maintenance extension needs the one of its own form.
        let maintenance = [ash::ext::surface_maintenance1::NAME, KHR_SURFACE_MAINTENANCE1];
        let offered = maintenance.map(has);
        if offered == [false; 2] {
            return Err(unsupported("a surface without VK_EXT_ or VK_KHR_surface_maintenance1"));
        }
        let enabled = maintenance.into_iter().zip(offered);
        extensions.extend(enabled.filter(|&(_, on)| on).map(|(name, _)| name.as_ptr()));
        surface_maintenance = offered;
    }
    // From here every failure destroys what it made, and frees the sink after: `Partial`
    // does on its drop.
    let mut partial = Partial {
        instance: None,
        debug: None,
        surface: None,
        device: None,
        sink: Some(Sink::new(Arc::clone(&request.messages))),
    };
    let user = partial.sink.as_ref().map_or(core::ptr::null_mut(), Sink::user);
    let mut messenger_info = vk::DebugUtilsMessengerCreateInfoEXT::default()
        .message_severity(
            vk::DebugUtilsMessageSeverityFlagsEXT::ERROR
                | vk::DebugUtilsMessageSeverityFlagsEXT::WARNING,
        )
        .message_type(
            vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
        )
        .pfn_user_callback(Some(on_message))
        .user_data(user);
    let app = vk::ApplicationInfo::default()
        .application_name(c"lactose")
        .engine_name(c"lactose")
        .api_version(vk::API_VERSION_1_3);
    let flags = if portability {
        vk::InstanceCreateFlags::ENUMERATE_PORTABILITY_KHR
    } else {
        vk::InstanceCreateFlags::empty()
    };
    let mut instance_info = vk::InstanceCreateInfo::default()
        .application_info(&app)
        .enabled_extension_names(&extensions)
        .flags(flags);
    if debug {
        instance_info = instance_info.push_next(&mut messenger_info);
    }
    // SAFETY: the create info and what it names live through the call; the messenger's
    // user data is the sink, which outlives the instance (`Sink`).
    let instance = unsafe { entry.create_instance(&instance_info, None) }
        .map_err(|e| driver(e, "vkCreateInstance"))?;
    partial.instance = Some(instance.clone());
    if debug {
        let utils = ash::ext::debug_utils::Instance::new(&entry, &instance);
        // SAFETY: as the instance's, with the instance live.
        let messenger = unsafe { utils.create_debug_utils_messenger(&messenger_info, None) }
            .map_err(|e| driver(e, "vkCreateDebugUtilsMessengerEXT"))?;
        partial.debug = Some((utils, messenger));
    }
    if let Some(chosen) = chosen {
        // SAFETY: the instance is live and has the surface's extensions; `Partial` destroys
        // the surface before it, and `Raw` after the device.
        partial.surface = Some(unsafe { Surface::create(&entry, &instance, chosen) }?);
    }
    // SAFETY: the instance is live.
    let adapters = unsafe { instance.enumerate_physical_devices() }
        .map_err(|e| driver(e, "vkEnumeratePhysicalDevices"))?;
    let named = |physical: vk::PhysicalDevice| {
        // SAFETY: `physical` is one the instance enumerated.
        let properties = unsafe { instance.get_physical_device_properties(physical) };
        name(&properties)
    };
    let physical = match &request.adapter {
        Some(wanted) => {
            adapters.iter().copied().find(|&p| named(p).contains(wanted.as_str())).ok_or_else(
                || {
                    let names: Vec<String> = adapters.iter().map(|&p| named(p)).collect();
                    Error::new(
                        ErrorKind::NotFound,
                        format!("no adapter named like `{wanted}`; the loader offers {names:?}"),
                    )
                },
            )?
        }
        None => *adapters.first().ok_or_else(|| unsupported("the loader offers no adapter"))?,
    };
    device(&entry, &instance, physical, request, surface_maintenance, &mut partial)
}

/// What `open` has made so far, destroyed on a failure. The sink is freed after the
/// instance is destroyed: the messenger the instance's creation named may call it until
/// then.
struct Partial {
    instance: Option<ash::Instance>,
    debug: Option<(ash::ext::debug_utils::Instance, vk::DebugUtilsMessengerEXT)>,
    surface: Option<Surface>,
    device: Option<ash::Device>,
    sink: Option<Sink>,
}

impl Drop for Partial {
    fn drop(&mut self) {
        // SAFETY: each object is destroyed once, children first, and only on a failure
        // path: a success takes every field out before the drop.
        unsafe {
            if let Some(device) = self.device.take() {
                device.destroy_device(None);
            }
            if let Some(mut surface) = self.surface.take() {
                surface.destroy();
            }
            if let Some((utils, messenger)) = self.debug.take() {
                utils.destroy_debug_utils_messenger(messenger, None);
            }
            if let Some(instance) = self.instance.take() {
                instance.destroy_instance(None);
            }
            if let Some(sink) = self.sink.take() {
                sink.free();
            }
        }
    }
}

fn device(
    entry: &ash::Entry,
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
    request: &DeviceRequest,
    surface_maintenance: [bool; 2],
    partial: &mut Partial,
) -> Result<Opened> {
    let mut driver_props = vk::PhysicalDeviceDriverProperties::default();
    let mut v11_props = vk::PhysicalDeviceVulkan11Properties::default();
    let mut v12_props = vk::PhysicalDeviceVulkan12Properties::default();
    let mut v13_props = vk::PhysicalDeviceVulkan13Properties::default();
    let mut properties2 = vk::PhysicalDeviceProperties2::default()
        .push_next(&mut driver_props)
        .push_next(&mut v11_props)
        .push_next(&mut v12_props)
        .push_next(&mut v13_props);
    // SAFETY: `physical` is the instance's; the chain's structures live through the call.
    unsafe { instance.get_physical_device_properties2(physical, &mut properties2) };
    let properties = properties2.properties;
    let adapter = name(&properties);
    if properties.api_version < vk::API_VERSION_1_3 {
        return Err(unsupported(format!("{adapter} offers Vulkan below 1.3")));
    }
    // SAFETY: as above.
    let offered = unsafe { instance.enumerate_device_extension_properties(physical) }
        .map_err(|e| driver(e, "vkEnumerateDeviceExtensionProperties"))?;
    let has = |name: &CStr| offered.iter().any(|e| e.extension_name_as_c_str() == Ok(name));
    if !has(ash::khr::dynamic_rendering_local_read::NAME) {
        return Err(unsupported(format!("{adapter} lacks VK_KHR_dynamic_rendering_local_read")));
    }
    let subset = has(ash::khr::portability_subset::NAME);
    let presenting = match &partial.surface {
        Some(_) => Some(swapchain_extensions(has, surface_maintenance).ok_or_else(|| {
            unsupported(format!(
                "{adapter} lacks VK_KHR_swapchain or VK_EXT_ or VK_KHR_swapchain_maintenance1"
            ))
        })?),
        None => None,
    };
    let timing = partial.surface.as_ref().is_some_and(|surface| surface.shown)
        && has(ash::google::display_timing::NAME);
    let mut maintenance = vk::PhysicalDeviceSwapchainMaintenance1FeaturesEXT::default();
    let mut v12 = vk::PhysicalDeviceVulkan12Features::default();
    let mut v13 = vk::PhysicalDeviceVulkan13Features::default();
    let mut local = vk::PhysicalDeviceDynamicRenderingLocalReadFeaturesKHR::default();
    let mut port = vk::PhysicalDevicePortabilitySubsetFeaturesKHR::default();
    let mut features2 = vk::PhysicalDeviceFeatures2::default()
        .push_next(&mut v12)
        .push_next(&mut v13)
        .push_next(&mut local);
    if subset {
        features2 = features2.push_next(&mut port);
    }
    if presenting.is_some() {
        features2 = features2.push_next(&mut maintenance);
    }
    // SAFETY: as above.
    unsafe { instance.get_physical_device_features2(physical, &mut features2) };
    let core = features2.features;
    if presenting.is_some() && maintenance.swapchain_maintenance1 != vk::TRUE {
        return Err(unsupported(format!("{adapter} lacks the swapchainMaintenance1 feature")));
    }
    let lacking = missing(&core, &v12, &v13, &local);
    if !lacking.is_empty() {
        return Err(unsupported(format!("{adapter} lacks {}", lacking.join(", "))));
    }
    let limits = properties.limits;
    let descriptor_limits = [
        (
            "maxPerStageDescriptorUpdateAfterBindSampledImages",
            v12_props.max_per_stage_descriptor_update_after_bind_sampled_images,
            request.heap_slots,
        ),
        (
            "maxDescriptorSetUpdateAfterBindSampledImages",
            v12_props.max_descriptor_set_update_after_bind_sampled_images,
            request.heap_slots,
        ),
        (
            "maxPerStageDescriptorUpdateAfterBindSamplers",
            v12_props.max_per_stage_descriptor_update_after_bind_samplers,
            request.samplers,
        ),
        (
            "maxDescriptorSetUpdateAfterBindSamplers",
            v12_props.max_descriptor_set_update_after_bind_samplers,
            request.samplers,
        ),
    ];
    // A fragment stage reaches the heap, the sampler table and a render pass's inputs, and
    // writes its colour attachments; the sampler table's entries and its placeholder are all
    // live samplers. The heap's set layout is asked of the driver as it is made
    // (`Heap::new`), as a driver may support fewer descriptors in one set than these name.
    let inputs = u64::from(colour_attachments(&limits).min(32));
    let fragment = u64::from(request.heap_slots) + u64::from(request.samplers) + 2 * inputs;
    let resource_limits = [
        (
            "maxPerStageUpdateAfterBindResources",
            u64::from(v12_props.max_per_stage_update_after_bind_resources),
            fragment,
        ),
        (
            "maxSamplerAllocationCount",
            u64::from(limits.max_sampler_allocation_count),
            u64::from(request.samplers) + 1,
        ),
    ];
    let descriptor_limits = descriptor_limits
        .map(|(limit, offered, wanted)| (limit, u64::from(offered), u64::from(wanted)));
    for (limit, offered, wanted) in descriptor_limits.into_iter().chain(resource_limits) {
        if offered < wanted {
            return Err(unsupported(format!("{adapter}: {limit} is {offered}, below {wanted}")));
        }
    }
    if request.heap_slots == 0 || request.samplers == 0 {
        return Err(unsupported("a heap or sampler table of no entries"));
    }
    // SAFETY: as above.
    let family_props = unsafe { instance.get_physical_device_queue_family_properties(physical) };
    let Some((graphics_family, compute)) = families(&family_props) else {
        return Err(unsupported(format!("{adapter} has no family that draws and computes")));
    };
    #[cfg(test)]
    let compute = compute.filter(|_| !COMPUTE_ON_GRAPHICS.get());
    let present = match &partial.surface {
        Some(surface) => {
            let presents = (0..family_props.len() as u32)
                .map(|family| surface.supports(physical, family))
                .collect::<Result<Vec<bool>>>()?;
            let present = present_queue(&family_props, graphics_family, compute, &presents)
                .ok_or_else(|| {
                    unsupported(format!("{adapter} has no family that draws and presents"))
                })?;
            #[cfg(test)]
            let present = present
                .filter(|_| !(PRESENT_ON_GRAPHICS.get() && presents[graphics_family as usize]));
            present
        }
        None => None,
    };
    // Each family's queues, from index zero: graphics, then compute, then present.
    let chosen: Vec<(u32, u32)> =
        [Some((graphics_family, 0)), compute, present].into_iter().flatten().collect();
    let mut counts: Vec<(u32, usize)> = Vec::new();
    for &(family, index) in &chosen {
        match counts.iter_mut().find(|(f, _)| *f == family) {
            Some((_, count)) => *count = (*count).max(index as usize + 1),
            None => counts.push((family, index as usize + 1)),
        }
    }
    let priorities = [1.0f32; 3];
    let queue_infos: Vec<_> = counts
        .iter()
        .map(|&(family, count)| {
            vk::DeviceQueueCreateInfo::default()
                .queue_family_index(family)
                .queue_priorities(&priorities[..count])
        })
        .collect();
    // Every reported capability offered is turned on; the rest of the required set too.
    let multi_draw = core.multi_draw_indirect == vk::TRUE;
    let indirect_count = v12.draw_indirect_count == vk::TRUE;
    let atomics64 = v12.shader_buffer_int64_atomics == vk::TRUE;
    let host_query_reset = v12.host_query_reset == vk::TRUE;
    let enable_core = vk::PhysicalDeviceFeatures::default()
        .independent_blend(true)
        .shader_int64(true)
        .shader_storage_image_read_without_format(true)
        .draw_indirect_first_instance(true)
        .full_draw_index_uint32(true)
        .multi_draw_indirect(multi_draw);
    let mut enable_v12 = vk::PhysicalDeviceVulkan12Features::default()
        .buffer_device_address(true)
        .descriptor_binding_partially_bound(true)
        .descriptor_binding_sampled_image_update_after_bind(true)
        .descriptor_binding_update_unused_while_pending(true)
        .shader_sampled_image_array_non_uniform_indexing(true)
        .timeline_semaphore(true)
        .draw_indirect_count(indirect_count)
        .shader_buffer_int64_atomics(atomics64)
        .host_query_reset(host_query_reset);
    let mut enable_v13 = vk::PhysicalDeviceVulkan13Features::default()
        .synchronization2(true)
        .dynamic_rendering(true);
    let mut enable_local = vk::PhysicalDeviceDynamicRenderingLocalReadFeaturesKHR::default()
        .dynamic_rendering_local_read(true);
    // The portability subset's features are turned on as offered: the backend uses none it
    // lacks, and naming them keeps the layer from reporting a use as unrequested.
    let mut enable_port = port;
    enable_port.p_next = core::ptr::null_mut();
    let mut device_extensions = vec![ash::khr::dynamic_rendering_local_read::NAME.as_ptr()];
    if subset {
        device_extensions.push(ash::khr::portability_subset::NAME.as_ptr());
    }
    for name in presenting.iter().flatten() {
        device_extensions.push(name.as_ptr());
    }
    if timing {
        device_extensions.push(ash::google::display_timing::NAME.as_ptr());
    }
    let mut enable_maintenance =
        vk::PhysicalDeviceSwapchainMaintenance1FeaturesEXT::default().swapchain_maintenance1(true);
    let mut device_info = vk::DeviceCreateInfo::default()
        .queue_create_infos(&queue_infos)
        .enabled_extension_names(&device_extensions)
        .enabled_features(&enable_core)
        .push_next(&mut enable_v12)
        .push_next(&mut enable_v13)
        .push_next(&mut enable_local);
    if subset {
        device_info = device_info.push_next(&mut enable_port);
    }
    if presenting.is_some() {
        device_info = device_info.push_next(&mut enable_maintenance);
    }
    // SAFETY: the create info and every structure it chains live through the call; each
    // feature turned on is one the adapter reported.
    let device = unsafe { instance.create_device(physical, &device_info, None) }
        .map_err(|e| driver(e, "vkCreateDevice"))?;
    partial.device = Some(device.clone());
    // SAFETY: as above.
    let memory_props = unsafe { instance.get_physical_device_memory_properties(physical) };
    let allocation = v11_props.max_memory_allocation_size;
    let mut memory = MemoryTypes {
        properties: memory_props.memory_types.map(|t| t.property_flags),
        largest: memory_props.memory_types.map(|t| {
            let heap = memory_props.memory_heaps.get(t.heap_index as usize);
            heap.map_or(0, |heap| heap.size.min(allocation))
        }),
        buffer_max: v13_props.max_buffer_size,
        count: memory_props.memory_type_count,
        block: None,
        lazy_colour: None,
        lazy_depth: None,
        non_coherent_atom: limits.non_coherent_atom_size.max(1),
    };
    let colour = image_requirements(
        &device,
        Format::Rgba8Unorm,
        ImageUsage::COLOUR.union(ImageUsage::SAMPLED),
    );
    let depth = image_requirements(
        &device,
        Format::Depth32Float,
        ImageUsage::DEPTH.union(ImageUsage::SAMPLED),
    );
    memory.block = memory.choose(colour.memory_type_bits & depth.memory_type_bits, Want::Device);
    let lazy = |bits: u32| {
        (0..memory.count).find(|&at| {
            bits & (1 << at) != 0
                && memory.properties[at as usize]
                    .contains(vk::MemoryPropertyFlags::LAZILY_ALLOCATED)
        })
    };
    let transient = ImageUsage::TRANSIENT;
    memory.lazy_colour = lazy(
        image_requirements(
            &device,
            Format::Rgba8Unorm,
            ImageUsage::COLOUR.union(ImageUsage::INPUT).union(transient),
        )
        .memory_type_bits,
    );
    memory.lazy_depth = lazy(
        image_requirements(&device, Format::Depth32Float, ImageUsage::DEPTH.union(transient))
            .memory_type_bits,
    );
    let all_types = (1u32 << memory.count) - 1;
    let coherent = [Want::Upload, Want::Readback]
        .iter()
        .all(|&want| memory.choose(all_types, want).is_some_and(|at| memory.coherent(at)));
    if [Want::Upload, Want::Readback].iter().any(|&want| memory.choose(all_types, want).is_none()) {
        return Err(unsupported(format!("{adapter} offers no host-visible memory")));
    }
    let caps = Capabilities {
        multi_draw_indirect: multi_draw,
        indirect_count,
        buffer_atomics_64: atomics64,
        memoryless_colour: memory.lazy_colour.is_some(),
        memoryless_depth: memory.lazy_depth.is_some(),
        // Whether a lazily allocated attachment keeps its contents across the local read's
        // barrier is no query's answer; MoltenVK loses depth there. Reported false, which
        // costs a caller a split it may not need and never a wrong image.
        memoryless_survives_local_read: false,
        coherent_host_memory: coherent,
        queues: QueueLayout {
            compute: if compute.is_some() { QueuePath::Own } else { QueuePath::Shared },
            present: if present.is_some() { QueuePath::Own } else { QueuePath::Shared },
        },
        heap_slots: request.heap_slots,
        samplers: request.samplers,
        colour_attachments: colour_attachments(&limits),
        compute_groups: limits.max_compute_work_group_count,
        viewport_extent: limits.max_viewport_dimensions,
        viewport_bounds: bounds(limits.viewport_bounds_range, properties.vendor_id),
    };
    let least = Capabilities::LEAST;
    let below = caps.colour_attachments < least.colour_attachments
        || (0..3).any(|at| caps.compute_groups[at] < least.compute_groups[at])
        || (0..2).any(|at| caps.viewport_extent[at] < least.viewport_extent[at])
        || caps.viewport_bounds[0] > least.viewport_bounds[0]
        || caps.viewport_bounds[1] < least.viewport_bounds[1];
    if below {
        return Err(unsupported(format!("{adapter}'s limits are below the least a device offers")));
    }
    let timeline = |device: &ash::Device| -> Result<vk::Semaphore> {
        let mut kind = vk::SemaphoreTypeCreateInfo::default()
            .semaphore_type(vk::SemaphoreType::TIMELINE)
            .initial_value(0);
        let info = vk::SemaphoreCreateInfo::default().push_next(&mut kind);
        // SAFETY: the device is live and the info valid.
        unsafe { device.create_semaphore(&info, None) }.map_err(|e| driver(e, "vkCreateSemaphore"))
    };
    let mut queues = Vec::with_capacity(3);
    let make_queue = |family: u32, index: u32, queues: &mut Vec<Queue>| -> Result<()> {
        // SAFETY: the family and index are among those the device was made with.
        let queue = unsafe { device.get_device_queue(family, index) };
        let props = &family_props[family as usize];
        let graphics = props.queue_flags.contains(vk::QueueFlags::GRAPHICS);
        let semaphore = timeline(&device)?;
        let timestamp_bits = props.timestamp_valid_bits;
        queues.push(Queue { queue, family, graphics, timeline: semaphore, timestamp_bits });
        Ok(())
    };
    let made =
        chosen.iter().try_for_each(|&(family, index)| make_queue(family, index, &mut queues));
    if let Err(error) = made {
        for queue in &queues {
            // SAFETY: semaphores this call made, used by nothing yet.
            unsafe { device.destroy_semaphore(queue.timeline, None) };
        }
        return Err(error);
    }
    let compute_index = usize::from(compute.is_some());
    let present_index = if present.is_some() { 1 + compute_index } else { 0 };
    let text = |raw: &[core::ffi::c_char]| {
        let bytes: Vec<u8> = raw.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let info = DeviceInfo {
        backend: "vulkan",
        adapter,
        driver: format!("{} {}", text(&driver_props.driver_name), text(&driver_props.driver_info))
            .trim()
            .to_owned(),
    };
    let mut cache_identity = Vec::with_capacity(24);
    cache_identity.extend_from_slice(&properties.vendor_id.to_le_bytes());
    cache_identity.extend_from_slice(&properties.device_id.to_le_bytes());
    cache_identity.extend_from_slice(&properties.pipeline_cache_uuid);
    // Every object is the `Raw`'s from here: the partial record lets them go.
    let instance = partial.instance.take().ok_or_else(|| unsupported("no instance"))?;
    let debug = partial.debug.take();
    let device = partial.device.take().ok_or_else(|| unsupported("no device"))?;
    let sink = partial.sink.take().ok_or_else(|| unsupported("no sink"))?;
    let presents = partial.surface.take().map(|surface| Presents {
        surface,
        swapchain: ash::khr::swapchain::Device::new(&instance, &device),
        timing: timing.then(|| ash::google::display_timing::Device::new(&instance, &device)),
    });
    let raw = Raw {
        entry: ManuallyDrop::new(entry.clone()),
        instance,
        physical,
        device,
        debug,
        sink,
        queues,
        memory,
        properties,
        presents,
        host_query_reset,
        leaking: AtomicBool::new(false),
    };
    let roles = [0, compute_index, present_index];
    Ok(Opened { raw: Arc::new(raw), caps, info, roles, cache_identity })
}

#[cfg(test)]
thread_local! {
    /// A unit test's ask that the devices this thread makes serve the present role from the
    /// graphics queue where its family presents, as a driver of one queue does.
    pub(crate) static PRESENT_ON_GRAPHICS: core::cell::Cell<bool> =
        const { core::cell::Cell::new(false) };
    /// A unit test's ask that the devices this thread makes serve the compute role from the
    /// graphics queue, as a driver of one queue does.
    pub(crate) static COMPUTE_ON_GRAPHICS: core::cell::Cell<bool> =
        const { core::cell::Cell::new(false) };
}

#[cfg(test)]
mod tests {
    use ash::vk;

    use core::ffi::CStr;
    use std::sync::{Arc, Mutex};

    use lactose_rhi_api::{Message, MessageSink, MessageSource};

    use super::{
        APPLE, KHR_SWAPCHAIN_MAINTENANCE1, Sink, bounds, colour_attachments, disabled_driver,
        families, on_message, swapchain_extensions,
    };

    fn family(flags: vk::QueueFlags, count: u32) -> vk::QueueFamilyProperties {
        vk::QueueFamilyProperties { queue_flags: flags, queue_count: count, ..Default::default() }
    }

    /// A sink that keeps the source and text of each message it takes.
    #[derive(Default)]
    struct Kept(Mutex<Vec<(MessageSource, String)>>);

    impl MessageSink for Kept {
        fn message(&self, message: &Message<'_>) {
            self.0.lock().unwrap().push((message.source, message.text.to_owned()));
        }
    }

    /// Calls the messenger's callback as the loader would, with this sink as its user data,
    /// and returns what the sink took.
    fn sent(
        severity: vk::DebugUtilsMessageSeverityFlagsEXT,
        kind: vk::DebugUtilsMessageTypeFlagsEXT,
        id: &CStr,
        text: &CStr,
    ) -> Vec<(MessageSource, String)> {
        let kept = Arc::new(Kept::default());
        let sink = Sink::new(Arc::clone(&kept) as Arc<dyn MessageSink>);
        let data =
            vk::DebugUtilsMessengerCallbackDataEXT::default().message_id_name(id).message(text);
        // SAFETY: `data` lives for the call and names NUL-terminated strings that do, and
        // `user` is the address of a live `Sink`, freed only after the call, as the loader
        // calls it for a living messenger.
        let result = unsafe { on_message(severity, kind, &data, sink.user()) };
        assert_eq!(result, vk::FALSE);
        // SAFETY: no instance or messenger names this sink, and it is freed once.
        unsafe { sink.free() };
        Arc::into_inner(kept).unwrap().0.into_inner().unwrap()
    }

    #[test]
    fn the_callback_sends_every_message_but_the_disabled_driver_notice() {
        let warning = vk::DebugUtilsMessageSeverityFlagsEXT::WARNING;
        let general = vk::DebugUtilsMessageTypeFlagsEXT::GENERAL;
        let loader = c"Loader Message";
        // The loader's two notices, in loader 1.4.363's words.
        let disabled = c"Driver \"dzn_icd.x64.json\" ignored because it was disabled by env var \
                         'VK_LOADER_DRIVERS_DISABLE'";
        let unselected = c"Driver \"libkosmickrisp_icd.json\" ignored because not selected by \
                           env var 'VK_LOADER_DRIVERS_SELECT'";
        assert_eq!(sent(warning, general, loader, disabled), []);
        assert_eq!(
            sent(warning, general, loader, unselected),
            [(MessageSource::Driver, unselected.to_str().unwrap().to_owned())]
        );
        let layout = c"VUID-vkCmdDraw-None-09600";
        let validation = vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION;
        assert_eq!(
            sent(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR, validation, layout, c"a layout"),
            [(MessageSource::Validation, "a layout".to_owned())]
        );
    }

    #[test]
    fn the_loader_s_disabled_driver_notice_alone_is_dropped() {
        let warning = vk::DebugUtilsMessageSeverityFlagsEXT::WARNING;
        let general = vk::DebugUtilsMessageTypeFlagsEXT::GENERAL;
        let id = "Loader Message";
        // The loader's text, as loader 1.4.363 printed it on the M1.
        let notice = |file: &str| {
            format!(
                "Driver \"{file}\" ignored because it was disabled by env var \
                 'VK_LOADER_DRIVERS_DISABLE'"
            )
        };
        for file in ["dzn_icd.x64.json", "dzn_icd.x86.json", "libkosmickrisp_icd.json"] {
            assert!(disabled_driver(warning, general, id, &notice(file)), "{file}");
        }

        let dzn = notice("dzn_icd.x64.json");
        // Another variable's notice of the same kind.
        let select = dzn.replace("VK_LOADER_DRIVERS_DISABLE", "VK_LOADER_DRIVERS_SELECT");
        assert!(!disabled_driver(warning, general, id, &select));
        // The loader's notice of a driver `VK_LOADER_DRIVERS_SELECT` left out, as the M1 heard it.
        let unselected = "Driver \"libkosmickrisp_icd.json\" ignored because not selected by env \
                          var 'VK_LOADER_DRIVERS_SELECT'";
        assert!(!disabled_driver(warning, general, id, unselected));
        // Another id.
        assert!(!disabled_driver(warning, general, "Validation", &dzn));
        assert!(!disabled_driver(warning, general, "", &dzn));
        // Another type bit, beside the general one or alone.
        for kind in [
            general | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION,
            general | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
            vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION,
            vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
        ] {
            assert!(!disabled_driver(warning, kind, id, &dzn), "{kind:?}");
        }
        // Another severity.
        let error = vk::DebugUtilsMessageSeverityFlagsEXT::ERROR;
        assert!(!disabled_driver(error, general, id, &dzn));
        assert!(!disabled_driver(warning | error, general, id, &dzn));
        // A character more or less, at either end or inside.
        assert!(!disabled_driver(warning, general, id, &format!("{dzn}.")));
        assert!(!disabled_driver(warning, general, id, &format!(" {dzn}")));
        assert!(!disabled_driver(warning, general, id, &dzn[..dzn.len() - 1]));
        assert!(!disabled_driver(warning, general, id, &dzn.replace("ignored", "Ignored")));
        // A `"` in the file name, which could carry another sentence inside it.
        assert!(!disabled_driver(warning, general, id, &notice("dzn\"icd.json")));
        assert!(!disabled_driver(warning, general, id, &notice("\"")));
        // The prefix and the suffix overlapping on one `"`.
        let overlap = "Driver \" ignored because it was disabled by env var \
                       'VK_LOADER_DRIVERS_DISABLE'";
        assert!(!disabled_driver(warning, general, id, overlap));
        // An empty text.
        assert!(!disabled_driver(warning, general, id, ""));
    }

    #[test]
    fn compute_takes_a_family_that_does_not_draw_first() {
        let all = vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE | vk::QueueFlags::TRANSFER;
        let compute = vk::QueueFlags::COMPUTE | vk::QueueFlags::TRANSFER;
        // MoltenVK's four families of one queue each.
        assert_eq!(families(&[family(all, 1); 4]), Some((0, Some((1, 0)))));
        // lavapipe's one family of one queue.
        assert_eq!(families(&[family(all, 1)]), Some((0, None)));
        assert_eq!(families(&[family(all, 2)]), Some((0, Some((0, 1)))));
        assert_eq!(
            families(&[family(all, 2), family(all, 1), family(compute, 1)]),
            Some((0, Some((2, 0))))
        );
        assert_eq!(families(&[family(compute, 1)]), None);
    }

    #[test]
    fn viewport_bounds_round_inward_and_hold_to_what_apple_honours() {
        assert_eq!(bounds([-32768.0, 32767.0], APPLE), [-16384, 16383]);
        assert_eq!(bounds([-32768.0, 32767.0], 0x10DE), [-32768, 32767]);
        assert_eq!(bounds([-8192.5, 8191.5], 0x10DE), [-8192, 8191]);
    }

    /// Each of the four limits, alone the least, is the count reported.
    #[test]
    fn colour_attachments_are_the_least_of_the_four_limits() {
        let limits = |outputs: [u32; 4]| vk::PhysicalDeviceLimits {
            max_color_attachments: outputs[0],
            max_fragment_output_attachments: outputs[1],
            max_per_stage_descriptor_input_attachments: outputs[2],
            max_descriptor_set_input_attachments: outputs[3],
            ..Default::default()
        };
        // The M1's drivers' figures.
        assert_eq!(colour_attachments(&limits([8, 8, 256, 256])), 8);
        // Four figures that differ, each limit the least in turn.
        for least in 0..4 {
            let mut outputs = [12, 9, 7, 6];
            outputs.rotate_right(least);
            outputs[least] = 5;
            assert_eq!(colour_attachments(&limits(outputs)), 5, "{outputs:?}");
        }
    }

    /// A swapchain's maintenance extension is of a form the instance enabled for its
    /// surface: never the `EXT` form over a `KHR` surface form alone.
    #[test]
    fn the_swapchain_maintenance_form_follows_the_surface_form_enabled() {
        const SWAPCHAIN: &CStr = ash::khr::swapchain::NAME;
        const EXT: &CStr = ash::ext::swapchain_maintenance1::NAME;
        const KHR: &CStr = KHR_SWAPCHAIN_MAINTENANCE1;
        let (swapchain, ext) = (SWAPCHAIN, EXT);
        let khr = KHR;
        let offering = |names: &'static [&'static CStr]| move |name: &CStr| names.contains(&name);
        const BOTH: &[&CStr] = &[SWAPCHAIN, EXT, KHR];
        assert_eq!(swapchain_extensions(offering(BOTH), [true, true]), Some([swapchain, ext]));
        assert_eq!(swapchain_extensions(offering(BOTH), [false, true]), Some([swapchain, khr]));
        assert_eq!(swapchain_extensions(offering(BOTH), [true, false]), Some([swapchain, ext]));
        const EXT_ONLY: &[&CStr] = &[SWAPCHAIN, EXT];
        assert_eq!(swapchain_extensions(offering(EXT_ONLY), [false, true]), None);
        const KHR_ONLY: &[&CStr] = &[SWAPCHAIN, KHR];
        assert_eq!(swapchain_extensions(offering(KHR_ONLY), [true, false]), None);
        const NEITHER: &[&CStr] = &[EXT, KHR];
        assert_eq!(swapchain_extensions(offering(NEITHER), [true, true]), None);
    }
}
