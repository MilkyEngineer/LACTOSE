# lactose-scene-gen

Test content generated from a seed (D178): the authored sources of milestone 3's proof scenes,
byte for byte the same on every host, the scenes as values, and the builder a test places them
with. The binary `scene-gen`, which `cargo xtask scene <name> <dir>` runs, writes a scene's
sources under a directory. This file is the contract `cull`, `cook-region` and `stream-impl`
are written against.

| | |
|---|---|
| Tier | leaf, and in `[test_support]` of `crate-tiers.toml` |
| Determinism boundary | outside; it runs no world and registers nothing in one |
| Unsafe | none, `#![forbid(unsafe_code)]` in the library and the binary |

**Status: `characters`, `field-500k`, its reduced form `field-5k`, `reduced`, the streaming
scene, `terrain`, `walkers` and `wall`.** The mesh sources, the placements, the stations, the
scene source with its regions, the builder's meshes and static block, `reduced`'s 64 emissive
quads, `terrain`'s heights, `wall`'s floor and wall, `characters`' walker, a skinned mesh with
its skeleton and its clips, and `walkers`, which composes the walker and the terrain. A
station's count calls `ViewData::cull`, `cull`'s.

## Surface

| Item | What it is |
|---|---|
| `SCENES` | The scenes by name, in byte order: `characters`, `field-500k`, `field-5k`, `reduced`, `streaming`, `terrain`, `walkers`, `wall` |
| `sources(scene)` | A scene's files, each a `Source`, in byte order of the paths: what the command writes. `NotFound` for a name not in `SCENES` |
| `pack(scene)` | The assets of a scene that no source holds, as one pack's bytes: what `--pack` writes ("The command line"). `NotFound` for a scene with none |
| `digests(scene)` | Each source's digest, files and values, in byte order of the names ("Digests") |
| `Source` | One file: its path below the sources directory, `/`-separated, and its bytes |
| `Field` | A field's parameters, each a public field ("The field"), with `field_500k()`, `field_5k()`, `streaming()`, `named(name)`, `validate()`, `sources()`, `placements()`, `view(station)`, `digests()`, `cook()` and `cook_scene()` ("The builder") |
| `Level` | One level of detail of every mesh: its triangles and its switch |
| `Station` | A name and `ViewData::orbit`'s pose: the pivot, the yaw, the pitch and the boom |
| `Placement` | One instance: its mesh's index, its simulation `Transform`, its scale, and whether it moves |
| `MESHES` | 64, the meshes of a field |
| `CookedField` | The field's mesh sources cooked by the cook's own code: `assets()`, `handles()`, `block(placements)` and `count(placements, view)` ("The builder") |
| `StationCount` | What a view draws of the placements by the cull's rule: the survivors and their triangles |
| `Character`, `Character::{walker, joints, marked, clips, sources, cook, sim_assets}` | The walker of `characters` ("The characters"): its joints, its marked joints in the sim skeleton's bone order and its clips as values, its sources, its sources cooked by `cook_in_memory`, and its sim clips and state machine built from the values and encoded by the cook ("The sim assets") |
| `Walkers`, `Walkers::{CELL, SIDE, region, sources, cook, sim_assets}` | The scene `walkers` for a test ("The walkers"): the walkers' region's cell and ID and a region's side in metres, its sources, those cooked by `cook_in_memory`, and the walker's sim assets, `Character::sim_assets()` |
| `CharacterJoint`, `MarkedJoint`, `CharacterClip`, `ClipChannel` | A joint's name, parent and rest; a marked joint's index and role; a clip's name, looping mark, length in ticks, keys and rotation channels, as `Scalar`s |

## The command line

`scene-gen SCENE DIR` writes each source of `SCENE` to `DIR/<path>`, creating each directory,
and prints each path on stdout in byte order. An unknown scene or a file it cannot write is one
line on stderr, `scene-gen: ` then the error, and exit status 1; other arguments print the
usage and exit 2. It deletes nothing, so a file a scene no longer writes stays where it was.
`cargo xtask scene <name> <dir>` runs it through `cargo run --package lactose-scene-gen`, from
the workspace's root, with `<dir>` taken against the caller's working directory
(`tools/xtask/README.md`). The binary is a tool that ships in no build and installs no panic
hook, as `lactose-xtask` installs none.

`scene-gen --pack SCENE PACK` writes the assets of `SCENE` that no source holds as one pack at
`PACK`, through `lactose_asset::PackBuilder`: for `characters` and `walkers` the walker's four sim
assets ("The sim assets"), each stored raw, and nothing the cook writes. It creates `PACK`'s
directory, writes the pack whole beside it as `PACK.<process>.part`, and renames it into place, so
that a reader sees the pack that was there or the whole new one. It prints nothing. A scene
whose sources hold every asset, a name not in `SCENES` and a file it cannot write are each one line on
stderr and exit status 1, and other arguments the usage and 2, as in the first form. `cargo xtask
scene` runs the first form alone: it writes each source and nothing else. A run over the walk
takes both packs from one directory:

```text
cargo xtask scene walkers SRC
ricotta SRC DIR/walkers.pack
scene-gen --pack walkers DIR/walkers-sim.pack
```

Every field scene writes the same files, the 64 mesh sources and its scene source, `field.scene`
("The scene source"). The mesh sources depend on the seed and the levels alone, which no field
scene changes, so they are the same bytes in each; the scene source is each scene's own.
`terrain` writes its scene source and its heights file ("The terrain"), `reduced` and `wall`
their own ("The reduced scene", "The wall"), `characters` the walker's two files ("The
characters"), and `walkers` its scene source beside the heights file and the walker's two ("The
walkers"). A later source joins the list of the scene that holds it.

## The field

