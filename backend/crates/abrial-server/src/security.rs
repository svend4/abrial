//! Optional zero-dependency Auth/RBAC and per-IP token-bucket Rate Limiting (`A-1`, `A-2`).
//! Both mechanisms are opt-in by default so local development & existing tests run frictionlessly.

use abrial_core::sha256::sha256_hex;
use std::cell::RefCell;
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
            | ("POST", ["kb", _, "storage", "restore-backup"])
            // Pilot Stage 0: rules-enforced workspace policy
            | ("POST", ["kb", _, "policy"]) => Role::Admin,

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

// =============================================================================
// Pilot Stage 0: actor names for API keys and the per-request auth context
// =============================================================================

/// Authenticated caller of one HTTP request: RBAC role plus a stable actor name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthContext {
    pub role: Role,
    pub actor: String,
}

/// Parsed `ABRIAL_API_KEYS` keyring: token → role and token → actor name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApiKeyring {
    pub roles: BTreeMap<String, Role>,
    pub actors: BTreeMap<String, String>,
}

/// Parses `ABRIAL_API_KEYS` / `--api-keys` with optional actor names marked by `@`:
/// `"tok_owner:admin:@pilot_owner,tok_agent:editor:@claude_agent,tok_view:viewer"`.
///
/// Entries without a trailing `:@name` segment are parsed exactly like [`parse_api_keys`]
/// (`token:role`, or a bare `token` = Admin), so existing keyrings keep their meaning even when a
/// token itself contains `:`. A key without an explicit name gets the actor name
/// `key-<first 8 hex of sha256(token)>`, so the token never shows up in journals or logs.
/// Names must be unique and must not be role words, so a swapped `token:owner:@viewer` or two
/// keys sharing one name are rejected instead of silently granting someone else's identity.
pub fn parse_api_keyring(spec: &str) -> Result<ApiKeyring, String> {
    let mut ring = ApiKeyring::default();
    let mut names_in_use: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for raw_entry in spec.split([',', ';']) {
        let entry = raw_entry.trim();
        if entry.is_empty() {
            continue;
        }
        let (body, name) = match entry.rsplit_once(':') {
            Some((rest, last)) => match last.trim().strip_prefix('@') {
                Some(n) => (rest, Some(n.to_string())),
                None => (entry, None),
            },
            None => (entry, None),
        };
        let (token, role) = match body.rsplit_once(':') {
            Some((t, r)) if Role::parse(r).is_some() => (t.trim(), Role::parse(r).unwrap()),
            _ if name.is_some() => {
                return Err(
                    "an ABRIAL_API_KEYS entry with a name must look like token:role:@name"
                        .to_string(),
                );
            }
            _ => (body.trim(), Role::Admin),
        };
        if token.is_empty() {
            return Err("empty API token in an ABRIAL_API_KEYS entry".to_string());
        }
        let actor = match name {
            Some(n) => {
                validate_actor_name(&n)?;
                n
            }
            None => default_actor_name(token),
        };
        if !names_in_use.insert(actor.clone()) {
            return Err(format!("actor name '{actor}' is used by more than one key"));
        }
        ring.roles.insert(token.to_string(), role);
        ring.actors.insert(token.to_string(), actor);
    }
    Ok(ring)
}

/// Actor names: 1–64 letters/digits (any script) or `_ - . @`; not a role word
/// (`viewer`, `editor`, `admin` and their aliases) and not the reserved `key-` prefix.
pub fn validate_actor_name(name: &str) -> Result<(), String> {
    let len = name.chars().count();
    if len == 0 || len > 64 {
        return Err(format!(
            "actor name must have 1..=64 characters (got {len})"
        ));
    }
    if let Some(bad) = name
        .chars()
        .find(|c| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '@')))
    {
        return Err(format!(
            "actor name '{name}' contains unsupported character {bad:?} (allowed: letters, digits, _ - . @)"
        ));
    }
    if Role::parse(name).is_some() {
        return Err(format!(
            "actor name '{name}' is a role word; use a distinct name such as pilot_owner"
        ));
    }
    if name.to_ascii_lowercase().starts_with("key-") {
        return Err(format!(
            "actor name '{name}' uses the reserved prefix 'key-' (names of unnamed keys)"
        ));
    }
    Ok(())
}

/// Stable, non-secret actor name for a key configured without an explicit name.
pub fn default_actor_name(token: &str) -> String {
    let digest = sha256_hex(token.as_bytes());
    format!("key-{}", &digest[..8.min(digest.len())])
}

fn presented_token(headers: &BTreeMap<String, String>) -> Option<&str> {
    headers
        .get("authorization")
        .and_then(|v| {
            let v = v.trim();
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
                .map(str::trim)
        })
        .or_else(|| headers.get("x-api-key").map(|s| s.trim()))
        .filter(|t| !t.is_empty())
}

/// Same decision as [`check_auth`], additionally resolving the caller's actor name.
/// `Ok(None)` when auth is disabled or the endpoint is public.
pub fn check_auth_context(
    tokens: &BTreeMap<String, Role>,
    actors: &BTreeMap<String, String>,
    method: &str,
    path: &str,
    headers: &BTreeMap<String, String>,
) -> Result<Option<AuthContext>, (u16, &'static str, &'static str, &'static str)> {
    let Some(role) = check_auth(tokens, method, path, headers)? else {
        return Ok(None);
    };
    let presented = presented_token(headers).unwrap_or_default();
    let mut matched: Option<&String> = None;
    for candidate in tokens.keys() {
        if constant_time_eq(candidate.as_bytes(), presented.as_bytes()) {
            matched = Some(candidate);
        }
    }
    let actor = match matched {
        Some(tok) => actors
            .get(tok)
            .cloned()
            .unwrap_or_else(|| default_actor_name(tok)),
        None => "unknown".to_string(),
    };
    Ok(Some(AuthContext { role, actor }))
}

