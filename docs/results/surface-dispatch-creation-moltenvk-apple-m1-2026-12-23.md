# surface-dispatch, creation under moltenvk, apple-m1, 2026-12-23 (a GPU of 8 cores and 16 GiB of memory; read against no criterion)

What a cooked `switch` of 16 and of 128 surfaces costs the frame of `field-500k`, which draws the standard surface alone, and what 1, 16, 64 and 128 surfaces add to the creation of its 58 pipelines, cold and warm, on native Metal and under MoltenVK, over generated surfaces cooked into the engine's shaders with the pinned Slang; and each cook's time and bytes. Threshold: none: the frame is set beside the bound of 0.10 ms by rules fixed before it was read (`tools/xtask/src/measure/dispatch.rs`), and a planner's decision follows the file (milestone 3 plan, section 3; `docs/proposals/artist-surfaces.md`).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | none: the pipelines are made on one thread |
| Commit | `9b33b8af6dd5` |
| Profile | release |
| Command | `cargo xtask measure surface-dispatch --part creation`, which ran `LACTOSE_GPU_SHADERS=target/measure/surface-dispatch/salted-moltenvk-<surfaces>-<round>/shaders cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=gpu::scene::the_fields_pipelines)'` |
| Load average | 1.98 3.02 6.70 before, 2.15 2.83 6.26 after |
| Device | unreported: the test printed no `device.adapter`; the test's `device.*` figures name it |
| Loader | the Vulkan SDK 1.4.363.1's |
| Validation | off: no layer loaded, as `vulkaninfo` under the same environment lists none; the loader's implicit and explicit layer paths an empty directory (`VK_IMPLICIT_LAYER_PATH`, `VK_LAYER_PATH`) and no loader settings file in reach; no Metal API or shader validation |
| Presentation | none: the run makes no surface and presents nothing, so it has no present mode and reads no display's refresh rate |
| Environment | `DYLD_FALLBACK_LIBRARY_PATH=<sdk>/lib`, `VK_DRIVER_FILES=<sdk>/share/vulkan/icd.d/MoltenVK_icd.json`, `VK_IMPLICIT_LAYER_PATH=.../no-layers`, `VK_LAYER_PATH=.../no-layers`, `XDG_CONFIG_HOME=.../no-layers`, `XDG_DATA_HOME=.../no-layers`, `XDG_CONFIG_DIRS=.../no-layers`, `XDG_DATA_DIRS=.../no-layers`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1` |
| Machine's memory | 16 GiB |
| GPU's dedicated memory | none, unified |
| GPU's cores | 8 |
| Power source | mains, at each of 32 samples |
| Power and thermal caps | none, at each of 32 samples |
| Power and thermal state | low-power mode off, at each of 32 samples |
| Cold | a start from an empty pipeline cache, with the 32 fragment functions new to Metal and compiled from source, as the client does today: each cold process has a cook with a salt of its own, which reaches every case of the `gbuffer` and `forward` fragment stages. The other stages come from Metal's own per-user cache, which lies under both backends and which one process on the build of one surface fills first, its figures discarded. Architecture section 2 has a metallib and no source compiled at run time; a client built so is not what this reads |
| Warm | a second process of the same build, from the cache the first wrote. `cold.t<T>` and `warm.t<T>` are the means of the two rounds' totals, and `less_one_ms` their difference from 1's |
| Pipelines | 58, one after another on one thread; the switch is in 32 of their fragment functions, the G-buffer's sixteen and the forward's, made from two cooked stages |
| Read against | no bound: no document holds one, and none is proposed. A build that cannot be made is over the bound at its count |
| Carried | to milestone 5: what surfaces that differ between neighbouring pixels cost, whether a sort by surface repays itself (on an RTX 3060-class GPU and on the M1), and this measurement on a discrete GPU under Vulkan |

## Figures

| Figure | Value |
|---|---|
| `cold.t1.creation_ms` | 988.596 |
| `cold.t16.creation_ms` | 3761.564 |
| `cold.t16.less_one_ms` | 2772.968 |
| `cold.t64.creation_ms` | 12005.499 |
| `cold.t64.less_one_ms` | 11016.903 |
| `cold.t128.creation_ms` | 24915.221 |
| `cold.t128.less_one_ms` | 23926.625 |
| `warm.t1.creation_ms` | 41.766 |
| `warm.t16.creation_ms` | 41.307 |
| `warm.t16.less_one_ms` | -0.458 |
| `warm.t64.creation_ms` | 51.355 |
| `warm.t64.less_one_ms` | 9.590 |
| `warm.t128.creation_ms` | 66.490 |
| `warm.t128.less_one_ms` | 24.724 |
| `t1.round1.pipelines.cold.count` | 58 |
| `t1.round1.pipelines.cold.creation_ms` | 1016.532 |
| `t1.round1.pipelines.cold.stage_hits` | 83 |
| `t1.round1.pipelines.cold.stage_misses` | 17 |
| `t1.round1.pipelines.cold.feedback_vertex_ms` | 12.504 |
| `t1.round1.pipelines.cold.feedback_fragment_ms` | 435.807 |
| `t1.round1.pipelines.cold.feedback_compute_ms` | 4.838 |
| `t1.round1.pipelines.cache_bytes` | 207927 |
| `t1.round1.cold.seconds` | 1.5 |
| `t1.round1.cold.load_before` | 1.98 3.02 6.70 |
| `t1.round1.cold.load_after` | 1.98 3.02 6.70 |
| `t1.round1.cache_share_of_64_mib` | 0.3% |
| `t1.round1.pipelines.warm.count` | 58 |
| `t1.round1.pipelines.warm.creation_ms` | 39.282 |
| `t1.round1.pipelines.warm.stage_hits` | 100 |
| `t1.round1.pipelines.warm.stage_misses` | 0 |
| `t1.round1.pipelines.warm.feedback_vertex_ms` | 3.008 |
| `t1.round1.pipelines.warm.feedback_fragment_ms` | 1.892 |
| `t1.round1.pipelines.warm.feedback_compute_ms` | 0.095 |
| `t1.round1.warm.seconds` | 0.5 |
| `t1.round1.warm.load_before` | 1.98 3.02 6.70 |
| `t1.round1.warm.load_after` | 1.98 3.02 6.70 |
| `t16.round1.pipelines.cold.count` | 58 |
| `t16.round1.pipelines.cold.creation_ms` | 3767.176 |
| `t16.round1.pipelines.cold.stage_hits` | 83 |
| `t16.round1.pipelines.cold.stage_misses` | 17 |
| `t16.round1.pipelines.cold.feedback_vertex_ms` | 7.703 |
| `t16.round1.pipelines.cold.feedback_fragment_ms` | 1163.486 |
| `t16.round1.pipelines.cold.feedback_compute_ms` | 4.265 |
| `t16.round1.pipelines.cache_bytes` | 323740 |
| `t16.round1.cold.seconds` | 4.3 |
| `t16.round1.cold.load_before` | 1.98 3.02 6.70 |
| `t16.round1.cold.load_after` | 1.98 3.00 6.67 |
| `t16.round1.cache_share_of_64_mib` | 0.5% |
| `t16.round1.pipelines.warm.count` | 58 |
| `t16.round1.pipelines.warm.creation_ms` | 41.544 |
| `t16.round1.pipelines.warm.stage_hits` | 100 |
| `t16.round1.pipelines.warm.stage_misses` | 0 |
| `t16.round1.pipelines.warm.feedback_vertex_ms` | 2.973 |
| `t16.round1.pipelines.warm.feedback_fragment_ms` | 2.834 |
| `t16.round1.pipelines.warm.feedback_compute_ms` | 0.086 |
| `t16.round1.warm.seconds` | 0.5 |
| `t16.round1.warm.load_before` | 1.98 3.00 6.67 |
| `t16.round1.warm.load_after` | 1.98 3.00 6.67 |
| `t64.round1.pipelines.cold.count` | 58 |
| `t64.round1.pipelines.cold.creation_ms` | 12010.697 |
| `t64.round1.pipelines.cold.stage_hits` | 83 |
| `t64.round1.pipelines.cold.stage_misses` | 17 |
| `t64.round1.pipelines.cold.feedback_vertex_ms` | 7.682 |
| `t64.round1.pipelines.cold.feedback_fragment_ms` | 3247.327 |
| `t64.round1.pipelines.cold.feedback_compute_ms` | 4.557 |
| `t64.round1.pipelines.cache_bytes` | 701015 |
| `t64.round1.cold.seconds` | 12.5 |
| `t64.round1.cold.load_before` | 1.98 3.00 6.67 |
| `t64.round1.cold.load_after` | 2.10 2.98 6.60 |
| `t64.round1.cache_share_of_64_mib` | 1.0% |
| `t64.round1.pipelines.warm.count` | 58 |
| `t64.round1.pipelines.warm.creation_ms` | 51.278 |
| `t64.round1.pipelines.warm.stage_hits` | 100 |
| `t64.round1.pipelines.warm.stage_misses` | 0 |
| `t64.round1.pipelines.warm.feedback_vertex_ms` | 3.071 |
| `t64.round1.pipelines.warm.feedback_fragment_ms` | 5.722 |
| `t64.round1.pipelines.warm.feedback_compute_ms` | 0.092 |
| `t64.round1.warm.seconds` | 0.6 |
| `t64.round1.warm.load_before` | 2.10 2.98 6.60 |
| `t64.round1.warm.load_after` | 2.10 2.98 6.60 |
| `t128.round1.pipelines.cold.count` | 58 |
| `t128.round1.pipelines.cold.creation_ms` | 24846.398 |
| `t128.round1.pipelines.cold.stage_hits` | 83 |
| `t128.round1.pipelines.cold.stage_misses` | 17 |
| `t128.round1.pipelines.cold.feedback_vertex_ms` | 7.800 |
| `t128.round1.pipelines.cold.feedback_fragment_ms` | 6357.297 |
| `t128.round1.pipelines.cold.feedback_compute_ms` | 4.055 |
| `t128.round1.pipelines.cache_bytes` | 1223659 |
| `t128.round1.cold.seconds` | 25.4 |
| `t128.round1.cold.load_before` | 2.10 2.98 6.60 |
| `t128.round1.cold.load_after` | 2.44 2.98 6.50 |
| `t128.round1.cache_share_of_64_mib` | 1.8% |
| `t128.round1.pipelines.warm.count` | 58 |
| `t128.round1.pipelines.warm.creation_ms` | 68.704 |
| `t128.round1.pipelines.warm.stage_hits` | 100 |
| `t128.round1.pipelines.warm.stage_misses` | 0 |
| `t128.round1.pipelines.warm.feedback_vertex_ms` | 3.564 |
| `t128.round1.pipelines.warm.feedback_fragment_ms` | 10.027 |
| `t128.round1.pipelines.warm.feedback_compute_ms` | 0.115 |
| `t128.round1.warm.seconds` | 0.6 |
| `t128.round1.warm.load_before` | 2.44 2.98 6.50 |
| `t128.round1.warm.load_after` | 2.44 2.98 6.50 |
| `t1.round2.pipelines.cold.count` | 58 |
| `t1.round2.pipelines.cold.creation_ms` | 960.661 |
| `t1.round2.pipelines.cold.stage_hits` | 83 |
| `t1.round2.pipelines.cold.stage_misses` | 17 |
| `t1.round2.pipelines.cold.feedback_vertex_ms` | 8.237 |
| `t1.round2.pipelines.cold.feedback_fragment_ms` | 401.683 |
| `t1.round2.pipelines.cold.feedback_compute_ms` | 4.348 |
| `t1.round2.pipelines.cache_bytes` | 207927 |
| `t1.round2.cold.seconds` | 1.5 |
| `t1.round2.cold.load_before` | 2.44 2.98 6.50 |
| `t1.round2.cold.load_after` | 2.44 2.98 6.50 |
| `t1.round2.cache_share_of_64_mib` | 0.3% |
| `t1.round2.pipelines.warm.count` | 58 |
| `t1.round2.pipelines.warm.creation_ms` | 44.249 |
| `t1.round2.pipelines.warm.stage_hits` | 100 |
| `t1.round2.pipelines.warm.stage_misses` | 0 |
| `t1.round2.pipelines.warm.feedback_vertex_ms` | 3.495 |
| `t1.round2.pipelines.warm.feedback_fragment_ms` | 1.946 |
| `t1.round2.pipelines.warm.feedback_compute_ms` | 0.131 |
| `t1.round2.warm.seconds` | 0.5 |
| `t1.round2.warm.load_before` | 2.44 2.98 6.50 |
| `t1.round2.warm.load_after` | 2.44 2.98 6.50 |
| `t16.round2.pipelines.cold.count` | 58 |
| `t16.round2.pipelines.cold.creation_ms` | 3755.953 |
| `t16.round2.pipelines.cold.stage_hits` | 83 |
| `t16.round2.pipelines.cold.stage_misses` | 17 |
| `t16.round2.pipelines.cold.feedback_vertex_ms` | 10.041 |
| `t16.round2.pipelines.cold.feedback_fragment_ms` | 1144.063 |
| `t16.round2.pipelines.cold.feedback_compute_ms` | 4.281 |
| `t16.round2.pipelines.cache_bytes` | 323740 |
| `t16.round2.cold.seconds` | 4.2 |
| `t16.round2.cold.load_before` | 2.44 2.98 6.50 |
| `t16.round2.cold.load_after` | 2.32 2.95 6.47 |
| `t16.round2.cache_share_of_64_mib` | 0.5% |
| `t16.round2.pipelines.warm.count` | 58 |
| `t16.round2.pipelines.warm.creation_ms` | 41.071 |
| `t16.round2.pipelines.warm.stage_hits` | 100 |
| `t16.round2.pipelines.warm.stage_misses` | 0 |
| `t16.round2.pipelines.warm.feedback_vertex_ms` | 2.894 |
| `t16.round2.pipelines.warm.feedback_fragment_ms` | 2.753 |
| `t16.round2.pipelines.warm.feedback_compute_ms` | 0.084 |
| `t16.round2.warm.seconds` | 0.5 |
| `t16.round2.warm.load_before` | 2.32 2.95 6.47 |
| `t16.round2.warm.load_after` | 2.32 2.95 6.47 |
| `t64.round2.pipelines.cold.count` | 58 |
| `t64.round2.pipelines.cold.creation_ms` | 12000.301 |
| `t64.round2.pipelines.cold.stage_hits` | 83 |
| `t64.round2.pipelines.cold.stage_misses` | 17 |
| `t64.round2.pipelines.cold.feedback_vertex_ms` | 8.790 |
| `t64.round2.pipelines.cold.feedback_fragment_ms` | 3239.630 |
| `t64.round2.pipelines.cold.feedback_compute_ms` | 4.328 |
| `t64.round2.pipelines.cache_bytes` | 701017 |
| `t64.round2.cold.seconds` | 12.5 |
| `t64.round2.cold.load_before` | 2.32 2.95 6.47 |
| `t64.round2.cold.load_after` | 2.10 2.87 6.38 |
| `t64.round2.cache_share_of_64_mib` | 1.0% |
| `t64.round2.pipelines.warm.count` | 58 |
| `t64.round2.pipelines.warm.creation_ms` | 51.433 |
| `t64.round2.pipelines.warm.stage_hits` | 100 |
| `t64.round2.pipelines.warm.stage_misses` | 0 |
| `t64.round2.pipelines.warm.feedback_vertex_ms` | 3.191 |
| `t64.round2.pipelines.warm.feedback_fragment_ms` | 5.752 |
| `t64.round2.pipelines.warm.feedback_compute_ms` | 0.093 |
| `t64.round2.warm.seconds` | 0.5 |
| `t64.round2.warm.load_before` | 2.10 2.87 6.38 |
| `t64.round2.warm.load_after` | 2.10 2.87 6.38 |
| `t128.round2.pipelines.cold.count` | 58 |
| `t128.round2.pipelines.cold.creation_ms` | 24984.044 |
| `t128.round2.pipelines.cold.stage_hits` | 83 |
| `t128.round2.pipelines.cold.stage_misses` | 17 |
| `t128.round2.pipelines.cold.feedback_vertex_ms` | 7.750 |
| `t128.round2.pipelines.cold.feedback_fragment_ms` | 6372.058 |
| `t128.round2.pipelines.cold.feedback_compute_ms` | 4.125 |
| `t128.round2.pipelines.cache_bytes` | 1223661 |
| `t128.round2.cold.seconds` | 25.5 |
| `t128.round2.cold.load_before` | 2.10 2.87 6.38 |
| `t128.round2.cold.load_after` | 2.15 2.83 6.26 |
| `t128.round2.cache_share_of_64_mib` | 1.8% |
| `t128.round2.pipelines.warm.count` | 58 |
| `t128.round2.pipelines.warm.creation_ms` | 64.275 |
| `t128.round2.pipelines.warm.stage_hits` | 100 |
| `t128.round2.pipelines.warm.stage_misses` | 0 |
| `t128.round2.pipelines.warm.feedback_vertex_ms` | 3.190 |
| `t128.round2.pipelines.warm.feedback_fragment_ms` | 9.803 |
| `t128.round2.pipelines.warm.feedback_compute_ms` | 0.094 |
| `t128.round2.warm.seconds` | 0.6 |
| `t128.round2.warm.load_before` | 2.15 2.83 6.26 |
| `t128.round2.warm.load_after` | 2.15 2.83 6.26 |

## Output

```text
---- t1.round1, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 1016.532
measure: pipelines.cold.stage_hits 83
measure: pipelines.cold.stage_misses 17
measure: pipelines.cold.feedback_vertex_ms 12.504
measure: pipelines.cold.feedback_fragment_ms 435.807
measure: pipelines.cold.feedback_compute_ms 4.838
measure: pipelines.cache_bytes 207927
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 1.07s


