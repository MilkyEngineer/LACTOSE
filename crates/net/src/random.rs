//! The source of randomness, a parameter of both ends (milestone 4's plan, decision 5.8):
//! a server draws its cookie key and each connection's token from it, a client its
//! handshake's nonce and, once, its player key. The binaries pass [`SystemEntropy`] and a
//! recorded test a [`SeededEntropy`], so that a recorded session's datagrams are a function
//! of its seeds. Nothing else in the crate is random: a link that drops by chance takes a
//! seed of its own ([`ImpairedConfig`](crate::transport::ImpairedConfig)).

use lactose_core::{Error, ErrorKind, Result};
use lactose_net_host::transport::PlayerKey;

/// Where an end's random bytes come from. An end owns its source and is its only caller;
/// no source is shared between ends, and none is global to a process.
pub trait Entropy: Send + 'static {
    /// Fills `bytes`. From the system's source no observer of earlier bytes can predict
    /// a later one. Fails with `Platform` if the source cannot answer; `bytes` is then
    /// unspecified and the caller uses none of it.
    fn fill(&mut self, bytes: &mut [u8]) -> Result<()>;
}

/// The operating system's source. What every binary passes.
#[derive(Clone, Copy, Default, Debug)]
pub struct SystemEntropy;

impl Entropy for SystemEntropy {
    fn fill(&mut self, bytes: &mut [u8]) -> Result<()> {
        getrandom::fill(bytes).map_err(|error| {
            Error::new(ErrorKind::Platform, format!("the system's source of randomness: {error}"))
        })
    }
}

/// A source whose bytes are a function of its seed and of how many were drawn before, the
/// same on every target and in every run. For recorded tests and the swarm's scripts
/// only: whoever knows the seed knows every cookie key and token drawn from it.
#[derive(Clone, Debug)]
pub struct SeededEntropy {
    draws: Draws,
    /// The word the next bytes are taken from, and how many of its bytes were.
    word: [u8; 8],
    taken: usize,
}

impl SeededEntropy {
    /// A source for `seed`. Two sources of one seed give the same bytes.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self { draws: Draws::new(seed), word: [0; 8], taken: 8 }
    }
}

impl Entropy for SeededEntropy {
    /// Never fails.
    fn fill(&mut self, bytes: &mut [u8]) -> Result<()> {
        for byte in bytes {
            if self.taken == self.word.len() {
                self.word = self.draws.word().to_le_bytes();
                self.taken = 0;
            }
            *byte = self.word[self.taken];
            self.taken += 1;
        }
        Ok(())
    }
}

/// A new player key, sixteen bytes of `entropy`: what a client draws once and keeps in
/// its profile. Fails as [`Entropy::fill`] does.
pub fn player_key(entropy: &mut dyn Entropy) -> Result<PlayerKey> {
    let mut key = [0; 16];
    entropy.fill(&mut key)?;
    Ok(PlayerKey(key))
}

/// SplitMix64: the words of a seed, for what must replay and need not be secret.
#[derive(Clone, Debug)]
pub(crate) struct Draws {
    state: u64,
}

impl Draws {
    pub(crate) fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub(crate) fn word(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut word = self.state;
        word = (word ^ (word >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        word = (word ^ (word >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        word ^ (word >> 31)
    }

    /// A number below `bound`, which is not zero: the high half of a product, whose bias
    /// at the bounds used here is under one in ten thousand million.
    pub(crate) fn below(&mut self, bound: u64) -> u64 {
        ((u128::from(self.word()) * u128::from(bound)) >> 64) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes do not depend on how the draws are divided, and are pinned: a recorded
    /// session's datagrams change if they do.
    #[test]
    fn a_seed_gives_its_bytes_however_they_are_drawn() {
        let mut whole = [0; 24];
        SeededEntropy::new(7).fill(&mut whole).unwrap();
        let mut source = SeededEntropy::new(7);
        let mut parts = Vec::new();
        for len in [0, 1, 7, 3, 13] {
            let mut part = vec![0; len];
            source.fill(&mut part).unwrap();
            parts.extend(part);
        }
        assert_eq!(parts, whole);
        assert_eq!(
            u64::from_le_bytes(whole[..8].try_into().unwrap()),
            0x63CB_E1E4_5932_0DD7,
            "SplitMix64's first word of seed 7"
        );
        let mut other = [0; 24];
        SeededEntropy::new(8).fill(&mut other).unwrap();
        assert_ne!(other, whole);
    }

    #[test]
    fn the_system_draws_another_key_each_time() {
        let first = player_key(&mut SystemEntropy).unwrap();
        let second = player_key(&mut SystemEntropy).unwrap();
        assert!(first != second, "two keys of the system's source are equal");
        assert!(first.0 != [0; 16] && second.0 != [0; 16]);
    }

    #[test]
    fn a_number_is_below_its_bound() {
        let mut draws = Draws::new(1);
        let mut seen = [0u32; 10];
        for _ in 0..10_000 {
            seen[draws.below(10) as usize] += 1;
        }
        assert!(seen.iter().all(|&count| (800..1_200).contains(&count)), "{seen:?}");
    }
}
