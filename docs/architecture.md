# Architecture: Lazy Cat Petverse

## 1. Overview

**Product:** Lazy Cat Petverse — a lookup and comparison platform for pet food nutrition (cats and dogs).
**Design source:** Figma file `figma_8h6oYge9OqXEed6FULlBUm.json` (canvas "Lazy Cat Petverse", key `8h6oYge9OqXEed6FULlBUm`).
**Design:** mobile-first, 393 px frame.
**Project name (single word):** `lazycat` — platform (image, binary). First site: slug `petverse` → API `/api/petverse/v1/`.

**Render principle:** "SSR everywhere, but not hard full-SSR". Every route goes through **Astro SSR** to return HTML (SEO, cacheable at the edge/proxy), but interactive pieces are split into **Svelte islands** that hydrate on the client and call REST — interaction is not stuffed into a single SSR pass.

**Backend principle:** routes are **declared, not hand-registered**. The `backend` binary composes `Module`s built on the in-house `library-restapi` dispatcher: each request is decoded into a named `Input`, validated, then walks an ordered list of `Branch`es guarded by `Gate` predicates until a `Controller` runs. Details of that layer live in `docs/03-library-restapi.md`.

## 2. Runtime architecture

```text
Postgres sys_* (admin-only) ──exporter──▶ bundle.json (DATA_DIR)
                                            ├─▶ backend   (TenantRuntime per slug, startup)
                                            ├─▶ Astro          (registry.ts, host → site)
                                            └─▶ nginx Lua      (rules, filemap, OIDC config)

Client → nginx (proxy_cache for HTML) → Astro SSR middleware (bundle host → site, sets locals.site)
              │                              └→ POST /api/<slug>/graphql ── nginx IP gate ──→ backend → in-RAM Snapshot ← Sheet
              │
              ├→ /api/<slug>/v1/* (REST for islands; never cached) ─────────→ same dispatcher, same Snapshot
              ├→ /img/* (filemap lookup + S3 prefix whitelist) ─────────────→ S3 / default image
              ├→ /staff/*, /api/staff/* (optional) ── nginx OIDC ──→ Astro / backend (identity headers)
              └→ /internal/oidc/* (edge → backend, X-Edge-Token; blocked publicly)

backend request path:
  Module → Route(path, input name, method) → Branch(gate, controller) → Controller → Output → JSON
```

- **Configuration source:** Postgres is the source of truth for tenant configuration (host, slug, brand/theme, roles, sitemap, filemap). An exporter writes a versioned **bundle** to disk; the backend, Astro, and the edge read that bundle and never query the DB on the request path. Bundled OIDC secrets are ciphertext, decrypted into RAM at startup (see `docs/06-tenant-bundle.md`).
- **Data source:** Google Sheets is the source of truth for catalog data. The backend refreshes periodically and loads a **Snapshot into RAM** (also persisted to disk for fast restarts). Every query reads the Snapshot → cheap responses, no direct Sheet hits.
- **Astro SSR** calls **internal GraphQL** at `INTERNAL_GRAPHQL_URL` (default `http://127.0.0.1:80`), i.e. through nginx on the single public port, where `graphql_gate()` allows it only for `INTERNAL_GRAPHQL_ALLOW_CIDRS`. The backend has no separate GraphQL TCP listener.
- **Svelte islands** (after hydration) call **REST `/api/<slug>/v1/*`** (slug passed from the layout as a prop — see `01-frontend-designation.md §2.2`) for interactive work (search, comparison data, feedback).
- **nginx `proxy_cache`** is the primary HTTP cache for public HTML only. REST `/v1/*` is always bypassed (unbounded `q` cardinality), and GraphQL is never cached. The backend does **not** use in-process caching (no `moka`) — it keeps only the Snapshot and version metadata.
- **Astro middleware by Host:** each request resolves the site by hostname and sets `Astro.locals.site` via `next()` — **level 1 (shared pages, different theme/data) needs no rewrite**; `next(path)` is only for level 2 (sites with their own routes, see `01-frontend-designation.md §2.1`).
- **Optional staff OIDC at the edge:** `/staff/` and `/api/staff/` are protected by nginx (lua-resty-openidc) before reaching Astro or the backend. Tenant OIDC config is fetched from `/internal/oidc/<host>/config` with `X-Edge-Token`. Public pages and public REST never trigger edge auth. See `04-nginx-and-oidc.md`.

