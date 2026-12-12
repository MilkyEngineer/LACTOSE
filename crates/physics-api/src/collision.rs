//! A region's static collision (architecture sections 9.4, 10 and 13; D174): the
//! `CollisionMesh` asset kind, the cooked form it is decoded from, the two traits a backend
//! implements to build one and to answer queries of it, and what [`Physics`] reports of the
//! collisions its solver holds.
//!
//! `README.md`, "A region's collision", is the full statement. The sync's collision pass is
//! in `sync.rs`, and a backend's builder and binding are its own (`lactose-physics-rapier`'s
//! `mesh_builder()`).
//!
//! [`Physics`]: crate::Physics

use std::any::Any;
use std::sync::Arc;

use lactose_asset_api::{
    Asset, AssetId, AssetKind, AssetRef, AssetVersion, Loader, SimulationAsset,
};
use lactose_core::{Error, ErrorKind, NetId, Result, StableKey, xxh64};
use lactose_ecs::RegionId;
use lactose_math::{Canonical, Scalar, Vec3};

use crate::components::CollisionGroups;
use crate::query::Ray;

/// The sixteen lowercase hexadecimal digits of `value`, most significant first.
const fn hex(value: u64) -> [u8; 16] {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = [0; 16];
    let mut index = 0;
    while index < 16 {
        out[index] = DIGITS[((value >> (60 - 4 * index)) & 0xf) as usize];
        index += 1;
    }
    out
}

/// `prefix`, then `middle`, then `suffix`, in an array of exactly their length.
const fn joined<const N: usize>(prefix: &[u8], middle: &[u8], suffix: &[u8]) -> [u8; N] {
    assert!(prefix.len() + middle.len() + suffix.len() == N);
    let mut out = [0; N];
    let mut at = 0;
    let mut index = 0;
    while index < prefix.len() {
        out[at] = prefix[index];
        at += 1;
        index += 1;
    }
    index = 0;
    while index < middle.len() {
        out[at] = middle[index];
        at += 1;
        index += 1;
    }
    index = 0;
    while index < suffix.len() {
        out[at] = suffix[index];
        at += 1;
        index += 1;
    }
    out
}

/// The bytes of [`collision_name`].
const fn name_bytes(region: RegionId) -> [u8; 34] {
    joined(b"regions/", &hex(region.0), b".collision")
}

/// The name the cook publishes a region's collision under: `regions/`, the region's ID as
/// sixteen lowercase hexadecimal digits, `.collision`; `regions/000000000000002a.collision`
/// for region 42. The one rule by which a region names its static collision: the cook gives
/// the region's one [`CollisionMesh`] this name, and every reader asks a table for
/// [`collision_asset`] of the region and for nothing else.
#[must_use]
pub fn collision_name(region: RegionId) -> String {
    String::from_utf8_lossy(&name_bytes(region)).into_owned()
}

/// The asset a region's static collision is: `AssetId::from_name` of [`collision_name`].
/// A region whose table does not hold it has no static collision; the physics sync, a
/// prediction world and the boom all find a region's collision by this reference in the
/// region's pinned table, so nothing scans a table for the kind and nothing is told the
/// reference from outside the recorded state.
#[must_use]
pub const fn collision_asset(region: RegionId) -> AssetRef<CollisionMesh> {
    AssetRef::new(AssetId::from_bits(xxh64(&name_bytes(region), 0)))
}

/// The key a region's collision has in a solver, in a query's hit and in an event's
/// `other`: `StableKey::Net(NetId::cooked(h))`, where `h` is `xxh64` with seed zero of the
/// bytes `physics::region_collision` followed by the region's ID as eight little-endian
/// bytes. A cooked key, so no runtime-spawned, predicted or placeholder key equals it; it
/// names no entity, and [`Physics::collision_region`](crate::Physics::collision_region)
/// gives the region back. A row whose key equals a bound collision's is never a body
/// (`README.md`, "A region's collision").
#[must_use]
pub const fn collision_key(region: RegionId) -> StableKey {
    let bytes: [u8; 33] = joined(b"physics::region_collision", &region.0.to_le_bytes(), b"");
    StableKey::Net(NetId::cooked(xxh64(&bytes, 0)))
}

