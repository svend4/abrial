pub mod diff;
pub mod http;
pub mod llm_bridge;
pub mod metrics;
pub mod openapi;
pub mod persistence;
pub mod router;
pub mod security;
pub mod stage10;
pub mod stage11;
pub mod stage12;
pub mod stage13;
pub mod stage14a;
pub mod stage14b;
pub mod stage14c;
pub mod stage15;
pub mod stage16;
pub mod stage17;
pub mod stage18;
pub mod stage9d;
pub mod state;
pub mod wal_storage;

use crate::http::{read_http_request, HttpResponse};
use crate::metrics::ServerMetrics;
use crate::router::handle_request_with_metrics;
use crate::security::{check_auth_context, enter_request_auth, RateLimiter, Role};
use crate::state::WorkspaceManager;
use std::collections::BTreeMap;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant};

/// Number of HTTP worker threads serving concurrent client connections.
pub const SERVER_WORKER_THREADS: usize = 16;
/// Maximum number of queued connections waiting for a worker before returning `503 Service Unavailable`.
pub const SERVER_MAX_QUEUED_CONNECTIONS: usize = 256;

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub cors_origin: String,
    pub static_dir: Option<PathBuf>,
    pub load_demos: bool,
    pub roget_path: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    /// Optional API tokens -> RBAC Role map. Empty = auth disabled (opt-in).
    pub auth_tokens: BTreeMap<String, Role>,
    /// Pilot Stage 0: optional API token -> actor name map (`token:role:@name` in `ABRIAL_API_KEYS`).
    /// Tokens missing here get the non-secret name `key-<sha256 prefix>`.
    pub auth_actors: BTreeMap<String, String>,
    /// Optional per-IP rate limit in requests/sec (`None` = disabled).
    pub rate_limit_rps: Option<u32>,
    /// Burst size for token-bucket rate limiter (defaults to `max(rps, 10)`).
    pub rate_limit_burst: u32,
    /// Enable structured one-line HTTP access logs to stderr.
    pub access_log: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 8000,
            cors_origin: "*".to_string(),
            static_dir: None,
            load_demos: true,
            roget_path: state::discover_roget_path(),
            data_dir: None,
            auth_tokens: BTreeMap::new(),
            auth_actors: BTreeMap::new(),
            rate_limit_rps: None,
            rate_limit_burst: 20,
            access_log: false,
        }
    }
}

