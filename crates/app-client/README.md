# lactose-app-client

The client binary (architecture section 2): a local world shown through the render graph, the
renderer and the presentation schedule on a device made from a window, Metal's by default on macOS
and Vulkan's elsewhere, presented by the platform's present thread; and decision 5.1's fixed-frame
mode, whose last frame is read back, dumped and held to a CPU reference. Given cooked packs, the
world streams from them, and the frame draws their regions' meshes and height tiles into the
G-buffer and lights them. A library holds the two objects `lactose-app`'s shown frame is handed
and the wiring, and `main` calls it, so that criterion 3(c)'s recorded test links what ships
(`crates/app/README.md`, "What `lactose-app-client` wires").

| | |
|---|---|
| Tier | leaf |
| Determinism boundary | outside; declares nothing a world registers, so it carries no lint file (decision 5.18, D152). A feature root and a harness package (`tools/xtask/ci-policy.toml`) |
| Unsafe | none, `#![forbid(unsafe_code)]` |

## What it holds

| Item | Contents |
|---|---|
| `ClientRender` | The `RenderSide`: the graph, the renderer and the presentation schedule over two offscreen targets of `TARGET_FORMAT`, each made at the frame's extent and replaced when it changes, the old image destroyed once its last draw and the present thread's last read of it are reached. `draw` uploads the remote batch, prepares, imports the target from `Undefined` behind `Draw::ready` with its hand-off to the present role, declares the renderer's passes, compiles and records; `submit` reads the `LatestSample` once, finds the camera's boom for that sample, latches the camera with both and submits ("The boom"). With a readback extent, a frame at that extent also copies its target and the renderer's instance records into buffers of its own, in a copy pass of its own declaration after the triangles and before the hand-off. `last_frame` reads the last submitted frame's pixels and records, its latched camera and fraction, and the placements extract handed the renderer for it (what the client's recording sink mirrors of the sink's contract, `crates/present-api/README.md`, "What the sink keeps"), where that frame was at the readback's extent; `None` where it was not, or no frame was submitted. `ClientRender::new` makes its renderer with `Renderer::new`, which has no scene. `ClientRender::with_scene` makes it from a `ClientScene` with `Renderer::with_g_buffer`, and registers `lactose-terrain`'s `Terrain` on it; it refuses with `InvalidData`, before anything is made, a `heap.caller` that does not leave the present side its two slots (`HEAP`) and shaders read without a scene's stages. It is the frame's `RegionScene` (`crates/app/README.md`, "Streaming", *The scene*): `admit` goes to the terrain and then to `Renderer::admit`, answers the bytes of both, and where the renderer refuses gives the terrain's back; `release` goes to both; a region the renderer took also leaves its collision mesh in the table the boom is held to, until it is let go; `epoch` never moves, since a render side makes one renderer and a recovery makes another render side. Each frame's end, its point or its tear, goes to both too. `renderer` lends the renderer, and `light_stats` says what it did with the last frame's lights ("The scene of a run over packs"). With `ClientScene::rigs` it poses each frame's characters in `present` and hands their palettes over in `draw`, `character_stats` saying what was done with them, and a readback also copies the skinning pre-pass's output ("The characters"). The camera turns about the first `CameraRig` row of the frame's newer snapshot, in key order, and about the origin in a world with none |
| `ClientPresent` | The `PresentSide`, the state of the present thread's lane: the swapchain, made beside the device; the present pass of `shaders/client/present.slang`, which samples the target through a heap slot (`HEAP`, slots 0 and 1) over the whole acquired image; a timeline of its own whose next value each present signals as its `read`. A resize behind the last read, a slot written, when the image is new, behind the read of the last present that declared that slot (not the last read, which the other target's present renews each call, so that with the GPU behind by more than the bound a slot that waited for it would never be written), the acquire, the acquired image kept for the next call wherever a call fails after its acquire with the device not lost, at its encoder or at a present refused by any rule (a refusal as pending is that call's to retry, any other fails the frame), a resize that fails with a driver's error forgetting the acquired image, which the driver gave up (`lactose-rhi-api`, `Swapchain::resize`), `Stale` taken as a submit. Its encoders, each its own pool, are kept with the read each one's submit signals; as a call begins every one whose read is reached is reset and kept free, and the call records into a free one, or one reset behind one of its waits; one is made only where none is free, four at most in all (`ENCODERS`). A kept encoder holds what it recorded until it is reset: the target and the swapchain image it drew, and through that image its swapchain, a retired one after a resize among them; one whose read is reached is reset at the next call's head. A call that holds four, none reached, waits within its bound for the oldest one's read before its acquire, and reports no read past it: a present waits on the device for its frame's point, that frame for the read of the call before last, or, for a new image, which waits for no read, the side for that read itself before the slot's write, and the renderer's two regions open a frame only once the point of the frame two submits before it is reached, so where every call presents three reads at most are pending as a call begins. A present refused, which submitted nothing, gives its encoder back reset; on a lost device every encoder is reset and dropped. So no call drops a pending encoder, whose drop waits for its submit and so for the frame's GPU work and the blit (`lactose-rhi-api`, "Handles and lifetimes"). Its count, `PresentReport::waiting`, the count the frame sheds by, is taken as a call begins: of the newest 64 presents made before it (`KEPT`), those whose read is reached and that no display-time report has named, neither they nor a later one; `None` where the swapchain has no source of display times. An older present is let go uncounted, since a source may report nothing for as long as the display takes nothing, as native Metal's does while other windows cover the client's; the frame reads the count against `SHED_DEPTH` alone, and 64 is over that with every encoder's read unfinished, so the bound changes no shed. `close` waits, within a bound, for its last read, drops its encoders, empties its slots, drops the swapchain and destroys its pipeline, sampler and timeline, logging each refusal at `warn`, and logs at `info` how many calls the side took, how many of them began with their oldest encoder's read pending, and how many resets of an encoder whose read it had read as reached the device refused: none, since the side learns each reach from the device's own reads and waits, which have seen the submit complete. Past the bound an encoder still pending waits in its drop for its submit, with no bound in `lactose-rhi-vulkan` (only a drop while the thread unwinds leaves one pending), as every call's own drop did before the side kept them, and the slots are then emptied behind every submit; the swapchain's drop is bounded (`lactose-rhi-vulkan`, "The swapchain"). That is accepted on the close path: it runs on the present thread, which no frame waits on, after the host has signalled every point it owes (`crates/platform/README.md`, "Shutdown", step 2), so the wait ends with the frame's work and the blit or with a lost device, under the pump's warning; on null it waits for nothing. With `Options::extra_present_passes` set (`--extra-present-passes`, "Usage"), each present draws its image that many times more, each pass behind a barrier; the side reads it once, as it is made, and unset it costs the loop's read of a field |
| `Play`, `Frames` | What a run shows and what feeds it: the game, the `WorldConfig`, the `CookedWorld` and the input of each tick. `Play::sketch` is the run without packs, and `Play::over_packs` the run over them, player 1 joining in the region it is given, which it refuses `NotFound` where the layout does not name it. One value a run is made from, each constructor giving the four that belong together. Nothing holds them to it: the fields are public, for a test's own game or world, and `wire` takes the scene apart from it |
| `GAME`, `InMemory`, `REGION` | The run without packs: `game-sim`'s registration with `game_sim::scene` as its sessions, so a join spawns the scene's seven orbiting rows. The bundle of one region, an empty baseline and one asset, built in memory with its table pinned against a published set of the binary's own, which the first tick's input carries with player 1's join. The world is `Directed` over `CookedWorld::empty()` and streams nothing |
| `PACKS_GAME` | The run over packs: the same registration with `game_sim::sessions`, whose join spawns the player's claimed and anchored row, so that the regions about the player load. The world is `Anchored` over the atlas of the packs' layout, with nothing pinned |
| `WALK_GAME` | The run over packs with `--walk`: `game-sim`'s registration and its walk's, with `game_sim::walk::sessions`, whose first join in a region spawns the crowd, its lights and the camera's target there. It is the game criterion 5(a)'s test records, and `Play::walk` is `Play::over_packs` with it ("The walk"). `Play::walk_fixed` is the same for the fixed-frame mode, its regions pinned and its join held for them until a tick `WALK_JOIN` divides (`Frames::held`, `Frames::settled`; "The walk's picture") |
| `rigs` | `CharacterRig`, a character's machine, mesh, render skeleton and render clips by their assets' names; `WALKER`, the walker's; and `load`, which reads the assets from a store into the `RenderRigs` a `ClientScene` lends ("The rigs") |
| `CharacterStats` | What a render side with rigs did with its characters: the last frame's `PoseCounts` and `HandOver`, and the palettes there was no room for over every frame |
| `ClientScene`, `SceneTerrain`, `scene` | What the scene of a run over packs is made with: the instances, the `SceneDesc`, the lights, and the terrain's side, pools and one surface. `ClientScene::PACKS` is the binary's, and `scene` names each number of it ("The scene of a run over packs"). Its `rigs` are `None` there, and `run` gives the walk's |
| `CookedShaders`, `SceneStages`, `CookedPair`, `PipelineCache` | The stages read from the cooked shaders' directory, each of the backend's extension (`<source>.<entry>.msl` or `<source>.<entry>.spirv`, `Backend::shader_extension`): the five the run without packs draws and presents with, and with `scene` the scene's eighteen beside them ("The shaders a run reads"); the pipeline cache file, read into the device's request where it is a regular file of at most 64 MiB, and written back through a file created new beside it, by a rename over the old file, once the renderer's pipelines are made and where the file does not hold the bytes already ("Usage") |
| `wire`, `Wired`, `PresentBarrier` | Steps 4 to 6 of "What `lactose-app-client` wires" on any device and swapchain: what the binary and the null tests both run. Its caller gives a `Play` and a `ClientScene` or none: the binary gives `Play::over_packs` with `ClientScene::PACKS`, or `Play::sketch` with none. `Wired::barrier`, which the shutdown does not need, holds the present lane to one use: `PresentBarrier::passed` queues a no-op there, which runs once every earlier call has been replied to and which the null tests await before they name a step |
| `DeviceMaker`, `recover`, `Lost`, `Unrecovered`, `RECOVERIES` | The run's device maker: one closure, called for the first device and at each recovery, with the count of recoveries. The recovery of a run after a lost device, on any device the maker makes: what the binary and the tests both run. What the lost frame left; what a recovery that did not happen leaves the shutdown; the most recoveries a run makes ("Recovery") |
| `install_log` | The binary's log as the process's `tracing` subscriber, every event at `INFO` or above to stderr, with the recorders' layer of "Stamps" where the run takes them; whether it installed it, which it does only as the process's first subscriber |
| `run`, `Options`, `Backend`, `Mode`, `Outcome` | `main`'s run: the window and its pump on the main thread; on a driver thread of its own the executor, the pack set mounted (D136), the device and the swapchain in a main-lane call, `wire`, the frames, and the shutdown in the order of `crates/platform/README.md`, "Shutdown", on every path that made a device; a paced run recovers after a lost device ("Recovery"); `Outcome` holds what the run counted, `recoveries` among it |
| `client_loaders` | The loaders of a client's store: `lactose-app`'s, the renderer's four, the terrain's, and presentation's two, of a render skeleton and a render clip |
| `LastFrame`, `StreamedFrame`, `RegionLines`, `CrowdFrame`, `CharacterPose`, `SkinCounts` | What the fixed-frame mode reads back of its last frame, and of a scene's: the view, what the cull counted and the run's frames it had no room in, the lights and their counts, for each region its assets and the line the device holds of each instance of its block, and on a render side with rigs each palette handed over, the pre-pass's output and what the renderer did with the palettes |
| `reference` | Decision 5.1's CPU reference (`MARGIN`, `reference`, `compare`, `Counts`, `surely_drawn`, `dump`), and in `reference::scene` that of a frame over a scene (`rasterise`, `held_to_blocks`, `held_to_cull`, `reference`); in `reference::cull` the hold of what the cull drew: its instances, their clusters and triangles, and its room (`held`, `Culled`); in `reference::skin` criterion 5(b)'s hold of the pre-pass's output (`held`), and in `reference::walk` that of the walk's image (`Picture`, `picture`, `snapped`, `compare`, `held`, `Walk`, `SEEN`) |

## Usage

```text
lactose-app-client --shaders DIR [--packs DIR --region ID [--walk]]
                   [--cache FILE] [--backend metal|vulkan] [--adapter NAME]
                   [--extra-present-passes N]
                   [--seconds N] [--time-scale THOUSANDTHS] [--minimised] [--stamps FILE]
lactose-app-client --shaders DIR [--packs DIR --region ID [--walk]]
                   [--cache FILE] [--backend metal|vulkan] [--adapter NAME]
                   [--extra-present-passes N]
                   --fixed FRAMES DUMP
```

`DIR` for `--shaders` is the cooked shaders' directory, which `cargo xtask gpu` writes under
`target/gpu/shaders`. `--packs` names a directory of cooked packs, each mounted before the
store is asked for anything (D136), and `--region` the region player 1 joins in, a decimal
`RegionId`: the world then streams the regions about the player from the packs, and the run
draws them ("The scene of a run over packs"). One is given with the other or neither is,
since a layout has no first region to fall back on. Packs that publish no layout, or whose
layout does not name the region, fail the run `NotFound` before the device is made and the
first frame. Without them the run is the sketch: seven rows in a world that is `Directed`
over `CookedWorld::empty()`, on a renderer with no scene. `--walk`, over packs in either mode,
runs the walk's game in place of the one `--packs` alone runs ("The walk"). A flag given twice, a
paced mode's flag with `--fixed`, `--packs` or `--region` alone, `--walk` without them, a region
that is not an ID, or a time scale of zero is refused as malformed.
`--backend` names the backend the device is made on, in either mode: `metal`,
`lactose-rhi-metal`, the default on macOS, or `vulkan`, `lactose-rhi-vulkan`, the default
elsewhere (`Backend::DEFAULT`). Given twice, empty or naming neither, it is malformed;
`metal` off macOS fails the run with `Unsupported` before the window is made. The backend
reads its own cooked shaders, the `.msl` files that Metal compiles as the pipelines are made
or the `.spirv` files. The cache file is the backend's, `pipeline-cache-metal.bin` or
`pipeline-cache-vulkan.bin`, in the working directory unless named; a cache the other backend
sealed, named by `--cache`, starts the device's cache empty with no error, as any bytes of
another device's seal do (`CacheStart::Rejected`, which the client does not read). Its
bytes reach the driver as the driver's own once the seal passes, so the file is to rest
where only the user can write. This crate does not yet see to that: the file rests in the
working directory or where `--cache` puts it, and the crate checks neither the directory's
owner nor who else can write it (D167; verification row 256). A writer of that directory
still chooses the bytes the driver is handed. The crate reads a regular file alone, of at
most 64 MiB, opened without following a link at the path or waiting on a FIFO, and checked as
opened; and it writes through a file it creates new beside the cache, under a name drawn for
each store, and renames that over the cache (the row on `PipelineCache`). A store reads the
file first and leaves it as it is where it holds the device's bytes already. On
`lactose-rhi-null` and native Metal a start that finds every pipeline in the file gets those
bytes back and writes nothing. A Vulkan driver need not give them back: under MoltenVK, and
under KosmicKrisp with the scene's stages, a start that hit every stage got other bytes, so
there each start writes the file. A file that is missing, cannot be read, was rejected or
lacks a pipeline is written. On Windows that writer can still stall either read's open, and
perhaps the rename, without bound, by an oplock it holds on the file it planted; std offers
no flag against it, and row 256 owns it.
Paced, the run ends when the window is closed or after `N` seconds. `--time-scale` sets the
world's time scale in thousandths before the first frame (`Server::set_time_scale`): each
frame starts at a tick's deadline, so it sets the frames' rate too. `--minimised` asks the
window to minimise before the first frame (`MainThread::set_minimised`). `--stamps` takes
`frame-pace`'s stamps and writes them to `FILE` once the frames end ("Stamps"); where a
subscriber was set before `install_log`, the binary exits 1. `--fixed` runs `FRAMES` steps
at 512 by 384, or with `--walk` at 2048 by 1536, and writes the dump into the directory
`DUMP`. `--extra-present-passes`, in either mode, is a test and measurement knob: each
present draws its image `N` times more after its own pass, each pass loading what the last
stored, behind a barrier, so the image is as it was and each present's read is later, by as
much GPU time as `N` passes take. `cargo xtask gpu --client` runs with it, so that reads are
pending as later calls begin; it is zero unless given. The run prints its `Outcome` and
exits 0; it exits 1 with the error, or where a validator sent any message, and 2 on a
malformed command line. The device is made on the adapter whose name contains `--adapter`'s
`NAME`, as `DeviceRequest::adapter` chooses one, in either mode, and on the loader's first
where it is not given; an empty `NAME` is malformed, and the library's `run` refuses an
empty `Options::adapter` with `InvalidData`. A `NAME` no adapter's name contains fails the
run with the backend's `NotFound`, which names the adapters it offers, and the binary prints
it and exits 1. The binary logs the device it made as `DeviceInfo` at `info`, which
`cargo xtask` holds to the adapter it named. The adapter is a flag, as the shaders' directory
is: the tests' variables (`LACTOSE_GPU_ADAPTER`, `LACTOSE_GPU_SHADERS`) are not read here. The
Vulkan loader's variables (`VK_DRIVER_FILES`, `VK_LAYER_PATH`, `VK_INSTANCE_LAYERS`) choose
the driver and the layers.

| Variable | Effect |
|---|---|
| `LACTOSE_CRASH_DIR` | The crash directory, as `lactose-app-headless`'s |

### The shaders a run reads

Without `--packs` the run reads the five stages it had before there was a scene, the scatter,
the triangle's pair and the present pass's pair, and opens no other file: criterion 1's run and
`frame-pace`'s need no stage they do not draw with, and a directory cooked before a scene's
stage was added still serves them. With `--packs` it reads the eighteen of `SceneStages` too:
the tag, the vacate, the skinning pre-pass, the cull's four, the G-buffer's, the depth-only's
and the forward's pairs, the lights' binning, the lighting's pair and the terrain's pair. The
skinning's is read over a scene without bones too, since the renderer's pools are made for the
walkers. A file that is missing or does not decode fails the run by its name,
before the window is made, and nothing is drawn with fewer.

## The scene of a run over packs

`ClientRender::with_scene` over `ClientScene::PACKS`: the G-buffer, the lighting and the terrain
over one GPU scene, which the streaming driver fills and empties by region. Nothing of the packs
is read here but through the store: the client names no asset but its characters' rigs ("The
rigs"), and its loaders (`client_loaders`) are the renderer's, the terrain's and presentation's
own.

**The lights.** Each frame's are the rows of the frame's newer snapshot that hold a `Light`, each
at its `Transform` interpolated at the frame's fraction; a row with no transform has no place and
is not given. They are gathered in `ClientRender::present`, after the presentation schedule's
frame (`src/render.rs`, `self.lights`), in the order the snapshot gives its rows, ascending
`StableKey`, which is the order the renderer asks for and keeps: with more than `LIGHTS`, the
highest keys are the ones dropped. They are handed over in `ClientRender::drawn`, after the
remote batch's write and before `Renderer::prepare`, the one stretch of a frame in which
`Renderer::lights` may be called; the frame that gathered them is the frame that is lit by them.
The set is `LightSet { lights, ..LightSet::NONE }`: no ambient radiance and an exposure of one,
until a scene source states either. So a scene with no light shows its emissive surfaces on
black, as criterion 1(c)'s does.

**The scene's capacities.** The renderer and the terrain allocate every pool once, so each is a
constant of `scene`, sized to the scenes of `tools/scene-gen` milestone 3 draws: `reduced`,
`terrain` and the walkers of `characters`. `tests/capacities.rs` cooks each scene and holds
every number to it. The content pools are sized to those scenes twice over, which is slack:
nothing measured asks for the second, since a region let go gives its ranges of them back at
once and the driver releases before it admits (`crates/renderer/README.md`, "Arrival and
departure").

| Constant | Value | What it holds |
|---|---|---|
| `WALKERS` | 256 | the walkers drawn at once, each with a palette |
| `DYNAMIC_INSTANCES` | 320 | the walkers, and the 64 of a render side with no scene |
| `STATIC_INSTANCES` | 128 | `reduced`'s 64, twice |
| `MESH_RECORDS` | 30 | one a mesh, one a level and one a part, of the walker's mesh and four quads, twice |
| `CLUSTERS` | 232 | the walker's 112 and four, twice |
| `VERTICES` | 9,760 | the walker's 4,864 and sixteen, twice |
| `INDEX_BYTES` | 43,072 | three a triangle of the walker's 7,168, and eight a quad, twice |
| `SKIN_VERTICES` | 9,728 | the walker's vertices, twice |
| `MATERIALS` | 10 | five, twice |
| `ENTRIES` | 28,736 | the clusters a frame draws: 256 walkers' and 64 quads' |
| `TRIANGLES`, `SKINNED_TRIANGLES` | 128 and 1,835,008 | the triangles a frame draws with the opaque one-sided pipeline, the quads', and with its skinned form, the walkers' |
| `SKINNED_VERTICES`, `PALETTE_BONES` | 1,245,184 and 16,384 | 256 walkers' vertices, and their 64 bones each |
| `ARRIVAL_BYTES` | 1,048,576 | the bytes of arrivals a frame carries: the walker's mesh is under half of it |
| `LIGHTS` | `CEILING`'s | the lights a frame holds: the ceiling's, over the sixteen of `characters`. 64 bytes each and no more: the binning and the shading go by the lights a frame is given |
| `REGION_SIDE` | 128 | the side of a region in metres |
| `TILES`, `TILE_TABLE`, `TILE_STAGING` | 16, 8 and 4 | `terrain`'s sixteen tiles; a table as wide as the seven regions across that `WorldConfig::shown` keeps about a player, rounded up to a power of two; the tiles on their way at once |

**The ceiling.** `ClientScene::CEILING` is milestone 3's budget of these capacities (D194), and
no run of the client is made with it: a pack's own set is chosen at load, at or under it field
by field, and a scene past it is one the milestone's device memory does not carry.
`tests/capacities.rs` holds `PACKS` and the set `field-500k` is measured under to it
(`every_set_is_at_or_under_the_ceiling`), naming every field, so that a capacity added to the
renderer or the terrain does not compile there until it is held, and holds the ceiling itself
to D194's figures (`the_ceiling_is_the_decisions`).

**A mesh's detail.** The ceiling's slots bound it, by the renderer's 32-bit check
(`crates/renderer/README.md`, "Pools and tables"): a mesh without bones may hold 2,862
triangles in its largest level, and one with bones 28,596. A pack that asks for fewer slots
gets more in proportion: 13,015 at 100,000 static and 10,000 dynamic. The renderer's
`scene_frames` tests hold the three. A mesh over its bound is refused for good
(`Unsupported`), and its region with it, the ground included: the world runs the region and
nothing of it is drawn until its table moves, which takes the mesh cooked again with fewer
triangles. The driver logs the refusal at `warn`, and the message names the mesh by its ID,
the triangles of its largest level and the most it may hold in that scene. The cook, which
knows no scene's slots, refuses none.

**A run's other budgets** are set where it is built, and `run` sets each: the store's,
`Budgets::STREAMED`, before a pack is mounted; and the driver's, the binary's probe with them,
and a region's collision by `WorldConfig::budgeted`. A world that waits for its loads
(`StreamPace::Lockstep`) is refused under them, as `Headless::start` refuses one. Without
`--packs` a run streams nothing and has none of them. The driver's `regions` holds for the
walk's fixed-frame mode too, which pins every region of its layout: a layout of more regions
than that would not load whole.

The textures are the renderer's two defaults, since no scene has one. A region that finds a pool
full is refused by the renderer or the terrain at its admission (`ResourceExhausted`), and the
driver offers it again. That is true of a full pool alone.

**The terrain's surface.** No scene source states the ground's material, so it is the client's
constant, `TERRAIN_SURFACE`: a base colour whose channels are the linear values of 72, 96 and 56
of 255, so that the G-buffer's sRGB target stores it exactly, and a roughness of 0.875, above the
quarter below which the lit image's reference is not held (`crates/renderer/README.md`, "The lit
image's reference").

A run over packs logs, at `info` as its frames end, the renderer's `SceneStats` (the frames that
overflowed a light bin among them, `bin_overflow_frames`) and `MemoryReport`, the last frame's `LightStats`, and the terrain's `TerrainStats` and
`TerrainMemory`, of the device in use at the end; and with rigs its `CharacterStats`.

## The boom

The camera's boom is held to the static collision of the regions the renderer holds, by
`lactose-presentation`'s rule (its README, "The boom"; D174's addendum of 22 December 2026).

