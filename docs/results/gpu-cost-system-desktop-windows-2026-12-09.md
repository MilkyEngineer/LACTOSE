# gpu-cost under system, desktop-windows, 2026-12-09

Ten thousand indexed draws as draws, as one multi-draw and as one indirect draw over a compacted index buffer, record and submit apart with each one's thread and the render pass's GPU time by timestamps; 96 pipelines source-cold, specialisation-cold and from a reloaded cache, with the hit bits. Threshold: none: recorded (milestone 2 plan, section 4; verification rows 15 and 34, and the plan's decision 5.7).

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 15 frame workers, the default executor's |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure extract-50k remote-upload-5k triangle gpu-cost frame-pace rhi-conformance --driver system --adapter RX 9060`, which ran `LACTOSE_GPU_SHADERS=target/measure/shaders/shaders LACTOSE_MEASURE_SALTED=target/measure/gpu-cost/salted-system/shaders cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=gpu::cost_of_draws_and_pipelines)'` |
| Processor idle | 93.0% over the run |
| Device | AMD Radeon RX 9060 XT, vendor 0x1002, device 0x7590 |
| Driver | AMD proprietary driver 26.11.2 (LLPC), driver version 2.0.416, `--driver system` |
| Vulkan | the device's API 1.4.359, the instance's 1.4.363 |
| Loader | the system's, instance version 1.4.363 |
| Validation | off: no layer loaded, as `vulkaninfo` under the same environment lists none; the loader's implicit and explicit layer paths an empty directory (`VK_IMPLICIT_LAYER_PATH`, `VK_LAYER_PATH`) and no loader settings file in reach; no Metal API or shader validation |
| Presentation | none: the run makes no surface and presents nothing, so it has no present mode and reads no display's refresh rate |
| Ring memory | type 1 of 16, HOST_VISIBLE + HOST_COHERENT (0x0006): the first `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the buffer's own memory-type bits unreported |
| Environment | `VK_LOADER_DRIVERS_DISABLE=*dzn_icd.*`, `VK_IMPLICIT_LAYER_PATH=target/measure/no-layers`, `VK_LAYER_PATH=target/measure/no-layers`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1`, `LACTOSE_GPU_ADAPTER=RX 9060` |

## Figures

| Figure | Value |
|---|---|
| `device.backend` | vulkan |
| `device.adapter` | AMD Radeon RX 9060 XT |
| `device.driver` | AMD proprietary driver 26.11.2 (LLPC) |
| `device.coherent_host_memory` | true |
| `draws.count` | 10000 |
| `timestamps.valid_bits` | 64 |
| `draws.record_thread` | record |
| `draws.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `draws.record.p50_us` | 256.6 |
| `draws.record.p99_us` | 982.2 |
| `draws.record.max_us` | 982.2 |
| `draws.submit.p50_us` | 16.4 |
| `draws.submit.p99_us` | 41.2 |
| `draws.submit.max_us` | 41.2 |
| `draws.gpu.p50_us` | 1018.4 |
| `draws.gpu.p99_us` | 1341.4 |
| `draws.gpu.max_us` | 1341.4 |
| `draws.gpu_past_host_rounds` | 0 |
| `multi_draw.record_thread` | record |
| `multi_draw.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `multi_draw.record.p50_us` | 57.5 |
| `multi_draw.record.p99_us` | 135.0 |
| `multi_draw.record.max_us` | 135.0 |
| `multi_draw.submit.p50_us` | 17.1 |
| `multi_draw.submit.p99_us` | 43.3 |
| `multi_draw.submit.max_us` | 43.3 |
| `multi_draw.gpu.p50_us` | 918.9 |
| `multi_draw.gpu.p99_us` | 1163.1 |
| `multi_draw.gpu.max_us` | 1163.1 |
| `multi_draw.gpu_past_host_rounds` | 0 |
| `compacted.record_thread` | record |
| `compacted.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `compacted.record.p50_us` | 43.8 |
| `compacted.record.p99_us` | 101.2 |
| `compacted.record.max_us` | 101.2 |
| `compacted.submit.p50_us` | 16.3 |
| `compacted.submit.p99_us` | 38.7 |
| `compacted.submit.max_us` | 38.7 |
| `compacted.gpu.p50_us` | 968.8 |
| `compacted.gpu.p99_us` | 1203.5 |
| `compacted.gpu.max_us` | 1203.5 |
| `compacted.gpu_past_host_rounds` | 0 |
| `clear.record_thread` | record |
| `clear.submit_thread` | gpu::cost_of_draws_and_pipelines |
| `clear.record.p50_us` | 56.4 |
| `clear.record.p99_us` | 151.0 |
| `clear.record.max_us` | 151.0 |
| `clear.submit.p50_us` | 17.8 |
| `clear.submit.p99_us` | 38.7 |
| `clear.submit.max_us` | 38.7 |
| `clear.gpu.p50_us` | 984.9 |
| `clear.gpu.p99_us` | 1436.7 |
| `clear.gpu.max_us` | 1436.7 |
| `clear.gpu_past_host_rounds` | 0 |
| `draws.rounds` | 50 |
| `source_cold.salt` | 12292408 |
| `source_cold.pipelines` | 96 |
| `source_cold.stage_hits` | 0 |
| `source_cold.stage_misses` | 192 |
| `source_cold.total_us` | 588612.2 |
| `source_cold.each.p50_us` | 4375.1 |
| `source_cold.each.p99_us` | 6422.7 |
| `source_cold.each.max_us` | 164847.0 |
| `specialisation_cold.salt` | 2268384520 |
| `specialisation_cold.salt_source` | the empty hash of a std `RandomState` |
| `cold.means` | missed by the Vulkan pipeline cache; Metal's per-user shader cache below it is not seen, and under KosmicKrisp its hits count as misses |
| `specialisation_cold.pipelines` | 96 |
| `specialisation_cold.stage_hits` | 0 |
| `specialisation_cold.stage_misses` | 192 |
| `specialisation_cold.total_us` | 246755.2 |
| `specialisation_cold.each.p50_us` | 2371.0 |
| `specialisation_cold.each.p99_us` | 6042.5 |
| `specialisation_cold.each.max_us` | 6794.8 |
| `reloaded.cache_bytes` | 1080232 |
| `reloaded.cache_start` | Loaded |
| `reloaded.pipelines` | 96 |
| `reloaded.stage_hits` | 0 |
| `reloaded.stage_misses` | 0 |
| `reloaded.total_us` | 3046.6 |
| `reloaded.each.p50_us` | 25.2 |
| `reloaded.each.p99_us` | 92.7 |
| `reloaded.each.max_us` | 148.4 |
| `reloaded.of` | source_cold |

## Output

```text

running 1 test
measure: device.backend vulkan
measure: device.adapter AMD Radeon RX 9060 XT
measure: device.driver AMD proprietary driver 26.11.2 (LLPC)
measure: device.coherent_host_memory true
measure: draws.count 10000
measure: timestamps.valid_bits 64
measure: draws.record_thread record
measure: draws.submit_thread gpu::cost_of_draws_and_pipelines
measure: draws.record.p50_us 256.6
measure: draws.record.p99_us 982.2
measure: draws.record.max_us 982.2
measure: draws.submit.p50_us 16.4
measure: draws.submit.p99_us 41.2
measure: draws.submit.max_us 41.2
measure: draws.gpu.p50_us 1018.4
measure: draws.gpu.p99_us 1341.4
measure: draws.gpu.max_us 1341.4
measure: draws.gpu_past_host_rounds 0
measure: multi_draw.record_thread record
measure: multi_draw.submit_thread gpu::cost_of_draws_and_pipelines
measure: multi_draw.record.p50_us 57.5
measure: multi_draw.record.p99_us 135.0
measure: multi_draw.record.max_us 135.0
measure: multi_draw.submit.p50_us 17.1
measure: multi_draw.submit.p99_us 43.3
measure: multi_draw.submit.max_us 43.3
measure: multi_draw.gpu.p50_us 918.9
measure: multi_draw.gpu.p99_us 1163.1
measure: multi_draw.gpu.max_us 1163.1
measure: multi_draw.gpu_past_host_rounds 0
measure: compacted.record_thread record
measure: compacted.submit_thread gpu::cost_of_draws_and_pipelines
measure: compacted.record.p50_us 43.8
measure: compacted.record.p99_us 101.2
measure: compacted.record.max_us 101.2
measure: compacted.submit.p50_us 16.3
measure: compacted.submit.p99_us 38.7
measure: compacted.submit.max_us 38.7
measure: compacted.gpu.p50_us 968.8
measure: compacted.gpu.p99_us 1203.5
measure: compacted.gpu.max_us 1203.5
measure: compacted.gpu_past_host_rounds 0
measure: clear.record_thread record
measure: clear.submit_thread gpu::cost_of_draws_and_pipelines
measure: clear.record.p50_us 56.4
measure: clear.record.p99_us 151.0
measure: clear.record.max_us 151.0
measure: clear.submit.p50_us 17.8
measure: clear.submit.p99_us 38.7
measure: clear.submit.max_us 38.7
measure: clear.gpu.p50_us 984.9
measure: clear.gpu.p99_us 1436.7
measure: clear.gpu.max_us 1436.7
measure: clear.gpu_past_host_rounds 0
measure: draws.rounds 50
measure: source_cold.salt 12292408
measure: source_cold.pipelines 96
measure: source_cold.stage_hits 0
measure: source_cold.stage_misses 192
measure: source_cold.total_us 588612.2
measure: source_cold.each.p50_us 4375.1
measure: source_cold.each.p99_us 6422.7
measure: source_cold.each.max_us 164847.0
measure: specialisation_cold.salt 2268384520
measure: specialisation_cold.salt_source the empty hash of a std `RandomState`
measure: cold.means missed by the Vulkan pipeline cache; Metal's per-user shader cache below it is not seen, and under KosmicKrisp its hits count as misses
measure: specialisation_cold.pipelines 96
measure: specialisation_cold.stage_hits 0
measure: specialisation_cold.stage_misses 192
measure: specialisation_cold.total_us 246755.2
measure: specialisation_cold.each.p50_us 2371.0
measure: specialisation_cold.each.p99_us 6042.5
measure: specialisation_cold.each.max_us 6794.8
measure: reloaded.cache_bytes 1080232
measure: reloaded.cache_start Loaded
measure: reloaded.pipelines 96
measure: reloaded.stage_hits 0
measure: reloaded.stage_misses 0
measure: reloaded.total_us 3046.6
measure: reloaded.each.p50_us 25.2
measure: reloaded.each.p99_us 92.7
measure: reloaded.each.max_us 148.4
measure: reloaded.of source_cold
test gpu::cost_of_draws_and_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 1.94s
```
