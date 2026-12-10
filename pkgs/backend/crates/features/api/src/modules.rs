//! Per-tenant public routes: `GET /api/<slug>/v1/health`,
//! `POST /api/<slug>/v1/feedback`.
//!
//! Handlers are built per slug and capture the slug + `TenantRuntime`
//! directly — the slug never comes from the request body or path params, so
//! a crafted request cannot cross tenants.

use std::any::Any;
use std::path::PathBuf;
use std::sync::Arc;

use actix_web::http::Method;
use library_restapi::{
    ApiError, HandlerRef, Input, Module, Output, Route, downcast, handler_fn,
};
use serde::{Deserialize, Serialize};

use data::{TenantRuntime, TenantStatus};

/// Health route input (no fields; registered as `"EmptyInput"`).
#[derive(Debug, Deserialize)]
pub struct EmptyInput {}

#[library_typetag::register(name = "EmptyInput")]
impl Input for EmptyInput {
    fn check(&self) -> Result<(), Vec<library_restapi::FieldError>> {
        Ok(())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Serialize)]
pub struct HealthOutput {
    pub status: &'static str,
    pub data_version: String,
    pub last_refresh: String,
}

impl Output for HealthOutput {}

#[derive(Debug, Serialize)]
pub struct FeedbackAckOutput {
    pub status: &'static str,
    pub slug: String,
}

impl Output for FeedbackAckOutput {}

/// Build the public module for one tenant slug.
pub fn tenant_module(slug: &str, runtime: Arc<TenantRuntime>, data_dir: PathBuf) -> Module {
    let health_runtime = runtime.clone();
    let health = handler_fn(move |_state, input| {
        let _ = downcast::<EmptyInput>(input.as_ref()).expect("input is EmptyInput");
        let runtime = health_runtime.clone();
        Box::pin(async move {
            match runtime.status() {
                TenantStatus::Ready {
                    data_version,
                    last_refresh,
                } => Ok(Box::new(HealthOutput {
                    status: "ok",
                    data_version,
                    last_refresh,
                }) as Box<dyn Output>),
                TenantStatus::NotReady => Err(
                    ApiError::service_unavailable("snapshot not ready").retry_after(5),
                ),
            }
        })
    });

    let feedback_slug = slug.to_string();
    let feedback_dir = data_dir.clone();
    let feedback = handler_fn(move |_state, input| {
        let input = downcast::<feedback::FeedbackInput>(input.as_ref())
            .expect("input is FeedbackInput");
        let value = feedback::FeedbackInput {
            message: input.message.clone(),
            product_name: input.product_name.clone(),
        };
        let slug = feedback_slug.clone();
        let dir = feedback_dir.clone();
        Box::pin(async move {
            feedback::append(&dir, &slug, &value)
                .map_err(|e| ApiError::internal(e.to_string()))?;
            Ok(Box::new(FeedbackAckOutput {
                status: "accepted",
                slug,
            }) as Box<dyn Output>)
        })
    });

    Module::new(format!("tenant-{slug}"))
        .route(
            Route::new(
                format!("/api/{slug}/v1/health"),
                "EmptyInput",
                Method::GET,
            )
            .default_branch(HandlerRef::Direct(health)),
        )
        .route(
            Route::new(
                format!("/api/{slug}/v1/feedback"),
                "FeedbackInput",
                Method::POST,
            )
            .default_branch(HandlerRef::Direct(feedback))
            .success_status(202),
        )
}
