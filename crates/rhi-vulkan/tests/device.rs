//! What the Vulkan device holds beyond the suite's cases: its creation on the driver the
//! loader finds, a device-only buffer filled through a staging copy, the pipelines of the
//! engine's shader, a workgroup or an entry point the module does not declare, a heap past
//! the driver's support and a resource past the device's size, the pipeline cache's start
//! from bytes that fail each check and a cache directory that cannot be written, the drops
//! while a thread unwinds, timestamps around a lagging dispatch and a lagging render pass, the
//! driver's verdict on both with the timestamps in the work's own submit, the times of its
//! creation feedback, and
//! each validator's canary but thread safety's, which is a unit test (`src/canary.rs`), and
//! the one device and driver on which GPU-assisted validation's address canary skips where
//! its read is not heard.
//! `cargo xtask gpu` runs every canary in a process of its own and checks that it said its
//! known message and nothing else.

use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_core::ErrorKind;
use lactose_rhi_api::conformance::{Lag, LagRate};
use lactose_rhi_api::{
    AddressMode, BufferCopy, BufferDesc, BufferHandle, BufferImageCopy, BufferReach, BufferState,
    BufferTransition, BufferUsage, CacheStart, ColourAttachment, ColourTargetDesc, ComputePass,
    ComputePipelineDesc, ComputePipelineHandle, Constant, ConstantValue, CookedShader, Cull,
    Device, DeviceRequest, Encoder, Extent, Filter, Format, GraphicsPipelineDesc,
    GraphicsPipelineHandle, ImageDesc, ImageHandle, ImageMemory, ImageRange, ImageState,
    ImageTransition, ImageUsage, Load, MemoryBlockDesc, MemoryClass, PassReach, QueuePath,
    QueueRole, Rect, RenderPass, Rule, SamplerDesc, Sharing, StageDesc, StateOn, Store, Submit,
    Target, TimelinePoint, WriteMask,
};
use lactose_rhi_vulkan::{StageTimes, Timestamps, VulkanDevice};

use crate::{Counting, engine_shader, request, suite_shader};

const PATIENCE: Duration = Duration::from_secs(20);

fn device(sink: &Arc<Counting>) -> VulkanDevice {
    VulkanDevice::new(request(Arc::clone(sink) as _)).expect("a Vulkan device")
}

#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn device_reports_its_driver_and_sends_nothing_when_clean() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let info = device.info();
    eprintln!("{info:?}\n{:?}", device.capabilities());
    assert_eq!(info.backend, "vulkan");
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn device_buffer_is_filled_through_a_staging_copy() {
    const SIZE: u64 = 4096;
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let buffer = |usage, memory| {
        let desc =
            BufferDesc { label: "staging", size: SIZE, usage, memory, sharing: Sharing::Exclusive };
        device.create_buffer(&desc).expect("a buffer")
    };
    let upload = buffer(BufferUsage::COPY_SOURCE, MemoryClass::Upload);
    let middle =
        buffer(BufferUsage::COPY_SOURCE.union(BufferUsage::COPY_DESTINATION), MemoryClass::Device);
    let readback = buffer(BufferUsage::COPY_DESTINATION, MemoryClass::Readback);
    let bytes: Vec<u8> = (0..SIZE).map(|at| (at * 7 % 251) as u8).collect();
    device
        .write_buffer(upload, 0, SIZE, &mut |out| out.copy_from_slice(&bytes))
        .expect("the host write");
    let on = |state| StateOn { state, queue: QueueRole::Graphics };
    let mut encoder = device.create_encoder(QueueRole::Graphics, "staging").expect("an encoder");
    let all = [BufferCopy { source_offset: 0, destination_offset: 0, size: SIZE }];
    encoder.transition_buffers(&[
        BufferTransition {
            buffer: upload,
            from: on(BufferState::Undefined),
            to: on(BufferState::CopySource),
        },
        BufferTransition {
            buffer: middle,
            from: on(BufferState::Undefined),
            to: on(BufferState::CopyDestination),
        },
    ]);
    encoder.copy_buffer(upload, middle, &all);
    encoder.transition_buffers(&[
        BufferTransition {
            buffer: middle,
            from: on(BufferState::CopyDestination),
            to: on(BufferState::CopySource),
        },
        BufferTransition {
            buffer: readback,
            from: on(BufferState::Undefined),
            to: on(BufferState::CopyDestination),
        },
    ]);
    encoder.copy_buffer(middle, readback, &all);
    encoder.transition_buffers(&[BufferTransition {
        buffer: readback,
        from: on(BufferState::CopyDestination),
        to: on(BufferState::HostRead),
    }]);
    let timeline = device.create_timeline(0).expect("a timeline");
    let done = TimelinePoint { timeline, value: 1 };
    let mut encoders = [encoder];
    device
        .submit(
            QueueRole::Graphics,
            Submit { encoders: &mut encoders, waits: &[], signals: &[done] },
        )
        .expect("the submit");
    assert!(device.wait_timeline(done, PATIENCE).expect("the wait"), "the copies did not complete");
    let mut read = Vec::new();
    device
        .read_buffer(readback, 0, SIZE, &mut |got| read.extend_from_slice(got))
        .expect("the host read");
    assert_eq!(read, bytes);
    drop(encoders);
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// Submits `encoder` to the graphics queue and waits for it.
fn run(device: &VulkanDevice, encoder: Box<dyn Encoder>) {
    let timeline = device.create_timeline(0).expect("a timeline");
    let done = TimelinePoint { timeline, value: 1 };
    let mut encoders = [encoder];
    device
        .submit(
            QueueRole::Graphics,
            Submit { encoders: &mut encoders, waits: &[], signals: &[done] },
        )
        .expect("the submit");
    assert!(device.wait_timeline(done, PATIENCE).expect("the wait"), "the work did not complete");
}

fn buffer(device: &VulkanDevice, usage: BufferUsage, memory: MemoryClass) -> BufferHandle {
    let desc =
        BufferDesc { label: "canary", size: 4096, usage, memory, sharing: Sharing::Exclusive };
    device.create_buffer(&desc).expect("a buffer")
}

/// Whether `sink` heard `id`, and nothing without it.
fn heard_alone(sink: &Counting, id: &str) {
    let texts = sink.texts();
    eprintln!("the canary heard: {texts:?}");
    assert!(!texts.is_empty(), "the canary {id} was not heard: is the layer loaded?");
    assert!(texts.iter().all(|text| text.contains(id)), "{texts:?}");
}

/// Core validation's canary: an image declared in `SampledRead` that has never left
/// `Undefined`, a breach of the "Null alone" column the layer reports at the submit.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn canary_core_validation_reports_a_wrong_layout() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let source = buffer(&device, BufferUsage::COPY_SOURCE, MemoryClass::Upload);
    let extent = Extent { width: 4, height: 4 };
    let image = device
        .create_image(&ImageDesc {
            label: "canary",
            format: Format::Rgba8Unorm,
            extent,
            mips: 1,
            layers: 1,
            usage: ImageUsage::SAMPLED.union(ImageUsage::COPY_DESTINATION),
            memory: ImageMemory::Own,
            sharing: Sharing::Exclusive,
        })
        .expect("an image");
    let on = |state| StateOn { state, queue: QueueRole::Graphics };
    let mut encoder = device.create_encoder(QueueRole::Graphics, "canary").expect("an encoder");
    encoder.transition_buffers(&[BufferTransition {
        buffer: source,
        from: on(BufferState::Undefined),
        to: on(BufferState::CopySource),
    }]);
    encoder.transition_images(&[ImageTransition {
        image,
        range: ImageRange::FIRST,
        from: StateOn { state: ImageState::SampledRead, queue: QueueRole::Graphics },
        to: StateOn { state: ImageState::CopyDestination, queue: QueueRole::Graphics },
    }]);
    let rect = Rect { x: 0, y: 0, extent };
    encoder.copy_buffer_to_image(
        source,
        image,
        &[BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect }],
    );
    run(&device, encoder);
    drop(device);
    heard_alone(&sink, "current layout is VK_IMAGE_LAYOUT_UNDEFINED");
}

/// Synchronisation validation's canary: two copies into one range with no barrier between
/// them, a race of the "Null alone" column.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn canary_synchronisation_validation_reports_a_race() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let source = buffer(&device, BufferUsage::COPY_SOURCE, MemoryClass::Upload);
    let target = buffer(&device, BufferUsage::COPY_DESTINATION, MemoryClass::Device);
    let on = |state| StateOn { state, queue: QueueRole::Graphics };
    let mut encoder = device.create_encoder(QueueRole::Graphics, "canary").expect("an encoder");
    encoder.transition_buffers(&[
        BufferTransition {
            buffer: source,
            from: on(BufferState::Undefined),
            to: on(BufferState::CopySource),
        },
        BufferTransition {
            buffer: target,
            from: on(BufferState::Undefined),
            to: on(BufferState::CopyDestination),
        },
    ]);
    let all = [BufferCopy { source_offset: 0, destination_offset: 0, size: 4096 }];
    encoder.copy_buffer(source, target, &all);
    encoder.copy_buffer(source, target, &all);
    run(&device, encoder);
    drop(device);
    heard_alone(&sink, "SYNC-HAZARD-WRITE-AFTER-WRITE");
}

