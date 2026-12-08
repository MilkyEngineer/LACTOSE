# gpu-cost under moltenvk, apple-m1, 2026-12-08

Ten thousand indexed draws as draws, as one multi-draw and as one indirect draw over a compacted index buffer, record and submit apart with each one's thread and the render pass's GPU time by timestamps; 96 pipelines source-cold, specialisation-cold and from a reloaded cache, with the hit bits. Threshold: none: recorded (milestone 2 plan, section 4; verification rows 15 and 34, and the plan's decision 5.7).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 4 frame workers, the default executor's |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `LACTOSE_GPU_SHADERS=target/measure/shaders/shaders LACTOSE_MEASURE_SALTED=target/measure/gpu-cost/salted-moltenvk/shaders cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=gpu::cost_of_draws_and_pipelines)'` |
| Load average | 3.38 5.25 4.88 before, 3.38 5.25 4.88 after |
| Device | Apple M1, vendor 0x106b, device 0x1b020207 |
| Driver | MoltenVK 1.4.2, driver version 0.2.2210, `--driver moltenvk` |
| Vulkan | the device's API 1.4.357, the instance's 1.4.363 |
| Loader | the Vulkan SDK 1.4.363.1's |
| Validation | off: no layer loaded, as `vulkaninfo` under the same environment lists none; the loader's implicit and explicit layer paths an empty directory (`VK_IMPLICIT_LAYER_PATH`, `VK_LAYER_PATH`) and no loader settings file in reach; no Metal API or shader validation |
| Presentation | none: the run makes no surface and presents nothing, so it has no present mode and reads no display's refresh rate |
| Ring memory | type 1 of 3, DEVICE_LOCAL + HOST_VISIBLE + HOST_COHERENT + HOST_CACHED (0x000f): the first `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the buffer's own memory-type bits unreported |
| Environment | `DYLD_FALLBACK_LIBRARY_PATH=<sdk>/lib`, `VK_DRIVER_FILES=<sdk>/share/vulkan/icd.d/MoltenVK_icd.json`, `VK_IMPLICIT_LAYER_PATH=target/measure/no-layers`, `VK_LAYER_PATH=target/measure/no-layers`, `XDG_CONFIG_HOME=target/measure/no-layers`, `XDG_DATA_HOME=target/measure/no-layers`, `XDG_CONFIG_DIRS=target/measure/no-layers`, `XDG_DATA_DIRS=target/measure/no-layers`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1` |

## Figures

| Figure | Value |
|---|---|
| `device.backend` | vulkan |
| `device.adapter` | Apple M1 |
| `device.driver` | MoltenVK 1.4.2 |
| `device.coherent_host_memory` | true |
| `draws.count` | 10000 |
| `timestamps.valid_bits` | 64 |
| `draws.record_thread` | record |
| `draws.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `draws.record.p50_us` | 311.8 |
| `draws.record.p99_us` | 353.0 |
| `draws.record.max_us` | 353.0 |
| `draws.submit.p50_us` | 783.3 |
| `draws.submit.p99_us` | 869.6 |
| `draws.submit.max_us` | 869.6 |
| `draws.gpu.p50_us` | 1818.5 |
| `draws.gpu.p99_us` | 1948.5 |
| `draws.gpu.max_us` | 1948.5 |
| `draws.gpu_past_host_rounds` | 0 |
| `multi_draw.record_thread` | record |
| `multi_draw.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `multi_draw.record.p50_us` | 2.6 |
| `multi_draw.record.p99_us` | 7.7 |
| `multi_draw.record.max_us` | 7.7 |
| `multi_draw.submit.p50_us` | 832.5 |
| `multi_draw.submit.p99_us` | 1060.8 |
| `multi_draw.submit.max_us` | 1060.8 |
| `multi_draw.gpu.p50_us` | 1985.4 |
| `multi_draw.gpu.p99_us` | 2204.6 |
| `multi_draw.gpu.max_us` | 2204.6 |
| `multi_draw.gpu_past_host_rounds` | 0 |
| `compacted.record_thread` | record |
| `compacted.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `compacted.record.p50_us` | 3.2 |
| `compacted.record.p99_us` | 12.9 |
| `compacted.record.max_us` | 12.9 |
| `compacted.submit.p50_us` | 82.2 |
| `compacted.submit.p99_us` | 191.3 |
| `compacted.submit.max_us` | 191.3 |
| `compacted.gpu.p50_us` | 512.3 |
| `compacted.gpu.p99_us` | 854.2 |
| `compacted.gpu.max_us` | 854.2 |
| `compacted.gpu_past_host_rounds` | 0 |
| `clear.record_thread` | record |
| `clear.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `clear.record.p50_us` | 2.1 |
| `clear.record.p99_us` | 2.4 |
| `clear.record.max_us` | 2.4 |
| `clear.submit.p50_us` | 68.1 |
| `clear.submit.p99_us` | 80.8 |
| `clear.submit.max_us` | 80.8 |
| `clear.gpu.p50_us` | 555.4 |
| `clear.gpu.p99_us` | 730.2 |
| `clear.gpu.max_us` | 730.2 |
| `clear.gpu_past_host_rounds` | 0 |
| `draws.rounds` | 50 |
| `source_cold.salt` | 1215713 |
| `source_cold.pipelines` | 96 |
| `source_cold.stage_hits` | 0 |
| `source_cold.stage_misses` | 192 |
| `source_cold.total_us` | 1510345.5 |
| `source_cold.each.p50_us` | 14372.0 |
| `source_cold.each.p99_us` | 31939.5 |
| `source_cold.each.max_us` | 43532.2 |
| `specialisation_cold.salt` | 2092061167 |
| `specialisation_cold.salt_source` | the empty hash of a std `RandomState` |
| `cold.means` | missed by the Vulkan pipeline cache; Metal's per-user shader cache below it is not seen, and under KosmicKrisp its hits count as misses |
| `specialisation_cold.pipelines` | 96 |
| `specialisation_cold.stage_hits` | 192 |
| `specialisation_cold.stage_misses` | 0 |
| `specialisation_cold.total_us` | 289645.9 |
| `specialisation_cold.each.p50_us` | 2611.0 |
| `specialisation_cold.each.p99_us` | 4954.7 |
| `specialisation_cold.each.max_us` | 4969.1 |
| `reloaded.cache_bytes` | 1500045 |
| `reloaded.cache_start` | Loaded |
| `reloaded.pipelines` | 96 |
| `reloaded.stage_hits` | 192 |
| `reloaded.stage_misses` | 0 |
| `reloaded.total_us` | 10756.9 |
| `reloaded.each.p50_us` | 105.5 |
| `reloaded.each.p99_us` | 165.9 |
| `reloaded.each.max_us` | 280.3 |
| `reloaded.of` | source_cold |

## Output

```text

running 1 test
measure: device.backend vulkan
measure: device.adapter Apple M1
measure: device.driver MoltenVK 1.4.2
measure: device.coherent_host_memory true
measure: draws.count 10000
measure: timestamps.valid_bits 64
measure: draws.record_thread record
measure: draws.submit_thread gpu::cost_of_draws_and_pipelines
measure: draws.record.p50_us 311.8
measure: draws.record.p99_us 353.0
measure: draws.record.max_us 353.0
measure: draws.submit.p50_us 783.3
measure: draws.submit.p99_us 869.6
measure: draws.submit.max_us 869.6
measure: draws.gpu.p50_us 1818.5
measure: draws.gpu.p99_us 1948.5
measure: draws.gpu.max_us 1948.5
measure: draws.gpu_past_host_rounds 0
measure: multi_draw.record_thread record
measure: multi_draw.submit_thread gpu::cost_of_draws_and_pipelines
measure: multi_draw.record.p50_us 2.6
measure: multi_draw.record.p99_us 7.7
measure: multi_draw.record.max_us 7.7
measure: multi_draw.submit.p50_us 832.5
measure: multi_draw.submit.p99_us 1060.8
measure: multi_draw.submit.max_us 1060.8
measure: multi_draw.gpu.p50_us 1985.4
measure: multi_draw.gpu.p99_us 2204.6
measure: multi_draw.gpu.max_us 2204.6
measure: multi_draw.gpu_past_host_rounds 0
measure: compacted.record_thread record
measure: compacted.submit_thread gpu::cost_of_draws_and_pipelines
measure: compacted.record.p50_us 3.2
measure: compacted.record.p99_us 12.9
measure: compacted.record.max_us 12.9
measure: compacted.submit.p50_us 82.2
measure: compacted.submit.p99_us 191.3
measure: compacted.submit.max_us 191.3
measure: compacted.gpu.p50_us 512.3
measure: compacted.gpu.p99_us 854.2
measure: compacted.gpu.max_us 854.2
measure: compacted.gpu_past_host_rounds 0
measure: clear.record_thread record
measure: clear.submit_thread gpu::cost_of_draws_and_pipelines
measure: clear.record.p50_us 2.1
measure: clear.record.p99_us 2.4
measure: clear.record.max_us 2.4
measure: clear.submit.p50_us 68.1
measure: clear.submit.p99_us 80.8
measure: clear.submit.max_us 80.8
measure: clear.gpu.p50_us 555.4
measure: clear.gpu.p99_us 730.2
measure: clear.gpu.max_us 730.2
measure: clear.gpu_past_host_rounds 0
measure: draws.rounds 50
measure: source_cold.salt 1215713
measure: source_cold.pipelines 96
measure: source_cold.stage_hits 0
measure: source_cold.stage_misses 192
measure: source_cold.total_us 1510345.5
measure: source_cold.each.p50_us 14372.0
measure: source_cold.each.p99_us 31939.5
measure: source_cold.each.max_us 43532.2
measure: specialisation_cold.salt 2092061167
measure: specialisation_cold.salt_source the empty hash of a std `RandomState`
measure: cold.means missed by the Vulkan pipeline cache; Metal's per-user shader cache below it is not seen, and under KosmicKrisp its hits count as misses
measure: specialisation_cold.pipelines 96
measure: specialisation_cold.stage_hits 192
measure: specialisation_cold.stage_misses 0
measure: specialisation_cold.total_us 289645.9
measure: specialisation_cold.each.p50_us 2611.0
measure: specialisation_cold.each.p99_us 4954.7
measure: specialisation_cold.each.max_us 4969.1
measure: reloaded.cache_bytes 1500045
measure: reloaded.cache_start Loaded
measure: reloaded.pipelines 96
measure: reloaded.stage_hits 192
measure: reloaded.stage_misses 0
measure: reloaded.total_us 10756.9
measure: reloaded.each.p50_us 105.5
measure: reloaded.each.p99_us 165.9
measure: reloaded.each.max_us 280.3
measure: reloaded.of source_cold
test gpu::cost_of_draws_and_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 2.45s
```
