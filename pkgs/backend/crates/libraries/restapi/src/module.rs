use std::sync::Arc;

use actix_web::{Route as ActixRoute, http::Method, web};
use serde::{Deserialize, de};

use crate::{ApiError, Gate, Output, parse_data};

#[derive(Clone)]
pub enum HandlerRef {
    Name(String),
    Direct(Arc<dyn crate::Handler>),
}

impl std::fmt::Debug for HandlerRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HandlerRef::Name(name) => write!(f, "Name({name:?})"),
            HandlerRef::Direct(_) => write!(f, "Direct(..)"),
        }
    }
}

impl<'de> Deserialize<'de> for HandlerRef {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let name = String::deserialize(deserializer)?;
        Ok(HandlerRef::Name(name))
    }
}

impl From<&str> for HandlerRef {
    fn from(value: &str) -> Self {
        HandlerRef::Name(value.to_owned())
    }
}
impl From<String> for HandlerRef {
    fn from(value: String) -> Self {
        HandlerRef::Name(value)
    }
}
impl From<Arc<dyn crate::Handler>> for HandlerRef {
    fn from(value: Arc<dyn crate::Handler>) -> Self {
        HandlerRef::Direct(value)
    }
}

/// One conditional branch: gate + handler name/reference.
#[derive(Clone, Debug, Deserialize)]
pub struct Branch {
    pub when: Gate,
    pub handler: HandlerRef,
}

/// One route entry in a module.
#[derive(Clone, Debug, Deserialize)]
pub struct Route {
    pub path: String,
    pub input: String,
    #[serde(deserialize_with = "de_method")]
    pub method: Method,
    #[serde(default)]
    pub branches: Vec<Branch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler: Option<HandlerRef>,
    /// HTTP status on success (default 200). Write endpoints that create
    /// something (e.g. feedback append) set 202.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success_status: Option<u16>,
}

impl Route {
    /// Create a new route with the given path, input type name, and HTTP method.
    pub fn new(path: impl Into<String>, input: impl Into<String>, method: Method) -> Self {
        Self {
            path: path.into(),
            input: input.into(),
            method,
            branches: Vec::new(),
            handler: None,
            success_status: None,
        }
    }

    /// Set the HTTP status returned on success (default 200).
    pub fn success_status(mut self, status: u16) -> Self {
        self.success_status = Some(status);
        self
    }

    /// Add a conditional branch by handler name. Branches are evaluated in order;
    /// the first whose gate returns `true` runs its handler.
    pub fn branch(mut self, when: Gate, handler: impl Into<HandlerRef>) -> Self {
        self.branches.push(Branch {
            when,
            handler: handler.into(),
        });
        self
    }

    /// Convenience: add a default branch that always runs.
    pub fn default_branch(self, handler: impl Into<HandlerRef>) -> Self {
        self.branch(Gate::Always(true), handler)
    }
}

/// `If-None-Match` vs the response `ETag`: handles `*`, comma lists,
/// weak validators (`W/"…"`) and quoted/unquoted forms.
fn etag_matches(if_none_match: &str, etag: &str) -> bool {
    fn clean(s: &str) -> &str {
        s.trim().trim_start_matches("W/").trim().trim_matches('"')
    }
    let target = clean(etag);
    if_none_match.split(',').any(|part| {
        let p = part.trim();
        p == "*" || clean(p) == target
    })
}

fn de_method<'de, D>(deserializer: D) -> Result<Method, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    Method::from_bytes(s.to_uppercase().as_bytes()).map_err(de::Error::custom)
}

/// Groups related routes and exposes a `Configure` closure for `serve`.
#[derive(Clone, Debug, Deserialize)]
pub struct Module {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub component: Option<String>,
    #[serde(default)]
    pub routes: Vec<Route>,
}

