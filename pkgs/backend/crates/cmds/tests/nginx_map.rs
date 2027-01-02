//! Regression tests for the edge auth map (`conf/nginx/map/01-jwt.conf`).
//!
//! `$jwt_required` decides whether nginx resolves a Bearer/OIDC token before
//! proxying. Getting it wrong silently breaks whole namespaces: a missing rule
//! made every public catalog read return 401, and a rule without the method
//! prefix never matched because the map key is `$request_method$uri`.
//!
//! This parses the real config file (first matching regex wins, like nginx)
//! so `cargo test` fails when the routing table drifts from the API surface.

use std::fs;
use std::path::PathBuf;

use regex::Regex;

/// Parsed `map $request_method$uri $jwt_required` block.
struct JwtMap {
    default: String,
    /// `(regex, value)` in file order; nginx picks the first match.
    rules: Vec<(Regex, String)>,
}

impl JwtMap {
    fn load() -> Self {
        // crates/cmds -> crates -> backend -> pkgs -> repo root
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../conf/nginx/map/01-jwt.conf");
        let text =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        Self::parse(&text)
    }

    fn parse(text: &str) -> Self {
        let mut lines = text.lines();
        let header = lines
            .find(|l| {
                l.trim_start()
                    .starts_with("map $request_method$uri $jwt_required")
            })
            .expect("config must declare map $request_method$uri $jwt_required");

        let mut default = None;
        let mut rules = Vec::new();

        for raw in lines.by_ref() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if line == "}" {
                break;
            }
            let stmt = line.trim_end_matches(';').trim();
            if let Some(rest) = stmt.strip_prefix("default") {
                default = Some(rest.trim().to_string());
                continue;
            }
            if let Some(rest) = stmt.strip_prefix('~') {
                let mut parts = rest.split_whitespace();
                let pattern = parts.next().expect("regex rule needs a pattern");
                let value = parts.next().expect("regex rule needs a value");
                let re =
                    Regex::new(pattern).unwrap_or_else(|e| panic!("bad regex {pattern:?}: {e}"));
                rules.push((re, value.to_string()));
                continue;
            }
            panic!("unexpected line in $jwt_required map: {raw:?}");
        }

        assert!(
            header.contains("$request_method$uri"),
            "map key must stay $request_method$uri; patterns depend on the method prefix"
        );

        Self {
            default: default.expect("map needs a default"),
            rules,
        }
    }

    /// nginx semantics: first matching regex wins, otherwise the default.
    fn classify(&self, method: &str, uri: &str) -> &str {
        let key = format!("{method}{uri}");
        for (re, value) in &self.rules {
            if re.is_match(&key) {
                return value;
            }
        }
        &self.default
    }
}

const PUBLIC: &str = "0";
const PROTECTED: &str = "2";

#[test]
fn catalog_reads_are_public() {
    let map = JwtMap::load();
    for uri in [
        "/api/petverse/v1/health",
        "/api/petverse/v1/filters",
        "/api/petverse/v1/products",
        "/api/petverse/v1/product",
        "/api/petverse/v1/search",
        "/api/petverse/v1/compare",
        "/api/localhost/v1/products",
    ] {
        assert_eq!(map.classify("GET", uri), PUBLIC, "GET {uri} must be public");
    }
}

#[test]
fn catalog_writes_are_public() {
    let map = JwtMap::load();
    for (method, uri) in [
        ("POST", "/api/petverse/v1/feedback"),
        ("PUT", "/api/petverse/v1/ingest/batches/abc/tabs/products"),
        ("POST", "/api/petverse/v1/ingest/batches/abc/publish"),
        ("DELETE", "/api/petverse/v1/ingest/batches/abc"),
    ] {
        assert_eq!(
            map.classify(method, uri),
            PUBLIC,
            "{method} {uri} must be public (HMAC or unauthenticated)"
        );
    }
}

#[test]
fn graphql_is_internal_only_not_public() {
    let map = JwtMap::load();
    // GraphQL phải require auth (2): Astro SSR gọi từ loopback, ngoài thì
    // cần Bearer/abt_ hoặc 404. Không được public như REST catalog.
    for (method, uri) in [
        ("POST", "/api/petverse/v1/graphql"),
        ("GET", "/api/petverse/v1/graphql"),
        ("POST", "/api/petverse/v1/graphql/"), // trailing slash vẫn không public
        ("POST", "/api/findaily/v1/graphql"),  // investing merged vào GraphQL chung
    ] {
        assert_eq!(
            map.classify(method, uri),
            PROTECTED,
            "{method} {uri} must NOT be public (GraphQL is internal-only)"
        );
    }
    // Nhưng các REST catalog kia vẫn public — không regress.
    assert_eq!(map.classify("GET", "/api/petverse/v1/products"), PUBLIC);
    assert_eq!(map.classify("GET", "/api/petverse/v1/filters"), PUBLIC);
    assert_eq!(map.classify("POST", "/api/petverse/v1/feedback"), PUBLIC);
}

