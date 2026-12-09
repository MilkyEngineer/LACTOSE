//! The material kind (`README.md`, "The material kind"): glTF's metallic-roughness material
//! as `lactose-renderer`'s `Material`, the pipeline axes it gives the clusters that use it,
//! and the textures it names, each an image and the format its use reads it in.

use lactose_asset_api::{AssetId, AssetRef};
use lactose_core::{Error, ErrorKind, Result};
use lactose_renderer::{Material, MaterialTexture, Pipeline, TextureFormat, TextureUse};
use lactose_rhi_api::{AddressMode, Filter, SamplerDesc};

use crate::geometry::{self, Geometry, MaterialSource, TextureInfo};
use crate::gltf::invalid;

/// The ending of a cooked material's name.
pub(crate) const MATERIAL: &str = ".material";
/// The ending of a cooked texture's name.
pub(crate) const TEXTURE: &str = ".texture";
/// The ending of the image file a texture is cooked from.
const PNG: &str = ".png";

/// A texture a material names: the image below the sources and the format its use reads
/// it in. Its asset's name is [`name`](Self::name).
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct TextureRequest {
    /// The image's path below the sources, `/`-separated, ending in `.png`.
    pub(crate) image: String,
    pub(crate) format: TextureFormat,
}

impl TextureRequest {
    /// The texture's asset name: the image's path, its `.png` replaced by `.srgb.texture`
    /// or `.linear.texture`.
    pub(crate) fn name(&self) -> String {
        let stem = self.image.strip_suffix(PNG).expect("an image's path ends in `.png`");
        let format = match self.format {
            TextureFormat::Rgba8Srgb => "srgb",
            TextureFormat::Rgba8Unorm => "linear",
        };
        format!("{stem}.{format}{TEXTURE}")
    }
}

/// A material read from a source: the cooked value, the pipeline axes of the clusters that
/// use it, and the textures it names, by use.
pub(crate) struct ReadMaterial {
    pub(crate) material: Material,
    pub(crate) axes: u32,
    pub(crate) textures: Vec<TextureRequest>,
}

/// The material `index` of `geometry`, or glTF's default material for `None`, of the
/// source at `source`. Refused (`InvalidData` or `Unsupported`, naming the material): an
/// index past the materials; `alphaMode` `BLEND`, or another than `OPAQUE` and `MASK`; a
/// texture read through a texture coordinate other than `TEXCOORD_0`; an occlusion texture
/// that is not the metallic-roughness texture's image read the same way; a texture with no
/// image, or one whose image is not a PNG file below the sources; a sampler setting the
/// engine has no form of; and a value `Material::validate` refuses.
pub(crate) fn read(
    geometry: &Geometry,
    source: &str,
    index: Option<usize>,
) -> Result<ReadMaterial> {
    let label = match index {
        Some(index) => format!("material {index}"),
        None => "the default material".to_owned(),
    };
    let at = |error: Error| Error::new(error.kind(), format!("{label}: {}", error.message()));
    let default = MaterialSource {
        pbr_metallic_roughness: None,
        normal_texture: None,
        occlusion_texture: None,
        emissive_texture: None,
        emissive_factor: None,
        alpha_mode: None,
        alpha_cutoff: None,
        double_sided: false,
    };
    let material = match index {
        Some(index) => {
            geometry.materials.get(index).ok_or_else(|| at(invalid("past the materials")))?
        }
        None => &default,
    };
    let reader = Reader { geometry, source };
    reader.material(material).map_err(at)
}

struct Reader<'a> {
    geometry: &'a Geometry,
    source: &'a str,
}

