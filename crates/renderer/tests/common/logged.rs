//! A null device that keeps what the scene's proofs read of it: a line for each command its
//! encoders record, by submit; each heap slot's write and clear; how many objects of each
//! kind are alive; and a create, or every flush, made to fail on request, so that a test
//! sees what a refusal or a device's error leaves made.

use std::any::Any;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lactose_core::{Error, ErrorKind, Result};
use lactose_rhi_api::{
    BufferCopy, BufferDesc, BufferHandle, BufferImageCopy, BufferTransition, Capabilities,
    ComputePass, ComputePipelineDesc, ComputePipelineHandle, Device, DeviceInfo, Encoder, Format,
    GraphicsPipelineDesc, GraphicsPipelineHandle, HeapSlot, ImageDesc, ImageHandle,
    ImageTransition, MemoryBlockDesc, MemoryBlockHandle, MemoryClass, PipelineStats, Placement,
    QueueRole, Rect, RenderPass, SamplerDesc, SamplerIndex, Submit, Swapchain, SwapchainDesc,
    TimelineHandle, TimelinePoint, Viewport,
};

use lactose_rhi_api::{DeviceRequest, HEAP_SLOTS_DEFAULT, SAMPLERS_DEFAULT};
use lactose_rhi_null::{Control, NullDevice};

use super::{Silent, lock};

/// The kinds of object [`Logged::live`] counts, in its order.
pub const KINDS: [&str; 5] = ["buffer", "image", "compute", "graphics", "sampler"];

#[derive(Default)]
struct State {
    live: [i64; KINDS.len()],
    /// The creates attempted so far, of every kind.
    creates: u64,
    /// The kind of each create attempted, by its index in [`KINDS`].
    kinds: Vec<usize>,
    /// The number of the create that fails, counted from one.
    fail_at: Option<u64>,
    /// Whether every flush fails.
    fail_flushes: bool,
    heap: Vec<String>,
    submitted: Vec<Vec<String>>,
    /// The bytes the host has written to each buffer, by the handle's `Debug`.
    written: BTreeMap<String, Vec<u8>>,
    /// Each live buffer's memory class and size, by the handle's `Debug`.
    buffers: BTreeMap<String, (MemoryClass, u64)>,
    /// Each sampler made, with the index it was given.
    samplers: Vec<(SamplerDesc, SamplerIndex)>,
    /// Each buffer's label, by the handle's `Debug`.
    labels: BTreeMap<String, String>,
    /// Each image made: its label, its format and its handle.
    images: Vec<(String, Format, ImageHandle)>,
    /// Each graphics pipeline made, as [`Logged::graphics`] gives it, in the order made.
    graphics: Vec<String>,
    /// Each compute pipeline made, as [`Logged::computes`] gives it, in the order made.
    computes: Vec<String>,
    /// The calls of the device's methods so far, of every method.
    calls: u64,
}

/// A null device of the least capabilities, with the default heap and sampler table,
/// logged.
pub struct Logged {
    inner: NullDevice,
    /// What the device reports, which may claim more heap slots than null holds.
    reported: Capabilities,
    state: Mutex<State>,
}

impl Logged {
    pub fn new() -> Arc<Self> {
        Self::claiming(HEAP_SLOTS_DEFAULT)
    }

    /// A device of `capabilities`, with the default heap and sampler table.
    pub fn of(capabilities: Capabilities) -> Arc<Self> {
        Self::made(capabilities, None)
    }

    /// A device that reports `heap_slots` and holds the default heap: for a check made
    /// before any slot is written.
    pub fn claiming(heap_slots: u32) -> Arc<Self> {
        Self::made(Capabilities::LEAST, Some(heap_slots))
    }

    /// A device that reports `groups` for `Capabilities::compute_groups` and holds null's
    /// least: for a split a renderer makes below the least a device offers.
    pub fn reporting_groups(groups: [u32; 3]) -> Arc<Self> {
        let mut logged = Self::made(Capabilities::LEAST, None);
        Arc::get_mut(&mut logged).expect("one owner").reported.compute_groups = groups;
        logged
    }

