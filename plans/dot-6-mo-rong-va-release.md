# Đợt 6 — Trang còn lại & release

**Mục tiêu:** hoàn tất các trang MVP, đóng gói image `lazycat-monoserver`, chạy
smoke test end-to-end, có runbook go-live và rollback.

**Phụ thuộc:** Đợt 2 (F2/F3), Đợt 3 (API live), Đợt 5 (edge xong).
**Ước lượng:** 1.5–2 tuần.
**Docs:** `docs/architecture.md §11–12`, `docs/01 §5–8`, `docs/04 §10`,
`docs/02 §10`.

> **Điều kiện thiết kế:** `docs/01 §353` ghi rõ `/category/[slug]`,
> `/product/[id]`, `/compare`, `/feedback`, `/kiến-thức`, `/lazy-cat`,
> `/blog/[slug]` **chưa có Figma**. Chỉ bắt đầu một trang khi có thiết kế (hoặc
> chấp nhận dùng layout hiện có); nếu chưa, giữ placeholder và không đánh dấu
> C6 cho trang đó.

## Thứ tự

```text
M3.1 product detail → M3.2 category → M3.3 compare → M3.4 feedback
M3.5 content pages → M3.6 SEO/meta
M4.1 www + host redirect → M4.2 Earthfile → M4.3 supervisor/env
M4.4 observability → M4.5 smoke/e2e → M4.6 release/runbook
```

---

## M3 — Trang MVP

### M3.1 — Product detail (`/product/[id]`)

**File:** `src/pages/product/[id].astro`, `src/components/CompareButton.svelte`

**Bước**

1. SSR gọi GraphQL `product(id)` (đã có ở M1.4); không gọi REST từ SSR.
2. Layout: ảnh (`/img/...`), tên, giá, nutrition (DMB), mô tả, tag.
3. `CompareButton` dùng `compareStore` (thêm/xoá, max 4); disabled + tooltip khi
   đủ 4.
4. 404 khi product không tồn tại: `Astro.response.status = 404` + trang
   “Không tìm thấy”.
5. Canonical + OG image (M3.6).
6. Test: id hợp lệ render; id lạ 404; nút compare cập nhật store.

### M3.2 — Category (`/category/[slug]`)

**Bước**

1. Map slug → filter:
   - `meo`/`cho` → `product_type`? (thực tế là loài; nếu Sheet chưa có field
     species, dùng tag `cat`/`dog` hoặc filter theo `tags`).
   - `hat`/`uot`/`snack` → `product_type`.
   - `kitten`/`senior` → `life_stage`.
2. SSR gọi `products(filter, limit, offset)`; phân trang hoặc “xem thêm”.
3. FilterChips + ProductGrid hydrate với `apiBase` từ layout.
4. Slug lạ → 404 (không render rỗng).
5. Test: từng slug trả đúng tập; slug lạ 404.

### M3.3 — Compare (`/compare`)

**Bước**

1. Shell SSR (không có dữ liệu); island đọc `ids` từ URL hoặc localStorage.
2. Gọi `fetchCompare(ids)` (`ids=1,2,3`), render bảng nutrition.
3. Trạng thái: rỗng (“chưa chọn sản phẩm”), loading, lỗi (retry).
4. Nút xoá từng item + “xoá tất cả”; cập nhật URL (`?ids=`) để share.
5. SSR fallback: nếu có `?ids=` thì render server-side luôn (tốt cho SEO? —
   compare thường noindex; chốt `noindex`).
6. Test: 1–4 item, id lạ bị bỏ, max 4.

### M3.4 — Feedback (`/feedback`)

**Bước**

1. Form: message (bắt buộc), product_name (tùy chọn), honeypot field.
2. Submit `fetchFeedback`; disable khi đang gửi; hiện success/error.
3. Client validate giống server (≤ 2000 ký tự) để giảm 422.
4. Không log nội dung; không hiển thị lại message trong HTML.
5. Test: submit thành công (mock), lỗi mạng, message rỗng.

### M3.5 — Content pages

**File:** `src/pages/kiến-thức.astro`, `src/pages/lazy-cat.astro`,
`src/pages/blog/[slug].astro` (nếu dùng), `src/content/` (nếu có).

