use std::time::Duration;

use reqwest::{redirect::Policy, Client, Url};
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
            .redirect(Policy::none())
            .build()
            .map_err(|err| AppError::Configuration {
                detail: format!("failed to build Vercel Blob HTTP client: {err}"),
            })?;
        let base = api_base
            .unwrap_or_else(|| DEFAULT_BLOB_API_BASE.to_owned())
            .trim_end_matches('/')
            .to_owned();
        let parsed_base = Url::parse(&base).map_err(|err| AppError::Configuration {
            detail: format!("invalid Vercel Blob API base URL: {err}"),
        })?;
        if base == DEFAULT_BLOB_API_BASE && parsed_base.scheme() != "https" {
            return Err(AppError::Configuration {
                detail: "Vercel Blob API base must use HTTPS".to_owned(),
            });
        }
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

    /// Create a private Blob object only if the pathname does not already exist.
    /// Vercel Blob rejects a duplicate pathname when overwrite is not enabled.
    pub async fn put_bytes_once(
        &self,
        pathname: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<bool, AppError> {
        let clean = pathname.trim_start_matches('/');
        let url = format!("{}/{}", self.api_base, clean);
        let res = self
            .http
            .put(&url)
            .bearer_auth(&self.token)
            .header("x-api-version", BLOB_API_VERSION)
            .header("x-access", "private")
            .header("x-add-random-suffix", "0")
            .header("content-type", content_type)
            .body(bytes)
            .send()
            .await
            .map_err(|err| AppError::Processing {
                task_type: "blob.put_once".to_owned(),
                detail: err.to_string(),
            })?;

        if res.status() == reqwest::StatusCode::CONFLICT {
            return Ok(false);
        }
        if !res.status().is_success() {
            let status = res.status();
            let text = res.text().await.unwrap_or_default();
            return Err(AppError::Processing {
                task_type: "blob.put_once".to_owned(),
                detail: format!("Vercel Blob PUT failed ({status}): {text}"),
            });
        }
        Ok(true)
    }

    pub fn validate_blob_url(
        &self,
        blob_url: &str,
        expected_pathname: Option<&str>,
    ) -> Result<(), AppError> {
        let parsed = Url::parse(blob_url).map_err(|_| AppError::FileAccess {
            detail: "invalid Blob URL".to_owned(),
        })?;
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(AppError::FileAccess {
                detail: "Blob URL must not contain credentials".to_owned(),
            });
        }
        if parsed.path().contains("..") {
            return Err(AppError::FileAccess {
                detail: "Blob URL contains invalid path traversal".to_owned(),
            });
        }
        let host = parsed.host_str().ok_or_else(|| AppError::FileAccess {
            detail: "Blob URL is missing host".to_owned(),
        })?;
        if self.api_base == DEFAULT_BLOB_API_BASE {
            if parsed.scheme() != "https" {
                return Err(AppError::FileAccess {
                    detail: "Blob URL must use HTTPS".to_owned(),
                });
            }
            let valid_vercel_host =
                host == "blob.vercel-storage.com" || host.ends_with(".blob.vercel-storage.com");
            if !valid_vercel_host {
                return Err(AppError::FileAccess {
                    detail: format!("unexpected Blob host: {host}"),
                });
            }
        } else {
            let base = Url::parse(&self.api_base).map_err(|_| AppError::FileAccess {
                detail: "invalid configured Blob API base".to_owned(),
            })?;
            if parsed.scheme() != base.scheme()
                || parsed.host_str() != base.host_str()
                || parsed.port_or_known_default() != base.port_or_known_default()
            {
                return Err(AppError::FileAccess {
                    detail: format!("Blob URL host/origin mismatch: {host}"),
                });
            }
        }
        if let Some(expected) = expected_pathname {
            let expected_clean = expected.trim_start_matches('/');
            let actual_clean = parsed.path().trim_start_matches('/');
            let matches_exact = actual_clean == expected_clean
                || (self.api_base != DEFAULT_BLOB_API_BASE
                    && actual_clean == format!("blob/{expected_clean}"));
            if !matches_exact {
                return Err(AppError::FileAccess {
                    detail: "Blob URL pathname does not match expected upload path".to_owned(),
                });
            }
        }
        Ok(())
    }

    pub async fn get_bytes(&self, blob_url: &str) -> Result<Vec<u8>, AppError> {
        self.validate_blob_url(blob_url, None)?;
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

#[cfg(test)]
mod tests {
    use super::BlobClient;

    #[test]
    fn validates_vercel_blob_urls_and_rejects_untrusted_hosts_and_traversal() {
        let client = BlobClient::new("token".to_owned(), None).unwrap();
        assert!(client
            .validate_blob_url(
                "https://store123.private.blob.vercel-storage.com/uploads/abc.pdf",
                Some("uploads/abc.pdf")
            )
            .is_ok());
        assert!(client
            .validate_blob_url(
                "http://store123.private.blob.vercel-storage.com/uploads/abc.pdf",
                Some("uploads/abc.pdf")
            )
            .is_err());
        assert!(client
            .validate_blob_url(
                "https://evil.example.com/uploads/abc.pdf",
                Some("uploads/abc.pdf")
            )
            .is_err());
        assert!(client
            .validate_blob_url(
                "https://store123.private.blob.vercel-storage.com/uploads/../secret.pdf",
                Some("uploads/abc.pdf")
            )
            .is_err());
        assert!(client
            .validate_blob_url(
                "https://user:pass@store123.private.blob.vercel-storage.com/uploads/abc.pdf",
                Some("uploads/abc.pdf")
            )
            .is_err());
        assert!(client
            .validate_blob_url(
                "https://store123.private.blob.vercel-storage.com/uploads/other.pdf",
                Some("uploads/abc.pdf")
            )
            .is_err());
    }
}
