//! A source's collision export (`README.md`, "The collision kind"): the triangles of the mesh
//! the mesh kind cooks a source to, at its finest level, as a `lactose-physics-api`
//! `MeshSource`. The export is no asset of a source; a region's collision is assembled from
//! the exports of the sources placed in it.

use lactose_math::{Scalar, Vec3};
use lactose_physics_api::MeshSource;
use lactose_renderer::Mesh;

/// The collision export of the source whose mesh kind cooks to `mesh`: every triangle of
/// `mesh`'s finest level, level 0, but one that covers nothing (below), in the order the mesh
/// holds them, each cluster's vertices in their order, with `MeshSurface::default()`. The
/// vertices are the drawn mesh's positions, each `f32` component widened to a `Scalar`
/// exactly: placed by their nodes in the source's root space and turned into the engine's
/// frame, as the mesh kind reads them, or a skinned mesh's bind pose. No vertex is welded,
/// and a vertex two clusters share is written once for each. The coarser levels are not
/// read.
///
/// A triangle whose three widened positions are not three distinct points (two of them
/// equal in all three components, compared with `==` as `MeshSource::validate` compares
/// them), as one over a seam's split vertex can be, covers nothing, and is left out; its
/// vertices are still written. The mesh kind leaves out only a triangle that names one
/// vertex twice, so it can draw such a triangle. The export of a mesh no triangle of which
/// has three distinct points holds no triangle.
///
/// `mesh` is one `Mesh::validate` accepts, as the mesh kind's reading and `Mesh::decode`
/// give; the export of another may panic. The other mesh rules are not checked here:
/// `MeshSource::encode` checks them when the export is written.
#[must_use]
pub fn collision_export(mesh: &Mesh) -> MeshSource {
    let parts = mesh.levels.first().map_or(0, |level| level.parts as usize);
    let clusters: u32 = mesh.parts[..parts].iter().map(|part| part.clusters).sum();
    let mut export = MeshSource::default();
    let (mut vertex, mut index) = (0, 0);
    for cluster in &mesh.clusters[..clusters as usize] {
        let first = u32::try_from(export.vertices.len()).expect("a valid mesh's vertex count");
        let vertices = &mesh.vertices[vertex..vertex + cluster.vertices as usize];
        export.vertices.extend(vertices.iter().map(|vertex| {
            let [x, y, z] = vertex.position.map(|c| Scalar::from_f64(f64::from(c)));
            Vec3::new(x, y, z)
        }));
        let indices = &mesh.indices[index..index + 3 * cluster.triangles as usize];
        let (triangles, _) = indices.as_chunks::<3>();
        let points = &export.vertices;
        export.triangles.extend(
            triangles.iter().map(|corners| corners.map(|c| first + u32::from(c))).filter(
                |triangle| {
                    let [a, b, c] = triangle.map(|corner| points[corner as usize]);
                    a != b && b != c && a != c
                },
            ),
        );
        vertex += cluster.vertices as usize;
        index += 3 * cluster.triangles as usize;
    }
    export
}