Decision 5.1 of the milestone 3 plan: instances on a jittered grid, 64 meshes of authored levels
of detail drawn through four pipelines, and three stations. Its weight is these parameters, and
no lane's constant: the range and the stations' poses are fitted to its count, and they are the
defaults here. The count is 500,000 triangles at each drawing station (D170's second addendum).
By `ViewData::cull`'s rule, as `count` takes it, `near` draws 499,936 triangles of 27,242
survivors at every level, 25 at the finest and 347 at the middle one, and `far` 500,256 of
31,266, the coarsest level alone: each within a tenth of 500,000, which
`station::each_station_counts_by_the_cull` holds.

The first weight was 1,000,000 triangles a station, to which `cull` fitted a range of 1,100 m
and `near` at the origin, where it drew 1,031,472 triangles of 60,540 survivors and `far`
966,080 of 60,380. `field-5k` and `streaming` keep that range and those stations, so that their
sources and digests did not move with the weight: each names them in its own constructor.

| Parameter | `field-500k` | Moves |
|---|---|---|
| `seed` | 1 | every mesh source, text and buffer, the placements and the scene source |
| `instances` | 500,000 (`field-5k`: 5,000; `streaming`: 40,000) | the placements and the scene source |
| `moving` | 50,000 (`field-5k`: 500; `streaming`: 4,000) | the placements and the scene source |
| `spacing` | 4 m | the placements and the scene source |
| `region` | 256 m (`streaming`: 128 m) | the scene source |
| `migrant` | none (`streaming`: placement 9) | the placements and the scene source |
| `levels[i].triangles` | 1,024, 128, 16 | every mesh source, text and buffer |
| `levels[i].switch` | 0.1, 0.025, 0 | every mesh source's text |
| `range` | 791 m (`field-5k` and `streaming`: 1,100 m, the first weight's) | every station |
| `projection` | `fov_y` pi/3, `near` 0.1 m, `far` 4,000 m | every station |
| `extent` | 2560 by 1440 | every station |
| each station's pose | below (`field-5k`: the first weight's; `streaming`: its `near` alone) | that station |

A switch is `MeshLevel::switch`, a projected size: with `fov_y` pi/3 and a mesh's radius of
about one metre, 0.1 and 0.025 switch at about 17 m and 69 m. The stations, each `yaw` 0, which
looks along -z:

| Station | Pivot | Pitch | Boom |
|---|---|---|---|
| `near` | (0, 1.7, -740): in the field, at eye height, about 670 m short of its -z edge, which its range reaches past | 0 | 0 |
| `far` | (0, 0, 1150): its eye 89 m up and 25 m beyond the field's +z edge, looking down it | -0.3 | 300 m |
| `away` | (0, 1.7, -1430): beyond the field's -z edge, looking out of it | 0 | 0 |

The first weight's stations, which `field-5k` keeps and whose `near` is `streaming`'s, are these
but for `near`, at (0, 1.7, 0): in the middle of the field.

`Field::validate` refuses (`InvalidData`, naming the parameter): no instance, or more moving
than instances; a spacing not above zero; no level or more than `Mesh::LEVELS_MAX`; a level's
triangles without a tessellation ("The mesh sources") or above 2^20; a switch outside 0 to
`MeshLevel::SWITCH_MAX` or not below the level before's; a range not above zero or above
`ViewData::RANGE_MAX`; a region not above zero or not finite; a migrant that is not a
placement that moves; a `fov_y` not between zero and pi, a `near` not above zero, or a `far`
not above `near` or not finite; an extent with a side of zero; a station's name empty, of a
character other than a lowercase letter, a digit or `-`, or given twice; a station's pivot or
yaw not finite, its pitch outside -pi/2 to pi/2, or its boom below zero or not finite. Every
method that makes a source calls it first. Whether a station sees the field is not a rule
here: the poses are fitted to the count.

- **Placements**, in the order a block holds them. Instance `i` is at column `i % columns` and
  row `i / columns` of a grid `columns = ceil(sqrt(instances))` wide and
  `ceil(instances / columns)` deep, centred on the origin: `x = (column - (columns - 1) / 2 +
  jx) * spacing`, `z` the same of the row and `jz`, `y = 0`, where each jitter is a draw in
  `[-1/4, 1/4)`. It is turned about +y by a yaw drawn in `[0, 2 pi)`, as
  `Quat::from_rotation_y`, its mesh is drawn from the 64, and its scale is one. With a
  migrant, the migrant's mesh is the last, mesh 63, and every other placement's is drawn from
  the first 63, so no other placement names it. Placement `i`
  moves where `floor((i + 1) * moving / instances) > floor(i * moving / instances)`: exactly
  `moving` of them, spread evenly. A moving placement's motion is a parameter of the test's
  own system that moves it, and is not here.
- **A station's view** is `Field::view`: `ViewData::orbit` of its pose, its pivot through
  `RenderPosition::from_sim`, with the field's projection, extent and range.

## The mesh sources

Mesh `NN`, `00` to `63`, is `field/mesh-NN.gltf` and its one buffer, `field/mesh-NN.bin`, beside
it. The cook names its assets for its path, so the mesh is `field/mesh-NN.mesh` and its one
material `field/mesh-NN.0.material`, and their IDs are those names' (`tools/cook/README.md`,
"Asset names").

- **Shape.** An ellipsoid about the origin, its semi-axes along x, y and z each drawn in
  `[0.6, 1.4)` m, the same at every level. A level of `T` triangles has `r` rings of vertices
  between the two poles and `s` segments around +y, `T = 2 * s * r`: `r` is the largest divisor
  of `T / 2` with `2 * r * r <= T / 2`, and `s = T / (2 * r)`, at least 3. So 1,024 is 16 rings
  of 32, 128 is 4 of 16 and 16 is 2 of 4; a count that is odd, below 6, or gives fewer than
  three segments has none. The vertices are the top pole, each ring from the top with its
  segments from +x towards +z, then the bottom pole; ring `k` is at the polar angle `pi * k /
  (r + 1)`. A normal is `(x / a², y / b², z / c²)` made unit. The triangles are the top fan,
  two for each segment of each band, then the bottom fan, each counter-clockwise from outside.
- **The document.** Node `i` names mesh `i`, the level `i`, with one primitive of `POSITION`,
  `NORMAL`, `indices` and material 0, mode 4, and the mark `{"lactose": {"level": {"index": i,
  "switch": <switch>}}}` in the mesh's `extras` (`tools/cook/README.md`, "The mesh kind"). The
  one scene holds every node. The keys are written in this order: `asset` (`version` "2.0"),
  `scene`, `scenes`, `nodes`, `meshes`, `materials`, `accessors`, `bufferViews`, `buffers`.
- **The buffer.** For each level in order: the positions, the normals, then the indices, each
  in a view of its own that starts on a four-byte boundary. Positions and normals are `FLOAT`
  `VEC3`, the positions' accessor with `min` and `max`; indices are `UNSIGNED_SHORT` up to
  65,535 vertices and `UNSIGNED_INT` past it.
- **The material.** `baseColorFactor` three channels each drawn in `[0.2, 1.0)` and alpha 1,
  `metallicFactor` 0, `roughnessFactor` 0.5. Mesh `NN`'s pipeline is `NN % 4`: `alphaMode`
  `MASK` where bit 1 is set, which the cook gives `ALPHA_TESTED`, else `OPAQUE`, and
  `doubleSided` where bit 2 is, which gives `TWO_SIDED`. So each of the four pipelines a static
  mesh reaches draws sixteen meshes.

## The builder

`Field::cook` cooks the field's sources by `lactose_cook::cook_in_memory`, the code RICOTTA
runs on the directory the command writes (`tools/cook/README.md`, "Sources held in memory"):
the same names, IDs and versions, with no directory, pool or store. Each mesh and material is
loaded through its loader. A test that places a scene relies on nothing else of the cook.
`Field::cook_scene` cooks every source, the scene source among them, and loads nothing: the
meshes, the materials, each region's block and baseline and the layout, for a test that streams
the scene's regions through a store.

- **`assets()`**: each asset's `Published` and `CookedAsset`, in byte order of the names.
- **`handles()`**: each loaded, as an `UntypedHandle`, in the same order: what a region's
  arrival hands `Renderer::admit` beside its block.
- **`block(placements)`**: the static block of the placements it is handed. Its meshes are those
  the static placements name, as `AssetRef`s in ascending ID order with the cook's IDs; its
  instances are the static placements in their order, each `RenderTransform::from_sim` of the
  placement's transform, its mesh the index of its mesh's ID among the block's, and its scale
  narrowed once. Moving placements are left out. The block has passed `StaticBlock::validate`.
  It knows no region: which placements make a region is `cook-region`'s rule, applied by the
  caller. A placement whose mesh is not below `MESHES`, moving or not, is refused
  (`InvalidData`).
- **`count(placements, view)`**: what `view` draws of the placements, static and moving alike,
  each at its transform with no motion. Each is an `InstancePlace` whose two positions are
  `RenderTransform::from_sim`'s, of its scale narrowed once, `LIVE` and with no skin, culled by
  `ViewData::cull` at fraction zero with its mesh's cooked radius and switches; a survivor adds
  the triangles of the level the rule chose, the sum over that level's clusters.

