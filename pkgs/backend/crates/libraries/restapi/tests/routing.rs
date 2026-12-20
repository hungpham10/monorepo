use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use actix_web::{App, http::Method, test, web};
use library_restapi::{Gate, Input, Module, Output, Route, parse_data};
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

/// `do_a` in the nested if/else below.
#[derive(Debug, Deserialize, Serialize)]
struct AdminInternal {
    role: String,
}

impl Output for AdminInternal {}

/// `do_b` in the nested if/else below.
#[derive(Debug, Deserialize, Serialize)]
struct AdminExternal {
    role: String,
}

impl Output for AdminExternal {}

/// `do_c` in the nested if/else below.
#[derive(Debug, Deserialize, Serialize)]
struct UserFallback {
    name: String,
}

impl Output for UserFallback {}

fn user_handler() -> std::sync::Arc<dyn library_restapi::Handler> {
    library_restapi::handler_fn(|_state, _input| {
        Box::pin(async {
            Ok(Box::new(UserCreated {
                id: 2,
                name: "user".into(),
            }) as Box<dyn Output>)
        })
    })
}
fn admin_handler() -> std::sync::Arc<dyn library_restapi::Handler> {
    library_restapi::handler_fn(|_state, _input| {
        Box::pin(async {
            Ok(Box::new(AdminCreated {
                id: 1,
                role: "admin".into(),
            }) as Box<dyn Output>)
        })
    })
}

#[derive(Debug, Deserialize, Serialize)]
struct QueryUser {
    name: String,
    email: String,
}

#[library_typetag::register(name = "query.user")]
impl Input for QueryUser {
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
struct StatusInput {
    status: u16,
}

#[library_typetag::register(name = "status.input")]
impl Input for StatusInput {
    fn check(&self) -> Result<(), Vec<library_restapi::FieldError>> {
        Ok(())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn status_handler() -> std::sync::Arc<dyn library_restapi::Handler> {
    library_restapi::handler_fn(|_state, input| {
        let status = library_restapi::downcast::<StatusInput>(input.as_ref())
            .expect("downcast")
            .status;
        Box::pin(async move {
            let error = match status {
                400 => library_restapi::ApiError::bad_request("bad"),
                401 => library_restapi::ApiError::unauthorized("no").with_header(
                    actix_web::http::header::WWW_AUTHENTICATE,
                    actix_web::http::header::HeaderValue::from_static("Basic"),
                ),
                403 => library_restapi::ApiError::forbidden("no"),
                404 => library_restapi::ApiError::not_found("no"),
                422 => library_restapi::ApiError::validation("field: message"),
                429 => library_restapi::ApiError::too_many_requests("slow").retry_after(30),
                500 => library_restapi::ApiError::internal("boom"),
                503 => library_restapi::ApiError::service_unavailable("down").retry_after(30),
                _ => library_restapi::ApiError::bad_request("unknown status"),
            };
            Err(error)
        })
    })
}

fn make_module() -> Module {
    Module::new("test")
        .route(
            Route::new("/users", "CreateUser", Method::POST)
                .branch(
                    Gate::test(|_state, input: &CreateUser| Ok(input.name == "admin")),
                    admin_handler(),
                )
                .default_branch(user_handler()),
        )
        .route(
            Route::new("/admin", "admin.flag", Method::POST)
                .branch(
                    Gate::test(|_state, input: &AdminFlag| Ok(input.flags & 0b1 != 0)),
                    library_restapi::handler_fn(|_state, _input| {
                        Box::pin(async {
                            Ok(Box::new(AdminCreated {
                                id: 3,
                                role: "super".into(),
                            }) as Box<dyn Output>)
                        })
                    }),
                )
                .default_branch(library_restapi::handler_fn(|_state, _input| {
                    Box::pin(async {
                        Ok(Box::new(UserCreated {
                            id: 4,
                            name: "regular".into(),
                        }) as Box<dyn Output>)
                    })
                })),
        )
        .route(
            Route::new("/query", "query.user", Method::GET).default_branch(
                library_restapi::handler_fn(|_state, input| {
                    let user =
                        library_restapi::downcast::<QueryUser>(input.as_ref()).expect("downcast");
                    let name = user.name.clone();
                    Box::pin(
                        async move { Ok(Box::new(UserCreated { id: 5, name }) as Box<dyn Output>) },
                    )
                }),
            ),
        )
        .route(Route::new("/status", "status.input", Method::POST).default_branch(status_handler()))
}

#[actix_web::test]
async fn error_status_matrix_and_headers() {
    let module = make_module();
    let configure = module.configure();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(library_restapi::AppState::stateless()))
            .configure(move |cfg| configure(cfg)),
    )
    .await;

