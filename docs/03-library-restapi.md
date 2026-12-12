# Architecture

This document describes the `restapi` HTTP layer in this workspace: what each crate
contains, how a request travels through it, and where the sharp edges are. It covers
`crates/libraries/restapi` (package `library-restapi`) in full, and
`crates/macros/restapi` (package `macro-restapi`), which provides `#[handler]`,
`#[gate]`, `#[component]` proc macros.

Two neighbouring crates are documented here as well, because the request path cannot be
understood without them:

- `crates/libraries/typetag` — the config-name input registry.
- `crates/macros/typetag` — the `#[register]` attribute that populates it.

---

## 1. What the workspace contains

The workspace uses `resolver = "3"`, edition 2024, and a shared `rust-version` of 1.94.

| Path | Package | Role |
|---|---|---|
| `crates/libraries/restapi` | `library-restapi` | Actix-web server, typed dispatch, gate routing |
| `crates/macros/restapi` | `macro-restapi` | `#[handler]`, `#[gate]`, `#[component]` proc macros |
| `crates/libraries/typetag` | `library-typetag` | Config-name registry, `parse_data`/`parse_query`, `define_registry!` |
| `crates/macros/typetag` | `macro-typetag` | `#[register]` proc macro |
| `crates/libraries/secret` | `secret` | Env-var and Infisical secret lookup |
| `crates/libraries/resolver` | `resolver` | Sharded Postgres / Redis / AMQP + S3 clients |

`sources/` holds vendored third-party code (`serde`, `typetag`) that is not part of the
workspace member list.

The dependency direction is one-way:

```text
macro-restapi   (proc macros → library-restapi types)

library-restapi
  ├── library-typetag ──► macro-typetag (proc macro)
  │                    └─► inventory, serde_json
  ├── secret
  └── resolver ──► secret
```

---

## 2. `crates/macros/restapi`

**Status: implemented** (`ea05023`). Not a stub anymore.

The crate is a proc-macro crate (`proc-macro = true` in `Cargo.toml`). It expands
`#[handler]`, `#[gate]`, `#[component]` to calls on `library-restapi` runtime types:

- `#[handler(name = "...")]` on a struct → generates `Handler` impl + `inventory::submit!(HandlerEntry)`.
- `#[handler(name = "...")]` on an `async fn` → wraps in `FnHandler` + `inventory::submit!`.
- `#[gate]` on a function → registers a `SyncTest`/`Test` gate under the name.
- `#[component]` on a function → registers a `ComponentEntry` factory returning `Result<Component, AssemblyError>`.

The macro crate only expands; all runtime types live in `library-restapi`.

---

## 3. `crates/libraries/restapi`

### 3.1 Public surface

`src/lib.rs` declares the modules and re-exports all of them flat:

```rust
mod component;
mod error;
mod gate;
mod input;
mod module;
mod output;
mod serve;
mod state;

pub use component::*;
pub use error::*;
pub use gate::*;
pub use input::*;
pub use macro_restapi::{component, gate, handler};
pub use module::*;
pub use output::*;
pub use serve::*;
pub use state::*;

#[doc(hidden)]
pub mod __private {
    pub use inventory;
}
```

The notable public items:

| Item | Kind | Purpose |
|---|---|---|
| `AppState` | struct | Shared runtime state: secrets + sharded backends + typed extensions |
| `Input` | trait | Deserializable request payload (query string for GET/HEAD, JSON body otherwise) with mandatory `check()` |
| `FieldError` | struct | One validation failure (`field`, `message`) |
| `downcast::<T>` | fn | `&dyn Input` → `&T`, `400` on mismatch |
| `Output` | trait | Serializable response body |
| `to_json` | fn | `&dyn Output` → `Vec<u8>` |
| `ApiError` | struct | HTTP error with `status` + `message` + headers |
| `Gate` | enum | Boolean predicate tree with `Named(String)` for registry lookup |
| `GateMemo` | struct | Per-request async predicate cache |
| `Module`, `Route`, `Branch` | structs | Declarative route table (serde data model) |
| `Handler` | trait | Async request handler: `fn(&AppState, Box<dyn Input>) -> Result<Box<dyn Output>, ApiError>` |
| `FnHandler` | struct | Function wrapper implementing `Handler` |
| `handler_fn` | fn | Construct `Arc<dyn Handler>` from closure |
| `HandlerRef` | enum | `{ Name(String), Direct(Arc<dyn Handler>) }` for YAML/serde |
| `Component` | struct | Named route group: `{ name: String, routes: Vec<Route> }` |
| `ComponentEntry` | struct | Factory `fn() -> Result<Component, AssemblyError>` for registry |
| `Configure` | type alias | `Arc<dyn Fn(&mut ServiceConfig) + Send + Sync>` |
| `serve` | async fn | Bind a Unix socket and run with a caller-supplied `AppState` |
| `Assembly` | struct | YAML assembly loader: `from_file/from_yaml_str/validate/instantiate/instantiate_static/configure/describe` — see [07-restapi-assembly.md](07-restapi-assembly.md) |

