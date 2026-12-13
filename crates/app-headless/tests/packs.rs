//! The binary over a cooked directory (`lactose-app`'s README, "Streaming", the headless
//! binary): run with `--packs` and `--region` over a directory written with `PackBuilder`,
//! it exits 0 and its second line on stdout counts at least one region entered.

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use lactose_asset::{PackBuilder, RegionBaseline, Storage};
use lactose_asset_api::AssetSet;
use lactose_bundle::{Baseline, LayoutEntry, RegionLayout};

const BINARY: &str = env!("CARGO_BIN_EXE_lactose-app-headless");

/// A cooked directory of one pack: a 3 by 3 layout of regions `1 + y * 3 + x` over one
/// empty baseline.
fn cooked() -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("lactose-app-headless-packs-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let baseline = Baseline::from_rows(AssetSet::new(), [], []).unwrap();
    let entries = (0..9).map(|n| LayoutEntry {
        region: 1 + n,
        x: i32::try_from(n % 3).unwrap(),
        y: i32::try_from(n / 3).unwrap(),
        seed: 1 + n,
        baseline: baseline.content_hash(),
    });
    let layout = RegionLayout::from_entries(entries.collect::<Vec<_>>()).unwrap();
    let mut pack = PackBuilder::new();
    for (id, cooked) in [RegionBaseline::cook(&baseline), layout.cook()] {
        pack.add(id, &cooked, Storage::Raw).unwrap();
    }
    fs::write(dir.join("content.pack"), pack.finish().unwrap()).unwrap();
    dir
}

#[test]
fn a_run_over_packs_streams_the_joined_region() {
    let dir = cooked();
    let output = Command::new(BINARY)
        .args(["--packs".as_ref(), dir.as_os_str(), "--region".as_ref(), "5".as_ref()])
        .arg("30")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{}\n{stdout}\n{stderr}", output.status);
    let streamed = stdout.lines().nth(1).unwrap_or_else(|| panic!("a second line: {stdout}"));
    let entered: u64 = streamed
        .split_once(" regions entered")
        .and_then(|(entered, _)| entered.parse().ok())
        .unwrap_or_else(|| panic!("the count of regions entered: {streamed}"));
    assert!(entered >= 1, "{streamed}");
    let _ = fs::remove_dir_all(&dir);
}
