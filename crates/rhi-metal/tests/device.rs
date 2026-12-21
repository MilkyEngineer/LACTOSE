//! What the Metal device holds beyond the suite's cases: its creation on the Mac's device and
//! the requests it refuses, the pipelines of the suite's cooked MSL and Metal libraries, the
//! viewport bounds it reports drawn at in x and in y, a dispatch at its group limit in each
//! dimension, the GPU time of a frame (decision 5.17 of the milestone 3 plan), the readbacks
//! of decision 5.18 that only this backend's own guards hold (the aliases of one block after
//! a lagging writer, a heap slot under a pending frame), a point reached only after the
//! lagging work before it (verification row 184), and the canaries of Metal API validation
//! and shader validation. `cargo xtask gpu` runs each in a process of its own under both
//! validators together, and checks that each canary said its report and nothing else did;
//! the tests `METAL_API_ALONE` names in `tools/xtask` it runs again under API validation
//! alone, since shader validation serialises the GPU's work.

use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_core::ErrorKind;
use lactose_rhi_api::conformance::LagRate;
use lactose_rhi_api::{
    AddressMode, BufferCopy, BufferDesc, BufferHandle, BufferImageCopy, BufferReach, BufferState,
    BufferTransition, BufferUsage, ColourAttachment, ColourTargetDesc, ComputePass,
    ComputePipelineDesc, ComputePipelineHandle, CookedShader, Cull, Device, DeviceRequest, Encoder,
    Extent, Filter, Format, GraphicsPipelineDesc, HeapSlot, ImageDesc, ImageHandle, ImageMemory,
    ImageRange, ImageState, ImageTransition, ImageUsage, Load, MemoryBlockDesc, MemoryClass,
    PassReach, QueueRole, Rect, RenderPass, Rule, SamplerDesc, ShaderStage, ShaderTarget, Sharing,
    StageDesc, StateOn, Store, Submit, Target, TimelinePoint, Viewport, WORKGROUP_SIZE_MAX,
    WriteMask,
};
use lactose_rhi_metal::MetalDevice;

use crate::{Cooked, Counting, request, suite_shader};

const PATIENCE: Duration = Duration::from_secs(20);

/// `state` on the graphics queue.
fn on<S>(state: S) -> StateOn<S> {
    StateOn { state, queue: QueueRole::Graphics }
}

fn device(sink: &Arc<Counting>) -> MetalDevice {
    MetalDevice::new(request(Arc::clone(sink) as _)).expect("a Metal device of the required set")
}

#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn device_reports_its_driver_and_sends_nothing_when_clean() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let info = device.info();
    let caps = device.capabilities();
    eprintln!("{info:?}\n{caps:?}");
    assert_eq!(info.backend, "metal");
    // `docs/verification.md`, the row of the viewport bounds an Apple GPU honours, which
    // `viewport_at_the_far_bound_draws_in_x_and_in_y` probes.
    assert_eq!(caps.viewport_bounds, [-16384, 16383]);
    assert_eq!(caps.viewport_extent, [16384; 2]);
    assert_eq!(caps.compute_groups, [33_554_431, 33_554_431, 67_108_863]);
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn request_outside_what_the_device_offers_is_refused() {
    let sink = Arc::new(Counting::default());
    let base = || request(Arc::clone(&sink) as _);
    let refused = [
        ("a heap of no entries", DeviceRequest { heap_slots: 0, ..base() }, ErrorKind::Unsupported),
        (
            "a heap past what one argument buffer reaches",
            DeviceRequest { heap_slots: 500_001, ..base() },
            ErrorKind::Unsupported,
        ),
        (
            "a sampler table of no entries",
            DeviceRequest { samplers: 0, ..base() },
            ErrorKind::Unsupported,
        ),
        (
            "a sampler table past the argument buffer's samplers",
            DeviceRequest { samplers: u32::MAX, ..base() },
            ErrorKind::Unsupported,
        ),
        (
            "an adapter no device's name contains",
            DeviceRequest { adapter: Some("no such adapter".to_owned()), ..base() },
            ErrorKind::NotFound,
        ),
    ];
    for (what, request, kind) in refused {
        match MetalDevice::new(request) {
            Ok(_) => panic!("{what} was accepted"),
            Err(error) => assert_eq!(error.kind(), kind, "{what}: {error}"),
        }
    }
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// The pipelines of the suite's cooked stages, each as MSL source and as a Metal library:
/// `copy.slang`'s kernel, and `triangles.slang`'s pair writing one target. A Metal library
/// whose first bytes are not its magic is refused as `InvalidData` before Metal reads it.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn cooked_msl_and_metal_libraries_make_their_pipelines() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    for target in [Cooked::Msl, Cooked::MetalLibrary] {
        let shader = |name: &str| suite_shader(name, target).expect("the suite's cooked shaders");
        let kernel = shader("copy.cs_main");
        let stage = StageDesc { shader: &kernel, constants: &[] };
        device
            .create_compute_pipeline(&ComputePipelineDesc { label: "device", stage })
            .unwrap_or_else(|e| panic!("a compute pipeline of {target:?}: {e}"));
        let (vertex, fragment) = (shader("triangles.vs_main"), shader("triangles.fs_main"));
        let desc = GraphicsPipelineDesc {
            label: "device",
            vertex: StageDesc { shader: &vertex, constants: &[] },
            fragment: Some(StageDesc { shader: &fragment, constants: &[] }),
            colour: &[ColourTargetDesc { format: Format::Rgba8Unorm, write_mask: WriteMask::ALL }],
            depth: None,
            cull: Cull::None,
        };
        device
            .create_graphics_pipeline(&desc)
            .unwrap_or_else(|e| panic!("a graphics pipeline of {target:?}: {e}"));
    }
    let mut kernel =
        suite_shader("copy.cs_main", Cooked::MetalLibrary).expect("the suite's cooked shaders");
    assert_eq!(kernel.target, ShaderTarget::MetalLibrary);
    kernel.code[..4].copy_from_slice(b"MTLX");
    let stage = StageDesc { shader: &kernel, constants: &[] };
    let refused = device.create_compute_pipeline(&ComputePipelineDesc { label: "device", stage });
    assert_eq!(refused.map(drop).map_err(|e| e.kind()), Err(ErrorKind::InvalidData));
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// Submits `encoder` to the graphics queue and waits for it.
fn run(device: &MetalDevice, encoder: Box<dyn Encoder>) {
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

/// A stage of MSL `source`, whose entry point is `main0`, with no heap, constants or
/// varyings.
fn msl(stage: ShaderStage, source: &str, outputs: u32) -> CookedShader {
    CookedShader {
        stage,
        target: ShaderTarget::Msl,
        entry: "main0".to_owned(),
        code: source.as_bytes().to_vec(),
        heap: None,
        constants: Vec::new(),
        push_bytes: 0,
        inputs: 0,
        outputs,
        workgroup: (stage == ShaderStage::Compute).then_some([1, 1, 1]),
        varyings: Vec::new(),
    }
}

/// A triangle past the viewport on every side: its vertices at -1 and 3 in clip space.
const PAST: &str = "#include <metal_stdlib>\nusing namespace metal;\n\
    vertex float4 main0(uint id [[vertex_id]]) {\n\
    float2 at = float2((id << 1) & 2, id & 2);\n\
    return float4(at * 2.0 - 1.0, 0.0, 1.0);\n}\n";

/// Every fragment of one colour.
const FILL: &str = "#include <metal_stdlib>\nusing namespace metal;\n\
    fragment float4 main0() { return float4(1.0, 0.5, 0.25, 1.0); }\n";

/// The extent of the target the viewport probe draws into.
const SIDE: u32 = 64;

/// Draws [`PAST`]'s triangle under `viewport` into a cleared `Rgba8Unorm` target of
/// [`SIDE`] texels a side, and reads the target back.
fn drawn(device: &MetalDevice, viewport: Viewport) -> Vec<u8> {
    let extent = Extent { width: SIDE, height: SIDE };
    let image = device
        .create_image(&ImageDesc {
            label: "viewport",
            format: Format::Rgba8Unorm,
            extent,
            mips: 1,
            layers: 1,
            usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
            memory: ImageMemory::Own,
            sharing: Sharing::Exclusive,
        })
        .expect("an image");
    let size = u64::from(SIDE * SIDE * 4);
    let readback = device
        .create_buffer(&BufferDesc {
            label: "viewport",
            size,
            usage: BufferUsage::COPY_DESTINATION,
            memory: MemoryClass::Readback,
            sharing: Sharing::Exclusive,
        })
        .expect("a buffer");
    let (vertex, fragment) =
        (msl(ShaderStage::Vertex, PAST, 0), msl(ShaderStage::Fragment, FILL, 1));
    let pipeline = device
        .create_graphics_pipeline(&GraphicsPipelineDesc {
            label: "viewport",
            vertex: StageDesc { shader: &vertex, constants: &[] },
            fragment: Some(StageDesc { shader: &fragment, constants: &[] }),
            colour: &[ColourTargetDesc { format: Format::Rgba8Unorm, write_mask: WriteMask::ALL }],
            depth: None,
            cull: Cull::None,
        })
        .expect("a pipeline");
    let image_to =
        |from, to| ImageTransition { image, range: ImageRange::FIRST, from: on(from), to: on(to) };
    let mut encoder = device.create_encoder(QueueRole::Graphics, "viewport").expect("an encoder");
    encoder.transition_images(&[image_to(ImageState::Undefined, ImageState::ColourAttachment)]);
    encoder.begin_render_pass(&RenderPass {
        label: "viewport",
        colour: &[ColourAttachment {
            target: Target { image, mip: 0, layer: 0 },
            load: Load::Clear([0.0; 4]),
            store: Store::Store,
            local_read: false,
        }],
        depth: None,
        reach: PassReach::NOTHING,
    });
    encoder.set_viewport(viewport);
    encoder.bind_graphics_pipeline(pipeline);
    encoder.draw(0..3, 0..1);
    encoder.end_pass();
    encoder.transition_images(&[image_to(ImageState::ColourAttachment, ImageState::CopySource)]);
    encoder.transition_buffers(&[BufferTransition {
        buffer: readback,
        from: on(BufferState::Undefined),
        to: on(BufferState::CopyDestination),
    }]);
    let rect = Rect { x: 0, y: 0, extent };
    encoder.copy_image_to_buffer(
        image,
        readback,
        &[BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect }],
    );
    encoder.transition_buffers(&[BufferTransition {
        buffer: readback,
        from: on(BufferState::CopyDestination),
        to: on(BufferState::HostRead),
    }]);
    run(device, encoder);
    let mut read = Vec::new();
    device
        .read_buffer(readback, 0, size, &mut |got| read.extend_from_slice(got))
        .expect("the read");
    read
}

