# remote-upload-5k, laptop-windows, 2026-12-08

Milestone 2's criterion 5: the remote upload of 5,000 interpolated entities into the device's ring, paced at 144 Hz, one writer pushing every slot at 30 Hz. Threshold: 1 ms for the median of the paced frames that began and ended on a performance core, every frame on a machine with one class of core, with their share, and no verdict with under a tenth of them or with the numbering flagged; their P99 over 2 ms a finding (milestone 2 plan, section 4, criterion 5; D164; verification rows 19 and 102).

| | |
|---|---|
| CPU | 12th Gen Intel(R) Core(TM) i7-12650H (windows Microsoft Windows [Version 10.0.26300.9974], x86_64) |
| Topology | 6 performance + 4 efficiency cores, as the executor detected them |
| Workers | 6 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure extract-50k remote-upload-5k triangle gpu-cost frame-pace rhi-conformance --driver system --adapter NVIDIA GeForce RTX 4070 Laptop GPU`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=upload::cost_of_the_remote_upload_of_5k)'` |
| Processor idle | 85.4% over the run |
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
| `task_role` | not applicable |
| `device.backend` | vulkan |
| `device.adapter` | NVIDIA GeForce RTX 4070 Laptop GPU |
| `device.driver` | NVIDIA 610.78 |
| `device.coherent_host_memory` | true |
| `calibration.chain_steps` | 5000 |
| `calibration.fastest_us` | 6.4 |
| `calibration.bands` | full under 1.25x the fastest chain, reduced under 2x, half at 2x or over |
| `calibration.probe.chains` | 6400 |
| `calibration.probe.placement.performance.chains` | 641 |
| `calibration.probe.placement.efficiency.chains` | 5743 |
| `calibration.probe.placement.moved.chains` | 16 |
| `calibration.probe.placement.unknown.chains` | 0 |
| `calibration.fastest_us.performance` | 6.4 |
| `calibration.fastest_us.efficiency` | 28.3 |
| `calibration.numbering_ratio` | 4.42 |
| `calibration.numbering` | the efficiency cores' fastest chain is at least 1.05 times the performance cores', as the class call's numbering assumes |
| `frame.p50_us` | 1809.8 |
| `frame.p99_us` | 3131.3 |
| `frame.max_us` | 4985.8 |
| `batch.p50_us` | 1145.8 |
| `batch.p99_us` | 2099.5 |
| `batch.max_us` | 3538.2 |
| `convert.p50_us` | 378.2 |
| `convert.p99_us` | 830.1 |
| `convert.max_us` | 1192.4 |
| `write.p50_us` | 262.5 |
| `write.p99_us` | 621.1 |
| `write.max_us` | 1092.7 |
| `calibration.p50_us` | 34.7 |
| `calibration.p99_us` | 52.2 |
| `calibration.max_us` | 435.1 |
| `band.full.frames` | 32 |
| `band.full.share_percent` | 2.2 |
| `band.full.frame.p50_us` | 401.9 |
| `band.full.batch.p50_us` | 264.8 |
| `band.full.convert.p50_us` | 83.9 |
| `band.full.write.p50_us` | 62.2 |
| `band.reduced.frames` | 29 |
| `band.reduced.share_percent` | 2.0 |
| `band.reduced.frame.p50_us` | 572.7 |
| `band.reduced.batch.p50_us` | 368.6 |
| `band.reduced.convert.p50_us` | 118.5 |
| `band.reduced.write.p50_us` | 95.4 |
| `band.half.frames` | 1379 |
| `band.half.share_percent` | 95.8 |
| `band.half.frame.p50_us` | 1830.5 |
| `band.half.batch.p50_us` | 1157.3 |
| `band.half.convert.p50_us` | 379.2 |
| `band.half.write.p50_us` | 264.8 |
| `performance.frames` | 1424 |
| `performance.share_percent` | 98.9 |
| `performance.frame.p50_us` | 1808.5 |
| `performance.frame.p99_us` | 3092.0 |
| `performance.frame.max_us` | 3677.8 |
| `performance.band.full.frames` | 32 |
| `performance.band.full.share_percent` | 2.2 |
| `performance.band.full.frame.p50_us` | 401.9 |
| `performance.band.full.batch.p50_us` | 264.8 |
| `performance.band.full.convert.p50_us` | 83.9 |
| `performance.band.full.write.p50_us` | 62.2 |
| `performance.band.reduced.frames` | 29 |
| `performance.band.reduced.share_percent` | 2.0 |
| `performance.band.reduced.frame.p50_us` | 572.7 |
| `performance.band.reduced.batch.p50_us` | 368.6 |
| `performance.band.reduced.convert.p50_us` | 118.5 |
| `performance.band.reduced.write.p50_us` | 95.4 |
| `performance.band.half.frames` | 1363 |
| `performance.band.half.share_percent` | 95.7 |
| `performance.band.half.frame.p50_us` | 1829.9 |
| `performance.band.half.batch.p50_us` | 1154.6 |
| `performance.band.half.convert.p50_us` | 379.2 |
| `performance.band.half.write.p50_us` | 265.1 |
| `rest.frames` | 16 |
| `rest.share_percent` | 1.1 |
| `rest.frame.p50_us` | 2347.9 |
| `rest.frame.p99_us` | 4985.8 |
| `rest.frame.max_us` | 4985.8 |
| `rest.band.full.frames` | 0 |
| `rest.band.full.share_percent` | 0.0 |
| `rest.band.reduced.frames` | 0 |
| `rest.band.reduced.share_percent` | 0.0 |
| `rest.band.half.frames` | 16 |
| `rest.band.half.share_percent` | 100.0 |
| `rest.band.half.frame.p50_us` | 2347.9 |
| `rest.band.half.batch.p50_us` | 1639.9 |
| `rest.band.half.convert.p50_us` | 348.4 |
| `rest.band.half.write.p50_us` | 239.2 |
| `placement.performance.frames` | 1424 |
| `placement.efficiency.frames` | 0 |
| `placement.moved.frames` | 16 |
| `placement.unknown.frames` | 0 |
| `unpaced.frame.p50_us` | 336.6 |
| `unpaced.frame.p99_us` | 879.7 |
| `unpaced.frame.max_us` | 1865.2 |
| `unpaced.batch.p50_us` | 218.0 |
| `unpaced.batch.p99_us` | 556.9 |
| `unpaced.batch.max_us` | 1169.2 |
| `unpaced.convert.p50_us` | 73.8 |
| `unpaced.convert.p99_us` | 201.9 |
| `unpaced.convert.max_us` | 513.1 |
| `unpaced.write.p50_us` | 41.2 |
| `unpaced.write.p99_us` | 152.3 |
| `unpaced.write.max_us` | 286.4 |
| `unpaced.calibration.p50_us` | 8.5 |
| `unpaced.calibration.p99_us` | 36.5 |
| `unpaced.calibration.max_us` | 118.5 |
| `unpaced.band.full.frames` | 692 |
| `unpaced.band.full.share_percent` | 48.1 |
| `unpaced.band.full.frame.p50_us` | 331.1 |
| `unpaced.band.full.batch.p50_us` | 216.1 |
| `unpaced.band.full.convert.p50_us` | 73.5 |
| `unpaced.band.full.write.p50_us` | 38.1 |
| `unpaced.band.reduced.frames` | 227 |
| `unpaced.band.reduced.share_percent` | 15.8 |
| `unpaced.band.reduced.frame.p50_us` | 341.5 |
| `unpaced.band.reduced.batch.p50_us` | 221.9 |
| `unpaced.band.reduced.convert.p50_us` | 74.3 |
| `unpaced.band.reduced.write.p50_us` | 46.0 |
| `unpaced.band.half.frames` | 521 |
| `unpaced.band.half.share_percent` | 36.2 |
| `unpaced.band.half.frame.p50_us` | 346.0 |
| `unpaced.band.half.batch.p50_us` | 224.8 |
| `unpaced.band.half.convert.p50_us` | 74.2 |
| `unpaced.band.half.write.p50_us` | 45.1 |
| `unpaced.performance.frames` | 1439 |
| `unpaced.performance.share_percent` | 99.9 |
| `unpaced.performance.frame.p50_us` | 336.6 |
| `unpaced.performance.frame.p99_us` | 879.7 |
| `unpaced.performance.frame.max_us` | 1865.2 |
| `unpaced.performance.band.full.frames` | 692 |
| `unpaced.performance.band.full.share_percent` | 48.1 |
| `unpaced.performance.band.full.frame.p50_us` | 331.1 |
| `unpaced.performance.band.full.batch.p50_us` | 216.1 |
| `unpaced.performance.band.full.convert.p50_us` | 73.5 |
| `unpaced.performance.band.full.write.p50_us` | 38.1 |
| `unpaced.performance.band.reduced.frames` | 227 |
| `unpaced.performance.band.reduced.share_percent` | 15.8 |
| `unpaced.performance.band.reduced.frame.p50_us` | 341.5 |
| `unpaced.performance.band.reduced.batch.p50_us` | 221.9 |
| `unpaced.performance.band.reduced.convert.p50_us` | 74.3 |
| `unpaced.performance.band.reduced.write.p50_us` | 46.0 |
| `unpaced.performance.band.half.frames` | 520 |
| `unpaced.performance.band.half.share_percent` | 36.1 |
| `unpaced.performance.band.half.frame.p50_us` | 346.0 |
| `unpaced.performance.band.half.batch.p50_us` | 224.8 |
| `unpaced.performance.band.half.convert.p50_us` | 74.2 |
| `unpaced.performance.band.half.write.p50_us` | 45.1 |
| `unpaced.rest.frames` | 1 |
| `unpaced.rest.share_percent` | 0.1 |
| `unpaced.rest.frame.p50_us` | 752.0 |
| `unpaced.rest.frame.p99_us` | 752.0 |
| `unpaced.rest.frame.max_us` | 752.0 |
| `unpaced.rest.band.full.frames` | 0 |
| `unpaced.rest.band.full.share_percent` | 0.0 |
| `unpaced.rest.band.reduced.frames` | 0 |
| `unpaced.rest.band.reduced.share_percent` | 0.0 |
| `unpaced.rest.band.half.frames` | 1 |
| `unpaced.rest.band.half.share_percent` | 100.0 |
| `unpaced.rest.band.half.frame.p50_us` | 752.0 |
| `unpaced.rest.band.half.batch.p50_us` | 477.7 |
| `unpaced.rest.band.half.convert.p50_us` | 163.4 |
| `unpaced.rest.band.half.write.p50_us` | 110.9 |
| `unpaced.placement.performance.frames` | 1439 |
| `unpaced.placement.efficiency.frames` | 0 |
| `unpaced.placement.moved.frames` | 1 |
| `unpaced.placement.unknown.frames` | 0 |
| `criterion.reads` | performance.frame.p50_us: the paced frames that began and ended on a performance core |
| `criterion.judges` | yes |
| `calibration.flag` | FLAGGED: under half the control's frames are `full`: the busy control cannot hold the run's fastest chain; a run slowed throughout is not flagged |
| `reader.reads` | 7200000 |
| `reader.retried_reads` | 2 |
| `reader.retry_rate` | 2.78e-7 |
| `unpaced.reader.reads` | 7200000 |
| `unpaced.reader.retried_reads` | 0 |
| `unpaced.reader.retry_rate` | 0.00e0 |
| `network.sends` | 341 |
| `buffer.bytes` | 2640000 |
| `buffer.bytes_per_slot` | 528 |
| `frames` | 1440 |
| `frames_started_late` | 3 |
| `rate_hz` | 144 |
| `send_hz` | 30 |
| `remote` | 5000 |
| `workers` | 6 |
| `ring.memory_class` | Upload |
| `ring.regions` | 3 |
| `ring.region_waits` | 0 |
| `ring.region_wait_us` | 0.0 |
| `unpaced.ring.region_waits` | 0 |
| `unpaced.ring.region_wait_us` | 0.0 |