/// The canary of synchronisation validation's load-after-store check
/// (`syncval_load_op_after_store_op_validation`, verification row 211): a colour target
/// stored by one render pass and kept by the next with no transition between them, a breach
/// of the "Null alone" column. The layer reports a load after a store between two render pass
/// instances only with the setting on.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn canary_load_after_store_validation_reports_a_kept_target() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let image = device
        .create_image(&ImageDesc {
            label: "canary",
            format: Format::Rgba8Unorm,
            extent: Extent { width: 4, height: 4 },
            mips: 1,
            layers: 1,
            usage: ImageUsage::COLOUR,
            memory: ImageMemory::Own,
            sharing: Sharing::Exclusive,
        })
        .expect("an image");
    let mut encoder = device.create_encoder(QueueRole::Graphics, "canary").expect("an encoder");
    encoder.transition_images(&[ImageTransition {
        image,
        range: ImageRange::FIRST,
        from: StateOn { state: ImageState::Undefined, queue: QueueRole::Graphics },
        to: StateOn { state: ImageState::ColourAttachment, queue: QueueRole::Graphics },
    }]);
    let target = Target { image, mip: 0, layer: 0 };
    for load in [Load::Clear([0.0; 4]), Load::Keep] {
        let colour = [ColourAttachment { target, load, store: Store::Store, local_read: false }];
        encoder.begin_render_pass(&RenderPass {
            label: "canary",
            colour: &colour,
            depth: None,
            reach: PassReach::NOTHING,
        });
        encoder.end_pass();
    }
    run(&device, encoder);
    drop(device);
    heard_alone(&sink, LOAD_AFTER_STORE_CANARY);
}

/// What the load-after-store canary must say.
const LOAD_AFTER_STORE_CANARY: &str = "SYNC-HAZARD-READ-AFTER-WRITE";

/// Synchronisation validation's canary across queues: a colour target stored by a graphics
/// submit that a lagging dispatch holds in flight, and taken from `Undefined` (a layout
/// transition, a write) by a compute submit with no semaphore between them, a race of the
/// "Null alone" column. The layer hears it only while it does not know the graphics submit
/// complete, which the device learns through waits alone (verification row 211). A device
/// whose compute role shares the graphics queue has no second queue to race on.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn canary_synchronisation_validation_reports_a_race_across_queues() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    if device.capabilities().queues.compute != QueuePath::Own {
        eprintln!(
            "canary_synchronisation_validation_reports_a_race_across_queues: skipped, compute \
             shares the graphics queue"
        );
        return;
    }
    let image = device
        .create_image(&ImageDesc {
            label: "canary",
            format: Format::Rgba8Unorm,
            extent: Extent { width: 4, height: 4 },
            mips: 1,
            layers: 1,
            usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
            memory: ImageMemory::Own,
            sharing: Sharing::Exclusive,
        })
        .expect("an image");
    let lag = lag_of(&device, QueueRole::Graphics, LAG);
    let mut graphics = lagging(&device, QueueRole::Graphics, lag.rounds());
    graphics.transition_images(&[ImageTransition {
        image,
        range: ImageRange::FIRST,
        from: StateOn { state: ImageState::Undefined, queue: QueueRole::Graphics },
        to: StateOn { state: ImageState::ColourAttachment, queue: QueueRole::Graphics },
    }]);
    let target = Target { image, mip: 0, layer: 0 };
    let colour = [ColourAttachment {
        target,
        load: Load::Clear([0.0; 4]),
        store: Store::Store,
        local_read: false,
    }];
    graphics.begin_render_pass(&RenderPass {
        label: "canary",
        colour: &colour,
        depth: None,
        reach: PassReach::NOTHING,
    });
    graphics.end_pass();
    let mut compute = device.create_encoder(QueueRole::Compute, "canary").expect("an encoder");
    compute.transition_images(&[ImageTransition {
        image,
        range: ImageRange::FIRST,
        from: StateOn { state: ImageState::Undefined, queue: QueueRole::Compute },
        to: StateOn { state: ImageState::CopySource, queue: QueueRole::Compute },
    }]);
    let timeline = device.create_timeline(0).expect("a timeline");
    let done = TimelinePoint { timeline, value: 1 };
    let mut first = [graphics];
    let submitted = Instant::now();
    device
        .submit(QueueRole::Graphics, Submit { encoders: &mut first, waits: &[], signals: &[done] })
        .expect("the graphics submit");
    let mut second = [compute];
    device
        .submit(QueueRole::Compute, Submit { encoders: &mut second, waits: &[], signals: &[] })
        .expect("the compute submit");
    let at_compute = "the graphics submit was in flight at the compute one";
    lag_held(&device, done, lag, submitted, at_compute);
    assert!(device.wait_timeline(done, PATIENCE).expect("the wait"), "the work did not complete");
    drop((first, second));
    drop(device);
    heard_alone(&sink, CROSS_QUEUE_CANARY);
}

/// What the cross-queue canary must say.
const CROSS_QUEUE_CANARY: &str = "SYNC-HAZARD-WRITE-RACING-WRITE";

/// Synchronisation validation's canary across two submits of one queue, which a device with
/// one queue runs too: a lagging submit copies into a buffer, and a second submit, made while
/// the first is in flight, takes the buffer from `CopySource` (it is in `CopyDestination`) and
/// copies into it again, a race of the "Null alone" column. As across queues, the layer hears
/// it only while it does not know the first submit complete (verification row 211).
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn canary_synchronisation_validation_reports_a_race_across_submits() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let on = |state| StateOn { state, queue: QueueRole::Graphics };
    let source = buffer(&device, BufferUsage::COPY_SOURCE, MemoryClass::Upload);
    let target = buffer(&device, BufferUsage::COPY_DESTINATION, MemoryClass::Device);
    let all = [BufferCopy { source_offset: 0, destination_offset: 0, size: 4096 }];
    let lag = lag_of(&device, QueueRole::Graphics, LAG);
    let mut first = lagging(&device, QueueRole::Graphics, lag.rounds());
    first.transition_buffers(&[
        BufferTransition {
            buffer: source,
            from: on(BufferState::Undefined),
            to: on(BufferState::CopySource),
        },
        BufferTransition {
            buffer: target,
            from: on(BufferState::Undefined),
            to: on(BufferState::CopyDestination),
        },
    ]);
    first.copy_buffer(source, target, &all);
    let mut second = device.create_encoder(QueueRole::Graphics, "canary").expect("an encoder");
    second.transition_buffers(&[BufferTransition {
        buffer: target,
        from: on(BufferState::CopySource),
        to: on(BufferState::CopyDestination),
    }]);
    second.copy_buffer(source, target, &all);
    let timeline = device.create_timeline(0).expect("a timeline");
    let lagged = TimelinePoint { timeline, value: 1 };
    let done = TimelinePoint { timeline, value: 2 };
    let mut first = [first];
    let submitted = Instant::now();
    device
        .submit(
            QueueRole::Graphics,
            Submit { encoders: &mut first, waits: &[], signals: &[lagged] },
        )
        .expect("the first submit");
    let mut second = [second];
    device
        .submit(QueueRole::Graphics, Submit { encoders: &mut second, waits: &[], signals: &[done] })
        .expect("the second submit");
    let at_second = "the first submit was in flight at the second";
    lag_held(&device, lagged, lag, submitted, at_second);
    assert!(device.wait_timeline(done, PATIENCE).expect("the wait"), "the work did not complete");
    drop((first, second));
    drop(device);
    heard_alone(&sink, "SYNC-HAZARD-WRITE-AFTER-WRITE");
}

/// How long [`lagging`]'s dispatch runs where a test needs it in flight.
const LAG: Duration = Duration::from_secs(1);

/// `store.slang`'s lag that lasts `lasting` on `role`'s queue, its rounds timed there under
/// the test's own validation: on the desktop under GPU-assisted validation, a count sized on
/// the M1 did not outlast the validator's cost at a host wait. Nothing may be pending on the
/// queue.
fn lag_of(device: &VulkanDevice, role: QueueRole, lasting: Duration) -> Lag {
    LagRate::store(device, kernel(device, "store.cs_main"), role).lag(lasting)
}

/// Checks that `point`, behind `lag`, whose submit began at `submitted`, is pending: that the
/// lag held when `what`. Prints the lag, the host's time from its submit to the check, and
/// the timeline's value against the point, whether it held or not, and fails with them where
/// it did not.
fn lag_held(device: &VulkanDevice, point: TimelinePoint, lag: Lag, submitted: Instant, what: &str) {
    let checked = submitted.elapsed();
    let pending = !device.wait_timeline(point, Duration::ZERO).expect("a wait of no time");
    let value = device.timeline_value(point.timeline).expect("the timeline's value");
    let figures = format!(
        "{lag}; {checked:?} from its submit to the check; the timeline at {value}, the point {}",
        point.value
    );
    eprintln!("a lag checked, held {pending}: {what}; {figures}");
    assert!(pending, "the lag held: {what}; {figures}");
}

/// An encoder of `role` whose first command is a dispatch of `rounds` of `store.slang`'s
/// (from [`lag_of`] for a lag), so that what it records after is in flight when its submit
/// returns.
fn lagging(device: &VulkanDevice, role: QueueRole, rounds: u32) -> Box<dyn Encoder> {
    let mut encoder = device.create_encoder(role, "lagging").expect("an encoder");
    lag_into(device, &mut *encoder, rounds);
    encoder
}

