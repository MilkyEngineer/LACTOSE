# lactose-terrain

Terrain: one cooked height tile a region; the clipmap that draws the tiles, through the
renderer's `RenderFeature` provider trait; and the collision a tile exports, one part of its
region's `CollisionMesh`. The cook cuts the tiles from a scene's heights and calls the export.
The client binary registers the provider and hands it each region's arrival.

| | |
|---|---|
| Tier | backend, with one exception edge, to `lactose-renderer` (`crate-tiers.toml`) |
| Determinism boundary | outside |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: implemented.** Every body is written: the tile, the cut, the export, the clipmap,
the provider and its two stages, with the cook's two parts and the heights of `cargo xtask
scene`. The rows of "Proof" run on the host, on null and on the M1's device, under native
Metal, MoltenVK and KosmicKrisp. `lactose-app-client` registers it ("What the client calls").
This file is the contract the consumers below meet, and every sentence under
"Behaviour the signatures cannot express" is one a dependent crate may rely on. Architecture
sections 2, 3, 5.3, 12.4, 12.5 and 22.1 are the design; where this file and the architecture
disagree, the architecture wins and this file is wrong. Decision D184 records the choices
those sections left open, with what each rules out.

Amending a signature is allowed in the change that needs it. Say so in the change description
and list what changed, because the cook, the scene generator, the client binary and the tests
of `lactose-app` are written against this surface.

## Surface

| Item | Purpose |
|---|---|
| `SPACING`, `SIDE_MAX`, `HEIGHT_MAX`, `COORDINATE_MAX` | The lattice's numbers: one metre between samples, a tile of at most 1024 m a side, a height of at most 16,384 m either way, and no sample beyond 2^30 m on x or z |
| `HeightTile` | One region's heights, valid by construction: `new`, `cell`, `side`, `origin`, `samples`, `at`; the cooked form, `HEAD_BYTES`, `cooked_len`, `encode`, `decode`; the collision it exports, `collision`, and that collision's height at a point, `height`. The asset kind `terrain::height_tile` at `FORMAT_VERSION` 1 |
| `HeightTileLoader` | The kind's loader: `HeightTile::decode`, and no dependency |
| `tile_name`, `tile_asset` | The name a region's tile is published under, and the reference every reader asks for |
| `region_side` | Which sides a terrain lies under: a scene's `side` as a whole number of metres |
| `HeightSource`, `CellRect` | A scene's heights, the file a scene source names: `MAGIC`, `VERSION`, `HEAD_BYTES`, `ENDING`, `new`, `origin`, `extent`, `samples`, `encode`, `decode`; the cells it covers, `cells`; the cut to one region's tile, `tile` |
| module `clipmap` | The drawn mesh as the host states it: `LEVELS`, `RING`, `COARSEST`, `QUADS`, `VERTICES`, `CELL`, `CELL_MAX`, `EYE_MAX`; `centre`, `origin`, `cell_of`, `vertex` with `ClipVertex`, `relative` |
| `TileEntry`, `TerrainPush` | The two records the host and the stages agree on: an entry of the tile table, and the push block |
| `Terrain`, `TerrainDesc`, `TerrainSurface` | The provider: `new`, `admit`, `release`, `region`, `submitted`, `torn`, `memory`, `stats`, `PIPELINES`, `HEAP_SLOTS`, `TABLE_MAX`, `LABEL`, and `RenderFeature`; what it is made with, with `tile_bytes`, `device_bytes` and `upload_bytes` |
| `TerrainPool`, `TerrainMemory`, `TerrainStats`, `TileStatus` | The fixed capacities as pools, the memory report by pool and by class, the counters, and how far a held region's tile has got |

The crate exports no trait and has no `#[doc(hidden)]` item. It registers nothing in a world:
no system, component or resource.

## What each consumer needs, and where this surface gives it

`tests/consumers.rs` compiles each row's use, in the `integration` binary, and runs none of it.

