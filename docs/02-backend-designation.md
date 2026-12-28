# Backend Architecture: Lazy Cat Petverse

## 1. Overview

- **Language:** Rust.
- **Web framework:** Actix, used through the in-house `library-restapi` dispatcher. Routes are declared as data (`Module` → `Route` → `Branch`/`Gate` → `Handler`), not registered one by one. Do not introduce a second routing style (Axum or hand-written `App::route` tables) for new endpoints.
- **Structure:** a Rust workspace of small crates, each with a single responsibility. `api` is the composition root; feature crates export inputs, outputs, and handlers.
- **Project name (single word):** `lazycat` — platform (image, binary). First site uses slug `petverse` → API `/api/petverse/v1/`.
- **Multi-tenant:** one backend process serves multiple tenants. Tenant configuration is stored in **Postgres** (`sys_tenant`/`sys_host_slug`/`sys_oidc`/RBAC) and delivered to the runtime as a versioned **bundle**; public requests never query the DB. URLs use the `/api/<slug>/<version>/` template (major-only version, compile-time constant per side — `docs/architecture.md §4`). See `docs/architecture.md §2.1`, `docs/05-database.md`, and `docs/06-tenant-bundle.md`.
- **Algorithms / ML:** `opsense-mlib` is a **plan** (`../opsense-rs/crates/opsense-mlib`, outside this repo) and is **not linked** into the workspace. `search` currently uses an internal BM25 scorer and builds independently.
- **Data source:** Google Sheets → periodic refresh → **in-RAM Snapshot** (read-only for requests), also **persisted to disk** for warm starts.
- **Cache:** no in-process cache (no `moka`). nginx `proxy_cache` is the HTTP cache; the backend focuses on the Snapshot and versioning (`ETag`, `X-Data-Version`).

Runtime architecture, render matrix, and nginx configuration: see `docs/architecture.md`. Edge routing and staff OIDC: see `docs/04-nginx-and-oidc.md`. The dispatcher library itself (inputs, gates, handlers, error taxonomy): see `docs/03-library-restapi.md`. Schema and the bundle contract: see `docs/05-database.md` and `docs/06-tenant-bundle.md`.

## 2. Workspace layout

```text
pkgs/backend/
├── Cargo.toml                       # workspace root
└── crates/
    ├── macros/
    │   ├── typetag/                 # #[register] proc macro
    │   └── restapi/                 # #[handler], #[gate], #[component] proc macros
    ├── models/
    │   ├── bundle/                  # Tenant bundle schema + validate + rule matching + `ui` render doc (`validate_ui`, serde only; mirrored by TS `sites/bundle.ts`)
    │   └── catalog/                 # Domain DTOs + serde (Product, Filter*, NutritionProfile, Comparison*, Feedback, NavigationItem, SiteInfo)
    ├── libraries/
    │   ├── restapi/                 # HTTP dispatcher: Module/Route/Branch/Gate, Input/Output, ApiError, AppState, serve
    │   ├── typetag/                 # Config-name registry, `parse_data`/`parse_query`, `define_registry!`
    │   ├── secret/                  # Env-var and Infisical secret lookup (used by AppState)
    │   ├── resolver/                # Sharded Postgres / Redis / AMQP + S3 clients (used by AppState)
    │   ├── crypto/                  # Shared crypto: vault AES-256-GCM v1 + legacy sops, master_key, sha256, constant-time eq, token_aad
    │   ├── search/                  # Pure inverted-index + BM25/trie/range over `Document` (no DB/async/tenant; docs/09; opsense-mlib planned later)
    │   └── reco/                    # (planned) Content-based recommendations: similar, cheaper_alt, by_need, featured
    └── features/
        ├── tenant/                  # Admin store base: entities + migrations + TenantStore (SeaORM + Postgres) + tenant resolution
        ├── auth/                    # Admin auth: OIDC JWT RBAC (JWKS cache) + user base-token verification `abt_*`
        ├── token/                   # Admin tokens: issue/rotate/resolve `sys_token_map` + user token helpers
        ├── data/                    # Runtime pipeline: bundle loader + `slug → TenantRuntime` map, Sheet/CSV → Snapshot → RAM per tenant, Postgres search store + disk persistence (docs/09), refresh + `/api/webhook/{id}`
        ├── feedback/                # Receive/store/forward feedback (business logic) — one file per tenant (slug)
        ├── graphql/                 # Read-only GraphQL (async-graphql + DataLoader): data surface (`products`/`product`/`filters`/`siteInfo`) + render surface (`screen`/`screenByPath`/`section`); context = current tenant Snapshot + `ui` doc (docs/10)
        └── api/                     # Composition root: builds modules, binds listeners, middleware, binary `backend`
```

