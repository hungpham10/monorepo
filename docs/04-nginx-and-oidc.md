# nginx & OIDC: Lazy Cat Petverse

## 1. Purpose & scope

This document describes the **edge layer**: the OpenResty/nginx image that sits in front of Astro SSR and `backend`. It covers routing, caching, multi-tenant host handling, and the optional **staff OIDC** protection implemented in Lua.

Out of scope:

- Astro pages, islands, and client data fetching → `docs/01-frontend-designation.md`
- Backend crates, REST/GraphQL dispatch, snapshots → `docs/02-backend-designation.md`, `docs/03-library-restapi.md`
- Product/runtime overview → `docs/architecture.md`

The config in `conf/nginx/` is the source of truth. This document explains it and records the sharp edges.

## 2. File map & include order

```text
conf/nginx/
├── http.conf                    # http {} context: env, resolver, shm, maps, cache, upstreams, logging
├── map/
│   └── 01-auth.conf             # $lc_scope, $lc_oidc_name
├── http.d/
│   ├── lazycat.conf             # server blocks: public :80 + internal 127.0.0.1:8081
│   └── vhost/
│       ├── 01-public.conf       # REST, images, webhook, GraphQL/admin/internal blocks, Astro SSR
│       ├── 02-auth.conf         # exact /login, /logout, /callback
│       └── 03-protected.conf    # /staff/ (Astro) and /api/staff/ (backend)
└── lua/
    └── lc/
        ├── edge.lua             # OIDC entry points: require_user, require_user_api, login, logout, callback
        ├── tenant.lua           # host → tenant OIDC config, cached in lc_oidc shm
        ├── rules.lua            # protected-prefix matching + filemap lookup (bundle)
        ├── session.lua          # per-tenant session/openidc options
        └── internal.lua         # internal backend helpers + graphql_gate() IP allowlist
```

Include order inside `http {}`:

```text
http.conf
  ├─ env INTERNAL_EDGE_TOKEN;
  ├─ lua_package_path / lua_ssl_* / resolver
  ├─ lua_shared_dict discovery jwks sessions lc_oidc lc_rules
  ├─ include map.d/*.conf            ← repo: map/01-auth.conf
  ├─ proxy_cache_path / upstream
  └─ include http.d/*.conf           ← lazycat.conf
        └─ include http.d/vhost/*.conf ← 01-public, 02-auth, 03-protected
```

Image path mapping:

| Repo path | Path inside the image |
|---|---|
| `conf/nginx/http.conf` | `/usr/local/openresty/nginx/conf/nginx.conf` |
| `conf/nginx/map/*.conf` | `/usr/local/openresty/nginx/conf/map.d/*.conf` |
| `conf/nginx/http.d/**` | `/usr/local/openresty/nginx/conf/http.d/**` |
| `conf/nginx/lua/lc/*.lua` | `/usr/local/openresty/nginx/lua/lc/*.lua` |

`http.conf` is the **only** owner of `upstream`, `map`, `proxy_cache_path`, and `lua_shared_dict`; server blocks must not redeclare them. `nginx -t` runs during the image build, so duplicate declarations or dead includes fail the build instead of production.

## 3. `http.conf` globals

- **Environment:** `INTERNAL_EDGE_TOKEN` (OIDC config calls) and `INTERNAL_GRAPHQL_ALLOW_CIDRS` (GraphQL edge allowlist) must be declared with `env` — OpenResty strips the process environment by default, so any other variable read with `os.getenv()` returns `nil` unless it is declared too. `INTERNAL_GRAPHQL_ALLOW_CIDRS` is a comma-separated list such as `127.0.0.1/32,::1/128`.
- **Lua runtime:** `lua_package_path` includes `/usr/local/openresty/nginx/lua/?.lua`; TLS verification uses the system CA bundle with `lua_ssl_verify_depth 5`.
- **Resolver:** `resolver 1.1.1.1 8.8.8.8 valid=60s ipv6=off;`. A real resolver is required for OIDC discovery, JWKS, and token calls. The compose-only `127.0.0.11` used by opsense does not exist in this image.
- **Shared dictionaries:**

  | Zone | Size | Purpose |
  |---|---:|---|
  | `discovery` | 1m | lua-resty-openidc discovery cache |
  | `jwks` | 1m | lua-resty-openidc JWKS cache |
  | `sessions` | 10m | lua-resty-session storage |
  | `lc_oidc` | 1m | host → tenant OIDC config cache (600 s) |
  | `lc_rules` | 1m | bundle version + protected-prefix / filemap snapshot |

