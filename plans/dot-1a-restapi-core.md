# Đợt 1A — Restapi core contract (DONE, on review)

> Trạng thái: **DONE** (implemented + verified), đang **review**.
> Commit: `cf761ef`. Verify: `cargo test -p library-typetag -p library-restapi`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` (clean).
> Ghi chú: dùng `serde_urlencoded`; names `parse_data/parse_query`, `decode_data/decode_query`.

**Mục tiêu:** chốt hợp đồng HTTP tối thiểu trước khi thêm component/assembly:
lỗi có header, input decode đúng theo method, `check()` bắt buộc, `serve` nhận
state từ caller.

**Phụ thuộc:** không.
**Ước lượng:** 2–3 ngày.
**Docs:** `docs/03-library-restapi.md §3.3–3.9`, `§8`.

## Thứ tự

```text
1A.1 ApiError constructors
1A.2 ApiError headers
1A.3 test status/header
1A.4 ParseError + query decode
1A.5 check() bắt buộc
1A.6 serve(path, state, configures)
1A.7 baseline test + clippy
```

---

## 1A.0 — Baseline

**Bước**

1. `cd pkgs/backend && cargo test -p library-restapi` → ghi số test xanh (21).
2. `cargo clippy -p library-restapi --all-targets -- -D warnings` → ghi cảnh
   báo hiện có.
3. Nhánh `plan/1a-restapi-core`.

**Done:** baseline trong PR description.

---

## 1A.1 — `ApiError` thêm 401/429/503

**File:** `pkgs/backend/crates/libraries/restapi/src/error.rs`

**Bước**

1. Thêm:
   ```rust
   pub fn unauthorized(message: impl Into<String>) -> Self;
   pub fn too_many_requests(message: impl Into<String>) -> Self;
   pub fn service_unavailable(message: impl Into<String>) -> Self;
   ```
2. Giữ `new(status, message)` để không phá call site.
3. Unit test status + body `{ "error": ... }`.

**Done/Verify:** `cargo test -p library-restapi error`.

---

## 1A.2 — Headers trên `ApiError`

**File:** `error.rs`

**Bước**

1. Struct:
   ```rust
   pub struct ApiError {
       pub status: StatusCode,
       pub message: String,
       pub headers: Vec<(HeaderName, HeaderValue)>,
   }
   ```
2. `new()` khởi tạo `headers: Vec::new()`; constructor cũ không đổi.
3. Thêm:
   - `with_header(name, value) -> Self`
   - `retry_after(seconds: u64) -> Self` (dùng `header::RETRY_AFTER`; parse lỗi
     thì bỏ qua, không panic)
4. `error_response()` append từng header trước `.json(...)`.

**Done/Verify:** test route trả 503 có `Retry-After: 30` + content-type JSON.

---

## 1A.3 — Test matrix lỗi

**File:** `pkgs/backend/crates/libraries/restapi/tests/routing.rs`

**Bước**

1. Thêm route test trả lỗi theo từng status: 400, 401, 403, 404, 422, 429, 500,
   503.
2. 422 kiểm tra message `field: message`.
3. 503 kiểm tra header.
4. 401/429 kiểm tra header tuỳ chọn (`WWW-Authenticate`, `Retry-After`).

**Done/Verify:** `cargo test -p library-restapi`.

---

## 1A.4 — Query decode theo method

**Mục tiêu:** `GET`/`HEAD` đọc query string; `POST`/`PUT`/`PATCH` đọc JSON body.

**File**

- `pkgs/backend/crates/libraries/typetag/Cargo.toml`
- `pkgs/backend/crates/libraries/typetag/src/lib.rs`
- `pkgs/backend/crates/macros/typetag/src/lib.rs`
- `pkgs/backend/crates/libraries/restapi/src/module.rs`
- `pkgs/backend/crates/libraries/restapi/src/input.rs`

**Bước**

1. `ParseError` thêm `SerdeQuery(serde_urlencoded::de::Error)`; cập nhật
   `Display`, `source()`, `From`.
2. Registry entry:
   ```rust
   pub struct Entry {
       pub name: &'static str,
       pub decode_json: fn(&[u8]) -> Result<Box<T>, serde_json::Error>,
       pub decode_query: fn(&[u8]) -> Result<Box<T>, serde_urlencoded::de::Error>,
   }
   ```
3. `define_registry!` sinh thêm `parse_query(name, bytes)`; giữ `parse` = JSON.
4. Macro `#[register]` sinh cả hai decoder, một entry.
5. Handler `Module::configure` nhận `HttpRequest + web::Bytes + web::Data<AppState>`:
   - `GET|HEAD` → `parse_query(name, req.query_string().as_bytes())`.
   - còn lại → `parse(name, &body)`.
   - Giữ thứ tự parse → check → branches.
