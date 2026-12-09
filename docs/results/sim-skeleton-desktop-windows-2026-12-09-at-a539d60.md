# sim-skeleton, desktop-windows, 2026-12-09

Criterion 6: the sim skeleton of 200 characters; figure (b) is the criterion's. Threshold: architecture section 22; milestone 1 plan, section 4.

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 1 and 4 |
| Commit | `a539d60461a8` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-anim --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::the_sim_skeleton_budget)'` |
| Processor idle | 92.4% over the run |

## Figures

| Figure | Value |
|---|---|
| `a.evaluate_us` | 64.1 |
| `characters` | 200 |
| `bones` | 16 |
| `ticks` | 1000 |
| `workers` | 1 and 4 |
| `b.w1.with_us` | 99.7 |
| `b.w1.without_us` | 19.7 |
| `b.w1.difference_us` | 80.0 |
| `b.w4.with_us` | 43.9 |
| `b.w4.without_us` | 16.1 |
| `b.w4.difference_us` | 27.8 |
| `c.test_backend.w1.with_us` | 2084.6 |
| `c.test_backend.w1.without_us` | 120.3 |
| `c.test_backend.w1.bodies_us` | 1964.3 |
| `c.test_backend.w4.with_us` | 2483.3 |
| `c.test_backend.w4.without_us` | 87.6 |
| `c.test_backend.w4.bodies_us` | 2395.7 |
| `c.no_physics.w1.with_us` | 751.5 |
| `c.no_physics.w1.without_us` | 129.1 |
| `c.no_physics.w1.bodies_us` | 622.4 |
| `c.no_physics.w4.with_us` | 771.4 |
| `c.no_physics.w4.without_us` | 82.4 |
| `c.no_physics.w4.bodies_us` | 689.0 |

## Output

```text

running 1 test
measure: a.evaluate_us 64.1
(a) SimPose::evaluate, 200 characters, half blending: median 64.1 us, best 63.3 us per tick
measure: characters 200
measure: bones 16
measure: ticks 1000
measure: workers 1 and 4
measure: b.w1.with_us 99.7
measure: b.w1.without_us 19.7
measure: b.w1.difference_us 80.0
(b) Simulation::step, 1 worker(s): median 99.7 us with SimPose, 19.7 us without, 80.0 us difference per tick
measure: b.w4.with_us 43.9
measure: b.w4.without_us 16.1
measure: b.w4.difference_us 27.8
(b) Simulation::step, 4 worker(s): median 43.9 us with SimPose, 16.1 us without, 27.8 us difference per tick
measure: c.test_backend.w1.with_us 2084.6
measure: c.test_backend.w1.without_us 120.3
measure: c.test_backend.w1.bodies_us 1964.3
(c) a body on every bone, test backend, contacts off, 1 worker(s): median 2084.6 us with, 120.3 us without, 1964.3 us of bodies per tick
measure: c.test_backend.w4.with_us 2483.3
measure: c.test_backend.w4.without_us 87.6
measure: c.test_backend.w4.bodies_us 2395.7
(c) a body on every bone, test backend, contacts off, 4 worker(s): median 2483.3 us with, 87.6 us without, 2395.7 us of bodies per tick
measure: c.no_physics.w1.with_us 751.5
measure: c.no_physics.w1.without_us 129.1
measure: c.no_physics.w1.bodies_us 622.4
(c) a body on every bone, no physics, 1 worker(s): median 751.5 us with, 129.1 us without, 622.4 us of bodies per tick
measure: c.no_physics.w4.with_us 771.4
measure: c.no_physics.w4.without_us 82.4
measure: c.no_physics.w4.bodies_us 689.0
(c) a body on every bone, no physics, 4 worker(s): median 771.4 us with, 82.4 us without, 689.0 us of bodies per tick
test cost::the_sim_skeleton_budget ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 83 filtered out; finished in 7.65s
```