- **Cache & upstreams:** `proxy_cache_path ... keys_zone=WEBSITE:100m inactive=60m`; `upstream backend` = `unix:/var/run/backend.sock` (keepalive 32; public socket renamed from `lazycat.sock` on 2026-12-12); `upstream astro_ssr` = `127.0.0.1:4321` (keepalive 32).
- **Logging:** JSON `main` / `detail` formats to stdout; errors to stderr. Alloy consumes container logs.
- **TLS:** terminated at Cloudflare; nginx listens on `:80` only. `ssl_protocols`, session cache, and gzip are configured for completeness.

## 4. Server blocks

### 4.1 Public `:80` (wildcard)

```nginx
server {
    listen 80 default_server;
    server_name _;
    ...
    include /usr/local/openresty/nginx/conf/http.d/vhost/*.conf;
}
```

- There is **one** public server block. Hosts are not rendered from a static file; every Host lands here and is resolved against the bundle at request time.
- `Host` and `X-Forwarded-Host` are both overwritten with `$host`. This is mandatory: `@astrojs/node` builds `Astro.url` from `X-Forwarded-Host`, and trusting the client header would let a caller choose which tenant to render.
- Cloudflare real-IP ranges are configured; `real_ip_header CF-Connecting-IP`.
- Identity variables are initialised empty and only populated by Lua in protected locations:
  `$lc_user_id`, `$lc_user_email`, `$lc_user_roles`, `$lc_tenant_slug`.
- Astro middleware resolves the site from Host and returns `404` for unknown hosts. The edge does **not** own the host list; the bundle does (`docs/06-tenant-bundle.md`).

### 4.2 Operations locations on the public listener

These are served by the same `:80` listener, gated to loopback so Alloy and the
container healthcheck can use them without exposing them publicly:

| Location | Purpose |
|---|---|
| `= /healthz` | container `HEALTHCHECK`, independent of tenants/Astro |
| `= /metrics` | Prometheus scrape by Alloy; loopback (127.0.0.1/::1) allowed, other clients need `Authorization: Bearer …` |
| `= /nginx_status` | `stub_status` for Alloy; loopback allowed, other clients need a bearer token |

`$remote_addr` is the real client IP (the Cloudflare ranges are in
`set_real_ip_from`), so external requests never match the loopback check.

## 5. Locations

