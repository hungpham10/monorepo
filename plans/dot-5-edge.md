# Đợt 5 — Edge (nginx + OIDC + protected pages + images)

**Mục tiêu:** bundle trở thành cấu hình request-path của edge: OIDC config lấy
từ RAM backend, trang che được enforce bằng prefix dài nhất, `/img/` đi qua
filemap, reload không cần restart.

**Phụ thuộc:** Đợt 4 (X1.3 bundle có `rules`/`files`/secret mã hoá, E1 dùng
`TenantRuntime`).
**Ước lượng:** 1.5–2 tuần.
**Docs:** `docs/04`, `docs/06 §3–5`, `docs/02 §7`.

## Thứ tự

```text
E1.1 (internal config endpoint) → E2.1–E2.4 (Lua)
X1.5 (reload)
S2.1 → S2.4 (protected prefixes)
S1.1 → S1.3 (sitemap)
S3.1 → S3.3 (images)
E3 (staff — chỉ khi có thiết kế)
```

---

## E1 — Backend contract cho edge

### E1.1 — OIDC config từ RAM (RETRACTED — endpoint removed)

> **Từ chối:** `pkgs/backend/crates/cmds/src/api/internal.rs` đã bị xoá.
> `/internal/*` không được gọi bởi nginx nào và tầng Lua không tồn tại trong
> repo, nên HTTP API này là dead code. Luồng live là admin lookup namespace
> trên public Unix socket: `GET /api/admin/v1/tenant/{host}/id` và
> `GET /api/admin/v1/tenant/{host}/auth-config?name=<idp>` (xem `docs/04 §8`,
> `docs/02 §7`). Không tái tạo `/internal/token/introspect` cho tới khi có
> Lua thật; `abt_` introspect hiện là design trong `docs/04 §6.7`.

**File**

```text
(pkgs/backend/crates/cmds/src/api/internal.rs — đã xoá)
pkgs/backend/crates/features/data/src/tenant.rs
```

**Bước (ghi lại để lưu vết, không còn áp dụng)**

1. ~~`GET /internal/oidc/<host>/id`~~ → dùng `/api/admin/v1/tenant/{host}/id`
   (bare tenant id string).
2. ~~`GET /internal/oidc/<host>/config?name=<idp>`~~ →
   `/api/admin/v1/tenant/{host}/auth-config?name=<idp>` (trả `{ "auth": {...} }`).
3. Auth: header `X-Edge-Token` phải khớp `INTERNAL_EDGE_TOKEN` (constant-time
   compare). Sai/thiếu → `401`; không log token. (Namespace này hiện được
   mount trên Unix socket mà không có app-layer role check; nginx là trust
   boundary.)
4. nginx public block đã chặn `/internal/` (`404`); giữ lại làm guard.
5. Test:
   - host lạ 404; thiếu `MASTER_KEY`/provider 503; happy path 200.
   - Response không chứa field nội bộ (`rules`, `files`).

### E1.2 — Rules + filemap cho Lua (RETRACTED — endpoint removed)

> **Từ chối:** `/internal/rules/<host>` đã bị xoá. Lua không đọc file bundle
> trực tiếp (blocking I/O) và hiện không có tầng Lua trong repo. Rules/files
> được load vào `ReloadState` (X1.5 watcher, `features/data/src/reload.rs`) và
> được cache in RAM; docs mô tả luồng live ở `docs/04 §8`.

**File**

```text
(pkgs/backend/crates/cmds/src/api/internal.rs — đã xoá)
pkgs/backend/crates/features/data/src/reload.rs
```

**Bước (ghi lại để lưu vết, không còn áp dụng)**

1. ~~`GET /internal/rules/<host>` với `X-Edge-Token`~~ → `ReloadState` đọc
   `{version, rules, files, role_closure}` từ bundle đã load.
2. Cache ở phía Lua (`lc_rules`) — không còn áp dụng khi chưa có Lua.
3. Test contract: JSON khớp `bundle` types; host lạ 404. (Không còn endpoint
   để test.)

---

## E2 — Lua

### E2.1 — `rules.lua` (mới)

**File:** `conf/nginx/lua/lc/rules.lua`

**Bước**

1. `M.get(host)`:
   - Đọc `lc_rules` shm; nếu miss hoặc hết TTL → gọi `/internal/rules/<host>`
     bằng `resty.http`, lưu `{version, rules, files, role_closure, fetched_at}`.
   - Lỗi backend → trả `nil` (caller fail closed nếu path cần rule).
