//! Deterministic PRNG and smooth 1D fractal noise for organic, non-repeating evolution.

/// Fast, high-quality deterministic PRNG (SplitMix64).
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// Create a new generator from an explicit seed.
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Derive a deterministic child generator for an independent layer or channel.
    pub fn derive(&self, salt: u64) -> Self {
        let mut mixed = self
            .state
            .wrapping_add(salt.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^= mixed >> 31;
        Self { state: mixed }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform float in `[0.0, 1.0)`.
    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 * (1.0 / (1u64 << 24) as f32)
    }

    /// Uniform bipolar float in `[-1.0, 1.0)`.
    #[inline]
    pub fn next_bipolar(&mut self) -> f32 {
        self.next_f32() * 2.0 - 1.0
    }

    /// Uniform float in `[min, max)`.
    #[inline]
    pub fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next_f32()
    }
}

/// Smooth 1D seeded value noise evaluated continuously at time `t`.
#[derive(Clone, Debug)]
pub struct Fbm1D {
    seed: u64,
    octaves: u32,
}

impl Fbm1D {
    pub fn new(seed: u64, octaves: u32) -> Self {
        Self {
            seed,
            octaves: octaves.max(1),
        }
    }

    #[inline]
    fn hash(seed: u64, i: i64) -> f32 {
        let mut z = seed.wrapping_add((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 40) as f32 * (1.0 / (1u64 << 24) as f32) * 2.0 - 1.0
    }

    #[inline]
    fn value_noise(&self, t: f64, octave_seed: u64) -> f32 {
        let i = t.floor() as i64;
        let f = (t - i as f64) as f32;
        let u = f * f * (3.0 - 2.0 * f);
        let a = Self::hash(octave_seed, i);
        let b = Self::hash(octave_seed, i + 1);
        a + (b - a) * u
    }

    /// Evaluate smooth fractal Brownian motion roughly in `[-1.0, 1.0]`.
    pub fn sample(&self, t: f64) -> f32 {
        let mut sum = 0.0_f32;
        let mut amp = 0.5_f32;
        let mut norm = 0.0_f32;
        let mut freq = 1.0_f64;
        for o in 0..self.octaves {
            let octave_seed = self
                .seed
                .wrapping_add((o as u64).wrapping_mul(0x517C_C1B7_2722_0A95));
            sum += amp * self.value_noise(t * freq, octave_seed);
            norm += amp;
            amp *= 0.5;
            freq *= 2.03; // Slightly incommensurate to avoid periodic patterns.
        }
        if norm > 0.0 {
            sum / norm
        } else {
            0.0
        }
    }

    /// Convenience mapping into `[0.0, 1.0]`.
    pub fn sample_01(&self, t: f64) -> f32 {
        (self.sample(t) * 0.5 + 0.5).clamp(0.0, 1.0)
    }
}
