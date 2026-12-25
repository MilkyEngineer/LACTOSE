//! The datagrams of the engine's own transport (`lactose_net_host::wire`, "The engine's own
//! transport"): one value for each row of its table, the one parser of what a socket
//! yields and the one encoder of what an end sends.

use core::fmt;

use lactose_core::{Error, ErrorKind, Result};
use lactose_net_host::Handshake;
use lactose_net_host::transport::MAX_DATAGRAM_BYTES;
use lactose_net_host::wire::{COOKIE_BYTES, HELLO_BYTES, MAX_CREDENTIAL_BYTES};

const HELLO: u8 = 0x01;
const COOKIE: u8 = 0x02;
const CONNECT: u8 = 0x03;
const ACCEPT: u8 = 0x04;
const REFUSE: u8 = 0x05;
const DATA: u8 = 0x06;
const CLOSE: u8 = 0x07;

const REFUSED_MISMATCH: u8 = 1;
const REFUSED_FULL: u8 = 2;
const REFUSED_ADDRESS_FULL: u8 = 3;

/// Why a refuse datagram says the connect is refused, as the datagram carries it: reason
/// `1` with the server's whole handshake, `2`, `3`. A parser cannot make a
/// `transport::Refusal` of it, which names the first hash that differs from the
/// client's own: the client does, with `Handshake::check`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UdpRefusal {
    /// The handshakes differ: the server's, all of it.
    Mismatch(Handshake),
    /// The server's connections have as many keys as it accepts, or two of them have
    /// this key already.
    Full,
    /// The server's connections from this address have as many keys as it accepts from
    /// one address, or this address has ended too many of late
    /// (`lactose_net_host::wire::CLOSED_PER_ADDRESS_CAP`).
    AddressFull,
}

/// One datagram of the engine's own transport, parsed: the rows of
/// `lactose_net_host::wire`'s table, with what follows the first byte. What the UDP
/// transports parse every datagram into, public so that a harness can reach the parser
/// without a socket.
///
/// Its `Debug` names the datagram and what it may tell: the handshake, the refusal and the
/// lengths of a credential and a payload. It prints no nonce, cookie, token, credential or
/// payload, since to know one is to pass for whoever holds it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UdpPacket<'a> {
    /// A client's first datagram, padded.
    Hello {
        /// The client's nonce.
        nonce: u64,
    },
    /// The server's answer to a hello.
    Cookie {
        /// The nonce answered.
        nonce: u64,
        /// The cookie.
        cookie: &'a [u8],
    },
    /// The cookie's return, with what the client presents.
    Connect {
        /// The client's nonce.
        nonce: u64,
        /// The cookie returned.
        cookie: &'a [u8],
        /// The client's handshake.
        handshake: Handshake,
        /// The join's credential.
        credential: &'a [u8],
    },
    /// The connection exists.
    Accept {
        /// The nonce answered.
        nonce: u64,
        /// The connection's token.
        token: u64,
    },
    /// The connect is refused.
    Refuse {
        /// The nonce answered.
        nonce: u64,
        /// Why, as the datagram states it.
        refusal: UdpRefusal,
    },
    /// One datagram of the wire above.
    Data {
        /// The connection's token.
        token: u64,
        /// The datagram, 1 to `MAX_DATAGRAM_BYTES` bytes.
        payload: &'a [u8],
    },
    /// The connection is closed.
    Close {
        /// The connection's token.
        token: u64,
    },
}

impl fmt::Debug for UdpPacket<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Hello { .. } => f.debug_struct("Hello"),
            Self::Cookie { .. } => f.debug_struct("Cookie"),
            Self::Connect { handshake, credential, .. } => {
                let mut packet = f.debug_struct("Connect");
                packet.field("handshake", handshake).field("credential_bytes", &credential.len());
                packet
            }
            Self::Accept { .. } => f.debug_struct("Accept"),
            Self::Refuse { refusal, .. } => {
                let mut packet = f.debug_struct("Refuse");
                packet.field("refusal", refusal);
                packet
            }
            Self::Data { payload, .. } => {
                let mut packet = f.debug_struct("Data");
                packet.field("payload_bytes", &payload.len());
                packet
            }
            Self::Close { .. } => f.debug_struct("Close"),
        }
        .finish_non_exhaustive()
    }
}

