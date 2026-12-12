//! `field-500k`, its reduced form and the streaming scene (`README.md`, "The field"): the
//! parameters, the mesh sources, the placements and the stations.

use lactose_core::{Error, ErrorKind, Result, xxh64};
use lactose_math::render::RenderPosition;
use lactose_math::{Quat, Scalar, Vec3};
use lactose_physics_api::Transform;
use lactose_renderer::{Mesh, MeshLevel, Projection, ViewData};
use lactose_rhi_api::Extent;

use crate::Source;
use crate::draw;
use crate::mesh::{self, Grid, Shape};
use crate::scene;

/// The meshes of a field, each its own source, sixteen for each of the four pipelines a
/// static mesh can reach.
pub const MESHES: u32 = 64;

/// How far a placement may be moved from its grid point along x and along z: a fraction of
/// the spacing, the draw's `[0, 1)` taken to `[-JITTER / 2, JITTER / 2)`.
const JITTER: Scalar = Scalar::from_f64(0.5);

/// The least semi-axis of a mesh, in metres, and the span a draw adds to it.
const AXIS_LEAST: Scalar = Scalar::from_f64(0.6);
const AXIS_SPAN: Scalar = Scalar::from_f64(0.8);

/// The least channel of a mesh's base colour, and the span a draw adds to it.
const COLOUR_LEAST: Scalar = Scalar::from_f64(0.2);
const COLOUR_SPAN: Scalar = Scalar::from_f64(0.8);

/// The most triangles a level may ask for: a bound on a stray parameter, far past any
/// scene's need.
const TRIANGLES_MAX: u32 = 1 << 20;

/// The range of `field-500k`'s first weight, 1,000,000 triangles a station, which `field-5k`
/// and `streaming` keep (`README.md`, "The field").
const FIRST_RANGE: f32 = 1100.0;

/// The draws' streams (`README.md`, "Determinism").
const AXES: &str = "mesh.axes";
const COLOUR: &str = "mesh.colour";
const MESH: &str = "placement.mesh";
const SHIFT: &str = "placement.jitter";
const YAW: &str = "placement.yaw";

/// A field of instances on a jittered grid (decision 5.1 of the milestone 3 plan): every
/// parameter of its weight is a field here, and each moves the sources the README names for
/// it and no other.
#[derive(Clone, PartialEq, Debug)]
pub struct Field {
    /// The seed every draw is keyed by.
    pub seed: u64,
    /// The instances, at least one.
    pub instances: u32,
    /// How many of the instances move, at most `instances`, spread evenly through the
    /// placements' order.
    pub moving: u32,
    /// The distance between grid points, in metres, above zero.
    pub spacing: Scalar,
    /// The levels of detail of every mesh, finest first: one to `Mesh::LEVELS_MAX`.
    pub levels: Vec<Level>,
    /// The distance cull's range in metres, above zero and at most `ViewData::RANGE_MAX`.
    pub range: f32,
    /// The projection every station is seen through: `fov_y` between zero and pi, `near`
    /// above zero, and `far` above `near` and finite.
    pub projection: Projection,
    /// The target every station is drawn to, neither side zero.
    pub extent: Extent,
    /// The stations, each named once.
    pub stations: Vec<Station>,
    /// The edge of a region's square cell in the scene source, in metres, above zero
    /// (`README.md`, "The scene source").
    pub region: Scalar,
    /// The placement that migrates, if one does: a moving placement's index, whose mesh is
    /// the last, `MESHES - 1`, which no other placement draws (`README.md`, "The scene
    /// source").
    pub migrant: Option<u32>,
}

/// One level of detail of every mesh of a field.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Level {
    /// The level's triangles: even, at least 6, at most 2^20, and of the form `2 * s * r`
    /// with `r` rings and `s` segments, `s >= 3` and `2 * r * r <= s * r` (`README.md`,
    /// "The mesh sources").
    pub triangles: u32,
    /// The level's `MeshLevel::switch`: from zero to `MeshLevel::SWITCH_MAX`, and less than
    /// the level before's.
    pub switch: f32,
}

/// A place a field is read from: a name and `ViewData::orbit`'s pose.
#[derive(Clone, PartialEq, Debug)]
pub struct Station {
    /// The name, of lowercase ASCII letters, digits and `-`, and not empty.
    pub name: String,
    /// The point the camera orbits, in the simulation's space, finite.
    pub pivot: Vec3,
    /// The yaw in radians, finite: zero looks along -z.
    pub yaw: f32,
    /// The pitch in radians, from -pi/2 to pi/2: above zero looks up.
    pub pitch: f32,
    /// The distance from the pivot back to the eye in metres, zero or more and finite.
    pub boom: f32,
}

