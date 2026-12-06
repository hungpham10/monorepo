use std::collections::HashSet;
use std::sync::OnceLock;

use actix_web::http::Method;

use crate::{AppState, Gate, Handler, Route};

pub struct HandlerEntry {
    pub name: &'static str,
    pub build: fn() -> Handler,
}

inventory::collect!(HandlerEntry);

pub fn handlers() -> impl Iterator<Item = &'static HandlerEntry> {
    inventory::iter::<HandlerEntry>()
}

pub fn handler_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = inventory::iter::<HandlerEntry>()
        .map(|entry| entry.name)
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

pub fn handler(name: &str) -> Option<Handler> {
    static TABLE: OnceLock<HashSet<&'static str>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        inventory::iter::<HandlerEntry>()
            .map(|entry| entry.name)
            .collect()
    });
    if !table.contains(name) {
        return None;
    }
    inventory::iter::<HandlerEntry>()
        .find(|entry| entry.name == name)
        .map(|entry| (entry.build)())
}

pub struct GateEntry {
    pub name: &'static str,
    pub build: fn() -> Gate,
}

inventory::collect!(GateEntry);

pub fn gate_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = inventory::iter::<GateEntry>()
        .map(|entry| entry.name)
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

pub fn gate(name: &str) -> Option<Gate> {
    match name {
        "always" => return Some(Gate::Always(true)),
        "never" => return Some(Gate::Always(false)),
        _ => {}
    }
    inventory::iter::<GateEntry>()
        .find(|entry| entry.name == name)
        .map(|entry| (entry.build)())
}

pub struct ComponentSpec {
    pub name: String,
    pub routes: Vec<RouteSpec>,
}

impl ComponentSpec {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            routes: Vec::new(),
        }
    }

    pub fn route(mut self, route: RouteSpec) -> Self {
        self.routes.push(route);
        self
    }
}

pub struct RouteSpec {
    pub method: Method,
    pub path: String,
    pub input: &'static str,
    pub branches: Vec<BranchSpec>,
}

impl RouteSpec {
    pub fn new(method: Method, path: impl Into<String>, input: &'static str) -> Self {
        Self {
            method,
            path: path.into(),
            input,
            branches: Vec::new(),
        }
    }

    pub fn get(path: impl Into<String>, input: &'static str, handler: &'static str) -> Self {
        Self::new(Method::GET, path, input).branch(BranchSpec::new(GateSpec::Named("always".into()), handler))
    }

    pub fn post(path: impl Into<String>, input: &'static str, handler: &'static str) -> Self {
        Self::new(Method::POST, path, input).branch(BranchSpec::new(GateSpec::Named("always".into()), handler))
    }

    pub fn put(path: impl Into<String>, input: &'static str, handler: &'static str) -> Self {
        Self::new(Method::PUT, path, input).branch(BranchSpec::new(GateSpec::Named("always".into()), handler))
    }

    pub fn patch(path: impl Into<String>, input: &'static str, handler: &'static str) -> Self {
        Self::new(Method::PATCH, path, input).branch(BranchSpec::new(GateSpec::Named("always".into()), handler))
    }

    pub fn delete(path: impl Into<String>, input: &'static str, handler: &'static str) -> Self {
        Self::new(Method::DELETE, path, input).branch(BranchSpec::new(GateSpec::Named("always".into()), handler))
    }

    pub fn branch(mut self, branch: BranchSpec) -> Self {
        self.branches.push(branch);
        self
    }
}

pub struct BranchSpec {
    pub gate: GateSpec,
    pub handler: &'static str,
}

impl BranchSpec {
    pub fn new(gate: GateSpec, handler: &'static str) -> Self {
        Self { gate, handler }
    }
}

#[derive(Clone)]
pub enum GateSpec {
    Named(String),
    Direct(Gate),
    All(Vec<GateSpec>),
    Any(Vec<GateSpec>),
    Not(Box<GateSpec>),
    Xor(Box<GateSpec>, Box<GateSpec>),
}

pub struct AssemblyContext {
    pub system: String,
    pub instance: Option<String>,
    pub prefix: String,
    pub params: serde_json::Value,
    pub state: AppState,
}

pub struct AssemblyError {
    pub file: Option<String>,
    pub system: Option<String>,
    pub module: Option<String>,
    pub route: Option<String>,
    pub field: &'static str,
    pub message: String,
}

impl std::fmt::Display for AssemblyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field, self.message)?;
        if let Some(route) = &self.route {
            write!(f, " (route {route})")?;
        }
        Ok(())
    }
}

pub struct ComponentEntry {
    pub name: &'static str,
    pub build: fn(&AssemblyContext) -> Result<ComponentSpec, AssemblyError>,
}

inventory::collect!(ComponentEntry);

pub fn component_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = inventory::iter::<ComponentEntry>()
        .map(|entry| entry.name)
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

#[allow(clippy::result_large_err)]
pub fn component(
    ctx: &AssemblyContext,
    name: &str,
) -> Option<Result<ComponentSpec, AssemblyError>> {
    inventory::iter::<ComponentEntry>()
        .find(|entry| entry.name == name)
        .map(|entry| (entry.build)(ctx))
}

#[allow(clippy::result_large_err)]
fn resolve_gate_spec(spec: &GateSpec) -> Result<Gate, AssemblyError> {
    match spec {
        GateSpec::Named(name) => gate(name).ok_or_else(|| AssemblyError {
            file: None,
            system: None,
            module: None,
            route: None,
            field: "gate",
            message: format!("unknown gate \"{name}\""),
        }),
        GateSpec::Direct(gate) => Ok(gate.clone()),
        GateSpec::All(children) => children
            .iter()
            .map(resolve_gate_spec)
            .collect::<Result<Vec<_>, _>>()
            .map(Gate::all),
        GateSpec::Any(children) => children
            .iter()
            .map(resolve_gate_spec)
            .collect::<Result<Vec<_>, _>>()
            .map(Gate::any),
        GateSpec::Not(child) => resolve_gate_spec(child).map(Gate::not),
        GateSpec::Xor(a, b) => Ok(Gate::xor(resolve_gate_spec(a)?, resolve_gate_spec(b)?)),
    }
}

#[allow(clippy::result_large_err)]
pub fn build_route(ctx: &AssemblyContext, spec: RouteSpec) -> Result<Route, AssemblyError> {
    let _ = ctx;
    if !crate::input_contains(spec.input) {
        return Err(AssemblyError {
            file: None,
            system: None,
            module: None,
            route: Some(spec.path.clone()),
            field: "input",
            message: format!("unknown input \"{}\"", spec.input),
        });
    }

    let mut branches = Vec::with_capacity(spec.branches.len());
    for branch_spec in spec.branches {
        let handler_impl = match handler(branch_spec.handler) {
            Some(handler) => handler,
            None => {
                return Err(AssemblyError {
                    file: None,
                    system: None,
                    module: None,
                    route: Some(spec.path.clone()),
                    field: "handler",
                    message: format!("unknown handler \"{}\"", branch_spec.handler),
                });
            }
        };
        let gate_impl = resolve_gate_spec(&branch_spec.gate).map_err(|mut err| {
            err.route = Some(spec.path.clone());
            err
        })?;
        branches.push(crate::Branch {
            when: gate_impl,
            handler: handler_impl,
        });
    }

    Ok(Route {
        path: spec.path,
        input: spec.input,
        method: spec.method,
        branches,
    })
}
