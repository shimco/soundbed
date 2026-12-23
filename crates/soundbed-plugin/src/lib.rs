//! CLAP + VST3 plugin wrapper for the `soundbed-core` procedural DSP engine.
//!
//! Single active sound per instance (stack multiple tracks in your DAW for independent
//! EQ, panning, faders, and reverb sends). Click tabs to pick a sound family and click
//! any built-in variation inside the tab to audition it instantly.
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

const BG_DARK: egui::Color32 = egui::Color32::from_rgb(20, 22, 26);
const CARD_BG: egui::Color32 = egui::Color32::from_rgb(29, 32, 38);
const BORDER: egui::Color32 = egui::Color32::from_rgb(48, 53, 62);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(110, 181, 160);
const TEXT_PRIMARY: egui::Color32 = egui::Color32::from_rgb(232, 235, 240);
const TEXT_MUTED: egui::Color32 = egui::Color32::from_rgb(138, 146, 158);

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug)]
enum SoundMode {
    #[id = "rain"]
    #[name = "Rain"]
    Rain,
    #[id = "vinyl"]
    #[name = "Vinyl"]
    Vinyl,
    #[id = "fire"]
    #[name = "Fireplace"]
    Fireplace,
    #[id = "tape"]
    #[name = "Tape"]
    Tape,
    #[id = "wind"]
    #[name = "Wind"]
    Wind,
    #[id = "ocean"]
    #[name = "Ocean"]
    Ocean,
    #[id = "binaural"]
    #[name = "Binaural"]
    Binaural,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug)]
enum SurfaceParam {
    #[id = "glass"]
    #[name = "Glass"]
    Glass,
    #[id = "leaves"]
    #[name = "Leaves"]
    Leaves,
    #[id = "tin"]
    #[name = "Tin Roof"]
    Tin,
    #[id = "concrete"]
    #[name = "Concrete"]
    Concrete,
}

impl From<SurfaceParam> for RainSurface {
    fn from(s: SurfaceParam) -> Self {
        match s {
            SurfaceParam::Glass => RainSurface::Glass,
            SurfaceParam::Leaves => RainSurface::Leaves,
            SurfaceParam::Tin => RainSurface::Tin,
            SurfaceParam::Concrete => RainSurface::Concrete,
        }
    }
}

impl From<RainSurface> for SurfaceParam {
    fn from(s: RainSurface) -> Self {
        match s {
            RainSurface::Glass => SurfaceParam::Glass,
            RainSurface::Leaves => SurfaceParam::Leaves,
            RainSurface::Tin => SurfaceParam::Tin,
            RainSurface::Concrete => SurfaceParam::Concrete,
        }
    }
}

fn binaural_band_label(beat_hz: f32) -> &'static str {
    if beat_hz < 4.0 {
        "Delta (0.5–4 Hz · deep sleep & stillness)"
    } else if (beat_hz - 7.83).abs() < 0.25 {
        "Schumann (7.83 Hz · grounding & flow)"
    } else if beat_hz < 8.0 {
        "Theta (4–8 Hz · meditation & creativity)"
    } else if beat_hz < 12.0 {
        "Alpha (8–12 Hz · relaxed focus)"
    } else if beat_hz < 18.0 {
        "SMR / Low Beta (12–18 Hz · calm alertness)"
    } else {
        "Beta (18–40 Hz · active concentration)"
    }
}

#[derive(Params)]
struct SoundbedParams {
    #[persist = "editor-state"]
    editor_state: Arc<EguiState>,

    #[id = "mode"]
    pub mode: EnumParam<SoundMode>,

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
    #[id = "rn_srf"]
    pub rain_surface: EnumParam<SurfaceParam>,
    #[id = "rn_lvl"]
    pub rain_level: FloatParam,
    #[id = "rn_int"]
    pub rain_intensity: FloatParam,
    #[id = "rn_den"]
    pub rain_density: FloatParam,
    #[id = "rn_swl"]
    pub rain_swell: FloatParam,

