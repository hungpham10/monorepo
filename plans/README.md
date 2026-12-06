# Kế hoạch triển khai — Lazy Cat Petverse (Plan v7)

Thư mục này chia việc triển khai Plan v7 thành 6 đợt. Riêng **Đợt 1 được tách
nhỏ thành 1A–1E** để hoàn thiện và tối ưu `library-restapi` (component + lắp ghép
bằng YAML) trước. Mỗi file là một kế hoạch step-by-step, bám theo trạng thái repo
tại thời điểm viết (2026-12-05) và các tài liệu trong `docs/`.

## Cách dùng

1. Đọc `docs/architecture.md` trước để nắm kiến trúc đích.
2. Làm theo đúng thứ tự đợt; trong mỗi đợt, làm theo thứ tự task đã đánh số.
3. Mỗi task có **Bước**, **File**, **Done** (điều kiện hoàn thành) và **Verify**
   (lệnh kiểm tra). Chỉ đánh dấu xong khi `Verify` chạy sạch.
4. Nếu thực tế lệch plan: **sửa docs trước**, rồi sửa plan, rồi mới code — để
   docs/plans/code không lệch nhau.
5. Task ID (`1A.4`, `X1.1`, `D2.3`…) khớp với `docs/06`, `docs/05` và
   `docs/03` để tra cứu chéo.

## Danh sách đợt

| Đợt | File | Nội dung | Phụ thuộc | Ước lượng |
|---|---|---|---|---|
| 1 | [dot-1-restapi.md](dot-1-restapi.md) | **Index 1A–1E** + tiêu chí freeze contract | — | — |
| 1A | [dot-1a-restapi-core.md](dot-1a-restapi-core.md) | Hợp đồng HTTP: `ApiError` headers, query theo method, `check()` bắt buộc, `serve(state)` | — | 2–3 ngày | **DONE / on review** |
| 1B | [dot-1b-component-model.md](dot-1b-component-model.md) | `RouteSpec`/`ComponentSpec`, registry controller/gate/component, macro-restapi, `AppState` extensions | 1A | 3–4 ngày |
| 1C | [dot-1c-yaml-assembly.md](dot-1c-yaml-assembly.md) | Parse/validate YAML, ghép module, multi-system/instance, CLI `validate` | 1B | 3–4 ngày |
| 1D | [dot-1d-restapi-hardening.md](dot-1d-restapi-hardening.md) | Hệ thống mẫu bằng YAML, dọn known gaps, benchmark, freeze | 1C | 2–3 ngày |
| 1E | [dot-1e-bundle-va-sql.md](dot-1e-bundle-va-sql.md) | `core::bundle` (X1.1), loader FE (X1.2), F1, D1 SQL (song song 1A–1D) | — | 4–5 ngày |
| 2 | [dot-2-giao-dien-va-schema.md](dot-2-giao-dien-va-schema.md) | Listener/health/feedback (A2, A3), schema đầy đủ (D2), frontend theo bundle (F2, F3) | Đợt 1 (1A–1E) | 1.5–2 tuần |
| 3 | [dot-3-mvp-live.md](dot-3-mvp-live.md) | Sheet → Snapshot (M1), GraphQL + REST read-only, live qua nginx, cache/ETag/rate limit (M2) | Đợt 1, 2 | 2–2.5 tuần |
| 4 | [dot-4-admin-va-exporter.md](dot-4-admin-va-exporter.md) | `tenant`/`auth`/`crypto`/`token`, admin socket (D3–D6), exporter + warm start + secrets (X1.3, X1.4, X1.6) | Đợt 1, 2, 3 | 2–3 tuần |
| 5 | [dot-5-edge.md](dot-5-edge.md) | Internal OIDC endpoint (E1), Lua (E2), reload (X1.5), protected prefixes (S2), sitemap (S1), `/img/` (S3) | Đợt 1, 4 | 1.5–2 tuần |
| 6 | [dot-6-mo-rong-va-release.md](dot-6-mo-rong-va-release.md) | Trang còn lại (M3), sitemap/robots/www, image, release (M4) | Đợt 2, 3, 5 | 1.5–2 tuần |

Tổng: **~6–8 tuần** cho 1 dev nếu làm tuần tự; ít hơn nếu song song backend /
frontend đúng như ghi trong từng đợt. Riêng Đợt 1 (1A–1E) ~1.5–2 tuần nếu 1E chạy
song song.

## Sơ đồ phụ thuộc