## Output

```text

running 1 test
measure: task_role not applicable
measure: device.backend vulkan
measure: device.adapter NVIDIA GeForce RTX 4070 Laptop GPU
measure: device.driver NVIDIA 610.78
measure: device.coherent_host_memory true
measure: calibration.chain_steps 5000
measure: calibration.fastest_us 6.4
measure: calibration.bands full under 1.25x the fastest chain, reduced under 2x, half at 2x or over
measure: calibration.probe.chains 6400
measure: calibration.probe.placement.performance.chains 641
measure: calibration.probe.placement.efficiency.chains 5743
measure: calibration.probe.placement.moved.chains 16
measure: calibration.probe.placement.unknown.chains 0
measure: calibration.fastest_us.performance 6.4
measure: calibration.fastest_us.efficiency 28.3
measure: calibration.numbering_ratio 4.42
measure: calibration.numbering the efficiency cores' fastest chain is at least 1.05 times the performance cores', as the class call's numbering assumes
measure: frame.p50_us 1809.8
measure: frame.p99_us 3131.3
measure: frame.max_us 4985.8
measure: batch.p50_us 1145.8
measure: batch.p99_us 2099.5
measure: batch.max_us 3538.2
measure: convert.p50_us 378.2
measure: convert.p99_us 830.1
measure: convert.max_us 1192.4
measure: write.p50_us 262.5
measure: write.p99_us 621.1
measure: write.max_us 1092.7
measure: calibration.p50_us 34.7
measure: calibration.p99_us 52.2
measure: calibration.max_us 435.1
measure: band.full.frames 32
measure: band.full.share_percent 2.2
measure: band.full.frame.p50_us 401.9
measure: band.full.batch.p50_us 264.8
measure: band.full.convert.p50_us 83.9
measure: band.full.write.p50_us 62.2
measure: band.reduced.frames 29
measure: band.reduced.share_percent 2.0
measure: band.reduced.frame.p50_us 572.7
measure: band.reduced.batch.p50_us 368.6
measure: band.reduced.convert.p50_us 118.5
measure: band.reduced.write.p50_us 95.4
measure: band.half.frames 1379
measure: band.half.share_percent 95.8
measure: band.half.frame.p50_us 1830.5
measure: band.half.batch.p50_us 1157.3
measure: band.half.convert.p50_us 379.2
measure: band.half.write.p50_us 264.8
measure: performance.frames 1424
measure: performance.share_percent 98.9
measure: performance.frame.p50_us 1808.5
measure: performance.frame.p99_us 3092.0
measure: performance.frame.max_us 3677.8
measure: performance.band.full.frames 32
measure: performance.band.full.share_percent 2.2
measure: performance.band.full.frame.p50_us 401.9
measure: performance.band.full.batch.p50_us 264.8
measure: performance.band.full.convert.p50_us 83.9
measure: performance.band.full.write.p50_us 62.2
measure: performance.band.reduced.frames 29
measure: performance.band.reduced.share_percent 2.0
measure: performance.band.reduced.frame.p50_us 572.7
measure: performance.band.reduced.batch.p50_us 368.6
measure: performance.band.reduced.convert.p50_us 118.5
measure: performance.band.reduced.write.p50_us 95.4
measure: performance.band.half.frames 1363
measure: performance.band.half.share_percent 95.7
measure: performance.band.half.frame.p50_us 1829.9
measure: performance.band.half.batch.p50_us 1154.6
measure: performance.band.half.convert.p50_us 379.2
measure: performance.band.half.write.p50_us 265.1
measure: rest.frames 16
measure: rest.share_percent 1.1
measure: rest.frame.p50_us 2347.9
measure: rest.frame.p99_us 4985.8
measure: rest.frame.max_us 4985.8
measure: rest.band.full.frames 0
measure: rest.band.full.share_percent 0.0
measure: rest.band.reduced.frames 0
measure: rest.band.reduced.share_percent 0.0
measure: rest.band.half.frames 16
measure: rest.band.half.share_percent 100.0
measure: rest.band.half.frame.p50_us 2347.9
measure: rest.band.half.batch.p50_us 1639.9
measure: rest.band.half.convert.p50_us 348.4
measure: rest.band.half.write.p50_us 239.2
measure: placement.performance.frames 1424
measure: placement.efficiency.frames 0
measure: placement.moved.frames 16
measure: placement.unknown.frames 0
measure: unpaced.frame.p50_us 336.6
measure: unpaced.frame.p99_us 879.7
measure: unpaced.frame.max_us 1865.2
measure: unpaced.batch.p50_us 218.0
measure: unpaced.batch.p99_us 556.9
measure: unpaced.batch.max_us 1169.2
measure: unpaced.convert.p50_us 73.8
measure: unpaced.convert.p99_us 201.9
measure: unpaced.convert.max_us 513.1
measure: unpaced.write.p50_us 41.2
measure: unpaced.write.p99_us 152.3
measure: unpaced.write.max_us 286.4
measure: unpaced.calibration.p50_us 8.5
measure: unpaced.calibration.p99_us 36.5
measure: unpaced.calibration.max_us 118.5
measure: unpaced.band.full.frames 692
measure: unpaced.band.full.share_percent 48.1
measure: unpaced.band.full.frame.p50_us 331.1
measure: unpaced.band.full.batch.p50_us 216.1
measure: unpaced.band.full.convert.p50_us 73.5
measure: unpaced.band.full.write.p50_us 38.1
measure: unpaced.band.reduced.frames 227
measure: unpaced.band.reduced.share_percent 15.8
measure: unpaced.band.reduced.frame.p50_us 341.5
measure: unpaced.band.reduced.batch.p50_us 221.9
measure: unpaced.band.reduced.convert.p50_us 74.3
measure: unpaced.band.reduced.write.p50_us 46.0
measure: unpaced.band.half.frames 521
measure: unpaced.band.half.share_percent 36.2
measure: unpaced.band.half.frame.p50_us 346.0
measure: unpaced.band.half.batch.p50_us 224.8
measure: unpaced.band.half.convert.p50_us 74.2
measure: unpaced.band.half.write.p50_us 45.1
measure: unpaced.performance.frames 1439
measure: unpaced.performance.share_percent 99.9
measure: unpaced.performance.frame.p50_us 336.6
measure: unpaced.performance.frame.p99_us 879.7
measure: unpaced.performance.frame.max_us 1865.2
measure: unpaced.performance.band.full.frames 692
measure: unpaced.performance.band.full.share_percent 48.1
measure: unpaced.performance.band.full.frame.p50_us 331.1
measure: unpaced.performance.band.full.batch.p50_us 216.1
measure: unpaced.performance.band.full.convert.p50_us 73.5
measure: unpaced.performance.band.full.write.p50_us 38.1
measure: unpaced.performance.band.reduced.frames 227
measure: unpaced.performance.band.reduced.share_percent 15.8
measure: unpaced.performance.band.reduced.frame.p50_us 341.5
measure: unpaced.performance.band.reduced.batch.p50_us 221.9
measure: unpaced.performance.band.reduced.convert.p50_us 74.3
measure: unpaced.performance.band.reduced.write.p50_us 46.0
measure: unpaced.performance.band.half.frames 520
measure: unpaced.performance.band.half.share_percent 36.1
measure: unpaced.performance.band.half.frame.p50_us 346.0
measure: unpaced.performance.band.half.batch.p50_us 224.8
measure: unpaced.performance.band.half.convert.p50_us 74.2
measure: unpaced.performance.band.half.write.p50_us 45.1
measure: unpaced.rest.frames 1
measure: unpaced.rest.share_percent 0.1
measure: unpaced.rest.frame.p50_us 752.0
measure: unpaced.rest.frame.p99_us 752.0
measure: unpaced.rest.frame.max_us 752.0
measure: unpaced.rest.band.full.frames 0
measure: unpaced.rest.band.full.share_percent 0.0
measure: unpaced.rest.band.reduced.frames 0
measure: unpaced.rest.band.reduced.share_percent 0.0
measure: unpaced.rest.band.half.frames 1
measure: unpaced.rest.band.half.share_percent 100.0
measure: unpaced.rest.band.half.frame.p50_us 752.0
measure: unpaced.rest.band.half.batch.p50_us 477.7
measure: unpaced.rest.band.half.convert.p50_us 163.4
measure: unpaced.rest.band.half.write.p50_us 110.9
measure: unpaced.placement.performance.frames 1439
measure: unpaced.placement.efficiency.frames 0
measure: unpaced.placement.moved.frames 1
measure: unpaced.placement.unknown.frames 0
measure: criterion.reads performance.frame.p50_us: the paced frames that began and ended on a performance core
measure: criterion.judges yes
measure: calibration.flag FLAGGED: under half the control's frames are `full`: the busy control cannot hold the run's fastest chain; a run slowed throughout is not flagged
measure: reader.reads 7200000
measure: reader.retried_reads 2
measure: reader.retry_rate 2.78e-7
measure: unpaced.reader.reads 7200000
measure: unpaced.reader.retried_reads 0
measure: unpaced.reader.retry_rate 0.00e0
measure: network.sends 341
measure: buffer.bytes 2640000
measure: buffer.bytes_per_slot 528
measure: frames 1440
measure: frames_started_late 3
measure: rate_hz 144
measure: send_hz 30
measure: remote 5000
measure: workers 6
measure: ring.memory_class Upload
measure: ring.regions 3
measure: ring.region_waits 0
measure: ring.region_wait_us 0.0
measure: unpaced.ring.region_waits 0
measure: unpaced.ring.region_wait_us 0.0
test upload::cost_of_the_remote_upload_of_5k ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 12.39s
```
