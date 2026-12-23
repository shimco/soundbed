//! Physically inspired stochastic ambient & lo-fi sound bed generators.

use crate::dsp::{
    correlate_stereo, flush_denormal, pan_gains, BrownNoise, OnePoleHp, OnePoleLp, PinkNoise, Svf,
};
use crate::preset::{LayerConfig, RainSurface, VinylRpm};
use crate::rng::{Fbm1D, Rng};
use std::f32::consts::TAU;

const MAX_GRAINS: usize = 24;

#[derive(Clone, Debug, Default)]
struct ImpactGrain {
    active: bool,
    age: u32,
    attack_samples: u32,
    /// Optional damped tonal/bubble component (0.0 for pure filtered-noise snap).
    tone_mix: f32,
    phase: f32,
    freq_inc: f32,
    pitch_mult: f32,
    /// Bandpass state for short organic noise burst.
    bp_y1: f32,
    bp_y2: f32,
    bp_a1: f32,
    bp_a2: f32,
    bp_gain: f32,
    env: f32,
    decay: f32,
    gain_l: f32,
    gain_r: f32,
}

impl ImpactGrain {
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn trigger(
        &mut self,
        sr: f32,
        freq_hz: f32,
        q: f32,
        attack_ms: f32,
        decay_ms: f32,
        amp: f32,
        pan: f32,
        tone_mix: f32,
        pitch_mult: f32,
    ) {
        self.active = true;
        self.age = 0;
        self.attack_samples = ((attack_ms * 0.001 * sr).round() as u32).max(2);
        self.tone_mix = tone_mix.clamp(0.0, 1.0);
        self.phase = 0.0;
        self.freq_inc = freq_hz / sr;
        self.pitch_mult = pitch_mult;

        // 2-pole resonator (bandpass) driven by white noise for realistic wood/water micro-impacts.
        let w = (TAU * freq_hz.clamp(80.0, sr * 0.42)) / sr;
        let r = (-(w / (2.0 * q.clamp(0.7, 16.0)))).exp();
        self.bp_a1 = 2.0 * r * w.cos();
        self.bp_a2 = -(r * r);
        self.bp_gain = 1.0 - r;
        self.bp_y1 = 0.0;
        self.bp_y2 = 0.0;

        self.env = amp;
        self.decay = (-1.0 / ((decay_ms * 0.001 * sr).max(6.0))).exp();
        let (gl, gr) = pan_gains(pan);
        self.gain_l = gl;
        self.gain_r = gr;
    }

    #[inline]
    fn process(&mut self, noise: f32) -> (f32, f32) {
        if !self.active {
            return (0.0, 0.0);
        }
        // Smooth linear attack eliminates hard step clicks on grain onset.
        let atk = if self.age < self.attack_samples {
            self.age as f32 / self.attack_samples as f32
        } else {
            1.0
        };
        self.age = self.age.wrapping_add(1);

        // Resonant filtered noise burst (organic wood snap / raindrop splash).
        let bp = flush_denormal(
            self.bp_gain * noise + self.bp_a1 * self.bp_y1 + self.bp_a2 * self.bp_y2,
        );
        self.bp_y2 = self.bp_y1;
        self.bp_y1 = bp;

        // Optional gentle bubble/droplet tone mixed underneath.
        let mut s = bp * (1.0 - self.tone_mix);
        if self.tone_mix > 0.001 {
            let tone = (self.phase * TAU).sin();
            self.phase += self.freq_inc;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }
            self.freq_inc *= self.pitch_mult;
            s += tone * self.tone_mix;
        }

        let out = s * self.env * atk;
        self.env = flush_denormal(self.env * self.decay);
        if self.age >= self.attack_samples && self.env < 1.0e-5 {
            self.active = false;
        }
        (out * self.gain_l, out * self.gain_r)
    }
}

pub enum Layer {
    Rain(RainLayer),
    Vinyl(VinylLayer),
    Fireplace(FireplaceLayer),
    Tape(TapeLayer),
    Wind(WindLayer),
    Ocean(OceanLayer),
    Binaural(BinauralLayer),
}