### 2.1 Dispatch model (`library-restapi`)

The backend does not register handlers one by one. It builds a route table at startup:

```rust
Module::new("petverse")
    .route(
        Route::new("/api/petverse/v1/compare", "CompareProducts", Method::GET)
            .default_branch(compare_controller(runtime.clone())),
    )
```

For every request the dispatcher performs the same steps:

1. **Decode.** The route names an input (`"CompareProducts"`). `library_typetag::parse` looks the name up in the registry populated by `#[library_typetag::register]` and decodes the request into `Box<dyn Input>`. JSON bodies carry **no `type` field** — the route's input name is the only selector. Unknown names and malformed payloads both produce `400`.
2. **Validate.** `Input::check()` runs once, before any gate, and returns `Err(Vec<FieldError>)` → `422`. Gates can therefore assume a well-formed body.
3. **Dispatch branches in declaration order.** A branch whose gate evaluates `true` runs its controller. The first match wins, so the most specific branch is declared first and a catch-all is last. If no branch matches → `403`.
4. **A gate error aborts dispatch.** It is returned as-is; no later branch is tried and no controller runs.
5. **Serialize.** The controller returns `Box<dyn Output>`; the framework serializes it to `application/json` → `200`.

Two evaluation paths exist behind the same semantics: a purely synchronous gate tree runs with no future allocation; a tree containing an async predicate (JWT verification, for example) is walked asynchronously with a per-request memo. Both are implementation details of the library and are transparent to route authors.

**Per-tenant modules.** The slug is part of the static route path, and tenant modules are built **at startup from the bundle** (`docs/06-tenant-bundle.md`). Each tenant's controllers capture its own `Arc<TenantRuntime>`, so the request path never parses a slug and never looks a tenant up. Adding a tenant means writing DB rows, running the exporter, and restarting (a config-only change can reload; a new slug cannot, because routes are static).

**Cross-cutting concerns** (the `X-Data-Version` header, `ETag`, `Retry-After`) are not part of the dispatcher. `X-Data-Version`/`ETag` are registered as Actix middleware through the `Configure` hooks passed to `serve`; readiness controllers attach `Retry-After` to their `ApiError`. Middleware resolves the tenant from the path and reads its runtime metadata.

## 3. Render & cache strategy

### 3.1 Render matrix by route

| Route | HTML render (SSR) | Data at SSR time | Island (after hydrate) | Island source | Nginx cache (HTML) |
|-------|-------------------|------------------|------------------------|---------------|--------------------|
| `/`, `/category/[slug]` (`/category/meo`, `/category/cho`), `/product/[id]` | Full content (SEO) | GraphQL (`products`, `product`, `filters`, `navigation`, `siteInfo`) | Light interaction (e.g. feedback), compare button updates the store | `localStorage`, REST when needed | Yes — TTL 60 s (product may be longer, a few minutes) |
| `/search?q=` | SSR shell + **first-page results** for `q` (SEO/bots) | GraphQL `search` (when `q` is present) | `SearchBox`, filters, grid — refetch when the user changes the query | REST `/v1/search` | **Bypass** (high cardinality) |
| `/compare` | SSR **static shell only** (title, instructions, skeleton, SEO text "Compare cat/dog food nutrition…") | No data for `ids` (`ids` live in the browser) | `ComparePage` reads `localStorage`, then fetches data | REST `/v1/compare?ids=` | Static shell may be cached briefly, or bypassed (identical for every user) |
| `/feedback` | Page + form | `navigation`, `siteInfo` (if the layout needs them) | `FeedbackForm` submit | REST `POST /v1/feedback` | Yes — TTL 60 s |
| `/kiến-thức`, `/lazy-cat`, `/blog/[slug]` | SSR/static content | GraphQL/CMS depending on the page | As needed | — | Yes (longer TTL for rarely changing content) |
| 404 / error | SSR | — | — | — | No cache |

**Hydration guidance (Astro):** `client:load` for the main interactive islands (`SearchBox`/filter/grid on `/search`, `ComparePage` on `/compare`); `client:visible` or `client:idle` for forms and secondary blocks (`FeedbackForm`, non-critical badges/drawers).

