# Render GraphQL: Lazy Cat Petverse

## 1. Purpose & non-goals

GraphQL also serves **UI composition**: for a given screen and request
parameters, the backend returns a resolved render tree that tells every
consumer (Astro SSR, a future mobile client, Zalo/Telegram mini-app builds)
**which screen** is being rendered, **which component** each section is, and
**the fully resolved props** for that component — content, style and layout.

```text
Postgres (sys_ui_screen) ──exporter──▶ bundle.tenants[<slug>].ui
                                          │
                        GraphQL screen(id, params) ──resolver──▶ { screen, sections[] }
                                          │
              Astro SSR / mini app ──────▶ registry[key] ──▶ component with props
```

Source of truth for "which sections exist, in which order, with which
component and default props" is the **UI document in the bundle**
(`docs/06-tenant-bundle.md §2.4`), itself exported from Postgres
(`docs/05-database.md §3.15`). GraphQL is the **composition/read API** over
that document plus the catalog Snapshot; it is not the storage.

**Non-goals.**

- GraphQL never returns HTML, CSS source, or executable code. It returns
  `component key + props + slots` only.
- The bundle never contains a module path, class name, or file name. A
  `component` value is an allowlisted key resolved by a compile-time registry
  in the client (see §3). Anything else is rejected at export time.
- Raw CSS strings are not a styling mechanism (see §6). Styling is tokens,
  size and variant only.
- GraphQL does not replace the file-based Astro routes. Pages with their own
  routing rules (`product/[id]`, `blog/[slug]`, protected prefixes) keep
  direct imports; the render tree only replaces the layout part they share.

## 2. UI document (`ui`)

`Tenant.ui` is optional. A bundle without `ui` stays valid; `screen` queries
then return `null` / empty lists and the frontend falls back to static pages
(§8). The shape is defined in the Rust model crate `bundle` (`src/ui.rs`) and
mirrored in `pkgs/frontend/src/sites/bundle.ts`; a JSON Schema is generated
into `pkgs/frontend/src/sites/render/ui-schema.json`.

```rust
pub struct UiDoc {
    pub version: u32,
    pub screens: BTreeMap<String, Screen>,
}

pub struct Screen {
    pub id: String,                       // == key in `screens`
    pub route: String,                    // "/search"
    pub title: String,
    pub data: Vec<DataSource>,            // named sources the resolver must load
    pub tokens: BTreeMap<String, String>, // screen-level --lc-* overrides
    pub sections: Vec<Section>,
}

pub struct Section {
    pub id: String,                       // unique within the screen
    pub component: String,                // registry key, e.g. "ProductGrid"
    pub hydration: Hydration,             // none | visible | idle | load
    pub props: SectionProps,              // defaults (content/style/layout)
    pub bindings: BTreeMap<String, Binding>, // server-internal, never serialized
    pub slots: BTreeMap<String, Vec<Section>>, // named slots, nesting depth <= 2
}

pub struct SectionProps {
    pub content: serde_json::Value,       // text, images, numbers (validated)
    pub style: Style,                     // variant, size, radius, tokens
    pub layout: serde_json::Value,        // columns/gap, component-specific
}

pub struct Style {
    pub variant: Option<String>,
    pub width: Option<u32>, pub height: Option<u32>, pub radius: Option<u32>,
    pub tokens: BTreeMap<String, String>,
}
```

`DataSource` is a closed set — `products`, `filters`, `navigation`,
`siteInfo` — mapping to the existing data GraphQL fields
(`docs/architecture.md §4.2`). `Binding` is `{ source: DataSource, path:
Option<String> }`: which named source fills which `content` key.
**Bindings exist only in the UI document.** The GraphQL response (§4)
contains the resolved `props`; bindings are resolver input, never wire data.

Example (`ui.home` in the demo bundle):