---- t1.round1, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 39.282
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
measure: pipelines.warm.feedback_vertex_ms 3.008
measure: pipelines.warm.feedback_fragment_ms 1.892
measure: pipelines.warm.feedback_compute_ms 0.095
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.09s


---- t16.round1, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 3767.176
measure: pipelines.cold.stage_hits 83
measure: pipelines.cold.stage_misses 17
measure: pipelines.cold.feedback_vertex_ms 7.703
measure: pipelines.cold.feedback_fragment_ms 1163.486
measure: pipelines.cold.feedback_compute_ms 4.265
measure: pipelines.cache_bytes 323740
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 3.82s


---- t16.round1, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 41.544
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
measure: pipelines.warm.feedback_vertex_ms 2.973
measure: pipelines.warm.feedback_fragment_ms 2.834
measure: pipelines.warm.feedback_compute_ms 0.086
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.09s


---- t64.round1, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 12010.697
measure: pipelines.cold.stage_hits 83
measure: pipelines.cold.stage_misses 17
measure: pipelines.cold.feedback_vertex_ms 7.682
measure: pipelines.cold.feedback_fragment_ms 3247.327
measure: pipelines.cold.feedback_compute_ms 4.557
measure: pipelines.cache_bytes 701015
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 12.07s


---- t64.round1, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 51.278
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
measure: pipelines.warm.feedback_vertex_ms 3.071
measure: pipelines.warm.feedback_fragment_ms 5.722
measure: pipelines.warm.feedback_compute_ms 0.092
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.10s


