# gpu-cost under kosmickrisp, apple-m1, 2026-12-08

Ten thousand indexed draws as draws, as one multi-draw and as one indirect draw over a compacted index buffer, record and submit apart with each one's thread and the render pass's GPU time by timestamps; 96 pipelines source-cold, specialisation-cold and from a reloaded cache, with the hit bits. Threshold: none: recorded (milestone 2 plan, section 4; verification rows 15 and 34, and the plan's decision 5.7).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 4 frame workers, the default executor's |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `LACTOSE_GPU_SHADERS=target/measure/shaders/shaders LACTOSE_MEASURE_SALTED=target/measure/gpu-cost/salted-kosmickrisp/shaders cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=gpu::cost_of_draws_and_pipelines)'` |
| Load average | 2.73 4.55 4.64 before, 2.67 4.51 4.62 after |
| Device | Apple M1, vendor 0x106b, device 0x0064 |
| Driver | KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89), driver version 26.2.99, `--driver kosmickrisp` |
| Vulkan | the device's API 1.4.363, the instance's 1.4.363 |
| Loader | the Vulkan SDK 1.4.363.1's |
| Validation | off: no layer loaded, as `vulkaninfo` under the same environment lists none; the loader's implicit and explicit layer paths an empty directory (`VK_IMPLICIT_LAYER_PATH`, `VK_LAYER_PATH`) and no loader settings file in reach; no Metal API or shader validation |
| Presentation | none: the run makes no surface and presents nothing, so it has no present mode and reads no display's refresh rate |
| Ring memory | type 0 of 1, DEVICE_LOCAL + HOST_VISIBLE + HOST_COHERENT + HOST_CACHED (0x000f): the first `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the buffer's own memory-type bits unreported |
| Environment | `DYLD_FALLBACK_LIBRARY_PATH=<sdk>/lib`, `VK_DRIVER_FILES=<sdk>/share/vulkan/icd.d/libkosmickrisp_icd.json`, `VK_IMPLICIT_LAYER_PATH=target/measure/no-layers`, `VK_LAYER_PATH=target/measure/no-layers`, `XDG_CONFIG_HOME=target/measure/no-layers`, `XDG_DATA_HOME=target/measure/no-layers`, `XDG_CONFIG_DIRS=target/measure/no-layers`, `XDG_DATA_DIRS=target/measure/no-layers`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1` |

## Figures

| Figure | Value |
|---|---|
| `device.backend` | vulkan |
| `device.adapter` | Apple M1 |
| `device.driver` | KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89) |
| `device.coherent_host_memory` | true |
| `draws.count` | 10000 |
| `timestamps.valid_bits` | 64 |
| `draws.record_thread` | record |
| `draws.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `draws.record.p50_us` | 1970.0 |
| `draws.record.p99_us` | 2199.7 |
| `draws.record.max_us` | 2199.7 |
| `draws.submit.p50_us` | 55.0 |
| `draws.submit.p99_us` | 87.0 |
| `draws.submit.max_us` | 87.0 |
| `draws.gpu.p50_us` | 1387.4 |
| `draws.gpu.p99_us` | 1542.8 |
| `draws.gpu.max_us` | 1542.8 |
| `draws.gpu_past_host_rounds` | 0 |
| `multi_draw.record_thread` | record |
| `multi_draw.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `multi_draw.record.p50_us` | 824.5 |
| `multi_draw.record.p99_us` | 941.0 |
| `multi_draw.record.max_us` | 941.0 |
| `multi_draw.submit.p50_us` | 56.7 |
| `multi_draw.submit.p99_us` | 73.8 |
| `multi_draw.submit.max_us` | 73.8 |
| `multi_draw.gpu.p50_us` | 1133.4 |
| `multi_draw.gpu.p99_us` | 1337.2 |
| `multi_draw.gpu.max_us` | 1337.2 |
| `multi_draw.gpu_past_host_rounds` | 0 |
| `compacted.record_thread` | record |
| `compacted.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `compacted.record.p50_us` | 230.4 |
| `compacted.record.p99_us` | 282.1 |
| `compacted.record.max_us` | 282.1 |
| `compacted.submit.p50_us` | 53.9 |
| `compacted.submit.p99_us` | 62.0 |
| `compacted.submit.max_us` | 62.0 |
| `compacted.gpu.p50_us` | 420.7 |
| `compacted.gpu.p99_us` | 540.6 |
| `compacted.gpu.max_us` | 540.6 |
| `compacted.gpu_past_host_rounds` | 0 |
| `clear.record_thread` | record |
| `clear.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `clear.record.p50_us` | 139.2 |
| `clear.record.p99_us` | 214.8 |
| `clear.record.max_us` | 214.8 |
| `clear.submit.p50_us` | 48.5 |
| `clear.submit.p99_us` | 90.3 |
| `clear.submit.max_us` | 90.3 |
| `clear.gpu.p50_us` | 361.1 |
| `clear.gpu.p99_us` | 454.0 |
| `clear.gpu.max_us` | 454.0 |
| `clear.gpu_past_host_rounds` | 0 |
| `draws.rounds` | 50 |
| `source_cold.salt` | 5334447 |
| `source_cold.pipelines` | 96 |
| `source_cold.stage_hits` | 0 |
| `source_cold.stage_misses` | 192 |
| `source_cold.total_us` | 2822297.3 |
| `source_cold.each.p50_us` | 28633.2 |
| `source_cold.each.p99_us` | 34407.5 |
| `source_cold.each.max_us` | 40397.2 |
| `specialisation_cold.salt` | 2985435928 |
| `specialisation_cold.salt_source` | the empty hash of a std `RandomState` |
| `cold.means` | missed by the Vulkan pipeline cache; Metal's per-user shader cache below it is not seen, and under KosmicKrisp its hits count as misses |
| `specialisation_cold.pipelines` | 96 |
| `specialisation_cold.stage_hits` | 0 |
| `specialisation_cold.stage_misses` | 192 |
| `specialisation_cold.total_us` | 1410839.6 |
| `specialisation_cold.each.p50_us` | 14334.0 |
| `specialisation_cold.each.p99_us` | 19078.4 |
| `specialisation_cold.each.max_us` | 23191.2 |
| `reloaded.cache_bytes` | 835897 |
| `reloaded.cache_start` | Loaded |
| `reloaded.pipelines` | 96 |
| `reloaded.stage_hits` | 192 |
| `reloaded.stage_misses` | 0 |
| `reloaded.total_us` | 9411.0 |
| `reloaded.each.p50_us` | 95.8 |
| `reloaded.each.p99_us` | 127.6 |
| `reloaded.each.max_us` | 196.5 |
| `reloaded.of` | source_cold |

