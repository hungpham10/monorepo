# Database & Admin Schema: Lazy Cat Petverse

## 1. Scope & principles

- **Postgres is the source of truth** for tenant configuration: host → slug, brand/theme, OIDC settings, RBAC, sitemap overrides, and the filemap.
- **The database is admin-only on the request path.** Public requests never query it. The public runtime (backend + Astro + nginx) reads a **bundle** exported from these tables (`docs/06-tenant-bundle.md`). Two exceptions, never per public request: the backend reads the catalog store (§3.12–3.14, §3.18) to warm-start the in-RAM Snapshot at boot, and accepts catalog writes at the HMAC-gated ingest surface (§3.16–3.17 staging → §3.12 publish) (`docs/08 §3.8`, `docs/09 §7.1`).
- **Catalog storage** (§3.12–3.14, §3.16–3.18): the DB is now the **source of truth** for the catalog (decision B-lite, 2026-12-13 — reverses the earlier "Sheet remains the content source" stance). Versioned documents/meta + inverted-index postings; the Sheet is a staging view pushed via ingest. A DB outage never kills the public runtime (file fallback, `docs/08 §4.4`).
- **One database, many tenants.** Tenants are separated by `tenant_id`; there is no database per tenant.
- **Postgres is the target.** MySQL DDL is kept in `sql/mysql/` for local/legacy setups, but the canonical schema and migrations are written for Postgres. Differences are listed in §4.
- **Secrets are never stored in plaintext.** Columns named `*_secret` are `BIGINT` references to `sys_token_map.id`, whose `token` column is AES-256-GCM ciphertext (see §9).

## 2. Entity overview

```text
sys_tenant (host PK, id UNIQUE)
  ├── sys_host_slug        (host → slug, 1 row per host in MVP)
  ├── sys_oidc             (tenant_id, name)          — one or more IdPs per tenant
  ├── sys_role             (tenant_id, parent_id)     — hierarchical roles
  │     └── sys_role_map   (tenant_id, claim, value → role_id)
  ├── sys_sitemap          (tenant_id, loc)           — hidden / required role
  ├── sys_filemap          (tenant_id, src)           — image prefix mapping
  ├── sys_token_map        (tenant_id, service)       — encrypted secrets
  ├── sys_user             (tenant_id, user_id)       — hashed user tokens
  ├── sys_catalog_version  (tenant_id, data_version)  — search store versions (docs/09 §7)
  │     ├── sys_catalog_doc    (version_id, doc_idx)  — source documents + price_value
  │     └── sys_search_term    (version_id, term)     — vocabulary + df + postings
  └── sys_device           (tenant_id, id)            — device key auth (docs/13)
        └── sys_device_key   (device_id, version)     — per-version client/server keys

sys_device_pair            — pending/approved/consumed device enrollment
sys_key_version            — vault key rotation metadata
```

`sys_tenant.id` is the tenant id used everywhere (`tenant_id` columns, vault AAD). In the MVP **one host = one tenant row = one id** (see §8); `www` is a redirect, not a second row.

## 3. Tables

The DDL below is the **target** schema. The current files are close but missing the columns marked *(new)* and the RBAC tables. The migration checklist is in §10; for the legacy → current path, rationale, data decisions, and rollout checklist see `docs/11-legacy-migration.md`.

### 3.1 `sys_tenant`

```sql
CREATE TABLE sys_tenant (
  host        VARCHAR(200) PRIMARY KEY,          -- lowercase, no port, no trailing dot
  id          BIGINT NOT NULL UNIQUE,            -- stable tenant id (used in tenant_id columns)
  brand       VARCHAR(200) NOT NULL DEFAULT '',  -- (new) display name
  theme       JSONB NOT NULL DEFAULT '{}'::jsonb,-- (new) { "tokens": { "--lc-primary": "#..." } }
  active      BOOLEAN NOT NULL DEFAULT TRUE,     -- (new) disabled tenants are excluded from the bundle
  jwt_mode    VARCHAR(20)  DEFAULT NULL,
  jwt_secret  BIGINT       DEFAULT NULL,         -- → sys_token_map.id
  oidc_jwks_url       VARCHAR(500) DEFAULT NULL,
  oidc_issuer         VARCHAR(255) DEFAULT NULL,
  oidc_client_id      VARCHAR(255) DEFAULT NULL,
  oidc_client_secret  BIGINT       DEFAULT NULL, -- → sys_token_map.id
  oidc_expected_alg   VARCHAR(10)  DEFAULT NULL,
  session_secret      BIGINT       DEFAULT NULL, -- → sys_token_map.id
  created_at  TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  updated_at  TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP
);
```

- The legacy inline OIDC columns stay for compatibility; new configuration should live in `sys_oidc` and the exporter prefers it. They are still exported when `sys_oidc` has no row.
- `theme` is JSON, not a token list, so a tenant can grow extra presentation fields without a migration.

### 3.2 `sys_host_slug`

```sql
CREATE TABLE sys_host_slug (
  host        VARCHAR(200) NOT NULL REFERENCES sys_tenant(host) ON DELETE CASCADE,
  slug        VARCHAR(63)  NOT NULL,
  created_at  TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (host, slug),
  CONSTRAINT ck_sys_host_slug_slug CHECK (slug ~ '^[a-z0-9-]+$')
);
```

- Records which slug a host serves. The primary key allows several rows per host, but the **MVP invariant is exactly one slug per host**; the exporter fails if a host has zero or more than one.
- Reserved slugs (`admin`, `webhook`, `healthz`, `metrics`, `s`) are rejected by the exporter and by the admin API, not by a database check (the list can change).
- The slug becomes the `/api/<slug>/v1/` prefix, so changing it is a breaking API change.

### 3.3 `sys_oidc`

```sql
CREATE TABLE sys_oidc (
  id         BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
  tenant_id  BIGINT NOT NULL REFERENCES sys_tenant(id) ON DELETE CASCADE,
  name       VARCHAR(100) NOT NULL,
  jwt_mode   VARCHAR(20)  DEFAULT NULL,
  jwt_secret BIGINT       DEFAULT NULL,
  oidc_jwks_url       VARCHAR(500) DEFAULT NULL,
  oidc_issuer         VARCHAR(255) DEFAULT NULL,
  oidc_client_id      VARCHAR(255) DEFAULT NULL,
  oidc_client_secret  BIGINT       DEFAULT NULL,
  oidc_expected_alg   VARCHAR(10)  DEFAULT NULL,
  session_secret      BIGINT       DEFAULT NULL,
  created_at TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  CONSTRAINT uk_sys_oidc_tenant_name UNIQUE (tenant_id, name)
);
```