- **The table.** `RegionScene::admit` gives the region's asset set to a `BoomCollision` once
  `Renderer::admit` has answered `Ok`, and `release` drops the region's entry once
  `Renderer::release` has. Nothing else changes it, so a region loading, refused or let go holds
  no boom, one held back keeps its older mesh, and one whose bytes are still to come holds one
  already. A render side made after a lost device is filled by the admissions the driver makes
  again. A region whose collision cannot be read is admitted all the same and logged once at
  `warn`, with why.
- **The radius** is `BOOM_RADIUS`, 0.25 m: past the near rectangle's corners, 0.150 m from the eye
  at 16:9 and 0.225 m at 32:9, so where the sphere starts clear of every wall the near plane
  stays out of them, to an aspect of about 4. Where it starts touching, the eye may be 0.125 m
  from a wall, or nearer, and a corner of the near plane may pass into it.
- **In `present`** the schedule finds the boom for the newest sample then. Nothing in this crate
  reads that answer yet: `submit` replaces it, and no test here fails without it.
- **In `submit`**, after the latch's stamp, the render side reads the shared `LatestSample` once,
  finds the boom for that sample, publishes the sample into a slot of its own and latches the
  camera from that slot. So the camera is latched with the very sample its boom was cast for, and
  the latch's age counts the cast. The answer replaces the schedule's, longer or shorter, in every
  frame, whether or not the sample moved. The readback's view takes the same boom.
