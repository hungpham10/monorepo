# Restapi Component Model & YAML Assembly (đề xuất)

Tài liệu này chốt cách mở rộng `library-restapi` thành một **bộ lắp ghép hệ
thống** thay vì chỉ là dispatcher. Nó là cơ sở cho các đợt 1A–1D.

## 1. Phân lớp

```text
┌─────────────────────────────────────────────────────────────┐
│ Model        serde structs, không I/O (Product, SearchInput)│
├─────────────────────────────────────────────────────────────┤
│ View         Input / Output — biên serialize của HTTP       │
├─────────────────────────────────────────────────────────────┤
│ Controller   fn(&AppState, Box<dyn Input>) → Output|ApiError│
├─────────────────────────────────────────────────────────────┤
│ Component    nhóm RouteSpec + controller + gate, có tên     │
├─────────────────────────────────────────────────────────────┤
│ System       một nhóm component + prefix + params (YAML)    │
├─────────────────────────────────────────────────────────────┤
│ Assembly     YAML → validate → Vec<Module> → Configure      │
└─────────────────────────────────────────────────────────────┘
```

Quy ước:

- **Model** không biết HTTP, không biết DB. Có thể nằm trong crate `core`.
- **View** chỉ là `Input`/`Output`; không chứa business logic.
- **Controller** là đơn vị logic; nhận `&AppState` + `Box<dyn Input>`, trả
  `Box<dyn Output>` hoặc `ApiError`.
- **Component** là đơn vị lắp ghép: một hoặc nhiều route, mỗi route trỏ tới
  controller/input/gate **theo tên**. Component không tự bind socket.
- **System** là một cách lắp component vào một prefix, có thể nhận `params`
  (ví dụ `slug`) để tạo nhiều instance (multi-tenant).
- **Assembly** là kết quả cuối: danh sách `Module` đã validate, đưa cho `serve`.

Mục tiêu: **thêm một hệ thống = viết component + thêm block YAML**, không sửa
`restapi`, không sửa `serve`, không đụng hệ thống khác.

## 2. Registry (đăng ký theo tên)

Cả 4 loại đều dùng `inventory` giống `Input` hiện tại, để không cần đăng ký thủ
công và tránh linker bỏ code.

| Registry | Entry | Macro | Dùng trong YAML |
|---|---|---|---|
| Input | `InputEntry { name, decode_json, decode_query }` | `#[library_typetag::register]` (đã có) | `input: SearchProducts` |
| Controller | `ControllerEntry { name, build: fn() -> Controller }` | `#[restapi::controller(name = "...")]` | `controller: petverse.search` |
| Gate | `GateEntry { name, build: fn() -> Gate }` | `#[restapi::gate(name = "...")]` | `gate: auth.user` |
| Component | `ComponentEntry { name, build: fn(&AssemblyContext) -> Result<ComponentSpec, AssemblyError> }` | `#[restapi::component(name = "...")]` | `component: petverse.public` |

### 2.1 Controller

```rust
#[restapi::controller(name = "petverse.search")]
fn search() -> Controller {
    Arc::new(|state, input| {
        let input = downcast::<SearchInput>(input.as_ref())?; // owner: controller
        Box::pin(async move { /* đọc snapshot từ state.extensions() */ })
    })
}
```

- Factory không tham số vì `AppState`/input được truyền lúc gọi.
- Controller cần dữ liệu per-tenant (Snapshot) đọc từ `AppState::extensions()`
  (xem §2.5), nên vẫn dùng được cho nhiều tenant.

### 2.2 Gate

```rust
#[restapi::gate(name = "auth.admin")]
fn auth_admin() -> Gate {
    Gate::test(|state, input: &AdminInput| Ok(input.is_admin(state)))
}
```

- Gate factory trả về một `Gate` đã cấu hình.
- Gate có tham số (ví dụ permission name) để sau; MVP chỉ gate không tham số.
- Built-in: `always`, `never`.

### 2.3 Component

```rust
#[restapi::component(name = "petverse.public")]
fn public(ctx: &AssemblyContext) -> Result<ComponentSpec, AssemblyError> {
    Ok(ComponentSpec::new("public")
        .route(RouteSpec::get("/v1/health", "Health", "data.health"))
        .route(RouteSpec::get("/v1/search", "SearchProducts", "petverse.search")))
}
```

