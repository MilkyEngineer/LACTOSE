//! The collision mesh builder (`crates/physics-api/README.md`, "A region's collision";
//! D174): what `physics-api`'s `CollisionMeshLoader` calls to turn a region's cooked
//! triangles into the structure this backend binds.
//!
//! **Status: facade.** The builder's type and what it must and must not do are final; the
//! body is `todo!()` until lane `collision-impl`, which also overrides the backend's
//! `bind_collision` and `unbind_collision`. Until then the backend binds no mesh: the
//! trait's provided bodies answer, and `the_backend_binds_no_mesh_yet` holds that.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: the deciding body is `todo!()`; `collision-impl` removes this with it"
)]

use std::sync::Arc;

use lactose_core::Result;
use lactose_physics_api::{BuiltMesh, MeshBuilder, MeshSource};

/// The builder [`mesh_builder`](crate::mesh_builder) returns.
///
/// What `build` does, of a source the loader has validated: a `parry3d-f64` triangle mesh
/// of the vertices and triangles as given, in their order, built with no flag set
/// (`TriMeshFlags::empty()`), so that the build makes the bounding volume hierarchy and
/// nothing else: no pseudo-normals, no topology, no connected components, no vertex
/// merging, no removal of a degenerate or duplicate triangle. The pseudo-normal route to
/// `acos` (`docs/verification.md`, row 165) is therefore not reached; `README.md`, "The
/// platform's mathematical library", traces what the build does reach. The hierarchy is
/// built on the calling thread alone, in an order that is a function of the source, and
/// the structure's hash is over its nodes as stored.
pub(crate) struct Builder;

impl MeshBuilder for Builder {
    fn build(&self, source: MeshSource) -> Result<Arc<dyn BuiltMesh>> {
        todo!("collision-impl")
    }
}
