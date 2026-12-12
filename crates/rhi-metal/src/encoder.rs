//! The encoder: one command buffer on its queue, made at the first command that reaches the
//! driver, recorded as the caller calls, after every check of the contract's "Every backend"
//! column a command can be refused by while recording. Recording takes no lock but one table
//! entry's, once for each handle between resets. The first breach stops the recording; the
//! submit refuses the encoder and the command buffer is never committed.
//!
//! The command buffer's first command waits for the encoder's gate to reach its generation,
//! which the submit's first command buffer signals once the submit's waits are met
//! (`submit.rs`). Metal orders what the command buffers of a queue reach by its hazard
//! tracking: an attachment, a copy's resources and every resource a pass declares are tracked;
//! an image placed in a block is not, and every command encoder that uses one waits for its
//! block's fence at its start and updates it at its end (D158).

use core::any::Any;
use core::ops::Range;
use core::ptr::NonNull;
use std::collections::HashMap;
use std::sync::Arc;

use lactose_core::{Error, Result};
use lactose_rhi_api::{
    BufferCopy, BufferHandle, BufferImageCopy, BufferReach, BufferState, BufferTransition,
    BufferUsage, ComputePass, ComputePipelineHandle, Encoder, Extent, Format,
    GraphicsPipelineHandle, HeapSlot, ImageHandle, ImageState, ImageTransition, ImageUsage,
    IndexedIndirectArgs, Load, PUSH_BYTES_MAX, PassReach, QueueRole, Rect, RenderPass, Rule, Store,
    Target, Viewport,
};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLClearColor, MTLCommandBuffer, MTLCommandEncoder,
    MTLComputeCommandEncoder, MTLCullMode, MTLDevice, MTLEvent, MTLIndexType, MTLLoadAction,
    MTLOrigin, MTLPrimitiveType, MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLRenderStages,
    MTLResourceUsage, MTLScissorRect, MTLSize, MTLStoreAction, MTLViewport, MTLWinding,
};

use crate::device::{BlockObj, BufferObj, ComputeObj, GraphicsObj, ImageObj, Shared, range};
use crate::heap::Texture;
use crate::lock;
use crate::pipeline::{HEAP_INDEX, PUSH_INDEX};
use crate::raw::{Mtl, Owned, none, retain};

/// What a submit of the encoder does to a buffer it names.
#[derive(Clone, Copy, Default)]
pub(crate) struct Touch {
    /// A copy into it, or a pass that declares it `ShaderWrite`.
    pub(crate) written: bool,
    /// A transition of it.
    pub(crate) changed: bool,
}

/// A heap slot a pass declares, and the image it resolved to as the pass began.
pub(crate) type SlotDecl = (HeapSlot, Option<ImageHandle>);

pub(crate) type CommandBuffer = ProtocolObject<dyn MTLCommandBuffer>;
type RenderEncoder = ProtocolObject<dyn MTLRenderCommandEncoder>;
type ComputeEncoder = ProtocolObject<dyn MTLComputeCommandEncoder>;
type BlitEncoder = ProtocolObject<dyn MTLBlitCommandEncoder>;
pub(crate) type Gate = ProtocolObject<dyn MTLEvent>;

/// What a render pass being recorded holds.
struct RenderScope {
    extent: Extent,
    formats: Vec<Format>,
    depth: Option<Format>,
    /// Bit `i`: colour attachment `i` is marked for the local read.
    marked: u32,
    slots: Vec<SlotDecl>,
    buffers: Vec<BufferHandle>,
    pipeline: Option<Arc<GraphicsObj>>,
    /// The bound index buffer and its offset.
    index: Option<(Arc<BufferObj>, u64)>,
    /// The pass's descriptor, which its command encoder is made of.
    desc: Owned<MTLRenderPassDescriptor>,
    /// Whether an attachment is cleared and stored: a pass that draws nothing makes its
    /// command encoder as it ends for that alone, and none otherwise.
    clears: bool,
    residency: Residency,
    viewport: MTLViewport,
    scissor: MTLScissorRect,
    given: Given,
}

/// What a compute pass being recorded holds.
struct ComputeScope {
    slots: Vec<SlotDecl>,
    buffers: Vec<BufferHandle>,
    pipeline: Option<Arc<ComputeObj>>,
    residency: Residency,
    given: Given,
}

/// What a pass's command encoder is made with: the blocks of the placed images it uses, whose
/// fences it waits for, and the buffers it declares, each with whether it is written.
struct Residency {
    blocks: Vec<Arc<BlockObj>>,
    declared: Vec<(Arc<BufferObj>, bool)>,
}

/// What a pass's command encoder has been given of the pass's state, which a draw or a
/// dispatch gives it where it has not. A command encoder is made at its pass's first draw or
/// dispatch, and is given a state or a binding only for one: Metal API validation reports a
/// command encoder that encodes no work, and a state or a binding that no draw or dispatch
/// after it used.
#[derive(Default)]
struct Given {
    pipeline: bool,
    /// The cull mode set, which a later pipeline of the pass sets again only where it differs:
    /// Metal API validation reports a redundant `setCullMode`.
    cull: Option<MTLCullMode>,
    /// The depth-stencil state object set, by its address, which a later pipeline of the
    /// pass sets again only where it is another object: Metal API validation reports a
    /// redundant `setDepthStencilState`, and the device gives pipelines of one depth
    /// description one object.
    depth: Option<usize>,
    viewport: bool,
    scissor: bool,
    /// The push-constant block's bytes as they are, for the vertex stage and the fragment
    /// stage, or the compute stage first.
    push: [bool; 2],
    /// The heap, by stage as `push`.
    heap: [bool; 2],
}

enum Scope {
    Outside,
    Render(Box<RenderScope>),
    Compute(ComputeScope),
}

/// The Metal command encoder open on the command buffer.
enum Pass {
    Render(Owned<RenderEncoder>),
    Compute(Owned<ComputeEncoder>),
    /// The copies outside a pass, one encoder for a run of them.
    Blit(Owned<BlitEncoder>),
}

/// A command encoder open, and the blocks whose fence it waited for, which it updates as it
/// ends.
struct Open {
    pass: Pass,
    blocks: Vec<Arc<BlockObj>>,
}

/// The render stages a fence and a declaration name: a pass's shaders are its vertex and
/// fragment stages.
const STAGES: MTLRenderStages =
    MTLRenderStages::MTLRenderStageVertex.union(MTLRenderStages::MTLRenderStageFragment);

/// A Metal encoder. `Send`: its command buffer and command encoders are used by the thread
/// that has it alone, and what it holds is counted and owned.
pub(crate) struct MetalEncoder {
    pub(crate) shared: Arc<Shared>,
    pub(crate) role: QueueRole,
    /// The records queue of its role, which is also its command queue's index.
    pub(crate) queue: usize,
    /// What the command buffer's first command waits for: the submit's first command buffer
    /// signals it to `generation` once the submit's waits are met, and the command buffer
    /// signals it to `generation + 1` as it ends, for the next of the submit's to wait for.
    pub(crate) gate: Mtl<Gate>,
    pub(crate) generation: u64,
    /// Made at the first command that reaches the driver; `None` while it has recorded none.
    pub(crate) command_buffer: Option<Owned<CommandBuffer>>,
    open: Option<Open>,
    /// The first breach found while recording; nothing is recorded after it.
    pub(crate) breach: Option<(Rule, String)>,
    /// A driver failure while recording, which the submit returns.
    pub(crate) failure: Option<Error>,
    /// The queue and stamp of the submit that took it, until its reset.
    pub(crate) submitted: Option<(usize, u64)>,
    scope: Scope,
    pub(crate) buffers: HashMap<BufferHandle, (Arc<BufferObj>, Touch)>,
    pub(crate) images: HashMap<ImageHandle, Arc<ImageObj>>,
    pub(crate) graphics: HashMap<GraphicsPipelineHandle, Arc<GraphicsObj>>,
    pub(crate) compute: HashMap<ComputePipelineHandle, Arc<ComputeObj>>,
    /// Every slot a pass declared, with the image it resolved to.
    pub(crate) slots: Vec<SlotDecl>,
    /// The pass's push-constant block.
    push: [u8; PUSH_BYTES_MAX as usize],
}

