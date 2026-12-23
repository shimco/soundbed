//! Versioned, human-readable JSON preset schema shared identically by CLI, GUI, and MCP.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub name: String,
    #[serde(default = "default_seed")]
    pub seed: u64,
    /// Master output trim in decibels.
    #[serde(default = "default_gain_db")]
    pub gain_db: f32,
    /// Calibrated low-pass softness macro: `0.0` = crisp/open, `1.0` = mellow/dark.
    #[serde(default = "default_softness")]
    pub softness: f32,
    /// Stereo spread for noise beds and events (`0.0` = mono, `1.0` = wide).
    #[serde(default = "default_width")]
    pub width: f32,
    /// Lightweight early-reflection room placement (`0.0` = dry, `1.0` = intimate room).
    #[serde(default)]
    pub room: f32,
    #[serde(default = "default_fade_in_ms")]
    pub fade_in_ms: f32,
    #[serde(default = "default_fade_out_ms")]
    pub fade_out_ms: f32,
    pub layers: Vec<LayerConfig>,
}

fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}
fn default_seed() -> u64 {
    42
}
fn default_gain_db() -> f32 {
    -3.0
}
fn default_softness() -> f32 {
    0.35
}
fn default_width() -> f32 {
    0.85
}
fn default_fade_in_ms() -> f32 {
    250.0
}
fn default_fade_out_ms() -> f32 {
    500.0
}
fn default_level() -> f32 {
    0.8
}
fn default_half() -> f32 {
    0.5
}
fn default_hum_hz() -> f32 {
    50.0
}
fn default_wave_period() -> f32 {
    8.5
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RainSurface {
    #[default]
    Glass,
    Leaves,
    Tin,
    Concrete,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VinylRpm {
    #[default]
    Rpm33,
    Rpm45,
}

impl VinylRpm {
    pub fn revolutions_per_sec(self) -> f64 {
        match self {
            VinylRpm::Rpm33 => 33.3333 / 60.0,
            VinylRpm::Rpm45 => 45.0 / 60.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LayerConfig {
    Rain {
        #[serde(default = "default_level")]
        level: f32,
        #[serde(default = "default_half")]
        intensity: f32,
        #[serde(default = "default_half")]
        density: f32,
        #[serde(default)]
        surface: RainSurface,
        #[serde(default = "default_half")]
        swell: f32,
    },
    Vinyl {
        #[serde(default = "default_level")]
        level: f32,
        #[serde(default = "default_half")]
        hiss: f32,
        #[serde(default = "default_half")]
        crackle: f32,
        #[serde(default = "default_half")]
        pops: f32,
        #[serde(default = "default_half")]
        rumble: f32,
        #[serde(default)]
        rpm: VinylRpm,
    },
    Fireplace {
        #[serde(default = "default_level")]
        level: f32,
        #[serde(default = "default_half")]
        rumble: f32,
        #[serde(default = "default_half")]
        flames: f32,
        #[serde(default = "default_half")]
        crackle: f32,
    },
    Tape {
        #[serde(default = "default_level")]
        level: f32,
        #[serde(default = "default_half")]
        hiss: f32,
        #[serde(default = "default_hum_hz")]
        hum_hz: f32,
        #[serde(default)]
        hum_level: f32,
        #[serde(default = "default_half")]
        warmth: f32,
        #[serde(default)]
        flutter: f32,
    },
    Wind {
        #[serde(default = "default_level")]
        level: f32,
        #[serde(default = "default_half")]
        speed: f32,
        #[serde(default = "default_half")]
        gusts: f32,
        #[serde(default)]
        whistle: f32,
    },
    Ocean {
        #[serde(default = "default_level")]
        level: f32,
        #[serde(default = "default_wave_period")]
        wave_period_sec: f32,
        #[serde(default = "default_half")]
        foam: f32,
        #[serde(default = "default_half")]
        depth: f32,
    },
}

impl Default for Preset {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            name: "Rain on Glass".to_string(),
            seed: 42,
            gain_db: -3.0,
            softness: 0.35,
            width: 0.85,
            room: 0.25,
            fade_in_ms: 250.0,
            fade_out_ms: 500.0,
            layers: vec![LayerConfig::Rain {
                level: 0.85,
                intensity: 0.55,
                density: 0.6,
                surface: RainSurface::Glass,
                swell: 0.45,
            }],
        }
    }
}

impl Preset {
    /// Load a preset from a JSON file on disk.
    pub fn load_json(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("failed to read preset {}: {e}", path.display()))?;
        let preset: Self = serde_json::from_str(&text)
            .map_err(|e| format!("failed to parse preset {}: {e}", path.display()))?;
        preset.validate()?;
        Ok(preset)
    }

    /// Save a preset as pretty-printed JSON.
    pub fn save_json(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| format!("failed to serialize preset: {e}"))?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create dir {}: {e}", parent.display()))?;
            }
        }
        fs::write(path, format!("{text}\n"))
            .map_err(|e| format!("failed to write preset {}: {e}", path.display()))
    }

    /// Validate preset schema and numeric bounds.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "unsupported preset schema_version {} (expected {SCHEMA_VERSION})",
                self.schema_version
            ));
        }
        if self.layers.is_empty() {
            return Err("preset must contain at least one layer".to_string());
        }
        if !self.gain_db.is_finite() || self.gain_db < -60.0 || self.gain_db > 18.0 {
            return Err(format!(
                "gain_db must be in [-60.0, 18.0], got {}",
                self.gain_db
            ));
        }
        if !self.softness.is_finite() || !(0.0..=1.0).contains(&self.softness) {
            return Err("softness must be in [0.0, 1.0]".to_string());
        }
        if !self.width.is_finite() || !(0.0..=1.0).contains(&self.width) {
            return Err("width must be in [0.0, 1.0]".to_string());
        }
        if !self.room.is_finite() || !(0.0..=1.0).contains(&self.room) {
            return Err("room must be in [0.0, 1.0]".to_string());
        }
        if !self.fade_in_ms.is_finite() || self.fade_in_ms < 0.0 {
            return Err("fade_in_ms must be finite and >= 0.0".to_string());
        }
        if !self.fade_out_ms.is_finite() || self.fade_out_ms < 0.0 {
            return Err("fade_out_ms must be finite and >= 0.0".to_string());
        }
        for (i, layer) in self.layers.iter().enumerate() {
            let finite_check = |label: &str, v: f32| -> Result<(), String> {
                if !v.is_finite() {
                    Err(format!("layer {i}: '{label}' must be finite"))
                } else {
                    Ok(())
                }
            };
            match *layer {
                LayerConfig::Rain {
                    level,
                    intensity,
                    density,
                    swell,
                    ..
                } => {
                    finite_check("level", level)?;
                    finite_check("intensity", intensity)?;
                    finite_check("density", density)?;
                    finite_check("swell", swell)?;
                }
                LayerConfig::Vinyl {
                    level,
                    hiss,
                    crackle,
                    pops,
                    rumble,
                    ..
                } => {
                    finite_check("level", level)?;
                    finite_check("hiss", hiss)?;
                    finite_check("crackle", crackle)?;
                    finite_check("pops", pops)?;
                    finite_check("rumble", rumble)?;
                }
                LayerConfig::Fireplace {
                    level,
                    rumble,
                    flames,
                    crackle,
                } => {
                    finite_check("level", level)?;
                    finite_check("rumble", rumble)?;
                    finite_check("flames", flames)?;
                    finite_check("crackle", crackle)?;
                }
                LayerConfig::Tape {
                    level,
                    hiss,
                    hum_hz,
                    hum_level,
                    warmth,
                    flutter,
                } => {
                    finite_check("level", level)?;
                    finite_check("hiss", hiss)?;
                    finite_check("hum_level", hum_level)?;
                    finite_check("warmth", warmth)?;
                    finite_check("flutter", flutter)?;
                    if !hum_hz.is_finite() || !(20.0..=120.0).contains(&hum_hz) {
                        return Err(format!("layer {i} (tape): hum_hz must be in [20, 120]"));
                    }
                }
                LayerConfig::Wind {
                    level,
                    speed,
                    gusts,
                    whistle,
                } => {
                    finite_check("level", level)?;
                    finite_check("speed", speed)?;
                    finite_check("gusts", gusts)?;
                    finite_check("whistle", whistle)?;
                }
                LayerConfig::Ocean {
                    level,
                    wave_period_sec,
                    foam,
                    depth,
                } => {
                    finite_check("level", level)?;
                    finite_check("foam", foam)?;
                    finite_check("depth", depth)?;
                    if !wave_period_sec.is_finite() || wave_period_sec < 2.0 {
                        return Err(format!("layer {i} (ocean): wave_period_sec must be >= 2.0"));
                    }
                }
            }
        }
        Ok(())
    }
}
