//! Splitmix64 PRNG and the shuffled motif deck.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::motifs::CARLSON_MOTIFS;

/// Base seed used by the reproducible media examples.
pub const MEDIA_SEED: u64 = 0x0A24_BEEF_CAFE_F00D;

/// Deterministic seed for a given output size, used by the media examples to
/// keep generated images reproducible: `MEDIA_SEED ^ (w << 32) ^ h`.
pub fn stable_seed(w: usize, h: usize) -> u64 {
    MEDIA_SEED ^ ((w as u64) << 32) ^ h as u64
}

/// Time-sourced entropy for seeding the PRNG: the current wall-clock time in
/// nanoseconds mixed with a process-wide counter so every call differs even
/// when the clock resolution is coarse (or two calls happen at the same
/// instant).
pub(crate) fn time_nonce() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    nanos ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// Splitmix64 PRNG. `Rng::new` mixes a time-based nonce into the seed, so
/// each seeding is time-sourced even when the caller's base seed is constant;
/// `Rng::from_seed` is the deterministic variant.
#[derive(Clone)]
pub(crate) struct Rng(u64);

impl Rng {
    /// Seed with `seed` mixed with a time-based nonce.
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed ^ time_nonce())
    }

    /// Deterministic PRNG from an explicit seed (no time entropy), for
    /// reproducible media generation and tests.
    pub(crate) fn from_seed(seed: u64) -> Self {
        Self(seed)
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub(crate) fn next_f64(&mut self) -> f64 {
        // [0, 1)
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }
}

/// Deals motif indices from shuffled decks, one deck for regular cells and
/// one for inverted cells. Each pass through a deck contains every allowed
/// motif exactly once, so a live tiling uses all allowed motifs before any of
/// them repeats.
pub(crate) struct MotifPicker {
    /// Motif indices allowed for each polarity (`[0]` = regular, `[1]` =
    /// inverted).
    allowed: [Vec<u8>; 2],
    deck: [Vec<u8>; 2],
    pos: [usize; 2],
}

impl MotifPicker {
    pub(crate) fn new(excluded: u16, excluded_inverse: u16) -> Self {
        let allowed_regular: Vec<u8> = (0..CARLSON_MOTIFS.len() as u8)
            .filter(|&i| excluded & (1u16 << i) == 0)
            .collect();
        let allowed_inverse: Vec<u8> = (0..CARLSON_MOTIFS.len() as u8)
            .filter(|&i| excluded_inverse & (1u16 << i) == 0)
            .collect();
        assert!(!allowed_regular.is_empty(), "all tile motifs were excluded");
        assert!(
            !allowed_inverse.is_empty(),
            "all inverted tile motifs were excluded"
        );
        Self {
            allowed: [allowed_regular, allowed_inverse],
            deck: [Vec::new(), Vec::new()],
            pos: [0, 0],
        }
    }

    fn polarity(invert: bool) -> usize {
        usize::from(invert)
    }

    /// A random allowed motif other than `current`, uniform over the allowed
    /// set (returns `current` unchanged if it is the only allowed motif).
    pub(crate) fn random_other(&self, rng: &mut Rng, current: u8, invert: bool) -> u8 {
        let choices: Vec<u8> = self.allowed[Self::polarity(invert)]
            .iter()
            .copied()
            .filter(|&m| m != current)
            .collect();
        if choices.is_empty() {
            return current;
        }
        choices[(rng.next_u64() as usize) % choices.len()]
    }

    pub(crate) fn next(&mut self, rng: &mut Rng, invert: bool) -> u8 {
        let p = Self::polarity(invert);
        if self.pos[p] >= self.deck[p].len() {
            self.deck[p] = self.allowed[p].clone();
            for i in (1..self.deck[p].len()).rev() {
                let j = (rng.next_u64() as usize) % (i + 1);
                self.deck[p].swap(i, j);
            }
            self.pos[p] = 0;
        }
        let motif = self.deck[p][self.pos[p]];
        self.pos[p] += 1;
        motif
    }
}
