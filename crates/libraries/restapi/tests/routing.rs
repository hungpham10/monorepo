use std::sync::Arc;

use actix_web::{App, http::Method, test, web};
use library_restapi::{Gate, Input, Module, Output, Route, parse};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
struct CreateUser {
    name: String,
    email: String,
}

#[library_typetag::register]
impl Input for CreateUser {
    fn check(&self) -> Result<(), Vec<library_restapi::FieldError>> {
        if self.name.trim().is_empty() {
            return Err(vec![library_restapi::FieldError {
                field: "name",
                message: "required",
            }]);
        }
        if !self.email.contains('@') {
            return Err(vec![library_restapi::FieldError {
                field: "email",
                message: "invalid",
            }]);
        }
        Ok(())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct AdminFlag {
    flags: u32,
}

#[library_typetag::register(name = "admin.flag")]
impl Input for AdminFlag {
    fn check(&self) -> Result<(), Vec<library_restapi::FieldError>> {
        Ok(())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct UserCreated {
    id: u64,
    name: String,
}

impl Output for UserCreated {}

#[derive(Debug, Deserialize, Serialize)]
struct AdminCreated {
    id: u64,
    role: String,
}

impl Output for AdminCreated {}

#[derive(Debug, Deserialize)]
struct ErrorBody {
    error: String,
}

fn user_controller() -> library_restapi::Controller {
    Arc::new(|_state, _input| {
        Box::pin(async {
            Ok(Box::new(UserCreated {
                id: 2,
                name: "user".into(),
            }) as Box<dyn Output>)
        })
    })
}

fn admin_controller() -> library_restapi::Controller {
    Arc::new(|_state, _input| {
        Box::pin(async {
            Ok(Box::new(AdminCreated {
                id: 1,
                role: "admin".into(),
            }) as Box<dyn Output>)
        })
    })
}

fn make_module() -> Module {
    Module::new("test")
        .route(
            Route::new("/users", "CreateUser", Method::POST)
                .branch(
                    Gate::test(|_state, input: &CreateUser| Ok(input.name == "admin")),
                    admin_controller(),
                )
                .default_branch(user_controller()),
        )
        .route(
            Route::new("/admin", "admin.flag", Method::POST)
                .branch(
                    Gate::test(|_state, input: &AdminFlag| Ok(input.flags & 0b1 != 0)),
                    Arc::new(|_state, _input| {
                        Box::pin(async {
                            Ok(Box::new(AdminCreated {
                                id: 3,
                                role: "super".into(),
                            }) as Box<dyn Output>)
                        })
                    }),
                )
                .default_branch(Arc::new(|_state, _input| {
                    Box::pin(async {
                        Ok(Box::new(UserCreated {
                            id: 4,
                            name: "regular".into(),
                        }) as Box<dyn Output>)
                    })
                })),
        )
}

#[actix_web::test]
async fn gate_always() {
    let state = library_restapi::AppState::stateless();
    let input = parse("CreateUser", br#"{"name":"x","email":"x@y.z"}"#).expect("parse");

    assert!(
        Gate::Always(true)
            .eval(&state, input.as_ref())
            .await
            .expect("eval")
    );
    assert!(
        !Gate::Always(false)
            .eval(&state, input.as_ref())
            .await
            .expect("eval")
    );
}

#[actix_web::test]
async fn gate_all_short_circuits() {
    let state = library_restapi::AppState::stateless();
    let input = parse("CreateUser", br#"{"name":"x","email":"x@y.z"}"#).expect("parse");

    let gate = Gate::All(vec![
        Gate::test(|_state, _input: &CreateUser| Ok(false)),
        Gate::test(|_state, _input: &CreateUser| panic!("second child must not run")),
    ]);

    assert!(!gate.eval(&state, input.as_ref()).await.expect("eval"));
}

#[actix_web::test]
async fn gate_any_short_circuits() {
    let state = library_restapi::AppState::stateless();
    let input = parse("CreateUser", br#"{"name":"x","email":"x@y.z"}"#).expect("parse");

    let gate = Gate::Any(vec![
        Gate::test(|_state, _input: &CreateUser| Ok(true)),
        Gate::test(|_state, _input: &CreateUser| panic!("second child must not run")),
    ]);

    assert!(gate.eval(&state, input.as_ref()).await.expect("eval"));
}

#[actix_web::test]
async fn gate_not_and_xor() {
    let state = library_restapi::AppState::stateless();
    let input = parse("CreateUser", br#"{"name":"x","email":"x@y.z"}"#).expect("parse");

    let not = Gate::Not(Box::new(Gate::Always(false)));
    assert!(not.eval(&state, input.as_ref()).await.expect("eval"));

    let xor = Gate::Xor(Box::new(Gate::Always(true)), Box::new(Gate::Always(false)));
    assert!(xor.eval(&state, input.as_ref()).await.expect("eval"));

    let same = Gate::Xor(Box::new(Gate::Always(true)), Box::new(Gate::Always(true)));
    assert!(!same.eval(&state, input.as_ref()).await.expect("eval"));
}

#[actix_web::test]
async fn gate_types_must_match_input() {
    let state = library_restapi::AppState::stateless();
    let input = parse("CreateUser", br#"{"name":"x","email":"x@y.z"}"#).expect("parse");

    let gate = Gate::test(|_state, _input: &AdminFlag| Ok(true));
    let error = gate
        .eval(&state, input.as_ref())
        .await
        .expect_err("downcast fails");

    assert_eq!(error.status, actix_web::http::StatusCode::BAD_REQUEST);
}

#[actix_web::test]
async fn ordered_dispatch_picks_first_match() {
    let module = make_module();
    let configure = module.configure();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(library_restapi::AppState::stateless()))
            .configure(move |cfg| configure(cfg)),
    )
    .await;

    let admin = test::TestRequest::post()
        .uri("/users")
        .set_json(serde_json::json!({"name": "admin", "email": "admin@example.com"}))
        .to_request();
    let body: AdminCreated = test::read_body_json(test::call_service(&app, admin).await).await;
    assert_eq!(body.role, "admin");

    let user = test::TestRequest::post()
        .uri("/users")
        .set_json(serde_json::json!({"name": "bob", "email": "bob@example.com"}))
        .to_request();
    let body: UserCreated = test::read_body_json(test::call_service(&app, user).await).await;
    assert_eq!(body.name, "user");
}

#[actix_web::test]
async fn bit_flag_selects_branch() {
    let module = make_module();
    let configure = module.configure();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(library_restapi::AppState::stateless()))
            .configure(move |cfg| configure(cfg)),
    )
    .await;

    let allowed = test::TestRequest::post()
        .uri("/admin")
        .set_json(serde_json::json!({"flags": 5}))
        .to_request();
    let body: AdminCreated = test::read_body_json(test::call_service(&app, allowed).await).await;
    assert_eq!(body.role, "super");

    let denied = test::TestRequest::post()
        .uri("/admin")
        .set_json(serde_json::json!({"flags": 4}))
        .to_request();
    let body: UserCreated = test::read_body_json(test::call_service(&app, denied).await).await;
    assert_eq!(body.name, "regular");
}

#[actix_web::test]
async fn validation_runs_before_gates() {
    let module = make_module();
    let configure = module.configure();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(library_restapi::AppState::stateless()))
            .configure(move |cfg| configure(cfg)),
    )
    .await;

    let request = test::TestRequest::post()
        .uri("/users")
        .set_json(serde_json::json!({"name": "", "email": "nope"}))
        .to_request();
    let response = test::call_service(&app, request).await;

    assert_eq!(response.status(), 422);
}

#[actix_web::test]
async fn unmatched_route_returns_forbidden() {
    let module = Module::new("test").route(
        Route::new("/closed", "CreateUser", Method::POST)
            .branch(Gate::Always(false), user_controller()),
    );
    let configure = module.configure();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(library_restapi::AppState::stateless()))
            .configure(move |cfg| configure(cfg)),
    )
    .await;

    let request = test::TestRequest::post()
        .uri("/closed")
        .set_json(serde_json::json!({"name": "x", "email": "x@y.z"}))
        .to_request();
    let response = test::call_service(&app, request).await;

    assert_eq!(response.status(), 403);
    let body: ErrorBody = test::read_body_json(response).await;
    assert_eq!(body.error, "no branch matched");
}

#[actix_web::test]
async fn gate_error_skips_controller() {
    let module = Module::new("test").route(
        Route::new("/broken", "CreateUser", Method::POST)
            .branch(
                Gate::test(|_state, _input: &CreateUser| {
                    Err(library_restapi::ApiError::internal("boom"))
                }),
                user_controller(),
            )
            .default_branch(admin_controller()),
    );
    let configure = module.configure();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(library_restapi::AppState::stateless()))
            .configure(move |cfg| configure(cfg)),
    )
    .await;

    let request = test::TestRequest::post()
        .uri("/broken")
        .set_json(serde_json::json!({"name": "x", "email": "x@y.z"}))
        .to_request();
    let response = test::call_service(&app, request).await;

    assert_eq!(response.status(), 500);
}