- One tenant may have several IdPs; `name` selects one (read by the backend for the edge lookup `GET /api/admin/v1/tenant/<host>/auth-config?name=<idp>`).
- The **platform admin IdP** is a row under the platform tenant (id `1`, host `platform.internal`), named by `ADMIN_OIDC_NAME` (default `admin`).
- `oidc_client_secret` / `session_secret` are references, not values.

### 3.4 `sys_token_map`

```sql
CREATE TABLE sys_token_map (
  id         BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
  tenant_id  BIGINT NOT NULL,                    -- changed from nullable to NOT NULL
  service    VARCHAR(200) NOT NULL,
  token      BYTEA NOT NULL,                     -- AES-256-GCM ciphertext
  created_at TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  CONSTRAINT uk_sys_token_map_tenant_service UNIQUE (tenant_id, service)
);
```

- `tenant_id NOT NULL` is required because the vault AAD is `<tenant_id>:<service>`; a NULL tenant would have an unstable AAD.
- Platform-scoped tokens belong to the platform tenant (`id = 1`), not to a NULL/zero tenant.

### 3.5 `sys_user`

```sql
CREATE TABLE sys_user (
  id           BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
  tenant_id    BIGINT NOT NULL,
  user_id      VARCHAR(255) NOT NULL,            -- OIDC `sub`
  token_hash   VARCHAR(64) NOT NULL,             -- sha256(plaintext), hex
  token_id     BIGINT,                           -- → sys_token_map.id (nullable — plaintext NOT stored)
  expires_at   TIMESTAMPTZ DEFAULT NULL,
  revoked_at   TIMESTAMPTZ DEFAULT NULL,
  last_used_at TIMESTAMPTZ DEFAULT NULL,
  created_at   TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  updated_at   TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  CONSTRAINT uk_sys_user_tenant_user UNIQUE (tenant_id, user_id),
  CONSTRAINT uk_sys_user_token_hash UNIQUE (token_hash)
);
```

- `token_id` is **nullable**. The plaintext `abt_*` token is returned once at issue time and **never stored**. Only `token_hash` (sha256 hex) is persisted. The `token_id` reference is optional and used only if the token payload is also vaulted (not the default for `abt_*`).

### 3.6 `sys_role` *(new)*

```sql
CREATE TABLE sys_role (
  id         BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
  tenant_id  BIGINT NOT NULL REFERENCES sys_tenant(id) ON DELETE CASCADE,
  name       VARCHAR(100) NOT NULL,
  parent_id  BIGINT DEFAULT NULL REFERENCES sys_role(id) ON DELETE SET NULL,
  permissions JSONB NOT NULL DEFAULT '[]'::jsonb, -- e.g. ["page:read","ops:rebuild"]
  created_at TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  CONSTRAINT uk_sys_role_tenant_name UNIQUE (tenant_id, name),
  CONSTRAINT ck_sys_role_no_self_parent CHECK (parent_id IS NULL OR parent_id <> id)
);
```

- **Roles are hierarchical:** a child role inherits every permission of its parent, transitively.
- `parent_id` points to another role **in the same tenant**; the admin API enforces `tenant_id` equality.
- Permissions are flat strings; a role's effective permissions = its own ∪ every ancestor's.

### 3.7 `sys_role_map` *(new)*

```sql
CREATE TABLE sys_role_map (
  id          BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
  tenant_id   BIGINT NOT NULL REFERENCES sys_tenant(id) ON DELETE CASCADE,
  oidc_claim  VARCHAR(100) NOT NULL,             -- e.g. "roles", "groups", "cf_access_policy"
  claim_value VARCHAR(255) NOT NULL,             -- "*" means the default role
  role_id     BIGINT NOT NULL REFERENCES sys_role(id) ON DELETE CASCADE,
  created_at  TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  CONSTRAINT uk_sys_role_map UNIQUE (tenant_id, oidc_claim, claim_value)
);
```

- A user's JWT claims are checked against `oidc_claim`/`claim_value`; the first match (by declared claim order) selects the role.
- No match falls back to the row with `claim_value = '*'` for the same claim.
- The exporter expands each mapped role into its **role closure** (`sys_role` chain) so the runtime never walks parents.

### 3.8 `sys_key_version` *(new)*

```sql
CREATE TABLE sys_key_version (
  id         BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
  key_hash   VARCHAR(64) NOT NULL UNIQUE,        -- short hash of MASTER_KEY
  state      VARCHAR(16) NOT NULL DEFAULT 'active', -- active | retiring | retired
  created_at TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  retired_at TIMESTAMPTZ DEFAULT NULL
);
```

Used by the `re-encrypt` script when rotating `MASTER_KEY`; the vault version byte selects the key.

### 3.9 `sys_sitemap`

```sql
CREATE TABLE sys_sitemap (
  id               BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
  tenant_id        BIGINT NOT NULL,
  loc              TEXT NOT NULL,                -- path, e.g. "/blog/draft"
  freq             VARCHAR(100) NOT NULL DEFAULT 'weekly',
  priority         DOUBLE PRECISION NOT NULL DEFAULT 0.5, -- was DOUBLE (invalid in Postgres)
  hidden           BOOLEAN NOT NULL DEFAULT TRUE,         -- (new) hidden by default
  required_role_id BIGINT DEFAULT NULL REFERENCES sys_role(id) ON DELETE SET NULL, -- (new)
  created_at       TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  updated_at       TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  CONSTRAINT uk_sys_sitemap_tenant_loc UNIQUE (tenant_id, loc),
  CONSTRAINT ck_sys_sitemap_hidden_role
    CHECK (NOT hidden OR required_role_id IS NOT NULL)     -- hidden pages must name a role
);
```

