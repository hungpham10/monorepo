# Legacy → Current Migration: Why and How

This document explains why the repository still contains older SQL/seed data, what the
current bootstrap scripts change, which repairs are automatic and which require a human
data decision, and how to verify/apply the migration safely.

The canonical target is **PostgreSQL** (`docs/05-database.md`). MySQL DDL in
`sql/mysql/` is kept for local/legacy setups; differences are noted at the end.
Legacy `wms_*`, `sys_streams`, `sys_sinks`, and `sys_link_streams_to_sinks` are out of
scope and are left untouched by these bootstraps.

## 1. Why a migration is needed

Many databases were created by older `algorithm/sql` bootstraps or earlier Track A
schemas. The current backend/admin code assumes the target invariants in `docs/05`:
stable tenant ids, `tenant_id NOT NULL`, vault secret references, RBAC/role maps,
sitemap hidden/role rules, image filemap modes, `TIMESTAMPTZ` OHCL data, and the
canonical bank-interest table.

The SQL under `sql/postgres/*.sql` and `sql/mysql/*.sql` is therefore both:

- a **fresh-install bootstrap** for empty databases, and
- an **idempotent upgrade** for existing databases created by older SQL.

The new scripts do not assume a clean database. They create missing objects, backfill
safe defaults, deduplicate deterministically, and fail fast when a row has no safe
automatic repair. This lets an existing production database adopt the new schema
without restoring a fresh dump.

The main reasons the old data cannot simply be used as-is:

- Tenant ids were not unique in some legacy databases, while every child table and the
  vault AAD uses `tenant_id`.
- `tenant_id` was nullable in several admin tables, but the vault AAD is
  `<tenant_id>:<service>`; a NULL tenant is ambiguous/unusable.
- OIDC rows had no reliable identity/unique key, and secret columns could reference
  missing token rows.
- `sys_sitemap`/`sys_filemap` were missing new columns/constraints, and filemap `src`
  values could be relative instead of root-relative.
- OHCL price data used naive timestamps and legacy partition names/triggers; the bank
  interest table had a different grain/columns from the canonical table.
- Seed files assume clean development ids and must not be allowed to rewrite production
  tenants/OIDC rows.
- Older databases have no per-tenant HTML cache TTL; current nginx/Astro caching reads
  `sys_tenant.static_cache_ttl_secs` through the bundle (seconds, `0` = `no-store`,
  default `60`, max `604800`) and the current deployment policy is lazycat/petverse
  `86400`s (1 day) and findaily `1800`s (30 minutes).

## 2. Legacy shape vs current target