impl Module {
    /// Create a new module with a logical name (used for logging/debugging).
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            prefix: None,
            component: None,
            routes: Vec::new(),
        }
    }

    /// Add a route to this module.
    pub fn route(mut self, route: Route) -> Self {
        self.routes.push(route);
        self
    }

    /// Resolve handler/gate/input names and build the `Configure` closure.
    pub fn configure(self) -> crate::Configure {
        self.try_configure().expect("invalid module configuration")
    }

    /// Resolve handler/gate/input names and build the `Configure` closure.
    #[allow(clippy::result_large_err)]
    pub fn try_configure(self) -> Result<crate::Configure, crate::AssemblyError> {
        let mut resolved_routes = Vec::with_capacity(self.routes.len());

        for route in self.routes {
            let input = crate::input_name(&route.input).ok_or_else(|| crate::AssemblyError {
                file: None,
                system: None,
                module: Some(self.name.clone()),
                route: Some(format!("{} {}", route.method, route.path)),
                field: "input",
                message: format!("unknown input \"{}\"", route.input),
            })?;

            let mut branches = Vec::with_capacity(route.branches.len());
            for branch in route.branches {
                let handler = match &branch.handler {
                    HandlerRef::Direct(handler) => handler.clone(),
                    HandlerRef::Name(name) => {
                        crate::handler(name).ok_or_else(|| crate::AssemblyError {
                            file: None,
                            system: None,
                            module: Some(self.name.clone()),
                            route: Some(format!("{} {}", route.method, route.path)),
                            field: "handler",
                            message: format!("unknown handler \"{name}\""),
                        })?
                    }
                };
                let gate = branch.when.resolve_names().map_err(|mut err| {
                    err.module = Some(self.name.clone());
                    err.route = Some(format!("{} {}", route.method, route.path));
                    err
                })?;
                branches.push((gate, handler));
            }

            if let Some(handler_name) = &route.handler {
                let handler = match handler_name {
                    HandlerRef::Direct(handler) => handler.clone(),
                    HandlerRef::Name(name) => {
                        crate::handler(name).ok_or_else(|| crate::AssemblyError {
                            file: None,
                            system: None,
                            module: Some(self.name.clone()),
                            route: Some(format!("{} {}", route.method, route.path)),
                            field: "handler",
                            message: format!("unknown handler \"{name}\""),
                        })?
                    }
                };
                branches.push((Gate::Always(true), handler));
            }

            if branches.is_empty() {
                return Err(crate::AssemblyError {
                    file: None,
                    system: None,
                    module: Some(self.name.clone()),
                    route: Some(format!("{} {}", route.method, route.path)),
                    field: "branches",
                    message: "route must declare `handler` or non-empty `branches`".into(),
                });
            }

            let success_status = route
                .success_status
                .and_then(|code| actix_web::http::StatusCode::from_u16(code).ok())
                .unwrap_or(actix_web::http::StatusCode::OK);

            resolved_routes.push((route.path, input, route.method, branches, success_status));
        }

        Ok(Arc::new(move |cfg: &mut web::ServiceConfig| {
            for (path, input_name, method, branches, success_status) in &resolved_routes {
                let branches = branches.clone();
                let method = method.clone();
                let handler_method = method.clone();
                let input_name: &'static str = input_name;
                let path = path.clone();
                let success_status = *success_status;

                let handler =
                    move |req: actix_web::HttpRequest,
                          body: web::Bytes,
                          state: web::Data<crate::AppState>| {
                        let branches = branches.clone();
                        let state = state.as_ref().clone();
                        let query = req.query_string().as_bytes().to_vec();
                        let method = handler_method.clone();
                        // Conditional requests (M2.2): read before the
                        // request is dropped; matched against ETag below.
                        let if_none_match = req
                            .headers()
                            .get(actix_web::http::header::IF_NONE_MATCH)
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);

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

                            let mut memo = crate::GateMemo::default();
                            let mut output: Option<Box<dyn Output>> = None;

                            for (gate, handler) in &branches {
                                let matched = if branches.len() > 1 {
                                    gate.eval_with(&mut memo, &state, input.as_ref()).await?
                                } else {
                                    gate.eval(&state, input.as_ref()).await?
                                };

                                if matched {
                                    output = Some(handler.handle(&state, input).await?);
                                    break;
                                }
                            }

                            let output =
                                output.ok_or_else(|| ApiError::forbidden("no branch matched"))?;

                            let headers = output.extra_headers();
                            // 304 when If-None-Match matches the ETag the
                            // output just produced (GET/HEAD only). The
                            // comparison is against the opaque tag, so a
                            // version bump invalidates it automatically.
                            let is_safe = method == actix_web::http::Method::GET
                                || method == actix_web::http::Method::HEAD;
                            let not_modified = is_safe
                                && if_none_match.as_deref().is_some_and(|inm| {
                                    headers
                                        .iter()
                                        .find(|(name, _)| name.as_str() == "etag")
                                        .and_then(|(_, v)| v.to_str().ok())
                                        .is_some_and(|etag| etag_matches(inm, etag))
                                });

                            let status = if not_modified {
                                actix_web::http::StatusCode::NOT_MODIFIED
                            } else {
                                success_status
                            };
                            let mut builder = actix_web::HttpResponse::build(status);
                            builder.content_type("application/json");
                            for (name, value) in headers {
                                builder.insert_header((name, value));
                            }
                            if not_modified {
                                return Ok(builder.body(""));
                            }
                            Ok::<_, ApiError>(
                                builder.body(
                                    crate::to_json(output.as_ref())
                                        .map_err(|e| ApiError::internal(e.to_string()))?,
                                ),
                            )
                        }
                    };

                cfg.service(
                    web::resource(path).route(ActixRoute::new().method(method).to(handler)),
                );
            }
        }))
    }
}
