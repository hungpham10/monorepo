use crate::config::AdminOidcConfig;
use crate::error::{AuthError, Result};
use crate::jwks::JwksCache;
use jsonwebtoken::{Algorithm, TokenData, Validation, decode, decode_header};
use serde::Deserialize;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct JwtClaims {
    pub sub: String,
    pub roles: Vec<String>,
}

/// Minimal claim view. `iss`/`aud`/`exp`/`nbf`/signature are enforced by
/// `Validation`; only the fields we act on are declared here.
#[derive(Debug, Deserialize)]
struct RawClaims {
    sub: String,
    iss: String,
    aud: String,
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

pub struct JwtVerifier {
    jwks_cache: Arc<JwksCache>,
    config: Arc<AdminOidcConfig>,
    clock_skew: Duration,
}

impl JwtVerifier {
    pub fn new(jwks_cache: Arc<JwksCache>, config: Arc<AdminOidcConfig>, skew_secs: u64) -> Self {
        Self {
            jwks_cache,
            config,
            clock_skew: Duration::from_secs(skew_secs),
        }
    }

    pub async fn verify(&self, token: &str) -> Result<JwtClaims> {
        let header = decode_header(token)?;
        let kid = header
            .kid
            .ok_or_else(|| AuthError::JwtVerificationFailed("missing kid in header".into()))?;

        let expected = Algorithm::from_str(&self.config.expected_alg)
            .map_err(|_| AuthError::UnsupportedAlgorithm(self.config.expected_alg.clone()))?;
        if header.alg != expected {
            return Err(AuthError::UnsupportedAlgorithm(format!(
                "expected {}, got {:?}",
                self.config.expected_alg, header.alg
            )));
        }

        let key = self
            .jwks_cache
            .get_decoding_key(&self.config.jwks_url, &kid, expected)
            .await?;

        let mut validation = Validation::new(expected);
        validation.set_issuer(std::slice::from_ref(&self.config.issuer));
        validation.set_audience(std::slice::from_ref(&self.config.audience));
        validation.leeway = self.clock_skew.as_secs();
        validation.validate_exp = true;
        validation.validate_nbf = true;

        let data: TokenData<RawClaims> = decode(token, &key, &validation)?;
        let claims = data.claims;

        if claims.iss != self.config.issuer {
            return Err(AuthError::IssuerMismatch {
                expected: self.config.issuer.clone(),
                actual: claims.iss,
            });
        }
        if claims.aud != self.config.audience {
            return Err(AuthError::AudienceMismatch {
                expected: self.config.audience.clone(),
                actual: claims.aud,
            });
        }

        let roles = claims
            .extra
            .get(&self.config.role_claim)
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        Ok(JwtClaims {
            sub: claims.sub,
            roles,
        })
    }
}
