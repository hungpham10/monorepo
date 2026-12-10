# Đợt 1C — YAML assembly

**Mục tiêu:** đọc YAML, validate với registry, ghép thành `Vec<Module>`; hỗ trợ
nhiều system và nhiều instance (tenant) từ cùng một template.

**Phụ thuộc:** 1B contract freeze.
**Ước lượng:** 3–4 ngày.
**Thiết kế:** [restapi-component-model.md](restapi-component-model.md) §3–5.

> **Trạng thái: DONE** — `src/assembly/{mod,spec,path,validate,build}.rs`,
> CLI `examples/assembly.rs`, fixtures `tests/fixtures/assembly/` (9 file),
> `tests/assembly.rs` (10 tests), `docs/07-restapi-assembly.md`.

## Thứ tự

```text
1C.1 AssemblySpec + parse
1C.2 Placeholder + path normalize
1C.3 Validate registry
1C.4 Build component/inline routes
1C.5 Instantiate system/tenant
1C.6 CLI validate + print-routes
1C.7 Fixtures + test matrix
1C.8 docs/07 + update docs/03
```

---

## 1C.1 — `AssemblySpec` + parse

**File**

```text
pkgs/backend/crates/libraries/restapi/src/assembly/mod.rs
pkgs/backend/crates/libraries/restapi/src/assembly/spec.rs
pkgs/backend/crates/libraries/restapi/src/assembly/error.rs
```

**Bước**

1. Struct serde (`deny_unknown_fields` cho system/module/route để bắt typo):
   ```rust
   pub struct AssemblySpec {
       pub version: u32,
       pub systems: BTreeMap<String, SystemSpec>,
   }

   pub struct SystemSpec {
       pub prefix: Option<String>,
       pub params: Option<serde_json::Value>,
       pub modules: Vec<ModuleSpec>,
   }

   pub struct ModuleSpec {
       pub name: Option<String>,
       pub prefix: Option<String>,
       pub component: Option<String>,
       pub routes: Option<Vec<RouteSpecYaml>>,
   }

   pub struct RouteSpecYaml {
       pub method: String,
       pub path: String,
       pub input: String,
       pub controller: Option<String>,
       pub branches: Option<Vec<BranchSpecYaml>>,
   }

   pub struct BranchSpecYaml {
       pub gate: GateSpecYaml,
       pub controller: String,
   }
   ```
2. `GateSpecYaml`:
   ```rust
   #[serde(untagged)]
   pub enum GateSpecYaml {
       Named(String),
       All { all: Vec<GateSpecYaml> },
       Any { any: Vec<GateSpecYaml> },
       Not { not: Box<GateSpecYaml> },
       Xor { xor: [Box<GateSpecYaml>; 2] },
   }
   ```
3. `Assembly::from_yaml_str`:
   - `serde_yaml::from_str` → lỗi kèm line/column từ serde.
   - `version != 1` → `AssemblyError`.
   - Bắt buộc `systems` không rỗng.
4. `Assembly::from_file`: đọc file, lưu `PathBuf` vào error context.
5. Test parse: fixture hợp lệ; version sai; YAML sai cú pháp; field lạ → lỗi.

**Done/Verify:** `cargo test -p library-restapi assembly`.

---

## 1C.2 — Placeholder + path normalize

**File:** `assembly/path.rs`

**Bước**

1. `resolve_placeholders(input, system, params) -> Result<String, AssemblyError>`:
   - `${name}` → `params[name]` (string/number/bool → string).
   - `${env:NAME}` → `std::env::var("NAME")`; thiếu → lỗi.
   - Còn sót `${...}` → lỗi (không để lọt vào route).
2. `compose_path(system_prefix, module_prefix, route_path)`:
   - Nối, gộp `//` → `/`.
   - Bỏ trailing `/` trừ khi kết quả là `/`.
   - Bắt buộc bắt đầu `/`; từ chối `..`, `?`, `#`, khoảng trắng.
3. Test bảng:
   | system | module | route | kết quả |
   |---|---|---|---|
   | `/api/${slug}` | `` | `/v1/health` | `/api/petverse/v1/health` |
   | `/api/${slug}` | `/admin` | `/v1/status` | `/api/petverse/admin/v1/status` |
   | `` | `` | `/` | `/` |
   | `/api` | `` | `v1/x` | lỗi (không bắt đầu `/`) |
   | `/api` | `` | `/../x` | lỗi |

**Done/Verify:** test path.

---

## 1C.3 — Validate registry

**File:** `assembly/validate.rs`

**Bước**

1. Với mỗi route đã resolve:
   - `input` phải `library_typetag::contains`.
   - Mỗi controller phải `controller_names().contains`.
   - Mỗi gate name phải `gate_names()` hoặc builtin `always`/`never`.
   - `component` phải `component_names().contains`.
2. Validate shape:
   - Route phải có đúng một trong `controller` / `branches`.
   - `branches` không rỗng.
   - `component` và `routes` không cùng tồn tại.
   - Module phải có một trong hai.
3. Validate duplicate `(method, full_path)` trong cùng một instance.
4. Trả `Report { systems: Vec<SystemReport>, warnings }`; lỗi gom hết, không
   dừng ở lỗi đầu (dễ sửa YAML).
5. Test: mỗi lỗi trên có 1 case; thông báo chứa `system/module/route`.

**Done/Verify:** `cargo test -p library-restapi assembly::validate`.

---

## 1C.4 — Build component + inline routes

**File:** `assembly/build.rs`

**Bước**

