use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use serde_json::{json, Value};
use tokio::sync::Semaphore;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

use crate::{
    error::AppError,
    processing::{ProcessInput, ProcessOutput, ProcessingContext},
    processor::{param, InputFileSpec, Processor, ProcessorFuture, ProcessorMetadata},
    registry::TaskRegistry,
};

use super::tabular::{
    canonical_workspace, ensure_output_path, invalid_parameter, output_path, processing_error,
    processing_file, validate_inputs,
};

const MAX_ARCHIVE_INPUTS: usize = 100;
const MAX_ARCHIVE_ENTRIES: usize = 20_000;
const MAX_ARCHIVE_PATH_BYTES: usize = 1_024;
const MAX_ARCHIVE_COMPONENT_BYTES: usize = 255;
const MAX_ARCHIVE_PATH_DEPTH: usize = 64;
const MAX_ARCHIVE_EXPANDED_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ARCHIVE_OUTPUT_BYTES: u64 = 100 * 1024 * 1024;
const MAX_EXTRACTED_FILES: usize = 1_000;
const MAX_RENAME_ENTRIES: usize = 1_000;
const ARCHIVE_CONTENT_TYPE: &str = "application/zip";
const LISTING_CONTENT_TYPE: &str = "text/plain; charset=utf-8";

const ARCHIVE_TASKS: [ArchiveTask; 4] = [
    ArchiveTask::ZipCreator,
    ArchiveTask::ZipExtractor,
    ArchiveTask::ContentListing,
    ArchiveTask::FileRenamer,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArchiveTask {
    ZipCreator,
    ZipExtractor,
    ContentListing,
    FileRenamer,
}

impl ArchiveTask {
    fn id(self) -> &'static str {
        match self {
            Self::ZipCreator => "archive.zip_creator",
            Self::ZipExtractor => "archive.zip_extractor",
            Self::ContentListing => "archive.content_listing",
            Self::FileRenamer => "archive.file_renamer",
        }
    }
}

pub fn task_ids() -> [&'static str; 4] {
    ARCHIVE_TASKS.map(ArchiveTask::id)
}

pub fn register_processors(
    registry: &mut TaskRegistry,
    max_file_size_bytes: u64,
) -> Result<(), AppError> {
    if max_file_size_bytes == 0 {
        return Err(AppError::Configuration {
            detail: "file size limit must be greater than zero".to_owned(),
        });
    }
    let concurrency = Arc::new(Semaphore::new(2));
    for task in ARCHIVE_TASKS {
        registry.register(Arc::new(ArchiveProcessor {
            task,
            concurrency: Arc::clone(&concurrency),
            max_file_size_bytes,
        }))?;
    }
    Ok(())
}

struct ArchiveProcessor {
    task: ArchiveTask,
    concurrency: Arc<Semaphore>,
    max_file_size_bytes: u64,
}

impl Processor for ArchiveProcessor {
    fn task_type(&self) -> &'static str {
        self.task.id()
    }

    fn supported_input_formats(&self) -> &'static [&'static str] {
        match self.task {
            ArchiveTask::ZipCreator => &[],
            ArchiveTask::ZipExtractor | ArchiveTask::ContentListing | ArchiveTask::FileRenamer => {
                &["zip"]
            }
        }
    }

    fn supported_output_formats(&self) -> &'static [&'static str] {
        match self.task {
            ArchiveTask::ZipCreator | ArchiveTask::FileRenamer => &["zip"],
            ArchiveTask::ZipExtractor => &[],
            ArchiveTask::ContentListing => &["txt"],
        }
    }

    fn metadata(&self) -> ProcessorMetadata {
        let (display_name, description, max_files, parameters, output_description) = match self.task
        {
            ArchiveTask::ZipCreator => (
                "Create ZIP",
                "Bundle 1 to 100 files into a compressed ZIP archive.",
                MAX_ARCHIVE_INPUTS,
                vec![],
                "ZIP archive containing all input files.",
            ),
            ArchiveTask::ZipExtractor => (
                "Extract ZIP",
                "Safely extract all or selected files from a ZIP archive with path-traversal and size checks.",
                1,
                vec![param(
                    "selected_entries",
                    "array<string>",
                    false,
                    "Optional list of archive entry paths to extract (defaults to all entries)",
                    None,
                    &[],
                )],
                "Extracted files from the ZIP archive.",
            ),
            ArchiveTask::ContentListing => (
                "List Archive Contents",
                "Inspect entries and uncompressed sizes inside a ZIP archive.",
                1,
                vec![],
                "UTF-8 text report listing archive entries and sizes.",
            ),
            ArchiveTask::FileRenamer => (
                "Rename Archive Files",
                "Rename entries inside a ZIP archive without altering file contents.",
                1,
                vec![param(
                    "renames",
                    "object<string, string>",
                    true,
                    "Map of existing entry path to new entry path",
                    None,
                    &[],
                )],
                "ZIP archive with renamed entries.",
            ),
        };
        ProcessorMetadata {
            task_id: self.task.id(),
            display_name,
            category: "archive",
            description,
            supported_input_formats: self.supported_input_formats(),
            input_files: InputFileSpec {
                min_files: 1,
                max_files,
                optional_files: 0,
            },
            parameters,
            default_configuration: json!({}),
            supported_output_formats: self.supported_output_formats(),
            output_description,
            supports_multiple_inputs: max_files > 1,
            preview_capable: true,
            workflow_compatible: true,
        }
    }

    fn process<'a>(
        &'a self,
        context: &'a ProcessingContext,
        input: ProcessInput,
    ) -> ProcessorFuture<'a> {
        Box::pin(async move {
            let permit = Arc::clone(&self.concurrency)
                .acquire_owned()
                .await
                .map_err(|error| processing_error(self.task.id(), error))?;
            let task = self.task;
            let max_file_size_bytes = self.max_file_size_bytes;
            let context = context.clone();
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                execute_task(task, max_file_size_bytes, &context, input)
            })
            .await
            .map_err(|error| processing_error(task.id(), error))?
        })
    }
}

