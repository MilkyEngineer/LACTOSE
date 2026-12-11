//! A field mesh's source (`README.md`, "The mesh sources"): an ellipsoid at each level of
//! detail, written as a glTF document and the one buffer beside it.

use lactose_math::{Scalar, Vec3};

use crate::json::Json;

/// What a mesh source is drawn from: its semi-axes, its colour and its pipeline.
pub(crate) struct Shape {
    /// The semi-axes along x, y and z, in metres.
    pub(crate) axes: [Scalar; 3],
    /// The base colour's red, green and blue.
    pub(crate) colour: [Scalar; 3],
    /// Whether the material is `MASK`, which the cook gives `ALPHA_TESTED`.
    pub(crate) masked: bool,
    /// Whether the material is `doubleSided`, which the cook gives `TWO_SIDED`.
    pub(crate) two_sided: bool,
}

/// One level's tessellation: `segments` around the vertical axis and `rings` of vertices
/// between the poles, `2 * segments * rings` triangles.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Grid {
    pub(crate) segments: u32,
    pub(crate) rings: u32,
}

impl Grid {
    /// The tessellation of `triangles`: the most rings `r` that divide `triangles / 2` with
    /// `2 * r * r` at most `triangles / 2`, and `triangles / (2 * r)` segments, at least 3.
    /// `None` for a count that is odd or has no such tessellation.
    pub(crate) fn of(triangles: u32) -> Option<Self> {
        if !triangles.is_multiple_of(2) {
            return None;
        }
        let half = triangles / 2;
        let rings = (1..=half)
            .take_while(|r| 2 * r * r <= half)
            .filter(|r| half.is_multiple_of(*r))
            .last()?;
        let segments = half / rings;
        (segments >= 3).then_some(Self { segments, rings })
    }

    fn vertices(self) -> u32 {
        self.segments * self.rings + 2
    }
}

/// The level marks' switches and the shape: the source's text and its buffer's bytes. The
/// buffer is named `bin`, the file name the text's one buffer gives as its `uri`.
pub(crate) fn source(shape: &Shape, levels: &[(Grid, f32)], bin: &str) -> (Vec<u8>, Vec<u8>) {
    let mut buffer = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut meshes = Vec::new();
    let mut nodes = Vec::new();
    for (index, &(grid, switch)) in levels.iter().enumerate() {
        let index = u32::try_from(index).expect("at most `Mesh::LEVELS_MAX` levels");
        let (positions, normals) = vertices(shape.axes, grid);
        let indices = triangles(grid);
        let mut view = |bytes: &[u8]| {
            let at = buffer.len();
            buffer.extend_from_slice(bytes);
            // Each view starts on a four-byte boundary, as a `FLOAT` accessor's must.
            buffer.resize(buffer.len().next_multiple_of(4), 0);
            views.push(Json::Object(vec![
                ("buffer", Json::integer(0u32)),
                ("byteOffset", Json::integer(at as u64)),
                ("byteLength", Json::integer(bytes.len() as u64)),
            ]));
            Json::integer((views.len() - 1) as u64)
        };
        let count = Json::integer(grid.vertices());
        let floats = |values: &[[f32; 3]]| -> Vec<u8> {
            values.iter().flatten().flat_map(|value| value.to_le_bytes()).collect()
        };
        let (low, high) = bounds(&positions);
        accessors.push(Json::Object(vec![
            ("bufferView", view(&floats(&positions))),
            ("componentType", Json::integer(5126u32)),
            ("count", count.clone()),
            ("type", Json::string("VEC3")),
            ("min", Json::Array(low.map(Json::float).to_vec())),
            ("max", Json::Array(high.map(Json::float).to_vec())),
        ]));
        accessors.push(Json::Object(vec![
            ("bufferView", view(&floats(&normals))),
            ("componentType", Json::integer(5126u32)),
            ("count", count),
            ("type", Json::string("VEC3")),
        ]));
        // glTF keeps a type's largest value from the indices, so `u16` serves up to 65,535
        // vertices.
        let (component, bytes): (u32, Vec<u8>) = if grid.vertices() <= u32::from(u16::MAX) {
            let narrow = indices.iter().map(|&i| u16::try_from(i).expect("below 65,535"));
            (5123, narrow.flat_map(u16::to_le_bytes).collect())
        } else {
            (5125, indices.iter().flat_map(|i| i.to_le_bytes()).collect())
        };
        accessors.push(Json::Object(vec![
            ("bufferView", view(&bytes)),
            ("componentType", Json::integer(component)),
            ("count", Json::integer(indices.len() as u64)),
            ("type", Json::string("SCALAR")),
        ]));
        let first = 3 * index;
        let primitive = Json::Object(vec![
            (
                "attributes",
                Json::Object(vec![
                    ("POSITION", Json::integer(first)),
                    ("NORMAL", Json::integer(first + 1)),
                ]),
            ),
            ("indices", Json::integer(first + 2)),
            ("material", Json::integer(0u32)),
            ("mode", Json::integer(4u32)),
        ]);
        let mark =
            Json::Object(vec![("index", Json::integer(index)), ("switch", Json::float(switch))]);
        let extras = Json::Object(vec![("lactose", Json::Object(vec![("level", mark)]))]);
        meshes.push(Json::Object(vec![
            ("name", Json::string(format!("level-{index}"))),
            ("primitives", Json::Array(vec![primitive])),
            ("extras", extras),
        ]));
        nodes.push(Json::Object(vec![
            ("name", Json::string(format!("level-{index}"))),
            ("mesh", Json::integer(index)),
        ]));
    }
    let colour = shape.colour.map(|channel| Json::float(channel.to_f32()));
    let [red, green, blue] = colour;
    let material = Json::Object(vec![
        (
            "pbrMetallicRoughness",
            Json::Object(vec![
                ("baseColorFactor", Json::Array(vec![red, green, blue, Json::float(1.0)])),
                ("metallicFactor", Json::float(0.0)),
                ("roughnessFactor", Json::float(0.5)),
            ]),
        ),
        ("alphaMode", Json::string(if shape.masked { "MASK" } else { "OPAQUE" })),
        ("doubleSided", Json::Bool(shape.two_sided)),
    ]);
    let roots = (0..nodes.len()).map(|node| Json::integer(node as u64)).collect();
    let document = Json::Object(vec![
        ("asset", Json::Object(vec![("version", Json::string("2.0"))])),
        ("scene", Json::integer(0u32)),
        ("scenes", Json::Array(vec![Json::Object(vec![("nodes", Json::Array(roots))])])),
        ("nodes", Json::Array(nodes)),
        ("meshes", Json::Array(meshes)),
        ("materials", Json::Array(vec![material])),
        ("accessors", Json::Array(accessors)),
        ("bufferViews", Json::Array(views)),
        (
            "buffers",
            Json::Array(vec![Json::Object(vec![
                ("uri", Json::string(bin)),
                ("byteLength", Json::integer(buffer.len() as u64)),
            ])]),
        ),
    ]);
    (document.text().into_bytes(), buffer)
}

