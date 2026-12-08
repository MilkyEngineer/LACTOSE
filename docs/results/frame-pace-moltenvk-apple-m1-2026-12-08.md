# frame-pace under moltenvk, apple-m1, 2026-12-08

The client binary shown and paced by its timer root, each frame and each present call stamped: the lateness of each frame's first tick, the record, its width and longest job, the submit and the hold, the present call's parts, `waiting`, and the latch's age at the display against the floor swept across the refresh. Threshold: none: recorded; the lateness read against D144's 1 ms on Windows and D156's 50 us on macOS, and D162's four readings (milestone 2 plan, section 4, row `frame-pace`).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 4 frame workers, the default executor's |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `target/release/lactose-app-client --shaders target/measure/shaders/shaders --cache target/measure/frame-pace/moltenvk/pipeline-cache.bin --seconds 60 --stamps target/measure/frame-pace/moltenvk/real.stamps` |
| Load average | 2.67 4.51 4.62 before, 2.66 3.91 4.37 after |
| Device | Apple M1, vendor 0x106b, device 0x1b020207 |
| Driver | MoltenVK 1.4.2, driver version 0.2.2210, `--driver moltenvk` |
| Vulkan | the device's API 1.4.357, the instance's 1.4.363 |
| Loader | the Vulkan SDK 1.4.363.1's |
| Validation | off: no layer loaded, as `vulkaninfo` under the same environment lists none; the loader's implicit and explicit layer paths an empty directory (`VK_IMPLICIT_LAYER_PATH`, `VK_LAYER_PATH`) and no loader settings file in reach; no Metal API or shader validation |
| Presentation | a window, the present thread drawing each frame's offscreen target to the swapchain's image, no validator on; the display's rate 60.000000 Hz, the main display's mode (`CGDisplayModeGetRefreshRate`); the display link's nominal period 60.002400 Hz; the screen's greatest frames a second 60; no other display; whether the window was occluded is not read, `lactose-platform` forwarding none of winit's `WindowEvent::Occluded`, and whether another client was drawing is not read; the display held awake by the caller |
| Ring memory | type 1 of 3, DEVICE_LOCAL + HOST_VISIBLE + HOST_COHERENT + HOST_CACHED (0x000f): the first `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the buffer's own memory-type bits unreported |
| Environment | `DYLD_FALLBACK_LIBRARY_PATH=<sdk>/lib`, `VK_DRIVER_FILES=<sdk>/share/vulkan/icd.d/MoltenVK_icd.json`, `VK_IMPLICIT_LAYER_PATH=target/measure/no-layers`, `VK_LAYER_PATH=target/measure/no-layers`, `XDG_CONFIG_HOME=target/measure/no-layers`, `XDG_DATA_HOME=target/measure/no-layers`, `XDG_CONFIG_DIRS=target/measure/no-layers`, `XDG_DATA_DIRS=target/measure/no-layers`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1` |
| Runs | the real-time run of 60 s, the floor run of 60 s at 499 thousandths, each run's command and load in the output below; every figure is the binary's own stamps, taken while a run asks for them, each stamp one lock |
| Readings | the lateness is the first tick's start against the deadline, split into the timer's wake (the deadline to `Shown::frame`'s call) and the engine's start (the call to the first tick), and read at its P99, the count over the criterion a figure beside it; the frame before a late one is classed by what it deferred, or as `joined_at_limit` where its call returned at or after this frame's deadline less `JOIN_MARGIN`, its join having waited to its limit, or as `joined` where it returned sooner; reading 1 counts the submits that began during a present's driver call by the two spans' stamps, a submit that began before a call and ran into it being its own cost, and reads them against the driver call on a shared queue and, on two queues, by their P99's excess over the P99 of the submits begun outside one, a defect past the latter's P50-to-P99 spread; a missing `join_margin_ns` or `shed_depth` is written as unread; a present call's parts are its waits (for its last read, the resize and, where the present side holds its bound of four encoders, the oldest one's read; none waits for the present's own submit), the acquire, the record (the encoder's reset or creation and the blit's recording), the driver's call (`Swapchain::present`: the wait for the image's last-present fence, then the submit and the present under the queue's lock) and the rest; `waiting` counts presents displayed and not yet reported as well, and `undisplayed` counts those not yet displayed by their own display times; a display report earlier than its present's return is dropped and counted, and a present with no display report kept, the last calls' among them and those whose report was dropped, counted as missing; the latch's median age at the display depends on the latches' phase against the refresh, which `latch_phase` gives; the grid test is D162's, the reported refresh refined by the floor run's fit to five parts in 10,000 at most, beside the period the free fit lands on |

## Figures

| Figure | Value |
|---|---|
| `display.rate` | 60.000000 Hz, the main display's mode (`CGDisplayModeGetRefreshRate`); the display link's nominal period 60.002400 Hz; the screen's greatest frames a second 60; no other display |
| `floor.scale_thousandths` | 499 |
| `floor.display.kept` | 1795 |
| `floor.display.dropped_before_return` | 0 |
| `floor.display.missing` | 2 |
| `floor.fit.hz` | 59.9996 |
| `floor.fit.from_reported_parts_per_10000` | 0.07 |
| `floor.grid.period_us` | 16666.789 |
| `floor.grid.p99_us` | 23.7 |
| `floor.grid.max_us` | 1459.6 |
| `floor.grid.test` | held: 99 in 100 of the times lie within a tenth of the period of one phase |
| `floor.sweeps` | 7.17 |
| `floor.floor` | a floor |
| `floor.age_display.dropped_below_half_median` | 1 |
| `floor.age_display.p50_us` | 26702.7 |
| `floor.age_display.p99_us` | 35262.3 |
| `floor.age_display.max_us` | 35697.9 |
| `real.frame_worker_count` | 4 |
| `real.run_job_width` | 3 |
| `real.queues` | QueueLayout { compute: Own, present: Own } |
| `real.scale` | 1000 |
| `real.tick_period_ns` | 16666666 |
| `real.join_margin_ns` | 2000000 |
| `real.shed_depth` | 3 |
| `real.recorders` | installed |
| `real.frames` | 3601 |
| `real.lateness.p50_us` | 20.8 |
| `real.lateness.p99_us` | 42.6 |
| `real.lateness.max_us` | 66.6 |
| `real.lateness.wake.p50_us` | 12.3 |
| `real.lateness.wake.p99_us` | 32.5 |
| `real.lateness.wake.max_us` | 55.7 |
| `real.lateness.start.p50_us` | 6.8 |
| `real.lateness.start.p99_us` | 11.9 |
| `real.lateness.start.max_us` | 34.0 |
| `real.frame_call.p50_us` | 597.4 |
| `real.frame_call.p99_us` | 721.0 |
| `real.frame_call.max_us` | 861.1 |
| `real.joined.queued` | 3600 |
| `real.behind` | 0 |
| `real.stats` | drawn=3600 hidden=0 waited=0 busy=0 torn=0 queued=3600 held=0 shed=0 shown=3599 resets=0 |
| `real.record.p50_us` | 153.9 |
| `real.record.p99_us` | 221.0 |
| `real.record.max_us` | 279.8 |
| `real.width.max` | 3 |
| `real.width.at_frame_worker_count` | 0 |
| `real.longest_job.p50_us` | 34.8 |
| `real.longest_job.p99_us` | 47.3 |
| `real.longest_job.max_us` | 89.9 |
| `real.closures` | 7202 |
| `real.submit.p50_us` | 596.5 |
| `real.submit.p99_us` | 692.8 |
| `real.submit.max_us` | 1104.0 |
| `real.submit.began_during_driver` | 0 of 3601 |
| `real.submit.began_during` | none |
| `real.submit.began_outside.p50_us` | 596.5 |
| `real.submit.began_outside.p99_us` | 692.8 |
| `real.submit.began_outside.max_us` | 1104.0 |
| `real.submit.began_during.excess_p99_us` | none |
| `real.present.calls` | 3601 |
| `real.present.presented` | 3601 |
| `real.present.waits.p50_us` | 0.0 |
| `real.present.waits.p90_us` | 0.0 |
| `real.present.waits.p99_us` | 0.0 |
| `real.present.waits.max_us` | 106.2 |
| `real.present.acquire.p50_us` | 163.8 |
| `real.present.acquire.p90_us` | 183.1 |
| `real.present.acquire.p99_us` | 196.9 |
| `real.present.acquire.max_us` | 241.5 |
| `real.present.record.p50_us` | 20.8 |
| `real.present.record.p90_us` | 25.1 |
| `real.present.record.p99_us` | 29.7 |
| `real.present.record.max_us` | 80.0 |
| `real.present.driver.p50_us` | 401.7 |
| `real.present.driver.p90_us` | 479.0 |
| `real.present.driver.p99_us` | 518.0 |
| `real.present.driver.max_us` | 1412.0 |
| `real.present.rest.p50_us` | 7.7 |
| `real.present.rest.p90_us` | 11.6 |
| `real.present.rest.p99_us` | 26.5 |
| `real.present.rest.max_us` | 60.2 |
| `real.present.call.p50_us` | 603.9 |
| `real.present.call.p90_us` | 689.3 |
| `real.present.call.p99_us` | 739.5 |
| `real.present.call.max_us` | 1627.0 |
| `real.waiting.reported` | 3601 |
| `real.waiting.max` | 2 |
| `real.waiting.two_or_more_percent` | 99.9 |
| `real.images` | 3 |
| `real.display_times` | reported |
| `real.display.kept` | 3598 |
| `real.display.dropped_before_return` | 0 |
| `real.display.missing` | 3 |
| `real.undisplayed.max` | 2 |
| `real.undisplayed.two_or_more_percent` | 99.8 |
| `real.age_return.p50_us` | 1252.8 |
| `real.age_return.p99_us` | 1453.8 |
| `real.age_return.max_us` | 2728.2 |
| `real.age_display.p50_us` | 38626.5 |
| `real.age_display.p99_us` | 39280.4 |
| `real.age_display.max_us` | 39348.6 |
| `real.age_display.dropped_below_half_floor` | 2 |
| `real.latch_phase` | 0.675 of a refresh after a display |
| `real.flag.waiting_stayed_low` | no |
| `real.reading.submit_against_driver` | recorded: no submit began during a present's driver call (0 of 3601) on two queues: the submit's P99 692.8 us beside the driver call's 518.0 us is the submit's own |
| `real.reading.hold_against_driver` | not read: the present role has a queue of its own |
| `real.reading.latch_against_floor` | recorded: the median 38626.5 us against the floor's P99 35262.3 us, the latches 0.675 of a refresh after a display, on which the median depends; above it: an image waits behind another |
| `real.reading.busy_beside_record` | 0 busy beside the record's P99 221.0 us |
| `real.lateness.over_limit` | 8 of 3601 |
| `real.lateness.over_limit_by_the_wake` | 5 |
| `real.reading.lateness_beside_width` | recorded: the P99 42.6 us is within the criterion's 50.0 us; 8 of 3601 frames over it, 5 of them by the timer's wake alone |
| `real.lateness.after_first.count` | 1 |
| `real.lateness.after_first.p50_us` | 34.8 |
| `real.lateness.after_first.p99_us` | 34.8 |
| `real.lateness.after_first.max_us` | 34.8 |
| `real.lateness.after_joined.count` | 3599 |
| `real.lateness.after_joined.p50_us` | 20.8 |
| `real.lateness.after_joined.p99_us` | 42.7 |
| `real.lateness.after_joined.max_us` | 66.6 |
| `real.lateness.after_nothing_joined.count` | 1 |
| `real.lateness.after_nothing_joined.p50_us` | 7.1 |
| `real.lateness.after_nothing_joined.p99_us` | 7.1 |
| `real.lateness.after_nothing_joined.max_us` | 7.1 |

## Output

```text
real: `target/release/lactose-app-client --shaders target/measure/shaders/shaders --cache target/measure/frame-pace/moltenvk/pipeline-cache.bin --seconds 60 --stamps target/measure/frame-pace/moltenvk/real.stamps`, load 2.67 4.51 4.62 before, 2.54 4.14 4.48 after
gpu: lactose-app-client, its standard output in full:
Outcome { packs: 0, frames: 3601, drew: 3600, held: 0, shed: 0, dropped: 0, busy: 0, counts: None, surely: None, messages: 0 }
gpu: lactose-app-client, its standard error in full:
2026-12-08T07:54:51.643518Z  INFO lactose_app_client: DeviceInfo { backend: "vulkan", adapter: "Apple M1", driver: "MoltenVK 1.4.2" }
2026-12-08T07:54:51.643565Z  INFO lactose_app_client: QueueLayout { compute: Own, present: Own }
2026-12-08T07:55:51.671885Z  INFO lane{name="present"}: lactose_app_client: the present side's close: 3601 calls, 0 of them began with their oldest read pending, 0 resets of a reached encoder refused
floor: `target/release/lactose-app-client --shaders target/measure/shaders/shaders --cache target/measure/frame-pace/moltenvk/pipeline-cache.bin --seconds 60 --time-scale 499 --stamps target/measure/frame-pace/moltenvk/floor.stamps`, load 2.54 4.14 4.48 before, 2.66 3.91 4.37 after
gpu: lactose-app-client, its standard output in full:
Outcome { packs: 0, frames: 1797, drew: 1796, held: 0, shed: 0, dropped: 0, busy: 0, counts: None, surely: None, messages: 0 }
gpu: lactose-app-client, its standard error in full:
2026-12-08T07:55:51.898558Z  INFO lactose_app_client: DeviceInfo { backend: "vulkan", adapter: "Apple M1", driver: "MoltenVK 1.4.2" }
2026-12-08T07:55:51.898577Z  INFO lactose_app_client: QueueLayout { compute: Own, present: Own }
2026-12-08T07:56:51.927081Z  INFO lane{name="present"}: lactose_app_client: the present side's close: 1797 calls, 0 of them began with their oldest read pending, 0 resets of a reached encoder refused
```
