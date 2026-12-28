//! A save that is damaged (`README.md`, "Saves and loads"): one that `load` refuses starts no
//! world; one with a section that `load` carries and that then cannot load, by the driver's
//! refusal or the world's, keeps that region out alone, tells the policy once for each request,
//! and is carried into the next save, bytes and binds, as it lies. The policy's calls are
//! counted by the events it logs, and no test follows how long a load takes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use lactose_app::{
    CookedWorld, Headless, HeadlessConfig, SavedWorld, Server, Start, StepOutput, StoredRegion,
    StreamPace, StreamRefusal, Workers, WorldConfig, build_server, load as app_load,
};
use lactose_asset::{PackBuilder, RegionBaseline, Storage};
use lactose_asset_api::{AssetId, AssetSet, AssetVersion, Budgets, UntypedHandle};
use lactose_bundle::{
    Baseline, ComponentData, ComponentSchema, LayoutEntry, Overlay, Record, RegionLayout,
};
use lactose_core::{ErrorKind, NetId, StableKey, Tick, xxh64};
use lactose_ecs::{Executor, RegionId};
use lactose_persist::{Container, ContainerIndex, PREAMBLE_BYTES, RegionIndexEntry};
use lactose_reflect::{Reflect, bytemuck};
use lactose_sim::{RegionRequest, SessionEvent, TickInput};
use tracing::Level;

use crate::common::{
    Content, Counter, GAME, Logged, anchored, capture, executor, kept, load, loaded, logged,
    server, session, step, try_step,
};
use crate::store::{KeptOwner, kept_owner, loads, origin, owner, records_of, saved_grid};

/// The region whose section is damaged: the middle of the grid, whose ring is all of it.
const DAMAGED: RegionId = RegionId(112);
/// A region whose ring holds [`DAMAGED`].
const BESIDE: RegionId = RegionId(124);
/// The pinned region, whose section is whole.
const PINNED: u64 = 100;

// ---- The bytes of a container ----

/// Where the block's index entries start, and an entry's size: after the preamble and the
/// header's 30 bytes, as `lactose-persist` lays them out. An entry's last eight bytes are its
/// section's hash.
const ENTRIES_AT: usize = PREAMBLE_BYTES + 30;
const ENTRY: usize = 65;
/// A bind in a list: the prediction key's 16 bytes and the `NetId`.
const BIND: usize = 24;

fn index_of(file: &[u8]) -> ContainerIndex {
    Container::index(file).expect("the block is whole")
}

/// `region`'s section as it lies in `file`.
fn section_in(file: &[u8], region: RegionId) -> &[u8] {
    let entry = *index_of(file).entry(region).expect("an entry");
    let (at, len) = (entry.offset as usize, entry.compressed_bytes as usize);
    &file[at..at + len]
}

/// `region`'s entry and bind list in `file`, but for where the section lies.
fn stated(file: &[u8], region: RegionId) -> (RegionIndexEntry, Vec<(u64, NetId)>) {
    let index = index_of(file);
    let at = index.regions.iter().position(|entry| entry.region == region).expect("an entry");
    let binds = index.binds[at].iter().map(|&(key, net)| (u64::from(key.ordinal), net)).collect();
    (RegionIndexEntry { offset: 0, ..index.regions[at] }, binds)
}

/// Seals the block after an edit, so that the edit is not what the block's hash refuses.
fn reseal(file: &mut [u8]) {
    let len = Container::index_len(file).expect("the preamble is whole");
    let hash = xxh64(&file[PREAMBLE_BYTES..len - 8], 0);
    file[len - 8..len].copy_from_slice(&hash.to_le_bytes());
}

/// `file` with the frame of `region`'s section no zstd frame, under a hash that holds: what
/// `load` carries and nothing can decode.
fn undecodable(mut file: Vec<u8>, region: RegionId) -> Vec<u8> {
    let index = index_of(&file);
    let at = index.regions.iter().position(|entry| entry.region == region).expect("an entry");
    let entry = index.regions[at];
    let section = entry.offset as usize..(entry.offset + entry.compressed_bytes) as usize;
    file[section.start] ^= 0xff;
    let hash = xxh64(&file[section], 0);
    let end = ENTRIES_AT + (at + 1) * ENTRY;
    file[end - 8..end].copy_from_slice(&hash.to_le_bytes());
    reseal(&mut file);
    file
}

