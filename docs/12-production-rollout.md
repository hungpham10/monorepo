# Production rollout runbook — manual (no release.sh)

Scope: update the production PostgreSQL database for mono `v1.0.39` and deploy the
matching app image, without invoking `scripts/release.sh` or relying on image
startup `prepare`.

This runbook is for the Aiven PostgreSQL instance used by the findaily.vn
production deployment:

```
postgresql://avnadmin:<PASSWORD>@pg-19733231-hung0913208-b04c.f.aivencloud.com:10540/defaultdb?sslmode=require
```

Do not put the password in git, shell history, or tickets. Use a secret manager
or a protected shell variable. This document deliberately omits the password.

**Production changes require a verified backup and explicit owner approval.**
Do not start with the database changes until both are true.

## 0. Preconditions

- psql/pg_dump client version >= production PostgreSQL server version.
- The machine running psql can reach the Aiven host and is allowed by Aiven's
  IP allowlist. If connection times out/refused, check Aiven → service →
  IP allowlist / network access before changing anything.
- Run from a checkout of commit `6fd4c50` (or copy these files):
  - `sql/postgres/03-create-tables-of-sys.sql`
  - `sql/postgres/05-create-sys-api-table-database-article.sql`
  - `sql/postgres/08-create-ohcl-tables.sql`
  - `sql/postgres/prod/52-seed-findaily-api-map.sql`
- `v1.0.39` contains the first two schema/behavior changes but **not** the new
  `prod/52-seed-findaily-api-map.sql`. Use `main@6fd4c50` for the seed, or apply
  the seed manually from a copy.
- Prefer a low-traffic window. `08` is idempotent but can touch OHCL indexes,
  triggers, and partitions; pause the ingest/producer if practical.
- Decide how the app deploy will avoid automatic schema/seed execution. If the
  image's entrypoint still sees `POSTGRES_HOST`/`MYSQL_HOST` and
  `DISABLE_AUTO_INIT_DATABASE != true`, it may run `prepare`/schema on startup.
  Since this runbook applies the SQL manually, set
  `DISABLE_AUTO_INIT_DATABASE=true` for the deploy (or otherwise disable that
  auto-init path) so `release.sh` is not run unexpectedly. The manual steps
  below are the source of truth.

## 1. Set the connection safely

Use a URL like the one above with the real password from your secret manager.
For example:

```bash
read -rsp 'Aiven password: ' AIVEN_PASSWORD; echo
export DB_DSN="postgresql://avnadmin:${AIVEN_PASSWORD}@pg-19733231-hung0913208-b04c.f.aivencloud.com:10540/defaultdb?sslmode=require"
```

`DB_DSN` is the same canonical variable the backend reads (`DATABASE_URL` is a
legacy fallback only). If your password contains URL-special characters,
URI-encode it or use a `PG*`/`.pgpass` setup instead. Check connectivity and
version:

```bash
psql "$DB_DSN" -v ON_ERROR_STOP=1 -c 'SELECT version();'
```

Do not run this from a machine without a verified backup path.

## 2. Backup (mandatory)

```bash
mkdir -p ~/backups
STAMP=$(date +%Y%m%d-%H%M%S)
DUMP="$HOME/backups/lazycat-prod-$STAMP.dump"

pg_dump "$DB_DSN" --format=custom --file="$DUMP"
ls -lh "$DUMP"

# Verify the archive is readable and contains the key tables.
pg_restore -l "$DUMP" | head -80
pg_restore -l "$DUMP" | grep -E 'sys_api_map|ohcl_price_history|ohcl_brokers' | head
```

The backup must be non-empty and list the expected tables. Copy it to a separate
location/offsite if possible. Keep it until the new app has been stable for the
agreed period (suggested: at least 7 days or until sign-off).

If you are also deploying the app, record the current image tag/digest and the
compose/env file before changing anything.

## 3. Preflight baseline

Run this before any DDL and save the output. This version is portable: it does
not assume `static_cache_ttl_secs` or `sys_api_map.stream` exist, because older
production schemas may not have them.

