//! What the UDP transport's two ends share: a socket that is read without blocking and
//! waited on for a bounded time, and a peer's address as the handshake and the caps see it.

use std::io;
use std::net::{IpAddr, Ipv6Addr, SocketAddr, UdpSocket};
use std::time::Duration;

use lactose_core::{Error, ErrorKind, Result};
use lactose_net_host::transport::MAX_DATAGRAM_BYTES;
use lactose_net_host::wire::{MAX_DATAGRAMS_PER_POLL, TRANSPORT_HEADROOM_BYTES};

/// One byte over the longest datagram there is, so that a longer one, which the socket
/// cuts to the buffer, is still too long when it is parsed.
const RECEIVE_BYTES: usize = MAX_DATAGRAM_BYTES + TRANSPORT_HEADROOM_BYTES + 1;

/// Whether [`Socket::wait`] waits in the socket, where a datagram ends the wait, or
/// sleeps, where it does not: which of the two keeps closer to the millisecond asked.
/// `README.md`, "What a wait costs", has the figures and the sources.
///
/// - **Apple.** A socket's receive timeout is kept as closely as a sleep (measured).
/// - **Linux.** The kernel keeps a receive timeout in ticks of its clock, 4 ms at the
///   usual rate, and a sleep on a high-resolution timer.
/// - **Windows.** A receive timeout is whole milliseconds on the system's clock tick, and
///   was half a second longer than asked before Windows 8 and Windows Server 2019; the standard library's sleep
///   uses a high-resolution timer.
const WAITS_IN_THE_SOCKET: bool = cfg!(target_vendor = "apple");

/// A peer's address and port: sixteen address bytes, an IPv4 address mapped, so that a
/// peer is one value whether a socket of either family reports it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) struct Peer {
    pub(super) address: [u8; 16],
    pub(super) port: u16,
}

/// What the cap of one address counts under.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Place([u8; 16]);

impl Peer {
    pub(super) fn of(address: SocketAddr) -> Self {
        let bytes = match address.ip() {
            IpAddr::V4(address) => address.to_ipv6_mapped(),
            IpAddr::V6(address) => address,
        };
        Self { address: bytes.octets(), port: address.port() }
    }

    /// An IPv4 address whole, an IPv4 address mapped into an IPv6 one (`::ffff:0:0/96`, as
    /// a socket that serves both families reports its IPv4 peers) among them, or the first
    /// 64 bits of any other IPv6 address.
    pub(super) fn place(self) -> Place {
        let mut place = self.address;
        if Ipv6Addr::from(place).to_ipv4_mapped().is_none() {
            place[8..].fill(0);
        }
        Place(place)
    }
}

/// What [`Socket::drain`] hands on.
pub(super) enum Received<'a> {
    /// A datagram, or as much of one as is enough to see that it is too long.
    Datagram(&'a [u8], SocketAddr),
    /// A datagram longer than any there is, which the system dropped.
    Oversize,
}

/// A UDP socket that never blocks but in [`wait`](Self::wait).
pub(super) struct Socket {
    socket: UdpSocket,
    /// Set while the socket is in blocking mode, which outlives a [`wait`](Self::wait)
    /// only if the system refused to change it back.
    blocking: bool,
    /// Set when a poll ended at its bound, with the socket not read empty.
    pub(super) unread: bool,
    buffer: Vec<u8>,
}

impl Socket {
    pub(super) fn bind(address: SocketAddr) -> Result<Self> {
        let bind = || {
            let socket = UdpSocket::bind(address)?;
            socket.set_nonblocking(true)?;
            Ok(socket)
        };
        let socket = bind().map_err(|error: io::Error| {
            Error::new(ErrorKind::Network, format!("no socket on {address}: {error}"))
                .with_source(error)
        })?;
        Ok(Self { socket, blocking: false, unread: false, buffer: vec![0; RECEIVE_BYTES] })
    }

    pub(super) fn local_address(&self) -> Result<SocketAddr> {
        self.socket.local_addr().map_err(|error| {
            Error::new(ErrorKind::Network, "a socket without an address").with_source(error)
        })
    }