```json
{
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
            "content": {
              "placeholder": "Tìm thức ăn cho mèo...",
              "submit_to": "/search",
              "suggestions": []
            },
            "style": { "variant": "default", "tokens": {} },
            "layout": {}
          },
          "bindings": {}
        },
        {
          "id": "chips",
          "component": "FilterChips",
          "hydration": "load",
          "props": {
            "content": { "items": [{ "label": "Ngừa sỏi thận", "value": "kidney", "image_url": "/img/products/chip-kidney.svg", "bg": "#E7E9FF", "query": "health_need=kidney" }], "selected": [] },
            "style": { "variant": "default", "tokens": {} },
            "layout": {}
          },
          "bindings": {}
        },
        {
          "id": "feedback",
          "component": "FeedbackForm",
          "hydration": "visible",
          "props": {
            "content": {
              "heading": "Góp ý cho Petverse",
              "subtitle": "Tên sản phẩm nào bạn cần tìm mà chưa có?",
              "placeholder": "Nhập góp ý, tên sản phẩm bạn cần...",
              "cta": "Gửi góp ý"
            },
            "style": { "variant": "default", "tokens": {} },
            "layout": {}
          },
          "bindings": {}
        }
      ],
      "slots": {}
    }
  }
}
```

Structural rules (enforced at export by `validate_ui`, see
`docs/06-tenant-bundle.md §11`):

- `screens` is non-empty when `ui` is present; map key == `screen.id`;
  `route` starts with `/`.
- Section nesting depth is at most 2: `Screen.sections` → slot → slot.
  A third level is rejected.
- Every `component` must exist in the server registry (§3) with matching
  `content`/`layout` structs and allowed slots/tokens.
- Every `bindings` source must be listed in `screen.data`; every binding key
  must be a valid `content` field of that component.
- `hydration` is one of `none`, `visible`, `idle`, `load`.
- All style tokens match §6.

## 3. Component registry (compile-time allowlist)

Two mirrors of the same allowlist exist and must agree (drift is a CI failure):

| Side | Location | Contains |
|---|---|---|
| Rust (`bundle` crate) | `crates/models/bundle/src/ui/registry.rs` | `ComponentSpec { key, content/layout validators, allowed slots, allowed tokens }` used by `validate_ui` and by JSON-Schema generation |
| TypeScript (Astro) | `pkgs/frontend/src/sites/render/registry.ts` | `key → { Component, hydration }` with real Svelte/Astro imports |

Rules:

- A `component` value that is not a registry key is rejected at export time
  and dropped (with one log line) at render time. The client never builds an
  import path from bundle data — no `import(`.../${key}.svelte`)` at runtime.
- Adding a component means code in **both** registries, props structs, and a
  `docs/10` example. There is no data-only way to introduce a new component.
- Repeated items are **not** sections. `ProductGrid` receives `items` as
  content data and renders `ProductCard` internally; the UI document never
  enumerates per-item components (§5).

Registered components:

| Key | Role | Default hydration |
|---|---|---|
| `SearchHero` | Svelte island: search input, submit → `submit_to` | `load` |
| `FilterChips` | Svelte island: facet chips | `load` |
| `FeedbackForm` | Svelte island: single-field feedback | `visible` |
| `Header` | Astro static chrome | `none` |
| `Footer` | Astro static chrome | `none` |
| `ProductGrid` | Svelte island: card grid over bound items | `visible` |
| `FilterPanel` | Svelte island: filter sheet | `load` |
| `CompareBar` | Svelte island: compare tray | `idle` |
| `EmptyState` | Static: no-results block | `none` |

## 4. GraphQL schema (render surface)

The render surface lives on the **same endpoint** as the data GraphQL
(`POST /api/<slug>/v1/graphql`, see `docs/architecture.md §4.2`). Both surfaces
are query-only; there is no `Mutation`. All object types use
`#[Object(rename_fields = "camelCase")]`.

> **Versioning.** The endpoint is path-versioned like every tenant API
> (`/api/<scope>/<version>/<feature>`, `docs/architecture.md §4`). Within one
> version the schema evolves **additively only**: new fields/types are fine;
> renames, removals and type changes require `@deprecated` migration or a new
> API version. (Unversioned `/api/<slug>/graphql` answered `308` to `v1` for
> one release after the 2026-12-13 cut-over, then removed.)