## Digests

`digests.txt`, checked in beside this file, holds a line `<scene> <name> <digest>` for each
source of each scene, the digest as `0x` and sixteen hexadecimal digits, in byte order of the
names within a scene. The test `digests::each_source_hashes_to_its_checked_in_digest` compares
it whole in the CI `check` job on Linux, Windows and macOS, and prints the file as the host
computes it where any line differs. A change that moves a digest regenerates the file from that
print and says which sources moved and why.

- **A digest** is the xxh64, seed zero, of the name's length as a little-endian `u64`, the name,
  the bytes' length as a little-endian `u64` and the bytes.
- **The files** are named by their paths.
- **The scene source** is a file, `field.scene`, named by its path.
- **The placements** are `values/placements`: for each in order, the mesh as a `u32`, the
  translation's three and the rotation's four scalars and the scale, each its canonical bits
  (`Scalar::to_canonical_bits`), and one byte, 1 for a moving placement and 0 for a static one.
- **A station** is `values/stations/<name>`: the pivot's three scalars' canonical bits; the
  yaw, the pitch and the boom; the range; the projection's `fov_y`, `near` and `far`, each an
  `f32`'s bits; and the extent's width and height.

Every integer and every float's bits are little-endian.

## Determinism

Every byte a scene writes or a digest reads is a function of the parameters alone, the same on
every host. A later source module is held to these rules, and a change to one of them is an
amendment of this section by the lane that makes it.

- **Floats.** Every float is computed in `lactose-math`'s `Scalar` and its types, whose
  transcendentals are the pinned `libm`'s, with `Scalar::sin_cos` for a rotation. It is narrowed
  once: by `to_f32` where a buffer holds it or the JSON writes it, by `RenderTransform::from_sim`
  at a block. The generator calls no `f32` or `f64` method that the platform's library answers,
  and no fused multiply-add: `clippy.toml`, beside this file, refuses each, as the float
  methods of `crates/core/clippy.toml` but for those that observe a NaN, and a lower and
  upper bound is a compare and select.
- **Numbers in JSON.** A number is written from an `f64` as Rust's `Display` writes it, the
  shortest digits that read back to the value, without an exponent. A value that is an `f32` is
  widened to `f64` first, and the `f32`'s own shortest decimal is never written: the cook reads
  with serde_json's `float_roundtrip` to the correctly rounded `f64` and narrows once, so it
  holds the generator's bits, where the `f32`'s decimal would be rounded twice. An integer is
  written in decimal. Every number is finite; one that is not is a broken invariant. The
  scene source writes each `Scalar` so, widened exactly to an `f64` by `to_f64`, so the cook,
  narrowing once by `Scalar::from_f64`, holds the bits the placements hold, the sign of a zero
  among them.
- **Keys.** An object's keys are written in the order "The mesh sources" states, and no map type
  is serialised: the writer is the crate's own, so no cargo feature can reorder a map.
- **Draws** are counter-based and keyed: the xxh64, with the seed as its seed, of the element's
  index as a little-endian `u64`, the draw's number as a little-endian `u32` and the stream's
  name. They hold no state, so a parameter moves only the streams it names and no draw depends
  on the draws before it. A value in `[0, 1)` is `Scalar::unit_from_bits` of a draw, and one of
  `n` choices is `draw * n / 2^64`. The streams: `mesh.axes` and `mesh.colour`, by mesh, three
  draws each; `placement.mesh`, `placement.yaw` and `placement.jitter` (two draws, x then z), by
  placement; `placement.guid`, two draws, by placement; `scene.guid`, two draws, at index zero;
  `region.guid`, two draws, and `region.seed`, one, by region, keyed by the cell as `x` in the
  high 32 bits and `y` in the low, each its `i32`'s two's-complement bits; and
  `terrain.height`, one draw an octave, the octave's number the draw's, by a corner of the
  octave's cells, keyed as a region's cell is, under `terrain`'s own seed ("The terrain"). A GUID is the first
  draw's hexadecimal digits then the second's. They are not the simulation's generator:
  section 8.2's is reached through a world, which the generator does not run.
- **Bytes.** A buffer is little-endian by `to_le_bytes`. Text is UTF-8 with no byte-order mark,
  the JSON on one line ending in `\n`. A path is `/`-separated, and the sources are listed in
  byte order of their paths. No clock, host name or path of the machine reaches a byte.
- **The sim assets.** The walker's values are `Scalar`s, by the rules above. The cook's
  `clip_samples` widens them exactly to `f64`, composes with IEEE addition, subtraction,
  multiplication, division and square root, each correctly rounded and none fused, and
  rounds to the build's `Scalar` once; at eight-byte scalars that last step rounds nothing.
  The encoders write each field's bits. `character::the_walkers_sim_assets_pin_as_one_table`
  holds each sim asset by its version on each host of the `check` job.

A host whose digest differs is a finding: this section then names the operation at fault and
gains a line. A digest for each host is never the answer.

## The scene source

Every scene writes `field.scene`, its placements and regions in the format
`tools/cook/README.md` states ("The scene source"), from the values above: the cook reads it
after the mesh sources and cooks each region's block and baseline and the world's layout from
it ("The step from a scene source to its regions").

- **The head.** `scene` is the scene's GUID; `side` the field's `region`; `meshes` the 64 mesh
  sources, `field/mesh-NN.gltf`, in order, so a placement's mesh index is its mesh's.
- **The regions.** One at each cell the cook's region rule puts a placement in, in ascending
  order of the cells, each with its drawn GUID and seed. Every region's spawnable set is the
  same: the mesh of every moving placement but the migrant, in ascending order. The cook leaves
  out of it what the region's asset set holds.
- **The placements**, every placement in its order, a moving one with its drawn GUID, each
  with its mesh, its translation, its rotation and its scale.
- **The migrant.** `streaming` has exactly one migrant: placement 9, the first that moves, of
  mesh 63, in the cell `(-3, -4)` of 128 m. Its destination is the cell after its own along x,
  `(-2, -4)`. No other placement is of mesh 63, so no region's asset set or spawnable set names
  it but the migrant's home's, where it is a resident, and no block draws it: when the
  migrant crosses into its destination, it brings an asset its destination's sets do not name
  (`crates/bundle/README.md`, "A region's asset set"). Every other mover's mesh is in every
  region's asset set or spawnable set. A migrant whose destination holds no placement, and so
  no region, is refused (`InvalidData`). `field-500k` and `field-5k` have no migrant.

## The terrain

