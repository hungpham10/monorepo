# Đợt 1 — Restapi-first (1A → 1E)

Đợt 1 cũ được tách nhỏ để **hoàn thiện và tối ưu `library-restapi` trước**, rồi
mới làm bundle/frontend/SQL. Mục tiêu là biến `restapi` thành bộ lắp ghép
component + module bằng YAML, để các hệ thống sau này chỉ việc “cắm” vào.

**Thiết kế nền:** [restapi-component-model.md](restapi-component-model.md)

## Các đợt con

| Đợt | File | Nội dung | Phụ thuộc | Ước lượng |
|---|---|---|---|---|
| 1A | [dot-1a-restapi-core.md](dot-1a-restapi-core.md) | Chốt hợp đồng HTTP: `ApiError` headers, query theo method, `check()` bắt buộc, `serve(state)` | — | 2–3 ngày | **DONE / on review** (`cf761ef`) |
| 1B | [dot-1b-component-model.md](dot-1b-component-model.md) | `RouteSpec`/`ComponentSpec`, registry controller/gate/component, macro-restapi, `AppState` extensions | 1A | 3–4 ngày |
| 1C | [dot-1c-yaml-assembly.md](dot-1c-yaml-assembly.md) | Parse/validate YAML, ghép module, multi-system/instance, CLI `validate` | 1B | 3–4 ngày |
| 1D | [dot-1d-restapi-hardening.md](dot-1d-restapi-hardening.md) | Hệ thống mẫu chạy bằng YAML, dọn known gaps, benchmark, freeze contract | 1C | 2–3 ngày |
| 1E | [dot-1e-bundle-va-sql.md](dot-1e-bundle-va-sql.md) | `core::bundle` (X1.1), loader FE (X1.2), F1, D1 SQL — chạy song song 1B–1D | — | 4–5 ngày |

Tổng Đợt 1: **~1.5–2 tuần** nếu 1E làm song song.

## Vì sao tách như vậy

- **1A** là correctness tối thiểu; mọi thứ sau dựa vào nó. Làm sớm để test cũ
  xanh và API ổn định.
- **1B** chốt **component contract**: controller/gate/component có tên, không
  phụ thuộc YAML. Đây là điểm các team có thể bắt đầu viết component song song.
- **1C** chỉ là lớp dữ liệu (YAML → `Vec<Module>`), không đụng request path.
  Có thể làm song song với component teams sau khi 1B freeze.
- **1D** dùng chính YAML để lắp một hệ thống mẫu; nếu không lắp được thì thiết
  kế sai — đây là bài test của cả 1B + 1C.
- **1E** độc lập (bundle/SQL/FE), không chờ restapi; chạy song song để không
  lãng phí thời gian.

## Điểm chốt hợp đồng (contract freeze)

Sau **1B**, phải có:

- `RouteSpec`, `ComponentSpec`, `AssemblyContext`, `AssemblyError` public.
- `#[controller]`, `#[gate]`, `#[component]` dùng được từ crate khác.
- `AppState::insert`/`extension` có test.
- `docs/03` cập nhật: `macro-restapi` không còn stub; mô tả component model.

Sau **1C**, phải có:

- `Assembly::from_file/validate/instantiate/configure`.
- `examples/validate-assembly.rs` (hoặc CLI) chạy được trên fixture.
- 6 lỗi validate: unknown input/controller/gate/component, duplicate route,
  path sai.
- `docs/07-restapi-assembly.md` (hoặc §10 của `docs/03`) chứa schema YAML.

Sau **1D**:

- `config/assembly.yaml` + `config/assembly.dev.yaml` lắp được ít nhất 2 system
  (global + petverse) và build ra route thật.
- `cargo test -p library-restapi` xanh, gồm test assembly.
- Không còn dependency khai báo mà không dùng; `BENCHMARKS.md` khớp divan.

## Quan hệ với Plan v7

```text
1A/1B/1C/1D  →  restapi đủ để lắp mọi module
1E           →  bundle + loader FE + SQL
Đợt 2        →  dùng YAML để mount tenant module (A3.1), schema đầy đủ
Đợt 3        →  component catalog/GraphQL/REST cắm vào YAML
Đợt 4        →  component admin/exporter cắm vào YAML
Đợt 5        →  edge đọc bundle (không phụ thuộc YAML)
Đợt 6        →  release
```

Ví dụ đích của Đợt 2:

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

Làm **1A.1 → 1A.3** trước (nhỏ, mở khoá test), sau đó 1A.4 → 1A.6. Song song:
**1E.1** (`npm ci`) và **1E.2** (`core::bundle`).
