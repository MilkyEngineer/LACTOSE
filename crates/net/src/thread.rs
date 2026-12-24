//! The dedicated network thread (architecture section 5.1): one thread at
//! `ThreadClass::Network` that owns the network half of one end and pumps it, so that a
//! datagram is parsed when it arrives and not when a worker is free. A server and a whole
//! client each run one. Nothing needs it: a network half is an ordinary value its owner
//! pumps, which is how the swarm drives thirty-two client ends from a few threads and how
//! a recorded test drives every end from one, by instants of its own.
//!
//! This module is the one place in the crate that reads a clock.

use std::marker::PhantomData;
use std::time::{Duration, Instant};

use lactose_core::Result;
use lactose_net_host::transport::Transport;
use lactose_task::Platform;

use crate::client::ClientNetwork;
use crate::server::ServerNetwork;
use crate::transport::Wait;

/// The longest wait the thread asks of its transport before it pumps again. It is what
/// is asked, not what is kept: a platform's timer adds its own, and [`Wait`] says what
/// each transport does about that. What another thread handed a network half leaves at
/// the first pump after the wait in progress ends, and a datagram on a transport whose
/// `Wait` a datagram cannot wake is parsed then too.
///
/// Measured on macOS (an M1, by the reviewer's probe of D200's fix round): a receive
/// timeout of 1 ms lasted 1.26 ms at the median and 1.32 ms at the 99th percentile, with
/// a worst of 4 to 11 ms in a run, and an idle loop woke 786 times a second for 1.25% of
/// a core. Linux and Windows are not measured: lane `net-transport` owes both through CI
/// before it states a bound for either.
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
        todo!()
    }

    fn wait(&mut self, at_most: Duration) {
        todo!()
    }

    fn closed(&self) -> bool {
        todo!()
    }
}

impl<T: Transport + Wait> NetworkHalf for ServerNetwork<T> {}

impl<T: Transport + Wait> sealed::Sealed for ClientNetwork<T> {
    fn pump(&mut self, now: Instant) -> Instant {
        todo!()
    }

    fn wait(&mut self, at_most: Duration) {
        todo!()
    }

    fn closed(&self) -> bool {
        todo!()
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
/// reports the connection `Remote` or, on UDP, `TimedOut`.
pub struct NetworkThread<H: NetworkHalf> {
    half: PhantomData<H>,
}

impl<H: NetworkHalf> NetworkThread<H> {
    /// Starts the thread through `platform` (a `ThreadSpec` of `ThreadClass::Network`,
    /// `name` as given, index 0), moves `half` to it and returns at once. Fails as
    /// `Platform::spawn_thread` fails; `half` is then dropped, which closes its end.
    pub fn spawn(platform: &dyn Platform, name: &str, half: H) -> Result<Self> {
        todo!()
    }

    /// Sets the flag, waits for the thread and hands the half back, so that its owner
    /// can read its counters or pump it to its close. The loop ends after the first pump
    /// that begins once the flag is set, so this returns within the wait in progress
    /// ([`MAX_WAIT`] as the platform keeps it) and two pumps. Fails with `Cancelled` if
    /// the thread ended without handing the half back, which only a panic on it does.
    pub fn stop(self) -> Result<H> {
        todo!()
    }
}
