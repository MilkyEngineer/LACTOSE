# scene-500k under metal, apple-m1, 2026-12-24 (a GPU of 8 cores and 16 GiB of memory)

Milestone 3's criteria 2 and 3: the GPU's time for the frame of `field-500k`, cooked, packed, streamed through the asset store and drawn at 2560 by 1440 with no validator, sixty frames after ten seconds of them at each of three stations with no light and lit by 256; the cull's verdict and the counts at each station, the pipelines made cold and warm, and the memory of the frame's transients. Threshold: the median of the sixty frames with no light at each station: 4 ms on the M1 on native Metal (criterion 3), 2 ms on an RTX 3060-class GPU on Vulkan (criterion 2), and nothing under MoltenVK or KosmicKrisp (milestone 3 plan, section 4 and decisions 5.2 to 5.4 and 5.17).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 2 |
| Commit | `40a579d76f66` |
| Profile | release |
| Command | `cargo xtask measure scene-500k --backend metal --out .../files`, which ran `LACTOSE_GPU_SHADERS=.../target/measure/shaders/shaders cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=gpu::scene::the_fields_frame_at_each_station)'` |
| Load average | 2.65 1.82 1.70 before, 2.29 1.85 1.72 after |
| Device | Apple M1 |
| Driver | Metal, macos 27.2.1's own, `--backend metal` |
| Validation | none: every variable that turns a validator of Metal's on is cleared |
| Timed in | Metal's interval: from the GPU's start on the frame's first command buffer to its end on the last. An `idle` interval is from a frame's submit to the next one's less that time, and is not idle: small dispatches keep the GPU at work in it, at most 128 an interval (`intervals_at_128_fillers` counts those that reached it) and none of them timed |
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
| `device.backend` | metal |
| `device.adapter` | Apple M1 |
| `device.driver` | Metal 3, Apple family 7 |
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
| `memory.base` | memoryless |
| `memory.normal` | memoryless |
| `memory.emissive` | memoryless |
| `memory.motion` | memoryless |
| `memory.distance` | memoryless |
| `memory.depth` | memoryless |
| `memory.block_bytes` | [] |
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
| `layout` | Metal's interval |
| `fillers.rounds` | 408 |
| `fillers.sized_ms` | 0.187 |
| `near.unlit.warmed` | 1622 |
| `near.unlit.frames_timed` | 60 |
| `near.unlit.frames_untimed` | 0 |
| `near.unlit.gpu_ms` | [3.241, 3.224, 3.246, 3.318, 3.245, 3.282, 3.245, 3.230, 3.227, 3.225, 3.256, 3.250, 3.245, 3.299, 3.308, 3.222, 3.277, 3.225, 3.244, 3.275, 3.223, 3.259, 3.334, 3.218, 3.257, 3.232, 3.228, 3.224, 3.220, 3.250, 3.362, 3.245, 3.307, 3.281, 3.293, 3.264, 3.304, 3.243, 3.232, 3.236, 3.262, 3.254, 3.249, 3.237, 3.243, 3.302, 3.242, 3.249, 3.295, 3.294, 3.251, 3.233, 3.221, 3.237, 3.285, 3.226, 3.239, 3.236, 3.246, 3.224] |
| `near.unlit.gpu_median_ms` | 3.245 |
| `near.unlit.gpu_least_ms` | 3.218 |
| `near.unlit.gpu_p90_ms` | 3.302 |
| `near.unlit.gpu_greatest_ms` | 3.362 |
| `near.unlit.idle_median_ms` | 2.759 |
| `near.unlit.idle_greatest_ms` | 3.564 |
| `near.unlit.preparation_median_ms` | 5.309 |
| `near.unlit.preparation_greatest_ms` | 6.066 |
| `near.unlit.fillers_median` | 13 |
| `near.unlit.fillers_least` | 11 |
| `near.unlit.intervals_at_128_fillers` | 0 |
| `far.unlit.warmed` | 1640 |
| `far.unlit.frames_timed` | 60 |
| `far.unlit.frames_untimed` | 0 |
| `far.unlit.gpu_ms` | [3.570, 3.555, 3.584, 3.592, 3.565, 3.636, 3.618, 3.593, 3.600, 3.611, 3.577, 3.604, 3.615, 3.615, 3.545, 3.604, 3.546, 3.568, 3.552, 3.588, 3.498, 3.657, 3.599, 3.581, 3.576, 3.621, 3.601, 3.562, 3.579, 3.626, 3.557, 3.589, 3.555, 3.557, 3.585, 3.614, 3.577, 3.603, 3.594, 3.539, 3.618, 3.623, 3.599, 3.619, 3.602, 3.563, 3.585, 3.563, 3.576, 3.623, 3.573, 3.625, 3.608, 3.528, 3.582, 3.590, 3.566, 3.591, 3.545, 3.575] |
| `far.unlit.gpu_median_ms` | 3.588 |
| `far.unlit.gpu_least_ms` | 3.498 |
| `far.unlit.gpu_p90_ms` | 3.621 |
| `far.unlit.gpu_greatest_ms` | 3.657 |
| `far.unlit.idle_median_ms` | 2.525 |
| `far.unlit.idle_greatest_ms` | 3.171 |
| `far.unlit.preparation_median_ms` | 5.303 |
| `far.unlit.preparation_greatest_ms` | 5.984 |
| `far.unlit.fillers_median` | 11 |
| `far.unlit.fillers_least` | 9 |
| `far.unlit.intervals_at_128_fillers` | 0 |
| `away.unlit.warmed` | 1635 |
| `away.unlit.frames_timed` | 60 |
| `away.unlit.frames_untimed` | 0 |
| `away.unlit.gpu_ms` | [1.597, 1.594, 1.546, 1.600, 1.553, 1.597, 1.546, 1.598, 1.564, 1.539, 1.567, 1.554, 1.583, 1.547, 1.567, 1.540, 1.597, 1.539, 1.605, 1.579, 1.605, 1.614, 1.518, 1.605, 1.554, 1.546, 1.551, 1.528, 1.555, 1.588, 1.548, 1.607, 1.562, 1.607, 1.587, 1.547, 1.544, 1.572, 1.544, 1.552, 1.567, 1.560, 1.584, 1.576, 1.555, 1.548, 1.618, 1.601, 1.586, 1.554, 1.609, 1.595, 1.558, 1.563, 1.592, 1.553, 1.601, 1.560, 1.552, 1.533] |
| `away.unlit.gpu_median_ms` | 1.564 |
| `away.unlit.gpu_least_ms` | 1.518 |
| `away.unlit.gpu_p90_ms` | 1.605 |
| `away.unlit.gpu_greatest_ms` | 1.618 |
| `away.unlit.idle_median_ms` | 4.500 |
| `away.unlit.idle_greatest_ms` | 5.476 |
| `away.unlit.preparation_median_ms` | 5.309 |
| `away.unlit.preparation_greatest_ms` | 6.215 |
| `away.unlit.fillers_median` | 23 |
| `away.unlit.fillers_least` | 20 |
| `away.unlit.intervals_at_128_fillers` | 0 |
| `near.lit.warmed` | 1377 |
| `near.lit.frames_timed` | 60 |
| `near.lit.frames_untimed` | 0 |
| `near.lit.gpu_ms` | [6.020, 5.998, 6.014, 6.028, 6.035, 6.045, 6.029, 6.008, 6.041, 6.028, 6.029, 6.034, 6.011, 6.010, 6.021, 5.991, 6.030, 6.026, 6.003, 5.992, 6.027, 6.018, 6.009, 6.069, 5.994, 6.003, 6.013, 6.042, 6.001, 6.052, 6.012, 6.011, 6.024, 6.032, 5.996, 6.054, 6.016, 6.021, 6.004, 6.012, 6.022, 6.011, 6.005, 6.050, 6.029, 6.027, 6.021, 6.027, 6.030, 6.016, 5.987, 6.010, 6.022, 6.005, 6.042, 6.022, 6.014, 6.026, 6.016, 6.038] |
| `near.lit.gpu_median_ms` | 6.021 |
| `near.lit.gpu_least_ms` | 5.987 |
| `near.lit.gpu_p90_ms` | 6.042 |
| `near.lit.gpu_greatest_ms` | 6.069 |
| `near.lit.idle_median_ms` | 1.243 |
| `near.lit.idle_greatest_ms` | 1.354 |
| `near.lit.preparation_median_ms` | 5.319 |
| `near.lit.preparation_greatest_ms` | 5.938 |
| `near.lit.fillers_median` | 4 |
| `near.lit.fillers_least` | 4 |
| `near.lit.intervals_at_128_fillers` | 0 |
| `far.lit.warmed` | 1647 |
| `far.lit.frames_timed` | 60 |
| `far.lit.frames_untimed` | 0 |
| `far.lit.gpu_ms` | [3.692, 3.684, 3.700, 3.720, 3.704, 3.689, 3.681, 3.676, 3.598, 3.730, 3.701, 3.664, 3.719, 3.681, 3.730, 3.660, 3.683, 3.697, 3.681, 3.685, 3.650, 3.662, 3.663, 3.716, 3.655, 3.699, 3.659, 3.650, 3.654, 3.681, 3.676, 3.701, 3.722, 3.693, 3.664, 3.662, 3.711, 3.709, 3.687, 3.714, 3.683, 3.710, 3.707, 3.692, 3.646, 3.693, 3.689, 3.645, 3.680, 3.694, 3.704, 3.711, 3.672, 3.692, 3.652, 3.694, 3.692, 3.708, 3.679, 3.681] |
| `far.lit.gpu_median_ms` | 3.689 |
| `far.lit.gpu_least_ms` | 3.598 |
| `far.lit.gpu_p90_ms` | 3.714 |
| `far.lit.gpu_greatest_ms` | 3.730 |
| `far.lit.idle_median_ms` | 2.584 |
| `far.lit.idle_greatest_ms` | 3.034 |
| `far.lit.preparation_median_ms` | 5.554 |
| `far.lit.preparation_greatest_ms` | 5.972 |
| `far.lit.fillers_median` | 12 |
| `far.lit.fillers_least` | 9 |
| `far.lit.intervals_at_128_fillers` | 0 |
| `away.lit.warmed` | 1622 |
| `away.lit.frames_timed` | 60 |
| `away.lit.frames_untimed` | 0 |
| `away.lit.gpu_ms` | [1.667, 1.679, 1.694, 1.694, 1.672, 1.669, 1.664, 1.639, 1.668, 1.669, 1.648, 1.665, 1.659, 1.673, 1.662, 1.664, 1.647, 1.703, 1.633, 1.665, 1.695, 1.641, 1.697, 1.656, 1.678, 1.669, 1.679, 1.663, 1.686, 1.681, 1.686, 1.641, 1.686, 1.685, 1.653, 1.658, 1.685, 1.680, 1.660, 1.676, 1.630, 1.662, 1.668, 1.675, 1.660, 1.692, 1.641, 1.603, 1.658, 1.673, 1.649, 1.710, 1.687, 1.652, 1.664, 1.677, 1.667, 1.675, 1.673, 1.656] |
| `away.lit.gpu_median_ms` | 1.668 |
| `away.lit.gpu_least_ms` | 1.603 |
| `away.lit.gpu_p90_ms` | 1.692 |
| `away.lit.gpu_greatest_ms` | 1.710 |
| `away.lit.idle_median_ms` | 4.338 |
| `away.lit.idle_greatest_ms` | 5.238 |
| `away.lit.preparation_median_ms` | 5.243 |
| `away.lit.preparation_greatest_ms` | 6.147 |
| `away.lit.fillers_median` | 22 |
| `away.lit.fillers_least` | 20 |
| `away.lit.intervals_at_128_fillers` | 0 |
| `load.seconds` | 62.4 |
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
| `pipelines.cold.count` | 58 |
| `pipelines.cold.creation_ms` | 61.127 |
| `pipelines.cold.stage_hits` | 0 |
| `pipelines.cold.stage_misses` | 0 |
| `pipelines.cache_bytes` | 3815748 |
| `pipelines.warm.count` | 58 |
| `pipelines.warm.creation_ms` | 24.746 |
| `pipelines.warm.stage_hits` | 100 |
| `pipelines.warm.stage_misses` | 0 |

