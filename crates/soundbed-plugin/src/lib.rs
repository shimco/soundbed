//! CLAP + VST3 plugin wrapper for the `soundbed-core` procedural ambient & lo-fi DSP engine.
//!
//! Declares a stereo output and a MIDI input port so Ableton Live 12 (VST3) and SoundCraft
//! (CLAP/VST3) both load it cleanly without a dead placeholder device.

use nih_plug::prelude::*;
use nih_plug_egui::{create_egui_editor, egui, EguiState};
use soundbed_core::dsp::{
    correlate_stereo, db_to_gain, soft_clip, BrownNoise, OnePoleLp, PinkNoise, RoomSpace,
};
use soundbed_core::layers::{
    BinauralLayer, FireplaceLayer, OceanLayer, RainLayer, TapeLayer, VinylLayer, WindLayer,
};
use soundbed_core::preset::{LayerConfig, Preset, RainSurface, VinylRpm, SCHEMA_VERSION};
use soundbed_core::rng::{Fbm1D, Rng};
use std::path::Path;
use std::sync::{Arc, Mutex};

const DEFAULT_SEED: u64 = 42;

fn binaural_band_label(beat_hz: f32) -> &'static str {
    if beat_hz < 4.0 {
        "Delta (0.5-4 Hz — deep sleep / stillness)"
    } else if (beat_hz - 7.83).abs() < 0.25 {
        "Schumann (7.83 Hz — grounding / flow)"
    } else if beat_hz < 8.0 {
        "Theta (4-8 Hz — creativity / deep calm)"
    } else if beat_hz < 12.0 {
        "Alpha (8-12 Hz — calm focus)"
    } else if beat_hz < 18.0 {
        "Low Beta (12-18 Hz — alert concentration)"
    } else {
        "Beta (18-40 Hz — active focus)"
    }
}

#[derive(Params)]
struct SoundbedParams {
    #[persist = "editor-state"]
    editor_state: Arc<EguiState>,

    // Master controls
    #[id = "gain"]
    pub gain_db: FloatParam,
    #[id = "soft"]
    pub softness: FloatParam,
    #[id = "wid"]
    pub width: FloatParam,
    #[id = "room"]
    pub room: FloatParam,
    #[id = "air"]
    pub air: FloatParam,

    // Rain
    #[id = "rn_on"]
    pub rain_on: BoolParam,
    #[id = "rn_lvl"]
    pub rain_level: FloatParam,
    #[id = "rn_int"]
    pub rain_intensity: FloatParam,
    #[id = "rn_den"]
    pub rain_density: FloatParam,

    // Vinyl
    #[id = "vn_on"]
    pub vinyl_on: BoolParam,
    #[id = "vn_lvl"]
    pub vinyl_level: FloatParam,
    #[id = "vn_his"]
    pub vinyl_hiss: FloatParam,
    #[id = "vn_crk"]
    pub vinyl_crackle: FloatParam,
    #[id = "vn_pop"]
    pub vinyl_pops: FloatParam,

    // Fireplace
    #[id = "fp_on"]
    pub fire_on: BoolParam,
    #[id = "fp_lvl"]
    pub fire_level: FloatParam,
    #[id = "fp_crk"]
    pub fire_crackle: FloatParam,

    // Tape
    #[id = "tp_on"]
    pub tape_on: BoolParam,
    #[id = "tp_lvl"]
    pub tape_level: FloatParam,
    #[id = "tp_his"]
    pub tape_hiss: FloatParam,
    #[id = "tp_hum"]
    pub tape_hum: FloatParam,

    // Wind
    #[id = "wn_on"]
    pub wind_on: BoolParam,
    #[id = "wn_lvl"]
    pub wind_level: FloatParam,
    #[id = "wn_spd"]
    pub wind_speed: FloatParam,
    #[id = "wn_gst"]
    pub wind_gusts: FloatParam,

    // Ocean
    #[id = "oc_on"]
    pub ocean_on: BoolParam,
    #[id = "oc_lvl"]
    pub ocean_level: FloatParam,
    #[id = "oc_per"]
    pub ocean_period: FloatParam,
    #[id = "oc_fom"]
    pub ocean_foam: FloatParam,

    // Binaural
    #[id = "bn_on"]
    pub bin_on: BoolParam,
    #[id = "bn_lvl"]
    pub bin_level: FloatParam,
    #[id = "bn_car"]
    pub bin_carrier_hz: FloatParam,
    #[id = "bn_bt"]
    pub bin_beat_hz: FloatParam,
    #[id = "bn_wrm"]
    pub bin_warmth: FloatParam,
    #[id = "bn_drf"]
    pub bin_drift: FloatParam,
    #[id = "bn_swy"]
    pub bin_sway: FloatParam,
}