/// One instance of a field.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Placement {
    /// The mesh, an index below [`MESHES`]: the source `field/mesh-<NN>.gltf`, `NN` its two
    /// decimal digits.
    pub mesh: u32,
    /// Where the instance is and how it is turned.
    pub transform: Transform,
    /// The instance's scale.
    pub scale: Scalar,
    /// Whether the instance moves: it is then a row that extract carries, and no block
    /// holds it.
    pub moving: bool,
}

impl Field {
    /// `field-500k` with the defaults fitted to 500,000 triangles a station (D170's second
    /// addendum): 500,000 instances of which 50,000 move, at 4 m, three levels of 1,024, 128
    /// and 16 triangles switching at projected sizes 0.1 and 0.025, a range of 791 m, the
    /// stations `near`, `far` and `away`, regions of 256 m and no migrant (`README.md`, "The
    /// field").
    #[must_use]
    pub fn field_500k() -> Self {
        Self {
            seed: 1,
            instances: 500_000,
            moving: 50_000,
            spacing: Scalar::from_f64(4.0),
            levels: vec![
                Level { triangles: 1024, switch: 0.1 },
                Level { triangles: 128, switch: 0.025 },
                Level { triangles: 16, switch: 0.0 },
            ],
            range: 791.0,
            projection: Projection { fov_y: core::f32::consts::FRAC_PI_3, near: 0.1, far: 4000.0 },
            extent: Extent { width: 2560, height: 1440 },
            stations: vec![
                station("near", at(0.0, 1.7, -740.0), 0.0, 0.0),
                station("far", at(0.0, 0.0, 1150.0), -0.3, 300.0),
                station("away", at(0.0, 1.7, -1430.0), 0.0, 0.0),
            ],
            region: Scalar::from_f64(256.0),
            migrant: None,
        }
    }

    /// `field-5k`: `field-500k` with 5,000 instances of which 500 move, and the range and
    /// the stations of `field-500k`'s first weight, which it keeps; the rest unchanged. Its
    /// mesh sources are `field-500k`'s.
    #[must_use]
    pub fn field_5k() -> Self {
        Self {
            instances: 5_000,
            moving: 500,
            range: FIRST_RANGE,
            stations: first_stations(),
            ..Self::field_500k()
        }
    }

    /// `streaming`: 40,000 instances of which 4,000 move, at 4 m, in regions of 128 m, the
    /// station `near` of `field-500k`'s first weight alone, at that weight's range, and the
    /// migrant placement 9, the first that moves (`README.md`, "The scene source"); the rest
    /// is `field-500k`'s.
    #[must_use]
    pub fn streaming() -> Self {
        let near = first_stations().into_iter().filter(|station| station.name == "near");
        Self {
            instances: 40_000,
            moving: 4_000,
            range: FIRST_RANGE,
            stations: near.collect(),
            region: Scalar::from_f64(128.0),
            migrant: Some(9),
            ..Self::field_500k()
        }
    }

    /// The field of the scene `name`, one of [`SCENES`](crate::SCENES). `NotFound` for
    /// another name.
    pub fn named(name: &str) -> Result<Self> {
        match name {
            "field-500k" => Ok(Self::field_500k()),
            "field-5k" => Ok(Self::field_5k()),
            "streaming" => Ok(Self::streaming()),
            _ => Err(Error::new(ErrorKind::NotFound, format!("no scene `{name}`"))),
        }
    }

