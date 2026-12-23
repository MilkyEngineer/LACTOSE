//! Streaming priority and budget values.
//!
//! These are the inputs of [`AssetResidency::set_budgets`] and of every request and hold.
//! They describe limits and an order; a store applies them as "What a store charges" in
//! `README.md` states. Both budgets are in one unit, the **size** of a version: the length
//! of its cooked bytes as a [`Loader`] is handed them, which a store knows from its index
//! before it reads anything. A version published from the index alone has size zero.
//!
//! [`AssetResidency::set_budgets`]: crate::AssetResidency::set_budgets
//! [`Loader`]: crate::Loader

/// How urgently a load is wanted. The default is the lowest.
///
/// It binds where the [`IoBudget`] holds loads back: of the loads that wait to start, a
/// store starts the one of the highest priority first and, among equals, the one it
/// accepted first, and it starts none ahead of one that is before it in that order, also
/// not a smaller one that would fit. A load's priority is the highest among the requests
/// and holds that want it when the store picks; a dependency is wanted at its dependant's.
/// Nothing else depends on it: it never decides which load a budget refuses, which is
/// settled by the order of the calls that ask.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default)]
pub struct LoadPriority(pub u8);

/// A limit on the memory loaded assets may occupy (architecture section 22.1).
///
/// A store charges against it the size of every resident version and of every load it has
/// accepted that has not ended. A load whose size would take the charge past the limit is
/// refused when it is accepted: it ends there, failed with `ErrorKind::ResourceExhausted`,
/// with nothing read and no loader run. A store unloads nothing to make room.
///
/// The charge follows residency and nothing else. Content that only a handle keeps alive
/// after the store unloaded its version is not charged, as a renderer's handles keep an
/// asset it is still carrying when its region is released. No budget counts that memory: it
/// is a row of `docs/verification.md` (D194; `README.md`, "A region's set reaching a
/// renderer").
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct MemoryBudget {
    /// Bytes of loaded asset data resident at once, summed over every published version
    /// the store holds and every load it has accepted.
    pub resident_bytes: u64,
}

impl MemoryBudget {
    /// No limit: what a store starts with.
    pub const UNBOUNDED: Self = Self { resident_bytes: u64::MAX };

    /// What a binary that streams regions gives its store: 96 MiB (D194), for one anchor's
    /// regions.
    pub const STREAMED: Self = Self { resident_bytes: 96 << 20 };
}

/// A limit on the loads a store has in flight at once: the streaming budget's bytes of
/// loads in flight (the milestone 3 plan, decision 5.14).
///
/// A load is **in the window** from the moment the store starts it, before its read is
/// submitted, until its loader's call has returned, or until it fails or is cancelled
/// before that. A load that only waits for its dependencies is outside the window. A store
/// starts a load only while the sizes of the loads in the window, with its own, stay
/// within the limit, so an accepted load may wait; a load whose size alone is past the
/// limit could never start and is refused when it is accepted, as [`MemoryBudget`]
/// refuses. The memory budget is applied first: a load past both limits is refused by that
/// one and counted once.
///
/// A started load that is cancelled leaves the window at the cancellation, so that the
/// window admits the next load at once and no accepted load waits on work nobody wants.
/// What it had begun runs on outside the window: a read already running on an IO thread
/// runs to its end with its buffer, and a loader's call already under way, or the task
/// that would make it, runs on its background worker until the call returns or the task
/// next yields. So the window bounds the loads a store has in flight, and not the bytes
/// their work holds: those are within the window, plus one loader's call for each
/// background worker, plus one read for each IO thread, each at the size of the load it
/// serves.
///
/// The type lives here and not in `lactose-io`: the bound is on what a store submits, and
/// only the store sees how long a load holds a buffer. `lactose-io` runs what it is given
/// in the order it is given it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct IoBudget {
    /// Bytes of loads in the window at once, each load counted at its size.
    pub in_flight_bytes: u64,
}

impl IoBudget {
    /// No limit: what a store starts with. No load waits to start.
    pub const UNBOUNDED: Self = Self { in_flight_bytes: u64::MAX };

    /// What a binary that streams regions gives its store: 16 MiB (D194). A load over the
    /// window is refused, so it is the most cooked bytes one asset has, and the cook refuses
    /// an asset of more.
    pub const STREAMED: Self = Self { in_flight_bytes: 16 << 20 };
}

/// The two budgets a store applies, set together with
/// [`AssetResidency::set_budgets`](crate::AssetResidency::set_budgets).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Budgets {
    /// The bound on what is resident and accepted.
    pub memory: MemoryBudget,
    /// The bound on loads in flight.
    pub io: IoBudget,
}

impl Budgets {
    /// No limit of either kind: what a store starts with, under which it behaves as a
    /// store without budgets does.
    pub const UNBOUNDED: Self = Self { memory: MemoryBudget::UNBOUNDED, io: IoBudget::UNBOUNDED };

    /// Both limits of a binary that streams regions (D194): [`MemoryBudget::STREAMED`] and
    /// [`IoBudget::STREAMED`]. A recorded session takes the second alone, since a store that
    /// refuses by its memory makes a refusal of the machine's timing.
    pub const STREAMED: Self = Self { memory: MemoryBudget::STREAMED, io: IoBudget::STREAMED };
}
