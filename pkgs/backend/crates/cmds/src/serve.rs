//! `backend server` — boot the public listener (UDS + loopback TCP).
//!
//! Env (see `docs/08 §2` for the full table):
//! - `DATA_DIR` (required; unusable → exit non-zero, fail fast)
//! - `BUNDLE_FILE` (default `/var/lib/lazycat/bundle.json`; on first start a
//!   missing/invalid file is generated from Postgres before the listener
//!   binds, then loaded; if generation is unavailable it degrades: listener
//!   up, `/healthz` 200, no tenant routes)
//! - `SHEET_SOURCE` (`google` default | `csv` | `db`), `SHEET_ID_<SLUG_UPPER>`,
//!   `GOOGLE_SA_JSON_PATH`, `REFRESH_INTERVAL` (default `15m`),
//!   `SHEETS_DIR` (CSV mode)
//! - `DATABASE_URL` (optional; unset or unreachable → snapshot.json-only
//!   mode, ingest routes unmounted), `INGEST_SECRET_<SLUG_UPPER>`
//! - `GRAPHQL_INTROSPECTION` (`true` → introspection on; default off)
//! - `PUBLIC_SOCK` (default `/var/run/backend.sock`; `--sock` overrides)
//! - `PUBLIC_TCP` (default `127.0.0.1:8080`; `--public-tcp` overrides)
//!
//! Boot per tenant: warm start (DB active version → `snapshot.json` →
//! NotReady, M1.3 + `docs/08 §4.4`) → one immediate background refresh
//! (Sheet/CSV modes only; `db` mode has no source to pull) → refresh
//! loop + webhook (same modes) + ingest surface (when the store is up).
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
        // DB mode: nothing to pull — rows arrive via the ingest API.
        data::SheetSource::Db => None,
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

