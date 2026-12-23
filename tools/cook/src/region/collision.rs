//! A region's collision, the second part (`README.md`, "The collision kind"): the region's
//! one mesh, assembled from what the collision's own parts give it, held to the mesh rules
//! and then to the cook's density rule, and written as `lactose_physics_api`'s kind.

use lactose_asset_api::CookedAsset;
use lactose_core::Result;
use lactose_math::Scalar;
use lactose_physics_api::{
    CollisionMesh, DENSITY_EDGE, DENSITY_LIMIT, MeshSource, REGION_COLLISION_BYTES, Transform,
    collision_name, density_count,
};

use super::Region;
use crate::gltf::invalid;

/// A part of a region's collision: the pieces it adds to the region's mesh, each in
/// simulation space and in the order it is concatenated, or `None` where it has nothing for
/// the region. A piece may hold no triangle.
type Part = fn(&Region<'_>) -> Result<Option<Vec<MeshSource>>>;

/// The parts of every region's collision, in the order their pieces are concatenated: the
/// scenery's, then the terrain's.
const PARTS: [Part; 2] = [scenery, terrain];

/// The region's collision, named `collision_name(region)`, or `None` where no part has
/// anything for the region. The pieces are assembled ([`assembled`]), and the mesh is held
/// to the mesh rules (`MeshSource::validate`), then to the density rule, then written by
/// `MeshSource::encode`, held to its bytes ([`fits`]) and read back; each refusal is
/// `InvalidData`.
pub(super) fn cook(region: &Region<'_>) -> Result<Option<(String, CookedAsset)>> {
    let mut pieces = Vec::new();
    let mut any = false;
    for part in PARTS {
        if let Some(found) = part(region)? {
            any = true;
            pieces.extend(found);
        }
    }
    if !any {
        return Ok(None);
    }
    let mesh = assembled(pieces)?;
    mesh.validate().map_err(|error| invalid(format!("its collision: {}", error.message())))?;
    // The count is given the rule's figures so that it can stop at the first cube over the
    // limit; the refusal is this crate's and no other's (D174).
    let found = density_count(&mesh, DENSITY_EDGE, DENSITY_LIMIT);
    if found.boxes > DENSITY_LIMIT {
        let [x, y, z] = found.corner.to_array().map(Scalar::to_f64);
        return Err(invalid(format!(
            "its collision: the cube of edge {} m whose low corner is ({x}, {y}, {z}) meets {} \
             triangles' bounding boxes, where the density rule admits {DENSITY_LIMIT}",
            DENSITY_EDGE.to_f64(),
            found.boxes
        )));
    }
    let mut bytes = Vec::new();
    mesh.encode(&mut bytes)?;
    fits(&bytes)?;
    let decoded = MeshSource::decode(&bytes)?;
    assert_eq!(decoded, mesh, "the encoder and the decoder disagree on the byte form");
    Ok(Some((collision_name(region.id), CookedAsset::new::<CollisionMesh>(bytes, []))))
}

/// Refuses a region's collision of `cooked` bytes over [`REGION_COLLISION_BYTES`]: a world
/// that sets that budget refuses to bind it, by `CollisionMesh::cooked_len`, which is the
/// length of these bytes.
fn fits(cooked: &[u8]) -> Result<()> {
    if cooked.len() as u64 > REGION_COLLISION_BYTES {
        return Err(invalid(format!(
            "its collision: {} cooked bytes, where a region's budget is {REGION_COLLISION_BYTES}",
            cooked.len()
        )));
    }
    Ok(())
}

/// The scenery's part: the region's static placements of the meshes the scene source's
/// `collision` key lists, in the scene source's order, each its mesh's export moved to where
/// it is placed ([`placed`]). `None` where the region holds no such placement.
fn scenery(region: &Region<'_>) -> Result<Option<Vec<MeshSource>>> {
    let pieces: Vec<MeshSource> = region
        .placements
        .iter()
        .filter(|(_, p)| p.guid.is_none() && region.collision.contains(&p.mesh))
        .map(|&(_, p)| placed(&region.meshes[p.mesh as usize].export, p.scale, &p.transform))
        .collect();
    Ok((!pieces.is_empty()).then_some(pieces))
}

/// The terrain's part: one piece, the export of the region's height tile
/// (`HeightTile::collision`), already in simulation space; `None` where the region has no
/// tile. It reads the region's cell, the scene's side and the scene's heights alone.
fn terrain(region: &Region<'_>) -> Result<Option<Vec<MeshSource>>> {
    Ok(super::tile::cut(region)?.map(|tile| vec![tile.collision()]))
}

/// `export` placed: each vertex times `scale`, turned by the transform's rotation made unit
/// (`Quat::normalize`, as the renderer draws an instance) and moved by its translation, in
/// the build's `Scalar`. A triangle whose three placed positions are not three distinct
/// points is left out, as the export leaves one out; every vertex is still written.
fn placed(export: &MeshSource, scale: Scalar, transform: &Transform) -> MeshSource {
    let turn = transform.rotation.normalize();
    let vertices: Vec<_> =
        export.vertices.iter().map(|&v| turn * (v * scale) + transform.translation).collect();
    let triangles = export
        .triangles
        .iter()
        .copied()
        .filter(|triangle| {
            let [a, b, c] = triangle.map(|corner| vertices[corner as usize]);
            a != b && b != c && a != c
        })
        .collect();
    MeshSource { vertices, triangles, surface: export.surface }
}

/// `pieces` concatenated in order into one mesh, each piece's indices offset by the vertices
/// before it, with no weld and no reorder. A mesh has one surface, so pieces whose surfaces
/// differ are refused (`InvalidData`). An index past `u32` is left to the mesh rules, which
/// refuse a mesh of more vertices than that.
fn assembled(pieces: Vec<MeshSource>) -> Result<MeshSource> {
    let mut mesh = MeshSource::default();
    let mut surface = None;
    for piece in pieces {
        if *surface.get_or_insert(piece.surface) != piece.surface {
            return Err(invalid(format!(
                "its collision: pieces of the surfaces {:?} and {:?}, where a mesh has one",
                surface.expect("set above"),
                piece.surface
            )));
        }
        let offset = u32::try_from(mesh.vertices.len()).unwrap_or(u32::MAX);
        mesh.triangles.extend(piece.triangles.iter().map(|t| t.map(|i| i.saturating_add(offset))));
        mesh.vertices.extend(piece.vertices);
    }
    if let Some(surface) = surface {
        mesh.surface = surface;
    }
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use lactose_math::Vec3;
    use lactose_physics_api::MeshSurface;

    use super::*;

    fn triangle(x: f64, surface: MeshSurface) -> MeshSource {
        let at = |x: f64, z: f64| Vec3::new(Scalar::from_f64(x), Scalar::ZERO, Scalar::from_f64(z));
        MeshSource {
            vertices: vec![at(x, 0.0), at(x + 1.0, 0.0), at(x, 1.0)],
            triangles: vec![[0, 1, 2]],
            surface,
        }
    }

    /// A collision of the budget's cooked bytes fits, and one of a byte more does not, both
    /// figures in the refusal. A mesh's lengths go up by twelve, so a cook's own first length
    /// over the budget is not this one (`tests/region.rs` cooks it).
    #[test]
    fn a_collision_of_the_budget_fits_and_one_a_byte_over_does_not() {
        let budget = usize::try_from(REGION_COLLISION_BYTES).unwrap();
        fits(&vec![0; budget]).unwrap();
        let error = fits(&vec![0; budget + 1]).unwrap_err();
        assert_eq!(error.kind(), lactose_core::ErrorKind::InvalidData, "{error}");
        let says = format!(
            "its collision: {} cooked bytes, where a region's budget is {budget}",
            budget + 1
        );
        assert_eq!(error.message(), says);
    }

    /// Pieces whose surfaces differ are refused naming both; pieces of one surface are
    /// concatenated in order with their indices offset, and keep it.
    #[test]
    fn pieces_whose_surfaces_differ_are_refused() {
        let other = MeshSurface { friction: Scalar::from_f64(0.25), ..MeshSurface::default() };
        let pieces = vec![triangle(0.0, MeshSurface::default()), triangle(2.0, other)];
        let error = assembled(pieces).unwrap_err();
        assert_eq!(error.kind(), lactose_core::ErrorKind::InvalidData, "{error}");
        assert!(error.message().contains("where a mesh has one"), "{error}");

        let pieces = vec![triangle(0.0, other), triangle(2.0, other), triangle(4.0, other)];
        let mesh = assembled(pieces).unwrap();
        assert_eq!(mesh.triangles, [[0, 1, 2], [3, 4, 5], [6, 7, 8]]);
        assert_eq!(mesh.vertices[3], triangle(2.0, other).vertices[0]);
        assert_eq!(mesh.surface, other);
    }
}
