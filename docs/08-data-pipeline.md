# Data pipeline: Sheet → Snapshot → API

## 1. Purpose

The public catalog is **data from Google Sheets**, loaded into an **in-RAM Snapshot** per tenant.
Requests never query the DB or the Sheet; the `data` crate owns refresh, persistence for warm
starts, and the per-tenant runtime handle. Rate of change is the Sheet editor's pace, not a
request pattern.

```text
Google Sheet (or CSV) ──normalize+validate──▶ Snapshot (immutable, Arc)
                                                  │  ├── persisted: Postgres store + snapshot.json (warm start)
                                                  │  ├── REST /v1/*       (islands)
                                                  │  └── GraphQL /graphql (Astro SSR)
webhook POST /api/webhook/<slug> ──HMAC──▶ refresh (shared mutex)
```

DECISIONS (dot-3): `sheet_id` from env `SHEET_ID_<SLUG_UPPER>` (Q1); `snapshot.json`, not
`bincode` (Q2); nutrition inline on the `products` tab, `nutrition` tab is an optional
override (Q3); GraphQL `products(limit, offset, filter)` (Q4).

Relates to: `docs/06-tenant-bundle.md §8` (warm start), `docs/architecture.md §4–5` (API surfaces).

## 2. Runtime configuration

`DataConfig::from_env()` is read once at boot.

| Env | Required | Default | Meaning |
|---|---|---|---|
| `DATA_DIR` | ✔ (fail fast) | — | Runtime directory; must be creatable and writable |
| `BUNDLE_FILE` | in practice | `/var/lib/lazycat/bundle.json` | Missing/invalid → degraded: listener up, `/healthz` 200, no tenant routes |
| `SHEET_SOURCE` | | `google` | `google` \| `csv` (dev/test/smoke) |
| `SHEET_ID_<SLUG_UPPER>` | when `SHEET_SOURCE=google` | — | e.g. `SHEET_ID_PETVERSE`; `-` in slug → `_` |
| `SHEETS_DIR` | when `SHEET_SOURCE=csv` | `$DATA_DIR/sheets/<slug>` | Holds `products.csv`, … |
| `GOOGLE_SA_JSON_PATH` | when `SHEET_SOURCE=google` | — | Service-account JSON, `spreadsheets.readonly` scope |
| `REFRESH_INTERVAL` | | `15m` | `Ns`/`Nm`/`Nh`, minimum 60 s |
| `REFRESH_SECRET_<SLUG_UPPER>` / `_NEXT` | when webhook enabled | — | HMAC secret; `_NEXT` for rotation |
| `GRAPHQL_INTROSPECTION` | | `false` | `true` in dev only |
| `RUST_LOG` | | `info` | |

**Fail fast:** unusable `DATA_DIR` → non-zero exit (operator error, do not self-heal).
**Degraded (never crash-loop):** missing/invalid bundle, missing `SHEET_ID_*`, missing SA JSON.
The image must boot before the integrator finishes wiring secrets.

### Startup sequence

```text
main()
 ├─ DataConfig::from_env()                       # fail fast: DATA_DIR
 ├─ data::load_bundle(BUNDLE_FILE)
 │    ├─ Ok(bundle)  → runtimes = runtimes_from_bundle(bundle)
 │    └─ Err(e)      → log, runtimes = []        # degraded, listener still starts
 ├─ for runtime in runtimes:
 │    ├─ warm_start(runtime)                     # DB → snapshot.json → publish Ready
 │    ├─ spawn refresh_loop(runtime, cfg)
 │    └─ configures.push(tenant_module(slug, runtime, cfg))
 └─ serve_all(listeners, state)
```

- `tenant_module` is built per bundle slug even before any snapshot loads (routes exist →
  `/health` 503 + `Retry-After: 5`; REST/GraphQL 503).
- No route exists for a slug not in the bundle (404 from the dispatcher).
- A new slug still needs a restart (route table built at boot) — see `docs/06 §8`.

## 3. Sheet contract

One Google Sheet per tenant. Tabs are fixed and lowercase: `products`, `nutrition`,
`filters`, `navigation`, `site`.