    fn made(capabilities: Capabilities, heap_slots: Option<u32>) -> Arc<Self> {
        let request = DeviceRequest {
            adapter: None,
            surface: None,
            heap_slots: HEAP_SLOTS_DEFAULT,
            samplers: SAMPLERS_DEFAULT,
            pipeline_cache: Vec::new(),
            messages: Arc::new(Silent),
        };
        let inner = NullDevice::new(request, capabilities).expect("a null device");
        let heap_slots = heap_slots.unwrap_or(inner.capabilities().heap_slots);
        let reported = Capabilities { heap_slots, ..*inner.capabilities() };
        Arc::new(Self { inner, reported, state: Mutex::new(State::default()) })
    }

    /// The calls made of the device's methods so far, of every method.
    pub fn calls(&self) -> u64 {
        lock(&self.state).calls
    }

    /// Null's control of the device: its loss.
    pub fn control(&self) -> Control {
        self.inner.control()
    }

    fn called(&self) {
        lock(&self.state).calls += 1;
    }

    /// The objects alive of each of [`KINDS`].
    pub fn live(&self) -> [i64; KINDS.len()] {
        lock(&self.state).live
    }

    /// The creates attempted so far.
    pub fn creates(&self) -> u64 {
        lock(&self.state).creates
    }

    /// The kind of each create attempted, in order, as [`KINDS`] names it: the create
    /// [`fail_at`](Self::fail_at) numbers `n` is the `n`-th.
    pub fn created(&self) -> Vec<&'static str> {
        lock(&self.state).kinds.iter().map(|&kind| KINDS[kind]).collect()
    }

    /// Makes the create numbered `at`, counted from one over every kind, fail, or none.
    pub fn fail_at(&self, at: Option<u64>) {
        let mut state = lock(&self.state);
        state.creates = 0;
        state.kinds.clear();
        state.fail_at = at;
    }

    /// Makes every flush fail while `on`, as a device's error at a flush does.
    pub fn fail_flushes(&self, on: bool) {
        lock(&self.state).fail_flushes = on;
    }

    /// The label of the buffer whose handle's `Debug` is `buffer`, as a logged line names it.
    pub fn label(&self, buffer: &str) -> Option<String> {
        lock(&self.state).labels.get(buffer).cloned()
    }

    /// The `Debug` of each live buffer labelled `label`, as a logged line names it.
    pub fn labelled(&self, label: &str) -> Vec<String> {
        let state = lock(&self.state);
        let live = |(buffer, _): &(&String, &String)| state.buffers.contains_key(*buffer);
        let named = state.labels.iter().filter(|(_, of)| *of == label).filter(live);
        named.map(|(buffer, _)| buffer.clone()).collect()
    }

    /// Each image made so far: its label, its format and its handle.
    pub fn images(&self) -> Vec<(String, Format, ImageHandle)> {
        lock(&self.state).images.clone()
    }

    /// Each graphics pipeline made so far, as a line: its handle, its label, its cull, its
    /// colour targets, its depth and each stage's constants.
    pub fn graphics(&self) -> Vec<String> {
        lock(&self.state).graphics.clone()
    }

    /// Each compute pipeline made so far, as a line: its handle, its label and its
    /// constants.
    pub fn computes(&self) -> Vec<String> {
        lock(&self.state).computes.clone()
    }

    /// The heap's writes and clears so far, and forgets them.
    pub fn take_heap(&self) -> Vec<String> {
        core::mem::take(&mut lock(&self.state).heap)
    }

    /// The bytes the host has written to `buffer` so far, zero where it wrote none.
    pub fn written(&self, buffer: BufferHandle) -> Vec<u8> {
        self.written_to(&format!("{buffer:?}"))
    }

    /// The same, of the buffer whose handle's `Debug` is `buffer`, as a logged line names it.
    pub fn written_to(&self, buffer: &str) -> Vec<u8> {
        lock(&self.state).written.get(buffer).cloned().unwrap_or_default()
    }

    /// The bytes of the live buffers of `class`.
    pub fn bytes(&self, class: MemoryClass) -> u64 {
        let state = lock(&self.state);
        state.buffers.values().filter(|(of, _)| *of == class).map(|(_, size)| size).sum()
    }

    /// The index the device gave the latest sampler made of `desc`.
    pub fn sampler(&self, desc: &SamplerDesc) -> Option<SamplerIndex> {
        let state = lock(&self.state);
        state.samplers.iter().rev().find(|(made, _)| made == desc).map(|&(_, index)| index)
    }

    /// The lines of each submit accepted so far, and forgets them.
    pub fn take_submitted(&self) -> Vec<Vec<String>> {
        core::mem::take(&mut lock(&self.state).submitted)
    }

    fn create<T>(&self, kind: usize, create: impl FnOnce() -> Result<T>) -> Result<T> {
        {
            let mut state = lock(&self.state);
            state.creates += 1;
            state.kinds.push(kind);
            if state.fail_at == Some(state.creates) {
                return Err(Error::new(ErrorKind::ResourceExhausted, "the test's failed create"));
            }
        }
        let made = create()?;
        lock(&self.state).live[kind] += 1;
        Ok(made)
    }

    fn destroy(&self, kind: usize, result: Result<()>) -> Result<()> {
        if result.is_ok() {
            lock(&self.state).live[kind] -= 1;
        }
        result
    }
}

