//! What a parser of this crate does with bytes nobody sent it honestly: valid datagrams
//! changed by their structure, from a seed, a fixed number for each parser. No input makes
//! one panic, and none makes it allocate more than its cap, which the tagged global
//! allocator this binary installs counts. The crates that parse forbid `unsafe`, so a read
//! past the datagram is a panic; what a parser returns is checked besides to lie within it.
//!
//! [`attack`] is the harness: a parser is one call of it, with the datagrams it accepts,
//! its cap, and what must hold of a datagram that parsed. The parsers of the wire above the
//! transport join it here as they are built.

#![forbid(unsafe_code)]
// A binary that installs `TaggedAlloc` runs under Miri only with Tree Borrows
// (`crates/core/SAFETY.md`), and the crate's Miri run uses Stacked Borrows.
#![cfg(not(miri))]

use lactose_core::{AllocTag, TaggedAlloc};
use lactose_net::random::{Entropy, SeededEntropy};
use lactose_net::transport::{UdpPacket, UdpRefusal};
use lactose_net_host::Handshake;
use lactose_net_host::transport::MAX_DATAGRAM_BYTES;
use lactose_net_host::wire::{COOKIE_BYTES, MAX_CREDENTIAL_BYTES, TRANSPORT_HEADROOM_BYTES};

#[global_allocator]
static ALLOCATOR: TaggedAlloc = TaggedAlloc::system();

/// How many datagrams each parser is given, in the test profile and in release alike.
const DATAGRAMS: usize = 400_000;

/// The most one parse may allocate, as [`TaggedAlloc`] counts it: a room that is freed
/// before the parse returns is one allocation whatever its size, and one that grows in
/// place of a new one is none. So a cap of none is held whole, and any other says nothing of
/// how large a parser's room gets for a while.
#[derive(Clone, Copy)]
struct Cap {
    allocations: u64,
    /// What it still holds when it returns, its result among it.
    bytes: usize,
}

struct Draws(SeededEntropy);

impl Draws {
    fn word(&mut self) -> u64 {
        let mut word = [0; 8];
        self.0.fill(&mut word).expect("a seeded source never fails");
        u64::from_le_bytes(word)
    }

    /// Below `bound`, or zero for a bound of zero.
    fn below(&mut self, bound: usize) -> usize {
        (self.word() % bound.max(1) as u64) as usize
    }

    fn range(&mut self, len: usize) -> std::ops::Range<usize> {
        let (a, b) = (self.below(len + 1), self.below(len + 1));
        a.min(b)..a.max(b)
    }

    /// The values a length or a count goes wrong at.
    fn boundary(&mut self) -> u64 {
        const AT: [u64; 12] =
            [0, 1, 0x7f, 0x80, 0xff, 0x100, 1199, 1200, 1201, 0x7fff, 0xffff, u64::MAX];
        AT[self.below(AT.len())]
    }
}

/// Changes `datagram` once by its structure; `other` is another valid one to splice from.
fn mutate(datagram: &mut Vec<u8>, other: &[u8], draws: &mut Draws) {
    let len = datagram.len();
    match draws.below(9) {
        0 => datagram.truncate(draws.below(len + 1)),
        1 => {
            let extra = draws.below(64);
            datagram.extend((0..extra).map(|_| draws.word() as u8));
        }
        // A field of one, two, four or eight bytes at a value lengths go wrong at.
        2 => {
            let (width, value) = (1 << draws.below(4), draws.boundary().to_le_bytes());
            let at = draws.below(len);
            for (to, from) in datagram.iter_mut().skip(at).zip(&value[..width]) {
                *to = *from;
            }
        }
        3 => {
            let at = draws.below(len);
            if let Some(byte) = datagram.get_mut(at) {
                *byte ^= 1 << draws.below(8);
            }
        }
        // The front of one before the end of another.
        4 => {
            datagram.truncate(draws.below(len + 1));
            datagram.extend_from_slice(&other[draws.below(other.len() + 1)..]);
        }
        5 => {
            let (to, from) = (draws.range(len), draws.range(other.len()));
            datagram.splice(to, other[from].iter().copied());
        }
        6 => {
            let range = draws.range(len);
            datagram.drain(range);
        }
        7 => {
            let copy = datagram[draws.range(len)].to_vec();
            datagram.extend(copy);
        }
        // Another kind over the same body.
        _ => {
            if let (Some(kind), Some(theirs)) = (datagram.first_mut(), other.first()) {
                *kind = *theirs;
            }
        }
    }
}

