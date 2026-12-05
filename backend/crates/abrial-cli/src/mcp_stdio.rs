//! Zero-dependency Model Context Protocol (MCP 2024-11-05) stdio server (`abrial mcp [file.ab]`).
//!
//! Auto-detects both standard MCP newline-delimited JSON-RPC (`\n`) and `Content-Length` framing.
//! Strict Machine-only security invariant: MCP callers cannot promote changes to L3 Canon.

use abrial_core::{handle_mcp_jsonrpc, load_ddl, parse_json, Network, NucleoConfig};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Clone, Copy)]
enum FrameStyle {
    Newline,
    ContentLength,
}

fn read_next_mcp_message<R: BufRead>(reader: &mut R) -> io::Result<Option<(FrameStyle, String)>> {
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Standard MCP 2024-11-05 stdio framing: one JSON-RPC message per line.
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            return Ok(Some((FrameStyle::Newline, trimmed.to_string())));
        }
        // Fallback Content-Length framing (LSP / legacy MCP clients).
        if let Some(rest) = trimmed
            .strip_prefix("Content-Length:")
            .or_else(|| trimmed.strip_prefix("content-length:"))
        {
            let content_len: usize = rest.trim().parse().map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid Content-Length '{rest}'"),
                )
            })?;
            // Consume remaining headers until blank line.
            loop {
                let mut hdr = String::new();
                let hn = reader.read_line(&mut hdr)?;
                if hn == 0 || hdr.trim().is_empty() {
                    break;
                }
            }
            let mut body = vec![0u8; content_len];
            reader.read_exact(&mut body)?;
            let text = String::from_utf8(body).map_err(|e| {
                io::Error::new(io::ErrorKind::InvalidData, format!("invalid UTF-8: {e}"))
            })?;
            return Ok(Some((FrameStyle::ContentLength, text)));
        }
    }
}

fn write_mcp_message<W: Write>(writer: &mut W, style: FrameStyle, json: &str) -> io::Result<()> {
    match style {
        FrameStyle::Newline => {
            writer.write_all(json.as_bytes())?;
            writer.write_all(b"\n")?;
        }
        FrameStyle::ContentLength => {
            write!(writer, "Content-Length: {}\r\n\r\n", json.len())?;
            writer.write_all(json.as_bytes())?;
        }
    }
    writer.flush()
}

pub fn run_stdio_mcp(config: NucleoConfig, file: Option<PathBuf>) -> Result<(), String> {
    let mut net = Network::with_config(config).map_err(|e| e.to_string())?;
    if let Some(ref path) = file {
        let src = fs::read_to_string(path)
            .map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
        load_ddl(&mut net, &src, false)
            .map_err(|e| format!("failed to load '{}': {e}", path.display()))?;
    }

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();

    while let Some((style, raw)) =
        read_next_mcp_message(&mut reader).map_err(|e| format!("MCP stdio read error: {e}"))?
    {
        let resp_opt = match parse_json(&raw) {
            Ok(req) => handle_mcp_jsonrpc(&mut net, &req, now_unix_secs()).response_json,
            Err(e) => Some(format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{{\"code\":-32700,\"message\":{}}}}}",
                abrial_core::json::json_str(&format!("Parse error: {e}"))
            )),
        };
        if let Some(resp) = resp_opt {
            write_mcp_message(&mut writer, style, &resp)
                .map_err(|e| format!("MCP stdio write error: {e}"))?;
        }
    }
    Ok(())
}