| Area | Legacy shape | Why current code needs the target | Migration behavior |
|---|---|---|---|
| `sys_tenant` | Often only `host`, `id`, inline JWT/OIDC columns; no `brand`/`theme`/`active`/`static_cache_ttl_secs`; no `UNIQUE(id)` | Every child table and the vault uses `tenant_id`; platform tenant must be `id=1`; one host = one id; per-tenant HTML cache TTL is exported via bundle | Add `brand`, `theme JSONB`, `active`, `static_cache_ttl_secs INTEGER NOT NULL DEFAULT 60`; backfill defaults (`static_cache_ttl_secs=60`); add `uq_sys_tenant_id`; **duplicate ids fail fast** |
| `sys_host_slug` | Migration creates the table but may have no rows for existing tenants | Exporter requires exactly one slug per host; MVP slug is the first DNS label | Backfill missing rows from `sys_tenant.host` first label (`findaily.vn` → `findaily`), preserve existing slugs; fail on invalid/reserved labels |
| `sys_oidc` | No reliable identity/unique key; possible NULL/duplicate ids; missing tenant FK | Exporter/admin look up `(tenant_id, name)`; secret columns reference `sys_token_map` | Add identity if missing, set sequence, dedupe `(tenant_id, name)` keep highest id, add unique + FK; NULL ids/orphans fail fast |
| `sys_token_map` | Nullable `tenant_id` in some schemas | Vault AAD and unique `(tenant_id, service)` require a tenant | Backfill impossible by policy: **NULL tenant_id fails fast**; then `NOT NULL` + unique |
| Secret columns (`jwt_secret`, `oidc_client_secret`, `session_secret`) | Could point to missing token ids | Foreign keys enforce integrity; `ON DELETE SET NULL` | Clear dangling refs, then add FKs → `sys_token_map(id)` |
| `sys_api_map` / `sys_table_map` / `sys_database_map` | Nullable columns, missing defaults/FKs/unique | Dynamic API/table/database registries need tenant/table integrity | Backfill `mode=0`, `parser=[]`, `backend=0`, `schema={"columns":[]}`, `name/title/language=''`; add NOT NULL/FKs/unique; NULL/orphans fail fast |
| `sys_articlemap` | Nullable columns, missing unique/FK | Article lookup by `(tenant_id, loc)` | Backfill text defaults, dedupe keep highest id, add unique + FK |
| `sys_sitemap` | Nullable `loc`/`freq`/`priority`; no `hidden`, `required_role_id`, unique, FK, or check | Sitemap export, hidden-page protection, and required-role enforcement need complete rows | Backfill `hidden=false`, `freq='weekly'`, `priority=0.5`; set NOT NULL; add unique/FK/check; hidden rows without a role fail fast |
| `sys_filemap` | Nullable tenant, no `mode`/`required_role_id`/checks/unique; relative `src`; sometimes wide `VARCHAR(2048)` | Image resolution needs absolute paths, exact-vs-prefix rules, S3/redirect modes, and role protection | Normalize `src` to start with `/`; backfill `mode='s3'`; set NOT NULL; dedupe `(tenant_id, src)` keep highest id; add unique/FK/checks; **preserve legacy width** |
| `ohcl_products` / `ohcl_product_anchors` | Missing `stored`; possible duplicate `(store, symbol)` anchors | Investing queries rely on `stored` and one anchor per store/symbol | Add/backfill `stored=false`; dedupe anchors keep highest id/scope; add unique |
| `ohcl_price_history` | Naive `timestamp` (no timezone), legacy `_yYYYYmMM` partitions/triggers | New code expects `TIMESTAMPTZ` and stable partition/trigger behavior | Rebuild parent/partitions to `TIMESTAMPTZ` (UTC), preserve bounds/rows/ids/sequence, rename children back, reattach triggers; pre-create current + next 12 months |
| `ohcl_bank_interest_rate` | Old `id`/`tenant_id`/`1_month`..`12_month` shape (sometimes added `bank`, no `channel`) | Canonical table is `bank, channel, rate_1..rate_12` with PK `(bank, channel)` | Rename old table to `ohcl_bank_interest_rate_legacy`; create canonical empty; **no data migration** |
| Search/UI/catalog tables | Older/newer partial schemas | Backend bundle/export/search needs versioned docs/meta, UI screens, indexes | `06`/`07` create missing tables/indexes; they are not used to repair old business rows |

## 3. Automatic repairs vs manual decisions

### Automatic / idempotent repairs

These are safe because they either add missing structure, apply a documented default,
or remove exact duplicates with a deterministic winner:

- Add missing columns, constraints, unique indexes, and triggers when absent.
- Backfill documented defaults before setting `NOT NULL`:
  - `brand=''`, `theme='{}'`, `active=true`, `static_cache_ttl_secs=60`
  - `hidden=false`, `freq='weekly'`, `priority=0.5`
  - `mode='s3'`, `parser=[]`, `backend=0`, `schema={"columns":[]}`
  - `name/title/language=''`, `stored=false`
- Backfill missing `sys_host_slug` rows from `sys_tenant.host` using the first DNS
  label (`findaily.vn` → `findaily`), preserving any existing slug. Fail if the
  derived label is empty/invalid or reserved (`admin`, `api`, `img`, etc.).
- Prefix `sys_filemap.src` with `/` when missing. This is a safe path repair:
  relative legacy paths are treated as root-relative; no redirect/S3 destination is
  changed.
- Deduplicate exact duplicates and keep the **highest id** (or highest id/scope for
  anchors), logging a `NOTICE`. Affected: `sys_oidc` on `(tenant_id, name)`,
  `sys_filemap` on `(tenant_id, src)`, `sys_articlemap` on `(tenant_id, loc)`,
  `ohcl_product_anchors` on `(store, symbol)`.
- Clear secret columns that point to missing `sys_token_map` rows before adding FKs.
- Advance identity sequences to `MAX(id)` after manual-id inserts/rebuilds.
- Rename the legacy OHCL bank table to `ohcl_bank_interest_rate_legacy` without copying
  rows.
