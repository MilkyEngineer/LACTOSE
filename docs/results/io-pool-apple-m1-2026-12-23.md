# io-pool, apple-m1, 2026-12-23

The client's IO pool of one, two and four threads under `field-500k` streamed on null around a player who joins and crosses sixteen region borders, over a pack in no cache and one in memory, with its threads of their class and of none, and beside a competing read: the frames while regions load and the rest, the time to drawn, each read's wait and its time, and another caller's two requests. Threshold: the three rules of its test's own text, read of two runs an hour apart (docs/verification.md, `Client IO pool size` and `Utility QoS and IO on Apple`; D173).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 4 frame workers, the default executor's |
| Commit | `8baa2098a804` |
| Profile | release |
| Command | `cargo xtask measure io-pool --out target/io-measure-hold1`, which ran `cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=io_pool::the_walks_reads_by_pool_and_class)'` |
| Load average | 2.78 3.87 9.75 before, 1.86 2.63 7.29 after |

## Figures

| Figure | Value |
|---|---|
| `task_role` | TASK_FOREGROUND_APPLICATION (set returned 0, get returned 0), user-interactive priority 47 |
| `pack_bytes` | 28014761 |
| `dwell_frames` | 60 |
| `arm-1.pass-1.read_frame.border.p90_us` | 1894.2 |
| `arm-1.pass-1.read_frame.border.count` | 18 |
| `arm-1.pass-1.read_frame.border.p50_us` | 958.3 |
| `arm-1.pass-1.read_frame.border.max_us` | 2192.7 |
| `arm-1.pass-1.read_frame.join.count` | 1 |
| `arm-1.pass-1.read_frame.join.p50_us` | 1030.0 |
| `arm-1.pass-1.read_frame.join.max_us` | 1030.0 |
| `arm-1.pass-1.load_frame.border.count` | 112 |
| `arm-1.pass-1.load_frame.border.p50_us` | 1956.5 |
| `arm-1.pass-1.load_frame.border.p99_us` | 24878.2 |
| `arm-1.pass-1.load_frame.border.max_us` | 25095.0 |
| `arm-1.pass-1.load_frame.join.count` | 14 |
| `arm-1.pass-1.load_frame.join.p50_us` | 757.1 |
| `arm-1.pass-1.load_frame.join.max_us` | 60737.9 |
| `arm-1.pass-1.quiet_frame.count` | 894 |
| `arm-1.pass-1.quiet_frame.p50_us` | 1879.0 |
| `arm-1.pass-1.quiet_frame.p99_us` | 2384.8 |
| `arm-1.pass-1.quiet_frame.max_us` | 2643.8 |
| `arm-1.pass-1.drawn.join_us` | 217083.5 |
| `arm-1.pass-1.drawn.border.p50_us` | 123578.9 |
| `arm-1.pass-1.drawn.border.max_us` | 125631.6 |
| `arm-1.pass-1.past_the_dwell` | 0 |
| `arm-1.pass-1.read_wait.p50_us` | 443.9 |
| `arm-1.pass-1.read_wait.p99_us` | 5646.3 |
| `arm-1.pass-1.read_wait.max_us` | 6284.9 |
| `arm-1.pass-1.read.p50_us` | 254.8 |
| `arm-1.pass-1.read.p99_us` | 980.2 |
| `arm-1.pass-1.read.max_us` | 1345.1 |
| `arm-1.pass-1.read.mb_per_s` | 393 |
| `arm-1.pass-1.caller.join.read_us` | 6336.8 |
| `arm-1.pass-1.caller.join.replace_us` | 26370.8 |
| `arm-1.pass-1.caller.quiet.read_us` | 80.9 |
| `arm-1.pass-1.caller.quiet.replace_us` | 14729.5 |
| `arm-1.pass-1.load.join.reads` | 48 |
| `arm-1.pass-1.load.join.bytes` | 4982568 |
| `arm-1.pass-1.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-1.pass-1.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-2.pass-1.read_frame.border.p90_us` | 2252.4 |
| `arm-2.pass-1.read_frame.border.count` | 21 |
| `arm-2.pass-1.read_frame.border.p50_us` | 1157.6 |
| `arm-2.pass-1.read_frame.border.max_us` | 2352.2 |
| `arm-2.pass-1.read_frame.join.count` | 1 |
| `arm-2.pass-1.read_frame.join.p50_us` | 1487.1 |
| `arm-2.pass-1.read_frame.join.max_us` | 1487.1 |
| `arm-2.pass-1.load_frame.border.count` | 112 |
| `arm-2.pass-1.load_frame.border.p50_us` | 2133.5 |
| `arm-2.pass-1.load_frame.border.p99_us` | 25212.7 |
| `arm-2.pass-1.load_frame.border.max_us` | 25678.9 |
| `arm-2.pass-1.load_frame.join.count` | 14 |
| `arm-2.pass-1.load_frame.join.p50_us` | 1235.9 |
| `arm-2.pass-1.load_frame.join.max_us` | 67143.8 |
| `arm-2.pass-1.quiet_frame.count` | 894 |
| `arm-2.pass-1.quiet_frame.p50_us` | 1781.7 |
| `arm-2.pass-1.quiet_frame.p99_us` | 2423.3 |
| `arm-2.pass-1.quiet_frame.max_us` | 2605.9 |
| `arm-2.pass-1.drawn.join_us` | 215411.9 |
| `arm-2.pass-1.drawn.border.p50_us` | 122894.4 |
| `arm-2.pass-1.drawn.border.max_us` | 125166.4 |
| `arm-2.pass-1.past_the_dwell` | 0 |
| `arm-2.pass-1.read_wait.p50_us` | 80.2 |
| `arm-2.pass-1.read_wait.p99_us` | 3882.0 |
| `arm-2.pass-1.read_wait.max_us` | 4278.7 |
| `arm-2.pass-1.read.p50_us` | 327.0 |
| `arm-2.pass-1.read.p99_us` | 1198.6 |
| `arm-2.pass-1.read.max_us` | 1428.3 |
| `arm-2.pass-1.read.mb_per_s` | 304 |
| `arm-2.pass-1.caller.join.read_us` | 4136.2 |
| `arm-2.pass-1.caller.join.replace_us` | 18644.0 |
| `arm-2.pass-1.caller.quiet.read_us` | 76.5 |
| `arm-2.pass-1.caller.quiet.replace_us` | 16481.5 |
| `arm-2.pass-1.load.join.reads` | 48 |
| `arm-2.pass-1.load.join.bytes` | 4982568 |
| `arm-2.pass-1.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-2.pass-1.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-3.pass-1.read_frame.border.p90_us` | 2108.7 |
| `arm-3.pass-1.read_frame.border.count` | 21 |
| `arm-3.pass-1.read_frame.border.p50_us` | 1085.6 |
| `arm-3.pass-1.read_frame.border.max_us` | 2209.0 |
| `arm-3.pass-1.read_frame.join.count` | 0 |
| `arm-3.pass-1.load_frame.border.count` | 112 |
| `arm-3.pass-1.load_frame.border.p50_us` | 2077.0 |
| `arm-3.pass-1.load_frame.border.p99_us` | 25067.8 |
| `arm-3.pass-1.load_frame.border.max_us` | 25813.2 |
| `arm-3.pass-1.load_frame.join.count` | 14 |
| `arm-3.pass-1.load_frame.join.p50_us` | 1138.8 |
| `arm-3.pass-1.load_frame.join.max_us` | 68056.3 |
| `arm-3.pass-1.quiet_frame.count` | 894 |
| `arm-3.pass-1.quiet_frame.p50_us` | 1874.0 |
| `arm-3.pass-1.quiet_frame.p99_us` | 2341.6 |
| `arm-3.pass-1.quiet_frame.max_us` | 5821.9 |
| `arm-3.pass-1.drawn.join_us` | 217021.3 |
| `arm-3.pass-1.drawn.border.p50_us` | 123730.5 |
| `arm-3.pass-1.drawn.border.max_us` | 126302.2 |
| `arm-3.pass-1.past_the_dwell` | 0 |
| `arm-3.pass-1.read_wait.p50_us` | 63.8 |
| `arm-3.pass-1.read_wait.p99_us` | 1841.2 |
| `arm-3.pass-1.read_wait.max_us` | 2031.3 |
| `arm-3.pass-1.read.p50_us` | 329.0 |
| `arm-3.pass-1.read.p99_us` | 1118.3 |
| `arm-3.pass-1.read.max_us` | 1351.2 |
| `arm-3.pass-1.read.mb_per_s` | 311 |
| `arm-3.pass-1.caller.join.read_us` | 2025.0 |
| `arm-3.pass-1.caller.join.replace_us` | 17203.5 |
| `arm-3.pass-1.caller.quiet.read_us` | 118.2 |
| `arm-3.pass-1.caller.quiet.replace_us` | 20335.5 |
| `arm-3.pass-1.load.join.reads` | 48 |
| `arm-3.pass-1.load.join.bytes` | 4982568 |
| `arm-3.pass-1.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-3.pass-1.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-4.pass-1.read_frame.border.p90_us` | 2053.3 |
| `arm-4.pass-1.read_frame.border.count` | 23 |
| `arm-4.pass-1.read_frame.border.p50_us` | 1112.3 |
| `arm-4.pass-1.read_frame.border.max_us` | 2131.8 |
| `arm-4.pass-1.read_frame.join.count` | 1 |
| `arm-4.pass-1.read_frame.join.p50_us` | 1023.0 |
| `arm-4.pass-1.read_frame.join.max_us` | 1023.0 |
| `arm-4.pass-1.load_frame.border.count` | 112 |
| `arm-4.pass-1.load_frame.border.p50_us` | 2131.8 |
| `arm-4.pass-1.load_frame.border.p99_us` | 25082.4 |
| `arm-4.pass-1.load_frame.border.max_us` | 25327.9 |
| `arm-4.pass-1.load_frame.join.count` | 14 |
| `arm-4.pass-1.load_frame.join.p50_us` | 887.7 |
| `arm-4.pass-1.load_frame.join.max_us` | 69238.5 |
| `arm-4.pass-1.quiet_frame.count` | 894 |
| `arm-4.pass-1.quiet_frame.p50_us` | 1987.4 |
| `arm-4.pass-1.quiet_frame.p99_us` | 2387.0 |
| `arm-4.pass-1.quiet_frame.max_us` | 2536.7 |
| `arm-4.pass-1.drawn.join_us` | 216948.9 |
| `arm-4.pass-1.drawn.border.p50_us` | 123426.3 |
| `arm-4.pass-1.drawn.border.max_us` | 125288.1 |
| `arm-4.pass-1.past_the_dwell` | 0 |
| `arm-4.pass-1.read_wait.p50_us` | 84.9 |
| `arm-4.pass-1.read_wait.p99_us` | 2126.6 |
| `arm-4.pass-1.read_wait.max_us` | 2363.9 |
| `arm-4.pass-1.read.p50_us` | 46.3 |
| `arm-4.pass-1.read.p99_us` | 252.1 |
| `arm-4.pass-1.read.max_us` | 1064.6 |
| `arm-4.pass-1.read.mb_per_s` | 1730 |
| `arm-4.pass-1.caller.join.read_us` | 1936.8 |
| `arm-4.pass-1.caller.join.replace_us` | 16380.1 |
| `arm-4.pass-1.caller.quiet.read_us` | 152.0 |
| `arm-4.pass-1.caller.quiet.replace_us` | 15460.8 |
| `arm-4.pass-1.load.join.reads` | 48 |
| `arm-4.pass-1.load.join.bytes` | 4982568 |
| `arm-4.pass-1.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-4.pass-1.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-5.pass-1.read_frame.border.p90_us` | 1987.6 |
| `arm-5.pass-1.read_frame.border.count` | 19 |
| `arm-5.pass-1.read_frame.border.p50_us` | 1255.8 |
| `arm-5.pass-1.read_frame.border.max_us` | 2258.4 |
| `arm-5.pass-1.read_frame.join.count` | 1 |
| `arm-5.pass-1.read_frame.join.p50_us` | 1402.7 |
| `arm-5.pass-1.read_frame.join.max_us` | 1402.7 |
| `arm-5.pass-1.load_frame.border.count` | 112 |
| `arm-5.pass-1.load_frame.border.p50_us` | 2102.1 |
| `arm-5.pass-1.load_frame.border.p99_us` | 24952.0 |
| `arm-5.pass-1.load_frame.border.max_us` | 25820.5 |
| `arm-5.pass-1.load_frame.join.count` | 14 |
| `arm-5.pass-1.load_frame.join.p50_us` | 1239.5 |
| `arm-5.pass-1.load_frame.join.max_us` | 69818.6 |
| `arm-5.pass-1.quiet_frame.count` | 894 |
| `arm-5.pass-1.quiet_frame.p50_us` | 1855.8 |
| `arm-5.pass-1.quiet_frame.p99_us` | 2308.0 |
| `arm-5.pass-1.quiet_frame.max_us` | 2416.6 |
| `arm-5.pass-1.drawn.join_us` | 217008.4 |
| `arm-5.pass-1.drawn.border.p50_us` | 123392.4 |
| `arm-5.pass-1.drawn.border.max_us` | 126392.9 |
| `arm-5.pass-1.past_the_dwell` | 0 |
| `arm-5.pass-1.read_wait.p50_us` | 43.7 |
| `arm-5.pass-1.read_wait.p99_us` | 559.0 |
| `arm-5.pass-1.read_wait.max_us` | 718.2 |
| `arm-5.pass-1.read.p50_us` | 52.0 |
| `arm-5.pass-1.read.p99_us` | 280.2 |
| `arm-5.pass-1.read.max_us` | 317.5 |
| `arm-5.pass-1.read.mb_per_s` | 1682 |
| `arm-5.pass-1.caller.join.read_us` | 501.5 |
| `arm-5.pass-1.caller.join.replace_us` | 15799.0 |
| `arm-5.pass-1.caller.quiet.read_us` | 58.7 |
| `arm-5.pass-1.caller.quiet.replace_us` | 15978.4 |
| `arm-5.pass-1.load.join.reads` | 48 |
| `arm-5.pass-1.load.join.bytes` | 4982568 |
| `arm-5.pass-1.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-5.pass-1.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-6.pass-1.read_frame.border.p90_us` | 2125.1 |
| `arm-6.pass-1.read_frame.border.count` | 19 |
| `arm-6.pass-1.read_frame.border.p50_us` | 1071.4 |
| `arm-6.pass-1.read_frame.border.max_us` | 2219.2 |
| `arm-6.pass-1.read_frame.join.count` | 1 |
| `arm-6.pass-1.read_frame.join.p50_us` | 1534.5 |
| `arm-6.pass-1.read_frame.join.max_us` | 1534.5 |
| `arm-6.pass-1.load_frame.border.count` | 112 |
| `arm-6.pass-1.load_frame.border.p50_us` | 2168.5 |
| `arm-6.pass-1.load_frame.border.p99_us` | 24843.5 |
| `arm-6.pass-1.load_frame.border.max_us` | 27538.0 |
| `arm-6.pass-1.load_frame.join.count` | 14 |
| `arm-6.pass-1.load_frame.join.p50_us` | 1205.7 |
| `arm-6.pass-1.load_frame.join.max_us` | 69487.8 |
| `arm-6.pass-1.quiet_frame.count` | 894 |
| `arm-6.pass-1.quiet_frame.p50_us` | 1889.7 |
| `arm-6.pass-1.quiet_frame.p99_us` | 2292.5 |
| `arm-6.pass-1.quiet_frame.max_us` | 2499.5 |
| `arm-6.pass-1.drawn.join_us` | 217050.1 |
| `arm-6.pass-1.drawn.border.p50_us` | 123648.0 |
| `arm-6.pass-1.drawn.border.max_us` | 127143.4 |
| `arm-6.pass-1.past_the_dwell` | 0 |
| `arm-6.pass-1.read_wait.p50_us` | 55.3 |
| `arm-6.pass-1.read_wait.p99_us` | 655.2 |
| `arm-6.pass-1.read_wait.max_us` | 1070.7 |
| `arm-6.pass-1.read.p50_us` | 58.7 |
| `arm-6.pass-1.read.p99_us` | 355.0 |
| `arm-6.pass-1.read.max_us` | 546.0 |
| `arm-6.pass-1.read.mb_per_s` | 1557 |
| `arm-6.pass-1.caller.join.read_us` | 732.2 |
| `arm-6.pass-1.caller.join.replace_us` | 15662.7 |
| `arm-6.pass-1.caller.quiet.read_us` | 124.3 |
| `arm-6.pass-1.caller.quiet.replace_us` | 19322.9 |
| `arm-6.pass-1.load.join.reads` | 48 |
| `arm-6.pass-1.load.join.bytes` | 4982568 |
| `arm-6.pass-1.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-6.pass-1.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-7.pass-1.read_frame.border.p90_us` | 2065.3 |
| `arm-7.pass-1.read_frame.border.count` | 19 |
| `arm-7.pass-1.read_frame.border.p50_us` | 1213.6 |
| `arm-7.pass-1.read_frame.border.max_us` | 2115.3 |
| `arm-7.pass-1.read_frame.join.count` | 0 |
| `arm-7.pass-1.load_frame.border.count` | 112 |
| `arm-7.pass-1.load_frame.border.p50_us` | 2115.3 |
| `arm-7.pass-1.load_frame.border.p99_us` | 25292.7 |
| `arm-7.pass-1.load_frame.border.max_us` | 25740.2 |
| `arm-7.pass-1.load_frame.join.count` | 14 |
| `arm-7.pass-1.load_frame.join.p50_us` | 943.0 |
| `arm-7.pass-1.load_frame.join.max_us` | 68181.2 |
| `arm-7.pass-1.quiet_frame.count` | 894 |
| `arm-7.pass-1.quiet_frame.p50_us` | 1812.1 |
| `arm-7.pass-1.quiet_frame.p99_us` | 2357.9 |
| `arm-7.pass-1.quiet_frame.max_us` | 7990.1 |
| `arm-7.pass-1.drawn.join_us` | 215789.0 |
| `arm-7.pass-1.drawn.border.p50_us` | 123148.0 |
| `arm-7.pass-1.drawn.border.max_us` | 125234.8 |
| `arm-7.pass-1.past_the_dwell` | 0 |
| `arm-7.pass-1.read_wait.p50_us` | 16.5 |
| `arm-7.pass-1.read_wait.p99_us` | 1637.5 |
| `arm-7.pass-1.read_wait.max_us` | 1729.0 |
| `arm-7.pass-1.read.p50_us` | 321.0 |
| `arm-7.pass-1.read.p99_us` | 1298.8 |
| `arm-7.pass-1.read.max_us` | 1329.6 |
| `arm-7.pass-1.read.mb_per_s` | 283 |
| `arm-7.pass-1.caller.join.read_us` | 1285.4 |
| `arm-7.pass-1.caller.join.replace_us` | 17866.8 |
| `arm-7.pass-1.caller.quiet.read_us` | 102.8 |
| `arm-7.pass-1.caller.quiet.replace_us` | 19468.1 |
| `arm-7.pass-1.load.join.reads` | 48 |
| `arm-7.pass-1.load.join.bytes` | 4982568 |
| `arm-7.pass-1.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-7.pass-1.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-8.pass-1.read_frame.border.p90_us` | 565.9 |
| `arm-8.pass-1.read_frame.border.count` | 16 |
| `arm-8.pass-1.read_frame.border.p50_us` | 463.0 |
| `arm-8.pass-1.read_frame.border.max_us` | 596.2 |
| `arm-8.pass-1.read_frame.join.count` | 0 |
| `arm-8.pass-1.load_frame.border.count` | 112 |
| `arm-8.pass-1.load_frame.border.p50_us` | 911.5 |
| `arm-8.pass-1.load_frame.border.p99_us` | 9748.0 |
| `arm-8.pass-1.load_frame.border.max_us` | 10045.7 |
| `arm-8.pass-1.load_frame.join.count` | 14 |
| `arm-8.pass-1.load_frame.join.p50_us` | 561.0 |
| `arm-8.pass-1.load_frame.join.max_us` | 35872.2 |
| `arm-8.pass-1.quiet_frame.count` | 894 |
| `arm-8.pass-1.quiet_frame.p50_us` | 413.4 |
| `arm-8.pass-1.quiet_frame.p99_us` | 626.8 |
| `arm-8.pass-1.quiet_frame.max_us` | 844.0 |
| `arm-8.pass-1.drawn.join_us` | 218730.5 |
| `arm-8.pass-1.drawn.border.p50_us` | 116561.2 |
| `arm-8.pass-1.drawn.border.max_us` | 117993.8 |
| `arm-8.pass-1.past_the_dwell` | 0 |
| `arm-8.pass-1.read_wait.p50_us` | 46.2 |
| `arm-8.pass-1.read_wait.p99_us` | 2510.1 |
| `arm-8.pass-1.read_wait.max_us` | 2645.1 |
| `arm-8.pass-1.read.p50_us` | 258.6 |
| `arm-8.pass-1.read.p99_us` | 765.2 |
| `arm-8.pass-1.read.max_us` | 870.2 |
| `arm-8.pass-1.read.mb_per_s` | 401 |
| `arm-8.pass-1.caller.join.read_us` | 2681.0 |
| `arm-8.pass-1.caller.join.replace_us` | 20362.0 |
| `arm-8.pass-1.caller.quiet.read_us` | 25.9 |
| `arm-8.pass-1.caller.quiet.replace_us` | 20404.5 |
| `arm-8.pass-1.competitor_mb` | 20646 |
| `arm-8.pass-1.load.join.reads` | 48 |
| `arm-8.pass-1.load.join.bytes` | 4982568 |
| `arm-8.pass-1.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-8.pass-1.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-9.pass-1.read_frame.border.p90_us` | 590.3 |
| `arm-9.pass-1.read_frame.border.count` | 15 |
| `arm-9.pass-1.read_frame.border.p50_us` | 458.5 |
| `arm-9.pass-1.read_frame.border.max_us` | 666.6 |
| `arm-9.pass-1.read_frame.join.count` | 0 |
| `arm-9.pass-1.load_frame.border.count` | 112 |
| `arm-9.pass-1.load_frame.border.p50_us` | 884.5 |
| `arm-9.pass-1.load_frame.border.p99_us` | 9672.1 |
| `arm-9.pass-1.load_frame.border.max_us` | 10034.8 |
| `arm-9.pass-1.load_frame.join.count` | 14 |
| `arm-9.pass-1.load_frame.join.p50_us` | 520.5 |
| `arm-9.pass-1.load_frame.join.max_us` | 36076.9 |
| `arm-9.pass-1.quiet_frame.count` | 894 |
| `arm-9.pass-1.quiet_frame.p50_us` | 406.8 |
| `arm-9.pass-1.quiet_frame.p99_us` | 662.8 |
| `arm-9.pass-1.quiet_frame.max_us` | 831.4 |
| `arm-9.pass-1.drawn.join_us` | 218555.3 |
| `arm-9.pass-1.drawn.border.p50_us` | 116466.1 |
| `arm-9.pass-1.drawn.border.max_us` | 118209.9 |
| `arm-9.pass-1.past_the_dwell` | 0 |
| `arm-9.pass-1.read_wait.p50_us` | 8.8 |
| `arm-9.pass-1.read_wait.p99_us` | 1456.8 |
| `arm-9.pass-1.read_wait.max_us` | 1685.2 |
| `arm-9.pass-1.read.p50_us` | 249.8 |
| `arm-9.pass-1.read.p99_us` | 680.8 |
| `arm-9.pass-1.read.max_us` | 711.8 |
| `arm-9.pass-1.read.mb_per_s` | 413 |
| `arm-9.pass-1.caller.join.read_us` | 1671.7 |
| `arm-9.pass-1.caller.join.replace_us` | 20100.0 |
| `arm-9.pass-1.caller.quiet.read_us` | 26.3 |
| `arm-9.pass-1.caller.quiet.replace_us` | 14461.0 |
| `arm-9.pass-1.competitor_mb` | 20842 |
| `arm-9.pass-1.load.join.reads` | 48 |
| `arm-9.pass-1.load.join.bytes` | 4982568 |
| `arm-9.pass-1.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-9.pass-1.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-9.pass-2.read_frame.border.p90_us` | 657.2 |
| `arm-9.pass-2.read_frame.border.count` | 16 |
| `arm-9.pass-2.read_frame.border.p50_us` | 452.7 |
| `arm-9.pass-2.read_frame.border.max_us` | 689.2 |
| `arm-9.pass-2.read_frame.join.count` | 1 |
| `arm-9.pass-2.read_frame.join.p50_us` | 508.1 |
| `arm-9.pass-2.read_frame.join.max_us` | 508.1 |
| `arm-9.pass-2.load_frame.border.count` | 112 |
| `arm-9.pass-2.load_frame.border.p50_us` | 897.9 |
| `arm-9.pass-2.load_frame.border.p99_us` | 9527.0 |
| `arm-9.pass-2.load_frame.border.max_us` | 9738.9 |
| `arm-9.pass-2.load_frame.join.count` | 14 |
| `arm-9.pass-2.load_frame.join.p50_us` | 559.3 |
| `arm-9.pass-2.load_frame.join.max_us` | 35872.9 |
| `arm-9.pass-2.quiet_frame.count` | 894 |
| `arm-9.pass-2.quiet_frame.p50_us` | 411.2 |
| `arm-9.pass-2.quiet_frame.p99_us` | 670.3 |
| `arm-9.pass-2.quiet_frame.max_us` | 843.1 |
| `arm-9.pass-2.drawn.join_us` | 215300.7 |
| `arm-9.pass-2.drawn.border.p50_us` | 116485.7 |
| `arm-9.pass-2.drawn.border.max_us` | 118725.2 |
| `arm-9.pass-2.past_the_dwell` | 0 |
| `arm-9.pass-2.read_wait.p50_us` | 7.5 |
| `arm-9.pass-2.read_wait.p99_us` | 2151.0 |
| `arm-9.pass-2.read_wait.max_us` | 2289.8 |
| `arm-9.pass-2.read.p50_us` | 199.6 |
| `arm-9.pass-2.read.p99_us` | 626.8 |
| `arm-9.pass-2.read.max_us` | 672.8 |
| `arm-9.pass-2.read.mb_per_s` | 452 |
| `arm-9.pass-2.caller.join.read_us` | 2565.8 |
| `arm-9.pass-2.caller.join.replace_us` | 18676.8 |
| `arm-9.pass-2.caller.quiet.read_us` | 24.7 |
| `arm-9.pass-2.caller.quiet.replace_us` | 22091.8 |
| `arm-9.pass-2.competitor_mb` | 20786 |
| `arm-9.pass-2.load.join.reads` | 48 |
| `arm-9.pass-2.load.join.bytes` | 4982568 |
| `arm-9.pass-2.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-9.pass-2.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-8.pass-2.read_frame.border.p90_us` | 614.1 |
| `arm-8.pass-2.read_frame.border.count` | 14 |
| `arm-8.pass-2.read_frame.border.p50_us` | 483.4 |
| `arm-8.pass-2.read_frame.border.max_us` | 754.7 |
| `arm-8.pass-2.read_frame.join.count` | 0 |
| `arm-8.pass-2.load_frame.border.count` | 112 |
| `arm-8.pass-2.load_frame.border.p50_us` | 927.2 |
| `arm-8.pass-2.load_frame.border.p99_us` | 9687.6 |
| `arm-8.pass-2.load_frame.border.max_us` | 9703.0 |
| `arm-8.pass-2.load_frame.join.count` | 14 |
| `arm-8.pass-2.load_frame.join.p50_us` | 540.4 |
| `arm-8.pass-2.load_frame.join.max_us` | 36081.3 |
| `arm-8.pass-2.quiet_frame.count` | 894 |
| `arm-8.pass-2.quiet_frame.p50_us` | 420.8 |
| `arm-8.pass-2.quiet_frame.p99_us` | 723.4 |
| `arm-8.pass-2.quiet_frame.max_us` | 800.4 |
| `arm-8.pass-2.drawn.join_us` | 217059.5 |
| `arm-8.pass-2.drawn.border.p50_us` | 116451.8 |
| `arm-8.pass-2.drawn.border.max_us` | 118160.2 |
| `arm-8.pass-2.past_the_dwell` | 0 |
| `arm-8.pass-2.read_wait.p50_us` | 39.8 |
| `arm-8.pass-2.read_wait.p99_us` | 1492.5 |
| `arm-8.pass-2.read_wait.max_us` | 1584.5 |
| `arm-8.pass-2.read.p50_us` | 198.1 |
| `arm-8.pass-2.read.p99_us` | 729.2 |
| `arm-8.pass-2.read.max_us` | 864.7 |
| `arm-8.pass-2.read.mb_per_s` | 438 |
| `arm-8.pass-2.caller.join.read_us` | 1810.8 |
| `arm-8.pass-2.caller.join.replace_us` | 20833.3 |
| `arm-8.pass-2.caller.quiet.read_us` | 35.3 |
| `arm-8.pass-2.caller.quiet.replace_us` | 16794.9 |
| `arm-8.pass-2.competitor_mb` | 19890 |
| `arm-8.pass-2.load.join.reads` | 48 |
| `arm-8.pass-2.load.join.bytes` | 4982568 |
| `arm-8.pass-2.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-8.pass-2.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-7.pass-2.read_frame.border.p90_us` | 1778.8 |
| `arm-7.pass-2.read_frame.border.count` | 22 |
| `arm-7.pass-2.read_frame.border.p50_us` | 911.5 |
| `arm-7.pass-2.read_frame.border.max_us` | 2147.3 |
| `arm-7.pass-2.read_frame.join.count` | 0 |
| `arm-7.pass-2.load_frame.border.count` | 112 |
| `arm-7.pass-2.load_frame.border.p50_us` | 1994.1 |
| `arm-7.pass-2.load_frame.border.p99_us` | 25895.4 |
| `arm-7.pass-2.load_frame.border.max_us` | 26183.1 |
| `arm-7.pass-2.load_frame.join.count` | 14 |
| `arm-7.pass-2.load_frame.join.p50_us` | 628.1 |
| `arm-7.pass-2.load_frame.join.max_us` | 39465.4 |
| `arm-7.pass-2.quiet_frame.count` | 894 |
| `arm-7.pass-2.quiet_frame.p50_us` | 1514.8 |
| `arm-7.pass-2.quiet_frame.p99_us` | 2352.0 |
| `arm-7.pass-2.quiet_frame.max_us` | 2685.7 |
| `arm-7.pass-2.drawn.join_us` | 217185.2 |
| `arm-7.pass-2.drawn.border.p50_us` | 123809.5 |
| `arm-7.pass-2.drawn.border.max_us` | 126439.6 |
| `arm-7.pass-2.past_the_dwell` | 0 |
| `arm-7.pass-2.read_wait.p50_us` | 17.0 |
| `arm-7.pass-2.read_wait.p99_us` | 1208.0 |
| `arm-7.pass-2.read_wait.max_us` | 1602.8 |
| `arm-7.pass-2.read.p50_us` | 264.9 |
| `arm-7.pass-2.read.p99_us` | 1236.7 |
| `arm-7.pass-2.read.max_us` | 1568.2 |
| `arm-7.pass-2.read.mb_per_s` | 351 |
| `arm-7.pass-2.caller.join.read_us` | 1438.0 |
| `arm-7.pass-2.caller.join.replace_us` | 16413.4 |
| `arm-7.pass-2.caller.quiet.read_us` | 96.1 |
| `arm-7.pass-2.caller.quiet.replace_us` | 25780.5 |
| `arm-7.pass-2.load.join.reads` | 48 |
| `arm-7.pass-2.load.join.bytes` | 4982568 |
| `arm-7.pass-2.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-7.pass-2.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-6.pass-2.read_frame.border.p90_us` | 1604.9 |
| `arm-6.pass-2.read_frame.border.count` | 20 |
| `arm-6.pass-2.read_frame.border.p50_us` | 993.6 |
| `arm-6.pass-2.read_frame.border.max_us` | 1850.3 |
| `arm-6.pass-2.read_frame.join.count` | 0 |
| `arm-6.pass-2.load_frame.border.count` | 112 |
| `arm-6.pass-2.load_frame.border.p50_us` | 1949.2 |
| `arm-6.pass-2.load_frame.border.p99_us` | 25883.9 |
| `arm-6.pass-2.load_frame.border.max_us` | 26058.2 |
| `arm-6.pass-2.load_frame.join.count` | 14 |
| `arm-6.pass-2.load_frame.join.p50_us` | 983.0 |
| `arm-6.pass-2.load_frame.join.max_us` | 70133.6 |
| `arm-6.pass-2.quiet_frame.count` | 894 |
| `arm-6.pass-2.quiet_frame.p50_us` | 1619.4 |
| `arm-6.pass-2.quiet_frame.p99_us` | 2173.6 |
| `arm-6.pass-2.quiet_frame.max_us` | 2333.8 |
| `arm-6.pass-2.drawn.join_us` | 217056.0 |
| `arm-6.pass-2.drawn.border.p50_us` | 125501.3 |
| `arm-6.pass-2.drawn.border.max_us` | 126558.3 |
| `arm-6.pass-2.past_the_dwell` | 0 |
| `arm-6.pass-2.read_wait.p50_us` | 38.0 |
| `arm-6.pass-2.read_wait.p99_us` | 474.5 |
| `arm-6.pass-2.read_wait.max_us` | 997.3 |
| `arm-6.pass-2.read.p50_us` | 55.1 |
| `arm-6.pass-2.read.p99_us` | 158.5 |
| `arm-6.pass-2.read.max_us` | 745.3 |
| `arm-6.pass-2.read.mb_per_s` | 1725 |
| `arm-6.pass-2.caller.join.read_us` | 615.3 |
| `arm-6.pass-2.caller.join.replace_us` | 23217.2 |
| `arm-6.pass-2.caller.quiet.read_us` | 139.4 |
| `arm-6.pass-2.caller.quiet.replace_us` | 17980.2 |
| `arm-6.pass-2.load.join.reads` | 48 |
| `arm-6.pass-2.load.join.bytes` | 4982568 |
| `arm-6.pass-2.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-6.pass-2.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-5.pass-2.read_frame.border.p90_us` | 1684.4 |
| `arm-5.pass-2.read_frame.border.count` | 20 |
| `arm-5.pass-2.read_frame.border.p50_us` | 1111.1 |
| `arm-5.pass-2.read_frame.border.max_us` | 1930.8 |
| `arm-5.pass-2.read_frame.join.count` | 0 |
| `arm-5.pass-2.load_frame.border.count` | 112 |
| `arm-5.pass-2.load_frame.border.p50_us` | 1940.2 |
| `arm-5.pass-2.load_frame.border.p99_us` | 25620.4 |
| `arm-5.pass-2.load_frame.border.max_us` | 25669.8 |
| `arm-5.pass-2.load_frame.join.count` | 14 |
| `arm-5.pass-2.load_frame.join.p50_us` | 700.4 |
| `arm-5.pass-2.load_frame.join.max_us` | 69792.7 |
| `arm-5.pass-2.quiet_frame.count` | 894 |
| `arm-5.pass-2.quiet_frame.p50_us` | 1606.2 |
| `arm-5.pass-2.quiet_frame.p99_us` | 2242.8 |
| `arm-5.pass-2.quiet_frame.max_us` | 2362.1 |
| `arm-5.pass-2.drawn.join_us` | 218321.9 |
| `arm-5.pass-2.drawn.border.p50_us` | 124465.8 |
| `arm-5.pass-2.drawn.border.max_us` | 127038.8 |
| `arm-5.pass-2.past_the_dwell` | 0 |
| `arm-5.pass-2.read_wait.p50_us` | 38.3 |
| `arm-5.pass-2.read_wait.p99_us` | 491.6 |
| `arm-5.pass-2.read_wait.max_us` | 563.8 |
| `arm-5.pass-2.read.p50_us` | 50.4 |
| `arm-5.pass-2.read.p99_us` | 174.0 |
| `arm-5.pass-2.read.max_us` | 558.2 |
| `arm-5.pass-2.read.mb_per_s` | 1829 |
| `arm-5.pass-2.caller.join.read_us` | 910.6 |
| `arm-5.pass-2.caller.join.replace_us` | 14356.8 |
| `arm-5.pass-2.caller.quiet.read_us` | 123.5 |
| `arm-5.pass-2.caller.quiet.replace_us` | 17933.9 |
| `arm-5.pass-2.load.join.reads` | 48 |
| `arm-5.pass-2.load.join.bytes` | 4982568 |
| `arm-5.pass-2.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-5.pass-2.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-4.pass-2.read_frame.border.p90_us` | 1758.5 |
| `arm-4.pass-2.read_frame.border.count` | 19 |
| `arm-4.pass-2.read_frame.border.p50_us` | 1115.8 |
| `arm-4.pass-2.read_frame.border.max_us` | 1834.5 |
| `arm-4.pass-2.read_frame.join.count` | 1 |
| `arm-4.pass-2.read_frame.join.p50_us` | 1441.1 |
| `arm-4.pass-2.read_frame.join.max_us` | 1441.1 |
| `arm-4.pass-2.load_frame.border.count` | 112 |
| `arm-4.pass-2.load_frame.border.p50_us` | 2103.1 |
| `arm-4.pass-2.load_frame.border.p99_us` | 26093.8 |
| `arm-4.pass-2.load_frame.border.max_us` | 27004.0 |
| `arm-4.pass-2.load_frame.join.count` | 14 |
| `arm-4.pass-2.load_frame.join.p50_us` | 754.2 |
| `arm-4.pass-2.load_frame.join.max_us` | 68822.8 |
| `arm-4.pass-2.quiet_frame.count` | 894 |
| `arm-4.pass-2.quiet_frame.p50_us` | 1545.8 |
| `arm-4.pass-2.quiet_frame.p99_us` | 2062.4 |
| `arm-4.pass-2.quiet_frame.max_us` | 2367.4 |
| `arm-4.pass-2.drawn.join_us` | 216275.4 |
| `arm-4.pass-2.drawn.border.p50_us` | 124380.5 |
| `arm-4.pass-2.drawn.border.max_us` | 127355.9 |
| `arm-4.pass-2.past_the_dwell` | 0 |
| `arm-4.pass-2.read_wait.p50_us` | 65.1 |
| `arm-4.pass-2.read_wait.p99_us` | 1253.6 |
| `arm-4.pass-2.read_wait.max_us` | 1372.4 |
| `arm-4.pass-2.read.p50_us` | 45.3 |
| `arm-4.pass-2.read.p99_us` | 172.9 |
| `arm-4.pass-2.read.max_us` | 254.3 |
| `arm-4.pass-2.read.mb_per_s` | 1961 |
| `arm-4.pass-2.caller.join.read_us` | 1420.2 |
| `arm-4.pass-2.caller.join.replace_us` | 14515.0 |
| `arm-4.pass-2.caller.quiet.read_us` | 132.4 |
| `arm-4.pass-2.caller.quiet.replace_us` | 19239.1 |
| `arm-4.pass-2.load.join.reads` | 48 |
| `arm-4.pass-2.load.join.bytes` | 4982568 |
| `arm-4.pass-2.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-4.pass-2.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-3.pass-2.read_frame.border.p90_us` | 1407.0 |
| `arm-3.pass-2.read_frame.border.count` | 17 |
| `arm-3.pass-2.read_frame.border.p50_us` | 1011.0 |
| `arm-3.pass-2.read_frame.border.max_us` | 1774.4 |
| `arm-3.pass-2.read_frame.join.count` | 1 |
| `arm-3.pass-2.read_frame.join.p50_us` | 1220.8 |
| `arm-3.pass-2.read_frame.join.max_us` | 1220.8 |
| `arm-3.pass-2.load_frame.border.count` | 112 |
| `arm-3.pass-2.load_frame.border.p50_us` | 2194.8 |
| `arm-3.pass-2.load_frame.border.p99_us` | 25848.3 |
| `arm-3.pass-2.load_frame.border.max_us` | 26550.8 |
| `arm-3.pass-2.load_frame.join.count` | 14 |
| `arm-3.pass-2.load_frame.join.p50_us` | 1220.8 |
| `arm-3.pass-2.load_frame.join.max_us` | 69565.8 |
| `arm-3.pass-2.quiet_frame.count` | 894 |
| `arm-3.pass-2.quiet_frame.p50_us` | 1542.8 |
| `arm-3.pass-2.quiet_frame.p99_us` | 2153.9 |
| `arm-3.pass-2.quiet_frame.max_us` | 2307.4 |
| `arm-3.pass-2.drawn.join_us` | 217081.1 |
| `arm-3.pass-2.drawn.border.p50_us` | 124143.7 |
| `arm-3.pass-2.drawn.border.max_us` | 127456.7 |
| `arm-3.pass-2.past_the_dwell` | 0 |
| `arm-3.pass-2.read_wait.p50_us` | 45.7 |
| `arm-3.pass-2.read_wait.p99_us` | 2477.8 |
| `arm-3.pass-2.read_wait.max_us` | 2584.5 |
| `arm-3.pass-2.read.p50_us` | 370.8 |
| `arm-3.pass-2.read.p99_us` | 1282.7 |
| `arm-3.pass-2.read.max_us` | 1363.9 |
| `arm-3.pass-2.read.mb_per_s` | 255 |
| `arm-3.pass-2.caller.join.read_us` | 2507.6 |
| `arm-3.pass-2.caller.join.replace_us` | 19049.6 |
| `arm-3.pass-2.caller.quiet.read_us` | 153.6 |
| `arm-3.pass-2.caller.quiet.replace_us` | 17391.5 |
| `arm-3.pass-2.load.join.reads` | 48 |
| `arm-3.pass-2.load.join.bytes` | 4982568 |
| `arm-3.pass-2.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-3.pass-2.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-2.pass-2.read_frame.border.p90_us` | 1581.3 |
| `arm-2.pass-2.read_frame.border.count` | 20 |
| `arm-2.pass-2.read_frame.border.p50_us` | 1074.5 |
| `arm-2.pass-2.read_frame.border.max_us` | 2266.0 |
| `arm-2.pass-2.read_frame.join.count` | 0 |
| `arm-2.pass-2.load_frame.border.count` | 112 |
| `arm-2.pass-2.load_frame.border.p50_us` | 2237.5 |
| `arm-2.pass-2.load_frame.border.p99_us` | 25158.2 |
| `arm-2.pass-2.load_frame.border.max_us` | 25939.9 |
| `arm-2.pass-2.load_frame.join.count` | 14 |
| `arm-2.pass-2.load_frame.join.p50_us` | 962.8 |
| `arm-2.pass-2.load_frame.join.max_us` | 68457.2 |
| `arm-2.pass-2.quiet_frame.count` | 894 |
| `arm-2.pass-2.quiet_frame.p50_us` | 1508.0 |
| `arm-2.pass-2.quiet_frame.p99_us` | 2212.0 |
| `arm-2.pass-2.quiet_frame.max_us` | 2403.8 |
| `arm-2.pass-2.drawn.join_us` | 217159.0 |
| `arm-2.pass-2.drawn.border.p50_us` | 123587.8 |
| `arm-2.pass-2.drawn.border.max_us` | 126026.0 |
| `arm-2.pass-2.past_the_dwell` | 0 |
| `arm-2.pass-2.read_wait.p50_us` | 95.9 |
| `arm-2.pass-2.read_wait.p99_us` | 3624.4 |
| `arm-2.pass-2.read_wait.max_us` | 3947.9 |
| `arm-2.pass-2.read.p50_us` | 324.6 |
| `arm-2.pass-2.read.p99_us` | 1259.1 |
| `arm-2.pass-2.read.max_us` | 1379.4 |
| `arm-2.pass-2.read.mb_per_s` | 297 |
| `arm-2.pass-2.caller.join.read_us` | 4015.6 |
| `arm-2.pass-2.caller.join.replace_us` | 20832.3 |
| `arm-2.pass-2.caller.quiet.read_us` | 111.5 |
| `arm-2.pass-2.caller.quiet.replace_us` | 19311.3 |
| `arm-2.pass-2.load.join.reads` | 48 |
| `arm-2.pass-2.load.join.bytes` | 4982568 |
| `arm-2.pass-2.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-2.pass-2.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-1.pass-2.read_frame.border.p90_us` | 1595.6 |
| `arm-1.pass-2.read_frame.border.count` | 19 |
| `arm-1.pass-2.read_frame.border.p50_us` | 1118.3 |
| `arm-1.pass-2.read_frame.border.max_us` | 1790.7 |
| `arm-1.pass-2.read_frame.join.count` | 1 |
| `arm-1.pass-2.read_frame.join.p50_us` | 1200.0 |
| `arm-1.pass-2.read_frame.join.max_us` | 1200.0 |
| `arm-1.pass-2.load_frame.border.count` | 112 |
| `arm-1.pass-2.load_frame.border.p50_us` | 2120.9 |
| `arm-1.pass-2.load_frame.border.p99_us` | 25488.4 |
| `arm-1.pass-2.load_frame.border.max_us` | 26404.7 |
| `arm-1.pass-2.load_frame.join.count` | 14 |
| `arm-1.pass-2.load_frame.join.p50_us` | 953.9 |
| `arm-1.pass-2.load_frame.join.max_us` | 67442.7 |
| `arm-1.pass-2.quiet_frame.count` | 894 |
| `arm-1.pass-2.quiet_frame.p50_us` | 1560.4 |
| `arm-1.pass-2.quiet_frame.p99_us` | 2577.0 |
| `arm-1.pass-2.quiet_frame.max_us` | 2788.7 |
| `arm-1.pass-2.drawn.join_us` | 215590.9 |
| `arm-1.pass-2.drawn.border.p50_us` | 124373.6 |
| `arm-1.pass-2.drawn.border.max_us` | 126152.7 |
| `arm-1.pass-2.past_the_dwell` | 0 |
| `arm-1.pass-2.read_wait.p50_us` | 679.9 |
| `arm-1.pass-2.read_wait.p99_us` | 7311.3 |
| `arm-1.pass-2.read_wait.max_us` | 7998.8 |
| `arm-1.pass-2.read.p50_us` | 284.8 |
| `arm-1.pass-2.read.p99_us` | 1284.2 |
| `arm-1.pass-2.read.max_us` | 1409.5 |
| `arm-1.pass-2.read.mb_per_s` | 329 |
| `arm-1.pass-2.caller.join.read_us` | 8107.9 |
| `arm-1.pass-2.caller.join.replace_us` | 25162.6 |
| `arm-1.pass-2.caller.quiet.read_us` | 86.0 |
| `arm-1.pass-2.caller.quiet.replace_us` | 16264.4 |
| `arm-1.pass-2.load.join.reads` | 48 |
| `arm-1.pass-2.load.join.bytes` | 4982568 |
| `arm-1.pass-2.load.border.reads` | [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10] |
| `arm-1.pass-2.load.border.bytes` | [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786] |
| `arm-1.read_frame.border.p90_us` | 1711.2 |
| `arm-1.read_frame.border.count` | 37 |
| `arm-1.read_frame.border.p50_us` | 1029.2 |
| `arm-1.read_frame.border.max_us` | 2192.7 |
| `arm-1.read_frame.join.count` | 2 |
| `arm-1.read_frame.join.p50_us` | 1200.0 |
| `arm-1.read_frame.join.max_us` | 1200.0 |
| `arm-1.load_frame.border.count` | 224 |
| `arm-1.load_frame.border.p50_us` | 1965.9 |
| `arm-1.load_frame.border.p99_us` | 25308.2 |
| `arm-1.load_frame.border.max_us` | 26404.7 |
| `arm-1.load_frame.join.count` | 28 |
| `arm-1.load_frame.join.p50_us` | 773.0 |
| `arm-1.load_frame.join.max_us` | 67442.7 |
| `arm-1.quiet_frame.count` | 1788 |
| `arm-1.quiet_frame.p50_us` | 1641.4 |
| `arm-1.quiet_frame.p99_us` | 2408.3 |
| `arm-1.quiet_frame.max_us` | 2788.7 |
| `arm-1.large_read.p50_us` | 337.9 |
| `arm-1.pack` | shown cold |
| `arm-1.drawn.max_us` | 217083.5 |
| `arm-1.caller.join.max_us` | 26370.8 |
| `arm-2.read_frame.border.p90_us` | 2176.9 |
| `arm-2.read_frame.border.count` | 41 |
| `arm-2.read_frame.border.p50_us` | 1080.7 |
| `arm-2.read_frame.border.max_us` | 2352.2 |
| `arm-2.read_frame.join.count` | 1 |
| `arm-2.read_frame.join.p50_us` | 1487.1 |
| `arm-2.read_frame.join.max_us` | 1487.1 |
| `arm-2.load_frame.border.count` | 224 |
| `arm-2.load_frame.border.p50_us` | 2148.6 |
| `arm-2.load_frame.border.p99_us` | 25212.7 |
| `arm-2.load_frame.border.max_us` | 25939.9 |
| `arm-2.load_frame.join.count` | 28 |
| `arm-2.load_frame.join.p50_us` | 962.8 |
| `arm-2.load_frame.join.max_us` | 68457.2 |
| `arm-2.quiet_frame.count` | 1788 |
| `arm-2.quiet_frame.p50_us` | 1575.9 |
| `arm-2.quiet_frame.p99_us` | 2358.1 |
| `arm-2.quiet_frame.max_us` | 2605.9 |
| `arm-2.large_read.p50_us` | 365.9 |
| `arm-2.pack` | shown cold |
| `arm-2.drawn.max_us` | 217159.0 |
| `arm-2.caller.join.max_us` | 20832.3 |
| `arm-3.read_frame.border.p90_us` | 1818.2 |
| `arm-3.read_frame.border.count` | 38 |
| `arm-3.read_frame.border.p50_us` | 1058.8 |
| `arm-3.read_frame.border.max_us` | 2209.0 |
| `arm-3.read_frame.join.count` | 1 |
| `arm-3.read_frame.join.p50_us` | 1220.8 |
| `arm-3.read_frame.join.max_us` | 1220.8 |
| `arm-3.load_frame.border.count` | 224 |
| `arm-3.load_frame.border.p50_us` | 2138.2 |
| `arm-3.load_frame.border.p99_us` | 25813.2 |
| `arm-3.load_frame.border.max_us` | 26550.8 |
| `arm-3.load_frame.join.count` | 28 |
| `arm-3.load_frame.join.p50_us` | 1138.8 |
| `arm-3.load_frame.join.max_us` | 69565.8 |
| `arm-3.quiet_frame.count` | 1788 |
| `arm-3.quiet_frame.p50_us` | 1625.8 |
| `arm-3.quiet_frame.p99_us` | 2298.2 |
| `arm-3.quiet_frame.max_us` | 5821.9 |
| `arm-3.large_read.p50_us` | 382.9 |
| `arm-3.pack` | shown cold |
| `arm-3.drawn.max_us` | 217081.1 |
| `arm-3.caller.join.max_us` | 19049.6 |
| `arm-4.read_frame.border.p90_us` | 1921.9 |
| `arm-4.read_frame.border.count` | 42 |
| `arm-4.read_frame.border.p50_us` | 1115.8 |
| `arm-4.read_frame.border.max_us` | 2131.8 |
| `arm-4.read_frame.join.count` | 2 |
| `arm-4.read_frame.join.p50_us` | 1441.1 |
| `arm-4.read_frame.join.max_us` | 1441.1 |
| `arm-4.load_frame.border.count` | 224 |
| `arm-4.load_frame.border.p50_us` | 2121.0 |
| `arm-4.load_frame.border.p99_us` | 25414.4 |
| `arm-4.load_frame.border.max_us` | 27004.0 |
| `arm-4.load_frame.join.count` | 28 |
| `arm-4.load_frame.join.p50_us` | 754.2 |
| `arm-4.load_frame.join.max_us` | 69238.5 |
| `arm-4.quiet_frame.count` | 1788 |
| `arm-4.quiet_frame.p50_us` | 1657.8 |
| `arm-4.quiet_frame.p99_us` | 2366.2 |
| `arm-4.quiet_frame.max_us` | 2536.7 |
| `arm-4.large_read.p50_us` | 75.6 |
| `arm-4.drawn.max_us` | 216948.9 |
| `arm-4.caller.join.max_us` | 16380.1 |
| `arm-5.read_frame.border.p90_us` | 1930.8 |
| `arm-5.read_frame.border.count` | 39 |
| `arm-5.read_frame.border.p50_us` | 1124.9 |
| `arm-5.read_frame.border.max_us` | 2258.4 |
| `arm-5.read_frame.join.count` | 1 |
| `arm-5.read_frame.join.p50_us` | 1402.7 |
| `arm-5.read_frame.join.max_us` | 1402.7 |
| `arm-5.load_frame.border.count` | 224 |
| `arm-5.load_frame.border.p50_us` | 2017.0 |
| `arm-5.load_frame.border.p99_us` | 25620.4 |
| `arm-5.load_frame.border.max_us` | 25820.5 |
| `arm-5.load_frame.join.count` | 28 |
| `arm-5.load_frame.join.p50_us` | 720.0 |
| `arm-5.load_frame.join.max_us` | 69818.6 |
| `arm-5.quiet_frame.count` | 1788 |
| `arm-5.quiet_frame.p50_us` | 1671.3 |
| `arm-5.quiet_frame.p99_us` | 2293.7 |
| `arm-5.quiet_frame.max_us` | 2416.6 |
| `arm-5.large_read.p50_us` | 75.2 |
| `arm-5.drawn.max_us` | 218321.9 |
| `arm-5.caller.join.max_us` | 15799.0 |
| `arm-6.read_frame.border.p90_us` | 1850.3 |
| `arm-6.read_frame.border.count` | 39 |
| `arm-6.read_frame.border.p50_us` | 1043.4 |
| `arm-6.read_frame.border.max_us` | 2219.2 |
| `arm-6.read_frame.join.count` | 1 |
| `arm-6.read_frame.join.p50_us` | 1534.5 |
| `arm-6.read_frame.join.max_us` | 1534.5 |
| `arm-6.load_frame.border.count` | 224 |
| `arm-6.load_frame.border.p50_us` | 2090.7 |
| `arm-6.load_frame.border.p99_us` | 25883.9 |
| `arm-6.load_frame.border.max_us` | 27538.0 |
| `arm-6.load_frame.join.count` | 28 |
| `arm-6.load_frame.join.p50_us` | 983.0 |
| `arm-6.load_frame.join.max_us` | 70133.6 |
| `arm-6.quiet_frame.count` | 1788 |
| `arm-6.quiet_frame.p50_us` | 1697.6 |
| `arm-6.quiet_frame.p99_us` | 2273.9 |
| `arm-6.quiet_frame.max_us` | 2499.5 |
| `arm-6.large_read.p50_us` | 79.6 |
| `arm-6.drawn.max_us` | 217056.0 |
| `arm-6.caller.join.max_us` | 23217.2 |
| `arm-7.read_frame.border.p90_us` | 1953.3 |
| `arm-7.read_frame.border.count` | 41 |
| `arm-7.read_frame.border.p50_us` | 1013.0 |
| `arm-7.read_frame.border.max_us` | 2147.3 |
| `arm-7.read_frame.join.count` | 0 |
| `arm-7.load_frame.border.count` | 224 |
| `arm-7.load_frame.border.p50_us` | 2054.3 |
| `arm-7.load_frame.border.p99_us` | 25740.2 |
| `arm-7.load_frame.border.max_us` | 26183.1 |
| `arm-7.load_frame.join.count` | 28 |
| `arm-7.load_frame.join.p50_us` | 698.7 |
| `arm-7.load_frame.join.max_us` | 68181.2 |
| `arm-7.quiet_frame.count` | 1788 |
| `arm-7.quiet_frame.p50_us` | 1631.5 |
| `arm-7.quiet_frame.p99_us` | 2355.4 |
| `arm-7.quiet_frame.max_us` | 7990.1 |
| `arm-7.large_read.p50_us` | 355.2 |
| `arm-7.pack` | shown cold |
| `arm-7.drawn.max_us` | 217185.2 |
| `arm-7.caller.join.max_us` | 17866.8 |
| `arm-8.read_frame.border.p90_us` | 565.9 |
| `arm-8.read_frame.border.count` | 30 |
| `arm-8.read_frame.border.p50_us` | 463.0 |
| `arm-8.read_frame.border.max_us` | 754.7 |
| `arm-8.read_frame.join.count` | 0 |
| `arm-8.load_frame.border.count` | 224 |
| `arm-8.load_frame.border.p50_us` | 916.3 |
| `arm-8.load_frame.border.p99_us` | 9722.8 |
| `arm-8.load_frame.border.max_us` | 10045.7 |
| `arm-8.load_frame.join.count` | 28 |
| `arm-8.load_frame.join.p50_us` | 549.0 |
| `arm-8.load_frame.join.max_us` | 36081.3 |
| `arm-8.quiet_frame.count` | 1788 |
| `arm-8.quiet_frame.p50_us` | 416.8 |
| `arm-8.quiet_frame.p99_us` | 682.8 |
| `arm-8.quiet_frame.max_us` | 844.0 |
| `arm-8.large_read.p50_us` | 327.9 |
| `arm-8.pack` | shown cold |
| `arm-8.drawn.max_us` | 218730.5 |
| `arm-8.caller.join.max_us` | 20833.3 |
| `arm-9.read_frame.border.p90_us` | 590.3 |
| `arm-9.read_frame.border.count` | 31 |
| `arm-9.read_frame.border.p50_us` | 452.7 |
| `arm-9.read_frame.border.max_us` | 689.2 |
| `arm-9.read_frame.join.count` | 1 |
| `arm-9.read_frame.join.p50_us` | 508.1 |
| `arm-9.read_frame.join.max_us` | 508.1 |
| `arm-9.load_frame.border.count` | 224 |
| `arm-9.load_frame.border.p50_us` | 890.1 |
| `arm-9.load_frame.border.p99_us` | 9672.1 |
| `arm-9.load_frame.border.max_us` | 10034.8 |
| `arm-9.load_frame.join.count` | 28 |
| `arm-9.load_frame.join.p50_us` | 549.2 |
| `arm-9.load_frame.join.max_us` | 36076.9 |
| `arm-9.quiet_frame.count` | 1788 |
| `arm-9.quiet_frame.p50_us` | 409.5 |
| `arm-9.quiet_frame.p99_us` | 670.3 |
| `arm-9.quiet_frame.max_us` | 843.1 |
| `arm-9.large_read.p50_us` | 317.5 |
| `arm-9.pack` | shown cold |
| `arm-9.drawn.max_us` | 218555.3 |
| `arm-9.caller.join.max_us` | 20100.0 |
| `rule.pool_size` | no result: arm 1's two passes are more than 0.25 ms apart |
| `rule.class` | within a second beside the competing read: utility stays |
| `rule.queue` | within a second: one FIFO queue stays |

