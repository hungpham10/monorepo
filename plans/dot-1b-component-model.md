# Đợt 1B — Component model & registries

**Mục tiêu:** biến `restapi` từ “route dựng bằng tay” thành **component có tên**:
controller/gate/component đăng ký qua registry + macro, `AppState` có typed
extensions, `Route` nhận path động. Chưa đọc YAML — YAML là Đợt 1C.

**Phụ thuộc:** 1A.
**Ước lượng:** 3–4 ngày.
**Thiết kế:** [restapi-component-model.md](restapi-component-model.md) §1–2–6.

## Thứ tự

```text
1B.1 Route/Module path động
1B.2 AppState extensions
1B.3 Input registry introspection
1B.4 Controller registry
1B.5 Gate registry
1B.6 ComponentSpec/RouteSpec/AssemblyContext
1B.7 macro-restapi thật
1B.8 test + docs + freeze
```

---

## 1B.1 — `Route.path`/`Module.name` nhận `String`

**File:** `pkgs/backend/crates/libraries/restapi/src/module.rs`

**Bước**

1. Đổi:
   ```rust
   pub struct Route { pub path: String, ... }
   pub struct Module { name: String, ... }
   ```
2. `Route::new(path: impl Into<String>, ...)`, `Module::new(name: impl Into<String>)`.
3. `Module::configure`:
   ```rust
   cfg.route(route.path.as_str(), ActixRoute::new()...)
   ```
   Actix copy pattern ngay khi đăng ký; `String` sống đủ lâu.
4. Giữ nguyên `input: &'static str`, `method: Method`, `branches: Vec<Branch>`.
5. Sửa test/bench dùng `"..."` (vẫn compile nhờ `Into<String>`).

**Done/Verify:** `cargo test -p library-restapi`; không còn `path: &'static str`.

---

## 1B.2 — `AppState` typed extensions

**File:** `state.rs`

**Bước**

1. Thêm:
   ```rust
   use std::any::{Any, TypeId};
   use std::collections::HashMap;
   use std::sync::RwLock;

   pub struct AppState {
       secret: Arc<Secret>,
       resolver: Option<Arc<Resolver>>,
       extensions: Arc<RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>>,
   }
   ```
2. API:
   ```rust
   pub fn insert<T: Send + Sync + 'static>(&self, value: Arc<T>) -> Option<Arc<T>>;
   pub fn extension<T: Send + Sync + 'static>(&self) -> Option<Arc<T>>;
   ```
   `insert` trả giá trị cũ nếu có (giống `HashMap::insert`).
3. `new()`/`stateless()` khởi tạo map rỗng.
4. Test:
   - insert/get đúng type.
   - get sai type → `None`.
   - insert cùng type → trả bản cũ; get bản mới.
   - `AppState` clone chia sẻ extension (thêm vào bản clone thấy ở bản gốc).

**Lưu ý:** extension là `Arc<T>`, controller clone ra dùng; không cho mutate
xuyên request trừ khi `T` có interior mutability (ví dụ `TenantRuntime` dùng
`RwLock` bên trong).

**Done/Verify:** `cargo test -p library-restapi state`.

---

## 1B.3 — Input registry introspection

**File:** `pkgs/backend/crates/libraries/typetag/src/lib.rs`,
`pkgs/backend/crates/libraries/restapi/src/input.rs`

**Bước**

1. Trong `define_registry!` sinh thêm:
   ```rust
   pub fn names() -> Vec<&'static str>;
   pub fn contains(name: &str) -> bool;
   ```
   Dùng cùng `OnceLock<HashMap>`; `names()` sắp xếp để test ổn định.
2. Re-export qua `input.rs`.
3. Test: `contains("CreateUser")`, `!contains("Nope")`, `names()` không trùng.
4. Đây là cái assembly dùng để validate `input:` trước khi chạy.

**Done/Verify:** `cargo test -p library-typetag -p library-restapi`.

---

## 1B.4 — Controller registry

**File**

```text
pkgs/backend/crates/libraries/restapi/src/component.rs   # mới
```

**Bước**

1. Entry:
   ```rust
   pub struct ControllerEntry {
       pub name: &'static str,
       pub build: fn() -> Controller,
   }
   inventory::collect!(ControllerEntry);

   pub fn controllers() -> impl Iterator<Item = &'static ControllerEntry>;
   pub fn controller(name: &str) -> Option<Controller>;
   pub fn controller_names() -> Vec<&'static str>;
   ```
   `controller(name)` tìm entry rồi `(build)()`.
2. `Controller` factory không tham số; state/input truyền lúc gọi.
3. Test: đăng ký thủ công 2 controller (không cần macro) → resolve đúng, sai
   tên → `None`.

**Done/Verify:** `cargo test -p library-restapi component`.

---

## 1B.5 — Gate registry

**File:** `component.rs`

**Bước**

1. Entry:
   ```rust
   pub struct GateEntry { pub name: &'static str, pub build: fn() -> Gate }
   inventory::collect!(GateEntry);
   ```
2. API: `gate(name) -> Option<Gate>`, `gate_names()`.
3. Built-in `always` / `never` xử lý trong resolver, không cần entry.
4. Test: gate đăng ký trả đúng truth value; builtin hoạt động.

**Done/Verify:** `cargo test -p library-restapi component`.

---

## 1B.6 — `ComponentSpec` / `RouteSpec` / `AssemblyContext`

**File:** `component.rs`

**Bước**

