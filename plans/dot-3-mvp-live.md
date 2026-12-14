# Đợt 3 — MVP live (Sheet → Snapshot → API)

> **Lịch sử:** các đường dẫn `features/api`/`features/graphql` trong file này là
> cấu trúc trước `e7e139f` (2026-12-14). Hiện tại: `features/api` → `crates/cmds`
> (`api/` là module), `features/graphql` → `features/storefront`, envelope →
> `libraries/restapi/src/graphql.rs`. Riêng các block deferred (M1.5b, M2.2,
> FE-P2) đã viết lại path mới.

**Mục tiêu:** dữ liệu thật từ Google Sheet đi vào Snapshot trong RAM; Astro SSR
render home/category/product bằng GraphQL; islands dùng REST; site chạy live qua
nginx với cache/ETag đúng.

**Phụ thuộc:** Đợt 1 (1A–1E: bundle, sqlx schema) + Đợt 2 (`data` skeleton, health,
health 503 ready flag).
**Ước lượng:** 2–2.5 tuần (đường găng).
**Docs:** `docs/08-data-pipeline.md` (Sheet contract, Snapshot, warm start,
refresh), `docs/09-search-architecture.md` (index/BM25/storage), `docs/architecture.md §3.3, §4, §6`, `docs/02 §4–5`, `docs/06 §4, §7–8`.

> **Chốt trước khi code (2026-12-11):** Q1 `sheet_id` từ env `SHEET_ID_<SLUG_UPPER>`;
> Q2 `snapshot.json` (không `bincode`); Q3 nutrition inline ở tab `products`;
> Q4 GraphQL `products(limit, offset, filter)`. `graphql_gate` đã có sẵn
> (`conf/nginx/lua/lc/internal.lua`) — không còn phụ thuộc E2. `/img/` filemap
> (S3.1) chưa làm → fixture dùng `/images/…` public.
> **Search storage (2026-12-11):** D1=A (Postgres là storage dẫn xuất + warm-start
> primary; `snapshot.json` fallback), D9=optional; D5 `species`, D6 `brand` server-side.
> Chi tiết: `docs/09-search-architecture.md §13`.
>
> **Chốt thêm (2026-12-11):** (1) `carb: f64` bắt buộc trong `NutritionProfile`
> (thiếu → `0.0` lúc normalize; DMB vẫn tính lazy, không lưu `*_pct` vào model as-is).
> (2) Chip `wet_treat` là UI tổ hợp → FE map thành `type=wet,treat`; API nhận
> `type` nhiều giá trị (OR). Không thêm tab Sheet cho chips.
> (3) List trả **summary + nutrition, không `description`**; full chỉ ở detail.
>
> **Design parity — đối chiếu Figma `docs/design.json` ↔ FE (2026-12-11):**
> (4) Thêm cột Sheet detail-only `ingredients`, `highlights`, `warnings`
> (`docs/08 §3.1`); list bỏ cả 4 field detail. (5) `neutered` vào closed list
> `health_need`. (6) Giá: FE map 4 khoảng VND → `price_min`/`price_max`, API
> không thấy bucket name. (7) CTA chính dùng `#FBAB45` (Figma), ink `#2A4659`.
> (8) Desktop responsive **để sau** Đợt 3 (ghi chú ở M1.8 FE-P3).
> Chi tiết task: **M1.8**; nguồn so sánh: `docs/design.json` (graphdoc, 226.510
> nodes) ↔ `pkgs/frontend/src/**` (codegraph).

## Thứ tự

```text
M1.1 config/runtime                                    DONE (d356e70)
M1.2 Sheet + normalize + validate                      DONE 2026-12-13 (CSV+Google; detail cols deferred)
M1.3 Snapshot persist + warm start + refresh           DONE 2026-12-13 (file warm-start; DB chờ M1.5b)
M1.4 GraphQL data read-only (render → dot-3b)          DONE 2026-12-13 (chung crate với RG1)
M1.5a REST filters/products/compare                    DONE 2026-12-13
M1.5b search (crate/BM25, /v1/search, storage)         DONE 2026-12-14 (crate `libraries/search` + route + DB5 backfill)
M1.6 live qua nginx + smoke                            DONE 2026-12-13 (scripts/smoke-dot3.sh, CSV mode)
M1.7 webhook                                           DONE 2026-12-13
M1.8 frontend parity (P0 → P1 → P2; P3 desktop để sau) P0/P1 DONE (b353b3e); P2 DONE 2026-12-14 (detail contract); P3 DEFERRED
M2.1 cache → M2.2 ETag/X-Data-Version → M2.3 rate limit M2.1 DONE; M2.2 DONE 2026-12-14 (dispatcher 304); M2.3 config DONE (verify nginx ở stack thật)
```

---

## M1.1 — Runtime config đầy đủ

**File**

```text
pkgs/backend/crates/features/data/src/lib.rs
pkgs/backend/crates/features/data/src/config.rs
pkgs/backend/crates/features/data/src/tenant.rs
pkgs/backend/crates/features/api/src/main.rs
```

