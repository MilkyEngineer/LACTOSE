//! The session surface (README, "Readiness" and "Journal replay"; D201): what lanes
//! `net-scene`, `hold` and `journal` write against it, type-checked, and the few rules of
//! it that are built already, run. The sketches pin the surface the README promises: a
//! change that breaks one is a signature change to list.

#![forbid(unsafe_code)]

use crate::common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use lactose_core::{ComponentKey, ErrorKind, PlayerId, Result, StableKey, Tick};
use lactose_ecs::{ClaimedBy, Commands, InRegion, RegionId, Res, StableKeyOf, WorldKind, system};
use lactose_sim::journal::{
    self, Checkpoint, Journal, JournalEnd, JournalFrame, JournalHeader, JournalReader, SessionId,
    SessionState,
};
use lactose_sim::{PlayerReadiness, ReadinessChange, SessionEvent, Simulation, TickInput};

// ---- 1. `net-scene`: the mover's border rule reads the record ----

/// The mover's second border rule, as `net-scene` writes it and `hold` reuses it: a
/// claimed walker whose position is over another region is moved there only if the region
/// is loaded and its player's client has acknowledged it. The record admits every region
/// for a player no frame's readiness has named, so the rule changes nothing in a world
/// with no client.
#[system(name = "sketch::cross_when_ready", worlds = [server])]
#[allow(dead_code, reason = "a sketch: registered by no world")]
fn cross_when_ready(
    key: StableKeyOf,
    claim: &ClaimedBy,
    walker: &Walker,
    at: &InRegion,
    ready: Res<PlayerReadiness>,
    cmd: Commands,
) {
    let (x, y) = (walker.x.div_euclid(CELL), walker.y.div_euclid(CELL));
    if !(0..GRID).contains(&x) || !(0..GRID).contains(&y) {
        return;
    }
    let over = region_at(x, y);
    if over != at.region && ready.admits(claim.player, over) {
        cmd.move_to_region(*key, over);
    }
}

#[test]
fn every_world_holds_an_empty_record_that_admits_every_region() {
    for kind in [WorldKind::Server, WorldKind::Prediction, WorldKind::Client] {
        let simulation = game(kind).build().unwrap();
        let record =
            simulation.world().service::<PlayerReadiness>().expect("the builder inserts it");
        assert!(record.records().is_empty(), "{kind:?}");
        assert_eq!(record.of(PlayerId(1)), None);
        assert!(record.admits(PlayerId(1), region_at(2, 2)), "{kind:?}");
    }
}

// ---- 2. `hold`: readiness through the frame ----

/// The frame a server with clients builds for a tick in which player 3 joins in `home`,
/// its client acknowledges `home`, and player 4's client is sent a resync: the join's
/// entry makes player 3's record, so it is held at every border from its first tick.
fn readiness_frame(home: RegionId, ahead: RegionId) -> TickInput {
    let mut frame = TickInput::default();
    frame.sessions.insert(PlayerId(3), SessionEvent::Join { region: home });
    frame.readiness.insert((PlayerId(3), home), ReadinessChange::Withdrawn);
    frame.readiness.insert((PlayerId(4), home), ReadinessChange::Withdrawn);
    frame.readiness.insert((PlayerId(4), ahead), ReadinessChange::Withdrawn);
    frame
}

#[test]
fn a_frame_s_record_mirrors_its_readiness() {
    let (home, ahead) = (region_at(2, 2), region_at(3, 2));
    let mut frame = readiness_frame(home, ahead);
    frame.readiness.insert((PlayerId(3), home), ReadinessChange::Ready);
    let entry = JournalFrame::record(Tick(9), &frame);
    assert_eq!(entry.readiness, frame.readiness);
    assert_eq!(entry.readiness[&(PlayerId(3), home)], ReadinessChange::Ready);
    assert_eq!(entry.hash, None, "the recorder writes the hash after the step");
}

/// What `hold`'s tests read after a step: the regions a player's client has acknowledged.
#[allow(dead_code, reason = "a sketch: the application is lane `hold`'s")]
fn acknowledged(simulation: &Simulation, player: PlayerId) -> Option<&BTreeSet<RegionId>> {
    simulation.world().service::<PlayerReadiness>()?.of(player)
}

// ---- 3. `journal`: the bytes, the reader and the session state ----

#[test]
fn segment_names_sort_in_number_order() {
    assert_eq!(journal::segment_name(0), "0000000000.journal");
    assert_eq!(journal::segment_name(61), "0000000061.journal");
    let names: Vec<String> = [0, 9, 10, 99, 100, u32::MAX].map(journal::segment_name).to_vec();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
}