```bash
psql "$DB_DSN" -v ON_ERROR_STOP=1 <<'SQL' | tee ~/backups/prod-before.txt
SELECT id, host, active
FROM sys_tenant
ORDER BY id;

SELECT column_name
FROM information_schema.columns
WHERE table_name = 'sys_tenant'
  AND column_name = 'static_cache_ttl_secs';

SELECT column_name
FROM information_schema.columns
WHERE table_name = 'sys_api_map'
  AND column_name = 'stream';

SELECT id, tenant_id, mode, name
FROM sys_api_map
WHERE name IN (
  'get-exchange-rate-from-vcb',
  'get-region-of-specific-ip',
  'simplefx-xauusd-quotes'
)
ORDER BY tenant_id, name;

SELECT count(*) AS bad_api_rows
FROM sys_api_map
WHERE tenant_id IS NULL OR name IS NULL OR url IS NULL;

SELECT tenant_id, name, mode, count(*) AS rows
FROM sys_api_map
GROUP BY tenant_id, name, mode
HAVING count(*) > 1;

SELECT id, name FROM ohcl_brokers WHERE name = 'simplefx';

SELECT r.resolution
FROM ohcl_mapping_broker_resolution m
JOIN ohcl_brokers b ON b.id = m.broker_id
JOIN ohcl_resolution r ON r.id = m.resolution_id
WHERE b.name = 'simplefx'
ORDER BY r.resolution;

SELECT count(*) AS simplefx_1m_mappings
FROM ohcl_mapping_broker_resolution m
JOIN ohcl_brokers b ON b.id = m.broker_id
JOIN ohcl_resolution r ON r.id = m.resolution_id
WHERE b.name = 'simplefx' AND r.resolution = '1M';

SELECT count(*) AS history_rows FROM ohcl_price_history;

SELECT count(*) AS partitions
FROM pg_class c
JOIN pg_inherits i ON i.inhrelid = c.oid
WHERE i.inhparent = 'ohcl_price_history'::regclass;
SQL
```

Decision rules:

- `bad_api_rows` must be `0` and no duplicate `(tenant_id, name, mode)` groups.
  If not, stop and fix data/ownership first.
- If `static_cache_ttl_secs` is absent, step 4.0 (`03`) is required.
- If `sys_api_map.stream` is absent, step 4.1 (`05`) is required.
- If the `simplefx` broker/resolutions are absent, or `simplefx_1m_mappings` is
  `0`, step 4.2 (`08`) is required.
- If all of the above are already present, you can skip 4.0–4.2 and go to 4.3
  (seed). Running 03/05/08 again is idempotent but may be unnecessary work/locks.
- `findaily.vn` is expected to be `id = 1` in this deployment. If it is not,
  stop and confirm the tenant model before continuing.

**Observed on the current Aiven production snapshot:** tenants are
`findaily.vn` (id 1) and `lazycatpetshop.pp.ua` (id 2); `sys_api_map` has 8
tenant-1 rows but no `simplefx-xauusd-quotes`; `static_cache_ttl_secs` and
`sys_api_map.stream` are absent; the simplefx broker exists but has 6 mappings
and is missing `1M`; `ohcl_price_history` has 551,329 rows and 24 partitions.
This means the expected sequence here is 4.0 → 4.1 → 4.2 → 4.3.

## 4. Apply SQL manually, in this order

### 4.0 Reconcile `sys_tenant` (required here for `static_cache_ttl_secs`)

Run when the preflight shows the column is absent (or when you want the full
idempotent schema reconciliation):

```bash
psql "$DB_DSN" -v ON_ERROR_STOP=1 \
  -f sql/postgres/03-create-tables-of-sys.sql
```

This adds/backfills `sys_tenant.static_cache_ttl_secs` and other target
columns/constraints used by the current bundle/app. It is idempotent. Existing
TTLs should already be safe; `03` backfills NULLs to the default `60` but does
not silently clamp out-of-range non-null values. If the preflight showed
invalid TTLs, resolve those before running. After this step, verify the column
and row values in section 5.

### 4.1 `sys_api_map.stream` and registry reconciliation

Required if the preflight shows no `stream` column (or if you want the full
idempotent upgrade):

```bash
psql "$DB_DSN" -v ON_ERROR_STOP=1 \
  -f sql/postgres/05-create-sys-api-table-database-article.sql
```