6. Test: GET query hợp lệ; thiếu field → 400; POST JSON như cũ; GET có body
   JSON không bị ảnh hưởng.

**Lưu ý:** `serde_urlencoded` không hỗ trợ nested/array. Input GET dùng scalar;
`ids=1,2,3` khai báo `String` rồi split trong controller.

**Done/Verify:** `cargo test -p library-restapi -p library-typetag`.

---

## 1A.5 — `check()` bắt buộc

**File:** `pkgs/backend/crates/libraries/restapi/src/input.rs` + mọi impl.

**Bước**

1. Xoá default `Ok(())`:
   ```rust
   fn check(&self) -> Result<(), Vec<FieldError>>;
   ```
2. Sửa `tests/registry.rs::CreateOrder` (đang thiếu) → thêm `Ok(())`.
3. Thêm test registry: input invalid fixture trả `Err`.
4. `grep -rn "impl Input" pkgs/backend/crates` để chắc không sót.

**Done/Verify:** `cargo test -p library-restapi`.

---

## 1A.6 — `serve(path, state, configures)`

**File:** `serve.rs` + call site.

**Bước**

1. Đổi chữ ký:
   ```rust
   pub async fn serve(path: String, state: AppState, configures: Vec<Configure>)
       -> Result<(), Error>
   ```
2. Bỏ `AppState::new().await?`; dùng `state` (`AppState` đã `Clone`).
3. Giữ `#[actix_web::main]`, xoá socket cũ, `/healthz`, prometheus.
4. Cập nhật call site (hiện chưa có binary; test/bench nếu có).
5. Test `AppState::stateless().database(1)` panic bằng `#[should_panic]`.

> Không thêm `try_database` (docs/03 §7). DB-down admin xử lý ở admin scope
> (Đợt 2).

**Done/Verify:** `cargo test -p library-restapi`; `cargo build -p library-restapi`.

---

## 1A.7 — Baseline xanh + clippy sạch

**Bước**

1. `cargo test --workspace` (chỉ các crate hiện có).
2. `cargo clippy --workspace --all-targets -- -D warnings`.
3. Nếu clippy báo lỗi cũ ngoài phạm vi, ghi vào `plans/README.md` mục “nợ kỹ
   thuật”, không sửa tràn lan.

**Done:** 1A xong, không đổi hành vi ngoài phạm vi.

## Checkpoint 1A

| Kiểm tra | Lệnh | Kỳ vọng |
|---|---|---|
| Test | `cargo test -p library-restapi -p library-typetag` | xanh |
| GET query | test `routing.rs` | pass |
| 503 header | test | `Retry-After` |
| check bắt buộc | `grep` + compile | không impl thiếu |
| serve state | `cargo build` | không tự tạo state |

## Rủi ro

| Rủi ro | Chặn |
|---|---|
| `ApiError` thêm field phá struct literal | Trong repo chỉ dùng constructor |
| `serde_urlencoded` lỗi với nested | Dùng scalar + split |
| Bỏ default `check()` làm vỡ impl | Cố ý; compiler chỉ từng chỗ |
| `serve` đổi chữ ký phá test | Chưa có binary; sửa call site ngay trong PR |
