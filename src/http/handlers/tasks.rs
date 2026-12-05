use std::{sync::Arc, time::Duration};

use axum::{
    extract::{multipart::MultipartRejection, Multipart, Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};

use crate::{
    file_store::{created_at_unix, expires_at_unix, ResultArtifact},
    http::{
        dto::{JobData, OutputFileDto, SuccessEnvelope, TaskDto, TaskListData},
        errors::{ApiError, ApiResult},
        state::AppState,
    },
    processing::{FileMetadata, ProcessInput, ProcessingContext, ProcessingFile},
    validation::{validate_file, FileFormat},
};

use super::{content_type_for, safe_output_name, stream_field, validate_id, validate_upload_name};

const MULTI_INPUT_TASKS: &[&str] = &[
    "pdf.merge",
    "pdf.images_to_pdf",
    "image.bulk_rename",
    "spreadsheet.merge_sheets",
    "word.merger",
    "powerpoint.merger",
    "text.merger",
    "archive.zip_creator",
];

pub async fn list(State(state): State<AppState>) -> ApiResult<Json<SuccessEnvelope<TaskListData>>> {
    let tasks = state
        .registry
        .task_ids()
        .into_iter()
        .map(|task_id| {
            let processor = state.registry.get(task_id).expect("registered processor");
            let (inputs, outputs) = formats_for(task_id, &processor);
            TaskDto {
                task_id: task_id.to_owned(),
                category: processor.category().to_owned(),
                display_name: display_name(task_id),
                supported_input_formats: inputs,
                supported_output_formats: outputs,
                supports_multiple_inputs: MULTI_INPUT_TASKS.contains(&task_id),
            }
        })
        .collect::<Vec<_>>();
    let total = tasks.len();

    Ok(Json(SuccessEnvelope::new(
        TaskListData { tasks, total },
        "registered tasks retrieved",
    )))
}

pub async fn execute(
    State(state): State<AppState>,
    Path(task_id): Path<String>,
    multipart: Result<Multipart, MultipartRejection>,
) -> ApiResult<(StatusCode, Json<SuccessEnvelope<JobData>>)> {
    if task_id.is_empty()
        || task_id.len() > 64
        || !task_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(ApiError::bad_request("task ID is invalid"));
    }
    let processor = state.registry.get(&task_id).map_err(ApiError::from)?;
    let _task_permit = Arc::clone(&state.task_concurrency)
        .acquire_owned()
        .await
        .map_err(|_| ApiError::service_unavailable("task concurrency limit reached"))?;
    let mut multipart =
        multipart.map_err(|_| ApiError::bad_request("request must be multipart/form-data"))?;

    let (job_id, workspace) = state.files.new_job_dir()?;
    let mut files = Vec::new();
    let mut parameters = json!({});
    let mut source_ids = Vec::new();

    let result = read_multipart(
        &state,
        &mut multipart,
        processor.supported_input_formats(),
        &workspace,
        &mut files,
        &mut parameters,
        &mut source_ids,
    )
    .await;
    if let Err(error) = result {
        state.files.remove_job_dir(&workspace);
        return Err(error);
    }
    if files.is_empty() {
        state.files.remove_job_dir(&workspace);
        return Err(ApiError::bad_request("at least one input file is required"));
    }
    if files.len() > 1 && !MULTI_INPUT_TASKS.contains(&task_id.as_str()) {
        state.files.remove_job_dir(&workspace);
        return Err(ApiError::invalid_parameters(
            "this task supports only one input file",
        ));
    }

    let context = ProcessingContext {
        task_id: task_id.clone(),
        correlation_id: job_id.clone(),
        workspace_dir: workspace.clone(),
    };
    let input_metadata = files
        .iter()
        .map(|file| file.metadata.clone())
        .collect::<Vec<_>>();
    let input = ProcessInput { files, parameters };
    let timeout = Duration::from_secs(state.config.task_timeout_seconds);
    let processed = tokio::time::timeout(timeout, processor.process(&context, input)).await;

    let output = match processed {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => {
            state.files.remove_job_dir(&workspace);
            return Err(error.into());
        }
        Err(_) => {
            state.files.remove_job_dir(&workspace);
            return Err(ApiError::service_unavailable("task execution timed out"));
        }
    };

    match persist_outputs(
        &state,
        &workspace,
        output,
        &input_metadata,
        &source_ids,
        &task_id,
    )
    .await
    {
        Ok(data) => Ok((
            StatusCode::ACCEPTED,
            Json(SuccessEnvelope::new(data, "task executed")),
        )),
        Err(error) => {
            state.files.remove_job_dir(&workspace);
            Err(error)
        }
    }
}

