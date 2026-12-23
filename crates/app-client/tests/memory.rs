//! `memory-m3` (`cargo xtask measure memory-m3`; `docs/results/README.md`): what the client
//! holds of host and device memory in three worlds that stream, `field-500k`, `walkers` on its
//! terrain and `streaming`, each in a process of its own.
//!
//! A binary of its own, since the worlds are read by `AllocTag`, which needs `TaggedAlloc` as
//! the process's allocator, and a binary has one (D150). Each test is a parent: it cooks and
//! packs its world to disk, then starts this binary again, alone at the same test, as the
//! measured process (`memory/parent.rs`). That one streams the packs through the client's own
//! render side on a device with no surface (`memory/stepped.rs`, `memory/worlds.rs`) and is
//! read by tag, by pool and by region each time the driver is settled. The measured process
//! holds no other world, and none of the cook.
//!
//! Each world runs under milestone 3's budgets (D194): the store's, the driver's with this
//! binary's allocator as its probe, a region's collision, and `ClientScene::CEILING`. Every
//! assertion is on a count, a set or an order, that nothing is refused under them among them.
//! A figure is asserted against no budget: each is printed beside its own.

#![forbid(unsafe_code)]

use lactose_core::TaggedAlloc;
use lactose_scene_gen::Field;

#[path = "../../renderer/tests/shared/mod.rs"]
mod shared;

#[allow(dead_code, reason = "the module as `integration` uses it; this target takes a part")]
mod support;
#[allow(dead_code, reason = "the module as `integration` uses it; this target takes a part")]
mod timing;

#[path = "memory/heap.rs"]
mod heap;
#[path = "memory/kinds.rs"]
mod kinds;
#[path = "memory/parent.rs"]
mod parent;
#[path = "memory/stepped.rs"]
mod stepped;
#[path = "memory/worlds.rs"]
mod worlds;

#[global_allocator]
static ALLOCATOR: TaggedAlloc = TaggedAlloc::system();

#[test]
#[ignore = "a measurement on a device: cargo xtask measure memory-m3"]
fn field_500k_streams_about_one_player() {
    parent::measure(
        "field_500k_streams_about_one_player",
        "field-500k",
        || parent::field(&Field::field_500k()),
        worlds::field_500k,
    );
}

#[test]
#[ignore = "a measurement on a device: cargo xtask measure memory-m3"]
fn the_walkers_cross_their_terrain() {
    parent::measure("the_walkers_cross_their_terrain", "walkers", parent::walkers, worlds::walkers);
}

#[test]
#[ignore = "a measurement on a device: cargo xtask measure memory-m3"]
fn a_migrant_widens_a_region_of_streaming() {
    parent::measure(
        "a_migrant_widens_a_region_of_streaming",
        "streaming",
        parent::streaming,
        worlds::streaming,
    );
}

/// The footprint read is the child's and not its parent's: this process holds far more than
/// the child, which is this binary listing its tests, ever does.
#[test]
#[cfg(target_os = "macos")]
fn the_footprint_read_is_the_childs() {
    const HELD: usize = 1 << 28;
    let held = vec![1_u8; HELD];
    let mut command = parent::under_time(&std::env::current_exe().expect("this binary's path"));
    command.arg("--list");
    let said = parent::finishes(command);
    let child = parent::Held::said(&said.stderr).expect("what the tool prints");
    assert_eq!(
        std::hint::black_box(&held).iter().map(|&byte| usize::from(byte)).sum::<usize>(),
        HELD
    );
    assert!(child.resident > 0 && child.footprint > 0, "{child:?}");
    assert!(child.resident < HELD as u64 / 2 && child.footprint < HELD as u64 / 2, "{child:?}");
}
