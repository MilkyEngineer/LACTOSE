//! The step from a scene source to its regions (`README.md`, "The step from a scene source
//! to its regions"): which placements make each region, each region's parts, its baseline
//! with its asset set and its spawnable set, and the region layout.
//!
//! A part is what a region cooks to beside its baseline, one asset of the region's
//! placements whose ID joins the region's asset set. Each part is a module here with an
//! entry in [`PARTS`]: the static block is the first, a region's collision the second
//! (D174), and its height tile the third (D184).

mod block;
mod collision;
mod tile;

use std::collections::{BTreeMap, BTreeSet};

use lactose_asset::RegionBaseline;
use lactose_asset_api::{AssetId, AssetRef, AssetSet, CookedAsset};
use lactose_bundle::{
    Baseline, BaselineRow, ComponentData, ComponentSchema, LayoutEntry, RegionLayout, cooked_net_id,
};
use lactose_core::{ComponentKey, Error, ErrorKind, FieldId, Result};
use lactose_ecs::{RegionId, document_schema};
use lactose_math::Scalar;
use lactose_physics_api::{MeshSource, Transform};
use lactose_present_api::MeshInstance;
use lactose_reflect::{AssetReference, FieldVisitor, Reflect, ScalarField};
use lactose_terrain::HeightSource;

use crate::gltf::invalid;
use crate::scene::{Placement, Scene};

pub(crate) use tile::{heights, terrain};

/// One mesh a scene source lists, as its glTF source cooked.
#[derive(Clone, Debug)]
pub(crate) struct CookedMesh {
    /// The mesh's ID: `AssetId::from_name` of its source's path with `.gltf` replaced by
    /// `.mesh`.
    pub(crate) id: AssetId,
    /// Whether the mesh has bones, which a static instance's mesh may not.
    pub(crate) skinned: bool,
    /// The source's collision export, `collision_export` of the cooked mesh, made once for
    /// every placement of it.
    pub(crate) export: MeshSource,
}

/// What a part reads of one region.
pub(crate) struct Region<'a> {
    /// The region's ID.
    pub(crate) id: RegionId,
    /// The region's cell in the atlas, its x along the world's x and its y along the
    /// world's z: the region holds each placement whose `floor(x / side)` and
    /// `floor(z / side)`, in 64-bit floats, are these.
    pub(crate) cell: [i32; 2],
    /// The edge of the region's square cell, in metres, the scene's.
    pub(crate) side: Scalar,
    /// The region's placements, each with its index in the scene source, in the source's
    /// order.
    pub(crate) placements: Vec<(usize, &'a Placement)>,
    /// Each mesh of the scene source, by its index there.
    pub(crate) meshes: &'a [&'a CookedMesh],
    /// The meshes, by index, whose static placements enter a region's collision: the scene
    /// source's `collision` list.
    pub(crate) collision: &'a BTreeSet<u32>,
    /// The scene's heights, decoded and checked once for the scene ([`heights`]), or `None`
    /// for a scene with no terrain.
    pub(crate) heights: Option<&'a HeightSource>,
}