| Location | Upstream | Cache | Auth | Notes |
|---|---|---|---|---|
| `^~ /api/admin/` | — | — | — | Explicit `404`; admin never uses public nginx |
| `^~ /internal/` | — | — | — | Explicit `404`; backend-only OIDC endpoints |
| `= /login` | — | — | `lc.edge.login()` | Starts the OIDC flow |
| `= /logout` | — | — | `lc.edge.logout()` | Destroys session, IdP logout |
| `= /callback` | — | `no-store` | `lc.edge.callback()` | Completes the flow, sets the session cookie |
| `^~ /staff/` | `astro_ssr` | bypass | `lc.edge.require_user()` | Staff UI; identity headers forwarded |
| `^~ /api/staff/` | `backend` | bypass | `lc.edge.require_user_api()` | Staff API; `401` JSON when unauthenticated |
| `~ ^/api/[a-z0-9-]+/v[0-9]+/search$` | `backend` | bypass | `limit_req zone=search` (§10) | Search (island); must precede the generic REST regex |
| `~ ^/api/[a-z0-9-]+/v[0-9]+/feedback$` | `backend` | bypass | `limit_req zone=feedback` (§10) | Feedback write; must precede the generic REST regex |
| `~ ^/api/[a-z0-9-]+/v[0-9]+/ingest/` | `backend` | bypass | `limit_req zone=ingest` + `client_max_body_size 16m`; backend HMAC (§10) | Chunked catalog ingest (producer scripts, `docs/08 §3.8`); must precede the generic REST regex |
| `~ ^/api/[a-z0-9-]+/v[0-9]+/` | `backend` | bypass | none | Public REST for islands, any API version; never cached |
| `GET /api/admin/v1/api-map/{id}` | `backend` | bypass | none (static public rule in `map/01-jwt.conf`) | Generic `sys_api_map` executor; tenant resolved from `Host`. `ws://`/`wss://` rows stream SSE (`proxy_buffering off`, long `proxy_read_timeout` on `location /api/`); HTTP rows return `{"query": ...}`. Only numeric-id GET is public; other `/api/admin/*` paths and non-GET methods stay protected |
| `^~ /img/` | `backend`/S3 | bypass (backend sets cache headers) | none (filemap roles pending, S3.2) | Filemap lookup (exact `src` first, then longest prefix) + tenant S3 prefix whitelist; exact `mode=redirect` rows return `302` (`public, max-age=300`, `nosniff`); default image on miss. Wired in `conf/nginx/vhost/99-assets.conf`; fixtures may still use public `/images/…` |
| `~ ^/api/webhook/[a-z0-9-]+$` | `backend` | bypass | backend HMAC | Rebuild webhook |
| `~ ^/api/([a-z0-9-]+)/graphql$` | — | — | `308` → `/api/$1/v1/graphql` | **Temporary** pre-versioning GraphQL alias (remove after the release following 2026-12-13) |
| `~ ^/api/[a-z0-9-]+/v[0-9]+/graphql` | `backend` | bypass | Loopback: IP allowlist (`lc.internal.graphql_gate`). External build machine: Bearer JWT or `abt_` (§6.7) | `404` unless loopback-allowlisted **or** carrying a valid token; unauthenticated external → `401` (§6.7), never `403` (do not reveal surface) |
| `/` | `astro_ssr` | `WEBSITE`, 60 s fallback | none | Public HTML |

Notes:

- `^~` prefixes (`/staff/`, `/api/staff/`, `/api/admin/`, `/internal/`) stop regex evaluation, so the generic REST/GraphQL regexes cannot capture them.
- `/api/admin/` is blocked at the edge even though the REST regex would match `/api/admin/v1/*`. The backend also fails closed, so this is defence in depth. The single exception is `GET /api/admin/v1/api-map/{id}`: the `$jwt_required` map in `conf/nginx/map/01-jwt.conf` marks only that numeric-id GET (with optional trailing slash) as `0`/public before the admin rule; POST and any other `/api/admin/*` path still require auth. This keeps the generic `sys_api_map` executor in the admin namespace while exposing it publicly only through static nginx routing.
- `/internal/` is the edge-to-backend control surface (see §8). It must never be reachable publicly.
- **GraphQL runs on the single public port.** Astro calls `http://127.0.0.1:80/api/<slug>/v1/graphql`. `graphql_gate()` allows the request only when `remote_addr` is in `INTERNAL_GRAPHQL_ALLOW_CIDRS`; otherwise it returns `404` (not `403`, to avoid revealing the endpoint). External Cloudflare traffic is never in the allowlist. **Build machines** (Zalo/Telegram) use the same path from outside with a Bearer token (§6.7): loopback (SSR, no token) and external (token required) are two branches of one location — there is no separate public GraphQL path (`plans/dot-3b-render-graphql.md` RG3). Versioning: all tenant API regexes accept any `v<N>` segment (`docs/architecture.md §4`); an unknown version simply has no backend route (`404`).
- **Ingest is a producer surface, not a public one.** The dedicated `ingest` location (own rate zone, 16 MB body cap) must precede the generic REST regex; authentication is the backend HMAC (`docs/08 §3.8`), nginx adds no identity headers for it.
- **Protected prefixes** come from the bundle. The edge evaluates them in `access_by_lua` before proxying any public location: unauthenticated → `302 /login?next=<path>`; authenticated without the role → `403`; authorized → proxy. Matching is by the longest prefix, and a tie resolves to protected (fail-closed). Protected responses bypass `proxy_cache` and set `Cache-Control: private, no-store`.
- Reserved tenant slugs: `admin`, `webhook`, `healthz`, `metrics`, `s`. The exporter and the bundle loader reject them; nginx only needs the regex `[a-z0-9-]+`.

