//! Stage 14A: Zero-dependency OpenAI-compatible HTTP/1.1 LLM bridge for L1 -> L2 Draft distillation.
//!
//! Connects over `std::net::TcpStream` to local or proxied OpenAI-compatible endpoints
//! (Ollama `http://127.0.0.1:11434`, LM Studio `http://127.0.0.1:1234`, vLLM, llama.cpp, etc.)
//! without external HTTP/TLS crates. Every extracted candidate is strictly treated as an untrusted
//! `ActorKind::Machine` L2 Draft and verified via Abrial's isolated-clone Dry-Run engine.

use abrial_core::json::json_str;
use abrial_core::{parse_json, JsonValue};
use std::env;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// Candidate L2 cell parsed from an external LLM distillation response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmCandidateCell {
    pub row_label: String,
    pub col_label: String,
    pub title: String,
    pub candidate_ddl: String,
    pub note: String,
    pub source_l1_ids: Vec<String>,
}

/// Configured environment defaults (API key is never exposed in HTTP responses).
#[derive(Debug, Clone)]
pub struct LlmEnvConfig {
    pub endpoint_url: Option<String>,
    pub default_model: String,
    pub api_key: Option<String>,
}

impl LlmEnvConfig {
    pub fn from_env() -> Self {
        let endpoint_url = env::var("ABRIAL_LLM_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let default_model = env::var("ABRIAL_LLM_MODEL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "qwen2.5:7b".to_string());
        let api_key = env::var("ABRIAL_LLM_API_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self {
            endpoint_url,
            default_model,
            api_key,
        }
    }
}

#[derive(Debug, Clone)]
struct ParsedHttpUrl {
    host: String,
    port: u16,
    path: String,
}

fn parse_http_endpoint(raw: &str) -> Result<ParsedHttpUrl, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with("https://") {
        return Err(
            "Direct HTTPS requires TLS; keep zero-dep mode by pointing to a local HTTP endpoint (Ollama http://127.0.0.1:11434, LM Studio http://127.0.0.1:1234, or a local TLS reverse proxy) or enable offline fallback."
                .to_string(),
        );
    }
    let rest = trimmed
        .strip_prefix("http://")
        .ok_or_else(|| format!("LLM endpoint must start with 'http://' (got '{trimmed}')"))?;
    if rest.contains('@') {
        return Err(
            "Embedded credentials in LLM URL are not allowed; use api_key field".to_string(),
        );
    }
    let (host_port, raw_path) = match rest.split_once('/') {
        Some((hp, p)) => (hp, format!("/{p}")),
        None => (rest, String::new()),
    };
    if host_port.is_empty() {
        return Err("LLM endpoint missing host".to_string());
    }
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p_str)) if !h.is_empty() => {
            let p = p_str
                .parse::<u16>()
                .map_err(|_| format!("invalid port '{p_str}' in LLM endpoint"))?;
            (h.to_string(), p)
        }
        _ => (host_port.to_string(), 80u16),
    };
    // Auto-complete OpenAI chat completions path when a base URL is provided.
    let path = if raw_path.is_empty() || raw_path == "/" {
        "/v1/chat/completions".to_string()
    } else if raw_path.trim_end_matches('/') == "/v1" {
        "/v1/chat/completions".to_string()
    } else {
        raw_path
    };
    Ok(ParsedHttpUrl { host, port, path })
}

fn decode_chunked_body(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let Some(crlf_rel) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_line = std::str::from_utf8(&raw[pos..pos + crlf_rel])
            .map_err(|e| format!("invalid chunked header UTF-8: {e}"))?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_len = usize::from_str_radix(size_line, 16)
            .map_err(|_| format!("invalid chunk size '{size_line}'"))?;
        pos += crlf_rel + 2;
        if chunk_len == 0 {
            break;
        }
        if pos + chunk_len > raw.len() {
            return Err("truncated chunked HTTP response from LLM".to_string());
        }
        out.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
        if raw.get(pos..pos + 2) == Some(b"\r\n") {
            pos += 2;
        }
    }
    Ok(out)
}