#[test]
fn a_service_key_is_the_hash_of_its_name() {
    let name = "physics::snapshot";
    assert_eq!(journal::service_key(name), ComponentKey::from_name(name).0);
    assert_ne!(journal::service_key(name), journal::service_key("physics::other"));
}

#[test]
fn a_segment_s_checksum_is_the_last_field_of_its_prelude() {
    let mut segment = vec![0u8; journal::PRELUDE_BYTES + 3];
    segment[journal::PRELUDE_BYTES - 8..journal::PRELUDE_BYTES]
        .copy_from_slice(&0x0123_4567_89ab_cdef_u64.to_le_bytes());
    assert_eq!(journal::segment_checksum(&segment).unwrap(), 0x0123_4567_89ab_cdef);
    // A prelude alone is enough, and it reads no byte of the body.
    assert_eq!(
        journal::segment_checksum(&segment[..journal::PRELUDE_BYTES]).unwrap(),
        0x0123_4567_89ab_cdef
    );
    let short = journal::segment_checksum(&segment[..journal::PRELUDE_BYTES - 1]);
    assert_eq!(short.unwrap_err().kind(), ErrorKind::InvalidData);
    assert_eq!(journal::segment_checksum(&[]).unwrap_err().kind(), ErrorKind::InvalidData);
}

/// The recorder's start, as `lactose-app` writes it: the session state from the world, the
/// regions and the service bytes from what `app` built, segment zero's bytes.
#[allow(dead_code, reason = "a sketch: the bodies it calls are lane `journal`'s")]
fn start_of_a_journal(
    simulation: &mut Simulation,
    header: &JournalHeader,
    regions: BTreeMap<RegionId, journal::JournalLoad>,
    solver: Vec<u8>,
) -> Result<(Checkpoint, Vec<u8>)> {
    let mut checkpoint = Checkpoint::start(simulation.tick(), simulation.world().next_net_id());
    checkpoint.regions = regions;
    checkpoint.session = simulation.session_state();
    checkpoint.services.insert(journal::service_key("physics::snapshot"), solver);
    let bytes = journal::encode_start(header, &checkpoint)?;
    Ok((checkpoint, bytes))
}

/// The recorder's segment: the frames of sixty ticks, or the short last one, chained to
/// the segment before by that segment's checksum. So a journal's segments are encoded one
/// after another: `before` is the bytes of segment `number - 1`, segment zero's for the
/// first.
#[allow(dead_code, reason = "a sketch: the bodies it calls are lane `journal`'s")]
fn segment_of(
    session: SessionId,
    checkpoint: Tick,
    number: u32,
    before: &[u8],
    frames: &[JournalFrame],
    stop: bool,
) -> Result<(String, Vec<u8>)> {
    let first = Tick(checkpoint.0 + (number - 1) * journal::SEGMENT_TICKS + 1);
    let previous = journal::segment_checksum(before)?;
    let bytes = journal::encode_frames(session, number, previous, first, frames, stop)?;
    assert!(bytes.len() <= journal::MAX_SEGMENT_BYTES);
    Ok((journal::segment_name(number), bytes))
}

/// The reader over a directory held as a map: every file it asks for, in number order,
/// until the journal ends or is refused.
#[allow(dead_code, reason = "a sketch: the bodies it calls are lane `journal`'s")]
fn read(files: &BTreeMap<String, Vec<u8>>) -> Result<(Journal, JournalEnd)> {
    let mut reader = JournalReader::new();
    while let Some(number) = reader.wants() {
        reader.give(files.get(&journal::segment_name(number)).map(Vec::as_slice))?;
    }
    let (journal, end) = reader.finish()?;
    match end {
        JournalEnd::Stopped => {}
        JournalEnd::Missing { number } | JournalEnd::Foreign { number } => {
            let read = (number - 1) * journal::SEGMENT_TICKS;
            assert_eq!(journal.frames.len(), read as usize);
        }
    }
    Ok((journal, end))
}

/// A replay driver's restore: every row a session wrote, the record and the lifecycle's
/// state, in one call after the regions load.
#[allow(dead_code, reason = "a sketch: the bodies it calls are lane `journal`'s")]
fn restore(simulation: &mut Simulation, state: &SessionState) -> Result<()> {
    let claimed: Vec<StableKey> = state.claims.keys().copied().collect();
    simulation.restore_session(state)?;
    assert_eq!(simulation.session_state().claims.len(), claimed.len());
    Ok(())
}
