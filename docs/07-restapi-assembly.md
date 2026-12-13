# 07 — Restapi assembly (YAML)

The assembly layer turns a YAML file into `Vec<Module>`s at startup:
parse → validate against the name registries → instantiate one system as
one tenant instance. Routes are **static** after startup; adding a tenant
means editing the YAML and restarting the process.

API (`library-restapi`, `src/assembly/`):

| API | Purpose |
|---|---|
| `Assembly::from_yaml_str(&str)` | Parse + version check (no I/O) |
| `Assembly::from_file(path)` | Read file (path kept in error context) + parse |
| `Assembly::validate() -> Report` | Registry/shape/duplicate checks, all errors collected |
| `Assembly::instantiate(system, params, &state) -> Vec<Module>` | One tenant instance |
| `Assembly::instantiate_static(&state) -> Vec<Module>` | All systems from their own `params` only |
| `Assembly::configure(&state) -> Vec<Configure>` | `instantiate_static` + `Module::try_configure` |
| `Assembly::describe(system, params) -> Vec<ResolvedRoute>` | Resolved routes for CLIs (`--print-routes`) |

```rust
let assembly = Assembly::from_file("config/assembly.yaml")?;
let report = assembly.validate();
assert!(report.is_ok());
let modules = assembly.instantiate("petverse", json!({ "slug": "petverse" }), &state)?;
let configures: Vec<Configure> = modules.into_iter().map(|m| m.try_configure()).collect::<Result<_, _>>()?;
```

## Schema

```yaml
version: 1
systems:
  petverse:
    prefix: /api/${slug}
    params: { slug: petverse }
    modules:
      - name: public
        routes:
          - method: GET
            path: /v1/health
            input: PingInput
            controller: test.echo
      - name: admin
        prefix: /admin
        routes:
          - method: POST
            path: /v1/status
            input: PingInput
            branches:
              - gate: test.always
                controller: test.echo
              - gate: always
                controller: test.echo
```

Rules:

- `deny_unknown_fields` on system/module/route: a typo is a parse error,
  never silently ignored.
- A module declares **exactly one** of `component` (registry name) or
  `routes` (inline). Both/neither is a validation error.
- A route declares **exactly one** of `controller` (shorthand for a single
  `always` branch) or non-empty `branches`.
- Gates in YAML are a bare name (`always`, `never`, or a registered gate) or
  a single-key combinator: `{ all: [...] }`, `{ any: [...] }`,
  `{ not: <gate> }`, `{ xor: [<gate>, <gate>] }`.
- `input`/`controller`/`component` names must exist in the registries
  (`input_contains`, `handler_names()`, `component_names()`); gates in
  `gate_names()` or the `always`/`never` builtins.

## Placeholders and paths

- `${name}` reads instance params (string/number/bool); `params` from the
  system are defaults, instance params win. `${env:NAME}` reads the
  environment. Missing/unresolvable placeholders are errors — a template
  can never leak into a route.
- Full path = `system.prefix + module.prefix + route.path`, `/`-joined with
  `//` collapsed and trailing `/` removed (except root `/`). The route
  segment must start with `/`; `..`, `?`, `#` and whitespace are rejected.
- Duplicate `(method, full_path)` inside one instance is a validation and
  build error.

## API versioning in assembled paths

Assembled routes follow the platform-wide path scheme
`/api/<scope>/<version>/<feature>…` (`scope` = tenant slug or a reserved
scope such as `admin`; `version` is major-only — `docs/architecture.md §4`).
In assembly terms that means `system.prefix = /api/${slug}` (or the reserved
scope) and each route path starting with the version segment (`/v1/health`).
Serving `v2` later = a second module (or a versioned sibling route set) next
to `v1`; the composer merges them, the old version keeps answering until its
deprecation window ends (`Deprecation`/`Sunset`/`Link` headers).

One registry rule matters for multi-version assembly: input/handler names
are **process-global** (`#[library_typetag::register(name = …)]`), not
per-version. Reusing an identical input shape across versions reuses the
name; a *different* shape for `v2` must register a new name
(e.g. `ProductsInputV2`). Route `input:` strings must match the registered
name exactly.

## Validation

`validate()` reports every problem in one pass as
`Report { systems: Vec<SystemReport>, warnings }`; each `AssemblyError`
carries `system`/`module`/`route` context and a `field`
(`input`/`controller`/`gate`/`component`/`module`/`route`/`path`/
`placeholder`/`method`). Component modules are name-checked only — their
routes expand at `instantiate` time (which needs an `AppState`).

## CLI

```bash
cargo run -p library-restapi --example assembly -- <file.yaml> [--print-routes]
# petverse/public GET /api/petverse/v1/health -> test.echo
```

Exit code `1` when any validation error exists (all errors printed). No
socket is bound. Use it in CI on every YAML change.

## Fixtures

`crates/libraries/restapi/tests/fixtures/assembly/` holds one YAML per
failure mode (`unknown-input`, `unknown-controller`, `unknown-gate`,
`unknown-component`, `duplicate-route`, `bad-path`, `missing-param`,
`both-component-and-routes`) plus `valid.yaml`.
`tests/assembly.rs` drives the whole matrix.

## Common errors

| Symptom | Cause | Fix |
|---|---|---|
| `unknown input "X"` | `X` not registered via `#[library_typetag::register]` | register the input type |
| `unknown controller/gate/component "X"` | handler/gate/component not in registry | check the `#[handler]`/`#[gate]`/`#[component]` name |
| `missing param "slug"` | placeholder has no value | add it to instance params or system `params` |
| `duplicate route GET /v1/health` | same method+path twice in one instance | rename one route |
| `route path "v1/x" must start with '/'` | relative route path | add leading `/` |

## Non-goals

- No hot reload: YAML is read once at startup.
- No per-request tenancy: each tenant is instantiated explicitly.
- `instantiate_static` refuses systems whose prefix still needs a param —
  instantiate those per tenant instead of silently skipping them.
