//! What this crate's tests reach inside the store, behind the feature `test-hooks`, which
//! only this crate's dev-dependency on itself turns on (`README.md`, "What holds these
//! rules"): the pause points of `tests/locking.rs` and of a load's run, the writer's waits
//! at the slots that `tests/measure.rs` times, and the check and the work count of
//! residency's incremental keeping. Nothing here is part of the store's interface.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, TryLockError};
use std::time::Duration;

use lactose_asset_api::AssetId;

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

/// The hook a load's run calls with its asset once its version check has passed, before
/// its second check, holding no lock and no handle to the store.
pub type LoadHook = Arc<dyn Fn(AssetId) + Send + Sync>;

/// The hooks and the timing, each armed on its own, so that a step hook leaves lookups on
/// the path they take without one, and timing the writer leaves both alone.
///
/// The flags are `Relaxed`: each only spares the unarmed path a lock. A hook is read under
/// its `Mutex`, and the waits are pushed under theirs, which orders what they carry; a
/// flag seen late arms a later step or lookup, which no test tells apart.
#[derive(Default)]
pub(crate) struct Hooks {
    step_armed: AtomicBool,
    lookup_armed: AtomicBool,
    timing: AtomicBool,
    step: Mutex<Option<StepHook>>,
    lookup: Mutex<Option<LookupHook>>,
    load: Mutex<Option<LoadHook>>,
    waits: Mutex<Vec<[Duration; 2]>>,
}

impl Hooks {
    fn set_step(&self, hook: Option<StepHook>) {
        let armed = hook.is_some();
        *self.step.lock().unwrap_or_else(PoisonError::into_inner) = hook;
        self.step_armed.store(armed, Ordering::Relaxed);
    }

    fn set_lookup(&self, hook: LookupHook) {
        *self.lookup.lock().unwrap_or_else(PoisonError::into_inner) = Some(hook);
        self.lookup_armed.store(true, Ordering::Relaxed);
    }

    pub(crate) fn step(&self, point: StepPoint) {
        if !self.step_armed.load(Ordering::Relaxed) {
            return;
        }
        let hook = self.step.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(hook) = hook {
            hook(point);
        }
    }

    pub(crate) fn lookup(&self, slot: &RwLock<Arc<Published>>) {
        if !self.lookup_armed.load(Ordering::Relaxed) {
            return;
        }
        let hook = {
            let mut hook = self.lookup.lock().unwrap_or_else(PoisonError::into_inner);
            self.lookup_armed.store(false, Ordering::Relaxed);
            hook.take()
        };
        if let Some(hook) = hook {
            hook(&|| matches!(slot.try_write(), Err(TryLockError::WouldBlock)));
        }
    }

    /// The hook of loads' runs, if one is set.
    pub(crate) fn load(&self) -> Option<LoadHook> {
        self.load.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Whether a step times its waits at the slots.
    pub(crate) fn timing(&self) -> bool {
        self.timing.load(Ordering::Relaxed)
    }

    /// A step's waits for the first slot's write lock and the second's.
    pub(crate) fn waited(&self, waits: [Duration; 2]) {
        self.waits.lock().unwrap_or_else(PoisonError::into_inner).push(waits);
    }
}

#[doc(hidden)]
impl crate::Store {
    /// Calls `hook` at each [`StepPoint`] of every step that publishes, until it is
    /// replaced; `None` removes it.
    pub fn pause_steps(&self, hook: Option<StepHook>) {
        self.inner().published.hooks.set_step(hook);
    }

    /// Calls `hook` inside the next lookup, while it holds its slot's read lock.
    pub fn pause_next_lookup(&self, hook: LookupHook) {
        self.inner().published.hooks.set_lookup(hook);
    }

    /// Calls `hook` in every load's run between its version check and its second check,
    /// until it is replaced; `None` removes it.
    pub fn pause_loads(&self, hook: Option<LoadHook>) {
        *self.inner().published.hooks.load.lock().unwrap_or_else(PoisonError::into_inner) = hook;
    }

    /// From now on, while `on`, times how long each step that publishes waits for each
    /// slot's write lock, from the call of `write` until it returns.
    pub fn time_slot_writes(&self, on: bool) {
        self.inner().published.hooks.timing.store(on, Ordering::Relaxed);
    }

    /// The waits timed so far, one pair a step, in the order of the steps; taken.
    pub fn take_slot_waits(&self) -> Vec<[Duration; 2]> {
        let hooks = &self.inner().published.hooks;
        std::mem::take(&mut *hooks.waits.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// From now on, every step checks what residency's incremental keeping found against a
    /// sweep from the claims and holds alone, and panics, under the store's lock, on any
    /// difference in what is kept, what is wanted, the priorities or what a hold follows.
    pub fn check_residency(&self) {
        self.inner().lock().check = true;
    }

    /// The items residency's keeping has visited in every step so far: the loads, versions
    /// and assets it walked and the dependants it looked at. A step's share follows what
    /// it changed, not what the store holds.
    pub fn residency_work(&self) -> u64 {
        self.inner().lock().work
    }
}