    // Vinyl
    #[id = "vn_lvl"]
    pub vinyl_level: FloatParam,
    #[id = "vn_his"]
    pub vinyl_hiss: FloatParam,
    #[id = "vn_crk"]
    pub vinyl_crackle: FloatParam,
    #[id = "vn_pop"]
    pub vinyl_pops: FloatParam,
    #[id = "vn_rmb"]
    pub vinyl_rumble: FloatParam,

    // Fireplace
    #[id = "fp_lvl"]
    pub fire_level: FloatParam,
    #[id = "fp_rmb"]
    pub fire_rumble: FloatParam,
    #[id = "fp_flm"]
    pub fire_flames: FloatParam,
    #[id = "fp_crk"]
    pub fire_crackle: FloatParam,

    // Tape
    #[id = "tp_lvl"]
    pub tape_level: FloatParam,
    #[id = "tp_his"]
    pub tape_hiss: FloatParam,
    #[id = "tp_hum"]
    pub tape_hum: FloatParam,
    #[id = "tp_flt"]
    pub tape_flutter: FloatParam,

    // Wind
    #[id = "wn_lvl"]
    pub wind_level: FloatParam,
    #[id = "wn_spd"]
    pub wind_speed: FloatParam,
    #[id = "wn_gst"]
    pub wind_gusts: FloatParam,
    #[id = "wn_wht"]
    pub wind_whistle: FloatParam,

    // Ocean
    #[id = "oc_lvl"]
    pub ocean_level: FloatParam,
    #[id = "oc_per"]
    pub ocean_period: FloatParam,
    #[id = "oc_fom"]
    pub ocean_foam: FloatParam,
    #[id = "oc_dpt"]
    pub ocean_depth: FloatParam,

