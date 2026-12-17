//! Byte-level mutations, drawn from a seeded [`Prng`] so every input a run
//! tries can be reproduced from the seed.

use buffer_model::Prng;

/// Largest input the fuzzer builds; parsers see bodies up to this size.
pub const INPUT_BYTES_MAX: usize = 64 * 1024;
/// Most mutations stacked on one input.
const MUTATIONS_MAX: usize = 8;
/// Longest range one mutation copies, deletes, or inserts.
const RANGE_BYTES_MAX: usize = 512;
/// Bytes that change how parsers branch.
const INTERESTING: [u8; 12] =
    [0, 0x7f, 0x80, 0xff, b'<', b'>', b'/', b'"', b'&', b';', b'\n', b' '];

/// Mutates inputs, splicing in a target's dictionary of tokens.
#[derive(Debug)]
pub struct Mutator {
    rng: Prng,
    dictionary: &'static [&'static str],
}

impl Mutator {
    /// A mutator seeded with `seed` that splices from `dictionary`.
    #[must_use]
    pub fn new(seed: u64, dictionary: &'static [&'static str]) -> Self {
        assert!(!dictionary.is_empty(), "every target has a dictionary");
        Self { rng: Prng::new(seed), dictionary }
    }

    /// The generator, for choosing among corpus entries.
    pub fn rng(&mut self) -> &mut Prng {
        &mut self.rng
    }

    /// Applies one to `MUTATIONS_MAX` mutations to `input`; `other` is
    /// another corpus entry to splice from.
    pub fn mutate(&mut self, input: &mut Vec<u8>, other: &[u8]) {
        let count = 1 + self.rng.index(MUTATIONS_MAX);
        for _ in 0..count {
            match self.rng.index(8) {
                0 => self.flip_bit(input),
                1 => self.set_byte(input),
                2 => self.delete_range(input),
                3 => self.duplicate_range(input),
                4 => self.insert_token(input),
                5 => self.insert_random(input),
                6 => self.splice(input, other),
                _ => self.truncate(input),
            }
        }
        input.truncate(INPUT_BYTES_MAX);
        assert!(input.len() <= INPUT_BYTES_MAX);
    }

    fn flip_bit(&mut self, input: &mut [u8]) {
        if input.is_empty() {
            return;
        }
        let at = self.rng.index(input.len());
        input[at] ^= 1 << self.rng.index(8);
    }

    fn set_byte(&mut self, input: &mut [u8]) {
        if input.is_empty() {
            return;
        }
        let at = self.rng.index(input.len());
        input[at] = *self.rng.pick(&INTERESTING);
    }

    fn delete_range(&mut self, input: &mut Vec<u8>) {
        let (start, end) = self.range(input.len());
        input.drain(start..end);
    }

    fn duplicate_range(&mut self, input: &mut Vec<u8>) {
        let (start, end) = self.range(input.len());
        let copy = input[start..end].to_vec();
        let at = self.rng.index(input.len() + 1);
        input.splice(at..at, copy);
    }

    fn insert_token(&mut self, input: &mut Vec<u8>) {
        let token = self.rng.pick(self.dictionary).as_bytes();
        let at = self.rng.index(input.len() + 1);
        input.splice(at..at, token.iter().copied());
    }

    fn insert_random(&mut self, input: &mut Vec<u8>) {
        let count = 1 + self.rng.index(16);
        let at = self.rng.index(input.len() + 1);
        let bytes: Vec<u8> = (0..count).map(|_| self.rng.next_u64().to_le_bytes()[0]).collect();
        input.splice(at..at, bytes);
    }

    /// Replaces the tail of `input` with a tail of `other`.
    fn splice(&mut self, input: &mut Vec<u8>, other: &[u8]) {
        let keep = self.rng.index(input.len() + 1);
        let from = self.rng.index(other.len() + 1);
        input.truncate(keep);
        input.extend_from_slice(&other[from..]);
    }

    fn truncate(&mut self, input: &mut Vec<u8>) {
        let keep = self.rng.index(input.len() + 1);
        input.truncate(keep);
    }

    /// A random range of at most [`RANGE_BYTES_MAX`] bytes within `len`.
    fn range(&mut self, len: usize) -> (usize, usize) {
        if len == 0 {
            return (0, 0);
        }
        let start = self.rng.index(len);
        let end = start + 1 + self.rng.index((len - start).min(RANGE_BYTES_MAX));
        assert!(end <= len);
        (start, end)
    }
}