| Consumer | Needs | Gets |
|---|---|---|
| `terrain-impl` | Every body; the two stages; the cook's two parts; the heights of `cargo xtask scene`; its proofs | Every signature here, each rule below with the test that holds it ("Proof"), and what it inherits from other crates' texts |
| The cook: `cook-region`'s step and `cook-collision`'s list of parts | The tile's part, `fn(&Region<'_>) -> Result<Option<(String, CookedAsset)>>`, and the collision's part, `fn(&Region<'_>) -> Result<Option<Vec<MeshSource>>>`; what of the scene source each reads | `HeightSource::{decode, cells, tile, ENDING}`, `region_side`, `HeightTile::{encode, collision}`, `tile_name`, `CookedAsset::new::<HeightTile>`; "The heights file", "The cut", "The collision export" |
| `cargo xtask scene` (`lactose-scene-gen`) | The heights' writer, in the one format the cook reads | `HeightSource::{new, encode}`; "The scene" |
| The client binary (`client-stream`): `lactose-app-client` | The registration; the heap slots it gives; the stages it hands in; how it forwards a region's arrival, its release and a frame's end | `Terrain::new` over `Renderer::device`, `Renderer::add_feature`, `Renderer::feature_mut`; `Terrain::HEAP_SLOTS`, none; `TerrainDesc::stages`; `Terrain::{admit, release, submitted, torn}`; `HeightTileLoader` for its store; "What the client calls" |
| `characters-sim`: criterion 5(a), in `lactose-app`'s `integration` binary | Each root within the collision's tolerance of the surface, asserted against the cooked heights | `HeightTile::decode` of the cooked bytes and `HeightTile::height`, through a dev-dependency on this crate |
| `scene-frame`, `measure-m3` | The reference over the terrain; the terrain's pipelines and its part of the frame | `clipmap::{centre, vertex, cell_of, relative}` and `HeightTile::at`, "The reference"; `Terrain::PIPELINES`, one; one draw of `clipmap::VERTICES` vertices in the geometry pass and at most one copy pass before it |
| `memory-m3`, `budgets` | The tile's bytes, the buffers by pool, the collision's triangles and cooked bytes a region | `HeightTile::cooked_len`, `TerrainDesc::{tile_bytes, device_bytes, upload_bytes}`, `Terrain::{memory, stats}` through `Renderer::feature`; "Costs" |
| `recovery` (D183) and every later device loss | What a new device rebuilds | "A lost device": a new `Terrain` on the new device, and every loaded region admitted again |
| `boom` | Nothing new | The terrain is in its region's `CollisionMesh` |
| `lactose-physics-api` (its consumer row `terrain`) | The export's surface convention, and the spacing chosen under the density rule | "The collision export": `MeshSurface::default()`; "The spacing": one metre, which counts at most 18 boxes of the rule's 32, and 18 where it is near flat |

## Behaviour the signatures cannot express

### The lattice

- **The lattice is the world's whole metres on x and z.** A lattice point is `[x, z]` in an
  `i32` each, in simulation space, whose y is up. A height is the world's y at a lattice
  point. Every rule of the crate but `HeightTile::height` and `clipmap::relative` is integer
  arithmetic on lattice points and comparison of samples, so it is the same on every host
  by construction.
- **A region's cell** is `[x, y]` as a scene source's `cell` is: its `x` along the world's x
  and its `y` along the world's z (`tools/cook/README.md`, "The scene source"). The region
  at `cell`, in a world whose regions are `side` metres on a side, is the square from
  `cell * side` to `cell * side + side` on each axis. `clipmap::cell_of` is that rule on the
  lattice: `floor(point / side)`, an integer division that rounds down. It agrees with the
  cook's region rule for a placement, which divides and floors in `f64`, at every lattice
  point.
- **The bounds.** No sample is beyond `COORDINATE_MAX`, 2^30 m, on x or z either way.
  `clipmap::CELL_MAX` render cells of 64 m are that distance, and a clipmap is centred within
  `clipmap::EYE_MAX`, 2^20 m, of a cell inside it. So every lattice point of a drawn mesh is
  an `i32`, and its distance from the camera's cell on x and z is a whole number below 2^24,
  which an `f32` holds exactly. `src/lib.rs` asserts both sums.

### The tile

- **A region holds at most one tile, and the tile is the region's.** It lies on the region's
  cell and its side is the region's side, so D181's region rule stands: a world's regions are
  one square grid, and there is no tile of another size. A tile of side `side` holds
  `(side + 1) * (side + 1)` samples: the lattice points of its square, both edges included.
  Sample `(i, j)` is the height at `x = cell[0] * side + i`, `z = cell[1] * side + j`, and is
  stored at index `j * (side + 1) + i`, row by row.
- **Neighbours each hold the samples of the edge they share.** A tile is whole without its
  neighbours: the collision, the height at a point and the drawn mesh of a region read that
  region's tile alone. The two copies are equal bit for bit, because both are cut from one
  `HeightSource` ("The cut"). A tile that reached a pack by another route is not held to its
  neighbours by this crate.
- **A sample** is an `f32` in metres: finite, at most `HEIGHT_MAX` in magnitude, and never
  `-0.0`. It is not quantised. Neighbouring `f32` values are at most 2^-10 m apart at
  `HEIGHT_MAX` and 2^-17 m apart below 64 m, so the format's own error is far under the
  collision's tolerance, and it is the same `f32` that the collision widens and the vertex
  stage reads ("The collision export", "The clipmap"): the drawn height and the collision's
  are the same bits because neither is computed.
- **A tile holds heights and nothing else**: no normal, no material, no hole and no second
  layer. The drawn normal is the face's ("The stages"), and the surface is the provider's
  one `TerrainSurface`.
- **The asset.** Kind `terrain::height_tile`, `AssetKind::from_name` of that name;
  `FORMAT_VERSION` 1. The name is `tile_name(region)`: `regions/`, the region's ID as sixteen
  lowercase hexadecimal digits, `.heights`, as `collision_name` names a region's collision.
  The ID is `AssetId::from_name` of the name, which `tile_asset(region)` holds as an
  `AssetRef<HeightTile>`. The asset has no dependency. It is not a `SimulationAsset`: no
  world reads it, and the simulation meets the terrain through its region's `CollisionMesh`
  alone.
- **The cooked bytes**, every integer and every sample's bits little-endian:

  | Offset | Field |
  |---|---|
  | 0 | The format version, a `u32`: 1 |
  | 4 | `side`, a `u32` |
  | 8 | `cell[0]`, an `i32` |
  | 12 | `cell[1]`, an `i32` |
  | 16 | The samples, `(side + 1) * (side + 1)` of them, each an `f32`'s four bytes, in order |

  The length is `HeightTile::cooked_len(side)`, `16 + 4 * (side + 1)^2`: 4,372 bytes at
  32 m, 66,580 at 128 m, 264,212 at 256 m and 4,202,516 at `SIDE_MAX`. The head is
  `HEAD_BYTES`, 16, as long as a `TileEntry`.
- **What `new` and `decode` refuse**, each `InvalidData` and the first of these the answer:
  a side of zero or over `SIDE_MAX`; a cell whose tile would hold a sample beyond
  `COORDINATE_MAX`; a sample count that is not the side's; then, in sample order and naming
  the index, a sample that is not finite, that is `-0.0`, or that is over `HEIGHT_MAX` in
  magnitude. Before those, `decode` refuses bytes that end inside the head (`InvalidData`)
  and then another format version (`VersionMismatch`); and where `new` refuses a sample
  count, `decode` refuses a length that is not `cooked_len` of the side the head states,
  before it allocates for the samples. Every test is an integer comparison, an IEEE
  comparison or a comparison of bits, so the answer is the same on every host.
- **`encode` and `decode` are each other's reverse**, bit for bit, for every tile. `encode`
  computes nothing. `HeightTileLoader::load` is `decode`, and then refuses a dependency
  (`InvalidData`).
- **On the device a tile is a range of a buffer, read by address.** It is not an image, so
  the terrain takes none of `HeapLayout::caller`'s slots (`Terrain::HEAP_SLOTS`, zero), no
  format of `lactose-rhi-api` is asked for, and a sample is read with no filter: the vertex
  stage reads the `f32` the cook wrote ("The provider").

### The heights file

- **A scene's heights are one file**, a `HeightSource`: a rectangle of samples on the lattice
  from `origin` over `extent`, `extent[0] + 1` samples along x by `extent[1] + 1` along z,
  sample `(i, j)` at `x = origin[0] + i`, `z = origin[1] + j` and at index
  `j * (extent[0] + 1) + i`.
- **Its bytes**, every integer and every sample's bits little-endian:

  | Offset | Field |
  |---|---|
  | 0 | `MAGIC`, the eight bytes `heights\0` |
  | 8 | `VERSION`, a `u32`: 1 |
  | 12 | `origin[0]`, an `i32`: the least x |
  | 16 | `origin[1]`, an `i32`: the least z |
  | 20 | `extent[0]`, a `u32`: the length along x |
  | 24 | `extent[1]`, a `u32`: the length along z |
  | 28 | The samples, `(extent[0] + 1) * (extent[1] + 1)` of them, each an `f32`'s four bytes |

- **A height crosses from its writer to the cook as bits, never as a decimal.** The scene
  source is JSON, and its numbers hold their writer's bits by a rule of their own; the
  heights are a file beside it so that no number of theirs is parsed. The scene source
  states one string of the terrain, the file's path.
- **What `new` and `decode` refuse**, each `InvalidData` and the first of these the answer:
  an extent of zero on either axis; a rectangle that reaches beyond `COORDINATE_MAX`; a
  sample count that is not the extent's; then, in sample order and naming the index, a
  sample that is not finite or is over `HEIGHT_MAX` in magnitude. Before those, `decode`
  refuses bytes that end inside the head or do not begin with `MAGIC` (`InvalidData`) and
  then another version (`VersionMismatch`); and where `new` refuses a sample count, `decode`
  refuses a length that is not the head and the extent's samples, before it allocates. A
  `-0.0` is accepted, and cut as `0.0`.
- **The scene source's key.** A scene with a terrain states it by one optional top-level key
  of its scene source:

  | Key | Value |
  |---|---|
  | `terrain` | Optional. An object with exactly one key, `heights`: a string, the path below `SOURCES` of the scene's heights file, whose name ends in `HeightSource::ENDING`, `.heightfield` |

  A source without the key has no terrain and cooks to the bytes it cooked to before the key
  existed; a cook that predates the key refuses a source that carries it, as an unknown key.
  The file is read because the scene source names it, as a `.gltf` source's buffer is: no
  listing of the directory finds it, and it is no source of its own. The key is the scene's
  and not a region's: one file is cut for every region, so two regions' tiles cannot
  disagree on their edge. The reader of the key and its row in `tools/cook/README.md`, "The
  scene source", are `terrain-impl`'s, on its branch, as `cook-collision` added
  `collision`.

### The cut

- **The side.** `region_side(side)` turns the scene's `side` into the tile's: it refuses
  (`InvalidData`) a side that is not finite, not a whole number of metres, not above zero,
  over `SIDE_MAX`, or not a multiple of `clipmap::COARSEST`, 32 m. A scene with no terrain is
  held to none of this.
- **The heights cover whole cells.** `HeightSource::cells(side)` gives the rectangle of cells
  the heights cover, and refuses (`InvalidData`) heights whose origin or extent, on either
  axis, is not a multiple of `side`.
- **Every cell the heights cover is a region the scene source lists**, or the cook refuses
  the scene source (`InvalidData`, naming the cell). A terrain under no region would be drawn
  by no arrival and bound by no solver, so it is a mistake in the source and is said. A
  region may hold no placement: it cooks to a block of no instance and a baseline of no
  row, as before, and to its tile and its collision. A generator that writes a terrain lists
  a region at each cell the terrain covers, whether or not a placement stands there.
- **A region the heights do not cover has no terrain**: no tile, and no terrain in its
  collision. `HeightSource::tile` answers `None` for its cell.
- **The cut copies.** Sample `(i, j)` of a region's tile is the source's sample at the same
  lattice point, its bits unchanged, but that a `-0.0` is written `0.0`. Nothing is
  resampled, filtered or computed, so the cut is the same on every host and neighbours agree
  on their edge.
- **The two parts.** Lane `terrain-impl` adds two functions to `lactose-cook`, each over the
  region the step hands a part, which gains the scene's decoded heights (`tests/consumers.rs`,
  `cook`):
  - the tile's part, an entry of `src/region/mod.rs`'s `PARTS` after the collision's: the
    region's tile under `tile_name(region)`, as
    `CookedAsset::new::<HeightTile>(tile.encode(), [])`, or none for a region the heights do
    not cover. The step adds the asset's ID to the region's asset set, so a region's arrival
    brings its tile;
  - the collision's part, an entry of `src/region/collision.rs`'s `PARTS` after the
    scenery's: one piece, `tile.collision()`, or none.

  Both read the region's cell, the scene's side and the scene's heights, and nothing else of
  the region: no placement and no mesh.

### The spacing

- **One metre**, `SPACING`: the cooked lattice's, the collision export's and the clipmap's
  finest level's. It is not a parameter: a sample's index is its distance from the tile's
  origin in metres. Another spacing is another `FORMAT_VERSION`, and moves every rule here.
- **Against the cook's density rule** (decision 5.12; D174): a cube of edge `DENSITY_EDGE`,
  1.25 m, placed anywhere, may meet at most `DENSITY_LIMIT`, 32, triangles' bounding boxes.
  A sheet of 1 m cells cut in two triangles each counts at most 18, whatever its heights, and
  18 where it is near flat, as the generated heights are: two boxes are near on every axis, y
  included, so a steep sheet's columns meet fewer of a cube's. It leaves 14 or more for the
  scenery that stands on it. At 0.5 m a flat sheet counts 32 and leaves none, so a 0.5 m
  terrain would be refused under the first triangle of scenery; at 2 m it counts 8, and the
  collision would be four times coarser than the drawn surface's finest level needs to be.
  `density_count` gave 18 for a region of value noise of the generated heights' shape at
  each of 32 m, 128 m and 256 m ("Costs").
- **The lattice starts at the region's origin and is exact in binary**, so no vertex's box
  straddles a cell of the count by rounding, and two regions' sheets end on the same line.

### The collision export

`HeightTile::collision` is the whole of what a region's `CollisionMesh` takes of its terrain.

- **Vertices.** One for each sample, in the samples' order: vertex `j * (side + 1) + i` is
  `(cell[0] * side + i, h, cell[1] * side + j)`, with `h` sample `(i, j)`. The x and the z
  are integers converted to the simulation scalar and the y is the `f32` widened to it. The
  scalar is 64-bit (D146), so each of the three is exact, on every host, and the collision's
  heights are the tile's bits. A 32-bit scalar would hold a lattice point exactly only
  within 2^24 m, and `COORDINATE_MAX` would move with it.
