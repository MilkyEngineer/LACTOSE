# remote-upload-5k, desktop-windows, 2026-12-09

Milestone 2's criterion 5: the remote upload of 5,000 interpolated entities into the device's ring, paced at 144 Hz, one writer pushing every slot at 30 Hz. Threshold: 1 ms for the median of the paced frames that began and ended on a performance core, every frame on a machine with one class of core, with their share, and no verdict with under a tenth of them or with the numbering flagged; their P99 over 2 ms a finding (milestone 2 plan, section 4, criterion 5; D164; verification rows 19 and 102).

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 8 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure extract-50k remote-upload-5k triangle gpu-cost frame-pace rhi-conformance --driver system --adapter RX 9060`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=upload::cost_of_the_remote_upload_of_5k)'` |
| Processor idle | 96.4% over the run |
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
| `calibration.chain_steps` | 5000 |
| `calibration.fastest_us` | 3.5 |
| `calibration.bands` | full under 1.25x the fastest chain, reduced under 2x, half at 2x or over |
| `calibration.probe.chains` | 12800 |
| `calibration.probe.placement.performance.chains` | 12800 |
| `calibration.probe.placement.efficiency.chains` | 0 |
| `calibration.probe.placement.moved.chains` | 0 |
| `calibration.probe.placement.unknown.chains` | 0 |
| `calibration.fastest_us.performance` | 3.5 |
| `calibration.fastest_us.efficiency` | none: no frame or probe chain ran on the class |
| `calibration.numbering` | not shown: no frame or probe chain ran on one of the classes |
| `frame.p50_us` | 277.7 |
| `frame.p99_us` | 555.1 |
| `frame.max_us` | 732.4 |
| `batch.p50_us` | 183.7 |
| `batch.p99_us` | 392.5 |
| `batch.max_us` | 627.2 |
| `convert.p50_us` | 55.2 |
| `convert.p99_us` | 110.1 |
| `convert.max_us` | 151.0 |
| `write.p50_us` | 36.4 |
| `write.p99_us` | 88.4 |
| `write.max_us` | 291.3 |
| `calibration.p50_us` | 5.5 |
| `calibration.p99_us` | 8.1 |
| `calibration.max_us` | 23.7 |
| `band.full.frames` | 653 |
| `band.full.share_percent` | 45.3 |
| `band.full.frame.p50_us` | 244.9 |
| `band.full.batch.p50_us` | 168.1 |
| `band.full.convert.p50_us` | 43.7 |
| `band.full.write.p50_us` | 33.1 |
| `band.reduced.frames` | 546 |
| `band.reduced.share_percent` | 37.9 |
| `band.reduced.frame.p50_us` | 335.9 |
| `band.reduced.batch.p50_us` | 238.0 |
| `band.reduced.convert.p50_us` | 60.2 |
| `band.reduced.write.p50_us` | 37.3 |
| `band.half.frames` | 241 |
| `band.half.share_percent` | 16.7 |
| `band.half.frame.p50_us` | 354.7 |
| `band.half.batch.p50_us` | 233.8 |
| `band.half.convert.p50_us` | 74.5 |
| `band.half.write.p50_us` | 44.1 |
| `performance.frames` | 1440 |
| `performance.share_percent` | 100.0 |
| `performance.frame.p50_us` | 277.7 |
| `performance.frame.p99_us` | 555.1 |
| `performance.frame.max_us` | 732.4 |
| `performance.band.full.frames` | 653 |
| `performance.band.full.share_percent` | 45.3 |
| `performance.band.full.frame.p50_us` | 244.9 |
| `performance.band.full.batch.p50_us` | 168.1 |
| `performance.band.full.convert.p50_us` | 43.7 |
| `performance.band.full.write.p50_us` | 33.1 |
| `performance.band.reduced.frames` | 546 |
| `performance.band.reduced.share_percent` | 37.9 |
| `performance.band.reduced.frame.p50_us` | 335.9 |
| `performance.band.reduced.batch.p50_us` | 238.0 |
| `performance.band.reduced.convert.p50_us` | 60.2 |
| `performance.band.reduced.write.p50_us` | 37.3 |
| `performance.band.half.frames` | 241 |
| `performance.band.half.share_percent` | 16.7 |
| `performance.band.half.frame.p50_us` | 354.7 |
| `performance.band.half.batch.p50_us` | 233.8 |
| `performance.band.half.convert.p50_us` | 74.5 |
| `performance.band.half.write.p50_us` | 44.1 |
| `rest.frames` | 0 |
| `rest.share_percent` | 0.0 |
| `placement.performance.frames` | 1440 |
| `placement.efficiency.frames` | 0 |
| `placement.moved.frames` | 0 |
| `placement.unknown.frames` | 0 |
| `unpaced.frame.p50_us` | 230.8 |
| `unpaced.frame.p99_us` | 305.1 |
| `unpaced.frame.max_us` | 444.1 |
| `unpaced.batch.p50_us` | 163.3 |
| `unpaced.batch.p99_us` | 208.7 |
| `unpaced.batch.max_us` | 328.2 |
| `unpaced.convert.p50_us` | 44.1 |
| `unpaced.convert.p99_us` | 72.4 |
| `unpaced.convert.max_us` | 90.9 |
| `unpaced.write.p50_us` | 24.0 |
| `unpaced.write.p99_us` | 39.1 |
| `unpaced.write.max_us` | 153.1 |
| `unpaced.calibration.p50_us` | 3.7 |
| `unpaced.calibration.p99_us` | 4.1 |
| `unpaced.calibration.max_us` | 8.2 |
| `unpaced.band.full.frames` | 1431 |
| `unpaced.band.full.share_percent` | 99.4 |
| `unpaced.band.full.frame.p50_us` | 230.7 |
| `unpaced.band.full.batch.p50_us` | 163.1 |
| `unpaced.band.full.convert.p50_us` | 44.1 |
| `unpaced.band.full.write.p50_us` | 24.0 |
| `unpaced.band.reduced.frames` | 0 |
| `unpaced.band.reduced.share_percent` | 0.0 |
| `unpaced.band.half.frames` | 9 |
| `unpaced.band.half.share_percent` | 0.6 |
| `unpaced.band.half.frame.p50_us` | 396.9 |
| `unpaced.band.half.batch.p50_us` | 293.4 |
| `unpaced.band.half.convert.p50_us` | 72.1 |
| `unpaced.band.half.write.p50_us` | 34.4 |
| `unpaced.performance.frames` | 1440 |
| `unpaced.performance.share_percent` | 100.0 |
| `unpaced.performance.frame.p50_us` | 230.8 |
| `unpaced.performance.frame.p99_us` | 305.1 |
| `unpaced.performance.frame.max_us` | 444.1 |
| `unpaced.performance.band.full.frames` | 1431 |
| `unpaced.performance.band.full.share_percent` | 99.4 |
| `unpaced.performance.band.full.frame.p50_us` | 230.7 |
| `unpaced.performance.band.full.batch.p50_us` | 163.1 |
| `unpaced.performance.band.full.convert.p50_us` | 44.1 |
| `unpaced.performance.band.full.write.p50_us` | 24.0 |
| `unpaced.performance.band.reduced.frames` | 0 |
| `unpaced.performance.band.reduced.share_percent` | 0.0 |
| `unpaced.performance.band.half.frames` | 9 |
| `unpaced.performance.band.half.share_percent` | 0.6 |
| `unpaced.performance.band.half.frame.p50_us` | 396.9 |
| `unpaced.performance.band.half.batch.p50_us` | 293.4 |
| `unpaced.performance.band.half.convert.p50_us` | 72.1 |
| `unpaced.performance.band.half.write.p50_us` | 34.4 |
| `unpaced.rest.frames` | 0 |
| `unpaced.rest.share_percent` | 0.0 |
| `unpaced.placement.performance.frames` | 1440 |
| `unpaced.placement.efficiency.frames` | 0 |
| `unpaced.placement.moved.frames` | 0 |
| `unpaced.placement.unknown.frames` | 0 |
| `criterion.reads` | frame.p50_us: every paced frame, the machine having one class of core |
| `criterion.judges` | yes |
| `calibration.flag` | no |
| `reader.reads` | 7200000 |
| `reader.retried_reads` | 2972 |
| `reader.retry_rate` | 4.13e-4 |
| `unpaced.reader.reads` | 7200000 |
| `unpaced.reader.retried_reads` | 22 |
| `unpaced.reader.retry_rate` | 3.06e-6 |
| `network.sends` | 323 |
| `buffer.bytes` | 2640000 |
| `buffer.bytes_per_slot` | 528 |
| `frames` | 1440 |
| `frames_started_late` | 0 |
| `rate_hz` | 144 |
| `send_hz` | 30 |
| `remote` | 5000 |
| `workers` | 8 |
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
measure: device.adapter AMD Radeon RX 9060 XT
measure: device.driver AMD proprietary driver 26.11.2 (LLPC)
measure: device.coherent_host_memory true
measure: calibration.chain_steps 5000
measure: calibration.fastest_us 3.5
measure: calibration.bands full under 1.25x the fastest chain, reduced under 2x, half at 2x or over
measure: calibration.probe.chains 12800
measure: calibration.probe.placement.performance.chains 12800
measure: calibration.probe.placement.efficiency.chains 0
measure: calibration.probe.placement.moved.chains 0
measure: calibration.probe.placement.unknown.chains 0
measure: calibration.fastest_us.performance 3.5
measure: calibration.fastest_us.efficiency none: no frame or probe chain ran on the class
measure: calibration.numbering not shown: no frame or probe chain ran on one of the classes
measure: frame.p50_us 277.7
measure: frame.p99_us 555.1
measure: frame.max_us 732.4
measure: batch.p50_us 183.7
measure: batch.p99_us 392.5
measure: batch.max_us 627.2
measure: convert.p50_us 55.2
measure: convert.p99_us 110.1
measure: convert.max_us 151.0
measure: write.p50_us 36.4
measure: write.p99_us 88.4
measure: write.max_us 291.3
measure: calibration.p50_us 5.5
measure: calibration.p99_us 8.1
measure: calibration.max_us 23.7
measure: band.full.frames 653
measure: band.full.share_percent 45.3
measure: band.full.frame.p50_us 244.9
measure: band.full.batch.p50_us 168.1
measure: band.full.convert.p50_us 43.7
measure: band.full.write.p50_us 33.1
measure: band.reduced.frames 546
measure: band.reduced.share_percent 37.9
measure: band.reduced.frame.p50_us 335.9
measure: band.reduced.batch.p50_us 238.0
measure: band.reduced.convert.p50_us 60.2
measure: band.reduced.write.p50_us 37.3
measure: band.half.frames 241
measure: band.half.share_percent 16.7
measure: band.half.frame.p50_us 354.7
measure: band.half.batch.p50_us 233.8
measure: band.half.convert.p50_us 74.5
measure: band.half.write.p50_us 44.1
measure: performance.frames 1440
measure: performance.share_percent 100.0
measure: performance.frame.p50_us 277.7
measure: performance.frame.p99_us 555.1
measure: performance.frame.max_us 732.4
measure: performance.band.full.frames 653
measure: performance.band.full.share_percent 45.3
measure: performance.band.full.frame.p50_us 244.9
measure: performance.band.full.batch.p50_us 168.1
measure: performance.band.full.convert.p50_us 43.7
measure: performance.band.full.write.p50_us 33.1
measure: performance.band.reduced.frames 546
measure: performance.band.reduced.share_percent 37.9
measure: performance.band.reduced.frame.p50_us 335.9
measure: performance.band.reduced.batch.p50_us 238.0
measure: performance.band.reduced.convert.p50_us 60.2
measure: performance.band.reduced.write.p50_us 37.3
measure: performance.band.half.frames 241
measure: performance.band.half.share_percent 16.7
measure: performance.band.half.frame.p50_us 354.7
measure: performance.band.half.batch.p50_us 233.8
measure: performance.band.half.convert.p50_us 74.5
measure: performance.band.half.write.p50_us 44.1
measure: rest.frames 0
measure: rest.share_percent 0.0
measure: placement.performance.frames 1440
measure: placement.efficiency.frames 0
measure: placement.moved.frames 0
measure: placement.unknown.frames 0
measure: unpaced.frame.p50_us 230.8
measure: unpaced.frame.p99_us 305.1
measure: unpaced.frame.max_us 444.1
measure: unpaced.batch.p50_us 163.3
measure: unpaced.batch.p99_us 208.7
measure: unpaced.batch.max_us 328.2
measure: unpaced.convert.p50_us 44.1
measure: unpaced.convert.p99_us 72.4
measure: unpaced.convert.max_us 90.9
measure: unpaced.write.p50_us 24.0
measure: unpaced.write.p99_us 39.1
measure: unpaced.write.max_us 153.1
measure: unpaced.calibration.p50_us 3.7
measure: unpaced.calibration.p99_us 4.1
measure: unpaced.calibration.max_us 8.2
measure: unpaced.band.full.frames 1431
measure: unpaced.band.full.share_percent 99.4
measure: unpaced.band.full.frame.p50_us 230.7
measure: unpaced.band.full.batch.p50_us 163.1
measure: unpaced.band.full.convert.p50_us 44.1
measure: unpaced.band.full.write.p50_us 24.0
measure: unpaced.band.reduced.frames 0
measure: unpaced.band.reduced.share_percent 0.0
measure: unpaced.band.half.frames 9
measure: unpaced.band.half.share_percent 0.6
measure: unpaced.band.half.frame.p50_us 396.9
measure: unpaced.band.half.batch.p50_us 293.4
measure: unpaced.band.half.convert.p50_us 72.1
measure: unpaced.band.half.write.p50_us 34.4
measure: unpaced.performance.frames 1440
measure: unpaced.performance.share_percent 100.0
measure: unpaced.performance.frame.p50_us 230.8
measure: unpaced.performance.frame.p99_us 305.1
measure: unpaced.performance.frame.max_us 444.1
measure: unpaced.performance.band.full.frames 1431
measure: unpaced.performance.band.full.share_percent 99.4
measure: unpaced.performance.band.full.frame.p50_us 230.7
measure: unpaced.performance.band.full.batch.p50_us 163.1
measure: unpaced.performance.band.full.convert.p50_us 44.1
measure: unpaced.performance.band.full.write.p50_us 24.0
measure: unpaced.performance.band.reduced.frames 0
measure: unpaced.performance.band.reduced.share_percent 0.0
measure: unpaced.performance.band.half.frames 9
measure: unpaced.performance.band.half.share_percent 0.6
measure: unpaced.performance.band.half.frame.p50_us 396.9
measure: unpaced.performance.band.half.batch.p50_us 293.4
measure: unpaced.performance.band.half.convert.p50_us 72.1
measure: unpaced.performance.band.half.write.p50_us 34.4
measure: unpaced.rest.frames 0
measure: unpaced.rest.share_percent 0.0
measure: unpaced.placement.performance.frames 1440
measure: unpaced.placement.efficiency.frames 0
measure: unpaced.placement.moved.frames 0
measure: unpaced.placement.unknown.frames 0
measure: criterion.reads frame.p50_us: every paced frame, the machine having one class of core
measure: criterion.judges yes
measure: calibration.flag no
measure: reader.reads 7200000
measure: reader.retried_reads 2972
measure: reader.retry_rate 4.13e-4
measure: unpaced.reader.reads 7200000
measure: unpaced.reader.retried_reads 22
measure: unpaced.reader.retry_rate 3.06e-6
measure: network.sends 323
measure: buffer.bytes 2640000
measure: buffer.bytes_per_slot 528
measure: frames 1440
measure: frames_started_late 0
measure: rate_hz 144
measure: send_hz 30
measure: remote 5000
measure: workers 8
measure: ring.memory_class Upload
measure: ring.regions 3
measure: ring.region_waits 0
measure: ring.region_wait_us 0.0
measure: unpaced.ring.region_waits 0
measure: unpaced.ring.region_wait_us 0.0
test upload::cost_of_the_remote_upload_of_5k ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 10.93s
```
