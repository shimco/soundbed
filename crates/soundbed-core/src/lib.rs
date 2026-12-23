//! Pure Rust procedural ambient & lo-fi sound bed DSP core.
//!
//! Zero GUI, OS, or plugin SDK dependencies so the exact same engine powers
//! headless CLI/MCP rendering and real-time CLAP/VST3 plugins.

pub mod dsp;
pub mod layers;
pub mod preset;
pub mod rng;

use dsp::{
    correlate_stereo, db_to_gain, gain_to_db, soft_clip, BrownNoise, EarlyReflections, OnePoleLp,
    PinkNoise,
};
use layers::Layer;
use preset::Preset;
use rng::{Fbm1D, Rng};

/// Summary metrics for an offline render (used by CLI `--json` and future MCP).
#[derive(Clone, Debug, serde::Serialize)]
pub struct RenderStats {
    pub frames: usize,
    pub sample_rate: u32,
    pub duration_sec: f64,
    pub peak_db: f32,
    pub rms_db: f32,
    pub seed: u64,
}

/// Real-time-safe stereo sound bed generator (zero allocations in `process_frame`).
pub struct Engine {
    sample_rate: f32,
    frame_index: u64,
    total_frames: Option<u64>,
    seed: u64,
    master_gain: f32,
    width: f32,
    room: f32,
    air: f32,
    base_cutoff: f32,
    macro_fbm: Fbm1D,
    air_rng: Rng,
    air_brown: BrownNoise,
    air_pink_l: PinkNoise,
    air_pink_r: PinkNoise,
    air_lp: OnePoleLp,
    layers: Vec<Layer>,
    soft_lp_l: OnePoleLp,
    soft_lp_r: OnePoleLp,
    early_ref: EarlyReflections,
}

