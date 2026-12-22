//! What a [`WatchedDevice`](super::WatchedDevice) notes of the graphics submits it took: each
//! render pass by its label, the draws of a pipeline and the copies into a buffer by theirs. An
//! encoder of the graphics role is null's own within one that writes the work down, as
//! `lactose-terrain`'s tests wrap theirs.

use std::any::Any;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use lactose_core::{Error, ErrorKind, Result};
use lactose_rhi_api::{
    BufferCopy, BufferHandle, BufferImageCopy, BufferTransition, ComputePass,
    ComputePipelineHandle, Device, Encoder, GraphicsPipelineHandle, HeapSlot, ImageHandle,
    ImageTransition, QueueRole, Rect, RenderPass, Submit, Viewport,
};

use super::{Watch, lock};

/// A piece of a submit's work.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Work {
    /// A render pass begins, by its label.
    Pass(String),
    /// A direct draw, by the label of the pipeline bound.
    Draw(String),
    /// A copy of buffer ranges, by the destination's label, and how many ranges.
    Copy(String, usize),
}

/// An encoder that notes its work until a submit takes it.
struct Noted {
    /// Null's, but while a submit holds it.
    inner: Option<Box<dyn Encoder>>,
    watch: Arc<Watch>,
    bound: String,
    work: Vec<Work>,
}

/// `inner`, noting its work for `watch`.
pub(super) fn noted(inner: Box<dyn Encoder>, watch: &Arc<Watch>) -> Box<dyn Encoder> {
    let (watch, bound) = (Arc::clone(watch), String::new());
    Box::new(Noted { inner: Some(inner), watch, bound, work: Vec::new() })
}

/// Submits to `device`, each noting encoder by the one it wraps, and gives `watch` the work of a
/// submit the device took.
pub(super) fn submit(
    device: &dyn Device,
    watch: &Watch,
    queue: QueueRole,
    submit: Submit<'_>,
) -> Result<()> {
    let Submit { encoders, waits, signals } = submit;
    fn noted(encoder: &mut Box<dyn Encoder>) -> Option<&mut Noted> {
        (&mut **encoder as &mut dyn Any).downcast_mut::<Noted>()
    }
    if !encoders.iter_mut().any(|encoder| noted(encoder).is_some()) {
        return device.submit(queue, Submit { encoders, waits, signals });
    }
    let mut work = Vec::new();
    let mut inner: Vec<_> = encoders
        .iter_mut()
        .map(|encoder| {
            let encoder = noted(encoder).expect("every encoder of the graphics role notes");
            work.append(&mut encoder.work);
            encoder.inner.take().expect("held between submits")
        })
        .collect();
    let frame = work.iter().any(|work| matches!(work, Work::Pass(_)));
    let submitted = if frame && watch.refuse_frames.load(Ordering::Acquire) {
        Err(Error::new(ErrorKind::ResourceExhausted, "a frame's submit refused by the test"))
    } else {
        device.submit(queue, Submit { encoders: &mut inner, waits, signals })
    };
    for (encoder, inner) in encoders.iter_mut().zip(inner) {
        noted(encoder).expect("as above").inner = Some(inner);
    }
    if submitted.is_ok() {
        lock(&watch.work).push(work);
    }
    submitted
}

impl Noted {
    fn inner(&mut self) -> &mut dyn Encoder {
        &mut **self.inner.as_mut().expect("held between submits")
    }
}

impl Encoder for Noted {
    fn queue(&self) -> QueueRole {
        QueueRole::Graphics
    }

    fn reset(&mut self) -> Result<()> {
        self.work.clear();
        self.inner().reset()
    }

    fn transition_images(&mut self, transitions: &[ImageTransition]) {
        self.inner().transition_images(transitions);
    }

    fn transition_buffers(&mut self, transitions: &[BufferTransition]) {
        self.inner().transition_buffers(transitions);
    }

    fn alias(&mut self, image: ImageHandle) {
        self.inner().alias(image);
    }

    fn copy_buffer(&mut self, from: BufferHandle, to: BufferHandle, regions: &[BufferCopy]) {
        let label = lock(&self.watch.buffers).get(&to).cloned().unwrap_or_default();
        self.work.push(Work::Copy(label, regions.len()));
        self.inner().copy_buffer(from, to, regions);
    }

    fn copy_buffer_to_image(
        &mut self,
        from: BufferHandle,
        to: ImageHandle,
        regions: &[BufferImageCopy],
    ) {
        self.inner().copy_buffer_to_image(from, to, regions);
    }

    fn copy_image_to_buffer(
        &mut self,
        from: ImageHandle,
        to: BufferHandle,
        regions: &[BufferImageCopy],
    ) {
        self.inner().copy_image_to_buffer(from, to, regions);
    }

    fn begin_render_pass(&mut self, pass: &RenderPass<'_>) {
        self.work.push(Work::Pass(pass.label.to_owned()));
        self.inner().begin_render_pass(pass);
    }

    fn begin_compute_pass(&mut self, pass: &ComputePass<'_>) {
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
        self.bound = lock(&self.watch.pipelines).get(&pipeline).cloned().unwrap_or_default();
        self.inner().bind_graphics_pipeline(pipeline);
    }

    fn bind_compute_pipeline(&mut self, pipeline: ComputePipelineHandle) {
        self.inner().bind_compute_pipeline(pipeline);
    }

    fn bind_index_buffer(&mut self, buffer: BufferHandle, offset: u64) {
        self.inner().bind_index_buffer(buffer, offset);
    }

    fn push_bytes(&mut self, offset: u32, bytes: &[u8]) {
        self.inner().push_bytes(offset, bytes);
    }

    fn push_address(&mut self, offset: u32, buffer: BufferHandle, byte_offset: u64) {
        self.inner().push_address(offset, buffer, byte_offset);
    }

    fn push_slot(&mut self, offset: u32, slot: HeapSlot) {
        self.inner().push_slot(offset, slot);
    }

    fn local_read(&mut self) {
        self.inner().local_read();
    }

    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        self.work.push(Work::Draw(self.bound.clone()));
        self.inner().draw(vertices, instances);
    }

    fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        self.inner().draw_indexed(indices, base_vertex, instances);
    }

    fn draw_indexed_indirect(&mut self, from: BufferHandle, offset: u64, count: u32, stride: u32) {
        self.inner().draw_indexed_indirect(from, offset, count, stride);
    }

    fn draw_indexed_indirect_count(
        &mut self,
        from: BufferHandle,
        offset: u64,
        count: BufferHandle,
        count_offset: u64,
        most: u32,
        stride: u32,
    ) {
        self.inner().draw_indexed_indirect_count(from, offset, count, count_offset, most, stride);
    }

    fn dispatch(&mut self, groups: [u32; 3]) {
        self.inner().dispatch(groups);
    }

    fn dispatch_indirect(&mut self, from: BufferHandle, offset: u64) {
        self.inner().dispatch_indirect(from, offset);
    }
}