Common rules:

- Row 1 is the header. Column names are trimmed, lowercased, `snake_case`; unknown columns
  are ignored (not an error).
- Fully empty rows are skipped and do **not** count as rejected.
- Every enum is normalized through the alias tables (§3.4) before validation.
- Spreadsheet errors (`#N/A`, `#REF!`, `#VALUE!`) are a row error, recorded in the report.

### 3.1 `products` (critical)

| Column | Required | Type | Normalization | Notes |
|---|---|---|---|---|
| `id` | ✔ | string | trim | `^[a-zA-Z0-9_-]{1,64}$`, unique across the tab |
| `name` | ✔ | string | trim, collapse spaces | 1–200 chars |
| `brand` | | string | trim | |
| `product_type` | ✔ | enum | alias §3.4 | `dry\|wet\|treat` |
| `life_stage` | ✔ | enum | alias §3.4 | `kitten\|adult\|senior\|all` |
| `species` | | enum | alias §3.4, missing → `all` | `cat\|dog\|all` (D5, `docs/09 §13`) |
| `health_needs` | | list | split `,`/`;`, trim, lowercase, alias §3.4 | empty → `[]` |
| `price` | | string | keep display string as-is | numeric value parsed for `price` filter (§3.5) |
| `image_url` | | string | trim | **source path**, never an S3 URL (§3.6) |
| `description` | | string | trim | ≤ 2000 chars |
| `ingredients` | | string | trim | ≤ 2000 chars; detail tab "Thành Phần" (Figma) |
| `highlights` | | list | split `,`/`;`, trim | ≤ 5 items, mỗi item ≤ 200 chars; callout xanh tab "Nổi bật" |
| `warnings` | | list | split `,`/`;`, trim | ≤ 3 items, mỗi item ≤ 500 chars; callout cam tab "Nổi bật" |
| `protein` | | float | `,` → `.` | 0–100 |
| `fat` | | float | same | 0–100 |
| `fiber` | | float | same | 0–100 |
| `moisture` | | float | same | 0–100 |
| `calcium` | | float | same | 0–100 |
| `phosphorus` | | float | same | 0–100 |
| `carb` | | float | same, missing/blank → `0.0` at normalize | 0–100 |

Nutrition columns inline on `products` are canonical (Q3). `carb` is a
required `f64` on `catalog::NutritionProfile` (as-is value); dry-matter
percentages are computed lazily and never stored.

### 3.2 `nutrition` (optional override)

Used only when one product's nutrition must change without editing `products`.

| Column | Required | Notes |
|---|---|---|
| `product_id` | ✔ | must exist in `products` |
| `protein`, `fat`, `fiber`, `moisture`, `calcium`, `phosphorus`, `carb` | | float 0–100 |

- Duplicate `product_id` → error (no "last wins").
- Override replaces the whole profile of that product (no per-field merge).

### 3.3 `filters`, `navigation`, `site` (optional)

`filters`: `category` (`product_type|life_stage|species|health_need|price|brand`), `title?`,
`label`, `value`, `image_url?`, `sort?`. Rows of one category merge into one group in sheet
order; `product_type`/`life_stage` values must be in the enum.

`navigation`: `label` (1–50), `url` (same-origin `/…`), `sort?`.

`site` is a key/value tab (`key`, `value`). Valid keys: `copyright`, `announcement` (matches
`catalog::SiteInfo`); unknown keys are skipped with a report warning.

### 3.4 Canonical vocabulary and aliases

`product_type`: `dry` ← `hạt, khô, hạt khô, kibble`; `wet` ← `ướt, pate, súp, can`;
`treat` ← `snack, bánh thưởng, thưởng`.

`life_stage`: `kitten` ← `mèo con, con, junior`; `adult` ← `trưởng thành`;
`senior` ← `lớn tuổi, già`; `all` ← `mọi lứa, all ages`.

`species`: `cat` ← `mèo, cat`; `dog` ← `chó, dog`; `all` ← `mọi loại, tất cả,
all`; missing/blank → `all`.

