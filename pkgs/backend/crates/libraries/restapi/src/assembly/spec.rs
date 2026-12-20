//! YAML assembly specification (`AssemblySpec`).
//!
//! The YAML file is read only at startup. Routes built from it are static:
//! adding a tenant means editing the file and restarting.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::AssemblyError;
use crate::Gate;

/// One file: `version` + named systems.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssemblySpec {
    pub version: u32,
    pub systems: BTreeMap<String, SystemSpec>,
}

/// A system template. `prefix`/`params` may carry `${name}` placeholders,
/// resolved per instance at `instantiate` time.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemSpec {
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub params: Option<serde_json::Value>,
    #[serde(default)]
    pub modules: Vec<ModuleSpec>,
}

/// One module of a system: either a named `component` or inline `routes`,
/// never both.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleSpec {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub component: Option<String>,
    #[serde(default)]
    pub routes: Option<Vec<RouteSpecYaml>>,
}

/// Inline route. Exactly one of `controller` / `branches` must be present.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteSpecYaml {
    pub method: String,
    pub path: String,
    pub input: String,
    #[serde(default)]
    pub controller: Option<String>,
    #[serde(default)]
    pub branches: Option<Vec<BranchSpecYaml>>,
}

/// One conditional branch of a route.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchSpecYaml {
    pub gate: GateSpecYaml,
    pub controller: String,
}

/// Gate expression in YAML: a bare name, or a single-key combinator object.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum GateSpecYaml {
    Named(String),
    All { all: Vec<GateSpecYaml> },
    Any { any: Vec<GateSpecYaml> },
    Not { not: Box<GateSpecYaml> },
    Xor { xor: [Box<GateSpecYaml>; 2] },
}

impl GateSpecYaml {
    /// Convert to the runtime gate tree (names resolved later).
    pub fn to_gate(&self) -> Gate {
        match self {
            GateSpecYaml::Named(name) => Gate::Named(name.clone()),
            GateSpecYaml::All { all } => Gate::all(all.iter().map(|g| g.to_gate()).collect()),
            GateSpecYaml::Any { any } => Gate::any(any.iter().map(|g| g.to_gate()).collect()),
            GateSpecYaml::Not { not } => Gate::not(not.to_gate()),
            GateSpecYaml::Xor { xor } => Gate::xor(xor[0].to_gate(), xor[1].to_gate()),
        }
    }

    /// Every named gate referenced anywhere in this expression.
    pub fn names(&self, out: &mut Vec<String>) {
        match self {
            GateSpecYaml::Named(name) => out.push(name.clone()),
            GateSpecYaml::All { all } => {
                for child in all {
                    child.names(out);
                }
            }
            GateSpecYaml::Any { any } => {
                for child in any {
                    child.names(out);
                }
            }
            GateSpecYaml::Not { not } => not.names(out),
            GateSpecYaml::Xor { xor } => {
                xor[0].names(out);
                xor[1].names(out);
            }
        }
    }
}

/// Parse YAML into an [`AssemblySpec`], checking the format version.
pub fn parse(yaml: &str) -> Result<AssemblySpec, AssemblyError> {
    let spec: AssemblySpec = serde_yaml::from_str(yaml).map_err(|e| AssemblyError {
        file: None,
        system: None,
        module: None,
        route: None,
        field: "yaml",
        message: e.to_string(),
    })?;

    if spec.version != 1 {
        return Err(AssemblyError {
            file: None,
            system: None,
            module: None,
            route: None,
            field: "version",
            message: format!("unsupported assembly version {}, expected 1", spec.version),
        });
    }

    if spec.systems.is_empty() {
        return Err(AssemblyError {
            file: None,
            system: None,
            module: None,
            route: None,
            field: "systems",
            message: "assembly must declare at least one system".into(),
        });
    }

    Ok(spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_valid() {
        let yaml = r#"
version: 1
systems:
  petverse:
    prefix: /api/${slug}
    params: { slug: petverse }
    modules:
      - name: public
        routes:
          - method: GET
            path: /v1/health
            input: PingInput
            controller: data.health
"#;
        let spec = parse(yaml).expect("valid fixture parses");
        assert_eq!(spec.version, 1);
        let system = spec.systems.get("petverse").expect("petverse system");
        assert_eq!(system.modules.len(), 1);
    }

    #[test]
    fn parse_wrong_version() {
        let err = parse("version: 2\nsystems:\n  s:\n    modules: []\n").unwrap_err();
        assert_eq!(err.field, "version");
    }

    #[test]
    fn parse_unknown_field_is_rejected() {
        let yaml = "version: 1\nsystems:\n  s:\n    typo_field: x\n    modules: []\n";
        let err = parse(yaml).unwrap_err();
        assert_eq!(err.field, "yaml");
        assert!(
            err.message.contains("typo_field"),
            "message: {}",
            err.message
        );
    }

    #[test]
    fn parse_bad_yaml() {
        let err = parse("version: [unclosed").unwrap_err();
        assert_eq!(err.field, "yaml");
    }
}
