# scene-frame under metal, apple-m1, 2026-12-24 (a GPU of 8 cores and 16 GiB of memory)

Milestone 3's criteria 1(c) and 5(b): the client binary's fixed-frame runs over cooked packs, of 600 frames over the reduced scene once its region has loaded and of 150 of the walk's from the join over the characters on the terrain, under every validator of the backend with their canaries first, each run's last frame read back and held to the host's. Threshold: both comparisons hold, each canary is heard and nothing else is said, or no file is written (milestone 3 plan, section 4, criteria 1(c) and 5(b)).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 4 frame workers, the default executor's |
| Commit | `40a579d76f66` |
| Profile | release |
| Command | `cargo xtask measure scene-frame --out .../files`, which ran `target/release/lactose-app-client --shaders .../target/measure/shaders/shaders --cache .../target/measure/scene-frame/metal-streamed.cache --backend metal --packs .../target/measure/scene-frame/packs --region 12845299639868734099 --fixed 600 .../target/measure/scene-frame/metal-streamed.dump`, then `target/release/lactose-app-client --shaders .../target/measure/shaders/shaders --cache .../target/measure/scene-frame/metal-walk.cache --backend metal --packs .../target/measure/scene-frame/walk/packs --region 17464060706807557751 --walk --fixed 150 .../target/measure/scene-frame/metal-walk.dump` |
| Load average | 2.43 2.02 1.84 before, 2.11 1.97 1.82 after |
| Device | Apple M1 |
| Driver | Metal, macos 27.2.1's own, `--backend metal` |
| Validation | Metal's API and shader validation, each canary run in a process of its own first |
| Presentation | a window, the present thread drawing each frame's offscreen target to the swapchain's image; the display held awake by the caller |
| Environment | `MTL_DEBUG_LAYER=1`, `MTL_DEBUG_LAYER_WARNING_MODE=nslog`, `MTL_SHADER_VALIDATION=1`, `MTL_SHADER_VALIDATION_REPORT_TO_STDERR=1` |
| Machine's memory | 16 GiB |
| GPU's dedicated memory | none, unified |
| GPU's cores | 8 |
| Power source | mains, at each of 2 samples |
| Power and thermal caps | none, at each of 2 samples |
| Power and thermal state | low-power mode off, at each of 2 samples |
| Comparison | over `reduced` a pixel surely drawn or surely clear is the reference's exactly or the run fails, and one within a quarter of a pixel of an edge is one of the colours that meet there; over `walkers` a pixel within that margin is not compared, and another is the host's within 2 of 255 in each channel or the run fails; a walker's vertex is the host's within 32 units of position and 48 of normal |

## Figures

| Figure | Value |
|---|---|
| `canary.metal_api` | heard `missing Buffer binding at index 0` |
| `canary.metal_shader` | heard `Invalid store in 'device' or 'constant' address space at offset 4194304, executing compute function: "canary"` |
| `reduced.run` | exit status: 0 |
| `reduced.frames` | 606 |
| `reduced.frames_before_the_load` | 6 |
| `reduced.frames_from_the_load` | 600 |
| `reduced.packs` | 1 |
| `reduced.pixels_compared` | 194018 |
| `reduced.pixels_within_the_margin` | 2590 |
| `reduced.greatest_difference` | 0 |
| `reduced.instances_held` | 64 |
| `reduced.messages` | 0 |
| `reduced.validator_messages` | 0 |
| `reduced.driver_lines` | 0 |
| `walkers.run` | exit status: 0 |
| `walkers.frames` | 210 |
| `walkers.joined_at_frame` | 60 |
| `walkers.frames_from_the_join` | 150 |
| `walkers.packs` | 2 |
| `walkers.pixels_compared` | 2797632 |
| `walkers.pixels_within_the_margin` | 348096 |
| `walkers.greatest_difference` | 1 |
| `walkers.characters_held` | 256 |
| `walkers.vertices_held` | 1245184 |
| `walkers.greatest_position_units` | 5.980399194940953 |
| `walkers.greatest_normal_units` | 3.8129682559319678 |
| `walkers.characters_seen` | 66 |
| `walkers.pixels_lit` | 1707985 |
| `walkers.messages` | 0 |
| `walkers.validator_messages` | 0 |
| `walkers.driver_lines` | 0 |

## Output

