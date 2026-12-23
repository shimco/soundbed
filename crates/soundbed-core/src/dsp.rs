//! Lightweight, denormal-safe DSP building blocks (zero heap allocations in audio loops).

use std::f32::consts::{FRAC_PI_2, PI};

/// Flush subnormal floats to zero to avoid CPU spikes on silent tails.
#[inline]
pub fn flush_denormal(x: f32) -> f32 {
    if x.abs() < 1.0e-20 {
        0.0
    } else {
        x
    }
}

/// Convert decibels to linear gain.
#[inline]
pub fn db_to_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

/// Convert linear gain to decibels, clamping silence at -120 dB.
#[inline]
pub fn gain_to_db(gain: f32) -> f32 {
    if gain <= 1.0e-6 {
        -120.0
    } else {
        20.0 * gain.log10()
    }
}

/// Equal-power stereo panning for `pan` in `[-1.0, 1.0]`.
#[inline]
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let angle = (pan.clamp(-1.0, 1.0) * 0.5 + 0.5) * FRAC_PI_2;
    (angle.cos(), angle.sin())
}

/// Soft saturation limiter to protect output from rare stacked transient spikes.
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    x.tanh()
}

/// Paul Kellet's refined pink noise filter (-3 dB/octave).
#[derive(Clone, Debug, Default)]
pub struct PinkNoise {
    b0: f32,
    b1: f32,
    b2: f32,
    b3: f32,
    b4: f32,
    b5: f32,
    b6: f32,
}

impl PinkNoise {
    #[inline]
    pub fn process(&mut self, white: f32) -> f32 {
        self.b0 = flush_denormal(0.99886 * self.b0 + white * 0.0555179);
        self.b1 = flush_denormal(0.99332 * self.b1 + white * 0.0750759);
        self.b2 = flush_denormal(0.96900 * self.b2 + white * 0.153_852);
        self.b3 = flush_denormal(0.86650 * self.b3 + white * 0.3104856);
        self.b4 = flush_denormal(0.55000 * self.b4 + white * 0.5329522);
        self.b5 = flush_denormal(-0.7616 * self.b5 - white * 0.0168980);
        let out =
            self.b0 + self.b1 + self.b2 + self.b3 + self.b4 + self.b5 + self.b6 + white * 0.5362;
        self.b6 = white * 0.115926;
        out * 0.11
    }
}

/// Leaky-integrator brown noise (-6 dB/octave) with gentle DC control.
#[derive(Clone, Debug, Default)]
pub struct BrownNoise {
    state: f32,
}

impl BrownNoise {
    #[inline]
    pub fn process(&mut self, white: f32) -> f32 {
        self.state = flush_denormal((self.state + 0.02 * white) / 1.02);
        self.state * 3.5
    }
}

/// One-pole low-pass filter.
#[derive(Clone, Debug)]
pub struct OnePoleLp {
    a: f32,
    z: f32,
}

impl OnePoleLp {
    pub fn new(sample_rate: f32, cutoff_hz: f32) -> Self {
        let mut s = Self { a: 0.0, z: 0.0 };
        s.set_cutoff(sample_rate, cutoff_hz);
        s
    }

    #[inline]
    pub fn set_cutoff(&mut self, sample_rate: f32, cutoff_hz: f32) {
        let fc = cutoff_hz.clamp(10.0, sample_rate * 0.45);
        self.a = (-2.0 * PI * fc / sample_rate).exp();
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.z = flush_denormal((1.0 - self.a) * x + self.a * self.z);
        self.z
    }
}

/// One-pole high-pass filter.
#[derive(Clone, Debug)]
pub struct OnePoleHp {
    lp: OnePoleLp,
}

impl OnePoleHp {
    pub fn new(sample_rate: f32, cutoff_hz: f32) -> Self {
        Self {
            lp: OnePoleLp::new(sample_rate, cutoff_hz),
        }
    }

    #[inline]
    pub fn set_cutoff(&mut self, sample_rate: f32, cutoff_hz: f32) {
        self.lp.set_cutoff(sample_rate, cutoff_hz);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        x - self.lp.process(x)
    }
}

/// Zero-delay-feedback (TPT) state variable filter outputting LP, BP, and HP simultaneously.
#[derive(Clone, Debug)]
pub struct Svf {
    ic1eq: f32,
    ic2eq: f32,
    g: f32,
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
}

impl Svf {
    pub fn new(sample_rate: f32, cutoff_hz: f32, q: f32) -> Self {
        let mut s = Self {
            ic1eq: 0.0,
            ic2eq: 0.0,
            g: 0.0,
            k: 0.0,
            a1: 0.0,
            a2: 0.0,
            a3: 0.0,
        };
        s.set_params(sample_rate, cutoff_hz, q);
        s
    }

    #[inline]
    pub fn set_params(&mut self, sample_rate: f32, cutoff_hz: f32, q: f32) {
        let fc = cutoff_hz.clamp(20.0, sample_rate * 0.45);
        let q = q.clamp(0.3, 24.0);
        self.g = (PI * fc / sample_rate).tan();
        self.k = 1.0 / q;
        self.a1 = 1.0 / (1.0 + self.g * (self.g + self.k));
        self.a2 = self.g * self.a1;
        self.a3 = self.g * self.a2;
    }

    /// Returns `(lowpass, bandpass, highpass)`.
    #[inline]
    pub fn process(&mut self, x: f32) -> (f32, f32, f32) {
        let v3 = x - self.ic2eq;
        let v1 = self.a1 * self.ic1eq + self.a2 * v3;
        let v2 = self.ic2eq + self.a2 * self.ic1eq + self.a3 * v3;
        self.ic1eq = flush_denormal(2.0 * v1 - self.ic1eq);
        self.ic2eq = flush_denormal(2.0 * v2 - self.ic2eq);
        let hp = x - self.k * v1 - v2;
        (v2, v1, hp)
    }
}

