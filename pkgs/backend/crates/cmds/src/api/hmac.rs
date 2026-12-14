//! Shared HMAC-SHA256 signature verification for the producer endpoints
//! (webhook refresh, catalog ingest). Both are raw Actix resources
//! because the restapi dispatcher never hands handlers the raw body or
//! signature headers.
//!
//! Scheme: `X-Signature: sha256=<hex>`, `X-Timestamp: <unix seconds>`;
//! HMAC over the raw body. A candidate secret set supports rotation
//! (current + `_NEXT`); the timestamp skew check lives in the handlers
//! because each endpoint maps staleness to its own error shape.

use hmac::{Hmac, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Verify `sha256=<hex>` against any of the candidate secrets.
pub fn verify_signature(secret_candidates: &[String], body: &[u8], signature: &str) -> bool {
    let Some(hex_sig) = signature.strip_prefix("sha256=") else {
        return false;
    };
    let given = hex_sig.to_ascii_lowercase();
    for secret in secret_candidates {
        let mut mac =
            HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key length");
        mac.update(body);
        let expected = hex::encode(mac.finalize().into_bytes());
        if constant_time_eq(expected.as_bytes(), given.as_bytes()) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(secret: &str, body: &[u8]) -> String {
        let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(body);
        format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
    }

    #[test]
    fn verifies_current_and_next_secrets() {
        let body = br#"{"ping":1}"#;
        let candidates = vec!["s1".to_string(), "s2".to_string()];
        assert!(verify_signature(&candidates, body, &sign("s1", body)));
        assert!(verify_signature(&candidates, body, &sign("s2", body)));
        assert!(!verify_signature(&candidates, body, &sign("other", body)));
        assert!(!verify_signature(&candidates, body, "s1"));
        assert!(!verify_signature(
            &candidates,
            b"tampered",
            &sign("s1", body)
        ));
    }
}