impl Default for SoundbedParams {
    fn default() -> Self {
        Self {
            editor_state: EguiState::from_size(760, 560),
            gain_db: FloatParam::new(
                "Gain",
                -3.0,
                FloatRange::Linear {
                    min: -36.0,
                    max: 6.0,
                },
            )
            .with_unit(" dB"),
            softness: FloatParam::new("Softness", 0.35, FloatRange::Linear { min: 0.0, max: 1.0 }),
            width: FloatParam::new("Width", 0.85, FloatRange::Linear { min: 0.0, max: 1.0 }),
            room: FloatParam::new("Room", 0.25, FloatRange::Linear { min: 0.0, max: 1.0 }),
            air: FloatParam::new("Air", 0.15, FloatRange::Linear { min: 0.0, max: 1.0 }),

            rain_on: BoolParam::new("Rain On", true),
            rain_level: FloatParam::new(
                "Rain Level",
                0.8,
                FloatRange::Linear { min: 0.0, max: 1.2 },
            ),
            rain_intensity: FloatParam::new(
                "Rain Intensity",
                0.55,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            rain_density: FloatParam::new(
                "Rain Density",
                0.6,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),

            vinyl_on: BoolParam::new("Vinyl On", false),
            vinyl_level: FloatParam::new(
                "Vinyl Level",
                0.8,
                FloatRange::Linear { min: 0.0, max: 1.2 },
            ),
            vinyl_hiss: FloatParam::new(
                "Vinyl Hiss",
                0.55,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            vinyl_crackle: FloatParam::new(
                "Vinyl Crackle",
                0.6,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            vinyl_pops: FloatParam::new(
                "Vinyl Pops",
                0.45,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),

            fire_on: BoolParam::new("Fireplace On", false),
            fire_level: FloatParam::new(
                "Fireplace Level",
                0.85,
                FloatRange::Linear { min: 0.0, max: 1.2 },
            ),
            fire_crackle: FloatParam::new(
                "Fireplace Crackle",
                0.6,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),

            tape_on: BoolParam::new("Tape On", false),
            tape_level: FloatParam::new(
                "Tape Level",
                0.65,
                FloatRange::Linear { min: 0.0, max: 1.2 },
            ),
            tape_hiss: FloatParam::new("Tape Hiss", 0.5, FloatRange::Linear { min: 0.0, max: 1.0 }),
            tape_hum: FloatParam::new("Tape Hum", 0.1, FloatRange::Linear { min: 0.0, max: 1.0 }),

            wind_on: BoolParam::new("Wind On", false),
            wind_level: FloatParam::new(
                "Wind Level",
                0.8,
                FloatRange::Linear { min: 0.0, max: 1.2 },
            ),
            wind_speed: FloatParam::new(
                "Wind Speed",
                0.5,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            wind_gusts: FloatParam::new(
                "Wind Gusts",
                0.7,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),

            ocean_on: BoolParam::new("Ocean On", false),
            ocean_level: FloatParam::new(
                "Ocean Level",
                0.85,
                FloatRange::Linear { min: 0.0, max: 1.2 },
            ),
            ocean_period: FloatParam::new(
                "Ocean Period",
                8.5,
                FloatRange::Linear {
                    min: 3.0,
                    max: 16.0,
                },
            )
            .with_unit(" s"),
            ocean_foam: FloatParam::new(
                "Ocean Foam",
                0.6,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),

            bin_on: BoolParam::new("Binaural On", false),
            bin_level: FloatParam::new(
                "Binaural Level",
                0.65,
                FloatRange::Linear { min: 0.0, max: 1.2 },
            ),
            bin_carrier_hz: FloatParam::new(
                "Carrier",
                174.0,
                FloatRange::Skewed {
                    min: 60.0,
                    max: 600.0,
                    factor: FloatRange::skew_factor(-1.0),
                },
            )
            .with_unit(" Hz"),
            bin_beat_hz: FloatParam::new(
                "Beat",
                7.83,
                FloatRange::Skewed {
                    min: 0.5,
                    max: 40.0,
                    factor: FloatRange::skew_factor(-1.0),
                },
            )
            .with_unit(" Hz"),
            bin_warmth: FloatParam::new(
                "Binaural Warmth",
                0.55,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            bin_drift: FloatParam::new(
                "Binaural Drift",
                0.45,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            bin_sway: FloatParam::new(
                "Binaural Sway",
                0.3,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
        }
    }
}

struct UiState {
    preset_path: String,
    status: String,
    active_seed: u64,
}

struct RealtimeRack {
    sr: f32,
    frame_index: u64,
    rain: RainLayer,
    vinyl: VinylLayer,
    fire: FireplaceLayer,
    tape: TapeLayer,
    wind: WindLayer,
    ocean: OceanLayer,
    binaural: BinauralLayer,
    macro_fbm: Fbm1D,
    air_rng: Rng,
    air_brown: BrownNoise,
    air_pink_l: PinkNoise,
    air_pink_r: PinkNoise,
    air_lp: OnePoleLp,
    soft_lp_l: OnePoleLp,
    soft_lp_r: OnePoleLp,
    room: RoomSpace,
}

impl RealtimeRack {
    fn new(sr: f32, seed: u64) -> Self {
        let root = Rng::new(seed);
        Self {
            sr,
            frame_index: 0,
            rain: RainLayer::new(
                sr,
                root.derive(1).next_u64(),
                0.8,
                0.55,
                0.6,
                RainSurface::Glass,
                0.5,
            ),
            vinyl: VinylLayer::new(
                sr,
                root.derive(2).next_u64(),
                0.8,
                0.55,
                0.6,
                0.45,
                0.5,
                VinylRpm::Rpm33,
            ),
            fire: FireplaceLayer::new(sr, root.derive(3).next_u64(), 0.85, 0.7, 0.65, 0.6),
            tape: TapeLayer::new(
                sr,
                root.derive(4).next_u64(),
                0.65,
                0.5,
                50.0,
                0.1,
                0.65,
                0.25,
            ),
            wind: WindLayer::new(sr, root.derive(5).next_u64(), 0.8, 0.5, 0.7, 0.2),
            ocean: OceanLayer::new(sr, root.derive(6).next_u64(), 0.85, 8.5, 0.6, 0.55),
            binaural: BinauralLayer::new(
                sr,
                root.derive(7).next_u64(),
                0.65,
                174.0,
                7.83,
                None,
                0.55,
                0.45,
                0.3,
            ),
            macro_fbm: Fbm1D::new(seed ^ 0xA1F0_5511, 3),
            air_rng: root.derive(0xA1F0),
            air_brown: BrownNoise::default(),
            air_pink_l: PinkNoise::default(),
            air_pink_r: PinkNoise::default(),
            air_lp: OnePoleLp::new(sr, 160.0),
            soft_lp_l: OnePoleLp::new(sr, 8000.0),
            soft_lp_r: OnePoleLp::new(sr, 8240.0),
            room: RoomSpace::new(sr),
        }
    }
}

pub struct SoundbedPlugin {
    params: Arc<SoundbedParams>,
    ui_state: Arc<Mutex<UiState>>,
    rack: RealtimeRack,
}

impl Default for SoundbedPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(SoundbedParams::default()),
            ui_state: Arc::new(Mutex::new(UiState {
                preset_path: "presets/rain_on_glass.json".to_string(),
                status: "Ready — toggle single or multiple layers.".to_string(),
                active_seed: DEFAULT_SEED,
            })),
            rack: RealtimeRack::new(48_000.0, DEFAULT_SEED),
        }
    }
}

impl Plugin for SoundbedPlugin {
    const NAME: &'static str = "Soundbed";
    const VENDOR: &'static str = "Shimco";
    const URL: &'static str = "https://github.com/shimco/soundbed";
    const EMAIL: &'static str = "828092+shimco@users.noreply.github.com";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // Zero audio inputs + stereo main output (required for Ableton Live 12 compatibility).
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        aux_input_ports: &[],
        aux_output_ports: &[],
        names: PortNames::const_default(),
    }];

    // Declare MIDI input port so Ableton Live 12 accepts a zero-audio-input VST3 instrument.
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.rack = RealtimeRack::new(buffer_config.sample_rate, DEFAULT_SEED);
        true
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        let params = self.params.clone();
        let ui_state = self.ui_state.clone();
        create_egui_editor(
            self.params.editor_state.clone(),
            (),
            |egui_ctx, _| {
                apply_theme(egui_ctx);
            },
            move |egui_ctx, setter, _state| {
                draw_editor(egui_ctx, setter, &params, &ui_state);
            },
        )
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let p = &self.params;
        let master_gain = db_to_gain(p.gain_db.value());
        let width = p.width.value();
        let room_amt = p.room.value();
        let air_amt = p.air.value();
        let base_cut = 18_000.0 * (1200.0_f32 / 18_000.0).powf(p.softness.value().clamp(0.0, 1.0));

        let rain_on = p.rain_on.value();
        let vinyl_on = p.vinyl_on.value();
        let fire_on = p.fire_on.value();
        let tape_on = p.tape_on.value();
        let wind_on = p.wind_on.value();
        let ocean_on = p.ocean_on.value();
        let bin_on = p.bin_on.value();

        self.rack.rain.set_params(
            p.rain_level.value(),
            p.rain_intensity.value(),
            p.rain_density.value(),
            0.5,
        );
        self.rack.vinyl.set_params(
            p.vinyl_level.value(),
            p.vinyl_hiss.value(),
            p.vinyl_crackle.value(),
            p.vinyl_pops.value(),
            0.5,
        );
        self.rack
            .fire
            .set_params(p.fire_level.value(), 0.7, 0.65, p.fire_crackle.value());
        self.rack.tape.set_params(
            p.tape_level.value(),
            p.tape_hiss.value(),
            p.tape_hum.value(),
            0.25,
        );
        self.rack.wind.set_params(
            p.wind_level.value(),
            p.wind_speed.value(),
            p.wind_gusts.value(),
            0.2,
        );
        self.rack.ocean.set_params(
            p.ocean_level.value(),
            p.ocean_period.value(),
            p.ocean_foam.value(),
            0.55,
        );
        self.rack.binaural.set_params(
            p.bin_level.value(),
            p.bin_carrier_hz.value(),
            p.bin_beat_hz.value(),
            p.bin_warmth.value(),
            p.bin_drift.value(),
            p.bin_sway.value(),
        );

        let sr = self.rack.sr as f64;
        for channel_samples in buffer.iter_samples() {
            let idx = self.rack.frame_index;
            let t = idx as f64 / sr;
            let progress = ((t % 180.0) / 180.0) as f32;
            self.rack.frame_index = idx.wrapping_add(1);

            let mut l = 0.0_f32;
            let mut r = 0.0_f32;

            if rain_on {
                let (ll, lr) = self.rack.rain.process(t, width);
                l += ll;
                r += lr;
            }
            if vinyl_on {
                let (ll, lr) = self.rack.vinyl.process(t, width);
                l += ll;
                r += lr;
            }
            if fire_on {
                let (ll, lr) = self.rack.fire.process(t, width);
                l += ll;
                r += lr;
            }
            if tape_on {
                let (ll, lr) = self.rack.tape.process(t, width);
                l += ll;
                r += lr;
            }
            if wind_on {
                let (ll, lr) = self.rack.wind.process(t, width);
                l += ll;
                r += lr;
            }
            if ocean_on {
                let (ll, lr) = self.rack.ocean.process(t, width);
                l += ll;
                r += lr;
            }
            if bin_on {
                let (ll, lr) = self.rack.binaural.process(t, progress);
                l += ll;
                r += lr;
            }

            if air_amt > 0.001 {
                let air_breath = 0.72 + 0.28 * self.rack.macro_fbm.sample_01(t * 0.045);
                let low = self.rack.air_lp.process(
                    self.rack
                        .air_brown
                        .process(self.rack.air_rng.next_bipolar()),
                ) * 0.065;
                let pl = self
                    .rack
                    .air_pink_l
                    .process(self.rack.air_rng.next_bipolar())
                    * 0.032;
                let pr = self
                    .rack
                    .air_pink_r
                    .process(self.rack.air_rng.next_bipolar())
                    * 0.032;
                let (al, ar) = correlate_stereo(pl, pr, width);
                let g = air_amt * air_breath;
                l += (low + al) * g;
                r += (low + ar) * g;
            }

            if idx & 63 == 0 {
                let drift = 1.0 + 0.08 * self.rack.macro_fbm.sample(t * 0.03 + 17.3);
                self.rack
                    .soft_lp_l
                    .set_cutoff(self.rack.sr, base_cut * 0.985 * drift);
                self.rack
                    .soft_lp_r
                    .set_cutoff(self.rack.sr, base_cut * 1.015 * drift);
            }

            l = self.rack.soft_lp_l.process(l);
            r = self.rack.soft_lp_r.process(r);

            if room_amt > 0.001 {
                let (rl, rr) = self.rack.room.process(l, r, room_amt);
                l = rl;
                r = rr;
            }

            let out_l = soft_clip(l * master_gain);
            let out_r = soft_clip(r * master_gain);
            let mut iter = channel_samples.into_iter();
            if let Some(s) = iter.next() {
                *s = out_l;
            }
            if let Some(s) = iter.next() {
                *s = out_r;
            }
        }

        ProcessStatus::Normal
    }
}

const BG_DARK: egui::Color32 = egui::Color32::from_rgb(20, 22, 26);
const CARD_BG: egui::Color32 = egui::Color32::from_rgb(29, 32, 38);
const CARD_BG_ACTIVE: egui::Color32 = egui::Color32::from_rgb(33, 39, 43);
const BORDER: egui::Color32 = egui::Color32::from_rgb(48, 53, 62);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(110, 181, 160);
const TEXT_PRIMARY: egui::Color32 = egui::Color32::from_rgb(232, 235, 240);
const TEXT_MUTED: egui::Color32 = egui::Color32::from_rgb(138, 146, 158);

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_DARK;
    visuals.window_fill = BG_DARK;
    visuals.extreme_bg_color = egui::Color32::from_rgb(14, 16, 19);
    visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(38, 42, 50);
    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(48, 54, 64);
    visuals.widgets.active.bg_fill = ACCENT;
    visuals.selection.bg_fill = ACCENT.linear_multiply(0.35);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, ACCENT);
    ctx.set_visuals(visuals);
}

