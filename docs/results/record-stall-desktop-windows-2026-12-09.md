# record-stall, desktop-windows, 2026-12-09

A frame's record of the minimal renderer on null beside the composed tick's physics phase, at a physics reservation of one frame worker and of two, and alone. Threshold: none: recorded, and `RECORD_RESERVATION` is read from it (milestone 2 plan, section 4 and decision 5.16; verification row 21; D162).

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 8 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=stall::the_record_beside_the_physics_phase)'` |
| Processor idle | 80.0% over the run |

## Figures

| Figure | Value |
|---|---|
| `task_role` | not applicable |
| `r1.physics_us` | 1372.9 |
| `r1.step_us` | 3143.4 |
| `r1.beside_physics.records` | 2221 |
| `r1.beside_physics.record.p50_us` | 21.9 |
| `r1.beside_physics.record.p99_us` | 33.4 |
| `r1.beside_physics.record.max_us` | 65.9 |
| `r1.beside_physics.start_wait.p50_us` | 7.9 |
| `r1.beside_physics.start_wait.p99_us` | 13.6 |
| `r1.beside_physics.start_wait.max_us` | 37.7 |
| `r1.beside_tick.records` | 2759 |
| `r1.beside_tick.record.p50_us` | 19.8 |
| `r1.beside_tick.record.p99_us` | 29.8 |
| `r1.beside_tick.record.max_us` | 123.2 |
| `r1.beside_tick.start_wait.p50_us` | 7.3 |
| `r1.beside_tick.start_wait.p99_us` | 111.2 |
| `r1.beside_tick.start_wait.max_us` | 220.2 |
| `r1.gate.openings` | 360 |
| `r1.gate.opening.p50_us` | 13.5 |
| `r1.gate.opening.p99_us` | 17.7 |
| `r1.gate.opening.max_us` | 33.1 |
| `r1.gate.wakes_idle` | 2391 |
| `r1.gate.wakes_latch` | 0 |
| `r1.gate.wake.p50_us` | 12.3 |
| `r1.gate.wake.p99_us` | 22.5 |
| `r1.gate.wake.max_us` | 35.2 |
| `r1.gate.parked_took` | 213 |
| `r1.gate.parked_took.from_opening.p50_us` | 104.3 |
| `r1.gate.parked_took.from_opening.max_us` | 242.7 |
| `r1.gate.parked_took.start_wait.p50_us` | 7.0 |
| `r1.gate.parked_took.start_wait.max_us` | 32.9 |
| `r1.gate.awake_took` | 147 |
| `r2.physics_us` | 1380.4 |
| `r2.step_us` | 3161.7 |
| `r2.beside_physics.records` | 2243 |
| `r2.beside_physics.record.p50_us` | 21.8 |
| `r2.beside_physics.record.p99_us` | 33.7 |
| `r2.beside_physics.record.max_us` | 59.8 |
| `r2.beside_physics.start_wait.p50_us` | 7.5 |
| `r2.beside_physics.start_wait.p99_us` | 12.6 |
| `r2.beside_physics.start_wait.max_us` | 75.8 |
| `r2.beside_tick.records` | 2779 |
| `r2.beside_tick.record.p50_us` | 19.7 |
| `r2.beside_tick.record.p99_us` | 29.1 |
| `r2.beside_tick.record.max_us` | 109.3 |
| `r2.beside_tick.start_wait.p50_us` | 7.3 |
| `r2.beside_tick.start_wait.p99_us` | 105.0 |
| `r2.beside_tick.start_wait.max_us` | 233.4 |
| `r2.gate.openings` | 360 |
| `r2.gate.opening.p50_us` | 13.8 |
| `r2.gate.opening.p99_us` | 18.8 |
| `r2.gate.opening.max_us` | 20.6 |
| `r2.gate.wakes_idle` | 2368 |
| `r2.gate.wakes_latch` | 0 |
| `r2.gate.wake.p50_us` | 12.2 |
| `r2.gate.wake.p99_us` | 22.3 |
| `r2.gate.wake.max_us` | 27.6 |
| `r2.gate.parked_took` | 241 |
| `r2.gate.parked_took.from_opening.p50_us` | 86.6 |
| `r2.gate.parked_took.from_opening.max_us` | 194.0 |
| `r2.gate.parked_took.start_wait.p50_us` | 6.2 |
| `r2.gate.parked_took.start_wait.max_us` | 17.2 |
| `r2.gate.awake_took` | 119 |
| `alone.records` | 600 |
| `alone.record.p50_us` | 20.0 |
| `alone.record.p99_us` | 44.8 |
| `alone.record.max_us` | 76.7 |
| `alone.start_wait.p50_us` | 7.5 |
| `alone.start_wait.p99_us` | 15.3 |
| `alone.start_wait.max_us` | 22.6 |
| `workers` | 8 |
| `run_job_width` | 7 |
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
measure: task_role not applicable
measure: r1.physics_us 1372.9
measure: r1.step_us 3143.4
measure: r1.beside_physics.records 2221
measure: r1.beside_physics.record.p50_us 21.9
measure: r1.beside_physics.record.p99_us 33.4
measure: r1.beside_physics.record.max_us 65.9
measure: r1.beside_physics.start_wait.p50_us 7.9
measure: r1.beside_physics.start_wait.p99_us 13.6
measure: r1.beside_physics.start_wait.max_us 37.7
measure: r1.beside_tick.records 2759
measure: r1.beside_tick.record.p50_us 19.8
measure: r1.beside_tick.record.p99_us 29.8
measure: r1.beside_tick.record.max_us 123.2
measure: r1.beside_tick.start_wait.p50_us 7.3
measure: r1.beside_tick.start_wait.p99_us 111.2
measure: r1.beside_tick.start_wait.max_us 220.2
measure: r1.gate.openings 360
measure: r1.gate.opening.p50_us 13.5
measure: r1.gate.opening.p99_us 17.7
measure: r1.gate.opening.max_us 33.1
measure: r1.gate.wakes_idle 2391
measure: r1.gate.wakes_latch 0
measure: r1.gate.wake.p50_us 12.3
measure: r1.gate.wake.p99_us 22.5
measure: r1.gate.wake.max_us 35.2
measure: r1.gate.parked_took 213
measure: r1.gate.parked_took.from_opening.p50_us 104.3
measure: r1.gate.parked_took.from_opening.max_us 242.7
measure: r1.gate.parked_took.start_wait.p50_us 7.0
measure: r1.gate.parked_took.start_wait.max_us 32.9
measure: r1.gate.awake_took 147
measure: r2.physics_us 1380.4
measure: r2.step_us 3161.7
measure: r2.beside_physics.records 2243
measure: r2.beside_physics.record.p50_us 21.8
measure: r2.beside_physics.record.p99_us 33.7
measure: r2.beside_physics.record.max_us 59.8
measure: r2.beside_physics.start_wait.p50_us 7.5
measure: r2.beside_physics.start_wait.p99_us 12.6
measure: r2.beside_physics.start_wait.max_us 75.8
measure: r2.beside_tick.records 2779
measure: r2.beside_tick.record.p50_us 19.7
measure: r2.beside_tick.record.p99_us 29.1
measure: r2.beside_tick.record.max_us 109.3
measure: r2.beside_tick.start_wait.p50_us 7.3
measure: r2.beside_tick.start_wait.p99_us 105.0
measure: r2.beside_tick.start_wait.max_us 233.4
measure: r2.gate.openings 360
measure: r2.gate.opening.p50_us 13.8
measure: r2.gate.opening.p99_us 18.8
measure: r2.gate.opening.max_us 20.6
measure: r2.gate.wakes_idle 2368
measure: r2.gate.wakes_latch 0
measure: r2.gate.wake.p50_us 12.2
measure: r2.gate.wake.p99_us 22.3
measure: r2.gate.wake.max_us 27.6
measure: r2.gate.parked_took 241
measure: r2.gate.parked_took.from_opening.p50_us 86.6
measure: r2.gate.parked_took.from_opening.max_us 194.0
measure: r2.gate.parked_took.start_wait.p50_us 6.2
measure: r2.gate.parked_took.start_wait.max_us 17.2
measure: r2.gate.awake_took 119
measure: alone.records 600
measure: alone.record.p50_us 20.0
measure: alone.record.p99_us 44.8
measure: alone.record.max_us 76.7
measure: alone.start_wait.p50_us 7.5
measure: alone.start_wait.p99_us 15.3
measure: alone.start_wait.max_us 22.6
measure: workers 8
measure: run_job_width 7
measure: record_reservation 1
measure: reservations 1 and 2
measure: rows 100064
measure: bodies 2000
measure: instances 7
measure: ticks 360
measure: warm_up_ticks 10
test stall::the_record_beside_the_physics_phase ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 3.01s
```
