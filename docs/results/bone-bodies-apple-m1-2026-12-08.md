# bone-bodies, apple-m1, 2026-12-08

200 characters with a Rapier body on each of their sixteen bones, against none. Threshold: none: recorded (docs/verification.md).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 1 and 4 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::cost_of_bone_bodies_on_rapier)'` |
| Load average | 12.52 6.32 3.91 before, 11.76 6.26 3.90 after |

## Figures

| Figure | Value |
|---|---|
| `characters` | 200 |
| `bones` | 16 |
| `ticks` | 300 |
| `warm_up_ticks` | 50 |
| `workers` | 1 and 4 |
| `w1.with_us` | 7476.2 |
| `w1.without_us` | 242.5 |
| `w1.bodies_us` | 7233.7 |
| `w4.with_us` | 6088.7 |
| `w4.without_us` | 186.2 |
| `w4.bodies_us` | 5902.5 |

## Output

```text

running 1 test
measure: characters 200
measure: bones 16
measure: ticks 300
measure: warm_up_ticks 50
measure: workers 1 and 4
measure: w1.with_us 7476.2
measure: w1.without_us 242.5
measure: w1.bodies_us 7233.7
measure: w4.with_us 6088.7
measure: w4.without_us 186.2
measure: w4.bodies_us 5902.5
test cost::cost_of_bone_bodies_on_rapier ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 99 filtered out; finished in 4.98s
```
