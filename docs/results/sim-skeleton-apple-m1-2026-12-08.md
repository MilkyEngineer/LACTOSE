# sim-skeleton, apple-m1, 2026-12-08

Criterion 6: the sim skeleton of 200 characters; figure (b) is the criterion's. Threshold: architecture section 22; milestone 1 plan, section 4.

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 1 and 4 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-anim --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::the_sim_skeleton_budget)'` |
| Load average | 5.09 5.46 4.06 before, 5.00 5.43 4.06 after |

## Figures

| Figure | Value |
|---|---|
| `a.evaluate_us` | 160.2 |
| `characters` | 200 |
| `bones` | 16 |
| `ticks` | 1000 |
| `workers` | 1 and 4 |
| `b.w1.with_us` | 228.0 |
| `b.w1.without_us` | 45.8 |
| `b.w1.difference_us` | 182.2 |
| `b.w4.with_us` | 135.0 |
| `b.w4.without_us` | 38.4 |
| `b.w4.difference_us` | 96.5 |
| `c.test_backend.w1.with_us` | 2882.3 |
| `c.test_backend.w1.without_us` | 255.3 |
| `c.test_backend.w1.bodies_us` | 2627.0 |
| `c.test_backend.w4.with_us` | 2696.1 |
| `c.test_backend.w4.without_us` | 161.1 |
| `c.test_backend.w4.bodies_us` | 2535.0 |
| `c.no_physics.w1.with_us` | 997.2 |
| `c.no_physics.w1.without_us` | 252.6 |
| `c.no_physics.w1.bodies_us` | 744.6 |
| `c.no_physics.w4.with_us` | 765.0 |
| `c.no_physics.w4.without_us` | 141.9 |
| `c.no_physics.w4.bodies_us` | 623.1 |

## Output

```text

running 1 test
measure: a.evaluate_us 160.2
(a) SimPose::evaluate, 200 characters, half blending: median 160.2 us, best 148.0 us per tick
measure: characters 200
measure: bones 16
measure: ticks 1000
measure: workers 1 and 4
measure: b.w1.with_us 228.0
measure: b.w1.without_us 45.8
measure: b.w1.difference_us 182.2
(b) Simulation::step, 1 worker(s): median 228.0 us with SimPose, 45.8 us without, 182.2 us difference per tick
measure: b.w4.with_us 135.0
measure: b.w4.without_us 38.4
measure: b.w4.difference_us 96.5
(b) Simulation::step, 4 worker(s): median 135.0 us with SimPose, 38.4 us without, 96.5 us difference per tick
measure: c.test_backend.w1.with_us 2882.3
measure: c.test_backend.w1.without_us 255.3
measure: c.test_backend.w1.bodies_us 2627.0
(c) a body on every bone, test backend, contacts off, 1 worker(s): median 2882.3 us with, 255.3 us without, 2627.0 us of bodies per tick
measure: c.test_backend.w4.with_us 2696.1
measure: c.test_backend.w4.without_us 161.1
measure: c.test_backend.w4.bodies_us 2535.0
(c) a body on every bone, test backend, contacts off, 4 worker(s): median 2696.1 us with, 161.1 us without, 2535.0 us of bodies per tick
measure: c.no_physics.w1.with_us 997.2
measure: c.no_physics.w1.without_us 252.6
measure: c.no_physics.w1.bodies_us 744.6
(c) a body on every bone, no physics, 1 worker(s): median 997.2 us with, 252.6 us without, 744.6 us of bodies per tick
measure: c.no_physics.w4.with_us 765.0
measure: c.no_physics.w4.without_us 141.9
measure: c.no_physics.w4.bodies_us 623.1
(c) a body on every bone, no physics, 4 worker(s): median 765.0 us with, 141.9 us without, 623.1 us of bodies per tick
test cost::the_sim_skeleton_budget ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 83 filtered out; finished in 9.39s
```