- **Triangles.** Two for each cell of the lattice, `2 * side * side` in all, cell by cell
  with `j` outer and `i` inner. With `v00` the vertex of sample `(i, j)`, `v10` of
  `(i + 1, j)`, `v01` of `(i, j + 1)` and `v11` of `(i + 1, j + 1)`, a cell's are
  `[v00, v11, v10]`, then `[v00, v01, v11]`. The diagonal runs from `v00` to `v11`, and each
  triangle's normal, `(b - a) x (c - a)`, has a positive y. They are the split and the
  winding of `lactose-physics-api`'s conformance terrain, and the clipmap draws the same two
  triangles ("The clipmap").
- **Surface.** `MeshSurface::default()`. The heights file names no friction, restitution or
  collision groups, and no convention for stating another exists: one would be a key of the
  scene source's `terrain` object, and a change of this section. A region's mesh has one
  surface, so the scenery that stands on a terrain carries `MeshSurface::default()` too, as
  every source's export does today, or the cook's assembly refuses the region.
- **It always passes the mesh rules.** Every vertex is finite and far inside `f32::MAX`, no
  two vertices share both x and z, so no triangle names two equal points, and a tile holds
  at least two triangles. `MeshSource::encode` finds no `-0.0` to rewrite.
- **Its place in the region's mesh** is after the scenery's pieces, whole, in one piece
  (D174: "a region's terrain is no placement, and enters whole"). The scene source's
  `collision` list does not name it, and a region with a terrain has a collision whether or
  not that list names a mesh.
- **Its size.** `(side + 1)^2` vertices and `2 * side^2` triangles, which cook to
  `40 + 24 * (side + 1)^2 + 24 * side^2` bytes alone: 2,048 triangles and 50,752 bytes at
  32 m, 32,768 and 792,640 at 128 m, 131,072 and 3,158,080 at 256 m ("Costs").
- **At the border of two regions** each region's sheet ends on the shared line, with equal
  heights at equal points: the two meshes meet with no gap and no overlap, and neither holds
  a triangle of the other. A body on the border meets both regions' meshes where both are
  bound. What a solver does at the seam between two meshes is `lactose-physics-api`'s, as
  it is between a region's scenery and its neighbour's.
- **The height at a point.** `HeightTile::height(x, z)` is the y of that mesh above `(x, z)`:
  the plane of the triangle of the point's cell that holds it, `[v00, v11, v10]` where
  `fx >= fz` and `[v00, v01, v11]` otherwise, in barycentric form:

  ```text
  fx >= fz:   (1 - fx) * h00 + (fx - fz) * h10 + fz * h11
  otherwise:  (1 - fz) * h00 + (fz - fx) * h01 + fx * h11
  ```

  A point on the tile's edge is inside the tile, and a point on the far edge belongs to the
  last cell. It is computed in the simulation scalar by additions, subtractions and
  multiplications alone, in the order its doc comment writes, with no fused multiply-add,
  so it is the same bits on every host. At every lattice point, the far edges included, it
  is the sample exactly: two of the three weights are zero and the third one. Along an edge
  two tiles share it is the same bits from either tile, since the weight of the sample off
  the edge is zero and the other two terms are the same products. A form that adds a
  difference of samples to a sample, `h00 + fx * (h10 - h00)`, is the same plane and is
  neither: the difference rounds. Nothing a world runs calls it: it is what a test holds a
  body's height against.

### The clipmap

The terrain is drawn as one mesh that is a function of the latched camera alone, and
`clipmap` states it vertex by vertex. The vertex stage is a transcription of those functions.

- **The levels.** `LEVELS`, six. Level `l` has a spacing of `2^l` metres: level 0 is the
  cooked lattice's and the collision's, and level 5 is `COARSEST`, 32 m. Each level is a
  square of `RING`, 128, cells a side, so level 0 spans 128 m and level 5 4,096 m.
- **Where a level lies.** `origin(centre, l)` is, on each axis,
  `(centre & !(2^(l + 1) - 1)) - 64 * 2^l`: the centre snapped down to the lattice of the
  level above, stepped back half the level's side. So a level's corners lie on the next
  level's lattice, its square lies inside the next level's with 31 of that level's cells or
  more to spare on every side, and it reaches more than `62 * 2^l` metres from the eye on
  each of x and z: 62 m at level 0 and 1,984 m at level 5.
- **No level draws under a finer one.** A quad of a level above zero that lies inside the
  square of the level below it, edges included, is dropped. That square is 64 by 64 of this
  level's cells and lies on its lattice, so 4,096 of a level's 16,384 quads are dropped and
  none is cut. A frame draws at most 77,824 quads, 155,648 triangles.
- **The stitch.** On every level but the coarsest, a corner on the level's outer edge whose
  index along that edge is odd is drawn at the corner one below it along the edge, with that
  corner's height. The edge of a level is then the edge of the coarser quads around it,
  vertex for vertex: the quads along it are drawn as wider triangles and some of no area,
  which cover the same ground, and every triangle with an area keeps a normal whose y is
  positive. There is no skirt, no trim strip and no morph.
- **One draw.** `draw(0..VERTICES, 0..1)`: 589,824 vertices, six for each of `QUADS`,
  98,304, with no vertex buffer and no index buffer. A vertex is told from its index alone
  (`clipmap::vertex`): its level, its quad's row and column, and its corner of
  `[v00, v11, v10, v00, v01, v11]`, the collision's two triangles in the collision's
  winding. A vertex of a dropped quad is written outside the clip volume.
- **A quad reads one tile**: the tile of the region at `cell_of` its corner of least x and z.
  A region's side is a multiple of `COARSEST`, so no quad of any level crosses a region's
  edge, and a stitched corner stays in its quad's region. Every corner of the quad takes its
  height from that tile, which holds the samples of its own edges.
- **A quad whose region has no tile on the device is not drawn**: its vertices are written
  outside the clip volume, and the terrain has a hole there. That is a region the heights
  do not cover, a region not loaded, and a region whose tile no frame has carried yet.
- **No crack.** A drawn vertex is a function of its lattice point and of one sample, and two
  tiles that hold a point hold equal samples there. So two triangles that share a point
  share the vertex bit for bit: inside a level, across the stitch and across a region's
  edge.
- **The finest level is the collision.** Inside level 0's square but for its outer ring of
  quads, where the stitch moves corners, each drawn triangle is a triangle of
  `HeightTile::collision`: the same three lattice points, the same three `f32`s, the same
  order. So the drawn surface and the collision's are one surface for more than 61 m around
  the eye on each axis.
- **Coarser levels subsample.** Level `l` reads every `2^l`-th sample and filters nothing.
  Where a level's edge passes over the ground as the eye moves, the surface changes by what
  the finer samples add, at once. Milestone 3 accepts it: the proof scene's relief is a few
  metres over tens of metres, and the nearest edge is 62 m away.

### The centre

- **The centre is chosen on the GPU, from the latched camera.** The vertex stage reads the
  view it is pushed the address of, the frame's camera buffer: the camera's cell,
  `ViewData::camera.cell`, and the eye's offset from that cell's centre, `ViewData::eye`. On
  each of x and z the centre is `cell * 64 + floor(eye)`.
- **It converts through the render-space type** (architecture section 12.4).
  `clipmap::centre(RenderPosition)` is the host's statement of it, and takes that type
  alone: `cell` the camera's cell and `offset` the eye's offset. The camera's cell is the
  pivot's and the eye is a boom away from the pivot, so the offset is not held to half a
  cell: it is held to `EYE_MAX`. A simulation position reaches the clipmap only as
  `RenderPosition::from_sim` of it.
- **The late latch moves nothing after the centre is chosen**, because the centre is chosen
  after the latch, from what the latch wrote. The terrain does no view-dependent work on the
  CPU: it reads no camera, pads nothing by a rotation or a boom change, and section 5.3's
  rule for CPU work is met by there being none. Which tiles are on the device is a function
  of the regions the client holds, not of the view.
- **A camera no terrain is drawn from.** Where the camera's cell is beyond `CELL_MAX` on x
  or z either way, or the eye's offset is not finite or is beyond `EYE_MAX` on x or z either
  way, `centre` is `None`. The stage makes the same test, the offset's on its bits so that
  no compiler's fast math decides it, and writes every vertex outside the clip volume. The
  host's `centre` is tested so; no device test draws from such a camera.
- **The eye's height is not read.** The mesh is the same from any height. A camera far above
  the ground draws triangles finer than it needs, and never a wrong one.

### The stages

Two stages, cooked by RICOTTA for each target as the renderer's are and handed over in
`TerrainDesc::stages`. `Terrain::new` holds each to its row: its kind, its push block's size,
no heap use, no specialisation constant, and for the fragment stage its `inputs` and
`outputs`. Each is a transcription of the host functions named beside it.

| Stage | Field | Push block | Constants | `inputs`, `outputs` | The host's statement |
|---|---|---|---|---|---|
| The terrain's vertex stage | `TerrainDesc::stages.vertex` | `TerrainPush::BYTES` | None | | `clipmap::{centre, vertex, cell_of, relative}`, `TileEntry::index`, `CameraData::clip`; the face's normal and the earlier position, below |
| The terrain's fragment stage | `TerrainDesc::stages.fragment` | `TerrainPush::BYTES` | None | 0, `Target::G_BUFFER_MASK` | `MotionView::motion`, `GBufferTexel::pack` |