impl Layer {
    pub fn from_config(config: &LayerConfig, sr: f32, seed: u64) -> Self {
        match *config {
            LayerConfig::Rain {
                level,
                intensity,
                density,
                surface,
                swell,
            } => Layer::Rain(RainLayer::new(
                sr, seed, level, intensity, density, surface, swell,
            )),
            LayerConfig::Vinyl {
                level,
                hiss,
                crackle,
                pops,
                rumble,
                rpm,
            } => Layer::Vinyl(VinylLayer::new(
                sr, seed, level, hiss, crackle, pops, rumble, rpm,
            )),
            LayerConfig::Fireplace {
                level,
                rumble,
                flames,
                crackle,
            } => Layer::Fireplace(FireplaceLayer::new(
                sr, seed, level, rumble, flames, crackle,
            )),
            LayerConfig::Tape {
                level,
                hiss,
                hum_hz,
                hum_level,
                warmth,
                flutter,
            } => Layer::Tape(TapeLayer::new(
                sr, seed, level, hiss, hum_hz, hum_level, warmth, flutter,
            )),
            LayerConfig::Wind {
                level,
                speed,
                gusts,
                whistle,
            } => Layer::Wind(WindLayer::new(sr, seed, level, speed, gusts, whistle)),
            LayerConfig::Ocean {
                level,
                wave_period_sec,
                foam,
                depth,
            } => Layer::Ocean(OceanLayer::new(
                sr,
                seed,
                level,
                wave_period_sec,
                foam,
                depth,
            )),
            LayerConfig::Binaural {
                level,
                carrier_hz,
                beat_hz,
                beat_end_hz,
                warmth,
                drift,
                sway,
            } => Layer::Binaural(BinauralLayer::new(
                sr,
                seed,
                level,
                carrier_hz,
                beat_hz,
                beat_end_hz,
                warmth,
                drift,
                sway,
            )),
        }
    }

    #[inline]
    pub fn process(&mut self, t: f64, width: f32, progress: f32) -> (f32, f32) {
        match self {
            Layer::Rain(l) => l.process(t, width),
            Layer::Vinyl(l) => l.process(t, width),
            Layer::Fireplace(l) => l.process(t, width),
            Layer::Tape(l) => l.process(t, width),
            Layer::Wind(l) => l.process(t, width),
            Layer::Ocean(l) => l.process(t, width),
            Layer::Binaural(l) => l.process(t, progress),
        }
    }
}

/// Multi-band rain wash + Poisson-triggered surface-mode droplets + slow FBM swells.
pub struct RainLayer {
    sr: f32,
    rng: Rng,
    swell_fbm: Fbm1D,
    pink_l: PinkNoise,
    pink_r: PinkNoise,
    wash_hp_l: OnePoleHp,
    wash_hp_r: OnePoleHp,
    wash_lp_l: OnePoleLp,
    wash_lp_r: OnePoleLp,
    grains: [ImpactGrain; MAX_GRAINS],
    level: f32,
    intensity: f32,
    density: f32,
    surface: RainSurface,
    swell: f32,
}

impl RainLayer {
    pub fn set_params(
        &mut self,
        level: f32,
        intensity: f32,
        density: f32,
        swell: f32,
        surface: RainSurface,
    ) {
        self.level = level.clamp(0.0, 1.5);
        self.intensity = intensity.clamp(0.0, 1.0);
        self.density = density.clamp(0.0, 1.0);
        self.swell = swell.clamp(0.0, 1.0);
        if self.surface != surface {
            self.surface = surface;
            let wash_lp = match surface {
                RainSurface::Glass => 4600.0,
                RainSurface::Leaves => 5800.0,
                RainSurface::Tin => 6800.0,
                RainSurface::Concrete => 3400.0,
            };
            self.wash_lp_l.set_cutoff(self.sr, wash_lp);
            self.wash_lp_r.set_cutoff(self.sr, wash_lp);
        }
    }

    pub fn new(
        sr: f32,
        seed: u64,
        level: f32,
        intensity: f32,
        density: f32,
        surface: RainSurface,
        swell: f32,
    ) -> Self {
        let wash_lp = match surface {
            RainSurface::Glass => 4600.0,
            RainSurface::Leaves => 5800.0,
            RainSurface::Tin => 6800.0,
            RainSurface::Concrete => 3400.0,
        };
        Self {
            sr,
            rng: Rng::new(seed),
            swell_fbm: Fbm1D::new(seed ^ 0xA1B2_C3D4, 3),
            pink_l: PinkNoise::default(),
            pink_r: PinkNoise::default(),
            wash_hp_l: OnePoleHp::new(sr, 280.0),
            wash_hp_r: OnePoleHp::new(sr, 280.0),
            wash_lp_l: OnePoleLp::new(sr, wash_lp),
            wash_lp_r: OnePoleLp::new(sr, wash_lp),
            grains: std::array::from_fn(|_| ImpactGrain::default()),
            level: level.clamp(0.0, 1.5),
            intensity: intensity.clamp(0.0, 1.0),
            density: density.clamp(0.0, 1.0),
            surface,
            swell: swell.clamp(0.0, 1.0),
        }
    }

