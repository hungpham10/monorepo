//! `GraphqlRequest` input + JSON output for the dispatcher.

use std::any::Any;

use library_restapi::{FieldError, Input, Output};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// GraphQL POST body. Errors still return HTTP 200 with `errors` (GraphQL
/// convention); only a malformed envelope fails `check()`.
#[derive(Debug, Deserialize)]
pub struct GraphqlRequest {
    pub query: String,
    #[serde(default)]
    pub variables: Option<Value>,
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

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Serializes as the raw GraphQL response value; carries `X-Data-Version` /
/// `ETag` headers when a snapshot version is known (M2.2), plus
/// `X-Api-Version` when the caller supplies one (path versioning,
/// `docs/architecture.md §4`).
#[derive(Debug)]
pub struct GraphqlOutput {
    pub value: Value,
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
