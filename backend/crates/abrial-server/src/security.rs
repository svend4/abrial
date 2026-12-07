//! Optional zero-dependency Auth/RBAC and per-IP token-bucket Rate Limiting (`A-1`, `A-2`).
//! Both mechanisms are opt-in by default so local development & existing tests run frictionlessly.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Instant;

/// Role-Based Access Control (RBAC) levels for `abrial-server`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Viewer = 1,
    Editor = 2,
    Admin = 3,
}

impl Role {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "viewer" | "read" | "ro" => Some(Self::Viewer),
            "editor" | "write" | "rw" => Some(Self::Editor),
            "admin" | "root" | "owner" => Some(Self::Admin),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Editor => "editor",
            Self::Admin => "admin",
        }
    }
}

/// Parses an `ABRIAL_API_KEYS` / `--api-keys` specification:
/// `"secret_admin:admin,secret_edit:editor,secret_view:viewer"`.
/// If `:role` is omitted, defaults to `Admin`.
pub fn parse_api_keys(spec: &str) -> Result<BTreeMap<String, Role>, String> {
    let mut map = BTreeMap::new();
    for raw_entry in spec.split([',', ';']) {
        let entry = raw_entry.trim();
        if entry.is_empty() {
            continue;
        }
        let (token, role) = match entry.rsplit_once(':') {
            Some((t, r)) if Role::parse(r).is_some() => (t.trim(), Role::parse(r).unwrap()),
            _ => (entry, Role::Admin),
        };
        if token.is_empty() {
            return Err(format!("empty API token in '{entry}'"));
        }
        map.insert(token.to_string(), role);
    }
    Ok(map)
}

/// Evaluates whether an incoming HTTP request is authorized under `tokens`.
/// When `tokens` is empty, auth is disabled and every request is permitted (`Ok(None)`).
pub fn check_auth(
    tokens: &BTreeMap<String, Role>,
    method: &str,
    path: &str,
    headers: &BTreeMap<String, String>,
) -> Result<Option<Role>, (u16, &'static str, &'static str, &'static str)> {
    if tokens.is_empty() {
        return Ok(None);
    }

    let trimmed = path.trim_end_matches('/');
    // Public discovery / health / preflight endpoints.
    if method == "OPTIONS"
        || (method == "GET"
            && matches!(
                trimmed,
                "/api/v1/health" | "/api/v1/openapi.json" | "/api/v1/docs"
            ))
    {
        return Ok(None);
    }

    // Extract token from `Authorization: Bearer <tok>` or `X-API-Key: <tok>`.
    let presented = headers
        .get("authorization")
        .and_then(|v| {
            let v = v.trim();
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
                .map(str::trim)
        })
        .or_else(|| headers.get("x-api-key").map(|s| s.trim()));

    let Some(tok) = presented.filter(|t| !t.is_empty()) else {
        return Err((
            401,
            "Unauthorized",
            "UNAUTHORIZED",
            "Missing Authorization Bearer token or X-API-Key header",
        ));
    };

    // Constant-time-ish scan across configured tokens.
    let mut matched_role: Option<Role> = None;
    for (candidate, &role) in tokens {
        if constant_time_eq(candidate.as_bytes(), tok.as_bytes()) {
            matched_role = Some(role);
        }
    }

    let Some(role) = matched_role else {
        return Err((
            401,
            "Unauthorized",
            "INVALID_TOKEN",
            "Invalid API key or Bearer token",
        ));
    };

    let required = required_role_for(method, trimmed);
    if role < required {
        return Err((
            403,
            "Forbidden",
            "FORBIDDEN",
            "Insufficient RBAC role for this endpoint",
        ));
    }

    Ok(Some(role))
}