// ---- The damages ----

/// Why [`DAMAGED`]'s section, whose hash holds, cannot load.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Damage {
    /// Its bytes are no section.
    Undecodable,
    /// Its schema is of a later version than the game's, which no migration reaches.
    Unmigratable,
    /// A record of it changes a row its baseline does not have.
    Unbundled,
    /// The baseline the layout names for the region is in no pack.
    NoBaseline,
    /// An asset the region's baseline names is in no pack.
    NoAsset,
}

/// A save with [`DAMAGED`]'s section damaged, and the cooked world it is resumed over.
struct Save {
    file: Vec<u8>,
    cooked: CookedWorld,
    kind: ErrorKind,
    _contents: Vec<Arc<Content>>,
}

impl Damage {
    const ALL: [Self; 5] =
        [Self::Undecodable, Self::Unmigratable, Self::Unbundled, Self::NoBaseline, Self::NoAsset];

    fn kind(self) -> ErrorKind {
        match self {
            Self::Undecodable | Self::Unbundled => ErrorKind::InvalidData,
            Self::Unmigratable => ErrorKind::VersionMismatch,
            Self::NoBaseline | Self::NoAsset => ErrorKind::NotFound,
        }
    }

    /// A save of the 25 grid regions with this damage.
    fn save(self, executor: &Executor) -> Save {
        let content = Content::new();
        let mut saved = saved_grid(executor, &content);
        let stored = saved.regions.get_mut(&DAMAGED).expect("saved");
        let mut records = records_of(stored);
        let overlay = records.overlay.take().expect("a counter was spawned in it");
        let (mut schemas, mut rows) = (overlay.schemas().to_vec(), overlay.records().to_vec());
        match self {
            Self::Unmigratable => {
                for schema in schemas.iter_mut().filter(|s| s.component() == Counter::KEY) {
                    let (size, digest) = (schema.element_size(), schema.layout_digest());
                    let (version, fields) = (schema.schema_version() + 1, schema.fields().to_vec());
                    *schema = ComponentSchema::new(Counter::KEY, version, size, digest, fields)
                        .expect("a schema");
                }
            }
            Self::Unbundled => {
                let bytes = bytemuck::bytes_of(&Counter(1)).to_vec();
                let data = ComponentData { component: Counter::KEY, bytes };
                rows.push(Record::AddComponent { id: NetId::cooked(9), data });
            }
            Self::Undecodable | Self::NoBaseline | Self::NoAsset => {}
        }
        let overlay = Overlay::new(overlay.baseline_hash(), schemas, rows).expect("canonical");
        records.overlay = Some(Arc::new(overlay));
        *stored = StoredRegion::Records { records: Arc::new(records), assets: None };
        let mut file = encoded(executor, &content, saved);
        let (mut cooked, mut contents) = (content.cooked.clone(), vec![Arc::clone(&content)]);
        match self {
            Self::Undecodable => file = undecodable(file, DAMAGED),
            Self::NoBaseline => cooked.layout = layout_without(&cooked, DAMAGED),
            Self::NoAsset => {
                let asset = AssetId::from_name("proof/unpublished");
                let content = Content::unpublished(DAMAGED, asset);
                cooked = content.cooked.clone();
                contents.push(content);
            }
            Self::Unmigratable | Self::Unbundled => {}
        }
        Save { file, cooked, kind: self.kind(), _contents: contents }
    }
}

/// `cooked`'s layout with `region`'s baseline one that no pack holds.
fn layout_without(
    cooked: &CookedWorld,
    region: RegionId,
) -> lactose_asset_api::AssetHandle<RegionLayout> {
    let entries = cooked.layout.entries().iter().map(|&entry| match entry.region == region.0 {
        true => LayoutEntry { baseline: 0xdead, ..entry },
        false => entry,
    });
    let layout = RegionLayout::from_entries(entries).expect("a layout");
    let version = AssetVersion::from_bits(1).expect("non-zero");
    UntypedHandle::new(RegionLayout::ID, version, layout).downcast().expect("a layout")
}

/// `saved` as `Headless::save` writes it.
fn encoded(executor: &Executor, content: &Arc<Content>, saved: SavedWorld) -> Vec<u8> {
    let server = server(executor, WorldConfig::headless(), Start::Fresh, content);
    let file = executor.block_on(server.encode_save(executor, saved)).expect("the save encodes");
    server.shutdown();
    file
}