#[derive(Clone)]
struct ArchiveEntry {
    index: usize,
    name: String,
    normalized_name: String,
    relative_path: PathBuf,
    size: u64,
    is_dir: bool,
    is_symlink: bool,
    encrypted: bool,
}

struct ArchiveInspection {
    entries: Vec<ArchiveEntry>,
    expanded_bytes: u64,
}

fn execute_task(
    task: ArchiveTask,
    max_file_size_bytes: u64,
    context: &ProcessingContext,
    input: ProcessInput,
) -> Result<ProcessOutput, AppError> {
    let task_id = task.id();
    let max_files = if task == ArchiveTask::ZipCreator {
        MAX_ARCHIVE_INPUTS
    } else {
        1
    };
    if input.files.is_empty() || input.files.len() > max_files {
        let expected = if task == ArchiveTask::ZipCreator {
            format!("between 1 and {MAX_ARCHIVE_INPUTS} files")
        } else {
            "exactly one ZIP archive".to_owned()
        };
        return Err(invalid_parameter(
            task_id,
            "files",
            &format!("expected {expected}"),
        ));
    }

    let workspace = canonical_workspace(&context.workspace_dir, task_id)?;
    let paths = validate_inputs(task_id, &workspace, &input, max_file_size_bytes)?;
    if task == ArchiveTask::ZipCreator {
        create_zip(
            task_id,
            max_file_size_bytes,
            &workspace,
            context,
            &input,
            &paths,
        )
    } else {
        require_zip(&paths[0])?;
        let inspection = inspect_archive(task_id, &paths[0])?;
        match task {
            ArchiveTask::ZipExtractor => extract_zip(
                task_id,
                &workspace,
                context,
                &paths[0],
                &input.parameters,
                inspection,
            ),
            ArchiveTask::ContentListing => list_archive(task_id, &workspace, context, inspection),
            ArchiveTask::FileRenamer => rename_archive(
                task_id,
                &workspace,
                context,
                &paths[0],
                &input.parameters,
                inspection,
            ),
            ArchiveTask::ZipCreator => unreachable!(),
        }
    }
}