    // Binaural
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
        let unit = |name: &str, def: f32| {
            FloatParam::new(name, def, FloatRange::Linear { min: 0.0, max: 1.0 })
        };
        let lvl = |name: &str, def: f32| {
            FloatParam::new(name, def, FloatRange::Linear { min: 0.0, max: 1.2 })
        };
        Self {
            editor_state: EguiState::from_size(720, 440),
            mode: EnumParam::new("Sound", SoundMode::Rain),

            gain_db: FloatParam::new(
                "Gain",
                -3.0,
                FloatRange::Linear {
                    min: -36.0,
                    max: 6.0,
                },
            )
            .with_unit(" dB"),
            softness: unit("Softness", 0.35),
            width: unit("Width", 0.85),
            room: unit("Room", 0.25),
            air: unit("Air", 0.15),

            rain_surface: EnumParam::new("Surface", SurfaceParam::Glass),
            rain_level: lvl("Rain Level", 0.85),
            rain_intensity: unit("Rain Intensity", 0.55),
            rain_density: unit("Rain Density", 0.6),
            rain_swell: unit("Rain Swell", 0.5),

            vinyl_level: lvl("Vinyl Level", 0.85),
            vinyl_hiss: unit("Vinyl Hiss", 0.55),
            vinyl_crackle: unit("Vinyl Crackle", 0.6),
            vinyl_pops: unit("Vinyl Pops", 0.45),
            vinyl_rumble: unit("Vinyl Rumble", 0.5),

            fire_level: lvl("Fire Level", 0.9),
            fire_rumble: unit("Fire Rumble", 0.72),
            fire_flames: unit("Fire Flames", 0.65),
            fire_crackle: unit("Fire Crackle", 0.6),

            tape_level: lvl("Tape Level", 0.8),
            tape_hiss: unit("Tape Hiss", 0.6),
            tape_hum: unit("Tape Hum", 0.12),
            tape_flutter: unit("Tape Flutter", 0.25),

            wind_level: lvl("Wind Level", 0.85),
            wind_speed: unit("Wind Speed", 0.55),
            wind_gusts: unit("Wind Gusts", 0.7),
            wind_whistle: unit("Wind Whistle", 0.2),

            ocean_level: lvl("Ocean Level", 0.9),
            ocean_period: FloatParam::new(
                "Ocean Period",
                8.5,
                FloatRange::Linear {
                    min: 3.0,
                    max: 16.0,
                },
            )
            .with_unit(" s"),
            ocean_foam: unit("Ocean Foam", 0.6),
            ocean_depth: unit("Ocean Depth", 0.55),

            bin_level: lvl("Binaural Level", 0.8),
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
            bin_warmth: unit("Warmth", 0.55),
            bin_drift: unit("Drift", 0.45),
            bin_sway: unit("Sway", 0.3),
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
                0.85,
                0.55,
                0.6,
                RainSurface::Glass,
                0.5,
            ),
            vinyl: VinylLayer::new(
                sr,
                root.derive(2).next_u64(),
                0.85,
                0.55,
                0.6,
                0.45,
                0.5,
                VinylRpm::Rpm33,
            ),
            fire: FireplaceLayer::new(sr, root.derive(3).next_u64(), 0.9, 0.72, 0.65, 0.6),
            tape: TapeLayer::new(
                sr,
                root.derive(4).next_u64(),
                0.8,
                0.6,
                50.0,
                0.12,
                0.65,
                0.25,
            ),
            wind: WindLayer::new(sr, root.derive(5).next_u64(), 0.85, 0.55, 0.7, 0.2),
            ocean: OceanLayer::new(sr, root.derive(6).next_u64(), 0.9, 8.5, 0.6, 0.55),
            binaural: BinauralLayer::new(
                sr,
                root.derive(7).next_u64(),
                0.8,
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
                status: "Tip: use multiple tracks to stack sounds with independent EQ & reverb."
                    .to_string(),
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
        let mode = p.mode.value();
        let master_gain = db_to_gain(p.gain_db.value());
        let width = p.width.value();
        let room_amt = p.room.value();
        let air_amt = p.air.value();
        let base_cut = 18_000.0 * (1200.0_f32 / 18_000.0).powf(p.softness.value().clamp(0.0, 1.0));

        match mode {
            SoundMode::Rain => self.rack.rain.set_params(
                p.rain_level.value(),
                p.rain_intensity.value(),
                p.rain_density.value(),
                p.rain_swell.value(),
                p.rain_surface.value().into(),
            ),
            SoundMode::Vinyl => self.rack.vinyl.set_params(
                p.vinyl_level.value(),
                p.vinyl_hiss.value(),
                p.vinyl_crackle.value(),
                p.vinyl_pops.value(),
                p.vinyl_rumble.value(),
            ),
            SoundMode::Fireplace => self.rack.fire.set_params(
                p.fire_level.value(),
                p.fire_rumble.value(),
                p.fire_flames.value(),
                p.fire_crackle.value(),
            ),
            SoundMode::Tape => self.rack.tape.set_params(
                p.tape_level.value(),
                p.tape_hiss.value(),
                p.tape_hum.value(),
                p.tape_flutter.value(),
            ),
            SoundMode::Wind => self.rack.wind.set_params(
                p.wind_level.value(),
                p.wind_speed.value(),
                p.wind_gusts.value(),
                p.wind_whistle.value(),
            ),
            SoundMode::Ocean => self.rack.ocean.set_params(
                p.ocean_level.value(),
                p.ocean_period.value(),
                p.ocean_foam.value(),
                p.ocean_depth.value(),
            ),
            SoundMode::Binaural => self.rack.binaural.set_params(
                p.bin_level.value(),
                p.bin_carrier_hz.value(),
                p.bin_beat_hz.value(),
                p.bin_warmth.value(),
                p.bin_drift.value(),
                p.bin_sway.value(),
            ),
        }

        let sr = self.rack.sr as f64;
        for channel_samples in buffer.iter_samples() {
            let idx = self.rack.frame_index;
            let t = idx as f64 / sr;
            let progress = ((t % 180.0) / 180.0) as f32;
            self.rack.frame_index = idx.wrapping_add(1);

            let (mut l, mut r) = match mode {
                SoundMode::Rain => self.rack.rain.process(t, width),
                SoundMode::Vinyl => self.rack.vinyl.process(t, width),
                SoundMode::Fireplace => self.rack.fire.process(t, width),
                SoundMode::Tape => self.rack.tape.process(t, width),
                SoundMode::Wind => self.rack.wind.process(t, width),
                SoundMode::Ocean => self.rack.ocean.process(t, width),
                SoundMode::Binaural => self.rack.binaural.process(t, progress),
            };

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
                    egui::RichText::new("Background textures, lo-fi beds & binaural drones")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(6.0);
                    ui.hyperlink_to(
                        egui::RichText::new("github.com/shimco/soundbed")
                            .size(11.0)
                            .color(ACCENT),
                        SoundbedPlugin::URL,
                    );
                });
            });
            ui.add_space(8.0);

            // Tab bar: select one active sound per plugin instance
            let active_mode = p.mode.value();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (mode, label) in [
                    (SoundMode::Rain, "Rain"),
                    (SoundMode::Vinyl, "Vinyl"),
                    (SoundMode::Fireplace, "Fireplace"),
                    (SoundMode::Tape, "Tape"),
                    (SoundMode::Wind, "Wind"),
                    (SoundMode::Ocean, "Ocean"),
                    (SoundMode::Binaural, "Binaural"),
                ] {
                    let selected = active_mode == mode;
                    let fill = if selected {
                        ACCENT.linear_multiply(0.24)
                    } else {
                        CARD_BG
                    };
                    let stroke = if selected {
                        egui::Stroke::new(1.0_f32, ACCENT)
                    } else {
                        egui::Stroke::new(1.0_f32, BORDER)
                    };
                    let text_col = if selected { TEXT_PRIMARY } else { TEXT_MUTED };
                    let btn =
                        egui::Button::new(egui::RichText::new(label).size(12.0).color(text_col))
                            .fill(fill)
                            .stroke(stroke)
                            .corner_radius(5.0)
                            .min_size(egui::vec2(84.0, 28.0));
                    if ui.add(btn).clicked() {
                        setter.begin_set_parameter(&p.mode);
                        setter.set_parameter(&p.mode, mode);
                        setter.end_set_parameter(&p.mode);
                    }
                }
            });
            ui.add_space(10.0);

            // Active sound card (clickable presets + description/Hz + knobs)
            egui::Frame::new()
                .fill(CARD_BG)
                .stroke(egui::Stroke::new(1.0_f32, ACCENT.linear_multiply(0.55)))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.set_min_height(190.0);
                    match active_mode {
                        SoundMode::Rain => draw_rain_tab(ui, setter, p),
                        SoundMode::Vinyl => draw_vinyl_tab(ui, setter, p),
                        SoundMode::Fireplace => draw_fire_tab(ui, setter, p),
                        SoundMode::Tape => draw_tape_tab(ui, setter, p),
                        SoundMode::Wind => draw_wind_tab(ui, setter, p),
                        SoundMode::Ocean => draw_ocean_tab(ui, setter, p),
                        SoundMode::Binaural => draw_binaural_tab(ui, setter, p),
                    }
                });
            ui.add_space(10.0);

            // Master knob strip
            egui::Frame::new()
                .fill(CARD_BG)
                .stroke(egui::Stroke::new(1.0_f32, BORDER))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(14, 8))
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
            ui.add_space(8.0);

            // Footer JSON preset bar
            if let Ok(mut st) = ui_state.lock() {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Preset").color(TEXT_MUTED).size(12.0));
                    let path_width = (ui.available_width() - 210.0).max(160.0);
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
                ui.label(egui::RichText::new(&st.status).size(10.5).color(TEXT_MUTED));
            }
        });
}

