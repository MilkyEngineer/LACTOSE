//! The collision mesh builder (`crates/physics-api/README.md`, "A region's collision";
//! D174): what `physics-api`'s `CollisionMeshLoader` calls to turn a region's cooked
//! triangles into the structure this backend binds, and the structure's own queries.

use std::any::Any;
use std::sync::Arc;

use lactose_core::{Error, ErrorKind, Result, xxh64};
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{BuiltMesh, MeshBuilder, MeshHit, MeshSource, Ray};
use rapier3d_f64::geometry::{Ball, SharedShape, TriMesh, TriMeshFlags};
use rapier3d_f64::math::{Pose, Vector};
use rapier3d_f64::parry::query::{self, Ray as SolverRay, ShapeCastOptions};

use crate::convert::{vec3, vector};

/// The builder [`mesh_builder`](crate::mesh_builder) returns.
///
/// What `build` does, of a source the loader has validated: a `parry3d-f64` triangle mesh
/// of the vertices and triangles as given, in their order, built with no flag set
/// (`TriMeshFlags::empty()`), so that the build makes the bounding volume hierarchy and
/// nothing else: no pseudo-normals, no topology, no connected components, no vertex
/// merging, no removal of a degenerate or duplicate triangle. The pseudo-normal route to
/// `acos` (`docs/verification.md`, row 165) is therefore not reached; `README.md`, "A
/// region's collision", gives the trace of what the build does reach. The hierarchy is
/// built on the calling thread alone, in an order that is a function of the source, and
/// the structure's hash is over its nodes as stored.
pub(crate) struct Builder;

impl MeshBuilder for Builder {
    fn build(&self, source: MeshSource) -> Result<Arc<dyn BuiltMesh>> {
        let MeshSource { vertices, triangles, surface: _ } = source;
        let vertices = vertices.into_iter().map(vector).collect();
        let mesh = TriMesh::with_flags(vertices, triangles, TriMeshFlags::empty())
            .map_err(|_| invalid("a collision mesh with no triangle"))?;
        let image = postcard::to_allocvec(&mesh)
            .map_err(|_| invalid("a collision mesh's structure did not encode"))?;
        let hash = xxh64(&image, 0);
        Ok(Arc::new(Structure { shape: SharedShape::new(mesh), hash }))
    }
}

/// What [`Builder`] builds (`README.md`, "A region's collision", the structure's fields):
/// the triangle mesh as the shape a collider holds, and its hash. Neither changes after the
/// build, and neither holds interior mutability.
pub(crate) struct Structure {
    /// The `TriMesh`, in the `Arc` every collider bound to it shares.
    shape: SharedShape,
    /// `xxh64` with seed zero of the mesh's postcard encoding, taken at the build.
    hash: u64,
}

impl Structure {
    /// The structure `mesh` is, when this crate's builder made it.
    pub(crate) fn of(mesh: &Arc<dyn BuiltMesh>) -> Option<&Self> {
        let any: &dyn Any = &**mesh;
        any.downcast_ref()
    }

    /// The shape a bound collider holds: a clone of this `Arc`, never of the mesh.
    pub(crate) fn shape(&self) -> &SharedShape {
        &self.shape
    }
}

fn invalid(message: &'static str) -> Error {
    Error::new(ErrorKind::InvalidData, message)
}

impl BuiltMesh for Structure {
    fn cast_ray(&self, ray: &Ray) -> Option<MeshHit> {
        let solver_ray = SolverRay::new(vector(ray.origin), vector(ray.direction));
        let hit = self.shape.cast_local_ray_and_get_normal(
            &solver_ray,
            ray.max_distance.to_f64(),
            true,
        )?;
        let distance = Scalar::from_f64(hit.time_of_impact);
        Some(MeshHit {
            distance,
            point: ray.origin + ray.direction * distance,
            normal: vec3(hit.normal),
        })
    }

    fn cast_sphere(
        &self,
        center: Vec3,
        radius: Scalar,
        direction: Vec3,
        max_distance: Scalar,
    ) -> Option<MeshHit> {
        let options = ShapeCastOptions {
            max_time_of_impact: max_distance.to_f64(),
            target_distance: 0.0,
            stop_at_penetration: true,
            compute_impact_geometry_on_penetration: true,
        };
        let hit = query::cast_shapes(
            &Pose::from_translation(vector(center)),
            vector(direction),
            &Ball::new(radius.to_f64()),
            &Pose::IDENTITY,
            Vector::ZERO,
            &*self.shape,
            options,
        )
        .ok()??;
        let distance = Scalar::from_f64(hit.time_of_impact);
        let point = vec3(hit.witness2);
        // From the mesh to the sphere's centre where it first touches. A sphere that
        // starts touching may have its centre on the mesh, and gets the way it came.
        let normal = (center + direction * distance - point).try_normalize().unwrap_or(-direction);
        Some(MeshHit { distance, point, normal })
    }

    fn structure_hash(&self) -> u64 {
        self.hash
    }
}
