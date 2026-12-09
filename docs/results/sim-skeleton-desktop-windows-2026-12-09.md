# sim-skeleton, desktop-windows, 2026-12-09

Criterion 6: the sim skeleton of 200 characters; figure (b) is the criterion's. Threshold: architecture section 22; milestone 1 plan, section 4.

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 1 and 4 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-anim --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::the_sim_skeleton_budget)'` |
| Processor idle | 92.8% over the run |

## Figures

| Figure | Value |
|---|---|
| `a.evaluate_us` | 63.9 |
| `characters` | 200 |
| `bones` | 16 |
| `ticks` | 1000 |
| `workers` | 1 and 4 |
| `b.w1.with_us` | 99.5 |
| `b.w1.without_us` | 19.9 |
| `b.w1.difference_us` | 79.6 |
| `b.w4.with_us` | 44.1 |
| `b.w4.without_us` | 16.2 |
| `b.w4.difference_us` | 27.9 |
| `c.test_backend.w1.with_us` | 2093.2 |
| `c.test_backend.w1.without_us` | 120.7 |
| `c.test_backend.w1.bodies_us` | 1972.5 |
| `c.test_backend.w4.with_us` | 1951.0 |
| `c.test_backend.w4.without_us` | 58.2 |
| `c.test_backend.w4.bodies_us` | 1892.8 |
| `c.no_physics.w1.with_us` | 702.4 |
| `c.no_physics.w1.without_us` | 117.7 |
| `c.no_physics.w1.bodies_us` | 584.7 |
| `c.no_physics.w4.with_us` | 533.7 |
| `c.no_physics.w4.without_us` | 55.3 |
| `c.no_physics.w4.bodies_us` | 478.4 |

## Output

```text

running 1 test
measure: a.evaluate_us 63.9
(a) SimPose::evaluate, 200 characters, half blending: median 63.9 us, best 63.3 us per tick
measure: characters 200
measure: bones 16
measure: ticks 1000
measure: workers 1 and 4
measure: b.w1.with_us 99.5
measure: b.w1.without_us 19.9
measure: b.w1.difference_us 79.6
(b) Simulation::step, 1 worker(s): median 99.5 us with SimPose, 19.9 us without, 79.6 us difference per tick
measure: b.w4.with_us 44.1
measure: b.w4.without_us 16.2
measure: b.w4.difference_us 27.9
(b) Simulation::step, 4 worker(s): median 44.1 us with SimPose, 16.2 us without, 27.9 us difference per tick
measure: c.test_backend.w1.with_us 2093.2
measure: c.test_backend.w1.without_us 120.7
measure: c.test_backend.w1.bodies_us 1972.5
(c) a body on every bone, test backend, contacts off, 1 worker(s): median 2093.2 us with, 120.7 us without, 1972.5 us of bodies per tick
measure: c.test_backend.w4.with_us 1951.0
measure: c.test_backend.w4.without_us 58.2
measure: c.test_backend.w4.bodies_us 1892.8
(c) a body on every bone, test backend, contacts off, 4 worker(s): median 1951.0 us with, 58.2 us without, 1892.8 us of bodies per tick
measure: c.no_physics.w1.with_us 702.4
measure: c.no_physics.w1.without_us 117.7
measure: c.no_physics.w1.bodies_us 584.7
(c) a body on every bone, no physics, 1 worker(s): median 702.4 us with, 117.7 us without, 584.7 us of bodies per tick
measure: c.no_physics.w4.with_us 533.7
measure: c.no_physics.w4.without_us 55.3
measure: c.no_physics.w4.bodies_us 478.4
(c) a body on every bone, no physics, 4 worker(s): median 533.7 us with, 55.3 us without, 478.4 us of bodies per tick
test cost::the_sim_skeleton_budget ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 83 filtered out; finished in 6.72s
```
