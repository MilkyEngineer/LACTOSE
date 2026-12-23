//! What the client's render side holds of a streamed scene: the capacities of the GPU scene,
//! the lights and the terrain, each a named constant (`README.md`, "The scene's
//! capacities"). [`ClientScene::PACKS`] is sized to three scenes of `tools/scene-gen`
//! together: `walkers`, 256 instances of the walker lit by 16 lights; `terrain`, sixteen
//! regions of one tile each; and `reduced`, 64 static quads. Every set of capacities is at or
//! under [`ClientScene::CEILING`], milestone 3's budget of them (D194).

use lactose_app::StreamBudget;
use lactose_presentation::RenderRigs;
use lactose_renderer::{HeapLayout, Pipeline, SceneDesc};
use lactose_terrain::TerrainSurface;

/// The scene a render side is made with ([`wire`](crate::wire),
/// [`ClientRender::with_scene`](crate::ClientRender::with_scene)): everything but the stages,
/// which are [`CookedShaders::scene`](crate::CookedShaders::scene)'s. A value a recovery uses
/// again on each new device.
#[derive(Clone, Copy, Debug)]
pub struct ClientScene<'a> {
    /// The slots of dynamic instances, `RendererDesc::instances`, and as many rows a frame.
    pub instances: u32,
    /// The GPU scene. Its `shaders` are not read.
    pub capacities: SceneDesc<'static>,
    /// The lights a frame holds, `GBufferDesc::lights`.
    pub lights: u32,
    /// The terrain.
    pub terrain: SceneTerrain,
    /// The rigs the frame's characters are posed from, or `None` for a scene of none, whose
    /// frames pose nothing. The render side holds a table of its own.
    pub rigs: Option<&'a RenderRigs>,
}

/// The terrain of a [`ClientScene`]: `TerrainDesc` without its stages and its target.
#[derive(Clone, Copy, Debug)]
pub struct SceneTerrain {
    /// The side of the world's regions in metres. No cooked asset states it, so the client
    /// does, and a region whose tile has another is refused at its admission.
    pub side: u32,
    /// The tiles on the device at once.
    pub capacity: u32,
    /// The tile table's width in entries.
    pub table: u32,
    /// The tiles that may be on their way at once.
    pub staging: u32,
    /// The one surface.
    pub surface: TerrainSurface,
}

/// The walkers drawn at once, each with a palette.
pub const WALKERS: u32 = 256;

/// The dynamic instances: the walkers, and the room the client keeps without a scene.
pub const DYNAMIC_INSTANCES: u32 = WALKERS + crate::render::INSTANCES;

/// How many times over a content pool holds what the scenes put in it: slack. No measurement
/// asks for the second: a region let go gives its ranges of these pools back at once, and the
/// driver releases before it admits (`crates/renderer/README.md`, "Arrival and departure").
const SLACK: u32 = 2;

/// The static instances: `reduced`'s 64.
pub const STATIC_INSTANCES: u32 = SLACK * 64;

/// The mesh table's records: three for each of the walker's mesh and `reduced`'s four quads,
/// one a mesh, one a level and one a part.
pub const MESH_RECORDS: u32 = SLACK * (1 + 4) * 3;

/// The clusters: the walker's and one for each quad.
pub const CLUSTERS: u32 = SLACK * (WALKER_CLUSTERS + 4);

/// The clusters of the walker's mesh.
const WALKER_CLUSTERS: u32 = 112;

/// The triangles of the walker's mesh.
const WALKER_TRIANGLES: u32 = 7_168;

/// The vertices of the walker's mesh, each skinned.
const WALKER_VERTICES: u32 = 4_864;

/// The bones of the walker's palette.
const WALKER_BONES: u32 = 64;

/// The vertices: the walker's and four for each quad.
pub const VERTICES: u32 = SLACK * (WALKER_VERTICES + 16);

/// The index pool's bytes: three a triangle, a mesh's rounded up to a multiple of four.
pub const INDEX_BYTES: u32 = SLACK * (WALKER_TRIANGLES * 3 + 4 * 8);

/// The skin pool's vertices: the walker's.
pub const SKIN_VERTICES: u32 = SLACK * WALKER_VERTICES;

/// The materials: the walker's and the quads' four.
pub const MATERIALS: u32 = SLACK * (1 + 4);

/// The skinning pre-pass's output: every walker's vertices.
pub const SKINNED_VERTICES: u32 = WALKERS * WALKER_VERTICES;

/// The palettes' bones a frame: every walker's.
pub const PALETTE_BONES: u32 = WALKERS * WALKER_BONES;

/// The clusters a frame draws: every walker's and every quad's.
pub const ENTRIES: u32 = WALKERS * WALKER_CLUSTERS + 64;

/// The triangles a frame draws with the opaque, one-sided pipeline: every quad's two.
pub const TRIANGLES: u32 = 2 * 64;

/// The triangles a frame draws with the same pipeline's skinned form: every walker's.
pub const SKINNED_TRIANGLES: u32 = WALKERS * WALKER_TRIANGLES;