fn create_zip(
    task_id: &str,
    max_file_size_bytes: u64,
    workspace: &Path,
    context: &ProcessingContext,
    input: &ProcessInput,
    paths: &[PathBuf],
) -> Result<ProcessOutput, AppError> {
    let names = input
        .files
        .iter()
        .map(|file| {
            let name = &file.metadata.file_name;
            let normalized = normalized_archive_name(task_id, name, false)?;
            if normalized.contains('/') {
                return Err(invalid_parameter(
                    task_id,
                    "files",
                    "ZIP creator accepts files with plain filenames only",
                ));
            }
            Ok(normalized)
        })
        .collect::<Result<Vec<_>, _>>()?;
    validate_name_set(
        task_id,
        &names
            .iter()
            .map(|name| (name.as_str(), false))
            .collect::<Vec<_>>(),
    )?;

    let mut expanded_bytes = 0u64;
    for path in paths {
        let size = fs::metadata(path)
            .map_err(|error| processing_error(task_id, error))?
            .len();
        expanded_bytes = expanded_bytes
            .checked_add(size)
            .filter(|total| *total <= MAX_ARCHIVE_EXPANDED_BYTES)
            .ok_or_else(|| AppError::FileTooLarge {
                size_bytes: expanded_bytes.saturating_add(size),
                max_bytes: MAX_ARCHIVE_EXPANDED_BYTES,
            })?;
    }

    let output_path = output_path(workspace, context, "created.zip");
    ensure_output_path(task_id, &output_path)?;
    let mut created = false;
    let result = (|| {
        let output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output_path)
            .map_err(|error| processing_error(task_id, error))?;
        created = true;
        let mut writer = ZipWriter::new(output);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let mut written_bytes = 0u64;
        for (path, name) in paths.iter().zip(names.iter()) {
            writer
                .start_file(name, options)
                .map_err(|error| processing_error(task_id, error))?;
            let mut source = File::open(path).map_err(|error| processing_error(task_id, error))?;
            let file_limit = written_bytes
                .checked_add(max_file_size_bytes)
                .unwrap_or(MAX_ARCHIVE_EXPANDED_BYTES)
                .min(MAX_ARCHIVE_EXPANDED_BYTES);
            copy_limited(
                task_id,
                &mut source,
                &mut writer,
                &mut written_bytes,
                file_limit,
            )?;
        }
        finish_zip(task_id, writer)?;
        check_output_size(task_id, &output_path)?;
        Ok(())
    })();
    if result.is_err() && created {
        let _ = fs::remove_file(&output_path);
    }
    finish_single_output(task_id, output_path, result, ARCHIVE_CONTENT_TYPE)
}

fn extract_zip(
    task_id: &str,
    workspace: &Path,
    context: &ProcessingContext,
    archive_path: &Path,
    parameters: &Value,
    inspection: ArchiveInspection,
) -> Result<ProcessOutput, AppError> {
    let selected_set: Option<std::collections::HashSet<String>> = match parameters
        .get("selected_entries")
    {
        Some(raw) => {
            let arr = raw.as_array().ok_or_else(|| {
                invalid_parameter(task_id, "selected_entries", "must be an array")
            })?;
            if arr.is_empty() {
                None
            } else {
                let mut set = std::collections::HashSet::with_capacity(arr.len());
                for item in arr {
                    let s = item.as_str().ok_or_else(|| {
                        invalid_parameter(task_id, "selected_entries", "entries must be strings")
                    })?;
                    set.insert(s.replace('\\', "/").trim_start_matches('/').to_owned());
                }
                Some(set)
            }
        }
        None => None,
    };
    if inspection.expanded_bytes > MAX_ARCHIVE_OUTPUT_BYTES {
        return Err(AppError::FileTooLarge {
            size_bytes: inspection.expanded_bytes,
            max_bytes: MAX_ARCHIVE_OUTPUT_BYTES,
        });
    }
    if inspection.entries.iter().any(|entry| entry.is_symlink) {
        return Err(processing_error(
            task_id,
            "symbolic links are not allowed in extracted archives",
        ));
    }
    if inspection.entries.iter().any(|entry| entry.encrypted) {
        return Err(processing_error(
            task_id,
            "encrypted ZIP entries cannot be extracted",
        ));
    }
    let file_count = inspection
        .entries
        .iter()
        .filter(|entry| !entry.is_dir)
        .count();
    if file_count > MAX_EXTRACTED_FILES {
        return Err(processing_error(
            task_id,
            format!("archive contains more than {MAX_EXTRACTED_FILES} files"),
        ));
    }

    let output_root = output_path(workspace, context, "extracted");
    ensure_output_path(task_id, &output_root)?;
    fs::create_dir(&output_root).map_err(|error| processing_error(task_id, error))?;
    let result = (|| {
        let file = File::open(archive_path).map_err(|error| processing_error(task_id, error))?;
        let mut archive =
            ZipArchive::new(file).map_err(|error| processing_error(task_id, error))?;
        let mut outputs = Vec::with_capacity(file_count);
        let mut expanded_bytes = 0u64;
        for entry_info in &inspection.entries {
            if let Some(filter) = &selected_set {
                if entry_info.is_dir {
                    continue;
                }
                let rel = entry_info
                    .relative_path
                    .to_string_lossy()
                    .replace('\\', "/");
                if !filter.contains(&rel) {
                    continue;
                }
            }
            let target = output_root.join(&entry_info.relative_path);
            if entry_info.is_dir {
                fs::create_dir_all(&target).map_err(|error| processing_error(task_id, error))?;
                continue;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|error| processing_error(task_id, error))?;
            }
            let mut target_file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
                .map_err(|error| processing_error(task_id, error))?;
            let mut source = archive
                .by_index(entry_info.index)
                .map_err(|error| processing_error(task_id, error))?;
            copy_limited(
                task_id,
                &mut source,
                &mut target_file,
                &mut expanded_bytes,
                MAX_ARCHIVE_OUTPUT_BYTES,
            )?;
            target_file
                .flush()
                .map_err(|error| processing_error(task_id, error))?;
            outputs.push(processing_file(
                task_id,
                target,
                "application/octet-stream",
            )?);
        }
        Ok(ProcessOutput { files: outputs })
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&output_root);
    }
    result
}

