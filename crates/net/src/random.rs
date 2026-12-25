//! The source of randomness, a parameter of both ends (milestone 4's plan, decision 5.8):
//! a server draws its cookie key and each connection's token from it, a client its
//! handshake's nonce and, once, its player key. The binaries pass [`SystemEntropy`] and a
//! recorded test a [`SeededEntropy`], so that a recorded session's datagrams are a function
//! of its seeds. Nothing else in the crate is random: a link that drops by chance takes a
//! seed of its own ([`ImpairedConfig`](crate::transport::ImpairedConfig)).

use lactose_core::Result;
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
        todo!()
    }
}

/// A source whose bytes are a function of its seed and of how many were drawn before, the
/// same on every target and in every run. For recorded tests and the swarm's scripts
/// only: whoever knows the seed knows every cookie key and token drawn from it.
#[derive(Clone, Debug)]
pub struct SeededEntropy {
    state: u64,
}

impl SeededEntropy {
    /// A source for `seed`. Two sources of one seed give the same bytes.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        todo!()
    }
}

impl Entropy for SeededEntropy {
    /// Never fails.
    fn fill(&mut self, bytes: &mut [u8]) -> Result<()> {
        todo!()
    }
}

/// A new player key, sixteen bytes of `entropy`: what a client draws once and keeps in
/// its profile. Fails as [`Entropy::fill`] does.
pub fn player_key(entropy: &mut dyn Entropy) -> Result<PlayerKey> {
    todo!()
}
