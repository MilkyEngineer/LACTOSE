//! The client's scene ([`ClientScene::PACKS`]) held to the scenes it is sized to
//! (`README.md`, "The scene's capacities"): the walker as `Character::cook` gives it, and
//! `reduced` and `terrain` cooked in memory. A capacity is what those scenes need and no more,
//! so a scene that grows fails here and not at an arrival the renderer refuses.

use std::collections::{BTreeMap, BTreeSet};

use lactose_app::WorldConfig;
use lactose_app_client::scene::{
    ARRIVAL_BYTES, DYNAMIC_INSTANCES, REGION_SIDE, STATIC_INSTANCES, SceneTerrain, TERRAIN_SURFACE,
    TILE_STAGING, TILE_TABLE, TILES, WALKERS,
};
use lactose_app_client::{ClientScene, HEAP, INSTANCES};
use lactose_asset_api::{Asset, CookedAsset};
use lactose_cook::cook_in_memory;
use lactose_renderer::{HeapLayout, Mesh, Pipeline, SceneDesc, StaticBlock, Texture};
use lactose_scene_gen::{Character, Field, sources};
use lactose_terrain::{HeightTile, TileEntry};

use crate::support::field::generous;

/// How many times over a content pool holds what the scenes put in it.
const SLACK: u32 = 2;

/// A scene's cooked assets.
fn cooked(scene: &str) -> Vec<CookedAsset> {
    let held = sources(scene).unwrap().into_iter().map(|s| (s.path, s.bytes)).collect();
    let cooked = cook_in_memory(&held).expect("the scene's sources cook");
    cooked.into_iter().map(|(_, asset)| asset).collect()
}

/// The walker's assets the renderer takes.
fn walker() -> Vec<CookedAsset> {
    let cooked = Character::walker().cook().expect("the walker cooks");
    cooked.into_iter().map(|(_, asset)| asset).collect()
}

/// The meshes among `assets`.
fn meshes(assets: &[CookedAsset]) -> Vec<Mesh> {
    let meshes = assets.iter().filter(|asset| asset.header.kind() == Mesh::KIND);
    meshes.map(|asset| Mesh::decode(&asset.bytes).unwrap()).collect()
}

fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap()
}

/// `of` summed over `meshes`.
fn sum(meshes: &[Mesh], of: impl Fn(&Mesh) -> usize) -> u32 {
    meshes.iter().map(|mesh| count(of(mesh))).sum()
}

/// The content pools: the walker's one mesh and `reduced`'s four, twice over, each pool in the
/// unit `SceneDesc` counts it in, and the two default textures alone.
#[test]
fn the_content_pools_hold_the_scenes_meshes_twice() {
    let (walker, reduced) = (walker(), cooked("reduced"));
    let mut all = meshes(&walker);
    assert_eq!(all.len(), 1, "the walker is one mesh");
    all.extend(meshes(&reduced));
    assert_eq!(all.len(), 5, "and `reduced` four");
    let scene = ClientScene::PACKS.capacities;
    let records = sum(&all, |mesh| 1 + mesh.levels.len() + mesh.parts.len());
    assert_eq!(scene.mesh_records, SLACK * records);
    assert_eq!(scene.clusters, SLACK * sum(&all, |mesh| mesh.clusters.len()));
    assert_eq!(scene.vertices, SLACK * sum(&all, |mesh| mesh.vertices.len()));
    let bytes = sum(&all, |mesh| mesh.indices.len().next_multiple_of(4));
    assert_eq!(scene.index_bytes, SLACK * bytes);
    assert_eq!(scene.skin_vertices, SLACK * sum(&all, |mesh| mesh.skin.len()));
    assert_eq!(scene.materials, SLACK * sum(&all, |mesh| mesh.materials.len()));
    let mut both = walker.iter().chain(&reduced);
    assert!(both.all(|asset| asset.header.kind() != Texture::KIND));
    assert_eq!((scene.textures, scene.texture_bytes), (2, 8), "the renderer's two defaults");
}