/// The next save of `server`, through the save point and the encode.
fn next_save(executor: &Executor, server: Server) -> (Server, Vec<u8>) {
    let (server, saved) = executor.block_on(server.save_point(executor)).expect("the save point");
    let file = executor.block_on(server.encode_save(executor, saved)).expect("the save encodes");
    (server, file)
}

// ---- The policy's calls ----

/// How many errors the policy has been given from [`Source::Section`](lactose_app::Source),
/// each of which it answered `Log`.
fn sections(log: &Mutex<Vec<Logged>>) -> usize {
    let calls = logged(log, Level::WARN, "source=Section response=Log");
    assert_eq!(logged(log, Level::WARN, "source=Section"), calls);
    assert_eq!(logged(log, Level::ERROR, "source=Section"), 0, "no section stops a run");
    calls
}

/// The refusals among `out`'s that are [`DAMAGED`]'s load's, by kind.
fn refused(out: &StepOutput) -> Vec<ErrorKind> {
    let load = |refusal: &StreamRefusal| match *refusal {
        StreamRefusal::Load { region: DAMAGED, kind } => kind,
        ref other => panic!("no other region is refused: {other:?}"),
    };
    out.refusals.iter().map(load).collect()
}

/// `count` steps of nothing, and the refusals they returned.
fn steps(executor: &Executor, mut server: Server, count: u32) -> (Server, Vec<ErrorKind>) {
    let from = server.tick();
    let mut kinds = Vec::new();
    for _ in 0..count {
        let out;
        (server, out) = step(executor, server, TickInput::default());
        assert!(out.failures.loads.is_empty() && out.failures.sessions.is_empty(), "{out:?}");
        kinds.extend(refused(&out));
    }
    assert_eq!(server.tick(), Tick(from.0 + count), "the world steps on");
    (server, kinds)
}

fn resumed(executor: &Executor, file: &[u8], cooked: &CookedWorld) -> Server {
    let saved = app_load(&GAME, file).expect("every section's hash holds, so it loads");
    let start = Start::Loaded(saved);
    build_server(executor, &GAME, anchored([PINNED]), start, cooked.clone()).expect("built")
}

/// D175, D201: a player joins into the region whose saved section cannot load. The region
/// stays out and the world steps on, the policy hears of it once, and the next save carries
/// the section, its entry and its binds as the file held them; a second server starts from
/// that save and refuses the same.
#[test]
fn a_section_that_cannot_load_keeps_its_region_out_and_is_carried_into_the_next_save() {
    let log = capture();
    let executor = executor(2);
    for damage in Damage::ALL {
        let Save { mut file, cooked, kind, _contents } = damage.save(&executor);
        for generation in 0..2 {
            let before = sections(&log);
            let server = resumed(&executor, &file, &cooked);
            let (server, out) = step(&executor, server, TickInput::default());
            assert!(out.failures.is_empty() && out.refusals.is_empty(), "{out:?}");
            assert_eq!(sections(&log), before, "{damage:?}: nothing is said before it is wanted");

            let join = session(1, SessionEvent::Join { region: DAMAGED });
            let (server, out) = step(&executor, server, join);
            assert!(refused(&out).is_empty(), "the join's own step asks for the region");
            assert!(loads(&out.requests).contains(&DAMAGED.0), "{out:?}");
            let (server, kinds) = steps(&executor, server, 8);
            assert_eq!(kinds, [kind], "{damage:?}, generation {generation}");
            assert_eq!(sections(&log) - before, 1, "{damage:?}, generation {generation}");
            assert!(!loaded(&server).contains(&DAMAGED.0) && kept(&server).contains(&DAMAGED.0));
            assert!(loaded(&server).contains(&PINNED), "the others run");

            // A second player near it: the ring loads around the region that is out.
            let join = session(2, SessionEvent::Join { region: BESIDE });
            let (server, _) = step(&executor, server, join);
            let (server, kinds) = steps(&executor, server, 3);
            assert_eq!(kinds, [], "{damage:?}: the region's request still stands");
            assert_eq!(sections(&log) - before, 1, "{damage:?}: once");
            assert!(loaded(&server).contains(&BESIDE.0) && !loaded(&server).contains(&DAMAGED.0));

            let (server, next) = next_save(&executor, server);
            server.shutdown();
            assert_eq!(section_in(&next, DAMAGED), section_in(&file, DAMAGED), "{damage:?}");
            assert_eq!(stated(&next, DAMAGED), stated(&file, DAMAGED), "{damage:?}");
            assert_ne!(next, file, "the rest of the save is a later tick's");
            file = next;
        }
    }
    executor.shutdown();
}

