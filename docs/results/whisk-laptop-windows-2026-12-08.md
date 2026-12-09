| | |
|---|---|
| Command | `cargo xtask measure --all --no-device`, which ran `WHISK_BENCH_MACHINE=laptop-windows cargo bench --locked -p lactose-task --bench whisk`, its files written under the target directory and moved here |
| Profile | bench |
| OS | windows Microsoft Windows [Version 10.0.26300.9974] (x86_64) |
| Processor idle | 75.3% over the run |

# WHISK benchmark, laptop-windows, 2026-12-08

Written by `cargo bench -p lactose-task --bench whisk`. Thresholds are those of
`crates/task/README.md`.

| | |
|---|---|
| CPU | 12th Gen Intel(R) Core(TM) i7-12650H (windows, x86_64) |
| Detected topology | 6 performance, 4 efficiency cores |
| Workers | 6 frame-critical, 4 background |
| Commit | `dfd276d15577` |
| Load average | unknown before, unknown after |
| Task role | not applicable |
| Calibration | 0.5306 kernel iterations per ns; serial check 1.014 (1.0 is exact) |
| Process CPU | cycles over a busy core's rate at start: a share of one busy core at that clock |
| Runs per case | 2000 |

## Makespan divided by its lower bound (FAIL)

At most 1.25 at P50 and 1.5 at P99.

| Shape | Background load | P50 | P99 | Max | Greedy P50 / P99 | Longest-first P50 / P99 | Makespan | Lower bound | CPU per run | Work per run |
|---|---|---|---|---|---|---|---|---|---|---|
| wide-shallow | none | 1.082 | 1.267 | 2.402 | 1.034 / 1.072 | 1.035 / 1.078 | 10041 µs | 9156 µs | 58195 µs | 54938 µs |
| wide-shallow | two zstd tasks | 1.057 | 1.137 | 1.298 | 1.034 / 1.072 | 1.035 / 1.078 | 9709 µs | 9156 µs | 80801 µs | 54938 µs |
| deep-chain | none | 1.071 | 1.187 | 2.157 | 1.000 / 1.000 | 1.000 / 1.000 | 34023 µs | 31620 µs | 38941 µs | 34444 µs |
| deep-chain | two zstd tasks | 1.092 | 2.695 | 6.223 | 1.000 / 1.000 | 1.000 / 1.000 | 38346 µs | 31620 µs | 110560 µs | 34444 µs |
| fan-in-fan-out | none | 2.595 | 4.370 | 5.443 | 1.049 / 1.106 | 1.000 / 1.015 | 40608 µs | 15402 µs | 122835 µs | 45043 µs |
| fan-in-fan-out | two zstd tasks | 2.589 | 5.202 | 6.349 | 1.049 / 1.106 | 1.000 / 1.015 | 41564 µs | 15402 µs | 217389 µs | 45043 µs |

Greedy and longest-first are schedulers with no overhead that never idle a worker while a node is ready, simulated on the same draws; they differ in which ready node they take. Neither is a bound. CPU per run is the whole process, gaps between runs and any background load included; with no background load, what it exceeds the work by is what the executor spends around the jobs.

- wide-shallow: 192 independent nodes, 64 of them with one dependent (256 nodes).
- deep-chain: a 128-node chain; every fourth link forks a side node that rejoins two links on (160 nodes).
- fan-in-fan-out: 16 rounds of 1 node spreading to 12 (twice the 6 frame-critical workers) and joining to 1 (209 nodes).

## Wake latency (FAIL)

Push to a parked pool until the job starts; under 35 µs at P99. 5000 pushes, 2 ms apart.

| P50 | P99 | Max | Process CPU per second of this phase |
|---|---|---|---|
| 149.2 µs | 242.7 µs | 1139.0 µs | 0.1259 s |

## Timer wake (pass)

From a deadline until the frame-critical task sleeping until it resumes, as the timer root ticks, with the pool otherwise idle. The 60 Hz P99 must be under 1000 µs.

| Period | Deadlines | P50 | P99 | Max | Over 1 ms | Process CPU per second |
|---|---|---|---|---|---|---|
| 2.000 ms | 5000 | 17.1 µs | 368.5 µs | 966.4 µs | 0 | 0.2415 s |
| 16.667 ms | 5000 | 21.7 µs | 648.3 µs | 8596.5 µs | 14 | 0.0364 s |

## Steal (pass)

