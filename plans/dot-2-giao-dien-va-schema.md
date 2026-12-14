# Đợt 2 — Giao diện & schema thật

> **Lịch sử:** các đường dẫn `features/api`/`features/graphql` trong file này là
> cấu trúc trước `e7e139f` (2026-12-14). Hiện tại: `features/api` → `crates/cmds`
> (`api/` là module), `features/graphql` → `features/storefront`, envelope →
> `libraries/restapi/src/graphql.rs`.

**Mục tiêu:** `backend` chạy được với bundle trên UDS + loopback, có
`/health` và `/feedback`; Postgres có schema đích (RBAC, host-slug, platform
tenant); frontend render bằng dữ liệu bundle (brand/theme/files).

**Phụ thuộc:** Đợt 1 xong (1A–1E; restapi có `serve(path, state, configures)`,
component + YAML assembly; `bundle`; D1).
**Ước lượng:** 1.5–2 tuần. Backend (A2/A3/D2) và frontend (F2/F3) song song.
**Docs:** `docs/02 §3–4`, `docs/03`, `docs/05 §3 + §10 (D2)`, `docs/06 §8`.

> **Trạng thái (2026-12-10):** Đợt 2 **DONE** (commit backend `e763050` + frontend
> cùng đợt). D2.1/D2.2/D2.4/D2.6/D2.7/D2.10 đã xong ở Track A; D2.8 FK secret
> thêm ở đợt này (PG + MySQL). Lệch nhỏ so với plan chữ: feedback trả **202**
> (đã ghi `docs/architecture.md §6`); `fetchCompare` dùng `URLSearchParams`
> nên dấu phẩy thành `%2C` (backend decode lại); hàm POST feedback giữ tên
> `submitFeedback`; F2.2 mới làm phần kiểm chứng được (a11y label, URL sync),
> polish Figma sâu để Đợt 6.

## Thứ tự

```text
A2.3 (serve_all) → A2.1 (metrics) → A2.2 (DB guard)
A3.1 (health) → A3.2 (feedback) → A3.3 (nginx/UDS)
D2.1 → D2.4 → D2.3 (seeds) → D2.6 → D2.8 → D2.10 (index)
F2.1 → F2.2 → F2.3
F3.1 → F3.2 → F3.3
```

---

## A2 — Hạ tầng `library-restapi` / `api`

### A2.3 — Nhiều listener trong một runtime — **DONE**

**Vì sao:** `serve` hiện chỉ bind một UDS. Plan v7 cần:
public UDS + `127.0.0.1:8080`, và admin UDS riêng (Đợt 4).

**File**

- `pkgs/backend/crates/libraries/restapi/src/serve.rs`
- `pkgs/backend/crates/features/api/src/main.rs` (mới, tối thiểu)
- `pkgs/backend/Cargo.toml` (thêm member)

**Bước**

1. Thêm enum + struct:
   ```rust
   pub enum Binding { Uds(PathBuf), Tcp(SocketAddr) }
   pub struct Listener {
       pub bindings: Vec<Binding>,
       pub configures: Vec<Configure>,
   }
   pub async fn serve_all(listeners: Vec<Listener>, state: AppState) -> Result<(), Error>;
   ```
2. `serve(path, state, configures)` giữ nguyên chữ ký (1A.6) và gọi
   `serve_all(vec![Listener { bindings: vec![Binding::Uds(path.into())], configures }], state)`.
3. `serve_all`:
   - Xoá socket cũ cho từng `Binding::Uds`.
   - Tạo **một** `HttpServer` cho mỗi `Listener`, `.bind_uds`/`.bind` từng binding,
     dùng chung `AppState` (clone) và prometheus registry.
   - Chạy song song bằng `futures::future::try_join_all` (thêm `futures` nếu cần)
     hoặc `tokio::try_join!` cho 2 listener.
   - Graceful shutdown: giữ `ServerHandle` nếu cần (Đợt 6).
4. `api` binary:
   - Đọc env tối thiểu: `BUNDLE_FILE`, `PUBLIC_SOCK`, `PUBLIC_TCP`
     (default `127.0.0.1:8080`).
   - Tạo `AppState::stateless()` (Đợt 2 chưa cần DB).
   - Public listener: UDS + TCP, cùng `configures`.
   - Chưa mount admin (Đợt 4).
