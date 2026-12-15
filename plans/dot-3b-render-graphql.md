# Đợt 3b — Render GraphQL (screen trees qua GraphQL)

> **Lịch sử:** các đường dẫn `features/api`/`features/graphql` trong file này là
> cấu trúc trước `e7e139f` (2026-12-14). Hiện tại: `features/api` → `crates/cmds`
> (`api/` là module), `features/graphql` → `features/storefront`, envelope →
> `libraries/restapi/src/graphql.rs`. Phần File/Verify bên dưới đã cập nhật theo
> tên mới; các bước mô tả hành vi giữ nguyên.
>
> **Quyết định storage (2026-12-15, RG4 = phương án B):** UI publish dùng cùng
> mô hình versioning với catalog DB-truth (`docs/08 §3.8`): một row/ lần publish,
> `data_version` = SHA-256 của doc, `active` pointer per `(tenant, screen_key)`,
> flip một TX dưới advisory lock, rollback = flip lại row cũ. **Không** có bảng
> `sys_ui_screen_version` riêng. Chi tiết ở RG4 + `docs/05 §3.15`.

CR: biến GraphQL từ "data cho SSR" thành **một bề mặt duy nhất cho mọi thông tin render** — màn hình nào, component cụ thể nào, props cuối cùng (nội dung + style + layout). Contract đầy đủ ở `docs/10-render-graphql.md`; task ID khớp heading của doc đó.

> **Quan hệ với các đợt:** RG0–RG2 thuộc Đợt 3 (không cần exporter, chạy trên bundle hand-authored). RG3 phụ thuộc Đợt 5 (edge). RG4 phụ thuộc Đợt 4 Track B (exporter/admin). M1.4 trong `dot-3` vẫn là **data GraphQL** (`products`/`product`/`filters`/`siteInfo`); đợt này thêm **render GraphQL** (`screen`/`screenByPath`/`section`) trên cùng endpoint `/api/<slug>/v1/graphql`.

## Thứ tự

1. **RG0** — `ui` model + registry + validate + bundle demo + TS mirror + schema export. (nền cho mọi thứ sau)
2. **RG1** — crate `storefront` (trước `e7e139f`: `graphql`): resolver `screen`/`screenByPath`/`section`/`screens` + `siteInfo`.
3. **RG2** — FE: registry + 4 hydration wrapper + `ScreenRenderer`, migrate `index.astro`, sau đó `search.astro`.
4. **RG3** — public GraphQL cho build machine (nginx nhánh token) + endpoint `abt_` introspect + `buildManifest`.
5. **RG4** — bảng `sys_ui_screen` + publish/validate/rollback trong admin.

RG0 và RG1 làm tuần tự; RG2 sau RG1. RG3, RG4 độc lập với nhau, làm khi Đợt 4/5 sẵn sàng.

---

## RG0 — `ui` schema + registry + validate + TS mirror

> **DONE (2026-12-13).** `bundle/src/ui.rs` + `ui/registry.rs` (9 key) + `Tenant.ui` + `validate_ui()`; JSON Schema qua feature `schema` (`cargo run -p bundle --features schema --example ui_schema` → `sites/render/ui-schema.json`, đã commit); mirror TS trong `sites/bundle.ts`; `ui.home` + `ui.search` trong `bundle.json` (dev = Rust fixture, byte-identical).

**Phụ thuộc:** không. **Doc:** `docs/10 §2`, `docs/10 §3`, `docs/10 §6`; `docs/06 §2.4`, `§7`, `§11`.

**File**

```text
pkgs/backend/crates/models/bundle/src/ui.rs
pkgs/backend/crates/models/bundle/src/ui/registry.rs
pkgs/backend/crates/models/bundle/src/bundle.rs          # Tenant.ui
pkgs/backend/crates/models/bundle/src/lib.rs             # exports
pkgs/backend/crates/models/bundle/src/validate.rs        # validate_ui()
pkgs/backend/crates/models/bundle/tests/ui.rs
pkgs/backend/Cargo.toml                                  # schemars (schema only)
pkgs/frontend/src/sites/bundle.ts                        # mirror types
pkgs/frontend/src/sites/render/ui-schema.json            # generated, committed
pkgs/frontend/bundle.json                                # thêm ui.home (demo)
```

**Bước**

1. Thêm `pub mod ui` vào crate `bundle` (serde-only, không thêm crate mới):
   `UiDoc`/`Screen`/`Section`/`SectionProps`/`Style`/`Hydration`/`Binding`/`DataSource` theo `docs/10 §2`.