---- t128.round1, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 24846.398
measure: pipelines.cold.stage_hits 83
measure: pipelines.cold.stage_misses 17
measure: pipelines.cold.feedback_vertex_ms 7.800
measure: pipelines.cold.feedback_fragment_ms 6357.297
measure: pipelines.cold.feedback_compute_ms 4.055
measure: pipelines.cache_bytes 1223659
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 24.90s


---- t128.round1, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 68.704
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
measure: pipelines.warm.feedback_vertex_ms 3.564
measure: pipelines.warm.feedback_fragment_ms 10.027
measure: pipelines.warm.feedback_compute_ms 0.115
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.12s


---- t1.round2, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 960.661
measure: pipelines.cold.stage_hits 83
measure: pipelines.cold.stage_misses 17
measure: pipelines.cold.feedback_vertex_ms 8.237
measure: pipelines.cold.feedback_fragment_ms 401.683
measure: pipelines.cold.feedback_compute_ms 4.348
measure: pipelines.cache_bytes 207927
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 1.02s


---- t1.round2, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 44.249
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
measure: pipelines.warm.feedback_vertex_ms 3.495
measure: pipelines.warm.feedback_fragment_ms 1.946
measure: pipelines.warm.feedback_compute_ms 0.131
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.09s


---- t16.round2, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 3755.953
measure: pipelines.cold.stage_hits 83
measure: pipelines.cold.stage_misses 17
measure: pipelines.cold.feedback_vertex_ms 10.041
measure: pipelines.cold.feedback_fragment_ms 1144.063
measure: pipelines.cold.feedback_compute_ms 4.281
measure: pipelines.cache_bytes 323740
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 3.81s