struct LoggedEncoder {
    inner: Option<Box<dyn Encoder>>,
    queue: QueueRole,
    commands: Vec<String>,
}

impl LoggedEncoder {
    fn inner(&mut self) -> &mut dyn Encoder {
        &mut **self.inner.as_mut().expect("the encoder is held between submits")
    }

    fn log(&mut self, line: String) {
        self.commands.push(line);
    }
}

impl Encoder for LoggedEncoder {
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
        for transition in transitions {
            let BufferTransition { buffer, from, to } = transition;
            self.log(format!("transition_buffer {buffer:?} {from:?} {to:?}"));
        }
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
        self.log(format!("copy_buffer {source:?} {destination:?} {regions:?}"));
        self.inner().copy_buffer(source, destination, regions);
    }

    fn copy_buffer_to_image(
        &mut self,
        source: BufferHandle,
        destination: ImageHandle,
        regions: &[BufferImageCopy],
    ) {
        self.log(format!("copy_buffer_to_image {source:?} {destination:?} {regions:?}"));
        self.inner().copy_buffer_to_image(source, destination, regions);
    }

    fn copy_image_to_buffer(
        &mut self,
        source: ImageHandle,
        destination: BufferHandle,
        regions: &[BufferImageCopy],
    ) {
        self.log(format!("copy_image_to_buffer {source:?} {destination:?} {regions:?}"));
        self.inner().copy_image_to_buffer(source, destination, regions);
    }

    fn begin_render_pass(&mut self, pass: &RenderPass<'_>) {
        let colour: Vec<_> = pass
            .colour
            .iter()
            .map(|attachment| (attachment.target.image, attachment.load, attachment.local_read))
            .collect();
        let depth = pass.depth.map(|attachment| attachment.load);
        let buffers: Vec<_> =
            pass.reach.buffers.iter().map(|reach| (reach.buffer, reach.state)).collect();
        let slots = pass.reach.slots;
        self.log(format!(
            "begin_render_pass {} colour {colour:?} depth {depth:?} slots {slots:?} buffers \
             {buffers:?}",
            pass.label
        ));
        self.inner().begin_render_pass(pass);
    }

    fn begin_compute_pass(&mut self, pass: &ComputePass<'_>) {
        self.log("begin_compute_pass".to_owned());
        self.inner().begin_compute_pass(pass);
    }

    fn end_pass(&mut self) {
        self.log("end_pass".to_owned());
        self.inner().end_pass();
    }

    fn set_viewport(&mut self, viewport: Viewport) {
        self.inner().set_viewport(viewport);
    }

    fn set_scissor(&mut self, scissor: Rect) {
        self.inner().set_scissor(scissor);
    }

    fn bind_graphics_pipeline(&mut self, pipeline: GraphicsPipelineHandle) {
        self.log(format!("bind_graphics_pipeline {pipeline:?}"));
        self.inner().bind_graphics_pipeline(pipeline);
    }

    fn bind_compute_pipeline(&mut self, pipeline: ComputePipelineHandle) {
        self.log(format!("bind_compute_pipeline {pipeline:?}"));
        self.inner().bind_compute_pipeline(pipeline);
    }

    fn bind_index_buffer(&mut self, buffer: BufferHandle, offset: u64) {
        self.log(format!("bind_index_buffer {buffer:?} {offset}"));
        self.inner().bind_index_buffer(buffer, offset);
    }

    fn push_bytes(&mut self, offset: u32, bytes: &[u8]) {
        self.log(format!("push_bytes {offset} {bytes:?}"));
        self.inner().push_bytes(offset, bytes);
    }

    fn push_address(&mut self, offset: u32, buffer: BufferHandle, byte_offset: u64) {
        self.log(format!("push_address {offset} {buffer:?} {byte_offset}"));
        self.inner().push_address(offset, buffer, byte_offset);
    }

    fn push_slot(&mut self, offset: u32, slot: HeapSlot) {
        self.log(format!("push_slot {offset} {slot:?}"));
        self.inner().push_slot(offset, slot);
    }

    fn local_read(&mut self) {
        self.log("local_read".to_owned());
        self.inner().local_read();
    }

    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        self.log(format!("draw {vertices:?} {instances:?}"));
        self.inner().draw(vertices, instances);
    }

    fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        self.log(format!("draw_indexed {indices:?} {base_vertex} {instances:?}"));
        self.inner().draw_indexed(indices, base_vertex, instances);
    }

    fn draw_indexed_indirect(
        &mut self,
        arguments: BufferHandle,
        offset: u64,
        count: u32,
        stride: u32,
    ) {
        self.log(format!("draw_indexed_indirect {arguments:?} {offset} {count} {stride}"));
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
        self.log(format!("draw_indexed_indirect_count {arguments:?} {count:?} {max_count}"));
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
        self.log(format!("dispatch {groups:?}"));
        self.inner().dispatch(groups);
    }

    fn dispatch_indirect(&mut self, arguments: BufferHandle, offset: u64) {
        self.log(format!("dispatch_indirect {arguments:?} {offset}"));
        self.inner().dispatch_indirect(arguments, offset);
    }
}