2. Thêm `Tenant.ui: Option<UiDoc>` với `#[serde(default, skip_serializing_if = "Option::is_none")]` — bundle cũ không có `ui` vẫn parse.
3. Viết `registry.rs`: `ComponentSpec { key, validate_content, validate_layout, allowed_slots, allowed_tokens }` cho `SearchHero`, `FilterChips`, `FeedbackForm`, `Header`, `Footer` (props typed `#[derive(Deserialize, Serialize, JsonSchema)]`); `ProductGrid`/`FilterPanel`/`CompareBar`/`EmptyState` thêm ở RG2 — **registry hiện đủ 9 key** (đã có cả 4 key RG2).
4. Thêm `schemars` vào workspace deps (chỉ để sinh schema; validate runtime vẫn là serde deserialize vào struct, không thêm crate `jsonschema`).
5. Thêm `validate_ui()` vào `validate.rs`, gọi từ `validate()`: depth ≤ 2, key == `screen.id`, `route` bắt đầu `/`, component thuộc registry, props đúng struct, bindings trỏ source thuộc `screen.data`, style tokens khớp regex `^--(lc|pc)-[a-z0-9-]+$` + value rule (`docs/10 §6`). Gom lỗi, không fail-fast.
6. Viết example binary `models/bundle/examples/ui_schema.rs` ghi `ui-schema.json`.
7. Mirror TS types trong `sites/bundle.ts` (`UiDoc`/`Screen`/`Section`/`ui?`) + thêm `ui.home` vào `pkgs/frontend/bundle.json`.
8. Test: từng rule validate (depth, component lạ, props sai, bind lạ, token xấu); bundle không `ui` vẫn validate.

**Done:** `cargo test -p bundle` xanh; `ui-schema.json` sinh ra không drift (`git diff` rỗng sau khi chạy lại); bundle demo có `ui.home` validate được.

**Verify:**

```bash
cargo test -p bundle -p data
cargo run -p bundle --example ui_schema && git diff --exit-code pkgs/frontend/src/sites/render/ui-schema.json
cd pkgs/frontend && npm test
```

---

## RG1 — crate `graphql` + resolver `screen`

> **DONE (2026-12-13)** (chung crate với M1.4 data). `TenantRuntime::new(cfg, ui, theme_tokens, files)`; resolver mirror resolver TS (bindings, token merge, absolute-img, omit-on-missing); wire: field input camelCase (`healthNeed`…), section id dạng `home/search`.

**Phụ thuộc:** RG0. **Doc:** `docs/10 §4`–`§5`; `docs/02 §2`, `§3.2`, `§5`.

**File**

```text
pkgs/backend/crates/features/storefront/Cargo.toml
pkgs/backend/crates/features/storefront/src/lib.rs
pkgs/backend/crates/features/storefront/src/schema.rs
pkgs/backend/crates/features/storefront/src/query.rs
pkgs/backend/crates/features/storefront/src/types.rs
pkgs/backend/crates/features/storefront/src/resolve.rs
pkgs/backend/crates/features/storefront/src/loader.rs     # DataLoader (giữ từ M1.4)
pkgs/backend/crates/features/storefront/tests/screen.rs
pkgs/backend/crates/libraries/restapi/src/graphql.rs     # GraphqlRequest envelope (từ e7e139f)
pkgs/backend/Cargo.toml                                # workspace member
pkgs/backend/crates/features/data/src/tenant.rs        # TenantRuntime::new(cfg, ui, theme_tokens, files) + ui()
pkgs/backend/crates/features/data/src/load.rs          # truyền tenant.ui
pkgs/backend/crates/cmds/Cargo.toml                    # dep storefront
pkgs/backend/crates/cmds/src/api/modules.rs            # mount route (route table ở v1.rs)
```

**Bước**

1. Thêm crate `storefront` (tên trước `e7e139f`: `graphql`) theo layering (`features/storefront` ← `data`/`catalog`/`bundle`), `async-graphql` workspace dep.
2. Schema **chỉ Query**, mọi type `#[Object(rename_fields = "camelCase")]` (bài học M1.4: thiếu rename là SSR nhận `null` im lặng):
   - Data (từ M1.4): `products`/`product`/`filters`/`navigation`/`siteInfo`.
   - Render: `screen(id, params)`, `screenByPath(path, params)`, `section(screenId, sectionId)`, `screens`.