- **Hidden pages default to hidden.** A row with `hidden = TRUE` is excluded from `sitemap.xml` and turned into a protected prefix rule in the bundle.
- `required_role_id` is the minimum role; because roles inherit, a user with a child role of the required role also qualifies.
- Removing a URL from the sitemap does **not** make it inaccessible. The edge blocks the prefix (`302`/`403`) — see §3.9 and `docs/04-nginx-and-oidc.md`.
- The exporter also derives protected prefixes from `loc` (a directory-ish `loc` such as `/blog/draft` yields the prefix `/blog/draft`).

### 3.10 `sys_filemap`

```sql
CREATE TABLE sys_filemap (
  id               BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
  tenant_id        BIGINT NOT NULL,
  src              VARCHAR(500) NOT NULL,        -- URL prefix "/products/" or exact "/products/a.webp"
  dest             VARCHAR(500) NOT NULL,        -- S3 key/prefix or absolute http(s) redirect URL
  mode             VARCHAR(16) NOT NULL DEFAULT 's3', -- 's3' | 'redirect'
  required_role_id BIGINT DEFAULT NULL REFERENCES sys_role(id) ON DELETE SET NULL,
  created_at       TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  updated_at       TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  CONSTRAINT uk_sys_filemap_tenant_src UNIQUE (tenant_id, src),
  CONSTRAINT ck_sys_filemap_src CHECK (src LIKE '/%' AND src NOT LIKE '%..%'),
  CONSTRAINT ck_sys_filemap_mode CHECK (mode IN ('s3','redirect')),
  CONSTRAINT ck_sys_filemap_prefix_s3 CHECK (src NOT LIKE '%/' OR mode = 's3'),
  CONSTRAINT ck_sys_filemap_redirect_url CHECK (mode <> 'redirect' OR dest ~ '^https?://')
);
```

- Replaces `image_key` + `IMAGE_BASE_URL` completely: the Sheet stores a source path, the filemap turns it into an S3 key or an external redirect.
- `src` is an absolute path, at most one trailing slash: a trailing slash makes it a **prefix rule**; no trailing slash makes it an **exact file rule**. `..` is rejected at both the API and the DB constraint.
- `mode = 's3'` (default): `dest` is a relative S3 key/prefix; valid for both exact files and prefixes. `mode = 'redirect'`: `dest` is a public `http(s)://` URL; only valid for an **exact** file (`ck_sys_filemap_prefix_s3`) and checked again at serve time (`bundle::validate_redirect_url`).
- Resolution of `/img/<src>`: an **exact** `src` match wins; otherwise the **longest prefix** `src` matches. For `s3`, the remainder is appended to `dest` and `key` must start with `dest` for the same tenant (traversal rejected). For `redirect`, the response is `302` to `dest` with `Cache-Control: public, max-age=300` and `X-Content-Type-Options: nosniff`. A missing mapping or missing object returns the default image (200). Never trust `dest` from the request; it is always taken from this table.
- Migrations: `sql/{postgres,mysql}/54-extend-sys-filemap.sql` add `mode` and the constraints idempotently (the `04-*` bootstrap files already contain the final shape). Updating both DB and `04-*` keeps fresh installs and upgrades aligned.
- **Legacy production reconciliation:** `03`–`08` are also idempotent upgrades. They add missing `sys_tenant.brand/theme/active` + `UNIQUE(id)` before creating FK dependants, repair `sys_oidc` identity/unique/FK, backfill/NOT NULL `sys_api_map`/`sys_table_map`/`sys_database_map`/`sys_articlemap`, add `sys_sitemap`/`sys_filemap` columns/unique/FKs/checks, and dedupe rows deterministically (keep highest `id`, log `NOTICE`). Values with no safe default (NULL `tenant_id`, orphan FKs, duplicate tenant id) fail fast with an explicit error. The legacy production `sys_filemap` keeps its wider `src/dest` columns (and `sys_sitemap.loc` its legacy width); fresh installs use the canonical width.
  - **MySQL specifics:** wide legacy `utf8mb4` columns (`sys_sitemap.loc`, `sys_filemap.src` `VARCHAR(2048)`) cannot back a full composite unique key under InnoDB's 3072-byte limit, so `04`/`54` add a prefix unique key (`loc(700)` / `src(700)`) dynamically only when needed. MySQL 8 also rejects CHECK constraints that reference columns used by FK referential actions (`ERROR 3823`), so `sys_role` self-parent and `sys_sitemap.hidden/required_role_id` checks are enforced by the admin API/migrations rather than table CHECKs.
  - **Postgres OHCL migration:** `08` rebuilds the partitioned `ohcl_price_history` parent/partitions to convert `created_at`/`updated_at` to `TIMESTAMPTZ` (UTC) while preserving bounds and rows, pre-creates the current month and the next 12 months (Postgres routes inserts before a parent `BEFORE ROW` trigger can create one), adds `ohcl_products.stored`, and converts other legacy `ohcl_*` timestamp columns to `TIMESTAMPTZ`.
- **Legacy OHCL bank table:** production `ohcl_bank_interest_rate` (id/tenant_id/1_month..12_month) is no longer used. `08-*` renames it to `ohcl_bank_interest_rate_legacy` and creates the canonical `(bank, channel, rate_1..rate_12)` table empty; no data is migrated.
- **Legacy tables not yet modeled:** `wms_*`, `sys_streams`, `sys_sinks`, and `sys_link_streams_to_sinks` are left untouched by these bootstraps and will be handled in a separate plan/PR.

### 3.11 Removed tables

`sys_device_code`, `sys_long_sessions`, `sys_short_sessions` are **not part of the lazycat schema**. Delete the `07-*` bootstrap files and their triggers; sessions live at the edge (`shm`, later Redis).

### 3.11b `sys_api_map` / `sys_table_map` / `sys_database_map` / `sys_articlemap` *(ported)*

Ported from `algorithm/sql/*/03` (logic: `crates/features/dynapi` for `sys_api_map`,
`crates/features/dyntables` for `sys_table_map`/`sys_database_map`, and
`crates/features/admin/src/content.rs` for `sys_articlemap`/`sys_sitemap`;
SQL: `sql/*/05-create-sys-api-table-database-article.sql`). The streams/sinks
tables (`sys_streams`, `sys_sinks`, `sys_link_streams_to_sinks`) were **not** ported.