fn logged(encoder: &mut Box<dyn Encoder>) -> &mut LoggedEncoder {
    (&mut **encoder as &mut dyn Any)
        .downcast_mut::<LoggedEncoder>()
        .expect("an encoder of the logged device")
}

impl Device for Logged {
    fn info(&self) -> &DeviceInfo {
        self.called();
        self.inner.info()
    }

    fn capabilities(&self) -> &Capabilities {
        self.called();
        &self.reported
    }

    fn is_lost(&self) -> bool {
        self.called();
        self.inner.is_lost()
    }

    fn create_buffer(&self, desc: &BufferDesc<'_>) -> Result<BufferHandle> {
        self.called();
        let buffer = self.create(0, || self.inner.create_buffer(desc))?;
        let mut state = lock(&self.state);
        state.buffers.insert(format!("{buffer:?}"), (desc.memory, desc.size));
        state.labels.insert(format!("{buffer:?}"), desc.label.to_owned());
        Ok(buffer)
    }

    fn destroy_buffer(&self, buffer: BufferHandle) -> Result<()> {
        self.called();
        let destroyed = self.destroy(0, self.inner.destroy_buffer(buffer));
        if destroyed.is_ok() {
            lock(&self.state).buffers.remove(&format!("{buffer:?}"));
        }
        destroyed
    }

