# Soundbed Architecture

Soundbed is a **single DSP core, multiple thin frontends** Rust workspace for generating realistic, non-repeating ambient and lo-fi sound beds with zero bundled WAV files.

## Workspace Layout

```text
soundbed/
├── Cargo.toml                  # Shared workspace manifest
├── crates/
│   ├── soundbed-core/          # Pure Rust procedural DSP + serde preset schema (no GUI/OS/plugin deps)
│   ├── soundbed-cli/           # Offline WAV renderer (`soundbed`), presets, --seed, --json (+ future `mcp`)
│   └── soundbed-plugin/        # (Milestone 2) nih-plug + egui wrapper -> native CLAP + VST3
├── presets/                    # Shared human-readable .json presets (CLI, GUI, and MCP)
└── docs/
    └── architecture.md
```

## Core Design Rules

1. **Deterministic & reproducible:** Every random event (droplets, dust ticks, pops, wind gusts, wave swells) derives from an explicit `u64` seed via `SplitMix64`. Storing a tiny ~500-byte `.json` preset in a DAW project reproduces the exact same audio byte-for-byte.
2. **Zero bundled samples:** All textures are synthesized from stochastic physics:
   - `rain`: Multi-band filtered wash + Poisson-triggered resonant droplets (surface modes: `glass`, `leaves`, `tin`, `concrete`) + slow FBM swells.
   - `vinyl`: Warm hiss floor + low turntable rumble + RPM-locked periodic dust ticks (`33.3` / `45` RPM) + sparse random pops.
   - `fireplace`: Convective brown rumble + soft flame lapping + sparse woody pops with resonant decay.
   - `tape`: Analog hiss + optional faint 50/60 Hz hum + gentle room-tone resonance & slow drift.
   - `wind`: Pink/brown noise through drifting resonant bandpass filters (gusts + optional faint whistle).
   - `ocean`: Incommensurate slow wave swells + receding foam hiss.
3. **Stereo integrity:** Continuous noise beds use ~35% L/R correlation so they stay wide on headphones without collapsing weirdly in mono. Discrete events (droplets, pops, snaps) are panned smoothly across the stereo field.
4. **Denormal-free & real-time safe:** All filter states and synthesis loops run with zero heap allocations inside `process_frame`, making the core directly embeddable in a real-time CLAP/VST3 plugin (Milestone 2).
5. **Ableton Live 12 VST3 compatibility (for Milestone 2):**
   - Always declare a stereo (2ch) main output by default.
   - Always declare a MIDI note input port on zero-input generator plugins (Live 12 refuses VST3 instruments without one).
6. **Lightweight spatial shaping (no bloated reverb):** Built-in `softness` (calibrated lowpass), `width` (stereo spread), and optional `room` (fixed early-reflection taps). Lush tails belong in dedicated reverbs downstream.

## Milestone Roadmap

- **Milestone 1 (Complete):** `soundbed-core` + `soundbed-cli` (offline WAV render, 6 procedural layers, `.json` presets, `--seed`, `--json`, unit tests).
- **Milestone 2:** `soundbed-plugin` (`nih-plug` + `nih_plug_egui`) exporting native ARM64 CLAP + VST3 for Ableton Live 12 & SoundCraft GUI.
- **Milestone 3:** `soundbed mcp` stdio server + local IPC control socket inside the plugin for live human + AI co-driving alongside `soundcraft-cli mcp`.
- **Milestone 4 (Optional):** Clip-to-fingerprint analyzer (`analyze <clip.wav> -o texture.json`) for statistical resynthesis of custom real-world recordings.
