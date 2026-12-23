---
name: soundbed
description: Generate deterministic, non-repeating procedural ambient, lo-fi, and evolving binaural sound beds using `soundbed` (CLI, MCP, or CLAP/VST3 plugin).
---

# soundbed — Procedural Ambient, Lo-Fi & Binaural Beds

Use `soundbed` to generate royalty-free, zero-sample background textures for music production (Ableton Live 12, SoundCraft), videos (FilmCraft, CapCut, `ffmpeg`), sleep/focus audio, and podcasts.

## When to Use

- Continuous atmospheric textures: `rain` (`glass`, `leaves`, `tin`, `concrete`), `vinyl` (`rpm33`, `rpm45`), `fireplace`, `tape`, `wind`, `ocean`
- Standalone or layered evolving `binaural` beats (`carrier_hz`, `beat_hz`, optional `beat_end_hz` sweep, `warmth`, `drift`, `sway`)
- Storing tiny reproducible `.json` recipes (same `seed` = byte-identical WAV output) instead of large WAV sample packs

## MCP Tools (`soundbed mcp`)

- `list_presets` — List `.json` presets with their descriptions and `frequency_info` (Hz definitions).
- `get_preset` — Read and validate a preset JSON file.
- `save_preset` — Validate and write a custom preset JSON file (`schema_version: 1`).
- `render_soundbed` — Render `preset_path` or inline `preset` to a stereo WAV (`output_path`, `duration_sec`, `sample_rate`, `seed`, `bit_depth`, `fade_in_ms`, `fade_out_ms`).

## CLI Quick Reference

```bash
# List all built-in presets with Hz definitions
soundbed preset list

# Render a 30-second 24-bit WAV with an explicit seed
soundbed render presets/rain_on_glass.json out/rain.wav --duration 30 --seed 42 --json

# Render a standalone evolving binaural beat (headphones required)
soundbed render presets/binaural_theta_6hz.json out/theta.wav --duration 120 --json
```

## Pairing & Safety Tips

- Binaural beats require **headphones** for the perceived beat frequency; always note this when presenting binaural renders.
- Set `air: 0.0` and `room: 0.0` for pure clinical/standalone binaural presets; keep gentle `air: 0.15-0.25` and `room: 0.20-0.35` for realistic field-recorded textures.
- Set `room: 0.0` when routing into an external reverb (e.g. `superduper-supermass` or Ableton Hybrid Reverb).
- Pair with `cuefx` for cut-accurate one-shot transitions (whooshes, risers, impacts, pops) and `soundcraft-cli` / `ffmpeg` for mixing.