    /// Refuses parameters outside the rules their fields state (`InvalidData`, naming the
    /// parameter).
    pub fn validate(&self) -> Result<()> {
        let invalid = |message: String| Err(Error::new(ErrorKind::InvalidData, message));
        if self.instances == 0 || self.moving > self.instances {
            return invalid(format!(
                "{} instances of which {} move: at least one, and no more moving",
                self.instances, self.moving
            ));
        }
        if !(self.spacing.is_finite() && self.spacing > Scalar::ZERO) {
            return invalid(format!("a spacing of {:?} m, where it is above zero", self.spacing));
        }
        if !(self.region.is_finite() && self.region > Scalar::ZERO) {
            return invalid(format!("a region of {:?} m, where it is above zero", self.region));
        }
        if let Some(migrant) = self.migrant
            && !(migrant < self.instances && self.moves(migrant))
        {
            return invalid(format!(
                "a migrant placement {migrant}, where it is one of the {} instances that moves",
                self.instances
            ));
        }
        let levels = self.levels.len();
        if levels == 0 || levels > Mesh::LEVELS_MAX as usize {
            return invalid(format!("{levels} levels, where a mesh has 1 to {}", Mesh::LEVELS_MAX));
        }
        let mut before = f32::INFINITY;
        for (index, level) in self.levels.iter().enumerate() {
            if level.triangles > TRIANGLES_MAX || Grid::of(level.triangles).is_none() {
                return invalid(format!(
                    "level {index}: {} triangles, where a level has an even count from 6 to \
                     {TRIANGLES_MAX} that an ellipsoid's rings and segments make",
                    level.triangles
                ));
            }
            let switch = level.switch;
            if !((0.0..=MeshLevel::SWITCH_MAX).contains(&switch) && switch < before) {
                return invalid(format!(
                    "level {index}: a switch of {switch}, where it is from 0 to {} and less than \
                     the level before's",
                    MeshLevel::SWITCH_MAX
                ));
            }
            before = switch;
        }
        if !(self.range > 0.0 && self.range <= ViewData::RANGE_MAX) {
            return invalid(format!(
                "a range of {} m, where it is above zero and finite",
                self.range
            ));
        }
        let Projection { fov_y, near, far } = self.projection;
        let fov = 0.0 < fov_y && fov_y < core::f32::consts::PI;
        if !(fov && 0.0 < near && near < far && far.is_finite()) {
            return invalid(format!(
                "a projection of `fov_y` {fov_y}, `near` {near} m and `far` {far} m, where \
                 `fov_y` is between zero and pi, `near` above zero and `far` above `near` and \
                 finite"
            ));
        }
        let Extent { width, height } = self.extent;
        if width == 0 || height == 0 {
            return invalid(format!("an extent of {width} by {height}, where neither is zero"));
        }
        for (at, station) in self.stations.iter().enumerate() {
            let name = &station.name;
            let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
            if name.is_empty() || !name.chars().all(allowed) {
                return invalid(format!(
                    "a station named `{name}`: lowercase letters, digits and `-`"
                ));
            }
            if self.stations[..at].iter().any(|other| other.name == *name) {
                return invalid(format!("two stations named `{name}`"));
            }
            let Station { pivot, yaw, pitch, boom, .. } = *station;
            let quarter = core::f32::consts::FRAC_PI_2;
            let pitched = (-quarter..=quarter).contains(&pitch);
            if !(pivot.is_finite()
                && yaw.is_finite()
                && pitched
                && (0.0..f32::INFINITY).contains(&boom))
            {
                return invalid(format!(
                    "station `{name}`: a pivot of {pivot:?}, a yaw of {yaw}, a pitch of {pitch} \
                     and a boom of {boom} m, where the pivot and the yaw are finite, the pitch \
                     is from -pi/2 to pi/2 and the boom is zero or more and finite"
                ));
            }
        }
        Ok(())
    }

    /// The field's sources, in byte order of the paths: the scene source `field.scene`, and
    /// for each mesh `NN` from `00` to `63`, `field/mesh-NN.gltf` and the buffer beside it,
    /// `field/mesh-NN.bin`. The mesh sources depend on the seed and the levels alone.
    /// `InvalidData` for a migrant whose destination holds no region.
    pub fn sources(&self) -> Result<Vec<Source>> {
        let mut sources = self.mesh_sources()?;
        sources.push(scene::source(self, &self.placements()?)?);
        sources.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        Ok(sources)
    }

    /// The mesh sources of [`sources`](Self::sources), in byte order of the paths.
    pub(crate) fn mesh_sources(&self) -> Result<Vec<Source>> {
        self.validate()?;
        let levels: Vec<(Grid, f32)> = self
            .levels
            .iter()
            .map(|level| (Grid::of(level.triangles).expect("validated"), level.switch))
            .collect();
        let mut sources = Vec::with_capacity(2 * MESHES as usize);
        for index in 0..MESHES {
            let stem = mesh_stem(index);
            let bin = format!("{stem}.bin");
            let file = bin.rsplit('/').next().expect("a file name");
            let (text, buffer) = mesh::source(&self.shape(index), &levels, file);
            sources.push(Source { path: format!("{stem}.gltf"), bytes: text });
            sources.push(Source { path: bin, bytes: buffer });
        }
        sources.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        Ok(sources)
    }