## Output

```text

running 1 test
measure: task_role TASK_FOREGROUND_APPLICATION (set returned 0, get returned 0), user-interactive priority 47
measure: pack_bytes 28014761
measure: dwell_frames 60
measure: arm-1.pass-1.read_frame.border.p90_us 1894.2
measure: arm-1.pass-1.read_frame.border.count 18
measure: arm-1.pass-1.read_frame.border.p50_us 958.3
measure: arm-1.pass-1.read_frame.border.max_us 2192.7
measure: arm-1.pass-1.read_frame.join.count 1
measure: arm-1.pass-1.read_frame.join.p50_us 1030.0
measure: arm-1.pass-1.read_frame.join.max_us 1030.0
measure: arm-1.pass-1.load_frame.border.count 112
measure: arm-1.pass-1.load_frame.border.p50_us 1956.5
measure: arm-1.pass-1.load_frame.border.p99_us 24878.2
measure: arm-1.pass-1.load_frame.border.max_us 25095.0
measure: arm-1.pass-1.load_frame.join.count 14
measure: arm-1.pass-1.load_frame.join.p50_us 757.1
measure: arm-1.pass-1.load_frame.join.max_us 60737.9
measure: arm-1.pass-1.quiet_frame.count 894
measure: arm-1.pass-1.quiet_frame.p50_us 1879.0
measure: arm-1.pass-1.quiet_frame.p99_us 2384.8
measure: arm-1.pass-1.quiet_frame.max_us 2643.8
measure: arm-1.pass-1.drawn.join_us 217083.5
measure: arm-1.pass-1.drawn.border.p50_us 123578.9
measure: arm-1.pass-1.drawn.border.max_us 125631.6
measure: arm-1.pass-1.past_the_dwell 0
measure: arm-1.pass-1.read_wait.p50_us 443.9
measure: arm-1.pass-1.read_wait.p99_us 5646.3
measure: arm-1.pass-1.read_wait.max_us 6284.9
measure: arm-1.pass-1.read.p50_us 254.8
measure: arm-1.pass-1.read.p99_us 980.2
measure: arm-1.pass-1.read.max_us 1345.1
measure: arm-1.pass-1.read.mb_per_s 393
measure: arm-1.pass-1.caller.join.read_us 6336.8
measure: arm-1.pass-1.caller.join.replace_us 26370.8
measure: arm-1.pass-1.caller.quiet.read_us 80.9
measure: arm-1.pass-1.caller.quiet.replace_us 14729.5
measure: arm-1.pass-1.load.join.reads 48
measure: arm-1.pass-1.load.join.bytes 4982568
measure: arm-1.pass-1.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-1.pass-1.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-2.pass-1.read_frame.border.p90_us 2252.4
measure: arm-2.pass-1.read_frame.border.count 21
measure: arm-2.pass-1.read_frame.border.p50_us 1157.6
measure: arm-2.pass-1.read_frame.border.max_us 2352.2
measure: arm-2.pass-1.read_frame.join.count 1
measure: arm-2.pass-1.read_frame.join.p50_us 1487.1
measure: arm-2.pass-1.read_frame.join.max_us 1487.1
measure: arm-2.pass-1.load_frame.border.count 112
measure: arm-2.pass-1.load_frame.border.p50_us 2133.5
measure: arm-2.pass-1.load_frame.border.p99_us 25212.7
measure: arm-2.pass-1.load_frame.border.max_us 25678.9
measure: arm-2.pass-1.load_frame.join.count 14
measure: arm-2.pass-1.load_frame.join.p50_us 1235.9
measure: arm-2.pass-1.load_frame.join.max_us 67143.8
measure: arm-2.pass-1.quiet_frame.count 894
measure: arm-2.pass-1.quiet_frame.p50_us 1781.7
measure: arm-2.pass-1.quiet_frame.p99_us 2423.3
measure: arm-2.pass-1.quiet_frame.max_us 2605.9
measure: arm-2.pass-1.drawn.join_us 215411.9
measure: arm-2.pass-1.drawn.border.p50_us 122894.4
measure: arm-2.pass-1.drawn.border.max_us 125166.4
measure: arm-2.pass-1.past_the_dwell 0
measure: arm-2.pass-1.read_wait.p50_us 80.2
measure: arm-2.pass-1.read_wait.p99_us 3882.0
measure: arm-2.pass-1.read_wait.max_us 4278.7
measure: arm-2.pass-1.read.p50_us 327.0
measure: arm-2.pass-1.read.p99_us 1198.6
measure: arm-2.pass-1.read.max_us 1428.3
measure: arm-2.pass-1.read.mb_per_s 304
measure: arm-2.pass-1.caller.join.read_us 4136.2
measure: arm-2.pass-1.caller.join.replace_us 18644.0
measure: arm-2.pass-1.caller.quiet.read_us 76.5
measure: arm-2.pass-1.caller.quiet.replace_us 16481.5
measure: arm-2.pass-1.load.join.reads 48
measure: arm-2.pass-1.load.join.bytes 4982568
measure: arm-2.pass-1.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-2.pass-1.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-3.pass-1.read_frame.border.p90_us 2108.7
measure: arm-3.pass-1.read_frame.border.count 21
measure: arm-3.pass-1.read_frame.border.p50_us 1085.6
measure: arm-3.pass-1.read_frame.border.max_us 2209.0
measure: arm-3.pass-1.read_frame.join.count 0
measure: arm-3.pass-1.load_frame.border.count 112
measure: arm-3.pass-1.load_frame.border.p50_us 2077.0
measure: arm-3.pass-1.load_frame.border.p99_us 25067.8
measure: arm-3.pass-1.load_frame.border.max_us 25813.2
measure: arm-3.pass-1.load_frame.join.count 14
measure: arm-3.pass-1.load_frame.join.p50_us 1138.8
measure: arm-3.pass-1.load_frame.join.max_us 68056.3
measure: arm-3.pass-1.quiet_frame.count 894
measure: arm-3.pass-1.quiet_frame.p50_us 1874.0
measure: arm-3.pass-1.quiet_frame.p99_us 2341.6
measure: arm-3.pass-1.quiet_frame.max_us 5821.9
measure: arm-3.pass-1.drawn.join_us 217021.3
measure: arm-3.pass-1.drawn.border.p50_us 123730.5
measure: arm-3.pass-1.drawn.border.max_us 126302.2
measure: arm-3.pass-1.past_the_dwell 0
measure: arm-3.pass-1.read_wait.p50_us 63.8
measure: arm-3.pass-1.read_wait.p99_us 1841.2
measure: arm-3.pass-1.read_wait.max_us 2031.3
measure: arm-3.pass-1.read.p50_us 329.0
measure: arm-3.pass-1.read.p99_us 1118.3
measure: arm-3.pass-1.read.max_us 1351.2
measure: arm-3.pass-1.read.mb_per_s 311
measure: arm-3.pass-1.caller.join.read_us 2025.0
measure: arm-3.pass-1.caller.join.replace_us 17203.5
measure: arm-3.pass-1.caller.quiet.read_us 118.2
measure: arm-3.pass-1.caller.quiet.replace_us 20335.5
measure: arm-3.pass-1.load.join.reads 48
measure: arm-3.pass-1.load.join.bytes 4982568
measure: arm-3.pass-1.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-3.pass-1.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
test io_pool::the_walks_reads_by_pool_and_class has been running for over 60 seconds
measure: arm-4.pass-1.read_frame.border.p90_us 2053.3
measure: arm-4.pass-1.read_frame.border.count 23
measure: arm-4.pass-1.read_frame.border.p50_us 1112.3
measure: arm-4.pass-1.read_frame.border.max_us 2131.8
measure: arm-4.pass-1.read_frame.join.count 1
measure: arm-4.pass-1.read_frame.join.p50_us 1023.0
measure: arm-4.pass-1.read_frame.join.max_us 1023.0
measure: arm-4.pass-1.load_frame.border.count 112
measure: arm-4.pass-1.load_frame.border.p50_us 2131.8
measure: arm-4.pass-1.load_frame.border.p99_us 25082.4
measure: arm-4.pass-1.load_frame.border.max_us 25327.9
measure: arm-4.pass-1.load_frame.join.count 14
measure: arm-4.pass-1.load_frame.join.p50_us 887.7
measure: arm-4.pass-1.load_frame.join.max_us 69238.5
measure: arm-4.pass-1.quiet_frame.count 894
measure: arm-4.pass-1.quiet_frame.p50_us 1987.4
measure: arm-4.pass-1.quiet_frame.p99_us 2387.0
measure: arm-4.pass-1.quiet_frame.max_us 2536.7
measure: arm-4.pass-1.drawn.join_us 216948.9
measure: arm-4.pass-1.drawn.border.p50_us 123426.3
measure: arm-4.pass-1.drawn.border.max_us 125288.1
measure: arm-4.pass-1.past_the_dwell 0
measure: arm-4.pass-1.read_wait.p50_us 84.9
measure: arm-4.pass-1.read_wait.p99_us 2126.6
measure: arm-4.pass-1.read_wait.max_us 2363.9
measure: arm-4.pass-1.read.p50_us 46.3
measure: arm-4.pass-1.read.p99_us 252.1
measure: arm-4.pass-1.read.max_us 1064.6
measure: arm-4.pass-1.read.mb_per_s 1730
measure: arm-4.pass-1.caller.join.read_us 1936.8
measure: arm-4.pass-1.caller.join.replace_us 16380.1
measure: arm-4.pass-1.caller.quiet.read_us 152.0
measure: arm-4.pass-1.caller.quiet.replace_us 15460.8
measure: arm-4.pass-1.load.join.reads 48
measure: arm-4.pass-1.load.join.bytes 4982568
measure: arm-4.pass-1.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-4.pass-1.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-5.pass-1.read_frame.border.p90_us 1987.6
measure: arm-5.pass-1.read_frame.border.count 19
measure: arm-5.pass-1.read_frame.border.p50_us 1255.8
measure: arm-5.pass-1.read_frame.border.max_us 2258.4
measure: arm-5.pass-1.read_frame.join.count 1
measure: arm-5.pass-1.read_frame.join.p50_us 1402.7
measure: arm-5.pass-1.read_frame.join.max_us 1402.7
measure: arm-5.pass-1.load_frame.border.count 112
measure: arm-5.pass-1.load_frame.border.p50_us 2102.1
measure: arm-5.pass-1.load_frame.border.p99_us 24952.0
measure: arm-5.pass-1.load_frame.border.max_us 25820.5
measure: arm-5.pass-1.load_frame.join.count 14
measure: arm-5.pass-1.load_frame.join.p50_us 1239.5
measure: arm-5.pass-1.load_frame.join.max_us 69818.6
measure: arm-5.pass-1.quiet_frame.count 894
measure: arm-5.pass-1.quiet_frame.p50_us 1855.8
measure: arm-5.pass-1.quiet_frame.p99_us 2308.0
measure: arm-5.pass-1.quiet_frame.max_us 2416.6
measure: arm-5.pass-1.drawn.join_us 217008.4
measure: arm-5.pass-1.drawn.border.p50_us 123392.4
measure: arm-5.pass-1.drawn.border.max_us 126392.9
measure: arm-5.pass-1.past_the_dwell 0
measure: arm-5.pass-1.read_wait.p50_us 43.7
measure: arm-5.pass-1.read_wait.p99_us 559.0
measure: arm-5.pass-1.read_wait.max_us 718.2
measure: arm-5.pass-1.read.p50_us 52.0
measure: arm-5.pass-1.read.p99_us 280.2
measure: arm-5.pass-1.read.max_us 317.5
measure: arm-5.pass-1.read.mb_per_s 1682
measure: arm-5.pass-1.caller.join.read_us 501.5
measure: arm-5.pass-1.caller.join.replace_us 15799.0
measure: arm-5.pass-1.caller.quiet.read_us 58.7
measure: arm-5.pass-1.caller.quiet.replace_us 15978.4
measure: arm-5.pass-1.load.join.reads 48
measure: arm-5.pass-1.load.join.bytes 4982568
measure: arm-5.pass-1.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-5.pass-1.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-6.pass-1.read_frame.border.p90_us 2125.1
measure: arm-6.pass-1.read_frame.border.count 19
measure: arm-6.pass-1.read_frame.border.p50_us 1071.4
measure: arm-6.pass-1.read_frame.border.max_us 2219.2
measure: arm-6.pass-1.read_frame.join.count 1
measure: arm-6.pass-1.read_frame.join.p50_us 1534.5
measure: arm-6.pass-1.read_frame.join.max_us 1534.5
measure: arm-6.pass-1.load_frame.border.count 112
measure: arm-6.pass-1.load_frame.border.p50_us 2168.5
measure: arm-6.pass-1.load_frame.border.p99_us 24843.5
measure: arm-6.pass-1.load_frame.border.max_us 27538.0
measure: arm-6.pass-1.load_frame.join.count 14
measure: arm-6.pass-1.load_frame.join.p50_us 1205.7
measure: arm-6.pass-1.load_frame.join.max_us 69487.8
measure: arm-6.pass-1.quiet_frame.count 894
measure: arm-6.pass-1.quiet_frame.p50_us 1889.7
measure: arm-6.pass-1.quiet_frame.p99_us 2292.5
measure: arm-6.pass-1.quiet_frame.max_us 2499.5
measure: arm-6.pass-1.drawn.join_us 217050.1
measure: arm-6.pass-1.drawn.border.p50_us 123648.0
measure: arm-6.pass-1.drawn.border.max_us 127143.4
measure: arm-6.pass-1.past_the_dwell 0
measure: arm-6.pass-1.read_wait.p50_us 55.3
measure: arm-6.pass-1.read_wait.p99_us 655.2
measure: arm-6.pass-1.read_wait.max_us 1070.7
measure: arm-6.pass-1.read.p50_us 58.7
measure: arm-6.pass-1.read.p99_us 355.0
measure: arm-6.pass-1.read.max_us 546.0
measure: arm-6.pass-1.read.mb_per_s 1557
measure: arm-6.pass-1.caller.join.read_us 732.2
measure: arm-6.pass-1.caller.join.replace_us 15662.7
measure: arm-6.pass-1.caller.quiet.read_us 124.3
measure: arm-6.pass-1.caller.quiet.replace_us 19322.9
measure: arm-6.pass-1.load.join.reads 48
measure: arm-6.pass-1.load.join.bytes 4982568
measure: arm-6.pass-1.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-6.pass-1.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-7.pass-1.read_frame.border.p90_us 2065.3
measure: arm-7.pass-1.read_frame.border.count 19
measure: arm-7.pass-1.read_frame.border.p50_us 1213.6
measure: arm-7.pass-1.read_frame.border.max_us 2115.3
measure: arm-7.pass-1.read_frame.join.count 0
measure: arm-7.pass-1.load_frame.border.count 112
measure: arm-7.pass-1.load_frame.border.p50_us 2115.3
measure: arm-7.pass-1.load_frame.border.p99_us 25292.7
measure: arm-7.pass-1.load_frame.border.max_us 25740.2
measure: arm-7.pass-1.load_frame.join.count 14
measure: arm-7.pass-1.load_frame.join.p50_us 943.0
measure: arm-7.pass-1.load_frame.join.max_us 68181.2
measure: arm-7.pass-1.quiet_frame.count 894
measure: arm-7.pass-1.quiet_frame.p50_us 1812.1
measure: arm-7.pass-1.quiet_frame.p99_us 2357.9
measure: arm-7.pass-1.quiet_frame.max_us 7990.1
measure: arm-7.pass-1.drawn.join_us 215789.0
measure: arm-7.pass-1.drawn.border.p50_us 123148.0
measure: arm-7.pass-1.drawn.border.max_us 125234.8
measure: arm-7.pass-1.past_the_dwell 0
measure: arm-7.pass-1.read_wait.p50_us 16.5
measure: arm-7.pass-1.read_wait.p99_us 1637.5
measure: arm-7.pass-1.read_wait.max_us 1729.0
measure: arm-7.pass-1.read.p50_us 321.0
measure: arm-7.pass-1.read.p99_us 1298.8
measure: arm-7.pass-1.read.max_us 1329.6
measure: arm-7.pass-1.read.mb_per_s 283
measure: arm-7.pass-1.caller.join.read_us 1285.4
measure: arm-7.pass-1.caller.join.replace_us 17866.8
measure: arm-7.pass-1.caller.quiet.read_us 102.8
measure: arm-7.pass-1.caller.quiet.replace_us 19468.1
measure: arm-7.pass-1.load.join.reads 48
measure: arm-7.pass-1.load.join.bytes 4982568
measure: arm-7.pass-1.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-7.pass-1.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-8.pass-1.read_frame.border.p90_us 565.9
measure: arm-8.pass-1.read_frame.border.count 16
measure: arm-8.pass-1.read_frame.border.p50_us 463.0
measure: arm-8.pass-1.read_frame.border.max_us 596.2
measure: arm-8.pass-1.read_frame.join.count 0
measure: arm-8.pass-1.load_frame.border.count 112
measure: arm-8.pass-1.load_frame.border.p50_us 911.5
measure: arm-8.pass-1.load_frame.border.p99_us 9748.0
measure: arm-8.pass-1.load_frame.border.max_us 10045.7
measure: arm-8.pass-1.load_frame.join.count 14
measure: arm-8.pass-1.load_frame.join.p50_us 561.0
measure: arm-8.pass-1.load_frame.join.max_us 35872.2
measure: arm-8.pass-1.quiet_frame.count 894
measure: arm-8.pass-1.quiet_frame.p50_us 413.4
measure: arm-8.pass-1.quiet_frame.p99_us 626.8
measure: arm-8.pass-1.quiet_frame.max_us 844.0
measure: arm-8.pass-1.drawn.join_us 218730.5
measure: arm-8.pass-1.drawn.border.p50_us 116561.2
measure: arm-8.pass-1.drawn.border.max_us 117993.8
measure: arm-8.pass-1.past_the_dwell 0
measure: arm-8.pass-1.read_wait.p50_us 46.2
measure: arm-8.pass-1.read_wait.p99_us 2510.1
measure: arm-8.pass-1.read_wait.max_us 2645.1
measure: arm-8.pass-1.read.p50_us 258.6
measure: arm-8.pass-1.read.p99_us 765.2
measure: arm-8.pass-1.read.max_us 870.2
measure: arm-8.pass-1.read.mb_per_s 401
measure: arm-8.pass-1.caller.join.read_us 2681.0
measure: arm-8.pass-1.caller.join.replace_us 20362.0
measure: arm-8.pass-1.caller.quiet.read_us 25.9
measure: arm-8.pass-1.caller.quiet.replace_us 20404.5
measure: arm-8.pass-1.competitor_mb 20646
measure: arm-8.pass-1.load.join.reads 48
measure: arm-8.pass-1.load.join.bytes 4982568
measure: arm-8.pass-1.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-8.pass-1.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-9.pass-1.read_frame.border.p90_us 590.3
measure: arm-9.pass-1.read_frame.border.count 15
measure: arm-9.pass-1.read_frame.border.p50_us 458.5
measure: arm-9.pass-1.read_frame.border.max_us 666.6
measure: arm-9.pass-1.read_frame.join.count 0
measure: arm-9.pass-1.load_frame.border.count 112
measure: arm-9.pass-1.load_frame.border.p50_us 884.5
measure: arm-9.pass-1.load_frame.border.p99_us 9672.1
measure: arm-9.pass-1.load_frame.border.max_us 10034.8
measure: arm-9.pass-1.load_frame.join.count 14
measure: arm-9.pass-1.load_frame.join.p50_us 520.5
measure: arm-9.pass-1.load_frame.join.max_us 36076.9
measure: arm-9.pass-1.quiet_frame.count 894
measure: arm-9.pass-1.quiet_frame.p50_us 406.8
measure: arm-9.pass-1.quiet_frame.p99_us 662.8
measure: arm-9.pass-1.quiet_frame.max_us 831.4
measure: arm-9.pass-1.drawn.join_us 218555.3
measure: arm-9.pass-1.drawn.border.p50_us 116466.1
measure: arm-9.pass-1.drawn.border.max_us 118209.9
measure: arm-9.pass-1.past_the_dwell 0
measure: arm-9.pass-1.read_wait.p50_us 8.8
measure: arm-9.pass-1.read_wait.p99_us 1456.8
measure: arm-9.pass-1.read_wait.max_us 1685.2
measure: arm-9.pass-1.read.p50_us 249.8
measure: arm-9.pass-1.read.p99_us 680.8
measure: arm-9.pass-1.read.max_us 711.8
measure: arm-9.pass-1.read.mb_per_s 413
measure: arm-9.pass-1.caller.join.read_us 1671.7
measure: arm-9.pass-1.caller.join.replace_us 20100.0
measure: arm-9.pass-1.caller.quiet.read_us 26.3
measure: arm-9.pass-1.caller.quiet.replace_us 14461.0
measure: arm-9.pass-1.competitor_mb 20842
measure: arm-9.pass-1.load.join.reads 48
measure: arm-9.pass-1.load.join.bytes 4982568
measure: arm-9.pass-1.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-9.pass-1.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-9.pass-2.read_frame.border.p90_us 657.2
measure: arm-9.pass-2.read_frame.border.count 16
measure: arm-9.pass-2.read_frame.border.p50_us 452.7
measure: arm-9.pass-2.read_frame.border.max_us 689.2
measure: arm-9.pass-2.read_frame.join.count 1
measure: arm-9.pass-2.read_frame.join.p50_us 508.1
measure: arm-9.pass-2.read_frame.join.max_us 508.1
measure: arm-9.pass-2.load_frame.border.count 112
measure: arm-9.pass-2.load_frame.border.p50_us 897.9
measure: arm-9.pass-2.load_frame.border.p99_us 9527.0
measure: arm-9.pass-2.load_frame.border.max_us 9738.9
measure: arm-9.pass-2.load_frame.join.count 14
measure: arm-9.pass-2.load_frame.join.p50_us 559.3
measure: arm-9.pass-2.load_frame.join.max_us 35872.9
measure: arm-9.pass-2.quiet_frame.count 894
measure: arm-9.pass-2.quiet_frame.p50_us 411.2
measure: arm-9.pass-2.quiet_frame.p99_us 670.3
measure: arm-9.pass-2.quiet_frame.max_us 843.1
measure: arm-9.pass-2.drawn.join_us 215300.7
measure: arm-9.pass-2.drawn.border.p50_us 116485.7
measure: arm-9.pass-2.drawn.border.max_us 118725.2
measure: arm-9.pass-2.past_the_dwell 0
measure: arm-9.pass-2.read_wait.p50_us 7.5
measure: arm-9.pass-2.read_wait.p99_us 2151.0
measure: arm-9.pass-2.read_wait.max_us 2289.8
measure: arm-9.pass-2.read.p50_us 199.6
measure: arm-9.pass-2.read.p99_us 626.8
measure: arm-9.pass-2.read.max_us 672.8
measure: arm-9.pass-2.read.mb_per_s 452
measure: arm-9.pass-2.caller.join.read_us 2565.8
measure: arm-9.pass-2.caller.join.replace_us 18676.8
measure: arm-9.pass-2.caller.quiet.read_us 24.7
measure: arm-9.pass-2.caller.quiet.replace_us 22091.8
measure: arm-9.pass-2.competitor_mb 20786
measure: arm-9.pass-2.load.join.reads 48
measure: arm-9.pass-2.load.join.bytes 4982568
measure: arm-9.pass-2.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-9.pass-2.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-8.pass-2.read_frame.border.p90_us 614.1
measure: arm-8.pass-2.read_frame.border.count 14
measure: arm-8.pass-2.read_frame.border.p50_us 483.4
measure: arm-8.pass-2.read_frame.border.max_us 754.7
measure: arm-8.pass-2.read_frame.join.count 0
measure: arm-8.pass-2.load_frame.border.count 112
measure: arm-8.pass-2.load_frame.border.p50_us 927.2
measure: arm-8.pass-2.load_frame.border.p99_us 9687.6
measure: arm-8.pass-2.load_frame.border.max_us 9703.0
measure: arm-8.pass-2.load_frame.join.count 14
measure: arm-8.pass-2.load_frame.join.p50_us 540.4
measure: arm-8.pass-2.load_frame.join.max_us 36081.3
measure: arm-8.pass-2.quiet_frame.count 894
measure: arm-8.pass-2.quiet_frame.p50_us 420.8
measure: arm-8.pass-2.quiet_frame.p99_us 723.4
measure: arm-8.pass-2.quiet_frame.max_us 800.4
measure: arm-8.pass-2.drawn.join_us 217059.5
measure: arm-8.pass-2.drawn.border.p50_us 116451.8
measure: arm-8.pass-2.drawn.border.max_us 118160.2
measure: arm-8.pass-2.past_the_dwell 0
measure: arm-8.pass-2.read_wait.p50_us 39.8
measure: arm-8.pass-2.read_wait.p99_us 1492.5
measure: arm-8.pass-2.read_wait.max_us 1584.5
measure: arm-8.pass-2.read.p50_us 198.1
measure: arm-8.pass-2.read.p99_us 729.2
measure: arm-8.pass-2.read.max_us 864.7
measure: arm-8.pass-2.read.mb_per_s 438
measure: arm-8.pass-2.caller.join.read_us 1810.8
measure: arm-8.pass-2.caller.join.replace_us 20833.3
measure: arm-8.pass-2.caller.quiet.read_us 35.3
measure: arm-8.pass-2.caller.quiet.replace_us 16794.9
measure: arm-8.pass-2.competitor_mb 19890
measure: arm-8.pass-2.load.join.reads 48
measure: arm-8.pass-2.load.join.bytes 4982568
measure: arm-8.pass-2.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-8.pass-2.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-7.pass-2.read_frame.border.p90_us 1778.8
measure: arm-7.pass-2.read_frame.border.count 22
measure: arm-7.pass-2.read_frame.border.p50_us 911.5
measure: arm-7.pass-2.read_frame.border.max_us 2147.3
measure: arm-7.pass-2.read_frame.join.count 0
measure: arm-7.pass-2.load_frame.border.count 112
measure: arm-7.pass-2.load_frame.border.p50_us 1994.1
measure: arm-7.pass-2.load_frame.border.p99_us 25895.4
measure: arm-7.pass-2.load_frame.border.max_us 26183.1
measure: arm-7.pass-2.load_frame.join.count 14
measure: arm-7.pass-2.load_frame.join.p50_us 628.1
measure: arm-7.pass-2.load_frame.join.max_us 39465.4
measure: arm-7.pass-2.quiet_frame.count 894
measure: arm-7.pass-2.quiet_frame.p50_us 1514.8
measure: arm-7.pass-2.quiet_frame.p99_us 2352.0
measure: arm-7.pass-2.quiet_frame.max_us 2685.7
measure: arm-7.pass-2.drawn.join_us 217185.2
measure: arm-7.pass-2.drawn.border.p50_us 123809.5
measure: arm-7.pass-2.drawn.border.max_us 126439.6
measure: arm-7.pass-2.past_the_dwell 0
measure: arm-7.pass-2.read_wait.p50_us 17.0
measure: arm-7.pass-2.read_wait.p99_us 1208.0
measure: arm-7.pass-2.read_wait.max_us 1602.8
measure: arm-7.pass-2.read.p50_us 264.9
measure: arm-7.pass-2.read.p99_us 1236.7
measure: arm-7.pass-2.read.max_us 1568.2
measure: arm-7.pass-2.read.mb_per_s 351
measure: arm-7.pass-2.caller.join.read_us 1438.0
measure: arm-7.pass-2.caller.join.replace_us 16413.4
measure: arm-7.pass-2.caller.quiet.read_us 96.1
measure: arm-7.pass-2.caller.quiet.replace_us 25780.5
measure: arm-7.pass-2.load.join.reads 48
measure: arm-7.pass-2.load.join.bytes 4982568
measure: arm-7.pass-2.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-7.pass-2.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-6.pass-2.read_frame.border.p90_us 1604.9
measure: arm-6.pass-2.read_frame.border.count 20
measure: arm-6.pass-2.read_frame.border.p50_us 993.6
measure: arm-6.pass-2.read_frame.border.max_us 1850.3
measure: arm-6.pass-2.read_frame.join.count 0
measure: arm-6.pass-2.load_frame.border.count 112
measure: arm-6.pass-2.load_frame.border.p50_us 1949.2
measure: arm-6.pass-2.load_frame.border.p99_us 25883.9
measure: arm-6.pass-2.load_frame.border.max_us 26058.2
measure: arm-6.pass-2.load_frame.join.count 14
measure: arm-6.pass-2.load_frame.join.p50_us 983.0
measure: arm-6.pass-2.load_frame.join.max_us 70133.6
measure: arm-6.pass-2.quiet_frame.count 894
measure: arm-6.pass-2.quiet_frame.p50_us 1619.4
measure: arm-6.pass-2.quiet_frame.p99_us 2173.6
measure: arm-6.pass-2.quiet_frame.max_us 2333.8
measure: arm-6.pass-2.drawn.join_us 217056.0
measure: arm-6.pass-2.drawn.border.p50_us 125501.3
measure: arm-6.pass-2.drawn.border.max_us 126558.3
measure: arm-6.pass-2.past_the_dwell 0
measure: arm-6.pass-2.read_wait.p50_us 38.0
measure: arm-6.pass-2.read_wait.p99_us 474.5
measure: arm-6.pass-2.read_wait.max_us 997.3
measure: arm-6.pass-2.read.p50_us 55.1
measure: arm-6.pass-2.read.p99_us 158.5
measure: arm-6.pass-2.read.max_us 745.3
measure: arm-6.pass-2.read.mb_per_s 1725
measure: arm-6.pass-2.caller.join.read_us 615.3
measure: arm-6.pass-2.caller.join.replace_us 23217.2
measure: arm-6.pass-2.caller.quiet.read_us 139.4
measure: arm-6.pass-2.caller.quiet.replace_us 17980.2
measure: arm-6.pass-2.load.join.reads 48
measure: arm-6.pass-2.load.join.bytes 4982568
measure: arm-6.pass-2.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-6.pass-2.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-5.pass-2.read_frame.border.p90_us 1684.4
measure: arm-5.pass-2.read_frame.border.count 20
measure: arm-5.pass-2.read_frame.border.p50_us 1111.1
measure: arm-5.pass-2.read_frame.border.max_us 1930.8
measure: arm-5.pass-2.read_frame.join.count 0
measure: arm-5.pass-2.load_frame.border.count 112
measure: arm-5.pass-2.load_frame.border.p50_us 1940.2
measure: arm-5.pass-2.load_frame.border.p99_us 25620.4
measure: arm-5.pass-2.load_frame.border.max_us 25669.8
measure: arm-5.pass-2.load_frame.join.count 14
measure: arm-5.pass-2.load_frame.join.p50_us 700.4
measure: arm-5.pass-2.load_frame.join.max_us 69792.7
measure: arm-5.pass-2.quiet_frame.count 894
measure: arm-5.pass-2.quiet_frame.p50_us 1606.2
measure: arm-5.pass-2.quiet_frame.p99_us 2242.8
measure: arm-5.pass-2.quiet_frame.max_us 2362.1
measure: arm-5.pass-2.drawn.join_us 218321.9
measure: arm-5.pass-2.drawn.border.p50_us 124465.8
measure: arm-5.pass-2.drawn.border.max_us 127038.8
measure: arm-5.pass-2.past_the_dwell 0
measure: arm-5.pass-2.read_wait.p50_us 38.3
measure: arm-5.pass-2.read_wait.p99_us 491.6
measure: arm-5.pass-2.read_wait.max_us 563.8
measure: arm-5.pass-2.read.p50_us 50.4
measure: arm-5.pass-2.read.p99_us 174.0
measure: arm-5.pass-2.read.max_us 558.2
measure: arm-5.pass-2.read.mb_per_s 1829
measure: arm-5.pass-2.caller.join.read_us 910.6
measure: arm-5.pass-2.caller.join.replace_us 14356.8
measure: arm-5.pass-2.caller.quiet.read_us 123.5
measure: arm-5.pass-2.caller.quiet.replace_us 17933.9
measure: arm-5.pass-2.load.join.reads 48
measure: arm-5.pass-2.load.join.bytes 4982568
measure: arm-5.pass-2.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-5.pass-2.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-4.pass-2.read_frame.border.p90_us 1758.5
measure: arm-4.pass-2.read_frame.border.count 19
measure: arm-4.pass-2.read_frame.border.p50_us 1115.8
measure: arm-4.pass-2.read_frame.border.max_us 1834.5
measure: arm-4.pass-2.read_frame.join.count 1
measure: arm-4.pass-2.read_frame.join.p50_us 1441.1
measure: arm-4.pass-2.read_frame.join.max_us 1441.1
measure: arm-4.pass-2.load_frame.border.count 112
measure: arm-4.pass-2.load_frame.border.p50_us 2103.1
measure: arm-4.pass-2.load_frame.border.p99_us 26093.8
measure: arm-4.pass-2.load_frame.border.max_us 27004.0
measure: arm-4.pass-2.load_frame.join.count 14
measure: arm-4.pass-2.load_frame.join.p50_us 754.2
measure: arm-4.pass-2.load_frame.join.max_us 68822.8
measure: arm-4.pass-2.quiet_frame.count 894
measure: arm-4.pass-2.quiet_frame.p50_us 1545.8
measure: arm-4.pass-2.quiet_frame.p99_us 2062.4
measure: arm-4.pass-2.quiet_frame.max_us 2367.4
measure: arm-4.pass-2.drawn.join_us 216275.4
measure: arm-4.pass-2.drawn.border.p50_us 124380.5
measure: arm-4.pass-2.drawn.border.max_us 127355.9
measure: arm-4.pass-2.past_the_dwell 0
measure: arm-4.pass-2.read_wait.p50_us 65.1
measure: arm-4.pass-2.read_wait.p99_us 1253.6
measure: arm-4.pass-2.read_wait.max_us 1372.4
measure: arm-4.pass-2.read.p50_us 45.3
measure: arm-4.pass-2.read.p99_us 172.9
measure: arm-4.pass-2.read.max_us 254.3
measure: arm-4.pass-2.read.mb_per_s 1961
measure: arm-4.pass-2.caller.join.read_us 1420.2
measure: arm-4.pass-2.caller.join.replace_us 14515.0
measure: arm-4.pass-2.caller.quiet.read_us 132.4
measure: arm-4.pass-2.caller.quiet.replace_us 19239.1
measure: arm-4.pass-2.load.join.reads 48
measure: arm-4.pass-2.load.join.bytes 4982568
measure: arm-4.pass-2.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-4.pass-2.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-3.pass-2.read_frame.border.p90_us 1407.0
measure: arm-3.pass-2.read_frame.border.count 17
measure: arm-3.pass-2.read_frame.border.p50_us 1011.0
measure: arm-3.pass-2.read_frame.border.max_us 1774.4
measure: arm-3.pass-2.read_frame.join.count 1
measure: arm-3.pass-2.read_frame.join.p50_us 1220.8
measure: arm-3.pass-2.read_frame.join.max_us 1220.8
measure: arm-3.pass-2.load_frame.border.count 112
measure: arm-3.pass-2.load_frame.border.p50_us 2194.8
measure: arm-3.pass-2.load_frame.border.p99_us 25848.3
measure: arm-3.pass-2.load_frame.border.max_us 26550.8
measure: arm-3.pass-2.load_frame.join.count 14
measure: arm-3.pass-2.load_frame.join.p50_us 1220.8
measure: arm-3.pass-2.load_frame.join.max_us 69565.8
measure: arm-3.pass-2.quiet_frame.count 894
measure: arm-3.pass-2.quiet_frame.p50_us 1542.8
measure: arm-3.pass-2.quiet_frame.p99_us 2153.9
measure: arm-3.pass-2.quiet_frame.max_us 2307.4
measure: arm-3.pass-2.drawn.join_us 217081.1
measure: arm-3.pass-2.drawn.border.p50_us 124143.7
measure: arm-3.pass-2.drawn.border.max_us 127456.7
measure: arm-3.pass-2.past_the_dwell 0
measure: arm-3.pass-2.read_wait.p50_us 45.7
measure: arm-3.pass-2.read_wait.p99_us 2477.8
measure: arm-3.pass-2.read_wait.max_us 2584.5
measure: arm-3.pass-2.read.p50_us 370.8
measure: arm-3.pass-2.read.p99_us 1282.7
measure: arm-3.pass-2.read.max_us 1363.9
measure: arm-3.pass-2.read.mb_per_s 255
measure: arm-3.pass-2.caller.join.read_us 2507.6
measure: arm-3.pass-2.caller.join.replace_us 19049.6
measure: arm-3.pass-2.caller.quiet.read_us 153.6
measure: arm-3.pass-2.caller.quiet.replace_us 17391.5
measure: arm-3.pass-2.load.join.reads 48
measure: arm-3.pass-2.load.join.bytes 4982568
measure: arm-3.pass-2.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-3.pass-2.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-2.pass-2.read_frame.border.p90_us 1581.3
measure: arm-2.pass-2.read_frame.border.count 20
measure: arm-2.pass-2.read_frame.border.p50_us 1074.5
measure: arm-2.pass-2.read_frame.border.max_us 2266.0
measure: arm-2.pass-2.read_frame.join.count 0
measure: arm-2.pass-2.load_frame.border.count 112
measure: arm-2.pass-2.load_frame.border.p50_us 2237.5
measure: arm-2.pass-2.load_frame.border.p99_us 25158.2
measure: arm-2.pass-2.load_frame.border.max_us 25939.9
measure: arm-2.pass-2.load_frame.join.count 14
measure: arm-2.pass-2.load_frame.join.p50_us 962.8
measure: arm-2.pass-2.load_frame.join.max_us 68457.2
measure: arm-2.pass-2.quiet_frame.count 894
measure: arm-2.pass-2.quiet_frame.p50_us 1508.0
measure: arm-2.pass-2.quiet_frame.p99_us 2212.0
measure: arm-2.pass-2.quiet_frame.max_us 2403.8
measure: arm-2.pass-2.drawn.join_us 217159.0
measure: arm-2.pass-2.drawn.border.p50_us 123587.8
measure: arm-2.pass-2.drawn.border.max_us 126026.0
measure: arm-2.pass-2.past_the_dwell 0
measure: arm-2.pass-2.read_wait.p50_us 95.9
measure: arm-2.pass-2.read_wait.p99_us 3624.4
measure: arm-2.pass-2.read_wait.max_us 3947.9
measure: arm-2.pass-2.read.p50_us 324.6
measure: arm-2.pass-2.read.p99_us 1259.1
measure: arm-2.pass-2.read.max_us 1379.4
measure: arm-2.pass-2.read.mb_per_s 297
measure: arm-2.pass-2.caller.join.read_us 4015.6
measure: arm-2.pass-2.caller.join.replace_us 20832.3
measure: arm-2.pass-2.caller.quiet.read_us 111.5
measure: arm-2.pass-2.caller.quiet.replace_us 19311.3
measure: arm-2.pass-2.load.join.reads 48
measure: arm-2.pass-2.load.join.bytes 4982568
measure: arm-2.pass-2.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-2.pass-2.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-1.pass-2.read_frame.border.p90_us 1595.6
measure: arm-1.pass-2.read_frame.border.count 19
measure: arm-1.pass-2.read_frame.border.p50_us 1118.3
measure: arm-1.pass-2.read_frame.border.max_us 1790.7
measure: arm-1.pass-2.read_frame.join.count 1
measure: arm-1.pass-2.read_frame.join.p50_us 1200.0
measure: arm-1.pass-2.read_frame.join.max_us 1200.0
measure: arm-1.pass-2.load_frame.border.count 112
measure: arm-1.pass-2.load_frame.border.p50_us 2120.9
measure: arm-1.pass-2.load_frame.border.p99_us 25488.4
measure: arm-1.pass-2.load_frame.border.max_us 26404.7
measure: arm-1.pass-2.load_frame.join.count 14
measure: arm-1.pass-2.load_frame.join.p50_us 953.9
measure: arm-1.pass-2.load_frame.join.max_us 67442.7
measure: arm-1.pass-2.quiet_frame.count 894
measure: arm-1.pass-2.quiet_frame.p50_us 1560.4
measure: arm-1.pass-2.quiet_frame.p99_us 2577.0
measure: arm-1.pass-2.quiet_frame.max_us 2788.7
measure: arm-1.pass-2.drawn.join_us 215590.9
measure: arm-1.pass-2.drawn.border.p50_us 124373.6
measure: arm-1.pass-2.drawn.border.max_us 126152.7
measure: arm-1.pass-2.past_the_dwell 0
measure: arm-1.pass-2.read_wait.p50_us 679.9
measure: arm-1.pass-2.read_wait.p99_us 7311.3
measure: arm-1.pass-2.read_wait.max_us 7998.8
measure: arm-1.pass-2.read.p50_us 284.8
measure: arm-1.pass-2.read.p99_us 1284.2
measure: arm-1.pass-2.read.max_us 1409.5
measure: arm-1.pass-2.read.mb_per_s 329
measure: arm-1.pass-2.caller.join.read_us 8107.9
measure: arm-1.pass-2.caller.join.replace_us 25162.6
measure: arm-1.pass-2.caller.quiet.read_us 86.0
measure: arm-1.pass-2.caller.quiet.replace_us 16264.4
measure: arm-1.pass-2.load.join.reads 48
measure: arm-1.pass-2.load.join.bytes 4982568
measure: arm-1.pass-2.load.border.reads [10, 10, 10, 10, 10, 10, 10, 10, 8, 10, 10, 10, 6, 10, 10, 10]
measure: arm-1.pass-2.load.border.bytes [1038146, 1038794, 1037906, 1038530, 1036634, 1039250, 1038386, 1038194, 830608, 1038026, 1038482, 1037426, 622470, 1038986, 1038002, 1037786]
measure: arm-1.read_frame.border.p90_us 1711.2
measure: arm-1.read_frame.border.count 37
measure: arm-1.read_frame.border.p50_us 1029.2
measure: arm-1.read_frame.border.max_us 2192.7
measure: arm-1.read_frame.join.count 2
measure: arm-1.read_frame.join.p50_us 1200.0
measure: arm-1.read_frame.join.max_us 1200.0
measure: arm-1.load_frame.border.count 224
measure: arm-1.load_frame.border.p50_us 1965.9
measure: arm-1.load_frame.border.p99_us 25308.2
measure: arm-1.load_frame.border.max_us 26404.7
measure: arm-1.load_frame.join.count 28
measure: arm-1.load_frame.join.p50_us 773.0
measure: arm-1.load_frame.join.max_us 67442.7
measure: arm-1.quiet_frame.count 1788
measure: arm-1.quiet_frame.p50_us 1641.4
measure: arm-1.quiet_frame.p99_us 2408.3
measure: arm-1.quiet_frame.max_us 2788.7
measure: arm-1.large_read.p50_us 337.9
measure: arm-1.pack shown cold
measure: arm-1.drawn.max_us 217083.5
measure: arm-1.caller.join.max_us 26370.8
measure: arm-2.read_frame.border.p90_us 2176.9
measure: arm-2.read_frame.border.count 41
measure: arm-2.read_frame.border.p50_us 1080.7
measure: arm-2.read_frame.border.max_us 2352.2
measure: arm-2.read_frame.join.count 1
measure: arm-2.read_frame.join.p50_us 1487.1
measure: arm-2.read_frame.join.max_us 1487.1
measure: arm-2.load_frame.border.count 224
measure: arm-2.load_frame.border.p50_us 2148.6
measure: arm-2.load_frame.border.p99_us 25212.7
measure: arm-2.load_frame.border.max_us 25939.9
measure: arm-2.load_frame.join.count 28
measure: arm-2.load_frame.join.p50_us 962.8
measure: arm-2.load_frame.join.max_us 68457.2
measure: arm-2.quiet_frame.count 1788
measure: arm-2.quiet_frame.p50_us 1575.9
measure: arm-2.quiet_frame.p99_us 2358.1
measure: arm-2.quiet_frame.max_us 2605.9
measure: arm-2.large_read.p50_us 365.9
measure: arm-2.pack shown cold
measure: arm-2.drawn.max_us 217159.0
measure: arm-2.caller.join.max_us 20832.3
measure: arm-3.read_frame.border.p90_us 1818.2
measure: arm-3.read_frame.border.count 38
measure: arm-3.read_frame.border.p50_us 1058.8
measure: arm-3.read_frame.border.max_us 2209.0
measure: arm-3.read_frame.join.count 1
measure: arm-3.read_frame.join.p50_us 1220.8
measure: arm-3.read_frame.join.max_us 1220.8
measure: arm-3.load_frame.border.count 224
measure: arm-3.load_frame.border.p50_us 2138.2
measure: arm-3.load_frame.border.p99_us 25813.2
measure: arm-3.load_frame.border.max_us 26550.8
measure: arm-3.load_frame.join.count 28
measure: arm-3.load_frame.join.p50_us 1138.8
measure: arm-3.load_frame.join.max_us 69565.8
measure: arm-3.quiet_frame.count 1788
measure: arm-3.quiet_frame.p50_us 1625.8
measure: arm-3.quiet_frame.p99_us 2298.2
measure: arm-3.quiet_frame.max_us 5821.9
measure: arm-3.large_read.p50_us 382.9
measure: arm-3.pack shown cold
measure: arm-3.drawn.max_us 217081.1
measure: arm-3.caller.join.max_us 19049.6
measure: arm-4.read_frame.border.p90_us 1921.9
measure: arm-4.read_frame.border.count 42
measure: arm-4.read_frame.border.p50_us 1115.8
measure: arm-4.read_frame.border.max_us 2131.8
measure: arm-4.read_frame.join.count 2
measure: arm-4.read_frame.join.p50_us 1441.1
measure: arm-4.read_frame.join.max_us 1441.1
measure: arm-4.load_frame.border.count 224
measure: arm-4.load_frame.border.p50_us 2121.0
measure: arm-4.load_frame.border.p99_us 25414.4
measure: arm-4.load_frame.border.max_us 27004.0
measure: arm-4.load_frame.join.count 28
measure: arm-4.load_frame.join.p50_us 754.2
measure: arm-4.load_frame.join.max_us 69238.5
measure: arm-4.quiet_frame.count 1788
measure: arm-4.quiet_frame.p50_us 1657.8
measure: arm-4.quiet_frame.p99_us 2366.2
measure: arm-4.quiet_frame.max_us 2536.7
measure: arm-4.large_read.p50_us 75.6
measure: arm-4.drawn.max_us 216948.9
measure: arm-4.caller.join.max_us 16380.1
measure: arm-5.read_frame.border.p90_us 1930.8
measure: arm-5.read_frame.border.count 39
measure: arm-5.read_frame.border.p50_us 1124.9
measure: arm-5.read_frame.border.max_us 2258.4
measure: arm-5.read_frame.join.count 1
measure: arm-5.read_frame.join.p50_us 1402.7
measure: arm-5.read_frame.join.max_us 1402.7
measure: arm-5.load_frame.border.count 224
measure: arm-5.load_frame.border.p50_us 2017.0
measure: arm-5.load_frame.border.p99_us 25620.4
measure: arm-5.load_frame.border.max_us 25820.5
measure: arm-5.load_frame.join.count 28
measure: arm-5.load_frame.join.p50_us 720.0
measure: arm-5.load_frame.join.max_us 69818.6
measure: arm-5.quiet_frame.count 1788
measure: arm-5.quiet_frame.p50_us 1671.3
measure: arm-5.quiet_frame.p99_us 2293.7
measure: arm-5.quiet_frame.max_us 2416.6
measure: arm-5.large_read.p50_us 75.2
measure: arm-5.drawn.max_us 218321.9
measure: arm-5.caller.join.max_us 15799.0
measure: arm-6.read_frame.border.p90_us 1850.3
measure: arm-6.read_frame.border.count 39
measure: arm-6.read_frame.border.p50_us 1043.4
measure: arm-6.read_frame.border.max_us 2219.2
measure: arm-6.read_frame.join.count 1
measure: arm-6.read_frame.join.p50_us 1534.5
measure: arm-6.read_frame.join.max_us 1534.5
measure: arm-6.load_frame.border.count 224
measure: arm-6.load_frame.border.p50_us 2090.7
measure: arm-6.load_frame.border.p99_us 25883.9
measure: arm-6.load_frame.border.max_us 27538.0
measure: arm-6.load_frame.join.count 28
measure: arm-6.load_frame.join.p50_us 983.0
measure: arm-6.load_frame.join.max_us 70133.6
measure: arm-6.quiet_frame.count 1788
measure: arm-6.quiet_frame.p50_us 1697.6
measure: arm-6.quiet_frame.p99_us 2273.9
measure: arm-6.quiet_frame.max_us 2499.5
measure: arm-6.large_read.p50_us 79.6
measure: arm-6.drawn.max_us 217056.0
measure: arm-6.caller.join.max_us 23217.2
measure: arm-7.read_frame.border.p90_us 1953.3
measure: arm-7.read_frame.border.count 41
measure: arm-7.read_frame.border.p50_us 1013.0
measure: arm-7.read_frame.border.max_us 2147.3
measure: arm-7.read_frame.join.count 0
measure: arm-7.load_frame.border.count 224
measure: arm-7.load_frame.border.p50_us 2054.3
measure: arm-7.load_frame.border.p99_us 25740.2
measure: arm-7.load_frame.border.max_us 26183.1
measure: arm-7.load_frame.join.count 28
measure: arm-7.load_frame.join.p50_us 698.7
measure: arm-7.load_frame.join.max_us 68181.2
measure: arm-7.quiet_frame.count 1788
measure: arm-7.quiet_frame.p50_us 1631.5
measure: arm-7.quiet_frame.p99_us 2355.4
measure: arm-7.quiet_frame.max_us 7990.1
measure: arm-7.large_read.p50_us 355.2
measure: arm-7.pack shown cold
measure: arm-7.drawn.max_us 217185.2
measure: arm-7.caller.join.max_us 17866.8
measure: arm-8.read_frame.border.p90_us 565.9
measure: arm-8.read_frame.border.count 30
measure: arm-8.read_frame.border.p50_us 463.0
measure: arm-8.read_frame.border.max_us 754.7
measure: arm-8.read_frame.join.count 0
measure: arm-8.load_frame.border.count 224
measure: arm-8.load_frame.border.p50_us 916.3
measure: arm-8.load_frame.border.p99_us 9722.8
measure: arm-8.load_frame.border.max_us 10045.7
measure: arm-8.load_frame.join.count 28
measure: arm-8.load_frame.join.p50_us 549.0
measure: arm-8.load_frame.join.max_us 36081.3
measure: arm-8.quiet_frame.count 1788
measure: arm-8.quiet_frame.p50_us 416.8
measure: arm-8.quiet_frame.p99_us 682.8
measure: arm-8.quiet_frame.max_us 844.0
measure: arm-8.large_read.p50_us 327.9
measure: arm-8.pack shown cold
measure: arm-8.drawn.max_us 218730.5
measure: arm-8.caller.join.max_us 20833.3
measure: arm-9.read_frame.border.p90_us 590.3
measure: arm-9.read_frame.border.count 31
measure: arm-9.read_frame.border.p50_us 452.7
measure: arm-9.read_frame.border.max_us 689.2
measure: arm-9.read_frame.join.count 1
measure: arm-9.read_frame.join.p50_us 508.1
measure: arm-9.read_frame.join.max_us 508.1
measure: arm-9.load_frame.border.count 224
measure: arm-9.load_frame.border.p50_us 890.1
measure: arm-9.load_frame.border.p99_us 9672.1
measure: arm-9.load_frame.border.max_us 10034.8
measure: arm-9.load_frame.join.count 28
measure: arm-9.load_frame.join.p50_us 549.2
measure: arm-9.load_frame.join.max_us 36076.9
measure: arm-9.quiet_frame.count 1788
measure: arm-9.quiet_frame.p50_us 409.5
measure: arm-9.quiet_frame.p99_us 670.3
measure: arm-9.quiet_frame.max_us 843.1
measure: arm-9.large_read.p50_us 317.5
measure: arm-9.pack shown cold
measure: arm-9.drawn.max_us 218555.3
measure: arm-9.caller.join.max_us 20100.0
measure: rule.pool_size no result: arm 1's two passes are more than 0.25 ms apart
measure: rule.class within a second beside the competing read: utility stays
measure: rule.queue within a second: one FIFO queue stays
test io_pool::the_walks_reads_by_pool_and_class ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 112 filtered out; finished in 325.78s
```
