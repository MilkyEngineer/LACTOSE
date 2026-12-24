# memory-m3 under kosmickrisp, apple-m1, 2026-12-24

What the client holds of host and device memory over milestone 3's streaming worlds, each in a process of its own, at 2560 by 1440 with no validator: `field-500k` around one player who crosses sixteen region borders, the walkers on their terrain, and `streaming` with a region that widens and is admitted again; by allocation tag, by asset kind, by renderer pool and by region, each time the driver is settled. Threshold: none: recorded, for milestone 3's budgets (its plan, section 4).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 4 |
| Commit | `40a579d76f66` |
| Profile | release |
| Command | `cargo xtask measure memory-m3 --out .../files`, which ran `LACTOSE_GPU_SHADERS=.../target/measure/shaders/shaders cargo nextest run --locked --cargo-profile release --package lactose-app-client --test memory --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=<test>)'` |
| Load average | 2.75 2.24 1.95 before, 2.52 2.23 1.96 after |
| Device | Apple M1, vendor 0x106b, device 0x0064 |
| Driver | KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89), driver version 26.2.99, `--driver kosmickrisp` |
| Vulkan | the device's API 1.4.363, the instance's 1.4.363 |
| Loader | the Vulkan SDK 1.4.363.1's |
| Validation | off: no layer loaded, as `vulkaninfo` under the same environment lists none; the loader's implicit and explicit layer paths an empty directory (`VK_IMPLICIT_LAYER_PATH`, `VK_LAYER_PATH`) and no loader settings file in reach; no Metal API or shader validation |
| Presentation | none: the run makes no surface and presents nothing, so it has no present mode and reads no display's refresh rate |
| Ring memory | type 0 of 1, DEVICE_LOCAL + HOST_VISIBLE + HOST_COHERENT + HOST_CACHED (0x000f): the first `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the buffer's own memory-type bits unreported |
| Environment | `DYLD_FALLBACK_LIBRARY_PATH=<sdk>/lib`, `VK_DRIVER_FILES=<sdk>/share/vulkan/icd.d/libkosmickrisp_icd.json`, `VK_IMPLICIT_LAYER_PATH=.../target/measure/no-layers`, `VK_LAYER_PATH=.../target/measure/no-layers`, `XDG_CONFIG_HOME=.../target/measure/no-layers`, `XDG_DATA_HOME=.../target/measure/no-layers`, `XDG_CONFIG_DIRS=.../target/measure/no-layers`, `XDG_DATA_DIRS=.../target/measure/no-layers`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1` |
| Machine's memory | 16 GiB |
| GPU's dedicated memory | none, unified |
| GPU's cores | 8 |
| Tests | `field_500k_streams_about_one_player`, `the_walkers_cross_their_terrain`, `a_migrant_widens_a_region_of_streaming`, one at a time, in this order |
| Budgets | each world runs under milestone 3's numbers (D194), and nothing was refused in any, which is asserted. `<figure>.budget` is the number a figure is read against and is asserted against none; `regions.entered_a_step.budget` is what the driver holds a step to. The share of a tag is compared where a load starts, so a peak between two readings may pass it |
| Worlds | three sections, each of a process that held its world alone. No process held the three together, so a sum of the sections is an accounting and no reading. `field-500k` has no terrain under it |
| Readings | an array has one entry a reading, in the order of `<world>.readings`; each reading is taken once the driver is settled, with no load in flight and nothing due. The first is of the driver built, before it holds anything and before a frame, where a figure of the scene's is `null` |
| Tags | `tag.*`, the allocator's bytes by `AllocTag`. The engine sets `Task`, `Io` and `Asset` alone (`tags.set_by_nothing` names the rest); whatever else is allocated is `Untagged`, the test's own observers among it. `quotient` is a tag's bytes less those of the first reading, over the regions loaded and one more, rounded up. A `peak_bytes` is the most any sample of one thread saw, `sampler.*` the gaps between two: a peak shorter than a gap can be missed. A peak between two readings has no quotient; `peak_regions` counts the regions the world had loaded then, not those whose assets the store was reading |
| Assets | `asset.at_tag_peak.<kind>.*`: the assets the store had published at `Asset`'s peak, by kind, in the cooked world's bytes. `charged_beside_them` is what the store charged at that sample beyond them: in flight, for the most part. At every reading the cooked world's sum over the regions loaded equals the store's own count. `loader.<kind>.*` is each kind's calls in this run, its longest and the cooked bytes that one was given; the baseline's loader is the store's own and is not timed here (`region-cycle` times it) |
| Kinds | `kind.<kind>.*`: the heap of the kind's loader on the largest asset of its kind in the world, on one thread with nothing beside it, in the process that started the measured one: the most bytes during the call and those held after it, each beside the cooked bytes it was given, which neither counts |
| Device | `device_set.*` is what one device's set takes by its descriptions, whatever is loaded; `graph.memoryless_images` counts the graph's transients that take no memory. A pool's peak is of its use, which for `StaticSlots` is a count and not the highest slot. Nothing of any other pool is given back while a region is held, so its peak is its whole figure. The capacities are the client's ceiling, the budget of them, and the packs' own set of the client is under it |
| Highest slot | `static_slots.highest` is the highest static slot a region's run ended at, at each reading, for the one order these regions arrived in. A test of the renderer's walks the same borders in 10,000 orders and reaches 165,909 at most, the most of the orders drawn and no bound: 50,000 reach 169,597 |
| Footprint | the system tool's two figures of the measured process, on native Metal alone; elsewhere the figure says why it is not read. It counts what the allocator does not see: zstd's windows, the driver's host memory, stacks and the image. It stands beside `tags.sum.*` and `device_set.sum`, and nothing is subtracted |
| Not here | a let-go region's kept records, which a session keeps decoded: `region-cycle` reads the bytes of their encoded section, which are fewer (`regions.let_go` counts the regions that keep some); a save's stored sections, since no measurement loads a save; and the sets of lost devices, of which a client can keep up to three more. No budget bounds any of them |

## Figures

