# tick-100k, desktop-windows, 2026-12-09

Criterion 1: the median step of the 100k scene on one frame worker and on N, S and the projected eight-core tick. Threshold: architecture section 22; milestone 1 plan, section 4 and decision 5.1.

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 1 and 8 |
| Commit | `a539d60461a8` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-sim --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=cost::cost_of_a_tick_at_100k_rows)'` |
| Processor idle | 94.0% over the run |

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
| `t1_us` | 7900.3 |
| `tn_us` | 1924.3 |
| `s_us` | 1070.6 |
| `projection_us` | 1924.3 |

## Output

```text

running 1 test
1 frame worker(s), 100064 rows, 60 ticks: median / p90 in µs
  step (whole)                                7900.3    8464.6
  node casein::events                           22.2      25.2
  node casein::sync                            318.8     522.4
  sync_point closing                             0.5       1.3
  sync_point sim::input                        196.6     387.1
  sync_point sim::physics                       69.0      84.2
  sync_point sim::post                           0.0       0.1
  sync_point sim::simulation                     0.2       0.5
  system cost::drag                            515.1     533.5
  system cost::energy                          700.3     717.7
  system cost::input_writer                      0.5       0.8
  system cost::integrate                      1010.9    1329.1
  system cost::steer                             9.1      15.3
  system cost::strike                         1440.7    1514.0
  system cost::take_hits                      2309.7    2400.2
  system cost::timers                         1089.5    1213.6
  system cost::touch                           369.3     380.8
  system cost::weather                           5.1       6.7
  system sim::apply_frame_regions                2.4       3.9
  system sim::apply_inputs                      15.8      25.5
  system sim::apply_region_policy                0.6       1.1
  system sim::apply_sessions                     3.1       5.0
  system sim::apply_staged_state                 0.6       1.1
  system sim::begin_tick                         3.7       6.1
  hash (all regions)                         14977.7   15382.4
  hash (one region)                            893.4
8 frame worker(s), 100064 rows, 60 ticks: median / p90 in µs
  step (whole)                                1924.3    2051.0
  node casein::events                           22.6      40.5
  node casein::sync                            304.6     333.4
  sync_point closing                             0.3       0.4
  sync_point sim::input                        193.2     198.0
  sync_point sim::physics                       72.9      91.6
  sync_point sim::post                           0.1       0.1
  sync_point sim::simulation                     0.1       0.2
  system cost::drag                            905.1    1032.5
  system cost::energy                          988.8    1262.9
  system cost::input_writer                      0.4       0.5
  system cost::integrate                      1585.2    1760.8
  system cost::steer                             7.4       8.6
  system cost::strike                         1757.4    2363.1
  system cost::take_hits                      2319.8    2431.1
  system cost::timers                         1759.0    2083.1
  system cost::touch                           631.1     728.7
  system cost::weather                           6.1       7.4
  system sim::apply_frame_regions                1.4       1.9
  system sim::apply_inputs                      13.9      16.0
  system sim::apply_region_policy                0.5       0.6
  system sim::apply_sessions                     2.5       2.8
  system sim::apply_staged_state                 0.5       0.6
  system sim::begin_tick                         2.9       3.6
  hash (all regions)                         14612.3   14726.6
  hash (one region)                           1274.7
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
measure: t1_us 7900.3
measure: tn_us 1924.3
measure: s_us 1070.6
measure: projection_us 1924.3
T1 7900.3 µs, T8 1924.3 µs, S 1070.6 µs, projected eight-core tick 1924.3 µs (at most 4,000)
test cost::cost_of_a_tick_at_100k_rows ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 87 filtered out; finished in 3.00s
```
