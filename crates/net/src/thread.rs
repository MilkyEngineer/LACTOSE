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

/// The longest the thread waits in its transport before it pumps again: the most that
/// what another thread handed a network half waits before it is sent, and the most a
/// datagram waits for its parse on a transport whose [`Wait`] a datagram cannot wake.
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
/// The loop: `pump(Instant::now())`; if the half is closed or [`stop`](Self::stop) was
/// called, end; else wait in the transport until a datagram may be ready, until the
/// instant the pump said it next has something due, or for [`MAX_WAIT`], whichever is
/// first; again. So the thread sleeps in the operating system between datagrams, a
/// datagram is parsed as soon as the thread runs after it arrives, and what another
/// thread handed the half leaves within `MAX_WAIT`.
///
/// Dropping this without `stop` ends the loop the same way and does not wait for it.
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

    /// Ends the loop after the pump it is in, waits for the thread and hands the half
    /// back, so that its owner can read its counters or pump it to its close. Returns
    /// within [`MAX_WAIT`] and one pump. Fails with `Cancelled` if the thread ended
    /// without handing the half back, which only a panic on it does.
    pub fn stop(self) -> Result<H> {
        todo!()
    }
}