- Rebuild `ohcl_price_history` when its timestamp column is still naive, converting
  values with `AT TIME ZONE 'UTC'` and preserving partition bounds, rows, ids, and the
  sequence.

### Fail fast / manual data decisions

These are deliberately **not** auto-fixed because a guess could misassign tenants,
secrets, pages, or prices:

- **Duplicate `sys_tenant.id`.** The old database may contain multiple hosts sharing an
  id. Renumbering only the `sys_tenant` row leaves child rows pointing at the wrong
  tenant, and it is often ambiguous which host owns which rows. Stop, decide ownership,
  renumber the tenant and **all** relevant `tenant_id` rows, then rerun. For token
  rows, remember the vault AAD is `<tenant_id>:<service>`: changing `tenant_id`
  invalidates the ciphertext unless tokens are decrypted/re-encrypted with the new AAD
  (and `MASTER_KEY`). The production snapshot has `findaily.vn` and
  `lighttrading.pp.ua` both at `id=1`; `03` fails with
  `sys_tenant.id has 1 duplicate value(s)`. `02-remove-old-uat-tenant.sql` handles the
  confirmed old-UAT case: it deletes only the `lighttrading.pp.ua` tenant row, keeps
  `findaily.vn` at id 1, and leaves every `tenant_id=1` row/token untouched.
- **Platform tenant id conflict.** Current code/auth expects platform tenant `id=1`,
  host `platform.internal`. If `id=1` is occupied by a real tenant (for example
  findaily.vn), `49-init-platform-tenant.sql` fails fast with an explicit error instead
  of silently skipping platform seeding or rewriting an existing tenant's OIDC/role
  rows. Do not work around this by moving findaily's `tenant_id=1` rows without
  re-encrypting tokens (AAD changes). Since production uses the admin platform tenant, this is the remaining blocker if platform must be id1. Choose one: platform on a different id with
  backend/config support, a token re-encryption run, or an explicit product decision
  that production does not use the platform tenant.
- **NULL `tenant_id`** in `sys_token_map`, `sys_sitemap`, `sys_filemap`,
  `sys_api_map`, `sys_table_map`, `sys_database_map`, or `sys_articlemap`: no safe
  tenant can be inferred; fail fast.
- **Orphan FKs / missing referenced rows** in OIDC, API/table/database maps, article
  maps, secret columns, or `sys_database_map.table_id`: resolve or delete the orphan
  deliberately; the migration will not guess.
- **Hidden sitemap rows without `required_role_id`**: the target invariant is
  `hidden = TRUE ⇒ required_role_id IS NOT NULL`. Set a role or set `hidden=false`
  explicitly.
- **Invalid filemap rules**: `src` not starting with `/` after normalization, containing
  `..`, non-`s3` prefix rules, or `redirect` destinations that are not `http(s)://`.
  These can expose or misroute images; fix the data.
- **Duplicates that block a unique constraint and have no documented dedupe rule**
  (for example `sys_sitemap` duplicates on PostgreSQL). Resolve them manually; MySQL
  `04` does dedupe sitemap rows, but PostgreSQL does not.
- **Rebuild preconditions**: `ohcl_price_history__mig` already exists, or the legacy
  bank table has already been renamed to `_legacy` while the canonical table is still
  missing. These indicate a partial/parallel migration; stop and inspect.
- **Out-of-range cache TTL** (`static_cache_ttl_secs < 0` or `> 604800`): `03` only
  applies the safe default `60` and `NOT NULL`; it does not silently clamp existing
  non-null values. The admin PUT API validates `0..=604800` and bundle validation
  rejects larger values, so fix offending rows manually before deploying/exporting.

## 4. Order, idempotency, and deployment

### Script order

Postgres release flow (`scripts/release.sh`):

1. Top-level schema files, sorted: `00-create-update-trigger-function.sql`,
   `02-remove-old-uat-tenant.sql`, `03-create-tables-of-sys.sql`,
   `04-create-sys-sitemap-filemap.sql`,
   `05-create-sys-api-table-database-article.sql`, `06-create-search-storage.sql`,
   `07-create-ui.sql`, `08-create-ohcl-tables.sql`,
   `49-init-platform-tenant.sql`, `54-extend-sys-filemap.sql`,
   `99-create-indexes.sql`.
