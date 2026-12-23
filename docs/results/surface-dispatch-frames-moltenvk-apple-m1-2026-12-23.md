# surface-dispatch, frames under moltenvk, apple-m1, 2026-12-23 (a GPU of 8 cores and 16 GiB of memory; read against no criterion)

What a cooked `switch` of 16 and of 128 surfaces costs the frame of `field-500k`, which draws the standard surface alone, and what 1, 16, 64 and 128 surfaces add to the creation of its 58 pipelines, cold and warm, on native Metal and under MoltenVK, over generated surfaces cooked into the engine's shaders with the pinned Slang; and each cook's time and bytes. Threshold: none: the frame is set beside the bound of 0.10 ms by rules fixed before it was read (`tools/xtask/src/measure/dispatch.rs`), and a planner's decision follows the file (milestone 3 plan, section 3; `docs/proposals/artist-surfaces.md`).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 2 |
| Commit | `9b33b8af6dd5` |
| Profile | release |
| Command | `cargo xtask measure surface-dispatch --part frames --driver moltenvk`, which ran `LACTOSE_GPU_SHADERS=target/measure/surface-dispatch/<surfaces>/shaders cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=gpu::scene::the_fields_frame_at_each_station)'` |
| Load average | 2.48 12.38 12.48 before, 1.91 3.48 7.36 after |
| Device | Apple M1, vendor 0x106b, device 0x1b020207 |
| Driver | MoltenVK 1.4.2, driver version 0.2.2210, `--driver moltenvk` |
| Vulkan | the device's API 1.4.357, the instance's 1.4.363 |
| Loader | the Vulkan SDK 1.4.363.1's |
| Validation | off: no layer loaded, as `vulkaninfo` under the same environment lists none; the loader's implicit and explicit layer paths an empty directory (`VK_IMPLICIT_LAYER_PATH`, `VK_LAYER_PATH`) and no loader settings file in reach; no Metal API or shader validation |
| Presentation | none: the run makes no surface and presents nothing, so it has no present mode and reads no display's refresh rate |
| Ring memory | type 1 of 3, DEVICE_LOCAL + HOST_VISIBLE + HOST_COHERENT + HOST_CACHED (0x000f): the first `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the buffer's own memory-type bits unreported |
| Environment | `DYLD_FALLBACK_LIBRARY_PATH=<sdk>/lib`, `VK_DRIVER_FILES=<sdk>/share/vulkan/icd.d/MoltenVK_icd.json`, `VK_IMPLICIT_LAYER_PATH=.../no-layers`, `VK_LAYER_PATH=.../no-layers`, `XDG_CONFIG_HOME=.../no-layers`, `XDG_DATA_HOME=.../no-layers`, `XDG_CONFIG_DIRS=.../no-layers`, `XDG_DATA_DIRS=.../no-layers`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1` |
| Machine's memory | 16 GiB |
| GPU's dedicated memory | none, unified |
| GPU's cores | 8 |
| Power source | mains, at each of 6 samples |
| Power and thermal caps | none, at each of 6 samples |
| Power and thermal state | low-power mode off, at each of 6 samples |
| Timed in | bracket: two timestamps in submits of their own on either side of the frame's, each waiting on the one before, so a time holds the handoffs between the three and the host's submit of the frame. `floor` is a frame that clears the target and draws nothing, read so, and is never subtracted. An `idle` interval is from a frame's submit to the next one's less its time |
| Read | nothing: a layered driver's medians and their differences from the build of one surface are printed and held to nothing (D170) |
| Said of the figure | No generated surface is drawn: `Renderer::admit` refuses every surface but zero, and this lane leaves that. The figure is for arithmetic cases, `SurfaceInput` as it is, and the drawn surface at case 0. Cases that sample, a wider `SurfaceInput`, or a later case may cost more; none is read. What a drawn surface costs is its own code's and is not read either. The figure can refuse a count. It cannot show that a game's own set fits a frame |
| Carried | to milestone 5: what surfaces that differ between neighbouring pixels cost, whether a sort by surface repays itself (on an RTX 3060-class GPU and on the M1), and this measurement on a discrete GPU under Vulkan |

## Figures

