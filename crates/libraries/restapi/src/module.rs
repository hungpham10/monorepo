use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use actix_web::{http::Method, web, Route as ActixRoute};

use crate::{
    AppState, Input, Output, ApiError,
    parse,
};

/// Async controller signature. Receives shared state and the deserialized input,
/// returns an output or an error.
pub type Controller = Arc<
    dyn Fn(&AppState, Box<dyn Input>) -> Pin<Box<dyn Future<Output = Result<Box<dyn Output>, ApiError>> + Send>>
        + Send
        + Sync,
>;

/// One route entry in a module.
pub struct Route {
    pub path: &'static str,
    pub input: &'static str,      // config name, e.g. "CreateUser"
    pub method: Method,
    pub controller: Controller,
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
                let controller = route.controller.clone();
                let method = route.method.clone();

                let handler = move |body: web::Bytes,
                                    state: web::Data<crate::AppState>| {
                    let input_name = input_name;
                    let controller = controller.clone();
                    let state = state.as_ref().clone();

                    async move {
                        let body = &body[..];
                        let input = parse(input_name, body)
                            .map_err(ApiError::from)?;

                        input.check()
                            .map_err(ApiError::from)?;

                        Ok::<_, ApiError>(actix_web::HttpResponse::Ok()
                            .content_type("application/json")
                            .body(
                                crate::to_json(
                                    controller(&state, input)
                                        .await?;
                                        .as_ref()
                                )
                                .map_err(|e| ApiError::internal(e.to_string()))?
                            ))
                    }
                };

                cfg.route(
                    route.path,
                    ActixRoute::new()
                        .method(method)
                        .to(handler),
                );
            }
        })
    }
}