```text
tools/xtask/metal/pipelines.swift --canary api: heard `missing Buffer binding at index 0`
tools/xtask/metal/pipelines.swift --canary shader: heard `Invalid store in 'device' or 'constant' address space at offset 4194304, executing compute function: "canary"`
lactose-app-client reduced: passed
gpu: lactose-app-client, its standard output in full:
Outcome { packs: 1, frames: 606, drew: 244, held: 0, shed: 0, dropped: 362, busy: 0, joined: None, counts: Some(Counts { drawn: 12803, clear: 181215, margin: 2590 }), surely: Some([342, 214, 345, 215, 345, 213, 344, 214, 293, 183, 299, 180, 296, 180, 299, 178, 275, 177, 272, 173, 271, 176, 270, 172, 276, 153, 264, 171, 235, 152, 264, 156, 232, 139, 241, 138, 108, 137, 240, 135, 214, 134, 218, 136, 218, 133, 218, 133, 198, 118, 197, 118, 196, 117, 195, 117, 183, 120, 178, 115, 175, 115, 176, 114]), walk: None, messages: 0, recoveries: 0 }
gpu: lactose-app-client, its standard error in full:
2026-12-24T06:55:50.530224Z  INFO silo.load{asset=0xee1eaa8ad626d3a8 version=0xc8358fa57e5f28ee kind=0xee1eaa8ad626d3a8 priority=255 cause="newest" bytes=52}: silo: asset=0xee1eaa8ad626d3a8 version=0xc8358fa57e5f28ee current=true generation=1
2026-12-24 07:55:50.618 lactose-app-client[71755:138491476] Metal API Validation Enabled
2026-12-24 07:55:50.618 lactose-app-client[71755:138491476] Metal GPU Validation Enabled
2026-12-24T06:55:50.633148Z  INFO lactose_app_client: DeviceInfo { backend: "metal", adapter: "Apple M1", driver: "Metal 3, Apple family 7" }
2026-12-24T06:55:50.633157Z  INFO lactose_app_client: QueueLayout { compute: Own, present: Own }
2026-12-24T06:55:50.865207Z  INFO lactose_app_client: PipelineStats { cache: Loaded, pipelines: 61, stage_hits: 0, stage_misses: 0, creation: 229.565003ms }
2026-12-24T06:55:50.877774Z  INFO silo.load{asset=0x769303a6baa58b80 version=0x70bd50c6c21bb84e kind=0x08824f8fca04a277 priority=15 cause="hold" bytes=40}: silo: asset=0x769303a6baa58b80 version=0x70bd50c6c21bb84e current=true generation=2
2026-12-24T06:55:50.884580Z  INFO silo.load{asset=0x5986a6e93baf1fec version=0x8b6c748ba979f425 kind=0x304cf2afe09fa18e priority=15 cause="dependency" bytes=108}: silo: asset=0x5986a6e93baf1fec version=0x8b6c748ba979f425 current=true generation=3
2026-12-24T06:55:50.884589Z  INFO silo.load{asset=0x768f155d3bad938f version=0x24bdf5c72b4df587 kind=0x304cf2afe09fa18e priority=15 cause="dependency" bytes=108}: silo: asset=0x768f155d3bad938f version=0x24bdf5c72b4df587 current=true generation=4
2026-12-24T06:55:50.884598Z  INFO silo.load{asset=0x8c793657181737de version=0x6213069a8eef4b34 kind=0xacd4b8de20a9b63b priority=15 cause="dependency" bytes=206}: silo: asset=0x8c793657181737de version=0x6213069a8eef4b34 current=true generation=5
2026-12-24T06:55:50.884608Z  INFO silo.load{asset=0xb4e8e8b092884122 version=0x21fb6cace764e286 kind=0xacd4b8de20a9b63b priority=15 cause="dependency" bytes=206}: silo: asset=0xb4e8e8b092884122 version=0x21fb6cace764e286 current=true generation=6
2026-12-24T06:55:50.884617Z  INFO silo.load{asset=0x2439221ad0c6cca4 version=0xf2a556702d611620 kind=0x304cf2afe09fa18e priority=15 cause="dependency" bytes=108}: silo: asset=0x2439221ad0c6cca4 version=0xf2a556702d611620 current=true generation=7
2026-12-24T06:55:50.884621Z  INFO silo.load{asset=0x80ecb65be9989a67 version=0x75ebb83ae4e67b22 kind=0xacd4b8de20a9b63b priority=15 cause="dependency" bytes=206}: silo: asset=0x80ecb65be9989a67 version=0x75ebb83ae4e67b22 current=true generation=8
2026-12-24T06:55:50.884686Z  INFO silo.load{asset=0xf131df5e369d80d6 version=0xe54138605f771dbd kind=0x304cf2afe09fa18e priority=15 cause="dependency" bytes=108}: silo: asset=0xf131df5e369d80d6 version=0xe54138605f771dbd current=true generation=9
2026-12-24T06:55:50.884689Z  INFO silo.load{asset=0xf5c92915be7359da version=0xd942a484b0905913 kind=0xacd4b8de20a9b63b priority=15 cause="dependency" bytes=206}: silo: asset=0xf5c92915be7359da version=0xd942a484b0905913 current=true generation=10
2026-12-24T06:55:50.884690Z  INFO silo.load{asset=0x2abbf58509694da3 version=0xe0712d17812fc52b kind=0x649ca87cdeec9ba1 priority=15 cause="hold" bytes=3116}: silo: asset=0x2abbf58509694da3 version=0xe0712d17812fc52b current=true generation=11
2026-12-24T06:55:52.898218Z  INFO lane{name="present"}: lactose_app_client: the present side's close: 244 calls, 60 of them began with their oldest read pending, 0 resets of a reached encoder refused
2026-12-24T06:55:52.899399Z  INFO lactose_app_client: SceneStats { admitted: 1, refused: 0, released: 0, carried: 7272, pending: 0, unresolved: 0, unskinned: 0, retags: 1, palettes: 0, palettes_dropped: 0, overflow_frames: 0, triangles_dropped: 0, clusters_dropped: 0, lights_dropped: 0 }
2026-12-24T06:55:52.899407Z  INFO lactose_app_client: MemoryReport { pools: [PoolUse { capacity: 320, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 128, used: 64, peak: 64, refused: 0 }, PoolUse { capacity: 30, used: 12, peak: 12, refused: 0 }, PoolUse { capacity: 232, used: 4, peak: 4, refused: 0 }, PoolUse { capacity: 9760, used: 16, peak: 16, refused: 0 }, PoolUse { capacity: 43072, used: 32, peak: 32, refused: 0 }, PoolUse { capacity: 9728, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 10, used: 4, peak: 4, refused: 0 }, PoolUse { capacity: 2, used: 2, peak: 2, refused: 0 }, PoolUse { capacity: 8, used: 8, peak: 8, refused: 0 }, PoolUse { capacity: 32, used: 1, peak: 1, refused: 0 }, PoolUse { capacity: 28736, used: 64, peak: 64, refused: 0 }, PoolUse { capacity: 1245184, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 16384, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 1048576, used: 0, peak: 7264, refused: 0 }, PoolUse { capacity: 256, used: 0, peak: 0, refused: 0 }], compacted: [PoolUse { capacity: 128, used: 128, peak: 128, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 1835008, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }], device_bytes: 64601248, upload_bytes: 3788144, readback_bytes: 288, image_bytes: 65484 }
2026-12-24T06:55:52.899423Z  INFO lactose_app_client: LightStats { given: 0, lit: 0, unlit: 0, dropped: 0 }
2026-12-24T06:55:52.899425Z  INFO lactose_app_client: TerrainStats { admitted: 0, refused: 0, released: 0, waited: 0, carried: 0 }
2026-12-24T06:55:52.899427Z  INFO lactose_app_client: TerrainMemory { pools: [PoolUse { capacity: 16, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 64, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 4, used: 0, peak: 0, refused: 0 }], device_bytes: 1066048, upload_bytes: 267344 }
2026-12-24T06:55:53.060388Z  INFO lactose_app_client: the last frame holds to the reference: Some(Counts { drawn: 12803, clear: 181215, margin: 2590 }), None
lactose-app-client walkers: passed
gpu: lactose-app-client, its standard output in full:
Outcome { packs: 2, frames: 210, drew: 208, held: 0, shed: 0, dropped: 2, busy: 0, joined: Some(60), counts: Some(Counts { drawn: 2437481, clear: 360151, margin: 348096 }), surely: None, walk: Some(Walk { skinned: Skinned { characters: 256, vertices: 1245184, position: 5.980399194940953, normal: 3.8129682559319678 }, terrain: 2437026, lit: 1707985, characters: 455, clear: 360151, margin: 348096, one_depth: 0, seen: 66, worst: 1, clamped: 0, steps: [175, 111] }), messages: 0, recoveries: 0 }
gpu: lactose-app-client, its standard error in full:
2026-12-24T06:55:53.135611Z  INFO silo.load{asset=0x36355fd1a0719676 version=0xeb84caaeed927244 kind=0x65522acda80ed075 priority=255 cause="newest" bytes=5000}: silo: asset=0x36355fd1a0719676 version=0xeb84caaeed927244 current=true generation=1
2026-12-24T06:55:53.135677Z  INFO silo.load{asset=0xcf9be331b430d67f version=0x95373813e7f88225 kind=0x256b6f2d7df18403 priority=255 cause="newest" bytes=82453}: silo: asset=0xcf9be331b430d67f version=0x95373813e7f88225 current=true generation=2
2026-12-24T06:55:53.135702Z  INFO silo.load{asset=0x075138aa830833da version=0x253353962d1986c1 kind=0x256b6f2d7df18403 priority=255 cause="newest" bytes=107541}: silo: asset=0x075138aa830833da version=0x253353962d1986c1 current=true generation=3
2026-12-24T06:55:53.135729Z  INFO silo.load{asset=0xaee9a6d3b41413a8 version=0x838249f3d97808dd kind=0x256b6f2d7df18403 priority=255 cause="newest" bytes=53781}: silo: asset=0xaee9a6d3b41413a8 version=0x838249f3d97808dd current=true generation=4
2026-12-24T06:55:53.135791Z  INFO silo.load{asset=0xee1eaa8ad626d3a8 version=0xbbbdc929ccf08ee9 kind=0xee1eaa8ad626d3a8 priority=255 cause="newest" bytes=532}: silo: asset=0xee1eaa8ad626d3a8 version=0xbbbdc929ccf08ee9 current=true generation=5
2026-12-24 07:55:53.190 lactose-app-client[71757:138491561] Metal API Validation Enabled
2026-12-24 07:55:53.190 lactose-app-client[71757:138491561] Metal GPU Validation Enabled
2026-12-24T06:55:53.204265Z  INFO lactose_app_client: DeviceInfo { backend: "metal", adapter: "Apple M1", driver: "Metal 3, Apple family 7" }
2026-12-24T06:55:53.204278Z  INFO lactose_app_client: QueueLayout { compute: Own, present: Own }
2026-12-24T06:55:53.338247Z  INFO lactose_app_client: PipelineStats { cache: Loaded, pipelines: 61, stage_hits: 0, stage_misses: 0, creation: 132.497418ms }
2026-12-24T06:55:53.363444Z  INFO silo.load{asset=0xdd4ea75a31ea5d1d version=0xb22c1d4ddf8b9fc4 kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0xdd4ea75a31ea5d1d version=0xb22c1d4ddf8b9fc4 current=true generation=6
2026-12-24T06:55:53.363472Z  INFO silo.load{asset=0xe3a00b5fd9cc2965 version=0x19bd89aa601e88f8 kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0xe3a00b5fd9cc2965 version=0x19bd89aa601e88f8 current=true generation=7
2026-12-24T06:55:53.363481Z  INFO silo.load{asset=0xf226bd14bc4973e8 version=0x293fead8828b57c4 kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0xf226bd14bc4973e8 version=0x293fead8828b57c4 current=true generation=8
2026-12-24T06:55:53.363490Z  INFO silo.load{asset=0xb4d951df1383ce78 version=0x7d1a800a1cda3ebf kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0xb4d951df1383ce78 version=0x7d1a800a1cda3ebf current=true generation=9
2026-12-24T06:55:53.363544Z  INFO silo.load{asset=0x75fe31a095077e90 version=0x4cccd8df5ce6a310 kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0x75fe31a095077e90 version=0x4cccd8df5ce6a310 current=true generation=10
2026-12-24T06:55:53.363571Z  INFO silo.load{asset=0x226188b99f0b571b version=0xcecb52d9c873a6b8 kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0x226188b99f0b571b version=0xcecb52d9c873a6b8 current=true generation=11
2026-12-24T06:55:53.363615Z  INFO silo.load{asset=0x82a2e0f97f277e59 version=0x84f7e3df86b7ad62 kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0x82a2e0f97f277e59 version=0x84f7e3df86b7ad62 current=true generation=12
2026-12-24T06:55:53.363632Z  INFO silo.load{asset=0x53ff8479ef468b44 version=0x073e1c8b92c089da kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0x53ff8479ef468b44 version=0x073e1c8b92c089da current=true generation=13
2026-12-24T06:55:53.363643Z  INFO silo.load{asset=0x06278ee1cdab838a version=0x28f54e3f766afd87 kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0x06278ee1cdab838a version=0x28f54e3f766afd87 current=true generation=14
2026-12-24T06:55:53.363648Z  INFO silo.load{asset=0x90068353ef4f91f1 version=0x4351d5413bbe3d5f kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0x90068353ef4f91f1 version=0x4351d5413bbe3d5f current=true generation=15
2026-12-24T06:55:53.363671Z  INFO silo.load{asset=0xe3369add800e1e58 version=0x8378bd82a29dec59 kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0xe3369add800e1e58 version=0x8378bd82a29dec59 current=true generation=16
2026-12-24T06:55:53.363684Z  INFO silo.load{asset=0x2bae2c80ce6e8864 version=0x3818eabb481daa80 kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0x2bae2c80ce6e8864 version=0x3818eabb481daa80 current=true generation=17
2026-12-24T06:55:53.363693Z  INFO silo.load{asset=0x93f0b464d0cdd7ab version=0x496b23d16f49ac43 kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0x93f0b464d0cdd7ab version=0x496b23d16f49ac43 current=true generation=18
2026-12-24T06:55:53.363704Z  INFO silo.load{asset=0x810216f0676969fd version=0xc1b6699f51f8f7aa kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0x810216f0676969fd version=0xc1b6699f51f8f7aa current=true generation=20
2026-12-24T06:55:53.363697Z  INFO silo.load{asset=0x86787885a57ee316 version=0x85a7539a5616d93c kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=80}: silo: asset=0x86787885a57ee316 version=0x85a7539a5616d93c current=true generation=19
2026-12-24T06:55:53.363726Z  INFO silo.load{asset=0x392b473d2a8c91c0 version=0xa95860ae148d7373 kind=0x08824f8fca04a277 priority=255 cause="hold" bytes=56}: silo: asset=0x392b473d2a8c91c0 version=0xa95860ae148d7373 current=true generation=21
2026-12-24T06:55:53.378213Z  INFO silo.load{asset=0xbd4511772b4a8a6b version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0xbd4511772b4a8a6b version=0x32200a4623dddbeb current=true generation=22
2026-12-24T06:55:53.378978Z  INFO silo.load{asset=0x7dc5cb6724fe79c1 version=0x8bc362197d6b9ff1 kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0x7dc5cb6724fe79c1 version=0x8bc362197d6b9ff1 current=true generation=23
2026-12-24T06:55:53.378989Z  INFO silo.load{asset=0xf7113670622145b4 version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0xf7113670622145b4 version=0x32200a4623dddbeb current=true generation=24
2026-12-24T06:55:53.379008Z  INFO silo.load{asset=0x4e63770d30aca1f7 version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0x4e63770d30aca1f7 version=0x32200a4623dddbeb current=true generation=25
2026-12-24T06:55:53.379020Z  INFO silo.load{asset=0x9ac9b67797aa7a82 version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0x9ac9b67797aa7a82 version=0x32200a4623dddbeb current=true generation=26
2026-12-24T06:55:53.379032Z  INFO silo.load{asset=0xf92bf85cf5ad9ed4 version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0xf92bf85cf5ad9ed4 version=0x32200a4623dddbeb current=true generation=27
2026-12-24T06:55:53.379039Z  INFO silo.load{asset=0x429c60626d70a0ce version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0x429c60626d70a0ce version=0x32200a4623dddbeb current=true generation=28
2026-12-24T06:55:53.379048Z  INFO silo.load{asset=0x8253330346319f75 version=0xab489bc14832f611 kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0x8253330346319f75 version=0xab489bc14832f611 current=true generation=29
2026-12-24T06:55:53.379770Z  INFO silo.load{asset=0x343b67f99b71a90b version=0x22ceebffba433a25 kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0x343b67f99b71a90b version=0x22ceebffba433a25 current=true generation=30
2026-12-24T06:55:53.379788Z  INFO silo.load{asset=0xa16827f62dc06f15 version=0x1c4999da6ee215c5 kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0xa16827f62dc06f15 version=0x1c4999da6ee215c5 current=true generation=31
2026-12-24T06:55:53.380437Z  INFO silo.load{asset=0x4d5d5ca3a7aa4194 version=0xe073a314e56c8efe kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0x4d5d5ca3a7aa4194 version=0xe073a314e56c8efe current=true generation=32
2026-12-24T06:55:53.380806Z  INFO silo.load{asset=0xaab59af4142bc493 version=0x2f258e5a968cd8fe kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0xaab59af4142bc493 version=0x2f258e5a968cd8fe current=true generation=33
2026-12-24T06:55:53.380817Z  INFO silo.load{asset=0xc928f5c77e5fbad6 version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0xc928f5c77e5fbad6 version=0x32200a4623dddbeb current=true generation=34
2026-12-24T06:55:53.380823Z  INFO silo.load{asset=0x91963d19ba1933a7 version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0x91963d19ba1933a7 version=0x32200a4623dddbeb current=true generation=35
2026-12-24T06:55:53.380883Z  INFO silo.load{asset=0xc089c36a4f118ea7 version=0x0c9ff0babc20be3d kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0xc089c36a4f118ea7 version=0x0c9ff0babc20be3d current=true generation=36
2026-12-24T06:55:53.380892Z  INFO silo.load{asset=0x73c5e6ce87aba438 version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0x73c5e6ce87aba438 version=0x32200a4623dddbeb current=true generation=37
2026-12-24T06:55:53.381315Z  INFO silo.load{asset=0x92c61e9cd1fabbed version=0x37bb5fba7a2ccc29 kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0x92c61e9cd1fabbed version=0x37bb5fba7a2ccc29 current=true generation=38
2026-12-24T06:55:53.381325Z  INFO silo.load{asset=0xc1cf427149cc51de version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0xc1cf427149cc51de version=0x32200a4623dddbeb current=true generation=39
2026-12-24T06:55:53.381411Z  INFO silo.load{asset=0xe19e8ad3018fd941 version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0xe19e8ad3018fd941 version=0x32200a4623dddbeb current=true generation=40
2026-12-24T06:55:53.381423Z  INFO silo.load{asset=0xa33ddbb727b77125 version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0xa33ddbb727b77125 version=0x32200a4623dddbeb current=true generation=41
2026-12-24T06:55:53.381781Z  INFO silo.load{asset=0xddb7bb2ebc7107e4 version=0x1629274e4737814a kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0xddb7bb2ebc7107e4 version=0x1629274e4737814a current=true generation=42
2026-12-24T06:55:53.381864Z  INFO silo.load{asset=0x98d00b6518096775 version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0x98d00b6518096775 version=0x32200a4623dddbeb current=true generation=43
2026-12-24T06:55:53.381901Z  INFO silo.load{asset=0xaa0d96ef0a7dd010 version=0xcb5280f9c7162614 kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0xaa0d96ef0a7dd010 version=0xcb5280f9c7162614 current=true generation=44
2026-12-24T06:55:53.381926Z  INFO silo.load{asset=0x06bd3ea31243a0f9 version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0x06bd3ea31243a0f9 version=0x32200a4623dddbeb current=true generation=45
2026-12-24T06:55:53.381936Z  INFO silo.load{asset=0x475a09f120612dda version=0xfeb99a0099a500a7 kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0x475a09f120612dda version=0xfeb99a0099a500a7 current=true generation=46
2026-12-24T06:55:53.381956Z  INFO silo.load{asset=0xeadd207f6144063f version=0x123cf2ed184df9dd kind=0x304cf2afe09fa18e priority=255 cause="dependency" bytes=108}: silo: asset=0xeadd207f6144063f version=0x123cf2ed184df9dd current=true generation=47
2026-12-24T06:55:53.381991Z  INFO silo.load{asset=0xdab16023e99ea1fa version=0x28097c08b7f77419 kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0xdab16023e99ea1fa version=0x28097c08b7f77419 current=true generation=48
2026-12-24T06:55:53.382007Z  INFO silo.load{asset=0x469633917ee6a56c version=0x6a8acee64b9f65c6 kind=0x12bffb680256d872 priority=255 cause="dependency" bytes=485}: silo: asset=0x469633917ee6a56c version=0x6a8acee64b9f65c6 current=true generation=49
2026-12-24T06:55:53.382030Z  INFO silo.load{asset=0x3c225d3d8d643953 version=0xd56c545826f54aeb kind=0x0a9ece4003c78ba1 priority=255 cause="dependency" bytes=11798}: silo: asset=0x3c225d3d8d643953 version=0xd56c545826f54aeb current=true generation=50
2026-12-24T06:55:53.382038Z  INFO silo.load{asset=0x656c5cb79557a495 version=0x4cf489c91601d988 kind=0x0a9ece4003c78ba1 priority=255 cause="dependency" bytes=18070}: silo: asset=0x656c5cb79557a495 version=0x4cf489c91601d988 current=true generation=51
2026-12-24T06:55:53.382073Z  INFO silo.load{asset=0xb0f6b3f11bf77c0d version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0xb0f6b3f11bf77c0d version=0x32200a4623dddbeb current=true generation=52
2026-12-24T06:55:53.382088Z  INFO silo.load{asset=0xa184c77dc709f2d6 version=0xf815bdd40637a07c kind=0x0a9ece4003c78ba1 priority=255 cause="dependency" bytes=23558}: silo: asset=0xa184c77dc709f2d6 version=0xf815bdd40637a07c current=true generation=53
2026-12-24T06:55:53.382090Z  INFO silo.load{asset=0x1d11f1aaa80c0f9e version=0xd935f343df6ea8ad kind=0x60172ebf0b0ab4f3 priority=255 cause="hold" bytes=162}: silo: asset=0x1d11f1aaa80c0f9e version=0xd935f343df6ea8ad current=true generation=54
2026-12-24T06:55:53.382098Z  INFO silo.load{asset=0xe17185e099976037 version=0x32200a4623dddbeb kind=0x649ca87cdeec9ba1 priority=255 cause="hold" bytes=12}: silo: asset=0xe17185e099976037 version=0x32200a4623dddbeb current=true generation=55
2026-12-24T06:55:53.382125Z  INFO silo.load{asset=0xab713d50600e0bb0 version=0xc0746d453b182c1e kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0xab713d50600e0bb0 version=0xc0746d453b182c1e current=true generation=56
2026-12-24T06:55:53.382141Z  INFO silo.load{asset=0xd7a993ea3a28fe8b version=0x2e07d5e82ba6b072 kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0xd7a993ea3a28fe8b version=0x2e07d5e82ba6b072 current=true generation=57
2026-12-24T06:55:53.382175Z  INFO silo.load{asset=0x55b20869582b33a8 version=0x62fa1b0e5426af6c kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0x55b20869582b33a8 version=0x62fa1b0e5426af6c current=true generation=58
2026-12-24T06:55:53.382277Z  INFO silo.load{asset=0x109bde0f8219905a version=0x60e8a46b28bb932d kind=0xacd4b8de20a9b63b priority=255 cause="hold" bytes=217468}: silo: asset=0x109bde0f8219905a version=0x60e8a46b28bb932d current=true generation=59
2026-12-24T06:55:53.382371Z  INFO silo.load{asset=0x004b70f2e1106846 version=0xa3be2baa738787a1 kind=0x0f7a0eef0c2aa7f0 priority=255 cause="hold" bytes=66580}: silo: asset=0x004b70f2e1106846 version=0xa3be2baa738787a1 current=true generation=60
2026-12-24T06:55:53.396823Z  INFO silo.load{asset=0x45915295ecd4956b version=0x1ceeb443589b8425 kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0x45915295ecd4956b version=0x1ceeb443589b8425 current=true generation=61
2026-12-24T06:55:53.397075Z  INFO silo.load{asset=0x3e5702ea010b6d03 version=0x4a868fd12bdd59c6 kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0x3e5702ea010b6d03 version=0x4a868fd12bdd59c6 current=true generation=62
2026-12-24T06:55:53.397366Z  INFO silo.load{asset=0x38f0a7c16a255988 version=0xaae36795ac4757ad kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0x38f0a7c16a255988 version=0xaae36795ac4757ad current=true generation=63
2026-12-24T06:55:53.398435Z  INFO silo.load{asset=0x93ca6c28cee03bfd version=0x2a932fc1a8c7fc97 kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0x93ca6c28cee03bfd version=0x2a932fc1a8c7fc97 current=true generation=64
2026-12-24T06:55:53.408678Z  INFO silo.load{asset=0xb86ef601cfdfacdc version=0xb445bb6738b24101 kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0xb86ef601cfdfacdc version=0xb445bb6738b24101 current=true generation=65
2026-12-24T06:55:53.410926Z  INFO silo.load{asset=0xe5d100a07609d4f8 version=0xa07a9259229329bb kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0xe5d100a07609d4f8 version=0xa07a9259229329bb current=true generation=66
2026-12-24T06:55:53.411898Z  INFO silo.load{asset=0xe3fbd4be5b48f9ad version=0x949916332916bfff kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0xe3fbd4be5b48f9ad version=0x949916332916bfff current=true generation=67
2026-12-24T06:55:53.412520Z  INFO silo.load{asset=0xb958b64690e3efc8 version=0xf01a1bde94c517e7 kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0xb958b64690e3efc8 version=0xf01a1bde94c517e7 current=true generation=68
2026-12-24T06:55:53.420625Z  INFO silo.load{asset=0x51087edbb82974f1 version=0x9ff21030c8c1666f kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0x51087edbb82974f1 version=0x9ff21030c8c1666f current=true generation=69
2026-12-24T06:55:53.422156Z  INFO silo.load{asset=0x50b95d13f9b021ef version=0xf062c693c281c9a3 kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0x50b95d13f9b021ef version=0xf062c693c281c9a3 current=true generation=70
2026-12-24T06:55:53.423869Z  INFO silo.load{asset=0xc80b3ce7f235cef1 version=0x22800c83fea35b7c kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0xc80b3ce7f235cef1 version=0x22800c83fea35b7c current=true generation=71
2026-12-24T06:55:53.424024Z  INFO silo.load{asset=0xb7682ddf1e678f82 version=0x4fa94edb66464120 kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0xb7682ddf1e678f82 version=0x4fa94edb66464120 current=true generation=72
2026-12-24T06:55:53.431832Z  INFO silo.load{asset=0x59876294d272d819 version=0xfd4bab6ef96cf251 kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0x59876294d272d819 version=0xfd4bab6ef96cf251 current=true generation=73
2026-12-24T06:55:53.433018Z  INFO silo.load{asset=0x12a8bbb950886823 version=0x65b020b55c1a20bd kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0x12a8bbb950886823 version=0x65b020b55c1a20bd current=true generation=74
2026-12-24T06:55:53.434270Z  INFO silo.load{asset=0x60fd72f695bd2278 version=0x04c68ed38431f685 kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0x60fd72f695bd2278 version=0x04c68ed38431f685 current=true generation=75
2026-12-24T06:55:53.435039Z  INFO silo.load{asset=0xcf5a319bc97cd0e1 version=0x2c64135d779fe730 kind=0x2e89a6570e59ebdb priority=255 cause="hold" bytes=792640}: silo: asset=0xcf5a319bc97cd0e1 version=0x2c64135d779fe730 current=true generation=76
2026-12-24T06:56:14.211883Z  INFO lane{name="present"}: lactose_app_client: the present side's close: 208 calls, 5 of them began with their oldest read pending, 0 resets of a reached encoder refused
2026-12-24T06:56:14.251917Z  INFO lactose_app_client: SceneStats { admitted: 16, refused: 0, released: 0, carried: 218880, pending: 0, unresolved: 0, unskinned: 0, retags: 1, palettes: 38400, palettes_dropped: 0, overflow_frames: 0, triangles_dropped: 0, clusters_dropped: 0, lights_dropped: 0 }
2026-12-24T06:56:14.251947Z  INFO lactose_app_client: MemoryReport { pools: [PoolUse { capacity: 320, used: 256, peak: 256, refused: 0 }, PoolUse { capacity: 128, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 30, used: 3, peak: 3, refused: 0 }, PoolUse { capacity: 232, used: 112, peak: 112, refused: 0 }, PoolUse { capacity: 9760, used: 4864, peak: 4864, refused: 0 }, PoolUse { capacity: 43072, used: 21504, peak: 21504, refused: 0 }, PoolUse { capacity: 9728, used: 4864, peak: 4864, refused: 0 }, PoolUse { capacity: 10, used: 1, peak: 1, refused: 0 }, PoolUse { capacity: 2, used: 2, peak: 2, refused: 0 }, PoolUse { capacity: 8, used: 8, peak: 8, refused: 0 }, PoolUse { capacity: 32, used: 1, peak: 1, refused: 0 }, PoolUse { capacity: 28736, used: 18816, peak: 19376, refused: 0 }, PoolUse { capacity: 1245184, used: 1245184, peak: 1245184, refused: 0 }, PoolUse { capacity: 16384, used: 16384, peak: 16384, refused: 0 }, PoolUse { capacity: 1048576, used: 0, peak: 218872, refused: 0 }, PoolUse { capacity: 256, used: 16, peak: 16, refused: 0 }], compacted: [PoolUse { capacity: 128, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 1835008, used: 1204224, peak: 1240064, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }, PoolUse { capacity: 0, used: 0, peak: 0, refused: 0 }], device_bytes: 64601248, upload_bytes: 3788144, readback_bytes: 288, image_bytes: 65484 }
2026-12-24T06:56:14.251978Z  INFO lactose_app_client: LightStats { given: 16, lit: 16, unlit: 0, dropped: 0 }
2026-12-24T06:56:14.251981Z  INFO lactose_app_client: CharacterStats { posed: PoseCounts { posed: 256, unrigged: 0, unclipped: 0 }, handed: HandOver { handed: 256, exhausted: 0 }, exhausted: 0 }
2026-12-24T06:56:14.251985Z  INFO lactose_app_client: TerrainStats { admitted: 16, refused: 0, released: 0, waited: 0, carried: 16 }
2026-12-24T06:56:14.251988Z  INFO lactose_app_client: TerrainMemory { pools: [PoolUse { capacity: 16, used: 16, peak: 16, refused: 0 }, PoolUse { capacity: 64, used: 16, peak: 16, refused: 0 }, PoolUse { capacity: 4, used: 0, peak: 2, refused: 0 }], device_bytes: 1066048, upload_bytes: 267344 }
2026-12-24T06:56:15.105379Z  INFO lactose_app_client: the last frame holds to the reference: Some(Counts { drawn: 2437481, clear: 360151, margin: 348096 }), Some(Walk { skinned: Skinned { characters: 256, vertices: 1245184, position: 5.980399194940953, normal: 3.8129682559319678 }, terrain: 2437026, lit: 1707985, characters: 455, clear: 360151, margin: 348096, one_depth: 0, seen: 66, worst: 1, clamped: 0, steps: [175, 111] })
```