**Bước**

1. `DataConfig` đọc env:
   - `DATA_DIR` (bắt buộc), `BUNDLE_FILE` (bắt buộc),
   - `GOOGLE_SA_JSON_PATH` (bắt buộc khi live),
   - `SHEET_ID_<SLUG_UPPER>` (Q1: env, cùng tiền lệ `REFRESH_SECRET_<SLUG>`;
     ví dụ `SHEET_ID_PETVERSE`; bảng env đầy đủ ở `docs/08-data-pipeline.md §2`),
   - `REFRESH_INTERVAL` (default `15m`),
   - `PUBLIC_USE_MOCK` chỉ ở frontend; backend không dùng.
2. `TenantRuntime` theo `docs/08 §4.2` (một lock duy nhất, không 3 lock rời):
   ```rust
   pub struct TenantRuntime {
       pub slug: String,
       pub tenant_id: i64,
       pub brand: String,
       cfg: TenantDataConfig,                 // sheet_id, data_dir, source
       inner: RwLock<RuntimeState>,
       refresh: tokio::sync::Mutex<()>,       // tối đa 1 refresh chạy song song
   }

   struct RuntimeState {
       snapshot: Option<Arc<Snapshot>>,
       last_refresh: Option<DateTime<Utc>>,
       last_error: Option<String>,
   }
   ```
   - `snapshot()` lấy read lock rồi clone `Arc` (clone rẻ, không copy dữ liệu trên request path).
   - `status()` → `Ready { data_version, last_refresh }` nếu đã publish một snapshot
     (catalog rỗng vẫn `Ready`), `NotReady` khi chưa.
   - `publish(snapshot)` swap snapshot + `last_refresh = now` dưới **một** write lock;
     readers thấy bản cũ hoặc bản mới, không bao giờ mix.
   - `record_error(msg)` chỉ set `last_error`, không bao giờ drop snapshot.
3. `data::load_bundle(BUNDLE_FILE)` đọc + `bundle::validate`; lỗi →
   `Err` rõ ràng (api quyết định degraded).
4. `api` build `HashMap<slug, Arc<TenantRuntime>>` lúc startup; module per slug
   capture runtime tương ứng.
5. Test: bundle thiếu → process vẫn start, `/healthz` 200, tenant routes không
   có (hoặc 503 nếu module được build ở trạng thái NotReady — chốt: build module
   khi slug có trong bundle, kể cả snapshot chưa load).

**Done:** config sai (thiếu `DATA_DIR`) fail fast; bundle thiếu không crash
public listener.
**Verify:** `cargo test -p data -p api`.

---

## M1.2 — Sheet client + normalize + validate

> **DONE (2026-12-13).** `Source` + `CsvSource` + `GoogleSource` (SA JWT → token → batchGet, retry 1 lần), `normalize` (alias §3.4, nutrition inline + override tab, DMB), `validate`, `report.json` atomic; fixtures `good/bad/partial` + `cargo test -p data` xanh. Cột detail (`ingredients/highlights/warnings`) **bị bỏ qua** — chờ FE-P2 (kiến trúc dữ liệu detail chưa chốt).

**File**

```text
pkgs/backend/crates/features/data/src/source.rs      # trait Source
pkgs/backend/crates/features/data/src/google.rs      # Google Sheets API
pkgs/backend/crates/features/data/src/csv.rs         # incoming CSV (dev/webhook)
pkgs/backend/crates/features/data/src/normalize.rs
pkgs/backend/crates/features/data/src/validate.rs
pkgs/backend/crates/features/data/src/report.rs
pkgs/backend/crates/models/catalog/src/lib.rs        # Product, Nutrition, Filter, SiteInfo
```

**Bước**

1. Định nghĩa `Source`:
   ```rust
   #[async_trait]
   pub trait Source {
       async fn fetch(&self) -> Result<RawSheets, SourceError>;
   }
   ```
   `RawSheets { products, nutrition, filters, navigation, siteinfo }` — mỗi sheet
   là `Vec<HashMap<String,String>>` (header lowercase, trim).
2. `google.rs`:
   - Dùng service account JSON (`GOOGLE_SA_JSON_PATH`), scope
     `https://www.googleapis.com/auth/spreadsheets.readonly`.
   - Gọi `spreadsheets.values.batchGet` cho 5 range; timeout 30s; retry 2 lần
     với backoff.
   - **Không** log token/service account.
3. `normalize.rs`:
   - Trim, lowercase key; bỏ dòng trống.
   - `product_type`: `dry|wet|treat` (map `hạt/ướt/snack` nếu có).
   - `life_stage`: `kitten|adult|senior|all`.
   - `species`: `cat|dog|all` (thiếu → `all`; alias ở `docs/08 §3.4`).
   - `health_need`: danh sách canonical thuộc `models/catalog` (closed list, `docs/08 §3.4`;
     gồm `neutered` — alias `triệt sản`).
   - `ingredients`/`highlights`/`warnings`: trim + split list (`docs/08 §3.1`, detail-only).
   - `carb`: thiếu/trống → `0.0` (field bắt buộc `f64`; tổng validate luôn tính carb).
   - **Dry matter:** tính lazy khi project, `dmb(x, moisture) = x / (100 - moisture) * 100`;
     moisture ≥ 100 hoặc thiếu → `null` (không reject row; `docs/08 §3.6`).
   - Giá: parse số + đơn vị, giữ string hiển thị gốc.
