# Đợt 1E — Bundle, loader FE & SQL tối thiểu

**Mục tiêu:** có một định nghĩa bundle duy nhất (Rust + TS), frontend đọc bundle thay
`tenants.toml`, và SQL Postgres bootstrap sạch. Đợt này **độc lập** với restapi
(1A–1D) nên chạy song song ngay từ ngày 1.

**Phụ thuộc:** không (song song 1A–1D).
**Ước lượng:** 4–5 ngày.
**Docs:** `docs/06-tenant-bundle.md`, `docs/05-database.md §10 (D1)`,
`docs/01-frontend-designation.md §2–3`.

> **Trạng thái:** D1 SQL **DONE**; 1E.2 `bundle`+`catalog` **DONE**; 1E.3–1E.6 **DONE**
> (FE đọc `BUNDLE_FILE`, bỏ `tenants.toml`/`toml`, fix drift `:3000` →
> `:80`, `/v1/product?id=`, compare `ids=` một tham số, double-`/v1`).
> Image: `BUNDLE_FILE=/var/lib/lazycat/bundle.json` (supervisord + Earthfile).
>
> **Ưu tiên tiếp:** Đợt 2. Exporter (X1.3, Đợt 4) ghi đè `bundle.json` dùng `bundle`.

## Thứ tự

```text
1E.7  SQL tối thiểu (D1.1–D1.4) — **làm D1.2 trước**
1E.1  npm ci (F1.1)
1E.2  bundle + catalog models (X1.1) — DONE
1E.3  bundle loader TS (X1.2) — DONE
1E.4  middleware + test host (F1.2, F1.3) — DONE
1E.5  sửa drift client (F1.4) — DONE
1E.6  build với bundle (F1.5) — DONE
```

---

## 1E.7 — SQL tối thiểu (D1)

### D1.2 — `sys_token_map.tenant_id NOT NULL` (ƯU TIÊN #1)

**File:** `sql/postgres/03-create-tables-of-sys.sql`,
`sql/mysql/03-create-tables-of-sys.sql`

**Bước**

1. `tenant_id BIGINT` → `tenant_id BIGINT NOT NULL` trong `sys_token_map`.
2. Kiểm seed `dev/50-init-tenant.sql` (và tương đương MySQL) đều có `tenant_id` cho mọi
   row `sys_token_map` (hiện có).
3. Nếu DB cũ: `DELETE FROM sys_token_map WHERE tenant_id IS NULL;` trước `ALTER`.

**Done/Verify:** bootstrap DB trống sạch; `\d sys_token_map` hiện `not null`.

### D1.1 — `sys_sitemap.priority`

**File:** `sql/postgres/04-create-sys-sitemap-filemap.sql`

**Bước:** `priority DOUBLE NOT NULL` → `priority DOUBLE PRECISION NOT NULL` (chỉ
Postgres; MySQL giữ `DOUBLE`).

**Done/Verify:** file không còn ` DOUBLE `; áp lên Postgres trống thành công.

### D1.3 — Bỏ bảng session cũ

**File:** xoá 6 file `07-create-sys-{device-code,long-sessions,short-sessions}.sql` ở
`sql/postgres/` và `sql/mysql/`.

**Bước**

1. `git rm` 6 file.
2. `grep -rn "sys_device_code\|sys_long_sessions\|sys_short_sessions\|07-create"` trong
   `sql/`, `conf/`, `Earthfile`, `.github/` → không còn tham chiếu.
3. DB hiện hữu có bảng này: thêm migration drop (chạy tay, không vào bootstrap).

**Done/Verify:** bootstrap chỉ còn `00`, `03`, `04`, `99`, seed.

### D1.4 — Chạy thử bootstrap Postgres

**Bước**

1. `docker run --rm -e POSTGRES_PASSWORD=dev -p 55432:5432 postgres:16`.
2. Chạy lần lượt `00 → 03 → 04 → dev/50` (và `05` khi đã thêm bảng RBAC/key_version).
3. Sửa lỗi nếu có (ví dụ trigger `CREATE OR REPLACE TRIGGER` cần PG14+).

**Done/Verify:** DB trống → schema + seed không lỗi.

---

## 1E.1 — `npm ci` (F1.1)

**Bước**

