//! PlayerReadiness (architecture section 14, D201): which regions each player's client has
//! acknowledged as loaded, as the server's world holds it. It enters through
//! [`TickInput::readiness`](crate::TickInput::readiness), is journaled with the frame, and is
//! read by the game's mover, which holds a character at the border of a region its player's
//! client has not acknowledged.
//!
//! Facade (D201): the types and their rules are final (`README.md`, "Readiness"). The
//! builder inserts an empty record in every world, so a system may read it today; lane
//! `hold` builds the sync point's application, and until then only a restore
//! ([`Simulation::restore_session`](crate::Simulation::restore_session)) makes a record.

use std::collections::{BTreeMap, BTreeSet};

use lactose_core::PlayerId;
use lactose_ecs::RegionId;

/// What a frame says of one player's client and one region, keyed by the pair in
/// [`TickInput::readiness`](crate::TickInput::readiness).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ReadinessChange {
    /// The client acknowledged the region: it is loaded in both of the client's worlds
    /// from the document the server holds it under. The region joins the player's record.
    Ready,
    /// The acknowledgement no longer stands: the region left the client's relevance, the
    /// client was sent a resync, or a new connection took the player's seat. The region
    /// leaves the player's record. For a player the world holds no record of, it makes an
    /// empty one: the entry a server puts beside a `Join`, from which the player is held at
    /// every border until its client acknowledges the region ahead.
    Withdrawn,
}

/// The readiness a `Server` world holds: for each player a frame's readiness has named
/// since the player joined, the regions its client has acknowledged. A service resource
/// the builder inserts in every world, read by a system as `Res<PlayerReadiness>`; nothing
/// outside this crate writes it; a replay restores it with the rest of a checkpoint's
/// session state ([`Simulation::restore_session`](crate::Simulation::restore_session)).
///
/// Session state, like `ClaimedBy`: not saved, not hashed, not replicated, and in no
/// prediction snapshot. What it decides is hashed, since the mover reads it, so it is
/// journaled input and a checkpoint records it
/// ([`SessionState::readiness`](crate::journal::SessionState::readiness)). In a world that
/// is not `Server` it holds no record.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct PlayerReadiness {
    records: BTreeMap<PlayerId, BTreeSet<RegionId>>,
}

impl PlayerReadiness {
    /// Whether `player`'s character may be moved into `region`: `true` for a player the
    /// world holds no record of, and for a region in the player's record. So a world whose
    /// frames never name a player in `readiness` holds nobody: the headless binary and
    /// every test recorded before the field are unchanged by it.
    ///
    /// The mover asks it of the region under the position a step would reach, beside its
    /// test that the region is loaded, and stops the character at the border when either
    /// fails (`README.md`, "Readiness").
    #[must_use]
    pub fn admits(&self, player: PlayerId, region: RegionId) -> bool {
        self.records.get(&player).is_none_or(|ready| ready.contains(&region))
    }

    /// The regions `player`'s client has acknowledged, ascending, or `None` for a player
    /// with no record. `Some` of an empty set is a player held at every border.
    #[must_use]
    pub fn of(&self, player: PlayerId) -> Option<&BTreeSet<RegionId>> {
        self.records.get(&player)
    }

    /// Every record, by player: what a checkpoint records.
    #[must_use]
    pub fn records(&self) -> &BTreeMap<PlayerId, BTreeSet<RegionId>> {
        &self.records
    }

    /// Replaces every record with those a checkpoint recorded.
    pub(crate) fn restore(&mut self, records: BTreeMap<PlayerId, BTreeSet<RegionId>>) {
        self.records = records;
    }
}
