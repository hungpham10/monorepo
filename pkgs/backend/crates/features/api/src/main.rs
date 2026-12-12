//! `backend` binary.
//!
//! Env (see `docs/08 §2` for the full table):
//! - `DATA_DIR` (required; unusable → exit non-zero, fail fast)
//! - `BUNDLE_FILE` (default `/var/lib/lazycat/bundle.json`; missing/invalid →
//!   degraded: listener up, `/healthz` 200, no tenant routes)
//! - `SHEET_SOURCE` (`google` default | `csv`), `SHEET_ID_<SLUG_UPPER>`,
//!   `REFRESH_INTERVAL` (default `15m`)
//! - `PUBLIC_SOCK` (default: argv[1], else `/var/run/backend.sock` —
//!   supervisord passes the socket path positionally)
//! - `PUBLIC_TCP` (default `127.0.0.1:8080`)
//!
//! Sheet → Snapshot wiring (warm start, refresh loop) lands in M1.2/M1.3;
//! DB is not wired yet (M1.5). A missing/invalid bundle disables tenant
//! routes but never crashes the public listener (`docs/06 §8`).

use std::net::SocketAddr;
use std::path::PathBuf;

use library_restapi::{AppState, Binding, Listener, serve_all};

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    let public_sock = std::env::var("PUBLIC_SOCK")
        .ok()
        .or_else(|| std::env::args().nth(1))
        .unwrap_or_else(|| "/var/run/backend.sock".to_string());
    let public_tcp: SocketAddr = env_or("PUBLIC_TCP", "127.0.0.1:8080")
        .parse()
        .expect("PUBLIC_TCP must be host:port");

    // Fail fast on unusable DATA_DIR / malformed interval (operator error).
    let cfg = match data::DataConfig::from_env() {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("backend: config error ({e}); exiting");
            std::process::exit(2);
        }
    };

    let state = AppState::stateless();

    let mut configures = Vec::new();
    match data::load_bundle(&cfg.bundle_file) {
        Ok(bundle) => {
            for runtime in data::runtimes_from_bundle(&bundle, &cfg) {
                let slug = runtime.slug.clone();
                if matches!(cfg.sheet_source, data::SheetSource::Google)
                    && runtime.cfg().sheet_id.is_none()
                {
                    eprintln!(
                        "backend: slug={slug} SHEET_ID_{} not set; tenant stays NotReady (degraded)",
                        data::slug_upper(&slug)
                    );
                }
                configures.push(
                    api::tenant_module(&slug, runtime, cfg.data_dir.clone()).configure(),
                );
            }
        }
        Err(e) => {
            eprintln!("backend: bundle load failed ({e}); tenant routes disabled");
        }
    }

    let listener = Listener::new(
        vec![
            Binding::Uds(PathBuf::from(public_sock)),
            Binding::Tcp(public_tcp),
        ],
        configures,
    );
    serve_all(vec![listener], state).await
}
