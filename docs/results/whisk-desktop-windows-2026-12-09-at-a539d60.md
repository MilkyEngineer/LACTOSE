| | |
|---|---|
| Command | `cargo xtask measure --all`, which ran `WHISK_BENCH_MACHINE=desktop-windows cargo bench --locked -p lactose-task --bench whisk`, its files written under the target directory and moved here |
| Profile | bench |
| OS | windows Microsoft Windows [Version 10.0.26200.9974] (x86_64) |
| Processor idle | 87.3% over the run |

# WHISK benchmark, desktop-windows, 2026-12-09

Written by `cargo bench -p lactose-task --bench whisk`. Thresholds are those of
`crates/task/README.md`.

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows, x86_64) |
| Detected topology | 15 performance, 0 efficiency cores |
| Workers | 15 frame-critical, 2 background |
| Commit | `a539d60461a8` |
| Load average | unknown before, unknown after |
| Task role | not applicable |
| Calibration | 0.9545 kernel iterations per ns; serial check 1.001 (1.0 is exact) |
| Process CPU | cycles over a busy core's rate at start: a share of one busy core at that clock |
| Runs per case | 2000 |

## Makespan divided by its lower bound (FAIL)

At most 1.25 at P50 and 1.5 at P99.

| Shape | Background load | P50 | P99 | Max | Greedy P50 / P99 | Longest-first P50 / P99 | Makespan | Lower bound | CPU per run | Work per run |
|---|---|---|---|---|---|---|---|---|---|---|
| wide-shallow | none | 1.291 | 1.509 | 1.697 | 1.126 / 1.205 | 1.135 / 1.216 | 4761 µs | 3663 µs | 62780 µs | 54938 µs |
| wide-shallow | two zstd tasks | 1.339 | 1.547 | 1.727 | 1.126 / 1.205 | 1.135 / 1.216 | 4930 µs | 3663 µs | 75971 µs | 54938 µs |
| deep-chain | none | 1.067 | 1.136 | 1.182 | 1.000 / 1.000 | 1.000 / 1.000 | 33893 µs | 31620 µs | 38847 µs | 34444 µs |
| deep-chain | two zstd tasks | 1.108 | 1.184 | 1.226 | 1.000 / 1.000 | 1.000 / 1.000 | 35040 µs | 31620 µs | 109135 µs | 34444 µs |
| fan-in-fan-out | none | 1.172 | 1.278 | 1.333 | 1.042 / 1.077 | 1.000 / 1.000 | 20720 µs | 17630 µs | 131816 µs | 106918 µs |
| fan-in-fan-out | two zstd tasks | 1.252 | 1.375 | 1.412 | 1.042 / 1.077 | 1.000 / 1.000 | 22132 µs | 17630 µs | 182527 µs | 106918 µs |

Greedy and longest-first are schedulers with no overhead that never idle a worker while a node is ready, simulated on the same draws; they differ in which ready node they take. Neither is a bound. CPU per run is the whole process, gaps between runs and any background load included; with no background load, what it exceeds the work by is what the executor spends around the jobs.

- wide-shallow: 192 independent nodes, 64 of them with one dependent (256 nodes).
- deep-chain: a 128-node chain; every fourth link forks a side node that rejoins two links on (160 nodes).
- fan-in-fan-out: 16 rounds of 1 node spreading to 30 (twice the 15 frame-critical workers) and joining to 1 (497 nodes).

## Wake latency (pass)

Push to a parked pool until the job starts; under 35 µs at P99. 5000 pushes, 2 ms apart.

| P50 | P99 | Max | Process CPU per second of this phase |
|---|---|---|---|
| 7.8 µs | 29.1 µs | 73.6 µs | 0.0320 s |

## Timer wake (pass)

From a deadline until the frame-critical task sleeping until it resumes, as the timer root ticks, with the pool otherwise idle. The 60 Hz P99 must be under 1000 µs.

| Period | Deadlines | P50 | P99 | Max | Over 1 ms | Process CPU per second |
|---|---|---|---|---|---|---|
| 2.000 ms | 5000 | 0.4 µs | 17.9 µs | 573.3 µs | 0 | 0.2414 s |
| 16.667 ms | 5000 | 1.7 µs | 225.9 µs | 1163.0 µs | 1 | 0.0155 s |

## Steal (pass)

One successful steal including the split, timed inside the executor on a thief thread taking from a deque another thread filled; under 1 µs at P99. 400000 steals. Each figure includes one pair of clock readings, 50 ns here.

| P50 | P99 | Max | Mean |
|---|---|---|---|
| 100 ns | 100 ns | 6500 ns | 56 ns |

Not a steal time, for reference: with every range forced down to single units, a node of empty units costs 275 worker-ns per entry (split, push, pop or steal, dispatch).

## Stalls

Every wake or timer sample over 1 ms and every graph run over 2 times its lower bound, with the wall-clock time it ended, to match against the system's log of sleeps and wakes (`pmset -g log` on a Mac). Times are UTC.

| Ended (UTC) | Phase | Measured |
|---|---|---|
| 2026-12-09T04:59:16.296196Z | timer wake every 16.667 ms | 1163.0 µs |