/// What `Source::Section` is counted over: the requests of the region. One that leaves the
/// ring and is asked for again is loaded again, refused again and reported again.
#[test]
fn a_damaged_region_asked_for_again_is_reported_again() {
    let log = capture();
    let executor = executor(2);
    let Save { file, cooked, kind, _contents } = Damage::Undecodable.save(&executor);
    let mut server = resumed(&executor, &file, &cooked);
    for (visit, player) in [(1, 1), (2, 2)] {
        let join = session(player, SessionEvent::Join { region: BESIDE });
        server = step(&executor, server, join).0;
        let kinds;
        (server, kinds) = steps(&executor, server, 4);
        assert_eq!(kinds, [kind], "visit {visit}");
        assert_eq!(sections(&log), visit);

        let mut out;
        (server, out) = step(&executor, server, session(player, SessionEvent::Leave));
        let mut cancelled = 0;
        for _ in 0..4 {
            let cancel = RegionRequest::Cancel { region: DAMAGED };
            cancelled += out.requests.iter().filter(|&&request| request == cancel).count();
            (server, out) = step(&executor, server, TickInput::default());
        }
        assert_eq!(cancelled, 1, "the region left the ring");
        assert_eq!(sections(&log), visit, "leaving says nothing");
    }
    server.shutdown();
    executor.shutdown();
}

/// Each entry a frame carries for the region asks anew, under `Anchored` too and while the
/// region's own request stands refused; the steps between say nothing.
#[test]
fn a_frames_entry_for_a_damaged_region_is_reported_anew() {
    let log = capture();
    let executor = executor(2);
    let content = Content::new();
    let Save { file, cooked, kind, _contents } = Damage::Undecodable.save(&executor);
    let server = resumed(&executor, &file, &cooked);
    let join = session(1, SessionEvent::Join { region: BESIDE });
    let (server, _) = step(&executor, server, join);
    let (mut server, kinds) = steps(&executor, server, 4);
    assert_eq!((kinds, sections(&log)), (vec![kind], 1), "the request's");
    for entry in 1..=2 {
        let out;
        (server, out) = step(&executor, server, load(&content, [DAMAGED.0]));
        assert_eq!((refused(&out), sections(&log)), (vec![kind], 1 + entry));
        let kinds;
        (server, kinds) = steps(&executor, server, 2);
        assert_eq!((kinds, sections(&log)), (vec![], 1 + entry));
    }
    assert!(!loaded(&server).contains(&DAMAGED.0) && kept(&server).contains(&DAMAGED.0));
    server.shutdown();
    executor.shutdown();
}

/// Only a section is one: a cooked region's load that is refused is a refusal alone, and so
/// is that of a region stored as records, which a file never held.
#[test]
fn the_refusal_of_a_cooked_region_or_of_kept_records_is_no_sections() {
    let log = capture();
    let executor = executor(2);
    let whole = Content::new();
    let saved = saved_grid(&executor, &whole);
    let content = Content::unpublished(DAMAGED, AssetId::from_name("proof/unpublished"));
    let records = matches!(saved.regions[&DAMAGED], StoredRegion::Records { .. });
    assert!(records, "a save point that never was a file");
    for start in [Start::Fresh, Start::Loaded(saved)] {
        let server = server(&executor, anchored([]), start, &content);
        let join = session(1, SessionEvent::Join { region: BESIDE });
        let (server, _) = step(&executor, server, join);
        let (server, kinds) = steps(&executor, server, 4);
        assert_eq!(kinds, [ErrorKind::NotFound]);
        assert_eq!(server.stream().refused_load, 1);
        assert_eq!(sections(&log), 0);
        server.shutdown();
    }
    executor.shutdown();
}

