# record-stall, apple-m1, 2026-12-08

A frame's record of the minimal renderer on null beside the composed tick's physics phase, at a physics reservation of one frame worker and of two, and alone. Threshold: none: recorded, and `RECORD_RESERVATION` is read from it (milestone 2 plan, section 4 and decision 5.16; verification row 21; D162).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 4 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=stall::the_record_beside_the_physics_phase)'` |
| Load average | 16.04 8.32 5.61 before, 15.24 8.28 5.62 after |

## Figures

| Figure | Value |
|---|---|
| `task_role` | TASK_FOREGROUND_APPLICATION (set returned 0, get returned 0), user-interactive priority 47 |
| `r1.physics_us` | 2400.6 |
| `r1.step_us` | 5803.2 |
| `r1.beside_physics.records` | 9393 |
| `r1.beside_physics.record.p50_us` | 7.5 |
| `r1.beside_physics.record.p99_us` | 12.2 |
| `r1.beside_physics.record.max_us` | 61.7 |
| `r1.beside_physics.start_wait.p50_us` | 4.9 |
| `r1.beside_physics.start_wait.p99_us` | 14.8 |
| `r1.beside_physics.start_wait.max_us` | 46.4 |
| `r1.beside_tick.records` | 6444 |
| `r1.beside_tick.record.p50_us` | 7.8 |
| `r1.beside_tick.record.p99_us` | 13.2 |
| `r1.beside_tick.record.max_us` | 54.0 |
| `r1.beside_tick.start_wait.p50_us` | 13.3 |
| `r1.beside_tick.start_wait.p99_us` | 593.8 |
| `r1.beside_tick.start_wait.max_us` | 871.2 |
| `r1.gate.openings` | 360 |
| `r1.gate.opening.p50_us` | 1.9 |
| `r1.gate.opening.p99_us` | 4.2 |
| `r1.gate.opening.max_us` | 6.8 |
| `r1.gate.wakes_idle` | 750 |
| `r1.gate.wakes_latch` | 0 |
| `r1.gate.wake.p50_us` | 5.2 |
| `r1.gate.wake.p99_us` | 41.2 |
| `r1.gate.wake.max_us` | 46.2 |
| `r1.gate.parked_took` | 191 |
| `r1.gate.parked_took.from_opening.p50_us` | 40.3 |
| `r1.gate.parked_took.from_opening.max_us` | 118.2 |
| `r1.gate.parked_took.start_wait.p50_us` | 0.8 |
| `r1.gate.parked_took.start_wait.max_us` | 16.4 |
| `r1.gate.awake_took` | 169 |
| `r2.physics_us` | 2636.6 |
| `r2.step_us` | 6040.6 |
| `r2.beside_physics.records` | 10062 |
| `r2.beside_physics.record.p50_us` | 7.8 |
| `r2.beside_physics.record.p99_us` | 11.6 |
| `r2.beside_physics.record.max_us` | 70.4 |
| `r2.beside_physics.start_wait.p50_us` | 10.0 |
| `r2.beside_physics.start_wait.p99_us` | 14.4 |
| `r2.beside_physics.start_wait.max_us` | 43.6 |
| `r2.beside_tick.records` | 6445 |
| `r2.beside_tick.record.p50_us` | 7.6 |
| `r2.beside_tick.record.p99_us` | 12.9 |
| `r2.beside_tick.record.max_us` | 52.8 |
| `r2.beside_tick.start_wait.p50_us` | 13.2 |
| `r2.beside_tick.start_wait.p99_us` | 579.0 |
| `r2.beside_tick.start_wait.max_us` | 889.1 |
| `r2.gate.openings` | 360 |
| `r2.gate.opening.p50_us` | 1.5 |
| `r2.gate.opening.p99_us` | 4.5 |
| `r2.gate.opening.max_us` | 7.4 |
| `r2.gate.wakes_idle` | 513 |
| `r2.gate.wakes_latch` | 0 |
| `r2.gate.wake.p50_us` | 4.7 |
| `r2.gate.wake.p99_us` | 42.6 |
| `r2.gate.wake.max_us` | 44.1 |
| `r2.gate.parked_took` | 194 |
| `r2.gate.parked_took.from_opening.p50_us` | 36.1 |
| `r2.gate.parked_took.from_opening.max_us` | 143.9 |
| `r2.gate.parked_took.start_wait.p50_us` | 1.0 |
| `r2.gate.parked_took.start_wait.max_us` | 33.3 |
| `r2.gate.awake_took` | 166 |
| `alone.records` | 600 |
| `alone.record.p50_us` | 7.5 |
| `alone.record.p99_us` | 11.0 |
| `alone.record.max_us` | 50.0 |
| `alone.start_wait.p50_us` | 3.5 |
| `alone.start_wait.p99_us` | 13.4 |
| `alone.start_wait.max_us` | 16.4 |
| `workers` | 4 |
| `run_job_width` | 3 |
| `record_reservation` | 1 |
| `reservations` | 1 and 2 |
| `rows` | 100064 |
| `bodies` | 2000 |
| `instances` | 7 |
| `ticks` | 360 |
| `warm_up_ticks` | 10 |