- `sys_api_map(tenant_id, name, mode)` unique; `parser` is a JSONB `Vec<Operator>`
  (jq subset: `Match`/`Access`/`Iter`/`Select`, `crates/libraries/jq/src/lib.rs`)
  applied to the HTTP JSON response by `perform_api_*`. `mode`: 0 Unknown, 1 Create,
  2 Delete, 3 Update, 4 Read.
- `sys_api_map.stream` (nullable JSONB, `StreamConfig`) bridges WebSocket rows to
  SSE: a URL starting with `ws://`/`wss://` opens a WebSocket instead of an HTTP
  request, `stream.send` frames are sent after connect (`{}` string placeholders
  are substituted per frame from sorted query args), and every item produced by
  `parser` on an incoming text/binary frame is emitted as `data: <json>\n\n` SSE.
  Optional `keepalive_secs` (default 15) emits `: keepalive\n\n`; optional
  `reconnect_secs` (default 3) controls reconnect after close/error. HTTP rows leave
  `stream` NULL and keep the existing JSON `{"query": ...}` response.
- Generic executor: `GET /api/admin/v1/api-map/{id}` (admin-owned handler, tenant
  resolved from `Host`) runs any `sys_api_map` row by `id` with the same HTTP/WS
  semantics. Only this GET numeric-id path is exposed publicly via the static
  `$jwt_required` rule in `conf/nginx/map/01-jwt.conf`; the rest of `/api/admin/`
  stays protected. Nginx `/api/` disables proxy buffering (`proxy_buffering off`,
  long `proxy_read_timeout`) so SSE events stream immediately. Adding a new feed
  requires only a `sys_api_map` row (plus a static nginx route if a separate
  endpoint is wanted), not a backend code change.
- `sys_table_map(tenant_id, name)` unique; `schema` is `{"columns":[{"name","kind"}]}`
  with `kind` in `i32|i64|string|real`. `backend`: 0 Unknown, 1 Rdbms, 2 Duckdb
  (only Rdbms is implemented).
- `sys_database_map(tenant_id, table_id)` unique; `token` is the **service name** in
  `sys_token_map` holding the sealed DSN — not the DSN itself.
- `sys_articlemap(tenant_id, loc)` unique. (The algorithm entity misnamed the table
  `sys_article_map`; the SQL name `sys_articlemap` wins.)

### 3.12 `sys_catalog_version`

```sql
CREATE TABLE sys_catalog_version (
  id            BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
  tenant_id     BIGINT NOT NULL,
  data_version  VARCHAR(64) NOT NULL,       -- SHA-256 hex content hash (docs/08 §4.3)
  generated_at  TIMESTAMPTZ NOT NULL,
  doc_count     INT NOT NULL,
  avg_doc_len   REAL NOT NULL,
  index_format  SMALLINT NOT NULL,
  active        SMALLINT DEFAULT NULL,      -- 1 = active; NULL = superseded
  created_at    TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  CONSTRAINT uk_cat_ver_tenant_data   UNIQUE (tenant_id, data_version),
  CONSTRAINT uk_cat_ver_tenant_active UNIQUE (tenant_id, active),
  CONSTRAINT ck_cat_ver_active CHECK (active IS NULL OR active = 1)
);
```

- One row per publish; at most one `active = 1` per tenant (the unique trick works on Postgres **and** MySQL — partial indexes do not exist in MySQL).
- `data_version` mirrors the Snapshot version (`docs/08 §4.3`); unchanged content ⇒ no new row.
- Retention: keep the 2 newest versions per tenant; older rows are deleted by the backend GC (cascade removes docs/terms). See `docs/09-search-architecture.md §7–8`.

### 3.13 `sys_catalog_doc`

```sql
CREATE TABLE sys_catalog_doc (
  version_id  BIGINT NOT NULL REFERENCES sys_catalog_version(id) ON DELETE CASCADE,
  doc_idx     INT NOT NULL,                 -- sorted by product_id within the version
  product_id  VARCHAR(64) NOT NULL,
  price_value NUMERIC(12,2) DEFAULT NULL,
  payload     JSONB NOT NULL,               -- catalog::Product
  search_text TEXT NOT NULL,                -- already normalized (rebuild input)
  PRIMARY KEY (version_id, doc_idx),
  CONSTRAINT uk_cat_doc_product UNIQUE (version_id, product_id)
);
```

- `payload` is the whole `catalog::Product`: REST/GraphQL can answer without the Sheet.
- `price_value` has a B-tree index (`idx_cat_doc_price`) for range queries/facets.
- `search_text` is the normalized text the index was built from — rebuild never re-normalizes.

### 3.14 `sys_search_term`

```sql
CREATE TABLE sys_search_term (
  version_id BIGINT NOT NULL REFERENCES sys_catalog_version(id) ON DELETE CASCADE,
  term       VARCHAR(64) NOT NULL,
  df         INT NOT NULL,
  postings   JSONB NOT NULL,                -- [[doc_idx, field_mask, tf], ...]
  PRIMARY KEY (version_id, term)
);
```

- One row per term: `df` (document frequency) + postings as compact JSONB
  (`[doc_idx, field_mask, tf]`; `field_mask` bits: name=1, brand=2, health=4, description=8).
- No `tenant_id` column: a version already belongs to one tenant.
- All queries go through `version_id`; the backend loads the active version at boot only (`docs/09 §8.1`).

### 3.15 `sys_ui_screen`

One row **per publish** of a screen (history, like `sys_catalog_version`
§3.12 — decided 2026-12-15, plan `dot-3b` RG4 decision B: UI publish uses
the same versioning discipline as the catalog DB-truth pipeline in
`docs/08 §3.8`, not a separate `published_at`/`version`-row model). The
exporter copies the `active = 1` rows into `Tenant.ui`
(`docs/06-tenant-bundle.md §2.4`); the GraphQL render surface and the
Astro fallback read **only** the bundle copy, never this table.