| Figure | Value |
|---|---|
| `set.order` | 1, 16, 128 |
| `set.ran` | 1, 16, 128 |
| `set.outcome` | held to nothing |
| `t16.near.less_one_ms` | 0.198 |
| `t16.far.less_one_ms` | 0.315 |
| `t16.away.less_one_ms` | 0.004 |
| `t128.near.less_one_ms` | 0.426 |
| `t128.far.less_one_ms` | 0.876 |
| `t128.away.less_one_ms` | 0.278 |
| `p1.t1.seconds` | 184.3 |
| `p1.t1.load_before` | 2.48 12.38 12.48 |
| `p1.t1.load_after` | 1.73 7.45 10.37 |
| `p1.t1.near.unlit.gpu_median_ms` | 4.763 |
| `p1.t1.far.unlit.gpu_median_ms` | 5.087 |
| `p1.t1.away.unlit.gpu_median_ms` | 3.883 |
| `p1.t1.near.lit.gpu_median_ms` | 7.821 |
| `p1.t1.far.lit.gpu_median_ms` | 5.433 |
| `p1.t1.away.lit.gpu_median_ms` | 4.136 |
| `p2.t16.seconds` | 184.3 |
| `p2.t16.load_before` | 1.73 7.45 10.37 |
| `p2.t16.load_after` | 2.31 4.84 8.67 |
| `p2.t16.near.unlit.gpu_median_ms` | 4.961 |
| `p2.t16.far.unlit.gpu_median_ms` | 5.402 |
| `p2.t16.away.unlit.gpu_median_ms` | 3.887 |
| `p2.t16.near.lit.gpu_median_ms` | 7.977 |
| `p2.t16.far.lit.gpu_median_ms` | 5.769 |
| `p2.t16.away.lit.gpu_median_ms` | 4.125 |
| `p3.t128.seconds` | 184.6 |
| `p3.t128.load_before` | 2.31 4.84 8.67 |
| `p3.t128.load_after` | 1.91 3.48 7.36 |
| `p3.t128.near.unlit.gpu_median_ms` | 5.189 |
| `p3.t128.far.unlit.gpu_median_ms` | 5.963 |
| `p3.t128.away.unlit.gpu_median_ms` | 4.161 |
| `p3.t128.near.lit.gpu_median_ms` | 8.241 |
| `p3.t128.far.lit.gpu_median_ms` | 6.332 |
| `p3.t128.away.lit.gpu_median_ms` | 4.170 |
| `layout.in_submit.dispatch` | held, 0 of 64 rounds outside the band, at most 2.05075ms short |
| `layout.in_submit.render_pass` | failed, 6 of 64 rounds outside the band, at most 102.120292ms short |
| `layout.bracket.timestamps_around_a_lagging_dispatch_read_its_lag` | held |
| `layout.bracket.timestamps_in_submits_around_a_lagging_render_pass_read_its_lag` | held |

## Output

