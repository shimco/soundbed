# soundbed

Procedural ambient & lo-fi sound bed generator written in pure Rust.

**Zero bundled WAV files.** Every sound — rain on glass, vinyl crackle at 33⅓ RPM, fireplace embers, tape hiss, gusting wind, rolling ocean surf — is synthesized deterministically from physical/stochastic models and stored as a tiny `.json` preset you can drop straight into your DAW project.

## Why?

- **Never recognizable or repetitive:** No looped field recordings or stock sample packs. Same preset + different `--seed` = a brand-new, non-repeating take.
- **Reproducible forever:** Same preset + same `--seed` = byte-identical WAV output on any machine.
- **Tiny footprint:** Pure Rust DSP core (`soundbed-core`) with zero GUI/OS/plugin dependencies, ready to drive both headless CLI/MCP pipelines and future CLAP/VST3 plugins.

## Quick Start

```bash
# Build
cargo build --release

# List starter presets
./target/release/soundbed preset list

# Render a 15-second 24-bit WAV from a preset
./target/release/soundbed render presets/rain_on_glass.json renders/rain.wav --duration 15 --seed 42

# Machine-readable JSON summary (for scripts & AI agents)
./target/release/soundbed render presets/vinyl_warm.json renders/vinyl.wav --duration 10 --json

# Create a new default preset file
./target/release/soundbed preset init my_bed.json
```

## Starter Presets

- `presets/rain_on_glass.json` — Rain droplets on a window with gentle room tone
- `presets/vinyl_warm.json` — Warm 33⅓ RPM vinyl crackle, rumble, and subtle hiss
- `presets/fireplace_cozy.json` — Hearth rumble, lapping flames, and sparse woody pops
- `presets/tape_room.json` — Soft analog tape hiss, gentle 50 Hz hum, and quiet room air
- `presets/wind_gusts.json` — Evolving wind gusts with distant whistling resonance
- `presets/ocean_night.json` — Slow rolling surf and receding foam with night air

## Development

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## License

Dual-licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) at your option.
