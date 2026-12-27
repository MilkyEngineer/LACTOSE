//! How far an entity stands from a client's own (D204): what its weight goes by while its
//! player has not claimed it, and what the packer's counts of sends and of waits are kept by.

use std::collections::BTreeMap;

use lactose_core::{StableKey, Tick};
use lactose_math::{Scalar, Vec3};

use super::{PackerCounters, WAIT_TICKS, Waits};

/// The squares of eight metres and of thirty-two.
const CLOSE: Scalar = Scalar::from_i32(8 * 8);
const AROUND: Scalar = Scalar::from_i32(32 * 32);

/// The most entities within eight metres that the decision's delay is stated for.
const CROWD: usize = 16;

/// One of the distances an entity is counted at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Distance {
    /// The client's player has claimed it, wherever it stands.
    Claimed,
    /// Within eight metres.
    Close,
    /// Within thirty-two.
    Around,
    /// Farther, or the one or the other never had a translation.
    Rest,
}

impl Distance {
    /// An unclaimed entity's. The squares are compared, in the scalar's own arithmetic, so
    /// that every target finds the same one.
    pub(super) fn between(own: Option<Vec3>, entity: Option<Vec3>) -> Self {
        let Some((own, entity)) = own.zip(entity) else { return Self::Rest };
        let squared = (entity - own).length_squared();
        if squared <= CLOSE {
            Self::Close
        } else if squared <= AROUND {
            Self::Around
        } else {
            Self::Rest
        }
    }
}

/// When each entity was last sent to one client, and at what distance.
#[derive(Default)]
pub(super) struct LastSends(BTreeMap<StableKey, (Tick, Distance)>);

impl LastSends {
    /// The entity is in the datagram of `tick`, at `distance`, `close` unclaimed ones standing
    /// within eight metres.
    pub(super) fn sent(
        &mut self,
        counters: &mut PackerCounters,
        key: StableKey,
        tick: Tick,
        distance: Distance,
        close: usize,
    ) {
        let sends = match distance {
            Distance::Claimed => &mut counters.claimed,
            Distance::Close => &mut counters.close,
            Distance::Around => &mut counters.around,
            Distance::Rest => &mut counters.rest,
        };
        sends.sends += 1;
        if let Some((last, at)) = self.0.insert(key, (tick, distance))
            && at == distance
        {
            let waits = if distance == Distance::Close && close > CROWD {
                &mut counters.close_in_crowd
            } else {
                &mut sends.waits
            };
            count(waits, tick.0.wrapping_sub(last.0));
        }
    }

    /// The entity ends for the client: another of its key is another entity.
    pub(super) fn forget(&mut self, key: StableKey) {
        self.0.remove(&key);
    }

    /// A full frame names every entity anew.
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
}

fn count(waits: &mut Waits, ticks: u32) {
    let at = WAIT_TICKS.iter().position(|&most| ticks <= most).unwrap_or(WAIT_TICKS.len());
    waits[at] += 1;
}