/// Records [`lagging`]'s dispatch of `rounds` into `encoder`.
fn lag_into(device: &VulkanDevice, encoder: &mut dyn Encoder, rounds: u32) {
    let role = encoder.queue();
    let pipeline = kernel(device, "store.cs_main");
    let scratch = buffer(device, BufferUsage::DEVICE_ADDRESS, MemoryClass::Device);
    let on = |state| StateOn { state, queue: role };
    encoder.transition_buffers(&[BufferTransition {
        buffer: scratch,
        from: on(BufferState::Undefined),
        to: on(BufferState::ShaderWrite),
    }]);
    let declared = [BufferReach { buffer: scratch, state: BufferState::ShaderWrite }];
    encoder.begin_compute_pass(&ComputePass {
        label: "lagging",
        reach: PassReach { slots: &[], buffers: &declared },
    });
    encoder.bind_compute_pipeline(pipeline);
    // `store.slang`'s block: one word of 7, after `rounds` rounds.
    encoder.push_address(0, scratch, 0);
    encoder.push_bytes(8, &1u32.to_le_bytes());
    encoder.push_bytes(12, &rounds.to_le_bytes());
    encoder.push_bytes(16, &7u32.to_le_bytes());
    encoder.dispatch([1, 1, 1]);
    encoder.end_pass();
}

/// A promise of a compute submit in flight, with no gate, is pending: a graphics signal of
/// its timeline with no wait is refused, and so is a host signal above it, since nothing
/// orders either after the promise. The suite's
/// `timeline_signalled_from_two_queues_before_the_first_is_seen_is_refused` holds null to
/// the same; a lagging dispatch holds the submit in flight here.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn signal_beside_another_queues_promise_in_flight_is_refused() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    if device.capabilities().queues.compute != QueuePath::Own {
        eprintln!(
            "signal_beside_another_queues_promise_in_flight_is_refused: skipped, compute shares \
             the graphics queue"
        );
        return;
    }
    let timeline = device.create_timeline(0).expect("a timeline");
    let at = |value| TimelinePoint { timeline, value };
    let lag = lag_of(&device, QueueRole::Compute, LAG);
    let mut first = [lagging(&device, QueueRole::Compute, lag.rounds())];
    // A timeline of the lag's own, which neither signal below can move: a submit reads the
    // driver's values, so the lag must outlast both.
    let lagged =
        TimelinePoint { timeline: device.create_timeline(0).expect("a timeline"), value: 1 };
    let signals = [at(1), lagged];
    let submitted = Instant::now();
    device
        .submit(QueueRole::Compute, Submit { encoders: &mut first, waits: &[], signals: &signals })
        .expect("the lagging submit");
    let signal = |signals: &[TimelinePoint]| {
        device.submit(QueueRole::Graphics, Submit { encoders: &mut [], waits: &[], signals })
    };
    let beside = signal(&[at(2)]);
    let above = device.signal_timeline(at(2));
    lag_held(&device, lagged, lag, submitted, "the promise was in flight at both signals");
    let refused = beside.expect_err("a signal beside the promise in flight");
    assert_eq!(Rule::of(&refused), Some(Rule::Timeline), "{refused}");
    let refused = above.expect_err("a host signal above the promise");
    assert_eq!(Rule::of(&refused), Some(Rule::Timeline), "{refused}");
    assert!(device.wait_timeline(at(1), PATIENCE).expect("the wait"), "the lag did not end");
    signal(&[at(2)]).expect("the signal once the promise is seen");
    assert!(device.wait_timeline(at(2), PATIENCE).expect("the wait"), "the signal did not land");
    drop(first);
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// A compute stage whose workgroup is not its module's `LocalSize` is refused before the
/// driver sees it, since Vulkan dispatches workgroups of the module's size alone; the same
/// stage of its module's size is made.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn workgroup_other_than_the_modules_is_refused() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let shader = suite_shader("workgroup.cs_main").expect("the suite's cooked shaders");
    assert_eq!(shader.workgroup, Some([8, 4, 2]), "workgroup.slang's size");
    let make = |shader: &CookedShader| {
        let stage = StageDesc { shader, constants: &[] };
        device.create_compute_pipeline(&ComputePipelineDesc { label: "device", stage })
    };
    for other in [[4, 4, 2], [8, 4, 1], [2, 8, 2]] {
        let shader = CookedShader { workgroup: Some(other), ..shader.clone() };
        let refused = make(&shader).expect_err("a workgroup other than the module's");
        assert_eq!(refused.kind(), ErrorKind::InvalidData, "{refused}");
    }
    make(&shader).expect("the module's own workgroup");
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn entry_point_the_module_does_not_declare_is_refused() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let shader = |name: &str| suite_shader(name).expect("the suite's cooked shaders");
    let (vertex, fragment) = (shader("fill.vs_main"), shader("fill.fs_main"));
    let targets = [ColourTargetDesc { format: Format::Rgba8Unorm, write_mask: WriteMask::ALL }];
    let make = |vertex: &CookedShader, fragment: &CookedShader| {
        device.create_graphics_pipeline(&GraphicsPipelineDesc {
            label: "device",
            vertex: StageDesc { shader: vertex, constants: &[] },
            fragment: Some(StageDesc { shader: fragment, constants: &[] }),
            colour: &targets,
            depth: None,
            cull: Cull::None,
        })
    };
    let renamed = |shader: &CookedShader, entry: &str| CookedShader {
        entry: entry.to_owned(),
        ..shader.clone()
    };
    // A name the module lacks, and the other stage's name, which the module declares of the
    // other execution model.
    let cases = [
        (renamed(&vertex, "no_such_entry"), fragment.clone()),
        (renamed(&vertex, &fragment.entry), fragment.clone()),
        (vertex.clone(), renamed(&fragment, "no_such_entry")),
        (vertex.clone(), renamed(&fragment, &vertex.entry)),
    ];
    for (vertex, fragment) in &cases {
        let refused = make(vertex, fragment).expect_err("an entry the module does not declare");
        assert_eq!(refused.kind(), ErrorKind::InvalidData, "{refused}");
    }
    make(&vertex, &fragment).expect("the module's own entries");
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn heap_past_the_drivers_support_is_refused() {
    // MoltenVK 1.4.2 supports at most 1211 slots and samplers in one set, below its
    // `maxPerSetDescriptors` of 1212, and 1024 samplers live: so it makes the first and
    // refuses the rest. KosmicKrisp makes all seven.
    let sink = Arc::new(Counting::default());
    let driver = device(&sink).info().driver.clone();
    let mut made = Vec::new();
    for (slots, samplers) in
        [(1147, 64), (1148, 64), (1149, 64), (4096, 64), (1_000_000, 64), (1024, 256), (1024, 1024)]
    {
        let sink = Arc::new(Counting::default());
        let device = VulkanDevice::new(DeviceRequest {
            heap_slots: slots,
            samplers,
            ..request(Arc::clone(&sink) as _)
        });
        match &device {
            Ok(_) => {
                eprintln!("{slots} slots and {samplers} samplers: made");
                made.push((slots, samplers));
            }
            Err(refused) => {
                eprintln!("{slots} slots and {samplers} samplers: {refused}");
                assert_eq!(refused.kind(), ErrorKind::Unsupported, "{refused}");
            }
        }
        drop(device);
        // A device made past its support is one the layer reports.
        assert_eq!(sink.count(), 0, "{slots} slots, {samplers} samplers: {:?}", sink.texts());
    }
    // The boundary the crate's README states: a driver that moves it moves the README.
    if driver.starts_with("MoltenVK") {
        assert_eq!(made, [(1147, 64)], "{driver}");
    }
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn resource_past_the_devices_size_is_refused() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    for size in [1 << 40, 1 << 62] {
        let desc = BufferDesc {
            label: "device",
            size,
            usage: BufferUsage::COPY_DESTINATION,
            memory: MemoryClass::Device,
            sharing: Sharing::Exclusive,
        };
        let refused = device.create_buffer(&desc).expect_err("a buffer past the device's size");
        assert_eq!(refused.kind(), ErrorKind::ResourceExhausted, "{refused}");
        let block = MemoryBlockDesc { label: "device", size };
        let refused =
            device.create_memory_block(&block).expect_err("a block past the device's size");
        assert_eq!(refused.kind(), ErrorKind::ResourceExhausted, "{refused}");
    }
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// A device's cache start from `bytes`, which sends nothing.
fn start(bytes: Vec<u8>) -> CacheStart {
    let sink = Arc::new(Counting::default());
    let request = DeviceRequest { pipeline_cache: bytes, ..request(Arc::clone(&sink) as _) };
    let device = VulkanDevice::new(request).expect("a device, whatever its cache's bytes");
    let start = device.pipeline_stats().cache;
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
    start
}

/// The driver's own sealed bytes load, and bytes that fail one of the checks made before the
/// driver is handed them start the cache empty, each check failed alone; nothing is heard.
/// The driver may be handed only bytes it returned, at the size it returned
/// (VUID-VkPipelineCacheCreateInfo-initialDataSize-00768 and -00769), so no case seals
/// bytes it did not write as a good cache.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn cache_that_fails_a_check_starts_empty() {
    let sink = Arc::new(Counting::default());
    let sealed = device(&sink).pipeline_cache().expect("the cache's bytes");
    assert_eq!(start(Vec::new()), CacheStart::Empty);
    assert_eq!(start(sealed.clone()), CacheStart::Loaded);
    let mut truncated = sealed.clone();
    truncated.truncate(sealed.len() / 2);
    assert_eq!(start(truncated), CacheStart::Rejected, "a truncated file");
    let mut checksum = sealed.clone();
    *checksum.last_mut().expect("bytes") ^= 1;
    assert_eq!(start(checksum), CacheStart::Rejected, "a wrong checksum");
    // A byte of the driver's payload changed after the seal: the checksum no longer holds.
    let mut corrupt = sealed.clone();
    let inside = sealed.len() - 8 - 16;
    corrupt[inside] ^= 0x5a;
    assert_eq!(start(corrupt), CacheStart::Rejected, "a corrupt payload");
    // The payload starts with the driver's own header, 32 bytes where the driver returns it
    // whole (lavapipe of Mesa 26.2.4 to 26.2.6 returns 20): a sealed cache of a payload whose
    // header names another device is stale.
    let payload = lactose_rhi_api::open_cache(&sealed, identity(&sealed)).expect("the payload");
    let stated = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
    eprintln!("the driver's payload is {} bytes, its header stating {stated}", payload.len());
    // The address canary's skip reads the vendor and the device from the identity.
    assert_eq!(
        identity(&sealed).0.get(..8),
        payload.get(8..16),
        "the identity's vendor and device"
    );
    let mut stale = payload.to_vec();
    stale[8] ^= 0xff;
    let resealed = lactose_rhi_api::seal_cache(identity(&sealed), &stale).expect("a seal");
    assert_eq!(start(resealed), CacheStart::Rejected, "a stale header");
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// The identity a sealed cache carries: the bytes after its magic, version and length.
fn identity(sealed: &[u8]) -> lactose_rhi_api::CacheIdentity<'_> {
    let len = u32::from_le_bytes([sealed[8], sealed[9], sealed[10], sealed[11]]) as usize;
    lactose_rhi_api::CacheIdentity(&sealed[12..12 + len])
}

