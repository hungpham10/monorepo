//! Admin scope guard (Đợt 2: function + tests only; routes mount in Đợt 4).
//!
//! DB-down on the admin listener must fail closed with 503 + `Retry-After`
//! instead of panicking inside `AppState::database()`. The public listener
//! never uses this guard — it does not touch the DB at all.

use library_restapi::{ApiError, AppState};

/// `Ok(())` when a database backend is attached, else 503 + `Retry-After: 5`.
pub fn admin_db_guard(state: &AppState) -> Result<(), ApiError> {
    if state.has_database() {
        Ok(())
    } else {
        Err(ApiError::service_unavailable("admin database unavailable").retry_after(5))
    }
}

#[cfg(test)]
mod tests {
    use actix_web::http::StatusCode;

    use super::*;

    #[test]
    fn stateless_state_is_rejected_with_503_and_retry_after() {
        let error = admin_db_guard(&AppState::stateless()).expect_err("expect 503");
        assert_eq!(error.status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(
            error
                .headers
                .iter()
                .any(|(name, value)| name.as_str() == "retry-after" && value == "5"),
            "expected Retry-After: 5, got {:?}",
            error.headers
        );
    }
}
