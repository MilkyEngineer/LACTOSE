# scene-500k under kosmickrisp, apple-m1, 2026-12-24 (a GPU of 8 cores and 16 GiB of memory; read against no criterion)

Milestone 3's criteria 2 and 3: the GPU's time for the frame of `field-500k`, cooked, packed, streamed through the asset store and drawn at 2560 by 1440 with no validator, sixty frames after ten seconds of them at each of three stations with no light and lit by 256; the cull's verdict and the counts at each station, the pipelines made cold and warm, and the memory of the frame's transients. Threshold: the median of the sixty frames with no light at each station: 4 ms on the M1 on native Metal (criterion 3), 2 ms on an RTX 3060-class GPU on Vulkan (criterion 2), and nothing under MoltenVK or KosmicKrisp (milestone 3 plan, section 4 and decisions 5.2 to 5.4 and 5.17).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 2 |
| Commit | `40a579d76f66` |
| Profile | release |
| Command | `cargo xtask measure scene-500k --driver kosmickrisp --out .../files`, which ran `LACTOSE_GPU_SHADERS=.../target/measure/shaders/shaders LACTOSE_MEASURE_LAYOUT=bracket cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=gpu::scene::the_fields_frame_at_each_station)'` |
| Load average | 2.04 1.83 1.74 before, 1.94 1.91 1.79 after |
| Device | Apple M1, vendor 0x106b, device 0x0064 |
| Driver | KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89), driver version 26.2.99, `--driver kosmickrisp` |
| Vulkan | the device's API 1.4.363, the instance's 1.4.363 |
| Loader | the Vulkan SDK 1.4.363.1's |
| Validation | off: no layer loaded, as `vulkaninfo` under the same environment lists none; the loader's implicit and explicit layer paths an empty directory (`VK_IMPLICIT_LAYER_PATH`, `VK_LAYER_PATH`) and no loader settings file in reach; no Metal API or shader validation |
| Presentation | none: the run makes no surface and presents nothing, so it has no present mode and reads no display's refresh rate |
| Ring memory | type 0 of 1, DEVICE_LOCAL + HOST_VISIBLE + HOST_COHERENT + HOST_CACHED (0x000f): the first `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the buffer's own memory-type bits unreported |
| Environment | `DYLD_FALLBACK_LIBRARY_PATH=<sdk>/lib`, `VK_DRIVER_FILES=<sdk>/share/vulkan/icd.d/libkosmickrisp_icd.json`, `VK_IMPLICIT_LAYER_PATH=.../target/measure/no-layers`, `VK_LAYER_PATH=.../target/measure/no-layers`, `XDG_CONFIG_HOME=.../target/measure/no-layers`, `XDG_DATA_HOME=.../target/measure/no-layers`, `XDG_CONFIG_DIRS=.../target/measure/no-layers`, `XDG_DATA_DIRS=.../target/measure/no-layers`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1` |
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
| `device.driver` | KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89) |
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
| `near.unlit.warmed` | 1822 |
| `near.unlit.frames_timed` | 60 |
| `near.unlit.frames_untimed` | 0 |
| `near.unlit.gpu_ms` | [6.124, 6.527, 4.951, 3.918, 4.099, 4.157, 4.207, 4.126, 4.093, 4.432, 4.322, 4.116, 4.383, 4.501, 4.101, 4.224, 4.574, 4.130, 4.123, 4.208, 4.491, 4.091, 4.243, 4.600, 4.131, 3.941, 4.143, 4.056, 4.111, 4.126, 4.217, 4.284, 4.124, 4.316, 4.181, 4.081, 4.131, 4.276, 4.254, 4.136, 4.353, 5.108, 4.613, 3.974, 4.128, 4.024, 4.114, 4.140, 4.326, 4.207, 4.111, 4.393, 4.521, 4.086, 4.225, 4.641, 4.400, 4.122, 4.359, 4.518] |
| `near.unlit.gpu_median_ms` | 4.207 |
| `near.unlit.gpu_least_ms` | 3.918 |
| `near.unlit.gpu_p90_ms` | 4.600 |
| `near.unlit.gpu_greatest_ms` | 6.527 |
| `near.unlit.idle_median_ms` | 1.509 |
| `near.unlit.idle_greatest_ms` | 2.077 |
| `near.unlit.preparation_median_ms` | 5.464 |
| `near.unlit.preparation_greatest_ms` | 6.224 |
| `far.unlit.warmed` | 1820 |
| `far.unlit.frames_timed` | 60 |
| `far.unlit.frames_untimed` | 0 |
| `far.unlit.gpu_ms` | [4.764, 4.328, 4.175, 4.202, 4.270, 4.260, 4.332, 4.297, 4.267, 4.218, 4.164, 4.404, 4.251, 4.256, 4.546, 4.347, 4.272, 4.557, 4.536, 4.301, 4.405, 4.497, 4.515, 4.426, 4.385, 4.423, 4.881, 4.589, 4.842, 4.882, 4.679, 4.540, 4.674, 4.531, 4.242, 4.514, 4.480, 4.333, 4.214, 4.475, 4.239, 4.237, 4.208, 4.257, 4.287, 4.223, 4.305, 4.427, 4.230, 4.297, 4.548, 4.290, 4.256, 4.398, 4.466, 4.186, 4.356, 4.444, 4.312, 4.257] |
| `far.unlit.gpu_median_ms` | 4.333 |
| `far.unlit.gpu_least_ms` | 4.164 |
| `far.unlit.gpu_p90_ms` | 4.589 |
| `far.unlit.gpu_greatest_ms` | 4.882 |
| `far.unlit.idle_median_ms` | 1.356 |
| `far.unlit.idle_greatest_ms` | 1.907 |
| `far.unlit.preparation_median_ms` | 5.495 |
| `far.unlit.preparation_greatest_ms` | 5.853 |
| `away.unlit.warmed` | 1959 |
| `away.unlit.frames_timed` | 60 |
| `away.unlit.frames_untimed` | 0 |
| `away.unlit.gpu_ms` | [4.028, 3.324, 3.301, 3.279, 3.287, 3.285, 3.219, 3.319, 3.277, 3.186, 3.322, 3.282, 3.342, 3.199, 3.281, 3.314, 3.353, 3.291, 3.256, 3.307, 3.218, 3.346, 3.290, 3.338, 3.265, 3.215, 3.310, 3.313, 3.324, 3.219, 3.300, 3.313, 3.298, 3.276, 3.306, 3.306, 3.322, 3.346, 3.256, 3.323, 3.216, 3.293, 3.316, 3.268, 3.318, 3.280, 3.288, 3.312, 3.259, 3.302, 3.285, 3.286, 3.302, 3.198, 3.311, 3.308, 3.305, 3.210, 3.351, 3.296] |
| `away.unlit.gpu_median_ms` | 3.300 |
| `away.unlit.gpu_least_ms` | 3.186 |
| `away.unlit.gpu_p90_ms` | 3.338 |
| `away.unlit.gpu_greatest_ms` | 4.028 |
| `away.unlit.idle_median_ms` | 2.191 |
| `away.unlit.idle_greatest_ms` | 2.567 |
| `away.unlit.preparation_median_ms` | 5.187 |
| `away.unlit.preparation_greatest_ms` | 5.596 |
| `near.lit.warmed` | 1136 |
| `near.lit.frames_timed` | 60 |
| `near.lit.frames_untimed` | 0 |
| `near.lit.gpu_ms` | [9.506, 9.021, 8.957, 8.953, 8.990, 8.928, 8.960, 8.921, 8.946, 8.904, 8.977, 8.941, 8.912, 8.926, 8.940, 8.928, 8.905, 8.916, 8.920, 9.031, 8.908, 8.960, 8.936, 8.946, 8.947, 8.903, 8.923, 8.963, 8.907, 8.937, 8.889, 8.965, 8.943, 8.983, 8.950, 8.930, 8.938, 8.953, 8.964, 8.936, 8.946, 8.978, 8.973, 8.928, 8.968, 8.937, 8.949, 8.952, 8.908, 8.952, 8.914, 8.940, 9.008, 8.995, 8.945, 9.042, 8.944, 8.958, 8.957, 8.924] |
| `near.lit.gpu_median_ms` | 8.946 |
| `near.lit.gpu_least_ms` | 8.889 |
| `near.lit.gpu_p90_ms` | 8.990 |
| `near.lit.gpu_greatest_ms` | 9.506 |
| `near.lit.idle_median_ms` | 0.400 |
| `near.lit.idle_greatest_ms` | 0.491 |
| `near.lit.preparation_median_ms` | 6.200 |
| `near.lit.preparation_greatest_ms` | 6.635 |
| `far.lit.warmed` | 1826 |
| `far.lit.frames_timed` | 60 |
| `far.lit.frames_untimed` | 0 |
| `far.lit.gpu_ms` | [5.344, 4.907, 4.804, 4.878, 4.842, 4.811, 4.789, 4.857, 4.817, 4.870, 4.802, 4.812, 4.820, 4.752, 4.893, 4.810, 4.784, 4.838, 4.790, 4.784, 4.795, 4.828, 4.808, 4.781, 4.819, 4.833, 4.822, 4.809, 4.811, 4.851, 4.857, 4.795, 4.850, 4.799, 4.847, 4.830, 4.861, 4.886, 4.795, 4.825, 4.869, 4.816, 4.779, 4.838, 4.862, 4.829, 4.790, 4.762, 4.813, 4.803, 4.830, 4.839, 4.843, 4.871, 4.858, 4.870, 4.794, 4.774, 4.791, 4.819] |
| `far.lit.gpu_median_ms` | 4.820 |
| `far.lit.gpu_least_ms` | 4.752 |
| `far.lit.gpu_p90_ms` | 4.870 |
| `far.lit.gpu_greatest_ms` | 5.344 |
| `far.lit.idle_median_ms` | 1.003 |
| `far.lit.idle_greatest_ms` | 1.512 |
| `far.lit.preparation_median_ms` | 5.536 |
| `far.lit.preparation_greatest_ms` | 6.130 |
| `away.lit.warmed` | 1940 |
| `away.lit.frames_timed` | 60 |
| `away.lit.frames_untimed` | 0 |
| `away.lit.gpu_ms` | [3.715, 3.845, 3.592, 3.833, 3.804, 4.154, 4.087, 3.807, 4.471, 3.849, 3.442, 3.761, 3.497, 3.818, 3.789, 4.332, 3.804, 3.816, 3.584, 3.508, 3.784, 4.018, 3.898, 3.760, 4.405, 4.230, 4.718, 4.759, 4.737, 3.887, 4.764, 3.549, 3.112, 3.721, 3.448, 3.652, 3.765, 3.976, 3.826, 3.776, 4.319, 3.761, 3.918, 4.650, 3.782, 3.068, 3.444, 3.123, 3.727, 3.593, 3.416, 3.827, 3.630, 3.990, 3.785, 4.274, 4.063, 4.495, 4.556, 4.102] |
| `away.lit.gpu_median_ms` | 3.816 |
| `away.lit.gpu_least_ms` | 3.068 |
| `away.lit.gpu_p90_ms` | 4.495 |
| `away.lit.gpu_greatest_ms` | 4.764 |
| `away.lit.idle_median_ms` | 1.612 |
| `away.lit.idle_greatest_ms` | 2.693 |
| `away.lit.preparation_median_ms` | 5.137 |
| `away.lit.preparation_greatest_ms` | 5.568 |
| `load.seconds` | 62.5 |
| `floor.warmed` | 0 |
| `floor.frames_timed` | 60 |
| `floor.frames_untimed` | 0 |
| `floor.gpu_ms` | [0.298, 0.291, 0.285, 0.281, 0.362, 0.291, 0.296, 0.373, 0.290, 0.490, 0.380, 0.365, 0.376, 0.406, 0.344, 0.426, 0.422, 0.400, 0.410, 0.416, 0.533, 0.374, 0.356, 0.387, 0.381, 0.427, 0.393, 0.368, 0.363, 0.403, 0.380, 0.374, 0.413, 0.363, 0.364, 0.409, 0.409, 0.358, 0.367, 0.418, 0.396, 0.488, 0.391, 0.355, 0.427, 0.426, 0.401, 0.392, 0.402, 0.332, 0.390, 0.378, 0.415, 0.410, 0.383, 0.433, 0.422, 0.391, 0.387, 0.378] |
| `floor.gpu_median_ms` | 0.387 |
| `floor.gpu_least_ms` | 0.281 |
| `floor.gpu_p90_ms` | 0.426 |
| `floor.gpu_greatest_ms` | 0.533 |
| `floor.idle_median_ms` | 0.349 |
| `floor.idle_greatest_ms` | 0.658 |
| `floor.preparation_median_ms` | 0.051 |
| `floor.preparation_greatest_ms` | 0.070 |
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
| `layout.in_submit.dispatch` | failed, 64 of 64 rounds outside the band, at most 101.054125ms short |
| `layout.in_submit.render_pass` | held, 0 of 64 rounds outside the band, at most 1.127371ms short |
| `layout.bracket.timestamps_around_a_lagging_dispatch_read_its_lag` | held |
| `layout.bracket.timestamps_in_submits_around_a_lagging_render_pass_read_its_lag` | held |
| `pipelines.cold.count` | 58 |
| `pipelines.cold.creation_ms` | 269.605 |
| `pipelines.cold.stage_hits` | 0 |
| `pipelines.cold.stage_misses` | 100 |
| `pipelines.cold.feedback_vertex_ms` | 234.760 |
| `pipelines.cold.feedback_fragment_ms` | 228.769 |
| `pipelines.cold.feedback_compute_ms` | 10.440 |
| `pipelines.cache_bytes` | 5032598 |
| `pipelines.warm.count` | 58 |
| `pipelines.warm.creation_ms` | 23.106 |
| `pipelines.warm.stage_hits` | 100 |
| `pipelines.warm.stage_misses` | 0 |
| `pipelines.warm.feedback_vertex_ms` | 18.977 |
| `pipelines.warm.feedback_fragment_ms` | 16.819 |
| `pipelines.warm.feedback_compute_ms` | 2.277 |