2. Environment-specific files in `sql/postgres/${APP_ENV}/`.

`49-init-platform-tenant.sql` seeds the platform tenant/id 1, slug, RBAC roles/maps,
and admin OIDC for multi-tenant/dev environments. `50-init-tenant.sql` through
`53-seed-findaily-sample.sql` are **dev-only** bootstrap seeds.
`scripts/release.sh` skips `50–53` when `APP_ENV != dev`, and skips `49` on `APP_ENV=prod`
by default because this deployment has no domain separation/platform tenant; set
`PLATFORM_TENANT_ENABLED=1` for a multi-tenant production that needs platform id 1.
`50` also has a production-host guard for manual top-level runs.
`02-remove-old-uat-tenant.sql` is the one-off/idempotent removal of the known old
UAT `lighttrading.pp.ua` tenant row; run it before `03` on the affected production
database. It is a no-op on fresh/dev databases or when the tenant is already gone.
`03` must run before `08` because `08` creates `ohcl_pine_builtin` with an FK to
`sys_tenant(id)`; `sys_tenant.id` must therefore already be unique by then.

MySQL has no top-level `50–53` seeds; it runs its schema files (`03`–`08`, `54`) and then
`sql/mysql/${APP_ENV}/` seeds.

### Why it is idempotent

The scripts use `CREATE IF NOT EXISTS`, `ADD COLUMN IF NOT EXISTS`, existence checks
for constraints/indexes/triggers, backfill-then-constrain ordering, deterministic
dedupe, and sequence resets. Re-running should produce notices/no structural changes and
no data loss. The second pass is part of verification: it catches assumptions that only
hold on a fresh database.

Each file runs with `ON_ERROR_STOP=1`; the `08` rebuild DO block is atomic, but the file
as a whole is not one transaction. Take a backup/snapshot before applying to production.

### Production deployment note

This production has decided **not to use a platform tenant** because domain separation
does not apply. `release.sh` therefore skips `49-init-platform-tenant.sql` for
`APP_ENV=prod` unless `PLATFORM_TENANT_ENABLED=1`. The old UAT `lighttrading.pp.ua`
is removed by `02-remove-old-uat-tenant.sql`; `findaily.vn` remains id 1 and all
`tenant_id=1` data stays with it. Run `00`, `02` (no-op if the old UAT tenant is
already gone), `03–08`, `54`, `99` in order; `49` and `50–53` are skipped for
non-dev/prod. The old `prod/` placeholder tenant seed (`opsense.example.com` id 3) was
deleted so production cannot create a phantom tenant. `prod/51-seed-admin-rbac.sql`
then seeds the admin role/maps for `findaily.vn` id 1 (no platform tenant row); it
does not insert the admin OIDC. If a multi-tenant/platform
tenant is required later, enable `PLATFORM_TENANT_ENABLED=1` and resolve the
id1/platform/token question first.

**Per-tenant HTML cache TTL after migration:** `03` adds
`sys_tenant.static_cache_ttl_secs INTEGER NOT NULL DEFAULT 60` (MySQL `INT`) and
backfills any `NULL` to `60`, so existing production tenants (`findaily.vn` id 1 and
`lazycatpetshop.pp.ua` id 2) start at `60`s until configured. Apply the desired policy
after `03` (Admin API `PUT /api/admin/v1/tenants/{id}`, or SQL), then regenerate the
bundle and clear stale nginx cache:

```sql
UPDATE sys_tenant SET static_cache_ttl_secs = 1800 WHERE id = 1;  -- findaily.vn
UPDATE sys_tenant SET static_cache_ttl_secs = 86400 WHERE id = 2; -- lazycatpetshop.pp.ua
```

Use `backend bundle generate` (the Admin API triggers export automatically) and purge
old HTML cache / recreate the web container so the new TTL takes effect. `/search`,
`/api/*`, GraphQL, and protected routes remain `no-store`/bypass regardless of TTL.

## 5. Seeds and environments

- `49-init-platform-tenant.sql`: creates the platform tenant/id 1, slug, RBAC
  roles/maps, and admin OIDC for multi-tenant/dev environments. It does not insert the
  dev marker or dev tokens; production should replace the placeholder admin OIDC with
  the real IdP via the admin API/env. `release.sh` skips this file on `APP_ENV=prod`
  by default for this no-platform-tenant deployment; `prod/51-seed-admin-rbac.sql`
  supplies the RBAC roles/maps for id 1 in that case.
