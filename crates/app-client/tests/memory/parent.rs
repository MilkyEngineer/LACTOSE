//! The process each test starts from: it cooks the world and packs it to disk, so that nothing
//! of the cook is in a reading, starts the measured process, and adds what only it can say:
//! the cooked bytes behind a reading by kind, what a kind's loader costs the heap, and the
//! child's footprint.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use lactose_app_client::rigs::WALKER;
use lactose_asset::{PackBuilder, RegionBaseline, RegionBaselineLoader, Storage};
use lactose_asset_api::{Asset, AssetId, CookedAsset, Loader};
use lactose_bundle::{RegionLayout, RegionLayoutLoader};
use lactose_core::ThreadClass;
use lactose_physics_api::CollisionMesh;
use lactose_renderer::{Mesh, MeshLoader};
use lactose_scene_gen::{Field, Walkers};

use crate::heap::factor;
use crate::kinds::{KINDS, loaders, name};
use crate::shared::on_metal;
use crate::timing::{enter, figure};
use crate::worlds::{ASSETS, BESIDE_PACK, SCENE_PACK, migrant_mesh};

/// The variable that makes a test the measured process, and names its packs' directory.
pub const PACKS: &str = "LACTOSE_MEMORY_PACKS";

/// The longest the measured process runs, which ends itself there: a tool that started it does
/// not end it when the tool itself is ended.
const CHILD_DEADLINE: Duration = Duration::from_secs(200);

/// The longest the parent waits for it.
const DEADLINE: Duration = Duration::from_secs(230);

/// The system's own tool that prints what its child held.
const TIME: &str = "/usr/bin/time";

type Cooked = BTreeMap<AssetId, CookedAsset>;

/// A cooked world: every asset its packs hold, those its rigs keep, and those the rows the
/// game gives a region name beside the region's own set, with that region.
pub struct Content {
    pub assets: Cooked,
    pub kept: Vec<AssetId>,
    pub rows: Option<(u64, Vec<AssetId>)>,
    /// The second pack's assets.
    pub beside: Vec<(AssetId, CookedAsset)>,
}

pub fn field(field: &Field) -> Content {
    let cooked = field.sources().expect("the field's sources");
    let sources = cooked.into_iter().map(|source| (source.path, source.bytes)).collect();
    let cooked = lactose_cook::cook_in_memory(&sources).expect("the field cooks");
    let assets: Cooked = cooked.into_iter().map(|(at, asset)| (at.id, asset)).collect();
    Content { assets, kept: Vec::new(), rows: None, beside: Vec::new() }
}

/// `streaming`, with the migrant's mesh at another version in its second pack.
pub fn streaming() -> Content {
    let mut content = field(&Field::streaming());
    let mesh = &content.assets[&migrant_mesh()];
    let dependencies = mesh.header.dependencies();
    let mut later = MeshLoader.load(&mesh.bytes, dependencies).expect("the cook's mesh");
    later.radius *= 1.5;
    let later = CookedAsset::new::<Mesh>(later.encode(), dependencies.iter().copied());
    content.beside.push((migrant_mesh(), later));
    content
}

/// `walkers`, with its simulation assets in its second pack.
pub fn walkers() -> Content {
    let ids = |cooked: Vec<(lactose_cook::Published, CookedAsset)>| {
        cooked.into_iter().map(|(at, asset)| (at.id, asset)).collect::<Vec<_>>()
    };
    let beside = ids(Walkers::sim_assets().expect("the walker's simulation assets"));
    let mut assets: Cooked = ids(Walkers::cook().expect("the scene cooks")).into_iter().collect();
    assets.extend(beside.iter().cloned());
    let kept = std::iter::once(&WALKER.skeleton).chain(WALKER.clips);
    let kept = kept.map(|name| AssetId::from_name(name)).collect();
    let named = [WALKER.machine, WALKER.mesh].map(AssetId::from_name);
    Content { assets, kept, rows: Some((Walkers::region(), named.to_vec())), beside }
}

