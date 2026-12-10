//! `lazycat-api` binary (Đợt 2 skeleton).
//!
//! Env:
//! - `BUNDLE_FILE` (default `/var/lib/lazycat/bundle.json`)
//! - `DATA_DIR` (default `/var/lib/lazycat`)
//! - `PUBLIC_SOCK` (default: argv[1], else `/var/run/lazycat.sock` —
//!   supervisord passes the socket path positionally)
//! - `PUBLIC_TCP` (default `127.0.0.1:8080`)
//!
//! DB is not wired yet (Đợt 3/4); the state is stateless. A missing/invalid
//! bundle disables tenant routes but `/healthz` stays up (degraded, see
//! `docs/06 §8`).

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
        .unwrap_or_else(|| "/var/run/lazycat.sock".to_string());
    let public_tcp: SocketAddr = env_or("PUBLIC_TCP", "127.0.0.1:8080")
        .parse()
        .expect("PUBLIC_TCP must be host:port");
    let bundle_file = env_or("BUNDLE_FILE", "/var/lib/lazycat/bundle.json");
    let data_dir = PathBuf::from(env_or("DATA_DIR", "/var/lib/lazycat"));

    let state = AppState::stateless();

    let mut configures = Vec::new();
    match data::load_bundle(&bundle_file) {
        Ok(bundle) => {
            for runtime in data::runtimes_from_bundle(&bundle) {
                let slug = runtime.slug.clone();
                configures.push(api::tenant_module(&slug, runtime, data_dir.clone()).configure());
            }
        }
        Err(e) => {
            eprintln!("lazycat-api: bundle load failed ({e}); tenant routes disabled");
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