5. Test:
   - `serve_all` không dựng được trong unit test; test `Listener` bằng
     `test::init_service` với cùng `Configure`.
   - Test xoá socket cũ (tạo file rác rồi gọi `serve_all` ở integration test có
     timeout, hoặc tách hàm `prepare_bindings`).

**Done:** `cargo run -p api` mở cả UDS và `127.0.0.1:8080`, `/healthz` trả `ok`
trên cả hai.
**Verify:** `cargo test -p library-restapi`; `curl --unix-socket /tmp/lc.sock http://localhost/healthz`; `curl 127.0.0.1:8080/healthz`.

> **Ghi chú:** `docs/03 §3.9` nói `serve` vẫn đăng ký `/metrics` trên socket
> public cho tới khi tách. A2.1 xử lý bằng nginx internal, không đổi route.

---

### A2.1 — `/metrics` chỉ qua internal listener — **DONE**

**File:** `conf/nginx/http.d/lazycat.conf`, `conf/nginx/http.d/vhost/01-public.conf`

**Bước**

1. Trong server public `:80`, thêm:
   ```nginx
   location = /metrics { return 404; }
   ```
   (đặt trước regex, hoặc dùng `^~ /metrics`).
2. Trong server `127.0.0.1:8081`:
   ```nginx
   location = /metrics {
       allow 127.0.0.1; deny all;
       proxy_pass http://backend;
   }
   ```
3. Kiểm tra block public không proxy `/healthz`, `/metrics`, `/internal/`.
4. `nginx -t` trong image build.

**Done:** `curl 127.0.0.1:8081/metrics` trả Prometheus; `curl :80/metrics` 404.
**Verify:** `nginx -t -c ...`; test bằng `curl` trên container.

---

### A2.2 — Admin DB-down → 503 (không thêm `try_database`) — **DONE**

**Bối cảnh:** `docs/03 §7` chốt **không thêm** `AppState::try_database`. DB-down
là chuyện của admin scope.

**File**

- `pkgs/backend/crates/libraries/restapi/src/state.rs`
- `pkgs/backend/crates/features/api/src/admin.rs` (mới, guard)

**Bước**

1. `AppState` thêm:
   ```rust
   pub fn has_database(&self) -> bool { self.resolver.is_some() }
   ```
2. Admin scope (Đợt 4 sẽ dùng) bọc bằng middleware:
   ```rust
   // nếu !state.has_database() → 503 + Retry-After: 5
   ```
   Ở Đợt 2 chỉ cần hàm `admin_db_guard(state) -> Result<(), ApiError>` + test,
   chưa mount route.
3. Test: `AppState::stateless()` → guard trả 503; `AppState::new()` (nếu có DB
   test) → Ok.

**Done:** guard có test; `database()` vẫn panic như cũ (có chủ đích).
**Verify:** `cargo test -p library-restapi state`.

---

## A3 — API tối thiểu

### A3.1 — `GET /api/<slug>/v1/health` — **DONE**

**File**

```text
pkgs/backend/crates/features/data/Cargo.toml        # skeleton, chỉ config + status
pkgs/backend/crates/features/data/src/lib.rs
pkgs/backend/crates/features/data/src/tenant.rs     # TenantRuntime
pkgs/backend/crates/features/api/src/modules.rs     # tenant_module(slug, runtime)
```

**Bước**

1. `data::TenantRuntime` (Đợt 2 chỉ có metadata):
   ```rust
   pub struct TenantRuntime {
       pub slug: String,
       pub tenant_id: i64,
       pub brand: String,
       pub status: RwLock<TenantStatus>,
   }
   pub enum TenantStatus {
       NotReady,
       Ready { data_version: String, last_refresh: String },
   }
   ```
2. `tenant_module(slug, runtime) -> Module`:
   - `GET /api/<slug>/v1/health`, input `EmptyInput` (thêm vào `core`/`api`),
     controller đọc `runtime.status`:
     - `Ready` → `HealthOutput { status: "ok", data_version, last_refresh }`.
     - `NotReady` → `Err(ApiError::service_unavailable("snapshot not ready").retry_after(5))`.
   - Controller capture `Arc<TenantRuntime>`, không parse slug từ path.