- `sql/postgres/prod/51-seed-admin-rbac.sql`: production-only RBAC seed. It inserts
  the `admin` and `*` roles plus the `roles` claim maps for tenant id 1
  (`findaily.vn`) that `49` would create, without inserting a platform tenant row.
  It is idempotent, does not insert an OIDC (configure the real IdP separately), and
  refuses to run if id 1 is neither `findaily.vn` nor `platform.internal`.
- `50-init-tenant.sql`: **dev-only** seed for `petverse.local` (id 2) and
  `petverse.vn` (id 3), dev site/filemap/OIDC, dev tokens, and the dev marker. It
  seeds `static_cache_ttl_secs = 86400` for both petverse hosts. It
  skips everything when production hosts are present or the dev ids are occupied, and
  does not seed the platform tenant (use `49`). It syncs sequences, uses natural keys
  for OIDC/token links so it never points an OIDC at another tenant's token, and does
  not insert the dev marker when the dev tenant is not seeded.
- `51-seed-catalog.sql`: dev catalog for tenant 2 (`petverse.local`); skips if tenant 2
  already has an active catalog version.
- `52-seed-findaily.sql`: dev `findaily.local` id 4, seeded with
  `static_cache_ttl_secs = 1800`, sitemap/API/UI seed for investing.
- `53-seed-findaily-sample.sql`: sample stores/locations/symbols/prices/bank rates,
  including `DELETE` + re-insert for sample symbol ids `99001–99006`; explicitly not
  for production. Its marker gate prevents it from running when `50` did not seed the
  dev tenant.
- `sql/postgres/uat/50-init-tenant.sql` seeds the UAT tenant
  `uat.opsense.internal` with a placeholder token and slug; it is idempotent. The old
  `prod/` placeholder tenant (`opsense.example.com`, id 3) was deleted from Postgres
  and MySQL: production does not use a tenant and must not create a phantom one.

The dev marker is `sys_key_version.id=1` with
`key_hash='dev-master-key-hash-placeholder'`. It is intentionally a dev fixture marker,
not a vault key.

## 6. OHCL specifics

### `ohcl_price_history`

PostgreSQL cannot alter the partition key column type in place, so `08` rebuilds the
parent and partitions when `created_at` is still `timestamp without time zone`:

1. Create `ohcl_price_history__mig` as a `TIMESTAMPTZ` partitioned table.
2. Create replacement children from the old bounds (including a `DEFAULT` partition if
   present) and copy rows with `created_at/updated_at AT TIME ZONE 'UTC'`.
3. Reset the identity sequence to `MAX(id)`.
4. Drop the old parent, rename the new table, rename children back to their original
   names, and reattach the partition/updated_at triggers.
5. Convert other top-level OHCL timestamp columns to `TIMESTAMPTZ` using UTC.

Assumptions/notes:

- Legacy naive timestamps are interpreted as **UTC**. If a legacy database stored local
  time, this migration would shift values; validate before applying.
- Rows, partition bounds (including `DEFAULT`), ids, and the sequence are preserved.
  This was verified on a snapshot with 537,606 rows and 12 legacy partitions (plus the
  precreated future partitions).
- `08` pre-creates the current month and the next 12 months as `_pYYYYMM` partitions
  (recognizing existing `_yYYYYmMM` partitions). PostgreSQL routes an INSERT before a
  parent `BEFORE ROW` trigger can create a missing partition, so future inserts need a
  pre-existing partition. Beyond the 12-month window, run a maintenance step/manual
  `CREATE TABLE ... PARTITION OF` before writing that month.
- The trigger recognizes both new `_pYYYYMM` and legacy `_yYYYYmMM` names so it does
  not create an overlapping partition.

### Bank interest rate

The legacy table has a different grain/columns from the canonical table and the
production table is not used by current code. `08` renames it to
`ohcl_bank_interest_rate_legacy` and creates the canonical `(bank, channel, rate_1..rate_12)`
table empty. No rows are copied because a mapping would require assumptions (for
example which legacy row/bank/channel a monthly value belongs to). Keep `_legacy` for
audit; migrate manually only if there is a verified business mapping.