2. `M.resolve(path)`:
   - Chuẩn hoá: gộp `//`, bỏ trailing `/` trừ `/`, giữ case.
   - Duyệt rules, chọn prefix dài nhất; bằng nhau → `protected` thắng.
   - Trả `{ mode, required_roles, prefix }` hoặc `nil`.
3. `M.enforce()` (dùng trong `access_by_lua`):
   - Nếu không có rule → return.
   - Nếu `protected`:
     - Lấy session (`lc.session`); chưa login → `302 /login?next=<escaped path>`.
     - Mở rộng role người dùng bằng `role_closure`; nếu giao `required_roles`
       rỗng → `403` (JSON nếu path `/api/`, HTML nếu page).
     - Set `ngx.var.lc_protected = "1"` để nginx bypass cache.
4. `M.file_for(path)`:
   - Chọn `src` dài nhất khớp; trả `{ dest, required_roles }` hoặc `nil`.
5. Log không chứa cookie/token; chỉ host/path/decision.

### E2.2 — `tenant.lua`

**Bước**

1. `M.config(host)` gọi `/api/admin/v1/tenant/{host}/auth-config?name=<idp>` trên public Unix socket, cache `lc_oidc` 600s.
2. Cache key gồm host + idp name; không cache lỗi.
3. Trả `nil` khi non-200/thiếu field → caller `503` (fail closed).

### E2.3 — `session.lua`

**Bước**

1. Cookie name theo tenant: `lc_sess_<slug>` để 2 tenant trên cùng browser
   không dùng chung session.
2. `session_secret` lấy từ config (RAM bundle).
3. `openidc` options: `redirect_uri = https://<host>/callback`, scope
   `openid profile email`, `ssl_verify` theo env (prod bật).
4. Test: 2 host khác nhau → cookie khác nhau; secret thiếu → `503`.

### E2.4 — `edge.lua` + `internal.lua`

**Bước**

1. `edge.require_user()`: nếu chưa login → `302 /login?next=`; nếu login → set
   `lc_user_*` headers và `X-Edge-Tenant = slug`.
2. `edge.require_user_api()`: chưa login → `401` JSON; thiếu role → `403`.
3. `edge.login/logout/callback`: dùng `resty.openidc`; callback set cookie,
   `no-store`.
4. `internal.graphql_gate()`: CIDR matcher thật (IPv4 + IPv6), mặc định
   `127.0.0.1/32,::1/128`; ngoài → `404`.
5. **Public GraphQL cho build machine (RG3, `plans/dot-3b-render-graphql.md`):** thêm `access_by_lua_block` trên location `~ ^/api/[a-z0-9-]+/graphql` (port pattern opsense `04-api.conf` + `map/01-jwt.conf` + `map/05-cors.conf`): loopback (SSR) không token; external Bearer JWT (JWKS/HS256) hoặc `abt_` → introspect `POST /api/admin/v1/token/introspect` (`X-Edge-Token`, cache `ngx.shared.tenant` 60 s, fail-closed `401`) — endpoint đã có, chưa được Lua gọi; set `X-Tenant-Id`/`X-User-Id`/`X-User-Role`/`X-Client-Id`/`X-Audience-Id`. CORS `OPTIONS` → `204`. Chi tiết: `docs/04 §6.7`.
5. Test Lua bằng `resty` hoặc test container: CIDR đúng/sai, login redirect có
   `next` đúng encoding.

---

## X1.5 — Reload bundle

### Backend

**File:** `features/data/src/reload.rs`, `crates/cmds/src/serve.rs`

**Bước**

1. Poll `BUNDLE_FILE` mỗi 5s (hoặc `inotify` nếu có): so `mtime`/`size`/
   `version`.
2. Version mới:
   - Parse + validate; lỗi → giữ bundle cũ, log error.
   - Swap `TenantRuntime` **config** (brand/theme/rules/files/oidc) tại chỗ;
     **không** rebuild route table.
3. New slug: log warning “restart required”; không thêm route runtime.
4. Test: đổi `version` → brand/rules mới trong vòng 5s; bundle hỏng → giữ cũ.

### Astro

- `registry.ts` đã có TTL 5s (X1.2). Thêm test reload version.
- Không cần build lại image khi đổi config.

