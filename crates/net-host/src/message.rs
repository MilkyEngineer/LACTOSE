//! Control messages that are neither inputs nor replication (architecture sections 9.3
//! and 14): the join acceptance, the readiness acknowledgement the server waits for at a
//! region boundary, the overlay request after a digest mismatch, and the resync request a
//! client makes instead of diverging. Control messages, with
//! [`RegionRelevance`](lactose_net_api::RegionRelevance) and the time scale, travel on a
//! reliable ordered channel `lactose-net` builds over the transport's datagrams at
//! milestone 4; an overlay exceeds one datagram, so that channel fragments.
//!
//! Host-only: `lactose-net` encodes and sends them; nothing in the simulation names them.

use lactose_core::{PlayerId, StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_sim::AssetFailureEvent;

/// A message's place on the reliable ordered channel in one direction: the sender numbers
/// its messages from zero, wrapping, and the receiver hands them on in this order. At most
/// [`MAX_MESSAGES_IN_FLIGHT`](crate::wire::MAX_MESSAGES_IN_FLIGHT) are begun and unreported
/// at once, and a sender keeps at most
/// [`MAX_UNREPORTED_BYTES`](crate::wire::MAX_UNREPORTED_BYTES) queued, which is fewer than
/// four thousand messages of the least size, so two sequences in play are never half the
/// range apart and a delivery report names one message. What the channel's report of a
/// delivery carries, and what
/// [`RegionInterest::leave`](crate::interest::RegionInterest::leave) keeps a set by.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct MessageSequence(pub u16);

impl MessageSequence {
    /// The sequence after this one.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }

    /// Whether this sequence is after `other` under the wrapping comparison.
    #[must_use]
    pub const fn after(self, other: Self) -> bool {
        let distance = self.0.wrapping_sub(other.0);
        distance != 0 && distance < 1 << 15
    }
}

/// The server accepted the join: the player's identity for the session and the server
/// tick the client's worlds start at. The first message a connection is sent, and the
/// full frame that is the late join the second: the client builds its replicated world at
/// `tick` (`SimulationBuilder::tick`), or `set_tick`s one it has, so that the full frame
/// for `tick` is due at its first sync point. Until that frame is staged the receiver
/// stages no state datagram: each carries the epoch of the full frame its handles belong
/// to, and the receiver has staged none (the full frame travels on the reliable channel
/// and state datagrams packed after its cut overtake it). It clears its handle mirror and
/// slots when it stages the frame.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct JoinAccepted {
    /// The player, as the server assigned it; what the prediction world's hook and the
    /// input packets name.
    pub player: PlayerId,
    /// The server tick the client's worlds start at.
    pub tick: Tick,
    /// The player's own entity, by origin key, as the session applier spawned or
    /// re-claimed it (D122): what the client's `LocalPlayer` names. The server reads it
    /// between runs once the join has applied, so `tick` is at or after the tick the join
    /// applied in, and the full frame for `tick` names the entity whole, claimed. A server
    /// accepts no join that leaves its player without an entity.
    pub entity: StableKey,
}

/// The client has loaded `region` from the document stamped `tick`, in both of its
/// worlds, and its asset table is pinned. Two things follow on the server, and both only
/// if `tick` is the current stamp of a region relevant to the client
/// ([`RegionInterest::acknowledge`](crate::interest::RegionInterest::acknowledge)): the
/// region opens to that client's packer, which names none of its entities before, and the
/// server may let the player cross into it (architecture section 14: "the server holds a
/// player at a region boundary until the client acknowledges readiness"). An
/// acknowledgement of an earlier stamp answers a document the client no longer holds, and
/// one for a region outside the client's relevance answers nothing; neither changes
/// anything. A client sends it once per load, on the reliable channel, and only once the
/// region is loaded: never for a region whose load failed or is still pending.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ClientReady {
    /// The region.
    pub region: RegionId,
    /// The stamp of the `RegionRelevance` the client loaded the region from: the server
    /// tick its document was cut at, which for a region of a full frame is the frame's
    /// tick.
    pub tick: Tick,
}

/// Why one end closes a connection, sent to the peer as the connection's last datagrams,
/// [`CLOSE_REPEATS`](crate::wire::CLOSE_REPEATS) times and unacknowledged, before the
/// transport's `disconnect`. A client that sees the transport report the connection ended
/// without one of these was cut off, and may reconnect.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum EndReason {
    /// The peer left of its own accord: a client quitting, or a server shutting down.
    Left,
    /// Another connection presented the player's key and took the seat. A client told
    /// this does not reconnect by itself.
    SeatTaken,
    /// The server ended the session for a cause another attempt would meet again: the
    /// region the join named cannot load, the join left the player without an entity, the
    /// player's own region alone does not fit a message, or the server could not make the
    /// connection's full frame: its place in the join budget saw no cut answered and no
    /// document arrive for
    /// [`UNREPORTED_STALL_SECONDS`](crate::wire::UNREPORTED_STALL_SECONDS) before the
    /// frame was queued. A frame that was queued and then stood still is the channel's
    /// stall and ends with [`Protocol`](Self::Protocol). A client told this does not
    /// reconnect by itself.
    JoinEnded,
    /// The peer broke the protocol: a datagram or a message that does not parse, a cap
    /// exceeded, a channel that stood still past its time (a partial message no fragment
    /// arrives for, messages no receipt reports), a spawn the receiver had no slot for.
    Protocol,
}

/// Why a client asks for a resync (architecture sections 9.3, 11 and 14).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ResyncReason {
    /// A client-only asset failure, tick-stamped by the client's input sync point: the
    /// client cannot build the region the server considers relevant.
    AssetFailure(AssetFailureEvent),
    /// The client fell further behind than the catch-up cap recovers (section 11).
    BehindCatchUp,
    /// The client's replicated world disagrees with the server (a hash the server sent
    /// for a region did not match), so it asks for the region again.
    Divergence {
        /// The region.
        region: RegionId,
    },
}

/// A request for a full relevance-set snapshot (a
/// [`StagedFrame`](lactose_net_api::StagedFrame) with `full` set), the one path late join
/// and resync share (architecture section 9.3). From the request until a full frame is
/// staged the receiver stages no state datagram, and its network half sends no second
/// request: one made meanwhile is dropped and counted, since the frame on its way answers
/// it. The server, when the request's place in the join budget comes, replaces the
/// client's interest in one call
/// ([`ClientInterest::resync`](crate::interest::ClientInterest::resync)), so the full
/// frame's spawns carry fresh handles and a new epoch. A full frame needs no request: a
/// server sends one when its own gather starts over, and a client stages it as any other.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ResyncRequest {
    /// The client's tick when it asked.
    pub tick: Tick,
    /// Why.
    pub reason: ResyncReason,
}

/// The client's cached overlay does not match the digest a
/// [`RegionRelevance`](lactose_net_api::RegionRelevance) carried, so it asks for the
/// overlay in full; the server answers with the same message, `Full`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct OverlayRequest {
    /// The region.
    pub region: RegionId,
}
