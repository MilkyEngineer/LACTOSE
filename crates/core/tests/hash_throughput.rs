//! The throughput of the one-shot `xxh64` against the reference crate's (`README.md`, "Hash
//! throughput"): 64 B, 4 KiB, 1 MiB and 64 MiB of incompressible bytes, each the median of
//! 101 samples, a sample being enough calls to fill a quarter of a mebibyte or one call of the
//! input, whichever is more. Asserts the two agree on every input; figures are printed, never
//! asserted. By hand, on a quiet machine, with `uptime` before and after:
//! `cargo nextest run -p lactose-core --release --test hash_throughput --run-ignored only
//! --no-capture`.

#![forbid(unsafe_code)]
#![deny(clippy::modulo_arithmetic)]

use std::hint::black_box;
use std::time::Duration;

const SIZES: [(&str, usize); 4] =
    [("64B", 64), ("4KiB", 4 << 10), ("1MiB", 1 << 20), ("64MiB", 64 << 20)];
const SAMPLES: usize = 101;
const SAMPLE_BYTES: usize = 256 << 10;

#[expect(clippy::disallowed_types, reason = "a measurement: printed, never asserted")]
fn timed(work: impl FnOnce()) -> Duration {
    let start = std::time::Instant::now();
    work();
    start.elapsed()
}

/// The median rate, in gigabytes (10^9) a second, of `hash` over `data`.
fn median_gbps(data: &[u8], hash: fn(&[u8], u64) -> u64) -> f64 {
    let calls = SAMPLE_BYTES.div_ceil(data.len());
    let mut spans: Vec<Duration> = (0..SAMPLES)
        .map(|_| {
            timed(|| {
                for _ in 0..calls {
                    black_box(hash(black_box(data), black_box(0)));
                }
            })
        })
        .collect();
    spans.sort();
    (calls * data.len()) as f64 / spans[SAMPLES / 2].as_secs_f64() / 1e9
}

#[test]
#[ignore = "a measurement: `--run-ignored only --release --no-capture`"]
fn xxh64_against_the_reference() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let data: Vec<u8> = (0..SIZES[3].1)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect();
    for (name, size) in SIZES {
        let data = &data[..size];
        assert_eq!(lactose_core::xxh64(data, 0), xxhash_rust::xxh64::xxh64(data, 0), "{name}");
        let core = median_gbps(data, lactose_core::xxh64);
        let reference = median_gbps(data, xxhash_rust::xxh64::xxh64);
        println!("measure: xxh64_gbps.{name} {core:.2} (reference {reference:.2})");
    }
}