3. `GraphqlRequest { query, variables?, operation_name? }` implement `Input` + `check()`; lỗi GraphQL vẫn HTTP 200 + `errors`.
4. `TenantRuntime::new(cfg, ui: Option<Arc<UiDoc>>, theme_tokens, files)` + `ui()`; `runtimes_from_bundle` truyền `tenant.ui.clone()`. UI là static-per-bundle-load, không nằm trong `RwLock` của Snapshot.
5. Resolver `screen`: load `ui`, resolve `screen.data` từ Snapshot (áp `params` cho `products`/`filters`), áp `bindings` vào `content`, merge token theo thứ tự `component default < tenant theme < screen < section`, làm URL ảnh tuyệt đối từ filemap. Section thiếu data/binding lỗi → bỏ khỏi response (log 1 dòng). Screen không tồn tại → `null`; tenant không `ui` → `null`/`[]`.
6. Mount `POST /api/<slug>/v1/graphql` (`tenant_path(slug, V1, "graphql")` ở `cmds/src/api/v1.rs`; nginx còn alias 308 `/api/<slug>/graphql` → `v1` — xoá sau 1 release) trong `tenant_module` (`Route::new(..., "GraphqlRequest", POST)`), context = snapshot + ui của đúng tenant module. Giữ `graphql_gate()` hiện tại cho tới RG3.
7. Introspection bật ở dev, tắt ở prod (`GRAPHQL_INTROSPECTION`).

**Done:** `screen(id:"home")` trả đúng 3 section với `screenId`/`component`/`props {content,style,layout}`; token merge đúng thứ tự; tenant không `ui` không panic.

**Verify:**

```bash
cargo test -p storefront -p data -p cmds
curl -s -X POST http://127.0.0.1:8080/api/petverse/v1/graphql -d '{"query":"{ screen(id:\"home\") { id sections { id component props } } }"}'
```

---

## RG2 — FE registry + renderer + migrate home/search

> **DONE (2026-12-13).** `sites/render/*` (registry, 4 wrapper + `Island.svelte`, `ScreenRenderer`/`SectionRenderer`, `fetchScreen` 2 nhánh, `resolveBundle`/`validateUi` dev-only, `mergeProps`); `npm run bundle:check`; component thêm props optional (`SearchBox.placeholder`, `FilterChips.items/selected`, `FeedbackForm` texts) + `EmptyState.astro` mới; `index.astro` + `search.astro` đã migrate (giữ static fallback). `npm test` 135 pass, `npm run build` xanh.

**Phụ thuộc:** RG1. **Doc:** `docs/10 §3`, `§7`, `§8`; `docs/01 §11`.

**File**

```text
pkgs/frontend/src/sites/render/registry.ts
pkgs/frontend/src/sites/render/types.ts
pkgs/frontend/src/sites/render/fetchScreen.ts
pkgs/frontend/src/sites/render/mergeProps.ts
pkgs/frontend/src/sites/render/ScreenRenderer.astro
pkgs/frontend/src/sites/render/SectionRenderer.astro
pkgs/frontend/src/sites/render/Island.svelte
pkgs/frontend/src/sites/render/IslandLoad.astro
pkgs/frontend/src/sites/render/IslandVisible.astro
pkgs/frontend/src/sites/render/IslandIdle.astro
pkgs/frontend/src/sites/render/IslandOnly.astro
pkgs/frontend/src/sites/render/resolveBundle.ts        # dev-only: resolve screen từ bundle + demo snapshot
pkgs/frontend/src/sites/render/validateUi.ts           # dev-only: validate ui (như validate_ui của Rust)
pkgs/frontend/scripts/check-bundle.mjs                 # npm run bundle:check
pkgs/frontend/package.json                             # script bundle:check
pkgs/frontend/bundle.json                              # ui.home (RG0) → ui.search (khi ProductGrid có trong 2 registry)
pkgs/frontend/src/pages/index.astro                    # migrate
pkgs/frontend/src/pages/search.astro                   # migrate sau (params → ScreenParams)
pkgs/frontend/src/__tests__/render-registry.test.ts    # mọi key trong bundle có trong registry
```

**Bước**