fn required_role_for(method: &str, trimmed_path: &str) -> Role {
    let segs: Vec<&str> = trimmed_path.split('/').filter(|s| !s.is_empty()).collect();
    // Metrics endpoint requires Admin when auth is enabled.
    if matches!(segs.as_slice(), ["metrics"] | ["api", "v1", "metrics"]) {
        return Role::Admin;
    }

    if segs.len() >= 2 && segs[0] == "api" && segs[1] == "v1" {
        let rest = &segs[2..];
        match (method, rest) {
            // Admin-only KB lifecycle & history destructive endpoints
            ("POST", ["kb"])
            | ("DELETE", ["kb", _])
            | ("POST", ["kb", _, "undo"])
            | ("POST", ["kb", _, "redo"])
            | ("POST", ["kb", _, "reset"])
            | ("POST", ["kb", _, "trust", "actors", _, "revoke"])
            | ("POST", ["kb", _, "storage", "restore-backup"]) => Role::Admin,

            // Read-only GETs and stateless read/diagnostic POSTs
            ("GET", _)
            | ("POST", ["kb", _, "query"])
            | ("POST", ["kb", _, "explain"])
            | ("POST", ["kb", _, "why-not"])
            | ("POST", ["kb", _, "tests", "run"])
            | ("POST", ["kb", _, "temporal", "query"])
            | ("POST", ["kb", _, "temporal", "ltl"])
            | ("POST", ["kb", _, "causal", "intervene"])
            | ("POST", ["kb", _, "causal", "rca"])
            | ("POST", ["kb", _, "neuro", "search"])
            | ("POST", ["kb", _, "neuro", "compile-rule"])
            | ("POST", ["kb", _, "matrix-graph", "project"])
            | ("POST", ["kb", _, "matrix-graph", "verify"])
            | ("POST", ["kb", _, "matrix-graph", "compare"])
            | ("POST", ["kb", _, "provenance", "levels"])
            | ("POST", ["kb", _, "dataflow", "parse"])
            | ("POST", ["kb", _, "dataflow", "compile"])
            | ("POST", ["kb", _, "docs", "generate"])
            | ("POST", ["kb", _, "storage", "backup"])
            | ("POST", ["cartridges", "verify"])
            | ("POST", ["kb", _, "cartridges", "export"])
            | ("POST", ["code", "grep-scope"])
            | ("POST", ["code", "structural-match"])
            | ("POST", ["kb", _, "formal", "audit"])
            | ("POST", ["a2ui", "validate"])
            | ("POST", ["kb", _, "a2ui", "surface"]) => Role::Viewer,

            // All other mutating API calls require Editor
            _ => Role::Editor,
        }
    } else if method == "GET" {
        Role::Viewer
    } else {
        Role::Editor
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

// =============================================================================
// Per-IP Token-Bucket Rate Limiter
// =============================================================================

struct Bucket {
    tokens: f64,
    last_refill: Instant,
}

/// Thread-safe per-client-IP token bucket rate limiter.
pub struct RateLimiter {
    rps: f64,
    burst: f64,
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl RateLimiter {
    pub fn new(rps: u32, burst: u32) -> Self {
        let rps_clamped = rps.max(1) as f64;
        let burst_clamped = burst.max(rps.max(1)) as f64;
        Self {
            rps: rps_clamped,
            burst: burst_clamped,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Consumes 1 token for `client_key`; returns `true` if allowed or `false` if rate-limited.
    pub fn check(&self, client_key: &str) -> bool {
        let Ok(mut map) = self.buckets.lock() else {
            return true;
        };
        // Bound table growth on high-cardinality peer storms.
        if map.len() > 16_384 {
            let now = Instant::now();
            map.retain(|_, b| now.duration_since(b.last_refill).as_secs() < 120);
        }
        let now = Instant::now();
        let entry = map.entry(client_key.to_string()).or_insert(Bucket {
            tokens: self.burst,
            last_refill: now,
        });
        let elapsed = now.duration_since(entry.last_refill).as_secs_f64();
        if elapsed > 0.0 {
            entry.tokens = (entry.tokens + elapsed * self.rps).min(self.burst);
            entry.last_refill = now;
        }
        if entry.tokens >= 1.0 {
            entry.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}
