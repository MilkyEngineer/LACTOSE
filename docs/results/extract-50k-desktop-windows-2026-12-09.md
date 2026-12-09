# extract-50k, desktop-windows, 2026-12-09

Milestone 2's criterion 4: extract's pass over 100k rows with 50,000 moved, writing the device's ring and a snapshot of 5,000 presented rows, each alone, on one worker, and again on null, with two null arms beside (10,000 presented rows, and a pass that sorts). Threshold: 1 ms for the median on the device (milestone 2 plan, section 4, criterion 4; verification row 16).

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 1 and 8 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure extract-50k remote-upload-5k triangle gpu-cost frame-pace rhi-conformance --driver system --adapter RX 9060`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=extract::cost_of_extract_at_50k_dirty_rows)'` |
| Processor idle | 92.3% over the run |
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
| `task_role` | not applicable |
| `device.backend` | vulkan |
| `device.adapter` | AMD Radeon RX 9060 XT |
| `device.driver` | AMD proprietary driver 26.11.2 (LLPC) |
| `device.coherent_host_memory` | true |
| `device.pass_us` | 474.5 |
| `device.ring_alone_us` | 415.4 |
| `device.snapshot_alone_us` | 284.1 |
| `device.ring_part_us` | 190.4 |
| `device.snapshot_part_us` | 59.1 |
| `device.w1.pass_us` | 1052.5 |
| `device.w1.ring_alone_us` | 1031.6 |
| `device.w1.dirty_row_ns` | 20.6 |
| `device.region_waits` | 0 |
| `device.region_wait_us` | 0.0 |
| `null.pass_us` | 409.6 |
| `null.ring_alone_us` | 333.8 |
| `null.snapshot_alone_us` | 264.0 |
| `null.ring_part_us` | 145.6 |
| `null.snapshot_part_us` | 75.8 |
| `null.w1.pass_us` | 1081.8 |
| `null.w1.ring_alone_us` | 965.8 |
| `null.w1.dirty_row_ns` | 19.3 |
| `null.region_waits` | 0 |
| `null.region_wait_us` | 0.0 |
| `null.p10000.pass_us` | 589.5 |
| `null.p10000.ring_alone_us` | 467.5 |
| `null.p10000.snapshot_part_us` | 122.0 |
| `null.sorting.pass_us` | 584.2 |
| `null.sorting.ring_alone_us` | 477.1 |
| `null.sorting.snapshot_part_us` | 107.1 |
| `workers` | 1 and 8 |
| `rows` | 100000 |
| `moved` | 50000 |
| `presented` | 5000 |
| `presented.chosen_by` | D164 |
| `presented.beside` | 10000 |
| `beside.judged` | no: the null arms p10000 and sorting are printed, not judged |
| `archetypes` | 4 |
| `regions` | 16 |
| `passes` | 60 |
| `ring.memory_class` | Upload |
| `ring.regions` | 3 |

## Output

```text

running 1 test
measure: task_role not applicable
measure: device.backend vulkan
measure: device.adapter AMD Radeon RX 9060 XT
measure: device.driver AMD proprietary driver 26.11.2 (LLPC)
measure: device.coherent_host_memory true
measure: device.pass_us 474.5
measure: device.ring_alone_us 415.4
measure: device.snapshot_alone_us 284.1
measure: device.ring_part_us 190.4
measure: device.snapshot_part_us 59.1
measure: device.w1.pass_us 1052.5
measure: device.w1.ring_alone_us 1031.6
measure: device.w1.dirty_row_ns 20.6
measure: device.region_waits 0
measure: device.region_wait_us 0.0
measure: null.pass_us 409.6
measure: null.ring_alone_us 333.8
measure: null.snapshot_alone_us 264.0
measure: null.ring_part_us 145.6
measure: null.snapshot_part_us 75.8
measure: null.w1.pass_us 1081.8
measure: null.w1.ring_alone_us 965.8
measure: null.w1.dirty_row_ns 19.3
measure: null.region_waits 0
measure: null.region_wait_us 0.0
measure: null.p10000.pass_us 589.5
measure: null.p10000.ring_alone_us 467.5
measure: null.p10000.snapshot_part_us 122.0
measure: null.sorting.pass_us 584.2
measure: null.sorting.ring_alone_us 477.1
measure: null.sorting.snapshot_part_us 107.1
measure: workers 1 and 8
measure: rows 100000
measure: moved 50000
measure: presented 5000
measure: presented.chosen_by D164
measure: presented.beside 10000
measure: beside.judged no: the null arms p10000 and sorting are printed, not judged
measure: archetypes 4
measure: regions 16
measure: passes 60
measure: ring.memory_class Upload
measure: ring.regions 3
test extract::cost_of_extract_at_50k_dirty_rows ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 4.41s
```