/// The engine's shader, `shaders/surface.slang`, as the cook wrote it, makes its two
/// pipelines on the device: its surface with its specialisation constant given, into one
/// target, and its resolve, which reads target 0 through the local read and writes target 1.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn engine_shader_makes_its_pipelines() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let shader = |name: &str| engine_shader(name).expect("the engine's cooked shaders");
    let (vertex, surface, resolve) =
        (shader("surface.vs_main"), shader("surface.fs_main"), shader("surface.fs_resolve"));
    let constants = [Constant { id: 0, value: ConstantValue::Uint(7) }];
    let target = ColourTargetDesc { format: Format::Rgba8Unorm, write_mask: WriteMask::ALL };
    // The resolve reads target 0 as its input, so it may not write it.
    let read = ColourTargetDesc { write_mask: WriteMask::NONE, ..target };
    for (fragment, constants, colour) in
        [(&surface, &constants[..], &[target][..]), (&resolve, &[][..], &[read, target][..])]
    {
        let desc = GraphicsPipelineDesc {
            label: "engine",
            vertex: StageDesc { shader: &vertex, constants: &[] },
            fragment: Some(StageDesc { shader: fragment, constants }),
            colour,
            depth: None,
            cull: Cull::None,
        };
        device.create_graphics_pipeline(&desc).expect("a pipeline of the engine's shader");
    }
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// A compute pipeline of the suite's cooked `name`.
fn kernel(device: &VulkanDevice, name: &str) -> ComputePipelineHandle {
    let shader = suite_shader(name).expect("the suite's cooked shaders");
    let stage = StageDesc { shader: &shader, constants: &[] };
    device
        .create_compute_pipeline(&ComputePipelineDesc { label: "device", stage })
        .expect("a compute pipeline")
}

/// Writes a device's cache bytes into `dir` as a caller does at shutdown.
fn save_cache(dir: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("pipeline.cache"), bytes)
}

/// A cache directory that cannot be written is reported, and costs the cache alone: the
/// device still makes a pipeline and runs work, and still gives its cache's bytes.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn unwritable_cache_directory_is_reported_and_the_run_goes_on() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    // A directory below a regular file cannot be made on any host, whoever runs the test.
    let file = std::env::temp_dir().join(format!("lactose-cache-{}", std::process::id()));
    std::fs::write(&file, b"not a directory").expect("a file in the temporary directory");
    let dir = file.join("cache");
    let bytes = device.pipeline_cache().expect("the cache's bytes");
    let saved = save_cache(&dir, &bytes);
    std::fs::remove_file(&file).expect("the file removed");
    let Err(error) = saved else { panic!("{} was written", dir.display()) };
    eprintln!("the pipeline cache was not saved to {}: {error}; the run goes on", dir.display());
    let pipeline = kernel(&device, "store.cs_main");
    let target = buffer(&device, BufferUsage::DEVICE_ADDRESS, MemoryClass::Device);
    let on = |state| StateOn { state, queue: QueueRole::Graphics };
    let mut encoder = device.create_encoder(QueueRole::Graphics, "after").expect("an encoder");
    encoder.transition_buffers(&[BufferTransition {
        buffer: target,
        from: on(BufferState::Undefined),
        to: on(BufferState::ShaderWrite),
    }]);
    let declared = [BufferReach { buffer: target, state: BufferState::ShaderWrite }];
    encoder.begin_compute_pass(&ComputePass {
        label: "after",
        reach: PassReach { slots: &[], buffers: &declared },
    });
    encoder.bind_compute_pipeline(pipeline);
    // `store.slang`'s block: 16 words of 7 upward, with no lag.
    encoder.push_address(0, target, 0);
    encoder.push_bytes(8, &[16, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0]);
    encoder.dispatch([1, 1, 1]);
    encoder.end_pass();
    run(&device, encoder);
    assert!(!device.pipeline_cache().expect("the cache's bytes").is_empty());
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// GPU-assisted validation's canary: a shader's read across the end of a buffer it reaches
/// through its address, which no check before the driver can see. Run by
/// `cargo xtask gpu --gpu-assisted` alone: without that validator the read is the driver's
/// to make, of bytes past the buffer. Where it is not heard, the test prints where the
/// buffers lay. The read runs on every device, and a read that is heard passes as heard
/// wherever it ran, so that a fix in the layer or the driver shows. The test skips only where
/// nothing was heard, on the one device and driver where the check is known to report no
/// read ([`address_check_is_silent`]); any other message still fails it.
#[test]
#[ignore = "needs GPU-assisted validation: cargo xtask gpu --gpu-assisted"]
fn canary_gpu_assisted_validation_reports_a_read_past_a_buffer() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let silent = address_check_skip(&device);
    let placed = read_past_a_buffer(&device);
    drop(device);
    if sink.count() == 0 {
        eprintln!("{placed}");
        if let Some(why) = silent {
            eprintln!(
                "canary_gpu_assisted_validation_reports_a_read_past_a_buffer: skipped, not heard \
                 where {why}"
            );
            return;
        }
    }
    heard_alone(&sink, GPU_ASSISTED_CANARY);
}

/// Metal's shader validation's canary, in a run under MoltenVK: the same read past a buffer,
/// which Metal reports on standard error, where `cargo xtask gpu` must hear it
/// (`METAL_CANARY`). The layer, without GPU-assisted validation, hears nothing of it.
#[test]
#[ignore = "needs Metal's shader validation: cargo xtask gpu --driver moltenvk"]
fn canary_metal_shader_validation_reports_a_read_past_a_buffer() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    // Printed whatever was heard: the run, not the test, hears Metal's report.
    eprintln!("{}", read_past_a_buffer(&device));
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// Runs a dispatch of `copy.slang` whose last read, of word 64, begins inside a buffer of 64
/// words and 2 bytes and ends past it, and gives where the buffers lay.
///
/// GPU-assisted validation (layer 1.4.363, `inst_buffer_device_address_range` in
/// `buffer_device_address.comp`) holds an access to the ranges it keeps of the buffers whose
/// addresses were asked for, each `[address, address + size)` by the buffer's created size and
/// not its memory's, no two overlapping: an access is valid only inside one range, and one that
/// begins in a range and ends past it is refused whatever range follows. A read of the whole
/// word past a buffer of whole words is not: where an allocator places the next buffer at its
/// end, the read lies in that buffer's range and is valid. Metal's shader validation hears the
/// same read under MoltenVK, at offset 256.
fn read_past_a_buffer(device: &VulkanDevice) -> String {
    const WORDS: u32 = 64;
    // Two bytes short of a word more: the read of word `WORDS` straddles the buffer's end.
    const SIZE: u64 = WORDS as u64 * 4 + 2;
    let pipeline = kernel(device, "copy.cs_main");
    let desc = |size| BufferDesc {
        label: "canary",
        size,
        usage: BufferUsage::DEVICE_ADDRESS,
        memory: MemoryClass::Device,
        sharing: Sharing::Exclusive,
    };
    let from = device.create_buffer(&desc(SIZE)).expect("a buffer");
    let to_size = u64::from(WORDS * 8);
    let to = device.create_buffer(&desc(to_size)).expect("a buffer");
    let address = |buffer| device.buffer_address(buffer).expect("an address");
    let (from_at, to_at) = (address(from), address(to));
    let read = from_at + u64::from(WORDS) * 4;
    let placed = format!(
        "the read of [{read:#x}, {:#x}), from `from` at {from_at:#x}, {SIZE} bytes; `to` at \
         {to_at:#x}, {to_size} bytes",
        read + 4
    );
    // Neither buffer holds the whole read: `from` by its size, `to` wherever it was placed.
    let holds = |at: u64, size: u64| at <= read && read + 4 <= at + size;
    assert!(
        !holds(from_at, SIZE) && !holds(to_at, to_size),
        "a buffer the test made holds the read: {placed}"
    );
    let on = |state| StateOn { state, queue: QueueRole::Graphics };
    let mut encoder = device.create_encoder(QueueRole::Graphics, "canary").expect("an encoder");
    encoder.transition_buffers(&[
        BufferTransition {
            buffer: from,
            from: on(BufferState::Undefined),
            to: on(BufferState::ShaderRead),
        },
        BufferTransition {
            buffer: to,
            from: on(BufferState::Undefined),
            to: on(BufferState::ShaderWrite),
        },
    ]);
    let declared = [
        BufferReach { buffer: from, state: BufferState::ShaderRead },
        BufferReach { buffer: to, state: BufferState::ShaderWrite },
    ];
    encoder.begin_compute_pass(&ComputePass {
        label: "canary",
        reach: PassReach { slots: &[], buffers: &declared },
    });
    encoder.bind_compute_pipeline(pipeline);
    // `copy.slang`'s block: one word more than `from` holds whole, each copied with nothing
    // added.
    encoder.push_address(0, from, 0);
    encoder.push_address(8, to, 0);
    encoder.push_bytes(16, &(WORDS + 1).to_le_bytes());
    encoder.push_bytes(20, &0u32.to_le_bytes());
    encoder.dispatch([2, 1, 1]);
    encoder.end_pass();
    run(device, encoder);
    placed
}