/// What every triangle of a [`CollisionMesh`] is to the solver and to a query: one surface
/// for the whole mesh. A region's collision is solid, never a sensor, and asks for no
/// events: an event about a pair it is in goes to the other side alone.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MeshSurface {
    /// The friction coefficient, combined with the other collider's as
    /// [`Collider::friction`](crate::Collider::friction) is. Finite, zero or positive.
    pub friction: Scalar,
    /// The restitution coefficient, zero for no bounce. Finite, zero or positive.
    pub restitution: Scalar,
    /// Who the mesh touches, and which queries see it. Every value passes.
    pub groups: CollisionGroups,
}

impl Default for MeshSurface {
    /// Friction one half, no restitution, every group: [`Collider::new`]'s.
    ///
    /// [`Collider::new`]: crate::Collider::new
    fn default() -> Self {
        Self { friction: Scalar::HALF, restitution: Scalar::ZERO, groups: CollisionGroups::ALL }
    }
}

/// A collision mesh as the cook writes it and the loader decodes it: triangles over
/// vertices in simulation space, the space `Transform::translation` is in, and one surface.
/// It holds no acceleration structure: the loader builds that (D174), and the built asset
/// keeps this value's content only as the structure holds it.
///
/// The cooked byte form, `FORMAT_VERSION` one, is this crate's both ways ([`encode`] and
/// [`decode`]); `README.md`, "A region's collision", states it field by field.
///
/// [`encode`]: Self::encode
/// [`decode`]: Self::decode
#[derive(Clone, PartialEq, Debug, Default)]
pub struct MeshSource {
    /// The vertices, in simulation space.
    pub vertices: Vec<Vec3>,
    /// The triangles, each three indices into `vertices`. Their order is the cook's: this
    /// crate neither reorders nor welds, and the built structure is a function of it.
    pub triangles: Vec<[u32; 3]>,
    /// The mesh's one surface.
    pub surface: MeshSurface,
}

impl MeshSource {
    /// Whether every builder accepts the mesh: the one implementation of the mesh rules,
    /// called by [`encode`](Self::encode), by the loader after [`decode`](Self::decode) and
    /// by a cook step before it writes. In this order, the first failure the answer, each
    /// `InvalidData` naming what failed and, for a vertex or a triangle, its index:
    /// `surface.friction` then `surface.restitution` finite and zero or positive (`-0.0`
    /// counts as zero); at least one triangle; at most `u32::MAX` vertices and at most
    /// `u32::MAX` triangles; every component of every vertex finite and then at most
    /// `f32::MAX` in magnitude, in vertex order; then
    /// for each triangle in order, every index below the vertex count, and its three
    /// vertices three distinct points: no two of them equal in all three components
    /// (`-0.0` equals `0.0`), so a triangle that repeats an index or names two equal
    /// vertices is refused. A triangle of three distinct collinear points, a vertex no
    /// triangle names and two equal triangles are accepted. Every comparison is an integer
    /// or an IEEE comparison and nothing is computed, so the answer is the same on every
    /// host.
    pub fn validate(&self) -> Result<()> {
        for (field, value) in [
            ("MeshSurface::friction", self.surface.friction),
            ("MeshSurface::restitution", self.surface.restitution),
        ] {
            if !value.is_finite() {
                return Err(invalid(format!("`{field}` is not finite")));
            }
            if value < Scalar::ZERO {
                return Err(invalid(format!("`{field}` is not zero or positive")));
            }
        }
        if self.triangles.is_empty() {
            return Err(invalid("`MeshSource::triangles` holds no triangle".into()));
        }
        let count = self.vertices.len();
        if u32::try_from(count).is_err() {
            return Err(invalid(format!("`MeshSource::vertices` holds {count}, over `u32::MAX`")));
        }
        if u32::try_from(self.triangles.len()).is_err() {
            return Err(invalid(format!(
                "`MeshSource::triangles` holds {}, over `u32::MAX`",
                self.triangles.len()
            )));
        }
        for (index, vertex) in self.vertices.iter().enumerate() {
            for (component, axis) in vertex.to_array().into_iter().zip(AXES) {
                if !component.is_finite() {
                    return Err(invalid(format!(
                        "`MeshSource::vertices[{index}].{axis}` is not finite"
                    )));
                }
                if component > COMPONENT_MAX || component < -COMPONENT_MAX {
                    return Err(invalid(format!(
                        "`MeshSource::vertices[{index}].{axis}` is over `f32::MAX` in magnitude"
                    )));
                }
            }
        }
        for (index, triangle) in self.triangles.iter().enumerate() {
            if let Some(&corner) = triangle.iter().find(|&&corner| corner as usize >= count) {
                return Err(invalid(format!(
                    "`MeshSource::triangles[{index}]` names vertex {corner} of {count}"
                )));
            }
            // IEEE comparisons of finite components, in which `-0.0` equals `0.0`.
            let [a, b, c] = triangle.map(|corner| self.vertices[corner as usize]);
            if a == b || b == c || a == c {
                return Err(invalid(format!(
                    "`MeshSource::triangles[{index}]` names two equal vertices"
                )));
            }
        }
        Ok(())
    }