- **The sources** are `terrain-impl`'s, under `shaders/terrain/`. They import
  `lactose.renderer` for the view's records, `lactose.surface` for `SurfaceSample` and
  `lactose.gbuffer` for the pack, and write all five targets through that module, as
  "Providers in the geometry pass" of `crates/renderer/README.md` asks.
- **The cell's size is the module's constant**, 64 m, and no specialisation constant: the
  stages turn a cell into metres in integers. `src/lib.rs` holds `clipmap::CELL` to
  `RenderPosition::CELL_SIZE`.
- **A vertex**, for vertex id `v`: `centre` from the view; `clipmap::vertex(centre, v)`;
  the quad's region `cell_of(quad, side)`; that region's entry, at
  `TileEntry::index(cell, table)` of the table; the entry holds the region's tile where its
  `first` is not `TileEntry::EMPTY` and its `cell` is the region's; the height, the `f32`
  at word `first + j * (side + 1) + i` of the tiles buffer for the point's place `(i, j)` in
  the region; the position `clipmap::relative(point, height, camera.cell)`; and the clip
  position `CameraData::clip` of it. Where `centre` or `vertex` is `None`, or the entry
  holds no tile of the region, the clip position is `(2, 2, 2, 1)`: outside the clip volume
  on every axis.
- **The position is the host's, bit for bit.** `relative`'s x and z are a difference of
  integers, exact in an `f32`. Its y is `height - cell[1] * 64.0`: the product is by a
  power of two and exact, so a stage that fuses it with the subtraction gives the same
  bits.
- **The normal is the face's.** For triangle `k`, vertices `3k`, `3k + 1` and `3k + 2` at
  `a`, `b` and `c`, each `(x, height, z)` after the stitch: the unit vector along
  `(b - a) x (c - a)`, in `f32`, with the differences on x and z taken in integers. Each of
  the three vertices computes it from the same three points, so it is constant over the
  face, along the world's axes, with a positive y. A triangle of no area has no normal and
  covers no pixel.
- **Motion.** The earlier position is the same world point under the camera before:
  `MotionView::before.clip(clipmap::relative(point, height, before.cell))`. The fragment
  stage's motion is `MotionView::motion` of the two clip positions as the vertex stage wrote
  them, and its distance the clip position's `w`, as the renderer's own stages have it.
- **The surface.** The fragment stage packs, by `GBufferTexel::pack`, the sample whose
  `base_colour` and `roughness` are `TerrainSurface`'s, pushed; whose `normal` is the face's;
  and whose `alpha` is one, `emissive` zero, `metallic` zero, `occlusion` one and `model`
  `SurfaceSample::STANDARD`. `SurfaceSample` is frozen (D177) and the terrain adds no field
  to it.
- **The front face is the upper one.** The world is right-handed with y up and a triangle's
  front is the side its vertices run anticlockwise on as displayed (`lactose-rhi-api`), so a
  triangle whose normal has a positive y faces a camera above the surface. The pipeline culls
  back faces: a camera under the ground sees no terrain.

### Records

Each record is stated once: the host's type gives the bytes, and a shader declares it as
below, in 4-byte scalars and 8-byte addresses. The static assertions of `src/lib.rs` hold
each size and each offset.

| Record | As a shader declares it | Stride |
|---|---|---|
| `TileEntry`, entry `TileEntry::index(cell, table)` of the tiles buffer | `int cell[2]` (0), `uint first` (8), `uint reserved` (12) | 16 |
| `TerrainPush`, the push block of both stages | the view's address (0), the tiles buffer's address (8), `float base_colour[3]` (16), `float roughness` (28), `uint side` (32), `uint table` (36) | 40 |

- **The tiles buffer**: the table, `table * table` entries from byte 0, then `capacity` tile
  slots of `4 * (side + 1)^2` bytes each. An entry's `first` is a tile slot's first word,
  counted in 4-byte words from the buffer's start: slot `s` begins at word
  `4 * table^2 + s * (side + 1)^2`. `Terrain::new` refuses a description whose tiles buffer
  is 4 GiB or more, a `device_bytes` of 2^32 or more: so every word index is below 2^30, and
  four times it, the byte's offset a stage forms, is a `u32`, and no stage's 32-bit
  arithmetic on a word or a byte wraps. `TileEntry::EMPTY` is far outside every buffer.
- **The table is a torus over the regions' cells.** The entry of the region at `cell` is at
  `(cell[0] & (table - 1)) + (cell[1] & (table - 1)) * table`, the cells in two's complement
  and `table` a power of two. Two regions whose cells differ by a whole number of table
  widths on both axes share an entry. The entry names the one cell it holds, and a stage
  compares, so a region is never drawn with another's heights; and the provider refuses the
  second of two such regions while it holds the first ("The provider").
- **The staging buffer**: a table of `table * table` entries, each `TileEntry::NONE`, written
  and flushed when the provider is made and never again; then `staging` slots, each an entry and a
  tile's samples, `16 + 4 * (side + 1)^2` bytes. A staging slot is the cooked tile's length:
  `HeightTile::HEAD_BYTES` is an entry's size.
- **The push block.** The recorder writes the two addresses with `push_address`, from the
  graph's ids, and the rest with `push_bytes(TerrainPush::TAIL, &push.tail())`. It pushes
  every byte its stages read and relies on nothing the pass pushed before it.

### The provider

`Terrain` is made once for a device, with every capacity fixed for its life (decision 5.14:
nothing grows).

- **What it owns on the device**: the tiles buffer, `MemoryClass::Device` with the usages
  `DEVICE_ADDRESS | COPY_DESTINATION`, which no host call ever writes or reads; the staging
  buffer, `MemoryClass::Upload` with the usage `COPY_SOURCE`, which the host writes and
  frames copy from; and one graphics pipeline. No image, no heap slot, no transient.
- **Every write of the staging buffer is flushed.** Each `write_buffer` of it, in `new`, in
  `admit` and in `submitted`, is followed in the same call by a `flush_buffer` of the range
  it wrote, before any frame that reads the range is declared. On a device that reports
  `coherent_host_memory` the flush does nothing; on one that does not, a write left
  unflushed is a copy of stale bytes, which no comparison of a coherent device shows.
- **`new` refuses** (`InvalidData`, naming the field) a `side` `region_side` would refuse of
  the same number; a `capacity` of zero; a `table` that is zero, not a power of two or over
  `TABLE_MAX`, 256; a `staging` of zero or over `capacity`; a description whose tiles buffer
  is 4 GiB or more ("Records"); a surface with a channel or a roughness outside zero to
  one; and a stage that misses its row, naming the stage and the column. Then it returns
  what the device returns. After any error nothing it made is left on the device.
- **A tile reaches the provider in `admit`**, from the region's arrival: the
  `RegionArrival` the client hands `Renderer::admit` in the same turn. The tile is the handle
  whose ID is `tile_asset(region)`'s. No kind is scanned for, and every other handle is
  passed over. A set with no such handle has no terrain: the call holds nothing of the
  region and answers zero.
- **An accepted tile** takes a tile slot and its table entry at once, so the pools say what
  is held whatever the device has been told. Its samples are copied into a staging slot in
  the call where one is free, and otherwise in the first `submitted` at which one is, in
  admission order (`TerrainStats::waited` counts those), each write flushed. The provider
  keeps the asset's handle until its samples are in staging, and no longer. The call
  answers the bytes a frame has yet to carry for it: the samples and the entry,
  `tile_bytes + 16`.
- **`admit`'s refusals are whole**: after one the terrain holds what it held, but for the
  counts.

  | Refusal | Error | Counted |
  |---|---|---|
  | A region already held | `InvalidData` | `TerrainStats::refused` |
  | The handle under the tile's ID is not a loaded `HeightTile` | `InvalidData` | `refused` |
  | A tile whose side is not `TerrainDesc::side`, or whose cell is a held region's | `InvalidData` | `refused` |
  | No tile slot free | `ResourceExhausted`, naming `TerrainPool::Tiles` | `refused`, and the pool's `refused` |
  | The tile's entry is held by a region at another cell | `ResourceExhausted`, naming `TerrainPool::Table` | `refused`, and the pool's `refused` |
  | The device refuses a write of the staging buffer | The device's error | `refused` |

  An arrival that fails both pools names `Tiles`, the first in `TerrainPool::ALL`'s order,
  and counts in both. `TerrainPool::Staging` refuses nothing: a tile that finds no staging
  slot free waits for one.
- **`release`** lets a region go and says whether it held a tile. The tile slot and the
  entry are the next arrival's at once. The first frame declared after it draws none of the
  region. What no frame had carried of the tile is dropped, with the handle, and a staging
  slot it held is free once no frame can read it. A region the terrain does not hold is no
  error: the client calls `release` for every region its renderer releases.
- **`region`** says how far a held region's tile has got: its cell, and the bytes no
  submitted frame has carried yet. At zero every frame declared from then on draws the
  region's terrain, until its release.
- **The pools.** `TerrainMemory::pools`, by `TerrainPool::index`: `Tiles`, in tiles, of
  `capacity`; `Table`, in entries, of `table * table`; `Staging`, in slots, of `staging`,
  whose `used` is the slots a write must still wait for. Each is a `PoolUse` as the
  renderer's are: `capacity`, `used`, `peak`, `refused`. `device_bytes` and `upload_bytes`
  are the description's, the whole of each buffer: a terrain's device memory does not move
  with what it holds.
