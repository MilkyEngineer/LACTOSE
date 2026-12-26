//! Networking (architecture section 4, `net`; sections 5.1 and 9; milestone 4's plan,
//! decisions 5.1, 5.2, 5.7 and 5.8): the server end and the client end over
//! `lactose-net-host`'s `Transport`, the network thread that pumps an end's network half,
//! the packer and the receiver, the reliable ordered channel, both ends of input, the
//! clock estimator, and the three transports. Its log target is `milkman`.
//!
//! Backend tier, outside the determinism boundary: sockets, instants and floats live
//! here, no `#[system]` is declared here, and what crosses into a world is
//! `lactose-net-api`'s records, which `app` carries. The `README.md` is the contract.
//!
//! # Status
//!
//! [`transport`], [`random`], [`thread`], [`wire`], [`channel`], [`pack`] and [`server`]
//! are built, but for [`server::ServerSession::inputs`]. The rest is facade: every signature
//! is final and every body is `todo!()`. The lanes that build it are named in the README,
//! part by part.
//!
//! # Where to start
//!
//! - [`server::server`] makes a server end, [`client::client`] a client end; each end is
//!   a network half that parses and sends, and a session half the tick reads and writes.
//!   [`thread::NetworkThread`] pumps a network half on the dedicated thread; a caller
//!   that has none pumps it itself.
//! - [`pack::Packer`] and [`receive::Receiver`] are the sender and the receiver as plain
//!   values, [`channel`] the reliable channel, [`input`] and [`clock`] the input path.
//! - [`wire`] holds the encoders and parsers of every datagram and message, to the text
//!   of `lactose_net_host::wire`.
//! - [`transport`] holds the UDP, loopback and impaired transports, and [`random`] the
//!   source of randomness they are given.
//!
//! Time is a parameter everywhere: every call that needs the time takes an `Instant`, and
//! only [`thread::NetworkThread`]'s loop reads a clock.

#![forbid(unsafe_code)]
#![allow(
    dead_code,
    unused_variables,
    clippy::ptr_arg,
    reason = "facade: most bodies are todo!() until the lanes of milestone 4 build them; the \
              lane that removes the last todo!() removes this"
)]

pub mod channel;
pub mod client;
pub mod clock;
pub mod input;
mod mailbox;
pub mod pack;
pub mod random;
pub mod receive;
pub mod server;
pub mod thread;
pub mod transport;
pub mod wire;

use lactose_net_host::message::EndReason;
use lactose_net_host::transport::DisconnectReason;

/// How a connection ended, as the end that reports it knows it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Ended {
    /// The transport reported it and the peer gave no reason: `Remote`, `TimedOut`,
    /// `Failed`, or `Refused` for a dial that was never established. A client that reads
    /// this was cut off, or refused, and may dial again.
    Transport(DisconnectReason),
    /// The peer said why before it closed.
    Peer(EndReason),
    /// This end closed it, for this reason.
    Local(EndReason),
}

// What the contract promises of each type that changes threads or is shared between
// them. An implementation that loses one of these does not compile.
const _: () = {
    const fn send<T: Send>() {}
    const fn send_sync<T: Send + Sync>() {}
    const fn half<T: thread::NetworkHalf>() {}

    send::<server::ServerNetwork<transport::UdpServer>>();
    send::<server::ServerNetwork<transport::Impaired<transport::LoopbackServer>>>();
    send::<server::ServerSession>();
    send::<server::PackerTask>();
    send::<server::ServerEvent>();
    send::<client::ClientNetwork<transport::UdpClient>>();
    send::<client::ClientNetwork<transport::Impaired<transport::LoopbackClient>>>();
    send::<client::ClientSession>();
    send::<client::ClientEvent>();
    send::<pack::Packer>();
    send::<pack::PackerInput>();
    send::<pack::PackerOutput>();
    send::<receive::Receiver>();
    send::<channel::ChannelSender>();
    send::<channel::ChannelReceiver>();
    send::<input::InputSender>();
    send::<input::InputQueue>();
    send::<clock::ClockEstimator>();
    send::<thread::NetworkThread<server::ServerNetwork<transport::UdpServer>>>();
    send::<thread::NetworkThread<client::ClientNetwork<transport::UdpClient>>>();
    send::<transport::UdpServer>();
    send::<transport::UdpClient>();
    send::<transport::LoopbackServer>();
    send::<transport::LoopbackClient>();
    send::<random::SystemEntropy>();
    send::<random::SeededEntropy>();
    send_sync::<transport::LoopbackDialer>();
    send_sync::<wire::WireSchema>();
    send_sync::<Ended>();

    // The network thread runs the two network halves, over a transport that can wait,
    // and nothing else: the trait is sealed.
    half::<server::ServerNetwork<transport::UdpServer>>();
    half::<server::ServerNetwork<transport::LoopbackServer>>();
    half::<client::ClientNetwork<transport::UdpClient>>();
    half::<client::ClientNetwork<transport::Impaired<transport::LoopbackClient>>>();
};
