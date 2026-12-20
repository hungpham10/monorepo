//! Assembly CLI: validate a YAML assembly file (and optionally print its
//! routes) without binding any socket.
//!
//! ```text
//! cargo run -p library-restapi --example assembly -- tests/fixtures/assembly/valid.yaml --print-routes
//! ```
//!
//! The demo registrations below (`PingInput`, `test.echo`, `test.always`,
//! `test.sample`) let the example validate the bundled fixture. In a real
//! binary, the application crates register their inputs/handlers/gates/
//! components and link them the same way.

use std::process::ExitCode;

use library_restapi::{Assembly, AssemblyContext, Component, Gate, Handler, Input, Output, Route};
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

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let print_routes = args.iter().any(|a| a == "--print-routes");
    let Some(file) = args.iter().find(|a| !a.starts_with("--")).cloned() else {
        eprintln!("usage: assembly <file.yaml> [--print-routes]");
        return ExitCode::from(2);
    };

    let assembly = match Assembly::from_file(&file) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };

    let report = assembly.validate();
    for error in report.all_errors() {
        eprintln!("{error}");
    }
    if !report.is_ok() {
        eprintln!("{} error(s)", report.error_count());
        return ExitCode::from(1);
    }

    if print_routes {
        for system_name in assembly.spec().systems.keys() {
            match assembly.describe(system_name, serde_json::json!({})) {
                Ok(rows) => {
                    for row in rows {
                        // row.module is "system.label"; print "system/label".
                        let label = row
                            .module
                            .split_once('.')
                            .map(|(_, rest)| rest)
                            .unwrap_or(&row.module);
                        println!(
                            "{}/{label} {} {} -> {}",
                            row.system, row.method, row.path, row.handler
                        );
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(1);
                }
            }
        }
    } else {
        println!("ok: {} system(s) valid", assembly.spec().systems.len());
    }

    ExitCode::SUCCESS
}
