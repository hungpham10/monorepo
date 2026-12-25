# Tenant Bundle: Lazy Cat Petverse

## 1. Purpose

The tenant bundle is the **only runtime configuration artifact** shared by the backend, Astro, and the nginx edge. It is produced from Postgres by an exporter and consumed by processes that must keep serving traffic when the database is down.

```text
Postgres (sys_*) ──exporter (X1.3)──▶ bundle.json (DATA_DIR)
                                          ├── backend   (TenantRuntime per slug, at startup)
                                          ├── Astro         (sites/registry.ts, host → site)
                                          └── nginx Lua     (protected prefixes, filemap, OIDC config)
```

- **Public requests never query the database.** The bundle is the request-path config.
- **One artifact, three consumers.** The JSON shape is identical for Rust and TypeScript; the Rust backend loads it into a `ReloadState` (X1.5 watcher), the Astro site registry reads it statically, and Lua reads the same file indirectly through a shared-memory copy. The backend's former `/internal/oidc/...` HTTP surface is removed as unused — no nginx location calls it.
- **Fail closed.** A missing, invalid, or version-incompatible bundle stops the public listener from building routes (or returns `503`), never a permissive default.

## 2. Bundle schema (X1.1)

`version` is a monotonically increasing integer. Consumers must reject a schema version they do not understand.

```json
{
  "version": 3,
  "generated_at": "2026-12-05T00:00:00Z",
  "hosts": {
    "petverse.vn": "petverse"
  },
  "tenants": {
    "petverse": {
      "tenant_id": 2,
      "brand": "Lazy Cat Petverse",
      "static_cache_ttl_secs": 60,
      "theme": {
        "tokens": {
          "--lc-primary": "#F97316",
          "--lc-font-sans": "Inter, sans-serif"
        }
      },
      "oidc": {
        "name": "default",
        "issuer": "https://idp.example.com",
        "jwks_url": "https://idp.example.com/.well-known/jwks.json",
        "client_id": "lazycat-petverse",
        "expected_alg": "RS256",
        "secrets": {
          "client_secret": { "v": 1, "nonce": "base64…", "ct": "base64…" },
          "session_secret": { "v": 1, "nonce": "base64…", "ct": "base64…" }
        }
      },
      "rules": [
        { "prefix": "/blog", "mode": "protected", "required_roles": ["viewer"] },
        { "prefix": "/blog/public", "mode": "public" },
        { "prefix": "/staff", "mode": "protected", "required_roles": ["staff"] }
      ],
      "roles": {
        "viewer": { "permissions": ["page:read"] },
        "staff":  { "permissions": ["staff:read"] },
        "admin":  { "permissions": ["rbac:manage"] }
      },
      "role_closure": {
        "viewer": ["viewer"],
        "staff":  ["staff", "viewer"],
        "admin":  ["admin", "staff", "viewer"]
      },
      "files": [
        { "src": "/products/", "dest": "petverse/catalog/", "required_roles": [] },
        { "src": "/blog/",     "dest": "petverse/blog/",    "required_roles": [] }
      ],
      "sitemap": {
        "entries": [
          { "loc": "/",       "freq": "daily",  "priority": 1.0 },
          { "loc": "/search", "freq": "weekly", "priority": 0.8 }
        ]
      },
      "ui": {
        "version": 1,
        "screens": {
          "home": {
            "id": "home",
            "route": "/",
            "title": "Trang chủ",
            "data": [],
            "sections": [
              {
                "id": "search",
                "component": "SearchHero",
                "hydration": "load",
                "props": {
                  "content": { "placeholder": "Tìm thức ăn cho mèo...", "submit_to": "/search" },
                  "style": { "variant": "default", "tokens": {} },
                  "layout": {}
                },
                "bindings": {},
                "slots": {}
              }
            ]
          }
        }
      }
    }
  }
}
```

### 2.1 Top-level fields

| Field | Type | Meaning |
|---|---|---|
| `version` | integer | Monotonic bundle version. Compare-and-reload uses it. Reject unknown/missing. |
| `generated_at` | RFC 3339 string | Exporter timestamp (diagnostics only). |
| `hosts` | object `host → slug` | Normalized host (lowercase, no port, no trailing dot) to tenant slug. `www.<host>` is a redirect alias handled before lookup; it is not listed here. |
| `tenants` | object `slug → tenant` | Tenant payloads. Every slug referenced by `hosts` must exist here. |