/// The first step from a save waits for its pinned regions ("A start from a save"): where one
/// of those is the damaged one, the policy hears of the section once and the step fails, the
/// server kept, as often as it is tried.
#[test]
fn a_damaged_section_the_first_step_waits_for_is_reported_and_fails_the_step() {
    let log = capture();
    let executor = executor(2);
    let Save { file, cooked, kind, _contents } = Damage::Undecodable.save(&executor);
    let start = Start::Loaded(app_load(&GAME, &file).expect("loads"));
    let mut server = build_server(&executor, &GAME, anchored([DAMAGED.0]), start, cooked.clone())
        .expect("the build decodes no section");
    for _ in 0..2 {
        let failed = try_step(&executor, server, TickInput::default()).err().expect("fails");
        assert_eq!(failed.error.kind(), kind, "{}", failed.error);
        assert!(failed.error.message().contains("region 112"), "{}", failed.error);
        server = failed.server.expect("the server is kept");
        assert_eq!(sections(&log), 1, "once a request, which stands");
    }
    server.shutdown();
    executor.shutdown();
}

// ---- What the world refuses ----

/// A save whose sections of [`DAMAGED`] and [`BESIDE`] hold one entity, as a splice of two
/// saves does: each section is whole and `load` carries both, and the world refuses the
/// second of the two regions, which is [`BESIDE`] when both enter in one step.
fn spliced(executor: &Executor, content: &Arc<Content>) -> Vec<u8> {
    let mut saved = saved_grid(executor, content);
    let mut records = records_of(&saved.regions[&DAMAGED]);
    (records.region, records.seed) = (BESIDE, BESIDE.0);
    let section = records.encode_section_with(None).expect("a section");
    saved.regions.insert(BESIDE, StoredRegion::Section(Arc::new(section)));
    encoded(executor, content, saved)
}

/// `count` steps, the first of `frame`, and the regions whose bundles the world refused.
fn world_refused(
    executor: &Executor,
    mut server: Server,
    frame: TickInput,
    count: usize,
) -> (Server, Vec<RegionId>) {
    let mut regions = Vec::new();
    for frame in
        std::iter::once(frame).chain(std::iter::repeat_with(TickInput::default)).take(count)
    {
        let out;
        (server, out) = step(executor, server, frame);
        assert!(out.refusals.is_empty(), "the driver built every bundle: {out:?}");
        regions.extend(out.failures.loads.iter().map(|failure| failure.region));
    }
    (server, regions)
}

/// The third place a section fails, after `load` and the driver: the world refuses its bundle
/// at the sync point. The policy hears of it once a request, and the section is carried.
#[test]
fn a_section_the_world_refuses_is_reported_and_carried_too() {
    let log = capture();
    let executor = executor(2);
    let content = Content::new();
    let file = spliced(&executor, &content);
    let mut server = resumed(&executor, &file, &content.cooked);
    for visit in 1..=2 {
        let join = session(1, SessionEvent::Join { region: BESIDE });
        let refused;
        (server, refused) = world_refused(&executor, server, join, 6);
        assert_eq!(refused, [BESIDE], "visit {visit}");
        assert_eq!(sections(&log), visit);
        assert!(loaded(&server).contains(&DAMAGED.0) && kept(&server).contains(&BESIDE.0));
        let leave = session(1, SessionEvent::Leave);
        let refused;
        // Eight regions of the ring are in, and leave one a step.
        (server, refused) = world_refused(&executor, server, leave, 8);
        assert_eq!((refused, sections(&log)), (vec![], visit), "leaving says nothing");
        assert_eq!(loaded(&server), [PINNED].into());
    }
    let (server, next) = next_save(&executor, server);
    server.shutdown();
    assert_eq!(section_in(&next, BESIDE), section_in(&file, BESIDE));
    assert_eq!(stated(&next, BESIDE), stated(&file, BESIDE));
    executor.shutdown();
}

/// A region the first step waits for whose bundle the world refuses: the wait had what it
/// waited for, so the step has run when the refusal is known. It returns `Ok`, and the world
/// steps on without the region, under either control.
#[test]
fn a_first_step_whose_section_the_world_refuses_reports_it_and_steps_on() {
    let log = capture();
    let executor = executor(2);
    let content = Content::new();
    let file = spliced(&executor, &content);
    let configs = [anchored([DAMAGED.0, BESIDE.0]), WorldConfig::headless()];
    for (config, reports) in configs.into_iter().zip(1..) {
        let start = Start::Loaded(app_load(&GAME, &file).expect("loads"));
        let server = build_server(&executor, &GAME, config, start, content.cooked.clone())
            .expect("the build decodes no section");
        let from = server.tick();
        let (server, refused) = world_refused(&executor, server, TickInput::default(), 1);
        assert_eq!((refused, server.tick()), (vec![BESIDE], Tick(from.0 + 1)));
        assert_eq!(sections(&log), reports);
        let (server, refused) = world_refused(&executor, server, TickInput::default(), 5);
        assert_eq!((refused, server.tick()), (vec![], Tick(from.0 + 6)));
        assert_eq!(sections(&log), reports, "once");
        assert!(loaded(&server).contains(&DAMAGED.0) && kept(&server).contains(&BESIDE.0));
        server.shutdown();
    }
    executor.shutdown();
}