```sql
CREATE TABLE sys_ui_screen (
  id           BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
  tenant_id    BIGINT NOT NULL REFERENCES sys_tenant(id) ON DELETE CASCADE,
  screen_key   VARCHAR(64)  NOT NULL,
  route        VARCHAR(255) NOT NULL,
  doc          JSONB        NOT NULL,   -- one Screen (docs/10 §2)
  data_version VARCHAR(64)  NOT NULL,   -- SHA-256 hex of canonical doc JSON
  active       SMALLINT     DEFAULT NULL,  -- 1 = active publish; NULL = superseded
  created_at   TIMESTAMPTZ  NOT NULL DEFAULT CURRENT_TIMESTAMP,
  CONSTRAINT uk_sys_ui_screen_ver    UNIQUE (tenant_id, screen_key, data_version),
  CONSTRAINT uk_sys_ui_screen_active UNIQUE (tenant_id, screen_key, active),
  CONSTRAINT ck_sys_ui_screen_active CHECK (active IS NULL OR active = 1)
);
CREATE INDEX IF NOT EXISTS idx_sys_ui_screen_route ON sys_ui_screen(tenant_id, route);

-- Per-tenant monotonic UI counter. Kept separate from `sys_catalog_meta`
-- because that table is keyed by catalog version_id, not tenant_id.
CREATE TABLE sys_ui_meta (
  tenant_id  BIGINT PRIMARY KEY REFERENCES sys_tenant(id) ON DELETE CASCADE,
  ui_version BIGINT NOT NULL DEFAULT 0,
  updated_at TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP
);
```

- `screen_key` equals `doc.id`; `route` equals `doc.route` (exporter verifies
  they agree — a mismatch fails the export).
- `data_version` is the SHA-256 hex content hash of the canonical Screen
  JSON (same rule as §3.12). Publishing an identical doc is a no-op
  (`ON CONFLICT DO NOTHING`); the row **is** the undo history — there is
  no separate `sys_ui_screen_version` table.
- Only `active = 1` rows are exported; superseded rows stay for rollback.
- Publish and rollback run in one transaction under
  `pg_advisory_xact_lock(tenant_id)` (same discipline as catalog publish,
  `docs/08 §3.8`): flip old `active` → `NULL`, set the target row
  `active = 1`, and bump the per-tenant `ui_version` counter in
  `sys_ui_meta.ui_version` — the exporter writes that as
  `Tenant.ui.version` (`docs/10 §9`), monotonic across publishes **and**
  rollbacks. Rollback flips `active` back to a previous row; no new row.
- Writes go through the admin API (RG4), **not** `/v1/ingest` — ingest is
  the sheet values-grid path; a UI doc is JSON validated by `validate_ui`
  (publish gate). Same staging discipline, different payload.

### 3.15b `ohcl_*` (investing, port từ algorithm)

SQL: `sql/*/08-create-ohcl-tables.sql`; seed findaily: `sql/postgres/52-seed-findaily.sql`
(tenant `findaily.vn` id=4, brokers/products/resolutions, `sys_api_map` tenant 4,
sitemap `/gia-vang`, ...). Logic: crate `features/investing`
(actix, mount `/api/<slug>/v1|v2/investing/...` khi có `DB_DSN`+`MASTER_KEY`):
v1 candles/brokers/resolutions/products/symbols, v2 stores/prices.
The generic admin-owned executor `GET /api/admin/v1/api-map/{id}` (tenant from
`Host`) executes any `sys_api_map` row by id (HTTP → `{"query": ...}`, WS → SSE);
nginx exposes only this GET path publicly via the static rule in
`conf/nginx/map/01-jwt.conf`, while the rest of `/api/admin/` stays protected.
Tenant-facing `GET /api/<slug>/v2/investing/api-map/{name}` performs a `sys_api_map` row
(tỷ giá: `get-exchange-rate-from-vcb`); URL/parser/ttl nằm trong DB. Rows with a
`ws://`/`wss://` URL (e.g. `simplefx-xauusd-quotes` → SimpleFX
`wss://web-quotes-core.simplefx.com/websocket/quotes`) are streamed as
`text/event-stream` via the WS→SSE bridge, with `Cache-Control: no-cache` and
`X-Accel-Buffering: no`; nginx `/api/` turns `proxy_buffering off` (and long
`proxy_read_timeout`) so each event reaches the browser immediately.
`08-create-ohcl-tables.sql` also seeds the global
`simplefx` broker + resolution mappings (`1D`/`1H`/`4H`/`1M`/`5m`/`1m`/`1W`),
and `investing/src/ohcl.rs` converts canonical resolutions to SimpleFX `cPeriod`
seconds. Findaily home SSR uses `XAUUSD` daily candles plus VCB USD sell rate
for the world card; the browser keeps it live through the SSE bridge.
Regional gold prices (`GET /api/<slug>/v2/investing/prices/by-province/{provinces}`)
return a JSON array with one `{ prices: { data, next_after } }` entry per requested
province, `data` keyed by store name with the store's highest buy and highest sell
across its priced products (`buy`/`sell` divided by optional `degree`, plus `product`
= the product behind the highest sell), `limit` 1–10 stores per province, at most 5
provinces, and `after` paginating by `ohcl_stores.id`. Products priced per kg/kilo and
rows more than 3× the province median are ignored so one odd row cannot dominate the
maximum. Mappings with
an explicit `location` or `location IS NULL` (joined through all store locations in
the province) are matched; `SCOPES_FOR_FILTERING_BY_PROVINCES` optionally enables the
legacy `ohcl_product_anchors.scope` filter (unset/empty skips the anchor check). The
older shape paginated by `ohcl_mapping_product_in_store_to_symbol.id` and grouped by
store name, so a store with many products filled a page and only one store showed per
province. Findaily home's “Giá vàng theo vùng miền” table calls this endpoint on mount
and on region change (`degree=1000000` converts đồng/chỉ to triệu đồng/chỉ, same as the algorithm).
Bảng “Giá vàng thương hiệu quốc gia” của trang chủ lấy `goldMarketList` (anchor
scope 1/2) rồi bổ sung sản phẩm chủ lực của các thương hiệu quốc gia trong
`storeDetail` (SJC, DOJI, Phú Quý, Mi Hồng, Bảo Tín, PNJ, ANCARAT): mỗi tiệm ×
loại (vàng miếng SJC, vàng miếng 9999, nhẫn, nguyên liệu, bạc thỏi) một dòng,
bỏ trang sức/nữ trang/vàng tây (dưới 24K, 585/610/750…), sản phẩm bán theo
chỉ/phân và vàng “phi SJC”; sản phẩm cùng thương hiệu bán ở nhiều tiệm được gộp
một dòng (ưu tiên tiệm của thương hiệu), dòng lệch thang giá so với trung vị bị loại.
Investing price rows are stored in đồng per chỉ scale: `degree=1000000` turns
`ohcl_price_current.buy/sell` into triệu đồng/chỉ (12.920.000 → 12,92), which is what
`goldMarketList`, `prices/by-province` and `prices/by-products` return to the frontend.
Investing GraphQL legacy-compatible (`goldMarketList`/`storeList`/`storeDetail`/
`storeStatusList`/`locationList`, mutation `upsertStoreProduct`) được merge vào
GraphQL chung `POST /api/<slug>/v1/graphql` cùng storefront query — yêu cầu auth
ở nginx, loopback SSR được bypass. Frontend findaily dùng GraphQL chung cho SSR
trang chủ/tiệm vàng (fallback storefront query/REST nếu DB chưa có anchor);
island browser tiếp tục gọi REST public cho polling giá.
Chưa port: pine compile/compute, heatmap/rrg, SSE last-price nội bộ, WS v3, store search
(WS→SSE qua `sys_api_map.stream` đã có).