    /// Reads at most [`MAX_DATAGRAMS_PER_POLL`] times and hands `each` what a read gave,
    /// until the socket is empty or `each` answers `false`. `each` may send on the socket.
    pub(super) fn drain(&mut self, mut each: impl FnMut(&Self, Received<'_>) -> bool) {
        self.unread = false;
        if self.blocking && !self.unblock() {
            return;
        }
        let mut buffer = std::mem::take(&mut self.buffer);
        for left in (0..MAX_DATAGRAMS_PER_POLL).rev() {
            let received = match self.socket.recv_from(&mut buffer) {
                Ok((len, from)) => Received::Datagram(&buffer[..len], from),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if is_oversize(&error) => Received::Oversize,
                // It says nothing of the datagrams behind it: an earlier one found no port
                // (Windows), or a signal came. A socket that gives nothing else reads as
                // silence, and its connections time out.
                Err(_) => continue,
            };
            if !each(self, received) {
                break;
            }
            self.unread = left == 0;
        }
        self.buffer = buffer;
    }

    /// Sends one datagram, or drops it where the system has no room for it or says that an
    /// earlier one found no port. Fails with `Network` for any other error.
    pub(super) fn send(&self, to: SocketAddr, bytes: &[u8]) -> Result<()> {
        use io::ErrorKind as Io;
        match self.socket.send_to(bytes, to) {
            Ok(_) => Ok(()),
            Err(error) => match error.kind() {
                Io::WouldBlock | Io::Interrupted | Io::ConnectionReset | Io::ConnectionRefused => {
                    Ok(())
                }
                _ => Err(Error::new(ErrorKind::Network, format!("a datagram not sent: {error}"))
                    .with_source(error)),
            },
        }
    }

    /// [`Wait::wait`](super::Wait::wait) of both ends.
    pub(super) fn wait(&mut self, at_most: Duration) {
        if at_most.is_zero() || self.unread {
            return;
        }
        if !WAITS_IN_THE_SOCKET || !self.wait_in_the_socket(at_most) {
            std::thread::sleep(at_most);
        }
    }

    /// Waits for a datagram or for `at_most`, and answers whether the socket could be asked
    /// to. The standard library has no wait on a socket but a blocking read, so the socket
    /// blocks for the length of one, which leaves the datagram where it is.
    fn wait_in_the_socket(&mut self, at_most: Duration) -> bool {
        if self.socket.set_read_timeout(Some(at_most)).is_err()
            || self.socket.set_nonblocking(false).is_err()
        {
            return false;
        }
        self.blocking = true;
        // Its error is the timeout, or one the next poll reads.
        let _ = self.socket.peek_from(&mut [0]);
        self.unblock();
        true
    }

    fn unblock(&mut self) -> bool {
        self.blocking = self.socket.set_nonblocking(true).is_err();
        !self.blocking
    }
}

/// Windows answers a datagram longer than the buffer with `WSAEMSGSIZE`; the others cut it.
fn is_oversize(error: &io::Error) -> bool {
    cfg!(windows) && error.raw_os_error() == Some(10040)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    const ASKED: Duration = Duration::from_millis(1);

    fn socket() -> Socket {
        Socket::bind("127.0.0.1:0".parse().unwrap()).unwrap()
    }

    /// The median, the 99th percentile and the longest of many waits.
    fn lasted(mut wait: impl FnMut()) -> [Duration; 3] {
        let mut lasted: Vec<Duration> = (0..500)
            .map(|_| {
                let began = Instant::now();
                wait();
                began.elapsed()
            })
            .collect();
        lasted.sort_unstable();
        [lasted[lasted.len() / 2], lasted[lasted.len() * 99 / 100], lasted[lasted.len() - 1]]
    }

    /// Prints what a wait of a millisecond lasts here, both ways and as the transport waits
    /// (README, "What a wait costs"). What it holds the machine to is only that the one the
    /// transport uses is a wait of milliseconds and not of a clock's tenths of a second.
    #[test]
    #[cfg_attr(miri, ignore = "a socket")]
    fn a_wait_of_a_millisecond_is_one() {
        let mut socket = socket();
        let in_the_socket = lasted(|| assert!(socket.wait_in_the_socket(ASKED)));
        let asleep = lasted(|| std::thread::sleep(ASKED));
        let used = lasted(|| socket.wait(ASKED));
        let os = std::env::consts::OS;
        println!("wait of 1 ms on {os}, median, 99th percentile, longest of 500:");
        println!("wait of 1 ms on {os}, in the socket: {in_the_socket:?}");
        println!("wait of 1 ms on {os}, asleep: {asleep:?}");
        println!("wait of 1 ms on {os}, as used: {used:?}");
        assert!(used[0] >= ASKED / 2, "it waits: {used:?}");
        assert!(used[0] < Duration::from_millis(100), "{used:?}");
    }

    /// Where the wait is in the socket a datagram ends it and stays to be read, and after
    /// one the socket blocks nobody.
    #[test]
    #[cfg_attr(miri, ignore = "a socket")]
    fn a_datagram_ends_a_wait_in_the_socket() {
        let (mut waits, sends) = (socket(), socket());
        sends.send(waits.local_address().unwrap(), b"here").unwrap();
        let began = Instant::now();
        assert!(waits.wait_in_the_socket(Duration::from_secs(20)));
        assert!(began.elapsed() < Duration::from_secs(10));
        let mut read = Vec::new();
        waits.drain(|_, received| {
            if let Received::Datagram(bytes, _) = received {
                read.push(bytes.to_vec());
            }
            true
        });
        assert_eq!(read, [b"here"]);
        assert!(!waits.blocking && !waits.unread);
    }

    /// The socket is empty, so only the rule itself can end this wait, on the platforms
    /// that sleep as on those that wait in the socket.
    #[test]
    #[cfg_attr(miri, ignore = "a socket")]
    fn a_wait_behind_a_poll_that_left_datagrams_is_none() {
        let mut socket = socket();
        socket.unread = true;
        let began = Instant::now();
        socket.wait(Duration::from_secs(20));
        assert!(began.elapsed() < Duration::from_secs(10));
    }

    /// `each` that ends a drain leaves the rest in the socket.
    #[test]
    #[cfg_attr(miri, ignore = "a socket")]
    fn a_drain_ends_where_it_is_told() {
        let (mut reads, sends) = (socket(), socket());
        let to = reads.local_address().unwrap();
        for byte in 0..3 {
            sends.send(to, &[byte]).unwrap();
        }
        let mut read = Vec::new();
        while read.len() < 3 {
            let before = read.len();
            reads.drain(|_, received| {
                if let Received::Datagram(bytes, _) = received {
                    read.push(bytes[0]);
                }
                false
            });
            assert!(read.len() <= before + 1);
        }
        assert_eq!(read, [0, 1, 2]);
    }
}
