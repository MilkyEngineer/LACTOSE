# tick-100k, laptop-windows, 2026-12-08

Criterion 1: the median step of the 100k scene on one frame worker and on N, S and the projected eight-core tick. Threshold: architecture section 22; milestone 1 plan, section 4 and decision 5.1.

| | |
|---|---|
| CPU | 12th Gen Intel(R) Core(TM) i7-12650H (windows Microsoft Windows [Version 10.0.26300.9974], x86_64) |
| Topology | 6 performance + 4 efficiency cores, as the executor detected them |
| Workers | 1 and 6 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-sim --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::cost_of_a_tick_at_100k_rows)'` |
| Processor idle | unavailable: the run took 6.0 s, and the sampler printed no sample in it |

## Figures

| Figure | Value |
|---|---|
| `rows` | 100064 |
| `archetypes` | 5 |
| `regions` | 16 |
| `systems` | 16 |
| `ticks` | 60 |
| `warm_up_ticks` | 10 |
| `workers` | 1 and 6 |
| `hash` | 0x11c1a653b85d7d3d |
| `topology.performance` | 6 |
| `topology.efficiency` | 4 |
| `n` | 6 |
| `t1_us` | 14317.0 |
| `tn_us` | 3696.9 |
| `s_us` | 1572.9 |
| `projection_us` | 3165.9 |

## Output

```text

running 1 test
1 frame worker(s), 100064 rows, 60 ticks: median / p90 in µs
  step (whole)                               14317.0   15803.0
  node casein::events                           44.2      49.3
  node casein::sync                            518.2     580.6
  sync_point closing                             1.0       1.3
  sync_point sim::input                        285.1     304.0
  sync_point sim::physics                      144.1     180.3
  sync_point sim::post                           0.1       0.2
  sync_point sim::simulation                     0.3       0.6
  system cost::drag                           1018.7    1225.5
  system cost::energy                         1423.2    1737.7
  system cost::input_writer                      0.8       1.0
  system cost::integrate                      1768.8    1902.2
  system cost::steer                            16.8      19.6
  system cost::strike                         2572.5    2914.5
  system cost::take_hits                      3931.0    4482.8
  system cost::timers                         1953.9    2143.0
  system cost::touch                           654.1     726.4
  system cost::weather                          10.4      12.0
  system sim::apply_frame_regions                3.2       4.0
  system sim::apply_inputs                      28.3      31.6
  system sim::apply_region_policy                1.1       1.3
  system sim::apply_sessions                     5.1       6.0
  system sim::apply_staged_state                 1.1       1.3
  system sim::begin_tick                         6.0       8.5
  hash (all regions)                         26251.9   27973.6
  hash (one region)                           1505.5
6 frame worker(s), 100064 rows, 60 ticks: median / p90 in µs
  step (whole)                                3696.9    4421.4
  node casein::events                           43.5      60.6
  node casein::sync                            501.9     584.7
  sync_point closing                             0.8       1.1
  sync_point sim::input                        288.3     316.8
  sync_point sim::physics                      138.1     184.9
  sync_point sim::post                           0.2       0.2
  sync_point sim::simulation                     0.3       0.4
  system cost::drag                            991.6    1054.0
  system cost::energy                         1320.1    1781.8
  system cost::input_writer                      0.7       0.8
  system cost::integrate                      1930.2    2108.5
  system cost::steer                            13.8      16.9
  system cost::strike                         2738.7    3680.8
  system cost::take_hits                      3881.6    4376.2
  system cost::timers                         2049.6    2622.7
  system cost::touch                           703.0     817.9
  system cost::weather                          11.0      16.5
  system sim::apply_frame_regions                2.6       3.4
  system sim::apply_inputs                      26.3      29.3
  system sim::apply_region_policy                1.0       1.2
  system sim::apply_sessions                     4.0       5.2
  system sim::apply_staged_state                 1.0       1.2
  system sim::begin_tick                         4.6       6.6
  hash (all regions)                         24809.6   25571.7
  hash (one region)                           1494.9
measure: rows 100064
measure: archetypes 5
measure: regions 16
measure: systems 16
measure: ticks 60
measure: warm_up_ticks 10
measure: workers 1 and 6
measure: hash 0x11c1a653b85d7d3d
measure: topology.performance 6
measure: topology.efficiency 4
measure: n 6
measure: t1_us 14317.0
measure: tn_us 3696.9
measure: s_us 1572.9
measure: projection_us 3165.9
T1 14317.0 µs, T6 3696.9 µs, S 1572.9 µs, projected eight-core tick 3165.9 µs (at most 4,000)
test cost::cost_of_a_tick_at_100k_rows ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 5.31s
```
