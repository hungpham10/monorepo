//! Google Sheets source (`docs/08 §3`): service-account JWT → OAuth2 token
//! exchange → `spreadsheets.values.batchGet` for the five fixed tabs.
//! 30 s timeout, one retry with backoff. Secrets are never logged.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;

use crate::source::{RawSheets, Result, Source, SourceError, rows_from_values};

const TOKEN_GRANT: &str = "urn:ietf:params:oauth:grant-type:jwt-bearer";
const SCOPE: &str = "https://www.googleapis.com/auth/spreadsheets.readonly";
const TABS: [&str; 5] = ["products", "nutrition", "filters", "navigation", "site"];

#[derive(Debug, Deserialize)]
struct ServiceAccount {
    client_email: String,
    private_key: String,
    #[serde(default)]
    token_uri: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
}

#[derive(Debug, Deserialize)]
struct BatchGetResponse {
    #[serde(default)]
    value_ranges: Vec<ValueRange>,
}

#[derive(Debug, Deserialize)]
struct ValueRange {
    #[serde(default)]
    values: Vec<Vec<String>>,
}

/// Google Sheets source for one tenant (`SHEET_ID_<SLUG>`, `GOOGLE_SA_JSON_PATH`).
#[derive(Debug, Clone)]
pub struct GoogleSource {
    pub sheet_id: String,
    pub credentials_path: PathBuf,
}

impl GoogleSource {
    pub fn new(sheet_id: impl Into<String>, credentials_path: impl Into<PathBuf>) -> Self {
        Self {
            sheet_id: sheet_id.into(),
            credentials_path: credentials_path.into(),
        }
    }

    fn load_sa(&self) -> Result<ServiceAccount> {
        let text =
            std::fs::read_to_string(&self.credentials_path).map_err(|source| SourceError::Io {
                path: self.credentials_path.display().to_string(),
                source,
            })?;
        serde_json::from_str(&text).map_err(|e| SourceError::Parse {
            path: self.credentials_path.display().to_string(),
            detail: e.to_string(),
        })
    }

    async fn access_token(&self, sa: &ServiceAccount) -> Result<String> {
        let token_uri = sa
            .token_uri
            .clone()
            .unwrap_or_else(|| "https://oauth2.googleapis.com/token".into());
        let now = chrono::Utc::now().timestamp();
        #[derive(serde::Serialize)]
        struct Claims {
            iss: String,
            scope: String,
            aud: String,
            iat: i64,
            exp: i64,
        }
        let claims = Claims {
            iss: sa.client_email.clone(),
            scope: SCOPE.into(),
            aud: token_uri.clone(),
            iat: now,
            exp: now + 3600,
        };
        let key = jsonwebtoken::EncodingKey::from_rsa_pem(sa.private_key.as_bytes())
            .map_err(|e| SourceError::Request(format!("invalid service-account key: {e}")))?;
        let assertion = jsonwebtoken::encode(
            &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::RS256),
            &claims,
            &key,
        )
        .map_err(|e| SourceError::Request(format!("sign assertion: {e}")))?;

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| SourceError::Request(e.to_string()))?;
        let body = format!("grant_type={TOKEN_GRANT}&assertion={assertion}");
        let resp = client
            .post(&token_uri)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .map_err(|e| SourceError::Request(format!("token exchange: {e}")))?;
        if !resp.status().is_success() {
            return Err(SourceError::Request(format!(
                "token exchange HTTP {}",
                resp.status()
            )));
        }
        let tok: TokenResponse = resp
            .json()
            .await
            .map_err(|e| SourceError::Request(format!("token response: {e}")))?;
        Ok(tok.access_token)
    }

    async fn batch_get(&self, token: &str) -> Result<Vec<Vec<Vec<String>>>> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| SourceError::Request(e.to_string()))?;
        let mut url = format!(
            "https://sheets.googleapis.com/v4/spreadsheets/{}/values:batchGet?",
            self.sheet_id
        );
        for tab in TABS {
            url.push_str(&format!("ranges={tab}&"));
        }
        let mut last_err: Option<SourceError> = None;
        for attempt in 0..2 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            match client.get(&url).bearer_auth(token).send().await {
                Ok(resp) if resp.status().is_success() => {
                    let parsed: BatchGetResponse = resp
                        .json()
                        .await
                        .map_err(|e| SourceError::Request(format!("batchGet parse: {e}")))?;
                    return Ok(parsed
                        .value_ranges
                        .into_iter()
                        .map(|vr| vr.values)
                        .collect());
                }
                Ok(resp) => {
                    last_err = Some(SourceError::Request(format!(
                        "batchGet HTTP {}",
                        resp.status()
                    )));
                }
                Err(e) => {
                    last_err = Some(SourceError::Request(format!("batchGet: {e}")));
                }
            }
        }
        Err(last_err.unwrap_or_else(|| SourceError::Request("batchGet failed".into())))
    }
}

#[async_trait]
impl Source for GoogleSource {
    async fn fetch(&self) -> Result<RawSheets> {
        let sa = self.load_sa()?;
        let token = self.access_token(&sa).await?;
        let grids = self.batch_get(&token).await?;
        let mut by_tab: HashMap<&str, Vec<Vec<String>>> = HashMap::new();
        for (i, tab) in TABS.iter().enumerate() {
            by_tab.insert(tab, grids.get(i).cloned().unwrap_or_default());
        }
        Ok(RawSheets {
            products: rows_from_values(by_tab.get("products").map(|v| v.as_slice()).unwrap_or(&[])),
            nutrition: rows_from_values(
                by_tab.get("nutrition").map(|v| v.as_slice()).unwrap_or(&[]),
            ),
            filters: rows_from_values(by_tab.get("filters").map(|v| v.as_slice()).unwrap_or(&[])),
            navigation: rows_from_values(
                by_tab
                    .get("navigation")
                    .map(|v| v.as_slice())
                    .unwrap_or(&[]),
            ),
            site: rows_from_values(by_tab.get("site").map(|v| v.as_slice()).unwrap_or(&[])),
        })
    }
}
