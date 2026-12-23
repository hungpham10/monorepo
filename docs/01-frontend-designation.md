# Frontend Architecture: Lazy Cat Petverse

## 1. Overview

- **Core framework:** Astro (routes, SEO, **SSR**) — every route goes through Astro SSR to return cacheable HTML.
- **Interactive features:** Svelte islands (search, filter, compare, feedback). Principle: **SSR-everywhere, but not hard full-SSR** — SSR the content/shell that needs SEO, hydrate the interactive parts on the client, and let them call REST.
- **Styling:** mobile-first, breakpoints based on the Figma 393 px frame. Tailwind CSS is proposed (or CSS modules/global CSS).
- **Project name:** `lazycat` (platform) — first site slug `petverse`, API prefix `/api/petverse/`.
- **Tenant source of truth:** Postgres `sys_*` tables. The public runtime never queries the database; both the frontend and the backend read a **bundle** exported from the DB (`docs/06-tenant-bundle.md`).
- **Dynamic render (CR):** pages whose layout is declared in the bundle `ui` document render through GraphQL `screen(id, params)` + a compile-time component registry (`sites/render/`). Full contract: `docs/10-render-graphql.md`. Pages with special routing (`product/[id]`, `blog/`, protected prefixes) keep direct imports.

Runtime architecture, nginx cache, and the overall render matrix: see `docs/architecture.md`. Edge OpenResty and OIDC for the staff area (`/staff/`, `/api/staff/`): see `docs/04-nginx-and-oidc.md`. Database schema: see `docs/05-database.md`.

## 2. Directory layout (proposed)