4. `validate.rs`:
   - Required: `id`, `name`, `product_type`; `id` unique.
   - Nutrition: mỗi field 0–100, `protein + fat + fiber + carb <= 100` (dung sai
     1.0) — nếu vượt, row lỗi.
   - Filter/navigation: `id`/`label`/`url` bắt buộc.
   - Detail fields: truncate + warning khi quá dài (`docs/08 §3.5`), không reject row.
5. `report.rs`: ghi `DATA_DIR/<slug>/report.json`:
   ```json
   { "generated_at": "...", "ok": false, "sheets": { "products": { "rows": 120, "rejected": 2 } }, "errors": [{ "sheet":"products", "row": 7, "field":"protein", "message":"out of range" }] }
   ```
6. **All-or-nothing:** nếu bất kỳ sheet critical (`products`, `nutrition`) có
   lỗi cấu trúc hoặc > 0 row rejected → toàn bộ refresh fail, Snapshot cũ giữ
   nguyên. Sheet phụ (`filters`, `navigation`, `siteinfo`) lỗi → dùng bản cũ,
   ghi report.
7. Fixture: `tests/fixtures/sheets/{good,bad}/*.csv`; test normalize + reject.

**Done:** good fixture build Snapshot; bad fixture trả lỗi + report, không
publish.
**Verify:** `cargo test -p data`.

---

## M1.3 — Snapshot, persist, warm start, refresh

> **DONE (2026-12-13).** Persist `snapshot.json` (tmp→fsync→rename + `.prev`), warm start từ file (`source=file`), refresh loop + mutex dùng chung webhook, `data_version = <ms>-<sha8>` + write-through skip khi nội dung không đổi.
> **Cập nhật (2026-12-14): DB warm-start đã DONE ở Đợt 3c** — `data::refresh::warm_start` load `store.load_active` **trước** `snapshot.json` (log `source=db`), `cmds/src/serve.rs` nối `DATABASE_URL` → `PgCatalogStore`. Chỉ phần dựng `search::Index` từ DB active còn hoãn theo M1.5b/DB5 (xem `dot-3c`).

**File**

```text
pkgs/backend/crates/features/data/src/snapshot.rs
pkgs/backend/crates/features/data/src/refresh.rs
pkgs/backend/crates/features/api/src/main.rs
```

**Bước**

1. `Snapshot` immutable:
   ```rust
   pub struct Snapshot {
       pub data_version: String,          // "<unix_ms>-<sha256_8>"
       pub products: Vec<Product>,        // nutrition inline (Q3), đã merge override
       pub by_id: HashMap<String, usize>,
       pub filters: Vec<FilterCategory>,
       pub navigation: Vec<NavigationItem>,
       pub site_info: SiteInfo,
       pub search: search::Index,         // M1.5
   }
   ```
2. **Persist:** `DATA_DIR/<slug>/snapshot.json` (Q2: JSON, không thêm `bincode`; `format: 1` +
   `data_version`). Ghi `.tmp` → fsync → rename; giữ 2 bản gần nhất
   (`snapshot.json` + `snapshot.prev.json`). Chi tiết: `docs/08-data-pipeline.md §4.4`.
3. **Warm start:** lúc startup theo chuỗi (`docs/09 §8.1`): **DB trước** — load active
   `sys_catalog_version` → build `Index` → `Ready` (`source=db`); DB miss/down →
   `snapshot.json` (parse được, `format` khớp) → `Ready` (`source=file`); cả hai fail →
   `NotReady` + refresh nền.
4. **Refresh loop:** `tokio::spawn` mỗi `REFRESH_INTERVAL`; dùng
   `tokio::sync::Mutex` để không chạy song song; refresh thủ công qua webhook
   (M1.7) dùng chung mutex.
5. `data_version` = `now_ms` + hash 8 byte của nội dung; `ETag` dùng giá trị này.
6. Test:
   - persist → load lại → `data_version` và số product bằng nhau.
   - file hỏng → fallback NotReady, không panic.
   - refresh fail (source lỗi) → snapshot cũ vẫn phục vụ.

**Done:** restart process với DB down + snapshot có sẵn → phục vụ ngay.
**Verify:** `cargo test -p data`; chạy binary 2 lần, lần 2 log “warm start”.

---

## M1.4 — GraphQL data read-only

> **DONE (2026-12-13)** — cùng crate `features/graphql` với RG1 (dot-3b): `products` (summary, clamp limit ≤ 50), `product(id)` (null khi lạ), `filters`, `navigation`, `siteInfo`, DataLoader nutrition; route `POST /api/<slug>/v1/graphql`; snapshot chưa có → 503. Lưu ý: `async-graphql` camelCase hoá field input (`healthNeed`, `priceMin`…) trên wire.