    /// Appends the cooked bytes of the mesh to `out`: what the cook's collision kind
    /// writes, and what a crate that exports a region's collision (the terrain's cook step)
    /// calls. Fails as [`validate`](Self::validate) does and then appends nothing, so every
    /// byte string it writes loads. Every scalar is written as its canonical bits, and a
    /// `-0.0`, in a vertex's component or in the surface's friction or restitution, as
    /// `0.0`: the cooked form holds no negative zero, since a built structure's bounds are
    /// minima and maxima of the vertices' components, and which zero a minimum of `0.0`
    /// and `-0.0` gives can differ between the pinned targets. So the bytes are a function
    /// of the value with each `-0.0` read as `0.0`, and equal on every host.
    pub fn encode(&self, out: &mut Vec<u8>) -> Result<()> {
        self.validate()?;
        out.reserve(cooked_len(self.vertices.len(), self.triangles.len()));
        out.extend_from_slice(&CollisionMesh::FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&SCALAR_BYTES.to_le_bytes());
        scalar(out, self.surface.friction);
        scalar(out, self.surface.restitution);
        out.extend_from_slice(&self.surface.groups.membership.to_le_bytes());
        out.extend_from_slice(&self.surface.groups.filter.to_le_bytes());
        // `validate` bounds both counts by `u32::MAX`.
        out.extend_from_slice(&(self.vertices.len() as u32).to_le_bytes());
        for vertex in &self.vertices {
            for component in vertex.to_array() {
                scalar(out, component);
            }
        }
        out.extend_from_slice(&(self.triangles.len() as u32).to_le_bytes());
        for triangle in &self.triangles {
            for corner in triangle {
                out.extend_from_slice(&corner.to_le_bytes());
            }
        }
        Ok(())
    }