/// A part: the named asset a region cooks to of its placements, or `None` where the region
/// has none of it. Its ID, `AssetId::from_name` of its name, joins the region's asset set.
type Part = fn(&Region<'_>) -> Result<Option<(String, CookedAsset)>>;

/// The parts of every region, in the order they are cooked.
const PARTS: [Part; 3] = [block::cook, collision::cook, tile::cook];

/// The assets a scene source cooks to (`README.md`, "The step from a scene source to its
/// regions"): each region's parts and baseline, in ascending order of the regions' IDs, and
/// the region layout last. `meshes` holds each mesh the cook's glTF sources cooked to, by
/// the source's path below the sources, and `heights` the scene's heights as [`heights`]
/// gave them, or `None` for a scene with no terrain.
pub(crate) fn cook(
    scene: &Scene,
    meshes: &BTreeMap<String, CookedMesh>,
    heights: Option<&HeightSource>,
) -> Result<Vec<(String, CookedAsset)>> {
    let meshes = scene
        .meshes
        .iter()
        .enumerate()
        .map(|(index, path)| {
            meshes.get(path).ok_or_else(|| {
                Error::new(
                    ErrorKind::NotFound,
                    format!("mesh {index}, `{path}`: no source of that path cooks to a mesh"),
                )
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let at: BTreeMap<[i32; 2], usize> =
        scene.regions.iter().enumerate().map(|(index, region)| (region.cell, index)).collect();
    let mut held: Vec<Vec<(usize, &Placement)>> = vec![Vec::new(); scene.regions.len()];
    for (index, placement) in scene.placements.iter().enumerate() {
        let cell = scene.cell(placement);
        let Some(&region) = cell.and_then(|cell| at.get(&cell)) else {
            let translation = placement.transform.translation;
            return Err(invalid(format!(
                "placement {index}, at x {} and z {}: in a cell no region of the scene is at",
                translation.x.to_f64(),
                translation.z.to_f64()
            )));
        };
        held[region].push((index, placement));
    }
    let schemas = [schema::<Transform>()?, schema::<MeshInstance>()?];
    let mut order: Vec<usize> = (0..scene.regions.len()).collect();
    order.sort_unstable_by_key(|&index| scene.regions[index].id);
    let mut assets = Vec::new();
    let mut entries = Vec::with_capacity(order.len());
    let mut rows_of_the_world = BTreeSet::new();
    for index in order {
        let declared = &scene.regions[index];
        let [x, y] = declared.cell;
        let at = |error: Error| {
            Error::new(
                error.kind(),
                format!("region {:#018x} at ({x}, {y}): {}", declared.id.0, error.message()),
            )
        };
        let region = Region {
            id: declared.id,
            cell: declared.cell,
            side: scene.side,
            placements: core::mem::take(&mut held[index]),
            meshes: &meshes,
            collision: &scene.collision,
            heights,
        };
        let mut set = AssetSet::new();
        for part in PARTS {
            if let Some((name, cooked)) = part(&region).map_err(at)? {
                set.insert(AssetId::from_name(&name));
                assets.push((name, cooked));
            }
        }
        let mut rows = Vec::new();
        for &(placement_index, placement) in &region.placements {
            let Some(guid) = placement.guid else { continue };
            let id = cooked_net_id(scene.guid, guid, &[]);
            if !rows_of_the_world.insert(id) {
                return Err(at(invalid(format!(
                    "placement {placement_index}: its cooked ID {:#018x} is another \
                     placement's",
                    id.to_bits()
                ))));
            }
            let mesh = AssetRef::new(meshes[placement.mesh as usize].id);
            rows.push(BaselineRow {
                id,
                components: vec![data(&placement.transform), data(&MeshInstance::new(mesh))],
            });
            set.insert(mesh.id());
        }
        let spawnable = declared.spawnable.iter().map(|&mesh| meshes[mesh as usize].id);
        let spawnable = spawnable.chain(declared.assets.iter().copied()).collect();
        let baseline = sealed(set, spawnable, schemas.clone(), rows).map_err(at)?;
        let (id, cooked) = RegionBaseline::cook(&baseline);
        let name = RegionBaseline::name(baseline.content_hash());
        assert_eq!(AssetId::from_name(&name), id, "a baseline's ID is its name's");
        let loaded = Baseline::decode(&cooked.bytes).map_err(at)?;
        assert_eq!(loaded, baseline, "the encoder and the decoder disagree on the byte form");
        entries.push(LayoutEntry {
            region: declared.id.0,
            x,
            y,
            seed: declared.seed,
            baseline: baseline.content_hash(),
        });
        // No two regions' baselines are equal: each region's asset set holds its block, whose
        // name is the region's ID.
        assets.push((name, cooked));
    }
    let (id, cooked) = RegionLayout::from_entries(entries)?.cook();
    assert_eq!(id, AssetId::from_name(RegionLayout::NAME), "the layout's ID is its name's");
    assets.push((RegionLayout::NAME.to_owned(), cooked));
    Ok(assets)
}

/// The baseline of `rows`, of the asset set `assets` and the spawnable set `spawnable`:
/// refused (`InvalidData`) where `assets` omits an asset a row names, read back from the
/// rows' components ([`residents_held`]).
fn sealed(
    assets: AssetSet,
    spawnable: AssetSet,
    schemas: impl IntoIterator<Item = ComponentSchema>,
    rows: Vec<BaselineRow>,
) -> Result<Baseline> {
    let baseline = Baseline::from_rows(assets, schemas, rows)?.with_spawnable(spawnable)?;
    residents_held(&baseline)?;
    Ok(baseline)
}

/// Refuses a baseline whose asset set omits an asset one of its rows names, at any depth of
/// any component (`InvalidData`, naming the row and the asset): each value is read back from
/// its column by its component's reflection and its asset references visited, so the check
/// does not trust the code that made the set.
fn residents_held(baseline: &Baseline) -> Result<()> {
    for archetype in baseline.archetypes() {
        for column in archetype.columns() {
            let Some((_, read)) = READERS.iter().find(|(key, _)| *key == column.component) else {
                return Err(invalid(format!(
                    "a component {:#018x} the cook writes no row of",
                    column.component.0
                )));
            };
            let size = column.element_size as usize;
            if size == 0 {
                continue;
            }
            for (row, value) in archetype.ids().iter().zip(column.bytes.chunks_exact(size)) {
                for asset in read(value)? {
                    if !baseline.assets().contains(asset) {
                        return Err(invalid(format!(
                            "row {:#018x} names the asset {:#018x}, which the region's asset \
                             set omits",
                            row.to_bits(),
                            asset.to_bits()
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

/// The reader of the assets one value of a component, held in the bytes, names.
type Reader = fn(&[u8]) -> Result<Vec<AssetId>>;

/// The components a region's row has, each by its key with its [`Reader`].
const READERS: [(ComponentKey, Reader); 2] =
    [(Transform::KEY, references::<Transform>), (MeshInstance::KEY, references::<MeshInstance>)];

/// The assets a value of `T`, held in `bytes`, names.
fn references<T: Reflect>(bytes: &[u8]) -> Result<Vec<AssetId>> {
    let value: T = lactose_reflect::decode(bytes)?;
    let mut named = Named(Vec::new());
    value.visit(&mut named);
    Ok(named.0)
}

/// A visitor that keeps each asset reference that names an asset.
struct Named(Vec<AssetId>);

impl FieldVisitor for Named {
    fn bytes(&mut self, _: FieldId, _: &[u8]) {}
    fn scalar<S: ScalarField>(&mut self, _: FieldId, _: &S) {}
    fn f32(&mut self, _: FieldId, _: f32) {}
    fn f64(&mut self, _: FieldId, _: f64) {}
    fn entity_ref(&mut self, _: FieldId, _: lactose_core::EntityRef) {}

    fn asset_ref<A: AssetReference>(&mut self, _: FieldId, value: &A) {
        let id = AssetId::from_bits(value.asset_id());
        if !id.is_none() {
            self.0.push(id);
        }
    }
}

/// `T`'s schema as a world loads a baseline's column against.
fn schema<T: Reflect>() -> Result<ComponentSchema> {
    document_schema(T::SCHEMA.info())
}

/// `value`'s bytes as a row's component.
fn data<T: Reflect>(value: &T) -> ComponentData {
    ComponentData { component: T::KEY, bytes: bytemuck::bytes_of(value).to_vec() }
}

#[cfg(test)]
mod tests {
    use lactose_bundle::AuthoredGuid;

    use super::*;

    /// A region whose asset set omits the mesh a resident row names is refused, and the
    /// same row with its mesh in the set is sealed.
    #[test]
    fn a_region_whose_set_omits_a_residents_asset_is_refused() {
        let mesh = AssetId::from_name("field/mesh-00.mesh");
        let block = AssetId::from_name("regions/0000000000000001.block");
        let row = || BaselineRow {
            id: cooked_net_id(AuthoredGuid([1; 16]), AuthoredGuid([2; 16]), &[]),
            components: vec![
                data(&Transform::IDENTITY),
                data(&MeshInstance::new(AssetRef::new(mesh))),
            ],
        };
        let schemas = || [schema::<Transform>().unwrap(), schema::<MeshInstance>().unwrap()];
        let set = |ids: &[AssetId]| ids.iter().copied().collect::<AssetSet>();
        let error = sealed(set(&[block]), set(&[mesh]), schemas(), vec![row()]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
        assert!(error.message().contains("the region's asset set omits"), "{error}");
        let baseline = sealed(set(&[block, mesh]), AssetSet::new(), schemas(), vec![row()]);
        assert_eq!(baseline.unwrap().assets(), &set(&[block, mesh]));
    }

    /// A region's parts are cooked in the order of [`PARTS`], its block, its collision and
    /// its tile, and then its baseline, before the region layout. The cook publishes by name,
    /// so this order is the step's alone (`README.md`, "The step from a scene source to its
    /// regions").
    #[test]
    fn a_region_cooks_its_parts_in_their_order() {
        let source = br#"{"scene":"000102030405060708090a0b0c0d0e0f","side":32,"meshes":[],
            "terrain":{"heights":"terrain/heights.heightfield"},"regions":[{"guid":
            "4444444444444444444444444444444d","cell":[0,0],"seed":1,"spawnable":[]}],
            "placements":[]}"#;
        let scene = Scene::parse(source).unwrap();
        let heights = HeightSource::new([0, 0], [32, 32], vec![0.5; 33 * 33]).unwrap();
        let names: Vec<String> = cook(&scene, &BTreeMap::new(), Some(&heights))
            .unwrap()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        let id = scene.regions[0].id;
        let ends = [".block", ".collision", ".heights"];
        let parts: Vec<String> =
            ends.iter().map(|end| format!("regions/{:016x}{end}", id.0)).collect();
        assert_eq!(names[..3], parts[..], "{names:?}");
        assert!(names[3].starts_with("region_baseline/"), "{names:?}");
        assert_eq!(names[4..], [RegionLayout::NAME.to_owned()], "{names:?}");
    }
}
