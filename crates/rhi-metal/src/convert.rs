//! The contract's values as Metal's.

use lactose_rhi_api::{AddressMode, Compare, Cull, Filter, Format, ImageUsage};
use objc2_metal::{
    MTLCompareFunction, MTLCullMode, MTLPixelFormat, MTLSamplerAddressMode, MTLSamplerMinMagFilter,
    MTLSamplerMipFilter, MTLTextureUsage,
};

/// The pixel format of `format`: `None` for one this backend does not know, which a newer
/// contract may add.
pub(crate) fn format(format: Format) -> Option<MTLPixelFormat> {
    Some(match format {
        Format::Rgba8Unorm => MTLPixelFormat::RGBA8Unorm,
        Format::Rgba8Srgb => MTLPixelFormat::RGBA8Unorm_sRGB,
        Format::Bgra8Unorm => MTLPixelFormat::BGRA8Unorm,
        Format::Bgra8Srgb => MTLPixelFormat::BGRA8Unorm_sRGB,
        Format::Rgba16Float => MTLPixelFormat::RGBA16Float,
        Format::R32Uint => MTLPixelFormat::R32Uint,
        Format::R32Float => MTLPixelFormat::R32Float,
        Format::Depth32Float => MTLPixelFormat::Depth32Float,
        #[allow(unreachable_patterns, reason = "`Format` is non-exhaustive")]
        _ => return None,
    })
}

/// A texture's usage: an attachment renders, a sampled image is read; an input is read as
/// the attachment it is, through framebuffer fetch, and needs no usage of its own.
pub(crate) fn texture_usage(usage: ImageUsage) -> MTLTextureUsage {
    let mut out = MTLTextureUsage::Unknown;
    if usage.contains(ImageUsage::SAMPLED) {
        out |= MTLTextureUsage::ShaderRead;
    }
    if usage.contains(ImageUsage::COLOUR) || usage.contains(ImageUsage::DEPTH) {
        out |= MTLTextureUsage::RenderTarget;
    }
    out
}

pub(crate) fn compare(compare: Compare) -> MTLCompareFunction {
    match compare {
        Compare::Never => MTLCompareFunction::Never,
        Compare::Less => MTLCompareFunction::Less,
        Compare::LessEqual => MTLCompareFunction::LessEqual,
        Compare::Equal => MTLCompareFunction::Equal,
        Compare::GreaterEqual => MTLCompareFunction::GreaterEqual,
        Compare::Greater => MTLCompareFunction::Greater,
        Compare::Always => MTLCompareFunction::Always,
    }
}

pub(crate) fn cull(cull: Cull) -> MTLCullMode {
    match cull {
        Cull::None => MTLCullMode::None,
        Cull::Front => MTLCullMode::Front,
        Cull::Back => MTLCullMode::Back,
    }
}

pub(crate) fn filter(filter: Filter) -> MTLSamplerMinMagFilter {
    match filter {
        Filter::Nearest => MTLSamplerMinMagFilter::Nearest,
        Filter::Linear => MTLSamplerMinMagFilter::Linear,
    }
}

pub(crate) fn mip_filter(filter: Filter) -> MTLSamplerMipFilter {
    match filter {
        Filter::Nearest => MTLSamplerMipFilter::Nearest,
        Filter::Linear => MTLSamplerMipFilter::Linear,
    }
}

pub(crate) fn address(mode: AddressMode) -> MTLSamplerAddressMode {
    match mode {
        AddressMode::Repeat => MTLSamplerAddressMode::Repeat,
        AddressMode::ClampToEdge => MTLSamplerAddressMode::ClampToEdge,
    }
}
