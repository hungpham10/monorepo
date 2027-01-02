use actix_web::body::{BoxBody, EitherBody, MessageBody};
use actix_web::dev::{ServiceRequest, ServiceResponse};
use actix_web::middleware::{from_fn, Next};
use actix_web::{App, HttpServer, get, web};
use actix_web_prom::{PrometheusMetricsBuilder, StreamLog};
use std::fs::remove_file;
use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use crate::AppState;

/// One route group. Closures have unique types, so callers box them.
pub type Configure = Arc<dyn Fn(&mut web::ServiceConfig) + Send + Sync>;

/// Pre-routing URI rewrite hook. Returning `Some(target)` replaces the request
/// path before Actix matches routes (the query string is preserved). Hooks are
/// synchronous so the hot path stays independent from remote config lookups.
pub type RouteRewrite = Arc<dyn Fn(&ServiceRequest) -> Option<String> + Send + Sync>;

/// Apply the first matching rewrite to `req`'s path before Actix matches
/// routes. The query string is preserved; hooks are synchronous so the hot
/// path stays independent from remote config lookups.
async fn apply_rewrites<B: MessageBody>(
    rewrites: &[RouteRewrite],
    mut req: ServiceRequest,
    next: Next<B>,
) -> Result<ServiceResponse<B>, actix_web::Error> {
    for rewrite in rewrites {
        if let Some(target) = rewrite(&req) {
            let mut uri = target;
            if !uri.contains('?') {
                let query = req.query_string();
                if !query.is_empty() {
                    uri.push('?');
                    uri.push_str(query);
                }
            }
            if let Ok(parsed) = uri.parse::<actix_web::http::Uri>() {
                // Actix matches routes against the `Path<Url>` cached on the
                // request (`match_info_mut()`), not `head.uri`, so both must be
                // updated or the router still sees the original path.
                let url = actix_web::dev::Url::new(parsed.clone());
                req.match_info_mut()
                    .update_with_reindex(url, |idx| idx.min(parsed.path().len() as u16 - 1));
                req.head_mut().uri = parsed;
            }
            break;
        }
    }
    next.call(req).await
}

/// One socket a listener binds: a Unix socket path or a TCP address.
#[derive(Debug, Clone)]
pub enum Binding {
    Uds(PathBuf),
    Tcp(SocketAddr),
}

/// One `HttpServer`'s worth of routes: binds every `bindings` socket and
/// applies every `configures` closure to each worker.
#[derive(Clone)]
pub struct Listener {
    pub bindings: Vec<Binding>,
    pub configures: Vec<Configure>,
    pub route_rewrites: Vec<RouteRewrite>,
}

impl Listener {
    pub fn new(bindings: Vec<Binding>, configures: Vec<Configure>) -> Self {
        Self {
            bindings,
            configures,
            route_rewrites: Vec::new(),
        }
    }

    /// Add a pre-routing URI rewrite hook (for DB-backed legacy aliases).
    pub fn with_route_rewrite(mut self, rewrite: RouteRewrite) -> Self {
        self.route_rewrites.push(rewrite);
        self
    }
}

/// Remove stale socket files so a previous crashed process cannot block the
/// next bind. Missing files are expected on first boot and ignored.
pub fn prepare_bindings(listeners: &[Listener]) -> Result<(), Error> {
    for listener in listeners {
        for binding in &listener.bindings {
            if let Binding::Uds(path) = binding {
                let _ = remove_file(path);
            }
        }
    }
    Ok(())
}

fn prometheus() -> Result<actix_web_prom::PrometheusMetrics, Error> {
    PrometheusMetricsBuilder::new("api")
        .endpoint("/metrics")
        .build()
        .map_err(|error| {
            Error::new(
                ErrorKind::BrokenPipe,
                format!("build prometheus metric failed: {error}"),
            )
        })
}

