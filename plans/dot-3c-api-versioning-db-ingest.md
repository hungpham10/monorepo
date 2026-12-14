# Đợt 3c — API versioning + DB làm nguồn sự thật (ingest)

> **Lịch sử:** các đường dẫn `features/api`/`features/graphql` trong file này là
> cấu trúc trước `e7e139f` (2026-12-14). Hiện tại: `features/api` → `crates/cmds`
> (`api/` là module), `features/graphql` → `features/storefront`, envelope →
> `libraries/restapi/src/graphql.rs`.

Hai thay đổi kiến trúc, một đợt:

1. **Versioning:** mọi API đổi sang dạng `/api/<scope>/<version>/<feature>…`
   (major-only, hằng compile-time hai phía) để phục vụ nhiều version song song.
   Contract: `docs/architecture.md §4` (+ §6), `docs/07` mục "API versioning".
2. **DB-truth (B-lite):** Postgres là nguồn sự thật của catalog; Google Sheet chỉ còn
   là staging view, producer script (AppSheet/Apps Script) đẩy values-grid qua
   **chunked ingest API** (§3.8 trong `docs/08`). Đảo quyết định D1 cũ trong
   `docs/09 §7.1` (A → B-lite); chưa có admin CRUD/audit/migration framework.

> **Quan hệ với các đợt khác:** đợt này nằm trên nền Đợt 3 (`dot-3`, `dot-3b`):
> dùng lại `normalize`/`validate`/`report` của `data`, snapshot/runtime của M1.3,
> HMAC pattern của webhook M1.7. Phần còn deferred của các đợt trước không đổi:
> M1.5b search (xem DB5 dưới), FE-P2 product detail, RG3/RG4, M2.2 304.

## Thứ tự

1. **APIV1** — hằng số version + tách module v1 + GraphQL vào `/v1/graphql` + `X-Api-Version`.
2. **APIV2** — FE helper, nginx regex `v[0-9]+`, alias tạm, smoke scripts.
3. **DB1** — `CatalogStore` (trait + PG + Memory) + 3 bảng staging/meta + content-hash thuần.
4. **DB2** — ingest API 5 route (raw Actix + HMAC dùng chung) + `last_ingest_at` ở health.
5. **DB3** — wiring `main`: `DATABASE_URL` tuỳ chọn, `SHEET_SOURCE=db`, warm-start DB-first.
6. **DB4** — `scripts/smoke-ingest.sh` verify qua HTTP thật.
7. **DB5 (deferred)** — search index M1.5b trên nền DB-truth (backfill `price_value`/`search_text`).

---

## APIV1 — Version constant + module v1 + GraphQL versioned

> **DONE (2026-12-13).** `api::version::{V1, SUPPORTED_VERSIONS, tenant_path}` là nguồn
> sự thật duy nhất phía backend; `modules.rs` cũ tách thành `v1.rs` (`module_v1`) +
> composer `tenant_module` merge theo version; GraphQL chuyển
> `/api/<slug>/graphql` → `/api/<slug>/v1/graphql`; mọi response gắn `X-Api-Version`
> (REST qua `version_headers()`, GraphQL qua field mới `GraphqlOutput.api_version` —
> giữ `graphql` crate không biết về `api`). Guard test `every_tenant_route_is_versioned`
> fail nếu có route nào ngoài shape `/api/<slug>/v<N>/…`.

**Phụ thuộc:** không. **Doc:** `docs/architecture.md §4` (mục Versioning), `docs/07`.

**File**

```text
pkgs/backend/crates/features/api/src/version.rs        (mới)
pkgs/backend/crates/features/api/src/v1.rs             (tách từ modules.rs)
pkgs/backend/crates/features/api/src/modules.rs        (composer)
pkgs/backend/crates/features/graphql/src/input.rs      (api_version field)
```

**Verify:** `cargo test -p api` xanh (kèm guard test); `cargo clippy -p api -p graphql` sạch.

---

## APIV2 — FE + nginx + scripts theo version

