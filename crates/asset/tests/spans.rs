//! Tracing (`README.md`, "Tracing") seen by a capturing subscriber, and the cost of a large
//! mount counted in the spans of its requests.

#![forbid(unsafe_code)]

mod common;

use std::io::{Seek, SeekFrom, Write};
use std::time::Instant;

use common::capture::{Capture, Span, capture};
use common::format::{RawEntry, index, trailer};
use common::*;
use lactose_asset::Storage;
use lactose_asset_api::{
    Asset, AssetCatalog, AssetId, AssetResidency, LoadPriority, PublishedAssets, Readiness,
};
use lactose_core::xxh64;
use tracing::Level;

const NOW: LoadPriority = LoadPriority(0);

fn hex(bits: u64) -> String {
    format!("{bits:#018x}")
}

/// The one span named `name` from index `from` on, once closed, with its index.
fn only(capture: &Capture, from: usize, name: &str) -> (usize, Span) {
    let mut spans = capture.closed(from, name);
    assert_eq!(spans.len(), 1, "one {name}: {spans:#?}");
    spans.remove(0)
}

#[test]
fn a_mount_and_a_load_emit_the_spans_and_events_of_the_table() {
    let capture = capture();
    let env = Env::new("spans_table");
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let (x, dependency) = (id("x"), id("dependency"));
    let (cooked, dependency_cooked) = (text(b"x", [dependency]), text(b"dependency", []));
    let path =
        env.pack(&[(x, cooked.clone()), (dependency, dependency_cooked.clone())], Storage::Raw);

    // The mount.
    let from = capture.span_count();
    env.mount(&store, path.clone()).unwrap();
    let (mount, span) = only(capture, from, "silo.mount");
    assert_eq!(span.target, "silo");
    assert_eq!(span.level, "INFO");
    assert_eq!(span.created.get("path"), Some(&path.display().to_string()));
    assert_eq!(span.created.get("place").map(String::as_str), Some("0"));
    assert_eq!(span.field("assets"), Some("2"));
    assert_eq!(span.field("requested"), Some("0"));
    assert_eq!(span.field("error"), None);
    let (_, open) = only(capture, from, "io.open");
    assert_eq!(open.parent, Some(mount));
    let reads = capture.closed(from, "io.read");
    assert_eq!(reads.len(), 2);
    assert!(reads.iter().all(|(_, read)| read.parent == Some(mount)));

    // A load, accepted inside a requester's span: a root all the same.
    let events = capture.event_count();
    let from = capture.span_count();
    {
        let requester = tracing::info_span!("requester");
        let _entered = requester.enter();
        store.request_newest(x, LoadPriority(3));
    }
    env.settle(&store);
    let loads = capture.closed(from, "silo.load");
    assert_eq!(loads.len(), 2, "x and its dependency");
    let field = |span: &Span, name: &str| span.field(name).map(str::to_owned);
    for (_, load) in &loads {
        assert_eq!(load.parent, None, "a root span");
        assert_eq!(load.level, "INFO");
        assert_eq!(field(load, "priority").as_deref(), Some("3"));
        assert_eq!(field(load, "kind"), Some(hex(Text::KIND.0)));
        assert_eq!(field(load, "error"), None);
        assert!(load.entered > 0, "entered for the polls of its task");
    }
    let (x_load, x_span) =
        loads.iter().find(|(_, load)| field(load, "asset") == Some(hex(x.to_bits()))).unwrap();
    assert_eq!(field(x_span, "cause").as_deref(), Some("newest"));
    assert_eq!(field(x_span, "version"), Some(hex(cooked.version().to_bits())));
    assert_eq!(field(x_span, "bytes").as_deref(), Some("1"));
    let (dependency_load, dependency_span) = loads
        .iter()
        .find(|(_, load)| field(load, "asset") == Some(hex(dependency.to_bits())))
        .unwrap();
    assert_eq!(field(dependency_span, "cause").as_deref(), Some("dependency"));
    assert_eq!(field(dependency_span, "bytes").as_deref(), Some("10"));
    for (_, read) in capture.closed(from, "io.read") {
        assert!(read.parent == Some(*x_load) || read.parent == Some(*dependency_load));
    }

    let published = capture.store_events(events, Level::INFO);
    assert_eq!(published.len(), 2, "{published:#?}");
    assert!(published.iter().all(|event| event.name == "silo.publish"));
    let x_published = published
        .iter()
        .find(|event| event.fields.get("asset") == Some(&hex(x.to_bits())))
        .unwrap();
    assert_eq!(x_published.parent, Some(*x_load));
    assert_eq!(x_published.fields.get("current").map(String::as_str), Some("true"));
    assert_eq!(x_published.fields.get("version"), Some(&hex(cooked.version().to_bits())));
    let generation = store.generation().to_string();
    assert!(published.iter().any(|event| event.fields.get("generation") == Some(&generation)));
    assert!(capture.store_events(events, Level::WARN).is_empty());

    // A request that does nothing emits nothing.
    let (spans, events) = (capture.span_count(), capture.event_count());
    store.request_newest(x, LoadPriority(1));
    store.request(dependency, dependency_cooked.version(), LoadPriority(1));
    store.request_newest(AssetId::NONE, LoadPriority(1));
    assert_eq!((capture.span_count(), capture.event_count()), (spans, events));

    // A mount that makes a published version current again: `silo.current`, and a mount's
    // own cause.
    let newer = text(b"newer x", [dependency]);
    env.provide(&store, &[(x, newer.clone())]);
    env.settle(&store);
    // The newer version's `silo.publish` is told after the lock of the step on a background
    // worker that published it, and can come after `settled()` resolved: its load's span
    // closes only after it.
    capture.closed(0, "silo.load");
    let events = capture.event_count();
    let from = capture.span_count();
    env.mount(&store, path).unwrap();
    let (_, remount) = only(capture, from, "silo.mount");
    assert_eq!(remount.field("requested"), Some("0"));
    let current = capture.store_events(events, Level::INFO);
    assert_eq!(current.len(), 1, "{current:#?}");
    assert_eq!(current[0].name, "silo.current");
    assert_eq!(current[0].fields.get("asset"), Some(&hex(x.to_bits())));
    assert_eq!(current[0].fields.get("version"), Some(&hex(cooked.version().to_bits())));
    assert_eq!(current[0].fields.get("generation"), Some(&store.generation().to_string()));
    env.shutdown();
}

