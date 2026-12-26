//! What one part of an end hands another: a vector behind a mutex. A sender appends to it
//! under the lock; its one reader takes the whole vector under the lock and reads it after
//! releasing. No code of a caller runs under the lock, and none is held across anything but
//! the append or the take, so no part ever holds two.
//!
//! The crate's README, "What the parts share", states what crosses and in what order.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use lactose_net_host::transport::ConnectionId;
use lactose_net_host::wire::MAX_QUEUED_DATAGRAMS_PER_CONNECTION;

/// See the module's text. `E` is one entry.
pub(crate) struct Mailbox<E>(Mutex<Slot<E>>);

pub(crate) struct Slot<E> {
    entries: Vec<E>,
    /// How many of `entries` came from each connection's datagrams.
    waiting: BTreeMap<ConnectionId, usize>,
    /// Whether the reader still reads. What is appended once it does not is freed at once.
    is_read: bool,
}

impl<E> Mailbox<E> {
    pub(crate) fn new() -> Self {
        Self(Mutex::new(Slot { entries: Vec::new(), waiting: BTreeMap::new(), is_read: true }))
    }

    /// Nothing panics while it holds the lock. The tests alone take it from without, to have
    /// another part stand still at an append.
    pub(crate) fn slot(&self) -> MutexGuard<'_, Slot<E>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Appends `entry`, or frees it here if nobody reads.
    pub(crate) fn push(&self, entry: E) {
        self.append(vec![entry]);
    }

    /// Appends `entries` in their order, with nothing of another sender between them, or
    /// frees them here if nobody reads.
    pub(crate) fn append(&self, mut entries: Vec<E>) {
        let mut slot = self.slot();
        if slot.is_read {
            slot.entries.append(&mut entries);
        }
        // What was not taken is freed after the lock is released.
        drop(slot);
        drop(entries);
    }

    /// Whether [`push_from`](Self::push_from) takes one more of `connection`. The reader
    /// alone makes room, so where one sender appends for a connection the answer holds until
    /// that sender's next append.
    pub(crate) fn has_room(&self, connection: ConnectionId) -> bool {
        let waiting = self.slot().waiting.get(&connection).copied().unwrap_or(0);
        waiting < MAX_QUEUED_DATAGRAMS_PER_CONNECTION
    }

    /// Appends what a datagram of `connection` held. `false`, freeing it, if
    /// `MAX_QUEUED_DATAGRAMS_PER_CONNECTION` of that connection wait here already.
    #[must_use]
    pub(crate) fn push_from(&self, connection: ConnectionId, entry: E) -> bool {
        let mut slot = self.slot();
        if !slot.is_read {
            drop(slot);
            drop(entry);
            return true;
        }
        let waiting = slot.waiting.entry(connection).or_default();
        if *waiting >= MAX_QUEUED_DATAGRAMS_PER_CONNECTION {
            drop(slot);
            drop(entry);
            return false;
        }
        *waiting += 1;
        slot.entries.push(entry);
        true
    }

    /// Everything that waits, in the order the appends took the lock.
    pub(crate) fn take(&self) -> Vec<E> {
        let mut slot = self.slot();
        slot.waiting.clear();
        std::mem::take(&mut slot.entries)
    }

    /// The reader reads no more: what waits is freed, by this call, and what is appended
    /// from now on by its appender.
    pub(crate) fn close(&self) {
        let mut slot = self.slot();
        slot.is_read = false;
        slot.waiting.clear();
        let entries = std::mem::take(&mut slot.entries);
        drop(slot);
        drop(entries);
    }

    pub(crate) fn is_read(&self) -> bool {
        self.slot().is_read
    }

    /// How many entries wait of which `of` is true. `of` runs under the lock and reads its
    /// argument's variant, nothing more.
    pub(crate) fn count(&self, of: fn(&E) -> bool) -> usize {
        self.slot().entries.iter().filter(|entry| of(entry)).count()
    }
}