```text
pkgs/frontend/
├── astro.config.mjs
├── package.json
├── tailwind.config.mjs        # if Tailwind is used
├── src/
│   ├── middleware.ts          # resolve Host → site, set locals.site, rewrite public URL → `/<slug>/…` (see §2.1)
│   ├── sites/
│   │   ├── registry.ts        # siteByHost(): reads the bundle (env `BUNDLE_FILE`) — the ONLY place that knows host → site
│   │   ├── bundle.ts          # bundle types + validation (version, hosts, tenants, theme, rules)
│   │   ├── render/            # dynamic render (docs/10 §7): registry.ts (key → component), ScreenRenderer.astro, SectionRenderer.astro, Island.svelte, Island{Load,Visible,Idle,Only}.astro, fetchScreen.ts, types.ts, ui-schema.json (generated from Rust)
│   │   └── {slug}/
│   │       ├── config.ts      # PRESENTATION only: category labels (categoryLabels); slug/brand/theme live in the bundle
│   │       └── pages/         # site-specific routes — level 2 ONLY (see §2.2)
│   ├── pages/                 # Astro routes (SSR) — one folder PER TENANT + shared endpoints
│   │   ├── <slug>/            # tenant routes, rewritten from public URLs by middleware (§2.1)
│   │   │   ├── home.astro     # tenant home, served at `/`
│   │   │   └── …              # remaining tenant pages keep their public path (`/search`, `/gia-vang`, …)
│   │   ├── 404.astro          # dispatcher: `<slug>/404.astro` when present, else the default 404
│   │   ├── sitemap.xml.ts     # per-Host sitemap (shared endpoint)
│   │   └── robots.txt.ts      # shared endpoint
│   ├── components/
│   │   ├── Header.astro       # Logo + menu + CompareBadge (island)
│   │   ├── Footer.astro       # Copyright + disclaimer
│   │   ├── sites/             # site-specific components (never mixed into shared components)
│   │   ├── SearchBox.svelte
│   │   ├── FilterChips.svelte
│   │   ├── FilterCheckbox.svelte
│   │   ├── ProductCard.svelte
│   │   ├── ProductGrid.svelte
│   │   ├── CompareButton.svelte
│   │   ├── CompareBadge.svelte
│   │   ├── CompareDrawer.svelte
│   │   ├── ComparePage.svelte
│   │   ├── CategoryPage.svelte
│   │   └── FeedbackForm.svelte
│   ├── lib/
│   │   ├── api.ts             # REST client for islands: `/api/<slug>/v1/*` — **apiBase passed via props from the layout** (islands run in the browser and cannot read Astro.locals)
│   │   ├── graphql.ts         # GraphQL client for Astro SSR: `${INTERNAL_GRAPHQL_URL}/api/<slug>/graphql` (slug from locals.site, read-only)
│   │   └── mocks/             # Mock data kept separate for frontend development (before integration)
│   ├── stores/
│   │   ├── compareStore.ts    # Compare-id list — localStorage, client-side (max 4)
│   │   └── filterStore.ts     # Currently selected filter state
│   ├── styles/
│   │   ├── global.css
│   │   └── themes/            # optional static CSS overrides per site (petverse.css, …); tokens come from the bundle
│   └── env.d.ts
```

### 2.1 Multi-site by Host — middleware sets `locals.site`

One image serves multiple sites/projects: requests arrive by **hostname**, and middleware resolves the site, sets `Astro.locals.site`, and rewrites the public URL into that tenant's route folder (`sites/routes.ts`):

```ts
// src/middleware.ts
const site = siteByHost(ctx.url.hostname);
if (!site) return new Response("Not found", { status: 404 });
ctx.locals.site = site;

// `/` → `/<slug>/home`; `/gia-vang` → `/<slug>/gia-vang`; shared routes/assets untouched.
const rewrite = isSharedPath(path) ? undefined : tenantInternalPath(path, site.slug, ctx.url.search);
const res = await next(rewrite);
```

**Why:**

- Public URLs stay flat (`/`, `/search`, `/gia-vang`) while every tenant keeps its own page folder — no shared page file decides the tenant.
- `context.rewrite()` starts **a new render pass** → middleware runs again. `next(path)` rewrites **in place** → middleware does not run again and no loop guard is needed.
- The rewritten path is what `Astro.url` reports inside a page; use **`Astro.originPathname`** for the public path (canonical, breadcrumbs). Direct `/ <slug>/…` URLs are rejected by middleware so internal paths never duplicate content.
- Append `ctx.url.search` when rewriting so the query string survives (`/search?q=` needs `q`). ⚠️ **Verify that `next(string)` preserves the query string on the Astro version in use** — the Astro docs are not explicit; test it during implementation.
- ⚠️ `next(path)` builds a new `Request` from the old one → reading `Request.body` fails. **Do not rewrite in middleware for routes that use Astro Actions or form POSTs sent directly to Astro.** The current system sends feedback via REST from an island (`POST /v1/feedback`), so it is unaffected; if Actions are adopted later, those routes must bypass the rewrite.
- ⚠️ nginx must send the correct Host: `proxy_set_header Host $host;` **and** `proxy_set_header X-Forwarded-Host $host;` in `location /` (see `docs/architecture.md §3.2`) — otherwise Astro sees `astro_ssr` as the Host and every request 404s. `X-Forwarded-Host` must be **overwritten** (`$host`), never forwarded from the client: `@astrojs/node` builds `Astro.url` from `X-Forwarded-Host`, so trusting the client header would let anyone render another tenant.
- ⚠️ **`security.allowedDomains: [{}]` is mandatory** in `astro.config.mjs` (an empty pattern matches every hostname/protocol/port). Verified with Astro 5 + `@astrojs/node` 9: the default `allowedDomains: []` makes `validateHost()` return `undefined` → `Astro.url` falls back to `http://localhost` → `siteByHost(ctx.url.hostname)` **never matches** → the whole site 404s. If the bundle contains a `localhost` entry it is even worse: **every Host renders that tenant**. Hosts cannot be listed statically because multi-tenancy is dynamic data in the bundle; trusting `{}` is safe because nginx is the only entry into Astro and rewrites `Host`/`X-Forwarded-Host`. A regression test `src/__tests__/astro-config.test.ts` guards this configuration.
- ⚠️ Dev hosts: point `petverse.local` and `findaily.local` at `127.0.0.1` in `/etc/hosts` (bundle hosts, see `sql/postgres/*-init-tenant.sql`). `localhost`/`127.0.0.1` match no tenant in live mode → 404; with mocks on (dev default) they fall back to `DEFAULT_SITE` or the first tenant in the bundle. The healthcheck **does not go through Astro** (see `docs/architecture.md §3.2`).

**`ctx.locals.site`:**

- Set `{ slug, tenantId, brand, theme, rules, files }` once in middleware; every layout/page reads it through `Astro.locals.site` (declare the `App.Locals` type in `src/env.d.ts` for autocomplete).
- `locals` lives for a single request → no cross-tenant data leakage.

**`sequence()`** allows splitting middleware into small steps: `resolveSite` → `injectTheme` → `logging`. Add a step to reject unknown hosts or to set an `X-Site` header without stuffing everything into one function.

**404 / 500:**

- Middleware runs **for 404 pages too** (when no route matches) → a 404 still knows which site it belongs to. `src/pages/404.astro` dispatches to `src/pages/<slug>/404.astro` when that file exists and falls back to a neutral default otherwise. Verified with the Node adapter in use.
- If middleware itself fails, the 500 page has **no `Astro.locals`** → the 500 page must be minimal and must not depend on `site`.

### 2.2 Directory organization for multiple sites/projects

Split by this principle: **shared routes + per-site config**, avoiding a full copy of the pages for each project.

**Structure:**

```text
src/
├── middleware.ts                # resolve host → site, set locals.site; rewrite only at level 2
├── sites/
│   ├── registry.ts              # siteByHost(): reads the bundle (env BUNDLE_FILE)
│   ├── bundle.ts                # bundle types + validation
│   ├── petverse/
│   │   ├── config.ts            # presentation: category labels (categoryLabels)
│   │   └── pages/               # site-specific routes (only when the site needs them — level 2)
│   └── other-project/
│       ├── config.ts
│       └── pages/
├── pages/                       # shared routes, rendered from Astro.locals.site
├── components/
│   └── sites/{slug}/            # site-specific components (if needed)
└── styles/
    └── themes/{slug}.css        # optional static theme overrides per site
```

**Two levels, chosen by how different the sites are:**

- **Level 1 — same app, different theme/data** (small differences): one shared `pages/` tree; each site is only `sites/{slug}/config.ts` (presentation) plus an optional `styles/themes/{slug}.css`. Layouts read `Astro.locals.site` to switch theme/nav and **need no rewrite** (§2.1). Adding a project = add a row in `sys_tenant`/`sys_host_slug`, run the bundle exporter, and restart or reload — no shared pages change.
- **Level 2 — a site with its own routes/features**: add `sites/{slug}/pages/` and have middleware rewrite with `next(path)` to `/s/{slug}/*`. Astro does not natively mount multiple page folders → register them through Astro config or rewrite from middleware to a shared page with a param. Prefer site-specific **overrides** of shared pages over scattering duplicate routes.

**Conventions:**

- **The host/tenant source of truth is Postgres** (`sys_tenant` + `sys_host_slug`), **not a file**. The backend exports it to a **bundle** (`docs/06-tenant-bundle.md`), and `sites/registry.ts` reads that bundle through env `BUNDLE_FILE` — **with `fs` at runtime (startup), NOT `import` at build time** (otherwise the config is frozen into the build); the image must copy or mount the bundle. Never hard-code hosts in pages/components; `config.ts` does **not** contain hosts/brand — only presentation.
- **The bundle is the runtime contract:** `{ version, hosts, tenants }` with `host → slug`, `brand`, `theme.tokens`, protected-prefix `rules` (already including the inherited role closure), and the `files` (filemap) entries. The loader validates the `version` and fails closed if the bundle is missing or invalid. The Go/TS/Rust shapes are identical (see `docs/06-tenant-bundle.md §2`).
- **Reserved slugs (forbidden as tenant slugs):** `admin`, `webhook`, `healthz`, `metrics`, `s` — validated by the exporter and by the bundle loader, not only by the frontend.
- **Navigation is data, not config:** the source is the `site` tab in the Sheet → GraphQL `navigation`/`siteInfo` (already present in the backend). `config.ts` does not contain menus/nav.
- **The shared category route is `/category/[slug]`** — this is the only canonical URL (`/category/meo`, `/category/cho`); there is **no** `/mèo`, `/chó` route (they existed once and were removed → avoid dead links). A site's `config.ts` only maps `slug → display label` (`categoryLabels`), never to a different URL.
- **The theme is tenant data:** `theme.tokens` in the bundle → `components/ThemeVars.astro` renders `:root{--lc-<token>: <value>}` at request time. Components use `var(--lc-*)` (Tailwind opacity modifiers such as `bg-primary/10` do not work with `var()` — use static color values or arbitrary values).
- **The slug reaches islands through props (islands run in the browser and cannot read `Astro.locals`):** the layout/page passes `apiBase` (computed from `locals.site.slug`, e.g. `/api/petverse/v1`) to every island through props — `api.ts` receives the base as a parameter; it never hard-codes it and never reads localStorage/env.
- **`graphql.ts` (server-side) takes the slug from `Astro.locals.site`** plus the base from `INTERNAL_GRAPHQL_URL` (base-only env) — it never hard-codes `/api/<slug>`, so adding a site does not require touching the client.
- Data is already split per tenant in the backend (the GraphQL slug comes from `locals.site`) → the frontend needs no fetch branch per site.
- Site-specific components live in `components/sites/{slug}/`; shared layouts/pages read `locals.site` to know which site they are rendering.

**Open questions for implementation:**

- Target route for the level-2 rewrite: a one-level dynamic `pages/s/[site]/...` (simplest) or static routes registered from `sites/{slug}/pages/` — decide during implementation; prefer the one-level dynamic option.
- Duplicate route names across sites: site-specific override of the shared page.
- ~~`security.allowedDomains` for the Astro Node adapter behind a proxy~~ → **decided** (see §2.1): `[{}]` catch-all + nginx overwrites `Host`/`X-Forwarded-Host`; unknown hosts still get a 404 from middleware.

### 2.3 Hidden/protected pages

- **Hidden by default** is a tenant rule set, not a page flag: the bundle carries a list of `rules` `{ prefix, mode, required_roles }`. Matching is by **prefix**, and the **longest prefix wins**; a tie resolves to `protected` (fail-closed). `/blog` covers `/blog`, `/blog/`, and `/blog/a`. A `public` rule can re-open a child under a protected branch.
- **Enforcement is at the edge, not in Astro.** nginx (Lua) checks the rule before proxying: unauthenticated → `302 /login?next=<path>`; authenticated but missing the role → `403`; authorized → proxy with identity headers. Astro only renders the page; it must never be the only gate.
- **Astro must not leak protected links:** `Header`/`Footer`/navigation and `graphql.ts` `navigation` omit links the viewer cannot access (`S2.3`). This is a UX rule; the real gate remains at the edge.
- **Never cache protected HTML:** the edge sets `Cache-Control: private, no-store` and bypasses `proxy_cache` for protected prefixes (`S2.2`). Astro must not set a public cache header on those routes.
- The list of protected prefixes for rendering decisions is available as `site.rules` from `locals.site`, so a layout can hide a nav item without another network call. The viewer's roles come from the `X-Edge-User-Roles` header the edge forwards on protected routes.

### 2.4 Images and filemap

- **No `image_key` and no `IMAGE_BASE_URL`.** The Sheet stores a source path; the tenant bundle carries the filemap (`files`) that maps a `src` prefix to an S3 key prefix, for example `/products/` → `petverse/catalog/`.
- Product/image URLs rendered in HTML are **same-origin** `/img/<src>`. nginx `location /img/` looks up the tenant filemap, verifies that the resolved S3 key is inside the tenant's allowed prefix, and streams the object; a missing mapping returns the tenant default image.
- Components therefore use `<img src={imageUrl(src)} />`; `lib/api.ts`/`lib/mocks` return the raw `src` (or an `/img/...` URL), never an S3 URL. This keeps buckets private and lets the mapping change without a frontend release.

## 3. Layers & data fetching

### Layer 0: Screen document (dynamic render)

For pages declared in the bundle `ui` document, the page is **thin**: it reads `Astro.url` params, calls `fetchScreen` (GraphQL `screen(id, params)` with the §11 fallback chain), and renders `<ScreenRenderer>`. The screen decides **which components, in which order, with which props and hydration**; the page decides only **which screen id and params** to request. Contract and resolution rules: `docs/10-render-graphql.md`. Pages with dedicated routing (`product/[id]`, `blog/[slug]`) do not use Layer 0.

### Layer 1: Pages (Astro SSR)
- Fetch data **server-side** through `graphql.ts` (internal GraphQL, read-only) to render HTML/SEO.
- Embed Svelte islands for interactive parts; pass initial props (if any) from the SSR data.
- Embed `X-Data-Version` in the HTML (e.g. `<meta name="x-data-version" content="...">` in the layout) to debug cache/refresh latency.

### Layer 2: Components
- `*.astro`: layouts, header/footer, static content blocks.
- `*.svelte`: interactive islands (hydrated on the client).

**Hydration guidance:**
- `client:load`: main interactive islands as soon as the page loads (`SearchBox`/filter/grid on `/search`, `ComparePage` on `/compare`, `CompareBadge/Drawer` when instant feedback is needed).
- `client:visible` or `client:idle`: secondary/less critical blocks (`FeedbackForm`, non-critical widgets).

### Layer 3: Lib & Stores
- `graphql.ts`: used **inside Astro SSR** (server) to call `POST ${INTERNAL_GRAPHQL_URL}/api/<slug>/graphql` — base from env, slug from `Astro.locals.site` (internal endpoint, not public, **read-only**). During frontend development it can point at a mock. `fetchScreen.ts` (Layer 0) is the only caller of the render surface (`screen`/`section`/`screenByPath`, `docs/10 §4`); data queries (`products`, `filters`, …) stay in `graphql.ts`.
- `api.ts`: used **inside Svelte islands** (client) to call REST `/api/<slug>/v1/*` — **`apiBase` is passed through props from the layout** (islands run in the browser and cannot read `Astro.locals`).
- `compareStore.ts`: manages the compare-id list **client-side**; the source of truth is `localStorage` (max 4), synchronized across `CompareButton`/`CompareBadge`/`CompareDrawer`/`ComparePage`. The public site has no login, so there is no server-side identity to persist state against.
- `filterStore.ts`: currently selected filter state (multi-select).

### Layer 4: Styling
- Mobile-first, based on the Figma 393 px frame.
- Colors, typography, and spacing are self-defined (Figma has not exported styles/components) as design tokens.

## 4. Page → render → fetch → cache matrix

| Route | SSR (HTML) | Data at SSR time | Island after hydrate | Island source | Nginx cache (HTML) | Figma |
|-------|------------|------------------|----------------------|---------------|--------------------|-------|
| `/` | Full content | GraphQL: `products`, `filters`, `navigation`, `siteInfo` | Light interaction (CTA/feedback if any), compare button/store | `localStorage`, REST when needed | Yes (TTL ~60s) | ✅ Home |
| `/category/[slug]` (cat/dog via the site's URL map) | Full category content | GraphQL: `products` (filter), `filters`, `navigation`, `siteInfo` | Interactive filter/cards if any | REST when needed | Yes (~60s) | ❌ |
| `/product/[id]` | Full detail content (SEO) | GraphQL: `product`, `navigation`, `siteInfo` | Light compare/feedback | `localStorage`, REST | Yes (may use a longer TTL, a few minutes) | ❌ |
| `/search?q=` | **Shell + first-page results** for `q` (SEO/bot) | GraphQL `search` when `q` is present (if enabled), or render the shell | `SearchBox`, filters, grid refetch as the user interacts | REST `GET /v1/search` | **Bypass** | ✅ Search, Search - Filter |
| `/compare` | **Static shell only**: title, instructions, skeleton, SEO text ("Compare cat/dog food nutrition…") | `navigation`, `siteInfo` (layout); **no** fetch by `ids` | `ComparePage` reads ids from `localStorage` → fetch | REST `GET /v1/compare?ids=` | Static shell (short cache) or bypass | ❌ |
| `/feedback` | Page + form | `navigation`, `siteInfo` | `FeedbackForm` submit | REST `POST /v1/feedback` | Yes (~60s) | ❌ |
| `/kiến-thức`, `/lazy-cat` | Page content | GraphQL/content source | Per page | — | Yes | ❌ |
| `/blog/[slug]` | Article content (SEO) | Markdown/MDX (+ GraphQL if needed) | Per article | — | Yes | ❌ |

> Note: the GraphQL endpoint is **internal** (Astro SSR calls it server-side, **read-only**). Islands **do not** call GraphQL directly; they use only REST `/v1/*` (compare only fetches data).
>
> **Screen-driven rows:** `/`, `/search` (and later `/feedback`) migrate to Layer 0: their `Data at SSR time` becomes `screen(id, params)` returning the resolved `{ content, style, layout }` per section (`docs/10 §4`); the island-after-hydrate behaviour is unchanged because resolved props are passed as island props. Rows marked ❌ keep direct imports until a screen document exists for them.
>
> Protected prefixes (§2.3) bypass the HTML cache and must not be served from a shared entry.

## 5. Filter flow per the Figma design

Figma file `figma_8h6oYge9OqXEed6FULlBUm.json` (canvas `Lazy cat web app`) contains the filter screens:

### 5.1 Structure of the `Filter and product` block

```text
Filter and product (345×1143 / 345×785 / 345×1215)
├── default
│   ├── field (259×40)              → search input / price input
│   └── Outline (80×40)             → apply-filter button (ON_CLICK, action null)
│       └── Icon and text (50×24)
├── Chip and button (345×56)        → ONLY on the "Search - Filter" screen
│   └── Chip and button (345×24)
│       └── Chip (224×24)           → filter chip: food type, age, health need, price
└── Number and product (345×1087 / 345×729)
    └── Product (345×1058 / 345×700)
        ├── 1 / Content and image (164×342)  → product card: image + name
        │   └── Text (132×141)
        │   └── Outline (106×21)             → card action button (action null)
        ├── 2 / ... (repeated)
        └── 3 / ... (repeated)
```

### 5.2 Filter components

| Component | Size | Meaning |
|-----------|------|---------|
| `Checkbox` | 252×87 / 252×120 / 252×219 / 252×582 | Filter by type, age, health need, price (multi-select) |
| `size-keeper` | 16×16 | Checkbox tick box |
| `Chip` | 224×24 | Quick filter chip (only on `Search - Filter`) |

### 5.3 Interactions (IMPORTANT)

- **122 `ON_CLICK` triggers** in the Figma file, **100% with null/MISSING actions** → navigation/interaction flows are defined in code.
- Proposed conventions:
  - Click a `Checkbox` → toggle the filter in `filterStore` (multi-select)
  - Click `Outline (80×40)` → apply filters, call REST `/v1/search` or `/v1/products`, update the grid
  - Click a `Chip` → toggle/select a quick filter
  - Click `Outline (106×21)` on a product card → **"Add to compare"** (`compareStore.add`)

## 6. Product comparison flow (NO FIGMA YET)

Compare is **client-side** (`localStorage`); the backend only provides lookup data.

### 6.1 Entry point

The `Outline (106×21)` button on `ProductCard` → `CompareButton` calls `compareStore.add(productId)` (max 4) and writes to `localStorage` (through compareStore).

### 6.2 Navigation flow (mobile 393 px)

```text
ProductCard
  └── Click "Compare"
        └── compareStore.add(productId) [max 4, writes localStorage]
              └── Toast: "Added to compare (2/4)"
                    └── CompareBadge (Header/island) updates the count
                          └── Click CompareBadge → CompareDrawer (bottom sheet)
                                ├── Selected list (from the store, fetch GET /v1/compare?ids= to show name/image)
                                ├── "View detailed comparison" → /compare
                                └── "Clear all" → compareStore.clear() (clears localStorage)
```

### 6.3 The `/compare` page

- **SSR:** renders only the **static shell** (title, description/instructions, skeleton/empty table, SEO text). It does not read client `ids` at SSR time.
- **Island `ComparePage` (`client:load`):** reads the id list from `compareStore` → calls `GET ${apiBase}/compare?ids=...` (`apiBase` from props) → renders the nutrition table; allows removing an item (update the store → `localStorage`, refetch `GET /v1/compare?ids=` in place).

Comparison table (columns per product, horizontal scroll/stacked on mobile): image, name, price, type, age, health need, protein/fat/fiber/moisture (when available), remove button, (optional) CTA.

### 6.4 Related components

```text
pkgs/frontend/src/components/
├── CompareButton.svelte    # "Compare" button on ProductCard
├── CompareBadge.svelte     # count badge (Header)
├── CompareDrawer.svelte    # quick-summary bottom sheet
└── ComparePage.svelte      # full comparison table (fetch GET /v1/compare?ids=)
```

## 7. State management

- **Svelte stores (inside islands):** search/filter UI state, feedback form state, compare list.
- **`compareStore`:** client-side on `localStorage` (source of truth), capped at 4; synchronized across `CompareButton`, `CompareBadge`, `CompareDrawer`, `ComparePage`. The backend only fetches data through `GET /v1/compare?ids=`.
- **`filterStore`:** multi-select filter state.
- Astro SSR pages keep no global server state between requests; each request fetches the data it needs.

## 8. Environment variables

```env
# Leave EMPTY or relative — islands call the API same-origin through /api/<slug>/v1/
# (inlining the origin at build time would hard-code one site)
# PUBLIC_API_BASE_URL=

# Mandatory from now on — base-only (NO slug; the slug comes from locals.site at request time);
# the single point to change when the backend is split into a separate BFF.
# GraphQL goes through nginx (same public :80 port); nginx only allows it when remote_addr
# is in INTERNAL_GRAPHQL_ALLOW_CIDRS (a nginx env var, not FE). Loopback SSR needs no token;
# the public build-machine surface shares this path with Bearer/abt_ auth at the edge (docs/04 §5, docs/10 §10).
INTERNAL_GRAPHQL_URL=http://127.0.0.1:80

# Path to the tenant bundle (the host/tenant source of truth for registry.ts).
# The bundle is produced by the backend exporter from sys_tenant/sys_host_slug.
BUNDLE_FILE=./bundle.json

# Dev only — production leaves it unset (fail-closed): default site for localhost/127.0.0.1
# DEFAULT_SITE=petverse  # 404 for hosts outside the bundle (mocks on only)

# Public (Vite substitutes at BUILD time): 'true' (default in dev) = use mocks;
# 'false' = the bundle calls the real API (the mock branch is dead-code-eliminated). Image
# builds must set 'false' — the Earthfile +frontend already has ARG PUBLIC_USE_MOCK=false.
# Also governs the render source (docs/10 §13): mock != 'false' → screens resolve
# from bundle.json + demo/snapshot.json (no backend needed); 'false' → GraphQL first.
PUBLIC_USE_MOCK=true
```

- **`BUNDLE_FILE` is read with `process.env` at runtime, NOT `import.meta.env`:** Vite replaces `import.meta.env.*` at build time, so the path would be frozen/wrong in the image. `registry.ts` uses `fs.readFileSync` — the file must exist when the process starts (`./bundle.json` while developing in `pkgs/frontend/`, `/var/lib/lazycat/bundle.json` in the image).
- **Bundle validation:** check the `version`, reject unknown hosts, reject duplicate hosts, and normalize hosts (lowercase, strip the port, strip a trailing dot). An invalid/missing bundle fails startup (fail-closed) rather than silently serving the wrong tenant.
- **`apiBase` per tenant:** the page computes `const apiBase = site ? '/api/' + site.slug + '/v1' : ''`, renders it into `<meta name="lc-api-base">`, and passes the `apiBase` prop to every island. In live mode, `api.ts` **fails closed** when the base is missing (throws instead of calling `/v1/...` without a tenant).

## 8.1 SEO by host (the main reason for SSR — each site gets its own set)

- **`robots.txt` + `sitemap.xml` are generated per site** (an Astro SSR endpoint reading `locals.site`): the sitemap contains only that site's URLs. Sitemap entries merge three sources: Astro static routes + Snapshot URLs (products/categories) + explicit `sys_sitemap` overrides. URLs under a protected prefix (§2.3) are **excluded** from the sitemap; enforcement is still at the edge, since removing a URL from the sitemap does not make it inaccessible.
- **Canonical URL** per site: `<link rel="canonical" href="https://{host}{path}">` — the host comes from the bundle, never hard-coded. **Always build absolute URLs with `https://` + the host from the bundle — do NOT use `Astro.url.origin`** (nginx listens on `:80` behind Cloudflare, so Astro sees scheme `http` and the sitemap/canonical would be wrong as `http://`).
- **Redirect `www` ↔ apex:** normalize one direction in Astro middleware (e.g. `www.petverse.vn` → `petverse.vn`, or the reverse — decided per site, recorded in the DB/bundle). `www` is a redirect alias, not a separate tenant row.
- **Hreflang** is added only when the same content exists in multiple languages across sites (not a current goal).

## 9. Commands (inside `pkgs/frontend/`)

- `npm install`
- `npm run dev` — Astro dev server
- `npm run build` — build (SSR)
- `npm run preview` — inspect the build output

## 10. Figma design reference

- File key: `8h6oYge9OqXEed6FULlBUm`
- Canvas: `Lazy cat web app` (Home 393 px), `Lazy cat design system` (logo, filter)
- **122 `ON_CLICK` buttons have `actions: null`** → navigation/interaction flows are defined in code.
- No exported styles/components → design tokens are self-defined.
- The pages `/category/[slug]`, `/kiến-thức`, `/lazy-cat`, `/product/[id]`, `/feedback`, `/blog/[slug]`, `/compare` **have no Figma design yet** → a design must be added before implementation.

## 11. Dynamic render (GraphQL screen + registry)

Full contract: `docs/10-render-graphql.md`. Summary for implementers:

- **Pages stay thin.** A screen-driven page reads params from `Astro.url`, calls `fetchScreen(Astro, screenId, params)`, renders `<ScreenRenderer screen={...} />`. It never imports the sections it renders.
- **Registry is the allowlist.** `component` values in the bundle are keys, never paths. `sites/render/registry.ts` maps each key to a statically imported Svelte/Astro component with a default hydration. Unknown keys are dropped with one log line; export already rejects them (`docs/10 §3`).
- **Hydration via 4 static wrappers.** Astro cannot put `client:*` on a dynamic component, so `IslandLoad.astro`, `IslandVisible.astro`, `IslandIdle.astro` and `IslandOnly.astro` each render the single `Island.svelte` dispatcher with a fixed directive. `SectionRenderer` picks the wrapper from `section.hydration`; `none` renders directly.
- **Props are final.** GraphQL returns `{ content, style, layout }` fully resolved (`docs/10 §5`); the renderer only spreads `{ ...content, ...style }`. Repeated items (`ProductGrid` → `ProductCard`) are rendered inside the owning component, never as per-item sections.
- **Fallback chain** (`docs/10 §8`): GraphQL `screen` → `bundle.ui.screens[id]` → the page's current static markup. A section-level failure drops only that section.
- **No-backend dev mode** (`docs/10 §13`): with `PUBLIC_USE_MOCK != 'false'`, `fetchScreen` resolves the screen from `bundle.json` + `demo/snapshot.json` (`resolveBundle.ts`, dev-only); `npm run bundle:check` validates the hand-written bundle + `ui` + registry keys without Rust or a backend. Editing `bundle.json` needs no restart (5 s cache TTL).
- **Catch-all route is not used** for routes with dedicated semantics (`product/[id]`, `blog/`). Add `pages/[...screen].astro` only for purely presentational screens, if ever needed.