/// `uid`/`gid` of the `nginx` system user, or `None` when the user does not
/// exist (e.g. on a host without nginx). Read from passwd/group so the ids
/// match the image instead of assuming 1000.
fn nginx_ids() -> Option<(u32, u32)> {
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    let group = std::fs::read_to_string("/etc/group").ok()?;
    let mut uid = None;
    let mut gid = None;

    for line in passwd.lines() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() >= 4 && parts[0] == "nginx" {
            uid = parts[2].parse().ok();
            break;
        }
    }
    let uid = uid?;

    for line in group.lines() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() >= 4 && parts[0] == "nginx" {
            gid = parts[2].parse().ok();
            break;
        }
    }
    gid.map(|gid| (uid, gid))
}

fn build_server(listener: Listener, data: AppState) -> Result<actix_web::dev::Server, Error> {
    let prometheus = prometheus()?;
    let configures = listener.configures.clone();
    let route_rewrites = listener.route_rewrites.clone();

    let mut server = HttpServer::new({
        let data = data.clone();
        let prometheus = prometheus.clone();
        let configures = configures.clone();
        let route_rewrites = route_rewrites.clone();
        move || {
            let rewrites = route_rewrites.clone();
            let app = App::new()
                .app_data(web::Data::new(data.clone()))
                .wrap(prometheus.clone())
                .wrap(from_fn(
                    move |req: ServiceRequest,
                          next: Next<EitherBody<StreamLog<BoxBody>, StreamLog<String>>>| {
                        let rewrites = rewrites.clone();
                        async move { apply_rewrites(&rewrites, req, next).await }
                    },
                ))
                .service(health);

            let mut app = app;
            for configure in &configures {
                let configure = configure.clone();
                app = app.configure(move |cfg| configure(cfg));
            }

            app
        }
    });

    for binding in &listener.bindings {
        server = match binding {
            Binding::Uds(path) => {
                let bound = server.bind_uds(path)?;
                // axum creates unix sockets as 0755 owned by the backend's uid,
                // so the nginx worker cannot connect when the backend runs as
                // root. Hand the socket to nginx:nginx with group write access
                // so the unprivileged nginx worker can connect without making
                // the socket world-writable. The image runs nginx workers as
                // the same nginx user (see Earthfile).
                if let Some((uid, gid)) = nginx_ids() {
                    let _ = std::os::unix::fs::chown(path, Some(uid), Some(gid));
                }
                let _ = std::fs::set_permissions(
                    path,
                    std::os::unix::fs::PermissionsExt::from_mode(0o660),
                );
                bound
            }
            Binding::Tcp(addr) => server.bind(*addr)?,
        };
    }

    Ok(server.run())
}

/// Run every listener concurrently on the shared state until one fails or all
/// shut down. Each listener gets its own `HttpServer` (and prometheus
/// registry) but the same `AppState` clone.
pub async fn serve_all(listeners: Vec<Listener>, state: AppState) -> Result<(), Error> {
    prepare_bindings(&listeners)?;

    let mut servers = Vec::with_capacity(listeners.len());
    for listener in listeners {
        servers.push(build_server(listener, state.clone())?);
    }

    let mut handles = Vec::with_capacity(servers.len());
    for server in servers {
        handles.push(actix_rt::spawn(server));
    }

    for handle in handles {
        match handle.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(e),
            Err(e) => {
                return Err(Error::other(format!("server task failed: {e}")));
            }
        }
    }
    Ok(())
}

#[get("/healthz")]
async fn health() -> actix_web::HttpResponse {
    actix_web::HttpResponse::Ok().body("ok")
}

#[actix_web::main]
pub async fn serve(path: String, data: AppState, configures: Vec<Configure>) -> Result<(), Error> {
    serve_all(
        vec![Listener::new(
            vec![Binding::Uds(PathBuf::from(path))],
            configures,
        )],
        data,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_bindings_removes_stale_socket_file() {
        let dir = std::env::temp_dir().join(format!("lazycat-restapi-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let stale = dir.join("stale.sock");
        std::fs::write(&stale, b"stale").expect("write stale file");

        let listeners = vec![Listener::new(vec![Binding::Uds(stale.clone())], Vec::new())];
        prepare_bindings(&listeners).expect("prepare");
        assert!(!stale.exists(), "stale socket file must be removed");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