/// Removes its directory, and the one of its name where no other process has one there.
struct Directory(PathBuf);

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        let _ = self.0.parent().map(std::fs::remove_dir);
    }
}

/// Makes the calling test the measured process where the parent named it one, and otherwise
/// its parent: `world` in a process of its own over the packs of `cook`'s content.
pub fn measure(test: &str, section: &str, cook: fn() -> Content, world: fn(&Path)) {
    if let Some(packs) = std::env::var_os(PACKS) {
        // The harness may have begun a line with the test's name.
        println!();
        end_by(CHILD_DEADLINE);
        world(packs.as_ref());
        return;
    }
    let begun = Instant::now();
    let content = cook();
    let at = Path::new(env!("CARGO_TARGET_TMPDIR")).join("memory").join(section);
    let dir = Directory(at.join(std::process::id().to_string()));
    std::fs::create_dir_all(&dir.0).expect("the packs' directory");
    let beside: BTreeSet<_> = content.beside.iter().map(|(id, _)| *id).collect();
    let later = content.beside.iter().any(|(id, asset)| content.assets[id].bytes != asset.bytes);
    let first = content.assets.iter().filter(|(id, _)| later || !beside.contains(id));
    let pack_bytes = write(&dir.0.join(SCENE_PACK), first);
    if !content.beside.is_empty() {
        let beside = content.beside.iter().map(|(id, asset)| (id, asset));
        write(&dir.0.join(BESIDE_PACK), beside);
    }
    let ids: String = content.assets.keys().map(|id| format!("{}\n", id.to_bits())).collect();
    std::fs::write(dir.0.join(ASSETS), ids).expect("the assets are listed");
    figure(&format!("{section}.pack_bytes"), pack_bytes);
    figure(&format!("{section}.cook_s"), format!("{:.1}", begun.elapsed().as_secs_f64()));

    let begun = Instant::now();
    let (command, footprint) = again(test, &dir.0);
    let said = finishes(command);
    figure(
        &format!("{section}.measured_process_s"),
        format!("{:.1}", begun.elapsed().as_secs_f64()),
    );
    match footprint {
        Ok(()) => {
            let held = Held::said(&said.stderr).expect("what the tool prints");
            figure(&format!("{section}.footprint.maximum_resident_bytes"), held.resident);
            figure(&format!("{section}.footprint.peak_bytes"), held.footprint);
        }
        Err(why) => figure(&format!("{section}.footprint"), format!("not read: {why}")),
    }
    drop(dir);
    by_kind(section, &content, &said.stdout);
    factors(section, &content.assets);
}

fn write<'a>(path: &Path, assets: impl Iterator<Item = (&'a AssetId, &'a CookedAsset)>) -> usize {
    let mut pack = PackBuilder::new();
    for (id, asset) in assets {
        pack.add(*id, asset, Storage::Raw).expect("an asset once");
    }
    let bytes = pack.finish().expect("a pack");
    std::fs::write(path, &bytes).expect("the pack is written");
    bytes.len()
}

// ---- The measured process ----

/// Ends the process where it still runs after `deadline`.
fn end_by(deadline: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(deadline);
        eprintln!("the measured process passed its deadline of {deadline:?}");
        std::process::exit(1);
    });
}

/// This binary again, alone at `test` over the packs of `packs`: under [`TIME`] where that can
/// say what it held, and otherwise as it is, with the reason.
fn again(test: &str, packs: &Path) -> (Command, Result<(), &'static str>) {
    let this = std::env::current_exe().expect("this binary's path");
    let timed = if !cfg!(target_os = "macos") {
        Err("no tool of this host's was chosen to read a child's footprint")
    } else if !on_metal() {
        // The system's tools drop the `DYLD_` variables the Vulkan loader is found by.
        Err(
            "the system's tool starts its child without the variables the Vulkan loader is found by",
        )
    } else if !Path::new(TIME).exists() {
        Err("the system's tool is not there")
    } else {
        Ok(())
    };
    let mut command = if timed.is_ok() { under_time(&this) } else { Command::new(&this) };
    // The harness names a test at the crate's root by its name alone.
    command.args(["--exact", test, "--include-ignored", "--nocapture"]).env(PACKS, packs);
    (command, timed)
}

