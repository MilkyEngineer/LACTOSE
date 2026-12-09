//! Row 138's measurement, ignored: the peaks of `AllocTag::Io` and `AllocTag::Asset` while
//! a set loads under a window, beside `ResidencyStats::in_flight_peak` and `charged_peak`,
//! and again under a loop of holds and releases that cancels loads in flight. Run it in
//! release with `cargo nextest run -p lactose-asset --release --test memory --run-ignored
//! only --no-capture`. The process's allocator counts by tag, which assumes one process per
//! test, as nextest runs them; the peaks are sampled by a thread that reads the counters
//! in a loop, so a peak shorter than one of its reads can be missed.

#![forbid(unsafe_code)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::*;
use lactose_asset::Storage;
use lactose_asset_api::{AssetId, AssetResidency, AssetSet, CookedAsset, LoadPriority};
use lactose_core::{AllocTag, TaggedAlloc};

#[global_allocator]
static ALLOCATOR: TaggedAlloc = TaggedAlloc::system();

const NOW: LoadPriority = LoadPriority(0);
const MIB: u64 = 1024 * 1024;

/// Samples the live bytes of `AllocTag::Io` and `AllocTag::Asset` until stopped, and once
/// more after: the largest of each above what it was at the start, and the samples taken.
struct Sampler {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<([usize; 2], u64)>,
}

impl Sampler {
    fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let live = || {
                let of = |tag| ALLOCATOR.stats(tag).live_bytes;
                [of(AllocTag::Io), of(AllocTag::Asset)]
            };
            let start = live();
            let (mut peaks, mut samples) = ([0; 2], 0);
            loop {
                let last = stopped.load(Ordering::SeqCst);
                let now = live();
                for at in 0..2 {
                    peaks[at] = peaks[at].max(now[at].saturating_sub(start[at]));
                }
                samples += 1;
                if last {
                    return (peaks, samples);
                }
            }
        });
        Self { stop, thread }
    }

    fn stop(self) -> ([usize; 2], u64) {
        self.stop.store(true, Ordering::SeqCst);
        self.thread.join().unwrap()
    }
}

/// Cooked content of `len` bytes, about half of it compressible.
fn content(seed: u64, len: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state as u8) & 0x0F
        })
        .collect()
}

#[test]
#[ignore = "a measurement: `--release --run-ignored only --no-capture`"]
fn the_io_and_asset_peaks_beside_the_windows() {
    const MEMBERS: usize = 32;
    for storage in [Storage::Raw, Storage::Zstd { level: 3 }] {
        let env = Env::with_background_workers("memory_peaks", 4).unchecked();
        let (loaders, _) = test_loaders();
        let store = env.store(loaders);
        let assets: Vec<(AssetId, CookedAsset)> = (0..MEMBERS)
            .map(|at| (id(&format!("member {at}")), text(&content(at as u64, MIB as usize), [])))
            .collect();
        let path = env.pack(&assets, storage);
        env.mount(&store, path).unwrap();
        let set: AssetSet = assets.iter().map(|(asset, _)| *asset).collect();
        window(&store, 4 * MIB);

        // The set loaded and unloaded five times: the largest peaks.
        let (mut peaks, mut samples) = ([0; 2], 0);
        for _ in 0..5 {
            let sampler = Sampler::start();
            let held = store.hold(&set, NOW);
            env.settle(&store);
            let (seen, taken) = sampler.stop();
            peaks = [peaks[0].max(seen[0]), peaks[1].max(seen[1])];
            samples += taken;
            store.release(held).unwrap();
            env.settle(&store);
        }
        let now = stats(&store);
        println!(
            "{storage:?}, {MEMBERS} members of 1 MiB, window 4 MiB, loaded 5 times: AllocTag::Io \
             peak {:.2} MiB, AllocTag::Asset peak {:.2} MiB ({samples} samples); in_flight_peak \
             {:.2} MiB, charged_peak {:.2} MiB",
            peaks[0] as f64 / MIB as f64,
            peaks[1] as f64 / MIB as f64,
            now.in_flight_peak as f64 / MIB as f64,
            now.charged_peak as f64 / MIB as f64,
        );

        // Holds released at once, each cancelling the loads it started.
        let sampler = Sampler::start();
        for _ in 0..50 {
            let held = store.hold(&set, NOW);
            std::thread::yield_now();
            store.release(held).unwrap();
        }
        env.settle(&store);
        let ([io, asset], samples) = sampler.stop();
        let now = stats(&store);
        println!(
            "{storage:?}, 50 holds released at once: AllocTag::Io peak {:.2} MiB, \
             AllocTag::Asset peak {:.2} MiB ({samples} samples); in_flight_peak {:.2} MiB, \
             cancelled {}",
            io as f64 / MIB as f64,
            asset as f64 / MIB as f64,
            now.in_flight_peak as f64 / MIB as f64,
            now.cancelled,
        );
        env.shutdown();
    }
}