#[test]
fn a_mount_accepts_its_loads_with_its_own_cause() {
    let capture = capture();
    let env = Env::new("spans_mount_cause");
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let x = id("x");
    env.provide(&store, &[(x, text(b"one", []))]);
    store.request_newest(x, LoadPriority(0));
    env.settle(&store);
    let from = capture.span_count();
    env.provide(&store, &[(x, text(b"two", []))]);
    env.settle(&store);
    let (mount, span) = only(capture, from, "silo.mount");
    assert_eq!(span.field("requested"), Some("1"));
    let (_, load) = only(capture, from, "silo.load");
    assert_eq!(load.parent, None, "a root, also when accepted inside the mount's span");
    assert_ne!(load.parent, Some(mount));
    assert_eq!(load.field("cause"), Some("mount"));
    assert_eq!(load.field("priority"), Some("0"));
    env.shutdown();
}

#[test]
fn every_recorded_failure_is_one_warn_inside_its_load() {
    let capture = capture();
    let env = Env::new("spans_failures");
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let (refused, dependant, missing) = (id("refused"), id("dependant"), id("missing"));
    let refused_cooked = gated(b"refuse", []);
    env.provide(
        &store,
        &[(refused, refused_cooked.clone()), (dependant, text(b"dependant", [refused]))],
    );

    // Ended inside the call: no entry, so no version and no kind.
    let events = capture.event_count();
    let from = capture.span_count();
    store.request_newest(missing, LoadPriority(0));
    let (load, span) = only(capture, from, "silo.load");
    assert_eq!(span.field("asset"), Some(hex(missing.to_bits()).as_str()));
    assert_eq!(span.field("version"), None);
    assert_eq!(span.field("kind"), None);
    assert_eq!(span.field("error"), Some("NotFound"));
    let warned = capture.store_events(events, Level::WARN);
    assert_eq!(warned.len(), 1);
    assert_eq!(warned[0].parent, Some(load));
    assert_eq!(warned[0].fields.get("kind").map(String::as_str), Some("NotFound"));
    assert!(!warned[0].fields.contains_key("version"));

    // A loader's refusal, and a dependant failed for it.
    let events = capture.event_count();
    let from = capture.span_count();
    store.request_newest(dependant, LoadPriority(0));
    env.settle(&store);
    let loads = capture.closed(from, "silo.load");
    assert_eq!(loads.len(), 2);
    let warned = capture.store_events(events, Level::WARN);
    assert_eq!(warned.len(), 2, "{warned:#?}");
    for event in &warned {
        let (_, span) = loads.iter().find(|(at, _)| event.parent == Some(*at)).unwrap();
        assert_eq!(span.field("asset"), event.fields.get("asset").map(String::as_str));
        assert_eq!(span.field("error"), Some("InvalidData"));
        assert_eq!(event.fields.get("kind").map(String::as_str), Some("InvalidData"));
        assert!(event.fields.contains_key("message"), "{event:#?}");
    }
    let of_dependant = warned
        .iter()
        .find(|event| event.fields.get("asset") == Some(&hex(dependant.to_bits())))
        .unwrap();
    assert_eq!(of_dependant.fields.get("dependency"), Some(&hex(refused.to_bits())));
    let of_refused = warned
        .iter()
        .find(|event| event.fields.get("asset") == Some(&hex(refused.to_bits())))
        .unwrap();
    assert_eq!(of_refused.fields.get("version"), Some(&hex(refused_cooked.version().to_bits())));
    assert!(!of_refused.fields.contains_key("dependency"));

    // Nothing else at `INFO` or above.
    let others: Vec<_> = capture
        .events()
        .iter()
        .filter(|event| event.target == "silo" && event.level <= Level::INFO)
        .filter(|event| event.level != Level::WARN)
        .filter(|event| event.name != "silo.publish" && event.name != "silo.current")
        .cloned()
        .collect();
    assert!(others.is_empty(), "{others:#?}");
    env.shutdown();
}