    /// The mesh `bytes` hold: the reverse of [`encode`](Self::encode), bit for bit, reading
    /// integers and canonical bits and nothing else. Fails with `VersionMismatch` for
    /// another format version or scalar width, and with `InvalidData` for bytes that end
    /// inside a field, a count the remaining bytes cannot hold (refused before anything is
    /// allocated for it), bytes after the last triangle, and a scalar that is `-0.0`,
    /// which `encode` never writes, named by its field and, in a vertex, its index: the
    /// first of these in the bytes' order is the answer, and no value this returns holds a
    /// negative zero. Beyond that it does not validate: the loader calls
    /// [`validate`](Self::validate) next, which refuses the canonical NaN every NaN
    /// decodes to.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader { bytes };
        let version = reader.u32(|| "the format version".into())?;
        if version != CollisionMesh::FORMAT_VERSION {
            return Err(Error::new(
                ErrorKind::VersionMismatch,
                format!(
                    "a collision mesh of format version {version}; this build reads {}",
                    CollisionMesh::FORMAT_VERSION
                ),
            ));
        }
        let width = reader.u32(|| "the scalar width".into())?;
        if width != SCALAR_BYTES {
            return Err(Error::new(
                ErrorKind::VersionMismatch,
                format!(
                    "a collision mesh of {width}-byte scalars; this build's are {SCALAR_BYTES}"
                ),
            ));
        }
        let friction = reader.scalar(|| "`MeshSurface::friction`".into())?;
        let restitution = reader.scalar(|| "`MeshSurface::restitution`".into())?;
        let membership = reader.u32(|| "`CollisionGroups::membership`".into())?;
        let filter = reader.u32(|| "`CollisionGroups::filter`".into())?;
        let surface =
            MeshSurface { friction, restitution, groups: CollisionGroups::new(membership, filter) };
        let count = reader.count("`MeshSource::vertices`", 3 * Scalar::BYTES)?;
        let mut vertices = Vec::with_capacity(count);
        for index in 0..count {
            let mut components = [Scalar::ZERO; 3];
            for (component, axis) in components.iter_mut().zip(AXES) {
                *component = reader.scalar(|| format!("`MeshSource::vertices[{index}].{axis}`"))?;
            }
            vertices.push(Vec3::from_array(components));
        }
        let count = reader.count("`MeshSource::triangles`", 12)?;
        let mut triangles = Vec::with_capacity(count);
        for index in 0..count {
            let mut triangle = [0; 3];
            for corner in &mut triangle {
                *corner = reader.u32(|| format!("`MeshSource::triangles[{index}]`"))?;
            }
            triangles.push(triangle);
        }
        if !reader.bytes.is_empty() {
            return Err(invalid(format!(
                "{} bytes after the last triangle of a collision mesh",
                reader.bytes.len()
            )));
        }
        Ok(Self { vertices, triangles, surface })
    }
}

/// The cooked form's scalar width, S.
const SCALAR_BYTES: u32 = Scalar::BYTES as u32;

/// The names of a vertex's three components, in their order.
const AXES: [&str; 3] = ["x", "y", "z"];

/// The largest magnitude the mesh rules accept in a vertex's component. Past it a
/// difference of two components can overflow, and a build's or a query's answer then holds
/// a NaN whose bits are the host's; a cook's `f32` positions, widened, never reach it.
const COMPONENT_MAX: Scalar = Scalar::from_f32(f32::MAX);

/// The length of the cooked form of `vertices` vertices and `triangles` triangles:
/// `24 + 2S + 3SV + 12T`.
const fn cooked_len(vertices: usize, triangles: usize) -> usize {
    24 + 2 * Scalar::BYTES + 3 * Scalar::BYTES * vertices + 12 * triangles
}

fn invalid(message: String) -> Error {
    Error::new(ErrorKind::InvalidData, message)
}

/// Appends `value`'s canonical bits, a `-0.0` as `0.0`.
fn scalar(out: &mut Vec<u8>, value: Scalar) {
    // An IEEE comparison, true of both zeros: either is written as `0.0`.
    let value = if value == Scalar::ZERO { Scalar::ZERO } else { value };
    out.extend_from_slice(&value.to_canonical_bytes());
}

/// The canonical bits of `-0.0`.
const NEGATIVE_ZERO: lactose_math::ScalarBits = Scalar::from_f64(-0.0).to_canonical_bits();

/// The cooked form read field by field: integers and canonical bits, nothing computed.
struct Reader<'a> {
    bytes: &'a [u8],
}

impl Reader<'_> {
    /// The next `N` bytes; `field` names what they are for a refusal, and is called only
    /// then, so a mesh's thousands of fields allocate no name.
    fn take<const N: usize>(&mut self, field: impl Fn() -> String) -> Result<[u8; N]> {
        let Some((head, rest)) = self.bytes.split_first_chunk::<N>() else {
            return Err(invalid(format!("a collision mesh's bytes end inside {}", field())));
        };
        self.bytes = rest;
        Ok(*head)
    }

    fn u32(&mut self, field: impl Fn() -> String) -> Result<u32> {
        self.take(field).map(u32::from_le_bytes)
    }

    /// A scalar, which `field` names for a refusal.
    fn scalar(&mut self, field: impl Fn() -> String) -> Result<Scalar> {
        let value = Scalar::from_canonical_bytes(self.take(&field)?);
        if value.to_canonical_bits() == NEGATIVE_ZERO {
            return Err(invalid(format!(
                "{} is `-0.0`, which the cooked form never holds",
                field()
            )));
        }
        Ok(value)
    }

    /// A count of items of `width` bytes each, refused before anything is allocated for
    /// them if the bytes left cannot hold that many.
    fn count(&mut self, field: &str, width: usize) -> Result<usize> {
        let count = self.u32(|| format!("the length of {field}"))? as usize;
        if count.checked_mul(width).is_none_or(|needed| needed > self.bytes.len()) {
            return Err(invalid(format!(
                "{field} holds {count}, more than the {} bytes left can",
                self.bytes.len()
            )));
        }
        Ok(count)
    }
}