## 7. Verification and rollout

Suggested checks after a full pass (twice) and after `prod/` seeds twice:

```sql
-- No duplicate tenant ids
SELECT count(*) FROM (SELECT id FROM sys_tenant GROUP BY id HAVING count(*) > 1) x;

-- Filemap paths are root-relative; width preserved on legacy schemas
SELECT count(*) FROM sys_filemap WHERE src NOT LIKE '/%' OR src LIKE '%..%';
SELECT column_name, character_maximum_length
FROM information_schema.columns
WHERE table_name = 'sys_filemap' AND column_name IN ('src', 'dest');

-- Every tenant has exactly one slug (backfilled from the host's first label)
SELECT count(*) AS tenants_without_slug
FROM sys_tenant t
LEFT JOIN sys_host_slug s ON s.host = t.host
WHERE s.host IS NULL;

SELECT host, count(*) AS slug_rows
FROM sys_host_slug
GROUP BY host
HAVING count(*) > 1;

-- OHCL timestamps/partitions/triggers
SELECT count(*) FROM ohcl_price_history;
SELECT count(*) FROM pg_class c JOIN pg_inherits i ON i.inhrelid = c.oid
WHERE i.inhparent = 'ohcl_price_history'::regclass;
SELECT count(DISTINCT c.relname)
FROM pg_class c JOIN pg_inherits i ON i.inhrelid = c.oid
JOIN pg_trigger t ON t.tgrelid = c.oid AND NOT t.tgisinternal
WHERE i.inhparent = 'ohcl_price_history'::regclass
  AND t.tgname = 'trg_' || c.relname || '_updated_at';

-- Bank table split
SELECT to_regclass('ohcl_bank_interest_rate_legacy') IS NOT NULL AS legacy_exists,
       (SELECT count(*) FROM ohcl_bank_interest_rate) AS canonical_rows;

-- Per-tenant HTML cache TTL column/default/backfill and values
SELECT column_name, data_type, column_default, is_nullable
FROM information_schema.columns
WHERE table_name = 'sys_tenant' AND column_name = 'static_cache_ttl_secs';
SELECT count(*) AS invalid_ttl_rows
FROM sys_tenant
WHERE static_cache_ttl_secs IS NULL
   OR static_cache_ttl_secs < 0 OR static_cache_ttl_secs > 604800;
SELECT id, host, active, static_cache_ttl_secs
FROM sys_tenant ORDER BY id;
```

Recommended rollout:

1. Take a backup/`pg_dump` snapshot (or restore a clone for rehearsal).
2. Run the schema files once, then a second time; inspect `NOTICE`/`ERROR` and confirm
   the second pass makes no unintended changes.
3. Run the `uat` env seed twice if used (production has no tenant seed).
4. Verify counts, constraints, indexes, triggers, partition bounds,
   `sys_tenant.static_cache_ttl_secs` column/default/values, and that dev fixtures
   are absent on production.
5. Deploy the application/backend that expects the new invariants.
6. Configure per-tenant cache TTL (new Admin API or SQL, see §4 production
   deployment note) if existing rows should not stay at the default `60`s; regenerate
   the bundle with `backend bundle generate` (Admin API PUT triggers export) and clear
   old HTML cache/recreate the web container so the new TTL takes effect.
7. Keep the backup until the new schema/app has been stable. DDL is not fully
   reversible file-by-file; restore from backup for a true rollback.

### Implementation status

- Added `sql/postgres/49-init-platform-tenant.sql` (platform tenant/roles/slug/admin
  OIDC; all environments).
- Split `50-init-tenant.sql` into a dev-only seed (dev site, dev tokens, dev marker)
  with a production-host guard; removed platform seeding from `50`.
- Updated `scripts/release.sh` to skip top-level `50–53` when `APP_ENV != dev` and
  to skip `49` on `APP_ENV=prod` unless `PLATFORM_TENANT_ENABLED=1`; it still runs
  the env-specific seed.
- Deleted the placeholder `prod/` tenant seeds (`opsense.example.com`, id 3) from
  Postgres and MySQL so production cannot create a phantom tenant or fake token.
- Added `sql/postgres/prod/51-seed-admin-rbac.sql`: seeds the admin RBAC roles/maps
  for `findaily.vn` id 1 when `49` is skipped on prod, without creating a platform
  tenant or admin OIDC.
