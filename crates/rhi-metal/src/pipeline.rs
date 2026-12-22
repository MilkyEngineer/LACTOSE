//! Pipelines: the checks a cooked MSL or Metal library stage passes before the driver sees
//! it, and the pipeline state the driver makes from it or finds in the pipeline cache.
//!
//! A stage's library is made from MSL 3.1 source or from a Metal library's bytes, and its
//! entry is always specialised, so every function constant the caller gives reaches the
//! driver with the type the cooked shader declares.

use core::ffi::c_void;
use core::ptr::NonNull;
use std::time::Instant;

use lactose_core::{Error, ErrorKind, Result};
use lactose_rhi_api::{
    Capabilities, ComputePipelineDesc, ConstantValue, GraphicsPipelineDesc, HeapArrayKind,
    PipelineStats, Rule, ShaderStage, ShaderTarget, StageDesc, WriteMask, check_varyings,
};
use objc2::msg_send_id;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_foundation::{NSArray, NSError, NSString};
use objc2_metal::{
    MTLBinaryArchive, MTLBinding, MTLBindingType, MTLColorWriteMask, MTLCompileOptions,
    MTLComputePipelineDescriptor, MTLComputePipelineReflection, MTLComputePipelineState,
    MTLDataType, MTLDepthStencilDescriptor, MTLDevice, MTLFunction, MTLFunctionConstantValues,
    MTLFunctionType, MTLLanguageVersion, MTLLibrary, MTLPipelineOption, MTLPixelFormat,
    MTLRenderPipelineDescriptor, MTLRenderPipelineReflection, MTLRenderPipelineState,
};

use crate::archive::{BinaryArchive, Cache, Descriptor, Made, Stages};
use crate::convert;
use crate::device::{ComputeObj, GraphicsObj, Shared};
use crate::raw::{Device, Mtl, Owned, none, refused};

// libdispatch, in libSystem, which every process links: the one way to hand Metal a
// library's bytes (`newLibraryWithData:error:` takes a `dispatch_data_t`).
unsafe extern "C" {
    fn dispatch_data_create(
        buffer: *const c_void,
        size: usize,
        queue: *mut c_void,
        destructor: *mut c_void,
    ) -> *mut c_void;
    fn dispatch_release(object: *mut c_void);
}

/// The buffer index of the push-constant block in every stage of a cooked shader, and of the
/// heap's argument buffer.
pub(crate) const PUSH_INDEX: usize = 0;
pub(crate) const HEAP_INDEX: usize = 1;

/// Which of the push-constant block and the heap a stage's code reads, as the pipeline's
/// reflection reports its bindings. A draw or dispatch binds those alone: Metal API
/// validation reports a binding that no draw or dispatch of its command encoder reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Reads {
    pub(crate) push: bool,
    pub(crate) heap: bool,
}

impl Reads {
    /// A stage that reads neither: the fragment stage of a pipeline that has none.
    pub(crate) const NONE: Self = Self { push: false, heap: false };
    /// What a stage is taken to read where the driver gave no reflection: both, as an unread
    /// binding is a warning and an unbound read is not defined.
    const BOTH: Self = Self { push: true, heap: true };