- `AssemblyContext` cho component biết system/instance/prefix/params/state.
- Component trả `ComponentSpec` (dữ liệu), **không** bind route vào Actix.
- Component có thể đọc `params` để chọn controller hoặc tạo route động (ví dụ
  `/api/${slug}/...`).

### 2.4 ComponentSpec / RouteSpec

```rust
pub struct ComponentSpec {
    pub name: String,
    pub routes: Vec<RouteSpec>,
}

pub struct RouteSpec {
    pub method: Method,
    pub path: String,                 // tương đối với module prefix
    pub input: &'static str,
    pub branches: Vec<BranchSpec>,    // ≥ 1
}

pub struct BranchSpec {
    pub gate: GateSpec,
    pub controller: &'static str,
}
```

`RouteSpec::get(path, input, controller)` là shorthand cho một branch
`gate = always`.

### 2.5 `AppState` extensions

Để component/controller lấy được runtime per-tenant mà không cần generic hóa
`Controller`:

```rust
impl AppState {
    pub fn insert<T: Send + Sync + 'static>(&self, value: Arc<T>);
    pub fn extension<T: Send + Sync + 'static>(&self) -> Option<Arc<T>>;
}
```

- Lưu `TypeId → Arc<dyn Any + Send + Sync>` trong `RwLock<HashMap<...>>`.
- `AppState` vẫn `Clone` rẻ (map nằm sau `Arc`).
- Petverse insert `Arc<TenantRuntime>` theo slug; controller đọc đúng runtime.
- Không thay đổi chữ ký `Controller`; test hiện tại không ảnh hưởng.

## 3. YAML schema

### 3.1 Ví dụ đầy đủ

```yaml
# config/assembly.yaml
version: 1

systems:
  # Hệ thống global, không có tenant.
  platform:
    prefix: ""
    modules:
      - component: platform.health
      - component: platform.internal

  # Template cho một tenant; instantiate một lần cho mỗi slug.
  petverse:
    prefix: /api/${slug}
    params:
      slug: petverse
    modules:
      - name: public
        component: petverse.public
      - name: admin
        prefix: /admin            # cộng thêm sau prefix của system
        routes:
          - method: GET
            path: /v1/status
            input: TenantStatus
            controller: petverse.status
          - method: POST
            path: /v1/refresh
            input: RefreshInput
            branches:
              - gate: auth.admin
                controller: petverse.refresh_admin
              - gate: always
                controller: petverse.refresh_user
```

### 3.2 Quy tắc

- `version`: bắt buộc, hiện `1`. Không hiểu version → từ chối.
- `systems`: map tên → system.
- `system.prefix`: chuỗi, có thể chứa `${param}` hoặc `${env:NAME}`.
- `system.params`: map string → JSON scalar; dùng cho placeholder.
- `system.modules[]`:
  - `component` **hoặc** `routes` (không cả hai).
  - `name`: tên module (mặc định = tên component).
  - `prefix`: tùy chọn, cộng sau system prefix.
- `route`:
  - `method`: `GET|HEAD|POST|PUT|PATCH|DELETE`.
  - `path`: bắt đầu `/`, không `..`, không query string.
  - `input`: tên đã đăng ký.
  - `controller` (shorthand) **hoặc** `branches` (≥ 1).
- `branch.gate`: tên gate hoặc cây `all`/`any`/`not`/`xor`.
- `branch.controller`: tên đã đăng ký.

### 3.3 Gate trong YAML

```yaml
gate: always

gate:
  all:
    - auth.user
    - not: cache.hit

gate:
  any:
    - auth.admin
    - auth.operator

gate:
  xor: [flag.a, flag.b]
```

Serde dùng `#[serde(untagged)]`:

```rust
enum GateSpec {
    Named(String),
    All { all: Vec<GateSpec> },
    Any { any: Vec<GateSpec> },
    Not { not: Box<GateSpec> },
    Xor { xor: [Box<GateSpec>; 2] },
}
```

### 3.4 Placeholder

- `${slug}`, `${tenant}`… lấy từ `params`.
- `${env:NAME}` lấy từ env runtime.
- Placeholder không resolve được → lỗi assembly (không để chuỗi `${...}` lọt
  vào route path).
- Không hỗ trợ biểu thức/condition trong YAML; logic nằm ở component/gate.

## 4. Assembly lifecycle