    /// The placements, in the order a block holds them: instance `i` at column `i %
    /// columns` and row `i / columns` of a grid `columns = ceil(sqrt(instances))` wide,
    /// centred on the origin, moved by its jitter, turned about +y by its yaw, with its mesh
    /// drawn and a scale of one (`README.md`, "The field").
    pub fn placements(&self) -> Result<Vec<Placement>> {
        self.validate()?;
        let grid = self.grid();
        Ok((0..self.instances).map(|index| self.placement(grid, index)).collect())
    }

    /// The grid's columns, and the column and the row of its centre.
    fn grid(&self) -> (u32, Scalar, Scalar) {
        let root = self.instances.isqrt();
        let columns = if root * root < self.instances { root + 1 } else { root };
        let rows = self.instances.div_ceil(columns);
        let centre = |count: u32| Scalar::from_u32(count - 1) * Scalar::HALF;
        (columns, centre(columns), centre(rows))
    }

    /// Placement `index` on `grid`, [`grid`](Self::grid)'s, from its own draws alone.
    fn placement(&self, grid: (u32, Scalar, Scalar), index: u32) -> Placement {
        let (columns, middle_x, middle_z) = grid;
        let key = u64::from(index);
        let shift = |number| (draw::unit(self.seed, SHIFT, key, number) - Scalar::HALF) * JITTER;
        let x = (Scalar::from_u32(index % columns) - middle_x + shift(0)) * self.spacing;
        let z = (Scalar::from_u32(index / columns) - middle_z + shift(1)) * self.spacing;
        let yaw = draw::unit(self.seed, YAW, key, 0) * Scalar::TAU;
        // The migrant's mesh is the last, and no other placement draws it.
        let mesh = match self.migrant {
            Some(migrant) if migrant == index => MESHES - 1,
            Some(_) => draw::choice(self.seed, MESH, key, 0, MESHES - 1),
            None => draw::choice(self.seed, MESH, key, 0, MESHES),
        };
        Placement {
            mesh,
            transform: Transform::new(Vec3::new(x, Scalar::ZERO, z), Quat::from_rotation_y(yaw)),
            scale: Scalar::ONE,
            moving: self.moves(index),
        }
    }

    /// Whether placement `index` moves: exactly `moving` of them, evenly spread, where
    /// `floor(i * moving / instances)` steps.
    fn moves(&self, index: u32) -> bool {
        let (key, n, m) = (u64::from(index), u64::from(self.instances), u64::from(self.moving));
        (key + 1) * m / n > key * m / n
    }

    /// The view of `station`: `ViewData::orbit` of its pose, the pivot through
    /// `RenderPosition::from_sim`, with the field's projection, extent and range.
    #[must_use]
    pub fn view(&self, station: &Station) -> ViewData {
        let pivot = RenderPosition::from_sim(station.pivot);
        let Station { yaw, pitch, boom, .. } = *station;
        ViewData::orbit(pivot, yaw, pitch, boom, self.projection, self.extent, self.range)
    }

    /// Each source's digest, files and values, in byte order of their names (`README.md`,
    /// "Digests"): each file of [`sources`](Self::sources) by its path, the placements as
    /// `values/placements` and each station as `values/stations/<name>`.
    pub fn digests(&self) -> Result<Vec<(String, u64)>> {
        let mut digests: Vec<(String, u64)> = self
            .sources()?
            .into_iter()
            .map(|source| {
                let digest = digest(&source.path, &source.bytes);
                (source.path, digest)
            })
            .collect();
        let placements = self.placements()?;
        let name = "values/placements";
        digests.push((name.to_owned(), digest(name, &placement_bytes(&placements))));
        for station in &self.stations {
            let name = format!("values/stations/{}", station.name);
            let digest = digest(&name, &self.station_bytes(station));
            digests.push((name, digest));
        }
        digests.sort_unstable();
        Ok(digests)
    }

    /// Mesh `index`'s shape: three semi-axes and three colour channels drawn, and its
    /// pipeline, `index % 4`, by the bits `Pipeline` gives them.
    fn shape(&self, index: u32) -> Shape {
        let key = u64::from(index);
        let axes = core::array::from_fn(|axis| {
            let number = u32::try_from(axis).expect("three axes");
            AXIS_LEAST + draw::unit(self.seed, AXES, key, number) * AXIS_SPAN
        });
        let colour = core::array::from_fn(|channel| {
            let number = u32::try_from(channel).expect("three channels");
            COLOUR_LEAST + draw::unit(self.seed, COLOUR, key, number) * COLOUR_SPAN
        });
        Shape { axes, colour, masked: index & 1 != 0, two_sided: index & 2 != 0 }
    }