Registry introspection (re-exported from `library_typetag` via `input`):
- `input_names()`, `input_contains()`, `input_name()`.

### 3.2 Module reference

| File | Lines | Owns |
|---|---:|---|
| `src/state.rs` | ~80 | `AppState`, typed extensions (`insert`/`extension`) |
| `src/input.rs` | ~40 | `Input`, `FieldError`, `downcast`, registry declaration |
| `src/output.rs` | ~15 | `Output`, `to_json` |
| `src/error.rs` | ~120 | `ApiError` and its constructors (`unauthorized`, `too_many_requests`, `service_unavailable`, headers) |
| `src/gate.rs` | ~300 | `Gate`, `Gate::Named`, `resolve_names()`, `Test`/`SyncTest`, `GateMemo` |
| `src/module.rs` | ~200 | `Module`, `Route`, `Branch`, `HandlerRef`, `Module::try_configure()` |
| `src/component.rs` | ~180 | `Handler`, `FnHandler`, `handler_fn`, `Component`, `ComponentEntry`, registry |
| `src/serve.rs` | ~50 | `serve`, `Configure`, `/healthz` |
| `src/assembly/` | ~600 | `Assembly` YAML loader: `spec` (schema+parse), `path` (placeholders/compose), `validate` (Report), `build` (instantiate) — see [07](07-restapi-assembly.md) |

### 3.3 `input.rs` — request bodies

```rust
pub trait Input: Send + Sync + Deserialize {
    fn check(&self) -> Result<(), Vec<FieldError>>;
    fn as_any(&self) -> &dyn Any;
}
```

The `Deserialize` bound is `typetag::Deserialize` (marker trait with blanket impl).
`#[library_typetag::register]` alone is enough; `#[typetag::serde]` is not required.

`check` **has no default**: every implementor must declare it (even if returning `Ok(())`).
This prevents an input that silently validates nothing. A registry test should assert that
every registered input returns a validation error for its known-invalid fixture.

`downcast::<T>` is the single conversion point from the erased trait object to a concrete
type. It returns `ApiError::bad_request("input type mismatch")` rather than panicking.

The registry declaration:
```rust
define_registry!(dyn Input, InputEntry, parse_data, parse_query);
```

Dual decode support:
- `parse_data(bytes) -> Result<Box<dyn Input>, ParseError>` — JSON body (POST/PUT/PATCH).
- `parse_query(bytes) -> Result<Box<dyn Input>, ParseError>` — URL-encoded query string (GET/HEAD).

`Module::try_configure` resolves the route's `input: String` via `input_name(name)` to
`&'static str` for the registry lookup at dispatch time.

**Payload source depends on the route method** (enforced in `Module::try_configure`):

- `GET` / `HEAD` → `parse_query` (query string via `serde_urlencoded`).
- `POST` / `PUT` / `PATCH` / `DELETE` → `parse_data` (JSON body via `serde_json::from_slice`).
- A decode failure is a `400`; an unknown input name is also a `400` (`ParseError::UnknownType`).
- Path parameters are **not** supported; identifiers must travel in the query string or body.

### 3.4 `output.rs` — response bodies

```rust
pub trait Output: Send + Sync + erased_serde::Serialize {
    /// Extra response headers on success (default: none). The dispatcher
    /// inserts them when building the response — used for
    /// `X-Data-Version`/`ETag`/`Cache-Control: no-store` (M2.2).
    fn extra_headers(&self) -> Vec<(HeaderName, HeaderValue)> { Vec::new() }
}
erased_serde::serialize_trait_object!(Output);
```

Any type implementing `serde::Serialize` automatically satisfies the supertrait;
implementors write `impl Output for MyResponse {}`.

### 3.5 `error.rs` — error taxonomy

`ApiError { status: StatusCode, message: String, headers: Vec<(HeaderName, HeaderValue)> }` implements `ResponseError`:

```json
{ "error": "..." }
```

Constructors:

| Constructor | Status | Used by |
|---|---|---|
| `bad_request` | 400 | Parse failures, input-type mismatch |
| `unauthorized` | 401 | Missing/invalid credentials |
| `forbidden` | 403 | No branch matched |
| `not_found` | 404 | Unused by framework today |
| `validation` | 422 | `check()` failures |
| `too_many_requests` | 429 | Application-level rate limiting |
| `internal` | 500 | Serialization failures, controller errors |
| `service_unavailable` | 503 | Tenant not ready, upstream unavailable |

Headers travel with the error:
- `.with_header(name, value)` appends one header.
- `.retry_after(seconds)` appends `Retry-After`.
- `error_response()` writes every stored header before the JSON body.

`From` impls:
- `From<ParseError>` → 400, distinguishing `UnknownType`, `SerdeJson`, `SerdeQuery`.
- `From<FieldError>` → 422, `"{field}: {message}"`.
- `From<Vec<FieldError>>` → 422, all fields joined with `", "`.

### 3.6 `state.rs` — shared runtime state

```rust
pub struct AppState {
    secret: Arc<Secret>,
    resolver: Option<Arc<Resolver>>,
    extensions: Arc<RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>>,
}
```

Constructors:
- `AppState::new().await` — logs into Infisical via `Secret::new()`, connects all configured backends via `Resolver::new()`. Requires env vars (`INFISICAL_*`, `DB_DSN`/`MYSQL_*`, `REDIS_*`, `S3_*`, `LAVINMQ_DSN`). Returns `Err` if no database configured.
- `AppState::stateless()` — `Secret::stateless()` (env-var only), `resolver: None`. No network. Used by tests/benches.

Extensions API:
```rust
pub fn insert<T: Send + Sync + 'static>(&self, value: Arc<T>) -> Option<Arc<T>>;
pub fn extension<T: Send + Sync + 'static>(&self) -> Option<Arc<T>>;
```
`insert` returns old value if any (like `HashMap::insert`). Clone of `AppState` shares the same extensions map.

`database(tenant_id)` unwraps resolver and panics on stateless state (deliberate: routes needing DB cannot run under `stateless()`; test such routes with `AppState::new()`).

Sharding: `database(tenant_id)` selects shard by `tenant_id.rem_euclid(len)`.

### 3.7 `gate.rs` — boolean predicate tree

```rust
pub type Test = Arc<dyn for<'a> Fn(&'a AppState, &'a dyn Input) -> BoxFuture<'a, Result<bool, ApiError>> + Send + Sync + 'static>;
pub type SyncTest = Arc<dyn for<'a> Fn(&'a AppState, &'a dyn Input) -> Result<bool, ApiError> + Send + Sync + 'static>;

pub enum Gate {
    Always(bool),
    Test(Test),
    SyncTest(SyncTest),
    All(Vec<Gate>),
    Any(Vec<Gate>),
    Not(Box<Gate>),
    Xor([Box<Gate>; 2]),
    Named(String),              // registry name reference
}
```

- `Named(String)` is the YAML/serde form; it does **not** evaluate at runtime.
- `resolve_names(&self, &GateRegistry) -> Result<Gate, AssemblyError>` converts all `Named` to concrete gates (builtins `always`/`never` or registry entries).
- Custom `Deserialize` for `Gate`: string → `Named(String)`, or object `{all|any|not|xor}` → composite.
- `GateMemo` caches async predicate results per request by `Arc` pointer identity.
- Sync gates never consult the memo (cheaper than lookup).

### 3.8 `module.rs` — the route table (serde data model)

```rust
#[derive(Clone, Deserialize)]
pub struct Branch {
    pub when: Gate,
    pub handler: HandlerRef,   // Name(String) | Direct(Arc<dyn Handler>)
}

#[derive(Clone, Deserialize)]
pub struct Route {
    pub path: String,
    pub input: String,         // resolved to &'static str via input_name() at configure time
    pub method: Method,        // custom Deserialize from string
    #[serde(default)] pub branches: Vec<Branch>,
    #[serde(default)] pub handler: Option<HandlerRef>, // shorthand: 1 branch with Gate::Always
}

#[derive(Clone, Deserialize)]
pub struct Module {
    pub name: String,
    #[serde(default)] pub routes: Vec<Route>,
}
```

