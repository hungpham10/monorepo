# Production rollout (v1.0.39)

This is the runbook for deploying `v1.0.39` to production. It assumes the
current production decision from `docs/11-legacy-migration.md`: no platform
tenant, tenant `id=1` is `findaily.vn`, and the old UAT tenant has been removed.

**Do not run this against production until (a) a verified backup exists and
(b) the owner explicitly approves the rollout.** The image is additive and
mostly idempotent, but `08` touches OHCL indexes/triggers/partitions and the
`sys_api_map` seed writes a new row, so production access and a maintenance
window are required.

Target image: `ghcr.io/hungpham10/monorepo:v1.0.39`
Target commit: `fa59eaf` (`chore: deploy v1.0.39`)

## 1. Preflight (no writes to production)

Record the current image digest/tag, backup status, and these values:

```bash
# On the production host (or with the production DB client)
docker inspect <web-container> --format '{{.Config.Image}}'
pg_dump --version
```

Check the production schema/data before changing anything:

```sql
-- tenant identity and cache policy
SELECT id, host, active, static_cache_ttl_secs
FROM sys_tenant
ORDER BY id;

-- legacy API rows; findaily.vn (usually id 1) already has 1..8
SELECT id, tenant_id, mode, name, parser, stream IS NOT NULL AS has_stream
FROM sys_api_map
WHERE name IN (
  'get-exchange-rate-from-vcb',
  'get-region-of-specific-ip',
  'simplefx-xauusd-quotes'
)
ORDER BY tenant_id, name;

-- broker metadata needed for /v1/investing/candles/simplefx/XAUUSD
SELECT id, name FROM ohcl_brokers WHERE name = 'simplefx';
SELECT broker_id, resolution_id, resolution
FROM ohcl_mapping_broker_resolution
ORDER BY broker_id, resolution_id;

-- schema shape (stream column must exist after step 3)
SELECT column_name
FROM information_schema.columns
WHERE table_name = 'sys_api_map' AND column_name = 'stream';

-- OHCL partition/trigger sanity (before and after 08)
SELECT count(*) AS partitions
FROM pg_class c
JOIN pg_inherits i ON i.inhrelid = c.oid
WHERE i.inhparent = 'ohcl_price_history'::regclass;

SELECT count(*) AS history_rows FROM ohcl_price_history;
```

Open item: if the production backend expects the legacy
`SCOPES_FOR_FILTERING_BY_PROVINCES` anchor filter, set it on the backend
environment (`SCOPES_FOR_FILTERING_BY_PROVINCES=<comma-separated scopes>`).
If unset/empty the regional API skips the anchor join, which is safe but may
show products outside the old scope. Confirm the intended value with the
product owner before rollout.

## 2. Backup (required before any write)

Take a consistent logical backup and a file/config snapshot, then verify it:

```bash
TS=$(date +%Y%m%d-%H%M%S)
BACKUP_DIR=<backup-dir>

pg_dump -Fc "$PROD_DATABASE_URL" > "$BACKUP_DIR/lazycat-$TS.dump"
ls -l "$BACKUP_DIR/lazycat-$TS.dump"
pg_restore -l "$BACKUP_DIR/lazycat-$TS.dump" | head

# Also capture runtime bundle/config if the deployment keeps them outside
# the database, plus the current image tag/digest and docker-compose/env file.
```

For a true rollback test, restoring into a scratch clone is ideal; at minimum
verify the dump is non-empty and lists tables. Keep the backup until the new
image has been stable for the agreed period.

## 3. Schema and production seed (idempotent)

The new image needs two production DB additions relative to the old schema:

1. `sys_api_map.stream` JSONB column and registry normalization (from
   `05-create-sys-api-table-database-article.sql`).
2. SimpleFX broker/resolution metadata for candles (from
   `08-create-ohcl-tables.sql`).
