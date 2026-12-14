//! GraphQL transport envelope for the dispatcher (`Input`/`Output` over
//! a POST body carrying a GraphQL document).
//!
//! Only the serde-shaped envelope lives here: `variables` stays a raw
//! `serde_json::Value` so this module needs no `async-graphql`
//! dependency — converting variables is the schema owner's job (e.g.
//! `storefront::schema::variables_from_json`). Any feature can expose a
//! GraphQL surface by registering its schema against [`GraphqlRequest`]
//! without depending on another feature crate. Errors still return HTTP
//! 200 with `errors` (GraphQL convention); only a malformed envelope
//! fails `check()`.

use serde::{Deserialize, Serialize};

use crate::{FieldError, Input, Output};

/// GraphQL POST body.
#[derive(Debug, Deserialize)]
pub struct GraphqlRequest {
    pub query: String,
    #[serde(default)]
    pub variables: Option<serde_json::Value>,
    #[serde(default, rename = "operationName")]
    pub operation_name: Option<String>,
}

#[library_typetag::register(name = "GraphqlRequest")]
impl Input for GraphqlRequest {
    fn check(&self) -> Result<(), Vec<FieldError>> {
        if self.query.trim().is_empty() {
            return Err(vec![FieldError {
                field: "query",
                message: "required",
            }]);
        }
        Ok(())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Serializes as the raw GraphQL response value; carries `X-Data-Version` /
/// `ETag` headers when a snapshot version is known, plus `X-Api-Version`
/// when the caller supplies one (path versioning,
/// `docs/architecture.md §4`).
#[derive(Debug)]
pub struct GraphqlOutput {
    pub value: serde_json::Value,
    pub data_version: Option<String>,
    pub api_version: Option<String>,
}

impl Serialize for GraphqlOutput {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.value.serialize(serializer)
    }
}

impl Output for GraphqlOutput {
    fn extra_headers(
        &self,
    ) -> Vec<(
        actix_web::http::header::HeaderName,
        actix_web::http::header::HeaderValue,
    )> {
        let mut headers = Vec::new();
        if let Some(v) = &self.data_version {
            headers.push((
                actix_web::http::header::HeaderName::from_static("cache-control"),
                actix_web::http::header::HeaderValue::from_static("no-store"),
            ));
            headers.push((
                actix_web::http::header::HeaderName::from_static("x-data-version"),
                actix_web::http::header::HeaderValue::from_str(v)
                    .unwrap_or(actix_web::http::header::HeaderValue::from_static("")),
            ));
            headers.push((
                actix_web::http::header::HeaderName::from_static("etag"),
                actix_web::http::header::HeaderValue::from_str(&format!("\"{v}\""))
                    .unwrap_or(actix_web::http::header::HeaderValue::from_static("")),
            ));
        }
        if let Some(v) = &self.api_version {
            headers.push((
                actix_web::http::header::HeaderName::from_static("x-api-version"),
                actix_web::http::header::HeaderValue::from_str(v)
                    .unwrap_or(actix_web::http::header::HeaderValue::from_static("")),
            ));
        }
        headers
    }
}