| Figure | Value |
|---|---|
| `field-500k.pack_bytes` | 28014761 |
| `field-500k.cook_s` | 0.7 |
| `task_role` | TASK_FOREGROUND_APPLICATION (set returned 0, get returned 0), user-interactive priority 47 |
| `frame_workers` | 4 |
| `device.backend` | vulkan |
| `device.adapter` | Apple M1 |
| `device.driver` | KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89) |
| `device.coherent_host_memory` | true |
| `field-500k.scene` | SceneDesc { static_instances: 450000, mesh_records: 1024, clusters: 16384, vertices: 1048576, index_bytes: 4194304, skin_vertices: 131072, materials: 256, textures: 2, texture_bytes: 8, entries: 131072, triangles: [524288, 524288, 524288, 524288, 1835008, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], skinned_vertices: 1245184, palette_bones: 16384, arrival_bytes: 6291456, texture_lanes: 1, heap: HeapLayout { caller: 2, transients: 0 }, shaders: None } |
| `field-500k.scene.dynamic_instances` | 50064 |
| `field-500k.scene.lights` | 256 |
| `field-500k.camera.pivot` | [0, 0, 0] |
| `field-500k.camera.distance` | 14 |
| `field-500k.camera.extent` | 2560 x 1440 |
| `field-500k.readings` | ["built", "one region", "ring full", "(-1, -2)", "(0, -2)", "(1, -2)", "(2, -2)", "(2, -1)", "(2, 0)", "(2, 1)", "(2, 2)", "(1, 2)", "(0, 2)", "(-1, 2)", "(-2, 2)", "(-2, 1)", "(-2, 0)", "(-2, -1)", "(-2, -2)", "end"] |
| `field-500k.regions.loaded` | [0, 1, 25, 30, 30, 30, 30, 35, 34, 33, 32, 36, 35, 34, 33, 36, 35, 34, 33, 33] |
| `field-500k.regions.let_go` | [0, 0, 0, 0, 5, 10, 15, 15, 21, 27, 33, 33, 38, 43, 48, 45, 46, 47, 48, 48] |
| `field-500k.regions.resident_peak` | [0, 1, 25, 30, 35, 35, 35, 35, 40, 40, 40, 40, 41, 41, 41, 41, 41, 41, 41, 41] |
| `field-500k.regions.resident_peak.budget` | 64 |
| `field-500k.regions.entered_a_step.budget` | 1 |
| `field-500k.regions.most_loaded` | 36 |
| `field-500k.regions.ever_loaded` | 81 |
| `field-500k.admissions` | 102 |
| `field-500k.admissions.of_a_region_held_before` | 21 |
| `field-500k.releases` | 69 |
| `field-500k.frames` | 433 |
| `field-500k.collision.bound` | [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] |
| `field-500k.collision.largest_cooked_bytes` | [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] |
| `field-500k.collision.largest_cooked_bytes.budget` | 1048576 |
| `field-500k.tag.Untagged.bytes` | [8402326, 9066610, 14574132, 15166957, 15965653, 16121716, 16162683, 17481146, 17404185, 17358007, 17305581, 17698035, 17684041, 17611783, 17526974, 17817453, 17729164, 17664955, 17583139, 17586035] |
| `field-500k.tag.Untagged.quotient` | [null, 332142, 237378, 218214, 243979, 249013, 250335, 252190, 257196, 263403, 269796, 251236, 257826, 263128, 268372, 254463, 259079, 264647, 270024, 270110] |
| `field-500k.tag.Untagged.greatest_quotient` | 332142 |
| `field-500k.tag.Untagged.greatest_quotient.budget` | none |
| `field-500k.tag.Untagged.peak_bytes` | 18431625 |
| `field-500k.tag.Untagged.peak_regions` | 36 |
| `field-500k.tag.Task.bytes` | [42600, 43844, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788] |
| `field-500k.tag.Task.quotient` | [null, 622, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] |
| `field-500k.tag.Task.greatest_quotient` | 622 |
| `field-500k.tag.Task.greatest_quotient.budget` | none |
| `field-500k.tag.Task.peak_bytes` | 123268 |
| `field-500k.tag.Task.peak_regions` | 0 |
| `field-500k.tag.Asset.bytes` | [117312, 5012684, 10767572, 11971704, 11968504, 11969064, 11969440, 13164644, 12924704, 12691556, 12445672, 13400936, 13161092, 12922528, 12685508, 13403128, 13162916, 12922344, 12684460, 12684460] |
| `field-500k.tag.Asset.quotient` | [null, 2447686, 409626, 382400, 382297, 382315, 382327, 362426, 365926, 369831, 373587, 359017, 362328, 365864, 369653, 359077, 362378, 365859, 369622, 369622] |
| `field-500k.tag.Asset.greatest_quotient` | 2447686 |
| `field-500k.tag.Asset.greatest_quotient.budget` | 8388608 |
| `field-500k.tag.Asset.peak_bytes` | 13406168 |
| `field-500k.tag.Asset.peak_regions` | 33 |
| `field-500k.tag.Io.bytes` | [192, 192, 192, 192, 192, 192, 192, 192, 192, 192, 2720, 192, 192, 192, 192, 192, 192, 192, 192, 192] |
| `field-500k.tag.Io.quotient` | [null, 0, 0, 0, 0, 0, 0, 0, 0, 0, 77, 0, 0, 0, 0, 0, 0, 0, 0, 0] |
| `field-500k.tag.Io.greatest_quotient` | 77 |
| `field-500k.tag.Io.greatest_quotient.budget` | none |
| `field-500k.tag.Io.peak_bytes` | 3551760 |
| `field-500k.tag.Io.peak_regions` | 1 |
| `field-500k.tags.set_by_nothing` | ["Ecs", "Sim", "Physics", "Anim", "Net", "Persist", "Render", "Presentation", "Audio", "Ui", "Game", "Tools"] |
| `field-500k.tags.sum.peak_bytes` | 31875557 |
| `field-500k.tags.sum.peak_regions` | 36 |
| `field-500k.tags.sum.at_peak.Untagged` | 18431625 |
| `field-500k.tags.sum.at_peak.Task` | 40612 |
| `field-500k.tags.sum.at_peak.Asset` | 13403128 |
| `field-500k.tags.sum.at_peak.Io` | 192 |
| `field-500k.sampler.samples` | 24494 |
| `field-500k.sampler.mean_gap_us` | 315.1 |
| `field-500k.sampler.longest_gap_us` | 1913.0 |
| `field-500k.asset.resident_bytes` | [4628, 2753670, 7736238, 8774384, 8775200, 8775080, 8775632, 9812266, 9604656, 9398270, 9189796, 10020404, 9812722, 9605400, 9397070, 10019540, 9813010, 9605280, 9397046, 9397046] |
| `field-500k.asset.charged_peak` | 10080480 |
| `field-500k.asset.charged_peak.budget` | 100663296 |
| `field-500k.asset.in_flight_peak` | 4258992 |
| `field-500k.asset.in_flight_peak.budget` | 16777216 |
| `field-500k.asset.in_flight_bytes` | [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] |
| `field-500k.asset.cancelled` | 0 |
| `field-500k.asset.at_tag_peak.charged_bytes` | 10019540 |
| `field-500k.asset.at_tag_peak.in_flight_bytes` | 0 |
| `field-500k.loader.region_layout.calls` | 1 |
| `field-500k.loader.region_layout.longest_us` | 19.5 |
| `field-500k.loader.region_layout.longest_bytes` | 4628 |
| `field-500k.loader.render::material.calls` | 64 |
| `field-500k.loader.render::material.longest_us` | 4.8 |
| `field-500k.loader.render::material.longest_bytes` | 108 |
| `field-500k.loader.render::mesh.calls` | 64 |
| `field-500k.loader.render::mesh.longest_us` | 102.4 |
| `field-500k.loader.render::mesh.longest_bytes` | 39600 |
| `field-500k.loader.render::static_block.calls` | 102 |
| `field-500k.loader.render::static_block.longest_us` | 961.4 |
| `field-500k.loader.render::static_block.longest_bytes` | 177164 |
| `field-500k.pool.DynamicSlots.capacity` | 50064 |
| `field-500k.pool.DynamicSlots.peak` | 14743 |
| `field-500k.pool.StaticSlots.capacity` | 450000 |
| `field-500k.pool.StaticSlots.peak` | 132714 |
| `field-500k.pool.MeshRecords.capacity` | 1024 |
| `field-500k.pool.MeshRecords.peak` | 448 |
| `field-500k.pool.Clusters.capacity` | 16384 |
| `field-500k.pool.Clusters.peak` | 1216 |
| `field-500k.pool.Vertices.capacity` | 1048576 |
| `field-500k.pool.Vertices.peak` | 71552 |
| `field-500k.pool.IndexBytes.capacity` | 4194304 |
| `field-500k.pool.IndexBytes.peak` | 224256 |
| `field-500k.pool.SkinVertices.capacity` | 131072 |
| `field-500k.pool.SkinVertices.peak` | 0 |
| `field-500k.pool.Materials.capacity` | 256 |
| `field-500k.pool.Materials.peak` | 64 |
| `field-500k.pool.Textures.capacity` | 2 |
| `field-500k.pool.Textures.peak` | 2 |
| `field-500k.pool.TextureBytes.capacity` | 8 |
| `field-500k.pool.TextureBytes.peak` | 8 |
| `field-500k.pool.Samplers.capacity` | 32 |
| `field-500k.pool.Samplers.peak` | 1 |
| `field-500k.pool.Entries.capacity` | 131072 |
| `field-500k.pool.Entries.peak` | 57542 |
| `field-500k.pool.SkinnedVertices.capacity` | 1245184 |
| `field-500k.pool.SkinnedVertices.peak` | 0 |
| `field-500k.pool.PaletteBones.capacity` | 16384 |
| `field-500k.pool.PaletteBones.peak` | 0 |
| `field-500k.pool.ArrivalBytes.capacity` | 6291456 |
| `field-500k.pool.ArrivalBytes.peak` | 2908928 |
| `field-500k.pool.Lights.capacity` | 256 |
| `field-500k.pool.Lights.peak` | 0 |
| `field-500k.pool.DynamicSlots.used` | [null, 410, 10239, 12286, 12290, 12287, 12288, 14328, 13927, 13519, 13106, 14743, 14331, 13920, 13517, 14743, 14339, 13929, 13518, 13518] |
| `field-500k.pool.StaticSlots.used` | [null, 3688, 92155, 110589, 110600, 110602, 110612, 129025, 125326, 121663, 117964, 132714, 129030, 125352, 121641, 132696, 129024, 125336, 121639, 121639] |
| `field-500k.pool.Textures.used` | [null, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2] |
| `field-500k.pool.TextureBytes.used` | [null, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8] |
| `field-500k.static_slots.highest` | [null, 3688, 92155, 110589, 114282, 117967, 121653, 140066, 140066, 140066, 140066, 143755, 147444, 147444, 147444, 147444, 151137, 151137, 151137, 151137] |
| `field-500k.compacted.Pipeline(0).capacity` | 524288 |
| `field-500k.compacted.Pipeline(0).peak` | 240160 |
| `field-500k.compacted.Pipeline(1).capacity` | 524288 |
| `field-500k.compacted.Pipeline(1).peak` | 243216 |
| `field-500k.compacted.Pipeline(2).capacity` | 524288 |
| `field-500k.compacted.Pipeline(2).peak` | 248448 |
| `field-500k.compacted.Pipeline(3).capacity` | 524288 |
| `field-500k.compacted.Pipeline(3).peak` | 243664 |
| `field-500k.compacted.Pipeline(4).capacity` | 1835008 |
| `field-500k.compacted.Pipeline(4).peak` | 0 |
| `field-500k.terrain.Tiles.capacity` | 64 |
| `field-500k.terrain.Tiles.peak` | 0 |
| `field-500k.terrain.Table.capacity` | 64 |
| `field-500k.terrain.Table.peak` | 0 |
| `field-500k.terrain.Staging.capacity` | 4 |
| `field-500k.terrain.Staging.peak` | 0 |
| `field-500k.terrain.tiles.used` | 0 |
| `field-500k.device_set.renderer.device_bytes` | 180141168 |
| `field-500k.device_set.renderer.upload_bytes` | 27406320 |
| `field-500k.device_set.renderer.readback_bytes` | 288 |
| `field-500k.device_set.renderer.image_bytes` | 65484 |
| `field-500k.device_set.terrain.device_bytes` | 4261120 |
| `field-500k.device_set.terrain.upload_bytes` | 267344 |
| `field-500k.device_set.graph.block_bytes` | 241696768 |
| `field-500k.device_set.graph.image_bytes` | 0 |
| `field-500k.device_set.client.image_bytes` | 29491200 |
| `field-500k.device_set.graph.blocks` | 2 |
| `field-500k.device_set.client.images` | 2 |
| `field-500k.device_set.graph.memoryless_images` | 0 |
| `field-500k.device_set.sum` | 483329692 |
| `field-500k.measured_process_s` | 7.8 |
| `field-500k.footprint` | not read: the system's tool starts its child without the variables the Vulkan loader is found by |
| `field-500k.asset.at_tag_peak.region_baseline.assets` | 36 |
| `field-500k.asset.at_tag_peak.region_baseline.cooked_bytes` | 1085328 |
| `field-500k.asset.at_tag_peak.region_layout.assets` | 1 |
| `field-500k.asset.at_tag_peak.region_layout.cooked_bytes` | 4628 |
| `field-500k.asset.at_tag_peak.render::material.assets` | 64 |
| `field-500k.asset.at_tag_peak.render::material.cooked_bytes` | 6912 |
| `field-500k.asset.at_tag_peak.render::mesh.assets` | 64 |
| `field-500k.asset.at_tag_peak.render::mesh.cooked_bytes` | 2534400 |
| `field-500k.asset.at_tag_peak.render::static_block.assets` | 36 |
| `field-500k.asset.at_tag_peak.render::static_block.cooked_bytes` | 6388272 |
| `field-500k.asset.at_tag_peak.cooked_bytes` | 10019540 |
| `field-500k.asset.at_tag_peak.charged_beside_them` | 0 |
| `field-500k.kind.region_baseline.cooked_bytes` | 30542 |
| `field-500k.kind.region_baseline.held_bytes` | 38852 |
| `field-500k.kind.region_baseline.most_bytes` | 38852 |
| `field-500k.kind.region_baseline.held_factor` | 1.27 |
| `field-500k.kind.region_baseline.most_factor` | 1.27 |
| `field-500k.kind.region_baseline.calls` | 20532 |
| `field-500k.kind.region_layout.cooked_bytes` | 4628 |
| `field-500k.kind.region_layout.held_bytes` | 4656 |
| `field-500k.kind.region_layout.most_bytes` | 8736 |
| `field-500k.kind.region_layout.held_factor` | 1.01 |
| `field-500k.kind.region_layout.most_factor` | 1.89 |
| `field-500k.kind.region_layout.calls` | 37974 |
| `field-500k.kind.render::material.cooked_bytes` | 108 |
| `field-500k.kind.render::material.held_bytes` | 136 |
| `field-500k.kind.render::material.most_bytes` | 136 |
| `field-500k.kind.render::material.held_factor` | 1.26 |
| `field-500k.kind.render::material.most_factor` | 1.26 |
| `field-500k.kind.render::material.calls` | 1226801 |
| `field-500k.kind.render::mesh.cooked_bytes` | 39600 |
| `field-500k.kind.render::mesh.held_bytes` | 69712 |
| `field-500k.kind.render::mesh.most_bytes` | 69712 |
| `field-500k.kind.render::mesh.held_factor` | 1.76 |
| `field-500k.kind.render::mesh.most_factor` | 1.76 |
| `field-500k.kind.render::mesh.calls` | 10521 |
| `field-500k.kind.render::static_block.cooked_bytes` | 178172 |
| `field-500k.kind.render::static_block.held_bytes` | 197184 |
| `field-500k.kind.render::static_block.most_bytes` | 197632 |
| `field-500k.kind.render::static_block.held_factor` | 1.11 |
| `field-500k.kind.render::static_block.most_factor` | 1.11 |
| `field-500k.kind.render::static_block.calls` | 1456 |
| `walkers.pack_bytes` | 14220164 |
| `walkers.cook_s` | 2.6 |
| `walkers.scene` | SceneDesc { static_instances: 450000, mesh_records: 1024, clusters: 16384, vertices: 1048576, index_bytes: 4194304, skin_vertices: 131072, materials: 256, textures: 2, texture_bytes: 8, entries: 131072, triangles: [524288, 524288, 524288, 524288, 1835008, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], skinned_vertices: 1245184, palette_bones: 16384, arrival_bytes: 6291456, texture_lanes: 1, heap: HeapLayout { caller: 2, transients: 0 }, shaders: None } |
| `walkers.scene.dynamic_instances` | 50064 |
| `walkers.scene.lights` | 256 |
| `walkers.camera.pivot` | [64.0, 12.0, 64.0] |
| `walkers.camera.distance` | 48 |
| `walkers.camera.extent` | 2560 x 1440 |
| `walkers.event.walkers` | 256 |
| `walkers.readings` | ["built", "one region", "all sixteen", "end"] |
| `walkers.regions.loaded` | [0, 1, 16, 16] |
| `walkers.regions.let_go` | [0, 0, 0, 0] |
| `walkers.regions.resident_peak` | [0, 1, 16, 16] |
| `walkers.regions.resident_peak.budget` | 64 |
| `walkers.regions.entered_a_step.budget` | 1 |
| `walkers.regions.most_loaded` | 16 |
| `walkers.regions.ever_loaded` | 16 |
| `walkers.admissions` | 16 |
| `walkers.admissions.of_a_region_held_before` | 0 |
| `walkers.releases` | 0 |
| `walkers.frames` | 405 |
| `walkers.collision.bound` | [0, 1, 16, 16] |
| `walkers.collision.largest_cooked_bytes` | [0, 792640, 792640, 792640] |
| `walkers.collision.largest_cooked_bytes.budget` | 1048576 |
| `walkers.tag.Untagged.bytes` | [8371293, 8722978, 12860602, 12935949] |
| `walkers.tag.Untagged.quotient` | [null, 175843, 264077, 268510] |
| `walkers.tag.Untagged.greatest_quotient` | 268510 |
| `walkers.tag.Untagged.greatest_quotient.budget` | none |
| `walkers.tag.Untagged.peak_bytes` | 14523674 |
| `walkers.tag.Untagged.peak_regions` | 16 |
| `walkers.tag.Task.bytes` | [42700, 40372, 33988, 33988] |
| `walkers.tag.Task.quotient` | [null, 0, 0, 0] |
| `walkers.tag.Task.greatest_quotient` | 0 |
| `walkers.tag.Task.greatest_quotient.budget` | none |
| `walkers.tag.Task.peak_bytes` | 67364 |
| `walkers.tag.Task.peak_regions` | 1 |
| `walkers.tag.Asset.bytes` | [263440, 6525732, 94212208, 94212208] |
| `walkers.tag.Asset.quotient` | [null, 3131146, 5526399, 5526399] |
| `walkers.tag.Asset.greatest_quotient` | 5526399 |
| `walkers.tag.Asset.greatest_quotient.budget` | 8388608 |
| `walkers.tag.Asset.peak_bytes` | 119372112 |
| `walkers.tag.Asset.peak_regions` | 1 |
| `walkers.tag.Io.bytes` | [272, 272, 272, 272] |
| `walkers.tag.Io.quotient` | [null, 0, 0, 0] |
| `walkers.tag.Io.greatest_quotient` | 0 |
| `walkers.tag.Io.greatest_quotient.budget` | none |
| `walkers.tag.Io.peak_bytes` | 12291964 |
| `walkers.tag.Io.peak_regions` | 1 |
| `walkers.tags.set_by_nothing` | ["Ecs", "Sim", "Physics", "Anim", "Net", "Persist", "Render", "Presentation", "Audio", "Ui", "Game", "Tools"] |
| `walkers.tags.sum.peak_bytes` | 134356914 |
| `walkers.tags.sum.peak_regions` | 2 |
| `walkers.tags.sum.at_peak.Untagged` | 12568910 |
| `walkers.tags.sum.at_peak.Task` | 37700 |
| `walkers.tags.sum.at_peak.Asset` | 119372112 |
| `walkers.tags.sum.at_peak.Io` | 2378192 |
| `walkers.sampler.samples` | 22823 |
| `walkers.sampler.mean_gap_us` | 317.3 |
| `walkers.sampler.longest_gap_us` | 678.1 |
| `walkers.asset.resident_bytes` | [249307, 1380268, 14269588, 14269588] |
| `walkers.asset.charged_peak` | 14269588 |
| `walkers.asset.charged_peak.budget` | 100663296 |
| `walkers.asset.in_flight_peak` | 12888480 |
| `walkers.asset.in_flight_peak.budget` | 16777216 |
| `walkers.asset.in_flight_bytes` | [0, 0, 0, 0] |
| `walkers.asset.cancelled` | 0 |
| `walkers.asset.at_tag_peak.charged_bytes` | 14269588 |
| `walkers.asset.at_tag_peak.in_flight_bytes` | 2377920 |
| `walkers.loader.anim::clip.calls` | 3 |
| `walkers.loader.anim::clip.longest_us` | 21.8 |
| `walkers.loader.anim::clip.longest_bytes` | 23558 |
| `walkers.loader.anim::skeleton.calls` | 1 |
| `walkers.loader.anim::skeleton.longest_us` | 3.5 |
| `walkers.loader.anim::skeleton.longest_bytes` | 485 |
| `walkers.loader.anim::state_machine.calls` | 1 |
| `walkers.loader.anim::state_machine.longest_us` | 13.5 |
| `walkers.loader.anim::state_machine.longest_bytes` | 162 |
| `walkers.loader.physics::collision_mesh.calls` | 16 |
| `walkers.loader.physics::collision_mesh.longest_us` | 23075.0 |
| `walkers.loader.physics::collision_mesh.longest_bytes` | 792640 |
| `walkers.loader.presentation::render_clip.calls` | 3 |
| `walkers.loader.presentation::render_clip.longest_us` | 54.8 |
| `walkers.loader.presentation::render_clip.longest_bytes` | 107541 |
| `walkers.loader.presentation::render_skeleton.calls` | 1 |
| `walkers.loader.presentation::render_skeleton.longest_us` | 8.0 |
| `walkers.loader.presentation::render_skeleton.longest_bytes` | 5000 |
| `walkers.loader.region_layout.calls` | 1 |
| `walkers.loader.region_layout.longest_us` | 6.1 |
| `walkers.loader.region_layout.longest_bytes` | 532 |
| `walkers.loader.render::material.calls` | 1 |
| `walkers.loader.render::material.longest_us` | 12.0 |
| `walkers.loader.render::material.longest_bytes` | 108 |
| `walkers.loader.render::mesh.calls` | 1 |
| `walkers.loader.render::mesh.longest_us` | 164.4 |
| `walkers.loader.render::mesh.longest_bytes` | 217468 |
| `walkers.loader.render::static_block.calls` | 16 |
| `walkers.loader.render::static_block.longest_us` | 14.5 |
| `walkers.loader.render::static_block.longest_bytes` | 12 |
| `walkers.loader.terrain::height_tile.calls` | 16 |
| `walkers.loader.terrain::height_tile.longest_us` | 116.0 |
| `walkers.loader.terrain::height_tile.longest_bytes` | 66580 |
| `walkers.pool.DynamicSlots.capacity` | 50064 |
| `walkers.pool.DynamicSlots.peak` | 256 |
| `walkers.pool.StaticSlots.capacity` | 450000 |
| `walkers.pool.StaticSlots.peak` | 0 |
| `walkers.pool.MeshRecords.capacity` | 1024 |
| `walkers.pool.MeshRecords.peak` | 3 |
| `walkers.pool.Clusters.capacity` | 16384 |
| `walkers.pool.Clusters.peak` | 112 |
| `walkers.pool.Vertices.capacity` | 1048576 |
| `walkers.pool.Vertices.peak` | 4864 |
| `walkers.pool.IndexBytes.capacity` | 4194304 |
| `walkers.pool.IndexBytes.peak` | 21504 |
| `walkers.pool.SkinVertices.capacity` | 131072 |
| `walkers.pool.SkinVertices.peak` | 4864 |
| `walkers.pool.Materials.capacity` | 256 |
| `walkers.pool.Materials.peak` | 1 |
| `walkers.pool.Textures.capacity` | 2 |
| `walkers.pool.Textures.peak` | 2 |
| `walkers.pool.TextureBytes.capacity` | 8 |
| `walkers.pool.TextureBytes.peak` | 8 |
| `walkers.pool.Samplers.capacity` | 32 |
| `walkers.pool.Samplers.peak` | 1 |
| `walkers.pool.Entries.capacity` | 131072 |
| `walkers.pool.Entries.peak` | 20608 |
| `walkers.pool.SkinnedVertices.capacity` | 1245184 |
| `walkers.pool.SkinnedVertices.peak` | 1245184 |
| `walkers.pool.PaletteBones.capacity` | 16384 |
| `walkers.pool.PaletteBones.peak` | 16384 |
| `walkers.pool.ArrivalBytes.capacity` | 6291456 |
| `walkers.pool.ArrivalBytes.peak` | 218872 |
| `walkers.pool.Lights.capacity` | 256 |
| `walkers.pool.Lights.peak` | 16 |
| `walkers.pool.DynamicSlots.used` | [null, 0, 256, 256] |
| `walkers.pool.StaticSlots.used` | [null, 0, 0, 0] |
| `walkers.pool.Textures.used` | [null, 2, 2, 2] |
| `walkers.pool.TextureBytes.used` | [null, 8, 8, 8] |
| `walkers.static_slots.highest` | [null, 0, 0, 0] |
| `walkers.compacted.Pipeline(0).capacity` | 524288 |
| `walkers.compacted.Pipeline(0).peak` | 0 |
| `walkers.compacted.Pipeline(1).capacity` | 524288 |
| `walkers.compacted.Pipeline(1).peak` | 0 |
| `walkers.compacted.Pipeline(2).capacity` | 524288 |
| `walkers.compacted.Pipeline(2).peak` | 0 |
| `walkers.compacted.Pipeline(3).capacity` | 524288 |
| `walkers.compacted.Pipeline(3).peak` | 0 |
| `walkers.compacted.Pipeline(4).capacity` | 1835008 |
| `walkers.compacted.Pipeline(4).peak` | 1318912 |
| `walkers.terrain.Tiles.capacity` | 64 |
| `walkers.terrain.Tiles.peak` | 16 |
| `walkers.terrain.Table.capacity` | 64 |
| `walkers.terrain.Table.peak` | 16 |
| `walkers.terrain.Staging.capacity` | 4 |
| `walkers.terrain.Staging.peak` | 2 |
| `walkers.terrain.tiles.used` | 16 |
| `walkers.device_set.renderer.device_bytes` | 180141168 |
| `walkers.device_set.renderer.upload_bytes` | 27406320 |
| `walkers.device_set.renderer.readback_bytes` | 288 |
| `walkers.device_set.renderer.image_bytes` | 65484 |
| `walkers.device_set.terrain.device_bytes` | 4261120 |
| `walkers.device_set.terrain.upload_bytes` | 267344 |
| `walkers.device_set.graph.block_bytes` | 241696768 |
| `walkers.device_set.graph.image_bytes` | 0 |
| `walkers.device_set.client.image_bytes` | 29491200 |
| `walkers.device_set.graph.blocks` | 2 |
| `walkers.device_set.client.images` | 2 |
| `walkers.device_set.graph.memoryless_images` | 0 |
| `walkers.device_set.sum` | 483329692 |
| `walkers.measured_process_s` | 7.3 |
| `walkers.footprint` | not read: the system's tool starts its child without the variables the Vulkan loader is found by |
| `walkers.asset.at_tag_peak.anim::clip.assets` | 3 |
| `walkers.asset.at_tag_peak.anim::clip.cooked_bytes` | 53426 |
| `walkers.asset.at_tag_peak.anim::skeleton.assets` | 1 |
| `walkers.asset.at_tag_peak.anim::skeleton.cooked_bytes` | 485 |
| `walkers.asset.at_tag_peak.anim::state_machine.assets` | 1 |
| `walkers.asset.at_tag_peak.anim::state_machine.cooked_bytes` | 162 |
| `walkers.asset.at_tag_peak.physics::collision_mesh.assets` | 13 |
| `walkers.asset.at_tag_peak.physics::collision_mesh.cooked_bytes` | 10304320 |
| `walkers.asset.at_tag_peak.presentation::render_clip.assets` | 3 |
| `walkers.asset.at_tag_peak.presentation::render_clip.cooked_bytes` | 243775 |
| `walkers.asset.at_tag_peak.presentation::render_skeleton.assets` | 1 |
| `walkers.asset.at_tag_peak.presentation::render_skeleton.cooked_bytes` | 5000 |
| `walkers.asset.at_tag_peak.region_baseline.assets` | 16 |
| `walkers.asset.at_tag_peak.region_baseline.cooked_bytes` | 920 |
| `walkers.asset.at_tag_peak.region_layout.assets` | 1 |
| `walkers.asset.at_tag_peak.region_layout.cooked_bytes` | 532 |
| `walkers.asset.at_tag_peak.render::material.assets` | 1 |
| `walkers.asset.at_tag_peak.render::material.cooked_bytes` | 108 |
| `walkers.asset.at_tag_peak.render::mesh.assets` | 1 |
| `walkers.asset.at_tag_peak.render::mesh.cooked_bytes` | 217468 |
| `walkers.asset.at_tag_peak.render::static_block.assets` | 16 |
| `walkers.asset.at_tag_peak.render::static_block.cooked_bytes` | 192 |
| `walkers.asset.at_tag_peak.terrain::height_tile.assets` | 16 |
| `walkers.asset.at_tag_peak.terrain::height_tile.cooked_bytes` | 1065280 |
| `walkers.asset.at_tag_peak.cooked_bytes` | 11891668 |
| `walkers.asset.at_tag_peak.charged_beside_them` | 2377920 |
| `walkers.kind.anim::clip.cooked_bytes` | 23558 |
| `walkers.kind.anim::clip.held_bytes` | 23632 |
| `walkers.kind.anim::clip.most_bytes` | 23632 |
| `walkers.kind.anim::clip.held_factor` | 1.00 |
| `walkers.kind.anim::clip.most_factor` | 1.00 |
| `walkers.kind.anim::clip.calls` | 21115 |
| `walkers.kind.anim::skeleton.cooked_bytes` | 485 |
| `walkers.kind.anim::skeleton.held_bytes` | 2584 |
| `walkers.kind.anim::skeleton.most_bytes` | 2584 |
| `walkers.kind.anim::skeleton.held_factor` | 5.33 |
| `walkers.kind.anim::skeleton.most_factor` | 5.33 |
| `walkers.kind.anim::skeleton.calls` | 357887 |
| `walkers.kind.anim::state_machine.cooked_bytes` | 162 |
| `walkers.kind.anim::state_machine.held_bytes` | 392 |
| `walkers.kind.anim::state_machine.most_bytes` | 392 |
| `walkers.kind.anim::state_machine.held_factor` | 2.42 |
| `walkers.kind.anim::state_machine.most_factor` | 2.42 |
| `walkers.kind.anim::state_machine.calls` | 378433 |
| `walkers.kind.physics::collision_mesh.cooked_bytes` | 792640 |
| `walkers.kind.physics::collision_mesh.held_bytes` | 5773688 |
| `walkers.kind.physics::collision_mesh.most_bytes` | 14162232 |
| `walkers.kind.physics::collision_mesh.held_factor` | 7.28 |
| `walkers.kind.physics::collision_mesh.most_factor` | 17.87 |
| `walkers.kind.physics::collision_mesh.calls` | 23 |
| `walkers.kind.presentation::render_clip.cooked_bytes` | 107541 |
| `walkers.kind.presentation::render_clip.held_bytes` | 107584 |
| `walkers.kind.presentation::render_clip.most_bytes` | 107584 |
| `walkers.kind.presentation::render_clip.held_factor` | 1.00 |
| `walkers.kind.presentation::render_clip.most_factor` | 1.00 |
| `walkers.kind.presentation::render_clip.calls` | 4387 |
| `walkers.kind.presentation::render_skeleton.cooked_bytes` | 5000 |
| `walkers.kind.presentation::render_skeleton.held_bytes` | 5160 |
| `walkers.kind.presentation::render_skeleton.most_bytes` | 11264 |
| `walkers.kind.presentation::render_skeleton.held_factor` | 1.03 |
| `walkers.kind.presentation::render_skeleton.most_factor` | 2.25 |
| `walkers.kind.presentation::render_skeleton.calls` | 52681 |
| `walkers.kind.region_baseline.cooked_bytes` | 80 |
| `walkers.kind.region_baseline.held_bytes` | 376 |
| `walkers.kind.region_baseline.most_bytes` | 376 |
| `walkers.kind.region_baseline.held_factor` | 4.70 |
| `walkers.kind.region_baseline.most_factor` | 4.70 |
| `walkers.kind.region_baseline.calls` | 599384 |
| `walkers.kind.region_layout.cooked_bytes` | 532 |
| `walkers.kind.region_layout.held_bytes` | 560 |
| `walkers.kind.region_layout.most_bytes` | 1184 |
| `walkers.kind.region_layout.held_factor` | 1.05 |
| `walkers.kind.region_layout.most_factor` | 2.23 |
| `walkers.kind.region_layout.calls` | 302942 |
| `walkers.kind.render::material.cooked_bytes` | 108 |
| `walkers.kind.render::material.held_bytes` | 136 |
| `walkers.kind.render::material.most_bytes` | 136 |
| `walkers.kind.render::material.held_factor` | 1.26 |
| `walkers.kind.render::material.most_factor` | 1.26 |
| `walkers.kind.render::material.calls` | 1232021 |
| `walkers.kind.render::mesh.cooked_bytes` | 217468 |
| `walkers.kind.render::mesh.held_bytes` | 351008 |
| `walkers.kind.render::mesh.most_bytes` | 351008 |
| `walkers.kind.render::mesh.held_factor` | 1.61 |
| `walkers.kind.render::mesh.most_factor` | 1.61 |
| `walkers.kind.render::mesh.calls` | 1605 |
| `walkers.kind.render::static_block.cooked_bytes` | 12 |
| `walkers.kind.render::static_block.held_bytes` | 64 |
| `walkers.kind.render::static_block.most_bytes` | 64 |
| `walkers.kind.render::static_block.held_factor` | 5.33 |
| `walkers.kind.render::static_block.most_factor` | 5.33 |
| `walkers.kind.render::static_block.calls` | 1427400 |
| `walkers.kind.terrain::height_tile.cooked_bytes` | 66580 |
| `walkers.kind.terrain::height_tile.held_bytes` | 66620 |
| `walkers.kind.terrain::height_tile.most_bytes` | 66620 |
| `walkers.kind.terrain::height_tile.held_factor` | 1.00 |
| `walkers.kind.terrain::height_tile.most_factor` | 1.00 |
| `walkers.kind.terrain::height_tile.calls` | 11901 |
| `streaming.pack_bytes` | 4673313 |
| `streaming.cook_s` | 0.1 |
| `streaming.scene` | SceneDesc { static_instances: 450000, mesh_records: 1024, clusters: 16384, vertices: 1048576, index_bytes: 4194304, skin_vertices: 131072, materials: 256, textures: 2, texture_bytes: 8, entries: 131072, triangles: [524288, 524288, 524288, 524288, 1835008, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], skinned_vertices: 1245184, palette_bones: 16384, arrival_bytes: 6291456, texture_lanes: 1, heap: HeapLayout { caller: 2, transients: 0 }, shaders: None } |
| `streaming.scene.dynamic_instances` | 50064 |
| `streaming.scene.lights` | 256 |
| `streaming.event.readmission.readmitted` | 1 |
| `streaming.event.readmission.readmitted_bytes` | 11136 |
| `streaming.event.readmission.first_admission_bytes` | 11136 |
| `streaming.event.readmission.admitted_bytes` | 4441472 |
| `streaming.event.readmission.frames_from_the_move_to_the_turn` | 1 |
| `streaming.event.readmission.frames_undrawn` | 0 |
| `streaming.event.readmission.frames_from_the_move_to_none_pending` | 2 |
| `streaming.event.turn_longest_us` | 781.1 |
| `streaming.camera.pivot` | [0, 0, 0] |
| `streaming.camera.distance` | 14 |
| `streaming.camera.extent` | 2560 x 1440 |
| `streaming.readings` | ["built", "one region", "ring full", "crossed", "readmitted"] |
| `streaming.regions.loaded` | [0, 1, 25, 30, 30] |
| `streaming.regions.let_go` | [0, 0, 0, 0, 0] |
| `streaming.regions.resident_peak` | [0, 1, 25, 30, 30] |
| `streaming.regions.resident_peak.budget` | 64 |
| `streaming.regions.entered_a_step.budget` | 1 |
| `streaming.regions.most_loaded` | 30 |
| `streaming.regions.ever_loaded` | 30 |
| `streaming.admissions` | 30 |
| `streaming.admissions.of_a_region_held_before` | 0 |
| `streaming.releases` | 0 |
| `streaming.frames` | 123 |
| `streaming.collision.bound` | [0, 0, 0, 0, 0] |
| `streaming.collision.largest_cooked_bytes` | [0, 0, 0, 0, 0] |
| `streaming.collision.largest_cooked_bytes.budget` | 1048576 |
| `streaming.tag.Untagged.bytes` | [8386567, 8840443, 10661189, 11316350, 11319957] |
| `streaming.tag.Untagged.quotient` | [null, 226938, 87486, 94510, 94626] |
| `streaming.tag.Untagged.greatest_quotient` | 226938 |
| `streaming.tag.Untagged.greatest_quotient.budget` | none |
| `streaming.tag.Untagged.peak_bytes` | 11620002 |
| `streaming.tag.Untagged.peak_regions` | 30 |
| `streaming.tag.Task.bytes` | [42600, 43844, 38788, 38788, 38788] |
| `streaming.tag.Task.quotient` | [null, 622, 0, 0, 0] |
| `streaming.tag.Task.greatest_quotient` | 622 |
| `streaming.tag.Task.greatest_quotient.budget` | none |
| `streaming.tag.Task.peak_bytes` | 134532 |
| `streaming.tag.Task.peak_regions` | 0 |
| `streaming.tag.Asset.bytes` | [55440, 4704060, 5858080, 6132364, 6131524] |
| `streaming.tag.Asset.quotient` | [null, 2324310, 223179, 196030, 196003] |
| `streaming.tag.Asset.greatest_quotient` | 2324310 |
| `streaming.tag.Asset.greatest_quotient.budget` | 8388608 |
| `streaming.tag.Asset.peak_bytes` | 6137084 |
| `streaming.tag.Asset.peak_regions` | 25 |
| `streaming.tag.Io.bytes` | [192, 192, 192, 192, 192] |
| `streaming.tag.Io.quotient` | [null, 0, 0, 0, 0] |
| `streaming.tag.Io.greatest_quotient` | 0 |
| `streaming.tag.Io.greatest_quotient.budget` | none |
| `streaming.tag.Io.peak_bytes` | 2112164 |
| `streaming.tag.Io.peak_regions` | 0 |
| `streaming.tags.set_by_nothing` | ["Ecs", "Sim", "Physics", "Anim", "Net", "Persist", "Render", "Presentation", "Audio", "Ui", "Game", "Tools"] |
| `streaming.tags.sum.peak_bytes` | 17790914 |
| `streaming.tags.sum.peak_regions` | 30 |
| `streaming.tags.sum.at_peak.Untagged` | 11620002 |
| `streaming.tags.sum.at_peak.Task` | 39196 |
| `streaming.tags.sum.at_peak.Asset` | 6131524 |
| `streaming.tags.sum.at_peak.Io` | 192 |
| `streaming.sampler.samples` | 8133 |
| `streaming.sampler.mean_gap_us` | 316.1 |
| `streaming.sampler.longest_gap_us` | 2335.8 |
| `streaming.asset.resident_bytes` | [2068, 2556298, 3448648, 3666642, 3666642] |
| `streaming.asset.charged_peak` | 3666642 |
| `streaming.asset.charged_peak.budget` | 100663296 |
| `streaming.asset.in_flight_peak` | 2546664 |
| `streaming.asset.in_flight_peak.budget` | 16777216 |
| `streaming.asset.in_flight_bytes` | [0, 0, 0, 0, 0] |
| `streaming.asset.cancelled` | 0 |
| `streaming.asset.at_tag_peak.charged_bytes` | 3666642 |
| `streaming.asset.at_tag_peak.in_flight_bytes` | 0 |
| `streaming.loader.region_layout.calls` | 1 |
| `streaming.loader.region_layout.longest_us` | 9.6 |
| `streaming.loader.region_layout.longest_bytes` | 2068 |
| `streaming.loader.render::material.calls` | 64 |
| `streaming.loader.render::material.longest_us` | 5.3 |
| `streaming.loader.render::material.longest_bytes` | 108 |
| `streaming.loader.render::mesh.calls` | 64 |
| `streaming.loader.render::mesh.longest_us` | 146.0 |
| `streaming.loader.render::mesh.longest_bytes` | 39600 |
| `streaming.loader.render::static_block.calls` | 30 |
| `streaming.loader.render::static_block.longest_us` | 267.1 |
| `streaming.loader.render::static_block.longest_bytes` | 45060 |
| `streaming.pool.DynamicSlots.capacity` | 50064 |
| `streaming.pool.DynamicSlots.peak` | 2112 |
| `streaming.pool.StaticSlots.capacity` | 450000 |
| `streaming.pool.StaticSlots.peak` | 19536 |
| `streaming.pool.MeshRecords.capacity` | 1024 |
| `streaming.pool.MeshRecords.peak` | 448 |
| `streaming.pool.Clusters.capacity` | 16384 |
| `streaming.pool.Clusters.peak` | 1216 |
| `streaming.pool.Vertices.capacity` | 1048576 |
| `streaming.pool.Vertices.peak` | 71552 |
| `streaming.pool.IndexBytes.capacity` | 4194304 |
| `streaming.pool.IndexBytes.peak` | 224256 |
| `streaming.pool.SkinVertices.capacity` | 131072 |
| `streaming.pool.SkinVertices.peak` | 0 |
| `streaming.pool.Materials.capacity` | 256 |
| `streaming.pool.Materials.peak` | 64 |
| `streaming.pool.Textures.capacity` | 2 |
| `streaming.pool.Textures.peak` | 2 |
| `streaming.pool.TextureBytes.capacity` | 8 |
| `streaming.pool.TextureBytes.peak` | 8 |
| `streaming.pool.Samplers.capacity` | 32 |
| `streaming.pool.Samplers.peak` | 1 |
| `streaming.pool.Entries.capacity` | 131072 |
| `streaming.pool.Entries.peak` | 9650 |
| `streaming.pool.SkinnedVertices.capacity` | 1245184 |
| `streaming.pool.SkinnedVertices.peak` | 0 |
| `streaming.pool.PaletteBones.capacity` | 16384 |
| `streaming.pool.PaletteBones.peak` | 0 |
| `streaming.pool.ArrivalBytes.capacity` | 6291456 |
| `streaming.pool.ArrivalBytes.peak` | 2604048 |
| `streaming.pool.Lights.capacity` | 256 |
| `streaming.pool.Lights.peak` | 0 |
| `streaming.pool.DynamicSlots.used` | [null, 96, 1716, 2112, 2112] |
| `streaming.pool.StaticSlots.used` | [null, 928, 15708, 19536, 19536] |
| `streaming.pool.Textures.used` | [null, 2, 2, 2, 2] |
| `streaming.pool.TextureBytes.used` | [null, 8, 8, 8, 8] |
| `streaming.static_slots.highest` | [null, 928, 15708, 19536, 19536] |
| `streaming.compacted.Pipeline(0).capacity` | 524288 |
| `streaming.compacted.Pipeline(0).peak` | 52688 |
| `streaming.compacted.Pipeline(1).capacity` | 524288 |
| `streaming.compacted.Pipeline(1).peak` | 49024 |
| `streaming.compacted.Pipeline(2).capacity` | 524288 |
| `streaming.compacted.Pipeline(2).peak` | 59504 |
| `streaming.compacted.Pipeline(3).capacity` | 524288 |
| `streaming.compacted.Pipeline(3).peak` | 46656 |
| `streaming.compacted.Pipeline(4).capacity` | 1835008 |
| `streaming.compacted.Pipeline(4).peak` | 0 |
| `streaming.terrain.Tiles.capacity` | 64 |
| `streaming.terrain.Tiles.peak` | 0 |
| `streaming.terrain.Table.capacity` | 64 |
| `streaming.terrain.Table.peak` | 0 |
| `streaming.terrain.Staging.capacity` | 4 |
| `streaming.terrain.Staging.peak` | 0 |
| `streaming.terrain.tiles.used` | 0 |
| `streaming.device_set.renderer.device_bytes` | 180141168 |
| `streaming.device_set.renderer.upload_bytes` | 27406320 |
| `streaming.device_set.renderer.readback_bytes` | 288 |
| `streaming.device_set.renderer.image_bytes` | 65484 |
| `streaming.device_set.terrain.device_bytes` | 4261120 |
| `streaming.device_set.terrain.upload_bytes` | 267344 |
| `streaming.device_set.graph.block_bytes` | 241696768 |
| `streaming.device_set.graph.image_bytes` | 0 |
| `streaming.device_set.client.image_bytes` | 29491200 |
| `streaming.device_set.graph.blocks` | 2 |
| `streaming.device_set.client.images` | 2 |
| `streaming.device_set.graph.memoryless_images` | 0 |
| `streaming.device_set.sum` | 483329692 |
| `streaming.event.held_back.frames_until_the_turn` | 1 |
| `streaming.event.held_back.frames_drawn_until_the_turn` | 1 |
| `streaming.event.held_back.frames_undrawn_after_the_turn` | 0 |
| `streaming.measured_process_s` | 2.8 |
| `streaming.footprint` | not read: the system's tool starts its child without the variables the Vulkan loader is found by |
| `streaming.asset.at_tag_peak.region_baseline.assets` | 30 |
| `streaming.asset.at_tag_peak.region_baseline.cooked_bytes` | 171142 |
| `streaming.asset.at_tag_peak.region_layout.assets` | 1 |
| `streaming.asset.at_tag_peak.region_layout.cooked_bytes` | 2068 |
| `streaming.asset.at_tag_peak.render::material.assets` | 64 |
| `streaming.asset.at_tag_peak.render::material.cooked_bytes` | 6912 |
| `streaming.asset.at_tag_peak.render::mesh.assets` | 64 |
| `streaming.asset.at_tag_peak.render::mesh.cooked_bytes` | 2534400 |
| `streaming.asset.at_tag_peak.render::static_block.assets` | 30 |
| `streaming.asset.at_tag_peak.render::static_block.cooked_bytes` | 952120 |
| `streaming.asset.at_tag_peak.cooked_bytes` | 3666642 |
| `streaming.asset.at_tag_peak.charged_beside_them` | 0 |
| `streaming.kind.region_baseline.cooked_bytes` | 9870 |
| `streaming.kind.region_baseline.held_bytes` | 12820 |
| `streaming.kind.region_baseline.most_bytes` | 12820 |
| `streaming.kind.region_baseline.held_factor` | 1.30 |
| `streaming.kind.region_baseline.most_factor` | 1.30 |
| `streaming.kind.region_baseline.calls` | 40962 |
| `streaming.kind.region_layout.cooked_bytes` | 2068 |
| `streaming.kind.region_layout.held_bytes` | 2096 |
| `streaming.kind.region_layout.most_bytes` | 3872 |
| `streaming.kind.region_layout.held_factor` | 1.01 |
| `streaming.kind.region_layout.most_factor` | 1.87 |
| `streaming.kind.region_layout.calls` | 87401 |
| `streaming.kind.render::material.cooked_bytes` | 108 |
| `streaming.kind.render::material.held_bytes` | 136 |
| `streaming.kind.render::material.most_bytes` | 136 |
| `streaming.kind.render::material.held_factor` | 1.26 |
| `streaming.kind.render::material.most_factor` | 1.26 |
| `streaming.kind.render::material.calls` | 1227865 |
| `streaming.kind.render::mesh.cooked_bytes` | 39600 |
| `streaming.kind.render::mesh.held_bytes` | 69712 |
| `streaming.kind.render::mesh.most_bytes` | 69712 |
| `streaming.kind.render::mesh.held_factor` | 1.76 |
| `streaming.kind.render::mesh.most_factor` | 1.76 |
| `streaming.kind.render::mesh.calls` | 11197 |
| `streaming.kind.render::static_block.cooked_bytes` | 45060 |
| `streaming.kind.render::static_block.held_bytes` | 49728 |
| `streaming.kind.render::static_block.most_bytes` | 50168 |
| `streaming.kind.render::static_block.held_factor` | 1.10 |
| `streaming.kind.render::static_block.most_factor` | 1.11 |
| `streaming.kind.render::static_block.calls` | 5618 |

