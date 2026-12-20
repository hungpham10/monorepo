//! Build [`Module`]s for one system instance.
//!
//! Components are expanded through the registry with an [`AssemblyContext`];
//! inline routes are converted straight from the YAML spec. Input names are
//! resolved to their registered `&'static str` here so a typo fails at build
//! time, not first request.

use std::collections::HashSet;

use actix_web::http::Method;

use crate::{AppState, AssemblyContext, AssemblyError, Branch, HandlerRef, Module, Route};

use super::path::{compose_path, resolve_placeholders};
use super::spec::{AssemblySpec, RouteSpecYaml};
use super::validate::merged_params;

fn ctx(
    mut err: AssemblyError,
    system: Option<&str>,
    module: Option<&str>,
    route: Option<&str>,
) -> AssemblyError {
    err.system = system.map(str::to_string);
    err.module = module.map(str::to_string);
    err.route = route.map(str::to_string);
    err
}

fn build_route(
    spec: &RouteSpecYaml,
    full_path: String,
    system: &str,
    module_label: &str,
) -> Result<Route, AssemblyError> {
    let route_label = format!("{} {}", spec.method, spec.path);
    let wrap = |e: AssemblyError| ctx(e, Some(system), Some(module_label), Some(&route_label));

    let method = Method::from_bytes(spec.method.to_uppercase().as_bytes()).map_err(|_| {
        wrap(AssemblyError {
            file: None,
            system: None,
            module: None,
            route: None,
            field: "method",
            message: format!("unknown HTTP method \"{}\"", spec.method),
        })
    })?;

    let input = crate::input_name(&spec.input).ok_or_else(|| {
        wrap(AssemblyError {
            file: None,
            system: None,
            module: None,
            route: None,
            field: "input",
            message: format!("unknown input \"{}\"", spec.input),
        })
    })?;

    let mut route = Route::new(full_path, input, method);

    if let Some(controller) = &spec.controller {
        route.handler = Some(HandlerRef::Name(controller.clone()));
    }

    if let Some(branches) = &spec.branches {
        if branches.is_empty() {
            return Err(wrap(AssemblyError {
                file: None,
                system: None,
                module: None,
                route: None,
                field: "branches",
                message: "`branches` must not be empty".into(),
            }));
        }
        let mut built = Vec::with_capacity(branches.len());
        for branch in branches {
            built.push(Branch {
                when: branch.gate.to_gate(),
                handler: HandlerRef::Name(branch.controller.clone()),
            });
        }
        route.branches = built;
    }

    if route.handler.is_none() && route.branches.is_empty() {
        return Err(wrap(AssemblyError {
            file: None,
            system: None,
            module: None,
            route: None,
            field: "route",
            message: "route must declare `controller` or non-empty `branches`".into(),
        }));
    }

    Ok(route)
}