impl Reader<'_> {
    fn material(&self, source: &MaterialSource) -> Result<ReadMaterial> {
        let mut axes = 0;
        match source.alpha_mode.as_deref() {
            None | Some("OPAQUE") => {}
            Some("MASK") => axes |= Pipeline::ALPHA_TESTED,
            Some("BLEND") => {
                return Err(Error::new(
                    ErrorKind::Unsupported,
                    "`alphaMode` `BLEND`: the engine draws no blended surface; use `MASK`",
                ));
            }
            Some(other) => return Err(invalid(format!("the `alphaMode` `{other}`"))),
        }
        if source.double_sided {
            axes |= Pipeline::TWO_SIDED;
        }
        let pbr = source.pbr_metallic_roughness.as_ref();
        let base_colour = pbr.and_then(|pbr| pbr.base_color_factor).unwrap_or([1.0; 4]);
        let mut textures = [None; 4];
        let mut requests = Vec::new();
        let mut uses = [
            (TextureUse::BaseColour, pbr.and_then(|pbr| pbr.base_color_texture.as_ref())),
            (TextureUse::Normal, source.normal_texture.as_ref()),
            (TextureUse::Surface, pbr.and_then(|pbr| pbr.metallic_roughness_texture.as_ref())),
            (TextureUse::Emissive, source.emissive_texture.as_ref()),
        ];
        // The surface texture holds occlusion in red: glTF's occlusion texture is read
        // only as the red of the metallic-roughness texture's image, the packing every
        // exporter writes as one image.
        let occlusion = match (&uses[2].1, &source.occlusion_texture) {
            (_, None) => 0.0,
            (Some(surface), Some(occlusion)) if self.same(surface, occlusion)? => {
                occlusion.strength.unwrap_or(1.0)
            }
            (Some(_), Some(_)) => {
                return Err(Error::new(
                    ErrorKind::Unsupported,
                    "an occlusion texture of another image, or read another way, than the \
                     metallic-roughness texture: pack occlusion into its red channel",
                ));
            }
            (None, Some(_)) => {
                return Err(Error::new(
                    ErrorKind::Unsupported,
                    "an occlusion texture without a metallic-roughness texture: pack occlusion \
                     into the red channel of one",
                ));
            }
        };
        for (usage, info) in &mut uses {
            let Some(info) = info.take() else { continue };
            let format = match usage {
                TextureUse::BaseColour | TextureUse::Emissive => TextureFormat::Rgba8Srgb,
                TextureUse::Normal | TextureUse::Surface => TextureFormat::Rgba8Unorm,
            };
            let (request, sampler) = self.texture(info, format)?;
            let id = AssetId::from_name(&request.name());
            textures[usage.index()] = Some(MaterialTexture { texture: AssetRef::new(id), sampler });
            requests.push(request);
        }
        let narrow = |value: f64| value as f32;
        let material = Material {
            surface: 0,
            base_colour: base_colour.map(narrow),
            emissive: source.emissive_factor.unwrap_or([0.0; 3]).map(narrow),
            alpha_cutoff: narrow(source.alpha_cutoff.unwrap_or(0.5)),
            metallic: narrow(pbr.and_then(|pbr| pbr.metallic_factor).unwrap_or(1.0)),
            roughness: narrow(pbr.and_then(|pbr| pbr.roughness_factor).unwrap_or(1.0)),
            normal_scale: narrow(
                source.normal_texture.as_ref().and_then(|info| info.scale).unwrap_or(1.0),
            ),
            occlusion: narrow(occlusion),
            textures,
        };
        material.validate()?;
        Ok(ReadMaterial { material, axes, textures: requests })
    }

    /// Whether two uses read one image the same way: one image, one sampler's settings.
    fn same(&self, a: &TextureInfo, b: &TextureInfo) -> Result<bool> {
        let image = |info: &TextureInfo| {
            let texture = self.geometry.textures.get(info.index);
            texture.ok_or_else(|| invalid(format!("texture {} is past the textures", info.index)))
        };
        let (a_texture, b_texture) = (image(a)?, image(b)?);
        Ok(a.tex_coord == b.tex_coord
            && a_texture.source == b_texture.source
            && self.sampler(a_texture.sampler)? == self.sampler(b_texture.sampler)?)
    }

    /// The image and sampler of a material's use `info` of a texture, read in `format`.
    fn texture(
        &self,
        info: &TextureInfo,
        format: TextureFormat,
    ) -> Result<(TextureRequest, SamplerDesc)> {
        let index = info.index;
        let at = |error: Error| {
            Error::new(error.kind(), format!("texture {index}: {}", error.message()))
        };
        if info.tex_coord != 0 {
            return Err(at(Error::new(
                ErrorKind::Unsupported,
                format!(
                    "read through `TEXCOORD_{}`: a vertex has one texture coordinate",
                    info.tex_coord
                ),
            )));
        }
        let texture =
            self.geometry.textures.get(index).ok_or_else(|| at(invalid("past the textures")))?;
        let image = texture.source.ok_or_else(|| at(invalid("no image (`source`)")))?;
        let request = self.image(image).map_err(at)?;
        let sampler = self.sampler(texture.sampler).map_err(at)?;
        Ok((TextureRequest { image: request, format }, sampler))
    }

    /// The path below the sources of image `index`: a PNG file, by its URI's ending and its
    /// `mimeType`. A JPEG is `Unsupported`, as is an image in a buffer view; an ending in
    /// another case is refused with its rename, as a source's is.
    fn image(&self, index: usize) -> Result<String> {
        let at =
            |error: Error| Error::new(error.kind(), format!("image {index}: {}", error.message()));
        let image =
            self.geometry.images.get(index).ok_or_else(|| at(invalid("past the images")))?;
        let jpeg = || {
            at(Error::new(
                ErrorKind::Unsupported,
                "a JPEG, which the cooker does not read: its decoders differ by host; export it \
                 as a PNG",
            ))
        };
        match image.mime_type.as_deref() {
            None | Some("image/png") => {}
            Some("image/jpeg") => return Err(jpeg()),
            Some(other) => return Err(at(invalid(format!("the `mimeType` `{other}`")))),
        }
        let Some(uri) = &image.uri else {
            return Err(at(Error::new(
                ErrorKind::Unsupported,
                "an image in a buffer view: write it as a PNG file beside the source",
            )));
        };
        let path = geometry::resolve(self.source, uri).map_err(at)?;
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
            return Err(jpeg());
        }
        if !lower.ends_with(PNG) {
            return Err(at(Error::new(
                ErrorKind::Unsupported,
                format!("`{path}` does not end in `{PNG}`: the cooker reads PNG images"),
            )));
        }
        if !path.ends_with(PNG) {
            let renamed = format!("{}{PNG}", &path[..path.len() - PNG.len()]);
            return Err(at(invalid(format!(
                "`{path}`: an ending the cooker reads in lowercase alone, so that a texture's \
                 name is the same on every file system: rename it `{renamed}`"
            ))));
        }
        if path.len() == PNG.len() || path.ends_with(&format!("/{PNG}")) {
            return Err(at(invalid(format!("`{path}`: a name that is only an ending"))));
        }
        Ok(path)
    }

    /// The settings of sampler `index`, or glTF's default, linear and repeating, for none.
    /// A minifying filter without mips, which the engine has no form of since every
    /// texture is cooked with its mips, and `MIRRORED_REPEAT` are refused.
    fn sampler(&self, index: Option<usize>) -> Result<SamplerDesc> {
        let mut desc = SamplerDesc {
            magnify: Filter::Linear,
            minify: Filter::Linear,
            mip: Filter::Linear,
            address_u: AddressMode::Repeat,
            address_v: AddressMode::Repeat,
        };
        let Some(index) = index else { return Ok(desc) };
        let sampler = self
            .geometry
            .samplers
            .get(index)
            .ok_or_else(|| invalid(format!("sampler {index} is past the samplers")))?;
        let at = |what: String| invalid(format!("sampler {index}: {what}"));
        match sampler.mag_filter {
            None | Some(LINEAR) => {}
            Some(NEAREST) => desc.magnify = Filter::Nearest,
            Some(other) => return Err(at(format!("the `magFilter` {other}"))),
        }
        match sampler.min_filter {
            None | Some(LINEAR_MIPMAP_LINEAR) => {}
            Some(NEAREST_MIPMAP_NEAREST) => {
                (desc.minify, desc.mip) = (Filter::Nearest, Filter::Nearest)
            }
            Some(LINEAR_MIPMAP_NEAREST) => desc.mip = Filter::Nearest,
            Some(NEAREST_MIPMAP_LINEAR) => desc.minify = Filter::Nearest,
            Some(filter @ (NEAREST | LINEAR)) => {
                return Err(Error::new(
                    ErrorKind::Unsupported,
                    format!(
                        "sampler {index}: the `minFilter` {filter}, which reads no mip: every \
                         texture is cooked with its mips; use a `*_MIPMAP_*` filter"
                    ),
                ));
            }
            Some(other) => return Err(at(format!("the `minFilter` {other}"))),
        }
        for (wrap, address) in
            [(sampler.wrap_s, &mut desc.address_u), (sampler.wrap_t, &mut desc.address_v)]
        {
            match wrap {
                None | Some(REPEAT) => {}
                Some(CLAMP_TO_EDGE) => *address = AddressMode::ClampToEdge,
                Some(MIRRORED_REPEAT) => {
                    return Err(Error::new(
                        ErrorKind::Unsupported,
                        format!(
                            "sampler {index}: `MIRRORED_REPEAT`, which the engine has no form of"
                        ),
                    ));
                }
                Some(other) => return Err(at(format!("the wrap mode {other}"))),
            }
        }
        Ok(desc)
    }
}

/// glTF's sampler values (glTF 2.0, section 5.26).
const NEAREST: u32 = 9728;
const LINEAR: u32 = 9729;
const NEAREST_MIPMAP_NEAREST: u32 = 9984;
const LINEAR_MIPMAP_NEAREST: u32 = 9985;
const NEAREST_MIPMAP_LINEAR: u32 = 9986;
const LINEAR_MIPMAP_LINEAR: u32 = 9987;
const REPEAT: u32 = 10497;
const CLAMP_TO_EDGE: u32 = 33071;
const MIRRORED_REPEAT: u32 = 33648;

/// The name of material `index` of the source whose path below the sources, its `.gltf`
/// removed, is `stem`: `<stem>.<index>.material`, or `<stem>.default.material` for glTF's
/// default material.
pub(crate) fn name(stem: &str, index: Option<usize>) -> String {
    match index {
        Some(index) => format!("{stem}.{index}{MATERIAL}"),
        None => format!("{stem}.default{MATERIAL}"),
    }
}
