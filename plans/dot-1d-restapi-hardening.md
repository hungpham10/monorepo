# Đợt 1D — Restapi hardening & system mẫu

**Mục tiêu:** dùng chính cơ chế component + YAML của 1B/1C để lắp một hệ thống mẫu
chạy thật; dọn các “known gaps” còn lại trong `library-restapi`; chốt benchmark và
đóng băng hợp đồng để các đợt sau (2–6) chỉ cắm component vào.

**Phụ thuộc:** **1C.1–1C.8** (cần `Assembly::from_file/validate/instantiate` thật).
**Ước lượng:** 2–3 ngày (sau khi 1C.1+ xong).
**Docs:** `docs/03-library-restapi.md §8`, `BENCHMARKS.md`, `docs/07-restapi-assembly.md`.

> **Trạng thái:** **UNBLOCKED** — 1C.1–1C.8 đã xong (`src/assembly/`, CLI,
> fixtures, `docs/07`). Bắt đầu được 1D.1.

## Thứ tự

```text
1D.1 Hệ thống mẫu bằng YAML
1D.2 Dọn dependency & macro stub
1D.3 Sửa BENCHMARKS.md khớp divan
1D.4 Doc-test & ví dụ compile
1D.5 Benchmark lại + ghi số
1D.6 Freeze contract + checklist bàn giao
```

---

## 1D.1 — Hệ thống mẫu chạy bằng YAML

**Mục tiêu:** chứng minh “thêm hệ thống = component + YAML”, không sửa `restapi`.

**File**

```text
pkgs/backend/crates/libraries/restapi/examples/sample-system.rs   # mới
pkgs/backend/crates/libraries/restapi/tests/fixtures/assembly/sample-system.yaml
```

**Bước**

1. Viết fixture `sample-system.yaml` (dùng API thực tế: `handler` + `Gate::Named`/registry gate):
   ```yaml
   version: 1
   systems:
     platform:
       prefix: ""
       modules:
         - component: sample.health
     petverse:
       prefix: /api/${slug}
       params: { slug: petverse }
       modules:
         - name: public
           component: sample.public
         - name: admin
           prefix: /admin
           routes:
             - method: GET
               path: /v1/status
               input: StatusInput
               handler: sample.status
             - method: POST
               path: /v1/refresh
               input: RefreshInput
               branches:
                 - gate: sample.is_admin
                   handler: sample.refresh_admin
                 - gate: always
                   handler: sample.refresh_user
   ```
2. `examples/sample-system.rs`:
   - Đăng ký input/handler/gate/component bằng macro (`#[handler]`/`#[gate]`/`#[component]`…).
   - `Assembly::from_file` → `validate()` → `instantiate("petverse", json!({"slug":"petverse"}), &state)`.
   - In danh sách route (`method full_path -> handler`), không bind socket.
3. Test `tests/assembly_sample.rs`:
   - `validate()` OK.
   - `instantiate` ra đúng số module/route; path có `/api/petverse/...`.
   - Gọi thử một handler qua `AppState::stateless()` (không DB) → 200.

**Done/Verify:** `cargo run -p library-restapi --example sample-system` in route;
`cargo test -p library-restapi --test assembly_sample`.

> Nếu bước này phải sửa `restapi` (không chỉ component/YAML) → **thiết kế 1B/1C sai**,
> quay lại sửa 1B/1C trước khi đi tiếp.

---

## 1D.2 — Dọn dependency & macro stub

**File**

```text
pkgs/backend/crates/libraries/restapi/Cargo.toml
pkgs/backend/crates/macros/restapi/Cargo.toml
pkgs/backend/crates/macros/restapi/src/lib.rs
```

**Bước**

1. Bỏ dependency khai báo mà không dùng (kiểm bằng `cargo udeps` nếu có, hoặc grep
   `src/`): hiện `docs/03 §8` nghi `utoipa`, `async-graphql`, `async-trait`,
   `actix-rt`. Giữ lại cái nào thực sự dùng; ghi lý do nếu giữ.
2. `serde_yaml` giờ đã dùng (1C) → giữ.
3. `library-typetag` đang trùng `[dependencies]` + `[dev-dependencies]`: bỏ khỏi
   `[dev-dependencies]` (đã có ở `[dependencies]`).