This adds `sys_api_map.stream` and normalizes required columns/FKs/uniques used
by the generic executor and the production seed. It is idempotent. If it fails,
read the error; do not continue to the next step until resolved.

### 4.2 SimpleFX broker/resolution metadata

Required if preflight shows no `simplefx` broker or missing resolutions:

```bash
psql "$DB_DSN" -v ON_ERROR_STOP=1 \
  -f sql/postgres/08-create-ohcl-tables.sql
```

This is the heavier script: it is idempotent but can take locks/touch OHCL
partitions/triggers. It also inserts the `simplefx` broker and its
broker-resolution mappings. If it fails, inspect the log and re-run; do not
restore the backup automatically. If data/DDL is actually corrupted, restore
under maintenance.

### 4.3 Legacy route aliases (v1.0.55+)

The backend resolves legacy inbound paths from `sys_api_route_alias`, so the
table must exist before the new image starts. Apply it when the preflight
shows the table is absent:

```bash
psql "$DB_DSN" -v ON_ERROR_STOP=1 \
  -f sql/postgres/60-api-route-alias.sql
```

The script creates `sys_api_route_alias` and seeds, for every active
`findaily.vn` tenant, the gold.py paths to `/api/findaily/v1/graphql`:

- `POST /api/investing/v2/astra-render`
- `POST /api/findaily/v2/investing/astra-render`

It is idempotent and skips rows it cannot validate, failing closed. Verify
with section 5.

### 4.4 Production SimpleFX/region API-map seed

Always run this last:

```bash
psql "$DB_DSN" -v ON_ERROR_STOP=1 \
  -f sql/postgres/prod/52-seed-findaily-api-map.sql
```

The seed:

- requires an active `findaily.vn` tenant, otherwise raises an explicit error;
- inserts `simplefx-xauusd-quotes` with WS→SSE `stream` when absent;
- fills `url`/`parser` only when empty and `stream` only when null;
- ensures `get-region-of-specific-ip` for findaily.vn if missing;
- is transactional, so a failure rolls back the seed.

Run it twice to confirm idempotency:

```bash
psql "$DB_DSN" -v ON_ERROR_STOP=1 \
  -f sql/postgres/prod/52-seed-findaily-api-map.sql
```

**Do not run** `sql/postgres/50-init-tenant.sql`, top-level
`52-seed-findaily.sql` (dev tenant 4), `53-seed-findaily-sample.sql`, or
`49-init-platform-tenant.sql` on this production.

## 5. Verify

```bash
psql "$DB_DSN" -v ON_ERROR_STOP=1 <<'SQL'
SELECT column_name
FROM information_schema.columns
WHERE table_name = 'sys_tenant'
  AND column_name = 'static_cache_ttl_secs';

SELECT id, host, static_cache_ttl_secs
FROM sys_tenant
ORDER BY id;

SELECT column_name
FROM information_schema.columns
WHERE table_name = 'sys_api_map' AND column_name = 'stream';

SELECT id, tenant_id, mode, name, stream IS NOT NULL AS has_stream
FROM sys_api_map
WHERE name IN ('simplefx-xauusd-quotes', 'get-region-of-specific-ip')
ORDER BY tenant_id, name;

SELECT b.name, r.resolution
FROM ohcl_brokers b
JOIN ohcl_mapping_broker_resolution m ON m.broker_id = b.id
JOIN ohcl_resolution r ON r.id = m.resolution_id
WHERE b.name = 'simplefx'
ORDER BY r.resolution;

SELECT count(*) AS history_rows FROM ohcl_price_history;

SELECT tenant_id, name, mode, count(*) AS rows
FROM sys_api_map
WHERE name = 'simplefx-xauusd-quotes'
GROUP BY tenant_id, name, mode
HAVING count(*) > 1;

SELECT tenant_id, source_path, target_path, active
FROM sys_api_route_alias
ORDER BY tenant_id, source_path;
SQL
```

Expected:

- `static_cache_ttl_secs` exists (added by `03`); current values may be the
  default `60` until you configure the documented per-tenant TTL separately.
- `stream` column exists (added by `05`).
- Exactly one `simplefx-xauusd-quotes` row per tenant/mode, with
  `has_stream = true` for `findaily.vn`.