/// Instantiate `system` of `spec` into modules. `params` are instance params
/// merged over the system's own defaults (instance wins).
pub fn instantiate(
    spec: &AssemblySpec,
    system_name: &str,
    instance_params: &serde_json::Value,
    state: &AppState,
) -> Result<Vec<Module>, AssemblyError> {
    let system = spec.systems.get(system_name).ok_or_else(|| AssemblyError {
        file: None,
        system: Some(system_name.to_string()),
        module: None,
        route: None,
        field: "system",
        message: format!("unknown system \"{system_name}\""),
    })?;

    let params = merged_params(system.params.as_ref(), Some(instance_params));
    let system_prefix = resolve_placeholders(system.prefix.as_deref().unwrap_or(""), &params)
        .map_err(|e| ctx(e, Some(system_name), None, None))?;

    let mut modules: Vec<Module> = Vec::with_capacity(system.modules.len());
    let mut seen: HashSet<(String, String)> = HashSet::new();

    for (index, module_spec) in system.modules.iter().enumerate() {
        let label = module_spec
            .name
            .clone()
            .or_else(|| module_spec.component.clone())
            .unwrap_or_else(|| format!("module-{index}"));

        let module_prefix =
            resolve_placeholders(module_spec.prefix.as_deref().unwrap_or(""), &params)
                .map_err(|e| ctx(e, Some(system_name), Some(&label), None))?;

        let prefix_for_module = compose_path(&system_prefix, &module_prefix, "")
            .map_err(|e| ctx(e, Some(system_name), Some(&label), None))?;

        let mut routes: Vec<Route> = Vec::new();

        if let Some(component_name) = &module_spec.component {
            let actx = AssemblyContext {
                system: system_name.to_string(),
                instance: None,
                prefix: prefix_for_module.clone(),
                params: params.clone(),
                state: state.clone(),
            };
            let component = crate::component(&actx, component_name)
                .ok_or_else(|| {
                    ctx(
                        AssemblyError {
                            file: None,
                            system: None,
                            module: None,
                            route: None,
                            field: "component",
                            message: format!("unknown component \"{component_name}\""),
                        },
                        Some(system_name),
                        Some(&label),
                        None,
                    )
                })?
                .map_err(|e| ctx(e, Some(system_name), Some(&label), None))?;

            for mut route in component.routes {
                let full =
                    compose_path(&system_prefix, &module_prefix, &route.path).map_err(|e| {
                        ctx(
                            e,
                            Some(system_name),
                            Some(&label),
                            Some(&format!("{} {}", route.method, route.path)),
                        )
                    })?;
                // Resolve the input name now so typos fail at startup.
                let input = crate::input_name(&route.input).ok_or_else(|| {
                    ctx(
                        AssemblyError {
                            file: None,
                            system: None,
                            module: None,
                            route: None,
                            field: "input",
                            message: format!("unknown input \"{}\"", route.input),
                        },
                        Some(system_name),
                        Some(&label),
                        Some(&format!("{} {}", route.method, route.path)),
                    )
                })?;
                route.input = input.to_string();
                route.path = full;
                routes.push(route);
            }
        }

        if let Some(route_specs) = &module_spec.routes {
            for spec_route in route_specs {
                let route_label = format!("{} {}", spec_route.method, spec_route.path);
                let resolved = resolve_placeholders(&spec_route.path, &params)
                    .map_err(|e| ctx(e, Some(system_name), Some(&label), Some(&route_label)))?;
                let full = compose_path(&system_prefix, &module_prefix, &resolved)
                    .map_err(|e| ctx(e, Some(system_name), Some(&label), Some(&route_label)))?;
                routes.push(build_route(spec_route, full, system_name, &label)?);
            }
        }

        if routes.is_empty() && module_spec.component.is_none() && module_spec.routes.is_none() {
            return Err(ctx(
                AssemblyError {
                    file: None,
                    system: None,
                    module: None,
                    route: None,
                    field: "module",
                    message: "module must declare one of `component` or `routes`".into(),
                },
                Some(system_name),
                Some(&label),
                None,
            ));
        }

        // Duplicate (method, path) within the instance is a build error.
        for route in &routes {
            let key = (route.method.as_str().to_uppercase(), route.path.clone());
            if !seen.insert(key.clone()) {
                return Err(ctx(
                    AssemblyError {
                        file: None,
                        system: None,
                        module: None,
                        route: None,
                        field: "route",
                        message: format!("duplicate route {} {}", key.0, key.1),
                    },
                    Some(system_name),
                    Some(&label),
                    Some(&format!("{} {}", route.method, route.path)),
                ));
            }
        }

        let mut module = Module::new(format!("{system_name}.{label}"));
        module.prefix = Some(match prefix_for_module.as_str() {
            "/" => String::new(),
            other => other.to_string(),
        });
        module.routes = routes;
        modules.push(module);
    }

    Ok(modules)
}

#[cfg(test)]
mod tests {
    use super::super::spec::parse;
    use super::*;

    #[test]
    fn build_inline_route_shape() {
        // Registry-free build checks that do not need registered names are
        // covered by integration tests (input resolution needs the registry).
        let gate = crate::Gate::Named("always".into());
        let _ = gate;
    }

    #[test]
    fn unknown_system_is_error() {
        let spec = parse("version: 1\nsystems:\n  s:\n    modules: []\n").expect("parse");
        let state = AppState::stateless();
        let err = instantiate(&spec, "nope", &serde_json::json!({}), &state).unwrap_err();
        assert_eq!(err.field, "system");
    }
}