### 3.16 `sys_catalog_batch`

Chunked-ingest staging header (`docs/08 §3.8`). One row per producer push;
the backend deletes it inside the publish transaction (success) or on abort,
and GC deletes expired rows. `batch_token` is the client-facing handle
(every call is still HMAC-signed).

```sql
CREATE TABLE sys_catalog_batch (
  id           BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
  tenant_id    BIGINT NOT NULL,
  batch_token  VARCHAR(64)  NOT NULL,
  status       VARCHAR(16)  NOT NULL DEFAULT 'staging',  -- staging|validated|published|aborted
  source_label VARCHAR(64),
  expires_at   TIMESTAMPTZ  NOT NULL,
  created_at   TIMESTAMPTZ  DEFAULT CURRENT_TIMESTAMP,
  CONSTRAINT uk_cat_batch_token UNIQUE (batch_token)
);
```

### 3.17 `sys_catalog_batch_row`

Raw values-grid rows exactly as pushed — one row per cell array, `row_idx`
0 is the chunk's header row (repeated in every chunk; the store verifies
later headers match the first). Rebuilt into tab sets at validate/publish
time by the same `rows_from_values` path the Sheet sources use.

```sql
CREATE TABLE sys_catalog_batch_row (
  batch_id   BIGINT      NOT NULL REFERENCES sys_catalog_batch(id) ON DELETE CASCADE,
  tab        VARCHAR(16) NOT NULL,               -- products|nutrition|filters|navigation|site
  chunk_idx  INT         NOT NULL,
  row_idx    INT         NOT NULL,
  cells      JSONB       NOT NULL,               -- ["cell", ...] in header order
  PRIMARY KEY (batch_id, tab, chunk_idx, row_idx)
);
```

### 3.18 `sys_catalog_meta`

Non-product tab payloads per published version — the parts of the Snapshot
that are not `catalog::Product` documents (§3.13), so a warm start rebuilds
the whole catalog from DB alone (`docs/08 §4.4`).

```sql
CREATE TABLE sys_catalog_meta (
  version_id BIGINT      NOT NULL REFERENCES sys_catalog_version(id) ON DELETE CASCADE,
  kind       VARCHAR(16) NOT NULL,               -- filters|navigation|site
  payload    JSONB       NOT NULL,               -- FilterCategory[] | NavigationItem[] | SiteInfo
  PRIMARY KEY (version_id, kind)
);
```

### 3.19 `sys_device`, `sys_device_key`, `sys_device_pair`

Device key auth tables (`docs/13-device-auth.md`, DDL in
`sql/postgres/57-create-sys-device-auth.sql`, MySQL mirror
`sql/mysql/57-create-sys-device-auth.sql`):

- `sys_device`: one row per enrolled device — `tenant_id`, `name`, `status`
  (`active`/`revoked`), `scopes` JSONB, `approved_by`, `current_key_version`,
  optional per-device duration overrides (`ttl_secs`, `refresh_before_secs`,
  `overlap_secs`), `refresh_at`, `expires_at`, `last_used_at`.
- `sys_device_key`: one row per `(device_id, version)` with client/server
  public keys, sealed server private keys, `status` (`active`/`retired`/`revoked`),
  `not_before`, `expires_at`, `overlap_until`.
- `sys_device_pair`: pairing state — `device_code_hash`, `user_code`, client
  keys, server keys + sealed privates, `status` (`pending`/`approved`/`consumed`),
  `tenant_id`, `scopes`, duration overrides, `approved_by`, `expires_at`,
  `consumed_at`. Rows are created unauthenticated and consumed once on poll.

## 4. Postgres vs MySQL

| Topic | Postgres | MySQL |
|---|---|---|
| JSON | `JSONB` (indexable) | `JSON` |
| Identity | `GENERATED BY DEFAULT AS IDENTITY` | `AUTO_INCREMENT` |
| `updated_at` | trigger `update_updated_at_column()` | `ON UPDATE CURRENT_TIMESTAMP` |
| `DOUBLE` | use `DOUBLE PRECISION` (plain `DOUBLE` is invalid) | `DOUBLE` is valid |
| Partial/expression index | supported | not used |
| Trigger syntax | `CREATE OR REPLACE TRIGGER` (PG14+) | not needed |

The canonical docs describe Postgres. If a setup must run MySQL, mirror the column types but keep the same logical constraints.

## 5. RBAC hierarchy

Roles form a forest per tenant. The effective permission set is the transitive closure of `parent_id`:

```sql
WITH RECURSIVE ancestry AS (
  SELECT id, tenant_id, name, parent_id, permissions
  FROM sys_role
  WHERE tenant_id = $1 AND name = $2
  UNION
  SELECT r.id, r.tenant_id, r.name, r.parent_id, r.permissions
  FROM sys_role r
  JOIN ancestry a ON r.id = a.parent_id
)
SELECT DISTINCT jsonb_array_elements_text(permissions) AS permission
FROM ancestry;
```