/// `program` under [`TIME`], which prints what it held on its standard error once it ends.
pub fn under_time(program: &Path) -> Command {
    let mut command = Command::new(TIME);
    command.arg("-l").arg(program);
    command
}

/// What a child printed.
pub struct Said {
    pub stdout: String,
    pub stderr: String,
}

/// Runs a child within [`DEADLINE`], forwards what it said, and fails unless it ended well.
pub fn finishes(mut command: Command) -> Said {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the measured process starts");
    let read = |mut pipe: Box<dyn Read + Send>| {
        let (read, reader) = mpsc::channel();
        std::thread::spawn(move || {
            let mut output = Vec::new();
            let _ = pipe.read_to_end(&mut output);
            let _ = read.send(String::from_utf8_lossy(&output).into_owned());
        });
        reader
    };
    let stdout = read(Box::new(child.stdout.take().expect("piped")));
    let stderr = read(Box::new(child.stderr.take().expect("piped")));
    let begun = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("the child is waited for") {
            break Some(status);
        }
        if begun.elapsed() >= DEADLINE {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    // A process the child started may keep the pipe.
    let bound = Duration::from_secs(10);
    let stdout = stdout.recv_timeout(bound).expect("standard output held open");
    let stderr = stderr.recv_timeout(bound).expect("standard error held open");
    print!("{stdout}");
    eprint!("{stderr}");
    let status = status.unwrap_or_else(|| panic!("the child passed {DEADLINE:?}"));
    assert!(status.success(), "the child ended with {status}");
    Said { stdout, stderr }
}

/// What [`TIME`] says its child held.
#[derive(Debug)]
pub struct Held {
    pub resident: u64,
    pub footprint: u64,
}

impl Held {
    /// The two figures among the tool's lines, each a count and its name.
    pub fn said(stderr: &str) -> Option<Self> {
        let of = |name: &str| {
            let mut lines = stderr.lines().rev().filter_map(|line| line.trim().split_once(' '));
            lines.find(|(_, named)| named.trim() == name)?.0.parse().ok()
        };
        Some(Self {
            resident: of("maximum resident set size")?,
            footprint: of("peak memory footprint")?,
        })
    }
}

#[test]
fn the_tools_two_figures_are_read_by_their_names() {
    let said = [
        "        6.61 real         1.20 user         0.40 sys",
        "           123338752  maximum resident set size",
        "                   0  average shared memory size",
        "           357647296  peak memory footprint",
    ];
    let held = Held::said(&said.join("\n")).expect("both figures");
    assert_eq!((held.resident, held.footprint), (123_338_752, 357_647_296));
    assert!(Held::said(said[0]).is_none());
}

// ---- The cooked bytes behind a reading ----

/// The set of every asset the store keeps while it holds `regions`: the layout, what the rigs
/// ask for, each region's baseline and what its set and its rows name, and all they depend on.
fn kept(content: &Content, regions: &BTreeSet<u64>) -> BTreeSet<AssetId> {
    let layout = &content.assets[&RegionLayout::ID];
    let layout = RegionLayoutLoader.load(&layout.bytes, &[]).expect("the cook's layout");
    let mut roots = content.kept.clone();
    roots.push(RegionLayout::ID);
    for entry in layout.entries().iter().filter(|entry| regions.contains(&entry.region)) {
        let baseline = RegionBaseline::id(entry.baseline);
        let cooked = &content.assets[&baseline];
        let cooked = RegionBaselineLoader.load(&cooked.bytes, &[]).expect("the cook's baseline");
        roots.push(baseline);
        roots.extend(cooked.baseline().assets().iter());
    }
    if let Some((_, named)) = content.rows.as_ref().filter(|(region, _)| regions.contains(region)) {
        roots.extend(named);
    }
    let mut kept = BTreeSet::new();
    while let Some(id) = roots.pop() {
        if kept.insert(id) {
            roots.extend(content.assets[&id].header.dependencies());
        }
    }
    kept
}

/// Holds the store's own count at each reading to the cooked world's sum over the regions
/// loaded then, and prints the cooked bytes of each kind the store had published at `Asset`'s
/// peak, with what it charged beyond them.
fn by_kind(section: &str, content: &Content, said: &str) {
    let print =
        |name: &dyn Display, value: &dyn Display| figure(&format!("{section}.{name}"), value);
    let value = |name: &str| {
        let line = format!("measure: {section}.{name} ");
        let mut lines = said.lines().filter_map(|said| said.strip_prefix(line.as_str()));
        lines.next().unwrap_or_else(|| panic!("the measured process prints {section}.{name}"))
    };
    let bytes = |ids: &BTreeSet<AssetId>| -> u64 {
        ids.iter().map(|id| content.assets[id].bytes.len() as u64).sum()
    };
    let resident = value("asset.resident_bytes").trim_matches(['[', ']']).split(", ");
    let mut resident = resident.map(|bytes| bytes.parse::<u64>().expect("a count of bytes"));
    let mut readings = 0;
    for line in said.lines().filter_map(|line| line.strip_prefix("held: ")) {
        let (at, regions) = line.split_once(' ').expect("a reading and its regions");
        let regions = regions.split(',').filter(|id| !id.is_empty());
        let regions = regions.map(|id| id.parse().expect("a region's ID")).collect();
        let resident = resident.next().expect("a count a reading");
        let kept = bytes(&kept(content, &regions));
        assert_eq!(kept, resident, "{section}: the assets the store keeps at {at}");
        readings += 1;
    }
    assert!(readings > 0 && resident.next().is_none(), "every reading is summed");

    let mut published = said.lines().filter_map(|line| line.strip_prefix("published: "));
    let published = published.next().expect("the assets published at the peak").split(',');
    let published: BTreeSet<_> =
        published.map(|id| AssetId::from_bits(id.parse().expect("an asset's ID"))).collect();
    for kind in KINDS {
        let mut of_kind = published.clone();
        of_kind.retain(|id| name(content.assets[id].header.kind()) == kind);
        if !of_kind.is_empty() {
            print(&format_args!("asset.at_tag_peak.{kind}.assets"), &of_kind.len());
            print(&format_args!("asset.at_tag_peak.{kind}.cooked_bytes"), &bytes(&of_kind));
        }
    }
    let charged: i64 = value("asset.at_tag_peak.charged_bytes").parse().expect("a count");
    let sum = bytes(&published) as i64;
    print(&"asset.at_tag_peak.cooked_bytes", &sum);
    print(&"asset.at_tag_peak.charged_beside_them", &(charged - sum));
}

/// Prints, for each kind the world holds, the heap its largest asset takes and keeps beside
/// its cooked bytes.
fn factors(section: &str, assets: &Cooked) {
    // A loader checks its thread's floating-point mode in a debug build (D174).
    enter(ThreadClass::Background);
    for (kind, loader) in loaders() {
        let of_kind = assets.iter().filter(|(_, asset)| asset.header.kind() == loader.kind());
        let Some((id, asset)) = of_kind.max_by_key(|(_, asset)| asset.bytes.len()) else {
            continue;
        };
        let factor = factor(&loader, *id, asset);
        let print = |name: &str, value: &dyn Display| {
            figure(&format!("{section}.kind.{kind}.{name}"), value);
        };
        let ratio = |bytes: u64| format!("{:.2}", bytes as f64 / factor.cooked as f64);
        if loader.kind() == CollisionMesh::KIND {
            // Its build works in memory it gives back, for milliseconds a call.
            assert!(factor.most > factor.held, "{kind}: the most a call held is sampled");
        }
        print("cooked_bytes", &factor.cooked);
        print("held_bytes", &factor.held);
        print("most_bytes", &factor.most);
        print("held_factor", &ratio(factor.held));
        print("most_factor", &ratio(factor.most));
        print("calls", &factor.calls);
    }
}
