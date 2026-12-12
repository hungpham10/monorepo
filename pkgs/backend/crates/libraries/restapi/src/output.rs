use erased_serde as _;

/// Trait for API outputs. `erased_serde::serialize_trait_object` makes
/// `dyn Output` serializable; `typetag::Serialize` blanket impl then
/// satisfies any downstream trait bounds.
pub trait Output: Send + Sync + erased_serde::Serialize {
    /// Extra response headers (e.g. `X-Data-Version`, `ETag`). Default: none.
    /// The dispatcher inserts them on the success response (M2.2).
    fn extra_headers(
        &self,
    ) -> Vec<(
        actix_web::http::header::HeaderName,
        actix_web::http::header::HeaderValue,
    )> {
        Vec::new()
    }
}

erased_serde::serialize_trait_object!(Output);

/// Serialize an output to JSON bytes.
pub fn to_json(output: &dyn Output) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(output)
}