fn post_json_http(
    url: &ParsedHttpUrl,
    api_key: Option<&str>,
    body_json: &str,
    timeout_secs: u64,
) -> Result<(u16, String), String> {
    let addr_str = format!("{}:{}", url.host, url.port);
    let mut addrs = addr_str
        .to_socket_addrs()
        .map_err(|e| format!("failed to resolve LLM host '{addr_str}': {e}"))?;
    let sock_addr = addrs
        .next()
        .ok_or_else(|| format!("no socket address found for '{addr_str}'"))?;
    let timeout = Duration::from_secs(timeout_secs.clamp(2, 60));
    let mut stream = TcpStream::connect_timeout(&sock_addr, timeout)
        .map_err(|e| format!("failed to connect to LLM endpoint '{addr_str}': {e}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let auth_hdr = match api_key.map(str::trim).filter(|s| !s.is_empty()) {
        Some(k) => format!("Authorization: Bearer {k}\r\n"),
        None => String::new(),
    };
    let req = format!(
        "POST {} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/json\r\nAccept: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
        url.path,
        url.host,
        url.port,
        auth_hdr,
        body_json.len(),
        body_json
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("failed to write LLM HTTP request: {e}"))?;
    stream
        .flush()
        .map_err(|e| format!("failed to flush LLM HTTP request: {e}"))?;

    let mut raw = Vec::new();
    let mut chunk = [0u8; 4096];
    let max_resp = 2 * 1024 * 1024;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if raw.len() + n > max_resp {
                    return Err("LLM HTTP response exceeded 2 MiB safety limit".to_string());
                }
                raw.extend_from_slice(&chunk[..n]);
            }
            Err(e) => return Err(format!("failed reading LLM HTTP response: {e}")),
        }
    }

    let split_pos = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response from LLM endpoint".to_string())?;
    let header_str = std::str::from_utf8(&raw[..split_pos])
        .map_err(|e| format!("invalid UTF-8 in LLM response headers: {e}"))?;
    let status: u16 = header_str
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| "missing HTTP status code in LLM response".to_string())?;
    let is_chunked = header_str.lines().any(|l| {
        l.to_ascii_lowercase().contains("transfer-encoding:")
            && l.to_ascii_lowercase().contains("chunked")
    });
    let body_bytes = if is_chunked {
        decode_chunked_body(&raw[split_pos + 4..])?
    } else {
        raw[split_pos + 4..].to_vec()
    };
    let body_str = String::from_utf8(body_bytes)
        .map_err(|e| format!("invalid UTF-8 in LLM response body: {e}"))?;
    Ok((status, body_str))
}

fn contains_forbidden_ddl_tokens(ddl: &str) -> bool {
    let lower = ddl.to_ascii_lowercase();
    lower.contains("--file")
        || lower.contains("--exec")
        || lower.contains("--shell")
        || lower.contains("$(")
        || ddl.contains('`')
}