## Output

```text

running 1 test
measure: task_role TASK_FOREGROUND_APPLICATION (set returned 0, get returned 0), user-interactive priority 47
measure: r1.physics_us 2400.6
measure: r1.step_us 5803.2
measure: r1.beside_physics.records 9393
measure: r1.beside_physics.record.p50_us 7.5
measure: r1.beside_physics.record.p99_us 12.2
measure: r1.beside_physics.record.max_us 61.7
measure: r1.beside_physics.start_wait.p50_us 4.9
measure: r1.beside_physics.start_wait.p99_us 14.8
measure: r1.beside_physics.start_wait.max_us 46.4
measure: r1.beside_tick.records 6444
measure: r1.beside_tick.record.p50_us 7.8
measure: r1.beside_tick.record.p99_us 13.2
measure: r1.beside_tick.record.max_us 54.0
measure: r1.beside_tick.start_wait.p50_us 13.3
measure: r1.beside_tick.start_wait.p99_us 593.8
measure: r1.beside_tick.start_wait.max_us 871.2
measure: r1.gate.openings 360
measure: r1.gate.opening.p50_us 1.9
measure: r1.gate.opening.p99_us 4.2
measure: r1.gate.opening.max_us 6.8
measure: r1.gate.wakes_idle 750
measure: r1.gate.wakes_latch 0
measure: r1.gate.wake.p50_us 5.2
measure: r1.gate.wake.p99_us 41.2
measure: r1.gate.wake.max_us 46.2
measure: r1.gate.parked_took 191
measure: r1.gate.parked_took.from_opening.p50_us 40.3
measure: r1.gate.parked_took.from_opening.max_us 118.2
measure: r1.gate.parked_took.start_wait.p50_us 0.8
measure: r1.gate.parked_took.start_wait.max_us 16.4
measure: r1.gate.awake_took 169
measure: r2.physics_us 2636.6
measure: r2.step_us 6040.6
measure: r2.beside_physics.records 10062
measure: r2.beside_physics.record.p50_us 7.8
measure: r2.beside_physics.record.p99_us 11.6
measure: r2.beside_physics.record.max_us 70.4
measure: r2.beside_physics.start_wait.p50_us 10.0
measure: r2.beside_physics.start_wait.p99_us 14.4
measure: r2.beside_physics.start_wait.max_us 43.6
measure: r2.beside_tick.records 6445
measure: r2.beside_tick.record.p50_us 7.6
measure: r2.beside_tick.record.p99_us 12.9
measure: r2.beside_tick.record.max_us 52.8
measure: r2.beside_tick.start_wait.p50_us 13.2
measure: r2.beside_tick.start_wait.p99_us 579.0
measure: r2.beside_tick.start_wait.max_us 889.1
measure: r2.gate.openings 360
measure: r2.gate.opening.p50_us 1.5
measure: r2.gate.opening.p99_us 4.5
measure: r2.gate.opening.max_us 7.4
measure: r2.gate.wakes_idle 513
measure: r2.gate.wakes_latch 0
measure: r2.gate.wake.p50_us 4.7
measure: r2.gate.wake.p99_us 42.6
measure: r2.gate.wake.max_us 44.1
measure: r2.gate.parked_took 194
measure: r2.gate.parked_took.from_opening.p50_us 36.1
measure: r2.gate.parked_took.from_opening.max_us 143.9
measure: r2.gate.parked_took.start_wait.p50_us 1.0
measure: r2.gate.parked_took.start_wait.max_us 33.3
measure: r2.gate.awake_took 166
measure: alone.records 600
measure: alone.record.p50_us 7.5
measure: alone.record.p99_us 11.0
measure: alone.record.max_us 50.0
measure: alone.start_wait.p50_us 3.5
measure: alone.start_wait.p99_us 13.4
measure: alone.start_wait.max_us 16.4
measure: workers 4
measure: run_job_width 3
measure: record_reservation 1
measure: reservations 1 and 2
measure: rows 100064
measure: bodies 2000
measure: instances 7
measure: ticks 360
measure: warm_up_ticks 10
test stall::the_record_beside_the_physics_phase ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 4.69s
```
