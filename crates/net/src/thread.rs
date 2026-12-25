//! The dedicated network thread (architecture section 5.1): one thread at
//! `ThreadClass::Network` that owns the network half of one end and pumps it, so that a
//! datagram is parsed when it arrives and not when a worker is free. A server and a whole
//! client each run one. Nothing needs it: a network half is an ordinary value its owner
//! pumps, which is how the swarm drives thirty-two client ends from a few threads and how
//! a recorded test drives every end from one, by instants of its own.
//!
//! This module is the one place in the crate that reads a clock.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use lactose_core::{Error, ErrorKind, Result, ThreadClass};
use lactose_net_host::transport::Transport;
use lactose_task::{Platform, ThreadHandle, ThreadSpec};

use crate::client::ClientNetwork;
use crate::server::ServerNetwork;
use crate::transport::Wait;

/// The longest wait the thread asks of its transport before it pumps again. It is what
/// is asked, not what is kept: a platform's timer adds its own, and [`Wait`] says what
/// each transport does about that. What another thread handed a network half leaves at
/// the first pump after the wait in progress ends, and a datagram on a transport whose
/// `Wait` a datagram cannot wake is parsed then too.
///
/// `README.md`, "What a wait costs", has the figures.
pub const MAX_WAIT: Duration = Duration::from_millis(1);

mod sealed {
    use std::time::{Duration, Instant};

    /// What the thread's loop calls. Changeable: nothing outside the crate can name it.
    pub trait Sealed {
        fn pump(&mut self, now: Instant) -> Instant;
        fn wait(&mut self, at_most: Duration);
        fn closed(&self) -> bool;
    }
}

/// A network half the thread can run: [`ServerNetwork`] and [`ClientNetwork`] over a
/// transport that can [`Wait`], and nothing else. Sealed.
pub trait NetworkHalf: sealed::Sealed + Send + 'static {}

impl<T: Transport + Wait> sealed::Sealed for ServerNetwork<T> {
    fn pump(&mut self, now: Instant) -> Instant {
        Self::pump(self, now)
    }

    fn wait(&mut self, at_most: Duration) {
        self.transport.wait(at_most);
    }

    fn closed(&self) -> bool {
        Self::closed(self)
    }
}

impl<T: Transport + Wait> NetworkHalf for ServerNetwork<T> {}

impl<T: Transport + Wait> sealed::Sealed for ClientNetwork<T> {
    fn pump(&mut self, now: Instant) -> Instant {
        Self::pump(self, now)
    }

    fn wait(&mut self, at_most: Duration) {
        self.transport.wait(at_most);
    }

    fn closed(&self) -> bool {
        Self::closed(self)
    }
}

impl<T: Transport + Wait> NetworkHalf for ClientNetwork<T> {}

/// A running network thread and the half it owns.
///
/// The loop: read the flag [`stop`](Self::stop) sets; `pump(Instant::now())`; if the
/// flag had been set when it was read, or the half is closed, end; else wait in the
/// transport until a datagram may be ready, until the instant the pump said it next has
/// something due, or for [`MAX_WAIT`], whichever is first; again. The flag is read
/// before the pump and acted on after it, so everything another thread handed the half
/// before it called `stop` is taken by a pump that begins after the flag was set: a
/// `leave` or a `shutdown` followed by `stop` sends its reason. Between pumps the thread
/// sleeps in the operating system, and a datagram is parsed as soon as the thread runs
/// after it arrives.
///
/// Dropping this without `stop` ends the loop the same way and does not wait for it. The
/// thread then drops the half as its last act, and a half that is dropped sends nothing
/// more: what the last pump sent is all its peers hear, and a peer that heard no reason
/// reports the connection `Remote` or, on UDP, `TimedOut`. A half whose thread had ended
/// by itself is dropped with this.
pub struct NetworkThread<H: NetworkHalf> {
    shared: Arc<Shared<H>>,
    /// Taken by `stop`, which waits for the thread.
    thread: Option<ThreadHandle>,
}