    #[inline]
    pub fn process(&mut self, t: f64, width: f32) -> (f32, f32) {
        let mod_swell =
            1.0 - self.swell * 0.35 + self.swell * 0.35 * self.swell_fbm.sample_01(t * 0.08);
        let wl = self.wash_lp_l.process(
            self.wash_hp_l
                .process(self.pink_l.process(self.rng.next_bipolar())),
        );
        let wr = self.wash_lp_r.process(
            self.wash_hp_r
                .process(self.pink_r.process(self.rng.next_bipolar())),
        );
        let (mut l, mut r) = correlate_stereo(wl, wr, width);
        let wash_gain = (0.20 + 0.50 * self.intensity) * mod_swell;
        l *= wash_gain;
        r *= wash_gain;

        // Poisson-rate droplet splashes (filtered noise transients + faint bubble resonance).
        let drops_per_sec = (8.0 + 72.0 * self.density) * mod_swell;
        if self.rng.next_f32() < drops_per_sec / self.sr {
            if let Some(g) = self.grains.iter_mut().find(|g| !g.active) {
                let (freq, q, atk_ms, decay_ms, tone_mix, pitch_mult, amp_scale) =
                    match self.surface {
                        RainSurface::Glass => (
                            self.rng.range(1600.0, 5200.0),
                            self.rng.range(1.6, 3.2),
                            self.rng.range(0.4, 1.2),
                            self.rng.range(3.5, 11.0),
                            0.08,
                            1.0002,
                            0.18,
                        ),
                        RainSurface::Leaves => (
                            self.rng.range(900.0, 3400.0),
                            self.rng.range(1.2, 2.4),
                            self.rng.range(0.5, 1.6),
                            self.rng.range(5.0, 14.0),
                            0.04,
                            0.9997,
                            0.16,
                        ),
                        RainSurface::Tin => (
                            self.rng.range(1800.0, 6200.0),
                            self.rng.range(2.8, 5.5),
                            self.rng.range(0.3, 0.9),
                            self.rng.range(8.0, 22.0),
                            0.16,
                            0.9999,
                            0.20,
                        ),
                        RainSurface::Concrete => (
                            self.rng.range(650.0, 2600.0),
                            self.rng.range(1.0, 2.2),
                            self.rng.range(0.4, 1.2),
                            self.rng.range(3.0, 9.0),
                            0.03,
                            0.9995,
                            0.15,
                        ),
                    };
                let amp = amp_scale * self.rng.range(0.25, 1.0) * (0.45 + 0.55 * self.intensity);
                let pan = self.rng.next_bipolar() * width;
                g.trigger(
                    self.sr, freq, q, atk_ms, decay_ms, amp, pan, tone_mix, pitch_mult,
                );
            }
        }

        for g in &mut self.grains {
            if g.active {
                let (gl, gr) = g.process(self.rng.next_bipolar());
                l += gl;
                r += gr;
            }
        }
        (l * self.level * 1.15, r * self.level * 1.15)
    }
}

/// Warm stylus hiss + turntable rumble + RPM-locked periodic dust ticks + random pops.
pub struct VinylLayer {
    sr: f32,
    rng: Rng,
    pink_l: PinkNoise,
    pink_r: PinkNoise,
    brown: BrownNoise,
    hiss_hp_l: OnePoleHp,
    hiss_hp_r: OnePoleHp,
    rumble_lp: OnePoleLp,
    pop_env: f32,
    pop_sign: f32,
    pop_pan: f32,
    pop_decay: f32,
    rev_phase: f64,
    rev_inc: f64,
    dust_angle: f64,
    dust_angle_2: f64,
    level: f32,
    hiss: f32,
    crackle: f32,
    pops: f32,
    rumble: f32,
}

impl VinylLayer {
    pub fn set_params(&mut self, level: f32, hiss: f32, crackle: f32, pops: f32, rumble: f32) {
        self.level = level.clamp(0.0, 1.5);
        self.hiss = hiss.clamp(0.0, 1.0);
        self.crackle = crackle.clamp(0.0, 1.0);
        self.pops = pops.clamp(0.0, 1.0);
        self.rumble = rumble.clamp(0.0, 1.0);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        sr: f32,
        seed: u64,
        level: f32,
        hiss: f32,
        crackle: f32,
        pops: f32,
        rumble: f32,
        rpm: VinylRpm,
    ) -> Self {
        let mut rng = Rng::new(seed);
        Self {
            sr,
            hiss_hp_l: OnePoleHp::new(sr, 700.0),
            hiss_hp_r: OnePoleHp::new(sr, 700.0),
            rumble_lp: OnePoleLp::new(sr, 65.0),
            pink_l: PinkNoise::default(),
            pink_r: PinkNoise::default(),
            brown: BrownNoise::default(),
            pop_env: 0.0,
            pop_sign: 1.0,
            pop_pan: 0.0,
            pop_decay: (-1.0 / (0.0012 * sr)).exp(),
            rev_phase: 0.0,
            rev_inc: rpm.revolutions_per_sec() / sr as f64,
            dust_angle: rng.range(0.05, 0.95) as f64,
            dust_angle_2: rng.range(0.05, 0.95) as f64,
            rng,
            level: level.clamp(0.0, 1.5),
            hiss: hiss.clamp(0.0, 1.0),
            crackle: crackle.clamp(0.0, 1.0),
            pops: pops.clamp(0.0, 1.0),
            rumble: rumble.clamp(0.0, 1.0),
        }
    }

