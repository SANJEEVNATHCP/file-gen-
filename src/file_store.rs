use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{
    blob_store::BlobClient,
    engines::spreadsheet_calculator::{InputFormat, OutputFormat, SpreadsheetMetadata},
    error::AppError,
};

const ARTIFACT_TTL: Duration = Duration::from_secs(30 * 60);
const MAX_ACTIVE_ARTIFACTS: usize = 256;

#[derive(Clone, Debug)]
pub struct FileArtifact {
    pub id: String,
    pub path: PathBuf,
    pub file_name: String,
    pub extension: String,
    pub content_type: String,
    pub size_bytes: u64,
    pub created_at_unix: u64,
    pub expires_at_unix: u64,
    pub spreadsheet_metadata: Option<SpreadsheetMetadata>,
    pub owner_id: Option<String>,
}

#[derive(Clone)]
pub struct UploadArtifact {
    pub id: String,
    pub path: PathBuf,
    pub file_name: String,
    pub format: InputFormat,
    pub metadata: SpreadsheetMetadata,
}

#[derive(Clone)]
pub struct ResultArtifact {
    pub id: String,
    pub path: PathBuf,
    pub file_name: String,
    pub content_type: String,
    pub format: Option<OutputFormat>,
    pub worksheet: Option<String>,
    pub status: &'static str,
    pub size_bytes: u64,
    pub input_files: Vec<crate::processing::FileMetadata>,
    pub source_ids: Vec<String>,
    pub error: Option<String>,
    pub created_at_unix: u64,
    pub expires_at_unix: u64,
    pub owner_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UploadAuthorization {
    pub file_id: String,
    pub file_name: String,
    pub extension: String,
    pub max_bytes: u64,
    pub auth_token: String,
    pub owner_id: Option<String>,
    pub expires_at_unix: u64,
}

#[derive(Default)]
struct StoreState {
    files: HashMap<String, StoredFile>,
    uploads: HashMap<String, StoredUpload>,
    results: HashMap<String, StoredResult>,
    active_ids: HashMap<String, usize>,
    auth_tokens: HashMap<String, UploadAuthorization>,
}

#[derive(Serialize, Deserialize)]
struct PersistedFileMeta {
    id: String,
    path: PathBuf,
    file_name: String,
    extension: String,
    content_type: String,
    size_bytes: u64,
    created_at_unix: u64,
    expires_at_unix: u64,
    #[serde(default)]
    owner_id: Option<String>,
    #[serde(default)]
    blob_url: Option<String>,
    #[serde(default)]
    blob_pathname: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct PersistedResultMeta {
    id: String,
    path: PathBuf,
    file_name: String,
    content_type: String,
    size_bytes: u64,
    source_ids: Vec<String>,
    error: Option<String>,
    created_at_unix: u64,
    expires_at_unix: u64,
    #[serde(default)]
    owner_id: Option<String>,
    #[serde(default)]
    blob_url: Option<String>,
    #[serde(default)]
    blob_pathname: Option<String>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CleanupReport {
    pub removed_files: usize,
    pub removed_uploads: usize,
    pub removed_results: usize,
    pub removed_job_dirs: usize,
}

pub struct ActiveFileGuard {
    store: FileStore,
    ids: Vec<String>,
}

impl Drop for ActiveFileGuard {
    fn drop(&mut self) {
        if let Ok(mut state) = self.store.lock_state() {
            for id in &self.ids {
                if let Some(count) = state.active_ids.get_mut(id) {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        state.active_ids.remove(id);
                    }
                }
            }
        }
    }
}

struct StoredFile {
    artifact: FileArtifact,
    expires_at: Instant,
}

struct StoredUpload {
    artifact: UploadArtifact,
    expires_at: Instant,
}

struct StoredResult {
    artifact: ResultArtifact,
    expires_at: Instant,
}

struct StoreInner {
    root: PathBuf,
    owned_ephemeral: bool,
    ttl: Duration,
    blob: Option<BlobClient>,
    state: Mutex<StoreState>,
}

impl Drop for StoreInner {
    fn drop(&mut self) {
        if !self.owned_ephemeral {
            return;
        }
        if let Err(error) = fs::remove_dir_all(&self.root) {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(error = %error, "temporary file store cleanup failed");
            }
        }
    }
}

#[derive(Clone)]
pub struct FileStore {
    inner: Arc<StoreInner>,
}

impl FileStore {
    pub fn new() -> Result<Self, AppError> {
        Self::with_root_and_ttl(None, ARTIFACT_TTL)
    }

    pub fn with_root_and_ttl(root_opt: Option<PathBuf>, ttl: Duration) -> Result<Self, AppError> {
        Self::with_options(root_opt, ttl, None)
    }

    pub fn with_options(
        root_opt: Option<PathBuf>,
        ttl: Duration,
        blob: Option<BlobClient>,
    ) -> Result<Self, AppError> {
        let (root, owned_ephemeral) = match root_opt {
            Some(path) => (path, false),
            None => (
                std::env::temp_dir()
                    .join(format!("filework-store-{:032x}", rand::random::<u128>())),
                true,
            ),
        };
        if owned_ephemeral {
            create_private_directory(&root).map_err(file_access_error)?;
        } else {
            fs::create_dir_all(&root).map_err(file_access_error)?;
        }
        fs::create_dir_all(root.join("jobs")).map_err(file_access_error)?;
        fs::create_dir_all(root.join("files")).map_err(file_access_error)?;
        fs::create_dir_all(root.join("meta")).map_err(file_access_error)?;
        let store = Self {
            inner: Arc::new(StoreInner {
                root,
                owned_ephemeral,
                ttl,
                blob,
                state: Mutex::new(StoreState::default()),
            }),
        };
        let _ = store.cleanup_abandoned_jobs(if owned_ephemeral { Duration::ZERO } else { ttl });
        Ok(store)
    }

    pub fn has_blob(&self) -> bool {
        self.inner.blob.is_some()
    }

    pub fn blob_client(&self) -> Option<&BlobClient> {
        self.inner.blob.as_ref()
    }

    pub fn ttl(&self) -> Duration {
        self.inner.ttl
    }

    pub fn root(&self) -> &Path {
        &self.inner.root
    }

