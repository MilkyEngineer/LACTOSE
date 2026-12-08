# reload-100k, apple-m1, 2026-12-08

The full diff of a 100k-row region reloaded in place on Rapier (D124). Threshold: none: recorded (docs/verification.md).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 4 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::cost_of_a_100k_reload)'` |
| Load average | 13.52 6.41 3.93 before, 12.52 6.32 3.91 after |

## Figures

| Figure | Value |
|---|---|
| `rows` | 100000 |
| `bodies` | 2000 |
| `statics` | 50001 |
| `frame_workers` | 4 |
| `reloads` | 5 |
| `reload.step_us` | 347043.9 |
| `reload.sync_us` | 114005.8 |
| `tick.step_us` | 2057.5 |
| `tick.sync_us` | 546.5 |

## Output

```text

running 1 test
measure: rows 100000
measure: bodies 2000
measure: statics 50001
measure: frame_workers 4
measure: reloads 5
measure: reload.step_us 347043.9
measure: reload.sync_us 114005.8
measure: tick.step_us 2057.5
measure: tick.sync_us 546.5
test cost::cost_of_a_100k_reload ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 99 filtered out; finished in 2.26s
```
