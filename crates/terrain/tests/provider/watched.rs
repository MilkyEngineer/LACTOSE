//! A null device that these tests watch: what is made and destroyed, a create or a write
//! that fails on request, each host write and flush, and each submitted command they read.
//! Null does not check a host write against a pending submit's read (review G2), so the
//! device records each range of the staging buffer a submitted copy reads, with the points
//! its submit signals, and notes every host write that overlaps one whose submit is not
//! complete. As `lactose-render-graph`'s tests' `Logged` and the renderer's
//! `tests/common/logged.rs` wrap null, each submitted encoder is one of the device's own.

use std::any::Any;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lactose_core::{Error, ErrorKind, Result};
use lactose_rhi_api::{
    BufferCopy, BufferDesc, BufferHandle, BufferImageCopy, BufferTransition, BufferUsage,
    Capabilities, ComputePass, ComputePipelineDesc, ComputePipelineHandle, Device, DeviceInfo,
    DeviceRequest, Encoder, GraphicsPipelineDesc, GraphicsPipelineHandle, HEAP_SLOTS_DEFAULT,
    HeapSlot, ImageDesc, ImageHandle, ImageTransition, MemoryBlockDesc, MemoryBlockHandle,
    MemoryClass, Message, MessageSink, PipelineStats, Placement, QueueLayout, QueueRole, Rect,
    RenderPass, SAMPLERS_DEFAULT, SamplerDesc, SamplerIndex, Submit, Swapchain, SwapchainDesc,
    TimelineHandle, TimelinePoint, Viewport,
};
use lactose_rhi_null::NullDevice;

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Silent;

impl MessageSink for Silent {
    fn message(&self, _: &Message<'_>) {}
}

/// A command of a submitted encoder that these tests read.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Command {
    /// A buffer's transition, of every buffer.
    Transition(BufferTransition),
    Copy {
        source: BufferHandle,
        destination: BufferHandle,
        regions: Vec<BufferCopy>,
    },
    /// A render pass's beginning, by its label.
    RenderPass(String),
    ComputePass,
    Bind(GraphicsPipelineHandle),
    PushAddress(u32, BufferHandle),
    PushBytes(u32, Vec<u8>),
    Draw(Range<u32>, Range<u32>),
    Dispatch,
}

/// One submit: its queue and its encoders' commands, in order.
#[derive(Clone, Debug)]
pub(super) struct Submitted {
    pub queue: QueueRole,
    pub commands: Vec<Command>,
}

/// A range of the staging buffer a submitted copy reads, and the points its submit
/// signals: the read is complete once they are reached.
#[derive(Clone, Debug)]
struct Read {
    range: Range<u64>,
    signals: Vec<TimelinePoint>,
}

/// What [`Watched`] saw.
#[derive(Default)]
pub(super) struct Seen {
    /// The creates of any kind so far.
    pub creates: u64,
    /// The create, counted from one, that fails.
    pub fail_at: Option<u64>,
    /// Whether every `write_buffer` fails.
    pub fail_writes: bool,
    /// The objects made and not destroyed.
    pub live: i64,
    /// Each buffer made: its label, size, usage and class.
    pub buffers: Vec<(String, BufferHandle, u64, BufferUsage, MemoryClass)>,
    /// The graphics pipelines made, by label.
    pub pipelines: Vec<(String, GraphicsPipelineHandle)>,
    /// Each host write and flush, in order: whether it was a flush, the buffer and range.
    pub host: Vec<(bool, BufferHandle, u64, u64)>,
    /// The bytes of each host write, in order.
    pub bytes: Vec<Vec<u8>>,
    /// Each submit the device took, in order, until a test takes them.
    pub submits: Vec<Submitted>,
    /// Each host write of the staging buffer over a range a submit not complete reads.
    pub overlaps: Vec<String>,
    reads: Vec<Read>,
}

impl Seen {
    /// The buffer made under `label`, the last of that label.
    pub fn buffer(&self, label: &str) -> BufferHandle {
        let made = self.buffers.iter().rev().find(|(made, ..)| made == label);
        made.unwrap_or_else(|| panic!("a buffer labelled `{label}`")).1
    }