**Crate status (2026-12-11):**
- **Implemented:** `bundle`, `catalog`, `restapi`, `typetag`, `secret`, `resolver`, `macro-typetag`, `macro-restapi`, `crypto`, `tenant`, `auth`, `token`, `admin` (Track A); `data` (bundle loader + `TenantRuntime`, Đợt 2), `feedback`, `api` (binary `backend`, health + feedback routes).
- **In progress (Đợt 3, `plans/dot-3-mvp-live.md`):** `data` (config, ingest/Sheet/CSV → Snapshot, store, refresh), `search`, `graphql`. Since the D1 reversal (`docs/09 §7.1`), the catalog DB is the source of truth and `data` also owns the chunked ingest store (`CatalogStore`: Postgres + memory) behind the `api` ingest surface.
- **Planned:** `reco`.
- **Responsibility boundary:** the bundle export (reading `sys_*`, computing the role closure, writing the file atomically) belongs to **`tenant`**; **`data`** only loads the bundle and builds `TenantRuntime` (per-tenant snapshot, config, disk paths). `tenant` is the admin/Postgres crate and never participates in the public request path.
- **Crate naming:** package name = responsibility, singular (directory = category). No `core`/`common`/`shared`/`utils` (grab-bags; `core` also collides with the Rust sysroot crate), no tenant names (`petverse`) in crate names, no platform prefix inside the workspace. Dependencies point one way: `models` (serde only) ← `libraries` ← `features` ← `api`. A type used by one feature only and not a wire contract lives in that feature, not in `models`.

Do not declare dependencies outside the repo (the workspace builds standalone). When the `opsense-mlib` adapter is implemented, vendor the crate into `pkgs/backend/vendor/` instead of using a path dependency on `../../../opsense-rs/...`.

## 3. Dispatch & state

### 3.1 Request lifecycle

Every request follows the `library-restapi` pipeline:

```text
Actix handler registered by Module::configure
  │
  ├─ parse(input_name, payload)
  │    └─ registry lookup (OnceLock<HashMap<&str, Decode>>)
  │    └─ decode → Box<dyn Input>            (direct serde; no `type` tag in the body)
  │
  ├─ input.check()                           → 422 on Err(Vec<FieldError>)
  │
  ├─ for branch in branches (declaration order):
  │    ├─ evaluate gate                      (sync walk, or async walk with memo)
  │    ├─ gate error                         → propagate; skip remaining branches
  │    └─ true → handler(&state, input).await
  │
  ├─ no branch matched                       → 403
  │
  └─ serialize output                        → 200 application/json
```

Ordering rules that endpoint authors must respect:

- **Validation runs before gates.** `check()` is called exactly once, so gates may assume a structurally valid payload.
- **Branches are first-match-wins.** Declare the most specific branch first; a catch-all (`Gate::Always(true)` / `default_branch`) goes last.
- **A gate error aborts dispatch.** It is returned unchanged; no later branch runs and no handler runs.
- **`check()` is required.** Every input must declare it (even if it returns `Ok(())`); there is no default, so an input cannot silently skip validation. A registry test should fail if any registered input returns `Ok(())` for its known-invalid fixture.

**Inputs are named.** The route's `input` string and the `#[library_typetag::register]` name must match exactly (including any override). The input type carries the operation's parameters: query-string fields for GET, JSON body fields for POST. Every input that validates owns that logic in `check()`.

### 3.2 Per-tenant modules

The dispatcher's route paths are static. Tenant modules are therefore built **at startup**:

