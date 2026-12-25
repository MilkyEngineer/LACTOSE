//! `ReplicatedHook` with what it logs read back as values: the only way a test sees which
//! entries it did not apply. The subscriber is the hook's own, installed for the calling
//! thread and the length of one `apply`, so no test needs a process of its own. Shared with
//! `lactose-net-host`'s replication model, which includes this file by its path.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use lactose_core::{ErrorKind, Result, StableKey, Tick};
use lactose_ecs::{RegionId, World};
use lactose_net_api::{ReplicatedHook, StagedFrame, StagedInbox};
use lactose_sim::StagedState;
use tracing::field::{Field, Visit};
use tracing::{Dispatch, Event, Level, Metadata, Subscriber, dispatcher, span};

/// One entry the hook logged. `what` is `spawn`, `move`, `removal`, `row` or `tombstone`.
#[derive(Clone, Debug)]
pub enum Logged {
    /// Left out by the step's rule for `region`, at debug.
    LeftOut { what: &'static str, key: StableKey, region: RegionId },
    /// Naming a component no frame writes, at warn.
    Unreplicated { what: &'static str, key: StableKey },
    /// Refused by the world, at warn; `into` is the region a spawn or a move names.
    Refused { what: &'static str, key: StableKey, into: Option<RegionId>, kind: ErrorKind },
}

/// The crate's hook, telling `report` of each entry it logged once the step's frames are
/// applied.
pub struct LoggedHook<R> {
    hook: ReplicatedHook,
    report: R,
    events: Events,
    dispatch: Dispatch,
}

impl<R: FnMut(Logged)> LoggedHook<R> {
    pub fn new(report: R) -> Self {
        let events = Events::default();
        let dispatch = Dispatch::new(Capture(Arc::clone(&events)));
        Self { hook: ReplicatedHook::new(), report, events, dispatch }
    }
}

impl<R: FnMut(Logged) + Send + Sync + 'static> StagedState for LoggedHook<R> {
    fn apply(&mut self, world: &mut World, tick: Tick) -> Result<()> {
        let inbox = world.service::<StagedInbox>().expect("setup inserted it");
        let due: Vec<Arc<StagedFrame>> = inbox.due(tick).cloned().collect();
        let hook = &mut self.hook;
        let result = dispatcher::with_default(&self.dispatch, || hook.apply(world, tick));
        let events = std::mem::take(&mut *self.events.lock().expect("never poisoned"));
        if !events.is_empty() {
            let keys = keys(&due);
            events.iter().for_each(|event| (self.report)(event.read(&keys)));
        }
        result
    }
}

/// Every key the frames name, by the text a log writes for it.
fn keys(frames: &[Arc<StagedFrame>]) -> BTreeMap<String, StableKey> {
    let mut keys = Vec::new();
    for frame in frames {
        keys.extend(frame.spawns.iter().map(|(&net, spawn)| spawn.key(net)));
        keys.extend(frame.moves.keys());
        keys.extend(frame.removed.iter().map(|&(key, _)| key));
        keys.extend(frame.rows().map(|row| row.key));
        keys.extend(frame.despawns.keys());
    }
    keys.into_iter().map(|key| (format!("{key:?}"), key)).collect()
}

type Events = Arc<Mutex<Vec<Logging>>>;

/// One event as text: its level and its fields by name, the message among them.
struct Logging {
    level: Level,
    fields: BTreeMap<&'static str, String>,
}

impl Logging {
    /// The event as the entry it is of.
    ///
    /// # Panics
    /// If the hook logs what no test expects of it: another text, level or key.
    fn read(&self, keys: &BTreeMap<String, StableKey>) -> Logged {
        let message = &self.fields["message"];
        let what = ["spawn", "move", "removal", "row", "tombstone"]
            .into_iter()
            .find(|what| message.starts_with(&format!("a {what} ")))
            .unwrap_or_else(|| panic!("what entry is this of: {message}"));
        let key = keys[&self.fields["key"]];
        let region = self.fields.get("region").map(|text| {
            let number = text.trim_start_matches("RegionId(").trim_end_matches(')');
            RegionId(number.parse().expect("a region's text"))
        });
        if message.contains("left out") {
            assert_eq!(self.level, Level::DEBUG, "{message}");
            return Logged::LeftOut { what, key, region: region.expect("the region it names") };
        }
        assert_eq!(self.level, Level::WARN, "{message}");
        if message.contains("not a registered replicated one") {
            assert!(self.fields.contains_key("component"), "{message}");
            return Logged::Unreplicated { what, key };
        }
        assert!(message.contains("refused"), "{message}");
        let error = &self.fields["error"];
        let kind = [
            ErrorKind::NotFound,
            ErrorKind::InvalidData,
            ErrorKind::ResourceExhausted,
            ErrorKind::Unsupported,
        ]
        .into_iter()
        .find(|kind| error.starts_with(&format!("{kind:?}: ")));
        let kind = kind.unwrap_or_else(|| panic!("a kind no refusal had yet: {error}"));
        Logged::Refused { what, key, into: region, kind }
    }
}

impl Visit for Logging {
    fn record_debug(&mut self, field: &Field, value: &dyn core::fmt::Debug) {
        self.fields.insert(field.name(), format!("{value:?}"));
    }
}

/// Keeps every event at target `net-api`.
struct Capture(Events);

impl Subscriber for Capture {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target() == "net-api"
    }
    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }
    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn event(&self, event: &Event<'_>) {
        let mut logging = Logging { level: *event.metadata().level(), fields: BTreeMap::new() };
        event.record(&mut logging);
        self.0.lock().expect("never poisoned").push(logging);
    }
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}