    #[inline]
    pub fn process(&mut self, _t: f64, width: f32) -> (f32, f32) {
        let hl = self
            .hiss_hp_l
            .process(self.pink_l.process(self.rng.next_bipolar()));
        let hr = self
            .hiss_hp_r
            .process(self.pink_r.process(self.rng.next_bipolar()));
        let (mut l, mut r) = correlate_stereo(hl, hr, width);
        let hiss_gain = 0.16 * self.hiss;
        l *= hiss_gain;
        r *= hiss_gain;

        // Low turntable rumble (mono-centered for realism).
        let rumble = self
            .rumble_lp
            .process(self.brown.process(self.rng.next_bipolar()))
            * 0.24
            * self.rumble;
        l += rumble;
        r += rumble;

        // Fine surface dust crackle (subtle against the warm hiss floor).
        let crackle_rate = 18.0 * self.crackle;
        if self.rng.next_f32() < crackle_rate / self.sr {
            let amp = self.rng.range(0.015, 0.085) * self.crackle;
            let sign = if self.rng.next_f32() > 0.5 { 1.0 } else { -1.0 };
            let (gl, gr) = pan_gains(self.rng.next_bipolar() * width * 0.65);
            l += amp * sign * gl;
            r += amp * sign * gr;
        }

        // Periodic dust ticks locked to platter rotation (33.3 / 45 RPM).
        let prev = self.rev_phase;
        self.rev_phase = (self.rev_phase + self.rev_inc) % 1.0;
        let crossed_1 = prev < self.dust_angle && self.rev_phase >= self.dust_angle;
        let crossed_2 = prev < self.dust_angle_2 && self.rev_phase >= self.dust_angle_2;
        if (crossed_1 || crossed_2) && self.pops > 0.01 && self.rng.next_f32() < 0.85 {
            self.pop_env = self.rng.range(0.08, 0.20) * self.pops;
            self.pop_sign = if self.rng.next_f32() > 0.5 { 1.0 } else { -1.0 };
            self.pop_pan = if crossed_1 { -0.25 } else { 0.3 } * width;
        }

        // Occasional non-periodic pop.
        if self.rng.next_f32() < (0.8 * self.pops) / self.sr {
            self.pop_env = self.rng.range(0.10, 0.26) * self.pops;
            self.pop_sign = if self.rng.next_f32() > 0.5 { 1.0 } else { -1.0 };
            self.pop_pan = self.rng.next_bipolar() * width * 0.7;
        }

        if self.pop_env > 1.0e-5 {
            let pop = self.pop_env * self.pop_sign;
            let (gl, gr) = pan_gains(self.pop_pan);
            l += pop * gl;
            r += pop * gr;
            self.pop_env = flush_denormal(self.pop_env * self.pop_decay);
        }

        (l * self.level * 1.4, r * self.level * 1.4)
    }
}

/// Convective hearth rumble + soft lapping flames + organic woody snaps & embers.
pub struct FireplaceLayer {
    sr: f32,
    rng: Rng,
    lap_fbm: Fbm1D,
    brown_l: BrownNoise,
    brown_r: BrownNoise,
    pink_l: PinkNoise,
    pink_r: PinkNoise,
    rumble_lp_l: OnePoleLp,
    rumble_lp_r: OnePoleLp,
    flame_svf_l: Svf,
    flame_svf_r: Svf,
    grains: [ImpactGrain; MAX_GRAINS],
    level: f32,
    rumble: f32,
    flames: f32,
    crackle: f32,
}

impl FireplaceLayer {
    pub fn set_params(&mut self, level: f32, rumble: f32, flames: f32, crackle: f32) {
        self.level = level.clamp(0.0, 1.5);
        self.rumble = rumble.clamp(0.0, 1.0);
        self.flames = flames.clamp(0.0, 1.0);
        self.crackle = crackle.clamp(0.0, 1.0);
    }

