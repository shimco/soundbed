//! Minimal, dependency-free MCP (Model Context Protocol) JSON-RPC 2.0 server over stdio.
//!
//! Lets AI agents list, inspect, author, and deterministically render `soundbed` presets
//! alongside `soundcraft-cli mcp`.

use crate::{write_wav, BitDepth, RenderReport};
use serde_json::{json, Value};
use soundbed_core::preset::Preset;
use soundbed_core::Engine;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

const PROTOCOL_VERSION: &str = "2024-11-05";

/// Serve MCP requests line-by-line on stdin/stdout until EOF.
pub fn serve_stdio() -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line in stdin.lock().lines() {
        let line = line.map_err(|e| format!("stdin read error: {e}"))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("parse error: {e}") }
                });
                write_json(&mut out, &err)?;
                continue;
            }
        };

        if let Some(resp) = handle_request(&req) {
            write_json(&mut out, &resp)?;
        }
    }
    Ok(())
}

fn write_json(out: &mut impl Write, val: &Value) -> Result<(), String> {
    let line = serde_json::to_string(val).map_err(|e| format!("serialize error: {e}"))?;
    writeln!(out, "{line}").map_err(|e| format!("stdout write error: {e}"))?;
    out.flush().map_err(|e| format!("stdout flush error: {e}"))
}

fn handle_request(req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or(Value::Null);

    // Notifications (no id) never receive a response.
    if id.is_none() || method.starts_with("notifications/") {
        return None;
    }
    let id = id.unwrap_or(Value::Null);

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "soundbed",
                "version": env!("CARGO_PKG_VERSION")
            }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions() })),
        "tools/call" => call_tool(&params),
        _ => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("method not found: {method}") }
            }));
        }
    };

    match result {
        Ok(res) => Some(json!({ "jsonrpc": "2.0", "id": id, "result": res })),
        Err(msg) => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32602, "message": msg }
        })),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_presets",
            "description": "List available soundbed .json presets in a directory.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "dir": { "type": "string", "description": "Directory to scan (default: presets)" }
                }
            }
        },
        {
            "name": "get_preset",
            "description": "Load and validate a soundbed .json preset file.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to the preset JSON file" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "save_preset",
            "description": "Validate and write a soundbed .json preset file.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Destination preset JSON path" },
                    "preset": { "type": "object", "description": "Preset JSON object (schema_version: 1)" }
                },
                "required": ["path", "preset"]
            }
        },
        {
            "name": "render_soundbed",
            "description": "Deterministically render a preset file or inline preset JSON to a stereo WAV file.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "preset_path": { "type": "string", "description": "Path to a preset JSON file" },
                    "preset": { "type": "object", "description": "Inline preset JSON object (alternative to preset_path)" },
                    "output_path": { "type": "string", "description": "Output WAV file path" },
                    "duration_sec": { "type": "number", "description": "Duration in seconds (default: 15.0)" },
                    "sample_rate": { "type": "integer", "description": "Sample rate in Hz (default: 48000)" },
                    "seed": { "type": "integer", "description": "Optional seed override for deterministic variation" },
                    "bit_depth": { "type": "string", "enum": ["16", "24", "32f"], "description": "WAV bit depth (default: 24)" },
                    "fade_in_ms": { "type": "number", "description": "Optional fade-in override in ms" },
                    "fade_out_ms": { "type": "number", "description": "Optional fade-out override in ms" }
                },
                "required": ["output_path"]
            }
        }
    ])
}

fn call_tool(params: &Value) -> Result<Value, String> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing tool name".to_string())?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    let outcome = match name {
        "list_presets" => tool_list_presets(&args),
        "get_preset" => tool_get_preset(&args),
        "save_preset" => tool_save_preset(&args),
        "render_soundbed" => tool_render(&args),
        _ => return Err(format!("unknown tool: {name}")),
    };

    match outcome {
        Ok(payload) => Ok(json!({
            "content": [{ "type": "text", "text": serde_json::to_string_pretty(&payload).unwrap_or_default() }]
        })),
        Err(err) => Ok(json!({
            "isError": true,
            "content": [{ "type": "text", "text": err }]
        })),
    }
}

