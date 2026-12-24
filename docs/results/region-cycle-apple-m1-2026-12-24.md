# region-cycle, apple-m1, 2026-12-24

A region of 100,000 cooked rows, with every record an unload writes, let go and taken back sixty times by an anchor on a headless world over the asset store: the unload's diff, the reload's decode and apply, the baseline resident, the overlay whole-component and field-level, the store's steps and lookups, the hash over the loaded regions and each loader's longest call. Threshold: none: recorded (milestone 3 plan, section 4; docs/verification.md).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 4 |
| Commit | `40a579d76f66` |
| Profile | release |
| Command | `cargo xtask measure region-cycle --out .../files`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cycle::cost_of_a_region_cycle)'` |
| Load average | 1.88 1.93 1.81 before, 1.98 1.94 1.82 after |

## Figures

| Figure | Value |
|---|---|
| `frame_workers` | 4 |
| `cycles` | 60 |
| `steps` | 746 |
| `cooked_rows` | 100000 |
| `rows` | 101000 |
| `regions_loaded` | 16 |
| `rows_loaded` | 116001 |
| `records.spawn` | 1000 |
| `records.spawn_from_baseline` | 1000 |
| `records.destroy` | 1000 |
| `records.add_component_changed` | 1000 |
| `records.add_component_added` | 1000 |
| `records.remove_component` | 1000 |
| `records.ownership_change` | 1000 |
| `component_bytes.physics::transform` | 56 |
| `component_bytes.present::mesh` | 8 |
| `component_bytes.added` | 4 |
| `set_assets` | 134 |
| `first_load.apply_step_us` | 225724.88 |
| `unload.from_export_median_us` | 14131.33 |
| `unload.from_export_p99_us` | 18402.54 |
| `unload.from_export_worst_us` | 18402.54 |
| `unload.from_export_first_us` | 14345.67 |
| `unload.encode_section_median_us` | 616.79 |
| `unload.encode_section_p99_us` | 1373.75 |
| `unload.encode_section_worst_us` | 1373.75 |
| `unload.encode_section_first_us` | 1373.75 |
| `unload.step_median_us` | 39185.79 |
| `unload.step_p99_us` | 47005.83 |
| `unload.step_worst_us` | 47005.83 |
| `unload.step_first_us` | 41006.88 |
| `unload.whole_median_us` | 78946.04 |
| `unload.whole_p99_us` | 82775.21 |
| `unload.whole_worst_us` | 82775.21 |
| `unload.whole_first_us` | 79436.79 |
| `reload.section_decode_median_us` | 590.38 |
| `reload.section_decode_p99_us` | 665.71 |
| `reload.section_decode_worst_us` | 665.71 |
| `reload.section_decode_first_us` | 665.71 |
| `reload.stage_median_us` | 134.50 |
| `reload.stage_p99_us` | 208.79 |
| `reload.stage_worst_us` | 208.79 |
| `reload.stage_first_us` | 154.62 |
| `reload.bundle_median_us` | 189.00 |
| `reload.bundle_p99_us` | 220.62 |
| `reload.bundle_worst_us` | 220.62 |
| `reload.bundle_first_us` | 189.17 |
| `reload.apply_step_median_us` | 199990.71 |
| `reload.apply_step_p99_us` | 205134.83 |
| `reload.apply_step_worst_us` | 205134.83 |
| `reload.apply_step_first_us` | 203078.00 |
| `reload.whole_median_us` | 298040.83 |
| `reload.whole_p99_us` | 324057.58 |
| `reload.whole_worst_us` | 324057.58 |
| `reload.whole_first_us` | 298172.25 |
| `quiet_step_median_us` | 281.42 |
| `quiet_step_p99_us` | 2850.29 |
| `quiet_step_worst_us` | 2850.29 |
| `quiet_step_first_us` | 201.50 |
| `hash.every_region_median_us` | 12084.54 |
| `hash.every_region_p99_us` | 12543.29 |
| `hash.every_region_worst_us` | 12543.29 |
| `hash.every_region_first_us` | 11722.62 |
| `hash.subject_median_us` | 8343.38 |
| `hash.subject_p99_us` | 8777.67 |
| `hash.subject_worst_us` | 8777.67 |
| `hash.subject_first_us` | 8652.50 |
| `baseline.cooked_bytes` | 7201214 |
| `baseline.resident_bytes` | 8800000 |
| `store.resident_bytes_loaded` | 9217949 |
| `store.resident_bytes_unloaded` | 1170022 |
| `store.charged_peak` | 9217949 |
| `store.charged_peak.budget` | 100663296 |
| `store.in_flight_peak` | 8297538 |
| `store.in_flight_peak.budget` | 16777216 |
| `driver.resident_peak` | 16 |
| `driver.resident_peak.budget` | 64 |
| `driver.entered_a_step.budget` | 1 |
| `collision.largest_cooked_bytes` | 792640 |
| `collision.largest_cooked_bytes.budget` | 1048576 |
| `overlay.whole_component.one_field_changed_bytes` | 323198 |
| `overlay.whole_component.one_field_changed_compressed_bytes` | 80165 |
| `overlay.whole_component.every_field_changed_bytes` | 323198 |
| `overlay.whole_component.every_field_changed_compressed_bytes` | 80156 |
| `overlay.field_level.one_field_changed_bytes` | 293198 |
| `overlay.field_level.one_field_changed_compressed_bytes` | 64840 |
| `overlay.field_level.every_field_changed_bytes` | 344198 |
| `overlay.field_level.every_field_changed_compressed_bytes` | 83143 |
| `kept_of_an_unloaded_region.encoded_section_bytes` | 323198 |
| `kept_of_an_unloaded_region.budget_that_counts_it` | none |
| `store.hold_longest_first_load_us` | 2095.67 |
| `store.release_longest_first_load_us` | 321.96 |
| `store.hold_longest_alone_us` | 2095.67 |
| `store.release_longest_alone_us` | 384.58 |
| `store.hold_longest_with_readers_us` | 2095.67 |
| `store.release_longest_with_readers_us` | 458.71 |
| `driver.looks` | 2996 |
| `pinned.subjects_set_calls` | 100000 |
| `pinned.subjects_set_median_ns` | 8000 |
| `pinned.subjects_set_p99_ns` | 8458 |
| `pinned.subjects_set_worst_ns` | 33875 |
| `readers.threads` | 2 |
| `readers.cycles` | 20 |
| `readers.steps` | 217 |
| `readers.pinned_assets` | 64 |
| `lookup.cycling.newest_calls` | 1986169 |
| `lookup.cycling.newest_median_ns` | 42 |
| `lookup.cycling.newest_p99_ns` | 83 |
| `lookup.cycling.newest_worst_ns` | 16250 |
| `lookup.cycling.get_calls` | 1986169 |
| `lookup.cycling.get_median_ns` | 42 |
| `lookup.cycling.get_p99_ns` | 42 |
| `lookup.cycling.get_worst_ns` | 42083 |
| `lookup.cycling.pinned_calls` | 1986169 |
| `lookup.cycling.pinned_median_ns` | 7208 |
| `lookup.cycling.pinned_p99_ns` | 7542 |
| `lookup.cycling.pinned_worst_ns` | 114667 |
| `lookup.still.newest_calls` | 970687 |
| `lookup.still.newest_median_ns` | 41 |
| `lookup.still.newest_p99_ns` | 42 |
| `lookup.still.newest_worst_ns` | 4833 |
| `lookup.still.get_calls` | 970687 |
| `lookup.still.get_median_ns` | 41 |
| `lookup.still.get_p99_ns` | 42 |
| `lookup.still.get_worst_ns` | 5166 |
| `lookup.still.pinned_calls` | 970687 |
| `lookup.still.pinned_median_ns` | 6875 |
| `lookup.still.pinned_p99_ns` | 7291 |
| `lookup.still.pinned_worst_ns` | 82333 |
| `loader.anim::clip.calls` | 243 |
| `loader.anim::clip.longest_us` | 35.96 |
| `loader.anim::clip.longest_cooked_bytes` | 18070 |
| `loader.anim::skeleton.calls` | 81 |
| `loader.anim::skeleton.longest_us` | 24.21 |
| `loader.anim::skeleton.longest_cooked_bytes` | 485 |
| `loader.anim::state_machine.calls` | 81 |
| `loader.anim::state_machine.longest_us` | 9.79 |
| `loader.anim::state_machine.longest_cooked_bytes` | 162 |
| `loader.physics::collision_mesh.calls` | 81 |
| `loader.physics::collision_mesh.longest_us` | 14823.29 |
| `loader.physics::collision_mesh.longest_cooked_bytes` | 792640 |
| `loader.region_baseline.calls` | 60 |
| `loader.region_baseline.longest_us` | 1077.25 |
| `loader.region_baseline.longest_cooked_bytes` | 7201214 |
| `loader.region_layout.calls` | 1 |
| `loader.region_layout.longest_us` | 2.79 |
| `loader.region_layout.longest_cooked_bytes` | 532 |