/// A bundle refused for its region and not for what it holds says nothing of the section: a
/// caller's entry, under `Anchored`, for a saved region that nobody is near.
#[test]
fn a_saved_region_that_nobody_wants_is_no_sections_failure() {
    let log = capture();
    let executor = executor(2);
    let content = Content::new();
    let file = encoded(&executor, &content, saved_grid(&executor, &content));
    let server = resumed(&executor, &file, &content.cooked);
    let (server, refused) = world_refused(&executor, server, TickInput::default(), 1);
    assert_eq!(refused, []);
    let entry = load(&content, [DAMAGED.0]);
    let (server, refused) = world_refused(&executor, server, entry, 1);
    assert_eq!((refused, sections(&log)), (vec![DAMAGED], 0));
    let join = session(1, SessionEvent::Join { region: DAMAGED });
    let (server, refused) = world_refused(&executor, server, join, 4);
    assert_eq!((refused, sections(&log)), (vec![], 0));
    assert!(loaded(&server).contains(&DAMAGED.0), "its section was whole");
    server.shutdown();
    executor.shutdown();
}

/// `Cancelled` says that the executor shut down and nothing of the section: the loads of a
/// ring of whole sections, cut off, are refused with that kind and reach no policy.
#[test]
fn a_load_the_shutdown_cuts_off_is_no_sections_failure() {
    let log = capture();
    let executor = executor(2);
    let content = Content::new();
    let file = encoded(&executor, &content, saved_grid(&executor, &content));
    let mut config = anchored([PINNED]);
    // A step that does not wait, so that what ends it is not the wait's own timer.
    config.stream.pace = StreamPace::Free;
    let start = Start::Loaded(app_load(&GAME, &file).expect("loads"));
    let server =
        build_server(&executor, &GAME, config, start, content.cooked.clone()).expect("built");
    let (server, _) = step(&executor, server, TickInput::default());
    // The ring is asked for here, and its loads start in the next step's poll.
    let join = session(1, SessionEvent::Join { region: BESIDE });
    let (server, out) = step(&executor, server, join);
    assert!(loads(&out.requests).contains(&DAMAGED.0), "{out:?}");
    executor.clone().shutdown();
    let failed = try_step(&executor, server, TickInput::default()).err().expect("cut off");
    assert_eq!(failed.error.kind(), ErrorKind::Cancelled, "{}", failed.error);
    assert_eq!(sections(&log), 0);
    executor.shutdown();
}

