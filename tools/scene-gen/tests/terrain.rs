//! The scene `terrain` (`README.md`, "The terrain"): the command writes its two files and
//! nothing else, the heights hold their bounds, and the scene cooks, from the directory the
//! command wrote and in memory, to each region's tile and a collision of the terrain alone.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use lactose_asset::RegionBaseline;
use lactose_asset_api::{AssetId, AssetSet, CookedAsset};
use lactose_bundle::{Baseline, RegionLayout};
use lactose_cook::{cook, cook_in_memory};
use lactose_io::{Io, IoConfig};
use lactose_physics_api::{DENSITY_EDGE, DENSITY_LIMIT, MeshSource, density_count};
use lactose_scene_gen::{SCENES, sources};
use lactose_task::Executor;
use lactose_terrain::HeightSource;

/// The heights file's path, which the scene source's `terrain` key names.
const HEIGHTS: &str = "terrain/heights.heightfield";

/// The heights the scene writes, decoded.
fn heights() -> HeightSource {
    let sources = sources("terrain").unwrap();
    let file = sources.iter().find(|source| source.path == HEIGHTS).expect("the heights file");
    HeightSource::decode(&file.bytes).unwrap()
}

/// A fresh directory below the test's target directory.
fn fresh(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scene-gen").join(name);
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("{} not removed: {error}", dir.display()),
    }
    dir
}

/// Runs the command for `terrain` into `dir`, and returns what it printed.
fn written(dir: &Path) -> Vec<String> {
    let run = Command::new(env!("CARGO_BIN_EXE_scene-gen")).arg("terrain").arg(dir).output();
    let run = run.expect("the command runs");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    String::from_utf8(run.stdout).unwrap().lines().map(str::to_owned).collect()
}

/// The command writes the scene source and the heights file, and nothing else, byte for
/// byte: 513 by 513 samples from (-256, -256), 1,052,704 bytes.
#[test]
fn the_command_writes_each_source_of_the_terrain() {
    assert!(SCENES.contains(&"terrain"));
    let dir = fresh("terrain-command");
    let printed = written(&dir);
    let expected = sources("terrain").unwrap();
    let paths: Vec<&str> = expected.iter().map(|source| source.path.as_str()).collect();
    assert_eq!(paths, ["terrain.scene", HEIGHTS]);
    assert_eq!(printed, paths);
    for source in &expected {
        let file = std::fs::read(dir.join(&source.path)).unwrap();
        assert!(file == source.bytes, "{}", source.path);
    }
    assert_eq!(std::fs::read_dir(dir.join("terrain")).unwrap().count(), 1, "the heights file");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "the scene source and `terrain`");
    assert_eq!(expected[1].bytes.len(), 1_052_704);
    let heights = heights();
    assert_eq!((heights.origin(), heights.extent()), ([-256, -256], [512, 512]));
}

/// Every height is within 13.25 m of zero, the amplitudes' sum, and no slope along an axis
/// between neighbouring samples is over 0.52, the bound of the octaves' greatest slopes.
#[test]
fn the_heights_hold_their_bounds() {
    let heights = heights();
    let row = heights.extent()[0] as usize + 1;
    let samples = heights.samples();
    let (mut highest, mut steepest) = (0.0f32, 0.0f32);
    for (index, &sample) in samples.iter().enumerate() {
        let magnitude = if sample < 0.0 { -sample } else { sample };
        highest = if magnitude > highest { magnitude } else { highest };
        let neighbours = [(index % row + 1 < row).then(|| index + 1), Some(index + row)];
        for next in neighbours.into_iter().flatten().filter(|&next| next < samples.len()) {
            let rise = samples[next] - sample;
            let rise = if rise < 0.0 { -rise } else { rise };
            steepest = if rise > steepest { rise } else { steepest };
        }
    }
    println!("the heights: within {highest} m of zero, a slope of at most {steepest}");
    assert!(highest <= 13.25, "{highest}");
    assert!(steepest <= 0.52, "{steepest}");
    // Noise of these octaves reaches a good part of its bounds.
    assert!(highest > 4.0 && steepest > 0.1, "{highest}, {steepest}");
}

/// The cooked assets of `sources`, by name.
fn by_name(cooked: Vec<(lactose_cook::Published, CookedAsset)>) -> BTreeMap<String, CookedAsset> {
    cooked.into_iter().map(|(published, asset)| (published.name, asset)).collect()
}