## 6. Edge OIDC

OIDC protection is **optional and scoped to staff routes**. The public site and the public REST API never trigger Lua auth.

### 6.1 Scope maps (`map/01-auth.conf`)

```nginx
map $uri $lc_scope {
    default        0;      # public: no Lua
    ~^/staff/      1;      # staff UI: redirect to IdP
    ~^/api/staff/  2;      # staff API: 401 JSON
}

map $uri $lc_oidc_name {
    default        "default";
}
```

`$lc_scope` selects the failure mode; `$lc_oidc_name` selects which OIDC provider entry to load. The name is a hook for a future second provider; today every tenant uses `default`.

### 6.2 Entry points (`lua/lc/edge.lua`)

| Function | Used by | Behaviour |
|---|---|---|
| `login()` | `= /login` | Resolves tenant config, starts `openidc.authenticate` (redirect) |
| `callback()` | `= /callback` | Completes the flow, publishes identity, redirects to the original target |
| `logout()` | `= /logout` | Destroys the session and calls the IdP end-session endpoint if available |
| `require_user()` | `/staff/` | UI: redirect when unauthenticated; `403` for a missing role; `503` fail-closed |
| `require_user_api()` | `/api/staff/` | API: `401` JSON instead of a redirect; `403` for a missing role; `503` fail-closed |

`require_user` and `require_user_api` share the same authentication/role logic; only the unauthenticated response differs.

### 6.3 Tenant config resolution (`lua/lc/tenant.lua`)

On a cache miss (`lc_oidc` shm, 600 s TTL), Lua calls the backend **over the public Unix socket** (`/var/run/backend.sock`) through the admin lookup namespace:

```text
GET /api/admin/v1/tenant/<host>/auth-config?name=<oidc_name>
```

The backend returns the tenant's OIDC configuration from **RAM** (decrypted from the bundle at startup; the backend does not query Postgres here):

```json
{
  "id": "petverse",
  "tenant_id": 2,
  "issuer": "https://idp.example.com",
  "client_id": "...",
  "client_secret": "...",
  "session_secret": "...",
  "protected": true,
  "required_roles": ["staff"],
  "expected_alg": "RS256"
}
```

- `id` is the **slug** (never a number): it is used as `lazycat:<id>` audience and as `X-Edge-Tenant`. `tenant_id` is separate and numeric.
- The response is the tenant's OIDC config with secrets decrypted by `MASTER_KEY`; the old `/internal/oidc/<host>/config` and `/internal/rules/<host>` endpoints are removed as unused, and `/internal/` stays `404` at the edge as a guard.
- Any non-`200`, connection failure, or missing required field (`issuer`, `client_id`, `client_secret`) returns `nil`; callers then fail closed with `503`.
- Caching in `lc_oidc` means a config change can take up to 600 s to reach the edge. Restart nginx (or flush the zone) for an immediate effect.
- If the bundle is missing or `MASTER_KEY` cannot decrypt the secrets, the backend reports the tenant as having no usable OIDC config, and protected pages fail closed while public pages keep serving.

