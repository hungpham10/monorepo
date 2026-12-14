# Kế hoạch triển khai — Lazy Cat Petverse (Plan v7)

Thư mục này chia việc triển khai Plan v7 thành 6 đợt. Riêng **Đợt 1 được tách
nhỏ thành 1A–1E** để hoàn thiện và tối ưu `library-restapi` (component + lắp ghép
bằng YAML) trước. Mỗi file là một kế hoạch step-by-step, bám theo trạng thái repo
hiện tại và các tài liệu trong `docs/`.

> **Trạng thái cập nhật (2026-12-11):**
> - 1A: **DONE** (`cf761ef`).
> - 1B: **DONE** (`ea05023`). Contract thực tế là `Handler` trait + `#[handler(name=...)]`
>   + registry inventory, `Gate::Named/resolve_names`, `Route/Branch/Module` là data model
>   serde (`input: String`, `handler: HandlerRef::{Name, Direct}`).
> - 1C: **DONE** (1C.0 `d23ee42` + 1C.1–1C.8 `c3e2190` `src/assembly/`:
>   `Assembly::from_file/validate/instantiate/instantiate_static/configure/describe`,
>   CLI `examples/assembly.rs`, fixtures `tests/fixtures/assembly/`, `docs/07`).
> - 1D: **UNBLOCKED** (chờ làm: hệ thống mẫu bằng YAML + dọn gaps + freeze).
> - 1E: D1 SQL **DONE**; 1E.2 **DONE** (`bundle` + `catalog` models, tách khỏi tên
>   `core`/`petverse_core` cũ — xem `docs/02 §2` naming rule); 1E.3–1E.6 **DONE**
>   (`bundle.json` + loader TS, bỏ `tenants.toml`/`toml`, fix drift `:3000`/
>   `/v1/products/`/double-`/v1`; image dùng `BUNDLE_FILE=/var/lib/lazycat/bundle.json`).
> - Đợt 4 Track A: **DONE** (`c96986e`: `tenant`/`auth`/`token`/`admin` + `crypto`,
>   S1–S6 wiring, `cargo test` + clippy xanh). Lưu ý tên package thực tế là
>   `crypto/tenant/token/auth/admin` (không phải `petverse-*` như plan ghi).
> - **Ưu tiên tiếp theo (2026-12-14):** Đợt 3/3c đã xong ⇒ còn lại: 1D (hệ thống mẫu
>   bằng YAML + dọn gaps + benchmark + freeze contract), Đợt 4 Track B
>   (exporter/warm start/secrets), RG3/RG4 (dot-3b), rồi Đợt 5 → Đợt 6. Mục
>   deferred: M1.5b/DB5 search, FE-P2 product detail, M2.2 304.
> - **Đợt 3b (Render GraphQL):** RG0–RG2 + phần còn lại của Đợt 3 (M1.2–M1.4/M1.5a/M1.6/M1.7/M2) đã code xong 2026-12-13 (workspace test/clippy sạch, FE 135 test, smoke-dot3 ALL OK). Còn deferred: RG3/RG4, M1.5b search, FE-P2 product detail, M2.2 304 — xem `dot-3`/`dot-3b`.
> - **Đợt 3c (API versioning + DB-truth ingest):** DONE 2026-12-13 — toàn bộ API sang `/api/<scope>/<version>/<feature>` (GraphQL gồm vào), DB là nguồn sự thật qua chunked ingest API (`SHEET_SOURCE=db`), đảo D1 trong `docs/09 §7.1`. Verify: workspace test/clippy sạch, FE 137 test + build OK, `smoke-dot3` + `smoke-ingest` ALL OK (PG thật qua docker). Còn treo: DB5 search index (M1.5b), xoá alias nginx graphql sau 1 release, push `main` (chưa có remote) — xem `dot-3c`.
> - **Refactor cấu trúc (2026-12-14, `e7e139f`):** `features/api` → `crates/cmds`
>   (bin `backend`, clap: `server --sock` / `token encrypt|decrypt`),
>   `features/graphql` → `features/storefront`, envelope
>   `GraphqlRequest`/`GraphqlOutput` → `libraries/restapi`. Các plan DONE giữ
>   đường dẫn lịch sử (có banner); plan PENDING dùng path mới (`crates/cmds/src/...`,
>   `-p cmds`, `-p storefront`). URL `/api/<slug>/v1/graphql` và headers không đổi.
> - **Quy ước socket (2026-12-12):** public backend socket đổi tên
>   `lazycat.sock` → `backend.sock` (`/var/run/backend.sock` trong container,
>   `PUBLIC_SOCK` cho dev). Admin socket giữ nguyên `lazycat-admin.sock`.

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
| 1A | [dot-1a-restapi-core.md](dot-1a-restapi-core.md) | Hợp đồng HTTP: `ApiError` headers, query theo method, `check()` bắt buộc, `serve(state)` | — | 2–3 ngày | **DONE** (`cf761ef`) |
| 1B | [dot-1b-component-model.md](dot-1b-component-model.md) | `Handler` trait + `HandlerEntry` registry, `Gate::Named`, `Route/Module` serde, macro-restapi, `AppState` extensions | 1A | 3–4 ngày | **DONE** (`ea05023`) |
| 1C | [dot-1c-yaml-assembly.md](dot-1c-yaml-assembly.md) | Parse/validate YAML, ghép module, multi-system/instance, CLI `validate` | 1B | 3–4 ngày | **DONE** (`src/assembly/`, CLI, fixtures, `docs/07`) |
| 1D | [dot-1d-restapi-hardening.md](dot-1d-restapi-hardening.md) | Hệ thống mẫu bằng YAML, dọn known gaps, benchmark, freeze | 1C.1+ | 2–3 ngày | **UNBLOCKED** (next) |
| 1E | [dot-1e-bundle-va-sql.md](dot-1e-bundle-va-sql.md) | `bundle` (X1.1), loader FE (X1.2), F1, D1 SQL | — | 4–5 ngày | **D1 + 1E.2 + 1E.3–1E.6 DONE** |
| 2 | [dot-2-giao-dien-va-schema.md](dot-2-giao-dien-va-schema.md) | Listener/health/feedback (A2, A3), schema đầy đủ (D2), frontend theo bundle (F2, F3) | Đợt 1 (1A–1E) | 1.5–2 tuần | **DONE** (`e763050` backend + frontend cùng đợt; F2.2 polish sâu để Đợt 6) |
| 3 | [dot-3-mvp-live.md](dot-3-mvp-live.md) | Sheet → Snapshot (M1), GraphQL data + REST read-only, live qua nginx, cache/ETag/rate limit (M2), frontend parity Figma (M1.8) | Đợt 1, 2 | 2–2.5 tuần | **mostly done (2026-12-13)**: M1.1–M1.4, M1.5a, M1.6 (smoke backend), M1.7, M2.1/M2.3 done; M1.3 DB warm-start DONE ở 3c; **còn:** M1.5b search (thiếu crate/route/Snapshot.index), P2 detail (thiếu `ingredients/highlights/warnings` + `/v1/product`), M2.2 304 + verify nginx/429, P3 deferred |
| 3b | [dot-3b-render-graphql.md](dot-3b-render-graphql.md) | Render GraphQL (RG0–RG4): `ui` doc + validate, crate `graphql` render surface, FE registry/renderer (+ bundle-only dev mode khi chưa có backend), public build-machine auth (`abt_`), publish/rollback | Đợt 3 (RG0–RG2); Đợt 4/5 (RG3/RG4) | ~1 tuần (song song 3/4/5) | **RG0–RG2 done (2026-12-13)**; RG3/RG4 deferred (chờ Đợt 5/4) |
| 3c | [dot-3c-api-versioning-db-ingest.md](dot-3c-api-versioning-db-ingest.md) | API versioning `/api/<scope>/<version>/<feature>` toàn bộ bề mặt (GraphQL gồm vào) + DB làm nguồn sự thật: chunked ingest API, `CatalogStore`, `SHEET_SOURCE=db`, warm-start DB-first | Đợt 3 | ~1 tuần | **DONE (2026-12-13)**: APIV1/APIV2/DB1–DB4 xong + verify (workspace test/clippy, FE 137, smoke-dot3 + smoke-ingest trên PG thật); DB5 search index deferred (M1.5b) |
| 4 | [dot-4-admin-va-exporter.md](dot-4-admin-va-exporter.md) | `tenant`/`auth`/`crypto`/`token`, admin socket (D3–D6), exporter + warm start + secrets (X1.3, X1.4, X1.6) | Đợt 1, 2, 3 | 2–3 tuần | **Track A DONE** (`c96986e`); Track B pending |
| 5 | [dot-5-edge.md](dot-5-edge.md) | Internal OIDC endpoint (E1), Lua (E2), reload (X1.5), protected prefixes (S2), sitemap (S1), `/img/` (S3) | Đợt 1, 4 | 1.5–2 tuần | **pending** |
| 6 | [dot-6-mo-rong-va-release.md](dot-6-mo-rong-va-release.md) | Trang còn lại (M3), sitemap/robots/www, image, release (M4) | Đợt 2, 3, 5 | 1.5–2 tuần | **pending** |

