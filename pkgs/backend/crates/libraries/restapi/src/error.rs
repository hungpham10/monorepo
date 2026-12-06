use std::error::Error as StdError;
use std::fmt;

use actix_web::ResponseError;
use library_typetag::ParseError;

/// API-level error returned by controllers and the framework.
#[derive(Debug)]
pub struct ApiError {
    pub status: actix_web::http::StatusCode,
    pub message: String,
    pub headers: Vec<(
        actix_web::http::header::HeaderName,
        actix_web::http::header::HeaderValue,
    )>,
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.status.as_u16(), self.message)
    }
}

impl StdError for ApiError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        None
    }
}

impl ResponseError for ApiError {
    fn status_code(&self) -> actix_web::http::StatusCode {
        self.status
    }

    fn error_response(&self) -> actix_web::HttpResponse {
        let mut builder = actix_web::HttpResponse::build(self.status);
        builder.content_type("application/json");
        for (name, value) in &self.headers {
            builder.insert_header((name.clone(), value.clone()));
        }
        builder.json(serde_json::json!({ "error": self.message }))
    }
}

impl ApiError {
    pub fn new(status: actix_web::http::StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            headers: Vec::new(),
        }
    }

    pub fn with_header(
        mut self,
        name: actix_web::http::header::HeaderName,
        value: actix_web::http::header::HeaderValue,
    ) -> Self {
        self.headers.push((name, value));
        self
    }

    pub fn retry_after(self, seconds: u64) -> Self {
        let value = actix_web::http::header::HeaderValue::from_str(&seconds.to_string());
        match value {
            Ok(value) => self.with_header(actix_web::http::header::RETRY_AFTER, value),
            Err(_) => self,
        }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(actix_web::http::StatusCode::BAD_REQUEST, message)
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(actix_web::http::StatusCode::UNPROCESSABLE_ENTITY, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(actix_web::http::StatusCode::NOT_FOUND, message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(actix_web::http::StatusCode::FORBIDDEN, message)
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(actix_web::http::StatusCode::UNAUTHORIZED, message)
    }

    pub fn too_many_requests(message: impl Into<String>) -> Self {
        Self::new(actix_web::http::StatusCode::TOO_MANY_REQUESTS, message)
    }

    pub fn service_unavailable(message: impl Into<String>) -> Self {
        Self::new(actix_web::http::StatusCode::SERVICE_UNAVAILABLE, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR, message)
    }
}

impl From<ParseError> for ApiError {
    fn from(error: ParseError) -> Self {
        match error {
            ParseError::UnknownType(name) => {
                ApiError::bad_request(format!("unknown input type: {name}"))
            }
            ParseError::SerdeJson(error) => ApiError::bad_request(error.to_string()),
            ParseError::SerdeQuery(error) => ApiError::bad_request(error.to_string()),
        }
    }
}

impl From<crate::input::FieldError> for ApiError {
    fn from(error: crate::input::FieldError) -> Self {
        ApiError::validation(format!("{}: {}", error.field, error.message))
    }
}

impl From<Vec<crate::input::FieldError>> for ApiError {
    fn from(errors: Vec<crate::input::FieldError>) -> Self {
        let message = errors
            .into_iter()
            .map(|e| format!("{}: {}", e.field, e.message))
            .collect::<Vec<_>>()
            .join(", ");
        ApiError::validation(message)
    }
}