/// Every driver of a server decides at one place: `Headless`'s steps and its paced run, each
/// over a directory of packs, report the section as a caller's own `Server::step` does.
#[test]
fn the_headless_steps_and_runs_report_a_damaged_section_too() {
    let log = capture();
    let dir = scratch("damaged-headless");
    let file = {
        let executor = executor(2);
        let save = Damage::Undecodable.save(&executor);
        executor.shutdown();
        save.file
    };
    write_pack(&dir);
    let app = || {
        let config = HeadlessConfig {
            workers: Workers {
                frame_workers: Some(2),
                background_workers: Some(1),
                ..Workers::default()
            },
            world: anchored([PINNED]),
            start: Start::Loaded(app_load(&GAME, &file).expect("loads")),
            saves: None,
            packs: Some(dir.clone()),
            budgets: Budgets::UNBOUNDED,
        };
        Headless::start(&GAME, config).expect("the app starts")
    };
    let join = || session(1, SessionEvent::Join { region: BESIDE });
    let ended = |app: Headless| {
        let server = app.server().expect("the server runs on");
        assert!(loaded(server).contains(&BESIDE.0) && !loaded(server).contains(&DAMAGED.0));
        app.shutdown();
    };

    let mut stepped = app();
    stepped.step(join()).expect("the step");
    for _ in 0..4 {
        stepped.step(TickInput::default()).expect("the step");
    }
    assert_eq!(sections(&log), 1);
    ended(stepped);

    let mut run = app();
    let mut first = Some(join());
    let frames = Box::new(move |_| first.take().unwrap_or_default());
    assert_eq!(run.run(6, frames).expect("the run").ticks, 6);
    assert_eq!(sections(&log), 2);
    ended(run);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The grid's layout and its one empty baseline as a pack in `dir`.
fn write_pack(dir: &PathBuf) {
    let baseline = Baseline::from_rows(AssetSet::new(), [], []).expect("empty");
    let entries = (100..125).map(|region: u64| LayoutEntry {
        region,
        x: i32::try_from((region - 100) % 5).expect("small"),
        y: i32::try_from((region - 100) / 5).expect("small"),
        seed: region,
        baseline: baseline.content_hash(),
    });
    let layout = RegionLayout::from_entries(entries).expect("a layout");
    let mut pack = PackBuilder::new();
    for (id, cooked) in [layout.cook(), RegionBaseline::cook(&baseline)] {
        pack.add(id, &cooked, Storage::Raw).expect("added");
    }
    std::fs::create_dir_all(dir).expect("the directory");
    std::fs::write(dir.join("grid.pack"), pack.finish().expect("the pack")).expect("written");
}

/// A directory of this process's own under the system's temporary directory, emptied.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lactose-app-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// What `load` refuses starts no world, whichever part is damaged: the error names the part and
/// the policy's answer is `Stop`. A section whose bytes are not the ones its entry states is
/// refused here, with every other region's, and is never `Source::Section`.
#[test]
fn a_front_or_a_hash_that_does_not_hold_fails_the_load() {
    let log = capture();
    let executor = executor(2);
    let content = Content::new();
    let whole = encoded(&executor, &content, saved_grid(&executor, &content));
    executor.shutdown();
    let index = index_of(&whole);
    let front = Container::index_len(&whole).expect("the preamble");
    let section = index.entry(DAMAGED).expect("saved").offset as usize;
    let last = index.regions.last().expect("regions").region.0;
    let with = |at: usize, value: u8| {
        let mut file = whole.clone();
        assert_ne!(file[at], value);
        file[at] = value;
        file
    };
    let flipped = |at: usize| with(at, !whole[at]);

    let cases = [
        ("no save", flipped(0), ErrorKind::InvalidData, "not a save container".to_owned()),
        ("format 2", with(4, 2), ErrorKind::VersionMismatch, "container format 2".to_owned()),
        ("a header", flipped(PREAMBLE_BYTES), ErrorKind::InvalidData, "hash".to_owned()),
        ("a bind list", flipped(front - 12), ErrorKind::InvalidData, "hash".to_owned()),
        (
            "a cut front",
            whole[..front - 1].to_vec(),
            ErrorKind::InvalidData,
            "ends inside its header and index".to_owned(),
        ),
        (
            "a section's hash",
            flipped(section),
            ErrorKind::InvalidData,
            "the section of region 112 does not hash to its entry's hash".to_owned(),
        ),
        (
            "a section's length",
            whole[..whole.len() - 1].to_vec(),
            ErrorKind::InvalidData,
            format!("the section of region {last} lies beyond the file"),
        ),
    ];
    for (calls, (name, file, kind, names)) in cases.into_iter().enumerate() {
        let error = app_load(&GAME, &file).expect_err(name);
        assert_eq!(error.kind(), kind, "{name}: {error}");
        assert!(error.message().contains(&names), "{name}: {error}");
        assert_eq!(logged(&log, Level::ERROR, "source=Load response=Stop"), calls + 1, "{name}");
    }
    assert_eq!(sections(&log), 0);
}

// ---- What a damaged section binds ----

/// The save of [`kept_owner`]'s server: 124 holds an entity of predicted origin `origin(0)`
/// and a row of the pinned region is owned by it.
fn owner_saved(executor: &Executor, content: &Arc<Content>) -> (Vec<u8>, StableKey, NetId) {
    let KeptOwner { server, row, id } = kept_owner(executor, content);
    let (server, file) = next_save(executor, server);
    server.shutdown();
    assert_eq!(stated(&file, BESIDE).1, [(0, id)], "the block states the bind");
    (file, row, id)
}

/// Row 160 (D142): the binds of a region that stays out stand, read from the block and never
/// from the section, so an owner in it is read by its predicted key from a region that did
/// load, as the world that saved it read it; and the next save states them again.
#[test]
fn a_region_that_stays_out_keeps_its_binds() {
    let log = capture();
    let executor = executor(2);
    let content = Content::new();
    let (file, row, id) = owner_saved(&executor, &content);
    let mut file = undecodable(file, BESIDE);
    let predicted = StableKey::Predicted(origin(0));
    for generation in 1..=2 {
        let saved = app_load(&GAME, &file).expect("loads");
        assert_eq!(saved.binds, BTreeMap::from([(origin(0), id)]));
        let server = resumed(&executor, &file, &content.cooked);
        assert_eq!(server.simulation().world().alias(origin(0)), Some(id), "before any step");
        let join = session(2, SessionEvent::Join { region: BESIDE });
        let (server, _) = step(&executor, server, join);
        assert_eq!(owner(&server, row), Some(predicted), "read as it was before the save");
        let (mut server, refusals) = beside_refused(&executor, server);
        assert_eq!((refusals, sections(&log)), (1, generation));
        let world = server.simulation().world();
        assert!(!world.contains(predicted), "the owner itself is out");
        assert_eq!(world.alias(origin(0)), Some(id), "its bind stands");
        assert_eq!(owner(&server, row), Some(predicted));

        let next;
        (server, next) = next_save(&executor, server);
        server.shutdown();
        assert_eq!(stated(&next, BESIDE), stated(&file, BESIDE), "the same list again");
        assert_eq!(section_in(&next, BESIDE), section_in(&file, BESIDE));
        file = next;
    }
    executor.shutdown();
}

/// Steps until the load of [`BESIDE`] has been refused and three steps more; how often it was.
fn beside_refused(executor: &Executor, mut server: Server) -> (Server, usize) {
    let mut refusals = 0;
    for _ in 0..4 {
        let out;
        (server, out) = step(executor, server, TickInput::default());
        let refusal = StreamRefusal::Load { region: BESIDE, kind: ErrorKind::InvalidData };
        assert!(out.refusals.iter().all(|&other| other == refusal), "{out:?}");
        refusals += out.refusals.len();
    }
    assert_eq!(loaded(&server).intersection(&BTreeSet::from([BESIDE.0])).count(), 0);
    (server, refusals)
}

/// Where the block's list is not the section's, the block's is what the world holds from its
/// start, and the section is refused when it is decoded: the region stays out as any damaged
/// one, and the next save states the block's list again.
#[test]
fn a_block_list_that_is_not_its_sections_is_the_worlds_and_the_region_stays_out() {
    let log = capture();
    let executor = executor(2);
    let content = Content::new();
    let (mut file, row, id) = owner_saved(&executor, &content);
    // The `NetId` before the owner's, of the player's own row in the same region.
    let other = NetId::from_bits(id.to_bits() - 1).expect("allocated before it");
    let index = index_of(&file);
    let before = index.regions.iter().position(|entry| entry.region == BESIDE).expect("saved");
    let binds: usize = index.binds[..before].iter().map(Vec::len).sum();
    let list = ENTRIES_AT + index.regions.len() * ENTRY + before * 4 + binds * BIND;
    let net = list + 4 + BIND - 8..list + 4 + BIND;
    assert_eq!(file[net.clone()], id.to_bits().to_le_bytes());
    file[net].copy_from_slice(&other.to_bits().to_le_bytes());
    reseal(&mut file);

    let server = resumed(&executor, &file, &content.cooked);
    assert_eq!(server.simulation().world().alias(origin(0)), Some(other), "the block's");
    let join = session(2, SessionEvent::Join { region: BESIDE });
    let (server, _) = step(&executor, server, join);
    assert_eq!(owner(&server, row), Some(StableKey::Net(id)), "no bind names the owner's `NetId`");
    let (server, refusals) = beside_refused(&executor, server);
    assert_eq!((refusals, sections(&log)), (1, 1));
    let (server, next) = next_save(&executor, server);
    server.shutdown();
    assert_eq!(stated(&next, BESIDE).1, [(0, other)]);
    assert_eq!(section_in(&next, BESIDE), section_in(&file, BESIDE));
    executor.shutdown();
}