- Mirrored the dev-only `50` in `sql/postgres/dev/50-init-tenant.sql`.
- Added `02-remove-old-uat-tenant.sql`: deletes the old UAT `lighttrading.pp.ua`
  tenant row, keeps findaily at id 1, and leaves every `tenant_id=1` row/token
  untouched (token AAD stays valid). Idempotent/no-op.
- Added `sql/postgres/prod/52-seed-findaily-api-map.sql`: production-only idempotent
  seed for the findaily.vn SimpleFX WS→SSE `sys_api_map` row (`stream` config) and
  sequence upkeep. It inserts the row only when missing, fills `url`/`parser` when
  empty, fills `stream` when null, and refuses to run without an active
  `findaily.vn` tenant. `scripts/release.sh` runs it for `APP_ENV=prod` after the
  top-level schema files; it was verified by running twice on a scratch clone
  (one row per `(tenant_id, name, mode)`). `docs/12-production-rollout.md` records
  the manual backup/preflight/schema/deploy/smoke/rollback checklist for v1.0.39
  and explicitly avoids `release.sh`/automatic image schema init.
- Added `sys_tenant.static_cache_ttl_secs` reconciliation in
  `sql/postgres/03-create-tables-of-sys.sql` and `sql/mysql/03-create-tables-of-sys.sql`
  (`NOT NULL DEFAULT 60`, NULL backfill to `60`); dev seeds in `50` / `dev/50`
  (`86400` for petverse hosts) and `52` (`1800` for `findaily.local`) set the policy
  values. Bundle export/validation and admin tenant list/get/put expose and validate
  `0..=604800`; Astro middleware emits per-tenant `Cache-Control`/`X-Accel-Expires`
  and nginx uses tenant-host-isolated HTML cache with bypass for `/search`, `/api/*`,
  GraphQL, and protected routes. Live lazycat-test verification: petverse
  `max-age=86400` and findaily `max-age=1800`, both `MISS → HIT`; `/search`
  `no-store`/`BYPASS`. Production was not modified by that test; its existing rows
  will default to `60` after `03` and must be configured separately.
- `03` backfills missing `sys_host_slug` rows (Postgres DO block, MySQL procedure)
  from the host's first DNS label, preserving custom slugs; prod/uat/dev env seeds
  add slugs for tenants they create.
- `08` reconciles duplicate `ohcl_product_anchors` rows on `(store, symbol)` by
  keeping the highest id/scope and adding the unique constraint; the production
  snapshot had one tied duplicate (id 93/scope 2 vs 93/scope 4), so one row is
  removed deterministically. It also renames any legacy `ohcl_bank_interest_rate`
  to `ohcl_bank_interest_rate_legacy` (the snapshot copy was empty) and creates the
  new table, and ensures the current and next 12 monthly partitions exist, so the
  Dec 2026 snapshot gains 12 empty 2027 partitions while all 12 existing 2026
  partitions keep their bounds and row counts.

### Verification matrix

