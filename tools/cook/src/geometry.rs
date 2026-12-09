//! What the glTF reader reads of a source with a mesh (`README.md`, "The mesh kind"): the
//! nodes' meshes and skins, the meshes' primitives, the accessors, buffer views and buffers
//! the primitives read, and the materials, textures, images and samplers they name. The
//! skeleton's reading, `gltf::Document`, reads none of it, so a source with no mesh is read
//! as it was before the mesh kind.

use std::collections::BTreeMap;
use std::fmt;

use lactose_core::{Error, ErrorKind, Result};
use serde::Deserialize;
use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};
use serde_json::Value;

use crate::gltf::invalid;
use crate::json::{self, Extras};

/// The parts of a `.gltf` document the mesh kind reads. Every object is read only when
/// written as an object (`json::object`); every other property is ignored.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Geometry {
    #[serde(default)]
    pub(crate) extensions_required: Vec<String>,
    #[serde(default, deserialize_with = "json::objects")]
    pub(crate) nodes: Vec<GeometryNode>,
    #[serde(default, deserialize_with = "json::objects")]
    pub(crate) meshes: Vec<MeshSource>,
    #[serde(default, deserialize_with = "json::objects")]
    accessors: Vec<Accessor>,
    #[serde(default, deserialize_with = "json::objects")]
    buffer_views: Vec<BufferView>,
    #[serde(default, deserialize_with = "json::objects")]
    pub(crate) buffers: Vec<Buffer>,
    #[serde(default, deserialize_with = "json::objects")]
    pub(crate) materials: Vec<MaterialSource>,
    #[serde(default, deserialize_with = "json::objects")]
    pub(crate) textures: Vec<TextureSource>,
    #[serde(default, deserialize_with = "json::objects")]
    pub(crate) images: Vec<ImageSource>,
    #[serde(default, deserialize_with = "json::objects")]
    pub(crate) samplers: Vec<SamplerSource>,
    #[serde(default, deserialize_with = "json::objects")]
    pub(crate) skins: Vec<SkinSource>,
}

/// What a node is to the mesh kind: the mesh it draws and the skin that moves it.
#[derive(Deserialize)]
pub(crate) struct GeometryNode {
    pub(crate) mesh: Option<usize>,
    pub(crate) skin: Option<usize>,
}

#[derive(Deserialize)]
pub(crate) struct MeshSource {
    #[serde(default)]
    pub(crate) name: Option<String>,
    #[serde(deserialize_with = "json::objects")]
    pub(crate) primitives: Vec<Primitive>,
    #[serde(default)]
    pub(crate) extras: Extras,
}

