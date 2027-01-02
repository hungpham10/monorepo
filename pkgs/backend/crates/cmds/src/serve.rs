//! `backend server` — boot the public listener (UDS + loopback TCP).
//!
//! Env (see `docs/08 §2` for the full table):
//! - `DATA_DIR` (required; unusable → exit non-zero, fail fast)
//! - `BUNDLE_FILE` (default `/var/lib/lazycat/bundle.json`; on first start a
//!   missing/invalid file is generated from Postgres before the listener
//!   binds, then loaded; if generation is unavailable it degrades: listener
//!   up, `/healthz` 200, tenant API returns `503` + `Retry-After`)
//! - `SHEET_SOURCE` (`google` default | `csv` | `db`), `SHEET_ID_<SLUG_UPPER>`,
//!   `GOOGLE_SA_JSON_PATH`, `REFRESH_INTERVAL` (default `15m`),
//!   `SHEETS_DIR` (CSV mode)
//! - `DB_DSN` (canonical; optional for the public listener — unset or
//!   unreachable → snapshot.json-only mode, ingest routes unmounted).
//!   `DATABASE_URL` is a legacy fallback only.
//! - `INGEST_SECRET_<SLUG_UPPER>`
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

/// Shared runtime DB pool options kept small for production's connection cap.
async fn connect_runtime_db(url: &str) -> Result<sea_orm::DatabaseConnection, sea_orm::DbErr> {
    use std::time::Duration;

    let mut opt = sea_orm::ConnectOptions::new(url.to_string());
    opt.max_connections(4)
        .min_connections(0)
        .connect_timeout(Duration::from_secs(10))
        .acquire_timeout(Duration::from_secs(10))
        .idle_timeout(Duration::from_secs(30))
        .max_lifetime(Duration::from_secs(300));
    sea_orm::Database::connect(opt).await
}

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

    // S3 settings may live in Infisical. Build the secret source once and
    // pass it to the storage/admin loaders; they still prefer env values.
    let secret_source: Arc<secret::Secret> = match secret::Secret::new().await {
        Ok(secret) => Arc::new(secret),
        Err(e) => {
            eprintln!("backend: Infisical secret init failed ({e}); using env-only secrets");
            Arc::new(secret::Secret::stateless())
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
            eprintln!(
                "backend: bundle generated from database ({})",
                cfg.bundle_file
            );
        }
        Err(e) => {
            // Warm-start degraded mode (`docs/06 §8`): when the bundle is
            // missing/invalid and the exporter cannot rebuild it, keep the
            // public listener up (`/healthz` 200) and answer API requests with
            // 503 + `Retry-After` instead of crashing the process.
            eprintln!("backend: bundle unavailable ({e}); starting in degraded mode (API 503)");
        }
    }

    let state = AppState::stateless();

    // DB-truth catalog store (optional): `DB_DSN` unset or Postgres
    // unreachable degrades to snapshot.json-only operation and leaves the
    // ingest surface unmounted — the public listener must still boot.
    let store: Option<Arc<dyn data::CatalogStore>> = match data::bundle_generate::database_dsn() {
        Some(url) => match data::PgCatalogStore::connect(&url).await {
            Ok(s) => {
                eprintln!("backend: catalog store connected (Postgres)");
                Some(Arc::new(s))
            }
            Err(e) => {
                eprintln!("backend: catalog store connect failed ({e}); continuing without DB");
                None
            }
        },
        None => {
            eprintln!("backend: DB_DSN unset; catalog store disabled (snapshot.json only)");
            None
        }
    };

    let mut configures: Vec<Configure> = Vec::new();

    // Shared runtime DB pool for investing, device auth, API-map, and
    // DB-backed legacy route aliases. `DB_DSN` unset/unreachable leaves these
    // surfaces disabled (public listener still boots).
    let runtime_db: Option<sea_orm::DatabaseConnection> =
        match data::bundle_generate::database_dsn() {
            Some(url) => match connect_runtime_db(&url).await {
                Ok(db) => Some(db),
                Err(e) => {
                    eprintln!("backend: runtime DB connect failed ({e}); DB-backed features disabled");
                    None
                }
            },
            None => None,
        };

    // Investing (OHCL/gold) — cần DB_DSN + MASTER_KEY (seal DSN/token). Thiếu
    // một trong hai thì không mount route nào (không crash listener).
    let mut api_map_ctx: Option<(sea_orm::DatabaseConnection, Arc<dynapi::DynApiService>)> = None;
    let mut device_svc: Option<Arc<device::DeviceService>> = None;
    let investing_svc: Option<Arc<investing::InvestingService>> = match (
        runtime_db.clone(),
        crypto::MasterKey::from_env(),
    ) {
        (Some(db), Ok(master_key)) => {
            let token_store =
                Arc::new(token::TokenStore::new(db.clone(), master_key.clone(), 300));
            let registry = Arc::new(dynapi::DynApiService::new(db.clone()));
            api_map_ctx = Some((db.clone(), registry.clone()));
            let devices = Arc::new(device::DeviceService::new(
                db.clone(),
                master_key,
                device::DeviceConfig::from_env(),
            ));
            device_svc = Some(devices.clone());
            match investing::InvestingService::new(db, registry, token_store)
                .map(|svc| svc.with_devices(devices))
            {
                Ok(svc) => {
                    eprintln!("investing: /api/<slug>/v1|v2/investing enabled");
                    Some(Arc::new(svc))
                }
                Err(e) => {
                    eprintln!("investing: init failed ({e}); routes disabled");
                    None
                }
            }
        }
        _ => None,
    };

    // Legacy inbound path aliases (`sys_api_route_alias`). The cache is a
    // snapshot refreshed in the background; lookups are synchronous before
    // Actix route matching so `/api` keeps its static fast path.
    let route_aliases = match runtime_db.clone() {
        Some(db) => {
            let cache = crate::api::route_alias::load_or_empty(&db).await;
            let secs = env_or("API_ROUTE_ALIAS_REFRESH_SECS", "30")
                .parse::<u64>()
                .ok()
                .filter(|s| (1..=3600).contains(s))
                .unwrap_or(30);
            crate::api::route_alias::spawn_refresh(
                db,
                cache.clone(),
                std::time::Duration::from_secs(secs),
            );
            Some(cache)
        }
        None => None,
    };

    if let Some(devices) = &device_svc {
        configures.push(std::sync::Arc::new(device::routes::configure(
            devices.clone(),
        )));
    }

    // S3 object store for `/img/<src>`. When S3_BUCKET is unavailable in
    // env/Infisical the route stays mounted and serves the default image so
    // product images never 404.
    let image_store: Option<Arc<dyn storage::ObjectStore>> =
        match storage::S3Store::from_env_with_secret(&secret_source).await {
            Some(store) => {
                eprintln!("backend: image store ready (bucket via S3_BUCKET or Infisical)");
                Some(Arc::new(store))
            }
            None => {
                eprintln!(
                    "backend: S3_BUCKET unavailable in env/Infisical; /img/ serves the default image"
                );
                None
            }
        };
    let mut image_tenants: std::collections::HashMap<String, Arc<data::TenantRuntime>> =
        std::collections::HashMap::new();

    // Admin tenant lookup endpoints (/api/admin/v1/tenant/{host}/id and
    // /auth-config) used by nginx to resolve hosts. Registered globally so
    // they exist regardless of which tenants are in the bundle.
    configures.push(std::sync::Arc::new(admin::configure(api_map_ctx)));

    let mut bundle_loaded = false;
    let mut petverse_tenant_id: Option<i64> = None;
    // Bundle + its runtimes, kept alive so the X1.5 reload watcher can
    // swap tenant edge config in place when the bundle file changes.
    let mut bundle_and_runtimes: Option<(bundle::Bundle, Vec<Arc<data::TenantRuntime>>)> = None;
    match data::load_bundle(&cfg.bundle_file) {
        Ok(bundle) => {
            bundle_loaded = true;
            let mut runtimes_by_slug: std::collections::HashMap<String, Arc<data::TenantRuntime>> =
                std::collections::HashMap::new();
            for runtime in data::runtimes_from_bundle(&bundle, &cfg) {
                let slug = runtime.slug.clone();
                data::warm_start(&runtime, store.as_deref()).await;
                runtimes_by_slug.insert(slug.clone(), runtime.clone());
                if slug == "petverse" {
                    petverse_tenant_id = Some(runtime.tenant_id);
                }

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

                if investing_svc.is_some() {
                    configures.push(std::sync::Arc::new(investing::configure(&slug)) as Configure);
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
                        investing_svc.clone(),
                    )
                    .configure(),
                );
            }

            // Global app data for the investing handlers: the shared service plus a
            // slug→tenant map. The per-request Ctx extractor reads both, so
            // routes for different tenants no longer share one Ctx instance.
            let slug_tenants: std::collections::HashMap<String, i64> = runtimes_by_slug
                .iter()
                .map(|(slug, runtime)| (slug.clone(), runtime.tenant_id))
                .collect();
            if let Some(svc) = &investing_svc {
                let svc = svc.clone();
                let map = slug_tenants;
                configures.push(std::sync::Arc::new(
                    move |cfg: &mut actix_web::web::ServiceConfig| {
                        cfg.app_data(actix_web::web::Data::new(map.clone()))
                            .app_data(actix_web::web::Data::new(svc.clone()));
                    },
                ) as Configure);
            }

            // One host-aware `/img/<src>` route for every tenant: Host selects
            // the tenant filemap; misses fall back to the default image.
            for (host, slug) in &bundle.hosts {
                if let Some(runtime) = runtimes_by_slug.get(slug) {
                    image_tenants.insert(host.clone(), runtime.clone());
                }
            }
            bundle_and_runtimes = Some((bundle, runtimes_by_slug.values().cloned().collect()));
        }
        Err(e) => {
            eprintln!("backend: bundle load failed ({e}); API enters degraded mode (503)");
        }
    }

    // X1.5: own the live bundle state and poll BUNDLE_FILE so the edge
    // (when it is wired to consume rules) picks up new versions without a
    // restart. The /internal/ HTTP surface was removed as unused; this watcher
    // is the runtime path that matters and does not need an HTTP facade.
    if let Some((bundle, runtimes)) = bundle_and_runtimes.as_ref() {
        let reload_state = std::sync::Arc::new(data::tokio::sync::RwLock::new(
            data::reload::ReloadState::new(bundle.clone(), runtimes.clone()),
        ));
        let bundle_file = cfg.bundle_file.clone();
        actix_web::rt::spawn(async move {
            data::reload::watch(
                PathBuf::from(&bundle_file),
                reload_state,
                std::time::Duration::from_secs(5),
            )
            .await;
        });
    }

    if !bundle_loaded {
        configures.push(degraded_configure());
    }

    configures.push(crate::api::images::image_configure_hosts(
        image_tenants,
        image_store,
    ));

    // Admin API + exporter: authenticated routes live on their own Unix
    // socket (`/var/run/lazycat-admin.sock`, `ADMIN_SOCK` override). The
    // exporter loop is the single writer for `BUNDLE_FILE` after boot.
    let admin_sock = env_or("ADMIN_SOCK", "/var/run/lazycat-admin.sock");
    let admin_runtime = build_admin_runtime(&cfg.bundle_file, secret_source.clone()).await;
    // Tenant-scoped admin UI/API for Petverse rides the public listener but
    // reuses the admin services + OIDC/RBAC state built above.
    if let (Some(admin_state), Some(tenant_id)) = (admin_runtime.state.clone(), petverse_tenant_id) {
        configures.push(crate::api::tenant_admin::tenant_admin_configure(Arc::new(
            crate::api::tenant_admin::TenantAdminState {
                services: admin_state.services.clone(),
                slug: "petverse".to_string(),
                tenant_id,
                auth_state: admin_runtime.auth_state.clone(),
            },
        )));
    }
    let admin_listener = Listener::new(
        vec![Binding::Uds(PathBuf::from(admin_sock))],
        vec![std::sync::Arc::new(admin::configure_routes(admin_runtime))],
    );

    let mut listener = Listener::new(
        vec![Binding::Uds(public_sock), Binding::Tcp(public_tcp)],
        configures,
    );
    if let Some(cache) = route_aliases {
        listener = listener.with_route_rewrite(crate::api::route_alias::route_rewrite_hook(cache));
    }
    serve_all(vec![listener, admin_listener], state).await
}