/// What a query of one [`CollisionMesh`] hit first.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MeshHit {
    /// How far along the ray, or how far the sphere travelled before touching, in world
    /// units.
    pub distance: Scalar,
    /// Where: the point on the mesh, in simulation space.
    pub point: Vec3,
    /// The unit normal there, pointing away from the mesh on the side the query came from.
    /// For a ray, the hit triangle's normal on the ray's side: a mesh is hit from both
    /// sides. For a sphere, the direction from `point` to the sphere's centre where it
    /// first touches; for a sphere that starts touching, a unit vector the backend chooses.
    pub normal: Vec3,
}

/// A collision mesh as a backend built it: the acceleration structure and the triangles in
/// the backend's own form, immutable from the moment [`MeshBuilder::build`] returns it.
///
/// One value is shared, by `Arc`, among the asset the store publishes, every solver it is
/// bound into, every copy of such a solver a prediction slot holds, and the boom's reader.
/// So an implementation holds no interior mutability, no cache and no scratch space: every
/// method takes `&self`, and any number of threads call them at once while solvers that
/// hold the same value step. A backend recognises its own by upcasting to `&dyn Any` and
/// downcasting.
pub trait BuiltMesh: Any + Send + Sync {
    /// The first triangle `ray` hits, from either side, or `None`. Called only with a ray
    /// the query-parameter rule accepts; the answer depends on the mesh and the ray alone.
    fn cast_ray(&self, ray: &Ray) -> Option<MeshHit>;

    /// The first triangle a sphere of `radius` centred at `center` touches as it moves
    /// along the unit vector `direction` for `max_distance`, or `None`; a sphere that
    /// starts touching answers a distance of zero. Called only with arguments the
    /// query-parameter rule accepts and a finite `radius` above zero.
    fn cast_sphere(
        &self,
        center: Vec3,
        radius: Scalar,
        direction: Vec3,
        max_distance: Scalar,
    ) -> Option<MeshHit>;

    /// `xxh64` with seed zero of a byte image the backend fixes of everything the build
    /// computed and holds: the structure's nodes, and the vertices and triangles as it
    /// stores them. Equal for equal sources on every host and thread; what a recording
    /// test records to show the build identical on three platforms, since a snapshot's
    /// bytes carry the mesh's reference and would not show a difference in it.
    fn structure_hash(&self) -> u64;
}

/// The backend's half of the loader: builds the structure a solver and a query read from
/// a decoded, validated [`MeshSource`]. `lactose-physics-rapier` exposes its own through
/// `mesh_builder()`; `app` hands it to [`CollisionMeshLoader::new`] and registers the
/// loader with the store, once for a process, so every world of the process shares what
/// one build made.
///
/// Inside the determinism boundary, on the loader's obligation
/// (`lactose_asset_api::SimulationAsset`): for equal sources it returns structures with
/// equal [`structure_hash`](BuiltMesh::structure_hash)es and equal answers on every host,
/// whichever thread calls it and whatever ran there before, with every float through the
/// backend's pinned math crates, no clock, no randomness, no thread identity and no global
/// state. It computes nothing that reaches the platform's math library: no mass, volume or
/// inertia of the mesh, and no per-vertex or per-edge normal (`README.md`, "The route to
/// `acos`").
pub trait MeshBuilder: Send + Sync + 'static {
    /// Builds `source`, which [`MeshSource::decode`] returned and [`MeshSource::validate`]
    /// accepted: no scalar of it is `-0.0`, and the obligation above is for such a source
    /// (a test that builds a source it made itself gives it none). Takes the source by
    /// value so the structure can keep its buffers: a loaded mesh is held once. It refuses
    /// no source `validate` accepts for the mesh's content; it fails as the backend's own
    /// construction fails, and never panics on a source.
    fn build(&self, source: MeshSource) -> Result<Arc<dyn BuiltMesh>>;
}