thread_local! {
    static REQUEST_AUTH: RefCell<Option<AuthContext>> = const { RefCell::new(None) };
}

/// Authenticated caller of the HTTP request handled on this worker thread; `None` when auth is
/// disabled, the endpoint is public, or outside a request.
pub fn current_auth() -> Option<AuthContext> {
    REQUEST_AUTH.with(|c| c.borrow().clone())
}

/// Guard returned by [`enter_request_auth`]; restores the previous context (server role and the
/// engine's `ACTOR(X)` actor) when dropped.
#[must_use = "the request auth scope ends as soon as the guard is dropped"]
pub struct RequestAuthScope {
    previous: Option<AuthContext>,
    _actor: abrial_core::actor_context::ActorScope,
}

/// Makes `ctx` the auth context of the current request: visible to handlers via [`current_auth`]
/// and to the rule engine via `ACTOR(X)`.
pub fn enter_request_auth(ctx: Option<AuthContext>) -> RequestAuthScope {
    let actor =
        abrial_core::actor_context::enter_actor_scope(ctx.as_ref().map(|c| c.actor.clone()));
    let previous = REQUEST_AUTH.with(|c| c.replace(ctx));
    RequestAuthScope {
        previous,
        _actor: actor,
    }
}

impl Drop for RequestAuthScope {
    fn drop(&mut self) {
        let previous = self.previous.take();
        REQUEST_AUTH.with(|c| {
            *c.borrow_mut() = previous;
        });
    }
}

#[cfg(test)]
mod pilot_stage0_tests {
    use super::*;

    #[test]
    fn keyring_parses_names_roles_and_legacy_entries() {
        let ring = parse_api_keyring(
            "k_owner:admin:@pilot_owner, k_agent:editor:@claude_agent ; k_view:viewer ; bare_tok ; a:b:editor",
        )
        .unwrap();
        assert_eq!(ring.roles["k_owner"], Role::Admin);
        assert_eq!(ring.actors["k_owner"], "pilot_owner");
        assert_eq!(ring.roles["k_agent"], Role::Editor);
        assert_eq!(ring.actors["k_agent"], "claude_agent");
        assert_eq!(ring.roles["k_view"], Role::Viewer);
        assert!(ring.actors["k_view"].starts_with("key-"));
        assert!(!ring.actors["k_view"].contains("k_view"));
        assert_eq!(ring.roles["bare_tok"], Role::Admin);
        // A token containing ':' still works with the legacy `token:role` form.
        assert_eq!(ring.roles["a:b"], Role::Editor);
        assert!(parse_api_keyring(":admin").is_err());
        assert!(parse_api_keyring("tok:admin:@bad name").is_err());
    }

    #[test]
    fn keyring_keeps_legacy_meanings_and_rejects_ambiguous_names() {
        // Without `@` every entry means what `parse_api_keys` made of it.
        for spec in ["x:admin:viewer", "svc:root:s3cret", "t:editor"] {
            assert_eq!(
                parse_api_keyring(spec).unwrap().roles,
                parse_api_keys(spec).unwrap(),
                "{spec}"
            );
        }
        // The secret tail of a legacy token never becomes a journal name.
        let ring = parse_api_keyring("svc:root:s3cret").unwrap();
        assert!(!ring.actors.values().any(|a| a.contains("s3cret")));
        // Swapped role/name, duplicate names, reserved prefix and missing role are errors.
        assert!(parse_api_keyring("k:owner:@viewer").is_err());
        assert!(parse_api_keyring("k1:admin:@pilot_owner,k2:editor:@pilot_owner").is_err());
        assert!(parse_api_keyring("k:admin:@key-1234abcd").is_err());
        assert!(parse_api_keyring("k:@pilot_owner").is_err());
    }

    #[test]
    fn auth_context_resolves_actor_and_scope_restores() {
        let ring = parse_api_keyring("k_owner:admin:@pilot_owner,k_view:viewer").unwrap();
        let mut headers = BTreeMap::new();
        headers.insert("x-api-key".to_string(), "k_owner".to_string());
        let ctx = check_auth_context(&ring.roles, &ring.actors, "GET", "/api/v1/kb", &headers)
            .unwrap()
            .unwrap();
        assert_eq!(ctx.actor, "pilot_owner");
        assert_eq!(ctx.role, Role::Admin);
        assert!(current_auth().is_none());
        {
            let _scope = enter_request_auth(Some(ctx.clone()));
            assert_eq!(current_auth(), Some(ctx));
            assert_eq!(
                abrial_core::actor_context::current_actor().as_deref(),
                Some("pilot_owner")
            );
        }
        assert!(current_auth().is_none());
        assert!(abrial_core::actor_context::current_actor().is_none());
        // Missing key → 401, public health → no context.
        let empty = BTreeMap::new();
        assert_eq!(
            check_auth_context(&ring.roles, &ring.actors, "GET", "/api/v1/kb", &empty)
                .unwrap_err()
                .0,
            401
        );
        assert!(
            check_auth_context(&ring.roles, &ring.actors, "GET", "/api/v1/health", &empty)
                .unwrap()
                .is_none()
        );
    }
}
