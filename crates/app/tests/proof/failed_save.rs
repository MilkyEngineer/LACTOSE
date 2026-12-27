//! A save that does not reach its slot, and one that does and cannot say for how long
//! (`README.md`, "Saves and loads", *A save that fails*): the policy logs each, the server
//! steps on, and a caller tells the two apart. The failures are the IO pool's own hook's.

use std::io::ErrorKind as Os;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lactose_app::{Headless, HeadlessConfig, Start, Workers, WorldConfig, load as app_load};
use lactose_asset_api::Budgets;
use lactose_core::{Error, ErrorKind, Tick};
use lactose_io::DurabilityUnknown;
use lactose_io::hooks::{ReplaceStep, fail_next_replace};
use lactose_sim::TickInput;
use tracing::Level;

use crate::common::{Content, GAME, capture, load, logged};

/// A headless app over region 1, three ticks in, and its empty save directory.
struct Saving {
    app: Headless,
    dir: PathBuf,
    slot: PathBuf,
}

impl Saving {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("lactose-app-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let content: Arc<Content> = Content::new();
        let config = HeadlessConfig {
            workers: Workers {
                frame_workers: Some(2),
                background_workers: Some(1),
                ..Workers::default()
            },
            world: WorldConfig::headless(),
            start: Start::Fresh,
            saves: Some(dir.clone()),
            packs: None,
            budgets: Budgets::UNBOUNDED,
        };
        let mut app = Headless::start(&GAME, config).expect("the app starts");
        let out = app.step(load(&content, [1])).expect("the step");
        assert!(out.failures.is_empty(), "{out:?}");
        let mut saving = Self { app, slot: dir.join("slot.sav"), dir };
        saving.step(2);
        saving
    }

    fn step(&mut self, ticks: u32) {
        let from = self.app.tick();
        for _ in 0..ticks {
            let out = self.app.step(TickInput::default()).expect("the server steps on");
            assert!(out.failures.is_empty(), "{out:?}");
        }
        assert_eq!(self.app.tick(), Tick(from.0 + ticks));
    }

    /// A save into the slot that must succeed: the slot's bytes, which hold this tick.
    fn saved(&mut self) -> Vec<u8> {
        self.app.save(self.slot.clone()).expect("the save");
        let bytes = self.bytes();
        assert_eq!(saved_tick(&bytes), self.app.tick());
        bytes
    }

    /// A save into the slot whose replace fails at `step` as the system says `os`.
    fn failed(&mut self, step: ReplaceStep, os: Os) -> Error {
        fail_next_replace(&self.slot, step, os);
        self.app.save(self.slot.clone()).expect_err("the replace was made to fail")
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.slot).expect("the slot")
    }

    /// The directory holds the slot and nothing else: no temporary.
    fn assert_only_the_slot(&self) {
        assert_eq!(names(&self.dir), ["slot.sav"]);
    }

    fn end(self) {
        self.app.shutdown();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).expect("the directory");
    entries.map(|entry| entry.expect("an entry").file_name().into_string().unwrap()).collect()
}

fn saved_tick(file: &[u8]) -> Tick {
    app_load(&GAME, file).expect("the slot holds a whole save").tick
}

/// The disk fills while a save is written: the policy logs it, the server steps on, the slot
/// holds the save before it byte for byte, no temporary is left, and the next save into the
/// slot succeeds.
#[test]
fn a_full_disk_is_logged_and_leaves_the_slot_and_the_server() {
    let log = capture();
    let mut saving = Saving::new("full-disk");
    let first = saving.saved();
    saving.step(3);

    let error = saving.failed(ReplaceStep::SyncTemporary, Os::StorageFull);
    assert_eq!(error.kind(), ErrorKind::StorageFull, "{error}");
    assert!(!DurabilityUnknown::is_cause_of(&error), "the slot is untouched");
    assert_eq!(logged(&log, Level::WARN, "source=Save response=Log error=StorageFull"), 1);
    assert_eq!(logged(&log, Level::ERROR, ""), 0, "nothing stops");
    assert_eq!(saving.bytes(), first, "the previous save");
    saving.assert_only_the_slot();

    saving.step(3);
    assert_ne!(saving.saved(), first);
    saving.assert_only_the_slot();
    assert_eq!(logged(&log, Level::WARN, "source=Save"), 1, "the later save is no failure");
    saving.end();
}

/// The directory's sync fails after the rename: the new save is in the slot, the log line
/// says that its durability is unknown, and the caller tells it from a failure of the same
/// kind that left the slot as it was.
#[test]
fn a_directory_sync_that_fails_is_told_from_a_save_that_is_not_in_the_slot() {
    let log = capture();
    let mut saving = Saving::new("directory-sync");
    let first = saving.saved();
    saving.step(3);
    let unknown = "source=Save response=Log error=Io: ";

    // Before the rename: `Io`, and the slot is the previous save.
    let error = saving.failed(ReplaceStep::SyncTemporary, Os::PermissionDenied);
    assert_eq!(error.kind(), ErrorKind::Io, "{error}");
    assert!(!DurabilityUnknown::is_cause_of(&error), "{error}");
    assert_eq!(saving.bytes(), first);
    assert_eq!(logged(&log, Level::WARN, unknown), 1);
    assert_eq!(logged(&log, Level::WARN, "its durability is unknown"), 0);

    // After it: `Io` as well, and the slot is the new save, whole.
    let error = saving.failed(ReplaceStep::SyncDirectory, Os::PermissionDenied);
    assert_eq!(error.kind(), ErrorKind::Io, "{error}");
    assert!(DurabilityUnknown::is_cause_of(&error), "{error}");
    assert_eq!(saved_tick(&saving.bytes()), saving.app.tick());
    saving.assert_only_the_slot();
    assert_eq!(logged(&log, Level::WARN, unknown), 2);
    assert_eq!(logged(&log, Level::WARN, "its durability is unknown"), 1);
    assert_eq!(logged(&log, Level::ERROR, ""), 0, "nothing stops");

    saving.step(3);
    saving.saved();
    saving.assert_only_the_slot();
    saving.end();
}