struct Shared<H> {
    stop: AtomicBool,
    slot: Mutex<Slot<H>>,
}

/// Where the thread leaves its half.
enum Slot<H> {
    /// The thread has it.
    Running,
    /// The thread has ended, and its half waits for `stop`.
    Ended(H),
    /// Nobody will take it: the thread drops it. Without this state the half would be
    /// dropped by whichever of the thread and the dropped handle let go of the slot last, and
    /// so at times by the caller, which dropping a handle promises not to do.
    Abandoned,
}

impl<H> Shared<H> {
    /// Asks the loop to end: `Release`, against the `Acquire` of [`run`], so that what the
    /// caller handed to the half before is there for the last pump.
    fn ask_to_end(&self) {
        self.stop.store(true, Ordering::Release);
    }

    /// Nothing panics while it holds the lock.
    fn slot(&self) -> MutexGuard<'_, Slot<H>> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<H: NetworkHalf> NetworkThread<H> {
    /// Starts the thread through `platform` (a `ThreadSpec` of `ThreadClass::Network`,
    /// `name` as given, index 0), moves `half` to it and returns at once. Fails as
    /// `Platform::spawn_thread` fails; `half` is then dropped, which closes its end.
    pub fn spawn(platform: &dyn Platform, name: &str, half: H) -> Result<Self> {
        let shared =
            Arc::new(Shared { stop: AtomicBool::new(false), slot: Mutex::new(Slot::Running) });
        let spec =
            ThreadSpec { name: name.to_owned(), class: ThreadClass::Network, index_in_class: 0 };
        let of_thread = Arc::clone(&shared);
        let body = Box::new(move || {
            let half = run(half, &of_thread.stop);
            let mut slot = of_thread.slot();
            if matches!(*slot, Slot::Abandoned) {
                // Not under the lock: dropping a half runs code of its transport.
                drop(slot);
                drop(half);
            } else {
                *slot = Slot::Ended(half);
            }
        });
        let thread = platform.spawn_thread(spec, body)?;
        Ok(Self { shared, thread: Some(thread) })
    }

    /// Sets the flag, waits for the thread and hands the half back, so that its owner
    /// can read its counters or pump it to its close. The loop ends after the first pump
    /// that begins once the flag is set, so this returns within the wait in progress
    /// ([`MAX_WAIT`] as the platform keeps it) and two pumps. Fails with `Cancelled` if
    /// the thread ended without handing the half back, which only a panic on it does.
    pub fn stop(mut self) -> Result<H> {
        self.shared.ask_to_end();
        if let Some(thread) = self.thread.take() {
            thread.join();
        }
        match std::mem::replace(&mut *self.shared.slot(), Slot::Abandoned) {
            Slot::Ended(half) => Ok(half),
            Slot::Running | Slot::Abandoned => Err(Error::new(
                ErrorKind::Cancelled,
                "the network thread ended without handing its half back: it panicked",
            )),
        }
    }
}

impl<H: NetworkHalf> Drop for NetworkThread<H> {
    fn drop(&mut self) {
        // The flag after the slot, so that a thread that ends for the flag finds the slot
        // abandoned.
        let left = std::mem::replace(&mut *self.shared.slot(), Slot::Abandoned);
        self.shared.ask_to_end();
        drop(left);
    }
}

/// The thread's loop. The flag is read before the pump and acted on after it: `Acquire`
/// against the `Release` of [`Shared::ask_to_end`], so what was handed to the half before is
/// there for the pump.
fn run<H: NetworkHalf>(mut half: H, stop: &AtomicBool) -> H {
    loop {
        let last = stop.load(Ordering::Acquire);
        let due = half.pump(Instant::now());
        if last || half.closed() {
            return half;
        }
        half.wait(MAX_WAIT.min(due.saturating_duration_since(Instant::now())));
    }
}

#[cfg(test)]
mod tests;