/// The positions and normals of an ellipsoid of semi-axes `axes` at `grid`, each narrowed
/// once to `f32`: the top pole, each ring from the top, `segments` vertices from +x towards
/// +z, then the bottom pole. A normal is `(x / a², y / b², z / c²)` made unit.
fn vertices(axes: [Scalar; 3], grid: Grid) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let [a, b, c] = axes;
    let mut positions = vec![[0.0, b.to_f32(), 0.0]];
    let mut normals = vec![[0.0, 1.0, 0.0]];
    for ring in 1..=grid.rings {
        let polar = Scalar::PI * Scalar::from_u32(ring) / Scalar::from_u32(grid.rings + 1);
        let (sin_polar, cos_polar) = polar.sin_cos();
        for segment in 0..grid.segments {
            let around = Scalar::TAU * Scalar::from_u32(segment) / Scalar::from_u32(grid.segments);
            let (sin_around, cos_around) = around.sin_cos();
            let point =
                Vec3::new(a * sin_polar * cos_around, b * cos_polar, c * sin_polar * sin_around);
            let [x, y, z] = point.to_array();
            let normal = Vec3::new(x / (a * a), y / (b * b), z / (c * c)).normalize();
            positions.push(point.to_array().map(Scalar::to_f32));
            normals.push(normal.to_array().map(Scalar::to_f32));
        }
    }
    positions.push([0.0, -b.to_f32(), 0.0]);
    normals.push([0.0, -1.0, 0.0]);
    (positions, normals)
}

/// The triangles of `grid`, counter-clockwise seen from outside: the top fan, each band
/// between two rings as two triangles a segment, then the bottom fan.
fn triangles(grid: Grid) -> Vec<u32> {
    let Grid { segments, rings } = grid;
    let at = |ring: u32, segment: u32| 1 + (ring - 1) * segments + segment % segments;
    let bottom = segments * rings + 1;
    let mut indices = Vec::with_capacity(6 * (segments * rings) as usize);
    for segment in 0..segments {
        indices.extend([0, at(1, segment + 1), at(1, segment)]);
    }
    for ring in 1..rings {
        for segment in 0..segments {
            let (upper, upper_next) = (at(ring, segment), at(ring, segment + 1));
            let (lower, lower_next) = (at(ring + 1, segment), at(ring + 1, segment + 1));
            indices.extend([upper, upper_next, lower, upper_next, lower_next, lower]);
        }
    }
    for segment in 0..segments {
        indices.extend([bottom, at(rings, segment), at(rings, segment + 1)]);
    }
    indices
}

/// The least and the greatest of each coordinate of `positions`, by compare and select: of
/// two equal coordinates, zero and negative zero among them, the first is kept.
fn bounds(positions: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for position in positions {
        for axis in 0..3 {
            let coordinate = position[axis];
            if coordinate < low[axis] {
                low[axis] = coordinate;
            }
            if coordinate > high[axis] {
                high[axis] = coordinate;
            }
        }
    }
    (low, high)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_level_count_has_its_tessellation() {
        assert_eq!(Grid::of(1024), Some(Grid { segments: 32, rings: 16 }));
        assert_eq!(Grid::of(128), Some(Grid { segments: 16, rings: 4 }));
        assert_eq!(Grid::of(16), Some(Grid { segments: 4, rings: 2 }));
        assert_eq!(Grid::of(6), Some(Grid { segments: 3, rings: 1 }));
        for refused in [0, 2, 4, 7, 1025] {
            assert_eq!(Grid::of(refused), None, "{refused}");
        }
        for count in (6..2000).step_by(2) {
            if let Some(grid) = Grid::of(count) {
                assert_eq!(triangles(grid).len(), 3 * count as usize, "{count}");
            }
        }
    }

    /// Every triangle faces outwards: its normal by the winding points away from the
    /// centre.
    #[test]
    fn every_triangle_is_wound_counter_clockwise_from_outside() {
        let axes = [0.7, 1.3, 0.9].map(Scalar::from_f64);
        let grid = Grid::of(128).unwrap();
        let (positions, _) = vertices(axes, grid);
        let point = |i: u32| Vec3::from_array(positions[i as usize].map(Scalar::from_f32));
        for triangle in triangles(grid).chunks(3) {
            let [p, q, r] = [triangle[0], triangle[1], triangle[2]].map(point);
            let normal = (q - p).cross(r - p);
            assert!(normal.dot(p + q + r) > Scalar::ZERO, "{triangle:?}");
        }
    }
}
