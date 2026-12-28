//! The samples' way through the server end, from one thread. `threads` has it on three.

use lactose_input::{SampleHistory, Yaw};
use lactose_sim::PlayerSample;

use super::*;
use crate::random::Draws;

fn facing(yaw: u16) -> PlayerInput {
    PlayerInput { yaw: Yaw(yaw), ..PlayerInput::IDLE }
}

impl End {
    fn inputs(&mut self, tick: u32) -> BTreeMap<PlayerId, PlayerSample> {
        let mut inputs = BTreeMap::new();
        self.session.inputs(Tick(tick), &mut inputs).expect("a tick after the last");
        inputs
    }

    /// What the packer was told of the inputs, and nothing else of what waits for it.
    fn applied(&mut self) -> Vec<(ConnectionId, u32, bool, i8)> {
        let told = |input| match input {
            PackerInput::Applied { connection, tick, substituted, margin } => {
                Some((connection, tick.0, substituted, margin))
            }
            _ => None,
        };
        self.session.shared.to_packer.take().into_iter().filter_map(told).collect()
    }
}

fn received(tick: u32, yaw: u16) -> PlayerSample {
    facing(yaw).to_player_sample(Tick(tick))
}

fn substituted(tick: u32, yaw: u16) -> PlayerSample {
    PlayerSample { substituted: true, ..received(tick, yaw) }
}

#[test]
fn a_tick_is_given_each_players_sample_and_the_packer_is_told() {
    let mut end = End::new();
    assert_eq!(end.inputs(4), BTreeMap::new());
    let (mut first, one) = end.admit(1, 1);
    let (mut second, two) = end.admit(2, 2);
    end.applied();
    first.input(6, vec![facing(6), facing(5)]);
    second.input(5, vec![facing(50)]);
    end.pump();
    assert_eq!(end.inputs(5), [(player(1), received(5, 5)), (player(2), received(5, 50))].into());
    assert_eq!(end.applied(), [(one, 5, false, 1), (two, 5, false, 0)]);
    assert_eq!(
        end.inputs(6),
        [(player(1), received(6, 6)), (player(2), substituted(6, 50))].into()
    );
    assert_eq!(end.applied(), [(one, 6, false, 0), (two, 6, true, -1)]);
    // A tick that is not after the last is refused, and nobody hears of it.
    let mut inputs = BTreeMap::new();
    for tick in [6, 5, 6 + (1 << 31)] {
        let refused = end.session.inputs(Tick(tick), &mut inputs);
        assert_eq!(refused.unwrap_err().kind(), ErrorKind::InvalidData);
    }
    assert!(inputs.is_empty() && end.applied().is_empty());
    assert_eq!(end.inputs(7).len(), 2);
    assert_eq!(end.overflowed(), 0);
}

/// What a connection sent before it was admitted is nobody's, and a seat's new connection has
/// none of what the old one sent.
#[test]
fn a_queue_begins_with_the_admission() {
    let mut end = End::new();
    end.inputs(1);
    let (mut old, one) = end.connect(1);
    old.input(3, vec![facing(3), facing(2)]);
    end.pump();
    end.poll();
    end.session.admit(one, player(1), key(1));
    assert_eq!(end.inputs(2), BTreeMap::new());
    old.input(4, vec![facing(4), facing(3)]);
    end.pump();
    assert_eq!(end.inputs(3), [(player(1), received(3, 3))].into());
    // Tick 4 of the old connection is held when the new one takes the seat, and one more of
    // it is on its way.
    let (mut new, two) = end.connect(2);
    old.input(5, vec![facing(5)]);
    end.pump();
    end.session.admit(two, player(1), key(1));
    assert_eq!(end.inputs(4), BTreeMap::new());
    new.input(5, vec![facing(55)]);
    end.pump();
    end.applied();
    assert_eq!(end.inputs(5), [(player(1), received(5, 55))].into());
    assert_eq!(end.applied(), [(two, 5, false, 0)]);
}

/// Before a tick was asked for there is no queue to begin; the first tick asked for begins it.
#[test]
fn a_connection_admitted_before_the_first_tick_begins_at_it() {
    let mut end = End::new();
    let (mut bot, _) = end.admit(1, 1);
    let reach = 70 + SampleHistory::CAPACITY as u32;
    bot.input(reach - 1, (0..8).map(|back| facing((reach - 1 - back) as u16)).collect());
    end.pump();
    for tick in 70..reach {
        assert_eq!(end.inputs(tick), [(player(1), received(tick, tick as u16))].into());
    }
}

/// A tick takes the events out of the mailbox with the samples: the next poll reports them in
/// their order, by the rules it has for any.
#[test]
fn the_events_a_tick_finds_are_reported_by_the_next_poll() {
    let mut end = End::new();
    let (bot, one) = end.admit(1, 1);
    end.inputs(1);
    let _second = Bot::new(&end.dialer, 2);
    let third = Bot::new(&end.dialer, 3);
    end.pump();
    drop((bot, third));
    end.inputs(2);
    end.pump();
    end.inputs(3);
    let events = end.poll();
    let gone = ended(one, Ended::Transport(DisconnectReason::Remote));
    // The third was over by the first poll that would have reported it.
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(matches!(events[0], ServerEvent::Connected { .. }), "{events:?}");
    assert_eq!(events[1], gone);
    assert_eq!(end.poll(), []);
    // And the last pass of an end that is over is reported though a tick took it.
    end.session.shutdown();
    end.pump();
    end.inputs(4);
    assert!(end.session.closed());
    assert!(matches!(end.poll()[..], [ServerEvent::Disconnected { .. }]));
    assert_eq!(end.poll(), []);
}

