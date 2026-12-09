use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::error::AppError;

const DEFAULT_BLOB_API_BASE: &str = "https://blob.vercel-storage.com";
const BLOB_API_VERSION: &str = "7";

#[derive(Clone, Debug)]
pub struct BlobClient {
    http: Client,
    token: String,
    api_base: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobPutResult {
    pub url: String,
    pub pathname: String,
    #[serde(default)]
    pub content_type: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobListItem {
    pub url: String,
    pub pathname: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Deserialize)]
struct BlobListResponse {
    #[serde(default)]
    blobs: Vec<BlobListItem>,
}

impl BlobClient {
    pub fn new(token: String, api_base: Option<String>) -> Result<Self, AppError> {
        let http = Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|err| AppError::Configuration {
                detail: format!("failed to build Vercel Blob HTTP client: {err}"),
            })?;
        let base = api_base
            .unwrap_or_else(|| DEFAULT_BLOB_API_BASE.to_owned())
            .trim_end_matches('/')
            .to_owned();
        Ok(Self {
            http,
            token,
            api_base: base,
        })
    }

    pub async fn put_bytes(
        &self,
        pathname: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<BlobPutResult, AppError> {
        let clean = pathname.trim_start_matches('/');
        let url = format!("{}/{}", self.api_base, clean);
        let res = self
            .http
            .put(&url)
            .bearer_auth(&self.token)
            .header("x-api-version", BLOB_API_VERSION)
            .header("x-access", "private")
            .header("x-add-random-suffix", "0")
            .header("x-allow-overwrite", "1")
            .header("content-type", content_type)
            .body(bytes)
            .send()
            .await
            .map_err(|err| AppError::Processing {
                task_type: "blob.put".to_owned(),
                detail: err.to_string(),
            })?;

        if !res.status().is_success() {
            let status = res.status();
            let text = res.text().await.unwrap_or_default();
            return Err(AppError::Processing {
                task_type: "blob.put".to_owned(),
                detail: format!("Vercel Blob PUT failed ({status}): {text}"),
            });
        }
        res.json::<BlobPutResult>()
            .await
            .map_err(|err| AppError::Processing {
                task_type: "blob.put".to_owned(),
                detail: err.to_string(),
            })
    }

    pub async fn get_bytes(&self, blob_url: &str) -> Result<Vec<u8>, AppError> {
        let res = self
            .http
            .get(blob_url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|err| AppError::Processing {
                task_type: "blob.get".to_owned(),
                detail: err.to_string(),
            })?;
        if !res.status().is_success() {
            return Err(AppError::FileAccess {
                detail: format!("Vercel Blob GET failed ({})", res.status()),
            });
        }
        res.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|err| AppError::Processing {
                task_type: "blob.get".to_owned(),
                detail: err.to_string(),
            })
    }

    pub async fn list_prefix(&self, prefix: &str) -> Result<Vec<BlobListItem>, AppError> {
        let res = self
            .http
            .get(&self.api_base)
            .bearer_auth(&self.token)
            .header("x-api-version", BLOB_API_VERSION)
            .query(&[("prefix", prefix), ("limit", "500")])
            .send()
            .await
            .map_err(|err| AppError::Processing {
                task_type: "blob.list".to_owned(),
                detail: err.to_string(),
            })?;
        if !res.status().is_success() {
            return Err(AppError::Processing {
                task_type: "blob.list".to_owned(),
                detail: format!("Vercel Blob LIST failed ({})", res.status()),
            });
        }
        let parsed = res
            .json::<BlobListResponse>()
            .await
            .map_err(|err| AppError::Processing {
                task_type: "blob.list".to_owned(),
                detail: err.to_string(),
            })?;
        Ok(parsed.blobs)
    }

    pub async fn find_exact(&self, pathname: &str) -> Result<Option<BlobListItem>, AppError> {
        let clean = pathname.trim_start_matches('/');
        let items = self.list_prefix(clean).await?;
        Ok(items.into_iter().find(|item| item.pathname == clean))
    }

    pub async fn delete_urls(&self, urls: &[String]) -> Result<(), AppError> {
        if urls.is_empty() {
            return Ok(());
        }
        let endpoint = format!("{}/delete", self.api_base);
        let res = self
            .http
            .post(&endpoint)
            .bearer_auth(&self.token)
            .header("x-api-version", BLOB_API_VERSION)
            .json(&serde_json::json!({ "urls": urls }))
            .send()
            .await
            .map_err(|err| AppError::Processing {
                task_type: "blob.delete".to_owned(),
                detail: err.to_string(),
            })?;
        if !res.status().is_success() {
            return Err(AppError::Processing {
                task_type: "blob.delete".to_owned(),
                detail: format!("Vercel Blob DELETE failed ({})", res.status()),
            });
        }
        Ok(())
    }
}