1. Định nghĩa dữ liệu:
   ```rust
   pub struct ComponentSpec {
       pub name: String,
       pub routes: Vec<RouteSpec>,
   }

   pub struct RouteSpec {
       pub method: Method,
       pub path: String,
       pub input: &'static str,
       pub branches: Vec<BranchSpec>,
   }

   pub struct BranchSpec {
       pub gate: GateSpec,
       pub controller: &'static str,
   }

   pub enum GateSpec {
       Named(String),
       Direct(Gate),
       All(Vec<GateSpec>),
       Any(Vec<GateSpec>),
       Not(Box<GateSpec>),
       Xor(Box<GateSpec>, Box<GateSpec>),
   }
   ```
2. Builder:
   - `ComponentSpec::new(name)`
   - `.route(RouteSpec)`
   - `RouteSpec::get/post/put/patch/delete(path, input, controller)`
   - `RouteSpec::branches(...)`
   - `BranchSpec::new(GateSpec, controller)`
3. `AssemblyContext`:
   ```rust
   pub struct AssemblyContext {
       pub system: String,
       pub instance: Option<String>,
       pub prefix: String,
       pub params: serde_json::Value,
       pub state: AppState,
   }
   ```
4. Component registry:
   ```rust
   pub struct ComponentEntry {
       pub name: &'static str,
       pub build: fn(&AssemblyContext) -> Result<ComponentSpec, AssemblyError>,
   }
   inventory::collect!(ComponentEntry);
   pub fn component(ctx: &AssemblyContext, name: &str) -> Option<Result<ComponentSpec, AssemblyError>>;
   ```
5. `AssemblyError` tối thiểu (đủ field như spec §5) + `Display`.
6. Hàm build route từ `RouteSpec`:
   ```rust
   pub fn build_route(ctx: &AssemblyContext, spec: RouteSpec) -> Result<Route, AssemblyError>;
   ```
   - Resolve controller name → `Controller` (1B.4).
   - Resolve `GateSpec` → `Gate` (1B.5).
   - Giữ path tương đối; 1C sẽ ghép prefix.
7. Test:
   - component builder trả spec; route build resolve controller.
   - gate tree resolve đúng.
   - controller/gate lạ → `AssemblyError` có tên.

**Done/Verify:** `cargo test -p library-restapi component`.

---

## 1B.7 — `macro-restapi` thật

**File**

```text
pkgs/backend/crates/macros/restapi/Cargo.toml
pkgs/backend/crates/macros/restapi/src/lib.rs
pkgs/backend/crates/libraries/restapi/Cargo.toml
pkgs/backend/crates/libraries/restapi/src/lib.rs
```

**Bước**

1. `Cargo.toml` của `macro-restapi`:
   ```toml
   [lib]
   proc-macro = true

   [dependencies]
   proc-macro2 = { workspace = true }
   quote = { workspace = true }
   syn = { workspace = true }
   ```
2. Ba attribute macro:
   - `#[controller(name = "...")]` trên `fn() -> Controller`.
   - `#[gate(name = "...")]` trên `fn() -> Gate`.
   - `#[component(name = "...")]` trên
     `fn(&AssemblyContext) -> Result<ComponentSpec, AssemblyError>`.
3. Mỗi macro:
   - Parse `name = "..."` (bắt buộc), giữ nguyên item.
   - Sinh `inventory::submit!` gọi đúng registry entry.
   - Không hỗ trợ generic; báo lỗi compile rõ.
4. `library-restapi` thêm dependency `macro-restapi` + `inventory`, re-export:
   ```rust
   pub use macro_restapi::{component, controller, gate};
   ```
5. Test trong `tests/component_macro.rs` (integration crate = crate khác, chứng
   minh macro dùng được từ ngoài):
   ```rust
   #[library_restapi::controller(name = "test.echo")]
   fn echo() -> Controller { ... }
   ```
   Resolve `controller("test.echo")` và chạy thử.
6. Xoá `add()`/`it_works` khỏi stub.

**Done/Verify:** `cargo test -p library-restapi --test component_macro`.

---

## 1B.8 — Docs + contract freeze

**Bước**

1. Cập nhật `docs/03-library-restapi.md`:
   - §2: `macro-restapi` không còn stub; mô tả 3 macro.
   - Thêm mục “Component model” (có thể link sang docs/07 ở 1C).
   - §8 known gaps: bỏ “macro-restapi stub”, “unused deps” (nếu 1D dọn).
2. Export đủ type ở `lib.rs`.
3. Ghi “CONTRACT FREEZE 1B” vào PR: liệt kê public API mới.
4. Tag commit `1b-component-freeze` để 1C và component teams bám vào.

**Done/Verify:** một crate test bên ngoài (integration test) dùng được cả 3
macro + `ComponentSpec` mà không cần import nội bộ.

## Checkpoint 1B

| Kiểm tra | Lệnh | Kỳ vọng |
|---|---|---|
| Route động | `cargo test -p library-restapi` | xanh |
| Extensions | test state | insert/get/clone |
| Registry | test component | controller/gate/component resolve |
| Macro | `tests/component_macro.rs` | pass |
| Docs | `grep "stub" docs/03` | không còn mô tả sai |
| Public API | `cargo doc -p library-restapi` | không warning thiếu doc (tuỳ chọn) |

## Rủi ro

| Rủi ro | Chặn |
|---|---|
| `Route.path` đổi String làm vỡ API | `impl Into<String>` giữ call site cũ |
| Macro không thấy registry entry | Dùng `inventory` qua re-export `library_restapi::__private` |
| Component factory cần state | `AssemblyContext` có `AppState` + extensions |
| GateSpec chứa `Gate` không Clone | `Gate` đã `Clone`; `GateSpec` derive Clone |
| Hai registry trùng tên | `names()` + test duplicate; build fail nếu trùng? (1C validate) |