**Screen-driven pages (CR, `docs/10-render-graphql.md`):** `/` and `/search` migrate to Layer 0 — the page requests `screen(id, params)` and renders the returned sections through the compile-time registry (`sites/render/`). Their `Data at SSR time` becomes the resolved render tree (`props` = `{ content, style, layout }` per section); hydration per section comes from `section.hydration` via the four static wrappers (`IslandLoad/Visible/Idle/Only`). All other rows keep direct imports until a screen document exists for them. Fallback is GraphQL → `bundle.ui` → static page (`docs/10 §8`).

### 3.2 nginx edge (routing & cache)

The full edge configuration — include order, Lua/OIDC, sessions, locations, and known gaps — is documented in `docs/04-nginx-and-oidc.md`. The essentials:

- **One public server block** (`listen 80 default_server; server_name _;`) receives every Host. Hosts are not rendered from the bundle at build time; Astro middleware resolves the site from the bundle and returns `404` for unknown hosts. nginx overwrites both `Host` and `X-Forwarded-Host` with `$host`, so a client cannot select a tenant.
- **One internal listener** on `127.0.0.1:8081` serves `/healthz`, `/metrics`, and `/nginx_status` for the container healthcheck and Alloy. It is unreachable from the public block.
- **Two upstreams** in the same image: `backend` = `unix:/var/run/backend.sock` and `astro_ssr` = `127.0.0.1:4321`.
- **Public socket naming:** the public backend Unix socket is `/var/run/backend.sock`
  (renamed from `lazycat.sock` on 2026-12-12; `PUBLIC_SOCK` overrides it in dev). The
  admin socket stays separate at `/var/run/lazycat-admin.sock`.

| Surface | Location | Upstream | Cache |
|---|---|---|---|
| Public HTML | `/` | Astro | `WEBSITE`, 60 s fallback; Astro sets the real TTL |
| Public REST | `/api/<slug>/v1/` | backend | bypass (never cached) |
| Images | `/img/` | backend/S3 | bypass; filemap lookup + tenant prefix whitelist |
| Webhook | `/api/webhook/<id>` | backend | bypass |
| GraphQL | `/api/<slug>/graphql` | backend | bypass (POST); `404` unless loopback (SSR) or a valid build-machine token at the edge — `docs/04 §5`, `docs/10 §10` |
| Admin | `/api/admin/` | — | `404` from the edge; the real admin API uses its own socket |
| Internal control | `/internal/` | — | `404` from the edge |
| Staff UI / API | `/staff/`, `/api/staff/` | Astro / backend | bypass; edge OIDC |

- **Cache ownership:** Astro sets `Cache-Control`/`X-Accel-Expires`; nginx keeps `proxy_cache_lock`, `use_stale`, and `background_update` for stampede protection. The cache key includes `$host`, so tenants never share entries. REST `/v1/*` uses `proxy_no_cache 1; proxy_cache_bypass 1;`.
- **Protected prefixes:** rules from the bundle are enforced here (longest prefix wins, fail-closed). Unauthenticated → `302 /login?next=<path>`; authenticated without the role → `403`. Protected responses bypass `proxy_cache` and carry `Cache-Control: private, no-store`.
- **GraphQL gate:** Astro reaches GraphQL through the same public nginx port. `lc.internal.graphql_gate()` allows only addresses in `INTERNAL_GRAPHQL_ALLOW_CIDRS` (env on nginx) and returns `404` otherwise. It is an IP allowlist, not authentication; a process inside the container on loopback still bypasses it. **TODO:** CIDR matching in Lua (`resty.iputils` or an equivalent). The **public build-machine surface** shares this path: external callers must present a Bearer JWT (JWKS/HS256) or an `abt_` base token introspected by the edge (60 s cache); loopback SSR stays unauthenticated. Detail: `docs/04 §5`–`§6`, `docs/10 §10` (RG3).
- **Staff OIDC (optional):** `/staff/` and `/api/staff/` are protected by lua-resty-openidc. Tenant OIDC config is fetched from the backend's `/internal/oidc/<host>/config` over the Unix socket with `X-Edge-Token`, cached for 600 s. See `04-nginx-and-oidc.md §6–§9` for flows, sessions, and the edge/backend auth boundary.
- **Prerequisite for Host resolution:** `astro.config.mjs` must set `security.allowedDomains: [{}]`; otherwise `Astro.url` falls back to `localhost` and every site 404s. Regression test: `pkgs/frontend/src/__tests__/astro-config.test.ts`.