    pub fn is_valid_id(id: &str) -> bool {
        id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
    }

    pub fn new_file_id_and_path(&self, extension: &str) -> Result<(String, PathBuf), AppError> {
        let mut state = self.lock_state()?;
        self.expire(&mut state)?;
        self.check_capacity(&state, "file.upload")?;
        let id = allocate_id(&state)?;
        let name = format!("{id}.{extension}");
        Ok((id.clone(), self.inner.root.join("files").join(name)))
    }

    pub fn insert_file(&self, artifact: FileArtifact) -> Result<(), AppError> {
        let mut state = self.lock_state()?;
        self.expire(&mut state)?;
        self.check_capacity(&state, "file.upload")?;
        if self.id_taken(&state, &artifact.id) {
            return Err(capacity_error("file.upload", "generated file ID collided"));
        }
        self.write_file_meta(&artifact);
        state.files.insert(
            artifact.id.clone(),
            StoredFile {
                artifact,
                expires_at: Instant::now() + self.inner.ttl,
            },
        );
        Ok(())
    }

    pub fn file(&self, id: &str) -> Result<FileArtifact, ArtifactLookupError> {
        let mut state = self.lock_state()?;
        if state
            .files
            .get(id)
            .is_some_and(|stored| stored.expires_at <= Instant::now())
        {
            return Err(ArtifactLookupError::Expired);
        }
        self.expire(&mut state)?;
        if let Some(stored) = state.files.get(id) {
            return Ok(stored.artifact.clone());
        }
        if let Some(artifact) = self.read_file_meta(id)? {
            let now_unix = unix_now();
            if artifact.expires_at_unix <= now_unix {
                let _ = self.remove_file(&artifact.path);
                let _ = fs::remove_file(self.file_meta_path(id));
                return Err(ArtifactLookupError::Expired);
            }
            let remaining = Duration::from_secs(artifact.expires_at_unix - now_unix);
            state.files.insert(
                id.to_owned(),
                StoredFile {
                    artifact: artifact.clone(),
                    expires_at: Instant::now() + remaining,
                },
            );
            return Ok(artifact);
        }
        Err(ArtifactLookupError::NotFound)
    }

    pub fn set_spreadsheet_metadata(
        &self,
        id: &str,
        metadata: SpreadsheetMetadata,
    ) -> Result<(), ArtifactLookupError> {
        let mut state = self.lock_state()?;
        match state.files.get_mut(id) {
            Some(stored) => {
                stored.artifact.spreadsheet_metadata = Some(metadata);
                Ok(())
            }
            None => Err(ArtifactLookupError::NotFound),
        }
    }

    pub fn delete_file(&self, id: &str) -> Result<(), ArtifactLookupError> {
        let mut state = self.lock_state()?;
        let Some(stored) = state.files.remove(id) else {
            return Err(ArtifactLookupError::NotFound);
        };
        let derived = state
            .results
            .iter()
            .filter(|(_, result)| result.artifact.source_ids.iter().any(|source| source == id))
            .map(|(result_id, result)| (result_id.clone(), result.artifact.path.clone()))
            .collect::<Vec<_>>();
        for (result_id, path) in derived {
            state.results.remove(&result_id);
            let _ = fs::remove_file(self.result_meta_path(&result_id));
            self.remove_file(&path)?;
        }
        let _ = fs::remove_file(self.file_meta_path(id));
        self.remove_file(&stored.artifact.path)?;
        Ok(())
    }

    pub fn new_upload_id_and_path(&self) -> Result<(String, PathBuf), AppError> {
        let mut state = self.lock_state()?;
        self.expire(&mut state)?;
        self.check_capacity(&state, "spreadsheet.upload")?;
        let id = allocate_id(&state)?;
        Ok((id.clone(), self.inner.root.join(format!("{id}.input"))))
    }

    pub fn insert_upload(&self, artifact: UploadArtifact) -> Result<(), AppError> {
        let mut state = self.lock_state()?;
        self.expire(&mut state)?;
        self.check_capacity(&state, "spreadsheet.upload")?;
        if self.id_taken(&state, &artifact.id) {
            return Err(capacity_error(
                "spreadsheet.upload",
                "generated artifact ID collided",
            ));
        }
        state.uploads.insert(
            artifact.id.clone(),
            StoredUpload {
                artifact,
                expires_at: Instant::now() + ARTIFACT_TTL,
            },
        );
        Ok(())
    }

    pub fn upload(&self, id: &str) -> Result<UploadArtifact, ArtifactLookupError> {
        let mut state = self.lock_state()?;
        if state
            .uploads
            .get(id)
            .is_some_and(|stored| stored.expires_at <= Instant::now())
        {
            return Err(ArtifactLookupError::Expired);
        }
        self.expire(&mut state)?;
        state
            .uploads
            .get(id)
            .map(|stored| stored.artifact.clone())
            .ok_or(ArtifactLookupError::NotFound)
    }

    pub fn delete_upload(&self, id: &str) -> Result<(), ArtifactLookupError> {
        let mut state = self.lock_state()?;
        let Some(stored) = state.uploads.remove(id) else {
            return Err(ArtifactLookupError::NotFound);
        };
        self.remove_file(&stored.artifact.path)?;
        Ok(())
    }

    pub fn new_job_dir(&self) -> Result<(String, PathBuf), AppError> {
        let id = random_id();
        let path = self.inner.root.join("jobs").join(&id);
        fs::create_dir(&path).map_err(file_access_error)?;
        Ok((id, path))
    }

    pub fn new_result_id_and_path(&self, extension: &str) -> Result<(String, PathBuf), AppError> {
        let mut state = self.lock_state()?;
        self.expire(&mut state)?;
        self.check_capacity(&state, "result.create")?;
        let id = allocate_id(&state)?;
        Ok((
            id.clone(),
            self.inner.root.join(format!("{id}.{extension}")),
        ))
    }

    pub fn insert_result(&self, artifact: ResultArtifact) -> Result<(), AppError> {
        let mut state = self.lock_state()?;
        self.expire(&mut state)?;
        self.check_capacity(&state, "result.create")?;
        if self.id_taken(&state, &artifact.id) {
            return Err(capacity_error(
                "result.create",
                "generated result ID collided",
            ));
        }
        self.write_result_meta(&artifact);
        state.results.insert(
            artifact.id.clone(),
            StoredResult {
                artifact,
                expires_at: Instant::now() + self.inner.ttl,
            },
        );
        Ok(())
    }

