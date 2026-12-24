# scene-500k under moltenvk, apple-m1, 2026-12-24 (a GPU of 8 cores and 16 GiB of memory; read against no criterion)

Milestone 3's criteria 2 and 3: the GPU's time for the frame of `field-500k`, cooked, packed, streamed through the asset store and drawn at 2560 by 1440 with no validator, sixty frames after ten seconds of them at each of three stations with no light and lit by 256; the cull's verdict and the counts at each station, the pipelines made cold and warm, and the memory of the frame's transients. Threshold: the median of the sixty frames with no light at each station: 4 ms on the M1 on native Metal (criterion 3), 2 ms on an RTX 3060-class GPU on Vulkan (criterion 2), and nothing under MoltenVK or KosmicKrisp (milestone 3 plan, section 4 and decisions 5.2 to 5.4 and 5.17).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 2 |
| Commit | `40a579d76f66` |
| Profile | release |
| Command | `cargo xtask measure scene-500k --driver moltenvk --out .../files`, which ran `LACTOSE_GPU_SHADERS=.../target/measure/shaders/shaders LACTOSE_MEASURE_LAYOUT=bracket cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=gpu::scene::the_fields_frame_at_each_station)'` |
| Load average | 1.41 1.73 1.70 before, 2.39 1.88 1.75 after |
| Device | Apple M1, vendor 0x106b, device 0x1b020207 |
| Driver | MoltenVK 1.4.2, driver version 0.2.2210, `--driver moltenvk` |
| Vulkan | the device's API 1.4.357, the instance's 1.4.363 |
| Loader | the Vulkan SDK 1.4.363.1's |
| Validation | off: no layer loaded, as `vulkaninfo` under the same environment lists none; the loader's implicit and explicit layer paths an empty directory (`VK_IMPLICIT_LAYER_PATH`, `VK_LAYER_PATH`) and no loader settings file in reach; no Metal API or shader validation |
| Presentation | none: the run makes no surface and presents nothing, so it has no present mode and reads no display's refresh rate |
| Ring memory | type 1 of 3, DEVICE_LOCAL + HOST_VISIBLE + HOST_COHERENT + HOST_CACHED (0x000f): the first `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the buffer's own memory-type bits unreported |
| Environment | `DYLD_FALLBACK_LIBRARY_PATH=<sdk>/lib`, `VK_DRIVER_FILES=<sdk>/share/vulkan/icd.d/MoltenVK_icd.json`, `VK_IMPLICIT_LAYER_PATH=.../target/measure/no-layers`, `VK_LAYER_PATH=.../target/measure/no-layers`, `XDG_CONFIG_HOME=.../target/measure/no-layers`, `XDG_DATA_HOME=.../target/measure/no-layers`, `XDG_CONFIG_DIRS=.../target/measure/no-layers`, `XDG_DATA_DIRS=.../target/measure/no-layers`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1` |
| Timed in | bracket: two timestamps in submits of their own on either side of the frame's, each waiting on the one before, so a time holds the handoffs between the three and the host's submit of the frame. `floor` is a frame that clears the target and draws nothing, read so, and is never subtracted. An `idle` interval is from a frame's submit to the next one's less its time |
| High-water marks | the most any frame of the run drew, the untimed checks and every timed frame among them, with every region of the field held and under the field's own view at its three stations: of the entry table in entries, and of each pipeline's range of the compacted buffer in triangles. Counts, and no times |
| Machine's memory | 16 GiB |
| GPU's dedicated memory | none, unified |
| GPU's cores | 8 |
| Power source | mains, at each of 2 samples |
| Power and thermal caps | none, at each of 2 samples |
| Power and thermal state | low-power mode off, at each of 2 samples |

## Figures