fn fmt_value(param: &FloatParam) -> String {
    let v = param.value();
    match param.name() {
        "Gain" => format!("{v:+.1} dB"),
        "Carrier" | "Beat" => format!("{v:.2} Hz"),
        "Ocean Period" => format!("{v:.1} s"),
        _ => format!("{:.0}%", v * 100.0),
    }
}

fn draw_editor(
    ctx: &egui::Context,
    setter: &ParamSetter,
    p: &SoundbedParams,
    ui_state: &Arc<Mutex<UiState>>,
) {
    egui::CentralPanel::default()
        .frame(
            egui::Frame::central_panel(&ctx.style())
                .fill(BG_DARK)
                .inner_margin(14.0),
        )
        .show(ctx, |ui| {
            // Header
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("SOUNDBED")
                        .size(18.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("Procedural ambient, lo-fi & binaural beds")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                });
            });
            ui.add_space(8.0);

            // Master knob strip (fits cleanly across full width, zero clipping)
            egui::Frame::new()
                .fill(CARD_BG)
                .stroke(egui::Stroke::new(1.0_f32, BORDER))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.columns(5, |cols| {
                        rotary_knob(&mut cols[0], setter, "GAIN", &p.gain_db);
                        rotary_knob(&mut cols[1], setter, "SOFTNESS", &p.softness);
                        rotary_knob(&mut cols[2], setter, "WIDTH", &p.width);
                        rotary_knob(&mut cols[3], setter, "ROOM", &p.room);
                        rotary_knob(&mut cols[4], setter, "AIR", &p.air);
                    });
                });
            ui.add_space(10.0);

            // Scrollable full-width layer cards
            let footer_reserve = 56.0;
            egui::ScrollArea::vertical()
                .max_height((ui.available_height() - footer_reserve).max(160.0))
                .show(ui, |ui| {
                    layer_card(
                        ui,
                        setter,
                        &p.rain_on,
                        "Rain",
                        "280 Hz - 4.6 kHz wash  ·  1.6 - 5.2 kHz glass droplets",
                        |ui| {
                            rotary_knob(ui, setter, "LEVEL", &p.rain_level);
                            rotary_knob(ui, setter, "INTENSITY", &p.rain_intensity);
                            rotary_knob(ui, setter, "DENSITY", &p.rain_density);
                        },
                    );
                    layer_card(
                        ui,
                        setter,
                        &p.vinyl_on,
                        "Vinyl (33⅓ RPM)",
                        ">700 Hz hiss  ·  <65 Hz rumble  ·  periodic dust ticks & soft pops",
                        |ui| {
                            rotary_knob(ui, setter, "LEVEL", &p.vinyl_level);
                            rotary_knob(ui, setter, "HISS", &p.vinyl_hiss);
                            rotary_knob(ui, setter, "CRACKLE", &p.vinyl_crackle);
                            rotary_knob(ui, setter, "POPS", &p.vinyl_pops);
                        },
                    );
                    layer_card(
                        ui,
                        setter,
                        &p.fire_on,
                        "Fireplace",
                        "<165 Hz rumble  ·  210 - 550 Hz flames  ·  wood-snap crackle",
                        |ui| {
                            rotary_knob(ui, setter, "LEVEL", &p.fire_level);
                            rotary_knob(ui, setter, "CRACKLE", &p.fire_crackle);
                        },
                    );
                    layer_card(
                        ui,
                        setter,
                        &p.tape_on,
                        "Tape & Room Tone",
                        "95 Hz - 5 kHz hiss  ·  50 Hz mains hum  ·  subtle flutter drift",
                        |ui| {
                            rotary_knob(ui, setter, "LEVEL", &p.tape_level);
                            rotary_knob(ui, setter, "HISS", &p.tape_hiss);
                            rotary_knob(ui, setter, "HUM", &p.tape_hum);
                        },
                    );
                    layer_card(
                        ui,
                        setter,
                        &p.wind_on,
                        "Wind",
                        "140 - 980 Hz drifting bandpass turbulence & organic gusts",
                        |ui| {
                            rotary_knob(ui, setter, "LEVEL", &p.wind_level);
                            rotary_knob(ui, setter, "SPEED", &p.wind_speed);
                            rotary_knob(ui, setter, "GUSTS", &p.wind_gusts);
                        },
                    );
                    layer_card(
                        ui,
                        setter,
                        &p.ocean_on,
                        "Ocean Surf",
                        "<1.3 kHz rolling swells  ·  >1.2 kHz receding foam hiss",
                        |ui| {
                            rotary_knob(ui, setter, "LEVEL", &p.ocean_level);
                            rotary_knob(ui, setter, "PERIOD", &p.ocean_period);
                            rotary_knob(ui, setter, "FOAM", &p.ocean_foam);
                        },
                    );
                    let band = binaural_band_label(p.bin_beat_hz.value());
                    let bin_desc = format!(
                        "{:.1} Hz carrier  ·  {:.2} Hz beat — {band} (headphones)",
                        p.bin_carrier_hz.value(),
                        p.bin_beat_hz.value()
                    );
                    layer_card(ui, setter, &p.bin_on, "Binaural Beats", &bin_desc, |ui| {
                        rotary_knob(ui, setter, "LEVEL", &p.bin_level);
                        rotary_knob(ui, setter, "CARRIER", &p.bin_carrier_hz);
                        rotary_knob(ui, setter, "BEAT", &p.bin_beat_hz);
                        rotary_knob(ui, setter, "WARMTH", &p.bin_warmth);
                        rotary_knob(ui, setter, "DRIFT", &p.bin_drift);
                        rotary_knob(ui, setter, "SWAY", &p.bin_sway);
                    });
                });

            ui.add_space(6.0);
            if let Ok(mut st) = ui_state.lock() {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Preset").color(TEXT_MUTED).size(12.0));
                    let path_width = (ui.available_width() - 160.0).max(160.0);
                    ui.add_sized(
                        [path_width, 24.0],
                        egui::TextEdit::singleline(&mut st.preset_path),
                    );
                    if ui.button("Load JSON").clicked() {
                        let path = st.preset_path.clone();
                        match load_preset_into_params(Path::new(&path), setter, p) {
                            Ok((name, seed)) => {
                                st.active_seed = seed;
                                st.status = format!("Loaded '{name}' (seed={seed})");
                            }
                            Err(err) => st.status = format!("Load error: {err}"),
                        }
                    }
                    if ui.button("Save JSON").clicked() {
                        let path = st.preset_path.clone();
                        match export_preset(p, st.active_seed).save_json(Path::new(&path)) {
                            Ok(()) => {
                                st.status = format!("Saved '{path}' (seed={})", st.active_seed);
                            }
                            Err(err) => st.status = format!("Save error: {err}"),
                        }
                    }
                });
                ui.label(egui::RichText::new(&st.status).size(11.0).color(TEXT_MUTED));
            }
        });
}

