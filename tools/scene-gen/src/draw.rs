//! Keyed draws (`README.md`, "Determinism"): each a pure function of the seed, a stream's
//! name, an element's index and the draw's number, so a parameter moves only the streams it
//! names and no draw depends on which were made before it.

use lactose_core::xxh64;
use lactose_math::Scalar;

/// The longest stream name a key holds.
const STREAM_MAX: usize = 32;

/// The draw `number` of element `index` of `stream` under `seed`: the xxh64, with `seed` as
/// its seed, of the index as a little-endian `u64`, the number as a little-endian `u32` and
/// the stream's name's bytes.
pub(crate) fn bits(seed: u64, stream: &str, index: u64, number: u32) -> u64 {
    assert!(stream.len() <= STREAM_MAX, "a stream's name is at most {STREAM_MAX} bytes");
    let mut key = [0; 12 + STREAM_MAX];
    key[..8].copy_from_slice(&index.to_le_bytes());
    key[8..12].copy_from_slice(&number.to_le_bytes());
    key[12..12 + stream.len()].copy_from_slice(stream.as_bytes());
    xxh64(&key[..12 + stream.len()], seed)
}

/// [`bits`] as a value in `[0, 1)`: `Scalar::unit_from_bits`.
pub(crate) fn unit(seed: u64, stream: &str, index: u64, number: u32) -> Scalar {
    Scalar::unit_from_bits(bits(seed, stream, index, number))
}

/// [`bits`] as one of `count` choices, each equally likely: the draw's top bits, `bits *
/// count / 2^64`.
pub(crate) fn choice(seed: u64, stream: &str, index: u64, number: u32, count: u32) -> u32 {
    let wide = u128::from(bits(seed, stream, index, number)) * u128::from(count);
    u32::try_from(wide >> 64).expect("below `count`")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A draw is the xxh64 of the key's bytes in the order the README states, and each part
    /// of the key moves it.
    #[test]
    fn a_draw_is_the_hash_of_its_key() {
        let mut key = Vec::new();
        key.extend_from_slice(&7u64.to_le_bytes());
        key.extend_from_slice(&2u32.to_le_bytes());
        key.extend_from_slice(b"placement.yaw");
        assert_eq!(bits(99, "placement.yaw", 7, 2), xxh64(&key, 99));
        assert_ne!(bits(99, "placement.yaw", 7, 2), bits(99, "placement.yaw", 7, 3));
        assert_ne!(bits(99, "placement.yaw", 7, 2), bits(99, "placement.yaw", 8, 2));
        assert_ne!(bits(99, "placement.yaw", 7, 2), bits(98, "placement.yaw", 7, 2));
        assert_ne!(bits(99, "placement.yaw", 7, 2), bits(99, "placement.mesh", 7, 2));
    }

    /// No draw depends on the draws made before it: the same key gives the same bits in
    /// whichever order the keys are drawn.
    #[test]
    fn a_draw_depends_on_its_key_alone() {
        let keys: Vec<(u64, u32)> = (0..64).flat_map(|i| (0..3).map(move |n| (i, n))).collect();
        let forward: Vec<u64> = keys.iter().map(|&(i, n)| bits(5, "s", i, n)).collect();
        let backward: Vec<u64> = keys.iter().rev().map(|&(i, n)| bits(5, "s", i, n)).collect();
        assert!(forward.iter().eq(backward.iter().rev()));
    }

    #[test]
    fn a_choice_is_below_its_count_and_reaches_each() {
        let mut seen = [false; 4];
        for index in 0..256 {
            let choice = choice(1, "c", index, 0, 4);
            seen[usize::try_from(choice).unwrap()] = true;
        }
        assert_eq!(seen, [true; 4]);
        assert_eq!(choice(1, "c", 0, 0, 1), 0);
    }
}