/// A pack of `ENTRIES` raw entries over a sparse payload area of `ENTRIES * STRIDE`
/// bytes, written in place by std: the payloads need not exist for a mount.
const ENTRIES: u64 = 100_000;
const STRIDE: u64 = 3_000;

#[test]
fn a_mount_of_100000_entries_is_one_open_and_two_reads() {
    let capture = capture();
    let env = Env::new("spans_mount_cost");
    let entries: Vec<RawEntry> =
        (1..=ENTRIES).map(|n| RawEntry::raw(n, n, (n - 1) * STRIDE, STRIDE)).collect();
    let index = index(ENTRIES as u32, &entries);
    let payload_len = ENTRIES * STRIDE;
    let path = env.dir.join("large.pack");
    let mut file = std::fs::File::create(&path).unwrap();
    file.set_len(payload_len).unwrap();
    file.seek(SeekFrom::Start(payload_len)).unwrap();
    file.write_all(&index).unwrap();
    file.write_all(&trailer(index.len() as u64, xxh64(&index, 0), 1, 0)).unwrap();
    drop(file);
    let size = payload_len + index.len() as u64 + 24;

    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let from = capture.span_count();
    let started = Instant::now();
    env.mount(&store, path.clone()).unwrap();
    let elapsed = started.elapsed();

    let (mount, span) = only(capture, from, "silo.mount");
    assert_eq!(span.field("assets"), Some(ENTRIES.to_string().as_str()));
    let (_, open) = only(capture, from, "io.open");
    assert_eq!(open.parent, Some(mount));
    let reads: Vec<(u64, u64)> = capture
        .closed(from, "io.read")
        .iter()
        .map(|(_, read)| {
            assert_eq!(read.parent, Some(mount));
            let number = |name| read.field(name).unwrap().parse::<u64>().unwrap();
            (number("offset"), number("len"))
        })
        .collect();
    let index_len = index.len() as u64;
    assert_eq!(reads, [(size - 24, 24), (size - 24 - index_len, index_len)]);
    let names: Vec<&str> = capture.spans()[from..].iter().map(|span| span.name).collect();
    assert_eq!(names.len(), 4, "the mount, its open and its two reads: {names:?}");

    // The last entry is mounted: its exact version is accepted from this pack.
    let last = lactose_asset_api::AssetVersion::from_bits(ENTRIES).unwrap();
    store.request(AssetId::from_bits(ENTRIES), last, LoadPriority(0));
    let load = capture.named(from, "silo.load");
    assert_eq!(load.len(), 1);

    let uptime = std::process::Command::new("uptime").output().map(|out| out.stdout);
    let uptime = uptime.map(|out| String::from_utf8_lossy(&out).trim().to_owned());
    eprintln!(
        "mount cost: {ENTRIES} entries, index {index_len} bytes, file {size} bytes: {elapsed:?} \
         (uptime: {})",
        uptime.unwrap_or_default()
    );
    drop(store);
    std::fs::remove_file(path).unwrap();
    env.shutdown();
}