4. Xoá `add()` + `it_works` trong `macro-restapi` nếu 1B.7 chưa xoá (đã có macro thật).
5. `cargo build --workspace` + `cargo test -p library-restapi`.

**Done/Verify:** `grep -rn "utoipa\|async-graphql\|async-trait" pkgs/backend/crates/libraries/restapi/src` rỗng (nếu bỏ);
`cargo test -p library-restapi`.

---

## 1D.3 — `BENCHMARKS.md` khớp divan

**File:** `pkgs/backend/crates/libraries/restapi/BENCHMARKS.md`

**Bước**

1. Chạy `cargo bench -p library-restapi --bench gate` và `--bench parse`.
2. Thay bảng criterion cũ (`gate/last_branch 1.13µs`) bằng số divan hiện tại.
3. Ghi rõ lệnh chạy + ngày + commit.
4. Nếu 1D.1 thêm route động làm chậm dispatch, ghi lại so sánh trước/sau.

**Done/Verify:** file không còn số criterion; có bảng divan + lệnh.

---

## 1D.4 — Doc-test & ví dụ compile

**File:** `pkgs/backend/crates/libraries/restapi/src/gate.rs` (doc-test `ignore`)

**Bước**

1. Sửa 3 block ```` ```ignore ```` trong `gate.rs`:
   - `Gate::all([...])` (array) → `Gate::all(vec![...])`.
   - Bỏ `ignore` nếu ví dụ compile; nếu cần state thật thì để `no_run` thay vì `ignore`.
2. `cargo test -p library-restapi --doc`.

**Done/Verify:** doc-test xanh hoặc `no_run` có lý do ghi chú.

---

## 1D.5 — Benchmark + ghi số

**Bước**

1. `cargo bench -p library-restapi` đầy đủ.
2. So với baseline 1A.0; nếu regression > 10% ở full request → ghi vào PR, không
   tối ưu sớm.
3. Cập nhật `docs/03 §6` nếu số lệch.

**Done/Verify:** có bảng số mới trong PR; `docs/03 §6` khớp.

---

## 1D.6 — Freeze contract + bàn giao

**Bước**

1. Liệt kê public API đóng băng (đưa vào PR + `docs/07`):
   - `Handler`, `FnHandler`, `handler_fn`, `HandlerRef`, `HandlerEntry`.
   - `Gate`, `Gate::Named`, `resolve_names`, `Test`, `SyncTest`, `GateMemo`.
   - `Route`, `Branch`, `Module`, `Component`, `ComponentEntry`.
   - `Assembly`, `AssemblyContext`, `AssemblyError` (khi 1C.1+ xong).
   - `#[handler(name=...)]`, `#[gate]`, `#[component]`.
   - `AppState::insert/extension`.
   - Registry introspection: `handler()/handler_names()`, `gate()/gate_names()`,
     `component()/component_names()`, `input_names()/input_contains()/input_name()`.
2. Checklist bàn giao cho Đợt 2–6:
   - [ ] Component mới chỉ cần macro + impl, không sửa `restapi`.
   - [ ] Thêm system = thêm block YAML + (tuỳ chọn) component.
   - [ ] `Assembly::validate` bắt 6 lỗi.
   - [ ] `cargo test -p library-restapi` xanh.
   - [ ] `docs/03` + `docs/07` khớp code.
3. Tag commit `1d-restapi-freeze`.

**Done/Verify:** checklist trong PR; tag tồn tại.

## Checkpoint 1D

| Kiểm tra | Lệnh | Kỳ vọng |
|---|---|---|
| System mẫu | `cargo run ... --example sample-system` | in route, exit 0 |
| Test | `cargo test -p library-restapi` | xanh |
| Doc-test | `cargo test -p library-restapi --doc` | xanh |
| Deps | `grep` src | không import thừa |
| Bench | `cargo bench -p library-restapi` | số ghi vào BENCHMARKS.md |
| Freeze | tag `1d-restapi-freeze` | tồn tại |

## Rủi ro

| Rủi ro | Chặn |
|---|---|
| System mẫu buộc sửa `restapi` | Coi là lỗi thiết kế 1B/1C; sửa 1B/1C |
| Bỏ dep làm vỡ build ngầm | `cargo build --workspace` + test |
| Số bench dao động | Chạy 3 lần, lấy median, ghi commit |
| Doc-test tốn thời gian | `no_run` cho ví dụ cần socket |