1. `registry.ts`: `key → { Component, hydration }` với import tĩnh thật. **Không** import theo path từ bundle data.
2. 4 wrapper tĩnh + `Island.svelte` (`<svelte:component this={registry[name]} {...props} />`).
3. `SectionRenderer.astro`: chọn wrapper theo `section.hydration` (`none` → render trực tiếp), spread `{ ...props.content, ...props.style }`, bỏ section không có trong registry (log 1 dòng).
4. `ScreenRenderer.astro`: walk `slots` đệ quy ≤ 2.
5. `fetchScreen.ts` (server-side, chỉ gọi trong SSR): GraphQL loopback (`INTERNAL_GRAPHQL_URL`) với timeout ngắn → lỗi thì đọc `bundle.tenants[slug].ui.screens[id]` → lỗi nữa thì `null` (page dùng static). `section()` dùng khi cần refresh lẻ 1 island.
6. Migrate `index.astro`: mỏng hoá — giữ `ThemeVars`/`Header`/`Footer` ở ngoài, body thay bằng `<ScreenRenderer>`. `search.astro` sau: đọc `searchParams`, map sang `ScreenParams`, truyền vào `screen('search', params)`.
7. Giữ nguyên các trang có routing đặc thù (`product/[id]`, `blog/`, `category/`) dùng import trực tiếp; không thêm catch-all `[...screen].astro` ở đợt này.
8. **Chế độ không-backend (bundle-only, `docs/10 §13`):** thêm `resolveBundle.ts` — `resolveScreenFromBundle(slug, id, params)` mirror `docs/10 §5`: sources từ `demo/snapshot.json`, `products` tái dùng `filterDemoProducts()` (không viết lại logic lọc), token merge `theme < screen < section`, section thiếu data → bỏ + log. Trả cùng shape `Screen` như GraphQL để renderer không phân nhánh. Chỉ chạy khi `PUBLIC_USE_MOCK != 'false'`.
9. Thêm `validateUi.ts` (hand-written, không thêm dep): cùng rule `validate_ui` — depth ≤ 2, component ∈ registry TS, token regex, bindings ⊆ `screen.data`. Gom lỗi.
10. `fetchScreen.ts` 2 nhánh: mock → dynamic import `demoSnapshot.server` (không kéo vào client bundle) → `resolveBundle`; live → GraphQL với `AbortSignal.timeout(1500)` → lỗi thì bundle → static.
11. Script `npm run bundle:check` (`scripts/check-bundle.mjs`): `parseBundle` + `validateUi` + coverage registry keys, exit 1 kèm lỗi. Vòng lặp dev không cần Rust/backend: sửa `bundle.json` → `bundle:check` → `npm run dev` (BundleCache tự reload, không restart).
12. Fixture parity: `bundle.json` + `demo/snapshot.json` là fixture chung; TS test assert `home`/`search` resolve đúng shape (RG1 của Rust assert cùng shape). `ui.search` chỉ thêm khi `ProductGrid`/`FilterPanel` có trong cả registry Rust (RG0) lẫn TS.

**Done:** `/` render từ GraphQL; tắt backend → vẫn render từ `bundle.ui`; gỡ `ui` khỏi bundle → page static cũ hiện; `PUBLIC_USE_MOCK != 'false'` không có backend → `/` vẫn render đủ 3 section từ bundle và `/search` render grid từ `demo/snapshot.json`; build production (`PUBLIC_USE_MOCK=false`) không còn code `resolveBundle`/`demoSnapshot`. `npm test` + `npm run build` xanh.

**Verify:**

```bash
cd pkgs/frontend && npm run bundle:check && npm test && npm run build
# smoke: backend tắt → GET / vẫn 200 (fallback bundle); gỡ ui → vẫn 200 (static)
# smoke no-backend: PUBLIC_USE_MOCK=true, không chạy backend → GET / và /search render từ bundle
```

---

## RG3 — Public GraphQL cho build machine + `abt_` introspect + `buildManifest`

> **DEFERRED (quyết định 2026-12-13).** Chờ Đợt 5 (E2 Lua `access_by_lua_block` trên location GraphQL). Introspection endpoint `POST /internal/token/introspect` + nhánh JWT/`abt_` chưa làm; hiện external vẫn 404 qua `graphql_gate()`.

**Phụ thuộc:** RG1 + Đợt 5 (E2 Lua). **Doc:** `docs/10 §10`; `docs/04 §5`, `§6.7`, `§8`, `§11`.

**File**