> **Render GraphQL tách riêng ở Đợt 3b** (`plans/dot-3b-render-graphql.md`, contract `docs/10-render-graphql.md`): `screen`/`screenByPath`/`section` trả cây component + props đã resolve trên **cùng endpoint** `/api/<slug>/v1/graphql`. M1.4 dưới đây chỉ là bề mặt **data** (`products`/`product`/`filters`/`navigation`/`siteInfo`); `comparison`/`recommendations` vẫn không mount.

**File**

```text
pkgs/backend/crates/features/graphql/Cargo.toml
pkgs/backend/crates/features/graphql/src/schema.rs
pkgs/backend/crates/features/graphql/src/query.rs
pkgs/backend/crates/features/graphql/src/loader.rs
pkgs/backend/crates/features/graphql/src/input.rs     # GraphqlRequest
pkgs/backend/crates/features/api/src/modules.rs
```

**Bước**

1. Thêm crate `graphql` (`async-graphql` workspace dep). Schema **chỉ Query**:
   - `products(filter: ProductFilterInput, limit, offset): ProductConnection!`
   - `product(id: ID!): Product`
   - `filters: [FilterCategory!]!`
   - `navigation: [NavigationItem!]!`
   - `siteInfo: SiteInfo!`
   - `comparison(ids: [ID!]!): Comparison` — **không mount** ở dot-3 (REST đã phục vụ islands).
   - **Bắt buộc** `#[Object(rename_fields = "camelCase")]` cho mọi type; thiếu là SSR
     `/product/[id]` nhận `null` im lặng (field `imageUrl`/`proteinPct`/`carbPct`).
   - `recommendations` **không** mount (chưa có `reco`).
   - **Shape:** `products` connection trả summary (không `description`); chỉ
     `product(id:)` trả full (có `description`) — khớp REST list/detail.
2. `GraphqlRequest { query, variables: Option<Value>, operation_name: Option<String> }`
   implement `Input` + `check()` (query không rỗng).
3. `GraphqlOutput(serde_json::Value)` implement `Output`; GraphQL lỗi vẫn trả
   HTTP 200 + `errors` (chuẩn GraphQL).
4. Route trong `tenant_module`:
   `Route::new("/api/<slug>/v1/graphql", "GraphqlRequest", Method::POST)`.
   Controller lấy `runtime.snapshot()`, dựng `Schema::build(Query, EmptyMutation, EmptySubscription).data(snapshot).data(loader)` rồi `execute(request).await`.
5. `loader.rs`: `DataLoader` cho `nutrition(product_id)` — dù Snapshot là RAM,
   giữ interface để sau này đổi nguồn.
6. Context chỉ chứa snapshot của tenant hiện tại; **không** cho query chọn
   tenant khác.
7. Test: query mẫu trả đúng; product không tồn tại → `null` (không 500);
   introspection bật ở dev, tắt ở prod (env `GRAPHQL_INTROSPECTION`).

**Done:** Astro SSR lấy được layout + product qua GraphQL (data). Render tree (`screen`) là RG1 trong `plans/dot-3b-render-graphql.md`.
**Verify:** `cargo test -p graphql`; `curl -X POST .../api/petverse/v1/graphql -d '{"query":"{ siteInfo { copyright } }"}'`.

---

## M1.5 — REST read-only + search

> **M1.5a DONE (2026-12-13):** `GET /v1/filters`, `GET /v1/products` (lọc theo param, **không** `q`; list summary không `description`), `GET /v1/compare` (1–4 ids, giữ thứ tự, bỏ id lạ/thiếu nutrition) — đều đọc Snapshot, 503 khi chưa Ready, kèm `X-Data-Version`/`ETag`/`Cache-Control: no-store`.
> **M1.5b DEFERRED:** crate `search` (BM25/trie/trigram), `GET /v1/search`, Postgres storage (`06-create-search-storage.sql`) — cần plan thuật toán riêng (`docs/09`); tới lúc đó SearchBox live-refetch theo `q` chưa chạy (SSR/bundle resolver vẫn lọc được).
>
> **Trạng thái thật (2026-12-14, codegraph):** phần đã có sẵn —
> DDL `sql/{postgres,mysql}/06-create-search-storage.sql`; `data::CatalogStore` +
> `PgCatalogStore` (`store.rs`, gồm `load_active`/`publish`); FE đã gọi
> `/v1/search` (`lib/api.ts:198`); nginx location + `limit_req zone=search` sẵn.
> Phần còn thiếu — crate `features/search`, field `Snapshot::search` (hiện còn
> comment “lands in M1.5” ở `snapshot.rs`), route `/v1/search`, và DB5 backfill
> `price_value`/`search_text`/`sys_search_term` trong TX publish (`dot-3c` DB5).
>
> **DONE (2026-12-14):** crate `libraries/search` (pure: normalize tiếng Việt →
> tokenize → postings + facet bitsets → BM25 k1=1.2/b=0.75×field-boost → prefix
> range; trigram **không làm** theo D2 — prefix+AND đủ cho golden hiện tại);
> `Snapshot.search` dựng lại mỗi lần load; `GET /v1/search` (summary+`score`,
> `total` trước phân trang); DB5 backfill thật trong TX publish (`price_value`,
> `search_text`, `sys_search_term`, `avg_doc_len`, `index_format`). Verify:
> `cargo test -p search -p data -p cmds` + clippy workspace sạch, smoke-dot3 ALL OK.