### 6.4 Sessions (`lua/lc/session.lua`)

| Option | Value |
|---|---|
| Storage | `shm` zone `sessions`, prefix `lc:` |
| Audience | `lazycat:<config.id>` — isolates tenants |
| Secret | `config.session_secret` (from `sys_oidc`, decrypted via `sys_token_map`; no env fallback) |
| Cookie | HttpOnly, Secure, SameSite=Lax |
| Timeouts | 30 min idle, 8 h rolling, 24 h absolute |

`shm` storage is single-replica only. A later multi-replica deployment needs Redis (or another shared session store). Per-tenant `session_secret` from `sys_oidc` is the only source; the `OIDC_SESSION_SECRET` env fallback was removed and nginx now fails closed (500) when the admin API cannot return tenant auth config.

### 6.5 Role gate & identity publication

If `required_roles` is non-empty, the user must hold at least one of the listed roles using `required_claim` (default `roles`). **Roles are hierarchical:** the bundle's `role_closure` expands the user's roles to include inherited parents before the check, so a user holding `admin` satisfies a rule that requires `staff` when `admin → staff`. A missing role produces `403` with `{ "error": "Insufficient role", "required": [...] }`.

On success, Lua publishes:

| nginx variable | Value |
|---|---|
| `$lc_user_id` | `id_token.sub` |
| `$lc_user_email` | `user.email` |
| `$lc_user_roles` | comma-joined roles from the user's claim (`required_claim`, default `roles`) — **not** `required_roles` |
| `$lc_tenant_slug` | `config.id` |

`/staff/` forwards all four as `X-Edge-User-Id`, `X-Edge-User-Email`, `X-Edge-User-Roles`, `X-Edge-Tenant`. `/api/staff/` forwards id, roles, and tenant.

These headers are trusted only because `/staff/` and `/api/staff/` are the only locations that set them and the backend is reached through the local socket.

### 6.6 Failure matrix

| Situation | UI (`/staff/`) | API (`/api/staff/`) |
|---|---|---|
| No OIDC config / backend unreachable | `503` JSON | `503` JSON |
| IdP unreachable | `503` JSON | `503` JSON |
| Unauthenticated | `302` to IdP (handled by openidc) | `401` JSON |
| Authenticated, role missing | `403` JSON | `403` JSON |
| Authenticated, role present | proxy to Astro + identity headers | proxy to backend + identity headers |

All error bodies are JSON `{ "error": string }`, except `302` redirects.

### 6.7 Public GraphQL for build machines (RG3)

One location (`~ ^/api/[a-z0-9-]+/v[0-9]+/graphql`, §5), two branches decided in an
`access_by_lua_block` ported from the opsense pattern (`04-api.conf`, extended
`map/01-auth.conf` §6.1 — the existing scope/oidc_name maps, **not** a new
`map/01-jwt.conf` — + new `map/05-cors.conf`):

| Branch | Condition | Behaviour |
|---|---|---|
| Loopback SSR | `remote_addr` in `INTERNAL_GRAPHQL_ALLOW_CIDRS` (Astro in-container) | Allowed without a token; sets `X-User-Id: internal`. Browsers never take this branch (their `remote_addr` is Cloudflare). |
| External, JWT | `Authorization: Bearer <jwt>` not starting with `abt_` | Verify via JWKS (or HS256 per tenant config); set `X-User-Id`, `X-User-Role`, `X-Client-Id`, `X-Audience-Id`. Invalid → `401` JSON. |
| External, `abt_` | Bearer starts with `abt_` | Introspect: `POST /api/admin/v1/token/introspect` over the public Unix socket (`/var/run/backend.sock`) with `X-Edge-Token` + `X-Tenant-Id`, body `{ token }`. Resolution uses `TokenStore::resolve_user_token` (hash/expiry/revoke). Cache the raw response in `ngx.shared.tenant` under `abt:<sha1_bin(token)>` for **60 s** — revocation takes effect within 60 s. Inactive/backend error → `401` (fail closed). |
| External, no/invalid token | — | `401` JSON `{ "error": "…" }`. Never `403`, never the `404` used for non-allowlisted loopback probes. |