/// What GPU-assisted validation's canary must say.
const GPU_ASSISTED_CANARY: &str = "VUID-RuntimeSpirv-PhysicalStorageBuffer64";

/// The vendor, the device and the driver, as `DeviceInfo::driver` gives it whole, on which
/// the layer's check of a device address reports no read (D165): the AMD integrated GPU
/// `desktop-windows-igpu` under AMD's driver package 26.11.2, whose Vulkan driver is version
/// 2.0.353 there. The same package's driver of the RX 9060 XT, 2.0.416 with the `LLPC`
/// compiler, hears the canary, and the heap canary is heard on this device under this driver.
const ADDRESS_CHECK_SILENT: (u32, u32, &str) =
    (0x1002, 0x13c0, "AMD proprietary driver 26.11.2 (AMD proprietary shader compiler)");

/// Whether the layer's check of a device address is known to report no read on the device
/// `device` of `vendor` under `driver`, `DeviceInfo::driver`: on that device under that
/// driver alone. The driver's string, its name and its information, is matched whole: its
/// numeric version is not on the backend's surface, and a package of another number, or
/// another compiler, is another driver, under which the canary must be heard. Under this one
/// the read still runs, and is heard if the layer or the driver hears it.
fn address_check_is_silent(vendor: u32, device: u32, driver: &str) -> bool {
    (vendor, device, driver) == ADDRESS_CHECK_SILENT
}

/// Why the address canary skips on `device` where its read was not heard, if
/// [`address_check_is_silent`] holds of it.
/// The vendor and the device are read from the identity the sealed cache carries
/// (`src/raw.rs`, `cache_identity`: each a little-endian word, from the device's
/// properties), and only under that driver, so that on every other the canary makes no call
/// it did not make before.
fn address_check_skip(device: &VulkanDevice) -> Option<String> {
    let info = device.info();
    if info.driver != ADDRESS_CHECK_SILENT.2 {
        return None;
    }
    let sealed = device.pipeline_cache().expect("the cache's bytes");
    let identity = identity(&sealed).0;
    let word = |at: usize| {
        let bytes = identity.get(at..at + 4).expect("the vendor and the device in the identity");
        u32::from_le_bytes(bytes.try_into().expect("four bytes"))
    };
    let (vendor, id) = (word(0), word(4));
    address_check_is_silent(vendor, id, &info.driver).then(|| {
        format!(
            "the layer's check of a device address reports no read on {} (vendor {vendor:#06x} \
             device {id:#06x}) under {}",
            info.adapter, info.driver
        )
    })
}

/// The address canary's skip holds of the one device under the one driver it names, and of
/// no device the gate has run on, nor of another driver of that device.
#[test]
fn address_check_is_silent_on_one_device_under_one_driver() {
    let (amd, igpu, rx) = (0x1002, 0x13c0, 0x7590);
    let silent = "AMD proprietary driver 26.11.2 (AMD proprietary shader compiler)";
    assert!(address_check_is_silent(amd, igpu, silent));
    // The RX 9060 XT beside it, under the same package, and by its own identity.
    assert!(!address_check_is_silent(amd, rx, "AMD proprietary driver 26.11.2 (LLPC)"));
    assert!(!address_check_is_silent(amd, rx, silent));
    // Another driver of the integrated GPU: another package, another compiler, another
    // vendor's driver, a part of the string or more than it.
    for driver in [
        "AMD proprietary driver 26.12.1 (AMD proprietary shader compiler)",
        "AMD proprietary driver 26.11.3 (AMD proprietary shader compiler)",
        "AMD proprietary driver 26.11.2 (LLPC)",
        "AMD proprietary driver 26.11.2",
        "AMD proprietary driver 26.11.2 (AMD proprietary shader compiler) ",
        "AMD open-source driver 2025.Q2.1 (LLPC)",
        "radv Mesa 26.2.6",
    ] {
        assert!(!address_check_is_silent(amd, igpu, driver), "{driver}");
    }
    // The laptop's RTX 4070, and the M1 under MoltenVK and under KosmicKrisp.
    assert!(!address_check_is_silent(0x10de, 0x2820, "NVIDIA 610.78"));
    assert!(!address_check_is_silent(0x106b, 0x1b02_0207, "MoltenVK 1.4.2"));
    let kosmickrisp = "KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89)";
    assert!(!address_check_is_silent(0x106b, 0x0064, kosmickrisp));
    // The silent driver's string on another vendor's device of the same number.
    assert!(!address_check_is_silent(0x10de, igpu, silent));
}

/// GPU-assisted validation's canary of the heap: a draw that samples slot `heap_slots`, one
/// past the heap's end, by an index in push bytes, which no check before the driver can see.
/// Run by `cargo xtask gpu --gpu-assisted` alone, as the canary of a read past a buffer is.
#[test]
#[ignore = "needs GPU-assisted validation: cargo xtask gpu --gpu-assisted"]
fn canary_gpu_assisted_validation_reports_a_slot_past_the_heap() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let shader = |name: &str| suite_shader(name).expect("the suite's cooked shaders");
    let (vertex, fragment) = (shader("sample.vs_main"), shader("sample.fs_main"));
    let colour = [ColourTargetDesc { format: Format::Rgba8Unorm, write_mask: WriteMask::ALL }];
    let pipeline = device
        .create_graphics_pipeline(&GraphicsPipelineDesc {
            label: "canary",
            vertex: StageDesc { shader: &vertex, constants: &[] },
            fragment: Some(StageDesc { shader: &fragment, constants: &[] }),
            colour: &colour,
            depth: None,
            cull: Cull::None,
        })
        .expect("a pipeline");
    let sampler = device
        .create_sampler(&SamplerDesc {
            magnify: Filter::Nearest,
            minify: Filter::Nearest,
            mip: Filter::Nearest,
            address_u: AddressMode::ClampToEdge,
            address_v: AddressMode::ClampToEdge,
        })
        .expect("a sampler");
    let image = device
        .create_image(&ImageDesc {
            label: "canary",
            format: Format::Rgba8Unorm,
            extent: Extent { width: 4, height: 4 },
            mips: 1,
            layers: 1,
            usage: ImageUsage::COLOUR,
            memory: ImageMemory::Own,
            sharing: Sharing::Exclusive,
        })
        .expect("an image");
    let mut encoder = device.create_encoder(QueueRole::Graphics, "canary").expect("an encoder");
    encoder.transition_images(&[ImageTransition {
        image,
        range: ImageRange::FIRST,
        from: StateOn { state: ImageState::Undefined, queue: QueueRole::Graphics },
        to: StateOn { state: ImageState::ColourAttachment, queue: QueueRole::Graphics },
    }]);
    let target = Target { image, mip: 0, layer: 0 };
    let load = Load::Clear([0.0; 4]);
    encoder.begin_render_pass(&RenderPass {
        label: "canary",
        colour: &[ColourAttachment { target, load, store: Store::Store, local_read: false }],
        depth: None,
        reach: PassReach::NOTHING,
    });
    encoder.bind_graphics_pipeline(pipeline);
    // `sample.slang`'s block: the slot, the left and the right half's sampler, the side.
    let past = device.capabilities().heap_slots;
    encoder.push_bytes(0, &past.to_le_bytes());
    encoder.push_bytes(4, &sampler.0.to_le_bytes());
    encoder.push_bytes(8, &sampler.0.to_le_bytes());
    encoder.push_bytes(12, &4u32.to_le_bytes());
    encoder.draw(0..3, 0..1);
    encoder.end_pass();
    run(&device, encoder);
    drop(device);
    heard_alone(&sink, GPU_ASSISTED_HEAP_CANARY);
}

