# reload-100k, desktop-windows, 2026-12-09

The full diff of a 100k-row region reloaded in place on Rapier (D124). Threshold: none: recorded (docs/verification.md).

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 8 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::cost_of_a_100k_reload)'` |
| Processor idle | 94.5% over the run |

## Figures

| Figure | Value |
|---|---|
| `rows` | 100000 |
| `bodies` | 2000 |
| `statics` | 50001 |
| `frame_workers` | 8 |
| `reloads` | 5 |
| `reload.step_us` | 412456.4 |
| `reload.sync_us` | 115362.6 |
| `tick.step_us` | 1297.6 |
| `tick.sync_us` | 365.8 |

## Output

```text

running 1 test
measure: rows 100000
measure: bodies 2000
measure: statics 50001
measure: frame_workers 8
measure: reloads 5
measure: reload.step_us 412456.4
measure: reload.sync_us 115362.6
measure: tick.step_us 1297.6
measure: tick.sync_us 365.8
test cost::cost_of_a_100k_reload ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 98 filtered out; finished in 2.77s
```