fn tool_list_presets(args: &Value) -> Result<Value, String> {
    let default_dir = crate::default_presets_dir();
    let dir = args
        .get("dir")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .unwrap_or(default_dir);
    let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(|e| format!("failed to read {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    entries.sort();

    let items: Vec<Value> = entries
        .into_iter()
        .map(|path| match Preset::load_json(&path) {
            Ok(p) => json!({
                "path": path.display().to_string(),
                "name": p.name,
                "description": p.description,
                "frequency_info": p.frequency_info,
                "seed": p.seed,
                "layers": p.layers.len()
            }),
            Err(err) => json!({
                "path": path.display().to_string(),
                "error": err
            }),
        })
        .collect();
    Ok(json!({ "presets": items }))
}

fn tool_get_preset(args: &Value) -> Result<Value, String> {
    let path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing 'path'".to_string())?;
    let preset = Preset::load_json(Path::new(path))?;
    serde_json::to_value(preset).map_err(|e| format!("serialize error: {e}"))
}

fn tool_save_preset(args: &Value) -> Result<Value, String> {
    let path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing 'path'".to_string())?;
    let preset_val = args
        .get("preset")
        .ok_or_else(|| "missing 'preset'".to_string())?;
    let preset: Preset =
        serde_json::from_value(preset_val.clone()).map_err(|e| format!("invalid preset: {e}"))?;
    preset.save_json(Path::new(path))?;
    Ok(json!({ "saved": path, "name": preset.name, "seed": preset.seed }))
}

fn tool_render(args: &Value) -> Result<Value, String> {
    let output_str = args
        .get("output_path")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing 'output_path'".to_string())?;

    let (preset_label, preset) = if let Some(path) = args.get("preset_path").and_then(Value::as_str)
    {
        (path.to_string(), Preset::load_json(Path::new(path))?)
    } else if let Some(inline) = args.get("preset") {
        let p: Preset =
            serde_json::from_value(inline.clone()).map_err(|e| format!("invalid preset: {e}"))?;
        p.validate()?;
        ("<inline>".to_string(), p)
    } else {
        return Err("provide either 'preset_path' or 'preset'".to_string());
    };

    let duration = args
        .get("duration_sec")
        .and_then(Value::as_f64)
        .unwrap_or(15.0);
    let sample_rate_u64 = args
        .get("sample_rate")
        .and_then(Value::as_u64)
        .unwrap_or(48_000);
    let sample_rate = u32::try_from(sample_rate_u64)
        .map_err(|_| format!("sample_rate {sample_rate_u64} out of supported range"))?;
    let seed = args.get("seed").and_then(Value::as_u64);
    let bit_depth = match args
        .get("bit_depth")
        .and_then(Value::as_str)
        .unwrap_or("24")
    {
        "16" => BitDepth::Int16,
        "24" => BitDepth::Int24,
        "32f" => BitDepth::Float32,
        other => {
            return Err(format!(
                "invalid bit_depth '{other}' (expected 16, 24, or 32f)"
            ))
        }
    };
    let fi = args
        .get("fade_in_ms")
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .unwrap_or(preset.fade_in_ms);
    let fo = args
        .get("fade_out_ms")
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .unwrap_or(preset.fade_out_ms);

    let mut engine = Engine::new(&preset, sample_rate, seed)?;
    let (buf, stats) = engine.render_offline(duration, fi, fo)?;
    write_wav(Path::new(output_str), &buf, sample_rate, bit_depth)?;

    let report = RenderReport {
        preset: preset_label,
        preset_name: preset.name,
        output: output_str.to_string(),
        bit_depth: bit_depth.as_label().to_string(),
        sample_rate: stats.sample_rate,
        channels: 2,
        frames: stats.frames,
        duration_sec: stats.duration_sec,
        peak_db: stats.peak_db,
        rms_db: stats.rms_db,
        seed: stats.seed,
    };
    serde_json::to_value(report).map_err(|e| format!("serialize error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_and_list_tools_respond_cleanly() {
        let init = handle_request(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"}))
            .expect("initialize response");
        assert_eq!(init["result"]["serverInfo"]["name"], "soundbed");

        let tools = handle_request(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))
            .expect("tools/list response");
        let list = tools["result"]["tools"].as_array().unwrap();
        assert_eq!(list.len(), 4);
    }

    #[test]
    fn notifications_return_no_response() {
        assert!(
            handle_request(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
                .is_none()
        );
    }
}
