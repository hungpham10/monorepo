//! `backend` binary.
//!
//! Env (see `docs/08 §2` for the full table):
//! - `DATA_DIR` (required; unusable → exit non-zero, fail fast)
//! - `BUNDLE_FILE` (default `/var/lib/lazycat/bundle.json`; missing/invalid →
//!   degraded: listener up, `/healthz` 200, no tenant routes)
//! - `SHEET_SOURCE` (`google` default | `csv`), `SHEET_ID_<SLUG_UPPER>`,
//!   `GOOGLE_SA_JSON_PATH`, `REFRESH_INTERVAL` (default `15m`),
//!   `SHEETS_DIR` (CSV mode)
//! - `GRAPHQL_INTROSPECTION` (`true` → introspection on; default off)
//! - `PUBLIC_SOCK` (default: argv[1], else `/var/run/backend.sock` —
//!   supervisord passes the socket path positionally)
//! - `PUBLIC_TCP` (default `127.0.0.1:8080`)
//!
//! Boot per tenant (M1.3): warm start from the persisted snapshot → one
//! immediate background refresh → refresh loop + webhook registration.
//! A missing/invalid bundle disables tenant routes but never crashes the
//! public listener (`docs/06 §8`).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use library_restapi::{AppState, Binding, Configure, Listener, serve_all};

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

fn source_for(
    cfg: &data::DataConfig,
    slug: &str,
    sheet_id: Option<String>,
) -> Option<Arc<dyn data::Source>> {
    match cfg.sheet_source {
        data::SheetSource::Csv => Some(Arc::new(data::CsvSource::new(cfg.sheets_dir(slug)))),
        data::SheetSource::Google => match (sheet_id, cfg.google_sa_path()) {
            (Some(id), Some(path)) => Some(Arc::new(data::GoogleSource::new(id, path))),
            _ => {
                eprintln!(
                    "backend: slug={slug} Google source not configured (SHEET_ID_{} / GOOGLE_SA_JSON_PATH); tenant stays on warm-start snapshot",
                    data::slug_upper(slug)
                );
                None
            }
        },
    }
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

    let mut configures: Vec<Configure> = Vec::new();
    match data::load_bundle(&cfg.bundle_file) {
        Ok(bundle) => {
            for runtime in data::runtimes_from_bundle(&bundle, &cfg) {
                let slug = runtime.slug.clone();
                data::warm_start(&runtime);

                if let Some(source) = source_for(&cfg, &slug, runtime.cfg().sheet_id.clone()) {
                    // Immediate first refresh (CSV dev / cold boot), then loop.
                    let rt = runtime.clone();
                    let src = source.clone();
                    actix_web::rt::spawn(async move {
                        match data::run_refresh(&rt, src.as_ref()).await {
                            Ok(snap) => eprintln!(
                                "boot refresh slug={} version={}",
                                rt.slug, snap.data_version
                            ),
                            Err(e) => eprintln!("boot refresh slug={} failed: {e}", rt.slug),
                        }
                    });
                    data::spawn_refresh_loop(runtime.clone(), source.clone(), cfg.refresh_interval);
                    configures.push(api::webhook_configure(
                        slug.clone(),
                        runtime.clone(),
                        source,
                        cfg.clone(),
                    ));
                }

                configures.push(
                    api::tenant_module(
                        &slug,
                        runtime,
                        cfg.data_dir.clone(),
                        cfg.graphql_introspection,
                    )
                    .configure(),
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