    /// The graphics pipeline made under `label`, the last of that label.
    pub fn pipeline(&self, label: &str) -> GraphicsPipelineHandle {
        let made = self.pipelines.iter().rev().find(|(made, _)| made == label);
        made.unwrap_or_else(|| panic!("a pipeline labelled `{label}`")).1
    }
}

/// A null device that counts what is made and destroyed, can fail a create or every write,
/// records each buffer made, each host write and flush and each submit, and checks each
/// host write of the staging buffer against the copies of submits not complete.
pub(super) struct Watched {
    inner: NullDevice,
    seen: Mutex<Seen>,
}

impl Watched {
    /// A device of six colour attachments, `coherent_host_memory` as given and one queue.
    pub fn new(coherent: bool) -> Arc<Self> {
        Self::with(coherent, QueueLayout::ONE)
    }

    /// A device of six colour attachments, `coherent_host_memory` as given and `queues`,
    /// with the default heap, which a renderer with a G-buffer takes.
    pub fn with(coherent: bool, queues: QueueLayout) -> Arc<Self> {
        let capabilities = Capabilities {
            colour_attachments: 6,
            coherent_host_memory: coherent,
            queues,
            ..Capabilities::LEAST
        };
        let request = DeviceRequest {
            adapter: None,
            surface: None,
            heap_slots: HEAP_SLOTS_DEFAULT,
            samplers: SAMPLERS_DEFAULT,
            pipeline_cache: Vec::new(),
            messages: Arc::new(Silent),
        };
        let inner = NullDevice::new(request, capabilities).expect("a null device");
        Arc::new(Self { inner, seen: Mutex::default() })
    }

    pub fn seen(&self) -> MutexGuard<'_, Seen> {
        lock(&self.seen)
    }

    /// The submits since the last call.
    pub fn take_submits(&self) -> Vec<Submitted> {
        core::mem::take(&mut self.seen().submits)
    }

    fn create<T>(&self, create: impl FnOnce() -> Result<T>) -> Result<T> {
        {
            let mut seen = self.seen();
            seen.creates += 1;
            if seen.fail_at == Some(seen.creates) {
                return Err(Error::new(ErrorKind::ResourceExhausted, "the test's failed create"));
            }
        }
        let made = create()?;
        self.seen().live += 1;
        Ok(made)
    }

    fn destroy(&self, result: Result<()>) -> Result<()> {
        if result.is_ok() {
            self.seen().live -= 1;
        }
        result
    }

    /// Notes a write of `range` of the staging buffer over a read whose submit is not
    /// complete, and forgets the reads that are.
    fn check_write(&self, buffer: BufferHandle, range: Range<u64>) {
        let (staging, reads) = {
            let seen = self.seen();
            let staging = seen.buffers.iter().rev().find(|(label, ..)| label == "terrain staging");
            (staging.map(|made| made.1), seen.reads.clone())
        };
        if staging != Some(buffer) {
            return;
        }
        // Each point read through the device itself, outside the lock.
        let reached = |read: &Read| {
            read.signals.iter().all(|point| {
                self.inner.timeline_value(point.timeline).is_ok_and(|value| value >= point.value)
            })
        };
        let complete: Vec<bool> = reads.iter().map(reached).collect();
        let mut seen = self.seen();
        for (read, &complete) in reads.iter().zip(&complete) {
            if !complete && read.range.start < range.end && range.start < read.range.end {
                let line = format!(
                    "a write of {range:?} over {:?}, read by a submit signalling {:?}",
                    read.range, read.signals
                );
                seen.overlaps.push(line);
            }
        }
        let mut complete = complete.into_iter();
        seen.reads.retain(|_| !complete.next().unwrap_or(false));
    }
}

/// An encoder of [`Watched`]: null's, and the commands these tests read.
struct WatchedEncoder {
    inner: Option<Box<dyn Encoder>>,
    queue: QueueRole,
    commands: Vec<Command>,
}

impl WatchedEncoder {
    fn inner(&mut self) -> &mut dyn Encoder {
        &mut **self.inner.as_mut().expect("the encoder is held between submits")
    }
}