fn degraded_configure() -> Configure {
    std::sync::Arc::new(|cfg: &mut actix_web::web::ServiceConfig| {
        cfg.route("/api/{tail:.*}", actix_web::web::route().to(degraded_api));
    })
}

async fn degraded_api() -> actix_web::HttpResponse {
    actix_web::HttpResponse::ServiceUnavailable()
        .insert_header(("Retry-After", "5"))
        .json(serde_json::json!({ "error": "bundle unavailable" }))
}

async fn build_admin_runtime(
    bundle_file: &str,
    secret: Arc<secret::Secret>,
) -> admin::AdminRuntime {
    let config = match admin::AdminConfig::from_env() {
        Ok(config) => config,
        Err(e) => {
            eprintln!("backend: admin services unavailable ({e}); admin API fails closed (503)");
            return admin::AdminRuntime::default();
        }
    };
    let services = match admin::AdminServices::connect_with_secret(&config, secret.clone()).await {
        Ok(services) => Arc::new(services),
        Err(e) => {
            eprintln!("backend: admin connect failed ({e}); admin API fails closed (503)");
            return admin::AdminRuntime::default();
        }
    };
    let exporter = Arc::new(data::bundle_generate::Exporter::new(
        services.db.clone(),
        services.master_key.clone(),
        PathBuf::from(bundle_file),
    ));
    let (trigger, _worker) = data::bundle_generate::spawn_export_loops(
        exporter.clone(),
        std::time::Duration::from_secs(2),
        std::time::Duration::from_secs(600),
    );
    let mut runtime = admin::AdminRuntime::new(services.clone(), exporter, trigger);
    match services.auth_state().await {
        Ok(auth_state) => runtime = runtime.with_auth_state(Some(auth_state)),
        Err(e) => eprintln!(
            "backend: admin auth unavailable ({e}); admin API returns 503 until auth is configured"
        ),
    }
    runtime
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{App, test};

    #[actix_web::test]
    async fn degraded_api_returns_503_with_retry_after() {
        let degraded = degraded_configure();
        let app = test::init_service(App::new().configure(|cfg| degraded(cfg))).await;
        let req = test::TestRequest::get()
            .uri("/api/petverse/v1/health")
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 503);
        assert_eq!(
            resp.headers()
                .get("Retry-After")
                .and_then(|v| v.to_str().ok()),
            Some("5")
        );
    }
}