    fn buffer_address(&self, buffer: BufferHandle) -> Result<u64> {
        self.called();
        self.inner.buffer_address(buffer)
    }

    fn write_buffer(
        &self,
        buffer: BufferHandle,
        offset: u64,
        len: u64,
        fill: &mut dyn FnMut(&mut [u8]),
    ) -> Result<()> {
        self.called();
        let mut bytes = Vec::new();
        self.inner.write_buffer(buffer, offset, len, &mut |out| {
            fill(out);
            bytes = out.to_vec();
        })?;
        let mut state = lock(&self.state);
        let shadow = state.written.entry(format!("{buffer:?}")).or_default();
        let (from, to) = (offset as usize, (offset + len) as usize);
        if shadow.len() < to {
            shadow.resize(to, 0);
        }
        shadow[from..to].copy_from_slice(&bytes);
        Ok(())
    }

    fn read_buffer(
        &self,
        buffer: BufferHandle,
        offset: u64,
        len: u64,
        read: &mut dyn FnMut(&[u8]),
    ) -> Result<()> {
        self.called();
        self.inner.read_buffer(buffer, offset, len, read)
    }

    fn flush_buffer(&self, buffer: BufferHandle, offset: u64, len: u64) -> Result<()> {
        self.called();
        if lock(&self.state).fail_flushes {
            return Err(Error::new(ErrorKind::Platform, "the test's failed flush"));
        }
        self.inner.flush_buffer(buffer, offset, len)
    }

    fn invalidate_buffer(&self, buffer: BufferHandle, offset: u64, len: u64) -> Result<()> {
        self.called();
        self.inner.invalidate_buffer(buffer, offset, len)
    }

    fn create_image(&self, desc: &ImageDesc<'_>) -> Result<ImageHandle> {
        self.called();
        let image = self.create(1, || self.inner.create_image(desc))?;
        lock(&self.state).images.push((desc.label.to_owned(), desc.format, image));
        Ok(image)
    }

    fn destroy_image(&self, image: ImageHandle) -> Result<()> {
        self.called();
        self.destroy(1, self.inner.destroy_image(image))
    }

    fn image_memoryless(&self, image: ImageHandle) -> Result<bool> {
        self.called();
        self.inner.image_memoryless(image)
    }

    fn image_placement(&self, desc: &ImageDesc<'_>) -> Result<Placement> {
        self.called();
        self.inner.image_placement(desc)
    }

    fn create_memory_block(&self, desc: &MemoryBlockDesc<'_>) -> Result<MemoryBlockHandle> {
        self.called();
        self.inner.create_memory_block(desc)
    }

    fn destroy_memory_block(&self, block: MemoryBlockHandle) -> Result<()> {
        self.called();
        self.inner.destroy_memory_block(block)
    }

    fn write_heap_slot(&self, slot: HeapSlot, image: ImageHandle) -> Result<()> {
        self.called();
        let written = self.inner.write_heap_slot(slot, image);
        if written.is_ok() {
            lock(&self.state).heap.push(format!("write {} {image:?}", slot.0));
        }
        written
    }

    fn clear_heap_slot(&self, slot: HeapSlot) -> Result<()> {
        self.called();
        let cleared = self.inner.clear_heap_slot(slot);
        if cleared.is_ok() {
            lock(&self.state).heap.push(format!("clear {}", slot.0));
        }
        cleared
    }

    fn create_sampler(&self, desc: &SamplerDesc) -> Result<SamplerIndex> {
        self.called();
        let index = self.create(4, || self.inner.create_sampler(desc))?;
        lock(&self.state).samplers.push((*desc, index));
        Ok(index)
    }

    fn destroy_sampler(&self, sampler: SamplerIndex) -> Result<()> {
        self.called();
        self.destroy(4, self.inner.destroy_sampler(sampler))
    }

