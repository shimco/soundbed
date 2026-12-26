# soundbed

Procedural ambient, lo-fi, and evolving binaural sound bed generator written in pure Rust.

**Zero bundled WAV files.** Every sound — rain on glass, vinyl crackle at 33⅓ RPM, fireplace embers, tape hiss, gusting wind, rolling ocean surf, and evolving binaural beats — is synthesized deterministically from physical/stochastic DSP models and saved as a tiny `.json` preset you can drop straight into any DAW project.

## Highlights

- **Never repetitive or recognizable:** No looped field recordings or stock sample packs. Same preset + different `--seed` = a brand-new, non-repeating take.
- **Reproducible forever:** Same preset + same `--seed` = byte-identical WAV output on macOS, Linux, and Windows.
- **One DSP core, three frontends:**
  - `soundbed-cli` — offline WAV renderer (16 / 24 / 32-bit float, `--seed`, `--json`)
  - `soundbed mcp` — dependency-free stdio MCP server (pairs with `soundcraft-cli mcp`)
  - `soundbed-plugin` — native CLAP + VST3 plugin (`nih-plug` + `nih_plug_egui`) for Ableton Live 12 & SoundCraft GUI
- **Tiny footprint:** ~1.1 MB CLI binary, ~4.0 MB CLAP/VST3 bundles, zero allocations on the audio thread.

## Sound Layers

| Layer | Description | Frequency Range |
|---|---|---|
| **Rain** | Pink wash + Poisson filtered-noise droplets (`glass`, `leaves`, `tin`, `concrete`) + slow FBM swells | Wash 280 Hz – 4.6 kHz, droplets 1.6 – 5.2 kHz |
| **Vinyl** | Warm stylus hiss, turntable rumble, 33⅓ / 45 RPM periodic dust ticks, soft pops | Hiss >700 Hz, rumble <65 Hz |
| **Fireplace** | Convective hearth rumble, warm lapping flames, clustered woody snap bursts | Rumble <165 Hz, flames 210 – 550 Hz, snaps 950 Hz – 5.6 kHz |
| **Tape** | Analog hiss, optional 50/60 Hz mains hum, gentle flutter drift | Hiss 95 Hz – 5.6 kHz, hum 50/60 Hz + 2nd harmonic |
| **Wind** | Drifting resonant bandpass turbulence with slow gusts & optional whistle | 140 – 980 Hz, whistle 540 – 960 Hz |
| **Ocean** | Incommensurate slow wave swells + receding foam hiss | Swell <1.3 kHz, foam >1.2 kHz |
| **Binaural** | Warm singing-bowl binaural pad with optional beat sweep (`beat_end_hz`), drift & L/R sway *(headphones recommended)* | Carrier 40 – 1200 Hz, beat 0.5 – 40 Hz |

Global field-recording shaping: `air` (subtle distant rumble + wide breathing atmosphere), `softness` (calibrated low-pass with ~3% stereo mic asymmetry), `width` (~35% L/R bed correlation), and `room` (subtle damped stereo room reverb; `0.0` bypasses cleanly).

## Starter Presets

### Textures
- `presets/rain_on_glass.json` — Rain droplets on a window with faint tape warmth
- `presets/vinyl_warm.json` — Warm 33⅓ RPM vinyl hiss, rumble, ticks, and soft pops
- `presets/fireplace_cozy.json` — Hearth rumble, lapping flames, and woody crackle
- `presets/tape_room.json` — Analog tape hiss, subtle 50 Hz hum, and quiet room air
- `presets/wind_gusts.json` — Evolving wind gusts with distant whistling resonance
- `presets/ocean_night.json` — Non-repeating rolling surf and receding foam

### Binaural (Standalone & Layered)
- `presets/binaural_delta_2hz.json` — `136.1 Hz` carrier, `2.0 Hz` Delta (deep rest)
- `presets/binaural_theta_6hz.json` — `174.0 Hz` carrier, `6.0 Hz` Theta (calm / creative)
- `presets/binaural_schumann_7_83hz.json` — `220.0 Hz` carrier, `7.83 Hz` Schumann resonance
- `presets/binaural_alpha_10hz.json` — `256.0 Hz` carrier, `10.0 Hz` Alpha (relaxed focus)
- `presets/binaural_beta_16hz.json` — `320.0 Hz` carrier, `16.0 Hz` Low Beta (alert focus)
- `presets/binaural_theta_rain.json` — `10 Hz → 6 Hz` sweep over rain on glass
- `presets/binaural_alpha_tape.json` — `7.83 Hz` Schumann bed over warm tape

## Install

### Homebrew (macOS & Linux)

```bash
brew install shimco/tap/soundbed
```

### Linux / Debian (Pre-built Tarball)

```bash
curl -fsSL https://github.com/shimco/soundbed/releases/latest/download/soundbed_linux_amd64.tar.gz \
  | tar -xz -C /tmp
sudo install -m 0755 /tmp/soundbed /usr/local/bin/soundbed
mkdir -p ~/.local/share/soundbed
cp -R /tmp/presets ~/.local/share/soundbed/
```

## Quick Start (CLI)

```bash
cargo build --release

# List all presets with Hz definitions and descriptions
./target/release/soundbed preset list

# Render a 15-second 24-bit WAV
./target/release/soundbed render presets/rain_on_glass.json renders/rain.wav --duration 15 --seed 42

# Machine-readable JSON report (for scripts & AI agents)
./target/release/soundbed render presets/binaural_theta_6hz.json renders/theta.wav --duration 30 --json

# Create a starter preset file
./target/release/soundbed preset init my_bed.json
```

## Plugin (CLAP + VST3 for Ableton Live 12 & SoundCraft)

```bash
cargo xtask bundle soundbed-plugin --release

# macOS install paths
cp -R target/bundled/Soundbed.clap ~/Library/Audio/Plug-Ins/CLAP/
cp -R target/bundled/Soundbed.vst3 ~/Library/Audio/Plug-Ins/VST3/
```

Drop **Soundbed** onto a MIDI track in Ableton Live 12 (or SoundCraft) and toggle any single layer or stack multiple together — **no MIDI note input is required**. Automate `Gain`, `Device On`, or any layer control to evolve the bed across your track.

> Building `soundbed-plugin` from source on Linux requires standard X11/OpenGL dev headers (`libx11-dev`, `libgl-dev`, `libxcursor-dev`, etc.). `soundbed-core` and `soundbed-cli` (including `mcp`) have zero OS dependencies.

## MCP Server

Drive `soundbed` directly from AI agents alongside `soundcraft-cli mcp`:

```json
{
  "mcpServers": {
    "soundbed": {
      "command": "/path/to/soundbed",
      "args": ["mcp"]
    }
  }
}
```

Tools exposed: `list_presets`, `get_preset`, `save_preset`, `render_soundbed`.

## Development

```bash
cargo test --workspace --exclude xtask
cargo clippy -p soundbed-core -p soundbed-cli --all-targets -- -D warnings
cargo fmt --check
```

See [docs/architecture.md](docs/architecture.md) for the DSP design and [skills/soundbed/SKILL.md](skills/soundbed/SKILL.md) for AI agent usage instructions.

## License

Dual-licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) at your option.