```text
---- p1.t1

running 1 test
measure: device.backend vulkan
measure: device.adapter Apple M1
measure: device.driver MoltenVK 1.4.2
measure: device.coherent_host_memory true
measure: frame_workers 2
measure: scene.pack_bytes 28014761
measure: scene.regions 144
measure: scene.instances 500000
measure: scene.moving 50000
measure: scene.arrival_frames 3
measure: scene.carried_bytes 45754888
measure: near.triangles 499936
measure: near.instances 27242
measure: near.within_a_margin 0
measure: near.drawn_otherwise 0
measure: near.verdict held
measure: lit_target.format Rgba8Unorm
measure: lit_target.bytes_a_pixel 4
measure: g_buffer.bytes_a_pixel 28
measure: depth.bytes_a_pixel 4
measure: memory.base block 0: 15335424 bytes from 15335424
measure: memory.normal block 0: 15335424 bytes from 30670848
measure: memory.emissive block 0: 29753344 bytes from 46006272
measure: memory.motion block 0: 29753344 bytes from 75759616
measure: memory.distance block 0: 15335424 bytes from 105512960
measure: memory.depth block 0: 15335424 bytes from 0
measure: memory.block_bytes [120848384]
measure: near.largest_bin 42
measure: near.bins_past_31 2496
measure: far.triangles 500256
measure: far.instances 31266
measure: far.within_a_margin 1
measure: far.drawn_otherwise 0
measure: far.verdict held
measure: far.largest_bin 160
measure: far.bins_past_31 8
measure: away.triangles 0
measure: away.instances 0
measure: away.within_a_margin 0
measure: away.drawn_otherwise 0
measure: away.verdict held
measure: away.largest_bin 42
measure: away.bins_past_31 2496
measure: layout bracket
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1798
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [4.968, 4.822, 4.759, 4.767, 4.729, 4.749, 4.784, 4.806, 4.723, 4.759, 4.759, 4.749, 4.772, 5.764, 4.757, 4.801, 4.780, 4.751, 4.744, 4.739, 4.751, 4.778, 4.810, 4.755, 4.756, 4.734, 4.735, 4.731, 4.765, 4.856, 4.711, 4.770, 4.760, 4.758, 4.741, 4.779, 4.776, 4.764, 4.777, 4.828, 4.783, 4.763, 4.770, 4.752, 4.783, 4.767, 4.787, 4.814, 4.787, 4.795, 4.758, 4.763, 4.790, 4.803, 4.714, 4.727, 4.718, 4.762, 4.763, 4.746]
measure: near.unlit.gpu_median_ms 4.763
measure: near.unlit.gpu_least_ms 4.711
measure: near.unlit.gpu_p90_ms 4.810
measure: near.unlit.gpu_greatest_ms 5.764
measure: near.unlit.idle_median_ms 0.754
measure: near.unlit.idle_greatest_ms 1.410
measure: near.unlit.preparation_median_ms 5.286
measure: near.unlit.preparation_greatest_ms 5.895
measure: far.unlit.warmed 1792
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [5.825, 5.174, 5.161, 5.123, 5.159, 5.068, 5.179, 5.035, 5.099, 5.080, 5.061, 5.088, 5.080, 5.080, 5.241, 5.172, 5.107, 5.084, 5.089, 5.087, 5.080, 5.092, 5.059, 5.060, 5.081, 5.073, 5.068, 5.087, 5.130, 5.108, 5.050, 5.107, 5.085, 5.071, 5.102, 5.086, 5.058, 5.078, 5.088, 5.035, 5.087, 5.073, 5.059, 5.164, 5.098, 5.108, 5.105, 5.072, 5.084, 5.017, 5.102, 5.070, 5.117, 5.013, 5.129, 5.097, 5.060, 5.092, 5.095, 5.110]
measure: far.unlit.gpu_median_ms 5.087
measure: far.unlit.gpu_least_ms 5.013
measure: far.unlit.gpu_p90_ms 5.161
measure: far.unlit.gpu_greatest_ms 5.825
measure: far.unlit.idle_median_ms 0.589
measure: far.unlit.idle_greatest_ms 1.120
measure: far.unlit.preparation_median_ms 5.407
measure: far.unlit.preparation_greatest_ms 5.916
measure: away.unlit.warmed 1911
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [4.572, 4.380, 3.600, 4.368, 3.638, 4.062, 4.360, 3.883, 4.283, 4.448, 4.351, 3.762, 4.411, 3.627, 3.414, 3.714, 3.713, 4.189, 4.332, 3.734, 3.675, 4.334, 3.633, 3.852, 4.328, 3.725, 3.575, 4.200, 4.037, 3.609, 4.317, 4.318, 3.829, 4.403, 4.442, 4.390, 3.702, 4.164, 3.606, 4.280, 4.149, 3.891, 4.403, 3.846, 3.782, 4.355, 3.633, 3.177, 3.588, 3.608, 3.611, 3.949, 3.720, 3.639, 4.329, 3.832, 3.720, 4.436, 3.837, 3.876]
measure: away.unlit.gpu_median_ms 3.883
measure: away.unlit.gpu_least_ms 3.177
measure: away.unlit.gpu_p90_ms 4.403
measure: away.unlit.gpu_greatest_ms 4.572
measure: away.unlit.idle_median_ms 1.359
measure: away.unlit.idle_greatest_ms 2.418
measure: away.unlit.preparation_median_ms 4.966
measure: away.unlit.preparation_greatest_ms 5.740
measure: near.lit.warmed 1371
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [8.276, 7.821, 7.828, 7.821, 7.833, 7.817, 7.875, 7.854, 7.880, 7.837, 7.831, 7.646, 7.850, 7.763, 7.822, 7.662, 7.830, 7.840, 7.848, 7.822, 7.871, 7.698, 7.768, 7.851, 7.821, 7.689, 7.765, 7.781, 7.826, 7.790, 7.815, 7.796, 7.823, 7.786, 7.758, 7.753, 7.795, 7.785, 7.870, 7.782, 7.870, 7.723, 7.787, 7.785, 7.860, 7.835, 7.754, 7.763, 7.873, 7.837, 7.864, 7.822, 7.814, 7.738, 7.798, 7.844, 7.695, 7.786, 7.804, 7.845]
measure: near.lit.gpu_median_ms 7.821
measure: near.lit.gpu_least_ms 7.646
measure: near.lit.gpu_p90_ms 7.870
measure: near.lit.gpu_greatest_ms 8.276
measure: near.lit.idle_median_ms 0.257
measure: near.lit.idle_greatest_ms 0.379
measure: near.lit.preparation_median_ms 5.734
measure: near.lit.preparation_greatest_ms 6.366
measure: far.lit.warmed 1769
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [6.042, 6.122, 5.402, 5.429, 5.540, 5.424, 5.390, 5.474, 5.445, 5.523, 5.335, 5.382, 5.438, 5.583, 5.449, 5.436, 5.430, 5.532, 5.429, 5.495, 5.410, 5.423, 5.517, 5.471, 5.425, 5.406, 5.389, 5.444, 5.398, 5.612, 5.467, 5.613, 5.372, 5.442, 5.393, 5.585, 5.434, 5.422, 5.433, 5.433, 5.409, 5.463, 5.361, 5.417, 5.487, 5.480, 5.397, 5.440, 5.423, 5.479, 5.421, 5.417, 5.400, 5.531, 5.373, 5.432, 5.516, 5.358, 5.384, 5.486]
measure: far.lit.gpu_median_ms 5.433
measure: far.lit.gpu_least_ms 5.335
measure: far.lit.gpu_p90_ms 5.540
measure: far.lit.gpu_greatest_ms 6.122
measure: far.lit.idle_median_ms 0.300
measure: far.lit.idle_greatest_ms 0.746
measure: far.lit.preparation_median_ms 5.399
measure: far.lit.preparation_greatest_ms 5.924
measure: away.lit.warmed 1890
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [4.612, 4.813, 4.620, 4.186, 4.755, 4.946, 4.136, 3.472, 3.888, 3.583, 3.525, 4.061, 3.620, 4.116, 4.045, 3.647, 4.137, 4.020, 3.950, 4.155, 3.974, 4.134, 4.108, 4.293, 4.116, 4.194, 4.505, 4.645, 4.695, 4.140, 3.822, 4.168, 3.868, 4.171, 4.148, 4.129, 4.605, 4.180, 4.184, 4.137, 4.214, 4.622, 4.175, 4.180, 4.489, 4.151, 3.575, 4.043, 3.639, 3.931, 4.076, 3.621, 4.135, 4.114, 3.895, 4.134, 4.124, 4.122, 4.149, 4.381]
measure: away.lit.gpu_median_ms 4.136
measure: away.lit.gpu_least_ms 3.472
measure: away.lit.gpu_p90_ms 4.620
measure: away.lit.gpu_greatest_ms 4.946
measure: away.lit.idle_median_ms 1.132
measure: away.lit.idle_greatest_ms 2.392
measure: away.lit.preparation_median_ms 4.979
measure: away.lit.preparation_greatest_ms 5.727
measure: load.seconds 62.3
measure: floor.warmed 0
measure: floor.frames_timed 60
measure: floor.frames_untimed 0
measure: floor.gpu_ms [1.100, 0.483, 0.506, 0.497, 0.506, 0.386, 0.484, 1.091, 0.566, 0.478, 0.435, 0.519, 0.615, 0.511, 0.452, 0.509, 0.479, 0.582, 0.582, 0.397, 0.415, 0.415, 0.377, 0.467, 0.386, 0.461, 0.503, 0.448, 0.398, 0.424, 0.510, 0.463, 0.378, 0.414, 0.446, 0.425, 0.404, 0.364, 0.375, 0.475, 0.516, 0.478, 0.496, 0.548, 0.554, 0.484, 0.442, 0.454, 0.487, 0.571, 0.511, 0.530, 0.460, 0.458, 0.576, 0.465, 0.431, 0.437, 0.401, 0.462]
measure: floor.gpu_median_ms 0.475
measure: floor.gpu_least_ms 0.364
measure: floor.gpu_p90_ms 0.571
measure: floor.gpu_greatest_ms 1.100
measure: floor.idle_median_ms 0.195
measure: floor.idle_greatest_ms 0.322
measure: floor.preparation_median_ms 0.014
measure: floor.preparation_greatest_ms 0.033
measure: marks.entries.capacity 39083
measure: marks.entries.peak 31266
measure: marks.entries.refused 0
measure: marks.pipeline_0.capacity 158600
measure: marks.pipeline_0.peak 126880
measure: marks.pipeline_0.refused 0
measure: marks.pipeline_1.capacity 158560
measure: marks.pipeline_1.peak 126848
measure: marks.pipeline_1.refused 0
measure: marks.pipeline_2.capacity 154400
measure: marks.pipeline_2.peak 123520
measure: marks.pipeline_2.refused 0
measure: marks.pipeline_3.capacity 157700
measure: marks.pipeline_3.peak 126160
measure: marks.pipeline_3.refused 0
test gpu::scene::the_fields_frame_at_each_station ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 183.79s


---- p2.t16

running 1 test
measure: device.backend vulkan
measure: device.adapter Apple M1
measure: device.driver MoltenVK 1.4.2
measure: device.coherent_host_memory true
measure: frame_workers 2
measure: scene.pack_bytes 28014761
measure: scene.regions 144
measure: scene.instances 500000
measure: scene.moving 50000
measure: scene.arrival_frames 3
measure: scene.carried_bytes 45754888
measure: near.triangles 499936
measure: near.instances 27242
measure: near.within_a_margin 0
measure: near.drawn_otherwise 0
measure: near.verdict held
measure: lit_target.format Rgba8Unorm
measure: lit_target.bytes_a_pixel 4
measure: g_buffer.bytes_a_pixel 28
measure: depth.bytes_a_pixel 4
measure: memory.base block 0: 15335424 bytes from 15335424
measure: memory.normal block 0: 15335424 bytes from 30670848
measure: memory.emissive block 0: 29753344 bytes from 46006272
measure: memory.motion block 0: 29753344 bytes from 75759616
measure: memory.distance block 0: 15335424 bytes from 105512960
measure: memory.depth block 0: 15335424 bytes from 0
measure: memory.block_bytes [120848384]
measure: near.largest_bin 42
measure: near.bins_past_31 2496
measure: far.triangles 500256
measure: far.instances 31266
measure: far.within_a_margin 1
measure: far.drawn_otherwise 0
measure: far.verdict held
measure: far.largest_bin 160
measure: far.bins_past_31 8
measure: away.triangles 0
measure: away.instances 0
measure: away.within_a_margin 0
measure: away.drawn_otherwise 0
measure: away.verdict held
measure: away.largest_bin 42
measure: away.bins_past_31 2496
measure: layout bracket
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1823
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [6.111, 5.151, 4.969, 4.987, 4.971, 4.955, 4.955, 4.970, 4.895, 5.044, 4.941, 4.924, 4.923, 4.967, 4.966, 4.902, 4.953, 4.980, 4.974, 4.988, 4.972, 4.953, 4.942, 4.945, 4.932, 4.923, 4.980, 4.967, 4.940, 4.941, 4.915, 4.949, 4.968, 4.962, 4.943, 4.964, 4.932, 4.990, 4.958, 4.996, 4.944, 4.931, 4.968, 4.972, 4.942, 4.961, 4.918, 4.940, 4.934, 4.937, 4.892, 4.963, 4.967, 4.948, 4.968, 4.999, 4.965, 4.967, 4.935, 4.973]
measure: near.unlit.gpu_median_ms 4.961
measure: near.unlit.gpu_least_ms 4.892
measure: near.unlit.gpu_p90_ms 4.988
measure: near.unlit.gpu_greatest_ms 6.111
measure: near.unlit.idle_median_ms 0.661
measure: near.unlit.idle_greatest_ms 1.296
measure: near.unlit.preparation_median_ms 5.364
measure: near.unlit.preparation_greatest_ms 5.916
measure: far.unlit.warmed 1796
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [6.044, 5.504, 5.384, 5.491, 5.341, 5.420, 5.482, 5.352, 5.508, 5.399, 5.352, 5.520, 5.403, 5.374, 5.445, 5.350, 5.347, 5.325, 5.391, 5.385, 5.557, 5.398, 5.540, 5.414, 5.383, 5.528, 5.330, 5.520, 5.356, 5.507, 5.511, 5.367, 5.357, 5.504, 5.473, 5.299, 5.495, 5.501, 5.448, 5.461, 5.357, 5.488, 5.371, 5.394, 5.341, 5.396, 5.523, 5.403, 5.432, 5.375, 5.388, 5.375, 5.504, 5.345, 5.402, 5.490, 5.395, 5.441, 5.364, 5.361]
measure: far.unlit.gpu_median_ms 5.402
measure: far.unlit.gpu_least_ms 5.299
measure: far.unlit.gpu_p90_ms 5.520
measure: far.unlit.gpu_greatest_ms 6.044
measure: far.unlit.idle_median_ms 0.288
measure: far.unlit.idle_greatest_ms 0.723
measure: far.unlit.preparation_median_ms 5.275
measure: far.unlit.preparation_greatest_ms 5.768
measure: away.unlit.warmed 1920
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [3.244, 3.465, 3.207, 3.380, 3.611, 3.455, 3.630, 3.752, 3.586, 4.191, 4.329, 3.595, 3.708, 4.295, 3.621, 4.387, 4.243, 3.609, 4.129, 4.166, 3.876, 4.360, 3.940, 4.176, 4.342, 4.371, 5.359, 5.405, 3.887, 3.310, 4.396, 3.533, 2.921, 3.638, 3.160, 3.220, 3.574, 3.163, 3.559, 3.607, 3.762, 3.622, 3.970, 3.652, 3.646, 4.347, 4.099, 4.656, 4.410, 4.859, 5.210, 3.680, 4.004, 3.788, 4.368, 4.019, 3.907, 4.382, 4.116, 4.303]
measure: away.unlit.gpu_median_ms 3.887
measure: away.unlit.gpu_least_ms 2.921
measure: away.unlit.gpu_p90_ms 4.396
measure: away.unlit.gpu_greatest_ms 5.405
measure: away.unlit.idle_median_ms 1.360
measure: away.unlit.idle_greatest_ms 2.649
measure: away.unlit.preparation_median_ms 5.007
measure: away.unlit.preparation_greatest_ms 5.555
measure: near.lit.warmed 1337
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [7.893, 7.952, 8.069, 8.032, 7.889, 7.995, 7.968, 8.005, 7.961, 8.023, 8.004, 8.080, 8.022, 7.977, 7.966, 7.988, 7.918, 8.013, 8.101, 8.037, 8.091, 8.052, 7.993, 7.958, 7.990, 8.023, 7.978, 7.911, 7.953, 7.924, 7.948, 7.939, 8.060, 7.962, 8.004, 7.994, 7.968, 7.931, 7.904, 7.956, 7.946, 8.019, 8.023, 7.915, 8.054, 7.961, 7.864, 7.852, 8.026, 8.016, 8.015, 7.945, 7.975, 7.927, 7.910, 7.870, 8.026, 7.968, 7.983, 7.955]
measure: near.lit.gpu_median_ms 7.977
measure: near.lit.gpu_least_ms 7.852
measure: near.lit.gpu_p90_ms 8.052
measure: near.lit.gpu_greatest_ms 8.101
measure: near.lit.idle_median_ms 0.260
measure: near.lit.idle_greatest_ms 0.332
measure: near.lit.preparation_median_ms 5.668
measure: near.lit.preparation_greatest_ms 6.417
measure: far.lit.warmed 1765
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [5.792, 6.328, 5.726, 5.788, 5.847, 5.836, 5.777, 5.703, 5.667, 5.697, 5.938, 5.788, 5.750, 5.818, 5.693, 5.706, 5.716, 5.724, 5.692, 5.819, 5.808, 5.734, 5.741, 5.647, 5.677, 5.825, 5.704, 5.782, 5.750, 5.795, 5.873, 5.824, 5.683, 5.869, 5.710, 5.801, 5.689, 5.927, 5.745, 5.775, 5.702, 5.819, 5.631, 6.356, 5.757, 5.895, 5.704, 5.689, 5.775, 5.783, 5.690, 5.810, 5.667, 5.870, 5.622, 5.872, 5.769, 5.649, 5.702, 5.855]
measure: far.lit.gpu_median_ms 5.769
measure: far.lit.gpu_least_ms 5.622
measure: far.lit.gpu_p90_ms 5.872
measure: far.lit.gpu_greatest_ms 6.356
measure: far.lit.idle_median_ms 0.286
measure: far.lit.idle_greatest_ms 1.159
measure: far.lit.preparation_median_ms 5.344
measure: far.lit.preparation_greatest_ms 6.641
measure: away.lit.warmed 1903
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [4.725, 4.647, 4.174, 4.125, 4.754, 4.144, 3.808, 3.977, 3.933, 4.133, 3.930, 4.191, 4.108, 4.232, 4.112, 4.099, 4.535, 4.201, 4.834, 5.037, 3.951, 3.385, 3.933, 3.592, 3.608, 4.080, 3.527, 3.665, 4.084, 3.808, 4.043, 4.157, 4.071, 4.127, 4.116, 4.460, 4.121, 4.243, 4.798, 5.072, 4.796, 4.537, 4.117, 4.289, 4.619, 4.114, 4.513, 4.134, 3.622, 4.118, 3.761, 4.120, 4.137, 4.119, 4.101, 4.225, 4.436, 4.129, 4.396, 4.105]
measure: away.lit.gpu_median_ms 4.125
measure: away.lit.gpu_least_ms 3.385
measure: away.lit.gpu_p90_ms 4.725
measure: away.lit.gpu_greatest_ms 5.072
measure: away.lit.idle_median_ms 1.173
measure: away.lit.idle_greatest_ms 2.289
measure: away.lit.preparation_median_ms 5.044
measure: away.lit.preparation_greatest_ms 5.562
measure: load.seconds 62.3
measure: floor.warmed 0
measure: floor.frames_timed 60
measure: floor.frames_untimed 0
measure: floor.gpu_ms [1.011, 0.586, 0.483, 0.492, 1.088, 0.463, 0.539, 0.603, 0.489, 0.670, 0.483, 0.400, 0.462, 0.582, 0.378, 0.443, 0.428, 0.477, 0.579, 0.568, 0.580, 0.509, 0.479, 0.518, 0.458, 0.546, 0.416, 0.530, 0.464, 0.408, 0.481, 0.517, 0.654, 0.531, 0.566, 0.539, 0.459, 0.515, 0.486, 0.586, 0.393, 0.490, 0.463, 0.338, 0.427, 0.343, 0.486, 0.407, 0.500, 0.349, 0.568, 0.418, 0.353, 0.383, 0.558, 0.418, 0.457, 0.409, 0.506, 0.545]
measure: floor.gpu_median_ms 0.486
measure: floor.gpu_least_ms 0.338
measure: floor.gpu_p90_ms 0.586
measure: floor.gpu_greatest_ms 1.088
measure: floor.idle_median_ms 0.197
measure: floor.idle_greatest_ms 0.351
measure: floor.preparation_median_ms 0.015
measure: floor.preparation_greatest_ms 0.029
measure: marks.entries.capacity 39083
measure: marks.entries.peak 31266
measure: marks.entries.refused 0
measure: marks.pipeline_0.capacity 158600
measure: marks.pipeline_0.peak 126880
measure: marks.pipeline_0.refused 0
measure: marks.pipeline_1.capacity 158560
measure: marks.pipeline_1.peak 126848
measure: marks.pipeline_1.refused 0
measure: marks.pipeline_2.capacity 154400
measure: marks.pipeline_2.peak 123520
measure: marks.pipeline_2.refused 0
measure: marks.pipeline_3.capacity 157700
measure: marks.pipeline_3.peak 126160
measure: marks.pipeline_3.refused 0
test gpu::scene::the_fields_frame_at_each_station ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 183.79s


---- p3.t128

running 1 test
measure: device.backend vulkan
measure: device.adapter Apple M1
measure: device.driver MoltenVK 1.4.2
measure: device.coherent_host_memory true
measure: frame_workers 2
measure: scene.pack_bytes 28014761
measure: scene.regions 144
measure: scene.instances 500000
measure: scene.moving 50000
measure: scene.arrival_frames 3
measure: scene.carried_bytes 45754888
measure: near.triangles 499936
measure: near.instances 27242
measure: near.within_a_margin 0
measure: near.drawn_otherwise 0
measure: near.verdict held
measure: lit_target.format Rgba8Unorm
measure: lit_target.bytes_a_pixel 4
measure: g_buffer.bytes_a_pixel 28
measure: depth.bytes_a_pixel 4
measure: memory.base block 0: 15335424 bytes from 15335424
measure: memory.normal block 0: 15335424 bytes from 30670848
measure: memory.emissive block 0: 29753344 bytes from 46006272
measure: memory.motion block 0: 29753344 bytes from 75759616
measure: memory.distance block 0: 15335424 bytes from 105512960
measure: memory.depth block 0: 15335424 bytes from 0
measure: memory.block_bytes [120848384]
measure: near.largest_bin 42
measure: near.bins_past_31 2496
measure: far.triangles 500256
measure: far.instances 31266
measure: far.within_a_margin 1
measure: far.drawn_otherwise 0
measure: far.verdict held
measure: far.largest_bin 160
measure: far.bins_past_31 8
measure: away.triangles 0
measure: away.instances 0
measure: away.within_a_margin 0
measure: away.drawn_otherwise 0
measure: away.verdict held
measure: away.largest_bin 42
measure: away.bins_past_31 2496
measure: layout bracket
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1805
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [6.234, 5.357, 5.203, 5.148, 5.183, 5.192, 5.186, 5.165, 5.193, 5.154, 5.172, 5.184, 5.185, 5.140, 5.185, 5.160, 5.183, 5.267, 5.178, 5.174, 5.238, 5.197, 5.174, 5.279, 5.264, 5.190, 5.201, 5.178, 5.210, 5.277, 5.153, 5.203, 5.171, 5.163, 5.198, 5.163, 5.154, 5.189, 5.193, 5.250, 5.163, 5.194, 5.157, 5.203, 5.189, 5.165, 5.157, 5.255, 5.244, 5.220, 5.176, 5.143, 5.254, 5.131, 5.144, 5.248, 5.139, 5.207, 5.254, 5.219]
measure: near.unlit.gpu_median_ms 5.189
measure: near.unlit.gpu_least_ms 5.131
measure: near.unlit.gpu_p90_ms 5.255
measure: near.unlit.gpu_greatest_ms 6.234
measure: near.unlit.idle_median_ms 0.448
measure: near.unlit.idle_greatest_ms 0.906
measure: near.unlit.preparation_median_ms 5.381
measure: near.unlit.preparation_greatest_ms 6.532
measure: far.unlit.warmed 1734
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [6.454, 6.017, 5.996, 6.012, 5.911, 5.931, 5.976, 5.936, 5.975, 5.907, 5.963, 5.832, 5.983, 5.877, 6.040, 6.024, 6.061, 5.856, 5.908, 5.831, 5.924, 5.973, 5.954, 5.971, 5.882, 5.928, 6.016, 6.037, 5.995, 5.871, 5.903, 5.840, 5.835, 6.029, 6.000, 6.053, 5.886, 5.921, 5.981, 5.987, 5.826, 6.000, 5.900, 5.991, 6.008, 6.002, 5.959, 6.046, 6.005, 5.953, 5.865, 5.897, 5.946, 5.887, 5.945, 5.999, 6.018, 5.914, 5.843, 5.964]
measure: far.unlit.gpu_median_ms 5.963
measure: far.unlit.gpu_least_ms 5.826
measure: far.unlit.gpu_p90_ms 6.029
measure: far.unlit.gpu_greatest_ms 6.454
measure: far.unlit.idle_median_ms 0.273
measure: far.unlit.idle_greatest_ms 0.359
measure: far.unlit.preparation_median_ms 5.412
measure: far.unlit.preparation_greatest_ms 5.845
measure: away.unlit.warmed 1906
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [4.469, 5.229, 4.380, 5.067, 5.027, 4.375, 3.285, 3.788, 3.628, 3.640, 4.169, 3.608, 4.031, 4.135, 3.633, 4.355, 4.161, 3.873, 4.380, 4.010, 4.305, 5.034, 4.247, 4.399, 4.349, 4.329, 3.641, 4.347, 3.601, 3.643, 4.172, 3.642, 3.614, 4.376, 3.597, 3.582, 4.386, 3.625, 3.179, 3.497, 3.555, 3.646, 3.606, 4.145, 3.575, 4.104, 3.940, 3.596, 4.312, 4.186, 3.818, 4.350, 4.058, 4.296, 4.353, 4.179, 4.366, 4.403, 4.883, 5.367]
measure: away.unlit.gpu_median_ms 4.161
measure: away.unlit.gpu_least_ms 3.179
measure: away.unlit.gpu_p90_ms 4.469
measure: away.unlit.gpu_greatest_ms 5.367
measure: away.unlit.idle_median_ms 1.201
measure: away.unlit.idle_greatest_ms 2.784
measure: away.unlit.preparation_median_ms 5.038
measure: away.unlit.preparation_greatest_ms 5.663
measure: near.lit.warmed 1293
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [8.799, 8.238, 8.312, 8.147, 8.191, 8.197, 8.209, 8.190, 8.246, 8.248, 8.265, 8.211, 8.182, 8.244, 8.261, 8.273, 8.254, 8.253, 8.238, 8.152, 8.196, 8.200, 8.274, 8.290, 8.248, 8.176, 8.317, 8.324, 8.150, 8.285, 8.258, 8.323, 8.182, 8.172, 8.216, 8.220, 8.266, 8.219, 8.267, 8.274, 8.088, 8.207, 8.178, 8.241, 8.246, 8.312, 8.184, 8.212, 8.092, 8.268, 8.253, 8.246, 8.207, 8.262, 8.171, 8.136, 8.321, 8.214, 8.191, 8.287]
measure: near.lit.gpu_median_ms 8.241
measure: near.lit.gpu_least_ms 8.088
measure: near.lit.gpu_p90_ms 8.312
measure: near.lit.gpu_greatest_ms 8.799
measure: near.lit.idle_median_ms 0.258
measure: near.lit.idle_greatest_ms 0.319
measure: near.lit.preparation_median_ms 5.733
measure: near.lit.preparation_greatest_ms 6.386
measure: far.lit.warmed 1664
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [6.841, 6.456, 6.350, 6.403, 6.316, 6.295, 6.170, 6.360, 6.235, 6.342, 6.322, 6.385, 6.273, 6.388, 6.271, 6.306, 6.323, 6.252, 6.379, 6.384, 6.306, 6.360, 6.424, 6.283, 6.356, 6.346, 6.305, 6.280, 6.340, 6.361, 6.335, 6.255, 6.246, 6.369, 6.341, 6.324, 6.404, 6.412, 6.490, 6.295, 6.361, 6.316, 6.425, 6.332, 6.314, 6.289, 6.364, 6.368, 6.296, 6.314, 6.305, 6.383, 6.332, 6.312, 6.351, 6.268, 6.313, 6.269, 6.288, 6.326]
measure: far.lit.gpu_median_ms 6.332
measure: far.lit.gpu_least_ms 6.170
measure: far.lit.gpu_p90_ms 6.404
measure: far.lit.gpu_greatest_ms 6.841
measure: far.lit.idle_median_ms 0.275
measure: far.lit.idle_greatest_ms 0.538
measure: far.lit.preparation_median_ms 5.501
measure: far.lit.preparation_greatest_ms 6.519
measure: away.lit.warmed 1902
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [4.934, 4.146, 4.104, 4.181, 4.223, 4.162, 4.560, 4.378, 4.165, 5.217, 4.613, 4.345, 4.914, 3.901, 3.670, 4.115, 3.956, 3.590, 4.115, 4.169, 3.946, 4.134, 4.208, 4.349, 4.152, 4.310, 4.657, 4.130, 4.339, 4.655, 4.110, 4.458, 4.680, 4.157, 4.629, 4.599, 4.190, 4.237, 4.836, 4.288, 4.151, 4.292, 4.140, 3.625, 4.158, 3.661, 4.145, 4.116, 4.044, 4.138, 4.163, 4.360, 4.170, 4.343, 4.139, 4.138, 4.153, 4.360, 4.176, 4.346]
measure: away.lit.gpu_median_ms 4.170
measure: away.lit.gpu_least_ms 3.590
measure: away.lit.gpu_p90_ms 4.655
measure: away.lit.gpu_greatest_ms 5.217
measure: away.lit.idle_median_ms 1.126
measure: away.lit.idle_greatest_ms 2.012
measure: away.lit.preparation_median_ms 5.153
measure: away.lit.preparation_greatest_ms 5.663
measure: load.seconds 62.4
measure: floor.warmed 0
measure: floor.frames_timed 60
measure: floor.frames_untimed 0
measure: floor.gpu_ms [1.145, 0.375, 0.953, 0.374, 0.632, 0.438, 0.414, 0.443, 0.444, 0.502, 0.414, 0.564, 0.496, 0.528, 0.459, 0.362, 0.403, 0.410, 0.610, 0.454, 0.360, 0.492, 0.419, 0.419, 0.462, 0.557, 0.390, 0.455, 0.349, 0.548, 0.415, 0.530, 0.438, 0.418, 0.518, 0.433, 0.408, 0.559, 0.402, 0.421, 0.405, 0.393, 0.369, 0.472, 0.438, 0.387, 0.401, 0.393, 0.334, 0.406, 0.371, 0.503, 0.396, 0.396, 0.369, 0.441, 0.353, 0.544, 0.440, 0.441]
measure: floor.gpu_median_ms 0.433
measure: floor.gpu_least_ms 0.334
measure: floor.gpu_p90_ms 0.557
measure: floor.gpu_greatest_ms 1.145
measure: floor.idle_median_ms 0.183
measure: floor.idle_greatest_ms 0.320
measure: floor.preparation_median_ms 0.014
measure: floor.preparation_greatest_ms 0.030
measure: marks.entries.capacity 39083
measure: marks.entries.peak 31266
measure: marks.entries.refused 0
measure: marks.pipeline_0.capacity 158600
measure: marks.pipeline_0.peak 126880
measure: marks.pipeline_0.refused 0
measure: marks.pipeline_1.capacity 158560
measure: marks.pipeline_1.peak 126848
measure: marks.pipeline_1.refused 0
measure: marks.pipeline_2.capacity 154400
measure: marks.pipeline_2.peak 123520
measure: marks.pipeline_2.refused 0
measure: marks.pipeline_3.capacity 157700
measure: marks.pipeline_3.peak 126160
measure: marks.pipeline_3.refused 0
test gpu::scene::the_fields_frame_at_each_station ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 184.08s
```