impl MetalEncoder {
    /// Makes an encoder for `role`, recording, holding the device.
    pub(crate) fn new(shared: &Arc<Shared>, role: QueueRole) -> Result<Self> {
        let gate = shared.device.newEvent().ok_or_else(|| none("newEvent"))?;
        Ok(Self {
            shared: shared.hold(),
            role,
            queue: shared.queue_of(role),
            gate: Mtl::new(gate),
            generation: 1,
            command_buffer: None,
            open: None,
            breach: None,
            failure: None,
            submitted: None,
            scope: Scope::Outside,
            buffers: HashMap::new(),
            images: HashMap::new(),
            graphics: HashMap::new(),
            compute: HashMap::new(),
            slots: Vec::new(),
            push: [0; PUSH_BYTES_MAX as usize],
        })
    }

    /// Whether a recording call records: the encoder is not taken by a submit and has
    /// found no breach.
    pub(crate) const fn recording(&self) -> bool {
        self.submitted.is_none() && self.breach.is_none() && self.failure.is_none()
    }

    /// Whether a pass is left open.
    pub(crate) const fn open(&self) -> bool {
        !matches!(self.scope, Scope::Outside)
    }

    fn fail(&mut self, rule: Rule, detail: impl Into<String>) {
        if self.breach.is_none() {
            self.breach = Some((rule, detail.into()));
        }
    }

    /// The command buffer, made with its wait for the gate at the first call.
    fn command_buffer(&mut self) -> Option<Retained<CommandBuffer>> {
        if let Some(buffer) = &self.command_buffer {
            return Some(retain(buffer));
        }
        match self.shared.command_buffer(self.queue) {
            Ok(buffer) => {
                buffer.encodeWaitForEvent_value(&self.gate, self.generation);
                self.command_buffer = Some(Owned::new(retain(&buffer)));
                Some(buffer)
            }
            Err(error) => {
                self.failure = Some(error);
                None
            }
        }
    }

    /// Ends the command encoder open, updating the fence of each block it used. Every
    /// encoder is ended before its command buffer is committed or released: Metal API
    /// validation asserts on one released open.
    pub(crate) fn close(&mut self) {
        let Some(open) = self.open.take() else { return };
        let queue = self.queue;
        match &open.pass {
            Pass::Render(encoder) => {
                for block in &open.blocks {
                    encoder.updateFence_afterStages(&block.fences[queue], STAGES);
                }
                encoder.endEncoding();
            }
            Pass::Compute(encoder) => {
                for block in &open.blocks {
                    encoder.updateFence(&block.fences[queue]);
                }
                encoder.endEncoding();
            }
            Pass::Blit(encoder) => {
                for block in &open.blocks {
                    encoder.updateFence(&block.fences[queue]);
                }
                encoder.endEncoding();
            }
        }
    }

    /// The blit encoder of a copy, open or made, having waited for the fence of each placed
    /// image among `images`.
    fn blit(&mut self, images: &[&ImageObj]) -> Option<Retained<BlitEncoder>> {
        if !matches!(self.open, Some(Open { pass: Pass::Blit(_), .. })) {
            self.close();
            let buffer = self.command_buffer()?;
            let Some(encoder) = buffer.blitCommandEncoder() else {
                self.failure = Some(none("blitCommandEncoder"));
                return None;
            };
            self.open = Some(Open { pass: Pass::Blit(Owned::new(encoder)), blocks: Vec::new() });
        }
        let queue = self.queue;
        let Some(Open { pass: Pass::Blit(encoder), blocks }) = &mut self.open else { return None };
        // Metal waits for an encoder's fences at its start, wherever in it the wait is
        // encoded (`MTLFence`), so a wait added to a run of copies orders the run.
        for block in images.iter().filter_map(|image| image.block.as_ref()) {
            if !blocks.iter().any(|seen| Arc::ptr_eq(seen, block)) {
                encoder.waitForFence(&block.fences[queue]);
                blocks.push(Arc::clone(block));
            }
        }
        Some(retain(&**encoder))
    }

    /// The blocks of the placed images among a pass's attachments and declared slots.
    fn blocks(&self, attachments: &[Arc<ImageObj>], slots: &[SlotDecl]) -> Vec<Arc<BlockObj>> {
        let mut blocks: Vec<Arc<BlockObj>> = Vec::new();
        let declared = slots
            .iter()
            .filter_map(|(_, image)| image.as_ref())
            .filter_map(|handle| self.images.get(handle));
        for image in attachments.iter().chain(declared) {
            if let Some(block) = &image.block
                && !blocks.iter().any(|seen| Arc::ptr_eq(seen, block))
            {
                blocks.push(Arc::clone(block));
            }
        }
        blocks
    }

    /// The textures a pass makes resident: each declared slot's, and the placeholder, which
    /// stands in every empty slot and every entry a stale number reaches (D158).
    fn residents(&self, slots: &[SlotDecl]) -> Vec<Retained<Texture>> {
        let mut textures = vec![retain(&self.shared.heap.placeholder)];
        for (_, image) in slots {
            if let Some(object) = image.as_ref().and_then(|handle| self.images.get(handle)) {
                textures.push(retain(object.sampled()));
            }
        }
        textures
    }

    /// The buffers a pass declares, as Metal takes them, each with whether it is written.
    fn declared_buffers(&self, reach: &PassReach<'_>) -> Vec<(Arc<BufferObj>, bool)> {
        let mut out: Vec<(Arc<BufferObj>, bool)> = Vec::with_capacity(reach.buffers.len());
        for declared in reach.buffers {
            let Some((object, _)) = self.buffers.get(&declared.buffer) else { continue };
            let write = declared.state == BufferState::ShaderWrite;
            if !out.iter().any(|(seen, _)| Arc::ptr_eq(seen, object)) {
                out.push((Arc::clone(object), write));
            }
        }
        out
    }

    /// Whether the encoder may record `what`, which the graphics role alone takes: the
    /// compute role's queue may be of a family that does not draw, so a `Compute` encoder
    /// records none on any layout (`lactose-rhi-api`, "Queues by role"). A render pass and a
    /// depth image's copy ask; a graphics bind and a draw need a render pass, which none
    /// begins on a `Compute` encoder, so the scope rule refuses them there.
    fn draws(&mut self, what: &str) -> bool {
        if self.role == QueueRole::Compute {
            self.fail(Rule::Encoding, format!("{what} on a compute encoder"));
            return false;
        }
        true
    }

    fn outside(&mut self, what: &str) -> bool {
        if self.open() {
            self.fail(Rule::Encoding, format!("{what} inside a pass"));
            return false;
        }
        true
    }

    fn buffer(&mut self, handle: BufferHandle) -> Option<Arc<BufferObj>> {
        if let Some((object, _)) = self.buffers.get(&handle) {
            return Some(Arc::clone(object));
        }
        let Some(object) = self.shared.buffers.resolve(handle) else {
            self.fail(Rule::Destroyed, "a buffer that is destroyed or of another device");
            return None;
        };
        self.buffers.insert(handle, (Arc::clone(&object), Touch::default()));
        Some(object)
    }

    fn touch(&mut self, handle: BufferHandle, written: bool, changed: bool) {
        if let Some((_, touch)) = self.buffers.get_mut(&handle) {
            touch.written |= written;
            touch.changed |= changed;
        }
    }

    fn image(&mut self, handle: ImageHandle) -> Option<Arc<ImageObj>> {
        if let Some(object) = self.images.get(&handle) {
            return Some(Arc::clone(object));
        }
        let Some(object) = self.shared.images.resolve(handle) else {
            self.fail(Rule::Destroyed, "an image that is destroyed or of another device");
            return None;
        };
        self.images.insert(handle, Arc::clone(&object));
        Some(object)
    }

    /// A buffer with every flag of `usage`, or the breach.
    fn buffer_for(&mut self, handle: BufferHandle, usage: BufferUsage) -> Option<Arc<BufferObj>> {
        let object = self.buffer(handle)?;
        if !object.usage.contains(usage) {
            self.fail(Rule::Usage, format!("a buffer used outside its usage, {usage:?}"));
            return None;
        }
        Some(object)
    }

