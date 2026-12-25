//! The caps of a server (`lactose_net_host::wire`, "The caps"), which count keys and not
//! connections: the one statement of them, for the UDP server and the loopback's.

use std::collections::BTreeMap;

use lactose_net_host::transport::{ConnectionId, PlayerKey, Refusal};

/// The live connections of a server by key, each with the place it counts under for the
/// cap of one address.
pub(super) struct Seats<P> {
    live: BTreeMap<(PlayerKey, ConnectionId), P>,
}

impl<P: Copy + Eq> Seats<P> {
    pub(super) fn new() -> Self {
        Self { live: BTreeMap::new() }
    }

    pub(super) fn insert(&mut self, key: PlayerKey, connection: ConnectionId, place: P) {
        self.live.insert((key, connection), place);
    }

    pub(super) fn remove(&mut self, key: PlayerKey, connection: ConnectionId) {
        self.live.remove(&(key, connection));
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.live.len()
    }

    /// Why a connect with `key` from `place` finds no seat, or `None` if it finds one.
    pub(super) fn refuses(
        &self,
        key: PlayerKey,
        place: P,
        connections: usize,
        per_address: usize,
    ) -> Option<Refusal> {
        let (mut keys, mut keys_here) = (0, 0);
        let (mut of_key, mut of_key_here) = (0, 0);
        // The map ascends by key, so an entry whose key is not the last one's begins a key.
        let (mut last, mut last_here) = (None, None);
        for (&(held, _), &at) in &self.live {
            if last != Some(held) {
                last = Some(held);
                keys += 1;
            }
            if at == place && last_here != Some(held) {
                last_here = Some(held);
                keys_here += 1;
            }
            if held == key {
                of_key += 1;
                of_key_here += usize::from(at == place);
            }
        }
        if of_key >= 2 || (of_key == 0 && keys >= connections) {
            Some(Refusal::Full)
        } else if of_key_here == 0 && keys_here >= per_address {
            Some(Refusal::AddressFull)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::random::Draws;

    /// The rule as `wire.rs` words it, over a list of who holds what: against it, some
    /// thousands of draws of a small server's joins and departures, or a few hundred under Miri.
    #[test]
    fn a_seat_is_refused_as_the_wire_says() {
        let mut draws = Draws::new(11);
        let (mut seats, mut live) = (Seats::new(), Vec::new());
        let mut decided = [0u32; 3];
        for connection in 0..if cfg!(miri) { 400 } else { 20_000 } {
            let connection = ConnectionId(connection);
            if draws.below(3) == 0 && !live.is_empty() {
                let (key, connection, _) =
                    live.swap_remove(draws.below(live.len() as u64) as usize);
                seats.remove(key, connection);
            }
            let (key, place) = (PlayerKey([draws.below(8) as u8; 16]), draws.below(3));
            let keys = |of: &dyn Fn(u64) -> bool| {
                live.iter().filter(|held| of(held.2)).map(|held| held.0).collect::<BTreeSet<_>>()
            };
            let (all, here) = (keys(&|_| true), keys(&|at| at == place));
            let of_key = live.iter().filter(|held| held.0 == key).count();
            let expected = if of_key == 2 || (!all.contains(&key) && all.len() >= 5) {
                Some(Refusal::Full)
            } else if !here.contains(&key) && here.len() >= 3 {
                Some(Refusal::AddressFull)
            } else {
                None
            };
            assert_eq!(seats.refuses(key, place, 5, 3), expected);
            decided[match expected {
                None => 0,
                Some(Refusal::Full) => 1,
                Some(_) => 2,
            }] += 1;
            if expected.is_none() {
                seats.insert(key, connection, place);
                live.push((key, connection, place));
            }
            assert_eq!(seats.len(), live.len());
        }
        assert!(decided.iter().all(|&count| count > 10), "{decided:?}");
    }
}