`terrain` is no field. Its module, `src/terrain.rs`, writes every byte from constants of its
own, and nothing `Field` holds reaches it, so a field's parameters move none of its bytes. It
is the scene `crates/terrain/README.md` states ("The scene"): the heights the cook cuts into
each region's tile and the terrain's piece of its collision (`tools/cook/README.md`, "The scene
source" and "The collision kind"), and what `walkers` composes with the walker.

- **The sources.** `terrain.scene` and `terrain/heights.heightfield`, under the rules of
  "Determinism". The heights file is written by `lactose-terrain`'s `HeightSource::encode`, so
  the writer and the cook's reader are one format.
- **The scene source.** `scene` is `7465727261696e000000000000000001`, `terrain` in ASCII and
  a number; `side` 128 m; `meshes` empty, with no `collision` and no placement; `terrain`
  names the heights file. Sixteen regions, one at each cell from (-2, -2) to (1, 1), in
  ascending order of the cells, x outer: region `i` of them has the scene's GUID with its last
  byte `i + 2`, the seed `i + 1` and an empty `spawnable`. The GUIDs and seeds are written as
  constants, so no draw is made for them. Every region holds no placement, so each cooks to an
  empty block, a baseline of no row, its tile and its collision, the terrain's alone.
- **The heights.** One rectangle from (-256, -256) over (512, 512): 513 by 513 samples, row
  by row of ascending z and each row of ascending x, 1,052,704 bytes. The sample at the
  lattice point (x, z) is a sum over four octaves, octave 0 first, each operation in
  `Scalar` in the order written, and the sum narrowed once to an `f32`:

  ```text
  height(x, z) = 0 + amplitude[0] * blend[0] + ... + amplitude[3] * blend[3]
  period       = 128, 64, 32, 16 metres         amplitude = 8, 4, 1, 0.25 metres
  cx, fx       = floor(x / period), (x - cx * period) / period, in integers then exactly;
                 and so cz, fz
  s(t)         = t * t * (3 - 2 * t)
  blend        = c00.lerp(c10, s(fx)).lerp(c01.lerp(c11, s(fx)), s(fz)),
                 lerp(a, b, t) = a + (b - a) * t (`Scalar::lerp`)
  cij          = 2 * unit(draw) - 1, the draw of stream `terrain.height`, seed
                 0x7465727261696e00 (`terrain` in ASCII), index the corner (cx + i, cz + j)
                 keyed as a region's cell, number the octave
  ```

  So the heights are within 13.25 m of zero, the amplitudes' sum, and no slope along an axis is
  over 0.52, the octaves' greatest slopes summed (`1.5 * 2 * amplitude / period` each); the
  generated heights reach 11.17 m and 0.257. The period, the amplitude, the seed and the
  rectangle are the scene's parameters, constants of the module: a change to one moves the
  heights file's digest and nothing else.
- **Digests.** `digests.txt` holds a line for each of the two files, after every line of
  `streaming` and before `walkers`'. The scene has no values.

## The reduced scene

`reduced` is no field, and no form of one: `field-5k` is `field-500k`'s. Its module,
`src/reduced.rs`, writes every byte from constants of its own, and nothing `Field` holds reaches
it, so a field's parameters move none of its bytes. It is criterion 1(c)'s reduced scene of 64
instances, which the client draws in its fixed-frame mode and holds to a reference on the host
(`crates/app-client/README.md`, "The fixed-frame mode"), laid out as the renderer's device test
lays out the same criterion's (`crates/renderer/tests/device/lighting.rs`, `emissive_scene`).

- **The sources.** `reduced.scene`, and for each of the four kinds `reduced/<kind>.gltf` with
  `reduced/<kind>.bin`, under the rules of "Determinism". The GUIDs are written as constants, so
  no draw is made.
- **The kinds**, in the scene source's order: 0 `red`, 1 `cyan`, 2 `yellow` and 3 `blue`. Each is
  a square of two triangles in the plane z = 0, centred on its origin, of half edge 0.35 m for
  `red` and `yellow` and 0.28 m for `cyan` and `blue`, one level with no level mark. The source
  faces -z, so the cooked mesh, which the cook's half turn has turned, faces +z.
- **The materials**, one a mesh: opaque and one-sided, base colour (0, 0, 0, 1), metallic 0,
  roughness 1, no texture, and the emissive factor (1, 0, 0), (0, 1, 1), (1, 1, 0) or (0, 0, 1).
  Each channel is 0 or 1, so a frame with no light, no ambient and an exposure of one shows each
  as bytes of 0 and 255 alone.
- **The scene source.** `scene` is `72656475636564000000000000000001`, `reduced` in ASCII and a
  number; `side` 128 m, `terrain`'s; `meshes` the four, with no `collision` and no `terrain`. One
  region at the cell (0, 0), its GUID the scene's with its last byte 2, its seed 1 and an empty
  `spawnable`. Its ID is `0xb243abf713d43a93`, which is `12845299639868734099` in the decimal
  `--region` takes.
- **The placements**, 64, each static, unturned and of scale one: number `n` in row `n / 8` from
  the top and column `n % 8`, at (1.2 * column, 0.8 * (3.5 - row), 0) in metres, of the kind
  `(column + 2 * row) % 4`, so that no two neighbours along a row, a column or a diagonal share a
  kind. Number 27 is 0.8 m further along x and at z = 1, where it hides part of what is behind it
  from a camera at +z above it. The first column stands at x = 0 and not a half row left of it,
  since the one region's cell begins there.
- **Digests.** `digests.txt` holds a line for each of the nine files, after every line of
  `field-5k` and before `streaming`'s. The scene has no values.

## The wall

`wall` is no field. Its module, `src/wall.rs`, writes every byte from constants of its own, and
nothing `Field` holds reaches it, so a field's parameters move none of its bytes. It is the
scenery whose collision the cook assembles (`tools/cook/README.md`, "The collision kind"), and
the content lane `boom` is written against: every dimension and position below is the
contract.

- **The sources.** `wall.scene`, `wall/floor.gltf` with `wall/floor.bin`, and `wall/wall.gltf`
  with `wall/wall.bin`, under the rules of "Determinism". Each mesh source is one level, with
  no level mark, one opaque, one-sided grey material, positions and normals as `f32` and
  indices as `u16`, and each cooks to a mesh that is drawn. The GUIDs are written as
  constants, so no draw is made.
- **The floor**, mesh 0: a square of 32 m by 32 m in the plane y = 0, centred on its origin,
  two triangles facing +y.
- **The wall**, mesh 1: a closed box 8 m long along x, 4 m tall along y and 0.25 m thick
  along z, centred on its origin in x and z and standing on y = 0: six faces of four vertices
  and two triangles each, wound counter-clockwise seen from outside, 24 vertices and 12
  triangles. Each mesh is symmetric about its origin in x and z, so the cook's half turn,
  which negates both, leaves it where it is written.
- **The scene source.** `scene` is `77616c6c000000000000000000000001`; `side` 32 m;
  `meshes` the floor, then the wall; `collision` lists both, `[0, 1]`. Two regions: the cell
  (0, 0), GUID `77616c6c000000000000000000000002` and seed 1, and the cell (1, 0), GUID
  `77616c6c000000000000000000000003` and seed 2, each with an empty `spawnable`. Three
  placements, each static, unturned and of scale one: the floor at (16, 0, 16), in the
  region (0, 0); the floor at (48, 0, 16), in the region (1, 0); the wall at (16, 0, 16), in
  the region (0, 0).
- **What that places.** In the region (0, 0), the floor covers the cell, x and z from 0 to
  32 m, and the wall stands on it from x = 12 m to 20 m, its long faces at z = 15.875 m and
  16.125 m, so the floor reaches 15.875 m from each long face inside the region. In the
  region (1, 0), the floor covers x from 32 m to 64 m and z from 0 to 32 m. Each region
  cooks to one collision under `collision_name`: in (0, 0) the floor's two triangles and the
  wall's twelve after them, and in (1, 0) the floor's two, each within the cook's density
  rule.
- **Digests.** `digests.txt` holds a line for each of the five files, after every line of the
  field scenes. The scene has no values.

## The walkers

`walkers` is the terrain with the walker's assets in one region's sets: what `game-sim`'s walk
runs over in milestone 3's criterion 5(a) (`game/game-sim/README.md`, "The walk"; D190). Its
module, `src/walkers.rs`, holds the scene's name, its GUID and what the walkers' region names;
everything else is the code and the constants `characters` and `terrain` are written by, so a
change of either is a change of both scenes.

- **The sources.** `characters/walker.gltf` and `characters/walker.bin`, byte for byte
  `characters`'; `terrain/heights.heightfield`, byte for byte `terrain`'s; and `walkers.scene`.
- **The scene source.** `terrain.scene`'s bytes but for three things. `scene` is
  `77616c6b657273000000000000000001`, `walkers` in ASCII and a number, and region `i`'s GUID is
  that with its last byte `i + 2`, so no region ID is `terrain`'s; the seeds are `terrain`'s.
  `meshes` lists the walker's mesh. The region at the cell (0, 0), the walkers' region, has that
  mesh in `spawnable` and names `characters/walker.skeleton` and
  `characters/walker.state-machine` in `assets` (`tools/cook/README.md`, "The scene source").
  Its ID is `0xf25cceaf2d1f2e77`, which is `17464060706807557751` in the decimal `--region`
  takes.
- **What it leaves out.** No placement: the walk spawns the walkers. The clips are not named,
  since they are the machine's dependencies, which a region's set reaches. The machine and the
  clips are no source's ("The sim assets"), so the cook publishes the scene without them and a
  store answers the walkers' region from `Walkers::cook()`'s assets and
  `Walkers::sim_assets()`'s together.
- **What it cooks to.** The walker's assets, equal to `Character::cook()`'s, and for each region
  the tile and the collision of `terrain`'s region at that cell, an empty block and a baseline
  of no row.
- **Digests.** `digests.txt` holds a line for each of the four files, after every line of
  `terrain` and before `wall`'s. The scene has no values. No other scene's digest moved.

## The characters

`characters` is no field. Its module, `src/character.rs`, writes every byte from constants of
its own, with no seed and no draw, and nothing `Field` holds reaches it, so no field parameter
moves a byte of it. It is the content `lactose-presentation`'s pose is proven on, and the
character `skin` and the walk are written against: every joint, rule and count below is the
contract. It holds the skinned mesh, its skeleton and its clips, and no terrain.

- **The sources.** `characters/walker.gltf` and `characters/walker.bin`, under the rules of
  "Determinism": the walker, under `characters/` as the knight is. They cook to
  `characters/walker.mesh`; its material `characters/walker.0.material`;
  `characters/walker.render-skeleton`; `characters/walker.idle.render-clip`,
  `characters/walker.walk.render-clip` and `characters/walker.wave.render-clip`; and
  `characters/walker.skeleton`, the sim skeleton of its seven marked joints, by the skeleton's
  reading as it stands (`tools/cook/README.md`).
- **The nodes.** The 64 joints, nodes 0 to 63, then the mesh node `walker`, node 64, which names
  the mesh and skin 0; the scene's roots are nodes 0 and 64. The skin's `joints` are nodes 0 to
  63 in order, so joint `i` is node `i`, palette entry `i` and the skin vertices' joint index
  `i`. Each joint node writes its `name`, its `children` where it has any, its `translation`
  and its `rotation`.
- **The skeleton.** 64 joints, listed parents first: each subtree after its parent and before
  the next sibling's, so the index order is the cook's preorder. The tree's depth is 11 joints
  (`hips` to a finger's last), and each hand has five children. The walker stands on y = 0,
  facing +z as glTF does, its left along +x, so the cook's half turn faces it -z. Each joint's
  rest is its translation in its parent's space, in metres, and a turn about its own x axis,
  in radians; the top joint's is in the root space. The longest chain of rest links from the
  origin is 2.2721 m.

| Joint | Name | Parent | Translation | Turn about x | Role |
|---|---|---|---|---|---|
| 0 | `hips` | none | (0, 1, 0) | 0 | `hips` |
| 1 | `spine_0` | 0 | (0, 0.125, 0) | 0 | `spine` |
| 2 | `spine_1` | 1 | (0, 0.125, 0) | 0.0625 |  |
| 3 | `chest` | 2 | (0, 0.125, 0) | -0.0625 |  |
| 4 | `neck` | 3 | (0, 0.1875, 0) | 0.125 |  |
| 5 | `head` | 4 | (0, 0.125, 0) | -0.125 | `head` |
| 6 | `jaw` | 5 | (0, -0.03125, 0.0625) | 0 |  |
| 7 | `eye_left` | 5 | (0.03125, 0.0625, 0.0625) | 0 |  |
| 8 | `eye_right` | 5 | (-0.03125, 0.0625, 0.0625) | 0 |  |
| 9 | `clavicle_left` | 3 | (0.0625, 0.125, 0) | 0 |  |
| 10 | `upper_arm_left` | 9 | (0.125, 0, 0) | 0 |  |
| 11 | `forearm_left` | 10 | (0.25, 0, 0) | 0 |  |
| 12 | `hand_left` | 11 | (0.25, 0, 0) | 0 | `hand_left` |
| 13 | `finger_0_0_left` | 12 | (0.0625, 0, 0.03125) | 0 |  |
| 14 | `finger_0_1_left` | 13 | (0.03125, 0, 0) | 0 |  |
| 15 | `finger_0_2_left` | 14 | (0.03125, 0, 0) | 0 |  |
| 16 | `finger_1_0_left` | 12 | (0.0625, 0, 0.015625) | 0 |  |
| 17 | `finger_1_1_left` | 16 | (0.03125, 0, 0) | 0 |  |
| 18 | `finger_1_2_left` | 17 | (0.03125, 0, 0) | 0 |  |
| 19 | `finger_2_0_left` | 12 | (0.0625, 0, 0) | 0 |  |
| 20 | `finger_2_1_left` | 19 | (0.03125, 0, 0) | 0 |  |
| 21 | `finger_2_2_left` | 20 | (0.03125, 0, 0) | 0 |  |
| 22 | `finger_3_0_left` | 12 | (0.0625, 0, -0.015625) | 0 |  |
| 23 | `finger_3_1_left` | 22 | (0.03125, 0, 0) | 0 |  |
| 24 | `finger_3_2_left` | 23 | (0.03125, 0, 0) | 0 |  |
| 25 | `finger_4_0_left` | 12 | (0.0625, 0, -0.03125) | 0 |  |
| 26 | `finger_4_1_left` | 25 | (0.03125, 0, 0) | 0 |  |
| 27 | `finger_4_2_left` | 26 | (0.03125, 0, 0) | 0 |  |
| 28 | `clavicle_right` | 3 | (-0.0625, 0.125, 0) | 0 |  |
| 29 | `upper_arm_right` | 28 | (-0.125, 0, 0) | 0 |  |
| 30 | `forearm_right` | 29 | (-0.25, 0, 0) | 0 |  |
| 31 | `hand_right` | 30 | (-0.25, 0, 0) | 0 | `hand_right` |
| 32 | `finger_0_0_right` | 31 | (-0.0625, 0, 0.03125) | 0 |  |
| 33 | `finger_0_1_right` | 32 | (-0.03125, 0, 0) | 0 |  |
| 34 | `finger_0_2_right` | 33 | (-0.03125, 0, 0) | 0 |  |
| 35 | `finger_1_0_right` | 31 | (-0.0625, 0, 0.015625) | 0 |  |
| 36 | `finger_1_1_right` | 35 | (-0.03125, 0, 0) | 0 |  |
| 37 | `finger_1_2_right` | 36 | (-0.03125, 0, 0) | 0 |  |
| 38 | `finger_2_0_right` | 31 | (-0.0625, 0, 0) | 0 |  |
| 39 | `finger_2_1_right` | 38 | (-0.03125, 0, 0) | 0 |  |
| 40 | `finger_2_2_right` | 39 | (-0.03125, 0, 0) | 0 |  |
| 41 | `finger_3_0_right` | 31 | (-0.0625, 0, -0.015625) | 0 |  |
| 42 | `finger_3_1_right` | 41 | (-0.03125, 0, 0) | 0 |  |
| 43 | `finger_3_2_right` | 42 | (-0.03125, 0, 0) | 0 |  |
| 44 | `finger_4_0_right` | 31 | (-0.0625, 0, -0.03125) | 0 |  |
| 45 | `finger_4_1_right` | 44 | (-0.03125, 0, 0) | 0 |  |
| 46 | `finger_4_2_right` | 45 | (-0.03125, 0, 0) | 0 |  |
| 47 | `thigh_left` | 0 | (0.09375, -0.0625, 0) | 0 |  |
| 48 | `shin_left` | 47 | (0, -0.4375, 0) | 0 |  |
| 49 | `foot_left` | 48 | (0, -0.4375, 0) | 0 | `foot_left` |
| 50 | `toe_left` | 49 | (0, -0.03125, 0.125) | 0 |  |
| 51 | `thigh_right` | 0 | (-0.09375, -0.0625, 0) | 0 |  |
| 52 | `shin_right` | 51 | (0, -0.4375, 0) | 0 |  |
| 53 | `foot_right` | 52 | (0, -0.4375, 0) | 0 | `foot_right` |
| 54 | `toe_right` | 53 | (0, -0.03125, 0.125) | 0 |  |
| 55 | `tail_0` | 0 | (0, 0, -0.125) | 0.25 |  |
| 56 | `tail_1` | 55 | (0, 0, -0.0625) | 0.125 |  |
| 57 | `tail_2` | 56 | (0, 0, -0.0625) | 0.125 |  |
| 58 | `tail_3` | 57 | (0, 0, -0.0625) | 0.125 |  |
| 59 | `tail_4` | 58 | (0, 0, -0.0625) | 0.125 |  |
| 60 | `tail_5` | 59 | (0, 0, -0.0625) | 0.125 |  |
| 61 | `tail_6` | 60 | (0, 0, -0.0625) | 0.125 |  |
| 62 | `tail_7` | 61 | (0, 0, -0.0625) | 0.125 |  |
| 63 | `tail_8` | 62 | (0, 0, -0.0625) | 0.125 |  |

- **The marks.** Seven joints carry the cook's mark under `extras.lactose`,
  `{"bone": {"role": ...}}`, one of each role: `hips` (joint 0), `spine` (1), `head` (5),
  `hand_left` (12), `hand_right` (31), `foot_left` (49) and `foot_right` (53). None has a body,
  and there is no socket. `hips` is above the other six, and each has a name of its own, so the
  sim skeleton's bones are these seven in this order, each evaluated only.
  `Character::marked` gives them so, each with its joint index and its role's name.
- **The mesh.** One level, no level mark, one opaque, one-sided material `skin` (base colour
  0.7529422, 0.50288647, 0.37626213, 1, metallic 0, roughness 0.75), `POSITION` and `NORMAL` as
  `f32`, `JOINTS_0` as unsigned bytes, `WEIGHTS_0` as normalised unsigned bytes and indices as
  `u16`.
  It is a tube about each joint's link: eight rings of eight vertices, evenly from the parent's
  pivot at rest to the joint's (the top joint's from 0.125 m below its pivot to it), each ring a
  circle about the link of radius 0.0625 m, or a quarter of the link's length where that is
  less, the normals pointing out from the ring's centre, the rings joined by two triangles a
  quad. Ring `r`, from 0 at the parent's pivot to 7 at the joint's, weights its vertices to the
  joint by `255 r / 14` rounded down, about half at the joint's pivot, and to the parent by the
  rest of 255; the top joint's tube is weighted to it alone. 4,096 vertices and 7,168 triangles
  in the source; the cooked mesh has 4,864 vertices, since the cook writes a vertex two
  clusters use once in each, and a radius of 2.3678463 m.
- **The colour** is three texel centres of the G-buffer's base-colour target: each channel is the
  linear value that encodes to a whole number of 255ths, 225, 188 and 165, so the device and a
  reference on the host store one and the same texel and the walkers can be held to the lit
  image's reference (`crates/renderer/README.md`, "The lit image's reference"). The source writes
  each by the rule of "What makes the sources one set of bytes", and it reads back to the same
  `f32`.
- **Bind equals rest.** Each inverse bind matrix is the inverse of its joint's rest in the root
  space, computed in `Scalar` from the values the JSON writes and narrowed once. The mesh
  kind's check, `1e-4`, passes with its worst entry at `3.9e-8`, joint 61
  (`character::tests::each_inverse_bind_matrix_inverts_its_rest_with_margin` prints it).
- **The clips.** Rotations alone, every channel `LINEAR` on one shared input accessor of keys
  at 30 a second from time zero; no translation channel, so every link keeps its rest length.
  At 60 Hz a key interval is two ticks, so each clip is a whole number of ticks long, the sim
  clip's `duration_ticks`:

  | Clip | Looping | Keys | Frames cooked | Length |
  |---|---|---|---|---|
  | `idle` | yes | 61 | 60 | 2 s, 120 ticks |
  | `walk` | yes | 31 | 30 | 1 s, 60 ticks |
  | `wave` | no | 46 | 46 | 1.5 s, 90 ticks |

  Each channel turns a joint, after its rest turn, about one axis of its own space by an angle
  that is a sum of terms `a sin(2 pi c u + p)`, in radians, `u` the key's time over the clip's
  length, 0 at the first key and 1 at the last, by `Scalar::sin`, and the turn about the axis
  by `Scalar::sin_cos`. A looping clip's last key is its first key's values written again, so
  its closure is exact, and it carries `{"lactose": {"clip": {"looping": true}}}`. The
  channels, each as joint, axis and terms `(a, c, p)`:
  - `idle`: 1, x, (0.03125, 1, 0); 3, x, (0.03125, 1, 0.5); 5, y, (0.125, 1, 0) and (0.0625,
    2, 0); 10, z, (0.0625, 1, 0); 29, z, (-0.0625, 1, 0); and the tail, 55 to 63, each about y,
    (0.25, 1, -0.25 k) for the `k`th of them from 0.
  - `walk`: 0, y, (0.0625, 1, 0); 2, y, (-0.0625, 1, 0); 10, x, (-0.375, 1, 0); 29, x,
    (0.375, 1, 0); 47, x, (0.5, 1, 0); 48, x, (0.25, 1, 1.5) and (0.125, 2, 0); 51, x,
    (-0.5, 1, 0); 52, x, (-0.25, 1, 1.5) and (0.125, 2, 0); and 55, 57, 59, 61 and 63, each
    about y, (0.125, 2, -0.5 k) for the `k`th of them from 0.
  - `wave`: 2, y, (0.0625, 0.5, 0); 29, z, (-1.25, 0.5, 0); 30, y, (0.5, 3, 0); 31, z,
    (0.25, 3, 0.5).
- **Values.** `Character::walker()` gives each joint's name, parent and rest, the marked
  joints, and each clip's name, looping mark, length in ticks, keys and each channel's
  rotations, as `Scalar`s: the bytes are written from them. `Character::cook()` cooks the
  sources by `cook_in_memory` and decodes nothing. `Character::sim_assets()` builds the
  simulation's clips and state machine from these values and reads no cooked byte ("The sim
  assets").
- **Digests.** `digests.txt` holds a line for each of the two files, before every line of the
  field scenes, since `characters` is first in `SCENES`. No other digest moved. The scene has
  no values.

## The sim assets

The walker's simulation side, which no source holds and no processor reads (`tools/cook/README.md`,
"Clips and state machines built in code"): a sim clip for each clip and the state machine over
them, built from `Character::walker()`'s values by `Character::sim_assets()` and encoded by the
cook's `clip_asset` and `state_machine_asset`. Each is named as a cook names an asset, its ID
`AssetId::from_name` of its name and its version its cooked version; none is in `cook`'s
listing, so `cook`'s claim of a name never sees them, and a test holds them distinct from the
cooked assets' names and IDs. They add no line to `digests.txt`. `sim_assets()` gives them in
byte order of the names:

