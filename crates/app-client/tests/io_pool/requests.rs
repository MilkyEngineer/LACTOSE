//! What the IO pool was asked and when it worked, from `lactose-io`'s request spans
//! (`crates/io/README.md`, "Spans"): a subscriber that takes the target `io` alone and keeps
//! instants, so that nothing is computed while a walk runs.

use std::cell::Cell;
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::Interest;
use tracing::{Metadata, Subscriber};

use crate::support::lock;

/// The span of a read of an open file.
const READ: &str = "io.read";

/// One request: its span's name and fields, when it was submitted, and when a pool's thread
/// entered it and left it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Request {
    name: &'static str,
    /// The handle read, by the pool's number for it.
    pub file: u64,
    /// The bytes read.
    pub len: u64,
    pub made: Instant,
    worked: Option<(Instant, Instant)>,
}

impl Request {
    /// A read of `len` bytes of `file` made at `made` and worked on over `worked`.
    #[cfg(test)]
    pub fn read(file: u64, len: u64, made: Instant, worked: (Instant, Instant)) -> Self {
        Self { name: READ, file, len, made, worked: Some(worked) }
    }

    pub fn is_read(&self) -> bool {
        self.name == READ
    }

    /// From a pool's thread entering it to its leaving it.
    pub fn worked(&self) -> (Instant, Instant) {
        self.worked.expect("a request the pool has run")
    }

    /// From its submit to a pool's thread entering it: the queue.
    pub fn queued(&self) -> Duration {
        self.worked().0 - self.made
    }

    /// What the pool's thread took over it.
    pub fn took(&self) -> Duration {
        let (entered, left) = self.worked();
        left - entered
    }
}

/// The span's fields this file keeps.
#[derive(Default)]
struct Fields {
    file: u64,
    len: u64,
}

impl Visit for Fields {
    fn record_u64(&mut self, field: &Field, value: u64) {
        match field.name() {
            "file" => self.file = value,
            "len" => self.len = value,
            _ => {}
        }
    }

    fn record_debug(&mut self, _: &Field, _: &dyn std::fmt::Debug) {}
}

/// Every request made since the last [`take`](Self::take), in the order they were submitted.
/// A span's ID is its request's place here and one more.
#[derive(Default)]
pub struct Requests {
    kept: Mutex<Vec<Request>>,
    /// Told once so many reads are kept.
    awaited: Mutex<Option<(usize, mpsc::Sender<()>)>>,
}

impl Requests {
    /// The process's subscriber, installed at the first call; nextest gives each test a
    /// process of its own.
    pub fn listen() -> &'static Self {
        static REQUESTS: OnceLock<&'static Requests> = OnceLock::new();
        REQUESTS.get_or_init(|| {
            let requests: &'static Requests = Box::leak(Box::default());
            tracing::subscriber::set_global_default(requests).expect("no other subscriber");
            requests
        })
    }

    /// The requests kept, none of them left behind: once the pool that ran them has stopped,
    /// since a span still open would be read as a later one.
    pub fn take(&self) -> Vec<Request> {
        std::mem::take(&mut *lock(&self.kept))
    }

    /// Resolves once `more` reads have been submitted after this call.
    pub fn after_reads(&self, more: usize) -> mpsc::Receiver<()> {
        let (tell, told) = mpsc::channel();
        let kept = lock(&self.kept).iter().filter(|request| request.is_read()).count();
        *lock(&self.awaited) = Some((kept + more, tell));
        told
    }

    /// Notes `now` on the request of `id`, where a thread of the pool is the one that asks.
    fn note(&self, id: &Id, note: impl FnOnce(&mut Request, Instant)) {
        let now = Instant::now();
        if on_the_pool() {
            let at = id.into_u64() as usize - 1;
            note(&mut lock(&self.kept)[at], now);
        }
    }
}

/// Whether this thread is one of the pool's, which `lactose-io` names `io-<n>`.
fn on_the_pool() -> bool {
    thread_local! {
        static KNOWN: Cell<Option<bool>> = const { Cell::new(None) };
    }
    KNOWN.with(|known| {
        known.get().unwrap_or_else(|| {
            let thread = std::thread::current();
            let index = thread.name().and_then(|name| name.strip_prefix("io-"));
            let is = index.is_some_and(|index| index.parse::<u32>().is_ok());
            known.set(Some(is));
            is
        })
    })
}

impl Subscriber for &'static Requests {
    fn register_callsite(&self, metadata: &'static Metadata<'static>) -> Interest {
        if self.enabled(metadata) { Interest::always() } else { Interest::never() }
    }

    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.is_span() && metadata.target() == "io"
    }

    fn new_span(&self, attributes: &Attributes<'_>) -> Id {
        let made = Instant::now();
        let mut fields = Fields::default();
        attributes.record(&mut fields);
        let name = attributes.metadata().name();
        let mut kept = lock(&self.kept);
        kept.push(Request { name, file: fields.file, len: fields.len, made, worked: None });
        let id = Id::from_u64(kept.len() as u64);
        if name == READ {
            let mut awaited = lock(&self.awaited);
            if let Some((reads, tell)) = &*awaited
                && kept.iter().filter(|request| request.is_read()).count() == *reads
            {
                // A receiver dropped since asks for nothing.
                let _ = tell.send(());
                *awaited = None;
            }
        }
        id
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, _: &tracing::Event<'_>) {}

    fn enter(&self, id: &Id) {
        self.note(id, |request, now| {
            request.worked.get_or_insert((now, now));
        });
    }

    fn exit(&self, id: &Id) {
        self.note(id, |request, now| {
            request.worked.as_mut().expect("entered on this thread").1 = now;
        });
    }
}