| Scenario | Result |
|---|---|
| Exact production snapshot | Fails fast at `03` on duplicate `sys_tenant.id`. |
| Exact snapshot + `02-remove-old-uat-tenant.sql` | `02` removes `lighttrading.pp.ua`, keeps findaily id 1 and all `tenant_id=1` rows/tokens unchanged; `03–08`/`54`/`99` pass twice; `release.sh` skips `49`/`50–53` and the old `prod/` tenant seed on `APP_ENV=prod`; tenants are exactly `1:findaily.vn` and `2:lazycatpetshop.pp.ua`; no platform/opsense/dev rows; 537,606 OHCL rows preserved and all 12 existing 2026 partitions/bounds intact (`08` adds 12 empty forward 2027 partitions, 24 total) with triggers; missing host slugs backfilled. |
| Legacy `ohcl_product_anchors` duplicate | One `(store=22, symbol=2)` duplicate has ids tied at 93 (scope 2 older, scope 4 newer); `08` deterministically keeps the higher id/scope (scope 4) and removes the scope 2 row (38 -> 37), then adds `unique_store_symbol_anchor`. |
| Live production (pre-schema backup + two passes + RBAC seed) | `02` no-op; `00`/`03–08`/`54`/`99` pass twice; `prod/51-seed-admin-rbac.sql` seeds 2 roles/admin maps for tenant 1. Tenants are exactly `1:findaily.vn`, `2:lazycatpetshop.pp.ua`; 538,154 OHCL rows (548 more than the snapshot) with per-2026 partition counts identical to the pre-schema backup; 24 partitions/49 triggers; anchors 37 with 0 duplicate groups; `ohcl_bank_interest_rate` renamed to `_legacy` (0 rows) and the new table empty; no platform/opsense/lighttrading/dev rows; `uq_sys_tenant_id` and 11 FKs present. |
| Production seed v1.0.39 (`prod/52-seed-findaily-api-map.sql`) | On a scratch clone with an active `findaily.vn` tenant, the seed inserts the SimpleFX WS→SSE row with non-null `stream`; a second run leaves one row per `(tenant_id, name, mode)` and advances the sequence. Without `findaily.vn` it raises an explicit refusal instead of writing to another tenant. |
| Duplicate-only manual fix (lighttrading id 3, findaily still id 1, no `02`) | Passes `03–08`, then fails fast at `49` because platform `id=1` is occupied. |
| Fully renumbered clone + release-style run (schema `00–08/49/54/99`, skip `50–53`) | Passes twice; platform tenant/roles/admin OIDC seeded; no dev token/marker/fixtures; 537,606 rows preserved; 12 existing 2026 partitions intact plus 12 empty forward 2027 partitions (24 total) with 49 triggers; missing host slugs backfilled (`findaily`, `lazycatpetshop`, `lighttrading`, `platform`). |
| Fully renumbered clone + all top-level scripts twice | Passes twice; `50` detects production hosts and skips dev fixtures; `51–53` no-op; no dev data. |
| Fresh Postgres dev DB + all top-level twice + `dev/` env twice | Passes; platform/petverse.local/petverse.vn/findaily.local seeded; OIDC/token links correct; marker present; 42 sample price rows (idempotent); every tenant has exactly one slug. |
| MySQL fresh DB + env seeds twice; legacy `sys_filemap` fixture + `04`/`54` twice | Passes; `VARCHAR(2048)` width preserved; relative `src` normalized; duplicate keep-highest-id; constraints/indexes re-added; `03` backfills missing host slugs and preserves a custom slug. |
| Simulated naive `ohcl_price_history` rebuild | Preserves 537,606 rows/24 partitions and triggers; second `08` run idempotent. |
| Dev/lazycat-test cache TTL (DB + bundle) | `petverse.local`/`petverse.vn` `86400`s and `findaily.local` `1800`s; live headers show matching `max-age`, home `MISS → HIT`, `/search` `no-store`/`BYPASS`; production left at default `60` until configured. |

These are the results from the local PostgreSQL 17 production-snapshot rehearsal,
MySQL fixtures, and the live production rollout recorded above; they are not a
substitute for a future backup/rollout check.

## 8. Out of scope

- `wms_*`, `sys_streams`, `sys_sinks`, `sys_link_streams_to_sinks`: legacy tables left
  untouched for a separate plan/PR.
- Removed session/device-code tables (`sys_device_code`, `sys_long_sessions`,
  `sys_short_sessions`) are not part of the current schema.
- This document does not replace `docs/05-database.md` (schema/invariants) or
  `docs/06-tenant-bundle.md` (export/runtime behavior).

## 9. Related docs

- `docs/05-database.md` — target schema, invariants, migration checklist.
- `docs/06-tenant-bundle.md` — what the exporter reads from these tables, including
  `tenant.static_cache_ttl_secs` and the cache TTL policy note.
- `docs/09-search-architecture.md` — catalog/search tables created by `06`.
- `scripts/release.sh` — top-level schema + env seed execution; skips `50–53` for
  non-dev environments and skips `49` on `APP_ENV=prod` unless
  `PLATFORM_TENANT_ENABLED=1`.
- `sql/postgres/*.sql`, `sql/mysql/*.sql` — the actual idempotent scripts
  (`49-init-platform-tenant.sql`, `50-init-tenant.sql`, `54-extend-sys-filemap.sql`).
- `docs/12-production-rollout.md` — manual-only v1.0.39
  backup/preflight/schema/deploy/smoke/rollback checklist (no `release.sh`),
  including the new `prod/52-seed-findaily-api-map.sql`.