fn chip(ui: &mut egui::Ui, label: &str) -> bool {
    let btn = egui::Button::new(egui::RichText::new(label).size(11.0).color(TEXT_PRIMARY))
        .fill(egui::Color32::from_rgb(38, 43, 51))
        .stroke(egui::Stroke::new(1.0_f32, BORDER))
        .corner_radius(4.0);
    ui.add(btn).clicked()
}

fn tab_header(ui: &mut egui::Ui, title: &str, desc: &str) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title)
                .size(14.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.add_space(6.0);
        ui.label(egui::RichText::new(desc).size(11.0).color(TEXT_MUTED));
    });
    ui.add_space(8.0);
}

fn draw_rain_tab(ui: &mut egui::Ui, setter: &ParamSetter, p: &SoundbedParams) {
    tab_header(
        ui,
        "Rain",
        "Wash 280 Hz–4.6 kHz · filtered-noise droplets tuned to surface acoustics",
    );
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (label, srf, int, den, swl, soft, room) in [
            (
                "Light Glass",
                SurfaceParam::Glass,
                0.35,
                0.45,
                0.4,
                0.38,
                0.25,
            ),
            (
                "Heavy Window",
                SurfaceParam::Glass,
                0.8,
                0.85,
                0.65,
                0.28,
                0.3,
            ),
            (
                "Forest Leaves",
                SurfaceParam::Leaves,
                0.5,
                0.65,
                0.5,
                0.35,
                0.2,
            ),
            ("Tin Roof", SurfaceParam::Tin, 0.65, 0.78, 0.45, 0.22, 0.35),
            (
                "City Concrete",
                SurfaceParam::Concrete,
                0.6,
                0.55,
                0.35,
                0.42,
                0.15,
            ),
            (
                "Soft Drizzle",
                SurfaceParam::Leaves,
                0.25,
                0.3,
                0.3,
                0.48,
                0.18,
            ),
        ] {
            if chip(ui, label) {
                set_enum(setter, &p.rain_surface, srf);
                set_float(setter, &p.rain_intensity, int);
                set_float(setter, &p.rain_density, den);
                set_float(setter, &p.rain_swell, swl);
                set_float(setter, &p.softness, soft);
                set_float(setter, &p.room, room);
            }
        }
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        rotary_knob(ui, setter, "LEVEL", &p.rain_level);
        rotary_knob(ui, setter, "INTENSITY", &p.rain_intensity);
        rotary_knob(ui, setter, "DENSITY", &p.rain_density);
        rotary_knob(ui, setter, "SWELL", &p.rain_swell);
    });
}