**Bước**

1. Nội dung Markdown trong repo (không CMS ở MVP).
2. Layout đọc `site.brand`/theme; không hard-code tenant.
3. `/blog/*` là prefix có thể bị protected (S2) — page vẫn tồn tại, edge chặn.
4. Test build render đủ trang; link nội bộ không 404.

### M3.6 — SEO/meta

**Bước**

1. Mỗi page set:
   - `<title>`, `<meta name="description">`, canonical `https://<host><path>`.
   - OG/Twitter tags (ảnh `/img/...`).
2. `sitemap.xml`/`robots.txt` (S1) đã có.
3. Trang compare/feedback: `noindex`.
4. Test: canonical đúng host; 2 tenant khác canonical.

---

## M4 — Release

### M4.1 — `www` + host redirect

**File:** `conf/nginx/http.d/vhost/01-public.conf`, `map/01-auth.conf`

**Bước**

1. Map:
   ```nginx
   map $host $lc_apex_host {
       "~^www\.(.+)$" $1;
       default        "";
   }
   ```
2. Nếu `$lc_apex_host` khác rỗng → `return 301 https://$lc_apex_host$request_uri;`
   (đặt trước mọi location public, trừ `/healthz`).
3. Bundle **không** chứa host `www` (đúng `docs/06 §2.1`).
4. Test: `Host: www.petverse.vn` → 301 `petverse.vn`; `Host: petverse.vn` → 200.

### M4.2 — Earthfile

> **ĐÃ LÀM PHẦN LỚN (2026-12-15).** `Earthfile` ở repo root đã có đủ:
> `build-binaries` (`cargo build --release --locked -p cmds`; 2026-12-23 đổi
> thành prebuilt từ CI — xem dưới), `+frontend`
> (`INTERNAL_GRAPHQL_URL=http://127.0.0.1:80`, `PUBLIC_USE_MOCK=false`,
> `npm ci`), **`+lualib`** (clone tag-pinned `lua-resty-openidc/session/
> jwt/http/openssl/ffi-zlib` + `luarocks install lua-cjson` → `/out/resty`,
> bắt chước `../opsense-rs/Earthfile` — phần này trước đây không có trong
> plan/doc nào), `+image` (supervisor + alloy qua apt Grafana,
> `EXPOSE 80`, `HEALTHCHECK :8081/healthz`) kèm **build guard**:
> `nginx -t` + `luajit require(lc.edge, lc.tenant, lc.session,
> resty.openidc)` + `luajit -bl lc/edge.lua`.
> `conf/nginx/map/` được cài vào image thành `conf/map.d/` (đổi tên có
> chủ đích — sửa `http.conf` phải nhớ chi tiết này).
>
> **Chưa làm (giữ dưới dạng bước):** bỏ `COPY fixtures/bundle.json`
> (hiện vẫn bake fixture dev vào image — xoá khi exporter X1.3 ở Đợt 4
> xong, xem bước 2); `USER` non-root (bước 3). Kiểm chứng build thực tế
> (`earthly +image`) chưa chạy trong môi trường này.

**File:** `Earthfile`

**Bước**

1. Backend target `build-binaries` (2026-12-23):
   - Ưu tiên binary prebuilt từ CI ở `binaries/<arch>/backend` (x86_64/aarch64),
     chọn theo `uname -m` — CI build cả hai target trên runner x86 (aarch64 qua
     `cargo zigbuild`, không QEMU) và upload artifact `rust-backend-<target>`
     (xem `.github/workflows/release.yml`
     job `build-backend`); không có prebuilt thì fallback `cargo build
     --release --locked -p cmds` trong container (host-native, chỉ cho local).
   - Crate `cmds`, bin `backend` (từ refactor `e7e139f`); nếu workspace có nhiều
     binary, chỉ định `--bin backend`.
