//! The scene `terrain` (`README.md`, "The terrain"): sixteen regions of 128 m with no mesh
//! and no placement, and one heights file of value noise that covers them all, which the cook
//! cuts into each region's tile and the terrain's piece of its collision
//! (`tools/cook/README.md`, "The scene source"). Every byte is a function of the constants
//! below and of nothing `Field` holds.

use lactose_core::xxh64;
use lactose_math::Scalar;
use lactose_terrain::HeightSource;

use crate::Source;
use crate::draw::unit;
use crate::json::Json;
use crate::wall::digest;

/// The scene's name in `SCENES`.
pub(crate) const NAME: &str = "terrain";

/// The scene source's path below the sources.
const PATH: &str = "terrain.scene";

/// The heights file's path below the sources, which the scene source's `terrain` key names.
const HEIGHTS: &str = "terrain/heights.heightfield";

/// The scene's authored GUID, `terrain` in ASCII and a number.
const SCENE_GUID: &str = "7465727261696e000000000000000001";

/// The edge of a region's square cell, in metres.
pub(crate) const SIDE: u32 = 128;

/// The regions' cells, x then y from -2 to 1 each, x outer: ascending order.
const CELLS: [[i32; 2]; 16] = {
    let mut cells = [[0; 2]; 16];
    let mut index = 0;
    while index < 16 {
        cells[index] = [index as i32 / 4 - 2, index as i32 % 4 - 2];
        index += 1;
    }
    cells
};

/// The first sample's lattice point and the heights' extent, in metres: the sixteen cells'
/// square, 513 by 513 samples.
const ORIGIN: [i32; 2] = [-256, -256];
const EXTENT: [u32; 2] = [512, 512];

/// The seed of the heights' draws, `terrain` in ASCII.
const SEED: u64 = 0x7465_7272_6169_6e00;

/// The stream of the heights' draws.
const STREAM: &str = "terrain.height";

/// Each octave's period, in metres, a power of two, and its amplitude, in metres, octave 0
/// first.
const OCTAVES: [(i32, f64); 4] = [(128, 8.0), (64, 4.0), (32, 1.0), (16, 0.25)];

/// The scene's sources, in byte order of the paths: the scene source, then the heights file.
pub(crate) fn sources() -> Vec<Source> {
    vec![scene(PATH, SCENE_GUID, &[], None), heights_file()]
}

/// The heights file, which every scene on the terrain writes.
pub(crate) fn heights_file() -> Source {
    Source { path: HEIGHTS.to_owned(), bytes: heights().encode() }
}

/// What one region of a scene on the terrain holds beyond the terrain.
pub(crate) struct Held<'a> {
    /// The region's cell.
    pub(crate) cell: [i32; 2],
    /// Its `spawnable`, indices into the scene's meshes.
    pub(crate) spawnable: &'a [u32],
    /// Its `assets`, by name.
    pub(crate) assets: &'a [&'a str],
}

/// The digest of each source, by its path, in byte order (`README.md`, "Digests"). The
/// scene has no values.
pub(crate) fn digests() -> Vec<(String, u64)> {
    digests_of(sources())
}

/// The digest of each of `sources`, in their order: the digests of a scene with no values.
pub(crate) fn digests_of(sources: Vec<Source>) -> Vec<(String, u64)> {
    let digest = |source: Source| {
        let digest = digest(&source.path, &source.bytes);
        (source.path, digest)
    };
    sources.into_iter().map(digest).collect()
}

/// The scene source at `path` of a scene on the terrain, `terrain` itself or `walkers`: the
/// scene's GUID and its `meshes`, no placement and no `collision`; the terrain; the sixteen
/// regions, each of an empty `spawnable` and no `assets` but for the one `held` names. A
/// region's GUID is the scene's with its index plus two as its last byte, and its seed its
/// index plus one.
pub(crate) fn scene(path: &str, guid: &str, meshes: &[&str], held: Option<&Held<'_>>) -> Source {
    let regions = CELLS
        .iter()
        .enumerate()
        .map(|(index, &[x, y])| {
            let held = held.filter(|held| held.cell == [x, y]);
            let spawnable = held.map_or(&[][..], |held| held.spawnable);
            let mut region = vec![
                ("guid", Json::String(region_guid(guid, index))),
                ("cell", Json::Array(vec![Json::Number(f64::from(x)), Json::Number(f64::from(y))])),
                ("seed", Json::Integer(index as u64 + 1)),
                ("spawnable", Json::Array(spawnable.iter().map(|&at| Json::integer(at)).collect())),
            ];
            if let Some(held) = held {
                region.push(("assets", strings(held.assets)));
            }
            Json::Object(region)
        })
        .collect();
    let document = Json::Object(vec![
        ("scene", Json::string(guid)),
        ("side", Json::integer(SIDE)),
        ("meshes", strings(meshes)),
        ("terrain", Json::Object(vec![("heights", Json::string(HEIGHTS))])),
        ("regions", Json::Array(regions)),
        ("placements", Json::Array(Vec::new())),
    ]);
    Source { path: path.to_owned(), bytes: document.text().into_bytes() }
}