### 3.3 Data versioning (`X-Data-Version`)

- The backend attaches `X-Data-Version` (and `ETag` where appropriate) to GraphQL/REST responses and exposes it through `GET /api/<slug>/v1/health` (per-tenant readiness; liveness is `GET /healthz`). The header is injected by a `Configure` middleware that resolves the tenant from the path and reads its runtime metadata; controllers do not set it.
- On REST `GET` (and `/health` 200): `ETag: "<data_version>"`. A matching `If-None-Match` answers `304` with no body, keeping `ETag` and `X-Data-Version`. GraphQL is POST → no `ETag`. `data_version` only changes when the Snapshot content changes (`docs/08-data-pipeline.md §4.3`), so unchanged data keeps a stable `ETag` across refreshes.
- Astro SSR embeds `X-Data-Version` in the HTML (for example `<meta name="x-data-version" content="...">`) for debugging and observing refresh latency. Cost is ~0.
- **Render surfaces also version by `ui.version`** (independent counter, `docs/10 §9`): a screen response's ETag is `"<slug>:<screen>:<ui_version>:<data_version>"`, so a UI edit and a catalog refresh bust the cache independently. `Screen.version` in GraphQL responses is `ui.version` at resolution time.

### 3.4 Monoserver packaging (Earthfile + supervisor) & observability

- **One image**, built with `Earthfile`, contains `supervisord` (PID 1) managing 4 services — `openresty (nginx)`, `backend` (unix socket), `astro` (:4321), `grafana-alloy`.
- **Astro calls GraphQL through nginx** on the same public port (`INTERNAL_GRAPHQL_URL`, base-only env) + the slug from `Astro.locals.site`; the edge IP allowlist gates it and browsers never call GraphQL.
- **Grafana Alloy** collects: logs from `/var/log/lazycat/*.log` → `loki.write`; metrics scraped from `127.0.0.1:8081/metrics` and `127.0.0.1:8081/nginx_status` (the internal nginx block — not the public server block) → `prometheus.remote_write` to Grafana Cloud. Secrets via env: `GRAFANA_CLOUD_PROM_URL/USER/KEY`, `GRAFANA_CLOUD_LOKI_URL/KEY`.
- **Release:** `.github/workflows/release.yml` runs `earthly build +image` and pushes `ghcr.io/<owner>/lazycat-monoserver` on `v*` tags.

## 4. API surfaces

| Layer | Endpoint | Scope | Callers | Purpose |
|-------|----------|-------|---------|---------|
| REST v1 | `/api/<slug>/v1/*` (first site: `/api/petverse/v1/*`) | Public (through nginx) | Svelte islands, future mobile app | Interactive/simple work: search, filters, products, comparison data, feedback |
| Images | `/img/<src>` | Public (through nginx) | Browsers | Resolve `src` through the tenant filemap to a private S3 object; default image when missing |
| GraphQL | `/api/<slug>/graphql` | **Internal SSR + public build machine (render surface)** | Astro SSR; mini-app builders (Zalo/Telegram) | Data surface: nested catalog data for HTML in one request (§4.2). Render surface: resolved screen trees — `component` + `props {content,style,layout}` (§4.2b, `docs/10`) |
| Staff UI / API | `/staff/*`, `/api/staff/*` | Staff only (edge OIDC) | Staff tooling | Operational/staff views; identity forwarded as `X-Edge-User-*` |
| Internal control | `/internal/oidc/<host>/*` | Backend only, blocked at the edge | nginx Lua | Tenant OIDC config for edge auth (`X-Edge-Token`) |

REST and GraphQL are `Module`s in the same dispatcher and the same process. GraphQL is an `Input` (`GraphqlRequest`) whose controller drives the `async-graphql` schema; REST routes are one `Route` per endpoint. Staff and internal routes follow the same dispatcher; their protection lives in nginx, not in the route table.

> **Splitting the BFF later changes one thing:** `INTERNAL_GRAPHQL_URL` (an env var, mandatory from now on — see `01-frontend-designation.md §8`). GraphQL is "safe" today only because traffic passes nginx on the single public port and the edge IP allowlist admits loopback; **before moving it to another container, add a shared secret or mTLS between FE and BFF**.

