//! The headless binary (architecture section 2, "app-headless"): the executor, the IO pool
//! and one server world built from the game's registrations, run for a bounded number of
//! ticks at tick rate from a spawned timer root, the hash printed, the world optionally
//! saved, everything shut down in order. `main` is `crates/app/tests/headless.rs`, section
//! 3, over `game-sim`'s sketch game; the game replaces the sketch at milestone 5. The
//! binary declares nothing a world registers: the sketch's component, system and session
//! applier are `game-sim`'s, and the binary holds only the registration values a game crate
//! may not name (D152).
//!
//! Usage: `lactose-app-headless [--packs DIR --region ID] [TICKS] [SLOT]`: `TICKS` (600 by
//! default) ticks, then a save to the file `SLOT` if one is named, its directory created at
//! start. With no pack the world is `Directed` over no cooked world, its first frame the
//! region's bundle built in memory and player 1's join. With `--packs`, the cooked
//! directory, and `--region`, the region player 1 joins in, the world is `Anchored` over
//! the directory's layout with nothing pinned, its first frame the join alone, and the
//! anchor the join spawns streams the ring around it from the store; a second line on
//! stdout then counts what streamed. The two flags come together, each once and before
//! `TICKS`. Exits 1 with the error when the policy stops the run or the command line is
//! malformed, 2 after the report when the save failed. A panic writes a crash report to
//! stderr and to a file in the directory `LACTOSE_CRASH_DIR` names, `crash` in the working
//! directory when it is unset or empty, and aborts.

#![forbid(unsafe_code)]

mod test_hook;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use lactose_app::{
    CrateRegistration, Game, Headless, HeadlessConfig, RunReport, Start, Workers, WorldConfig,
    install_crash_hook,
};
use lactose_asset_api::{
    Asset, AssetId, AssetKind, AssetSet, AssetVersion, Budgets, LoadPriority, PinnedTable,
    PublishedAssets, Readiness, UntypedHandle, VersionTable,
};
use lactose_bundle::Baseline;
use lactose_core::{AllocTag, Error, ErrorKind, PlayerId, Result, TaggedAlloc, Tick};
use lactose_ecs::{RegionId, RegionMode};
use lactose_sim::{RegionAtlas, RegionBundle, RegionControl, SessionEvent, TickInput};

// ---- The game: `game-sim`'s sketch ----

/// `game-sim`'s registration. A game crate may name neither `lactose-app` nor
/// `lactose-persist`, so the value is the binary's; it passes no setup and no migration
/// function, which a binary may not declare (architecture section 8.1).
static GAME_SIM: CrateRegistration = CrateRegistration {
    name: "game-sim",
    types: game_sim::register_types,
    setup: None,
    systems: game_sim::register_systems,
    migrations: None,
};

static GAME: Game =
    Game { name: "sketch", crates: &[GAME_SIM], order: None, sessions: Some(game_sim::sessions) };

// ---- The cooked content, in memory ----

/// A store that has published every asset at every version.
struct Store;

struct Blob;

impl Asset for Blob {
    const KIND: AssetKind = AssetKind::from_name("sketch::blob");
    const FORMAT_VERSION: u32 = 1;
}

impl PublishedAssets for Store {
    fn request(&self, _: AssetId, _: AssetVersion, _: LoadPriority) {}

    fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
        Readiness::Ready(UntypedHandle::new(id, version, Blob))
    }
}

/// The version table of `region`'s one asset.
fn table_of(region: RegionId) -> VersionTable {
    [(AssetId::from_bits(region.0), AssetVersion::from_bits(1).expect("non-zero"))]
        .into_iter()
        .collect()
}

/// One region's content: an empty baseline and one asset, the first frame's own bundle in a
/// run with no pack.
struct InMemory {
    region: RegionId,
    baseline: Arc<Baseline>,
}

impl InMemory {
    fn new(region: RegionId) -> Result<Self> {
        let baseline = Arc::new(Baseline::from_rows(AssetSet::new(), [], [])?);
        Ok(Self { region, baseline })
    }