fn draw_vinyl_tab(ui: &mut egui::Ui, setter: &ParamSetter, p: &SoundbedParams) {
    tab_header(
        ui,
        "Vinyl (33⅓ RPM)",
        ">700 Hz stylus hiss · <65 Hz rumble · periodic dust ticks & soft pops",
    );
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (label, hiss, crk, pops, rmb) in [
            ("Warm 33⅓", 0.55, 0.6, 0.45, 0.5),
            ("Dusty Crate", 0.65, 0.85, 0.72, 0.65),
            ("Subtle Hiss", 0.45, 0.22, 0.12, 0.35),
            ("Clean Studio", 0.3, 0.15, 0.08, 0.2),
        ] {
            if chip(ui, label) {
                set_float(setter, &p.vinyl_hiss, hiss);
                set_float(setter, &p.vinyl_crackle, crk);
                set_float(setter, &p.vinyl_pops, pops);
                set_float(setter, &p.vinyl_rumble, rmb);
            }
        }
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        rotary_knob(ui, setter, "LEVEL", &p.vinyl_level);
        rotary_knob(ui, setter, "HISS", &p.vinyl_hiss);
        rotary_knob(ui, setter, "CRACKLE", &p.vinyl_crackle);
        rotary_knob(ui, setter, "POPS", &p.vinyl_pops);
        rotary_knob(ui, setter, "RUMBLE", &p.vinyl_rumble);
    });
}

fn draw_fire_tab(ui: &mut egui::Ui, setter: &ParamSetter, p: &SoundbedParams) {
    tab_header(
        ui,
        "Fireplace",
        "<165 Hz hearth rumble · 210–550 Hz flames · clustered woody snaps",
    );
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (label, rmb, flm, crk, room) in [
            ("Cozy Hearth", 0.72, 0.65, 0.6, 0.35),
            ("Quiet Embers", 0.45, 0.3, 0.38, 0.25),
            ("Roaring Logs", 0.95, 0.9, 0.75, 0.4),
            ("Night Campfire", 0.35, 0.55, 0.8, 0.05),
        ] {
            if chip(ui, label) {
                set_float(setter, &p.fire_rumble, rmb);
                set_float(setter, &p.fire_flames, flm);
                set_float(setter, &p.fire_crackle, crk);
                set_float(setter, &p.room, room);
            }
        }
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        rotary_knob(ui, setter, "LEVEL", &p.fire_level);
        rotary_knob(ui, setter, "RUMBLE", &p.fire_rumble);
        rotary_knob(ui, setter, "FLAMES", &p.fire_flames);
        rotary_knob(ui, setter, "CRACKLE", &p.fire_crackle);
    });
}