#[test]
fn investing_v2_is_public_but_other_v2_namespaces_are_not() {
    let map = JwtMap::load();
    for (method, uri) in [
        (
            "GET",
            "/api/findaily/v2/investing/api-map/get-exchange-rate-from-vcb",
        ),
        ("GET", "/api/findaily/v2/investing/symbols"),
        ("GET", "/api/findaily/v2/investing/stores"),
        ("GET", "/api/findaily/v2/investing/prices/by-province/HNI"),
    ] {
        assert_eq!(
            map.classify(method, uri),
            PUBLIC,
            "{method} {uri} must be public"
        );
    }
    // Only the investing feature is public under v2.
    assert_eq!(map.classify("GET", "/api/findaily/v2/catalog"), PROTECTED);
}

#[test]
fn device_pairing_endpoints_are_public_but_other_oauth_is_protected() {
    let map = JwtMap::load();
    for uri in [
        "/api/oauth/v1/device/pair",
        "/api/oauth/v1/device/pair/token",
        "/api/oauth/v1/device/rotate",
    ] {
        assert_eq!(
            map.classify("POST", uri),
            PUBLIC,
            "POST {uri} is backend-verified (proof/device_code/signature), must be public at the edge"
        );
    }
    for (method, uri) in [
        ("POST", "/api/oauth/v1/session/issue"),
        ("POST", "/api/oauth/v1/session/revoke"),
        ("GET", "/api/oauth/v1/session/list"),
        ("POST", "/api/oauth/v1/token/revoke"),
        ("POST", "/api/oauth/v1/device/verify"),
    ] {
        assert_eq!(
            map.classify(method, uri),
            PROTECTED,
            "{method} {uri} must require Bearer auth"
        );
    }
}

#[test]
fn price_ingest_stays_public_at_the_edge() {
    let map = JwtMap::load();
    // Backend enforces the device signature + `price:write` scope on the
    // write; nginx must not demand a Bearer (the device signs, not OAuth).
    assert_eq!(
        map.classify(
            "POST",
            "/api/findaily/v2/investing/stores/SJC/products/gold-9999/price"
        ),
        PUBLIC
    );
}

#[test]
fn webhook_is_public_at_the_edge() {
    let map = JwtMap::load();
    assert_eq!(
        map.classify("POST", "/api/webhook/petverse"),
        PUBLIC,
        "webhook authenticates with x-signature, so nginx must not demand a Bearer"
    );
}

#[test]
fn admin_namespace_is_protected() {
    let map = JwtMap::load();
    for (method, uri) in [
        ("GET", "/api/admin/v1/tenant/petverse.vn/id"),
        ("GET", "/api/admin/v1/tenant/petverse.vn/auth-config"),
        ("POST", "/api/admin/v1/token/introspect"),
        ("POST", "/api/admin/v1/token/issue"),
        ("DELETE", "/api/admin/v1/tokens/users/7"),
    ] {
        assert_eq!(
            map.classify(method, uri),
            PROTECTED,
            "{method} {uri} must require auth"
        );
    }
}

#[test]
fn admin_api_map_executor_is_public_get_only() {
    let map = JwtMap::load();
    // Static nginx exposure for the generic DynApi executor. Tenant is
    // resolved from Host by the backend, so no Bearer is needed.
    for uri in ["/api/admin/v1/api-map/9", "/api/admin/v1/api-map/9/"] {
        assert_eq!(map.classify("GET", uri), PUBLIC, "GET {uri} must be public");
    }
    // Only GET, only numeric ids under the exact path stay public.
    assert_eq!(map.classify("POST", "/api/admin/v1/api-map/9"), PROTECTED);
    assert_eq!(map.classify("GET", "/api/admin/v1/api-map/abc"), PROTECTED);
    assert_eq!(
        map.classify("GET", "/api/admin/v1/api-map/9/extra"),
        PROTECTED
    );
    assert_eq!(map.classify("GET", "/api/admin/v1/api-map/"), PROTECTED);
}

/// Parsed `map $uri $oidc_name` block: first matching regex wins, else default.
struct OidcNameMap {
    default: String,
    rules: Vec<(Regex, String)>,
}

impl OidcNameMap {
    fn load() -> Self {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../conf/nginx/map/01-jwt.conf");
        let text =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        Self::parse(&text)
    }