impl Encoder for WatchedEncoder {
    fn queue(&self) -> QueueRole {
        self.queue
    }

    fn reset(&mut self) -> Result<()> {
        self.inner().reset()?;
        self.commands.clear();
        Ok(())
    }

    fn transition_images(&mut self, transitions: &[ImageTransition]) {
        self.inner().transition_images(transitions);
    }

    fn transition_buffers(&mut self, transitions: &[BufferTransition]) {
        self.commands.extend(transitions.iter().copied().map(Command::Transition));
        self.inner().transition_buffers(transitions);
    }

    fn alias(&mut self, image: ImageHandle) {
        self.inner().alias(image);
    }

    fn copy_buffer(
        &mut self,
        source: BufferHandle,
        destination: BufferHandle,
        regions: &[BufferCopy],
    ) {
        self.commands.push(Command::Copy { source, destination, regions: regions.to_vec() });
        self.inner().copy_buffer(source, destination, regions);
    }

    fn copy_buffer_to_image(
        &mut self,
        source: BufferHandle,
        destination: ImageHandle,
        regions: &[BufferImageCopy],
    ) {
        self.inner().copy_buffer_to_image(source, destination, regions);
    }

    fn copy_image_to_buffer(
        &mut self,
        source: ImageHandle,
        destination: BufferHandle,
        regions: &[BufferImageCopy],
    ) {
        self.inner().copy_image_to_buffer(source, destination, regions);
    }

    fn begin_render_pass(&mut self, pass: &RenderPass<'_>) {
        self.commands.push(Command::RenderPass(pass.label.to_owned()));
        self.inner().begin_render_pass(pass);
    }

    fn begin_compute_pass(&mut self, pass: &ComputePass<'_>) {
        self.commands.push(Command::ComputePass);
        self.inner().begin_compute_pass(pass);
    }

    fn end_pass(&mut self) {
        self.inner().end_pass();
    }

    fn set_viewport(&mut self, viewport: Viewport) {
        self.inner().set_viewport(viewport);
    }

    fn set_scissor(&mut self, scissor: Rect) {
        self.inner().set_scissor(scissor);
    }

    fn bind_graphics_pipeline(&mut self, pipeline: GraphicsPipelineHandle) {
        self.commands.push(Command::Bind(pipeline));
        self.inner().bind_graphics_pipeline(pipeline);
    }

    fn bind_compute_pipeline(&mut self, pipeline: ComputePipelineHandle) {
        self.inner().bind_compute_pipeline(pipeline);
    }

    fn bind_index_buffer(&mut self, buffer: BufferHandle, offset: u64) {
        self.inner().bind_index_buffer(buffer, offset);
    }

    fn push_bytes(&mut self, offset: u32, bytes: &[u8]) {
        self.commands.push(Command::PushBytes(offset, bytes.to_vec()));
        self.inner().push_bytes(offset, bytes);
    }

    fn push_address(&mut self, offset: u32, buffer: BufferHandle, byte_offset: u64) {
        self.commands.push(Command::PushAddress(offset, buffer));
        self.inner().push_address(offset, buffer, byte_offset);
    }

    fn push_slot(&mut self, offset: u32, slot: HeapSlot) {
        self.inner().push_slot(offset, slot);
    }

    fn local_read(&mut self) {
        self.inner().local_read();
    }

    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        self.commands.push(Command::Draw(vertices.clone(), instances.clone()));
        self.inner().draw(vertices, instances);
    }

    fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        self.inner().draw_indexed(indices, base_vertex, instances);
    }

    fn draw_indexed_indirect(
        &mut self,
        arguments: BufferHandle,
        offset: u64,
        count: u32,
        stride: u32,
    ) {
        self.inner().draw_indexed_indirect(arguments, offset, count, stride);
    }

    fn draw_indexed_indirect_count(
        &mut self,
        arguments: BufferHandle,
        offset: u64,
        count: BufferHandle,
        count_offset: u64,
        max_count: u32,
        stride: u32,
    ) {
        self.inner().draw_indexed_indirect_count(
            arguments,
            offset,
            count,
            count_offset,
            max_count,
            stride,
        );
    }

    fn dispatch(&mut self, groups: [u32; 3]) {
        self.commands.push(Command::Dispatch);
        self.inner().dispatch(groups);
    }

    fn dispatch_indirect(&mut self, arguments: BufferHandle, offset: u64) {
        self.commands.push(Command::Dispatch);
        self.inner().dispatch_indirect(arguments, offset);
    }
}