    pub fn result(&self, id: &str) -> Result<ResultArtifact, ArtifactLookupError> {
        let mut state = self.lock_state()?;
        if state
            .results
            .get(id)
            .is_some_and(|stored| stored.expires_at <= Instant::now())
        {
            return Err(ArtifactLookupError::Expired);
        }
        self.expire(&mut state)?;
        if let Some(stored) = state.results.get(id) {
            return Ok(stored.artifact.clone());
        }
        if let Some(artifact) = self.read_result_meta(id)? {
            let now_unix = unix_now();
            if artifact.expires_at_unix <= now_unix {
                let _ = self.remove_file(&artifact.path);
                let _ = fs::remove_file(self.result_meta_path(id));
                return Err(ArtifactLookupError::Expired);
            }
            let remaining = Duration::from_secs(artifact.expires_at_unix - now_unix);
            state.results.insert(
                id.to_owned(),
                StoredResult {
                    artifact: artifact.clone(),
                    expires_at: Instant::now() + remaining,
                },
            );
            return Ok(artifact);
        }
        Err(ArtifactLookupError::NotFound)
    }

    pub fn acquire_active(&self, ids: &[String]) -> ActiveFileGuard {
        if let Ok(mut state) = self.lock_state() {
            for id in ids {
                *state.active_ids.entry(id.clone()).or_insert(0) += 1;
            }
        }
        ActiveFileGuard {
            store: self.clone(),
            ids: ids.to_vec(),
        }
    }

    pub fn cleanup_expired(&self) -> Result<CleanupReport, AppError> {
        let mut report = {
            let mut state = self.lock_state()?;
            self.expire(&mut state)?
        };
        report.removed_job_dirs = self.cleanup_abandoned_jobs(self.inner.ttl);
        Ok(report)
    }

