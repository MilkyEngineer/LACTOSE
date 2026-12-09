//! A pool's ranges (`README.md`, "Pools and tables"): the lowest range that fits, first
//! fit, and a range freed whole. Nothing grows.

use crate::scene::PoolUse;

/// The free ranges of a pool, and its counts.
#[derive(Clone, Debug)]
pub(crate) struct Ranges {
    /// The free ranges, `(first, length)`, ascending, none empty and none touching the
    /// next: a freed range is merged with its neighbours, so the list is a function of
    /// the units taken alone.
    free: Vec<(u64, u64)>,
    /// The counts [`crate::Renderer::memory`] reports.
    counts: PoolUse,
}

impl Ranges {
    /// An empty pool of `capacity` units.
    pub(crate) fn new(capacity: u64) -> Self {
        let free = if capacity == 0 { Vec::new() } else { vec![(0, capacity)] };
        Self { free, counts: PoolUse { capacity, ..PoolUse::default() } }
    }

    /// The first unit of the lowest free range of `length` units or more, now taken, or
    /// `None` where no free range is that long. A length of zero takes nothing and is at
    /// zero.
    pub(crate) fn take(&mut self, length: u64) -> Option<u64> {
        if length == 0 {
            return Some(0);
        }
        let at = self.free.iter().position(|&(_, free)| free >= length)?;
        let (first, free) = self.free[at];
        if free == length {
            self.free.remove(at);
        } else {
            self.free[at] = (first + length, free - length);
        }
        take(&mut self.counts, length);
        Some(first)
    }

    /// Gives back `length` units from `first`, which a [`take`](Self::take) of that length
    /// returned.
    pub(crate) fn free(&mut self, first: u64, length: u64) {
        if length == 0 {
            return;
        }
        let at = self.free.partition_point(|&(start, _)| start < first);
        let joins_before = at > 0 && {
            let (start, free) = self.free[at - 1];
            start + free == first
        };
        let joins_after = self.free.get(at).is_some_and(|&(start, _)| first + length == start);
        match (joins_before, joins_after) {
            (true, true) => {
                let (_, after) = self.free.remove(at);
                self.free[at - 1].1 += length + after;
            }
            (true, false) => self.free[at - 1].1 += length,
            (false, true) => {
                let (start, after) = &mut self.free[at];
                *start = first;
                *after += length;
            }
            (false, false) => self.free.insert(at, (first, length)),
        }
        self.counts.used -= length;
    }

    /// The pool's counts.
    pub(crate) const fn counts(&self) -> PoolUse {
        self.counts
    }

    /// The pool's counts, for a caller that undoes takes and keeps the peak it had.
    pub(crate) fn counts_mut(&mut self) -> &mut PoolUse {
        &mut self.counts
    }

    /// The free ranges, ascending: how the pool is fragmented.
    #[cfg(test)]
    pub(crate) fn free_ranges(&self) -> &[(u64, u64)] {
        &self.free
    }
}

/// Counts `length` units taken of `counts`, its peak with them.
pub(crate) fn take(counts: &mut PoolUse, length: u64) {
    counts.used += length;
    counts.peak = counts.peak.max(counts.used);
}

#[cfg(all(test, not(feature = "loom")))]
mod tests {
    use super::*;

    #[test]
    fn the_lowest_range_that_fits_is_taken_and_a_freed_range_merges_with_its_neighbours() {
        let mut pool = Ranges::new(10);
        assert_eq!([pool.take(3), pool.take(3), pool.take(3)], [Some(0), Some(3), Some(6)]);
        assert_eq!(pool.take(2), None, "one unit is left");
        pool.free(0, 3);
        pool.free(6, 3);
        // The lowest that fits, not the best: four units at 6 would fit two exactly.
        assert_eq!(pool.take(1), Some(0));
        assert_eq!(pool.free_ranges(), [(1, 2), (6, 4)]);
        pool.free(3, 3);
        pool.free(0, 1);
        assert_eq!(pool.free_ranges(), [(0, 10)], "every free range merged");
        let counts = pool.counts();
        assert_eq!((counts.capacity, counts.used, counts.peak), (10, 0, 9));
    }

    #[test]
    fn a_pool_of_no_capacity_takes_only_nothing() {
        let mut pool = Ranges::new(0);
        assert_eq!(pool.take(0), Some(0));
        assert_eq!(pool.take(1), None);
    }
}