### 2.2 Tenant fields

| Field | Required | Meaning |
|---|---|---|
| `tenant_id` | yes | Numeric id from `sys_tenant.id`; matches the vault AAD and admin APIs. |
| `brand` | yes | Display name used by layouts and `<title>`. |
| `static_cache_ttl_secs` | no (default `60`) | TTL HTML/static cache phía nginx/Astro (giây, `0` = `no-store`; tối đa `604800`). Chỉnh qua admin tenant API (`PUT /api/admin/v1/tenants/{id}`), exporter sinh lại bundle. |
| `theme.tokens` | yes (may be `{}`) | CSS custom property name → value, rendered by `ThemeVars.astro`. |
| `oidc` | no | Present when the tenant has an IdP. Absent means protected pages fail closed. |
| `rules` | yes (may be `[]`) | Protected/public path rules (§3). |
| `roles` | yes | Role name → direct permissions (diagnostics; runtime uses `role_closure`). |
| `role_closure` | yes | Role name → effective role names including inherited parents. |
| `files` | yes (may be `[]`) | Filemap prefix entries (§4). |
| `sitemap.entries` | no | Explicit sitemap overrides; merged with Astro and Snapshot URLs (§5). |
| `ui` | no | Render document (screens → sections → props). Absent means render GraphQL returns `null` and Astro uses static pages. Shape and rules: `docs/10-render-graphql.md §2`. |

Chính sách vận hành hiện tại: tenant lazycat/petverse giữ HTML cache `86400`s (một ngày; phần động do CSR/local user xử lý), findaily giữ `1800`s (30 phút, backend đẩy dữ liệu mỗi 60 phút). `/search`, `/api/*`, GraphQL và protected routes luôn `no-store`/bypass.

### 2.3 `oidc` object

| Field | Meaning |
|---|---|
| `name` | IdP name (`sys_oidc.name`). |
| `issuer` | Expected `iss`. |
| `jwks_url` | JWKS endpoint for JWT verification. |
| `client_id` | Public OIDC client id. |
| `expected_alg` | e.g. `RS256`. |
| `secrets.client_secret` | Encrypted OIDC client secret (X1.6). |
| `secrets.session_secret` | Encrypted edge session secret (X1.6). |

Plaintext secrets never appear in the bundle. A consumer without `MASTER_KEY` treats the tenant as having no usable OIDC config (fail closed).

### 2.4 `ui` object (render document)

Optional per tenant. When present it is the exported form of `sys_ui_screen`
(`docs/05-database.md §3.15`):

```json
"ui": {
  "version": 1,
  "screens": {
    "home": {
      "id": "home",
      "route": "/",
      "title": "Trang chủ",
      "data": [],
      "tokens": {},
      "sections": [
        {
          "id": "search",
          "component": "SearchHero",
          "hydration": "load",
          "props": {
            "content": { "placeholder": "Tìm thức ăn cho mèo...", "submit_to": "/search" },
            "style": { "variant": "default", "tokens": {} },
            "layout": {}
          },
          "bindings": {},
          "slots": {}
        }
      ]
    }
  }
}
```

- `version` increments independently of the bundle `version` (§2.1); GraphQL
  exposes it as `Screen.version` (`docs/10-render-graphql.md §9`).
- `screens` keys equal `screen.id`; `route` starts with `/`; section nesting
  depth is at most 2; every `component` is a registry key; every style token
  matches the rule in `docs/10 §6`. All violations fail the export (§11).
- `bindings` resolve at GraphQL query time (§10 §5) and are not part of the
  wire response; the client only ever sees resolved `props`.

## 3. Prefix rules & hidden pages

Each rule is `{ prefix, mode, required_roles? }`.

- `mode`: `"protected"` or `"public"`.
- `required_roles`: required when `mode = "protected"`; ignored for `public`.

**Matching algorithm:**

