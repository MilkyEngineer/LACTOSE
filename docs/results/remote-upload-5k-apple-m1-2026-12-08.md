# remote-upload-5k, apple-m1, 2026-12-08

Milestone 2's criterion 5: the remote upload of 5,000 interpolated entities into the device's ring, paced at 144 Hz, one writer pushing every slot at 30 Hz. Threshold: 1 ms for the median of the paced frames that began and ended on a performance core, every frame on a machine with one class of core, with their share, and no verdict with under a tenth of them or with the numbering flagged; their P99 over 2 ms a finding (milestone 2 plan, section 4, criterion 5; D164; verification rows 19 and 102).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 4 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=upload::cost_of_the_remote_upload_of_5k)'` |
| Load average | 17.88 8.24 5.54 before, 16.04 8.32 5.61 after |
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
| `calibration.chain_steps` | 5000 |
| `calibration.fastest_us` | 14.0 |
| `calibration.bands` | full under 1.25x the fastest chain, reduced under 2x, half at 2x or over |
| `calibration.probe.chains` | 3200 |
| `calibration.probe.placement.performance.chains` | 2015 |
| `calibration.probe.placement.efficiency.chains` | 1172 |
| `calibration.probe.placement.moved.chains` | 13 |
| `calibration.probe.placement.unknown.chains` | 0 |
| `calibration.fastest_us.performance` | 14.0 |
| `calibration.fastest_us.efficiency` | 19.3 |
| `calibration.numbering_ratio` | 1.38 |
| `calibration.numbering` | the efficiency cores' fastest chain is at least 1.05 times the performance cores', as the class call's numbering assumes |
| `frame.p50_us` | 1023.5 |
| `frame.p99_us` | 1592.0 |
| `frame.max_us` | 2206.8 |
| `batch.p50_us` | 739.8 |
| `batch.p99_us` | 1125.3 |
| `batch.max_us` | 1821.8 |
| `convert.p50_us` | 193.2 |
| `convert.p99_us` | 306.3 |
| `convert.max_us` | 407.2 |
| `write.p50_us` | 88.4 |
| `write.p99_us` | 166.5 |
| `write.max_us` | 241.0 |
| `calibration.p50_us` | 23.6 |
| `calibration.p99_us` | 55.7 |
| `calibration.max_us` | 88.6 |
| `band.full.frames` | 14 |
| `band.full.share_percent` | 1.0 |
| `band.full.frame.p50_us` | 321.9 |
| `band.full.batch.p50_us` | 238.8 |
| `band.full.convert.p50_us` | 49.0 |
| `band.full.write.p50_us` | 38.0 |
| `band.reduced.frames` | 1016 |
| `band.reduced.share_percent` | 70.6 |
| `band.reduced.frame.p50_us` | 1041.5 |
| `band.reduced.batch.p50_us` | 739.5 |
| `band.reduced.convert.p50_us` | 226.6 |
| `band.reduced.write.p50_us` | 89.0 |
| `band.half.frames` | 410 |
| `band.half.share_percent` | 28.5 |
| `band.half.frame.p50_us` | 1015.1 |
| `band.half.batch.p50_us` | 763.5 |
| `band.half.convert.p50_us` | 163.5 |
| `band.half.write.p50_us` | 86.9 |
| `performance.frames` | 400 |
| `performance.share_percent` | 27.8 |
| `performance.frame.p50_us` | 649.8 |
| `performance.frame.p99_us` | 1095.3 |
| `performance.frame.max_us` | 1341.0 |
| `performance.band.full.frames` | 14 |
| `performance.band.full.share_percent` | 3.5 |
| `performance.band.full.frame.p50_us` | 321.9 |
| `performance.band.full.batch.p50_us` | 238.8 |
| `performance.band.full.convert.p50_us` | 49.0 |
| `performance.band.full.write.p50_us` | 38.0 |
| `performance.band.reduced.frames` | 130 |
| `performance.band.reduced.share_percent` | 32.5 |
| `performance.band.reduced.frame.p50_us` | 433.0 |
| `performance.band.reduced.batch.p50_us` | 324.8 |
| `performance.band.reduced.convert.p50_us` | 69.0 |
| `performance.band.reduced.write.p50_us` | 40.4 |
| `performance.band.half.frames` | 256 |
| `performance.band.half.share_percent` | 64.0 |
| `performance.band.half.frame.p50_us` | 807.5 |
| `performance.band.half.batch.p50_us` | 603.7 |
| `performance.band.half.convert.p50_us` | 128.7 |
| `performance.band.half.write.p50_us` | 74.5 |
| `rest.frames` | 1040 |
| `rest.share_percent` | 72.2 |
| `rest.frame.p50_us` | 1064.2 |
| `rest.frame.p99_us` | 1829.8 |
| `rest.frame.max_us` | 2206.8 |
| `rest.band.full.frames` | 0 |
| `rest.band.full.share_percent` | 0.0 |
| `rest.band.reduced.frames` | 886 |
| `rest.band.reduced.share_percent` | 85.2 |
| `rest.band.reduced.frame.p50_us` | 1057.4 |
| `rest.band.reduced.batch.p50_us` | 742.0 |
| `rest.band.reduced.convert.p50_us` | 227.2 |
| `rest.band.reduced.write.p50_us` | 91.9 |
| `rest.band.half.frames` | 154 |
| `rest.band.half.share_percent` | 14.8 |
| `rest.band.half.frame.p50_us` | 1352.5 |
| `rest.band.half.batch.p50_us` | 951.9 |
| `rest.band.half.convert.p50_us` | 291.5 |
| `rest.band.half.write.p50_us` | 104.7 |
| `placement.performance.frames` | 400 |
| `placement.efficiency.frames` | 1005 |
| `placement.moved.frames` | 35 |
| `placement.unknown.frames` | 0 |
| `unpaced.frame.p50_us` | 280.0 |
| `unpaced.frame.p99_us` | 332.8 |
| `unpaced.frame.max_us` | 448.5 |
| `unpaced.batch.p50_us` | 205.3 |
| `unpaced.batch.p99_us` | 244.0 |
| `unpaced.batch.max_us` | 377.3 |
| `unpaced.convert.p50_us` | 42.9 |
| `unpaced.convert.p99_us` | 52.0 |
| `unpaced.convert.max_us` | 63.0 |
| `unpaced.write.p50_us` | 30.8 |
| `unpaced.write.p99_us` | 50.6 |
| `unpaced.write.max_us` | 128.9 |
| `unpaced.calibration.p50_us` | 14.5 |
| `unpaced.calibration.p99_us` | 16.7 |
| `unpaced.calibration.max_us` | 19.1 |
| `unpaced.band.full.frames` | 1431 |
| `unpaced.band.full.share_percent` | 99.4 |
| `unpaced.band.full.frame.p50_us` | 280.0 |
| `unpaced.band.full.batch.p50_us` | 205.2 |
| `unpaced.band.full.convert.p50_us` | 42.9 |
| `unpaced.band.full.write.p50_us` | 30.8 |
| `unpaced.band.reduced.frames` | 9 |
| `unpaced.band.reduced.share_percent` | 0.6 |
| `unpaced.band.reduced.frame.p50_us` | 352.6 |
| `unpaced.band.reduced.batch.p50_us` | 264.7 |
| `unpaced.band.reduced.convert.p50_us` | 56.5 |
| `unpaced.band.reduced.write.p50_us` | 32.2 |
| `unpaced.band.half.frames` | 0 |
| `unpaced.band.half.share_percent` | 0.0 |
| `unpaced.performance.frames` | 1434 |
| `unpaced.performance.share_percent` | 99.6 |
| `unpaced.performance.frame.p50_us` | 280.0 |
| `unpaced.performance.frame.p99_us` | 332.1 |
| `unpaced.performance.frame.max_us` | 448.5 |
| `unpaced.performance.band.full.frames` | 1425 |
| `unpaced.performance.band.full.share_percent` | 99.4 |
| `unpaced.performance.band.full.frame.p50_us` | 280.0 |
| `unpaced.performance.band.full.batch.p50_us` | 205.2 |
| `unpaced.performance.band.full.convert.p50_us` | 42.9 |
| `unpaced.performance.band.full.write.p50_us` | 30.8 |
| `unpaced.performance.band.reduced.frames` | 9 |
| `unpaced.performance.band.reduced.share_percent` | 0.6 |
| `unpaced.performance.band.reduced.frame.p50_us` | 352.6 |
| `unpaced.performance.band.reduced.batch.p50_us` | 264.7 |
| `unpaced.performance.band.reduced.convert.p50_us` | 56.5 |
| `unpaced.performance.band.reduced.write.p50_us` | 32.2 |
| `unpaced.performance.band.half.frames` | 0 |
| `unpaced.performance.band.half.share_percent` | 0.0 |
| `unpaced.rest.frames` | 6 |
| `unpaced.rest.share_percent` | 0.4 |
| `unpaced.rest.frame.p50_us` | 309.4 |
| `unpaced.rest.frame.p99_us` | 334.5 |
| `unpaced.rest.frame.max_us` | 334.5 |
| `unpaced.rest.band.full.frames` | 6 |
| `unpaced.rest.band.full.share_percent` | 100.0 |
| `unpaced.rest.band.full.frame.p50_us` | 309.4 |
| `unpaced.rest.band.full.batch.p50_us` | 210.5 |
| `unpaced.rest.band.full.convert.p50_us` | 45.3 |
| `unpaced.rest.band.full.write.p50_us` | 52.0 |
| `unpaced.rest.band.reduced.frames` | 0 |
| `unpaced.rest.band.reduced.share_percent` | 0.0 |
| `unpaced.rest.band.half.frames` | 0 |
| `unpaced.rest.band.half.share_percent` | 0.0 |
| `unpaced.placement.performance.frames` | 1434 |
| `unpaced.placement.efficiency.frames` | 0 |
| `unpaced.placement.moved.frames` | 6 |
| `unpaced.placement.unknown.frames` | 0 |
| `criterion.reads` | performance.frame.p50_us: the paced frames that began and ended on a performance core |
| `criterion.judges` | yes |
| `calibration.flag` | no |
| `reader.reads` | 7200000 |
| `reader.retried_reads` | 36733 |
| `reader.retry_rate` | 5.10e-3 |
| `unpaced.reader.reads` | 7200000 |
| `unpaced.reader.retried_reads` | 2903 |
| `unpaced.reader.retry_rate` | 4.03e-4 |
| `network.sends` | 325 |
| `buffer.bytes` | 2640000 |
| `buffer.bytes_per_slot` | 528 |
| `frames` | 1440 |
| `frames_started_late` | 2 |
| `rate_hz` | 144 |
| `send_hz` | 30 |
| `remote` | 5000 |
| `workers` | 4 |
| `ring.memory_class` | Upload |
| `ring.regions` | 3 |
| `ring.region_waits` | 0 |
| `ring.region_wait_us` | 0.0 |
| `unpaced.ring.region_waits` | 0 |
| `unpaced.ring.region_wait_us` | 0.0 |

