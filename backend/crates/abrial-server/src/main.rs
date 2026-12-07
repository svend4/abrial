use abrial_server::{
    run_blocking, security::parse_api_keyring, state::discover_roget_path, ServerConfig,
};
use std::collections::BTreeMap;
use std::env;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "\
Abrial Semantic Active Database HTTP Server v{}

USAGE:
  abrial-server [OPTIONS]
  abrial-server --healthcheck [host:port]

OPTIONS:
  --host <ADDR>           Bind address (env: API_HOST, default: 127.0.0.1)
  --port <PORT>           Bind port (env: API_PORT, default: 8000)
  --cors <ORIGIN>         CORS Allow-Origin (env: CORS_ALLOW_ORIGIN, default: *)
  --static-dir <PATH>     Optional directory for built frontend SPA files
  --roget-path <PATH>     Optional path to class1.AB for the roget preset
  --data-dir <PATH>       Optional directory for persistent workspace snapshots/WAL (env: DATA_DIR)
  --api-keys <SPEC>       Optional RBAC keys 'tok1:admin,tok2:editor,tok3:viewer' (env: ABRIAL_API_KEYS);
                          an actor name marked with '@' may follow the role:
                          'tok1:admin:@pilot_owner,tok2:editor:@claude_agent'
  --rate-limit-rps <N>    Optional per-IP rate limit in req/sec (env: ABRIAL_RATE_LIMIT_RPS)
  --access-log            Log each HTTP request to stderr (env: ABRIAL_ACCESS_LOG=1)
  --no-demos              Start with empty workspace registry
  --healthcheck [ADDR]    Probe GET /api/v1/health and exit 0 on HTTP 200",
            env!("CARGO_PKG_VERSION")
        );
        return ExitCode::SUCCESS;
    }

    if let Some(pos) = args.iter().position(|a| a == "--healthcheck") {
        let port = env::var("API_PORT").unwrap_or_else(|_| "8000".to_string());
        let default_addr = format!("127.0.0.1:{port}");
        let addr = args
            .get(pos + 1)
            .filter(|s| !s.starts_with("--"))
            .cloned()
            .unwrap_or(default_addr);
        return run_healthcheck(&addr);
    }

    // Pilot Stage 0: the keyring also carries actor names (`token:role:@name`).
    let (auth_tokens, auth_actors) = match env::var("ABRIAL_API_KEYS") {
        Ok(spec) if !spec.trim().is_empty() => match parse_api_keyring(&spec) {
            Ok(ring) => (ring.roles, ring.actors),
            Err(e) => {
                eprintln!("error: invalid ABRIAL_API_KEYS: {e}");
                return ExitCode::FAILURE;
            }
        },
        _ => (BTreeMap::new(), BTreeMap::new()),
    };
    let rate_limit_rps = env::var("ABRIAL_RATE_LIMIT_RPS")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&v| v > 0);
    let rate_limit_burst = env::var("ABRIAL_RATE_LIMIT_BURST")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or_else(|| {
            rate_limit_rps
                .map(|r| r.saturating_mul(2).max(10))
                .unwrap_or(20)
        });
    let access_log = env::var("ABRIAL_ACCESS_LOG")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);

    let mut cfg = ServerConfig {
        host: env::var("API_HOST").unwrap_or_else(|_| "127.0.0.1".to_string()),
        port: env::var("API_PORT")
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(8000),
        cors_origin: env::var("CORS_ALLOW_ORIGIN").unwrap_or_else(|_| "*".to_string()),
        static_dir: env::var("STATIC_DIR").ok().map(PathBuf::from),
        load_demos: true,
        roget_path: env::var("ROGET_DDL_PATH")
            .ok()
            .map(PathBuf::from)
            .or_else(discover_roget_path),
        data_dir: env::var("DATA_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from),
        auth_tokens,
        auth_actors,
        rate_limit_rps,
        rate_limit_burst,
        access_log,
    };

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--host" if i + 1 < args.len() => {
                cfg.host = args[i + 1].clone();
                i += 2;
            }
            "--port" if i + 1 < args.len() => {
                match args[i + 1].parse::<u16>() {
                    Ok(p) => cfg.port = p,
                    Err(_) => {
                        eprintln!("error: invalid --port '{}'", args[i + 1]);
                        return ExitCode::FAILURE;
                    }
                }
                i += 2;
            }
            "--cors" if i + 1 < args.len() => {
                cfg.cors_origin = args[i + 1].clone();
                i += 2;
            }
            "--static-dir" if i + 1 < args.len() => {
                cfg.static_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--roget-path" if i + 1 < args.len() => {
                cfg.roget_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--data-dir" if i + 1 < args.len() => {
                cfg.data_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--api-keys" if i + 1 < args.len() => {
                match parse_api_keyring(&args[i + 1]) {
                    Ok(ring) => {
                        cfg.auth_tokens = ring.roles;
                        cfg.auth_actors = ring.actors;
                    }
                    Err(e) => {
                        eprintln!("error: invalid --api-keys: {e}");
                        return ExitCode::FAILURE;
                    }
                }
                i += 2;
            }
            "--rate-limit-rps" if i + 1 < args.len() => {
                match args[i + 1].parse::<u32>() {
                    Ok(r) if r > 0 => {
                        cfg.rate_limit_rps = Some(r);
                        cfg.rate_limit_burst = r.saturating_mul(2).max(10);
                    }
                    _ => {
                        eprintln!("error: invalid --rate-limit-rps '{}'", args[i + 1]);
                        return ExitCode::FAILURE;
                    }
                }
                i += 2;
            }
            "--access-log" => {
                cfg.access_log = true;
                i += 1;
            }
            "--no-demos" => {
                cfg.load_demos = false;
                i += 1;
            }
            other => {
                eprintln!("error: unknown option '{other}'");
                return ExitCode::FAILURE;
            }
        }
    }

    match run_blocking(cfg) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run_healthcheck(addr: &str) -> ExitCode {
    let Ok(mut stream) = TcpStream::connect(addr) else {
        eprintln!("healthcheck failed: unable to connect to {addr}");
        return ExitCode::FAILURE;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let req = format!("GET /api/v1/health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        return ExitCode::FAILURE;
    }
    let mut resp = String::new();
    if stream.read_to_string(&mut resp).is_err() {
        return ExitCode::FAILURE;
    }
    if resp.starts_with("HTTP/1.1 200") && resp.contains("\"status\":\"healthy\"") {
        ExitCode::SUCCESS
    } else {
        eprintln!("healthcheck failed: unexpected response");
        ExitCode::FAILURE
    }
}