fn watched(encoder: &mut Box<dyn Encoder>) -> &mut WatchedEncoder {
    (&mut **encoder as &mut dyn Any)
        .downcast_mut::<WatchedEncoder>()
        .expect("an encoder of the watched device")
}

impl Device for Watched {
    fn info(&self) -> &DeviceInfo {
        self.inner.info()
    }

    fn capabilities(&self) -> &Capabilities {
        self.inner.capabilities()
    }

    fn is_lost(&self) -> bool {
        self.inner.is_lost()
    }

    fn create_buffer(&self, desc: &BufferDesc<'_>) -> Result<BufferHandle> {
        let buffer = self.create(|| self.inner.create_buffer(desc))?;
        let made = (desc.label.to_owned(), buffer, desc.size, desc.usage, desc.memory);
        self.seen().buffers.push(made);
        Ok(buffer)
    }

    fn destroy_buffer(&self, buffer: BufferHandle) -> Result<()> {
        self.destroy(self.inner.destroy_buffer(buffer))
    }

    fn buffer_address(&self, buffer: BufferHandle) -> Result<u64> {
        self.inner.buffer_address(buffer)
    }

    fn write_buffer(
        &self,
        buffer: BufferHandle,
        offset: u64,
        len: u64,
        fill: &mut dyn FnMut(&mut [u8]),
    ) -> Result<()> {
        if self.seen().fail_writes {
            return Err(Error::new(ErrorKind::ResourceExhausted, "the test's failed write"));
        }
        self.check_write(buffer, offset..offset + len);
        let mut written = Vec::new();
        self.inner.write_buffer(buffer, offset, len, &mut |out| {
            fill(out);
            written.extend_from_slice(out);
        })?;
        let mut seen = self.seen();
        seen.host.push((false, buffer, offset, len));
        seen.bytes.push(written);
        Ok(())
    }

    fn read_buffer(
        &self,
        buffer: BufferHandle,
        offset: u64,
        len: u64,
        read: &mut dyn FnMut(&[u8]),
    ) -> Result<()> {
        self.inner.read_buffer(buffer, offset, len, read)
    }

    fn flush_buffer(&self, buffer: BufferHandle, offset: u64, len: u64) -> Result<()> {
        self.inner.flush_buffer(buffer, offset, len)?;
        self.seen().host.push((true, buffer, offset, len));
        Ok(())
    }

    fn invalidate_buffer(&self, buffer: BufferHandle, offset: u64, len: u64) -> Result<()> {
        self.inner.invalidate_buffer(buffer, offset, len)
    }

    fn create_image(&self, desc: &ImageDesc<'_>) -> Result<ImageHandle> {
        self.create(|| self.inner.create_image(desc))
    }

    fn destroy_image(&self, image: ImageHandle) -> Result<()> {
        self.destroy(self.inner.destroy_image(image))
    }

    fn image_memoryless(&self, image: ImageHandle) -> Result<bool> {
        self.inner.image_memoryless(image)
    }

    fn image_placement(&self, desc: &ImageDesc<'_>) -> Result<Placement> {
        self.inner.image_placement(desc)
    }

    fn create_memory_block(&self, desc: &MemoryBlockDesc<'_>) -> Result<MemoryBlockHandle> {
        self.create(|| self.inner.create_memory_block(desc))
    }

    fn destroy_memory_block(&self, block: MemoryBlockHandle) -> Result<()> {
        self.destroy(self.inner.destroy_memory_block(block))
    }

    fn write_heap_slot(&self, slot: HeapSlot, image: ImageHandle) -> Result<()> {
        self.inner.write_heap_slot(slot, image)
    }

