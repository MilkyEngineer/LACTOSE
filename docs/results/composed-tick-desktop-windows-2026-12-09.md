# composed-tick, desktop-windows, 2026-12-09

The 100k scene with 2,000 bodies on Rapier beside it, on one frame worker and on N. Threshold: none: recorded beside criteria 1 and 4 (milestone 1 plan, section 4).

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 1 and 8 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::composed::cost_of_the_composed_tick)'` |
| Processor idle | unavailable: the run took 1.8 s, and the sampler printed only its first sample, which is dropped, in it |

## Figures

| Figure | Value |
|---|---|
| `w1.step_us` | 10033.6 |
| `w1.physics_us` | 2148.6 |
| `w8.step_us` | 2813.5 |
| `w8.physics_us` | 1254.4 |
| `workers` | 1 and 8 |
| `rows` | 100064 |
| `bodies` | 2000 |
| `ticks` | 60 |
| `warm_up_ticks` | 10 |
| `n` | 8 |
| `t1_us` | 10033.6 |
| `tn_us` | 2813.5 |
| `s_us` | 1782.1 |
| `projection_us` | 2813.5 |

## Output

```text

running 1 test
measure: w1.step_us 10033.6
measure: w1.physics_us 2148.6
measure: w8.step_us 2813.5
measure: w8.physics_us 1254.4
measure: workers 1 and 8
measure: rows 100064
measure: bodies 2000
measure: ticks 60
measure: warm_up_ticks 10
measure: n 8
measure: t1_us 10033.6
measure: tn_us 2813.5
measure: s_us 1782.1
measure: projection_us 2813.5
test cost::composed::cost_of_the_composed_tick ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 98 filtered out; finished in 1.07s
```