`health_need` (closed list; anything else rejects the row):
`skin, digestive, urinary, kidney, hairball, dental, joint, weight, heart, immunity, appetite,
sensitive, neutered`. (`wet_treat` is a home-chip combination, not a health need.)

Detail-only fields (`description`, `ingredients`, `highlights`, `warnings`)
ride the full product shape: `GET /v1/product`, GraphQL `product(id)` and
`compare` only. List responses omit all four (`docs/09 §9.1`).

### 3.5 Validation (critical sheets)

- `id` non-empty, matches the pattern, **unique**.
- `product_type`, `life_stage` parse after aliasing.
- Nutrition: each field `0.0 ≤ x ≤ 100.0` (`carb` blank → `0.0` at normalize, so the
  field is always present); `protein + fat + fiber + carb ≤ 100 + 1.0`;
  `moisture > 100` rejects the row; missing `moisture` is **not** an error
  (it only suppresses dry-matter values, §3.6).
- `price` (when present) must parse as a number (`1.234.000`, `230.000đ/1kg`, `~ 230k`); the
  display string is kept and the parsed value drives the `price` filter.
- `image_url` (when present) must not start with `http://`/`https://`.
- Detail fields: `description`/`ingredients` ≤ 2000 chars; `highlights` ≤ 5 items
  (each ≤ 200 chars); `warnings` ≤ 3 items (each ≤ 500 chars). Over-length
  truncates the value and records a warning — the row still publishes.

### 3.6 Dry matter and images

Dry matter is computed lazily at projection time (not stored), so `catalog` needs no new
fields:

```text
dmb(x, moisture) = x / (100 - moisture) * 100     (0 ≤ moisture < 100)
```

Missing `moisture` or `moisture ≥ 100` → dry-matter value is `null`, not a rejected row.

Sheet `image_url` is a **source path** (e.g. `/products/a.webp` or the bare key
`products/a.webp`). The backend never builds S3 URLs. Frontend `imageUrl()` maps bare keys
to `/img/<key>`; nginx/Lua filemap resolution to a private S3 object is S3.1
(`docs/06 §4`, `docs/04 §11`) and is **not** implemented yet — until then, dot-3 fixtures use
public `/images/…` paths so live rendering has no S3 dependency.

### 3.7 Refresh report and all-or-nothing

Every refresh writes `DATA_DIR/<slug>/report.json` (atomic):

```json
{
  "generated_at": "2026-12-11T03:00:00Z",
  "ok": false,
  "published": false,
  "data_version": null,
  "sheets": {
    "products": { "rows": 120, "rejected": 2 },
    "nutrition": { "rows": 118, "rejected": 0 },
    "filters": { "rows": 34, "rejected": 0, "stale": false }
  },
  "errors": [
    { "sheet": "products", "row": 8, "field": "protein", "message": "out of range" }
  ]
}
```

`row` is the sheet row number (header = row 1). Cell contents are never logged.

| Sheet | Error | Behaviour |
|---|---|---|
| `products` | structural error **or** `rejected > 0` | **fail the whole refresh**, keep the previous Snapshot |
| `nutrition` | structural error **or** `rejected > 0` | **fail the whole refresh**, keep the previous Snapshot |
| `filters` / `navigation` / `site` | any error | keep the previous values, mark `stale: true` |

On the very first refresh (no Snapshot), optional-sheet errors fall back to empty defaults
and the refresh still publishes with `stale: true`.

Fixtures live in `crates/features/data/tests/fixtures/sheets/{good,bad,partial}/`; the
`partial` fixture (good `products`, broken `filters`) must publish with stale filters.

## 4. Snapshot, persistence, warm start, refresh

### 4.1 `Snapshot` (immutable)

```rust
pub struct Snapshot {
    pub data_version: String,              // "<unix_ms>-<sha8>"
    pub generated_at: DateTime<Utc>,
    pub products: Vec<Product>,            // stable order, sorted by `id`
    pub by_id: HashMap<String, usize>,     // derived, rebuilt on load
    pub filters: Vec<FilterCategory>,
    pub navigation: Vec<NavigationItem>,
    pub site_info: SiteInfo,
    pub search: search::Index,             // derived, rebuilt on load
}
```

