# lactose-cook

The asset cooker, binary `ricotta` (architecture sections 2 and 14): a directory of
authored sources cooked into one pack of SILO's format. From glTF sources, read by the
cooker's own reader over serde_json, it cooks `lactose-anim`'s sim `Skeleton`, through a
`Processor` of `asset-api`, and from milestone 3 `lactose-renderer`'s `Mesh`, `Material`
and `Texture`, the textures from PNG images, and `lactose-presentation`'s `RenderSkeleton`
and `RenderClip` from a skinned mesh's skin and animations, by one rule from a source to its
kinds ("Several kinds from one source"). From milestone 2 it cooks `rhi-api`'s `CookedShader`,
one for each entry point of a Slang source and each target, compiled by the pinned Slang
release and on macOS by Apple's `metal`, and checked on what they emitted ("The shader
kind"). From milestone 3 it also cooks a scene source to its regions: each region's static
block, its collision where it has one, its height tile where the scene's terrain covers it,
and its baseline, and the world's region layout ("The scene source", "The step from a scene
source to its regions", "The collision kind"). All go
into one pack through `lactose-asset`'s `PackBuilder`.

| | |
|---|---|
| Tier | leaf |
| Determinism boundary | outside |
| Unsafe | none, `#![forbid(unsafe_code)]` in the library and the binary; architecture section 21 lists `tools/cook` for the FFI to Slang and compression libraries, and Slang runs as a subprocess instead: `SAFETY.md` |

**Status: seven kinds and a scene's regions, one pack per run.** The skeleton of milestone 1,
the shader kind of milestone 2's `slang` row, the mesh, material and texture kinds of milestone
3's `cook-mesh` row, the render skeleton and render clip kinds of its `pose` row, and a scene
source's regions, milestone 3's `cook-region` row, with each region's collision, its
`cook-collision` row, and each region's height tile and the terrain's part of its collision,
its `terrain-impl` row. This file is the contract of the command line, the
source schema, the rule from a source to its kinds, the scene source and the rule from it to its
regions, and the shader checks; the cooked pack set, the rule by which a process mounts what the
cooker writes, is `lactose-asset`'s ("The cooked pack set" below).

## Surface

| Item | What it is |
|---|---|
| `ricotta [--slangc SLANGC] [--code DIR] SOURCES PACK` | The binary: "The command line" below |
| `cook(io, sources, pack, shaders)` | The cook as a future over the pool, returning a `Published` per asset written; the binary drives it with `Executor::block_on` (D130) |
| `Published` | One asset written: its name, its `AssetId` and its `AssetVersion` |
| `cook_in_memory(sources)` | Sources held in memory, each a path and its bytes, cooked by the code `cook` runs to each asset `cook` would write, its `Published` and its `CookedAsset`; no shader, and nothing written ("Sources held in memory") |
| `SkeletonProcessor` | The `Processor` of `Skeleton`: a `.gltf` file's bytes in, the skeleton byte form out |
| `clip_asset(clip)` | A sim `Clip` built in code as a cooked asset: the clip byte form, its skeleton its one dependency, loaded back through `ClipLoader` first ("Clips and state machines built in code") |
| `state_machine_asset(machine)` | A `StateMachine` built in code as a cooked asset: the state machine byte form, its states' clips its dependencies, loaded back through `StateMachineLoader` first |
| `clip_samples(parents, bones, poses)` | A sim clip's samples, frame-major, from each frame's poses of a joint tree, composed onto the sim bones by the rule of "Choosing the sim bones" ("Clips and state machines built in code") |
| `Slang` | The pinned `slangc`, checked by the version it reports, and on macOS `metal` found |
| `Shaders` | What a cook of shader sources is given: the `Slang`, and an optional directory that also receives each shader's code as a file |
| `SHADER_KIND` | The shader's `AssetKind`, `AssetKind::from_name("rhi::shader")`; its format version is `COOKED_SHADER_VERSION` |
| `slang.toml` | The pin: the Slang version and each host's archive and SHA-256, which `cargo xtask slang` installs from (`tools/xtask/README.md`, "slang") |

## The command line

`ricotta [--slangc SLANGC] [--code DIR] [--shaders DIR] SOURCES PACK`, the two paths required
and each option at most once, before them; nothing else is accepted (exit 2 and the usage
otherwise). `--slangc` names the pinned `slangc`, which a tree with a shader source needs
(`NotFound` without it), `--code` a directory that also receives each cooked shader's code,
and `--shaders` one that receives each cooked shader whole ("The shader kind"); either
without `--slangc` is refused (`InvalidData`).

- **Sources.** Every regular file under the directory `SOURCES`, at any depth, whose name
  ends in `.gltf` is a source, hidden files included (a `._knight.gltf` a copy left behind
  is one, and fails the cook if it is not a glTF document), and each cooks to the assets
  "Several kinds from one source" names. Other files are read only where a source's URI
  names them, a buffer or an image. A name that is only an ending, `.gltf` or
  `.glb` in any case, is refused (`InvalidData`): its asset's file name would be empty. A
  file whose name ends in `.glb` is refused (`Unsupported`), as is an entry that is
  neither a file nor a directory, a symbolic link among them, and a name that is not UTF-8
  (`InvalidData`). So is a name ending in `.gltf` or `.glb` in any other case, `.GLTF` or
  `.Glb` (`InvalidData`, naming the file renamed): the endings are read in lowercase
  alone, so that a source is a source, and its asset's name the same, on every file
  system. `.slang` and `.scene` are held to the same rules. A file whose name ends in
  `.scene` is a scene source ("The scene source"); a tree holds at most one, and a second is
  refused (`InvalidData`, naming both). A tree with no `.gltf`, `.slang` or `.scene` file is
  refused (`NotFound`).
- **Asset names.** An asset's name is its source's path below `SOURCES`, its components
  joined by `/`, with `.gltf` replaced by its kind's ending: `SOURCES/characters/knight.gltf`
  is `characters/knight.skeleton` and `characters/knight.mesh`, and each ID is
  `AssetId::from_name` of its name. A material's and a texture's names are in "Several
  kinds from one source". Where the sources directory is does not enter a name. Two names
  with one ID, or a name whose ID is `AssetId::NONE`, are refused.
- **Output.** One pack at `PACK`, whose file name must end in `.pack`; its directory is
  created. The pack is written whole by `Io::replace`, so a reader sees the previous pack or
  the new one, and nothing is written unless every source cooks. Every asset is stored as
  `Storage::Zstd { level: 3 }`.
- **Report.** One line per asset on stdout, in byte order of the names: the name, the ID
  and the version, each hexadecimal as `0x` and sixteen digits. A failure is one line on
  stderr, `ricotta: ` then the error (its kind, then its message, which begins with the
  path concerned, for a source its path below `SOURCES`, and then names the node), and
  exit status 1. A panic prints a crash report and aborts
  (architecture section 5.1).

## Sources held in memory

`cook_in_memory(sources)` cooks files held in memory, a map from each file's path below a
sources directory to its bytes, by the code `cook` runs on a directory that holds the same
files: one listing rule, the readers of every kind, the same IDs and the same cycle check.
So each asset it returns has the name, the ID and the version `cook` publishes for it, and
the bytes a pack would hold. `lactose-scene-gen`'s builder cooks its generated sources so,
without a directory, a pool or a store, and its tests hold the two ways to one result.

