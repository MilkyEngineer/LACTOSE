//! What the allocator says: the live bytes of every tag, their peaks as a thread samples
//! them, and what a kind's loader takes and keeps.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lactose_asset::Store;
use lactose_asset_api::{
    AssetCatalog, AssetId, AssetResidency, CookedAsset, ErasedLoader, ResidencyStats,
};
use lactose_core::AllocTag;

use crate::ALLOCATOR;

/// A figure of each tag, by the tag's index.
pub type ByTag = [u64; AllocTag::COUNT];

/// The live bytes of each tag now.
pub fn live() -> ByTag {
    AllocTag::ALL.map(probe)
}

/// The live bytes under one tag: the probe a world of these is given (`HostProbe`), as the
/// client's binary gives its own.
pub fn probe(tag: AllocTag) -> u64 {
    ALLOCATOR.stats(tag).live_bytes as u64
}

/// The tags something was ever allocated under. The rest are set by nothing in the process,
/// and a zero of theirs is no reading.
pub fn set_tags() -> Vec<AllocTag> {
    let set = |tag: &AllocTag| ALLOCATOR.stats(*tag).total_allocations > 0;
    AllocTag::ALL.into_iter().filter(set).collect()
}

// ---- The peaks ----

/// How long the sampler sleeps between two samples. The system may sleep it longer: the file
/// gives the mean and the longest it saw.
const PERIOD: Duration = Duration::from_micros(200);

/// The most a tag held at any sample, and the step it was sampled in.
#[derive(Clone, Copy, Default)]
pub struct Most {
    pub bytes: u64,
    pub step: u32,
}

impl Most {
    /// The highest of the samples and of `readings`, which are samples too: one may fall
    /// between two of the sampler's.
    pub fn beside(self, readings: impl IntoIterator<Item = u64>) -> u64 {
        readings.into_iter().fold(self.bytes, u64::max)
    }
}

/// The least a region's budget under a tag must be for a load to start with `regions` resident
/// and `live` bytes under it: those above `floor`, over the regions and the one that starts
/// (`crates/app/README.md`, "Streaming", *Budgets*).
pub fn quotient(live: u64, floor: u64, regions: usize) -> u64 {
    live.saturating_sub(floor).div_ceil(regions as u64 + 1)
}

/// What a [`Sampler`] saw.
pub struct Peaks {
    pub by_tag: [Most; AllocTag::COUNT],
    /// The most of every tag's bytes together, and each tag's then.
    pub sum: Most,
    pub sum_split: ByTag,
    /// The assets the store had published as `Asset`'s peak was seen, and its own counts then.
    pub published: Vec<AssetId>,
    pub store: ResidencyStats,
    pub samples: u64,
    pub mean_gap: Duration,
    pub longest_gap: Duration,
}

/// A thread that reads every tag each [`PERIOD`] until it is stopped, and once more after.
pub struct Sampler {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Peaks>,
}

impl Sampler {
    /// Samples from now on, each sample put down to the step `step` holds. `assets` are the
    /// world's, of which it asks the store at each new peak of `Asset`.
    pub fn start(store: Arc<Store>, step: Arc<AtomicU32>, assets: Vec<AssetId>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let begun = Instant::now();
            let mut peaks = Peaks {
                by_tag: Default::default(),
                sum: Most::default(),
                sum_split: ByTag::default(),
                published: Vec::with_capacity(assets.len()),
                store: store.stats(),
                samples: 0,
                mean_gap: Duration::ZERO,
                longest_gap: Duration::ZERO,
            };
            let mut last = begun;
            loop {
                let ends = stopped.load(Ordering::Acquire);
                let (now, step) = (live(), step.load(Ordering::Acquire));
                for (tag, bytes) in now.into_iter().enumerate() {
                    if bytes > peaks.by_tag[tag].bytes {
                        peaks.by_tag[tag] = Most { bytes, step };
                        if tag == AllocTag::Asset as usize {
                            let published = |id: &AssetId| store.newest(*id).ready().is_some();
                            peaks.published.clear();
                            peaks.published.extend(assets.iter().copied().filter(published));
                            peaks.store = store.stats();
                        }
                    }
                }
                let sum = now.iter().sum();
                if sum > peaks.sum.bytes {
                    (peaks.sum, peaks.sum_split) = (Most { bytes: sum, step }, now);
                }
                peaks.samples += 1;
                peaks.longest_gap = peaks.longest_gap.max(last.elapsed());
                last = Instant::now();
                if ends {
                    peaks.mean_gap = begun.elapsed().div_f64(peaks.samples as f64);
                    return peaks;
                }
                std::thread::sleep(PERIOD);
            }
        });
        Self { stop, thread }
    }

    pub fn stop(self) -> Peaks {
        self.stop.store(true, Ordering::Release);
        self.thread.join().expect("the sampler")
    }
}

