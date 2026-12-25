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

/// How a region's load failed on a client: the four failures of `README.md`, "The
/// session", *A region's content* (row 14 of its table).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum RegionFault {
    /// The store's lookup of its baseline, or of an entry of its table, answered
    /// `Failed`.
    Lookup,
    /// A lookup had not answered when the hold reached [`HOLD_LIMIT`]. No proof of a
    /// damaged file: the loads go on, and a region this fault put out asks for one more
    /// full frame when its content answers `Ready`.
    Limit,
    /// Its bundle could not be built from the message (`RegionRelevance::to_bundle`).
    Bundle,
    /// The sync point of one of the two worlds refused its bundle, for whatever cause:
    /// every refusal is counted. One made because the world held an entity of the bundle
    /// in another region can only be of a `Relevant` outside a full frame, since a full
    /// frame is the last frame of the step that pops it, in either world. It is a
    /// region's first failure, which the full frame it asks for cannot meet again, but in
    /// one corner: a region with one failure counted that a full frame did not name
    /// (`README.md`, "The session", *Every refusal counts*). A refusal by the prediction
    /// world resynced that world, so it asks for a full frame at a region's second
    /// failure as at its first (*Every resync of the prediction world has its request*).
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
    /// entry leaves in three places (`README.md`, "The session", *A region's content*,
    /// rows 6, 1 and 7): at an `Irrelevant` of its region, which clears the count; at a
    /// full frame that does not name its region; and when a region out by the limit has
    /// its content answer `Ready` and the client asks for the one more full frame that
    /// tries it. After the last two it is a region with one failure, in or out by what
    /// its next try does.
    #[must_use]
    pub fn out(&self) -> &BTreeMap<RegionId, RegionFault> {
        todo!()
    }

    /// The region the player's own character stands in, as the frames say. Each frame
    /// is read where it is pushed, held or not, in order. A spawn whose key is
    /// `JoinAccepted::entity`, in a full frame or in any other, sets the value to the
    /// spawn's region, so a character that is despawned and spawned again elsewhere is
    /// followed. A `moves` entry for the entity sets it to the entry's region, after the
    /// frame's own spawn where one frame holds both. A tombstone of the entity, and a
    /// full frame that holds no spawn of it, leave the value where it was: the frames
    /// have said nothing newer of where the player is. Never read from a world, since a
    /// region that failed holds no character there. `None` until a session's first such
    /// spawn: at the start, and again from [`rejoin`](Self::rejoin) until the join's full
    /// frame is pushed.
    #[must_use]
    pub fn own_region(&self) -> Option<RegionId> {
        todo!()
    }

    /// `Some` once the region of [`own_region`](Self::own_region) is in
    /// [`out`](Self::out): the frame that found it failed with the policy's `Stop`
    /// (`Source::Region { own: true }`) and the client kept, and this says which region
    /// and which fault put it out. The test is made in every frame, last in the frame,
    /// and not only where a region goes out: it also finds a character the frames moved
    /// or spawned into a region already out, and a join into one. A stopped client is
    /// its caller's to end or to [`rejoin`](Self::rejoin): [`Client::frame`] on it runs
    /// nothing and fails again with an error of the same kind.
    #[must_use]
    pub fn stopped(&self) -> Option<RegionOut> {
        todo!()
    }

    /// A new session over the worlds this client holds, between runs: the answer to a
    /// `JoinAccepted` that arrives after the first, when the binary dialled again.
    ///
    /// Both inboxes are reset and the hold is emptied, whatever it kept. The replicated
    /// world's tick is set to `accepted.tick`, as `build_client` builds it, and the
    /// join's full frame, which has that tick, sets it one back, so that the step for
    /// `accepted.tick` applies the frame (`README.md`, "The session", *It skips no tick
    /// but to a full frame*). The prediction world is resynced to `accepted.tick + lead`,
    /// its local player `accepted.player` and `accepted.entity`. The pacer is resynced
    /// at the next frame, the clock estimate is dropped and the record of what was
    /// reported is cleared. The regions the worlds hold stay loaded until the join's
    /// full frame replaces them, as at a resync. The count of a region's failures and
    /// [`out`](Self::out) are kept: a count is cleared by the acknowledgement of a load
    /// in both worlds or by an `Irrelevant`, and by nothing else. The join's full frame
    /// is read as any full frame is: a region with a count that it does not name is left
    /// at one failure, whatever the count was.
    ///
    /// [`stopped`](Self::stopped) is cleared and [`own_region`](Self::own_region) is
    /// `None` again until the join's full frame is pushed. If that frame spawns the
    /// character into a region that is still out, the next frame stops the client again:
    /// a re-join does not undo a region's second failure.
    ///
    /// Fails, changing nothing, as `Predictor::set_local` or a world's `set_tick` fails.
    pub fn rejoin(&mut self, accepted: JoinAccepted, lead: u32) -> Result<()> {
        todo!()
    }
}