- `get-region-of-specific-ip` present for `findaily.vn` if it was missing.
- `simplefx` broker exists; resolutions include at least `1D,1H,4H,1M,5m,1m`
  and `1W` after `08` (the current production snapshot is missing `1M`).
- `history_rows` equals the step 3 baseline. If not, stop and investigate.
- No duplicate `simplefx-xauusd-quotes` group.
- `sys_api_route_alias` contains the two seeded `findaily.vn` rows (section
  4.3) with `active = true`, or the table is absent on a release that does
  not ship the alias lookup. If the new image is deployed and this query
  returns 0 rows, run section 4.4 before concluding the app is broken.
- The prod seed needs a unique index on `(tenant_id, name, mode)`; this
  production snapshot has the legacy named index `unique_tenant_name_mode`,
  which PostgreSQL `ON CONFLICT` can infer. If that index is absent, verify no
  duplicate groups and add the unique constraint before running the seed.

If the counts/columns look wrong, roll back according to section 7 before
deploying the app.

## 6. Deploy the app and smoke test

Only after DB verification. Deploy image `ghcr.io/hungpham10/monorepo:v1.0.39`
(or the commit you approved) using the normal deployment method. Ensure the
existing `MASTER_KEY`, `INTERNAL_EDGE_TOKEN`, DB URL, and S3 secrets are unchanged.
If the entrypoint would run schema/seed automatically, disable that path as
described in section 0, since this runbook applied SQL manually.

Smoke tests from outside the host where possible:

```bash
BASE=https://findaily.vn   # replace with the real production host

curl -fsS "$BASE/healthz"

curl -fsS "$BASE/api/findaily/v2/investing/prices/by-province/H%C3%A0%20N%E1%BB%99i?limit=5&degree=10000000" \
  | jq 'length == 1 and (.[0].prices.data | type == "object")'

curl -N "$BASE/api/findaily/v2/investing/api-map/simplefx-xauusd-quotes?symbol=XAUUSD" \
  | head -n 20

# legacy alias (gold.py) through the edge, m2m token required:
curl -fsS -X POST "$BASE/api/investing/v2/astra-render" \
  -H "Authorization: Bearer $M2M_TOKEN" \
  -H 'Content-Type: application/json' \
  --data-binary '{"query":"mutation { upsertStoreProduct(input: {}) { id } }"}'
```

Expected: health 200; by-province returns a one-element array with a `prices.data`
object; the SimpleFX URL returns `200` and `Content-Type: text/event-stream`, then
JSON frames. Also open `/gia-vang` and confirm the region table loads.
The legacy alias call returns `200` with the GraphQL payload when the m2m
token is valid and the tenant runtime is ready; `401` means the token is
missing/invalid for the `m2m` provider, and `404` means the alias row is
missing or inactive (check section 4.3).

If SimpleFX SSE fails, check in order:

1. `sys_api_map.stream` is non-null for the findaily.vn row.
2. `ohcl_brokers`/`ohcl_mapping_broker_resolution` contain `simplefx`.
3. nginx `/api/` has buffering disabled / long read timeout for SSE.
4. Network access from the app host to the SimpleFX WS endpoint.

If the regional table is empty, check `ohcl_mapping_product_in_store_to_symbol`,
`ohcl_store_locations`, and whether `SCOPES_FOR_FILTERING_BY_PROVINCES` should be
set on the backend.

## 7. Rollback

- App-only: switch the web service back to the previous image tag and restart.
  Keep the new image until the rollout is signed off.
- DB issues: `05`/`08` are additive/idempotent; prefer fixing and re-running.
  Restore from the step 2 dump only for real corruption/data loss. That causes
  downtime; restore to a scratch database first if possible, then switch the
  application/connection under maintenance.
- The prod seed is transactional; a failed seed should have rolled back.
- No token/tenant-id rewrite is performed, so no token re-encryption is needed.

## 8. Post-checks and cleanup

- Record the applied commit/image digest, SQL NOTICE/ERROR output, and smoke-test
  results in the release ticket.
- Keep the backup until sign-off/stability.
- `unset DB_DSN` and clear any sensitive shell history if needed.
- Rotate the Aiven password if it was exposed in chat/logs.
- If production should not use the default HTML cache TTL of 60s, apply the
  documented per-tenant TTL separately; that is independent of this rollout.