### 4.1 REST v1 — endpoints

Each route declares one input type. GET routes decode it from the query string; POST routes decode it from the JSON body. The input name is also the registry key, so it must match the `#[library_typetag::register]` name exactly.

| Method | Endpoint | Input | Description |
|--------|----------|-------|-------------|
| GET | `/api/<slug>/v1/search?q=...&type=...&life_stage=...&health_need=...&species=...&brand=...&price_min=...&price_max=...&limit=20&offset=0` | `SearchProducts` | Inverted search (island), BM25 over the in-RAM index (`docs/09`). `q` is required (1–100 chars); `check()` rejects an empty query and out-of-range pagination (`limit` 1–50). `type` accepts multiple values (`type=dry&type=wet` or comma-separated, OR). Response `{ items, total, limit, offset }` with `score` on each item. **List items are summary + `nutrition` (no `description`)**; full fields only on product detail (`docs/09 §9.1`). |
| GET | `/api/<slug>/v1/filters` | `ListFilters` | Filter catalog (`product_type`, `life_stage`, `health_need`, `price`, `brand`) as a bare `FilterCategory[]` array. |
| GET | `/api/<slug>/v1/products?type=...&life_stage=...&health_need=...&price=...&limit=...&offset=...` | `ListProducts` | Product list (same filter params as search, `q` not required). Same `{ items, total, limit, offset }` shape as search, without `score`. |
| GET | `/api/<slug>/v1/product?id=...` | `GetProduct` | Single product detail. A missing id produces `404` from the controller. |
| GET | `/api/<slug>/v1/compare?ids=1,2,3` | `CompareProducts` | `Product` + `NutritionProfile` data for the comparison table. `check()` enforces 1–4 ids (mobile UI). Unknown ids are skipped; order is preserved. Response is a **flat** `CompareItem[]` (product fields + nested `nutrition`) matching `lib/api.ts`; the `{product, nutrition}` pairing lives in GraphQL only. |
| POST | `/api/<slug>/v1/feedback` | `FeedbackInput` | Feedback / product suggestion. Body: `{ message, product_name? }`. Answers `202` (async JSONL sink). |

> **Compare is client-side:** the comparison list lives **entirely** in `localStorage` inside the Svelte islands — the public catalog has no login, so there is no server-side identity to attach state to. The backend only provides `GET /v1/compare?ids=` to fetch table data; there are no add/remove endpoints.

> **List vs detail shape.** List responses (search, products) return summary
> fields + `nutrition` (kept for dry-matter display); `description`,
> `ingredients`, `highlights` and `warnings` are omitted because no list UI
> renders them. The full shape is only on `GET /v1/product`, GraphQL
> `product(id)` and `compare`. Adding detail fields to lists later is additive.
>
> **No path parameters.** Identifiers travel in the query string (`?id=`, `?ids=`) rather than the path. This keeps every REST route a static path, which is what the dispatcher's route table supports.

### 4.2 GraphQL — data surface (read-only, minimal)

```graphql
type NutritionProfile {
  protein: Float
  fat: Float
  fiber: Float
  moisture: Float
  calcium: Float
  phosphorus: Float
  carb: Float
}

type ComparisonItem {
  product: Product!
  nutrition: NutritionProfile!
}

type Comparison {
  items: [ComparisonItem!]!
  updatedAt: String!
}

type NavigationItem {
  label: String!
  url: String!
}

type SiteInfo {
  copyright: String!
  announcement: String!
}

type Query {
  products(limit: Int = 20, offset: Int = 0, filter: ProductFilterInput): ProductConnection!
  product(id: ID!): Product
  filters: [FilterCategory!]!
  navigation: [NavigationItem!]!
  siteInfo: SiteInfo!
  # Only add when an SSR route actually needs it:
  search(query: String!, first: Int!, filter: ProductFilterInput): SearchResult
  comparison(ids: [ID!]!): Comparison
}

# When the `reco` crate exists (planned):
extend type Product {
  similar(first: Int!): [Neighbor!]!      # SSR internal links for SEO
}
extend type Query {
  recommendations(species: String!, need: String, lifeStage: String, first: Int!): [Ranked!]!
}
```

