# reload-100k, laptop-windows, 2026-12-08

The full diff of a 100k-row region reloaded in place on Rapier (D124). Threshold: none: recorded (docs/verification.md).

| | |
|---|---|
| CPU | 12th Gen Intel(R) Core(TM) i7-12650H (windows Microsoft Windows [Version 10.0.26300.9974], x86_64) |
| Topology | 6 performance + 4 efficiency cores, as the executor detected them |
| Workers | 6 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::cost_of_a_100k_reload)'` |
| Processor idle | 77.7% over the run |

## Figures

| Figure | Value |
|---|---|
| `rows` | 100000 |
| `bodies` | 2000 |
| `statics` | 50001 |
| `frame_workers` | 6 |
| `reloads` | 5 |
| `reload.step_us` | 661010.1 |
| `reload.sync_us` | 202740.7 |
| `tick.step_us` | 4558.9 |
| `tick.sync_us` | 785.7 |

## Output

```text

running 1 test
measure: rows 100000
measure: bodies 2000
measure: statics 50001
measure: frame_workers 6
measure: reloads 5
measure: reload.step_us 661010.1
measure: reload.sync_us 202740.7
measure: tick.step_us 4558.9
measure: tick.sync_us 785.7
test cost::cost_of_a_100k_reload ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 98 filtered out; finished in 4.45s
```