- **`memory`, `stats` and `region`** read counts the terrain keeps and call no device.
- **`Terrain`'s drop** destroys its buffers and its pipeline and waits for nothing. The
  caller drops a terrain, with the renderer that owns it, once no submit that reads its
  buffers is pending, as it drops the renderer.

### What the client calls

The client binary registers the provider (architecture section 12.5). `lactose-app-client`
is the caller, and `tests/consumers.rs`, `client`, is each call below, compiled.

1. **At start**, once it has its renderer:
   `Terrain::new(Arc::clone(renderer.device()), &desc)`, then
   `renderer.add_feature(Box::new(terrain))`. The description's `side` is the world's region
   side, its `stages` the two cooked for the device's backend, and its `lit` the lit
   target's format. The store the client loads assets through is given
   `ErasedLoader::new(HeightTileLoader)`. The terrain takes none of `HeapLayout::caller`'s
   slots, so the client's division of the heap does not change.
2. **A region's arrival**, in the scene's turn (`RegionScene::admit`): the client makes one
   `RegionArrival` and hands it to `renderer.feature_mut::<Terrain>()`'s `admit`, then to
   `Renderer::admit`. If the renderer refuses, the client calls the terrain's `release` for
   the region, so a region is held by both or by neither. The bytes it answers are the sum.
   A missed `admit` costs the region's terrain: no frame draws it, and the terrain has a hole
   there until the region's next arrival, while its collision is the world's as ever.
3. **A region's release** (`RegionScene::release`): `Renderer::release`, then the terrain's
   `release`. A missed `release` is not benign: the terrain keeps the region, its tile slot
   and its entry, and draws the released region's tile, and the region's next arrival is
   refused whole, `InvalidData` for a region already held, through the client's `?`.
4. **A frame's end**: beside `Renderer::submitted(point)`, the terrain's `submitted(point)`
   with the same point; beside `Renderer::torn`, the terrain's `torn`. Either order. A missed
   one costs a frame's copy and staging slots, and draws nothing wrong: the next `geometry`
   ends the frame ("A frame ended by neither call"), its copy owes again what the missed
   frame's was to carry, computed from what the provider holds then, and the staging slots
   both named are held until the point given to a later `submitted` is reached.
5. **A read**, anywhere it holds `&Renderer`: `renderer.feature::<Terrain>()` for `region`,
   `memory` and `stats`.

The renderer forwards none of these calls (`crates/renderer/README.md`, "Features"), so each is
the client's duty. A client that never calls `submitted` or `torn` draws no tile that was not
staged in its `admit`, and frees no staging slot: `TerrainPool::Staging`'s `used` and
`TileStatus::pending` show it.

### What `geometry` adds

`declare` adds nothing: the terrain has no pass after the geometry pass. `geometry` reaches no
device, takes no lock and waits for nothing. It adds, in this order:

- **Where a copy is owed**: an import of the staging buffer, an import of the tiles buffer,
  and one copy pass, `terrain copy`, with the staging buffer its one source and the tiles
  buffer its one destination. Its recorder makes one `copy_buffer` call, so at most one call
  a frame writes the tiles buffer: the render graph refuses a pass whose second call writes
  a destination an earlier call of the pass wrote, and with it the whole frame. In any frame
  whose copy owes the empty table, which is the provider's first and any frame after one
  torn or ended by neither call whose copy was to carry it, the call copies the whole empty
  table from the staging buffer's, alone: that frame carries no tile, and every tile owed
  waits for the next frame. Otherwise the call's regions are disjoint in the destination:
  for each tile the frame carries, its samples to its tile slot and its entry to its place
  in the table; and for each entry a release emptied since a frame last carried it, sixteen
  bytes of the staging buffer's empty table, unless a tile the frame carries has taken it,
  which writes its own. Nothing else is written: not a released tile's samples, and not the
  entry of a tile that has taken an entry and is not carried in the frame. The pass is
  declared in `geometry`, so it is before the geometry pass in graph order, and it is kept
  because it writes an import.
- **Where a tile is on the device once that copy has run**: the import of the tiles buffer,
  if the copy did not make it; `GeometryDraws::buffer` of it; and a recorder that binds the
  pipeline, pushes the block and makes the one draw.
- **Otherwise nothing.** A terrain that holds no tile and owes no copy adds nothing to the
  frame. So the terrain's part of a frame is one of four shapes: nothing, the draw alone,
  the copy and the draw, or the copy alone. The provider's first frame is the copy alone.
- **One frame's delay at start.** A tile admitted before the provider's first frame, as
  every loaded region is at start and after a lost device ("A lost device"), is carried by
  the second frame and drawn from it: the first copies the empty table alone and draws
  nothing. A tile admitted later is carried by the first frame declared once its samples are
  staged, as before.
- **The imports.** The tiles buffer is `Exclusive`, on the graphics queue, with `last`
  `ShaderRead` and no `ready`: from `Undefined` in the first frame that names it, and in the
  first after `torn` or after a frame ended by neither call, which keeps its bytes on the
  one queue it is used on, and from `ShaderRead` otherwise. The staging buffer is the same
  with `CopySource`. Both passes are the graphics role's, so the tiles buffer never reaches a
  second queue.
- **A frame carries what was owed when its `geometry` was called.** `geometry` stores that
  in the declared word, and `submitted` reads it. An `admit` or a `release` between a
  frame's `geometry` and its end is the next frame's.
- **No frame in flight reads a write.** There are two kinds of write, and each has its rule:
  - *The tiles buffer is written by copies alone*, each in a frame, after the transition the
    graph records from `ShaderRead` to `CopyDestination` on the queue every earlier frame's
    draw ran on. So an earlier frame's read of a tile slot or an entry is complete before a
    later frame's copy writes it, and a released slot is reused at once with no wait on the
    host. Within a frame the copy is before the draw.
  - *The staging buffer is written by the host alone*, and never in a range a pending submit
    reads (`lactose-rhi-api`). A staging slot that a frame's copy named is written again
    only when the point given to `submitted` for that frame, or for a later one, has been
    reached, which the provider learns from `Device::timeline_value` and never waits for.
    The empty table is never written again, so any frame may read it.
- **`submitted(point)`** ends the frame whose `geometry` was last called. What its copy
  carried is on the device for every later frame; each staging slot it named is free once
  `point` is reached. Then, as in every `submitted`, the provider reads which points have
  been reached and stages waiting tiles into the slots that came free, in admission order.
  With no `geometry` since the last frame ended it does that alone. The point is the one the
  client hands `Renderer::submitted`: one whose reaching means that every submit made before
  it that read the buffer has completed.
- **`torn`** ends that frame as one that was not submitted, or whose submit returned an
  error. With no `geometry` since the last frame ended it does nothing, as `Renderer::torn`
  does with no frame prepared: a frame given up after `prepare` and before its declaration
  reached no `geometry`, and the frame the last `geometry` declared is ended already, its
  staging slots perhaps refilled. Otherwise everything its copy was to carry is owed again,
  the empty table with it, where the torn frame's copy was to carry it, and the next frame's
  copy is computed as any frame's is, from what the provider holds then, with every range
  the earlier frame's copy named owed again: a held tile's samples and entry again; a
  released tile's samples not at all; its entry as empty unless a tile the frame carries has
  taken it, which writes its own; so the call's regions stay disjoint. Each staging slot it
  named is held until the point of the next `submitted` is reached, because a submit of the
  torn frame may still read it. The graph's rule after a failed submit is to rely on no
  buffer's bytes (`crates/render-graph/README.md`, "Submission"), and the terrain meets it
  as the renderer's scene does (`crates/renderer/README.md`, "Errors and drops"): of its two
  buffers a submit writes the tiles buffer alone, and only in the ranges its copy named,
  each of which the next frame's copy writes again before any draw reads it, save a released
  tile's samples, which no draw reads; the staging buffer is written by the host and read by
  a submit, so a torn frame cannot have changed it. So a tile carried before the torn frame
  stays drawn, and nothing is staged twice.
- **What the torn frame's rule rests on**: the next frame's copy is ordered after whatever
  ran of the torn frame's. The next frame imports the tiles buffer from `Undefined`, to
  which `lactose-rhi-api` gives a source scope of every earlier command and write on its
  queue (`crates/rhi-api/README.md`, a transition from `Undefined`), so its copy follows
  whatever ran of the torn frame's submits, in one submit or several. The buffer is on one
  queue, so no dependency between queues is owed for it. That the copy and the geometry
  pass are one submit while both are the graphics role's is held too
  (`provider::the_copy_and_the_geometry_pass_are_one_submit`), and the rule does not rest
  on it.
- **A frame ended by neither call** is ended by the next `geometry`, which owes again
  everything the earlier frame's copy was to carry, the empty table with it where that copy
  was to carry it: the next frame's copy is computed as any frame's is, from what the
  provider holds then, with every range the earlier frame's copy named owed again: a held
  tile's samples and entry again; a released tile's samples not at all; its entry as empty
  unless a tile the frame carries has taken it, which writes its own; so the call's regions
  stay disjoint. The staging slots both frames named are held until the point given to a
  later `submitted` is reached. A client makes one of the two calls for every frame it
  declares, as it does for its renderer.
- **Criterion 1(a)** counts no draw of the terrain's, as it counts no provider's.

### Concurrency