### nginx/Lua

- `lc_rules` TTL 5s; `lc_oidc` TTL 600s.
- Thêm endpoint admin/ops `POST /internal/cache/flush`? Chốt: chỉ dùng
  `docker exec` + `nginx -s reload` khi cần ngay; không thêm route public.

**Done:** đổi theme/rules trong DB → export → trong ≤ 5s edge + Astro + API
dùng cấu hình mới, không restart.
**Verify:** integration test đổi bundle fixture + đo thời gian.

---

## S2 — Protected prefixes

### S2.1 — Sinh rules

- Exporter (X1.3) đã sinh từ `sys_sitemap.hidden` + `sys_filemap.required_role_id`.
- Kiểm tra trên bundle dev:
  ```json
  "rules": [
    { "prefix": "/blog", "mode": "protected", "required_roles": ["viewer"] },
    { "prefix": "/blog/public", "mode": "public" },
    { "prefix": "/staff", "mode": "protected", "required_roles": ["staff"] }
  ]
  ```
- Test longest-prefix: `/blog`, `/blog/`, `/blog/a` → protected;
  `/blog/public/x` → public.

### S2.2 — Enforcement ở nginx

**File:** `conf/nginx/http.d/vhost/01-public.conf`, `map/01-auth.conf`

**Bước**

1. Thêm `access_by_lua_block { require("lc.rules").enforce() }` vào các location
   public (`/`, `/api/<slug>/v1/`, GraphQL). **Không** thêm vào `/internal/`,
   `/healthz`, `/metrics`.
2. Cache:
   ```nginx
   map $lc_protected $lc_bypass { default 0; "1" 1; }
   proxy_cache_bypass $lc_bypass;
   proxy_no_cache     $lc_bypass;
   add_header Cache-Control "private, no-store" always; # khi protected
   ```
3. Response:
   - Page chưa login: `302 /login?next=<path+query>`.
   - API chưa login: `401 { "error": "unauthenticated" }`.
   - Thiếu role: page `403` HTML; API `403 { "error": "Insufficient role", "required": [...] }`.
4. Đảm bảo `/login`, `/logout`, `/callback` **không** bị enforce (tránh loop).

### S2.3 — Role closure

- Session chứa roles gốc từ JWT.
- `rules.lua` mở rộng bằng `role_closure` trước khi so khớp.
- Test: `admin` (closure `admin→staff→viewer`) thỏa rule `viewer`.

### S2.4 — Tách page role / staff role

- Convention: role page (`viewer`) không tự động là staff (`staff`).
- Nếu muốn staff thấy page protected, nest `staff → viewer` trong `sys_role`.
- Test: user chỉ có `viewer` vào `/staff` → 403.

### S2.5 — Test matrix (bắt buộc trước khi bật)

| Path | User | Kỳ vọng |
|---|---|---|
| `/` | anonymous | 200 |
| `/blog` | anonymous | 302 `/login?next=/blog` |
| `/blog` | viewer | 200 |
| `/blog` | staff (không viewer) | 403 |
| `/blog/public` | anonymous | 200 |
| `/api/blog/...` | anonymous | 401 JSON |
| `/blog` | viewer + cache đã có bản public | không dùng cache (bypass) |

---

## S1 — Sitemap

### S1.1 — Endpoint per tenant

**File:** `pkgs/frontend/src/pages/sitemap.xml.ts` (hoặc `.astro`)

**Bước**

1. Đọc `Astro.locals.site` (middleware đã resolve host).
2. Nguồn URL:
   - Static routes (danh sách trong `src/sites/petverse/routes.ts`).
   - Snapshot URLs: gọi `GET /api/<slug>/v1/products?limit=...` (SSR loopback)
     hoặc đọc bundle `sitemap.entries` nếu backend chưa sẵn.
   - `sys_sitemap` overrides (bundle `sitemap.entries`).
3. Loại URL khớp rule `protected` (dùng cùng thuật toán longest-prefix; import
   helper TS).
4. Dedupe theo `loc`; ưu tiên `freq`/`priority` từ overrides.
5. URL tuyệt đối: `https://<host><loc>` — host lấy từ bundle `hosts` (host đang
   request), **không** `Astro.url.origin`.
6. `Content-Type: application/xml; charset=utf-8`.

### S1.2 — robots.txt