    fn parse(text: &str) -> Self {
        let mut lines = text.lines();
        let header = lines
            .find(|l| l.trim_start().starts_with("map $uri $oidc_name"))
            .expect("config must declare map $uri $oidc_name");
        assert!(
            header.contains("$uri"),
            r"oidc_name map key must stay $uri (no method prefix)"
        );

        let mut default = None;
        let mut rules = Vec::new();
        for raw in lines.by_ref() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if line == "}" {
                break;
            }
            let stmt = line.trim_end_matches(';').trim();
            if let Some(rest) = stmt.strip_prefix("default") {
                default = Some(rest.trim().trim_matches('"').to_string());
                continue;
            }
            if let Some(rest) = stmt.strip_prefix('~') {
                let mut parts = rest.split_whitespace();
                let pattern = parts.next().expect("regex rule needs a pattern");
                let value = parts.next().expect("regex rule needs a value");
                let value = value.trim_matches('"');
                let re =
                    Regex::new(pattern).unwrap_or_else(|e| panic!("bad regex {pattern:?}: {e}"));
                rules.push((re, value.to_string()));
                continue;
            }
            panic!("unexpected line in $oidc_name map: {raw:?}");
        }
        Self {
            default: default.expect("oidc_name map needs a default"),
            rules,
        }
    }

    fn classify(&self, uri: &str) -> &str {
        for (re, value) in &self.rules {
            if re.is_match(uri) {
                return value;
            }
        }
        &self.default
    }
}

#[test]
fn admin_uses_platform_admin_provider() {
    let map = OidcNameMap::load();
    for uri in [
        "/api/admin/v1/tenant/petverse.vn/id",
        "/api/admin/v1/tenant/petverse.vn/auth-config",
        "/api/admin/v1/token/introspect",
        "/api/admin/v1/tenants",
    ] {
        assert_eq!(
            map.classify(uri),
            "admin",
            "{uri} must resolve the platform admin provider"
        );
    }
    // Non-admin paths keep falling back to the default provider.
    assert_eq!(map.classify("/api/petverse/v1/products"), "default");
    assert_eq!(map.classify("/docs/"), "openapi");
}

#[test]
fn oauth_device_flow_split() {
    let map = JwtMap::load();
    // RFC 8628 device endpoints are public so a CLI can start the flow.
    for (method, uri) in [
        ("POST", "/api/oauth/v1/device/code"),
        ("GET", "/api/oauth/v1/device"),
        ("POST", "/api/oauth/v1/device/token"),
    ] {
        assert_eq!(map.classify(method, uri), PUBLIC, "{method} {uri}");
    }
    // Everything else under oauth stays protected.
    for (method, uri) in [
        ("GET", "/api/oauth/v1/device/verify"),
        ("POST", "/api/oauth/v1/token/revoke"),
        ("GET", "/api/oauth/v1/session"),
    ] {
        assert_eq!(map.classify(method, uri), PROTECTED, "{method} {uri}");
    }
}

#[test]
fn unknown_paths_fall_back_to_protected() {
    let map = JwtMap::load();
    assert_eq!(map.classify("GET", "/api/unknown/v2/health"), PROTECTED);
    assert_eq!(map.classify("GET", "/admin"), PROTECTED);
    assert_eq!(map.classify("GET", "/"), PROTECTED);
}

#[test]
fn tenant_admin_routes_are_protected_before_public_catalog_rule() {
    let map = JwtMap::load();
    for (method, uri) in [
        ("GET", "/api/petverse/v1/admin/ai-tokens"),
        ("POST", "/api/petverse/v1/admin/ai-token"),
        ("PUT", "/api/petverse/v1/admin/catalog/draft"),
        ("POST", "/api/petverse/v1/admin/catalog/publish"),
        ("GET", "/api/petverse/v1/admin/submissions"),
        ("GET", "/api/petverse/v1/admin/ui/screens/home"),
    ] {
        assert_eq!(
            map.classify(method, uri),
            PROTECTED,
            "{method} {uri} must require auth (before the public /v1/ rule)"
        );
    }
    // The public catalog rule must still cover normal tenant routes.
    assert_eq!(map.classify("GET", "/api/petverse/v1/products"), PUBLIC);
}

#[test]
fn ai_ingest_surface_is_public_at_edge_backend_verifies_token() {
    let map = JwtMap::load();
    for (method, uri) in [
        ("POST", "/api/petverse/v1/ai/catalog/products"),
        ("GET", "/api/petverse/v1/ai/submissions/12"),
    ] {
        assert_eq!(
            map.classify(method, uri),
            PUBLIC,
            "{method} {uri} is authenticated by the backend with an AI abt_* token"
        );
    }
}

#[test]
fn legacy_astra_render_paths_require_auth_and_use_m2m_provider() {
    let jwt = JwtMap::load();
    for (method, uri) in [
        ("POST", "/api/investing/v2/astra-render"),
        ("POST", "/api/investing/v2/astra-render/"),
        ("POST", "/api/findaily/v2/investing/astra-render"),
        ("POST", "/api/findaily/v2/investing/astra-render/"),
    ] {
        assert_eq!(
            jwt.classify(method, uri),
            PROTECTED,
            "{method} {uri} must require Bearer auth (gold.py Auth0 token)"
        );
    }
    let oidc = OidcNameMap::load();
    for uri in [
        "/api/investing/v2/astra-render",
        "/api/investing/v2/astra-render/",
        "/api/findaily/v2/investing/astra-render",
        "/api/findaily/v2/investing/astra-render/",
    ] {
        assert_eq!(
            oidc.classify(uri),
            "m2m",
            "{uri} must use the existing Auth0 M2M provider"
        );
    }
}