```text
conf/nginx/http.d/vhost/01-public.conf        # access_by_lua_block (port opsense 04-api.conf)
conf/nginx/map/01-auth.conf                   # MỞ RỘNG file đã có ($lc_scope/$lc_oidc_name) — không tạo 01-jwt.conf mới
conf/nginx/map/05-cors.conf                   # CORS + OPTIONS 204 (mới)
conf/nginx/http.conf                          # lua_shared_dict tenant 10m (+ resty_jwt_verification_jwks nếu JWKS)
conf/nginx/lua/lc/internal.lua                # mọi CIDR thật cho ip_allowed() (hiện chỉ exact-match, xem bước 0)
pkgs/backend/crates/features/token/src/store.rs    # resolve_user_token (đã có)
pkgs/backend/crates/cmds/src/api/modules.rs        # POST /internal/token/introspect
pkgs/backend/crates/features/storefront/src/query.rs  # buildManifest query
```

**Bước**

0. **Prerequisite:** `lc/internal.lua` — `ip_allowed()` hiện chỉ khớp **exact address** (`TODO: replace with CIDR matching`). Mọi dải CIDR thật trong `INTERNAL_GRAPHQL_ALLOW_CIDRS` (vd `10.0.0.0/8`) sẽ **không khớp và trả 404 cho cả loopback SSR**. Hoàn thành CIDR matching (vd `resty.iputils`) trước hoặc cùng bước này.
1. Thêm endpoint nội bộ `POST /internal/token/introspect` trên public socket `/var/run/backend.sock` (không qua public nginx): header `X-Edge-Token` + `X-Tenant-Id`, body `{ token }`, dùng `TokenStore::resolve_user_token` → `{ active, tenant_id?, user_id? }`. Fail-closed: lỗi → `active: false`.
2. Port pattern từ `../opsense-rs/conf/nginx` (chỉ đổi socket + path + `X-Edge-Token` + response shape `{ auth: {...} }`):
   - `04-api.conf` → `access_by_lua_block`: loopback (SSR, không token, `X-User-Id: internal`) / JWT (JWKS hoặc HS256) / `abt_` (introspect, cache `ngx.shared.tenant` key `abt:<sha1_bin(token)>` TTL 60 s).
   - Mở rộng `map/01-auth.conf` đã có (scope/oidc_name maps — **không** tạo `map/01-jwt.conf` như bản plan trước `e7e139f`); thêm `map/05-cors.conf`; CORS `OPTIONS` → `204`.
   - Set headers `X-Tenant-Id`, `X-User-Id`, `X-User-Role`, `X-Client-Id`, `X-Audience-Id` cho backend.
3. Backend GraphQL đọc identity từ headers đó (không tự verify JWT ở request path ngoài loopback).
4. Thêm query `buildManifest`: `{ screens: [{ id, route, version }], ui_version, generated_at }` — chỉ metadata, không content.
5. Test: loopback không token vẫn 200; external không token → `401`; `abt_` hợp lệ → 200 + đúng `user_id`; `abt_` bị revoke có hiệu lực trong ≤ 60 s; JWT lỗi → `401`.

**Done:** build machine lấy được `screens` + `screen(id)` cho mọi route bằng JWT hoặc `abt_`, không token nào được nhúng vào app đóng gói.

**Verify:**

```bash
cargo test -p storefront -p cmds -p token
nginx -t
curl -s http://127.0.0.1:8080/api/petverse/v1/graphql -d '{"query":"{ screens { id route version } }"}'   # external không token → 401
```

---

## RG4 — `sys_ui_screen` + admin publish/rollback

> **DEFERRED (quyết định 2026-12-13).** Chờ Đợt 4 Track B (exporter X1.3 + admin routes) — hiện exporter/admin routes chưa tồn tại nên chưa có đường ghi `sys_ui_screen` → bundle; `ui` hiện hand-author trong `bundle.json` (dev) / chờ exporter ghi.
>
> **Quyết định storage B (2026-12-15):** UI publish dùng **cùng mô hình versioning với catalog DB-truth** (`docs/08 §3.8`): một row/lần publish, `data_version` = SHA-256 hex của canonical doc JSON, `active` pointer per `(tenant_id, screen_key)`, flip trong một TX dưới `pg_advisory_xact_lock(tenant_id)`; rollback = flip `active` về row cũ. **Không có** `sys_ui_screen_version` / `published_at` / `version` cột như bản trước. `docs/05 §3.15` đã cập nhật theo mô hình này. Đường ghi vẫn là **admin API**, không phải `/v1/ingest` (ingest là values-grid của Sheet; UI doc là JSON có `validate_ui` riêng) — cùng kỷ luật staging (validate → publish flip), khác payload.

