//! Registry + shape + duplicate validation.
//!
//! Errors are collected, not raised on the first failure, so a broken YAML
//! file reports everything wrong with it in one pass. Each error carries
//! `system/module/route` context.

use std::collections::{HashMap, HashSet};

use actix_web::http::Method;

use crate::AssemblyError;

use super::path::{compose_path, resolve_placeholders};
use super::spec::{AssemblySpec, ModuleSpec, RouteSpecYaml};

/// Validation outcome. `is_ok()` when no system collected an error.
#[derive(Debug, Default)]
pub struct Report {
    pub systems: Vec<SystemReport>,
    pub warnings: Vec<AssemblyError>,
}

/// Errors for one system.
#[derive(Debug)]
pub struct SystemReport {
    pub name: String,
    pub errors: Vec<AssemblyError>,
}

impl Report {
    pub fn is_ok(&self) -> bool {
        self.systems.iter().all(|s| s.errors.is_empty())
    }

    /// Total number of errors across all systems.
    pub fn error_count(&self) -> usize {
        self.systems.iter().map(|s| s.errors.len()).sum()
    }

    /// All errors, grouped by system in spec order.
    pub fn all_errors(&self) -> impl Iterator<Item = &AssemblyError> {
        self.systems.iter().flat_map(|s| s.errors.iter())
    }
}

fn ctx(
    mut err: AssemblyError,
    system: &str,
    module: Option<&str>,
    route: Option<&str>,
) -> AssemblyError {
    err.system = Some(system.to_string());
    if module.is_some() {
        err.module = module.map(str::to_string);
    }
    if route.is_some() {
        err.route = route.map(str::to_string);
    }
    err
}

fn err(field: &'static str, message: impl Into<String>) -> AssemblyError {
    AssemblyError {
        file: None,
        system: None,
        module: None,
        route: None,
        field,
        message: message.into(),
    }
}

/// Merge `system.params` with `overrides` (override wins). Shared by
/// validate/build so both see the same effective params.
pub(crate) fn merged_params(
    system_params: Option<&serde_json::Value>,
    overrides: Option<&serde_json::Value>,
) -> serde_json::Value {
    let mut merged = serde_json::Map::new();
    for value in [system_params, overrides].into_iter().flatten() {
        if let Some(obj) = value.as_object() {
            for (k, v) in obj {
                merged.insert(k.clone(), v.clone());
            }
        }
    }
    serde_json::Value::Object(merged)
}

fn check_route_names(
    route: &RouteSpecYaml,
    route_label: &str,
    system: &str,
    module: Option<&str>,
    handlers: &HashSet<&'static str>,
    gates: &HashSet<&'static str>,
    errors: &mut Vec<AssemblyError>,
) {
    // input
    if !crate::input_contains(&route.input) {
        errors.push(ctx(
            err("input", format!("unknown input \"{}\"", route.input)),
            system,
            module,
            Some(route_label),
        ));
    }

    // shape: exactly one of controller / branches
    let has_controller = route.controller.is_some();
    let has_branches = route.branches.is_some();
    if has_controller == has_branches {
        errors.push(ctx(
            err(
                "route",
                "route must declare exactly one of `controller` or `branches`",
            ),
            system,
            module,
            Some(route_label),
        ));
        return;
    }

    if let Some(controller) = &route.controller
        && !handlers.contains(controller.as_str())
    {
        errors.push(ctx(
            err("controller", format!("unknown controller \"{controller}\"")),
            system,
            module,
            Some(route_label),
        ));
    }

    if let Some(branches) = &route.branches {
        if branches.is_empty() {
            errors.push(ctx(
                err("branches", "`branches` must not be empty"),
                system,
                module,
                Some(route_label),
            ));
            return;
        }
        for branch in branches {
            let mut names = Vec::new();
            branch.gate.names(&mut names);
            for name in &names {
                if name != "always" && name != "never" && !gates.contains(name.as_str()) {
                    errors.push(ctx(
                        err("gate", format!("unknown gate \"{name}\"")),
                        system,
                        module,
                        Some(route_label),
                    ));
                }
            }
            if !handlers.contains(branch.controller.as_str()) {
                errors.push(ctx(
                    err(
                        "controller",
                        format!("unknown controller \"{}", branch.controller),
                    ),
                    system,
                    module,
                    Some(route_label),
                ));
            }
        }
    }
}