    fn image_for(&mut self, handle: ImageHandle, usage: ImageUsage) -> Option<Arc<ImageObj>> {
        let object = self.image(handle)?;
        if !object.usage.contains(usage) {
            self.fail(Rule::Usage, format!("an image used outside its usage, {usage:?}"));
            return None;
        }
        Some(object)
    }

    fn bounded(&mut self, end: Result<u64>) -> bool {
        match end {
            Ok(_) => true,
            Err(error) => {
                self.fail(Rule::Bounds, error.to_string());
                false
            }
        }
    }

    /// Resolves the slots a pass declares, through each slot's entry lock.
    fn declare_slots(&mut self, slots: &[HeapSlot]) -> Option<Vec<SlotDecl>> {
        let mut slots = slots.to_vec();
        slots.sort_unstable();
        slots.dedup();
        let mut resolved = Vec::with_capacity(slots.len());
        for slot in slots {
            let Some(entry) = self.shared.slots.get(slot.0 as usize) else {
                self.fail(Rule::Bounds, format!("a declared slot {} outside the heap", slot.0));
                return None;
            };
            let entry = lock(entry).clone();
            let image = entry.map(|(handle, object)| {
                self.images.entry(handle).or_insert(object);
                handle
            });
            resolved.push((slot, image));
        }
        Some(resolved)
    }

    /// Resolves a pass's reach: its slots, and its buffers, each in one state.
    fn reach(&mut self, reach: &PassReach<'_>) -> Option<(Vec<SlotDecl>, Vec<BufferHandle>)> {
        let slots = self.declare_slots(reach.slots)?;
        for declared in reach.buffers {
            self.buffer_for(declared.buffer, BufferUsage::DEVICE_ADDRESS)?;
            if !matches!(declared.state, BufferState::ShaderRead | BufferState::ShaderWrite) {
                self.fail(Rule::Usage, "a buffer declared in a state no shader reaches it in");
                return None;
            }
        }
        let mut buffers: Vec<BufferReach> = reach.buffers.to_vec();
        buffers.sort_unstable_by_key(|reach| (reach.buffer.index(), reach.buffer.generation()));
        if buffers
            .windows(2)
            .any(|two| two[0].buffer == two[1].buffer && two[0].state != two[1].state)
        {
            self.fail(Rule::State, "a pass that declares one buffer in two states");
            return None;
        }
        buffers.dedup_by_key(|reach| reach.buffer);
        for declared in &buffers {
            self.touch(declared.buffer, declared.state == BufferState::ShaderWrite, false);
        }
        self.slots.extend_from_slice(&slots);
        Some((slots, buffers.iter().map(|reach| reach.buffer).collect()))
    }

    /// The declarations of the open pass, if one is open.
    fn declared(&self) -> Option<(&[SlotDecl], &[BufferHandle])> {
        match &self.scope {
            Scope::Render(pass) => Some((&pass.slots, &pass.buffers)),
            Scope::Compute(pass) => Some((&pass.slots, &pass.buffers)),
            Scope::Outside => None,
        }
    }

    fn attachment(
        &mut self,
        target: Target,
        usage: ImageUsage,
        memoryless_store: bool,
        seen: &mut Vec<ImageHandle>,
        extent: &mut Option<Extent>,
    ) -> Option<Arc<ImageObj>> {
        let object = self.image_for(target.image, usage)?;
        if target.mip >= object.mips || target.layer >= object.layers {
            self.fail(Rule::Bounds, "an attachment of a mip or layer the image does not have");
            return None;
        }
        if seen.contains(&target.image) {
            self.fail(Rule::Usage, "an image named twice among a pass's attachments");
            return None;
        }
        seen.push(target.image);
        let size = object.mip_extent(target.mip);
        if extent.is_some_and(|extent| extent != size) {
            self.fail(Rule::Usage, "attachments of unequal extent");
            return None;
        }
        *extent = Some(size);
        if object.memoryless_request && memoryless_store {
            self.fail(
                Rule::MemorylessStore,
                "an attachment made with a memoryless request, stored or kept",
            );
            return None;
        }
        Some(object)
    }

    /// Writes into the push-constant block, or the breach of a write past its end.
    fn push(&mut self, offset: u32, bytes: &[u8]) {
        let end = u64::from(offset) + bytes.len() as u64;
        if end > u64::from(PUSH_BYTES_MAX) {
            self.fail(
                Rule::Bounds,
                format!("a push of {} bytes at {offset}, past {PUSH_BYTES_MAX}", bytes.len()),
            );
            return;
        }
        if bytes.is_empty() {
            return;
        }
        self.push[offset as usize..end as usize].copy_from_slice(bytes);
        match &mut self.scope {
            Scope::Render(pass) => pass.given.push = [false; 2],
            Scope::Compute(pass) => pass.given.push = [false; 2],
            Scope::Outside => {}
        }
    }

    /// The render pass's command encoder, made at its first use: it waits for the fence of
    /// each block the pass uses and makes resident what the pass declares.
    fn render_encoder(&mut self) -> Option<Retained<RenderEncoder>> {
        if let Some(Open { pass: Pass::Render(encoder), .. }) = &self.open {
            return Some(retain(encoder));
        }
        let buffer = self.command_buffer()?;
        let Scope::Render(pass) = &self.scope else { return None };
        let made = buffer.renderCommandEncoderWithDescriptor(&pass.desc);
        let blocks = pass.residency.blocks.clone();
        let declared = pass.residency.declared.clone();
        let textures = self.residents(&pass.slots);
        let Some(encoder) = made else {
            self.failure = Some(none("renderCommandEncoderWithDescriptor:"));
            return None;
        };
        for block in &blocks {
            encoder.waitForFence_beforeStages(&block.fences[self.queue], STAGES);
        }
        for texture in &textures {
            encoder.useResource_usage_stages(
                ProtocolObject::from_ref(&**texture),
                MTLResourceUsage::Read,
                STAGES,
            );
        }
        for (object, write) in &declared {
            encoder.useResource_usage_stages(
                ProtocolObject::from_ref(&*object.buffer),
                usage(*write),
                STAGES,
            );
        }
        encoder.setFrontFacingWinding(MTLWinding::CounterClockwise);
        let handle = retain(&encoder);
        self.open = Some(Open { pass: Pass::Render(Owned::new(encoder)), blocks });
        Some(handle)
    }

    /// The compute pass's command encoder, made at its first use as `render_encoder`'s.
    fn compute_encoder(&mut self) -> Option<Retained<ComputeEncoder>> {
        if let Some(Open { pass: Pass::Compute(encoder), .. }) = &self.open {
            return Some(retain(encoder));
        }
        let buffer = self.command_buffer()?;
        let Scope::Compute(pass) = &self.scope else { return None };
        let blocks = pass.residency.blocks.clone();
        let declared = pass.residency.declared.clone();
        let textures = self.residents(&pass.slots);
        let Some(encoder) = buffer.computeCommandEncoder() else {
            self.failure = Some(none("computeCommandEncoder"));
            return None;
        };
        for block in &blocks {
            encoder.waitForFence(&block.fences[self.queue]);
        }
        for texture in &textures {
            encoder.useResource_usage(ProtocolObject::from_ref(&**texture), MTLResourceUsage::Read);
        }
        for (object, write) in &declared {
            encoder.useResource_usage(ProtocolObject::from_ref(&*object.buffer), usage(*write));
        }
        let handle = retain(&encoder);
        self.open = Some(Open { pass: Pass::Compute(Owned::new(encoder)), blocks });
        Some(handle)
    }

