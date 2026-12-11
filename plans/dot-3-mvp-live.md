# Đợt 3 — MVP live (Sheet → Snapshot → API)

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

## Thứ tự

```text
M1.1 config/runtime
M1.2 Sheet + normalize + validate
M1.3 Snapshot persist + warm start + refresh
M1.4 GraphQL read-only
M1.5 REST read-only
M1.6 live qua nginx
M1.7 webhook
M2.1 cache → M2.2 ETag/X-Data-Version → M2.3 rate limit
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
2. `TenantRuntime` mở rộng:
   ```rust
   pub struct TenantRuntime {
       pub slug: String,
       pub tenant_id: i64,
       pub brand: String,
       pub sheet_id: String,
       pub data_dir: PathBuf,
       snapshot: RwLock<Arc<Snapshot>>,
       data_version: RwLock<String>,
       last_refresh: RwLock<Option<DateTime<Utc>>>,
   }
   ```
   - `snapshot()` trả `Arc<Snapshot>` (clone rẻ).
   - `status()` → `Ready` nếu snapshot đã load (kể cả rỗng), `NotReady` khi chưa.
   - `publish(snapshot, version)` swap cả hai dưới lock.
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
   - `health_need`: danh sách canonical trong `core`.
   - **Dry matter:** `dmb(x, moisture) = x / (100 - moisture) * 100`; nếu
     moisture ≥ 100 hoặc thiếu → lỗi row.
   - Giá: parse số + đơn vị, giữ string hiển thị gốc.
4. `validate.rs`:
   - Required: `id`, `name`, `product_type`; `id` unique.
   - Nutrition: mỗi field 0–100, `protein + fat + fiber + carb <= 100` (dung sai
     1.0) — nếu vượt, row lỗi.
   - Filter/navigation: `id`/`label`/`url` bắt buộc.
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
       pub products: Vec<Product>,
       pub by_id: HashMap<String, usize>,
       pub nutrition: HashMap<String, NutritionProfile>,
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

## M1.4 — GraphQL read-only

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
2. `GraphqlRequest { query, variables: Option<Value>, operation_name: Option<String> }`
   implement `Input` + `check()` (query không rỗng).
3. `GraphqlOutput(serde_json::Value)` implement `Output`; GraphQL lỗi vẫn trả
   HTTP 200 + `errors` (chuẩn GraphQL).
4. Route trong `tenant_module`:
   `Route::new("/api/<slug>/graphql", "GraphqlRequest", Method::POST)`.
   Controller lấy `runtime.snapshot()`, dựng `Schema::build(Query, EmptyMutation, EmptySubscription).data(snapshot).data(loader)` rồi `execute(request).await`.
5. `loader.rs`: `DataLoader` cho `nutrition(product_id)` — dù Snapshot là RAM,
   giữ interface để sau này đổi nguồn.
6. Context chỉ chứa snapshot của tenant hiện tại; **không** cho query chọn
   tenant khác.
7. Test: query mẫu trả đúng; product không tồn tại → `null` (không 500);
   introspection bật ở dev, tắt ở prod (env `GRAPHQL_INTROSPECTION`).

**Done:** Astro SSR lấy được layout + product qua GraphQL.
**Verify:** `cargo test -p graphql`; `curl -X POST .../api/petverse/graphql -d '{"query":"{ siteInfo { copyright } }"}'`.

---

## M1.5 — REST read-only + search

**File**

```text
pkgs/backend/crates/libraries/search/Cargo.toml
pkgs/backend/crates/libraries/search/src/{lib,normalize,tokenize,index,bm25,trie,trigram,range}.rs
pkgs/backend/crates/features/data/src/{store,store_pg,warm_start,refresh}.rs
sql/postgres/06-create-search-storage.sql + sql/mysql/06-create-search-storage.sql
pkgs/backend/crates/features/api/src/routes/{search,filters,products,product,compare}.rs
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
   | `GET /api/<slug>/v1/search` | `SearchInput { q, type?, life_stage?, health_need?, species?, brand?, price_min?, price_max?, limit?, offset? }` | `check`: `q` 1–100, limit ≤ 50 |
   | `GET /api/<slug>/v1/filters` | `EmptyInput` | trả `filters` |
   | `GET /api/<slug>/v1/products` | `ProductsInput` | limit ≤ 50 |
   | `GET /api/<slug>/v1/product` | `ProductInput { id }` | 404 nếu không có |
   | `GET /api/<slug>/v1/compare` | `CompareInput { ids: String }` | split `,`, 1–4, unique |
4. `compare` trả flat `[{ id, name, …, nutrition }]`, giữ thứ tự `ids`; id lạ → bỏ qua.
5. Tất cả controller đọc `runtime.snapshot()`; không query DB/Sheet
   (DB chỉ đọc lúc boot/refresh qua `data` store).
6. Test từng route: 200, 422 (limit/quá 4), 404 (product), encoding tiếng Việt.

**Done:** REST trả dữ liệu Snapshot, không I/O ngoài RAM trên request path.
**Verify:** `cargo test -p search -p data -p api`.

---

## M1.6 — Live qua nginx

**Bước**

1. Set `PUBLIC_USE_MOCK=false` khi build frontend; `INTERNAL_GRAPHQL_URL` base
   `http://127.0.0.1:80` (Astro gọi qua nginx).
2. Chạy stack dev: nginx + astro + api + Postgres (admin chưa cần).
3. Kiểm tra:
   - `GET /` (Host petverse.vn) → HTML có sản phẩm thật.
   - `GET /api/petverse/v1/products` → JSON.
   - `POST /api/petverse/graphql` từ loopback → 200; từ ngoài → 404 (`graphql_gate` đã có
     ở `conf/nginx/lua/lc/internal.lua`). Ảnh qua `/images/…` public (filemap S3.1 chưa làm).
4. Thêm script `scripts/smoke-dot3.sh`:
   - health, products, search, product, compare, graphql.
   - Assert HTTP code + một field.

**Done:** home/search/product render dữ liệu thật, không mock.
**Verify:** chạy script, tất cả pass.

---

## M1.7 — Webhook refresh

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

## M2 — Cache, versioning, rate limit

### M2.1 — Cache policy

**Bước**

1. Astro set header cho HTML public:
   - `Cache-Control: public, max-age=60, stale-while-revalidate=300`.
   - `X-Accel-Expires: 60` (nginx dùng).
2. REST `/v1/*`: `Cache-Control: no-store` + nginx bypass (đã cấu hình).
3. GraphQL: `Cache-Control: no-store` (SSR tự cache HTML).
4. `/img/`: `Cache-Control: public, max-age=86400, immutable` (ảnh theo
   `dest` + tên file; đổi ảnh thì đổi tên/version).

### M2.2 — `X-Data-Version` + `ETag`/304

**File:** `features/api/src/middleware.rs` (Configure), `restapi` output không đổi.

**Bước**

1. Middleware (Configure) resolve slug từ path (`/api/<slug>/...`), đọc
   `runtime.data_version`, thêm `X-Data-Version`.
2. Với GET/HEAD thành công: `ETag: "<data_version>"`; nếu
   `If-None-Match` khớp → `304` không body.
3. `X-Data-Version` cũng trả trên `/health` ready.
4. Test: ETag đổi sau refresh; `If-None-Match` → 304; 304 không có body.

### M2.3 — Rate limit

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

| Kiểm tra | Lệnh | Kỳ vọng |
|---|---|---|
| Unit backend | `cargo test -p data -p search -p graphql -p api` | xanh |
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