| Name | Kind | Dependencies |
|---|---|---|
| `characters/walker.idle.clip` | `Clip` | `characters/walker.skeleton` |
| `characters/walker.state-machine` | `StateMachine` | the three clips |
| `characters/walker.walk.clip` | `Clip` | `characters/walker.skeleton` |
| `characters/walker.wave.clip` | `Clip` | `characters/walker.skeleton` |

- **A sim clip.** One for each clip, of its name. Its `skeleton` is
  `AssetId::from_name("characters/walker.skeleton")`, the sim skeleton `Character::cook()`
  publishes, taken from the name rule and not from a cook, and its `bones` is 7. Its `looping`
  is the clip's mark. Its `frames` is the render clip's: the keys, less the closing key of a
  looping clip, frame `k` key `k`. Its `duration_ticks` is the clip's ticks, two a key
  interval. It has no root track, since no channel moves a translation and the walk moves the
  walkers itself, and no event.

  | Clip | Looping | `frames` | `duration_ticks` |
  |---|---|---|---|
  | `idle` | yes | 60 | 120 |
  | `walk` | yes | 30 | 60 |
  | `wave` | no | 46 | 90 |

- **The samples.** A joint's pose at a frame is its rest translation, with the channel's
  rotation at that key where a channel of the clip turns the joint (the joint's whole local
  rotation, rest turn included) and its rest rotation where none does. The cook's
  `clip_samples` composes each frame's poses onto the seven marked joints by the rule the sim
  skeleton's rests are composed by, the root's half turn included. Each bone's chain, parent
  first:

  | Bone | Joint | Parent bone | Joints composed |
  |---|---|---|---|
  | 0 `hips` | 0 | none | 0 |
  | 1 `spine` | 1 | 0 | 1 |
  | 2 `head` | 5 | 1 | 2, 3, 4, 5 |
  | 3 `hand_left` | 12 | 1 | 2, 3, 9, 10, 11, 12 |
  | 4 `hand_right` | 31 | 1 | 2, 3, 28, 29, 30, 31 |
  | 5 `foot_left` | 49 | 0 | 47, 48, 49 |
  | 6 `foot_right` | 53 | 0 | 51, 52, 53 |

  A bone whose chain no channel of a clip turns has in every frame of it the sim skeleton's
  rest, bit for bit: `hips`, `foot_left` and `foot_right` in `idle`; `spine` in `walk`; and
  `hips`, `spine`, `foot_left` and `foot_right` in `wave`. The samples are the values', not the
  `f32` keys the source writes.