    /// The checks a draw makes of its render pass, then the push-constant bytes it sees.
    fn draw_checks(&mut self, indexed: bool) -> Option<Retained<RenderEncoder>> {
        let checked = match &self.scope {
            Scope::Render(pass) => draw_checks(pass, indexed),
            _ => Err((Rule::Encoding, "a draw outside a render pass".to_owned())),
        };
        if let Err((rule, detail)) = checked {
            self.fail(rule, detail);
            return None;
        }
        let encoder = self.render_encoder()?;
        let Scope::Render(pass) = &mut self.scope else { return None };
        let pass = &mut **pass;
        let pipeline = pass.pipeline.as_ref()?;
        let given = &mut pass.given;
        if !core::mem::replace(&mut given.pipeline, true) {
            encoder.setRenderPipelineState(&pipeline.state);
            if given.cull.replace(pipeline.cull) != Some(pipeline.cull) {
                encoder.setCullMode(pipeline.cull);
            }
            if let Some(state) = &pipeline.depth_state {
                let object = core::ptr::from_ref::<ProtocolObject<_>>(state).addr();
                if given.depth.replace(object) != Some(object) {
                    encoder.setDepthStencilState(Some(state));
                }
            }
        }
        if !core::mem::replace(&mut given.viewport, true) {
            encoder.setViewport(pass.viewport);
        }
        if !core::mem::replace(&mut given.scissor, true) {
            encoder.setScissorRect(pass.scissor);
        }
        let bytes = NonNull::from(&self.push).cast();
        let len = self.push.len();
        let heap = &*self.shared.heap.buffer;
        let [vertex, fragment] = pipeline.reads;
        // SAFETY: `bytes` is the block, `len` bytes, live through the calls, which copy it;
        // the heap's buffer lives as long as the device, which the encoder holds, and is
        // written after the bind only in entries no pending submit reads. The indices are the
        // push block's and the heap's in every cooked shader, each bound where the stage's
        // reflection says it reads it.
        unsafe {
            if vertex.push && !core::mem::replace(&mut given.push[0], true) {
                encoder.setVertexBytes_length_atIndex(bytes, len, PUSH_INDEX);
            }
            if fragment.push && !core::mem::replace(&mut given.push[1], true) {
                encoder.setFragmentBytes_length_atIndex(bytes, len, PUSH_INDEX);
            }
            if vertex.heap && !core::mem::replace(&mut given.heap[0], true) {
                encoder.setVertexBuffer_offset_atIndex(Some(heap), 0, HEAP_INDEX);
            }
            if fragment.heap && !core::mem::replace(&mut given.heap[1], true) {
                encoder.setFragmentBuffer_offset_atIndex(Some(heap), 0, HEAP_INDEX);
            }
        }
        Some(encoder)
    }

    /// The checks a dispatch makes of its compute pass, then the push-constant bytes, and
    /// the workgroup of the pipeline bound.
    fn dispatch_checks(&mut self) -> Option<(Retained<ComputeEncoder>, MTLSize)> {
        let checked = match &self.scope {
            Scope::Compute(pass) if pass.pipeline.is_none() => {
                Err((Rule::Encoding, "a dispatch with no compute pipeline bound".to_owned()))
            }
            Scope::Compute(pass) => empty_slot(&pass.slots, "a dispatch"),
            _ => Err((Rule::Encoding, "a dispatch outside a compute pass".to_owned())),
        };
        if let Err((rule, detail)) = checked {
            self.fail(rule, detail);
            return None;
        }
        // A compute encoder of the default, serial, dispatch type: each dispatch ends before
        // the next begins, its writes seen by those after it.
        let encoder = self.compute_encoder()?;
        let Scope::Compute(ComputeScope { pipeline: Some(pipeline), given, .. }) = &mut self.scope
        else {
            return None;
        };
        let [x, y, z] = pipeline.workgroup;
        let workgroup = MTLSize { width: x as usize, height: y as usize, depth: z as usize };
        if !core::mem::replace(&mut given.pipeline, true) {
            encoder.setComputePipelineState(&pipeline.state);
        }
        let bytes = NonNull::from(&self.push).cast();
        let len = self.push.len();
        // SAFETY: as `draw_checks`'s binds.
        unsafe {
            if pipeline.reads.push && !core::mem::replace(&mut given.push[0], true) {
                encoder.setBytes_length_atIndex(bytes, len, PUSH_INDEX);
            }
            if pipeline.reads.heap && !core::mem::replace(&mut given.heap[0], true) {
                encoder.setBuffer_offset_atIndex(Some(&self.shared.heap.buffer), 0, HEAP_INDEX);
            }
        }
        Some((encoder, workgroup))
    }

    /// Checks an indirect draw's offset, stride and the records it spans.
    fn records_inside(
        &mut self,
        offset: u64,
        count: u32,
        stride: u32,
        strided: bool,
        size: u64,
    ) -> bool {
        let record = u64::from(IndexedIndirectArgs::BYTES);
        if !offset.is_multiple_of(4)
            || (strided && (!stride.is_multiple_of(4) || stride < IndexedIndirectArgs::BYTES))
        {
            self.fail(Rule::Bounds, "indirect arguments at an unaligned offset or stride");
            return false;
        }
        let span = u64::from(count - 1) * u64::from(stride) + record;
        self.bounded(range(offset, span, size, "indirect records"))
    }

    /// Checks the regions of a copy between a buffer and an image, and returns the buffer
    /// ranges they name.
    fn image_regions(
        &mut self,
        buffer: &BufferObj,
        image: &ImageObj,
        regions: &[BufferImageCopy],
    ) -> Option<Vec<Span>> {
        let mut ranges = Vec::with_capacity(regions.len());
        for region in regions {
            let rect = region.rect;
            if region.mip >= image.mips || region.layer >= image.layers {
                self.fail(Rule::Bounds, "a copy of a mip or layer the image does not have");
                return None;
            }
            let extent = image.mip_extent(region.mip);
            let inside = rect.extent.width > 0
                && rect.extent.height > 0
                && rect.x.checked_add(rect.extent.width).is_some_and(|end| end <= extent.width)
                && rect.y.checked_add(rect.extent.height).is_some_and(|end| end <= extent.height);
            if !inside {
                self.fail(Rule::Bounds, "a copy's rectangle outside its mip");
                return None;
            }
            let texel = u64::from(image.format.texel_bytes());
            let len = u64::from(rect.extent.width) * u64::from(rect.extent.height) * texel;
            // Metal's rule as Vulkan's (VUIDs 07975 and 07978): the buffer offset of a copy
            // is a multiple of the texel.
            if !region.buffer_offset.is_multiple_of(texel) {
                self.fail(Rule::Bounds, "a copy's buffer offset not a multiple of its texel");
                return None;
            }
            let Ok(end) = range(region.buffer_offset, len, buffer.size, "a copy's buffer side")
            else {
                self.fail(Rule::Bounds, "a copy's rows outside its buffer");
                return None;
            };
            ranges.push((region.buffer_offset, end));
        }
        Some(ranges)
    }

    /// Forgets what was recorded: the open command encoder ended and the command buffer
    /// released, never committed.
    fn release(&mut self) {
        self.close();
        self.release_buffer();
        // The gate's next generation is past both values this one's submit gave it.
        self.generation += 2;
    }

    /// Releases the command buffer the encoder holds and gives back its count. One held is
    /// one no submit took, which takes the command buffers it commits.
    fn release_buffer(&mut self) {
        if self.command_buffer.take().is_some() {
            self.shared.give_back(self.queue, 1);
        }
    }

    /// What the encoder's commands reach, each counted once more: its submit keeps them until
    /// its command buffers end.
    pub(crate) fn reached(&self) -> Vec<Arc<dyn Any + Send + Sync>> {
        let mut reached: Vec<Arc<dyn Any + Send + Sync>> = Vec::new();
        reached.extend(self.buffers.values().map(|(object, _)| Arc::clone(object) as _));
        reached.extend(self.images.values().map(|object| Arc::clone(object) as _));
        reached.extend(self.graphics.values().map(|object| Arc::clone(object) as _));
        reached.extend(self.compute.values().map(|object| Arc::clone(object) as _));
        reached
    }

    /// Whether the submit that took the encoder is not known complete.
    fn pending(&self) -> Option<(usize, u64)> {
        let (queue, seq) = self.submitted?;
        let read = self.shared.read_queue(queue);
        let records = self.shared.records();
        let done = records.lost
            || read.is_some_and(|read| read >= seq)
            || records.queues[queue].known >= seq;
        (!done).then_some((queue, seq))
    }
}

