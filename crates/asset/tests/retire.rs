//! Retiring a pack (`README.md`, "Residency", "Retiring a pack"): the mount order and the
//! named versions after it, the reload of what it renamed, `NotFound` for a path not
//! mounted, and the descriptor closed after the last read on it.

#![forbid(unsafe_code)]

use crate::common;

use common::*;
use lactose_asset::Storage;
use lactose_asset_api::{
    AssetCatalog, AssetResidency, CookedAsset, LoadPriority, PublishedAssets, Readiness,
};
use lactose_core::ErrorKind;

const NOW: LoadPriority = LoadPriority(0);

#[test]
fn a_retirement_renames_by_the_mount_order_and_reloads_what_it_renamed() {
    let env = Env::new("retire_order");
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let (a, b) = (id("a"), id("b"));
    let (one, two, three) = (text(b"one", []), text(b"two", []), text(b"three", []));
    let first = env.pack(&[(a, one.clone()), (b, text(b"b", []))], Storage::Raw);
    let second = env.pack(&[(a, two.clone())], Storage::Raw);
    let third = env.pack(&[(a, three.clone())], Storage::Raw);
    for path in [&first, &second, &third] {
        env.mount(&store, path.clone()).unwrap();
    }
    store.request_newest(a, NOW);
    env.settle(&store);
    assert_eq!(newest_version(&store, a), Readiness::Ready(three.version()));

    // Named by the latest place that remains, and reloaded since a request follows it;
    // the version it named stays while its claim keeps it.
    store.retire(&third).unwrap();
    env.settle(&store);
    assert_eq!(newest_version(&store, a), Readiness::Ready(two.version()));
    assert!(store.get(a, three.version()).ready().is_some(), "claimed, so resident");

    // A version only a retired pack held is `NotFound` by exact request once unloaded.
    store.unload(a, three.version());
    assert!(matches!(store.get(a, three.version()), Readiness::Pending), "unloaded");
    store.request(a, three.version(), NOW);
    env.settle(&store);
    let failure = store.get(a, three.version()).map(|_| ());
    assert!(matches!(failure, Readiness::Failed(f) if f.kind == ErrorKind::NotFound));

    // A path is compared as given, and every pack mounted from it is retired. A path
    // mounted again takes a new place, the latest.
    env.mount(&store, first.clone()).unwrap();
    store.retire(&second).unwrap();
    env.settle(&store);
    assert_eq!(newest_version(&store, a), Readiness::Ready(one.version()));
    store.retire(&first).unwrap();
    env.settle(&store);
    assert_eq!(newest_version(&store, a), Readiness::Ready(one.version()), "named by none, kept");
    store.request_newest(b, NOW);
    env.settle(&store);
    let failure = store.newest(b).map(|_| ());
    assert!(matches!(failure, Readiness::Failed(f) if f.kind == ErrorKind::NotFound));

    // Nothing is mounted from these any more: `NotFound`, and nothing changes.
    let generation = store.generation();
    for path in [&first, &second, &third, &env.dir.join("never mounted.pack")] {
        let error = store.retire(path).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::NotFound, "{path:?}");
    }
    assert_eq!(store.generation(), generation);
    env.shutdown();
}

/// An exact version is read from the pack with the latest place that holds it, whichever
/// version the index names: seen by which packs hold it damaged, through mounts and
/// retirements that name it, name another version and name it again.
#[test]
fn an_exact_version_is_read_from_the_latest_pack_that_holds_it() {
    let env = Env::new("retire_source");
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let a = id("a");
    let (one, two) = (text(b"one", []), text(b"two", []));
    let intact = |cooked: &CookedAsset| pack(&[(a, cooked.clone())], Storage::Raw);
    let mut damaged = intact(&one);
    damaged[0] ^= 1;
    let read = |step: &str, expected: std::result::Result<(), ErrorKind>| {
        store.request(a, one.version(), NOW);
        env.settle(&store);
        let answer = match store.get(a, one.version()) {
            Readiness::Ready(_) => Ok(()),
            Readiness::Failed(failure) => Err(failure.kind),
            Readiness::Pending => panic!("{step}: settled"),
        };
        assert_eq!(answer, expected, "{step}");
        store.unload(a, one.version());
    };
    let mount = |bytes: Vec<u8>| {
        let path = env.write(bytes);
        env.mount(&store, path.clone()).unwrap();
        path
    };

    let first = mount(intact(&one));
    read("the only pack", Ok(()));
    let second = mount(damaged);
    read("named, by a later pack that is damaged", Err(ErrorKind::InvalidData));
    let other = mount(intact(&two));
    read("another version named, the damaged pack the later of two", Err(ErrorKind::InvalidData));
    let last = mount(intact(&one));
    read("named again, by the latest", Ok(()));
    store.retire(&last).unwrap();
    read("the latest retired", Err(ErrorKind::InvalidData));
    store.retire(&second).unwrap();
    read("the damaged pack retired, the other version named", Ok(()));
    store.retire(&other).unwrap();
    read("named by the first pack once more", Ok(()));
    store.retire(&first).unwrap();
    read("held by none", Err(ErrorKind::NotFound));
    env.shutdown();
}