/// Run the public listener until killed. `public_sock` / `public_tcp`
/// come from the CLI flags and fall back to `PUBLIC_SOCK` / `PUBLIC_TCP`
/// env, then the container defaults.
pub async fn run(
    public_sock: Option<PathBuf>,
    public_tcp: Option<SocketAddr>,
) -> std::io::Result<()> {
    let public_sock = public_sock
        .or_else(|| {
            std::env::var("PUBLIC_SOCK")
                .ok()
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| PathBuf::from("/var/run/backend.sock"));
    let public_tcp = public_tcp.unwrap_or_else(|| {
        env_or("PUBLIC_TCP", "127.0.0.1:8080")
            .parse()
            .expect("PUBLIC_TCP must be host:port")
    });

    // Fail fast on unusable DATA_DIR / malformed interval (operator error).
    let cfg = match data::DataConfig::from_env() {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("backend: config error ({e}); exiting");
            std::process::exit(2);
        }
    };

    // First start: generate the tenant bundle from Postgres before loading it
    // and before binding the listener, so Astro/nginx never start on a stale or
    // missing host → tenant map. An existing valid bundle is reused as-is.
    match data::bundle_generate::ensure_bundle(std::path::Path::new(&cfg.bundle_file)).await {
        Ok(data::bundle_generate::BundleState::Existing) => {
            eprintln!("backend: bundle reused ({})", cfg.bundle_file);
        }
        Ok(data::bundle_generate::BundleState::Generated) => {
            eprintln!("backend: bundle generated from database ({})", cfg.bundle_file);
        }
        Err(e) => {
            // Fail closed when a database is configured: the tenant map comes
            // from Postgres, and serving a stale/absent bundle would let nginx
            // and Astro answer with host → tenant mappings that are not true.
            // Without DATABASE_URL there is nothing to generate from, so keep
            // the image fixture / degraded boot documented in docs/06 §8.
            let db_configured = std::env::var("DATABASE_URL")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .or_else(|| std::env::var("DB_DSN").ok().filter(|v| !v.trim().is_empty()))
                .is_some();
            if db_configured {
                eprintln!("backend: cannot generate bundle from database ({e}); exiting so the supervisor retries");
                std::process::exit(1);
            }
            eprintln!("backend: bundle not generated ({e}); DATABASE_URL unset, continuing without tenant routes");
        }
    }

    let state = AppState::stateless();

    // DB-truth catalog store (optional): `DATABASE_URL` unset or Postgres
    // unreachable degrades to snapshot.json-only operation and leaves the
    // ingest surface unmounted — the public listener must still boot.
    let store: Option<Arc<dyn data::CatalogStore>> = match std::env::var("DATABASE_URL") {
        Ok(url) if !url.is_empty() => match data::PgCatalogStore::connect(&url).await {
            Ok(s) => {
                eprintln!("backend: catalog store connected (Postgres)");
                Some(Arc::new(s))
            }
            Err(e) => {
                eprintln!("backend: catalog store connect failed ({e}); continuing without DB");
                None
            }
        },
        _ => {
            eprintln!("backend: DATABASE_URL unset; catalog store disabled (snapshot.json only)");
            None
        }
    };

    let mut configures: Vec<Configure> = Vec::new();

    // S3 object store for `/img/<src>`. When S3_BUCKET is unset the route
    // stays mounted and serves the default image so product images never 404.
    let image_store: Option<Arc<dyn crate::api::s3::ObjectStore>> =
        match crate::api::s3::S3Store::from_env().await {
            Some(store) => {
                eprintln!("backend: image store ready (bucket via S3_BUCKET)");
                Some(Arc::new(store))
            }
            None => {
                eprintln!("backend: S3_BUCKET unset; /img/ serves the default image");
                None
            }
        };
    let mut image_tenants: std::collections::HashMap<String, Arc<data::TenantRuntime>> =
        std::collections::HashMap::new();

    // Admin tenant lookup endpoints (/api/admin/v1/tenant/{host}/id and
    // /auth-config) used by nginx to resolve hosts. Registered globally so
    // they exist regardless of which tenants are in the bundle.
    configures.push(std::sync::Arc::new(admin::admin::configure()));

    match data::load_bundle(&cfg.bundle_file) {
        Ok(bundle) => {
            let mut runtimes_by_slug: std::collections::HashMap<String, Arc<data::TenantRuntime>> =
                std::collections::HashMap::new();
            for runtime in data::runtimes_from_bundle(&bundle, &cfg) {
                let slug = runtime.slug.clone();
                data::warm_start(&runtime, store.as_deref()).await;
                runtimes_by_slug.insert(slug.clone(), runtime.clone());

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
                    configures.push(crate::api::webhook_configure(
                        slug.clone(),
                        runtime.clone(),
                        source,
                        cfg.clone(),
                    ));
                }

                if let Some(store) = &store {
                    configures.push(crate::api::ingest_configure(
                        slug.clone(),
                        runtime.clone(),
                        store.clone(),
                        cfg.clone(),
                    ));
                }

                configures.push(
                    crate::api::tenant_module(
                        &slug,
                        runtime,
                        cfg.data_dir.clone(),
                        cfg.graphql_introspection,
                    )
                    .configure(),
                );
            }

            // One host-aware `/img/<src>` route for every tenant: Host selects
            // the tenant filemap; misses fall back to the default image.
            for (host, slug) in &bundle.hosts {
                if let Some(runtime) = runtimes_by_slug.get(slug) {
                    image_tenants.insert(host.clone(), runtime.clone());
                }
            }
        }
        Err(e) => {
            eprintln!("backend: bundle load failed ({e}); tenant routes disabled");
        }
    }

    configures.push(crate::api::images::image_configure_hosts(
        image_tenants,
        image_store,
    ));

    let listener = Listener::new(
        vec![Binding::Uds(public_sock), Binding::Tcp(public_tcp)],
        configures,
    );
    serve_all(vec![listener], state).await
}