impl Drop for MetalEncoder {
    fn drop(&mut self) {
        objc2::rc::autoreleasepool(|_| {
            if let Some((queue, seq)) = self.pending()
                && !std::thread::panicking()
            {
                // The result is the queue's stamp reached or the device lost: either way nothing
                // the submit reaches is used after.
                let _ = self.shared.wait_queue(queue, seq, None);
            }
            // Unwinding with its submit pending, the encoder lets its objects go: the tables hold
            // every one a pending submit reaches, which no destroy takes while it is pending, and
            // the last holder leaks the device with them.
            self.close();
            self.release_buffer();
            self.shared.let_go();
        })
    }
}

impl Encoder for MetalEncoder {
    fn queue(&self) -> QueueRole {
        self.role
    }

    fn reset(&mut self) -> Result<()> {
        objc2::rc::autoreleasepool(|_| {
            // Read first: a read gives back the queue's ended command buffers, which the next
            // recording may need, and a recording call reads nothing.
            self.shared.read_queue(self.queue);
            if self.pending().is_some() {
                return Err(
                    Rule::Pending.refuse("a reset of an encoder whose submit has not completed")
                );
            }
            self.release();
            self.breach = None;
            self.failure = None;
            self.submitted = None;
            self.scope = Scope::Outside;
            self.buffers.clear();
            self.images.clear();
            self.graphics.clear();
            self.compute.clear();
            self.slots.clear();
            Ok(())
        })
    }