## Output

```text

running 1 test
measure: device.backend vulkan
measure: device.adapter Apple M1
measure: device.driver KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89)
measure: device.coherent_host_memory true
measure: draws.count 10000
measure: timestamps.valid_bits 64
measure: draws.record_thread record
measure: draws.submit_thread gpu::cost_of_draws_and_pipelines
measure: draws.record.p50_us 1970.0
measure: draws.record.p99_us 2199.7
measure: draws.record.max_us 2199.7
measure: draws.submit.p50_us 55.0
measure: draws.submit.p99_us 87.0
measure: draws.submit.max_us 87.0
measure: draws.gpu.p50_us 1387.4
measure: draws.gpu.p99_us 1542.8
measure: draws.gpu.max_us 1542.8
measure: draws.gpu_past_host_rounds 0
measure: multi_draw.record_thread record
measure: multi_draw.submit_thread gpu::cost_of_draws_and_pipelines
measure: multi_draw.record.p50_us 824.5
measure: multi_draw.record.p99_us 941.0
measure: multi_draw.record.max_us 941.0
measure: multi_draw.submit.p50_us 56.7
measure: multi_draw.submit.p99_us 73.8
measure: multi_draw.submit.max_us 73.8
measure: multi_draw.gpu.p50_us 1133.4
measure: multi_draw.gpu.p99_us 1337.2
measure: multi_draw.gpu.max_us 1337.2
measure: multi_draw.gpu_past_host_rounds 0
measure: compacted.record_thread record
measure: compacted.submit_thread gpu::cost_of_draws_and_pipelines
measure: compacted.record.p50_us 230.4
measure: compacted.record.p99_us 282.1
measure: compacted.record.max_us 282.1
measure: compacted.submit.p50_us 53.9
measure: compacted.submit.p99_us 62.0
measure: compacted.submit.max_us 62.0
measure: compacted.gpu.p50_us 420.7
measure: compacted.gpu.p99_us 540.6
measure: compacted.gpu.max_us 540.6
measure: compacted.gpu_past_host_rounds 0
measure: clear.record_thread record
measure: clear.submit_thread gpu::cost_of_draws_and_pipelines
measure: clear.record.p50_us 139.2
measure: clear.record.p99_us 214.8
measure: clear.record.max_us 214.8
measure: clear.submit.p50_us 48.5
measure: clear.submit.p99_us 90.3
measure: clear.submit.max_us 90.3
measure: clear.gpu.p50_us 361.1
measure: clear.gpu.p99_us 454.0
measure: clear.gpu.max_us 454.0
measure: clear.gpu_past_host_rounds 0
measure: draws.rounds 50
measure: source_cold.salt 5334447
measure: source_cold.pipelines 96
measure: source_cold.stage_hits 0
measure: source_cold.stage_misses 192
measure: source_cold.total_us 2822297.3
measure: source_cold.each.p50_us 28633.2
measure: source_cold.each.p99_us 34407.5
measure: source_cold.each.max_us 40397.2
measure: specialisation_cold.salt 2985435928
measure: specialisation_cold.salt_source the empty hash of a std `RandomState`
measure: cold.means missed by the Vulkan pipeline cache; Metal's per-user shader cache below it is not seen, and under KosmicKrisp its hits count as misses
measure: specialisation_cold.pipelines 96
measure: specialisation_cold.stage_hits 0
measure: specialisation_cold.stage_misses 192
measure: specialisation_cold.total_us 1410839.6
measure: specialisation_cold.each.p50_us 14334.0
measure: specialisation_cold.each.p99_us 19078.4
measure: specialisation_cold.each.max_us 23191.2
measure: reloaded.cache_bytes 835897
measure: reloaded.cache_start Loaded
measure: reloaded.pipelines 96
measure: reloaded.stage_hits 192
measure: reloaded.stage_misses 0
measure: reloaded.total_us 9411.0
measure: reloaded.each.p50_us 95.8
measure: reloaded.each.p99_us 127.6
measure: reloaded.each.max_us 196.5
measure: reloaded.of source_cold
test gpu::cost_of_draws_and_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 6.21s
```
