//! Component assembly benchmark: registry lookup + route construction.
//!
//! Run with `cargo bench -p library-restapi --bench component`.

use std::sync::Arc;

use library_restapi::{AppState, Branch, Gate, Handler, Input, Output, Route, gate, handler};
use serde::{Deserialize, Serialize};
use std::hint::black_box;

#[derive(Debug, Deserialize, Serialize)]
struct BenchInput {
    value: u32,
}

#[library_typetag::register]
impl Input for BenchInput {
    fn check(&self) -> Result<(), Vec<library_restapi::FieldError>> {
        Ok(())
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[derive(Debug, Serialize)]
struct BenchOutput {
    value: u32,
}
impl Output for BenchOutput {}

struct EchoHandler;
impl Handler for EchoHandler {
    fn handle(
        &self,
        _state: &AppState,
        input: Box<dyn Input>,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<Box<dyn Output>, library_restapi::ApiError>>
                + Send
                + '_,
        >,
    > {
        Box::pin(async move {
            let input = library_restapi::downcast::<BenchInput>(input.as_ref()).expect("downcast");
            let value = input.value;
            Ok(Box::new(BenchOutput { value }) as Box<dyn Output>)
        })
    }
}

#[library_restapi::handler(name = "bench.echo")]
fn echo() -> Arc<dyn Handler> {
    Arc::new(EchoHandler)
}

#[library_restapi::gate(name = "bench.always")]
fn always_gate() -> Gate {
    Gate::Always(true)
}

fn direct_route() -> Route {
    let _handler_impl = handler("bench.echo").expect("handler");
    let gate_impl = gate("bench.always").expect("gate");
    Route {
        path: "/bench".into(),
        input: "BenchInput".into(),
        method: actix_web::http::Method::GET,
        branches: vec![Branch {
            when: gate_impl,
            handler: "bench.echo".into(),
        }],
        handler: None,
        success_status: None,
    }
}

#[divan::bench]
fn registry_lookup(bencher: divan::Bencher) {
    bencher.bench(|| {
        black_box(handler(black_box("bench.echo")).is_some());
        black_box(gate(black_box("bench.always")).is_some());
    });
}

#[divan::bench]
fn direct_route_construct(bencher: divan::Bencher) {
    bencher.bench(|| black_box(direct_route()));
}

#[divan::bench]
fn registry_miss(bencher: divan::Bencher) {
    bencher.bench(|| {
        black_box(handler(black_box("nope.handler")).is_none());
        black_box(gate(black_box("nope.gate")).is_none());
    });
}

fn main() {
    divan::main();
}