2. Sửa frontend target:
   - `ARG INTERNAL_GRAPHQL_URL=http://127.0.0.1:80` (bỏ `:3000`).
   - `PUBLIC_USE_MOCK=false`.
   - **Không** copy `bundle.json` vào image; bundle do exporter/volume tạo lúc
     runtime. *(TẠM thời: Earthfile hiện COPY `models/bundle/tests/fixtures/
     bundle.json` vào `/var/lib/lazycat/bundle.json` tới khi X1.3 có; khi đó
     phải là volume, nếu không redeploy đè mất bundle runtime.)*
   - `npm ci` dùng lockfile; cache layer.
3. Runtime image:
   - Copy `build/backend`, `build/astro-dist`, `build/astro-node-modules`,
     `build/node`, `conf/nginx`, Lua libs.
   - Lua libs từ stage `+lualib` (plain-Lua vendored + `cjson.so`); repo
     `conf/nginx/lua/` → `/usr/local/openresty/nginx/lua/`.
   - `conf/nginx/map/` → image `conf/map.d/`; `http.d/` giữ nguyên tên;
     `http.conf` → `nginx.conf`.
   - Build guard trước khi đóng image: `nginx -t`, `luajit` require các
     module `lc.*` + `resty.openidc`, `luajit -bl lc/edge.lua`.
   - `USER` non-root cho app? nginx cần root cho :80 — dùng `nginx` master root,
     worker `nobody`; api chạy user riêng, socket `0666`/group.
   - `VOLUME /var/lib/lazycat`.
   - `EXPOSE 80`.
   - `HEALTHCHECK CMD wget -qO- http://127.0.0.1:8081/healthz || exit 1`.
4. Build local: `earthly +image`; kiểm tra size và không có secret trong layer
   (`docker history`, `grep`).

### M4.3 — Supervisor + env + boot order

> **ĐÃ LÀM PHẦN LỚN (2026-12-15).** `conf/supervisord.conf` đã có 4 program
> (`backend` priority 10, `astro` 20, `nginx` 30, `alloy` 40), foreground,
> log ra `/var/log/lazycat/*.log`, env backend set trong file:
> `BUNDLE_FILE`, `DATA_DIR`, `INTERNAL_EDGE_TOKEN` (passthrough từ env
> container); astro: `HOST`/`PORT`/`BUNDLE_FILE`/`INTERNAL_GRAPHQL_URL`.
>
> **Chưa làm:** program `bundle-init` (chạy `backend export-bundle` trước
> backend — phụ thuộc exporter X1.3 Đợt 4); env `RUST_LOG` cho backend;
> `.env.example`; test boot order (bước 5). Các env khác trong bước 2
> (`DATABASE_URL`, `MASTER_KEY`, …) truyền qua container env chứ không
> khai báo trong supervisord.

**File:** `conf/supervisord.conf` (hoặc `supervisord/*.ini`), `.env.example`

**Bước**

1. Program:
   - `bundle-init`: chạy `backend export-bundle` nếu `BUNDLE_FILE` chưa có
     và `DATABASE_URL` có; `startsecs=0`, `autorestart=false`.
   - `backend`: `priority` sau `bundle-init`; env `RUST_LOG`.
   - `astro`: `node ./dist/server/entry.mjs`, `HOST=127.0.0.1`, `PORT=4321`.
   - `nginx`: foreground.
   - `alloy`: config từ env.
2. Env bắt buộc (đối chiếu `docs/02 §10`):
   `DATABASE_URL`, `BUNDLE_FILE`, `DATA_DIR`, `MASTER_KEY`,
   `GOOGLE_SA_JSON_PATH`, `REFRESH_INTERVAL`, `INTERNAL_EDGE_TOKEN`,
   `ADMIN_OIDC_*`, `S3_*`, `DEFAULT_IMAGE`, `RETAINED_BUNDLES`.
3. Volume `DATA_DIR` (feedback, audit, snapshot, bundle) — không có volume =
   mất dữ liệu khi redeploy.
4. `MASTER_KEY` chỉ từ secret manager/env, không bake image.
5. Test boot order:
   - không bundle + DB down → API 503, `/healthz` 200.
   - có bundle → public 200 ngay.

### M4.4 — Observability

**Bước**

1. Alloy:
   - Scrape `127.0.0.1:8081/metrics` + `/nginx_status`.
   - Ship `/var/log/lazycat/*.log`, nginx JSON, admin log.