    pub fn spawn_cleanup_worker(&self, interval: Duration) -> tokio::task::JoinHandle<()> {
        let store = self.clone();
        let interval = interval.max(Duration::from_secs(1));
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(interval);
            ticker.tick().await;
            loop {
                ticker.tick().await;
                match store.cleanup_expired() {
                    Ok(report)
                        if report.removed_files > 0
                            || report.removed_uploads > 0
                            || report.removed_results > 0
                            || report.removed_job_dirs > 0 =>
                    {
                        tracing::info!(
                            removed_files = report.removed_files,
                            removed_uploads = report.removed_uploads,
                            removed_results = report.removed_results,
                            removed_job_dirs = report.removed_job_dirs,
                            "background storage cleanup completed"
                        );
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "background storage cleanup failed");
                    }
                    _ => {}
                }
            }
        })
    }

    pub fn delete_result(&self, id: &str) -> Result<(), ArtifactLookupError> {
        let mut state = self.lock_state()?;
        let Some(stored) = state.results.remove(id) else {
            return Err(ArtifactLookupError::NotFound);
        };
        let _ = fs::remove_file(self.result_meta_path(id));
        self.remove_file(&stored.artifact.path)?;
        Ok(())
    }

    pub fn remove_file(&self, path: &Path) -> Result<(), AppError> {
        let canonical_root = self.inner.root.canonicalize().map_err(file_access_error)?;
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.inner.root.join(path)
        };
        let candidate = match absolute.canonicalize() {
            Ok(canonical) => canonical,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(file_access_error(error)),
        };
        if !candidate.starts_with(&canonical_root) {
            return Err(AppError::FileAccess {
                detail: "refusing to remove a path outside the workspace".to_owned(),
            });
        }
        match fs::remove_file(&candidate) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(file_access_error(error)),
        }
    }

    pub(crate) fn remove_job_dir(&self, path: &Path) {
        let _ = fs::remove_dir_all(path);
    }

    #[cfg(test)]
    pub(crate) fn expire_all_for_test(&self) {
        let mut state = self
            .lock_state()
            .expect("test store lock should be available");
        let past = Instant::now() - Duration::from_secs(1);
        for stored in state.files.values_mut() {
            stored.expires_at = past;
        }
        for stored in state.uploads.values_mut() {
            stored.expires_at = past;
        }
        for stored in state.results.values_mut() {
            stored.expires_at = past;
        }
    }

    fn lock_state(&self) -> Result<MutexGuard<'_, StoreState>, AppError> {
        self.inner
            .state
            .lock()
            .map_err(|error| AppError::Processing {
                task_type: "storage".to_owned(),
                detail: error.to_string(),
            })
    }

    fn check_capacity(&self, state: &StoreState, task_type: &str) -> Result<(), AppError> {
        if state.files.len() + state.uploads.len() + state.results.len() >= MAX_ACTIVE_ARTIFACTS {
            return Err(capacity_error(
                task_type,
                "temporary artifact capacity reached",
            ));
        }
        Ok(())
    }

    fn id_taken(&self, state: &StoreState, id: &str) -> bool {
        state.files.contains_key(id)
            || state.uploads.contains_key(id)
            || state.results.contains_key(id)
    }

    fn expire(&self, state: &mut StoreState) -> Result<CleanupReport, AppError> {
        let mut report = CleanupReport::default();
        let now = Instant::now();
        let expired_files = state
            .files
            .iter()
            .filter(|(id, stored)| stored.expires_at <= now && !state.active_ids.contains_key(*id))
            .map(|(id, stored)| (id.clone(), stored.artifact.path.clone()))
            .collect::<Vec<_>>();
        for (id, path) in expired_files {
            state.files.remove(&id);
            let _ = fs::remove_file(self.file_meta_path(&id));
            self.remove_file(&path)?;
            report.removed_files += 1;
        }
        let expired_uploads = state
            .uploads
            .iter()
            .filter(|(id, stored)| stored.expires_at <= now && !state.active_ids.contains_key(*id))
            .map(|(id, stored)| (id.clone(), stored.artifact.path.clone()))
            .collect::<Vec<_>>();
        for (id, path) in expired_uploads {
            state.uploads.remove(&id);
            self.remove_file(&path)?;
            report.removed_uploads += 1;
        }
        let expired_results = state
            .results
            .iter()
            .filter(|(id, stored)| stored.expires_at <= now && !state.active_ids.contains_key(*id))
            .map(|(id, stored)| (id.clone(), stored.artifact.path.clone()))
            .collect::<Vec<_>>();
        for (id, path) in expired_results {
            state.results.remove(&id);
            let _ = fs::remove_file(self.result_meta_path(&id));
            self.remove_file(&path)?;
            report.removed_results += 1;
        }
        Ok(report)
    }

    fn file_meta_path(&self, id: &str) -> PathBuf {
        self.inner.root.join("meta").join(format!("file-{id}.json"))
    }

    fn result_meta_path(&self, id: &str) -> PathBuf {
        self.inner
            .root
            .join("meta")
            .join(format!("result-{id}.json"))
    }

    fn write_file_meta(&self, artifact: &FileArtifact) {
        let meta = PersistedFileMeta {
            id: artifact.id.clone(),
            path: artifact.path.clone(),
            file_name: artifact.file_name.clone(),
            extension: artifact.extension.clone(),
            content_type: artifact.content_type.clone(),
            size_bytes: artifact.size_bytes,
            created_at_unix: artifact.created_at_unix,
            expires_at_unix: artifact.expires_at_unix,
            owner_id: artifact.owner_id.clone(),
            blob_url: None,
            blob_pathname: None,
        };
        if let Ok(bytes) = serde_json::to_vec(&meta) {
            let _ = fs::write(self.file_meta_path(&artifact.id), bytes);
        }
    }

    fn read_file_meta(&self, id: &str) -> Result<Option<FileArtifact>, AppError> {
        let path = self.file_meta_path(id);
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(file_access_error(err)),
        };
        let meta: PersistedFileMeta =
            serde_json::from_slice(&bytes).map_err(|e| AppError::Processing {
                task_type: "storage".to_owned(),
                detail: e.to_string(),
            })?;
        Ok(Some(FileArtifact {
            id: meta.id,
            path: meta.path,
            file_name: meta.file_name,
            extension: meta.extension,
            content_type: meta.content_type,
            size_bytes: meta.size_bytes,
            created_at_unix: meta.created_at_unix,
            expires_at_unix: meta.expires_at_unix,
            spreadsheet_metadata: None,
            owner_id: meta.owner_id,
        }))
    }

    fn write_result_meta(&self, artifact: &ResultArtifact) {
        let meta = PersistedResultMeta {
            id: artifact.id.clone(),
            path: artifact.path.clone(),
            file_name: artifact.file_name.clone(),
            content_type: artifact.content_type.clone(),
            size_bytes: artifact.size_bytes,
            source_ids: artifact.source_ids.clone(),
            error: artifact.error.clone(),
            created_at_unix: artifact.created_at_unix,
            expires_at_unix: artifact.expires_at_unix,
            owner_id: artifact.owner_id.clone(),
            blob_url: None,
            blob_pathname: None,
        };
        if let Ok(bytes) = serde_json::to_vec(&meta) {
            let _ = fs::write(self.result_meta_path(&artifact.id), bytes);
        }
    }

    fn read_result_meta(&self, id: &str) -> Result<Option<ResultArtifact>, AppError> {
        let path = self.result_meta_path(id);
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(file_access_error(err)),
        };
        let meta: PersistedResultMeta =
            serde_json::from_slice(&bytes).map_err(|e| AppError::Processing {
                task_type: "storage".to_owned(),
                detail: e.to_string(),
            })?;
        Ok(Some(ResultArtifact {
            id: meta.id,
            path: meta.path,
            file_name: meta.file_name,
            content_type: meta.content_type,
            format: None,
            worksheet: None,
            status: "completed",
            size_bytes: meta.size_bytes,
            input_files: Vec::new(),
            source_ids: meta.source_ids,
            error: meta.error,
            created_at_unix: meta.created_at_unix,
            expires_at_unix: meta.expires_at_unix,
            owner_id: meta.owner_id,
        }))
    }

    pub async fn persist_file_to_blob(&self, id: &str) -> Result<(), AppError> {
        let Some(blob) = &self.inner.blob else {
            return Ok(());
        };
        let artifact = match self.file(id) {
            Ok(a) => a,
            Err(ArtifactLookupError::Internal(detail)) => {
                return Err(AppError::Processing {
                    task_type: "storage".to_owned(),
                    detail,
                });
            }
            Err(_) => return Ok(()),
        };
        let bytes = fs::read(&artifact.path).map_err(file_access_error)?;
        let pathname = format!("uploads/{}.{}", artifact.id, artifact.extension);
        let put = blob
            .put_bytes(&pathname, &artifact.content_type, bytes)
            .await?;
        let meta = PersistedFileMeta {
            id: artifact.id.clone(),
            path: artifact.path.clone(),
            file_name: artifact.file_name.clone(),
            extension: artifact.extension.clone(),
            content_type: artifact.content_type.clone(),
            size_bytes: artifact.size_bytes,
            created_at_unix: artifact.created_at_unix,
            expires_at_unix: artifact.expires_at_unix,
            owner_id: artifact.owner_id.clone(),
            blob_url: Some(put.url),
            blob_pathname: Some(put.pathname),
        };
        let meta_bytes = serde_json::to_vec(&meta).map_err(|e| AppError::Processing {
            task_type: "storage".to_owned(),
            detail: e.to_string(),
        })?;
        blob.put_bytes(
            &format!("meta/file-{}.json", artifact.id),
            "application/json",
            meta_bytes,
        )
        .await?;
        Ok(())
    }

    pub async fn persist_result_to_blob(&self, id: &str) -> Result<(), AppError> {
        let Some(blob) = &self.inner.blob else {
            return Ok(());
        };
        let artifact = match self.result(id) {
            Ok(a) => a,
            Err(ArtifactLookupError::Internal(detail)) => {
                return Err(AppError::Processing {
                    task_type: "storage".to_owned(),
                    detail,
                });
            }
            Err(_) => return Ok(()),
        };
        let bytes = fs::read(&artifact.path).map_err(file_access_error)?;
        let ext = Path::new(&artifact.file_name)
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| !e.is_empty())
            .unwrap_or("bin");
        let pathname = format!("results/{}.{}", artifact.id, ext);
        let put = blob
            .put_bytes(&pathname, &artifact.content_type, bytes)
            .await?;
        let meta = PersistedResultMeta {
            id: artifact.id.clone(),
            path: artifact.path.clone(),
            file_name: artifact.file_name.clone(),
            content_type: artifact.content_type.clone(),
            size_bytes: artifact.size_bytes,
            source_ids: artifact.source_ids.clone(),
            error: artifact.error.clone(),
            created_at_unix: artifact.created_at_unix,
            expires_at_unix: artifact.expires_at_unix,
            owner_id: artifact.owner_id.clone(),
            blob_url: Some(put.url),
            blob_pathname: Some(put.pathname),
        };
        let meta_bytes = serde_json::to_vec(&meta).map_err(|e| AppError::Processing {
            task_type: "storage".to_owned(),
            detail: e.to_string(),
        })?;
        blob.put_bytes(
            &format!("meta/result-{}.json", artifact.id),
            "application/json",
            meta_bytes,
        )
        .await?;
        Ok(())
    }

    pub async fn resolve_file_async(&self, id: &str) -> Result<FileArtifact, ArtifactLookupError> {
        let Some(blob) = &self.inner.blob else {
            return self.file(id);
        };
        let meta_path = format!("meta/file-{id}.json");
        let Some(meta_item) = blob
            .find_exact(&meta_path)
            .await
            .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?
        else {
            let _ = self.delete_file(id);
            return Err(ArtifactLookupError::NotFound);
        };
        match self.file(id) {
            Ok(artifact) if artifact.path.exists() => return Ok(artifact),
            Err(ArtifactLookupError::Expired) => return Err(ArtifactLookupError::Expired),
            _ => {}
        }
        let meta_bytes = blob
            .get_bytes(&meta_item.url)
            .await
            .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?;
        let meta: PersistedFileMeta = serde_json::from_slice(&meta_bytes)
            .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?;
        let now_unix = unix_now();
        if meta.expires_at_unix <= now_unix {
            let mut urls = vec![meta_item.url];
            if let Some(u) = meta.blob_url {
                urls.push(u);
            }
            let _ = blob.delete_urls(&urls).await;
            return Err(ArtifactLookupError::Expired);
        }
        let data_url = match meta.blob_url {
            Some(ref u) => u.clone(),
            None => {
                let pathname = meta
                    .blob_pathname
                    .clone()
                    .unwrap_or_else(|| format!("uploads/{id}.{}", meta.extension));
                blob.find_exact(&pathname)
                    .await
                    .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?
                    .ok_or(ArtifactLookupError::NotFound)?
                    .url
            }
        };
        let bytes = blob
            .get_bytes(&data_url)
            .await
            .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?;
        let files_dir = self.inner.root.join("files");
        fs::create_dir_all(&files_dir).map_err(|e| ArtifactLookupError::Internal(e.to_string()))?;
        let local_path = files_dir.join(format!("{}.{}", meta.id, meta.extension));
        fs::write(&local_path, bytes).map_err(|e| ArtifactLookupError::Internal(e.to_string()))?;
        let artifact = FileArtifact {
            id: meta.id,
            path: local_path,
            file_name: meta.file_name,
            extension: meta.extension,
            content_type: meta.content_type,
            size_bytes: meta.size_bytes,
            created_at_unix: meta.created_at_unix,
            expires_at_unix: meta.expires_at_unix,
            spreadsheet_metadata: None,
            owner_id: meta.owner_id,
        };
        let remaining = Duration::from_secs(artifact.expires_at_unix.saturating_sub(now_unix));
        if let Ok(mut state) = self.lock_state() {
            state.files.insert(
                artifact.id.clone(),
                StoredFile {
                    artifact: artifact.clone(),
                    expires_at: Instant::now() + remaining,
                },
            );
        }
        Ok(artifact)
    }

    pub async fn resolve_result_async(
        &self,
        id: &str,
    ) -> Result<ResultArtifact, ArtifactLookupError> {
        let Some(blob) = &self.inner.blob else {
            return self.result(id);
        };
        let meta_path = format!("meta/result-{id}.json");
        let Some(meta_item) = blob
            .find_exact(&meta_path)
            .await
            .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?
        else {
            let _ = self.delete_result(id);
            return Err(ArtifactLookupError::NotFound);
        };
        match self.result(id) {
            Ok(artifact) if artifact.path.exists() => return Ok(artifact),
            Err(ArtifactLookupError::Expired) => return Err(ArtifactLookupError::Expired),
            _ => {}
        }
        let meta_bytes = blob
            .get_bytes(&meta_item.url)
            .await
            .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?;
        let meta: PersistedResultMeta = serde_json::from_slice(&meta_bytes)
            .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?;
        let now_unix = unix_now();
        if meta.expires_at_unix <= now_unix {
            let mut urls = vec![meta_item.url];
            if let Some(u) = meta.blob_url {
                urls.push(u);
            }
            let _ = blob.delete_urls(&urls).await;
            return Err(ArtifactLookupError::Expired);
        }
        let ext = Path::new(&meta.file_name)
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| !e.is_empty())
            .unwrap_or("bin");
        let data_url = match meta.blob_url {
            Some(ref u) => u.clone(),
            None => {
                let pathname = meta
                    .blob_pathname
                    .clone()
                    .unwrap_or_else(|| format!("results/{id}.{ext}"));
                blob.find_exact(&pathname)
                    .await
                    .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?
                    .ok_or(ArtifactLookupError::NotFound)?
                    .url
            }
        };
        let bytes = blob
            .get_bytes(&data_url)
            .await
            .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?;
        let local_path = self.inner.root.join(format!("{}.{}", meta.id, ext));
        fs::write(&local_path, bytes).map_err(|e| ArtifactLookupError::Internal(e.to_string()))?;
        let artifact = ResultArtifact {
            id: meta.id,
            path: local_path,
            file_name: meta.file_name,
            content_type: meta.content_type,
            format: None,
            worksheet: None,
            status: "completed",
            size_bytes: meta.size_bytes,
            input_files: Vec::new(),
            source_ids: meta.source_ids,
            error: meta.error,
            created_at_unix: meta.created_at_unix,
            expires_at_unix: meta.expires_at_unix,
            owner_id: meta.owner_id,
        };
        let remaining = Duration::from_secs(artifact.expires_at_unix.saturating_sub(now_unix));
        if let Ok(mut state) = self.lock_state() {
            state.results.insert(
                artifact.id.clone(),
                StoredResult {
                    artifact: artifact.clone(),
                    expires_at: Instant::now() + remaining,
                },
            );
        }
        Ok(artifact)
    }

    pub async fn delete_file_async(&self, id: &str) -> Result<(), ArtifactLookupError> {
        let local_deleted = match self.delete_file(id) {
            Ok(()) => true,
            Err(ArtifactLookupError::NotFound) => false,
            Err(e) => return Err(e),
        };
        let Some(blob) = &self.inner.blob else {
            return if local_deleted {
                Ok(())
            } else {
                Err(ArtifactLookupError::NotFound)
            };
        };
        let meta_path = format!("meta/file-{id}.json");
        let Some(meta_item) = blob
            .find_exact(&meta_path)
            .await
            .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?
        else {
            return if local_deleted {
                Ok(())
            } else {
                Err(ArtifactLookupError::NotFound)
            };
        };
        let mut urls = vec![meta_item.url.clone()];
        if let Ok(bytes) = blob.get_bytes(&meta_item.url).await {
            if let Ok(meta) = serde_json::from_slice::<PersistedFileMeta>(&bytes) {
                if let Some(u) = meta.blob_url {
                    urls.push(u);
                }
            }
        }
        blob.delete_urls(&urls)
            .await
            .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?;
        Ok(())
    }

    pub async fn delete_result_async(&self, id: &str) -> Result<(), ArtifactLookupError> {
        let local_deleted = match self.delete_result(id) {
            Ok(()) => true,
            Err(ArtifactLookupError::NotFound) => false,
            Err(e) => return Err(e),
        };
        let Some(blob) = &self.inner.blob else {
            return if local_deleted {
                Ok(())
            } else {
                Err(ArtifactLookupError::NotFound)
            };
        };
        let meta_path = format!("meta/result-{id}.json");
        let Some(meta_item) = blob
            .find_exact(&meta_path)
            .await
            .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?
        else {
            return if local_deleted {
                Ok(())
            } else {
                Err(ArtifactLookupError::NotFound)
            };
        };
        let mut urls = vec![meta_item.url.clone()];
        if let Ok(bytes) = blob.get_bytes(&meta_item.url).await {
            if let Ok(meta) = serde_json::from_slice::<PersistedResultMeta>(&bytes) {
                if let Some(u) = meta.blob_url {
                    urls.push(u);
                }
            }
        }
        blob.delete_urls(&urls)
            .await
            .map_err(|e| ArtifactLookupError::Internal(e.to_string()))?;
        Ok(())
    }

    pub async fn cleanup_expired_async(&self) -> Result<CleanupReport, AppError> {
        let mut report = self.cleanup_expired()?;
        let Some(blob) = &self.inner.blob else {
            return Ok(report);
        };
        let now_unix = unix_now();
        let meta_items = blob.list_prefix("meta/").await?;
        let mut urls_to_delete = Vec::new();
        for item in meta_items {
            if item.pathname.starts_with("meta/file-") && item.pathname.ends_with(".json") {
                if let Ok(bytes) = blob.get_bytes(&item.url).await {
                    if let Ok(meta) = serde_json::from_slice::<PersistedFileMeta>(&bytes) {
                        if meta.expires_at_unix <= now_unix {
                            urls_to_delete.push(item.url);
                            if let Some(u) = meta.blob_url {
                                urls_to_delete.push(u);
                            }
                            report.removed_files += 1;
                        }
                    }
                }
            } else if item.pathname.starts_with("meta/result-") && item.pathname.ends_with(".json")
            {
                if let Ok(bytes) = blob.get_bytes(&item.url).await {
                    if let Ok(meta) = serde_json::from_slice::<PersistedResultMeta>(&bytes) {
                        if meta.expires_at_unix <= now_unix {
                            urls_to_delete.push(item.url);
                            if let Some(u) = meta.blob_url {
                                urls_to_delete.push(u);
                            }
                            report.removed_results += 1;
                        }
                    }
                }
            } else if item.pathname.starts_with("meta/auth-") && item.pathname.ends_with(".json") {
                if let Ok(bytes) = blob.get_bytes(&item.url).await {
                    if let Ok(auth) = serde_json::from_slice::<UploadAuthorization>(&bytes) {
                        if auth.expires_at_unix <= now_unix {
                            urls_to_delete.push(item.url);
                            report.removed_uploads += 1;
                        }
                    }
                }
            } else if item.pathname.starts_with("meta/consumed-")
                && item.pathname.ends_with(".json")
            {
                if let Ok(bytes) = blob.get_bytes(&item.url).await {
                    if let Ok(marker) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                        if marker["expiresAtUnix"].as_u64().unwrap_or(0) <= now_unix {
                            urls_to_delete.push(item.url);
                        }
                    }
                }
            }
        }
        if !urls_to_delete.is_empty() {
            blob.delete_urls(&urls_to_delete).await?;
        }
        Ok(report)
    }

    pub async fn create_upload_authorization_async(
        &self,
        file_id: String,
        file_name: String,
        extension: String,
        max_bytes: u64,
        owner_id: Option<String>,
    ) -> Result<UploadAuthorization, AppError> {
        let auth_token = random_id();
        let auth = UploadAuthorization {
            file_id: file_id.clone(),
            file_name,
            extension,
            max_bytes,
            auth_token,
            owner_id,
            expires_at_unix: unix_now() + 300,
        };
        if let Some(blob) = &self.inner.blob {
            let bytes = serde_json::to_vec(&auth).map_err(|e| AppError::Processing {
                task_type: "storage".to_owned(),
                detail: e.to_string(),
            })?;
            blob.put_bytes(
                &format!("meta/auth-{file_id}.json"),
                "application/json",
                bytes,
            )
            .await?;
        }
        let mut state = self.lock_state()?;
        state.auth_tokens.insert(file_id, auth.clone());
        Ok(auth)
    }

    pub async fn consume_upload_authorization_async(
        &self,
        file_id: &str,
        auth_token: &str,
        req_owner: Option<&str>,
    ) -> Result<UploadAuthorization, AppError> {
        let now_unix = unix_now();
        let (auth, auth_meta_url) =
            if let Some(blob) = &self.inner.blob {
                let item = blob
                    .find_exact(&format!("meta/auth-{file_id}.json"))
                    .await?
                    .ok_or_else(|| AppError::FileAccess {
                        detail: "upload was not authorized or has already been used".to_owned(),
                    })?;
                let bytes = blob.get_bytes(&item.url).await?;
                let auth: UploadAuthorization =
                    serde_json::from_slice(&bytes).map_err(|e| AppError::Processing {
                        task_type: "storage".to_owned(),
                        detail: e.to_string(),
                    })?;
                (auth, Some(item.url))
            } else {
                let state = self.lock_state()?;
                let auth = state.auth_tokens.get(file_id).cloned().ok_or_else(|| {
                    AppError::FileAccess {
                        detail: "upload was not authorized or has already been used".to_owned(),
                    }
                })?;
                (auth, None)
            };

        // Validate all caller-controlled values before consuming the authorization.
        if auth.file_id != file_id || auth.expires_at_unix <= now_unix {
            return Err(AppError::FileAccess {
                detail: "upload authorization is invalid or expired".to_owned(),
            });
        }
        if auth.auth_token != auth_token {
            return Err(AppError::FileAccess {
                detail: "invalid upload authorization token".to_owned(),
            });
        }
        if let Some(expected_owner) = auth.owner_id.as_deref() {
            if req_owner != Some(expected_owner) {
                return Err(AppError::FileAccess {
                    detail: "upload authorization belongs to a different session".to_owned(),
                });
            }
        }

        if let Some(blob) = &self.inner.blob {
            // A write-once marker provides a cross-instance single-use claim.
            let marker = serde_json::json!({
                "fileId": file_id,
                "consumedAtUnix": now_unix,
                "expiresAtUnix": auth.expires_at_unix + 600,
            });
            let created = blob
                .put_bytes_once(
                    &format!("meta/consumed-{file_id}.json"),
                    "application/json",
                    serde_json::to_vec(&marker).map_err(|e| AppError::Processing {
                        task_type: "storage".to_owned(),
                        detail: e.to_string(),
                    })?,
                )
                .await?;
            if !created {
                return Err(AppError::FileAccess {
                    detail: "upload authorization has already been used".to_owned(),
                });
            }
            if let Some(url) = auth_meta_url {
                // The marker remains authoritative if metadata deletion transiently fails.
                let _ = blob.delete_urls(&[url]).await;
            }
            if let Ok(mut state) = self.lock_state() {
                state.auth_tokens.remove(file_id);
            }
        } else {
            // In local mode, validate and remove while holding the same mutex.
            let mut state = self.lock_state()?;
            let current = state
                .auth_tokens
                .get(file_id)
                .ok_or_else(|| AppError::FileAccess {
                    detail: "upload authorization has already been used".to_owned(),
                })?;
            if current.auth_token != auth_token
                || current.expires_at_unix <= now_unix
                || current.owner_id.as_deref() != auth.owner_id.as_deref()
            {
                return Err(AppError::FileAccess {
                    detail: "upload authorization changed before it could be consumed"
                        .to_owned(),
                });
            }
            state.auth_tokens.remove(file_id);
        }
        Ok(auth)
    }

    fn cleanup_abandoned_jobs(&self, max_age: Duration) -> usize {
        let jobs_dir = self.inner.root.join("jobs");
        let Ok(entries) = fs::read_dir(&jobs_dir) else {
            return 0;
        };
        let mut removed = 0usize;
        let now = SystemTime::now();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let is_stale = max_age.is_zero()
                || entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|modified| now.duration_since(modified).ok())
                    .is_some_and(|age| age >= max_age);
            if is_stale && fs::remove_dir_all(&path).is_ok() {
                removed += 1;
            }
        }
        removed
    }
}

