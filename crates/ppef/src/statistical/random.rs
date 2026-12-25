//! Seeded pseudo-random number generator (xoshiro128**, state expanded from the seed by SplitMix32).
//!
//! The algorithm is part of the cross-language specification, so that every implementation draws the same resamples from the same seed.

use super::ecmascript;

/// A generator of unsigned 32-bit integers; as an iterator it never ends.
#[derive(Debug, Clone)]
pub struct Random {
    state: [u32; 4],
}

/// Create a generator. The seed is truncated and taken modulo 2^32; a non-finite seed counts as 0.
pub fn create_random(seed: f64) -> Random {
    let mut mixer = ecmascript::to_uint32(seed);
    let state = std::array::from_fn(|_| {
        mixer = mixer.wrapping_add(0x9e37_79b9);
        let mut z = mixer;
        z = (z ^ (z >> 16)).wrapping_mul(0x21f0_aaad);
        z = (z ^ (z >> 15)).wrapping_mul(0x735a_2d97);
        z ^ (z >> 15)
    });
    Random { state }
}

impl Random {
    /// The next integer in [0, 2^32).
    pub fn next_u32(&mut self) -> u32 {
        let [s0, s1, s2, s3] = &mut self.state;
        let result = s1.wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = *s1 << 9;
        *s2 ^= *s0;
        *s3 ^= *s1;
        *s1 ^= *s2;
        *s0 ^= *s3;
        *s2 ^= t;
        *s3 = s3.rotate_left(11);
        result
    }
}

impl Iterator for Random {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        Some(self.next_u32())
    }
}