- `src/pages/robots.txt.ts`: `User-agent: *`, `Allow: /`, `Disallow:` các
  prefix protected, `Sitemap: https://<host>/sitemap.xml`.
- Không chặn `/api/` (không cần index nhưng không phải security).

### S1.3 — Test

- Hidden URL không xuất hiện trong sitemap.
- Public override `/blog/public` xuất hiện dù `/blog` hidden.
- 2 host → 2 sitemap khác nhau (không cache lẫn).

---

## S3 — `/img/` + filemap

### S3.1 — Backend image route

**File**

```text
pkgs/backend/crates/cmds/src/api/images.rs
pkgs/backend/crates/cmds/src/api/s3.rs
```

**Bước**

1. Route `GET /img/<src...>` (actix handler trực tiếp trong `Configure`, không
   qua dispatcher vì cần stream).
2. Resolve:
   - Lấy host → tenant runtime (bundle).
   - `files` chọn `src` dài nhất khớp path.
   - `key = dest + remainder`; chuẩn hoá `..`, `//`; assert `key.starts_with(dest)`.
   - Không match → trả default image (`DEFAULT_IMAGE`, `static/img/default.webp`).
3. S3: `aws-sdk-s3` `GetObject` (bucket/region/credentials từ env); stream body
   về client; set `Content-Type` theo extension, `Cache-Control: public,
   max-age=86400, immutable`.
4. Object không tồn tại → default image (200), không 404 (tránh vỡ ảnh).
5. Không nhận `dest`/bucket từ request; không log key đầy đủ nếu bucket private?
   key OK, không log credentials.
6. Test với `S3` trait mock:
   - map đúng; traversal `../../` bị chặn; no map → default; 404 object →
     default.

### S3.2 — Role cho ảnh

- `files[].required_roles` khác rỗng → `rules.lua` enforce trước khi proxy
  `/img/` (dùng cùng session).
- Ảnh public mặc định không cần role.

### S3.3 — Admin filemap

- Đã có `PUT /api/admin/v1/tenants/{id}/files` (D6.2).
- Validate `src` bắt đầu/kết thúc `/`, `dest` không rỗng, không `..`.
- Sau khi lưu → export + reload; test ảnh mới xuất hiện ≤ 5s.

**Done:** `/img/products/a.webp` trả ảnh từ S3; mapping sai → default; traversal
không thể đọc ngoài prefix.
**Verify:** `cargo test -p cmds images` + `curl -I /img/...`.

---

## E3 — Staff UI (tùy chọn, chờ thiết kế)

- Chỉ làm khi có Figma cho `/staff/`.
- Route đã có (`03-protected.conf`), OIDC đã bảo vệ; chưa có page → để `503`
  hoặc trang “coming soon”.
- Không chặn MVP public.

---

## Checkpoint C5

| Kiểm tra | Lệnh | Kỳ vọng |
|---|---|---|
| Internal | `curl -H X-Edge-Token ... /internal/oidc/petverse.vn/config` | 200, secret có |
| Token sai | không header | 401 |
| Rules | `/internal/rules/petverse.vn` | version + rules |
| Protected | matrix S2.5 | đúng |
| Cache | protected response | `private, no-store` |
| Reload | đổi bundle version | ≤ 5s |
| Sitemap | hidden URL | không có |
| Ảnh | `/img/products/x` | ảnh/default |
| Traversal | `/img/../../etc/passwd` | default/400 |
| nginx | `nginx -t` | OK |

## Rủi ro

| Rủi ro | Chặn |
|---|---|
| Lua đọc file bundle blocking | Dùng E1.2 endpoint + cache shm |
| Rule sai thứ tự → hở trang | Longest-prefix + tie protected; test matrix |
| Cache phục vụ bản protected cho anonymous | `proxy_cache_bypass` + `private, no-store`; test |
| OIDC loop do enforce cả `/login` | Whitelist location auth |
| Session dùng chung giữa tenant | Cookie name theo slug |
| `lc_oidc` cache 600s làm thay đổi chậm | Chấp nhận; flush/reload khi khẩn |
| CIDR matcher sai IPv6 | Test IPv4/IPv6; mặc định đóng |
| S3 stream làm treo worker | Timeout + `Content-Length`; fallback default |
| Ảnh private bị đoán key | `dest` whitelist + không nhận path từ client ngoài `src` |
