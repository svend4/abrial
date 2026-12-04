use abrial_core::json::json_str;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;

/// Maximum accepted HTTP request body size (4 MiB) to protect against unbounded memory growth.
pub const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl HttpRequest {
    pub fn body_str(&self) -> Result<&str, String> {
        std::str::from_utf8(&self.body).map_err(|e| format!("invalid UTF-8 body: {e}"))
    }

    pub fn query_bool(&self, key: &str, default: bool) -> bool {
        self.query
            .get(key)
            .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(default)
    }

    pub fn query_usize(&self, key: &str, default: usize) -> usize {
        self.query
            .get(key)
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(default)
    }

    /// Parses an optional `If-Match` header carrying a workspace revision (e.g. `"3"`, `W/"3"`, or `3`).
    pub fn if_match_revision(&self) -> Result<Option<u64>, String> {
        let Some(raw) = self.headers.get("if-match") else {
            return Ok(None);
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == "*" {
            return Ok(None);
        }
        let stripped = trimmed
            .strip_prefix("W/")
            .unwrap_or(trimmed)
            .trim_matches('"');
        stripped
            .parse::<u64>()
            .map(Some)
            .map_err(|_| format!("invalid If-Match revision header '{raw}'"))
    }
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub reason: &'static str,
    pub content_type: &'static str,
    pub etag: Option<String>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn json(status: u16, reason: &'static str, body: String) -> Self {
        Self {
            status,
            reason,
            content_type: "application/json; charset=utf-8",
            etag: None,
            body: body.into_bytes(),
        }
    }

    pub fn ok_json(body: String) -> Self {
        Self::json(200, "OK", body)
    }

    pub fn created_json(body: String) -> Self {
        Self::json(201, "Created", body)
    }

    pub fn no_content() -> Self {
        Self {
            status: 204,
            reason: "No Content",
            content_type: "text/plain; charset=utf-8",
            etag: None,
            body: Vec::new(),
        }
    }

    pub fn text(status: u16, reason: &'static str, body: String) -> Self {
        Self {
            status,
            reason,
            content_type: "text/plain; charset=utf-8",
            etag: None,
            body: body.into_bytes(),
        }
    }

    /// Attaches a quoted revision `ETag: "<rev>"` header matching `If-Match` optimistic locking.
    pub fn with_revision_etag(mut self, revision: u64) -> Self {
        self.etag = Some(format!("\"{revision}\""));
        self
    }

    pub fn error_json(status: u16, reason: &'static str, code: &str, message: &str) -> Self {
        let payload = format!(
            "{{\"error\":{{\"code\":{},\"message\":{}}}}}",
            json_str(code),
            json_str(message)
        );
        Self::json(status, reason, payload)
    }

    pub fn write_to(&self, stream: &mut TcpStream, cors_origin: &str) -> std::io::Result<()> {
        let etag_line = match &self.etag {
            Some(tag) => format!("ETag: {tag}\r\n"),
            None => String::new(),
        };
        let header = format!(
            "HTTP/1.1 {} {}\r\n\
             Content-Type: {}\r\n\
             Content-Length: {}\r\n\
             {}\
             Access-Control-Allow-Origin: {}\r\n\
             Access-Control-Allow-Methods: GET, POST, PUT, PATCH, DELETE, OPTIONS\r\n\
             Access-Control-Allow-Headers: Content-Type, Authorization, If-Match\r\n\
             Access-Control-Expose-Headers: ETag\r\n\
             X-Content-Type-Options: nosniff\r\n\
             Connection: close\r\n\
             \r\n",
            self.status,
            self.reason,
            self.content_type,
            self.body.len(),
            etag_line,
            cors_origin,
        );
        stream.write_all(header.as_bytes())?;
        if !self.body.is_empty() {
            stream.write_all(&self.body)?;
        }
        stream.flush()
    }
}

/// Reads a single HTTP/1.1 request from a TCP stream.
pub fn read_http_request(
    stream: &TcpStream,
) -> Result<Option<HttpRequest>, (u16, &'static str, String)> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line).map_err(|e| {
        (
            400,
            "Bad Request",
            format!("failed to read request line: {e}"),
        )
    })?;
    if n == 0 {
        return Ok(None);
    }

    let parts: Vec<&str> = request_line
        .trim_end_matches(&['\r', '\n'][..])
        .split_whitespace()
        .collect();
    if parts.len() < 2 {
        return Err((
            400,
            "Bad Request",
            "malformed HTTP request line".to_string(),
        ));
    }
    let method = parts[0].to_ascii_uppercase();
    let raw_target = parts[1];
    let (raw_path, raw_query) = match raw_target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (raw_target, None),
    };
    let path = percent_decode(raw_path);
    let mut query = BTreeMap::new();
    if let Some(qs) = raw_query {
        for pair in qs.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (k, v) = match pair.split_once('=') {
                Some((k, v)) => (percent_decode(k), percent_decode(v)),
                None => (percent_decode(pair), String::new()),
            };
            query.insert(k, v);
        }
    }

    let mut headers = BTreeMap::new();
    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        let read = reader
            .read_line(&mut line)
            .map_err(|e| (400, "Bad Request", format!("failed to read header: {e}")))?;
        if read == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key == "content-length" {
                content_length = val.parse::<usize>().map_err(|_| {
                    (
                        400,
                        "Bad Request",
                        "invalid Content-Length header".to_string(),
                    )
                })?;
                if content_length > MAX_BODY_BYTES {
                    return Err((
                        413,
                        "Payload Too Large",
                        format!("body exceeds limit of {MAX_BODY_BYTES} bytes"),
                    ));
                }
            }
            headers.insert(key, val);
        }
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader
            .read_exact(&mut body)
            .map_err(|e| (400, "Bad Request", format!("incomplete request body: {e}")))?;
    }

    Ok(Some(HttpRequest {
        method,
        path,
        query,
        headers,
        body,
    }))
}

pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((h << 4) | l);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