- **The machine**, the contract `game-sim`'s walk is written against: `game-sim` names its
  states by `StateKey::from_name` and its parameters by number. Its states, in the clips'
  order, so that `StateIndex` `i` is render clip `i`: 0 `idle`, 1 `walk` and 2 `wave`, each
  keyed by `StateKey::from_name` of its name, of the sim clip of that name, at speed one with
  no speed parameter. `initial` is 0, `idle`. Its transitions, in priority order, each of
  `blend_ticks` 8, `keep_phase` false and `entry_phase` `Phase::ZERO`:

  | | From | To | Condition |
  |---|---|---|---|
  | 0 | `idle` | `walk` | `Flag { bit: 0, set: true }` |
  | 1 | `walk` | `idle` | `Flag { bit: 0, set: false }` |
  | 2 | `idle` | `wave` | `Trigger(0)` |
  | 3 | `wave` | `idle` | `Finished` |

  So flag 0 is "walking" and trigger 0 is "wave", and a wave plays out before a walk. A
  trigger is consumed by the first advance that tries the transitions, whether one takes it or
  not (`crates/anim/README.md`, the trigger rule), and `idle` to `walk` is tried before
  `idle` to `wave`: so set trigger 0 only on an idle character whose flag 0 is clear. A
  trigger set while walking, while waving, or on a tick when flag 0 is set in `idle` is
  consumed and lost. `walkers` names the machine and the skeleton in a region's set ("The
  walkers"). `scene-gen --pack` writes the assets into the pack the client mounts beside the
  scene's ("The command line"), and `lactose-app-client` fills `RenderRigs` from the two
  (`crates/app-client/README.md`, "The rigs").

