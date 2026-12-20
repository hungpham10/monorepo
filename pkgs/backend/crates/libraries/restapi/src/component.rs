use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};

use crate::{ApiError, AppState, Gate, Input, Output};

/// Async request handler. Receives shared state and the deserialized input,
/// returns an output or an error.
pub trait Handler: Send + Sync {
    #[allow(clippy::type_complexity)]
    fn handle(
        &self,
        state: &AppState,
        input: Box<dyn Input>,
    ) -> Pin<Box<dyn Future<Output = Result<Box<dyn Output>, ApiError>> + Send + '_>>;
}

pub struct FnHandler<F>(pub F);
impl<F> Handler for FnHandler<F>
where
    F: Fn(
            &AppState,
            Box<dyn Input>,
        ) -> Pin<Box<dyn Future<Output = Result<Box<dyn Output>, ApiError>> + Send>>
        + Send
        + Sync,
{
    fn handle(
        &self,
        state: &AppState,
        input: Box<dyn Input>,
    ) -> Pin<Box<dyn Future<Output = Result<Box<dyn Output>, ApiError>> + Send + '_>> {
        (self.0)(state, input)
    }
}

pub fn handler_fn<F>(f: F) -> Arc<dyn Handler>
where
    F: Fn(
            &AppState,
            Box<dyn Input>,
        ) -> Pin<Box<dyn Future<Output = Result<Box<dyn Output>, ApiError>> + Send>>
        + Send
        + Sync
        + 'static,
{
    Arc::new(FnHandler(f))
}

pub struct HandlerEntry {
    pub name: &'static str,
    pub build: fn() -> Arc<dyn Handler>,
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

pub fn handler(name: &str) -> Option<Arc<dyn Handler>> {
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

/// A named group of routes returned by a component.
#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct Component {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub routes: Vec<crate::Route>,
}

impl Component {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            routes: Vec::new(),
        }
    }
    pub fn route(mut self, route: crate::Route) -> Self {
        self.routes.push(route);
        self
    }
}

pub struct ComponentEntry {
    pub name: &'static str,
    pub build: fn(&AssemblyContext) -> Result<Component, AssemblyError>,
}
inventory::collect!(ComponentEntry);

pub fn component_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = inventory::iter::<ComponentEntry>()
        .map(|e| e.name)
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

#[allow(clippy::result_large_err)]
pub fn component(ctx: &AssemblyContext, name: &str) -> Option<Result<Component, AssemblyError>> {
    inventory::iter::<ComponentEntry>()
        .find(|e| e.name == name)
        .map(|e| (e.build)(ctx))
}

pub struct AssemblyContext {
    pub system: String,
    pub instance: Option<String>,
    pub prefix: String,
    pub params: serde_json::Value,
    pub state: AppState,
}

#[derive(Debug)]
pub struct AssemblyError {
    pub file: Option<String>,
    pub system: Option<String>,
    pub module: Option<String>,
    pub route: Option<String>,
    pub field: &'static str,
    pub message: String,
}

impl AssemblyError {
    pub fn new(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            file: None,
            system: None,
            module: None,
            route: None,
            field,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for AssemblyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field, self.message)?;
        if let Some(system) = &self.system {
            write!(f, " (system {system})")?;
        }
        if let Some(module) = &self.module {
            write!(f, " (module {module})")?;
        }
        if let Some(route) = &self.route {
            write!(f, " (route {route})")?;
        }
        if let Some(file) = &self.file {
            write!(f, " ({file})")?;
        }
        Ok(())
    }
}