3. `api` build module từ bundle (`data::load_bundle`) — Đợt 2 chỉ build từ file,
   chưa Snapshot. Nếu bundle thiếu → không build tenant module; `/healthz` vẫn
   sống.
4. Test:
   - NotReady → 503 + `Retry-After`.
   - Ready → 200 JSON có `data_version`.
   - slug lạ không có route → 404.

**Done:** health phản ánh đúng trạng thái runtime.
**Verify:** `cargo test -p data -p api`; `curl --unix-socket ... /api/petverse/v1/health`.

---

### A3.2 — `POST /api/<slug>/v1/feedback` — **DONE**

**File**

```text
pkgs/backend/crates/features/feedback/Cargo.toml
pkgs/backend/crates/features/feedback/src/lib.rs
pkgs/backend/crates/features/feedback/src/input.rs
```

**Bước**

1. `FeedbackInput { message: String, product_name: Option<String> }`:
   - `check()`: `message.trim()` không rỗng, ≤ 2000 ký tự; `product_name` ≤ 200.
2. `feedback::append(data_dir, slug, input)`:
   - `slug` phải khớp registry (truyền vào từ module capture, không lấy từ body).
   - Tạo `DATA_DIR/feedback/` nếu chưa có; append một dòng JSON
     `{ ts, slug, message, product_name }` + `\n`.
   - Không log nội dung; chỉ log `slug` + độ dài.
3. Route trong `tenant_module`:
   - `POST /api/<slug>/v1/feedback`, controller gọi `append`.
   - Thành công → `202 Accepted` (chốt **202**; ghi vào
     `docs/architecture.md §6` khi làm, vì bảng hiện chỉ liệt kê mã lỗi).
   - File lỗi → 500.
4. Test:
   - 200/202 với body hợp lệ, file có đúng 1 dòng.
   - 422 message rỗng/quá dài.
   - slug không nằm trong registry → 404 (không tạo file `../`).
   - `product_name` có ký tự lạ vẫn an toàn (chỉ là JSON string).

**Done:** feedback ghi JSONL, không path traversal, không log nội dung.
**Verify:** `cargo test -p feedback -p api`.

---

### A3.3 — Chạy qua Unix socket + nginx thật — **DONE**

**File:** `conf/nginx/http.d/vhost/01-public.conf`, `Earthfile` (dev target nếu có)

**Bước**

1. Đảm bảo `upstream backend { server unix:/var/run/backend.sock; }`.
2. Chạy `backend` với `PUBLIC_SOCK=/tmp/backend.sock` (dev) hoặc
   `/var/run/backend.sock` (container).
3. `curl --unix-socket` gọi health/feedback.
4. Qua nginx: `curl -H 'Host: petverse.vn' http://127.0.0.1/api/petverse/v1/health`.
5. Thêm `location = /healthz` cho internal listener (đã có) và public block trả
   404 cho `/healthz` nếu chưa.

**Done:** request đi `client → nginx → UDS → api` trả đúng.
**Verify:** script `scripts/smoke-dot2.sh` (mới) chạy 3 lệnh curl, exit != 0 nếu
sai.

---

## D2 — Schema đích

> Chạy trên Postgres trống hoặc DB có migration; mỗi bước là một file SQL mới
> trong `sql/postgres/migrations/` (hoặc sửa file bootstrap nếu chưa release).
> MySQL: mirror cột/constraint, bỏ trigger PG.

### D2.1 — `sys_tenant` thêm brand/theme/active

```sql
ALTER TABLE sys_tenant
  ADD COLUMN IF NOT EXISTS brand  VARCHAR(200) NOT NULL DEFAULT '',
  ADD COLUMN IF NOT EXISTS theme  JSONB NOT NULL DEFAULT '{}'::jsonb,
  ADD COLUMN IF NOT EXISTS active BOOLEAN NOT NULL DEFAULT TRUE;
```

- Giữ `host` PK, `id UNIQUE NOT NULL`.
- Thêm check `host = lower(host)` và `id > 0`.

**Done:** `\d sys_tenant` có 3 cột; insert thiếu brand vẫn OK (default).

### D2.2 — `sys_host_slug`