## Output

```text

running 1 test
measure: device.backend metal
measure: device.adapter Apple M1
measure: device.driver Metal 3, Apple family 7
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
measure: memory.base memoryless
measure: memory.normal memoryless
measure: memory.emissive memoryless
measure: memory.motion memoryless
measure: memory.distance memoryless
measure: memory.depth memoryless
measure: memory.block_bytes []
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
measure: layout Metal's interval
measure: fillers.rounds 408
measure: fillers.sized_ms 0.187
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1622
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [3.241, 3.224, 3.246, 3.318, 3.245, 3.282, 3.245, 3.230, 3.227, 3.225, 3.256, 3.250, 3.245, 3.299, 3.308, 3.222, 3.277, 3.225, 3.244, 3.275, 3.223, 3.259, 3.334, 3.218, 3.257, 3.232, 3.228, 3.224, 3.220, 3.250, 3.362, 3.245, 3.307, 3.281, 3.293, 3.264, 3.304, 3.243, 3.232, 3.236, 3.262, 3.254, 3.249, 3.237, 3.243, 3.302, 3.242, 3.249, 3.295, 3.294, 3.251, 3.233, 3.221, 3.237, 3.285, 3.226, 3.239, 3.236, 3.246, 3.224]
measure: near.unlit.gpu_median_ms 3.245
measure: near.unlit.gpu_least_ms 3.218
measure: near.unlit.gpu_p90_ms 3.302
measure: near.unlit.gpu_greatest_ms 3.362
measure: near.unlit.idle_median_ms 2.759
measure: near.unlit.idle_greatest_ms 3.564
measure: near.unlit.preparation_median_ms 5.309
measure: near.unlit.preparation_greatest_ms 6.066
measure: near.unlit.fillers_median 13
measure: near.unlit.fillers_least 11
measure: near.unlit.intervals_at_128_fillers 0
measure: far.unlit.warmed 1640
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [3.570, 3.555, 3.584, 3.592, 3.565, 3.636, 3.618, 3.593, 3.600, 3.611, 3.577, 3.604, 3.615, 3.615, 3.545, 3.604, 3.546, 3.568, 3.552, 3.588, 3.498, 3.657, 3.599, 3.581, 3.576, 3.621, 3.601, 3.562, 3.579, 3.626, 3.557, 3.589, 3.555, 3.557, 3.585, 3.614, 3.577, 3.603, 3.594, 3.539, 3.618, 3.623, 3.599, 3.619, 3.602, 3.563, 3.585, 3.563, 3.576, 3.623, 3.573, 3.625, 3.608, 3.528, 3.582, 3.590, 3.566, 3.591, 3.545, 3.575]
measure: far.unlit.gpu_median_ms 3.588
measure: far.unlit.gpu_least_ms 3.498
measure: far.unlit.gpu_p90_ms 3.621
measure: far.unlit.gpu_greatest_ms 3.657
measure: far.unlit.idle_median_ms 2.525
measure: far.unlit.idle_greatest_ms 3.171
measure: far.unlit.preparation_median_ms 5.303
measure: far.unlit.preparation_greatest_ms 5.984
measure: far.unlit.fillers_median 11
measure: far.unlit.fillers_least 9
measure: far.unlit.intervals_at_128_fillers 0
measure: away.unlit.warmed 1635
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [1.597, 1.594, 1.546, 1.600, 1.553, 1.597, 1.546, 1.598, 1.564, 1.539, 1.567, 1.554, 1.583, 1.547, 1.567, 1.540, 1.597, 1.539, 1.605, 1.579, 1.605, 1.614, 1.518, 1.605, 1.554, 1.546, 1.551, 1.528, 1.555, 1.588, 1.548, 1.607, 1.562, 1.607, 1.587, 1.547, 1.544, 1.572, 1.544, 1.552, 1.567, 1.560, 1.584, 1.576, 1.555, 1.548, 1.618, 1.601, 1.586, 1.554, 1.609, 1.595, 1.558, 1.563, 1.592, 1.553, 1.601, 1.560, 1.552, 1.533]
measure: away.unlit.gpu_median_ms 1.564
measure: away.unlit.gpu_least_ms 1.518
measure: away.unlit.gpu_p90_ms 1.605
measure: away.unlit.gpu_greatest_ms 1.618
measure: away.unlit.idle_median_ms 4.500
measure: away.unlit.idle_greatest_ms 5.476
measure: away.unlit.preparation_median_ms 5.309
measure: away.unlit.preparation_greatest_ms 6.215
measure: away.unlit.fillers_median 23
measure: away.unlit.fillers_least 20
measure: away.unlit.intervals_at_128_fillers 0
measure: near.lit.warmed 1377
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [6.020, 5.998, 6.014, 6.028, 6.035, 6.045, 6.029, 6.008, 6.041, 6.028, 6.029, 6.034, 6.011, 6.010, 6.021, 5.991, 6.030, 6.026, 6.003, 5.992, 6.027, 6.018, 6.009, 6.069, 5.994, 6.003, 6.013, 6.042, 6.001, 6.052, 6.012, 6.011, 6.024, 6.032, 5.996, 6.054, 6.016, 6.021, 6.004, 6.012, 6.022, 6.011, 6.005, 6.050, 6.029, 6.027, 6.021, 6.027, 6.030, 6.016, 5.987, 6.010, 6.022, 6.005, 6.042, 6.022, 6.014, 6.026, 6.016, 6.038]
measure: near.lit.gpu_median_ms 6.021
measure: near.lit.gpu_least_ms 5.987
measure: near.lit.gpu_p90_ms 6.042
measure: near.lit.gpu_greatest_ms 6.069
measure: near.lit.idle_median_ms 1.243
measure: near.lit.idle_greatest_ms 1.354
measure: near.lit.preparation_median_ms 5.319
measure: near.lit.preparation_greatest_ms 5.938
measure: near.lit.fillers_median 4
measure: near.lit.fillers_least 4
measure: near.lit.intervals_at_128_fillers 0
measure: far.lit.warmed 1647
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [3.692, 3.684, 3.700, 3.720, 3.704, 3.689, 3.681, 3.676, 3.598, 3.730, 3.701, 3.664, 3.719, 3.681, 3.730, 3.660, 3.683, 3.697, 3.681, 3.685, 3.650, 3.662, 3.663, 3.716, 3.655, 3.699, 3.659, 3.650, 3.654, 3.681, 3.676, 3.701, 3.722, 3.693, 3.664, 3.662, 3.711, 3.709, 3.687, 3.714, 3.683, 3.710, 3.707, 3.692, 3.646, 3.693, 3.689, 3.645, 3.680, 3.694, 3.704, 3.711, 3.672, 3.692, 3.652, 3.694, 3.692, 3.708, 3.679, 3.681]
measure: far.lit.gpu_median_ms 3.689
measure: far.lit.gpu_least_ms 3.598
measure: far.lit.gpu_p90_ms 3.714
measure: far.lit.gpu_greatest_ms 3.730
measure: far.lit.idle_median_ms 2.584
measure: far.lit.idle_greatest_ms 3.034
measure: far.lit.preparation_median_ms 5.554
measure: far.lit.preparation_greatest_ms 5.972
measure: far.lit.fillers_median 12
measure: far.lit.fillers_least 9
measure: far.lit.intervals_at_128_fillers 0
measure: away.lit.warmed 1622
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [1.667, 1.679, 1.694, 1.694, 1.672, 1.669, 1.664, 1.639, 1.668, 1.669, 1.648, 1.665, 1.659, 1.673, 1.662, 1.664, 1.647, 1.703, 1.633, 1.665, 1.695, 1.641, 1.697, 1.656, 1.678, 1.669, 1.679, 1.663, 1.686, 1.681, 1.686, 1.641, 1.686, 1.685, 1.653, 1.658, 1.685, 1.680, 1.660, 1.676, 1.630, 1.662, 1.668, 1.675, 1.660, 1.692, 1.641, 1.603, 1.658, 1.673, 1.649, 1.710, 1.687, 1.652, 1.664, 1.677, 1.667, 1.675, 1.673, 1.656]
measure: away.lit.gpu_median_ms 1.668
measure: away.lit.gpu_least_ms 1.603
measure: away.lit.gpu_p90_ms 1.692
measure: away.lit.gpu_greatest_ms 1.710
measure: away.lit.idle_median_ms 4.338
measure: away.lit.idle_greatest_ms 5.238
measure: away.lit.preparation_median_ms 5.243
measure: away.lit.preparation_greatest_ms 6.147
measure: away.lit.fillers_median 22
measure: away.lit.fillers_least 20
measure: away.lit.intervals_at_128_fillers 0
measure: load.seconds 62.4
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 114 filtered out; finished in 183.84s
```
