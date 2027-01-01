//! Chuỗi canonical cần ký cho request/response và proof khi ghép cặp.

use sha2::{Digest, Sha256};

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex::encode(digest)
}

/// `v1\n{METHOD}\n{path?query}\n{sha256(body)}\n{timestamp}\n{nonce}\n{device_id}\n{key_version}`
pub fn request_canonical(
    method: &str,
    path_and_query: &str,
    body: &[u8],
    timestamp: i64,
    nonce: &str,
    device_id: &str,
    key_version: i64,
) -> String {
    format!(
        "v1\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
        method.to_ascii_uppercase(),
        path_and_query,
        sha256_hex(body),
        timestamp,
        nonce,
        device_id,
        key_version
    )
}

/// `v1-response\n{status}\n{sha256(body)}\n{timestamp}\n{nonce}\n{request_nonce}`
pub fn response_canonical(
    status: u16,
    body: &[u8],
    timestamp: i64,
    nonce: &str,
    request_nonce: &str,
) -> String {
    format!(
        "v1-response\n{}\n{}\n{}\n{}\n{}",
        status,
        sha256_hex(body),
        timestamp,
        nonce,
        request_nonce
    )
}

/// `pair-v1|{device_name}|{client_sign_pub}|{client_enc_pub}`
pub fn pair_proof_message(
    device_name: &str,
    client_sign_pub_b64: &str,
    client_enc_pub_b64: &str,
) -> String {
    format!("pair-v1|{device_name}|{client_sign_pub_b64}|{client_enc_pub_b64}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_canonical_is_stable() {
        let a = request_canonical("post", "/api/x?y=1", b"{}", 10, "n", "d", 2);
        let b = request_canonical("POST", "/api/x?y=1", b"{}", 10, "n", "d", 2);
        assert_eq!(a, b);
        assert!(a.starts_with("v1\nPOST\n/api/x?y=1\n"));
        let expected_hash = sha256_hex(b"{}");
        assert!(a.contains(&expected_hash));
    }

    #[test]
    fn pair_message_has_prefix() {
        assert_eq!(pair_proof_message("dev", "s", "e"), "pair-v1|dev|s|e");
    }
}