3. The findaily.vn `simplefx-xauusd-quotes` row with WS→SSE frames (from
   `prod/52-seed-findaily-api-map.sql`, this runbook's extra seed).

Preferred path: the image's startup `prepare` runs the schema plus
`APP_ENV=prod` seeds when `POSTGRES_HOST`/`POSTGRES_*` are configured and
`DISABLE_AUTO_INIT_DATABASE` is not true. Verify by inspecting the startup
logs for `[sql] ... 05-create-sys-api-table-database-article.sql`,
`08-create-ohcl-tables.sql`, and `52-seed-findaily-api-map.sql`.

If production is deployed without automatic schema/seed, run explicitly
before switching the web image, preferably off-peak:

```bash
psql "$PROD_DATABASE_URL" -v ON_ERROR_STOP=1 \
  -f sql/postgres/05-create-sys-api-table-database-article.sql

psql "$PROD_DATABASE_URL" -v ON_ERROR_STOP=1 \
  -f sql/postgres/08-create-ohcl-tables.sql

psql "$PROD_DATABASE_URL" -v ON_ERROR_STOP=1 \
  -f sql/postgres/prod/52-seed-findaily-api-map.sql
```

`05`/`08` are documented as idempotent upgrades and were verified twice on a
production snapshot. `08` can take time and take brief locks on `ohcl_*`
tables; schedule it accordingly. The prod seed is guarded by the existence of
an active `findaily.vn` tenant and never rewrites existing non-stream registry
fields: it inserts `simplefx-xauusd-quotes` if absent, fills `url`/`parser`
only when empty, and fills `stream` only when null.

Verify after the SQL pass:

```sql
SELECT to_regclass('sys_api_map') IS NOT NULL;
SELECT column_name FROM information_schema.columns
WHERE table_name = 'sys_api_map' AND column_name = 'stream';

SELECT id, tenant_id, mode, name, stream IS NOT NULL AS has_stream
FROM sys_api_map
WHERE name = 'simplefx-xauusd-quotes'
ORDER BY id;

SELECT b.name, r.resolution
FROM ohcl_brokers b
JOIN ohcl_mapping_broker_resolution m ON m.broker_id = b.id
JOIN ohcl_resolution r ON r.id = m.resolution_id
WHERE b.name = 'simplefx'
ORDER BY r.resolution;
```

Run the prod seed twice to confirm the row count stays at one per
`(tenant_id, name, mode)` and the sequence is advanced.

## 4. Deploy the image

```bash
cd <deploy-dir>
# Confirm the production env file still contains the same MASTER_KEY,
# INTERNAL_EDGE_TOKEN, DATABASE_URL, and S3 secrets. Do not rotate them here.
docker compose pull web
docker compose up -d web
```

If the stack is managed by an orchestrator/CI, use its normal rolling
restart and keep the old image available. The backend reads tenant config from
the bundle regenerated from Postgres; nginx rules for the new public
`/api/admin/v1/api-map/{id}` route are inside the image.

During rollout, watch for:

- backend exits or routes disabled (`investing: ... enabled` in logs);
- bundle generation errors;
- nginx 502/504 on `/api/findaily/...`;
- any failed SQL statement (deploy should stop, not silently continue).

## 5. Smoke tests

Run from outside the production host where TLS/proxy behavior matters, then
inside if needed:

```bash
BASE=https://findaily.vn

curl -fsS "$BASE/healthz"
curl -fsS "$BASE/api/findaily/v2/investing/prices/by-province/H%C3%A0%20N%E1%BB%99i?limit=5&degree=10000000" \
  | jq 'length == 1 and (.[0].prices.data | type == "object")'

curl -N "$BASE/api/findaily/v2/investing/api-map/simplefx-xauusd-quotes?symbol=XAUUSD" \
  | head -n 20
# Expect: HTTP/1.1 200, Content-Type: text/event-stream, then JSON frames.

curl -fsS "$BASE/gia-vang" | grep -q 'Giá vàng theo vùng miền'
curl -fsS "$BASE/api/findaily/v2/investing/stores?detail=true&limit=5" | jq '.data | length'
```

Also check the public admin executor only for the intended route behavior:

```bash
# The static nginx rule exposes GET numeric ids; non-GET/other admin paths stay
# protected. Do not use this as a substitute for the real admin auth tests.
curl -s -o /dev/null -w '%{http_code}\n' "$BASE/api/admin/v1/api-map/9"
curl -s -o /dev/null -w '%{http_code}\n' -X POST "$BASE/api/admin/v1/api-map/9"
```

If SimpleFX SSE does not connect, check in order: production DB row
(`stream` non-null, tenant `findaily.vn`, mode 4), `08` broker metadata, nginx
`/api/` buffering/read-timeout config, and network access to the SimpleFX WS
host. If the regional table is empty for a region, check
`ohcl_mapping_product_in_store_to_symbol` / `ohcl_store_locations` and whether
`SCOPES_FOR_FILTERING_BY_PROVINCES` should be set.

## 6. Rollback

- Application/image only: switch the web service back to the previous image
  tag and restart. Schema additions (`stream` column, SimpleFX broker rows)
  are additive and should be left in place.
- If the DB change caused a problem, restore the backup from step 2 and
  restart with the old image. This is the only complete rollback for data or
  DDL issues and causes service downtime; coordinate it first.
- No token re-encryption is required: this rollout does not rewrite
  `sys_token_map` or tenant ids.

## 7. Post-deploy

- Keep the backup and the previous image until the new image is stable.
- If `SCOPES_FOR_FILTERING_BY_PROVINCES` was changed, update the backend env
  and restart only the backend/web service as appropriate.
- Optionally apply the documented per-tenant HTML cache TTL if production
  should not stay at the default `60`s (out of scope for this feature but
  relevant to the same tenant pages).
- Record the deployed image digest and any SQL NOTICE/ERROR output in the
  release notes.