`Snapshot` has no locks; it is swapped as one `Arc` (invariant below). `by_id` and `search`
are derived and are rebuilt on load instead of persisted. The `search` index is persisted
to Postgres by the `data` store (`docs/09-search-architecture.md §7`) and reconstructed at
boot; `snapshot.json` (§4.4) stays the offline fallback when the DB is unavailable.

### 4.2 `TenantRuntime`

```rust
pub struct TenantRuntime {
    pub slug: String,
    pub tenant_id: i64,
    pub brand: String,
    cfg: TenantDataConfig,                 // sheet id, data_dir, source
    inner: RwLock<RuntimeState>,
    refresh: tokio::sync::Mutex<()>,       // at most one refresh at a time
}

struct RuntimeState {
    snapshot: Option<Arc<Snapshot>>,
    last_refresh: Option<DateTime<Utc>>,
    last_error: Option<String>,
}
```

- `snapshot()` takes a read lock and clones the `Arc` (no data copy on the request path).
- `status()` → `Ready { data_version, last_refresh }` iff a snapshot was ever published
  (an empty catalog still counts as Ready); otherwise `NotReady`.
- `publish(snapshot)` swaps `snapshot`, bumps nothing else, sets `last_refresh = now` under
  one write lock. Readers see either the old or the new snapshot, never a mix.
- `record_error(msg)` sets `last_error` only; it never drops the snapshot.

### 4.3 `data_version`

```text
data_version = format!("{}-{}", now_millis, sha8)
sha8 = hex(sha256(canonical_json({products, filters, navigation, site_info})))[0..8]
```

`canonical_json`: sorted keys, products sorted by `id`, stable number formatting.

- **If `sha8` is unchanged, keep the previous `data_version`** (only `last_refresh` moves).
  Unchanged data must not change `ETag`, or every 15-minute refresh busts the client cache.
- `data_version` is the single source for `X-Data-Version` and `ETag`
  (`docs/architecture.md §3.3`, §4).

### 4.4 Persist + warm start

`DATA_DIR/<slug>/snapshot.json` (Q2: JSON):

```json
{
  "format": 1,
  "data_version": "1765332000000-7f3a91c2",
  "generated_at": "2026-12-11T03:00:00Z",
  "products": [ ],
  "filters": [ ],
  "navigation": [ ],
  "site_info": { "copyright": "…", "announcement": "…" }
}
```

- `format` increments on shape change; an unknown format is discarded → `NotReady`.
- **Atomic write:** `snapshot.json.tmp` → write → `fsync(file)` → `rename` → `fsync(dir)`.
- **Retention 2:** before the rename, `snapshot.json` moves to `snapshot.prev.json`.
- **Warm start order** (`docs/09-search-architecture.md §8.1`): **1. DB** — load the active
  `sys_catalog_version` + docs + terms, verify invariants, build `Index` → `Ready`
  (`source=db`). **2. `snapshot.json`** — parse + format match → tokenize → build index →
  `Ready` (`source=file`). **3. Neither** — `NotReady`, background refresh replaces it.
  A corrupt file (or a version failing invariants) logs a warning and falls through; no
  panic, no delete. Log: `warm start slug=… source=db|file version=… docs=… terms=… ms=…`.

### 4.4b UI document in the runtime

The render document (`docs/10-render-graphql.md`) is **not** part of the
Snapshot and does not flow through this pipeline:

- `TenantRuntime` additionally holds `ui: Option<Arc<UiDoc>>`, set once at
  bundle load (`docs/06 §8` warm start step 3). It is immutable between
  bundle reloads — a UI edit requires a bundle re-export/reload, not a
  catalog refresh.
- The refresh loop (§4.5) never touches `ui`; `data_version` (§4.3) and
  `ui.version` (`docs/10 §9`) are independent counters. A screen response's
  ETag combines both.
- Export of `ui` happens in the bundle exporter (`docs/06 §7`) from
  `sys_ui_screen` (`docs/05 §3.15`), atomically with the rest of the bundle.
  An invalid document aborts the export; the previous bundle (and therefore
  the previous `ui`) stays active.