    fn clear_heap_slot(&self, slot: HeapSlot) -> Result<()> {
        self.inner.clear_heap_slot(slot)
    }

    fn create_sampler(&self, desc: &SamplerDesc) -> Result<SamplerIndex> {
        self.create(|| self.inner.create_sampler(desc))
    }

    fn destroy_sampler(&self, sampler: SamplerIndex) -> Result<()> {
        self.destroy(self.inner.destroy_sampler(sampler))
    }

    fn create_graphics_pipeline(
        &self,
        desc: &GraphicsPipelineDesc<'_>,
    ) -> Result<GraphicsPipelineHandle> {
        let pipeline = self.create(|| self.inner.create_graphics_pipeline(desc))?;
        self.seen().pipelines.push((desc.label.to_owned(), pipeline));
        Ok(pipeline)
    }

    fn create_compute_pipeline(
        &self,
        desc: &ComputePipelineDesc<'_>,
    ) -> Result<ComputePipelineHandle> {
        self.create(|| self.inner.create_compute_pipeline(desc))
    }

    fn destroy_graphics_pipeline(&self, pipeline: GraphicsPipelineHandle) -> Result<()> {
        self.destroy(self.inner.destroy_graphics_pipeline(pipeline))
    }

    fn destroy_compute_pipeline(&self, pipeline: ComputePipelineHandle) -> Result<()> {
        self.destroy(self.inner.destroy_compute_pipeline(pipeline))
    }

    fn pipeline_cache(&self) -> Result<Vec<u8>> {
        self.inner.pipeline_cache()
    }

    fn pipeline_stats(&self) -> PipelineStats {
        self.inner.pipeline_stats()
    }

    fn create_timeline(&self, initial: u64) -> Result<TimelineHandle> {
        self.create(|| self.inner.create_timeline(initial))
    }

    fn destroy_timeline(&self, timeline: TimelineHandle) -> Result<()> {
        self.destroy(self.inner.destroy_timeline(timeline))
    }

    fn timeline_value(&self, timeline: TimelineHandle) -> Result<u64> {
        self.inner.timeline_value(timeline)
    }

    fn signal_timeline(&self, point: TimelinePoint) -> Result<()> {
        self.inner.signal_timeline(point)
    }

    fn wait_timeline(&self, point: TimelinePoint, timeout: Duration) -> Result<bool> {
        self.inner.wait_timeline(point, timeout)
    }

    fn create_encoder(&self, queue: QueueRole, label: &str) -> Result<Box<dyn Encoder>> {
        let inner = self.inner.create_encoder(queue, label)?;
        Ok(Box::new(WatchedEncoder { inner: Some(inner), queue, commands: Vec::new() }))
    }

    fn submit(&self, queue: QueueRole, submit: Submit<'_>) -> Result<()> {
        let Submit { encoders, waits, signals } = submit;
        let mut inner = Vec::with_capacity(encoders.len());
        let mut commands = Vec::new();
        for encoder in encoders.iter_mut() {
            let watched = watched(encoder);
            inner.push(watched.inner.take().expect("held"));
            commands.extend(watched.commands.iter().cloned());
        }
        let result = self.inner.submit(queue, Submit { encoders: &mut inner, waits, signals });
        for (encoder, inner) in encoders.iter_mut().zip(inner) {
            watched(encoder).inner = Some(inner);
        }
        if result.is_ok() {
            let mut seen = self.seen();
            let staging = seen.buffers.iter().rev().find(|(label, ..)| label == "terrain staging");
            let staging = staging.map(|made| made.1);
            for command in &commands {
                let Command::Copy { source, regions, .. } = command else { continue };
                if Some(*source) != staging {
                    continue;
                }
                for region in regions {
                    let start = region.source_offset;
                    let read =
                        Read { range: start..start + region.size, signals: signals.to_vec() };
                    seen.reads.push(read);
                }
            }
            seen.submits.push(Submitted { queue, commands });
        }
        result
    }

    fn create_swapchain(&self, desc: &SwapchainDesc) -> Result<Box<dyn Swapchain>> {
        self.inner.create_swapchain(desc)
    }
}
