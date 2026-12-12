# Demo snapshot — frontend mẫu không cần backend

Một file `snapshot.json` (đúng format backend `snapshot.json`, xem
`docs/08-data-pipeline.md §4.4`) là nguồn dữ liệu duy nhất cho frontend mẫu:

```bash
cd pkgs/frontend
npm run dev            # mặc định mock ON (PUBLIC_USE_MOCK != 'false')
# mở http://localhost:4321  (bundle.json đã map localhost → petverse)
# http://127.0.0.1:4321 cũng vào được: demo mode fallback tenant mặc định
# (DEFAULT_SITE env, thiếu thì tenant đầu tiên trong bundle — registry.ts).
```

## Cách hoạt động

- SSR pages đọc `demo/snapshot.json` bằng `fs` lúc chạy
  (`src/lib/demoSnapshot.server.ts`, override đường dẫn bằng `DEMO_SNAPSHOT`)
  và render **ngay** (home grid, `/category/meo|cho`, `/search?q=`,
  `/product/<id>`) — không cần chờ island search.
- Cùng JSON được nhúng vào `<script id="demo-snapshot">` khi demo mode
  (`src/components/DemoData.astro`); islands đọc qua
  `src/lib/demoSnapshot.ts` → `clientSnapshot()`.
- `src/lib/api.ts` / `src/lib/graphql.ts` nhánh mock đọc từ snapshot này;
  TS mocks trong `src/lib/mocks/` chỉ còn là fallback (test/unit).
- Ảnh là SVG placeholder trong `public/images/` (không qua S3/`/img/`).

## Chuyển sang dữ liệu thật

Khi backend Đợt 3 xong: trỏ `DEMO_SNAPSHOT` vào snapshot backend export
hoặc build với `PUBLIC_USE_MOCK=false` (Earthfile production đã set).
Không sửa UI.

## Sửa dữ liệu mẫu

Sửa `snapshot.json` rồi reload — server cache theo mtime nên tự nhận thay đổi.
`protein_pct`/`carb_pct` (DMB) được tính lazy lúc load, không cần ghi trong file.