```text
startup:
  read YAML
  parse spec
  validate:
    - version
    - system/module/route shape
    - placeholder resolvable
    - input tồn tại trong Input registry
    - controller tồn tại trong Controller registry
    - gate tồn tại trong Gate registry
    - component tồn tại trong Component registry
    - path chuẩn hoá, không trùng (method, full_path) trong một instance
  instantiate:
    - system không có params → build một lần
    - system có params → build một lần cho mỗi instance (tenant)
  return Vec<Module>
serve(path, state, modules.iter().map(Module::configure).collect())
```

- **Không** parse YAML trên request path.
- Build lỗi → process fail fast (config sai không được chạy nửa vời).
- Route table vẫn tĩnh sau startup; thêm instance/tenant = khởi động lại (đúng
  Plan v7).
- `Module::configure` hiện có được tái sử dụng; assembly chỉ là lớp dữ liệu.

## 5. API đề xuất

```rust
pub struct Assembly { /* spec đã parse */ }

impl Assembly {
    pub fn from_yaml_str(yaml: &str) -> Result<Self, AssemblyError>;
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, AssemblyError>;

    /// Validate tên registry + path, không build.
    pub fn validate(&self) -> Result<Report, Vec<AssemblyError>>;

    /// Build một instance của system (tenant).
    pub fn instantiate(
        &self,
        system: &str,
        params: serde_json::Value,
        state: &AppState,
    ) -> Result<Vec<Module>, AssemblyError>;

    /// Build mọi system không có params.
    pub fn instantiate_static(&self, state: &AppState) -> Result<Vec<Module>, AssemblyError>;

    /// Tiện cho serve.
    pub fn configure(&self, state: &AppState) -> Result<Vec<Configure>, AssemblyError>;
}
```

`AssemblyError`:

```rust
pub struct AssemblyError {
    pub file: Option<PathBuf>,
    pub system: Option<String>,
    pub module: Option<String>,
    pub route: Option<String>,
    pub field: &'static str,
    pub message: String,
}
```

Hiển thị dạng `assembly.yaml: petverse/public GET /v1/search: unknown controller "petverse.search"`.

## 6. Thay đổi so với code hiện tại

| Hiện tại | Đề xuất | Lý do |
|---|---|---|
| `Route.path: &'static str` | `String` (hoặc `Cow`) | Path đến từ YAML, không thể static |
| `Module.name: &'static str` | `String` | Tên system/module động |
| Controller chỉ là closure | + registry theo tên | YAML cần tham chiếu |
| Gate chỉ dựng trong code | + registry theo tên | YAML cần tham chiếu |
| `AppState` cố định | + typed extensions | Controller lấy runtime per-tenant |
| `macro-restapi` stub | `#[controller]`, `#[gate]`, `#[component]` | Đăng ký không cần boilerplate |
| `serde_yaml` khai báo nhưng chưa dùng | dùng cho assembly | Đúng mục đích |

**Không đổi:** `Input`/`Output`, `Gate` tree, `Controller` signature,
`Module::configure`, `serve` — code hiện tại và test vẫn chạy.

## 7. Chia việc song song

Sau khi chốt interface ở 1B, các nhánh làm độc lập:

| Nhánh | Việc | Phụ thuộc |
|---|---|---|
| Core | 1A + 1B (registry, macro, extensions) | — |
| Assembly | 1C (spec, loader, validate) | 1B contract |
| Component teams | viết `#[component]` + controller/input cho domain của mình | 1B contract |
| Config/ops | viết YAML system + fixture, chạy `validate` | 1C.1 |
| Bundle/FE/SQL | 1E (độc lập restapi) | — |

Điều kiện để coi là “contract freeze”:

- `RouteSpec`/`ComponentSpec`/`AssemblyContext`/`AssemblyError` đã có trong
  `lib.rs` và có test.
- Macro `#[controller]`, `#[gate]`, `#[component]` compile được trong một crate
  khác (không chỉ test nội bộ).
- `Assembly::validate` phát hiện đủ 6 lỗi: unknown input/controller/gate/
  component, duplicate route, bad path.
- `docs/03` + `docs/07` mô tả đúng schema.

## 8. Không nằm trong phạm vi (để sau)

- Hot reload YAML (khởi động lại là đủ; Plan v7 cũng static route).
- YAML định nghĩa logic/condition phức tạp (chỉ tham chiếu gate).
- Dynamic linking component (.so).
- UI quản trị assembly.
- Version 2 của schema (khi cần mới thêm).
