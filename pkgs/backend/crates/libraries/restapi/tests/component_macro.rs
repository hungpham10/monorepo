use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use library_restapi::{
    AppState, AssemblyContext, Component, Gate, Handler, Input, Output, Route,
    component_names, gate, handler, handler_names,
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
fn sample(ctx: &AssemblyContext) -> Result<Component, library_restapi::AssemblyError> {
    let _ = ctx;
    Ok(Component::new("sample").route(
        Route::new("/ping", "PingInput", actix_web::http::Method::GET).default_branch("test.echo"),
    ))
}

#[test]
fn macro_registries_resolve_and_run() {
    assert!(handler_names().contains(&"test.echo"));
    assert!(component_names().contains(&"test.sample"));
    assert!(gate("test.always").is_some());

    let handler_impl = handler("test.echo").expect("handler resolves");
    let state = AppState::stateless();
    let input = library_restapi::parse_data("PingInput", br#"{"message":"hi"}"#).expect("parse");
    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let mut cx = Context::from_waker(Waker::noop());
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("test future must be ready"),
        }
    }
    let output = block_on(handler_impl.handle(&state, input)).expect("handler runs");
    let pong = library_restapi::to_json(output.as_ref()).expect("serialize");
    assert!(String::from_utf8_lossy(&pong).contains("\"message\":\"hi\""));
}