---- t16.round2, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 41.071
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
measure: pipelines.warm.feedback_vertex_ms 2.894
measure: pipelines.warm.feedback_fragment_ms 2.753
measure: pipelines.warm.feedback_compute_ms 0.084
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.09s


---- t64.round2, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 12000.301
measure: pipelines.cold.stage_hits 83
measure: pipelines.cold.stage_misses 17
measure: pipelines.cold.feedback_vertex_ms 8.790
measure: pipelines.cold.feedback_fragment_ms 3239.630
measure: pipelines.cold.feedback_compute_ms 4.328
measure: pipelines.cache_bytes 701017
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 12.05s


---- t64.round2, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 51.433
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
measure: pipelines.warm.feedback_vertex_ms 3.191
measure: pipelines.warm.feedback_fragment_ms 5.752
measure: pipelines.warm.feedback_compute_ms 0.093
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.10s


---- t128.round2, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 24984.044
measure: pipelines.cold.stage_hits 83
measure: pipelines.cold.stage_misses 17
measure: pipelines.cold.feedback_vertex_ms 7.750
measure: pipelines.cold.feedback_fragment_ms 6372.058
measure: pipelines.cold.feedback_compute_ms 4.125
measure: pipelines.cache_bytes 1223661
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 25.04s


---- t128.round2, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 64.275
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
measure: pipelines.warm.feedback_vertex_ms 3.190
measure: pipelines.warm.feedback_fragment_ms 9.803
measure: pipelines.warm.feedback_compute_ms 0.094
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.11s
```