- `data` reads the **bundle** (`BUNDLE_FILE`, produced from Postgres) and produces one `TenantRuntime` per slug.
- `api` calls a builder per tenant (`tenant_module(slug, &runtime, …)`, composed per API version from `api::v1::module_v1`) which emits static paths such as `/api/petverse/v1/search`; versions are compile-time constants (`api::version::V1`), never env-driven (`docs/architecture.md §4`).
- Handlers are closures that **capture `Arc<TenantRuntime>`**. The request path neither parses a slug nor looks up a tenant; a request can only reach the runtime of the module that owns its path.
- Adding a tenant = write DB rows (`sys_tenant` + `sys_host_slug`) → run the exporter → restart. A config-only bundle change can reload in place, but a **new slug cannot**, because routes are static.
- **GraphQL route:** each tenant module mounts `POST /api/<slug>/v1/graphql` (`GraphqlRequest` input) whose controller builds an `async-graphql` schema with the tenant's `Snapshot` + `ui` doc as context. The query cannot select another tenant — context is captured per module, same as REST closures. Auth at the edge (loopback SSR vs public build machine) is documented in `docs/04 §5` and `docs/10 §10`; the backend trusts only the identity headers nginx sets (`X-User-Id`, `X-User-Role`, …).
- **Ingest routes:** the chunked catalog ingest (`/api/<slug>/v1/ingest/…`, `docs/08 §3.8`) is a raw Actix `Configure` (`api::ingest_configure`), not a dispatcher `Module` route — HMAC verification needs the raw body and signature headers the dispatcher never exposes (same reason as the webhook). It mounts only when the catalog store is configured.

## 4. Admin / Auth / Token foundation (Track A)

### 4.1 Tenant store (`feature-tenant`)

Entities map to SQL bootstrap (`sql/postgres/*.sql` + `sql/mysql/*.sql`):
- `sys_tenant` (host PK, id UNIQUE, brand, theme JSONB, active).
- `sys_host_slug` (host → slug, 1 row per host in MVP).
- `sys_oidc` (tenant_id, name, legacy + reference columns).
- `sys_role` + `sys_role_map` (hierarchical RBAC, permissions JSONB).
- `sys_sitemap` / `sys_filemap` (hidden/required_role_id for protected paths).
- `sys_token_map` (tenant_id NOT NULL, service, encrypted blob).
- `sys_user` (token_hash, token_id nullable, `abt_*` tokens).
- `sys_key_version` (vault key rotation metadata).

`TenantStore` methods (each write in a transaction):
- `tenant_by_host`, `tenant_id_by_host`, `list_tenants`, `upsert_tenant`.
- `oidc_config(tenant_id, name)` → config + secret ref IDs (no decrypt).
- `list_roles`, `upsert_role`, `list_role_maps`, `upsert_role_map`.
- `put_token_blob`, `get_token_blob`, `delete_token_blob`, `list_token_services`.
- `role_closure(tenant_id)` → effective permissions per role.
- Validation: `normalize_host`, `validate_slug`, `validate_path_prefix`.
- RBAC guard: reject self-parent/cross-tenant/cycle/depth>8.

### 4.2 Crypto (`library-crypto`)

Vault format v1 (DB):
```
version(1B=0x01) || nonce(12B) || AES-256-GCM(ciphertext || tag)
```
AAD: `"<tenant_id>:<service>"`.

Bundle secret format (X1.6, JSON/base64):
```json
{ "v": 1, "nonce": "base64...", "ct": "base64..." }
```
AAD bundle: `"<tenant_id>:oidc:<name>:client_secret|session_secret"`.

**Never copy ciphertext between DB and bundle** (different AAD). Exporter: decrypt DB vault → encrypt bundle format.

`MasterKey`: 32 raw bytes, or `hex:`/`b64:` prefix. `Debug` does not reveal bytes.

### 4.3 Token (`feature-token`)

- **Service token** (`sys_token_map`): vault CRUD via crypto; cache decrypt TTL 60s.
- **User token `abt_*`** (`sys_user`): random 32 bytes → base64url; store sha256 hex; return plaintext **once**; resolve/revoke/expire/last_used_at. No plaintext stored.

### 4.4 Auth (`feature-auth`)

- Admin OIDC config from platform tenant (`platform.internal`, name `admin` via `ADMIN_OIDC_NAME`); env fallback dev only.
- JWKS cache RAM TTL 300s; refresh on unknown `kid` (throttle 60s); fetch error → 503.
- Verify: `RS256` (configurable alg), reject `none/HS*` when mismatched; check `iss/aud/exp/nbf/signature`.
- Map claim role → `sys_role_map` (platform tenant) → role closure permissions.
- Actix extractor `AdminUser`:
  - Bearer token → 401 + `WWW-Authenticate: Bearer` if missing/invalid.
  - Insufficient permission → 403.
  - Auth config/JWKS unavailable → 503 (not 401).
- Test fixtures (local JWT, no real IdP).

---

## 5. Schema & Bundle (single source)