- `ProductConnection` is `{ items, total, limit, offset }` (same shape as REST lists). `total` counts matches before pagination. (Cursor `first/after` is not used yet — no consumer needs it.)
- `Product` detail fields (`ingredients: String`, `highlights: [String!]!`, `warnings: [String!]!`) resolve only on `product(id:)`; list projections omit them (see §4.1). Sheet columns: `docs/08 §3.1`.
- GraphQL fields are **camelCase** (`imageUrl`, `proteinPct`, `carbPct`, `healthNeeds`, …) while the Rust model is snake_case: every object type must declare `#[Object(rename_fields = "camelCase")]` (and the filter input the same for its fields). A regression test asserts `product { imageUrl proteinPct carbPct }` resolves — forgetting the rename silently returns `null` to SSR.
- `search`/`comparison` are **not** mounted in dot-3 (REST serves the islands; no SSR route needs them yet).

- **No `Mutation`** in GraphQL. `submitFeedback` and comparison use REST.
- `search`/`comparison` in GraphQL are optional: enable them when `/search` needs SSR results for SEO or when server-side rendering needs matching data. The default is to keep the schema minimal.
- Every resolver reads the **in-RAM Snapshot**; use `async-graphql` + **DataLoader** from the start to keep the boundary clear and ease a later move to a database.

### 4.2b GraphQL — render surface (screen trees)

The same endpoint also serves **UI composition** (`docs/10-render-graphql.md`):

```graphql
scalar JSON

type Section {
  id: ID!
  screenId: ID!
  component: String!
  hydration: String!
  props: JSON!
  slots: [Slot!]!
}

type Slot { name: String!, sections: [Section!]! }

type Screen {
  id: ID!
  route: String!
  title: String!
  version: Int!
  tokens: JSON!
  sections: [Section!]!
}

input ScreenParams { q: String, type: [String!], life_stage: [String!], health_need: [String!], species: [String!], brand: [String!], price_min: Float, price_max: Float, limit: Int, offset: Int }

extend type Query {
  screen(id: ID!, params: ScreenParams): Screen
  screenByPath(path: String!, params: ScreenParams): Screen
  section(screenId: ID!, sectionId: ID!): Section
  screens: [Screen!]!
}
```

- `props` is **fully resolved** `{ content, style, layout }` (bindings applied, tokens merged, image URLs absolute — `docs/10 §5`–`§6`). The client only spreads props; it never fetches data per component.
- Every section carries `screenId` + `component` (registry key). The client registry is an allowlist; unknown keys are dropped at render and rejected at export (`docs/10 §3`).
- Unknown screen → `null`; tenant without `ui` → `null` / `[]`. Never a 500 for composition.
- Public build machines (Zalo/Telegram) consume `screen`/`screens` with edge Bearer/`abt_` auth; tokens are never embedded in shipped apps (`docs/10 §10`, RG3 in `plans/dot-3b-render-graphql.md`).

## 5. Data, Snapshots & operations

- **`data` (crate/service):** loads data from Sheets, normalizes it, builds the **in-RAM Snapshot**, **persists it** (Postgres search store + `snapshot.json` fallback) for warm starts, and refreshes periodically. Exposes `X-Data-Version`/timestamp. The full pipeline (Sheet contract, validation, all-or-nothing, warm start, refresh) is `docs/08-data-pipeline.md`; the search index + storage design is `docs/09-search-architecture.md`.
- **`search` (library):** pure BM25/trie/range algorithms over a `Document` — no DB, no `async`, no tenant knowledge (`docs/09 §4`). `data` owns persistence via its store; controllers only read `runtime.snapshot()`.
- **No `moka`** or in-process HTTP cache; nginx owns caching.
- **`GET /healthz` (liveness):** registered by the dispatcher and also served by the internal nginx listener; it does not read tenant data.
- **`GET /api/<slug>/v1/health` (readiness):** returns status, `X-Data-Version`, and the last refresh time. Implemented as a `TenantHealth` route; while a tenant has no bundle it returns `503` with `Retry-After`. There is no bare `GET /health`.

## 6. Versioning & error handling

