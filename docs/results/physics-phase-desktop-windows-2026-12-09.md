# physics-phase, desktop-windows, 2026-12-09

Criterion 4: the sync, step and write-back of 100k rows with 2,000 awake bodies on Rapier. Threshold: architecture section 22; milestone 1 plan, section 4.

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 8 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::cost_of_the_physics_phase_at_100k_rows)'` |
| Processor idle | unavailable: the run took 1.1 s, and the sampler printed only its first sample, which is dropped, in it |

## Figures

| Figure | Value |
|---|---|
| `rows` | 100000 |
| `bodies` | 2000 |
| `statics` | 50001 |
| `plain_rows` | 47999 |
| `frame_workers` | 8 |
| `solver_threads` | 7 |
| `ticks` | 60 |
| `warm_up_ticks` | 30 |
| `sync_us` | 354.6 |
| `step_us` | 438.4 |
| `write_back_us` | 281.8 |
| `phase_us` | 1077.6 |
| `server_step_us` | 1116.9 |

## Output

```text

running 1 test
measure: rows 100000
measure: bodies 2000
measure: statics 50001
measure: plain_rows 47999
measure: frame_workers 8
measure: solver_threads 7
measure: ticks 60
measure: warm_up_ticks 30
measure: sync_us 354.6
measure: step_us 438.4
measure: write_back_us 281.8
measure: phase_us 1077.6
measure: server_step_us 1116.9
test cost::cost_of_the_physics_phase_at_100k_rows ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 98 filtered out; finished in 0.34s
```