fn draw_tape_tab(ui: &mut egui::Ui, setter: &ParamSetter, p: &SoundbedParams) {
    tab_header(
        ui,
        "Tape & Room Tone",
        "95 Hz–5 kHz analog hiss · faint 50 Hz mains hum · subtle flutter drift",
    );
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (label, hiss, hum, flt, soft) in [
            ("Quiet Room", 0.45, 0.0, 0.1, 0.52),
            ("Cassette Hiss", 0.78, 0.08, 0.45, 0.32),
            ("Warm Studio Tape", 0.58, 0.18, 0.25, 0.4),
            ("Late Night Amp", 0.4, 0.5, 0.35, 0.45),
        ] {
            if chip(ui, label) {
                set_float(setter, &p.tape_hiss, hiss);
                set_float(setter, &p.tape_hum, hum);
                set_float(setter, &p.tape_flutter, flt);
                set_float(setter, &p.softness, soft);
            }
        }
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        rotary_knob(ui, setter, "LEVEL", &p.tape_level);
        rotary_knob(ui, setter, "HISS", &p.tape_hiss);
        rotary_knob(ui, setter, "HUM", &p.tape_hum);
        rotary_knob(ui, setter, "FLUTTER", &p.tape_flutter);
    });
}

fn draw_wind_tab(ui: &mut egui::Ui, setter: &ParamSetter, p: &SoundbedParams) {
    tab_header(
        ui,
        "Wind",
        "140–980 Hz drifting bandpass turbulence & optional whistling resonance",
    );
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (label, spd, gst, wht) in [
            ("Gentle Breeze", 0.28, 0.35, 0.0),
            ("Night Gusts", 0.55, 0.75, 0.22),
            ("Howling Ridge", 0.85, 0.9, 0.65),
            ("Soft Pines", 0.42, 0.5, 0.08),
        ] {
            if chip(ui, label) {
                set_float(setter, &p.wind_speed, spd);
                set_float(setter, &p.wind_gusts, gst);
                set_float(setter, &p.wind_whistle, wht);
            }
        }
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        rotary_knob(ui, setter, "LEVEL", &p.wind_level);
        rotary_knob(ui, setter, "SPEED", &p.wind_speed);
        rotary_knob(ui, setter, "GUSTS", &p.wind_gusts);
        rotary_knob(ui, setter, "WHISTLE", &p.wind_whistle);
    });
}

fn draw_ocean_tab(ui: &mut egui::Ui, setter: &ParamSetter, p: &SoundbedParams) {
    tab_header(
        ui,
        "Ocean Surf",
        "<1.3 kHz incommensurate rolling swells · >1.2 kHz receding foam hiss",
    );
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (label, per, foam, dpt) in [
            ("Calm Night", 8.5, 0.6, 0.55),
            ("Deep Swell", 12.0, 0.35, 0.85),
            ("Foamy Shore", 6.0, 0.9, 0.35),
            ("Distant Tide", 10.5, 0.45, 0.7),
        ] {
            if chip(ui, label) {
                set_float(setter, &p.ocean_period, per);
                set_float(setter, &p.ocean_foam, foam);
                set_float(setter, &p.ocean_depth, dpt);
            }
        }
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        rotary_knob(ui, setter, "LEVEL", &p.ocean_level);
        rotary_knob(ui, setter, "PERIOD", &p.ocean_period);
        rotary_knob(ui, setter, "FOAM", &p.ocean_foam);
        rotary_knob(ui, setter, "DEPTH", &p.ocean_depth);
    });
}

