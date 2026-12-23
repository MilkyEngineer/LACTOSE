# surface-dispatch, frames under metal, apple-m1, 2026-12-23 (a GPU of 8 cores and 16 GiB of memory; read against no criterion)

What a cooked `switch` of 16 and of 128 surfaces costs the frame of `field-500k`, which draws the standard surface alone, and what 1, 16, 64 and 128 surfaces add to the creation of its 58 pipelines, cold and warm, on native Metal and under MoltenVK, over generated surfaces cooked into the engine's shaders with the pinned Slang; and each cook's time and bytes. Threshold: none: the frame is set beside the bound of 0.10 ms by rules fixed before it was read (`tools/xtask/src/measure/dispatch.rs`), and a planner's decision follows the file (milestone 3 plan, section 3; `docs/proposals/artist-surfaces.md`).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 2 |
| Commit | `9b33b8af6dd5` |
| Profile | release |
| Command | `cargo xtask measure surface-dispatch --part frames --backend metal --out docs/results/run2`, which ran `LACTOSE_GPU_SHADERS=target/measure/surface-dispatch/<surfaces>/shaders cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=gpu::scene::the_fields_frame_at_each_station)'` |
| Load average | 2.92 5.97 7.34 before, 2.98 2.59 3.77 after |
| Device | Apple M1 |
| Driver | Metal, macos 27.2.1's own, `--backend metal` |
| Validation | none: every variable that turns a validator of Metal's on is cleared |
| Machine's memory | 16 GiB |
| GPU's dedicated memory | none, unified |
| GPU's cores | 8 |
| Power source | mains, at each of 12 samples |
| Power and thermal caps | none, at each of 12 samples |
| Power and thermal state | low-power mode off, at each of 12 samples |
| Timed in | Metal's interval: from the GPU's start on the frame's first command buffer to its end on the last. An `idle` interval is from a frame's submit to the next one's less that time, and is not idle: small dispatches keep the GPU at work in it, at most 128 an interval (`intervals_at_128_fillers` counts those that reached it) and none of them timed |
| Read | the unlit medians. `t<T>.<station>.cost_ms` is the mean of T's two medians less the mean of 1's two, and `noise_ms` the largest of the differences between one build's two processes at one station and between two builds' means at `away`. A cost is real past 0.05 ms and three times the noise, of one sign in both halves of the set; under the bound of 0.10 ms where cost and noise together are below it, over it where the cost less the noise is above, and otherwise within n of it. A noise above 0.03 ms has the set run once more. The lit medians are held to nothing |
| Said of the figure | No generated surface is drawn: `Renderer::admit` refuses every surface but zero, and this lane leaves that. The figure is for arithmetic cases, `SurfaceInput` as it is, and the drawn surface at case 0. Cases that sample, a wider `SurfaceInput`, or a later case may cost more; none is read. What a drawn surface costs is its own code's and is not read either. The figure can refuse a count. It cannot show that a game's own set fits a frame |
| Carried | to milestone 5: what surfaces that differ between neighbouring pixels cost, whether a sort by surface repays itself (on an RTX 3060-class GPU and on the M1), and this measurement on a discrete GPU under Vulkan |

## Figures

| Figure | Value |
|---|---|
| `set.order` | 1, 16, 128, 128, 16, 1 |
| `set.ran` | 1, 16, 128, 128, 16, 1 |
| `set.outcome` | stands |
| `noise_ms` | 0.0480 |
| `noise` | above 0.03 ms: run the set once more |
| `t16.near.cost_ms` | 0.1790 |
| `t16.near.cost_is` | real |
| `t16.near.bound` | over 0.10 ms |
| `t16.far.cost_ms` | 0.3420 |
| `t16.far.cost_is` | real |
| `t16.far.bound` | over 0.10 ms |
| `t16.away.cost_ms` | -0.0095 |
| `t128.near.cost_ms` | 0.4575 |
| `t128.near.cost_is` | real |
| `t128.near.bound` | over 0.10 ms |
| `t128.far.cost_ms` | 0.7875 |
| `t128.far.cost_is` | real |
| `t128.far.bound` | over 0.10 ms |
| `t128.away.cost_ms` | -0.0050 |
| `p1.t1.seconds` | 184.4 |
| `p1.t1.load_before` | 2.93 5.92 7.31 |
| `p1.t1.load_after` | 2.79 4.30 6.35 |
| `p1.t1.near.unlit.gpu_median_ms` | 3.255 |
| `p1.t1.far.unlit.gpu_median_ms` | 3.599 |
| `p1.t1.away.unlit.gpu_median_ms` | 1.588 |
| `p1.t1.near.lit.gpu_median_ms` | 6.028 |
| `p1.t1.far.lit.gpu_median_ms` | 3.689 |
| `p1.t1.away.lit.gpu_median_ms` | 1.723 |
| `p2.t16.seconds` | 184.3 |
| `p2.t16.load_before` | 2.79 4.30 6.35 |
| `p2.t16.load_after` | 3.15 3.54 5.60 |
| `p2.t16.near.unlit.gpu_median_ms` | 3.463 |
| `p2.t16.far.unlit.gpu_median_ms` | 3.937 |
| `p2.t16.away.unlit.gpu_median_ms` | 1.571 |
| `p2.t16.near.lit.gpu_median_ms` | 6.198 |
| `p2.t16.far.lit.gpu_median_ms` | 4.025 |
| `p2.t16.away.lit.gpu_median_ms` | 1.671 |
| `p3.t128.seconds` | 184.4 |
| `p3.t128.load_before` | 3.15 3.54 5.60 |
| `p3.t128.load_after` | 2.69 3.11 5.02 |
| `p3.t128.near.unlit.gpu_median_ms` | 3.740 |
| `p3.t128.far.unlit.gpu_median_ms` | 4.391 |
| `p3.t128.away.unlit.gpu_median_ms` | 1.581 |
| `p3.t128.near.lit.gpu_median_ms` | 6.467 |
| `p3.t128.far.lit.gpu_median_ms` | 4.486 |
| `p3.t128.away.lit.gpu_median_ms` | 1.671 |
| `p4.t128.seconds` | 184.3 |
| `p4.t128.load_before` | 2.69 3.11 5.02 |
| `p4.t128.load_after` | 2.46 2.74 4.49 |
| `p4.t128.near.unlit.gpu_median_ms` | 3.733 |
| `p4.t128.far.unlit.gpu_median_ms` | 4.369 |
| `p4.t128.away.unlit.gpu_median_ms` | 1.582 |
| `p4.t128.near.lit.gpu_median_ms` | 6.459 |
| `p4.t128.far.lit.gpu_median_ms` | 4.480 |
| `p4.t128.away.lit.gpu_median_ms` | 1.671 |
| `p5.t16.seconds` | 184.3 |
| `p5.t16.load_before` | 2.46 2.74 4.49 |
| `p5.t16.load_after` | 2.09 2.43 4.02 |
| `p5.t16.near.unlit.gpu_median_ms` | 3.453 |
| `p5.t16.far.unlit.gpu_median_ms` | 3.932 |
| `p5.t16.away.unlit.gpu_median_ms` | 1.583 |
| `p5.t16.near.lit.gpu_median_ms` | 6.207 |
| `p5.t16.far.lit.gpu_median_ms` | 4.040 |
| `p5.t16.away.lit.gpu_median_ms` | 1.679 |
| `p6.t1.seconds` | 184.3 |
| `p6.t1.load_before` | 2.09 2.43 4.02 |
| `p6.t1.load_after` | 2.98 2.59 3.77 |
| `p6.t1.near.unlit.gpu_median_ms` | 3.303 |
| `p6.t1.far.unlit.gpu_median_ms` | 3.586 |
| `p6.t1.away.unlit.gpu_median_ms` | 1.585 |
| `p6.t1.near.lit.gpu_median_ms` | 6.024 |
| `p6.t1.far.lit.gpu_median_ms` | 3.680 |
| `p6.t1.away.lit.gpu_median_ms` | 1.668 |

