# rollback-seven-ticks, laptop-windows, 2026-12-08

Criterion 7: a seven-tick rollback on the spike's thrown scene with Rapier. Threshold: none: recorded (architecture section 22; milestone 1 plan, section 4).

| | |
|---|---|
| CPU | 12th Gen Intel(R) Core(TM) i7-12650H (windows Microsoft Windows [Version 10.0.26300.9974], x86_64) |
| Topology | 6 performance + 4 efficiency cores, as the executor detected them |
| Workers | 4 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=spike::cost_of_a_seven_tick_rollback)'` |
| Processor idle | unavailable: the run took 1.1 s, and the sampler printed only its first sample, which is dropped, in it |

## Figures

| Figure | Value |
|---|---|
| `workers` | 4 |
| `frames` | 158 |
| `rollbacks` | 20 |
| `resimulated` | 7 |
| `rollback_us` | 5930.8 |
| `per_tick_us` | 847.3 |

## Output

```text

running 1 test
measure: workers 4
measure: frames 158
measure: rollbacks 20
measure: resimulated 7
measure: rollback_us 5930.8
measure: per_tick_us 847.3
test spike::cost_of_a_seven_tick_rollback ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 98 filtered out; finished in 0.45s
```