- **SQL bootstrap** (`sql/postgres/*.sql`, `sql/mysql/*.sql`) is the canonical schema. Feature crates map to it; no duplicate schema in Rust.
- **Bundle** (`docs/06-tenant-bundle.md`) is the only runtime config artifact. Rust (`bundle`) and TS (`sites/bundle.ts`) share exact JSON shape; test round-trip with same fixture. The **`ui` render document** (§2.4 of `docs/06`) is part of the bundle: exported from `sys_ui_screen` (`docs/05 §3.15`), validated by `validate_ui` at export, and consumed by `graphql` (resolution) and Astro (fallback) — see `docs/10-render-graphql.md`.
- **Catalog data pipeline** (`docs/08-data-pipeline.md`): Sheet contract, normalize/validate/report, all-or-nothing publish, Snapshot persistence + warm start, refresh + webhook.
- **Vault:** DB blob (binary) and bundle secret (JSON) are different formats with different AAD; exporter bridges them.

---

## 6. Conventions

- **No external deps** beyond `docs/02 §2`. Exception: Track A adds minimal crypto deps (`aes-gcm`, `rand`/`getrandom`, `base64`, `sha2`).
- **Fail closed:** unknown host 404; bad bundle 503; no auth 401; no permission 403; no config 503.
- **Secrets:** never in bundle/log/response plaintext. `MASTER_KEY` env only. No `Authorization`/`abt_*` in logs.
- **One crate, one job:** `tenant` = admin/Postgres; `data` = runtime pipeline; `auth` = JWT verification; `token` = token lifecycle; `graphql` = read-only schemas (data + render) over Snapshot/`ui`.
- **GraphQL returns data, never markup:** render queries return `component key + props (content/style/layout) + slots` only. No HTML, no CSS source, no module paths (`docs/10 §1`, `§6`).
---

## 7. Internal edge endpoints (`/internal/`)

> **Status: this surface is removed as unused.** The `/internal/*` HTTP API
> (`/internal/oidc/<host>/id`, `/config`, `/rules/<host>`, and the
> `/internal/token/introspect` that was planned for `abt_` tokens) was
> deleted. No nginx location calls it — the edge config resolves tenant and
> OIDC config through `/api/admin/v1/tenant/<host>/...`, see `docs/04 §8` —
> and the Lua tier that would consume these routes is not present in this
> tree. `location ^~ /internal/ { return 404; }` is retained in
> `01-system.conf` purely as a guard in case the path is reintroduced.

The nginx edge does not call any backend `/internal/` endpoint today. Live
tenant/OIDC reads go through the admin lookup namespace on the **public**
Unix socket (`/var/run/backend.sock`):

| Endpoint | Response | Notes |
|---|---|---|
| `GET /api/admin/v1/tenant/{host}/id` | bare tenant id string | host → tenant id (slug) |
| `GET /api/admin/v1/tenant/{host}/auth-config?name=<idp>` | `{ "auth": { ...decrypted secrets... } }` | OIDC/JWT config for the edge login/session flow |
| `POST /api/admin/v1/token/introspect` | `{ "active": bool, "tenant_id"?: int, "user_id"?: string }` | `abt_` resolution; wired, not yet called by an nginx location |
| `GET /api/admin/v1/api-map/{id}` | HTTP row: `{ "query": ... }`; `ws://`/`wss://` row: `text/event-stream` SSE | Generic `sys_api_map` executor (tenant from `Host`); only this GET path is exposed publicly by the static rule in `conf/nginx/map/01-jwt.conf` |

Rules for the lookup namespace:

- These handlers are mounted on the public Unix socket with no app-layer role check; the nginx edge is the trust boundary that routes its own controller to them.
- An unknown host gets `404`; an absent provider or unavailable `MASTER_KEY` gets `503`. Fail closed in every case.
- Answers come from Postgres (`sys_tenant`, `sys_oidc`) with secrets decrypted by `MASTER_KEY` per request. They do not need the in-RAM bundle.
- Responses expose only the fields the edge needs: no `rules`, `files`, theme, or UI document.
- These are admin namespace paths, not REST v1 tenant routes, and they are never exposed to browsers — except the explicit public GET exposure of `/api/admin/v1/api-map/{id}` configured statically in `conf/nginx/map/01-jwt.conf`; all other `/api/admin/*` paths remain protected.
- `api-map/{id}` resolves the tenant from `Host` and scopes the `sys_api_map` lookup to that tenant. Adding a new feed only needs a `sys_api_map` row (and a static nginx route if a different URL is desired); no Rust route change is required.