fn list_archive(
    task_id: &str,
    workspace: &Path,
    context: &ProcessingContext,
    inspection: ArchiveInspection,
) -> Result<ProcessOutput, AppError> {
    let mut listing = String::new();
    for entry in &inspection.entries {
        let kind = if entry.is_symlink {
            "symlink"
        } else if entry.is_dir {
            "directory"
        } else {
            "file"
        };
        let encrypted = if entry.encrypted { "\tencrypted" } else { "" };
        listing.push_str(&format!(
            "{kind}\t{}\t{}{encrypted}\n",
            entry.size, entry.name
        ));
        if listing.len() as u64 > MAX_ARCHIVE_OUTPUT_BYTES {
            return Err(AppError::FileTooLarge {
                size_bytes: listing.len() as u64,
                max_bytes: MAX_ARCHIVE_OUTPUT_BYTES,
            });
        }
    }
    if listing.is_empty() {
        listing.push_str("Archive contains no entries.\n");
    }

    let path = output_path(workspace, context, "contents.txt");
    let result = write_new_file(task_id, &path, listing.as_bytes());
    finish_single_output(task_id, path, result, LISTING_CONTENT_TYPE)
}

fn rename_archive(
    task_id: &str,
    workspace: &Path,
    context: &ProcessingContext,
    archive_path: &Path,
    parameters: &Value,
    inspection: ArchiveInspection,
) -> Result<ProcessOutput, AppError> {
    if inspection.entries.iter().any(|entry| entry.is_symlink) {
        return Err(processing_error(
            task_id,
            "symbolic links are not allowed in renamed archives",
        ));
    }
    if inspection.entries.iter().any(|entry| entry.encrypted) {
        return Err(processing_error(
            task_id,
            "encrypted ZIP entries cannot be renamed",
        ));
    }
    let renames = parse_renames(task_id, parameters)?;
    let entry_by_name = inspection
        .entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry))
        .collect::<HashMap<_, _>>();
    for old_name in renames.keys() {
        let entry = entry_by_name.get(old_name.as_str()).ok_or_else(|| {
            invalid_parameter(
                task_id,
                "renames",
                &format!("archive does not contain the entry {old_name}"),
            )
        })?;
        if entry.is_dir {
            return Err(invalid_parameter(
                task_id,
                "renames",
                "directory entries cannot be renamed",
            ));
        }
    }
    let renamed_names = inspection
        .entries
        .iter()
        .map(|entry| {
            let name = renames
                .get(&entry.name)
                .cloned()
                .unwrap_or_else(|| entry.name.clone());
            Ok((name, entry.is_dir))
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    validate_name_set(
        task_id,
        &renamed_names
            .iter()
            .map(|(name, is_dir)| (name.as_str(), *is_dir))
            .collect::<Vec<_>>(),
    )?;

    validate_archive_contents(task_id, archive_path, &inspection)?;
    let output_path = output_path(workspace, context, "renamed.zip");
    ensure_output_path(task_id, &output_path)?;
    let mut created = false;
    let result = (|| {
        let file = File::open(archive_path).map_err(|error| processing_error(task_id, error))?;
        let mut archive =
            ZipArchive::new(file).map_err(|error| processing_error(task_id, error))?;
        let comment = archive.comment().to_vec().into_boxed_slice();
        let output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output_path)
            .map_err(|error| processing_error(task_id, error))?;
        created = true;
        let mut writer = ZipWriter::new(output);
        writer
            .set_raw_comment(comment)
            .map_err(|error| processing_error(task_id, error))?;
        for (index, entry) in inspection.entries.iter().enumerate() {
            let name = &renamed_names[index].0;
            let source = archive
                .by_index_raw(entry.index)
                .map_err(|error| processing_error(task_id, error))?;
            writer
                .raw_copy_file_rename(source, name)
                .map_err(|error| processing_error(task_id, error))?;
        }
        finish_zip(task_id, writer)?;
        check_output_size(task_id, &output_path)?;
        Ok(())
    })();
    if result.is_err() && created {
        let _ = fs::remove_file(&output_path);
    }
    finish_single_output(task_id, output_path, result, ARCHIVE_CONTENT_TYPE)
}