    fn create_graphics_pipeline(
        &self,
        desc: &GraphicsPipelineDesc<'_>,
    ) -> Result<GraphicsPipelineHandle> {
        self.called();
        let pipeline = self.create(3, || self.inner.create_graphics_pipeline(desc))?;
        let colour: Vec<_> =
            desc.colour.iter().map(|target| (target.format, target.write_mask)).collect();
        let fragment = desc.fragment.map(|stage| stage.constants);
        let line = format!(
            "{pipeline:?} {} {:?} colour {colour:?} depth {:?} vertex {:?} fragment {fragment:?}",
            desc.label, desc.cull, desc.depth, desc.vertex.constants
        );
        lock(&self.state).graphics.push(line);
        Ok(pipeline)
    }

    fn create_compute_pipeline(
        &self,
        desc: &ComputePipelineDesc<'_>,
    ) -> Result<ComputePipelineHandle> {
        self.called();
        let pipeline = self.create(2, || self.inner.create_compute_pipeline(desc))?;
        let line = format!("{pipeline:?} {} {:?}", desc.label, desc.stage.constants);
        lock(&self.state).computes.push(line);
        Ok(pipeline)
    }

    fn destroy_graphics_pipeline(&self, pipeline: GraphicsPipelineHandle) -> Result<()> {
        self.called();
        self.destroy(3, self.inner.destroy_graphics_pipeline(pipeline))
    }

    fn destroy_compute_pipeline(&self, pipeline: ComputePipelineHandle) -> Result<()> {
        self.called();
        self.destroy(2, self.inner.destroy_compute_pipeline(pipeline))
    }

    fn pipeline_cache(&self) -> Result<Vec<u8>> {
        self.called();
        self.inner.pipeline_cache()
    }

    fn pipeline_stats(&self) -> PipelineStats {
        self.called();
        self.inner.pipeline_stats()
    }

    fn create_timeline(&self, initial: u64) -> Result<TimelineHandle> {
        self.called();
        self.inner.create_timeline(initial)
    }

    fn destroy_timeline(&self, timeline: TimelineHandle) -> Result<()> {
        self.called();
        self.inner.destroy_timeline(timeline)
    }

    fn timeline_value(&self, timeline: TimelineHandle) -> Result<u64> {
        self.called();
        self.inner.timeline_value(timeline)
    }

    fn signal_timeline(&self, point: TimelinePoint) -> Result<()> {
        self.called();
        self.inner.signal_timeline(point)
    }

    fn wait_timeline(&self, point: TimelinePoint, timeout: Duration) -> Result<bool> {
        self.called();
        self.inner.wait_timeline(point, timeout)
    }

    fn create_encoder(&self, queue: QueueRole, label: &str) -> Result<Box<dyn Encoder>> {
        self.called();
        let inner = self.inner.create_encoder(queue, label)?;
        Ok(Box::new(LoggedEncoder { inner: Some(inner), queue, commands: Vec::new() }))
    }

    fn submit(&self, queue: QueueRole, submit: Submit<'_>) -> Result<()> {
        self.called();
        let Submit { encoders, waits, signals } = submit;
        let mut inner = Vec::with_capacity(encoders.len());
        let mut lines = Vec::new();
        for encoder in encoders.iter_mut() {
            let logged = logged(encoder);
            inner.push(logged.inner.take().expect("held"));
            lines.extend(logged.commands.iter().cloned());
        }
        let result = self.inner.submit(queue, Submit { encoders: &mut inner, waits, signals });
        for (encoder, inner) in encoders.iter_mut().zip(inner) {
            logged(encoder).inner = Some(inner);
        }
        if result.is_ok() {
            lock(&self.state).submitted.push(lines);
        }
        result
    }

    fn create_swapchain(&self, desc: &SwapchainDesc) -> Result<Box<dyn Swapchain>> {
        self.called();
        self.inner.create_swapchain(desc)
    }
}