/// What GPU-assisted validation's heap canary must say.
const GPU_ASSISTED_HEAP_CANARY: &str = "VUID-vkCmdDraw-None-10068";

/// Whether the run turns GPU-assisted validation on, whose teardown at the process's exit
/// aborts over a device leaked on purpose.
fn gpu_assisted() -> bool {
    std::env::var("VK_KHRONOS_VALIDATION_GPUAV_ENABLE").is_ok_and(|value| value == "true")
}

/// Submits an encoder with nothing in it to the graphics queue, held by a wait for `gate`.
fn held(device: &VulkanDevice, gate: TimelinePoint) -> [Box<dyn Encoder>; 1] {
    let encoder = device.create_encoder(QueueRole::Graphics, "held").expect("an encoder");
    let mut encoders = [encoder];
    device
        .submit(
            QueueRole::Graphics,
            Submit { encoders: &mut encoders, waits: &[gate], signals: &[] },
        )
        .expect("the submit, held by its wait");
    encoders
}

/// A last holder dropped while its thread unwinds, with a submit pending, leaks the device
/// whole and returns: nothing the leaked messengers name is freed, so the box their user
/// data points at keeps its count of the sink.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn a_drop_while_unwinding_with_a_submit_pending_keeps_the_messengers_sink() {
    if gpu_assisted() {
        eprintln!(
            "a_drop_while_unwinding_with_a_submit_pending_keeps_the_messengers_sink: skipped, \
             GPU-assisted validation aborts at exit over a leaked device"
        );
        return;
    }
    const PANIC: &str = "the test's panic, with a submit pending";
    let sink = Arc::new(Counting::default());
    // Made before the closure, and the closure's panic held to the test's own text, so that a
    // device or a submit refused fails by its own name and not as a sink freed.
    let device = device(&sink);
    let unwound = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let device = device;
        let timeline = device.create_timeline(0).expect("a timeline");
        let _encoders = held(&device, TimelinePoint { timeline, value: 1 });
        assert_eq!(Arc::strong_count(&sink), 2, "the device's count of the sink");
        std::panic::panic_any(PANIC);
    }));
    let unwound = unwound.expect_err("the closure panics");
    assert_eq!(unwound.downcast_ref::<&str>(), Some(&PANIC), "a panic not the test's own");
    assert_eq!(Arc::strong_count(&sink), 2, "the leaked messengers' sink was freed");
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// A last holder dropped while its thread unwinds, with nothing pending, tears the device
/// down as a drop that does not unwind does, its sampler included, which validation would
/// report left alive.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn a_drop_while_unwinding_with_nothing_pending_destroys_everything() {
    const PANIC: &str = "the test's panic, with nothing pending";
    let sink = Arc::new(Counting::default());
    // As above: a device or a submit refused is not the test's own panic.
    let device = device(&sink);
    let unwound = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let device = device;
        let desc = SamplerDesc {
            magnify: Filter::Linear,
            minify: Filter::Linear,
            mip: Filter::Nearest,
            address_u: AddressMode::ClampToEdge,
            address_v: AddressMode::Repeat,
        };
        device.create_sampler(&desc).expect("a sampler");
        // A dispatch the run waits for: how long it runs is not the test's.
        run(&device, lagging(&device, QueueRole::Graphics, 1));
        std::panic::panic_any(PANIC);
    }));
    let unwound = unwound.expect_err("the closure panics");
    assert_eq!(unwound.downcast_ref::<&str>(), Some(&PANIC), "a panic not the test's own");
    assert_eq!(Arc::strong_count(&sink), 1, "the device's count of the sink was kept");
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// An encoder dropped while its thread unwinds, with its submit pending, hands its pools to
/// the device; the last holder, on another thread, destroys them once the device is idle.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn an_encoder_dropped_while_unwinding_hands_its_pools_to_the_last_holder() {
    let sink = Arc::new(Counting::default());
    let device = Arc::new(device(&sink));
    let timeline = device.create_timeline(0).expect("a timeline");
    let gate = TimelinePoint { timeline, value: 1 };
    let worker = Arc::clone(&device);
    let unwound = std::thread::spawn(move || {
        let _encoders = held(&worker, gate);
        panic!("the test's panic, with its encoder's submit held");
    })
    .join();
    assert!(unwound.is_err());
    device.signal_timeline(gate).expect("the gate's signal");
    drop(Arc::into_inner(device).expect("the last count of the device"));
    assert_eq!(Arc::strong_count(&sink), 1, "the device's count of the sink was kept");
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// The rule a refused call was refused by, or `None` for a call that was not refused.
fn refused_by(result: lactose_core::Result<()>) -> Option<Rule> {
    result.err().and_then(|error| Rule::of(&error))
}