Rules:

- The backend is the trust anchor for `abt_`: nginx only forwards the raw
  introspect response and the `X-Tenant-Id` it resolved from the bundle; the
  `user_id` claim comes from `resolve_user_token`, never from nginx.
- Tokens are never logged; cache keys are SHA-1 hashes. Introspect responses
  may later grow `role`/`scopes`/`expires_at` without an nginx change — nginx
  already forwards `active`/`user_id`/`tenant_id` and ignores extras.
- CORS: `OPTIONS` preflight answers `204` with the allowlist from
  `map/05-cors.conf` (build machines are non-browser clients; this mainly
  protects future browser-admin tooling).
- `buildManifest` (§10 of `docs/10-render-graphql.md`) rides this same
  location and auth; it returns screen metadata only, no content.

## 7. Caching & security matrix

| Surface | Cache | `Set-Cookie` | Auth |
|---|---|---|---|
| Public HTML (`/`) | `WEBSITE`, 60 s fallback; Astro sets the real TTL | hidden | none |
| Public REST (`/api/<slug>/v<N>/`) | bypass (never cached) | — | none |
| Ingest (`/api/<slug>/v<N>/ingest/`) | bypass | `16m` body | `limit_req` + backend HMAC |
| Device auth (`/api/oauth/v1/device/{pair,pair/token,rotate}`) | bypass | — | edge-public; backend proof / device signature (`docs/13`) |
| Investing price ingest (`POST /api/<slug>/v2/investing/.../price`) | bypass | — | edge-public; backend device signature + `price:write` scope |
| Public images (`/img/`) | bypass | — | none / filemap roles |
| Protected pages (bundle rules) | bypass + `private, no-store` | forwarded | edge session + role |
| Webhook | bypass | — | backend HMAC + timestamp |
| Staff UI / API | bypass (`no-store`) | forwarded | edge OIDC |
| `/callback` | `no-store` | session cookie | edge OIDC |
| `/login`, `/logout` | not cached (no explicit cache header) | session cookie | edge OIDC |
| Admin / internal | not proxied publicly | — | backend / edge token |

- Cache key is `"$scheme$host$uri$is_args$args"`, so tenants never share entries.
- `proxy_hide_header Set-Cookie` is applied to public HTML only.
- `proxy_cache_lock` + `use_stale` + `background_update` protect against stampedes; Astro cannot provide that.
- `proxy_cache_valid` values are fallbacks; Astro decides the real TTL through `Cache-Control` / `X-Accel-Expires`.

## 8. Backend contract for the edge

> **Status: the `/internal/*` HTTP surface was removed as unused.** No nginx
> location calls it (the edge config in this repo resolves tenant/OIDC config
> through `/api/admin/v1/tenant/<host>/...`, see below), and the Lua tier that
> would consume it is not present in this tree. What remains live is the X1.5
> bundle watcher (`features/data/src/reload.rs`), which polls `BUNDLE_FILE`
> every 5s and swaps tenant edge config in place. If an edge consumer is
> added later, reintroduce a single authenticated endpoint per need rather
> than the previous four-endpoint surface.

The edge currently gets tenant/OIDC config from the admin lookup namespace on
the public Unix socket:

| Endpoint | Response | Purpose |
|---|---|---|
| `GET /api/admin/v1/tenant/{host}/id` | bare tenant id string | host → tenant id |
| `GET /api/admin/v1/tenant/{host}/auth-config?name=<oidc>` | `{ "auth": { ...decrypted secrets... } }` | OIDC/JWT config for the edge login/session flow |
| `POST /api/admin/v1/token/introspect` | `{ "active": bool, "tenant_id"?: int, "user_id"?: string }` | `abt_` base-token resolution (§6.7); wired for `abt_`, not yet called by an nginx location |
| `GET /api/admin/v1/api-map/{id}` | HTTP row: `{ "query": ... }`; WS row: `text/event-stream` | Generic `sys_api_map` executor, tenant-scoped by `Host`; publicly reachable only for GET numeric ids via the static nginx map rule. Query args are sorted and substituted into `{}`/`:0` placeholders; WS rows require `?symbol=...` when the frame template uses `["{}"]` |

Rules for the lookup namespace:

- These are read by nginx over the public Unix socket (`/var/run/backend.sock`) and are not exposed through the public vhost's external interface.
- They read Postgres (`sys_tenant`, `sys_oidc`) and decrypt secrets with `MASTER_KEY` per request, so they require the database. This is why the X1.5 bundle watcher matters: it keeps edge-relevant rules/files in RAM without a round trip.
- `/internal/` is blocked at the edge by `location ^~ /internal/ { return 404; }`; that block is retained as a guard in case the path is reintroduced.

Rules for any future authenticated edge endpoint:

- Every call carries `X-Edge-Token` equal to `INTERNAL_EDGE_TOKEN` (constant-time compare). Missing/wrong → `401`, never logged. Unknown host → `404`; unavailable `MASTER_KEY` or missing bundle → `503`.
- `<host>` is the only selector; the backend resolves host → slug through the bundle.
- Answers come from the in-RAM bundle without Postgres when served from the reload state.
- Responses expose only what the edge needs — no theme, UI document, or unrelated rules/files.
- These are ops surfaces outside `/api` and stay unversioned.

## 9. Boundary: edge auth vs backend auth

Two independent trust domains:

| | Staff (edge) | Admin (backend) |
|---|---|---|
| Entry | nginx `/staff/`, `/api/staff/` | Unix socket `/var/run/lazycat-admin.sock` |
| Auth | lua-resty-openidc at the edge | OIDC JWT verified in `backend` |
| Identity | forwarded as `X-Edge-User-*` headers | derived from the bearer token / `Cf-Access-Jwt-Assertion` |
| Sessions | lua-resty-session in `sessions` shm | none (stateless JWT) |
| Failure | `302` / `401` / `403` / `503` from nginx | `401` / `403` / `503` from the dispatcher |

Admin never goes through nginx. Staff never goes through the admin socket. A change to one must not weaken the other.

A third plane authenticates **devices** at the backend on edge-public routes: `POST
/api/oauth/v1/device/pair`, `/pair/token`, `/rotate` are forced public in
`conf/nginx/map/01-jwt.conf` and prove possession with a pairing proof or per-request Ed25519
signature; admin approval/revocation goes through the admin socket with `device:write`. The
investing price-ingest route stays public at the edge and is guarded in the backend (scope
`price:write`, `DEVICE_AUTH_ENFORCE`). Protocol and config: `docs/13-device-auth.md`.

## 10. Operational notes

- **Build-time validation:** `nginx -t` runs while building the image, catching duplicate `upstream`/`map`, bad includes, and Lua syntax errors.
- **Config propagation:** OIDC config is cached for 600 s. Tenant host/slug/rule changes are published by the bundle exporter; nginx reloads `lc_rules` when the bundle version changes and needs no per-tenant edit. A **new slug** still requires a backend restart.
- **Single replica:** `sessions`, `lc_oidc`, and `lc_rules` are in-memory. Horizontal scaling requires a shared session store and a cache strategy.
- **Logs:** nginx JSON logs go to stdout/stderr and are collected by Alloy. Do not log bearer tokens or session cookies; the current formats do not.
- **Rate limiting:** `limit_req_zone` lives in `conf/nginx/http.conf` (http context), not in a server block:
  ```nginx
  limit_req_zone $binary_remote_addr zone=feedback:10m rate=10r/m;
  limit_req_zone $binary_remote_addr zone=search:10m   rate=5r/s;
  limit_req_status 429;
  ```
  The dedicated `search`/`feedback`/`ingest` locations (§5) apply `limit_req zone=search burst=10 nodelay`, `zone=feedback burst=5 nodelay` and `zone=ingest burst=10 nodelay` (30 r/m) and must be declared **before** the generic `/api/<slug>/v<N>/` regex (nginx picks the first matching regex location). A dedicated `error_page 429 = @too_many` returns JSON `{ "error": "rate limited" }` instead of the default HTML page. Exceeding feedback lands before the backend — this is what keeps the JSONL sink from filling the disk.