impl Engine {
    /// Construct a new engine from a validated preset.
    pub fn new(
        preset: &Preset,
        sample_rate: u32,
        seed_override: Option<u64>,
    ) -> Result<Self, String> {
        preset.validate()?;
        if !(8000..=384_000).contains(&sample_rate) {
            return Err(format!(
                "sample_rate {sample_rate} out of supported range [8000, 384000]"
            ));
        }
        let sr = sample_rate as f32;
        let seed = seed_override.unwrap_or(preset.seed);
        let root_rng = Rng::new(seed);

        let layers = preset
            .layers
            .iter()
            .enumerate()
            .map(|(i, cfg)| Layer::from_config(cfg, sr, root_rng.derive(i as u64 + 1).next_u64()))
            .collect();

        // Map softness [0.0..1.0] exponentially from 18 kHz (crisp) down to 1.2 kHz (mellow).
        let base_cutoff = 18_000.0 * (1200.0_f32 / 18_000.0).powf(preset.softness.clamp(0.0, 1.0));

        Ok(Self {
            sample_rate: sr,
            frame_index: 0,
            total_frames: None,
            seed,
            master_gain: db_to_gain(preset.gain_db),
            width: preset.width.clamp(0.0, 1.0),
            room: preset.room.clamp(0.0, 1.0),
            air: preset.air.clamp(0.0, 1.0),
            base_cutoff,
            macro_fbm: Fbm1D::new(seed ^ 0xA1F0_5511, 3),
            air_rng: root_rng.derive(0xA1F0),
            air_brown: BrownNoise::default(),
            air_pink_l: PinkNoise::default(),
            air_pink_r: PinkNoise::default(),
            air_lp: OnePoleLp::new(sr, 160.0),
            layers,
            // Subtle stereo mic asymmetry (~3% tilt offset) for natural field-recorded width.
            soft_lp_l: OnePoleLp::new(sr, base_cutoff * 0.985),
            soft_lp_r: OnePoleLp::new(sr, base_cutoff * 1.015),
            early_ref: EarlyReflections::new(sr),
        })
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Generate the next stereo sample frame. Zero heap allocations.
    #[inline]
    pub fn process_frame(&mut self) -> (f32, f32) {
        let t = self.frame_index as f64 / self.sample_rate as f64;
        let progress = match self.total_frames {
            Some(total) if total > 0 => (self.frame_index as f32 / total as f32).clamp(0.0, 1.0),
            // In continuous real-time mode, gently cycle evolution over 3 minutes.
            _ => ((t % 180.0) / 180.0) as f32,
        };
        let frame_idx = self.frame_index;
        self.frame_index = self.frame_index.wrapping_add(1);

        let mut l = 0.0_f32;
        let mut r = 0.0_f32;
        for layer in &mut self.layers {
            let (ll, lr) = layer.process(t, self.width, progress);
            l += ll;
            r += lr;
        }

        // Subtle field-recording atmosphere: faint distant low rumble + soft living air.
        if self.air > 0.001 {
            let air_breath = 0.72 + 0.28 * self.macro_fbm.sample_01(t * 0.045);
            let low = self
                .air_lp
                .process(self.air_brown.process(self.air_rng.next_bipolar()))
                * 0.065;
            let pl = self.air_pink_l.process(self.air_rng.next_bipolar()) * 0.032;
            let pr = self.air_pink_r.process(self.air_rng.next_bipolar()) * 0.032;
            let (al, ar) = correlate_stereo(pl, pr, self.width);
            let g = self.air * air_breath;
            l += (low + al) * g;
            r += (low + ar) * g;
        }

        // Update slow macro brightness drift every 64 frames to keep CPU flat.
        if frame_idx & 63 == 0 {
            let drift = 1.0 + 0.08 * self.macro_fbm.sample(t * 0.03 + 17.3);
            self.soft_lp_l
                .set_cutoff(self.sample_rate, self.base_cutoff * 0.985 * drift);
            self.soft_lp_r
                .set_cutoff(self.sample_rate, self.base_cutoff * 1.015 * drift);
        }

        l = self.soft_lp_l.process(l);
        r = self.soft_lp_r.process(r);

        if self.room > 0.001 {
            let (rl, rr) = self.early_ref.process(l, r, self.room);
            l = rl;
            r = rr;
        }

        (
            soft_clip(l * self.master_gain),
            soft_clip(r * self.master_gain),
        )
    }

    /// Render a complete stereo buffer offline with clean fade-in/fade-out tails and summary stats.
    pub fn render_offline(
        &mut self,
        duration_sec: f64,
        fade_in_ms: f32,
        fade_out_ms: f32,
    ) -> Result<(Vec<(f32, f32)>, RenderStats), String> {
        if !duration_sec.is_finite() || duration_sec <= 0.0 {
            return Err("duration_sec must be > 0".to_string());
        }
        let frames = (duration_sec * self.sample_rate as f64).round() as usize;
        self.total_frames = Some(frames as u64);
        let fade_in_frames =
            ((fade_in_ms.max(0.0) * 0.001 * self.sample_rate).round() as usize).min(frames);
        let fade_out_frames =
            ((fade_out_ms.max(0.0) * 0.001 * self.sample_rate).round() as usize).min(frames);

        let mut out = Vec::with_capacity(frames);
        let mut peak = 0.0_f32;
        let mut sum_sq = 0.0_f64;

        for i in 0..frames {
            let (mut l, mut r) = self.process_frame();
            let mut env = 1.0_f32;
            if fade_in_frames > 0 && i < fade_in_frames {
                env *= i as f32 / fade_in_frames as f32;
            }
            if fade_out_frames > 0 && i >= frames - fade_out_frames {
                let remaining = frames - 1 - i;
                env *= remaining as f32 / fade_out_frames as f32;
            }
            l *= env;
            r *= env;
            peak = peak.max(l.abs()).max(r.abs());
            sum_sq += (l as f64) * (l as f64) + (r as f64) * (r as f64);
            out.push((l, r));
        }

        let rms = if frames > 0 {
            (sum_sq / (frames as f64 * 2.0)).sqrt() as f32
        } else {
            0.0
        };

        let stats = RenderStats {
            frames,
            sample_rate: self.sample_rate as u32,
            duration_sec: frames as f64 / self.sample_rate as f64,
            peak_db: gain_to_db(peak),
            rms_db: gain_to_db(rms),
            seed: self.seed,
        };
        Ok((out, stats))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::{LayerConfig, RainSurface, VinylRpm};

    fn all_layers_preset() -> Preset {
        Preset {
            name: "All Layers Test".to_string(),
            layers: vec![
                LayerConfig::Rain {
                    level: 0.7,
                    intensity: 0.6,
                    density: 0.6,
                    surface: RainSurface::Glass,
                    swell: 0.5,
                },
                LayerConfig::Vinyl {
                    level: 0.6,
                    hiss: 0.5,
                    crackle: 0.6,
                    pops: 0.6,
                    rumble: 0.5,
                    rpm: VinylRpm::Rpm33,
                },
                LayerConfig::Fireplace {
                    level: 0.6,
                    rumble: 0.6,
                    flames: 0.6,
                    crackle: 0.6,
                },
                LayerConfig::Tape {
                    level: 0.5,
                    hiss: 0.5,
                    hum_hz: 50.0,
                    hum_level: 0.25,
                    warmth: 0.5,
                    flutter: 0.3,
                },
                LayerConfig::Wind {
                    level: 0.6,
                    speed: 0.5,
                    gusts: 0.6,
                    whistle: 0.2,
                },
                LayerConfig::Ocean {
                    level: 0.6,
                    wave_period_sec: 6.0,
                    foam: 0.5,
                    depth: 0.5,
                },
                LayerConfig::Binaural {
                    level: 0.5,
                    carrier_hz: 174.0,
                    beat_hz: 10.0,
                    beat_end_hz: Some(6.0),
                    warmth: 0.6,
                    drift: 0.5,
                    sway: 0.35,
                },
            ],
            ..Preset::default()
        }
    }

    #[test]
    fn deterministic_same_seed_produces_identical_audio() {
        let preset = all_layers_preset();
        let mut e1 = Engine::new(&preset, 48_000, Some(12345)).unwrap();
        let mut e2 = Engine::new(&preset, 48_000, Some(12345)).unwrap();
        let (b1, _) = e1.render_offline(0.5, 10.0, 10.0).unwrap();
        let (b2, _) = e2.render_offline(0.5, 10.0, 10.0).unwrap();
        assert_eq!(b1, b2);
    }

    #[test]
    fn different_seeds_produce_distinct_audio() {
        let preset = Preset::default();
        let mut e1 = Engine::new(&preset, 48_000, Some(1)).unwrap();
        let mut e2 = Engine::new(&preset, 48_000, Some(2)).unwrap();
        let (b1, _) = e1.render_offline(0.5, 0.0, 0.0).unwrap();
        let (b2, _) = e2.render_offline(0.5, 0.0, 0.0).unwrap();
        assert_ne!(b1, b2);
    }

    #[test]
    fn no_nan_or_inf_and_fades_hit_zero() {
        let preset = all_layers_preset();
        let mut engine = Engine::new(&preset, 48_000, Some(99)).unwrap();
        let (buf, stats) = engine.render_offline(1.0, 50.0, 50.0).unwrap();
        assert_eq!(stats.frames, 48_000);
        assert!(buf.iter().all(|(l, r)| l.is_finite() && r.is_finite()));
        assert_eq!(buf.first().copied(), Some((0.0, 0.0)));
        assert_eq!(buf.last().copied(), Some((0.0, 0.0)));
        assert!(stats.rms_db > -50.0 && stats.peak_db <= 0.01);
    }

    #[test]
    fn each_layer_produces_audible_non_clipping_signal() {
        for layer in all_layers_preset().layers {
            let preset = Preset {
                layers: vec![layer],
                gain_db: 0.0,
                ..Preset::default()
            };
            let mut engine = Engine::new(&preset, 48_000, Some(7)).unwrap();
            let (_buf, stats) = engine.render_offline(2.0, 0.0, 0.0).unwrap();
            assert!(
                stats.rms_db > -48.0,
                "layer too quiet: {:?} rms_db={}",
                preset.layers[0],
                stats.rms_db
            );
            assert!(
                stats.peak_db <= 0.01,
                "layer clipped: {:?} peak_db={}",
                preset.layers[0],
                stats.peak_db
            );
        }
    }

    #[test]
    fn preset_json_round_trip() {
        let preset = all_layers_preset();
        let json = serde_json::to_string_pretty(&preset).unwrap();
        let decoded: Preset = serde_json::from_str(&json).unwrap();
        decoded.validate().unwrap();
        assert_eq!(preset, decoded);
    }

    #[test]
    fn stereo_bed_is_wide_yet_mono_compatible() {
        let preset = Preset {
            width: 1.0,
            layers: vec![LayerConfig::Tape {
                level: 0.9,
                hiss: 0.8,
                hum_hz: 50.0,
                hum_level: 0.0,
                warmth: 0.3,
                flutter: 0.0,
            }],
            ..Preset::default()
        };
        let mut engine = Engine::new(&preset, 48_000, Some(55)).unwrap();
        let (buf, _) = engine.render_offline(1.0, 0.0, 0.0).unwrap();
        let (mut sum_lr, mut sum_l2, mut sum_r2) = (0.0_f64, 0.0_f64, 0.0_f64);
        for (l, r) in buf {
            sum_lr += l as f64 * r as f64;
            sum_l2 += l as f64 * l as f64;
            sum_r2 += r as f64 * r as f64;
        }
        let corr = sum_lr / (sum_l2.sqrt() * sum_r2.sqrt());
        assert!(
            corr > 0.25 && corr < 0.85,
            "expected correlated stereo bed, got corr={corr:.3}"
        );
    }
}