## Output

```text

running 1 test
measure: frame_workers 4
measure: cycles 60
measure: steps 746
measure: cooked_rows 100000
measure: rows 101000
measure: regions_loaded 16
measure: rows_loaded 116001
measure: records.spawn 1000
measure: records.spawn_from_baseline 1000
measure: records.destroy 1000
measure: records.add_component_changed 1000
measure: records.add_component_added 1000
measure: records.remove_component 1000
measure: records.ownership_change 1000
measure: component_bytes.physics::transform 56
measure: component_bytes.present::mesh 8
measure: component_bytes.added 4
measure: set_assets 134
measure: first_load.apply_step_us 225724.88
measure: unload.from_export_median_us 14131.33
measure: unload.from_export_p99_us 18402.54
measure: unload.from_export_worst_us 18402.54
measure: unload.from_export_first_us 14345.67
measure: unload.encode_section_median_us 616.79
measure: unload.encode_section_p99_us 1373.75
measure: unload.encode_section_worst_us 1373.75
measure: unload.encode_section_first_us 1373.75
measure: unload.step_median_us 39185.79
measure: unload.step_p99_us 47005.83
measure: unload.step_worst_us 47005.83
measure: unload.step_first_us 41006.88
measure: unload.whole_median_us 78946.04
measure: unload.whole_p99_us 82775.21
measure: unload.whole_worst_us 82775.21
measure: unload.whole_first_us 79436.79
measure: reload.section_decode_median_us 590.38
measure: reload.section_decode_p99_us 665.71
measure: reload.section_decode_worst_us 665.71
measure: reload.section_decode_first_us 665.71
measure: reload.stage_median_us 134.50
measure: reload.stage_p99_us 208.79
measure: reload.stage_worst_us 208.79
measure: reload.stage_first_us 154.62
measure: reload.bundle_median_us 189.00
measure: reload.bundle_p99_us 220.62
measure: reload.bundle_worst_us 220.62
measure: reload.bundle_first_us 189.17
measure: reload.apply_step_median_us 199990.71
measure: reload.apply_step_p99_us 205134.83
measure: reload.apply_step_worst_us 205134.83
measure: reload.apply_step_first_us 203078.00
measure: reload.whole_median_us 298040.83
measure: reload.whole_p99_us 324057.58
measure: reload.whole_worst_us 324057.58
measure: reload.whole_first_us 298172.25
measure: quiet_step_median_us 281.42
measure: quiet_step_p99_us 2850.29
measure: quiet_step_worst_us 2850.29
measure: quiet_step_first_us 201.50
measure: hash.every_region_median_us 12084.54
measure: hash.every_region_p99_us 12543.29
measure: hash.every_region_worst_us 12543.29
measure: hash.every_region_first_us 11722.62
measure: hash.subject_median_us 8343.38
measure: hash.subject_p99_us 8777.67
measure: hash.subject_worst_us 8777.67
measure: hash.subject_first_us 8652.50
measure: baseline.cooked_bytes 7201214
measure: baseline.resident_bytes 8800000
measure: store.resident_bytes_loaded 9217949
measure: store.resident_bytes_unloaded 1170022
measure: store.charged_peak 9217949
measure: store.charged_peak.budget 100663296
measure: store.in_flight_peak 8297538
measure: store.in_flight_peak.budget 16777216
measure: driver.resident_peak 16
measure: driver.resident_peak.budget 64
measure: driver.entered_a_step.budget 1
measure: collision.largest_cooked_bytes 792640
measure: collision.largest_cooked_bytes.budget 1048576
measure: overlay.whole_component.one_field_changed_bytes 323198
measure: overlay.whole_component.one_field_changed_compressed_bytes 80165
measure: overlay.whole_component.every_field_changed_bytes 323198
measure: overlay.whole_component.every_field_changed_compressed_bytes 80156
measure: overlay.field_level.one_field_changed_bytes 293198
measure: overlay.field_level.one_field_changed_compressed_bytes 64840
measure: overlay.field_level.every_field_changed_bytes 344198
measure: overlay.field_level.every_field_changed_compressed_bytes 83143
measure: kept_of_an_unloaded_region.encoded_section_bytes 323198
measure: kept_of_an_unloaded_region.budget_that_counts_it none
measure: store.hold_longest_first_load_us 2095.67
measure: store.release_longest_first_load_us 321.96
measure: store.hold_longest_alone_us 2095.67
measure: store.release_longest_alone_us 384.58
measure: store.hold_longest_with_readers_us 2095.67
measure: store.release_longest_with_readers_us 458.71
measure: driver.looks 2996
measure: pinned.subjects_set_calls 100000
measure: pinned.subjects_set_median_ns 8000
measure: pinned.subjects_set_p99_ns 8458
measure: pinned.subjects_set_worst_ns 33875
measure: readers.threads 2
measure: readers.cycles 20
measure: readers.steps 217
measure: readers.pinned_assets 64
measure: lookup.cycling.newest_calls 1986169
measure: lookup.cycling.newest_median_ns 42
measure: lookup.cycling.newest_p99_ns 83
measure: lookup.cycling.newest_worst_ns 16250
measure: lookup.cycling.get_calls 1986169
measure: lookup.cycling.get_median_ns 42
measure: lookup.cycling.get_p99_ns 42
measure: lookup.cycling.get_worst_ns 42083
measure: lookup.cycling.pinned_calls 1986169
measure: lookup.cycling.pinned_median_ns 7208
measure: lookup.cycling.pinned_p99_ns 7542
measure: lookup.cycling.pinned_worst_ns 114667
measure: lookup.still.newest_calls 970687
measure: lookup.still.newest_median_ns 41
measure: lookup.still.newest_p99_ns 42
measure: lookup.still.newest_worst_ns 4833
measure: lookup.still.get_calls 970687
measure: lookup.still.get_median_ns 41
measure: lookup.still.get_p99_ns 42
measure: lookup.still.get_worst_ns 5166
measure: lookup.still.pinned_calls 970687
measure: lookup.still.pinned_median_ns 6875
measure: lookup.still.pinned_p99_ns 7291
measure: lookup.still.pinned_worst_ns 82333
measure: loader.anim::clip.calls 243
measure: loader.anim::clip.longest_us 35.96
measure: loader.anim::clip.longest_cooked_bytes 18070
measure: loader.anim::skeleton.calls 81
measure: loader.anim::skeleton.longest_us 24.21
measure: loader.anim::skeleton.longest_cooked_bytes 485
measure: loader.anim::state_machine.calls 81
measure: loader.anim::state_machine.longest_us 9.79
measure: loader.anim::state_machine.longest_cooked_bytes 162
measure: loader.physics::collision_mesh.calls 81
measure: loader.physics::collision_mesh.longest_us 14823.29
measure: loader.physics::collision_mesh.longest_cooked_bytes 792640
measure: loader.region_baseline.calls 60
measure: loader.region_baseline.longest_us 1077.25
measure: loader.region_baseline.longest_cooked_bytes 7201214
measure: loader.region_layout.calls 1
measure: loader.region_layout.longest_us 2.79
measure: loader.region_layout.longest_cooked_bytes 532
test cycle::cost_of_a_region_cycle ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 174 filtered out; finished in 41.00s
```