fn validate_module_shape(
    module: &ModuleSpec,
    components: &HashSet<&'static str>,
    system: &str,
    module_label: &str,
    errors: &mut Vec<AssemblyError>,
) {
    let has_component = module.component.is_some();
    let has_routes = module.routes.is_some();
    if has_component && has_routes {
        errors.push(ctx(
            err(
                "module",
                "module must not declare both `component` and `routes`",
            ),
            system,
            Some(module_label),
            None,
        ));
    } else if !has_component && !has_routes {
        errors.push(ctx(
            err(
                "module",
                "module must declare one of `component` or `routes`",
            ),
            system,
            Some(module_label),
            None,
        ));
    }
    if let Some(component) = &module.component
        && !components.contains(component.as_str())
    {
        errors.push(ctx(
            err("component", format!("unknown component \"{component}\"")),
            system,
            Some(module_label),
            None,
        ));
    }
}

/// Validate a whole [`AssemblySpec`] against the live registries.
pub fn validate(spec: &AssemblySpec) -> Report {
    let handlers: HashSet<&'static str> = crate::handler_names().into_iter().collect();
    let gates: HashSet<&'static str> = crate::gate_names().into_iter().collect();
    let components: HashSet<&'static str> = crate::component_names().into_iter().collect();

    let mut report = Report::default();

    for (system_name, system) in &spec.systems {
        let mut errors: Vec<AssemblyError> = Vec::new();
        let params = merged_params(system.params.as_ref(), None);

        // Resolve the system prefix once; failures are reported but route
        // name/shape checks still run below.
        let system_prefix_raw = system.prefix.as_deref().unwrap_or("");
        let system_prefix = match resolve_placeholders(system_prefix_raw, &params) {
            Ok(p) => Some(p),
            Err(e) => {
                errors.push(ctx(e, system_name, None, None));
                None
            }
        };

        // (method, full_path) seen in this system/instance.
        let mut seen: HashMap<(String, String), String> = HashMap::new();

        for (index, module) in system.modules.iter().enumerate() {
            let module_label = module
                .name
                .clone()
                .or_else(|| module.component.clone())
                .unwrap_or_else(|| format!("module-{index}"));

            validate_module_shape(module, &components, system_name, &module_label, &mut errors);

            let Some(routes) = &module.routes else {
                continue;
            };

            let module_prefix_raw = module.prefix.as_deref().unwrap_or("");
            let module_prefix = match resolve_placeholders(module_prefix_raw, &params) {
                Ok(p) => Some(p),
                Err(e) => {
                    errors.push(ctx(e, system_name, Some(&module_label), None));
                    None
                }
            };

            for route in routes {
                let route_label = format!("{} {}", route.method, route.path);

                check_route_names(
                    route,
                    &route_label,
                    system_name,
                    Some(&module_label),
                    &handlers,
                    &gates,
                    &mut errors,
                );

                // Method must parse.
                if Method::from_bytes(route.method.to_uppercase().as_bytes()).is_err() {
                    errors.push(ctx(
                        err(
                            "method",
                            format!("unknown HTTP method \"{}\"", route.method),
                        ),
                        system_name,
                        Some(&module_label),
                        Some(&route_label),
                    ));
                    continue;
                }

                // Duplicate detection needs a resolvable full path.
                let (Some(sys_pfx), Some(mod_pfx)) = (&system_prefix, &module_prefix) else {
                    continue;
                };
                let route_path = match resolve_placeholders(&route.path, &params) {
                    Ok(p) => p,
                    Err(e) => {
                        errors.push(ctx(e, system_name, Some(&module_label), Some(&route_label)));
                        continue;
                    }
                };
                match compose_path(sys_pfx, mod_pfx, &route_path) {
                    Ok(full) => {
                        let key = (route.method.to_uppercase(), full.clone());
                        if let Some(prev) = seen.get(&key) {
                            errors.push(ctx(
                                err(
                                    "route",
                                    format!(
                                        "duplicate route {} {} (also in module \"{prev}\")",
                                        key.0, key.1
                                    ),
                                ),
                                system_name,
                                Some(&module_label),
                                Some(&route_label),
                            ));
                        } else {
                            seen.insert(key, module_label.clone());
                        }
                    }
                    Err(e) => {
                        errors.push(ctx(e, system_name, Some(&module_label), Some(&route_label)))
                    }
                }
            }
        }

        report.systems.push(SystemReport {
            name: system_name.clone(),
            errors,
        });
    }

    report
}
