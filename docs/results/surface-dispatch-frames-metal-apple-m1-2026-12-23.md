# surface-dispatch, frames under metal, apple-m1, 2026-12-23 (a GPU of 8 cores and 16 GiB of memory; read against no criterion)

What a cooked `switch` of 16 and of 128 surfaces costs the frame of `field-500k`, which draws the standard surface alone, and what 1, 16, 64 and 128 surfaces add to the creation of its 58 pipelines, cold and warm, on native Metal and under MoltenVK, over generated surfaces cooked into the engine's shaders with the pinned Slang; and each cook's time and bytes. Threshold: none: the frame is set beside the bound of 0.10 ms by rules fixed before it was read (`tools/xtask/src/measure/dispatch.rs`), and a planner's decision follows the file (milestone 3 plan, section 3; `docs/proposals/artist-surfaces.md`).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 2 |
| Commit | `9b33b8af6dd5` |
| Profile | release |
| Command | `cargo xtask measure surface-dispatch --part frames --backend metal`, which ran `LACTOSE_GPU_SHADERS=target/measure/surface-dispatch/<surfaces>/shaders cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=gpu::scene::the_fields_frame_at_each_station)'` |
| Load average | 1.60 3.75 6.77 before, 2.77 2.46 3.52 after |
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
| `noise_ms` | 0.0790 |
| `noise` | above 0.03 ms: run the set once more |
| `t16.near.cost_ms` | 0.1990 |
| `t16.near.cost_is` | not shown to be real |
| `t16.near.bound` | over 0.10 ms |
| `t16.far.cost_ms` | 0.3515 |
| `t16.far.cost_is` | real |
| `t16.far.bound` | over 0.10 ms |
| `t16.away.cost_ms` | 0.0165 |
| `t128.near.cost_ms` | 0.4935 |
| `t128.near.cost_is` | real |
| `t128.near.bound` | over 0.10 ms |
| `t128.far.cost_ms` | 0.7865 |
| `t128.far.cost_is` | real |
| `t128.far.bound` | over 0.10 ms |
| `t128.away.cost_ms` | 0.0095 |
| `p1.t1.seconds` | 184.2 |
| `p1.t1.load_before` | 1.60 3.75 6.77 |
| `p1.t1.load_after` | 2.78 3.06 5.89 |
| `p1.t1.near.unlit.gpu_median_ms` | 3.248 |
| `p1.t1.far.unlit.gpu_median_ms` | 3.577 |
| `p1.t1.away.unlit.gpu_median_ms` | 1.581 |
| `p1.t1.near.lit.gpu_median_ms` | 6.025 |
| `p1.t1.far.lit.gpu_median_ms` | 3.697 |
| `p1.t1.away.lit.gpu_median_ms` | 1.664 |
| `p2.t16.seconds` | 184.3 |
| `p2.t16.load_before` | 2.78 3.06 5.89 |
| `p2.t16.load_after` | 3.19 2.87 5.23 |
| `p2.t16.near.unlit.gpu_median_ms` | 3.450 |
| `p2.t16.far.unlit.gpu_median_ms` | 3.940 |
| `p2.t16.away.unlit.gpu_median_ms` | 1.553 |
| `p2.t16.near.lit.gpu_median_ms` | 6.190 |
| `p2.t16.far.lit.gpu_median_ms` | 4.037 |
| `p2.t16.away.lit.gpu_median_ms` | 1.671 |
| `p3.t128.seconds` | 184.3 |
| `p3.t128.load_before` | 3.19 2.87 5.23 |
| `p3.t128.load_after` | 2.29 2.49 4.61 |
| `p3.t128.near.unlit.gpu_median_ms` | 3.738 |
| `p3.t128.far.unlit.gpu_median_ms` | 4.369 |
| `p3.t128.away.unlit.gpu_median_ms` | 1.576 |
| `p3.t128.near.lit.gpu_median_ms` | 6.464 |
| `p3.t128.far.lit.gpu_median_ms` | 4.475 |
| `p3.t128.away.lit.gpu_median_ms` | 1.676 |
| `p4.t128.seconds` | 184.3 |
| `p4.t128.load_before` | 2.29 2.49 4.61 |
| `p4.t128.load_after` | 2.56 2.31 4.10 |
| `p4.t128.near.unlit.gpu_median_ms` | 3.760 |
| `p4.t128.far.unlit.gpu_median_ms` | 4.361 |
| `p4.t128.away.unlit.gpu_median_ms` | 1.595 |
| `p4.t128.near.lit.gpu_median_ms` | 6.467 |
| `p4.t128.far.lit.gpu_median_ms` | 4.501 |
| `p4.t128.away.lit.gpu_median_ms` | 1.671 |
| `p5.t16.seconds` | 184.3 |
| `p5.t16.load_before` | 2.56 2.31 4.10 |
| `p5.t16.load_after` | 3.21 2.52 3.81 |
| `p5.t16.near.unlit.gpu_median_ms` | 3.459 |
| `p5.t16.far.unlit.gpu_median_ms` | 3.920 |
| `p5.t16.away.unlit.gpu_median_ms` | 1.632 |
| `p5.t16.near.lit.gpu_median_ms` | 6.212 |
| `p5.t16.far.lit.gpu_median_ms` | 4.033 |
| `p5.t16.away.lit.gpu_median_ms` | 1.677 |
| `p6.t1.seconds` | 184.3 |
| `p6.t1.load_before` | 3.21 2.52 3.81 |
| `p6.t1.load_after` | 2.77 2.46 3.52 |
| `p6.t1.near.unlit.gpu_median_ms` | 3.263 |
| `p6.t1.far.unlit.gpu_median_ms` | 3.580 |
| `p6.t1.away.unlit.gpu_median_ms` | 1.571 |
| `p6.t1.near.lit.gpu_median_ms` | 6.012 |
| `p6.t1.far.lit.gpu_median_ms` | 3.683 |
| `p6.t1.away.lit.gpu_median_ms` | 1.662 |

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
measure: fillers.rounds 291
measure: fillers.sized_ms 0.138
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1639
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [3.269, 3.240, 3.243, 3.242, 3.248, 3.237, 3.221, 3.277, 3.294, 3.232, 3.255, 3.230, 3.229, 3.244, 3.221, 3.244, 3.260, 3.292, 3.233, 3.597, 3.256, 3.241, 3.238, 3.249, 3.280, 3.246, 3.313, 3.246, 3.241, 3.284, 3.247, 3.306, 3.299, 3.220, 3.248, 3.299, 3.240, 3.249, 3.288, 3.299, 3.287, 3.293, 3.255, 3.302, 3.241, 3.227, 3.250, 3.229, 3.243, 3.291, 3.257, 3.264, 3.323, 3.246, 3.244, 3.291, 3.222, 3.248, 3.239, 3.254]
measure: near.unlit.gpu_median_ms 3.248
measure: near.unlit.gpu_least_ms 3.220
measure: near.unlit.gpu_p90_ms 3.299
measure: near.unlit.gpu_greatest_ms 3.597
measure: near.unlit.idle_median_ms 2.818
measure: near.unlit.idle_greatest_ms 3.894
measure: near.unlit.preparation_median_ms 5.508
measure: near.unlit.preparation_greatest_ms 6.936
measure: near.unlit.fillers_median 15
measure: near.unlit.fillers_least 12
measure: near.unlit.intervals_at_128_fillers 0
measure: far.unlit.warmed 1671
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [3.599, 3.557, 3.564, 3.557, 3.548, 3.539, 3.542, 3.604, 3.550, 3.539, 3.576, 3.591, 3.577, 3.566, 3.573, 3.590, 3.547, 3.611, 3.620, 3.552, 3.586, 3.581, 3.599, 3.601, 3.598, 3.545, 3.565, 3.559, 3.534, 3.541, 3.556, 3.625, 3.589, 3.533, 3.559, 3.555, 3.612, 3.584, 3.538, 3.662, 3.628, 3.824, 3.595, 3.678, 3.674, 3.578, 3.724, 3.574, 3.570, 3.554, 3.591, 3.556, 3.578, 3.567, 3.580, 3.571, 3.603, 3.586, 3.629, 3.569]
measure: far.unlit.gpu_median_ms 3.577
measure: far.unlit.gpu_least_ms 3.533
measure: far.unlit.gpu_p90_ms 3.628
measure: far.unlit.gpu_greatest_ms 3.824
measure: far.unlit.idle_median_ms 2.306
measure: far.unlit.idle_greatest_ms 3.290
measure: far.unlit.preparation_median_ms 5.288
measure: far.unlit.preparation_greatest_ms 6.504
measure: far.unlit.fillers_median 12
measure: far.unlit.fillers_least 10
measure: far.unlit.intervals_at_128_fillers 0
measure: away.unlit.warmed 1660
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [1.609, 1.577, 1.587, 1.587, 1.563, 1.569, 1.535, 1.614, 1.620, 1.608, 1.535, 1.565, 1.589, 1.591, 1.619, 1.558, 1.555, 1.554, 1.593, 1.586, 1.530, 1.547, 1.586, 1.581, 1.614, 1.522, 1.560, 1.549, 1.549, 1.556, 1.573, 1.566, 1.511, 1.589, 1.607, 1.606, 1.603, 1.552, 1.564, 1.591, 1.595, 1.607, 1.536, 1.603, 1.597, 1.615, 1.597, 1.515, 1.562, 1.584, 1.595, 1.545, 1.604, 1.591, 1.566, 1.545, 1.605, 1.556, 1.561, 1.534]
measure: away.unlit.gpu_median_ms 1.581
measure: away.unlit.gpu_least_ms 1.511
measure: away.unlit.gpu_p90_ms 1.608
measure: away.unlit.gpu_greatest_ms 1.620
measure: away.unlit.idle_median_ms 4.286
measure: away.unlit.idle_greatest_ms 5.469
measure: away.unlit.preparation_median_ms 5.255
measure: away.unlit.preparation_greatest_ms 6.435
measure: away.unlit.fillers_median 26
measure: away.unlit.fillers_least 23
measure: away.unlit.intervals_at_128_fillers 0
measure: near.lit.warmed 1406
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [5.856, 6.042, 5.995, 6.022, 6.016, 6.012, 6.031, 6.004, 6.011, 6.039, 6.018, 6.015, 6.038, 5.992, 6.014, 6.081, 6.003, 6.031, 6.006, 6.043, 6.016, 6.043, 5.958, 6.154, 6.098, 6.036, 6.150, 6.017, 5.996, 5.951, 6.034, 5.927, 6.019, 6.028, 5.996, 5.968, 6.018, 6.029, 6.015, 6.026, 6.012, 6.032, 6.018, 6.030, 6.024, 6.037, 6.026, 5.997, 6.039, 6.025, 6.056, 6.027, 6.029, 5.998, 6.038, 6.037, 6.056, 6.056, 6.069, 6.020]
measure: near.lit.gpu_median_ms 6.025
measure: near.lit.gpu_least_ms 5.856
measure: near.lit.gpu_p90_ms 6.056
measure: near.lit.gpu_greatest_ms 6.154
measure: near.lit.idle_median_ms 1.073
measure: near.lit.idle_greatest_ms 1.170
measure: near.lit.preparation_median_ms 5.290
measure: near.lit.preparation_greatest_ms 6.181
measure: near.lit.fillers_median 4
measure: near.lit.fillers_least 4
measure: near.lit.intervals_at_128_fillers 0
measure: far.lit.warmed 1671
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [3.692, 3.634, 3.697, 3.740, 3.668, 3.727, 3.715, 3.667, 3.705, 3.723, 3.710, 3.729, 3.710, 3.665, 3.681, 3.666, 3.664, 3.690, 3.730, 3.709, 3.717, 3.653, 3.704, 3.675, 3.696, 3.659, 3.695, 3.697, 3.710, 3.673, 3.654, 3.709, 3.681, 3.641, 3.697, 3.679, 3.651, 3.703, 3.716, 3.722, 3.674, 3.647, 3.700, 3.710, 3.712, 3.684, 3.700, 3.705, 3.685, 3.648, 3.702, 3.710, 3.684, 3.719, 3.704, 3.697, 3.682, 3.714, 3.625, 3.672]
measure: far.lit.gpu_median_ms 3.697
measure: far.lit.gpu_least_ms 3.625
measure: far.lit.gpu_p90_ms 3.719
measure: far.lit.gpu_greatest_ms 3.740
measure: far.lit.idle_median_ms 2.090
measure: far.lit.idle_greatest_ms 2.958
measure: far.lit.preparation_median_ms 5.222
measure: far.lit.preparation_greatest_ms 6.031
measure: far.lit.fillers_median 11
measure: far.lit.fillers_least 10
measure: far.lit.intervals_at_128_fillers 0
measure: away.lit.warmed 1667
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [1.661, 1.691, 1.677, 1.645, 1.661, 1.691, 1.670, 1.646, 1.676, 1.696, 1.656, 1.663, 1.685, 1.771, 1.747, 1.631, 1.683, 1.639, 1.720, 1.615, 1.684, 1.637, 1.684, 1.670, 1.706, 1.637, 1.663, 1.675, 1.647, 1.670, 1.633, 1.677, 1.629, 1.665, 1.689, 1.651, 1.716, 1.634, 1.636, 1.677, 1.664, 1.707, 1.647, 1.671, 1.654, 1.682, 1.642, 1.658, 1.696, 1.675, 1.645, 1.627, 1.672, 1.646, 1.664, 1.704, 1.663, 1.653, 1.661, 1.604]
measure: away.lit.gpu_median_ms 1.664
measure: away.lit.gpu_least_ms 1.604
measure: away.lit.gpu_p90_ms 1.704
measure: away.lit.gpu_greatest_ms 1.771
measure: away.lit.idle_median_ms 4.326
measure: away.lit.idle_greatest_ms 5.385
measure: away.lit.preparation_median_ms 5.478
measure: away.lit.preparation_greatest_ms 6.517
measure: away.lit.fillers_median 27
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 183.76s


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
measure: fillers.rounds 298
measure: fillers.sized_ms 0.137
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1653
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [3.416, 3.460, 3.433, 3.423, 3.457, 3.499, 3.487, 3.475, 3.451, 3.488, 3.497, 3.486, 3.419, 3.436, 3.418, 3.432, 3.487, 3.459, 3.443, 3.450, 3.483, 3.432, 3.400, 3.460, 3.425, 3.443, 3.456, 3.461, 3.456, 3.494, 3.432, 3.498, 3.435, 3.475, 3.481, 3.422, 3.421, 3.413, 3.418, 3.499, 3.475, 3.424, 3.471, 3.440, 3.473, 3.412, 3.437, 3.414, 3.478, 3.434, 3.486, 3.413, 3.448, 3.414, 3.490, 3.488, 3.423, 3.421, 3.422, 3.487]
measure: near.unlit.gpu_median_ms 3.450
measure: near.unlit.gpu_least_ms 3.400
measure: near.unlit.gpu_p90_ms 3.488
measure: near.unlit.gpu_greatest_ms 3.499
measure: near.unlit.idle_median_ms 2.417
measure: near.unlit.idle_greatest_ms 3.218
measure: near.unlit.preparation_median_ms 5.251
measure: near.unlit.preparation_greatest_ms 6.001
measure: near.unlit.fillers_median 13
measure: near.unlit.fillers_least 10
measure: near.unlit.intervals_at_128_fillers 0
measure: far.unlit.warmed 1678
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [3.999, 3.991, 3.955, 3.962, 3.897, 3.894, 3.934, 3.945, 3.907, 3.939, 3.959, 3.973, 3.934, 3.888, 3.940, 3.990, 3.908, 3.981, 3.892, 4.000, 3.893, 3.953, 3.947, 3.927, 3.952, 3.887, 3.967, 3.919, 3.921, 3.896, 3.904, 3.912, 3.994, 4.077, 3.955, 3.955, 3.985, 3.982, 3.904, 3.879, 3.946, 3.900, 3.885, 3.921, 3.901, 3.952, 3.886, 3.952, 3.890, 3.935, 3.976, 3.951, 3.924, 3.896, 3.967, 3.896, 3.963, 3.972, 3.991, 3.874]
measure: far.unlit.gpu_median_ms 3.940
measure: far.unlit.gpu_least_ms 3.874
measure: far.unlit.gpu_p90_ms 3.990
measure: far.unlit.gpu_greatest_ms 4.077
measure: far.unlit.idle_median_ms 1.795
measure: far.unlit.idle_greatest_ms 2.780
measure: far.unlit.preparation_median_ms 5.139
measure: far.unlit.preparation_greatest_ms 6.250
measure: far.unlit.fillers_median 9
measure: far.unlit.fillers_least 7
measure: far.unlit.intervals_at_128_fillers 0
measure: away.unlit.warmed 1663
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [1.539, 1.552, 1.560, 1.600, 1.594, 1.534, 1.598, 1.534, 1.533, 1.557, 1.541, 1.543, 1.564, 1.540, 1.603, 1.563, 1.532, 1.528, 1.551, 1.516, 1.536, 1.539, 1.558, 1.507, 1.604, 1.582, 1.598, 1.583, 1.508, 1.526, 1.556, 1.589, 1.551, 1.601, 1.628, 1.561, 1.537, 1.478, 1.596, 1.592, 1.532, 1.539, 1.535, 1.522, 1.605, 1.548, 1.548, 1.553, 1.591, 1.553, 1.542, 1.590, 1.589, 1.547, 1.595, 1.554, 1.575, 1.535, 1.620, 1.558]
measure: away.unlit.gpu_median_ms 1.553
measure: away.unlit.gpu_least_ms 1.478
measure: away.unlit.gpu_p90_ms 1.600
measure: away.unlit.gpu_greatest_ms 1.628
measure: away.unlit.idle_median_ms 4.297
measure: away.unlit.idle_greatest_ms 5.881
measure: away.unlit.preparation_median_ms 5.264
measure: away.unlit.preparation_greatest_ms 6.839
measure: away.unlit.fillers_median 26
measure: away.unlit.fillers_least 22
measure: away.unlit.intervals_at_128_fillers 0
measure: near.lit.warmed 1372
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [6.189, 6.177, 6.172, 6.190, 6.189, 6.179, 6.189, 6.215, 6.194, 6.221, 6.198, 6.216, 6.159, 6.189, 6.162, 6.169, 6.183, 6.225, 6.183, 6.177, 6.203, 6.198, 6.193, 6.212, 6.158, 6.210, 6.192, 6.205, 6.194, 6.207, 6.222, 6.226, 6.197, 6.203, 6.171, 6.187, 6.172, 6.202, 6.184, 6.149, 6.207, 6.180, 6.189, 6.240, 6.188, 6.205, 6.178, 6.188, 6.191, 6.184, 6.190, 6.239, 6.190, 6.176, 6.190, 6.156, 6.188, 6.166, 6.181, 6.191]
measure: near.lit.gpu_median_ms 6.190
measure: near.lit.gpu_least_ms 6.149
measure: near.lit.gpu_p90_ms 6.216
measure: near.lit.gpu_greatest_ms 6.240
measure: near.lit.idle_median_ms 1.082
measure: near.lit.idle_greatest_ms 1.236
measure: near.lit.preparation_median_ms 5.338
measure: near.lit.preparation_greatest_ms 6.041
measure: near.lit.fillers_median 4
measure: near.lit.fillers_least 4
measure: near.lit.intervals_at_128_fillers 0
measure: far.lit.warmed 1679
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [4.017, 4.015, 4.055, 4.080, 4.025, 4.018, 4.078, 4.053, 4.039, 4.196, 4.044, 4.041, 4.047, 4.044, 4.038, 4.061, 3.999, 4.057, 4.044, 4.050, 4.004, 4.039, 4.035, 4.014, 4.047, 4.006, 4.056, 4.039, 4.038, 4.046, 4.059, 4.035, 4.005, 4.015, 4.009, 4.024, 4.057, 4.054, 4.061, 4.020, 4.035, 4.028, 4.032, 4.061, 4.023, 3.998, 4.019, 4.022, 4.035, 4.006, 4.006, 4.022, 4.006, 4.050, 4.012, 4.048, 4.037, 4.033, 4.033, 4.043]
measure: far.lit.gpu_median_ms 4.037
measure: far.lit.gpu_least_ms 3.998
measure: far.lit.gpu_p90_ms 4.059
measure: far.lit.gpu_greatest_ms 4.196
measure: far.lit.idle_median_ms 1.721
measure: far.lit.idle_greatest_ms 2.660
measure: far.lit.preparation_median_ms 5.111
measure: far.lit.preparation_greatest_ms 6.019
measure: far.lit.fillers_median 8
measure: far.lit.fillers_least 7
measure: far.lit.intervals_at_128_fillers 0
measure: away.lit.warmed 1657
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [1.675, 1.670, 1.662, 1.676, 1.663, 1.633, 1.658, 1.690, 1.652, 1.671, 1.630, 1.679, 1.663, 1.652, 1.666, 1.677, 1.711, 1.704, 1.684, 1.692, 1.655, 1.651, 1.703, 1.664, 1.631, 1.649, 1.645, 1.617, 1.651, 1.690, 1.673, 1.619, 1.633, 1.649, 1.659, 1.661, 1.641, 1.692, 1.671, 1.682, 1.692, 1.700, 1.708, 1.652, 1.694, 1.678, 1.633, 1.670, 1.630, 1.731, 1.702, 1.650, 1.720, 1.711, 1.673, 1.700, 1.677, 1.711, 1.719, 1.703]
measure: away.lit.gpu_median_ms 1.671
measure: away.lit.gpu_least_ms 1.617
measure: away.lit.gpu_p90_ms 1.708
measure: away.lit.gpu_greatest_ms 1.731
measure: away.lit.idle_median_ms 4.342
measure: away.lit.idle_greatest_ms 5.108
measure: away.lit.preparation_median_ms 5.388
measure: away.lit.preparation_greatest_ms 6.281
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 183.76s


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
measure: fillers.rounds 259
measure: fillers.sized_ms 0.101
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1705
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [3.722, 3.731, 3.731, 3.718, 3.804, 3.709, 3.708, 3.755, 3.783, 3.717, 3.793, 3.710, 3.777, 3.726, 3.758, 3.781, 3.780, 3.775, 3.788, 3.732, 3.722, 3.720, 3.783, 3.791, 3.727, 3.735, 3.770, 3.719, 3.716, 3.698, 3.789, 3.779, 3.725, 3.743, 3.709, 3.719, 3.738, 3.713, 3.788, 3.959, 3.713, 3.919, 3.922, 3.724, 3.932, 3.714, 3.736, 3.732, 3.769, 3.786, 3.722, 3.724, 3.680, 3.755, 3.786, 3.744, 3.766, 3.736, 3.745, 3.780]
measure: near.unlit.gpu_median_ms 3.738
measure: near.unlit.gpu_least_ms 3.680
measure: near.unlit.gpu_p90_ms 3.791
measure: near.unlit.gpu_greatest_ms 3.959
measure: near.unlit.idle_median_ms 1.974
measure: near.unlit.idle_greatest_ms 3.243
measure: near.unlit.preparation_median_ms 5.126
measure: near.unlit.preparation_greatest_ms 6.529
measure: near.unlit.fillers_median 10
measure: near.unlit.fillers_least 8
measure: near.unlit.intervals_at_128_fillers 0
measure: far.unlit.warmed 1729
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [4.356, 4.397, 4.330, 4.355, 4.369, 4.450, 4.361, 4.369, 4.390, 4.336, 4.343, 4.345, 4.376, 4.404, 4.372, 4.349, 4.354, 4.404, 4.394, 4.329, 4.377, 4.331, 4.390, 4.369, 4.340, 4.372, 4.339, 4.339, 4.389, 4.396, 4.336, 4.377, 4.337, 4.352, 4.395, 4.383, 4.341, 4.334, 4.417, 4.350, 4.334, 4.360, 4.353, 4.357, 4.323, 4.357, 4.327, 4.336, 4.398, 4.314, 4.390, 4.306, 4.512, 4.411, 4.441, 4.508, 4.388, 4.381, 4.407, 4.378]
measure: far.unlit.gpu_median_ms 4.369
measure: far.unlit.gpu_least_ms 4.306
measure: far.unlit.gpu_p90_ms 4.407
measure: far.unlit.gpu_greatest_ms 4.512
measure: far.unlit.idle_median_ms 1.479
measure: far.unlit.idle_greatest_ms 2.253
measure: far.unlit.preparation_median_ms 5.233
measure: far.unlit.preparation_greatest_ms 5.996
measure: far.unlit.fillers_median 7
measure: far.unlit.fillers_least 4
measure: far.unlit.intervals_at_128_fillers 0
measure: away.unlit.warmed 1691
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [1.599, 1.552, 1.611, 1.560, 1.634, 1.550, 1.572, 1.576, 1.595, 1.593, 1.549, 1.617, 1.606, 1.584, 1.570, 1.539, 1.615, 1.541, 1.583, 1.551, 1.566, 1.543, 1.576, 1.562, 1.559, 1.562, 1.541, 1.563, 1.575, 1.528, 1.608, 1.547, 1.597, 1.533, 1.634, 1.558, 1.604, 1.608, 1.609, 1.587, 1.542, 1.598, 1.592, 1.567, 1.602, 1.560, 1.600, 1.599, 1.553, 1.706, 1.572, 1.543, 1.695, 1.540, 1.599, 1.588, 1.606, 1.581, 1.536, 1.555]
measure: away.unlit.gpu_median_ms 1.576
measure: away.unlit.gpu_least_ms 1.528
measure: away.unlit.gpu_p90_ms 1.611
measure: away.unlit.gpu_greatest_ms 1.706
measure: away.unlit.idle_median_ms 4.277
measure: away.unlit.idle_greatest_ms 5.103
measure: away.unlit.preparation_median_ms 5.291
measure: away.unlit.preparation_greatest_ms 6.157
measure: away.unlit.fillers_median 26
measure: away.unlit.fillers_least 23
measure: away.unlit.intervals_at_128_fillers 0
measure: near.lit.warmed 1332
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [6.453, 6.495, 6.483, 6.455, 6.483, 6.461, 6.448, 6.499, 6.463, 6.452, 6.496, 6.444, 6.457, 6.455, 6.464, 6.449, 6.475, 6.478, 6.491, 6.457, 6.471, 6.486, 6.449, 6.465, 6.467, 6.429, 6.455, 6.527, 6.462, 6.458, 6.481, 6.497, 6.461, 6.475, 6.474, 6.521, 6.467, 6.474, 6.515, 6.442, 6.456, 6.429, 6.483, 6.455, 6.410, 6.480, 6.444, 6.459, 6.444, 6.447, 6.474, 6.515, 6.457, 6.467, 6.435, 6.471, 6.477, 6.459, 6.473, 6.456]
measure: near.lit.gpu_median_ms 6.464
measure: near.lit.gpu_least_ms 6.410
measure: near.lit.gpu_p90_ms 6.496
measure: near.lit.gpu_greatest_ms 6.527
measure: near.lit.idle_median_ms 1.056
measure: near.lit.idle_greatest_ms 1.147
measure: near.lit.preparation_median_ms 5.543
measure: near.lit.preparation_greatest_ms 6.270
measure: near.lit.fillers_median 4
measure: near.lit.fillers_least 4
measure: near.lit.intervals_at_128_fillers 0
measure: far.lit.warmed 1729
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [4.498, 4.447, 4.457, 4.460, 4.465, 4.602, 4.524, 4.606, 4.556, 4.486, 4.517, 4.485, 4.486, 4.504, 4.484, 4.463, 4.465, 4.483, 4.475, 4.450, 4.488, 4.473, 4.448, 4.656, 4.480, 4.467, 4.468, 4.489, 4.483, 4.497, 4.430, 4.451, 4.489, 4.490, 4.463, 4.503, 4.441, 4.450, 4.444, 4.475, 4.505, 4.511, 4.487, 4.458, 4.466, 4.462, 4.478, 4.460, 4.467, 4.455, 4.407, 4.474, 4.485, 4.481, 4.411, 4.459, 4.447, 4.452, 4.665, 4.588]
measure: far.lit.gpu_median_ms 4.475
measure: far.lit.gpu_least_ms 4.407
measure: far.lit.gpu_p90_ms 4.524
measure: far.lit.gpu_greatest_ms 4.665
measure: far.lit.idle_median_ms 1.245
measure: far.lit.idle_greatest_ms 2.208
measure: far.lit.preparation_median_ms 5.219
measure: far.lit.preparation_greatest_ms 6.267
measure: far.lit.fillers_median 6
measure: far.lit.fillers_least 4
measure: far.lit.intervals_at_128_fillers 0
measure: away.lit.warmed 1683
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [1.690, 1.710, 1.685, 1.672, 1.706, 1.653, 1.662, 1.659, 1.704, 1.670, 1.660, 1.631, 1.675, 1.715, 1.676, 1.679, 1.662, 1.698, 1.641, 1.651, 1.650, 1.681, 1.687, 1.664, 1.637, 1.720, 1.700, 1.649, 1.677, 1.663, 1.643, 1.686, 1.700, 1.690, 1.637, 1.689, 1.658, 1.672, 1.679, 1.644, 1.638, 1.695, 1.702, 1.690, 1.704, 1.657, 1.672, 1.663, 1.652, 1.694, 1.683, 1.679, 1.644, 1.677, 1.644, 1.873, 1.724, 1.698, 1.674, 1.651]
measure: away.lit.gpu_median_ms 1.676
measure: away.lit.gpu_least_ms 1.631
measure: away.lit.gpu_p90_ms 1.704
measure: away.lit.gpu_greatest_ms 1.873
measure: away.lit.idle_median_ms 4.141
measure: away.lit.idle_greatest_ms 5.016
measure: away.lit.preparation_median_ms 5.294
measure: away.lit.preparation_greatest_ms 6.288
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 183.78s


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
measure: fillers.rounds 249
measure: fillers.sized_ms 0.115
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1708
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [3.703, 3.784, 3.751, 3.791, 3.773, 3.783, 3.778, 3.722, 3.722, 3.783, 3.785, 3.732, 3.717, 3.781, 3.801, 3.719, 3.772, 3.781, 3.801, 3.790, 3.764, 3.777, 3.752, 3.783, 3.826, 3.888, 3.773, 3.782, 3.760, 3.760, 3.730, 3.729, 3.703, 3.771, 3.794, 3.791, 3.715, 3.717, 3.724, 3.728, 3.721, 3.713, 3.767, 3.733, 3.788, 3.726, 3.775, 3.776, 3.727, 3.707, 3.730, 3.799, 3.714, 3.789, 3.710, 3.708, 3.732, 3.728, 3.731, 3.733]
measure: near.unlit.gpu_median_ms 3.760
measure: near.unlit.gpu_least_ms 3.703
measure: near.unlit.gpu_p90_ms 3.791
measure: near.unlit.gpu_greatest_ms 3.888
measure: near.unlit.idle_median_ms 1.961
measure: near.unlit.idle_greatest_ms 2.767
measure: near.unlit.preparation_median_ms 5.167
measure: near.unlit.preparation_greatest_ms 6.006
measure: near.unlit.fillers_median 10
measure: near.unlit.fillers_least 9
measure: near.unlit.intervals_at_128_fillers 0
measure: far.unlit.warmed 1733
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [4.403, 4.356, 4.333, 4.365, 4.335, 4.402, 4.342, 4.400, 4.349, 4.325, 4.325, 4.374, 4.369, 4.364, 4.336, 4.364, 4.390, 4.441, 4.350, 4.338, 4.374, 4.347, 4.342, 4.359, 4.358, 4.338, 4.356, 4.361, 4.408, 4.338, 4.336, 4.402, 4.422, 4.344, 4.359, 4.397, 4.401, 4.394, 4.348, 4.372, 4.339, 4.356, 4.368, 4.337, 4.326, 4.380, 4.354, 4.431, 4.395, 4.381, 4.358, 4.366, 4.348, 4.347, 4.309, 4.412, 4.406, 4.416, 4.395, 4.416]
measure: far.unlit.gpu_median_ms 4.361
measure: far.unlit.gpu_least_ms 4.309
measure: far.unlit.gpu_p90_ms 4.408
measure: far.unlit.gpu_greatest_ms 4.441
measure: far.unlit.idle_median_ms 1.275
measure: far.unlit.idle_greatest_ms 1.966
measure: far.unlit.preparation_median_ms 5.019
measure: far.unlit.preparation_greatest_ms 5.716
measure: far.unlit.fillers_median 6
measure: far.unlit.fillers_least 4
measure: far.unlit.intervals_at_128_fillers 0
measure: away.unlit.warmed 1683
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [1.557, 1.631, 1.605, 1.566, 1.580, 1.587, 1.572, 1.597, 1.617, 1.605, 1.618, 1.562, 1.594, 1.589, 1.575, 1.623, 1.590, 1.538, 1.561, 1.600, 1.546, 1.578, 1.601, 1.605, 1.635, 1.587, 1.608, 1.604, 1.600, 1.595, 1.556, 1.606, 1.570, 1.553, 1.536, 1.607, 1.599, 1.556, 1.545, 1.640, 1.693, 1.537, 1.603, 1.601, 1.575, 1.757, 1.596, 1.536, 1.551, 1.593, 1.609, 1.532, 1.599, 1.608, 1.567, 1.610, 1.639, 1.553, 1.675, 1.529]
measure: away.unlit.gpu_median_ms 1.595
measure: away.unlit.gpu_least_ms 1.529
measure: away.unlit.gpu_p90_ms 1.631
measure: away.unlit.gpu_greatest_ms 1.757
measure: away.unlit.idle_median_ms 4.202
measure: away.unlit.idle_greatest_ms 5.307
measure: away.unlit.preparation_median_ms 5.275
measure: away.unlit.preparation_greatest_ms 6.395
measure: away.unlit.fillers_median 28
measure: away.unlit.fillers_least 24
measure: away.unlit.intervals_at_128_fillers 0
measure: near.lit.warmed 1332
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [6.443, 6.431, 6.479, 6.436, 6.465, 6.442, 6.360, 6.462, 6.435, 6.497, 6.491, 6.425, 6.442, 6.439, 6.495, 6.486, 6.467, 6.478, 6.479, 6.458, 6.493, 6.464, 6.451, 6.505, 6.467, 6.548, 6.487, 6.523, 6.427, 6.477, 6.432, 6.460, 6.475, 6.497, 6.465, 6.472, 6.454, 6.464, 6.470, 6.481, 6.486, 6.464, 6.462, 6.477, 6.467, 6.466, 6.465, 6.479, 6.483, 6.498, 6.457, 6.447, 6.464, 6.482, 6.477, 6.478, 6.472, 6.499, 6.456, 6.474]
measure: near.lit.gpu_median_ms 6.467
measure: near.lit.gpu_least_ms 6.360
measure: near.lit.gpu_p90_ms 6.497
measure: near.lit.gpu_greatest_ms 6.548
measure: near.lit.idle_median_ms 1.053
measure: near.lit.idle_greatest_ms 1.172
measure: near.lit.preparation_median_ms 5.424
measure: near.lit.preparation_greatest_ms 6.017
measure: near.lit.fillers_median 4
measure: near.lit.fillers_least 4
measure: near.lit.intervals_at_128_fillers 0
measure: far.lit.warmed 1732
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [4.438, 4.502, 4.471, 4.470, 4.453, 4.479, 4.470, 4.464, 4.501, 4.445, 4.424, 4.501, 4.477, 4.510, 4.505, 4.494, 4.492, 4.464, 4.519, 4.524, 4.488, 4.507, 4.475, 4.489, 4.536, 4.481, 4.574, 4.560, 4.522, 4.464, 4.526, 4.559, 4.491, 4.522, 4.518, 4.554, 4.493, 4.471, 4.580, 4.486, 4.528, 4.500, 4.507, 4.503, 4.498, 4.569, 4.526, 4.513, 4.430, 4.498, 4.502, 4.474, 4.465, 4.476, 4.518, 4.632, 4.532, 4.491, 4.516, 4.746]
measure: far.lit.gpu_median_ms 4.501
measure: far.lit.gpu_least_ms 4.424
measure: far.lit.gpu_p90_ms 4.559
measure: far.lit.gpu_greatest_ms 4.746
measure: far.lit.idle_median_ms 1.261
measure: far.lit.idle_greatest_ms 3.479
measure: far.lit.preparation_median_ms 5.243
measure: far.lit.preparation_greatest_ms 5.704
measure: far.lit.fillers_median 6
measure: far.lit.fillers_least 4
measure: far.lit.intervals_at_128_fillers 0
measure: away.lit.warmed 1687
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [1.693, 1.681, 1.703, 1.682, 1.670, 1.681, 1.669, 1.643, 1.662, 1.705, 1.671, 1.712, 1.672, 1.701, 1.676, 1.669, 1.592, 1.676, 1.698, 1.684, 1.648, 1.673, 1.669, 1.668, 1.668, 1.702, 1.663, 1.683, 1.657, 1.663, 1.673, 1.662, 1.698, 1.712, 1.649, 1.660, 1.711, 1.659, 1.724, 1.655, 1.705, 1.658, 1.665, 1.647, 1.663, 1.699, 1.668, 1.661, 1.663, 1.670, 1.641, 1.681, 1.675, 1.702, 1.686, 1.626, 1.676, 1.655, 1.728, 1.662]
measure: away.lit.gpu_median_ms 1.671
measure: away.lit.gpu_least_ms 1.592
measure: away.lit.gpu_p90_ms 1.705
measure: away.lit.gpu_greatest_ms 1.728
measure: away.lit.idle_median_ms 4.075
measure: away.lit.idle_greatest_ms 4.901
measure: away.lit.preparation_median_ms 5.199
measure: away.lit.preparation_greatest_ms 6.103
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 183.78s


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
measure: fillers.rounds 369
measure: fillers.sized_ms 0.169
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1618
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [3.488, 3.430, 3.429, 3.480, 3.451, 3.422, 3.475, 3.466, 3.476, 3.439, 3.432, 3.466, 3.458, 3.460, 3.460, 3.484, 3.438, 3.534, 3.451, 3.451, 3.440, 3.449, 3.432, 3.465, 3.545, 3.504, 3.473, 3.501, 3.468, 3.570, 3.536, 3.446, 3.514, 3.486, 3.517, 3.389, 3.476, 3.420, 3.474, 3.442, 3.500, 3.449, 3.487, 3.570, 3.754, 3.441, 3.467, 3.417, 3.440, 3.459, 3.443, 3.438, 3.455, 3.429, 3.441, 3.472, 3.449, 3.451, 3.426, 3.432]
measure: near.unlit.gpu_median_ms 3.459
measure: near.unlit.gpu_least_ms 3.389
measure: near.unlit.gpu_p90_ms 3.517
measure: near.unlit.gpu_greatest_ms 3.754
measure: near.unlit.idle_median_ms 2.531
measure: near.unlit.idle_greatest_ms 3.790
measure: near.unlit.preparation_median_ms 5.263
measure: near.unlit.preparation_greatest_ms 6.891
measure: near.unlit.fillers_median 12
measure: near.unlit.fillers_least 9
measure: near.unlit.intervals_at_128_fillers 0
measure: far.unlit.warmed 1659
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [3.924, 3.909, 3.894, 3.972, 3.937, 3.908, 3.912, 3.878, 3.928, 3.903, 3.914, 3.964, 3.945, 3.924, 3.924, 3.982, 3.988, 3.967, 3.899, 3.879, 3.908, 3.943, 3.968, 3.912, 3.886, 3.949, 3.962, 3.909, 3.984, 3.889, 3.900, 3.918, 3.949, 3.893, 3.969, 3.901, 3.928, 3.916, 3.928, 3.924, 3.920, 3.924, 3.919, 3.901, 3.910, 3.963, 3.898, 3.930, 3.891, 3.899, 3.906, 3.881, 3.869, 3.910, 3.932, 3.953, 3.947, 3.945, 3.969, 3.904]
measure: far.unlit.gpu_median_ms 3.920
measure: far.unlit.gpu_least_ms 3.869
measure: far.unlit.gpu_p90_ms 3.968
measure: far.unlit.gpu_greatest_ms 3.988
measure: far.unlit.idle_median_ms 1.980
measure: far.unlit.idle_greatest_ms 3.006
measure: far.unlit.preparation_median_ms 5.189
measure: far.unlit.preparation_greatest_ms 6.315
measure: far.unlit.fillers_median 9
measure: far.unlit.fillers_least 7
measure: far.unlit.intervals_at_128_fillers 0
measure: away.unlit.warmed 1606
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [1.558, 1.603, 1.610, 1.631, 1.573, 1.603, 1.600, 1.595, 1.602, 1.613, 1.599, 1.582, 1.672, 1.598, 1.651, 1.677, 1.632, 1.625, 1.726, 1.720, 1.734, 1.652, 1.633, 1.675, 1.657, 1.627, 1.594, 1.736, 1.611, 1.748, 1.636, 1.635, 1.604, 1.710, 1.645, 1.632, 1.613, 1.661, 1.643, 1.650, 1.651, 1.640, 1.627, 1.748, 1.790, 1.632, 1.645, 1.633, 1.629, 1.752, 1.635, 1.695, 1.607, 1.631, 1.629, 1.617, 1.606, 1.613, 1.606, 1.632]
measure: away.unlit.gpu_median_ms 1.632
measure: away.unlit.gpu_least_ms 1.558
measure: away.unlit.gpu_p90_ms 1.726
measure: away.unlit.gpu_greatest_ms 1.790
measure: away.unlit.idle_median_ms 4.927
measure: away.unlit.idle_greatest_ms 5.924
measure: away.unlit.preparation_median_ms 5.910
measure: away.unlit.preparation_greatest_ms 7.078
measure: away.unlit.fillers_median 29
measure: away.unlit.fillers_least 25
measure: away.unlit.intervals_at_128_fillers 0
measure: near.lit.warmed 1350
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [6.195, 6.215, 6.192, 6.197, 6.197, 6.215, 6.226, 6.221, 6.247, 6.242, 6.189, 6.199, 6.196, 6.164, 6.228, 6.199, 6.195, 6.260, 6.218, 6.225, 6.233, 6.204, 6.201, 6.219, 6.197, 6.221, 6.205, 6.229, 6.228, 6.193, 6.176, 6.237, 6.210, 6.215, 6.199, 6.214, 6.212, 6.213, 6.223, 6.214, 6.231, 6.188, 6.211, 6.231, 6.229, 6.178, 6.212, 6.196, 6.230, 6.218, 6.176, 6.208, 6.203, 6.209, 6.214, 6.190, 6.171, 6.202, 6.190, 6.214]
measure: near.lit.gpu_median_ms 6.212
measure: near.lit.gpu_least_ms 6.164
measure: near.lit.gpu_p90_ms 6.231
measure: near.lit.gpu_greatest_ms 6.260
measure: near.lit.idle_median_ms 1.190
measure: near.lit.idle_greatest_ms 1.288
measure: near.lit.preparation_median_ms 5.485
measure: near.lit.preparation_greatest_ms 5.974
measure: near.lit.fillers_median 4
measure: near.lit.fillers_least 4
measure: near.lit.intervals_at_128_fillers 0
measure: far.lit.warmed 1661
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [4.064, 4.042, 4.020, 4.061, 4.060, 4.017, 4.027, 4.019, 4.007, 4.041, 4.021, 4.011, 4.032, 4.025, 4.005, 4.050, 4.053, 4.049, 4.033, 4.015, 4.030, 4.015, 3.997, 4.033, 4.035, 4.049, 4.016, 4.059, 3.994, 4.049, 4.049, 3.999, 4.048, 4.013, 4.040, 4.052, 3.969, 4.074, 4.020, 4.014, 4.011, 4.020, 4.026, 4.049, 4.034, 4.048, 4.039, 4.016, 4.048, 4.048, 4.058, 4.013, 4.020, 4.026, 4.024, 4.018, 4.075, 4.039, 4.037, 4.049]
measure: far.lit.gpu_median_ms 4.033
measure: far.lit.gpu_least_ms 3.969
measure: far.lit.gpu_p90_ms 4.058
measure: far.lit.gpu_greatest_ms 4.075
measure: far.lit.idle_median_ms 2.033
measure: far.lit.idle_greatest_ms 2.625
measure: far.lit.preparation_median_ms 5.325
measure: far.lit.preparation_greatest_ms 5.954
measure: far.lit.fillers_median 9
measure: far.lit.fillers_least 7
measure: far.lit.intervals_at_128_fillers 0
measure: away.lit.warmed 1627
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [1.652, 1.720, 1.730, 1.777, 1.667, 1.696, 1.705, 1.702, 1.648, 1.687, 1.698, 1.678, 1.663, 1.713, 1.639, 1.674, 1.734, 1.661, 1.677, 1.740, 1.707, 1.679, 1.666, 1.660, 1.635, 1.669, 1.696, 1.602, 1.639, 1.662, 1.640, 1.655, 1.653, 1.682, 1.669, 1.693, 1.716, 1.667, 1.667, 1.679, 1.675, 1.665, 1.689, 1.684, 1.674, 1.696, 1.717, 1.758, 1.769, 1.672, 1.700, 1.757, 1.676, 1.640, 1.763, 1.656, 1.682, 1.654, 1.673, 1.638]
measure: away.lit.gpu_median_ms 1.677
measure: away.lit.gpu_least_ms 1.602
measure: away.lit.gpu_p90_ms 1.734
measure: away.lit.gpu_greatest_ms 1.777
measure: away.lit.idle_median_ms 4.569
measure: away.lit.idle_greatest_ms 6.060
measure: away.lit.preparation_median_ms 5.565
measure: away.lit.preparation_greatest_ms 7.139
measure: away.lit.fillers_median 24
measure: away.lit.fillers_least 21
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 183.82s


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
measure: fillers.rounds 410
measure: fillers.sized_ms 0.190
test gpu::scene::the_fields_frame_at_each_station has been running for over 60 seconds
measure: near.unlit.warmed 1643
measure: near.unlit.frames_timed 60
measure: near.unlit.frames_untimed 0
measure: near.unlit.gpu_ms [3.240, 3.238, 3.288, 3.254, 3.246, 3.286, 3.239, 3.286, 3.287, 3.222, 3.299, 3.256, 3.240, 3.233, 3.296, 3.243, 3.249, 3.261, 3.220, 3.315, 3.240, 3.320, 3.218, 3.230, 3.216, 3.295, 3.246, 3.320, 3.250, 3.230, 3.299, 3.288, 3.246, 3.242, 3.233, 3.295, 3.263, 3.293, 3.318, 3.225, 3.243, 3.237, 3.279, 3.286, 3.240, 3.274, 3.269, 3.244, 3.303, 3.289, 3.304, 3.294, 3.285, 3.244, 3.298, 3.316, 3.240, 3.266, 3.298, 3.313]
measure: near.unlit.gpu_median_ms 3.263
measure: near.unlit.gpu_least_ms 3.216
measure: near.unlit.gpu_p90_ms 3.304
measure: near.unlit.gpu_greatest_ms 3.320
measure: near.unlit.idle_median_ms 2.725
measure: near.unlit.idle_greatest_ms 3.523
measure: near.unlit.preparation_median_ms 5.267
measure: near.unlit.preparation_greatest_ms 6.025
measure: near.unlit.fillers_median 12
measure: near.unlit.fillers_least 11
measure: near.unlit.intervals_at_128_fillers 0
measure: far.unlit.warmed 1662
measure: far.unlit.frames_timed 60
measure: far.unlit.frames_untimed 0
measure: far.unlit.gpu_ms [3.628, 3.570, 3.554, 3.572, 3.570, 3.562, 3.623, 3.601, 3.580, 3.610, 3.600, 3.692, 3.611, 3.620, 3.587, 3.556, 3.550, 3.540, 3.566, 3.612, 3.558, 3.579, 3.618, 3.588, 3.621, 3.559, 3.546, 3.589, 3.652, 3.541, 3.636, 3.579, 3.574, 3.592, 3.626, 3.632, 3.609, 3.556, 3.585, 3.571, 3.618, 3.584, 3.555, 3.587, 3.582, 3.555, 3.562, 3.590, 3.589, 3.580, 3.555, 3.558, 3.551, 3.555, 3.609, 3.568, 3.560, 3.543, 3.564, 3.547]
measure: far.unlit.gpu_median_ms 3.580
measure: far.unlit.gpu_least_ms 3.540
measure: far.unlit.gpu_p90_ms 3.623
measure: far.unlit.gpu_greatest_ms 3.692
measure: far.unlit.idle_median_ms 2.284
measure: far.unlit.idle_greatest_ms 3.035
measure: far.unlit.preparation_median_ms 5.144
measure: far.unlit.preparation_greatest_ms 5.908
measure: far.unlit.fillers_median 10
measure: far.unlit.fillers_least 9
measure: far.unlit.intervals_at_128_fillers 0
measure: away.unlit.warmed 1647
measure: away.unlit.frames_timed 60
measure: away.unlit.frames_untimed 0
measure: away.unlit.gpu_ms [1.632, 1.552, 1.540, 1.529, 1.538, 1.533, 1.609, 1.600, 1.607, 1.562, 1.605, 1.616, 1.610, 1.599, 1.555, 1.546, 1.596, 1.555, 1.606, 1.604, 1.571, 1.555, 1.603, 1.537, 1.601, 1.576, 1.595, 1.569, 1.582, 1.535, 1.506, 1.537, 1.610, 1.523, 1.526, 1.541, 1.558, 1.579, 1.606, 1.514, 1.548, 1.553, 1.558, 1.567, 1.543, 1.527, 1.599, 1.545, 1.601, 1.611, 1.602, 1.594, 1.602, 1.531, 1.524, 1.596, 1.510, 1.595, 1.600, 1.619]
measure: away.unlit.gpu_median_ms 1.571
measure: away.unlit.gpu_least_ms 1.506
measure: away.unlit.gpu_p90_ms 1.609
measure: away.unlit.gpu_greatest_ms 1.632
measure: away.unlit.idle_median_ms 4.374
measure: away.unlit.idle_greatest_ms 5.239
measure: away.unlit.preparation_median_ms 5.242
measure: away.unlit.preparation_greatest_ms 6.062
measure: away.unlit.fillers_median 22
measure: away.unlit.fillers_least 20
measure: away.unlit.intervals_at_128_fillers 0
measure: near.lit.warmed 1377
measure: near.lit.frames_timed 60
measure: near.lit.frames_untimed 0
measure: near.lit.gpu_ms [6.024, 5.976, 6.003, 6.030, 6.012, 6.008, 5.975, 5.996, 6.005, 6.010, 5.992, 6.031, 6.184, 6.080, 6.019, 6.137, 6.004, 5.987, 6.194, 5.974, 6.030, 5.999, 5.999, 5.954, 6.017, 6.014, 6.009, 6.037, 5.971, 6.040, 6.020, 6.005, 5.995, 5.990, 5.979, 6.019, 6.009, 5.977, 6.013, 6.014, 6.012, 6.021, 6.016, 6.013, 6.034, 6.007, 6.042, 6.010, 6.013, 6.027, 6.018, 5.989, 6.011, 6.039, 6.034, 5.999, 5.983, 6.002, 5.979, 6.018]
measure: near.lit.gpu_median_ms 6.012
measure: near.lit.gpu_least_ms 5.954
measure: near.lit.gpu_p90_ms 6.039
measure: near.lit.gpu_greatest_ms 6.194
measure: near.lit.idle_median_ms 1.262
measure: near.lit.idle_greatest_ms 1.371
measure: near.lit.preparation_median_ms 5.379
measure: near.lit.preparation_greatest_ms 6.113
measure: near.lit.fillers_median 4
measure: near.lit.fillers_least 4
measure: near.lit.intervals_at_128_fillers 0
measure: far.lit.warmed 1657
measure: far.lit.frames_timed 60
measure: far.lit.frames_untimed 0
measure: far.lit.gpu_ms [3.634, 3.701, 3.670, 3.692, 3.705, 3.658, 3.681, 3.673, 3.704, 3.649, 3.682, 3.688, 3.680, 3.684, 3.712, 3.695, 3.726, 3.688, 3.725, 3.652, 3.663, 3.698, 3.640, 3.683, 3.679, 3.696, 3.668, 3.709, 3.713, 3.677, 3.652, 3.681, 3.667, 3.685, 3.698, 3.680, 3.663, 3.684, 3.686, 3.680, 3.658, 3.685, 3.678, 3.683, 3.697, 3.664, 3.657, 3.676, 3.698, 3.745, 3.683, 3.672, 3.653, 3.720, 3.680, 3.684, 3.701, 3.721, 3.679, 3.662]
measure: far.lit.gpu_median_ms 3.683
measure: far.lit.gpu_least_ms 3.634
measure: far.lit.gpu_p90_ms 3.712
measure: far.lit.gpu_greatest_ms 3.745
measure: far.lit.idle_median_ms 2.334
measure: far.lit.idle_greatest_ms 2.980
measure: far.lit.preparation_median_ms 5.234
measure: far.lit.preparation_greatest_ms 5.903
measure: far.lit.fillers_median 10
measure: far.lit.fillers_least 8
measure: far.lit.intervals_at_128_fillers 0
measure: away.lit.warmed 1653
measure: away.lit.frames_timed 60
measure: away.lit.frames_untimed 0
measure: away.lit.gpu_ms [1.655, 1.646, 1.690, 1.612, 1.639, 1.645, 1.665, 1.655, 1.665, 1.653, 1.645, 1.656, 1.670, 1.649, 1.693, 1.639, 1.596, 1.651, 1.679, 1.654, 1.662, 1.663, 1.660, 1.711, 1.669, 1.646, 1.648, 1.700, 1.629, 1.627, 1.664, 1.663, 1.673, 1.660, 1.648, 1.671, 1.629, 1.689, 1.681, 1.697, 1.712, 1.662, 1.652, 1.664, 1.669, 1.652, 1.673, 1.658, 1.676, 1.682, 1.662, 1.655, 1.671, 1.679, 1.683, 1.669, 1.655, 1.664, 1.655, 1.664]
measure: away.lit.gpu_median_ms 1.662
measure: away.lit.gpu_least_ms 1.596
measure: away.lit.gpu_p90_ms 1.689
measure: away.lit.gpu_greatest_ms 1.712
measure: away.lit.idle_median_ms 4.260
measure: away.lit.idle_greatest_ms 5.127
measure: away.lit.preparation_median_ms 5.199
measure: away.lit.preparation_greatest_ms 6.096
measure: away.lit.fillers_median 21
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 183.80s
```