    /// The region's bundle in its cooked state, for the first frame.
    fn fresh(&self) -> Result<RegionBundle> {
        Ok(RegionBundle {
            seed: self.region.0,
            mode: RegionMode::Simulated,
            baseline: Arc::clone(&self.baseline),
            overlay: None,
            resources: Vec::new(),
            transient_resources: Vec::new(),
            assets: Some(PinnedTable::pin(&Store, &table_of(self.region)).ready().ok_or_else(
                || Error::new(ErrorKind::NotFound, "the store has not published it"),
            )?),
        })
    }
}

/// What a run feeds: one frame for each tick.
type Frames = Box<dyn FnMut(Tick) -> TickInput + Send>;

/// The frames the run feeds: the region's bundle and player 1's join into it in the first,
/// nothing after.
fn frames(cooked: &InMemory) -> Result<Frames> {
    let mut first = Some(cooked.fresh()?);
    let region = cooked.region;
    Ok(Box::new(move |_| {
        let mut input = TickInput::default();
        if let Some(bundle) = first.take() {
            input.loaded.insert(region, bundle);
            input.sessions.insert(PlayerId(1), SessionEvent::Join { region });
        }
        input
    }))
}

/// The frames of a run over packs: player 1's join into `region` in the first, nothing
/// after; the region loads from the store as the joined anchor asks for it.
fn joined(region: RegionId) -> Frames {
    let mut first = true;
    Box::new(move |_| {
        let mut input = TickInput::default();
        if core::mem::take(&mut first) {
            input.sessions.insert(PlayerId(1), SessionEvent::Join { region });
        }
        input
    })
}

// ---- The budgets (D194) ----

/// The process's allocator, which counts live bytes by tag (D150).
#[global_allocator]
static ALLOCATOR: TaggedAlloc = TaggedAlloc::system();

/// The driver's probe: what the process holds under `tag`.
fn live_bytes(tag: AllocTag) -> u64 {
    ALLOCATOR.stats(tag).live_bytes as u64
}

/// What the binary runs: a world over the cooked directory `packs`, `Anchored` with nothing
/// pinned, whose atlas `Headless::start` writes from the directory's layout, or `Directed`
/// with none; under the budgets of a binary that streams about one anchor, which is one
/// player's number: a server's, for players apart, is a row of `docs/verification.md`.
fn config(packs: Option<PathBuf>, saves: Option<PathBuf>) -> HeadlessConfig {
    let mut world = WorldConfig::headless().budgeted(Some(live_bytes));
    if packs.is_some() {
        world.regions =
            RegionControl::Anchored { atlas: RegionAtlas::new(), pinned: Default::default() };
    }
    let budgets = Budgets::STREAMED;
    HeadlessConfig {
        workers: Workers::default(),
        world,
        start: Start::Fresh,
        saves,
        packs,
        budgets,
    }
}

// ---- `main` ----

/// What the command line asks for.
#[derive(Debug, PartialEq)]
struct Args {
    /// The cooked directory and the region player 1 joins in.
    packs: Option<(PathBuf, RegionId)>,
    ticks: u32,
    save_to: Option<PathBuf>,
}

impl Args {
    fn parse(args: impl IntoIterator<Item = std::ffi::OsString>) -> Result<Self> {
        let usage = || {
            Error::new(
                ErrorKind::InvalidData,
                "usage: lactose-app-headless [--packs DIR --region ID] [TICKS] [SLOT]",
            )
        };
        let mut args = args.into_iter().peekable();
        let (mut directory, mut region) = (None, None);
        while let Some(flag) = args.next_if(|arg| arg.to_str().is_some_and(|a| a.starts_with("--")))
        {
            let value = args.next().ok_or_else(usage)?;
            match flag.to_str() {
                Some("--packs") if directory.is_none() => directory = Some(PathBuf::from(value)),
                Some("--region") if region.is_none() => {
                    let id = value.to_str().and_then(|id| id.parse().ok()).ok_or_else(usage)?;
                    region = Some(RegionId(id));
                }
                _ => return Err(usage()),
            }
        }
        let packs = match (directory, region) {
            (Some(directory), Some(region)) => Some((directory, region)),
            (None, None) => None,
            _ => return Err(usage()),
        };
        let ticks = match args.next() {
            Some(ticks) => ticks.to_str().and_then(|ticks| ticks.parse().ok()).ok_or_else(usage)?,
            None => 600,
        };
        let save_to = args.next().map(PathBuf::from);
        if args.next().is_some() {
            return Err(usage());
        }
        Ok(Self { packs, ticks, save_to })
    }
}

