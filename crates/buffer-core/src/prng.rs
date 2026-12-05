//! A small, seedable pseudo-random number generator.
//!
//! Randomness is an injected dependency like time: the core only draws numbers
//! from a [`Prng`] it is handed, so a seed reproduces a run exactly.

use core::ops::Range;

/// `SplitMix64`: tiny, fast, and statistically fine for jitter and simulation.
#[derive(Clone, Debug)]
pub struct Prng {
    state: u64,
}

impl Prng {
    /// Creates a generator from a seed. Every seed, including zero, is valid.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `range`. The range must not be empty.
    pub fn range(&mut self, range: Range<u64>) -> u64 {
        assert!(range.start < range.end, "empty range {range:?}");
        let span = range.end - range.start;
        range.start + self.next_u64() % span
    }

    /// An index into a collection of `len` items. `len` must be positive.
    pub fn index(&mut self, len: usize) -> usize {
        assert!(len > 0, "cannot pick from an empty collection");
        let len_u64 = u64::try_from(len).unwrap_or(u64::MAX);
        usize::try_from(self.range(0..len_u64)).unwrap_or(0)
    }

    /// True with probability `percent / 100`.
    pub fn chance(&mut self, percent: u64) -> bool {
        assert!(percent <= 100, "percent out of range: {percent}");
        self.range(0..100) < percent
    }

    /// A uniformly chosen element of a non-empty slice.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let index = self.index(items.len());
        &items[index]
    }
}