/// The probe of `docs/verification.md`'s row of the viewport bounds an Apple GPU honours, in x
/// and in y: a viewport of the most extent whose far edge is the bound draws every texel of
/// the target under it, with the geometry past the viewport, where the facade's GPU review
/// saw the M1 draw nothing past a far edge near 24,576; and one whose near edge is the bound,
/// and that ends where the target begins, is accepted and draws none.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn viewport_at_the_far_bound_draws_in_x_and_in_y() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let [near, far] = device.capabilities().viewport_bounds;
    let [most, _] = device.capabilities().viewport_extent;
    let (low, high) = (near as f32, far as f32);
    let span = most as f32;
    let side = SIDE as f32;
    let plain = Viewport { x: 0.0, y: 0.0, width: side, height: side, near: 0.0, far: 1.0 };
    let filled: Vec<u8> = [255u8, 128, 64, 255].repeat((SIDE * SIDE) as usize);
    let empty = vec![0u8; (SIDE * SIDE * 4) as usize];
    let probes = [
        ("the far bound in x", Viewport { x: high - span, width: span, ..plain }, &filled),
        ("the far bound in y", Viewport { y: high - span, height: span, ..plain }, &filled),
        ("the near bound in x", Viewport { x: low, width: span, ..plain }, &empty),
        ("the near bound in y", Viewport { y: low, height: span, ..plain }, &empty),
    ];
    for (what, viewport, expected) in probes {
        let read = drawn(&device, viewport);
        let differ =
            read.chunks(4).zip(expected.chunks(4)).filter(|(got, want)| got != want).count();
        assert_eq!(differ, 0, "{what}, {viewport:?}: {differ} texels differ");
    }
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// Metal's shader validation's canary: a dispatch of `copy.slang` whose last read, of word
/// 64, begins inside a buffer of 64 words and 2 bytes and ends past it, through the address
/// in the push block. Metal reports it on standard error, where `cargo xtask gpu` must hear
/// it (`METAL_CANARY`); the device's sink hears nothing.
#[test]
#[ignore = "needs Metal's shader validation: cargo xtask gpu"]
fn canary_metal_shader_validation_reports_a_read_past_a_buffer() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    // Printed whatever was heard: the run, not the test, hears Metal's report.
    eprintln!("{}", read_past_a_buffer(&device));
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// Metal API validation's canary: a dispatch of a kernel that reads a buffer at index 2, which
/// no call binds. API validation asserts as the dispatch is encoded and aborts the process,
/// which `cargo xtask gpu` must see, with the assertion on standard error (`METAL_API_CANARY`).
#[test]
#[ignore = "needs Metal API validation: cargo xtask gpu"]
fn canary_metal_api_validation_asserts_on_a_buffer_never_bound() {
    const UNBOUND: &str = "#include <metal_stdlib>\nusing namespace metal;\n\
        kernel void main0(device uint* x [[buffer(2)]], uint3 id [[thread_position_in_grid]]) {\n\
        if (id.x == 0) { x[0] = 1u; }\n}\n";
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let shader = msl(ShaderStage::Compute, UNBOUND, 0);
    let pipeline = device
        .create_compute_pipeline(&ComputePipelineDesc {
            label: "canary",
            stage: StageDesc { shader: &shader, constants: &[] },
        })
        .expect("a compute pipeline");
    let mut encoder = device.create_encoder(QueueRole::Graphics, "canary").expect("an encoder");
    encoder.begin_compute_pass(&ComputePass { label: "canary", reach: PassReach::NOTHING });
    encoder.bind_compute_pipeline(pipeline);
    encoder.dispatch([1, 1, 1]);
    encoder.end_pass();
    run(&device, encoder);
    // Printed whatever was heard: the run, not the test, hears Metal's assertion.
    eprintln!("the dispatch of a buffer never bound was encoded and ran");
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// A kernel whose last threadgroup in the grid, in whichever dimension has more than one,
/// writes `0xC0FFEE` through the address in its push block.
const LAST_GROUP: &str = "#include <metal_stdlib>\nusing namespace metal;\n\
    struct Push { device uint* out; uint last; };\n\
    kernel void main0(constant Push& push [[buffer(0)]],\n\
        uint3 group [[threadgroup_position_in_grid]],\n\
        uint3 local [[thread_position_in_threadgroup]]) {\n\
      if (all(local == 0) && max(group.x, max(group.y, group.z)) == push.last) {\n\
        push.out[0] = 0xC0FFEEu;\n\
      }\n}\n";

/// A dispatch of as many groups as the device reports in one dimension, of the widest
/// workgroup the contract allows in it, in each dimension: its last group runs, where the
/// thread position in the grid stays within 32 bits. A count past that ran nothing on the
/// M1 once the workgroup was 4 or more wide (the reviewer's G2 of `metal-core`).
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn dispatch_at_the_group_limit_runs_its_last_group_in_each_dimension() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let limit = device.capabilities().compute_groups;
    for dimension in 0..3 {
        let mut workgroup = [1; 3];
        workgroup[dimension] = WORKGROUP_SIZE_MAX[dimension];
        let mut groups = [1; 3];
        groups[dimension] = limit[dimension];
        let shader = CookedShader {
            push_bytes: 12,
            workgroup: Some(workgroup),
            ..msl(ShaderStage::Compute, LAST_GROUP, 0)
        };
        let pipeline = device
            .create_compute_pipeline(&ComputePipelineDesc {
                label: "groups",
                stage: StageDesc { shader: &shader, constants: &[] },
            })
            .expect("a compute pipeline");
        let desc = |usage, memory| BufferDesc {
            label: "groups",
            size: 4,
            usage,
            memory,
            sharing: Sharing::Exclusive,
        };
        let usage = BufferUsage::DEVICE_ADDRESS.union(BufferUsage::COPY_SOURCE);
        let out = device.create_buffer(&desc(usage, MemoryClass::Device)).expect("a buffer");
        let readback = device
            .create_buffer(&desc(BufferUsage::COPY_DESTINATION, MemoryClass::Readback))
            .expect("a buffer");
        let buffer_to = |buffer, from, to| BufferTransition { buffer, from: on(from), to: on(to) };
        let mut encoder = device.create_encoder(QueueRole::Graphics, "groups").expect("an encoder");
        encoder.transition_buffers(&[
            buffer_to(out, BufferState::Undefined, BufferState::ShaderWrite),
            buffer_to(readback, BufferState::Undefined, BufferState::CopyDestination),
        ]);
        let declared = [BufferReach { buffer: out, state: BufferState::ShaderWrite }];
        encoder.begin_compute_pass(&ComputePass {
            label: "groups",
            reach: PassReach { slots: &[], buffers: &declared },
        });
        encoder.bind_compute_pipeline(pipeline);
        encoder.push_address(0, out, 0);
        encoder.push_bytes(8, &(limit[dimension] - 1).to_le_bytes());
        encoder.dispatch(groups);
        encoder.end_pass();
        encoder.transition_buffers(&[buffer_to(
            out,
            BufferState::ShaderWrite,
            BufferState::CopySource,
        )]);
        encoder.copy_buffer(
            out,
            readback,
            &[BufferCopy { source_offset: 0, destination_offset: 0, size: 4 }],
        );
        encoder.transition_buffers(&[buffer_to(
            readback,
            BufferState::CopyDestination,
            BufferState::HostRead,
        )]);
        run(&device, encoder);
        let mut read = Vec::new();
        device
            .read_buffer(readback, 0, 4, &mut |got| read.extend_from_slice(got))
            .expect("the read");
        assert_eq!(
            read,
            0xC0FFEE_u32.to_le_bytes(),
            "groups {groups:?} of workgroup {workgroup:?}"
        );
    }
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// A compute pipeline of the suite's cooked MSL `name`.
fn kernel(device: &MetalDevice, name: &str) -> ComputePipelineHandle {
    let shader = suite_shader(name, Cooked::Msl).expect("the suite's cooked shaders");
    let stage = StageDesc { shader: &shader, constants: &[] };
    device
        .create_compute_pipeline(&ComputePipelineDesc { label: "device", stage })
        .expect("a compute pipeline")
}

/// Runs the canary's dispatch and gives where its buffers lay. Neither buffer holds the
/// whole read, wherever the device placed them.
fn read_past_a_buffer(device: &MetalDevice) -> String {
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
    let from: BufferHandle = device.create_buffer(&desc(SIZE)).expect("a buffer");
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
    let holds = |at: u64, size: u64| at <= read && read + 4 <= at + size;
    assert!(
        !holds(from_at, SIZE) && !holds(to_at, to_size),
        "a buffer the test made holds the read: {placed}"
    );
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

/// Submits to the graphics queue one dispatch of the suite's `store`, `store` its pipeline,
/// which spins `rounds` before it writes a word of a buffer of its own, waiting for `waits`
/// and signalling `signals`. Gives back the submit's encoder, whose drop waits for the submit
/// to complete, so that the caller drops it once the submit can.
fn lagging_submit(
    device: &MetalDevice,
    store: ComputePipelineHandle,
    rounds: u32,
    waits: &[TimelinePoint],
    signals: &[TimelinePoint],
) -> Box<dyn Encoder> {
    lagging_on(device, QueueRole::Graphics, store, rounds, waits, signals)
}

/// As [`lagging_submit`], to the queue that serves `role`.
fn lagging_on(
    device: &MetalDevice,
    role: QueueRole,
    store: ComputePipelineHandle,
    rounds: u32,
    waits: &[TimelinePoint],
    signals: &[TimelinePoint],
) -> Box<dyn Encoder> {
    let desc = BufferDesc {
        label: "lagging",
        size: 4,
        usage: BufferUsage::DEVICE_ADDRESS,
        memory: MemoryClass::Device,
        sharing: Sharing::Exclusive,
    };
    let scratch = device.create_buffer(&desc).expect("a buffer");
    let mut encoder = device.create_encoder(role, "lagging").expect("an encoder");
    encoder.transition_buffers(&[BufferTransition {
        buffer: scratch,
        from: StateOn { state: BufferState::Undefined, queue: role },
        to: StateOn { state: BufferState::ShaderWrite, queue: role },
    }]);
    let declared = [BufferReach { buffer: scratch, state: BufferState::ShaderWrite }];
    encoder.begin_compute_pass(&ComputePass {
        label: "lagging",
        reach: PassReach { slots: &[], buffers: &declared },
    });
    encoder.bind_compute_pipeline(store);
    // `store.slang`'s block: one word of 7, after `rounds`.
    encoder.push_address(0, scratch, 0);
    encoder.push_bytes(8, &1u32.to_le_bytes());
    encoder.push_bytes(12, &rounds.to_le_bytes());
    encoder.push_bytes(16, &7u32.to_le_bytes());
    encoder.dispatch([1, 1, 1]);
    encoder.end_pass();
    let mut encoders = [encoder];
    device.submit(role, Submit { encoders: &mut encoders, waits, signals }).expect("the submit");
    let [encoder] = encoders;
    encoder
}

/// Waits for `point`, which the test expects reached.
fn reached(device: &MetalDevice, point: TimelinePoint) {
    assert!(device.wait_timeline(point, PATIENCE).expect("the wait"), "{point:?} not reached");
}

/// How long the lagging work of the GPU-time tests lasts, timed on the device under the
/// test's validators (`LagRate`).
const LASTING: Duration = Duration::from_millis(100);

/// The GPU time of work of a known length (decision 5.17 of the milestone 3 plan): a lone dispatch
/// timed on the device to last [`LASTING`] reads at least half of it, and a frame of two submits,
/// the second held by a point the host signals a gap after it sees the first's, reads at least the
/// gap and the second's own work, since the first starts before its point and the second's work
/// starts after the host's signal. The second's work is the lone dispatch's, read nine tenths of:
/// it runs after the GPU idled through the gap, which on the M1 lengthens a dispatch rather than
/// shortens it. Each reads no more than the host's time from before its first submit to the
/// reading's return, which waits for its command buffers to end.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn gpu_time_reads_work_of_a_known_length() {
    const GAP: Duration = Duration::from_millis(300);
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let store = kernel(&device, "store.cs_main");
    let lag = LagRate::store(&device, store, QueueRole::Graphics).lag(LASTING);
    eprintln!("lag: {lag}");
    let [timeline, host] = [0, 1].map(|_| device.create_timeline(0).expect("a timeline"));
    let point = |timeline, value| TimelinePoint { timeline, value };

    let begun = Instant::now();
    let lone = lagging_submit(&device, store, lag.rounds(), &[], &[point(timeline, 1)]);
    reached(&device, point(timeline, 1));
    let read = device.gpu_time(&[point(timeline, 1)]).expect("the reading");
    let bracket = begun.elapsed();
    let read = read.expect("a lone submit overlaps nothing");
    eprintln!("measured: a lagging dispatch of {LASTING:?} read {read:?}, the host's {bracket:?}");
    let least = LASTING / 2;
    assert!(read >= least && read <= bracket, "{read:?} outside [{least:?}, {bracket:?}]");
    let lone_read = read;

    let begun = Instant::now();
    let first = lagging_submit(&device, store, lag.rounds(), &[], &[point(timeline, 2)]);
    let held =
        lagging_submit(&device, store, lag.rounds(), &[point(host, 1)], &[point(timeline, 3)]);
    reached(&device, point(timeline, 2));
    std::thread::sleep(GAP);
    device.signal_timeline(point(host, 1)).expect("the host's signal");
    reached(&device, point(timeline, 3));
    let read = device.gpu_time(&[point(timeline, 2), point(timeline, 3)]).expect("the reading");
    let bracket = begun.elapsed();
    let read = read.expect("a frame of two submits overlaps nothing");
    eprintln!("measured: a frame of a {GAP:?} gap read {read:?}, the host's {bracket:?}");
    let least = GAP + lone_read * 9 / 10;
    assert!(read >= least && read <= bracket, "{read:?} outside [{least:?}, {bracket:?}]");
    drop((lone, first, held));
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// Two frames in flight on one queue, each of two lagging submits, the second frame's first
/// submit between the first frame's two: each frame's interval holds a submit of the
/// other's, which ends after the frame's first submit ends and before its last ends, since a
/// queue's submits end in their order; so each reading is `None`. A frame submitted once
/// both have ended reads a time.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn gpu_time_refuses_frames_in_flight() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let store = kernel(&device, "store.cs_main");
    let lag = LagRate::store(&device, store, QueueRole::Graphics).lag(LASTING / 2);
    let [first, second] = [0, 1].map(|_| device.create_timeline(0).expect("a timeline"));
    let point = |timeline, value| TimelinePoint { timeline, value };
    let in_flight: Vec<_> = [(first, 1), (second, 1), (first, 2), (second, 2)]
        .into_iter()
        .map(|(timeline, value)| {
            lagging_submit(&device, store, lag.rounds(), &[], &[point(timeline, value)])
        })
        .collect();
    reached(&device, point(second, 2));
    for timeline in [first, second] {
        let frame = [point(timeline, 1), point(timeline, 2)];
        assert_eq!(device.gpu_time(&frame).expect("the reading"), None, "frames in flight");
    }
    let later = lagging_submit(&device, store, lag.rounds(), &[], &[point(first, 3)]);
    reached(&device, point(first, 3));
    let alone = device.gpu_time(&[point(first, 3)]).expect("the reading");
    eprintln!("measured: a frame alone after them read {alone:?}");
    assert!(alone.is_some_and(|time| time > Duration::ZERO), "a frame alone reads a time");
    drop((in_flight, later));
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// What the reading refuses: a point no submit signals, a host's signal among them, and a
/// frame whose submit is pending; and the same frame read once it has ended.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn gpu_time_refuses_what_it_cannot_read() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let store = kernel(&device, "store.cs_main");
    let [timeline, host] = [0, 1].map(|_| device.create_timeline(0).expect("a timeline"));
    let point = |timeline, value| TimelinePoint { timeline, value };
    device.signal_timeline(point(host, 1)).expect("the host's signal");
    for unsignalled in [point(host, 1), point(timeline, 1)] {
        let refused = device.gpu_time(&[unsignalled]).map_err(|e| e.kind());
        assert_eq!(refused, Err(ErrorKind::NotFound), "{unsignalled:?}");
    }
    let held = lagging_submit(&device, store, 1, &[point(host, 2)], &[point(timeline, 1)]);
    let refused = device.gpu_time(&[point(timeline, 1)]).expect_err("a pending frame");
    assert_eq!(Rule::of(&refused), Some(Rule::Pending), "{refused}");
    device.signal_timeline(point(host, 2)).expect("the host's signal");
    reached(&device, point(timeline, 1));
    assert!(device.gpu_time(&[point(timeline, 1)]).expect("the reading").is_some());
    drop(held);
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// A frame of no points is refused; a frame of a submit with no encoder reads zero.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn gpu_time_of_no_points_is_refused_and_of_no_work_is_zero() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let refused = device.gpu_time(&[]).map_err(|error| error.kind());
    assert_eq!(refused, Err(ErrorKind::InvalidData));
    let timeline = device.create_timeline(0).expect("a timeline");
    let done = TimelinePoint { timeline, value: 1 };
    let none: &mut [Box<dyn Encoder>] = &mut [];
    device
        .submit(QueueRole::Graphics, Submit { encoders: none, waits: &[], signals: &[done] })
        .expect("the empty submit");
    reached(&device, done);
    assert_eq!(device.gpu_time(&[done]).expect("the reading"), Some(Duration::ZERO));
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// A graphics frame read while another submit is pending is refused, whichever queue that
/// submit is on: one held behind a point the host signals, or one lagging on the compute
/// queue, unheld. Once that submit has ended the frame reads a time.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn gpu_time_refuses_a_frame_beside_a_pending_submit_on_either_queue() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let store = kernel(&device, "store.cs_main");
    // Far longer than a submit's return and a reading take on a loaded host.
    let lag = LagRate::store(&device, store, QueueRole::Compute).lag(Duration::from_millis(500));
    let [frame, host, other] = [0, 1, 2].map(|_| device.create_timeline(0).expect("a timeline"));
    let point = |timeline, value| TimelinePoint { timeline, value };
    let f = lagging_submit(&device, store, 1000, &[], &[point(frame, 1)]);
    reached(&device, point(frame, 1));
    assert!(device.gpu_time(&[point(frame, 1)]).expect("the reading").is_some());
    let beside = [
        (1, QueueRole::Graphics, 1, Some(point(host, 1))),
        (2, QueueRole::Compute, 1, Some(point(host, 2))),
        (3, QueueRole::Compute, lag.rounds(), None),
    ];
    for (value, role, rounds, held) in beside {
        let waits: Vec<_> = held.into_iter().collect();
        let pending = lagging_on(&device, role, store, rounds, &waits, &[point(other, value)]);
        let read = device.gpu_time(&[point(frame, 1)]);
        assert!(
            read.as_ref().is_err_and(|error| Rule::of(error) == Some(Rule::Pending)),
            "beside a pending {role:?} submit of {rounds} rounds: {read:?}"
        );
        if let Some(held) = held {
            device.signal_timeline(held).expect("the host's signal");
        }
        reached(&device, point(other, value));
        let read = device.gpu_time(&[point(frame, 1)]).expect("the reading");
        assert!(read.is_some_and(|time| time > Duration::ZERO), "after it ended: {read:?}");
        drop(pending);
    }
    drop(f);
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// A graphics frame whose interval a compute submit's overlaps, the two started by one host
/// signal, reads `None`; named as one frame, the two read a time. The overlap is shown under
/// Metal API validation alone (`METAL_API_ALONE` in `cargo xtask gpu`): shader validation
/// (`MTL_SHADER_VALIDATION=1`) runs the queues' work one at a time, so there the frame reads
/// its own lag and the two together read both lags end to end.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn gpu_time_reads_none_for_a_frame_the_other_queue_overlapped() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let store = kernel(&device, "store.cs_main");
    let lag = LagRate::store(&device, store, QueueRole::Graphics).lag(Duration::from_millis(50));
    let [frame, other, host] = [0, 1, 2].map(|_| device.create_timeline(0).expect("a timeline"));
    let point = |timeline, value| TimelinePoint { timeline, value };
    let waits = [point(host, 1)];
    let c =
        lagging_on(&device, QueueRole::Compute, store, lag.rounds(), &waits, &[point(other, 1)]);
    let f = lagging_submit(&device, store, lag.rounds(), &waits, &[point(frame, 1)]);
    device.signal_timeline(point(host, 1)).expect("the host's signal");
    reached(&device, point(frame, 1));
    reached(&device, point(other, 1));
    let alone = device.gpu_time(&[point(frame, 1)]).expect("the reading");
    let both = device.gpu_time(&[point(frame, 1), point(other, 1)]).expect("the reading");
    eprintln!("measured: two submits of 50 ms on two queues read {alone:?} alone, {both:?} as one");
    let serialised = std::env::var("MTL_SHADER_VALIDATION").is_ok_and(|on| on == "1");
    if serialised {
        let (alone, both) = (alone.expect("a frame run alone"), both.expect("the two as one"));
        assert!(
            both >= alone + Duration::from_millis(40),
            "run one at a time: {alone:?}, {both:?}"
        );
    } else {
        assert_eq!(alone, None, "a frame the other queue's submit overlapped");
        assert!(both.is_some_and(|time| time >= Duration::from_millis(25)), "as one: {both:?}");
    }
    drop((c, f));
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// The window of submits a queue keeps timed: a graphics frame, then 257 short submits one
/// after another on either queue. On its own queue the frame is let go after 256 of them and
/// its point is no longer found; on the other queue it reads a time until the first of them
/// is let go, ending after the frame began, when the frame is refused rather than read as
/// overlapped. Either way the first of the 257 is no longer found.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn gpu_time_forgets_what_its_window_let_go_on_either_queue() {
    const WINDOW: u64 = 256;
    for role in [QueueRole::Graphics, QueueRole::Compute] {
        let sink = Arc::new(Counting::default());
        let device = device(&sink);
        let store = kernel(&device, "store.cs_main");
        let [frame, later] = [0, 1].map(|_| device.create_timeline(0).expect("a timeline"));
        let point = |timeline, value| TimelinePoint { timeline, value };
        let f = lagging_submit(&device, store, 1000, &[], &[point(frame, 1)]);
        reached(&device, point(frame, 1));
        drop(f);
        let let_go = if role == QueueRole::Graphics { WINDOW } else { WINDOW + 1 };
        for value in 1..=WINDOW + 1 {
            let short = lagging_on(&device, role, store, 1, &[], &[point(later, value)]);
            reached(&device, point(later, value));
            drop(short);
            let read = device.gpu_time(&[point(frame, 1)]);
            if value < let_go {
                let read = read.expect("the reading");
                assert!(read.is_some(), "{role:?}, after {value}: {read:?}");
            } else {
                let refused = read.map_err(|error| error.kind());
                assert_eq!(refused, Err(ErrorKind::NotFound), "{role:?}, after {value}");
            }
        }
        let oldest = device.gpu_time(&[point(later, 1)]).map_err(|error| error.kind());
        assert_eq!(oldest, Err(ErrorKind::NotFound), "{role:?}: the first of the 257");
        let newest = device.gpu_time(&[point(later, WINDOW + 1)]).expect("the reading");
        assert!(newest.is_some(), "{role:?}: the last of the 257");
        drop(device);
        assert_eq!(sink.count(), 0, "{:?}", sink.texts());
    }
}

/// A fragment stage that spins `lag` rounds a pixel before it writes the push block's colour.
const LAGGING: &str = "#include <metal_stdlib>\nusing namespace metal;\n\
    struct Push { float4 colour; uint lag; };\n\
    fragment float4 main0(float4 at [[position]], constant Push& push [[buffer(0)]]) {\n\
    uint x = uint(at.x) ^ (uint(at.y) << 16);\n\
    for (uint i = 0; i < push.lag; i++) { x = x * 1664525u + 1013904223u; }\n\
    if (x == 0x9E3779B9u && push.lag == 0xFFFFFFFFu) { return float4(0.0); }\n\
    return push.colour;\n}\n";

/// A `Readback` buffer of `size` bytes.
fn readback(device: &MetalDevice, size: u64) -> BufferHandle {
    let desc = BufferDesc {
        label: "readback",
        size,
        usage: BufferUsage::COPY_DESTINATION,
        memory: MemoryClass::Readback,
        sharing: Sharing::Exclusive,
    };
    device.create_buffer(&desc).expect("a buffer")
}

/// Records the copy of `image`, of `extent`, in `from`, into `readback`, and leaves the
/// buffer in `HostRead`.
fn copy_out(
    encoder: &mut dyn Encoder,
    image: ImageHandle,
    from: ImageState,
    readback: BufferHandle,
    extent: Extent,
) {
    encoder.transition_images(&[ImageTransition {
        image,
        range: ImageRange::FIRST,
        from: on(from),
        to: on(ImageState::CopySource),
    }]);
    encoder.transition_buffers(&[BufferTransition {
        buffer: readback,
        from: on(BufferState::Undefined),
        to: on(BufferState::CopyDestination),
    }]);
    let rect = Rect { x: 0, y: 0, extent };
    encoder.copy_image_to_buffer(
        image,
        readback,
        &[BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect }],
    );
    encoder.transition_buffers(&[BufferTransition {
        buffer: readback,
        from: on(BufferState::CopyDestination),
        to: on(BufferState::HostRead),
    }]);
}