**File**

```text
pkgs/backend/crates/libraries/search/Cargo.toml
pkgs/backend/crates/libraries/search/src/{lib,normalize,bm25}.rs (+ tests/golden.rs)
pkgs/backend/crates/features/data/src/{store,store_pg,warm_start,refresh}.rs
sql/postgres/06-create-search-storage.sql + sql/mysql/06-create-search-storage.sql
pkgs/backend/crates/cmds/src/api/{v1,modules}.rs   (routes search/filters/products/product/compare)
```

**Bước**

1. `search` crate (thuần thuật toán, xem `docs/09-search-architecture.md`):
   - `Index::build(&[Document])`; `search(request) -> (Vec<Hit>, total)`.
   - Normalize/tokenize: lowercase, bỏ dấu tiếng Việt (bảng map thủ công),
     stopword, `đ→d`.
   - BM25 `k1=1.2`, `b=0.75` + field boost; radix trie prefix; golden ranking
     viết trước khi implement.
2. `data` store (Postgres, `docs/09 §7–8`): trait `CatalogStore`
   (`load_active`/`publish`/`gc`), DDL `sql/*/06-create-search-storage.sql`,
   warm start 3 bước DB → `snapshot.json` → Sheet, publish write-through
   (không ghi DB khi `sha8` không đổi), `report.storage`.
3. Routes (mỗi route một file, input riêng):
   | Path | Input | Ghi chú |
   |---|---|---|
   | `GET /api/<slug>/v1/search` | `SearchInput { q, type?, life_stage?, health_need?, species?, brand?, price_min?, price_max?, limit?, offset? }` | `check`: `q` 1–100, limit ≤ 50; `type`/`health_need` nhận nhiều giá trị (repeat hoặc `a,b`, OR) |
   | `GET /api/<slug>/v1/filters` | `EmptyInput` | trả `filters` |
   | `GET /api/<slug>/v1/products` | `ProductsInput { type?, life_stage?, health_need?, species?, brand?, price_min?, price_max?, limit?, offset? }` | cùng filter như search (không `q`), limit ≤ 50; **list không detail fields (`description`, `ingredients`, `highlights`, `warnings`)** |
   | `GET /api/<slug>/v1/product` | `ProductInput { id }` | 404 nếu không có |
   | `GET /api/<slug>/v1/compare` | `CompareInput { ids: String }` | split `,`, 1–4, unique |
4. `compare` trả flat `[{ id, name, …, nutrition }]`, giữ thứ tự `ids`; id lạ → bỏ qua.
5. Tất cả controller đọc `runtime.snapshot()`; không query DB/Sheet
   (DB chỉ đọc lúc boot/refresh qua `data` store).
6. Test từng route: 200, 422 (limit/quá 4), 404 (product), encoding tiếng Việt.

**Done:** REST trả dữ liệu Snapshot, không I/O ngoài RAM trên request path.
**Verify:** `cargo test -p search -p data -p cmds`.

---

## M1.6 — Live qua nginx

> **DONE (2026-12-13)** ở mức backend: `scripts/smoke-dot3.sh` boot CSV mode, chờ Ready, assert products/filters/compare/GraphQL data + `screen(home)`/webhook 401 — ALL OK. Chạy stack nginx+Astro đầy đủ vẫn làm thủ công khi deploy (compose); `PUBLIC_USE_MOCK=false` + GraphQL loopback đã nối qua `fetchScreen`.
> **Chưa verify (2026-12-14):** script boot **thẳng** `$BIN server` trên `PUBLIC_TCP` (không qua nginx), nên các dòng dưới đây (Host thật, `graphql_gate` từ ngoài → 404, HTTP cache) mới chỉ đúng ở tầng backend. Search trong script chưa có vì M1.5b chưa làm.

**Bước**

1. Set `PUBLIC_USE_MOCK=false` khi build frontend; `INTERNAL_GRAPHQL_URL` base
   `http://127.0.0.1:80` (Astro gọi qua nginx).
2. Chạy stack dev: nginx + astro + api + Postgres (admin chưa cần).
3. Kiểm tra:
   - `GET /` (Host petverse.vn) → HTML có sản phẩm thật.
   - `GET /api/petverse/v1/products` → JSON.
   - `POST /api/petverse/v1/graphql` từ loopback → 200; từ ngoài → 404 (`graphql_gate` đã có
     ở `conf/nginx/lua/lc/internal.lua`). Ảnh qua `/images/…` public (filemap S3.1 chưa làm).