impl<'a> UdpPacket<'a> {
    /// Parses one UDP payload. Fails with `InvalidData` for anything the table does not
    /// allow: an unlisted first byte, a length its row excludes, a hello whose padding is
    /// not zeroes, a credential longer than its cap, a refusal reason that is not listed.
    /// So one packet has one byte form. Never panics, never reads outside `bytes`,
    /// allocates nothing.
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        Self::read(bytes).ok_or_else(|| {
            Error::new(ErrorKind::InvalidData, "not a datagram of the engine's own transport")
        })
    }

    /// Every row begins with its kind and one word, the nonce or the token.
    fn read(bytes: &'a [u8]) -> Option<Self> {
        let (&kind, rest) = bytes.split_first()?;
        let (&word, rest) = rest.split_first_chunk()?;
        let word = u64::from_le_bytes(word);
        match kind {
            HELLO => {
                let padded = bytes.len() == HELLO_BYTES && rest.iter().all(|&byte| byte == 0);
                padded.then_some(Self::Hello { nonce: word })
            }
            COOKIE => {
                (rest.len() == COOKIE_BYTES).then_some(Self::Cookie { nonce: word, cookie: rest })
            }
            CONNECT => {
                let (cookie, rest) = rest.split_at_checked(COOKIE_BYTES)?;
                let (handshake, rest) = rest.split_first_chunk()?;
                let (&length, credential) = rest.split_first()?;
                let length = usize::from(length);
                (length == credential.len() && length <= MAX_CREDENTIAL_BYTES).then_some(
                    Self::Connect {
                        nonce: word,
                        cookie,
                        handshake: Handshake::from_bytes(handshake),
                        credential,
                    },
                )
            }
            ACCEPT => {
                let token = u64::from_le_bytes(rest.try_into().ok()?);
                Some(Self::Accept { nonce: word, token })
            }
            REFUSE => {
                let (&reason, rest) = rest.split_first()?;
                let refusal = match reason {
                    REFUSED_MISMATCH => {
                        UdpRefusal::Mismatch(Handshake::from_bytes(rest.try_into().ok()?))
                    }
                    REFUSED_FULL if rest.is_empty() => UdpRefusal::Full,
                    REFUSED_ADDRESS_FULL if rest.is_empty() => UdpRefusal::AddressFull,
                    _ => return None,
                };
                Some(Self::Refuse { nonce: word, refusal })
            }
            DATA => (1..=MAX_DATAGRAM_BYTES)
                .contains(&rest.len())
                .then_some(Self::Data { token: word, payload: rest }),
            CLOSE => rest.is_empty().then_some(Self::Close { token: word }),
            _ => None,
        }
    }

    /// Appends the packet's bytes to `out`: `parse` of them gives the packet back. A
    /// hello is padded to `HELLO_BYTES`. Fails with `InvalidData` for a packet `parse`
    /// would refuse (a cookie of another length, a payload over the limit), and `out` is
    /// then as it was.
    pub fn encode(&self, out: &mut Vec<u8>) -> Result<()> {
        let start = out.len();
        let mut head = |kind: u8, word: u64| {
            out.push(kind);
            out.extend_from_slice(&word.to_le_bytes());
        };
        match *self {
            Self::Hello { nonce } => {
                head(HELLO, nonce);
                out.resize(start + HELLO_BYTES, 0);
            }
            Self::Cookie { nonce, cookie } => {
                head(COOKIE, nonce);
                out.extend_from_slice(cookie);
            }
            Self::Connect { nonce, cookie, handshake, credential } => {
                head(CONNECT, nonce);
                out.extend_from_slice(cookie);
                out.extend_from_slice(&handshake.to_bytes());
                // A longer credential does not come back from the parse below.
                out.push(credential.len() as u8);
                out.extend_from_slice(credential);
            }
            Self::Accept { nonce, token } => {
                head(ACCEPT, nonce);
                out.extend_from_slice(&token.to_le_bytes());
            }
            Self::Refuse { nonce, refusal } => {
                head(REFUSE, nonce);
                match refusal {
                    UdpRefusal::Mismatch(handshake) => {
                        out.push(REFUSED_MISMATCH);
                        out.extend_from_slice(&handshake.to_bytes());
                    }
                    UdpRefusal::Full => out.push(REFUSED_FULL),
                    UdpRefusal::AddressFull => out.push(REFUSED_ADDRESS_FULL),
                }
            }
            Self::Data { token, payload } => {
                head(DATA, token);
                out.extend_from_slice(payload);
            }
            Self::Close { token } => head(CLOSE, token),
        }
        // The parser is the one statement of what a row allows.
        if UdpPacket::read(&out[start..]) != Some(*self) {
            out.truncate(start);
            return Err(Error::new(
                ErrorKind::InvalidData,
                "a packet with a field its datagram does not allow",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use lactose_net_host::handshake::{BoundaryBuildId, CookedDataHash, ProtocolHash};

    use super::*;

    /// Every value that is known to its holder alone is 0x5b throughout, which prints as 91,
    /// as 6582955728264977243 or as 5b, and no other number here does.
    #[test]
    fn no_packet_prints_what_passes_for_its_holder() {
        const SECRET: u64 = 0x5b5b_5b5b_5b5b_5b5b;
        let handshake = Handshake {
            protocol: ProtocolHash(1),
            build: BoundaryBuildId(2),
            cooked: CookedDataHash(3),
        };
        let (cookie, credential, payload) = ([0x5b; COOKIE_BYTES], [0x5b; 16], [0x5b; 40]);
        for (packet, says) in [
            (UdpPacket::Hello { nonce: SECRET }, "Hello"),
            (UdpPacket::Cookie { nonce: SECRET, cookie: &cookie }, "Cookie"),
            (
                UdpPacket::Connect {
                    nonce: SECRET,
                    cookie: &cookie,
                    handshake,
                    credential: &credential,
                },
                "credential_bytes: 16",
            ),
            (UdpPacket::Accept { nonce: SECRET, token: SECRET }, "Accept"),
            (UdpPacket::Refuse { nonce: SECRET, refusal: UdpRefusal::Full }, "refusal: Full"),
            (UdpPacket::Data { token: SECRET, payload: &payload }, "payload_bytes: 40"),
            (UdpPacket::Close { token: SECRET }, "Close"),
        ] {
            let printed = format!("{packet:?} {packet:x?}");
            assert!(printed.contains(says), "{printed}");
            for secret in ["91", "6582955728264977243", "5b"] {
                assert!(!printed.contains(secret), "{printed}");
            }
        }
    }
}
