//! The binary over a cooked directory (`lactose-app`'s README, "Streaming", the headless
//! binary): run with `--packs` and `--region` over a directory written with `PackBuilder`,
//! it exits 0 and its second line on stdout counts at least one region entered.

use std::fs;
use std::path::{Path, PathBuf};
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

/// The binary run for `ticks` paced ticks over the packs in `dir`, player 1 joining region
/// 5, held to exit 0: its second line on stdout and the count of regions entered there.
fn streamed(dir: &Path, ticks: &str) -> (String, u64) {
    let output = Command::new(BINARY)
        .args(["--packs".as_ref(), dir.as_os_str(), "--region".as_ref(), "5".as_ref()])
        .arg(ticks)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{}\n{stdout}\n{stderr}", output.status);
    let line = stdout.lines().nth(1).unwrap_or_else(|| panic!("a second line: {stdout}"));
    let entered = line
        .split_once(" regions entered")
        .and_then(|(entered, _)| entered.parse().ok())
        .unwrap_or_else(|| panic!("the count of regions entered: {line}"));
    (line.to_owned(), entered)
}

/// The binary's ticks are paced by the clock and the regions load beside them, on workers a
/// loaded machine may not run in time, so no count of ticks states how long a load takes.
/// Half a second is many times what a quiet machine needs; where no region entered in it,
/// the binary runs again for ten seconds, and that run's count is the one asserted.
#[test]
fn a_run_over_packs_streams_the_joined_region() {
    let dir = cooked();
    let (mut line, mut entered) = streamed(&dir, "30");
    if entered == 0 {
        eprintln!("run again for 600 ticks, after 30 ended with: {line}");
        (line, entered) = streamed(&dir, "600");
    }
    assert!(entered >= 1, "{line}");
    let _ = fs::remove_dir_all(&dir);
}
