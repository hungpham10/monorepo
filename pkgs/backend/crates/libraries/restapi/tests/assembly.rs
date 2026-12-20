//! Assembly (1C) integration tests over YAML fixtures.
//!
//! Registers one input/handler/gate/component, then drives every fixture in
//! `tests/fixtures/assembly/` through `Assembly::from_file` + `validate` +
//! `instantiate`.

use std::path::PathBuf;

use library_restapi::{
    AppState, Assembly, AssemblyContext, Component, Gate, Handler, Input, Output, Route,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
struct PingInput {
    message: String,
}

#[library_typetag::register(name = "PingInput")]
impl Input for PingInput {
    fn check(&self) -> Result<(), Vec<library_restapi::FieldError>> {
        if self.message.trim().is_empty() {
            return Err(vec![library_restapi::FieldError {
                field: "message",
                message: "required",
            }]);
        }
        Ok(())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[derive(Debug, Serialize)]
struct PongOutput {
    message: String,
}

impl Output for PongOutput {}

#[library_restapi::handler(name = "test.echo")]
fn echo() -> std::sync::Arc<dyn Handler> {
    library_restapi::handler_fn(|_state, input| {
        let input = library_restapi::downcast::<PingInput>(input.as_ref()).expect("downcast");
        let message = input.message.clone();
        Box::pin(async move { Ok(Box::new(PongOutput { message }) as Box<dyn Output>) })
    })
}

#[library_restapi::gate(name = "test.always")]
fn always_gate() -> Gate {
    Gate::Always(true)
}

#[library_restapi::component(name = "test.sample")]
#[allow(clippy::result_large_err)]
fn sample(_ctx: &AssemblyContext) -> Result<Component, library_restapi::AssemblyError> {
    Ok(Component::new("sample").route(
        Route::new("/ping", "PingInput", actix_web::http::Method::GET).default_branch("test.echo"),
    ))
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/assembly")
        .join(name)
}

fn load(name: &str) -> Assembly {
    Assembly::from_file(fixture(name)).unwrap_or_else(|e| panic!("load {name}: {e}"))
}

fn fields(name: &str) -> Vec<&'static str> {
    let assembly = load(name);
    let report = assembly.validate();
    report.all_errors().map(|e| e.field).collect()
}

#[test]
fn valid_validates_and_instantiates() {
    let assembly = load("valid.yaml");
    let report = assembly.validate();
    assert!(
        report.is_ok(),
        "errors: {:?}",
        report.all_errors().collect::<Vec<_>>()
    );

    let state = AppState::stateless();
    let a = assembly
        .instantiate("petverse", serde_json::json!({ "slug": "a" }), &state)
        .expect("tenant a");
    let paths_a: Vec<_> = a
        .iter()
        .flat_map(|m| m.routes.iter().map(|r| r.path.clone()))
        .collect();
    assert!(
        paths_a.contains(&"/api/a/v1/health".to_string()),
        "{paths_a:?}"
    );

    let b = assembly
        .instantiate("petverse", serde_json::json!({ "slug": "b" }), &state)
        .expect("tenant b");
    let paths_b: Vec<_> = b
        .iter()
        .flat_map(|m| m.routes.iter().map(|r| r.path.clone()))
        .collect();
    assert!(
        paths_b.contains(&"/api/b/admin/v1/status".to_string()),
        "{paths_b:?}"
    );
    assert!(paths_a.iter().all(|p| !paths_b.contains(p)));

    // Component expansion: platform has the sample component's /ping route.
    let platform = assembly
        .instantiate("platform", serde_json::json!({}), &state)
        .expect("platform");
    let platform_paths: Vec<_> = platform
        .iter()
        .flat_map(|m| m.routes.iter().map(|r| r.path.clone()))
        .collect();
    assert_eq!(platform_paths, vec!["/ping".to_string()]);

    // `configure` resolves everything into actix configures without a socket.
    let configures = assembly.configure(&state).expect("configure");
    assert_eq!(
        configures.len(),
        3,
        "platform(1) + petverse public/admin(2)"
    );
}

#[test]
fn unknown_input_is_a_validate_error() {
    let fs = fields("unknown-input.yaml");
    assert!(fs.contains(&"input"), "{fs:?}");
}

#[test]
fn unknown_controller_is_a_validate_error() {
    let fs = fields("unknown-controller.yaml");
    assert!(fs.contains(&"controller"), "{fs:?}");
}

#[test]
fn unknown_gate_is_a_validate_error() {
    let fs = fields("unknown-gate.yaml");
    assert!(fs.contains(&"gate"), "{fs:?}");
}

#[test]
fn unknown_component_is_a_validate_error() {
    let fs = fields("unknown-component.yaml");
    assert!(fs.contains(&"component"), "{fs:?}");
}

#[test]
fn duplicate_route_is_a_validate_error() {
    let assembly = load("duplicate-route.yaml");
    let report = assembly.validate();
    assert!(!report.is_ok());
    assert!(
        report.all_errors().any(|e| e.message.contains("duplicate")),
        "{:?}",
        report.all_errors().collect::<Vec<_>>()
    );
}

#[test]
fn bad_path_is_a_validate_error() {
    let fs = fields("bad-path.yaml");
    assert!(fs.contains(&"path"), "{fs:?}");
}

#[test]
fn missing_param_fails_instantiate() {
    let assembly = load("missing-param.yaml");
    let state = AppState::stateless();
    let err = assembly
        .instantiate("petverse", serde_json::json!({}), &state)
        .unwrap_err();
    assert_eq!(err.field, "placeholder");
    // ...but supplying the param fixes it.
    let ok = assembly
        .instantiate("petverse", serde_json::json!({ "slug": "x" }), &state)
        .expect("with param");
    assert_eq!(ok[0].routes[0].path, "/api/x/v1/health");
}

#[test]
fn both_component_and_routes_is_a_validate_error() {
    let fs = fields("both-component-and-routes.yaml");
    assert!(fs.contains(&"module"), "{fs:?}");
}

#[test]
fn describe_lists_resolved_routes() {
    let assembly = load("valid.yaml");
    let rows = assembly
        .describe("petverse", serde_json::json!({ "slug": "petverse" }))
        .expect("describe");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].method, "GET");
    assert_eq!(rows[0].path, "/api/petverse/v1/health");
    assert_eq!(rows[0].handler, "test.echo");
    assert!(rows[1].handler.contains("test.always"), "{:?}", rows[1]);
}