> **DONE (2026-12-13).** FE: `PUBLIC_API_VERSION` (env.d.ts) + `tenantApiBase()` /
> `graphqlUrl()` (`lib/api.ts`) là điểm duy nhất; 9 astro pages hết literal
> `/api/${slug}/v1`; slug-parse bằng regex `/v\d+/` (`api.ts`, `compareStore.ts`).
> nginx: mọi regex tenant API → `v[0-9]+`; location `ingest` riêng (zone +
> `client_max_body_size 16m`) đứng trước regex REST chung; alias tạm
> `308 /api/<slug>/graphql → /api/<slug>/v1/graphql` (**xoá ở release sau đợt này**).
> Scripts: `smoke-dot3.sh` gọi `/v1/graphql`.

**Phụ thuộc:** APIV1. **Doc:** `docs/architecture.md §4`, `docs/04 §5/§10`.

**File**

```text
pkgs/frontend/src/lib/api.ts, lib/graphql.ts, sites/render/fetchScreen.ts
pkgs/frontend/src/pages/*.astro (9 file), stores/compareStore.ts, env.d.ts
conf/nginx/http.conf, conf/nginx/http.d/vhost/01-public.conf, conf/nginx/http.d/www.conf
scripts/smoke-dot3.sh
```

**Verify:** `npm test` 137 xanh; `npm run build` OK; `bash scripts/smoke-dot3.sh` ALL OK.

---

## DB1 — CatalogStore + staging/meta tables + content hash

> **DONE (2026-12-13).** Trait `data::CatalogStore`
> (`create_batch`/`append_chunk`/`load_batch`/`mark_validated`/`publish_batch`/
> `abort_batch`/`load_active`/`gc_expired`) với 2 impl: `PgCatalogStore` (raw SQL qua
> sea-orm — JSON bind dạng text + cast `::jsonb`/`::text`, publish serialize bằng
> `pg_advisory_xact_lock(tenant_id)` trong 1 TX) và `MemoryCatalogStore` (test/dev).
> **Quyết định đã chốt:** test PG trực tiếp theo pattern `*_pg.rs` hiện có (bỏ qua khi
> thiếu `DATABASE_URL`), không thêm tầng trait-am-âm khác ngoài 2 impl trên.
> `data_version` đổi sang SHA-256 hex thuần (bỏ tiền tố `<ms>-`) để
> `UNIQUE(tenant_id, data_version)` dedupe được re-publish.
> SQL: thêm `sys_catalog_batch/_row` (§3.16–3.17) + `sys_catalog_meta` (§3.18) vào
> cả postgres/mysql `06`.

**Phụ thuộc:** không (chạy song song APIV được). **Doc:** `docs/08 §3.8.3`, `docs/05 §3.16–3.18`, `docs/09 §7.1–7.2`.

**File**

```text
pkgs/backend/crates/features/data/src/store.rs          (mới)
pkgs/backend/crates/features/data/src/refresh.rs        (make_data_version thuần + build_snapshot + warm_start async)
pkgs/backend/crates/features/data/src/tenant.rs         (last_ingest_at)
pkgs/backend/crates/features/data/tests/store_pg.rs     (mới)
sql/postgres/06-create-search-storage.sql, sql/mysql/06-create-search-storage.sql
```

**Verify:** `cargo test -p data` xanh (unit memory lifecycle);
`DATABASE_URL=… cargo test -p data --test store_pg` pass trên Postgres thật (docker).

---

## DB2 — Ingest API (chunked staging) + health

> **DONE (2026-12-13).** `api::ingest_configure` — raw Actix scope
> `/api/<slug>/v1/ingest` 5 route (create/append/validate/publish/abort), HMAC dùng
> chung với webhook qua `api::hmac` mới trích xuất
> (secret `INGEST_SECRET_<SLUG>` → fallback `REFRESH_SECRET_<SLUG>`, `_NEXT` rotation).
> Publish dùng chung gate `build_snapshot` với refresh path → critical `422`, optional
> stale; DB commit trước, RAM swap sau; `snapshot.json` best-effort.
> Health thêm `last_ingest_at` (RFC 3339, `null` trước lần ingest đầu).