1. `cd pkgs/frontend && npm ci` (có `package-lock.json`).
2. Ghi lại `npm test` baseline **trước** khi sửa (một số test có thể đỏ do thiếu
   `tenants.toml` backend — đúng như dự kiến).

**Done:** có `node_modules`; baseline test được ghi lại.

---

## 1E.2 — `bundle` + `catalog` models (X1.1) — **DONE**

> Tách hai crate (không dùng tên `core`: đụng sysroot crate + thành bãi rác;
> `petverse` là slug tenant, không đưa vào tên crate — xem `docs/02 §2` naming).

**Mục tiêu:** một định nghĩa bundle duy nhất cho `tenant` (export) và `data` (load),
khớp `docs/06 §2`; cộng DTO catalog cho GraphQL/REST/search (`docs/architecture.md §4.2`).

**File**

```text
pkgs/backend/crates/models/bundle/Cargo.toml        # package `bundle`
pkgs/backend/crates/models/bundle/src/{lib,bundle,validate,rule}.rs
pkgs/backend/crates/models/bundle/tests/{bundle.rs,fixtures/bundle.json}
pkgs/backend/crates/models/catalog/Cargo.toml       # package `catalog`
pkgs/backend/crates/models/catalog/src/{lib,product,filter,site}.rs
pkgs/backend/crates/models/catalog/tests/catalog.rs
pkgs/backend/Cargo.toml            # thêm member "crates/models/bundle", "crates/models/catalog"
```

**Bước**

1. Tạo hai crate `bundle` + `catalog` (serde-only, `serde`/`serde_json` workspace deps).
2. Định nghĩa structs (`#[serde(rename_all = "snake_case")]` khớp JSON):
   - `Bundle { version: u64, generated_at: String, hosts: BTreeMap<String,String>, tenants: BTreeMap<String,Tenant> }`
   - `Tenant { tenant_id: i64, brand: String, theme: Theme, oidc: Option<Oidc>, rules: Vec<Rule>, roles: BTreeMap<String,Role>, role_closure: BTreeMap<String,Vec<String>>, files: Vec<FileRule>, sitemap: Option<Sitemap> }`
   - `Theme { tokens: BTreeMap<String,String> }`
   - `Oidc { name, issuer, jwks_url, client_id, expected_alg, secrets: Secrets }`
   - `Secrets { client_secret: Option<Secret>, session_secret: Option<Secret> }`
   - `Secret { v: u8, nonce: String, ct: String }`
   - `Rule { prefix: String, mode: RuleMode, required_roles: Vec<String> }`,
     `RuleMode::{Protected, Public}`
   - `Role { permissions: Vec<String> }`
   - `FileRule { src: String, dest: String, required_roles: Vec<String> }`
   - `Sitemap { entries: Vec<SitemapEntry> }`,
     `SitemapEntry { loc, freq, priority }`
   - `#[serde(default)]` cho field optional/vec để bundle cũ đọc được.
3. **Chuẩn hoá host:** `pub fn normalize_host(input: &str) -> String`: lowercase, bỏ
   port (`:...`), bỏ `.` cuối. Test `Petverse.VN:443.` → `petverse.vn`.
4. **Validate** (`validate.rs`):
   - `version > 0`.
   - Host đã chuẩn hoá; không trùng sau chuẩn hoá.
   - `hosts` trỏ tới slug tồn tại trong `tenants`.
   - Slug khớp `^[a-z0-9-]+$`, ≤ 63, không thuộc reserved
     `["admin","webhook","healthz","metrics","s","img","api"]`. **Không** đưa
     `platform` vào reserved (platform tenant dùng slug `platform`, D2.3).
   - `files[].src` bắt đầu và kết thúc bằng `/`.
   - `rules` protected phải có `required_roles` không rỗng; prefix bắt đầu `/`.
   - `role_closure`: mọi role trong `roles` phải có closure; closure chỉ chứa role tồn
     tại; không cycle (DFS); độ sâu ≤ 8.
   - `tenant_id > 0`, không trùng giữa các tenant.
   - Trả `Result<(), Vec<BundleError>>` với `BundleError { field, message }` (không panic).