| Call | Thread | Borrow |
|---|---|---|
| `Terrain::new` | The job that makes the renderer | none: the value is moved into `add_feature` |
| `admit`, `release`, `submitted`, `torn` | The render side's job, one at a time, through `Renderer::feature_mut` | `&mut Terrain`, under `&mut Renderer` |
| `region`, `memory`, `stats` | Any holder of `&Renderer`, through `Renderer::feature` | `&Terrain` |
| `geometry`, `declare` | The declaring job | `&'f Terrain`; `geometry` stores the declared word |
| The copy's recorder and the draw's | The graph's recording jobs, each once, perhaps both at once | `&'f Terrain` |
| `HeightTileLoader::load` | The store's loading jobs, several at once | `&` loader, which holds no state |

- **Nothing is shared under a lock, and the crate takes none.** The renderer owns the boxed
  provider. The client holds no reference to it and no `Arc` of it: every call that changes
  it reaches it through the renderer's own `&mut`, which excludes a declared frame's
  borrows, so no `admit`, `release`, `submitted` or `torn` runs while a recorder of the
  terrain's can.
- **The one thing written through `&self`** is the declared word, an `AtomicU64`:
  `geometry` stores it on the declaring job and `submitted` and `torn` read it through
  `&mut`. It is an atomic because `geometry` takes `&self` and the type is `Sync`, not
  because two threads meet on it: the hand-over of the renderer from the declaring job to
  the render side's next call orders the store before the read, so any ordering serves.
  Architecture section 3 permits atomics on the per-frame path and forbids locks there.
- **The recorders read and never write.** They read what the terrain held when `geometry`
  was called, which nothing can change while they borrow it.
- **A tile is immutable.** The store, the provider until the samples are staged, and any
  test share a `HeightTile` by handle and none writes it. The provider lets its handle go
  on the render side's job, in the `admit` or the `submitted` that staged the samples, or
  in `release`; the store frees the tile where it frees any asset.
- **What is shared with frames in flight is on the device**, and is ordered there: the tiles
  buffer by the graph's transitions on one queue, and each range of the staging buffer by
  the reached point of the frame that read it ("What `geometry` adds").
- `Terrain` is `Send + Sync + 'static`, as `RenderFeature` asks; `src/lib.rs` asserts it,
  with every description and report type as plain data.

### The pipeline

- **One graphics pipeline**, `Terrain::PIPELINES`, made in `Terrain::new` and none after
  (architecture section 12.5: every pipeline at load): the two stages with no constant,
  `ColourTargets::of(PassType::GBuffer, lit)`, `PassType::GBuffer.depth()`, and back faces
  culled.
- **The count against the budget.** A renderer with the lighting and every stage of the
  scene holds 59 pipelines of section 12.5's 96 before a provider's
  (`crates/renderer/README.md`, "The count against the budget"). With the terrain it is 60.
  `src/lib.rs` asserts the sum against the 96; the 59 and the 96 are constants of neither
  crate, and the assertion names them.
- **Its formats are the pass's**, so a renderer whose lit target has another format needs a
  terrain made with that format, and the client hands both the same one.

### A lost device

Nothing of a terrain outlives its device. After a loss the client makes its renderer again
on the new device (D183), and with it: a new `Terrain` on that device, from the same
description with the stages cooked for its backend, registered with the new renderer; and
every loaded region admitted again, in the turn that admits it to the new renderer, from the
tables it kept, with no look at the store (D183). The tiles are assets on the host and are
not lost. The new terrain's counts begin at zero, and its first frame carries the empty
table alone and draws nothing: each region admitted before it is carried by the second
frame and drawn from it ("One frame's delay at start"). The
lost terrain is dropped with the lost renderer.

### The reference

What "the terrain drawn equals a reference from the cooked heights at pixel centres" is
compared with, for `terrain-impl`'s device test and for `scene-frame`.

- **The reference** is built on the host from the cooked tiles and the latched view, and
  from no device output. Its triangles are the draw's: for each `k` below `VERTICES / 3`,
  the three `clipmap::vertex(centre, 3k + n)`, each with the height `HeightTile::at` of its
  point in the tile of `cell_of(quad, side)`, placed by `clipmap::relative` and
  `CameraData::clip`; a triangle with a `None` vertex, or whose region has no tile in the
  scene, is not in it (`tests/consumers.rs`, `reference`), and nor is one wound away from
  the eye as projected, since the pipeline culls back faces. From there it is the renderer's
  lit image's reference (`crates/renderer/README.md`, "The lit image's reference"), with the
  terrain's triangles among the scene's: a rasteriser in 64-bit floats finds the nearest
  triangle that covers each pixel centre and its clip `w`, and the pixel's bytes are

  ```text
  sample = the terrain's sample, with the face's normal   "The stages"
  texel  = GBufferTexel::pack(sample, motion, w)
  read   = texel.surface()
  point  = view.surface_point(extent, pixel, texel.distance)
  bytes  = header.display(read.lit(point, view, header, records))
  ```

- **Where it is compared** is that reference's margin: the pixels whose centre is a quarter
  of a pixel or more from every edge of every triangle as projected, the terrain's among
  them, zero-area triangles left out.
- **The tolerance** is `LIT_TOLERANCE`, two in each channel of 255, the lit image's own.
  The terrain adds nothing to what that tolerance covers: a vertex's position before the
  camera's matrix is the host's bit for bit, since its x and z are integers and its y is the
  cooked `f32` less an exact product; the normal is constant over a face, so no
  interpolation of it is compared; and no texture is sampled. What remains is the device's
  matrix product, its `normalize` and its conversions into the G-buffer's formats, which
  are the scene's own.
- **What keeps it at two** is the reference scene's, as there: a roughness of 0.25 or more,
  and a base colour whose encoded value is a texel centre. A test's `TerrainSurface` is
  chosen so. A terrain outside those is not held to the tolerance.