1. Với module `component: X`:
   - Dựng `AssemblyContext { system, instance, prefix, params, state }`.
   - Gọi `component(ctx, X)` → `ComponentSpec`.
   - Mỗi `RouteSpec` trong spec: ghép prefix (system + module + spec.path).
2. Với module `routes: [...]`:
   - Convert `RouteSpecYaml` → `RouteSpec`; resolve input name về
     `&'static str` từ registry (`input_name(name) -> Option<&'static str>`).
   - `controller` shorthand → một branch `always`.
   - `branches` → `BranchSpec` với `GateSpec::Named/tree`.
3. `build_route` (1B.6) → `Route`.
4. `Module` name = `system.module` (hoặc module.name); thêm module vào list.
5. Test:
   - component mẫu trả 2 route; build đúng path/method.
   - inline route build đúng.
   - controller/inout/gate resolve.

**Done/Verify:** `cargo test -p library-restapi assembly::build`.

---

## 1C.5 — Instantiate system / tenant

**File:** `assembly/mod.rs`

**Bước**

1. API:
   ```rust
   pub fn instantiate(
       &self,
       system: &str,
       params: serde_json::Value,
       state: &AppState,
   ) -> Result<Vec<Module>, AssemblyError>;

   pub fn instantiate_static(&self, state: &AppState) -> Result<Vec<Module>, AssemblyError>;

   pub fn configure(&self, state: &AppState) -> Result<Vec<Configure>, AssemblyError>;
   ```
2. `instantiate`:
   - Merge `system.params` + `params` (instance thắng).
   - Resolve placeholders.
   - Build toàn bộ module; nếu một module lỗi → trả lỗi (không nửa vời).
3. `instantiate_static`: chỉ system không có placeholder `${...}` trong prefix;
   nếu có → bỏ qua (caller phải instantiate thủ công) hoặc lỗi (chốt: **lỗi**
   để tránh quên tenant).
4. `configure`: map `Module::configure`.
5. Test:
   - 2 instance `slug=a`, `slug=b` → path khác nhau, controller cùng.
   - instance thiếu param → lỗi.
   - static + template cùng file: static build, template không tự build.

**Done/Verify:** `cargo test -p library-restapi assembly::instantiate`.

---

## 1C.6 — CLI validate + print-routes

**File:** `pkgs/backend/crates/libraries/restapi/examples/assembly.rs`

**Bước**

1. `cargo run -p library-restapi --example assembly -- <file> [--print-routes]`.
2. Không bind socket; chỉ parse/validate và in:
   ```text
   petverse/public  GET  /api/petverse/v1/health  -> data.health
   petverse/public  GET  /api/petverse/v1/search  -> petverse.search
   ```
3. Exit code `1` nếu có lỗi; in tất cả lỗi.
4. Dùng trong CI: `cargo run ... -- config/assembly.yaml`.

**Done/Verify:** chạy trên fixture hợp lệ/lỗi.

---

## 1C.7 — Fixtures + test matrix

**File:** `pkgs/backend/crates/libraries/restapi/tests/fixtures/assembly/*.yaml`

**Fixtures**

- `valid.yaml`: 2 system (platform + petverse template).
- `unknown-input.yaml`
- `unknown-controller.yaml`
- `unknown-gate.yaml`
- `unknown-component.yaml`
- `duplicate-route.yaml`
- `bad-path.yaml`
- `missing-param.yaml`
- `both-component-and-routes.yaml`

**Test matrix**

| Case | Kỳ vọng |
|---|---|
| valid | build ra đúng số route |
| unknown input | lỗi có `input` + tên |
| unknown controller | lỗi có `controller` + tên |
| unknown gate | lỗi có `gate` + tên |
| unknown component | lỗi có `component` + tên |
| duplicate | lỗi method + path |
| bad path | lỗi route |
| missing param | lỗi placeholder |
| both | lỗi module shape |

**Done/Verify:** `cargo test -p library-restapi assembly`.

---

## 1C.8 — Docs

**Bước**

1. Tạo `docs/07-restapi-assembly.md` từ
   [restapi-component-model.md](restapi-component-model.md) (bỏ phần “đề xuất”,
   thêm ví dụ thật + lỗi thường gặp).
2. `docs/03` thêm link §“Assembly” và cập nhật known gaps.
3. `docs/02 §2` workspace: `macro-restapi` không còn stub.
4. Ghi rõ: YAML chỉ đọc lúc startup; route tĩnh; thêm tenant = restart.

**Done/Verify:** `grep -rn "Assembly::" docs/07-restapi-assembly.md` có API thật.

## Checkpoint 1C

| Kiểm tra | Lệnh | Kỳ vọng |
|---|---|---|
| Parse | test | valid/invalid |
| Path | test | 5 case |
| Validate | test | 6 lỗi |
| Build | test | component + inline |
| Instance | test | 2 tenant |
| CLI | `cargo run ... -- example valid.yaml` | exit 0, in route |
| Docs | `docs/07` | schema + ví dụ |

## Rủi ro

| Rủi ro | Chặn |
|---|---|
| YAML trôi khỏi schema | `deny_unknown_fields` + fixture + CLI validate trong CI |
| Placeholder lọt vào path | resolve xong kiểm tra còn `${` → lỗi |
| Trùng route giữa 2 module | so `(method, full_path)` trong instance |
| Component build chậm | chỉ lúc startup; không trên request path |
| `serde_yaml` lỗi thời | Đã có trong workspace; nếu cần đổi `serde_yml` làm task riêng, không trộn |
| Template bị build như static | `instantiate_static` từ chối system có `${...}` |
