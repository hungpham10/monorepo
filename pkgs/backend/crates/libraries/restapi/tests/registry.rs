use library_restapi::{Input, ParseError, parse_data};

#[derive(Debug, serde::Deserialize)]
#[allow(dead_code)]
struct CreateUser {
    name: String,
    email: String,
}

#[library_typetag::register]
impl Input for CreateUser {
    fn check(&self) -> Result<(), Vec<library_restapi::FieldError>> {
        Ok(())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[derive(Debug, serde::Deserialize)]
#[allow(dead_code)]
struct CreateOrder {
    id: u64,
}

#[library_typetag::register(name = "order.create")]
impl Input for CreateOrder {
    fn check(&self) -> Result<(), Vec<library_restapi::FieldError>> {
        Ok(())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[test]
fn parses_by_config_name() {
    let user = parse_data("CreateUser", br#"{"name":"ada","email":"ada@example.com"}"#)
        .expect("registered name resolves");
    assert!(user.check().is_ok());

    let order = parse_data("order.create", br#"{"id":7}"#).expect("explicit name resolves");
    assert!(order.check().is_ok());
}

#[test]
fn introspection_lists_registered_inputs() {
    let names = library_restapi::input_names();
    assert!(names.contains(&"CreateUser"));
    assert!(names.contains(&"order.create"));
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);
    assert!(library_restapi::input_contains("CreateUser"));
    assert!(!library_restapi::input_contains("Nope"));
}

#[test]
fn rejects_unknown_name() {
    let error = parse_data("Nope", br#"{"name":"ada"}"#)
        .err()
        .expect("must fail");
    assert!(matches!(error, ParseError::UnknownType(name) if name == "Nope"));
}

#[test]
fn rejects_bad_body_without_tag() {
    let error = parse_data("CreateUser", br#"{"name":"ada"}"#)
        .err()
        .expect("missing field");
    assert!(matches!(error, ParseError::SerdeJson(_)));
    assert!(error.to_string().contains("email"));
}

#[test]
fn body_has_no_type_field() {
    // The config name selects the type; the payload stays untagged.
    let user = parse_data("CreateUser", br#"{"name":"ada","email":"ada@example.com"}"#)
        .expect("untagged body parses");
    assert!(matches!(user, _));
}