## Output

```text
---- p1.t1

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
measure: fillers.rounds 557
measure: fillers.sized_ms 0.234
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1583
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [3.262, 3.255, 3.300, 3.322, 3.255, 3.247, 3.305, 3.388, 3.192, 3.263, 3.257, 3.272, 3.235, 3.299, 3.292, 3.259, 3.299, 3.230, 3.292, 3.300, 3.252, 3.293, 3.285, 3.255, 3.282, 3.250, 3.245, 3.248, 3.234, 3.249, 3.240, 3.246, 3.247, 3.246, 3.221, 3.266, 3.260, 3.261, 3.272, 3.231, 3.302, 3.244, 3.246, 3.309, 3.230, 3.225, 3.223, 3.241, 3.304, 3.284, 3.222, 3.257, 3.283, 3.245, 3.235, 3.226, 3.317, 3.232, 3.288, 3.254]
measure: near.unlit.gpu_median_ms 3.255
measure: near.unlit.gpu_least_ms 3.192
measure: near.unlit.gpu_p90_ms 3.302
measure: near.unlit.gpu_greatest_ms 3.388
measure: near.unlit.idle_median_ms 3.085
measure: near.unlit.idle_greatest_ms 3.678
measure: near.unlit.preparation_median_ms 5.450
measure: near.unlit.preparation_greatest_ms 6.098
measure: near.unlit.fillers_median 11
measure: near.unlit.fillers_least 9
measure: near.unlit.intervals_at_128_fillers 0
measure: far.unlit.warmed 1598
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [3.549, 3.540, 3.642, 3.592, 3.616, 3.634, 3.584, 3.651, 3.560, 3.572, 3.618, 3.600, 3.575, 3.544, 3.605, 3.568, 3.575, 3.587, 3.581, 3.505, 3.556, 3.558, 3.572, 3.636, 3.585, 3.627, 3.605, 3.631, 3.581, 3.611, 3.547, 3.583, 3.620, 3.624, 3.599, 3.587, 3.628, 3.607, 3.602, 3.550, 3.590, 3.571, 3.620, 3.625, 3.619, 3.603, 3.602, 3.617, 3.619, 3.563, 3.610, 3.615, 3.573, 3.552, 3.533, 3.537, 3.602, 3.619, 3.610, 3.597]
measure: far.unlit.gpu_median_ms 3.599
measure: far.unlit.gpu_least_ms 3.505
measure: far.unlit.gpu_p90_ms 3.627
measure: far.unlit.gpu_greatest_ms 3.651
measure: far.unlit.idle_median_ms 2.551
measure: far.unlit.idle_greatest_ms 3.235
measure: far.unlit.preparation_median_ms 5.287
measure: far.unlit.preparation_greatest_ms 5.913
measure: far.unlit.fillers_median 9
measure: far.unlit.fillers_least 8
measure: far.unlit.intervals_at_128_fillers 0
measure: away.unlit.warmed 1605
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [1.583, 1.525, 1.577, 1.602, 1.585, 1.560, 1.569, 1.598, 1.564, 1.570, 1.603, 1.602, 1.592, 1.554, 1.547, 1.547, 1.556, 1.608, 1.520, 1.598, 1.606, 1.536, 1.535, 1.609, 1.587, 1.537, 1.565, 1.593, 1.566, 1.543, 1.601, 1.569, 1.599, 1.544, 1.588, 1.609, 1.566, 1.589, 1.580, 1.609, 1.623, 1.603, 1.635, 1.597, 1.613, 1.556, 1.607, 1.558, 1.568, 1.599, 1.613, 1.555, 1.586, 1.624, 1.613, 1.599, 1.597, 1.601, 1.613, 1.530]
measure: away.unlit.gpu_median_ms 1.588
measure: away.unlit.gpu_least_ms 1.520
measure: away.unlit.gpu_p90_ms 1.613
measure: away.unlit.gpu_greatest_ms 1.635
measure: away.unlit.idle_median_ms 4.572
measure: away.unlit.idle_greatest_ms 5.283
measure: away.unlit.preparation_median_ms 5.267
measure: away.unlit.preparation_greatest_ms 5.944
measure: away.unlit.fillers_median 18
measure: away.unlit.fillers_least 17
measure: away.unlit.intervals_at_128_fillers 0
measure: near.lit.warmed 1335
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [6.041, 6.019, 6.007, 6.047, 5.981, 6.017, 6.022, 6.052, 6.035, 6.039, 6.007, 6.023, 6.060, 6.034, 6.006, 6.015, 6.005, 6.021, 5.979, 6.000, 5.985, 6.019, 6.017, 6.048, 6.041, 6.010, 6.044, 6.045, 6.040, 6.071, 6.058, 6.030, 6.034, 6.036, 6.012, 6.061, 6.068, 6.038, 6.034, 5.995, 6.001, 6.020, 6.007, 6.001, 6.019, 6.046, 6.013, 6.027, 6.028, 6.020, 6.030, 5.983, 6.043, 6.040, 6.028, 6.055, 6.030, 6.032, 6.129, 6.017]
measure: near.lit.gpu_median_ms 6.028
measure: near.lit.gpu_least_ms 5.979
measure: near.lit.gpu_p90_ms 6.055
measure: near.lit.gpu_greatest_ms 6.129
measure: near.lit.idle_median_ms 1.468
measure: near.lit.idle_greatest_ms 1.543
measure: near.lit.preparation_median_ms 5.442
measure: near.lit.preparation_greatest_ms 5.916
measure: near.lit.fillers_median 4
measure: near.lit.fillers_least 4
measure: near.lit.intervals_at_128_fillers 0
measure: far.lit.warmed 1597
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [3.706, 3.666, 3.689, 3.682, 3.694, 3.650, 3.743, 3.636, 3.694, 3.637, 3.715, 3.696, 3.663, 3.673, 3.655, 3.587, 3.703, 3.679, 3.683, 3.677, 3.673, 3.649, 3.674, 3.700, 3.708, 3.714, 3.688, 3.703, 3.730, 3.714, 3.675, 3.726, 3.695, 3.706, 3.675, 3.730, 3.689, 3.667, 3.719, 3.691, 3.652, 3.709, 3.737, 3.709, 3.675, 3.676, 3.741, 3.668, 3.673, 3.685, 3.679, 3.692, 3.688, 3.689, 3.667, 3.686, 3.712, 3.680, 3.729, 3.691]
measure: far.lit.gpu_median_ms 3.689
measure: far.lit.gpu_least_ms 3.587
measure: far.lit.gpu_p90_ms 3.726
measure: far.lit.gpu_greatest_ms 3.743
measure: far.lit.idle_median_ms 2.513
measure: far.lit.idle_greatest_ms 3.037
measure: far.lit.preparation_median_ms 5.331
measure: far.lit.preparation_greatest_ms 5.869
measure: far.lit.fillers_median 9
measure: far.lit.fillers_least 7
measure: far.lit.intervals_at_128_fillers 0
measure: away.lit.warmed 1590
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [1.797, 1.703, 1.754, 1.763, 1.784, 1.707, 1.742, 1.702, 1.743, 1.724, 1.720, 1.746, 1.787, 1.728, 1.744, 1.705, 1.704, 1.708, 1.728, 1.730, 1.715, 1.695, 1.700, 1.691, 1.690, 1.741, 1.745, 1.716, 1.728, 1.714, 1.707, 1.694, 1.705, 1.742, 1.736, 1.698, 1.718, 1.730, 1.722, 1.709, 1.764, 1.749, 1.714, 1.759, 1.735, 1.751, 1.733, 1.728, 1.734, 1.694, 1.705, 1.712, 1.706, 1.712, 1.723, 1.716, 1.687, 1.719, 1.731, 1.731]
measure: away.lit.gpu_median_ms 1.723
measure: away.lit.gpu_least_ms 1.687
measure: away.lit.gpu_p90_ms 1.754
measure: away.lit.gpu_greatest_ms 1.797
measure: away.lit.idle_median_ms 4.382
measure: away.lit.idle_greatest_ms 5.061
measure: away.lit.preparation_median_ms 5.271
measure: away.lit.preparation_greatest_ms 5.840
measure: away.lit.fillers_median 18
measure: away.lit.fillers_least 16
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 183.87s


---- p2.t16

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
measure: fillers.rounds 244
measure: fillers.sized_ms 0.116
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1689
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [3.492, 3.418, 3.485, 3.432, 3.463, 3.431, 3.486, 3.446, 3.510, 3.469, 3.413, 3.499, 3.442, 3.505, 3.441, 3.465, 3.428, 3.431, 3.444, 3.408, 3.470, 3.477, 3.446, 3.430, 3.468, 3.515, 3.409, 3.402, 3.488, 3.455, 3.491, 3.427, 3.506, 3.429, 3.475, 3.480, 3.442, 3.469, 3.448, 3.457, 3.483, 3.406, 3.471, 3.425, 3.491, 3.497, 3.428, 3.482, 3.424, 3.509, 3.434, 3.437, 3.424, 3.439, 3.491, 3.479, 3.504, 3.425, 3.503, 3.512]
measure: near.unlit.gpu_median_ms 3.463
measure: near.unlit.gpu_least_ms 3.402
measure: near.unlit.gpu_p90_ms 3.504
measure: near.unlit.gpu_greatest_ms 3.515
measure: near.unlit.idle_median_ms 2.441
measure: near.unlit.idle_greatest_ms 3.100
measure: near.unlit.preparation_median_ms 5.298
measure: near.unlit.preparation_greatest_ms 5.977
measure: near.unlit.fillers_median 13
measure: near.unlit.fillers_least 9
measure: near.unlit.intervals_at_128_fillers 0
measure: far.unlit.warmed 1720
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [3.912, 3.957, 3.901, 3.921, 3.953, 3.915, 3.911, 3.898, 3.897, 3.886, 3.948, 3.937, 3.935, 3.958, 3.958, 3.944, 3.943, 3.896, 3.960, 3.952, 3.936, 3.936, 3.905, 3.886, 3.961, 3.942, 3.957, 3.963, 3.887, 3.967, 3.952, 3.973, 3.960, 3.908, 3.937, 3.957, 3.951, 4.019, 3.948, 3.993, 3.901, 3.890, 3.919, 3.902, 3.898, 3.890, 3.975, 3.949, 3.873, 3.913, 3.918, 3.947, 3.966, 3.933, 3.955, 3.861, 3.933, 3.975, 3.934, 3.954]
measure: far.unlit.gpu_median_ms 3.937
measure: far.unlit.gpu_least_ms 3.861
measure: far.unlit.gpu_p90_ms 3.966
measure: far.unlit.gpu_greatest_ms 4.019
measure: far.unlit.idle_median_ms 1.857
measure: far.unlit.idle_greatest_ms 2.506
measure: far.unlit.preparation_median_ms 5.207
measure: far.unlit.preparation_greatest_ms 5.909
measure: far.unlit.fillers_median 10
measure: far.unlit.fillers_least 7
measure: far.unlit.intervals_at_128_fillers 0
measure: away.unlit.warmed 1684
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [1.612, 1.553, 1.644, 1.555, 1.631, 1.583, 1.541, 1.595, 1.477, 1.589, 1.554, 1.594, 1.620, 1.599, 1.569, 1.621, 1.572, 1.595, 1.607, 1.546, 1.624, 1.626, 1.623, 1.565, 1.541, 1.618, 1.567, 1.615, 1.626, 1.570, 1.564, 1.574, 1.632, 1.548, 1.548, 1.603, 1.604, 1.533, 1.617, 1.587, 1.609, 1.573, 1.550, 1.547, 1.546, 1.533, 1.618, 1.545, 1.533, 1.571, 1.566, 1.551, 1.590, 1.569, 1.567, 1.555, 1.550, 1.559, 1.533, 1.568]
measure: away.unlit.gpu_median_ms 1.571
measure: away.unlit.gpu_least_ms 1.477
measure: away.unlit.gpu_p90_ms 1.623
measure: away.unlit.gpu_greatest_ms 1.644
measure: away.unlit.idle_median_ms 4.255
measure: away.unlit.idle_greatest_ms 5.260
measure: away.unlit.preparation_median_ms 5.288
measure: away.unlit.preparation_greatest_ms 6.221
measure: away.unlit.fillers_median 27
measure: away.unlit.fillers_least 23
measure: away.unlit.intervals_at_128_fillers 0
measure: near.lit.warmed 1382
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [6.198, 6.122, 6.189, 6.214, 6.204, 6.187, 6.194, 6.204, 6.178, 6.183, 6.232, 6.186, 6.155, 6.232, 6.227, 6.208, 6.178, 6.198, 6.189, 6.184, 6.202, 6.170, 6.182, 6.191, 6.234, 6.192, 6.214, 6.206, 6.199, 6.217, 6.174, 6.187, 6.221, 6.160, 6.149, 6.211, 6.192, 6.198, 6.198, 6.201, 6.201, 6.234, 6.195, 6.201, 6.171, 6.188, 6.201, 6.200, 6.202, 6.168, 6.179, 6.199, 6.185, 6.204, 6.164, 6.231, 6.192, 6.204, 6.170, 6.196]
measure: near.lit.gpu_median_ms 6.198
measure: near.lit.gpu_least_ms 6.122
measure: near.lit.gpu_p90_ms 6.221
measure: near.lit.gpu_greatest_ms 6.234
measure: near.lit.idle_median_ms 1.043
measure: near.lit.idle_greatest_ms 1.211
measure: near.lit.preparation_median_ms 5.391
measure: near.lit.preparation_greatest_ms 5.910
measure: near.lit.fillers_median 4
measure: near.lit.fillers_least 4
measure: near.lit.intervals_at_128_fillers 0
measure: far.lit.warmed 1714
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [4.003, 3.990, 4.015, 4.007, 4.007, 4.026, 4.017, 4.028, 4.002, 4.035, 4.005, 4.081, 4.015, 4.019, 4.005, 4.003, 4.010, 4.058, 4.025, 4.047, 4.106, 4.033, 4.010, 4.024, 4.025, 4.043, 4.002, 4.039, 4.043, 4.058, 4.065, 4.056, 4.099, 4.022, 4.000, 4.013, 4.031, 4.036, 3.999, 4.027, 4.024, 4.059, 4.035, 4.024, 3.988, 4.051, 4.093, 4.046, 3.999, 4.040, 4.016, 4.019, 4.027, 4.019, 4.037, 4.015, 4.004, 4.027, 4.044, 4.016]
measure: far.lit.gpu_median_ms 4.025
measure: far.lit.gpu_least_ms 3.988
measure: far.lit.gpu_p90_ms 4.058
measure: far.lit.gpu_greatest_ms 4.106
measure: far.lit.idle_median_ms 1.705
measure: far.lit.idle_greatest_ms 2.427
measure: far.lit.preparation_median_ms 5.232
measure: far.lit.preparation_greatest_ms 5.870
measure: far.lit.fillers_median 9
measure: far.lit.fillers_least 7
measure: far.lit.intervals_at_128_fillers 0
measure: away.lit.warmed 1684
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [1.680, 1.685, 1.669, 1.651, 1.662, 1.675, 1.670, 1.662, 1.694, 1.656, 1.671, 1.666, 1.659, 1.685, 1.662, 1.654, 1.661, 1.698, 1.700, 1.702, 1.727, 1.674, 1.662, 1.682, 1.681, 1.654, 1.717, 1.712, 1.676, 1.643, 1.652, 1.645, 1.705, 1.725, 1.722, 1.685, 1.651, 1.632, 1.664, 1.661, 1.618, 1.648, 1.699, 1.706, 1.677, 1.659, 1.657, 1.634, 1.703, 1.662, 1.731, 1.676, 1.661, 1.696, 1.659, 1.683, 1.659, 1.662, 1.687, 1.700]
measure: away.lit.gpu_median_ms 1.671
measure: away.lit.gpu_least_ms 1.618
measure: away.lit.gpu_p90_ms 1.706
measure: away.lit.gpu_greatest_ms 1.731
measure: away.lit.idle_median_ms 4.255
measure: away.lit.idle_greatest_ms 5.023
measure: away.lit.preparation_median_ms 5.384
measure: away.lit.preparation_greatest_ms 6.088
measure: away.lit.fillers_median 27
measure: away.lit.fillers_least 23
measure: away.lit.intervals_at_128_fillers 0
measure: load.seconds 62.3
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 183.74s


---- p3.t128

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
measure: fillers.rounds 321
measure: fillers.sized_ms 0.148
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1660
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [3.737, 3.753, 3.738, 3.724, 3.736, 3.766, 3.786, 3.751, 3.766, 3.787, 3.826, 3.783, 3.727, 3.723, 3.782, 3.726, 3.776, 3.756, 3.696, 3.793, 3.734, 3.737, 3.737, 3.783, 3.724, 3.732, 3.789, 3.777, 3.724, 3.695, 3.739, 3.778, 3.765, 3.728, 3.796, 3.714, 3.725, 3.740, 3.733, 3.771, 3.752, 3.749, 3.728, 3.792, 3.770, 3.727, 3.729, 3.790, 3.704, 3.734, 3.732, 3.740, 3.768, 3.749, 3.759, 3.717, 3.665, 3.730, 3.765, 3.728]
measure: near.unlit.gpu_median_ms 3.740
measure: near.unlit.gpu_least_ms 3.665
measure: near.unlit.gpu_p90_ms 3.787
measure: near.unlit.gpu_greatest_ms 3.826
measure: near.unlit.idle_median_ms 2.240
measure: near.unlit.idle_greatest_ms 2.923
measure: near.unlit.preparation_median_ms 5.312
measure: near.unlit.preparation_greatest_ms 5.941
measure: near.unlit.fillers_median 11
measure: near.unlit.fillers_least 9
measure: near.unlit.intervals_at_128_fillers 0
measure: far.unlit.warmed 1686
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [4.404, 4.385, 4.353, 4.341, 4.429, 4.436, 4.439, 4.418, 4.404, 4.404, 4.396, 4.476, 4.385, 4.396, 4.396, 4.421, 4.391, 4.372, 4.408, 4.404, 4.420, 4.402, 4.404, 4.456, 4.418, 4.390, 4.399, 4.392, 4.378, 4.409, 4.399, 4.382, 4.386, 4.436, 4.379, 4.377, 4.397, 4.398, 4.390, 4.411, 4.391, 4.440, 4.443, 4.386, 4.380, 4.325, 4.378, 4.383, 4.389, 4.348, 4.367, 4.381, 4.360, 4.385, 4.373, 4.332, 4.375, 4.347, 4.359, 4.308]
measure: far.unlit.gpu_median_ms 4.391
measure: far.unlit.gpu_least_ms 4.308
measure: far.unlit.gpu_p90_ms 4.436
measure: far.unlit.gpu_greatest_ms 4.476
measure: far.unlit.idle_median_ms 1.471
measure: far.unlit.idle_greatest_ms 2.131
measure: far.unlit.preparation_median_ms 5.234
measure: far.unlit.preparation_greatest_ms 5.828
measure: far.unlit.fillers_median 6
measure: far.unlit.fillers_least 4
measure: far.unlit.intervals_at_128_fillers 0
measure: away.unlit.warmed 1641
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [1.559, 1.590, 1.594, 1.581, 1.587, 1.557, 1.599, 1.615, 1.569, 1.560, 1.623, 1.563, 1.618, 1.613, 1.559, 1.567, 1.577, 1.561, 1.583, 1.569, 1.537, 1.530, 1.605, 1.546, 1.612, 1.593, 1.562, 1.599, 1.598, 1.543, 1.554, 1.598, 1.573, 1.592, 1.539, 1.568, 1.561, 1.622, 1.576, 1.614, 1.543, 1.507, 1.610, 1.580, 1.586, 1.649, 1.612, 1.600, 1.568, 1.593, 1.635, 1.569, 1.590, 1.577, 1.561, 1.569, 1.608, 1.623, 1.555, 1.619]
measure: away.unlit.gpu_median_ms 1.581
measure: away.unlit.gpu_least_ms 1.507
measure: away.unlit.gpu_p90_ms 1.618
measure: away.unlit.gpu_greatest_ms 1.649
measure: away.unlit.idle_median_ms 4.386
measure: away.unlit.idle_greatest_ms 5.312
measure: away.unlit.preparation_median_ms 5.369
measure: away.unlit.preparation_greatest_ms 6.190
measure: away.unlit.fillers_median 25
measure: away.unlit.fillers_least 22
measure: away.unlit.intervals_at_128_fillers 0
measure: near.lit.warmed 1317
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [6.497, 6.478, 6.458, 6.437, 6.456, 6.454, 6.474, 6.446, 6.442, 6.487, 6.480, 6.463, 6.467, 6.488, 6.455, 6.496, 6.464, 6.466, 6.467, 6.493, 6.459, 6.467, 6.463, 6.468, 6.459, 6.474, 6.458, 6.508, 6.473, 6.480, 6.470, 6.470, 6.454, 6.450, 6.452, 6.491, 6.497, 6.477, 6.489, 6.466, 6.450, 6.461, 6.455, 6.445, 6.468, 6.483, 6.497, 6.473, 6.481, 6.439, 6.495, 6.460, 6.472, 6.456, 6.524, 6.450, 6.455, 6.492, 6.459, 6.485]
measure: near.lit.gpu_median_ms 6.467
measure: near.lit.gpu_least_ms 6.437
measure: near.lit.gpu_p90_ms 6.495
measure: near.lit.gpu_greatest_ms 6.524
measure: near.lit.idle_median_ms 1.128
measure: near.lit.idle_greatest_ms 1.251
measure: near.lit.preparation_median_ms 5.408
measure: near.lit.preparation_greatest_ms 6.081
measure: near.lit.fillers_median 4
measure: near.lit.fillers_least 4
measure: near.lit.intervals_at_128_fillers 0
measure: far.lit.warmed 1696
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [4.467, 4.471, 4.501, 4.486, 4.522, 4.515, 4.493, 4.481, 4.512, 4.507, 4.508, 4.467, 4.481, 4.507, 4.521, 4.520, 4.386, 4.476, 4.479, 4.455, 4.475, 4.492, 4.492, 4.492, 4.462, 4.478, 4.481, 4.509, 4.490, 4.480, 4.518, 4.473, 4.508, 4.495, 4.535, 4.455, 4.455, 4.454, 4.447, 4.433, 4.489, 4.487, 4.458, 4.476, 4.466, 4.498, 4.478, 4.451, 4.448, 4.516, 4.499, 4.459, 4.505, 4.468, 4.495, 4.495, 4.481, 4.489, 4.447, 4.507]
measure: far.lit.gpu_median_ms 4.486
measure: far.lit.gpu_least_ms 4.386
measure: far.lit.gpu_p90_ms 4.515
measure: far.lit.gpu_greatest_ms 4.535
measure: far.lit.idle_median_ms 1.374
measure: far.lit.idle_greatest_ms 2.022
measure: far.lit.preparation_median_ms 5.241
measure: far.lit.preparation_greatest_ms 5.804
measure: far.lit.fillers_median 6
measure: far.lit.fillers_least 4
measure: far.lit.intervals_at_128_fillers 0
measure: away.lit.warmed 1644
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [1.662, 1.673, 1.663, 1.657, 1.627, 1.674, 1.662, 1.674, 1.647, 1.663, 1.682, 1.669, 1.688, 1.643, 1.635, 1.630, 1.699, 1.675, 1.574, 1.671, 1.674, 1.736, 1.662, 1.660, 1.671, 1.632, 1.694, 1.664, 1.658, 1.656, 1.675, 1.662, 1.687, 1.650, 1.668, 1.665, 1.645, 1.682, 1.647, 1.710, 1.685, 1.661, 1.674, 1.657, 1.683, 1.658, 1.642, 1.685, 1.683, 1.680, 1.707, 1.672, 1.688, 1.685, 1.707, 1.676, 1.698, 1.650, 1.658, 1.701]
measure: away.lit.gpu_median_ms 1.671
measure: away.lit.gpu_least_ms 1.574
measure: away.lit.gpu_p90_ms 1.698
measure: away.lit.gpu_greatest_ms 1.736
measure: away.lit.idle_median_ms 4.258
measure: away.lit.idle_greatest_ms 5.114
measure: away.lit.preparation_median_ms 5.337
measure: away.lit.preparation_greatest_ms 6.150
measure: away.lit.fillers_median 25
measure: away.lit.fillers_least 22
measure: away.lit.intervals_at_128_fillers 0
measure: load.seconds 62.3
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 183.85s


---- p4.t128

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
measure: fillers.rounds 239
measure: fillers.sized_ms 0.134
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1695
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [3.762, 3.710, 3.803, 3.733, 3.780, 3.657, 3.716, 3.792, 3.772, 3.721, 3.752, 3.686, 3.726, 3.721, 3.696, 3.722, 3.708, 3.801, 3.781, 3.771, 3.718, 3.798, 3.700, 3.772, 3.754, 3.754, 3.778, 3.799, 3.833, 3.770, 3.700, 3.710, 3.780, 3.727, 3.725, 3.763, 3.717, 3.764, 3.708, 3.710, 3.714, 3.718, 3.865, 3.894, 3.729, 3.814, 3.714, 3.729, 3.730, 3.697, 3.720, 3.695, 3.701, 3.753, 3.735, 3.797, 3.777, 3.697, 3.757, 3.744]
measure: near.unlit.gpu_median_ms 3.733
measure: near.unlit.gpu_least_ms 3.657
measure: near.unlit.gpu_p90_ms 3.799
measure: near.unlit.gpu_greatest_ms 3.894
measure: near.unlit.idle_median_ms 2.143
measure: near.unlit.idle_greatest_ms 2.975
measure: near.unlit.preparation_median_ms 5.350
measure: near.unlit.preparation_greatest_ms 6.201
measure: near.unlit.fillers_median 12
measure: near.unlit.fillers_least 9
measure: near.unlit.intervals_at_128_fillers 0
measure: far.unlit.warmed 1711
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [4.334, 4.331, 4.355, 4.374, 4.318, 4.397, 4.322, 4.399, 4.397, 4.335, 4.396, 4.369, 4.390, 4.430, 4.372, 4.341, 4.404, 4.395, 4.367, 4.332, 4.368, 4.381, 4.386, 4.389, 4.328, 4.329, 4.394, 4.370, 4.379, 4.429, 4.317, 4.326, 4.346, 4.330, 4.339, 4.397, 4.346, 4.384, 4.337, 4.396, 4.396, 4.320, 4.384, 4.396, 4.358, 4.350, 4.315, 4.327, 4.363, 4.369, 4.344, 4.394, 4.347, 4.309, 4.332, 4.413, 4.401, 4.396, 4.370, 4.412]
measure: far.unlit.gpu_median_ms 4.369
measure: far.unlit.gpu_least_ms 4.309
measure: far.unlit.gpu_p90_ms 4.399
measure: far.unlit.gpu_greatest_ms 4.430
measure: far.unlit.idle_median_ms 1.386
measure: far.unlit.idle_greatest_ms 2.006
measure: far.unlit.preparation_median_ms 5.279
measure: far.unlit.preparation_greatest_ms 5.715
measure: far.unlit.fillers_median 7
measure: far.unlit.fillers_least 4
measure: far.unlit.intervals_at_128_fillers 0
measure: away.unlit.warmed 1681
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [1.605, 1.569, 1.607, 1.545, 1.565, 1.563, 1.597, 1.570, 1.590, 1.599, 1.620, 1.570, 1.620, 1.606, 1.504, 1.556, 1.606, 1.529, 1.633, 1.582, 1.585, 1.546, 1.624, 1.551, 1.594, 1.548, 1.548, 1.577, 1.555, 1.568, 1.602, 1.552, 1.606, 1.558, 1.532, 1.551, 1.600, 1.602, 1.614, 1.630, 1.567, 1.596, 1.545, 1.568, 1.594, 1.618, 1.542, 1.617, 1.560, 1.564, 1.595, 1.607, 1.598, 1.555, 1.553, 1.571, 1.558, 1.609, 1.597, 1.619]
measure: away.unlit.gpu_median_ms 1.582
measure: away.unlit.gpu_least_ms 1.504
measure: away.unlit.gpu_p90_ms 1.618
measure: away.unlit.gpu_greatest_ms 1.633
measure: away.unlit.idle_median_ms 4.203
measure: away.unlit.idle_greatest_ms 5.115
measure: away.unlit.preparation_median_ms 5.253
measure: away.unlit.preparation_greatest_ms 6.044
measure: away.unlit.fillers_median 27
measure: away.unlit.fillers_least 23
measure: away.unlit.intervals_at_128_fillers 0
measure: near.lit.warmed 1334
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [6.450, 6.466, 6.460, 6.462, 6.434, 6.451, 6.478, 6.459, 6.466, 6.478, 6.472, 6.448, 6.432, 6.434, 6.441, 6.460, 6.438, 6.432, 6.453, 6.449, 6.453, 6.448, 6.453, 6.465, 6.458, 6.445, 6.461, 6.455, 6.449, 6.450, 6.460, 6.466, 6.497, 6.444, 6.488, 6.487, 6.468, 6.394, 6.457, 6.476, 6.483, 6.462, 6.492, 6.515, 6.465, 6.448, 6.448, 6.515, 6.494, 6.463, 6.447, 6.468, 6.473, 6.458, 6.454, 6.464, 6.443, 6.478, 6.449, 6.452]
measure: near.lit.gpu_median_ms 6.459
measure: near.lit.gpu_least_ms 6.394
measure: near.lit.gpu_p90_ms 6.487
measure: near.lit.gpu_greatest_ms 6.515
measure: near.lit.idle_median_ms 1.034
measure: near.lit.idle_greatest_ms 1.154
measure: near.lit.preparation_median_ms 5.489
measure: near.lit.preparation_greatest_ms 6.048
measure: near.lit.fillers_median 4
measure: near.lit.fillers_least 4
measure: near.lit.intervals_at_128_fillers 0
measure: far.lit.warmed 1713
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [4.473, 4.442, 4.405, 4.451, 4.477, 4.450, 4.491, 4.480, 4.475, 4.471, 4.488, 4.562, 4.510, 4.501, 4.528, 4.416, 4.455, 4.457, 4.515, 4.422, 4.487, 4.493, 4.492, 4.491, 4.462, 4.501, 4.473, 4.449, 4.472, 4.477, 4.484, 4.486, 4.477, 4.463, 4.499, 4.557, 4.521, 4.487, 4.449, 4.413, 4.466, 4.496, 4.468, 4.489, 4.496, 4.474, 4.496, 4.499, 4.498, 4.504, 4.456, 4.520, 4.491, 4.472, 4.486, 4.524, 4.459, 4.434, 4.470, 4.467]
measure: far.lit.gpu_median_ms 4.480
measure: far.lit.gpu_least_ms 4.405
measure: far.lit.gpu_p90_ms 4.515
measure: far.lit.gpu_greatest_ms 4.562
measure: far.lit.idle_median_ms 1.207
measure: far.lit.idle_greatest_ms 2.347
measure: far.lit.preparation_median_ms 5.275
measure: far.lit.preparation_greatest_ms 6.316
measure: far.lit.fillers_median 7
measure: far.lit.fillers_least 4
measure: far.lit.intervals_at_128_fillers 0
measure: away.lit.warmed 1686
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [1.626, 1.591, 1.676, 1.673, 1.741, 1.670, 1.670, 1.655, 1.661, 1.677, 1.657, 1.684, 1.679, 1.666, 1.666, 1.659, 1.653, 1.674, 1.665, 1.662, 1.680, 1.654, 1.680, 1.719, 1.694, 1.634, 1.687, 1.664, 1.718, 1.676, 1.658, 1.656, 1.634, 1.706, 1.715, 1.667, 1.703, 1.666, 1.681, 1.671, 1.692, 1.698, 1.672, 1.642, 1.677, 1.662, 1.671, 1.678, 1.689, 1.682, 1.670, 1.676, 1.650, 1.726, 1.660, 1.650, 1.644, 1.718, 1.672, 1.646]
measure: away.lit.gpu_median_ms 1.671
measure: away.lit.gpu_least_ms 1.591
measure: away.lit.gpu_p90_ms 1.706
measure: away.lit.gpu_greatest_ms 1.741
measure: away.lit.idle_median_ms 4.109
measure: away.lit.idle_greatest_ms 5.019
measure: away.lit.preparation_median_ms 5.246
measure: away.lit.preparation_greatest_ms 6.116
measure: away.lit.fillers_median 27
measure: away.lit.fillers_least 23
measure: away.lit.intervals_at_128_fillers 0
measure: load.seconds 62.3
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 183.75s


---- p5.t16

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
measure: fillers.rounds 400
measure: fillers.sized_ms 0.150
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1634
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [3.458, 3.509, 3.500, 3.484, 3.456, 3.501, 3.425, 3.427, 3.433, 3.499, 3.504, 3.487, 3.445, 3.482, 3.513, 3.414, 3.437, 3.499, 3.454, 3.453, 3.442, 3.432, 3.461, 3.470, 3.504, 3.495, 3.438, 3.432, 3.481, 3.413, 3.427, 3.413, 3.484, 3.435, 3.471, 3.435, 3.507, 3.446, 3.471, 3.420, 3.442, 3.473, 3.438, 3.511, 3.509, 3.447, 3.428, 3.468, 3.449, 3.402, 3.549, 3.496, 3.429, 3.427, 3.432, 3.481, 3.439, 3.433, 3.442, 3.435]
measure: near.unlit.gpu_median_ms 3.453
measure: near.unlit.gpu_least_ms 3.402
measure: near.unlit.gpu_p90_ms 3.504
measure: near.unlit.gpu_greatest_ms 3.549
measure: near.unlit.idle_median_ms 2.475
measure: near.unlit.idle_greatest_ms 3.292
measure: near.unlit.preparation_median_ms 5.247
measure: near.unlit.preparation_greatest_ms 5.971
measure: near.unlit.fillers_median 11
measure: near.unlit.fillers_least 9
measure: near.unlit.intervals_at_128_fillers 0
measure: far.unlit.warmed 1656
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [3.962, 3.936, 3.904, 3.921, 3.938, 3.906, 3.952, 3.960, 3.960, 3.934, 3.956, 3.930, 3.932, 3.905, 3.925, 3.943, 3.945, 3.959, 3.971, 3.935, 3.949, 3.940, 3.893, 3.946, 3.915, 3.892, 3.970, 3.948, 3.927, 3.967, 3.926, 3.911, 3.928, 3.924, 3.887, 3.898, 3.908, 3.962, 3.972, 3.890, 3.909, 3.907, 3.932, 3.910, 4.006, 3.933, 3.956, 3.921, 3.955, 3.869, 3.909, 3.894, 3.955, 3.850, 3.905, 3.972, 3.932, 3.931, 3.920, 3.877]
measure: far.unlit.gpu_median_ms 3.932
measure: far.unlit.gpu_least_ms 3.850
measure: far.unlit.gpu_p90_ms 3.962
measure: far.unlit.gpu_greatest_ms 4.006
measure: far.unlit.idle_median_ms 1.962
measure: far.unlit.idle_greatest_ms 2.699
measure: far.unlit.preparation_median_ms 5.198
measure: far.unlit.preparation_greatest_ms 5.878
measure: far.unlit.fillers_median 8
measure: far.unlit.fillers_least 7
measure: far.unlit.intervals_at_128_fillers 0
measure: away.unlit.warmed 1636
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [1.532, 1.565, 1.560, 1.534, 1.545, 1.598, 1.544, 1.546, 1.626, 1.587, 1.606, 1.542, 1.555, 1.602, 1.576, 1.573, 1.539, 1.606, 1.578, 1.604, 1.575, 1.560, 1.573, 1.589, 1.586, 1.552, 1.619, 1.553, 1.583, 1.584, 1.540, 1.607, 1.526, 1.612, 1.567, 1.566, 1.621, 1.589, 1.593, 1.610, 1.606, 1.452, 1.618, 1.572, 1.585, 1.596, 1.549, 1.614, 1.606, 1.564, 1.661, 1.563, 1.610, 1.592, 1.575, 1.597, 1.582, 1.613, 1.607, 1.532]
measure: away.unlit.gpu_median_ms 1.583
measure: away.unlit.gpu_least_ms 1.452
measure: away.unlit.gpu_p90_ms 1.613
measure: away.unlit.gpu_greatest_ms 1.661
measure: away.unlit.idle_median_ms 4.486
measure: away.unlit.idle_greatest_ms 5.289
measure: away.unlit.preparation_median_ms 5.359
measure: away.unlit.preparation_greatest_ms 6.137
measure: away.unlit.fillers_median 23
measure: away.unlit.fillers_least 19
measure: away.unlit.intervals_at_128_fillers 0
measure: near.lit.warmed 1342
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [6.179, 6.195, 6.193, 6.231, 6.214, 6.199, 6.206, 6.189, 6.202, 6.193, 6.207, 6.216, 6.216, 6.226, 6.203, 6.214, 6.207, 6.201, 6.207, 6.201, 6.183, 6.203, 6.211, 6.225, 6.222, 6.209, 6.209, 6.218, 6.205, 6.207, 6.191, 6.204, 6.270, 6.225, 6.119, 6.201, 6.183, 6.215, 6.251, 6.216, 6.212, 6.223, 6.221, 6.189, 6.278, 6.187, 6.233, 6.206, 6.185, 6.205, 6.186, 6.223, 6.169, 6.221, 6.206, 6.192, 6.207, 6.182, 6.200, 6.221]
measure: near.lit.gpu_median_ms 6.207
measure: near.lit.gpu_least_ms 6.119
measure: near.lit.gpu_p90_ms 6.225
measure: near.lit.gpu_greatest_ms 6.278
measure: near.lit.idle_median_ms 1.217
measure: near.lit.idle_greatest_ms 1.361
measure: near.lit.preparation_median_ms 5.274
measure: near.lit.preparation_greatest_ms 5.962
measure: near.lit.fillers_median 4
measure: near.lit.fillers_least 4
measure: near.lit.intervals_at_128_fillers 0
measure: far.lit.warmed 1648
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [4.041, 4.119, 4.026, 4.046, 4.043, 4.004, 4.021, 4.026, 4.024, 4.011, 4.056, 4.020, 4.038, 4.069, 4.077, 4.029, 4.034, 4.070, 4.075, 4.153, 4.058, 4.046, 4.067, 4.040, 4.050, 4.050, 4.029, 4.067, 4.053, 4.031, 4.018, 4.035, 4.019, 4.049, 4.048, 4.040, 4.030, 4.013, 4.043, 4.050, 3.986, 4.013, 4.037, 4.040, 4.035, 4.079, 4.029, 4.040, 4.032, 4.037, 4.064, 4.098, 4.015, 4.037, 4.036, 4.061, 4.005, 4.030, 4.031, 4.048]
measure: far.lit.gpu_median_ms 4.040
measure: far.lit.gpu_least_ms 3.986
measure: far.lit.gpu_p90_ms 4.070
measure: far.lit.gpu_greatest_ms 4.153
measure: far.lit.idle_median_ms 1.964
measure: far.lit.idle_greatest_ms 2.496
measure: far.lit.preparation_median_ms 5.316
measure: far.lit.preparation_greatest_ms 5.770
measure: far.lit.fillers_median 9
measure: far.lit.fillers_least 6
measure: far.lit.intervals_at_128_fillers 0
measure: away.lit.warmed 1638
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [1.669, 1.692, 1.683, 1.680, 1.673, 1.699, 1.686, 1.684, 1.729, 1.659, 1.701, 1.679, 1.735, 1.675, 1.692, 1.677, 1.675, 1.651, 1.674, 1.659, 1.707, 1.674, 1.711, 1.726, 1.702, 1.668, 1.679, 1.694, 1.677, 1.682, 1.673, 1.675, 1.672, 1.672, 1.661, 1.661, 1.676, 1.697, 1.660, 1.653, 1.718, 1.680, 1.652, 1.695, 1.675, 1.687, 1.685, 1.678, 1.658, 1.638, 1.687, 1.584, 1.695, 1.667, 1.650, 1.685, 1.688, 1.688, 1.715, 1.687]
measure: away.lit.gpu_median_ms 1.679
measure: away.lit.gpu_least_ms 1.584
measure: away.lit.gpu_p90_ms 1.707
measure: away.lit.gpu_greatest_ms 1.735
measure: away.lit.idle_median_ms 4.318
measure: away.lit.idle_greatest_ms 5.166
measure: away.lit.preparation_median_ms 5.275
measure: away.lit.preparation_greatest_ms 6.230
measure: away.lit.fillers_median 23
measure: away.lit.fillers_least 20
measure: away.lit.intervals_at_128_fillers 0
measure: load.seconds 62.3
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


---- p6.t1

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
measure: fillers.rounds 239
measure: fillers.sized_ms 0.142
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1568
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [3.367, 3.472, 3.241, 3.447, 3.426, 3.398, 3.353, 3.336, 3.385, 3.534, 3.334, 3.352, 3.481, 3.291, 3.289, 3.287, 3.289, 3.293, 3.296, 3.312, 3.303, 3.286, 3.253, 3.242, 3.301, 3.226, 3.283, 3.303, 3.325, 3.277, 3.292, 3.294, 3.279, 3.320, 3.425, 3.268, 3.299, 3.384, 3.338, 3.365, 3.374, 3.498, 3.419, 3.373, 3.451, 3.261, 3.331, 3.390, 3.273, 3.331, 3.297, 3.388, 3.288, 3.303, 3.300, 3.248, 3.301, 3.273, 3.300, 3.283]
measure: near.unlit.gpu_median_ms 3.303
measure: near.unlit.gpu_least_ms 3.226
measure: near.unlit.gpu_p90_ms 3.426
measure: near.unlit.gpu_greatest_ms 3.534
measure: near.unlit.idle_median_ms 2.759
measure: near.unlit.idle_greatest_ms 3.660
measure: near.unlit.preparation_median_ms 5.573
measure: near.unlit.preparation_greatest_ms 6.611
measure: near.unlit.fillers_median 17
measure: near.unlit.fillers_least 14
measure: near.unlit.intervals_at_128_fillers 0
measure: far.unlit.warmed 1683
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [3.534, 3.546, 3.602, 3.635, 3.578, 3.633, 3.607, 3.559, 3.554, 3.612, 3.632, 3.581, 3.549, 3.628, 3.631, 3.526, 3.586, 3.589, 3.629, 3.559, 3.594, 3.561, 3.569, 3.632, 3.632, 3.590, 3.532, 3.558, 3.540, 3.589, 3.589, 3.553, 3.556, 3.642, 3.550, 3.572, 3.612, 3.600, 3.617, 3.568, 3.556, 3.539, 3.606, 3.640, 3.603, 3.629, 3.562, 3.567, 3.560, 3.586, 3.534, 3.585, 3.567, 3.592, 3.553, 3.550, 3.614, 3.551, 3.625, 3.627]
measure: far.unlit.gpu_median_ms 3.586
measure: far.unlit.gpu_least_ms 3.526
measure: far.unlit.gpu_p90_ms 3.632
measure: far.unlit.gpu_greatest_ms 3.642
measure: far.unlit.idle_median_ms 2.188
measure: far.unlit.idle_greatest_ms 3.687
measure: far.unlit.preparation_median_ms 5.216
measure: far.unlit.preparation_greatest_ms 6.750
measure: far.unlit.fillers_median 12
measure: far.unlit.fillers_least 10
measure: far.unlit.intervals_at_128_fillers 0
measure: away.unlit.warmed 1695
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [1.536, 1.594, 1.552, 1.559, 1.596, 1.601, 1.586, 1.592, 1.603, 1.573, 1.611, 1.537, 1.540, 1.536, 1.554, 1.576, 1.600, 1.605, 1.620, 1.573, 1.580, 1.552, 1.586, 1.573, 1.602, 1.554, 1.594, 1.587, 1.576, 1.619, 1.601, 1.586, 1.543, 1.558, 1.585, 1.606, 1.536, 1.541, 1.538, 1.559, 1.540, 1.603, 1.638, 1.597, 1.607, 1.576, 1.606, 1.519, 1.608, 1.551, 1.529, 1.544, 1.595, 1.708, 1.610, 1.591, 1.562, 1.568, 1.591, 1.540]
measure: away.unlit.gpu_median_ms 1.585
measure: away.unlit.gpu_least_ms 1.519
measure: away.unlit.gpu_p90_ms 1.608
measure: away.unlit.gpu_greatest_ms 1.708
measure: away.unlit.idle_median_ms 4.308
measure: away.unlit.idle_greatest_ms 5.056
measure: away.unlit.preparation_median_ms 5.290
measure: away.unlit.preparation_greatest_ms 6.107
measure: away.unlit.fillers_median 27
measure: away.unlit.fillers_least 23
measure: away.unlit.intervals_at_128_fillers 0
measure: near.lit.warmed 1419
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [6.031, 6.021, 5.983, 6.027, 5.991, 5.971, 6.038, 6.038, 6.048, 6.011, 5.892, 6.044, 6.003, 6.027, 6.005, 6.021, 6.000, 6.023, 6.020, 6.007, 6.014, 6.033, 6.030, 6.021, 6.018, 6.042, 6.035, 6.009, 6.031, 6.043, 6.015, 6.030, 6.025, 6.001, 6.048, 5.954, 6.041, 6.036, 6.046, 6.005, 6.015, 6.016, 6.005, 6.031, 6.040, 6.043, 6.057, 6.021, 6.030, 6.026, 6.013, 6.145, 6.011, 6.027, 6.012, 6.021, 6.024, 6.024, 6.041, 6.047]
measure: near.lit.gpu_median_ms 6.024
measure: near.lit.gpu_least_ms 5.892
measure: near.lit.gpu_p90_ms 6.044
measure: near.lit.gpu_greatest_ms 6.145
measure: near.lit.idle_median_ms 1.033
measure: near.lit.idle_greatest_ms 1.199
measure: near.lit.preparation_median_ms 5.317
measure: near.lit.preparation_greatest_ms 5.894
measure: near.lit.fillers_median 4
measure: near.lit.fillers_least 4
measure: near.lit.intervals_at_128_fillers 0
measure: far.lit.warmed 1703
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [3.670, 3.711, 3.716, 3.702, 3.722, 3.682, 3.721, 3.654, 3.675, 3.660, 3.683, 3.665, 3.656, 3.686, 3.637, 3.722, 3.651, 3.679, 3.727, 3.669, 3.667, 3.679, 3.718, 3.717, 3.672, 3.661, 3.727, 3.709, 3.678, 3.660, 3.711, 3.669, 3.677, 3.692, 3.671, 3.716, 3.684, 3.700, 3.691, 3.680, 3.663, 3.728, 3.669, 3.678, 3.691, 3.716, 3.707, 3.696, 3.680, 3.660, 3.606, 3.650, 3.656, 3.719, 3.687, 3.612, 3.718, 3.720, 3.661, 3.670]
measure: far.lit.gpu_median_ms 3.680
measure: far.lit.gpu_least_ms 3.606
measure: far.lit.gpu_p90_ms 3.720
measure: far.lit.gpu_greatest_ms 3.728
measure: far.lit.idle_median_ms 2.045
measure: far.lit.idle_greatest_ms 2.799
measure: far.lit.preparation_median_ms 5.219
measure: far.lit.preparation_greatest_ms 5.895
measure: far.lit.fillers_median 12
measure: far.lit.fillers_least 10
measure: far.lit.intervals_at_128_fillers 0
measure: away.lit.warmed 1705
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [1.701, 1.675, 1.664, 1.629, 1.624, 1.668, 1.678, 1.733, 1.706, 1.816, 1.629, 1.638, 1.666, 1.642, 1.702, 1.660, 1.739, 1.703, 1.677, 1.713, 1.651, 1.659, 1.622, 1.665, 1.722, 1.663, 1.669, 1.654, 1.667, 1.695, 1.669, 1.706, 1.639, 1.715, 1.667, 1.683, 1.702, 1.647, 1.636, 1.667, 1.681, 1.666, 1.663, 1.701, 1.659, 1.651, 1.695, 1.707, 1.671, 1.633, 1.702, 1.652, 1.695, 1.659, 1.655, 1.658, 1.654, 1.716, 1.681, 1.679]
measure: away.lit.gpu_median_ms 1.668
measure: away.lit.gpu_least_ms 1.622
measure: away.lit.gpu_p90_ms 1.713
measure: away.lit.gpu_greatest_ms 1.816
measure: away.lit.idle_median_ms 4.138
measure: away.lit.idle_greatest_ms 4.943
measure: away.lit.preparation_median_ms 5.233
measure: away.lit.preparation_greatest_ms 6.181
measure: away.lit.fillers_median 26
measure: away.lit.fillers_least 23
measure: away.lit.intervals_at_128_fillers 0
measure: load.seconds 62.3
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 183.75s
```