1. Normalize the request path: collapse repeated `/`, strip a trailing slash except for `/`, keep case.
2. A rule matches when `path == prefix` or `path` starts with `prefix + "/"`. A prefix ending in `/` matches every path starting with it.
3. Choose the **longest matching prefix**. At equal length, `protected` wins over `public` (fail closed).
4. No match → public.

Examples:

```text
rules: /blog        protected
       /blog/public public

path /blog               → protected
path /blog/              → protected
path /blog/a             → protected
path /blog/public        → public
path /blog/public/x      → public
```

Rules come from `sys_sitemap` rows with `hidden = TRUE` (prefix `loc`, roles from `required_role_id`) plus explicit staff prefixes. The exporter emits them already ordered; consumers still apply the longest-prefix rule, so order in the file is not security-relevant.

**Enforcement:** the nginx edge applies the rule before proxying. Astro uses the same list only to hide links. Do not rely on Astro for access control.

## 4. Filemap & images

`files[]` maps a URL path to an S3 key or an external redirect:

| Field | Meaning |
|---|---|
| `src` | Absolute URL path. With a trailing slash (`/products/`) it is a prefix rule; without (`/products/a.webp`) it is an exact file rule. |
| `dest` | `mode=s3`: relative S3 key/prefix, e.g. `petverse/catalog/`. `mode=redirect`: absolute `http(s)://` URL. |
| `mode` | `"s3"` (default) or `"redirect"`. Redirects are valid only for exact file rules. |
| `required_roles` | Optional roles required to view files under this prefix. |

Resolution of `GET /img/<src>`:

1. **Exact match first:** an exact `src` (no trailing slash) that equals the request path wins over any prefix rule.
2. Otherwise pick the **longest `src` prefix** matching the request path.
3. For `s3`, build `key = dest + <remainder>` and verify `key` starts with `dest` and that `dest` belongs to this tenant. Never accept a destination from the request; `..` and empty segments are rejected.
4. For `redirect`, return `302` with `Location: <dest>`, `Cache-Control: public, max-age=300` and `X-Content-Type-Options: nosniff`. The URL is re-validated at serve time (`bundle::validate_redirect_url`) so a hand-edited bundle cannot turn `/img/` into an open redirect; a rejected redirect falls back to the default image.
5. Stream the S3 object with `Cache-Control: public, max-age=86400, immutable` and `X-Content-Type-Options: nosniff`, or return the deployment default image (`DEFAULT_IMAGE`, default `/img/default.webp`) with 200 when no mapping matches, the object is missing, or the redirect is unsafe.

An exact rule with an invalid redirect does **not** fall through to a matching prefix: resolution stops and serves the default image.

**Admin management (`/api/admin/v1/tenants/{id}/files`):**

- `PUT /files` replaces the whole filemap; entries accept `mode` (default `s3`).
- `PUT /files/{path}` with an allowlisted image `Content-Type` (`webp`/`jpeg`/`png`/`avif`/`gif`, ≤ 8 MB) uploads to S3 under the key derived from an existing `s3` prefix rule and upserts an exact `mode=s3` row.
- `PUT /files/{path}` with JSON `{ "mode": "redirect", "url": "https://…" }` upserts an exact `mode=redirect` row. URLs must be `http(s)`, carry no userinfo, and not point at loopback/private/link-local hosts; `IMAGE_REDIRECT_HOSTS` optionally allowlists hosts.
- `GET /files?prefix=…` lists rows including `mode`; `DELETE /files/{path}` removes the row (and the S3 object for `mode=s3`).
- Writes require `file:write`, reads `file:read`, and every mutation triggers a bundle export. Responses contain `{ url, mode, dest, etag }`.

The Sheet stores only the source path; `image_key` and `IMAGE_BASE_URL` no longer exist.

**Frontend image proxy (wsrv.nl):**