async fn read_multipart(
    state: &AppState,
    multipart: &mut Multipart,
    supported: &'static [&'static str],
    workspace: &std::path::Path,
    files: &mut Vec<ProcessingFile>,
    parameters: &mut Value,
    source_ids: &mut Vec<String>,
) -> ApiResult<()> {
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|_| ApiError::bad_request("multipart body could not be read"))?
    {
        match field.name() {
            Some("file") | Some("files") => {
                let file_name = field
                    .file_name()
                    .filter(|name| !name.is_empty())
                    .ok_or_else(|| ApiError::bad_request("uploaded file name is required"))?
                    .to_owned();
                let (file_name, extension) = validate_upload_name(&file_name)?;
                let format = FileFormat::from_extension(&extension)
                    .ok_or_else(|| ApiError::unsupported_format(&extension))?;
                if !supported.is_empty()
                    && !supported
                        .iter()
                        .any(|value| value.eq_ignore_ascii_case(&extension))
                {
                    return Err(ApiError::unsupported_format(&extension));
                }
                let path = workspace.join(format!("input-{}.{}", files.len(), extension));
                let mut output = tokio::fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(&path)
                    .await
                    .map_err(|_| ApiError::internal())?;
                let size_bytes =
                    stream_field(&mut field, &mut output, state.config.max_file_size_bytes).await?;
                drop(output);
                if size_bytes == 0 {
                    return Err(ApiError::invalid_file("input file is empty"));
                }
                validate_file(&path, &file_name, &state.validation_policy(vec![format])).await?;
                files.push(ProcessingFile {
                    path,
                    metadata: FileMetadata {
                        file_name,
                        content_type: Some(format.content_type().to_owned()),
                        size_bytes,
                    },
                });
            }
            Some("parameters") => {
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|_| ApiError::bad_request("parameters could not be read"))?;
                if bytes.len() > 1024 * 1024 {
                    return Err(ApiError::invalid_parameters("parameters are too large"));
                }
                let value: Value = serde_json::from_slice(&bytes)
                    .map_err(|_| ApiError::invalid_parameters("parameters must be valid JSON"))?;
                if !value.is_object() {
                    return Err(ApiError::invalid_parameters(
                        "parameters must be a JSON object",
                    ));
                }
                *parameters = value;
            }
            Some("file_id") => {
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|_| ApiError::bad_request("file ID could not be read"))?;
                let id = String::from_utf8(bytes.to_vec())
                    .map_err(|_| ApiError::bad_request("file ID is invalid"))?;
                validate_id(id.trim())?;
                let stored = state.files.file(id.trim()).map_err(ApiError::from)?;
                let extension = stored.extension.clone();
                let path = workspace.join(format!("input-{}.{}", files.len(), extension));
                tokio::fs::copy(&stored.path, &path)
                    .await
                    .map_err(|_| ApiError::internal())?;
                if !supported.is_empty()
                    && !supported
                        .iter()
                        .any(|value| value.eq_ignore_ascii_case(&extension))
                {
                    return Err(ApiError::unsupported_format(&extension));
                }
                files.push(ProcessingFile {
                    path,
                    metadata: FileMetadata {
                        file_name: stored.file_name,
                        content_type: Some(stored.content_type),
                        size_bytes: stored.size_bytes,
                    },
                });
                source_ids.push(id.trim().to_owned());
            }
            _ => return Err(ApiError::bad_request("unexpected multipart field")),
        }
    }
    Ok(())
}