fn inspect_archive(task_id: &str, path: &Path) -> Result<ArchiveInspection, AppError> {
    let file = File::open(path).map_err(|error| processing_error(task_id, error))?;
    let mut archive = ZipArchive::new(file).map_err(|error| processing_error(task_id, error))?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(processing_error(
            task_id,
            format!("archive contains more than {MAX_ARCHIVE_ENTRIES} entries"),
        ));
    }

    let mut entries = Vec::with_capacity(archive.len());
    let mut expanded_bytes = 0u64;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|error| processing_error(task_id, error))?;
        let name = entry
            .name()
            .map_err(|error| processing_error(task_id, error))?
            .into_owned();
        if entry.enclosed_name().is_none() {
            return Err(processing_error(
                task_id,
                format!("archive entry has an unsafe path: {name}"),
            ));
        }
        let is_dir = entry.is_dir();
        let normalized_name = normalized_archive_name(task_id, &name, is_dir)?;
        if is_dir && entry.size() != 0 {
            return Err(processing_error(
                task_id,
                "archive directory entries must not contain file data",
            ));
        }
        expanded_bytes = expanded_bytes
            .checked_add(entry.size())
            .filter(|size| *size <= MAX_ARCHIVE_EXPANDED_BYTES)
            .ok_or_else(|| AppError::FileTooLarge {
                size_bytes: expanded_bytes.saturating_add(entry.size()),
                max_bytes: MAX_ARCHIVE_EXPANDED_BYTES,
            })?;
        let relative_path = safe_relative_path(task_id, &name, is_dir)?;
        entries.push(ArchiveEntry {
            index,
            name,
            normalized_name,
            relative_path,
            size: entry.size(),
            is_dir,
            is_symlink: entry.is_symlink(),
            encrypted: entry.encrypted(),
        });
    }
    validate_name_set(
        task_id,
        &entries
            .iter()
            .map(|entry| (entry.normalized_name.as_str(), entry.is_dir))
            .collect::<Vec<_>>(),
    )?;
    Ok(ArchiveInspection {
        entries,
        expanded_bytes,
    })
}

fn validate_archive_contents(
    task_id: &str,
    archive_path: &Path,
    inspection: &ArchiveInspection,
) -> Result<(), AppError> {
    let file = File::open(archive_path).map_err(|error| processing_error(task_id, error))?;
    let mut archive = ZipArchive::new(file).map_err(|error| processing_error(task_id, error))?;
    let mut expanded_bytes = 0u64;
    for entry_info in &inspection.entries {
        if entry_info.is_dir {
            continue;
        }
        let mut entry = archive
            .by_index(entry_info.index)
            .map_err(|error| processing_error(task_id, error))?;
        copy_limited(
            task_id,
            &mut entry,
            &mut io::sink(),
            &mut expanded_bytes,
            MAX_ARCHIVE_EXPANDED_BYTES,
        )?;
    }
    Ok(())
}

fn parse_renames(task_id: &str, parameters: &Value) -> Result<HashMap<String, String>, AppError> {
    let object = parameters
        .get("renames")
        .and_then(Value::as_object)
        .ok_or_else(|| invalid_parameter(task_id, "renames", "must be an object"))?;
    if object.is_empty() {
        return Err(invalid_parameter(
            task_id,
            "renames",
            "provide at least one entry rename",
        ));
    }
    if object.len() > MAX_RENAME_ENTRIES {
        return Err(invalid_parameter(
            task_id,
            "renames",
            &format!("no more than {MAX_RENAME_ENTRIES} files can be renamed at once"),
        ));
    }
    object
        .iter()
        .map(|(old_name, new_name)| {
            let new_name = new_name.as_str().ok_or_else(|| {
                invalid_parameter(task_id, "renames", "each new name must be a string")
            })?;
            let normalized = normalized_archive_name(task_id, new_name, false)?;
            Ok((old_name.clone(), normalized))
        })
        .collect()
}

fn normalized_archive_name(task_id: &str, name: &str, is_dir: bool) -> Result<String, AppError> {
    safe_relative_path(task_id, name, is_dir)?;
    Ok(if is_dir {
        name.strip_suffix('/').unwrap_or(name).to_owned()
    } else {
        name.to_owned()
    })
}

