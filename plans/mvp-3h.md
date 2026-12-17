# MVP 3 giờ — Lazy Cat Petverse

Một file. Làm đúng thứ tự. Dừng khi bảng Done cuối file xanh.
Các file `dot-*` là lịch sử, không làm trong 3 giờ này.

## Đã có (đo 2026-12-16, không làm lại)

| Việc | Bằng chứng |
|---|---|
| Backend unit test | `cargo test --workspace` xanh (test DB thật bị `ignore`) |
| Clippy | `cargo clippy --workspace --all-targets -- -D warnings` sạch |
| Frontend | `npm test` trong `pkgs/frontend` (vitest) xanh |
| Image | `Earthfile` targets `backend`, `frontend`, `lualib`, `image`. `SAVE IMAGE --push`. Supervisord: nginx, `backend server --sock /var/run/backend.sock`, astro `:4321`, alloy |
| UI copy Figma | `docs/design.json` (file `8h6oYge9OqXEed6FULlBUm`). Heading, chips, feedback, footer, search, product detail đã nằm trong component (`SearchBox.svelte`, `FilterChips.svelte`, `FeedbackForm.svelte`, `ProductDetail`) |
| Màn hình | `/` home, `/search`, `/product/[id]`, `/category/meo`, `/category/cho`. Render: `fetchScreen` → mock bundle+`demo/snapshot.json`, hoặc GraphQL rồi fallback bundle |

## Còn thiếu để MVP chạy được

1. Không có `docker-compose.yml`.
2. Image build với `PUBLIC_USE_MOCK=false` và trỏ GraphQL vào `http://127.0.0.1:80`. Backend boot từ `BUNDLE_FILE` khi DB down. Compose phải đưa site lên `:80` và trang `/` `/search` ra đúng copy Figma.
3. Chưa có một lệnh smoke gắn image + trình duyệt.

## Ngoài 3 giờ (cắt)

1D YAML mẫu / benchmark / freeze. Exporter, secret, warm-start (dot-4 Track B). RG3/RG4. OIDC, prefix được bảo vệ, `/img/` filemap, sitemap, redirect `www` (dot-5, dot-6). Desktop pixel-perfect (P3). Số "122 sản phẩm" trên Figma — demo chỉ có snapshot hiện có.

## Việc làm

### 0 — 20 phút — chốt baseline

```bash
cd pkgs/backend && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings
cd pkgs/frontend && npm test
```

Đo 2026-12-16 trên nhánh `mvp/3h` — đã xanh, không sửa gì:

- `cargo test --workspace`: 54 binary, 0 fail, 2 bị `ignore` (nhờ DB thật).
- `cargo clippy --workspace --all-targets -- -D warnings`: sạch (11.94 s lần đầu).
- `npm test`: 23 file, 137 test pass.
- Bench có sẵn (`benches/gate.rs`, `parse.rs`, `component.rs`, `assembly.rs` + `support/`), chạy được với `divan`:

```text
cargo bench -p library-restapi --bench gate
validation_fail      249–262 ns
type_mismatch      306–327 ns
shared_predicate_hardcoded   340–349 ns   (không đổi theo số guard)
shared_predicate_gate_unmemoised 377–614 ns (tăng theo số guard)
```

Sửa chỉ khi lệnh đỏ. Không thêm test mới nếu đã xanh.

### 1 — 70 phút — `docker-compose.yml` ở root

Một service `web` build bằng Earthly hoặc chạy image `lazycat-monoserver:latest`.

- Port `80:80`.
- Volume ghi được cho `/var/lib/lazycat` (bundle runtime, xem `Earthfile` và `docs/06`).
- Env tối thiểu: `BUNDLE_FILE=/var/lib/lazycat/bundle.json`, `DATA_DIR=/var/lib/lazycat`, `INTERNAL_EDGE_TOKEN` (giá trị dev, không commit secret thật).
- Postgres chỉ thêm khi backend refuse boot không có `DATABASE_URL`. Mặc định không thêm: backend đã boot bằng bundle khi DB down.
- `depends_on` chỉ cho dependency thật sự cần để `/` trả HTML.

File compose ngắn. Không Grafana, không exporter, không OIDC.

**Xong khi:** `docker compose up -d` rồi

```bash
curl -fsS http://127.0.0.1:8081/healthz
curl -fsS http://127.0.0.1/ | grep -F "Tìm thức ăn chuẩn dinh dưỡng nhất"
curl -fsS "http://127.0.0.1/search" | grep -E "Sản phẩm|Tìm Kiếm"
```

### 2 — 50 phút — trang giống `design.json`

So 3 frame mobile (393px), không đo pixel desktop:

| Frame | Phải thấy |
|---|---|
| Home `3813:3` / `3826:864` | "Tìm thức ăn chuẩn dinh dưỡng nhất cho mèo của bạn", "Hôm nay Boss nhà bạn cần gì?", placeholder "Nhập tên hạt, pate...", chips (Trị kén ăn, Bụng nhạy cảm, Pate Súp thưởng, Ngừa sỏi thận, Mèo thừa cân, Hạt khô giòn rụm), feedback "Gửi Ngay", footer © 2026 LazyCatPetverse |
| Search `3826:1076` | ô search, nút Lọc, lưới sản phẩm, giá dạng `đ` |
| Detail `3943:11581` | breadcrumb, tab Nổi bật / Thành Phần / Thông tin sản phẩm, "Sản phẩm khác từ" |

Sửa chỉ file render nếu một dòng trên thiếu: `pkgs/frontend/src/pages/index.astro`, `search.astro`, `product/[id].astro`, component tương ứng, `bundle.json` (cả `pkgs/frontend/bundle.json` và fixture backend mà `Earthfile` copy). Giữ `npm test` xanh.

Màu đã có trong `global.css`: ink `#2a4659`, CTA gần `#FBAB45` / `#e0830d`. Không đổi hệ thống token.

### 3 — 40 phút — image

```bash
earthly +image
```

`SAVE IMAGE` local là đủ khi không có registry. `--push` chỉ khi `IMAGE_NAME` trỏ registry thật.

Rồi `docker compose up -d --build` (hoặc tag image compose dùng) và lặp curl ở bước 1. Mở `http://127.0.0.1/` và `/search` và một `/product/<id có trong snapshot>`.

**Giới hạn môi trường này (đo 2026-12-16, nhánh `mvp/3h`):** `docker compose` chưa được
cài (chỉ engine `docker`, không có compose plugin), và `earthly +image` bị kill
(`EXIT 137`) ở step `+backend` vì container chỉ có **1.9 GiB RAM / 2 CPU** — cargo
release bị OOM, không phải lỗi Dockerfile. Chứng minh code build được: cùng
`cargo build --release --locked -p cmds` chạy native xong trong 4m 27s.
=> Giờ trên máy có cấu hình đủ RAM, hoặc build image bằng `docker buildx`/máy
khác; compose chỉ cần chạy với image đã có.

## Done

| Cổng | Lệnh | Kỳ vọng |
|---|---|---|
| Backend test | `cargo test --workspace` | ok, không fail |
| Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | không warning |
| Frontend | `cd pkgs/frontend && npm test` | pass |
| Image | `earthly +image` | image `lazycat-monoserver` |
| Compose | `docker compose up -d` | container healthy |
| Site | curl + nhìn 3 frame | copy khớp bảng bước 2 |