/// Extracts candidate L2 cells from raw LLM assistant text (supports JSON arrays, fenced blocks,
/// or `{"candidates":[...]}` wrappers).
pub fn parse_llm_candidates(
    raw_content: &str,
    default_source_ids: &[String],
    max_candidates: usize,
) -> (Vec<LlmCandidateCell>, Vec<String>) {
    let mut warnings = Vec::new();
    let trimmed = raw_content.trim();
    // Strip optional ```json ... ``` fences.
    let unfenced = if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest.find('\n').map(|i| &rest[i + 1..]).unwrap_or(rest);
        after_lang
            .rsplit_once("```")
            .map(|(body, _)| body.trim())
            .unwrap_or(after_lang.trim())
    } else {
        trimmed
    };

    // Locate JSON array or object even if the LLM included brief prose around it.
    let parsed = parse_json(unfenced).or_else(|_| {
        if let (Some(a), Some(b)) = (unfenced.find('['), unfenced.rfind(']')) {
            if a < b {
                return parse_json(&unfenced[a..=b]);
            }
        }
        if let (Some(a), Some(b)) = (unfenced.find('{'), unfenced.rfind('}')) {
            if a < b {
                return parse_json(&unfenced[a..=b]);
            }
        }
        Err("LLM output did not contain a valid JSON array or object".to_string())
    });

    let val = match parsed {
        Ok(v) => v,
        Err(e) => {
            warnings.push(format!("Failed to parse LLM JSON candidates: {e}"));
            return (Vec::new(), warnings);
        }
    };

    let arr: &[JsonValue] = if let Some(list) = val.as_array() {
        list
    } else if let Some(list) = val
        .get("candidates")
        .or_else(|| val.get("cells"))
        .and_then(JsonValue::as_array)
    {
        list
    } else {
        warnings.push("LLM JSON payload did not contain an array of candidates".to_string());
        return (Vec::new(), warnings);
    };

    let mut out = Vec::new();
    let cap = max_candidates.clamp(1, 20);
    for (idx, item) in arr.iter().take(cap).enumerate() {
        let Some(ddl) = item
            .get("candidate_ddl")
            .or_else(|| item.get("ddl"))
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            warnings.push(format!(
                "Skipped LLM candidate #{idx}: missing candidate_ddl"
            ));
            continue;
        };
        if contains_forbidden_ddl_tokens(ddl) {
            warnings.push(format!(
                "Rejected LLM candidate #{idx} by command-injection safety filter"
            ));
            continue;
        }
        let row_label = item
            .get("row_label")
            .or_else(|| item.get("row"))
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("LLM_Row")
            .to_string();
        let col_label = item
            .get("col_label")
            .or_else(|| item.get("col"))
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("LLM_Col")
            .to_string();
        let title = item
            .get("title")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("LLM Draft: {row_label} -> {col_label}"));
        let note = item
            .get("note")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Extracted by external LLM (unverified L2 Machine Draft)")
            .to_string();
        let mut source_l1_ids: Vec<String> = item
            .get("source_l1_ids")
            .and_then(JsonValue::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(JsonValue::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        if source_l1_ids.is_empty() {
            source_l1_ids = default_source_ids.to_vec();
        }
        out.push(LlmCandidateCell {
            row_label,
            col_label,
            title,
            candidate_ddl: ddl.to_string(),
            note,
            source_l1_ids,
        });
    }
    (out, warnings)
}

/// Calls an OpenAI-compatible HTTP endpoint to distill L1 dialog messages into L2 candidate cells.
pub fn call_openai_compatible_distill(
    endpoint_url: &str,
    model: &str,
    api_key: Option<&str>,
    system_prompt: &str,
    user_prompt: &str,
    default_source_ids: &[String],
    max_candidates: usize,
    timeout_secs: u64,
) -> Result<(Vec<LlmCandidateCell>, Vec<String>), String> {
    let parsed_url = parse_http_endpoint(endpoint_url)?;
    let payload = format!(
        "{{\"model\":{},\"temperature\":0.1,\"stream\":false,\"messages\":[{{\"role\":\"system\",\"content\":{}}},{{\"role\":\"user\",\"content\":{}}}]}}",
        json_str(model),
        json_str(system_prompt),
        json_str(user_prompt),
    );
    let (status, resp_body) = post_json_http(&parsed_url, api_key, &payload, timeout_secs)?;
    if !(200..300).contains(&status) {
        let snippet: String = resp_body.chars().take(240).collect();
        return Err(format!("LLM endpoint returned HTTP {status}: {snippet}"));
    }
    let resp_json =
        parse_json(&resp_body).map_err(|e| format!("LLM endpoint returned invalid JSON: {e}"))?;

    // Extract assistant content across OpenAI Chat Completions and Ollama /api/chat formats.
    let content = resp_json
        .get("choices")
        .and_then(JsonValue::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(JsonValue::as_str)
        .or_else(|| {
            resp_json
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(JsonValue::as_str)
        })
        .or_else(|| resp_json.get("response").and_then(JsonValue::as_str))
        .ok_or_else(|| "LLM response missing choices[0].message.content".to_string())?;

    Ok(parse_llm_candidates(
        content,
        default_source_ids,
        max_candidates,
    ))
}