```sql
CREATE TABLE IF NOT EXISTS sys_host_slug (
  host VARCHAR(200) NOT NULL REFERENCES sys_tenant(host) ON DELETE CASCADE,
  slug VARCHAR(63)  NOT NULL,
  created_at TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (host, slug),
  CONSTRAINT ck_sys_host_slug_slug CHECK (slug ~ '^[a-z0-9-]+$')
);
```

- MVP invariant “1 slug/host” do exporter kiểm (D3/X1.3), không phải PK.
- Test: insert slug có chữ hoa → lỗi check.

### D2.3 — Seed platform tenant + sửa dev seed

**File:** `sql/postgres/dev/50-init-tenant.sql`, `uat/50-init-tenant.sql`,
`prod/50-init-tenant.sql` (+ MySQL tương ứng).

**Bước**

1. Thêm platform tenant (mọi env):
   ```sql
   INSERT INTO sys_tenant (host, id, brand, active)
   VALUES ('platform.internal', 1, 'Lazy Cat Platform', TRUE)
   ON CONFLICT (host) DO NOTHING;
   INSERT INTO sys_host_slug (host, slug)
   VALUES ('platform.internal', 'platform')
   ON CONFLICT DO NOTHING;
   ```
2. **Dev:** đổi tenant `localhost` từ `id=1` → `id=2`; thêm slug `petverse`.
   Cập nhật `sys_token_map.tenant_id` và `sys_oidc.tenant_id` từ `1` → `2`.
3. **UAT/prod:** kiểm tra không có tenant nào dùng `id=1`; nếu có, đổi sang id
   mới và cập nhật bảng con.
4. **Sequence:** `sys_tenant.id` hiện là `BIGINT NOT NULL` (không identity).
   - Nếu admin API tạo tenant với id do người dùng chọn (docs/05 §8): **không**
     cần sequence; kiểm tra id chưa tồn tại.
   - Nếu muốn auto-increment: đổi sang `GENERATED BY DEFAULT AS IDENTITY` ở D2.1,
     sau đó `setval(pg_get_serial_sequence('sys_tenant','id'), (SELECT MAX(id) FROM sys_tenant));`.
   - Chốt MVP: **id do admin chọn**, bỏ `setval`.

**Done:** dev có tenant 1 platform + tenant 2 localhost; token/OIDC trỏ đúng.
**Verify:** query `SELECT host,id FROM sys_tenant ORDER BY id;`.

### D2.4 — RBAC + key version

Tạo `sys_role`, `sys_role_map`, `sys_key_version` đúng `docs/05 §3.6–3.8`.
Bắt buộc:

- `parent_id` self-FK `ON DELETE SET NULL` + check `parent_id <> id`.
- `uk_sys_role_tenant_name`.
- `sys_role_map` unique `(tenant_id, oidc_claim, claim_value)`.
- `sys_key_version.key_hash UNIQUE`, `state IN ('active','retiring','retired')`.

**Done:** 3 bảng tồn tại; insert role parent cùng tenant OK, khác tenant bị API
chặn (Đợt 4).

### D2.5 — Validate cycle/depth

- **DB (hôm nay):** check self-parent; thêm test SQL cycle 2 bước để biết DB
  **không** chặn được (FK vòng) → ghi rõ.
- **API (Đợt 4, D3.2):** chạy CTE ancestry trước khi ghi `parent_id`; cycle →
  422; depth > 8 → 422.

**Done:** ghi chú trong `D3.2`; không giả vờ DB đã chặn cycle.

### D2.6 — `sys_sitemap.hidden` + `required_role_id`

```sql
ALTER TABLE sys_sitemap
  ADD COLUMN IF NOT EXISTS hidden BOOLEAN NOT NULL DEFAULT TRUE,
  ADD COLUMN IF NOT EXISTS required_role_id BIGINT REFERENCES sys_role(id) ON DELETE SET NULL;

ALTER TABLE sys_sitemap
  ADD CONSTRAINT ck_sys_sitemap_hidden_role
  CHECK (NOT hidden OR required_role_id IS NOT NULL);

CREATE INDEX IF NOT EXISTS idx_sys_sitemap_hidden ON sys_sitemap(tenant_id, hidden);
```

- Backfill: row cũ public → `hidden = FALSE`.
- `priority` đã sửa ở D1.1.

### D2.7 — `sys_filemap.required_role_id` + prefix check

