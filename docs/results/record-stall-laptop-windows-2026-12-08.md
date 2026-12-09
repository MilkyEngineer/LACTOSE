# record-stall, laptop-windows, 2026-12-08

A frame's record of the minimal renderer on null beside the composed tick's physics phase, at a physics reservation of one frame worker and of two, and alone. Threshold: none: recorded, and `RECORD_RESERVATION` is read from it (milestone 2 plan, section 4 and decision 5.16; verification row 21; D162).

| | |
|---|---|
| CPU | 12th Gen Intel(R) Core(TM) i7-12650H (windows Microsoft Windows [Version 10.0.26300.9974], x86_64) |
| Topology | 6 performance + 4 efficiency cores, as the executor detected them |
| Workers | 6 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=stall::the_record_beside_the_physics_phase)'` |
| Processor idle | 59.2% over the run |

## Figures

| Figure | Value |
|---|---|
| `task_role` | not applicable |
| `r1.physics_us` | 3933.2 |
| `r1.step_us` | 7370.2 |
| `r1.beside_physics.records` | 11056 |
| `r1.beside_physics.record.p50_us` | 23.5 |
| `r1.beside_physics.record.p99_us` | 57.0 |
| `r1.beside_physics.record.max_us` | 334.3 |
| `r1.beside_physics.start_wait.p50_us` | 8.5 |
| `r1.beside_physics.start_wait.p99_us` | 23.0 |
| `r1.beside_physics.start_wait.max_us` | 238.7 |
| `r1.beside_tick.records` | 7653 |
| `r1.beside_tick.record.p50_us` | 20.2 |
| `r1.beside_tick.record.p99_us` | 40.5 |
| `r1.beside_tick.record.max_us` | 119.1 |
| `r1.beside_tick.start_wait.p50_us` | 9.5 |
| `r1.beside_tick.start_wait.p99_us` | 312.6 |
| `r1.beside_tick.start_wait.max_us` | 556.8 |
| `r1.gate.openings` | 360 |
| `r1.gate.opening.p50_us` | 15.2 |
| `r1.gate.opening.p99_us` | 21.2 |
| `r1.gate.opening.max_us` | 22.7 |
| `r1.gate.wakes_idle` | 1542 |
| `r1.gate.wakes_latch` | 0 |
| `r1.gate.wake.p50_us` | 15.0 |
| `r1.gate.wake.p99_us` | 52.1 |
| `r1.gate.wake.max_us` | 177.4 |
| `r1.gate.parked_took` | 218 |
| `r1.gate.parked_took.from_opening.p50_us` | 30.5 |
| `r1.gate.parked_took.from_opening.max_us` | 386.7 |
| `r1.gate.parked_took.start_wait.p50_us` | 1.7 |
| `r1.gate.parked_took.start_wait.max_us` | 65.5 |
| `r1.gate.awake_took` | 142 |
| `r2.physics_us` | 4207.4 |
| `r2.step_us` | 7624.1 |
| `r2.beside_physics.records` | 12363 |
| `r2.beside_physics.record.p50_us` | 20.6 |
| `r2.beside_physics.record.p99_us` | 43.5 |
| `r2.beside_physics.record.max_us` | 176.3 |
| `r2.beside_physics.start_wait.p50_us` | 8.2 |
| `r2.beside_physics.start_wait.p99_us` | 13.1 |
| `r2.beside_physics.start_wait.max_us` | 80.4 |
| `r2.beside_tick.records` | 7818 |
| `r2.beside_tick.record.p50_us` | 19.9 |
| `r2.beside_tick.record.p99_us` | 40.4 |
| `r2.beside_tick.record.max_us` | 107.0 |
| `r2.beside_tick.start_wait.p50_us` | 9.4 |
| `r2.beside_tick.start_wait.p99_us` | 310.3 |
| `r2.beside_tick.start_wait.max_us` | 714.0 |
| `r2.gate.openings` | 360 |
| `r2.gate.opening.p50_us` | 14.2 |
| `r2.gate.opening.p99_us` | 19.9 |
| `r2.gate.opening.max_us` | 21.3 |
| `r2.gate.wakes_idle` | 1375 |
| `r2.gate.wakes_latch` | 0 |
| `r2.gate.wake.p50_us` | 14.4 |
| `r2.gate.wake.p99_us` | 43.5 |
| `r2.gate.wake.max_us` | 61.2 |
| `r2.gate.parked_took` | 222 |
| `r2.gate.parked_took.from_opening.p50_us` | 28.2 |
| `r2.gate.parked_took.from_opening.max_us` | 175.2 |
| `r2.gate.parked_took.start_wait.p50_us` | 1.8 |
| `r2.gate.parked_took.start_wait.max_us` | 12.6 |
| `r2.gate.awake_took` | 138 |
| `alone.records` | 600 |
| `alone.record.p50_us` | 17.5 |
| `alone.record.p99_us` | 33.8 |
| `alone.record.max_us` | 47.3 |
| `alone.start_wait.p50_us` | 8.1 |
| `alone.start_wait.p99_us` | 11.3 |
| `alone.start_wait.max_us` | 71.9 |
| `workers` | 6 |
| `run_job_width` | 5 |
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
measure: r1.physics_us 3933.2
measure: r1.step_us 7370.2
measure: r1.beside_physics.records 11056
measure: r1.beside_physics.record.p50_us 23.5
measure: r1.beside_physics.record.p99_us 57.0
measure: r1.beside_physics.record.max_us 334.3
measure: r1.beside_physics.start_wait.p50_us 8.5
measure: r1.beside_physics.start_wait.p99_us 23.0
measure: r1.beside_physics.start_wait.max_us 238.7
measure: r1.beside_tick.records 7653
measure: r1.beside_tick.record.p50_us 20.2
measure: r1.beside_tick.record.p99_us 40.5
measure: r1.beside_tick.record.max_us 119.1
measure: r1.beside_tick.start_wait.p50_us 9.5
measure: r1.beside_tick.start_wait.p99_us 312.6
measure: r1.beside_tick.start_wait.max_us 556.8
measure: r1.gate.openings 360
measure: r1.gate.opening.p50_us 15.2
measure: r1.gate.opening.p99_us 21.2
measure: r1.gate.opening.max_us 22.7
measure: r1.gate.wakes_idle 1542
measure: r1.gate.wakes_latch 0
measure: r1.gate.wake.p50_us 15.0
measure: r1.gate.wake.p99_us 52.1
measure: r1.gate.wake.max_us 177.4
measure: r1.gate.parked_took 218
measure: r1.gate.parked_took.from_opening.p50_us 30.5
measure: r1.gate.parked_took.from_opening.max_us 386.7
measure: r1.gate.parked_took.start_wait.p50_us 1.7
measure: r1.gate.parked_took.start_wait.max_us 65.5
measure: r1.gate.awake_took 142
measure: r2.physics_us 4207.4
measure: r2.step_us 7624.1
measure: r2.beside_physics.records 12363
measure: r2.beside_physics.record.p50_us 20.6
measure: r2.beside_physics.record.p99_us 43.5
measure: r2.beside_physics.record.max_us 176.3
measure: r2.beside_physics.start_wait.p50_us 8.2
measure: r2.beside_physics.start_wait.p99_us 13.1
measure: r2.beside_physics.start_wait.max_us 80.4
measure: r2.beside_tick.records 7818
measure: r2.beside_tick.record.p50_us 19.9
measure: r2.beside_tick.record.p99_us 40.4
measure: r2.beside_tick.record.max_us 107.0
measure: r2.beside_tick.start_wait.p50_us 9.4
measure: r2.beside_tick.start_wait.p99_us 310.3
measure: r2.beside_tick.start_wait.max_us 714.0
measure: r2.gate.openings 360
measure: r2.gate.opening.p50_us 14.2
measure: r2.gate.opening.p99_us 19.9
measure: r2.gate.opening.max_us 21.3
measure: r2.gate.wakes_idle 1375
measure: r2.gate.wakes_latch 0
measure: r2.gate.wake.p50_us 14.4
measure: r2.gate.wake.p99_us 43.5
measure: r2.gate.wake.max_us 61.2
measure: r2.gate.parked_took 222
measure: r2.gate.parked_took.from_opening.p50_us 28.2
measure: r2.gate.parked_took.from_opening.max_us 175.2
measure: r2.gate.parked_took.start_wait.p50_us 1.8
measure: r2.gate.parked_took.start_wait.max_us 12.6
measure: r2.gate.awake_took 138
measure: alone.records 600
measure: alone.record.p50_us 17.5
measure: alone.record.p99_us 33.8
measure: alone.record.max_us 47.3
measure: alone.start_wait.p50_us 8.1
measure: alone.start_wait.p99_us 11.3
measure: alone.start_wait.max_us 71.9
measure: workers 6
measure: run_job_width 5
measure: record_reservation 1
measure: reservations 1 and 2
measure: rows 100064
measure: bodies 2000
measure: instances 7
measure: ticks 360
measure: warm_up_ticks 10
test stall::the_record_beside_the_physics_phase ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 36 filtered out; finished in 6.07s
```
