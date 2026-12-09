//! What the Metal device holds beyond the suite's cases: its creation on the Mac's device and
//! the requests it refuses, the pipelines of the suite's cooked MSL and Metal libraries, the
//! viewport bounds it reports drawn at in x and in y, a dispatch at its group limit in each
//! dimension, and the canaries of Metal API validation and shader validation. `cargo xtask
//! gpu` runs each in a process of its own under both validators together, and checks that
//! each canary said its report and nothing else did.

use std::sync::Arc;
use std::time::Duration;

use lactose_core::ErrorKind;
use lactose_rhi_api::{
    BufferCopy, BufferDesc, BufferHandle, BufferImageCopy, BufferReach, BufferState,
    BufferTransition, BufferUsage, ColourAttachment, ColourTargetDesc, ComputePass,
    ComputePipelineDesc, ComputePipelineHandle, CookedShader, Cull, Device, DeviceRequest, Encoder,
    Extent, Format, GraphicsPipelineDesc, ImageDesc, ImageMemory, ImageRange, ImageState,
    ImageTransition, ImageUsage, Load, MemoryClass, PassReach, QueueRole, Rect, RenderPass,
    ShaderStage, ShaderTarget, Sharing, StageDesc, StateOn, Store, Submit, Target, TimelinePoint,
    Viewport, WORKGROUP_SIZE_MAX, WriteMask,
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
