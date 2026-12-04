use std::path::PathBuf;

use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMetadata {
    pub file_name: String,
    pub content_type: Option<String>,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessingContext {
    pub task_id: String,
    pub correlation_id: String,
    pub workspace_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessingFile {
    pub path: PathBuf,
    pub metadata: FileMetadata,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProcessInput {
    pub files: Vec<ProcessingFile>,
    pub parameters: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProcessOutput {
    pub files: Vec<ProcessingFile>,
}