/// The frame's pools: 256 walkers, each with its own palette and its own vertices of the
/// pre-pass's output, and `reduced`'s 64 instances, each pipeline's triangles at its index.
#[test]
fn the_frame_pools_hold_every_walker_and_every_quad() {
    let walkers = meshes(&walker());
    let [walker] = &walkers[..] else { panic!("the walker is one mesh") };
    let assets = cooked("reduced");
    let block = assets.iter().find(|asset| asset.header.kind() == StaticBlock::KIND).unwrap();
    let block = StaticBlock::decode(&block.bytes).unwrap();
    let quads = count(block.instances.len());
    let ClientScene { instances, capacities: scene, .. } = ClientScene::PACKS;

    assert_eq!((WALKERS, walker.bones), (256, 64));
    assert_eq!(scene.skinned_vertices, WALKERS * count(walker.vertices.len()));
    assert_eq!(scene.palette_bones, WALKERS * walker.bones);
    assert_eq!((instances, DYNAMIC_INSTANCES), (WALKERS + INSTANCES, WALKERS + INSTANCES));
    assert_eq!((quads, scene.static_instances), (64, SLACK * quads));
    assert_eq!(STATIC_INSTANCES, scene.static_instances);

    // A mesh is drawn by one level at a time, and each of these has one.
    let mut triangles = [0; Pipeline::COUNT];
    let mut clusters = 0;
    let quad = &meshes(&assets)[0];
    for (mesh, drawn) in [(walker, WALKERS), (quad, quads)] {
        let ([_], [part]) = (&mesh.levels[..], &mesh.parts[..]) else {
            panic!("one level of one part")
        };
        triangles[part.pipeline.index() as usize] += drawn * count(mesh.indices.len() / 3);
        clusters += drawn * count(mesh.clusters.len());
    }
    assert_eq!(scene.triangles, triangles);
    assert_eq!(scene.entries, clusters);
    assert_eq!(scene.heap.caller as usize, HEAP.len(), "the present side's slots");
}

/// Every capacity of `scene` by its name. The patterns name every field and leave none out
/// with `..`, so a field added to one of the four does not compile here until it is counted,
/// or named as one that takes no memory.
fn capacities(scene: &ClientScene<'_>) -> Vec<(String, u64)> {
    let ClientScene { instances, capacities, lights, terrain, rigs: _ } = *scene;
    let SceneDesc {
        static_instances,
        mesh_records,
        clusters,
        vertices,
        index_bytes,
        skin_vertices,
        materials,
        textures,
        texture_bytes,
        entries,
        triangles,
        skinned_vertices,
        palette_bones,
        arrival_bytes,
        texture_lanes,
        heap: HeapLayout { caller, transients },
        shaders: _,
    } = capacities;
    let SceneTerrain { side: _, capacity, table, staging, surface: _ } = terrain;
    let counts = [
        ("instances", instances),
        ("static_instances", static_instances),
        ("mesh_records", mesh_records),
        ("clusters", clusters),
        ("vertices", vertices),
        ("index_bytes", index_bytes),
        ("skin_vertices", skin_vertices),
        ("materials", materials),
        ("textures", textures),
        ("entries", entries),
        ("skinned_vertices", skinned_vertices),
        ("palette_bones", palette_bones),
        ("arrival_bytes", arrival_bytes),
        ("texture_lanes", texture_lanes),
        ("heap.caller", caller),
        ("heap.transients", transients),
        ("lights", lights),
        ("terrain.capacity", capacity),
        ("terrain.table", table),
        ("terrain.staging", staging),
    ];
    let mut named: Vec<_> =
        counts.into_iter().map(|(name, count)| (name.to_owned(), u64::from(count))).collect();
    named.push(("texture_bytes".to_owned(), texture_bytes));
    let drawn = triangles.into_iter().enumerate();
    named.extend(drawn.map(|(pipeline, count)| (format!("triangles[{pipeline}]"), count.into())));
    named
}

/// Each set a client's scene is made with is at or under the budget of them, capacity by
/// capacity: the packs' own, and the one `field-500k` is measured under. The lights are the
/// budget's: over `walkers`' sixteen, and a pool of 64 bytes each.
#[test]
fn every_set_is_at_or_under_the_ceiling() {
    let ceiling = capacities(&ClientScene::CEILING);
    let field = generous(&Field::field_500k());
    for (set, scene) in [("the packs'", &ClientScene::PACKS), ("`field-500k`'s", &field)] {
        for ((name, count), (same, most)) in capacities(scene).into_iter().zip(&ceiling) {
            assert_eq!(&name, same);
            assert!(count <= *most, "{set} `{name}` is {count}, over the ceiling's {most}");
        }
    }
    assert_eq!(ClientScene::PACKS.lights, ClientScene::CEILING.lights);
}