// ---- Residency: the window, cancellation and the sliced check ----

/// The asset of each `io.read` span from index `from` on that a load made: its parent
/// `silo.load` span's `asset`.
fn reads_of_loads(capture: &Capture, from: usize) -> Vec<String> {
    let spans = capture.spans();
    let reads = spans[from..].iter().filter(|span| span.name == "io.read");
    let parents = reads.filter_map(|read| read.parent.map(|parent| &spans[parent]));
    parents
        .filter(|parent| parent.name == "silo.load")
        .map(|load| load.field("asset").unwrap().to_owned())
        .collect()
}

/// A load the window holds back has no task: cancelled before it started, it submits no
/// read and calls no loader.
#[test]
fn a_cancelled_load_that_had_not_started_reads_nothing() {
    let capture = capture();
    let env = Env::new("spans_cancelled_unstarted");
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let (first, second) = (id("first"), id("second"));
    env.provide(&store, &[(first, gated(b"first", [])), (second, gated(b"other", []))]);
    window(&store, 5);
    gate.hold(b"first");
    let from = capture.span_count();
    let running = store.hold(&set_of([first]), NOW);
    gate.wait_entered(b"first");
    let waiting = store.hold(&set_of([second]), NOW);
    store.release(waiting).unwrap();
    assert_eq!(stats(&store).cancelled, 1, "cancelled in the release's step");
    gate.open_all();
    env.settle(&store);

    assert_eq!(reads_of_loads(capture, from), [hex(first.to_bits())], "one read, the first's");
    assert_eq!(gate.entered(), [b"first".to_vec()], "one loader call, the first's");
    let version = gated(b"other", []).version();
    assert!(matches!(store.get(second, version), Readiness::Pending), "nothing recorded");
    store.release(running).unwrap();
    env.shutdown();
}

