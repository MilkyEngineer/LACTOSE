# bone-bodies, desktop-windows, 2026-12-09

200 characters with a Rapier body on each of their sixteen bones, against none. Threshold: none: recorded (docs/verification.md).

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 1 and 8 |
| Commit | `a539d60461a8` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::cost_of_bone_bodies_on_rapier)'` |
| Processor idle | 93.5% over the run |

## Figures

| Figure | Value |
|---|---|
| `characters` | 200 |
| `bones` | 16 |
| `ticks` | 300 |
| `warm_up_ticks` | 50 |
| `workers` | 1 and 8 |
| `w1.with_us` | 5126.7 |
| `w1.without_us` | 130.0 |
| `w1.bodies_us` | 4996.7 |
| `w8.with_us` | 4065.7 |
| `w8.without_us` | 152.2 |
| `w8.bodies_us` | 3913.5 |

## Output

```text

running 1 test
measure: characters 200
measure: bones 16
measure: ticks 300
measure: warm_up_ticks 50
measure: workers 1 and 8
measure: w1.with_us 5126.7
measure: w1.without_us 130.0
measure: w1.bodies_us 4996.7
measure: w8.with_us 4065.7
measure: w8.without_us 152.2
measure: w8.bodies_us 3913.5
test cost::cost_of_bone_bodies_on_rapier ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 56 filtered out; finished in 3.56s
```