/// The ceiling is the set D194 decides. Its figures stand here a second time, as literals:
/// the one exception to a number written once, since the decision is a text, and nothing else
/// fails where the constant leaves it. A figure that moves is a decision's to move, and moves
/// here with it. What D194 does not name is the heap's slots and the texture lanes, which are
/// no scene's content.
#[test]
fn the_ceiling_is_the_decisions() {
    const STATIC: [u32; 4] = [
        0,
        Pipeline::ALPHA_TESTED,
        Pipeline::TWO_SIDED,
        Pipeline::ALPHA_TESTED | Pipeline::TWO_SIDED,
    ];
    let mut decided: Vec<(String, u64)> = [
        ("static_instances", 450_000),
        ("instances", 50_064),
        ("mesh_records", 1_024),
        ("clusters", 16_384),
        ("vertices", 1_048_576),
        ("index_bytes", 4_194_304),
        ("skin_vertices", 131_072),
        ("materials", 256),
        ("textures", 2),
        ("texture_bytes", 8),
        ("entries", 131_072),
        ("skinned_vertices", 1_245_184),
        ("palette_bones", 16_384),
        ("arrival_bytes", 6_291_456),
        ("lights", 256),
        ("terrain.capacity", 64),
        ("terrain.table", 8),
        ("terrain.staging", 4),
    ]
    .map(|(name, count)| (name.to_owned(), count))
    .into();
    decided.extend(STATIC.map(|pipeline| (format!("triangles[{pipeline}]"), 524_288)));
    decided.push((format!("triangles[{}]", Pipeline::SKINNED), 1_835_008));

    let mut ceiling: BTreeMap<_, _> = capacities(&ClientScene::CEILING).into_iter().collect();
    for (name, count) in decided {
        assert_eq!(ceiling.remove(&name), Some(count), "{name}");
    }
    ceiling.retain(|_, count| *count > 0);
    let left: Vec<_> = ceiling.into_keys().collect();
    assert_eq!(left, ["heap.caller", "texture_lanes"], "a capacity the decision does not name");
}

/// The terrain's pools: `terrain`'s sixteen regions of one tile of the region's side, each at
/// an entry of its own of a table as wide as the regions a shown world keeps about its player.
#[test]
fn the_terrain_holds_the_sixteen_regions_tiles() {
    let assets = cooked("terrain");
    let tiles = assets.iter().filter(|asset| asset.header.kind() == HeightTile::KIND);
    let tiles: Vec<_> = tiles.map(|asset| HeightTile::decode(&asset.bytes).unwrap()).collect();
    let terrain = ClientScene::PACKS.terrain;
    assert_eq!((terrain.capacity, count(tiles.len())), (TILES, 16));
    assert!(tiles.iter().all(|tile| tile.side() == REGION_SIDE));
    assert_eq!((terrain.side, terrain.table, terrain.staging), (128, TILE_TABLE, TILE_STAGING));
    let entries = tiles.iter().map(|tile| TileEntry::index(tile.cell(), TILE_TABLE));
    assert_eq!(entries.collect::<BTreeSet<_>>().len(), 16, "an entry for each cell");
    let kept = 2 * WorldConfig::shown().policy.release_radius + 1;
    assert_eq!(TILE_TABLE, kept.next_power_of_two());
}

/// Neither the walker nor `reduced`'s region brings more than a frame's arrival bytes: their
/// cooked bytes bound what an arrival queues.
#[test]
fn a_region_s_assets_fit_a_frame_s_arrival_bytes() {
    for (scene, assets) in [("the walker", walker()), ("`reduced`", cooked("reduced"))] {
        let bytes: usize = assets.iter().map(|asset| asset.bytes.len()).sum();
        println!("{scene}: {bytes} cooked bytes of {ARRIVAL_BYTES} a frame");
        assert!(bytes <= ARRIVAL_BYTES as usize, "{scene}: {bytes} bytes");
    }
}

/// The linear value of the sRGB byte `k`: the rule of the lit image's reference for a base
/// colour the G-buffer's target stores exactly.
fn texel_centre(k: u8) -> f32 {
    let c = f64::from(k) / 255.0;
    let linear = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    linear as f32
}

/// The terrain's surface keeps the two rules of the lit image's reference
/// (`crates/renderer/README.md`, "The lit image's reference"): each channel of its base colour
/// is a texel's centre bit for bit, and its roughness is at least a quarter.
#[test]
fn the_terrain_s_surface_is_at_texel_centres_and_rough_enough() {
    assert_eq!(ClientScene::PACKS.terrain.surface, TERRAIN_SURFACE);
    for (channel, value) in TERRAIN_SURFACE.base_colour.into_iter().enumerate() {
        let centre = (0..=u8::MAX).find(|&k| texel_centre(k).to_bits() == value.to_bits());
        assert!(centre.is_some(), "channel {channel}, {value}, is no texel's centre");
    }
    let roughness = ClientScene::PACKS.terrain.surface.roughness;
    assert!(roughness >= 0.25, "{roughness}");
}