#[derive(Debug)]
pub enum ArtifactLookupError {
    NotFound,
    Expired,
    Internal(String),
}

impl From<AppError> for ArtifactLookupError {
    fn from(error: AppError) -> Self {
        Self::Internal(error.to_string())
    }
}

pub fn expires_at_unix() -> u64 {
    unix_now() + ARTIFACT_TTL.as_secs()
}

pub fn created_at_unix() -> u64 {
    unix_now()
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn allocate_id(state: &StoreState) -> Result<String, AppError> {
    for _ in 0..16 {
        let id = random_id();
        if !state.files.contains_key(&id)
            && !state.uploads.contains_key(&id)
            && !state.results.contains_key(&id)
        {
            return Ok(id);
        }
    }
    Err(capacity_error("storage", "unable to allocate a unique ID"))
}

fn random_id() -> String {
    format!("{:032x}", rand::random::<u128>())
}

fn capacity_error(task_type: &str, detail: &str) -> AppError {
    AppError::Processing {
        task_type: task_type.to_owned(),
        detail: detail.to_owned(),
    }
}

fn create_private_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;

        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir(path)
    }
}

fn file_access_error(error: std::io::Error) -> AppError {
    AppError::FileAccess {
        detail: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{ArtifactLookupError, FileArtifact, FileStore};

    fn artifact(id: &str, path: std::path::PathBuf) -> FileArtifact {
        FileArtifact {
            id: id.to_owned(),
            path,
            file_name: "sample.csv".to_owned(),
            extension: "csv".to_owned(),
            content_type: "text/csv".to_owned(),
            size_bytes: 8,
            created_at_unix: 0,
            expires_at_unix: 0,
            spreadsheet_metadata: None,
            owner_id: None,
        }
    }

    #[test]
    fn allocates_file_paths_inside_the_private_store_root() {
        let store = FileStore::new().expect("store should be created");
        let (id, path) = store
            .new_file_id_and_path("csv")
            .expect("file path should be allocated");

        assert!(FileStore::is_valid_id(&id));
        assert_eq!(path.parent(), Some(store.root().join("files").as_path()));
        assert_eq!(
            path.extension().and_then(|value| value.to_str()),
            Some("csv")
        );
    }

    #[test]
    fn validates_opaque_identifiers() {
        assert!(FileStore::is_valid_id("0123456789abcdef0123456789abcdef"));
        assert!(!FileStore::is_valid_id("../0123456789abcdef0123456789ab"));
        assert!(!FileStore::is_valid_id("not-an-id"));
    }

    #[test]
    fn stored_files_are_isolated_per_store_instance() {
        let owner = FileStore::new().expect("owner store should be created");
        let other = FileStore::new().expect("other store should be created");
        let (id, path) = owner
            .new_file_id_and_path("csv")
            .expect("file path should be allocated");
        owner
            .insert_file(artifact(&id, path))
            .expect("file should be stored");

        assert!(owner.file(&id).is_ok());
        assert!(matches!(
            other.file(&id),
            Err(ArtifactLookupError::NotFound)
        ));
    }

    #[test]
    fn expired_artifacts_are_reported_as_expired() {
        let store = FileStore::new().expect("store should be created");
        let (id, path) = store
            .new_file_id_and_path("csv")
            .expect("file path should be allocated");
        std::fs::write(&path, "a,b\n1,2\n").expect("fixture should be written");
        store
            .insert_file(artifact(&id, path))
            .expect("file should be stored");
        store.expire_all_for_test();

        assert!(matches!(store.file(&id), Err(ArtifactLookupError::Expired)));
    }

    #[test]
    fn deleting_a_file_also_removes_derived_results() {
        let store = FileStore::new().expect("store should be created");
        let (file_id, file_path) = store
            .new_file_id_and_path("csv")
            .expect("file path should be allocated");
        std::fs::write(&file_path, "a,b\n1,2\n").expect("fixture should be written");
        store
            .insert_file(artifact(&file_id, file_path))
            .expect("file should be stored");

        let (result_id, result_path) = store
            .new_result_id_and_path("csv")
            .expect("result path should be allocated");
        std::fs::write(&result_path, "x,y").expect("result fixture should be written");
        let result = super::ResultArtifact {
            id: result_id.clone(),
            path: result_path.clone(),
            file_name: "result.csv".to_owned(),
            content_type: "text/csv".to_owned(),
            format: None,
            worksheet: None,
            status: "completed",
            size_bytes: 3,
            input_files: Vec::new(),
            source_ids: vec![file_id.clone()],
            error: None,
            created_at_unix: 0,
            expires_at_unix: 0,
            owner_id: None,
        };
        store
            .insert_result(result)
            .expect("result should be stored");

        store
            .delete_file(&file_id)
            .expect("file and derived results should be deleted");

        assert!(matches!(
            store.result(&result_id),
            Err(ArtifactLookupError::NotFound)
        ));
        assert!(!result_path.exists());
    }

    #[test]
    fn background_cleanup_expires_old_files_and_protects_active_files() {
        let store = FileStore::new().expect("store should initialize");
        let (file_id, path) = store
            .new_file_id_and_path("txt")
            .expect("path should be allocated");
        std::fs::write(&path, b"active-content").expect("temp file should be written");
        store
            .insert_file(FileArtifact {
                id: file_id.clone(),
                path: path.clone(),
                file_name: "active.txt".to_owned(),
                extension: "txt".to_owned(),
                content_type: "text/plain".to_owned(),
                size_bytes: 14,
                created_at_unix: super::created_at_unix(),
                expires_at_unix: super::expires_at_unix(),
                spreadsheet_metadata: None,
                owner_id: None,
            })
            .expect("file should be inserted");

        let guard = store.acquire_active(std::slice::from_ref(&file_id));
        store.expire_all_for_test();
        let report_while_active = store.cleanup_expired().expect("cleanup should run");
        assert_eq!(report_while_active.removed_files, 0);
        assert!(path.exists());

        drop(guard);
        let report_after_drop = store.cleanup_expired().expect("cleanup should run");
        assert_eq!(report_after_drop.removed_files, 1);
        assert!(!path.exists());
    }

    #[test]
    fn persisted_metadata_recovers_after_store_restart() {
        let root = std::env::temp_dir().join(format!(
            "filework-restart-test-{:032x}",
            rand::random::<u128>()
        ));
        let (file_id, res_id);
        {
            let store1 = FileStore::with_root_and_ttl(
                Some(root.clone()),
                std::time::Duration::from_secs(600),
            )
            .expect("store1 should initialize");
            let (fid, fpath) = store1.new_file_id_and_path("txt").unwrap();
            std::fs::write(&fpath, b"persisted").unwrap();
            store1
                .insert_file(FileArtifact {
                    id: fid.clone(),
                    path: fpath,
                    file_name: "persisted.txt".to_owned(),
                    extension: "txt".to_owned(),
                    content_type: "text/plain".to_owned(),
                    size_bytes: 9,
                    created_at_unix: super::created_at_unix(),
                    expires_at_unix: super::expires_at_unix(),
                    spreadsheet_metadata: None,
                    owner_id: None,
                })
                .unwrap();

            let (rid, rpath) = store1.new_result_id_and_path("txt").unwrap();
            std::fs::write(&rpath, b"out").unwrap();
            store1
                .insert_result(super::ResultArtifact {
                    id: rid.clone(),
                    path: rpath,
                    file_name: "out.txt".to_owned(),
                    content_type: "text/plain".to_owned(),
                    format: None,
                    worksheet: None,
                    status: "completed",
                    size_bytes: 3,
                    input_files: Vec::new(),
                    source_ids: vec![fid.clone()],
                    error: None,
                    created_at_unix: super::created_at_unix(),
                    expires_at_unix: super::expires_at_unix(),
                    owner_id: None,
                })
                .unwrap();
            file_id = fid;
            res_id = rid;
        }

        let store2 =
            FileStore::with_root_and_ttl(Some(root.clone()), std::time::Duration::from_secs(600))
                .expect("store2 should recover");
        let recovered_file = store2.file(&file_id).expect("file should recover");
        assert_eq!(recovered_file.file_name, "persisted.txt");
        let recovered_res = store2.result(&res_id).expect("result should recover");
        assert_eq!(recovered_res.file_name, "out.txt");

        let _ = std::fs::remove_dir_all(&root);
    }
}