**Phụ thuộc:** DB1. **Doc:** `docs/08 §3.8` + `§4.6`, `docs/architecture.md §4.3`.

**File**

```text
pkgs/backend/crates/features/api/src/ingest.rs     (mới)
pkgs/backend/crates/features/api/src/hmac.rs       (mới, trích từ webhook.rs)
pkgs/backend/crates/features/api/src/v1.rs         (HealthOutput.last_ingest_at)
```

**Verify:** integration test full-flow (memory store) + nhánh 422/abort xanh trong
`features/api/tests/modules.rs`.

---

## DB3 — Wiring: DATABASE_URL, SHEET_SOURCE=db, warm-start DB-first

> **DONE (2026-12-13).** `main.rs`: đọc `DATABASE_URL` lúc boot — connect fail hoặc
> thiếu env → log degraded, ingest không mount, chạy snapshot.json-only (listener
> không crash). `SheetSource::Db` mới: không boot-refresh, không loop, không webhook.
> Warm start: DB active → `snapshot.json` → NotReady (`publish_at` giữ `generated_at`
> thành cả `last_refresh` lẫn `last_ingest_at`).

**Phụ thuộc:** DB1, DB2. **Doc:** `docs/08 §2` + `§4.4–4.5`.

**File**

```text
pkgs/backend/crates/features/api/src/main.rs
pkgs/backend/crates/features/data/src/config.rs    (SheetSource::Db + ingest secrets)
```

**Verify:** boot với `SHEET_SOURCE=db` + DB có sẵn active version và `DATA_DIR` trống →
`source=db`, `/health` 200 với đúng `data_version` đã publish.

---

## DB4 — Smoke ingest qua HTTP thật

> **DONE (2026-12-13).** `scripts/smoke-ingest.sh`: yêu cầu `DATABASE_URL` (đã apply
> `06`), ký HMAC bằng openssl, chạy đủ create → append (kèm retry idempotent) →
> validate → publish → health/products → batch-bad `422` + abort `204` + unsigned `401`.

**Phụ thuộc:** DB2, DB3. **Doc:** `docs/08 §3.8`.

**Verify:** `DATABASE_URL=… bash scripts/smoke-ingest.sh` → ALL OK (đã chạy trên
Postgres 16 docker).

---

## DB5 — Search index trên nền DB-truth (thuộc M1.5b)

> **DONE (2026-12-14).** `libraries/search` (pure) + `Snapshot::search` dựng lại
> mỗi lần load (cả file lẫn DB); publish backfill thật `price_value` (parse từ
> display string), `search_text` (cùng pipeline normalize), toàn bộ
> `sys_search_term` (`[[doc_idx, field_mask, weighted_tf]]`), `avg_doc_len`,
> `index_format = search::INDEX_FORMAT` trong cùng TX; `GET /v1/search`
> (AND+prefix+facets+range, BM25, tie-break `key` asc). Trigram/suggest vẫn
> không làm (D2/D3 trong `docs/09`). Verify: `cargo test -p search -p data -p cmds`,
> clippy sạch, `smoke-dot3` ALL OK.

**Doc:** `docs/09` (toàn bộ), `docs/08 §3.8.3` (ghi chú deferred).

---

## Việc còn treo sau đợt này

- **Xoá alias nginx** `/api/<slug>/graphql` (308) sau release đầu tiên có đợt này.
- **Push `main`:** repo chưa có remote — cần URL remote (commit đợt này đã sẵn sàng local).
- **GoogleSource** giữ nguyên làm importer một lần (dev/CLI tuỳ chọn); không còn poll 15m ở mode `db`.
- Admin CRUD/audit/migration framework: Dot-4 (`dot-4-admin-va-exporter.md`), không thuộc B-lite.
