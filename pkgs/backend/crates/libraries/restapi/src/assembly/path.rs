//! Placeholder substitution and path composition.
//!
//! Placeholders: `${name}` from instance params (string/number/bool),
//! `${env:NAME}` from the process environment. Any leftover `${...}` after
//! substitution is an error, so a template can never leak into a route.

use crate::AssemblyError;

fn placeholder_err(message: impl Into<String>) -> AssemblyError {
    AssemblyError {
        file: None,
        system: None,
        module: None,
        route: None,
        field: "placeholder",
        message: message.into(),
    }
}

/// Resolve every `${...}` placeholder in `input` against `params`.
pub fn resolve_placeholders(
    input: &str,
    params: &serde_json::Value,
) -> Result<String, AssemblyError> {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            return Err(placeholder_err(format!(
                "unterminated placeholder in \"{input}\""
            )));
        };
        let name = after[..end].trim();
        let value = if let Some(env_name) = name.strip_prefix("env:") {
            std::env::var(env_name).map_err(|_| {
                placeholder_err(format!(
                    "environment variable {env_name} is not set (in \"{input}\")"
                ))
            })?
        } else {
            let Some(obj) = params.as_object() else {
                return Err(placeholder_err(format!(
                    "placeholder ${{{name}}} but params is not an object (in \"{input}\")"
                )));
            };
            let Some(v) = obj.get(name) else {
                return Err(placeholder_err(format!(
                    "missing param \"{name}\" (in \"{input}\")"
                )));
            };
            match v {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Number(n) => n.to_string(),
                serde_json::Value::Bool(b) => b.to_string(),
                _ => {
                    return Err(placeholder_err(format!(
                        "param \"{name}\" must be a string, number or bool (in \"{input}\")"
                    )));
                }
            }
        };
        out.push_str(&value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);

    if out.contains("${") {
        return Err(placeholder_err(format!(
            "unresolved placeholder in \"{input}\""
        )));
    }
    Ok(out)
}

/// Compose `system_prefix + module_prefix + route_path` into a canonical
/// absolute path: `/`-joined, `//` collapsed, no trailing `/` except root.
///
/// The route segment itself must start with `/` (or be empty). `..`, `?`,
/// `#` and whitespace are rejected anywhere in the composed path.
pub fn compose_path(
    system_prefix: &str,
    module_prefix: &str,
    route_path: &str,
) -> Result<String, AssemblyError> {
    let path_err = |message: String| AssemblyError {
        file: None,
        system: None,
        module: None,
        route: None,
        field: "path",
        message,
    };

    for part in [system_prefix, module_prefix, route_path] {
        if part.chars().any(char::is_whitespace) {
            return Err(path_err(format!(
                "path segment \"{part}\" contains whitespace"
            )));
        }
        if part.contains('?') || part.contains('#') {
            return Err(path_err(format!(
                "path segment \"{part}\" contains '?' or '#'"
            )));
        }
        if part.split('/').any(|seg| seg == "..") {
            return Err(path_err(format!("path segment \"{part}\" contains \"..\"")));
        }
    }

    if !route_path.is_empty() && !route_path.starts_with('/') {
        return Err(path_err(format!(
            "route path \"{route_path}\" must start with '/'"
        )));
    }

    let joined = [system_prefix, module_prefix, route_path]
        .iter()
        .filter(|p| !p.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join("/");

    let mut segments: Vec<&str> = joined.split('/').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return Ok("/".into());
    }
    let _ = &mut segments;
    Ok(format!("/{}", segments.join("/")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compose_table() {
        assert_eq!(
            compose_path("/api/petverse", "", "/v1/health").unwrap(),
            "/api/petverse/v1/health"
        );
        assert_eq!(
            compose_path("/api/petverse", "/admin", "/v1/status").unwrap(),
            "/api/petverse/admin/v1/status"
        );
        assert_eq!(compose_path("", "", "/").unwrap(), "/");
        assert!(
            compose_path("/api", "", "v1/x").is_err(),
            "route must start with /"
        );
        assert!(
            compose_path("/api", "", "/../x").is_err(),
            ".. must be rejected"
        );
    }

    #[test]
    fn compose_collapses_slashes_and_trailing() {
        assert_eq!(
            compose_path("/api/", "/admin/", "/v1/status/").unwrap(),
            "/api/admin/v1/status"
        );
        assert!(compose_path("/api", "", "/v1/x?y=1").is_err());
        assert!(compose_path("/api", "", "/v1/x y").is_err());
    }

    #[test]
    fn placeholders_from_params_and_env() {
        let params = json!({ "slug": "petverse", "n": 42, "flag": true });
        assert_eq!(
            resolve_placeholders("/api/${slug}", &params).unwrap(),
            "/api/petverse"
        );
        assert_eq!(
            resolve_placeholders("/x/${n}/${flag}", &params).unwrap(),
            "/x/42/true"
        );

        let err = resolve_placeholders("/api/${missing}", &params).unwrap_err();
        assert_eq!(err.field, "placeholder");

        // SAFETY: this test binary owns the variable for its duration.
        unsafe { std::env::set_var("ASSEMBLY_TEST_VAR", "from-env") };
        assert_eq!(
            resolve_placeholders("/${env:ASSEMBLY_TEST_VAR}", &json!({})).unwrap(),
            "/from-env"
        );
        unsafe { std::env::remove_var("ASSEMBLY_TEST_VAR") };
        assert!(resolve_placeholders("/${env:ASSEMBLY_TEST_VAR}", &json!({})).is_err());
    }

    #[test]
    fn placeholder_leftover_is_error() {
        // Nested/unterminated constructs must never reach a route.
        assert!(resolve_placeholders("/api/${slug", &json!({ "slug": "a" })).is_err());
        assert!(resolve_placeholders("/api/${}", &json!({})).is_err());
    }
}