    fn of(bindings: &NSArray<ProtocolObject<dyn MTLBinding>>) -> Self {
        let mut reads = Self::NONE;
        for binding in bindings.to_vec() {
            // SAFETY: getters of a binding the reflection's array holds alive.
            let (kind, index, used) =
                unsafe { (binding.r#type(), binding.index(), binding.isUsed()) };
            if kind == MTLBindingType::Buffer && used {
                reads.push |= index == PUSH_INDEX;
                reads.heap |= index == HEAP_INDEX;
            }
        }
        reads
    }
}

/// Adds a creation to the counts, with its stages found in the archive and not.
pub(crate) fn count(stats: &mut PipelineStats, start: Instant, stages: Stages) {
    stats.pipelines += 1;
    stats.stage_hits += stages.hits;
    stats.stage_misses += stages.misses;
    stats.creation += start.elapsed();
}

/// The options of a creation: always the reflection's bindings, and where it is to `find` its
/// pipeline in the archive its descriptor names, a failure where that lacks it, which Metal
/// would otherwise compile without a word.
fn options(find: bool) -> MTLPipelineOption {
    if find {
        MTLPipelineOption(
            MTLPipelineOption::ArgumentInfo.0 | MTLPipelineOption::FailOnBinaryArchiveMiss.0,
        )
    } else {
        MTLPipelineOption::ArgumentInfo
    }
}

/// `archive` as a pipeline's descriptor names the archives it looks in.
fn archives(archive: Option<&BinaryArchive>) -> Option<Retained<NSArray<BinaryArchive>>> {
    archive.map(|archive| NSArray::from_slice(&[archive]))
}

impl Descriptor for Owned<MTLRenderPipelineDescriptor> {
    fn look_in(&self, archive: Option<&BinaryArchive>) {
        self.setBinaryArchives(archives(archive).as_deref());
    }

    fn add_to(&self, archive: &BinaryArchive) -> Made<()> {
        archive.addRenderPipelineFunctionsWithDescriptor_error(self)
    }
}

impl Descriptor for Owned<MTLComputePipelineDescriptor> {
    fn look_in(&self, archive: Option<&BinaryArchive>) {
        self.setBinaryArchives(archives(archive).as_deref());
    }

    fn add_to(&self, archive: &BinaryArchive) -> Made<()> {
        archive.addComputePipelineFunctionsWithDescriptor_error(self)
    }
}

fn invalid(what: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidData, what.into())
}

type Function = ProtocolObject<dyn MTLFunction>;

/// Checks a stage against the contract and the device, and returns its constants' values as
/// Metal takes them. The cooked format's own rules come first
/// ([`CookedShader::check`](lactose_rhi_api::CookedShader::check)): nothing of a stage that
/// breaks them reaches the driver.
fn stage(
    caps: &Capabilities,
    desc: &StageDesc<'_>,
    place: ShaderStage,
) -> Result<Retained<MTLFunctionConstantValues>> {
    let shader = desc.shader;
    if !matches!(shader.target, ShaderTarget::Msl | ShaderTarget::MetalLibrary) {
        return Err(Error::new(
            ErrorKind::Unsupported,
            format!("a shader for {:?}: Metal takes MSL or a Metal library", shader.target),
        ));
    }
    if shader.stage != place {
        return Err(invalid(format!("a {:?} shader as the {place:?} stage", shader.stage)));
    }
    shader.check()?;
    let values = MTLFunctionConstantValues::new();
    for (at, constant) in desc.constants.iter().enumerate() {
        let Some(slot) = shader.constants.iter().find(|slot| slot.id == constant.id) else {
            return Err(invalid(format!("a constant {} the shader does not declare", constant.id)));
        };
        if constant.value.ty() != slot.ty {
            return Err(invalid(format!(
                "a constant {} given a value of {:?}, declared {:?}",
                constant.id, constant.value, slot.ty
            )));
        }
        if desc.constants[..at].iter().any(|other| other.id == constant.id) {
            return Err(invalid(format!("a constant {} given twice", constant.id)));
        }
        let (bytes, ty) = specialisation(constant.value);
        let value = NonNull::from(&bytes).cast::<c_void>();
        // SAFETY: `value` points at a value of `ty`'s size (a `bool` one byte, the others
        // four), which Metal copies during the call.
        unsafe { values.setConstantValue_type_atIndex(value, ty, constant.id as usize) };
    }
    if let Some(heap) = &shader.heap {
        for array in &heap.arrays {
            let capacity = match array.kind {
                HeapArrayKind::SampledImage2d => caps.heap_slots,
                HeapArrayKind::Sampler => caps.samplers,
            };
            if array.capacity != capacity {
                return Err(invalid(format!(
                    "a heap array of {:?} for {} entries; the device's holds {capacity}",
                    array.kind, array.capacity
                )));
            }
        }
    }
    Ok(values)
}

/// Makes a checked stage's library and its entry, specialised by `values`.
fn function(
    device: &Device,
    desc: &StageDesc<'_>,
    values: &MTLFunctionConstantValues,
    place: ShaderStage,
) -> Result<Retained<Function>> {
    let shader = desc.shader;
    let library = library(device, shader.target, &shader.code)?;
    let name = NSString::from_str(&shader.entry);
    let function = library
        .newFunctionWithName_constantValues_error(&name, values)
        .map_err(|e| refused("newFunctionWithName:constantValues:error:", &e))?;
    let kind = match place {
        ShaderStage::Vertex => MTLFunctionType::Vertex,
        ShaderStage::Fragment => MTLFunctionType::Fragment,
        ShaderStage::Compute => MTLFunctionType::Kernel,
    };
    if function.functionType() != kind {
        return Err(invalid(format!(
            "a {place:?} stage whose library's `{}` is of another stage",
            shader.entry
        )));
    }
    Ok(function)
}

/// A constant's bytes as Metal takes them, and its data type: a `Bool` one byte.
fn specialisation(value: ConstantValue) -> ([u8; 4], MTLDataType) {
    match value {
        ConstantValue::Bool(value) => ([u8::from(value), 0, 0, 0], MTLDataType::Bool),
        ConstantValue::Int(value) => (value.to_le_bytes(), MTLDataType::Int),
        ConstantValue::Uint(value) => (value.to_le_bytes(), MTLDataType::UInt),
        ConstantValue::Float(value) => (value.to_le_bytes(), MTLDataType::Float),
    }
}

/// The first bytes of a Metal library, the `metallib` container `xcrun metallib` writes.
const METAL_LIBRARY_MAGIC: &[u8] = b"MTLB";

/// Makes the library of a stage's code: MSL source compiled as MSL 3.1, or a Metal library's
/// bytes.
fn library(
    device: &Device,
    target: ShaderTarget,
    code: &[u8],
) -> Result<Retained<ProtocolObject<dyn MTLLibrary>>> {
    if target == ShaderTarget::Msl {
        let source =
            core::str::from_utf8(code).map_err(|_| invalid("MSL source that is not UTF-8"))?;
        let options = MTLCompileOptions::new();
        options.setLanguageVersion(MTLLanguageVersion::MTLLanguageVersion3_1);
        return device
            .newLibraryWithSource_options_error(&NSString::from_str(source), Some(&options))
            .map_err(|e| refused("newLibraryWithSource:options:error:", &e));
    }
    // A Metal library starts with its magic. Bytes that do not are no library, refused here,
    // where Metal's loader would read them as one; the version in the header after the magic
    // is Metal's loader's to check.
    if !code.starts_with(METAL_LIBRARY_MAGIC) {
        return Err(invalid("a Metal library that does not start with `MTLB`"));
    }
    // SAFETY: the bytes are live for the call; a null queue and destructor ask libdispatch
    // to copy them, so the object owns its own copy.
    let data = unsafe {
        dispatch_data_create(
            code.as_ptr().cast(),
            code.len(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        )
    };
    let Some(data) = NonNull::new(data) else {
        return Err(none("dispatch_data_create"));
    };
    // SAFETY: `newLibraryWithData:error:` takes a `dispatch_data_t`, an object; the data is
    // live through the call, and the library returned is +1, as `new` names it.
    let made: core::result::Result<Retained<ProtocolObject<dyn MTLLibrary>>, Retained<NSError>> = unsafe {
        let object: &AnyObject = data.cast::<AnyObject>().as_ref();
        msg_send_id![device, newLibraryWithData: object, error: _]
    };
    // SAFETY: the one count `dispatch_data_create` returned, given up once.
    unsafe { dispatch_release(data.as_ptr()) };
    made.map_err(|e| refused("newLibraryWithData:error:", &e))
}

/// The write mask as Metal's, whose bits are red, green, blue, alpha from the highest.
fn write_mask(mask: WriteMask) -> MTLColorWriteMask {
    let mut out = MTLColorWriteMask::None;
    for (bit, channel) in [
        (WriteMask::RED, MTLColorWriteMask::Red),
        (WriteMask::GREEN, MTLColorWriteMask::Green),
        (WriteMask::BLUE, MTLColorWriteMask::Blue),
        (WriteMask::ALPHA, MTLColorWriteMask::Alpha),
    ] {
        if mask.0 & bit.0 != 0 {
            out |= channel;
        }
    }
    out
}

/// The descriptor of a checked graphics pipeline. Only what is returned uses it after: what
/// Metal autoreleased as it was filled is let go before this returns.
fn render_descriptor(
    desc: &GraphicsPipelineDesc<'_>,
    vertex: &Function,
    fragment: Option<&Function>,
    depth: Option<MTLPixelFormat>,
) -> Owned<MTLRenderPipelineDescriptor> {
    autoreleasepool(|_| {
        let made = MTLRenderPipelineDescriptor::new();
        made.setLabel(Some(&NSString::from_str(desc.label)));
        made.setVertexFunction(Some(vertex));
        made.setFragmentFunction(fragment);
        let attachments = made.colorAttachments();
        for (at, target) in desc.colour.iter().enumerate() {
            // SAFETY: `at` is below the device's colour attachments, which `graphics` checked.
            let attachment = unsafe { attachments.objectAtIndexedSubscript(at) };
            if let Some(format) = convert::format(target.format) {
                attachment.setPixelFormat(format);
            }
            attachment.setWriteMask(write_mask(target.write_mask));
        }
        if let Some(format) = depth {
            made.setDepthAttachmentPixelFormat(format);
        }
        Owned::new(made)
    })
}

/// Checks a graphics pipeline's description and makes it, with what the pipeline cache said
/// of its stages.
pub(crate) fn graphics(
    shared: &Shared,
    desc: &GraphicsPipelineDesc<'_>,
) -> Result<(GraphicsObj, Stages)> {
    let caps = &shared.caps;
    let device = &*shared.device;
    let vertex_values = stage(caps, &desc.vertex, ShaderStage::Vertex)?;
    let fragment_values = desc
        .fragment
        .as_ref()
        .map(|fragment| stage(caps, fragment, ShaderStage::Fragment))
        .transpose()?;
    if let Some(fragment) = &desc.fragment {
        check_varyings(desc.vertex.shader, fragment.shader)?;
    }
    let (inputs, outputs) =
        desc.fragment.map_or((0, 0), |fragment| (fragment.shader.inputs, fragment.shader.outputs));
    if desc.colour.len() > caps.colour_attachments as usize {
        return Err(Rule::Usage.refuse(format!(
            "a pipeline of {} colour targets, past the {} the device reports",
            desc.colour.len(),
            caps.colour_attachments
        )));
    }
    for (at, target) in desc.colour.iter().enumerate() {
        if target.format.is_depth() {
            return Err(invalid(format!("colour target {at} of a depth format")));
        }
        if convert::format(target.format).is_none() {
            return Err(Error::new(
                ErrorKind::Unsupported,
                format!("colour target {at} of {:?}", target.format),
            ));
        }
        if target.write_mask.0 & !WriteMask::ALL.0 != 0 {
            return Err(invalid(format!(
                "colour target {at} with a write mask of bits past alpha"
            )));
        }
        if target.write_mask == WriteMask::NONE {
            continue;
        }
        let bit = 1u32.checked_shl(at as u32).unwrap_or(0);
        if outputs & bit == 0 || inputs & bit != 0 {
            return Err(invalid(format!(
                "colour target {at} written, which the fragment stage does not write or reads as an input"
            )));
        }
    }
    let depth_format = match &desc.depth {
        Some(depth) if !depth.format.is_depth() => {
            return Err(invalid("a depth target of a format that is not a depth format"));
        }
        Some(depth) => Some(
            convert::format(depth.format)
                .ok_or_else(|| Error::new(ErrorKind::Unsupported, "a depth target's format"))?,
        ),
        None => None,
    };
    let vertex = function(device, &desc.vertex, &vertex_values, ShaderStage::Vertex)?;
    let fragment = match (&desc.fragment, &fragment_values) {
        (Some(fragment), Some(values)) => {
            Some(function(device, fragment, values, ShaderStage::Fragment)?)
        }
        _ => None,
    };
    let descriptor = render_descriptor(desc, &vertex, fragment.as_deref(), depth_format);
    // The binding leaves out the calls that return a reflection. The reflection is
    // autoreleased, retained by the call's writeback before the pool ends.
    let make = |descriptor: &Owned<MTLRenderPipelineDescriptor>, find| {
        let mut reflection: Option<Retained<MTLRenderPipelineReflection>> = None;
        let state: Made<Retained<ProtocolObject<dyn MTLRenderPipelineState>>> = autoreleasepool(
            |_| {
                // SAFETY: the selector's arguments are a descriptor, the options, a pointer to an
                // object pointer the call writes and the error's; the state returned is +1, as
                // `new` names it.
                unsafe {
                    msg_send_id![device, newRenderPipelineStateWithDescriptor: &**descriptor, options: options(find), reflection: &mut reflection, error: _]
                }
            },
        );
        state.map(|state| (state, reflection))
    };
    let (state, stages) =
        shared.cache.pipeline(1 + u64::from(fragment.is_some()), descriptor, make);
    let (state, reflection) = state.map_err(|e| {
        refused("newRenderPipelineStateWithDescriptor:options:reflection:error:", &e)
    })?;
    let reads = match &reflection {
        // SAFETY: getters of the reflection the call returned.
        Some(reflection) => unsafe {
            [
                Reads::of(&reflection.vertexBindings()),
                if fragment.is_some() {
                    Reads::of(&reflection.fragmentBindings())
                } else {
                    Reads::NONE
                },
            ]
        },
        None => [Reads::BOTH, if fragment.is_some() { Reads::BOTH } else { Reads::NONE }],
    };
    let depth_state = match &desc.depth {
        Some(depth) => {
            // SAFETY: `new` of a descriptor class, whose `init` takes no argument.
            let made = unsafe { MTLDepthStencilDescriptor::new() };
            made.setDepthCompareFunction(convert::compare(depth.compare));
            made.setDepthWriteEnabled(depth.write);
            let state = device
                .newDepthStencilStateWithDescriptor(&made)
                .ok_or_else(|| none("newDepthStencilStateWithDescriptor:"))?;
            Some(Mtl::new(state))
        }
        None => None,
    };
    let object = GraphicsObj {
        state: Mtl::new(state),
        depth_state,
        cull: convert::cull(desc.cull),
        colour: desc.colour.iter().map(|target| target.format).collect(),
        depth: desc.depth.map(|depth| depth.format),
        inputs,
        reads,
    };
    Ok((object, stages))
}

/// A compute pipeline's state, with the reflection Metal gave of it.
type ComputeState = (
    Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    Option<Retained<MTLComputePipelineReflection>>,
);

/// Makes the state of a kernel through `cache`, `device`'s, with what the cache said of its
/// stage: from a descriptor, since a state made from a function alone looks in no archive.
pub(crate) fn compute_state(
    cache: &Cache,
    device: &Device,
    label: &str,
    function: &Function,
) -> (Made<ComputeState>, Stages) {
    let descriptor = autoreleasepool(|_| {
        let made = MTLComputePipelineDescriptor::new();
        made.setLabel(Some(&NSString::from_str(label)));
        made.setComputeFunction(Some(function));
        Owned::new(made)
    });
    cache.pipeline(1, descriptor, |descriptor: &Owned<MTLComputePipelineDescriptor>, find| {
        let mut reflection: Option<Retained<MTLComputePipelineReflection>> = None;
        let state: Made<Retained<ProtocolObject<dyn MTLComputePipelineState>>> = autoreleasepool(
            |_| {
                // SAFETY: as `graphics`'s call.
                unsafe {
                    msg_send_id![device, newComputePipelineStateWithDescriptor: &**descriptor, options: options(find), reflection: &mut reflection, error: _]
                }
            },
        );
        state.map(|state| (state, reflection))
    })
}

/// Checks a compute pipeline's description and makes it, with the workgroup its
/// dispatches take and what the pipeline cache said of its stage.
pub(crate) fn compute(
    shared: &Shared,
    desc: &ComputePipelineDesc<'_>,
) -> Result<(ComputeObj, Stages)> {
    let values = stage(&shared.caps, &desc.stage, ShaderStage::Compute)?;
    let function = function(&shared.device, &desc.stage, &values, ShaderStage::Compute)?;
    let workgroup = desc.stage.shader.workgroup.unwrap_or([1; 3]);
    let (state, stages) = compute_state(&shared.cache, &shared.device, desc.label, &function);
    let (state, reflection) = state.map_err(|e| {
        refused("newComputePipelineStateWithDescriptor:options:reflection:error:", &e)
    })?;
    // SAFETY: a getter of the reflection the call returned.
    let reads =
        reflection.map_or(Reads::BOTH, |reflection| Reads::of(&*unsafe { reflection.bindings() }));
    let invocations = workgroup.iter().map(|&size| u64::from(size)).product::<u64>();
    let max = state.maxTotalThreadsPerThreadgroup() as u64;
    if invocations > max {
        return Err(invalid(format!(
            "a workgroup of {invocations} invocations, past the pipeline's {max}"
        )));
    }
    Ok((ComputeObj { state: Mtl::new(state), workgroup, reads }, stages))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bool_is_one_byte_and_the_others_four() {
        assert_eq!(specialisation(ConstantValue::Bool(true)), ([1, 0, 0, 0], MTLDataType::Bool));
        assert_eq!(specialisation(ConstantValue::Int(-3)).0, (-3i32).to_le_bytes());
        assert_eq!(specialisation(ConstantValue::Uint(7)).1, MTLDataType::UInt);
        assert_eq!(specialisation(ConstantValue::Float(1.5)).0, 1.5f32.to_le_bytes());
    }

    #[test]
    fn the_write_mask_is_reversed_into_metals_bits() {
        assert_eq!(write_mask(WriteMask::RED), MTLColorWriteMask::Red);
        assert_eq!(write_mask(WriteMask::ALPHA), MTLColorWriteMask::Alpha);
        assert_eq!(write_mask(WriteMask::ALL), MTLColorWriteMask::All);
        assert_eq!(write_mask(WriteMask::NONE), MTLColorWriteMask::None);
    }

    /// Metal gives the reflection of a pipeline it finds on the M1 (macOS 27.2.1) though it is
    /// not asked for, so no pipeline shows that a lookup asks.
    #[test]
    fn a_lookup_asks_for_the_reflection_and_to_fail_on_a_miss() {
        let reflection = MTLPipelineOption::ArgumentInfo.0;
        assert_eq!(options(false).0, reflection);
        assert_eq!(options(true).0, reflection | MTLPipelineOption::FailOnBinaryArchiveMiss.0);
    }
}
