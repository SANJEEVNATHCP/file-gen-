use std::{sync::Arc, time::Duration};

use tokio::sync::Semaphore;

use crate::{
    config::AppConfig,
    error::AppError,
    file_store::FileStore,
    registry::TaskRegistry,
    validation::{FileFormat, FileValidationPolicy},
};

#[derive(Clone)]
pub struct AppState {
    pub registry: Arc<TaskRegistry>,
    pub config: Arc<AppConfig>,
    pub files: Arc<FileStore>,
    pub spreadsheet_concurrency: Arc<Semaphore>,
    pub task_concurrency: Arc<Semaphore>,
    pub upload_concurrency: Arc<Semaphore>,
}

impl AppState {
    pub fn new(
        config: AppConfig,
        registry: Arc<TaskRegistry>,
        spreadsheet_concurrency: Arc<Semaphore>,
    ) -> Result<Self, AppError> {
        if config.max_concurrent_tasks == 0 || config.max_file_size_bytes == 0 {
            return Err(AppError::Configuration {
                detail: "concurrency and file size limits must be positive".to_owned(),
            });
        }

        let blob = match config.blob_token.clone() {
            Some(token) => Some(crate::blob_store::BlobClient::new(
                token,
                config.blob_api_base.clone(),
            )?),
            None => None,
        };
        let files = FileStore::with_options(
            config.storage_root.clone(),
            Duration::from_secs(config.artifact_ttl_seconds),
            blob,
        )?;
        Ok(Self {
            registry,
            task_concurrency: Arc::new(Semaphore::new(config.max_concurrent_tasks)),
            files: Arc::new(files),
            config: Arc::new(config),
            spreadsheet_concurrency,
            upload_concurrency: Arc::new(Semaphore::new(4)),
        })
    }

    pub fn with_limits(
        max_file_size_bytes: u64,
        spreadsheet_concurrency: Arc<Semaphore>,
    ) -> Result<Self, AppError> {
        let config = AppConfig {
            bind_addr: "127.0.0.1:3000"
                .parse()
                .expect("test bind address should be valid"),
            max_file_size_bytes,
            allowed_origin: None,
            dev_allowed_origin: None,
            max_concurrent_tasks: 4,
            task_timeout_seconds: 300,
            spreadsheet_concurrency: 2,
            storage_root: None,
            artifact_ttl_seconds: 1800,
            cleanup_interval_seconds: 60,
            blob_token: None,
            blob_api_base: None,
            cron_secret: None,
        };
        Self::new(
            config,
            Arc::new(TaskRegistry::new()),
            spreadsheet_concurrency,
        )
    }

    pub fn validation_policy(&self, formats: Vec<FileFormat>) -> FileValidationPolicy {
        FileValidationPolicy {
            max_file_size_bytes: self.config.max_file_size_bytes,
            allowed_formats: formats,
        }
    }
}