fn draw_binaural_tab(ui: &mut egui::Ui, setter: &ParamSetter, p: &SoundbedParams) {
    let band = binaural_band_label(p.bin_beat_hz.value());
    let desc = format!("{band} · headphones required for binaural effect");
    tab_header(ui, "Binaural Beats", &desc);

    // Top 10 binaural presets
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (label, carrier, beat) in [
            ("Delta Sleep 2 Hz", 136.1, 2.0),
            ("Delta Rest 3 Hz", 174.0, 3.0),
            ("Theta Meditate 4.5 Hz", 136.1, 4.5),
            ("Theta Create 6 Hz", 174.0, 6.0),
            ("Theta Dream 7 Hz", 194.0, 7.0),
            ("Schumann 7.83 Hz", 220.0, 7.83),
            ("Alpha Calm 9 Hz", 256.0, 9.0),
            ("Alpha Focus 10 Hz", 256.0, 10.0),
            ("SMR Alert 14 Hz", 288.0, 14.0),
            ("Beta Active 18 Hz", 320.0, 18.0),
        ] {
            if chip(ui, label) {
                set_float(setter, &p.bin_carrier_hz, carrier);
                set_float(setter, &p.bin_beat_hz, beat);
                set_float(setter, &p.room, 0.0);
                set_float(setter, &p.air, 0.0);
            }
        }
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        rotary_knob(ui, setter, "LEVEL", &p.bin_level);
        rotary_knob(ui, setter, "CARRIER", &p.bin_carrier_hz);
        rotary_knob(ui, setter, "BEAT", &p.bin_beat_hz);
        rotary_knob(ui, setter, "WARMTH", &p.bin_warmth);
        rotary_knob(ui, setter, "DRIFT", &p.bin_drift);
        rotary_knob(ui, setter, "SWAY", &p.bin_sway);
    });
}

