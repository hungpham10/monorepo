# Đợt 1 — Restapi-first (1A → 1E)

Đợt 1 được tách nhỏ để **hoàn thiện và tối ưu `library-restapi` trước**, rồi
mới làm bundle/frontend/SQL. Mục tiêu là biến `restapi` thành bộ lắp ghép
component + module bằng YAML, để các hệ thống sau này chỉ việc “cắm” vào.

**Thiết kế nền:** [restapi-component-model.md](restapi-component-model.md)

## Các đợt con

| Đợt | File | Nội dung | Phụ thuộc | Ước lượng | Trạng thái |
|---|---|---|---|---|---|
| 1A | [dot-1a-restapi-core.md](dot-1a-restapi-core.md) | Chốt hợp đồng HTTP: `ApiError` headers, query theo method, `check()` bắt buộc, `serve(state)` | — | 2–3 ngày | **DONE** (`cf761ef`) |
| 1B | [dot-1b-component-model.md](dot-1b-component-model.md) | `Handler` trait + `HandlerEntry` registry, `Gate::Named`, `Route/Module` serde, macro-restapi, `AppState` extensions | 1A | 3–4 ngày | **DONE** (`ea05023`) |
| 1C | [dot-1c-yaml-assembly.md](dot-1c-yaml-assembly.md) | Parse/validate YAML, ghép module, multi-system/instance, CLI `validate` | 1B | 3–4 ngày | **DONE** (1C.0 `d23ee42` + 1C.1–1C.8 `c3e2190`) |
| 1D | [dot-1d-restapi-hardening.md](dot-1d-restapi-hardening.md) | Hệ thống mẫu chạy bằng YAML, dọn known gaps, benchmark, freeze contract | 1C.1+ | 2–3 ngày | **UNBLOCKED** (next) |
| 1E | [dot-1e-bundle-va-sql.md](dot-1e-bundle-va-sql.md) | `bundle` (X1.1), loader FE (X1.2), F1, D1 SQL — chạy song song 1A–1D | — | 4–5 ngày | **D1 + 1E.2 + 1E.3–1E.6 DONE** |

Tổng Đợt 1: **~1.5–2 tuần** nếu 1E làm song song.

## Vì sao tách như vậy

- **1A** là correctness tối thiểu; mọi thứ sau dựa vào nó. Làm sớm để test cũ
  xanh và API ổn định.
- **1B** chốt **component contract**: `Handler`/`Gate`/`Component` có tên, không
  phụ thuộc YAML. Đây là điểm các team có thể bắt đầu viết component song song.
- **1C** chỉ là lớp dữ liệu (YAML → `Vec<Module>`), không đụng request path.
  Có thể làm song song với component teams sau khi 1B freeze.
- **1D** dùng chính YAML để lắp một hệ thống mẫu; nếu không lắp được thì thiết
  kế sai — đây là bài test của cả 1B + 1C.
- **1E** độc lập (bundle/SQL/FE), không chờ restapi; chạy song song để không
  lãng phí thời gian.
- **Ưu tiên hiện tại:** Track A (slice `admin/auth/token/tenant`, xem
  `dot-4-admin-va-exporter.md`) đã **DONE** (`c96986e`); Track B chờ Đợt 2/3
  (1C + 1E.2 đã có).

## Điểm chốt hợp đồng (contract freeze)

### Sau **1B** (đã xong — commit `ea05023`):

- `Handler` trait + `FnHandler`/`handler_fn`; `HandlerEntry` factory registry (`inventory`).
- `Gate` enum có `Named(String)` + custom `Deserialize` + `resolve_names()`.
- `Route`/`Branch`/`Module` là data model serde: `input: String`, `method` custom deserialize,
  `handler: HandlerRef::{Name(String), Direct(Arc<dyn Handler>)}`, `branches: Vec<Branch>`.
- `Component` là `{name, routes: Vec<Route>}` + `ComponentEntry` build `Result<Component, AssemblyError>`.
- Registry introspection: `handler()/handler_names()`, `gate()/gate_names()`,
  `component()/component_names()`, `input_names()/input_contains()/input_name()`.
- `#[handler(name=...)]`, `#[gate]`, `#[component]` macro hoạt động từ crate khác.
- `AppState::insert`/`extension` có test.
- `docs/03` **cần cập nhật**: `macro-restapi` không còn stub; mô tả component model thực tế.

### Sau **1C.0** (đã xong — commit `d23ee42`):

- Model refactor hoàn tất (`Handler` trait, `Gate::Named`, serde data model).
- `Module::try_configure()` resolve `input_name` + `handler()` + `gate.resolve_names()` lúc build.
- **Chưa có:** `Assembly::from_file/validate/instantiate/configure`, CLI, fixtures, docs.

### Sau **1C.1–1C.8** (đã xong — commit `c3e2190`):

- `Assembly::from_file/validate/instantiate/configure`.
- `examples/validate-assembly.rs` (hoặc CLI) chạy được trên fixture.
- 6 lỗi validate: unknown input/handler/gate/component, duplicate route, path sai.
- `docs/07-restapi-assembly.md` (hoặc §10 của `docs/03`) chứa schema YAML.

### Sau **1D** (UNBLOCKED — chưa làm):

- `config/assembly.yaml` + `config/assembly.dev.yaml` lắp được ít nhất 2 system
  (global + petverse) và build ra route thật.
- `cargo test -p library-restapi` xanh, gồm test assembly.
- Không còn dependency khai báo mà không dùng; `BENCHMARKS.md` khớp divan.

## Quan hệ với Plan v7

```text
1A/1B/1C.0  →  restapi model ready
1C.1+       →  Assembly/YAML loader (blocker 1D)
1D          →  restapi đủ để lắp mọi module
1E          →  bundle + loader FE + SQL
Đợt 2        →  dùng YAML để mount tenant module (A3.1), schema đầy đủ
Đợt 3        →  component catalog/GraphQL/REST cắm vào YAML
Đợt 4        →  component admin/exporter cắm vào YAML
Đợt 5        →  edge đọc bundle (không phụ thuộc YAML)
Đợt 6        →  release
```

Ví dụ đích của Đợt 2 (sau khi 1C.1+ xong):

```yaml
systems:
  petverse:
    prefix: /api/${slug}
    params: { slug: petverse }
    modules:
      - component: petverse.public     # health, search, products...
```

`api` đọc bundle → với mỗi tenant gọi `assembly.instantiate("petverse",
json!({"slug": slug}), &state)` → `Vec<Module>` → `serve`. Không còn hàm
`petverse_module()` viết tay cho từng route.

## Bắt đầu

- **Nhánh A (restapi):** 1C đã xong; làm tiếp **1D** (`config/assembly.yaml` hệ
  thống mẫu + dọn known gaps + benchmark + freeze contract).
- **Nhánh B (ưu tiên admin/auth/token/tenant):** xem
  [dot-4-admin-va-exporter.md](dot-4-admin-va-exporter.md) **Track A**:
  S1 SQL baseline (D1.2 + RBAC/host_slug/key_version + platform seed +
  `sys_user.token_id` nullable) → S2 crypto → S3 tenant → S4 token → S5 auth.
  Không phụ thuộc 1C.1+.