/// A region's static collision: one immutable cooked asset (architecture sections 9.4, 10
/// and 13; D174), read by the stepping world's solver, a prediction world's solver and the
/// boom's query through one shared [`BuiltMesh`].
///
/// A simulation asset, so a world reads it through its region's `PinnedTable` and nothing
/// else. The only way to make one is [`CollisionMeshLoader`]: every value was decoded,
/// validated and built before a store could publish it, and nothing about it changes
/// afterwards. It has no `&mut self` method and no interior mutability, and it is not
/// `Clone`: holders share it through the store's handles and the built structure's `Arc`.
pub struct CollisionMesh {
    surface: MeshSurface,
    cooked_len: u64,
    built: Arc<dyn BuiltMesh>,
}

impl Asset for CollisionMesh {
    const KIND: AssetKind = AssetKind::from_name("physics::collision_mesh");
    const FORMAT_VERSION: u32 = 1;
}

impl SimulationAsset for CollisionMesh {}

impl CollisionMesh {
    /// The mesh's one surface.
    #[must_use]
    pub fn surface(&self) -> MeshSurface {
        self.surface
    }

    /// The length of the cooked bytes the loader decoded: the store's size of this version
    /// (`lactose-asset-api`, a version's size), known from a pack's index before any load
    /// and equal on every host. The unit of
    /// [`PhysicsConfig::region_collision_bytes`](crate::PhysicsConfig::region_collision_bytes).
    #[must_use]
    pub fn cooked_len(&self) -> u64 {
        self.cooked_len
    }

    /// The structure the builder made, for the sync alone, which hands it to a backend's
    /// [`bind_collision`](crate::PhysicsBackend::bind_collision). Not public: a reader
    /// outside this crate that reached the `Arc` could keep a clone, which the holders
    /// rule would count (`README.md`, "Snapshot and rollback carry the reference"), and
    /// could call the structure's casts past the validation [`cast_ray`](Self::cast_ray)
    /// and [`cast_sphere`](Self::cast_sphere) do. A test reads how many hold it through
    /// [`conformance::holders`](crate::conformance::holders).
    #[must_use]
    pub(crate) fn built(&self) -> &Arc<dyn BuiltMesh> {
        &self.built
    }

    /// [`BuiltMesh::structure_hash`] of the built structure.
    #[must_use]
    pub fn structure_hash(&self) -> u64 {
        self.built.structure_hash()
    }

    /// The first triangle `ray` hits, from either side: the query the boom and any reader
    /// outside a world makes, of the asset alone. Answers nothing for a ray the
    /// query-parameter rule refuses (`README.md`, "Validity"), and applies no
    /// `CollisionGroups`: a caller that filters reads [`surface`](Self::surface). The
    /// answer depends on the mesh and the ray alone: equal on every host and from every
    /// thread, while any world that has the mesh bound steps.
    #[must_use]
    pub fn cast_ray(&self, ray: &Ray) -> Option<MeshHit> {
        let usable = ray.origin.is_finite() && sweep(ray.direction, ray.max_distance);
        if usable { self.built.cast_ray(ray) } else { None }
    }

    /// The first triangle a sphere of `radius` centred at `center` touches as it moves
    /// along the unit vector `direction` for `max_distance`; a sphere that starts touching
    /// answers a distance of zero. Answers nothing for a `center` that is not finite, a
    /// `direction` or `max_distance` the query-parameter rule refuses, and a `radius` that
    /// is not finite or not above zero. Otherwise as [`cast_ray`](Self::cast_ray).
    #[must_use]
    pub fn cast_sphere(
        &self,
        center: Vec3,
        radius: Scalar,
        direction: Vec3,
        max_distance: Scalar,
    ) -> Option<MeshHit> {
        let usable = center.is_finite()
            && sweep(direction, max_distance)
            && radius.is_finite()
            && radius > Scalar::ZERO;
        if usable { self.built.cast_sphere(center, radius, direction, max_distance) } else { None }
    }
}

