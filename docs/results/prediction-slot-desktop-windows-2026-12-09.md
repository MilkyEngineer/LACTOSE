# prediction-slot, desktop-windows, 2026-12-09

Criterion 5: the take and the restore of a prediction slot on the spike's thrown scene with Rapier. Threshold: architecture section 22; milestone 1 plan, section 4.

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 4 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=spike::cost_of_a_prediction_slot)'` |
| Processor idle | unavailable: the run took 1.0 s, and the sampler printed only its first sample, which is dropped, in it |

## Figures

| Figure | Value |
|---|---|
| `workers` | 4 |
| `frames` | 152 |
| `tick` | 157 |
| `rounds` | 200 |
| `ring_depth` | 60 |
| `entities` | 115 |
| `claimed` | 51 |
| `fixed_colliders` | 5 |
| `proxies` | 59 |
| `world_snapshot_us` | 13.2 |
| `physics_snapshot_us` | 78.2 |
| `snapshot_us` | 91.4 |
| `record_us` | 59.7 |
| `take_us` | 151.1 |
| `world_restore_us` | 12.4 |
| `physics_restore_us` | 59.5 |
| `restore_us` | 71.7 |
| `world_bytes` | 91988 |
| `physics_bytes` | 251041 |
| `record_bytes` | 14892 |
| `ring_physics_bytes` | 15062460 |
| `ring_bytes_first_us` | 12579.8 |
| `ring_bytes_again_us` | 0.5 |

## Output

```text

running 1 test
measure: workers 4
measure: frames 152
measure: tick 157
measure: rounds 200
measure: ring_depth 60
measure: entities 115
measure: claimed 51
measure: fixed_colliders 5
measure: proxies 59
measure: world_snapshot_us 13.2
measure: physics_snapshot_us 78.2
measure: snapshot_us 91.4
measure: record_us 59.7
measure: take_us 151.1
measure: world_restore_us 12.4
measure: physics_restore_us 59.5
measure: restore_us 71.7
measure: world_bytes 91988
measure: physics_bytes 251041
measure: record_bytes 14892
measure: ring_physics_bytes 15062460
measure: ring_bytes_first_us 12579.8
measure: ring_bytes_again_us 0.5
test spike::cost_of_a_prediction_slot ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 98 filtered out; finished in 0.24s
```
