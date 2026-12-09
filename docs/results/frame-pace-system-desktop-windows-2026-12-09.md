# frame-pace under system, desktop-windows, 2026-12-09

The client binary shown and paced by its timer root, each frame and each present call stamped: the lateness of each frame's first tick, the record, its width and longest job, the submit and the hold, the present call's parts, `waiting`, and the latch's age at the display against the floor swept across the refresh. Threshold: none: recorded; the lateness read against D144's 1 ms on Windows and D156's 50 us on macOS, and D162's four readings (milestone 2 plan, section 4, row `frame-pace`).

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 15 frame workers, the default executor's |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure triangle frame-pace --driver system --adapter RX 9060`, which ran `target/release/lactose-app-client --shaders target/measure/shaders/shaders --cache target/measure/frame-pace/system/pipeline-cache.bin --adapter 'RX 9060' --seconds 60 --stamps target/measure/frame-pace/system/real.stamps` |
| Processor idle | 97.4% over the run |
| Device | AMD Radeon RX 9060 XT, vendor 0x1002, device 0x7590 |
| Driver | AMD proprietary driver 26.11.2 (LLPC), driver version 2.0.416, `--driver system` |
| Vulkan | the device's API 1.4.359, the instance's 1.4.363 |
| Loader | the system's, instance version 1.4.363 |
| Validation | off: no layer loaded, as `vulkaninfo` under the same environment lists none; the loader's implicit and explicit layer paths an empty directory (`VK_IMPLICIT_LAYER_PATH`, `VK_LAYER_PATH`) and no loader settings file in reach; no Metal API or shader validation |
| Presentation | a window, the present thread drawing each frame's offscreen target to the swapchain's image, no validator on; the display's rate unread: `frame-pace` reads the display mode's rate on macOS alone; whether the window was occluded is not read, `lactose-platform` forwarding none of winit's `WindowEvent::Occluded`, and whether another client was drawing is not read; the display held awake by the caller |
| Ring memory | type 1 of 16, HOST_VISIBLE + HOST_COHERENT (0x0006): the first `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the buffer's own memory-type bits unreported |
| Environment | `VK_LOADER_DRIVERS_DISABLE=*dzn_icd.*`, `VK_IMPLICIT_LAYER_PATH=target/measure/no-layers`, `VK_LAYER_PATH=target/measure/no-layers`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1`, `LACTOSE_GPU_ADAPTER=RX 9060` |
| Runs | the real-time run of 60 s, the minimised run, each run's command and load in the output below; every figure is the binary's own stamps, taken while a run asks for them, each stamp one lock |
| Readings | the lateness is the first tick's start against the deadline, split into the timer's wake (the deadline to `Shown::frame`'s call) and the engine's start (the call to the first tick), and read at its P99, the count over the criterion a figure beside it; the frame before a late one is classed by what it deferred, or as `joined_at_limit` where its call returned at or after this frame's deadline less `JOIN_MARGIN`, its join having waited to its limit, or as `joined` where it returned sooner; reading 1 counts the submits that began during a present's driver call by the two spans' stamps, a submit that began before a call and ran into it being its own cost, and reads them against the driver call on a shared queue and, on two queues, by their P99's excess over the P99 of the submits begun outside one, a defect past the latter's P50-to-P99 spread; a missing `join_margin_ns` or `shed_depth` is written as unread; a present call's parts are its waits (for its last read, the resize and, where the present side holds its bound of four encoders, the oldest one's read; none waits for the present's own submit), the acquire, the record (the encoder's reset or creation and the blit's recording), the driver's call (`Swapchain::present`: the wait for the image's last-present fence, then the submit and the present under the queue's lock) and the rest; `waiting` counts presents displayed and not yet reported as well, and `undisplayed` counts those not yet displayed by their own display times; a display report earlier than its present's return is dropped and counted, and a present with no display report kept, the last calls' among them and those whose report was dropped, counted as missing; the latch's median age at the display depends on the latches' phase against the refresh, which `latch_phase` gives; the grid test is D162's, the reported refresh refined by the floor run's fit to five parts in 10,000 at most, beside the period the free fit lands on |

## Figures

| Figure | Value |
|---|---|
| `display.rate` | unread: `frame-pace` reads the display mode's rate on macOS alone |
| `floor` | no floor: the swapchain reports no display times |
| `display_times.why` | `lactose-rhi-vulkan` reads display times from `VK_GOOGLE_display_timing` alone, and D162 admits `VK_EXT_present_timing` and `VK_KHR_present_wait`'s completions only once a run shows they follow the display: a driver that offers neither of the first two, as KosmicKrisp offers neither, reports none |
| `real.frame_worker_count` | 15 |
| `real.run_job_width` | 14 |
| `real.queues` | QueueLayout { compute: Own, present: Own } |
| `real.scale` | 1000 |
| `real.tick_period_ns` | 16666666 |
| `real.join_margin_ns` | 2000000 |
| `real.shed_depth` | 3 |
| `real.recorders` | installed |
| `real.frames` | 3601 |
| `real.lateness.p50_us` | 4.4 |
| `real.lateness.p99_us` | 212.0 |
| `real.lateness.max_us` | 1340.6 |
| `real.lateness.wake.p50_us` | 2.2 |
| `real.lateness.wake.p99_us` | 209.9 |
| `real.lateness.wake.max_us` | 1338.8 |
| `real.lateness.start.p50_us` | 1.8 |
| `real.lateness.start.p99_us` | 4.4 |
| `real.lateness.start.max_us` | 31.2 |
| `real.frame_call.p50_us` | 237.2 |
| `real.frame_call.p99_us` | 324.2 |
| `real.frame_call.max_us` | 690.7 |
| `real.joined.queued` | 3600 |
| `real.behind` | 0 |
| `real.stats` | drawn=3600 hidden=0 waited=0 busy=0 torn=0 queued=3600 held=0 shed=0 shown=3599 resets=0 |
| `real.record.p50_us` | 88.4 |
| `real.record.p99_us` | 136.6 |
| `real.record.max_us` | 1236.2 |
| `real.width.max` | 3 |
| `real.width.at_frame_worker_count` | 0 |
| `real.longest_job.p50_us` | 33.9 |
| `real.longest_job.p99_us` | 57.0 |
| `real.longest_job.max_us` | 185.4 |
| `real.closures` | 7202 |
| `real.submit.p50_us` | 106.1 |
| `real.submit.p99_us` | 185.0 |
| `real.submit.max_us` | 233.7 |
| `real.submit.began_during_driver` | 0 of 3601 |
| `real.submit.began_during` | none |
| `real.submit.began_outside.p50_us` | 106.1 |
| `real.submit.began_outside.p99_us` | 185.0 |
| `real.submit.began_outside.max_us` | 233.7 |
| `real.submit.began_during.excess_p99_us` | none |
| `real.present.calls` | 3601 |
| `real.present.presented` | 3601 |
| `real.present.waits.p50_us` | 0.0 |
| `real.present.waits.p90_us` | 0.0 |
| `real.present.waits.p99_us` | 0.0 |
| `real.present.waits.max_us` | 8163.8 |
| `real.present.acquire.p50_us` | 53.7 |
| `real.present.acquire.p90_us` | 194.5 |
| `real.present.acquire.p99_us` | 212.7 |
| `real.present.acquire.max_us` | 230.7 |
| `real.present.record.p50_us` | 18.4 |
| `real.present.record.p90_us` | 84.9 |
| `real.present.record.p99_us` | 147.4 |
| `real.present.record.max_us` | 176.6 |
| `real.present.driver.p50_us` | 152.1 |
| `real.present.driver.p90_us` | 283.6 |
| `real.present.driver.p99_us` | 366.0 |
| `real.present.driver.max_us` | 2029.8 |
| `real.present.rest.p50_us` | 1.4 |
| `real.present.rest.p90_us` | 2.3 |
| `real.present.rest.p99_us` | 3.6 |
| `real.present.rest.max_us` | 118.6 |
| `real.present.call.p50_us` | 230.0 |
| `real.present.call.p90_us` | 514.2 |
| `real.present.call.p99_us` | 605.1 |
| `real.present.call.max_us` | 10414.5 |
| `real.waiting.reported` | 0 |
| `real.waiting.max` | none |
| `real.waiting.two_or_more_percent` | 0.0 |
| `real.images` | 3 |
| `real.display_times` | none |
| `real.display.kept` | 0 |
| `real.display.dropped_before_return` | 0 |
| `real.display.missing` | 3601 |
| `real.undisplayed` | unread: no display times |
| `real.age_return.p50_us` | 361.8 |
| `real.age_return.p99_us` | 750.0 |
| `real.age_return.max_us` | 10495.0 |
| `real.age_display` | none |
| `real.age_display.dropped_below_half_floor` | 0 |
| `real.latch_phase` | unread: no display times |
| `real.flag.waiting_stayed_low` | no |
| `real.reading.submit_against_driver` | recorded: no submit began during a present's driver call (0 of 3601) on two queues: the submit's P99 185.0 us beside the driver call's 366.0 us is the submit's own |
| `real.reading.hold_against_driver` | not read: the present role has a queue of its own |
| `real.reading.latch_against_floor` | unread: no floor |
| `real.reading.busy_beside_record` | 0 busy beside the record's P99 136.6 us |
| `real.lateness.over_limit` | 1 of 3601 |
| `real.lateness.over_limit_by_the_wake` | 1 |
| `real.reading.lateness_beside_width` | recorded: the P99 212.0 us is within the criterion's 1000.0 us; 1 of 3601 frames over it, 1 of them by the timer's wake alone |
| `real.lateness.after_first.count` | 1 |
| `real.lateness.after_first.p50_us` | 13.2 |
| `real.lateness.after_first.p99_us` | 13.2 |
| `real.lateness.after_first.max_us` | 13.2 |
| `real.lateness.after_joined.count` | 3599 |
| `real.lateness.after_joined.p50_us` | 4.4 |
| `real.lateness.after_joined.p99_us` | 215.5 |
| `real.lateness.after_joined.max_us` | 1340.6 |
| `real.lateness.after_nothing_joined.count` | 1 |
| `real.lateness.after_nothing_joined.p50_us` | 11.1 |
| `real.lateness.after_nothing_joined.p99_us` | 11.1 |
| `real.lateness.after_nothing_joined.max_us` | 11.1 |
| `minimised.frame_worker_count` | 15 |
| `minimised.run_job_width` | 14 |
| `minimised.queues` | QueueLayout { compute: Own, present: Own } |
| `minimised.scale` | 1000 |
| `minimised.tick_period_ns` | 16666666 |
| `minimised.join_margin_ns` | 2000000 |
| `minimised.shed_depth` | 3 |
| `minimised.recorders` | installed |
| `minimised.frames` | 3601 |
| `minimised.lateness.p50_us` | 5.0 |
| `minimised.lateness.p99_us` | 232.0 |
| `minimised.lateness.max_us` | 956.6 |
| `minimised.lateness.wake.p50_us` | 2.6 |
| `minimised.lateness.wake.p99_us` | 229.4 |
| `minimised.lateness.wake.max_us` | 955.3 |
| `minimised.lateness.start.p50_us` | 1.8 |
| `minimised.lateness.start.p99_us` | 4.7 |
| `minimised.lateness.start.max_us` | 36.5 |
| `minimised.frame_call.p50_us` | 249.8 |
| `minimised.frame_call.p99_us` | 346.0 |
| `minimised.frame_call.max_us` | 761.5 |
| `minimised.joined.hidden` | 3600 |
| `minimised.behind` | 0 |
| `minimised.stats` | drawn=0 hidden=3600 waited=0 busy=0 torn=0 queued=0 held=0 shed=0 shown=0 resets=0 |
| `minimised.record` | none |
| `minimised.width.max` | none |
| `minimised.width.at_frame_worker_count` | 0 |
| `minimised.longest_job` | none |
| `minimised.closures` | 0 |
| `minimised.submit` | none |
| `minimised.submit.began_during_driver` | 0 of 0 |
| `minimised.submit.began_during` | none |
| `minimised.submit.began_outside` | none |
| `minimised.submit.began_during.excess_p99_us` | none |
| `minimised.present.calls` | 0 |
| `minimised.present.presented` | 0 |
| `minimised.present.waits` | none |
| `minimised.present.acquire` | none |
| `minimised.present.record` | none |
| `minimised.present.driver` | none |
| `minimised.present.rest` | none |
| `minimised.present.call` | none |
| `minimised.waiting.reported` | 0 |
| `minimised.waiting.max` | none |
| `minimised.waiting.two_or_more_percent` | 0.0 |
| `minimised.images` | none |
| `minimised.display_times` | none |
| `minimised.display.kept` | 0 |
| `minimised.display.dropped_before_return` | 0 |
| `minimised.display.missing` | 0 |
| `minimised.undisplayed` | unread: no display times |
| `minimised.age_return` | none |
| `minimised.age_display` | none |
| `minimised.age_display.dropped_below_half_floor` | 0 |
| `minimised.latch_phase` | unread: no display times |
| `minimised.flag.waiting_stayed_low` | no |
| `minimised.reading.submit_against_driver` | unread: no submit or no driver call |
| `minimised.reading.hold_against_driver` | not read: the present role has a queue of its own |
| `minimised.reading.latch_against_floor` | unread: no floor |
| `minimised.reading.busy_beside_record` | 0 busy beside the record's P99 none us |
| `minimised.lateness.over_limit` | 0 of 3601 |
| `minimised.lateness.over_limit_by_the_wake` | 0 |
| `minimised.reading.lateness_beside_width` | recorded: the P99 232.0 us is within the criterion's 1000.0 us; 0 of 3601 frames over it, 0 of them by the timer's wake alone |
| `minimised.lateness.after_first.count` | 1 |
| `minimised.lateness.after_first.p50_us` | 12.8 |
| `minimised.lateness.after_first.p99_us` | 12.8 |
| `minimised.lateness.after_first.max_us` | 12.8 |
| `minimised.lateness.after_joined.count` | 3599 |
| `minimised.lateness.after_joined.p50_us` | 5.0 |
| `minimised.lateness.after_joined.p99_us` | 233.3 |
| `minimised.lateness.after_joined.max_us` | 956.6 |
| `minimised.lateness.after_nothing_joined.count` | 1 |
| `minimised.lateness.after_nothing_joined.p50_us` | 14.9 |
| `minimised.lateness.after_nothing_joined.p99_us` | 14.9 |
| `minimised.lateness.after_nothing_joined.max_us` | 14.9 |

## Output

```text
real: `target/release/lactose-app-client --shaders target/measure/shaders/shaders --cache target/measure/frame-pace/system/pipeline-cache.bin --adapter 'RX 9060' --seconds 60 --stamps target/measure/frame-pace/system/real.stamps`, load unknown before, unknown after
gpu: lactose-app-client, its standard output in full:
Outcome { packs: 0, frames: 3601, drew: 3600, held: 0, shed: 0, dropped: 0, busy: 0, counts: None, surely: None, messages: 0 }
gpu: lactose-app-client, its standard error in full:
2026-12-09T03:58:49.008418Z  INFO lactose_app_client: DeviceInfo { backend: "vulkan", adapter: "AMD Radeon RX 9060 XT", driver: "AMD proprietary driver 26.11.2 (LLPC)" }
2026-12-09T03:58:49.008475Z  INFO lactose_app_client: QueueLayout { compute: Own, present: Own }
2026-12-09T03:59:49.029283Z  INFO lane{name="present"}: lactose_app_client: the present side's close: 3601 calls, 0 of them began with their oldest read pending, 0 resets of a reached encoder refused
minimised: `target/release/lactose-app-client --shaders target/measure/shaders/shaders --cache target/measure/frame-pace/system/pipeline-cache.bin --adapter 'RX 9060' --seconds 60 --minimised --stamps target/measure/frame-pace/system/minimised.stamps`, load unknown before, unknown after
gpu: lactose-app-client, its standard output in full:
Outcome { packs: 0, frames: 3601, drew: 0, held: 0, shed: 0, dropped: 0, busy: 0, counts: None, surely: None, messages: 0 }
gpu: lactose-app-client, its standard error in full:
2026-12-09T03:59:49.381114Z  INFO lactose_app_client: DeviceInfo { backend: "vulkan", adapter: "AMD Radeon RX 9060 XT", driver: "AMD proprietary driver 26.11.2 (LLPC)" }
2026-12-09T03:59:49.381149Z  INFO lactose_app_client: QueueLayout { compute: Own, present: Own }
2026-12-09T04:00:49.402076Z  INFO lane{name="present"}: lactose_app_client: the present side's close: 0 calls, 0 of them began with their oldest read pending, 0 resets of a reached encoder refused
```