/// Compact vertical-drag rotary knob drawn purely with `egui::Painter` (zero extra deps).
fn rotary_knob(ui: &mut egui::Ui, setter: &ParamSetter, label: &str, param: &FloatParam) {
    let size = 34.0;
    let cell_w = 72.0;
    let cell_h = 68.0;
    let mut val = param.modulated_normalized_value();

    ui.allocate_ui_with_layout(
        egui::vec2(cell_w, cell_h),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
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

            draw_arc(
                painter,
                center,
                radius,
                start_angle,
                start_angle + sweep,
                egui::Stroke::new(3.0_f32, egui::Color32::from_rgb(56, 62, 72)),
            );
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
            painter.circle_filled(center, radius * 0.72, egui::Color32::from_rgb(42, 46, 54));
            let tip = center + egui::vec2(end_angle.cos(), end_angle.sin()) * (radius * 0.62);
            painter.line_segment([center, tip], egui::Stroke::new(2.0_f32, TEXT_PRIMARY));

            ui.label(egui::RichText::new(label).size(9.5).color(TEXT_MUTED));
            ui.label(
                egui::RichText::new(fmt_value(param))
                    .size(10.5)
                    .color(TEXT_PRIMARY),
            );
        },
    );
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

    if let Some(first) = preset.layers.first() {
        match *first {
            LayerConfig::Rain {
                level,
                intensity,
                density,
                surface,
                swell,
            } => {
                set_enum(setter, &p.mode, SoundMode::Rain);
                set_enum(setter, &p.rain_surface, surface.into());
                set_float(setter, &p.rain_level, level);
                set_float(setter, &p.rain_intensity, intensity);
                set_float(setter, &p.rain_density, density);
                set_float(setter, &p.rain_swell, swell);
            }
            LayerConfig::Vinyl {
                level,
                hiss,
                crackle,
                pops,
                rumble,
                ..
            } => {
                set_enum(setter, &p.mode, SoundMode::Vinyl);
                set_float(setter, &p.vinyl_level, level);
                set_float(setter, &p.vinyl_hiss, hiss);
                set_float(setter, &p.vinyl_crackle, crackle);
                set_float(setter, &p.vinyl_pops, pops);
                set_float(setter, &p.vinyl_rumble, rumble);
            }
            LayerConfig::Fireplace {
                level,
                rumble,
                flames,
                crackle,
            } => {
                set_enum(setter, &p.mode, SoundMode::Fireplace);
                set_float(setter, &p.fire_level, level);
                set_float(setter, &p.fire_rumble, rumble);
                set_float(setter, &p.fire_flames, flames);
                set_float(setter, &p.fire_crackle, crackle);
            }
            LayerConfig::Tape {
                level,
                hiss,
                hum_level,
                flutter,
                ..
            } => {
                set_enum(setter, &p.mode, SoundMode::Tape);
                set_float(setter, &p.tape_level, level);
                set_float(setter, &p.tape_hiss, hiss);
                set_float(setter, &p.tape_hum, hum_level);
                set_float(setter, &p.tape_flutter, flutter);
            }
            LayerConfig::Wind {
                level,
                speed,
                gusts,
                whistle,
            } => {
                set_enum(setter, &p.mode, SoundMode::Wind);
                set_float(setter, &p.wind_level, level);
                set_float(setter, &p.wind_speed, speed);
                set_float(setter, &p.wind_gusts, gusts);
                set_float(setter, &p.wind_whistle, whistle);
            }
            LayerConfig::Ocean {
                level,
                wave_period_sec,
                foam,
                depth,
            } => {
                set_enum(setter, &p.mode, SoundMode::Ocean);
                set_float(setter, &p.ocean_level, level);
                set_float(setter, &p.ocean_period, wave_period_sec);
                set_float(setter, &p.ocean_foam, foam);
                set_float(setter, &p.ocean_depth, depth);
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
                set_enum(setter, &p.mode, SoundMode::Binaural);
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
    let layer = match p.mode.value() {
        SoundMode::Rain => LayerConfig::Rain {
            level: p.rain_level.value(),
            intensity: p.rain_intensity.value(),
            density: p.rain_density.value(),
            surface: p.rain_surface.value().into(),
            swell: p.rain_swell.value(),
        },
        SoundMode::Vinyl => LayerConfig::Vinyl {
            level: p.vinyl_level.value(),
            hiss: p.vinyl_hiss.value(),
            crackle: p.vinyl_crackle.value(),
            pops: p.vinyl_pops.value(),
            rumble: p.vinyl_rumble.value(),
            rpm: VinylRpm::Rpm33,
        },
        SoundMode::Fireplace => LayerConfig::Fireplace {
            level: p.fire_level.value(),
            rumble: p.fire_rumble.value(),
            flames: p.fire_flames.value(),
            crackle: p.fire_crackle.value(),
        },
        SoundMode::Tape => LayerConfig::Tape {
            level: p.tape_level.value(),
            hiss: p.tape_hiss.value(),
            hum_hz: 50.0,
            hum_level: p.tape_hum.value(),
            warmth: 0.65,
            flutter: p.tape_flutter.value(),
        },
        SoundMode::Wind => LayerConfig::Wind {
            level: p.wind_level.value(),
            speed: p.wind_speed.value(),
            gusts: p.wind_gusts.value(),
            whistle: p.wind_whistle.value(),
        },
        SoundMode::Ocean => LayerConfig::Ocean {
            level: p.ocean_level.value(),
            wave_period_sec: p.ocean_period.value(),
            foam: p.ocean_foam.value(),
            depth: p.ocean_depth.value(),
        },
        SoundMode::Binaural => LayerConfig::Binaural {
            level: p.bin_level.value(),
            carrier_hz: p.bin_carrier_hz.value(),
            beat_hz: p.bin_beat_hz.value(),
            beat_end_hz: None,
            warmth: p.bin_warmth.value(),
            drift: p.bin_drift.value(),
            sway: p.bin_sway.value(),
        },
    };
    Preset {
        schema_version: SCHEMA_VERSION,
        name: format!("Soundbed {:?}", p.mode.value()),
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
        layers: vec![layer],
    }
}

fn set_float(setter: &ParamSetter, param: &FloatParam, value: f32) {
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

fn set_enum<T: Enum + PartialEq>(setter: &ParamSetter, param: &EnumParam<T>, value: T) {
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

impl ClapPlugin for SoundbedPlugin {
    const CLAP_ID: &'static str = "com.shimco.soundbed";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Background textures, lo-fi beds, and evolving binaural drones");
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