    for (status, expected) in [
        (400u16, 400u16),
        (401, 401),
        (403, 403),
        (404, 404),
        (422, 422),
        (429, 429),
        (500, 500),
        (503, 503),
    ] {
        let request = test::TestRequest::post()
            .uri("/status")
            .set_json(serde_json::json!({"status": status}))
            .to_request();
        let response = test::call_service(&app, request).await;
        assert_eq!(response.status().as_u16(), expected, "status {status}");
        let body: ErrorBody = test::read_body_json(response).await;
        assert!(!body.error.is_empty(), "status {status} body");
    }

    let unauthorized = test::TestRequest::post()
        .uri("/status")
        .set_json(serde_json::json!({"status": 401}))
        .to_request();
    let response = test::call_service(&app, unauthorized).await;
    assert_eq!(
        response
            .headers()
            .get(actix_web::http::header::WWW_AUTHENTICATE)
            .and_then(|v| v.to_str().ok()),
        Some("Basic")
    );

    let too_many = test::TestRequest::post()
        .uri("/status")
        .set_json(serde_json::json!({"status": 429}))
        .to_request();
    let response = test::call_service(&app, too_many).await;
    assert_eq!(
        response
            .headers()
            .get(actix_web::http::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok()),
        Some("30")
    );

    let unavailable = test::TestRequest::post()
        .uri("/status")
        .set_json(serde_json::json!({"status": 503}))
        .to_request();
    let response = test::call_service(&app, unavailable).await;
    assert_eq!(response.status(), 503);
    assert_eq!(
        response
            .headers()
            .get(actix_web::http::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok()),
        Some("30")
    );
    assert!(
        response
            .headers()
            .get(actix_web::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.contains("application/json"))
            .unwrap_or(false)
    );
}

#[actix_web::test]
async fn query_string_decodes_for_get() {
    let module = make_module();
    let configure = module.configure();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(library_restapi::AppState::stateless()))
            .configure(move |cfg| configure(cfg)),
    )
    .await;

    let ok = test::TestRequest::get()
        .uri("/query?name=ada&email=ada%40example.com")
        .to_request();
    let body: UserCreated = test::read_body_json(test::call_service(&app, ok).await).await;
    assert_eq!(body.name, "ada");

    let missing = test::TestRequest::get().uri("/query?name=ada").to_request();
    let response = test::call_service(&app, missing).await;
    assert_eq!(response.status(), 400);
}

