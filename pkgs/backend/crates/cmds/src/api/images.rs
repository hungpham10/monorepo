//! `/img/<src>` image route (`docs/06 §4`, `plans/dot-5-edge.md` S3.1).
//!
//! The path is a *source path* from the sheet: `/img/products/a.webp` resolves
//! through the tenant filemap to the S3 key `petverse/catalog/a.webp`. The
//! bucket, the key and the prefix never come from the request — only the
//! remainder after the matched `src` is used, and it is checked for traversal
//! before the key is built.
//!
//! Misses (no mapping, missing object, S3 not configured) return a deployment
//! default image with status 200, so a catalog row without an asset never
//! produces a broken `<img>` or a 404. Resolution is logged without
//! credentials.

use std::collections::HashMap;
use std::sync::Arc;

use actix_web::http::Method;
use actix_web::http::header::{
    CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE, ETAG, HOST, IF_NONE_MATCH, X_CONTENT_TYPE_OPTIONS,
};
use actix_web::{HttpRequest, HttpResponse, web};
use library_restapi::Configure;

use crate::api::image_map::{ImageTarget, resolve};
use storage::{Object, ObjectStore};

/// Deployment default image, overridable per environment (`DEFAULT_IMAGE`).
const DEFAULT_IMAGE: &str = "/img/default.webp";

/// Immutable cache: object paths are content-addressed by the pipeline.
const IMAGE_CACHE: &str = "public, max-age=86400, immutable";

/// Embedded fallback served when neither the object nor the configured
/// default image can be loaded. Keeps the route at 200 with a real image.
const FALLBACK_CONTENT_TYPE: &str = "image/svg+xml";
const FALLBACK_SVG: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="640" viewBox="0 0 640 640">"##,
    r##"<rect width="640" height="640" fill="#f3f4f6"/>"##,
    r##"<g fill="none" stroke="#c7cbd1" stroke-width="16" stroke-linecap="round" stroke-linejoin="round">"##,
    r##"<rect x="176" y="208" width="288" height="224" rx="24"/>"##,
    r##"<circle cx="248" cy="276" r="20"/>"##,
    r##"<path d="M200 400l80-80 64 64 40-40 56 56"/>"##,
    r##"</g></svg>"##,
);

pub struct ImagesState {
    /// Normalized host → tenant runtime (from the bundle's `hosts` map).
    tenants_by_host: HashMap<String, Arc<data::TenantRuntime>>,
    /// Single-tenant fallback (tests / direct backend requests without a
    /// configured host).
    fallback_tenant: Option<Arc<data::TenantRuntime>>,
    /// `None` when S3 is not configured; the route still serves the default.
    store: Option<Arc<dyn ObjectStore>>,
    default_image: String,
}

fn etag_for(key: &str) -> String {
    // Weak ETag derived from the key: stable across refreshes, no content hashing.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("W/\"{hash:x}\"")
}

fn normalize_host(host: &str) -> String {
    let host = host.trim().trim_end_matches('.');
    let host = if let Some(rest) = host.strip_prefix('[') {
        // IPv6 literal: `[::1]:80` → `::1`.
        rest.split(']').next().unwrap_or(rest)
    } else {
        host.split(':').next().unwrap_or(host)
    };
    let mut normalized = host.to_ascii_lowercase();
    if let Some(stripped) = normalized.strip_prefix("www.") {
        normalized = stripped.to_string();
    }
    normalized
}

fn tenant_for<'a>(
    state: &'a ImagesState,
    req: &HttpRequest,
) -> Option<&'a Arc<data::TenantRuntime>> {
    if let Some(host) = req
        .headers()
        .get(HOST)
        .and_then(|value| value.to_str().ok())
    {
        let normalized = normalize_host(host);
        if let Some(runtime) = state.tenants_by_host.get(&normalized) {
            return Some(runtime);
        }
    }
    state.fallback_tenant.as_ref()
}

async fn fetch_object(state: &ImagesState, key: &str) -> Option<Object> {
    state.store.as_ref()?.get(key).await
}

async fn object_response(object: Object, etag_key: &str) -> Option<HttpResponse> {
    let bytes = match object.body.collect().await {
        Ok(bytes) => bytes.into_bytes(),
        Err(err) => {
            eprintln!("image: failed to read S3 body for {etag_key} ({err})");
            return None;
        }
    };
    let len = bytes.len();
    Some(
        HttpResponse::Ok()
            .insert_header((CONTENT_TYPE, object.content_type))
            .insert_header((CONTENT_LENGTH, len))
            .insert_header((CACHE_CONTROL, IMAGE_CACHE))
            .insert_header((X_CONTENT_TYPE_OPTIONS, "nosniff"))
            .insert_header((ETAG, etag_for(etag_key)))
            .body(bytes),
    )
}

