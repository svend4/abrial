pub mod diff;
pub mod http;
pub mod persistence;
pub mod router;
pub mod state;

use crate::http::{read_http_request, HttpResponse};
use crate::router::handle_request;
use crate::state::WorkspaceManager;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub cors_origin: String,
    pub static_dir: Option<PathBuf>,
    pub load_demos: bool,
    pub roget_path: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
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
    let listener = TcpListener::bind(&bind_addr)
        .map_err(|e| format!("failed to bind {bind_addr}: {e}"))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_bg = Arc::clone(&shutdown);
    let cors = config.cors_origin.clone();
    let static_dir = config.static_dir.clone();

    let join = thread::spawn(move || {
        serve_loop(listener, state, cors, static_dir, shutdown_bg);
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
    let state = Arc::new(RwLock::new(mgr));
    let bind_addr = format!("{}:{}", config.host, config.port);
    let listener = TcpListener::bind(&bind_addr)
        .map_err(|e| format!("failed to bind {bind_addr}: {e}"))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    println!(
        "Abrial Semantic Server listening on http://{addr} ({ws_count} workspace(s) ready{persistence_msg})"
    );
    let shutdown = Arc::new(AtomicBool::new(false));
    serve_loop(
        listener,
        state,
        config.cors_origin,
        config.static_dir,
        shutdown,
    );
    Ok(())
}

fn serve_loop(
    listener: TcpListener,
    state: Arc<RwLock<WorkspaceManager>>,
    cors_origin: String,
    static_dir: Option<PathBuf>,
    shutdown: Arc<AtomicBool>,
) {
    for stream in listener.incoming() {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let Ok(mut conn) = stream else {
            continue;
        };
        let state_ref = Arc::clone(&state);
        let cors = cors_origin.clone();
        let sdir = static_dir.clone();
        thread::spawn(move || {
            let _ = conn.set_read_timeout(Some(Duration::from_secs(15)));
            let _ = conn.set_write_timeout(Some(Duration::from_secs(15)));
            let resp = match read_http_request(&conn) {
                Ok(Some(req)) => handle_request(&req, &state_ref, sdir.as_deref()),
                Ok(None) => return,
                Err((status, reason, msg)) => {
                    HttpResponse::error_json(status, reason, "HTTP_ERROR", &msg)
                }
            };
            let _ = resp.write_to(&mut conn, &cors);
        });
    }
}