```sql
ALTER TABLE sys_filemap
  ADD COLUMN IF NOT EXISTS required_role_id BIGINT REFERENCES sys_role(id) ON DELETE SET NULL;

ALTER TABLE sys_filemap
  ADD CONSTRAINT ck_sys_filemap_src_prefix CHECK (src LIKE '/%' AND src LIKE '%/');
```

### D2.8 — FK secret → `sys_token_map.id` — **DONE**

```sql
ALTER TABLE sys_tenant
  ADD CONSTRAINT fk_sys_tenant_jwt_secret
    FOREIGN KEY (jwt_secret) REFERENCES sys_token_map(id) ON DELETE SET NULL,
  ADD CONSTRAINT fk_sys_tenant_oidc_secret
    FOREIGN KEY (oidc_client_secret) REFERENCES sys_token_map(id) ON DELETE SET NULL,
  ADD CONSTRAINT fk_sys_tenant_session_secret
    FOREIGN KEY (session_secret) REFERENCES sys_token_map(id) ON DELETE SET NULL;

ALTER TABLE sys_oidc
  ADD CONSTRAINT fk_sys_oidc_jwt_secret
    FOREIGN KEY (jwt_secret) REFERENCES sys_token_map(id) ON DELETE SET NULL,
  ADD CONSTRAINT fk_sys_oidc_client_secret
    FOREIGN KEY (oidc_client_secret) REFERENCES sys_token_map(id) ON DELETE SET NULL,
  ADD CONSTRAINT fk_sys_oidc_session_secret
    FOREIGN KEY (session_secret) REFERENCES sys_token_map(id) ON DELETE SET NULL;
```

- Chạy sau D1.2 (tenant_id NOT NULL) và sau khi seed token tồn tại.
- Nếu DB cũ có ref mồ côi: `UPDATE ... SET jwt_secret = NULL WHERE jwt_secret NOT IN (SELECT id FROM sys_token_map);` trước khi thêm FK.

### D2.9 — Docs

Đã cập nhật trong đợt docs (`docs/05`, `docs/06`). Chỉ sửa nếu D2 lệch.

### D2.10 — Indexes — **DONE (Track A)**

Thêm vào `sql/postgres/99-create-indexes.sql`:

```sql
CREATE INDEX IF NOT EXISTS idx_sys_host_slug_slug ON sys_host_slug(slug);
CREATE INDEX IF NOT EXISTS idx_sys_role_tenant     ON sys_role(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_role_map_tenant ON sys_role_map(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_sitemap_hidden  ON sys_sitemap(tenant_id, hidden);
CREATE INDEX IF NOT EXISTS idx_sys_filemap_tenant  ON sys_filemap(tenant_id);
```

**Done/Verify:** bootstrap Postgres + MySQL chạy sạch; `\d+` các bảng có FK/index.

---

## F2 — Frontend dùng bundle

### F2.1 — Brand/theme từ `locals.site` — **DONE**

**File:** `src/components/Header.astro`, `Footer.astro`, `ThemeVars.astro`,
`src/layouts/*` (nếu có), `src/styles/theme.css`

**Bước**

1. `ThemeVars` render mọi token `--lc-*` từ `site.theme.tokens`; fallback về
   `theme.css` khi token thiếu.
2. `Header`/`Footer` nhận `site` (đã có) — bỏ hard-code `Lazy Cat Petverse`
   trong page; dùng `site.brand`.
3. Thêm test: token `--lc-primary` xuất hiện trong HTML; brand đúng.
4. Trang lạ/không có site: layout hiện fallback an toàn (middleware đã 404 nên
   trường hợp này chỉ xảy ra khi render lỗi).

**Done:** đổi token/brand trong `bundle.json` → HTML đổi, không sửa code.

### F2.2 — Home + search theo Figma 393px — **DONE (phần kiểm chứng được; polish Figma sâu để Đợt 6)**

**File:** `src/pages/index.astro`, `src/pages/search.astro`,
`src/pages/category/[slug].astro`, components liên quan.

**Bước**

1. Home: SearchBox, FilterChips, ProductGrid; spacing/typography theo Figma
   (đã có class `lc-*` trong `global.css`).
2. Search: shell SSR + grid; state search/filter nối `searchStore`,
   `filterStore`, `filterCatalogStore`.