- `cdnImage(src, origin, { width, height, format, quality })` (`src/lib/images.ts`) turns an absolute same-origin image URL into a proxy URL (`https://wsrv.nl/?url=…&w=…&h=…&output=webp&q=80`). It bypasses the proxy for empty `src`, `data:` URIs, SVG unless a non-SVG format is requested, and paths under `PUBLIC_IMAGE_PROXY_BYPASS_PREFIXES`.
- Env: `PUBLIC_IMAGE_PROXY=none` disables the proxy; `PUBLIC_IMAGE_PROXY_BASE` overrides the proxy base (default `https://wsrv.nl/`); `PUBLIC_IMAGE_PROXY_BYPASS_PREFIXES` is a comma-separated list of path prefixes served directly.
- **Protected images must not go through the public proxy:** the CDN cannot present an edge session cookie/role. Put protected prefixes in `PUBLIC_IMAGE_PROXY_BYPASS_PREFIXES` (or pass the raw `/img/` URL) so they are fetched same-origin with credentials.
- `CdnImage.astro` / `CdnImage.svelte` keep `imageUrl()` normalization first, then call `cdnImage()`; logos (SVG) stay plain `<img>`.

## 5. Sitemap

The public `sitemap.xml` merges three sources:

1. **Astro routes** — static pages known at build/run time.
2. **Snapshot URLs** — products and categories produced by the `data` pipeline.
3. **`sys_sitemap` overrides** — exported as `sitemap.entries`.

Rules:

- A URL covered by a `protected` rule is **excluded** from the sitemap.
- A `loc` listed in `sys_sitemap` with `hidden = TRUE` is excluded even if Astro or the Snapshot would emit it.
- Duplicate `loc` values collapse to one entry; the `sys_sitemap` values win (frequency, priority).
- Build absolute URLs as `https://<host><loc>` using the host from the bundle. Never use `Astro.url.origin` (the edge sees `http`).

Excluding a URL from the sitemap is not access control; the prefix rule is.

## 6. Role closure

The exporter computes the transitive closure of `sys_role.parent_id` for every role:

```text
viewer  → [viewer]
staff   → [staff, viewer]
admin   → [admin, staff, viewer]
```

- A user holding `admin` therefore satisfies a rule requiring `viewer` or `staff`.
- The runtime only checks set membership; it never walks the role graph.
- The exporter rejects cycles and chains deeper than 8.
- Keep page roles and staff roles separate by convention: a page role must not imply `/staff/` access unless explicitly nested (`S2.4`).

## 7. Export pipeline (X1.3)

```text
BEGIN read-only transaction
  load active tenants, host→slug, roles, role maps, OIDC, sitemap, filemap, ui screens
  validate invariants (host/slug format, one slug per host, roles acyclic, files prefixes, ui via validate_ui)
  compute role closure
  encrypt/attach OIDC secrets if X1.6 is enabled
COMMIT
write bundle.json.tmp
fsync
rename(bundle.json.tmp, bundle.json)   # atomic replace
retain the previous N bundle files     # for rollback
```

- **Atomic replace:** a reader sees either the old or the new complete file.
- **Single writer:** the exporter is the only process that writes the bundle.
- **Validation before write:** invalid data aborts the export and leaves the previous bundle in place.
- **Retention:** keep a small number of previous versions for rollback (`OPS_ROLLBACK`).
- **New slug:** the bundle can add a slug, but the backend builds static routes at startup, so a new slug still requires a restart; a version bump only reloads configuration (theme, rules, secrets).
- **Triggers:** export after each admin tenant-config mutation (debounced), on the manual `bundle:export` admin action, at boot when the file is missing, and periodically (10 min) as a self-heal fallback. Unchanged content does not write or bump `version`. Policy detail lives in `plans/dot-4 §X1.3`.
- **`ui` is exported atomically with the rest.** Screen documents come from `sys_ui_screen` (`docs/05-database.md §3.15`); a tenant without published screens exports no `ui` field (backward compatible). A `ui` validation failure aborts the whole export (previous bundle stays) unless the failing screen is explicitly unpublished.
- **Volume:** `DATA_DIR` (`/var/lib/lazycat`) must be a persistent volume in deployment. The image seeds `bundle.json` from a fixture only until the exporter exists; without a volume, redeploying the image loses the runtime bundle.

## 8. Warm start (X1.4)

On process start:

