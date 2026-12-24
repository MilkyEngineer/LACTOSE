//! The three transports (milestone 4's plan, decisions 5.7 and 5.8), each an
//! implementation of `lactose_net_host::transport::Transport` that passes its conformance
//! suite: the engine's own over UDP, with the handshake of
//! `lactose_net_host::wire`; a loopback inside one process; and a wrapper that delays and
//! drops what another carries, by a seed.
//!
//! A transport reads no clock: its time is the `now` of its latest `poll`. A constructor
//! takes what its backend needs to establish a connection, and a client's takes the
//! join's credential as opaque bytes its backend defines. For the two backends here that
//! is the sixteen bytes of the player key, and another length is refused at the
//! constructor with `InvalidData`.

mod impaired;
mod loopback;
mod packet;
mod seats;
mod socket;
mod udp;

use std::time::Duration;

use lactose_core::{Error, ErrorKind, Result};
use lactose_net_host::transport::{LinkStats, MAX_DATAGRAM_BYTES, PlayerKey};

pub use impaired::{Impaired, ImpairedConfig, Impairment};
pub use loopback::{LoopbackClient, LoopbackConfig, LoopbackDialer, LoopbackServer};
pub use packet::{UdpPacket, UdpRefusal};
pub use udp::{UdpClient, UdpCounters, UdpServer, UdpServerConfig};

/// A transport the network thread can sleep in.
pub trait Wait {
    /// Returns when a datagram may be ready for the next `poll`, or after `at_most`,
    /// whichever is first; it may return early for no reason, and returns at once for an
    /// `at_most` of zero and while a `poll` left datagrams unread. `at_most` is what is
    /// asked: the platform's timer adds its own, and an implementation chooses the wait
    /// that keeps closest to it. The UDP transports wait in the socket where the
    /// platform's receive timeout is fine enough, macOS, so a datagram wakes them, and
    /// sleep where it is not, Linux and Windows, so a datagram then waits for the sleep to
    /// end; the loopback and a wrapper over it sleep. This is the only call of a transport
    /// that blocks: `poll` and `send` never do. Never called by an owner that drives its
    /// end by instants of its own.
    ///
    /// `README.md`, "What a wait costs", has each platform's figures.
    fn wait(&mut self, at_most: Duration);
}

/// The rule every `send` begins with.
fn check_payload(payload: &[u8]) -> Result<()> {
    if payload.is_empty() || payload.len() > MAX_DATAGRAM_BYTES {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("a datagram carries 1 to {MAX_DATAGRAM_BYTES} bytes, not {}", payload.len()),
        ));
    }
    Ok(())
}

fn no_connection() -> Error {
    Error::new(ErrorKind::NotFound, "no established connection has this ID")
}

/// The credential of the two backends here.
fn player_key(credential: &[u8]) -> Result<PlayerKey> {
    credential.try_into().map(PlayerKey).map_err(|_| {
        Error::new(
            ErrorKind::InvalidData,
            format!("a player key is 16 bytes, not {}", credential.len()),
        )
    })
}

fn count_sent(stats: &mut LinkStats, payload: &[u8]) {
    stats.datagrams_sent += 1;
    stats.bytes_sent += payload.len() as u64;
}

fn count_received(stats: &mut LinkStats, payload: &[u8]) {
    stats.datagrams_received += 1;
    stats.bytes_received += payload.len() as u64;
}