3. Category: `[slug]` map sang `type`/`life_stage` (bảng trong `core`/docs 01);
   dùng mock khi `PUBLIC_USE_MOCK != false`.
4. Kiểm tra accessibility cơ bản: label, focus, kích thước chạm ≥ 44px.

**Done:** `npm run build` + Playwright smoke (Đợt 6 mới bật full) không lỗi;
layout không tràn 393px.

### F2.3 — Compare store + filter store — **DONE**

**File:** `src/stores/compareStore.ts`, `filterStore.ts`, `filterCatalogStore.ts`

**Bước**

1. Compare: tối đa 4 id, persist `localStorage` key `lc.compare.<slug>` (tách
   tenant), có `clear()`, `toggle(id)`.
2. Filter: sync query string (`type`, `life_stage`, `health_need`, `q`) để
   reload/share giữ trạng thái; debounce search 250ms.
3. Test: max 4, remove, tenant key khác nhau, URL round-trip.

**Done:** store test xanh; đổi tenant không lẫn compare.

---

## F3 — Hợp đồng REST client

### F3.1 — `api.ts` khớp `docs/architecture.md §7` — **DONE**

**Bước**

1. Rà từng hàm: `fetchSearch`, `fetchFilters`, `fetchProducts`, `fetchProduct`,
   `fetchCompare`, `fetchFeedback`.
2. Query encode bằng `URLSearchParams`, không nối chuỗi tay.
3. `fetchProduct`: `/v1/product?id=` (đã sửa F1.4).
4. `fetchCompare`: `ids=1,2,3` một tham số, tối đa 4; rỗng → `[]` không gọi.
5. Response không OK → ném lỗi có `status` + body (để UI hiện lỗi).
6. Test với `fetch` mock: URL, method, header, body, lỗi 4xx/5xx.

### F3.2 — Mock parity — **DONE**

**File:** `src/lib/mocks/*`, `src/test/mockApi.ts`

**Bước**

1. Đảm bảo mock trả cùng shape với REST (`items`, `total`, `limit`, `offset`,
   `score`, `nutrition`…).
2. Mock dùng cùng `createApiClient`/`apiBase` logic; không hard-code tenant.
3. Test so sánh key set giữa mock và type `core` (nếu có JSON schema, dùng
   fixture).

### F3.3 — Ảnh same-origin — **DONE**

**File:** `src/lib/images.ts` (mới), components dùng ảnh.

**Bước**

1. `imageUrl(src)`: nếu `src` bắt đầu `/` → giữ; nếu là key → `/img/<src>`;
   không bao giờ trả S3 URL.
2. Thay các chỗ đang dùng `imageUrl` giả/placeholder.
3. Test: `/products/a.webp` → `/img/products/a.webp` (hoặc giữ `/img`).

**Done:** không còn `http(s)://...s3...` trong component.

---

## Checkpoint C2

| Kiểm tra | Lệnh | Kỳ vọng |
|---|---|---|
| Backend | `cargo test -p library-restapi -p api -p data -p feedback` | xanh |
| Public listener | `curl 127.0.0.1:8080/healthz` | `ok` |
| Health | `curl .../api/petverse/v1/health` | 503 (chưa Snapshot) + `Retry-After` |
| Feedback | POST hợp lệ | 202 + file JSONL |
| Metrics | `curl :80/metrics` | 404; `:8081/metrics` | 200 |
| Schema | `psql -f` bootstrap | sạch |
| Seed | platform id 1 + dev id 2 | đúng |
| Frontend | `npm test -- --run` + `npm run build` | xanh |

## Rủi ro

| Rủi ro | Chặn |
|---|---|
| `serve_all` làm vỡ test cũ | Giữ `serve` wrapper; test hiện có không đổi |
| Admin DB guard đặt sai scope | Guard chỉ gắn admin listener (Đợt 4); public không dùng |
| Feedback path traversal | Slug lấy từ module capture + registry, không từ body/path |
| Seed id=1 đụng platform | D2.3 đổi dev sang id=2 và cập nhật bảng con |
| FK secret thêm khi data mồ côi | Cleanup NULL trước, chạy trong transaction |
| Frontend build cần bundle | Luôn set `BUNDLE_FILE` trong script/CI |
