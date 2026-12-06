use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use actix_web::{Route as ActixRoute, http::Method, web};

use crate::{ApiError, AppState, Input, Output, parse_data};

/// Async controller signature. Receives shared state and the deserialized input,
/// returns an output or an error.
pub type Controller = Arc<
    dyn Fn(
            &AppState,
            Box<dyn Input>,
        ) -> Pin<Box<dyn Future<Output = Result<Box<dyn Output>, ApiError>> + Send>>
        + Send
        + Sync,
>;

/// One conditional branch: gate + controller.
#[derive(Clone)]
pub struct Branch {
    pub when: crate::Gate,
    pub controller: Controller,
}

/// One route entry in a module.
pub struct Route {
    pub path: &'static str,
    pub input: &'static str,
    pub method: Method,
    pub branches: Vec<Branch>,
}

impl Route {
    /// Create a new route with the given path, input type name, and HTTP method.
    pub fn new(path: &'static str, input: &'static str, method: Method) -> Self {
        Self {
            path,
            input,
            method,
            branches: Vec::new(),
        }
    }

    /// Add a conditional branch. Branches are evaluated in order; the first
    /// whose gate returns `true` runs its controller. Append a default branch
    /// with `Gate::Always(true)` to catch unmatched requests.
    pub fn branch(mut self, when: crate::Gate, controller: Controller) -> Self {
        self.branches.push(Branch { when, controller });
        self
    }

    /// Convenience: add a default branch that always runs.
    pub fn default_branch(self, controller: Controller) -> Self {
        self.branch(crate::Gate::Always(true), controller)
    }
}

/// Groups related routes and exposes a `Configure` closure for `serve`.
pub struct Module {
    #[allow(dead_code)]
    name: &'static str,
    routes: Vec<Route>,
}

impl Module {
    /// Create a new module with a logical name (used for logging/debugging).
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            routes: Vec::new(),
        }
    }

    /// Add a route to this module.
    pub fn route(mut self, route: Route) -> Self {
        self.routes.push(route);
        self
    }

    /// Build the `Configure` closure that registers all routes on the actix `App`.
    /// This matches the signature `serve` expects.
    pub fn configure(self) -> crate::Configure {
        let routes = self.routes;

        Arc::new(move |cfg: &mut web::ServiceConfig| {
            for route in &routes {
                let input_name = route.input;
                let branches = route.branches.clone();
                let method = route.method.clone();
                let handler_method = method.clone();

                let handler = move |req: actix_web::HttpRequest,
                                    body: web::Bytes,
                                    state: web::Data<crate::AppState>| {
                    let input_name = input_name;
                    let branches = branches.clone();
                    let state = state.as_ref().clone();
                    let query = req.query_string().as_bytes().to_vec();
                    let method = handler_method.clone();

                    async move {
                        let input = if method == actix_web::http::Method::GET
                            || method == actix_web::http::Method::HEAD
                        {
                            crate::parse_query(input_name, &query).map_err(ApiError::from)?
                        } else {
                            let body = &body[..];
                            parse_data(input_name, body).map_err(ApiError::from)?
                        };

                        input.check().map_err(ApiError::from)?;

                        // Branches are evaluated in order; the first true gate wins.
                        // A single branch cannot repeat a predicate, so only a longer
                        // list pays for the memo.
                        let mut memo = crate::GateMemo::default();
                        let mut output: Option<Box<dyn Output>> = None;

                        for branch in &branches {
                            let matched = if branches.len() > 1 {
                                branch
                                    .when
                                    .eval_with(&mut memo, &state, input.as_ref())
                                    .await?
                            } else {
                                branch.when.eval(&state, input.as_ref()).await?
                            };

                            if matched {
                                output = Some((branch.controller)(&state, input).await?);
                                break;
                            }
                        }

                        let output =
                            output.ok_or_else(|| ApiError::forbidden("no branch matched"))?;

                        Ok::<_, ApiError>(
                            actix_web::HttpResponse::Ok()
                                .content_type("application/json")
                                .body(
                                    crate::to_json(output.as_ref())
                                        .map_err(|e| ApiError::internal(e.to_string()))?,
                                ),
                        )
                    }
                };

                cfg.route(route.path, ActixRoute::new().method(method).to(handler));
            }
        })
    }
}