    fn transition_images(&mut self, transitions: &[ImageTransition]) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() || !self.outside("a transition") {
                return;
            }
            // Metal's hazard tracking and the fences order what a transition orders on Vulkan,
            // so nothing reaches the driver; the checks are every backend's.
            for (at, transition) in transitions.iter().enumerate() {
                let Some(object) = self.image(transition.image) else { return };
                let range = transition.range;
                let inside = range.mips > 0
                    && range.layers > 0
                    && range.mip.checked_add(range.mips).is_some_and(|end| end <= object.mips)
                    && range
                        .layer
                        .checked_add(range.layers)
                        .is_some_and(|end| end <= object.layers);
                if !inside {
                    self.fail(
                        Rule::Bounds,
                        "a transition of mips or layers the image does not have",
                    );
                    return;
                }
                let needs = state_usage(transition.to.state);
                if !object.usage.contains(needs) {
                    self.fail(
                        Rule::Usage,
                        format!(
                            "a transition to {:?} of an image without {needs:?}",
                            transition.to.state
                        ),
                    );
                    return;
                }
                let repeats = transitions[..at].iter().any(|earlier| {
                    earlier.image == transition.image && earlier.range.overlaps(range)
                });
                if repeats {
                    self.fail(Rule::State, "a transition call that names a subresource twice");
                    return;
                }
            }
        })
    }

    fn transition_buffers(&mut self, transitions: &[BufferTransition]) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() || !self.outside("a transition") {
                return;
            }
            for (at, transition) in transitions.iter().enumerate() {
                if self.buffer(transition.buffer).is_none() {
                    return;
                }
                if transitions[..at].iter().any(|earlier| earlier.buffer == transition.buffer) {
                    self.fail(Rule::State, "a transition call that names a buffer twice");
                    return;
                }
                self.touch(transition.buffer, false, true);
            }
        })
    }

    fn alias(&mut self, image: ImageHandle) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() || !self.outside("an alias call") {
                return;
            }
            let Some(object) = self.image(image) else { return };
            if !object.placed() {
                self.fail(Rule::Usage, "an alias call of an image not placed in a block");
            }
            // Nothing reaches the driver: every command encoder that uses an image of the block
            // waits for the block's fence and updates it, so the new image's first use follows
            // every use of the images it ends (D158).
        })
    }

    fn copy_buffer(
        &mut self,
        source: BufferHandle,
        destination: BufferHandle,
        regions: &[BufferCopy],
    ) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() || !self.outside("a copy") {
                return;
            }
            let Some(from) = self.buffer_for(source, BufferUsage::COPY_SOURCE) else { return };
            let Some(to) = self.buffer_for(destination, BufferUsage::COPY_DESTINATION) else {
                return;
            };
            if source == destination {
                self.fail(Rule::Usage, "a copy from a buffer to itself");
                return;
            }
            for region in regions {
                if region.size == 0 {
                    self.fail(Rule::Bounds, "a copy region of no bytes");
                    return;
                }
                let ok = self.bounded(range(
                    region.source_offset,
                    region.size,
                    from.size,
                    "a copy's source",
                )) && self.bounded(range(
                    region.destination_offset,
                    region.size,
                    to.size,
                    "a copy's destination",
                ));
                if !ok {
                    return;
                }
            }
            let written: Vec<_> = regions
                .iter()
                .map(|region| (region.destination_offset, region.destination_offset + region.size))
                .collect();
            if overlap(&written) {
                self.fail(Rule::Bounds, "two regions of one copy that write one destination byte");
                return;
            }
            self.touch(destination, true, false);
            if regions.is_empty() {
                return;
            }
            let Some(encoder) = self.blit(&[]) else { return };
            for region in regions {
                // SAFETY: recording outside a pass on this encoder's thread; both buffers are held
                // and each region inside both, the written ones disjoint.
                unsafe {
                    encoder.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                        &from.buffer,
                        usize::try_from(region.source_offset).unwrap_or(usize::MAX),
                        &to.buffer,
                        usize::try_from(region.destination_offset).unwrap_or(usize::MAX),
                        usize::try_from(region.size).unwrap_or(usize::MAX),
                    );
                }
            }
        })
    }

    fn copy_buffer_to_image(
        &mut self,
        source: BufferHandle,
        destination: ImageHandle,
        regions: &[BufferImageCopy],
    ) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() || !self.outside("a copy") {
                return;
            }
            let Some(buffer) = self.buffer_for(source, BufferUsage::COPY_SOURCE) else { return };
            let Some(image) = self.image_for(destination, ImageUsage::COPY_DESTINATION) else {
                return;
            };
            if image.format.is_depth() && !self.draws("a depth image's copy") {
                return;
            }
            if self.image_regions(&buffer, &image, regions).is_none() {
                return;
            }
            let shared = regions.iter().enumerate().any(|(at, one)| {
                regions[at + 1..].iter().any(|other| {
                    (one.mip, one.layer) == (other.mip, other.layer) && meet(one.rect, other.rect)
                })
            });
            if shared {
                self.fail(Rule::Bounds, "two regions of one copy that write one destination texel");
                return;
            }
            if regions.is_empty() {
                return;
            }
            let Some(encoder) = self.blit(&[&image]) else { return };
            let texel = image.format.texel_bytes() as usize;
            for region in regions {
                let (row, size, origin) = copy_shape(region, texel);
                // SAFETY: recording outside a pass; both are held, every region inside both, its
                // rows packed at the format's texel size from an offset that is a multiple of it.
                unsafe {
                    encoder.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    &buffer.buffer,
                    usize::try_from(region.buffer_offset).unwrap_or(usize::MAX),
                    row,
                    row * size.height,
                    size,
                    &image.texture,
                    region.layer as usize,
                    region.mip as usize,
                    origin,
                );
                }
            }
        })
    }

    fn copy_image_to_buffer(
        &mut self,
        source: ImageHandle,
        destination: BufferHandle,
        regions: &[BufferImageCopy],
    ) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() || !self.outside("a copy") {
                return;
            }
            let Some(image) = self.image_for(source, ImageUsage::COPY_SOURCE) else { return };
            if image.format.is_depth() && !self.draws("a depth image's copy") {
                return;
            }
            let Some(buffer) = self.buffer_for(destination, BufferUsage::COPY_DESTINATION) else {
                return;
            };
            let Some(ranges) = self.image_regions(&buffer, &image, regions) else { return };
            if overlap(&ranges) {
                self.fail(Rule::Bounds, "two regions of one copy that write one destination byte");
                return;
            }
            self.touch(destination, true, false);
            if regions.is_empty() {
                return;
            }
            let Some(encoder) = self.blit(&[&image]) else { return };
            let texel = image.format.texel_bytes() as usize;
            for region in regions {
                let (row, size, origin) = copy_shape(region, texel);
                // SAFETY: as `copy_buffer_to_image`'s; the written ranges are disjoint.
                unsafe {
                    encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                    &image.texture,
                    region.layer as usize,
                    region.mip as usize,
                    origin,
                    size,
                    &buffer.buffer,
                    usize::try_from(region.buffer_offset).unwrap_or(usize::MAX),
                    row,
                    row * size.height,
                );
                }
            }
        })
    }

    fn begin_render_pass(&mut self, pass: &RenderPass<'_>) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() || !self.outside("a pass begun") || !self.draws("a render pass") {
                return;
            }
            let limit = self.shared.caps.colour_attachments;
            if pass.colour.len() > limit as usize {
                self.fail(Rule::Usage, format!("a pass of more than {limit} colour attachments"));
                return;
            }
            if pass.colour.is_empty() && pass.depth.is_none() {
                self.fail(Rule::Usage, "a render pass with no attachment");
                return;
            }
            let mut seen = Vec::new();
            let mut extent = None;
            let mut attachments = Vec::with_capacity(pass.colour.len() + 1);
            let mut formats = Vec::with_capacity(pass.colour.len());
            let mut marked = 0;
            let mut clears = false;
            let desc = MTLRenderPassDescriptor::renderPassDescriptor();
            let colours = desc.colorAttachments();
            for (at, attachment) in pass.colour.iter().enumerate() {
                let usage = if attachment.local_read {
                    ImageUsage::COLOUR.union(ImageUsage::INPUT)
                } else {
                    ImageUsage::COLOUR
                };
                let keep = attachment.load == Load::Keep;
                let store = attachment.store == Store::Store;
                clears |= store && matches!(attachment.load, Load::Clear(_));
                let Some(object) = self.attachment(
                    attachment.target,
                    usage,
                    keep || store,
                    &mut seen,
                    &mut extent,
                ) else {
                    return;
                };
                formats.push(object.format);
                if attachment.local_read {
                    marked |= 1 << at;
                }
                // SAFETY: `at` is below the device's eight colour attachments, as checked.
                let colour = unsafe { colours.objectAtIndexedSubscript(at) };
                colour.setTexture(Some(&object.texture));
                colour.setLevel(attachment.target.mip as usize);
                colour.setSlice(attachment.target.layer as usize);
                let (load, clear) = match attachment.load {
                    Load::Clear(value) => {
                        (MTLLoadAction::Clear, clear_colour(object.format, value))
                    }
                    Load::DontCare => {
                        (MTLLoadAction::DontCare, clear_colour(object.format, [0.0; 4]))
                    }
                    Load::Keep => (MTLLoadAction::Load, clear_colour(object.format, [0.0; 4])),
                };
                colour.setLoadAction(load);
                colour.setClearColor(clear);
                colour.setStoreAction(if store {
                    MTLStoreAction::Store
                } else {
                    MTLStoreAction::DontCare
                });
                attachments.push(object);
            }
            let mut depth_format = None;
            if let Some(attachment) = pass.depth {
                let keep = attachment.load == Load::Keep;
                let store = attachment.store == Store::Store;
                clears |= store && matches!(attachment.load, Load::Clear(_));
                let Some(object) = self.attachment(
                    attachment.target,
                    ImageUsage::DEPTH,
                    keep || store,
                    &mut seen,
                    &mut extent,
                ) else {
                    return;
                };
                depth_format = Some(object.format);
                let depth = desc.depthAttachment();
                depth.setTexture(Some(&object.texture));
                depth.setLevel(attachment.target.mip as usize);
                depth.setSlice(attachment.target.layer as usize);
                let (load, clear) = match attachment.load {
                    Load::Clear(value) => (MTLLoadAction::Clear, f64::from(value)),
                    Load::DontCare => (MTLLoadAction::DontCare, 1.0),
                    Load::Keep => (MTLLoadAction::Load, 1.0),
                };
                depth.setLoadAction(load);
                depth.setClearDepth(clear);
                depth.setStoreAction(if store {
                    MTLStoreAction::Store
                } else {
                    MTLStoreAction::DontCare
                });
                attachments.push(object);
            }
            let Some((slots, buffers)) = self.reach(&pass.reach) else { return };
            let Some(extent) = extent else { return };
            let residency = Residency {
                blocks: self.blocks(&attachments, &slots),
                declared: self.declared_buffers(&pass.reach),
            };
            // Ends a run of copies: the pass's commands follow them on the command buffer.
            self.close();
            self.push = [0; PUSH_BYTES_MAX as usize];
            self.scope = Scope::Render(Box::new(RenderScope {
                extent,
                formats,
                depth: depth_format,
                marked,
                slots,
                buffers,
                pipeline: None,
                index: None,
                desc: Owned::new(desc),
                clears,
                residency,
                viewport: MTLViewport {
                    originX: 0.0,
                    originY: 0.0,
                    width: f64::from(extent.width),
                    height: f64::from(extent.height),
                    znear: 0.0,
                    zfar: 1.0,
                },
                scissor: MTLScissorRect {
                    x: 0,
                    y: 0,
                    width: extent.width as usize,
                    height: extent.height as usize,
                },
                given: Given::default(),
            }));
        })
    }

    fn begin_compute_pass(&mut self, pass: &ComputePass<'_>) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() || !self.outside("a pass begun") {
                return;
            }
            let Some((slots, buffers)) = self.reach(&pass.reach) else { return };
            let residency = Residency {
                blocks: self.blocks(&[], &slots),
                declared: self.declared_buffers(&pass.reach),
            };
            self.close();
            self.push = [0; PUSH_BYTES_MAX as usize];
            self.scope = Scope::Compute(ComputeScope {
                slots,
                buffers,
                pipeline: None,
                residency,
                given: Given::default(),
            });
        })
    }

    fn end_pass(&mut self) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() {
                return;
            }
            if matches!(self.scope, Scope::Outside) {
                self.fail(Rule::Encoding, "a pass ended with none open");
                return;
            }
            if matches!(&self.scope, Scope::Render(pass) if pass.clears) {
                // A failure to make it is kept for the submit.
                let _ = self.render_encoder();
            }
            self.close();
            self.scope = Scope::Outside;
        })
    }

    fn set_viewport(&mut self, viewport: Viewport) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() {
                return;
            }
            if !matches!(self.scope, Scope::Render(_)) {
                self.fail(Rule::Encoding, "a viewport set outside a render pass");
                return;
            }
            let caps = &self.shared.caps;
            let Viewport { x, y, width, height, near, far } = viewport;
            let fields = [x, y, width, height, near, far];
            let (low, high) =
                (f64::from(caps.viewport_bounds[0]), f64::from(caps.viewport_bounds[1]));
            let ok = fields.iter().all(|field| field.is_finite())
                && width > 0.0
                && height > 0.0
                && f64::from(width) <= f64::from(caps.viewport_extent[0])
                && f64::from(height) <= f64::from(caps.viewport_extent[1])
                && f64::from(x) >= low
                && f64::from(y) >= low
                && f64::from(x) + f64::from(width) <= high
                && f64::from(y) + f64::from(height) <= high
                && (0.0..=1.0).contains(&near)
                && (0.0..=1.0).contains(&far);
            if !ok {
                self.fail(Rule::Bounds, format!("a viewport outside its rules: {viewport:?}"));
                return;
            }
            if let Scope::Render(pass) = &mut self.scope {
                // Metal's clip space and framebuffer are the contract's: no flip.
                pass.viewport = MTLViewport {
                    originX: f64::from(x),
                    originY: f64::from(y),
                    width: f64::from(width),
                    height: f64::from(height),
                    znear: f64::from(near),
                    zfar: f64::from(far),
                };
                pass.given.viewport = false;
            }
        })
    }

    fn set_scissor(&mut self, scissor: Rect) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() {
                return;
            }
            let Scope::Render(pass) = &mut self.scope else {
                self.fail(Rule::Encoding, "a scissor set outside a render pass");
                return;
            };
            let extent = pass.extent;
            let inside =
                scissor.x.checked_add(scissor.extent.width).is_some_and(|end| end <= extent.width)
                    && scissor
                        .y
                        .checked_add(scissor.extent.height)
                        .is_some_and(|end| end <= extent.height);
            if !inside {
                self.fail(Rule::Bounds, "a scissor outside the attachments");
                return;
            }
            pass.scissor = MTLScissorRect {
                x: scissor.x as usize,
                y: scissor.y as usize,
                width: scissor.extent.width as usize,
                height: scissor.extent.height as usize,
            };
            pass.given.scissor = false;
        })
    }

    fn bind_graphics_pipeline(&mut self, pipeline: GraphicsPipelineHandle) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() {
                return;
            }
            if !matches!(self.scope, Scope::Render(_)) {
                self.fail(Rule::Encoding, "a graphics pipeline bound outside a render pass");
                return;
            }
            let object = match self.graphics.get(&pipeline) {
                Some(object) => Arc::clone(object),
                None => {
                    let Some(object) = self.shared.graphics.resolve(pipeline) else {
                        self.fail(
                            Rule::Destroyed,
                            "a graphics pipeline that is destroyed or of another device",
                        );
                        return;
                    };
                    self.graphics.insert(pipeline, Arc::clone(&object));
                    object
                }
            };
            let Scope::Render(pass) = &mut self.scope else { return };
            if object.colour != pass.formats || object.depth != pass.depth {
                self.fail(Rule::Usage, "a pipeline of other formats than its pass's attachments");
                return;
            }
            pass.pipeline = Some(object);
            pass.given.pipeline = false;
        })
    }

    fn bind_compute_pipeline(&mut self, pipeline: ComputePipelineHandle) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() {
                return;
            }
            if !matches!(self.scope, Scope::Compute(_)) {
                self.fail(Rule::Encoding, "a compute pipeline bound outside a compute pass");
                return;
            }
            let object = match self.compute.get(&pipeline) {
                Some(object) => Arc::clone(object),
                None => {
                    let Some(object) = self.shared.compute.resolve(pipeline) else {
                        self.fail(
                            Rule::Destroyed,
                            "a compute pipeline that is destroyed or of another device",
                        );
                        return;
                    };
                    self.compute.insert(pipeline, Arc::clone(&object));
                    object
                }
            };
            if let Scope::Compute(pass) = &mut self.scope {
                pass.pipeline = Some(object);
                pass.given.pipeline = false;
            }
        })
    }

    fn bind_index_buffer(&mut self, buffer: BufferHandle, offset: u64) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() {
                return;
            }
            if !matches!(self.scope, Scope::Render(_)) {
                self.fail(Rule::Encoding, "an index buffer bound outside a render pass");
                return;
            }
            let Some(object) = self.buffer_for(buffer, BufferUsage::INDEX) else { return };
            if !offset.is_multiple_of(4) || offset >= object.size {
                self.fail(
                    Rule::Bounds,
                    format!("an index buffer bound at {offset}, unaligned or outside"),
                );
                return;
            }
            // Metal binds no index buffer: each indexed draw names it.
            if let Scope::Render(pass) = &mut self.scope {
                pass.index = Some((object, offset));
            }
        })
    }

    fn push_bytes(&mut self, offset: u32, bytes: &[u8]) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() {
                return;
            }
            if self.declared().is_none() {
                self.fail(Rule::Encoding, "a push outside a pass");
                return;
            }
            self.push(offset, bytes);
        })
    }

    fn push_address(&mut self, offset: u32, buffer: BufferHandle, byte_offset: u64) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() {
                return;
            }
            let Some(declared) = self.declared().map(|(_, buffers)| buffers.contains(&buffer))
            else {
                self.fail(Rule::Encoding, "a push outside a pass");
                return;
            };
            let Some(object) = self.buffer(buffer) else { return };
            if !declared {
                self.fail(Rule::Undeclared, "an address of a buffer the pass did not declare");
                return;
            }
            if byte_offset >= object.size {
                self.fail(Rule::Bounds, "an address past the end of its buffer");
                return;
            }
            self.push(offset, &(object.address + byte_offset).to_le_bytes());
        })
    }

    fn push_slot(&mut self, offset: u32, slot: HeapSlot) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() {
                return;
            }
            let Some(declared) = self
                .declared()
                .map(|(slots, _)| slots.iter().any(|(declared, _)| *declared == slot))
            else {
                self.fail(Rule::Encoding, "a push outside a pass");
                return;
            };
            if !declared {
                self.fail(
                    Rule::Undeclared,
                    format!("slot {} pushed and not declared by the pass", slot.0),
                );
                return;
            }
            self.push(offset, &slot.0.to_le_bytes());
        })
    }

    fn local_read(&mut self) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() {
                return;
            }
            if !matches!(self.scope, Scope::Render(_)) {
                self.fail(Rule::Encoding, "a local read outside a render pass");
            }
            // Framebuffer fetch reads what the draws before it wrote to the pixel, in their
            // order: nothing reaches the driver.
        })
    }

    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() || vertices.is_empty() || instances.is_empty() {
                return;
            }
            let Some(encoder) = self.draw_checks(false) else { return };
            // SAFETY: recording inside a render pass with a pipeline of its formats bound.
            unsafe {
                encoder.drawPrimitives_vertexStart_vertexCount_instanceCount_baseInstance(
                    MTLPrimitiveType::Triangle,
                    vertices.start as usize,
                    vertices.len(),
                    instances.len(),
                    instances.start as usize,
                );
            }
        })
    }

    fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() || indices.is_empty() || instances.is_empty() {
                return;
            }
            if let Scope::Render(pass) = &self.scope
                && let Some((object, offset)) = &pass.index
                && offset + u64::from(indices.end) * 4 > object.size
            {
                self.fail(Rule::Bounds, "an indexed draw that reads past its index buffer");
                return;
            }
            let Some(encoder) = self.draw_checks(true) else { return };
            let Scope::Render(pass) = &self.scope else { return };
            let Some((index, offset)) = &pass.index else { return };
            let at = offset + u64::from(indices.start) * 4;
            // SAFETY: as `draw`'s, with an index buffer whose indices read are inside it, at an
            // offset that is a multiple of four.
            unsafe {
                encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset_instanceCount_baseVertex_baseInstance(
                MTLPrimitiveType::Triangle,
                indices.len(),
                MTLIndexType::UInt32,
                &index.buffer,
                usize::try_from(at).unwrap_or(usize::MAX),
                instances.len(),
                base_vertex as isize,
                instances.start as usize,
            );
            }
        })
    }

    fn draw_indexed_indirect(
        &mut self,
        arguments: BufferHandle,
        offset: u64,
        count: u32,
        stride: u32,
    ) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() || count == 0 {
                return;
            }
            if count > 1 && !self.shared.caps.multi_draw_indirect {
                self.fail(Rule::Capability, "a count above one with no multi_draw_indirect");
                return;
            }
            if !matches!(self.scope, Scope::Render(_)) {
                self.fail(Rule::Encoding, "a draw outside a render pass");
                return;
            }
            let Some(object) = self.buffer_for(arguments, BufferUsage::INDIRECT) else { return };
            if !self.records_inside(offset, count, stride, count > 1, object.size) {
                return;
            }
            let Some(encoder) = self.draw_checks(true) else { return };
            let Scope::Render(pass) = &self.scope else { return };
            let Some((index, index_offset)) = &pass.index else { return };
            // `MTLDrawIndexedPrimitivesIndirectArguments` is the contract's record of 20 bytes,
            // its first index counted from the index buffer's offset given here.
            // SAFETY: as `draw_indexed`'s; the record is inside the buffer at an offset that is a
            // multiple of four, and the device reports no `multi_draw_indirect`, so it is one.
            unsafe {
                encoder.drawIndexedPrimitives_indexType_indexBuffer_indexBufferOffset_indirectBuffer_indirectBufferOffset(
                MTLPrimitiveType::Triangle,
                MTLIndexType::UInt32,
                &index.buffer,
                usize::try_from(*index_offset).unwrap_or(usize::MAX),
                &object.buffer,
                usize::try_from(offset).unwrap_or(usize::MAX),
            );
            }
        })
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
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() {
                return;
            }
            // The device reports no `indirect_count`: Metal has no draw that reads its count.
            let _ = (arguments, offset, count, count_offset, max_count, stride);
            self.fail(Rule::Capability, "an indirect count draw with no indirect_count");
        })
    }

    fn dispatch(&mut self, groups: [u32; 3]) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() || groups.contains(&0) {
                return;
            }
            let limit = self.shared.caps.compute_groups;
            if beyond(groups, limit) {
                self.fail(
                    Rule::Bounds,
                    format!("a dispatch of {groups:?} groups, above {limit:?}"),
                );
                return;
            }
            let Some((encoder, workgroup)) = self.dispatch_checks() else { return };
            let [x, y, z] = groups;
            // Each count within the device's limit, as checked; the workgroup is the pipeline's,
            // within its `maxTotalThreadsPerThreadgroup` (`pipeline::compute`).
            encoder.dispatchThreadgroups_threadsPerThreadgroup(
                MTLSize { width: x as usize, height: y as usize, depth: z as usize },
                workgroup,
            );
        })
    }

    fn dispatch_indirect(&mut self, arguments: BufferHandle, offset: u64) {
        objc2::rc::autoreleasepool(|_| {
            if !self.recording() {
                return;
            }
            if !matches!(self.scope, Scope::Compute(_)) {
                self.fail(Rule::Encoding, "a dispatch outside a compute pass");
                return;
            }
            let Some(object) = self.buffer_for(arguments, BufferUsage::INDIRECT) else { return };
            if !offset.is_multiple_of(4)
                || !self.bounded(range(offset, 12, object.size, "a dispatch's counts"))
            {
                self.fail(Rule::Bounds, "a dispatch's counts unaligned or outside their buffer");
                return;
            }
            let Some((encoder, workgroup)) = self.dispatch_checks() else { return };
            // SAFETY: as `dispatch`'s; the counts are inside the buffer at an offset that is a
            // multiple of four. What they hold is the second residual (`SAFETY.md`).
            unsafe {
                encoder
                .dispatchThreadgroupsWithIndirectBuffer_indirectBufferOffset_threadsPerThreadgroup(
                    &object.buffer,
                    usize::try_from(offset).unwrap_or(usize::MAX),
                    workgroup,
                );
            }
        })
    }
}