async fn persist_outputs(
    state: &AppState,
    workspace: &std::path::Path,
    output: crate::processing::ProcessOutput,
    input_metadata: &[FileMetadata],
    source_ids: &[String],
    task_id: &str,
) -> ApiResult<JobData> {
    if output.files.is_empty() {
        return Err(ApiError::internal());
    }
    let canonical_workspace = workspace.canonicalize().map_err(|_| ApiError::internal())?;
    let mut outputs = Vec::new();
    let mut download_urls = Vec::new();
    let mut result_ids = Vec::new();
    for produced in output.files {
        let canonical = produced
            .path
            .canonicalize()
            .map_err(|_| ApiError::internal())?;
        if !canonical.starts_with(&canonical_workspace) || !canonical.is_file() {
            return Err(ApiError::forbidden(
                "processor produced a file outside its workspace",
            ));
        }
        let extension = canonical
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("bin")
            .to_ascii_lowercase();
        let (result_id, result_path) = state.files.new_result_id_and_path(&extension)?;
        tokio::fs::copy(&canonical, &result_path)
            .await
            .map_err(|_| ApiError::internal())?;
        let size_bytes = tokio::fs::metadata(&result_path)
            .await
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        let file_name = safe_output_name(&produced.metadata.file_name);
        let content_type = produced
            .metadata
            .content_type
            .unwrap_or_else(|| content_type_for(&extension));
        let artifact = ResultArtifact {
            id: result_id.clone(),
            path: result_path,
            file_name: file_name.clone(),
            content_type: content_type.clone(),
            format: None,
            worksheet: None,
            status: "completed",
            size_bytes,
            input_files: input_metadata.to_vec(),
            source_ids: source_ids.to_vec(),
            error: None,
            created_at_unix: created_at_unix(),
            expires_at_unix: expires_at_unix(),
        };
        state.files.insert_result(artifact)?;
        outputs.push(OutputFileDto {
            filename: file_name,
            size_bytes,
            content_type,
        });
        download_urls.push(format!("/api/results/{result_id}/download"));
        result_ids.push(result_id);
    }

    state.files.remove_job_dir(workspace);
    Ok(JobData {
        result_id: result_ids.first().cloned().unwrap_or_default(),
        result_ids,
        task_id: task_id.to_owned(),
        status: "completed",
        outputs,
        download_urls,
        expires_at_unix: expires_at_unix(),
    })
}

fn formats_for(
    task_id: &str,
    processor: &Arc<dyn crate::processor::Processor>,
) -> (Vec<String>, Vec<String>) {
    let category = task_id
        .split_once('.')
        .map_or("general", |(category, _)| category);
    let inputs: &[&str] = match category {
        "pdf" => &["pdf"],
        "image" => &["png", "jpg", "jpeg", "webp"],
        "spreadsheet" => &["xls", "xlsx"],
        "csv" => &["csv"],
        "word" => &["docx"],
        "powerpoint" => &["pptx"],
        "archive" => &["zip"],
        "text" => &["txt"],
        _ => &[],
    };
    let outputs: &[&str] = match category {
        "pdf" => &["pdf", "png"],
        "image" => &["png", "jpg", "webp"],
        "spreadsheet" => &["xlsx", "csv"],
        "csv" => &["csv", "xlsx"],
        "word" => &["docx", "pdf", "txt", "html"],
        "powerpoint" => &["pptx", "pdf", "png"],
        "archive" => &["zip"],
        "text" => &["txt", "html", "md"],
        _ => &[],
    };
    let to_strings = |values: &[&str]| values.iter().map(|value| (*value).to_owned()).collect();
    if processor.supported_input_formats().is_empty() {
        (to_strings(inputs), to_strings(outputs))
    } else {
        (
            to_strings(processor.supported_input_formats()),
            to_strings(processor.supported_output_formats()),
        )
    }
}

fn display_name(task_id: &str) -> String {
    task_id
        .split('.')
        .last()
        .unwrap_or(task_id)
        .split('_')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
