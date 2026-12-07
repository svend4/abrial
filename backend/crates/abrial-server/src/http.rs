use abrial_core::json::json_str;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;

/// Maximum accepted HTTP request body size (4 MiB) to protect against unbounded memory growth.
pub const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
/// Maximum accepted length of a single HTTP request or header line (16 KiB).
pub const MAX_HEADER_LINE_BYTES: usize = 16 * 1024;
/// Maximum number of HTTP request headers accepted per request.
pub const MAX_HEADERS: usize = 100;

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
    pub extra_headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn json(status: u16, reason: &'static str, body: String) -> Self {
        Self {
            status,
            reason,
            content_type: "application/json; charset=utf-8",
            etag: None,
            extra_headers: Vec::new(),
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
            extra_headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn text(status: u16, reason: &'static str, body: String) -> Self {
        Self {
            status,
            reason,
            content_type: "text/plain; charset=utf-8",
            etag: None,
            extra_headers: Vec::new(),
            body: body.into_bytes(),
        }
    }

    pub fn html(status: u16, reason: &'static str, body: String) -> Self {
        Self {
            status,
            reason,
            content_type: "text/html; charset=utf-8",
            etag: None,
            extra_headers: Vec::new(),
            body: body.into_bytes(),
        }
    }

    pub fn prometheus(body: String) -> Self {
        Self {
            status: 200,
            reason: "OK",
            content_type: "text/plain; version=0.0.4; charset=utf-8",
            etag: None,
            extra_headers: Vec::new(),
            body: body.into_bytes(),
        }
    }

    /// Attaches a quoted revision `ETag: "<rev>"` header matching `If-Match` optimistic locking.
    pub fn with_revision_etag(mut self, revision: u64) -> Self {
        self.etag = Some(format!("\"{revision}\""));
        self
    }

    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.extra_headers.push((name.into(), value.into()));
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
        let mut extra = String::new();
        for (k, v) in &self.extra_headers {
            extra.push_str(&format!("{k}: {v}\r\n"));
        }
        let header = format!(
            "HTTP/1.1 {} {}\r\n\
             Content-Type: {}\r\n\
             Content-Length: {}\r\n\
             {}\
             {}\
             Access-Control-Allow-Origin: {}\r\n\
             Access-Control-Allow-Methods: GET, POST, PUT, PATCH, DELETE, OPTIONS\r\n\
             Access-Control-Allow-Headers: Content-Type, Authorization, X-API-Key, If-Match\r\n\
             Access-Control-Expose-Headers: ETag, Retry-After\r\n\
             X-Content-Type-Options: nosniff\r\n\
             Connection: close\r\n\
             \r\n",
            self.status,
            self.reason,
            self.content_type,
            self.body.len(),
            etag_line,
            extra,
            cors_origin,
        );
        stream.write_all(header.as_bytes())?;
        if !self.body.is_empty() {
            stream.write_all(&self.body)?;
        }
        stream.flush()
    }
}

/// Reads a single CRLF/LF-terminated line without ever buffering more than `max_bytes`.
fn read_bounded_line(
    reader: &mut BufReader<&TcpStream>,
    max_bytes: usize,
    too_long_status: u16,
    too_long_reason: &'static str,
    too_long_msg: &str,
) -> Result<Option<String>, (u16, &'static str, String)> {
    let mut buf = Vec::new();
    loop {
        let avail = reader
            .fill_buf()
            .map_err(|e| (400, "Bad Request", format!("failed to read HTTP line: {e}")))?;
        if avail.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            break;
        }
        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
            let chunk = &avail[..=pos];
            if buf.len() + chunk.len() > max_bytes {
                return Err((too_long_status, too_long_reason, too_long_msg.to_string()));
            }
            buf.extend_from_slice(chunk);
            let n = chunk.len();
            reader.consume(n);
            break;
        }
        if buf.len() + avail.len() > max_bytes {
            return Err((too_long_status, too_long_reason, too_long_msg.to_string()));
        }
        let n = avail.len();
        buf.extend_from_slice(avail);
        reader.consume(n);
    }
    String::from_utf8(buf).map(Some).map_err(|e| {
        (
            400,
            "Bad Request",
            format!("invalid UTF-8 in HTTP header: {e}"),
        )
    })
}

/// Reads a single HTTP/1.1 request from a TCP stream.
pub fn read_http_request(
    stream: &TcpStream,
) -> Result<Option<HttpRequest>, (u16, &'static str, String)> {
    let mut reader = BufReader::new(stream);
    let Some(request_line) = read_bounded_line(
        &mut reader,
        MAX_HEADER_LINE_BYTES,
        414,
        "URI Too Long",
        &format!("request line exceeds limit of {MAX_HEADER_LINE_BYTES} bytes"),
    )?
    else {
        return Ok(None);
    };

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
    // Path segments MUST preserve literal `+` (e.g. `/macros/C++_Card`), while query strings decode `+` -> space.
    let path = percent_decode_path(raw_path);
    let mut query = BTreeMap::new();
    if let Some(qs) = raw_query {
        for pair in qs.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (k, v) = match pair.split_once('=') {
                Some((k, v)) => (percent_decode_query(k), percent_decode_query(v)),
                None => (percent_decode_query(pair), String::new()),
            };
            query.insert(k, v);
        }
    }

    let mut headers = BTreeMap::new();
    let mut content_length: usize = 0;
    let mut header_count: usize = 0;
    loop {
        let Some(line) = read_bounded_line(
            &mut reader,
            MAX_HEADER_LINE_BYTES,
            431,
            "Request Header Fields Too Large",
            &format!("header line exceeds limit of {MAX_HEADER_LINE_BYTES} bytes"),
        )?
        else {
            break;
        };
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed.is_empty() {
            break;
        }
        header_count += 1;
        if header_count > MAX_HEADERS {
            return Err((
                431,
                "Request Header Fields Too Large",
                format!("too many HTTP headers (limit {MAX_HEADERS})"),
            ));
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

/// Decodes `%XX` sequences in URL path segments while preserving literal `+` characters (RFC 3986).
pub fn percent_decode_path(input: &str) -> String {
    percent_decode_impl(input, false)
}

/// Decodes `application/x-www-form-urlencoded` query strings (`%XX` and `+` -> space).
pub fn percent_decode_query(input: &str) -> String {
    percent_decode_impl(input, true)
}

/// Backward-compatible alias for `percent_decode_query`.
pub fn percent_decode(input: &str) -> String {
    percent_decode_query(input)
}

fn percent_decode_impl(input: &str, plus_as_space: bool) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' if plus_as_space => {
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