    pub fn new(sr: f32, seed: u64, level: f32, rumble: f32, flames: f32, crackle: f32) -> Self {
        Self {
            sr,
            rng: Rng::new(seed),
            lap_fbm: Fbm1D::new(seed ^ 0xF1AE_9911, 3),
            brown_l: BrownNoise::default(),
            brown_r: BrownNoise::default(),
            pink_l: PinkNoise::default(),
            pink_r: PinkNoise::default(),
            rumble_lp_l: OnePoleLp::new(sr, 165.0),
            rumble_lp_r: OnePoleLp::new(sr, 165.0),
            flame_svf_l: Svf::new(sr, 380.0, 0.75),
            flame_svf_r: Svf::new(sr, 395.0, 0.75),
            grains: std::array::from_fn(|_| ImpactGrain::default()),
            level: level.clamp(0.0, 1.5),
            rumble: rumble.clamp(0.0, 1.0),
            flames: flames.clamp(0.0, 1.0),
            crackle: crackle.clamp(0.0, 1.0),
        }
    }

    #[inline]
    pub fn process(&mut self, t: f64, width: f32) -> (f32, f32) {
        let lap = 0.55 + 0.45 * self.lap_fbm.sample_01(t * 1.15);
        let bl = self
            .rumble_lp_l
            .process(self.brown_l.process(self.rng.next_bipolar()));
        let br = self
            .rumble_lp_r
            .process(self.brown_r.process(self.rng.next_bipolar()));
        let (rl, rr) = correlate_stereo(bl, br, width * 0.55);

        let cutoff = 210.0 + 340.0 * self.lap_fbm.sample_01(t * 0.65 + 13.7);
        self.flame_svf_l.set_params(self.sr, cutoff, 0.75);
        self.flame_svf_r.set_params(self.sr, cutoff * 1.06, 0.75);
        let (_, fl, _) = self
            .flame_svf_l
            .process(self.pink_l.process(self.rng.next_bipolar()));
        let (_, fr, _) = self
            .flame_svf_r
            .process(self.pink_r.process(self.rng.next_bipolar()));
        let (mut l, mut r) = correlate_stereo(fl, fr, width);
        l = l * 0.58 * self.flames * lap + rl * 0.48 * self.rumble;
        r = r * 0.58 * self.flames * lap + rr * 0.48 * self.rumble;

        // Organic wood snaps & crackling embers (pure filtered noise bursts, zero sine pings).
        let burst = 0.5 + 0.9 * self.lap_fbm.sample_01(t * 2.4 + 31.1);
        let fine_rate = (2.0 + 14.0 * self.crackle) * burst;
        if self.rng.next_f32() < fine_rate / self.sr {
            if let Some(g) = self.grains.iter_mut().find(|g| !g.active) {
                let is_big_snap = self.rng.next_f32() < 0.18;
                let (freq, q, atk_ms, decay_ms, amp) = if is_big_snap {
                    (
                        self.rng.range(950.0, 2600.0),
                        self.rng.range(1.4, 2.8),
                        self.rng.range(0.3, 0.8),
                        self.rng.range(2.5, 7.5),
                        self.rng.range(0.18, 0.38) * self.crackle,
                    )
                } else {
                    (
                        self.rng.range(1800.0, 5600.0),
                        self.rng.range(1.2, 2.5),
                        self.rng.range(0.2, 0.5),
                        self.rng.range(1.0, 3.2),
                        self.rng.range(0.06, 0.18) * self.crackle,
                    )
                };
                let pan = self.rng.next_bipolar() * width * 0.6;
                g.trigger(self.sr, freq, q, atk_ms, decay_ms, amp, pan, 0.0, 1.0);
            }
        }
        for g in &mut self.grains {
            if g.active {
                let (gl, gr) = g.process(self.rng.next_bipolar());
                l += gl;
                r += gr;
            }
        }
        (l * self.level * 1.25, r * self.level * 1.25)
    }
}

/// Warm analog tape hiss + optional faint 50/60 Hz hum + gentle room tone & drift.
pub struct TapeLayer {
    rng: Rng,
    drift_fbm: Fbm1D,
    pink_l: PinkNoise,
    pink_r: PinkNoise,
    lp_l: OnePoleLp,
    lp_r: OnePoleLp,
    hp_l: OnePoleHp,
    hp_r: OnePoleHp,
    hum_phase: f32,
    hum_inc: f32,
    level: f32,
    hiss: f32,
    hum_level: f32,
    flutter: f32,
}