2. Log redaction:
   - `Authorization`, `Cookie`, `Set-Cookie`, body token, `abt_*`.
3. Alert đề xuất:
   - `health` 503 > 5 phút.
   - bundle export fail.
   - 5xx rate > 1%.
   - 429 rate tăng bất thường.
4. Dashboard tối thiểu: request rate, p95, 4xx/5xx, cache hit, refresh duration.

### M4.5 — Smoke + e2e

**File:** `pkgs/frontend/e2e/*.spec.ts`, `scripts/smoke-*.sh`

**Bước**

1. Playwright:
   - home (host đúng), search (query + filter), product detail, compare 2–4,
     feedback submit (mock backend hoặc live staging).
   - host lạ → 404.
   - protected: anonymous → login redirect; user thiếu role → 403 (staging có
     IdP test).
2. Backend integration:
   - DB down + bundle → public 200 / admin 503.
   - bundle hỏng → giữ bundle cũ.
   - export + rollback.
   - ETag 304.
3. Load test nhẹ (k6/`hey`): `/` 100 rps trong 1 phút, p95 < 500ms (cache hit);
   REST không cache p95 < 100ms.
4. Chạy toàn bộ trong CI trên PR release.

### M4.6 — Release + runbook

**File:** `.github/workflows/release.yml`, `docs/` (runbook)

**Bước**

1. Workflow:
   - Trigger tag `v*`.
   - Build `+image --push --IMAGE_NAME=ghcr.io/<owner>/lazycat-monoserver`.
   - Chạy `cargo test`, `npm test`, `npm run build` trước khi push.
2. Runbook go-live:
   - Seed platform tenant + dev/prod tenant (D2.3).
   - Set env/secret.
   - Chạy exporter lần đầu (`export-bundle`).
   - Khởi động container; kiểm tra `/healthz`, `/api/<slug>/v1/health`, `/`.
   - `www` redirect, sitemap, robots.
3. Rollback:
   - Image tag trước + bundle retained (X1.3).
   - `POST /bundle/rollback` hoặc copy `bundle.<version>.json` → `bundle.json`,
     `nginx -s reload`.
4. Incident checklist:
   - DB down → public vẫn chạy; admin 503.
   - Sheet lỗi → snapshot cũ; xem `report.json`.
   - IdP down → protected 503; public 200.
   - `MASTER_KEY` sai → OIDC unavailable; public 200.

---

## Checkpoint C6 (Definition of Done)

| Hạng mục | Điều kiện |
|---|---|
| Trang | home, search, category, product, compare, feedback, content render đúng |
| Host | apex 200; `www` 301; host lạ 404 |
| API | REST + GraphQL live, ETag/304, rate limit 429 |
| Admin | tenant/token/bundle/rollback qua socket, 401/403/503 đúng |
| Edge | protected 302/403, `/img/` default khi thiếu, sitemap loại hidden |
| Bảo mật | không secret trong image/bundle plaintext; log redaction; admin socket `0660` |
| Vận hành | volume `DATA_DIR`; boot order; healthcheck; Alloy |
| Test | cargo + npm + Playwright + smoke scripts xanh |
| Release | image `ghcr.io/<owner>/lazycat-monoserver:vX` chạy được |
| Docs | runbook + rollback cập nhật |

## Rủi ro cuối

| Rủi ro | Chặn |
|---|---|
| Image chứa bundle dev/secret | Không COPY bundle; `.dockerignore`; quét layer |
| Boot order sai → 503 kéo dài | `bundle-init` trước API; healthcheck riêng |
| `www` redirect loop | Map chỉ khớp `^www\.`; test |
| Sitemap lộ URL hidden | Dùng chung helper resolve rule; test |
| Playwright flaky do cache | Test dùng host riêng + `Cache-Control: no-store` ở staging |
| Load test đánh vào cache bypass | Đo riêng HTML cache hit và REST |
| Quên rotate `MASTER_KEY` sau export | Runbook bắt buộc export lại sau rotate |
| Thiếu volume | Deployment checklist chặn nếu `DATA_DIR` không mount |
