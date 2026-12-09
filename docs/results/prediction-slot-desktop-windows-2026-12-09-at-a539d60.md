# prediction-slot, desktop-windows, 2026-12-09

Criterion 5: the take and the restore of a prediction slot on the spike's thrown scene with Rapier. Threshold: architecture section 22; milestone 1 plan, section 4.

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 4 |
| Commit | `a539d60461a8` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=spike::cost_of_a_prediction_slot)'` |
| Processor idle | unavailable: the run took 0.9 s, and the sampler printed only its first sample, which is dropped, in it |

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
| `world_snapshot_us` | 13.1 |
| `physics_snapshot_us` | 76.3 |
| `snapshot_us` | 89.4 |
| `record_us` | 51.5 |
| `take_us` | 140.9 |
| `world_restore_us` | 12.2 |
| `physics_restore_us` | 58.5 |
| `restore_us` | 71.0 |
| `world_bytes` | 91988 |
| `physics_bytes` | 251041 |
| `record_bytes` | 14892 |
| `ring_physics_bytes` | 15062460 |
| `ring_bytes_first_us` | 12607.0 |
| `ring_bytes_again_us` | 0.3 |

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
measure: world_snapshot_us 13.1
measure: physics_snapshot_us 76.3
measure: snapshot_us 89.4
measure: record_us 51.5
measure: take_us 140.9
measure: world_restore_us 12.2
measure: physics_restore_us 58.5
measure: restore_us 71.0
measure: world_bytes 91988
measure: physics_bytes 251041
measure: record_bytes 14892
measure: ring_physics_bytes 15062460
measure: ring_bytes_first_us 12607.0
measure: ring_bytes_again_us 0.3
test spike::cost_of_a_prediction_slot ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 56 filtered out; finished in 0.23s
```