```text
Đợt 1A → 1B → 1C → 1D        (restapi: component + YAML assembly)
   │      │
   │      └── 1E (bundle + FE loader + SQL, song song 1A–1D)
   ▼
Đợt 2 (A2/A3, D2, F2/F3)
   │
   ├──▶ Đợt 3 (M1, M2)
   │        │
   │        └──▶ Đợt 4 (D3–D6, X1.3/X1.4/X1.6)
   │                     │
   │                     └──▶ Đợt 5 (E1, E2, X1.5, S1–S3)
   │                                      │
   └──────────────────────────────────────┴──▶ Đợt 6 (M3, M4)
```

- 1A–1D là **đường găng của restapi**: 1B freeze contract → component teams + 1C
  chạy song song; 1D xác nhận lắp được hệ thống mẫu bằng YAML.
- 1E độc lập hoàn toàn với restapi, chạy song song 1A–1D.
- Đợt 3 và Đợt 4 có thể chồng lấn: exporter (X1.3) chỉ cần D2 + `core::bundle`,
  nhưng admin routes (D6) cần auth (D4) trước.
- Đợt 5 bắt buộc sau Đợt 4 vì edge đọc bundle đã mã hoá secret (X1.6) và dùng
  endpoint `/internal/oidc/*` (E1).
- Đợt 6 làm song song được với Đợt 5 phần UI, nhưng release cuối phải sau S1–S3.

## Quy ước chung

- **Nhánh:** mỗi đợt một nhánh `plan/dot-N` (Đợt 1: `plan/1a-...`, `plan/1b-...`),
  mỗi task một commit nhỏ (`feat(restapi): ApiError headers (1A.2)`).
- **Test trước khi sang task khác:** backend `cargo test -p <crate>`, frontend
  `npm test -- --run`.
- **Không thêm dependency ngoài repo** (trừ crate trong `docs/02 §2`); mọi thứ
  phải build standalone.
- **Không đưa secret vào bundle dạng plaintext** (X1.6); không log
  `Authorization`, body token, `abt_*`.
- **Fail closed:** host lạ → `404`; bundle thiếu/hỏng → `503` + `Retry-After`;
  thiếu role → `403`; thiếu OIDC config → `503`.
- **Một nguồn schema:** bundle Rust (`core`) và TS (`sites/bundle.ts`) phải
  khớp `docs/06`; test round-trip bằng cùng một file fixture.

## Trạng thái repo (baseline)

| Mảng | Đang có | Thiếu / lệch |
|---|---|---|
| `library-restapi` | Gate/Route/Branch/Input/Output, `serve(path,state,configures)`, query decode theo method, `check()` bắt buộc, `ApiError` headers, `parse_data/parse_query` | Component/registry, YAML assembly, macro-restapi thật (1B/1C) |
| Backend crates | `restapi`, `typetag`, `resolver`, `secret`, macros | `core`, `data`, `tenant`, `auth`, `crypto`, `token`, `search`, `graphql`, `feedback`, `api` |
| Frontend | 61 file, pages/components/stores/mocks, `package-lock.json` | `node_modules`, bundle loader, `www`, drift URL |
| SQL | 10 bảng + seed + 3 file `07-*` | `DOUBLE`, `tenant_id` nullable, brand/theme/active, RBAC, sitemap/filemap mới |
| nginx | Lua OIDC đầy đủ | `/img/`, rule engine, reload bundle, internal metrics |
| Docs | 01–06 + architecture theo v7 | Không sửa trong đợt 1 (trừ khi lệch thực tế) |

## Mốc kiểm soát (checkpoint)

| Mốc | Sau đợt | Điều kiện |
|---|---|---|
| C1 | 1 | `cargo test -p library-restapi` xanh (gồm assembly + system mẫu); `Assembly::validate` bắt 6 lỗi; `npm test` xanh với bundle; SQL PG bootstrap sạch |
| C2 | 2 | Boot `lazycat-api` chỉ với bundle (DB down); health/feedback chạy qua UDS; schema đầy đủ |
| C3 | 3 | `/` và `/search` live qua nginx, `PUBLIC_USE_MOCK=false`, có ETag/304 |
| C4 | 4 | Export bundle từ DB, rollback được, admin 401/403/503 đúng |
| C5 | 5 | Trang che 302/403, `/img/` trả ảnh/default, bundle reload không restart |
| C6 | 6 | Release image `lazycat-monoserver`, smoke test đầy đủ |

## Việc đầu tiên

Đợt 1A đã xong (`cf761ef`, đang review). Tiếp theo: [Đợt 1B](dot-1b-component-model.md), task **1B.0 → 1B.3** (rename Handler + path động + AppState extensions + input introspection), rồi 1B.4–1B.7. Song song: **1E.1** (`npm ci`) và **1E.2** (`core::bundle`) nếu chưa làm.