/// The usage a pass declares a buffer with.
fn usage(write: bool) -> MTLResourceUsage {
    if write { MTLResourceUsage::Read | MTLResourceUsage::Write } else { MTLResourceUsage::Read }
}

/// A clear value as Metal takes it. An integer format's is the bits of the value given, as
/// Vulkan reads its clear union.
fn clear_colour(format: Format, value: [f32; 4]) -> MTLClearColor {
    let channel = |at: usize| {
        if format == Format::R32Uint {
            f64::from(value[at].to_bits())
        } else {
            f64::from(value[at])
        }
    };
    MTLClearColor { red: channel(0), green: channel(1), blue: channel(2), alpha: channel(3) }
}

/// A copy region's row pitch, size and origin as Metal takes them: rows packed at the
/// format's texel size.
fn copy_shape(region: &BufferImageCopy, texel: usize) -> (usize, MTLSize, MTLOrigin) {
    let rect = region.rect;
    let row = rect.extent.width as usize * texel;
    let size = MTLSize {
        width: rect.extent.width as usize,
        height: rect.extent.height as usize,
        depth: 1,
    };
    let origin = MTLOrigin { x: rect.x as usize, y: rect.y as usize, z: 0 };
    (row, size, origin)
}

/// The usage an image needs for a transition to `state`, as every backend checks it.
const fn state_usage(state: ImageState) -> ImageUsage {
    match state {
        ImageState::Undefined | ImageState::Present => ImageUsage::EMPTY,
        ImageState::ColourAttachment => ImageUsage::COLOUR,
        ImageState::LocalRead => ImageUsage::COLOUR.union(ImageUsage::INPUT),
        ImageState::DepthAttachment => ImageUsage::DEPTH,
        ImageState::SampledRead => ImageUsage::SAMPLED,
        ImageState::CopySource => ImageUsage::COPY_SOURCE,
        ImageState::CopyDestination => ImageUsage::COPY_DESTINATION,
    }
}

