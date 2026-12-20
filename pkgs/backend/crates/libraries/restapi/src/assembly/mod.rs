//! YAML assembly: parse a spec file, validate it against the registries,
//! and instantiate systems (one or many tenants) into [`Module`]s.
//!
//! ```ignore
//! let assembly = Assembly::from_file("config/assembly.yaml")?;
//! let report = assembly.validate();
//! assert!(report.is_ok());
//! let modules = assembly.instantiate("petverse", json!({ "slug": "petverse" }), &state)?;
//! let configures: Vec<Configure> = modules.into_iter().map(|m| m.configure()).collect();
//! ```

#![allow(clippy::result_large_err)]
//! (AssemblyError is intentionally returned by value across this module.)

mod build;
mod path;
mod spec;
mod validate;

pub use spec::{AssemblySpec, BranchSpecYaml, GateSpecYaml, ModuleSpec, RouteSpecYaml, SystemSpec};
pub use validate::{Report, SystemReport};

use std::path::Path;

use crate::{AppState, AssemblyError, Configure, Gate, HandlerRef, Module};

/// A parsed assembly spec, optionally remembering its source file for errors.
#[derive(Debug, Clone)]
pub struct Assembly {
    spec: AssemblySpec,
    file: Option<String>,
}

/// One resolved route, for `--print-routes`/CI inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRoute {
    pub system: String,
    pub module: String,
    pub method: String,
    pub path: String,
    pub handler: String,
}

fn gate_label(gate: &Gate) -> String {
    match gate {
        Gate::Named(name) => name.clone(),
        Gate::Always(true) => "always".into(),
        Gate::Always(false) => "never".into(),
        Gate::Sync(_) => "<sync>".into(),
        Gate::Test(_) => "<async>".into(),
        Gate::All(children) => format!("all({})", join_labels(children)),
        Gate::Any(children) => format!("any({})", join_labels(children)),
        Gate::Not(child) => format!("not({})", gate_label(child)),
        Gate::Xor(a, b) => format!("xor({}, {})", gate_label(a), gate_label(b)),
    }
}

fn join_labels(children: &[Gate]) -> String {
    children
        .iter()
        .map(gate_label)
        .collect::<Vec<_>>()
        .join(", ")
}

fn handler_label(route: &crate::Route) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(handler) = &route.handler {
        parts.push(match handler {
            HandlerRef::Name(name) => name.clone(),
            HandlerRef::Direct(_) => "<direct>".into(),
        });
    }
    for branch in &route.branches {
        let handler = match &branch.handler {
            HandlerRef::Name(name) => name.clone(),
            HandlerRef::Direct(_) => "<direct>".into(),
        };
        parts.push(format!("{}:{}", gate_label(&branch.when), handler));
    }
    if parts.is_empty() {
        "<none>".into()
    } else {
        parts.join(" | ")
    }
}

impl Assembly {
    /// Parse from a YAML string.
    pub fn from_yaml_str(yaml: &str) -> Result<Self, AssemblyError> {
        let spec = spec::parse(yaml)?;
        Ok(Self { spec, file: None })
    }

    /// Read and parse a YAML file, remembering the path for error context.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, AssemblyError> {
        let path = path.as_ref();
        let content = std::fs::read_to_string(path).map_err(|e| AssemblyError {
            file: Some(path.display().to_string()),
            system: None,
            module: None,
            route: None,
            field: "file",
            message: e.to_string(),
        })?;
        let mut assembly = Self::from_yaml_str(&content)?;
        assembly.file = Some(path.display().to_string());
        Ok(assembly)
    }

    pub fn spec(&self) -> &AssemblySpec {
        &self.spec
    }

    pub fn file(&self) -> Option<&str> {
        self.file.as_deref()
    }

    /// Validate every system against the live registries. Never panics and
    /// never touches the network/database.
    pub fn validate(&self) -> Report {
        validate::validate(&self.spec)
    }

    /// Instantiate one system as one tenant instance. `params` override the
    /// system's own `params` (instance wins).
    pub fn instantiate(
        &self,
        system: &str,
        params: serde_json::Value,
        state: &AppState,
    ) -> Result<Vec<Module>, AssemblyError> {
        build::instantiate(&self.spec, system, &params, state).map_err(|mut e| {
            if e.file.is_none() {
                e.file = self.file.clone();
            }
            e
        })
    }

    /// Instantiate every system using only its own declared params. Systems
    /// whose prefix still needs a param are an error: use [`Self::instantiate`]
    /// per tenant instead of silently skipping them.
    pub fn instantiate_static(&self, state: &AppState) -> Result<Vec<Module>, AssemblyError> {
        let mut out = Vec::new();
        for system_name in self.spec.systems.keys() {
            let system = &self.spec.systems[system_name];
            let prefix = system.prefix.as_deref().unwrap_or("");
            if prefix.contains("${") {
                // `instantiate` has no params here, so any placeholder in
                // the prefix can only come from the system's own params.
                let params = validate::merged_params(system.params.as_ref(), None);
                if path::resolve_placeholders(prefix, &params).is_err() {
                    return Err(AssemblyError {
                        file: self.file.clone(),
                        system: Some(system_name.clone()),
                        module: None,
                        route: None,
                        field: "placeholder",
                        message: format!(
                            "system \"{system_name}\" needs instance params, use instantiate()"
                        ),
                    });
                }
            }
            let mut modules = self.instantiate(system_name, serde_json::json!({}), state)?;
            out.append(&mut modules);
        }
        Ok(out)
    }

    /// [`Self::instantiate_static`] + `Module::configure` for each module.
    pub fn configure(&self, state: &AppState) -> Result<Vec<Configure>, AssemblyError> {
        let modules = self.instantiate_static(state)?;
        modules
            .into_iter()
            .map(|m| {
                m.try_configure().map_err(|mut e| {
                    if e.file.is_none() {
                        e.file = self.file.clone();
                    }
                    e
                })
            })
            .collect()
    }

    /// Resolve one system's routes to display rows (for CLIs). Uses the
    /// system's own params merged under `params`.
    pub fn describe(
        &self,
        system: &str,
        params: serde_json::Value,
    ) -> Result<Vec<ResolvedRoute>, AssemblyError> {
        let state = AppState::stateless();
        let modules = self.instantiate(system, params, &state)?;
        let mut out = Vec::new();
        for module in modules {
            for route in &module.routes {
                out.push(ResolvedRoute {
                    system: system.to_string(),
                    module: module.name.clone(),
                    method: route.method.as_str().to_string(),
                    path: route.path.clone(),
                    handler: handler_label(route),
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_yaml_str_empty_systems_is_error() {
        let err = Assembly::from_yaml_str("version: 1\nsystems: {}\n").unwrap_err();
        assert_eq!(err.field, "systems");
    }

    #[test]
    fn describe_unknown_system() {
        let a = Assembly::from_yaml_str("version: 1\nsystems:\n  s:\n    modules: []\n")
            .expect("parse");
        assert!(a.describe("nope", serde_json::json!({})).is_err());
    }
}