fn layer_card(
    ui: &mut egui::Ui,
    setter: &ParamSetter,
    toggle: &BoolParam,
    title: &str,
    description: &str,
    controls: impl FnOnce(&mut egui::Ui),
) {
    let mut enabled = toggle.value();
    let bg = if enabled { CARD_BG_ACTIVE } else { CARD_BG };
    let stroke = if enabled {
        egui::Stroke::new(1.0_f32, ACCENT.linear_multiply(0.65))
    } else {
        egui::Stroke::new(1.0_f32, BORDER)
    };
    let title_color = if enabled { TEXT_PRIMARY } else { TEXT_MUTED };

    egui::Frame::new()
        .fill(bg)
        .stroke(stroke)
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                if ui
                    .checkbox(
                        &mut enabled,
                        egui::RichText::new(title).strong().color(title_color),
                    )
                    .changed()
                {
                    setter.begin_set_parameter(toggle);
                    setter.set_parameter(toggle, enabled);
                    setter.end_set_parameter(toggle);
                }
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(description)
                        .size(11.0)
                        .color(TEXT_MUTED),
                );
            });
            if enabled {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 18.0;
                    controls(ui);
                });
            }
        });
    ui.add_space(6.0);
}

/// Compact vertical-drag rotary knob drawn purely with `egui::Painter` (zero extra deps).
fn rotary_knob(ui: &mut egui::Ui, setter: &ParamSetter, label: &str, param: &FloatParam) {
    let size = 34.0;
    let mut val = param.modulated_normalized_value();

    ui.vertical_centered(|ui| {
        ui.set_min_width(64.0);
        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click_and_drag());

        if resp.drag_started() {
            setter.begin_set_parameter(param);
        }
        if resp.dragged() {
            let delta = -resp.drag_delta().y * 0.005;
            val = (val + delta).clamp(0.0, 1.0);
            setter.set_parameter_normalized(param, val);
        }
        if resp.drag_stopped() {
            setter.end_set_parameter(param);
        }
        if resp.double_clicked() {
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, param.default_normalized_value());
            setter.end_set_parameter(param);
            val = param.default_normalized_value();
        }

        let painter = ui.painter();
        let center = rect.center();
        let radius = size * 0.44;
        let start_angle = 135.0_f32.to_radians();
        let sweep = 270.0_f32.to_radians();
        let end_angle = start_angle + sweep * val;

        // Track arc
        draw_arc(
            painter,
            center,
            radius,
            start_angle,
            start_angle + sweep,
            egui::Stroke::new(3.0_f32, egui::Color32::from_rgb(56, 62, 72)),
        );
        // Active value arc
        if val > 0.005 {
            draw_arc(
                painter,
                center,
                radius,
                start_angle,
                end_angle,
                egui::Stroke::new(3.0_f32, ACCENT),
            );
        }
        // Knob body + indicator line
        painter.circle_filled(center, radius * 0.72, egui::Color32::from_rgb(42, 46, 54));
        let tip = center + egui::vec2(end_angle.cos(), end_angle.sin()) * (radius * 0.62);
        painter.line_segment([center, tip], egui::Stroke::new(2.0_f32, TEXT_PRIMARY));

        ui.label(egui::RichText::new(label).size(9.5).color(TEXT_MUTED));
        ui.label(
            egui::RichText::new(fmt_value(param))
                .size(10.5)
                .color(TEXT_PRIMARY),
        );
    });
}