## Output

```text

running 1 test
measure: field-500k.pack_bytes 28014761
measure: field-500k.cook_s 0.7

running 1 test

measure: task_role TASK_FOREGROUND_APPLICATION (set returned 0, get returned 0), user-interactive priority 47
measure: frame_workers 4
measure: device.backend vulkan
measure: device.adapter Apple M1
measure: device.driver KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89)
measure: device.coherent_host_memory true
measure: field-500k.scene SceneDesc { static_instances: 450000, mesh_records: 1024, clusters: 16384, vertices: 1048576, index_bytes: 4194304, skin_vertices: 131072, materials: 256, textures: 2, texture_bytes: 8, entries: 131072, triangles: [524288, 524288, 524288, 524288, 1835008, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], skinned_vertices: 1245184, palette_bones: 16384, arrival_bytes: 6291456, texture_lanes: 1, heap: HeapLayout { caller: 2, transients: 0 }, shaders: None }
measure: field-500k.scene.dynamic_instances 50064
measure: field-500k.scene.lights 256
measure: field-500k.camera.pivot [0, 0, 0]
measure: field-500k.camera.distance 14
measure: field-500k.camera.extent 2560 x 1440
measure: field-500k.readings ["built", "one region", "ring full", "(-1, -2)", "(0, -2)", "(1, -2)", "(2, -2)", "(2, -1)", "(2, 0)", "(2, 1)", "(2, 2)", "(1, 2)", "(0, 2)", "(-1, 2)", "(-2, 2)", "(-2, 1)", "(-2, 0)", "(-2, -1)", "(-2, -2)", "end"]
measure: field-500k.regions.loaded [0, 1, 25, 30, 30, 30, 30, 35, 34, 33, 32, 36, 35, 34, 33, 36, 35, 34, 33, 33]
measure: field-500k.regions.let_go [0, 0, 0, 0, 5, 10, 15, 15, 21, 27, 33, 33, 38, 43, 48, 45, 46, 47, 48, 48]
measure: field-500k.regions.resident_peak [0, 1, 25, 30, 35, 35, 35, 35, 40, 40, 40, 40, 41, 41, 41, 41, 41, 41, 41, 41]
measure: field-500k.regions.resident_peak.budget 64
measure: field-500k.regions.entered_a_step.budget 1
measure: field-500k.regions.most_loaded 36
measure: field-500k.regions.ever_loaded 81
measure: field-500k.admissions 102
measure: field-500k.admissions.of_a_region_held_before 21
measure: field-500k.releases 69
measure: field-500k.frames 433
measure: field-500k.collision.bound [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
measure: field-500k.collision.largest_cooked_bytes [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
measure: field-500k.collision.largest_cooked_bytes.budget 1048576
held: built 
held: one_region 8134785023421475877
held: ring_full 762761324606538644,1963222408737408542,2343916213010972775,3003457330599075645,3246405457247943576,4513143595643765074,4976443938895556761,5649300236166393799,7013443456450543486,8134785023421475877,8250867594771474813,8367818368753693641,8552370404004427263,8754877721416424004,9043915958808035534,10338245191257538672,11580887528641769527,11814335827051420277,14399023322095010211,15480258847678801843,15495388329497385356,15518916532362972592,16634033953522658961,17129959495561674345,17317193061035869515
held: (-1,_-2) 762761324606538644,1963222408737408542,2343916213010972775,3003457330599075645,3246405457247943576,4513143595643765074,4621624970583242495,4976443938895556761,5649300236166393799,5923285669547793298,7013443456450543486,8134785023421475877,8250867594771474813,8367818368753693641,8552370404004427263,8754877721416424004,9043915958808035534,10338245191257538672,11580887528641769527,11814335827051420277,13396569079391912079,13829053553322955209,14399023322095010211,15480258847678801843,15495388329497385356,15518916532362972592,16544554144023077997,16634033953522658961,17129959495561674345,17317193061035869515
held: (0,_-2) 762761324606538644,1124749861777485042,1963222408737408542,2343916213010972775,2561336489261815262,3003457330599075645,4621624970583242495,4976443938895556761,5649300236166393799,5923285669547793298,7013443456450543486,8134785023421475877,8250867594771474813,8367818368753693641,8552370404004427263,8754877721416424004,9043915958808035534,10338245191257538672,11162180643008707728,11783247285134806413,11814335827051420277,13396569079391912079,13829053553322955209,14230003452669872623,14399023322095010211,15480258847678801843,15495388329497385356,16544554144023077997,16634033953522658961,17129959495561674345
held: (1,_-2) 1124749861777485042,1963222408737408542,2343916213010972775,2561336489261815262,3384542905009116124,4605724755831072031,4621624970583242495,4976443938895556761,5923285669547793298,8134785023421475877,8250867594771474813,8367818368753693641,8552370404004427263,8959731416613173802,9043915958808035534,10338245191257538672,11162180643008707728,11783247285134806413,11814335827051420277,13396569079391912079,13829053553322955209,14230003452669872623,14399023322095010211,14786291601327402492,15480258847678801843,15495388329497385356,16544554144023077997,16634033953522658961,17129959495561674345,17701637488252290828
held: (2,_-2) 123151964329397436,1124749861777485042,2343916213010972775,2561336489261815262,3384542905009116124,4605724755831072031,4621624970583242495,4976443938895556761,5923285669547793298,7712902315315193098,8134785023421475877,8250867594771474813,8367818368753693641,8552370404004427263,8959731416613173802,9043915958808035534,9192656737968290490,9290685152285717775,10338245191257538672,11162180643008707728,11783247285134806413,12058658428009748619,13396569079391912079,13829053553322955209,14230003452669872623,14786291601327402492,16544554144023077997,16634033953522658961,17129959495561674345,17701637488252290828
held: (2,_-1) 123151964329397436,1124749861777485042,1436718247839602908,2078393836082224053,2343916213010972775,2561336489261815262,3384542905009116124,4077735166611366112,4605724755831072031,4621624970583242495,4976443938895556761,5923285669547793298,7712902315315193098,8134785023421475877,8250867594771474813,8367818368753693641,8552370404004427263,8959731416613173802,9043915958808035534,9192656737968290490,9290685152285717775,10338245191257538672,10937777693456275986,11162180643008707728,11646181335767149373,11783247285134806413,12058658428009748619,13396569079391912079,13829053553322955209,14230003452669872623,14786291601327402492,16544554144023077997,16634033953522658961,17129959495561674345,17701637488252290828
held: (2,_0) 123151964329397436,1124749861777485042,1436718247839602908,2078393836082224053,2343916213010972775,2561336489261815262,3384542905009116124,4077735166611366112,4605724755831072031,4621624970583242495,5923285669547793298,7078350093037161805,7712902315315193098,8134785023421475877,8250867594771474813,8367818368753693641,8394560650422437310,8552370404004427263,8756503773154684619,8959731416613173802,9043915958808035534,9192656737968290490,10338245191257538672,10937777693456275986,11162180643008707728,11646181335767149373,11783247285134806413,12058658428009748619,13396569079391912079,14167243213984783072,15999920468789875347,16544554144023077997,16634033953522658961,17701637488252290828
held: (2,_1) 123151964329397436,1124749861777485042,1436718247839602908,2078393836082224053,2343916213010972775,2561336489261815262,3145676986282594838,3384542905009116124,3841531919195998638,4077735166611366112,4621624970583242495,5923285669547793298,7078350093037161805,7712902315315193098,8134785023421475877,8250867594771474813,8394560650422437310,8397653830788430523,8552370404004427263,8756503773154684619,8959731416613173802,9043915958808035534,9192656737968290490,10937777693456275986,11162180643008707728,11646181335767149373,11814656745600728971,13396569079391912079,14167243213984783072,15999920468789875347,16478136615623453784,16634033953522658961,17701637488252290828
held: (2,_2) 123151964329397436,1124749861777485042,1436718247839602908,2078393836082224053,2092065152893328135,2561336489261815262,3145676986282594838,3841531919195998638,4077735166611366112,4621624970583242495,7078350093037161805,7712902315315193098,8134785023421475877,8226946378637724031,8250867594771474813,8394560650422437310,8397653830788430523,8552370404004427263,8756503773154684619,8959731416613173802,10937777693456275986,11443873958671841373,11646181335767149373,11814656745600728971,13396569079391912079,13658973287261247866,14167243213984783072,14479886848427038849,15999920468789875347,16478136615623453784,16634033953522658961,17701637488252290828
held: (1,_2) 123151964329397436,1124749861777485042,1436718247839602908,2078393836082224053,2092065152893328135,2396970057659949474,2561336489261815262,3145676986282594838,3841531919195998638,4077735166611366112,4621624970583242495,7078350093037161805,7299520838791911780,7712902315315193098,8134785023421475877,8226946378637724031,8250867594771474813,8394560650422437310,8397653830788430523,8552370404004427263,8756503773154684619,8959731416613173802,10937777693456275986,11443873958671841373,11646181335767149373,11814656745600728971,11830127863803423258,13396569079391912079,13658973287261247866,14167243213984783072,14479886848427038849,15999920468789875347,16379058037329907851,16478136615623453784,16634033953522658961,17701637488252290828
held: (0,_2) 1124749861777485042,2078393836082224053,2092065152893328135,2396970057659949474,2561336489261815262,3841531919195998638,4077735166611366112,4621624970583242495,6926872071553431162,7299520838791911780,8134785023421475877,8226946378637724031,8250867594771474813,8394560650422437310,8397653830788430523,8552370404004427263,8756503773154684619,8959731416613173802,10937777693456275986,11646181335767149373,11814656745600728971,11830127863803423258,13396569079391912079,13658973287261247866,14167243213984783072,14399023322095010211,14479886848427038849,14495315362509280819,15999920468789875347,16379058037329907851,16478136615623453784,16634033953522658961,17701637488252290828,18069748030797610299,18356524033355690571
held: (-1,_2) 1124749861777485042,2092065152893328135,2396970057659949474,2561336489261815262,4077735166611366112,4621624970583242495,4995917464960100038,5649300236166393799,6926872071553431162,7299520838791911780,8134785023421475877,8250867594771474813,8394560650422437310,8397653830788430523,8552370404004427263,8756503773154684619,10468411805210029616,10937777693456275986,11311662703828322460,11646181335767149373,11814656745600728971,11830127863803423258,12568938472853762186,13396569079391912079,13658973287261247866,14399023322095010211,14479886848427038849,14495315362509280819,15999920468789875347,16379058037329907851,16478136615623453784,16634033953522658961,18069748030797610299,18356524033355690571
held: (-2,_2) 1632155444228220805,2092065152893328135,2396970057659949474,4077735166611366112,4621624970583242495,4995917464960100038,5649300236166393799,6926872071553431162,7299520838791911780,8134785023421475877,8250867594771474813,8394560650422437310,8397653830788430523,8552370404004427263,10371241383246721993,10468411805210029616,10937777693456275986,11311662703828322460,11814656745600728971,11830127863803423258,12568938472853762186,12659690158779282882,13396569079391912079,13658973287261247866,14399023322095010211,14495315362509280819,15518916532362972592,15999920468789875347,16379058037329907851,16606498945534201668,16634033953522658961,18069748030797610299,18356524033355690571
held: (-2,_1) 1632155444228220805,2092065152893328135,2396970057659949474,3003457330599075645,3246405457247943576,4077735166611366112,4621624970583242495,4995917464960100038,5649300236166393799,6926872071553431162,7299520838791911780,8134785023421475877,8250867594771474813,8394560650422437310,8397653830788430523,8552370404004427263,10371241383246721993,10468411805210029616,10937777693456275986,11311662703828322460,11814656745600728971,11830127863803423258,12568938472853762186,12659690158779282882,13396569079391912079,13658973287261247866,14399023322095010211,14495315362509280819,15495388329497385356,15518916532362972592,15999920468789875347,16379058037329907851,16606498945534201668,16634033953522658961,18069748030797610299,18356524033355690571
held: (-2,_0) 1963222408737408542,2343916213010972775,3003457330599075645,3246405457247943576,4077735166611366112,4621624970583242495,4995917464960100038,5649300236166393799,6926872071553431162,7013443456450543486,7299520838791911780,8134785023421475877,8250867594771474813,8394560650422437310,8397653830788430523,8552370404004427263,9043915958808035534,10371241383246721993,10937777693456275986,11311662703828322460,11814656745600728971,11830127863803423258,12568938472853762186,12659690158779282882,13396569079391912079,14399023322095010211,14495315362509280819,15495388329497385356,15518916532362972592,15999920468789875347,16379058037329907851,16606498945534201668,16634033953522658961,17317193061035869515,18069748030797610299
held: (-2,_-1) 1963222408737408542,2343916213010972775,3003457330599075645,3246405457247943576,4077735166611366112,4513143595643765074,4621624970583242495,5649300236166393799,6926872071553431162,7013443456450543486,8134785023421475877,8250867594771474813,8367818368753693641,8394560650422437310,8552370404004427263,8754877721416424004,9043915958808035534,10338245191257538672,10371241383246721993,10937777693456275986,11311662703828322460,11814335827051420277,11830127863803423258,12568938472853762186,12659690158779282882,13396569079391912079,14399023322095010211,14495315362509280819,15495388329497385356,15518916532362972592,15999920468789875347,16379058037329907851,16634033953522658961,17317193061035869515
held: (-2,_-2) 762761324606538644,1963222408737408542,2343916213010972775,3003457330599075645,3246405457247943576,4077735166611366112,4513143595643765074,4621624970583242495,4976443938895556761,5649300236166393799,7013443456450543486,8134785023421475877,8250867594771474813,8367818368753693641,8552370404004427263,8754877721416424004,9043915958808035534,10338245191257538672,10371241383246721993,10937777693456275986,11580887528641769527,11814335827051420277,12568938472853762186,13396569079391912079,14399023322095010211,14495315362509280819,15480258847678801843,15495388329497385356,15518916532362972592,16379058037329907851,16634033953522658961,17129959495561674345,17317193061035869515
held: end 762761324606538644,1963222408737408542,2343916213010972775,3003457330599075645,3246405457247943576,4077735166611366112,4513143595643765074,4621624970583242495,4976443938895556761,5649300236166393799,7013443456450543486,8134785023421475877,8250867594771474813,8367818368753693641,8552370404004427263,8754877721416424004,9043915958808035534,10338245191257538672,10371241383246721993,10937777693456275986,11580887528641769527,11814335827051420277,12568938472853762186,13396569079391912079,14399023322095010211,14495315362509280819,15480258847678801843,15495388329497385356,15518916532362972592,16379058037329907851,16634033953522658961,17129959495561674345,17317193061035869515
measure: field-500k.tag.Untagged.bytes [8402326, 9066610, 14574132, 15166957, 15965653, 16121716, 16162683, 17481146, 17404185, 17358007, 17305581, 17698035, 17684041, 17611783, 17526974, 17817453, 17729164, 17664955, 17583139, 17586035]
measure: field-500k.tag.Untagged.quotient [null, 332142, 237378, 218214, 243979, 249013, 250335, 252190, 257196, 263403, 269796, 251236, 257826, 263128, 268372, 254463, 259079, 264647, 270024, 270110]
measure: field-500k.tag.Untagged.greatest_quotient 332142
measure: field-500k.tag.Untagged.greatest_quotient.budget none
measure: field-500k.tag.Untagged.peak_bytes 18431625
measure: field-500k.tag.Untagged.peak_regions 36
measure: field-500k.tag.Task.bytes [42600, 43844, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788, 38788]
measure: field-500k.tag.Task.quotient [null, 622, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
measure: field-500k.tag.Task.greatest_quotient 622
measure: field-500k.tag.Task.greatest_quotient.budget none
measure: field-500k.tag.Task.peak_bytes 123268
measure: field-500k.tag.Task.peak_regions 0
measure: field-500k.tag.Asset.bytes [117312, 5012684, 10767572, 11971704, 11968504, 11969064, 11969440, 13164644, 12924704, 12691556, 12445672, 13400936, 13161092, 12922528, 12685508, 13403128, 13162916, 12922344, 12684460, 12684460]
measure: field-500k.tag.Asset.quotient [null, 2447686, 409626, 382400, 382297, 382315, 382327, 362426, 365926, 369831, 373587, 359017, 362328, 365864, 369653, 359077, 362378, 365859, 369622, 369622]
measure: field-500k.tag.Asset.greatest_quotient 2447686
measure: field-500k.tag.Asset.greatest_quotient.budget 8388608
measure: field-500k.tag.Asset.peak_bytes 13406168
measure: field-500k.tag.Asset.peak_regions 33
measure: field-500k.tag.Io.bytes [192, 192, 192, 192, 192, 192, 192, 192, 192, 192, 2720, 192, 192, 192, 192, 192, 192, 192, 192, 192]
measure: field-500k.tag.Io.quotient [null, 0, 0, 0, 0, 0, 0, 0, 0, 0, 77, 0, 0, 0, 0, 0, 0, 0, 0, 0]
measure: field-500k.tag.Io.greatest_quotient 77
measure: field-500k.tag.Io.greatest_quotient.budget none
measure: field-500k.tag.Io.peak_bytes 3551760
measure: field-500k.tag.Io.peak_regions 1
measure: field-500k.tags.set_by_nothing ["Ecs", "Sim", "Physics", "Anim", "Net", "Persist", "Render", "Presentation", "Audio", "Ui", "Game", "Tools"]
measure: field-500k.tags.sum.peak_bytes 31875557
measure: field-500k.tags.sum.peak_regions 36
measure: field-500k.tags.sum.at_peak.Untagged 18431625
measure: field-500k.tags.sum.at_peak.Task 40612
measure: field-500k.tags.sum.at_peak.Asset 13403128
measure: field-500k.tags.sum.at_peak.Io 192
measure: field-500k.sampler.samples 24494
measure: field-500k.sampler.mean_gap_us 315.1
measure: field-500k.sampler.longest_gap_us 1913.0
measure: field-500k.asset.resident_bytes [4628, 2753670, 7736238, 8774384, 8775200, 8775080, 8775632, 9812266, 9604656, 9398270, 9189796, 10020404, 9812722, 9605400, 9397070, 10019540, 9813010, 9605280, 9397046, 9397046]
measure: field-500k.asset.charged_peak 10080480
measure: field-500k.asset.charged_peak.budget 100663296
measure: field-500k.asset.in_flight_peak 4258992
measure: field-500k.asset.in_flight_peak.budget 16777216
measure: field-500k.asset.in_flight_bytes [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
measure: field-500k.asset.cancelled 0
measure: field-500k.asset.at_tag_peak.charged_bytes 10019540
measure: field-500k.asset.at_tag_peak.in_flight_bytes 0
published: 8526219913811316,104351054555933655,153503594376261165,160639472917793018,177026217268899870,375532317343091694,556105334694249631,612468075120871159,622507631568902506,796935025245651746,930731152805605508,976990667271953321,1006403718941051811,1167257755622567659,1209336660702406096,1331760890806061160,1846459849274256591,1887842715132607619,1903730863556955779,2000963945619990359,2042306558451821595,2134858572919301255,2421486521256595431,2568741246830701812,2862321979016477283,2866233807169697831,3025960615728857232,3061119382361320036,3098068771822868067,3141687634134727550,3293736609719720510,3304960166629059392,3609026442901233321,3611736006127950970,3655992773635714393,3804920703741137815,4096158255347972513,4108053604297361139,4161925784497575442,4236491221436956995,4302576472798353676,4317101886648502939,4362924931472583293,4456327150106222441,4562413131494765647,4633714340142285852,4728119506928508481,4869104147098195529,4937550128779842854,4941599852633150485,4997227531609550898,5176616113740751948,5190811869224446129,5205153683233840618,5279497221949217068,5327972609418491019,5456858535612323609,5616660842389984686,5699885736341166068,5768454520275615999,5835557194428567633,5897829291162015708,5954793144848886698,5962334036667830328,6234083947816075469,6271603755197959730,6642127451763197155,6656719645988898964,6775785226458210550,6813798507448365094,6878158407108401686,6942310757164448733,7024609213160818489,7095962542939879176,7266802094059183738,7354714548770753584,7477204284159579521,7477621441155903443,7514565607335903643,7535029099411102285,7562547378420713675,7592799153481435312,7736249745787809702,7769823496809331971,7906932577398511778,8049816313893779832,8127321329028253951,8217792583588896764,8243315007829554192,8349403321999243674,8450193887437499904,8486615640474001510,8582106933118390676,8632916965512241385,8676220415810691713,8704480273496409740,8910374567636520510,8959754085903462839,8986905792306989806,9225629151623252101,9249777497422854596,9255757202507551201,9307489517200843895,9311393497984237691,9426488840567084751,9486890961593265957,9832680517063035231,10013181989320032956,10049202804727065205,10063894180369857442,10270674000862715836,10274554407591066593,10459509544398871835,10726005761785341109,10832998903841056368,10957218761554902563,10971357706785813490,11036697309908262695,11384694620477494027,11384948667184619355,11422744637718815938,11435332961954798814,11512458745237791573,11596869513463370021,11599847433573331531,11681311453924641804,11704784497452736806,11770475431524268772,11863611683698729656,11938231315669527165,12052634432403247425,12067403227797345596,12142799966193647887,12146192592753961236,12213653641202668928,12243354962191913771,12324352833056830630,12417747223662491876,12422290057406447933,12428866754533864191,12479886177134245291,12563348212136879635,12616760673048571317,13227994446858570784,13434630100556888256,13622257685026231778,13710538638113672574,13993548086519505327,14089297955846999850,14141726790910877353,14188557923372062389,14318563652999719448,14373118650312466224,14524987867471175011,14546267870447331511,14579424234583045615,14623138124467615887,14630366126741779783,14735950943769740584,14819653568369716162,14847681601535698924,14941462573523470477,14988270727864943829,15027528110037603456,15095984637773869108,15160719389001604779,15387063287414475488,15467854554502837262,15523808939056274909,15546753748764979785,15619133599071549435,15646846627098841438,15749068379369477034,15816067385780226845,15902458081254251419,15977839011850582767,16116246547636218800,16277426654656870615,16419965596263564849,16471457981428383313,16481158344615240030,16524559820650913656,16611186296828956755,16834480873749473483,16896052573611128773,16908026814771061895,16920602209886971498,17158339143603245992,17298402983336422018,17334139385042264695,17379578965753554185,17665526501473378697,17676359288230676862,17798853475361575680,17957290856121364794,18149361375741979471,18161428332856555388,18199661389283408560,18205046124082909703,18239228019326548059,18381598020676888116
measure: field-500k.loader.region_layout.calls 1
measure: field-500k.loader.region_layout.longest_us 19.5
measure: field-500k.loader.region_layout.longest_bytes 4628
measure: field-500k.loader.render::material.calls 64
measure: field-500k.loader.render::material.longest_us 4.8
measure: field-500k.loader.render::material.longest_bytes 108
measure: field-500k.loader.render::mesh.calls 64
measure: field-500k.loader.render::mesh.longest_us 102.4
measure: field-500k.loader.render::mesh.longest_bytes 39600
measure: field-500k.loader.render::static_block.calls 102
measure: field-500k.loader.render::static_block.longest_us 961.4
measure: field-500k.loader.render::static_block.longest_bytes 177164
measure: field-500k.pool.DynamicSlots.capacity 50064
measure: field-500k.pool.DynamicSlots.peak 14743
measure: field-500k.pool.StaticSlots.capacity 450000
measure: field-500k.pool.StaticSlots.peak 132714
measure: field-500k.pool.MeshRecords.capacity 1024
measure: field-500k.pool.MeshRecords.peak 448
measure: field-500k.pool.Clusters.capacity 16384
measure: field-500k.pool.Clusters.peak 1216
measure: field-500k.pool.Vertices.capacity 1048576
measure: field-500k.pool.Vertices.peak 71552
measure: field-500k.pool.IndexBytes.capacity 4194304
measure: field-500k.pool.IndexBytes.peak 224256
measure: field-500k.pool.SkinVertices.capacity 131072
measure: field-500k.pool.SkinVertices.peak 0
measure: field-500k.pool.Materials.capacity 256
measure: field-500k.pool.Materials.peak 64
measure: field-500k.pool.Textures.capacity 2
measure: field-500k.pool.Textures.peak 2
measure: field-500k.pool.TextureBytes.capacity 8
measure: field-500k.pool.TextureBytes.peak 8
measure: field-500k.pool.Samplers.capacity 32
measure: field-500k.pool.Samplers.peak 1
measure: field-500k.pool.Entries.capacity 131072
measure: field-500k.pool.Entries.peak 57542
measure: field-500k.pool.SkinnedVertices.capacity 1245184
measure: field-500k.pool.SkinnedVertices.peak 0
measure: field-500k.pool.PaletteBones.capacity 16384
measure: field-500k.pool.PaletteBones.peak 0
measure: field-500k.pool.ArrivalBytes.capacity 6291456
measure: field-500k.pool.ArrivalBytes.peak 2908928
measure: field-500k.pool.Lights.capacity 256
measure: field-500k.pool.Lights.peak 0
measure: field-500k.pool.DynamicSlots.used [null, 410, 10239, 12286, 12290, 12287, 12288, 14328, 13927, 13519, 13106, 14743, 14331, 13920, 13517, 14743, 14339, 13929, 13518, 13518]
measure: field-500k.pool.StaticSlots.used [null, 3688, 92155, 110589, 110600, 110602, 110612, 129025, 125326, 121663, 117964, 132714, 129030, 125352, 121641, 132696, 129024, 125336, 121639, 121639]
measure: field-500k.pool.Textures.used [null, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2]
measure: field-500k.pool.TextureBytes.used [null, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8]
measure: field-500k.static_slots.highest [null, 3688, 92155, 110589, 114282, 117967, 121653, 140066, 140066, 140066, 140066, 143755, 147444, 147444, 147444, 147444, 151137, 151137, 151137, 151137]
measure: field-500k.compacted.Pipeline(0).capacity 524288
measure: field-500k.compacted.Pipeline(0).peak 240160
measure: field-500k.compacted.Pipeline(1).capacity 524288
measure: field-500k.compacted.Pipeline(1).peak 243216
measure: field-500k.compacted.Pipeline(2).capacity 524288
measure: field-500k.compacted.Pipeline(2).peak 248448
measure: field-500k.compacted.Pipeline(3).capacity 524288
measure: field-500k.compacted.Pipeline(3).peak 243664
measure: field-500k.compacted.Pipeline(4).capacity 1835008
measure: field-500k.compacted.Pipeline(4).peak 0
measure: field-500k.terrain.Tiles.capacity 64
measure: field-500k.terrain.Tiles.peak 0
measure: field-500k.terrain.Table.capacity 64
measure: field-500k.terrain.Table.peak 0
measure: field-500k.terrain.Staging.capacity 4
measure: field-500k.terrain.Staging.peak 0
measure: field-500k.terrain.tiles.used 0
measure: field-500k.device_set.renderer.device_bytes 180141168
measure: field-500k.device_set.renderer.upload_bytes 27406320
measure: field-500k.device_set.renderer.readback_bytes 288
measure: field-500k.device_set.renderer.image_bytes 65484
measure: field-500k.device_set.terrain.device_bytes 4261120
measure: field-500k.device_set.terrain.upload_bytes 267344
measure: field-500k.device_set.graph.block_bytes 241696768
measure: field-500k.device_set.graph.image_bytes 0
measure: field-500k.device_set.client.image_bytes 29491200
measure: field-500k.device_set.graph.blocks 2
measure: field-500k.device_set.client.images 2
measure: field-500k.device_set.graph.memoryless_images 0
measure: field-500k.device_set.sum 483329692
test field_500k_streams_about_one_player ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 6 filtered out; finished in 7.74s

measure: field-500k.measured_process_s 7.8
measure: field-500k.footprint not read: the system's tool starts its child without the variables the Vulkan loader is found by
measure: field-500k.asset.at_tag_peak.region_baseline.assets 36
measure: field-500k.asset.at_tag_peak.region_baseline.cooked_bytes 1085328
measure: field-500k.asset.at_tag_peak.region_layout.assets 1
measure: field-500k.asset.at_tag_peak.region_layout.cooked_bytes 4628
measure: field-500k.asset.at_tag_peak.render::material.assets 64
measure: field-500k.asset.at_tag_peak.render::material.cooked_bytes 6912
measure: field-500k.asset.at_tag_peak.render::mesh.assets 64
measure: field-500k.asset.at_tag_peak.render::mesh.cooked_bytes 2534400
measure: field-500k.asset.at_tag_peak.render::static_block.assets 36
measure: field-500k.asset.at_tag_peak.render::static_block.cooked_bytes 6388272
measure: field-500k.asset.at_tag_peak.cooked_bytes 10019540
measure: field-500k.asset.at_tag_peak.charged_beside_them 0
measure: field-500k.kind.region_baseline.cooked_bytes 30542
measure: field-500k.kind.region_baseline.held_bytes 38852
measure: field-500k.kind.region_baseline.most_bytes 38852
measure: field-500k.kind.region_baseline.held_factor 1.27
measure: field-500k.kind.region_baseline.most_factor 1.27
measure: field-500k.kind.region_baseline.calls 20532
measure: field-500k.kind.region_layout.cooked_bytes 4628
measure: field-500k.kind.region_layout.held_bytes 4656
measure: field-500k.kind.region_layout.most_bytes 8736
measure: field-500k.kind.region_layout.held_factor 1.01
measure: field-500k.kind.region_layout.most_factor 1.89
measure: field-500k.kind.region_layout.calls 37974
measure: field-500k.kind.render::material.cooked_bytes 108
measure: field-500k.kind.render::material.held_bytes 136
measure: field-500k.kind.render::material.most_bytes 136
measure: field-500k.kind.render::material.held_factor 1.26
measure: field-500k.kind.render::material.most_factor 1.26
measure: field-500k.kind.render::material.calls 1226801
measure: field-500k.kind.render::mesh.cooked_bytes 39600
measure: field-500k.kind.render::mesh.held_bytes 69712
measure: field-500k.kind.render::mesh.most_bytes 69712
measure: field-500k.kind.render::mesh.held_factor 1.76
measure: field-500k.kind.render::mesh.most_factor 1.76
measure: field-500k.kind.render::mesh.calls 10521
measure: field-500k.kind.render::static_block.cooked_bytes 178172
measure: field-500k.kind.render::static_block.held_bytes 197184
measure: field-500k.kind.render::static_block.most_bytes 197632
measure: field-500k.kind.render::static_block.held_factor 1.11
measure: field-500k.kind.render::static_block.most_factor 1.11
measure: field-500k.kind.render::static_block.calls 1456
test field_500k_streams_about_one_player ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 6 filtered out; finished in 9.52s


running 1 test
measure: walkers.pack_bytes 14220164
measure: walkers.cook_s 2.6

running 1 test

measure: task_role TASK_FOREGROUND_APPLICATION (set returned 0, get returned 0), user-interactive priority 47
measure: frame_workers 4
measure: device.backend vulkan
measure: device.adapter Apple M1
measure: device.driver KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89)
measure: device.coherent_host_memory true
measure: walkers.scene SceneDesc { static_instances: 450000, mesh_records: 1024, clusters: 16384, vertices: 1048576, index_bytes: 4194304, skin_vertices: 131072, materials: 256, textures: 2, texture_bytes: 8, entries: 131072, triangles: [524288, 524288, 524288, 524288, 1835008, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], skinned_vertices: 1245184, palette_bones: 16384, arrival_bytes: 6291456, texture_lanes: 1, heap: HeapLayout { caller: 2, transients: 0 }, shaders: None }
measure: walkers.scene.dynamic_instances 50064
measure: walkers.scene.lights 256
measure: walkers.camera.pivot [64.0, 12.0, 64.0]
measure: walkers.camera.distance 48
measure: walkers.camera.extent 2560 x 1440
measure: walkers.event.walkers 256
measure: walkers.readings ["built", "one region", "all sixteen", "end"]
measure: walkers.regions.loaded [0, 1, 16, 16]
measure: walkers.regions.let_go [0, 0, 0, 0]
measure: walkers.regions.resident_peak [0, 1, 16, 16]
measure: walkers.regions.resident_peak.budget 64
measure: walkers.regions.entered_a_step.budget 1
measure: walkers.regions.most_loaded 16
measure: walkers.regions.ever_loaded 16
measure: walkers.admissions 16
measure: walkers.admissions.of_a_region_held_before 0
measure: walkers.releases 0
measure: walkers.frames 405
measure: walkers.collision.bound [0, 1, 16, 16]
measure: walkers.collision.largest_cooked_bytes [0, 792640, 792640, 792640]
measure: walkers.collision.largest_cooked_bytes.budget 1048576
held: built 
held: one_region 17464060706807557751
held: all_sixteen 181447070452830584,2266077979825416164,4878215980477556710,4957044412011262283,7661641817199208447,8823943721436547877,9576046566536209656,10084775981012266972,11225854333038663482,13707471461435471391,13768868507344166166,15380487250798037715,16756738849504599217,17260514584069761843,17464060706807557751,17808989404156619260
held: end 181447070452830584,2266077979825416164,4878215980477556710,4957044412011262283,7661641817199208447,8823943721436547877,9576046566536209656,10084775981012266972,11225854333038663482,13707471461435471391,13768868507344166166,15380487250798037715,16756738849504599217,17260514584069761843,17464060706807557751,17808989404156619260
measure: walkers.tag.Untagged.bytes [8371293, 8722978, 12860602, 12935949]
measure: walkers.tag.Untagged.quotient [null, 175843, 264077, 268510]
measure: walkers.tag.Untagged.greatest_quotient 268510
measure: walkers.tag.Untagged.greatest_quotient.budget none
measure: walkers.tag.Untagged.peak_bytes 14523674
measure: walkers.tag.Untagged.peak_regions 16
measure: walkers.tag.Task.bytes [42700, 40372, 33988, 33988]
measure: walkers.tag.Task.quotient [null, 0, 0, 0]
measure: walkers.tag.Task.greatest_quotient 0
measure: walkers.tag.Task.greatest_quotient.budget none
measure: walkers.tag.Task.peak_bytes 67364
measure: walkers.tag.Task.peak_regions 1
measure: walkers.tag.Asset.bytes [263440, 6525732, 94212208, 94212208]
measure: walkers.tag.Asset.quotient [null, 3131146, 5526399, 5526399]
measure: walkers.tag.Asset.greatest_quotient 5526399
measure: walkers.tag.Asset.greatest_quotient.budget 8388608
measure: walkers.tag.Asset.peak_bytes 119372112
measure: walkers.tag.Asset.peak_regions 1
measure: walkers.tag.Io.bytes [272, 272, 272, 272]
measure: walkers.tag.Io.quotient [null, 0, 0, 0]
measure: walkers.tag.Io.greatest_quotient 0
measure: walkers.tag.Io.greatest_quotient.budget none
measure: walkers.tag.Io.peak_bytes 12291964
measure: walkers.tag.Io.peak_regions 1
measure: walkers.tags.set_by_nothing ["Ecs", "Sim", "Physics", "Anim", "Net", "Persist", "Render", "Presentation", "Audio", "Ui", "Game", "Tools"]
measure: walkers.tags.sum.peak_bytes 134356914
measure: walkers.tags.sum.peak_regions 2
measure: walkers.tags.sum.at_peak.Untagged 12568910
measure: walkers.tags.sum.at_peak.Task 37700
measure: walkers.tags.sum.at_peak.Asset 119372112
measure: walkers.tags.sum.at_peak.Io 2378192
measure: walkers.sampler.samples 22823
measure: walkers.sampler.mean_gap_us 317.3
measure: walkers.sampler.longest_gap_us 678.1
measure: walkers.asset.resident_bytes [249307, 1380268, 14269588, 14269588]
measure: walkers.asset.charged_peak 14269588
measure: walkers.asset.charged_peak.budget 100663296
measure: walkers.asset.in_flight_peak 12888480
measure: walkers.asset.in_flight_peak.budget 16777216
measure: walkers.asset.in_flight_bytes [0, 0, 0, 0]
measure: walkers.asset.cancelled 0
measure: walkers.asset.at_tag_peak.charged_bytes 14269588
measure: walkers.asset.at_tag_peak.in_flight_bytes 2377920
published: 21234811713644614,443480188788638602,485613204932894969,527264936373007322,1196794284185587802,1344530893364553763,2094721016970088350,2477411600849131291,3147502121309341796,3763716235350616331,3906133605758375542,4102963709685881224,4119464612192883136,4333128310430382419,4492062357388487939,4799817278729265358,5012878664117032299,5086309529153873260,5141432855831850458,5574713771716919700,5648489256187634167,5816782734100537839,5839056399038510321,6052702083449523012,6175007287622185896,6451233382556948505,6988868600148599416,7308318238869791893,8342327659487536184,8502287712286899856,9062873469015718337,9296017802629048829,9390905737153191797,9413333533342531161,9689627113690161942,10378126787842380273,10490639562711839655,10576174433812790253,10660218663078844331,11011313617743734645,11153646576921639554,11630589975967330069,11638646680056361686,11762799381453435173,12253616114562355216,12300908330333488275,12353722668272192432,12603788460362568616,12751577243083832333,13031537015320202872,13289830038059855068,13638326250086500971,13873834988452023975,13965454023836062174,14414681999228129009,14495105637859441366,14941309258925134049,14959800389857236607,15540114623426002571,15758482278505685498,15946867336391843101,15976444012524537828,16244912530598092855,16257584343723006273,16372443771478875736,16402122349187180901,16427957979804400045,16560017993993147640,16923718706192975423,17158339143603245992,17448841703049491432,17803070658282866100,17954717417585090260
measure: walkers.loader.anim::clip.calls 3
measure: walkers.loader.anim::clip.longest_us 21.8
measure: walkers.loader.anim::clip.longest_bytes 23558
measure: walkers.loader.anim::skeleton.calls 1
measure: walkers.loader.anim::skeleton.longest_us 3.5
measure: walkers.loader.anim::skeleton.longest_bytes 485
measure: walkers.loader.anim::state_machine.calls 1
measure: walkers.loader.anim::state_machine.longest_us 13.5
measure: walkers.loader.anim::state_machine.longest_bytes 162
measure: walkers.loader.physics::collision_mesh.calls 16
measure: walkers.loader.physics::collision_mesh.longest_us 23075.0
measure: walkers.loader.physics::collision_mesh.longest_bytes 792640
measure: walkers.loader.presentation::render_clip.calls 3
measure: walkers.loader.presentation::render_clip.longest_us 54.8
measure: walkers.loader.presentation::render_clip.longest_bytes 107541
measure: walkers.loader.presentation::render_skeleton.calls 1
measure: walkers.loader.presentation::render_skeleton.longest_us 8.0
measure: walkers.loader.presentation::render_skeleton.longest_bytes 5000
measure: walkers.loader.region_layout.calls 1
measure: walkers.loader.region_layout.longest_us 6.1
measure: walkers.loader.region_layout.longest_bytes 532
measure: walkers.loader.render::material.calls 1
measure: walkers.loader.render::material.longest_us 12.0
measure: walkers.loader.render::material.longest_bytes 108
measure: walkers.loader.render::mesh.calls 1
measure: walkers.loader.render::mesh.longest_us 164.4
measure: walkers.loader.render::mesh.longest_bytes 217468
measure: walkers.loader.render::static_block.calls 16
measure: walkers.loader.render::static_block.longest_us 14.5
measure: walkers.loader.render::static_block.longest_bytes 12
measure: walkers.loader.terrain::height_tile.calls 16
measure: walkers.loader.terrain::height_tile.longest_us 116.0
measure: walkers.loader.terrain::height_tile.longest_bytes 66580
measure: walkers.pool.DynamicSlots.capacity 50064
measure: walkers.pool.DynamicSlots.peak 256
measure: walkers.pool.StaticSlots.capacity 450000
measure: walkers.pool.StaticSlots.peak 0
measure: walkers.pool.MeshRecords.capacity 1024
measure: walkers.pool.MeshRecords.peak 3
measure: walkers.pool.Clusters.capacity 16384
measure: walkers.pool.Clusters.peak 112
measure: walkers.pool.Vertices.capacity 1048576
measure: walkers.pool.Vertices.peak 4864
measure: walkers.pool.IndexBytes.capacity 4194304
measure: walkers.pool.IndexBytes.peak 21504
measure: walkers.pool.SkinVertices.capacity 131072
measure: walkers.pool.SkinVertices.peak 4864
measure: walkers.pool.Materials.capacity 256
measure: walkers.pool.Materials.peak 1
measure: walkers.pool.Textures.capacity 2
measure: walkers.pool.Textures.peak 2
measure: walkers.pool.TextureBytes.capacity 8
measure: walkers.pool.TextureBytes.peak 8
measure: walkers.pool.Samplers.capacity 32
measure: walkers.pool.Samplers.peak 1
measure: walkers.pool.Entries.capacity 131072
measure: walkers.pool.Entries.peak 20608
measure: walkers.pool.SkinnedVertices.capacity 1245184
measure: walkers.pool.SkinnedVertices.peak 1245184
measure: walkers.pool.PaletteBones.capacity 16384
measure: walkers.pool.PaletteBones.peak 16384
measure: walkers.pool.ArrivalBytes.capacity 6291456
measure: walkers.pool.ArrivalBytes.peak 218872
measure: walkers.pool.Lights.capacity 256
measure: walkers.pool.Lights.peak 16
measure: walkers.pool.DynamicSlots.used [null, 0, 256, 256]
measure: walkers.pool.StaticSlots.used [null, 0, 0, 0]
measure: walkers.pool.Textures.used [null, 2, 2, 2]
measure: walkers.pool.TextureBytes.used [null, 8, 8, 8]
measure: walkers.static_slots.highest [null, 0, 0, 0]
measure: walkers.compacted.Pipeline(0).capacity 524288
measure: walkers.compacted.Pipeline(0).peak 0
measure: walkers.compacted.Pipeline(1).capacity 524288
measure: walkers.compacted.Pipeline(1).peak 0
measure: walkers.compacted.Pipeline(2).capacity 524288
measure: walkers.compacted.Pipeline(2).peak 0
measure: walkers.compacted.Pipeline(3).capacity 524288
measure: walkers.compacted.Pipeline(3).peak 0
measure: walkers.compacted.Pipeline(4).capacity 1835008
measure: walkers.compacted.Pipeline(4).peak 1318912
measure: walkers.terrain.Tiles.capacity 64
measure: walkers.terrain.Tiles.peak 16
measure: walkers.terrain.Table.capacity 64
measure: walkers.terrain.Table.peak 16
measure: walkers.terrain.Staging.capacity 4
measure: walkers.terrain.Staging.peak 2
measure: walkers.terrain.tiles.used 16
measure: walkers.device_set.renderer.device_bytes 180141168
measure: walkers.device_set.renderer.upload_bytes 27406320
measure: walkers.device_set.renderer.readback_bytes 288
measure: walkers.device_set.renderer.image_bytes 65484
measure: walkers.device_set.terrain.device_bytes 4261120
measure: walkers.device_set.terrain.upload_bytes 267344
measure: walkers.device_set.graph.block_bytes 241696768
measure: walkers.device_set.graph.image_bytes 0
measure: walkers.device_set.client.image_bytes 29491200
measure: walkers.device_set.graph.blocks 2
measure: walkers.device_set.client.images 2
measure: walkers.device_set.graph.memoryless_images 0
measure: walkers.device_set.sum 483329692
test the_walkers_cross_their_terrain ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 6 filtered out; finished in 7.26s

measure: walkers.measured_process_s 7.3
measure: walkers.footprint not read: the system's tool starts its child without the variables the Vulkan loader is found by
measure: walkers.asset.at_tag_peak.anim::clip.assets 3
measure: walkers.asset.at_tag_peak.anim::clip.cooked_bytes 53426
measure: walkers.asset.at_tag_peak.anim::skeleton.assets 1
measure: walkers.asset.at_tag_peak.anim::skeleton.cooked_bytes 485
measure: walkers.asset.at_tag_peak.anim::state_machine.assets 1
measure: walkers.asset.at_tag_peak.anim::state_machine.cooked_bytes 162
measure: walkers.asset.at_tag_peak.physics::collision_mesh.assets 13
measure: walkers.asset.at_tag_peak.physics::collision_mesh.cooked_bytes 10304320
measure: walkers.asset.at_tag_peak.presentation::render_clip.assets 3
measure: walkers.asset.at_tag_peak.presentation::render_clip.cooked_bytes 243775
measure: walkers.asset.at_tag_peak.presentation::render_skeleton.assets 1
measure: walkers.asset.at_tag_peak.presentation::render_skeleton.cooked_bytes 5000
measure: walkers.asset.at_tag_peak.region_baseline.assets 16
measure: walkers.asset.at_tag_peak.region_baseline.cooked_bytes 920
measure: walkers.asset.at_tag_peak.region_layout.assets 1
measure: walkers.asset.at_tag_peak.region_layout.cooked_bytes 532
measure: walkers.asset.at_tag_peak.render::material.assets 1
measure: walkers.asset.at_tag_peak.render::material.cooked_bytes 108
measure: walkers.asset.at_tag_peak.render::mesh.assets 1
measure: walkers.asset.at_tag_peak.render::mesh.cooked_bytes 217468
measure: walkers.asset.at_tag_peak.render::static_block.assets 16
measure: walkers.asset.at_tag_peak.render::static_block.cooked_bytes 192
measure: walkers.asset.at_tag_peak.terrain::height_tile.assets 16
measure: walkers.asset.at_tag_peak.terrain::height_tile.cooked_bytes 1065280
measure: walkers.asset.at_tag_peak.cooked_bytes 11891668
measure: walkers.asset.at_tag_peak.charged_beside_them 2377920
measure: walkers.kind.anim::clip.cooked_bytes 23558
measure: walkers.kind.anim::clip.held_bytes 23632
measure: walkers.kind.anim::clip.most_bytes 23632
measure: walkers.kind.anim::clip.held_factor 1.00
measure: walkers.kind.anim::clip.most_factor 1.00
measure: walkers.kind.anim::clip.calls 21115
measure: walkers.kind.anim::skeleton.cooked_bytes 485
measure: walkers.kind.anim::skeleton.held_bytes 2584
measure: walkers.kind.anim::skeleton.most_bytes 2584
measure: walkers.kind.anim::skeleton.held_factor 5.33
measure: walkers.kind.anim::skeleton.most_factor 5.33
measure: walkers.kind.anim::skeleton.calls 357887
measure: walkers.kind.anim::state_machine.cooked_bytes 162
measure: walkers.kind.anim::state_machine.held_bytes 392
measure: walkers.kind.anim::state_machine.most_bytes 392
measure: walkers.kind.anim::state_machine.held_factor 2.42
measure: walkers.kind.anim::state_machine.most_factor 2.42
measure: walkers.kind.anim::state_machine.calls 378433
measure: walkers.kind.physics::collision_mesh.cooked_bytes 792640
measure: walkers.kind.physics::collision_mesh.held_bytes 5773688
measure: walkers.kind.physics::collision_mesh.most_bytes 14162232
measure: walkers.kind.physics::collision_mesh.held_factor 7.28
measure: walkers.kind.physics::collision_mesh.most_factor 17.87
measure: walkers.kind.physics::collision_mesh.calls 23
measure: walkers.kind.presentation::render_clip.cooked_bytes 107541
measure: walkers.kind.presentation::render_clip.held_bytes 107584
measure: walkers.kind.presentation::render_clip.most_bytes 107584
measure: walkers.kind.presentation::render_clip.held_factor 1.00
measure: walkers.kind.presentation::render_clip.most_factor 1.00
measure: walkers.kind.presentation::render_clip.calls 4387
measure: walkers.kind.presentation::render_skeleton.cooked_bytes 5000
measure: walkers.kind.presentation::render_skeleton.held_bytes 5160
measure: walkers.kind.presentation::render_skeleton.most_bytes 11264
measure: walkers.kind.presentation::render_skeleton.held_factor 1.03
measure: walkers.kind.presentation::render_skeleton.most_factor 2.25
measure: walkers.kind.presentation::render_skeleton.calls 52681
measure: walkers.kind.region_baseline.cooked_bytes 80
measure: walkers.kind.region_baseline.held_bytes 376
measure: walkers.kind.region_baseline.most_bytes 376
measure: walkers.kind.region_baseline.held_factor 4.70
measure: walkers.kind.region_baseline.most_factor 4.70
measure: walkers.kind.region_baseline.calls 599384
measure: walkers.kind.region_layout.cooked_bytes 532
measure: walkers.kind.region_layout.held_bytes 560
measure: walkers.kind.region_layout.most_bytes 1184
measure: walkers.kind.region_layout.held_factor 1.05
measure: walkers.kind.region_layout.most_factor 2.23
measure: walkers.kind.region_layout.calls 302942
measure: walkers.kind.render::material.cooked_bytes 108
measure: walkers.kind.render::material.held_bytes 136
measure: walkers.kind.render::material.most_bytes 136
measure: walkers.kind.render::material.held_factor 1.26
measure: walkers.kind.render::material.most_factor 1.26
measure: walkers.kind.render::material.calls 1232021
measure: walkers.kind.render::mesh.cooked_bytes 217468
measure: walkers.kind.render::mesh.held_bytes 351008
measure: walkers.kind.render::mesh.most_bytes 351008
measure: walkers.kind.render::mesh.held_factor 1.61
measure: walkers.kind.render::mesh.most_factor 1.61
measure: walkers.kind.render::mesh.calls 1605
measure: walkers.kind.render::static_block.cooked_bytes 12
measure: walkers.kind.render::static_block.held_bytes 64
measure: walkers.kind.render::static_block.most_bytes 64
measure: walkers.kind.render::static_block.held_factor 5.33
measure: walkers.kind.render::static_block.most_factor 5.33
measure: walkers.kind.render::static_block.calls 1427400
measure: walkers.kind.terrain::height_tile.cooked_bytes 66580
measure: walkers.kind.terrain::height_tile.held_bytes 66620
measure: walkers.kind.terrain::height_tile.most_bytes 66620
measure: walkers.kind.terrain::height_tile.held_factor 1.00
measure: walkers.kind.terrain::height_tile.most_factor 1.00
measure: walkers.kind.terrain::height_tile.calls 11901
test the_walkers_cross_their_terrain ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 6 filtered out; finished in 12.26s


running 1 test
measure: streaming.pack_bytes 4673313
measure: streaming.cook_s 0.1

running 1 test

measure: task_role TASK_FOREGROUND_APPLICATION (set returned 0, get returned 0), user-interactive priority 47
measure: frame_workers 4
measure: device.backend vulkan
measure: device.adapter Apple M1
measure: device.driver KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89)
measure: device.coherent_host_memory true
measure: streaming.scene SceneDesc { static_instances: 450000, mesh_records: 1024, clusters: 16384, vertices: 1048576, index_bytes: 4194304, skin_vertices: 131072, materials: 256, textures: 2, texture_bytes: 8, entries: 131072, triangles: [524288, 524288, 524288, 524288, 1835008, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], skinned_vertices: 1245184, palette_bones: 16384, arrival_bytes: 6291456, texture_lanes: 1, heap: HeapLayout { caller: 2, transients: 0 }, shaders: None }
measure: streaming.scene.dynamic_instances 50064
measure: streaming.scene.lights 256
measure: streaming.event.readmission.readmitted 1
measure: streaming.event.readmission.readmitted_bytes 11136
measure: streaming.event.readmission.first_admission_bytes 11136
measure: streaming.event.readmission.admitted_bytes 4441472
measure: streaming.event.readmission.frames_from_the_move_to_the_turn 1
measure: streaming.event.readmission.frames_undrawn 0
measure: streaming.event.readmission.frames_from_the_move_to_none_pending 2
measure: streaming.event.turn_longest_us 781.1
measure: streaming.camera.pivot [0, 0, 0]
measure: streaming.camera.distance 14
measure: streaming.camera.extent 2560 x 1440
measure: streaming.readings ["built", "one region", "ring full", "crossed", "readmitted"]
measure: streaming.regions.loaded [0, 1, 25, 30, 30]
measure: streaming.regions.let_go [0, 0, 0, 0, 0]
measure: streaming.regions.resident_peak [0, 1, 25, 30, 30]
measure: streaming.regions.resident_peak.budget 64
measure: streaming.regions.entered_a_step.budget 1
measure: streaming.regions.most_loaded 30
measure: streaming.regions.ever_loaded 30
measure: streaming.admissions 30
measure: streaming.admissions.of_a_region_held_before 0
measure: streaming.releases 0
measure: streaming.frames 123
measure: streaming.collision.bound [0, 0, 0, 0, 0]
measure: streaming.collision.largest_cooked_bytes [0, 0, 0, 0, 0]
measure: streaming.collision.largest_cooked_bytes.budget 1048576
held: built 
held: one_region 8134785023421475877
held: ring_full 762761324606538644,1963222408737408542,2343916213010972775,3003457330599075645,3246405457247943576,4513143595643765074,4976443938895556761,5649300236166393799,7013443456450543486,8134785023421475877,8250867594771474813,8367818368753693641,8552370404004427263,8754877721416424004,9043915958808035534,10338245191257538672,11580887528641769527,11814335827051420277,14399023322095010211,15480258847678801843,15495388329497385356,15518916532362972592,16634033953522658961,17129959495561674345,17317193061035869515
held: crossed 762761324606538644,1963222408737408542,2343916213010972775,3003457330599075645,3246405457247943576,4513143595643765074,4621624970583242495,4976443938895556761,5649300236166393799,5923285669547793298,7013443456450543486,8134785023421475877,8250867594771474813,8367818368753693641,8552370404004427263,8754877721416424004,9043915958808035534,10338245191257538672,11580887528641769527,11814335827051420277,13396569079391912079,13829053553322955209,14399023322095010211,15480258847678801843,15495388329497385356,15518916532362972592,16544554144023077997,16634033953522658961,17129959495561674345,17317193061035869515
held: readmitted 762761324606538644,1963222408737408542,2343916213010972775,3003457330599075645,3246405457247943576,4513143595643765074,4621624970583242495,4976443938895556761,5649300236166393799,5923285669547793298,7013443456450543486,8134785023421475877,8250867594771474813,8367818368753693641,8552370404004427263,8754877721416424004,9043915958808035534,10338245191257538672,11580887528641769527,11814335827051420277,13396569079391912079,13829053553322955209,14399023322095010211,15480258847678801843,15495388329497385356,15518916532362972592,16544554144023077997,16634033953522658961,17129959495561674345,17317193061035869515
measure: streaming.tag.Untagged.bytes [8386567, 8840443, 10661189, 11316350, 11319957]
measure: streaming.tag.Untagged.quotient [null, 226938, 87486, 94510, 94626]
measure: streaming.tag.Untagged.greatest_quotient 226938
measure: streaming.tag.Untagged.greatest_quotient.budget none
measure: streaming.tag.Untagged.peak_bytes 11620002
measure: streaming.tag.Untagged.peak_regions 30
measure: streaming.tag.Task.bytes [42600, 43844, 38788, 38788, 38788]
measure: streaming.tag.Task.quotient [null, 622, 0, 0, 0]
measure: streaming.tag.Task.greatest_quotient 622
measure: streaming.tag.Task.greatest_quotient.budget none
measure: streaming.tag.Task.peak_bytes 134532
measure: streaming.tag.Task.peak_regions 0
measure: streaming.tag.Asset.bytes [55440, 4704060, 5858080, 6132364, 6131524]
measure: streaming.tag.Asset.quotient [null, 2324310, 223179, 196030, 196003]
measure: streaming.tag.Asset.greatest_quotient 2324310
measure: streaming.tag.Asset.greatest_quotient.budget 8388608
measure: streaming.tag.Asset.peak_bytes 6137084
measure: streaming.tag.Asset.peak_regions 25
measure: streaming.tag.Io.bytes [192, 192, 192, 192, 192]
measure: streaming.tag.Io.quotient [null, 0, 0, 0, 0]
measure: streaming.tag.Io.greatest_quotient 0
measure: streaming.tag.Io.greatest_quotient.budget none
measure: streaming.tag.Io.peak_bytes 2112164
measure: streaming.tag.Io.peak_regions 0
measure: streaming.tags.set_by_nothing ["Ecs", "Sim", "Physics", "Anim", "Net", "Persist", "Render", "Presentation", "Audio", "Ui", "Game", "Tools"]
measure: streaming.tags.sum.peak_bytes 17790914
measure: streaming.tags.sum.peak_regions 30
measure: streaming.tags.sum.at_peak.Untagged 11620002
measure: streaming.tags.sum.at_peak.Task 39196
measure: streaming.tags.sum.at_peak.Asset 6131524
measure: streaming.tags.sum.at_peak.Io 192
measure: streaming.sampler.samples 8133
measure: streaming.sampler.mean_gap_us 316.1
measure: streaming.sampler.longest_gap_us 2335.8
measure: streaming.asset.resident_bytes [2068, 2556298, 3448648, 3666642, 3666642]
measure: streaming.asset.charged_peak 3666642
measure: streaming.asset.charged_peak.budget 100663296
measure: streaming.asset.in_flight_peak 2546664
measure: streaming.asset.in_flight_peak.budget 16777216
measure: streaming.asset.in_flight_bytes [0, 0, 0, 0, 0]
measure: streaming.asset.cancelled 0
measure: streaming.asset.at_tag_peak.charged_bytes 3666642
measure: streaming.asset.at_tag_peak.in_flight_bytes 0
published: 153503594376261165,177026217268899870,239750929286750366,375532317343091694,547485327493898641,622507631568902506,684003169403516873,796935025245651746,895833681455453190,930731152805605508,942386349835639362,947821266448724819,1006029397595429853,1006403718941051811,1075546059551005537,1167257755622567659,1209336660702406096,1846459849274256591,1874959382102502331,1887842715132607619,1903730863556955779,2000963945619990359,2042306558451821595,2134858572919301255,2421486521256595431,2531385628991370428,2568741246830701812,2862321979016477283,2866233807169697831,3025960615728857232,3061119382361320036,3098068771822868067,3141687634134727550,3304960166629059392,3458942032436460001,3609026442901233321,3611736006127950970,3631133887666073042,3655992773635714393,3681005902836725985,4096158255347972513,4108053604297361139,4161925784497575442,4236491221436956995,4302576472798353676,4311800810228720814,4317101886648502939,4362924931472583293,4633714340142285852,4651107702272161554,4728119506928508481,4927702464658410981,4937550128779842854,4941599852633150485,4997227531609550898,5176616113740751948,5190811869224446129,5205153683233840618,5279497221949217068,5327972609418491019,5456858535612323609,5768454520275615999,5835557194428567633,5897829291162015708,6234083947816075469,6253239748985659719,6271603755197959730,6642127451763197155,6655404034622472891,6656719645988898964,6775785226458210550,6813798507448365094,6821729090240981992,6845427618866432081,6878158407108401686,6886491580965876956,6942310757164448733,7024609213160818489,7184520435667045068,7266802094059183738,7354714548770753584,7392114922967768162,7477204284159579521,7514565607335903643,7535029099411102285,7562547378420713675,7592799153481435312,7736249745787809702,7906932577398511778,8002525374442778520,8107962499599853779,8349403321999243674,8523798338183705633,8582106933118390676,8676220415810691713,8704480273496409740,8914380199220105661,8959754085903462839,8986905792306989806,9225629151623252101,9249777497422854596,9255757202507551201,9311393497984237691,9320184033995947829,9677755453695757712,9720673480698801343,9832680517063035231,10013181989320032956,10049202804727065205,10063894180369857442,10201801613908491190,10270674000862715836,10274554407591066593,10301627985974517276,10446593233171692370,10459509544398871835,10832998903841056368,10971357706785813490,11165463857483578156,11384948667184619355,11422744637718815938,11435332961954798814,11512458745237791573,11596869513463370021,11599847433573331531,11681311453924641804,11704784497452736806,11938231315669527165,12052634432403247425,12067403227797345596,12146192592753961236,12243354962191913771,12417747223662491876,12428866754533864191,12479886177134245291,12563348212136879635,12616760673048571317,13394321187577135126,13434630100556888256,13551705691927248571,13622257685026231778,13710538638113672574,13993548086519505327,14089297955846999850,14188557923372062389,14318563652999719448,14373118650312466224,14521111502579597844,14546267870447331511,14579424234583045615,14623138124467615887,14630366126741779783,14640240644330266758,14735950943769740584,14886757974728844279,14941462573523470477,14988270727864943829,15387063287414475488,15485016126387456759,15523808939056274909,15546753748764979785,15619133599071549435,15646846627098841438,15749068379369477034,15752499355900875059,15816067385780226845,15902458081254251419,16116246547636218800,16238301777489866016,16248022345369731494,16306914367009717423,16419965596263564849,16481158344615240030,16834480873749473483,16896052573611128773,16908026814771061895,16920602209886971498,17158339143603245992,17379578965753554185,17664684258615371420,17665526501473378697,17676359288230676862,17681078101348454199,17913181683597000111,18149361375741979471,18161428332856555388,18195238447625983333,18205046124082909703,18381598020676888116
measure: streaming.loader.region_layout.calls 1
measure: streaming.loader.region_layout.longest_us 9.6
measure: streaming.loader.region_layout.longest_bytes 2068
measure: streaming.loader.render::material.calls 64
measure: streaming.loader.render::material.longest_us 5.3
measure: streaming.loader.render::material.longest_bytes 108
measure: streaming.loader.render::mesh.calls 64
measure: streaming.loader.render::mesh.longest_us 146.0
measure: streaming.loader.render::mesh.longest_bytes 39600
measure: streaming.loader.render::static_block.calls 30
measure: streaming.loader.render::static_block.longest_us 267.1
measure: streaming.loader.render::static_block.longest_bytes 45060
measure: streaming.pool.DynamicSlots.capacity 50064
measure: streaming.pool.DynamicSlots.peak 2112
measure: streaming.pool.StaticSlots.capacity 450000
measure: streaming.pool.StaticSlots.peak 19536
measure: streaming.pool.MeshRecords.capacity 1024
measure: streaming.pool.MeshRecords.peak 448
measure: streaming.pool.Clusters.capacity 16384
measure: streaming.pool.Clusters.peak 1216
measure: streaming.pool.Vertices.capacity 1048576
measure: streaming.pool.Vertices.peak 71552
measure: streaming.pool.IndexBytes.capacity 4194304
measure: streaming.pool.IndexBytes.peak 224256
measure: streaming.pool.SkinVertices.capacity 131072
measure: streaming.pool.SkinVertices.peak 0
measure: streaming.pool.Materials.capacity 256
measure: streaming.pool.Materials.peak 64
measure: streaming.pool.Textures.capacity 2
measure: streaming.pool.Textures.peak 2
measure: streaming.pool.TextureBytes.capacity 8
measure: streaming.pool.TextureBytes.peak 8
measure: streaming.pool.Samplers.capacity 32
measure: streaming.pool.Samplers.peak 1
measure: streaming.pool.Entries.capacity 131072
measure: streaming.pool.Entries.peak 9650
measure: streaming.pool.SkinnedVertices.capacity 1245184
measure: streaming.pool.SkinnedVertices.peak 0
measure: streaming.pool.PaletteBones.capacity 16384
measure: streaming.pool.PaletteBones.peak 0
measure: streaming.pool.ArrivalBytes.capacity 6291456
measure: streaming.pool.ArrivalBytes.peak 2604048
measure: streaming.pool.Lights.capacity 256
measure: streaming.pool.Lights.peak 0
measure: streaming.pool.DynamicSlots.used [null, 96, 1716, 2112, 2112]
measure: streaming.pool.StaticSlots.used [null, 928, 15708, 19536, 19536]
measure: streaming.pool.Textures.used [null, 2, 2, 2, 2]
measure: streaming.pool.TextureBytes.used [null, 8, 8, 8, 8]
measure: streaming.static_slots.highest [null, 928, 15708, 19536, 19536]
measure: streaming.compacted.Pipeline(0).capacity 524288
measure: streaming.compacted.Pipeline(0).peak 52688
measure: streaming.compacted.Pipeline(1).capacity 524288
measure: streaming.compacted.Pipeline(1).peak 49024
measure: streaming.compacted.Pipeline(2).capacity 524288
measure: streaming.compacted.Pipeline(2).peak 59504
measure: streaming.compacted.Pipeline(3).capacity 524288
measure: streaming.compacted.Pipeline(3).peak 46656
measure: streaming.compacted.Pipeline(4).capacity 1835008
measure: streaming.compacted.Pipeline(4).peak 0
measure: streaming.terrain.Tiles.capacity 64
measure: streaming.terrain.Tiles.peak 0
measure: streaming.terrain.Table.capacity 64
measure: streaming.terrain.Table.peak 0
measure: streaming.terrain.Staging.capacity 4
measure: streaming.terrain.Staging.peak 0
measure: streaming.terrain.tiles.used 0
measure: streaming.device_set.renderer.device_bytes 180141168
measure: streaming.device_set.renderer.upload_bytes 27406320
measure: streaming.device_set.renderer.readback_bytes 288
measure: streaming.device_set.renderer.image_bytes 65484
measure: streaming.device_set.terrain.device_bytes 4261120
measure: streaming.device_set.terrain.upload_bytes 267344
measure: streaming.device_set.graph.block_bytes 241696768
measure: streaming.device_set.graph.image_bytes 0
measure: streaming.device_set.client.image_bytes 29491200
measure: streaming.device_set.graph.blocks 2
measure: streaming.device_set.client.images 2
measure: streaming.device_set.graph.memoryless_images 0
measure: streaming.device_set.sum 483329692
measure: streaming.event.held_back.frames_until_the_turn 1
measure: streaming.event.held_back.frames_drawn_until_the_turn 1
measure: streaming.event.held_back.frames_undrawn_after_the_turn 0
test a_migrant_widens_a_region_of_streaming ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 6 filtered out; finished in 2.73s

measure: streaming.measured_process_s 2.8
measure: streaming.footprint not read: the system's tool starts its child without the variables the Vulkan loader is found by
measure: streaming.asset.at_tag_peak.region_baseline.assets 30
measure: streaming.asset.at_tag_peak.region_baseline.cooked_bytes 171142
measure: streaming.asset.at_tag_peak.region_layout.assets 1
measure: streaming.asset.at_tag_peak.region_layout.cooked_bytes 2068
measure: streaming.asset.at_tag_peak.render::material.assets 64
measure: streaming.asset.at_tag_peak.render::material.cooked_bytes 6912
measure: streaming.asset.at_tag_peak.render::mesh.assets 64
measure: streaming.asset.at_tag_peak.render::mesh.cooked_bytes 2534400
measure: streaming.asset.at_tag_peak.render::static_block.assets 30
measure: streaming.asset.at_tag_peak.render::static_block.cooked_bytes 952120
measure: streaming.asset.at_tag_peak.cooked_bytes 3666642
measure: streaming.asset.at_tag_peak.charged_beside_them 0
measure: streaming.kind.region_baseline.cooked_bytes 9870
measure: streaming.kind.region_baseline.held_bytes 12820
measure: streaming.kind.region_baseline.most_bytes 12820
measure: streaming.kind.region_baseline.held_factor 1.30
measure: streaming.kind.region_baseline.most_factor 1.30
measure: streaming.kind.region_baseline.calls 40962
measure: streaming.kind.region_layout.cooked_bytes 2068
measure: streaming.kind.region_layout.held_bytes 2096
measure: streaming.kind.region_layout.most_bytes 3872
measure: streaming.kind.region_layout.held_factor 1.01
measure: streaming.kind.region_layout.most_factor 1.87
measure: streaming.kind.region_layout.calls 87401
measure: streaming.kind.render::material.cooked_bytes 108
measure: streaming.kind.render::material.held_bytes 136
measure: streaming.kind.render::material.most_bytes 136
measure: streaming.kind.render::material.held_factor 1.26
measure: streaming.kind.render::material.most_factor 1.26
measure: streaming.kind.render::material.calls 1227865
measure: streaming.kind.render::mesh.cooked_bytes 39600
measure: streaming.kind.render::mesh.held_bytes 69712
measure: streaming.kind.render::mesh.most_bytes 69712
measure: streaming.kind.render::mesh.held_factor 1.76
measure: streaming.kind.render::mesh.most_factor 1.76
measure: streaming.kind.render::mesh.calls 11197
measure: streaming.kind.render::static_block.cooked_bytes 45060
measure: streaming.kind.render::static_block.held_bytes 49728
measure: streaming.kind.render::static_block.most_bytes 50168
measure: streaming.kind.render::static_block.held_factor 1.10
measure: streaming.kind.render::static_block.most_factor 1.11
measure: streaming.kind.render::static_block.calls 5618
test a_migrant_widens_a_region_of_streaming ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 6 filtered out; finished in 3.86s
```