- **With no `CameraRig` row** no frame has answered a camera: the pivot is the origin, the boom
  `BOOM`, and nothing is cast. A camera once answered is kept, and rechecked at every frame.

## The walk

`--walk` runs the walk that criterion 5(a) of milestone 3 records: 256 walkers, their sixteen
lights and the camera's target, in the region player 1 joins, spawned by the join. It wants two
packs in one directory, the scene's and the walker's simulation assets, which no source holds
(`tools/scene-gen/README.md`, "The command line"):

```text
cargo xtask scene walkers SRC
ricotta SRC DIR/walkers.pack
scene-gen --pack walkers DIR/walkers-sim.pack
lactose-app-client --shaders SHADERS --packs DIR --region 17464060706807557751 --walk
```

The region is the one the crowd's mesh is in the set of (`Walkers::region`). The regions loaded
are those about the player, who is anchored in it: all sixteen of the scene, so every tile the
camera sees. That is the client's choice and not the recorded test's, whose regions it need not
equal. The camera turns about the walk's one `CameraRig` row, whose target is twelve metres over
the middle of the crowd's square, at that row's boom of 48 metres; so the frame sees the crowd,
the terrain about it and the clear colour beyond. `--packs` alone keeps its own game, in which no
row has a mesh or a rig.

### The rigs

No component names a character's render skeleton or its render clips, and no region's asset set
holds them, so the pairing is a table here, `rigs::WALKER`, as the machine it follows is code
(D186): the machine `characters/walker.state-machine`, the mesh `characters/walker.mesh`, the
skeleton `characters/walker.render-skeleton`, and the clips
`characters/walker.{idle,walk,wave}.render-clip`, one a state of the machine by its `StateIndex`.
A test holds each to its state's `StateKey` in the cooked machine. `rigs::load` asks the store for
each once, as the packs are mounted and before the device is made, waits for them, and inserts the
pair. An asset no pack publishes, one that does not load, and a clip that `RenderRigs::insert`
refuses each fail the run, the last logged at `error` with the pair.

### The characters