impl TapeLayer {
    pub fn set_params(&mut self, level: f32, hiss: f32, hum_level: f32, flutter: f32) {
        self.level = level.clamp(0.0, 1.5);
        self.hiss = hiss.clamp(0.0, 1.0);
        self.hum_level = hum_level.clamp(0.0, 1.0);
        self.flutter = flutter.clamp(0.0, 1.0);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        sr: f32,
        seed: u64,
        level: f32,
        hiss: f32,
        hum_hz: f32,
        hum_level: f32,
        warmth: f32,
        flutter: f32,
    ) -> Self {
        let cutoff = 9500.0 - 6500.0 * warmth.clamp(0.0, 1.0);
        Self {
            rng: Rng::new(seed),
            drift_fbm: Fbm1D::new(seed ^ 0x7A7E_0011, 2),
            pink_l: PinkNoise::default(),
            pink_r: PinkNoise::default(),
            lp_l: OnePoleLp::new(sr, cutoff),
            lp_r: OnePoleLp::new(sr, cutoff),
            hp_l: OnePoleHp::new(sr, 95.0),
            hp_r: OnePoleHp::new(sr, 95.0),
            hum_phase: 0.0,
            hum_inc: hum_hz / sr,
            level: level.clamp(0.0, 1.5),
            hiss: hiss.clamp(0.0, 1.0),
            hum_level: hum_level.clamp(0.0, 1.0),
            flutter: flutter.clamp(0.0, 1.0),
        }
    }

    #[inline]
    pub fn process(&mut self, t: f64, width: f32) -> (f32, f32) {
        let drift = 1.0 + self.flutter * 0.25 * self.drift_fbm.sample(t * 2.1);
        let nl = self.lp_l.process(
            self.hp_l
                .process(self.pink_l.process(self.rng.next_bipolar())),
        );
        let nr = self.lp_r.process(
            self.hp_r
                .process(self.pink_r.process(self.rng.next_bipolar())),
        );
        let (mut l, mut r) = correlate_stereo(nl, nr, width);
        let g = 0.34 * self.hiss * drift;
        l *= g;
        r *= g;

        if self.hum_level > 0.001 {
            let hum = ((self.hum_phase * TAU).sin() + 0.3 * (self.hum_phase * TAU * 2.0).sin())
                * 0.06
                * self.hum_level;
            self.hum_phase += self.hum_inc;
            if self.hum_phase >= 1.0 {
                self.hum_phase -= 1.0;
            }
            l += hum;
            r += hum;
        }
        (l * self.level, r * self.level)
    }
}

/// Gusting wind turbulence via drifting resonant bandpass filters + optional whistle.
pub struct WindLayer {
    sr: f32,
    rng: Rng,
    gust_fbm_l: Fbm1D,
    gust_fbm_r: Fbm1D,
    pink_l: PinkNoise,
    pink_r: PinkNoise,
    bp_l: Svf,
    bp_r: Svf,
    whistle_svf: Svf,
    level: f32,
    speed: f32,
    gusts: f32,
    whistle: f32,
}

impl WindLayer {
    pub fn set_params(&mut self, level: f32, speed: f32, gusts: f32, whistle: f32) {
        self.level = level.clamp(0.0, 1.5);
        self.speed = speed.clamp(0.0, 1.0);
        self.gusts = gusts.clamp(0.0, 1.0);
        self.whistle = whistle.clamp(0.0, 1.0);
    }

    pub fn new(sr: f32, seed: u64, level: f32, speed: f32, gusts: f32, whistle: f32) -> Self {
        Self {
            sr,
            rng: Rng::new(seed),
            gust_fbm_l: Fbm1D::new(seed ^ 0x3311_2299, 4),
            gust_fbm_r: Fbm1D::new(seed ^ 0x7788_4455, 4),
            pink_l: PinkNoise::default(),
            pink_r: PinkNoise::default(),
            bp_l: Svf::new(sr, 280.0, 1.4),
            bp_r: Svf::new(sr, 310.0, 1.4),
            whistle_svf: Svf::new(sr, 760.0, 14.0),
            level: level.clamp(0.0, 1.5),
            speed: speed.clamp(0.0, 1.0),
            gusts: gusts.clamp(0.0, 1.0),
            whistle: whistle.clamp(0.0, 1.0),
        }
    }

    #[inline]
    pub fn process(&mut self, t: f64, width: f32) -> (f32, f32) {
        let rate = (0.08 + 0.25 * self.speed) as f64;
        let gl = self.gust_fbm_l.sample_01(t * rate);
        let gr = self.gust_fbm_r.sample_01(t * rate + 4.3);

        let base_fc = 140.0 + 360.0 * self.speed;
        self.bp_l
            .set_params(self.sr, base_fc + gl * 520.0 * self.gusts, 1.2 + gl * 1.1);
        self.bp_r.set_params(
            self.sr,
            base_fc * 1.05 + gr * 480.0 * self.gusts,
            1.2 + gr * 1.1,
        );

        let nl = self.pink_l.process(self.rng.next_bipolar());
        let nr = self.pink_r.process(self.rng.next_bipolar());
        let (_, bl, _) = self.bp_l.process(nl);
        let (_, br, _) = self.bp_r.process(nr);
        let (mut l, mut r) = correlate_stereo(
            bl * (0.45 + 0.75 * gl * self.gusts),
            br * (0.45 + 0.75 * gr * self.gusts),
            width,
        );

        if self.whistle > 0.005 {
            let wf = 540.0 + 420.0 * gl;
            self.whistle_svf.set_params(self.sr, wf, 18.0);
            let (_, w, _) = self.whistle_svf.process(nl);
            let wg = w * 0.22 * self.whistle * gl * gl;
            l += wg;
            r += wg * 0.85;
        }
        (l * self.level * 1.25, r * self.level * 1.25)
    }
}