Rules:

- **Cycle detection:** the admin API runs the CTE before writing `parent_id`; if the new parent is already a descendant, reject with `422`.
- **Depth limit:** reject chains deeper than 8 to keep the bundle closure small and catch bad data early.
- **Closure is computed by the exporter**, not at request time. The bundle contains `role_closure: { role: [role, parent, …] }`; the edge only checks membership.
- **Page roles and staff roles are separate namespaces by convention.** Holding a page role (`viewer`) must not imply a staff role (`staff`), and vice versa, unless the admin explicitly nests them (`S2.4`).

## 6. Seeds

### Platform tenant (all environments)

```sql
INSERT INTO sys_tenant (host, id, brand, active)
VALUES ('platform.internal', 1, 'Lazy Cat Platform', TRUE)
ON CONFLICT (host) DO NOTHING;

INSERT INTO sys_host_slug (host, slug)
VALUES ('platform.internal', 'platform')
ON CONFLICT (host, slug) DO NOTHING;
```

- `id = 1` is the platform tenant. `tenant_id = 0` is not used anywhere.
- The shared admin IdP is a `sys_oidc` row under tenant `1`, named `admin` (or `ADMIN_OIDC_NAME`), so token/vault AAD stays stable.

### Dev

- Tenant `localhost` / id `1`? **No** — id `1` is the platform. Use `id = 2` for the dev site, e.g. `host = 'localhost'`, `slug = 'petverse'`.
- Seeds must advance identity sequences after explicit-id inserts (`setval(...)`), otherwise the first runtime insert collides.

### UAT / Prod

- One row per real host; `id` is stable and never reused.
- A new host means a new tenant row (the MVP does not share `id` across hosts).

## 7. Common queries

```sql
-- host → tenant + slug (used by the exporter)
SELECT t.id, t.host, t.brand, t.theme, s.slug
FROM sys_tenant t
JOIN sys_host_slug s ON s.host = t.host
WHERE t.host = $1 AND t.active;

-- tenant → OIDC config
SELECT id, name, oidc_issuer, oidc_jwks_url, oidc_client_id,
       oidc_client_secret, oidc_expected_alg, session_secret
FROM sys_oidc
WHERE tenant_id = $1 AND name = $2;

-- tenant → all roles with parents (exporter builds the closure)
SELECT id, name, parent_id, permissions
FROM sys_role
WHERE tenant_id = $1;

-- tenant → role mappings
SELECT oidc_claim, claim_value, role_id
FROM sys_role_map
WHERE tenant_id = $1;

-- hidden/public sitemap entries
SELECT loc, freq, priority, hidden, required_role_id
FROM sys_sitemap
WHERE tenant_id = $1;

-- filemap
SELECT src, dest, required_role_id
FROM sys_filemap
WHERE tenant_id = $1;
```

## 8. Invariants

- `host`: lowercase, no port, no trailing dot, no scheme. Reject at the admin API **and** normalize again in the exporter.
- `slug`: `^[a-z0-9-]+$`, 1–63 chars, not a reserved slug (`admin`, `webhook`, `healthz`, `metrics`, `s`).
- Exactly **one** slug per host in the MVP; the exporter fails on 0 or >1.
- `tenant_id != 0`; platform tenant is `id = 1`.
- `sys_token_map.tenant_id` is `NOT NULL`.
- Secret columns are `BIGINT` references, never plaintext.
- `sys_sitemap.hidden = TRUE` implies `required_role_id IS NOT NULL`.
- One host does not share its `id` with another host; `www` is a redirect at the edge/middleware, not a row.
- Deleting a tenant cascades to its slugs, roles, role maps, and OIDC rows; `sys_sitemap`/`sys_filemap`/`sys_token_map`/`sys_user` use `ON DELETE CASCADE` in the target schema too.
- `sys_ui_screen`: `(tenant_id, screen_key, data_version)` and `(tenant_id, screen_key, active)` unique; `screen_key` and `route` must agree with `doc.id` / `doc.route`; only `active = 1` rows are exported; `doc` must pass `validate_ui` before publish (`docs/10 §2`, `§6`).

## 9. Security

- **Vault format v1:** `version(1B=0x01) || nonce(12B) || AES-256-GCM(ciphertext+tag)`, **AAD = `"<tenant_id>:<service>"`**.
- **Device auth secrets:** server private keys are sealed with `MASTER_KEY` under AAD `device:{device_id}:{version}` (pairing rows under `device-pair:{pair_id}`); client private keys never reach the DB (`docs/13`).
- The admin seed grants `device:read` / `device:write` (`sql/postgres/49-init-platform-tenant.sql`, `sql/postgres/prod/51-seed-admin-rbac.sql`, idempotent grant in `57`).
- `MASTER_KEY` is 32 raw bytes, or `hex:`/`b64:` prefixed. It is an env secret, never in the DB.
- Rotation: set `MASTER_KEY_NEW`, run `re-encrypt` (reads with the old key, writes v1 with the new key, updates `sys_key_version`), then promote `MASTER_KEY_NEW` and restart.
- Never log `Authorization`, `PUT /tokens/*` bodies, or `abt_*` plaintext. Admin runs on a separate Unix socket, so there is no nginx access log for it.
- The exporter writes OIDC secrets to the bundle **only as ciphertext** (`X1.6`), so a stolen bundle does not reveal the IdP client secret without `MASTER_KEY`.

## 10. Migration checklist (D1 / D2)

Full legacy → current rationale, automatic repairs vs manual data decisions, and the
rollout/verification checklist are in `docs/11-legacy-migration.md`.