4. Thêm script `scripts/smoke-dot3.sh`:
   - health, products, search, product, compare, graphql.
   - Assert HTTP code + một field.

**Done:** home/search/product render dữ liệu thật, không mock.
**Verify:** chạy script, tất cả pass.

---

## M1.7 — Webhook refresh

> **DONE (2026-12-13).** `POST /api/webhook/<slug>` HMAC-SHA256 + timestamp ±300 s + rotation `_NEXT`, trả 202 và refresh nền. Handler là Actix resource thô đăng ký qua `Configure` (`api/src/webhook.rs`) vì dispatcher hiện không đưa header/raw-body cho handler.

**File:** `features/api/src/routes/webhook.rs`, `features/data/src/refresh.rs`

**Bước**

1. `POST /api/webhook/<slug>`:
   - Header `X-Signature: sha256=<hex>`, `X-Timestamp: <unix>`.
   - HMAC-SHA256 body với `REFRESH_SECRET_<SLUG>` (uppercase, `-` → `_`).
   - Timestamp lệch > 300s → 401; sai chữ ký → 401; slug lạ → 404.
   - Hợp lệ → trigger refresh async, trả `202`.
2. Hỗ trợ rotation: thử secret hiện tại, nếu fail thử `_NEXT`.
3. Không log body/secret; chỉ log slug + kết quả.
4. Test: đúng/sai chữ ký, timestamp cũ, slug lạ, rotation.

**Done:** webhook refresh không chặn request; replay cũ bị từ chối.
**Verify:** `cargo test -p api webhook`.

---

## M1.8 — Frontend parity (đối chiếu Figma)

> **P0/P1 DONE (`b353b3e`). P2 (product detail) DEFERRED theo quyết định 2026-12-13** — phụ thuộc kiến trúc dữ liệu detail; kèm theo `/v1/product` và cột `ingredients/highlights/warnings` cũng hoãn. **P3 (desktop) DEFERRED** sau Đợt 3 như ghi chú gốc.
>
> **Trạng thái thật (2026-12-14, codegraph):** FE **đã viết xong** khung detail —
> `pages/product/[id].astro` + `ProductDetail.svelte` (tabs Nổi bật/Thành Phần/
> Thông tin, đọc `highlights`/`warnings`/`ingredients`/`description`, bảng DMB),
> `fetchProduct` gọi `GET /v1/product?id=`. Thiếu ở backend: `catalog::Product`
> chỉ có `description` (không 3 field detail; TS `mocks/products.ts` đã khai),
> `data/normalize.rs` cố ý bỏ qua cột detail, **route `/v1/product` chưa tồn tại**
> (v1 hiện chỉ health/feedback/graphql/filters/products/compare) ⇒ live 404.
> GraphQL `product(id)` cũng mới trả `description` — chỉ cần mở rộng nếu sau này
> bỏ CSR detail.
>
> **DONE (2026-12-14):** backend contract đã khớp FE — `catalog::Product` thêm
> `ingredients`/`highlights`/`warnings` (serde-default, snapshot cũ vẫn đọc được);
> `normalize` split/trim + truncate kèm warning theo `docs/08 §3.1/§3.5`
> (ingredients ≤2000, highlights ≤5×200, warnings ≤3×500); **route
> `GET /v1/product?id=`** (200 full / 404 lạ / 422 rỗng); GraphQL `product(id)`
> mở rộng 3 field; `compare` mang theo detail (`docs/08 §3.5`); list/search vẫn
> omit cả 4 field. Verify: test modules + smoke-dot3 (fixture good đã thêm cột).

Nguồn: `docs/design.json` (Mobile `Home/Search/Search - Filter/Search -
Compare` + product detail 3957:12251). Phụ thuộc: M1.2 (detail fields),
M1.4/M1.5 (detail + `total` + server filters).

**FE-P0 — Search nhìn đúng Figma**

1. Tokens (`styles/global.css`, `tailwind.config.mjs`): ink `#2A4659`,
   CTA `#FBAB45`, cream `#FCF0DD`; body font Lato. Giữ `primary` cho chữ để
   ít vỡ test nhất; cập nhật `figmaFonts.test`.
2. `ProductCard.svelte`: render `image_url` (qua `imageUrl()`), dòng brand
   12px, grid 2 cột 164×342 (`global.css .lc-product-grid`), nút compare
   persistent qua `compareStore.has/toggle` (“Đã chọn” xanh `#00A52F`),
   bỏ timer 2s.
3. `SearchBox.svelte`: header `{total} Sản phẩm` từ API; gửi **toàn bộ**
   filter (type/stage/need/species/brand/price_min/max) lên `/v1/search`,
   bỏ `applyFiltersToResults` phía client; sync URL đủ category.
4. `mocks/filters.ts`: giá = 4 khoảng VND map `price_min/max`;
   `digestion → digestive`. Home chips: `index.astro` truyền `onSelect`
   → `/search?type=…`, `wet_treat → type=wet,treat` (`homeChips.ts`).

**FE-P1 — Compare flow**