/// `stamps` read until its first `n` timestamps are all written, or for 10 s: a driver may
/// make a result available a moment after the submit's signal is seen (MoltenVK makes it in
/// the command buffer's completion handler). Every timestamp, where the queue keeps no valid
/// bits, at once.
fn written(stamps: &Timestamps, n: usize) -> Vec<Option<u64>> {
    let bound = Duration::from_secs(10);
    let started = std::time::Instant::now();
    let mut polls = 0_u32;
    loop {
        let read = stamps.read().expect("the read");
        polls += 1;
        if stamps.valid_bits() == 0 || read[..n].iter().all(Option::is_some) {
            eprintln!(
                "the timestamps read at poll {polls}, {:?} after the wait",
                started.elapsed()
            );
            return read;
        }
        assert!(started.elapsed() < bound, "timestamps not available within {bound:?}: {read:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Submits each group of encoders to the graphics queue in turn, each waiting on the one
/// before through a timeline of its own, and waits for the last; returns the groups,
/// completed, and the host's time from the first submit to the wait's end.
fn chained(
    device: &VulkanDevice,
    groups: Vec<Vec<Box<dyn Encoder>>>,
) -> (Vec<Vec<Box<dyn Encoder>>>, Duration) {
    let timeline = device.create_timeline(0).expect("a timeline");
    let started = std::time::Instant::now();
    let mut before = None;
    let mut done = Vec::new();
    for (value, mut group) in (1..).zip(groups) {
        let point = TimelinePoint { timeline, value };
        let waits: Vec<TimelinePoint> = before.into_iter().collect();
        device
            .submit(
                QueueRole::Graphics,
                Submit { encoders: &mut group, waits: &waits, signals: &[point] },
            )
            .expect("the submit");
        before = Some(point);
        done.push(group);
    }
    let last = before.expect("a group to submit");
    assert!(device.wait_timeline(last, PATIENCE).expect("the wait"), "the work never ended");
    let host = started.elapsed();
    device.destroy_timeline(timeline).expect("the timeline's destruction");
    (done, host)
}

/// Holds each round's GPU time between two timestamps, paired with the host's time for the
/// round's submits and wait, to the work between them, `lag` of it: no more than the round's
/// host time, and no less than 0.8 of it less 2 ms, the 2 ms and the fifth for the host's
/// submits, its wake from the wait and a stall of the host's in the round. The floor is each
/// round's own: a floor the fastest round set lets a slower round read a quarter short. A
/// timestamp latched a quarter of the work early or late (0.75 or 0.25 of the host's time, as
/// MoltenVK did in other layouts) falls under the floor once the round lasts more than 40 ms on
/// the host, which each round is held to first, so that a lag that fell short fails as one.
/// A floor of 0.9 of the host's time less 2 ms failed a round of 109 ms on the GPU and 124 ms
/// on the host under MoltenVK, with another lane's build loading the M1 to 37.
fn within_the_lag(rounds: &[(Duration, Duration)], lag: Lag) {
    for (round, &(gpu, host)) in rounds.iter().enumerate() {
        eprintln!("round {round}: {gpu:?} on the GPU and {host:?} on the host");
        if let Err(why) = in_the_band(gpu, host) {
            panic!("round {round}: {why}; {lag}");
        }
    }
}

/// Whether `gpu`, a round's time between two timestamps, is in [`within_the_lag`]'s band of
/// `host`, its time on the host; or why it is not, a round too short to tell among them.
fn in_the_band(gpu: Duration, host: Duration) -> Result<(), String> {
    let floor = host.mul_f64(0.8).saturating_sub(Duration::from_millis(2));
    if floor <= host.mul_f64(0.75) {
        return Err(format!(
            "the lag held: it lasted {host:?} on the host, too short for the band to tell a \
             timestamp latched a quarter of it early or late"
        ));
    }
    if gpu > host {
        return Err(format!("{gpu:?} on the GPU, past the host's {host:?}"));
    }
    if gpu < floor {
        return Err(format!("{gpu:?} on the GPU, under the band's {floor:?}"));
    }
    Ok(())
}

/// Timestamps around a lagging dispatch, each written in an encoder submitted alone, the
/// dispatch's submit between them and each submit waiting on the one before: unwritten ones
/// read `None`, the two read the lag within [`within_the_lag`]'s band, and the first encoder,
/// reset and written again, reads the later write. Each misuse is refused, the encoder left
/// recording. The layout is the render pass test's, the one that held under both M1 drivers.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn timestamps_around_a_lagging_dispatch_read_its_lag() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let zero = device.create_timestamps(QueueRole::Graphics, 0).map(|_| ());
    assert_eq!(zero.map_err(|error| error.kind()), Err(ErrorKind::InvalidData));
    let stamps = device.create_timestamps(QueueRole::Graphics, 3).expect("a timestamp pool");
    let bits = stamps.valid_bits();
    eprintln!("the graphics queue keeps {bits} valid bits");
    assert_eq!(stamps.read().expect("the read"), [None; 3], "a timestamp read unwritten");

    let compute = device.create_timestamps(QueueRole::Compute, 1).expect("a compute pool");
    let mut first = device.create_encoder(QueueRole::Graphics, "first").expect("an encoder");
    let encoding = Some(Rule::Encoding);
    assert_eq!(refused_by(stamps.write(&mut *first, 3)), encoding, "an index past the pool");
    assert_eq!(refused_by(compute.write(&mut *first, 0)), encoding, "a pool of another role");
    first.begin_compute_pass(&ComputePass { label: "open", reach: PassReach::NOTHING });
    assert_eq!(refused_by(stamps.write(&mut *first, 0)), encoding, "a write inside a pass");
    first.end_pass();

    let lag = lag_of(&device, QueueRole::Graphics, PASS);
    let mut earlier = None;
    let mut kept = Some(first);
    let mut rounds = Vec::new();
    for round in 0..2 {
        let mut first = kept.take().expect("the first encoder, reset");
        stamps.write(&mut *first, 0).expect("the first write");
        let work = lagging(&device, QueueRole::Graphics, lag.rounds());
        let mut last = device.create_encoder(QueueRole::Graphics, "last").expect("an encoder");
        stamps.write(&mut *last, 1).expect("the write after the lag");
        let (mut done, host) = chained(&device, vec![vec![first], vec![work], vec![last]]);
        let again = stamps.write(&mut *done[0][0], 0);
        assert_eq!(refused_by(again), encoding, "a write into a submitted encoder");
        let read = written(&stamps, 2);
        if bits == 0 {
            assert_eq!(read, [None; 3], "a queue with no valid bits wrote a timestamp");
            eprintln!("no valid bits: host time alone, {host:?}");
            break;
        }
        let (Some(start), Some(end), None) = (read[0], read[1], read[2]) else {
            panic!("round {round}: the written timestamps did not both read: {read:?}");
        };
        rounds.push((stamps.elapsed(start, end), host));
        if let Some(earlier) = earlier {
            assert!(start > earlier, "the encoder reset and written again read its first write");
        }
        earlier = Some(end);
        let mut first = done.swap_remove(0).pop().expect("the first encoder");
        first.reset().expect("the reset of the completed encoder");
        kept = Some(first);
    }
    if !rounds.is_empty() {
        within_the_lag(&rounds, lag);
    }
    drop(kept);
    drop(stamps);
    drop(compute);
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// The passes of a render pass test whose one draw lags: a full-screen triangle of
/// `lag.slang` into a 1024 x 1024 target, whose fragment stage runs a given number of rounds.
///
/// The target is large so that each fragment is short: a pass of 100 ms ([`PASS`]) is, by an
/// estimate of how many fragments the M1 runs at once, some 64 waves of about 1.6 ms each. The
/// M1 restarts its GPU, and either Vulkan driver loses the device, where a render pass's
/// fragments each run long: at a load of 3, fragments of 100 ms (a 64 x 64 target, one wave to
/// the pass); at loads of 16 to 40, fragments of about 25 ms (a 256 x 256 target, four waves to
/// a pass of 100 ms), the pass lost a little under halfway through, in most runs of 16 rounds.
/// Fragments of about 6 ms (a 512 x 512 target) held at loads of 3 and of 41 to 44, and this
/// target's of about 7 to 14 ms, in the timing's longest runs, held in 4 of 4 at loads of 20
/// to 22, so this target's at the pass are a sixteenth of the shortest seen lost. A dispatch of
/// one invocation of 100 ms is not lost.
///
/// The large target weakens the band's catch of MoltenVK's latch with the second timestamp
/// written in the pass's encoder. Without Metal's validation, at 256 x 256 that layout latched
/// at about a quarter of the pass and failed every run; at 1024 x 1024 it reads mostly 0.85 to
/// 0.99 of the host's time, with sporadic early latches, and failed the band in 3 of 5 runs.
/// With Metal's API and shader validation on, as `cargo xtask gpu --driver moltenvk` runs, even
/// 256 x 256 showed no quarter latch in 2 runs.
struct LagPass {
    image: ImageHandle,
    pipeline: GraphicsPipelineHandle,
}

impl LagPass {
    const SIDE: u32 = 1024;

    /// The pipeline and its target, the target made a colour attachment.
    fn new(device: &VulkanDevice) -> Self {
        let vertex = suite_shader("lag.vs_main").expect("the suite's cooked shaders");
        let fragment = suite_shader("lag.fs_main").expect("the suite's cooked shaders");
        let target = ColourTargetDesc { format: Format::Rgba8Unorm, write_mask: WriteMask::ALL };
        let pipeline = device
            .create_graphics_pipeline(&GraphicsPipelineDesc {
                label: "lag",
                vertex: StageDesc { shader: &vertex, constants: &[] },
                fragment: Some(StageDesc { shader: &fragment, constants: &[] }),
                colour: &[target],
                depth: None,
                cull: Cull::None,
            })
            .expect("the lag's pipeline");
        let image = device
            .create_image(&ImageDesc {
                label: "lag",
                format: Format::Rgba8Unorm,
                extent: Extent { width: Self::SIDE, height: Self::SIDE },
                mips: 1,
                layers: 1,
                usage: ImageUsage::COLOUR,
                memory: ImageMemory::Own,
                sharing: Sharing::Exclusive,
            })
            .expect("the lag's target");
        let mut encoder = device.create_encoder(QueueRole::Graphics, "lag").expect("an encoder");
        let on = |state| StateOn { state, queue: QueueRole::Graphics };
        encoder.transition_images(&[ImageTransition {
            image,
            range: ImageRange::FIRST,
            from: on(ImageState::Undefined),
            to: on(ImageState::ColourAttachment),
        }]);
        run(device, encoder);
        Self { image, pipeline }
    }

    /// An encoder of the one render pass, each pixel `lag` rounds.
    fn encoder(&self, device: &VulkanDevice, lag: u32) -> Box<dyn Encoder> {
        let mut encoder = device.create_encoder(QueueRole::Graphics, "lag").expect("an encoder");
        self.draw_into(&mut *encoder, lag);
        encoder
    }

    /// Records the one render pass, each pixel `lag` rounds, into `encoder`.
    fn draw_into(&self, encoder: &mut dyn Encoder, lag: u32) {
        let colour = [ColourAttachment {
            target: Target { image: self.image, mip: 0, layer: 0 },
            load: Load::Clear([0.0; 4]),
            store: Store::Store,
            local_read: false,
        }];
        encoder.begin_render_pass(&RenderPass {
            label: "lag",
            colour: &colour,
            depth: None,
            reach: PassReach::NOTHING,
        });
        encoder.bind_graphics_pipeline(self.pipeline);
        // `lag.slang`'s block: the rounds, and a word it does not read.
        let mut push = [0_u8; 8];
        push[..4].copy_from_slice(&lag.to_le_bytes());
        encoder.push_bytes(0, &push);
        encoder.draw(0..3, 0..1);
        encoder.end_pass();
    }
}

/// How long the work of each round of the timestamps tests runs, the dispatch of
/// [`timestamps_around_a_lagging_dispatch_read_its_lag`] and the render pass of
/// [`timestamps_in_submits_around_a_lagging_render_pass_read_its_lag`]. A timestamp latched a
/// quarter of the work early or late falls under [`within_the_lag`]'s band once a round lasts
/// 40 ms on the host; at 100 ms the band's fifth and 2 ms take a stall of the host's of up to
/// 22 ms in a round.
const PASS: Duration = Duration::from_millis(100);

/// Timestamps in submits of their own on either side of a lagging render pass's submit, each
/// submit waiting on the one before, read the pass in each of 16 rounds of about 100 ms
/// ([`PASS`]) on any GPU, within [`within_the_lag`]'s band: the layout `gpu-cost` writes its
/// pair in. The pass's rounds are timed on the device first, under the test's own
/// validation. A count sized on the M1, about 21 ms there, ran in 4.3 to 7.5 ms on a desktop
/// GPU under GPU-assisted validation, where a band too narrow to tell a quarter-point latch
/// failed its fastest round against the floor its first round set.
///
/// It is the one layout that held under both M1 drivers. MoltenVK writes a timestamp as a
/// Metal pass of its own, and with the second written in the render pass's encoder after the
/// pass it latched at a quarter point of the pass in some rounds (0.24 or 0.75 of the host's
/// time), the first in an encoder of its own and in the same submit or one of its own alike;
/// KosmicKrisp read the pass in every layout tried. The pair reads the pass and the queue's
/// handoffs between the three submits: about 0.4 ms under MoltenVK and 0.7 ms under
/// KosmicKrisp around a pass of no rounds, on the M1.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn timestamps_in_submits_around_a_lagging_render_pass_read_its_lag() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let work = LagPass::new(&device);
    // From 256 rounds, 2^28 over the target's fragments, so that a software driver's first
    // run stays short.
    let rate =
        LagRate::time(1 << 8, |lag| chained(&device, vec![vec![work.encoder(&device, lag)]]).1);
    let lag = rate.lag(PASS);
    let stamps = device.create_timestamps(QueueRole::Graphics, 2).expect("a timestamp pool");
    let mut rounds = Vec::new();
    for round in 0..16 {
        let mut first = device.create_encoder(QueueRole::Graphics, "first").expect("an encoder");
        stamps.write(&mut *first, 0).expect("the first write");
        let mut last = device.create_encoder(QueueRole::Graphics, "last").expect("an encoder");
        stamps.write(&mut *last, 1).expect("the second write");
        let body = work.encoder(&device, lag.rounds());
        let (_, host) = chained(&device, vec![vec![first], vec![body], vec![last]]);
        let read = written(&stamps, 2);
        if stamps.valid_bits() == 0 {
            eprintln!("no valid bits: host time alone, {host:?}");
            break;
        }
        let (Some(start), Some(end)) = (read[0], read[1]) else {
            panic!("round {round}: the written timestamps did not both read: {read:?}");
        };
        rounds.push((stamps.elapsed(start, end), host));
    }
    if !rounds.is_empty() {
        within_the_lag(&rounds, lag);
    }
    drop(stamps);
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// The most a round of [`in_submit`] may read under its time on the host. The band alone lets
/// 22 ms of a round of 100 ms go unread where a frame's budget is 2 to 4 ms, and MoltenVK read
/// rounds of a render pass a tenth short inside it. A round read right was at most 2.5 ms short
/// on an M1 at a load of 4, the host's submit and its wake from the wait. A loaded host wakes
/// later and fails a driver that read the work right (`README.md`, "Timestamps"), which is then
/// read in the bracket: that overstates a frame where the bracket's own rounds read right.
const SHORT: Duration = Duration::from_millis(3);

/// Whether [`in_submit`] takes `gpu`, a round's time between two timestamps of its own submit,
/// for `host`, its time on the host: in [`within_the_lag`]'s band and no more than [`SHORT`]
/// under it; or why not.
fn read_in_submit(gpu: Duration, host: Duration) -> Result<(), String> {
    in_the_band(gpu, host)?;
    let short = host.saturating_sub(gpu);
    if short > SHORT {
        return Err(format!("{gpu:?} on the GPU, {short:?} short of the host's {host:?}"));
    }
    Ok(())
}

/// The in-submit judgment on told rounds: one that reads a tenth of its work short is inside the
/// bracket's band and no reading of a frame.
#[test]
fn a_round_read_more_than_3_ms_short_in_its_submit_is_outside() {
    let ms = |tenths: u64| Duration::from_micros(100 * tenths);
    let host = ms(1000);
    for held in [1000, 990, 971, 970] {
        assert_eq!(read_in_submit(ms(held), host), Ok(()), "{held}");
    }
    for outside in [969, 900, 790, 750, 1] {
        assert!(read_in_submit(ms(outside), host).is_err(), "{outside}");
    }
    assert_eq!(in_the_band(ms(900), host), Ok(()), "the bracket's band is the wider");
    // Longer than the host's, and a round too short for the band to tell a quarter.
    assert!(read_in_submit(ms(1001), host).is_err());
    assert!(read_in_submit(ms(300), ms(300)).is_err());
}

/// Both timestamps of a pair in the submit that holds the work between them, in its own
/// encoder, over 64 rounds of about 100 ms ([`PASS`]): `record` records `rounds` of the work.
/// Prints each round and then the driver's verdict on `work` in that layout, which
/// `cargo xtask measure` reads:
///
/// ```text
/// in-submit verdict: dispatch: held, 0 of 64 rounds outside the band, at most 1.2ms short
/// in-submit verdict: render pass: failed, 3 of 64 rounds outside the band, at most 99.8ms short
/// ```
///
/// It held only where [`read_in_submit`] takes every round, a round too short to tell counted
/// outside. The last figure is the most any round read under its time on the host: a driver
/// short by less than [`SHORT`] in every round holds, so a reader of the verdict reads that
/// figure beside a frame's budget. A driver that fails is read in the bracket instead (decision
/// 5.17 of the milestone 3 plan), so a failure is a verdict and fails no test: both M1 drivers
/// may latch a timestamp at a Metal pass boundary near its write. A layer's message still fails
/// it.
fn in_submit(work: &str, device: &VulkanDevice, lag: Lag, record: impl Fn(&mut dyn Encoder, u32)) {
    // Under MoltenVK with no validator one round in five to ten of the render pass's latches
    // early: 16 rounds pass one run in four, and a measurement's layout would be luck.
    const ROUNDS: usize = 64;
    let stamps = device.create_timestamps(QueueRole::Graphics, 2).expect("a timestamp pool");
    let (mut outside, mut greatest) = (0, Duration::ZERO);
    for round in 0..ROUNDS {
        let mut encoder =
            device.create_encoder(QueueRole::Graphics, "in-submit").expect("an encoder");
        stamps.write(&mut *encoder, 0).expect("the first write");
        record(&mut *encoder, lag.rounds());
        stamps.write(&mut *encoder, 1).expect("the second write");
        let (_, host) = chained(device, vec![vec![encoder]]);
        let read = written(&stamps, 2);
        if stamps.valid_bits() == 0 {
            println!("in-submit verdict: {work}: failed, the queue keeps no valid bits");
            return;
        }
        let (Some(start), Some(end)) = (read[0], read[1]) else {
            panic!("round {round}: the written timestamps did not both read: {read:?}");
        };
        let gpu = stamps.elapsed(start, end);
        let judged = read_in_submit(gpu, host);
        greatest = greatest.max(host.saturating_sub(gpu));
        outside += usize::from(judged.is_err());
        eprintln!(
            "round {round}: {gpu:?} on the GPU and {host:?} on the host{}",
            judged.err().map_or_else(String::new, |why| format!(": {why}; {lag}"))
        );
    }
    let verdict = if outside == 0 { "held" } else { "failed" };
    let rounds =
        format!("{outside} of {ROUNDS} rounds outside the band, at most {greatest:?} short");
    println!("in-submit verdict: {work}: {verdict}, {rounds}");
}

/// The driver's verdict on both timestamps inside a lagging dispatch's own submit
/// ([`in_submit`]), beside [`timestamps_around_a_lagging_dispatch_read_its_lag`]'s bracket.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn timestamps_in_a_lagging_dispatchs_submit_give_the_drivers_verdict() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let lag = lag_of(&device, QueueRole::Graphics, PASS);
    in_submit("dispatch", &device, lag, |encoder, rounds| lag_into(&device, encoder, rounds));
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// The driver's verdict on both timestamps inside a lagging render pass's own submit
/// ([`in_submit`]), beside
/// [`timestamps_in_submits_around_a_lagging_render_pass_read_its_lag`]'s bracket.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn timestamps_in_a_lagging_render_passs_submit_give_the_drivers_verdict() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let work = LagPass::new(&device);
    let rate =
        LagRate::time(1 << 8, |lag| chained(&device, vec![vec![work.encoder(&device, lag)]]).1);
    in_submit("render pass", &device, rate.lag(PASS), |encoder, rounds| {
        work.draw_into(encoder, rounds);
    });
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// The driver's creation feedback gives a time for each stage it counts as a hit or a miss,
/// and none where it counts none, never zero in place of silence.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn creation_feedback_times_the_stages_it_reports() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    assert_eq!(device.stage_times(), StageTimes::default(), "a device that made no pipeline");
    let heard = |device: &VulkanDevice| {
        let stats = device.pipeline_stats();
        stats.stage_hits + stats.stage_misses
    };
    kernel(&device, "store.cs_main");
    let compute = heard(&device);
    LagPass::new(&device);
    let drawn = heard(&device) - compute;
    let times = device.stage_times();
    eprintln!("{compute} of 1 compute and {drawn} of 2 drawn stages reported: {times:?}");
    assert_eq!(times.compute.is_some(), compute == 1);
    let of_drawn = [times.vertex, times.fragment].iter().flatten().count() as u64;
    assert_eq!(of_drawn, drawn);
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// An encoder that wrote a timestamp and is dropped while its thread unwinds, with its
/// submit pending and the pool's own count dropped first, hands the pool's count to the
/// device with its command pool: the layer hears no destroy of a pool in use.
#[test]
#[ignore = "needs a Vulkan driver: cargo xtask gpu"]
fn an_unwinding_encoder_holds_its_timestamps_until_the_device_is_idle() {
    let sink = Arc::new(Counting::default());
    let device = Arc::new(device(&sink));
    let timeline = device.create_timeline(0).expect("a timeline");
    let gate = TimelinePoint { timeline, value: 1 };
    let worker = Arc::clone(&device);
    let unwound = std::thread::spawn(move || {
        let stamps = worker.create_timestamps(QueueRole::Graphics, 1).expect("a pool");
        let mut encoder = worker.create_encoder(QueueRole::Graphics, "held").expect("an encoder");
        stamps.write(&mut *encoder, 0).expect("the write");
        let mut encoders = [encoder];
        worker
            .submit(
                QueueRole::Graphics,
                Submit { encoders: &mut encoders, waits: &[gate], signals: &[] },
            )
            .expect("the submit, held by its wait");
        drop(stamps);
        panic!("the test's panic, with its encoder's submit held");
    })
    .join();
    assert!(unwound.is_err());
    device.signal_timeline(gate).expect("the gate's signal");
    drop(Arc::into_inner(device).expect("the last count of the device"));
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}