/// What the packer acknowledges is there for the tick after: the samples go to the session
/// before their acknowledgement goes to the packer.
#[test]
fn a_datagrams_samples_are_handed_over_before_its_acknowledgement() {
    let mut end = End::new();
    let (mut bot, _) = end.admit(1, 1);
    bot.sample(1);
    let End { mut network, session, packer: _packer, now, .. } = end;
    let shared = Arc::clone(&session.shared);
    let is_input = |entry: &ToSession| matches!(entry, ToSession::Input { .. });
    // The pump stands still where it tells the packer.
    let telling = shared.to_packer.slot();
    thread::scope(|scope| {
        scope.spawn(move || network.pump(now));
        until("the session to have the samples", || shared.to_session.count(is_input) > 0);
        drop(telling);
    });
}

/// A tick of a session whose end is over is given what waited, and tells nobody.
#[test]
fn a_closed_end_keeps_nothing_of_a_tick() {
    let mut end = End::new();
    let (mut bot, one) = end.admit(1, 1);
    bot.input(2, vec![facing(2), facing(1)]);
    end.pump();
    end.applied();
    end.inputs(1);
    assert_eq!(end.applied(), [(one, 1, false, 1)]);
    let End { network, mut session, packer: _packer, .. } = end;
    drop(network);
    assert!(session.closed());
    let mut inputs = BTreeMap::new();
    session.inputs(Tick(2), &mut inputs).expect("a tick after the last");
    assert_eq!(inputs, [(player(1), received(2, 2))].into());
    assert_eq!(session.shared.to_packer.count(|_| true), 0);
}

/// A server that stood still for a second finds what its client sent in time all at once, and
/// the ticks it owes are given it.
#[test]
fn a_tick_that_catches_up_loses_nothing_that_came_in_time() {
    let mut end = End::new();
    end.inputs(9);
    let (mut bot, _) = end.admit(1, 1);
    let owed = 10..70;
    for tick in owed.clone() {
        let newest = tick + 2;
        bot.input(newest, (0..8).map(|back| facing((newest - back) as u16)).collect());
        end.pump();
    }
    assert_eq!(end.overflowed(), 0);
    for tick in owed {
        assert_eq!(end.inputs(tick), [(player(1), received(tick, tick as u16))].into());
    }
}

/// A tick that stands still costs its connection samples past the cap, and the packer none
/// of their acknowledgements; a packer that stands still the other way round.
#[test]
fn each_mailbox_counts_input_datagrams_alone() {
    let cap = MAX_QUEUED_DATAGRAMS_PER_CONNECTION as u64;
    let mut end = End::new();
    end.inputs(1);
    let (mut bot, _) = end.admit(1, 1);
    for _ in 0..cap {
        bot.sample(2);
    }
    end.pump();
    assert_eq!(end.overflowed(), 0);
    end.packer.take();
    bot.sample(2);
    end.pump();
    assert_eq!(end.overflowed(), 1, "the tick's alone");
    assert!(end.session.shared.to_packer.take().len() == 1);
    end.inputs(2);
    for _ in 0..=cap {
        bot.sample(3);
    }
    end.pump();
    assert_eq!(end.overflowed(), 3, "one more in each");
}

/// What one client is given does not depend on what another sends: anything, at any rate,
/// for any tick.
#[test]
fn no_client_moves_anothers_inputs() {
    let ticks = if cfg!(miri) { 12 } else { 200_u32 };
    let script = |seed: Option<u64>| {
        let mut end = End::new();
        end.inputs(1);
        let (mut honest, _) = end.admit(1, 1);
        let (mut forger, _) = end.admit(2, 2);
        let mut draws = Draws::new(seed.unwrap_or(0));
        let mut given = Vec::new();
        for tick in 2..ticks {
            let newest = tick + 3;
            if !tick.is_multiple_of(5) {
                honest.input(newest, (0..4).map(|back| facing((newest - back) as u16)).collect());
            }
            for _ in 0..seed.map_or(0, |_| draws.below(100)) {
                let samples = (0..=draws.below(8)).map(|_| facing(draws.word() as u16)).collect();
                forger.input = PacketSequence(draws.word() as u16);
                // Half of them for ticks the queues still take.
                let newest = match draws.below(2) {
                    0 => draws.word() as u32,
                    _ => tick + draws.below(12) as u32,
                };
                forger.input(newest, samples);
            }
            end.pump();
            given.push(end.inputs(tick).remove(&player(1)));
            end.applied();
            end.now += Duration::from_secs(1) / 60;
        }
        given
    };
    let alone = script(None);
    assert!(alone.iter().all(Option::is_some));
    for seed in 0..if cfg!(miri) { 1 } else { 8 } {
        assert_eq!(script(Some(seed)), alone, "seed {seed}");
    }
}