## Limits of a test-support leaf

- **A crate the generator reaches names it for its integration tests alone.** It depends on
  `lactose-cook`, `lactose-renderer` and `lactose-terrain`, whose `HeightSource` writes
  `terrain`'s heights file, so `lactose-renderer`'s dev-dependency on it is a cycle,
  which cargo permits: the renderer's integration tests link one build of the renderer, which
  the generator's types are of, where a unit test would see a second build.
  `lactose-presentation`'s dev-dependency on it is the same cycle, through `lactose-cook`,
  which names `lactose-presentation` for the render kinds. The generator's own tests name
  `lactose-presentation` as a dev-dependency, to load what the walker cooks to;
  `lactose-anim` is a dependency, whose `Clip` and `StateMachine` the sim assets are built as.
- **No boundary crate's test links it** (`cargo xtask boundary`), so a recorded session over
  generated content is a test of `lactose-app`.
- **It registers nothing in a world**: no system, component or resource.

## Not in this crate yet

- **The migrant's motion**: the scene source places it. The test that moves it across is
  `lactose-app-client`'s
  `scene_turns::the_streaming_migrant_widens_its_destination_which_is_readmitted_in_one_turn`
  (lane `stream-impl`), over the cooked scene on `lactose-rhi-null`: the destination's set
  widens by mesh 63, and the scene releases that region and admits it again in one turn.
  The frames until nothing of the destination is pending are first read by `memory-m3`, on a
  device, which also runs the crossing there.

## Proof for milestone 3