**Phụ thuộc:** RG0 + Đợt 4 Track B (exporter/admin). **Doc:** `docs/05 §3.15`; `docs/06 §7`; `docs/10 §2`, `§9`, `§11`; `docs/08 §3.8`.

**File**

```text
sql/postgres/07-create-ui.sql (+ mysql)
pkgs/backend/crates/features/tenant/src/...        # entity sys_ui_screen (rows = publish history)
pkgs/backend/crates/features/admin/src/...         # CRUD + publish/validate/rollback routes
pkgs/backend/crates/features/tenant/src/exporter.rs # merge ui vào bundle (§7)
```

**Bước**

1. DDL `sys_ui_screen` theo `docs/05 §3.15` (pg + mysql): `data_version` SHA-256 + `active` pointer; `UNIQUE(tenant_id, screen_key, data_version)` và `UNIQUE(tenant_id, screen_key, active)`; **không** tạo bảng thứ hai.
2. Admin API (trên admin socket, không qua public nginx): CRUD draft (row chưa publish = row `active IS NULL`, hoặc insert khi publish — chốt lúc code), `POST /publish` (validate bằng `validate_ui` → lỗi trả 422 kèm field errors; **một TX dưới advisory lock**: flip `active` cũ → `NULL`, insert (hoặc `ON CONFLICT DO NOTHING` nếu doc trùng hash) + set `active = 1`, bump counter `ui_version` trong `sys_catalog_meta`), `POST /rollback?data_version=…` (flip `active` về row cũ trong một TX, bump counter tương tự; không tạo row mới).
3. Exporter đọc các row `active = 1` per `(tenant, screen_key)`, verify `screen_key == doc.id` và `route == doc.route`, merge vào `Tenant.ui`, ghi `ui.version` từ counter `sys_catalog_meta` (`docs/10 §9`); không có screen nào active → không xuất field `ui`.
4. ETag: dùng `data_version` của row active đó trong công thức `"<slug>:<screen>:<ui_version>:<data_version>"` (`docs/10 §9`). **Gap hiện tại:** `GraphqlOutput` chỉ trả ETag = catalog `data_version` — sửa khi làm RG4 (hoặc RG3 nếu `buildManifest` dùng chung cơ chế), không đổi hành vi 304 đã có (M2.2).
5. Test: publish doc sai → 422, bundle cũ không đổi; publish đúng → bundle có `ui` mới; re-publish doc trùng → no-op; rollback → quay lại doc cũ và `ui.version` tăng.

**Done:** sửa UI từ admin là view được ở GraphQL sau một lần export, không cần redeploy backend; rollback trong một request.

**Verify:**

```bash
cargo test -p tenant -p admin
# publish bad doc → 422; publish good doc → curl GraphQL screen thấy thay đổi; rollback → quay lại bản cũ
```

---

## Checkpoint C3b

- [x] RG0–RG2 xong (2026-12-13): `/` và `/search` render động, fallback 3 cấp hoạt động, `npm test`/`cargo test` xanh.
- [ ] RG3 xong (**deferred** — chờ Đợt 5): build machine query được bằng JWT/`abt_`, loopback SSR không đổi hành vi.
- [ ] RG4 xong (**deferred** — chờ Đợt 4 Track B): publish/rollback UI từ admin, bundle export gồm `ui` hợp lệ.
- [x] Socket đã đổi tên: public = `/var/run/backend.sock` (admin giữ `lazycat-admin.sock` theo chủ đích, `plans/README.md` quy ước socket) — ghi chú, không còn việc.

## Rủi ro

| Rủi ro | Giảm thiểu |
|---|---|
| Drift Rust registry ↔ TS registry | Test CI bắt mọi key trong bundle có trong `registry.ts`; `ui-schema.json` sinh từ Rust, check diff |
| Astro không cho `client:*` động | 4 wrapper tĩnh (`IslandLoad/Visible/Idle/Only`) — `docs/10 §7` |
| Bundle chứa path/HTML lén | Validate allowlist + token regex lúc publish; client drop key lạ |
| Payload props phình theo list | `ProductGrid` nhận `items` (list data), không nhân bản section theo item |
| Revoke `abt_` chậm | Cache introspect 60 s (chủ đích, như opsense) — ghi rõ trong `docs/04 §11` |
