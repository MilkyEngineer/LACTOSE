# extract-50k, apple-m1, 2026-12-08

Milestone 2's criterion 4: extract's pass over 100k rows with 50,000 moved, writing the device's ring and a snapshot of 5,000 presented rows, each alone, on one worker, and again on null, with two null arms beside (10,000 presented rows, and a pass that sorts). Threshold: 1 ms for the median on the device (milestone 2 plan, section 4, criterion 4; verification row 16).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 1 and 4 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=extract::cost_of_extract_at_50k_dirty_rows)'` |
| Load average | 18.39 8.17 5.50 before, 17.88 8.24 5.54 after |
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
| `task_role` | TASK_FOREGROUND_APPLICATION (set returned 0, get returned 0), user-interactive priority 47 |
| `device.backend` | vulkan |
| `device.adapter` | Apple M1 |
| `device.driver` | MoltenVK 1.4.2 |
| `device.coherent_host_memory` | true |
| `device.pass_us` | 655.3 |
| `device.ring_alone_us` | 558.7 |
| `device.snapshot_alone_us` | 485.1 |
| `device.ring_part_us` | 170.2 |
| `device.snapshot_part_us` | 96.6 |
| `device.w1.pass_us` | 1407.5 |
| `device.w1.ring_alone_us` | 1301.2 |
| `device.w1.dirty_row_ns` | 26.0 |
| `device.region_waits` | 0 |
| `device.region_wait_us` | 0.0 |
| `null.pass_us` | 661.5 |
| `null.ring_alone_us` | 571.2 |
| `null.snapshot_alone_us` | 487.6 |
| `null.ring_part_us` | 174.0 |
| `null.snapshot_part_us` | 90.3 |
| `null.w1.pass_us` | 1389.7 |
| `null.w1.ring_alone_us` | 1289.3 |
| `null.w1.dirty_row_ns` | 25.8 |
| `null.region_waits` | 0 |
| `null.region_wait_us` | 0.0 |
| `null.p10000.pass_us` | 755.3 |
| `null.p10000.ring_alone_us` | 576.8 |
| `null.p10000.snapshot_part_us` | 178.5 |
| `null.sorting.pass_us` | 773.3 |
| `null.sorting.ring_alone_us` | 559.5 |
| `null.sorting.snapshot_part_us` | 213.8 |
| `workers` | 1 and 4 |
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
measure: task_role TASK_FOREGROUND_APPLICATION (set returned 0, get returned 0), user-interactive priority 47
measure: device.backend vulkan
measure: device.adapter Apple M1
measure: device.driver MoltenVK 1.4.2
measure: device.coherent_host_memory true
measure: device.pass_us 655.3
measure: device.ring_alone_us 558.7
measure: device.snapshot_alone_us 485.1
measure: device.ring_part_us 170.2
measure: device.snapshot_part_us 96.6
measure: device.w1.pass_us 1407.5
measure: device.w1.ring_alone_us 1301.2
measure: device.w1.dirty_row_ns 26.0
measure: device.region_waits 0
measure: device.region_wait_us 0.0
measure: null.pass_us 661.5
measure: null.ring_alone_us 571.2
measure: null.snapshot_alone_us 487.6
measure: null.ring_part_us 174.0
measure: null.snapshot_part_us 90.3
measure: null.w1.pass_us 1389.7
measure: null.w1.ring_alone_us 1289.3
measure: null.w1.dirty_row_ns 25.8
measure: null.region_waits 0
measure: null.region_wait_us 0.0
measure: null.p10000.pass_us 755.3
measure: null.p10000.ring_alone_us 576.8
measure: null.p10000.snapshot_part_us 178.5
measure: null.sorting.pass_us 773.3
measure: null.sorting.ring_alone_us 559.5
measure: null.sorting.snapshot_part_us 213.8
measure: workers 1 and 4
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

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 5.35s
```