/// The bytes of arrivals a frame carries: a region of the three scenes in a frame or two.
pub const ARRIVAL_BYTES: u32 = 1 << 20;

/// The lights a frame holds: the ceiling's, over `walkers`' sixteen. A pool of 64 bytes a
/// light and a frame's cost by the lights it is given, not by this (`README.md`).
pub const LIGHTS: u32 = ClientScene::CEILING.lights;

/// The side of a region, `terrain`'s and `reduced`'s, in metres.
pub const REGION_SIDE: u32 = 128;

/// The terrain's tiles: `terrain`'s sixteen regions.
pub const TILES: u32 = 16;

/// The tile table's width: the power of two at or above seven, the regions across the square
/// that `WorldConfig::shown`'s release radius of three keeps about the player.
pub const TILE_TABLE: u32 = 8;

/// The tiles on their way at once.
pub const TILE_STAGING: u32 = 4;

/// The terrain's surface, until a scene source states one. Each channel of the base colour is
/// the linear value of a texel of the G-buffer's sRGB target, 72, 96 and 56 of 255, so that
/// the target stores it exactly; and the roughness is at least a quarter: the two rules of
/// the lit image's reference (`crates/renderer/README.md`).
pub const TERRAIN_SURFACE: TerrainSurface =
    TerrainSurface { base_colour: [0.064_803_265, 0.116_970_666, 0.039_546_236], roughness: 0.875 };

impl ClientScene<'static> {
    /// The most of each capacity a client's scene is made with: milestone 3's budget of the
    /// device's memory (D194). A pack's own set is chosen at load, at or under it field by
    /// field, and no run of the client is made with it: `memory-m3` measures under it. Its side,
    /// surface and rigs are content and bound nothing.
    ///
    /// Its slots bound a mesh's detail, by the renderer's 32-bit check: `README.md`, "The
    /// scene's capacities", gives the triangles a mesh may hold.
    pub const CEILING: Self = Self {
        instances: 50_064,
        capacities: SceneDesc {
            static_instances: 450_000,
            mesh_records: 1_024,
            clusters: 16_384,
            vertices: 1_048_576,
            index_bytes: 4_194_304,
            skin_vertices: 131_072,
            materials: 256,
            // The renderer's defaults: the first pack with a texture sets the pool's two.
            textures: 2,
            texture_bytes: 8,
            entries: 131_072,
            triangles: {
                // The opaque and the alpha-tested pipeline, each one-sided and two-sided,
                // then the opaque one-sided one's skinned form, and no other.
                let mut triangles = [0; Pipeline::COUNT];
                triangles[0] = 524_288;
                triangles[Pipeline::ALPHA_TESTED as usize] = 524_288;
                triangles[Pipeline::TWO_SIDED as usize] = 524_288;
                triangles[(Pipeline::ALPHA_TESTED | Pipeline::TWO_SIDED) as usize] = 524_288;
                triangles[Pipeline::SKINNED as usize] = 1_835_008;
                triangles
            },
            skinned_vertices: 1_245_184,
            palette_bones: 16_384,
            arrival_bytes: 6 << 20,
            texture_lanes: 1,
            heap: HeapLayout { caller: crate::present::HEAP_SLOTS, transients: 0 },
            shaders: None,
        },
        lights: 256,
        terrain: SceneTerrain {
            side: REGION_SIDE,
            // A tile a region: no more are resident than the driver's budget of them.
            capacity: StreamBudget::ONE_ANCHOR.regions,
            table: 8,
            staging: 4,
            surface: TERRAIN_SURFACE,
        },
        rigs: None,
    };

    /// The client's scene: what a run over cooked packs is made with.
    pub const PACKS: Self = Self {
        instances: DYNAMIC_INSTANCES,
        capacities: SceneDesc {
            static_instances: STATIC_INSTANCES,
            mesh_records: MESH_RECORDS,
            clusters: CLUSTERS,
            vertices: VERTICES,
            index_bytes: INDEX_BYTES,
            skin_vertices: SKIN_VERTICES,
            materials: MATERIALS,
            // The renderer's two defaults and their eight bytes: no scene has a texture.
            textures: 2,
            texture_bytes: 8,
            entries: ENTRIES,
            triangles: {
                let mut triangles = [0; Pipeline::COUNT];
                triangles[0] = TRIANGLES;
                triangles[Pipeline::SKINNED as usize] = SKINNED_TRIANGLES;
                triangles
            },
            skinned_vertices: SKINNED_VERTICES,
            palette_bones: PALETTE_BONES,
            arrival_bytes: ARRIVAL_BYTES,
            texture_lanes: 1,
            // The present side's slots; no pass of the frame samples a transient image.
            heap: HeapLayout { caller: crate::present::HEAP_SLOTS, transients: 0 },
            shaders: None,
        },
        lights: LIGHTS,
        terrain: SceneTerrain {
            side: REGION_SIDE,
            capacity: TILES,
            table: TILE_TABLE,
            staging: TILE_STAGING,
            surface: TERRAIN_SURFACE,
        },
        rigs: None,
    };
}
