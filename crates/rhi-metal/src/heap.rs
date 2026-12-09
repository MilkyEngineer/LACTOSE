//! The heap and the sampler table as one tier 2 argument buffer (`lactose-rhi-api`'s README,
//! "The heap and the sampler table"): a shared buffer of `MTLResourceID`s, the heap's
//! textures first and the sampler table's samplers after them, as the cooked shader's
//! parameter block lays them out, bound at buffer index 1 of every stage. A placeholder
//! texture is in every empty slot and a placeholder sampler in every free entry.

use core::ptr::NonNull;

use lactose_core::Result;
use lactose_rhi_api::Extent;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBuffer, MTLDevice, MTLPixelFormat, MTLResourceID, MTLResourceOptions, MTLSamplerDescriptor,
    MTLSamplerState, MTLStorageMode, MTLTexture, MTLTextureDescriptor, MTLTextureType,
    MTLTextureUsage,
};

use crate::raw::{Device, Mtl, none};

pub(crate) type Buffer = ProtocolObject<dyn MTLBuffer>;
pub(crate) type Texture = ProtocolObject<dyn MTLTexture>;
pub(crate) type Sampler = ProtocolObject<dyn MTLSamplerState>;

/// The bytes of one entry: an `MTLResourceID`.
const ENTRY: usize = size_of::<MTLResourceID>();

/// The argument buffer and the placeholders. Released with the device.
pub(crate) struct Heap {
    pub(crate) buffer: Mtl<Buffer>,
    /// The first entry of the sampler table: the heap's slot count.
    slots: u32,
    entries: usize,
    pub(crate) placeholder: Mtl<Texture>,
    placeholder_sampler: Mtl<Sampler>,
}

impl Heap {
    /// Makes the argument buffer of `slots` and `samplers` entries, each holding its
    /// placeholder.
    pub(crate) fn new(device: &Device, slots: u32, samplers: u32) -> Result<Self> {
        let entries = slots as usize + samplers as usize;
        let buffer = device
            .newBufferWithLength_options(
                entries * ENTRY,
                MTLResourceOptions::MTLResourceStorageModeShared,
            )
            .ok_or_else(|| none("newBufferWithLength:options:"))?;
        let placeholder = texture(
            device,
            MTLPixelFormat::RGBA8Unorm,
            Extent { width: 1, height: 1 },
            1,
            1,
            MTLTextureUsage::ShaderRead,
            MTLStorageMode::Private,
        )?;
        let placeholder_sampler = sampler(device, &MTLSamplerDescriptor::new())?;
        let heap = Self {
            buffer: Mtl::new(buffer),
            slots,
            entries,
            placeholder: Mtl::new(placeholder),
            placeholder_sampler: Mtl::new(placeholder_sampler),
        };
        // SAFETY: no submit has been made; the device's making is the only caller.
        unsafe {
            for slot in 0..slots {
                heap.write_slot(slot, None);
            }
            for index in 0..samplers {
                heap.write_sampler(index, None);
            }
        }
        Ok(heap)
    }

    /// Writes entry `at` to `id`.
    ///
    /// # Safety
    ///
    /// As [`write_slot`](Self::write_slot)'s.
    unsafe fn write(&self, at: usize, id: MTLResourceID) {
        assert!(at < self.entries, "entry {at} of an argument buffer of {}", self.entries);
        let base: NonNull<MTLResourceID> = self.buffer.contents().cast();
        // SAFETY: the buffer is shared storage of `entries` entries, aligned to its page,
        // and `at` is within it; the caller holds the heap's lock, which serialises every
        // write, and no pending submit reads the entry (`uuwp-used`, and the sampler's
        // retirement).
        unsafe { base.as_ptr().add(at).write(id) };
    }

    /// Writes slot `slot` to `texture`'s resource id, or the placeholder's for `None`.
    ///
    /// # Safety
    ///
    /// The caller holds the device's heap lock; `texture` lives until the slot is written
    /// again and no submit that may read it is pending; no pending submit declares the slot.
    pub(crate) unsafe fn write_slot(&self, slot: u32, texture: Option<&Texture>) {
        // SAFETY: a property of a live texture; the caller's for the write.
        unsafe {
            let id = texture.unwrap_or(&*self.placeholder).gpuResourceID();
            self.write(slot as usize, id);
        }
    }

    /// Writes sampler entry `index` to `sampler`'s resource id, or the placeholder's for
    /// `None`.
    ///
    /// # Safety
    ///
    /// As [`write_slot`](Self::write_slot)'s, for the sampler, which no pending submit made
    /// before the write may read.
    pub(crate) unsafe fn write_sampler(&self, index: u32, sampler: Option<&Sampler>) {
        // SAFETY: a property of a live sampler made with `supportArgumentBuffers`; the
        // caller's for the write.
        unsafe {
            let id = sampler.unwrap_or(&*self.placeholder_sampler).gpuResourceID();
            self.write(self.slots as usize + index as usize, id);
        }
    }
}

/// Makes a two-dimensional texture, an array of it for more than one layer.
pub(crate) fn texture(
    device: &Device,
    format: MTLPixelFormat,
    extent: Extent,
    mips: u32,
    layers: u32,
    usage: MTLTextureUsage,
    storage: MTLStorageMode,
) -> Result<Retained<Texture>> {
    let desc = descriptor(format, extent, mips, layers, usage, storage);
    device.newTextureWithDescriptor(&desc).ok_or_else(|| none("newTextureWithDescriptor:"))
}

/// The descriptor of a texture `texture` makes.
pub(crate) fn descriptor(
    format: MTLPixelFormat,
    extent: Extent,
    mips: u32,
    layers: u32,
    usage: MTLTextureUsage,
    storage: MTLStorageMode,
) -> Retained<MTLTextureDescriptor> {
    // SAFETY: `new` of a descriptor class, whose `init` takes no argument.
    let desc = unsafe { MTLTextureDescriptor::new() };
    desc.setTextureType(if layers > 1 {
        MTLTextureType::MTLTextureType2DArray
    } else {
        MTLTextureType::MTLTextureType2D
    });
    desc.setPixelFormat(format);
    // SAFETY: each is a count above zero within the device's limits, which `check_image`
    // checked for a caller's image.
    unsafe {
        desc.setWidth(extent.width as usize);
        desc.setHeight(extent.height as usize);
        desc.setMipmapLevelCount(mips as usize);
        desc.setArrayLength(layers as usize);
    }
    desc.setUsage(usage);
    desc.setStorageMode(storage);
    desc
}

/// Makes a sampler an argument buffer may hold: one made without `supportArgumentBuffers`
/// reads zeros there (the native Metal spike).
pub(crate) fn sampler(device: &Device, desc: &MTLSamplerDescriptor) -> Result<Retained<Sampler>> {
    desc.setSupportArgumentBuffers(true);
    device.newSamplerStateWithDescriptor(desc).ok_or_else(|| none("newSamplerStateWithDescriptor:"))
}