| Claim | Test |
|---|---|
| Each source's bytes hash to the digest checked in, on each CI host | `digests::each_source_hashes_to_its_checked_in_digest` |
| The command writes each source of a scene and nothing else | `digests::the_command_writes_each_source` |
| Each parameter moves the sources its row names and no other | `parameters::each_parameter_moves_the_sources_it_names_and_no_other` |
| Each parameter outside its rule is refused, and no source is made of it | `parameters::each_parameter_outside_its_rule_is_refused` |
| The sources cook, from the directory the command wrote and in memory, to the same names, IDs and versions, the builder's assets among them, with 144 regions' blocks and baselines and the layout | `cook::the_sources_cook_alike_from_the_directory_and_in_memory` |
| Each region's cooked block is, byte for byte, `StaticBlock::encode` of the builder's block of the region's placements by the cook's region rule, with a row for each moving placement whose transform holds the placement's bits; a region at each occupied cell and no other | `region::each_region_of_field_500k_cooks_to_the_builders_block`, `region::each_region_of_the_streaming_scene_cooks_to_the_builders_block` |
| Each region's asset set is its block and its residents' meshes, and its spawnable set every other mover's mesh | `region::each_region_of_field_500k_covers_every_mover` |
| `streaming`'s migrant is its one mover of mesh 63, which only its home's sets name and no block draws, and its destination's sets do not name | `region::the_streaming_scene_has_one_migrant_its_destination_does_not_name` |
| Two cooks of a scene source give the same assets | `region::two_cooks_of_a_scene_source_are_equal` |
| A migrant with no destination is refused | `parameters::a_migrant_with_no_destination_is_refused` |
| Each cooked mesh has the levels, triangles, switches and pipeline asked for | `cook::each_cooked_mesh_has_the_levels_asked_for` |
| A level past 65,535 vertices, of 32-bit indices, cooks | `cook::a_level_past_sixteen_bit_indices_cooks` |
| The sources beside a file named as their directory are refused | `cook::the_sources_beside_a_file_named_as_their_directory_are_refused` |
| A block the builder makes passes `StaticBlock::validate` and holds the static placements in order | `block::a_block_holds_the_static_placements_in_order_and_validates` |
| A placement of a mesh the field lacks, moving or not, is refused | `block::a_placement_of_a_mesh_the_field_lacks_is_refused` |
| `field-500k` builds whole: 450,000 static instances of 64 meshes | `block::the_full_field_builds` |
| A float is written as its widened `f64`'s shortest decimal | `json::tests::a_float_is_written_widened` |
| A draw and a placement depend on their key alone | `draw::tests::a_draw_depends_on_its_key_alone`, `field::tests::a_placement_does_not_depend_on_the_draws_before_it` |
| `wall`'s two regions each cook to one collision under its name, in the region's asset set and golden: the floor's triangles, then in the first region the wall's, within the density rule; both meshes are drawn too | `wall::each_region_of_the_wall_cooks_to_one_collision` |
| The command writes each source of `wall` and nothing else | `wall::the_command_writes_each_source_of_the_wall` |
| `walkers`' files are `characters`' two and `terrain`'s heights byte for byte, and its scene source `terrain.scene`'s but for the GUIDs, the mesh and the walkers' region's `spawnable` and `assets` | `walkers::the_sources_are_the_walkers_and_the_terrains` |
| `walkers` cooks to `Character::cook()`'s assets, name for name and byte for byte, and to `terrain`'s blocks, tiles and collisions at each cell under region IDs `terrain` lacks; the walkers' region alone has a spawnable set, the mesh, the skeleton and the machine; and the cook and the sim assets together hold what the regions name and every dependency of it | `walkers::the_scene_cooks_to_the_walker_and_the_terrain` |
| `--pack walkers` writes the sim assets and nothing else, name for name and byte for byte, and prints nothing; a store that mounts it beside the scene's cooked pack resolves the walkers' region's whole set, which one over the cooked pack alone fails `NotFound` | `walkers::the_command_packs_what_no_source_holds` |
| A scene whose sources hold every asset, and one not in `SCENES`, are refused with exit status 1, and no file is made | `walkers::a_scene_with_nothing_to_pack_is_refused` |
| `Walkers::SIDE` is the side the scene source writes | `walkers::the_side_is_the_scene_sources` |
| The wall is a closed box wound outwards | `wall::tests::the_wall_is_a_closed_box_wound_outwards` |
| `reduced` cooks to one region whose block holds its 64 placements in order, of four one-sided opaque quads that face +z, each of a material black but for its emissive colour | `reduced::the_reduced_scene_cooks_to_one_block_of_64_emissive_quads` |
| The command writes each source of `reduced` and nothing else | `reduced::the_command_writes_each_source_of_the_reduced_scene` |
| The walker has 64 joints listed parents first, a tree of depth 8 or more with a joint of five children or more, the seven marked joints one of each role in the sim skeleton's order with `hips` above the other six, and `idle`, `walk` and `wave` of 120, 60 and 90 ticks, a looping clip's last key its first | `character::the_walkers_tree_is_parents_first` |
| The cooked `skin`'s base colour is the texel centres 225, 188 and 165 bit for bit, its roughness 0.75 and its metallic 0 | `character::the_walkers_colour_is_at_texel_centres` |
| The command writes each source of `characters` and nothing else | `character::the_command_writes_the_characters` |
| The generated characters cook: from the directory the command wrote and by `Character::cook()`, to the same names, IDs and versions; the kinds are the mesh, its material, the render skeleton, three render clips and the sim skeleton, each loaded through its loader; the mesh's 64 bones are the render skeleton's joints with the values' parents; each clip has 64 joints, its frames and its mark, and depends on the render skeleton; the sim skeleton loads through `SkeletonLoader` with seven bones, one of each role and none with a body, in the values' order, and no socket | `character::the_walker_cooks_to_its_kinds` |
| Each inverse bind matrix inverts its joint's rest within the mesh kind's check with margin; the worst entry is printed | `character::tests::each_inverse_bind_matrix_inverts_its_rest_with_margin` |
| The walker's machine, its three sim clips and its sim skeleton pin as one table, each version golden on each host: each state's clip is the skeleton's by ID and by bone count, 7, and of its render clip's frames and looping, decoded through `RenderClipLoader`; each loads through its loader with its header's dependencies; one store over one pack of the walker's assets, cooked and built, resolves the machine to the three clips and the skeleton and nothing else | `character::the_walkers_sim_assets_pin_as_one_table` |
| The chains are the walker's, against the cooked sim skeleton's parents and the marked joints; a bone no channel of a clip turns is at the sim skeleton's rest in each frame of it, bit for bit | `character::a_bone_no_channel_turns_is_at_its_rest_bit_for_bit` |
| Each sample of each sim clip is within 2^-40 of a reference composed in the test with its own quaternion product, turn of a vector and half turn; the worst, `4.4e-16`, is printed. The same reference from the `f32` keys the source writes is `6.8e-8` off, outside the bound | `character::each_sim_sample_matches_a_reference_composed_here` |
| The command writes `terrain`'s scene source and heights file and nothing else, the heights 513 by 513 samples from (-256, -256) | `terrain::the_command_writes_each_source_of_the_terrain` |
| The heights are within 13.25 m of zero, and no slope between neighbouring samples along an axis is over 0.52 | `terrain::the_heights_hold_their_bounds` |
| The generated heights cook, from the directory the command wrote and in memory, to the same names, IDs and versions: each of the sixteen regions has its tile, `HeightSource::tile` of the generated heights, in its asset set, and its collision, the tile's export alone, each by its bytes | `terrain::the_generated_heights_cook` |
| Verification row 306: the density count's time on each generated region, printed, at the dev profile and in release | `terrain::the_density_count_times_each_region`, ignored, with `--run-ignored only --no-capture` |
| The walker's names and IDs, cooked and built, are eleven, distinct, and none `AssetId::NONE` | `character::the_walkers_names_and_ids_are_distinct` |
| The machine is "The sim assets"' contract, field by field | `character::the_walkers_machine_is_its_contract` |
| A pose of the walker equals a reference evaluated from its values, and every skinned vertex stays within the mesh's radius | `crates/presentation/README.md`, "Proof for milestone 3" |
