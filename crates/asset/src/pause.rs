//! Pause points for the tests of lookups and steps, behind the feature `lookup-pause`,
//! which only this crate's dev-dependency on itself turns on (`README.md`, "What holds
//! these rules", and `tests/locking.rs`). Nothing here is part of the store's
//! interface.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, TryLockError};

use crate::published::Published;

/// Where a step that publishes calls the step hook.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StepPoint {
    /// Under the store's lock, before either slot is written.
    Locked,
    /// Holding the first slot's write lock.
    FirstSlot,
    /// Holding the second slot's write lock.
    SecondSlot,
}

/// The hook a step calls at each [`StepPoint`].
pub type StepHook = Arc<dyn Fn(StepPoint) + Send + Sync>;

/// The hook the next lookup calls while it holds its slot's read lock. Its argument tells
/// whether a writer of that slot would be refused at the moment it is called.
pub type LookupHook = Box<dyn FnOnce(&dyn Fn() -> bool) + Send>;

#[derive(Default)]
pub(crate) struct Pauses {
    armed: AtomicBool,
    step: Mutex<Option<StepHook>>,
    lookup: Mutex<Option<LookupHook>>,
}

impl Pauses {
    pub(crate) fn set_step(&self, hook: Option<StepHook>) {
        *self.step.lock().unwrap_or_else(PoisonError::into_inner) = hook;
        self.armed.store(true, Ordering::SeqCst);
    }

    pub(crate) fn set_lookup(&self, hook: LookupHook) {
        *self.lookup.lock().unwrap_or_else(PoisonError::into_inner) = Some(hook);
        self.armed.store(true, Ordering::SeqCst);
    }

    pub(crate) fn step(&self, point: StepPoint) {
        if !self.armed.load(Ordering::SeqCst) {
            return;
        }
        let hook = self.step.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(hook) = hook {
            hook(point);
        }
    }

    pub(crate) fn lookup(&self, slot: &RwLock<Arc<Published>>) {
        if !self.armed.load(Ordering::SeqCst) {
            return;
        }
        let hook = self.lookup.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(hook) = hook {
            hook(&|| matches!(slot.try_write(), Err(TryLockError::WouldBlock)));
        }
    }
}

impl crate::Store {
    /// Calls `hook` at each [`StepPoint`] of every step that publishes, until it is
    /// replaced; `None` removes it. For `tests/locking.rs` only.
    pub fn pause_steps(&self, hook: Option<StepHook>) {
        self.inner().published.pauses.set_step(hook);
    }

    /// Calls `hook` inside the next lookup, while it holds its slot's read lock. For
    /// `tests/locking.rs` only.
    pub fn pause_next_lookup(&self, hook: LookupHook) {
        self.inner().published.pauses.set_lookup(hook);
    }
}