Tổng: **~6–8 tuần** cho 1 dev nếu làm tuần tự; ít hơn nếu song song backend /
frontend đúng như ghi trong từng đợt. Riêng Đợt 1 (1A–1E) ~1.5–2 tuần nếu 1E chạy
song song.

## Sơ đồ phụ thuộc

```text
Đợt 1A → 1B → 1C.1+ → 1D        (restapi: component + YAML assembly)
   │      │
   │      └── 1E (bundle + FE loader + SQL, song song 1A–1D)
   ▼
Đợt 2 (A2/A3, D2, F2/F3)
   │
   ├──▶ Đợt 3 (M1, M2)
   │        │
   │        ├──▶ Đợt 3b (RG0–RG4: render GraphQL)   ── RG0–RG2 chỉ cần Đợt 3; ──┐
   │        │        │                                                                  │
   │        │        └─ RG3 cần Đợt 5 (E2), RG4 cần Đợt 4 Track B ───────────────────┤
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
- ~~Đợt 4 Track A chạy song song với 1C.1+~~ — **cả hai đã xong** (`c96986e`, `c3e2190`);
  Track B của Đợt 4 vẫn chờ Đợt 2/3 (1C + 1E.2 đã có).
- Đợt 3 và Đợt 4 có thể chồng lấn: exporter (X1.3) chỉ cần D2 + `bundle`,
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
  phải build standalone. **Ngoại lệ đã chốt:** slice admin/auth/token/tenant được
  thêm crypto deps tối thiểu (`aes-gcm`, `rand`/`getrandom`, `base64`, `sha2`)
  và `jsonwebtoken` (verify/JWKS ở S5).
- **Không đưa secret vào bundle dạng plaintext** (X1.6); không log
  `Authorization`, body token, `abt_*`.
- **Fail closed:** host lạ → `404`; bundle thiếu/hỏng → `503` + `Retry-After`;
  thiếu role → `403`; thiếu OIDC config → `503`.
- **Một nguồn schema:** bundle Rust (`bundle`/`catalog`) và TS (`sites/bundle.ts`) phải
  khớp `docs/06`; test round-trip bằng cùng một file fixture.
- **Schema nguồn:** `sql/postgres/*.sql` + `sql/mysql/*.sql` (không tạo schema
  thứ hai trong feature crate).

## Trạng thái repo (baseline)

| Mảng | Đang có | Thiếu / lệch |
|---|---|---|
| `library-restapi` | `Handler`/`FnHandler`/`handler_fn`, `HandlerEntry` registry, `Gate::Named/resolve_names`, `Route/Branch/Module` serde, `ComponentEntry`, `input_names/input_contains/input_name`, `serve(path,state,configures)`, `AppState` extensions, **`Assembly` YAML loader** (`from_file/validate/instantiate/instantiate_static/configure/describe`), CLI example, 9 fixtures | Hệ thống mẫu bằng YAML (1D.1), benchmark/freeze (1D) |
| `macro-restapi` | `#[handler(name=...)]` (struct/fn), `#[gate]`, `#[component]` | Không còn là stub |
| Backend crates | `restapi`, `typetag`, `resolver`, `secret`, macros (`typetag`, `restapi`), **`crypto`, `tenant`, `auth`, `token`, `admin`** (Track A, `c96986e`), **`bundle`, `catalog`** (1E.2), `data`, `feedback`, `storefront` (read model), `cmds` (bin `backend`) | `search` (M1.5b/DB5) |
| Frontend | 61 file, pages/components/stores/mocks, `package-lock.json`, bundle loader (`BUNDLE_FILE`, 1E.3–1E.6) | `www` redirect (edge, Đợt 5), F2/F3 (Đợt 2) |
| SQL | `00/03/04/99` + seed; `DOUBLE PRECISION`; `sys_token_map.tenant_id NOT NULL`; `sys_host_slug/sys_role/sys_role_map/sys_key_version` (trong `03`); `sys_user.token_id` nullable | D2 schema đầy đủ (Đợt 2) |
| nginx | Lua OIDC đầy đủ | `/img/`, rule engine, reload bundle, internal metrics |
| Docs | 01–07 + architecture theo v7; `docs/07` assembly mới | `docs/03` còn vài mô tả API cũ lệch code (vd `GateRegistry`, chữ ký `try_configure`) — rà ở 1D |

## Mốc kiểm soát (checkpoint)

| Mốc | Sau đợt | Điều kiện |
|---|---|---|
| C1 | 1 | `cargo test -p library-restapi` xanh (**assembly xong**; system mẫu chờ 1D); `Assembly::validate` bắt lỗi registry/shape/path/placeholder/duplicate; `npm test` xanh với bundle (**chờ 1E.3**); SQL PG bootstrap sạch (D1 xong) |
| C2 | 2 | Boot `backend` chỉ với bundle (DB down); health/feedback chạy qua UDS; schema đầy đủ |
| C3 | 3 | `/` và `/search` live qua nginx, `PUBLIC_USE_MOCK=false`, có ETag/304 |
| C4 | 4 | Export bundle từ DB, rollback được, admin 401/403/503 đúng |
| C5 | 5 | Trang che 302/403, `/img/` trả ảnh/default, bundle reload không restart |
| C6 | 6 | Release image `lazycat-monoserver`, smoke test đầy đủ |

## Việc đầu tiên

1C, 1E, Đợt 2, Đợt 3/3c và Track A đã xong. Còn lại (2026-12-14):

- **1D:** hệ thống mẫu bằng YAML + dọn known gaps + benchmark + freeze contract.
- **Đợt 4 Track B:** exporter + warm start + secrets (X1.3, X1.4, X1.6).
- **3b RG3/RG4:** build-machine auth (`abt_`) + publish/rollback (chờ Đợt 5/4).
- **Deferred:** M1.5b/DB5 search, FE-P2 product detail, M2.2 304; rồi Đợt 5 → Đợt 6.