- **TLS:** Cloudflare terminates TLS; `X-Forwarded-Proto` is pinned to `https`. Do not expose `:80` directly.
- **GraphQL gate:** the loopback allowlist is IP-based, not an auth token. Any process inside the container that reaches loopback can still call GraphQL; keep the allowlist tight. External build machines authenticate at the edge (§6.7: JWT or `abt_` introspect, 60 s cache) — the backend trusts only nginx-set identity headers. **TODO:** `graphql_gate()` must implement real CIDR matching (or vendor `resty.iputils`); until then it matches an exact address or a /32 / /128, so broader ranges do not work.

## 11. Known gaps

Recorded as observed state, not as a work list.

| Gap | Detail |
|---|---|
| GraphQL CIDR matcher (TODO) | `graphql_gate()` needs real CIDR parsing; until implemented it matches an exact address or /32 / /128 only. The build-machine branch (§6.7, RG3) does not exist yet — external GraphQL is still `404`. |
| `abt_` introspect endpoint (RG3) | `POST /api/admin/v1/token/introspect` (§8, wired) + the §6.7 `access_by_lua_block` are designed, not implemented. Until then, `abt_` tokens cannot call public GraphQL. Cache TTL is 60 s by design; revocation latency ≤ 60 s. |
| Dead `fetch_tenant_id()` | Defined in `tenant.lua` but never called; only `/config` is fetched. The `/internal/oidc/*` surface that `tenant.lua` would have used is removed as unused; the edge reads `/api/admin/v1/tenant/<host>/auth-config` instead. |
| Protected-prefix engine (S2.1) | Prefix matching, login redirect, `403`, and cache bypass are designed but not implemented yet. Rules come from the bundle at runtime via the X1.5 watcher; nginx blocks `/internal/` with `404`, and the removed `/internal/rules/<host>` endpoint is not back. |
| Image serving (S3.1) | Backend `/img/<src>` resolves exact `src` rules first, then longest prefixes, to a private S3 object or an external `302` redirect, and returns 200 with a default image on any miss (unit-tested). nginx `location ^~ /img/` (`conf/nginx/vhost/99-assets.conf`) proxies to the backend. `files[].required_roles` enforcement via edge rules (S3.2) is still not wired. Admin file routes under `/api/admin/v1/tenants/{id}/files` support bulk `PUT` with `mode`, image upload to S3, JSON redirect registration, listing with `?prefix=`, and delete; mutations require `file:write` and trigger a bundle export (unit-tested). |
| `OIDC_SESSION_SECRET` fallback | Removed: per-tenant `session_secret` from `sys_oidc` (via admin API) is the only source; `/login` and `/logout` now return 500 if the admin API cannot serve auth config. |
| Sessions are single-replica | `shm` only; Redis is required before scaling out. |
| Device replay cache | Device nonces live in Postgres (`sys_device_nonce`, TTL `DEVICE_NONCE_WINDOW_SECS`, default 300 s), so replay rejection is global across replicas/processes. |
| Config cache latency | Up to 600 s after an OIDC config change; flush `lc_oidc` or restart for immediate effect. |
| No `/staff/` design | `01-frontend-designation.md` has no staff pages; `/staff/` currently proxies Astro SSR without a documented route. |
