# sim-skeleton, laptop-windows, 2026-12-08

Criterion 6: the sim skeleton of 200 characters; figure (b) is the criterion's. Threshold: architecture section 22; milestone 1 plan, section 4.

| | |
|---|---|
| CPU | 12th Gen Intel(R) Core(TM) i7-12650H (windows Microsoft Windows [Version 10.0.26300.9974], x86_64) |
| Topology | 6 performance + 4 efficiency cores, as the executor detected them |
| Workers | 1 and 4 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-anim --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::the_sim_skeleton_budget)'` |
| Processor idle | 83.3% over the run |

## Figures

| Figure | Value |
|---|---|
| `a.evaluate_us` | 113.2 |
| `characters` | 200 |
| `bones` | 16 |
| `ticks` | 1000 |
| `workers` | 1 and 4 |
| `b.w1.with_us` | 182.9 |
| `b.w1.without_us` | 43.2 |
| `b.w1.difference_us` | 139.7 |
| `b.w4.with_us` | 104.9 |
| `b.w4.without_us` | 40.2 |
| `b.w4.difference_us` | 64.7 |
| `c.test_backend.w1.with_us` | 4332.9 |
| `c.test_backend.w1.without_us` | 225.0 |
| `c.test_backend.w1.bodies_us` | 4107.9 |
| `c.test_backend.w4.with_us` | 5500.0 |
| `c.test_backend.w4.without_us` | 136.1 |
| `c.test_backend.w4.bodies_us` | 5363.9 |
| `c.no_physics.w1.with_us` | 1444.4 |
| `c.no_physics.w1.without_us` | 221.9 |
| `c.no_physics.w1.bodies_us` | 1222.5 |
| `c.no_physics.w4.with_us` | 1881.6 |
| `c.no_physics.w4.without_us` | 128.0 |
| `c.no_physics.w4.bodies_us` | 1753.6 |

## Output

```text

running 1 test
measure: a.evaluate_us 113.2
(a) SimPose::evaluate, 200 characters, half blending: median 113.2 us, best 112.9 us per tick
measure: characters 200
measure: bones 16
measure: ticks 1000
measure: workers 1 and 4
measure: b.w1.with_us 182.9
measure: b.w1.without_us 43.2
measure: b.w1.difference_us 139.7
(b) Simulation::step, 1 worker(s): median 182.9 us with SimPose, 43.2 us without, 139.7 us difference per tick
measure: b.w4.with_us 104.9
measure: b.w4.without_us 40.2
measure: b.w4.difference_us 64.7
(b) Simulation::step, 4 worker(s): median 104.9 us with SimPose, 40.2 us without, 64.7 us difference per tick
measure: c.test_backend.w1.with_us 4332.9
measure: c.test_backend.w1.without_us 225.0
measure: c.test_backend.w1.bodies_us 4107.9
(c) a body on every bone, test backend, contacts off, 1 worker(s): median 4332.9 us with, 225.0 us without, 4107.9 us of bodies per tick
measure: c.test_backend.w4.with_us 5500.0
measure: c.test_backend.w4.without_us 136.1
measure: c.test_backend.w4.bodies_us 5363.9
(c) a body on every bone, test backend, contacts off, 4 worker(s): median 5500.0 us with, 136.1 us without, 5363.9 us of bodies per tick
measure: c.no_physics.w1.with_us 1444.4
measure: c.no_physics.w1.without_us 221.9
measure: c.no_physics.w1.bodies_us 1222.5
(c) a body on every bone, no physics, 1 worker(s): median 1444.4 us with, 221.9 us without, 1222.5 us of bodies per tick
measure: c.no_physics.w4.with_us 1881.6
measure: c.no_physics.w4.without_us 128.0
measure: c.no_physics.w4.bodies_us 1753.6
(c) a body on every bone, no physics, 4 worker(s): median 1881.6 us with, 128.0 us without, 1753.6 us of bodies per tick
test cost::the_sim_skeleton_budget ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 83 filtered out; finished in 17.59s
```