5. **Rule matching** (trong `bundle.rs`, dùng chung test với TS):
   ```rust
   pub fn resolve_rule<'a>(rules: &'a [Rule], path: &str) -> Option<&'a Rule>;
   ```
   - Chuẩn hoá path: gộp `//`, bỏ trailing `/` trừ `/`.
   - Match `path == prefix` hoặc `path.starts_with(prefix + "/")`; prefix kết thúc `/`
     thì `starts_with(prefix)`.
   - Chọn prefix dài nhất; bằng nhau → `Protected` thắng.
   - Không match → `None` (public).
6. **Fixture** `pkgs/backend/crates/models/bundle/tests/fixtures/bundle.json` giống hệt
   fixture frontend (copy tay, có test so sánh sau).
7. Test: parse fixture, validate OK; sửa từng field → đúng lỗi; bảng case longest-prefix
   (dùng ví dụ `docs/06 §3`).
8. `catalog`: DTO serde-only khớp TS (`Product`, `NutritionProfile`,
   `FilterCategory`/`FilterOption`, `ComparisonItem`/`Comparison`, `SiteInfo`,
   `NavigationItem`, `FeedbackMessage`); enum `ProductType`/`LifeStage` lowercase.
   **Không** impl `Input`/`Output` ở đây (models chỉ phụ thuộc serde).

**Done/Verify:** `cargo test -p bundle -p catalog` + `cargo build -p bundle -p catalog`
+ clippy `-D warnings` sạch.

---

## 1E.3 — Bundle tay + loader TypeScript (X1.2) — **DONE**

**Mục tiêu:** frontend bỏ `tenants.toml`, đọc `BUNDLE_FILE` bằng `fs`, host → site, fail
closed.

> **Triển khai thực tế (2026-12-10):** `pkgs/frontend/bundle.json` là **bản copy
> byte-for-byte** của fixture Rust `crates/models/bundle/tests/fixtures/bundle.json`
> (không gõ tay fixture riêng như JSON mẫu ở bước 1) — test `registry.test.ts`
> assert hai file identical, và chính fixture Rust làm `BUNDLE_FILE` cho test
> host. Reload/fail-safe nằm ở `bundle.test.ts` (TTL=0, ép mtime). Image wiring:
> `Earthfile` COPY fixture → `/var/lib/lazycat/bundle.json`, `conf/supervisord.conf`
> đặt `BUNDLE_FILE` cho cả api + astro.

**File**

```text
pkgs/frontend/bundle.json                       # fixture dev
pkgs/frontend/src/sites/bundle.ts               # types + parse + cache
pkgs/frontend/src/sites/registry.ts             # viết lại
pkgs/frontend/src/middleware.ts                 # giữ, thêm normalize
pkgs/frontend/src/env.d.ts                      # SiteConfig mới
pkgs/frontend/src/sites/__tests__/registry.test.ts
pkgs/frontend/package.json / package-lock.json  # bỏ "toml"
```

**Bước**

1. Tạo `bundle.json` dev (không chứa `www` — `www` là redirect ở edge):
   ```json
   {
     "version": 1,
     "generated_at": "2026-12-05T00:00:00Z",
     "hosts": { "petverse.vn": "petverse", "localhost": "petverse", "127.0.0.1": "petverse" },
     "tenants": {
       "petverse": {
         "tenant_id": 2,
         "brand": "Lazy Cat Petverse",
         "theme": { "tokens": { "--lc-primary": "#F97316" } },
         "rules": [],
         "roles": {},
         "role_closure": {},
         "files": [{ "src": "/products/", "dest": "petverse/catalog/", "required_roles": [] }],
         "sitemap": { "entries": [] }
       }
     }
   }
   ```
2. `sites/bundle.ts`:
   - Types khớp `bundle`.
   - `loadBundle(filePath): Bundle` đọc `fs.readFileSync`, `JSON.parse`, kiểm `version`,
     `hosts`, `tenants`; ném lỗi rõ.
   - Cache: `lastCheck` (ms) + `mtimeMs`/`size`; mỗi lần gọi nếu
     `Date.now() - lastCheck > 5000` thì `statSync`; đổi thì reload.
   - **Fail safe:** reload lỗi → giữ bundle cũ, log một dòng; không crash SSR.
   - `normalizeHost(h)` giống Rust.
3. `sites/registry.ts`:
   - `BUNDLE_FILE` từ `process.env` (runtime), default `./bundle.json`.
   - `siteByHost(hostname): SiteConfig | null` — normalize rồi tra `hosts`, trả
     `{ slug, tenantId, brand, theme, files, rules, hosts }`.
   - `listTenants()` trả mỗi slug một lần.
   - `getBundleVersion()` cho test reload.
   - Không import `toml`.