// ---- A kind's factor ----

/// The tag a kind's loader is called under. Nothing the engine ships sets it, so what is live
/// under it is that call's and no other's.
const ALONE: AllocTag = AllocTag::Tools;

/// The least calls of a loader, and the least time they take together: the most a call held is
/// sampled, and a call may be shorter than the gap between two samples.
const CALLS: u32 = 16;
const AT_LEAST: Duration = Duration::from_millis(200);

/// What one asset costs the heap beside its cooked bytes.
pub struct Factor {
    pub cooked: u64,
    /// The most that was live while the loader ran, the result among it: the most of any
    /// sample of any call.
    pub most: u64,
    /// What is live while the result is held.
    pub held: u64,
    pub calls: u32,
}

/// Calls `loader` alone on `asset`, on this thread under [`ALONE`], again and again while
/// another thread reads that tag in a loop.
///
/// Before each call nothing is live under the tag, each call keeps the same bytes, and
/// nothing is live once its result is dropped; a second loader under the tag breaks one of
/// the three.
pub fn factor(loader: &ErasedLoader, id: AssetId, asset: &CookedAsset) -> Factor {
    let live = || ALLOCATOR.stats(ALONE).live_bytes as u64;
    let (stop, most) = (AtomicBool::new(false), AtomicU64::new(0));
    let version = asset.version();
    let (mut held, mut calls) = (None, 0);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(Ordering::Acquire) {
                most.fetch_max(live(), Ordering::AcqRel);
            }
        });
        // Dropped on a panic too, which would otherwise leave the scope waiting for ever.
        let _ended = Ended(&stop);
        let begun = Instant::now();
        while calls < CALLS || begun.elapsed() < AT_LEAST {
            assert_eq!(live(), 0, "live under the tag before the call");
            let result = {
                let _alone = ALONE.scope();
                loader.load(id, version, &asset.header, &asset.bytes)
            };
            let now = live();
            assert_eq!(*held.get_or_insert(now), now, "each call keeps the same");
            drop(result.expect("a cooked asset loads"));
            calls += 1;
        }
    });
    assert_eq!(live(), 0, "live under the tag once the result is dropped");
    let held = held.expect("a call");
    let most = most.into_inner().max(held);
    Factor { cooked: asset.bytes.len() as u64, most, held, calls }
}

/// Raises its flag when it is dropped.
struct Ended<'a>(&'a AtomicBool);

impl Drop for Ended<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[test]
fn a_quotient_is_what_is_above_the_floor_over_the_regions_and_one() {
    assert_eq!(quotient(1_300, 100, 2), 400);
    assert_eq!(quotient(1_301, 100, 2), 401, "rounded up: 400 would refuse the start");
    assert_eq!(quotient(1_300, 100, 0), 1_200, "a first load");
    assert_eq!(quotient(99, 100, 2), 0, "below the floor");
}

#[test]
fn a_peak_is_the_highest_of_the_samples_and_the_readings() {
    let sampled = Most { bytes: 70, step: 3 };
    assert_eq!(sampled.beside([10, 60]), 70);
    assert_eq!(sampled.beside([10, 80, 60]), 80);
}
