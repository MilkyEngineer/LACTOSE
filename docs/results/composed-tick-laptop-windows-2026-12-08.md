# composed-tick, laptop-windows, 2026-12-08

The 100k scene with 2,000 bodies on Rapier beside it, on one frame worker and on N. Threshold: none: recorded beside criteria 1 and 4 (milestone 1 plan, section 4).

| | |
|---|---|
| CPU | 12th Gen Intel(R) Core(TM) i7-12650H (windows Microsoft Windows [Version 10.0.26300.9974], x86_64) |
| Topology | 6 performance + 4 efficiency cores, as the executor detected them |
| Workers | 1 and 6 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::composed::cost_of_the_composed_tick)'` |
| Processor idle | 89.0% over the run |

## Figures

| Figure | Value |
|---|---|
| `w1.step_us` | 23551.9 |
| `w1.physics_us` | 9225.4 |
| `w6.step_us` | 9188.2 |
| `w6.physics_us` | 4707.9 |
| `workers` | 1 and 6 |
| `rows` | 100064 |
| `bodies` | 2000 |
| `ticks` | 60 |
| `warm_up_ticks` | 10 |
| `n` | 6 |
| `t1_us` | 23551.9 |
| `tn_us` | 9188.2 |
| `s_us` | 6315.5 |
| `projection_us` | 8470.0 |

## Output

```text

running 1 test
measure: w1.step_us 23551.9
measure: w1.physics_us 9225.4
measure: w6.step_us 9188.2
measure: w6.physics_us 4707.9
measure: workers 1 and 6
measure: rows 100064
measure: bodies 2000
measure: ticks 60
measure: warm_up_ticks 10
measure: n 6
measure: t1_us 23551.9
measure: tn_us 9188.2
measure: s_us 6315.5
measure: projection_us 8470.0
test cost::composed::cost_of_the_composed_tick ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 98 filtered out; finished in 2.62s
```
