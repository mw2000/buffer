//! A stable hash for identities that must survive app upgrades.
//!
//! `std`'s hasher is not guaranteed to be stable across Rust releases, and
//! entry ids derived from it would change under users' feet. FNV-1a is.

/// 64-bit FNV-1a.
#[derive(Clone, Copy, Debug)]
pub struct Fnv1a;

impl Fnv1a {
    /// Hashes a sequence of byte strings, with a separator between parts so
    /// that `["ab", "c"]` and `["a", "bc"]` hash differently.
    #[must_use]
    pub fn hash(parts: &[&[u8]]) -> u64 {
        const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0000_0100_0000_01B3;
        const SEPARATOR: u8 = 0xFF;

        let mut hash = OFFSET_BASIS;
        for part in parts {
            for byte in part.iter().chain(core::iter::once(&SEPARATOR)) {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(PRIME);
            }
        }
        hash
    }
}
