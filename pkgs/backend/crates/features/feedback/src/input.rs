//! `POST /api/<slug>/v1/feedback` input (registered as `"FeedbackInput"`).

use std::any::Any;

use library_restapi::{FieldError, Input};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct FeedbackInput {
    pub message: String,
    #[serde(default)]
    pub product_name: Option<String>,
}

#[library_typetag::register(name = "FeedbackInput")]
impl Input for FeedbackInput {
    fn check(&self) -> Result<(), Vec<FieldError>> {
        let mut errors = Vec::new();
        if self.message.trim().is_empty() {
            errors.push(FieldError {
                field: "message",
                message: "required",
            });
        } else if self.message.chars().count() > 2000 {
            errors.push(FieldError {
                field: "message",
                message: "too long (max 2000 chars)",
            });
        }
        if let Some(name) = &self.product_name
            && name.chars().count() > 200
        {
            errors.push(FieldError {
                field: "product_name",
                message: "too long (max 200 chars)",
            });
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(message: &str, product_name: Option<&str>) -> FeedbackInput {
        FeedbackInput {
            message: message.to_string(),
            product_name: product_name.map(str::to_string),
        }
    }

    #[test]
    fn accepts_valid_input() {
        assert!(input("hay", Some("Royal Canin")).check().is_ok());
        assert!(input("hay", None).check().is_ok());
    }

    #[test]
    fn rejects_blank_and_overlong_message() {
        assert!(input("  ", None).check().is_err());
        let long = "x".repeat(2001);
        assert!(input(&long, None).check().is_err());
    }

    #[test]
    fn rejects_overlong_product_name() {
        let long = "x".repeat(201);
        let errors = input("ok", Some(&long)).check().expect_err("expect err");
        assert_eq!(errors[0].field, "product_name");
    }
}
