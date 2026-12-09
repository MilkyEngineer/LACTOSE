# gpu-cost under system, laptop-windows, 2026-12-08

Ten thousand indexed draws as draws, as one multi-draw and as one indirect draw over a compacted index buffer, record and submit apart with each one's thread and the render pass's GPU time by timestamps; 96 pipelines source-cold, specialisation-cold and from a reloaded cache, with the hit bits. Threshold: none: recorded (milestone 2 plan, section 4; verification rows 15 and 34, and the plan's decision 5.7).

| | |
|---|---|
| CPU | 12th Gen Intel(R) Core(TM) i7-12650H (windows Microsoft Windows [Version 10.0.26300.9974], x86_64) |
| Topology | 6 performance + 4 efficiency cores, as the executor detected them |
| Workers | 6 frame workers, the default executor's |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure extract-50k remote-upload-5k triangle gpu-cost frame-pace rhi-conformance --driver system --adapter NVIDIA GeForce RTX 4070 Laptop GPU`, which ran `LACTOSE_GPU_SHADERS=target/measure/shaders/shaders LACTOSE_MEASURE_SALTED=target/measure/gpu-cost/salted-system/shaders cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=gpu::cost_of_draws_and_pipelines)'` |
| Processor idle | unavailable: the run took 4.2 s, and the sampler printed only its first sample, which is dropped, in it |
| Device | NVIDIA GeForce RTX 4070 Laptop GPU, vendor 0x10de, device 0x2820 |
| Driver | NVIDIA 610.78, driver version 610.78.0.0, `--driver system` |
| Vulkan | the device's API 1.4.341, the instance's 1.4.363 |
| Loader | the system's, instance version 1.4.363 |
| Validation | off: no layer loaded, as `vulkaninfo` under the same environment lists none; the loader's implicit and explicit layer paths an empty directory (`VK_IMPLICIT_LAYER_PATH`, `VK_LAYER_PATH`) and no loader settings file in reach; no Metal API or shader validation |
| Presentation | none: the run makes no surface and presents nothing, so it has no present mode and reads no display's refresh rate |
| Ring memory | type 2 of 5, HOST_VISIBLE + HOST_COHERENT (0x0006): the first `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the buffer's own memory-type bits unreported |
| Environment | `VK_LOADER_DRIVERS_DISABLE=*dzn_icd.*`, `VK_IMPLICIT_LAYER_PATH=target/measure/no-layers`, `VK_LAYER_PATH=target/measure/no-layers`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1`, `LACTOSE_GPU_ADAPTER=NVIDIA GeForce RTX 4070 Laptop GPU` |

## Figures

| Figure | Value |
|---|---|
| `device.backend` | vulkan |
| `device.adapter` | NVIDIA GeForce RTX 4070 Laptop GPU |
| `device.driver` | NVIDIA 610.78 |
| `device.coherent_host_memory` | true |
| `draws.count` | 10000 |
| `timestamps.valid_bits` | 64 |
| `draws.record_thread` | record |
| `draws.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `draws.record.p50_us` | 313.6 |
| `draws.record.p99_us` | 369.8 |
| `draws.record.max_us` | 369.8 |
| `draws.submit.p50_us` | 25.2 |
| `draws.submit.p99_us` | 159.0 |
| `draws.submit.max_us` | 159.0 |
| `draws.gpu.p50_us` | 124.9 |
| `draws.gpu.p99_us` | 829.4 |
| `draws.gpu.max_us` | 829.4 |
| `draws.gpu_past_host_rounds` | 0 |
| `multi_draw.record_thread` | record |
| `multi_draw.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `multi_draw.record.p50_us` | 11.8 |
| `multi_draw.record.p99_us` | 18.9 |
| `multi_draw.record.max_us` | 18.9 |
| `multi_draw.submit.p50_us` | 23.7 |
| `multi_draw.submit.p99_us` | 95.8 |
| `multi_draw.submit.max_us` | 95.8 |
| `multi_draw.gpu.p50_us` | 100.4 |
| `multi_draw.gpu.p99_us` | 185.3 |
| `multi_draw.gpu.max_us` | 185.3 |
| `multi_draw.gpu_past_host_rounds` | 0 |
| `compacted.record_thread` | record |
| `compacted.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `compacted.record.p50_us` | 10.2 |
| `compacted.record.p99_us` | 18.9 |
| `compacted.record.max_us` | 18.9 |
| `compacted.submit.p50_us` | 21.2 |
| `compacted.submit.p99_us` | 62.0 |
| `compacted.submit.max_us` | 62.0 |
| `compacted.gpu.p50_us` | 78.8 |
| `compacted.gpu.p99_us` | 179.2 |
| `compacted.gpu.max_us` | 179.2 |
| `compacted.gpu_past_host_rounds` | 0 |
| `clear.record_thread` | record |
| `clear.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `clear.record.p50_us` | 12.0 |
| `clear.record.p99_us` | 14.2 |
| `clear.record.max_us` | 14.2 |
| `clear.submit.p50_us` | 23.7 |
| `clear.submit.p99_us` | 126.5 |
| `clear.submit.max_us` | 126.5 |
| `clear.gpu.p50_us` | 64.5 |
| `clear.gpu.p99_us` | 151.6 |
| `clear.gpu.max_us` | 151.6 |
| `clear.gpu_past_host_rounds` | 0 |
| `draws.rounds` | 50 |
| `source_cold.salt` | 540120 |
| `source_cold.pipelines` | 96 |
| `source_cold.stage_hits` | 0 |
| `source_cold.stage_misses` | 192 |
| `source_cold.total_us` | 652397.6 |
| `source_cold.each.p50_us` | 6329.4 |
| `source_cold.each.p99_us` | 7974.9 |
| `source_cold.each.max_us` | 43736.4 |
| `specialisation_cold.salt` | 2980720884 |
| `specialisation_cold.salt_source` | the empty hash of a std `RandomState` |
| `cold.means` | missed by the Vulkan pipeline cache; Metal's per-user shader cache below it is not seen, and under KosmicKrisp its hits count as misses |
| `specialisation_cold.pipelines` | 96 |
| `specialisation_cold.stage_hits` | 96 |
| `specialisation_cold.stage_misses` | 96 |
| `specialisation_cold.total_us` | 245961.2 |
| `specialisation_cold.each.p50_us` | 2530.6 |
| `specialisation_cold.each.p99_us` | 2986.6 |
| `specialisation_cold.each.max_us` | 2989.3 |
| `reloaded.cache_bytes` | 1921060 |
| `reloaded.cache_start` | Loaded |
| `reloaded.pipelines` | 96 |
| `reloaded.stage_hits` | 192 |
| `reloaded.stage_misses` | 0 |
| `reloaded.total_us` | 6140.2 |
| `reloaded.each.p50_us` | 60.8 |
| `reloaded.each.p99_us` | 162.6 |
| `reloaded.each.max_us` | 174.0 |
| `reloaded.of` | source_cold |

## Output

```text

running 1 test
measure: device.backend vulkan
measure: device.adapter NVIDIA GeForce RTX 4070 Laptop GPU
measure: device.driver NVIDIA 610.78
measure: device.coherent_host_memory true
measure: draws.count 10000
measure: timestamps.valid_bits 64
measure: draws.record_thread record
measure: draws.submit_thread gpu::cost_of_draws_and_pipelines
measure: draws.record.p50_us 313.6
measure: draws.record.p99_us 369.8
measure: draws.record.max_us 369.8
measure: draws.submit.p50_us 25.2
measure: draws.submit.p99_us 159.0
measure: draws.submit.max_us 159.0
measure: draws.gpu.p50_us 124.9
measure: draws.gpu.p99_us 829.4
measure: draws.gpu.max_us 829.4
measure: draws.gpu_past_host_rounds 0
measure: multi_draw.record_thread record
measure: multi_draw.submit_thread gpu::cost_of_draws_and_pipelines
measure: multi_draw.record.p50_us 11.8
measure: multi_draw.record.p99_us 18.9
measure: multi_draw.record.max_us 18.9
measure: multi_draw.submit.p50_us 23.7
measure: multi_draw.submit.p99_us 95.8
measure: multi_draw.submit.max_us 95.8
measure: multi_draw.gpu.p50_us 100.4
measure: multi_draw.gpu.p99_us 185.3
measure: multi_draw.gpu.max_us 185.3
measure: multi_draw.gpu_past_host_rounds 0
measure: compacted.record_thread record
measure: compacted.submit_thread gpu::cost_of_draws_and_pipelines
measure: compacted.record.p50_us 10.2
measure: compacted.record.p99_us 18.9
measure: compacted.record.max_us 18.9
measure: compacted.submit.p50_us 21.2
measure: compacted.submit.p99_us 62.0
measure: compacted.submit.max_us 62.0
measure: compacted.gpu.p50_us 78.8
measure: compacted.gpu.p99_us 179.2
measure: compacted.gpu.max_us 179.2
measure: compacted.gpu_past_host_rounds 0
measure: clear.record_thread record
measure: clear.submit_thread gpu::cost_of_draws_and_pipelines
measure: clear.record.p50_us 12.0
measure: clear.record.p99_us 14.2
measure: clear.record.max_us 14.2
measure: clear.submit.p50_us 23.7
measure: clear.submit.p99_us 126.5
measure: clear.submit.max_us 126.5
measure: clear.gpu.p50_us 64.5
measure: clear.gpu.p99_us 151.6
measure: clear.gpu.max_us 151.6
measure: clear.gpu_past_host_rounds 0
measure: draws.rounds 50
measure: source_cold.salt 540120
measure: source_cold.pipelines 96
measure: source_cold.stage_hits 0
measure: source_cold.stage_misses 192
measure: source_cold.total_us 652397.6
measure: source_cold.each.p50_us 6329.4
measure: source_cold.each.p99_us 7974.9
measure: source_cold.each.max_us 43736.4
measure: specialisation_cold.salt 2980720884
measure: specialisation_cold.salt_source the empty hash of a std `RandomState`
measure: cold.means missed by the Vulkan pipeline cache; Metal's per-user shader cache below it is not seen, and under KosmicKrisp its hits count as misses
measure: specialisation_cold.pipelines 96
measure: specialisation_cold.stage_hits 96
measure: specialisation_cold.stage_misses 96
measure: specialisation_cold.total_us 245961.2
measure: specialisation_cold.each.p50_us 2530.6
measure: specialisation_cold.each.p99_us 2986.6
measure: specialisation_cold.each.max_us 2989.3
measure: reloaded.cache_bytes 1921060
measure: reloaded.cache_start Loaded
measure: reloaded.pipelines 96
measure: reloaded.stage_hits 192
measure: reloaded.stage_misses 0
measure: reloaded.total_us 6140.2
measure: reloaded.each.p50_us 60.8
measure: reloaded.each.p99_us 162.6
measure: reloaded.each.max_us 174.0
measure: reloaded.of source_cold
test gpu::cost_of_draws_and_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 3.44s
```