1. Read `BUNDLE_FILE`.
2. Validate schema version and invariants.
3. Build `TenantRuntime` per slug and the host map.
4. If the file is missing or invalid:
   - The **exporter/admin path** may rebuild it from the DB if available.
   - Otherwise the public listener starts in a degraded state: `/healthz` is alive, but tenant routes return `503` with `Retry-After`.
5. DB availability is **not** required for a warm start when a valid bundle exists.
6. Per-tenant catalog warm start comes from the persisted Snapshot
   (`DATA_DIR/<slug>/snapshot.json`, see `docs/08-data-pipeline.md §4.4`): a readable
   snapshot publishes the tenant `Ready` immediately at boot; a corrupt one stays
   `NotReady` until the background refresh replaces it.

This is why a bundled, encrypted OIDC secret matters (X1.6): without it, a DB outage at boot leaves login unavailable even though public pages work.

## 9. Reload (X1.5)

- The exporter bumps `version` and atomically replaces the file.
- Astro checks the file (mtime/size or version) on a short interval or per request with a small TTL and swaps the in-memory registry.
- The backend reloads `TenantRuntime` configuration when `version` changes; **route tables are not rebuilt**, so adding a slug still needs a restart.
- nginx Lua reloads protected-prefix and filemap data when the version changes. OIDC config remains cached for 600 s; flush `lc_oidc` for an immediate change.
- Reload is fail-safe: a bad new bundle is rejected and the old one stays active.

## 10. Encrypted secrets (X1.6)

- Secrets in the bundle use the vault v1 format: `{ "v": 1, "nonce": "<b64>", "ct": "<b64>" }`, AES-256-GCM with `MASTER_KEY`.
- AAD is stable: **`<tenant_id>:<service>`** where `service` is `oidc:<name>:client_secret` or `oidc:<name>:session_secret`.
- At startup a consumer decrypts into RAM. Plaintext is never written to disk or logged.
- If `MASTER_KEY` is missing or the ciphertext fails authentication, that tenant's OIDC config is treated as unavailable (protected pages fail closed; public pages keep working).
- Rotating `MASTER_KEY` requires re-exporting the bundle so secrets are re-encrypted with the new key.

## 11. Validation & failure modes

| Check | Failure behaviour |
|---|---|
| Unknown/missing `version` | Reject bundle; fall back to the previous file; otherwise `503`. |
| `hosts` points to an unknown slug | Reject the export (config bug). |
| Host not normalized / duplicate | Reject the export. |
| Slug reserved or invalid | Reject the export. |
| Zero or multiple slugs per host | Reject the export. |
| Role cycle / depth > 8 | Reject the export. |
| `files[].src` not `/…` or containing `..` | Reject the export. |
| `files[].mode` not `s3`/`redirect`, redirect on a prefix `src`, or redirect `dest` not a safe public `http(s)` URL | Reject the export. |
| `files[].mode = s3` with empty/absolute/`..` `dest` | Reject the export. |
| `rules` protected without roles | Reject the export. |
| Secret decryption failure | Tenant OIDC unavailable; protected pages `503`/fail closed. |
| `ui` section depth > 2, unknown component, bad props, binding to undeclared source, illegal style token | Reject the export (render-contract bug). See `docs/10-render-graphql.md §2`, `§6`. |
| Bundle file missing at boot | Degraded: `/healthz` up, tenant routes `503` with `Retry-After`. |

## 12. Consumer checklist

- **Backend (`data`/`tenant`):** build `TenantRuntime` from the bundle at startup; expose `X-Data-Version`; never read `tenants.toml`.
- **Astro (`sites/registry.ts`):** read `BUNDLE_FILE` with `fs` at runtime, validate, normalize the host, set `locals.site`, return `404` for unknown hosts.
- **Astro renderer (`sites/render/`):** consume GraphQL `screen` first; on failure read `ui` from the bundle; on absence fall back to the static page. Registry keys must match the Rust allowlist (`docs/10-render-graphql.md §3`, `§8`).
- **nginx Lua:** apply `rules` (longest prefix, fail closed), map `/img/` through `files`, fetch OIDC config from the backend RAM endpoint with `X-Edge-Token`.
- **Tests:** host normalization, unknown host, protected prefix precedence, public override, role closure inheritance, filemap prefix traversal, bundle version reload, and warm start with the DB down.