5. `CompareBar.svelte` (mới): fixed bottom 393×97, thumbnail đã chọn +
   “So Sánh Ngay”, hiện khi count > 0 (search/category).
6. Guard cùng `product_type` (fetch metadata ids đã chọn) → popup
   “Không thể so sánh khác loại” (design 3902:10373) + “Đã Hiểu”.
7. Popup “Chọn sản phẩm” (design 3904:10528): `products?type=…`, search
   nội bộ, toggle, OK enable khi ≥ 2.
8. Xoá dead code `CompareDrawer/Button/Badge` (kèm `$state.raw` invalid
   Svelte 4) hoặc revive đúng design; test guard/picker.

**FE-P2 — Product detail**

9. `pages/product/[id].astro`: breadcrumb (Trang Chủ > brand > tên), ảnh
   345×345, brand/tên/giá, chip `product_type` + `life_stage`.
10. Tabs ⭐️ Nổi bật / Thành Phần / Thông tin sản phẩm: xanh `highlights`,
    cam `warnings`, `ingredients`, `description` + bảng nutrition DMB.
11. “Sản phẩm khác từ \<brand\>” + “Xem thêm”: `products?brand=…` (3 card
    144×226). Mở rộng GraphQL `product(id)` query (brand/type/stage/
    nutrition/healthNeeds/ingredients/highlights/warnings).

**FE-P3 — Desktop (để sau Đợt 3)**

12. Breakpoint 393 → container 792/1440, header nav, home chips 3 cột.
    Design không có search-results desktop → chỉ cần không vỡ.

**Done:** P0+P1+P2 đúng Figma trên mobile 393; server `total`/filter đúng
(không lọc client sau khi search server).
**Verify:** `cargo test -p catalog` (detail fields round-trip) +
`npm test` (figmaFonts, card/compare guard, filter mapping).

**Ghi chú triển khai (demo branch `feat/dot3-demo-snapshot`, 2026-12-11) —
điểm đã chốt khác bản nháp ở trên:**

- **Compare bar chỉ ở trang danh sách** (`/search`, `/category/*`): Figma
  `Home` (3813:3 / 3826:864 / 3828:1904) không có lưới sản phẩm lẫn bar;
  bar chỉ xuất hiện trong `Search - Compare` sau khi chọn. Đừng mount
  `CompareBar` ở home/detail nữa (đã gỡ, có test chống tái phát).
- **Product detail không có nút “So sánh”** (Figma detail `3943:11581` /
  `3960:12256` chỉ có tabs + “Sản phẩm khác từ …”): muốn so sánh quay lại
  trang danh sách. Detail chạy CSR qua `GET /v1/product?id=` (island
  `ProductDetail.svelte`), không dùng GraphQL SSR.
- **Home đúng Figma:** ô tìm kiếm submit → điều hướng `/search?q=…`
  (`SearchBox submitTo`), chips → `/search?…`, có block FeedbackForm
  (“Chưa tìm thấy loại hạt/pâté bạn cần?”). Không còn lưới demo ở `/`;
  xem dữ liệu mẫu qua `/search?q=` hoặc `/category/...`.
- **`/search` tự chạy từ URL:** vào bằng `?q=` hoặc chỉ filter (chip/link,
  không kèm `q`) → tự search một lần; không có `q` dùng `/v1/products`.
  SSR demo lọc snapshot theo mọi param (kể cả chỉ `health_need`) để share
  link có kết quả ngay.

---

## M2 — Cache, versioning, rate limit

### M2.1 — Cache policy

> **DONE (2026-12-13)** trừ bước 4: Astro `middleware.ts` đặt `Cache-Control: public, max-age=60, SWR=300` + `X-Accel-Expires: 60` cho HTML (trừ `/search` → `no-store`, bỏ qua `_astro`); REST/GraphQL trả `no-store` từ backend. `/img/` header chờ S3.1 (chưa có route/proxy ảnh — backend lẫn nginx đều chưa có `/img/`; thuộc `dot-5`).

**Bước**

1. Astro set header cho HTML public:
   - `Cache-Control: public, max-age=60, stale-while-revalidate=300`.
   - `X-Accel-Expires: 60` (nginx dùng).
2. REST `/v1/*`: `Cache-Control: no-store` + nginx bypass (đã cấu hình).
3. GraphQL: `Cache-Control: no-store` (SSR tự cache HTML).
4. `/img/`: `Cache-Control: public, max-age=86400, immutable` (ảnh theo
   `dest` + tên file; đổi ảnh thì đổi tên/version).

### M2.2 — `X-Data-Version` + `ETag`/304

**File:** `crates/cmds/src/api/modules.rs` (Configure), `restapi` output không đổi.