fn draw_arc(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    start: f32,
    end: f32,
    stroke: egui::Stroke,
) {
    let steps = 20;
    let pts: Vec<egui::Pos2> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = start + (end - start) * t;
            center + egui::vec2(a.cos(), a.sin()) * radius
        })
        .collect();
    painter.add(egui::Shape::line(pts, stroke));
}

fn load_preset_into_params(
    path: &Path,
    setter: &ParamSetter,
    p: &SoundbedParams,
) -> Result<(String, u64), String> {
    let preset = Preset::load_json(path)?;
    let seed = preset.seed;
    set_float(setter, &p.gain_db, preset.gain_db);
    set_float(setter, &p.softness, preset.softness);
    set_float(setter, &p.width, preset.width);
    set_float(setter, &p.room, preset.room);
    set_float(setter, &p.air, preset.air);

    for t in [
        &p.rain_on,
        &p.vinyl_on,
        &p.fire_on,
        &p.tape_on,
        &p.wind_on,
        &p.ocean_on,
        &p.bin_on,
    ] {
        set_bool(setter, t, false);
    }

    for layer in preset.layers {
        match layer {
            LayerConfig::Rain {
                level,
                intensity,
                density,
                ..
            } => {
                set_bool(setter, &p.rain_on, true);
                set_float(setter, &p.rain_level, level);
                set_float(setter, &p.rain_intensity, intensity);
                set_float(setter, &p.rain_density, density);
            }
            LayerConfig::Vinyl {
                level,
                hiss,
                crackle,
                pops,
                ..
            } => {
                set_bool(setter, &p.vinyl_on, true);
                set_float(setter, &p.vinyl_level, level);
                set_float(setter, &p.vinyl_hiss, hiss);
                set_float(setter, &p.vinyl_crackle, crackle);
                set_float(setter, &p.vinyl_pops, pops);
            }
            LayerConfig::Fireplace { level, crackle, .. } => {
                set_bool(setter, &p.fire_on, true);
                set_float(setter, &p.fire_level, level);
                set_float(setter, &p.fire_crackle, crackle);
            }
            LayerConfig::Tape {
                level,
                hiss,
                hum_level,
                ..
            } => {
                set_bool(setter, &p.tape_on, true);
                set_float(setter, &p.tape_level, level);
                set_float(setter, &p.tape_hiss, hiss);
                set_float(setter, &p.tape_hum, hum_level);
            }
            LayerConfig::Wind {
                level,
                speed,
                gusts,
                ..
            } => {
                set_bool(setter, &p.wind_on, true);
                set_float(setter, &p.wind_level, level);
                set_float(setter, &p.wind_speed, speed);
                set_float(setter, &p.wind_gusts, gusts);
            }
            LayerConfig::Ocean {
                level,
                wave_period_sec,
                foam,
                ..
            } => {
                set_bool(setter, &p.ocean_on, true);
                set_float(setter, &p.ocean_level, level);
                set_float(setter, &p.ocean_period, wave_period_sec);
                set_float(setter, &p.ocean_foam, foam);
            }
            LayerConfig::Binaural {
                level,
                carrier_hz,
                beat_hz,
                warmth,
                drift,
                sway,
                ..
            } => {
                set_bool(setter, &p.bin_on, true);
                set_float(setter, &p.bin_level, level);
                set_float(setter, &p.bin_carrier_hz, carrier_hz);
                set_float(setter, &p.bin_beat_hz, beat_hz);
                set_float(setter, &p.bin_warmth, warmth);
                set_float(setter, &p.bin_drift, drift);
                set_float(setter, &p.bin_sway, sway);
            }
        }
    }
    Ok((preset.name, seed))
}