- **Posed in `present`.** `Characters::pose` runs after the presentation schedule's frame
  (`src/render.rs` line 1024, the schedule's at 1008), on the pair and at the fraction the frame's
  instances are drawn from. It forks presentation's batches on the frame's job, with no thread and
  no shared state of this crate's.
- **Handed over in `draw`.** `Characters::hand_over` runs once a frame (line 1072), after the
  block that holds the remote batch's writer (1058 to 1062) and before `Renderer::prepare` (1077).
  The renderer takes a palette between its `open` and its `prepare`, and drops and counts one
  given outside. `open` is called in `ClientRender::open` (966) and, for the next frame, at the
  end of `submitted` (1215), and a frame that draws has passed one of them. A frame that does not
  draw hands nothing over.
- **Past the room.** A frame has room for `PALETTE_BONES` bones. Of a crowd past it, the highest
  keys are left out: each keeps the last pose it was drawn in, and is not drawn if it had none.
  `CharacterStats::exhausted` counts them at every frame, and the first is logged at `warn`, once
  a render side, so once more after a recovery.

### The walk's picture

The fixed-frame mode with `--walk` holds its last frame three times, and exits 1 where one fails.

**The skinned vertices** (criterion 5(b)'s bound). The frame copies the skinning pre-pass's whole
output, and keeps each palette as the pose handed it over. `reference::skin::held` wants 256
palettes skinned, none dropped and no instance unskinned; each walker's vertices in a range of its
own, which its line's `InstancePlace::skin` names; and each of the 1,245,184 vertices within the
bound `SkinVertex::apply` states of what that function gives on the host: a position's component
within 32 units of `2^-24 · S`, a normal's within 48 of `2^-24 · |N| / |n|`, and the texture
coordinates bit for bit. It refuses a vertex that the bound does not hold: one whose normal is under
a 4,096th of `|N|`, or whose `S` is eight metres or more, past what the image's reasons below count
on. Every walker is held whole.

**How many are drawn.** The frame copies the cull's counters too, and `reference::cull::held` holds
them to the host's cull of the 256 walkers in the frame's view: `ViewData::cull`'s rule in 64-bit
floats, over the lines the device has of them. As many instances are drawn as the host counts, as
many clusters have an entry as those instances have at the level each is drawn at, and as many
triangles are reserved in each pipeline, none without an entry. An instance within
`ViewData::margin` of a plane, of the range or of a level's switch has two answers, and the counts
are together what one answer of each such instance gives. And no frame of the run had a cull past
its capacities, the last among them: a range past its own keeps its counts, so they do not say it.
The counts are sums: a cull that drew
one walker, or one cluster, in the place of another with as many triangles passes them, and so does
a fault after the cull, in what the compaction or the draw makes of its entries, except where a
pixel of it is compared.

**The image.** `reference::walk::picture` draws the terrain's faces from the cooked tiles as the
clipmap has them (`crates/terrain/README.md`, "The reference") and each walker from the host's own
skinned vertices, in 64-bit floats, and shades each pixel by the renderer's functions under the
frame's sixteen lights. Each pixel of the device's image is within `LIT_TOLERANCE`, 2 of 255, of
it in every channel, but for those within `MARGIN` of the edge of a triangle that may be the
nearest, and those inside two triangles whose depths the device may round either way. It is sound
for these reasons:

- A device's vertex is within 0.05 mm of the host's by the bound above. `Picture` computes for each
  corner what that and the clip rows' rounding come to in the window, and refuses a frame where it
  is over a tenth of a pixel; with half of the coarsest snapping grid beside it, that is inside the
  quarter that is the margin.
- A snapped corner also moves the facet under a pixel's centre. A walker's facet is about a pixel
  wide and its normal turns by 45 degrees across it, so on the coarsest grid that alone moves a
  channel past the tolerance at eighteen of the twenty instants below, by up to 19 units. The
  reference shades each walker's pixel at eight points `SHADED_OFF`, 0.051 of a pixel, about its
  centre too, and leaves the pixel to the margin where a channel moves by more than one unit. That
  is half a step of the grid on each axis, 0.0442, and the first reason's rounding, 0.0062 at most
  at those instants; a frame where the rounding of a walker's corner comes to more than the 0.0068
  left is refused. A device that truncates to the coarsest grid is outside it.
  Without it the M1 fails one pixel at the join at 780, on every driver, with nothing wrong.
- A normal's 48 units are under a 200,000th of its length, `|N|` being at most 1.52 times `|n|` in
  the gate's frame, which moves no channel by a unit; what the tolerance is for is the G-buffer's
  rounding and the display's (`crates/renderer/README.md`, "The lit image's reference").
- Each base colour is at the centre of a texel of the G-buffer, where no device's rounding is near
  a tie. The reference refuses one that is not.

It refuses to pass a frame that would hold the device to too little: a region of the layout's
sixteen without its tile; no pixel compared of the terrain with a channel past the tolerance, of the
walkers or of the clear; fewer than `SEEN`, 48, walkers with a pixel compared; no light in another
cell than the camera's; more than 16 pixels at the display's limit; or no step between neighbours,
across and down, that a shift by a pixel would show.

**The extent** is `WALK_EXTENT`, 2048 by 1536, where the other fixed frames are 512 by 384. At the
boom's 48 metres a walker's facets are about a pixel wide there, and a quarter of that at 512 by
384, where the margin leaves next to nothing.

**The instant.** The crowd's schedule starts at the world's first tick and repeats after
`WALK_SCHEDULE`, 1,200, and the join spawns the crowd, so what the last frame shows hangs on
the join's tick alone. In this mode the join is therefore held (`Play::walk_fixed`): every
region of the layout is pinned, so that they load with no player, and player 1 joins at the
first tick `WALK_JOIN`, 60, divides at which all of them are on the scene. The frames are
counted from it. The sixteen enter one a step. On the M1, at a load of 4, they are there after
34 to 38 steps, so the join is at tick 60 and each run compares one and the same frame. A
machine that needs more than 60 compares another of twenty: a gate run on the M1 under Metal's
validators, at a load of 7 to 14, joined at 120. `Outcome::joined` says which, the join's tick
within the schedule. The reference is drawn on the host from the run's own palettes, lights,
tiles, camera and lines, so it holds none of those: the null tests do. Its counts are the
host's, so on one machine a run with `joined: Some(60)` and other counts than these has another
picture. No gate reads them. The last frame of the gate's 150, on the M1 on 22 December 2026,
the same figures under native Metal, MoltenVK and KosmicKrisp:

| | |
|---|---|
| position, worst of 32 units | 5.98 |
| normal, worst of 48 units | 3.81 |
| pixels compared on the terrain | 2,437,026 |
| of them with a channel past the tolerance | 1,707,985 |
| on walkers | 455 |
| on the clear colour | 360,151 |
| within the margin | 348,096 |
| at one depth | 0 |
| walkers with a pixel compared | 66 |
| walkers the cull drew, and the host's count | 166 |
| of them within the cull's margin | 0 |
| clusters with an entry, and the host's | 18,592 |
| triangles reserved, and the host's | 1,189,888 |
| worst channel, of 2 | 1 |

In it 153 of the 256 walk, 24 stand and 79 wave, 22 of them between two clips.

The floors hold at all twenty: `tests/walk.rs` runs the walk to each on the host and counts what the
reference holds (`the_picture_holds_enough_at_every_instant_a_run_may_end_on`, ignored, ten to
fifteen minutes, by hand where the walk's layout, its camera or the extent changes: `cargo test -p
lactose-app-client --test integration -- --ignored --nocapture walk::the_picture_holds`). At each it
also snaps every corner to a 16th and to a 256th of a pixel, and no channel of a compared pixel
moves by more than one unit. The least of each count, with the join it is at:

| | Least | Joined at |
|---|---|---|
| walkers with a pixel compared, `SEEN` 48 | 65 | 600 |
| pixels on walkers | 383 | 1,140 |
| pixels on the terrain | 2,434,396 | 780 |
| of them with a channel past the tolerance | 1,705,735 | 840 |
| pixels on the clear colour | 360,151 | each |
| pixels of the walker with the most | 20 | 1,140 |
| walkers that walk | 151 | 300, 600, 900, 1,200 |
| that stand | 23 | 180, 480, 780, 1,080 |
| that wave | 75 | 120, 420, 720, 1,020 |
| between two clips | 22 | 60, 180 and every 300 after each |

**What the pin gives up.** The walk held here never joins while its region loads. The paced
`--walk` does: its join is in the first tick's input, the world holds it until the region is
there, and the crowd appears over a scene that is still filling. On null
`a_crowd_past_its_palettes_is_counted_and_said_once` runs that game, `Play::walk`, to a whole
crowd. On a device the fixed run over packs without `--walk`, criterion 1(c)'s, joins while its
regions load, with no crowd. A walk joined while it loads is run on a device by hand alone: no
gate runs the paced `--walk`.

**What the picture can hide.** Ground no light reaches is black, as the clear is, so the picture
does not say it was drawn: of the terrain's compared pixels 729,041 are within the tolerance of the
clear, twelve of the sixteen regions' ground can be missing unseen, six of them outside the frame,
and four of the sixteen lights reach no compared pixel. Most of a walker's pixels are within the
margin of an edge, others of the 256 are outside the frame, and only 66 have a pixel compared. So
the picture does not say of each walker that it is drawn. Tried on the host's own image, one walker
at a time, it refuses a frame with that walker left out for 66 of the 256, and one with it in the
next walker's palette for 40, since many neighbours are in nearly one pose. Every palette one walker
off it refuses, at 94 pixels of the terrain and 93 of the walkers. A wrong palette it cannot see the
vertices do: each of the 256 is held whole, and one without its palette, or with another's, is
refused there. A walker skinned right and not drawn, for the 190 the picture passes without, only
the cull's counts see: a cull that leaves out 95 of the 166 it should draw changes 11,246 pixels,
none of them compared, and is refused for the 71 it counts; one that counts a walker and writes none
of its clusters, or writes them twice, for the clusters; and one with room for the triangles of
fewer walkers than it draws, for the frames it had none in.

Making the reference and comparing takes about 0.8 s on the M1 in the release build the arm runs, as
it did before the eight points, and the whole run's memory peaks at 0.78 GB.

## Recovery (architecture section 19; D183)

A paced run whose frame fails with `ErrorKind::DeviceLost` and keeps `ShownKept::Shown`
makes its device again and goes on, with the world kept. Nothing else is recovered: any
other error, a failure that kept less, and a loss in the fixed-frame mode end the run as
they did.

```rust
pub const RECOVERIES: u32 = 3;

pub struct DeviceMaker<'a> { /* the closure, and the recoveries it has served */ }

impl<'a> DeviceMaker<'a> {
    pub fn new(
        make: impl FnMut(Option<Arc<dyn Device>>) -> Result<(Arc<dyn Device>, Box<dyn Swapchain>)>
            + 'a,
    ) -> Self;
    pub fn first(&mut self) -> Result<(Arc<dyn Device>, Box<dyn Swapchain>)>;
    pub fn recoveries(&self) -> u32;
}

pub struct Lost {
    pub error: Error,
    pub shown: Box<Shown>,
    pub present: PresentThread<Box<dyn PresentSide>>,
    pub frames: Frames,
    pub input: Arc<LatestSample>,
    pub device: Arc<dyn Device>,
}

pub struct Unrecovered {
    pub error: Error,
    pub server: Option<Server>,
    pub device: Option<Arc<dyn Device>>,
    pub stuck: bool,
}

pub fn recover(
    executor: &Executor,
    platform: &dyn Platform,
    lost: Lost,
    devices: &mut DeviceMaker<'_>,
    shaders: &CookedShaders,
    scene: Option<&ClientScene<'_>>,
    readback: Option<Extent>,
) -> core::result::Result<(Wired, Arc<dyn Device>), Unrecovered>;
```

- **The maker** is one closure for the run: a closure and no trait, while the one caller
  that makes a device names its backend (D158, D183). `first` calls it with `None`.
  `recover` calls it with the last reference to the lost device. The closure drops that
  reference, then makes the next device and its swapchain, and where it fails it returns
  holding no device. The binary's closure does all of it in one main-lane call, builds its
  `DeviceRequest` anew each time, with the pipeline cache read again and the run's one
  message sink, and keeps the window's reports from its first call.
- **The order** `recover` keeps. It is called off the workers and queues no `exit`:
  1. `Shown::stop` on `lost.shown`, which ends in order on a lost device and takes the
     world's outputs out: step 2 of `crates/platform/README.md`, "Shutdown".
  2. `PresentThread::stop`, and the present side it hands back dropped: step 3.
  3. The render side dropped on a thread of its own, within the bound the shutdown gives
     that drop (`BOUND`, `src/run.rs`): step 4.
  4. Where the run has made `RECOVERIES` recoveries, `Unrecovered` with `lost.error`, the
     `Server` and the lost device.
  5. The maker, given `lost.device`, by then the lost device's last reference: step 5, and
     step 2 of `crates/app/README.md`, "What `lactose-app-client` wires".
  6. The render side and the present side made on the new device, with the `LatestSample`
     that was kept, and a new present thread: that list's steps 4 and 5. `scene` and
     `readback` are those `wire` was given.
  7. `lactose_app::show_again` over the kept `Server`. The `Wired` it gives holds the
     `Frames` that were kept, so the game's input goes on tick by tick.
- **What `Unrecovered` leaves** is what "Shutdown" still owes: the `Server` for
  `Server::shutdown`, and a device whose last reference it is, for a main-lane drop. That
  is the lost device where the maker was not called, the new one where step 6 or 7 failed,
  and none where the maker failed. There is no `Server` where `Shown::stop` or `show_again`
  failed and dropped it. `stuck` says the render side's drop outlived its bound: its thread
  holds the device and the window, and the binary ends the process as it does at a shutdown
  that meets the same.
- **The first frame after a recovery** is a first frame, as a run's first is: its pass is
  full and it has no earlier tick to pair with. From the second on, a frame's pair is the
  last two ticks, as in a run that lost nothing.
- **A scene after a recovery.** The new render side is made from the same `ClientScene`, with a
  renderer and a terrain that hold nothing, and the driver admits every loaded region to it
  again with no look at the store. The terrain's first frame carries its empty table and no
  tile, so the ground is drawn from the second frame on; the static instances are drawn from
  the first.
- **What is kept, and what is not.** Kept: the world, the streaming driver's tables, the
  `Frames`, the `LatestSample`, the message sink and its count. Not kept: `ShownStats`,
  which start again; every pipeline, which the new device makes again from the cache file;
  and on Metal the lost device's memory, where its drop leaked
  (`crates/rhi-metal/README.md`, "Loss").
- **The bound** is a count for the run, with no clock. A device lost a fourth time ends
  the run with that loss's error, and the shutdown completes.
- `Outcome::recoveries` counts them. Each is logged at `warn` on `LOG_TARGET` with its
  error, its frame and its time.

## The fixed-frame mode (decision 5.1)

A driver thread of the binary's own steps `Shown::step` with the frames' input, a fixed
extent (`FIXED_EXTENT`, or `WALK_EXTENT` with `--walk`), a fixed fraction (`FIXED_FRACTION`)
and a fixed sample (`FIXED_SAMPLE`: no yaw, 0.5 radians down), then waits for the frame's
point within ten seconds, so that every step draws; a step that does not draw fails the run.
After the last, `Shown::stop`, the present thread's stop, and the render side taken back as
its own type: `last_frame` reads the target's pixels and the instance records the frame drew
from, which `reference::dump` writes as `last-frame.rgba` and `last-frame.txt` beside the
fraction and the latched camera. `reference::reference` rasterises the placements extract
handed the renderer with the camera on the CPU, as the vertex stage computes them, once the
device and the window have been let go, since the pump warns of a window held for a second
after the frames end; and `reference::compare` holds every pixel to it: inside one triangle
by `MARGIN` its slot's colour, outside every triangle by `MARGIN` the clear colour, within
`MARGIN` of an edge either. `MARGIN` is a quarter of a pixel; its reasoning is the
constant's documentation. The scene is seven rows a seventh of a period apart on a circle of
four metres, seen from 14 metres at 0.5 radians down; at any tick that is a multiple of 30
every triangle is at least about 13 degrees from edge-on, and 600 is. What the comparison
came to is logged as it is made, at `info` or `error`, and a run whose shutdown failed as
well ends with an error that says both.

Over packs, the `FRAMES` steps are counted once the region joined is loaded and the scene has
admitted every region that is, within the same ten seconds, since a store answers when its
reads end. Over the walk they are counted from the player's join, which waits for all of the
layout's regions ("The walk's picture"). A run that waits past the ten seconds ends with an
error that names the regions not on the scene, the one joined or another; the log holds the
cause, a load that failed or an admission refused. With `--walk` the last frame is held as "The
walk's picture" says. Without it the frame has no dynamic instance, no row of such a run having
a mesh, and is held in four steps. The line the device holds of each static instance, copied
out behind the frame, is what the region's block says an arrival writes, bit for bit, each live,
with one index for a mesh and no two meshes' the same (`reference::scene::held_to_blocks`); the
region joined is among them. The cull drew as many of them as the host's rule does, with their
clusters and triangles, and had room for them in every frame (`reference::scene::held_to_cull`, by
"The walk's picture"'s counts). The reference places every
triangle of every instance by that line and the frame's latched view, rasterises them in 64-bit
floats, the nearest first where they overlap, and shades each pixel by the renderer's own
functions: the material's sample packed into the G-buffer and read back, lit by no light, and
encoded for the display. And every pixel is held to it by the same `MARGIN` and `compare`, each
instance surely drawn somewhere. What the
reference does not draw it refuses, and draws no picture without it: a light, a height tile, a
texture, a mesh with bones or a second level, a pipeline that tests alpha or deforms, a triangle
of a pixel or less, a vertex outside the depth range, and two triangles a pixel lies inside too
near in depth to order.

## Rules a caller should know

- Every frame and present call runs through `lactose-app`; nothing here reaches a world.
  The package declares no component, system, resource or applier; `game-sim` does.
- It is a feature root and a harness package: its boundary feature tree, with its
  dev-dependencies, must equal the other roots' (`cargo xtask features`).
- `wire` and the shutdown are called off the workers: the present thread's stop and the
  render side's drop block, each within a bound. `exit` is queued as the frames end, and
  before step 5 on every path that made a device, a start that failed before the frames
  among them, so a stall after it is under the pump's warning. The render side's drop runs
  on a thread of its own, made through `Executor::platform`, within 10 s (step 4 of
  `crates/platform/README.md`, "Shutdown"); past it the thread and what it holds are left,
  which keeps the window, so the pump never returns: in either mode the run logs the error
  and ends the process with exit status 1, its teardown not run. A fixed frame whose point
  is not reached within 10 s stops the world and fails the run the same way.
- The present side samples the targets through the heap's first two slots (`HEAP`). The
  heap's slots are the device's, shared by every user of it: a scene's `HeapLayout` gives the
  first two to its caller, and the renderer's textures take theirs from the third on.
- The device is asked for the heap and sampler table the cooked shaders are compiled for
  (`HEAP_SLOTS_DEFAULT`, `SAMPLERS_DEFAULT`), since a pipeline's heap arrays must match them.
- A validator's message fails the run: `Outcome::messages` counts them, each logged at
  `warn` under `LOG_TARGET`.

## Measurements

Milestone 2's and 3's measurements of the client's frame are ignored tests of the `integration`
target, and `memory-m3`'s of `memory`, a target of its own since it needs `TaggedAlloc` as the
process's allocator; they are run in release by `cargo xtask measure` and listed in
`docs/results/README.md`. Each prints its figures as `measure: <name> <value>` and asserts counts
alone, never a time; `tests/timing.rs` holds what they share. Their scenes' components and systems
are declared in the tests alone.

| Measurement | Test |
|---|---|
| `extract-50k` | `extract::cost_of_extract_at_50k_dirty_rows`: extract's pass over 100,000 rows with 50,000 moved, writing a Vulkan device's ring and a snapshot of 5,000 presented rows whose keys no chunk order follows (D164), each alone, on one worker, and again on null; on null two arms printed beside, not judged: the snapshot's part at 10,000 presented rows, and its part of a pass that sorts, one presented row despawned and another spawned every tick |
| `remote-upload-5k` | `upload::cost_of_the_remote_upload_of_5k`: the remote upload of 5,000 slots of `lactose-net-host`'s interpolation buffer into a Vulkan device's ring at 144 Hz, a writer thread of class `Network` pushing every slot at 30 Hz; each frame's job reads the class of the core it began and ended on through `lactose-task`'s `current_core_class`, and the figures are given over every frame, over the frames that began and ended on a performance core, which criterion 5 reads (D164), and over the rest, every frame counted on a machine with one class of core; the fastest chain on each class of core shows the CPU numbering the call rests on, the efficiency class's at least 1.05 times the performance class's or the run flagged and judged on nothing, a check that catches a swap of the classes and a tie, not every wrong map (the real check is `lactose-task`'s `the_apple_numbering_is_the_device_trees`) |
| `record-stall` | `stall::the_record_beside_the_physics_phase`: `ClientRender`'s record on null beside the composed tick's physics phase at a reservation of one frame worker and of two, and alone; the physics phase is read from the executor's spans by a subscriber of the test's own. The same subscriber reads the gate's wake from `lactose-task`'s two debug spans, `open_gate` and `park` (D165, D162): at each reservation, for each frame worker parked across an opening of the gate, in the idle protocol or on a scope's latch, the time from the opening's start to that worker's `park` exit, with the count of each kind (a wait counts whether or not it slept, since the idle wait returns without sleeping when a waker has claimed the worker and the latch's when its re-check after the callbacks finds a reason to go on, and its exit may have another cause than the opening, such as a latch set meanwhile); the opening's own length, on the opener's side, which bounds no wake; for the openings after which a worker that was parked took the record's next job, that job's start from the opening's start and its start wait, with the count, the median and the worst; and the count of the openings after which a worker that was awake took it. The time from an opening to that job's start is mostly the test thread's own: records run back to back, so the next `run_job` call comes when the record in progress at the opening has ended; the gate's own figures are the wake and the start wait. No figure of under 100 samples gives a 99th percentile. Every tick asserts that it saw an `open_gate` span and each reservation that it saw `park` spans, so a build that compiles debug spans out fails. 360 ticks at each reservation, 6 in a short run, after 10 of warm-up; the rows are written on every host, and on Windows they are the `SetEvent` item of D162. What listening costs, on the M1 as steering (lane `park-stamp`, a copy of the test with a switch, runs interleaved, the one-minute load average before each run given): with nothing listening at debug (12 runs, load 1.9 to 20.1), with `open_gate` alone (9, load 2.1 to 18.9) and with both (6, load 2.5 to 3.9), the record's median and P99 beside the physics phase and beside the tick, their start wait's P99, the start wait's median beside the physics phase at a reservation of one, the physics phase's median and the time from the step's last exit to the record's next job are within one another's spread, as is the time from an opening to the next job between the two modes that see openings. Two figures beside the physics phase are not. The start wait's median at a reservation of two is 9.9 to 10.0 µs in all six runs with both and 9.1 to 9.8 µs in all twelve with nothing, 9.7 to 9.8 µs in the six of them at the same load (1.9 to 3.5): a shift of about 0.2 µs. The worst start wait at a reservation of one was 112.8 µs in one run of the six with both (load 2.5), where the six with nothing at the same load gave 42.8 to 55.4 µs and the other five with both 43.6 to 47.7 µs. A subscriber that kept every wait of a reservation gave 119 to 150 µs there in five runs of nine, from its vector's growth inside the callbacks, and the test keeps only the waits an opening began within, and since those runs keeps them in vectors with room for a reservation's openings and waits, made before its ticks, so no callback allocates |
| `io-pool` | `io_pool::the_walks_reads_by_pool_and_class` (`tests/io_pool.rs`): `memory-m3`'s walk over `field-500k` on `lactose-rhi-null`, nine times and nine more in reverse, each over a pool, a store and a world of its own: pools of one, two and four threads over a pack in no cache and over one in memory, and four threads cold with no scheduling class, beside a competing read, and both. It times each step, each region's way to drawn, each read's wait and its work from `lactose-io`'s spans, and two requests of another caller; it asserts the pool's threads, the join's reads and the bytes the competing read read. Its module text holds the three rules the pool's size, its class and its one queue are decided by, and the run prints each one's answer. Off macOS only the warm arms run |
| `gpu-cost` | `gpu::cost_of_draws_and_pipelines`: 10,000 indexed draws on a Vulkan device as draws, as one multi-draw and as one indirect draw over a compacted index buffer, recorded on a thread of their own and timed apart from the submit, the render pass's GPU time read from `lactose-rhi-vulkan`'s `Timestamps`; 96 pipelines source-cold (from `LACTOSE_MEASURE_SALTED`, the source `cargo xtask measure` salts and cooks; a short run without it skips them), specialisation-cold (`shaders/measure/cost.slang`), and from a second device started from the first's cache bytes, with the hit bits |
| `scene-500k` | `gpu::scene::the_fields_frame_at_each_station`: `field-500k` cooked, packed and streamed through `lactose-asset`'s store into `lactose-renderer`'s rig, its 144 regions admitted one by one and 50,000 rows moved every frame; at each station the frame read back and held to the host's reference, then the GPU's time for sixty frames after ten seconds of them, with no light and lit by 256, by `MetalDevice::gpu_time` on native Metal and by `lactose-rhi-vulkan`'s `Timestamps` in the layout `LACTOSE_MEASURE_LAYOUT` names; and `gpu::scene::the_fields_pipelines`, the 58 pipelines made cold or from a cache. After the last frame `Renderer::memory` gives the most any frame drew of the entry table and of each pipeline's range of the compacted buffer, against its capacity. The rig, the reference and the loops are the renderer's own test files, `crates/renderer/tests/shared`, which this target includes. It asserts that every region is admitted and nothing is pending, that each station draws what the host counts, that the lights given are the frame's, that a lit frame has a light in some bin, that `CullReport::bins_overflowed` is what its bin table counts past 31 lights, that the last frame of each timed loop drew what the station's checked frame did, by every count of the cull's report and by its bins past 31, read once the loop's frames have completed, that no pipeline is made after the load, that no frame overflowed and that no message came; a frame that read no time is counted, and fails a short run |
| `memory-m3` | `field_500k_streams_about_one_player`, `the_walkers_cross_their_terrain` and `a_migrant_widens_a_region_of_streaming` (`tests/memory.rs`): a world each, cooked and packed to disk by the test, which then starts its own binary again as the measured process. That one mounts the packs, runs the client's world as `build_shown` makes it over `ClientRender::with_scene`, offscreen and with no pacing but the tick's, and reads the tags, the store, the renderer, the terrain and the driver each time all of them are settled. It asserts the regions loaded and the admissions and releases of each walk against a model of the radii, that the scene was asked for exactly what the driver counts, that nothing was refused, that no reading of the driver's build follows a hold, that neither the sampler's peak of `Asset` nor the store's of what it charges is lower than a reading, that a collision mesh's decode is seen to hold more than it keeps, the store's resident bytes against the cooked world's sum over the regions loaded, that the crowd is posed and its sixteen terrain tiles are held, that a readmitted region was drawn whole until the turn that released it, that a region held back while a shared table moves is drawn in every frame, and that no message came |
| `surface-dispatch` | The two tests of `scene-500k`, unchanged, each process given shaders that `cargo xtask measure` cooked with a generated `switch` of 1, 16, 64 or 128 surfaces (`LACTOSE_GPU_SHADERS`; `tools/xtask/README.md`, Measurements): `gpu::scene::the_fields_frame_at_each_station` for what the switch's presence costs a frame that draws the standard surface alone, and `gpu::scene::the_fields_pipelines` for the pipelines' creation, cold and warm. No test here draws a surface other than zero. Not read: what surfaces that differ between neighbouring pixels cost, whether a sort by surface repays itself, and this measurement on a discrete GPU under Vulkan. The decision on `docs/proposals/artist-surfaces.md` says whether any is owed |

`scene-500k` differs from the renderer's band (`crates/renderer/README.md`, "The frame's cost by
stage") in one thing: the band admits the field as one block, and here each region is a block of its
own, as the streaming driver admits them. The static instances so lie in the slots region by region;
the slots' count, the tables, the passes and the dispatches are the same, and so is what each station
draws.

The three of milestone 2 on a device run under the driver `cargo xtask measure --driver` names with no layer,
and fail on any message the device sends; `cargo xtask gpu` runs them short under its
validators and discards their figures. `LACTOSE_GPU_ADAPTER` names their adapter, which the
tests' request reads.

`cargo xtask measure scene-frame` is milestone 3's file of criteria 1(c) and 5(b): the binary's
fixed-frame mode over the cooked `reduced` and, as the walk, over `walkers`, on native Metal, MoltenVK
and KosmicKrisp under each one's validators and beside their canaries. No file is written of a
backend where a canary was not heard or a comparison did not hold.

`cargo xtask measure triangle` is criterion 1's file: the binary itself, `--fixed 600 --backend
vulkan`, under the validators `cargo xtask gpu` turns on and beside their canaries, on the host's
Vulkan drivers (`docs/results/README.md`). It replaces running the binary by hand under the layer.
On the Metal backend the same run is made by hand, under Metal's API and shader validation.

`cargo xtask measure frame-pace` is the binary paced with `--stamps`, no validator on, on the
host's drivers: a real-time run, and where the swapchain reports display times the floor run
at a time scale whose frames are a thousandth slower than half the display's rate, rounded
down to whole thousandths (`tools/xtask/README.md`, "frame-pace").

Both, and `cargo xtask gpu --client`, given `--adapter`, first refuse a name that chooses no
device `vulkaninfo` lists: the name chooses the device whose name alone contains it, or the
device whose whole name it is where that device is listed before every other whose name
contains it, as a native device is before its D3D12-layered twin where its driver reports
`VK_MSFT_layered_driver`. Two GPUs of one name, which no name tells apart, are refused. They
then pass the binary the chosen name as `--adapter` and hold each run to it: a run that
logged no `DeviceInfo` line, or one naming another adapter, by a name that does not contain
the one asked or, for a whole name, by any other, fails, and no figure of it is recorded
(`tools/xtask/README.md`).

## Stamps

With `--stamps`, the paced mode takes the instants `frame-pace` reads and writes them to the
file named once the frames end, before the shutdown's steps. Without it nothing is taken: each
site loads one `Relaxed` flag and returns, and `install_log` adds no layer to the process's
subscriber, so the render graph's `pass` spans meet only the `INFO` filter. With it, each
stamp takes one lock, a cost every figure of a stamped run includes. The flag orders nothing;
a stamp that races the end is kept or lost, and the file is written from what the lock holds.
The recorders' layer is `install_log`'s, which must be the process's first subscriber: a
caller of `run` that set its own gets a file whose `info recorders` reads `absent`, with no
`closure recorder` line, and a warning in the log.

The file is text, one stamp a line in the order taken, its kind and then its fields separated
by spaces, each instant in nanoseconds since the run began taking stamps, an absent value
`-`. A frame's outcome is `queued`, `held`, `shed` or `dropped` for one that drew, named by
what its present did, or `hidden`, `waited`, `torn` or `busy`.

| Kind | Fields | Taken |
|---|---|---|
| `info` | a name and the rest of the line: `frame_worker_count`, `run_job_width`, `queues` (the device's `QueueLayout`), `scale` (thousandths), `tick_period_ns`, `join_margin_ns` (`JOIN_MARGIN`), `shed_depth` (`SHED_DEPTH`), `recorders` (`installed` or `absent`) | as the run starts |
| `frame` | the deadline the root slept to, the first tick's start, `Shown::frame`'s call and return, `ShownOutput::joined` and `deferred`, `FrameOutput::behind` (0 or 1) | by the root, the first tick's start in the frame callback |
| `job` | the thread, the instant | at `RenderSide::present`'s entry, the frame's job's start once the snapshot's pair is acquired |
| `drew` | the instant | at `RenderSide::draw`'s return |
| `closure` | `recorder` or `writer`, the thread, entry, return | each kept pass's `pass` span of `lactose-render-graph` from entry to exit, by a layer of `install_log`'s; each call of the remote batch's writer closure that `lactose-presentation`'s `upload` makes |
| `submit` | entry, the latch, return, the frame's point's value | by `RenderSide::submit` that succeeded, the latch just before the render side reads the input, which the boom's recheck and then `Renderer::latch` use |
| `present` | start, the call's own waits (both waits for its last read, the resize, and, where it holds its bound of encoders, the wait for the oldest one's read; none is for this present's submit, so none for the frame's GPU work or the blit), the acquire, the record (the encoder's reset or creation and the blit's recording), `Swapchain::present` (the wait for the image's last-present fence, then the driver's submit and present under the queue's lock), that call's start, return (durations in nanoseconds), `waiting`, whether the swapchain has a source of display times, the point's value, the present's id, `shown` | by `PresentSide::present`; what the parts leave of the call is the display times' read, the count and the heap slot's write |
| `displayed` | the present's id, the instant shown | each display time the swapchain reports, as a present call begins: those of the last presents, which no later call reads, are not in the file |
| `images` | the swapchain's image count | after the first call and at each change |
| `stats` | `Shown::stats` as `name=value` pairs | as the frames end |

Threads are numbered as each first stamps. A record is a frame's job from its start to
`draw`'s return; a closure entered inside it is the record's, on whichever thread ran it.
`Finished::point` equals the submitted frame's point, which joins a present to its latch.

## What proves it

| What | How |
|---|---|
| Criterion 3(c) | `tests/recorded.rs`, `a_shown_world_on_null_hashes_as_the_world_unshown`, listed in `[harness]` with its `::physics` stream: 48 steps of the scene on `lactose-rhi-null` with one queue, through drawn, hidden and held frames and the extent going E1, hidden, E2, E1, each step beside the same world built by `build_server` and stepped by `Server::step`; the hashes are equal at every tick, and the shown world's, with its physics snapshot's, are recorded under the runner's session |
| The run on null | `tests/null.rs`, on one queue and on several, through a device and a swapchain that note every refusal: the extent E1, hidden, E2 and E1 again, every frame drawn and queued; presents stalled over E1, E2 and E1 again, which holds frames on one queue and drops them with a present queue of its own, and sheds none, since null reports no display time; the stall let go and frames queued again; nothing refused but the presents and resizes null holds as pending past the stall, and no message. A step whose name is asserted waits until every present call so far has made its last swapchain call and then for a no-op queued on the present lane behind them, which runs once each has been replied to (`Run::settled`), so no name rests on a pace. With every second present call's acquire answered with no image, so that the call makes no submit and, on several queues, its target's release meets no acquire, the frames that draw that target again take it back from `Undefined` and null refuses nothing (verification row 230), each step settled so every frame but the hidden one is queued. Every target the render side made, at E1, E2 and E1 again, is destroyed (`retired-never-destroyed`); with the make of the new target at the change to E2 refused, that frame is torn, every later one drawn, and every target made destroyed, nothing refused (`r3-m3-slot-kept`, the retired image left in its slot). With every present's read kept pending until a wait sees it, on each layout, each frame that takes a target back waits for its last read, and null refuses nothing (`render-no-ready`). With the fixed-frame mode's readback at E1, the last frame's placements, those extract handed the renderer, hold the scene's seven instances (`scene-six-rows`, a join suppressed), and a last frame at E2 reads none (`readback-any-extent`); null runs no shader, so the device run holds the records to them. A clean shutdown logs no warning on any thread, its capture the process's subscriber (the renderer's drop's wait restored fails it, and a present side's `close` that destroys its timeline twice, which warns on the present thread). A lost device ends the next step with `DeviceLost`, and what the failure kept shuts down. A frame that waits for a region and one torn by a refused submit are not reached here, since null's control offers a loss and a stall of presents alone. `tests/packs.rs` reaches both, through a device that holds the timelines and refuses a frame's submit (`a_staging_slot_and_a_region_wait_for_the_frame_that_reads_them`, `a_torn_frame_s_tiles_are_carried_again`), and `lactose-app`'s `tests/frame/states.rs` drives both over a scripted render side |
| A run over packs on null | `tests/packs.rs`, on `lactose-rhi-null` through a device that notes each pass, draw, copy and submit, over scenes cooked by the test and mounted with `client_loaders`. Over `terrain` the world `Anchored` admits the sixteen regions about the player, the frame's passes are the G-buffer's and the lighting's, and the terrain's draw is in the geometry pass (`the_regions_about_the_player_are_drawn_with_their_tiles`). With every timeline held where it was, the frame after the one that reads the staging slots carries no tile and the one after that waits for a region, so the point of a frame's submit reaches the terrain and the renderer (`a_staging_slot_and_a_region_wait_for_the_frame_that_reads_them`: `terrain-point-one`, `renderer-point-one`). Over `reduced` with a second region and ground under both, a frame refused its submit is torn, and the terrain carries the tiles it held again (`a_torn_frame_s_tiles_are_carried_again`); and with the render side alone, offered those two regions as the driver offers them: an admission answers the bytes of the block and of the tile (`an_admission_answers_the_bytes_of_the_block_and_of_the_tile`); a region released leaves the terrain with the renderer (`a_released_region_s_tile_leaves_the_terrain`), and one the renderer refuses leaves no tile (`a_region_the_renderer_refuses_leaves_no_tile`); the empty submit that gives a frame a region after torn ones reaches the terrain (`the_empty_submit_after_torn_frames_reaches_the_terrain`); and a last frame that drew a part of a region is refused (`a_last_frame_is_refused_while_a_region_has_bytes_to_come`). The static lines read back are the block's, the region is the one `cargo xtask gpu --client` names, and the reference surely draws each of the 64 instances (`the_reduced_scene_s_lines_are_its_block_s_and_its_reference_draws_every_instance`). The bytes handed to the lights' buffer are the world's lights in their keys' order, a moving one where the frame's fraction puts it between two ticks (`a_world_s_lights_are_handed_to_the_frame_in_their_keys_order`). The reference refuses each thing it does not draw, and its rasteriser keeps the nearer of two triangles and refuses a tie. The cull's counts are held to the 64 instances, their clusters and their triangles, and refused one off or with a frame of the run past its capacities (null's own are zero, so the test gives them), and the fixed-frame mode's copies, the cull's counters among them, are all a readback adds to a frame's recording: a frame without one, or at another extent, has none of them (`a_readback_adds_its_copies_to_a_frame_and_nothing_else`). Null runs no shader: the pixels are the device's row below |
| The walk on null | `tests/walk.rs`, over the scene `walkers` and the walker's simulation pack, on `lactose-rhi-null`: every walker posed at the frame's fraction, its palette the one a second pose of the same pair gives, from rigs the test makes of the table itself, and neither end's, handed over and skinned in its frame, a hidden frame shortly before it, with sixteen lights lit, at a join `WALK_JOIN` divides, some of the crowd walking, some standing, some waving and some between two clips (`every_walker_is_posed_at_the_frame_s_fraction_and_skinned_in_its_frame`); each clip of the rig table its state's; a rig that is not in a pack, does not load or does not fit refused by its names; the camera the rig's at its boom of 48 metres, bit for bit, with the regions' collision held; a crowd joined while its regions load, past its palettes, counted at every frame and said once; the walkers' region released as the player leaves and admitted again as they join, the crowd whole after it; no characters without rigs; and the two comparisons over the host's own output and image, each refusing what it is for, a palette of the frame before, another walker's range, a walker left out, the crowd at rest, every palette one walker off and the terrain missing among them, each bound held just past its value, and a device's snapped corners passed; and `reference::walk::held`, which the binary calls, refusing each frame that would hold the device to too little, and each whose cull drew a walker fewer than the host's rule does, one more, or only those the picture holds, or wrote the clusters of a walker fewer or more than it counted, or some in another pipeline, or had no room; and an instance within a margin of a level's switch or of a plane held to its two outcomes and to nothing else (`an_instance_within_a_margin_is_held_to_its_two_outcomes`) |
| The boom | `tests/boom.rs`, over the scene `wall` cooked by the test, both regions pinned, a game of the test's own whose one row is the camera's rig, on `lactose-rhi-null`: ten pivots, turns and rest lengths, each boom the figure the scene's dimensions give and the camera latched `CameraData::orbit` at it bit for bit, the wall met from the region beside it, and the boom whole again once the wall's region is let go (`the_boom_is_held_to_the_cooked_wall`); another sample published between the schedule and the submit latched with its own boom, a longer one and a shorter (`a_sample_newer_than_the_schedule_s_is_latched_with_its_own_boom`); every camera one of two samples' at its own boom while a thread publishes both without pause (`the_latch_reads_the_sample_the_boom_was_cast_for`); once the rig's row is gone, its pose kept and rechecked for each frame's sample against the regions held then (`a_kept_pose_is_rechecked`); a region the renderer refuses holding none (`a_region_the_renderer_refuses_holds_no_boom`); a collision that cannot be read said once and its region admitted (`a_collision_that_cannot_be_read_is_said_and_its_region_is_admitted`); the radius past the near rectangle's corners; a pivot on a triangle; and the booms asked on one thread while a world bound to the same mesh steps on another, each as it was alone and the world's hashes a run's with no reader (`a_boom_is_asked_while_a_world_steps_on_its_mesh`). Its cost over the walk's sixteen meshes is an ignored test's, printed and never asserted (`the_walk_s_boom_is_timed`) |
| The scene's capacities | `tests/capacities.rs`: `tools/scene-gen`'s scenes cooked, and each pool of `ClientScene::PACKS` held to what they put in it ("The scene of a run over packs"); every set at or under `ClientScene::CEILING`, and the ceiling at D194's figures |
| The recovery on null | `tests/recovery.rs`, on `lactose-rhi-null`, where a readback's pixels prove nothing (null moves no bytes for an image copy) and the records and placements read back through buffers are the evidence. On each layout: frames drawn, the device lost, the step failed with `DeviceLost` and the world kept, `recover` over a `DeviceMaker` of null devices that send to one sink, and frames drawn on the new device; inside the closure, once it dropped the reference it was given, no clone of the lost device is left, the run's nor null's own; the recovery counted and logged at `warn`, nothing said, and the shutdown after it logs no warning. With a scene over `tests/scene_turns.rs`'s content, two regions pinned: the first turn after the recovery admits both to the new renderer, with no look at the store (the driver's `looks` and the store's `ResidencyStats` unchanged) and no readmission counted. Over packs, with `ClientScene::PACKS` given room for the triangles of the 72 quads there, two regions, a light and moving rows, against a control run that lost nothing (`the_frames_after_a_recovery_over_packs_are_a_control_runs`): both regions are admitted twice in all, the terrain holds what the control's does with nothing pending, and the second to the fourth frames after the recovery read back the control's view, lights and lines. Over the walk with its rigs, 12, 13 and 40 frames after the recovery every walker is posed, handed over and skinned in the control's palette bit for bit (`the_crowd_after_a_recovery_is_a_control_run_s`). On each layout against a control run that lost nothing, at the same ticks: the fixed-frame readback's placements, records, camera and fraction equal from the second frame after the recovery to the fourth; the first pairs its tick's snapshot with itself, each live instance's previous placement its current and that the control's current, where the control moves an instance. Three recoveries of devices each lost at its first frame, and the fourth `recover` gives `Unrecovered` with `DeviceLost`, the world and the lost device's last reference, the maker not called; a maker that fails gives its error, the world and no device; each shutdown completes |
| The recovery on the paced path | `tests/recovery/paced.rs`, on `lactose-rhi-null`, frames through `Shown::frame` on a frame-critical root as `paced` drives them, `ShownKept::Shown` handed back across the root's join and `recover` called off the workers. On each layout: with one frame worker and with two, a loss between two paced frames fails the next with `DeviceLost` and the world kept, the recovery lets every clone of the lost device go and keeps the `LatestSample`, and paced frames on the new device draw; with one, two and four frame workers at eight seeds, four losses each from another thread at a moment of a paced frame between 0.2 and 50.2 ms into its root, three recovered and the fourth giving `Unrecovered`, not stuck, with the world and the lost device's last reference, no device left after; a loss while hidden failing a shown frame after the hidden ones, a recovery whose first frames are hidden drawing once shown; and a recovery whose render side or present side cannot be made, here with shaders other than `wire`'s, giving `Unrecovered` with `InvalidData`, the world and the new device's last reference, the lost device let go and nothing counted. The binary's maker closure's order and `run_on`'s loop over devices are held by review alone; `lactose-platform`'s window case `a_device_lost_on_the_window_is_made_again_on_it_and_presents` holds that order on a window, on native Metal, in its own code. No test of this crate reaches either |
| The recovery on native Metal | `tests/recovery/metal.rs`, on `MetalDevice::headless` devices a `DeviceMaker`'s closure makes, run by the Metal step of `cargo xtask gpu` (`recovery::metal::`). Each loss is one gated graphics submit the GPU's watchdog fails, the run's frames waited for before it, so the lost device's drop leaks nothing. A run lost after three frames, through a clone of its device the test holds and drops before the step, against a control run that lost nothing, at the same ticks: the step fails with `DeviceLost` and the world kept, the recovery is counted, and no clone of the lost device is left in the closure; the first frame after it is a first frame, as on null; the second and third frames' fixed-frame readbacks equal the control's, pixels byte for byte with the placements, records, camera and fraction, and the control's frame is not one colour; no device said anything. The same over packs, lit and with the terrain (`the_frames_after_a_recovery_over_packs_are_a_control_run_s_on_metal`): the second and third frames after the recovery are the control's, pixels byte for byte, and no frame since the recovery nor of the control is past its scene's capacities, whose dropped triangles would differ from run to run (`stop_reading`, which holds every run read there to it). The first is not read, since the terrain's tiles come in the second. Row 237's Metal layer: a present whose submit waits on a point a gated graphics submit promises, passed on once the watchdog has failed that submit, returns `DeviceLost` and takes no present id; the next step fails with `DeviceLost`, the run recovers, and the three frames after it are drawn and each presented `Shown`, nothing said |
| A present stale or refused, on each backend | `a_stale_present_resizes_and_a_refused_one_is_skipped`, run on null in `tests/recovery.rs`, on `MetalDevice::headless` in `tests/recovery/metal.rs`, and on `VulkanDevice::headless` in `tests/recovery/vulkan.rs` (the Vulkan step, `recovery::vulkan::`, under each driver that offers a headless surface; one that offers none skips it, said so), through `tests/support.rs`'s wrapper of the backend's swapchain: a present answered `Stale` until a resize, after which the next present call resizes before its acquire and its present is `Shown`; and a present refused by `Rule::State`, an error other than a loss, which skips the present while the frame is drawn and the step goes on, the next call presenting, `Shown`; no device said anything. Each step's frame is waited for on the device before the next step, as in the recovery on native Metal but for a step whose device is lost, so that a device slower than the steps leaves none of them `Waited`. Row 237's backend half is `lactose-rhi-vulkan`'s `a_present_refused_with_nothing_enqueued_is_stale_until_a_resize` |
| The present side | `tests/present.rs`, `ClientPresent` alone on null with targets the test draws, at E1, E1, E2, E2, E1, E1 in turn: the swapchain resized at the first call and at each change of extent and at no other, and each image a slot held destroyed, which null refuses while a slot holds it, once its successor's read is reached. Through a device that notes every refusal and every wait for a read, and can hold the GPU behind a given read: on several queues, each target released toward the present role by a frame nothing has observed, the present's submit waits for it (`present-no-wait`); with every present's read kept pending, targets 0, 1 and 0, each a new image at one extent, the third call's slot written behind the first read (`slot-no-wait`, `uuwp-used`); a present refused as pending made by the next call with the image it acquired (`pending-present-forgotten`), and one refused by another rule, or a present encoder that cannot be made, failing its call and made by the next call the same way (`refused-present-forgotten`, `encoder-fail`); targets 0 and 1 drawn again behind their reads, the second's present refused as pending, then a new image in slot 0, whose write waits for the read of the last present that declared that slot, the third call's, not the first's (`slot-wait-stale`); with the GPU held one present behind the last, targets 0 and 1 in turn, each a new image, every call presenting and each write waiting for the read of the call before last, where a side whose write waits for the last read presents nothing past the second call (`slot-wait-last`); a resize into a full image table failing with `ResourceExhausted`, after which the next call acquires anew (a side that kept the given-up image is refused, `Rule::Swapchain`, as is one that keeps a refused present's encoder free without its reset, `unsubmitted-spare-unreset`); `close` destroys the sampler it made, with no refusal; and the encoders, counted as the device makes them: with every read reached as a call begins, one for 40 calls, where a side that drops each call's encoder makes 40 (`drop-each-call`); with every read kept pending, four for 40 calls, each call past the bound waiting for the oldest one's read, where a reset before its read is reached is refused as pending and fails the call (`reset-before-reached`) and a side that makes one past its bound makes 39 (`bound-ignored`); the bound's wait for the oldest read alone, read 1 at the fifth call and read 2 at the sixth, where a side that waits for its newest waits for 4 and 5 (`bound-waits-for-newest`); the bound's wait timed out, the call presenting and acquiring nothing and the next presenting, where a side that goes on resets a pending encoder (`bound-ignores-timeout`) and one that acquires before its wait acquires twice (`bound-after-acquire`); the reach a call's own waits learn carried to its take, two encoders where a new image's slot wait reaches the first read and one where the resize's does, where a side that drops either reach makes one more (`slot-wait-no-reach`, `resize-wait-no-reach`, `no-reach-after-last-waits`); a present refused, by a rule and as pending, giving its encoder back reset to the next call, three made, where a side that drops it or keeps it as submitted makes four (`unsubmitted-dropped`, `unsubmitted-kept`); a device lost with four held, the next call failing with `DeviceLost` and making none, and `close` returning; and a closed side holding nothing of the device, which goes once every other holder does, where a `close` that leaves its encoders keeps it (`close-keeps-encoders`). The encoder that cannot be made is the first call's, since every later call reuses one. `src/present.rs`'s unit tests take the encoders alone on null: every one whose read is reached reset and kept free at once, not the oldest alone (`settle-front-only`), and none before null has seen its read, each settle's refusal counted once (`settle-keeps-refused-free`); at the bound none made, the oldest's refused reset keeping it (`take-drops-on-failed-reset`); and a bound that waits below it fails seven of these tests (`behind-ignores-spare`, recast, since the spare it guarded is gone). Null cannot show five mutants: what a kept encoder holds of a swapchain, since null's destroy and resize see no encoder (`no-head-settle`, reset only at a take); the order of `close`, since null's drops never wait (`close-clears-before-drop`); and the reset of a lost device's encoders before their drop, which neither backend's drop waits for on a lost device, so that no backend shows it either (`no-forget-if-lost`, `lost-without-reset`, and `forget-only-unstamped`, which with stamps on is `no-forget-if-lost`). `cargo xtask gpu --client` runs the side on each M1 driver (`tools/xtask/README.md`, "GPU runs"), and fails a run whose side counts a refused reset |
| The count | `src/present.rs`'s unit tests of the count, over scripted display-time reports and timeline values: no source; a present still behind the GPU; a report that covers every earlier present; the count rising one a frame; a report of an id never made here; 3,600 presents with no report, of which the newest 64 are kept with no allocation, and one late report that brings the count down to the presents after it; over 200 drawn runs with covered stretches, reports lost and late and up to `ENCODERS` reads unfinished, the count and one with no bound on the same side of `SHED_DEPTH` at every call |
| The cache file | `src/run.rs`'s `cache_file` tests, on `lactose-rhi-null`: a device that finds every pipeline in the file leaves it as it is, at two starts running; a missing file, one taken away once the device was made, a rejected one and one that lacks a pipeline are written. `src/shaders.rs`'s unit tests hold the file's reads and writes: the bound, a link and a FIFO at the path, the file beside it, and a link whose target holds the bytes replaced |
| The reference and the command line | `src/reference.rs`'s unit tests: the clear colour refused at a pixel inside one triangle near another's edge, and accepted near an edge inside none; the records held to the placements slot for slot and bit for bit, a moved placement, an offset's zero written negative, two slots swapped, a live slot unwritten, one live that extract left free and a record short each refused. `src/run.rs`'s: step 4's drop waited for within its bound and left past it (`drop-unbounded`). `src/main.rs`'s: a flag given twice, and both modes, refused; the paced flags taken, each refused beside `--fixed`, and a time scale of zero refused; `--extra-present-passes` zero unless given, taken in both modes, and refused given twice or not a number; `--adapter` none unless given, taken in both modes, and refused given twice, empty or without its name; `--backend` the default unless given, with the default's cache, taken in both modes with its own cache unless one is named, and refused given twice, empty, unknown or without its name; `src/run.rs`'s: an empty `Options::adapter` refused with `InvalidData`, and `Backend::Metal` refused `Unsupported` off macOS and taken on it, each backend's shader extension and cache file its own. That a cache the other backend sealed starts the device's empty, with no error, is the backends': the suite's `cache_corrupt_truncated_or_foreign_starts_empty` on each, which opens a seal of another identity, and `lactose-rhi-metal`'s `a_cache_another_backend_sealed_is_rejected`, a seal of Vulkan's shape. That a name no adapter's contains ends the binary with `NotFound` and exit 1 is shown on the device by every `cargo xtask gpu --client`, whose run given an adapter no device has passes on that alone, and the device choice itself is `lactose-rhi-vulkan`'s. `src/stamps.rs`'s: each kind of stamp written as its line, a frame that drew named by what its present did, a subscriber set before `install_log` leaving the recorders absent, and, in the one test that sets the flag, nothing kept while it is unset or after the stamps are taken, and another thread's stamp kept while it is set. That a site costs nothing more than the flag's load while it is unset is by reading. `frame-pace` itself reads the file (`tools/xtask/src/pace.rs`'s unit tests). `--walk` taken over packs in both modes, and refused without them and given twice |
| Both layouts under synchronisation validation | The fault probe, `tools/xtask/fault-probe.py` (`tools/xtask/README.md`, "Fault probe"): a build of a patched copy (each present call sleeps 40 ms, every 13th makes no submit, every 97th draw is torn), paced for 20 s with the Khronos layer's core, synchronisation and thread-safety validation on the Vulkan backend and Metal's API and shader validation on the Metal backend and under MoltenVK. On the M1 on 14 December 2026, of 1,201 frames each: under KosmicKrisp, whose window device serves the present role from the graphics queue, 438 queued, 408 held and 346 busy, 33 calls that made no submit and 8 torn draws; under MoltenVK and on native Metal, whose window devices give the present role a queue of its own, 396 queued and 792 dropped, 30 calls that made no submit and 12 torn draws; no message and no line at `warn` or above in any (verification rows 230 and 254) |
| Criterion 1 | The binary's fixed-frame mode, 600 frames, on the M1 under MoltenVK and KosmicKrisp with the Khronos layer, and under MoltenVK with Metal API and Metal shader validation, each validator's canary in its own process, with no line at `warn` or above: the records the device's scatter wrote equal the placements extract handed the renderer, the scene's seven instances are live and each is surely drawn, and every pixel is as the reference rasterised from those placements says. Decision 5.1's four mutations each fail it at its first wrong pixel; the scatter writing nothing, or slots 0 and 1 each written with the other's row, at slot 0's record; a join suppressed at the live count; and a scene of six rows at an instance surely drawn nowhere, under both drivers. Under both the last frame has 1,044 pixels surely drawn, 195,304 surely clear and 260 within the margin of an edge. On native Metal (`--backend metal`), under Metal's API and shader validation together, each validator's canary heard in a process of its own, the same frame met it on 14 December 2026 with the same three counts, the same pixels surely drawn of each slot, no message and no line; with the client's shader extension fixed to `spirv` the Metal run is refused before its first frame, `Unsupported: a shader for SpirV: Metal takes MSL or a Metal library`. Run by hand under the GPU lock (`docs/verification.md`); the Windows laptop's run is owed |
| Criterion 1(c) of milestone 3 | The binary's fixed-frame mode over the cooked scene `reduced`, 600 frames, run by every `cargo xtask gpu --client` on each driver with its validators (`tools/xtask/README.md`, "GPU runs", step 7), and recorded by `cargo xtask measure scene-frame` ("Measurements"): the line the device holds of each of the 64 static quads is its block's, every pixel is as the reference of the G-buffer and the lighting says ("The fixed-frame mode"), and each quad is surely drawn. Met on the M1 on 22 December 2026 on native Metal, under Metal's API and shader validation, and under MoltenVK, under the Khronos layer beside them, and recorded under KosmicKrisp: the same three counts on each, 12,803 pixels surely drawn, 181,215 surely clear and 2,590 within the margin, and the same pixels surely drawn of each quad, 108 at the least, with no message and no line. On native Metal each of these fails it, beside a control that passes: the last instance left out of the cull, a corner of each mesh moved about a pixel, and the clears skipped, each at its first wrong pixel; the arrival writing no line, and two slots each written with the other's line, at slot 320, the first of the static ones; the region's admission suppressed, since the region is not on the device; and the client's renderer made with no G-buffer, whose first frame is torn. The reference takes the meshes, the materials, the instances' places and the camera from the run itself, so it holds none of them: a scene cooked otherwise is drawn as its own reference says, and the client passes on it. The scene's sources, its meshes and places among them, `tools/scene-gen`'s digests of `reduced` hold; that all of its 64 instances are drawn, and that the run mounted a pack and ran its frames, the command does (`measure::streamed_failures`). And the margin hides a small error of one quad: with a single quad moved up by a whole pixel, the frame passes for six of the 64 |
| Criterion 5(b) of milestone 3 | The binary's fixed-frame mode with `--walk`, 150 frames from the join on, run by every `cargo xtask gpu --client` on each driver with its validators (`tools/xtask/README.md`, "GPU runs", step 7): the pre-pass's vertices of all 256 walkers within `SkinVertex::apply`'s bound of the host's, as many of them drawn as the host's cull draws, with their clusters and triangles and room for them in every frame, and the image within `LIT_TOLERANCE` of its reference ("The walk's picture", with its figures). Met on the M1 on 22 December 2026 on native Metal and under MoltenVK and KosmicKrisp. Each of these fails it: the palettes of the frame before, a walker's range read at another's offset, the terrain left out of the reference, the walkers' reference at rest, a cull that leaves out 95 walkers the picture does not hold, one that counts a walker and writes none of its clusters or writes them twice, and room for the triangles of 162 walkers. No CI job runs the client on a GPU, so there is no figure of lavapipe's |