- **Paths.** Each is `/`-separated names, none empty, `.` or `..`, none holding `\`, and no
  path is the directory of another: what a directory's listing could give (`InvalidData`
  otherwise). The rules of "The command line" for names hold as they are written there.
- **No shader.** A Slang source is refused (`Unsupported`): the shader kind runs `slangc` on
  files. A map with no `.gltf` and no `.scene` file is refused (`NotFound`). A scene source
  cooks as it does from a directory.
- **One body.** `cook` reads each file through the pool when it reaches it, so no whole
  source tree is held in memory; the entry reads the map. The future is polled once on the
  calling thread, and is ready then: nothing it awaits waits on memory.
- **Output.** Each asset as `(Published, CookedAsset)`, in byte order of the names. Nothing
  is written, and no pack is built, so the pack's refusals are not made: `PackBuilder::add`'s,
  among them an asset over `lactose_io::MAX_READ_BYTES`, and `PackBuilder::finish`'s.

## Several kinds from one source

A `.gltf` source cooks to every kind it holds, by one rule. A later kind, `pose`'s render
skeleton and clips, joins it as one more reader under the same four points, and changes none of
them.

- **What a source holds is read from the source alone.** No option, file beside it or
  listing says which kinds a source cooks to. A source none of whose nodes names a `mesh`
  cooks exactly as at milestone 1: to its skeleton, by the skeleton's reading, which
  refuses a source with no bone. It reads no buffer, and no other kind looks at it. A
  source in which a node names a `mesh` cooks to its mesh, its mesh's materials and their
  textures ("The mesh kind", "The material kind", "The texture kind"). It also cooks to
  its skeleton where a node carries the mark under `extras.lactose`, or writes a key there
  twice, which the skeleton's reading refuses ("The source schema"). A source whose mesh nodes
  name a skin also cooks to its render skeleton, and to a render clip for each entry of its
  `animations` ("The render skeleton kind", "The render clip kind"); an animation in a source
  whose mesh no skin moves is refused. The characters' source is one `.gltf` holding the skinned
  mesh, its skin and its `animations`; the render skeleton and the clips are read from it.
- **Each asset's name, and so its ID.** The source's path below `SOURCES`, its `.gltf`
  replaced: `.skeleton`; `.mesh`; `.<i>.material` for the glTF material of index `i`, and
  `.default.material` for glTF's default material, which a primitive with no `material`
  uses. A texture is named for its image, not for a source: the image's path below
  `SOURCES` with `.png` replaced by `.srgb.texture` or `.linear.texture`, by the format its
  use reads it in ("The texture kind"). Two materials, of one source or of two, that use
  one image in one format name one texture, which the cook writes once. Every ID is
  `AssetId::from_name` of the name, and a name claimed twice is refused. A later kind
  takes an ending of its own. The render skeleton's is `.render-skeleton`, and a render clip's
  `.<name>.render-clip`, `<name>` its animation's `name`.
- **Each kind's bytes are a function of what its own reading reads.** A kind's asset has
  the same bytes, version and ID whether or not the source holds another kind. The
  knight's skeleton is the same with its mesh node and without it, and its mesh the same
  with its marks and without them (`tests/mesh.rs`). The skeleton's reading reads the
  nodes, their marks and the skins' joints. The mesh's reads the mesh nodes, their
  meshes, the skin and the buffers. Neither reads what the other writes. The render skeleton's
  reads the skin the mesh nodes name, its joints and the nodes from each joint to the top of the
  tree, and no buffer; a render clip's reads those and the `animations`, their channels,
  samplers, accessors and buffers, and each animation's mark. No kind reads what another writes.
- **Dependencies, and the cycle check.** A mesh depends on its materials, and a material
  on its textures, as sets (`crates/renderer/README.md`, "Cooked kinds"). A skeleton and
  a texture depend on nothing. Each asset is loaded back through its kind's loader, with
  its dependencies, before it is added, so a value the runtime refuses or reads as another
  is never cooked. Before the pack is written, the cook refuses assets whose dependencies
  form a cycle (`InvalidData`): the message names the cycle by its assets' names, found
  from the asset of lowest ID. A dependency the pack does not hold is not followed; the
  store resolves it from the mounted set. No kind today can form a cycle. The check is
  for the kinds that join the rule later.

The collision export of `collision-impl` is no asset of a source (D174, "The collision
kind"). Under this rule it is the triangles of the mesh nodes the mesh kind reads, read the
same way, in the source's own space.

## The mesh kind

A source in which a node names a `mesh` cooks to one `lactose-renderer` `Mesh`, named
`<stem>.mesh`, of `render::mesh` at format version 1 (`crates/renderer/README.md`, "Cooked
kinds"). Every node that names a mesh is drawn, with every primitive of its mesh, in the
engine's frame. Each refusal names the source, then the node, the mesh, the primitive, the
material, the texture, the image, the sampler or the accessor at fault. A node whose `mesh`
is written twice, or is neither `null` nor an index, is refused, naming the node
(`InvalidData`): the source cannot say whether it holds the kind.

- **What is read.** Of each mesh node, its `mesh` and `skin`. Of each mesh, its
  `primitives` and its `extras`. Of each primitive:
  - `mode` (4, triangles, alone);
  - its `attributes` `POSITION` and `NORMAL`, both required;
  - `TEXCOORD_0`, zero without it;
  - `JOINTS_0` and `WEIGHTS_0` on a skinned mesh;
  - `indices`, each vertex in order without them;
  - `material`.

  Accessors are read whole, through their views' `byteStride`. Positions and normals are
  `FLOAT`. Texture coordinates and weights are `FLOAT`, or a normalised `UNSIGNED_BYTE` or
  `UNSIGNED_SHORT`. Joints are an `UNSIGNED_BYTE` or `UNSIGNED_SHORT`, and indices any
  unsigned type. A primitive of another mode, morph targets, a sparse accessor,
  `JOINTS_1` or `WEIGHTS_1`, and any entry of `extensionsRequired` are refused
  (`Unsupported`).
- **Buffers.** A buffer is the file its `uri` names, percent-decoded and resolved against
  the source's directory. The file must stay below `SOURCES` (`InvalidData`), and the
  listing of `SOURCES` must hold it in exactly that case (`NotFound`, on every host). A
  `data:` URI or another scheme is refused (`Unsupported`), as is a buffer with no `uri`,
  a binary glTF's. The file must hold the buffer's `byteLength`; bytes past it are not
  read.
- **Places.** A mesh node with no skin is placed by its transform in the source's root
  space: its own composed with every ancestor's, `matrix` or translation, rotation and
  scale, a scale of any factor allowed. One whose determinant is zero or below, which
  flattens or mirrors the mesh, is refused. A normal is carried by the transform's
  cofactor matrix and made unit length again. A skinned mesh's vertices are its bind pose,
  taken as written: glTF ignores a skinned node's transform. Then the half turn ("The
  engine's frame"). Each component is rounded once to `f32`, a negative zero written as
  `+0`. A normal of no direction is refused.
- **Levels of detail are authored** (decision 5.8): the cook makes none. A source names
  them by a mark on each glTF mesh object, not on the node:

  ```json
  "extras": { "lactose": { "level": { "index": 0, "switch": 0.25 } } }
  ```

  `index` is the level, 0 the finest. `switch` is the level's `MeshLevel::switch`: the
  least projected size the level is drawn at, the bound's radius over the distance times
  `1 / tan(fov_y / 2)`. That is a fraction of half the view's height, never pixels
  (`crates/renderer/README.md`, "The cull"). The meshes the mesh nodes name all carry a
  mark, or none does; none gives one level of switch 0. The marked levels run from 0 with
  none missing, at most `Mesh::LEVELS_MAX`, 8. Every mesh of one level gives the same
  switch, and the switches fall strictly from level 0, each from 0 to
  `MeshLevel::SWITCH_MAX`, 16. A level is every primitive of the nodes whose meshes are
  marked with it. The mark is read as a node's is: an object at every level, no unknown
  key, no key written twice. A mesh with no primitive is refused, naming the mesh, whether
  it is a level or the mesh alone.
- **Parts and clusters.** A primitive's triangles go to a part of its level by pipeline:
  its material's axes, `ALPHA_TESTED` for `MASK` and `TWO_SIDED` for `doubleSided`, and
  `SKINNED` for a skinned mesh. A level's parts ascend by pipeline index. Within a part, the
  triangles come in the order of the nodes in the tree's preorder, then of the primitives,
  then as written. They fill clusters greedily, one primitive at a time: a cluster closes
  at its primitive's last triangle, and where the next triangle would take it past
  `shader::CLUSTER_TRIANGLES`, 64, or `shader::CLUSTER_VERTICES`, 128, vertices. So no
  cluster holds triangles of two primitives. A cluster's vertices are those its triangles
  name, in the order first named, its indices local bytes. A vertex two clusters use is
  written once in each, so no cluster shares a vertex with another. A triangle that names
  one vertex twice covers nothing and is left out; a primitive with none left is refused.
  Nothing is welded across primitives, and no triangle is reordered.
- **Materials.** In the order the clusters first name them. A cluster names its
  primitive's.
- **Skin.** Every mesh node has one skin, or none does; mixed are refused. `bones` is the
  skin's joint count, 1 to `Mesh::BONES_MAX`, and a skin vertex's joints index the skin's
  `joints` in order. The render skeleton binds them ("The render skeleton kind"), its inverse
  bind transforms taken from the joints' rest transforms. This kind reads the source's
  `inverseBindMatrices` only to check them against those transforms, so the tolerance is
  of the source and never enters the radius. A skin with none has the identity for each,
  as glTF has it. Each joint's place at rest in the source's root space, times its inverse
  bind matrix, must be the identity within `1e-4` on each entry of the turn and of the
  bottom row, and within `1e-4` times one plus the joint's farthest coordinate on each
  entry of the translation, computed in `f64` with additions, subtractions and products
  alone. An exporter's `f32` rounding over a chain of 64 joints leaves the product within
  about a sixtieth of that, and over 256, a skin's most, within a thirty-fourth; a mesh bound in
  another pose misses it by a turn or a shift the eye sees, `1e-2` radians or a millimetre
  a metre. The reader's `1e-6` on a quaternion's unit length is up to `2e-6` a joint,
  since the matrix is built from the quaternion as written, which is `1.3e-4` over 64
  joints at the reader's limit, beyond the tolerance; an exporter's `f32`-normalised
  quaternions give at most `1.5e-5` over 64 joints and `6.1e-5` over 256. A mesh bound in
  another pose is refused (`Unsupported`), naming the joint, as are fewer matrices than
  joints (`InvalidData`). glTF lets the matrices outnumber the joints: the first, one a
  joint, are read, and the rest are not. Four influences a vertex. The weights are
  quantised to bytes that sum to 255. Each weight's share of their sum, times 255, is
  rounded down, and the bytes left over go one each to the shares that lost the most, the
  first first where two lost alike. All of it is in `f64`. A zero weight's joint is
  written as 0. A weight below zero, no weight above zero, and a joint at or past the
  skin's count that a source weight above zero names, even one that rounds to a zero
  byte, are refused.
- **Radius.** For a mesh with no skin, the least `f32` whose square, in `f64`, is at least
  every vertex's squared distance from the origin, as `Mesh::validate` holds it. For a
  skinned mesh, at least that and the skin's reach. For each vertex and each joint that
  weights it, the reach is the vertex's distance from the joint's rest pivot plus the
  joint's chain. The chain is the rest distances from the joint to its parent's pivot, and
  so on to the top node, and from the top node's pivot to the origin. That is the farthest
  any turn of the joints about their pivots carries the vertex, links held at their rest
  lengths. A render clip holds every link to its rest length within a millionth of it ("The
  render clip kind"), so a vertex it moves lies at most that part of the radius past it.

## The material kind

Each material a mesh's clusters name cooks to one `Material`, of `render::material` at format
version 1, named as "Several kinds from one source" says. It is glTF's metallic-roughness
material.

- **Factors.** glTF's defaults where a field is absent: base colour 1, metallic 1,
  roughness 1, `alphaCutoff` 0.5, normal scale 1, emissive 0. `surface` is 0. Each is
  rounded once to `f32`.
- **Alpha mode.** `OPAQUE` or `MASK`, which gives the clusters `ALPHA_TESTED`. `BLEND` is
  refused (`Unsupported`): milestone 3 draws no blended surface (decision 5.8).
  `doubleSided` gives `TWO_SIDED`.
- **Textures.** `baseColorTexture` is the base colour texture, and `emissiveTexture` the
  emissive, each read as `Rgba8Srgb`. `normalTexture` is the normal texture, read as
  `Rgba8Unorm`, its `scale` the normal scale. `metallicRoughnessTexture` is the surface
  texture, read as `Rgba8Unorm`: roughness in green and metallic in blue, as glTF has them,
  and occlusion in red. A texture read through a coordinate other than `TEXCOORD_0` is
  refused (`Unsupported`).
- **Occlusion.** `occlusionTexture` is read only as the red of the surface texture, the
  one image every exporter writes for the two. Its `strength` is `occlusion`, and with no
  occlusion texture `occlusion` is 0. An occlusion texture of another image, or read
  through another sampler or coordinate, and one with no metallic-roughness texture, are
  refused (`Unsupported`), naming the packing to export.
- **Samplers.** `magFilter` `NEAREST` or `LINEAR`. `minFilter` one of the four
  `*_MIPMAP_*` filters, its two halves the minifying and the mip filter. `wrapS` and
  `wrapT` `REPEAT` or `CLAMP_TO_EDGE`. With no sampler, or a field absent, linear and
  repeating. Every texture is cooked with its mips, so a `minFilter` of `NEAREST` or
  `LINEAR`, which reads no mip, is refused (`Unsupported`), as is `MIRRORED_REPEAT`, which
  `rhi-api` has no form of.
- **Images.** An image is a PNG file below `SOURCES` that its `uri` names, resolved as a
  buffer's is. A JPEG, by its `mimeType`, by a `.jpg` or `.jpeg` ending, or by its bytes'
  magic, is refused (`Unsupported`), telling the author to export a PNG (D176). So is an
  image in a buffer view. An ending in another case, `.PNG`, is refused with its rename,
  as a source's is.

## The render skeleton kind

A source whose mesh nodes name a skin cooks to one `RenderSkeleton`, of
`presentation::render_skeleton` at format version 1, named `<source path without
.gltf>.render-skeleton`, with no dependency. Its type, its bytes and its refusals at load are
`lactose-presentation`'s ("The render kinds"); this section is the reading. The committed knight
is skinned, so it cooks to `characters/knight.render-skeleton` beside its skeleton, mesh and
material, none of whose bytes, versions or IDs moves.

- **What it reads.** The skin the mesh nodes name (the mesh kind refuses two), its `joints`,
  and each node from a joint up to the top of the tree, under the glTF reader's rules, which
  hold every node it composes to no scale and to a matrix's checks. It reads no buffer, no
  `inverseBindMatrices`, no mark and no animation.
- **The joints.** In the skin's `joints` order: joint `i` is palette entry `i` and skin-vertex
  joint index `i`. A joint's parent is its nearest node above that is a joint, which must be
  listed before it; a joint with none above is a top joint.
- **The rest.** A joint's own transform, parent-local. A top joint's is composed with every
  node above it to the top of the tree, then turned half a turn by `space::to_engine_frame`
  ("The engine's frame"): the kind's one value in root space. A rotation is made unit in
  `f64` and every value narrowed once to `f32`, a negative zero written as `+0`.
- **The inverse bind transform.** The exact inverse, in `f64`, of the joint's place at rest in
  the source's root space, the mesh kind's own (`Places::world`, the numbers its reach reads),
  turned half a turn; then narrowed once. The source's `inverseBindMatrices` are never read for
  it: the mesh kind holds them to the rests within its bind tolerance ("The mesh kind",
  "Skin"), so a matrix moved within that tolerance cooks to the same render skeleton, and
  `Mesh::radius` bounds every palette that turns the joints about their rest pivots.
- **Refused**, each naming the node by index and name: a joint listed twice (`InvalidData`); a
  joint listed before its parent joint (`Unsupported`, "list each joint after its parent");
  and a node that is not a joint lying between a joint and its nearest joint above
  (`Unsupported`, "make it a joint, or apply it to its child"). Nodes above a top joint are
  composed into its rest.
- **Its bytes are its own reading's.** They are unchanged by the mesh's primitives, the
  source's `inverseBindMatrices` within the bind tolerance, its marks and its `animations`.

## The render clip kind

Each entry of the `animations` of a source whose mesh nodes name a skin cooks to one
`RenderClip`, of `presentation::render_clip` at format version 1, named `<source path without
.gltf>.<name>.render-clip` for the animation's `name`. It depends on the source's render
skeleton, the one ID its bytes name, and is loaded back with it. Its type, its bytes and its
refusals at load are `lactose-presentation`'s ("The render kinds"). A clip names a skeleton and
a skeleton nothing, so the cycle check still meets no cycle. An animation in a source whose
mesh has no skin is refused (`Unsupported`): a node's own animation is not cooked, refused
rather than ignored. A source with no mesh node reads no `animations`.

- **What it reads.** What the render skeleton's reading reads, and besides the `animations`,
  their channels and samplers, the samplers' accessors and buffers, and each animation's mark.
  Every other property of an animation is ignored.
- **The name.** Required: 1 to 64 bytes of lowercase ASCII letters, digits, `-` and `_`, and
  no two animations of a source share one (`InvalidData`).
- **The mark.** An animation is looping where its `extras` holds `{"lactose": {"clip":
  {"looping": true}}}`, and a one-shot otherwise. The source schema's rules hold for it as for
  a node's mark: objects only, no unknown key, no key written twice.
- **The keys are the frames: nothing is resampled.** Every sampler of an animation has the
  same key times, strictly increasing and uniformly spaced, each within a thousandth of an
  interval of its place on the grid of the first and the last; otherwise the animation is
  refused (`Unsupported`, "bake the animation at a fixed rate"). Interpolation is `LINEAR`
  (absent means `LINEAR`); `STEP` and `CUBICSPLINE` are refused (`Unsupported`, "bake
  LINEAR"). Outputs are `FLOAT`: a normalised integer rotation is refused. A one-shot of `k`
  keys has `k` frames, and one key is refused. A looping animation's last key must equal its
  first within `1e-4` on each component, a rotation up to its sign, and is dropped: `k - 1`
  frames, the sample after the last frame frame zero, as for anim's looping clip. A looping
  animation of one key is refused.
- **Channels.** A joint with no channel for a path holds its rest in every frame. A channel on
  a node that is not a joint of the skin, a channel with no `target.node`, and the `weights`
  path are refused (`Unsupported`); two channels of one node and path are refused
  (`InvalidData`), as is an animation of no channel. A rotation is held to `UNIT_TOLERANCE`
  (`InvalidData`), made unit in `f64` and narrowed once. A top joint's samples are composed
  with the nodes above it and turned half a turn, exactly as its rest is.
- **Scale and stretch** (D176's reach). A scale key other than one, by the reader's rule, is
  refused (`Unsupported`); scale is not stored. A translation key is bounded, not refused: in
  each frame a moved joint's link, its pivot's distance from its parent joint's pivot or a top
  joint's from the origin, measured in `f64` on the source's numbers, may be at most its link
  at rest times `1 + 1e-6`. An exporter's `f32` rounding of a translation equal to the rest
  moves a link by about a sixteenth of that, and a millionth is no visible stretch. A link shorter
  than at rest stays inside the reach, which assumes links held at their rest lengths ("The
  mesh kind", "Radius"); so a vertex skinned to a cooked clip lies at most a millionth of the
  radius past `Mesh::radius`. A longer link is refused (`Unsupported`), naming the animation,
  the joint and the frame.
- **Determinism.** Every value is read and composed in `f64` with the operations
  "Determinism" allows, and narrowed once, a negative zero written as `+0`.
- **Its bytes are its own reading's.** A clip's bytes are unchanged by the mesh's primitives
  and the source's other animations; the mesh's, the material's and the sim skeleton's are
  unchanged by its `animations`.
- **Refused**, each naming the animation by index and name, and the channel by its index where
  one is at fault, besides the above: a sampler, accessor or node past its list, an
  interpolation or a path glTF does not name (`InvalidData`), and an output whose values are
  not its keys times their components (`InvalidData`).

## The texture kind

Each image a material uses cooks, once for each format its uses read it in, to one
`Texture`, of `render::texture` at format version 1, uncompressed RGBA with every mip
(decision 5.8). It is decoded by the `png` crate, 0.18.1, without its default features
(D176).

- **The PNG forms read.** Every colour type: grey, RGB, palette, grey with alpha, RGBA.
  Every bit depth PNG allows each: 1, 2, 4 and 8 for grey and palette, 8 and 16 for the
  others. A grey or palette image of fewer than eight bits is expanded as PNG defines, a
  grey sample of `n` bits scaled to `255 v / (2^n - 1)`. A `tRNS` chunk gives alpha, and
  an image with neither alpha nor `tRNS` is opaque. Grey is copied to the three colours.
  A sixteen-bit sample `v` becomes `(255 v + 32767) / 65535`, the nearest eight-bit value.
  The texels are rows from the first, as the vertex's `v` runs.
- **Refused.** An interlaced image (`Unsupported`, telling the author to export it
  without), an animated one with `acTL` (`Unsupported`), a JPEG (`Unsupported`),
  anything the decoder refuses (`InvalidData`), and a side above `Texture::SIDE_MAX`,
  4096, refused before the decoder allocates for it. Among what the decoder refuses is
  a chunk's CRC or the zlib stream's Adler-32 that does not match, since checksums are
  checked.
- **Colour space is the use's, never the file's.** As glTF 2.0 requires, the `gAMA`,
  `sRGB`, `iCCP` and `cHRM` chunks are not read, and text chunks are skipped. An image
  used as base colour or emissive is `Rgba8Srgb`: its texels are as written, taken as
  sRGB-encoded. One used as normal or surface is `Rgba8Unorm`: its texels are as written,
  taken as linear. An image with an `sRGB` chunk used as a normal map cooks to the same
  texels as one without.
- **Mips.** `floor(log2(max(width, height))) + 1` of them, mip `n` of `max(1, width >>
  n)` by `max(1, height >> n)`. Each texel of a mip is the mean of the two by two texels at
  twice its coordinates in the mip above. Where a side is one, its one row or column
  counts twice. Where a side is odd and above one, its last row or column enters no texel
  below. In an `Rgba8Unorm` texture, and for alpha in either format, the mean is the
  integer `(a + b + c + d + 2) / 4`. In an `Rgba8Srgb` texture each colour channel is
  averaged in linear light. Each value is decoded by the sRGB curve, the four summed in
  one order in `f64`, and the mean encoded again, rounded to the nearest. The curve's
  power is `libm`'s `pow`.

## The shader kind

Each Slang source cooks to one `CookedShader` for each of its entry points and each target:
SPIR-V and MSL on every host, and a metallib on macOS (decision 5.8 of the milestone 2
plan). The format is `rhi-api`'s ("Pipelines and the cooked shader format"); its bytes are
`CookedShader::encode`'s, under `SHADER_KIND` and `COOKED_SHADER_VERSION`, with no
dependency.

- **The layout of the sources.** A `.slang` file below `SOURCES` is a shader source, except
  below `modules/`, which is the import root (`-I modules`) and whose files are cooked only
  as a source imports them: the engine's heap is `modules/lactose/heap.slang`, imported as
  `lactose.heap`. `<stem>.link.slang` beside `<stem>.slang` is that shader's link module: it
  is compiled to a Slang module and linked into every entry point, which is how a link-time
  constant (`extern static const`) gets its value. A link module with no shader beside it
  is refused (`InvalidData`).
- **Asset names.** `<stem>.<entry>.<target>`, the target `spirv`, `msl` or `metallib`:
  `SOURCES/surface.slang`'s fragment entry `fs_main` is `surface.fs_main.spirv` and so on.
  The entries are the module's, in byte order of their names. A source with none is refused.
- **The toolchain.** `slangc` is the one `--slangc` names, never one on the path, and it
  must report the version `slang.toml` pins (`VersionMismatch` otherwise, which is what the
  SDK's copy gives). Every call passes `-warnings-as-errors all`, so a warning fails the
  cook, and `-line-directive-mode none`, so no path reaches the output. SPIR-V is compiled
  with `-fvk-use-entrypoint-name`. On macOS the MSL is compiled by
  `xcrun -sdk macosx metal -std=metal3.1 -mmacosx-version-min=14.0 -Werror`, MSL 3.1 for
  macOS 14, the oldest client.
- **Line endings.** The Windows `slangc` writes its text with CRLF line endings, where the
  other hosts' write LF: the MSL on its standard output, Slang's reflection and its
  diagnostics. Each CRLF of every text the cook reads back from the toolchain (the MSL, the
  reflection, a diagnostic, the version `-version` reports) is made LF before it is parsed,
  stored or shown, and a lone CR is kept; the SPIR-V and the metallib are binary and kept as
  written. So the MSL and SPIR-V a cook stores, and their versions, are the same bytes on
  every host, which the `shaders (hashes)` CI job compares across Linux, macOS and Windows.
  A failed program is named by its file stem, `slangc` on Windows too.
- **Where the toolchain writes.** It runs as subprocesses on the thread that polls the
  cook, in the sources directory, and reads the sources itself, outside the pool. A link
  module's compiled form and each metallib's MSL are written to a scratch directory of the
  cook's under the system's temporary directory, made anew for each source and removed when
  it is cooked: Slang's reflection of each entry, and the MSL under the stable name
  `<file>.<entry>.metal`, since a metallib records its source's file name.
- **What a shader is cooked from.** The SPIR-V is read back for each entry
  (`src/spirv.rs`): the stage, the heap's arrays and capacities, each specialisation
  constant's `SpecId` and type (`ConstantType`, from its `OpSpecConstant*`'s result type),
  the push-constant bytes, the input attachments, each varying's location, component type
  and count (`Varying`, from each user `Input` or `Output` variable of the entry), the
  fragment outputs, and a compute entry's workgroup (from its `OpExecutionMode LocalSize`).
  The same fields are written for each target of the entry: the MSL and metallib assets
  carry the SPIR-V's values. Slang's reflection of the SPIR-V compile (`-reflection-json`,
  `src/semantics.rs`) is read for each varying's and output's semantic beside its location
  and for a compute entry's `threadGroupSize`, and the MSL (`src/msl.rs`) for its colours,
  its varyings and their types, its function constants and their types, and its buffers;
  the three must agree where each states a value.
- **`--code DIR`.** Each shader's code alone, the SPIR-V module, the MSL text or the
  metallib, is also written to `DIR/<asset name>` once every source has cooked, before the
  pack, each file replaced by rename. It is what `cargo xtask gpu` and the `shaders` CI job
  load through Metal.
- **`--shaders DIR`.** Each cooked shader whole, the bytes of `CookedShader::encode` that
  `CookedShader::decode` reads, is written to `DIR/<asset name>` in the same way: what a
  device test reads with no pack reader, which a backend crate may not depend on
  (`cargo xtask gpu`, `lactose-rhi-vulkan`).

## The scene source

A scene source states one world's regions and its placements, and carries each placement so
that the cook holds the bits its writer held, in its writer's order (D178). It is the one file
below `SOURCES` whose name ends in `.scene`, at any depth, held to the rules of "The command
line" for names. `lactose-scene-gen` writes one for each of its scenes
(`tools/scene-gen/README.md`, "The scene source"), and a person can write one by the rules
below.

It is one JSON object in UTF-8, with whitespace between tokens free. Every object of it has
exactly the keys stated here, each once and in any order: an unknown key, a key written twice,
a key missing (but a placement's `guid`, a region's `assets` and the top level's `collision`
and `terrain`), a `null` for any value (those four among them), an object written as an array
and anything after the object are refused (`InvalidData`). The top-level object:

| Key | Value |
|---|---|
| `scene` | The scene's authored GUID: 32 lowercase hexadecimal digits, the first byte first. It is the first part of each moving placement's cooked ID |
| `side` | The edge of a region's square cell in metres: a number above zero |
| `meshes` | An array of strings, each the path below `SOURCES` of a `.gltf` source that cooks to a mesh, each once. A placement names a mesh by its index here |
| `collision` | Optional. An array of mesh indices, each once and in any order: the meshes whose static placements enter their region's collision ("The collision kind", "What goes in it"). A source without the key, or with an empty array, lists none and cooks no collision |
| `terrain` | Optional. An object with exactly one key, `heights`: a string, the path below `SOURCES` of the scene's heights file, whose name ends in `.heightfield` (`crates/terrain/README.md`, "The heights file"). A source without the key has no terrain |
| `regions` | An array of region objects |
| `placements` | An array of placement objects, in the order the cook keeps |

A region object:

| Key | Value |
|---|---|
| `guid` | The region's authored GUID, as `scene`'s. The region's ID, `RegionId`, is the xxh64, seed zero, of its sixteen bytes |
| `cell` | `[x, y]`, two integers in an `i32`: the region's cell in the atlas, `x` along the world's x and `y` along its z |
| `seed` | An integer in a `u64`: the seed the region is created with in its cooked state |
| `spawnable` | An array of mesh indices, each once: the meshes a spawn or a migrant may name in the region beyond its residents' (`crates/bundle/README.md`, "A region's asset set") |
| `assets` | Optional. An array of asset names, each a string that is not empty and each once: the assets a spawn may name in the region that no mesh index reaches, a skeleton and a state machine among them. Each enters the region's spawnable set as `AssetId::from_name` of the name, beside the meshes `spawnable` lists (`crates/bundle/README.md`, "A region's asset set"). The cook holds no such asset and looks in no pack for one: a name that no mounted pack answers is the store's `NotFound` when the region's set is held. A region without the key, or with an empty array, names none |

A placement object:

| Key | Value |
|---|---|
| `guid` | Present for a moving placement alone: its authored GUID, as `scene`'s. A moving placement is a row of its region's baseline, and a placement without one is a static instance of its region's block |
| `mesh` | An index into `meshes` |
| `translation` | `[x, y, z]`, in metres, in simulation space |
| `rotation` | `[x, y, z, w]`, a quaternion. A moving placement's is held to `lactose_physics_api`'s `Transform::validate`, as its row is: its squared length within `UNIT_TOLERANCE`, a millionth, of one, or the placement is refused naming the rule it breaks. A static placement's squared length, in 64-bit floats, is within a thousandth of one, the static block's slack |
| `scale` | A uniform scale above zero; exactly one for a moving placement |

- **Numbers hold the writer's bits.** Every number is read with serde_json's `float_roundtrip`
  to its correctly rounded `f64`, then narrowed once to the build's `Scalar`
  (`Scalar::from_f64`). So a writer that holds a `Scalar` writes its value widened exactly to
  an `f64`, as the shortest decimal that reads back to that `f64` (Rust's `Display`, which
  writes a negative zero as `-0`), and the cook holds the writer's bits, the sign of a zero
  among them. A value rounded on its way, through an `f32`'s decimal for one, is another
  value, and the cook holds that one. A number that is not finite in the build's scalar, or
  past an `f64`, is refused.
- **Refusals.** Each names the region by its index and cell, the placement by its index, or
  `collision` and the mesh's index (`InvalidData`): a GUID that is not 32 lowercase hexadecimal
  digits; a side not above zero; a mesh path not ending in `.gltf` or listed twice; a mesh
  index past `meshes`, or one a region's `spawnable` or the scene's `collision` lists twice;
  two regions at one cell or of one ID; a moving placement's transform that
  `Transform::validate` refuses, or a static one's rotation off unit length by more than the
  block's thousandth; a scale not above zero, or a moving placement's not one. A mesh path
  that no `.gltf` source of the cook cooks to a mesh is refused (`NotFound`). A region's
  `assets` is refused for a value that is not an array of strings, an empty name, a name given
  twice in one region, and a name whose ID is `AssetId::NONE`, each `InvalidData` naming the
  scene source's path, the region by its index and cell, and the name.
- **`terrain` names one file for the scene** (D184). The heights cross to the cook as bits in
  a file of their own, `lactose-terrain`'s `HeightSource`, so no height is parsed from a
  decimal. The file is read because the key names it, as a `.gltf` source's buffer is: through
  the listing, in its exact case, and no listing finds it as a source of its own. It is read
  and checked once for the scene, before any region cooks, and each refusal names the scene
  source's path, then `the terrain`, then the rule: a path the listing does not hold in
  exactly its case (`NotFound`); a name not ending in `.heightfield`; bytes
  `HeightSource::decode` refuses, with its kind; a `side` that `region_side` refuses (not a
  whole number of metres, over 1024, or not a multiple of 32); heights whose origin or extent
  is not a multiple of the side (`HeightSource::cells`); and a cell the heights cover where no
  region of the scene is, the first in rows of ascending z, each row in ascending x
  (`InvalidData` for each but the first). A region the heights do not cover has no terrain.
  The key is optional, and its absence means what the format meant before it, as
  `collision`'s does: a source without it reads no heights file and cooks to the bytes it
  cooked to, and a cook that predates it refuses a source that carries it, as an unknown key.
- **`collision` says which scenery collides** (D174's addendum). It lists meshes and not
  placements, as `spawnable` does, and it is the scene's and not a region's, since a mesh
  collides wherever it stands. A static placement of a mesh it lists is drawn and enters its
  region's collision; one of a mesh it does not list is drawn and collides with nothing. A
  moving placement never enters, whatever its mesh. Listing a mesh that no static placement
  names changes no byte, and neither does the list's order. The format carries no version, so
  the key is optional and its absence means what the format meant before it: a source written
  without it cooks to the same bytes, and a cook that predates it refuses a source that
  carries it, as an unknown key.
- **`assets` names what no source of the cook makes** (D190). The format carries no version,
  so the key is optional and its absence means what the format meant before it: a source
  without it cooks to the bytes it cooked to before, and a cook from before the key refuses a
  source that has it, as an unknown key.

## The step from a scene source to its regions

The cook reads the scene source after every `.gltf` source has cooked, and cooks it to each
region's parts and baseline and to the world's region layout. Nothing is written unless every
region cooks, and every refusal names the scene source's path, then what it is about: the
region by its ID and cell, the placement by its index, the mesh by its index and path, or the
terrain.

- **The region rule.** A placement is in the region whose cell is `(floor(x / side),
  floor(z / side))`: its translation's x and z and the side, each its `Scalar` widened exactly
  to an `f64`, divided and floored in `f64`, each operation correctly rounded. A placement in a
  cell no region is at, or in one outside an `i32`, is refused (`InvalidData`). A region that
  holds no placement cooks to a block of no instance and a baseline of no row.
- **Order.** The regions are cooked in ascending order of their IDs, and a region's
  placements are kept in the scene source's order, in its block and in its rows.
- **The block**, the first of a region's parts: `regions/` and the region's ID as sixteen
  lowercase hexadecimal digits, `.block`, kind `render::static_block` at `StaticBlock`'s
  version (`crates/renderer/README.md`, "Cooked kinds"). Its meshes are those the region's
  static placements name, in ascending order of their IDs; its instances are its static
  placements in order, each `RenderTransform::from_sim` of the placement's transform, its
  mesh's index among the block's and its scale narrowed once to `f32`. It depends on its
  meshes, and is loaded back through `StaticBlockLoader` before it is added. So it is, byte
  for byte, `StaticBlock::encode` of the block `lactose-scene-gen`'s builder makes of the
  region's placements. A static placement of a mesh with bones, and a block
  `StaticBlock::validate` refuses, are refused (`InvalidData`).
- **The collision**, the second part ("The collision kind" below).
- **The tile**, the third part (D184), `src/region/tile.rs`: `lactose-terrain`'s
  `tile_name(region)`, `regions/` and the region's ID as sixteen lowercase hexadecimal digits,
  `.heights`, kind `terrain::height_tile` at `HeightTile`'s version. It is
  `HeightSource::tile` of the scene's heights at the region's cell and side, its samples the
  heights' bits copied (`crates/terrain/README.md`, "The cut"), written by `HeightTile::encode`
  with no dependency, and loaded back through `HeightTileLoader` before it is added. A region
  of a scene with no terrain, or one the heights do not cover, has none.
- **The rows.** A moving placement is a row: its cooked ID `cooked_net_id(scene, guid, [])`
  (`crates/bundle/README.md`, "Cooked identity"), and two components, `lactose_physics_api`'s
  `Transform` of its translation and rotation and `lactose_present_api`'s `MeshInstance` of
  its mesh, each by its reflected schema. Two moving placements of one cooked ID in the world
  are refused (`InvalidData`).
- **The baseline.** `Baseline::from_rows` of the region's rows, with its asset set: the ID of
  each part the region cooks to, and each mesh a row names; then `with_spawnable` of the
  region's spawnable set, its meshes' IDs and its `assets`' IDs together, which leaves out
  those the asset set holds. It is
  published as `lactose_asset::RegionBaseline::cook` writes it, under
  `RegionBaseline::name` of its content hash. No two regions' baselines are equal: each
  region's asset set holds its block, which is named by the region's ID.
- **A set that omits a resident's asset is refused.** Before a baseline is published, every
  value of every row is read back from its column through its component's reflection, and
  each asset it references is looked up in the region's asset set: a set that omits one is
  refused (`InvalidData`, naming the row and the asset), whatever code made the set. The
  spawnable set does not answer for a resident.
- **The layout**, `RegionLayout::NAME`: an entry for each region, its ID, its cell, its seed
  and its baseline's content hash (row 144), as `RegionLayout::cook` writes it.

**Adding a part.** Each part of a region is a module under `src/region/` and one entry of
`PARTS` there: a function of the region (its ID, its cell and the scene's side, which bound
it, its placements with their indices in the scene source, what the cook made of each mesh
the scene lists, `CookedMesh`, and what else of the scene source a part reads, as the scene's
`collision` list) to the asset
it cooks to and the asset's name, or to none where the region has none of it. The step adds
the asset to the pack and its ID to the region's asset set, and is not changed for a part.
The static block is the first part. Lane `cook-collision` adds a region's collision so
(D174, "The collision kind" below): a module `src/region/collision.rs` whose part names its
asset `collision_name(region)` and returns none for a region with no static collision, and its
entry after the block's, and lane `terrain-impl` the tile so, `src/region/tile.rs`, its entry
after the collision's. That order is also the order in which a region's parts' refusals are
reported: the step cooks the parts in it and stops at the first refusal. A part that needs
the region's bounds, as the tile does, reads the cell and the side, and the step is not
changed for it.
What a part needs of a mesh's source beyond what `CookedMesh` holds, as the collision needs a
source's export, it adds to `CookedMesh` where the `.gltf` sources are cooked.
What a part needs of the scene source beyond the region's placements, as the collision needs
the scene's `collision` list and the tile the scene's heights, decoded once for the scene, it
adds to the region the step hands a part, where the step makes it. How the step adds a part's
asset and the asset's ID is not changed for that.

## The collision kind

**A source's export and a region's asset are built** (D174). `lactose-physics-api` holds
the kind, its loader and its encoding (`crates/physics-api/README.md`, "A region's
collision"). This crate holds a source's export, and the region's part that writes the kind,
`src/region/collision.rs`, the second entry of the step's parts, after the block. Two lanes
wrote it, by the milestone 3 plan's rows of their names:

- **What lane `collision-impl` wrote**: the kind and its encoding, in
  `lactose-physics-api`, and a source's export, `collision_export` in `src/collision.rs`.
  The export is, under `cook-mesh`'s rule from a source to its kinds, one mesh source's
  triangles as a `MeshSource` in the source's own space, which needs no region and no
  placement. It is a function of the source's cooked mesh, `lactose_renderer::Mesh`, as
  the mesh kind wrote and loaded it, so it reads what the mesh kind's reading reads and
  nothing else: every triangle of the mesh's finest level, level 0, in the mesh's order,
  each cluster's vertices in their order with the triangles' indices offset to them, and
  `MeshSurface::default()`. Where a mesh has levels of detail, the export reads level 0's
  triangles alone and none of a coarser level's. Its vertices are the drawn mesh's
  positions, each `f32` widened to a scalar exactly: placed by their nodes in the
  source's root space and turned into the engine's frame, as the mesh kind places and
  turns them, so a placement that moves the drawn mesh moves its collision onto it. A
  skinned mesh's are its bind pose. No vertex is welded: one that two clusters share is
  written once for each. A triangle whose three widened positions are not three distinct
  points (compared with `==`, as the mesh rules compare them), as one over a seam's split
  vertex can be, covers nothing, and is left out, as the mesh kind leaves out a triangle
  that names one vertex twice; its vertices are still written. The export is no asset; it
  is checked by the mesh rules where it is written, by `MeshSource::encode`.
- **What lane `cook-collision` wrote**: the assembly of a region's one mesh (the two
  bullets "One asset a region" and "What goes in it" below), and the density rule's check
  ("Its density" below), whose count is `lactose-physics-api`'s. The assembly is a part of
  the step from a scene source to its regions, which lane `cook-region` owns ("Adding a
  part" above), and it takes its pieces from the collision's own list of parts, one entry a
  part, in the order their pieces are concatenated: the scenery's, from `collision-impl`'s
  export, is the first entry, and the terrain's, which lane `terrain-impl` added, the second:
  one piece, the export of the region's height tile (`HeightTile::collision`), which reads the
  region's cell, the scene's side and the scene's heights and no placement and no mesh. A
  part is a function of the region the step hands it, and gives the
  pieces it adds, each a `MeshSource` in simulation space, or nothing where it has nothing
  for the region. The export reaches the part through `CookedMesh`, made once a mesh where
  the `.gltf` sources are cooked, and the scene's `collision` list through the region.

What both are held to:

- **Kind and bytes.** `physics::collision_mesh` at `CollisionMesh::FORMAT_VERSION`, one.
  The bytes are the ones `MeshSource::encode` appends, the form that README states field
  by field, with no dependency. `encode` validates first, so a mesh the rules refuse fails
  the cook with `MeshSource::validate`'s message and nothing is written; it writes a
  `-0.0` as `0.0`, so the bytes hold none. The bytes hold triangles and no acceleration
  structure: the loader builds that.
- **A part's surface.** glTF carries no friction, restitution or collision groups, so a
  source's export carries `MeshSurface::default()` unless `cook-mesh`'s rule comes to
  name a convention for stating another.
- **One asset a region.** A region's static collision is one asset, named
  `collision_name(region)`: `regions/`, the region's ID as sixteen lowercase hexadecimal
  digits, `.collision`. It is named for the region and not for a source's path, since
  every reader finds it by `collision_asset(region)` in the region's table, and the
  region's asset set lists it. A region with no static collision has no such asset: one no
  part has anything for, which for the scenery is a region that holds no static placement of
  a mesh `collision` lists, and for the terrain a region with no tile. A region with a tile
  has a collision whether or not `collision` lists a mesh. A region that holds such a placement and whose parts give no
  triangle, every one of them left out, is not such a region: its mesh is assembled, and
  `MeshSource::validate` refuses it by the mesh rules' "at least one triangle", so the cook
  fails naming the region and nothing is written.
- **What goes in it.** All of the region's static collision as one mesh in simulation
  space: the exports of its static scenery's sources, each moved to where it is placed, and
  its terrain's export, a `MeshSource` from `lactose-terrain`, already in simulation space. The scenery that enters is
  the region's static placements of the meshes the scene source's `collision` key lists ("The
  scene source"), in the scene source's order: each is in the region of its translation's
  cell, as the block takes it, wherever its triangles reach. A placed vertex is the export's
  vertex times the placement's scale, turned by the placement's rotation made unit
  (`Quat::normalize`) and moved by its translation, in the build's `Scalar`. The renderer
  draws an instance by its rotation made unit (`crates/renderer/README.md`,
  `InstanceTurn::drawn`), so the collision lies where the drawn mesh lies, to the rounding of
  the drawn mesh's `f32`s. A static placement's rotation may be off unit length by the block's
  thousandth, and as written it would put a vertex up to two thousandths of its distance from
  the placement's origin away from where it is drawn. A triangle whose three placed positions
  are not three distinct points, as a small one placed far from the origin can be, is left
  out as the export leaves one out, and its vertices are still written. The parts are
  concatenated in an order that is a function of the sources and the placements alone,
  their indices offset, with no weld and no reorder within a part: the built structure
  is a function of the order written: the list of parts' order, then each part's pieces in
  its order, the scenery's in the scene source's order of its placements. A mesh has one
  surface, so parts whose `MeshSurface`s differ are refused (`InvalidData`).
- **Its size.** The length of the bytes written is the figure the region collision budget
  reads at run time (`PhysicsConfig::region_collision_bytes`), and the pack's index holds
  it. The cook refuses a region whose bytes pass `lactose-physics-api`'s
  `REGION_COLLISION_BYTES` (D194), the figure a binary sets that budget to, so no pack holds
  a mesh a bind refuses: `InvalidData`, naming the scene source's path, the region by its ID
  and cell, and both figures. It compares the encoded bytes, which are what the bind compares
  (`CollisionMesh::cooked_len`) and what the store charges. That figure bounds how much mesh
  a region has, not how finely it is cut.
- **Its density.** How finely a region's collision is cut is bounded by the cook's density rule
  (D174; the milestone 3 plan's decision 5.12): the cook refuses a region's collision of which
  a cube of edge 1.25 m, placed anywhere, meets more than 32 triangles' bounding boxes. The
  rule is checked on the region's assembled mesh, so triangles that different parts stack or
  lay across one another are counted together, and a region over it fails the cook. The cube
  holds the reach of a body of diameter up to 1 m, and the solver keeps a manifold for each
  triangle whose box meets a body's reach, so such a body holds at most 32 against one region
  (`lactose-physics-rapier`'s README, "What grows with a mesh", has the reach); the cook's
  count is never below the solver's. The cook counts by `lactose-physics-api`'s
  `density_count`, given the rule's two figures. It answers whether a cube meets more than the
  limit, exactly, of the mesh as its vertices are placed and with no margin: the cook refuses
  what the sentence above refuses and nothing else. So a sheet of 0.5 m cells, which counts 32,
  cooks placed level, moved anywhere and turned about the vertical, whether its placed vertices
  are exact or round. Placed tilted it may not: turned 45 degrees about x, the sheet's boxes
  grow on y and a cube meets 40 of them, and the cook refuses it. The count stops at the first
  cube over the limit, so a mesh far over it, as a drawn mesh of thousands of triangles listed
  under `collision` is, is refused at that cube and not counted whole (that crate's README has
  the times). The count is taken of a mesh the mesh rules accept, so the cook checks those
  first, and a mesh both refuse fails by the mesh rules. The count reads no figure and refuses
  nothing: the refusal is written in this crate and in no other. The two figures are
  `lactose-physics-api`'s `DENSITY_EDGE` and `DENSITY_LIMIT`, which the solver's test there
  reads too, so a figure that moves moves both (D194). No loader and no bind reads them, so the
  rule is no input to a simulation, and it is not one of the mesh rules of
  `MeshSource::validate`. The order is `MeshSource::validate`, then the count, then
  `MeshSource::encode`, then the bound on its size. A region over the rule fails the cook
  (`InvalidData`) naming the scene source's path, the region by its ID and cell, and the first
  cube the count finds over the limit: its low corner and the boxes it meets. That is not the
  region's greatest count, and the region may hold other such cubes. Nothing is written. Every
  refusal of the part names the scene source and the region so, as the step's refusals do.

## The checks

What the format cannot hold is checked on what Slang emitted, not on the source (decision
5.8; `rhi-api`'s "Pipelines and the cooked shader format"). Each refusal is `InvalidData`
and names the source, the entry and, where one alone is read, the target; nothing is written.

- **Capabilities.** The SPIR-V declares only `rhi-api`'s list: `Shader`,
  `PhysicalStorageBufferAddresses`, `Int64`, `ShaderNonUniform`,
  `SampledImageArrayNonUniformIndexing`, `InputAttachment`, `ImageQuery` and
  `StorageImageReadWithoutFormat`, and no extension but `SPV_KHR_physical_storage_buffer`.
  `ImageQuery`, which a size query of an image declares, is enabled by Vulkan 1.0 as
  `InputAttachment` is, and Metal's `get_width` and `get_height` need no feature.
  The refusal of `DrawParameters` says it comes from `SV_VertexID` or `SV_InstanceID`, and
  that `SV_VulkanVertexID` and `SV_VulkanInstanceID` are the engine's; that of
  `RuntimeDescriptorArray`, that a runtime descriptor array declares it, such as the one
  behind `DescriptorHandle`. `Float16`, `Int16` and `Float64` are refused by name as the
  capabilities a `half`, a 16-bit integer and a `double` declare, and `SampleRateShading` as
  the one `sample` interpolation declares.
- **One entry point** in each module the cook reads back.
- **The heap.** Set `HEAP_SET` holds an array of images at binding 0 and an array of
  samplers at binding 1, each of a constant length, which is its capacity in `HeapUse`
  (`HeapForm::FixedArray`); nothing else is in that set, and an unsized array is refused.
  The images are `HeapArrayKind::SampledImage2d`, as every view the heap holds is: 32-bit
  float texels, 2D, not a depth image (`Texture2D<float>`'s depth of 2 is the same image),
  neither arrayed nor multisampled, read through a sampler, of no declared format. Set 0
  holds the fragment stage's input attachments alone, input `i` at binding `i`. Any other
  resource, a uniform or storage buffer among them, is refused: a buffer is reached through
  its device address in the push block.
- **Metal's buffers.** The MSL takes the push block at `[[buffer(0)]]` and the heap's
  argument buffer at `[[buffer(1)]]`, each once, whatever else the entry takes:
  `modules/lactose/heap.slang` declares the heap at `register(b1)`, without which a shader
  with no push block would take the heap at `[[buffer(0)]]`. A texture or a sampler bound
  alone, `[[texture(i)]]` or `[[sampler(i)]]`, which a heap declared as globals gives, is
  refused. The SPIR-V and the MSL must take the push block and the heap alike.
- **Non-uniform access.** Every access chain into the heap, every load through one, and
  every `OpSampledImage` that combines a loaded image or sampler, which is the operand
  Vulkan's rule names for a sample, carries the `NonUniform` decoration. So does an access
  whose index is uniform: the cook cannot tell, and the heap's index is data. An array of
  the heap loaded whole, and a pointer into the heap or a value loaded through it that is
  stored, copied, or passed through a call, a copy, a conversion, a select or a phi, are
  refused, since the check could not follow it. The marker is `nonuniform_slot` of
  `modules/lactose/heap.slang`, which is `NonUniformResourceIndex` on SPIR-V and the index
  itself elsewhere, and is `[ForceInline]`: a helper that is not inlined takes the index
  as a parameter and the decoration is lost.
- **Fragment outputs.** Each output has exactly one location, is neither an array, a matrix
  nor a struct, and no two share one. Each is at its `SV_Target<i>`'s index, `i`, in Slang's
  reflection, and the SPIR-V's locations, the reflection's targets and the MSL's
  `[[color(i)]]` are the same set: Metal writes an output to the colour of its semantic and
  Vulkan to its location, so an output at another location than its index would be written
  to another attachment on each. Slang gives an output without `[[vk::location(i)]]` its
  place among the outputs, whatever its `SV_Target<i>`, and places a returned value after
  any `out` outputs, so at location 0 when it is the only output: a returned `SV_Target1`
  alone, or outputs out of their indices' order, are refused, and the message names the
  `[[vk::location(i)]]` to write, on a struct's field or an `out` parameter.
- **Varyings.** A vertex entry's outputs and a fragment entry's inputs, the built-ins aside,
  are each `TEXCOORD<i>` at location `i`, in Slang's reflection, of one location each:
  Metal links the stages by semantic and Vulkan by location, so a varying at another
  location than its index, or of another semantic, would link to another one on each. The
  reflection's `TEXCOORD`s and the MSL's `[[user(TEXCOORD_i)]]` are the same set, and hold
  the SPIR-V's locations, which leave out a fragment input the entry never reads. Each
  varying is a 32-bit float, int or uint, or a vector of two to four of them, below
  location `VARYING_LOCATIONS`; any other type is refused, named: a `bool` or a 64-bit
  integer by its type, a `half`, a 16-bit integer or a `double` by its capability. A varying
  has no `Component` decoration, which would place it beside another in one location.
  `centroid` and `sample` interpolation are refused until an attachment can be
  multisampled: Slang writes `centroid` as Metal's `[[center_perspective]]`, and comparing
  each varying's interpolation across the two targets comes then. The MSL declares each of
  the SPIR-V's varyings with the same component type and count (`float2`, `int3`, `uint`,
  after any `[[flat]]`).
- **Varying components.** A vertex entry's outputs, or a fragment entry's inputs, take at
  most 64 components, Vulkan's least `maxVertexOutputComponents` and
  `maxFragmentInputComponents`, which count the built-ins of the interface too
  (VUID-RuntimeSpirv-Location-06272): four for each location up to the highest varying's,
  and each built-in's own, `Position` and `FragCoord` four and `FrontFacing` one. Sixteen
  `float4` and `Position` are refused at 68, as are fifteen read with `FragCoord` and
  `FrontFacing` at 65; fifteen with `FragCoord` cook at 64. The message names the count.
  The format cannot make this check, since it does not carry the built-ins: the count is
  the guard every device needs.
- **Workgroup.** A compute entry has one `OpExecutionMode LocalSize`, of literal sizes, each
  dimension 1 to `WORKGROUP_SIZE_MAX` and their product at most `WORKGROUP_INVOCATIONS_MAX`;
  another entry has none. `LocalSizeId`, whose sizes are ids a specialisation may change, is
  refused: a Vulkan device takes it under `maintenance4` alone
  (VUID-RuntimeSpirv-LocalSizeId-06434), and the format holds three literals. So is any id
  decorated `BuiltIn WorkgroupSize`, which would set the workgroup in place of `LocalSize`.
  The MSL does not state the workgroup, which Metal takes at dispatch, so the SPIR-V's is
  held to Slang's reflection's `threadGroupSize`.
- **Stage inputs.** A vertex or compute entry reads no input but the built-ins: a pipeline
  has no vertex buffer binding, so vertices are read through a device address, as
  `surface.slang` reads them.
- **Inputs and constants.** The input attachments the SPIR-V declares are the MSL's
  `[[color(i)]]` parameters, and its `SpecId`s are the MSL's `[[function_constant(i)]]`s,
  each of the same type: a `bool`, or a 32-bit `int`, `uint` or `float`, the MSL's
  `constant bool`, `int`, `uint` or `float`. Any other type is refused, named: a 64-bit
  integer by its type, a `half`, a 16-bit integer or a `double` by its capability.
- **Push bytes.** At most one push-constant block, whose size, a device address counting
  eight bytes, is at most `PUSH_BYTES_MAX`. It holds no 3-component vector at any depth: the
  SPIR-V lays a `float3` out in 12 bytes and the MSL in 16, so a member after one is at
  another offset on each target. A matrix of 3 rows or columns is not refused: its
  `MatrixStride` is 16 on both targets, so a `float3x4` or a `float3x3` takes the same bytes
  on each. A `float3` reached through a device address is not in the block, and is read.

## The glTF reader

The reader reads the JSON form, `.gltf`, of glTF 2.0 (`asset.version` of major version 2).
For the skeleton it reads only each node's `name`, `children`, `translation`, `rotation`,
`scale`, `matrix` and `extras`, and each skin's `joints`. For a mesh it reads besides
what "The mesh kind" and "The material kind" list. Every other property is ignored, scenes
included: every node without a parent is a root of the walk. A skeleton's rest poses are its
nodes' transforms, so the skeleton's reading needs no buffer data: it reads no inverse bind
matrix and no animation. A source that names no mesh cooks with its `.bin` missing, its
`animations` unread. A source that names a mesh reads its buffers. The committed knight's
`knight.bin` holds its inverse bind matrices, which the mesh kind reads to hold the mesh
bound at rest ("The mesh kind", "Skin"), and its mesh. The render skeleton's reading reads
no buffer, and the render clips' reading reads its animations' keys from the buffers ("The
render skeleton kind", "The render clip kind"). A binary glTF is refused by its name and,
under a `.gltf` name, by its magic.

Every object the reader reads is read only when written as a JSON object: the document,
`asset`, each node and each skin, and every object of the mark ("The source schema"). An
object written as an array, its fields by position, which serde would otherwise accept, is
refused. Every other value keeps its JSON type: a list is an array, a name a string.

Refused, each naming the node by index and name:

- a child index past the nodes, a node listed as a child twice, and a node whose parents
  form a cycle, or lead into one (the first such node by index);
- a node with both `matrix` and any of `translation`, `rotation`, `scale`;
- a rotation that is not a unit quaternion (its squared length more than
  `UNIT_TOLERANCE` from one);
- a scale other than one on any axis, uniform or not (each factor positive and its square
  within `UNIT_TOLERANCE` of one);
- a matrix whose last row is not `(0, 0, 0, 1)`, whose columns are not unit length or not
  orthogonal (within `UNIT_TOLERANCE`), or whose determinant is negative.

The transform rules hold only for the nodes the skeleton composes: each bone and socket,
and every node between it and its parent bone or, for the root bone, the top of the tree.
A mesh node with a scale elsewhere in the tree is no refusal. A scale is refused rather
than baked, uniform or not: `BonePose` holds none, and while baking a uniform scale into
the rests is exact, a body's values and a clip's samples are authored in the same scaled
unit and would need the same factor. The refusal says so: apply the scale to the
armature before export.

The reader's cost is linear in the nodes: one walk of the tree finds a cycle, each node's
pose below its bone is composed once from its parent's, and the socket keys are a set.

## The source schema

A node is marked by an object under the one key `lactose` of its `extras`; nothing else of
`extras` is read. The mark is exactly one of:

```json
{ "bone": { "role": "hips", "body": { ... } } }
{ "socket": {} }
```

Objects are the only supported form: every level of the mark is a JSON object, and one
written as an array is refused. Unknown keys are refused at every level, and so is a mark
with both. A key written twice in one object, `lactose` itself or any key below it, is
refused, naming its path; a repeated key elsewhere in `extras` is not the cooker's and is
not read. A marked node needs a `name`: a bone's key and a socket's key are
`BoneKey::from_name` of it.

- **`bone`**: `role` is one of `hips`, `spine`, `head`, `hand_left`, `hand_right`,
  `foot_left`, `foot_right`; without it the bone's role is `Other`. Without `body` the bone
  is evaluated only.
- **`body`**: `body_type` (`dynamic`, the default, `kinematic` or `fixed`) picks the
  `RigidBody` constructor, and `mass`, `linear_damping`, `angular_damping`,
  `gravity_scale`, `locked_axes` (a list of `translation_x`, `translation_y`,
  `translation_z`, `rotation_x`, `rotation_y`, `rotation_z`) and `can_sleep` override its
  fields. `collider` is required; `joint` is optional.
- **`collider`**, in the bone's space: `shape` is one of `{"sphere": {"radius"}}`,
  `{"capsule": {"half_height", "radius"}}` and `{"cuboid": {"half_extents": [x, y, z]}}`;
  `membership` and `filter` (`u32`) are required, since `Collider::new`'s default, every
  group, is one the bone collider rule always refuses; `offset` (`[x, y, z]`), `rotation`
  (`[x, y, z, w]`), `friction`, `restitution`, `density`, `impact_threshold`, `sensor`,
  `events` and `material` (`u16`) override `Collider::new`'s values.
- **`joint`**, to the nearest ancestor bone with a body: `kind` (`fixed`, `spherical`,
  `revolute`, `prismatic`) is required; `anchor_parent` (in that ancestor's space),
  `anchor_bone` (in the bone's), `axis` (in the ancestor's) default to `Joint::new`'s, the
  origins and local y; `limits` is `[min, max]`, unlimited without it.
- **`socket`**: hangs off the nearest bone above it.

Numbers are read as `f64` and rounded once to the build's `Scalar`. Whatever
`Skeleton::validate` refuses (a repeated role, the bones' groups meeting, a joint with no
ancestor body, a physics value no backend accepts) is refused naming the node of the first
bone, or else socket, that makes the skeleton invalid, followed by `validate`'s message.

## Choosing the sim bones

A full rig has more nodes than a sim skeleton has bones (`MAX_SIM_BONES`, 16): the marked
nodes are the sim bones, and the rest are composed through.

- The bones are the nodes marked `bone`, in preorder of the node tree: the roots in index
  order, each node before its children, children in the order their parent lists them.
  That order is the bone index, so every parent precedes its children.
- A bone's parent is its nearest ancestor marked `bone`. The first bone is the root bone;
  a later bone with no bone above it is a second root and refused, naming both.
- A bone's rest pose is the composition, parent first, of the transforms of every node
  below its parent bone down to the bone itself: the unmarked nodes between them are
  composed in, so the rest is parent-local. The root bone's composes from the top of the
  tree, so an armature node's transform is in it.
- A socket's offset is the composition of the nodes below its bone down to the socket.
  A socket under no bone is refused, as is a second socket with one key.
- Where the document has skins, every bone must be a joint of one of them; a document
  with none (a hand-written rig) has no such rule. Skin joints left unmarked are not bones.
- More than 16 bones is refused at the 17th in that order, naming its node; no bone at
  all is refused.

Composition is in `f64`, and each rest rotation is normalised once, when it is rounded to
the build's `Scalar`.

## The engine's frame

glTF's assets face `+Z`; the engine's yaw zero faces `-Z` (architecture section 5.3). The
cooker turns a source half a turn about `+Y` in one function, `space::to_engine_frame`,
applied to what is expressed in the asset's root space and to nothing parent-local. Of a
skeleton that is the root bone's rest pose alone: every other rest, every socket offset,
every collider's offset and rotation and every joint's anchors and axis are in a bone's
space, which turns with the root. Of a sim clip it is the root bone's samples, which
`clip_samples` turns by the same function, and the root track, which nothing here builds
yet. The render skeleton's and the render clips'
readings share the function now: of them it is a top joint's rest, its inverse bind
transform and its samples, each composed with the nodes above the joint first. The turn
negates and exchanges components and rounds nothing.

## The byte form

`SkeletonProcessor` writes the skeleton byte form of `crates/anim/README.md`, "Assets",
with the cooker's own encoder, at the build's scalar width, and declares no dependency.
Before it returns, it loads its bytes through `SkeletonLoader` and checks that they decode
to the skeleton it encoded, so what it cooks is what the runtime accepts.

`clip_asset` and `state_machine_asset` write the clip and state machine byte forms of the
same section with the cooker's own encoders, beside the skeleton's and at the build's scalar
width. A clip declares its skeleton; a machine declares its states' clips, sorted, each once,
with `AssetId::NONE` left out: the set each loader asks for. Each validates the value first,
so a value `Clip::validate` or `StateMachine::validate` refuses is `InvalidData` and nothing
is encoded, and an index equal to the byte form's "none" (`0xFF`, `0xFFFF`) never reaches an
encoder. A machine whose `Above` or `Below` threshold is not a number, which `validate` takes, is
`InvalidData` too: it would be read back as a NaN, which equals no value. Each then loads its
bytes through `ClipLoader` or `StateMachineLoader` with those dependencies and checks that
they decode to the value. Each encoder is held to the golden bytes of
`crates/anim/tests/format.rs` (D147).

## Clips and state machines built in code

No source holds a sim clip or a state machine, and no processor reads one: at milestone 3
they are values built in code (decision 5.13 of the milestone 3 plan), encoded by
`clip_asset` and `state_machine_asset`. They are not in `cook`'s listing and `cook` never
claims their names: whoever builds them names them, as "Asset names" names an asset, and
writes them into a pack. `lactose-scene-gen`'s walker is the first
(`tools/scene-gen/README.md`, "The sim assets").

A sim clip's samples are the poses of a joint tree composed onto the sim bones, as a sim
skeleton's rests are. `clip_samples(parents, bones, poses)` is that rule:

- `parents[j]` is joint `j`'s parent, `None` at the top, and a parent comes before its
  children. `bones` is the sim bones' joints, in bone order; a bone's parent bone is the
  nearest bone above its joint. `poses` is each frame's pose of every joint, in its parent
  joint's space, frame `f`'s joint `j` at `f * parents.len() + j`.
- Bone `b`'s sample at a frame composes, parent first, the poses of the joints from the one
  below its parent bone's joint down to its own; the root bone's from the top of the tree.
  The unmarked joints between are composed in, so the sample is parent-local, as "Choosing
  the sim bones" gives a rest.
- The composition is in `f64`, from each scalar's exact value. The root bone's result alone is
  turned half a turn by `space::to_engine_frame` ("The engine's frame"); every other sample is
  in its parent bone's space. Each sample is rounded to the build's `Scalar` once, its rotation
  normalised. So a frame of the joints' rest poses gives, bit for bit, the rests
  `SkeletonProcessor` cooks from a source of that tree and those marks, where three things
  hold: `bones` is the marked nodes in the order the skeleton's reading takes them, the
  source's preorder; the tree holds every node of the source above the root bone's joint; and
  each pose is the node's at the source's `f64` values, not values narrowed on the way.
- The result is frame-major, `bones.len()` samples a frame, as `Clip::samples` holds them.
- Refused, `InvalidData` naming the first failure: a joint whose parent is not before it; no
  bone; more than `MAX_SIM_BONES` bones; a bone's joint past the tree, or one joint two bones;
  a bone other than the first with no bone above it, a second root; a bone listed before the
  bone above it; poses that are not a whole number of frames; and, naming the frame and the
  joint, a pose that is not finite or whose rotation's squared length is not one within
  `UNIT_TOLERANCE`, the test the skeleton's reading holds a node's rotation to. A rotation that
  is no unit quaternion would scale every translation below it, and the normalised sample
  would hide it. What it returns is checked by the clip's `validate`, which `clip_asset` runs.

## The cooked pack set

Which packs a fresh process mounts, and in which order, is `lactose-asset`'s rule,
`lactose_asset::pack_set` (`crates/asset/README.md`, "Mounting"; D147): the regular files
directly in a cooked directory whose names end in `.pack`, in byte order of the names, a
later name naming the version where two packs hold one asset. So a team orders the packs
it cooks by naming them (`00-base.pack`, `10-dlc.pack`, `90-patch.pack`), and a re-cook
that writes its pack at the same path keeps its name's rank in the order. Milestone 5's
directory watch must leave the store naming what a fresh process mounting the set would
name, with no version the set shadows named in between; how is milestone 5's to decide (D170's
addendum of 23 December 2026).

## Determinism

The same sources and the same build write the same bytes: the pack and every asset
version (`tests/skeleton.rs`). For shaders, the same sources, the same pinned Slang and the
same host write the same SPIR-V and MSL from checkouts at different paths, and no path of
the machine's reaches a cooked file (`tests/shader.rs`). Whether two cooks write the same
metallib is recorded by that test and nothing rests on it: the `shaders` CI job compares
the SPIR-V and MSL of two hosts, and loads the macOS host's metallibs.

- **Directory order.** The sources are listed through `Io::read_dir`, then sorted by their
  paths below `SOURCES` as UTF-8 bytes, and read, cooked and added in that order. No
  `HashMap` or other unordered collection is iterated: the ID claims are a `BTreeMap`, and
  `PackBuilder` keeps its index sorted by `AssetId` and its payloads in the order added.
- **Map order.** The reader deserialises into typed structs and reads a node's `extras` by
  its one key, and refuses a key written twice: no output but an error's wording (which
  unknown or repeated key is named first) depends on a JSON object's key order, so neither
  the order of a source's keys nor whether a build's serde_json keeps that order changes a
  byte. Lists (`children`, `joints`, `locked_axes`) are read in their written order, which
  is the source's content.
- **Time.** No clock is read, and the pack format holds no timestamp, cook sequence or
  host name.
- **Numbers.** serde_json's `float_roundtrip` feature makes every number parse to its
  correctly rounded `f64`. The transform arithmetic uses IEEE addition, subtraction,
  multiplication, division and square root only, each correctly rounded, and Rust contracts
  none of them into a fused multiply-add, so a source gives the same bits on every host.
- **Compression.** zstd at a fixed level on one thread is a function of its input for the
  `zstd` version `Cargo.lock` pins.
- **Meshes.** Places are composed and applied in `f64` with the operations above, and
  normals made unit length by a square root. Each value is rounded once to `f32`, and a
  negative zero is written as `+0`. Clusters are filled in the source's order, a cluster's
  local indices kept in a `BTreeMap`, and the levels and parts in `BTreeMap`s by level and
  pipeline. Weights are quantised in `f64` with a stable sort on `total_cmp`, and the
  radius found by `f64` squares and `f32::next_up`. No step reads a hash map's order or
  a fused or fast-math operation.
- **Textures.** The PNG decoder and its inflate are integer arithmetic. A linear mip is
  integer arithmetic, and an sRGB mip's curve is `libm`'s `pow`, IEEE arithmetic in
  software, with its sums in one order. Textures are cooked in byte order of their names,
  each once, from a `BTreeMap`.
- **How CI checks it.** The golden tests run in the `check` job on Linux, Windows and
  macOS. Each compares a published version, the hash of the header and the bytes, with
  bytes written by hand in the test: the knight's mesh and material, and the texture of
  every committed image (`tests/mesh.rs`, `tests/texture.rs`). A host whose cook writes
  another byte fails there. `a_mesh_source_cooks_to_the_same_bytes_twice` cooks one tree
  twice, once written in reverse order, and compares the packs.
- **Regions.** The regions are cooked in ascending order of their IDs, and every set and map
  of the step is a `BTreeSet` or a `BTreeMap`; the region rule is `f64` division and floor,
  each correctly rounded, and a placement's values reach a block through
  `RenderTransform::from_sim` and a row through the scalars' bytes, with no other
  arithmetic. `tests/region.rs`'s `the_region_assets_are_golden` holds every region asset of a
  scene by its version on each host of the `check` job, and
  `a_scene_source_cooks_to_the_same_bytes_twice_in_any_key_order` cooks one scene twice and
  once with the keys of each of its objects reversed. `lactose-scene-gen`'s
  `two_cooks_of_a_scene_source_are_equal` cooks the streaming scene twice, and its digests
  hold each scene source's bytes on each host. A region's tile and the terrain's piece of its
  collision compute no float: the cut copies the heights' bits and the export widens each
  `f32` exactly (`crates/terrain/README.md`, "The cut" and "The collision export"), and
  `tests/terrain.rs`'s `the_regions_cook_to_their_tiles_and_their_collisions` holds them by
  their versions on each host.
- **Clips and state machines built in code.** An encoder writes each field's bits as the
  value holds them, in the listed order. `clip_samples` composes with the operations of
  "Numbers" in `f64`, reads no map, and rounds to the build's `Scalar` once: a builder's
  values in `Scalar`, through the fold in `f64`, to the build's `Scalar`. At eight-byte
  scalars the inputs widen exactly and that last step rounds nothing. `lactose-scene-gen`'s
  `character::the_walkers_sim_assets_pin_as_one_table` holds the walker's sim clips and machine
  by their versions on each host of the `check` job.

## Not in this crate yet

- The other kinds: `lactose-anim`'s sim clip and state machine read from a source, a glTF
  animation or a machine's source, which no processor reads: the encoders write them from
  values built in code ("Clips and state machines built in code"; decision 5.13 of the
  milestone 3 plan); and `.glb`.
- Of a scene: a placement of a skinned mesh as a static instance, which the block cannot
  draw; a component on a row beyond its transform and its mesh; a moving placement's scale;
  a collision stated for a placement and not for its mesh, and a mesh
  that collides and is not drawn (D174's addendum); and more than one scene source a cook.
- Of meshes and textures: generated levels of detail and a mesh simplifier, and
  block-compressed textures (decision 5.8, D170); JPEG and other image formats (D176);
  morph targets, sparse accessors, more than four influences, a second texture
  coordinate, blended materials, and glTF extensions. Each is refused, not ignored.
  Clustering is greedy in the source's order, with no spatial ordering or vertex cache
  optimisation.
- For shaders: a compute shader, which the reader takes and `xtask gpu` makes a pipeline
  of, but which no engine shader is and no test cooks; the varyings, which the format does
  not carry, so a vertex and a fragment entry of different sources are not matched; and the
  constants' types, which the format carries as lengths. The Metal buffer indices are
  checked, not carried: the push block at `[[buffer(0)]]` and the heap at `[[buffer(1)]]`.
- A processor registry and a choice of processor by anything but the `.gltf` ending.
- Incremental cooks, a cache, and the directory watch of milestone 5.

## Proof for milestone 3

| Property | Where |
|---|---|
| The committed knight cooks to its skeleton, its mesh and its default material. The mesh and the material are golden values worked out by hand from `knight.gltf` and `knight.bin`, compared by version, which hashes the bytes, and loaded from the pack through a store. The mesh has its skin, its weights quantised (0.75 and 0.25 to 191 and 64), its reach and the half turn | `tests/mesh.rs`, `the_knight_cooks_to_its_skeleton_its_mesh_and_its_material` |
| One source gives its sim skeleton and its mesh, each with the bytes and ID it has alone: the knight without its mesh node gives the same skeleton, reading no buffer, and without its marks the same mesh and material | `tests/mesh.rs`, `a_skeleton_and_a_mesh_have_the_bytes_each_has_alone`; `tests/refusals.rs`, `a_source_with_no_mesh_reads_no_buffer` |
| Three marked levels, finest first, with their switches. A part for each pipeline, `ALPHA_TESTED` and `TWO_SIDED` from the material. Clusters within the bounds holding the source's triangles in order, each vertex placed by its node's transform, a scale and a half turn among them. Materials in the order of first use, and the least radius | `tests/mesh.rs`, `levels_parts_clusters_and_places_follow_the_source` |
| A material's factors, its four textures with their samplers, occlusion from the surface texture, and its golden bytes. A mesh depends on its materials and a material on its textures, and the store resolves the mesh to all of them | `tests/mesh.rs`, `a_material_holds_its_factors_textures_and_samplers`, `a_mesh_depends_on_its_materials_and_a_material_on_its_textures` |
| Each texture's golden bytes from a committed PNG, mips included: RGBA8 with `sRGB` and `gAMA` chunks as sRGB and as linear, a 2-bit palette with `tRNS`, 16-bit RGB, 4-bit grey, and grey with alpha. CI runs it on three hosts. One image two sources use in one format cooks once | `tests/texture.rs`, `each_image_cooks_to_its_golden_bytes`; `tests/mesh.rs`, `a_texture_two_sources_use_is_cooked_once` |
| Each refusal of the mesh and material reading, on a mutated source, and nothing written. The list: a mode, morph targets, a sparse accessor, a missing `NORMAL`, a component type and a shape, an accessor past its view, ragged indices, an index past the vertices, a mirroring and a flattening transform, a required extension, `BLEND`, `TEXCOORD_1`, `MIRRORED_REPEAT`, a `minFilter` with no mip, occlusion alone and of another image, a `data:` URI, no buffer `uri`, a buffer outside the sources, missing, in another case or short, a JPEG by name and by `mimeType`, an image in a buffer view, `.PNG`, an image in another case, a level mark on one mesh of two, a missing level, two switches for a level, rising switches, a ninth level, an unknown key in the mark, a mark as an array, no triangle left, an index past its list for a mesh, a material, a texture, an image, a sampler, an accessor of positions and of indices, a view and a buffer, a normal of no direction, a matrix beside a translation, an image named only `.png`, and a mesh of no primitive, alone and as a level | `tests/mesh.rs`, `each_refusal_of_a_mutated_mesh_source` |
| A node whose `mesh` is written twice, a string or below zero, refused naming the node | `tests/mesh.rs`, `a_node_whose_mesh_cannot_be_read_is_refused` |
| The skin's refusals: `JOINTS_1`, mesh nodes of different skins, a joint past the skin, weights none above zero, a weight below zero, a weight that rounds to zero on a joint past the skin, a skin past the skins, 257 joints, a joint past the nodes, a bind other than the rest (`hips`'s inverse bind matrix moved by ten), fewer inverse bind matrices than joints, and matrices of another type | `tests/mesh.rs`, `each_refusal_of_a_mutated_skin` |
| A skin's inverse bind matrices outnumbering its joints: the first are read, and the knight with a seventh cooks to the knight's pack | `tests/mesh.rs`, `a_skin_with_more_inverse_bind_matrices_than_joints_reads_the_first` |
| A bind at rest passes the tolerance with an exporter's `f32` rounding over a chain of 256 joints, a skin's most, and a turn of `1e-2` radians or a shift of a millimetre a metre does not | `src/mesh.rs`, `a_bind_at_rest_passes_and_another_pose_does_not` |
| The PNG refusals: interlaced, animated, a JPEG under a PNG's name, a damaged CRC, an Adler-32 wrong alone, a truncated file, bytes that are no PNG, and a width or a height above 4096 | `tests/texture.rs`, `each_refused_image` |
| A mesh source cooks to the same pack twice and from its tree written in reverse order | `tests/mesh.rs`, `a_mesh_source_cooks_to_the_same_bytes_twice` |
| An asset of more cooked bytes than `IoBudget::STREAMED` has in flight is refused by both entries, naming its source, the asset and both figures (D194), and one at the window is not. Every asset of a cook is added through one check | `tests/texture.rs`, `an_asset_over_the_stores_window_is_refused`; `src/assets.rs`, `an_asset_of_the_window_is_taken_and_one_a_byte_over_is_not` |
| Assets whose dependencies form a cycle are refused before the pack, naming the cycle; a dependency outside the pack is not followed | `src/cook.rs`, `dependencies_that_form_a_cycle_are_refused`, `the_cook_identifies_its_assets_and_refuses_a_cycle_among_them` |
| Weights quantised to sum to 255, ties to the first, each byte its share rounded down or up, over two million sets; clusters within both bounds, each closed at the bound and not before, holding every vertex they name; the least radius | `src/mesh.rs`'s tests |
| The sRGB curve round trip, and the mips' means, linear and sRGB, on a side of one and an odd side | `src/texture.rs`'s tests |
| A URI resolved below the sources, percent-decoded, or refused | `src/geometry.rs`, `a_uri_resolves_below_the_sources_or_is_refused` |
| A scene source cooks to each region's block, the static placements in order with their meshes in ID order, and its baseline, the moving knight a row with its two components and its mesh in the asset set, the spawnable set without what the asset set holds; the layout holds each region's ID, cell, seed and baseline hash | `tests/region.rs`, `a_scene_source_cooks_to_each_regions_block_and_baseline_and_the_layout` |
| Every region asset of that scene, by its version: golden on each host | `tests/region.rs`, `the_region_assets_are_golden` |
| Two cooks of a scene source, and one with the keys of each of its objects reversed and spaced, are equal | `tests/region.rs`, `a_scene_source_cooks_to_the_same_bytes_twice_in_any_key_order` |
| Each refusal of a scene source: a placement in a cell no region is at, a static placement of a mesh with bones, a mesh no source cooks to, a mesh that is no `.gltf`, two regions at a cell or of one GUID, a spawnable mesh past the list or listed twice, a moving placement scaled, a moving placement turned by a rotation `Transform::validate` refuses (`[0, 0, 0, 1.0004]` and `[0, 0.7071, 0, 0.7071]`, which a static placement may have), a GUID of `null`, a scale past the block's, two moving placements of one GUID, a region as an array, a missing key, and a second scene source | `tests/region.rs`, `each_refusal_of_a_scene_source` |
| A region whose asset set omits a resident's asset is refused, and the same row with its mesh in the set is sealed | `src/region/mod.rs`, `a_region_whose_set_omits_a_residents_asset_is_refused` |
| A number reads to the bits its writer's scalar held, `-0` with its sign; and each placement outside the rules is refused | `src/scene.rs`, `a_number_reads_to_the_bits_its_writer_held`, `a_placement_outside_the_rules_is_refused` |
| `field-500k`'s and the streaming scene's sources cook; each region's cooked block equals `StaticBlock::encode` of the builder's block of the region's placements, byte for byte; the sets cover every mover but the streaming scene's migrant | `tools/scene-gen/README.md`, "Proof for milestone 3" |
| A source's collision export is the triangles its mesh kind draws, where it draws them, a quarter-turned, scaled and moved node's included; it is no asset of the source; it encodes to the cooked form as stated, field by field, and loads through `CollisionMeshLoader` over `lactose_physics_rapier::mesh_builder()` to the structure the builder makes of it, which a ray meets where the source puts it | `tests/collision.rs`, `a_source_exports_its_collision_in_the_stated_bytes` |
| Of a source of two levels, the export reads level 0's triangles alone, in the mesh's order, and none of level 1's | `tests/collision.rs`, `the_export_reads_the_finest_level_alone` |
| A region's collision is the kind's asset under `collision_name`, its ID `collision_asset`, in the region's asset set, golden, and loads through `CollisionMeshLoader` over Rapier's builder. It holds the region's static placements of a listed mesh in the scene source's order, each its mesh's export placed, the second's indices offset by the first's vertices: one turned a quarter, scaled and moved, one moved alone. A region with no static placement of a listed mesh has none | `tests/region.rs`, `the_collision_kind_writes_a_region_mesh_under_its_name` |
| A region over the density rule is refused at the cook, by 33 equal triangles, once as one source and once as 33 placements of one triangle stacked, naming the scene source, the region by its ID and cell, and the first cube the count finds over the limit, its low corner and the boxes it meets, and nothing is written; 32 cook | `tests/region.rs`, `a_region_collision_over_the_density_rule_is_refused` |
| A level sheet at the rule's limit, 16 cells a side of 0.5 m, cooks wherever it is moved or turned about the vertical: three times in one region, each moved by a translation its placed vertices round, once unturned and once turned a quarter about each of +y and -y; its collision counts 32. A tilted sheet is not held: turned 45 degrees about x it counts 40. The translations were chosen by a probe so that the count's earlier window, 1.5 m and open on its far side, also fails here: under it the three placements count 32, 34 and 36 at their greatest, and the cook refuses at a cube that meets 34. The count's own tests and the solver's test catch the window first | `tests/region.rs`, `a_level_sheet_at_the_limit_cooks_wherever_it_is_moved_or_turned` |
| The `collision` key's refusals: `null`, a number, an index past `meshes`, and one listed twice, each of the last two naming `collision` and the index | `tests/region.rs`, `each_refusal_of_the_collision_key` |
| A placement that makes a triangle's three positions one point leaves the triangle out and writes its vertices; a region whose entering placements give no triangle is refused by the mesh rules, naming the region, and is not cooked to no asset | `tests/region.rs`, `a_placement_that_merges_positions_leaves_its_triangles_out` |
| A static placement whose rotation is off unit length by just under the block's thousandth is placed by its rotation made unit | `tests/region.rs`, `a_rotation_off_unit_length_places_by_the_unit_rotation` |
| Two cooks of a scene with the key, and one with every object's keys reversed, are equal; an empty `collision`, or one that lists only a mesh no static placement names, gives the bytes of no key, and the list's order changes no byte | `tests/region.rs`, `the_collision_key_changes_no_byte_it_does_not_place` |
| The names a region's `assets` lists are in its baseline's spawnable set beside its meshes, not one its asset set holds, and in no other region's; no other asset of the scene moves but the baselines and the layout, and the list's order changes no byte | `tests/region.rs`, `a_regions_assets_are_in_its_spawnable_set` |
| An empty `assets` gives the bytes of no key, and a source without it the bytes it cooked to before | `tests/region.rs`, `an_empty_assets_key_gives_the_bytes_of_no_key`, `the_region_assets_are_golden` |
| The `assets` key's refusals: `null`, a string, an array with a number, an empty name, a name twice, and a name whose ID is `AssetId::NONE`, each naming the scene source, the region by its index and cell, and the name; one name in two regions is not refused | `tests/region.rs`, `each_refusal_of_the_assets_key` |
| Pieces whose surfaces differ are refused; pieces of one surface are concatenated in order with their indices offset | `src/region/collision.rs`, `pieces_whose_surfaces_differ_are_refused` |
| `lactose-scene-gen`'s `wall` cooks each of its two regions to one collision, golden | `tools/scene-gen/README.md`, "Proof for milestone 3" |
| The knight cooks to its render skeleton, its six joints worked out by hand from `knight.gltf` (two nodes above the top joint composed into its rest, the half turn, a branch), golden by its published version, with no dependency; its mesh, material and sim skeleton keep their goldens, run unchanged, and the name lists gain `characters/knight.render-skeleton` | `tests/render.rs`, `the_knights_render_skeleton_is_its_six_joints`; `tests/mesh.rs`, `the_knight_cooks_to_its_skeleton_its_mesh_and_its_material`, `a_skeleton_and_a_mesh_have_the_bytes_each_has_alone`; `tests/skeleton.rs` |
| A clip added to the knight in memory (two frames, `chest` turned half a turn about z, `hips` translated to its rest) cooks to its two frames, golden by its published version, depending on the render skeleton alone | `tests/render.rs`, `a_knight_clip_is_its_frames` |
| Each render kind's bytes are its own reading's: the render skeleton's unchanged by the mesh's primitives, an inverse bind matrix moved within the bind tolerance, the marks and the animations; a clip's by the mesh's primitives and another animation; the mesh's, the material's and the sim skeleton's by the animations | `tests/render.rs`, `each_kinds_bytes_are_its_own_readings` |
| A skinned source with an animation cooks to the same bytes twice and with every object's keys written in reverse | `tests/render.rs`, `a_render_source_cooks_to_the_same_bytes_with_its_keys_reversed` |
| Each refusal of the render skeleton's and the render clips' readings, by its kind and its message: a joint listed twice, a joint before its parent, a node between joints; no name, a capital, 65 bytes, an empty name, a name two animations share; a mark of an unknown key, as an array, of no boolean; two input accessors, key times not uniform and decreasing; `STEP`, `CUBICSPLINE`; a normalised integer rotation; a one-shot of one key, a looping clip of one key, a looping clip not closed; a channel on a node not a joint, with no node, the path `weights`, two channels of one node and path; no channel, a sampler past the samplers, an interpolation glTF does not name, values not the keys times their components, a path glTF does not name, a node past the nodes; a rotation not unit; a scale not one; a link longer than at rest, of a joint and of a top joint. An animation of a mesh with no skin is refused | `tests/render.rs`, `each_refusal_of_a_render_source`, `an_animation_of_an_unskinned_mesh_is_refused` |
| The bounded stretch: a joint turned and translated at its rest link length, a top joint moved about the origin at its rest distance, and a link one plus half the tolerance long each cook | `tests/render.rs`, `a_link_at_its_rest_length_cooks` |
| A looping clip whose last rotation is its first negated, a whole turn of `chest` about z over three keys, cooks to two frames | `tests/render.rs`, `a_looping_clip_closed_on_the_negated_rotation_cooks` |
| `lactose-scene-gen`'s walker cooks to its mesh, material, render skeleton, three render clips and sim skeleton, each loaded through its loader | `tools/scene-gen/README.md`, "Proof for milestone 3" |
| Each encoder writes anim's golden clip and state machine bytes, copied from `crates/anim/tests/format.rs`, which anim's loaders read as the golden values; `clip_asset` and `state_machine_asset` return those bytes with the golden dependencies | `src/codec.rs`, `the_encoder_writes_anims_golden_clip_bytes`, `the_encoder_writes_anims_golden_state_machine_bytes` |
| Every condition, a transition from any state and from one, a speed parameter and none, and looping and one-shot clips with and without a root track and events read back as themselves through the public functions and anim's loaders | `src/codec.rs`, `every_clip_and_machine_variant_reads_back_as_itself` |
| Each function declares what its loader asks for: a clip its skeleton; a machine whose two states name one clip that clip once, sorted, and none for a state of `AssetId::NONE`. A clip of zero ticks, two states of one key, a transition from state `0xFFFF`, a speed parameter `0xFF` and an `Above` or `Below` threshold that is not a number are `InvalidData` | `src/anim.rs`, `each_asset_declares_what_its_loader_asks_for` |
| `clip_samples` on a tree of five joints, a chain of three with an unmarked joint between two bones, a branch and a joint in no chain: two frames of samples worked out by hand, the root's alone turned, and the same samples from rotations of length 1 + 2^-21; a root bone below an unmarked top joint, composed from the top; and each refusal by its message, a rotation twice the unit and a translation that is not a number among them | `src/anim.rs`, `the_samples_compose_each_chain_and_turn_the_root_alone`, `a_tree_bones_or_poses_the_skeletons_reading_refuses_are_refused` |
| `lactose-scene-gen`'s walker's sim clips and state machine pin with its sim skeleton as one table, golden; a bone no channel turns is at the skeleton's rest bit for bit; each sample is within a stated bound of a reference | `tools/scene-gen/README.md`, "Proof for milestone 3" |
| Row 136: one call of `MeshLoader` on a mesh of three levels of 1,024, 128 and 16 triangles and on a stated mesh of 65,536 vertices, and of `TextureLoader` on sRGB textures of 512, 1,024, 2,048 and `Texture::SIDE_MAX`, 4,096, texels a side with their mips: the kind's loader's `load` alone, the store's synchronous call, against the 0.5 ms slice | `tests/mesh.rs`, `the_mesh_kind_loads_against_the_slice`; `tests/texture.rs`, `the_texture_kind_loads_against_the_slice`; with `--run-ignored only --release --no-capture` |
| A scene source's `terrain` cooks each region the heights cover to its tile, `HeightSource::tile` of the heights at its cell, under `tile_name`, of no dependency and in its asset set, a `-0.0` of the heights written `0.0`; and to its collision, the scenery's placed pieces and then the tile's export, or the export alone where no listed placement stands. A region the heights do not cover has no tile, and its collision is the scenery's alone. Each by its bytes, and golden by its version | `tests/terrain.rs`, `the_regions_cook_to_their_tiles_and_their_collisions` |
| Each refusal of a terrain names the scene source's path, `the terrain` and the rule, with its kind: a covered cell with no region, a side of 48 and of 32.5, an origin and an extent off the side, bytes that are no heights file, a name off `.heightfield`, a path not listed and one listed in another case (`NotFound`); and the key's own, a `null`, a string, an array, no key, a `null` or a number for `heights`, a second key and a key twice | `tests/terrain.rs`, `each_refusal_names_its_rule` |
| A scene without the key reads no heights file, though one lies beside it, and cooks no tile; every scene test and golden before the key runs unchanged | `tests/terrain.rs`, `a_scene_without_the_key_has_no_terrain`; `tests/region.rs` |
| `lactose-scene-gen`'s `terrain` cooks its sixteen regions to their tiles and to collisions of the terrain alone, from the directory the command wrote and in memory | `tools/scene-gen/README.md`, "Proof for milestone 3" |

## Proof for milestone 2

The tests that run Slang are ignored, and run once `cargo xtask slang` has installed it:
`cargo nextest run -p lactose-cook --run-ignored all`, in the `shaders` CI job and by hand.

| Property | Where |
|---|---|
| Each refusal decision 5.8 names, on the engine shader mutated: the marker removed; the marker in a helper that is not inlined; `NonUniformResourceIndex` on a `DescriptorHandle`, which Slang only warns of, and the handle with Slang's own marker; a lone `SV_Target1`; `SV_VertexID`; a warning | `tests/shader.rs`, `the_marker_removed_is_refused`, `the_marker_in_a_helper_not_inlined_is_refused`, `non_uniform_resource_index_on_a_descriptor_handle_is_refused_and_so_is_the_handle`, `a_lone_sv_target1_is_refused`, `sv_vertex_id_is_refused`, `a_warning_is_an_error` |
| What Slang emits that the two targets would read apart, each refused on a probe beside the engine's modules: outputs off their `SV_Target` index (in reverse order, at swapped locations, a returned `SV_Target1`); varyings off their `TEXCOORD` index and one of another semantic; a vertex input that is not a built-in; a push block's `float3`; a heap image arrayed, of `uint` texels or multisampled, by the SPIR-V's reader; the heap without its register, at `[[buffer(0)]]`, and as globals | `tests/shader.rs`, `outputs_off_their_target_index_are_refused`, `varyings_off_their_texcoord_index_are_refused`, `a_vertex_input_that_is_not_a_built_in_is_refused`, `a_push_block_float3_is_refused`, `a_heap_image_of_another_form_is_refused`, `the_heap_off_its_metal_buffer_or_bound_alone_is_refused` |
| The heap at `[[buffer(1)]]` with no push block and with one declared and unread, and a `float3` reached through a device address, cook | `tests/shader.rs`, `the_heap_is_at_buffer_1_with_or_without_a_push_block_and_a_pointee_float3_is_read` |
| What the pin emits alike for both targets cooks: a push block's `float3x4`, `float4x3` and `float3x3`, row-major and column-major; a size query of a heap image, which declares `ImageQuery` | `tests/shader.rs`, `a_push_block_matrix_of_3_rows_or_columns_cooks`, `a_size_query_of_a_heap_image_cooks` |
| Why the marker is the index alone on Metal: with `NonUniformResourceIndex` on every target, the pin refuses it for Metal, inlined from the marker or not, unless a generic over an interface reaches it | `tests/shader.rs`, `non_uniform_resource_index_for_metal_cooks_on_the_pin_only_through_a_generic` |
| A `slangc` of another version, the SDK's among them, and a missing one, are refused; a shader source with no `slangc`, a link module alone and `--code` without `--slangc` are refused | `tests/shader.rs`, `a_slangc_of_another_version_is_refused`, `a_shader_without_slangc_and_a_lone_link_module_are_refused`, `the_binary_refuses_code_without_slangc` |
| Two checkouts at different paths cook the same SPIR-V and MSL, no cooked file names a path of either checkout or of the temporary directory, and the metallibs' equality is printed | `tests/shader.rs`, `two_checkouts_at_different_paths_cook_the_same_spirv_and_msl_and_name_no_path` |
| The link-time constant folds into both targets: `discard_fragment` and `OpKill` with it true, neither with it false, and no specialisation constant for it | `tests/shader.rs`, `the_link_time_constant_folds_into_both_targets` |
| `shaders/` cooks to every entry of its sources by name, the conformance suite's of `shaders/conformance/` beside the surface's, each of its stage; the engine shader cooks to what its code declares, loaded back from the pack through a store: the heap's two arrays and capacities, the constant and its type, the push bytes, the input attachment, each output and each varying | `tests/shader.rs`, `the_engine_shader_cooks_to_what_its_code_declares_and_loads_from_the_pack` |
| A compute entry's workgroup, a constant of each type and a varying of each component type cook to the format, each target alike, the fragment entry's varyings the ones it reads; a workgroup above the invocation limit is refused | `tests/shader.rs`, `a_compute_entrys_workgroup_and_each_constant_and_varying_type_cook`, `a_workgroup_out_of_bounds_is_refused` |
| The varying components with the built-ins, on the gpu review's probes: sixteen `float4` and `Position` (v14), the same read with `FragCoord` (v23), and fifteen read with `FragCoord` and `FrontFacing` (v25) are refused, each naming its count; fifteen read with `FragCoord` (v24) cook | `tests/shader.rs`, `varyings_and_built_ins_past_64_components_are_refused` |
| A `half`, an `int16_t` and a `double` varying and constant, and a `centroid` and a `sample` varying, are refused by name | `tests/shader.rs`, `a_varying_or_constant_of_16_or_64_bits_or_centroid_or_sample_is_refused_by_name` |
| The shader kind's load against section 5.1's slice (row 136): the store's synchronous call, the kind's loader's `load` (`CookedShader::decode`, which checks the format's own xxh64 of the body in one call) that `ErasedLoader::load_checked` makes, without the version hash, which the store hashes through `VersionCheck` in pieces (D173), the median of 101 calls per shader | `tests/shader.rs`, `the_shader_kind_loads_against_the_slice`, with `--run-ignored only --release --no-capture` |
| CRLF from the Windows `slangc` is made LF and a lone CR kept: MSL written with CRLF, which the reader refuses as written, is LF once converted, and a diagnostic's CRLF is shown as LF | `src/shader.rs`, `crlf_is_made_lf_and_a_lone_cr_is_kept`, `msl_the_windows_slangc_wrote_with_crlf_is_read_and_stored_with_lf`, `a_diagnostic_with_crlf_is_shown_with_lf` |
| A cook through a script around the pin that writes CRLF as the Windows `slangc` does, in its MSL, diagnostics, version and reflection, stores the code the pin's cook does byte for byte, and the same pack off macOS; a cook that stores the MSL as written, or BASE's, which refuses it, fails it. Unix only, so the Linux and macOS `shaders` legs and the M1 run it | `tests/shader.rs`, `a_slangc_that_writes_crlf_cooks_the_bytes_the_pin_does` |
| Each check of the SPIR-V reader, on modules built by hand where Slang cannot emit the case: what is not a module, a capability or an extension off the list and the reason given for seven, two entry points, each descriptor rule and image form, each step of a sample without `NonUniform` and each way of using the heap the check cannot follow, the locations of outputs and varyings, each varying's type and a type off the format's, a varying or an output with a `Component` decoration, a `centroid` or `sample` varying, the components of the varyings and the built-ins, a stage input, the constants' types and a type off the format's, the workgroup, `LocalSizeId` and `BuiltIn WorkgroupSize`, and the push block's size and refusals; Slang's reflection read, its workgroup, and each of its refusals; the MSL's interface, its varyings' and constants' types, and each of its refusals; the three readings' agreement, the types and the workgroup among it | `src/spirv.rs`'s, `src/semantics.rs`'s, `src/msl.rs`'s and `src/shader.rs`'s tests |
| Every cooked MSL and metallib makes a pipeline state with its function constants, made and not run, under Metal API validation and with shader validation loaded, each shown listening by its canary, on a device with what the code needs of it | `cargo xtask gpu --driver system` (`tools/xtask/README.md`, "GPU runs") |

## Proof for milestone 1

| Property | Where |
|---|---|
| A pack `ricotta` wrote from the committed fixture mounts in a `Store`; its skeleton loads through `SkeletonLoader`, resolves and pins, and equals the skeleton the source describes, worked out by hand: nine nodes, four bones, a socket, three bodies and two joints | `tests/skeleton.rs`, `the_knight_cooks_mounts_loads_pins_and_is_the_skeleton_its_nodes_describe` |
| The half turn: the root at `+Z` in the source is at `-Z`, and a bone at `-X` is at `+X` in the root's space | the same test |
| Cooking twice writes the same pack and prints the same versions; three sources written in opposite orders, one directory and one file sorting differently by path and by name, cook to the same bytes | `tests/skeleton.rs`, `cooking_twice_writes_the_same_bytes`, `sources_written_in_another_order_cook_to_the_same_bytes` |
| The encoder writes anim's golden skeleton bytes, copied from `crates/anim/tests/format.rs`; swapping its linear and angular damping fails the test | `src/codec.rs`, `the_encoder_writes_anims_golden_skeleton_bytes` |
| Every role, shape, body type and joint kind reads back through anim's decoder as itself; exchanging two role codes, or two joint-kind codes, in the encoder fails the test | `src/codec.rs`, `every_variant_of_every_enum_reads_back_as_itself` |
| Every role, body type, locked axis and joint kind written as its name in a source is read as its value; exchanging two foot roles or two translation axes in the reader fails the test | `src/skeleton.rs`, `every_name_in_a_source_is_read_as_its_value` |
| Every refusal, each naming the file and the node: a `.glb` by name and by magic, an ending in another case with its rename, a name that is only an ending, a non-uniform scale, a uniform scale other than one above a bone with its remedy, a negative factor, a scaling or mirroring matrix, a cycle, a second root, a 17th bone (16 cook), an object written as an array at every level of the mark and of the document, a key written twice in the mark, and the reader's, the schema's and `validate`'s other rules; nothing is written | `tests/refusals.rs` |