| Figure | Value |
|---|---|
| `device.backend` | vulkan |
| `device.adapter` | Apple M1 |
| `device.driver` | MoltenVK 1.4.2 |
| `device.coherent_host_memory` | true |
| `frame_workers` | 2 |
| `scene.pack_bytes` | 28014761 |
| `scene.regions` | 144 |
| `scene.instances` | 500000 |
| `scene.moving` | 50000 |
| `scene.arrival_frames` | 3 |
| `scene.carried_bytes` | 45754888 |
| `near.triangles` | 499936 |
| `near.instances` | 27242 |
| `near.within_a_margin` | 0 |
| `near.drawn_otherwise` | 0 |
| `near.verdict` | held |
| `lit_target.format` | Rgba8Unorm |
| `lit_target.bytes_a_pixel` | 4 |
| `g_buffer.bytes_a_pixel` | 28 |
| `depth.bytes_a_pixel` | 4 |
| `memory.base` | block 0: 15335424 bytes from 15335424 |
| `memory.normal` | block 0: 15335424 bytes from 30670848 |
| `memory.emissive` | block 0: 29753344 bytes from 46006272 |
| `memory.motion` | block 0: 29753344 bytes from 75759616 |
| `memory.distance` | block 0: 15335424 bytes from 105512960 |
| `memory.depth` | block 0: 15335424 bytes from 0 |
| `memory.block_bytes` | [120848384] |
| `near.largest_bin` | 42 |
| `near.bins_past_31` | 2496 |
| `far.triangles` | 500256 |
| `far.instances` | 31266 |
| `far.within_a_margin` | 1 |
| `far.drawn_otherwise` | 0 |
| `far.verdict` | held |
| `far.largest_bin` | 160 |
| `far.bins_past_31` | 8 |
| `away.triangles` | 0 |
| `away.instances` | 0 |
| `away.within_a_margin` | 0 |
| `away.drawn_otherwise` | 0 |
| `away.verdict` | held |
| `away.largest_bin` | 42 |
| `away.bins_past_31` | 2496 |
| `layout` | bracket |
| `near.unlit.warmed` | 1764 |
| `near.unlit.frames_timed` | 60 |
| `near.unlit.frames_untimed` | 0 |
| `near.unlit.gpu_ms` | [4.742, 5.053, 4.794, 4.777, 4.758, 4.800, 4.722, 4.739, 4.820, 4.743, 4.716, 4.779, 4.746, 4.717, 4.718, 4.820, 4.743, 4.756, 4.747, 4.739, 4.747, 4.784, 4.725, 5.855, 4.729, 4.794, 4.767, 4.753, 4.811, 4.717, 4.783, 4.752, 4.733, 4.794, 4.766, 4.747, 4.814, 4.746, 4.746, 4.747, 4.812, 4.722, 4.748, 4.717, 4.735, 4.781, 4.749, 4.747, 4.851, 4.782, 4.794, 4.790, 4.731, 4.700, 4.733, 4.738, 4.737, 4.734, 4.882, 4.745] |
| `near.unlit.gpu_median_ms` | 4.747 |
| `near.unlit.gpu_least_ms` | 4.700 |
| `near.unlit.gpu_p90_ms` | 4.814 |
| `near.unlit.gpu_greatest_ms` | 5.855 |
| `near.unlit.idle_median_ms` | 1.036 |
| `near.unlit.idle_greatest_ms` | 1.575 |
| `near.unlit.preparation_median_ms` | 5.553 |
| `near.unlit.preparation_greatest_ms` | 6.073 |
| `far.unlit.warmed` | 1768 |
| `far.unlit.frames_timed` | 60 |
| `far.unlit.frames_untimed` | 0 |
| `far.unlit.gpu_ms` | [5.760, 5.151, 5.080, 5.069, 5.059, 5.097, 5.029, 5.076, 5.042, 5.046, 5.093, 5.194, 5.081, 5.052, 5.064, 5.047, 5.071, 5.066, 5.059, 5.074, 5.102, 5.174, 5.173, 5.083, 5.063, 5.117, 5.066, 5.059, 5.115, 5.054, 5.075, 5.071, 5.063, 5.027, 5.069, 5.163, 5.080, 5.068, 5.080, 5.094, 5.075, 5.076, 5.077, 5.079, 5.119, 5.076, 5.055, 5.088, 5.066, 5.044, 5.126, 5.066, 5.070, 5.156, 5.187, 5.054, 5.082, 5.098, 5.047, 5.092] |
| `far.unlit.gpu_median_ms` | 5.076 |
| `far.unlit.gpu_least_ms` | 5.027 |
| `far.unlit.gpu_p90_ms` | 5.156 |
| `far.unlit.gpu_greatest_ms` | 5.760 |
| `far.unlit.idle_median_ms` | 0.768 |
| `far.unlit.idle_greatest_ms` | 1.160 |
| `far.unlit.preparation_median_ms` | 5.590 |
| `far.unlit.preparation_greatest_ms` | 5.977 |
| `away.unlit.warmed` | 1885 |
| `away.unlit.frames_timed` | 60 |
| `away.unlit.frames_untimed` | 0 |
| `away.unlit.gpu_ms` | [3.662, 4.705, 4.147, 3.810, 4.379, 4.354, 5.458, 4.335, 4.957, 4.347, 4.300, 3.947, 4.349, 4.411, 4.383, 4.350, 4.350, 4.110, 3.440, 4.100, 3.722, 3.625, 4.423, 3.639, 3.133, 3.607, 3.370, 3.495, 3.577, 4.069, 3.576, 3.942, 4.274, 3.630, 4.361, 4.129, 3.847, 4.358, 4.029, 4.116, 4.393, 4.223, 4.351, 4.347, 4.547, 4.513, 5.450, 5.344, 4.183, 3.289, 4.232, 4.165, 3.736, 4.329, 4.361, 4.103, 4.363, 4.343, 4.332, 3.565] |
| `away.unlit.gpu_median_ms` | 4.232 |
| `away.unlit.gpu_least_ms` | 3.133 |
| `away.unlit.gpu_p90_ms` | 4.513 |
| `away.unlit.gpu_greatest_ms` | 5.458 |
| `away.unlit.idle_median_ms` | 1.191 |
| `away.unlit.idle_greatest_ms` | 2.425 |
| `away.unlit.preparation_median_ms` | 5.085 |
| `away.unlit.preparation_greatest_ms` | 5.562 |
| `near.lit.warmed` | 1373 |
| `near.lit.frames_timed` | 60 |
| `near.lit.frames_untimed` | 0 |
| `near.lit.gpu_ms` | [8.367, 7.796, 7.826, 7.810, 7.810, 7.787, 7.782, 7.699, 7.869, 7.659, 7.788, 7.826, 7.776, 7.786, 7.818, 7.745, 7.772, 7.805, 7.779, 7.758, 7.691, 7.708, 7.659, 7.835, 7.776, 7.788, 7.644, 7.815, 7.854, 7.774, 7.854, 7.746, 7.800, 7.727, 7.816, 7.806, 7.847, 7.820, 7.769, 7.842, 7.773, 7.850, 7.863, 7.771, 7.881, 7.748, 7.746, 7.743, 7.770, 7.845, 7.851, 7.734, 7.834, 7.838, 7.772, 7.779, 7.726, 7.788, 7.736, 7.762] |
| `near.lit.gpu_median_ms` | 7.787 |
| `near.lit.gpu_least_ms` | 7.644 |
| `near.lit.gpu_p90_ms` | 7.851 |
| `near.lit.gpu_greatest_ms` | 8.367 |
| `near.lit.idle_median_ms` | 0.250 |
| `near.lit.idle_greatest_ms` | 0.415 |
| `near.lit.preparation_median_ms` | 5.886 |
| `near.lit.preparation_greatest_ms` | 6.379 |
| `far.lit.warmed` | 1752 |
| `far.lit.frames_timed` | 60 |
| `far.lit.frames_untimed` | 0 |
| `far.lit.gpu_ms` | [6.146, 6.120, 5.402, 5.397, 5.505, 5.457, 5.388, 5.435, 5.388, 5.432, 5.442, 5.386, 5.343, 5.544, 5.398, 5.398, 5.427, 5.469, 5.469, 5.400, 5.443, 5.475, 5.426, 5.428, 5.466, 5.435, 5.425, 5.397, 5.579, 5.450, 5.433, 5.385, 5.440, 5.528, 5.390, 5.403, 5.475, 5.463, 5.454, 5.465, 5.434, 5.553, 5.458, 5.415, 5.446, 5.477, 5.433, 5.437, 5.457, 5.493, 5.406, 5.438, 5.423, 5.428, 5.427, 5.400, 5.410, 5.414, 5.413, 5.519] |
| `far.lit.gpu_median_ms` | 5.435 |
| `far.lit.gpu_least_ms` | 5.343 |
| `far.lit.gpu_p90_ms` | 5.519 |
| `far.lit.gpu_greatest_ms` | 6.146 |
| `far.lit.idle_median_ms` | 0.389 |
| `far.lit.idle_greatest_ms` | 0.774 |
| `far.lit.preparation_median_ms` | 5.592 |
| `far.lit.preparation_greatest_ms` | 5.964 |
| `away.lit.warmed` | 1860 |
| `away.lit.frames_timed` | 60 |
| `away.lit.frames_untimed` | 0 |
| `away.lit.gpu_ms` | [4.325, 4.099, 4.028, 4.180, 4.096, 4.320, 4.687, 4.121, 4.961, 4.754, 4.156, 5.197, 5.097, 4.597, 4.179, 4.936, 4.139, 3.639, 4.167, 3.902, 3.590, 4.108, 3.708, 3.614, 4.115, 3.858, 4.166, 4.107, 4.062, 4.148, 4.195, 4.493, 4.117, 4.179, 4.780, 4.132, 4.333, 4.577, 4.120, 4.122, 3.955, 4.018, 4.118, 4.334, 4.270, 4.372, 4.813, 4.274, 4.148, 4.399, 4.170, 4.126, 4.655, 4.214, 3.292, 3.943, 3.592, 3.558, 4.103, 3.630] |
| `away.lit.gpu_median_ms` | 4.148 |
| `away.lit.gpu_least_ms` | 3.292 |
| `away.lit.gpu_p90_ms` | 4.754 |
| `away.lit.gpu_greatest_ms` | 5.197 |
| `away.lit.idle_median_ms` | 1.261 |
| `away.lit.idle_greatest_ms` | 2.303 |
| `away.lit.preparation_median_ms` | 5.166 |
| `away.lit.preparation_greatest_ms` | 5.733 |
| `load.seconds` | 62.3 |
| `floor.warmed` | 0 |
| `floor.frames_timed` | 60 |
| `floor.frames_untimed` | 0 |
| `floor.gpu_ms` | [1.307, 1.069, 0.474, 0.475, 0.506, 0.578, 0.596, 0.501, 0.503, 0.567, 0.361, 0.507, 0.405, 0.421, 0.597, 0.575, 0.524, 0.395, 0.471, 0.393, 0.624, 0.500, 0.521, 0.491, 0.445, 0.514, 0.603, 0.465, 0.502, 0.524, 0.565, 0.657, 0.536, 0.484, 0.558, 0.503, 0.500, 0.474, 0.534, 0.553, 0.530, 0.525, 0.428, 0.494, 0.543, 0.505, 0.502, 0.567, 0.477, 0.425, 0.546, 0.609, 0.577, 0.571, 0.589, 0.475, 0.566, 0.541, 0.453, 0.532] |
| `floor.gpu_median_ms` | 0.521 |
| `floor.gpu_least_ms` | 0.361 |
| `floor.gpu_p90_ms` | 0.597 |
| `floor.gpu_greatest_ms` | 1.307 |
| `floor.idle_median_ms` | 0.211 |
| `floor.idle_greatest_ms` | 0.312 |
| `floor.preparation_median_ms` | 0.014 |
| `floor.preparation_greatest_ms` | 0.028 |
| `marks.entries.capacity` | 39083 |
| `marks.entries.peak` | 31266 |
| `marks.entries.refused` | 0 |
| `marks.pipeline_0.capacity` | 158600 |
| `marks.pipeline_0.peak` | 126880 |
| `marks.pipeline_0.refused` | 0 |
| `marks.pipeline_1.capacity` | 158560 |
| `marks.pipeline_1.peak` | 126848 |
| `marks.pipeline_1.refused` | 0 |
| `marks.pipeline_2.capacity` | 154400 |
| `marks.pipeline_2.peak` | 123520 |
| `marks.pipeline_2.refused` | 0 |
| `marks.pipeline_3.capacity` | 157700 |
| `marks.pipeline_3.peak` | 126160 |
| `marks.pipeline_3.refused` | 0 |
| `layout.in_submit.dispatch` | held, 0 of 64 rounds outside the band, at most 1.981083ms short |
| `layout.in_submit.render_pass` | failed, 3 of 64 rounds outside the band, at most 10.300416ms short |
| `layout.bracket.timestamps_around_a_lagging_dispatch_read_its_lag` | held |
| `layout.bracket.timestamps_in_submits_around_a_lagging_render_pass_read_its_lag` | held |
| `pipelines.cold.count` | 58 |
| `pipelines.cold.creation_ms` | 65.681 |
| `pipelines.cold.stage_hits` | 83 |
| `pipelines.cold.stage_misses` | 17 |
| `pipelines.cold.feedback_vertex_ms` | 6.615 |
| `pipelines.cold.feedback_fragment_ms` | 8.946 |
| `pipelines.cold.feedback_compute_ms` | 4.227 |
| `pipelines.cache_bytes` | 207793 |
| `pipelines.warm.count` | 58 |
| `pipelines.warm.creation_ms` | 48.189 |
| `pipelines.warm.stage_hits` | 100 |
| `pipelines.warm.stage_misses` | 0 |
| `pipelines.warm.feedback_vertex_ms` | 3.015 |
| `pipelines.warm.feedback_fragment_ms` | 2.701 |
| `pipelines.warm.feedback_compute_ms` | 0.072 |

