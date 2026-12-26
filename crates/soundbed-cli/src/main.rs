//! Headless CLI renderer for `soundbed` procedural ambient & lo-fi sound beds.

mod mcp;

use clap::{Parser, Subcommand, ValueEnum};
use hound::{SampleFormat, WavSpec, WavWriter};
use serde::Serialize;
use soundbed_core::preset::Preset;
use soundbed_core::Engine;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "soundbed",
    version,
    about = "Procedural ambient & lo-fi sound bed generator (zero bundled WAVs)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Render a .json preset to a stereo WAV file.
    Render {
        /// Path to the preset JSON file.
        preset: PathBuf,
        /// Output WAV file path.
        output: PathBuf,
        /// Duration in seconds.
        #[arg(long, default_value_t = 15.0)]
        duration: f64,
        /// Sample rate in Hz.
        #[arg(long, default_value_t = 48_000)]
        sample_rate: u32,
        /// Override preset seed for deterministic variations.
        #[arg(long)]
        seed: Option<u64>,
        /// Output WAV bit depth.
        #[arg(long, value_enum, default_value_t = BitDepth::Int24)]
        bit_depth: BitDepth,
        /// Override fade-in duration in ms.
        #[arg(long)]
        fade_in_ms: Option<f32>,
        /// Override fade-out duration in ms.
        #[arg(long)]
        fade_out_ms: Option<f32>,
        /// Emit machine-readable JSON metadata to stdout.
        #[arg(long)]
        json: bool,
    },
    /// Inspect, list, or create preset JSON files.
    Preset {
        #[command(subcommand)]
        action: PresetCommands,
    },
    /// Serve MCP (JSON-RPC 2.0) over stdin and stdout.
    Mcp,
}

#[derive(Subcommand)]
enum PresetCommands {
    /// Write a default starter preset JSON file.
    Init {
        /// Destination JSON path.
        path: PathBuf,
    },
    /// Validate and print a preset JSON file.
    Show {
        /// Preset JSON path.
        path: PathBuf,
    },
    /// List preset JSON files in a directory (auto-detects Homebrew pkgshare when omitted).
    List {
        /// Directory to scan.
        dir: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum BitDepth {
    #[value(name = "16")]
    Int16,
    #[value(name = "24")]
    Int24,
    #[value(name = "32f")]
    Float32,
}

impl BitDepth {
    pub(crate) fn as_label(self) -> &'static str {
        match self {
            BitDepth::Int16 => "16-bit int",
            BitDepth::Int24 => "24-bit int",
            BitDepth::Float32 => "32-bit float",
        }
    }
}

#[derive(Serialize)]
pub(crate) struct RenderReport {
    pub(crate) preset: String,
    pub(crate) preset_name: String,
    pub(crate) output: String,
    pub(crate) bit_depth: String,
    pub(crate) sample_rate: u32,
    pub(crate) channels: u16,
    pub(crate) frames: usize,
    pub(crate) duration_sec: f64,
    pub(crate) peak_db: f32,
    pub(crate) rms_db: f32,
    pub(crate) seed: u64,
}

pub(crate) fn write_wav(
    path: &Path,
    buf: &[(f32, f32)],
    sample_rate: u32,
    depth: BitDepth,
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create dir {}: {e}", parent.display()))?;
        }
    }
    let spec = match depth {
        BitDepth::Int16 => WavSpec {
            channels: 2,
            sample_rate,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        },
        BitDepth::Int24 => WavSpec {
            channels: 2,
            sample_rate,
            bits_per_sample: 24,
            sample_format: SampleFormat::Int,
        },
        BitDepth::Float32 => WavSpec {
            channels: 2,
            sample_rate,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        },
    };
    let mut writer = WavWriter::create(path, spec)
        .map_err(|e| format!("failed to create WAV {}: {e}", path.display()))?;

    for &(l, r) in buf {
        match depth {
            BitDepth::Int16 => {
                let scale = i16::MAX as f32;
                writer
                    .write_sample((l.clamp(-1.0, 1.0) * scale).round() as i16)
                    .map_err(|e| format!("write error: {e}"))?;
                writer
                    .write_sample((r.clamp(-1.0, 1.0) * scale).round() as i16)
                    .map_err(|e| format!("write error: {e}"))?;
            }
            BitDepth::Int24 => {
                let scale = 8_388_607.0_f32;
                writer
                    .write_sample((l.clamp(-1.0, 1.0) * scale).round() as i32)
                    .map_err(|e| format!("write error: {e}"))?;
                writer
                    .write_sample((r.clamp(-1.0, 1.0) * scale).round() as i32)
                    .map_err(|e| format!("write error: {e}"))?;
            }
            BitDepth::Float32 => {
                writer
                    .write_sample(l)
                    .map_err(|e| format!("write error: {e}"))?;
                writer
                    .write_sample(r)
                    .map_err(|e| format!("write error: {e}"))?;
            }
        }
    }
    writer
        .finalize()
        .map_err(|e| format!("failed to finalize WAV: {e}"))
}