Builder methods (not from YAML):
- `Route::new(path, input, method)`
- `Route::branch(gate, handler)` / `Route::default_branch(handler_name)`

`Module::try_configure(state, input_registry, handler_registry, gate_registry) -> Result<Configure, AssemblyError>`:
1. Resolves each route's `input` name via `input_name()` → `&'static str`.
2. Resolves each branch's `handler` via `handler(name)` → `Arc<dyn Handler>`.
3. Calls `gate.resolve_names(gate_registry)` on each branch's `when`.
4. Builds Actix `web::resource(path).route(...)` closures capturing resolved handlers/gates.
5. Returns `Configure` (Arc<Fn(&mut ServiceConfig)>).

`Module::configure(...)` calls `try_configure().expect(...)` (for tests that want panic on misconfig).

### 3.9 `component.rs` — handler + component registry

```rust
pub trait Handler: Send + Sync {
    fn handle(
        &self,
        state: &AppState,
        input: Box<dyn Input>,
    ) -> Pin<Box<dyn Future<Output = Result<Box<dyn Output>, ApiError>> + Send + '_>>;
}

pub struct FnHandler<F>(pub F);
impl<F> Handler for FnHandler<F> where F: ... { ... }

pub fn handler_fn<F>(f: F) -> Arc<dyn Handler> where F: ... { ... }
```

Registry (inventory factory, typetag-style, cross-crate automatic at link time):
```rust
pub struct HandlerEntry {
    pub name: &'static str,
    pub build: fn() -> Arc<dyn Handler>,
}
inventory::collect!(HandlerEntry);

pub fn handler(name: &str) -> Option<Arc<dyn Handler>> { ... }
pub fn handler_names() -> Vec<&'static str> { ... }
```

Component (route group):
```rust
#[derive(Clone, Deserialize)]
pub struct Component {
    pub name: String,
    pub routes: Vec<Route>,
}

pub struct ComponentEntry {
    pub name: &'static str,
    pub build: fn() -> Result<Component, AssemblyError>,
}
inventory::collect!(ComponentEntry);

pub fn component(name: &str) -> Option<Result<Component, AssemblyError>> { ... }
pub fn component_names() -> Vec<&'static str> { ... }
```

### 3.10 `serve.rs` — running the server

```rust
pub type Configure = Arc<dyn Fn(&mut web::ServiceConfig) + Send + Sync>;

pub async fn serve(
    path: impl Into<PathBuf>,
    state: AppState,
    configures: Vec<Configure>,
) -> Result<(), std::io::Error> { ... }
```

Removes existing socket, binds UDS, registers `/healthz` → `200 ok`, mounts all `configures`.

---

## 4. `crates/libraries/typetag` (summary)

Dual decode registry:

```rust
pub fn parse_data(name: &str, bytes: &[u8]) -> Result<Box<dyn Input>, ParseError>;
pub fn parse_query(name: &str, bytes: &[u8]) -> Result<Box<dyn Input>, ParseError>;
```

`define_registry!(dyn Input, InputEntry, parse_data, parse_query)`.

Introspection:
```rust
pub fn input_names() -> Vec<&'static str>;
pub fn input_contains(name: &str) -> bool;
pub fn input_name(name: &str) -> Option<&'static str>;
```

---

## 5. `crates/macros/typetag` (summary)

```rust
#[library_typetag::register]                 // name = "CreateUser"
#[library_typetag::register(name = "order.create")]
impl Input for CreateOrder { ... }
```

Expands to original impl + `inventory::submit!(InputEntry { name, decode, decode_query })`.

---

## 6. Performance

Measured with `cargo bench -p library-restapi --bench gate` (divan, `harness = false`).

| Workload | n | Hardcoded | Gate | Ratio |
|---|---:|---:|---:|---:|
| predicates (`All`) | 1 | 209 ns | 226 ns | 1.08× |
| predicates | 4 | 211 ns | 240 ns | 1.14× |
| predicates | 8 | 214 ns | 260 ns | 1.21× |
| predicates | 16 | 211 ns | 305 ns | 1.45× |
| predicates | 32 | 217 ns | 386 ns | 1.78× |
| branches (match last) | 32 | 230 ns | 419 ns | 1.83× |
| depth (`Xor` chain) | 4 | 210 ns | 263 ns | 1.25× |
| full request | 16 | 291 ns | 372 ns | 1.28× |

Short-circuiting (`Any` of `All`s): 245 ns at 16 leaves.
Allocation: pure-sync `All` tree allocates 3× regardless of predicate count (vs 6× hardcoded).

`BENCHMARKS.md` still contains criterion-era tables; treat bench run as source of truth.

---

## 7. Testing

21+ tests across targets. Run with `cargo test -p library-restapi`.

| Target | Tests | Covers |
|---|---:|---|
| `tests/routing.rs` | 16 | Truth tables, short-circuit, type mismatch, ordering, validation, 403, gate errors, nested if/else, memo reuse, sync-vs-async |
| `tests/component_macro.rs` | 4 | `#[component]`, `ComponentEntry`, `handler_fn`, registry |
| `tests/registry.rs` | 4 | Config-name resolution, explicit names, unknown names |
| `tests/gate_allocations.rs` | 1 | Allocation flatness |