/// The GUID of region `index` of the scene on the terrain whose own is `guid`.
fn region_guid(guid: &str, index: usize) -> String {
    format!("{}{:02x}", &guid[..30], index + 2)
}

/// The ID the cook gives the region at `cell` of the scene on the terrain whose GUID is
/// `guid`: the xxh64, seed zero, of its GUID's sixteen bytes. `None` for a cell of no region.
pub(crate) fn region_id(guid: &str, cell: [i32; 2]) -> Option<u64> {
    let index = CELLS.iter().position(|&at| at == cell)?;
    let guid = u128::from_str_radix(&region_guid(guid, index), 16).expect("hexadecimal digits");
    Some(xxh64(&guid.to_be_bytes(), 0))
}

/// An array of strings.
fn strings(values: &[&str]) -> Json {
    Json::Array(values.iter().map(|&value| Json::string(value)).collect())
}

/// The heights: at each lattice point, row by row of ascending z, each row of ascending x,
/// the sum over the octaves, octave 0 first, of the amplitude times the corners of the
/// point's cell of the octave blended by the smoothed fractions, each operation in `Scalar`
/// in the order written, and the sum narrowed once.
fn heights() -> HeightSource {
    let tables: [Corners; 4] = core::array::from_fn(Corners::new);
    let [width, depth] = EXTENT.map(|extent| extent as usize + 1);
    let mut samples = Vec::with_capacity(width * depth);
    for z in ORIGIN[1]..=ORIGIN[1] + EXTENT[1] as i32 {
        for x in ORIGIN[0]..=ORIGIN[0] + EXTENT[0] as i32 {
            let mut sum = Scalar::ZERO;
            for (table, &(period, amplitude)) in tables.iter().zip(&OCTAVES) {
                // `floor(x / period)` and the fraction past it, exact: the period is a power
                // of two and the point an integer.
                let (cx, cz) = (x.div_euclid(period), z.div_euclid(period));
                let fraction = |at: i32, cell: i32| {
                    Scalar::from_i32(at - cell * period) / Scalar::from_i32(period)
                };
                let (sx, sz) = (smooth(fraction(x, cx)), smooth(fraction(z, cz)));
                let [c00, c10, c01, c11] =
                    [[0, 0], [1, 0], [0, 1], [1, 1]].map(|[dx, dz]| table.at(cx + dx, cz + dz));
                let blended = c00.lerp(c10, sx).lerp(c01.lerp(c11, sx), sz);
                sum += Scalar::from_f64(amplitude) * blended;
            }
            samples.push(sum.to_f32());
        }
    }
    HeightSource::new(ORIGIN, EXTENT, samples).expect("the heights are within the rules")
}

/// `t * t * (3 - 2 * t)`, in that order.
fn smooth(t: Scalar) -> Scalar {
    t * t * (Scalar::from_f64(3.0) - Scalar::TWO * t)
}

/// One octave's corner values, `2 * unit(draw) - 1`, for every corner the heights reach: a
/// table, so that each draw is made once; a draw depends on its key alone, so the table
/// holds what drawing at each point would.
struct Corners {
    /// The first corner's cell.
    first: [i32; 2],
    /// The corners along x.
    width: usize,
    /// The values, row by row of ascending z, each row of ascending x.
    values: Vec<Scalar>,
}

impl Corners {
    /// The table of octave `octave`.
    fn new(octave: usize) -> Self {
        let (period, _) = OCTAVES[octave];
        let first = ORIGIN.map(|origin| origin.div_euclid(period));
        let last = [0, 1].map(|axis| (ORIGIN[axis] + EXTENT[axis] as i32).div_euclid(period) + 1);
        let width = (last[0] - first[0] + 1) as usize;
        let mut values = Vec::new();
        for cz in first[1]..=last[1] {
            for cx in first[0]..=last[0] {
                let draw = unit(SEED, STREAM, key(cx, cz), octave as u32);
                values.push(Scalar::TWO * draw - Scalar::ONE);
            }
        }
        Self { first, width, values }
    }

    /// The value at the corner `(cx, cz)`.
    fn at(&self, cx: i32, cz: i32) -> Scalar {
        let [i, j] = [cx - self.first[0], cz - self.first[1]].map(|offset| offset as usize);
        self.values[j * self.width + i]
    }
}

/// A corner's key, as a region's cell is keyed (`README.md`, "Determinism"): `x` in the high
/// 32 bits and `z` in the low, each its `i32`'s two's-complement bits.
fn key(x: i32, z: i32) -> u64 {
    (u64::from(x as u32) << 32) | u64::from(z as u32)
}