/// Rolling ocean surf with incommensurate slow wave envelopes and receding foam hiss.
pub struct OceanLayer {
    sr: f32,
    rng: Rng,
    drift_fbm: Fbm1D,
    pink_l: PinkNoise,
    pink_r: PinkNoise,
    brown_l: BrownNoise,
    brown_r: BrownNoise,
    surf_lp_l: OnePoleLp,
    surf_lp_r: OnePoleLp,
    foam_hp_l: OnePoleHp,
    foam_hp_r: OnePoleHp,
    level: f32,
    wave_period_sec: f64,
    foam: f32,
    depth: f32,
}

impl OceanLayer {
    pub fn set_params(&mut self, level: f32, wave_period_sec: f32, foam: f32, depth: f32) {
        self.level = level.clamp(0.0, 1.5);
        self.wave_period_sec = (wave_period_sec as f64).max(2.0);
        self.foam = foam.clamp(0.0, 1.0);
        self.depth = depth.clamp(0.0, 1.0);
    }

    pub fn new(
        sr: f32,
        seed: u64,
        level: f32,
        wave_period_sec: f32,
        foam: f32,
        depth: f32,
    ) -> Self {
        Self {
            sr,
            rng: Rng::new(seed),
            drift_fbm: Fbm1D::new(seed ^ 0x0CEA_1234, 3),
            pink_l: PinkNoise::default(),
            pink_r: PinkNoise::default(),
            brown_l: BrownNoise::default(),
            brown_r: BrownNoise::default(),
            surf_lp_l: OnePoleLp::new(sr, 450.0),
            surf_lp_r: OnePoleLp::new(sr, 450.0),
            foam_hp_l: OnePoleHp::new(sr, 1200.0),
            foam_hp_r: OnePoleHp::new(sr, 1200.0),
            level: level.clamp(0.0, 1.5),
            wave_period_sec: (wave_period_sec as f64).max(2.0),
            foam: foam.clamp(0.0, 1.0),
            depth: depth.clamp(0.0, 1.0),
        }
    }

    #[inline]
    pub fn process(&mut self, t: f64, width: f32) -> (f32, f32) {
        // Combine two incommensurate cycles + FBM so waves never sound mechanical.
        let warp = self.drift_fbm.sample(t * 0.05) as f64 * 0.45;
        let phase_a = ((t / self.wave_period_sec + warp) * std::f64::consts::TAU).sin() as f32;
        let phase_b = ((t / (self.wave_period_sec * 1.618) + warp * 0.7) * std::f64::consts::TAU)
            .sin() as f32;
        let swell = ((phase_a * 0.65 + phase_b * 0.35) * 0.5 + 0.5).powf(1.8);
        let foam_env = ((phase_a - 0.15).max(0.0)).powf(1.3) * 0.9 + 0.12;

        let lp_cut = 190.0 + 1150.0 * swell * (1.0 - 0.35 * self.depth);
        self.surf_lp_l.set_cutoff(self.sr, lp_cut);
        self.surf_lp_r.set_cutoff(self.sr, lp_cut * 1.04);

        let wl = self.rng.next_bipolar();
        let wr = self.rng.next_bipolar();
        let deep_l = self.surf_lp_l.process(self.brown_l.process(wl));
        let deep_r = self.surf_lp_r.process(self.brown_r.process(wr));
        let foam_l = self.foam_hp_l.process(self.pink_l.process(wl));
        let foam_r = self.foam_hp_r.process(self.pink_r.process(wr));

        let (dl, dr) = correlate_stereo(deep_l, deep_r, width);
        let (fl, fr) = correlate_stereo(foam_l, foam_r, width);

        let deep_gain = (0.16 + 0.52 * swell) * (0.65 + 0.35 * self.depth);
        let foam_gain = 0.28 * self.foam * foam_env;
        (
            (dl * deep_gain + fl * foam_gain) * self.level * 1.15,
            (dr * deep_gain + fr * foam_gain) * self.level * 1.15,
        )
    }
}