## Output

```text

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
measure: near.unlit.warmed 1764
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [4.742, 5.053, 4.794, 4.777, 4.758, 4.800, 4.722, 4.739, 4.820, 4.743, 4.716, 4.779, 4.746, 4.717, 4.718, 4.820, 4.743, 4.756, 4.747, 4.739, 4.747, 4.784, 4.725, 5.855, 4.729, 4.794, 4.767, 4.753, 4.811, 4.717, 4.783, 4.752, 4.733, 4.794, 4.766, 4.747, 4.814, 4.746, 4.746, 4.747, 4.812, 4.722, 4.748, 4.717, 4.735, 4.781, 4.749, 4.747, 4.851, 4.782, 4.794, 4.790, 4.731, 4.700, 4.733, 4.738, 4.737, 4.734, 4.882, 4.745]
measure: near.unlit.gpu_median_ms 4.747
measure: near.unlit.gpu_least_ms 4.700
measure: near.unlit.gpu_p90_ms 4.814
measure: near.unlit.gpu_greatest_ms 5.855
measure: near.unlit.idle_median_ms 1.036
measure: near.unlit.idle_greatest_ms 1.575
measure: near.unlit.preparation_median_ms 5.553
measure: near.unlit.preparation_greatest_ms 6.073
measure: far.unlit.warmed 1768
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [5.760, 5.151, 5.080, 5.069, 5.059, 5.097, 5.029, 5.076, 5.042, 5.046, 5.093, 5.194, 5.081, 5.052, 5.064, 5.047, 5.071, 5.066, 5.059, 5.074, 5.102, 5.174, 5.173, 5.083, 5.063, 5.117, 5.066, 5.059, 5.115, 5.054, 5.075, 5.071, 5.063, 5.027, 5.069, 5.163, 5.080, 5.068, 5.080, 5.094, 5.075, 5.076, 5.077, 5.079, 5.119, 5.076, 5.055, 5.088, 5.066, 5.044, 5.126, 5.066, 5.070, 5.156, 5.187, 5.054, 5.082, 5.098, 5.047, 5.092]
measure: far.unlit.gpu_median_ms 5.076
measure: far.unlit.gpu_least_ms 5.027
measure: far.unlit.gpu_p90_ms 5.156
measure: far.unlit.gpu_greatest_ms 5.760
measure: far.unlit.idle_median_ms 0.768
measure: far.unlit.idle_greatest_ms 1.160
measure: far.unlit.preparation_median_ms 5.590
measure: far.unlit.preparation_greatest_ms 5.977
measure: away.unlit.warmed 1885
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [3.662, 4.705, 4.147, 3.810, 4.379, 4.354, 5.458, 4.335, 4.957, 4.347, 4.300, 3.947, 4.349, 4.411, 4.383, 4.350, 4.350, 4.110, 3.440, 4.100, 3.722, 3.625, 4.423, 3.639, 3.133, 3.607, 3.370, 3.495, 3.577, 4.069, 3.576, 3.942, 4.274, 3.630, 4.361, 4.129, 3.847, 4.358, 4.029, 4.116, 4.393, 4.223, 4.351, 4.347, 4.547, 4.513, 5.450, 5.344, 4.183, 3.289, 4.232, 4.165, 3.736, 4.329, 4.361, 4.103, 4.363, 4.343, 4.332, 3.565]
measure: away.unlit.gpu_median_ms 4.232
measure: away.unlit.gpu_least_ms 3.133
measure: away.unlit.gpu_p90_ms 4.513
measure: away.unlit.gpu_greatest_ms 5.458
measure: away.unlit.idle_median_ms 1.191
measure: away.unlit.idle_greatest_ms 2.425
measure: away.unlit.preparation_median_ms 5.085
measure: away.unlit.preparation_greatest_ms 5.562
measure: near.lit.warmed 1373
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [8.367, 7.796, 7.826, 7.810, 7.810, 7.787, 7.782, 7.699, 7.869, 7.659, 7.788, 7.826, 7.776, 7.786, 7.818, 7.745, 7.772, 7.805, 7.779, 7.758, 7.691, 7.708, 7.659, 7.835, 7.776, 7.788, 7.644, 7.815, 7.854, 7.774, 7.854, 7.746, 7.800, 7.727, 7.816, 7.806, 7.847, 7.820, 7.769, 7.842, 7.773, 7.850, 7.863, 7.771, 7.881, 7.748, 7.746, 7.743, 7.770, 7.845, 7.851, 7.734, 7.834, 7.838, 7.772, 7.779, 7.726, 7.788, 7.736, 7.762]
measure: near.lit.gpu_median_ms 7.787
measure: near.lit.gpu_least_ms 7.644
measure: near.lit.gpu_p90_ms 7.851
measure: near.lit.gpu_greatest_ms 8.367
measure: near.lit.idle_median_ms 0.250
measure: near.lit.idle_greatest_ms 0.415
measure: near.lit.preparation_median_ms 5.886
measure: near.lit.preparation_greatest_ms 6.379
measure: far.lit.warmed 1752
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [6.146, 6.120, 5.402, 5.397, 5.505, 5.457, 5.388, 5.435, 5.388, 5.432, 5.442, 5.386, 5.343, 5.544, 5.398, 5.398, 5.427, 5.469, 5.469, 5.400, 5.443, 5.475, 5.426, 5.428, 5.466, 5.435, 5.425, 5.397, 5.579, 5.450, 5.433, 5.385, 5.440, 5.528, 5.390, 5.403, 5.475, 5.463, 5.454, 5.465, 5.434, 5.553, 5.458, 5.415, 5.446, 5.477, 5.433, 5.437, 5.457, 5.493, 5.406, 5.438, 5.423, 5.428, 5.427, 5.400, 5.410, 5.414, 5.413, 5.519]
measure: far.lit.gpu_median_ms 5.435
measure: far.lit.gpu_least_ms 5.343
measure: far.lit.gpu_p90_ms 5.519
measure: far.lit.gpu_greatest_ms 6.146
measure: far.lit.idle_median_ms 0.389
measure: far.lit.idle_greatest_ms 0.774
measure: far.lit.preparation_median_ms 5.592
measure: far.lit.preparation_greatest_ms 5.964
measure: away.lit.warmed 1860
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [4.325, 4.099, 4.028, 4.180, 4.096, 4.320, 4.687, 4.121, 4.961, 4.754, 4.156, 5.197, 5.097, 4.597, 4.179, 4.936, 4.139, 3.639, 4.167, 3.902, 3.590, 4.108, 3.708, 3.614, 4.115, 3.858, 4.166, 4.107, 4.062, 4.148, 4.195, 4.493, 4.117, 4.179, 4.780, 4.132, 4.333, 4.577, 4.120, 4.122, 3.955, 4.018, 4.118, 4.334, 4.270, 4.372, 4.813, 4.274, 4.148, 4.399, 4.170, 4.126, 4.655, 4.214, 3.292, 3.943, 3.592, 3.558, 4.103, 3.630]
measure: away.lit.gpu_median_ms 4.148
measure: away.lit.gpu_least_ms 3.292
measure: away.lit.gpu_p90_ms 4.754
measure: away.lit.gpu_greatest_ms 5.197
measure: away.lit.idle_median_ms 1.261
measure: away.lit.idle_greatest_ms 2.303
measure: away.lit.preparation_median_ms 5.166
measure: away.lit.preparation_greatest_ms 5.733
measure: load.seconds 62.3
measure: floor.warmed 0
measure: floor.frames_timed 60
measure: floor.frames_untimed 0
measure: floor.gpu_ms [1.307, 1.069, 0.474, 0.475, 0.506, 0.578, 0.596, 0.501, 0.503, 0.567, 0.361, 0.507, 0.405, 0.421, 0.597, 0.575, 0.524, 0.395, 0.471, 0.393, 0.624, 0.500, 0.521, 0.491, 0.445, 0.514, 0.603, 0.465, 0.502, 0.524, 0.565, 0.657, 0.536, 0.484, 0.558, 0.503, 0.500, 0.474, 0.534, 0.553, 0.530, 0.525, 0.428, 0.494, 0.543, 0.505, 0.502, 0.567, 0.477, 0.425, 0.546, 0.609, 0.577, 0.571, 0.589, 0.475, 0.566, 0.541, 0.453, 0.532]
measure: floor.gpu_median_ms 0.521
measure: floor.gpu_least_ms 0.361
measure: floor.gpu_p90_ms 0.597
measure: floor.gpu_greatest_ms 1.307
measure: floor.idle_median_ms 0.211
measure: floor.idle_greatest_ms 0.312
measure: floor.preparation_median_ms 0.014
measure: floor.preparation_greatest_ms 0.028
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 114 filtered out; finished in 183.82s
```