#[derive(Deserialize)]
pub(crate) struct Primitive {
    pub(crate) attributes: BTreeMap<String, usize>,
    pub(crate) indices: Option<usize>,
    pub(crate) material: Option<usize>,
    pub(crate) mode: Option<u32>,
    pub(crate) targets: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accessor {
    buffer_view: Option<usize>,
    #[serde(default)]
    byte_offset: usize,
    component_type: u32,
    #[serde(default)]
    normalized: bool,
    count: usize,
    #[serde(rename = "type")]
    shape: String,
    sparse: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BufferView {
    buffer: usize,
    #[serde(default)]
    byte_offset: usize,
    byte_length: usize,
    byte_stride: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Buffer {
    pub(crate) uri: Option<String>,
    pub(crate) byte_length: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MaterialSource {
    #[serde(default, deserialize_with = "json::optional")]
    pub(crate) pbr_metallic_roughness: Option<Pbr>,
    #[serde(default, deserialize_with = "json::optional")]
    pub(crate) normal_texture: Option<TextureInfo>,
    #[serde(default, deserialize_with = "json::optional")]
    pub(crate) occlusion_texture: Option<TextureInfo>,
    #[serde(default, deserialize_with = "json::optional")]
    pub(crate) emissive_texture: Option<TextureInfo>,
    pub(crate) emissive_factor: Option<[f64; 3]>,
    pub(crate) alpha_mode: Option<String>,
    pub(crate) alpha_cutoff: Option<f64>,
    #[serde(default)]
    pub(crate) double_sided: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Pbr {
    pub(crate) base_color_factor: Option<[f64; 4]>,
    #[serde(default, deserialize_with = "json::optional")]
    pub(crate) base_color_texture: Option<TextureInfo>,
    pub(crate) metallic_factor: Option<f64>,
    pub(crate) roughness_factor: Option<f64>,
    #[serde(default, deserialize_with = "json::optional")]
    pub(crate) metallic_roughness_texture: Option<TextureInfo>,
}

/// A material's use of a texture: glTF's `textureInfo`, with the normal texture's `scale`
/// and the occlusion texture's `strength`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TextureInfo {
    pub(crate) index: usize,
    #[serde(default)]
    pub(crate) tex_coord: u32,
    pub(crate) scale: Option<f64>,
    pub(crate) strength: Option<f64>,
}

#[derive(Deserialize)]
pub(crate) struct TextureSource {
    pub(crate) source: Option<usize>,
    pub(crate) sampler: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImageSource {
    pub(crate) uri: Option<String>,
    pub(crate) mime_type: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SamplerSource {
    pub(crate) mag_filter: Option<u32>,
    pub(crate) min_filter: Option<u32>,
    pub(crate) wrap_s: Option<u32>,
    pub(crate) wrap_t: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SkinSource {
    pub(crate) joints: Vec<usize>,
    pub(crate) inverse_bind_matrices: Option<usize>,
}

/// glTF's component types (glTF 2.0, section 3.6.2.2).
const UNSIGNED_BYTE: u32 = 5121;
const UNSIGNED_SHORT: u32 = 5123;
const UNSIGNED_INT: u32 = 5125;
const FLOAT: u32 = 5126;

impl Geometry {
    /// Parses the document's mesh parts. `Document::parse` has read the document and its
    /// version before.
    pub(crate) fn parse(source: &[u8]) -> Result<Self> {
        let mut deserializer = serde_json::Deserializer::from_slice(source);
        json::object(&mut deserializer)
            .and_then(|geometry| deserializer.end().map(|()| geometry))
            .map_err(|error| invalid(format!("not the JSON of a glTF document: {error}")))
    }

    /// Whether a node of the document draws a mesh: the test of whether a source holds the
    /// mesh kind. It reads `nodes[].mesh` alone. A node whose `mesh` is written twice, or
    /// is neither `null` nor an index, is refused, naming the node: a source that cannot
    /// say whether it holds a mesh is read as neither kind. A document whose nodes it cannot
    /// read as objects is no mesh source, and is read, and refused, as the skeleton's
    /// reading refuses it.
    pub(crate) fn names_a_mesh(source: &[u8]) -> Result<bool> {
        #[derive(Deserialize)]
        struct Nodes {
            #[serde(default)]
            nodes: Vec<NodeMesh>,
        }
        let Ok(document) = serde_json::from_slice::<Nodes>(source) else {
            return Ok(false);
        };
        let mut any = false;
        for (node, mesh) in document.nodes.into_iter().enumerate() {
            match mesh {
                NodeMesh::Absent => {}
                NodeMesh::Index => any = true,
                NodeMesh::Unread(what) => {
                    return Err(invalid(format!("node {node}: its `mesh` {what}")));
                }
            }
        }
        Ok(any)
    }

    /// The accessor `index`'s elements of `components` 32-bit floats each, in order: `FLOAT`,
    /// or where `normalized` allows, a normalised `UNSIGNED_BYTE` or `UNSIGNED_SHORT`, read as
    /// glTF defines it, `c / 255` and `c / 65535` correctly rounded.
    pub(crate) fn floats(
        &self,
        buffers: &[Vec<u8>],
        index: usize,
        components: usize,
        normalized: bool,
    ) -> Result<Vec<f32>> {
        let accessor = self.accessor(index)?;
        let size = match (accessor.component_type, accessor.normalized) {
            (FLOAT, false) => 4,
            (UNSIGNED_BYTE, true) if normalized => 1,
            (UNSIGNED_SHORT, true) if normalized => 2,
            (kind, normalised) => {
                return Err(accessor_error(
                    index,
                    format!(
                        "the component type {kind}{}, where {}",
                        if normalised { ", normalized" } else { "" },
                        if normalized {
                            "the reader takes FLOAT, or a normalized UNSIGNED_BYTE or UNSIGNED_SHORT"
                        } else {
                            "the reader takes FLOAT"
                        }
                    ),
                ));
            }
        };
        let (bytes, stride) = self.elements(buffers, index, components, size)?;
        let mut out = Vec::with_capacity(accessor.count * components);
        for element in 0..accessor.count {
            let at = element * stride;
            for component in 0..components {
                let at = at + component * size;
                out.push(match size {
                    4 => f32::from_le_bytes(word(&bytes[at..at + 4])),
                    2 => f32::from(u16::from_le_bytes([bytes[at], bytes[at + 1]])) / 65535.0,
                    _ => f32::from(bytes[at]) / 255.0,
                });
            }
        }
        Ok(out)
    }

    /// The accessor `index`'s elements of `components` unsigned integers each, in order:
    /// `UNSIGNED_BYTE`, `UNSIGNED_SHORT`, or where `wide` allows, `UNSIGNED_INT`, none
    /// normalised.
    pub(crate) fn integers(
        &self,
        buffers: &[Vec<u8>],
        index: usize,
        components: usize,
        wide: bool,
    ) -> Result<Vec<u32>> {
        let accessor = self.accessor(index)?;
        let size = match (accessor.component_type, accessor.normalized) {
            (UNSIGNED_BYTE, false) => 1,
            (UNSIGNED_SHORT, false) => 2,
            (UNSIGNED_INT, false) if wide => 4,
            (kind, normalised) => {
                return Err(accessor_error(
                    index,
                    format!(
                        "the component type {kind}{}, where the reader takes an unsigned {}",
                        if normalised { ", normalized" } else { "" },
                        if wide { "integer" } else { "byte or short" }
                    ),
                ));
            }
        };
        let (bytes, stride) = self.elements(buffers, index, components, size)?;
        let mut out = Vec::with_capacity(accessor.count * components);
        for element in 0..accessor.count {
            let at = element * stride;
            for component in 0..components {
                let at = at + component * size;
                out.push(match size {
                    4 => u32::from_le_bytes(word(&bytes[at..at + 4])),
                    2 => u32::from(u16::from_le_bytes([bytes[at], bytes[at + 1]])),
                    _ => u32::from(bytes[at]),
                });
            }
        }
        Ok(out)
    }

    /// The accessor `index`, refused past the list.
    fn accessor(&self, index: usize) -> Result<&Accessor> {
        self.accessors.get(index).ok_or_else(|| accessor_error(index, "past the accessors"))
    }

    /// The bytes of the accessor `index`, whose components are `size` bytes each, from its
    /// first element's to the end of its view, and the stride, every element held within
    /// them: refused for one of another shape than `components`, a sparse one, one with no
    /// view, and one whose elements its view or buffer cannot hold.
    fn elements<'a>(
        &self,
        buffers: &'a [Vec<u8>],
        index: usize,
        components: usize,
        size: usize,
    ) -> Result<(&'a [u8], usize)> {
        let accessor = self.accessor(index)?;
        let shape = match components {
            1 => "SCALAR",
            2 => "VEC2",
            3 => "VEC3",
            4 => "VEC4",
            _ => "MAT4",
        };
        if accessor.shape != shape {
            return Err(accessor_error(
                index,
                format!("a {}, where the reader takes a {shape}", accessor.shape),
            ));
        }
        if accessor.sparse.is_some() {
            return Err(Error::new(
                ErrorKind::Unsupported,
                format!(
                    "accessor {index}: sparse, which the reader does not read: export it dense"
                ),
            ));
        }
        let Some(view_index) = accessor.buffer_view else {
            return Err(accessor_error(index, "no buffer view"));
        };
        let Some(view) = self.buffer_views.get(view_index) else {
            return Err(accessor_error(
                index,
                format!("buffer view {view_index} is past the views"),
            ));
        };
        let Some(buffer) = buffers.get(view.buffer) else {
            return Err(accessor_error(
                index,
                format!("buffer {} is past the buffers", view.buffer),
            ));
        };
        let element = size * components;
        let stride = view.byte_stride.unwrap_or(element);
        // Saturating: a length that does not fit a `usize` fits no buffer either.
        let view_end = view.byte_offset.saturating_add(view.byte_length);
        if stride < element || view_end > buffer.len() {
            return Err(accessor_error(
                index,
                format!("buffer view {view_index} does not fit its elements or its buffer"),
            ));
        }
        let span = match accessor.count {
            0 => 0,
            count => (count - 1).saturating_mul(stride).saturating_add(element),
        };
        if accessor.byte_offset.saturating_add(span) > view.byte_length {
            return Err(accessor_error(
                index,
                format!("{} elements past the end of buffer view {view_index}", accessor.count),
            ));
        }
        Ok((&buffer[view.byte_offset + accessor.byte_offset..view_end], stride))
    }
}

/// A node's `mesh`, read alone: serde's derive refuses a key written twice without naming
/// the node, and reads a value of the wrong type no better.
enum NodeMesh {
    /// No `mesh`, or `null`.
    Absent,
    /// An index, which `Geometry::parse` reads.
    Index,
    /// What makes the node's `mesh` unread, as the refusal says it.
    Unread(String),
}

impl<'de> Deserialize<'de> for NodeMesh {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> core::result::Result<Self, D::Error> {
        deserializer.deserialize_map(NodeMeshVisitor)
    }
}

struct NodeMeshVisitor;

impl<'de> Visitor<'de> for NodeMeshVisitor {
    type Value = NodeMesh;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> core::result::Result<NodeMesh, A::Error> {
        let mut mesh = None;
        let mut twice = false;
        while let Some(key) = map.next_key::<String>()? {
            if key == "mesh" {
                twice |= mesh.is_some();
                mesh = Some(map.next_value::<Value>()?);
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        let index =
            |value: &Value| value.as_u64().is_some_and(|index| usize::try_from(index).is_ok());
        Ok(match mesh {
            _ if twice => NodeMesh::Unread("is written twice".to_owned()),
            None | Some(Value::Null) => NodeMesh::Absent,
            Some(value) if index(&value) => NodeMesh::Index,
            Some(value) => NodeMesh::Unread(format!("is `{value}`, not an index of a mesh")),
        })
    }
}

/// A source's path for a file a `uri` of the source at `source` names, below the sources
/// directory, `/`-separated: the URI percent-decoded and resolved against the source's
/// directory. Refused: a URI with a scheme, `data:` among them (`Unsupported`), and one
/// that is absolute, holds a backslash or an empty component, or leaves the sources
/// directory (`InvalidData`).
pub(crate) fn resolve(source: &str, uri: &str) -> Result<String> {
    if uri.starts_with("data:") {
        return Err(Error::new(
            ErrorKind::Unsupported,
            "a `data:` URI, which the reader does not read: write the data as a file beside the \
             source",
        ));
    }
    if let Some((scheme, _)) = uri.split_once(':')
        && !scheme.contains('/')
    {
        return Err(Error::new(
            ErrorKind::Unsupported,
            format!("the URI `{uri}` has a scheme: the reader reads files below the sources"),
        ));
    }
    let decoded = percent_decoded(uri)?;
    if decoded.starts_with('/') || decoded.contains('\\') {
        return Err(invalid(format!("the URI `{uri}` is not a relative path of `/` components")));
    }
    let mut path: Vec<&str> = source.split('/').collect();
    path.pop();
    for component in decoded.split('/') {
        match component {
            "" => return Err(invalid(format!("the URI `{uri}` has an empty component"))),
            "." => {}
            ".." => {
                if path.pop().is_none() {
                    return Err(invalid(format!("the URI `{uri}` leaves the sources directory")));
                }
            }
            component => path.push(component),
        }
    }
    Ok(path.join("/"))
}

/// `uri` with each `%XX` made its byte, refused where that is not UTF-8 or a `%` is not
/// followed by two hexadecimal digits.
fn percent_decoded(uri: &str) -> Result<String> {
    let mut bytes = Vec::with_capacity(uri.len());
    let mut rest = uri.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        if byte != b'%' {
            bytes.push(byte);
            rest = after;
            continue;
        }
        let digits = after.get(..2).and_then(|digits| core::str::from_utf8(digits).ok());
        let Some(value) = digits.and_then(|digits| u8::from_str_radix(digits, 16).ok()) else {
            return Err(invalid(format!(
                "the URI `{uri}` has a `%` not followed by two hex digits"
            )));
        };
        bytes.push(value);
        rest = &after[2..];
    }
    String::from_utf8(bytes)
        .map_err(|_| invalid(format!("the URI `{uri}` is not UTF-8 once decoded")))
}

fn word(bytes: &[u8]) -> [u8; 4] {
    [bytes[0], bytes[1], bytes[2], bytes[3]]
}

fn accessor_error(index: usize, what: impl core::fmt::Display) -> Error {
    invalid(format!("accessor {index}: {what}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uri_resolves_below_the_sources_or_is_refused() {
        assert_eq!(resolve("a/b.gltf", "b.bin").unwrap(), "a/b.bin");
        assert_eq!(resolve("a/b.gltf", "../c/d%20e.png").unwrap(), "c/d e.png");
        assert_eq!(resolve("b.gltf", "./x/y.png").unwrap(), "x/y.png");
        for (uri, kind) in [
            ("../b.bin", ErrorKind::InvalidData),
            ("/b.bin", ErrorKind::InvalidData),
            ("x//b.bin", ErrorKind::InvalidData),
            ("x\\b.bin", ErrorKind::InvalidData),
            ("b%2.bin", ErrorKind::InvalidData),
            ("b%ff.bin", ErrorKind::InvalidData),
            ("data:application/octet-stream;base64,AAAA", ErrorKind::Unsupported),
            ("https://example.com/b.bin", ErrorKind::Unsupported),
        ] {
            let source = "b.gltf";
            assert_eq!(resolve(source, uri).unwrap_err().kind(), kind, "{uri}");
        }
    }
}