Test conventions:
- Register `web::Data::new(AppState::stateless())` on test app.
- Annotate inline handlers explicitly (`let h: library_restapi::Handler = ...`).

---

## 8. Known gaps

| Gap | Detail |
|---|---|
| ~~Assembly/YAML loader (1C.1–1C.8)~~ **done** | `Assembly::from_file/validate/instantiate/instantiate_static/configure/describe` in `src/assembly/`; CLI example `examples/assembly.rs`; fixtures in `tests/fixtures/assembly/`; see [07](07-restapi-assembly.md). Unblocks 1D. |
| Declared but unused dependencies | `utoipa`, `async-graphql`, `async-trait`, `actix-rt` in `Cargo.toml` but not in `src/` (will be cleaned in 1D.2). |
| Duplicated dependency | `library-typetag` in both `[dependencies]` and `[dev-dependencies]`. |
| Query-only, no path params | GET/HEAD inputs decode from query string; path params not exposed. |
| Downcast per leaf | Main remaining gate overhead; hoisting possible when all leaves share input type. |
| Doc-tests in `gate.rs` | Three ```` ```ignore ```` blocks; `Gate::all` takes `Vec<Gate>`, not array. |

---

## 9. Conventions

- **Errors** propagate via `?` on `ApiError`; `From` impls pick status.
- **Inputs** named by config string; must match `#[register]` name exactly.
- **Handlers** receive input by value (`Box<dyn Input>`) and downcast with `library_restapi::downcast::<T>`.
- **Branch order** is specificity: most specific first, catch-all last.
- **State access** through `AppState`; `Resolver`/`Secret` behind `Arc`, clone is cheap.

---

## Appendix: a complete route

```rust
use actix_web::http::Method;
use library_restapi::{Handler, HandlerRef, Gate, Input, Module, Output, Route, handler_fn};
use std::sync::Arc;

// 1. Input type, registered under its own name.
#[derive(serde::Deserialize)]
struct CreateUser { name: String, email: String }

#[library_typetag::register]
impl Input for CreateUser {
    fn check(&self) -> Result<(), Vec<library_restapi::FieldError>> {
        if !self.email.contains('@') {
            return Err(vec![library_restapi::FieldError { field: "email", message: "invalid" }]);
        }
        Ok(())
    }
    fn as_any(&self) -> &dyn std::any::Any { self }
}

// 2. Output type.
#[derive(serde::Serialize)]
struct UserCreated { id: u64, name: String, role: &'static str }
impl Output for UserCreated {}

// 3. Handler: downcast input, return boxed output.
let admin_handler = handler_fn(|_state, input| {
    let user = library_restapi::downcast::<CreateUser>(input.as_ref())
        .expect("route declares CreateUser");
    let name = user.name.clone();
    Box::pin(async move {
        Ok(Box::new(UserCreated { id: 1, name, role: "admin" }) as Box<dyn Output>)
    })
});

// 4. Module: branches in specificity order, catch-all last.
fn module() -> Module {
    Module::new("users").route(
        Route::new("/users", "CreateUser", Method::POST)
            .branch(
                Gate::test(|_, input: &CreateUser| Ok(input.name == "root")),
                HandlerRef::Direct(admin_handler),
            )
            .default_branch(HandlerRef::Name("users.create_default".into())),
    )
}

// 5. Serve on a Unix socket with caller-supplied state.
// #[actix_web::main]
// async fn main() -> std::io::Result<()> {
//     let configure = module().try_configure(&state, ...).expect("configure");
//     let state = AppState::stateless();
//     library_restapi::serve("/tmp/api.sock".into(), state, vec![configure]).await
// }
```

The example uses `AppState::stateless()` so no database/Infisical login is needed.