/// The query-parameter rule on a sweep (`README.md`, "Validity"): a direction that
/// normalises, and a `max_distance` finite and zero or positive.
fn sweep(direction: Vec3, max_distance: Scalar) -> bool {
    direction.is_finite()
        && direction.try_normalize().is_some()
        && max_distance.is_finite()
        && max_distance >= Scalar::ZERO
}

/// The loader of [`CollisionMesh`]: decodes, validates and builds. `app` registers one
/// with its store in every binary whose worlds read a region's collision
/// (`ErasedLoader::new(CollisionMeshLoader::new(lactose_physics_rapier::mesh_builder()))`),
/// and a binary without it publishes the kind from the index, which every typed read
/// refuses (`Unsupported`), so the region's collision is refused and not silently absent.
pub struct CollisionMeshLoader {
    builder: Box<dyn MeshBuilder>,
}

impl CollisionMeshLoader {
    /// A loader that builds with `builder`.
    #[must_use]
    pub fn new(builder: Box<dyn MeshBuilder>) -> Self {
        Self { builder }
    }
}

impl Loader for CollisionMeshLoader {
    type Asset = CollisionMesh;

    /// [`MeshSource::decode`], then `InvalidData` if `dependencies` is not empty (a
    /// collision mesh names no other asset), then [`MeshSource::validate`], then
    /// [`MeshBuilder::build`]. Runs where the store runs loaders, on a `Background`
    /// worker; the build is the loader's one use of floats, on the obligation
    /// [`MeshBuilder`] states. The asset's [`cooked_len`](CollisionMesh::cooked_len) is
    /// `bytes.len()`.
    ///
    /// In a debug build it asserts first that the calling thread's floating-point control
    /// state is the deterministic one, as the step does: a thread that entered its
    /// `ThreadClass` has it, and a build under another rounding or denormal mode would be
    /// another structure.
    fn load(&self, bytes: &[u8], dependencies: &[AssetId]) -> Result<CollisionMesh> {
        debug_assert!(
            lactose_core::thread_class::fp::is_deterministic(),
            "a collision mesh is loaded without the deterministic floating-point state"
        );
        let source = MeshSource::decode(bytes)?;
        if !dependencies.is_empty() {
            return Err(invalid(format!(
                "a collision mesh names no other asset, and {} were declared",
                dependencies.len()
            )));
        }
        source.validate()?;
        let surface = source.surface;
        let built = self.builder.build(source)?;
        Ok(CollisionMesh { surface, cooked_len: bytes.len() as u64, built })
    }
}

/// One version of one collision mesh asset: the reference a solver, a snapshot and a
/// rollback carry in place of the mesh.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct MeshVersion {
    /// The asset: [`collision_asset`] of the region it is bound for.
    pub asset: AssetId,
    /// The version the region's table pins.
    pub version: AssetVersion,
}

impl MeshVersion {
    /// The length of [`encode`](Self::encode)'s bytes.
    pub const ENCODED_LEN: usize = 16;

    /// The reference as a backend writes it into its snapshot bytes: the asset's ID, then
    /// the version's bits, each eight little-endian bytes.
    #[must_use]
    pub const fn encode(self) -> [u8; Self::ENCODED_LEN] {
        let asset = self.asset.to_bits().to_le_bytes();
        let version = self.version.to_bits().to_le_bytes();
        joined(&asset, &version, b"")
    }

    /// The reverse of [`encode`](Self::encode); `None` for a version of zero bits, which
    /// no version has.
    #[must_use]
    pub const fn decode(bytes: [u8; Self::ENCODED_LEN]) -> Option<Self> {
        let (asset, version) = bytes.split_at(8);
        let (Some(asset), Some(version)) = (asset.first_chunk::<8>(), version.first_chunk::<8>())
        else {
            return None;
        };
        match AssetVersion::from_bits(u64::from_le_bytes(*version)) {
            Some(version) => {
                Some(Self { asset: AssetId::from_bits(u64::from_le_bytes(*asset)), version })
            }
            None => None,
        }
    }
}

