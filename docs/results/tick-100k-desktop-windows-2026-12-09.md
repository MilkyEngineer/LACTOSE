# tick-100k, desktop-windows, 2026-12-09

Criterion 1: the median step of the 100k scene on one frame worker and on N, S and the projected eight-core tick. Threshold: architecture section 22; milestone 1 plan, section 4 and decision 5.1.

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 1 and 8 |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-sim --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::cost_of_a_tick_at_100k_rows)'` |
| Processor idle | 87.0% over the run |

## Figures

| Figure | Value |
|---|---|
| `rows` | 100064 |
| `archetypes` | 5 |
| `regions` | 16 |
| `systems` | 16 |
| `ticks` | 60 |
| `warm_up_ticks` | 10 |
| `workers` | 1 and 8 |
| `hash` | 0x11c1a653b85d7d3d |
| `topology.performance` | 15 |
| `topology.efficiency` | 0 |
| `n` | 8 |
| `t1_us` | 8030.5 |
| `tn_us` | 2178.1 |
| `s_us` | 1342.0 |
| `projection_us` | 2178.1 |

## Output

```text

running 1 test
1 frame worker(s), 100064 rows, 60 ticks: median / p90 in µs
  step (whole)                                8030.5    8488.5
  node casein::events                           23.4      27.7
  node casein::sync                            331.7     537.0
  sync_point closing                             1.2       1.6
  sync_point sim::input                        201.8     389.9
  sync_point sim::physics                       73.8      84.3
  sync_point sim::post                           0.1       0.1
  sync_point sim::simulation                     0.3       0.5
  system cost::drag                            510.3     524.3
  system cost::energy                          708.1     739.9
  system cost::input_writer                      0.6       0.9
  system cost::integrate                      1007.9    1359.6
  system cost::steer                             9.2      15.5
  system cost::strike                         1461.9    1556.0
  system cost::take_hits                      2293.6    2413.6
  system cost::timers                         1140.4    1181.4
  system cost::touch                           367.3     373.9
  system cost::weather                           6.0       7.3
  system sim::apply_frame_regions                3.7       4.4
  system sim::apply_inputs                      21.7      31.2
  system sim::apply_region_policy                0.8       1.2
  system sim::apply_sessions                     4.2       5.6
  system sim::apply_staged_state                 0.9       1.2
  system sim::begin_tick                         5.3       6.8
  hash (all regions)                         15085.6   15596.3
  hash (one region)                            898.9
8 frame worker(s), 100064 rows, 60 ticks: median / p90 in µs
  step (whole)                                2178.1    2397.4
  node casein::events                           27.7      33.6
  node casein::sync                            387.6     560.6
  sync_point closing                             0.6       1.7
  sync_point sim::input                        235.4     352.3
  sync_point sim::physics                       95.5     125.4
  sync_point sim::post                           0.1       0.1
  sync_point sim::simulation                     0.2       0.5
  system cost::drag                           1220.6    1612.2
  system cost::energy                         1037.9    1335.5
  system cost::input_writer                      0.5       0.7
  system cost::integrate                      1889.5    2201.6
  system cost::steer                             9.3      16.2
  system cost::strike                         1878.2    2406.2
  system cost::take_hits                      2402.8    2710.5
  system cost::timers                         1767.4    2082.8
  system cost::touch                           662.3     799.9
  system cost::weather                           8.5      11.5
  system sim::apply_frame_regions                2.6       4.3
  system sim::apply_inputs                      17.3      25.6
  system sim::apply_region_policy                0.7       1.1
  system sim::apply_sessions                     3.4       5.3
  system sim::apply_staged_state                 0.6       0.9
  system sim::begin_tick                         3.9       7.8
  hash (all regions)                         15049.6   17306.3
  hash (one region)                            949.3
measure: rows 100064
measure: archetypes 5
measure: regions 16
measure: systems 16
measure: ticks 60
measure: warm_up_ticks 10
measure: workers 1 and 8
measure: hash 0x11c1a653b85d7d3d
measure: topology.performance 15
measure: topology.efficiency 0
measure: n 8
measure: t1_us 8030.5
measure: tn_us 2178.1
measure: s_us 1342.0
measure: projection_us 2178.1
T1 8030.5 µs, T8 2178.1 µs, S 1342.0 µs, projected eight-core tick 2178.1 µs (at most 4,000)
test cost::cost_of_a_tick_at_100k_rows ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 3.09s
```