/// Mix two uncorrelated noise samples to achieve target L/R correlation (~0.35 feels wide yet mono-safe).
#[inline]
pub fn correlate_stereo(n_l: f32, n_r: f32, width: f32) -> (f32, f32) {
    // width = 0.0 -> pure mono; width = 1.0 -> ~35% correlated stereo.
    let w = width.clamp(0.0, 1.0);
    let mid = 0.5 * (n_l + n_r);
    let corr_mix = 0.35 + (1.0 - w) * 0.65;
    let out_l = mid * corr_mix + n_l * (1.0 - corr_mix);
    let out_r = mid * corr_mix + n_r * (1.0 - corr_mix);
    (out_l, out_r)
}

/// Lightweight, damped stereo room reverb (fixed early reflections + 2 combs + 1 allpass/ch).
///
/// Designed purely for subtle "captured in a real space" cohesion; set `room = 0.0`
/// to bypass cleanly when sending into an external reverb.
#[derive(Clone, Debug)]
struct DampedComb {
    buf: Vec<f32>,
    pos: usize,
    filter_store: f32,
    feedback: f32,
    damp: f32,
}

impl DampedComb {
    fn new(len: usize, feedback: f32, damp: f32) -> Self {
        Self {
            buf: vec![0.0; len.max(8)],
            pos: 0,
            filter_store: 0.0,
            feedback,
            damp,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let out = self.buf[self.pos];
        self.filter_store = flush_denormal(out * (1.0 - self.damp) + self.filter_store * self.damp);
        self.buf[self.pos] = flush_denormal(input + self.filter_store * self.feedback);
        self.pos = (self.pos + 1) % self.buf.len();
        out
    }
}

#[derive(Clone, Debug)]
struct Allpass {
    buf: Vec<f32>,
    pos: usize,
    gain: f32,
}

impl Allpass {
    fn new(len: usize, gain: f32) -> Self {
        Self {
            buf: vec![0.0; len.max(4)],
            pos: 0,
            gain,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let buf_out = self.buf[self.pos];
        let out = buf_out - input;
        self.buf[self.pos] = flush_denormal(input + buf_out * self.gain);
        self.pos = (self.pos + 1) % self.buf.len();
        out
    }
}

#[derive(Clone, Debug)]
pub struct RoomSpace {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    pos: usize,
    taps_l: [(usize, f32); 4],
    taps_r: [(usize, f32); 4],
    comb_l1: DampedComb,
    comb_l2: DampedComb,
    comb_r1: DampedComb,
    comb_r2: DampedComb,
    ap_l: Allpass,
    ap_r: Allpass,
}

impl RoomSpace {
    pub fn new(sample_rate: f32) -> Self {
        let ms = |m: f32| ((m * 0.001 * sample_rate).round() as usize).max(1);
        let max_len = ms(60.0) + 1;
        Self {
            buf_l: vec![0.0; max_len],
            buf_r: vec![0.0; max_len],
            pos: 0,
            taps_l: [
                (ms(7.3), 0.34),
                (ms(17.9), 0.22),
                (ms(31.1), 0.14),
                (ms(47.3), 0.09),
            ],
            taps_r: [
                (ms(11.7), 0.33),
                (ms(22.3), 0.21),
                (ms(35.9), 0.13),
                (ms(53.1), 0.09),
            ],
            // Mutually prime-ish lengths for smooth, non-metallic room decay.
            comb_l1: DampedComb::new(ms(29.7), 0.72, 0.42),
            comb_l2: DampedComb::new(ms(37.1), 0.70, 0.45),
            comb_r1: DampedComb::new(ms(31.3), 0.72, 0.42),
            comb_r2: DampedComb::new(ms(40.9), 0.70, 0.45),
            ap_l: Allpass::new(ms(5.1), 0.5),
            ap_r: Allpass::new(ms(6.7), 0.5),
        }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32, amount: f32) -> (f32, f32) {
        let len = self.buf_l.len();
        self.buf_l[self.pos] = l;
        self.buf_r[self.pos] = r;

        let mut er_l = 0.0_f32;
        let mut er_r = 0.0_f32;
        for (i, &(d, g)) in self.taps_l.iter().enumerate() {
            let idx = (self.pos + len - d) % len;
            let src = if i % 2 == 0 {
                self.buf_l[idx]
            } else {
                self.buf_r[idx]
            };
            er_l += src * g;
        }
        for (i, &(d, g)) in self.taps_r.iter().enumerate() {
            let idx = (self.pos + len - d) % len;
            let src = if i % 2 == 0 {
                self.buf_r[idx]
            } else {
                self.buf_l[idx]
            };
            er_r += src * g;
        }
        self.pos = (self.pos + 1) % len;

        // Gentle diffuse tail fed from a lightly cross-mixed input.
        let tail_in_l = l * 0.55 + r * 0.25 + er_l * 0.2;
        let tail_in_r = r * 0.55 + l * 0.25 + er_r * 0.2;
        let tail_l = self
            .ap_l
            .process(0.5 * (self.comb_l1.process(tail_in_l) + self.comb_l2.process(tail_in_l)));
        let tail_r = self
            .ap_r
            .process(0.5 * (self.comb_r1.process(tail_in_r) + self.comb_r2.process(tail_in_r)));

        let wet_l = er_l * 0.45 + tail_l * 0.35;
        let wet_r = er_r * 0.45 + tail_r * 0.35;
        let a = amount.clamp(0.0, 1.0) * 0.65;
        (l + wet_l * a, r + wet_r * a)
    }
}