/// Handle to a running background `abrial-server` instance (used by live HTTP integration tests).
pub struct RunningServer {
    pub addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl RunningServer {
    pub fn stop(mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

/// Starts `abrial-server` in a background thread (bind port `0` for an ephemeral test port).
pub fn spawn_server(config: ServerConfig) -> Result<RunningServer, String> {
    let mgr = WorkspaceManager::with_persistence(
        config.load_demos,
        config.roget_path.clone(),
        config.data_dir.clone(),
    )
    .map_err(|e| e.to_string())?;
    let state = Arc::new(RwLock::new(mgr));
    let bind_addr = format!("{}:{}", config.host, config.port);
    let listener =
        TcpListener::bind(&bind_addr).map_err(|e| format!("failed to bind {bind_addr}: {e}"))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_bg = Arc::clone(&shutdown);
    let runtime = Arc::new(ServerRuntime::from_config(&config));

    let join = thread::spawn(move || {
        serve_loop(listener, state, runtime, shutdown_bg);
    });

    Ok(RunningServer {
        addr,
        shutdown,
        join: Some(join),
    })
}

/// Runs `abrial-server` synchronously in the foreground until terminated.
pub fn run_blocking(config: ServerConfig) -> Result<(), String> {
    let mgr = WorkspaceManager::with_persistence(
        config.load_demos,
        config.roget_path.clone(),
        config.data_dir.clone(),
    )
    .map_err(|e| e.to_string())?;
    let ws_count = mgr.workspaces.len();
    let persistence_msg = match &config.data_dir {
        Some(dir) => format!(", persisted in {}", dir.display()),
        None => ", in-memory".to_string(),
    };
    let auth_msg = if config.auth_tokens.is_empty() {
        ""
    } else {
        ", auth=RBAC"
    };
    let rl_msg = match config.rate_limit_rps {
        Some(rps) => format!(", rate_limit={rps}rps"),
        None => String::new(),
    };
    let state = Arc::new(RwLock::new(mgr));
    let bind_addr = format!("{}:{}", config.host, config.port);
    let listener =
        TcpListener::bind(&bind_addr).map_err(|e| format!("failed to bind {bind_addr}: {e}"))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    println!(
        "Abrial Semantic Server listening on http://{addr} ({ws_count} workspace(s) ready{persistence_msg}{auth_msg}{rl_msg})"
    );
    let shutdown = Arc::new(AtomicBool::new(false));
    let runtime = Arc::new(ServerRuntime::from_config(&config));
    serve_loop(listener, state, runtime, shutdown);
    Ok(())
}

struct ServerRuntime {
    cors: String,
    static_dir: Option<PathBuf>,
    auth_tokens: BTreeMap<String, Role>,
    auth_actors: BTreeMap<String, String>,
    rate_limiter: Option<RateLimiter>,
    metrics: Arc<ServerMetrics>,
    access_log: bool,
}

impl ServerRuntime {
    fn from_config(cfg: &ServerConfig) -> Self {
        let rate_limiter = cfg
            .rate_limit_rps
            .filter(|&r| r > 0)
            .map(|rps| RateLimiter::new(rps, cfg.rate_limit_burst));
        Self {
            cors: cfg.cors_origin.clone(),
            static_dir: cfg.static_dir.clone(),
            auth_tokens: cfg.auth_tokens.clone(),
            auth_actors: cfg.auth_actors.clone(),
            rate_limiter,
            metrics: Arc::new(ServerMetrics::new()),
            access_log: cfg.access_log,
        }
    }
}

struct ConnectionJob {
    stream: TcpStream,
    state: Arc<RwLock<WorkspaceManager>>,
    runtime: Arc<ServerRuntime>,
    shutdown: Arc<AtomicBool>,
}

struct ThreadPool {
    sender: Option<SyncSender<ConnectionJob>>,
    workers: Vec<thread::JoinHandle<()>>,
}

impl ThreadPool {
    fn new(worker_count: usize, queue_capacity: usize) -> Self {
        let (tx, rx) = mpsc::sync_channel::<ConnectionJob>(queue_capacity);
        let shared_rx = Arc::new(Mutex::new(rx));
        let mut workers = Vec::with_capacity(worker_count);
        for i in 0..worker_count {
            let rx_clone = Arc::clone(&shared_rx);
            let handle = thread::Builder::new()
                .name(format!("abrial-http-{i}"))
                .spawn(move || loop {
                    let job = {
                        let Ok(guard) = rx_clone.lock() else {
                            break;
                        };
                        guard.recv()
                    };
                    match job {
                        Ok(job) => handle_connection(job),
                        Err(_) => break,
                    }
                })
                .expect("spawn HTTP worker thread");
            workers.push(handle);
        }
        Self {
            sender: Some(tx),
            workers,
        }
    }

    fn try_submit(&self, job: ConnectionJob) {
        let Some(ref tx) = self.sender else {
            return;
        };
        if let Err(err) = tx.try_send(job) {
            let mut rejected = match err {
                TrySendError::Full(j) | TrySendError::Disconnected(j) => j,
            };
            rejected.runtime.metrics.inc_queue_rejected();
            let _ = rejected
                .stream
                .set_write_timeout(Some(Duration::from_secs(2)));
            let resp = HttpResponse::error_json(
                503,
                "Service Unavailable",
                "SERVER_BUSY",
                "Server worker queue is full; please retry shortly",
            );
            let _ = resp.write_to(&mut rejected.stream, &rejected.runtime.cors);
        }
    }
}

impl Drop for ThreadPool {
    fn drop(&mut self) {
        // Closing the channel signals all workers to finish their current request and exit.
        self.sender.take();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn handle_connection(mut job: ConnectionJob) {
    let started = Instant::now();
    let peer = job
        .stream
        .peer_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "unknown".to_string());
    let _ = job.stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = job.stream.set_write_timeout(Some(Duration::from_secs(15)));

    let mut req_method = String::from("?");
    let mut req_path = String::from("?");

    let resp = match read_http_request(&job.stream) {
        Ok(Some(req)) => {
            req_method = req.method.clone();
            req_path = req.path.clone();

            // 1. Optional per-IP rate limiting (never blocks healthcheck)
            if let Some(ref rl) = job.runtime.rate_limiter {
                let is_health =
                    req.method == "GET" && req.path.trim_end_matches('/') == "/api/v1/health";
                if !is_health && !rl.check(&peer) {
                    job.runtime.metrics.inc_rate_limited();
                    let resp = HttpResponse::error_json(
                        429,
                        "Too Many Requests",
                        "RATE_LIMITED",
                        "Rate limit exceeded; please retry shortly",
                    )
                    .with_header("Retry-After", "1");
                    let dur = started.elapsed().as_millis() as u64;
                    job.runtime.metrics.record_request(resp.status, dur);
                    let _ = resp.write_to(&mut job.stream, &job.runtime.cors);
                    return;
                }
            }

            // 2. Optional Auth & RBAC (pilot Stage 0: also resolves the caller's actor name)
            let auth_ctx = match check_auth_context(
                &job.runtime.auth_tokens,
                &job.runtime.auth_actors,
                &req.method,
                &req.path,
                &req.headers,
            ) {
                Ok(ctx) => ctx,
                Err((status, reason, code, msg)) => {
                    job.runtime.metrics.inc_auth_rejected();
                    let mut resp = HttpResponse::error_json(status, reason, code, msg);
                    if status == 401 {
                        resp = resp.with_header("WWW-Authenticate", "Bearer");
                    }
                    let dur = started.elapsed().as_millis() as u64;
                    job.runtime.metrics.record_request(resp.status, dur);
                    let _ = resp.write_to(&mut job.stream, &job.runtime.cors);
                    return;
                }
            };
            // Role + actor stay visible to handlers (`security::current_auth`) and to the rule
            // engine (`ACTOR(X)`) until this request's response has been produced.
            let _auth_scope = enter_request_auth(auth_ctx);

            // 3. Dedicated Server-Sent Events (SSE) live push stream (`GET /api/v1/kb/{id}/events/stream`)
            if req.method == "GET" {
                let trimmed = req.path.trim_end_matches('/');
                let segs: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
                if let ["api", "v1", "kb", ws_id, "events", "stream"] = segs.as_slice() {
                    let status = stage9d::stream_sse_connection(
                        &mut job.stream,
                        &req,
                        ws_id,
                        &job.state,
                        &job.runtime.cors,
                        &job.shutdown,
                    );
                    let dur = started.elapsed().as_millis() as u64;
                    job.runtime.metrics.record_request(status, dur);
                    return;
                }
            }

            let resp = handle_request_with_metrics(
                &req,
                &job.state,
                job.runtime.static_dir.as_deref(),
                Some(&job.runtime.metrics),
            );
            if req.method == "POST"
                && (req.path.ends_with("/facts") || req.path.ends_with("/events"))
            {
                if resp.status == 201 {
                    job.runtime.metrics.inc_rule_tx_committed();
                } else if resp.status == 409 {
                    job.runtime.metrics.inc_rule_tx_rolled_back();
                }
            }
            resp
        }
        Ok(None) => return,
        Err((status, reason, msg)) => HttpResponse::error_json(status, reason, "HTTP_ERROR", &msg),
    };

    let duration_ms = started.elapsed().as_millis() as u64;
    job.runtime.metrics.record_request(resp.status, duration_ms);
    if job.runtime.access_log {
        eprintln!(
            "http peer={peer} method={req_method} path={req_path} status={} duration_ms={duration_ms}",
            resp.status
        );
    }
    let _ = resp.write_to(&mut job.stream, &job.runtime.cors);
}

fn serve_loop(
    listener: TcpListener,
    state: Arc<RwLock<WorkspaceManager>>,
    runtime: Arc<ServerRuntime>,
    shutdown: Arc<AtomicBool>,
) {
    let pool = ThreadPool::new(SERVER_WORKER_THREADS, SERVER_MAX_QUEUED_CONNECTIONS);
    for stream in listener.incoming() {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let Ok(conn) = stream else {
            continue;
        };
        pool.try_submit(ConnectionJob {
            stream: conn,
            state: Arc::clone(&state),
            runtime: Arc::clone(&runtime),
            shutdown: Arc::clone(&shutdown),
        });
    }
    // Dropping `pool` here gracefully joins all in-flight worker threads before exiting.
    drop(pool);
}
