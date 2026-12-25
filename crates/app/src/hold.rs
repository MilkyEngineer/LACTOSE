//! What a client with two worlds adds to [`Client`] (architecture sections 9.2, 9.4 and
//! 14; D201): the replicated world, the hold that keeps a full frame until its regions
//! have answered, the count of a region's failures, and the re-join. `README.md`, "The
//! session", states each rule.
//!
//! Facade: every signature is final and every body is `todo!()` until lane
//! `client-worlds` builds it, which moves each call beside the others of [`Client`].

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: the bodies are todo!() until lane `client-worlds` builds them, which \
              removes this"
)]

use std::collections::BTreeMap;
use std::time::Duration;

use lactose_core::Result;
use lactose_ecs::RegionId;
use lactose_net_host::message::JoinAccepted;
use lactose_sim::Simulation;

use crate::client::Client;

/// The longest a client keeps a full frame out of its worlds while the store has not
/// answered for every region the frame names: five seconds, counted from the `now` of the
/// first [`Client::frame`] that finds the frame held. At the limit the frame is released
/// and each region that has not answered is left out as a failure
/// ([`RegionFault::Limit`]).
///
/// Five seconds is the time after which a client that is cut off resyncs, and shorter
/// than the transport's timeout: a client that waits no longer than this for its own
/// store is still in its seat when it gives up on a region. A `Relevant` outside a full
/// frame keeps no frame back and has no limit; one that has waited this long is logged,
/// once.
pub const HOLD_LIMIT: Duration = Duration::from_secs(5);

/// How a region's load failed on a client: the four ways of `README.md`, "The session",
/// *A region that fails*.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum RegionFault {
    /// The store's lookup of its baseline, or of an entry of its table, answered
    /// `Failed`.
    Lookup,
    /// A lookup had not answered when the hold reached [`HOLD_LIMIT`]. No proof of a
    /// damaged file: the region asks once more when its lookup answers `Ready`.
    Limit,
    /// Its bundle could not be built from the message (`RegionRelevance::to_bundle`).
    Bundle,
    /// The sync point of one of the two worlds refused its bundle. A refusal for an
    /// entity the world holds in another region is this fault only where it is counted
    /// (`README.md`, "The session", *A refusal that is not counted*).
    Refused,
}

/// A region a client plays without, and why: its second failure.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RegionOut {
    /// The region.
    pub region: RegionId,
    /// How its second load failed.
    pub fault: RegionFault,
}

impl Client {
    /// The replicated world (`WorldKind::Client`): what the server has sent, stepped once
    /// for each server tick, in order, and never predicted. Presentation reads remote
    /// entities from it. Between runs.
    #[must_use]
    pub fn replicated(&self) -> &Simulation {
        todo!()
    }

    /// The regions this client plays without, each with its second failure: no
    /// `ClientReady` is sent for one, and the server holds the player at its border. An
    /// entry leaves when its region leaves the client's relevance, or loads in both
    /// worlds after the one more resync a region left out by the limit asks for.
    #[must_use]
    pub fn out(&self) -> &BTreeMap<RegionId, RegionFault> {
        todo!()
    }

    /// The region the player's own character stands in, as the frames say: the region of
    /// the spawn that names `JoinAccepted::entity` in the newest full frame this client
    /// was pushed, moved by each later frame's `moves` entry for that entity. Read from
    /// the frames as they are pushed, held or not, and never from a world, since a region
    /// that failed holds no character there. `None` before the first full frame.
    #[must_use]
    pub fn own_region(&self) -> Option<RegionId> {
        todo!()
    }

    /// `Some` once the region of [`own_region`](Self::own_region) is out: the frame that
    /// found it failed with the policy's `Stop` (`Source::Region { own: true }`) and the
    /// client kept, and this says which region and whether a failure or the limit ended
    /// it. A stopped client is its caller's to end: [`Client::frame`] on it runs nothing
    /// and fails again with an error of the same kind.
    #[must_use]
    pub fn stopped(&self) -> Option<RegionOut> {
        todo!()
    }

    /// A new session over the worlds this client holds, between runs: the answer to a
    /// `JoinAccepted` that arrives after the first, when the binary dialled again.
    ///
    /// Both inboxes are reset and the hold is emptied, whatever it kept. The replicated
    /// world's tick is set to `accepted.tick` and the prediction world is resynced to
    /// `accepted.tick + lead`, its local player `accepted.player` and `accepted.entity`.
    /// The pacer is resynced at the next frame, the clock estimate is dropped and the
    /// record of what was reported is cleared. The regions the worlds hold stay loaded
    /// until the join's full frame replaces them, as at a resync. The count of a
    /// region's failures and [`out`](Self::out) are kept: a count is cleared by a load in
    /// both worlds or by the region's leaving relevance, and by nothing else.
    ///
    /// Fails, changing nothing, as `Predictor::set_local` or a world's `set_tick` fails.
    pub fn rejoin(&mut self, accepted: JoinAccepted, lead: u32) -> Result<()> {
        todo!()
    }
}