fn safe_relative_path(task_id: &str, name: &str, is_dir: bool) -> Result<PathBuf, AppError> {
    let invalid = || processing_error(task_id, "archive contains an unsafe entry path");
    if name.is_empty()
        || name.len() > MAX_ARCHIVE_PATH_BYTES
        || name.starts_with('/')
        || name.starts_with('\\')
        || name.contains('\\')
        || name.contains(':')
        || name.chars().any(char::is_control)
        || (!is_dir && name.ends_with('/'))
        || (is_dir && name.ends_with("//"))
    {
        return Err(invalid());
    }
    let normalized = if is_dir {
        name.strip_suffix('/').unwrap_or(name)
    } else {
        name
    };
    let components = normalized.split('/').collect::<Vec<_>>();
    if components.is_empty() || components.len() > MAX_ARCHIVE_PATH_DEPTH {
        return Err(invalid());
    }
    let mut relative = PathBuf::new();
    for component in components {
        if component.is_empty()
            || component == "."
            || component == ".."
            || component.len() > MAX_ARCHIVE_COMPONENT_BYTES
            || component.ends_with([' ', '.'])
            || is_windows_device_name(component)
        {
            return Err(invalid());
        }
        relative.push(component);
    }
    Ok(relative)
}

fn is_windows_device_name(component: &str) -> bool {
    let base = component
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (base.len() == 4
        && (base.starts_with("COM") || base.starts_with("LPT"))
        && matches!(base.as_bytes()[3], b'1'..=b'9'))
}

fn validate_name_set(task_id: &str, names: &[(&str, bool)]) -> Result<(), AppError> {
    let mut seen_names = HashSet::with_capacity(names.len());
    let mut file_names = HashSet::new();
    let mut parent_names = HashSet::new();
    for (name, is_dir) in names {
        let normalized = if *is_dir {
            name.strip_suffix('/').unwrap_or(name)
        } else {
            name
        };
        let key = normalized.to_lowercase();
        if !seen_names.insert(key.clone()) {
            return Err(processing_error(
                task_id,
                "archive contains duplicate or case-colliding entry names",
            ));
        }
        let components = key.split('/').collect::<Vec<_>>();
        let mut prefix = String::new();
        for component in components.iter().take(components.len().saturating_sub(1)) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(component);
            if file_names.contains(&prefix) {
                return Err(processing_error(
                    task_id,
                    "archive entry conflicts with a file in its parent path",
                ));
            }
            parent_names.insert(prefix.clone());
        }
        if !*is_dir {
            if parent_names.contains(&key) {
                return Err(processing_error(
                    task_id,
                    "archive file conflicts with an existing child path",
                ));
            }
            file_names.insert(key);
        }
    }
    Ok(())
}

fn require_zip(path: &Path) -> Result<(), AppError> {
    let extension = path.extension().and_then(|value| value.to_str());
    if extension.is_some_and(|value| value.eq_ignore_ascii_case("zip")) {
        Ok(())
    } else {
        Err(AppError::UnsupportedFileFormat {
            extension: extension.unwrap_or_default().to_owned(),
        })
    }
}

fn copy_limited<R: Read, W: Write>(
    task_id: &str,
    reader: &mut R,
    writer: &mut W,
    total_bytes: &mut u64,
    max_bytes: u64,
) -> Result<(), AppError> {
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| processing_error(task_id, error))?;
        if count == 0 {
            break;
        }
        let next_total = total_bytes
            .checked_add(count as u64)
            .ok_or_else(|| processing_error(task_id, "expanded size overflow"))?;
        if next_total > max_bytes {
            return Err(AppError::FileTooLarge {
                size_bytes: next_total,
                max_bytes,
            });
        }
        writer
            .write_all(&buffer[..count])
            .map_err(|error| processing_error(task_id, error))?;
        *total_bytes = next_total;
    }
    Ok(())
}

fn finish_zip<W: Write + io::Seek>(task_id: &str, writer: ZipWriter<W>) -> Result<W, AppError> {
    writer
        .finish()
        .map_err(|error| processing_error(task_id, error))
}

fn write_new_file(task_id: &str, path: &Path, contents: &[u8]) -> Result<(), AppError> {
    ensure_output_path(task_id, path)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| processing_error(task_id, error))?;
    let result = output
        .write_all(contents)
        .and_then(|()| output.flush())
        .map_err(|error| processing_error(task_id, error));
    drop(output);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

fn check_output_size(task_id: &str, path: &Path) -> Result<(), AppError> {
    let size_bytes = fs::metadata(path)
        .map_err(|error| processing_error(task_id, error))?
        .len();
    if size_bytes > MAX_ARCHIVE_OUTPUT_BYTES {
        return Err(AppError::FileTooLarge {
            size_bytes,
            max_bytes: MAX_ARCHIVE_OUTPUT_BYTES,
        });
    }
    Ok(())
}