/// A region's collision as a solver holds it: what
/// [`Physics::collision`](crate::Physics::collision) answers.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct BoundCollision {
    /// The region.
    pub region: RegionId,
    /// [`collision_key`] of the region.
    pub key: StableKey,
    /// Which version of [`collision_asset`] of the region is bound.
    pub mesh: MeshVersion,
    /// The mesh's [`cooked_len`](CollisionMesh::cooked_len).
    pub cooked_len: u64,
}

/// Why a loaded region whose table names its collision has none bound: the refusal as a
/// value, which [`Physics::collision_refusal`](crate::Physics::collision_refusal) answers
/// and [`CollisionStats::refusals`] counts. A region whose table does not name
/// [`collision_asset`] holds no refusal: it has no static collision.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum CollisionRefusal {
    /// The table holds the asset and the typed read of it failed, with this kind:
    /// `Unsupported` for an index-only entry (the binary registered no
    /// [`CollisionMeshLoader`]), `InvalidData` for an asset of another kind under the name.
    Unreadable(ErrorKind),
    /// The mesh's cooked length is over
    /// [`PhysicsConfig::region_collision_bytes`](crate::PhysicsConfig::region_collision_bytes).
    OverBudget {
        /// The mesh's [`cooked_len`](CollisionMesh::cooked_len).
        cooked_len: u64,
        /// The budget it is over.
        budget: u64,
    },
    /// The backend's [`bind_collision`](crate::PhysicsBackend::bind_collision) failed,
    /// with this kind: `Unsupported` from a backend that binds no mesh, `InvalidData` from
    /// one handed a structure another backend's builder made.
    Backend(ErrorKind),
}

/// What [`Physics::collision_stats`](crate::Physics::collision_stats) reports: the figures
/// the region collision budget is read and set against.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct CollisionStats {
    /// How many regions have their collision bound.
    pub bound: u32,
    /// The sum of the bound meshes' cooked lengths.
    pub cooked_bytes: u64,
    /// The largest cooked length among the bound meshes, or zero.
    pub largest: u64,
    /// How many loaded regions hold a [`CollisionRefusal`].
    pub refused: u32,
    /// How many refusals the sync has recorded: one each time a region comes to hold a
    /// refusal it did not hold at the sync before. Bookkeeping a snapshot carries, so a
    /// re-simulated tick's refusal is counted once.
    pub refusals: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_region_names_its_collision_by_one_rule() {
        let region = RegionId(42);
        assert_eq!(collision_name(region), "regions/000000000000002a.collision");
        assert_eq!(collision_name(RegionId(u64::MAX)), "regions/ffffffffffffffff.collision");
        for id in [0, 1, 42, 0x0123_4567_89ab_cdef, u64::MAX] {
            let region = RegionId(id);
            assert_eq!(
                collision_asset(region).id(),
                AssetId::from_name(&collision_name(region)),
                "region {id}",
            );
        }
        assert_ne!(collision_asset(RegionId(1)), collision_asset(RegionId(2)));
    }

    #[test]
    fn a_collision_key_is_a_cooked_key_of_the_region_alone() {
        let mut tagged = b"physics::region_collision".to_vec();
        tagged.extend_from_slice(&42_u64.to_le_bytes());
        let expected = StableKey::Net(NetId::cooked(xxh64(&tagged, 0)));
        assert_eq!(collision_key(RegionId(42)), expected);
        assert_ne!(collision_key(RegionId(1)), collision_key(RegionId(2)));
        // No key a running server assigns equals it: those have the cooked bit clear.
        for id in [0, 1, 42, u64::MAX] {
            let StableKey::Net(net) = collision_key(RegionId(id)) else {
                panic!("a collision key is a `Net` key");
            };
            assert!(net.is_cooked(), "region {id}");
        }
    }

    #[test]
    fn a_mesh_version_is_sixteen_bytes_both_ways() {
        let version = AssetVersion::from_bits(0x1122_3344_5566_7788).unwrap();
        let mesh = MeshVersion { asset: AssetId::from_bits(0x0102_0304_0506_0708), version };
        let bytes = mesh.encode();
        assert_eq!(bytes[..8], [8, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(bytes[8..], [0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11]);
        assert_eq!(MeshVersion::decode(bytes), Some(mesh));
        let mut zero = bytes;
        zero[8..].fill(0);
        assert_eq!(MeshVersion::decode(zero), None);
    }
}