> **PARTIAL (2026-12-13).** `X-Data-Version` + `ETag` + `Cache-Control: no-store` đã có trên REST/GraphQL qua hook mới `Output::extra_headers()` (`library-restapi` + `module.rs` chèn header lúc build response); test assert header + đổi version. **304/`If-None-Match` DEFERRED**: dispatcher chưa đưa header cho handler nên chưa đọc được `If-None-Match` — cần mở rộng `library-restapi` (đưa request headers vào handler context).
>
> **Trạng thái thật (2026-12-14, codegraph):** `if-none-match`/`if_none_match` = **0 symbol**
> toàn workspace; `library-restapi` **không có** đường nào nhận request headers
> (không `HeaderMap`, không `req.headers`) — đây là việc chính của M2.2. Phần
> “thêm `X-Data-Version`” ở bước 1 đã xong; chỉ còn 304 + `X-Data-Version` trên
> `/health` ready (bước 3) cần kiểm.
>
> **DONE (2026-12-14):** 304 làm ở tầng dispatcher (`library-restapi/src/module.rs`)
> — so `If-None-Match` (kể cả `W/` yếu, danh sách, `*`) với `ETag` output vừa tạo,
> GET/HEAD khớp → `304` không body; không cần đổi `Handler` trait. `/health` ready
> trả thêm `X-Data-Version`/`ETag`. Verify: `etag_304_and_stale_200` + smoke-dot3.

**Bước**

1. Middleware (Configure) resolve slug từ path (`/api/<slug>/...`), đọc
   `runtime.data_version`, thêm `X-Data-Version`.
2. Với GET/HEAD thành công: `ETag: "<data_version>"`; nếu
   `If-None-Match` khớp → `304` không body.
3. `X-Data-Version` cũng trả trên `/health` ready.
4. Test: ETag đổi sau refresh; `If-None-Match` → 304; 304 không có body.

### M2.3 — Rate limit

> **DONE (2026-12-13)** ở mức cấu hình: `limit_req_zone` feedback/search + `limit_req_status 429` trong `conf/nginx/http.conf`; locations đặt trước regex REST chung + `error_page 429 = @too_many` trả JSON trong `01-public.conf`. Chưa chạy `nginx -t`/curl lặp trong môi trường này (không có openresty local) — kiểm chứng khi chạy stack. Zone `search` đã khai nhưng route backend còn chờ M1.5b.

**File:** `conf/nginx/http.conf` (khai báo `limit_req_zone`, http context) +
`conf/nginx/http.d/vhost/01-public.conf` (location `search`/`feedback` đặt **trước**
regex REST chung; `error_page 429 = @too_many` trả JSON)

**Bước**

1. `limit_req_zone $binary_remote_addr zone=feedback:10m rate=10r/m;`
2. `limit_req_zone $binary_remote_addr zone=search:10m rate=5r/s;`
3. Áp vào location feedback (burst 5 nodelay) và search (burst 10).
4. `limit_req_status 429`; trả JSON? nginx trả HTML mặc định — thêm
   `error_page 429 = @too_many` trả JSON `{ "error": "rate limited" }`.
5. Test bằng `curl` lặp; assert 429 sau ngưỡng.

### M2.4 — Metrics tenant label (tuỷ chọn)

Nếu `actix-web-prom` hỗ trợ label tĩnh theo module, thêm `tenant` label; nếu
không, ghi nhận ở log. Không chặn MVP.

---

## Checkpoint C3

> **Cập nhật (2026-12-14):** `REST search`, `REST product`, `ETag → 304` **đã pass**
> ở tầng backend (unit test + `smoke-dot3.sh`). Chỉ còn `Rate limit` (+ kiểm tra
> Host/`graphql_gate`) cần stack nginx thật mới assert 429 — thuộc verify khi
> deploy, không chặn code Đợt 3.

| Kiểm tra | Lệnh | Kỳ vọng |
|---|---|---|
| Unit backend | `cargo test -p data -p search -p storefront -p cmds` | xanh |
| Warm start | chạy binary với DB down + snapshot có sẵn | `/` 200 (fallback file, `source=file`) |
| GraphQL | query product | đúng dữ liệu |
| REST | search/filter/product/compare | 200 |
| ETag | gọi 2 lần | lần 2 304 |
| Rate limit | spam search/feedback | 429 |
| Live | `scripts/smoke-dot3.sh` | pass |
| Mock | `grep -rn "PUBLIC_USE_MOCK" dist/` | nhánh mock bị loại |

## Rủi ro

| Rủi ro | Chặn |
|---|---|
| Sheet đổi cột | Header lowercase + validate required; report.json chỉ rõ row/field |
| 1 row lỗi làm sập cả site | All-or-nothing **giữ snapshot cũ**, không publish bản lỗi |
| Snapshot lớn (>RAM) | MVP chấp nhận (JSON); đo kích thước, nếu > 50MB mới tính bincode/nén |
| GraphQL N+1 | Snapshot RAM + DataLoader; không có I/O |
| SSR gọi GraphQL sai slug | Slug lấy từ `locals.site`, không hard-code |
| Cache HTML dính dữ liệu tenant khác | Cache key `$host`; test 2 Host |
| `ETag` trùng sau refresh | `data_version` có timestamp + hash nội dung |
| Search tiếng Việt sai dấu | Test fixture có/không dấu; normalize bảng map |