One successful steal including the split, timed inside the executor on a thief thread taking from a deque another thread filled; under 1 µs at P99. 400000 steals. Each figure includes one pair of clock readings, 72 ns here.

| P50 | P99 | Max | Mean |
|---|---|---|---|
| 100 ns | 700 ns | 359200 ns | 203 ns |

Not a steal time, for reference: with every range forced down to single units, a node of empty units costs 590 worker-ns per entry (split, push, pop or steal, dispatch).

## Stalls

Every wake or timer sample over 1 ms and every graph run over 2 times its lower bound, with the wall-clock time it ended, to match against the system's log of sleeps and wakes (`pmset -g log` on a Mac). Times are UTC.

| Ended (UTC) | Phase | Measured |
|---|---|---|
| 2026-12-08T19:53:51.242461Z | makespan, wide-shallow alone | 21152.2 µs, 2.40 times its lower bound of 8807.0 µs |
| 2026-12-08T19:55:32.136525Z | makespan, deep-chain alone | 79610.8 µs, 2.16 times its lower bound of 36914.0 µs |
| 2026-12-08T19:55:47.310314Z | makespan, deep-chain with two zstd tasks | 93562.1 µs, 2.84 times its lower bound of 32889.2 µs |
| 2026-12-08T19:55:47.479564Z | makespan, deep-chain with two zstd tasks | 167988.1 µs, 5.52 times its lower bound of 30407.0 µs |
| 2026-12-08T19:55:47.579097Z | makespan, deep-chain with two zstd tasks | 98515.1 µs, 3.01 times its lower bound of 32731.1 µs |
| 2026-12-08T19:55:47.924273Z | makespan, deep-chain with two zstd tasks | 76296.0 µs, 2.84 times its lower bound of 26880.6 µs |
| 2026-12-08T19:55:48.050385Z | makespan, deep-chain with two zstd tasks | 124815.9 µs, 4.02 times its lower bound of 31021.9 µs |
| 2026-12-08T19:55:48.166736Z | makespan, deep-chain with two zstd tasks | 115158.3 µs, 4.06 times its lower bound of 28334.3 µs |
| 2026-12-08T19:55:48.354310Z | makespan, deep-chain with two zstd tasks | 186384.5 µs, 5.45 times its lower bound of 34195.8 µs |
| 2026-12-08T19:55:48.747984Z | makespan, deep-chain with two zstd tasks | 97124.7 µs, 2.74 times its lower bound of 35485.4 µs |
| 2026-12-08T19:55:48.931595Z | makespan, deep-chain with two zstd tasks | 182598.8 µs, 6.22 times its lower bound of 29344.7 µs |
| 2026-12-08T19:55:49.059232Z | makespan, deep-chain with two zstd tasks | 126626.9 µs, 3.94 times its lower bound of 32154.9 µs |
| 2026-12-08T19:55:49.848989Z | makespan, deep-chain with two zstd tasks | 107069.9 µs, 3.30 times its lower bound of 32457.9 µs |
| 2026-12-08T19:55:50.405898Z | makespan, deep-chain with two zstd tasks | 126958.2 µs, 3.98 times its lower bound of 31898.2 µs |
| 2026-12-08T19:55:50.550325Z | makespan, deep-chain with two zstd tasks | 142995.6 µs, 4.04 times its lower bound of 35385.7 µs |
| 2026-12-08T19:55:50.669343Z | makespan, deep-chain with two zstd tasks | 117801.1 µs, 4.18 times its lower bound of 28214.4 µs |
| 2026-12-08T19:55:50.772949Z | makespan, deep-chain with two zstd tasks | 102410.2 µs, 3.21 times its lower bound of 31909.5 µs |
| 2026-12-08T19:55:50.945860Z | makespan, deep-chain with two zstd tasks | 88343.6 µs, 3.11 times its lower bound of 28417.0 µs |
| 2026-12-08T19:56:38.176123Z | makespan, deep-chain with two zstd tasks | 124914.4 µs, 3.48 times its lower bound of 35848.9 µs |
| 2026-12-08T19:56:38.278152Z | makespan, deep-chain with two zstd tasks | 100911.5 µs, 3.58 times its lower bound of 28221.1 µs |
| 2026-12-08T19:56:38.448160Z | makespan, deep-chain with two zstd tasks | 168834.0 µs, 4.85 times its lower bound of 34837.8 µs |
| 2026-12-08T19:56:38.541647Z | makespan, deep-chain with two zstd tasks | 92362.4 µs, 2.87 times its lower bound of 32231.3 µs |
| 2026-12-08T19:56:58.715360Z | makespan, fan-in-fan-out alone | 69266.4 µs, 4.63 times its lower bound of 14975.7 µs |
| 2026-12-08T19:56:59.025114Z | makespan, fan-in-fan-out alone | 65097.1 µs, 4.41 times its lower bound of 14747.1 µs |
| 2026-12-08T19:57:00.097839Z | makespan, fan-in-fan-out alone | 63823.1 µs, 4.82 times its lower bound of 13245.2 µs |
| 2026-12-08T19:57:01.298810Z | makespan, fan-in-fan-out alone | 75487.0 µs, 4.55 times its lower bound of 16589.4 µs |
| 2026-12-08T19:57:01.374425Z | makespan, fan-in-fan-out alone | 74478.9 µs, 5.09 times its lower bound of 14639.5 µs |
| 2026-12-08T19:57:08.664613Z | makespan, fan-in-fan-out alone | 73620.7 µs, 4.72 times its lower bound of 15606.3 µs |
| 2026-12-08T19:57:09.237982Z | makespan, fan-in-fan-out alone | 68505.0 µs, 4.59 times its lower bound of 14918.0 µs |
| 2026-12-08T19:57:09.360041Z | makespan, fan-in-fan-out alone | 71008.0 µs, 4.56 times its lower bound of 15568.0 µs |
| 2026-12-08T19:57:10.470266Z | makespan, fan-in-fan-out alone | 67098.9 µs, 4.94 times its lower bound of 13581.1 µs |
| 2026-12-08T19:57:20.328891Z | makespan, fan-in-fan-out alone | 53606.5 µs, 4.51 times its lower bound of 11876.6 µs |
| 2026-12-08T19:57:20.391000Z | makespan, fan-in-fan-out alone | 60926.0 µs, 4.84 times its lower bound of 12579.3 µs |
| 2026-12-08T19:57:47.978282Z | makespan, fan-in-fan-out alone | 76117.7 µs, 4.76 times its lower bound of 16003.2 µs |
| 2026-12-08T19:57:51.281518Z | makespan, fan-in-fan-out alone | 67768.4 µs, 4.82 times its lower bound of 14057.0 µs |
| 2026-12-08T19:57:54.458994Z | makespan, fan-in-fan-out alone | 61245.0 µs, 4.40 times its lower bound of 13924.9 µs |
| 2026-12-08T19:57:59.948161Z | makespan, fan-in-fan-out alone | 67773.3 µs, 4.45 times its lower bound of 15224.8 µs |
| 2026-12-08T19:58:00.073910Z | makespan, fan-in-fan-out alone | 67624.6 µs, 4.43 times its lower bound of 15267.0 µs |
| 2026-12-08T19:58:02.073786Z | makespan, fan-in-fan-out alone | 58802.4 µs, 4.59 times its lower bound of 12819.4 µs |
| 2026-12-08T19:58:16.395085Z | makespan, fan-in-fan-out alone | 67368.3 µs, 4.79 times its lower bound of 14071.9 µs |
| 2026-12-08T19:58:16.851952Z | makespan, fan-in-fan-out alone | 88584.2 µs, 5.32 times its lower bound of 16653.5 µs |
| 2026-12-08T19:58:19.051482Z | makespan, fan-in-fan-out alone | 92664.1 µs, 5.44 times its lower bound of 17024.1 µs |
| 2026-12-08T19:58:21.839276Z | makespan, fan-in-fan-out with two zstd tasks | 80322.4 µs, 5.43 times its lower bound of 14797.3 µs |
| 2026-12-08T19:58:28.549802Z | makespan, fan-in-fan-out with two zstd tasks | 82523.6 µs, 5.38 times its lower bound of 15348.2 µs |
| 2026-12-08T19:58:28.625140Z | makespan, fan-in-fan-out with two zstd tasks | 74159.7 µs, 5.27 times its lower bound of 14070.3 µs |
| 2026-12-08T19:58:35.075491Z | makespan, fan-in-fan-out with two zstd tasks | 77268.8 µs, 5.47 times its lower bound of 14137.5 µs |
| 2026-12-08T19:58:43.154538Z | makespan, fan-in-fan-out with two zstd tasks | 79151.9 µs, 5.33 times its lower bound of 14845.9 µs |
| 2026-12-08T19:58:43.375363Z | makespan, fan-in-fan-out with two zstd tasks | 83011.2 µs, 5.36 times its lower bound of 15493.3 µs |
| 2026-12-08T19:58:52.667661Z | makespan, fan-in-fan-out with two zstd tasks | 83720.7 µs, 5.44 times its lower bound of 15394.2 µs |
| 2026-12-08T19:58:57.833830Z | makespan, fan-in-fan-out with two zstd tasks | 73031.8 µs, 5.39 times its lower bound of 13556.3 µs |
| 2026-12-08T19:58:58.861713Z | makespan, fan-in-fan-out with two zstd tasks | 93898.6 µs, 5.95 times its lower bound of 15768.5 µs |
| 2026-12-08T19:58:59.316991Z | makespan, fan-in-fan-out with two zstd tasks | 68306.3 µs, 5.69 times its lower bound of 12005.1 µs |
| 2026-12-08T19:58:59.415671Z | makespan, fan-in-fan-out with two zstd tasks | 97506.2 µs, 5.91 times its lower bound of 16504.3 µs |
| 2026-12-08T19:58:59.504339Z | makespan, fan-in-fan-out with two zstd tasks | 87513.5 µs, 5.29 times its lower bound of 16535.5 µs |
| 2026-12-08T19:59:01.611244Z | makespan, fan-in-fan-out with two zstd tasks | 81701.0 µs, 5.53 times its lower bound of 14776.5 µs |
| 2026-12-08T19:59:09.337177Z | makespan, fan-in-fan-out with two zstd tasks | 98458.3 µs, 5.71 times its lower bound of 17233.1 µs |
| 2026-12-08T19:59:12.189462Z | makespan, fan-in-fan-out with two zstd tasks | 75220.8 µs, 5.53 times its lower bound of 13602.6 µs |
| 2026-12-08T19:59:15.837140Z | makespan, fan-in-fan-out with two zstd tasks | 73988.9 µs, 5.98 times its lower bound of 12377.6 µs |
| 2026-12-08T19:59:19.772880Z | makespan, fan-in-fan-out with two zstd tasks | 73513.7 µs, 5.53 times its lower bound of 13299.0 µs |
| 2026-12-08T19:59:22.901310Z | makespan, fan-in-fan-out with two zstd tasks | 90347.6 µs, 5.73 times its lower bound of 15780.9 µs |
| 2026-12-08T19:59:23.998444Z | makespan, fan-in-fan-out with two zstd tasks | 80400.2 µs, 5.27 times its lower bound of 15260.3 µs |
| 2026-12-08T19:59:34.723305Z | makespan, fan-in-fan-out with two zstd tasks | 92489.0 µs, 6.35 times its lower bound of 14566.9 µs |
| 2026-12-08T19:59:56.987950Z | wake latency | 1139.0 µs |
| 2026-12-08T20:00:15.430740Z | timer wake every 16.667 ms | 2816.7 µs |
| 2026-12-08T20:00:16.330373Z | timer wake every 16.667 ms | 2427.7 µs |
| 2026-12-08T20:00:34.879800Z | timer wake every 16.667 ms | 1429.1 µs |
| 2026-12-08T20:00:35.563548Z | timer wake every 16.667 ms | 1828.5 µs |
| 2026-12-08T20:00:37.279920Z | timer wake every 16.667 ms | 1494.6 µs |
| 2026-12-08T20:00:45.630949Z | timer wake every 16.667 ms | 2330.8 µs |
| 2026-12-08T20:00:47.232336Z | timer wake every 16.667 ms | 3680.6 µs |
| 2026-12-08T20:00:56.330499Z | timer wake every 16.667 ms | 1635.1 µs |
| 2026-12-08T20:00:58.446635Z | timer wake every 16.667 ms | 1053.8 µs |
| 2026-12-08T20:01:04.716462Z | timer wake every 16.667 ms | 4071.0 µs |
| 2026-12-08T20:01:13.197096Z | timer wake every 16.667 ms | 1177.5 µs |
| 2026-12-08T20:01:16.368347Z | timer wake every 16.667 ms | 5688.1 µs |
| 2026-12-08T20:01:21.671375Z | timer wake every 16.667 ms | 8596.5 µs |
| 2026-12-08T20:01:22.964815Z | timer wake every 16.667 ms | 1739.1 µs |

A phase with more than 20 lists only the 20 furthest over their limit; the JSON lists every one.

- makespan, deep-chain with two zstd tasks: 52 stalls
- makespan, fan-in-fan-out alone: 1633 stalls
- makespan, fan-in-fan-out with two zstd tasks: 1605 stalls