1. **D1.1** `sys_sitemap.priority`: `DOUBLE` → `DOUBLE PRECISION`.
2. **D1.2** `sys_token_map.tenant_id`: nullable → `NOT NULL` (backfill or delete NULL rows first).
3. **D1.3** Remove `07-create-sys-device-code.sql`, `07-create-sys-long-sessions.sql`, `07-create-sys-short-sessions.sql` from the bootstrap list (and the MySQL equivalents).
4. **D2.1** `sys_tenant`: add `brand`, `theme JSONB`, `active`; keep `host` PK and `id UNIQUE NOT NULL`.
5. **D2.2** Add `sys_host_slug` + FK + slug check.
6. **D2.3** Add the platform tenant (`id = 1`, `host = platform.internal`) and the admin IdP row.
7. **D2.4** Add `sys_role`, `sys_role_map`, `sys_key_version`.
8. **D2.5** Add cycle/depth validation in the admin API (not only in SQL).
9. **D2.6** `sys_sitemap`: add `hidden`, `required_role_id`, the `CHECK`, and index `(tenant_id, hidden)`.
10. **D2.7** `sys_filemap`: add `required_role_id` and the `src` prefix check.
11. **D2.8** Add FK constraints for `jwt_secret`, `oidc_client_secret`, `session_secret` → `sys_token_map(id)`.
12. **D2.9** `sys_user.token_id`: change from `NOT NULL` to nullable (migration). Do not store plaintext `abt_*`.
13. **D2.10** Update `docs/01`, `docs/02`, `docs/04`, and `architecture.md` (no `tenants.toml`).
14. **D2.11** Add `sys_ui_screen` per §3.15 (rows are the publish history — no separate version table); pg + mysql.

`99-create-indexes.sql` gains:

```sql
CREATE INDEX IF NOT EXISTS idx_sys_host_slug_slug  ON sys_host_slug(slug);
CREATE INDEX IF NOT EXISTS idx_sys_role_tenant      ON sys_role(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_role_map_tenant  ON sys_role_map(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_sitemap_hidden    ON sys_sitemap(tenant_id, hidden);
CREATE INDEX IF NOT EXISTS idx_sys_filemap_tenant   ON sys_filemap(tenant_id);
```
2. **D1.2** `sys_token_map.tenant_id`: nullable → `NOT NULL` (backfill or delete NULL rows first).
3. **D1.3** Remove `07-create-sys-device-code.sql`, `07-create-sys-long-sessions.sql`, `07-create-sys-short-sessions.sql` from the bootstrap list (and the MySQL equivalents).
4. **D2.1** `sys_tenant`: add `brand`, `theme JSONB`, `active`; keep `host` PK and `id UNIQUE NOT NULL`.
5. **D2.2** Add `sys_host_slug` + FK + slug check.
6. **D2.3** Add the platform tenant (`id = 1`, `host = platform.internal`) and the admin IdP row.
7. **D2.4** Add `sys_role`, `sys_role_map`, `sys_key_version`.
8. **D2.5** Add cycle/depth validation in the admin API (not only in SQL).
9. **D2.6** `sys_sitemap`: add `hidden`, `required_role_id`, the `CHECK`, and index `(tenant_id, hidden)`.
10. **D2.7** `sys_filemap`: add `required_role_id` and the `src` prefix check.
11. **D2.8** Add FK constraints for `jwt_secret`, `oidc_client_secret`, `session_secret` → `sys_token_map(id)`.
12. **D2.9** Update `docs/01`, `docs/02`, `docs/04`, and `architecture.md` (no `tenants.toml`).

`99-create-indexes.sql` gains:

```sql
CREATE INDEX IF NOT EXISTS idx_sys_host_slug_slug  ON sys_host_slug(slug);
CREATE INDEX IF NOT EXISTS idx_sys_role_tenant      ON sys_role(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_role_map_tenant  ON sys_role_map(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_sitemap_hidden    ON sys_sitemap(tenant_id, hidden);
CREATE INDEX IF NOT EXISTS idx_sys_filemap_tenant   ON sys_filemap(tenant_id);
```

## 11. Runbook

- **Add a tenant:** insert `sys_tenant` (choose an unused `id`), insert `sys_host_slug`, add `sys_oidc`/`sys_role`/`sys_role_map` as needed, then run the bundle exporter and reload the runtime. A new **slug** also needs a backend restart because routes are built at startup.
- **Add a host:** normally a redirect at the edge; only add a tenant row when it is a distinct site. Then export + reload.
- **Hide a page:** insert/update `sys_sitemap` with `hidden = TRUE` and `required_role_id`, export the bundle, and flush the edge cache. The URL is then excluded from `sitemap.xml` and blocked by the edge rule.
- **Map images:** manage `sys_filemap` rows through the admin API (all mutations trigger a bundle export; no frontend release is needed). Requires `file:read` / `file:write` on the admin role.
  - `GET /api/admin/v1/tenants/{id}/files[?prefix=/products/]` — list rows (`src`, `dest`, `mode`, `required_role_id`).
  - `PUT /api/admin/v1/tenants/{id}/files` — replace the whole filemap; each entry accepts `src`, `dest`, optional `mode` (`s3` default, or `redirect`) and `required_role_id`.
  - `PUT /api/admin/v1/tenants/{id}/files/{path:.*}` with `Content-Type: image/webp|jpeg|png|avif|gif` — upload bytes to S3 (≤ 8 MB) and upsert an exact `mode=s3` row. The object key is derived from an existing `s3` prefix rule for `src` (the key never comes from the request), so register `/products/ → petverse/catalog/` first. Returns `{ url, mode, dest, etag }`.
  - `PUT /api/admin/v1/tenants/{id}/files/{path:.*}` with `Content-Type: application/json` body `{ "mode": "redirect", "url": "https://…" }` — upsert an exact `mode=redirect` row. The URL must be `http(s)`, have no userinfo, and target a public host (no loopback/private/link-local). Optional `IMAGE_REDIRECT_HOSTS` (comma-separated) restricts allowed hosts further.
  - `DELETE /api/admin/v1/tenants/{id}/files/{path:.*}` — delete the row and, for `mode=s3`, the S3 object.
  - Exact rows beat prefix rules: an exact `src` maps to the stored key/redirect, so changing one image never affects siblings. Use `mode=redirect` to point an image at an external URL without storing bytes; redirects cache for 300 s.
- **Rotate a secret:** update `sys_token_map` through the admin API (encrypt before writing), then export the bundle so the edge/runtime pick up the new value.
- **Disable a tenant:** set `sys_tenant.active = FALSE`, export, reload. The host disappears from the bundle and returns `404`.