/// Gives `parse` [`DATAGRAMS`] datagrams, each one of `valid` changed one to four times,
/// and answers how many of them it accepted. Panics with the datagram for a parse that goes
/// over `cap`; `holds` states what is true of a datagram that parsed.
fn attack<R>(
    seed: u64,
    valid: &[Vec<u8>],
    cap: Cap,
    parse: impl Fn(&[u8]) -> lactose_core::Result<R>,
    holds: impl Fn(&[u8]),
) -> usize {
    for datagram in valid {
        assert!(parse(datagram).is_ok(), "a valid one is refused: {datagram:02x?}");
        holds(datagram);
    }
    let mut draws = Draws(SeededEntropy::new(seed));
    let mut accepted = 0;
    for _ in 0..DATAGRAMS {
        let mut datagram = valid[draws.below(valid.len())].clone();
        for _ in 0..=draws.below(4) {
            let other = draws.below(valid.len());
            mutate(&mut datagram, &valid[other], &mut draws);
        }
        let scope = AllocTag::Tools.scope();
        let before = ALLOCATOR.stats(AllocTag::Tools);
        let parsed = parse(&datagram);
        let after = ALLOCATOR.stats(AllocTag::Tools);
        drop(scope);
        let allocations = after.total_allocations - before.total_allocations;
        let bytes = after.live_bytes.saturating_sub(before.live_bytes);
        assert!(
            allocations <= cap.allocations && bytes <= cap.bytes,
            "{allocations} allocations and {bytes} bytes held for {datagram:02x?}"
        );
        if parsed.is_ok() {
            accepted += 1;
            holds(&datagram);
        }
    }
    accepted
}

fn transport_datagrams(seed: u64) -> Vec<Vec<u8>> {
    let mut draws = Draws(SeededEntropy::new(seed));
    let (nonce, token) = (draws.word(), draws.word());
    let mut drawn = |len: usize| (0..len).map(|_| draws.word() as u8).collect::<Vec<u8>>();
    let handshake = drawn(Handshake::ENCODED_LEN).try_into().expect("as many as asked");
    let handshake = Handshake::from_bytes(&handshake);
    let (cookie, payload) = (drawn(COOKIE_BYTES), drawn(MAX_DATAGRAM_BYTES));
    let credential = drawn(MAX_CREDENTIAL_BYTES);
    let mut packets = vec![
        UdpPacket::Hello { nonce },
        UdpPacket::Cookie { nonce, cookie: &cookie },
        UdpPacket::Accept { nonce, token },
        UdpPacket::Refuse { nonce, refusal: UdpRefusal::Mismatch(handshake) },
        UdpPacket::Refuse { nonce, refusal: UdpRefusal::Full },
        UdpPacket::Refuse { nonce, refusal: UdpRefusal::AddressFull },
        UdpPacket::Close { token },
    ];
    for len in [0, 16, MAX_CREDENTIAL_BYTES] {
        let credential = &credential[..len];
        packets.push(UdpPacket::Connect { nonce, cookie: &cookie, handshake, credential });
    }
    for len in [1, 100, MAX_DATAGRAM_BYTES] {
        packets.push(UdpPacket::Data { token, payload: &payload[..len] });
    }
    let encoded = |packet: &UdpPacket<'_>| {
        let mut bytes = Vec::new();
        packet.encode(&mut bytes).expect("a valid packet");
        bytes
    };
    packets.iter().map(encoded).collect()
}

/// The transport's datagrams: none allocates, one that is refused among them; what one
/// borrows lies within it, up to its end, and within the bound its field has; and it has one
/// byte form.
#[test]
fn no_datagram_breaks_the_transports_parser() {
    let nothing = Cap { allocations: 0, bytes: 0 };
    let parse = |bytes: &[u8]| UdpPacket::parse(bytes).map(|_| ());
    let accepted = attack(41, &transport_datagrams(40), nothing, parse, |bytes| {
        let scope = AllocTag::Tools.scope();
        let before = ALLOCATOR.stats(AllocTag::Tools).total_allocations;
        let packet = UdpPacket::parse(bytes).expect("it parsed before");
        let allocations = ALLOCATOR.stats(AllocTag::Tools).total_allocations - before;
        drop(scope);
        assert_eq!(allocations, 0, "for {packet:?}");
        assert!(bytes.len() <= MAX_DATAGRAM_BYTES + TRANSPORT_HEADROOM_BYTES);
        // What `encode` would refuse it refuses through the parser, so the bounds are stated
        // here again.
        match packet {
            UdpPacket::Data { payload, .. } => {
                assert!((1..=MAX_DATAGRAM_BYTES).contains(&payload.len()), "{packet:?}");
            }
            UdpPacket::Connect { credential, .. } => {
                assert!(credential.len() <= MAX_CREDENTIAL_BYTES, "{packet:?}");
            }
            UdpPacket::Cookie { cookie, .. } => assert_eq!(cookie.len(), COOKIE_BYTES),
            _ => {}
        }
        if let UdpPacket::Data { payload: tail, .. }
        | UdpPacket::Connect { credential: tail, .. }
        | UdpPacket::Cookie { cookie: tail, .. } = packet
        {
            assert_eq!(tail.as_ptr_range().end, bytes.as_ptr_range().end);
            assert!(tail.len() < bytes.len());
        }
        let mut again = Vec::new();
        packet.encode(&mut again).expect("what parses encodes");
        assert_eq!(again, bytes, "one packet has one byte form");
    });
    // Neither all nor none, or the changes prove nothing.
    assert!((DATAGRAMS / 50..DATAGRAMS).contains(&accepted), "{accepted} of {DATAGRAMS}");
}