fn export_preset(p: &SoundbedParams, seed: u64) -> Preset {
    let mut layers = Vec::new();
    if p.rain_on.value() {
        layers.push(LayerConfig::Rain {
            level: p.rain_level.value(),
            intensity: p.rain_intensity.value(),
            density: p.rain_density.value(),
            surface: RainSurface::Glass,
            swell: 0.5,
        });
    }
    if p.vinyl_on.value() {
        layers.push(LayerConfig::Vinyl {
            level: p.vinyl_level.value(),
            hiss: p.vinyl_hiss.value(),
            crackle: p.vinyl_crackle.value(),
            pops: p.vinyl_pops.value(),
            rumble: 0.5,
            rpm: VinylRpm::Rpm33,
        });
    }
    if p.fire_on.value() {
        layers.push(LayerConfig::Fireplace {
            level: p.fire_level.value(),
            rumble: 0.7,
            flames: 0.65,
            crackle: p.fire_crackle.value(),
        });
    }
    if p.tape_on.value() {
        layers.push(LayerConfig::Tape {
            level: p.tape_level.value(),
            hiss: p.tape_hiss.value(),
            hum_hz: 50.0,
            hum_level: p.tape_hum.value(),
            warmth: 0.65,
            flutter: 0.25,
        });
    }
    if p.wind_on.value() {
        layers.push(LayerConfig::Wind {
            level: p.wind_level.value(),
            speed: p.wind_speed.value(),
            gusts: p.wind_gusts.value(),
            whistle: 0.2,
        });
    }
    if p.ocean_on.value() {
        layers.push(LayerConfig::Ocean {
            level: p.ocean_level.value(),
            wave_period_sec: p.ocean_period.value(),
            foam: p.ocean_foam.value(),
            depth: 0.55,
        });
    }
    if p.bin_on.value() {
        layers.push(LayerConfig::Binaural {
            level: p.bin_level.value(),
            carrier_hz: p.bin_carrier_hz.value(),
            beat_hz: p.bin_beat_hz.value(),
            beat_end_hz: None,
            warmth: p.bin_warmth.value(),
            drift: p.bin_drift.value(),
            sway: p.bin_sway.value(),
        });
    }
    Preset {
        schema_version: SCHEMA_VERSION,
        name: "Custom Plugin Preset".to_string(),
        description: "Saved from the Soundbed CLAP/VST3 plugin.".to_string(),
        frequency_info: String::new(),
        seed,
        gain_db: p.gain_db.value(),
        softness: p.softness.value(),
        width: p.width.value(),
        room: p.room.value(),
        air: p.air.value(),
        fade_in_ms: 250.0,
        fade_out_ms: 500.0,
        layers,
    }
}

fn set_float(setter: &ParamSetter, param: &FloatParam, value: f32) {
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

fn set_bool(setter: &ParamSetter, param: &BoolParam, value: bool) {
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

impl ClapPlugin for SoundbedPlugin {
    const CLAP_ID: &'static str = "com.shimco.soundbed";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Procedural ambient, lo-fi, and evolving binaural sound bed generator");
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Synthesizer,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for SoundbedPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"ShimcoSoundbed01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[
        Vst3SubCategory::Instrument,
        Vst3SubCategory::Synth,
        Vst3SubCategory::Stereo,
    ];
}

nih_export_clap!(SoundbedPlugin);
nih_export_vst3!(SoundbedPlugin);