/// Evolving binaural beat pad (warm singing-bowl tone, slow beat sweep, subtle L/R sway).
///
/// Requires headphones for the binaural perception; on speakers it sums naturally
/// into a gentle monaural ambient pulse.
pub struct BinauralLayer {
    sr: f32,
    drift_fbm: Fbm1D,
    sway_fbm: Fbm1D,
    phase_l: f64,
    phase_r: f64,
    lp_l: OnePoleLp,
    lp_r: OnePoleLp,
    level: f32,
    carrier_hz: f32,
    beat_start_hz: f32,
    beat_end_hz: Option<f32>,
    warmth: f32,
    drift: f32,
    sway: f32,
}

impl BinauralLayer {
    pub fn set_params(
        &mut self,
        level: f32,
        carrier_hz: f32,
        beat_hz: f32,
        warmth: f32,
        drift: f32,
        sway: f32,
    ) {
        self.level = level.clamp(0.0, 1.5);
        self.carrier_hz = carrier_hz.clamp(40.0, 1200.0);
        self.beat_start_hz = beat_hz.clamp(0.5, 40.0);
        self.warmth = warmth.clamp(0.0, 1.0);
        self.drift = drift.clamp(0.0, 1.0);
        self.sway = sway.clamp(0.0, 1.0);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        sr: f32,
        seed: u64,
        level: f32,
        carrier_hz: f32,
        beat_hz: f32,
        beat_end_hz: Option<f32>,
        warmth: f32,
        drift: f32,
        sway: f32,
    ) -> Self {
        let lp_cut = (carrier_hz * (2.6 + 2.0 * warmth.clamp(0.0, 1.0))).clamp(220.0, 4200.0);
        Self {
            sr,
            drift_fbm: Fbm1D::new(seed ^ 0xB14A_0001, 3),
            sway_fbm: Fbm1D::new(seed ^ 0xB14A_0002, 2),
            phase_l: 0.0,
            phase_r: 0.0,
            lp_l: OnePoleLp::new(sr, lp_cut),
            lp_r: OnePoleLp::new(sr, lp_cut * 1.02),
            level: level.clamp(0.0, 1.5),
            carrier_hz: carrier_hz.clamp(40.0, 1200.0),
            beat_start_hz: beat_hz.clamp(0.5, 40.0),
            beat_end_hz: beat_end_hz.map(|hz| hz.clamp(0.5, 40.0)),
            warmth: warmth.clamp(0.0, 1.0),
            drift: drift.clamp(0.0, 1.0),
            sway: sway.clamp(0.0, 1.0),
        }
    }

    #[inline]
    pub fn process(&mut self, t: f64, progress: f32) -> (f32, f32) {
        let p = progress.clamp(0.0, 1.0);
        // Smoothly interpolate beat frequency across the track if beat_end_hz is specified.
        let base_beat = match self.beat_end_hz {
            Some(end_hz) => {
                let s = p * p * (3.0 - 2.0 * p);
                self.beat_start_hz + (end_hz - self.beat_start_hz) * s
            }
            None => self.beat_start_hz,
        };

        let drift_val = self.drift_fbm.sample(t * 0.06);
        let beat_hz = (base_beat + drift_val * 0.45 * self.drift).clamp(0.5, 40.0);
        let carrier = (self.carrier_hz + self.drift_fbm.sample(t * 0.03 + 9.1) * 1.2 * self.drift)
            .clamp(40.0, 1200.0);

        let freq_l = (carrier - beat_hz * 0.5).max(20.0) as f64;
        let freq_r = (carrier + beat_hz * 0.5).max(20.0) as f64;

        self.phase_l = (self.phase_l + freq_l / self.sr as f64) % 1.0;
        self.phase_r = (self.phase_r + freq_r / self.sr as f64) % 1.0;

        let tau = std::f64::consts::TAU;
        // Subtle 2nd/3rd harmonics soften the clinical sine edge into a warm bowl/pad.
        let w = self.warmth;
        let sig_l = ((self.phase_l * tau).sin()
            + (self.phase_l * tau * 2.0).sin() * (0.14 * w as f64)
            + (self.phase_l * tau * 3.0).sin() * (0.04 * w as f64)) as f32;
        let sig_r = ((self.phase_r * tau).sin()
            + (self.phase_r * tau * 2.0).sin() * (0.14 * w as f64)
            + (self.phase_r * tau * 3.0).sin() * (0.04 * w as f64)) as f32;

        // Gentle L/R breathing (sway) preserves binaural separation without harsh hard-panning.
        let sway_mod = self.sway_fbm.sample(t * 0.09) * 0.28 * self.sway;
        let breathe = 1.0 - 0.12 * self.drift + 0.12 * self.drift * (drift_val * 0.5 + 0.5);
        let gain_l = 0.24 * self.level * breathe * (1.0 - sway_mod);
        let gain_r = 0.24 * self.level * breathe * (1.0 + sway_mod);

        (
            self.lp_l.process(sig_l) * gain_l,
            self.lp_r.process(sig_r) * gain_r,
        )
    }
}