fn print_line_safe(line: &str) -> Result<(), String> {
    let mut out = io::stdout().lock();
    match writeln!(out, "{line}") {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(format!("stdout error: {e}")),
    }
}

pub(crate) fn default_presets_dir() -> PathBuf {
    let local = PathBuf::from("presets");
    if local.is_dir() {
        return local;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(share) = exe
            .parent()
            .and_then(Path::parent)
            .map(|p| p.join("share/soundbed/presets"))
        {
            if share.is_dir() {
                return share;
            }
        }
    }
    local
}

fn run() -> Result<(), String> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Render {
            preset: preset_path,
            output,
            duration,
            sample_rate,
            seed,
            bit_depth,
            fade_in_ms,
            fade_out_ms,
            json,
        } => {
            let preset = Preset::load_json(&preset_path)?;
            let mut engine = Engine::new(&preset, sample_rate, seed)?;
            let fi = fade_in_ms.unwrap_or(preset.fade_in_ms);
            let fo = fade_out_ms.unwrap_or(preset.fade_out_ms);
            let (buf, stats) = engine.render_offline(duration, fi, fo)?;
            write_wav(&output, &buf, sample_rate, bit_depth)?;

            let report = RenderReport {
                preset: preset_path.display().to_string(),
                preset_name: preset.name,
                output: output.display().to_string(),
                bit_depth: bit_depth.as_label().to_string(),
                sample_rate: stats.sample_rate,
                channels: 2,
                frames: stats.frames,
                duration_sec: stats.duration_sec,
                peak_db: stats.peak_db,
                rms_db: stats.rms_db,
                seed: stats.seed,
            };

            if json {
                let out = serde_json::to_string_pretty(&report)
                    .map_err(|e| format!("failed to serialize report: {e}"))?;
                println!("{out}");
            } else {
                println!(
                    "Rendered '{}' -> {} ({:.2}s, {} Hz, {}, seed={}, peak={:.1} dBFS, rms={:.1} dBFS)",
                    report.preset_name,
                    report.output,
                    report.duration_sec,
                    report.sample_rate,
                    report.bit_depth,
                    report.seed,
                    report.peak_db,
                    report.rms_db
                );
            }
            Ok(())
        }
        Commands::Preset { action } => match action {
            PresetCommands::Init { path } => {
                Preset::default().save_json(&path)?;
                println!("Wrote default preset to {}", path.display());
                Ok(())
            }
            PresetCommands::Show { path } => {
                let preset = Preset::load_json(&path)?;
                let text = serde_json::to_string_pretty(&preset)
                    .map_err(|e| format!("failed to format preset: {e}"))?;
                println!("{text}");
                Ok(())
            }
            PresetCommands::List { dir } => {
                let dir = dir.unwrap_or_else(default_presets_dir);
                let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
                    .map_err(|e| format!("failed to read {}: {e}", dir.display()))?
                    .filter_map(|e| e.ok().map(|entry| entry.path()))
                    .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
                    .collect();
                entries.sort();
                for path in entries {
                    match Preset::load_json(&path) {
                        Ok(p) => {
                            print_line_safe(&format!(
                                "{}  —  {} ({} layer(s), seed={})",
                                path.display(),
                                p.name,
                                p.layers.len(),
                                p.seed
                            ))?;
                            if !p.frequency_info.is_empty() {
                                print_line_safe(&format!("    Hz: {}", p.frequency_info))?;
                            }
                            if !p.description.is_empty() {
                                print_line_safe(&format!("    {}", p.description))?;
                            }
                        }
                        Err(err) => {
                            print_line_safe(&format!("{}  —  [INVALID: {err}]", path.display()))?;
                        }
                    }
                }
                Ok(())
            }
        },
        Commands::Mcp => mcp::serve_stdio(),
    }
}

fn main() -> ExitCode {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