async fn fetch_key_response(state: &ImagesState, key: &str) -> Option<HttpResponse> {
    let object = fetch_object(state, key).await?;
    object_response(object, key).await
}

/// Embedded default image: always 200, never 404, valid image body.
fn fallback_response() -> HttpResponse {
    HttpResponse::Ok()
        .insert_header((CONTENT_TYPE, FALLBACK_CONTENT_TYPE))
        .insert_header((CONTENT_LENGTH, FALLBACK_SVG.len()))
        .insert_header((CACHE_CONTROL, "public, max-age=60"))
        .insert_header((X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .insert_header((ETAG, etag_for("__fallback__")))
        .body(FALLBACK_SVG)
}

/// Resolve `path` and load it; falls back to the configured default image
/// and then to the embedded placeholder when there is no mapping, the object
/// does not exist, or S3 is unavailable.
async fn load_image(
    state: &ImagesState,
    tenant: Option<&Arc<data::TenantRuntime>>,
    path: &str,
) -> HttpResponse {
    let Some(tenant) = tenant else {
        eprintln!("image: no tenant for {path}, using default");
        return default_image_response(state, None).await;
    };

    match resolve(tenant.files(), path) {
        None => {
            eprintln!("image: no filemap match for {path}, using default");
            default_image_response(state, Some(tenant)).await
        }
        Some(ImageTarget::Redirect { url, .. }) => {
            // Re-check at serve time: a hand-edited bundle must not turn the
            // image route into an open redirect.
            if let Err(e) = bundle::validate_redirect_url(&url) {
                eprintln!("image: ignoring unsafe redirect for {path}: {e}");
                return default_image_response(state, Some(tenant)).await;
            }
            redirect_response(&url)
        }
        Some(ImageTarget::Object { key, .. }) => match fetch_key_response(state, &key).await {
            Some(response) => response,
            None => {
                eprintln!("image: object missing for {path} (key {key}), using default");
                default_image_response(state, Some(tenant)).await
            }
        },
    }
}

/// External redirect: short cache so an admin can repoint it quickly.
fn redirect_response(url: &str) -> HttpResponse {
    HttpResponse::Found()
        .insert_header((actix_web::http::header::LOCATION, url))
        .insert_header((CACHE_CONTROL, "public, max-age=300"))
        .insert_header((X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .finish()
}

async fn default_image_response(
    state: &ImagesState,
    tenant: Option<&Arc<data::TenantRuntime>>,
) -> HttpResponse {
    let default_path = state
        .default_image
        .trim_start_matches("/img/")
        .trim_start_matches('/');
    if default_path.is_empty() {
        return fallback_response();
    }

    // First resolve the default through the tenant filemap so a tenant can
    // point DEFAULT_IMAGE at an S3 object like `/img/products/default.webp`.
    if let Some(tenant) = tenant
        && let Some(ImageTarget::Object { key, .. }) = resolve(tenant.files(), default_path)
        && let Some(response) = fetch_key_response(state, &key).await
    {
        return response;
    }

    // Then try the default path as a direct bucket key.
    if let Some(response) = fetch_key_response(state, default_path).await {
        return response;
    }

    fallback_response()
}

fn configure_state(state: ImagesState) -> Configure {
    let state = web::Data::new(state);
    Arc::new(move |config: &mut web::ServiceConfig| {
        config.service(
            web::resource("/img/{path:.*}")
                .app_data(state.clone())
                .route(web::get().to(actix_handler))
                .route(web::head().to(actix_handler)),
        );
    })
}

fn default_image_from_env() -> String {
    std::env::var("DEFAULT_IMAGE").unwrap_or_else(|_| DEFAULT_IMAGE.to_string())
}

/// `Configure` registering `/img/<src>` for one tenant.
///
/// Mounted inside each tenant listener so the filemap is the tenant's own:
/// the path is resolved with that tenant's `files`, never a global map.
pub fn image_configure(
    runtime: Arc<data::TenantRuntime>,
    store: Arc<dyn ObjectStore>,
) -> Configure {
    configure_state(ImagesState {
        tenants_by_host: HashMap::new(),
        fallback_tenant: Some(runtime),
        store: Some(store),
        default_image: default_image_from_env(),
    })
}

/// `Configure` registering a single host-aware `/img/<src>` route for every
/// tenant in the bundle. The Host header selects the tenant filemap; unknown
/// hosts fall back to the default image (never 404). When S3 is not configured
/// (`store` is `None`) the route stays mounted and serves the default image.
pub fn image_configure_hosts(
    tenants_by_host: HashMap<String, Arc<data::TenantRuntime>>,
    store: Option<Arc<dyn ObjectStore>>,
) -> Configure {
    let mut normalized: HashMap<String, Arc<data::TenantRuntime>> = HashMap::new();
    for (host, runtime) in tenants_by_host {
        normalized.insert(normalize_host(&host), runtime);
    }
    let fallback_tenant = if normalized.len() == 1 {
        normalized.values().next().cloned()
    } else {
        None
    };
    configure_state(ImagesState {
        tenants_by_host: normalized,
        fallback_tenant,
        store,
        default_image: default_image_from_env(),
    })
}

/// Same as [`image_configure`] with an explicit default image (used by tests).
pub fn image_configure_with_default(
    runtime: Arc<data::TenantRuntime>,
    store: Arc<dyn ObjectStore>,
    default_image: &str,
) -> Configure {
    configure_state(ImagesState {
        tenants_by_host: HashMap::new(),
        fallback_tenant: Some(runtime),
        store: Some(store),
        default_image: default_image.to_string(),
    })
}

/// Actix route for `/img/<src>`: streams the object, answers HEAD, and serves
/// the default image on any miss. Never returns 404 for a product image.
pub async fn actix_handler(req: HttpRequest, state: web::Data<ImagesState>) -> HttpResponse {
    let path = req.path().strip_prefix("/img/").unwrap_or("").to_string();
    let tenant = tenant_for(&state, &req).cloned();
    let image = load_image(&state, tenant.as_ref(), &path).await;

    let etag = image
        .headers()
        .get(ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let not_modified = etag
        .as_deref()
        .map(|etag| {
            req.headers()
                .get(IF_NONE_MATCH)
                .and_then(|value| value.to_str().ok())
                == Some(etag)
        })
        .unwrap_or(false);

    if not_modified {
        let mut builder = HttpResponse::NotModified();
        if let Some(etag) = etag {
            builder.append_header((ETAG, etag));
        }
        return builder.into();
    }
    if req.method() == Method::HEAD {
        let mut builder = HttpResponse::build(image.status());
        for (name, value) in image.headers() {
            builder.append_header((name.clone(), value.clone()));
        }
        return builder.finish();
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::http::header::HeaderName;
    use actix_web::{App, http::Method, test, web};
    use storage::guess_content_type;

    struct MockStore {
        objects: std::collections::HashMap<String, String>,
    }

    #[async_trait::async_trait]
    impl ObjectStore for MockStore {
        async fn get(&self, key: &str) -> Option<Object> {
            let data = self.objects.get(key)?;
            Some(Object {
                body: actix_web::web::Bytes::from(data.clone()).into(),
                content_type: guess_content_type(key),
            })
        }

        async fn put(
            &self,
            _key: &str,
            _body: Vec<u8>,
            _content_type: &str,
        ) -> Result<(), storage::StorageError> {
            Ok(())
        }

        async fn delete(&self, _key: &str) -> Result<(), storage::StorageError> {
            Ok(())
        }

        async fn list(&self, _prefix: &str) -> Result<Vec<String>, storage::StorageError> {
            Ok(Vec::new())
        }
    }

    fn file_rule(src: &str, dest: &str) -> bundle::FileRule {
        bundle::FileRule {
            src: src.to_string(),
            dest: dest.to_string(),
            mode: bundle::FileMode::S3,
            required_roles: vec![],
        }
    }

    fn redirect_rule(src: &str, url: &str) -> bundle::FileRule {
        bundle::FileRule {
            src: src.to_string(),
            dest: url.to_string(),
            mode: bundle::FileMode::Redirect,
            required_roles: vec![],
        }
    }

    fn runtime_with(files: Vec<bundle::FileRule>) -> Arc<data::TenantRuntime> {
        Arc::new(data::TenantRuntime::new(
            data::TenantDataConfig::new("petverse", 1, "Petverse", std::env::temp_dir()),
            None,
            Default::default(),
            files,
        ))
    }

    fn mock_store(objects: &[(&str, &str)]) -> Arc<dyn ObjectStore> {
        Arc::new(MockStore {
            objects: objects
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        })
    }

    async fn fetch(
        files: Vec<bundle::FileRule>,
        objects: &[(&str, &str)],
        default_image: &str,
        req: actix_web::test::TestRequest,
    ) -> (u16, HashMap<String, String>, Vec<u8>) {
        let store = mock_store(objects);
        let configure = image_configure_with_default(runtime_with(files), store, default_image);
        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(library_restapi::AppState::stateless()))
                .configure(move |cfg: &mut web::ServiceConfig| (*configure)(cfg)),
        )
        .await;
        let resp = test::call_service(&app, req.to_request()).await;
        let status = resp.status().as_u16();
        let headers = resp
            .headers()
            .iter()
            .map(|(k, v)| {
                (
                    k.as_str().to_ascii_lowercase(),
                    v.to_str().unwrap_or("").to_string(),
                )
            })
            .collect::<HashMap<_, _>>();
        let body = test::read_body(resp).await;
        (status, headers, body.to_vec())
    }

    fn get(uri: &str) -> actix_web::test::TestRequest {
        actix_web::test::TestRequest::get().uri(uri)
    }

    fn head(uri: &str) -> actix_web::test::TestRequest {
        actix_web::test::TestRequest::default()
            .method(Method::HEAD)
            .uri(uri)
    }

    #[actix_web::test]
    async fn mapped_object_serves_200_with_body_and_cache() {
        let files = vec![file_rule("/products/", "petverse/catalog/")];
        let (status, headers, body) = fetch(
            files,
            &[("petverse/catalog/a.webp", "IMAGEBYTES")],
            "/img/default.webp",
            get("/img/products/a.webp"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(headers.get(CONTENT_TYPE.as_str()).unwrap(), "image/webp");
        assert_eq!(headers.get(CACHE_CONTROL.as_str()).unwrap(), IMAGE_CACHE);
        assert_eq!(
            headers.get(X_CONTENT_TYPE_OPTIONS.as_str()).unwrap(),
            "nosniff"
        );
        assert_eq!(body, b"IMAGEBYTES");
    }

    #[actix_web::test]
    async fn traversal_is_blocked_and_falls_back_to_default() {
        let files = vec![
            file_rule("/products/", "petverse/catalog/"),
            file_rule("/", "petverse/catalog/"),
        ];
        let (status, _headers, body) = fetch(
            files,
            &[("petverse/catalog/default.webp", "FALLBACK")],
            "/img/default.webp",
            get("/img/../etc/passwd"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, b"FALLBACK");
    }

    #[actix_web::test]
    async fn missing_object_falls_back_to_default() {
        let files = vec![
            file_rule("/products/", "petverse/catalog/"),
            file_rule("/", "petverse/catalog/"),
        ];
        let (status, _headers, body) = fetch(
            files,
            &[("petverse/catalog/default.webp", "FALLBACK")],
            "/img/default.webp",
            get("/img/products/missing.png"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, b"FALLBACK");
    }

    #[actix_web::test]
    async fn no_mapping_falls_back_to_default() {
        let files = vec![
            file_rule("/products/", "petverse/catalog/"),
            file_rule("/", "petverse/catalog/"),
        ];
        let (status, _headers, body) = fetch(
            files,
            &[("petverse/catalog/default.webp", "FALLBACK")],
            "/img/default.webp",
            get("/img/other/logo.png"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, b"FALLBACK");
    }

    #[actix_web::test]
    async fn embedded_fallback_is_200_not_404() {
        let files = vec![file_rule("/products/", "petverse/catalog/")];
        let (status, headers, body) =
            fetch(files, &[], "/img/default.webp", get("/img/products/a.webp")).await;
        assert_eq!(status, 200);
        assert_eq!(
            headers.get(CONTENT_TYPE.as_str()).unwrap(),
            FALLBACK_CONTENT_TYPE
        );
        assert!(body.starts_with(b"<svg"));
    }

    #[actix_web::test]
    async fn head_request_returns_headers_only() {
        let files = vec![file_rule("/products/", "petverse/catalog/")];
        let (status, headers, body) = fetch(
            files,
            &[("petverse/catalog/a.webp", "IMAGEBYTES")],
            "/img/default.webp",
            head("/img/products/a.webp"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(headers.get(CONTENT_TYPE.as_str()).unwrap(), "image/webp");
        assert_eq!(body, b"");
    }

    #[actix_web::test]
    async fn if_none_match_returns_304() {
        let files = vec![file_rule("/products/", "petverse/catalog/")];
        let (status, headers, _) = fetch(
            files.clone(),
            &[("petverse/catalog/a.webp", "IMAGEBYTES")],
            "/img/default.webp",
            get("/img/products/a.webp"),
        )
        .await;
        assert_eq!(status, 200);
        let etag = headers.get("etag").expect("etag header").to_string();
        let req = actix_web::test::TestRequest::get()
            .uri("/img/products/a.webp")
            .insert_header((HeaderName::from_static("if-none-match"), etag));
        let (status, _headers, body) = fetch(
            files,
            &[("petverse/catalog/a.webp", "IMAGEBYTES")],
            "/img/default.webp",
            req,
        )
        .await;
        assert_eq!(status, 304);
        assert_eq!(body, b"");
    }

    #[actix_web::test]
    async fn host_selects_tenant_filemap() {
        let files_a = vec![file_rule("/products/", "tenant-a/catalog/")];
        let files_b = vec![file_rule("/products/", "tenant-b/catalog/")];
        let mut hosts = HashMap::new();
        hosts.insert("a.example".to_string(), runtime_with(files_a));
        hosts.insert("b.example".to_string(), runtime_with(files_b));
        let store = mock_store(&[
            ("tenant-a/catalog/a.webp", "AAA"),
            ("tenant-b/catalog/a.webp", "BBB"),
        ]);
        let configure = image_configure_hosts(hosts, Some(store));
        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(library_restapi::AppState::stateless()))
                .configure(move |cfg: &mut web::ServiceConfig| (*configure)(cfg)),
        )
        .await;

        for (host, expected) in [("b.example", b"BBB"), ("a.example", b"AAA")] {
            let req = test::TestRequest::get()
                .uri("/img/products/a.webp")
                .insert_header((HOST, host));
            let resp = test::call_service(&app, req.to_request()).await;
            assert_eq!(resp.status().as_u16(), 200);
            assert_eq!(test::read_body(resp).await.as_ref(), expected);
        }
    }

    #[actix_web::test]
    async fn redirect_rule_returns_302_with_short_cache() {
        let files = vec![
            file_rule("/products/", "petverse/catalog/"),
            redirect_rule("/products/promo.webp", "https://cdn.example.com/promo.webp"),
        ];
        let (status, headers, body) = fetch(
            files,
            &[],
            "/img/default.webp",
            get("/img/products/promo.webp"),
        )
        .await;
        assert_eq!(status, 302);
        assert_eq!(
            headers.get("location").map(String::as_str),
            Some("https://cdn.example.com/promo.webp")
        );
        assert_eq!(
            headers.get(CACHE_CONTROL.as_str()).map(String::as_str),
            Some("public, max-age=300")
        );
        assert_eq!(
            headers
                .get(X_CONTENT_TYPE_OPTIONS.as_str())
                .map(String::as_str),
            Some("nosniff")
        );
        assert!(body.is_empty());
    }

    #[actix_web::test]
    async fn exact_s3_rule_beats_prefix_and_uses_full_key() {
        let files = vec![
            file_rule("/products/", "petverse/catalog/"),
            file_rule("/products/featured.webp", "other/featured.webp"),
        ];
        let (status, _headers, body) = fetch(
            files,
            &[("other/featured.webp", "EXACT")],
            "/img/default.webp",
            get("/img/products/featured.webp"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, b"EXACT");
    }

    #[actix_web::test]
    async fn unsafe_redirect_falls_back_to_default() {
        // Hand-edited bundle redirecting to loopback must be ignored.
        let mut rule = redirect_rule("/products/promo.webp", "http://127.0.0.1/secret");
        rule.mode = bundle::FileMode::Redirect;
        let files = vec![
            file_rule("/products/", "petverse/catalog/"),
            file_rule("/", "petverse/catalog/"),
            rule,
        ];
        let (status, headers, body) = fetch(
            files,
            &[("petverse/catalog/default.webp", "FALLBACK")],
            "/img/default.webp",
            get("/img/products/promo.webp"),
        )
        .await;
        assert_eq!(status, 200);
        assert!(!headers.contains_key("location"));
        assert_eq!(body, b"FALLBACK");
    }

    #[actix_web::test]
    async fn normalize_host_strips_port_case_and_www() {
        assert_eq!(normalize_host("WWW.Petverse.VN:80"), "petverse.vn");
        assert_eq!(normalize_host("petverse.vn."), "petverse.vn");
        assert_eq!(normalize_host("[::1]:8080"), "::1");
    }
}
