//! The files of an arm: a directory removed however the arm ends, a copy of the pack that is
//! in no cache, and the read that competes with the pool's. The last two are macOS's own
//! `/bin/dd`, whose `direct` flags set `F_NOCACHE`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::support::lock;

const DD: &str = "/bin/dd";

/// A directory made here and removed with all it holds, on a failure too.
pub struct Directory(PathBuf);

impl Directory {
    pub fn new(path: PathBuf) -> Self {
        std::fs::create_dir_all(&path).expect("a directory for the packs");
        Self(path)
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Copies `from` to `to` with neither read nor written through the cache, so that the first
/// read of `to` comes from the disk.
pub fn copy_uncached(from: &Path, to: &Path) {
    let mut of = std::ffi::OsString::from("of=");
    of.push(to);
    let said = dd(from).arg(of).arg("oflag=direct").output().expect("dd starts");
    assert!(said.status.success(), "dd: {}", String::from_utf8_lossy(&said.stderr));
    let size = |path: &Path| std::fs::metadata(path).expect("a pack").len();
    assert_eq!(size(to), size(from), "the whole pack is copied");
}

fn dd(from: &Path) -> Command {
    let mut read = std::ffi::OsString::from("if=");
    read.push(from);
    let mut dd = Command::new(DD);
    dd.args([read.as_os_str(), "iflag=direct".as_ref(), "bs=1m".as_ref()]).stdin(Stdio::null());
    dd
}

/// `dd` reading a file past the cache again and again, a process of its own each time and of
/// no scheduling class, until it is stopped or dropped.
pub struct Competitor {
    stopping: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    /// Resolves with the bytes the reads that ran to their end read.
    reading: Option<JoinHandle<u64>>,
}

impl Competitor {
    pub fn start(file: PathBuf) -> Self {
        let stopping = Arc::new(AtomicBool::new(false));
        let child = Arc::new(Mutex::new(None));
        let shared = (Arc::clone(&stopping), Arc::clone(&child));
        let reading = std::thread::spawn(move || {
            let (stopping, child) = shared;
            let mut bytes = 0;
            loop {
                let mut said = {
                    // Held across the start, so that a stop finds the child or none is started.
                    let mut child = lock(&child);
                    if stopping.load(Ordering::Acquire) {
                        return bytes;
                    }
                    let mut dd = dd(&file);
                    dd.stdout(Stdio::null()).stderr(Stdio::piped());
                    child.insert(dd.spawn().expect("dd starts")).stderr.take().expect("a pipe")
                };
                let mut text = String::new();
                // Ends when the child does, killed or not.
                let _ = said.read_to_string(&mut text);
                let mut ended = lock(&child).take().expect("the read under way");
                if ended.wait().expect("dd's end").success() {
                    bytes += transferred(&text).expect("the bytes dd says it read");
                } else {
                    assert!(stopping.load(Ordering::Acquire), "dd: {text}");
                }
            }
        });
        Self { stopping, child, reading: Some(reading) }
    }

    /// Kills the read under way and waits for it; the bytes read by those that ended.
    pub fn stop(mut self) -> u64 {
        self.end().expect("the competing read's thread")
    }

    fn end(&mut self) -> Option<u64> {
        let reading = self.reading.take()?;
        self.stopping.store(true, Ordering::Release);
        if let Some(child) = lock(&self.child).as_mut() {
            // One that has ended is waited for by its thread.
            let _ = child.kill();
        }
        reading.join().ok()
    }
}

impl Drop for Competitor {
    fn drop(&mut self) {
        let _ = self.end();
    }
}

/// The bytes of `dd`'s last line, `<n> bytes transferred in ...`.
fn transferred(said: &str) -> Option<u64> {
    let line = said.lines().find(|line| line.contains(" bytes transferred"))?;
    line.split_whitespace().next()?.parse().ok()
}