/// The variable that names the directory of crash report files. Unset or empty, it is
/// `crash` in the working directory.
const CRASH_DIR: &str = "LACTOSE_CRASH_DIR";

/// Where a crash report's file goes: [`CRASH_DIR`]'s value, or `crash`.
fn crash_dir() -> PathBuf {
    std::env::var_os(CRASH_DIR)
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| PathBuf::from("crash"), PathBuf::from)
}

/// Architecture section 3: every event at `info` and above, the assembly's at target `app`
/// and the policy's decisions among them, as text on stderr; stdout keeps the report.
fn install_subscriber() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_max_level(tracing_subscriber::filter::LevelFilter::INFO)
        .init();
}

/// The run: the executor's defaults, the headless world, `ticks` ticks at tick rate from a
/// spawned timer root, the report on stdout, an optional save, an orderly shutdown. The
/// first error is returned, which is the policy's `Stop`; a failed save is logged, as the
/// policy says, the run still reports and shuts down, and the exit status is 2, so a
/// script sees it.
fn main() -> Result<ExitCode> {
    install_crash_hook("lactose-app-headless", Some(crash_dir()));
    install_subscriber();
    let Args { packs, ticks, save_to } = Args::parse(std::env::args_os().skip(1))?;
    let (directory, mut frames) = match packs {
        Some((directory, region)) => (Some(directory), joined(region)),
        None => (None, frames(&InMemory::new(RegionId(1))?)?),
    };
    let streams = directory.is_some();
    let saves = save_to.as_deref().and_then(Path::parent).map(Path::to_path_buf);
    let mut app = Headless::start(&GAME, config(directory, saves))?;
    if let Some(panics) = test_hook::frames() {
        frames = panics;
    }
    let report: RunReport = app.run(ticks, frames)?;
    println!(
        "{} ticks in {} frames ({} behind), hash {:#018x}",
        report.ticks, report.frames, report.behind, report.hash
    );
    if streams && let Some(server) = app.server() {
        let stats = server.stream();
        println!(
            "{} regions entered, {} unloaded, {} resident",
            stats.entered, stats.unloaded, stats.resident
        );
    }
    let mut exit = ExitCode::SUCCESS;
    if let Some(slot) = save_to {
        match app.save(slot.clone()) {
            Ok(()) => println!("saved to {}", slot.display()),
            // `Headless::save` logged it as the policy decides: `Log`, and the run reports.
            Err(error) => {
                eprintln!("the save failed: {error}");
                exit = ExitCode::from(2);
            }
        }
    }
    let _log = app.shutdown();
    Ok(exit)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lactose_app::{Server, StreamStats};
    use lactose_asset::{PackBuilder, RegionBaseline, Storage};
    use lactose_bundle::{LayoutEntry, RegionLayout};

    use super::*;

    /// What streamed in the binary's own world, its share of `AllocTag::Asset` set to `share`
    /// bytes a region where that is `Some`, over a row of nine regions of one empty baseline.
    /// Player 1 joins at one end and player 2, once the first's three regions are loaded, at
    /// the other; stepped until `ends`.
    fn streamed(share: Option<u64>, ends: impl Fn(&StreamStats) -> bool) -> StreamStats {
        let dir =
            std::env::temp_dir().join(format!("lactose-app-headless-share-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let baseline = Baseline::from_rows(AssetSet::new(), [], []).unwrap();
        let entries = (0..9_u8).map(|x| LayoutEntry {
            region: 1 + u64::from(x),
            x: i32::from(x),
            y: 0,
            seed: 1,
            baseline: baseline.content_hash(),
        });
        let layout = RegionLayout::from_entries(entries.collect::<Vec<_>>()).unwrap();
        let mut pack = PackBuilder::new();
        for (id, cooked) in [RegionBaseline::cook(&baseline), layout.cook()] {
            pack.add(id, &cooked, Storage::Raw).unwrap();
        }
        std::fs::write(dir.join("content.pack"), pack.finish().unwrap()).unwrap();

        let mut config = config(Some(dir.clone()), None);
        assert!(config.world.stream.probe.is_some(), "the binary passes its probe");
        if let Some(share) = share {
            config.world.stream.budget.region_bytes[AllocTag::Asset as usize] = share;
        }
        let mut app = Headless::start(&GAME, config).unwrap();
        let mut joins = [(1, 1), (2, 9)].into_iter();
        let mut wanted = 0;
        let mut ended = None;
        for _ in 0..10_000 {
            let mut frame = TickInput::default();
            let stats = app.server().map(Server::stream).unwrap();
            if stats.entered == wanted
                && let Some((player, region)) = joins.next()
            {
                let join = SessionEvent::Join { region: RegionId(region) };
                frame.sessions.insert(PlayerId(player), join);
                wanted += 3;
            }
            let out = app.step(frame).unwrap();
            assert!(out.failures.is_empty(), "{out:?}");
            let stats = app.server().map(Server::stream).unwrap();
            if ends(&stats) {
                ended = Some(stats);
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        app.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
        ended.expect("the run came to its end")
    }

    /// The region share refuses through the binary's own probe over the allocator the binary
    /// installs, which this process has as its own: a byte a region refuses a later start for
    /// what the regions started before it hold, and the budget of regions refuses none. Which
    /// start is not fixed: the share is read at each, while the workers decode for the ones
    /// before, so it is one of the first player's own or the second's first.
    #[test]
    fn the_share_of_a_region_refuses_through_the_binarys_probe() {
        let stats = streamed(Some(1), |stats| stats.refused_host_bytes > 0);
        assert_eq!(stats.refused_regions, 0, "{stats:?}");
    }

    /// Under the binary's own share the same world is refused nothing.
    #[test]
    fn the_binarys_own_budgets_refuse_nothing_of_two_players_regions() {
        let stats = streamed(None, |stats| stats.entered == 6);
        assert_eq!(
            (stats.refused_host_bytes, stats.refused_regions, stats.refused_store),
            (0, 0, 0)
        );
    }

    fn parse(args: &[&str]) -> Result<Args> {
        Args::parse(args.iter().map(std::ffi::OsString::from))
    }

    #[test]
    fn the_command_line_parses_as_its_usage_states() {
        let plain = Args { packs: None, ticks: 600, save_to: None };
        assert_eq!(parse(&[]).unwrap(), plain);
        let slot = Some(PathBuf::from("a/slot.sav"));
        assert_eq!(
            parse(&["5", "a/slot.sav"]).unwrap(),
            Args { ticks: 5, save_to: slot.clone(), ..plain }
        );
        let packs = Some((PathBuf::from("cooked"), RegionId(7)));
        for args in [["--packs", "cooked", "--region", "7"], ["--region", "7", "--packs", "cooked"]]
        {
            let mut args = args.to_vec();
            args.extend(["5", "a/slot.sav"]);
            assert_eq!(
                parse(&args).unwrap(),
                Args { packs: packs.clone(), ticks: 5, save_to: slot.clone() }
            );
        }
    }

    #[test]
    fn a_malformed_command_line_is_refused() {
        for args in [
            &["--packs", "cooked"][..],
            &["--region", "7"],
            &["--packs", "cooked", "--packs", "other", "--region", "7"],
            &["--packs", "cooked", "--region", "seven"],
            &["--packs"],
            &["--other", "x"],
            &["5", "--packs", "cooked", "--region", "7"],
            &["five"],
            &["5", "slot", "more"],
        ] {
            let error = parse(args).expect_err("refused");
            assert_eq!(error.kind(), ErrorKind::InvalidData, "{args:?}");
        }
    }
}