```graphql
scalar JSON

type Slot {
  name: String!
  sections: [Section!]!
}

type Section {
  id: ID!            # unique within the screen, e.g. "home/search"
  screenId: ID!      # the screen this section belongs to, e.g. "home"
  component: String! # registry key, e.g. "SearchHero"
  hydration: String! # none | visible | idle | load
  props: JSON!       # { content, style, layout } — fully resolved
  slots: [Slot!]!
}

type Screen {
  id: ID!
  route: String!
  title: String!
  version: Int!      # ui.version at resolution time
  tokens: JSON!      # screen-level --lc-* overrides ({} when absent)
  sections: [Section!]!
}

input ScreenParams {
  q: String
  type: [String!]
  life_stage: [String!]
  health_need: [String!]
  species: [String!]
  brand: [String!]
  price_min: Float
  price_max: Float
  limit: Int
  offset: Int
}

> Wire names: `async-graphql` camelCases input fields by default, so
> clients send `lifeStage`/`healthNeed`/`priceMin`/`priceMax` in variables
> (`fetchScreen` converts). The SDL above shows the logical (snake_case)
> names; the same applies to every `#[Object]` field (`imageUrl`, …).

type Query {
  screen(id: ID!, params: ScreenParams): Screen
  screenByPath(path: String!, params: ScreenParams): Screen
  section(screenId: ID!, sectionId: ID!): Section
  screens: [Screen!]!
}
```

Example response for `screen(id: "home")`:

```json
{
  "data": {
    "screen": {
      "id": "home",
      "route": "/",
      "title": "Trang chủ",
      "version": 1,
      "tokens": {},
      "sections": [
        {
          "id": "home/search",
          "screenId": "home",
          "component": "SearchHero",
          "hydration": "load",
          "props": {
            "content": {
              "placeholder": "Tìm thức ăn cho mèo...",
              "submit_to": "/search",
              "suggestions": []
            },
            "style": { "variant": "default", "tokens": {} },
            "layout": {}
          },
          "slots": []
        }
      ]
    }
  }
}
```

Semantics:

- `screen(id)` / `screenByPath(path)` return `null` when no screen matches —
  never a 500. A tenant without `ui` returns `null` for `screen` and `[]`
  for `screens`.
- `section(screenId, sectionId)` resolves **one** section with the same
  rules (§5); used by clients that refresh a single island without refetching
  the whole screen.
- `props` is final: `content` has bindings applied, `style.tokens` already
  merged (§5, §6), image URLs absolute. The client spreads
  `{ ...props.content, ...props.style }` (+ layout where the component
  accepts it) and renders. No client-side data fetching, merging or styling
  decisions beyond the registry's hydration choice.
- Every section carries `screenId` and `component` so logs, analytics, admin
  preview and partial refresh can identify exactly what rendered where.

## 5. Props resolution (server-side)

Resolution happens **once, at query time**, against the in-RAM Snapshot
(`docs/08-data-pipeline.md §4.2`). The resolver never reads the DB or a Sheet
on the request path.

Order of operations for `screen(id, params)`:

1. Load the tenant's `ui` and `Snapshot` from `TenantRuntime`
   (`data` crate). If `ui` is `None`, return `null`.
2. For each name in `screen.data`, load that source from the Snapshot,
   applying `params` where the source accepts them (`products`, `filters`).
   Sources are a closed set (§2); unknown names are rejected at export.
   The `products` source accepts `params.q`: when `q` is present, it
   resolves through the Snapshot's search index (`docs/09 §8.3` — BM25,
   accent folding, prefix recall), the same semantics as
   `GET /v1/search`; without `q` it is the plain facet filter. Ordering
   and result shape follow the `q` path, so an SSR `search` screen and
   the REST island search never diverge.
3. For each section (recursively through slots): start from
   `section.props`, apply each `bindings` entry (`content[key] = source[path]`),
   then merge style tokens (below). A section whose bound source is missing
   or empty is **omitted from the response** — the client never renders
   hidden-by-default sections; an empty-state is `EmptyState` inside the
   owning component (`ProductGrid`), not a conditional in the tree.
4. Absolute-ify image URLs with the tenant filemap/image base from the
   bundle (`docs/06-tenant-bundle.md §2.2`, `docs/04-nginx-and-oidc.md §5`).
5. Serialize `{ content, style, layout }` as JSON.

Token merge order (later wins), applied per section:

```text
component default  <  tenant theme.tokens  <  screen.tokens  <  section.style.tokens
```

Validation runs at **publish/export time** (`validate_ui`); a runtime
resolution failure drops the section and logs one line instead of failing the
whole screen. Prop-shape errors cannot occur at runtime for an exported
bundle because export rejects them first.

## 6. Styling policy (tokens, size, variant only)

`props.style` is the only styling surface. Raw CSS is a non-goal (§1).

| Field | Meaning |
|---|---|
| `variant` | Named variant the component understands (`default`, `compact`, …). Unknown variants are rejected at export. |
| `width`, `height`, `radius` | Pixel numbers (e.g. `ProductCard` 164×342, radius 16). Component clamps to its design range. |
| `tokens` | CSS custom properties. Keys must match `^--(lc\|pc)-[a-z0-9-]+$`. |

Token values must match one of:

```regex
^#[0-9a-fA-F]{3}$  ^#[0-9a-fA-F]{6}$  ^#[0-9a-fA-F]{8}$
^[0-9]+(\.[0-9]+)?(px|rem|em|%)$
^var\(--[a-z0-9-]+\)$
```

Anything else (`url(...)`, `expression(...)`, semicolons, arbitrary keywords)
fails `validate_ui`. `theme.tokens` on the tenant already follow the same
rule; screen and section tokens only override them (§5). Layout (`columns`,
`gap`, …) is component-specific JSON validated against its layout struct —
never CSS text.

## 7. Client rendering

Astro cannot apply `client:*` directives to dynamically chosen components.
The solution is four **static** wrapper files, each rendering one Svelte
dispatcher island with a fixed directive:

```astro
<!-- src/sites/render/IslandLoad.astro -->
---
import Island from './Island.svelte';
---
<Island client:load name={Astro.props.name} props={Astro.props.props} />
```

`IslandVisible.astro` / `IslandIdle.astro` / `IslandOnly.astro` are identical
with `client:visible` / `client:idle` / `client:only`.
`Island.svelte` looks the key up in the TS registry and renders it:

```svelte
<script lang="ts">
  import { registry } from './registry';
  export let name: string;
  export let props: Record<string, unknown> = {};
  $: entry = registry[name];