- **The heights are compared with none.** That the collision's heights equal the drawn
  heights at the finest level is a statement about integers and bits ("The clipmap", "The
  finest level is the collision"), shown on the host with no device and no tolerance.

`terrain-impl`'s device test, `device::the_terrain_drawn_is_the_reference`, is held to what
follows, so that a wrong draw fails it. The quarter-pixel margin drops most pixels of a level
seen at a grazing angle, so each level is given a view of its own.

- **The ground.** Sixteen regions of 128 m, at the cells from `(-2, -2)` to `(1, 1)`, their
  tiles cut from one `HeightSource` the test states:
  `h(x, z) = 0.25 * |((x + z) mod 8) - 4| + z / 16` metres, the modulo's answer from zero to
  seven. Every sample is a multiple of 1/16, exact in an `f32`. No slope along an axis is
  over 0.3125, so every face is in front of each view from above. No two regions' tiles are
  equal: the term `z / 16` moves 8 m from a region to its neighbour on z, so a quad drawn
  from another region's tile is metres off. The surface is held as "What keeps it at two"
  says; the frame is lit by one point light above the frame's ground and an ambient, the
  test's constants, under which no compared channel is clamped.
- **The views.** An extent of 96 by 64 pixels and `CameraData::orbit` with a vertical field
  of view of 6.4 degrees, a near plane of 1 m and a far plane of 1,024 m: for each level `l`
  of 0, 1 and 2, a pitch of -45 degrees, a yaw that faces +x, the pivot at
  `(0.5 + 48 * 2^l, 0, 0.5)` and a boom of `48 * 2^l * sqrt(2)` m, so the eye is at
  `(0.5, 48 * 2^l, 0.5)` and the centre at `(0, 0)`. The image is then ground of level `l`
  alone, from about `43 * 2^l` to `54 * 2^l` m along x, across the line `z = 0` between two
  regions, a cell of the level about eight pixels by six. A frame is read once every
  region's `TileStatus::pending` is zero, the second frame at the earliest ("One frame's
  delay at start").
- **The counts.** In each of the three frames, at least 1,500 compared pixels whose nearest
  triangle is the terrain's, each one of level `l`, and at least 300 of them from each of
  the two regions the frame crosses.
- **A hole.** The frame of level 0 again with region `(0, -1)` released: every pixel at which
  the reference finds no triangle is the clear, at least 1,000 of them compared, and the
  pixels of region `(0, 0)` are what they were.
- **Neighbours.** From the reference alone, in each of the three frames, some compared
  terrain pixel differs in some channel from the compared terrain pixel beside it by more
  than `2 * LIT_TOLERANCE + 1`, along each axis.
- **From below.** A frame with the eye at `(0.5, -48, 0.5)`, its pivot 48 m ahead on x and a
  pitch of +45 degrees, equal byte for byte to the same frame of a renderer with no terrain
  registered: every face is wound away from it, and culled.
- **Motion.** A second frame at each level with the pivot and the eye moved `0.1 * 2^l` m
  along z, which keeps the centre: the motion target read back at every compared terrain
  pixel equals `MotionView::motion` of the host's two clip positions of the pixel's point on
  its triangle, within one unit of a half float, as the renderer's
  `device::gbuffer::the_motion_target_holds_the_host_s_motion` reads it. Then a pair of
  frames at level 0 whose pivot moves 0.1 m along z from 31.95 m, over the boundary between
  render cells 0 and 1, so that the two cameras' cells differ: the host moves the point by
  the cells' difference before the earlier camera takes it, and the motion read back is the
  host's within one unit of a half float or within 2^-18 in NDC. The host's moved point and
  the stage's two clip positions, a cell apart, round independently, so near zero they differ
  by many half-float units; 2^-18, about five times the largest such difference seen, is
  under two ten-thousandths of a pixel (1.83e-4 on x and 1.22e-4 on y at 96 by 64).
- **The mutations it fails**: a vertex a pixel off (the comparison, and the neighbours'
  assertion); a level dropped (that level's counts); the region's entry ignored, every quad
  reading one tile (the regions' pixels); the winding reversed (the frames from above draw
  nothing, and the frame from below draws the terrain); motion's `before` set to the
  current camera (the motion read back is zero where the host's is not); and the earlier
  position taken relative to this frame's camera's cell (the motion across a cell).

### The scene

What `cargo xtask scene` gains, which `terrain-impl` builds in `tools/scene-gen` and states in
that crate's README. It is a scene of its own, `terrain`, and a line of `SCENES`; `pose` adds
no terrain, and `characters-sim` composes the two.

- **The sources.** `terrain.scene` and `terrain/heights.heightfield`, under the generator's
  "Determinism". The scene source's `terrain` key names the heights file.
- **The scene source.** `side` 128 m; no mesh and no placement; sixteen regions, one at each
  cell from `(-2, -2)` to `(1, 1)`, in ascending order of the cells, each with a GUID and a
  seed written as constants and an empty `spawnable`. Every region holds no placement, so
  each cooks to an empty block, an empty baseline, its tile and its collision.
- **The heights.** One rectangle from `(-256, -256)` over `(512, 512)`: 513 by 513 samples,
  1,052,704 bytes. A sample is four octaves of value noise:

  ```text
  height(x, z) = sum over o of amplitude[o] * lerp2(corners of (cx, cz), s(fx), s(fz))
  period    = 128, 64, 32, 16 metres            amplitude = 8, 4, 1, 0.25 metres
  cx, fx    = floor(x / period), (x - cx * period) / period, and so on z
  s(t)      = t * t * (3 - 2 * t)
  corner    = 2 * unit(draw) - 1: the draw of stream `terrain.height` under the scene's
              seed, keyed by the corner's cell as a region's cell is, the octave its number
  ```

  Every operation is in the generator's `Scalar`, in the order written, octave 0 first, and
  the sum is narrowed once to an `f32`. The heights are within 13.25 m of zero and no slope
  along an axis is over 0.52. The constants are the scene's parameters: a change to one is
  `tools/scene-gen/README.md`'s, and moves the heights file's digest and nothing else.
- **Digests.** `digests.txt` gains a line for each of the two files. The scene has no
  values.
- **A terrain under a field scene** is not this crate's to add, and `memory-m3` lays none: it
  reads the terrain in a world of its own, `walkers`, and `budgets` scales a region's figures
  to 256 m by the formats' bytes (the milestone 3 plan, section 4; "Costs"). It fits the
  design all the same: `field-500k`'s regions are 256 m, a multiple of 32 m under
  `SIDE_MAX`, and its scene source would name one heights file that covers whole cells and
  list a region at each ("Costs").

### Costs

What one region's terrain costs, for `memory-m3` and `budgets`. The bytes are the formats'.
The table's compressed bytes, counts and times, and the estimates of the first point below,
are lane `terrain-design`'s: measured on value noise of the stated shape ("The scene"),
whose corners were a hash of their cell and not the draws of stream `terrain.height` under
the scene's seed, in a scratch program that is not checked in, on an Apple M1 at a load of
about 9, the best of three runs. The count's times on the scene and the draw's are lane
`terrain-impl`'s: on the sixteen regions of the scene `terrain`, the count of each region
timed alone took a median of 157.3 ms and a worst of 170.8 ms in release, and 218.5 ms and
241.3 ms at the dev profile at a load of about 2, a figure that moves with the machine's load
by about 40% (306.8 ms and 335.8 ms at load averages of 3.27 4.88 4.68)
(`docs/verification.md`, the density count's row).

| A region of | 128 m | 256 m |
|---|---|---|
| Samples | 16,641 | 66,049 |
| The cooked tile, bytes | 66,580 | 264,212 |
| The cooked tile as one Zstd frame at level 3 | 60,986 | 241,306 |
| The collision's triangles | 32,768 | 131,072 |
| The terrain's collision, cooked bytes | 792,640 | 3,158,080 |
| That as one Zstd frame at level 3 | 204,990 | 841,823 |
| The density count's answer, of 32 | 18 | 18 |
| The density count's time, release | 0.15 s | 0.64 s |
| The density count's time, the dev profile (`opt-level = 1`) | 0.30 s | 1.24 s |
| The tile on the device, bytes of the tiles buffer | 66,564 and a 16-byte entry | 264,196 and a 16-byte entry |

- **The cook's time is the count's.** The export, its validation and its encoding took under
  seven milliseconds each for a region of 256 m, at either profile; the count is the rest.
  Sixteen regions of 128 m would count in about 2.4 s in release and 4.7 s at the dev
  profile, and 144 regions of 256 m, a terrain under `field-500k`, in about 93 s and 178 s,
  one region after another: one region's time multiplied, not a run of them.
- **The device's bytes are fixed by the description**, whatever is held:
  `16 * table^2 + capacity * 4 * (side + 1)^2` in the tiles buffer, and
  `16 * table^2 + staging * (16 + 4 * (side + 1)^2)` in the staging buffer. Sixteen tiles of
  128 m with a table of 4 and 4 staging slots are 1,065,280 and 266,576 bytes. A terrain
  under `field-500k` with every region held, 144 tiles of 256 m with a table of 16 and 4
  staging slots, is 38,048,320 and 1,060,944 bytes.
- **The draw** is 589,824 vertex invocations a frame, each reading three entries and three
  samples, and at most 155,648 triangles rasterised. Its time is the frame's GPU time with
  the terrain against the same frame without it, by `MetalDevice::gpu_time` of the frame's
  points or `Timestamps` in submits of their own around the frame, never inside the geometry
  pass, where under MoltenVK a timestamp reads the encoder's end. Measured on the M1 by
  `device::the_draw_s_time_in_the_frame` with no validation, a lit frame of 1920 by 1080
  from level 0's eye with the sixteen regions resident, the medians of 60 warm frames: 0.81
  ms on native Metal (1.48 against 0.67). The Vulkan figures are upper bounds, since the
  pair of timestamps brackets the latch, MoltenVK's encoding of the frame on the host and any
  idle of the queue besides the draw: medians of 4.76 ms under MoltenVK (5.82 against 1.06)
  and 1.99 ms under KosmicKrisp (2.85 against 0.86), and the least frames with the terrain,
  2.20 ms and 2.19 ms, about 1.1 ms and 1.3 ms over the medians without it, the tighter
  figures to steer by (`docs/verification.md`, the terrain's draw's row, which has
  `measure-m3`'s reading too). `scene-500k` draws no terrain, so its file has none of it.

### Determinism

Criterion 5(a) asks for one hash on three platforms over a terrain each CI host cooks for
itself, so a region's tile and its collision are the same bytes on every host. By these
rules:

- **The heights file** is the generator's, under `tools/scene-gen/README.md`, "Determinism":
  floats in `lactose-math`'s `Scalar`, narrowed once.
- **The cut, the tile's bytes and the export compute no float.** They copy bits, compare,
  convert an integer to the scalar and widen an `f32` to it, each exact. `HeightTile::height`
  is `Scalar` arithmetic in a stated order.
- **What holds it**: `clippy.toml`, beside this file, refuses the float methods a platform's
  library, its target features or the optimiser may answer differently, with the entries of
  `tools/scene-gen/clippy.toml`; golden bytes for the tile, the heights file and the export,
  which run on each CI host; and criterion 5(a)'s hash.
- **The provider is not held to it.** What the device draws is compared with a reference
  under a tolerance, and nothing of the provider reaches a world.
- Every key that reaches a table is a `StableKey`: the terrain adds none. Its collision is
  under `collision_key(region)`, its region's.

## Not in this crate yet

- **A morph or a filter between levels.** Decided against for milestone 3 ("Coarser levels
  subsample"). What would bring one: a pop that `characters-picture`'s frame shows at a level's
  edge. It is a change of the vertex stage and of `clipmap::vertex`'s statement, and of no
  record or cooked byte.
- **A material, a normal map, a hole or a second layer in a tile.** A tile holds heights.
  Each is another `FORMAT_VERSION`; a surface that varies is a key of the scene source's
  `terrain` object and a field of `TerrainSurface` first.
- **A surface for the collision other than `MeshSurface::default()`** ("The collision
  export").
- **Tiles of another size than their region**, or more than one a region: D181's rule
  stands, and this crate rests on it.
- **A terrain drawn where no region is loaded**: a far level shows a hole there. A coarse
  tile of the whole world, loaded with the layout, would fill it; no criterion of
  milestone 3 looks that far.
- **Culling a level or a quad on the CPU.** The draw is one, of a fixed count, and the clip
  volume drops what is outside. What would change it: the draw's time (the figures above).
- **An indexed draw.** The draw is not indexed: six vertices a quad, so that each vertex
  computes its own face's normal, exactly and constant over the face, from its triangle's
  three points. D42 measured a draw that is not indexed losing post-transform vertex reuse
  at about five times the vertex work. What would change it: the draw's time
  (above), which an indexed draw with the normal computed another way would cut.
- **Editing heights at run time.** The tiles buffer is written from cooked tiles alone.

## Proof

Some rules are held at compile time: `src/lib.rs`'s static assertions (the provider
`Send + Sync + 'static` and a `RenderFeature`; each record's size and offsets; the pipeline
count within the 96; the lattice's bounds), and `tests/consumers.rs`, which pins the surface
in the shapes each consumer writes against it. Every other rule is held by the test named
here: the rows of `terrain-impl` by its tests in this crate, `lactose-cook` and
`lactose-scene-gen`, and the device rows by `tests/device.rs` under `cargo xtask gpu`; the
rows of a later lane are owed by that lane, which says so in its hand-back if it names a
test otherwise.

| Rule | Lane, and where | Test |
|---|---|---|
| The cooked tile's bytes, field by field, and `encode` and `decode` each other's reverse | `terrain-impl`, host | `tile::the_cooked_tile_is_these_bytes`, golden bytes of a tile of side 2; `tile::every_tile_decodes_to_itself` |
| What `new`, `decode` and the loader refuse, each rule once, the first the answer; no `-0.0` in a value | `terrain-impl`, host | `tile::each_rule_is_refused_by_name` |
| A region names its tile | `terrain-impl`, host | `tile::a_region_names_its_tile`, against `collision_name`'s form |
| The heights file's bytes and refusals; `region_side`'s | `terrain-impl`, host | `source::the_heights_file_is_these_bytes`, `source::each_rule_is_refused_by_name` |
| The cut copies, covers whole cells, gives `None` outside, and neighbours agree on their edge | `terrain-impl`, host | `source::the_cut_copies_and_neighbours_agree` |
| The export is the stated mesh, passes the mesh rules, and counts at most 18, and 18 where it is near flat | `terrain-impl`, host | `export::the_export_is_the_stated_mesh`, golden bytes through `MeshSource::encode`; `export::a_sheet_counts_eighteen`, over a flat sheet, a region of the generated heights and a sheet steeper than the cube |
| `height` is the export's surface: each triangle's plane in the barycentric form; the sample, exactly, at every lattice point, far edges included; bit-equal along a shared edge of two tiles; `None` outside | `terrain-impl`, host | `export::the_height_is_the_triangles`, over tiles whose neighbouring samples differ in magnitude by a factor of more than 2^29, a tiny or subnormal sample beside a large one among them, which the form that adds a difference fails |
| The clipmap's levels nest, drop what a finer level covers, and stitch with no crack: every edge of a drawn triangle that is not on the mesh's outer edge or a hole's is shared by exactly two | `terrain-impl`, host, over centres that cross each level's snap | `clipmap::the_mesh_has_no_crack` |
| The centre converts through `RenderPosition`, and a camera out of bounds draws nothing | `terrain-impl`, host | `clipmap::the_centre_is_the_render_position_s` |
| The collision's heights equal the drawn heights at the finest level | `terrain-impl`, host | `clipmap::the_finest_level_is_the_collision`: level 0's triangles inside its outer ring against `HeightTile::collision`'s, with no tolerance |
| `Terrain::new`'s refusals, a tiles buffer of 4 GiB or more among them, nothing left made; the buffers' usages and classes | `terrain-impl`, null | `provider::new_refuses_each_row`, null's leak check after; null refuses a use outside a buffer's usages |
| `admit`'s refusals are whole; the pools and counters | `terrain-impl`, null, on a set that reports `coherent_host_memory` and on one with it `false` | `provider::each_refusal_is_whole_and_counted` |
| `geometry`'s four shapes, each one the graph accepts and records; at most one `copy_buffer` call into the tiles buffer a frame; the copy before the draw; the tiles buffer on one queue; the provider's first frame, with tiles admitted before it, records and submits as the copy of the empty table alone, and the second carries the tiles; after a torn frame whose tile was released and whose tile slot is taken by a tile carried next, and after a first frame ended by neither call, the call's regions are disjoint and the graph records and submits it | `terrain-impl`, null, alone through `GeometryDraws::declare` and in a renderer's frame, under `QueueLayout` with compute and present shared and with each on a queue of its own | `provider::geometry_declares_one_of_four_shapes`, every shape through the graph's `record` and a submit; `provider::the_first_frame_copies_the_empty_table_alone` |
| No staging slot is written before its point; each write is flushed; a released slot is reused at once; a torn frame's copy is carried again, every range it named owed again and the next copy computed from what the provider holds then; a `torn` after a `submitted` with no `geometry` between changes nothing the next copy carries | `terrain-impl`, null, with frames held in flight, on a set that reports `coherent_host_memory` and on one with it `false`, where null refuses a copy of a range written and not flushed | `provider::no_frame_in_flight_reads_a_write`. Null does not check a host write against a pending submit's read, so the test wraps the device, as `lactose-render-graph`'s tests' `Logged` does: the wrapper records each `write_buffer` range of the staging buffer, and each submitted `copy_buffer`'s source regions with the point of their frame, and fails any write that overlaps a source region whose point is not reached. The mutations it must fail: a staging slot freed at `submitted` and not at its point; freed at `release` while a frame that named it is pending; freed at `torn`; an unended frame's slots freed at the next `geometry`; an unended frame's released tile's slot freed at the later frame's `torn`; and a `torn` with no `geometry` since the last frame ended taken as the end of that frame |
| A stage is held to its row | `terrain-impl`, null | `provider::a_stage_that_misses_its_row_is_refused` |
| The terrain drawn equals the reference from the cooked heights at pixel centres; the upper face is the front; the motion is the host's | `terrain-impl`, device: the M1 on Metal and under both Vulkan drivers | `device::the_terrain_drawn_is_the_reference`, which is also `crates/renderer/README.md`'s row "A provider's surface is lit as the scene's", as "The reference" states it: three views of 96 by 64, one for each of levels 0, 1 and 2; at least 1,500 compared terrain pixels a view, 300 of them from each of two regions; a hole compared with the clear; the neighbours' assertion along each axis; a frame from below equal to the frame with no terrain; the motion target against `MotionView::motion`, in one render cell and across two. It must fail a vertex a pixel off, a level dropped, the region's entry ignored, the winding reversed, motion's `before` set to the current camera, and the earlier position relative to this frame's camera's cell |
| A tile that arrives is drawn from the frame that carries it, and a released one from none; a tile admitted before the provider's first frame is drawn from the second | `terrain-impl`, device | `device::a_tile_is_drawn_from_the_frame_that_carries_it` |
| A frame held in flight draws the tile its staging slot held when it was declared: the next tile's write into that slot waits for the frame's point | `terrain-impl`, device, and on Metal again under API validation alone, whose shader validation would serialise what it shows | `device::a_pending_frame_copies_its_staging_slot_as_staged`: one staging slot, frame N's submit held behind its target's `ready` point, a tile admitted and frame N + 1 declared, then the point signalled and N read back against its own tile's reference. It must fail the slot freed at `submitted` |
| The generated heights cook: each region's tile and collision, the tile in its asset set, the terrain after the scenery | `terrain-impl`, in `lactose-cook` and `lactose-scene-gen` | `terrain::the_generated_heights_cook`; the digests of the two files |
| The cook's refusals: a covered cell with no region, a side or a rectangle off the rule, a name off the ending | `terrain-impl`, in `lactose-cook` | `terrain::each_refusal_names_its_rule` |
| The density count's time on the generated regions, release and the dev profile (`docs/verification.md`) | `terrain-impl`, its hand-back | `tools/scene-gen`'s `terrain::the_density_count_times_each_region`, printed, never asserted |
| A region's terrain is in its collision (`crates/physics-api/README.md`, "Not in this crate yet") | `terrain-impl`, in `lactose-cook` | `terrain::the_generated_heights_cook`, and that README's bullet struck |
| 256 characters walk the terrain's collision, each root within the collision's tolerance of `HeightTile::height` | `characters-sim`, `lactose-app`'s `integration` binary under SOUR | Criterion 5(a)'s session |
| The client registers the terrain and forwards arrivals, releases and frame ends | `client-stream`, `lactose-app-client` | On null: an arrival, `packs::the_regions_about_the_player_are_drawn_with_their_tiles`; a release, `packs::a_released_region_s_tile_leaves_the_terrain`; a frame's point, `packs::a_staging_slot_and_a_region_wait_for_the_frame_that_reads_them`; a frame's tear, `packs::a_torn_frame_s_tiles_are_carried_again`. Criterion 5(b) is `characters-picture`'s |
| The comparison over the characters and the terrain | `scene-frame` | Criterion 5(b)'s file |
| The terrain's pools, its device and upload bytes, a region's cooked bytes | `memory-m3` | Result file `memory-m3` |
| The draw's time in the frame, on the M1 on Metal and under both Vulkan drivers | `terrain-impl`'s hand-back; `measure-m3` | `device::the_draw_s_time_in_the_frame`, printed, never asserted: the frame's GPU time with the terrain against the same frame without it, by `MetalDevice::gpu_time` of the frame's points or `Timestamps` around the frame, warm, with the machine, the load and the display stated. `cargo xtask gpu` runs it short under the validators; `LACTOSE_GPU_TERRAIN_TIME` set runs it whole, by hand, with no validation. Recorded, meets no criterion |
| A new device rebuilds the terrain | `client-stream`, on `recovery`'s path | `lactose-app-client`'s `recovery::the_frames_after_a_recovery_over_packs_are_a_control_runs` on null, and `recovery::metal::the_frames_after_a_recovery_over_packs_are_a_control_run_s_on_metal` |