/// A byte range of a buffer: its start and the end past it.
type Span = (u64, u64);

/// Whether two of `ranges` share a byte.
fn overlap(ranges: &[Span]) -> bool {
    let mut sorted = ranges.to_vec();
    sorted.sort_unstable();
    sorted.windows(2).any(|pair| pair[1].0 < pair[0].1)
}

/// Whether two rectangles, each inside its mip, share a texel.
fn meet(one: Rect, other: Rect) -> bool {
    one.x < other.x + other.extent.width
        && other.x < one.x + one.extent.width
        && one.y < other.y + other.extent.height
        && other.y < one.y + one.extent.height
}

/// A breach found by a check of what a pass holds.
type Breach = (Rule, String);

/// Refuses a draw or dispatch in a pass that declares an empty slot.
fn empty_slot(slots: &[SlotDecl], what: &str) -> core::result::Result<(), Breach> {
    match slots.iter().find(|(_, image)| image.is_none()) {
        Some((slot, _)) => Err((
            Rule::HeapLayout,
            format!("{what} in a pass that declares slot {}, empty", slot.0),
        )),
        None => Ok(()),
    }
}

/// The checks a draw makes of its render pass. A draw that reads an input attachment its
/// pass did not mark is refused here as well as on null: framebuffer fetch would read an
/// attachment the pass did not mark, in a state the caller did not set.
fn draw_checks(pass: &RenderScope, indexed: bool) -> core::result::Result<(), Breach> {
    let Some(pipeline) = &pass.pipeline else {
        return Err((Rule::Encoding, "a draw with no graphics pipeline bound".to_owned()));
    };
    if indexed && pass.index.is_none() {
        return Err((Rule::Encoding, "an indexed draw with no index buffer bound".to_owned()));
    }
    empty_slot(&pass.slots, "a draw")?;
    let unmarked = pipeline.inputs & !pass.marked;
    if unmarked != 0 {
        return Err((
            Rule::LocalMap,
            format!(
                "a draw that reads input {}, with no attachment of its index marked for the local read",
                unmarked.trailing_zeros()
            ),
        ));
    }
    Ok(())
}

/// Whether a dispatch of `groups` exceeds the device's `limit` in a dimension. A count at
/// the limit is taken.
fn beyond(groups: [u32; 3], limit: [u32; 3]) -> bool {
    (0..3).any(|at| groups[at] > limit[at])
}

#[cfg(test)]
mod tests {
    use lactose_rhi_api::{BufferImageCopy, Extent, Format, Rect};

    use super::{beyond, clear_colour, copy_shape, meet, overlap};

    #[test]
    fn a_dispatch_at_the_limit_is_taken_and_one_past_it_is_not() {
        let limit = crate::raw::COMPUTE_GROUPS;
        assert!(!beyond(limit, limit));
        assert!(beyond([limit[0] + 1, 1, 1], limit));
        assert!(beyond([1, 1, limit[2] + 1], limit));
    }

    #[test]
    fn an_integer_clear_is_the_bits_of_its_value() {
        let clear = clear_colour(Format::R32Uint, [f32::from_bits(7), 0.0, 0.0, 0.0]);
        assert_eq!(clear.red, 7.0);
        let clear = clear_colour(Format::Rgba8Unorm, [0.5, 0.0, 0.0, 1.0]);
        assert_eq!(clear.red, 0.5);
    }

    #[test]
    fn a_copy_packs_its_rows_at_the_texel() {
        let region = BufferImageCopy {
            buffer_offset: 16,
            mip: 1,
            layer: 2,
            rect: Rect { x: 3, y: 4, extent: Extent { width: 5, height: 6 } },
        };
        let (row, size, origin) = copy_shape(&region, 4);
        assert_eq!(row, 20);
        assert_eq!((size.width, size.height, size.depth), (5, 6, 1));
        assert_eq!((origin.x, origin.y, origin.z), (3, 4, 0));
    }

    #[test]
    fn overlaps_and_meetings_are_found() {
        assert!(overlap(&[(0, 4), (3, 8)]));
        assert!(!overlap(&[(0, 4), (4, 8)]));
        let rect = |x, y| Rect { x, y, extent: Extent { width: 2, height: 2 } };
        assert!(meet(rect(0, 0), rect(1, 1)));
        assert!(!meet(rect(0, 0), rect(2, 0)));
    }
}