- **REST:** explicit `/v1`. Breaking changes → `/v2`.
- **GraphQL:** no path versioning; use `@deprecated` (the endpoint is internal, so Astro and the API deploy together). Render screens additionally carry `ui.version` in every response (`Screen.version`, `docs/10 §9`); breaking a screen's shape means bumping `ui.version` and keeping the old screen id until clients migrate.
- **REST errors:** standard HTTP status + body `{ "error": string }`.
- **GraphQL errors:** the standard `errors` array in the JSON response (HTTP 200).

REST statuses come from `ApiError`:

| Status | Source |
|--------|--------|
| `400` | Unknown input name, malformed JSON, input-type mismatch |
| `401` | Missing/invalid admin credentials (constructed directly by the auth gate) |
| `403` | No branch matched |
| `404` | Unknown product / unknown tenant id |
| `422` | `Input::check()` validation failures (`{ "error": "field: message, …" }`) |
| `500` | Serialization or controller failure |
| `202` | Feedback accepted (async sink: appended to `DATA_DIR/feedback/<slug>.jsonl`) |
| `503` | Tenant readiness or upstream unavailable (`Retry-After` on the `ApiError`) |
| `429` | nginx `limit_req` (feedback / search), before the request reaches the dispatcher |

The edge adds its own statuses before a request reaches the dispatcher: `302` for unauthenticated staff UI, `401` for unauthenticated staff API, `403` for a missing role, and `503` when OIDC config/IdP is unavailable. Public routes are unaffected.

## 7. Non-goals (MVP)

- ~~End-user authentication/authorization~~ — out of scope for the public catalog, but **protected pages are in scope**: hidden prefixes are enforced at the edge (login redirect / `403`) and their URLs are excluded from the sitemap and navigation. Admin/operator auth lives in `tenant` + `auth` + `token` (`02-backend-designation.md §6`).
- Rate limiting in the application. Basic nginx `limit_req` protects `POST /api/<slug>/v1/feedback` and `GET /api/<slug>/v1/search` and returns `429`.
- WebSocket / real-time.
- File upload — images live in **S3**, the filemap (`sys_filemap` → bundle `files`) maps a source path to a private S3 prefix, and browsers fetch them through `/img/<src>`. There is still no upload API.
- Server-side comparison state (comparison is fully client-side in `localStorage`; the API only serves data).

## 8. Implementation order (proposed)

0. **Compose `backend` on `library-restapi`:** per-tenant modules built from the bundle, controllers capturing `TenantRuntime`, `Configure` middleware for `X-Data-Version`, public + admin sockets.
1. **`data`:** Snapshot + refresh from Sheets + disk persistence + `GET /api/<slug>/v1/health` (with `X-Data-Version`).
2. **GraphQL (read-only) for SSR:** `products`, `product`, `filters`, `navigation`, `siteInfo` → home, category, and detail pages render and cache through nginx.
3. **REST for islands:** `/v1/search`, `/v1/filters`, `/v1/products`, `/v1/product?id=`, `/v1/compare?ids=`, `/v1/feedback`.
4. Add `search`/`comparison` to GraphQL **only when** an SSR route actually needs them.
5. **Render GraphQL (RG0–RG2, `plans/dot-3b-render-graphql.md`):** `ui` model + `validate_ui`, `screen`/`screenByPath`/`section` resolvers, frontend registry + hydration wrappers, migrate `/` then `/search`. **RG3:** public build-machine auth (`abt_` introspect). **RG4:** admin publish/rollback of `sys_ui_screen` (`plans/dot-4`).

## 9. Detailed references

- **Frontend (Astro + Svelte):** `docs/01-frontend-designation.md` — pages, components, islands, data fetching.
- **Backend (Rust + Actix):** `docs/02-backend-designation.md` — workspace crates, REST v1, internal GraphQL, snapshots.
- **Backend HTTP library:** `docs/03-library-restapi.md` — dispatcher, inputs, gates, controllers, the `typetag` registry.
- **Edge (nginx + OIDC):** `docs/04-nginx-and-oidc.md` — include order, locations, cache, staff OIDC, edge/backend auth boundary.
- **Database schema:** `docs/05-database.md` — `sys_*` tables, RBAC hierarchy, migrations, seeds.
- **Tenant bundle:** `docs/06-tenant-bundle.md` — bundle schema, prefix rules, role closure, filemap, exporter, warm start.
- **Render GraphQL:** `docs/10-render-graphql.md` — `ui` document, screen SDL, props resolution, styling policy, registry/hydration, fallback, public build surface.