fn finish_single_output(
    task_id: &str,
    path: PathBuf,
    result: Result<(), AppError>,
    content_type: &str,
) -> Result<ProcessOutput, AppError> {
    result?;
    match processing_file(task_id, path.clone(), content_type) {
        Ok(file) => Ok(ProcessOutput { files: vec![file] }),
        Err(error) => {
            let _ = fs::remove_file(path);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{Read, Write},
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    use serde_json::json;
    use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

    use super::{execute_task, task_ids, ArchiveTask};
    use crate::{
        config::DEFAULT_MAX_FILE_SIZE_BYTES,
        error::AppError,
        processing::{
            FileMetadata, ProcessInput, ProcessOutput, ProcessingContext, ProcessingFile,
        },
        registry::TaskRegistry,
    };

    struct TestWorkspace(PathBuf);

    impl TestWorkspace {
        fn new() -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "filework-archive-test-{}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("workspace should be created");
            Self(path)
        }

        fn file(&self, name: &str, bytes: &[u8]) -> ProcessingFile {
            let path = self.0.join(name);
            fs::write(&path, bytes).expect("fixture should be written");
            processing_file(&path)
        }

        fn zip(&self, name: &str, entries: &[(&str, &[u8])]) -> ProcessingFile {
            let path = self.0.join(name);
            let file = fs::File::create(&path).expect("ZIP fixture should be created");
            let mut writer = ZipWriter::new(file);
            for (entry_name, contents) in entries {
                writer
                    .start_file(*entry_name, SimpleFileOptions::default())
                    .expect("ZIP entry should start");
                writer
                    .write_all(contents)
                    .expect("ZIP entry contents should be written");
            }
            writer.finish().expect("ZIP fixture should finish");
            processing_file(&path)
        }

        fn context(&self, task_id: &str) -> ProcessingContext {
            ProcessingContext {
                task_id: task_id.to_owned(),
                correlation_id: "archive-test".to_owned(),
                workspace_dir: self.0.clone(),
            }
        }
    }

    impl Drop for TestWorkspace {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn processing_file(path: &Path) -> ProcessingFile {
        let metadata = fs::metadata(path).expect("fixture should exist");
        ProcessingFile {
            path: path.to_owned(),
            metadata: FileMetadata {
                file_name: path
                    .file_name()
                    .expect("fixture has a filename")
                    .to_string_lossy()
                    .into_owned(),
                content_type: None,
                size_bytes: metadata.len(),
            },
        }
    }

    fn run(
        task: ArchiveTask,
        workspace: &TestWorkspace,
        files: Vec<ProcessingFile>,
        parameters: serde_json::Value,
    ) -> Result<ProcessOutput, AppError> {
        execute_task(
            task,
            DEFAULT_MAX_FILE_SIZE_BYTES,
            &workspace.context(task.id()),
            ProcessInput { files, parameters },
        )
    }

    #[test]
    fn registers_four_archive_tasks() {
        let mut registry = TaskRegistry::new();
        super::register_processors(&mut registry, DEFAULT_MAX_FILE_SIZE_BYTES)
            .expect("archive tasks should register");
        assert_eq!(registry.len(), 4);
        assert_eq!(task_ids().len(), 4);
        for task_id in task_ids() {
            assert_eq!(
                registry
                    .get(task_id)
                    .expect("archive task should be registered")
                    .task_type(),
                task_id
            );
        }
    }

    #[test]
    fn creates_a_zip_from_files_in_input_order() {
        let workspace = TestWorkspace::new();
        let first = workspace.file("first.txt", b"first");
        let second = workspace.file("second.txt", b"second");
        let output = run(
            ArchiveTask::ZipCreator,
            &workspace,
            vec![first, second],
            json!({}),
        )
        .expect("ZIP creation should succeed");
        let file = fs::File::open(&output.files[0].path).expect("ZIP output should exist");
        let mut archive = ZipArchive::new(file).expect("output should be a valid ZIP");
        let mut first_entry = archive.by_index(0).unwrap();
        assert_eq!(first_entry.name().unwrap(), "first.txt");
        let mut first_contents = String::new();
        first_entry.read_to_string(&mut first_contents).unwrap();
        drop(first_entry);
        assert_eq!(first_contents, "first");
        let mut second_entry = archive.by_index(1).unwrap();
        assert_eq!(second_entry.name().unwrap(), "second.txt");
        let mut second_contents = String::new();
        second_entry.read_to_string(&mut second_contents).unwrap();
        assert_eq!(second_contents, "second");
    }

    #[test]
    fn extracts_nested_files_inside_a_new_workspace_directory() {
        let workspace = TestWorkspace::new();
        let archive = workspace.zip(
            "input.zip",
            &[("nested/first.txt", b"first"), ("second.txt", b"second")],
        );
        let output = run(
            ArchiveTask::ZipExtractor,
            &workspace,
            vec![archive],
            json!({}),
        )
        .expect("ZIP extraction should succeed");
        assert_eq!(output.files.len(), 2);
        let nested = output
            .files
            .iter()
            .find(|file| file.metadata.file_name == "first.txt")
            .expect("nested file should be returned");
        assert_eq!(
            fs::read_to_string(&nested.path).expect("nested file should be extracted"),
            "first"
        );
        let canonical_workspace = workspace.0.canonicalize().unwrap();
        assert!(output.files.iter().all(|file| {
            file.path
                .canonicalize()
                .unwrap()
                .starts_with(&canonical_workspace)
        }));
    }

    #[test]
    fn rejects_archive_path_traversal_without_writing_outside_the_extraction_root() {
        let workspace = TestWorkspace::new();
        let archive = workspace.zip("malicious.zip", &[("../escape.txt", b"escape")]);
        let result = run(
            ArchiveTask::ZipExtractor,
            &workspace,
            vec![archive],
            json!({}),
        );
        assert!(result.is_err());
        assert!(!workspace.0.join("escape.txt").exists());
    }

    #[test]
    fn refuses_to_extract_symbolic_link_entries() {
        let workspace = TestWorkspace::new();
        let archive_path = workspace.0.join("symlink.zip");
        let file = fs::File::create(&archive_path).expect("ZIP fixture should be created");
        let mut writer = ZipWriter::new(file);
        writer
            .add_symlink("link.txt", "../outside.txt", SimpleFileOptions::default())
            .expect("symbolic link fixture should be added");
        writer.finish().expect("ZIP fixture should finish");
        let archive = processing_file(&archive_path);

        assert!(run(
            ArchiveTask::ZipExtractor,
            &workspace,
            vec![archive],
            json!({}),
        )
        .is_err());
        assert!(!workspace.0.join("archivezipextractor-extracted").exists());
    }

    #[test]
    fn lists_archive_entry_names_and_sizes() {
        let workspace = TestWorkspace::new();
        let archive = workspace.zip(
            "input.zip",
            &[("first.txt", b"123"), ("nested/second.txt", b"12")],
        );
        let output = run(
            ArchiveTask::ContentListing,
            &workspace,
            vec![archive],
            json!({}),
        )
        .expect("archive listing should succeed");
        let listing =
            fs::read_to_string(&output.files[0].path).expect("listing output should be readable");
        assert!(listing.contains("file\t3\tfirst.txt"));
        assert!(listing.contains("file\t2\tnested/second.txt"));
    }

    #[test]
    fn listing_does_not_remove_an_existing_output_file() {
        let workspace = TestWorkspace::new();
        let archive = workspace.zip("input.zip", &[("first.txt", b"first")]);
        let existing_output = workspace.0.join("archivecontentlisting-contents.txt");
        fs::write(&existing_output, b"keep").expect("existing output should be written");

        assert!(run(
            ArchiveTask::ContentListing,
            &workspace,
            vec![archive],
            json!({}),
        )
        .is_err());
        assert_eq!(fs::read(existing_output).unwrap(), b"keep");
    }

    #[test]
    fn renames_archive_entries_without_changing_their_contents() {
        let workspace = TestWorkspace::new();
        let archive = workspace.zip("input.zip", &[("old.txt", b"unchanged")]);
        let output = run(
            ArchiveTask::FileRenamer,
            &workspace,
            vec![archive],
            json!({"renames": {"old.txt": "new.txt"}}),
        )
        .expect("archive entry rename should succeed");
        let file = fs::File::open(&output.files[0].path).expect("renamed ZIP should exist");
        let mut archive = ZipArchive::new(file).expect("renamed output should be a ZIP");
        let mut entry = archive.by_name("new.txt").expect("new name should exist");
        let mut contents = String::new();
        entry
            .read_to_string(&mut contents)
            .expect("renamed entry should be readable");
        drop(entry);
        assert_eq!(contents, "unchanged");
        assert!(archive.by_name("old.txt").is_err());
    }

    #[test]
    fn rejects_invalid_zip_input() {
        let workspace = TestWorkspace::new();
        let archive = workspace.file("invalid.zip", b"not a zip file");
        let result = run(
            ArchiveTask::ContentListing,
            &workspace,
            vec![archive],
            json!({}),
        );
        assert!(result.is_err());
    }

    #[test]
    fn rejects_archive_renames_that_would_collide() {
        let workspace = TestWorkspace::new();
        let archive = workspace.zip(
            "input.zip",
            &[("first.txt", b"first"), ("second.txt", b"second")],
        );
        let error = run(
            ArchiveTask::FileRenamer,
            &workspace,
            vec![archive],
            json!({"renames": {"first.txt": "second.txt"}}),
        )
        .expect_err("colliding archive names should be rejected");
        assert!(error.to_string().contains("duplicate"));
    }
}
