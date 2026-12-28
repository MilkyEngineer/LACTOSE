//! The client end: two parts that one call makes together, joined by mailboxes, and the
//! reading end of the interpolation buffer.
//!
//! - [`ClientNetwork`], the network half, owns the transport, the reliable channel, the
//!   [`Receiver`](crate::receive::Receiver), the clock estimator and the input sender.
//!   A whole client's network thread pumps it; a caller with no thread to spare pumps it
//!   itself, which is how thirty-two ends run in one process.
//! - [`ClientSession`], the session half, is the tick's side: `app` takes the frames and
//!   the clock from it and gives it each tick's sample and its acknowledgements.
//!
//! Nothing of an end is global to a process: two ends share nothing, and an end reads no
//! clock and no source of randomness but its transport's.

mod steering;

use std::sync::Arc;
use std::time::Instant;

use lactose_core::{Result, Tick};
use lactose_input::PlayerInput;
use lactose_net_api::StagedFrame;
use lactose_net_host::interpolation::PresentationTime;
use lactose_net_host::message::{ClientReady, JoinAccepted, ResyncRequest};
use lactose_net_host::transport::Transport;
use lactose_net_host::{ClockEstimate, InterpolationReader};

use crate::Ended;
use crate::clock::ClockConfig;
use crate::mailbox::Mailbox;
use crate::receive::ReceiverCounters;
use crate::wire::WireSchema;
use steering::ClockSlot;

/// What the two halves share of input and the clock.
struct Shared {
    to_network: Mailbox<ToNetwork>,
    clock: ClockSlot,
}

/// What the session half hands the network half.
enum ToNetwork {
    /// For [`Steering::sample`](steering::Steering::sample).
    Sample { tick: Tick, sample: PlayerInput },
    /// [`ClientSession::clock`] gave a snap: for [`Steering::moved`](steering::Steering::moved).
    /// The samples behind it are of the clock moved.
    Moved,
}

/// How many staged frames may wait for [`ClientSession::poll`] before the network half
/// stops keeping them: two seconds of frames at sixty a second. A frame loop that does
/// not poll for longer (a window being dragged, a debugger) is past what catching up
/// recovers, and its frames are acknowledged already, so the server would not slow down.
/// At one frame more the network half drops every frame that waits, counts them
/// ([`ClientNetworkCounters::overrun`]), stages nothing more, and asks for a resync at
/// its first pass after the session's next [`poll`](ClientSession::poll): while nobody
/// reads, it asks for nothing. The other events that wait are kept.
///
/// From the drop its receiver awaits a full frame, as after a request: it stages no
/// state datagram, and the clock still observes each. The request is the one
/// [`ClientSession::resync`] would send, with `ResyncReason::BehindCatchUp`, and it goes
/// only if a full frame is still awaited at that pass: one the server sent unasked
/// meanwhile, a gather's, is staged when it arrives and ends the wait, and the frames
/// after it count towards the limit again. So the next frame the session reads is a full
/// frame, which replaces what the dropped ones would have built; a window held for ten
/// minutes costs the server no frame while it is held and one when it is let go; and a
/// session that polls too seldom to keep up is cut a frame no more often than
/// [`RESYNC_SPACING_TICKS`](crate::pack::RESYNC_SPACING_TICKS) allows. Asked at the drop
/// instead, each frame cut would arrive unread, a hundred and twenty more would follow
/// it, and the half would ask again for as long as nobody read.
pub const MAX_FRAMES_UNREAD: usize = 120;

/// What a client end is built with.
#[derive(Clone, Debug)]
pub struct ClientConfig {
    /// The wire's schema, the same value the server holds.
    pub schema: Arc<WireSchema>,
    /// The slots of the interpolation buffer: `MAX_ENTITIES_PER_CLIENT` for a server
    /// that names that many.
    pub slots: u32,
    /// The clock estimator's.
    pub clock: ClockConfig,
    /// How many input datagrams leave for each second of ticks the prediction world steps,
    /// twenty to sixty.
    pub packets_per_second: u16,
}

/// A client end over `transport`, whose dial its constructor began. Fails with
/// `InvalidData` for no slot or a send rate outside twenty to sixty.
pub fn client<T: Transport>(
    transport: T,
    config: ClientConfig,
) -> Result<(ClientNetwork<T>, ClientSession, InterpolationReader)> {
    todo!()
}

/// What the session half reports, in the order it happened.
#[derive(Clone, PartialEq, Debug)]
pub enum ClientEvent {
    /// The transport established the connection.
    Connected,
    /// The server accepted the join. The frames after it begin with the join's full
    /// frame, and frames reported before it belong to no session.
    Accepted(JoinAccepted),
    /// One staged frame, for the inboxes of the client's worlds in the order reported.
    /// A full frame (`StagedFrame::full`) may come at any time, asked for or not: it
    /// replaces what the client holds.
    Frame(Arc<StagedFrame>),
    /// The connection is over: the last event. The end is closed.
    Ended(Ended),
}

/// What [`ClientSession::clock`] reads, both of one state of the estimator.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ClockReading {
    /// What paces the prediction world.
    pub estimate: ClockEstimate,
    /// The server time of the state a datagram arriving at that instant would carry
    /// ([`ClockEstimator::received_time`](crate::clock::ClockEstimator::received_time)). A
    /// frame samples the interpolation buffer at this less its sampling delay, six ticks by
    /// default (D204), and never at the newest staged tick less a constant, which stalls at a
    /// loss.
    pub received: PresentationTime,
}

