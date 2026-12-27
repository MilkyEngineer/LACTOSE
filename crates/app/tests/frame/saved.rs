//! A shown server resumed from a save with a section that cannot load (`README.md`, "Saves
//! and loads", *A section that cannot load*): the third driver of a server, whose steps and
//! paced frames wait where `Server::step` and `Headless` do. The policy's calls are the events
//! it logs, caught on the test's own thread, where the wait runs.

use std::num::NonZeroU64;
use std::sync::{Arc, Mutex, PoisonError};

use lactose_app::{LOG_TARGET, Rendered, SavedWorld, StoredRegion, StreamRefusal};
use lactose_bundle::{Overlay, Record};
use lactose_core::{ErrorKind, NetId, Tick};
use lactose_ecs::RegionId;
use lactose_persist::RegionRecords;

use super::support::{E1, REGION, Rig, When};

/// The region whose section cannot load, which the player joins into, beside the pinned one.
const DAMAGED: RegionId = RegionId(2);

/// The events of the crate's target on the thread it is the default of, as text.
#[derive(Clone, Default)]
struct Events(Arc<Mutex<Vec<String>>>);

impl Events {
    fn naming(&self, text: &str) -> usize {
        let events = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        events.iter().filter(|message| message.contains(text)).count()
    }
}

/// An event's fields as text.
struct Message(String);

impl tracing::field::Visit for Message {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        use std::fmt::Write as _;
        let _ = write!(self.0, "{}={value:?} ", field.name());
    }
}

impl tracing::Subscriber for Events {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.target() == LOG_TARGET
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut message = Message(String::new());
        event.record(&mut message);
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(message.0);
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

/// A save whose one section destroys a row its baseline does not have, which nothing finds
/// before the region is wanted.
fn saved(baseline_hash: u64) -> SavedWorld {
    let record = Record::Destroy { id: NetId::cooked(9) };
    let overlay = Overlay::new(baseline_hash, [], [record]).expect("canonical");
    let records = RegionRecords {
        region: DAMAGED,
        seed: DAMAGED.0,
        baseline_hash,
        overlay: Some(Arc::new(overlay)),
        resources: Vec::new(),
        resource_schemas: Vec::new(),
        transient_resources: Vec::new(),
    };
    let section = StoredRegion::Section(Arc::new(records.encode_section().expect("encodes")));
    SavedWorld {
        tick: Tick(7),
        next_net_id: NonZeroU64::new(1000).expect("not zero"),
        regions: [(DAMAGED, section)].into(),
        binds: [].into(),
    }
}

/// The steps of a shown server and its paced frames each report the section once, and the
/// frames go on.
#[test]
fn a_shown_server_reports_a_section_that_cannot_load_and_draws_on() {
    for paced in [false, true] {
        let (mut rig, _store) = Rig::resumed(DAMAGED, saved);
        let events = Events::default();
        let refusals = tracing::subscriber::with_default(events.clone(), || {
            let mut refusals = Vec::new();
            for _ in 0..6 {
                if paced {
                    let out = rig.frame(When::Ahead, 1, Some(E1));
                    assert_eq!(out.world.ticks, 1);
                    refusals.extend(out.world.refusals);
                } else {
                    let (out, rendered) = rig.try_step_output(Some(E1)).expect("the step");
                    assert!(matches!(rendered, Rendered::Drew { .. }), "{rendered:?}");
                    refusals.extend(out.refusals);
                }
            }
            refusals
        });
        rig.flush();
        assert_eq!(
            refusals,
            [StreamRefusal::Load { region: DAMAGED, kind: ErrorKind::InvalidData }],
            "paced: {paced}"
        );
        assert_eq!(events.naming("source=Section response=Log"), 1, "paced: {paced}");
        assert_eq!(events.naming("source=Section"), 1, "paced: {paced}");
        let server = rig.shown().server();
        // The join is held for the region, whose request stands.
        assert_eq!(server.tick(), Tick(13));
        assert!(matches!(server.kept().get(&DAMAGED), Some(StoredRegion::Section(_))));
        let loaded: Vec<_> = server.simulation().world().regions().collect();
        assert_eq!(loaded, [REGION], "the pinned region");
        rig.stop();
    }
}
