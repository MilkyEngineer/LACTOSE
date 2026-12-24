# `lactose-renderer`: the minimal renderer [CHEDDAR, LATTE]

The renderer of the milestone 2 plan's decision 5.4 and no more: the render slot table keyed
by `StableKey` (architecture section 12.4, D49), the staging ring that extract and the remote
upload write (section 5.3), the scatter that moves a frame's rows into the persistent instance
buffer in the cell-plus-offset format (D41), triangles drawn by instance from that buffer, the
orbit camera latched before the submit (D48), pipelines from cooked shaders, and the
`RenderFeature` pass-provider trait (section 12.5) with no provider. It reaches a device
through `lactose-rhi-api` and a frame through `lactose-render-graph`, and names no backend.
`lactose-presentation`, `lactose-terrain`, `lactose-debug-ui`, `lactose-ui` and a client
binary name this crate; `lactose-app` never does (decision 5.11).

| | |
|---|---|
| Tier | backend |
| Determinism boundary | outside |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: implemented.** Every public signature is final for milestone 2's lanes and every
body is written (D161's addendum at `renderer-impl`). The slot table, the sink, the ring, the
batch and the frame's declaration are proved on null, and the scatter, the triangle pass and
the camera on Vulkan devices, with the shaders of `shaders/renderer/` ("Proof"). This file is
the contract `renderer-impl` meets, and every sentence under "Behaviour the signatures cannot
express" is one a dependent crate may rely on.
Architecture sections 3, 5.3, 12.4 and 12.5 are the design, with the milestone 2 plan's
decisions 5.1 to 5.4, 5.11, 5.14 and 5.18; where this file and the architecture disagree, the
architecture wins and this file is wrong. Decision D161 records the choices they left open.
The surfaces below it are `crates/rhi-api/README.md` (D158), cited as **rhi-api**,
`crates/render-graph/README.md` (D160), cited as **graph**, and
`crates/present-api/README.md` (D157), cited as **present-api**. The two spikes are the
evidence for what a device does with each call, cited as **RHI**
(`docs/results/spike-rhi-apple-m1-2026-11-15.md`) and **Metal**
(`docs/results/spike-metal-apple-m1-2026-11-17.md`).

**The GPU scene. Status: built.** Milestone 3's surface for the GPU scene is declared
beside milestone 2's renderer (the milestone 3 plan's row `scene-design`,
decisions 5.1 and 5.5 to 5.8; D172; architecture sections 5.3, 12.4, 12.5 and 14): the cooked
mesh, material, texture and static-block kinds; the pools and tables, and their allocation as
a region arrives and leaves; the instance record, split so that the cull reads one 64-byte
line of it; the cull's rule with the bound on its 32-bit error; the cull's outputs and their
overflow rule; the skinning pre-pass; the heap's layout; the memory report; and the entry a
recovery rebuilds through. Every signature of it is final. `scene-impl` built the pools and
tables, arrival and departure, the tag and the vacate, the heap's slots, the memory report,
the swap of the instance record and the kinds' `validate`; `cull` built the cull, its
compaction and indirect draws, `cull_report` and `cull_buffers`; `recovery` tested the
rebuild through `Renderer::regions` (D183); `skin` built the skinning pre-pass and
`palette` ("The scene's proof"). No call milestone 2's code makes reaches one, and a renderer
made by `Renderer::new` behaves as it did.
It is stated in "The GPU scene (facade)" under "Surface", "What each consumer of the scene
needs", "A frame with a scene", the sections from "The scene" to "The scene's errors", "The
scene's shader interface", "The scene's calls", "Of the scene" and "The scene's proof". Every
sentence of those is one `scene-impl`, `cull` and `skin` meet and a dependent lane may rely
on. `tests/scene_consumers.rs` is the compile-only sketch of what each consumer writes, and
`tests/scene_values.rs` and `tests/scene_frames.rs` run the bodies that are real.

**The G-buffer and the lights. Status: built.** Milestone 3's surface for the
geometry pass, the G-buffer, `SurfaceSample`, the lights, their bins and the lighting is
declared beside the scene's (the milestone 3 plan's row `lighting-design`, decisions 5.2, 5.8
and 5.21; D177; architecture section 12.5). Every signature of it is final. The targets, their
formats, the pipeline states of the three pass types and a distance's slice are built, since a
pipeline and a shader are written against them. `cull` built the geometry pass without the
lighting, the G-buffer's sixteen pipelines, their two stages and the host functions those
transcribe; `lighting` built the lights' hand-over and pool, the binning, the local read and
the lighting's one draw, the other 32 of the 48 pipelines and the five stages they and the
binning are made from. A renderer made by `Renderer::new` or `Renderer::with_scene`
behaves as it did, but that its memory report has a sixteenth pool, `Pool::Lights`, with every
count zero.
It is stated in "The G-buffer and the lights (facade)" under "Surface", "What each consumer of
the G-buffer needs", "A frame with a G-buffer", the sections from "The geometry pass" to "The
G-buffer's errors", "The G-buffer's shader interface", "The G-buffer's calls", "Of the
G-buffer" and "The G-buffer's proof". Every sentence of those is one `cull` and `lighting`
meet and a dependent lane may rely on. `tests/lit_consumers.rs` is the compile-only sketch of
what each consumer writes, and `tests/lit_values.rs` runs the bodies.

The interface is unstable (D43) until `renderer-impl`, `presentation` and `frame-impl` have
been written against it. Amending a signature is allowed in the change that needs it. Say so
in the change description and list what changed. `tests/consumers.rs` is a compile-only
sketch of what each consumer writes: a change that breaks one is a signature change to list.

## Surface

| Item | Purpose |
|---|---|
| `Renderer`, `RendererDesc` | The renderer of one device: `new`, `device`, `sink`, `remote`, `add_feature`, `feature`, `feature_mut`, `open`, `prepare`, `slots`, `batch`, `declare`, `latch`, `submitted`, `torn`; what it is made with |
| `Opened`, `FrameStats`, `FrameView`, `DeclaredFrame` | Whether a region is open; what a `prepare` took and did, in counts, with `lost`, `dropped_in` and `unplaced_in` by kind; what a `declare` is given; what it added to the declaration, by ids |
| `ExtractSink` | The renderer's `InstanceSink`: what extract writes a world's instances through. No read |
| `RemoteWriter` | What the presentation schedule writes a frame's remote instances through. No read |
| `SlotTable`, `Slot`, `SlotHolder`, `SlotIter` | The render slot table, read-only: `capacity`, `live`, `extent`, `get`, `holder`, `iter` |
| `StagingRow`, `ScatterEntry`, `CellTransform` | The ring's row and a batch's entry, in the bytes the shaders read; the scatter's rule (`SceneInstance::scatter`, `free`) and the vertex stage's (`SceneInstance::drawn`, `CellTransform::apply`) as functions of the host, over the three streams of "The scene" |
| `ScatterBatch`, `BatchRange` | The batch of the frame last prepared: its entries and its dispatches |
| `CameraData`, `CameraLatch`, `LatchedCamera`, `Projection` | The camera buffer's contents and `CameraData::orbit`, the one statement of how they are computed; what a latch is given and what it wrote |
| `RenderFeature`, `FeatureView` | The pass-provider trait, and what a provider's passes may use of the frame, with `FeatureView::new` for a provider's own tests |
| `Shaders`, and module `shader`: `SCATTER_GROUP`, `SCATTER_PUSH_BYTES`, `TRIANGLE_PUSH_BYTES`, `CELL_SIZE_CONSTANT`, `TRIANGLE`, `PALETTE`, `CLEAR` | The cooked shaders a renderer is made from, and the numbers the shaders and the host agree on |
| module `graph` | What a provider names from `lactose-render-graph`, re-exported and under that crate's contract: `FrameDecl`; `ImageId`, `BufferId`, `PassId`; `RenderPassDecl`, `ComputePassDecl`, `CopyPassDecl`; `ColourUse`, `DepthUse`, `BufferUse`, `BufferAccess`; `ImageImport`, `BufferImport`, `TransientImage`; `RenderRecorder`, `ComputeRecorder`, `CopyRecorder`; and the graph itself, `RenderGraph` and `GraphDesc`, through which a provider's tests record and submit a frame (lane `terrain-impl`) |
| `LOG_TARGET` | `cheddar`, the target of the renderer's events |

The crate exports one trait, `RenderFeature`, which is not sealed: other crates implement it,
each as a `'static` type, since its supertraits are `Any + Send + Sync` ("Features").
It has no `#[doc(hidden)]` item. Its private plumbing is `staging::Staging`, the atomics the
writers share with the renderer ("Concurrency").

### The GPU scene (facade)

**Status: built.** Every item is declared, with its contract in its doc comment and in the
sections named beside it; the bodies are `scene-impl`'s, `cull`'s, `skin`'s, `cook-mesh`'s and
`cook-region`'s, as each module's first lines say.

| Item | Purpose |
|---|---|
| `Renderer`, again: `with_scene`, `admit`, `release`, `region`, `regions`, `palette`, `set_range`, `scene_stats`, `memory`, `cull_report`, `cull_buffers` | A renderer with a GPU scene; a region's arrival and departure; a skinned instance's palette; the distance cull's range; counts, memory and the cull's report ("The scene", "Arrival and departure") |
| `SceneDesc`, `HeapLayout` | Every capacity of the scene, fixed for the renderer's life, and who holds which heap slots ("Pools and tables", "The heap") |
| `RegionArrival`, `Admission`, `RegionStatus`, `RegionIter`, `SlotRun` | What `admit` is given and what it took; how far a held region's arrival has got; the regions held; a block's run of static slots |
| `Mesh`, `MeshLevel`, `MeshPart`, `MeshCluster`, `MeshLoader` | The cooked mesh: pool-ready streams, clusters and authored levels of detail, with `validate`, `encode` and `decode` ("Cooked kinds") |
| `Material`, `MaterialTexture`, `TextureUse`, `MaterialLoader` | The cooked material: the standard surface's parameters and the textures it samples |
| `Texture`, `TextureFormat`, `TextureLoader` | The cooked texture: one layer, its mips, uncompressed |
| `StaticBlock`, `StaticInstance`, `StaticBlockLoader` | A region's static cooked instances (architecture section 5.3; decision 5.7) |
| `Pipeline` | One of a pass type's sixteen pipelines, as its four material axes: the cull's bin, and the index of a range and of a draw |
| `InstancePlace`, `InstanceTurn`, `SceneInstance`, `DrawnInstance`, `TagEntry` | The instance record, split: the 64-byte line the cull reads, the rotations, and the base; the scatter's rule and the vertex stage's over them as functions of the host; a tag batch's entry ("The scene", "The swap") |
| `MeshRecord`, `LevelRecord`, `PartRecord`, `ClusterRecord`, `MaterialRecord`, `Vertex`, `SkinVertex` | The tables' records and the pools' elements, in the bytes the shaders read ("The scene's shader interface") |
| `ViewData`, `CullMargin` | What the latch writes for the cull beside the camera; `orbit`, the one statement of how it is computed; `cull`, the cull's rule for one instance; `margin`, the bound on that rule's 32-bit error, one for each plane and one for the distance ("The cull", "The margin") |
| `DrawEntry`, `PipelineRange`, `CullCounts`, `CullReport`, `CullBuffers` | What the cull leaves: an entry for each surviving cluster, with the index form `DrawEntry::index`; a pipeline's range of the compacted buffer; the counters, with the overflow rule as functions of them; the latest report, with the light bins its frame overflowed; the outputs as the device's buffers, for a test's canary ("The cull's outputs") |
| `BoneTransform` | One bone of a palette; with `SkinVertex::apply`, the pre-pass's rule ("Skinning") |
| `SceneFrame`, `CullFrame` | What a `declare` added for the scene and for the cull, by ids |
| `SceneStats`, `MemoryReport`, `Pool`, `PoolUse` | What the scene did, in counts; the renderer's memory by pool and by class ("The memory report") |
| `SceneShaders`, `CullShaders`, and module `shader` again: `CLUSTER_TRIANGLES`, `CLUSTER_VERTICES`, `INDEX_VERTEX_BITS`, `ENTRIES_MAX`, `CULL_GROUP`, `COMPACT_ROW`, `SKIN_GROUP`, `TAG_PUSH_BYTES`, `VACATE_PUSH_BYTES`, `RESET_PUSH_BYTES`, `CULL_PUSH_BYTES`, `FINISH_PUSH_BYTES`, `COMPACT_PUSH_BYTES`, `GEOMETRY_PUSH_BYTES`, `SKIN_PUSH_BYTES` | The scene's cooked compute stages, and the numbers its shaders and the host agree on ("The scene's shader interface") |

The scene adds no trait and no `#[doc(hidden)]` item, and nothing shared between threads
("The scene's concurrency"). `Mesh`, `Material`, `Texture` and `StaticBlock` implement
`lactose_asset_api::Asset`, and the four loaders `Loader`.

### The G-buffer and the lights (facade)

**Status: built.** Every item is declared, with its contract in its doc comment and in the
sections named beside it. The bodies are `cull`'s and `lighting`'s.

| Item | Purpose |
|---|---|
| `Renderer`, again: `with_g_buffer`, `lights` | A renderer whose frame draws the scene through the cull into the G-buffer and, with the lighting's stages, lights it in the same pass; the lights of one frame ("The geometry pass", "Lights") |
| `GBufferDesc`, `LightingShaders`, `StagePair` | What such a renderer is made with: the G-buffer pass type's two stages, the lighting's stages with those of the two pass types nothing binds yet, and how many lights a frame holds |
| `PassType`, `Target`, `ColourTargets`, and `Pipeline::cull` | The three pass types of architecture section 12.5; the geometry pass's six colour attachments, with each one's number, format, bytes and label; the colour, depth and cull state of a pipeline of each pass type, which a provider makes its own pipelines from |
| `SurfaceSample`, `SurfaceInput`, and `MaterialRecord::sample` | The frozen sample a surface returns; what the standard surface reads; the standard surface as a function of the host ("The standard surface") |
| `GBufferTexel` | One pixel of the G-buffer as the device holds it: `pack`, `surface` and `motion`, the packing's rule stated once ("The G-buffer") |
| `MotionView`, and `ViewData::surface_point` | What the latch writes after the view for the motion target, with `step` and `motion`; the position a pixel's distance stands for ("Motion", "The G-buffer") |
| `PlacedLight`, `LightSet`, `LightStats`, and `Pool::Lights` with `SceneStats::lights_dropped` | A light where it is drawn; a frame's lights with its ambient radiance and exposure; what `lights` did with them; the lights' capacity as a pool of the memory report, with what it turned away ("Lights") |
| `LightHeader`, `LightRecord` | The head of a region's light buffer and a light's record, in the bytes the shaders read; `LightRecord::of`, the one statement of how a light becomes a record; `relative` and `bins`, the binning's rule; `LightHeader::display`, the lit texel |
| `LightBin` | The bin table's entry and the grid's numbers: `index`, `place`, `slice`, `depths` and `of`, the bin a pixel reads ("The bins") |
| `SurfaceSample::lit`, `LIT_TOLERANCE` | The standard model as a function of the host; how far the lit image may be from the reference ("The standard model", "The lit image's reference") |
| `GBufferFrame`, `LightingFrame`, and `SceneFrame::g_buffer` | What a `declare` added for the G-buffer and for the lighting, by ids. `SceneFrame` is not exhaustive from this facade on: a caller reads its fields and builds none |
| `RenderFeature::geometry`, `GeometryDraws`, `GeometryRecorder`, `FeatureView::g_buffer` and `FeatureView::with_g_buffer` | A provider's draws inside the geometry pass, and the G-buffer's ids in the view it is handed ("Providers in the geometry pass") |
| module `shader` again: `AXES_CONSTANT`, `FORWARD_PUSH_BYTES`, `BIN_GROUP`, `BIN_PUSH_BYTES`, `LIGHTING_PUSH_BYTES` | The numbers the geometry pass's and the lighting's shaders and the host agree on ("The G-buffer's shader interface") |

The G-buffer adds no trait and no `#[doc(hidden)]` item, one defaulted method to
`RenderFeature`, and nothing shared between threads ("The G-buffer's concurrency").

## What each consumer needs, and where this surface gives it

| Consumer | Needs | Given by |
|---|---|---|
| `renderer-impl`'s tests on null and on devices (its plan row) | Slots allocated, freed from despawns and reconciled after a restore, through extract's sink, with a prediction world's rollback; the batch held to "each slot once" on a device that runs no shader; duplicates across workgroups read back; frames held in flight; one frame's camera after the next is latched; the far-from-origin scene; a CPU reference | `Renderer::sink` in `ExtractState::set_sink`; `Renderer::slots`, `SlotTable::{get, holder, iter, live, extent}`; `Renderer::batch`, `ScatterBatch::{entries, dispatches, run}`; `FrameStats::duplicates`; `DeclaredFrame::{places, turns, bases}` for a copy pass into a readback, and `InstancePlace::from_bytes`, `InstanceTurn::from_bytes`; `Opened::Wait`, with a frame held behind an import's `ready` point (graph); a camera buffer for each region; `SceneInstance::{scatter, free, drawn}`, `CellTransform::apply`, `CameraData::{orbit, clip}`, `shader::{TRIANGLE, PALETTE, CLEAR}` |
| Extract's criterion (`extract-50k`, decision 5.2) | The device's ring written by the sink with no read; a renderer made with no cooked shader; a region freed by the timeline value of an empty submit; a wait for a free region outside the measured pass | `ExtractSink`; `RendererDesc::shaders: None`; `prepare`, then `submitted` with the point the caller's submit signals; `open` returns `Opened::Wait` before the pass and waits for nothing itself |
| `lactose-presentation` (`presentation`; `remote-upload-5k`, decision 5.3) | To write each frame's remote instances through the same ring as extract, from its jobs, with no pass; each remote slot written once a frame, shown by counts; declares nothing a world registers | `Renderer::remote`, `RemoteWriter::write(&self, &[InstanceRow])`; `FrameStats::{remote_rows, duplicates, dropped}`; this crate declares no component, resource, system or applier, so a crate that names it gains none |
| The client's frame (`frame-design`, `frame-impl`): `lactose-app-client`, and `lactose-app` through a `dyn` object | The render side's steps as calls it places in the frame's order; objects that wait between steps in a world's resource or a `dyn` object's fields; a sink for each world shown; the point that frees a region, for pacing; the frame's counts, by kind; what to do after a failed submit; the pipeline cache complete at start | `open`, `prepare`, `declare`, `latch`, `submitted`, `torn`, each one call; `Renderer` is `Send + Sync + 'static` and `declare`'s borrow ends with `RenderGraph::record`; `Renderer::sink`; `Opened::Wait`; `FrameStats::{lost, dropped_in, unplaced_in}`; `torn`; `Renderer::new` makes every pipeline. No trait here is one `lactose-app` must name |
| `slang` (decision 5.14) | The interface of the three shaders: buffers, push blocks, constants, outputs, and the arithmetic | "The shader interface"; module `shader`; `SceneInstance::{scatter, free, drawn}`, `CellTransform::apply`, `CameraData::clip` |
| `lactose-terrain`, `lactose-debug-ui`, later `lactose-ui` | To add passes to the frame, the first two without naming `lactose-render-graph` (`crate-tiers.toml`); to test their `declare` on null with no renderer and no cooked shader; to be reached again by the client that registered it, where a provider holds what arrives with a region | `RenderFeature`, `FeatureView`, `Renderer::{add_feature, feature, feature_mut}`; module `graph`; `FeatureView::new` over ids of a declaration of the test's own |
| The milestone 4 merge of a client's two worlds (verification, the row on section 9.4's shadowing) | The kind of every instance, so the prediction world's copy can shadow the replicated one | Slots are keyed by kind and key, and `SlotHolder::kind` says which |

What `frame-design` must still decide, since no signature here does. D162 decides each
(`crates/app/README.md`, from "The shown frame" to "Counts, torn frames and resets"):

- **Where the frame waits for a region.** `open` never waits. With `regions` regions the
  device may hold `regions - 1` frames; one more and `open` returns `Opened::Wait`. The
  wait for that point is off the frame-critical workers, and never a `block_on` inside a
  job: a worker that blocks stalls the frame (`lactose-task`). Which thread waits, and how
  that pacing meets the present thread's, is the frame's. The writers of a frame run only
  after `open` has returned `Opened::Ready`: a pass that begins with no region open is
  lost. After torn frames `open` may return `Opened::Unsubmitted`, and the frame then owes
  a submit of its own ("Regions").
- **A frame with nothing to draw into.** A prepared frame is declared and submitted, or it
  is torn. A client with no target either does not prepare, so that the writers' rows wait
  in the open region and are dropped once it is full, or declares into a target of its own.
  A region left unprepared, or left open by a refused `prepare`, holds several frames'
  passes and remote batches, and `prepare` applies the last of those batches alone
  ("Slots").
- **Whether extract of the next frame may begin before this frame is submitted.** This crate
  allows it from the moment `open` has returned `Ready` after `prepare`. `open` takes `&mut
  Renderer`, which `declare` lends to the recorders until `RenderGraph::record` returns, so
  the earliest places are between `prepare` and `declare`, and after `record`.
- **What it does with a frame's counts.** `FrameStats::lost(kind)`, `dropped_in(kind)`
  and `unplaced_in(kind)` each leave instances of that kind's world missing until a full
  pass of it, which `ExtractState::set_sink` on that world brings about ("Writers"). After
  `torn` it is every world shown. The remote batch's dropped and unplaced rows are in the
  totals alone and need nothing: its next batch writes every remote instance again.
- **How `lactose-app` reaches these calls.** `lactose-app` names no `[server_denylist]`
  crate, so it drives a `dyn` object of a trait of its own over `-api` types,
  `lactose_app::RenderSide` (D162), that `lactose-app-client`
  implements over a `Renderer` and a `RenderGraph` (graph, "What each consumer needs";
  D160). `RemoteWriter` borrows the renderer, so the object lends it to the presentation
  schedule inside one of its methods.
- **The frame's values.** The target and its format, the extent, which is one for the
  frame (`FrameView::extent`, which the latch takes too), the fraction, the projection, the
  boom, and in the fixed-frame mode of decision 5.1 the sample the `LatestSample` holds.
- **The order of drops.** The renderer after the graph that submitted its frames, off the
  frame-critical workers ("Errors and drops").

### What each consumer of the scene needs

**Status: facade.** The lanes of the milestone 3 plan written against the scene, each with
what it needs and where the surface gives it with no workaround. `tests/scene_consumers.rs`
has a section for each.

| Consumer | Needs | Given by |
|---|---|---|
| `scene-gen` (the generator of `field-500k`; decision 5.1) | Its parameters in the facade's units: what a level's switch threshold is, what the distance cull's range is, what a station's pose is, and how many triangles a station draws under them without a device; the limits a mesh it writes is held to | `MeshLevel::switch`, a projected size ("The cull"); `Renderer::set_range`, metres from the eye to an instance's origin; a pose is `ViewData::orbit`'s arguments; `ViewData::cull` over the generator's own instances counts a station's survivors and triangles on the host; `Mesh::validate`, `shader::{CLUSTER_TRIANGLES, CLUSTER_VERTICES}`, `Mesh::{LEVELS_MAX, RADIUS_MAX}`, `MeshLevel::SWITCH_MAX`, `StaticInstance::SCALE_MAX` |
| `cook-mesh` | The mesh, material and texture kinds, each with its name, its format version, its one byte string, its dependencies and its loader, so that golden bytes hold them; the refusals a mutated source must meet; a loader to measure against the store's 0.5 ms slice | `Mesh`, `Material`, `Texture` with `Asset::{KIND, FORMAT_VERSION}`, `validate`, `encode`, `decode`; `MeshLoader`, `MaterialLoader`, `TextureLoader`; "Cooked kinds", which gives the bytes, every refusal and the version rule |
| `scene-impl` | The pools and tables with their allocation, the entry that places a block, the swap of the instance record, the heap's material slots, the memory report; a frame it can read any scene buffer back from; the cell-plus-offset proof before any cull exists | `Renderer::{with_scene, admit, release, region, regions, memory, scene_stats}`; `SceneInstance::{scatter, free, tag, of_static, drawn}`, `DrawnInstance::apply`; `SceneFrame`'s ids and `DeclaredFrame::scene`; `SceneShaders::cull: None`, under which the triangle pass draws every `LIVE` slot, static ones among them ("A frame with a scene") |
| `cull` | The rule on the host, to write the reference from; the margin; the latched view the device read; the counters and the overflow rule; each output by id for a readback and by handle for the canary; the count of draws on null; the report; the hazards its barrier mutations remove | `ViewData::{orbit, cull, margin}` and "The cull", "The margin"; `LatchedCamera` with `Renderer::set_range`, from which `ViewData::orbit` gives the view the latch wrote, bit for bit; `CullCounts`, `PipelineRange::table`, `DrawEntry::{from_bytes, index_entry, index_vertex}`; `CullFrame`, `Renderer::cull_buffers`; one `draw_indexed_indirect` at `CullCounts::draw_offset` for each pipeline; `Renderer::cull_report`; "The cull chain's hazards" |
| `lighting-design` | What the geometry pass is written over: how a pipeline's one draw finds its indices and arguments, what its vertex stage is pushed and reads, the vertex format, the material record and the heap slots its fragment stage samples, the pipeline's axes; room for its own push bytes | `Pipeline`; `CullFrame::{compacted, arguments, entries}`, `PipelineRange`, `CullCounts::draw_offset`; `shader::GEOMETRY_PUSH_BYTES`, the head of the block, with the bytes from 64 to `PUSH_BYTES_MAX` left to it; `Vertex`, `DrawEntry`, `SceneInstance::drawn`, `CameraData::clip`; `MaterialRecord`, `TextureUse`, `HeapLayout::texture_first`; "The heap" for the slots a pass lists. What it must still decide is below |
| `skin` | The palette's upload beside the ring; the pre-pass's inputs and output as buffers and as a rule of the host; skinned clusters through the same compaction; bounds inflated by the skeleton's reach | `Renderer::palette`, `BoneTransform`; `SkinVertex::apply`; `SceneFrame::{skins, skinned, skin}`; `shader::{SKIN_GROUP, SKIN_PUSH_BYTES}`, `SceneShaders::skin`; `InstancePlace::skin`, `MeshRecord::{SKINNED, vertex_first}`, `Pipeline::SKINNED`; `Mesh::radius`, which for a mesh with bones is the reach; `SceneStats::{palettes, palettes_dropped, unskinned}`, `Pool::{SkinnedVertices, PaletteBones}` |
| `pose` (`lactose-presentation`) | To hand each posed character's palette to the renderer's skinning input, keyed as its instance is, once a frame, with what did not fit counted and nothing registered in a world | `Renderer::palette(kind, key, &[BoneTransform])`, a bone as the 3 by 4 matrix that takes a rest-pose vertex to its posed place in the mesh's space; `Mesh::bones` and the order of `SkinVertex::joints` fix the palette's length and order |
| `stream-design` | How a client's region arrival reaches the renderer's block: one entry for a region's whole set as the store pinned it, a refusal that leaves nothing half-placed, a way to ask whether the region is shown, an entry for its departure, the thread these run on | `Renderer::admit(&RegionArrival { region, assets })` over `&[UntypedHandle]`; each refusal whole, `ResourceExhausted` naming the pool; `Renderer::region`, whose `pending` of zero means nothing the region queued is still to come and the renderer holds no handle that counted in it, not that every asset it names is on the device: an asset it shares with an older region still arriving counts in that region's `pending`, so a region may read zero at once, and grow from zero if the older region is released first; a region is shown once its own `pending` and that of every older region it shares an asset with are zero ("Arrival and departure", "Pending"); `Renderer::release`; "The scene's concurrency" |
| `cook-region` | The static block's kind, bytes, dependencies and loader; what makes two blocks of one region equal bytes | `StaticBlock`, `StaticInstance`, `StaticBlockLoader`, `validate`, `encode`, `decode`; the meshes in ascending id order and the instances in the scene source's order ("Cooked kinds") |
| `recovery` | To rebuild the GPU scene on a new device from region data: which regions the lost renderer held, an entry that makes the scene again, the same entry for each region's assets, and the instances back by a full extract | `Renderer::regions`, which calls no device; `Renderer::with_scene` on the new device; `Renderer::admit` for each region again; `Renderer::sink` and `ExtractState::set_sink` for the full passes ("Recovery") |
| `measure-m3`, `budgets` (decision 5.14) | The renderer's memory by pool, with each pool's high-water mark and its refusals; the device memory by class; the frame's overflow counts | `Renderer::memory`: `MemoryReport::{pool, pools, compacted}` with `PoolUse::{capacity, used, peak, refused}`, and `device_bytes`, `upload_bytes`, `readback_bytes`, `image_bytes`; `Renderer::cull_report`, `SceneStats` |

What the lanes after it must still decide, since no signature here does:

- **`lighting-design`: the geometry pass.** Decided (D177): its declaration, attachments
  and formats, the fragment stages, the forty-eight pipelines made at load (decision 5.8),
  the push blocks, what the pass lists in `slots`, and what of milestone 2's triangle pass
  and depth target stays are "The geometry pass" and the sections after it. Criterion
  1(a)'s constraint stands as that section restates it: outside a provider's passes and
  draws, a frame of a renderer with the cull's stages records one `draw_indexed_indirect`
  with a count of one for each pipeline a resident mesh has a part in, and no other draw
  but the lighting's one of three vertices.
- **`stream-design`: when an arrival is offered.** `admit` takes a set whose handles the
  store has already pinned, so decoding is over before it. Which frame it is offered in,
  when a refused region is offered again, and how `lactose-app` reaches the call through
  its `dyn` object (D162) are the stream's. So is what a region's set is closed over: the
  renderer asks only that the set name every material its meshes name, every texture
  those name, and every mesh its block names.
- **`pose` and `skin`: where the palettes are handed over.** `palette` takes `&mut
  Renderer`, between `open` and `prepare`. The presentation schedule's jobs pose in
  parallel and one job hands the palettes over, after the remote batch's `RemoteWriter`
  has been dropped.
- **`budgets`: the capacities.** Every field of `SceneDesc` is a number a file gives
  (decision 5.14). The client's are at or under `ClientScene::CEILING` (D194), whose
  `entries` and `triangles` are over the reference's count at the heaviest station by at
  least a quarter (decision 5.6).

### What each consumer of the G-buffer needs

**Status: facade.** The lanes of the milestone 3 plan written against the G-buffer and the
lights, each with what it needs and where the surface gives it with no workaround and no
amendment. `tests/lit_consumers.rs` has a section for each that writes code.

| Consumer | Needs | Given by |
|---|---|---|
| `cull` | The pass its sixteen draws go into, which it writes before `lighting` exists, with `with_g_buffer`, the G-buffer's two stages and the surface switch they call; the G-buffer pipelines' state and how sixteen are made from two stages; where the pass is in the frame; each rule of its stages as a function of the host, and each target read back on a device against it; the count of draws on null; what the pass asks of a backend that no case of rhi-api's suite shows, as its first commit | `Renderer::with_g_buffer` with `GBufferDesc::lighting` at `None`, a frame that ends at the G-buffer, in which the five targets have memory of their own and a copy pass reads one back on every backend; `ColourTargets::of(PassType::GBuffer, lit)`, `PassType::depth`, `Pipeline::cull`, `shader::AXES_CONSTANT`; `GBufferFrame::{geometry, targets}` and `DeclaredFrame::triangles`; "The geometry pass", whose draws are criterion 1(a)'s; `MaterialRecord::sample`, `MotionView::{step, motion, to_bytes}`, `GBufferTexel::{pack, surface, motion}` and "The G-buffer" for what a readback holds, "The standard surface" and "Motion"; "The G-buffer's calls", "What neither spike nor the suite shows": the suite's case of six colour attachments in `Target`'s formats, five read through the local read, and the four limits `Capabilities::colour_attachments` is the least of |
| `lighting` | What `cull` leaves: every other stage's interface; the lights' hand-over, records, bins and pool; each of its stages' rules as a function of the host; the reference and its tolerance; the local read and its one draw in the pass `cull` wrote; the lit frame's memory on Metal with no target read back | `LightingShaders`, "The G-buffer's shader interface"; `Renderer::lights`, `LightRecord::of`, `LightHeader`, `LightBin`, `Pool::Lights`; `GBufferTexel::surface`, `ViewData::surface_point`, `LightRecord::bins`, `LightBin::of`, `SurfaceSample::lit`, `LightHeader::display`; `LIT_TOLERANCE` and "The lit image's reference", which reads `cull`'s `MaterialRecord::sample` and `GBufferTexel::pack`; "The geometry pass", steps 3 and "Memory", and "The G-buffer's calls"; `CompiledPlan::transient` for the five targets and the depth. Two tests of the scene compare the `used` of every pool across frames: `tests/scene_frames.rs`, whose `held()` leaves out `Samplers` and `ArrivalBytes` alone and whose departure comparisons run over the rest, and `tests/scene_consumers.rs`, over `Pool::ALL` across a refused `admit`. Their renderers are made without the lighting, where `Lights` stays zero. Once `lighting` gives the pool a `used`, a run of either on a renderer with the lighting must account for it: `Lights` is a pool of the frame, which no region's arrival or departure moves, so it is left out of those comparisons as `ArrivalBytes` is, or the frames compared are handed the same set |
| `surface-dispatch` (the spike of decision 5.21) | The switch as one function with one return type, so that the spike changes what evaluates a material and nothing after it; the whole frame's time, not one pass's; the pipelines' creation time | `SurfaceSample`, frozen; `MaterialRecord::surface` and "The standard surface", where one function is the switch and the G-buffer's and the forward's fragment stages each call it once; `scene-500k`'s two tests in `lactose-app-client`, run as they are on other cooked shaders: the whole frame of `the_fields_frame_at_each_station`, and the total of `the_fields_pipelines` |
| `terrain-design`, `terrain-impl`, and any provider that draws a lit surface | To draw into the G-buffer and be lit with the scene, from its own buffers and heap slots, with pipelines it makes itself; a test with no renderer; for the terrain, each region's arrival, its release and each frame's end, from the client | `RenderFeature::geometry`; `GeometryDraws::{buffer, slot, record}` and `GeometryRecorder`; `ColourTargets::of`, `PassType::depth`, `Target::{format, G_BUFFER_MASK}`; `GBufferTexel::pack`, the rule its fragment stage writes by; `HeapLayout::caller`, whose slots the client hands it, and of which the terrain takes none (D184); `Renderer::feature_mut`, through which the client calls what a registered provider adds to the trait, as `lactose-terrain`'s `admit`, `release`, `submitted` and `torn`; `FeatureView::with_g_buffer`, `GeometryDraws::{new, declare}` for its own test ("Providers in the geometry pass") |
| `skin` | Whether the pre-pass keeps a pose of the frame before for the motion target: it does not. The motion target to read back, for the proof that a posed character whose instance and camera are still writes none | "Motion": a skinned vertex's motion is its instance's and the camera's. `MotionView::motion` takes the vertex the stage read, once. `GBufferFrame::targets` and `GBufferTexel::motion`, in a frame of a renderer made without the lighting, as `cull`'s readbacks are |
| `measure-m3`, `budgets` | The lit target's format and the G-buffer's bytes for each pixel, to record (decision 5.2); the frame with no light and under 256; the lights' capacity with its high-water mark and what it turned away (decision 5.14); the largest count a bin holds and how many bins hold more than 31; the pipelines made at load and their time | `Target::{G_BUFFER_BYTES, DEPTH_BYTES, format, lit_format}` and `Shaders::target`; `LightSet::NONE`, `Renderer::lights`, `LightStats`, `LightRecord::MAX`; `MemoryReport::pool(Pool::Lights)` and `SceneStats::lights_dropped`; `LightingFrame::bins` with `LightBin::count`, read back by a copy pass of its own; `PipelineStats` |
| `recovery` | To make the renderer again on a new device | `Renderer::with_g_buffer` with the descriptions the first was made with ("Recovery"); the G-buffer is the plan's and the lights are the next frame's, so nothing else is carried |
| The client's frame (`lactose-app-client`, `lactose-presentation`) | To hand each frame's lights over, in an order that is the keys' | `Renderer::lights(&LightSet)`, between `open` and `prepare`; `PresentSnapshot::rows::<Light>`, ascending by key, with `PresentFrame::transform` for each (present-api) |
| `reviewer-gpu`'s sketch (`probes-gpu-m3-plan`) | The G-buffer, the light record and the binning, to the byte | "The G-buffer's shader interface", "For the G-buffer's sketch" |

What this facade leaves to the lanes after it, since no signature here does:

- **`cull` and `lighting`: the shader modules' text.** The module that holds
  `SurfaceSample` and the switch, the one that packs and reads the G-buffer, and the one
  that holds the lights' records and the standard model, each a transcription of the host
  function named beside it in "The G-buffer's shader interface". `cull` writes the first
  whole and the second's packing; `lighting` the second's reading and the third.
- **Who writes which body** is the milestone 3 plan's rows `cull` and `lighting` and
  D177's *Who writes what*: `cull` writes `with_g_buffer` without the lighting, the
  geometry pass, the G-buffer's sixteen pipelines from two cooked stages with the surface
  switch, the host functions those stages transcribe (`MaterialRecord::sample`,
  `MotionView`'s three, `GBufferTexel::pack`, `surface` and `motion`) and the latch's
  `MotionView`; `lighting` writes the rest. Each proves what it writes ("The G-buffer's
  proof").
- **`surface-dispatch` and the decision after it: what a cooked surface reads.**
  `SurfaceInput` is the standard surface's and is not frozen. Decided (D193): no cooked
  surface exists, nothing is owed, and what one reads is for the proposal that brings one.
- **`budgets`: `GBufferDesc::lights`.** The client's is `scene::LIGHTS` (D194), at most
  `LightRecord::MAX`, read against `Pool::Lights`' `peak` and `refused`, which counts
  what the capacity left out and no set handed over with no region open. A bin's 31 is
  the record's layout and no capacity: no file can move it, and no counter reports a bin
  past it ("The bins").

## A frame, by step

1. **Open.** `Renderer::open` opens a free region to the writers, or returns the point that
   frees one. The client's frame does not wait for it: it runs its ticks, defers its passes
   and calls `open` again at its next frame (D162); a step-driven caller may wait for the
   point on a thread of its own. A new renderer has region zero open. A frame that failed is followed by
   this step as any other is.
2. **Write.** Extract's pass for each world shown writes through its `ExtractSink`, inside
   `Simulation::run_passes`. Then, once the `Client` world's pass has ended, the
   presentation schedule writes the remote instances through `Renderer::remote`'s writer.
   Nothing reaches the slot table or a submit yet.
3. **Prepare.** `Renderer::prepare` seals the region, applies what the writers left to the
   slot table, kind by kind, builds the frame's batch and uploads it. No region is open
   after it. The frame reads its counts and gives a world whose kind they name a sink
   again.
4. **Declare.** The caller builds a `FrameDecl`, imports its target, and calls
   `Renderer::declare`, which adds the scatter, the triangle pass and each provider's
   passes. The caller compiles and records the declaration (graph).
5. **Latch.** `Renderer::latch` reads the newest input and writes the frame's camera buffer,
   at the extent the frame was declared with.
6. **Submit.** The caller submits the recorded frame and tells the renderer how it ended:
   `submitted` with the frame's point, or `torn`.

Step 1 for the next frame may come any time after step 3.

### A frame with a scene

**Status: built (`scene-impl`, `cull`, `skin`).** The six steps stand. A renderer with a
scene adds to them:

- **Between frames.** `Renderer::admit` and `Renderer::release`, on the job that drives the
  renderer, at any point `prepare` could be called. Each takes effect at the next
  `prepare`; neither writes a buffer or waits.
- **After the writers, before `prepare`.** `Renderer::palette` for each skinned instance
  posed this frame.
- **`open`** also reads the report of each region whose point is reached, which is where
  `cull_report` comes from, and frees the heap slots and images of textures whose last
  listing frame has reached its point.
- **`prepare`** also resolves the frame's palettes to slots, builds the tag batch, and
  packs into the region's arrival buffer what the frame carries: at most
  `SceneDesc::arrival_bytes`, in arrival order. It does nothing in proportion to the
  static instances held.
- **`latch`** writes a `ViewData`, 208 bytes, whose first 80 are the `CameraData` it wrote
  before: the planes, the eye and the range are of the same latched sample.

`declare` adds these passes, in this order, in every frame, whatever arrived, so that a
renderer with a scene compiles one plan for a given `FrameView` and set of providers, from
its first frame on. Every buffer of the scene is imported from `Undefined` on the graphics
queue, with `last` `ShaderRead` there, in every frame, which keeps its bytes (graph,
"Imports"); the report buffer alone is left in `HostRead`.

| Pass | Kind | Records |
|---|---|---|
| The scatter, `DeclaredFrame::scatter`, always `Some` | compute | In the first frame the renderer submits, and first, one vacate dispatch over every slot; then the placement dispatches of "The batch"; then the tag dispatches; then one vacate dispatch for each run a `release` freed since the last frame carried. Each dispatch is split so that none exceeds `Capabilities::compute_groups`, and one pass's dispatches are separated by a shader-write barrier, so the vacate over every slot ends before a placement begins. A frame with none of the four records no dispatch |
| The arrivals, `SceneFrame::arrivals` | copy | From the region's arrival buffer into the mesh table, the cluster table, the vertex pool, the index pool, the skin pool, the material table, the place stream and the turn stream, one `copy_buffer` for each that the frame carries bytes for; and one `copy_buffer_to_image` for each texture the frame carries. The pass declares `13 * SceneDesc::texture_lanes` image destinations, `texture_lanes` for each mip count from 1 to `Texture::MIPS_MAX`: a lane no texture takes this frame names a scratch image of the renderer's with that many mips and is not written |
| The skinning pre-pass, `SceneFrame::skin`, where the renderer has the stage | compute | One dispatch for each palette skinned this frame, each split as above; none needs a barrier before the next, and the RHI orders them as it does any pass's (rhi-api, "States"); a frame with none records no dispatch ("Skinning") |
| The cull, `CullFrame::cull`, where the renderer has the stages | compute | The reset, one group; the cull over the dynamic slots `[0, SlotTable::extent)` and over the static slots from `D` to the end of the highest run held, each split as above; the finish, one group ("The cull's outputs") |
| The compaction, `CullFrame::compact` | compute | One `dispatch_indirect` over the counts the finish wrote |
| The report, `CullFrame::reported` | copy | The counters into the region's report buffer, a `Readback` buffer the frame leaves in `HostRead`. With the lighting it comes after the binning, which adds to the counters ("A frame with a G-buffer") |
| The triangle pass, `DeclaredFrame::triangles` | render | As "The triangle pass", over the place and turn streams. Without the cull's stages it draws `D + h` instances, `h` the end of the highest static run held, so every `LIVE` slot draws its triangle; `h` is zero and the count is `SlotTable::extent` while no block is held. With them it is the same pass, of a renderer `with_scene` made: the cull's outputs are written and nothing draws them. A renderer `with_g_buffer` made has no triangle pass, and this id names its geometry pass ("A frame with a G-buffer") |
| Each provider's passes | | As "Features" |

**One queue.** The arrivals pass is a copy pass, so the graphics role's, and it is declared
in every frame. The scatter shares the place and turn streams with it, the pre-pass the
vertex and skin pools, the cull the mesh and cluster tables, and the compaction the index
pool. So every compute pass of the scene has a graphics-queue dependency in every frame,
the graph moves none to a compute queue of its own (graph, "Queues"), and no buffer of the
scene changes queue.

**Nothing is read undefined.** Null refuses a read of a buffer nothing has written
(`undefined-read`), keeps that for a buffer as a whole, and counts a pass's declared
`ShaderWrite`, a copy that names the buffer as its destination and a host write, but not
a copy pass's declaration alone (rhi-api, "States"). A frame with a scene declares every
buffer in every frame, so each is written before the frame's first read of it, from the
renderer's first frame on and whatever was admitted:

- The place, turn and base streams are the scatter's, which declares them `ShaderWrite`
  in every frame; the first frame's vacate over every slot is what makes each line's flags
  zero before any pass reads one. It is the scatter's first dispatch, so a dynamic
  instance placed in the first frame is placed over it and reads `LIVE` in that frame.
- The counters, the entry table, the arguments and the compacted buffer are declared
  `ShaderWrite` by the cull and the compaction in the frame that reads them, and the
  pre-pass's output by the pre-pass.
- Each table and pool is the arrivals pass's. The renderer's first frame carries a seed:
  four zero bytes at offset zero of the mesh table, the cluster table, the vertex pool,
  the index pool, the skin pool and the material table, each four bytes at least at any
  capacity ("Pools and tables"), each in the one copy call the frame makes into that
  buffer, and left out for a buffer the frame carries an arrival's bytes for. The seed
  counts for nothing in `SceneDesc::arrival_bytes` and in no pool.
- A region's upload buffers (the rows, the scatter's and the tag batch's entries, the
  palettes, the arrival buffer) are written with zeros by `with_scene`, and by the host
  after that only where a frame has something for them.

A frame that is prepared and torn carries nothing: its seed, vacates, tags and arrival
bytes are the next prepared frame's again. What makes a device's read defined is the
finer rule each section states, that no shader reads a record that no carried arrival or
scatter wrote ("Arrival and departure", "The cull"); the seed is what lets null hold the
one-plan frame to its coarser one.

The image import's `mips` is part of a plan's key (graph, "Compile and its cache") and its
extent is not, which is why the texture lanes are by mip count: a scratch image is
`2^(mips - 1)` texels by one. A texture's image is declared only in the frame that carries it, from `Undefined` to
`SampledRead`; in every later frame its heap slot is listed and its image is not declared
(graph, "What a pass reaches").

The scatter before the arrivals is what lets a run freed and given again between two frames
hold the new block: the vacate clears the old lines, then the copy writes the new ones. The
arrivals before the cull is what lets a line become `LIVE` in the frame that carries the
last byte it names.

What draws the cull's outputs is the geometry pass of a renderer with a G-buffer ("The
geometry pass"). The scene's facade fixes how its one draw for a pipeline finds an instance: for
each pipeline `p` a resident mesh has a part in, `bind_pipeline`, `bind_index_buffer` of
`CullFrame::compacted` at offset zero, the pushes of `shader::GEOMETRY_PUSH_BYTES`'s head,
and `draw_indexed_indirect` of `CullFrame::arguments` at `CullCounts::draw_offset(p)` with a
count of one. The vertex stage reads `SV_VulkanVertexID`, which is the compacted index: its
entry is `DrawEntry::index_entry`, and it draws vertex `entry.vertex_first +
DrawEntry::index_vertex` of the instance in slot `entry.instance`, read through the
addresses pushed, placed by `SceneInstance::drawn` and `DrawnInstance::apply` and projected
by `CameraData::clip`. A pipeline with `Pipeline::SKINNED` is pushed the pre-pass's output
where the others are pushed the vertex pool.

### A frame with a G-buffer

**Status: built (`cull`, `lighting`).** The six steps stand, with a scene's additions. A renderer made by
`Renderer::with_g_buffer` adds to them:

- **After the writers, before `prepare`.** `Renderer::lights`, with the frame's lights, where
  the renderer has the lighting ("Lights").
- **`latch`** writes, after the `ViewData`, a `MotionView`: `MotionView::VIEW_BYTES`, 296,
  in one write to the one camera buffer, of the same latched sample. `submitted` then keeps
  the camera the frame latched and the fraction it was declared at, for the next frame's
  `MotionView`; `torn` forgets both ("Motion").

`declare` adds these passes, in this order, in every frame, whatever arrived and however many
lights the frame was given, so that such a renderer compiles one plan for a given `FrameView`
and set of providers:

| Pass | Kind | Records |
|---|---|---|
| The scatter, the arrivals, the skinning pre-pass, the cull, the compaction | | As "A frame with a scene" |
| The passes a provider's `RenderFeature::geometry` declares | | As "Features" |
| The binning, `LightingFrame::bin`, where the renderer has the lighting | compute | One dispatch of `(LightBin::COUNT / shader::BIN_GROUP, 1, 1)` groups, 216, over the frame's records ("The bins"); it adds the bins that overflow to the cull's counters |
| The report, `CullFrame::reported` | copy | As "A frame with a scene", after the counters' last writer |
| The geometry pass, `GBufferFrame::geometry`, which is `DeclaredFrame::triangles` | render | One indexed indirect draw for each pipeline; each provider's draws; with the lighting, the local read and the lighting's one draw; after it, a forward pipeline's draws, of which milestone 3 has none ("The geometry pass") |
| Each provider's passes | | As "Features" |

Before it declares the geometry pass, `declare` calls each provider's
`RenderFeature::geometry`, in registration order; after it, each provider's
`RenderFeature::declare`, as before. Such a frame has no triangle pass, and
`DeclaredFrame::triangles` stays a `PassId`: it names the pass that draws the frame's
instances, which here is the geometry pass. `DeclaredFrame::depth` is that pass's depth
attachment. `SceneFrame::g_buffer` is `Some` in every frame of such a renderer and `None` in
every frame of another.

## Behaviour the signatures cannot express

### Slots

- A slot is keyed by the kind of its instance's world and the instance's `StableKey`, and by
  nothing else. No `EntityId`, chunk or row index reaches this crate: `InstanceRow` carries
  none. This rules out a slot column in a world, a slot that follows an entity across a
  restore by its id, and a slot number that depends on the chunk layout, the worker count or
  the order of `write` batches.
- The table declares no system, component, resource or applier (decision 5.18). It changes
  inside `Renderer::prepare` and `Renderer::torn` alone, from what the writers left in the
  sealed region. `Renderer::slots` returns the state after the last of those calls.
- **A renderer shows at most one world of each kind.** Two worlds of one kind would share
  its slots, so that each one's full pass freed the other's instances, and their passes at
  different ticks would forget each other's bases. No call refuses it; it is the frame's
  to keep.
- `prepare` first frees every slot of each kind lost in the frame, and applies nothing of
  that kind's passes ("Writers"). It then applies the other passes **kind by kind, in the
  order of `WorldKind`'s variants** (`Server`, `Client`, `Prediction`), and within a kind in
  the order they began. At most one remote batch follows the `Client` passes (below).
  Begin order across kinds is thread timing, since passes of different worlds may be open
  at once; within a kind it is the program's, since one world's sink begins and ends its
  passes in turn and the frame ends the `Client` pass before the remote batch begins.
  Applying one pass:
  1. Each key of the pass's `removed` that holds a slot of the pass's kind frees it; a key
     that holds none is ignored (present-api, "What a pass gives the sink").
  2. Each row whose instance holds a slot keeps it. The slot's mesh becomes the row's.
  3. In a full pass, every slot of the pass's kind whose instance the pass did not write is
     freed. This is the reconciliation after a restore, a rollback or a load: extract's
     pass after one is full (present-api, "Full and incremental passes"). It comes before
     step 4, so that a pass whose key set changed needs no slots beyond those of the
     instances it writes.
  4. The rows whose instance holds none are new instances. They take slots in ascending key
     order, each the lowest free slot. When no slot is free the row is left out and counted
     (`FrameStats::unplaced`, and `unplaced_in` for its kind): its instance is not drawn
     until a later row of it finds a slot.
- So a key that a pass removes and writes is a new instance, and may take the slot it just
  freed, as may a new instance of a full pass take a slot that pass's step 3 freed. A freed
  slot's record is not drawn from the frame that frees it on ("The scatter").
- **The remote batch** is applied as a pass of kind `WorldKind::Client` that is not full
  and removes nothing, after the `Client` passes. A `Client` world's own passes write no row
  (present-api): their removed keys and their full passes free remote instances, and the
  remote batch, applied after them, gives those that still exist new slots.
- **One remote batch a frame.** A region holds several frames' batches where a frame did
  not prepare, or its `prepare` was refused. `prepare` applies the last batch the region
  holds, and that one only where it is whole (its end note is in the region), no note of a
  `Client` pass (its `begin`, its `end` or a removed key) lies after the batch's opening,
  and the `Client` kind is not lost in the frame. Every other batch of the region is left
  out: the batch applied writes every remote instance again. So a batch is never applied
  over the removals of a `Client` pass that began after it, which would bring back an
  instance despawned since and count nothing, nor over those of a `Client` pass it
  overlapped, which a frame that breaks its ordering ("At once") makes: in either order
  of their beginnings that batch is left out. A lost `Client` kind applies no batch, since
  a loss has no place in the region to order it by: a pass lost for want of room may have
  left no note, and one lost with no region open is in no region. The remote instances
  are then missing until the next frame's batch, as after a batch with no room
  ("Writers"). Which batch is applied follows from the order the region holds the
  `Client` passes and the batches in, which is the program's, and from which kinds are
  lost.
- **What a batch that is not applied counts.** A remote batch that is not applied,
  whichever the reason (another batch is the region's last, a `Client` note lies after its
  opening, the kind is lost, or its end note is missing), counts its written rows in
  `FrameStats::remote_rows` alone. `FrameStats::dropped` counts only the rows a writer
  could not write: those that found no room, those written with no region open and those
  the device refused, never a written row. "Writers" and `RemoteWriter` follow this rule.
- `SlotTable::extent` is one more than the highest held slot. The lowest-free rule keeps it
  near `live`.
- The same passes of each kind, each as a set of keys, give the same table on every run,
  whichever kind's pass began first, where the same kinds are lost ("Determinism").
- A key held under two kinds holds two slots. The prediction world's copy of the local
  player shadowing the replicated one is milestone 4's (decision 5.5).
- Nothing tells the renderer that a world is no longer shown: its kind's slots stay held
  and drawn. The frame clears a kind with a full pass that writes nothing, through a sink of
  its own: `begin` with `full` set, then `end`. For `WorldKind::Client` that frees the
  remote instances too.

### Writers

- `ExtractSink` meets present-api's "What a pass gives the sink" and "What the sink keeps".
  What that contract says the sink holds, it holds on the render side: the slot table holds
  which instances exist, the place, turn and base streams hold each one's previous
  placement, current placement and base, and the ring carries current placements (D157).
- A pass's kind is its `ExtractPass::kind`. `Renderer::sink` may be called any number of
  times; every sink writes the renderer's open region, and each world shown holds its own.
- `begin`, `removed` and `end` leave notes in the region; `write` leaves rows. A note takes
  the room of one row: one for `begin`, one for `end`, one for each removed key, and two
  for a remote batch, its opening and its end.
- Every note and every row a writer leaves carries the region's **open generation**, which
  `open` advances each time it opens a region and which the open word holds beside the
  region's index. The generation is 32 bits and never zero: it repeats after 2^32 - 1 opens,
  over two years at 60 frames a second, and the entries beside the rows start at zero, a
  generation no use has. A pass's notes and rows use the region and generation its `begin`
  read, and a remote batch's those its writer was made under, and neither reads the word
  again.
  `prepare` reads the sealed region's entries below `min(cursor, rows)` and skips any
  entry of another generation. Such an entry is at an index a writer of this use reserved
  and did not fill, because the device refused the write, and that writer counted the row
  as dropped: the index holds what an earlier use of the region left, which is never read
  as this use's. A writer stores a row's shadow entry only once its bytes have reached the
  device.
- `write`, on a sink and on the remote writer:
  - reserves the room of its rows with one atomic addition to the region's cursor, so
    batches written at once take disjoint rows. The cursor is 64 bits and never wraps, so
    a region left open for good, as by a client with no target that does not prepare,
    keeps refusing what does not fit;
  - writes the part of its reservation that lies below `rows` as `StagingRow`s through one
    `Device::write_buffer` call, and leaves each of those rows' key and mesh beside it in
    memory of the host's, which is where `prepare` reads them: the ring itself is never
    read. A reservation that straddles `rows` sends only its part below `rows` to the
    device, and the rest is dropped;
  - waits for nothing, allocates nothing and takes no lock but the device backend's on its
    records (rhi-api, "Threads"), which architecture section 3 permits in a system's jobs
    (D158);
  - never fails. A row that has no room, a row written while no region is open and a row
    the device refuses are dropped and counted, in the `FrameStats::dropped` of the next
    `prepare`, and a pass's also in its kind's `FrameStats::dropped_in`. Each count
    saturates. Extract writes a dropped row again only as present-api says: at its
    settling write, when it changes, or at a full pass, so the frame answers a kind's
    dropped rows with a full pass of its world.
- A `write` or a `removed` on a sink with no pass open is a caller's breach of present-api.
  Its rows are dropped and counted in the total, and its keys are ignored.
- **A lost pass.** A pass whose `begin`, `end` or removed key had no room, or that began
  while no region was open, is lost, and so is its kind for the frame: the next `prepare`
  applies nothing of that kind's passes, frees every slot the kind holds, forgets the
  kind's bases and the tick of its last pass, so that its next `begin` is compared with
  none, as its first was, and reports it (`FrameStats::lost`). Nothing stale is drawn. The
  kind shows nothing until a full pass, which the frame brings about with
  `ExtractState::set_sink`. A lost `Client` kind applies no remote batch either ("Slots"),
  so the remote instances are missing until the next frame's batch.
- **With no region open** there is no region to note a loss in. A pass that begins then,
  and a row written then, are recorded in the renderer-wide record of kinds lost and rows
  dropped: the rows of each kind's passes, and the rows with no kind on their own, whose sum
  is the total. The next `prepare` takes the record with a swap after it has sealed its
  region, and `open` never resets it, so a loss is reported no later than the kind's next
  pass is applied; reported one `prepare` early, it frees the kind until a full pass and
  shows nothing stale. A sealing may take a kind's loss and not yet the rows its pass drops
  after it, which the next takes; it never takes those rows before the loss, since a pass
  marks its loss before it drops a row and the swap takes the rows first and the lost kinds
  last, the kinds' rows added with `Release` and swapped with `Acquire`
  (`models::a_kinds_rows_are_never_taken_before_its_loss` checks the order over every
  interleaving; that the orderings carry it to weak memory, neither loom nor Miri
  checks). No frame's rows dropped by kind exceed its rows dropped: the total is summed as
  it is taken.
- **A sink dropped with a pass open** leaves that pass lost and, where its `begin` took a
  count, gives it back, so the region can still be sealed and the `prepare` that seals it
  sees the loss (`ExtractSink`'s `Drop`; "Concurrency"). Only a pass whose `begin` took a
  count gives one back, by its `end` or by the drop: a pass lost at its `begin` took none.
  A sink passed to `mem::forget` with a pass open never gives its count back, so every
  later `prepare` of the renderer refuses, with `InvalidData`, as it refuses one made while
  a pass is open.
- **A sink outlives its renderer.** A sink holds the ring's shared state and the device.
  What it writes after the renderer's drop is lost: a pass finds no region open, or the
  one the renderer left open, whose buffers the renderer destroyed and the device refuses
  writes to, and no `prepare` reads the counts. The device lives until the last sink is
  dropped (`writers::a_sink_outlives_its_renderer`). `lactose-app`'s `Shown::stop` takes
  the world's sink out and drops it while the render side still lives; the binary then
  drops the render side, the graph before the renderer, and the device's last holder after
  both (`crates/app/README.md`, "Shutdown" and "Recovery").
- **The remote batch takes no count** of the open word: the writer borrows the renderer
  mutably, which keeps `prepare` out already. So a `RemoteWriter` passed to `mem::forget`
  cannot keep the renderer from preparing: its batch has no end note, and a remote batch
  with no end note is left out whole, counted as "Slots" says.
- **A remote batch with no room.** A remote batch whose notes had no room, or that was
  opened while no region was open, is left out whole, counted as "Slots" says: its written
  rows in `remote_rows`, and those that found no room or no region in `dropped`.
  It frees nothing, and the remote instances that hold slots keep the placements they had.
  After a full or a lost `Client` pass in the same frame, which freed them, the remote
  instances are missing until the next frame's batch.
- **The base.** The renderer takes an instance's base lazily, at its first write in a tick,
  as present-api allows, with the count of dropped bases it requires. `prepare` decides it
  on the host for each entry and the scatter carries it out: `ScatterEntry::TAKE_BASE` on
  the first write of an instance in a tick, `ScatterEntry::HAS_BASE` when the instance has
  a base that counts at that tick. Neither is set in the tick of a pass that began at an
  earlier tick than the pass before it for its kind, by the wrapping comparison of ticks,
  nor for an instance new since the tick's first pass. An idle pass that calls nothing
  leaves nothing, and a pass at a new tick with nothing to write leaves its `begin` and
  `end`, which is how the renderer learns the tick (present-api). Lazy and eager agree
  because only a kind's own passes write its instances with base flags: a `Client`
  world's passes write no row, and remote entries take no base (`tests/model.rs`, whose
  model is eager, writes no row in a `Client` pass).
- **Remote rows.** `RemoteWriter::write` takes `InstanceRow`s whose kind is
  `WorldKind::Client`. Their entries carry neither base flag, so the scatter sets both
  placements to the row's whatever `no_interpolate` says. Each remote instance is written
  once a frame; one written twice is a duplicate ("The batch").
- **At once.** Passes of different worlds may be open at once, on different threads, and a
  pass may be open beside the remote batch. Their rows interleave in the region and are told
  apart by what is left beside each row, and the order in which they began changes nothing
  of the table ("Slots"). Two things are the frame's to order: the `Client` world's pass of
  a frame ends before that frame's remote batch begins, and no pass is open during
  `prepare` ("Concurrency"). A frame that overlaps the two has that batch left out
  ("Slots"), and its remote instances wait for the next frame's batch.
- Neither writer has a method that returns a row, a key or a byte, and no call of this crate
  reads the ring on the host.

### Regions

- The ring is `RendererDesc::regions` regions of `RendererDesc::rows` rows each. A region is
  one of: *free*; *open*, between `open` and `prepare`; *sealed*, from `prepare` until the
  frame is ended; *held*, from `submitted(point)` until `point` is reached, or from `torn`
  until the point of the next frame `submitted`.
- At most one region is open and at most one is sealed. `open` opens the free region of the
  lowest index. It learns that a held region's point is reached by `Device::timeline_value`
  and never waits.
- **The ring never overwrites a region a frame in flight reads.** A writer writes the open
  region alone; a region is opened only when free; and a region is free only when no submit
  that was told to the renderer can still read it. With no region free, `open` returns
  `Opened::Wait` with the point of the held region whose frame was submitted longest ago,
  and a writer that runs anyway drops its rows. So the device may hold `regions - 1` frames
  while one more is written.
- **After a torn frame** its region has no point: a submit the torn frame made may still
  read it, and the graph signals the torn frame's point with its next submit (graph,
  "Submission"). The region is held until the next `submitted(point)`, whose point is above
  it. Where every region that is not free is sealed or held that way, `open` returns
  `Opened::Unsubmitted`. With a frame prepared, the caller ends it. With none, every region
  is a torn frame's, and the caller submits a frame with nothing of the renderer's in it (a
  declaration with no pass compiles and signals its point: graph, "Declaring") and calls
  `submitted` with its point, which a `submitted` with no frame prepared gives to those
  regions. No other sequence of calls leaves the renderer without a region for good.
- The point `submitted` is given is one whose reaching means that every submit made before
  it that read a region has completed. A frame point of the graph is one. A cost test with
  no graph signals a point from a submit of its own to the queue its other submits used.
- Each region has, beside its rows, the room for its frame's batch, the frame's draw
  arguments and a camera buffer of its own. A frame's submit reads its own region's and no
  other's, so frame N's camera is what N's submit reads after frame N + 1's latch has
  written another region's.
- A region's rows are one buffer of `rows * 48` bytes, `MemoryClass::Upload` with
  `BufferUsage::DEVICE_ADDRESS`, and that buffer is what the cost tests call the ring. The
  memory type and flags a backend gives it are the backend's choice for that class and
  usage. No call of rhi-api or of this crate reports them: a results file names them from
  the backend its harness links ("How each call is honoured").
- The room for a batch is the largest a frame can need, so `prepare` never leaves an entry
  out for want of it. `instances + 2 * rows` entries bound a batch: one for each row, and
  one free for each slot held when the frame began or given in it. After a torn frame no
  slot is held, and the run that frees every slot index ever given takes the place of the
  first of those ("The batch"). A `BatchRange` names an entry by a `u32`, so
  `Renderer::new` refuses, with `InvalidData`, a description whose bound is past
  `u32::MAX`, before it makes a buffer; the batch's own check that it is below 2^32
  entries is then an assertion that cannot fail.
- **Room.** A region holds `rows` rows and notes together, and drops nothing while every
  pass and batch written between two `prepare`s fits. One pass of each kind of world and a
  remote batch, whose rows together are at most `instances`, fit in `instances + 8` plus
  the keys the passes remove. `RendererDesc::instances` bounds what is drawn, a load that
  replaces a kind's whole key set included, since a full pass frees what it did not write
  before it places what is new ("Slots"). That holds within one kind: a kind applied
  earlier that grows in a frame cannot take the slots a later kind's full pass frees in the
  same frame. Its rows that find none are unplaced and counted (`unplaced_in`), the frame
  answers with a full pass of that kind's world, and the next frame places them. `rows`
  bounds what one frame may change.
- `prepare` is refused (`InvalidData`) when no region is open, while a sink's pass is open,
  and while the frame prepared before it is not ended. It then seals nothing.

### The batch

- `prepare` builds one batch for the frame: for each applied pass or remote batch, in the
  order they are applied ("Slots"), a run of entries, one for each slot the pass touches.
  `ScatterBatch` shows it, and `Renderer::batch` returns it until the next `prepare`.
- Two runs come before those, each only when it has an entry. First, in the first batch
  prepared after `torn`, a `FREE` entry for every slot index the table has ever given
  ("Errors and drops"). Then a `FREE` entry for every slot of a kind lost in the frame, the
  kinds in the order `Server`, `Client`, `Prediction`.
- **A run names each slot once.** The builder resolves it on the host:
  - of two rows of one pass that name one instance, the row later in the region is kept
    and the other is left out and counted (`FrameStats::duplicates`). Extract writes each
    instance once in a pass (present-api), so a duplicate is a writer's breach, and which
    of the two is later follows the writer's batch order and nothing better;
  - a slot freed and given again within one pass has the entry of its new instance and no
    `FREE` entry;
  - every other freed slot has one `FREE` entry.
- The builder then asserts that no slot is named twice in a run, in every build. A breach is
  a panic, which aborts in a binary: two invocations of one dispatch writing one record is
  the hazard decision 5.4 names, and no device reports it.
- A run is one dispatch, or more where it has more entries than
  `min(compute_groups[0], u32::MAX / SCATTER_GROUP) * SCATTER_GROUP` of
  `Capabilities`, computed in `u64`: the product alone overflows `u32` under MoltenVK on the
  M1, which reports 2^30 groups, and at a desktop driver's 2^31 - 1.
  `ScatterBatch::dispatches` lists the dispatches in recording order; none holds a slot
  twice, and a slot named in two dispatches is written by them in that order (rhi-api,
  "States": the dispatches of a compute pass run in recording order, each seeing the writes
  of those before it).
- The order of entries within a dispatch carries no meaning. `ScatterEntry::row` counts from
  the region's first row and depends on how the writers' batches fell; `slot` and `flags` do
  not.
- No call returns a row. A test on a device that runs no shader learns which row an entry
  reads from the rows it wrote itself: the entry's slot has a holder, the holder a key, and
  the test knows the row it wrote for that key. Of rows written from one thread, a later
  `write` call's rows, and a later row of one call, have the higher `ScatterEntry::row`.
- A frame with no entry declares no scatter pass.

### The scatter

- The scatter is one compute pass. A region is several buffers, and the pass declares them
  by buffer: the region's entries buffer `BufferAccess::Read`, the place, turn and base
  streams `BufferAccess::Write`, and the region's rows buffer `BufferAccess::Read` only
  where the batch has an entry that is not `FREE`. For each dispatch it pushes the
  addresses of the three streams, of the region's rows and of the dispatch's first entry,
  and the entry count ("The shader interface"); in a frame whose batch is `FREE` entries alone it pushes
  zero for the rows' address, which no invocation reads. So no frame declares a rows buffer
  no writer has filled, which null refuses (`undefined-read`): a full pass that writes
  nothing, a lost kind and the run after `torn` each make such a batch.
- Each invocation applies `SceneInstance::free` or `SceneInstance::scatter` to the lines
  of its entry's slot, with the entry's flags and the row the entry names. That function is
  the rule; the shader is a transcription of it.
- The scatter is declared only in a frame whose triangle pass also declares the place and
  turn streams, which it does in every frame with a scatter, a frame whose batch leaves
  `SlotTable::extent` at zero included ("The triangle pass"). So the scatter always has a
  graphics-queue dependency, the graph never moves it to the compute queue (graph,
  "Queues"), and no stream changes queue.
- A dynamic slot's positions, rotations, flags and base are written by the scatter alone.
  The host never writes or reads a stream; a test reads one through a copy pass of its own.
- **The streams' import.** `declare` imports each of the three streams in every frame,
  whether a pass of the frame uses it or not, with `last` `BufferState::ShaderRead` on the
  graphics queue. So every frame leaves it there: by its last use, or, where no pass used
  it, by the one transition the graph makes from `initial` (graph, "Imports").
  `renderer-impl` keeps the import unconditional, since the rule that follows rests on it.
  `declare` imports each from `ShaderRead`, an `Exclusive` import in the state and on the
  queue it is in, which needs no `ready` (graph, "Imports"). The renderer's first frame,
  and the first frame declared after `torn`, import them from `Undefined` instead,
  which keeps its bytes on the one queue it is used on (graph, "Submission": a torn
  frame's imports are in no state the graph vouches for). D160 allows it: `initial` is the
  caller's word.
- **What a frame's first pass waits for.** The import from `ShaderRead` narrows nothing as
  the frame is declared. The scatter also imports the region's entries, and its rows
  wherever an entry reads one, from `Undefined`, which rhi-vulkan carries out with a source
  of every command and every memory write, recorded just before the scatter, and a
  barrier's execution scope is not its buffer's. So the scatter waits for every earlier
  command on the graphics queue, the previous frame's fragment shading, attachment writes
  and copies included; a frame with no scatter waits the same way at the triangle pass,
  through the camera's, the vertices', the indices' and the arguments' imports from
  `Undefined`. The cost is that a frame's first pass never overlaps the work before it on
  the queue: one drain of the queue a frame, which no figure here measures. The lever, for
  when the drain is measured to cost, is to narrow those imports: the vertex and index
  buffers from the states their first frame leaves them in, and each region's buffers from
  their `last` state after the region's first use, each with a bit for its first use as the
  streams have `fresh`, so that null's `state` rule holds. `renderer-impl` keeps
  them as they are. The held-frame tests rest on these masks (`tests/device.rs`, `Hold`):
  the `Lag` form on the `Undefined` imports' every-command source, which alone orders the
  scatter and the triangle pass behind the lag's dispatch, an independent pass at the
  graph's head; the `Gate` form on rhi-vulkan's wait on the target's `ready` point at every
  command (`submit.rs`, the `point` closure), which alone keeps the scatter and the camera's
  vertex read behind the release. Adopting the lever, or narrowing that wait, must re-run
  the device round's mutants `open-ignores-point` and `one-camera-buffer` against each form
  alone (`for hold in [Hold::Lag]`, then `Gate`): on a GPU that overlaps independent
  dispatches, the narrowed form would pass both. The `Lag` form also needs the host's work
  for frame 2 not to wait for frame 1, which a plan's depth image made under lavapipe's
  queue lock did: frame 2's plan is compiled before frame 1 ("Where the device tests run").
- **Plans.** The graph keys a plan on the declaration's shape (graph, "Compile and its
  cache"), and a frame's shape changes with whether it scatters, whether its batch reads
  rows, whether it draws and whether it imports the streams from `Undefined`. In
  steady state the declaration alternates three plans: a frame with no tick, a tick with
  rows, and a tick that only despawns. The renderer's first frame, a frame that frees every
  slot, a frame with the table empty and the first frame after `torn` take one each:
  `graph::the_steady_state_alternates_three_plans_and_each_edge_takes_one` sees seven
  plans in sixteen frames with `GraphDesc::plans` at 16. Below three the cache thrashes:
  at two, every frame of the alternation compiles. Each plan owns its transients (graph,
  "Transients"), here the depth image at the target's extent, `Depth32Float`: about
  14.7 MB at 2560x1440 and about 33 MB at 3840x2160 wherever it is not memoryless, as on
  a desktop GPU, and each miss costs a compile and an image's creation. So the caller's
  `GraphDesc::plans` holds the steady state's three beside the plans of its own passes.

### Formats

All little-endian, with no padding but the reserved bytes shown, which are written as zero.
A placement is 40 bytes: the cell as three `i32`, the offset from the cell's centre as three
`f32` in metres, the rotation as four `f32`, `x y z w` (`RenderTransform`, D41). A position
is `cell * 64 + offset` on each axis (`RenderPosition`). How a shader declares each record
so that its offsets are these is "The shader interface", "Records".

| Record | Bytes | Layout |
|---|---|---|
| `StagingRow`, a row of the ring | 48 | placement (0); flags (40): bit 0 `NO_INTERPOLATE`; reserved (44) |
| `ScatterEntry`, an entry of a batch | 12 | slot (0); row (4); flags (8): bit 0 `FREE`, bit 1 `TAKE_BASE`, bit 2 `HAS_BASE` |
| `InstancePlace`, a line of the place stream | 64 | "The scene's shader interface" |
| `InstanceTurn`, a line of the turn stream | 32 | previous rotation (0); current rotation (16) |
| A base, a line of the base stream | 40 | a placement |
| `CameraData`, the camera buffer | 80 | `clip_from_cell`, sixteen `f32`, column-major (0); cell, three `i32` (64); reserved (76) |
| A vertex of the built-in triangle | 12 | position, three `f32` |
| The draw's arguments | 20 | `IndexedIndirectArgs` (rhi-api) |

`StagingRow` is the ring's final format (decision 5.4): the placement extract hands the sink
and the one flag the scatter reads from a row. A later milestone's instance data (mesh,
material, bounds) is keyed by slot and reaches the GPU scene beside the ring, from the slot
table, which already holds each instance's mesh; it adds no field to the row.

### The triangle pass

- One render pass: `view.target` as colour attachment zero with `Load::Clear(shader::CLEAR)`,
  and a transient `Depth32Float` image of `view.extent` cleared to one, compared with
  `Compare::Less` and written. The viewport and the scissor are the whole of `view.extent`,
  which `declare` refuses (`InvalidData`) where a side is zero or above the device's
  `Capabilities::viewport_extent`: a submit would refuse such a viewport (`bounds`), and
  so tear every frame at that extent.
- Where `SlotTable::extent` is above zero the pass declares, by buffer, the place and turn
  streams, the region's camera buffer and the triangle's vertex buffer `BufferAccess::Read`, the
  triangle's index buffer, a buffer of its own, `BufferAccess::Index`, and the region's
  arguments buffer `BufferAccess::Indirect`, and records one `draw_indexed_indirect` of one
  record: three indices, `SlotTable::extent` instances, first instance zero. So
  `SV_VulkanInstanceID` is the slot. No capability beyond rhi-api's required set is used.
- Where `SlotTable::extent` is zero it records no draw, and the pass clears the target and
  the depth alone. It then declares none of those buffers, but for the place and turn
  streams `BufferAccess::Read` in a frame that has a scatter, which keeps the scatter on the
  graphics queue ("The scatter") and reads what that scatter wrote. So no frame before the
  first scatter declares a stream nothing has written, which null refuses
  (`undefined-read`). `extent > 0` means a scatter wrote the held slots' lines in an
  earlier frame that was submitted, or writes them in this one before the draw; after
  `torn` the run that frees every slot index is that scatter.
- For each instance the vertex stage reads the slot's place and turn lines. Without `LIVE`
  it writes
  `(2, 2, 2, 1)` to all three vertices, a position outside the clip volume's `x <= w`
  plane, so clipping alone discards the triangle, with depth clamp or without. Otherwise
  the vertex `v` of `shader::TRIANGLE` is drawn at
  `camera.clip(instance.drawn(fraction, camera.cell).transform.apply(v))`, in the words of
  `SceneInstance::drawn`, `CellTransform::apply` and `CameraData::clip`. The scale is not
  applied: a renderer without a scene tags nothing, so a dynamic line's scale is never
  written. The cells are
  subtracted before anything becomes a float, as `uint` with the result reinterpreted as
  `int`, `int(uint(a) - uint(b))`: that wraps on every target, where a signed `int`
  subtraction that overflows is undefined in MSL, and the wrap is reachable at the world's
  edge, where `RenderPosition` saturates its cell. So a scene and its camera moved
  together by whole cells render the same pixels.
- The fragment stage writes `shader::PALETTE[slot % 7]`, each channel over 255.
- The pass draws every held slot. Culling, meshes and materials are milestone 3's.
- The renderer keeps nothing sized by the target. A resize is a `FrameView` with another
  extent and a target of the caller's: the depth image is a transient of the frame's plan,
  and a new extent compiles a new plan (graph, "Transients").

### The camera and the latch

- `CameraData::orbit` is the one statement of the camera. `latch` reads
  `LatestSample::read` once, inside the call, takes the yaw and the pitch of what it read,
  and writes `CameraData::orbit(pivot, yaw, pitch, boom, projection, extent)` to the frame's
  camera buffer, with `extent` the one the frame was declared with, then flushes it. It
  returns what it wrote.
- The latch writes that one buffer (architecture section 5.3). It waits for no device and
  no signal and gates no submit; its one loop is `LatestSample::read`'s, which retries only
  while a publish is in flight (`lactose-input-host`). The caller makes it between
  `RenderGraph::record` and `RenderGraph::submit` (graph, "A frame, by step"). No recorder
  reads the camera's bytes; shaders reach it through its address.
- The boom is the caller's value, and so is its recheck at the latch (architecture section
  5.3): `latch` checks nothing. `lactose-app-client` reads the newest sample once, casts the
  boom for it and hands the latch a `LatestSample` of its own that holds that sample, so the
  camera is latched with the sample the boom was cast for (D174, the addendum of 22 December
  2026).
- A declared frame is latched once before it is submitted, at the frame's one extent, the
  `FrameView::extent` `declare` stored, so that the aspect ratio is the viewport's.
  `CameraLatch` carries no extent. `latch` refuses (`InvalidData`) a prepared frame that was
  not declared, which has no extent.
- A frame submitted with no latch is the caller's breach. Where its region's camera buffer
  was never written, null refuses the submit (`undefined-read`); otherwise a device draws
  it with the camera an earlier frame latched into that region.

### Pipelines and shaders

- `Renderer::new` makes every pipeline the renderer uses: the scatter's compute pipeline and
  the triangle pass's graphics pipeline, with `Shaders::target` as its colour format,
  `Depth32Float`, `Compare::Less`, depth write on and `Cull::None`. No frame makes one.
- It holds each `CookedShader`'s reflection to the interface before it reaches the device,
  and refuses (`InvalidData`, naming the shader and the field) a wrong stage, a push block of
  another size than "The shader interface" gives (48 bytes for the scatter and 40 for the
  vertex stage; 0 or 40 for the fragment stage, which reads nothing of it), a heap, a constant the
  interface does not name or a missing one, a `CELL_SIZE_CONSTANT` whose `ConstantSlot::ty`
  is not `ConstantType::Float`, an input attachment, or outputs other than
  attachment zero.
- **The scatter's workgroup size is checked.** `CookedShader` carries it as `workgroup` since
  the format's version 2 (rhi-api ask (c), D161; D158's addendum of lane `shader-format`),
  and `renderer-impl`'s `new` refuses (`InvalidData`, naming the shader and the field) a
  scatter whose size is not `(SCATTER_GROUP, 1, 1)`. A scatter cooked at a smaller size
  leaves entries unwritten, and one at a larger size runs invocations past a dispatch's
  groups that the count check stops.
- It sets the vertex stage's constant `CELL_SIZE_CONSTANT` to `RenderPosition::CELL_SIZE`,
  as a `ConstantValue::Float`.
- The renderer takes decoded shaders and opens no file. The pipeline cache is the device's:
  the client binary hands last run's bytes to the backend's constructor and writes
  `Device::pipeline_cache` to its file after `Renderer::new` has returned, when the cache
  holds every pipeline above (rhi-api, "The pipeline cache").
- `RendererDesc::shaders: None` makes no pipeline. `declare` is then refused, and
  everything else stands: the ring, the writers, `prepare`, the slot table and the batch.

### Features

- `Renderer::add_feature` keeps a provider for the renderer's life. `declare` calls each
  provider's `RenderFeature::declare` after the triangle pass, in registration order, with a
  `FeatureView` of the frame's ids. `RenderFeature::label` names the provider in the
  renderer's events and is not required to be unique. In a frame with a G-buffer the
  pass it follows is the geometry pass, and `RenderFeature::geometry` is called for each
  provider before that pass is declared ("Providers in the geometry pass").
- A provider's passes are the graph's as any pass is: kept, ordered and recorded by graph's
  rules. This crate adds two: a provider draws over the target with `Load::Keep`, and it
  does not write the camera buffer or the place, turn and base streams.
- A provider's compute pass that reads the camera buffer shares it with the triangle pass,
  so the graph keeps it on the graphics queue (graph, "Queues"): no buffer of the
  renderer's reaches a second queue through a provider.
- `FeatureView` is not exhaustive. Milestone 3 added `g_buffer`, the G-buffer's five
  targets, which `FeatureView::new` leaves `None` and `FeatureView::with_g_buffer` sets.
- A provider that may name `lactose-renderer` and not `lactose-render-graph` writes against
  module `graph`.
  Its tests record and submit a frame through the module too, by its `RenderGraph` and
  `GraphDesc`, which `terrain-impl` added for `lactose-terrain`'s tests, whose crate the
  tier rule keeps from `lactose-render-graph`.
- `Renderer::feature::<T>()` and `Renderer::feature_mut::<T>()` give the first registered
  provider whose type is `T`, in registration order, and `None` where no provider is of that
  type; a second of one type is declared as any provider is and is never returned.
  `RenderFeature`'s supertraits are `Any + Send + Sync`, so a provider is a value of a `'static`
  type. They are how the binary that registered a provider calls what the provider adds to the
  trait (D184): the renderer owns the provider and its caller keeps no reference to it, so
  nothing is shared between the two. The renderer itself calls `label`, `geometry` and `declare`
  and nothing else of a provider's: it forwards no region's arrival or release and no frame's
  `submitted` or `torn`, and a provider that needs one is told by its caller, as
  `lactose-terrain` is (`crates/terrain/README.md`, "What the client calls").

### Concurrency

| Call | Thread | Borrow |
|---|---|---|
| `ExtractSink::{begin, removed, end}` | The worker that runs extract's system | `&mut` sink |
| `ExtractSink::write` | Extract's forked jobs, several at once | `&` sink |
| `RemoteWriter::write` | The presentation schedule's jobs, several at once | `&` writer, which borrows the renderer mutably |
| `open`, `prepare`, `latch`, `submitted`, `torn`, `remote`, `add_feature`, `feature_mut` | The render side's job, one at a time | `&mut Renderer` |
| `feature` | Any holder of `&Renderer`, a declared frame's recorders running or not | `&Renderer`; the provider is read through `&T`, and is `Sync` |
| `declare`, and the recorders it adds | The declaring job; the graph's recording jobs, several at once | `&'f Renderer`; `declare` stores the declared word |

- **What is shared across threads** is `staging::Staging`, between every sink and the
  renderer: the word that says which region is open, under which open generation, and how
  many passes are open on it; each region's 64-bit cursor and counts; the key, mesh, pass
  and generation left beside each row; and the renderer-wide record of kinds lost and rows
  dropped while no region is open. Every such field is an atomic: a `StableKey` and an
  `AssetRef` go into words and back through `lactose-core`'s and `lactose-asset-api`'s
  public conversions, so the crate needs no cell and no `unsafe`. It has no `Mutex`,
  `RwLock`, condition variable or channel, and adds none: architecture section 3 permits
  none here.
- **The open word** is one `AtomicU64`: the open generation in the high 32 bits, the open
  region's index in the next 16, all ones while no region is open, so `Renderer::new`
  refuses more than 65,535 regions, and the count of open passes in the low 16. A `begin`
  that would take the count past 65,535 is lost and takes no count, so no give-back would
  carry a lost mark of the region's to the sealing: its lost mark goes in the
  renderer-wide record, as a pass's that began with no region open does, which the sealing
  cannot miss and `open` cannot reset. The generation is never zero, and the
  entries beside the rows start at zero, so no entry a use did not write matches it
  ("Writers"). Only a pass whose `begin` took a count gives one back, by its `end` or by
  its sink's drop, so a give-back never borrows from the index or the generation.
- **The declared word.** Outside `Staging` the renderer holds one more `AtomicU64`: the
  prepared frame's declared extent, `width << 32 | height`, zero while the frame is not
  declared, which `declare`'s refusal of a zero side leaves free to mean that. So the word
  is both the extent `latch` reads and the mark that the frame is declared. `declare`
  checks its arguments, then stores the extent with one compare-exchange from zero, and
  only then adds its passes: of two `declare` calls on one `&Renderer` exactly one
  succeeds, and one refused leaves the word as it was. `Relaxed` is enough: `latch`,
  `prepare`, `submitted` and `torn` reach the word through `&mut self`, which orders them
  after every `declare`, and `prepare` clears it.
- **The orderings.** `open`'s store of the open word is `Release`, so a `begin` that reads
  the new region also reads its cursor and counts reset, and every read the previous
  `prepare` made of that region, of its notes and its rows' shadow entries, comes before
  the new use's writes to it. A `begin`'s compare-exchange of the word, which adds its
  pass to the count, is `Acquire` on success and `Relaxed` on failure. A pass's `end`
  gives back its count with a `Release` subtraction, after its notes and its rows' shadow
  entries are stored, and a sink dropped with a pass open gives back its count with the
  same `Release` subtraction, after the pass's lost mark. Every change of the word between
  `open`'s store and the sealing is a read-modify-write, a `begin`'s compare-exchange or a
  give-back's subtraction, and never a plain store: the sealing reads only the word's last
  value, and it reads every give-back's release through that chain. The sealing's
  compare-exchange, which succeeds only at a count of zero, is `Acquire`, so `prepare` then
  reads every note, shadow entry and lost mark of every pass that ended or was dropped. A
  reservation is a `Relaxed` addition to the region's cursor: what makes a pass's rows
  visible to `prepare` is its `end`'s release, not the reservation. A row or a pass
  recorded while no region is open goes to the renderer-wide record, which `prepare` takes
  with swaps after the sealing's acquire, the lost kinds last. A pass's lost mark is a
  `Relaxed` bit set made before its rows' additions, a kind's `Release` and the rows with
  no kind `Relaxed`; the swap of a kind's rows is `Acquire`, so the swap of the lost kinds
  after it sees every loss marked before the rows it took ("Writers").
  The remote batch's writes are ordered by the mutable borrow its writer holds, which ends
  before `prepare` is called.
- **The only locks a call of this crate takes** are the device backend's, inside
  `Device::write_buffer`, `flush_buffer` and `timeline_value`: the lock on its records and
  the lock on a handle's entry, which rhi-api names ("Threads") and section 3 permits on
  the per-frame path, systems' jobs included (D158). Neither is held while the bytes of a
  write are copied: section 3 holds them to no code the caller supplies.
- **The ownership rule.** A region's rows and notes are written while it is open and read,
  by `prepare`, after it is sealed. A pass's `begin` and `prepare`'s sealing change one
  atomic word, so they cannot both succeed: a `prepare` made while a pass is open is
  refused, and a pass that begins after the sealing finds no region open and is lost. The
  remote batch cannot be open during `prepare`: its writer borrows the renderer. The
  generation in the word also means that a `begin` whose load read one use of a region
  cannot succeed on a later use of it, sealed and opened again between its load and its
  compare-exchange.
- A `write` that is still running when its pass's `end` returns is not possible: extract
  joins its jobs before it calls `end` (present-api).
- A recorder captures handles and counts by value and reads the renderer through `&`. It
  blocks on nothing (graph, "Recording").
- Nothing here waits. `Device::wait_timeline` is called by the frame, on `Opened::Wait`,
  and the renderer's drop waits for nothing.

### Determinism

- The crate is outside the determinism boundary and writes nothing a world hashes: with the
  render side attached or not, a world's hashes are the same (criterion 3c).
- The slot table and each entry's `slot` and `flags` are a function of the passes applied,
  each as its kind, its tick, its fullness, its set of removed keys and its set of rows.
  They do not depend on the chunk layout, the worker count, the order or the split of
  `write` batches, or a hash map's iteration order. New instances take slots in ascending
  key order, by `StableKey`'s ordering.
- That holds across kinds whichever pass began first: `prepare` applies the passes kind by
  kind ("Slots"), and a renderer shows at most one world of each kind.
- Three things do depend on how batches fell, and each is counted: which rows are dropped
  when a region has no room, which kind is lost when a region has no room (the pass whose
  note did not fit, `FrameStats::lost`), and which of two duplicate rows is kept.

### Errors and drops

- A refused call (`InvalidData`) changes nothing. A device's error from `prepare` or `latch`
  leaves the frame prepared and not submittable: the caller ends it with `torn`. So does an
  error from the caller's compile, record or submit of a frame the renderer declared into.
- **`torn`.** Graph's rule after a failed submit is to rely on no buffer's bytes. Of the
  renderer's buffers a submit writes the three streams alone without a scene; with one,
  also what its arrivals copy into, which "A torn frame carries nothing" gives back, the
  cull's outputs, which each frame writes whole, and the pre-pass's output, whose ranges
  are held by slots. Every other is written by the host and read by a submit, so a torn
  frame cannot have changed it. `torn` therefore gives up the streams and nothing else: it
  frees every slot, and with them every range of the pre-pass's output, so no later frame
  reads a byte a torn frame wrote there: an instance is drawn again only after a palette
  skinned for it writes its new range. It forgets every base and the tick of every kind's
  last pass, and empties the batch, and the next frame declared imports the streams from
  `Undefined` ("The scatter"). The renderer keeps no placement on the host, so the
  instances return only as extract and the remote upload write them again, each as a new
  instance.
- **No record a torn frame left is drawn.** A record is drawn when its slot index is below
  `SlotTable::extent` and it has `LIVE`. The first batch prepared after `torn` begins with a
  run that frees every slot index the table has ever given, and its later runs write the
  slots given since. A record at an index no slot was ever given is below no extent: slots
  are given lowest first. If that frame is torn as well, the next one's batch begins the
  same way.
- A frame prepared and then ended by `submitted` without a `declare`, on a renderer made
  with shaders, never ran its batch, and is ended as `torn` ends it, but that its region is
  free at the point given.
- `Renderer`'s drop waits for nothing and destroys its buffers and pipelines. It is dropped
  after the `RenderGraph` whose frames used its buffers, off the frame-critical workers; the
  graph's drop has by then waited for every submit it made, a torn frame's among them
  (graph, "Errors and drops"), so no wait of its own is needed, and the graph's timeline,
  which the last frame's point is on, is destroyed by then. A destroy the device refuses
  because a submit is still pending (rhi-api, "Handles and lifetimes"), as after a drop in
  another order or while the thread unwinds a panic, is logged under `cheddar` and the
  object is leaked.
- Two lifetime paths are reached by no test, and neither matters at milestone 2. A torn
  frame's region is held until the next `submitted`'s point; were it freed at once, no
  submit would read it, since a renderer's frame is one submit and on one queue a torn
  frame made none: it matters only with a provider's pass on another queue, which
  milestone 2 has none of. A drop before the graph's would destroy under a pending submit,
  which the device refuses: the drop logs a leak, never a use after free.
- A sink dropped with a pass open leaves that pass lost and gives back its count
  ("Writers").

### The scene

**Status: built** where `scene-impl` holds the rule, as is every section from here to "The
scene's errors", and so is each rule `cull`, `recovery` and `skin` hold. Each rule names the
lane whose test holds it; "The scene's proof" lists them.

- A renderer has a GPU scene where `Renderer::with_scene` made it. One made by
  `Renderer::new` has none: `admit`, `palette` and `set_range` return `Unsupported`,
  `release` returns `NotFound`, `region`, `cull_report` and `cull_buffers` return `None`,
  `regions` yields nothing, `scene_stats` is all zero, and `memory` reports the dynamic
  slots and the classes with every other pool at a capacity of zero.
- **Slots.** With `D` for `RendererDesc::instances` and `S` for
  `SceneDesc::static_instances`, the slots `[0, D)` are the dynamic ones, held and freed by
  "Slots" as before, and `[D, D + S)` are the static ones, held in runs by regions. A slot
  is an index and never a key: the dynamic ones are found by `(WorldKind, StableKey)`, the
  static ones by `(RegionId, index in the block)`.
- **Streams.** Three buffers have a line for a slot: the place stream, `D + S` lines of
  `InstancePlace`; the turn stream, `D + S` lines of `InstanceTurn`; and the base stream, `D`
  placements. The cull reads the place stream alone of the three, so one 64-byte line for
  an instance (decision 5.7); the vertex stage reads the place and turn lines; the scatter
  alone reads and writes the base.
- **A dynamic slot's line.** The scatter writes its positions, rotations and flags, by
  `SceneInstance::scatter` and `SceneInstance::free`, which are milestone 2's
  `InstanceRecord::scatter` and `free` over the split record ("The swap"). Its mesh, skin and scale
  are written by a tag: `prepare` adds a `TagEntry` for a slot whose instance is new, whose
  mesh changed, became resident or stopped being, or whose skin was given or taken, and
  for no other slot, and the tag dispatches run after the frame's placements.
  - The mesh is the index of the `MeshRecord` of the resident mesh whose `AssetId` is the
    slot holder's (`SlotHolder::mesh`), or `InstancePlace::NO_MESH` where none is. A mesh
    is resident from the `prepare` whose frame carries its last byte until the `release`
    that frees it.
  - The scale is one. No row carries a scale, and a material is the cluster's, not the
    instance's: an instance has no material override at milestone 3 ("Of the scene").
  - The skin is `InstancePlace::NO_SKIN` but for a skinned instance ("Skinning").
  - A frame in which a mesh became resident or stopped being walks the held dynamic slots
    once, however many meshes did, and counts one in `SceneStats::retags`. No other frame
    does anything in proportion to the slots held.
  - `SceneStats::unresolved` counts the held dynamic slots tagged `NO_MESH`.
- **A static slot's line** is written once, by the arrival that carries it, as
  `SceneInstance::of_static` gives it, and its flags are cleared by the vacate that follows
  its region's `release`. Nothing else writes it: a static instance never passes through
  a world, extract, the ring, `prepare`'s resolution of rows or the scatter's placements
  (architecture section 5.3; decision 5.7).
- **What is drawn.** A line without `InstancePlace::LIVE` is drawn by nothing. Every
  line's flags are defined from the renderer's first frame on ("A frame with a scene");
  the other bytes of a line that was never `LIVE` are undefined and read by nothing. A
  `LIVE` line's mesh is `NO_MESH` or the index of a record a carried arrival wrote, and
  the cull passes over the first.
- **Where it is drawn.** `SceneInstance::drawn` is the rule: the origin at
  `InstancePlace::centre(fraction, cell)`, the rotation `InstanceTurn::drawn(fraction)`,
  the scale. `DrawnInstance::apply` moves a vertex: scaled, then turned, then placed. The
  centre is relative to the camera's cell, as `RenderPosition::relative_to` gives it, so
  an instance 2^20 cells from the origin and one at the origin draw the same pixels under
  a camera in the same cell as each (the plan's "Delivered"; `scene-impl`).

### The swap

**Status: done (`scene-impl`'s first commit).** Milestone 2's `InstanceRecord`, its buffer
and its two shaders stood beside the scene's records in `scene-design`'s branch, so that
main's tests passed at that merge; replacing the record there would have put `todo!()`
under every test of the scatter. The swap made, in one change, for every renderer, with a
scene or without:

- `InstanceRecord` and its re-export are gone. `SceneInstance` holds its rule: `scatter`
  and `free` are the three steps and the free of "The scatter", with the positions in the
  place line, the rotations in the turn line and the base in the base stream;
  `SceneInstance::drawn` is `InstanceRecord::drawn`, with the scale beside it.
- `DeclaredFrame::instances` is gone, and `DeclaredFrame::places`, `DeclaredFrame::turns`
  and `DeclaredFrame::bases`, a `BufferId` each, take its place.
- `shader::SCATTER_PUSH_BYTES` is 48: the addresses of the place stream (0), the turn
  stream (8), the base stream (16), the rows (24) and the entries (32), the entry count
  (40) and four bytes of zero (44).
- `shader::TRIANGLE_PUSH_BYTES` is 40: the addresses of the place stream (0), the turn
  stream (8), the camera (16) and the triangle's vertices (24), the fraction (32) and four
  bytes of zero (36).
- Both shaders changed with them.
- A renderer without a scene has `S` of zero, tags nothing and vacates nothing, and its
  frames are milestone 2's over the three streams. Its camera buffer stays
  `CameraData::BYTES` long; a renderer with a scene's is `ViewData::BYTES`.

Every rule of "The scatter" and "The triangle pass" reads over the three streams with no
other change, and the tests that held `InstanceRecord` hold `SceneInstance`. They compare
what the scatter writes, the flags, the placements and the base: a dynamic line's mesh,
skin and scale are a tag's, which a renderer without a scene never writes.

### Cooked kinds

This crate declares the four kinds: `lactose-present-api` cannot name the runtime mesh
type and gives it to the renderer (D157), and `tools/cook` and a client binary are leaf
crates that name it here. A row's `AssetRef<MeshAsset>` and a `Mesh` are one asset where
their `AssetId`s are equal.

| Kind | `Asset::KIND` | `FORMAT_VERSION` | Dependencies | Golden bytes |
|---|---|---|---|---|
| `Mesh` | `render::mesh` | 1 | its materials, as a set | `cook-mesh` |
| `Material` | `render::material` | 1 | its textures, as a set | `cook-mesh` |
| `Texture` | `render::texture` | 1 | none | `cook-mesh` |
| `StaticBlock` | `render::static_block` | 1 | its meshes | `cook-region` |

- **One byte string.** A value that passes `validate` has one encoding, `decode(encode(v))`
  is `v`, and `encode(decode(b))` is `b`. Every number is little-endian, nothing is
  padded, and nothing is stored that the order implies.
- **The version rule.** The first four bytes of each kind are its `FORMAT_VERSION`. Any
  change to a kind's bytes, or to what a byte means, raises that kind's version alone,
  and `decode` answers bytes of another version with `VersionMismatch`. The golden bytes
  are one module of the `integration` binary for each kind (D150), which fails where the
  bytes change and the version does not.
- **Dependencies.** A loader is given the dependencies in ascending order
  (`lactose-asset-api`) and holds them to the value's own: `InvalidData` where they
  differ. The cycle check is the store's and the cook's; these kinds cannot make one,
  since a block names meshes, a mesh materials, a material textures and a texture
  nothing.
- **`decode`** returns `InvalidData` for bytes shorter or longer than their header's
  counts say, and for a value `validate` refuses.

**`Mesh`.** A header of 36 bytes: the version, the radius as an `f32`, the bone count, then
six counts, of levels, parts, clusters, materials, vertices and triangles. Then each
level, 8 bytes (switch, parts); each part, 8 (pipeline index, clusters); each cluster, 12
(vertices, triangles, material); each material's id, 8; each vertex, 32, as `Vertex`; each
triangle, 3, a local index a byte; and, where the bone count is not zero, each skin
vertex, 8. `validate` refuses, with `InvalidData` naming the field:

- a radius that is not finite, not above zero or above `Mesh::RADIUS_MAX`, and a vertex
  whose position lies outside it: `x*x + y*y + z*z > radius*radius` in 64-bit floats;
- more bones than `Mesh::BONES_MAX`;
- no level, more than `Mesh::LEVELS_MAX`, a level with no part, levels whose parts do not
  sum to the parts given, and a switch that is not finite, is below zero, is above
  `MeshLevel::SWITCH_MAX`, or is not less than the level before's;
- a part with no cluster, parts whose clusters do not sum to the clusters given, a level
  whose parts are not in strictly ascending pipeline order, and a part whose
  `Pipeline::SKINNED` bit is not set exactly where the mesh has bones;
- a cluster with fewer than three vertices or more than `shader::CLUSTER_VERTICES`, with
  no triangle or more than `shader::CLUSTER_TRIANGLES`, or naming a material the mesh
  does not list; clusters whose vertices do not sum to the vertices given, or whose
  triangles to a third of the indices;
- no material, a material that is `AssetId::NONE`, two equal, and one no cluster names;
- a vertex with a component that is not finite, and a local index at or above its
  cluster's vertex count;
- a skin stream that is not empty for a mesh with no bones or not as long as the vertices
  for one with bones; weights that do not sum to 255; a joint at or above the bone count;
  and an influence of weight zero that names another bone than zero;
- a count beyond 32 bits.

A mesh's levels are authored: the cook makes none (decision 5.8). The cook clusters, and
orders the vertices so that no cluster shares one with another; vertex reuse is within a
cluster.

**`Material`.** 108 bytes: the version, the surface, twelve `f32` (the base colour's four,
the emissive colour's three, the alpha cut-off, the metallic factor, the roughness
factor, the normal scale, the occlusion strength), then for each `TextureUse` in order
the texture's id as a `u64`, zero for none, and five bytes: the magnify, minify and mip
filters, 0 for `Nearest` and 1 for `Linear`, and the two address modes, 0 for `Repeat` and
1 for `ClampToEdge`; all five zero where the use has no texture. `validate` refuses a
factor that is not finite; a base colour, alpha cut-off, metallic factor, roughness
factor or occlusion strength outside zero to one; an emissive colour below zero; and a
texture present with the id `AssetId::NONE`. A surface other than zero is valid bytes and
is `admit`'s to refuse.

**`Texture`.** A header of 20 bytes: the version, the format (0 `Rgba8Unorm`, 1
`Rgba8Srgb`), the width, the height and the mip count. Then the texels, `Texture::bytes`
of them. `Texture::bytes` is defined for any header: a count past `u64::MAX` saturates to
`u64::MAX`, which no texels match, so a header of any sides is refused by its length
without an overflow. `validate` refuses a side of zero or above `Texture::SIDE_MAX`, no mip or more
than the full chain's count, `floor(log2(max(width, height))) + 1`, and texels of
another length. Block-compressed formats are milestone 5's (D170).

**`StaticBlock`.** A header of 12 bytes: the version, the mesh count and the instance
count. Then each mesh's id, 8; then each instance, 48: its `RenderTransform` (the cell as
three `i32`, the offset as three `f32`, the rotation as four) and then its mesh index and
its scale. `validate` refuses meshes that are not in strictly ascending id order, one
that is `AssetId::NONE`, one no instance names, an instance naming a mesh the block does
not list, a scale that is not finite, not above zero or above
`StaticInstance::SCALE_MAX`, an offset that is not finite or lies outside
`[-CELL_SIZE / 2, CELL_SIZE / 2]` on an axis, and a rotation whose squared length, in
64-bit floats, is more than one part in a thousand from one. A block with no instance
and no mesh is valid, and takes no slot.

- Two cooks of one region's source give equal bytes: the meshes are in id order and the
  instances in the source's order, and `cook-region` holds a block made by a test-side
  builder to the cooked one byte for byte.
- A block's instances are placed by the cook (`RenderTransform::from_sim`), so the
  renderer converts nothing at arrival.

### Pools and tables

Everything has a capacity given once, in `SceneDesc`, and nothing grows (decision 5.14).

| Buffer or pool | Holds | An asset takes | `Pool` |
|---|---|---|---|
| The mesh table | `MeshRecord`, `LevelRecord` and `PartRecord`, 16 bytes each | A mesh: its record, then its levels' finest first, then its parts' in level order; `1 + levels + parts` consecutive records | `MeshRecords` |
| The cluster table | `ClusterRecord` | A mesh: its clusters, consecutive, in the cooked order, so a part's and a level's are consecutive | `Clusters` |
| The vertex pool | `Vertex`, and after the last `shader::CLUSTER_VERTICES` vertices no mesh holds | A mesh: its vertices, consecutive, in the cooked order | `Vertices` |
| The index pool | Local indices, a byte each | A mesh: three for each triangle, in the cooked order, rounded up to four bytes | `IndexBytes` |
| The skin pool | `SkinVertex` | A mesh with bones: one for each vertex, in the vertices' order | `SkinVertices` |
| The material table | `MaterialRecord` | A material: one record | `Materials` |
| The heap's texture slots and the images | One image for a slot | A texture: one slot, and `Texture::bytes` of the texel budget | `Textures`, `TextureBytes` |
| The device's sampler table | | A sampler description no material of the scene has used: one entry, kept until the renderer is dropped | `Samplers` |
| The place and turn streams' static lines | | A block: one run of as many slots as it has instances | `StaticSlots` |
| The pre-pass's output | `Vertex`, and after the last the same guard as the vertex pool | A skinned instance: its mesh's vertex count, while it holds a skin | `SkinnedVertices` |

- **A capacity of zero is four bytes.** The mesh table, the cluster table, the index
  pool, the skin pool and the material table are each their capacity's bytes, and at
  least four, as the entry table is padded by an entry: so each is a buffer at any
  capacity, and the first frame's seed, four bytes at offset zero, lies within it. The
  four bytes of a capacity of zero are no asset's, and the pool's capacity stays zero.
  `skin_vertices` of zero is the scene with no bones, and is not refused; nor is zero
  for any of the others, whose pool then refuses every asset that needs it.
- **Copy sources.** Each table and the skinned stream is also a copy source, for a
  caller's readback; the renderer copies from none.
- **Allocation.** Each pool gives the lowest range that fits, first fit, and frees a range
  whole. A mesh has one range in each pool it uses and a block one run, so what does not
  fit contiguously is refused though the free bytes would sum to it; `PoolUse::refused`
  counts it and `scene-impl` measures how a cycle of regions fragments each pool.
- **One function.** Within one `admit` the assets new to the scene are placed kind by
  kind, textures, then materials, then meshes, then the block, each kind in ascending
  `AssetId` order, whatever the slice's order. So every range, record index and run is a
  function of the sequence of `admit` and `release` calls and their sets, and for
  `Textures` and `TextureBytes` also of which frames had completed; of nothing else: not
  of a map's order, an address, or a thread. A released texture's slot and bytes come
  free at an `open` after its frames complete ("Arrival and departure"), so an `admit`
  near either pool's capacity may be refused for the same calls on a device that lags,
  and a refusal takes nothing: every range, record index, run, material word and
  sampler index after it may then differ. The renderer is outside the determinism
  boundary, and nothing of the simulation reads them.
- **Shared assets.** An asset is in the scene once, however many regions hold it, and
  leaves with the last. An arrival that names an asset the scene holds at another
  `AssetVersion` is refused (`VersionMismatch`): the stream releases the regions that
  hold the old one first.
- **Records are written with their final bases.** A mesh's records hold indices into the
  tables and pools as allocated, so no stage adds a base but the cull's for a skinned
  instance ("Skinning"), and a record never changes once carried.
- **The 32-bit check** (decision 5.6). `admit` refuses a mesh where the slots that can name
  it, times the triangles of its largest level, times three, is `2^32` or more
  (`Unsupported`, its message the mesh's ID, its triangles and the most it may hold in this
  scene), so no counter of the cull can wrap whatever is drawn. The slots are `D`
  for a mesh with bones, which no block names, and `D + S` for any other. A pipeline's
  counters are its own, and `SKINNED` is set on every part of a mesh with bones and on no
  other's, so no pipeline adds both kinds. Two counters do: the instances', at most `D + S`,
  a `u32`; and the entries', in clusters of a triangle or more, of which each kind may fill
  a third and so both two thirds. That bound rests on the factor of three.
- **Defaults.** `with_scene` takes the first two texture slots, `HeapLayout::texture_first`
  and the next, for two images of one `Rgba8Unorm` texel each: white, `255 255 255 255`,
  and the flat normal, `128 128 255 255`. It makes one sampler, nearest and repeating.
  A material's word for a use it has no texture for names the white texture, or the
  flat normal for `TextureUse::Normal`, with that sampler. The two count in `Textures` and
  their eight bytes in `TextureBytes`. Their texels are the scene's first arrival, queued
  by `with_scene` and carried as any texture's, ahead of every region's.
- **The lights' pool is `GBufferDesc`'s.** `Pool::Lights`, the sixteenth and the last of
  `Pool::ALL`, is `GBufferDesc::lights`, in lights: a capacity given once, as the others
  are. No asset takes of it and `admit` never names it. A renderer made without the
  lighting, by `new`, `with_scene` or `with_g_buffer`, reports the pool with every count
  zero ("Lights").

### Arrival and departure

- **`admit` reserves; frames carry.** `admit` checks the whole set, reserves every range it
  needs in every pool, makes an image for each texture new to the scene and a sampler for
  each description new to it, keeps the handle of each asset it queues, and returns. It
  writes no buffer and waits for nothing; its time is in proportion to the tables of the
  assets new to the scene and to the block's instance count, and to the vertices, indices
  and skin of each mesh new to the scene, which it validates; never to the texels. An
  asset the scene holds at its version was validated when it came, and a version is
  immutable, so `admit` does not validate it again.
  `Admission::bytes` is what it queued: the records, the three streams and the texels of
  each asset new to the scene, and 96 bytes for each instance of the block. An asset the
  scene already holds queues nothing again: its bytes are queued once, in the arrival
  that brought it.
- **A refusal is whole.** After an error from `admit` every pool, table and count of
  regions is as it was, but for `SceneStats::refused`, each failing pool's `refused`, and
  a sampler the call had made, which stays in the device's table: a sampler is a function
  of its description, at most 32 exist, and `destroy_sampler` cannot run while a submit is
  pending (rhi-api, "The heap and the sampler table").
- **The order carried.** Each `prepare` packs up to `SceneDesc::arrival_bytes` into the
  open region's arrival buffer, from the oldest arrival not yet carried, and within an
  arrival in the order placed: textures, materials, meshes, the block. It never passes
  over an item to carry a later one.
  - A texture is carried whole, every mip in one `copy_buffer_to_image`, in a frame with
    room for it and a free lane of its mip count; where the frame has neither, the frame
    carries nothing further. `admit` refuses a texture of more bytes than
    `arrival_bytes` (`Unsupported`).
  - A record, a vertex, a skin vertex and four index bytes are each carried whole; a
    table or a stream may be split between frames at any of them.
  - The largest unit carried whole but a texture is a block's instance, 96 bytes,
    `SceneDesc::LARGEST_WHOLE_UNIT`; `with_scene` refuses an `arrival_bytes` below it,
    which could never carry one.
  - A block's instance is carried whole, its turn line and its place line in one frame,
    so that no line is `LIVE` beside a rotation that was not written.
  - `prepare`'s cost for arrivals is a copy of at most `arrival_bytes`, whatever is
    queued; `scene-impl` measures it as steering.
- **Nothing is drawn half-arrived.** The order makes it so, with no flag of its own: a
  material is carried after its textures, a mesh after its materials, and a block after
  the meshes it names; a dynamic slot is tagged with a mesh in the frame that carries the
  mesh's last byte and no earlier; and the frame's arrivals come before its cull. So no
  stage reads a record, a vertex, an index or a slot's image that a submitted frame has
  not written.
- **A torn frame carries nothing.** What it packed is the next prepared frame's again,
  and `SceneStats::carried` and `RegionStatus::pending` move only at `submitted`.
- **Handles.** The handle of a queued asset is dropped at the `submitted` of the frame
  that carried its last byte, and not before, so at a region's `pending` of zero the
  renderer holds no handle that counted in it.
- **Pending.** A region's `pending` counts the bytes not yet carried of its arrival's
  items, and of each shared asset's rest it took at an older region's `release` (below).
  So at zero every asset its arrival queued is on the device, and its static instances
  are drawn. An asset it shares with an older region still held is that region's to
  count: it is on the device once that region's `pending` is zero as well. So a region
  whose assets an older region still carries may read zero at once, and its `pending`
  grows if that region is released first. Zero means nothing this region queued is
  still to come, not that every asset it names is on the device.
- **A texture's heap slot** is written at the `prepare` of the first frame prepared to
  carry the texture, before any pass of that frame begins (rhi-api's `heap-layout`), and
  the frame declares the image from `Undefined` to `SampledRead`. From then on the slot
  is listed by each pass that samples materials and the image is declared by no frame
  (graph, "What a pass reaches").
- **`release`** frees the region's run and, for each asset no other region holds, its
  ranges, at once: the next `admit` may take them. What the region's arrival had yet to
  carry of an asset no other region holds is dropped, with the block's lines. The rest of
  a shared asset stays in its place in the queue, with its handle, and counts in the
  pending of the oldest region that holds it, by the order of their `admit`s; that
  region's `pending` grows by it at the `release`. The frame prepared next vacates the run
  and tags `NO_MESH` every dynamic slot whose mesh left.
- **Why a freed buffer range may be taken at once** (hazard 10). This is of the tables,
  the pools and the static slots, all buffers; a texture's slot and image are not taken
  at once (below). Every frame of the renderer is submitted to one queue in order, and a
  frame's vacates, tags and arrival copies are commands of that frame. A frame already
  submitted reads the old bytes before the next frame's commands overwrite them, and the
  frame that overwrites them has cleared, before its cull, every line that named them.
- **A texture leaves later.** Its slot is cleared, its image destroyed and its slot and
  bytes freed at the first `open` after every frame that listed the slot has reached its
  point, since the device refuses a slot's write while a pending pass declares it
  (`uuwp-used`). Until then they count as used, and an arrival of the same texture takes
  another slot and another image.
- **Back at its count.** After a region's `release`, every pool but `Textures` and
  `TextureBytes` reports the `used` it had before the region's `admit`; those two do from
  the `open` that follows the completion of the last frame that drew the region
  (`scene-impl`).
- **When they are called.** `admit` and `release` take `&mut Renderer` and may be called
  wherever `prepare` could be, and between a frame's `prepare` and its `submitted` or
  `torn`. Each takes
  effect at the next `prepare` and changes nothing a frame already prepared reads or
  carries.
- **Regions are the stream's.** The renderer keeps no interest set and asks for nothing:
  it holds what `admit` gave it until `release`. A region may be admitted before or after
  the dynamic instances that stand in it; neither waits for the other.

### The cull

Stage one of architecture section 12.4, per instance. `ViewData::cull` is the rule and the
shader is a transcription of it (`cull`; the reference of decision 5.5 is written from
the README and this function's doc, in 64-bit floats, by the test).

- **What it reads.** For a slot: its 64-byte place line. For a line that is `LIVE` with a
  mesh: the mesh's `MeshRecord`, then its `LevelRecord`s until one is chosen, then that
  level's `PartRecord`s and, to write entries, its `ClusterRecord`s. The turn stream, the
  base stream, the vertices and the materials it never reads.
- **Which slots.** The dynamic slots below `SlotTable::extent` and the static slots below
  the end of the highest run held, in dispatches of `shader::CULL_GROUP` slots a group,
  each split so that none exceeds `Capabilities::compute_groups`. An invocation whose slot
  is at or past its dispatch's count does nothing.
- **What is passed over** before the rule: a line without `LIVE`; one whose mesh is
  `NO_MESH`; and one whose mesh has `MeshRecord::SKINNED` and whose skin is `NO_SKIN`.
- **The rule**, in 32-bit floats, each operation rounded once, sums left to right:
  1. `c = place.centre(fraction, view.camera.cell)`, the centre the vertex stage draws
     about, and `r = mesh.radius * place.scale`.
  2. `t = c - view.eye`, `d2 = dot(t, t)`. Where `d2 > range * range` the instance is not
     drawn. The distance cull is of the origin, not of the bound.
  3. For each of the six planes, where `dot(n, c) + d < -r` the instance is not drawn:
     its sphere is wholly outside.
  4. `s = r * view.lod_scale`. The level drawn is the first, finest first, with `s * s
     >= switch * switch * d2`; with none, the instance is not drawn.
- **Level of detail is by projected size.** `s / sqrt(d2)` is the radius over the
  distance, times `1 / tan(fov_y / 2)`: the fraction of half the view's height the
  bound's radius covers at the instance's distance. A level's `switch` is the least such
  size it is drawn at. The rule compares squares, so it has no division and no square
  root; an instance at the eye, `d2` of zero, is drawn at its finest level. The size
  does not depend on the view's extent in pixels, so one scene's switches hold at every
  resolution, and `scene-gen` states a threshold in pixels by dividing by half the
  height it has in mind.
- **Every product is finite.** `validate` bounds a mesh's radius at `Mesh::RADIUS_MAX`,
  `2^20`, and a static instance's scale at `StaticInstance::SCALE_MAX`, `2^10`, and a
  dynamic instance's scale is one. With a view of finite numbers whose eye is within
  `2^38` metres of its cell and whose `lod_scale` is below `2^31`, which a `fov_y` of
  `1e-9` radians or more gives, every product of the rule is finite: `s * s` is at most
  `2^122`; `d2` is below `2^80` for an eye within `2^38` and any two cells, so `switch *
  switch * d2` is finite for a switch below about `2^23`, and below `2^88` at
  `MeshLevel::SWITCH_MAX`, 16, whatever the range; and `range * range` is at most
  `RANGE_MAX^2`. None of this depends on which steps run,
  so a device that evaluates a step the rule's order would skip meets no infinity or NaN
  either, which its fast-math mode assumes. A `fov_y` below `1e-9` is outside what this
  bound covers, and is the caller's breach.
- **A switch is at most `MeshLevel::SWITCH_MAX`, 16.** 16 is a check of units, a
  projected size far past any level, which refuses a switch left in pixels; finiteness
  alone would allow about `2^23`.
- **The view** is `ViewData::orbit` of the latched sample, the range and the frame's
  extent: the same arguments `CameraData::orbit` took, so the camera the cull is held to
  and the one drawn with are one sample (LATTE, architecture section 12.6). A test
  computes it from `LatchedCamera` and reads the same bytes the device did.
- **The interpolated centre.** The sphere is centred where the instance is drawn at the
  frame's fraction, not at either tick's position, so a moving instance is never culled
  by a place it is not drawn at. The bound is not swept: it needs no sweep, since the
  centre is the drawn one.
- **What the bound holds.** `Mesh::validate` holds every vertex within the radius, so a
  static or unskinned instance with a vertex in view is never culled by a plane. The
  distance cull and the last level's switch cut by the origin's distance and are meant
  to drop what is in view.
- There is no occlusion culling at milestone 3 and no per-cluster test: a surviving
  instance draws every cluster of its level (architecture section 12.4's stage two is
  not built; "Of the scene").

### The margin

Decision 5.5's reference evaluates the rule exactly, from the stored 32-bit values, and a
device's outcome may differ from it only within `ViewData::margin` of a boundary.

- A margin is taken for each boundary, `64 * ulp(m)` in metres, with `m` the largest
  magnitude among 64, a cell's size, and each coordinate of the instance's two positions
  relative to the camera's cell, and:
  - for each plane, that plane's `d` and the scaled radius;
  - for the distance, which is the range's boundary and every level's, each coordinate
    of the eye.

  `ulp(m)` is the gap from `m` to the next 32-bit float above it. `ViewData::margin`
  returns them as a `CullMargin`, the planes in their order and then the distance. A far
  plane's `d` is the far distance, which a projection does not bound, so it widens the
  far plane's margin alone and leaves every other boundary's at the instance's own scale.
- An instance is within a boundary's margin where a plane's signed distance to its
  centre is within that plane's margin of `-r`; where its origin's distance from the eye
  is within the distance's margin of the range; or where that distance is within it of a
  level's switch distance, `r * lod_scale / switch`. For such an instance either outcome
  on that boundary is right; for every other, the device's outcome is the reference's.
- **Where the 64 comes from**, in units of `ulp(m)`: the centre is within 5 on each axis
  (each relative position rounds once, then one subtraction, one product, one sum); a
  plane's signed distance within 15 (three products of a unit normal's coordinates with
  it, two sums, the `d`); the distance from the eye within 21 (the subtraction, three
  squares, two sums, taken through the square root); a level's boundary within 31 (the
  two products on each side, taken as a distance). The factor of two that is left is for
  a compiler that fuses a product into a sum or reorders a dot product, which the rule's
  shape allows: no step divides or takes a root, and within the bounds of "The cull" no
  product meets an infinity or a NaN, `RANGE_MAX` squared included.
- At 64 the margin is 7.8 mm for `m` in `[1024, 2048)`, 15.6 mm in `[2048, 4096)` and 31
  mm in `[4096, 8192)`: millimetres at the distances a camera in the instance's region
  sees.
- `cull` holds the constant: its comparison on each device counts the instances whose
  outcome differs from the reference and requires each to be within its boundary's
  margin. The station's instances alone come near no boundary closely enough to tell a
  margin of one `ulp(m)` from 64 (`reviewer-gpu` found none differ on the M1), so the
  test adds instances placed in 64-bit floats on a sweep from 0.25 to 2 `ulp(m)` in steps
  of 0.125, on each side of each plane, of the range and of a level's switch. The test
  takes `ulp(m)` from its own `m`, with the 32-bit float's `next_up`, and not from
  `ViewData::margin`, so that a build of the margins at `1 * ulp(m)` does not pass by
  construction. A device that misclassifies a placed instance more than one `ulp(m)` from
  its boundary, which takes an error at that instance larger than its distance, fails that
  build. The M1's largest difference is 0.5 `ulp(m)`, about the range, under native Metal,
  MoltenVK and KosmicKrisp alike, and none about a plane, so the M1 cannot fail a 1-ulp
  build: on the M1 the sweep shows that a difference stays within its margin, not that
  64 is needed. If a device needs more than 64, the constant changes here and in D172,
  not in the test.

### The cull's outputs

One set, made by `with_scene`, not one for each frame in flight: every output is written
and read inside one frame, and frames run in order on one queue (hazard 10). A set for
each frame in flight would multiply the compacted buffer, the largest buffer the renderer
makes, for nothing a frame reads.

| Output | Size | Written by | Read by |
|---|---|---|---|
| The counters | `CullCounts::BYTES` | The reset, zero; the cull's atomic adds; with the lighting, the binning's | The finish, the compaction, the report copy |
| The entry table | `DrawEntry::BYTES` for each of `SceneDesc::entries`, and one entry more that no stage writes, so that a table of no entries is a buffer | The cull | The compaction; the vertex stage |
| The arguments | `CullCounts::ARGUMENT_BYTES` | The finish | The compaction's `dispatch_indirect`; each pipeline's `draw_indexed_indirect` |
| The compacted buffer | Four bytes for each index: three for each triangle of each pipeline's `SceneDesc::triangles`, the ranges end to end as `PipelineRange::table` gives them | The compaction | The index fetch of each pipeline's draw |
| The range table | Sixteen `PipelineRange`, written once by `with_scene` | The host | The finish, the compaction |
| A region's report | `CullCounts::BYTES`, a `Readback` buffer for each frame region | The frame's report copy | `open`, once the region's point is reached |

- **One buffer, sixteen ranges.** Architecture section 12.4 says "one 32-bit index buffer
  per pipeline". This is one buffer with a range for each pipeline, drawn with the
  range's `first_index`: one address for the compaction to push and one import, where
  sixteen buffers would take 128 bytes of addresses. D172 proposes the sentence.
- **An index names an entry and a vertex.** `DrawEntry::index(entry, vertex)`: the entry
  in the high 25 bits and the cluster's local index in the low 7. A draw's `base_vertex`
  is zero and the vertex stage finds everything through the entry ("A frame with a
  scene"). So an index is below `2^32 - 1` and at or above `2^24` wherever a frame draws
  more than 131,072 clusters: the device needs `fullDrawIndexUint32`, which joins the
  required set ("The scene's calls"). The form with the bound in its place, entries held
  to 131,071, would hold `field-500k` to a quarter of its instances at one cluster each.
- **Entries, per group.** Each invocation's demand is its level's `LevelRecord::clusters`.
  The group sums the demands in shared memory, in invocation order, and makes one atomic
  add of the sum to `CullCounts::entries` where it is not zero; an invocation's clusters
  take consecutive entries from the group's base plus the demands before it, in part
  order, then cluster order.
- **Triangles, per group and pipeline.** A cluster is placed where its entry is below the
  table's capacity `E`. The group sums, for each pipeline, the triangles of its placed
  clusters and makes one atomic add to `CullCounts::reserved` for each pipeline whose sum
  is not zero. A placed cluster's `DrawEntry::first_triangle` is the group's base for its
  pipeline, plus the placed triangles of the invocations before it, plus the cluster's
  `ClusterRecord::first_triangle`. A group scans only the pipelines its invocations'
  levels have parts in, a set it gathers in shared memory first, not all sixteen:
  `reviewer-gpu`'s sketch spent about 0.28 ms of a 0.97 ms cull on the full scan, and
  0.70 ms with a quarter of it. The counters are 32-bit, the sums are in shared memory,
  and no subgroup operation is used (decision 5.6).
- **The entry written** for a placed cluster is `{slot, cluster's index, vertex_first,
  first_triangle}`, with `vertex_first` the cluster's, or for a skinned instance
  `place.skin + (cluster.vertex_first - mesh.vertex_first)`. One atomic add of each
  invocation that drew counts `CullCounts::instances`.
- **The finish** writes `CullCounts::compaction(E)` and, for each pipeline,
  `CullCounts::arguments`: `3 * drawn` indices, one instance, the range's `first_index`,
  zeros. A pipeline with nothing gets a record of no index, which is to draw nothing;
  that it does under each backend's validators is owed ("The scene's calls").
- **The compaction** runs one workgroup for an entry, `shader::COMPACT_ROW` wide: the
  group `(x, y)` takes entry `y * COMPACT_ROW + x` and does nothing at or past
  `min(entries, E)`. Its invocation `t`, where `t` is below the cluster's triangle count
  and `first_triangle + t` is below the range's capacity, writes the triangle's three
  indices at `range.first_index + 3 * (first_triangle + t)`. A frame of few entries still
  runs one row of `COMPACT_ROW` groups, most of them idle: a cost, which `cull`'s timings
  by stage include, and not a rule.
- **The overflow rule** (decision 5.6), with `drawn = min(reserved, capacity)` for a
  pipeline:
  - Every index of a range below `3 * drawn` is written by the frame, each once, and no
    other index of the buffer is written: a cluster that straddles the capacity writes
    the triangles that fit, and nothing is written past a range's end into the next.
  - A surviving cluster with no entry is not drawn, and its triangles are added to
    `CullCounts::unplaced` for its pipeline. This and the count of instances drawn are
    the two paths with an atomic add for an invocation.
  - `drawn + dropped` is the triangles of the pipeline's surviving clusters, whatever
    overflowed, and `placed + clusters_dropped` the surviving clusters.
  - Which clusters an overflowing frame drops is not determined: groups race for the
    counters. The counts are. Without overflow the triangles drawn are determined as a
    multiset, and their order in a range is not.
- **The report.** Each frame copies its counters to its region's report buffer. `open`
  reads a region's report when the region's point is reached, into `cull_report`, and
  adds a frame that dropped anything to `SceneStats::overflow_frames`,
  `triangles_dropped` and `clusters_dropped`, and to the `refused` of `Pool::Entries` and
  of `MemoryReport::compacted`. A torn frame leaves no report. The report also carries the
  frame's light bins past 31 lights, `CullReport::bins_overflowed` ("The bins"), which are
  no overflow of the cull's and are in none of those counts: a frame with any is counted in
  `SceneStats::bin_overflow_frames`.
- **The canary** (decision 5.6). `cull_buffers` names the outputs as the device's
  buffers so that `cull`'s test fills them in a frame of its own, then reads a frame of
  the renderer's: below `3 * drawn` no index is the canary, and at or above it every
  index is.

### The cull chain's hazards

Decision 5.5 gives seven and leaves the list to the facade. The chain has eighteen, the last
two the binning's ("The bins"). Each is
ordered by a declaration, from which the graph records the transition (graph,
"Transitions and store actions"), or by rhi-api's barrier between two dispatches of one
pass ("States"); every buffer is reached through a pushed address, which no validator
follows, so the declaration is all that orders it. A declaration removed outright is
refused on every backend (`undeclared`; null's `state` for one in the wrong state), so the
mutant that matters keeps the declaration and drops its barrier: `cull` builds one mutant
for each barrier, dropping it from `lactose-rhi-vulkan`'s encoder as
`tools/xtask/barrier-mutations.py` does and making the producer lag where it is a shader.
Rows 1, 2 and 16 are one encoder line, rhi-api's barrier between two dispatches of one
pass, so one build, run once for each row and told apart by which producer lags: the
reset, the cull or the scatter's vacate. Rows 6 and 8 are one Vulkan transition, so one
build: the arguments go to `Indirect` before the compaction and stay there through the
geometry pass. So the first sixteen rows are thirteen builds, one for each barrier dropped,
and rows 17 and 18 are one each.

The last column says where each mutant can fail. *Lag* is a run of `cargo xtask gpu` on
the desktop or the laptop with the producer made to lag. *Null* is a refusal of
`rhi-null`'s in `cull`'s or `scene-impl`'s null tests. *Review* is a mutant that no device
run in reach can fail, which is held by review and not by a test: dropping one transition
before a pass leaves the transitions of the other imports that open there from
`Undefined`, each a full execution dependency, so the mutant drops a memory dependency
alone, which desktop drivers carry out as a global cache operation (milestone 2's
precedent, `tools/xtask/barrier-mutations.py`); and a copy cannot be made to lag. The M1
fails none of the lagged mutants under MoltenVK or native Metal: synchronisation
validation follows no device address and no indirect or index buffer, and Metal's hazard
tracking orders a declared buffer whatever the barrier (`reviewer-gpu`'s drop of the
compute-to-indirect barrier was silent and exact under both and under KosmicKrisp). A
dropped barrier between two dispatches of the scatter failed under KosmicKrisp at
milestone 2, so rows 1, 2 and 16 may fail there too; that is a record, not the proof.

| | From | To | Ordered by | Where its mutant can fail |
|---|---|---|---|---|
| 1 | The reset's zeros | The cull's first atomic add | The barrier between two dispatches of the cull's pass | Lag, in the reset: the counters read back wrong |
| 2 | The cull's atomic adds and entries | The finish's read of the counters | The same barrier, before the finish | Lag, in the cull: the arguments read back wrong |
| 3 | The scatter's lines, tags and vacates | The cull's read of the place stream | The scatter's `ShaderWrite` and the cull's `ShaderRead` of it | Review: the counters' and the entry table's imports open before the cull's pass |
| 4 | The arrivals' copies | The cull's and the compaction's reads of the mesh table, the cluster table, the index pool and the static lines | Each as a copy destination of the arrivals and `ShaderRead` after | Review: a copy, and the imports that open before the cull's pass |
| 5 | The cull's entries and counters | The compaction's reads | `ShaderWrite` in the cull's pass, `ShaderRead` in the compaction's | Review: the compacted buffer's import opens before the compaction's pass |
| 6 | The finish's dispatch counts | The compaction's `dispatch_indirect` | The arguments, `ShaderWrite` then `Indirect` | Lag, in the finish: the indirect stage is in no other barrier's destination, and the compacted buffer reads back wrong |
| 7 | The compaction's indices | The index fetch of each draw | The compacted buffer, `ShaderWrite` then `Index` | Lag, in the compaction, read as the pixels of a draw over the compacted buffer: the index stage is in no other barrier's destination |
| 8 | The finish's draw arguments | Each `draw_indexed_indirect` | The arguments, `Indirect`, in the geometry pass: on Vulkan row 6's transition; on native Metal the geometry encoder's residency of them, `useResource` per encoder | Vulkan: row 6's build. Native Metal: review |
| 9 | The cull's entries; the scatter's and the arrivals' lines; the arrivals' vertices; the pre-pass's output, of this frame or an earlier one | The vertex stage, which reads each through an address | Each declared `ShaderRead` by the geometry pass; an earlier frame's output also by the opening transition of the output's import from `Undefined`, whose source scope is every earlier command (rhi-api, "States"), and on native Metal by its hazard tracking of a tracked buffer | Null: `scene_frames::skin::the_pre_pass_stands_between_the_arrivals_and_the_geometry_pass`, the output's `ShaderWrite` to `ShaderRead` after the pre-pass's dispatch and before the geometry pass, which reaches it. The M1, native Metal: `device::skin::a_skinned_vertex_s_motion_is_its_instance_s` draws the quad where this frame's palette puts it, at the pixels the pose changes; Metal's hazard tracking orders a tracked buffer whatever the barrier, so the run holds the passes' order, not the barrier. Owed, the desktop: the lagged mutants of the output's transition and of the pools' (row 12), against that test and `device::skin::a_mesh_is_skinned_in_the_frame_it_arrives`, in the run that holds row 10's opening transition on Vulkan. The other reads: review, milestone 2's precedent for the scatter-to-vertex barrier |
| 10 | A frame's reads of an output or a pool | The next frame's writes of it: the one set of outputs, and a freed range taken again | One queue, in order, and the opening transition of each import from `Undefined`, whose source scope is every earlier command (rhi-api, "States"); on native Metal, its hazard tracking of tracked buffers declared per encoder | Review: a write after a read needs an execution dependency alone |
| 11 | The vacates of a run freed and given again | The arrivals' copy of the new block's lines into it | The place and turn streams, `ShaderWrite` in the scatter, then copy destinations of the arrivals | Review: the tables' and pools' imports open before the arrivals' pass |
| 12 | The arrivals' copies into the vertex and the skin pools | The pre-pass's reads | Copy destinations of the arrivals, then `ShaderRead` in the pre-pass | Null: the same test as row 9's, the arrivals' copies into both pools and their transitions to `ShaderRead` before the pre-pass's dispatch. The M1, native Metal: `device::skin::a_mesh_is_skinned_in_the_frame_it_arrives`, each mesh skinned within the bound in the frame whose arrivals make it resident. Owed, the desktop: the transition dropped, against that test, in row 9's run. Otherwise review: a copy cannot be made to lag, and the output's import opens before the pre-pass |
| 13 | The arrivals' copies into the material and the cluster tables | The geometry pass's vertex and fragment reads | Copy destinations of the arrivals, then `ShaderRead` in the geometry pass | Review: the chain. Row 4's copy-to-cull transitions, and the cull pass's other imports from `Undefined`, keep an execution dependency after every copy, and the cull's pass is before the geometry pass's, so the mutant drops a memory dependency alone (milestone 2's precedent); and a copy cannot be made to lag |
| 14 | A texture's copy | Fragment sampling through the heap | The image's closing transition in the arrivals pass, `CopyDestination` to `SampledRead`; on native Metal the slot's image made resident by each encoder that declares the slot (D45) | Null, where the closing state is left out: `heap-layout` at the first draw that declares the slot. The dropped barrier, review: it is an image layout transition, which milestone 2's precedent, of buffer memory dependencies, does not cover, so it is held by review alone. The M1 cannot catch it dropped: reviewer-gpu's mutant of `scene-impl`, the transition removed from the encoder, passed the texture test under MoltenVK with core, synchronisation and Metal's validation, under KosmicKrisp with core and synchronisation, and under KosmicKrisp with GPU-AV, core off and on. The desktop sitting checks it |
| 15 | The cull's counters | The report's copy, then the host's read at `open` | The counters, `ShaderWrite` then `CopySource`, or in a lit frame rows 17 and 18; the report buffer, copy destination then `HostRead`, read once the region's point is reached | Null, where the report is left outside `HostRead` or read before its point (`read_buffer`, `state` or `pending`). The counters' barrier, review: the report buffer's import opens before the report's pass |
| 16 | The scatter's earlier dispatches: the first frame's vacate over every slot, the placements, the tags | Its later dispatches over the same lines | The barrier between two dispatches of the scatter's pass | Lag, in the vacate: a dynamic instance placed in the first frame reads back without `LIVE` |
| 17 | The reset's zero of the bins' word, and the compaction's read of the counters | The binning's atomic adds | The zero: row 1's barrier, after the reset, whose second scope is every later dispatch's reads and writes. The read: the counters, `ShaderRead` in the compaction's pass and `ShaderWrite` in the binning's. On native Metal, for both, its hazard tracking of a tracked buffer each encoder declares | Review: the compaction reads other words than the binning adds to, and the zero is row 1's barrier's, which this row's mutant leaves. The compaction's transition would not do for the zero: it is to `ShaderRead`, which makes a write visible to reads alone, and an atomic add writes too |
| 18 | The binning's atomic adds | The report's copy | The counters, `ShaderWrite` in the binning's pass, then `CopySource` | KosmicKrisp: the whole call dropped, this transition and the report's import, and no overflowed bin is read back. This transition alone dropped is row 15's case |

**On the M1** (lane `cull`), under KosmicKrisp with the Khronos layer's core and
synchronisation validation, row 16 is caught and rows 1 and 2 are not told apart. The
barrier between two dispatches dropped fails the station test, at "pipeline 0's arguments",
and the targets' test, in both runs with the reset lagging and both with the cull lagging,
so the M1 cannot say which of the two rows a failure is. Row 16's test is the scene's first
frame, `device::scene::a_scenes_first_frame_places_after_vacating_every_line`, the only one
that vacates; with the vacate lagging it reads a placed instance back without `LIVE`
("torn first"), and its process left the mark of the dropped barrier. The test it named
before, the slots given again, never vacates, so its pass there said nothing of row 16.
Every other row's mutant passed twice, rows 6, 7 and 8 lagged among them, in runs made
before the marks, so whether each dropped its barrier in its named test's process is not
shown. Every control passes, judged on its mutants' named tests and the canaries; the
validators say nothing in any run. The lagged rows' proof stays the desktop's and the
laptop's (`tools/xtask/barrier-mutations.py`, `--run hazard-<row>`, which reads NOT BITTEN
where the named test's process left no mark).

**Rows 17 and 18 on the M1** (lane `bin-report`), by
`device::lighting::each_frame_reports_its_own_bins_past_31_lights` with and without the
binning made to lag, under each driver's validators as `cargo xtask gpu` sets them. No one
driver sees every fault:

| Taken away | Native Metal | KosmicKrisp | MoltenVK |
|---|---|---|---|
| The binning's declaration of the counters | Refused, `InvalidData` naming the pass | The same | The same |
| Its `Write`, declared `Read` in its place | **Caught**: no bin is reported, and shader validation names the store to a buffer resident read-only | Missed | Missed |
| Row 18's call of transitions | No transition to drop | **Caught**: no bin is reported, lagged or not | Missed |
| Row 18's transition alone | The same | Missed, by the report's import beside it | Missed |
| Row 17's call, and its transition alone | The same | Missed, as reviewed | Missed |

A `Read` in place of the `Write` is also caught on null, by the transitions
`the_binning_adds_to_the_counters_between_the_compaction_and_the_report` lists.

Every cell is of patched builds of that one test, not of the script. Two of the rows are also
runs of `tools/xtask/barrier-mutations.py`, the two that drop a whole call: `hazard-17`, row
17's, and `hazard-18`, row 18's, each with the binning lagging. The change's GPU review ran
both through the script, under KosmicKrisp alone: `hazard-17` missed, `hazard-18` caught at a
count of 0 for 1, and their control passes.

On native Metal hazard 10 rests on Metal's hazard tracking, not on a transition: every
buffer of the scene is a tracked buffer, declared by each encoder that reaches it
(rhi-api, "What a pass declares"), and none is placed in a heap or untracked (D158), which
would need a fence around every encoder. The import from `Undefined` is of buffers alone
and never extends to a texture, whose contents a layout change from `UNDEFINED` may
discard: a texture's image is declared from `Undefined` only in the frame that carries it.
The import is wide: its source scope puts each frame's scatter behind the last frame's
draw, which the one set of outputs needs anyway.

### Skinning

The pre-pass of architecture section 12.4: skinned vertices are written to a buffer in the
pool's format and then culled, compacted and drawn as any others.

- **The palette.** `Renderer::palette(kind, key, bones)` writes one `BoneTransform` for
  each bone into the open region's palette buffer, beside the ring. A bone takes a
  vertex of the mesh at rest to where the bone carries it, in the mesh's space: the
  joint's posed transform times its inverse bind transform, composed by `pose`. The
  host writes and flushes a region's palettes before the frame sealed for it is
  submitted, and writes them again only once the region's point is reached, as it does a
  light buffer: the region rule orders the host's write before the pre-pass's read, and
  no row of "The cull chain's hazards" needs to.
- **Resolved at `prepare`**, after the frame's slot changes, so an instance placed in the
  frame is skinned in it. A palette is skinned where its instance holds a slot, the slot's
  mesh is resident and has bones, and the palette has the mesh's bone count. The last
  palette a frame was given for an instance is the one skinned, and one given earlier in
  the frame is dropped. Every palette not skinned is dropped and counted once
  (`SceneStats::palettes_dropped`): one given while no region is open, one that finds no
  room in the output, every palette of a renderer with no pre-pass stage, and every
  palette of a frame that is torn: those it skinned `torn` moves there from
  `SceneStats::palettes`, and the palettes of a frame torn before the scene prepared it,
  at an error of `prepare`, are counted there at that error, and no later frame skins
  them. A palette given to the next region, opened before the frame ended, is the next
  frame's, and the frame's end, torn or submitted undeclared, keeps it.
- **The output's range.** An instance takes a range of its mesh's vertex count in the
  pre-pass's output at the first palette skinned for it, lowest fit, in the order the
  palettes were given, and gives it back when its slot is freed or its mesh changes or
  leaves. A range is the instance's and not the slot's: a slot freed and given to another
  instance, even within one frame, takes no range with it. Nor is it the mesh record's: a
  record a `release` frees is taken again by the next mesh that fits, even within one
  frame, and a range is kept only beside the mesh, at the version, it was taken for. Where
  the output has no room the palette is dropped and `Pool::SkinnedVertices` counts a
  refusal. The slot's `InstancePlace::skin` is the range's first vertex, tagged in the
  frame whose pre-pass first writes the range, and `NO_SKIN` again from the frame it is
  given back. Where the mesh changes, to another or to the same at another version, the one
  `TagEntry` that writes the new mesh writes `NO_SKIN`, or the new range where the same
  frame's pre-pass writes one, so no line names a mesh beside a range sized for another:
  the range given back may be taken again in that frame.
- **The pre-pass** runs one dispatch for each palette skinned, of `shader::SKIN_GROUP`
  vertices a group, split so that none exceeds `Capabilities::compute_groups`, and writes
  `SkinVertex::apply` of each of the mesh's vertices to the range. Its pass is declared in
  every frame of a renderer with the stage and records no dispatch in a frame with no
  palette skinned, so frames with palettes and without compile one plan. None of its
  dispatches needs a barrier before the next: each writes its own range alone, no two of a
  frame's ranges overlap, and none reads what another writes. The RHI orders them all the
  same, as any two dispatches of a pass that writes a buffer (rhi-api, "States": Metal's
  serial dispatch, and on Vulkan a barrier between each pair). The stage uses no workgroup
  memory, atomic or barrier. The arrivals' seed of the output, four zero bytes in the first
  frame of a renderer with a G-buffer, is kept whether or not the renderer has the stage:
  with the stage the pre-pass's declared write comes first anyway, and one rule serves
  both.
- **The bound.** The device's result equals the host's within a bound, not bit for bit:
  Metal compiles the stage with fast math, which may fuse, reorder and approximate. With
  `u = 2^-24`, each position component is within `32u · S`, where `S` is the sum over the
  influences of `w[i]` times the absolute values of that component's three products and
  translation, taken exactly. A term's path on the host is nine roundings: a product and
  three additions in the row, the weight's division and its product, and three additions
  over the influences; so the host is within `9u · S`, and a sum taken in another order
  has the same bound. The device's path is the same with the division approximate, for
  which `skin` allows 3 ulp, `6u`: `14u · S`. A fused product removes a rounding and adds
  none. That is `23u · S` between them, and the 9 left of the 32 allow a compiler that
  multiplies the weight into each of the sixteen terms and sums them in any order, whose
  path is fifteen additions, two products and the division. Each normal component is
  within `48u · |N| / |n|`, where `n` is the summed normal before it is divided and `N`
  the vector of the same sums of absolute values. Its paths are eight roundings on the
  host and at most nineteen on the device, the weight distributed: `27u · |N|` on `n`
  between them. Dividing by `|n|` moves a component by at most that over `|n|` to first
  order, and the normalisation's own roundings add `3.5u` on the host and `13.5u` on the
  device, which takes its square root and division at 3 ulp each: `44u · |N| / |n|`. The
  4 left of the 48 hold the second-order terms, below 2^-6 of the first where `|n|` is at
  least `2^-12 · |N|`. Below that floor, zero among it, the fallback to the vertex's own
  normal may go either way and the bound states nothing; `device::skin`'s comparison
  leaves such vertices out and counts them. Where `|N|` is zero both take the vertex's
  own normal. The texture coordinate is copied, equal bit for bit. The 3 ulp are an
  allowance for fast math, not a figure a vendor states. Vulkan's precision table, which
  binds a SPIR-V stage compiled without fast math, allows `OpFDiv` 2.5 ulp and the square
  root about 4.5, inherited from the reciprocal of `inversesqrt`: the position's division
  is inside the 3, and the normal's path grows by `2u`, the square root's `3u` over less
  the division's `1u` under, to `46u · |N| / |n|`, inside the 48 with the second-order
  terms. The M1's worst on native Metal, over 778,560 vertices of the walker's clip keys,
  seeded random and edge palettes, was 5.88 of the 32 units and 2.99 of the 48, with no
  normal left out.
- **An instance given no palette in a frame** keeps the vertices its last palette left:
  the output persists. One with no range, never skinned since it took its mesh, is not
  drawn (`SceneStats::unskinned`).
- **Through the same compaction.** The cull writes a skinned instance's entries with
  `vertex_first` in the output, and its parts carry `Pipeline::SKINNED`, whose draws are
  pushed the output where the others are pushed the vertex pool. The index pool, the
  cluster table and the compaction are shared with every other mesh.
- **The bound is the reach.** A mesh with bones is cooked with `Mesh::radius` at its
  skeleton's reach: no pose that turns the joints about their rest pivots puts a vertex
  outside it. The cull uses it as any radius, so a character posed at its reach is not
  culled while a vertex is in view (`device::skin`: the walker's chain straightened puts a
  vertex 2.27 m out, past its rest radius of 1.77 m, within its 2.37 m). A palette that
  moves a vertex past the
  reach breaks the bound and the vertex may be culled in view; that is the caller's
  breach, and nothing detects it.
- A static block names no mesh with bones: `admit` refuses one that does.
- `pose` measured the host's side of 256 characters as steering
  (`crates/presentation/README.md`, "Proof for milestone 3"): 256 walkers of 64 bones, a quarter
  of them blending, posed in a median of 565 µs (647 µs at the 99th percentile) on one frame
  worker of the M1 and in 206 µs (248 µs) on four, load averages 2.23 3.30 7.20 at the run's
  start, and their palettes, 786,432 bytes a frame, handed to a closure in under 2 µs more.
  `skin` measured the device's side, also as steering: 256 dispatches of 76 groups of
  `shader::SKIN_GROUP` for the walker's 4,864 vertices, 39,845,888 bytes of output a frame.
  `device::skin::the_pre_pass_s_gpu_time_for_256_walkers`, run by name in release with
  `LACTOSE_GPU_SKIN` set to its rounds, draws 256 walkers 16 by 16 in view at 2560 by 1440,
  with the G-buffer and no lighting, by the method of "The frame's cost by stage": 10 s back
  to back, then 60 frames each submitted when the one before completes, with the filler loop.
  Reading A gives every walker a palette each frame, their phases spread and a quarter
  blending; reading B gives none, so the walkers draw the vertices their last palettes left
  and the pass records no dispatch. On the M1, on native Metal without a validator, on
  21 December 2026 (macOS 27.2.1, warm, load averages 8.79 15.45 13.77 at the start and
  5.92 13.86 13.27 at the end), over two rounds of each, the frame's GPU time
  (`MetalDevice::gpu_time`) had a median of 3.441 ms with the palettes (least 3.357, ninth
  decile 3.516, greatest 5.206 ms) and 2.447 ms without them (2.404, 2.482, 4.002 ms): the
  pre-pass costs 0.993 ms a frame, A's median less B's. On the host the 256
  `palette` calls and `prepare` took a median of 0.348 ms (0.546 ms at the 99th percentile),
  against 0.005 ms with no palette.

### The heap

The device has one bindless heap (rhi-api, "The heap and the sampler table"), whose slot
numbers the caller allocates. `HeapLayout` divides it, lowest first:

| Slots | Whose | Written by |
|---|---|---|
| `[0, caller)` | The renderer's caller: a client's present side holds the first two (`crates/app-client/README.md`) | The caller |
| `[caller, caller + transients)` | The render graph's, for the transients a plan's passes sample | The graph, under the protocol below. The renderer writes none |
| `[texture_first, texture_first + SceneDesc::textures)` | The scene's textures, the two defaults first | The renderer, at a texture's arrival |

- `with_scene` refuses a layout whose end passes `Capabilities::heap_slots` or reaches
  `2^24` (`Unsupported`), and writes its two default slots. The renderer writes and
  clears no slot outside its range.
- **Materials.** A `MaterialRecord` holds, for each `TextureUse`, a word: the heap slot in
  the low 24 bits and the sampler's index in the high 8
  (`MaterialRecord::texture_word`). The fragment stage reads the record at the cluster's
  `ClusterRecord::material` and samples `heap[slot]` with `samplers[index]`. A sampler's
  index is below the device's `Capabilities::samplers`, which a pipeline's creation holds
  equal to the cooked stages' sampler array (rhi-api, "Pipelines and the cooked shader
  format"): 64, as the heap module every stage imports declares it (`SAMPLERS_DEFAULT`). So
  it fits the word's 8 bits, and `admit` has no check of it: stages cooked for a table
  above 256 would need one.
- **What a pass lists.** A pass that samples materials lists, in `slots`, the two
  defaults and the slot of every texture carried, the frame's own among them; the device
  refuses a slot a pass did not list (`undeclared`, every backend). The list is in
  proportion to the textures resident, once a frame for each such pass.
- **A slot's life** is "Arrival and departure": written before the first frame that
  lists it begins, cleared after the last that listed it has completed.
- **The protocol between a plan's transients and the heap** (which
  `crates/render-graph/README.md`, "Not in this crate yet", leaves to milestone 3). The
  renderer cedes the range and the graph owns it:
  1. The graph is given the range when it is made and writes no slot outside it.
  2. A plan takes one slot for each transient a pass of it declares sampled, the lowest
     free, when the plan is compiled, and writes it then: before any pass that lists it
     begins. Two plans never share a slot while both are cached.
  3. A pass's recorder is given the slot of a transient it declared, so a shader finds a
     transient by a pushed slot number and never by a constant.
  4. The slots of an evicted plan are cleared once the last frame submitted from it has
     completed, which is when the graph destroys the plan's transients today.
  5. A compile that finds no free slot returns `ResourceExhausted`.

  The range and rule 1 are this facade's. Rules 2 to 5 are an amendment to
  `lactose-render-graph`, made by the first lane that samples a transient; no signature
  of this crate changes with it. The lighting is not that lane: it reads the G-buffer
  through the local read, inside the pass that wrote it, and samples no transient ("The
  geometry pass"), so milestone 3's frame needs no rule past the first. With
  `transients` at zero the graph has no slot and a plan that samples a transient does
  not compile.

### The memory report

- `Renderer::memory` reads counts the renderer keeps. It calls no device and costs the
  same whatever the scene holds.
- **By pool.** `MemoryReport::pool` gives each `Pool`'s `capacity`, `used`, `peak` and
  `refused`, in the pool's own unit. `used` is what is reserved now, carried or not;
  `peak` the most `used` ever was; `refused` the requests turned away, an arrival once
  in each pool that could not hold it. `Entries`, `PaletteBones`, `ArrivalBytes` and
  `Lights` are pools of the frame: their `used` is the latest report's or the last
  prepared frame's. `Lights` counts lights and not requests: its `used` is the records
  the last prepared frame is lit by, and its `refused` every light the capacity left out
  of a set since the renderer was made, and none that was handed over with no region
  open ("Lights"). `MemoryReport::compacted` is each pipeline's range, in triangles.
- **By class.** `device_bytes`, `upload_bytes` and `readback_bytes` are the sizes the
  renderer asked for, over every buffer it made, by `MemoryClass`; `image_bytes` the
  texel bytes of every image it holds. What a driver rounds up to is in none; the
  graph's transients are the graph's to report.
- A pool is never grown, so `capacity` is the budget and `peak` against it is what
  `budgets` reads (decision 5.14). For the static slots it reads one figure more, the
  highest slot first fit reached ("Not in this crate yet", *Defragmenting a pool*).
  `memory-m3` records the report at each of its readings, and `scene-500k` the cull's
  marks, the most over its three stations, with every region held.

### Recovery

Device loss leaves a renderer whose device calls return `DeviceLost` and whose counts
still read. The recovery of architecture section 19 rebuilds through the entries a
first start uses, and no other:

1. `Renderer::regions` on the lost renderer gives the regions it held. It calls no device.
2. `Renderer::with_scene` on the new device, with the descriptions the first was made
   with, makes every pool empty.
3. `Renderer::admit` for each region, with its asset set given again by whoever drives the
   renderer: the renderer kept no handle of a carried asset, so the bytes come from where
   they came the first time.
4. `Renderer::sink` and `ExtractState::set_sink`, and a full extract: the dynamic
   instances take slots again.

Nothing of the lost renderer is carried over: slots, runs, record indices and heap slots
are the new renderer's, as functions of the calls made on it. A palette, the range and
the camera are given again by the frames that follow.

Who makes these calls depends on who drives the renderer. A caller with no streaming
driver follows the four steps as written: it reads `regions` from the lost renderer and
gives each region's set again from the handles it still pins. `lactose-app-client` does
not read `regions`. `lactose-app`'s streaming driver kept each loaded region's pinned
table; `show_again` tells it the scene is a new one; and its next turn admits every loaded
region at its current table, in its own order, with no look at the store (D175, D183;
`crates/app/README.md`, "Recovery"). So the client's new scene is the one a first start
with those regions loaded would hold. It differs from the lost scene where a pool had
refused a region, which is offered again, and where a region was held back at an older
table, which is offered at its current one and passed over while that table disagrees
with one the scene holds.

A renderer with a G-buffer is made again by `Renderer::with_g_buffer` at step 2, with the
descriptions the first was made with: its pipelines, its light buffers and its bin table
are made there, the G-buffer's transients are the new plan's, and a frame's lights are
given again by the frames that follow, as a palette is. The first frame after it has a
`MotionView` of its own camera and no motion.

### The scene's concurrency

- The scene shares nothing between threads that milestone 2's renderer did not. It adds
  no atomic, no lock and no interior mutability: `admit`, `release`, `palette` and
  `set_range` take `&mut Renderer`, and the rest take `&Renderer` and read plain fields.
- **From which thread a block arrives and leaves.** The job that drives the renderer:
  the one that calls `open` and `prepare`. The store's threads decode and pin; what
  crosses to the driving job is the `UntypedHandle`s, which are `Send` and `Sync`, by a
  path that is `stream-design`'s. `admit` cannot run beside a frame's `prepare`,
  `declare` or `submitted`, because each takes the renderer exclusively or reads it
  shared.
- **How that meets the frame's use of the pools.** The pools are written by the frame's
  own commands alone. `admit` and `release` change the host's tables of ranges; the
  bytes move in the arrivals pass of the frames that follow, in the queue's order
  (hazard 10). So the ownership rule is the borrow: one `&mut Renderer`.
- The writers are as they were: an `ExtractSink` and the `RemoteWriter` are the only
  handles used from other jobs, and neither reaches the scene.
- The types the scene adds are `Send` and `Sync`, asserted in `src/lib.rs`; `Renderer`
  stays so.
- Palettes are posed in parallel by the presentation schedule's jobs and handed over by
  one job, since `palette` is `&mut`. A `palette` that could be called from many jobs is
  the forked form, not built for the reason decision 5.20 gives for `prepare`.

### The scene's errors

| Call | Error | When |
|---|---|---|
| `with_scene` | `Renderer::new`'s | As there |
| | `InvalidData`, naming the field | `index_bytes` or `arrival_bytes` not a multiple of four; `arrival_bytes` of zero, or below `SceneDesc::LARGEST_WHOLE_UNIT`, 96, the largest unit a frame carries whole; `entries` above `shader::ENTRIES_MAX`; `triangles` of zero for every pipeline, which would make a compacted buffer of no bytes; `textures` below two; `texture_bytes` below eight, the two defaults' texels; `texture_lanes` of zero; scene shaders with `RendererDesc::shaders: None`; a cooked stage that does not meet its push block, its workgroup, or uses the heap or a constant |
| | `Unsupported` | A heap layout past `Capabilities::heap_slots` or reaching `2^24`; a compacted buffer of `2^32` indices or more; `D + S` beyond `u32` |
| | The device's | For a buffer, an image or a sampler. After any error nothing is left made |
| `admit` | `Unsupported` | No scene; a mesh that fails the 32-bit check; a material whose surface is not zero; a texture of more bytes than `arrival_bytes` |
| | `InvalidData` | A region already held; a set that is not closed; an asset named twice; two static blocks; a block naming a mesh with bones; an asset new to the scene that fails its `validate`, among them a mesh's radius above `Mesh::RADIUS_MAX` and a static instance's scale above `StaticInstance::SCALE_MAX`, the bounds that keep the cull's products finite, and a level's switch above `MeshLevel::SWITCH_MAX`, a check of units ("Cooked kinds", "The cull") |
| | `VersionMismatch` | An asset the scene holds at another version |
| | `ResourceExhausted`, naming the pool | The first pool in `Pool::ALL`'s order that could not hold the arrival; every such pool's `refused` counts |
| | The device's | For an image or a sampler |
| `release` | `NotFound` | A region not held |
| `palette` | `Unsupported` | No scene |
| | `InvalidData` | No bone, or more than `Mesh::BONES_MAX` |
| | `ResourceExhausted` | The region's palettes are full; `Pool::PaletteBones` counts it |
| `set_range` | `Unsupported` | No scene |
| | `InvalidData` | A range that is NaN or not above zero. One above `ViewData::RANGE_MAX` is that |

- Nothing of the scene panics on data. `SkinVertex::apply` panics where a weighted joint
  is outside the palette it is given, which is a test's mistake; the renderer checks the
  bone count before it skins.
- What does not fit is a value and a count, never a growth: an arrival is refused whole,
  a palette is dropped, a cull overflows by the rule of "The cull's outputs".
- A frame's `open`, `prepare`, `declare` and `latch` return for the scene only what they
  return already: the device's errors.

### The geometry pass

**Status: built (`cull`, `lighting`).** The one render pass a renderer with a G-buffer draws its scene in and,
with the lighting, lights it in. It is one pass so that on a tile-based GPU the G-buffer is
written and read in tile memory and never stored (architecture section 12.5; the plan's
section 1, "Deferred tile-local lighting").

- **Its declaration.** The label is `cheddar::geometry`. The colour attachments are
  numbered as `Target` numbers them, and input `i` of the lighting's stage is attachment
  `i` (rhi-api, "Render passes and the local read"):

  | Attachment | Image | Load | `local_read` |
  |---|---|---|---|
  | 0, `Target::Lit` | `FrameView::target`, the caller's import | `Load::Clear(shader::CLEAR)` | No |
  | 1 to 5, `Target::G_BUFFER` | A transient for each, declared in every frame under `Target::label` and in `Target::format`, of the view's extent, one mip and one layer | `Load::Clear([0.0; 4])` | With the lighting, yes; without it, no |
  | Depth | `DeclaredFrame::depth`, the `Depth32Float` transient milestone 2's frame declares | `Load::Clear(1.0)` | The depth is never an input |

- **Its buffers**, each named once. `Read`: the camera buffer, the entry table, the place
  and turn streams, the vertex pool, the pre-pass's output, the cluster table and the
  material table, and with the lighting the region's light buffer and the bin table.
  `Index`: `CullFrame::compacted`. `Indirect`: `CullFrame::arguments`. Then each buffer a
  provider's draws named. The camera buffer is named in every frame, whatever is
  resident, so a provider's draw pushes its address and the provider does not name it: a
  provider names only its own buffers, and one that names the camera, or any buffer of
  this list, names it twice and fails the frame's compile ("Providers in the geometry
  pass").
- **Its `slots`** are the two defaults and the slot of every texture carried ("The heap",
  "What a pass lists"), then each slot a provider's draws named. Its `sampled` is empty: the
  pass samples no image of the frame, and the lighting reads the G-buffer through the local
  read and never through the heap.
- **What it records**, in this order, over a viewport and a scissor of the whole extent:
  1. For each pipeline `p` a resident mesh has a part in, ascending by `Pipeline::index`:
     `bind_pipeline` of `p`'s G-buffer pipeline, `bind_index_buffer(CullFrame::compacted,
     0)`, the head's pushes ("The G-buffer's shader interface"), and
     `draw_indexed_indirect(CullFrame::arguments, CullCounts::draw_offset(p), 1,
     IndexedIndirectArgs::BYTES)`. The push block is the pass's (rhi-api, "Pipelines and
     the cooked shader format"), so the head is pushed whole before the first draw and
     only the vertices' address, at 32, is pushed again where a pipeline's
     `Pipeline::SKINNED` differs from the one before.
  2. Each provider's draws, in registration order ("Providers in the geometry pass").
  3. With the lighting: `local_read`, `bind_pipeline` of the lighting's pipeline, the whole
     of `shader::LIGHTING_PUSH_BYTES`, and `draw(0..3, 0..1)`.
  4. Nothing, at milestone 3. A forward pipeline's draws go here, after the lighting's
     draw, when a lane first binds one: over the lit target the lighting wrote, tested
     `Less` against the depth the G-buffer's draws wrote and writing none
     (`PassType::depth`). The geometry pass is the one pass that has that depth, which is
     memoryless where the device allows, so a forward pipeline is made for this pass's
     six attachments, the lit target written and the five not (`ColourTargets::of`).
- **Criterion 1(a).** Outside a provider's draws, in its own passes and inside this one,
  the frame's draws are step 1's and step 3's and no other: one `draw_indexed_indirect`
  with a count of one for each pipeline a resident mesh has a part in, at most sixteen at
  milestone 3, and with the lighting one `draw` of three vertices and one instance, after
  the local read. A pipeline no resident mesh has a part in has no draw and is not bound.
  The count is taken in both frames: `cull` closes it without the lighting, and
  `lighting` runs the same test with it and finds the same draws, then one `local_read`
  and one `draw`. The lighting's draw submits no instance, mesh or cluster, and section
  12.5 puts it in this pass; the milestone 3 plan's criterion excepts it in those words
  (D177). Those two tests hold a few meshes and no instance; a third takes both counts with
  the 500,000 instances of `field-500k` held.
- **A G-buffer pipeline's vertex stage** is the one "A frame with a scene" fixes: the
  compacted index names its entry and its vertex, the instance is placed by
  `SceneInstance::drawn` and `DrawnInstance::apply` and projected by `CameraData::clip`.
  It hands the fragment stage what that stage's rules below read, among them the clip
  position's `w` and the position the vertex had in the frame before ("Motion"). What
  passes between the two stages is theirs.
- **A G-buffer pipeline's fragment stage** reads the `MaterialRecord` at its cluster's
  `ClusterRecord::material`, samples the record's four textures at the interpolated
  texture coordinate ("The heap", "Materials"), calls the surface switch once ("The
  standard surface"), reverses the sample's normal where the fragment is a back face,
  discards the fragment where the pipeline has
  `Pipeline::ALPHA_TESTED` and `sample.alpha < alpha_cutoff`, and writes
  `GBufferTexel::pack(sample, motion, distance)` to the five targets: `motion` is
  `MotionView::motion`'s and `distance` the interpolated `w`. A stage without
  `ALPHA_TESTED` never discards. Depth is tested `Less` and written; a pipeline without
  `Pipeline::TWO_SIDED` culls back faces (`Pipeline::cull`).
- **The lighting's two stages.** The vertex stage reads nothing: for `SV_VulkanVertexID`
  `v` it writes the clip position `(4 * (v & 1) - 1, 4 * (v >> 1) - 1, 0, 1)`, one
  triangle over the whole target. The fragment stage takes its pixel from `SV_Position`,
  reads the five targets through inputs one to five, each declared with four channels
  ("The G-buffer's shader interface"), and for a pixel whose distance is
  above zero writes `LightHeader::display(SurfaceSample::lit(..))` of
  `GBufferTexel::surface`'s sample at `ViewData::surface_point`, under the lights of the
  bin `LightBin::of` names ("The bins"). Where the distance is zero it discards, so a
  pixel no surface wrote keeps the clear. Its pipeline tests depth `Always` and writes
  none, and culls no face.
- **Memory.** No pass of the renderer's but this one names a G-buffer transient or the
  depth, so each one's only kept use is this pass's attachment, its store action is
  `DontCare`, and the graph asks for it memoryless where the device honours that (graph,
  "Transients"; "The G-buffer's calls"). A caller's or a provider's pass declared after it
  that names one (`GBufferFrame::targets`, `FeatureView::g_buffer`,
  `DeclaredFrame::depth`) is a kept use: the graph then stores the image and gives it
  other memory. That is how a test reads a target back, and it is a cost the client's
  frame does not pay.
- **Without the lighting** (`GBufferDesc::lighting` at `None`) the declaration is the same
  but for `local_read`, and the pass records steps 1 and 2 alone: the lit target holds its
  clear. This is `cull`'s frame before `lighting` exists and a test's; the client draws
  the lit one.
- **What of milestone 2's frame stays.** The scatter, the streams, the camera buffer, the
  depth transient, `FrameView` and `DeclaredFrame` stay. The triangle pass is not
  declared. The triangle pipeline is still made, since `Shaders` names its stages, and no
  frame of such a renderer binds it; `shader::{TRIANGLE, PALETTE}` are read by nothing in
  such a frame. A renderer made by `with_scene` or `new` draws the triangle pass as before.

### The G-buffer

**Status: built (`cull`, `lighting`).** Five colour targets, 28 bytes a pixel (`Target::G_BUFFER_BYTES`), beside
the lit target's four and the depth's four: 32 bytes of colour for a pixel, which is the
pass's imageblock on a tile-based GPU, plus the depth.

| Target | Format | Bytes | Holds | Why this format |
|---|---|---|---|---|
| 1, `Base` | `Rgba8Srgb` | 4 | The base colour in red, green and blue; the occlusion in alpha | A base colour is authored in eight bits through the sRGB function, and a target of that function keeps it in four bytes with no loss a texture did not have. Alpha is linear on every device |
| 2, `Normal` | `Rgba8Unorm` | 4 | The shading normal, octahedral, as the four bytes of one word: `x` in bits 0 to 15, `y` in bits 16 to 31; red holds bits 0 to 7, green 8 to 15, blue 16 to 23 and alpha 24 to 31 | Sixteen bits a coordinate bounds the normal's error near `3e-5`, where eight bits a coordinate band a smooth highlight. The word is held as four bytes and not as `R32Uint`: MoltenVK 1.4.2 warns that blending is enabled on every pipeline with an integer attachment, though none is, and the suite and `cargo xtask gpu` fail on a driver's warning. The bytes are written and read by a rule that neither a rounding to nearest nor a truncation enters, below |
| 3, `Emissive` | `Rgba16Float` | 8 | The emissive radiance in red, green and blue; the roughness in alpha | Radiance has no upper bound an eight-bit channel holds. The roughness, squared twice by the model, takes the precision the fourth channel has |
| 4, `Motion` | `Rgba16Float` | 8 | The motion in red and green; the metallic factor in blue; the shading model in alpha | A motion is signed and is read to a fraction of a pixel: a half float holds a sixteenth of a pixel at 2560 across for a motion under 64 pixels. Its two free channels spare a sixth target |
| 5, `Distance` | `R32Float` | 4 | The clip position's `w`: the distance from the eye along the view's forward axis, in metres. Zero where no surface was drawn | A local read reaches colour attachments and never the depth, so the position is rebuilt from a colour target; 32 bits hold the `w` the vertex stage computed |

- **A pixel's rule** is `GBufferTexel`: `pack` states what a stage writes for a sample,
  `surface` what the lighting reads back, and `motion` the motion. A device's conversion
  to `Rgba8Srgb` and to a half float is the device's: it may differ from `pack` by one
  unit of the texel where `pack` is at a tie or the device's sRGB function rounds another
  way, which "The lit image's reference" bounds. `surface` of a texel is exact.
- **The normal's four bytes are no device's to round, where a device rounds to nearest
  or truncates.** A stage writes byte `k` of the word to its channel as the float
  `(k + 0.25) / 255` and reads a channel `v` back as `round(v * 255)`. A conversion to
  eight bits that rounds to nearest stores `k`, and so does one that truncates, since
  `k + 0.25` is a quarter above `k` and a quarter below the half; what is read back is
  `k / 255`, whose nearest whole number of 255ths is `k`. So the word a stage computed
  is the word the lighting reads on every device that rounds to nearest or truncates:
  Metal by its specification, and D3D-class hardware by its rule of 0.6 of a unit.
  Vulkan's text allows either neighbour, `k` or `k + 1`, so `cull`'s readback under
  lavapipe and on the desktops holds it there, and the specification does not ("The
  G-buffer's calls"). The target needs no blend state, no filter and no integer format.
  A readback's four bytes are `GBufferTexel::normal`, little-endian.
- **The rule has run on the M1.** The review of this facade's first fix round ran it
  with each byte at all of its 256 values: exact on native Metal, under MoltenVK 1.4.2
  and under KosmicKrisp (SDK 1.4.363.1), the largest error zero, and a rule of
  `(k + 0.75) / 255` put 16,320 of the 16,384 bytes off by one. Before the `round` a
  channel times 255 was up to 7.6e-6 from `k` on all three, so the `round` is required:
  a stage that truncated what it read would not be safe.
- **The cleared pixel** is every word zero (`GBufferTexel::CLEARED`). A surface's distance
  is above zero, since a fragment in front of the near plane has `w` above zero, so a
  distance of zero is "no surface" and `GBufferTexel::surface` gives `None` for it.
- **What the G-buffer does not hold.** The sample's `alpha`: the G-buffer stage has
  discarded by it, and the deferred path has no use of coverage after. The position: it is
  `ViewData::surface_point(extent, pixel, distance)`, the point on the pixel centre's ray
  at that `w`, which is the fragment's position but for rounding. That holds for the
  matrix `ViewData::orbit` and the latch write and for no other: rows 0, 1 and 3 of
  `clip_from_cell` are orthogonal over its first three columns and row 3 has a length of
  one, and the projection is centred, with no jitter and no off-centre frustum. A
  jittered projection is a change of that function and of the lighting's stage. The
  material: the lighting reads no `MaterialRecord`, so a surface's evaluation is in the
  G-buffer stage alone and a pixel's lighting costs the same whatever drew it.
- **The shading model** is a whole number below `SurfaceSample::MODELS`, 2048, which a
  half float holds exactly. Milestone 3 has `SurfaceSample::STANDARD` alone.
- **The 32 bytes** are within what every Apple GPU family from Apple2 on allows a pixel of
  a pass's colour attachments together, and the six attachments within the eight every
  family allows (Apple's Metal feature set tables, "Maximum implicit image block size, per
  pixel, per sample, when using multiple color render targets": 32 bytes for Apple2 and
  Apple3, 64 for Apple4 to Apple6, 128 from Apple7, which the M1 is).
- **32 bytes of imageblock is the M1's budget at a tile of 32 by 32, and this pass has
  none to spare.** Measured on the M1 at 2560 by 1440 by `reviewer-gpu`'s tile probe, a
  native Metal program of this pass's attachments that is not checked in: the pipelines
  report an imageblock of 32 bytes for this layout, the depth not among them, and the
  encoder a tile of 32 by 32; at 36 bytes and up to 64 the tile is 32 by 16; at 68 and
  more the pipeline reports none. The probe's own two draws took 0.76 to 1.15 ms of GPU
  time at 32 bytes, 1.28 ms at 36, 1.98 ms at 48 and 2.2 ms at 64. So a change of
  `Target::format` that takes the pass's colour past 32 bytes halves the tile: it comes
  to the planner before it merges, and a static assertion of `src/lib.rs` fails it
  first, whichever half it is of. The five formats' bytes with either format
  `Target::lit_format` takes are asserted to be 32. A 16-bit float lit target is such a
  change, to 36 bytes ("The lit target"), and the same block asserts that
  `Target::lit_format` refuses `Rgba16Float`, the one format of more than four bytes;
  the other formats it refuses change no byte and are held by `tests/lit_values.rs`.
- **Six attachments and five inputs.** `with_g_buffer` refuses a device whose
  `Capabilities::colour_attachments` is under six (`Unsupported`): a null device made
  with `Capabilities::LEAST`, which reports four, among them, so a null test of such a
  renderer gives its device six or more. Native Metal reports eight. A Vulkan device is
  held to four limits, each of which the specification lets be four:
  `maxColorAttachments` and `maxFragmentOutputAttachments` for the six outputs, and
  `maxPerStageDescriptorInputAttachments` and `maxDescriptorSetInputAttachments` for the
  five inputs. From `cull`'s first commit, with the suite's case, `lactose-rhi-vulkan`
  reports `colour_attachments` as the least of the four, where it reported
  `maxColorAttachments` alone and made its input set's layout for that many, so this
  check of six holds all of them ("The G-buffer's calls"); the M1's drivers report 8, 8
  and 256 or more.
- **What the bytes cost.** Where the targets are memoryless they are tile memory and are
  never stored; under MoltenVK, whose local read ends and restarts the Metal pass (D154),
  and on a desktop GPU they are 28 bytes a pixel of device memory, 103 MB at 2560 by
  1440. MoltenVK's split stores and loads every attachment of the pass, the lit target
  and the depth with the five: 36 bytes a pixel, about 133 MB each way at 2560 by 1440,
  which `reviewer-gpu` puts at about 4.5 ms on the M1. On a discrete GPU the review
  estimates 0.6 to 0.9 ms for the G-buffer's round trip through memory, and 3.5 to 5 ms
  on a desktop's integrated GPU; neither is measured. `measure-m3` records the format
  and the bytes in result file `scene-500k` (decision 5.2), from `Target`.
- **No format is added to rhi-api.** The five are formats `Format` has had since
  milestone 2. The plan's sketch held its normal in a 10-bit format and its motion in a
  two-channel half float, neither of which `Format` has: its G-buffer was 20 bytes and
  its lit target eight, 28 bytes of imageblock plus the depth and eight stored, where
  this one is 32 bytes of imageblock plus the depth and four stored. A two-channel half
  float would take four bytes from the motion target and leave the metallic factor and
  the model without a channel, which is a sixth target or a narrower normal; this facade
  takes neither. `measure-m3` records what the frame costs with these bytes. A narrower
  layout is the remedy for the frames that take the G-buffer through memory, a discrete
  GPU's and MoltenVK's, and is then a change of `Target::format`, `GBufferTexel` and one
  shader module.

### The lit target

- The lit target is the frame's own, `FrameView::target`, in the format `Shaders::target`
  names. A renderer with a G-buffer takes `Rgba8Unorm` or `Bgra8Unorm` and no other
  (`Target::lit_format`): four bytes a pixel.
- The lighting's stage writes **display-referred** values: the lit radiance times the
  frame's exposure, clamped to one, through the sRGB transfer function, as eight bits
  (`LightHeader::display`). The stage encodes, so the format has no function of its own:
  an `Srgb` format would encode twice. The alpha is one. `display` gives red, green, blue
  and alpha in that order; a readback of a `Bgra8Unorm` target holds blue first.
- **Why eight bits.** Milestone 3 has no pass that reads the lit image: no bloom, no
  exposure from the image, no tone-mapping operator beyond the clamp. A 16-bit float lit
  target would be eight bytes stored where four are, about 0.25 ms of store on the M1 by
  the plan's decision 5.2, for bits nothing reads; and it would take the pass's colour
  from 32 bytes to 36, which halves the M1's tile ("The G-buffer"). A float lit target
  and the pass that encodes it come with the first pass that reads one, which is a
  change of `Target::lit_format` and of the lighting stage's last line and of no record,
  priced at those 36 bytes and the planner's to rule on before it merges.
- A present blits or copies from the lit target with no conversion: its bytes are the
  display's.
- The clear, `shader::CLEAR`, is the texel `display` gives for no radiance, `0 0 0 255`, so
  a pixel no surface wrote and a surface that sends nothing are the same bytes.

### The standard surface

**Status: built (`cull`)**: `MaterialRecord::sample`, the surface stage's one call and the
G-buffer's packing; `SurfaceSample::lit` is `lighting`'s ("The standard model").

- **`SurfaceSample` is frozen** (decision 5.21, D177): its fields, their order, types,
  units and ranges, as its doc comments give them. It is what a surface's evaluation
  returns, what the G-buffer packs and what the lighting consumes, on the deferred path
  and on the forward one. It is never in a buffer, and no byte of a frame is its layout;
  a shader declares the same fields in the same order ("The G-buffer's shader
  interface"). A change to it is a cook break for every cooked surface.
- **The order is frozen, and it is the order of the type's declaration**, which a
  shader's struct follows. The host's type is `repr(C)` for that alone: its offsets then
  follow the declaration, which the default representation does not promise, so a build
  can hold the order by them.
- **It stands whether `docs/proposals/artist-surfaces.md` is adopted or declined.**
  Adopted, a cooked surface is one more case that returns a `SurfaceSample`, and a second
  lighting model is a value of `model`. Declined, the standard surface is the only case
  and the type is its return value. No field is the proposal's alone: `model` is what a
  second model needs whoever writes its surface, and until one exists the lighting shades
  every model as `SurfaceSample::STANDARD`.
- **The cooked switch is one function of one shader module**,
  `SurfaceSample surface_sample(uint surface, SurfaceInput input)`, whose body is a
  `switch` on `surface` with case zero, the standard surface, and a default that is the
  same case. The fragment stages of the G-buffer and forward pass types call it once,
  with `MaterialRecord::surface`; no other line of any stage reads that field. The
  depth-only stage does not call it: it works out the standard surface's `alpha` itself,
  which is the switch's while `Renderer::admit` refuses every surface but zero.
  `Renderer::admit` refuses a material whose surface is not zero ("The scene's errors"),
  so the default is not reached at milestone 3.
- **What the spike of decision 5.21 changes** is that function's body, in a generated
  copy of the module, and nothing else: a switch of more cases is another body for one
  call whose callers, G-buffer, lighting and records stay as they are. No function
  table is among the bodies: the pinned Slang makes none for either backend.
  `SurfaceInput` is the standard surface's and is not frozen: what a cooked surface
  reads is for the proposal that brings one, and a change to it changes the call's
  second parameter and what each of its two callers fills, and no byte of a frame.
- **The freeze is held by a build.** `tests/lit_consumers.rs` destructures a
  `SurfaceSample` into its eight fields with each one's type, and asserts its 56 bytes
  and each field's offset, so a field added, removed, renamed, retyped or moved fails
  the crate's tests to compile.
- **The standard surface** is `MaterialRecord::sample`, and case zero is its
  transcription, in 32-bit floats:
  - `base_colour` is the record's factor times the base texture's sample, and `alpha` the
    factor's fourth times the sample's, each clamped to zero to one.
  - `roughness` is the factor times the surface texture's green, `metallic` the factor
    times its blue, each clamped to zero to one; `occlusion` is `1 + occlusion * (red -
    1)`. `emissive` is the factor times the emissive texture's sample.
  - The normal: with the normal texture's sample `s`, `m = (s * 255 - 128) / 127`, `m.x`
    and `m.y` times `normal_scale`, and the frame `[t, b, n]`, `normal = normalize(m.x * t
    - m.y * b + m.z * n)`, and `n` where that sum's squared length is not above zero. The
    flat normal's texel, `128 128 255`, gives `n`. Green points against `v`, as glTF's
    normal textures have it and as `Vertex::uv`'s `v` runs down.
  - `model` is `SurfaceSample::STANDARD`.
- **The frame comes from screen-space derivatives; a vertex has no tangent** (D177).
  `Vertex` stays 32 bytes and `Mesh`'s format version stays. With `P` the fragment's
  position relative to the camera's cell, `uv` its texture coordinate and `n` the unit
  normal interpolated from the vertices' (each turned by its instance's rotation):

  ```text
  dp1 = ddx(P)        dp2 = ddy(P)        duv1 = ddx(uv)      duv2 = ddy(uv)
  dp2perp = cross(dp2, n)                 dp1perp = cross(n, dp1)
  T = dp2perp * duv1.x + dp1perp * duv2.x
  B = dp2perp * duv1.y + dp1perp * duv2.y
  k = sign(dot(dp1, dp2perp)) * inversesqrt(max(dot(T, T), dot(B, B)))
  t = T * k           b = B * k
  ```

  and `t` and `b` zero where that maximum is zero. `t` is along the texture coordinate's
  `u` and `b` along its `v` whichever way a backend's `ddy` runs and whichever face is
  seen: the sign of the determinant, `dot(dp1, dp2perp)`, is what makes it so. The cost
  is four derivatives and two cross products a fragment and a frame that is the
  triangle's, not a smoothed one; a mesh that needs an authored tangent needs a wider
  `Vertex` and a format version, which no asset of milestone 3 has.
- **A back face of a `Pipeline::TWO_SIDED` pipeline** (`SV_IsFrontFace` false) has its
  sample's normal reversed after the texel is applied: the frame is the front face's,
  `[t, b, n]` with `n` as the vertices have it, the surface returns the front face's
  sample, and the stage then negates `sample.normal`, each component, and nothing else.
  That is glTF's rule for a double-sided material, whose back face has its normal
  reversed before the lighting is evaluated, and the value the Khronos sample viewer
  computes by negating `t`, `b` and `n` together. Negating `n` alone before the frame is
  built is another value: `t` and `b` do not turn with `n`, so the texel's tilt in the
  plane would be mirrored. The reversal is the stage's and not the surface's, so every
  surface of the switch has one rule and none is told which face it is on; the host
  applies it after `MaterialRecord::sample` ("The lit image's reference"). A pipeline
  without the axis draws no back face.
- **Alpha.** The surface returns `alpha`; the stage compares it with
  `MaterialRecord::alpha_cutoff` and discards. A surface never discards.

### Motion

**Status: built (`cull`).** The motion is a target of the G-buffer and no pass of its own
(architecture section 12.5). Nothing reads it at milestone 3: it is written so that the
G-buffer's bytes and the frame's cost are the ones a reader will find.

- **The value** is `MotionView::motion(now, before)`: the fragment's position in clip
  space after the division, less the position the same point of the same instance had in
  the frame before, `x` right and `y` up, two to the target's whole width or height. Zero
  where the earlier position's `w` is not above zero.
- **Its range in the target.** A half float holds a motion to a sixteenth of a pixel at
  2560 across for a motion under 64 pixels, and is finite to 65504 either way, where two
  is the whole target. A point that was close to the earlier camera's plane, with an
  earlier `w` just above zero, has a motion past that, so the stage clamps each
  component to 65504 either way before it writes (`GBufferTexel::pack`): no texel holds
  an infinity, and none holds a value that is not a number, since the current `w` is
  above the near plane's and the earlier one is tested. Nothing reads the target at
  milestone 3; its first reader says what it does with a motion of many target widths.
- **The earlier position** of a vertex is `before.clip(earlier.apply(vertex))`, with
  `before` the camera of `MotionView` and `earlier` its instance's
  `SceneInstance::drawn(fraction - step, before.cell)`: the same line of the place and
  turn streams, read at the fraction the frame before was drawn at. Where a tick turned
  between the two frames that fraction is below zero and the line is carried back past
  its previous placement, which is the placement of a tick ago exactly and of the frame
  before only as far as the instance's velocity did not change at the tick.
- **`MotionView`** is 88 bytes after the `ViewData`, at byte 208 of the camera buffer,
  which is 296 bytes in a renderer with a G-buffer. `before` is the camera the last frame
  ended by `submitted` latched, and `step` is `MotionView::step` of that frame's fraction
  and this one's. In a renderer's first frame, and in the first after `torn`, `before` is
  the frame's own camera and `step` is zero, so every motion is zero.
- **`MotionView::step`** is `now - before` where that is above zero and `now - before +
  1` otherwise. The renderer is given a fraction and no tick, so a frame whose fraction
  rose while a tick or more also turned reads less motion than there was, and one more
  than a tick after the frame before reads at most a tick's. The client's fixed-frame
  mode draws every frame at one fraction a tick apart and has a step of one.
- **A skinned vertex's motion is its instance's and the camera's, and not its bones'.**
  The pre-pass's output holds the current pose alone ("Skinning"), and `skin` keeps no
  pose of the frame before: `vertex` above is the vertex the stage read, in both
  positions. A reader of the motion target that needs a limb's own motion brings a second
  output range and a pre-pass over the palettes of the frame before, which is a change of
  `SceneDesc` and of `skin`'s stage and of no record here.
- A static instance's two placements are equal, so its motion is the camera's.

### Lights

**Status: built (`lighting`).**

- **A frame is handed its lights.** `Renderer::lights(&LightSet)` is called between `open`
  and `prepare`, on the job that calls `palette`, after the writers are dropped. It
  writes a `LightHeader` and then a `LightRecord` for each light, in the set's order,
  into the open region's light buffer. The last set a frame is given is the one it is
  lit by, whole; a frame given none is lit by `LightSet::NONE`, which `prepare` writes.
- **Nothing is kept from one frame to the next.** The renderer has no table of lights and
  no slot for one: the caller gives every frame its lights from the snapshot it draws,
  each at the placement the frame's fraction draws it at (`PlacedLight::transform`),
  which the caller interpolates from the snapshot's pair (`PresentFrame::transform`). A
  light that left the snapshot is not in the next set.
- **The order is the caller's, and it is the keys'.** The renderer writes records in the
  set's order and adds none of its own. Which light a full frame leaves out, and which a
  full bin does, is decided by that order, so the caller hands lights in ascending
  `StableKey` order, as `PresentSnapshot::rows::<Light>` yields them (present-api): the
  image is then a function of the snapshot and of nothing a layout or an allocation
  chose.
- **A light becomes a record by `LightRecord::of`**, stated once there: the position is
  the transform's cell and offset, so a light is exact however far its cell is from the
  world's origin; the colour is `Light::color`, a channel below zero as zero, times
  `Light::intensity`, in candela; a spot's direction is its entity's local `-Z` turned by
  the rotation; and the cone's two angles become `cone_scale` and `cone_offset`, so no
  shader evaluates a cosine of an angle. A light that lights nothing (a range, an
  intensity or an outer angle that is not above zero or not finite, no colour, a
  rotation of no length) has no record and is counted in `LightStats::unlit`. The rule is
  the record's own: it holds again after the casts, so a range whose square rounds to zero
  as an `f32`, or a colour that rounds to zero, lights nothing, and a range above the
  largest `f32` is the largest.
- **The capacity** is `GBufferDesc::lights`, at most `LightRecord::MAX`, 1024. Lights
  beyond it are left out, the last of the set first, and counted in
  `LightStats::dropped`; with no region open every light is. `given` is `lit + unlit +
  dropped`. Nothing grows. `dropped` holds both causes in one count, and the caller
  knows which, since `open` told it whether a region is open.
- **The capacity is a pool of the report** (decision 5.14: a capacity chosen at load has
  its high-water mark and its refusals counted). `Renderer::memory` gives `Pool::Lights`:
  `capacity`, `GBufferDesc::lights`; `used`, the records of the set the last prepared
  frame is lit by, `LightStats::lit` of that set; `peak`, the most `used` was; and
  `refused`, the lights the capacity left out: the `dropped` of every call made with a
  region open, added up since the renderer was made. `Renderer::scene_stats` gives the
  same number as `SceneStats::lights_dropped`, and the two are equal at every moment.
- **A set handed over with no region open is no refusal.** Its `LightStats::dropped` is
  every light of the set, and it adds nothing to `refused` or to `lights_dropped`: no
  capacity turned those lights away, `prepare` is refused until a region is open, and a
  count that held them would rise with every frame a lagging device made wait, whatever
  `GBufferDesc::lights` is. A call of `lights` that returns an error adds to no count
  either, and a second set given to one frame with a region open adds its `dropped` as
  the first did. So `memory-m3` and `budgets` read the lights as they read every pool:
  a `refused` above zero says that `GBufferDesc::lights` was too small for a set a
  frame was handed, and nothing else, and a frame that left lights out for the capacity
  is counted whether or not its caller kept the call's `LightStats`.
- **A region's light buffer** is `LightHeader::BYTES + lights * LightRecord::BYTES` bytes
  of `MemoryClass::Upload`, written in place as the ring is and read by the frame the
  region is sealed for; it counts in `MemoryReport::upload_bytes`. The bin table is one
  `MemoryClass::Device` buffer of `LightBin::TABLE_BYTES`, 1,769,472, made with
  `COPY_SOURCE`, and counts in `device_bytes`.
- **The ambient radiance and the exposure** are the frame's, in the header. Milestone 3
  has no sky, no probe and no shadow: a surface reflects the ambient by its base colour
  and its occlusion whatever its normal, and a light reaches every surface in its range.
- **The frame with no light** of decision 5.2 is a frame given `LightSet::NONE` or no
  set: the binning runs over zero records, every bin's count is zero, and the lighting's
  stage reads one word of a bin for each pixel a surface wrote.

### The bins

**Status: built (`lighting`).** Lights are binned on the GPU, in camera-cell-relative space, after the
latch (architecture section 12.5): the binning is a compute pass that reads the latched
`ViewData` from the camera buffer and each record's cell and offset.

- **The grid** is fixed to the view: `LightBin::COLUMNS`, 32, by `LightBin::ROWS`, 18,
  across the target, whatever its extent, and `LightBin::SLICES`, 24, deep: 13,824 bins.
  A column spans a sixteenth of clip space's `x` after the division and a row a ninth of
  its `y`; the rows run top to bottom. A slice begins at each power of two metres and at
  one and a half times each: slice 0 is every distance below `LightBin::NEAREST`, 0.1875
  m, and slice 23 every distance from 384 m (`LightBin::depths`).
- **The table** is `LightBin::COUNT` entries of `LightBin::BYTES`, 128: a count, then 31
  indices of the frame's records. Bin `(column, row, slice)` is entry `LightBin::index`.
- **The binning** is one dispatch of 216 groups of `shader::BIN_GROUP`, one invocation a
  bin. An invocation walks the frame's records in order, tests each by
  `LightRecord::bins`, writes the index of each light listed while fewer than
  `LightBin::LIGHTS` are, and writes the count of all listed. So a bin's indices ascend,
  and no two invocations write one word of the table. The words of a bin from
  `min(count, 31)` on are not written and hold whatever an earlier frame left. The one word
  two invocations reach is the count of the bins that overflowed (below), by an atomic add
  whose order nothing depends on.
- **The rule**, `LightRecord::bins`, tests the light's sphere, of its range, against each
  of the bin's six planes in turn, with no division by a computed value and no square
  root. A light is listed in every bin its sphere reaches and in some it does not, at a
  corner; in exact arithmetic it is never left out of one it reaches.
- **The pixel's bin** is `LightBin::of`: the column and the row of the pixel's centre, in
  integers, and the slice of the G-buffer's distance, from the float's bits
  (`LightBin::slice`). A host and a device agree on it for every pixel and every distance
  above zero; no logarithm is taken.
- **The slice** is `min(max(bits >> 22, 248) - 248, 23)`, with `bits` the distance's 32
  bits: the larger is taken before the subtraction, or the stage holds `bits >> 22` as a
  signed integer. `bits >> 22` is 248 at 0.125 m and less below it, so a stage that
  subtracts first in unsigned arithmetic wraps every nearer distance to slice 23. The
  client's near plane is at 0.1 m: a surface between it and 0.125 m is in slice 0, with
  every other distance below `LightBin::NEAREST`. `LightBin::slice` is built, and
  `tests/lit_values.rs` holds it at 0.1 m, just below 0.125 m and at each slice's ends.
- **What the image owes the bins.** The lighting's stage sums the records its pixel's bin
  lists, in ascending order, by the model of "The standard model". A record the bin does
  not list adds nothing there in exact arithmetic: the surface's point is inside the bin,
  so a light whose sphere misses the bin is out of range of the point. So the lit image
  is the one that sums every record, but for two things:
  - **Rounding.** A rounding of the rule can leave a light out of a bin only where its
    sphere is within that rounding of touching one of the bin's planes, so the point is
    within that rounding of the light's range, where the model's window is within the
    square of it of zero and has no slope. This is why the window is the one it is.
  - **Overflow.** A bin the rule lists more than 31 lights in lights its pixels by the
    first 31 in the records' order and not by the rest. Its count says so:
    `LightBin::count` above `LightBin::LIGHTS`. How many bins of a frame did is reported
    (below); which, and by how much, is the table's to say, which a caller reads back
    through `LightingFrame::bins` by a copy pass of its own, as `measure-m3` does for the
    frame under 256 lights. A bin's 31 is the record's layout, 128 bytes, and no capacity
    chosen at load: no file can move it, so no pool of the memory report has it, where
    `GBufferDesc::lights` has one ("Lights").
- **The bins that overflowed are reported**, as `CullReport::bins_overflowed`, which D194
  asks for. An invocation that lists more than 31 lights adds one, atomically, to a word of
  the cull's counters (byte 136), so a bin counts once a frame whatever its lights past 31.
  - *Whose bins.* One frame's, of its one view. The cull's reset, the first dispatch of the
    cull's pass, zeroes the word with the other counters in every frame, whatever the frame
    before it left, and each frame copies its own counters to its own region's report. So
    no two frames add into one another, nor do two regions. A frame of two views, which
    this crate does not have, would add both views' bins into one count unless each had
    counters of its own.
  - *When it is read.* `open` reads it with the cull's counters, once the region's point is
    reached, with no wait of its own. It is then of a frame one to `RendererDesc::regions`
    behind the frame being prepared. `cull_report` is the latest report, so where one `open`
    finds two regions reached the earlier frame's count is not seen. On a renderer without
    the lighting, and on null, which runs no stage, it is zero.
  - *What is kept.* `SceneStats::bin_overflow_frames` counts the frames, not the bins, that
    overflowed one since the renderer was made. It is added to where each region's report is
    read, so an `open` that finds two counts both, and an overflow of one frame that no
    caller polled for is still told: `lactose-app-client` logs `scene_stats` as its frames
    end. The bins themselves have no sum, since the same bin past 31 in each of a thousand
    frames would be a thousand.
  - *Its order.* The binning declares the counters written, after the compaction's read and
    before the report's copy, so the graph records the barriers ("The cull chain's hazards",
    rows 17 and 18) and the renderer writes none. Among the adds none is needed either: each
    is atomic, on one word, and nothing in the pass reads the sum. Slang emits it relaxed on
    both backends: `atomic_fetch_add_explicit` with `memory_order_relaxed` in the MSL, and
    `OpAtomicIAdd` of device scope with no memory semantics in the SPIR-V. So the add makes
    nothing visible by itself. On Vulkan the transition to `CopySource` makes the sum visible
    to the copy; on native Metal the hazard tracking of the counters does, a tracked buffer
    that each encoder declares.
  - *Its cost* is one atomic add for each bin that overflows, in a dispatch the frame has. It
    takes no pass, no pipeline and no buffer.
- **Its cost** is `LightBin::COUNT` times the frame's records in sphere tests: 3.5 million
  at 256 lights. The grid is coarser across the target than the plan's sketch, which
  binned by 16-pixel tiles, and has depth where the sketch had none; `lighting` reports the
  binning's time as steering, and `scene-500k` records the whole frame with no light and
  under 256.

### The standard model

**Status: built (`lighting`).** `SurfaceSample::lit` is the host's statement and the lighting stage's
loop its transcription, in 32-bit floats, sums in the records' order. `point` is the
surface's position and `eye` the view's, each relative to the camera's cell.

```text
v  = normalize(eye - point)        nv = max(dot(n, v), 1e-4)
al = max(roughness, 0.045)^2       cd = base_colour * (1 - metallic)
f0 = 0.04 * (1 - metallic) + base_colour * metallic

for each record:
  t  = record.relative(camera.cell) - point       d2 = dot(t, t)
  skip where d2 >= range^2
  l  = t / sqrt(d2)                nl = dot(n, l)
  skip where nl <= 0
  h  = normalize(l + v)            nh = saturate(dot(n, h))    vh = saturate(dot(v, h))
  D  = al^2 / (pi * (nh^2 * (al^2 - 1) + 1)^2)
  V  = 0.5 / (nl * (nv * (1 - al) + al) + nv * (nl * (1 - al) + al))
  F  = f0 + (1 - f0) * (1 - vh)^5
  w  = saturate(1 - (d2 / range^2)^2)^2
  c  = saturate(dot(direction, -l) * cone_scale + cone_offset)^2
  sum += (cd / pi + D * V * F) * colour * (w * c * nl / max(d2, 1e-4))

radiance = emissive + ambient * base_colour * occlusion + sum
```

- It is Lambert's diffuse term and a GGX specular one with the height-correlated
  visibility's usual approximation and Schlick's Fresnel term: the model glTF's
  metallic-roughness materials are authored for, which is what `Material` holds.
- A light's `colour` is in candela and its radiance falls with the square of the
  distance; the window takes it to zero at the range with no slope, so a light's edge is
  not seen and a bin's rounding is not either ("The bins"). A point light's cone term is
  one, by a `cone_scale` of zero and a `cone_offset` of one.
- `SurfaceSample::ROUGHNESS_MIN`, 0.045, bounds the specular term: below it `al^2` leaves
  the bits a half float and a 32-bit `D` hold.
- The ambient term reflects by the base colour and the occlusion alone, for a metal as
  for a dielectric: milestone 3 has no environment to reflect.
- `alpha` is not read. A `model` other than `SurfaceSample::STANDARD` is shaded as it.
- The texel is `LightHeader::display(radiance)` ("The lit target").

### The lit image's reference

**Status: built (`lighting`).** What `lighting` compares a device's lit image with: the plan's "lit
image of 16 lights over a reduced scene ... compared with a reference shaded on the host at
pixel centres".

- **The reference** is built on the host from what the frame was given and from no device
  output. A rasteriser over the scene's triangles, placed by `SceneInstance::drawn`,
  `DrawnInstance::apply` and `CameraData::clip` in 64-bit floats, finds for each pixel
  centre the nearest triangle that covers it, and there the interpolated normal, texture
  coordinate and clip `w`. The pixel's bytes are then, in the host's 32-bit functions:

  ```text
  sample = material.sample(input)                      the standard surface
  sample.normal = -sample.normal                       on a back face, and there alone
  texel  = GBufferTexel::pack(sample, motion, w)       what the G-buffer holds
  read   = texel.surface()                             what the lighting reads
  point  = view.surface_point(extent, pixel, texel.distance)
  bytes  = header.display(read.lit(point, view, header, records))
  ```

  with `records` every record of the frame, `LightRecord::of` of each light in the set's
  order, and `view` the latched `ViewData`. A pixel no triangle covers is the clear. The
  second line is the stage's reversal of "The standard surface", for a triangle of a
  `Pipeline::TWO_SIDED` pipeline that the rasteriser finds wound away from the eye. It is
  the facade's rule written twice, so the reference cannot show it wrong: `cull` holds
  it against values worked by hand ("The G-buffer's proof").
- **Where it is compared** is milestone 2's margin: at the pixels whose centre is a
  quarter of a pixel or more inside or outside every edge of every triangle as projected,
  so that no pixel's coverage or nearest triangle turns on a rasteriser's rounding.
- **The tolerance** is `LIT_TOLERANCE`, 2, in each channel of 255, at every compared
  pixel. One is the texel's own rounding: the device and the host each round a value to
  eight bits, and values a rounding apart can fall on either side of a half. The other is
  what the device computes before that rounding and the host does not compute the same
  way: its interpolation of the normal, the texture coordinate and `w`, its conversions
  into the G-buffer's formats ("The G-buffer"), and its `pow`, `sqrt` and `normalize`,
  none of which a device rounds as IEEE 754 rounds. The sRGB function's slope is at most
  12.92, at black, so a difference of a hundred-thousandth of the display's range before
  it is still far below one unit; the second unit is the margin for where the two add.
- **What keeps it at two** is the reference scene's, which `lighting` builds: materials
  with no texture but the two defaults, so that no filter is compared; a roughness of
  0.25 or more, since a sharper highlight multiplies a difference in the normal by the
  slope of `D`; no bin over `LightBin::LIGHTS`, which the test asserts from a readback of
  the table; and an exposure under which no compared channel is clamped for the device
  and not for the host. A scene outside those is not held to the tolerance.
- **Its base colours are texel centres.** A unit of the `Base` target is not a unit of
  the display: a lit channel is the base colour times the light, so where the device's
  conversion to `Rgba8Srgb` and `pack` fall on either side of a half, the one unit
  between them reaches the display as about `o / c` units, with `c` the base colour's
  encoded value and `o` the lit channel's, which is above one wherever the light is
  brighter than the surface is dark. The tolerance's two units do not hold that. So each
  base-colour factor of the reference scene is the linear value of a texel's centre,
  `srgb_to_linear(k / 255)` for a whole `k`, and each occlusion a whole number of 255ths,
  which with the default textures it is, at one: the device and `pack` then store the
  same `Base` texel, and no rounding of that target enters the comparison. The test
  asserts both of each material it builds.
- **The 16 lights** are the plan's count: point and spot lights among them, each reaching
  some compared pixel, some sharing a bin, and at least one in a cell that is not the
  camera's, since a build that ignores a record's cell draws the reference's image where
  every light is in the camera's. The same scene with `LightSet::NONE` and no ambient is
  the frame with no light.
- **A compared pixel differs from its neighbour.** A build that rebuilds the position a
  pixel off draws the reference's image moved by a pixel, which a smooth image hides
  within the tolerance. So the test asserts, from the reference alone, that some
  compared pixel differs in some channel from the compared pixel beside it by more than
  `2 * LIT_TOLERANCE + 1`, along each axis: the scene has a light's edge, a spot's cone
  or a highlight that makes one.
- **Criterion 1(c)** compares the client's frame of the reduced scene with a reference
  rasterised on the host. It stays an exact comparison where that scene's materials are
  emissive alone, each channel zero or one, with no light, no ambient and an exposure of
  one: every value on the path is then exact in its format and the texel is 0 or 255.
  The plan's reduced scene of 64 instances is given those materials by `lighting`'s
  device test, which builds it, and by `client-stream`, which draws it in the client's
  fixed-frame mode; a lit reduced scene is held to `LIT_TOLERANCE` instead.

### The pipelines made at load

- **The 48** of architecture section 12.5 are `PassType::PIPELINES`: three pass types by
  the sixteen axes of `Pipeline`. `with_g_buffer` makes all of them where it is given the
  lighting, with the lighting's one graphics pipeline and the binning's one compute
  pipeline: 50 beyond `with_scene`'s. Without the lighting it makes the G-buffer's
  sixteen alone. None is made after it returns.
- **Each pass type is two cooked stages**, specialised sixteen times by
  `shader::AXES_CONSTANT`, a `u32` that is `Pipeline::index`: a stage tests an axis as a
  constant, and a driver compiles the branch away. A stage that turns a cell into metres
  also takes `shader::CELL_SIZE_CONSTANT`, as milestone 2's vertex stage does: each pass
  type's vertex stage, the forward's fragment stage, the lighting's fragment stage and the
  binning.

  | Pass type | Colour targets | Depth | Fragment stage | Bound at milestone 3 |
  |---|---|---|---|---|
  | `PassType::GBuffer` | All six: the lit target with an empty write mask, the five with every channel | `Less`, written | Every pipeline | The geometry pass |
  | `PassType::DepthOnly` | None | `Less`, written | The eight with `Pipeline::ALPHA_TESTED`; the other eight have none | Never: no shadow and no cascade |
  | `PassType::Forward` | All six, as the lighting's: the lit target with every channel, the five with an empty write mask | `Less`, not written | Every pipeline | Never at milestone 3: rhi-api has no blend state. When one is, in the geometry pass, after the lighting's draw |
  | The lighting | All six: the lit target with every channel, the five with an empty write mask | `Always`, not written | Its one | The geometry pass |

  The colour targets are `ColourTargets::of` and `ColourTargets::lighting`, the depth
  state `PassType::depth`, and the cull state `Pipeline::cull`, built, so that a provider
  and a test make a pipeline that fits the pass from the same values.
- **The forward sixteen** are made for the geometry pass's six attachments: the lit
  target written and the five masked, as the lighting's pipeline is. A forward surface is
  tested against the depth the G-buffer's draws wrote, and that depth is the geometry
  pass's alone: it is memoryless where the device allows and is gone when the pass ends,
  so a pipeline of one colour target would fit no pass that has it. Their draws go after
  the lighting's draw ("The geometry pass", step 4). A forward fragment stage reads no
  input (`inputs` is zero), so it is no reader of the five and needs no local read of its
  own. They are made without a blend state, since `lactose-rhi-api` has none, and gain
  one in the change that gives that crate its blend state, which is the lane's that
  first draws a transparent surface. Until then they are made so that the pipeline count
  and the creation time `measure-m3` and `surface-dispatch` read are the 48's, and no
  frame binds one.
- **The count against the budget.** A renderer with the lighting and every stage of the
  scene holds 59 pipelines of section 12.5's 96 before a provider's: 50 graphics
  pipelines, which are the 48, the lighting's and milestone 2's triangle pipeline, and
  nine compute pipelines, which are the scatter, the tag, the vacate, the pre-pass, the
  cull's four and the binning. `Device::pipeline_stats` read before and after
  `with_g_buffer` gives the count and the creation time.

### Providers in the geometry pass

**Status: built (`cull`, `lighting`).** How a `RenderFeature` provider draws a
surface that is lit with the scene: terrain first.

- **A provider's lit draws are inside the geometry pass.** A pass of the provider's own
  that wrote the G-buffer would end the renderer's pass before the lighting read it: the
  targets would be stored and loaded between the two, which is the frame decision 5.2
  does not draw on Metal. So `RenderFeature::geometry`, a defaulted method, is called for
  each provider before the renderer declares the pass, and collects into `GeometryDraws`
  the buffers the provider's draws use (`buffer`), the heap slots they sample (`slot`)
  and a recorder (`record`). The recorder runs once, on the job that records the pass,
  after the scene's draws and before the local read, in registration order.
- **In `geometry` a provider declares what its draws need first**: it imports its buffers
  into the frame, and may declare a compute or copy pass that fills them, which is then
  before the geometry pass in graph order; a pass of its own that draws is `declare`'s.
  `FrameDecl` is the one `declare` is given.
- **A provider names only its own buffers.** The geometry pass names the camera buffer in
  every frame, whatever is resident ("The geometry pass"), and `GeometryDraws::declare`
  names `view.camera` with `BufferAccess::Read` as that pass does. So a provider's stage
  reads the view through the address of `FeatureView::camera`, which its recorder
  pushes, and the provider names the camera nowhere: `GeometryDraws::buffer` with it, or
  with any buffer the pass names already, names a buffer twice, which the frame's
  compile refuses, in the provider's own test as in a renderer's frame.
- **A provider's recorder** is handed a `GeometryRecorder`: the calls that bind, push and
  draw, each of `RenderRecorder`'s draws among them, `draw_indexed_indirect_count` on a
  device that reports `Capabilities::indirect_count`, and no local read, viewport or
  scissor. Each pipeline it binds is made by the
  provider with `ColourTargets::of(PassType::GBuffer, lit)` and `PassType::depth`, so its
  formats are the pass's; its fragment stage writes all five targets by
  `GBufferTexel::pack`'s rule, through the shader module the renderer's stages write
  through, and a distance above zero. A provider's stage that leaves a target unwritten
  leaves that pixel's texel undefined for the lighting. The push block is the pass's,
  and a recorder relies on none of it: the renderer pushes its head only before a
  resident mesh's first draw, so a frame with no resident mesh, and a provider's own
  test, hand a recorder a block nothing has written. A recorder pushes every byte its
  stages read, the camera's address among them, and leaves the block as it likes.
- **Its heap slots** are among `HeapLayout::caller`'s, which the client divides and hands
  it; the provider keeps each image in `SampledRead` for the pass and names the slot with
  `GeometryDraws::slot`. The renderer gives a provider no slot of its own range.
- **`FeatureView::g_buffer`** names the five targets in the view a provider's `geometry`
  and `declare` are handed, and is `None` in a frame with no G-buffer. A provider that
  names one in a pass of its own makes it a kept use after the geometry pass, with the
  cost "The geometry pass" states under "Memory". No provider of milestone 3 does.
- **A provider's own passes** (`RenderFeature::declare`) are declared after the geometry
  pass, as before, and draw over the lit target with `Load::Keep`: an overlay, the UI.
  `RenderFeature::declare` stays infallible: a provider that cannot draw declares nothing
  and reports through its own surface.
- **A provider's test** needs no renderer: `FeatureView::new(..).with_g_buffer(targets)`
  over transients it declares itself, `GeometryDraws::new`, its own `geometry`, and
  `GeometryDraws::declare`, which declares a pass of those draws alone over the six
  attachments and the depth, each cleared, with no scene's draw, no local read and no
  lighting.
- **What arrives with a region reaches a provider through its caller.** `Renderer::admit` and
  `Renderer::release` reach the scene alone. A provider that draws what a region brings, as the
  terrain draws a region's tile, is handed the same `RegionArrival` by the client, through
  `Renderer::feature_mut`, in the turn that hands it to `Renderer::admit`, and is told of the
  region's release and of each frame's `submitted` or `torn` beside the renderer's ("Features").
  Its buffers are its own to order against frames in flight: by the graph's transitions where a
  frame's pass writes them, and by the reached point of the frame that read them where the host
  does.
- **Criterion 1(a)** counts no draw of a provider's.

### The G-buffer's concurrency

- **Nothing new is shared between threads, and nothing here takes a lock.**
  `Renderer::with_g_buffer` and `Renderer::lights` take the renderer whole (`&mut`), on
  the job that calls `palette`. A region's light buffer is written by that job while the
  region is open and read by the device in the frame it is sealed for, as the ring is
  ("Regions"). The bin table is written by the binning's pass and read by the geometry
  pass of the same frame, which the graph orders by the table's transition from
  `ShaderWrite` to `ShaderRead` between the two. The binning also adds to the cull's
  counters, which the frame's report copy then reads, ordered the same way.
- **The bin table is one buffer for every frame**, as the cull's outputs are, and the
  order in which frames are submitted orders nothing a device executes. The next
  frame's writes come after this frame's reads by the table's import: in every frame it
  is imported from `Undefined` on the graphics queue, which keeps its bytes, with `last`
  `ShaderRead`, and the import's opening transition, to `ShaderWrite` for the binning,
  has every earlier command as its source scope (rhi-api, "States"). That is hazard 10
  of "The cull chain's hazards", and as there native Metal holds it by its hazard
  tracking of a tracked buffer that each encoder declares. A region's light buffer is
  imported the same way, to `ShaderRead`, and no pass writes it.
- **The lighting's barriers dropped** (`tools/xtask/barrier-mutations.py`, each with its
  declaration kept). One run can fail: `lighting-local-read`, the Vulkan encoder's local
  read returned before its barrier. Three are recorded only, as G5 of `renderer-impl`
  rules. `lighting-bins`, the table's transition from `ShaderWrite` to `ShaderRead` dropped
  with the binning made to lag: the transients' and the depth's imports from `Undefined`
  ride in the same call and leave the binning a full execution dependency before the
  fragment stage, so the dropped entry loses only the write's visibility to that stage's
  read, and the declaration it comes from is held on null
  (`scene_frames::geometry::lighting::the_lit_pass_reads_the_five_locally_and_names_the_lights_once`,
  which lists `cheddar::bins` among the geometry pass's buffers, each read). And
  `lighting-bins-across-frames` and `lighting-lights`, of hazard 10's class. A recorded
  run still runs on every driver, and a catch on a desktop is recorded as a catch.
- **`declare` stays `&self`.** It reads the region's light buffer and the camera kept
  for the motion, which `lights`, `latch`, `submitted` and `torn` write under `&mut`.
- **`GeometryDraws` is `Send`** and each recorder it holds is `Send`, since the graph
  records a pass on a job of its choosing (graph, "Recording"); `src/lib.rs` asserts it.
  A provider's recorder borrows the provider for the declaration's life and nothing
  longer. The plain types (`Target`, `PassType`, `ColourTargets`, `SurfaceSample`,
  `SurfaceInput`, `GBufferTexel`, `MotionView`, the lights' records and counts, the
  frames' ids) are `Send`, `Sync` and `Copy`, asserted beside it.

### The G-buffer's errors

| Call | Error | When |
|---|---|---|
| `with_g_buffer` | `with_scene`'s | As there |
| | `InvalidData`, naming the field | A scene with no shaders or no cull's stages; `lights` above `LightRecord::MAX`, or not zero without the lighting; a cooked stage that does not meet "The G-buffer's shader interface" |
| | `Unsupported` | A device whose `Capabilities::colour_attachments` is under `Target::COUNT`, six, which from `cull`'s first commit is the least of a Vulkan device's four limits ("The G-buffer"); a `Shaders::target` that `Target::lit_format` refuses |
| | The device's | For a pipeline or a buffer. After any error nothing is left made |
| `lights` | `Unsupported` | A renderer with no lighting |
| | `InvalidData`, naming the field | An ambient channel that is not finite or is below zero; an exposure that is not finite or is not above zero. The frame keeps the set it had |

- Nothing of the G-buffer or the lights panics on data. `GeometryDraws::declare` panics
  where its view has no G-buffer, which is a test's mistake.
- What does not fit is a value and a count: a light beyond the frame's capacity is
  `LightStats::dropped`, and is counted in `Pool::Lights`' `refused` and in
  `SceneStats::lights_dropped`; a light handed over with no region open is `dropped`
  and in neither of those two; a light beyond a bin's is in the bin's count, the bin in
  `CullReport::bins_overflowed` and the frame in `SceneStats::bin_overflow_frames`.
- A light is never an error: one that lights nothing is `unlit`.
- `declare` and `latch` return for the G-buffer only what they return already.

## The shader interface

Three stages, cooked by RICOTTA for each target and handed over as `Shaders`: the entries
`cs_main` of `shaders/renderer/scatter.slang` and `vs_main` and `fs_main` of
`shaders/renderer/triangle.slang`, which import the records from
`shaders/modules/lactose/renderer.slang`, cooked as `renderer/scatter.cs_main` and so on.
Each is a transcription of the host's statement of its rule: `SceneInstance::scatter` and
`free`, and `drawn`, `CellTransform::apply` and `CameraData::clip`. Every buffer
is reached through a device address in the push block; no stage uses the heap, whose first
two slots `lactose-app-client`'s present side holds (`HEAP`): milestone 2 has no allocator
for the heap's slots, so what first writes the heap here takes slots from the third on, or
brings the allocator. A shader
reads `SV_VulkanVertexID` and `SV_VulkanInstanceID` (rhi-api, "Pipelines and the cooked
shader format").

**Records.** Each record is laid out as "Formats" gives it, and declared so that the layout
is valid under Vulkan's standard rules for a physical storage buffer, with no
`scalarBlockLayout`, which rhi-api's required set does not have. So a placement is written
as arrays of 4-byte scalars and never as vectors, and no record holds a vector or matrix
member at an offset its standard alignment does not allow:

| Record | As a shader declares it | Stride |
|---|---|---|
| A placement | `int cell[3]` (0), `float offset[3]` (12), `float rotation[4]` (24) | 40 |
| `StagingRow` | a placement (0), `uint flags` (40), `uint reserved` (44) | 48 |
| `ScatterEntry` | `uint slot` (0), `uint row` (4), `uint flags` (8) | 12 |
| `InstancePlace`, `InstanceTurn` and a base | "The scene's shader interface" | 64, 32, 40 |
| `CameraData` | `float4x4 clip_from_cell` (0), column-major, `int3 cell` (64), `uint reserved` (76) | 80 |
| A vertex of `TRIANGLE` | `float position[3]` (0) | 12 |

`reviewer-gpu`'s round-2 probe cooked this table as written: valid under `spirv-val` with
the standard rules and no `scalarBlockLayout`, the camera at offsets 0, 64 and 76 with a
stride of 80, MSL's `packed_int3` at 64, and the images of a camera declared as scalar
arrays, bit for bit, under MoltenVK.

The natural `int3 cell; float3 offset; float4 rotation;` puts a `float3` at 12 and a
`float4` at 24, which Slang emits and which the standard rules call an improper straddle:
the module is invalid on a device without `scalarBlockLayout`, and the cook does not catch
it.

**Metal's buffer index.** Each stage's push block is an entry-point `uniform` parameter of
the stage, never a global shader parameter of its module. Slang then gives it Metal buffer
index 0, `[[buffer(0)]]`, in the scatter and in the vertex stage, whatever else the module
declares; the fragment stage declares none. A global push block takes its place among the
module's globals, so a module that declares the scatter's block and the triangle's gives
one of them `[[buffer(1)]]`, which the cook (`slang`, at 6b6ab77, not yet merged) refuses:
it refuses a push block at any index but 0. `reviewer-gpu`'s round-2 probe cooked both
forms; the entry-point form passed `spirv-val` and `metal -Werror` and rendered the global
form's images under MoltenVK. `rhi-metal` sets the push bytes at the index the cooked
shader declares, and binds no vertex buffer, so the vertex stage's index 0 is the block's.

**Scatter, compute.** Workgroup `(64, 1, 1)` (`SCATTER_GROUP`), which `Renderer::new` holds
the cooked `workgroup` to ("Pipelines and shaders"; the format's version 2). Push block, 48
bytes (`SCATTER_PUSH_BYTES`):

| Offset | Field |
|---|---|
| 0 | address of the place stream's first `InstancePlace`, read and written |
| 8 | address of the turn stream's first `InstanceTurn`, read and written |
| 16 | address of the base stream's first placement, read and written |
| 24 | address of the region's first `StagingRow`, read; zero where the batch has only `FREE` entries |
| 32 | address of the dispatch's first `ScatterEntry`, read |
| 40 | `count`, `u32`: the dispatch's entries |
| 44 | zero |

Invocation `i` returns when `i >= count`. Otherwise, with `e` the entry `i`: if `e.flags`
has `FREE`, the place line of `e.slot` takes flags zero; else the three lines of `e.slot`
become what `SceneInstance::scatter(e.flags, rows[e.row])` leaves. No specialisation
constant.

**Triangle, vertex.** Push block, 40 bytes (`TRIANGLE_PUSH_BYTES`), the pipeline's one
block; the fragment stage reads nothing of it, and its cooked block is 0 or 40 bytes:

| Offset | Field |
|---|---|
| 0 | address of the place stream's first `InstancePlace`, read |
| 8 | address of the turn stream's first `InstanceTurn`, read |
| 16 | address of the frame's `CameraData`, read |
| 24 | address of the triangle's first vertex, read |
| 32 | `fraction`, `f32` |
| 36 | zero |

One specialisation constant, id 0 (`CELL_SIZE_CONSTANT`): the cell size, `f32`. Outputs: the
clip-space position, `(2, 2, 2, 1)` for a line without `LIVE`, and the slot as a `u32`
that is not interpolated. The cells are subtracted as `uint` and reinterpreted as `int`.
The arithmetic is "The triangle pass".

**Triangle, fragment.** Input: the slot. Output: colour attachment zero, one location, the
palette colour. No push block read, no input attachment, no constant.

`slang`'s engine shader of decision 5.14 proves an interface specialised statically and a
link-time constant. Where it is one of these three, the workgroup size is the natural
link-time constant and the cell size stays a specialisation constant, which the host sets.

### The scene's shader interface

**Status: built.** The tag and the vacate (`scene-impl`), the cull's four (`cull`) and the
pre-pass (`skin`) exist. The stages are `SceneShaders`' and
`CullShaders`', each a compute stage cooked for each target as the scatter is, held by
`with_scene` to its push block's size, to its workgroup, and to no heap and no constant.
`scene-impl` writes the tag and the vacate, `cull` the four of the cull, `skin` the
pre-pass. The table's last row is none of theirs and no compute stage: a geometry
pipeline's vertex stage is a graphics stage of `GBufferDesc`'s, held by `with_g_buffer`
to its row of "The G-buffer's shader interface", and is listed here for the head, which
this section states. Each is a transcription of the host function named beside it.

| Stage | Field | Workgroup | Push block | The host's statement |
|---|---|---|---|---|
| The tag | `SceneShaders::tag` | `(SCATTER_GROUP, 1, 1)` | `TAG_PUSH_BYTES` | `SceneInstance::tag` |
| The vacate | `SceneShaders::vacate` | `(SCATTER_GROUP, 1, 1)` | `VACATE_PUSH_BYTES` | `SceneInstance::free` |
| The pre-pass | `SceneShaders::skin` | `(SKIN_GROUP, 1, 1)` | `SKIN_PUSH_BYTES` | `SkinVertex::apply`, within its bound ("Skinning"); no workgroup memory, atomic or barrier |
| The reset | `CullShaders::reset` | `(1, 1, 1)` | `RESET_PUSH_BYTES` | The counters are zero |
| The cull | `CullShaders::cull` | `(CULL_GROUP, 1, 1)` | `CULL_PUSH_BYTES` | `ViewData::cull`; "The cull's outputs" |
| The finish | `CullShaders::finish` | `(1, 1, 1)` | `FINISH_PUSH_BYTES` | `CullCounts::{compaction, arguments}` |
| The compaction | `CullShaders::compact` | `(CLUSTER_TRIANGLES, 1, 1)` | `COMPACT_PUSH_BYTES` | `DrawEntry::index`; "The cull's outputs" |
| A geometry pipeline's vertex stage | `GBufferDesc::g_buffer`, and the other pass types' ("The G-buffer's shader interface") | | `GEOMETRY_PUSH_BYTES`, the head | `SceneInstance::drawn`, `DrawnInstance::apply`, `CameraData::clip` |

**Records.** Each record is stated once: the host's type gives the bytes (`to_bytes`,
`from_bytes`, and the doc comment's offsets) and a shader declares it as below, in arrays
of 4-byte scalars, so that it is valid under Vulkan's standard rules for a physical
storage buffer with no `scalarBlockLayout` ("The shader interface"). The static
assertions of `src/lib.rs` and `tests/scene_values.rs` hold each size.

| Record | As a shader declares it | Stride |
|---|---|---|
| `InstancePlace` | `int previous_cell[3]` (0), `float previous_offset[3]` (12), `int current_cell[3]` (24), `float current_offset[3]` (36), `float scale` (48), `uint mesh` (52), `uint flags` (56), `uint skin` (60) | 64 |
| `InstanceTurn` | `float previous[4]` (0), `float current[4]` (16) | 32 |
| A base | a placement, as "The shader interface" gives it | 40 |
| `TagEntry` | `uint slot` (0), `uint mesh` (4), `uint skin` (8), `float scale` (12) | 16 |
| `MeshRecord` | `float radius` (0), `uint levels` (4), `uint flags` (8), `uint vertex_first` (12) | 16 |
| `LevelRecord` | `float switch_size` (0), `uint part_first` (4), `uint parts` (8), `uint clusters` (12) | 16 |
| `PartRecord` | `uint pipeline` (0), `uint cluster_first` (4), `uint clusters` (8), `uint triangles` (12) | 16 |
| `ClusterRecord` | `uint vertex_first` (0), `uint index_first` (4), `uint first_triangle` (8), `uint triangles` (12), `uint material` (16), `uint pipeline` (20) | 24 |
| `DrawEntry` | `uint instance` (0), `uint cluster` (4), `uint vertex_first` (8), `uint first_triangle` (12) | 16 |
| `PipelineRange` | `uint first_index` (0), `uint capacity` (4) | 8 |
| `MaterialRecord` | `float base_colour[4]` (0), `float emissive[3]` (16), `float alpha_cutoff` (28), `float metallic` (32), `float roughness` (36), `float normal_scale` (40), `float occlusion` (44), `uint textures[4]` (48), `uint surface` (64), `uint reserved` (68) | 72 |
| `Vertex` | `float position[3]` (0), `float normal[3]` (12), `float uv[2]` (24) | 32 |
| `SkinVertex` | `uint joints` (0), `uint weights` (4): four bytes each, influence `i` in bits `8 * i` to `8 * i + 7` | 8 |
| `BoneTransform` | `float rows[12]` (0), row by row | 48 |
| `ViewData` | `CameraData` (0), `float eye[3]` (80), `float lod_scale` (92), `float planes[24]` (96), plane by plane, `float range` (192), `uint reserved[3]` (196) | 208 |
| `CullCounts` | `uint reserved[16]` (0), `uint unplaced[16]` (64), `uint entries` (128), `uint instances` (132), `uint bins_overflowed` (136), the binning's, which the host reads as `CullReport::bins_overflowed`, `uint zero` (140) | 144 |
| The arguments | `uint groups[3]` (0), `uint zero` (12), then sixteen `IndexedIndirectArgs`, five `uint` each (16) | 336 |
| The index pool | `uint` words: local index `i` of the pool is byte `i & 3` of word `i >> 2`, the low byte first | 4 |

- The mesh table is one buffer of 16-byte records of three kinds, which a shader reads as
  four `uint` and reinterprets: an index says which kind it is, never a tag in the record.
- A mesh's index bytes are rounded up to four, and `SceneDesc::index_bytes` is a multiple
  of four, so that the word read is always the pool's.
- The counters are added to with atomic operations on a `uint` reached through the pushed
  address, and a group's sums are in workgroup-shared memory. `cull`'s shaders and the
  binning consume every atomic's result: Slang 2026.20 binds a discarded one, in its MSL, to
  a variable nothing reads, which the cook's `metal -Werror` refuses (`reviewer-gpu`'s
  probe), and the cook's flags stay as they are. `cull`'s first cook shows that Slang emits
  both for SPIR-V and for Metal from a pointer into a physical storage buffer, its SPIR-V
  valid under `spirv-val` for Vulkan 1.2 and 1.3, with and without scalar block layout ("The
  scene's calls").
- No word of workgroup memory that a group reads after a barrier is written again before
  another barrier. Slang 2026.20's MSL moves a read of workgroup memory past the barrier
  that follows it, where its SPIR-V keeps the order, so on native Metal such a read can
  see the next write: the cull's pipeline set, read from the word the next sum writes,
  took other pipelines than its group's and left entries unwritten, which failed the
  station test on the M1 in 7 runs of 12 without validation and in none under Metal's
  validators, which serialise the GPU's work. The set has a word
  array of its own (`shaders/renderer/cull.slang`). The same MSL moves `group_add`'s read
  of `base[0]` past its second barrier (`reviewer-gpu`); it is right because no write of
  `base[0]` comes before a later barrier, which is this rule, and nothing in the
  shader's order holds it beyond that.
- **Each change of the Slang pin** diffs the renderer's compute MSL, as the cook writes it
  for native Metal, against the last pin's, for a load of threadgroup memory moved past a
  barrier (`threadgroup_barrier`) that it was before in the source, and holds each such
  load to the rule above before the pin moves. A race of that kind is hidden by shader
  validation, so the Metal step of `cargo xtask gpu` runs the station test a second time
  under API validation alone (`METAL_API_ALONE` in `tools/xtask`).
- A geometry pipeline's vertex stage reads `SV_VulkanVertexID` alone: the draw has one
  instance and a base vertex of zero, so the ID is the compacted index on every backend.

**Push blocks.** Addresses are eight bytes, pushed with `push_address` at offset zero of
the buffer but where a row says otherwise; the rest is pushed with `push_bytes`. Every
block is a multiple of eight bytes and at most `PUSH_BYTES_MAX`.

| Block | Offset: field |
|---|---|
| `TAG_PUSH_BYTES`, 24 | 0: the place stream. 8: the dispatch's first `TagEntry`, in the region's tag buffer. 16: the entry count. 20: zero |
| `VACATE_PUSH_BYTES`, 16 | 0: the place stream. 8: the run's first slot. 12: its length |
| `RESET_PUSH_BYTES`, 8 | 0: the counters |
| `CULL_PUSH_BYTES`, 64 | 0: the view. 8: the place stream. 16: the mesh table. 24: the cluster table. 32: the counters. 40: the entry table. 48: the dispatch's first slot. 52: its slot count. 56: the fraction, an `f32`. 60: the entry table's capacity |
| `FINISH_PUSH_BYTES`, 32 | 0: the counters. 8: the range table. 16: the arguments. 24: the entry table's capacity. 28: zero |
| `COMPACT_PUSH_BYTES`, 56 | 0: the entry table. 8: the cluster table. 16: the index pool. 24: the range table. 32: the compacted buffer. 40: the counters. 48: the entry table's capacity. 52: zero |
| `GEOMETRY_PUSH_BYTES`, 64, the head | 0: the view. 8: the entry table. 16: the place stream. 24: the turn stream. 32: the vertices, the pool's or for a `Pipeline::SKINNED` pipeline the pre-pass's output. 40: the cluster table. 48: the material table. 56: the fraction. 60: zero. The block of the G-buffer and depth-only pass types, whole ("The G-buffer's shader interface") |
| `SKIN_PUSH_BYTES`, 56 | 0: the vertex pool. 8: the skin pool. 16: the region's palettes. 24: the pre-pass's output. 32: the mesh's first vertex in the vertex pool. 36: in the skin pool. 40: the range's first vertex in the output. 44: the palette's first bone. 48: the vertex count. 52: zero |

**For the sketch.** What `reviewer-gpu` changes in the milestone 3 plan's sketch to hold
this interface: its 128-byte `Instance` becomes the 64-byte `InstancePlace` line and the
32-byte turn line, and the cull reads the first alone; the cull's centre is
`InstancePlace::centre` at the frame's fraction where the sketch read the current
placement; level of detail is `s * s >= switch * switch * d2` where the sketch compared
distances; the entry is `{instance, cluster, vertex_first, first_triangle}`; the group's
sums are in shared memory with one atomic add for the entries and one for each pipeline,
where the sketch used subgroup sums; and the compaction clips each triangle at its range's
capacity and writes at `range.first_index + 3 * (first_triangle + t)`, the index
`entry << 7 | local` as the sketch has it.

### The G-buffer's shader interface

**Status: built (`cull`, `lighting`).** The stages are `GBufferDesc`'s and
`LightingShaders`', cooked for each target as the triangle's are, and `with_g_buffer` holds
each to its row below: its kind, its push block's size, its constants, its `inputs` and
`outputs`, and for the binning its workgroup. `cull` writes the G-buffer's two and
`lighting` the rest. Each is a transcription of the host function named beside it.

| Stage | Field | Push block | Constants | `inputs`, `outputs` | The host's statement |
|---|---|---|---|---|---|
| The G-buffer's vertex stage | `GBufferDesc::g_buffer.vertex` | `GEOMETRY_PUSH_BYTES` | 0, 1 | | `SceneInstance::drawn`, `DrawnInstance::apply`, `CameraData::clip`; the earlier position of "Motion" |
| The G-buffer's fragment stage | `GBufferDesc::g_buffer.fragment` | `GEOMETRY_PUSH_BYTES` | 1 | 0, `Target::G_BUFFER_MASK` | `MaterialRecord::sample`, `MotionView::motion`, `GBufferTexel::pack` |
| The depth-only vertex stage | `LightingShaders::depth_only.vertex` | `GEOMETRY_PUSH_BYTES` | 0, 1 | | The G-buffer's, the position alone |
| The depth-only fragment stage | `LightingShaders::depth_only.fragment` | `GEOMETRY_PUSH_BYTES` | 1 | 0, 0 | `MaterialRecord::sample`'s `alpha` against the cut-off |
| The forward vertex stage | `LightingShaders::forward.vertex` | `GEOMETRY_PUSH_BYTES` | 0, 1 | | The G-buffer's |
| The forward fragment stage | `LightingShaders::forward.fragment` | `FORWARD_PUSH_BYTES` | 0, 1 | 0, `Target::LIT_MASK` | `MaterialRecord::sample`, `LightBin::of`, `SurfaceSample::lit`, `LightHeader::display` |
| The binning, compute, workgroup `(BIN_GROUP, 1, 1)` | `LightingShaders::bin` | `BIN_PUSH_BYTES` | 0 | | `LightRecord::bins`; "The bins" |
| The lighting's vertex stage | `LightingShaders::lighting.vertex` | None | None | | "The geometry pass" |
| The lighting's fragment stage | `LightingShaders::lighting.fragment` | `LIGHTING_PUSH_BYTES` | 0 | `Target::G_BUFFER_MASK`, `Target::LIT_MASK` | `GBufferTexel::surface`, `ViewData::surface_point`, `LightBin::of`, `SurfaceSample::lit`, `LightHeader::display` |

**Constants.** Constant 0 is `shader::CELL_SIZE_CONSTANT`, an `f32` the renderer sets to
`RenderPosition::CELL_SIZE`, in each stage that turns a cell into metres. Constant 1 is
`shader::AXES_CONSTANT`, a `u32` the renderer sets to `Pipeline::index`, in every stage of
the three pass types: a stage tests `axes & Pipeline::ALPHA_TESTED` and the like as a
constant. A stage declares no other, and a pipeline's two stages are each given their own
(rhi-api, "Pipelines and the cooked shader format").

**The push block** of each stage is an entry-point `uniform` parameter, as "The shader
interface" has it under "Metal's buffer index". A pipeline's block is its stages' largest.

| Block | Offset: field |
|---|---|
| `GEOMETRY_PUSH_BYTES`, 64 | The head, as "The scene's shader interface" gives it. Both stages of the G-buffer and depth-only pass types declare it whole, and the forward's vertex stage |
| `FORWARD_PUSH_BYTES`, 88 | The head. 64: the region's light buffer. 72: the bin table. 80: the target's width. 84: its height, each a `u32` |
| `BIN_PUSH_BYTES`, 32 | 0: the view. 8: the region's light buffer. 16: the bin table, written. 24: the cull's counters, added to |
| `LIGHTING_PUSH_BYTES`, 32 | 0: the view. 8: the region's light buffer. 16: the bin table. 24: the target's width. 28: its height, each a `u32` |

**Records.** Each is stated once: the host's type gives the bytes and a shader declares it
as below, in arrays of 4-byte scalars, valid under Vulkan's standard rules as the scene's
are. The static assertions of `src/lib.rs` hold each size.

| Record | As a shader declares it | Stride |
|---|---|---|
| `MotionView`, at byte 208 of the view | `CameraData before` (0), `float step` (80), `uint reserved` (84) | 88 |
| `LightHeader`, at byte 0 of a light buffer | `uint count` (0), `uint reserved0` (4), `float ambient[3]` (8), `float exposure` (20), `uint reserved1[2]` (24) | 32 |
| `LightRecord`, from byte 32 of it | `int cell[3]` (0), `float offset[3]` (12), `float range` (24), `float cone_scale` (28), `float colour[3]` (32), `float cone_offset` (44), `float direction[3]` (48), `uint reserved` (60) | 64 |
| `LightBin` | `uint count` (0), `uint lights[31]` (4) | 128 |

- A geometry vertex stage reads the `ViewData` at the view's address and the `MotionView`
  at that address plus 208, which is a multiple of the 16 a `CameraData`'s matrix aligns
  to. The cull's stages read the first 208 bytes and never the rest.
- The light buffer is read through one address: the header, then the records at 32.
- The reserved words are zero as the host writes them, and no stage reads one.

**The targets**, as a G-buffer fragment stage declares its outputs and the lighting's stage
its inputs. Output `i` and input `i` are colour attachment `i`. Each of the five inputs is
declared with four channels, `SubpassInput<float4>`, at input attachment index `i`, set 0,
binding `i` (rhi-api, "Render passes and the local read"), whatever its target holds, and
a one-channel target is read through the first:

| Attachment | A G-buffer stage writes | The lighting's stage reads |
|---|---|---|
| 0, `Lit` | Nothing: its pipelines' write mask for it is empty | Nothing; it writes a `float4`, each channel's encoded value and an alpha of one, which the target's conversion rounds to the eight bits `LightHeader::display` gives |
| 1, `Base` | A `float4`: the base colour, linear, and the occlusion. The device encodes the colour | A `float4`: the colour, linear as the device decodes it, and the occlusion |
| 2, `Normal` | A `float4`: byte `k` of `GBufferTexel::normal` in each channel, red the lowest, as `(k + 0.25) / 255` | A `float4`: each channel `v` is the byte `round(v * 255)`, and the four are the word |
| 3, `Emissive` | A `float4`: the emissive radiance and the roughness | A `float4` |
| 4, `Motion` | A `float4`: the motion's two, the metallic factor, the model as a float | A `float4` |
| 5, `Distance` | A `float`: the interpolated `w` | A `float4`, of which the first channel is the distance. The other three are not read |

- **Why four channels.** Slang 2026.20 compiles a read of a `SubpassInput<float>` or a
  `SubpassInput<uint>` to an `OpImageRead` whose result is a scalar, which `spirv-val`
  refuses (VUID-StandaloneSpirv-Result-04780): the validation layer reports it under
  both of the M1's Vulkan drivers, and KosmicKrisp fails the pipeline. Declared with four
  channels and read through the first, the module is valid and each input reads back
  exactly on native Metal, MoltenVK and KosmicKrisp ("The G-buffer's calls"). The cook
  runs no validator, so a one-channel input cooks clean: it is refused where a device
  test makes its pipeline under the validation layer, and by nothing before. An output
  may be declared with as many channels as its target has.
- **Where an input is read.** Slang's Metal target refuses a read of a `SubpassInput`
  outside the entry point (its error 56108). So `lactose.gbuffer`'s reading takes the
  five values the entry point loaded, as arguments, or is marked `[ForceInline]`: no
  function that reads an input may be left out of line.

**The modules.** Three, beside `lactose.heap` and `lactose.renderer`, under
`shaders/modules/lactose/`:

| Module | Holds | Imported by |
|---|---|---|
| `lactose.surface` | `SurfaceSample` and `SurfaceInput`, field for field as the host's types have them; `surface_sample`, the switch ("The standard surface"), and the standard surface it calls | The fragment stages of the G-buffer and forward pass types, and a provider's |
| `lactose.gbuffer` | The five outputs as one struct; the packing, `GBufferTexel::pack`'s rule, from a `SurfaceSample`, a motion and a distance, with the normal's four bytes and the motion's clamp; the reading, `GBufferTexel::surface`'s rule, from the five values an entry point loaded; `ViewData::surface_point` | A G-buffer fragment stage, the renderer's and a provider's; the lighting's fragment stage |
| `lactose.light` | `LightHeader`, `LightRecord`, `LightBin` and the grid's numbers; `LightRecord::relative` and `bins`; `LightBin::slice` and `of`; `SurfaceSample::lit`; `LightHeader::display` | The binning; the lighting's and the forward's fragment stages |

A provider's fragment stage writes the G-buffer through `lactose.gbuffer`'s packing and by
no line of its own, so a change of the layout is a change of one module and of
`GBufferTexel`. The modules' text and the names of their functions are `cull`'s and
`lighting`'s; the three names, what each holds, and `surface_sample`'s signature are fixed
here.

**What a stage may not do.** No stage of these reads `SV_VertexID` or `SV_InstanceID`
(rhi-api). No stage but a fragment stage of the three pass types uses the heap. The
lighting's fragment stage and the binning read no `MaterialRecord`, no vertex and no
instance. No stage writes a buffer but the binning, which writes the bin table and adds to
one word of the cull's counters.

**For the G-buffer's sketch.** What `reviewer-gpu` changes in the milestone 3 plan's sketch
(`frame.metal`) to hold this interface:

- Its attachments one to five become `rgba8Unorm_srgb`, `rgba8Unorm`, `rgba16Float`,
  `rgba16Float` and `r32Float`, where it had `rgba8Unorm`, `rgb10a2Unorm`, `rgba8Unorm`,
  `rg16Float` and `r32Float`; its lit target becomes `bgra8Unorm` or `rgba8Unorm`, where
  it had `rgba16Float`. `GOut` and `GIn` become the table above: the normal the four
  bytes of the word `GBufferTexel::pack` gives, written and read by the rule of "The
  G-buffer", the roughness in the emissive target's fourth channel, the metallic factor
  and the model in the motion target's third and fourth.
- Its `depth` is the clip position's `w`, where it wrote the length of the position, and
  the lighting rebuilds the position by `ViewData::surface_point` from the pixel's
  integer coordinates, where it scaled a normalised direction.
- Its `Light`, 32 bytes relative to the camera, becomes the 64-byte `LightRecord` after
  the 32-byte `LightHeader`, with the cell subtracted in the shader.
- Its grid of 16-pixel tiles, a first index and a count for each over a list of indices,
  becomes the table of 13,824 bins of 128 bytes, written by a kernel of one thread a bin
  that walks the records and tests each by `LightRecord::bins`, and read by
  `LightBin::of`.
- Its lighting loop becomes "The standard model", its fog and its sun go, and its last
  line is `LightHeader::display`.
- Its camera's second matrix and cell become the `MotionView` after the view.

## How each call is honoured

Every call reaches a device through rhi-api and graph alone, so it is honoured on null and on
native Metal as the calls it makes are. The backend columns are those of rhi-api's own table.

| Call | What it calls | Null | Native Metal | Vulkan (MoltenVK on the M1) | Evidence |
|---|---|---|---|---|---|
| `Renderer::new`: the `Upload` buffers | `create_buffer`, `Sharing::Exclusive`, `MemoryClass::Upload`: each region's rows, entries, arguments and camera, and the triangle's vertices and indices, two buffers written once | Bytes and a record for each | Shared storage, which is coherent; `gpuAddress` | Host-visible memory with a device address; type 1 on the M1, write-combined on a discrete GPU | RHI item 2, point 3; Metal item 2, point 3 |
| `Renderer::new`: the place, turn and base streams | `create_buffer`, `Sharing::Exclusive`, `MemoryClass::Device` with `DEVICE_ADDRESS` and `COPY_SOURCE` | Bytes and a record | Private storage; `gpuAddress`; `useResource` on both encoders | Device-local, not host-visible; type 0 on the M1 | `reviewer-gpu`'s round-1 probe under MoltenVK, not checked in; native Metal and a discrete GPU owed ("What neither spike shows") |
| `Renderer::new`: pipelines | `create_compute_pipeline`, `create_graphics_pipeline` with one `Constant` | The reflection, held to the pass at a draw | A library function specialised by a function constant; the archive | A module and a specialisation; the driver's cache | RHI items 4 and 5; Metal items 6 and 7 |
| A writer's `write` | `write_buffer` on the open region, disjoint ranges at once | Fills the range; refuses an overlap (`host-overlap`) | A write into the buffer's contents | A write into the mapping | rhi-api, "Buffers and host access" |
| `open` | `timeline_value` | The counter | `MTLSharedEvent`'s value | The semaphore's counter | RHI item 8; Metal item 9 |
| `prepare` | `write_buffer` for the entries and the arguments; `flush_buffer` over what the frame reads | Marks the ranges flushed; a submit that names a buffer with an unflushed range is refused on a set that is not coherent (`unflushed`) | Nothing: shared memory is coherent | `vkFlushMappedMemoryRanges` where the type is not coherent | RHI item 2; Metal point 3 |
| `declare`: imports | `FrameDecl::import_buffer`, each `Sharing::Exclusive` on the graphics queue: the region's buffers from `Undefined`, which keeps a buffer's bytes; the three streams from `ShaderRead`, and from `Undefined` in the renderer's first frame and the first declared after `torn` ("The scatter"); `transient_image` for the depth | States tracked from the declaration | No layouts; `useResource` from the pass's reach | Barriers the graph derives | graph, "Imports" |
| `declare`: the scatter | `compute_pass`; `ComputeRecorder::{bind_pipeline, push_address, push_bytes, dispatch}` | Typed pushes against the declaration; runs nothing | `dispatchThreadgroups` on a serial encoder, the buffers declared with their usage | `vkCmdDispatch`, a shader-write barrier between dispatches | RHI item 2; Metal item 2 |
| `declare`: the triangles | `render_pass`; `RenderRecorder::{bind_pipeline, bind_index_buffer, push_address, push_bytes, draw_indexed_indirect}`, the draw only where `SlotTable::extent` is above zero | Checks states and declarations; draws nothing | `drawIndexedPrimitives` with an indirect buffer, one record | `vkCmdDrawIndexedIndirect`, count one | RHI items 9 and 10; Metal items 5 and 12 |
| `latch` | `write_buffer`, `flush_buffer` on the frame's camera buffer | Judged at the submit, after the write | A write into shared memory | A write into the mapping | graph, "A frame, by step"; rhi-api, "Buffers and host access" |
| The renderer's drop | The destroys | Refuses a destroy while pending | Objects released | Objects destroyed | rhi-api, "Handles and lifetimes" |

Null runs no shader. On null `renderer-impl` proves the batch from `Renderer::batch`, with
`SceneInstance::scatter` standing for the shader; the writers' ranges from null's
`host-overlap`; the flushes from `unflushed`, on a null whose host memory is not coherent
(`graph::frames_on_a_null_whose_host_memory_is_not_coherent_flush_their_writes`); and the
region rule from `open`'s answers alone
(`frames::frames_held_in_flight_leave_no_region_to_open_until_the_oldest_point`). Null's
`pending` sees a host write under a pending writer, and no submit writes a region, so it
shows nothing of the rule; a host write under a pending *reader* null cannot see
(rhi-api), so the frames-in-flight proof is a device test with the GPU made to lag.

**What neither spike shows.** The three streams, as milestone 2's instance buffer before
them, are `MemoryClass::Device`: the host never writes or reads them, the scatter writes
them through their addresses and a test reads them through a copy. RHI lists a buffer in device-only memory under "Not shown": every buffer of both
spikes sat in host-visible memory. rhi-api's "Buffers and host access" says that a pass
that declares the buffer `ShaderWrite`, as a graph pass that declares it
`BufferAccess::Write` does, fills it as a copy does (ask (b) of D161, met at `rhi-null`'s
merge; `device_buffer_written_by_a_pass_is_read_after_it` holds that null accepts it). The
path is shown under MoltenVK on the M1 by
`reviewer-gpu`'s round-1 probe, which is not checked in: a `DEVICE_ADDRESS` buffer in
memory type 0, device-local and not host-visible, written by the scatter through its
address, read by the vertex stage through its address in the same command buffer and
copied out exact, over two frames, silent under the validation layer and Metal's API and
shader validation. `renderer-impl`'s device test that reads the buffer back was the
first checked-in evidence. On native Metal every device test of `tests/device.rs` runs in
the Metal step of `cargo xtask gpu` (lane `metal-suite`), the buffer a private one with
`gpuAddress` and `useResource` on both encoders, read back exact and silent under Metal's
API and shader validation; with the vertex encoder's `useResource` removed, shader
validation reports the vertex stage's load from the non-resident buffer in all 14 tests.
A discrete GPU is owed. No signature of this crate names
the streams' memory class, so a finding there changes `Renderer::new`'s body and
rhi-api's sentence, and nothing a consumer wrote.

Three rules of the layers below that this crate leans on:

- **A buffer imported from `Undefined` keeps its bytes** (graph, "Imports"; D160). The
  renderer imports every buffer of its own that way, each frame, on the graphics queue, but
  the three streams, which it imports from `ShaderRead` but in its first frame and the
  first after `torn` ("The scatter").
  D160's item 7 gives null and rhi-api one exception, once a release toward another queue
  has run. No buffer of the renderer's is ever released: none is used on a second queue
  ("The scatter"). The facade stands with item 7 applied and without it.
- **One buffer, one flush state on null.** Null's `unflushed` is judged by buffer, not by
  range. Each region is therefore buffers of its own, so that a submit that reads one
  region is not refused for bytes a writer has put in the open one.
- **A host write does not land in a range a pending submit reads** (rhi-api). Null does not
  check it; "Regions" is how this crate keeps it.

### The scene's calls

**Status: facade.** What each call of the scene will reach, in the columns of the table
above. The sketch is the milestone 3 plan's native Metal program (decision 5.1), which is
not checked in.

| Call | What it calls | Null | Native Metal | Vulkan (MoltenVK on the M1) | Evidence |
|---|---|---|---|---|---|
| `with_scene`: pools, tables, streams, outputs | `create_buffer`, `MemoryClass::Device` with a device address; the range table `Upload`, `write_buffer` once; the reports `Readback` | Checks, allocates | Private buffers with `gpuAddress`, each declared with `useResource` by the pass that pushes it | `DEVICE_ADDRESS` buffers in device-local memory | "What neither spike shows", and `renderer-impl`'s readback of the instance buffer; the sketch, on native Metal |
| `with_scene`: stages, defaults | `create_compute_pipeline` for each stage; `create_image`, `write_heap_slot` and a first-frame copy for the two defaults; `create_sampler` | Checks each cooked stage | As rhi-api's rows | As rhi-api's rows | RHI items 4 and 5; Metal items 6 and 7; rhi-api, "The heap and the sampler table" |
| `admit` | `create_image` for each new texture; `create_sampler` for each new description | Checks, allocates | As rhi-api's rows | As rhi-api's rows | rhi-api, "Images and memoryless requests" |
| `prepare`: arrivals, tags, palettes | `write_buffer` and `flush` on the open region's arrival, tag and palette buffers; `write_heap_slot` for a texture first carried | `heap-layout`, `uuwp-used`, `host-overlap` | As "Regions" | As "Regions" | rhi-api, "Buffers and host access"; "Regions" |
| `open`: the report, a texture's end | `read_buffer` of the region's report; `clear_heap_slot`, `destroy_image` | `pending`, `uuwp-used` | As rhi-api's rows | As rhi-api's rows | RHI item 8; Metal item 9 |
| `declare`: the arrivals | `copy_pass`; `CopyRecorder::{copy_buffer, copy_buffer_to_image}`, one call for a destination | `bounds` on every region; a destination no call names is not written | A blit encoder | `vkCmdCopyBuffer`, `vkCmdCopyBufferToImage` | graph, "Recording"; rhi-api's rows |
| `declare`: tag, vacate, pre-pass, reset, cull, finish | `compute_pass`; `ComputeRecorder::{bind_pipeline, push_address, push_bytes, dispatch}` | Typed pushes against the declaration; runs nothing | `dispatchThreadgroups` on a serial encoder | `vkCmdDispatch`, with a shader-write barrier between two dispatches of a pass | RHI item 2; Metal item 2; rhi-api, "States"; the sketch's cull |
| `declare`: the compaction | `ComputeRecorder::dispatch_indirect` over the arguments | Checks; runs nothing | `dispatchThreadgroups(indirectBuffer:)` | `vkCmdDispatchIndirect` | The sketch; `docs/verification.md`, "GPU-written arguments and indices on Metal", owed by `metal-suite` |
| The geometry pass's draw | `bind_index_buffer`; `draw_indexed_indirect`, a count of one | Counts the draws: criterion 1(a) | `drawIndexedPrimitives(indirectBuffer:)`, 32-bit indices | `vkCmdDrawIndexedIndirect`; needs `fullDrawIndexUint32` | The sketch; RHI items 9 and 10 |
| `declare`: the report | `copy_pass`; `copy_buffer` into a `Readback` buffer left in `HostRead` | As a copy | A blit encoder | `vkCmdCopyBuffer` | rhi-api, "Buffers and host access" |

**`fullDrawIndexUint32` joins the required set.** A compacted index holds an entry in its
high 25 bits, so a frame of more than 131,072 clusters draws indices at and above `2^24`,
which Vulkan allows only with the feature (`maxDrawIndexedIndexValue` is otherwise at
least `2^24 - 1`, and a device may stop there). Requiring the feature and enabling it is
right under either reading of whether a device whose limit already reports `2^32 - 1`
needs it, so it settles the question the milestone 3 plan's section 8 leaves to this
branch, "Whether `fullDrawIndexUint32` must be enabled". The amendment, in its smallest
form:

- rhi-api, "Capabilities": one row of the required-set table, ``| An index of `2^24` or
  more in an indexed draw | `fullDrawIndexUint32` | an Apple-family GPU |``.
- `lactose-rhi-vulkan`: one entry in the probe list beside `drawIndirectFirstInstance`,
  so a device without it is refused at creation with the feature named, and the feature
  enabled.
- The conformance suite: one output case that draws with indices at and above `2^24`,
  the vertex stage placing by `SV_VulkanVertexID - 2^24`, so the buffers stay small.
- `lactose-rhi-null` probes nothing and runs the case's contract. Native Metal has
  32-bit indices with no feature, so `metal-core` changes nothing and `metal-suite` runs
  the case.

It is `scene-impl`'s to make, not this branch's: nothing here draws, and this branch
changes one crate. The form without it is entries held to 131,071, which this facade
does not take ("The cull's outputs").

**What neither spike nor milestone 2 shows**, each a row this branch proposes for
`docs/verification.md`:

- Atomic adds on a counter reached through a pushed address, and sums in
  workgroup-shared memory, as Slang emits them for SPIR-V and for Metal (`cull`'s first
  cook). The sketch shows both in hand-written Metal. If Slang cannot emit the atomic
  through a pointer, the counters need a bound buffer, which rhi-api does not have: the
  finding goes to the coordinator before `cull` writes more.
- An indexed indirect draw whose GPU-written record has no index, under each backend's
  validators: rhi-api drops an empty direct draw on the host and cannot see this one
  (`cull`, and `metal-suite` on native Metal).
- A copy pass that declares a destination and records no copy into it: the idle texture
  lanes, and a table in a frame with nothing for it (`scene-impl`, first on null).
- The margin's 64 under each driver's compiler (`cull`).
- The records above under `spirv-val`'s standard rules (`scene-impl`'s and `cull`'s
  first cooks).

### The G-buffer's calls

**Status: built (`cull`, `lighting`).** What each call of the G-buffer and the lights will reach, in the columns
of the tables above. Nothing here asks rhi-api or graph for a call, a format, a state or a
capability it does not have: **this facade amends neither crate.** `cull`'s first commit
adds one case to rhi-api's suite and changes what `lactose-rhi-vulkan` reports for one
capability, below. The sketch is the milestone 3 plan's native Metal program, which is not
checked in; it drew a lit target and five memoryless targets in one pass on the M1, in
other formats. The probe is `reviewer-gpu`'s of this facade's first draft, which is not
checked in either: this pass through rhi-api, at 64 by 64, on the M1's three backends.

| Call | What it calls | Null | Native Metal | Vulkan (MoltenVK on the M1) | Evidence |
|---|---|---|---|---|---|
| `with_g_buffer`: the pipelines | `create_graphics_pipeline`, sixteen times for each pass type from one pair of cooked stages, with `AXES_CONSTANT` and `CELL_SIZE_CONSTANT`; once for the lighting; `create_compute_pipeline` for the binning | `CookedShader::check` and `check_varyings` for each; refuses a pipeline that reads input `i` and writes colour `i`; counts in `pipeline_stats` | A render pipeline state for each, its functions specialised, each constant as its `MTLDataType`; six colour formats and a depth format on each of the geometry pass's | `vkCreateGraphicsPipelines` with specialisation data; the input mapping of the local read on the lighting's | rhi-api, "Pipelines and the cooked shader format"; RHI item 4 and Metal item 6 for one specialised pipeline. Forty-eight from six stages is shown by nothing: `lighting`, and `surface-dispatch` for its time |
| `with_g_buffer`: the buffers | `create_buffer`: a light buffer of `MemoryClass::Upload` for each region, the bin table of `MemoryClass::Device` with `COPY_SOURCE` | A table by handle | `makeBuffer`, shared and private | Buffers with `SHADER_DEVICE_ADDRESS` | rhi-api, "Buffers and host access" |
| `lights` | `write_buffer` and `flush_buffer` on the open region's light buffer | A byte store, the range recorded | `contents()` | Mapped memory, a flush where it is not coherent | As the ring's writers: RHI point 3; Metal point 3 |
| `declare`: the transients | `FrameDecl::transient_image` for each of the five, in `Target::format` | The plan's choice of memory, reported by `CompiledPlan::transient` | `.memoryless` storage: the device reports `memoryless_colour` and `memoryless_survives_local_read`, so the five and the depth are never stored | Lazily allocated memory where offered. MoltenVK offers none for an image that is an input, so there the five have memory of their own, which its split of the pass stores and loads | graph, "Transients"; rhi-api, "Images and memoryless requests"; RHI item 7; Metal item 3; rhi-api's suite, `memoryless_g_buffer_is_lit_in_its_pass`, for one target |
| `declare`: the binning | `compute_pass`; `bind_pipeline`, `push_address`, `dispatch` of 216 groups | Typed pushes against the declaration; runs nothing | `dispatchThreadgroups` | `vkCmdDispatch` | RHI item 2; Metal item 2 |
| `declare`: the geometry pass | `render_pass` with six `ColourUse`s, five of them `local_read`, and a `DepthUse` | The attachments, what is declared, what was written since the last local read | One render command encoder: the lit target loaded by a clear and stored, the rest cleared and not stored | `vkCmdBeginRendering` with six colour attachments and the input mapping | rhi-api, "Render passes and the local read"; `Capabilities::colour_attachments`, which `with_g_buffer` asks six of. The sketch, on Metal; the probe, on native Metal, MoltenVK and KosmicKrisp |
| The scene's draws | As "The scene's calls" has the geometry pass's draw | Counts the draws: criterion 1(a) | As there | As there | As there |
| A provider's draws | The `RenderRecorder` calls `GeometryRecorder` passes on, one for one | As any draw | As any draw | As any draw | rhi-api's rows |
| The local read | `RenderRecorder::local_read`, once | Clears "written since"; refuses a read before it (`local`) and a memoryless attachment after it where the set loses it (`split`) | Nothing: framebuffer fetch reads the tile | The local-read barrier, which MoltenVK turns into a split of the Metal pass: the six targets and the depth are stored and loaded there (D154) | RHI item 7, point 10; Metal item 3, point 10; the suite's `local_read_sees_what_the_pass_wrote` |
| The lighting's draw | `bind_pipeline`, `push_address`, `push_bytes`, `draw(0..3, 0..1)` | Checks that inputs one to five are `local_read` attachments, that none was written since the local read, and the declared buffers | A draw whose fragment function takes five colours as arguments and writes colour zero | A draw whose fragment stage reads five input attachments | The suite's `local_read_sees_what_the_pass_wrote`, one input of `Rgba8Unorm`; the sketch, five on Metal; the probe, five declared with four channels, each exact, with the normal as `R32Uint` |
| `latch`: the motion's record | `write_buffer` and `flush_buffer`, one write of 296 bytes | As the camera's | As the camera's | As the camera's | "The camera and the latch" |

- **Tile memory is native Metal's alone.** There the five targets and the depth are
  memoryless and the pass is one encoder, so nothing of the G-buffer is stored or loaded,
  which Metal API validation holds: it refuses a memoryless attachment that is. Under
  MoltenVK the frame is the same calls and the same image, and the pass is two Metal
  passes with a store and a load of every attachment between them (D154), about 133 MB
  each way at 2560 by 1440 ("The G-buffer"), so its time is not the plan's. On a desktop
  GPU the targets are device memory and the local read a barrier.
- **Null runs no stage**, so on null the G-buffer holds nothing and the lit image is
  never compared. Null holds the declaration, the draws' count, the pipelines' checks and
  the frame's states; the values are a device's.

**What neither spike nor the suite shows**, each a row this branch proposes for
`docs/verification.md`:

- **A pass of six colour attachments in `Target`'s formats, five read through the local
  read**, through rhi-api, on each backend. The suite's cases have two `Rgba8Unorm`
  attachments and one input; both spikes read one `Rgba16Float` target; the sketch read
  five on Metal in hand-written MSL and in other formats. No case of the suite shows an
  sRGB input, a one-channel float one, the normal's four bytes, or five at once as Slang
  emits them for SPIR-V and for MSL.
- **What the probe showed.** With each input declared with four channels, every one of
  the five read back exactly on native Metal, MoltenVK and KosmicKrisp, and with the
  five memoryless exactly on native Metal. It found the two things this facade's first
  fix round took: a one-channel input compiles to SPIR-V a validator refuses ("The
  G-buffer's shader interface"), and an integer target makes MoltenVK 1.4.2 warn that
  blending is enabled on every pipeline that has one, on which the suite and `cargo xtask
  gpu` fail ("The G-buffer"). It ran the normal as `R32Uint`. The review of the first fix
  round ran the probe again on the M1 with the `Rgba8Unorm` target and its write rule,
  each byte at all of its 256 values: the normal exact on native Metal, under MoltenVK
  1.4.2 and under KosmicKrisp (SDK 1.4.363.1), the five inputs exact on all three, and
  MoltenVK without its warning. The suite's case holds them from `cull`'s first commit
  on.
- **The suite's case is `cull`'s first commit**, from the probe: a pass of six colour
  attachments in these formats, each of the five written by one draw and read through
  the local read by a second, each input compared exactly, passed by null and by both
  device backends in that change. With it `lactose-rhi-vulkan` reports
  `Capabilities::colour_attachments` as the least of the four limits ("The G-buffer"),
  held by a test of the function that reads them, over limits that differ.
- **A local read left out** is refused by null at the lighting's draw, which reads
  inputs written since the last local read. On the M1's devices only MoltenVK's
  readback of the lit image sees it: KosmicKrisp draws the same image without the call,
  synchronisation validation reports nothing, and on native Metal the call records
  nothing. So null holds the call on every host and one driver holds it on a device.
- **What the M1 cannot show**, and the first run of CI and of the desktops after
  `cull`'s merge does: the local read's barrier under lavapipe and the desktops'
  drivers; the conversions to `Rgba8Unorm`, to sRGB and to a half float on a driver that
  is not Apple's, where the normal's write rule has not run and Vulkan's text does not
  hold it, since it allows either neighbour ("The G-buffer"); the four limits there; and
  what the G-buffer's round trip through memory costs a discrete GPU.
- **`SV_IsFrontFace` and screen-space derivatives** through the cook to both targets, and
  that a back face is the same face on each backend under Vulkan's flipped viewport
  (`cull`'s first cook of the G-buffer's fragment stage and its readback of a back
  face's normal, and `lighting`'s two-sided test).
- **Forty-eight pipelines from six cooked stages by a specialisation constant**, and what
  their creation costs under each driver with and without the pipeline cache
  (`lighting`; `surface-dispatch` records the time).
- **That the lit frame's time is within the plan's budget with these 28 bytes**
  (`measure-m3`; the sketch measured 20).

## Not in this crate yet

Each is absent because no lane of milestone 2 needs it (decision 5.4). Adding one is an
amendment of the kind section 20 allows.

- **GPU VFX.** After milestone 3. Deferred lighting, the geometry pass and light binning
  are declared and not built ("The G-buffer and the lights (facade)"; "Of the G-buffer"
  below). Meshes and materials in the GPU scene, cluster submission, culling,
  skinning and the heap's use by materials are declared and not built ("The GPU scene
  (facade)"; "Of the scene" below). `SlotHolder::mesh` is kept and not drawn until
  `scene-impl`.
- **The cascade pads, and the clamp of the latched deltas to them.** They wait for the lane
  that first fits shadow cascades on the CPU (architecture section 5.3; the milestone 3
  plan's decision 5.8 builds no cascade). The boom's recheck at the latch is the caller's,
  and is made: "The camera and the latch" above.
- **Device-lost recovery.** Built and tested by `recovery` (D183), through the entries
  "Recovery" names: on null, and on native Metal after the GPU's watchdog loses the device.
  A device of a Vulkan driver is not lost by its suite, so its recovery is not shown on one.
- **The shadowing of the replicated copy by the prediction world's.** Milestone 4
  (decision 5.5).
- **A forked `prepare`.** `prepare` takes no `JobContext` and resolves a frame's rows on one
  worker. `renderer-impl` reports its cost as steering ("Proof"), a load that replaces the
  key set included; a forked form is an added call.
- **Views.** One camera, one target. The caller's `FrameDecl` has one view.
- **Static cooked instances from IO** (section 5.3), which reach the GPU scene without
  extract: declared as `Renderer::admit` and built by `scene-impl`.
- **A fallible `RenderFeature::declare`.** Decided against (D177): a provider that cannot
  draw declares nothing. A provider's own heap slots and the G-buffer in `FeatureView`
  are stated in "Providers in the geometry pass".

### Of the scene

What the GPU scene's facade leaves out, each with why. None has an extension point here.

- **The geometry pass**, its attachments and formats, its fragment stages, the
  forty-eight pipelines made at load, and what of the triangle pass and the depth target
  remains beside it, are declared ("The geometry pass", "The pipelines made at load").
  `DeclaredFrame::triangles` stays a `PassId`, and names the geometry pass in a frame
  with a G-buffer.
- **Skinned motion vectors.** The pre-pass's output holds the current pose alone, so a
  skinned vertex has no previous position of its own. Decided (D177): the geometry pass
  takes a skinned vertex's motion from its instance and the camera, and the pre-pass
  keeps no earlier pose ("Motion").
- **Per-cluster culling and occlusion culling**, stage two of architecture section 12.4.
  Criterion 1 does not ask for either. A cluster has no bound in `ClusterRecord`; one is
  a wider record and a format version of `Mesh`.
- **A material override for an instance.** Decision 5.7 leaves it to this facade, which
  has none: a cluster's material is its mesh's. The 64-byte line has no free word, so an
  override would be a word of a stream the vertex stage reads, and a field of the block.
- **A scale for a dynamic instance, and a non-uniform scale.** A static instance has a
  uniform scale, from its block. No row carries a scale (present-api), so a dynamic
  instance's is one; a non-uniform scale would break the sphere's bound.
- **A tangent in the vertex.** `Vertex` is a position, a normal and a texture
  coordinate. Decided (D177): the normal map's frame comes from screen-space
  derivatives ("The standard surface"), so the vertex and `Mesh`'s format version stay.
- **Vertex deformation.** `Pipeline::VERTEX_DEFORMED` is binned and drawn; nothing
  deforms.
- **Other pass types.** A `Pipeline` is one of the G-buffer's sixteen. Shadow and depth
  pre-pass types, with their own ranges and draws, come with the pass that needs them
  (decision 5.8). `PassType` names section 12.5's three and their pipelines are made
  ("The pipelines made at load"); the cull's ranges and draws are the G-buffer's alone.
- **Levels of detail made by the cook, block-compressed textures, texture streaming by
  mip.** Levels are authored (decision 5.8); compression is milestone 5's (D170).
- **Defragmenting a pool.** A range is freed whole and taken first fit; nothing moves.
  What that costs is how far above its peak a pool's highest unit lies. In the milestone's
  scenes the static slots alone cycle: a host test replays `field-500k`'s walk of region
  borders in many orders of arrival and holds the greatest slot reached, and `memory-m3`
  reads one order on a device (verification, the row on `Renderer::admit`). The walk's peak
  is 132,714 slots in every order. The slots it reached lie between 136,405 and 165,909 over
  10,000 orders of arrival, a quarter above the peak at the most, and a wander of 5,000
  borders with a peak of 132,738 reached 161,479
  (`the_fields_walk_in_many_orders_reaches_a_quarter_above_the_static_slots_peak`). The
  greatest is that of the orders drawn and not a bound: 50,000 of them reached 169,597.
- **Several views.** One view, one cull, one set of outputs.
- **A forked `palette` or `admit`.** Each takes `&mut Renderer` ("The scene's
  concurrency").
- **The transient slots' rules 2 to 5** ("The heap"), an amendment to
  `lactose-render-graph` by the first lane that samples a transient.
- **`fullDrawIndexUint32` in rhi-api's required set** ("The scene's calls"), made by
  `scene-impl`.

### Of the G-buffer

What the G-buffer's and the lights' facade leaves out, each with why. None has an extension
point here.

- **Shadows, decals, a sky, probes, a directional light.** The plan's decision 5.8 leaves
  shadows and decals out of milestone 3; `Light` is a point or a spot (present-api) and
  the ambient is one radiance. A light reaches every surface in its range.
- **Post-processing and a float lit target.** No pass reads the lit image, so the
  lighting's stage encodes for the display ("The lit target").
- **A reader of the motion target, and a skinned vertex's own motion.** The target is
  written and nothing reads it ("Motion"). The frames' ticks, by which a step past one
  tick could be told, are not in `FrameView`: the first reader adds them.
- **Blending, and a bound forward or depth-only pipeline.** rhi-api has no blend state.
  The 32 pipelines are made and no pass binds one. Where a forward pipeline is bound is
  fixed, the geometry pass after the lighting's draw, and so are its six targets ("The
  pipelines made at load").
- **A second shading model, and a cooked surface.** `SurfaceSample::model` and
  `MaterialRecord::surface` name them. No cooked surface exists: the proposal for one was
  declined as written (D193), so the switch has its one case and `Renderer::admit`
  refuses every surface but zero. A second model is not built, and that decision does
  not rule on one ("The standard surface").
- **A tangent in the vertex.** "The standard surface".
- **A validator in the cook.** A module a validator refuses cooks clean today ("The
  G-buffer's shader interface"); whether the cook runs one is a row of the verification
  list and no lane's of milestone 3.
- **A light kept across frames, and a light's slot.** A frame is handed its lights
  ("Lights"). At 1024 lights the hand-over is 65,568 bytes written a frame; a table keyed
  by `StableKey` would save that and cost the scatter's machinery a second time.
- **Culling the lights before the binning, and a grid sized to the target.** The grid is
  fixed and every bin walks every record ("The bins").
- **A narrower G-buffer**, in formats rhi-api does not have ("The G-buffer").
- **A provider's pass between the G-buffer and the lighting.** A provider draws inside
  the geometry pass or after it ("Providers in the geometry pass").
- **Several views.** One G-buffer, one bin table, one lit target.

## Proof

The null proofs are modules of the `integration` binary: `tests/slots.rs`, the slot table
through a world's sink and through passes by hand; `tests/frames.rs`, frames through a
render graph on null; `tests/graph.rs`, the frame's plans, queues, flushes and shader
checks through a graph on null; `tests/sequences.rs`, present-api's sequences through
`ExtractSink` with the batch scattered on the host by `SceneInstance::scatter`;
`tests/model.rs`, random sequences of passes, batches, losses, refusals and torn frames
against a model of this file's rules; `tests/writers.rs`, writes from several jobs, run
again until two overlapped; `tests/camera.rs`, the orbit against `lactose-input`; and
`tests/cost.rs`, the steering figures, ignored. `src/models.rs`'s loom models hold the
ring's orderings: they search the shipped functions' interleavings over loom's atomics, at
a preemption bound where the search is exhaustive, with each shadow entry checked as one
location, so that a read of it by one use's `prepare` unordered with the next use's write
fails. `src/staging.rs`'s unit tests include three writers' passes racing a sealer on the
standard library's atomics, which fails a reservation or a `begin` that is not one
read-modify-write on real threads; the nightly runs them under Miri with four seeds, whose
weak-memory emulation checks the orderings on the executions those seeds reach and
searches no others. `tests/device.rs` holds the rows that
need a shader to run, as ignored tests that `cargo xtask gpu` runs under its drivers and
validation, with `shaders/renderer/` cooked: the three streams read back through a copy
into a `Readback` buffer, frames held behind an import's `ready` point that the host signals
once a later frame's writes are made and behind a dispatch of about a second at the frame's
head, its rounds timed on the device first under the test's own validation, and each image
against a reference computed on the CPU, with its three counts printed.
`tests/consumers.rs` compiles
what each consumer writes: `renderer-impl`'s proofs (slots through a world's sink, the batch
on null, the streams read back, frames held in flight, the CPU reference), the cost
tests of the ring with no shader, the presentation schedule's remote upload from forked jobs,
the client's frame through a `dyn` object, and a provider written against module `graph`
alone. `tests/values.rs` runs the bodies that are real and holds this file's surface table to
the crate's exports. The static assertions in `src/lib.rs` hold `Renderer`, `ExtractSink` and
`SlotTable` to `Send + Sync + 'static`, `ExtractSink` to `InstanceSink`, `RenderFeature` to a
`Send + Sync` trait object, `RemoteWriter` to `Send + Sync` whatever it borrows, every
description and report type to plain data, and each format to its size.

`renderer-impl` owes its plan row, each sentence against this surface:

| The row's sentence | Shown through | The build that fails it |
|---|---|---|
| Slots are allocated on the CPU, freed from despawns and reconciled after a restore, handed over by extract's sink, with a prediction world's rollback | A world with the sink installed; `SlotTable` after each `prepare` | One that ignores `removed`; one that skips the sweep at a full pass's end |
| (the same) A load that replaces a kind's whole key set at `instances` is placed whole | A full pass of `instances` new keys over `instances` held: `unplaced` zero | One that places before it sweeps |
| (the same) The table does not depend on which kind's pass began first | Two frames, one with the `Prediction` pass begun before the `Server` pass: equal tables | One that applies in begin order across kinds |
| (the same) A region that holds two frames applies its last remote batch alone | A region left by a frame that did not prepare, and one left by a refused `prepare`: frame 1's batch holds `gone` and `kept`, frame 2's `Client` pass removes `gone` and its batch holds `kept`. `gone` holds no slot | One that applies every batch after every `Client` pass: `gone` comes back, and no count shows it |
| (the same) A `Client` pass lost after a batch stops it | The same region, with frame 2's `Client` pass lost for want of room: `lost(Client)`, and no slot of the kind held | One that applies the region's batches whatever kind is lost: frame 1's batch brings `gone` back |
| (the same) A batch that overlaps a `Client` pass is left out | One frame that breaks its ordering, from an empty table: a `Client` pass begins, the batch writes `gone` and `kept`, and the pass removes `gone` and ends; and the batch first, then the pass. In both orders neither holds a slot, `remote_rows` is 2 and nothing is lost | One that compares the batch's opening with the `Client` begins alone: the pass-first order applies the batch over the removal, and `gone` is drawn with no count |
| A batch names each slot once, resolved in batch order and asserted | On null: duplicate rows through `RemoteWriter::write`, then `ScatterBatch` and `FrameStats::duplicates`. Null's assertion is what proves the resolution | One without the resolution: the assertion fires |
| Many duplicates in different workgroups of a large batch | On a device: slots made `LIVE` at a known placement `c0` by an earlier frame, then duplicates from a world pass at a new tick, entries `TAKE_BASE \| HAS_BASE`, each instance's two rows at least 2^15 rows apart in the region (row `i` and row `n + i`); the streams copied out, each slot's `base` and `previous` equal to `c0` and `current` to the kept row. It shows that a resolved batch scatters right; an entry with neither flag reads nothing of its record, so remote rows on fresh slots cannot show it | Without the resolution and with the assertion off, the second entry of a slot lacks `TAKE_BASE`, and run in order its records match: the host's check of the flags fails that build. The records fail one that marks both entries `TAKE_BASE \| HAS_BASE`, at that spacing. Null's assertion is the proof of the resolution |
| The scatter's dispatches each apply their own entries, all of them and no more | On a device: a batch of two runs, of 37 and 5 entries, each `TAKE_BASE \| HAS_BASE`, in a region whose earlier use had a longer batch; every slot read back equal to `SceneInstance::scatter`'s on the host in what the scatter writes | One that reads each dispatch's entries from the batch's first; one that pushes one entry too many; one that rounds the groups down; one that pushes no rows address |
| With the GPU made to lag, the ring never overwrites a region a frame in flight reads | Frames held behind an import's `ready` point, and behind a dispatch of about a second at the frame's head, its rounds timed on the device first, with the next frame's plan compiled before the held frame; `Opened::Wait`; the readback of a held frame after later writes | One whose `open` ignores the point |
| Frame N's readback shows N's camera after N + 1's has been written | The same, with two latches | One camera buffer for all regions |
| An instance in the camera's cell and one in a neighbouring cell along an axis the scene is moved 2^25 + 1 cells on, its triangle covering pixels at the origin, render the pixels they render at the origin | Two scenes 2^25 + 1 cells apart on that axis, with instances in the camera's cell and the next along it: equal images | A shader that subtracts after converting to float: at 2^25 + 1 cells the neighbour's difference converts to zero cells. In one cell alone, below 2^24 cells, or with the neighbour along an axis the scene was not moved on, where every cell converts exactly, it renders the same pixels and fails nothing |
| A record without `LIVE` produces no fragment | A slot freed in frame 2, below the highest slot held: its triangle's pixels are `CLEAR`, and the highest slot's are drawn | One that ignores `LIVE`, which draws the freed record at the placement it last held; one that draws `SlotTable::live` instances, not `extent`. The record is placed at `(2, 2, 2, 1)` and not `(0, 0, 0, 0)`, whose result no specification defines, and which the M1 draws nothing for |
| A world stepped, extracted, rendered and compared with the CPU reference, at a fraction strictly between 0 and 1 | `SceneInstance::drawn`, `CellTransform::apply`, `CameraData::clip`, `shader::{TRIANGLE, PALETTE, CLEAR}`. Exact at each pixel whose centre is at least a quarter of a pixel inside or outside every edge the reference computes in `f64`, decision 5.1's margin, justified from four bits of sub-pixel snapping and 32-bit error at the scene's extent; the others accepted either way, and the three counts printed: surely drawn, surely clear, in the margin, with zero wrong. Of each image's 16,384 pixels, under MoltenVK and KosmicKrisp alike (`--nocapture` runs of renderer-impl fix round 2): the camera's frame 1, Gate and Lag, 404, 15,932 and 48, and its frame 2 0, 16,384 and 0; the held frame whose instance the next frame moves, frames 1 and 2, 392, 15,934 and 58; the far scene at the origin, 798, 15,481 and 105; the freed slot's frames 1 and 2, 784, 15,484 and 116, then 392, 15,934 and 58; the world, 2,428, 13,681 and 275 | One that draws nothing; one that draws every instance in the clear colour; one that pushes a fraction of 1 |
| The first frames on null | A renderer's first frame with nothing extracted, and a frame that frees every slot in a region no writer has used: each submitted, none refused (`undefined-read`) | One that declares the streams or the rows in every frame |
| The sink and the frame agree (present-api's proof row "A rollback in a frame with no step") | present-api's sequences run through `ExtractSink`, the lines read back on a device or computed with `SceneInstance::scatter` on null | One that sets `HAS_BASE` in a dropped tick; one that takes the base at every write |

**Where the device tests run.** In CI's `gpu (lavapipe)` job, where they cannot skip, and on
the M1. A run with no device says that it skipped. Every dependency between the scatter and
the draw passes through device addresses, which synchronisation validation does not track,
and lavapipe runs each dispatch to completion before the next command, so neither shows a
dropped barrier. The barrier between two dispatches of the scatter is the one that matters:
nothing else orders them. Dropped, with the scatter's `FREE` path made to lag, it fails the
test of `65,536` slots freed by one run and given by the next under KosmicKrisp, and the
lag with the barrier kept passes it; without the lag it passes, and under MoltenVK, whose
serial compute encoder orders the dispatches anyway, it passes with the lag. No shipped
shader lags, so `cargo xtask gpu` alone cannot fail the mutation: the mutation and its lag
are a script's, on the M1 and on the desktop. lavapipe's queue thread runs a submit's
commands holding the device's queue lock, which an image view's creation and destruction,
a buffer view's, a sampler's creation, a pipeline's compile and destruction take too (Mesa
26.0.8: `lvp_queue_submit` in `lvp_device.c`, `lvp_CreateImageView` in `lvp_image.c`).
The merge's run under lavapipe failed both held-frame tests in their `Lag` form: frame 1's
lag gives it a shape of its own, so frame 2's compile made a plan's depth image while frame 1
ran, and the host's work waited for frame 1 at every lag. The tests now draw two frames
first, the renderer's first and one of frame 2's shape, and frame 2's plan comes from the
cache, which each test asserts; no other call of the host's work takes that lock, and the
next lavapipe run, CI run 45384226367, held frame 1 behind the lag and ran the form's checks.
Where a lag still does not hold, a probe asks what the device does: an image made after a
pause with a lag's submit pending, on a device that waits for the submit, returns nearer the
lag's end than its own start. There the test passes on its `Gate` form and prints that the
`Lag` form's checks did not run, and why, in a line ending in `retrying` only so that
`cargo xtask gpu` keeps it in its report, which keeps no other line of a test that passed,
until the xtask has a form for a check not run; a device that makes the image at once and
still does not hold frame 1 fails the test, as before. The other two, the
scatter-to-vertex barrier and the barrier across frames, cannot fail as a frame is
declared: dropping the streams' transitions leaves other imports' transitions from
`Undefined` before the same pass (the entries' before the scatter; the camera's, the
vertices', the indices' and the arguments' before the triangle pass), each a full execution
dependency: a mutation fails as the frame is declared only if it drops every transition the
graph records before the pass. Across frames, a write after a read, that is all the hazard
needs, so the mutation is correct by the specification. Before the triangle pass the
mutation drops the memory dependency on the streams alone, which desktop drivers
carry out as a global cache operation, so a desktop run in which it survives does not show
the barrier unneeded.

It also owes:

- a loom model of `Staging`'s open word and the regions' cursors, over the shipped functions
  through a `sync` shim behind the crate's own `loom` feature, with `lactose-renderer` added
  to xtask's `LOOM_MODELS`: that a `begin` and a sealing cannot both succeed, that a pass
  that ends is read whole by the `prepare` that seals after it, that a pass of an earlier use
  of a region is never read as a later use's, that no `prepare` reads an entry of a later
  use, with each shadow entry an access loom checks, that a loss with no region open is
  reported, that no sealing's rows dropped by kind exceed its rows dropped, that a sink
  dropped with a pass open does not keep the region from being sealed, that the `prepare`
  that seals after it reports that pass lost, and that a remote batch written beside a pass
  is read whole, at a preemption bound where the search is exhaustive; and Miri, with four
  seeds, over `Staging`'s tests, one of which races three writers' passes against a sealer
  on threads;
- a test that `ExtractSink::write` from several jobs leaves every row once, run again until
  two writes overlapped;
- as steering, the ring's write cost, and `prepare`'s cost, median and maximum, at 50,000
  incremental rows among 100,000 held, at a full pass of 100,000 held keys, and at a load
  that replaces 100,000 held keys with 100,000 new ones, which `reviewer`'s round-1 model
  put at 18 to 20 ms on one worker.

### The scene's proof

**Status: `scene-impl`'s, `cull`'s, `recovery`'s and `skin`'s rows held.** `scene-design`'s
proof was compile-only: the crate's gates, the static assertions of `src/lib.rs`,
`tests/scene_values.rs`, which runs the bodies that are real (the index form, `Pipeline`,
`HeapLayout`, `CullCounts::draw_offset`, `MaterialRecord::texture_word`, the sizes and the dispatch
bounds), and `tests/scene_consumers.rs`, which compiles what each consumer writes and runs none of
it. `scene-impl`'s rows are held by `tests/scene_frames.rs`, `tests/scene_kinds.rs`,
`tests/scene_records.rs`, `tests/camera.rs`, the device module `device::scene` and the crate's
unit tests. `cull`'s rows are held by the device module `device::cull`, the null tests of
`tests/scene_frames.rs` under "The cull", and `lactose-scene-gen`'s
`station::each_station_counts_by_the_cull`. `recovery`'s are held by the null module
`scene_frames::recovery` and the device module `device::recovery`. `skin`'s are held by the
host tests of `tests/scene_values.rs`, the null module `scene_frames::skin` and the device
module `device::skin`. No test that runs reaches a `todo!()`.

Each rule above is held by a test of the lane that builds it, and is written so that
removing it fails that test. The tests are modules of the `integration` binary (D150); a
row marked device runs under `cargo xtask gpu` on Vulkan and, from `metal-suite`, on
native Metal. The names are the lane's to choose; the mutation is what the lane shows.

| The rule | Held by | The build that fails it |
|---|---|---|
| Each kind's refusals ("Cooked kinds") | `scene-impl`: a valid value of each kind, mutated once for each listed refusal; for each of `Mesh::RADIUS_MAX`, `MeshLevel::SWITCH_MAX` and `StaticInstance::SCALE_MAX`, the bound itself accepted and the next float above it, `next_up(MAX)`, refused | A `validate` without the check; a bound in `validate` other than its constant |
| One byte string, the version rule, the loaders' dependencies | `cook-mesh`, `cook-region`: golden bytes for each kind, a round trip both ways, a loader given another set. **Done for the mesh, material and texture kinds** (`cook-mesh`, D176): `tests/cooked/mesh.rs`, `material.rs` and `texture.rs`, each kind's golden bytes at version 1, `decode` inverting `encode` both ways, bytes of another version a version mismatch, and each loader refusing a dependency set that lacks what its asset names, the texture's taking none. **Done for the static block** (`cook-region`, D175): `tests/cooked/static_block.rs`, its golden bytes at version 1, `decode` inverting `encode` both ways, bytes of another version a version mismatch, bytes shorter or longer than their header says and a block `validate` refuses refused, and the loader refusing a dependency set other than its meshes | A changed byte with the version left: the mesh's radius and bone count swapped in `encode` and `decode` failed `the_mesh_is_its_golden_bytes_at_version_one` and four other tests, as did the mesh's level and part counts swapped, whose goldens hold every count distinct, and the material's surface dropped failed `the_material_is_its_golden_bytes_at_version_one` and two other tests, its golden's surface not zero; a loader that ignores its dependencies: the mesh's failed `the_loader_holds_its_dependencies_to_the_materials`; the static block's instance written with its scale before its mesh in `encode` failed `the_static_block_is_its_golden_bytes_at_version_one` and `decode_inverts_encode_and_encode_inverts_decode`, and four of `lactose-cook`'s region tests |
| `with_scene`'s and `admit`'s refusals, and nothing left made after one | `scene-impl`, null: one description for each of `with_scene`'s refusals in "The scene's errors", among them an `arrival_bytes` four below `SceneDesc::LARGEST_WHOLE_UNIT`, null's leak check after, and a unit test that every unit a frame carries whole is at most that constant; one arrival for each of `admit`'s (no scene, the 32-bit check, a surface, a texture past `arrival_bytes`, a region held, a set not closed, an asset twice, two blocks, a block naming a mesh with bones, a `validate` refusal, a version, each pool), the pools and counts compared before and after | A missing check; a buffer made before a later check fails |
| The first frames: one plan, nothing read undefined | `scene-impl`, null: a renderer's first frames with nothing admitted, then with arrivals, palettes and a release, each submitted, the graph's plan count at one; the same first frame of a renderer whose `mesh_records`, `clusters`, `index_bytes`, `skin_vertices` and `materials` are each zero; a dynamic instance placed in the first frame, and in the frame after a torn first frame, whose place line reads back `LIVE` after it; a set carried in the first frame against the same set carried after an empty first frame, the tables equal | No seed, no first vacate, or a pass declared only when it has work; a table or pool of a capacity's bytes alone, which null refuses at zero; the first vacate recorded after the placements; a seed copied into a table the frame carries bytes into |
| Allocation is lowest first fit and a function of the calls | `scene-impl`, null: one sequence of arrivals and releases with each set in two orders, the buffers read back equal; a freed range taken by the next arrival that fits. No texture arrives again after a release, and `Textures` and `TextureBytes` stay below their capacity: where those two pools free depends on which frames had completed, so the sequence would not be a function of the calls alone | A map's iteration order; best fit; a bump allocator |
| A refusal is whole | `scene-impl`, null: an arrival that overflows each pool in turn, `memory` and the buffers compared before and after | A pool reserved before a later one refuses |
| The order carried, the budget, nothing half-arrived | `scene-impl`, null: `arrival_bytes` small against the set, every table and stream read back after each frame, and on each frame's readback the invariant asserted: every `LIVE` line names a mesh whose records, clusters, vertices and indices, and whose materials and their texture slots, have all been carried; a dynamic instance of an arriving mesh | A tag before the mesh's last byte; a block carried before its meshes; a place line without its turn line |
| A torn frame carries nothing | `scene-impl`, null: a frame torn mid-arrival, the next frame's copies and `RegionStatus::pending` | Counting at `prepare` |
| Shared assets and versions | `scene-impl`, null: two regions with one mesh, released in each order; the mesh again at another version | Freeing at the first release |
| A release mid-arrival keeps a shared asset's rest | `scene-impl`, null: two regions share a mesh, the first released while the mesh is part carried under a small `arrival_bytes`; the tables read back after each frame, the mesh's records, clusters, vertices and indices whole before the second's block is `LIVE`, and the second's `pending` taking the mesh's rest at the release; three regions sharing a mesh, admitted in an order unlike their ids', the first admitted released mid-arrival, the older remaining holder's `pending` taking the rest and the newer's not | Dropping every queued item of the released region; the rest given to the newest holder |
| An asset held at its version is not validated again | `scene-impl`, null: a second region's handle of a held mesh's id and version whose indices `validate` refuses in a mesh new to the scene, admitted, and its `Admission::bytes` the block's alone | Validating every asset of the set |
| A call between `prepare` and `submitted` changes nothing prepared | `scene-impl`, null: `admit` and `release` made between a frame's `prepare` and its `submitted`, the frame's copies, tags and vacates against the same frame prepared without them, then the next frame's | A `release` that drops what the prepared frame packed, or vacates its run in that frame; an `admit` whose bytes the prepared frame carries |
| A handle is held until its last byte is carried | `scene-impl`, null, a unit test inside the crate, since `UntypedHandle` shows no count: the handles the renderer holds after each `submitted` of an arrival carried over several frames, and after a torn one | Handles dropped at `admit`'s return, at `prepare` or at a torn frame; kept past the carrying frame's `submitted` |
| A region leaves with every pool back at its count | `scene-impl`, null and device: `memory` before `admit` and after `release` and the `open` that follows the frames' completion; the run's flags read back zero | A range not freed; a texture's slot cleared while a pending pass lists it (`uuwp-used`) |
| The swap keeps the scatter's rule | `scene-impl`: milestone 2's tests of `InstanceRecord` over `SceneInstance`, null and device | Any change of the three steps |
| A static line is `SceneInstance::of_static`'s bytes | `scene-impl`, null: the place and turn streams read back against the block | A line built otherwise |
| Tags: the mesh resolved, `NO_MESH`, one walk a frame | `scene-impl`, device: the place stream read back as meshes arrive and leave under held instances; `SceneStats::retags` | A tag for every slot every frame; no retag at a departure |
| Cell plus offset | `scene-impl`, device and the host's `SceneInstance::drawn`: an instance 2^20 cells from the origin and one at the origin, the same pixels under a camera in the same cell as each; and the one that holds section 12.4's rule, `an_instance_in_the_next_cell_past_a_floats_integers_draws_from_the_cells_difference`, the camera and an instance 0.3 metres apart in neighbouring cells past `2^25`, against the reference. The same-cell test cannot hold the rule under fast math, which may cancel the two cells' products exactly | A centre computed from absolute positions |
| The heap: the layout, the defaults, a slot's life, a material's words | `scene-impl`, null and device: a material with each use present and absent read back; a texture sampled in the frame that carries it and released | A slot written after its pass began (`heap-layout`); a slot outside the range |
| The memory report | `scene-impl`, null: each pool's four counts through arrivals, refusals and releases; the classes against the sizes asked for | A `peak` that follows `used` down |
| `ViewData::orbit` is the camera's sample, and its planes its frustum | `scene-impl`, host: the first 80 bytes against `CameraData::orbit`; the corners of the frustum on each plane. `the_views_numbers_are_its_own_narrowed_once` is a change detector: a build from the unnarrowed matrix gives the same bits | Planes from another sample |
| The cull's rule, by step | `cull`, device against the 64-bit reference, as a multiset of triangles for each pipeline at every station of `field-500k` (criterion 1(b)); the plan's four logic mutations. **Done** (`cull`): `device::cull::each_station_draws_the_references_triangles` at `near`, `far` and `away`, and on native Metal each mutation fails it: a plane flipped, "the device drew None, the reference allows [Some(2)]"; the level off by one, "the device drew Some(1), the reference allows [Some(0)]"; the index base, "the triangles drawn are not the reference's"; a count dropped, "pipeline 1's arguments" | Each mutation: a frustum plane flipped, the level of detail off by one, a cluster's index base wrong, a pipeline's count dropped |
| Every product of the rule is finite | This branch: `scene_values::the_cull_bounds_keep_every_product_finite`, which reads `Mesh::RADIUS_MAX`, `StaticInstance::SCALE_MAX` and `MeshLevel::SWITCH_MAX` and takes each product at its worst, the switch's at its pinned 16; `scene-impl`'s refusal just past each bound, in "Each kind's refusals" | A constant changed without the proof; a bound raised past the largest float; a `validate` without the bound or with another |
| The margin | `cull`, device: every instance whose outcome differs from the reference is within its boundary's `ViewData::margin`, over the station and over instances placed in 64-bit floats on a sweep from 0.25 to 2 `ulp(m)` in steps of 0.125 on each side of each plane, of the range and of a level's switch. **Done** (`cull`): `device::cull::instances_about_each_boundary_differ_only_within_its_margin` and the station test; on native Metal, MoltenVK and KosmicKrisp alike, no instance of a station differs from the exact rule, and of the sweep's 240 within a margin 5 differ, 3 of 30 about the range, the farthest 0.5 `ulp(m)` from it, and 2 of 30 about a level's switch, the farthest 0.338 `ulp(m)`; none about a plane. The test takes `ulp(m)` from its own `m` with `next_up`, not from `ViewData::margin`; the M1's largest difference is 0.5 `ulp(m)`, so the M1 cannot fail a 1-ulp build, and the row's failure is owed to a device that misclassifies past one `ulp(m)` | Margins of one `ulp` on a device that misclassifies a placed instance more than one `ulp(m)` from its boundary, which takes an error at that instance larger than its distance; a cull that divides |
| What the cull passes over | `cull`, device: lines without `LIVE`, with `NO_MESH`, and unskinned among the drawn. **Done** (`cull`): three rows in view of `near` in the station test, each asserted drawn nowhere; a cull that draws a line without `LIVE` fails it on native Metal, "slot 50000 drew with no mesh or no LIVE" | A cull that reads a mesh record first |
| One draw for a pipeline | `cull`, null: a wrapper over the encoder counts one `draw_indexed_indirect` with a count of one for each pipeline with a cluster, and no other draw outside a provider's passes and draws (criterion 1(a)); in a lit frame `lighting` counts the lighting's one draw beside them ("The G-buffer's proof"). **Done** (`cull`): `scene_frames::geometry::a_frame_draws_once_for_each_pipeline_with_a_resident_part`, over a mesh of each of five pipelines and no instance; and over the 500,000 instances of `field-500k`, without the lighting and with it, `scene_frames::geometry::lighting::a_frame_over_the_field_s_instances_draws_once_for_each_pipeline` | A draw for a cluster or an instance; a second draw for a pipeline, which fails both |
| The overflow rule | `cull`, device: the outputs filled with a canary, capacities below the station's count, for the entries and for a range; `drawn + dropped` against the reference. **Done** (`cull`): `device::cull::a_frame_past_its_capacities_keeps_the_canary_and_counts_what_it_drops`, the capacities half the need at `near`, and on null `scene_frames::the_cull_s_outputs_keep_a_canary_through_a_frame_null_runs_no_stage_over`. A compaction that writes one index past its range fails the first on native Metal, "pipeline 1: a triangle outside its entry's". A count taken before the clip is not run on the M1: its draw would fetch indices past the compacted buffer | A compaction that does not clip; a count taken before the clip |
| The 32-bit check | On null, a mesh one triangle past the bound refused and one at it taken, without bones (`scene-impl`) and with them, where the bound is of `D` alone; and both kinds at their bounds over the client's ceiling of slots, whose entries stay below `2^32`; each refusal's message read for the mesh, its triangles and the bound | No check; the dynamic slots alone counted for every mesh; every slot counted for a mesh with bones |
| The report | `cull`, device: `cull_report` one frame behind, none for a torn frame. **Done** (`cull`), on null: `scene_frames::a_frame_with_the_cull_records_its_passes_and_its_report_is_read_a_frame_behind`, which a report read before its point fails at null's `pending`; on a device the overflow test's report and `SceneStats` | A report read before the region's point |
| The eighteen hazards | Rows 17 and 18 are `bin-report`'s: "Rows 17 and 18 on the M1", after the hazards' table. The first sixteen, `cull`: each row of "The cull chain's hazards" where its last column says, a lagged run on the desktop or the laptop or a null test; a row marked review is held by review and not by a test, and under MoltenVK and native Metal the M1 fails none of the lagged mutants. **Done on the M1, owed on the desktop and the laptop** (`cull`): the null rows by `scene_frames`' tests; the thirteen builds in `tools/xtask/barrier-mutations.py`, whose runs under KosmicKrisp the paragraph after the hazards' table gives | Each dropped barrier, fifteen builds: rows 1, 2 and 16 one build, run with each producer lagging, and rows 6 and 8 one; a closing state left out (14); a report outside `HostRead` or read before its point (15) |
| Skinning: the pre-pass's rule, the palettes dropped, the range's life | `skin`, device against `SkinVertex::apply` within its bound; null for the counts. **Done** (`skin`): on the host, `scene_values`' golden bytes of a bone and `SkinVertex::apply` worked by hand (the weights over 255, each sum left to right, a zero bone, a joint of weight zero outside the palette, and one case pinned to the bit at every step); on null, the seventeen tests of `scene_frames::skin` (each refusal, each cause dropped counted once and the palette skinned the last given, the range's life and its tags, a mesh record taken again in one frame by another mesh or by the same at another version, `unskinned`, the split at `compute_groups` with each mesh's own firsts in both pools, the flush, one plan, a held frame's region, a renderer made again, a device error at any create with the stage, a torn frame and a frame torn before the scene prepared it, a palette given to the next region kept across a torn frame and an undeclared submitted one, one key in two worlds, palettes that fill the region exactly, and the pre-pass between the arrivals' copies and the geometry pass's draws, the output's `ShaderWrite` to `ShaderRead` between); on the device, `device::skin::the_pre_pass_writes_the_host_s_rule_within_its_bound`, four walkers and two instances of a four-vertex mesh a frame under the walker's clip keys, seeded random and edge palettes, with a canary past every range, then a frame that gives two instances alone, the others reading back their bytes bit for bit and drawn, and a frame that gives one instance two palettes; `device::skin::a_mesh_is_skinned_in_the_frame_it_arrives`, the walker and the small mesh each skinned within the bound in the frame whose arrivals make it resident; `device::skin::a_skinned_vertex_s_motion_is_its_instance_s`, whose moved quad is drawn at the pixels its frame's palette puts it, against the host's projection; and `device::skin::a_held_frame_skins_its_own_region_s_palettes`, run again under Metal's API validation alone. On native Metal each device mutant fails: the bone's bytes with the translation first or transposed, "position 2 is 1, the host's 0" (and the golden bytes); the stage's fallback at zero length dropped, "no normal's sum, the vertex's own" read back NaN; the first palette of a frame skinned, at the two-palette frame; a dispatch's palette or output offset left at the first instance's; the stage's guard dropped, "the bytes before vertex 19592", the canary; one palette buffer for every region, the held frame's "frame N's vertex 0"; the pre-pass declared after the geometry pass, the motion test's "pixel 1628: this frame's pose" (and on null the order test); a range given back at a frame with no palette, "instance 2 is skinned", and on null the count of `unskinned` and the range test's tags. On null: the weights over 256 fail five host cases and the influences summed in reverse `each_sum_runs_left_to_right`; the host's fallback dropped, `a_zero_bone_keeps_the_vertexs_own_normal`; a palette skinned for another bone count, the count of its cause; a range kept after its slot is freed, `Pool::SkinnedVertices`' `used`; a range kept across a mesh change, the range test's change to a mesh of the same count; a range kept beside another mesh at its record, or the same mesh at another version, `a_record_taken_again_by_another_mesh_keeps_no_range`; the last palette chosen by key without its world, `one_key_in_two_worlds_is_two_instances`; palettes that fill the region refused, `palettes_that_fill_the_region_exactly_are_accepted`; the translation added first, the normal times its length's reciprocal, or the weight times 1/255's, `each_step_is_the_one_the_rule_names_to_the_bit`; the stage's pipeline left out of the drop or of a failed create's clean-up, `a_device_error_at_any_create_with_the_stage_leaves_nothing_made`; a frame torn before the scene prepared it keeping its palettes for the next, `a_frame_torn_before_the_scene_prepares_it_skins_its_palettes_nowhere`; the next region's palettes dropped with a torn frame, `a_palette_given_to_the_next_region_survives_the_torn_frame_before_it` and `a_palette_given_to_the_next_region_survives_an_undeclared_submitted_frame`; the vertex pool's and the skin pool's firsts swapped, the split test's firsts; `unskinned` not counted, four tests; no split, the wrapper's dispatches; no `ResourceExhausted`, the refusal test; the flush dropped, `unflushed`; each of the pass's three reads undeclared, the graph's refusal of an address the pass does not declare; its write undeclared, a pass that writes nothing and records no dispatch, which the dispatch tests read. The length check beside the mesh's identity fails no test: the same mesh at its version has the same count, so it is a defence | A bone's bytes in another order; the weights over 256 or the influences summed in another order; no fallback for a normal of zero length; a palette skinned for another bone count, or not the last of its frame; a dispatch's offset left at another's; no guard; one palette buffer for every region; a range kept after its slot is freed or across a mesh change, beside another mesh at its record or another version, or given back at a frame with no palette; the last palette chosen without the world; a full region refused; a step of the rule in another form; the stage's pipeline leaked; a torn frame's palettes kept; the next region's palettes dropped with the frame before it; the pre-pass after the geometry pass; two pools' firsts swapped; `unskinned` not counted; no split; no `ResourceExhausted`; no flush; a buffer of the pass undeclared |
| The reach | `skin`, device: a character posed at its reach at the frustum's edge is drawn while a vertex is in view. **Done** (`skin`): `device::skin::a_vertex_past_the_rest_radius_keeps_its_instance_drawn`, the walker's chain from its top joint straightened toward its farthest vertex, which goes 2.27 m out, past its rest radius of 1.77 m and within `Mesh::radius`, 2.37 m; the instance is turned so that the vertex points into the view and stepped across the frustum's bottom plane in 13 placements, from the rest radius's sphere wholly outside with the vertex inside to every vertex outside, each clear of the cull's margin; at each of the 10 with a host-skinned vertex inside every plane the cull's counters, read back, count the instance drawn. With `Mesh::radius` at the rest radius (a ten-thousandth above it, which `admit` accepts) it fails on native Metal, "step 0: a vertex in view is drawn", the cull counting it culled | The rest pose's radius as the bound |
| Recovery's entries | `recovery`: `regions` on a lost renderer, then `with_scene`, `admit` and a full extract on a new device. On null, `scene_frames::recovery::a_renderer_made_again_from_its_regions_holds_the_same_tables_and_streams`: `regions` makes no device call, and the new renderer's tables and streams equal the lost one's byte for byte. On native Metal, `device::recovery::a_renderer_made_again_after_the_watchdog_s_loss_draws_what_it_drew`: the frame read back after the watchdog's loss and the rebuild equals the frame before it, byte for byte, and each is the reference's, its static block drawn again. A region admitted, released and admitted again draws what it drew (D182): `device::recovery::a_region_released_and_admitted_again_draws_what_it_drew`, on native Metal and under MoltenVK and KosmicKrisp | A `regions` that calls the device |
| What is `Send` and `Sync` | This branch: the assertions of `src/lib.rs` | A field that is neither |

It also owes, as steering and not as bounds: `scene-impl`, the cost of `admit` for
`field-500k`'s set and of `prepare`'s arrival copy at each `arrival_bytes`, the walk a
retag makes over 100,000 held slots, and how a cycle of regions fragments each pool;
`skin`, the dispatches of 256 characters, whose host side `pose` measured: 0.993 ms of GPU
time a frame on the M1 ("Skinning").

**The frame's cost by stage** (`cull`, decision 5.1's band) was read on the M1 on native
Metal without a validator, at 2560 by 1440 with no lighting, by the milestone 3 plan's
method, on 12 December 2026 with nothing else running (load averages 2.91 at the hold's start
and 2.45 at its end). These figures are steering: `reviewer-gpu`'s sketch, run beside them,
read 4.150 ms at `far` after the rounds, outside a twentieth of its 3.949 ms of 9 December,
and the band's reading, in a later hold that day, is `docs/verification.md`'s row on the
band. `device::cull::the_frames_gpu_time_at_each_station_and_weight` reads it, run by name
with `LACTOSE_GPU_CURVE` set to its rounds: at each station 10 s back to back, then 60
frames, each prepared and recorded while the one before it is on the GPU and submitted when
that one completes, with 50,000 rows moved every frame. Each frame's time is
`MetalDevice::gpu_time`'s; the idle interval is the time from one submit to the next less the
first frame's time, and the preparation is the host's open, write, `prepare`, declaration and
record of one frame. The stations and the field's own range were `field-500k`'s at its first weight,
of 1,000,000 triangles a station, the other weights moving the range alone; its defaults now draw
500,000 (D170's second addendum). Each figure is the range of three rounds' medians over the 60
frames, in ms:

| Station, triangles | Frame | Idle interval | Preparation |
|---|---|---|---|
| `away`, none | 1.87-1.89 | 3.88-3.95 | 5.72-5.80 |
| `far`, 499,984 | 4.42-4.46 | 1.52-1.58 | 5.91-5.98 |
| `far`, 966,080 | 4.67-4.81 | 1.38-1.57 | 6.14-6.19 |
| `near`, 1,031,488 | 4.57-4.73 | 1.45-1.75 | 6.18-6.27 |
| `far`, 1,500,000 | 5.34-5.74 | 0.98-1.13 | 6.31-6.85 |
| `far`, 2,000,000 | 6.26-7.21 | 0.35-0.37 | 6.51-7.25 |

The preparation outlasts the frame at every station, so each frame waits on the host and
the remainder is idle however the loop is ordered. The reading's binary is built with the
workspace's crates optimised as their dependencies are (`--config
profile.dev.opt-level=3`); at the dev profile's level 1, at `far` in an earlier hold, the
preparation read 15.9 ms, the idle interval 6.7 ms and the frame 9.06 ms. The table is the
first reading's, at opt-level 3 and at the plan's first weight, and is steering. Since D170's
second addendum the band is read in the release profile on the frame lit by none, each reading
listed by `LACTOSE_GPU_CURVE_READINGS`, and the figures are `docs/verification.md`'s row on
the band.

Since D170's third addendum the band is read on Metal in the loop that keeps the GPU at work
between frames (decision 5.17), which a reading's fifth field names:
`station:lights:rows:wait:fill`, the band's being `far:0:all:0:fill` and `near:0:all:0:fill`.
A reading without it runs the committed loop above, as Vulkan's does. From each frame's submit
a thread of the test keeps four dispatches of `shaders/measure/filler.slang` in flight on the
graphics queue, each of 1,024 groups of 64 threads and each waiting for that frame's
completion. Once the next frame is recorded and the frame before it has completed, the host
stops the thread, waits for the dispatches it left in flight, reads that frame's GPU time and
submits the next. The ten seconds run the same loop, so their frames are submitted one at a
time, as the line says. The filler is sized once a reading, before the ten seconds: five
dispatches of 4,096 rounds, each submitted alone and read by `MetalDevice::gpu_time`, their
median scaled to 0.25 ms, which reads about 0.2 ms on the M1, as the stage reading's filler
did. A sizing with no time fails the test, and so does a sized dispatch under a fifth of
0.25 ms. Every filler is a submit on the frame's graphics queue, and the device keeps each
queue's latest 256 submits timed, so each frame is read before the next submit and not at
the loop's end, and the thread submits at most 128 fillers for one frame: past 256 less the
frame's own submits the frame's submit is let go and its read fails, which a host held up for
about 50 ms would reach. A quiet reading's interval held a median of 8 to 12. Once an
interval reaches the bound the thread waits for the host and the GPU idles, so the line
counts those intervals. The line gains the filler's rounds, a dispatch's time at the sizing,
and the fillers each interval held, as their median, least and greatest. In the filled loop
the line's idle interval holds the fillers and is not the GPU's idle time.
`device::cull::no_filler_overlaps_a_frame_of_the_filled_loop` holds that no filler overlaps a
frame: 36 frames of the loop at `far` with the rows moved, in which every interval holds a
filler and every frame reads a time before the next submit, run under both validators and
again under API validation alone, where the GPU's work is not run one submit at a time. A
filler submitted on the compute queue without its wait for the frame fails it, the frame
reading no time, and so does the host's wait for the dispatches in flight removed, the read
refused as pending. It holds that the fillers keep clear of the frames, not that they keep
the GPU at work: no filler is timed once the loop runs, so fillers that pushed no rounds in
the loop would pass it, and only the sizing's figure is held to its floor. Nor can it fail
where a filler's wait for the frame is dropped on the graphics queue: on the M1 that queue's
order ran such a filler after the frame, an order Metal does not promise, so the wait stays,
and its proof is the compute queue's.

The stages are Metal counter samples at each pass's boundaries, from a build instrumented
for it and not committed, one round's medians in the same hold. The instrumented frame is
slower than the committed one, and it too waited on the host: at `far` and `near` its
preparation read 6.5 to 6.7 ms and its idle interval 1.6 to 1.7 ms. The geometry pass is the
span from the vertex stage's start to the fragment stage's end, not the two stages' sum:

| Station, triangles | Scatter | Reset, cull, finish | Compaction | Vertex | Fragment | Geometry pass | Frame |
|---|---|---|---|---|---|---|---|
| `away`, none | 0.30 | 1.09 | 0.01 | <0.01 | 0.40 | 0.42 | 1.92 |
| `far`, 966,080 | 0.29 | 0.92 | 0.29 | 1.16 | 2.26 | 3.53 | 5.19 |
| `near`, 1,031,472 | 0.29 | 1.01 | 0.37 | 1.38 | 1.72 | 3.11 | 4.86 |

`reviewer-gpu`'s sketch, run beside it in the same hold, read 3.945 ms at `far` before the
rounds and 4.150 ms after them, and 1.683 ms at `away`. At `far` its stages are the frame's
but for the scatter, 0.19 ms, and the fragment stage, 1.25 ms with its lighting pass against
the frame's 2.26 ms without one.

### The G-buffer's proof

**Status: held.** `lighting-design`'s proof is the crate's gates, the static
assertions of `src/lib.rs` (each record's size, the G-buffer's bytes against `Target::format`
and the pass's 32 bytes of colour, the push blocks against `PUSH_BYTES_MAX`, the bin table's
size and the binning's groups, the masks, `LightBin::slice` at its ends, `Pool::Lights`' place,
what is `Send` and `Sync`), `tests/lit_values.rs`, which runs the bodies that are real
(`Target`, `PassType`, `ColourTargets`, `Pipeline::cull`, `LightBin::index`, `place` and
`slice`, the constants, `Pool::Lights`, `FeatureView::with_g_buffer`, `GeometryDraws::new`), and
`tests/lit_consumers.rs`, which compiles what each consumer writes and runs none of it. `cull`'s
rows are held by the device module `device::gbuffer`, the null tests of
`tests/scene_frames/geometry.rs`, and the host tests of `tests/lit_values.rs`; `lighting`'s by
the device module `device::lighting`, the null tests of `tests/scene_frames/geometry/lighting.rs`
and the host tests of `tests/lit_values.rs`. Each **Done** below names the test and the mutant
that fails it; a device row's mutants ran on native Metal.

Each rule above is held by a test of the lane that builds it, written so that removing the
rule fails the test, as "The scene's proof" has it. A row marked device runs under `cargo
xtask gpu`, on Vulkan and on native Metal (lane `metal-suite`, D179). A stage is proven by
the lane that writes it: `cull` writes the G-buffer's two stages and holds every value
they write by a readback, in the frame without the lighting, where the five targets have
memory of their own on every backend and a copy pass reads one without changing the plan
under test. `lighting` holds the lit image and, on native Metal, the frame in which
nothing of the G-buffer is stored, which reads no target back.

| The rule | Held by | The build that fails it |
|---|---|---|
| The pass's declaration: six attachments, their loads, `local_read`, the buffers once, the slots, no `sampled` | `cull`, null, without the lighting; `lighting`, null, with it: the plan's passes and uses read back from `CompiledPlan`. **Done** for `lighting`'s part: `scene_frames::geometry::lighting::the_lit_pass_reads_the_five_locally_and_names_the_lights_once` | A target declared `local_read` without the lighting; a buffer named twice; a transient declared only in a lit frame |
| What the pass records, and criterion 1(a) | `cull`, null: the encoder wrapper of "One draw for a pipeline", in the frame without the lighting. `lighting`, null: the same test in a lit frame finds the same draws, then one `local_read` and one `draw` of three vertices and one instance, after every provider's recorder; and null's refusal of that draw with the local read left out. **Done** for `lighting`'s part: `scene_frames::geometry::lighting::a_lit_frame_draws_each_pipeline_once_then_reads_locally_and_lights_once` and `scene_frames::geometry::lighting::a_lit_frame_records_the_providers_before_the_local_read`; the local read left out fails the first and the declaration's test by null's refusal, a second lighting draw the first, and a provider's recorder run after the local read the second | A draw for a pipeline with no resident part; a local read before a provider's draws; a second lighting draw; the local read left out, which on the M1's devices only MoltenVK's readback of the lit image sees ("The G-buffer's calls") |
| The head is pushed whole and the vertices' address where `SKINNED` changes | `cull`, null: the pushes counted and their bytes read from the wrapper, over a scene with skinned and unskinned pipelines interleaved | The address pushed once; the head pushed for every pipeline |
| The G-buffer is never stored where it is memoryless | `lighting`, null: `CompiledPlan::transient` gives `Memoryless` for the five and the depth under a set that survives the local read, and other memory under one that does not; `lighting`, device, on native Metal: the lit frame under the gate's two validation passes (decision 5.18), which refuse a memoryless attachment that is stored, in a test that also reads that frame's plan for the five and the depth and reads no target back, since a readback is a kept use. **Done**: `scene_frames::geometry::lighting::the_g_buffer_is_memoryless_where_it_survives_the_local_read` and `device::lighting::the_lit_frame_s_g_buffer_is_memoryless_where_the_device_allows`, `Memoryless` for all six on native Metal under both validators; under MoltenVK and KosmicKrisp the test asserts the memory is not memoryless | A second pass of the renderer's that names a target; a store action of `Store` |
| A kept use stores the target | `lighting`, null: a frame with a caller's copy pass over one target, the plan's memory and store for it **Done**: `scene_frames::geometry::lighting::the_g_buffer_is_memoryless_where_it_survives_the_local_read`, whose caller's copy pass over the normal target gives that target memory and leaves the rest memoryless | A target left memoryless under a later use |
| Without the lighting the lit target is the clear | `cull`, device: the lit target read back. **Done**: `device::gbuffer::each_target_holds_the_stage_s_sample_packed`, which a clear of another colour fails | A lighting draw in an unlit renderer |
| Each target's bytes: `GBufferTexel::pack` | `cull`, host: `pack` and `surface` against values worked by hand, each channel's ends and a tie, the normal's four bytes in their order, a motion past a half float's range; `cull`, device, in the frame without the lighting: each of the five targets read back by a copy pass over a surface of one sample, against `pack` of that sample worked by hand, within the bounds below. **Done**: `tests/lit_values.rs` and `device::gbuffer::each_target_holds_the_stage_s_sample_packed`. The largest differences, the same on native Metal, MoltenVK and KosmicKrisp: `Base` 0; a half float, one unit; the normal's word, one unit of a coordinate, and the decoded normal within 1.97e-5 of the host's; `Distance` 0 units. The roughness and the metallic factor swapped fail the host's tests and the device's; the normal's halves swapped fail the device's, "lean u"; a distance of the depth fails it, "factors" | A channel in another target; the normal's two halves swapped, or its bytes in another order; a distance of the fragment's depth |
| The cleared pixel is no surface | `lighting`, device: a frame of an empty scene, the lit target the clear at every pixel. **Done**: `device::lighting::an_empty_scene_s_lit_target_is_the_clear` | A lighting stage that shades a distance of zero |
| The position from the distance | `lighting`, host: `surface_point` of a pixel and its `w` against the point the reference's rasteriser interpolated, within the rounding of 32-bit floats; device, by the lit image. **Done**: `lit_values::the_surface_point_is_the_pixel_s_centre_at_its_distance`; the position a pixel off in the lighting's stage fails the lit image | A position from the depth; a pixel's corner in place of its centre |
| The lit target's formats and the display's bytes | `lighting`: `with_g_buffer` with each `Format` as the target, null; `display` against the sRGB function in 64-bit floats, host **Done**: `lit_values::the_lit_target_is_an_eight_bit_format`, which an `Rgba8Srgb` accepted fails, beside `cull`'s `scene_frames::geometry::with_g_buffer_refuses_each_row_and_leaves_nothing_made`; `lit_values::the_display_is_the_srgb_function`, which an exposure applied after the encoding fails | An `Srgb` target accepted; an exposure applied after the encoding |
| The standard surface: each factor, the clamps, the occlusion, the normal's decoding and its green | `cull`, host: `MaterialRecord::sample` against values worked by hand, the flat texel giving `n`, a sum of no length giving `n`; `cull`, device: the normal target read back over a quad whose normal texture leans along `u` and over one whose texture leans along `v`, against the normal worked by hand; `lighting`, device: the same quads lit from each side. **Done** for `cull`'s part: green along `v` fails `lit_values::the_standard_surface_by_hand` and the device's "lean v"; the scale on `m.z` fails both, "lean u" on the device; for `lighting`'s, `device::lighting::the_leaning_quads_are_lit_on_either_face` on native Metal, MoltenVK and KosmicKrisp, the quads leaning along `u` and along `v` | Green along `v`; the scale on `m.z`; no clamp |
| The derivative frame, on both backends and both faces | `cull`, device: the normal target of the leaning quads read back, drawn facing the eye, mirrored in `u`, and as the back face of a `TWO_SIDED` pipeline, each against a normal worked by hand from "The standard surface" and from no reference; `lighting`, device: the lit side compared with the reference. **Done** for `cull`'s part, on native Metal, MoltenVK and KosmicKrisp: no determinant's sign fails "lean u"; a back face not reversed, and `n` negated before the frame, fail "lean u, the back face"; for `lighting`'s, the same three, the lit sides of both quads facing the eye and as back faces against the reference (`device::lighting::the_leaning_quads_are_lit_on_either_face`) | A frame without the determinant's sign; a back face whose normal is not reversed; a back face whose `n` is negated before the frame is built, which mirrors the lean |
| The surface switch is one call | `cull`: a review of the module and of its stage's one call; `lighting`: the same of each stage it adds; `surface-dispatch` replaces the body alone and the frame's bytes stay | A stage that reads `MaterialRecord::surface` beside the call |
| Alpha: the stage discards, the surface does not | `cull`, device: an `ALPHA_TESTED` material at, above and below its cut-off, and the same material in a pipeline without the axis: the distance target read back, zero where the stage discarded and the quad's `w` where it did not. **Done**: `device::gbuffer::each_target_holds_the_stage_s_sample_packed`; a discard without `ALPHA_TESTED` fails "alpha below its cut-off, not alpha-tested", and one at the cut-off "alpha at its cut-off" | A discard in a pipeline without `ALPHA_TESTED`; a discard at the cut-off |
| Motion: the value, the step, the first frame, a torn frame | `cull`, host: `MotionView::step` and `motion` by hand; `cull`, device: the motion target read back for an instance moved in the image plane under a still camera, a still instance under a camera moved in its image plane, the first frame and the frame after `torn`, against the host's `motion` within a half float's rounding. **Done**: `lit_values::the_motion_and_its_step_by_hand`, `scene_frames::geometry::the_latch_writes_the_motion_record_after_the_view` and `device::gbuffer::the_motion_target_holds_the_host_s_motion`, each within one unit of a half float on the three; `before` kept across `torn` fails the latch's test and the device's "the first frame after torn", the earlier position at this fraction "an instance moved", and a `step` of the difference where it is negative the latch's test and the host's | `before` kept across `torn`; the earlier position at this frame's fraction; a `step` of the difference where it is negative |
| A skinned vertex's motion is its instance's | `skin`, device: a posed character whose instance does not move under a still camera, the motion target read back and zero, in a frame of a renderer made without the lighting. It is `skin`'s since `lighting` may merge before any pre-pass exists. **Done** (`skin`): `device::skin::a_skinned_vertex_s_motion_is_its_instance_s`, the walker skinned with one key and then another, its vertices moved by more than a centimetre, its instance and the camera still: every motion texel it covers is zero, of either sign; and the control, a skinned four-vertex quad moved in the image plane, whose texels are within one ordered half unit of the host's `GBufferTexel::pack` of its motion, so the target is live under a `SKINNED` pipeline. A vertex stage that reads the earlier position from another vertex than the one it draws fails it on native Metal, "a still instance's motion is zero: [1a6a, 9309]" | A previous pose read from the output; the earlier position read from another vertex than the one drawn |
| Lights: the record, the unlit, the dropped, the order, a failed call, the pool | `lighting`, host: `LightRecord::of` for each kind and each refusal, a range or a colour that rounds to zero as `f32` refused after the casts, and a range past the largest `f32` as that; null: the light buffer read back after `lights` in two orders, after a set past the capacity, after a refused set, and with no call, and after each `Pool::Lights`' four counts and `SceneStats::lights_dropped`, which is asserted equal to the pool's `refused` at every step; then a set handed over with no region open, whose `LightStats::dropped` is every light and which moves neither count; a frame in the second region lit from that region's buffer, and a lit frame on memory that is not coherent flushing its lights. **Done**: `lit_values::a_record_is_its_light_by_hand`, `lit_values::a_light_that_rounds_to_nothing_has_no_record`, `lit_values::a_range_past_f32_is_the_largest`, `lit_values::the_bins_and_the_model_at_the_largest_range`, `scene_frames::geometry::lighting::the_light_buffer_holds_the_frame_s_last_set_and_the_pool_counts_it`, `scene_frames::geometry::lighting::lights_refuses_each_row`, `scene_frames::geometry::lighting::a_frame_in_the_second_region_is_lit_from_its_own_buffer` and `scene_frames::geometry::lighting::a_lit_frame_flushes_its_lights_on_memory_that_is_not_coherent`; a record for a light of no range, the first of a full set dropped, `used` counting the lights given, and a set with no region open counted as refused each fail the fifth of these; the test after the casts left out fails the second, the range's clamp left out the third and fourth, the first region's buffer declared, or written, for every region the seventh, and the light buffer not flushed the eighth | A record for a light of no range; the first of a full set dropped; a set kept after a later one; a refused set's lights counted; `used` that counts the lights given; a `lights_dropped` that is not the pool's `refused`; a set handed over with no region open counted as refused; the test after the casts left out; the range's clamp left out; the first region's buffer declared, or written, for every region; the light buffer not flushed |
| A light's position is its cell and offset | `lighting`, device: one light and one surface `2^25` cells from the origin against the same pair at it, the lit bytes equal. **Done**: `device::lighting::a_light_far_from_the_origin_lights_as_at_it`; a record's cell ignored in the stages fails the lit image's bins | A light placed in absolute floats |
| The binning: the rule, ascending indices, the count, one writer a word | `lighting`, device: the table read back by a copy pass and each bin compared with `LightRecord::bins` over the frame's records, masked at the count; host: `bins` against a 64-bit sphere test, never false where that is true by more than the rounding. **Done**: `lit_values::the_binning_s_rule_is_the_sphere_s` and the table of each lit device test; a bin that tests the centre alone fails the host's, and the binning leaving out the first light the device's | A bin that tests a light's centre alone; indices in another order; a count clipped at 31 |
| The pixel's bin | This branch: `LightBin::slice` at 0.1 m, just below 0.125 m and each slice's two ends (`tests/lit_values.rs`, and `src/lib.rs` at compile time). `lighting`, host: `LightBin::of` and `depths` at each slice's ends and at each column's and row's; device, by the lit image at pixels beside a bin's edge, and by a lit surface between the near plane and 0.125 m. **Done**: `lit_values::a_pixel_s_bin_holds_its_centre` and `device::lighting::a_surface_nearer_than_the_first_slice_s_end_is_lit`; rows from the bottom fail the host's | A slice from a logarithm; rows from the bottom; a stage that subtracts 248 first in unsigned arithmetic, which leaves the nearest surface unlit |
| The bins that overflowed, reported | `bin-report`, device: ten frames of one renderer in turn, each bin table read back against the rule and the report of the same frame against the table: forty lights in one bin are one, 31 none, 32 one, 64 one, no light none, and forty that reach many bins each of them; two frames in flight, in the two regions in turn: two that overflowed read by one `open`, then each let go and read alone with its own count; after each read, `SceneStats::bin_overflow_frames`. **Done** (`bin-report`): `device::lighting::each_frame_reports_its_own_bins_past_31_lights` and `device::lighting::frames_in_flight_report_each_its_own_bins`, on native Metal, MoltenVK and KosmicKrisp; `lactose-app-client`'s `scene-500k` holds the report to the table at each station, checked and at the end of each timed loop; null: `scene_frames::geometry::lighting::the_binning_adds_to_the_counters_between_the_compaction_and_the_report`, the counters' transitions in order, with and without the lighting, and the zero null reads back | No add; an add at 31 lights; an add for each light past 31; a reset that leaves the word; the report copied before the binning; the first region's report read for every region; no count of the frames; a count of the last frame an `open` read alone; a frame with no bin past 31 counted |
| Overflow lights by the first 31 and counts the rest | `lighting`, device: 40 lights over one bin, the count 40, the image the reference's over the first 31 records. **Done**: `device::lighting::a_bin_of_40_lights_lights_by_the_first_31`, which a binning that keeps the last 31 fails | A bin that keeps the last 31 |
| The standard model | `lighting`, host: `SurfaceSample::lit` against the terms in 64-bit floats for a dielectric, a metal, a grazing view, a light at its range and a spot at each cone angle, and each of its three floors reached: a roughness of zero, a normal facing away from the eye and a light half a centimetre from the surface; device, by the lit image. **Done**: `lit_values::the_standard_model_against_64_bit_floats`, which each of the first three mutations fails, and `lit_values::the_model_s_three_floors_against_64_bit_floats`, which each of the other three fails | A window without the square; a cone term without the clamp; an ambient scaled by the normal; `n·v`, the roughness or the distance's square left unclamped |
| The lit image of 16 lights | `lighting`, device: "The lit image's reference", every compared pixel within `LIT_TOLERANCE`, with the reference's own assertions (each base-colour factor a texel's centre, a light outside the camera's cell, a compared pixel more than `2 * LIT_TOLERANCE + 1` from its neighbour along each axis); the five mutations beside. **Done**: `device::lighting::the_lit_image_of_16_lights_is_the_reference_s`. On native Metal the roughness read from the motion target's channel and the position a pixel off fail its image, and a light left out of a bin and a record's cell ignored its table Under MoltenVK 1.4.2 the local read dropped from the Vulkan encoder (`tools/xtask/barrier-mutations.py`, `--run lighting-local-read`) fails it at its first compared pixel, read black, as it fails six other tests of `device::lighting` and three of the suite's cases of the local read; under KosmicKrisp it passes, as "A local read left out" says | A light left out of a bin it reaches; a record's cell ignored; the roughness read from another channel; the position rebuilt a pixel off; the local read left out, under MoltenVK |
| The frame with no light | `lighting`, device: the reference scene with `LightSet::NONE`, the lit image the emissive and ambient terms; `measure-m3` times it. **Done**: `device::lighting::the_frame_with_no_light_is_the_emissive_term` | A lighting stage that reads a record at a count of zero |
| Criterion 1(c) stays exact | `lighting`, device: the reduced scene of 64 instances, its materials emissive alone, against the host's reference with no tolerance, with the reference's own assertions (every wanted channel 0 or 255; each of the 64 changes a compared pixel when it is left out; one instance partly hidden by a nearer one). **Done**: `device::lighting::the_emissive_scene_is_exact`, exact at 5,047 compared pixels on native Metal, MoltenVK 1.4.2 and KosmicKrisp. `client-stream`: the client's fixed-frame mode over `tools/scene-gen`'s `reduced`, 64 such instances streamed from a cooked pack, against a reference of its own rasterised from the lines the device holds, run by `cargo xtask gpu --client`. **Done** on the M1 on 22 December 2026, on native Metal and under MoltenVK, and under KosmicKrisp as a record: 12,803 pixels surely drawn, 181,215 surely clear and 2,590 within the margin, the same on each, and each instance surely drawn (`crates/app-client/README.md`, "What proves it"). `measure-m3` records it as `scene-frame` | A lit reduced scene compared exactly; an instance left out of its draw; two neighbours' places exchanged |
| The 48 pipelines, made at load and none after | This branch: a forward pipeline's targets are the lighting's six (`tests/lit_values.rs`). `cull`, null: the sixteen, without the lighting. `lighting`, null and device: `Device::pipeline_stats` before and after `with_g_buffer`, with and without the lighting, and after 100 frames. **Done**: `scene_frames::geometry::lighting::the_fifty_pipelines_are_made_at_load_and_none_after` and `device::lighting::the_pipelines_are_made_at_load_cold_and_warm`; a fragment stage for each depth-only pipeline fails the first | A pipeline made at a first draw; a depth-only pipeline without `ALPHA_TESTED` given a fragment stage; a forward pipeline of one colour target |
| A stage is held to its row | `cull`, null, for the G-buffer's two stages, and `lighting`, null, for the rest: a cooked stage mutated once for each column of "The G-buffer's shader interface" (kind, push bytes, a constant, `inputs`, `outputs`, the workgroup), each refused with `InvalidData` and nothing left made. **Done** for `lighting`'s: `scene_frames::geometry::lighting::a_lighting_stage_that_misses_its_row_is_refused_and_nothing_is_made`, forty mutations | A check left out |
| `with_g_buffer`'s and `lights`' refusals | `cull` and `lighting`, null: one description for each row of "The G-buffer's errors", null's leak check after. **Done** for `lighting`'s: `scene_frames::geometry::lighting::with_g_buffer_refuses_the_lighting_s_rows_and_leaves_nothing_made` and `scene_frames::geometry::lighting::lights_refuses_each_row` | A buffer made before a later check fails |
| A provider's draws: collected before the pass, recorded once, in order, before the local read; its buffers and slots in the declaration, and the camera the pass's | `cull`, null: a provider that pushes the camera's address and names no camera, recorded alone through `GeometryDraws::declare` and in a renderer's frame with no resident mesh; one that names the camera, refused in both as a buffer named twice; two providers in a renderer's frame, the encoder wrapper's order. `lighting`, null: the two before the local read. `terrain-impl`, null: its own draws through `GeometryDraws::declare` **Done** for `lighting`'s part: `scene_frames::geometry::lighting::a_lit_frame_records_the_providers_before_the_local_read`, which a recorder run after the local read fails. **Done** for `terrain-impl`'s part: `lactose-terrain`'s `provider::geometry_declares_one_of_four_shapes`, each of the provider's four shapes through `GeometryDraws::declare` alone and in a renderer's frame, recorded through the graph's `record` and submitted on null under each `QueueLayout`, which two `copy_buffer` calls in one frame fail | A recorder run after the local read; a provider's slot not listed (`heap-layout`); a `declare` that does not name the camera, under which a provider that pushes the camera, alone and in a renderer's frame, is refused in one of the two |
| A registered provider is reached again by its type: the first of two of one type, whatever was registered before it, and `None` for a type no provider is of | `terrain-design`, null. **Done**: `features::a_registered_provider_is_reached_by_its_type_the_first_of_two` | A lookup that answers the last registered of a type, or a provider of another type |
| A provider's surface is lit as the scene's | `terrain-impl`, device: its surface in a lit frame against the reference of `crates/terrain/README.md`, "The reference": `lactose-terrain`'s `device::the_terrain_drawn_is_the_reference`. **Done** (lane `terrain-impl`): passed on the M1 on native Metal under API and shader validation, and under MoltenVK 1.4.2 and KosmicKrisp under the Khronos layer, within 1 in any channel of the reference at 4,700 to 4,761 compared pixels a view; a fragment stage that writes the normal by its own rule fails it on all three | A provider's stage that packs by its own rule |
| Six attachments and five inputs of these formats, on each backend | `cull`, its first commit: the suite's case "The G-buffer's calls" names, on null, on native Metal and under both Vulkan drivers on the M1, each input compared exactly; `colour_attachments` as the least of the four limits, by a test of the function that reads them, over limits that differ | A backend that reads an sRGB input or a byte of the normal as another value; an input declared with one channel; `colour_attachments` from `maxColorAttachments` alone |
| The frame's bytes and formats are recorded | `measure-m3`: `Target::format`, `G_BUFFER_BYTES` and `DEPTH_BYTES` in the record, with the frame's time lit by none and by 256 lights. **Done**: `scene-500k`, whose file also has each transient's memory from the frame's plan | A record that names the sketch's bytes |
| Recovery | `recovery`: `with_g_buffer` on a new device after `with_scene`'s entries, a frame's lights given again, the first frame's motion zero. On null, `scene_frames::recovery::a_lit_renderer_made_again_gives_its_lights_again_and_starts_with_no_motion`: the first frame lit by no light and its motion record its own camera's with a step of zero, the next given the same set holding the same records in the new device's light buffer. On native Metal, `device::recovery::a_renderer_made_again_after_the_watchdog_s_loss_draws_what_it_drew`: the bin table read back after the rebuild, the new device's, holds the light given again | A light buffer kept from the lost device; a first frame's motion from the lost renderer's camera |
| What is `Send` and `Sync` | This branch: the assertions of `src/lib.rs` | A recorder that is not `Send` |
| `SurfaceSample` is frozen | This branch: `tests/lit_consumers.rs` destructures all eight fields with each one's type and holds the 56 bytes and, the type being `repr(C)`, each field's offset | A field added, removed, renamed, retyped or moved, which fails that file's build |
| The pass's colour is 32 bytes | This branch: the static assertions of `src/lib.rs`, that the five formats with each format `Target::lit_format` takes are 32 bytes and that it refuses `Rgba16Float` | A `Target::format` that takes the six past 32 bytes, or a `Target::lit_format` that takes a 16-bit float target, each of which is the planner's to rule on ("The G-buffer") |

**`cull`'s device rows need no rasteriser.** Each is a readback over a surface whose
sample is one value, which the host states without finding a triangle at a pixel:

- **The surface** is a quad square to the view axis, whose material has no texture but
  the defaults or a texture of one texel: it has one clip `w`, one interpolated normal,
  one base colour, one alpha and, moved in the image plane, one motion. It covers the
  target, or a rectangle of it whose edges the test puts between pixel centres, and a
  pixel within one of an edge is not compared. The camera and the quad are within a few
  metres of the cell's origin, and the target is the test's small one: the bounds below
  are for that geometry and for no other.
- **The bounds.** `Distance` is the quad's `w` within the rounding of a 32-bit
  interpolation, four units in the last place. `Base` is within one unit of each channel,
  and exact where the factors are texel centres. `Emissive`, the roughness, the metallic
  factor and the motion are within one unit of a half float, and the model is exact. The
  normal's word is whatever the stage computed, by the write rule, and the stage's
  normal is not the host's to the bit: over a quad whose texel is flat each coordinate
  is within one unit of its sixteen bits, and over a leaning quad, where the frame comes
  from the device's derivatives, the decoded normal is within 1/256 of the hand-worked
  one in each component. That bound is the geometry's: the frame's error in 32-bit
  floats is about the lean times a position's unit in the last place, over a pixel's
  footprint, which `reviewer-gpu` puts at about 1e-5 for a target of 64 pixels and a
  quad about 2 m away, and at about 1/256 at 2560 by 1440 with a position about 64 m
  from the cell's origin and a lean of 0.8. Each mutation of those rows moves a
  component by the lean, which the test's texel makes a quarter or more.
- **What one value cannot show** is how a value changes across a triangle: the
  interpolation of the normal, of the texture coordinate and of `w` over a surface at a
  slant to the view axis. Those stay `lighting`'s, by the lit image against the
  reference, whose rasteriser interpolates them and whose scene has such surfaces ("The
  position from the distance").

It also owes, as steering and not as bounds: `cull`, the largest difference each of its
readbacks finds on each device; `lighting`, the binning's time at 16, 256 and 1024 lights
and the time `with_g_buffer` takes with and without the pipeline cache; `measure-m3`, the
largest count a bin of the proof scene holds under 256 lights and how many hold more than
31.

**`lighting`'s steering figures**, read on the M1 on 13 December 2026. The binning's time
(`device::lighting::the_binning_s_time_at_16_256_and_1024_lights`, native Metal without a
validator, the release build, load average 2.19): the empty scene's lit frame at 2560 by
1440, each frame waited for, read a median of 0.645 ms with no light, 0.948 ms with 16,
1.046 ms with 256 and 1.597 ms with 1024, so the binning, with the lighting at a cleared
pixel, about 0.30, 0.40 and 0.95 ms. Each frame waits on the host, and the M1's GPU lowers
its clocks while it idles, so these are upper figures. The time `with_g_buffer` takes
(`device::lighting::the_pipelines_are_made_at_load_cold_and_warm`), unlit with its 24
pipelines and lit with 58, from an empty cache, and lit again from the cache that load
saved, with the cache's stage hits and misses where the device counts them, in ms:

| Driver | Load average | Unlit, empty | Lit, empty | Lit, from the cache |
|---|---|---|---|---|
| Native Metal, no validator | 3.5 | 25.0 | 17.6 | 16.3 |
| MoltenVK 1.4.2, no layer | 32.5 | 28.8, 30 hits and 11 misses | 65.6, 83 and 17 | 37.4, 100 and 0 |
| KosmicKrisp, no layer | 28 | 286.3, 0 and 41 | 851.4, 0 and 100 | 26.5, 100 and 0 |

Native Metal kept no pipeline cache before `metal-archive`: in the table's run the cache
was its 54-byte header and it counted no hits, so its "empty" was the process's alone,
with the system's shader cache warm from earlier runs. With the cache a binary archive
(lane `metal-archive`, 22 December 2026, native Metal with no validator, the release
build, load average 7.5 to 8.0), three runs one after another read 36.8 to 44.6 ms unlit
and empty, 21.6 to 26.4 ms lit and empty, and 13.4 to 13.6 ms lit from the cache, 100
stage hits and no miss. The cache's bytes after the empty lit load were 3,815,748, and
writing them, which makes a new archive of the 58, took 0.29 to 0.31 s. Each empty load
adds its pipelines to the archive as well, so none is to be read against the table's.
MoltenVK reports hits from an empty cache, which this test does not explain; its first
process of the day read 488.4 ms for the unlit 24, with the same counts.