    /// A station's value bytes: the pivot's three scalars' canonical bits, the yaw, the
    /// pitch and the boom, then the range, the projection's `fov_y`, `near` and `far`, and
    /// the extent's width and height, every one little-endian.
    fn station_bytes(&self, station: &Station) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(60);
        for coordinate in station.pivot.to_array() {
            bytes.extend_from_slice(&coordinate.to_canonical_bits().to_le_bytes());
        }
        let Projection { fov_y, near, far } = self.projection;
        for float in [station.yaw, station.pitch, station.boom, self.range, fov_y, near, far] {
            bytes.extend_from_slice(&float.to_bits().to_le_bytes());
        }
        bytes.extend_from_slice(&self.extent.width.to_le_bytes());
        bytes.extend_from_slice(&self.extent.height.to_le_bytes());
        bytes
    }
}

/// The stations of `field-500k`'s first weight, 1,000,000 triangles a station, which
/// `field-5k` and `streaming` keep (`README.md`, "The field").
fn first_stations() -> Vec<Station> {
    vec![
        station("near", at(0.0, 1.7, 0.0), 0.0, 0.0),
        station("far", at(0.0, 0.0, 1150.0), -0.3, 300.0),
        station("away", at(0.0, 1.7, -1430.0), 0.0, 0.0),
    ]
}

/// A point of the simulation's space, in metres.
fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(Scalar::from_f64(x), Scalar::from_f64(y), Scalar::from_f64(z))
}

/// A station that looks along -z: a yaw of zero.
fn station(name: &str, pivot: Vec3, pitch: f32, boom: f32) -> Station {
    Station { name: name.to_owned(), pivot, yaw: 0.0, pitch, boom }
}

/// The path of mesh `index` below the sources, without its ending.
pub(crate) fn mesh_stem(index: u32) -> String {
    format!("field/mesh-{index:02}")
}

/// The placements' value bytes: for each in order, the mesh as a `u32`, the translation's
/// three and the rotation's four scalars and the scale, each its canonical bits, and one
/// byte, 1 for a moving placement and 0 for a static one, every one little-endian.
fn placement_bytes(placements: &[Placement]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(69 * placements.len());
    for placement in placements {
        bytes.extend_from_slice(&placement.mesh.to_le_bytes());
        let translation = placement.transform.translation.to_array();
        let rotation = placement.transform.rotation.to_array();
        for scalar in translation.into_iter().chain(rotation).chain([placement.scale]) {
            bytes.extend_from_slice(&scalar.to_canonical_bits().to_le_bytes());
        }
        bytes.push(u8::from(placement.moving));
    }
    bytes
}

/// The digest of the source `name` of `bytes`: the xxh64, seed zero, of the name's length
/// as a little-endian `u64`, the name, the bytes' length as a little-endian `u64` and the
/// bytes.
fn digest(name: &str, bytes: &[u8]) -> u64 {
    let mut whole = Vec::with_capacity(16 + name.len() + bytes.len());
    whole.extend_from_slice(&(name.len() as u64).to_le_bytes());
    whole.extend_from_slice(name.as_bytes());
    whole.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
    whole.extend_from_slice(bytes);
    xxh64(&whole, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each placement and each shape is a function of its index: computed one at a time
    /// from the last to the first, they are those computed in order.
    #[test]
    fn a_placement_does_not_depend_on_the_draws_before_it() {
        let field = Field { instances: 300, moving: 30, ..Field::field_5k() };
        let placements = field.placements().unwrap();
        let shapes: Vec<_> = (0..MESHES).map(|index| field.shape(index).colour).collect();
        let grid = field.grid();
        for index in (0..300).rev() {
            assert_eq!(field.placement(grid, index), placements[index as usize], "{index}");
        }
        for index in (0..MESHES).rev() {
            assert_eq!(field.shape(index).colour, shapes[index as usize], "{index}");
        }
    }

    #[test]
    fn exactly_the_moving_count_moves_evenly_spread() {
        for (instances, moving) in [(10, 0), (10, 10), (10, 3), (5_000, 500), (7, 6)] {
            let field = Field { instances, moving, ..Field::field_5k() };
            let placements = field.placements().unwrap();
            let moved: Vec<usize> =
                placements.iter().enumerate().filter(|(_, p)| p.moving).map(|(i, _)| i).collect();
            assert_eq!(moved.len(), moving as usize, "{instances} {moving}");
            if moving > 1 {
                let gaps = moved.windows(2).map(|pair| pair[1] - pair[0]);
                let step = instances as usize / moving as usize;
                assert!(gaps.into_iter().all(|gap| gap == step || gap == step + 1), "{moved:?}");
            }
        }
    }
}