#[actix_web::test]
async fn gate_always() {
    let state = library_restapi::AppState::stateless();
    let input = parse_data("CreateUser", br#"{"name":"x","email":"x@y.z"}"#).expect("parse_data");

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
    let input = parse_data("CreateUser", br#"{"name":"x","email":"x@y.z"}"#).expect("parse_data");

    let gate = Gate::All(vec![
        Gate::test(|_state, _input: &CreateUser| Ok(false)),
        Gate::test(|_state, _input: &CreateUser| panic!("second child must not run")),
    ]);

    assert!(!gate.eval(&state, input.as_ref()).await.expect("eval"));
}

#[actix_web::test]
async fn gate_any_short_circuits() {
    let state = library_restapi::AppState::stateless();
    let input = parse_data("CreateUser", br#"{"name":"x","email":"x@y.z"}"#).expect("parse_data");

    let gate = Gate::Any(vec![
        Gate::test(|_state, _input: &CreateUser| Ok(true)),
        Gate::test(|_state, _input: &CreateUser| panic!("second child must not run")),
    ]);

    assert!(gate.eval(&state, input.as_ref()).await.expect("eval"));
}

#[actix_web::test]
async fn gate_not_and_xor() {
    let state = library_restapi::AppState::stateless();
    let input = parse_data("CreateUser", br#"{"name":"x","email":"x@y.z"}"#).expect("parse_data");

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
    let input = parse_data("CreateUser", br#"{"name":"x","email":"x@y.z"}"#).expect("parse_data");

    let gate = Gate::test(|_state, _input: &AdminFlag| Ok(true));
    let error = gate
        .eval(&state, input.as_ref())
        .await
        .expect_err("downcast fails");

    assert_eq!(error.status, actix_web::http::StatusCode::BAD_REQUEST);
}

#[actix_web::test]
async fn mixed_sync_async_short_circuits() {
    let state = library_restapi::AppState::stateless();
    let input = parse_data("CreateUser", br#"{"name":"x","email":"x@y.z"}"#).expect("parse_data");

    let gate = Gate::all(vec![
        Gate::test(|_state, _input: &CreateUser| Ok(false)),
        Gate::test_async(|_state, _input: &CreateUser| {
            Box::pin(async { panic!("async child must not run") })
        }),
    ]);

    assert!(!gate.eval(&state, input.as_ref()).await.expect("eval"));
}

#[actix_web::test]
async fn mixed_tree_memoises_async_leaf_across_branches() {
    let state = library_restapi::AppState::stateless();
    let input = parse_data("CreateUser", br#"{"name":"x","email":"x@y.z"}"#).expect("parse_data");

    let calls = Arc::new(AtomicUsize::new(0));
    let calls_for_gate = calls.clone();
    let slow = Gate::test_async(move |_state, _input: &CreateUser| {
        let calls = calls_for_gate.clone();
        Box::pin(async move {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(true)
        })
    });
    let sync = Gate::test(|_state, input: &CreateUser| Ok(input.name == "x"));

    let branches = vec![
        Gate::all(vec![sync.clone(), slow.clone()]),
        Gate::all(vec![sync, Gate::not(Gate::Always(false))]),
    ];

    let mut memo = library_restapi::GateMemo::default();
    for gate in &branches {
        gate.eval_with(&mut memo, &state, input.as_ref())
            .await
            .expect("eval");
    }

    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "async leaf must be evaluated once across the branch list"
    );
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
            .branch(Gate::Always(false), user_handler()),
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
async fn gate_error_skips_handler() {
    let module = Module::new("test").route(
        Route::new("/broken", "CreateUser", Method::POST)
            .branch(
                Gate::test(|_state, _input: &CreateUser| {
                    Err(library_restapi::ApiError::internal("boom"))
                }),
                user_handler(),
            )
            .default_branch(admin_handler()),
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

#[actix_web::test]
async fn nested_if_else_flat() {
    // if abc { if xyz { do_a() } else { do_b() } } else { do_c() }
    //
    // abc = is_root, xyz = has_member; the two branches are most-specific first.
    let abc = Gate::test(|_state, input: &CreateUser| Ok(input.name == "root"));
    let xyz = Gate::test(|_state, input: &CreateUser| Ok(input.email.contains("member")));

    let do_a = admin_handler();
    let do_b = library_restapi::handler_fn(|_state, _input| {
        Box::pin(async {
            Ok(Box::new(AdminInternal {
                role: "member".into(),
            }) as Box<dyn Output>)
        })
    });
    let do_c = user_handler();

    let module = Module::new("test").route(
        Route::new("/nested", "CreateUser", Method::POST)
            .branch(Gate::all(vec![abc.clone(), xyz.clone()]), do_a)
            .branch(Gate::all(vec![abc.clone(), Gate::not(xyz.clone())]), do_b)
            .branch(Gate::not(abc), do_c),
    );
    let configure = module.configure();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(library_restapi::AppState::stateless()))
            .configure(move |cfg| configure(cfg)),
    )
    .await;

    // abc = false -> do_c
    let request = test::TestRequest::post()
        .uri("/nested")
        .set_json(serde_json::json!({
            "name": "bob",
            "email": "bob@example.com"
        }))
        .to_request();
    let body: UserFallback = test::read_body_json(test::call_service(&app, request).await).await;
    assert_eq!(body.name, "user");

    // abc = true, xyz = true -> do_a
    let request = test::TestRequest::post()
        .uri("/nested")
        .set_json(serde_json::json!({
            "name": "root",
            "email": "root@member.com"
        }))
        .to_request();
    let body: AdminInternal = test::read_body_json(test::call_service(&app, request).await).await;
    assert_eq!(body.role, "admin");

    // abc = true, xyz = false -> do_b
    let request = test::TestRequest::post()
        .uri("/nested")
        .set_json(serde_json::json!({
            "name": "root",
            "email": "root@example.com"
        }))
        .to_request();
    let body: AdminExternal = test::read_body_json(test::call_service(&app, request).await).await;
    assert_eq!(body.role, "member");
}

#[actix_web::test]
async fn nested_inside_handler() {
    // The outer branch dispatches to do_a_or_b, which contains the inner if/else.
    // This keeps the inner decision out of the route table and avoids evaluating
    // abc twice.
    let abc = Gate::test(|_state, input: &CreateUser| Ok(input.name == "root"));

    let do_a_or_b = library_restapi::handler_fn(|_state, input| {
        let user = library_restapi::downcast::<CreateUser>(input.as_ref()).expect("downcast");
        let role = if user.email.contains("member") {
            "member".into()
        } else {
            "external".into()
        };
        Box::pin(async move { Ok(Box::new(AdminInternal { role }) as Box<dyn Output>) })
    });
    let do_c = user_handler();

    let module = Module::new("test").route(
        Route::new("/nested-ctrl", "CreateUser", Method::POST)
            .branch(abc, do_a_or_b)
            .default_branch(do_c),
    );
    let configure = module.configure();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(library_restapi::AppState::stateless()))
            .configure(move |cfg| configure(cfg)),
    )
    .await;

    let request = test::TestRequest::post()
        .uri("/nested-ctrl")
        .set_json(serde_json::json!({
            "name": "root",
            "email": "root@member.com"
        }))
        .to_request();
    let body: AdminInternal = test::read_body_json(test::call_service(&app, request).await).await;
    assert_eq!(body.role, "member");

    let request = test::TestRequest::post()
        .uri("/nested-ctrl")
        .set_json(serde_json::json!({
            "name": "root",
            "email": "root@example.com"
        }))
        .to_request();
    let body: AdminInternal = test::read_body_json(test::call_service(&app, request).await).await;
    assert_eq!(body.role, "external");

    let request = test::TestRequest::post()
        .uri("/nested-ctrl")
        .set_json(serde_json::json!({
            "name": "bob",
            "email": "bob@example.com"
        }))
        .to_request();
    let body: UserFallback = test::read_body_json(test::call_service(&app, request).await).await;
    assert_eq!(body.name, "user");
}

#[actix_web::test]
async fn shared_predicate_evaluated_once() {
    // `abc` appears in two branches. Each branch evaluated it separately, so the
    // `abc = false` path ran it twice. The per-request memo makes it once per request
    // for async predicates, which are the ones expensive enough to deduplicate.
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_for_gate = calls.clone();

    let abc = Gate::test_async(move |_state, input: &CreateUser| {
        let calls = calls_for_gate.clone();
        Box::pin(async move {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(input.name == "root")
        })
    });
    let xyz = Gate::test(|_state, input: &CreateUser| Ok(input.email.contains("member")));

    let do_a = admin_handler();
    let do_b = user_handler();
    let do_c = library_restapi::handler_fn(|_state, _input| {
        Box::pin(async {
            Ok(Box::new(AdminInternal {
                role: "fallback".into(),
            }) as Box<dyn Output>)
        })
    });

    let module = Module::new("test").route(
        Route::new("/shared", "CreateUser", Method::POST)
            .branch(Gate::all(vec![abc.clone(), xyz]), do_a)
            .branch(
                Gate::all(vec![abc.clone(), Gate::not(Gate::Always(false))]),
                do_b,
            )
            .branch(Gate::not(abc), do_c),
    );
    let configure = module.configure();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(library_restapi::AppState::stateless()))
            .configure(move |cfg| configure(cfg)),
    )
    .await;

    // abc = false: only the last branch matches, but abc is examined by all three.
    let request = test::TestRequest::post()
        .uri("/shared")
        .set_json(serde_json::json!({
            "name": "bob",
            "email": "bob@example.com"
        }))
        .to_request();
    let _ = test::call_service(&app, request).await;
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "abc must be evaluated once on the abc=false path"
    );

    calls.store(0, Ordering::SeqCst);

    // abc = true, xyz = true: first branch matches after evaluating abc once.
    let request = test::TestRequest::post()
        .uri("/shared")
        .set_json(serde_json::json!({
            "name": "root",
            "email": "root@member.com"
        }))
        .to_request();
    let _ = test::call_service(&app, request).await;
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "abc must be evaluated once on the abc=true path"
    );
}

#[actix_web::test]
async fn shared_sync_predicate_runs_per_branch() {
    // Sync predicates skip the memo: a field check is cheaper than the lookup.
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_for_gate = calls.clone();

    let abc = Gate::test(move |_state, input: &CreateUser| {
        calls_for_gate.fetch_add(1, Ordering::SeqCst);
        Ok(input.name == "root")
    });
    let xyz = Gate::test(|_state, input: &CreateUser| Ok(input.email.contains("member")));

    let module = Module::new("test").route(
        Route::new("/shared-sync", "CreateUser", Method::POST)
            .branch(Gate::all(vec![abc.clone(), xyz]), admin_handler())
            .branch(
                Gate::all(vec![abc.clone(), Gate::Always(false)]),
                user_handler(),
            )
            .branch(Gate::not(abc), user_handler()),
    );
    let configure = module.configure();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(library_restapi::AppState::stateless()))
            .configure(move |cfg| configure(cfg)),
    )
    .await;

    let request = test::TestRequest::post()
        .uri("/shared-sync")
        .set_json(serde_json::json!({
            "name": "bob",
            "email": "bob@example.com"
        }))
        .to_request();
    let _ = test::call_service(&app, request).await;
    assert_eq!(
        calls.load(Ordering::SeqCst),
        3,
        "sync predicate runs once per branch"
    );
}