/// What a client's network half has counted.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ClientNetworkCounters {
    /// Datagrams that did not parse: dropped whole.
    pub malformed: u64,
    /// What the receiver counted.
    pub receiver: ReceiverCounters,
    /// Input datagrams sent.
    pub inputs_sent: u64,
    /// Resync requests the session made while a full frame was awaited: dropped, since
    /// the frame on its way answers them.
    pub resyncs_dropped: u64,
    /// Frames dropped unread because [`MAX_FRAMES_UNREAD`] waited.
    pub overrun: u64,
    /// Datagrams the transport did not take.
    pub unsent: u64,
}

/// The network half of a client end.
pub struct ClientNetwork<T: Transport> {
    pub(crate) transport: T,
}

impl<T: Transport> ClientNetwork<T> {
    /// One pass, at `now`, which is never earlier than the `now` of the pass before:
    /// polls the transport once and parses every datagram that poll yields; gives state
    /// datagrams to the estimator and the receiver and messages to the receiver, and
    /// what the receiver staged to the session; sends the input datagram, the fragments
    /// and the receipt that are due.
    ///
    /// Returns the earliest instant, always after `now`, at which it will have something
    /// due with no datagram arriving and nothing handed to it. The instant leaves out
    /// the transport's own timers (a dial's resend, a timeout, what an impaired link
    /// holds), which `Transport` has no call for: an owner that pumps by instants of its
    /// own pumps at least every [`MAX_WAIT`](crate::thread::MAX_WAIT), as the thread
    /// does. Does nothing once [`closed`](Self::closed).
    pub fn pump(&mut self, now: Instant) -> Instant {
        todo!()
    }

    /// Whether the end is over: the connection ended, by either side or by the session
    /// half being dropped. From then the mailbox this half reads is marked unread, as
    /// its drop would mark it, and what the session half appends is freed at once.
    #[must_use]
    pub fn closed(&self) -> bool {
        todo!()
    }

    /// The transport, for its statistics.
    #[must_use]
    pub fn transport(&self) -> &T {
        todo!()
    }

    /// What it has counted.
    #[must_use]
    pub fn counters(&self) -> ClientNetworkCounters {
        todo!()
    }
}

/// The session half of a client end.
pub struct ClientSession {
    shared: Arc<Shared>,
    /// The estimator's count of snaps as of the last estimate given.
    snaps: u32,
}

impl ClientSession {
    /// Appends the events since the last call, in order, and tells the network half
    /// that somebody reads: a resync it owes for frames dropped unread
    /// ([`MAX_FRAMES_UNREAD`]) goes at its first pass after this call.
    pub fn poll(&mut self, events: &mut Vec<ClientEvent>) {
        todo!()
    }

    /// The clock at `now`, from the observations the network half had made by its last pass;
    /// `None` before the first state datagram. The estimate's `snap` is set once for each time
    /// the estimator decided one, however many observations lie between two calls, so a caller
    /// moves its clock at each estimate that says so, before the next sample it gives. From
    /// that answer on the estimator judges the clock anew, by what the server takes of the
    /// samples given after it: a client that is still late or early, because the move did not
    /// cure it or was not made, is told again. So this is for the one that moves the clock;
    /// what others show of it they are given.
    pub fn clock(&mut self, now: Instant) -> Option<ClockReading> {
        let estimator = self.shared.clock.read()?;
        let mut estimate = estimator.estimate(now)?;
        estimate.snap &= self.snaps != estimator.snaps();
        self.snaps = estimator.snaps();
        if estimate.snap {
            self.shared.to_network.push(ToNetwork::Moved);
        }
        Some(ClockReading { estimate, received: estimator.received_time(now)? })
    }

    /// The client's own sample for `tick`, once a tick, ascending but where a resync moved
    /// the prediction world: the value that world simulates, for every tick it steps, one
    /// it steps again after its clock went back among them. Kept nowhere once the end is
    /// [`closed`](Self::closed), so a frame loop that goes on calling it grows nothing.
    pub fn input(&mut self, tick: Tick, sample: PlayerInput) {
        self.shared.to_network.push(ToNetwork::Sample { tick, sample });
    }

    /// The client has loaded a region in both of its worlds, from the document stamped
    /// `ready.tick`.
    pub fn ready(&mut self, ready: ClientReady) {
        todo!()
    }

    /// Asks for a full frame. The network half sends the request at its next pass
    /// unless its receiver awaits a full frame already (after an earlier request, before
    /// the join's, or after frames were dropped unread): the request is then dropped and
    /// counted ([`ClientNetworkCounters::resyncs_dropped`]), since the frame on its way
    /// answers it, or the request the half owes for the dropped frames does, and a
    /// second frame would be cut for nothing. So a caller asks as often as it has a
    /// reason and keeps no state of its own.
    ///
    /// Frames the network half staged before it took the request may still be reported,
    /// a full frame among them, and are ordinary frames: every full frame replaces what
    /// the client holds, whichever request it was cut for. What a caller may rely on is
    /// that a full frame cut after the server took the request follows, unless the
    /// connection ends first.
    pub fn resync(&mut self, request: ResyncRequest) {
        todo!()
    }

    /// Leaves: the server is told `EndReason::Left`, and [`ClientEvent::Ended`] follows
    /// with `Ended::Local`.
    pub fn leave(&mut self) {
        todo!()
    }

    /// Whether the network half is closed or was dropped. The events appended before
    /// that are still there, [`ClientEvent::Ended`] with its reason among them: one more
    /// [`poll`](Self::poll) after this is true returns the last of them, and a caller
    /// reads it before it decides to dial again. Nothing is reported after it.
    #[must_use]
    pub fn closed(&self) -> bool {
        todo!()
    }
}

#[cfg(test)]
mod tests;