4. `env.d.ts`: mở rộng `SiteConfig` với `tenantId`, `files`, `rules`, `hosts`; thêm
   `BUNDLE_FILE` vào `ImportMetaEnv`.
5. `middleware.ts`: giữ `siteByHost`, set `ctx.locals.site`; host lạ `404`.
6. Test `registry.test.ts`:
   - Trỏ `BUNDLE_FILE` vào fixture, `vi.resetModules()`.
   - apex → petverse; `PETVERSE.VN:4321` → petverse; host lạ → null; `www` → null.
   - `listTenants()` dedupe.
   - reload: sửa file fixture (copy ra tmp) tăng `version` → sau TTL trả bundle mới; file
     hỏng → vẫn bundle cũ.
7. Bỏ dependency `toml`: `npm uninstall toml` (sau `npm ci` ở 1E.1).

**Done/Verify:** `npm test -- --run src/sites`;
`grep -rn "tenants.toml\|from 'toml'" pkgs/frontend/src` rỗng.

---

## 1E.4 — Middleware + test host (F1.2, F1.3) — **DONE**

### F1.2 — Test host/port/uppercase

Thuộc 1E.3 bước 6; tách commit riêng. **Done:** 5 case host chạy xanh.

### F1.3 — Middleware test

**File:** `pkgs/frontend/src/sites/__tests__/middleware.test.ts` (mới)

**Bước**

1. Mock `siteByHost`; gọi `onRequest` với `ctx.url.hostname` khác nhau.
2. Assert `locals.site` được set; host lạ trả `Response` 404; không rewrite.

**Done/Verify:** `npm test -- --run src/sites`.

---

## 1E.5 — Sửa drift client (F1.4) — **DONE**

**File:** `pkgs/frontend/src/lib/api.ts`, `pkgs/frontend/src/lib/graphql.ts`, `Earthfile`.

**Bước**

1. `fetchProduct(id)`: `/v1/products/${id}` → `/v1/product?id=${encodeURIComponent(id)}`.
2. `fetchCompare(ids)`: `ids.map(...).join('&')` → `ids=${ids.join(',')}` (một tham số,
   khớp `docs/architecture.md §7`).
3. `graphql.ts`: fallback `http://127.0.0.1:3000` → `http://127.0.0.1:80`.
4. `Earthfile` ARG `INTERNAL_GRAPHQL_URL=http://127.0.0.1:3000` → `:80`.
5. Thêm test URL building (mock `fetch`) cho product/compare/encoding.

**Done/Verify:** `grep -rn "3000\|/v1/products/" pkgs/frontend/src Earthfile` rỗng.

---

## 1E.6 — Build với bundle (F1.5) — **DONE**

**Bước**

1. `BUNDLE_FILE=./bundle.json npm run build`.
2. `npm test -- --run`.
3. `astro check` nếu có script (không bắt buộc).

**Done/Verify:** `cd pkgs/frontend && BUNDLE_FILE=./bundle.json npm run build && npm test -- --run`.

---

## Checkpoint 1E

| Kiểm tra | Lệnh | Kỳ vọng |
|---|---|---|
| Backend | `cargo test -p bundle -p catalog` | xanh |
| Frontend | `npm test -- --run` | xanh |
| Build | `BUNDLE_FILE=./bundle.json npm run build` | xanh |
| Bundle lạ | host `unknown.test` | 404 |
| SQL | bootstrap D1.4 | sạch |
| Không còn TOML | `grep -rn tenants.toml pkgs/frontend/src` | rỗng |

## Rủi ro

| Rủi ro | Chặn |
|---|---|
| `serde_urlencoded` không parse array/object lồng | Input GET khai báo scalar/`String`, split trong controller |
| Bundle Rust/TS lệch schema | Cùng fixture JSON + test parse ở cả hai phía |
| `www` bị kỳ vọng trong bundle | Ghi rõ: edge redirect `www` → apex trước khi tra bundle (Đợt 5) |
| `DOUBLE` chỉ sai ở Postgres | Chỉ sửa file `sql/postgres`, giữ MySQL |
| `npm ci` fail do lockfile lệch | Chạy `npm install` để regen lock, commit lock mới |