/// How many texels of `readback`'s `size` bytes of `Rgba8Unorm` are not `texel`.
fn texels_not(device: &MetalDevice, readback: BufferHandle, size: u64, texel: [u8; 4]) -> usize {
    let mut wrong = 0;
    let mut count = |got: &[u8]| wrong = got.chunks(4).filter(|at| *at != texel).count();
    device.read_buffer(readback, 0, size, &mut count).expect("the read");
    wrong
}

/// Two images placed at offset 0 of one block, each in turn aliased, cleared and drawn by
/// [`LAGGING`], then copied out, in one submit: each copy holds its own colour at every
/// texel. Placed images are untracked, so the blocks' fences alone order the second image's
/// clear after the first image's lagging draw and its copy, which the clear would otherwise
/// overwrite. Four rounds with the two in one encoder, and four with each in an encoder (a
/// command buffer) of its own. Shader validation serialises the GPU's work, which hides a
/// dropped wait of a render encoder for its fence, so `cargo xtask gpu` runs the test again
/// under API validation alone (`METAL_API_ALONE`).
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn aliases_of_one_block_follow_a_lagging_writer() {
    // About half a second of drawing for both images on the M1 under either pass: long
    // enough that the second clear lands in the first draw where no fence holds it.
    const LAG: u32 = 50_000;
    const SIDE: u32 = 1024;
    const COLOURS: [[u8; 4]; 2] = [[255, 0, 0, 255], [0, 0, 255, 255]];
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let extent = Extent { width: SIDE, height: SIDE };
    let desc = |memory| ImageDesc {
        label: "alias",
        format: Format::Rgba8Unorm,
        extent,
        mips: 1,
        layers: 1,
        usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
        memory,
        sharing: Sharing::Exclusive,
    };
    let placement = device.image_placement(&desc(ImageMemory::Own)).expect("the placement");
    let block = device
        .create_memory_block(&MemoryBlockDesc { label: "alias", size: placement.size })
        .expect("a block");
    let images = [0, 1].map(|_| {
        device.create_image(&desc(ImageMemory::Placed { block, offset: 0 })).expect("an image")
    });
    let vertex = msl(ShaderStage::Vertex, PAST, 0);
    let fragment = CookedShader { push_bytes: 20, ..msl(ShaderStage::Fragment, LAGGING, 1) };
    let pipeline = device
        .create_graphics_pipeline(&GraphicsPipelineDesc {
            label: "alias",
            vertex: StageDesc { shader: &vertex, constants: &[] },
            fragment: Some(StageDesc { shader: &fragment, constants: &[] }),
            colour: &[ColourTargetDesc { format: Format::Rgba8Unorm, write_mask: WriteMask::ALL }],
            depth: None,
            cull: Cull::None,
        })
        .expect("a pipeline");
    let size = u64::from(SIDE * SIDE * 4);
    let encoder = || device.create_encoder(QueueRole::Graphics, "alias").expect("an encoder");
    let mut wrong = Vec::new();
    for split in [false, true] {
        for _ in 0..4 {
            let outs = [0, 1].map(|_| readback(&device, size));
            let mut encoders = vec![encoder()];
            for (at, image) in images.into_iter().enumerate() {
                if split && at == 1 {
                    encoders.push(encoder());
                }
                let encoder = encoders.last_mut().expect("an encoder");
                encoder.alias(image);
                encoder.transition_images(&[ImageTransition {
                    image,
                    range: ImageRange::FIRST,
                    from: on(ImageState::Undefined),
                    to: on(ImageState::ColourAttachment),
                }]);
                encoder.begin_render_pass(&RenderPass {
                    label: "alias",
                    colour: &[ColourAttachment {
                        target: Target { image, mip: 0, layer: 0 },
                        load: Load::Clear([0.0; 4]),
                        store: Store::Store,
                        local_read: false,
                    }],
                    depth: None,
                    reach: PassReach::NOTHING,
                });
                encoder.bind_graphics_pipeline(pipeline);
                let mut push: Vec<u8> = COLOURS[at]
                    .iter()
                    .flat_map(|&channel| (f32::from(channel) / 255.0).to_le_bytes())
                    .collect();
                push.extend_from_slice(&LAG.to_le_bytes());
                encoder.push_bytes(0, &push);
                encoder.draw(0..3, 0..1);
                encoder.end_pass();
                copy_out(&mut **encoder, image, ImageState::ColourAttachment, outs[at], extent);
            }
            let timeline = device.create_timeline(0).expect("a timeline");
            let done = TimelinePoint { timeline, value: 1 };
            let begun = Instant::now();
            device
                .submit(
                    QueueRole::Graphics,
                    Submit { encoders: &mut encoders, waits: &[], signals: &[done] },
                )
                .expect("the submit");
            reached(&device, done);
            let round = [0, 1].map(|at| texels_not(&device, outs[at], size, COLOURS[at]));
            eprintln!(
                "measured: aliases {}, texels not their own colour {round:?}, in {:?}",
                if split { "in two encoders" } else { "in one encoder" },
                begun.elapsed()
            );
            wrong.push(round);
            drop(encoders);
            for out in outs {
                device.destroy_buffer(out).expect("the buffer destroyed");
            }
        }
    }
    assert!(wrong.iter().flatten().all(|&n| n == 0), "texels not their own colour: {wrong:?}");
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// A write of a heap slot while a frame that samples it is pending, held behind a point the
/// host signals: the write is refused, and the frame, once released, samples the image it
/// was recorded with at every pixel. The slot's argument is in memory the host writes and
/// the GPU reads when the frame runs, so without the refusal the frame would sample the
/// other image, which the readback shows. A test of the outcome, beside the suite's case
/// `heap_write_under_a_pending_reader_is_refused`, which holds the refusal alone.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn a_pending_frame_samples_its_slot_as_recorded() {
    const SLOT: HeapSlot = HeapSlot(5);
    const COLOURS: [[u8; 4]; 2] = [[200, 0, 0, 255], [0, 0, 200, 255]];
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let extent = Extent { width: SIDE, height: SIDE };
    let size = u64::from(SIDE * SIDE * 4);
    let image_desc = |usage| ImageDesc {
        label: "slot",
        format: Format::Rgba8Unorm,
        extent,
        mips: 1,
        layers: 1,
        usage,
        memory: ImageMemory::Own,
        sharing: Sharing::Exclusive,
    };
    let images = COLOURS.map(|colour| {
        let usage = ImageUsage::SAMPLED.union(ImageUsage::COPY_DESTINATION);
        let image = device.create_image(&image_desc(usage)).expect("an image");
        let source = device
            .create_buffer(&BufferDesc {
                label: "slot",
                size,
                usage: BufferUsage::COPY_SOURCE,
                memory: MemoryClass::Upload,
                sharing: Sharing::Exclusive,
            })
            .expect("a buffer");
        let texels = colour.repeat((SIDE * SIDE) as usize);
        device
            .write_buffer(source, 0, size, &mut |bytes| bytes.copy_from_slice(&texels))
            .expect("the write");
        let mut encoder = device.create_encoder(QueueRole::Graphics, "slot").expect("an encoder");
        encoder.transition_buffers(&[BufferTransition {
            buffer: source,
            from: on(BufferState::Undefined),
            to: on(BufferState::CopySource),
        }]);
        let image_to = |from, to| ImageTransition {
            image,
            range: ImageRange::FIRST,
            from: on(from),
            to: on(to),
        };
        encoder.transition_images(&[image_to(ImageState::Undefined, ImageState::CopyDestination)]);
        let rect = Rect { x: 0, y: 0, extent };
        encoder.copy_buffer_to_image(
            source,
            image,
            &[BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect }],
        );
        encoder
            .transition_images(&[image_to(ImageState::CopyDestination, ImageState::SampledRead)]);
        run(&device, encoder);
        image
    });
    let sampler = device.create_sampler(&SamplerDesc {
        magnify: Filter::Nearest,
        minify: Filter::Nearest,
        mip: Filter::Nearest,
        address_u: AddressMode::ClampToEdge,
        address_v: AddressMode::ClampToEdge,
    });
    let sampler = sampler.expect("a sampler");
    let shader = |name| suite_shader(name, Cooked::Msl).expect("the suite's cooked shaders");
    let (vertex, fragment) = (shader("sample.vs_main"), shader("sample.fs_main"));
    let pipeline = device
        .create_graphics_pipeline(&GraphicsPipelineDesc {
            label: "slot",
            vertex: StageDesc { shader: &vertex, constants: &[] },
            fragment: Some(StageDesc { shader: &fragment, constants: &[] }),
            colour: &[ColourTargetDesc { format: Format::Rgba8Unorm, write_mask: WriteMask::ALL }],
            depth: None,
            cull: Cull::None,
        })
        .expect("a pipeline");
    device.write_heap_slot(SLOT, images[0]).expect("the slot's write");
    let usage = ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE);
    let target = device.create_image(&image_desc(usage)).expect("an image");
    let out = readback(&device, size);
    let mut encoder = device.create_encoder(QueueRole::Graphics, "slot").expect("an encoder");
    encoder.transition_images(&[ImageTransition {
        image: target,
        range: ImageRange::FIRST,
        from: on(ImageState::Undefined),
        to: on(ImageState::ColourAttachment),
    }]);
    encoder.begin_render_pass(&RenderPass {
        label: "slot",
        colour: &[ColourAttachment {
            target: Target { image: target, mip: 0, layer: 0 },
            load: Load::Clear([0.0; 4]),
            store: Store::Store,
            local_read: false,
        }],
        depth: None,
        reach: PassReach { slots: &[SLOT], buffers: &[] },
    });
    encoder.bind_graphics_pipeline(pipeline);
    // `sample.slang`'s block: the slot, the samplers of either half, and the side.
    encoder.push_slot(0, SLOT);
    encoder.push_bytes(4, &sampler.0.to_le_bytes());
    encoder.push_bytes(8, &sampler.0.to_le_bytes());
    encoder.push_bytes(12, &SIDE.to_le_bytes());
    encoder.draw(0..3, 0..1);
    encoder.end_pass();
    copy_out(&mut *encoder, target, ImageState::ColourAttachment, out, extent);
    let [host, timeline] = [0, 1].map(|_| device.create_timeline(0).expect("a timeline"));
    let release = TimelinePoint { timeline: host, value: 1 };
    let done = TimelinePoint { timeline, value: 1 };
    // Kept to the end: an encoder's drop waits for its submit.
    let mut held = [encoder];
    device
        .submit(
            QueueRole::Graphics,
            Submit { encoders: &mut held, waits: &[release], signals: &[done] },
        )
        .expect("the submit");
    let written = device.write_heap_slot(SLOT, images[1]);
    device.signal_timeline(release).expect("the host's signal");
    reached(&device, done);
    let wrong = texels_not(&device, out, size, COLOURS[0]);
    eprintln!("measured: the write under the pending frame {written:?}, {wrong} texels not its");
    assert_eq!(wrong, 0, "texels not the image the frame was recorded with; the write {written:?}");
    let refused = written.expect_err("a write of a slot a pending frame samples");
    assert_eq!(Rule::of(&refused), Some(Rule::HeapWrite), "{refused}");
    drop(held);
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// Verification row 184 with this crate's own encoders: a point a submit signals is reached
/// only once the lagging work before it has run. Each round a lagging dispatch writes the
/// round's value through an address into a `Readback` buffer, then the point is signalled by
/// a submit of no encoders after it, by the same submit after a render encoder's clear and a
/// blit encoder's copy, or by the same submit after a second dispatch; the host waits for the
/// point and reads the value. On the M1 Metal's own order of a queue's command buffers keeps
/// these layouts' points behind the write: none read early with the submit's chain of events
/// removed, in any validator mode, and every one did where the point was signalled by the
/// host at the commit (lane metal-suite's review). So the test holds the order a point
/// promises, and not the chain, which is kept as a guard for a GPU that runs a queue's command
/// buffers at once (the README, "Queues by role").
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn a_point_is_reached_only_after_the_lagging_work_before_it() {
    const ROUNDS: u32 = 30;
    const LAYOUTS: [&str; 3] = ["a later submit", "a clear and a copy", "a second dispatch"];
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let store = kernel(&device, "store.cs_main");
    let lag = LagRate::store(&device, store, QueueRole::Graphics).lag(Duration::from_millis(10));
    let buffer = |label, usage, memory| {
        let desc = BufferDesc { label, size: 4, usage, memory, sharing: Sharing::Exclusive };
        device.create_buffer(&desc).expect("a buffer")
    };
    let written = buffer(
        "written",
        BufferUsage::DEVICE_ADDRESS.union(BufferUsage::COPY_DESTINATION),
        MemoryClass::Readback,
    );
    let scratch = buffer("scratch", BufferUsage::DEVICE_ADDRESS, MemoryClass::Device);
    let copied = readback(&device, 4 * 4 * 4);
    let extent = Extent { width: 4, height: 4 };
    let image = device
        .create_image(&ImageDesc {
            label: "cleared",
            format: Format::Rgba8Unorm,
            extent,
            mips: 1,
            layers: 1,
            usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
            memory: ImageMemory::Own,
            sharing: Sharing::Exclusive,
        })
        .expect("an image");
    let timeline = device.create_timeline(0).expect("a timeline");
    // One dispatch of `store` writing `value` into `target` after `rounds`.
    let dispatch = |encoder: &mut dyn Encoder, target, from, rounds: u32, value: u32| {
        encoder.transition_buffers(&[BufferTransition {
            buffer: target,
            from: on(from),
            to: on(BufferState::ShaderWrite),
        }]);
        let declared = [BufferReach { buffer: target, state: BufferState::ShaderWrite }];
        encoder.begin_compute_pass(&ComputePass {
            label: "order",
            reach: PassReach { slots: &[], buffers: &declared },
        });
        encoder.bind_compute_pipeline(store);
        encoder.push_address(0, target, 0);
        encoder.push_bytes(8, &1u32.to_le_bytes());
        encoder.push_bytes(12, &rounds.to_le_bytes());
        encoder.push_bytes(16, &value.to_le_bytes());
        encoder.dispatch([1, 1, 1]);
        encoder.end_pass();
    };
    let mut early = [0; LAYOUTS.len()];
    let mut value = 0;
    for _ in 0..ROUNDS {
        for (layout, wrong) in early.iter_mut().enumerate() {
            value += 1;
            let done = TimelinePoint { timeline, value: u64::from(value) };
            let from = if value == 1 { BufferState::Undefined } else { BufferState::HostRead };
            let mut writer = device.create_encoder(QueueRole::Graphics, "writer").expect("one");
            dispatch(&mut *writer, written, from, lag.rounds(), value);
            writer.transition_buffers(&[BufferTransition {
                buffer: written,
                from: on(BufferState::ShaderWrite),
                to: on(BufferState::HostRead),
            }]);
            let mut later = device.create_encoder(QueueRole::Graphics, "later").expect("one");
            match layout {
                0 => {}
                1 => {
                    later.transition_images(&[ImageTransition {
                        image,
                        range: ImageRange::FIRST,
                        from: on(ImageState::Undefined),
                        to: on(ImageState::ColourAttachment),
                    }]);
                    later.begin_render_pass(&RenderPass {
                        label: "clear",
                        colour: &[ColourAttachment {
                            target: Target { image, mip: 0, layer: 0 },
                            load: Load::Clear([0.0, 1.0, 0.0, 1.0]),
                            store: Store::Store,
                            local_read: false,
                        }],
                        depth: None,
                        reach: PassReach::NOTHING,
                    });
                    later.end_pass();
                    copy_out(&mut *later, image, ImageState::ColourAttachment, copied, extent);
                }
                _ => dispatch(&mut *later, scratch, BufferState::Undefined, 0, value),
            }
            let mut encoders = if layout == 0 { vec![writer] } else { vec![writer, later] };
            let signals: &[TimelinePoint] = if layout == 0 { &[] } else { &[done] };
            device
                .submit(
                    QueueRole::Graphics,
                    Submit { encoders: &mut encoders, waits: &[], signals },
                )
                .expect("the submit");
            if layout == 0 {
                let none: &mut [Box<dyn Encoder>] = &mut [];
                device
                    .submit(
                        QueueRole::Graphics,
                        Submit { encoders: none, waits: &[], signals: &[done] },
                    )
                    .expect("the empty submit");
            }
            reached(&device, done);
            let mut got = 0;
            device
                .read_buffer(written, 0, 4, &mut |bytes| {
                    got = u32::from_le_bytes(bytes.try_into().expect("a word"));
                })
                .expect("the read");
            *wrong += usize::from(got != value);
            drop(encoders);
        }
    }
    eprintln!("measured: points reached before the lagging write, by layout: {early:?}");
    let all: Vec<_> = LAYOUTS.iter().zip(early).collect();
    assert!(early.iter().all(|&n| n == 0), "points reached before the write: {all:?}");
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// The bound, in either direction, a loss by the watchdog is held to: it fails a command
/// buffer stalled past "about five seconds" ("Loss").
const WATCHDOG: [Duration; 2] = [Duration::from_secs(4), Duration::from_secs(10)];

/// A graphics submit of no encoders that waits for `gate` and signals `done`.
fn gated(device: &MetalDevice, gate: TimelinePoint, done: TimelinePoint) {
    let none: &mut [Box<dyn Encoder>] = &mut [];
    device
        .submit(QueueRole::Graphics, Submit { encoders: none, waits: &[gate], signals: &[done] })
        .expect("the gated submit");
}

/// The GPU's watchdog, re-checked on the device the run has (verification row 201): a
/// submit gated 2 s by a host signal completes, and the device is not lost; one gated by
/// nothing is lost, its time from the submit to the loss printed and within [`WATCHDOG`].
/// The loss's command buffer is the device's only one unended, and the watchdog ends it, so
/// the lost device's drop leaks nothing.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn the_watchdog_lets_a_submit_held_2_s_complete_and_loses_one_held_for_ever() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let point = || {
        let timeline = device.create_timeline(0).expect("a timeline");
        TimelinePoint { timeline, value: 1 }
    };
    let (gate, done) = (point(), point());
    gated(&device, gate, done);
    std::thread::sleep(Duration::from_secs(2));
    device.signal_timeline(gate).expect("the host's signal");
    assert!(device.wait_timeline(done, PATIENCE).expect("the wait"), "the held submit");
    assert!(!device.is_lost(), "a submit held 2 s survives the watchdog");

    let (gate, done) = (point(), point());
    let start = Instant::now();
    gated(&device, gate, done);
    let waited = device.wait_timeline(done, PATIENCE);
    let lost = start.elapsed();
    assert!(device.is_lost(), "the watchdog loses the device: the wait returned {waited:?}");
    assert_eq!(waited.map_err(|e| e.kind()), Err(ErrorKind::DeviceLost));
    let adapter = &device.info().adapter;
    eprintln!("measured: the watchdog's loss {lost:?} after the submit, on {adapter}");
    assert!((WATCHDOG[0]..=WATCHDOG[1]).contains(&lost), "{lost:?} outside {WATCHDOG:?}");
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}