</script>
{#if entry}
  <svelte:component this={entry.Component} {...props} />
{/if}
```

`SectionRenderer.astro` picks the wrapper from `section.hydration`
(`none` renders the Astro component directly, no island), spreads
`{ ...section.props.content, ...section.props.style }`, and drops sections
whose key is missing from the registry (log once). `ScreenRenderer.astro`
walks `slots` recursively (depth ≤ 2, same cap as export).

Hydration mapping:

| `hydration` | Astro wrapper | When |
|---|---|---|
| `none` | direct render | static `.astro` chrome (`Header`, `Footer`) |
| `visible` | `IslandVisible` (`client:visible`) | below-the-fold interactive blocks |
| `idle` | `IslandIdle` (`client:idle`) | non-critical widgets (`CompareBar`) |
| `load` | `IslandLoad` (`client:load`) | primary interactive islands |

Trade-off: one dispatcher island statically imports every registered Svelte
component, so the island bundle grows with the registry. If it becomes a
problem, code-generate one wrapper per component — the contract (§2–§4)
does not change.

## 8. Fallback chain

Availability must not depend on a single hop. Per screen request, in order:

```text
1. GraphQL screen(id, params) via INTERNAL_GRAPHQL_URL (loopback)
2. bundle.tenants[<slug>].ui.screens[id]  (props as stored, no data binding)
3. Static page (current Astro page with direct imports)
```

- Step 2 requires no network and no backend process; it is the
  degraded-mode path when the backend is down or the screen is newly added.
- Step 3 is per-page: `index.astro` / `search.astro` keep their current
  static markup as the final fallback and keep working if `ui` is absent.
- A section-level failure (unknown key, invalid props) drops only that
  section with one log line; the rest of the screen still renders.
- A whole-screen failure logs the slug, screen id and error, then continues
  to the next step — never a 500 page because of render composition.

## 9. Versioning & caching

- `Bundle.version` stays the outer monotonic version (`docs/06 §2.1`);
  `ui.version` is independent and only increments when the UI document
  changes. `Screen.version` in GraphQL responses (§4) is `ui.version` at
  resolution time.
- ETag for a screen response is `"<slug>:<screen>:<ui_version>:<data_version>"`,
  so a UI edit or a catalog refresh each bust the cache independently.
- `TenantRuntime` holds the UI document as `Option<Arc<UiDoc>>` set at bundle
  load (not in the snapshot `RwLock`): a UI change requires a bundle reload,
  not a catalog refresh.
- nginx owns HTTP caching (`docs/architecture.md §3`). Render responses are
  cacheable with the ETag above; `section` responses use the same ETag
  ingredients.

## 10. Public surface (build machines)

The same `/api/<slug>/v1/graphql` endpoint serves two callers, split at the
edge (`docs/04-nginx-and-oidc.md §5`):

| Caller | Path to GraphQL | Auth |
|---|---|---|
| Astro SSR (in-container) | Loopback through nginx | none — `graphql_gate()` allows loopback CIDRs |
| Build machine (Zalo/Telegram mini apps) | Public endpoint | Bearer: OAuth2 JWT (JWKS/HS256) **or** `abt_` base token introspected at the edge (60 s cache) |

Build flow for a mini app: obtain a token (client credentials or an
admin-issued `abt_` service token) → query `screen(id)` for every route the
app needs, plus `screens` for discovery → embed the resolved trees in the
app build → render with the app's own component registry. **Tokens are never
embedded in the shipped app.**

`buildManifest` (planned with RG3): a query returning `{ screens: [{ id,
route, version }], ui_version, generated_at }` so a builder can fetch deltas
and sign a manifest. It exposes no content data — only screen metadata —
and shares the same auth as `screen`.

## 11. Security

- **Registry is the allowlist.** Export rejects unknown `component` keys;
  the client drops unknown keys at render. Bundle data can never cause a
  module load outside the registry.
- **No raw CSS/JS in data.** Tokens are regex-checked (§6); `content` is
  data, never markup injection beyond what the component itself renders.
- **Validate at publish, not at request.** All structural and style checks
  run in `validate_ui` / exporter; the request path only resolves and drops.
- **No token in logs.** Bearer and `abt_` values are never logged; the edge
  introspection cache key is a hash of the token (`docs/04 §10`).
- **One tenant per module.** Handlers close over their own `TenantRuntime`
  (`docs/02 §3.2`); a crafted `screenId` cannot cross tenants.

## 12. Testing

| Layer | Test |
|---|---|
| Rust `bundle` | `validate_ui`: depth > 2, unknown component, bad props shape, binding to undeclared source, illegal token → all errors collected; bundle without `ui` still validates |
| Rust `graphql` | `screen(id:"home")` returns 3 sections with `screenId`/`component`; unknown screen → `null`; token merge order; section hiding on empty source |
| TS schema | `ui-schema.json` regenerated from Rust matches the committed file (CI diff) |
| TS registry | every `component` key in the demo bundle exists in `registry.ts` (CI failure otherwise) |
| TS renderer | snapshot: section order, slot nesting, hydration wrapper choice; GraphQL down → bundle fallback; bundle without `ui` → static page |
| TS bundle resolver (dev) | `home` resolves from `bundle.json` alone; `search` applies `params` via `filterDemoProducts`; unknown component key and bad token are reported by `validateUi` / `bundle:check` |

## 13. Developing without a backend (bundle-only)

The frontend must be authorable and runnable **before the backend exists**.
Hand-write `bundle.json` (dev fixture at `pkgs/frontend/bundle.json`, read
via `BUNDLE_FILE`) with `tenants[<slug>].ui`, and let the renderer resolve
screens locally. No new env switch is introduced: the existing
`PUBLIC_USE_MOCK` governs the render source too (`docs/01 §8`).

```text
PUBLIC_USE_MOCK != 'false'  →  resolveScreenFromBundle(slug, id, params)
                                 ├─ ui doc from bundle.json + BundleCache reload
                                 ├─ bindings ← demo/snapshot.json (DEMO_SNAPSHOT)
                                 └─ token merge (§5) + absolute image URLs

PUBLIC_USE_MOCK == 'false'  →  GraphQL screen(...) (1.5 s timeout)
                                 └─ error → bundle.ui → static page (§8)
```

**Mechanics.**

- `resolveScreenFromBundle` (`sites/render/resolveBundle.ts`, dev-only)
  mirrors §5: load sources (`products`/`filters`/`navigation`/`siteInfo`)
  from the demo snapshot, apply `params` (`products` reuses
  `filterDemoProducts` from `lib/api.ts` — one filter implementation, no
  drift), apply `bindings` into `content`, merge tokens
  `theme < screen < section`, drop sections with missing data (one log line).
  It returns the **same `Screen` shape** as GraphQL (§4), so
  `ScreenRenderer`/`SectionRenderer` never branch on source.
- `fetchScreen` (§8 step 1) dynamic-imports `demoSnapshot.server` inside the
  mock branch only (SSR-only; never pulled into the client bundle), the
  same pattern `lib/graphql.ts` already uses. In live mode the call carries
  a 1.5 s `AbortSignal.timeout` so a missing backend falls back to the
  bundle instead of hanging the page.
- `validateUi` (`sites/render/validateUi.ts`, hand-written, no new
  dependency) enforces the §2/§6 rules against the TS registry: key == `id`,
  `route` prefix, depth ≤ 2, `component` ∈ registry, token regex, bindings
  ⊆ `screen.data`. It is the dev-time twin of Rust `validate_ui` — same
  rules, same error style (collect all, field + message).
- `npm run bundle:check` (`scripts/check-bundle.mjs`) runs
  `parseBundle` + `validateUi` + registry-key coverage over a bundle file
  and exits non-zero with the collected errors. The authoring loop needs no
  Rust and no backend:

```bash
cd pkgs/frontend
# 1. edit bundle.json (ui.home / ui.search)
npm run bundle:check     # schema/registry errors immediately
npm run dev              # refresh shows changes (BundleCache, 5 s TTL, no restart)
npm test                 # registry coverage + resolver golden + fallback
```

**Limits.**

- Bundle mode is **dev-only**. The production image builds with
  `PUBLIC_USE_MOCK=false` (Earthfile `+frontend`), so Vite
  dead-code-eliminates `resolveBundle`/`demoSnapshot` from the shipped
  bundle. Acceptance: after a production build, those symbols are absent.
- Bundle mode does not replace backend tests: RG1 must prove Rust resolves
  the same shape. Drift is caught by a shared fixture —
  `bundle.json` + `demo/snapshot.json` feed both the TS resolver test and
  the Rust `graphql` test, asserting the same resolved `Screen` for `home`
  (no bindings) and `search` (with `products`).
- `ui.search` is only added once `ProductGrid`/`FilterPanel` exist in
  **both** registries (RG0 Rust, RG2 TS); adding it earlier makes
  `validate_ui` reject the demo bundle.