## Output

```text

running 1 test
measure: device.backend vulkan
measure: device.adapter Apple M1
measure: device.driver KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89)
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
measure: near.unlit.warmed 1822
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [6.124, 6.527, 4.951, 3.918, 4.099, 4.157, 4.207, 4.126, 4.093, 4.432, 4.322, 4.116, 4.383, 4.501, 4.101, 4.224, 4.574, 4.130, 4.123, 4.208, 4.491, 4.091, 4.243, 4.600, 4.131, 3.941, 4.143, 4.056, 4.111, 4.126, 4.217, 4.284, 4.124, 4.316, 4.181, 4.081, 4.131, 4.276, 4.254, 4.136, 4.353, 5.108, 4.613, 3.974, 4.128, 4.024, 4.114, 4.140, 4.326, 4.207, 4.111, 4.393, 4.521, 4.086, 4.225, 4.641, 4.400, 4.122, 4.359, 4.518]
measure: near.unlit.gpu_median_ms 4.207
measure: near.unlit.gpu_least_ms 3.918
measure: near.unlit.gpu_p90_ms 4.600
measure: near.unlit.gpu_greatest_ms 6.527
measure: near.unlit.idle_median_ms 1.509
measure: near.unlit.idle_greatest_ms 2.077
measure: near.unlit.preparation_median_ms 5.464
measure: near.unlit.preparation_greatest_ms 6.224
measure: far.unlit.warmed 1820
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [4.764, 4.328, 4.175, 4.202, 4.270, 4.260, 4.332, 4.297, 4.267, 4.218, 4.164, 4.404, 4.251, 4.256, 4.546, 4.347, 4.272, 4.557, 4.536, 4.301, 4.405, 4.497, 4.515, 4.426, 4.385, 4.423, 4.881, 4.589, 4.842, 4.882, 4.679, 4.540, 4.674, 4.531, 4.242, 4.514, 4.480, 4.333, 4.214, 4.475, 4.239, 4.237, 4.208, 4.257, 4.287, 4.223, 4.305, 4.427, 4.230, 4.297, 4.548, 4.290, 4.256, 4.398, 4.466, 4.186, 4.356, 4.444, 4.312, 4.257]
measure: far.unlit.gpu_median_ms 4.333
measure: far.unlit.gpu_least_ms 4.164
measure: far.unlit.gpu_p90_ms 4.589
measure: far.unlit.gpu_greatest_ms 4.882
measure: far.unlit.idle_median_ms 1.356
measure: far.unlit.idle_greatest_ms 1.907
measure: far.unlit.preparation_median_ms 5.495
measure: far.unlit.preparation_greatest_ms 5.853
measure: away.unlit.warmed 1959
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [4.028, 3.324, 3.301, 3.279, 3.287, 3.285, 3.219, 3.319, 3.277, 3.186, 3.322, 3.282, 3.342, 3.199, 3.281, 3.314, 3.353, 3.291, 3.256, 3.307, 3.218, 3.346, 3.290, 3.338, 3.265, 3.215, 3.310, 3.313, 3.324, 3.219, 3.300, 3.313, 3.298, 3.276, 3.306, 3.306, 3.322, 3.346, 3.256, 3.323, 3.216, 3.293, 3.316, 3.268, 3.318, 3.280, 3.288, 3.312, 3.259, 3.302, 3.285, 3.286, 3.302, 3.198, 3.311, 3.308, 3.305, 3.210, 3.351, 3.296]
measure: away.unlit.gpu_median_ms 3.300
measure: away.unlit.gpu_least_ms 3.186
measure: away.unlit.gpu_p90_ms 3.338
measure: away.unlit.gpu_greatest_ms 4.028
measure: away.unlit.idle_median_ms 2.191
measure: away.unlit.idle_greatest_ms 2.567
measure: away.unlit.preparation_median_ms 5.187
measure: away.unlit.preparation_greatest_ms 5.596
measure: near.lit.warmed 1136
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [9.506, 9.021, 8.957, 8.953, 8.990, 8.928, 8.960, 8.921, 8.946, 8.904, 8.977, 8.941, 8.912, 8.926, 8.940, 8.928, 8.905, 8.916, 8.920, 9.031, 8.908, 8.960, 8.936, 8.946, 8.947, 8.903, 8.923, 8.963, 8.907, 8.937, 8.889, 8.965, 8.943, 8.983, 8.950, 8.930, 8.938, 8.953, 8.964, 8.936, 8.946, 8.978, 8.973, 8.928, 8.968, 8.937, 8.949, 8.952, 8.908, 8.952, 8.914, 8.940, 9.008, 8.995, 8.945, 9.042, 8.944, 8.958, 8.957, 8.924]
measure: near.lit.gpu_median_ms 8.946
measure: near.lit.gpu_least_ms 8.889
measure: near.lit.gpu_p90_ms 8.990
measure: near.lit.gpu_greatest_ms 9.506
measure: near.lit.idle_median_ms 0.400
measure: near.lit.idle_greatest_ms 0.491
measure: near.lit.preparation_median_ms 6.200
measure: near.lit.preparation_greatest_ms 6.635
measure: far.lit.warmed 1826
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [5.344, 4.907, 4.804, 4.878, 4.842, 4.811, 4.789, 4.857, 4.817, 4.870, 4.802, 4.812, 4.820, 4.752, 4.893, 4.810, 4.784, 4.838, 4.790, 4.784, 4.795, 4.828, 4.808, 4.781, 4.819, 4.833, 4.822, 4.809, 4.811, 4.851, 4.857, 4.795, 4.850, 4.799, 4.847, 4.830, 4.861, 4.886, 4.795, 4.825, 4.869, 4.816, 4.779, 4.838, 4.862, 4.829, 4.790, 4.762, 4.813, 4.803, 4.830, 4.839, 4.843, 4.871, 4.858, 4.870, 4.794, 4.774, 4.791, 4.819]
measure: far.lit.gpu_median_ms 4.820
measure: far.lit.gpu_least_ms 4.752
measure: far.lit.gpu_p90_ms 4.870
measure: far.lit.gpu_greatest_ms 5.344
measure: far.lit.idle_median_ms 1.003
measure: far.lit.idle_greatest_ms 1.512
measure: far.lit.preparation_median_ms 5.536
measure: far.lit.preparation_greatest_ms 6.130
measure: away.lit.warmed 1940
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [3.715, 3.845, 3.592, 3.833, 3.804, 4.154, 4.087, 3.807, 4.471, 3.849, 3.442, 3.761, 3.497, 3.818, 3.789, 4.332, 3.804, 3.816, 3.584, 3.508, 3.784, 4.018, 3.898, 3.760, 4.405, 4.230, 4.718, 4.759, 4.737, 3.887, 4.764, 3.549, 3.112, 3.721, 3.448, 3.652, 3.765, 3.976, 3.826, 3.776, 4.319, 3.761, 3.918, 4.650, 3.782, 3.068, 3.444, 3.123, 3.727, 3.593, 3.416, 3.827, 3.630, 3.990, 3.785, 4.274, 4.063, 4.495, 4.556, 4.102]
measure: away.lit.gpu_median_ms 3.816
measure: away.lit.gpu_least_ms 3.068
measure: away.lit.gpu_p90_ms 4.495
measure: away.lit.gpu_greatest_ms 4.764
measure: away.lit.idle_median_ms 1.612
measure: away.lit.idle_greatest_ms 2.693
measure: away.lit.preparation_median_ms 5.137
measure: away.lit.preparation_greatest_ms 5.568
measure: load.seconds 62.5
measure: floor.warmed 0
measure: floor.frames_timed 60
measure: floor.frames_untimed 0
measure: floor.gpu_ms [0.298, 0.291, 0.285, 0.281, 0.362, 0.291, 0.296, 0.373, 0.290, 0.490, 0.380, 0.365, 0.376, 0.406, 0.344, 0.426, 0.422, 0.400, 0.410, 0.416, 0.533, 0.374, 0.356, 0.387, 0.381, 0.427, 0.393, 0.368, 0.363, 0.403, 0.380, 0.374, 0.413, 0.363, 0.364, 0.409, 0.409, 0.358, 0.367, 0.418, 0.396, 0.488, 0.391, 0.355, 0.427, 0.426, 0.401, 0.392, 0.402, 0.332, 0.390, 0.378, 0.415, 0.410, 0.383, 0.433, 0.422, 0.391, 0.387, 0.378]
measure: floor.gpu_median_ms 0.387
measure: floor.gpu_least_ms 0.281
measure: floor.gpu_p90_ms 0.426
measure: floor.gpu_greatest_ms 0.533
measure: floor.idle_median_ms 0.349
measure: floor.idle_greatest_ms 0.658
measure: floor.preparation_median_ms 0.051
measure: floor.preparation_greatest_ms 0.070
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 114 filtered out; finished in 184.45s
```