## Output

```text

running 1 test
measure: task_role TASK_FOREGROUND_APPLICATION (set returned 0, get returned 0), user-interactive priority 47
measure: device.backend vulkan
measure: device.adapter Apple M1
measure: device.driver MoltenVK 1.4.2
measure: device.coherent_host_memory true
measure: calibration.chain_steps 5000
measure: calibration.fastest_us 14.0
measure: calibration.bands full under 1.25x the fastest chain, reduced under 2x, half at 2x or over
measure: calibration.probe.chains 3200
measure: calibration.probe.placement.performance.chains 2015
measure: calibration.probe.placement.efficiency.chains 1172
measure: calibration.probe.placement.moved.chains 13
measure: calibration.probe.placement.unknown.chains 0
measure: calibration.fastest_us.performance 14.0
measure: calibration.fastest_us.efficiency 19.3
measure: calibration.numbering_ratio 1.38
measure: calibration.numbering the efficiency cores' fastest chain is at least 1.05 times the performance cores', as the class call's numbering assumes
measure: frame.p50_us 1023.5
measure: frame.p99_us 1592.0
measure: frame.max_us 2206.8
measure: batch.p50_us 739.8
measure: batch.p99_us 1125.3
measure: batch.max_us 1821.8
measure: convert.p50_us 193.2
measure: convert.p99_us 306.3
measure: convert.max_us 407.2
measure: write.p50_us 88.4
measure: write.p99_us 166.5
measure: write.max_us 241.0
measure: calibration.p50_us 23.6
measure: calibration.p99_us 55.7
measure: calibration.max_us 88.6
measure: band.full.frames 14
measure: band.full.share_percent 1.0
measure: band.full.frame.p50_us 321.9
measure: band.full.batch.p50_us 238.8
measure: band.full.convert.p50_us 49.0
measure: band.full.write.p50_us 38.0
measure: band.reduced.frames 1016
measure: band.reduced.share_percent 70.6
measure: band.reduced.frame.p50_us 1041.5
measure: band.reduced.batch.p50_us 739.5
measure: band.reduced.convert.p50_us 226.6
measure: band.reduced.write.p50_us 89.0
measure: band.half.frames 410
measure: band.half.share_percent 28.5
measure: band.half.frame.p50_us 1015.1
measure: band.half.batch.p50_us 763.5
measure: band.half.convert.p50_us 163.5
measure: band.half.write.p50_us 86.9
measure: performance.frames 400
measure: performance.share_percent 27.8
measure: performance.frame.p50_us 649.8
measure: performance.frame.p99_us 1095.3
measure: performance.frame.max_us 1341.0
measure: performance.band.full.frames 14
measure: performance.band.full.share_percent 3.5
measure: performance.band.full.frame.p50_us 321.9
measure: performance.band.full.batch.p50_us 238.8
measure: performance.band.full.convert.p50_us 49.0
measure: performance.band.full.write.p50_us 38.0
measure: performance.band.reduced.frames 130
measure: performance.band.reduced.share_percent 32.5
measure: performance.band.reduced.frame.p50_us 433.0
measure: performance.band.reduced.batch.p50_us 324.8
measure: performance.band.reduced.convert.p50_us 69.0
measure: performance.band.reduced.write.p50_us 40.4
measure: performance.band.half.frames 256
measure: performance.band.half.share_percent 64.0
measure: performance.band.half.frame.p50_us 807.5
measure: performance.band.half.batch.p50_us 603.7
measure: performance.band.half.convert.p50_us 128.7
measure: performance.band.half.write.p50_us 74.5
measure: rest.frames 1040
measure: rest.share_percent 72.2
measure: rest.frame.p50_us 1064.2
measure: rest.frame.p99_us 1829.8
measure: rest.frame.max_us 2206.8
measure: rest.band.full.frames 0
measure: rest.band.full.share_percent 0.0
measure: rest.band.reduced.frames 886
measure: rest.band.reduced.share_percent 85.2
measure: rest.band.reduced.frame.p50_us 1057.4
measure: rest.band.reduced.batch.p50_us 742.0
measure: rest.band.reduced.convert.p50_us 227.2
measure: rest.band.reduced.write.p50_us 91.9
measure: rest.band.half.frames 154
measure: rest.band.half.share_percent 14.8
measure: rest.band.half.frame.p50_us 1352.5
measure: rest.band.half.batch.p50_us 951.9
measure: rest.band.half.convert.p50_us 291.5
measure: rest.band.half.write.p50_us 104.7
measure: placement.performance.frames 400
measure: placement.efficiency.frames 1005
measure: placement.moved.frames 35
measure: placement.unknown.frames 0
measure: unpaced.frame.p50_us 280.0
measure: unpaced.frame.p99_us 332.8
measure: unpaced.frame.max_us 448.5
measure: unpaced.batch.p50_us 205.3
measure: unpaced.batch.p99_us 244.0
measure: unpaced.batch.max_us 377.3
measure: unpaced.convert.p50_us 42.9
measure: unpaced.convert.p99_us 52.0
measure: unpaced.convert.max_us 63.0
measure: unpaced.write.p50_us 30.8
measure: unpaced.write.p99_us 50.6
measure: unpaced.write.max_us 128.9
measure: unpaced.calibration.p50_us 14.5
measure: unpaced.calibration.p99_us 16.7
measure: unpaced.calibration.max_us 19.1
measure: unpaced.band.full.frames 1431
measure: unpaced.band.full.share_percent 99.4
measure: unpaced.band.full.frame.p50_us 280.0
measure: unpaced.band.full.batch.p50_us 205.2
measure: unpaced.band.full.convert.p50_us 42.9
measure: unpaced.band.full.write.p50_us 30.8
measure: unpaced.band.reduced.frames 9
measure: unpaced.band.reduced.share_percent 0.6
measure: unpaced.band.reduced.frame.p50_us 352.6
measure: unpaced.band.reduced.batch.p50_us 264.7
measure: unpaced.band.reduced.convert.p50_us 56.5
measure: unpaced.band.reduced.write.p50_us 32.2
measure: unpaced.band.half.frames 0
measure: unpaced.band.half.share_percent 0.0
measure: unpaced.performance.frames 1434
measure: unpaced.performance.share_percent 99.6
measure: unpaced.performance.frame.p50_us 280.0
measure: unpaced.performance.frame.p99_us 332.1
measure: unpaced.performance.frame.max_us 448.5
measure: unpaced.performance.band.full.frames 1425
measure: unpaced.performance.band.full.share_percent 99.4
measure: unpaced.performance.band.full.frame.p50_us 280.0
measure: unpaced.performance.band.full.batch.p50_us 205.2
measure: unpaced.performance.band.full.convert.p50_us 42.9
measure: unpaced.performance.band.full.write.p50_us 30.8
measure: unpaced.performance.band.reduced.frames 9
measure: unpaced.performance.band.reduced.share_percent 0.6
measure: unpaced.performance.band.reduced.frame.p50_us 352.6
measure: unpaced.performance.band.reduced.batch.p50_us 264.7
measure: unpaced.performance.band.reduced.convert.p50_us 56.5
measure: unpaced.performance.band.reduced.write.p50_us 32.2
measure: unpaced.performance.band.half.frames 0
measure: unpaced.performance.band.half.share_percent 0.0
measure: unpaced.rest.frames 6
measure: unpaced.rest.share_percent 0.4
measure: unpaced.rest.frame.p50_us 309.4
measure: unpaced.rest.frame.p99_us 334.5
measure: unpaced.rest.frame.max_us 334.5
measure: unpaced.rest.band.full.frames 6
measure: unpaced.rest.band.full.share_percent 100.0
measure: unpaced.rest.band.full.frame.p50_us 309.4
measure: unpaced.rest.band.full.batch.p50_us 210.5
measure: unpaced.rest.band.full.convert.p50_us 45.3
measure: unpaced.rest.band.full.write.p50_us 52.0
measure: unpaced.rest.band.reduced.frames 0
measure: unpaced.rest.band.reduced.share_percent 0.0
measure: unpaced.rest.band.half.frames 0
measure: unpaced.rest.band.half.share_percent 0.0
measure: unpaced.placement.performance.frames 1434
measure: unpaced.placement.efficiency.frames 0
measure: unpaced.placement.moved.frames 6
measure: unpaced.placement.unknown.frames 0
measure: criterion.reads performance.frame.p50_us: the paced frames that began and ended on a performance core
measure: criterion.judges yes
measure: calibration.flag no
measure: reader.reads 7200000
measure: reader.retried_reads 36733
measure: reader.retry_rate 5.10e-3
measure: unpaced.reader.reads 7200000
measure: unpaced.reader.retried_reads 2903
measure: unpaced.reader.retry_rate 4.03e-4
measure: network.sends 325
measure: buffer.bytes 2640000
measure: buffer.bytes_per_slot 528
measure: frames 1440
measure: frames_started_late 2
measure: rate_hz 144
measure: send_hz 30
measure: remote 5000
measure: workers 4
measure: ring.memory_class Upload
measure: ring.regions 3
measure: ring.region_waits 0
measure: ring.region_wait_us 0.0
measure: unpaced.ring.region_waits 0
measure: unpaced.ring.region_wait_us 0.0
test upload::cost_of_the_remote_upload_of_5k ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 10.87s
```