### 4.5 Refresh loop

```text
tick every REFRESH_INTERVAL
  ├─ try_lock(refresh) fails → skip this tick (debug log, no queueing)
  └─ refresh_once():
       ├─ source.fetch()                    # Google Sheets or CSV
       ├─ normalize + validate + report      # §3
       ├─ build Snapshot (sorted products, by_id, search index)
       ├─ content changed? (sha8 differs, §4.3)
       │    ├─ NO  → publish is a no-op; no DB write, ETag unchanged
       │    └─ YES → store.publish() ONE transaction (docs/09 §8.2):
       │              INSERT version → bulk docs/terms → flip active → GC (keep 2)
       ├─ publish(Arc<Snapshot>)             # after DB commit; readers never wait on IO
       ├─ persist(snapshot.json)             # after publish; readers never wait on IO
       └─ write report.json                  # adds "storage": "ok" | "degraded"
```

- DB down at refresh: still publish RAM + write `snapshot.json`, set
  `report.storage = "degraded"`, retry next tick. Content is never rolled back
  (`docs/09-search-architecture.md §8.2, §10`).

- First refresh (no snapshot) starts immediately at boot, not at the first tick.
- The webhook (`POST /api/webhook/<slug>`, HMAC-SHA256 `X-Signature` + `X-Timestamp`,
  300 s skew, `_NEXT` rotation) shares the same mutex and returns `202` before refreshing.
- Any failure keeps the previous Snapshot, records `last_error`, and still writes
  `report.json` with `ok: false`. Source timeout 30 s; retry twice with 500 ms/2 s backoff
  on network/5xx only.

### 4.6 Health semantics

| State | `GET /api/<slug>/v1/health` | Body |
|---|---|---|
| never published | `503` + `Retry-After: 5` | `{"error":"snapshot not ready"}` |
| published | `200` | `{"status":"ok","data_version":"…","last_refresh":"…"}` |

`/healthz` (liveness) stays independent and always answers (see `docs/architecture.md §5`).
REST/GraphQL while `NotReady` answer `503` + `Retry-After: 5`.

### 4.7 Test matrix

| Test | Expectation |
|---|---|
| `persist → load` | same `data_version`, same product count, `by_id` consistent |
| corrupt file | `NotReady`, no panic, warning logged |
| unknown `format` | file discarded, `NotReady` |
| source fails during refresh | previous snapshot still `Ready`, `/health` 200, `last_error` set |
| DB publish → load (`docs/09 §11.3`) | same `data_version`, `doc_count`, `avg_dl`, identical result order |
| two refreshes, data unchanged | `data_version` **unchanged**, **no new DB version row** |
| one product changed | `data_version` changes |
| DB down at boot, file present | `Ready` from `snapshot.json` (`source=file`), `/health` 200 |
| DB down at refresh | RAM + file updated, `report.storage = "degraded"` |
| DB version invariant fail | skipped → file fallback, no panic |
| tick while a refresh runs | skipped (no overlap) |
| read while publishing | old or new snapshot, never a mix |

## 5. Operations

- `DATA_DIR` (`/var/lib/lazycat`) must be a persistent volume: `bundle.json`,
  `<slug>/snapshot.json`, `<slug>/report.json`, `feedback/<slug>.jsonl`. Without it, a
  redeploy loses warm start and feedback.
- Postgres holds the versioned catalog search store (`sys_catalog_version`,
  `sys_catalog_doc`, `sys_search_term`; `docs/09 §7`). It is the **primary** warm-start
  source; the file is the fallback. Losing the DB never takes the site down — it only
  slows boot. Losing both + an unreachable Sheet → `NotReady`.
- Logs: slug, version, row counts, rejected counts, error field names — never cell contents,
  tokens, or the service-account key.
- Rollback: copy `snapshot.prev.json` over `snapshot.json` and restart, or flip the
  previous `sys_catalog_version` to `active = 1` (retention keeps 2 versions). The search
  store is additive DDL (`sql/*/06-create-search-storage.sql`) — dropping the tables is a
  safe downgrade (boot falls back to `snapshot.json`).