/// The scene cooks alike from the directory the command wrote and in memory, to the same
/// names, IDs and versions; each of the sixteen regions has its tile, `HeightSource::tile` of
/// the generated heights, in its asset set, and its collision, the tile's export alone, each
/// by its bytes, which the cook wrote after its density rule passed.
#[test]
fn the_generated_heights_cook() {
    let dir = fresh("terrain-cook");
    let sources_dir = dir.join("sources");
    written(&sources_dir);
    let executor = Executor::builder().frame_workers(1).background_workers(1).build().unwrap();
    let platform = executor.platform().as_ref();
    let io = Io::start(platform, IoConfig::for_platform(platform)).unwrap();
    let published = executor.block_on(cook(&io, &sources_dir, &dir.join("terrain.pack"), None));
    io.shutdown();
    executor.shutdown();
    let published = published.expect("the directory cooks");

    let held: BTreeMap<String, Vec<u8>> =
        sources("terrain").unwrap().into_iter().map(|s| (s.path, s.bytes)).collect();
    let in_memory = cook_in_memory(&held).expect("the sources cook in memory");
    let names: Vec<_> = in_memory.iter().map(|(published, _)| published.clone()).collect();
    assert_eq!(names, published);
    let assets = by_name(in_memory);

    let heights = heights();
    let layout = RegionLayout::decode(&assets[RegionLayout::NAME].bytes).unwrap();
    let mut cells: Vec<[i32; 2]> =
        layout.entries().iter().map(|entry| [entry.x, entry.y]).collect();
    cells.sort_unstable();
    let expected: Vec<[i32; 2]> = (-2..2).flat_map(|x| (-2..2).map(move |y| [x, y])).collect();
    assert_eq!(cells, expected);
    // A block, a tile, a collision and a baseline a region, and the layout.
    assert_eq!(published.len(), 4 * 16 + 1);
    for entry in layout.entries() {
        // `tile_name` and `collision_name` of the region, as their READMEs state them.
        let name = |ending: &str| format!("regions/{:016x}.{ending}", entry.region);
        let tile = heights.tile([entry.x, entry.y], 128).unwrap().expect("every region is covered");
        let cooked = &assets[&name("heights")];
        assert_eq!(cooked.bytes, tile.encode(), "the tile of ({}, {})", entry.x, entry.y);
        let mut bytes = Vec::new();
        tile.collision().encode(&mut bytes).unwrap();
        assert_eq!(assets[&name("collision")].bytes, bytes, "the terrain alone");

        let baseline =
            Baseline::decode(&assets[&RegionBaseline::name(entry.baseline)].bytes).unwrap();
        let set: AssetSet = ["block", "heights", "collision"]
            .map(|ending| AssetId::from_name(&name(ending)))
            .into_iter()
            .collect();
        assert_eq!(baseline.assets(), &set);
        assert!(baseline.archetypes().is_empty(), "no placement, no row");
    }
}

/// Verification row 306: the density count's time on each of the sixteen generated regions'
/// collisions, each timed alone, the median and the worst. It prints and asserts nothing: run
/// it with `--run-ignored only --no-capture`, at the dev profile and with `--release`.
#[test]
#[ignore = "a measurement: `--run-ignored only --no-capture`, and again with `--release`"]
fn the_density_count_times_each_region() {
    let heights = heights();
    let cells: Vec<[i32; 2]> = (-2..2).flat_map(|x| (-2..2).map(move |y| [x, y])).collect();
    let meshes: Vec<MeshSource> = cells
        .iter()
        .map(|&cell| heights.tile(cell, 128).unwrap().map(|tile| tile.collision()).unwrap())
        .collect();
    let mut times = Vec::new();
    for (cell, mesh) in cells.iter().zip(&meshes) {
        let start = Instant::now();
        let count = density_count(mesh, DENSITY_EDGE, DENSITY_LIMIT);
        let elapsed = start.elapsed();
        println!(
            "measure: density_count {cell:?} {:.1} ms, {} triangles, {} boxes",
            elapsed.as_secs_f64() * 1e3,
            mesh.triangles.len(),
            count.boxes
        );
        times.push(elapsed);
    }
    times.sort_unstable();
    let ms = |index: usize| times[index].as_secs_f64() * 1e3;
    let median = (ms(7) + ms(8)) / 2.0;
    println!("measure: density_count median {median:.1} ms, worst {:.1} ms", ms(15));
}