/// The open descriptors of this process on the file at `path`: the links of
/// `/proc/self/fd` that name it.
#[cfg(target_os = "linux")]
fn descriptors_on(path: &std::path::Path) -> usize {
    let path = std::fs::canonicalize(path).unwrap();
    let entries = std::fs::read_dir("/proc/self/fd").unwrap();
    let named = entries.filter_map(|entry| std::fs::read_link(entry.ok()?.path()).ok());
    named.filter(|named| *named == path).count()
}

/// The open descriptors of this process on the file at `path`, as `lsof` lists them: the
/// entries of macOS's `/dev/fd` carry no file's identity.
#[cfg(target_os = "macos")]
fn descriptors_on(path: &std::path::Path) -> usize {
    let path = std::fs::canonicalize(path).unwrap();
    let pid = std::process::id().to_string();
    let listed = std::process::Command::new("lsof")
        .args(["-n", "-P", "-a", "-p", &pid, "-d", "0-65535", "-Fn"])
        .output()
        .expect("lsof");
    let named = format!("n{}", path.display());
    String::from_utf8_lossy(&listed.stdout).lines().filter(|line| *line == named).count()
}

/// A retired pack's descriptor closes when the last read on it has ended, not at the
/// retirement: a read queued behind a FIFO's open on the pool's one thread holds it, and
/// its load, which a claim alone wants, runs to its end from the retired pack.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_retired_packs_descriptor_closes_after_its_last_read() {
    use std::future::Future;
    use std::task::{Context, Waker};

    let env = Env::one_thread_each("retire_descriptor");
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let x = id("x");
    let cooked = text(b"read after the retirement", []);
    let path = env.pack(&[(x, cooked.clone())], Storage::Raw);
    assert_eq!(descriptors_on(&path), 0);
    env.mount(&store, path.clone()).unwrap();
    assert_eq!(descriptors_on(&path), 1, "a mounted pack's descriptor");

    let fifo = env.dir.join("held.fifo");
    let _ = std::fs::remove_file(&fifo);
    let made = std::process::Command::new("mkfifo").arg(&fifo).status().unwrap();
    assert!(made.success(), "mkfifo");
    let mut held = Box::pin(env.io.open(fifo.clone()));
    assert!(held.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending());
    store.request_newest(x, NOW);
    // The load's task has submitted its read once the one worker has run another task.
    env.drain(1);

    store.retire(&path).unwrap();
    assert_eq!(descriptors_on(&path), 1, "the queued read holds it");
    // An open for writing waits for a reader: on a thread of its own, so that a pool that
    // never opens the FIFO fails the test here rather than hanging it.
    let (opened, writer_opened) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(std::fs::OpenOptions::new().write(true).open(&fifo).unwrap());
        let _ = opened.send(());
    });
    writer_opened.recv_timeout(LIMIT).expect("the pool's thread opened the FIFO for reading");
    env.wait(held).expect("the held open returned");
    env.settle(&store);
    // The load a claim alone wanted ran to its end from the retired pack, resident under
    // its claim; the asset no pack names answers `newest` with the failure the
    // retirement recorded.
    assert!(store.get(x, cooked.version()).ready().is_some(), "read from the retired pack");
    let unnamed =
        lactose_asset_api::AssetFailure { id: x, version: None, kind: ErrorKind::NotFound };
    assert!(matches!(store.newest(x), Readiness::Failed(failure) if failure == unnamed));
    eventually("the descriptor closed after the read", || descriptors_on(&path) == 0);
    env.shutdown();
}

fn newest_version(
    store: &lactose_asset::Store,
    id: lactose_asset_api::AssetId,
) -> Readiness<lactose_asset_api::AssetVersion> {
    store.newest(id).map(|handle| handle.version())
}