/// The window bounds the reads submitted: with every loader call held and a window of
/// two loads, each round's hold of six starts two, and its release cancels the six, two of
/// them inside their loader's calls, which leave the window at once and are let go only
/// after the next round's two have started.
#[test]
fn the_window_bounds_the_reads_submitted() {
    const ROUNDS: usize = 4;
    const SIX: usize = 6;
    let capture = capture();
    // Two calls of the window and two of the round before are held at once.
    let env = Env::with_background_workers("spans_window_bounds", 4);
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let bytes = |round: usize, at: usize| format!("round {round} asset {at}").into_bytes();
    let size = bytes(0, 0).len() as u64;
    let mut rounds = Vec::new();
    for round in 0..ROUNDS {
        let ids: Vec<AssetId> = (0..SIX).map(|at| id(&format!("{round} {at}"))).collect();
        let pack: Vec<_> = ids
            .iter()
            .enumerate()
            .map(|(at, &asset)| (asset, gated(&bytes(round, at), [])))
            .collect();
        env.provide(&store, &pack);
        rounds.push(ids);
        for at in 0..SIX {
            gate.hold(&bytes(round, at));
        }
    }
    window(&store, 2 * size);

    let mut before: Vec<Vec<u8>> = Vec::new();
    for (round, ids) in rounds.iter().enumerate() {
        let from = capture.span_count();
        let held = store.hold(&set_of(ids.iter().copied()), NOW);
        // The hold accepts its members in ascending ID order, and the window starts the
        // first two of them.
        let mut started = ids.clone();
        started.sort();
        let mut expected: Vec<String> = started[..2].iter().map(|id| hex(id.to_bits())).collect();
        expected.sort();
        let mut seen = Vec::new();
        eventually("the window's two loads entered their calls", || {
            seen = gate.entered().into_iter().filter(|call| !before.contains(call)).collect();
            seen.len() >= 2
        });
        let mut reads = reads_of_loads(capture, from);
        reads.sort();
        assert_eq!(reads, expected, "round {round}: the window's two reads alone");
        let now = stats(&store);
        assert_eq!(now.in_flight_bytes, 2 * size, "round {round}");
        assert!(now.in_flight_peak <= 2 * size, "round {round}: the peak passed the window");
        // The round before's cancelled calls are let go only now: they left the window at
        // their cancellation, and the window's two started beside them.
        for call in &before {
            gate.open(call);
        }
        store.release(held).unwrap();
        assert_eq!(stats(&store).in_flight_bytes, 0, "round {round}: the window empties");
        before.extend(seen);
    }
    gate.open_all();
    env.settle(&store);
    assert_eq!(gate.entered().len(), 2 * ROUNDS, "no load outside the window called its loader");
    assert_eq!(stats(&store).cancelled, (SIX * ROUNDS) as u64);
    assert_eq!(stats(&store).resident_bytes, 0, "a cancelled load publishes nothing");
    env.shutdown();
}

/// A wider window starts the loads that wait in the step that widens it, with no load
/// ending first.
#[test]
fn a_larger_window_starts_waiting_loads_in_its_step() {
    let env = Env::with_background_workers("spans_window_widens", 4);
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let names = ["one", "two", "six", "ten"];
    let assets: Vec<_> = names.iter().map(|name| (id(name), gated(name.as_bytes(), []))).collect();
    env.provide(&store, &assets);
    window(&store, 3);
    gate.hold_all();
    let held = store.hold(&set_of(assets.iter().map(|(asset, _)| *asset)), NOW);
    eventually("one load entered its call", || gate.entered().len() == 1);
    assert_eq!(stats(&store).in_flight_bytes, 3);

    window(&store, 12);
    assert_eq!(stats(&store).in_flight_bytes, 12, "the step that widened it started three");
    eventually("every load entered its call with none ended", || gate.entered().len() == 4);
    assert!(gate.returned().is_empty());
    gate.open_all();
    env.settle(&store);
    assert_eq!(stats(&store).resident_bytes, 12);
    store.release(held).unwrap();
    env.shutdown();
}

/// The version check yields between pieces: a load of content six pieces long is polled
/// once more for each piece after the first, its span entered at each poll. The piece is
/// 256 KiB (`README.md`, "Requests and loads", step 4).
#[test]
fn the_version_check_yields_between_pieces() {
    const PIECE: usize = 256 * 1024;
    const PIECES: usize = 6;
    let capture = capture();
    let env = Env::new("spans_check_pieces");
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let x = id("six pieces");
    let content: Vec<u8> = (0..(PIECES - 1) * PIECE + 1).map(|at| at as u8).collect();
    env.provide(&store, &[(x, text(&content, []))]);
    let from = capture.span_count();
    store.request_newest(x, NOW);
    env.settle(&store);
    assert!(store.newest(x).ready().is_some());
    let (_, load) = only(capture, from, "silo.load");
    assert!(
        load.entered > PIECES,
        "a poll for each piece after the first, besides the read's: {} entries",
        load.entered
    );
    env.shutdown();
}
