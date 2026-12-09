use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader},
    sync::Arc,
    time::Duration,
};

use axum::{
    extract::{multipart::MultipartRejection, Multipart, Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde_json::{json, Value};

use crate::{
    engines::spreadsheet_calculator,
    file_store::{created_at_unix, expires_at_unix, ResultArtifact},
    http::{
        dto::{
            BatchItemResultDto, BatchProcessRequest, BatchProcessResponse, JobData, OutputFileDto,
            SuccessEnvelope, TaskConfigurationDto, TaskDto, TaskListData, TaskPreviewDto,
            TaskProcessRequest, TaskValidateRequest, TaskValidateResponse, WorkflowExecuteRequest,
        },
        errors::{ApiError, ApiResult},
        state::AppState,
    },
    processing::{FileMetadata, ProcessInput, ProcessingContext, ProcessingFile},
    processor::{ParameterFieldSpec, ProcessorMetadata},
    validation::{validate_file, FileFormat},
};

use super::{
    content_type_for, extract_owner_id, input_format, safe_output_name, stream_field, validate_id,
    validate_upload_name, verify_owner,
};

pub async fn list(State(state): State<AppState>) -> ApiResult<Json<SuccessEnvelope<TaskListData>>> {
    let tasks = state
        .registry
        .task_ids()
        .into_iter()
        .map(|task_id| {
            let processor = state.registry.get(task_id).expect("registered processor");
            TaskDto::from(processor.metadata())
        })
        .collect::<Vec<_>>();
    let total = tasks.len();

    Ok(Json(SuccessEnvelope::new(
        TaskListData { tasks, total },
        "registered tasks retrieved",
    )))
}

pub async fn configuration(
    State(state): State<AppState>,
    Path(task_id): Path<String>,
) -> ApiResult<Json<SuccessEnvelope<TaskConfigurationDto>>> {
    validate_task_id_param(&task_id)?;
    let processor = state.registry.get(&task_id).map_err(ApiError::from)?;
    let config =
        TaskConfigurationDto::from_metadata(processor.metadata(), state.config.max_file_size_bytes);
    Ok(Json(SuccessEnvelope::new(
        config,
        "task configuration retrieved",
    )))
}

pub async fn validate(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(task_id): Path<String>,
    Json(body): Json<TaskValidateRequest>,
) -> ApiResult<Json<SuccessEnvelope<TaskValidateResponse>>> {
    validate_task_id_param(&task_id)?;
    let processor = state.registry.get(&task_id).map_err(ApiError::from)?;
    let meta = processor.metadata();
    let owner_id = extract_owner_id(&headers);

    let requested_ids = collect_file_ids(body.input_file_id.as_deref(), &body.input_file_ids);
    let mut field_errors = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut artifacts = Vec::new();

    if !meta.workflow_compatible {
        warnings.push(
            "This task requires LibreOffice (soffice) on the server and may be unavailable in this environment."
                .to_owned(),
        );
    }

    for id in &requested_ids {
        validate_id(id)?;
        let artifact = state
            .files
            .resolve_file_async(id)
            .await
            .map_err(ApiError::from)?;
        verify_owner(artifact.owner_id.as_deref(), owner_id.as_deref())?;
        if !meta.supported_input_formats.is_empty()
            && !meta
                .supported_input_formats
                .iter()
                .any(|ext| ext.eq_ignore_ascii_case(&artifact.extension))
        {
            field_errors.insert(
                "files".to_owned(),
                format!(
                    "Unsupported format '.{}'. Accepted: {}",
                    artifact.extension,
                    meta.supported_input_formats.join(", ")
                ),
            );
        }
        artifacts.push(artifact);
    }

    if !artifacts.is_empty() {
        if artifacts.len() < meta.input_files.min_files {
            field_errors.insert(
                "files".to_owned(),
                format!(
                    "This task requires at least {} input file(s).",
                    meta.input_files.min_files
                ),
            );
        } else if artifacts.len() > meta.input_files.max_files {
            field_errors.insert(
                "files".to_owned(),
                format!(
                    "This task accepts at most {} input file(s).",
                    meta.input_files.max_files
                ),
            );
        }
    }

    let resolved_properties = validate_properties_against_schema(
        &meta,
        &body.properties,
        &mut field_errors,
        &mut warnings,
    );

    if let Some(output) = &body.output {
        if let Some(fmt) = output.format.as_deref().filter(|s| !s.is_empty()) {
            if !meta.supported_output_formats.is_empty()
                && !meta
                    .supported_output_formats
                    .iter()
                    .any(|allowed| allowed.eq_ignore_ascii_case(fmt))
            {
                field_errors.insert(
                    "output.format".to_owned(),
                    format!("Unsupported output format '{fmt}'."),
                );
            }
        }
    }

    let preview = if let Some(first) = artifacts.first() {
        build_preview(&state, &meta, first, &mut field_errors).await
    } else {
        None
    };

    let valid = field_errors.is_empty();
    Ok(Json(SuccessEnvelope::new(
        TaskValidateResponse {
            valid,
            field_errors,
            warnings,
            resolved_configuration: resolved_properties,
            preview,
        },
        if valid {
            "task configuration validated"
        } else {
            "task configuration has validation errors"
        },
    )))
}

pub async fn preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(task_id): Path<String>,
    Json(body): Json<TaskValidateRequest>,
) -> ApiResult<Json<SuccessEnvelope<TaskValidateResponse>>> {
    validate_task_id_param(&task_id)?;
    let processor = state.registry.get(&task_id).map_err(ApiError::from)?;
    let meta = processor.metadata();
    let owner_id = extract_owner_id(&headers);

    let requested_ids = collect_file_ids(body.input_file_id.as_deref(), &body.input_file_ids);
    let mut field_errors = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut artifacts = Vec::new();

    if !meta.workflow_compatible {
        warnings.push(
            "This task requires LibreOffice (soffice) on the server and may be unavailable in this environment."
                .to_owned(),
        );
    }

    for id in &requested_ids {
        validate_id(id)?;
        let artifact = state
            .files
            .resolve_file_async(id)
            .await
            .map_err(ApiError::from)?;
        verify_owner(artifact.owner_id.as_deref(), owner_id.as_deref())?;
        if !meta.supported_input_formats.is_empty()
            && !meta
                .supported_input_formats
                .iter()
                .any(|ext| ext.eq_ignore_ascii_case(&artifact.extension))
        {
            field_errors.insert(
                "files".to_owned(),
                format!(
                    "Unsupported format '.{}'. Accepted: {}",
                    artifact.extension,
                    meta.supported_input_formats.join(", ")
                ),
            );
        }
        artifacts.push(artifact);
    }

    if !artifacts.is_empty()
        && (artifacts.len() < meta.input_files.min_files
            || artifacts.len() > meta.input_files.max_files)
    {
        field_errors.insert(
            "files".to_owned(),
            format!(
                "Expected {}..={} input file(s), got {}.",
                meta.input_files.min_files,
                meta.input_files.max_files,
                artifacts.len()
            ),
        );
    }

    let mut resolved_properties = validate_properties_against_schema(
        &meta,
        &body.properties,
        &mut field_errors,
        &mut warnings,
    );
    if let Some(fmt) = body
        .output
        .as_ref()
        .and_then(|o| o.format.as_deref())
        .filter(|s| !s.is_empty())
    {
        if !meta.supported_output_formats.is_empty()
            && !meta
                .supported_output_formats
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(fmt))
        {
            field_errors.insert(
                "output.format".to_owned(),
                format!("Unsupported output format '{fmt}'."),
            );
        } else if let Some(obj) = resolved_properties.as_object_mut() {
            if meta.parameters.iter().any(|p| p.name == "format") && !obj.contains_key("format") {
                obj.insert("format".to_owned(), Value::String(fmt.to_owned()));
            } else if meta.parameters.iter().any(|p| p.name == "output_format")
                && !obj.contains_key("output_format")
            {
                obj.insert("output_format".to_owned(), Value::String(fmt.to_owned()));
            }
        }
    }

    let valid = field_errors.is_empty();
    let preview = if valid && !artifacts.is_empty() {
        Some(
            build_transformation_preview(
                &state,
                processor.as_ref(),
                &meta,
                &artifacts,
                &resolved_properties,
            )
            .await,
        )
    } else if let Some(first) = artifacts.first() {
        build_preview(&state, &meta, first, &mut field_errors).await
    } else {
        None
    };

    Ok(Json(SuccessEnvelope::new(
        TaskValidateResponse {
            valid,
            field_errors,
            warnings,
            resolved_configuration: resolved_properties,
            preview,
        },
        if valid {
            "transformation preview generated"
        } else {
            "preview skipped due to validation errors"
        },
    )))
}

pub async fn process(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(task_id): Path<String>,
    Json(body): Json<TaskProcessRequest>,
) -> ApiResult<(StatusCode, Json<SuccessEnvelope<JobData>>)> {
    validate_task_id_param(&task_id)?;
    let processor = state.registry.get(&task_id).map_err(ApiError::from)?;
    let meta = processor.metadata();
    let owner_id = extract_owner_id(&headers);

    let requested_ids = collect_file_ids(body.input_file_id.as_deref(), &body.input_file_ids);
    if requested_ids.is_empty() {
        return Err(ApiError::bad_request(
            "at least one input_file_id is required",
        ));
    }
    if requested_ids.len() < meta.input_files.min_files {
        return Err(ApiError::invalid_parameters(format!(
            "this task requires at least {} input file(s)",
            meta.input_files.min_files
        )));
    }
    if requested_ids.len() > meta.input_files.max_files {
        return Err(ApiError::invalid_parameters(format!(
            "this task accepts at most {} input file(s)",
            meta.input_files.max_files
        )));
    }

    let mut field_errors = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut parameters = validate_properties_against_schema(
        &meta,
        &body.properties,
        &mut field_errors,
        &mut warnings,
    );
    if let Some(first_err) = field_errors.values().next() {
        return Err(ApiError::invalid_parameters(first_err.clone()));
    }
    if let Some(output) = &body.output {
        if let Some(fmt) = output.format.as_deref().filter(|s| !s.is_empty()) {
            if !meta.supported_output_formats.is_empty()
                && !meta
                    .supported_output_formats
                    .iter()
                    .any(|allowed| allowed.eq_ignore_ascii_case(fmt))
            {
                return Err(ApiError::invalid_parameters(format!(
                    "unsupported output format '{fmt}'"
                )));
            }
            if let Some(obj) = parameters.as_object_mut() {
                if meta.parameters.iter().any(|p| p.name == "format") && !obj.contains_key("format")
                {
                    obj.insert("format".to_owned(), Value::String(fmt.to_owned()));
                } else if meta.parameters.iter().any(|p| p.name == "output_format")
                    && !obj.contains_key("output_format")
                {
                    obj.insert("output_format".to_owned(), Value::String(fmt.to_owned()));
                }
            }
        }
    }

    let _task_permit = Arc::clone(&state.task_concurrency)
        .acquire_owned()
        .await
        .map_err(|_| ApiError::service_unavailable("task concurrency limit reached"))?;

    let (job_id, workspace) = state.files.new_job_dir()?;
    let mut files = Vec::with_capacity(requested_ids.len());
    let mut source_ids = Vec::with_capacity(requested_ids.len());

    for id in &requested_ids {
        if let Err(error) = validate_id(id) {
            state.files.remove_job_dir(&workspace);
            return Err(error);
        }
        let stored = match state.files.resolve_file_async(id).await {
            Ok(artifact) => artifact,
            Err(error) => {
                state.files.remove_job_dir(&workspace);
                return Err(error.into());
            }
        };
        if let Err(error) = verify_owner(stored.owner_id.as_deref(), owner_id.as_deref()) {
            state.files.remove_job_dir(&workspace);
            return Err(error);
        }
        if !meta.supported_input_formats.is_empty()
            && !meta
                .supported_input_formats
                .iter()
                .any(|ext| ext.eq_ignore_ascii_case(&stored.extension))
        {
            state.files.remove_job_dir(&workspace);
            return Err(ApiError::unsupported_format(&stored.extension));
        }
        let path = workspace.join(format!("input-{}.{}", files.len(), stored.extension));
        if tokio::fs::copy(&stored.path, &path).await.is_err() {
            state.files.remove_job_dir(&workspace);
            return Err(ApiError::internal());
        }
        files.push(ProcessingFile {
            path,
            metadata: FileMetadata {
                file_name: stored.file_name,
                content_type: Some(stored.content_type),
                size_bytes: stored.size_bytes,
            },
        });
        source_ids.push(id.clone());
    }

    let context = ProcessingContext {
        task_id: task_id.clone(),
        correlation_id: job_id.clone(),
        workspace_dir: workspace.clone(),
    };
    let input_metadata = files.iter().map(|f| f.metadata.clone()).collect::<Vec<_>>();
    let input = ProcessInput { files, parameters };
    let timeout = Duration::from_secs(state.config.task_timeout_seconds);
    let processed = tokio::time::timeout(timeout, processor.process(&context, input)).await;

    let mut output = match processed {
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

    if let Some(requested_name) = body
        .output
        .as_ref()
        .and_then(|o| o.filename.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if output.files.len() == 1 {
            let ext = output.files[0]
                .path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("bin");
            let safe_base = safe_output_name(requested_name);
            let final_name = if safe_base.contains('.') {
                safe_base
            } else {
                format!("{safe_base}.{ext}")
            };
            output.files[0].metadata.file_name = final_name;
        }
    }

    match persist_outputs(
        &state,
        &workspace,
        output,
        &input_metadata,
        &source_ids,
        &task_id,
        owner_id.as_deref(),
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

pub async fn execute_workflow(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<WorkflowExecuteRequest>,
) -> ApiResult<(StatusCode, Json<SuccessEnvelope<JobData>>)> {
    let owner_id = extract_owner_id(&headers);
    if body.steps.is_empty() || body.steps.len() > 10 {
        return Err(ApiError::invalid_parameters(
            "workflow must contain between 1 and 10 steps",
        ));
    }
    let requested_ids = collect_file_ids(body.input_file_id.as_deref(), &body.input_file_ids);
    if requested_ids.is_empty() {
        return Err(ApiError::bad_request(
            "at least one input_file_id is required",
        ));
    }

    let _task_permit = Arc::clone(&state.task_concurrency)
        .acquire_owned()
        .await
        .map_err(|_| ApiError::service_unavailable("task concurrency limit reached"))?;

    let (job_id, workspace) = state.files.new_job_dir()?;
    let mut current_files = Vec::with_capacity(requested_ids.len());
    let mut source_ids = Vec::with_capacity(requested_ids.len());
    let mut initial_metadata = Vec::with_capacity(requested_ids.len());

    for id in &requested_ids {
        if let Err(error) = validate_id(id) {
            state.files.remove_job_dir(&workspace);
            return Err(error);
        }
        let stored = match state.files.resolve_file_async(id).await {
            Ok(artifact) => artifact,
            Err(error) => {
                state.files.remove_job_dir(&workspace);
                return Err(error.into());
            }
        };
        if let Err(error) = verify_owner(stored.owner_id.as_deref(), owner_id.as_deref()) {
            state.files.remove_job_dir(&workspace);
            return Err(error);
        }
        let path = workspace.join(format!(
            "input-{}.{}",
            current_files.len(),
            stored.extension
        ));
        if tokio::fs::copy(&stored.path, &path).await.is_err() {
            state.files.remove_job_dir(&workspace);
            return Err(ApiError::internal());
        }
        let meta = FileMetadata {
            file_name: stored.file_name,
            content_type: Some(stored.content_type),
            size_bytes: stored.size_bytes,
        };
        initial_metadata.push(meta.clone());
        current_files.push(ProcessingFile {
            path,
            metadata: meta,
        });
        source_ids.push(id.clone());
    }

    let timeout = Duration::from_secs(state.config.task_timeout_seconds);
    let total_steps = body.steps.len();

    for (step_idx, step) in body.steps.iter().enumerate() {
        if let Err(error) = validate_task_id_param(&step.task_id) {
            state.files.remove_job_dir(&workspace);
            return Err(error);
        }
        let processor = match state.registry.get(&step.task_id) {
            Ok(p) => p,
            Err(error) => {
                state.files.remove_job_dir(&workspace);
                return Err(error.into());
            }
        };
        let meta = processor.metadata();
        if current_files.len() < meta.input_files.min_files
            || current_files.len() > meta.input_files.max_files
        {
            state.files.remove_job_dir(&workspace);
            return Err(ApiError::invalid_parameters(format!(
                "step {} ({}) requires {}..={} input file(s), got {}",
                step_idx + 1,
                step.task_id,
                meta.input_files.min_files,
                meta.input_files.max_files,
                current_files.len()
            )));
        }
        if !meta.supported_input_formats.is_empty() {
            for f in &current_files {
                let ext = f
                    .path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !meta
                    .supported_input_formats
                    .iter()
                    .any(|allowed| allowed.eq_ignore_ascii_case(&ext))
                {
                    state.files.remove_job_dir(&workspace);
                    return Err(ApiError::invalid_parameters(format!(
                        "step {} ({}) does not accept '.{ext}' input",
                        step_idx + 1,
                        step.task_id
                    )));
                }
            }
        }

        let mut field_errors = BTreeMap::new();
        let mut warnings = Vec::new();
        let mut parameters = validate_properties_against_schema(
            &meta,
            &step.properties,
            &mut field_errors,
            &mut warnings,
        );
        if let Some(first_err) = field_errors.values().next() {
            state.files.remove_job_dir(&workspace);
            return Err(ApiError::invalid_parameters(format!(
                "step {} ({}): {first_err}",
                step_idx + 1,
                step.task_id
            )));
        }
        if let Some(fmt) = step
            .output
            .as_ref()
            .and_then(|o| o.format.as_deref())
            .filter(|s| !s.is_empty())
        {
            if let Some(obj) = parameters.as_object_mut() {
                if meta.parameters.iter().any(|p| p.name == "format") && !obj.contains_key("format")
                {
                    obj.insert("format".to_owned(), Value::String(fmt.to_owned()));
                } else if meta.parameters.iter().any(|p| p.name == "output_format")
                    && !obj.contains_key("output_format")
                {
                    obj.insert("output_format".to_owned(), Value::String(fmt.to_owned()));
                }
            }
        }

        let context = ProcessingContext {
            task_id: step.task_id.clone(),
            correlation_id: format!("{job_id}-s{step_idx}"),
            workspace_dir: workspace.clone(),
        };
        let input = ProcessInput {
            files: current_files,
            parameters,
        };
        let mut output =
            match tokio::time::timeout(timeout, processor.process(&context, input)).await {
                Ok(Ok(output)) => output,
                Ok(Err(error)) => {
                    state.files.remove_job_dir(&workspace);
                    return Err(error.into());
                }
                Err(_) => {
                    state.files.remove_job_dir(&workspace);
                    return Err(ApiError::service_unavailable("workflow step timed out"));
                }
            };
        if output.files.is_empty() {
            state.files.remove_job_dir(&workspace);
            return Err(ApiError::internal());
        }

        let last_task_id = step.task_id.clone();
        if step_idx + 1 == total_steps {
            if let Some(requested_name) = step
                .output
                .as_ref()
                .and_then(|o| o.filename.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if output.files.len() == 1 {
                    let ext = output.files[0]
                        .path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("bin");
                    let safe_base = safe_output_name(requested_name);
                    output.files[0].metadata.file_name = if safe_base.contains('.') {
                        safe_base
                    } else {
                        format!("{safe_base}.{ext}")
                    };
                }
            }
            return match persist_outputs(
                &state,
                &workspace,
                output,
                &initial_metadata,
                &source_ids,
                &last_task_id,
                owner_id.as_deref(),
            )
            .await
            {
                Ok(data) => Ok((
                    StatusCode::ACCEPTED,
                    Json(SuccessEnvelope::new(data, "workflow executed")),
                )),
                Err(error) => {
                    state.files.remove_job_dir(&workspace);
                    Err(error)
                }
            };
        }
        current_files = output.files;
    }

    state.files.remove_job_dir(&workspace);
    Err(ApiError::internal())
}

pub async fn process_batch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(task_id): Path<String>,
    Json(body): Json<BatchProcessRequest>,
) -> ApiResult<(StatusCode, Json<SuccessEnvelope<BatchProcessResponse>>)> {
    let owner_id = extract_owner_id(&headers);
    validate_task_id_param(&task_id)?;
    let _ = state.registry.get(&task_id).map_err(ApiError::from)?;
    if body.items.is_empty() || body.items.len() > 50 {
        return Err(ApiError::invalid_parameters(
            "batch must contain between 1 and 50 items",
        ));
    }

    let mut results = Vec::with_capacity(body.items.len());
    let mut succeeded_result_ids = Vec::new();
    let mut succeeded_count = 0usize;
    let mut failed_count = 0usize;

    for item in body.items {
        validate_id(&item.file_id)?;
        let file_name = state
            .files
            .file(&item.file_id)
            .map(|a| a.file_name)
            .unwrap_or_else(|_| item.file_id.clone());

        let merged_props = merge_json_objects(&body.shared_properties, item.properties.as_ref());
        let output = item.output.or_else(|| {
            body.shared_output
                .as_ref()
                .map(|o| crate::http::dto::TaskOutputOptions {
                    format: o.format.clone(),
                    filename: o.filename.clone(),
                })
        });
        let single_req = TaskProcessRequest {
            input_file_id: Some(item.file_id.clone()),
            input_file_ids: Vec::new(),
            properties: merged_props,
            output,
        };
        match process(
            State(state.clone()),
            headers.clone(),
            Path(task_id.clone()),
            Json(single_req),
        )
        .await
        {
            Ok((_, Json(env))) => {
                let job = env.data;
                succeeded_count += 1;
                succeeded_result_ids.extend(job.result_ids.clone());
                results.push(BatchItemResultDto {
                    file_id: item.file_id,
                    file_name,
                    status: "completed",
                    download_url: job.download_urls.first().cloned(),
                    result_id: Some(job.result_id),
                    outputs: job.outputs,
                    error: None,
                });
            }
            Err(err) => {
                failed_count += 1;
                results.push(BatchItemResultDto {
                    file_id: item.file_id,
                    file_name,
                    status: "failed",
                    result_id: None,
                    download_url: None,
                    outputs: Vec::new(),
                    error: Some(err.to_string()),
                });
            }
        }
    }

    let mut bundle_result_id = None;
    let mut bundle_download_url = None;
    if body.bundle_zip && !succeeded_result_ids.is_empty() {
        if let Ok(bundle) =
            create_batch_zip_bundle(&state, &task_id, &succeeded_result_ids, owner_id.as_deref())
                .await
        {
            bundle_download_url = bundle.download_urls.first().cloned();
            bundle_result_id = Some(bundle.result_id);
        }
    }

    Ok((
        StatusCode::ACCEPTED,
        Json(SuccessEnvelope::new(
            BatchProcessResponse {
                task_id,
                total_count: results.len(),
                succeeded_count,
                failed_count,
                results,
                bundle_result_id,
                bundle_download_url,
            },
            "batch processed",
        )),
    ))
}

fn merge_json_objects(base: &Value, overlay: Option<&Value>) -> Value {
    let mut map = base.as_object().cloned().unwrap_or_default();
    if let Some(extra) = overlay.and_then(Value::as_object) {
        for (k, v) in extra {
            map.insert(k.clone(), v.clone());
        }
    }
    Value::Object(map)
}

async fn create_batch_zip_bundle(
    state: &AppState,
    task_id: &str,
    result_ids: &[String],
    owner_id: Option<&str>,
) -> ApiResult<JobData> {
    let (_, workspace) = state.files.new_job_dir()?;
    let mut source_paths = Vec::with_capacity(result_ids.len());
    let mut input_meta = Vec::with_capacity(result_ids.len());
    for rid in result_ids {
        if let Ok(artifact) = state.files.resolve_result_async(rid).await {
            input_meta.push(FileMetadata {
                file_name: artifact.file_name.clone(),
                content_type: Some(artifact.content_type.clone()),
                size_bytes: artifact.size_bytes,
            });
            source_paths.push((artifact.path, artifact.file_name));
        }
    }
    if source_paths.is_empty() {
        state.files.remove_job_dir(&workspace);
        return Err(ApiError::bad_request("no completed outputs to bundle"));
    }
    let zip_path = workspace.join("batch-results.zip");
    let zip_path_clone = zip_path.clone();
    let written = tokio::task::spawn_blocking(move || -> std::io::Result<u64> {
        let out_file = File::create(&zip_path_clone)?;
        let mut writer = zip::ZipWriter::new(out_file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let mut used_names = std::collections::HashSet::new();
        for (idx, (src, raw_name)) in source_paths.into_iter().enumerate() {
            let mut name = safe_output_name(&raw_name);
            if !used_names.insert(name.clone()) {
                name = format!("{idx}-{name}");
                used_names.insert(name.clone());
            }
            writer.start_file(name, options)?;
            let mut f = File::open(&src)?;
            std::io::copy(&mut f, &mut writer)?;
        }
        writer.finish()?;
        Ok(std::fs::metadata(&zip_path_clone)?.len())
    })
    .await
    .map_err(|_| ApiError::internal())?
    .map_err(|_| ApiError::internal())?;

    let output = crate::processing::ProcessOutput {
        files: vec![ProcessingFile {
            path: zip_path,
            metadata: FileMetadata {
                file_name: "batch-results.zip".to_owned(),
                content_type: Some("application/zip".to_owned()),
                size_bytes: written,
            },
        }],
    };
    let source_ids: Vec<String> = result_ids.to_vec();
    persist_outputs(
        state,
        &workspace,
        output,
        &input_meta,
        &source_ids,
        task_id,
        owner_id,
    )
    .await
}

fn validate_task_id_param(task_id: &str) -> ApiResult<()> {
    if task_id.is_empty()
        || task_id.len() > 64
        || !task_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(ApiError::bad_request("task ID is invalid"));
    }
    Ok(())
}

fn collect_file_ids(single: Option<&str>, many: &[String]) -> Vec<String> {
    let mut ids = Vec::new();
    if let Some(id) = single.map(str::trim).filter(|s| !s.is_empty()) {
        ids.push(id.to_owned());
    }
    for id in many {
        let trimmed = id.trim();
        if !trimmed.is_empty() && !ids.iter().any(|existing| existing == trimmed) {
            ids.push(trimmed.to_owned());
        }
    }
    ids
}

fn validate_properties_against_schema(
    meta: &ProcessorMetadata,
    raw: &Value,
    field_errors: &mut BTreeMap<String, String>,
    warnings: &mut Vec<String>,
) -> Value {
    let mut resolved = serde_json::Map::new();
    let input_obj = raw.as_object();
    if !raw.is_null() && input_obj.is_none() {
        field_errors.insert(
            "properties".to_owned(),
            "properties must be a JSON object".to_owned(),
        );
        return Value::Object(resolved);
    }

    if let Some(obj) = input_obj {
        for key in obj.keys() {
            if !meta.parameters.iter().any(|p| p.name == key) {
                field_errors.insert(
                    key.clone(),
                    format!("Unsupported setting '{key}' for task '{}'.", meta.task_id),
                );
            }
        }
    }

    for spec in &meta.parameters {
        let backward_compat_pages = meta.task_id == "pdf.rotate_pages"
            && spec.name == "pages"
            && input_obj.and_then(|o| o.get("apply_to")).is_none()
            && input_obj.and_then(|o| o.get("pages")).is_some();
        let backward_compat_cols = (meta.task_id == "spreadsheet.remove_duplicate_rows"
            || meta.task_id == "csv.remove_duplicate_rows")
            && spec.name == "match_columns"
            && input_obj.and_then(|o| o.get("matching_mode")).is_none()
            && input_obj.and_then(|o| o.get("match_columns")).is_some();

        if let Some(cond) = &spec.visible_when {
            let actual = input_obj
                .and_then(|o| o.get(cond.key))
                .or_else(|| meta.default_configuration.get(cond.key));
            if !backward_compat_pages && !backward_compat_cols && actual != Some(&cond.equals) {
                continue;
            }
        }
        if !spec.visible_when_all.is_empty() {
            let all_match = spec.visible_when_all.iter().all(|cond| {
                input_obj
                    .and_then(|o| o.get(cond.key))
                    .or_else(|| meta.default_configuration.get(cond.key))
                    == Some(&cond.equals)
            });
            if !all_match {
                continue;
            }
        }
        if !spec.visible_when_any.is_empty() {
            let any_match = spec.visible_when_any.iter().any(|cond| {
                input_obj
                    .and_then(|o| o.get(cond.key))
                    .or_else(|| meta.default_configuration.get(cond.key))
                    == Some(&cond.equals)
            });
            if !any_match {
                continue;
            }
        }
        if let Some(cond) = &spec.disabled_when {
            let actual = input_obj
                .and_then(|o| o.get(cond.key))
                .or_else(|| meta.default_configuration.get(cond.key));
            if !backward_compat_pages && !backward_compat_cols && actual == Some(&cond.equals) {
                continue;
            }
        }

        let val = input_obj
            .and_then(|o| o.get(spec.name))
            .filter(|v| !v.is_null());

        let Some(val) = val else {
            if spec.required {
                field_errors.insert(spec.name.to_owned(), format!("{} is required.", spec.label));
            } else if let Some(def) = &spec.default_value {
                resolved.insert(spec.name.to_owned(), def.clone());
            }
            continue;
        };

        if let Err(msg) = validate_single_field(meta.task_id, spec, val) {
            field_errors.insert(spec.name.to_owned(), msg);
        } else {
            resolved.insert(spec.name.to_owned(), val.clone());
        }
    }

    if meta.task_id == "pdf.rotate_pages"
        && input_obj.and_then(|o| o.get("apply_to")).is_none()
        && input_obj.and_then(|o| o.get("pages")).is_some()
    {
        resolved.insert("apply_to".to_owned(), Value::String("custom".to_owned()));
    }
    if (meta.task_id == "spreadsheet.remove_duplicate_rows"
        || meta.task_id == "csv.remove_duplicate_rows")
        && input_obj.and_then(|o| o.get("matching_mode")).is_none()
        && input_obj.and_then(|o| o.get("match_columns")).is_some()
    {
        resolved.insert(
            "matching_mode".to_owned(),
            Value::String("selected_columns".to_owned()),
        );
    }

    if meta.task_id == "image.compress" && input_obj.and_then(|o| o.get("quality")).is_some() {
        warnings.push(
            "Quality setting applies to JPEG images; PNG and WebP use lossless compression."
                .to_owned(),
        );
    }

    Value::Object(resolved)
}

fn validate_single_field(
    task_id: &str,
    spec: &ParameterFieldSpec,
    val: &Value,
) -> Result<(), String> {
    if !spec.allowed_values.is_empty() {
        let as_str = match val {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => {
                return Err(format!(
                    "{} must be one of the allowed options.",
                    spec.label
                ))
            }
        };
        if !spec
            .allowed_values
            .iter()
            .any(|allowed| *allowed == as_str || (*allowed == "\\t" && as_str == "\t"))
        {
            return Err(format!(
                "{} must be one of: {}.",
                spec.label,
                spec.allowed_values.join(", ")
            ));
        }
    }

    match spec.kind {
        "boolean" => {
            if !val.is_boolean() {
                return Err(format!("{} must be true or false.", spec.label));
            }
        }
        "integer" => {
            let Some(n) = val.as_i64() else {
                return Err(format!("{} must be a whole number.", spec.label));
            };
            if let Some(min) = spec.min {
                if n < min {
                    return Err(format!("{} must be at least {min}.", spec.label));
                }
            }
            if let Some(max) = spec.max {
                if n > max {
                    return Err(format!("{} must be at most {max}.", spec.label));
                }
            }
        }
        "integer[]" => {
            let Some(arr) = val.as_array() else {
                return Err(format!("{} must be a list of page numbers.", spec.label));
            };
            if arr.is_empty() || arr.iter().any(|v| v.as_i64().is_none_or(|n| n < 1)) {
                return Err(format!(
                    "{} must contain positive 1-based page numbers.",
                    spec.label
                ));
            }
        }
        "array<string|integer>" => {
            let Some(arr) = val.as_array() else {
                return Err(format!("{} must be a list of columns.", spec.label));
            };
            if arr.is_empty() {
                return Err(format!("{} must contain at least one item.", spec.label));
            }
        }
        "array<[integer, integer]>" => {
            let Some(arr) = val.as_array() else {
                return Err(format!(
                    "{} must be a list of [start, end] ranges.",
                    spec.label
                ));
            };
            if arr.is_empty()
                || arr.iter().any(|r| {
                    r.as_array().is_none_or(|pair| {
                        pair.len() != 2
                            || pair[0].as_i64().is_none_or(|s| s < 1)
                            || pair[1]
                                .as_i64()
                                .is_none_or(|e| e < pair[0].as_i64().unwrap_or(0))
                    })
                })
            {
                return Err(format!(
                    "{} must contain valid ordered [start, end] ranges.",
                    spec.label
                ));
            }
        }
        "object<string, string>" => {
            let Some(obj) = val.as_object() else {
                return Err(format!("{} must be a key-value map.", spec.label));
            };
            if obj.is_empty() {
                return Err(format!("{} must contain at least one rename.", spec.label));
            }
        }
        "string" => {
            let Some(s) = val.as_str() else {
                return Err(format!("{} must be a string.", spec.label));
            };
            if spec.required && s.trim().is_empty() {
                return Err(format!("{} cannot be empty.", spec.label));
            }
            if matches!(spec.name, "color" | "background")
                && !(s.len() == 7
                    && s.starts_with('#')
                    && s[1..].bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(format!("{} must be a hex color like #FFFFFF.", spec.label));
            }
            if task_id == "pdf.protect" && !(8..=127).contains(&s.len()) {
                return Err("Password must be 8 to 127 bytes.".to_owned());
            }
        }
        _ => {}
    }
    Ok(())
}

async fn build_preview(
    state: &AppState,
    meta: &ProcessorMetadata,
    artifact: &crate::file_store::FileArtifact,
    field_errors: &mut BTreeMap<String, String>,
) -> Option<TaskPreviewDto> {
    let ext = artifact.extension.to_ascii_lowercase();
    let path = artifact.path.clone();
    let category = meta.category;
    let task_id = meta.task_id;

    if matches!(ext.as_str(), "xlsx" | "xls" | "csv") {
        let mut sheet_meta = artifact.spreadsheet_metadata.clone();
        if sheet_meta.is_none() {
            if let Some(fmt) = FileFormat::from_extension(&ext).and_then(input_format) {
                sheet_meta = spreadsheet_calculator::inspect_file(
                    path.clone(),
                    fmt,
                    true,
                    Arc::clone(&state.spreadsheet_concurrency),
                )
                .await
                .ok();
            }
        }
        if let Some(sm) = sheet_meta {
            let worksheets: Vec<String> = sm.worksheets.iter().map(|w| w.name.clone()).collect();
            let first = sm.worksheets.first();
            let row_count = first.map_or(0, |w| w.data_rows);
            let column_count = first.map_or(0, |w| w.columns.len());
            let columns: Vec<String> = first
                .map(|w| w.columns.iter().filter_map(|c| c.header.clone()).collect())
                .unwrap_or_default();
            return Some(TaskPreviewDto {
                summary: format!(
                    "{} worksheet(s), {} rows Ã— {} columns",
                    worksheets.len(),
                    row_count,
                    column_count
                ),
                approximate: false,
                row_count: Some(row_count),
                column_count: Some(column_count),
                worksheets,
                columns,
                ..Default::default()
            });
        }
    }

    let inspected =
        tokio::task::spawn_blocking(move || -> Result<Option<TaskPreviewDto>, String> {
            match (category, ext.as_str()) {
                ("pdf", "pdf") => {
                    let doc = lopdf::Document::load(&path)
                        .map_err(|e| format!("Invalid PDF file: {e}"))?;
                    let pages = doc.get_pages().len();
                    Ok(Some(TaskPreviewDto {
                        summary: format!("PDF document Â· {pages} page(s)"),
                        approximate: false,
                        page_count: Some(pages),
                        ..Default::default()
                    }))
                }
                ("image", _) | ("pdf", "png" | "jpg" | "jpeg" | "webp") => {
                    let reader = image::ImageReader::open(&path)
                        .map_err(|e| format!("Could not open image: {e}"))?
                        .with_guessed_format()
                        .map_err(|e| format!("Unsupported image data: {e}"))?;
                    let (w, h) = reader
                        .into_dimensions()
                        .map_err(|e| format!("Invalid image dimensions: {e}"))?;
                    Ok(Some(TaskPreviewDto {
                        summary: format!("Image dimensions: {w} Ã— {h} px"),
                        approximate: false,
                        width: Some(w),
                        height: Some(h),
                        ..Default::default()
                    }))
                }
                ("archive", "zip") => {
                    let file = File::open(&path).map_err(|e| format!("Cannot read ZIP: {e}"))?;
                    let archive = zip::ZipArchive::new(file)
                        .map_err(|e| format!("Invalid ZIP archive: {e}"))?;
                    let count = archive.len();
                    Ok(Some(TaskPreviewDto {
                        summary: format!("ZIP archive Â· {count} entry(ies)"),
                        approximate: false,
                        entry_count: Some(count),
                        ..Default::default()
                    }))
                }
                ("text", "txt") => {
                    let file = File::open(&path).map_err(|e| format!("Cannot read text: {e}"))?;
                    let lines = BufReader::new(file).lines().count();
                    Ok(Some(TaskPreviewDto {
                        summary: format!("UTF-8 text file Â· {lines} line(s)"),
                        approximate: false,
                        line_count: Some(lines),
                        ..Default::default()
                    }))
                }
                ("word", "docx") | ("powerpoint", "pptx") => {
                    let file =
                        File::open(&path).map_err(|e| format!("Cannot read document: {e}"))?;
                    let archive = zip::ZipArchive::new(file)
                        .map_err(|e| format!("Invalid Office file: {e}"))?;
                    Ok(Some(TaskPreviewDto {
                        summary: format!(
                            "{} package verified ({} parts)",
                            ext.to_uppercase(),
                            archive.len()
                        ),
                        approximate: true,
                        ..Default::default()
                    }))
                }
                _ => {
                    let _ = task_id;
                    Ok(None)
                }
            }
        })
        .await;

    match inspected {
        Ok(Ok(preview)) => preview,
        Ok(Err(err_msg)) => {
            field_errors.insert("files".to_owned(), err_msg);
            None
        }
        Err(_) => None,
    }
}

pub async fn execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(task_id): Path<String>,
    multipart: Result<Multipart, MultipartRejection>,
) -> ApiResult<(StatusCode, Json<SuccessEnvelope<JobData>>)> {
    let owner_id = extract_owner_id(&headers);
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
        owner_id.as_deref(),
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
    if files.len() > 1 && !processor.metadata().supports_multiple_inputs {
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
        owner_id.as_deref(),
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
    owner_id: Option<&str>,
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
                let stored = state
                    .files
                    .resolve_file_async(id.trim())
                    .await
                    .map_err(ApiError::from)?;
                verify_owner(stored.owner_id.as_deref(), owner_id)?;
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
    owner_id: Option<&str>,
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
            owner_id: owner_id.map(str::to_owned),
        };
        state.files.insert_result(artifact)?;
        state
            .files
            .persist_result_to_blob(&result_id)
            .await
            .map_err(ApiError::from)?;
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

async fn build_transformation_preview(
    state: &AppState,
    processor: &dyn crate::processor::Processor,
    meta: &ProcessorMetadata,
    artifacts: &[crate::file_store::FileArtifact],
    parameters: &Value,
) -> TaskPreviewDto {
    let caps = meta.preview_capabilities();
    let first = &artifacts[0];

    if !caps.transformation_preview {
        let mut fallback = BTreeMap::new();
        let mut base = build_preview(state, meta, first, &mut fallback)
            .await
            .unwrap_or_default();
        base.supported = false;
        base.exact = false;
        base.approximate = caps.approximate_preview;
        base.limitation_reason = caps
            .preview_limitations
            .map(str::to_owned)
            .or_else(|| Some("Transformation preview is not supported for this task.".to_owned()));
        if base.summary.is_empty() {
            base.summary = base
                .limitation_reason
                .clone()
                .unwrap_or_else(|| "Preview unavailable".to_owned());
        }
        return base;
    }

    if matches!(
        meta.task_id,
        "pdf.extract_pages" | "pdf.delete_pages" | "pdf.reorder_pages" | "pdf.split"
    ) {
        let path = first.path.clone();
        let pages_info =
            tokio::task::spawn_blocking(move || crate::engines::pdf::inspect_pdf_pages(&path))
                .await
                .ok()
                .and_then(Result::ok);
        if let Some(pages) = pages_info {
            let total = pages.len();
            if meta.task_id == "pdf.split" {
                match crate::engines::pdf::compute_split_page_groups(total, parameters) {
                    Ok((mode, groups)) => {
                        let out_doc_count = groups.len();
                        let resulting_pages: Vec<u32> =
                            groups.iter().flat_map(|g| g.iter().copied()).collect();
                        let out_page_count = resulting_pages.len();
                        let first_pages: Vec<usize> = groups
                            .iter()
                            .take(6)
                            .filter_map(|g| g.first().copied().map(|n| n as usize))
                            .collect();
                        let path2 = first.path.clone();
                        let group_thumbs = tokio::task::spawn_blocking(move || {
                            first_pages
                                .into_iter()
                                .filter_map(|p| {
                                    crate::engines::pdf::render_pdf_page_png(&path2, p, 240).ok()
                                })
                                .map(|b| format!("data:image/png;base64,{}", encode_base64(&b)))
                                .collect::<Vec<_>>()
                        })
                        .await
                        .unwrap_or_default();
                        let preview_data_url = group_thumbs.first().cloned();
                        let est_bytes = if total > 0 && out_page_count > 0 {
                            Some(
                                ((first.size_bytes * out_page_count as u64) / total as u64)
                                    .max(1024),
                            )
                        } else {
                            None
                        };
                        return TaskPreviewDto {
                            summary: format!(
                                "Split ({mode}): {out_doc_count} output PDF(s) covering {out_page_count} of {total} page(s)."
                            ),
                            approximate: true,
                            supported: true,
                            exact: true,
                            preview_data_url,
                            page_count: Some(total),
                            resulting_page_count: Some(out_page_count),
                            resulting_pages,
                            resulting_page_groups: groups,
                            output_document_count: Some(out_doc_count),
                            group_thumbnails: group_thumbs,
                            estimated_output_bytes: est_bytes,
                            ..Default::default()
                        };
                    }
                    Err(err) => {
                        return TaskPreviewDto {
                            summary: format!("Split preview unavailable: {err}"),
                            supported: false,
                            exact: false,
                            page_count: Some(total),
                            limitation_reason: Some(err.to_string()),
                            ..Default::default()
                        };
                    }
                }
            }

            let all_nums: Vec<u32> = (1..=total as u32).collect();
            let resulting_pages: Vec<u32> = match meta.task_id {
                "pdf.extract_pages" => parameters
                    .get("pages")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_u64().map(|n| n as u32))
                            .collect()
                    })
                    .unwrap_or_default(),
                "pdf.delete_pages" => {
                    let del: std::collections::HashSet<u32> = parameters
                        .get("pages")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_u64().map(|n| n as u32))
                                .collect()
                        })
                        .unwrap_or_default();
                    all_nums.into_iter().filter(|n| !del.contains(n)).collect()
                }
                "pdf.reorder_pages" => parameters
                    .get("order")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_u64().map(|n| n as u32))
                            .collect()
                    })
                    .unwrap_or(all_nums),
                _ => all_nums,
            };
            let first_out_page = resulting_pages.first().copied().unwrap_or(1) as usize;
            let path2 = first.path.clone();
            let thumb_png = tokio::task::spawn_blocking(move || {
                crate::engines::pdf::render_pdf_page_png(&path2, first_out_page, 320)
            })
            .await
            .ok()
            .and_then(Result::ok);
            let data_url =
                thumb_png.map(|b| format!("data:image/png;base64,{}", encode_base64(&b)));
            let out_count = resulting_pages.len();
            let est_bytes = if total > 0 && out_count > 0 {
                Some(((first.size_bytes * out_count as u64) / total as u64).max(1024))
            } else {
                None
            };
            return TaskPreviewDto {
                summary: format!(
                    "Output will contain {out_count} page(s) from {total} total page(s)."
                ),
                approximate: false,
                supported: true,
                exact: true,
                preview_data_url: data_url,
                page_count: Some(total),
                resulting_page_count: Some(out_count),
                resulting_pages,
                estimated_output_bytes: est_bytes,
                ..Default::default()
            };
        }
    }

    if matches!(
        meta.task_id,
        "archive.zip_extractor" | "archive.file_renamer"
    ) {
        let path = first.path.clone();
        let params_clone = parameters.clone();
        let task_id_owned = meta.task_id.to_owned();
        if let Ok(Ok(dto)) = tokio::task::spawn_blocking(move || -> Result<TaskPreviewDto, String> {
            let file = File::open(&path).map_err(|e| e.to_string())?;
            let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
            let selected: Option<std::collections::HashSet<String>> = params_clone
                .get("selected_entries")
                .and_then(Value::as_array)
                .filter(|a| !a.is_empty())
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(|s| s.replace('\\', "/").trim_start_matches('/').to_owned())
                        .collect()
                });
            let renames = params_clone.get("renames").and_then(Value::as_object);
            let mut rows = Vec::new();
            let mut total_bytes = 0u64;
            for i in 0..archive.len() {
                if let Ok(entry) = archive.by_index(i) {
                    if entry.is_dir() {
                        continue;
                    }
                    if let Ok(name_cow) = entry.name() {
                        let name = name_cow.into_owned();
                        if task_id_owned == "archive.zip_extractor" {
                            if let Some(sel) = &selected {
                                if !sel.contains(&name) {
                                    continue;
                                }
                            }
                            total_bytes = total_bytes.saturating_add(entry.size());
                            if rows.len() < 50 {
                                rows.push(vec![
                                    Value::String(name),
                                    Value::String(format!("{} B", entry.size())),
                                ]);
                            }
                        } else {
                            let new_name = renames
                                .and_then(|r| r.get(&name))
                                .and_then(Value::as_str)
                                .unwrap_or(&name)
                                .to_owned();
                            total_bytes = total_bytes.saturating_add(entry.size());
                            if rows.len() < 50 {
                                rows.push(vec![Value::String(name), Value::String(new_name)]);
                            }
                        }
                    }
                }
            }
            let count = rows.len();
            Ok(TaskPreviewDto {
                summary: if task_id_owned == "archive.zip_extractor" {
                    format!("Extraction preview: {count} file(s) selected ({total_bytes} B uncompressed)")
                } else {
                    format!("Rename preview: {count} archive file(s) inspected")
                },
                approximate: true,
                supported: true,
                exact: true,
                entry_count: Some(count),
                after_row_count: Some(count),
                preview_columns: vec![
                    "Source Entry".to_owned(),
                    if task_id_owned == "archive.zip_extractor" {
                        "Uncompressed Size".to_owned()
                    } else {
                        "Target Path".to_owned()
                    },
                ],
                preview_rows: rows,
                estimated_output_bytes: Some(total_bytes),
                ..Default::default()
            })
        })
        .await
        {
            return dto;
        }
    }

    let Ok((job_id, workspace)) = state.files.new_job_dir() else {
        return TaskPreviewDto {
            summary: "Could not allocate preview workspace".to_owned(),
            supported: false,
            ..Default::default()
        };
    };

    let mut files = Vec::with_capacity(artifacts.len());
    for (idx, artifact) in artifacts.iter().enumerate() {
        let dest = workspace.join(format!("preview-in-{idx}.{}", artifact.extension));
        if tokio::fs::copy(&artifact.path, &dest).await.is_err() {
            state.files.remove_job_dir(&workspace);
            return TaskPreviewDto {
                summary: "Could not stage input file for preview".to_owned(),
                supported: false,
                ..Default::default()
            };
        }
        files.push(ProcessingFile {
            path: dest,
            metadata: FileMetadata {
                file_name: artifact.file_name.clone(),
                content_type: Some(artifact.content_type.clone()),
                size_bytes: artifact.size_bytes,
            },
        });
    }

    let ctx = ProcessingContext {
        task_id: meta.task_id.to_owned(),
        correlation_id: format!("preview-{job_id}"),
        workspace_dir: workspace.clone(),
    };
    let input = ProcessInput {
        files,
        parameters: parameters.clone(),
    };
    let timeout = Duration::from_secs(state.config.task_timeout_seconds.min(10));
    let result = tokio::time::timeout(timeout, processor.process(&ctx, input)).await;

    let mut dto = TaskPreviewDto {
        supported: true,
        exact: !caps.approximate_preview,
        approximate: caps.approximate_preview,
        ..Default::default()
    };

    match result {
        Ok(Ok(out)) if !out.files.is_empty() => {
            let out_file = &out.files[0];
            let out_size = out_file.metadata.size_bytes;
            dto.estimated_output_bytes = Some(out_size);
            if meta.category == "image" {
                if let Ok(bytes) = tokio::fs::read(&out_file.path).await {
                    let out_path = out_file.path.clone();
                    if let Ok(Ok((w, h))) =
                        tokio::task::spawn_blocking(move || image::image_dimensions(&out_path))
                            .await
                    {
                        dto.width = Some(w);
                        dto.height = Some(h);
                        dto.summary = format!(
                            "Transformed image preview: {w} x {h} px ({} bytes)",
                            bytes.len()
                        );
                    }
                    if bytes.len() <= 2 * 1024 * 1024 {
                        let mime = out_file
                            .metadata
                            .content_type
                            .as_deref()
                            .unwrap_or("image/png");
                        dto.preview_data_url =
                            Some(format!("data:{mime};base64,{}", encode_base64(&bytes)));
                    }
                }
            } else if meta.category == "pdf" {
                let out_path = out_file.path.clone();
                if let Ok(Ok(png)) = tokio::task::spawn_blocking(move || {
                    crate::engines::pdf::render_pdf_page_png(&out_path, 1, 320)
                })
                .await
                {
                    dto.preview_data_url =
                        Some(format!("data:image/png;base64,{}", encode_base64(&png)));
                }
                dto.summary = format!("Transformed PDF page 1 preview ({out_size} bytes)");
            } else if meta.category == "spreadsheet" || meta.category == "csv" {
                let before_rows = first
                    .spreadsheet_metadata
                    .as_ref()
                    .and_then(|sm| sm.worksheets.first().map(|w| w.data_rows));
                let ext = out_file
                    .path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("csv");
                if let Some(fmt) = FileFormat::from_extension(ext).and_then(input_format) {
                    let sheet_name = parameters
                        .get("sheet")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| "Sheet1".to_owned());
                    let has_headers = parameters
                        .get("has_headers")
                        .and_then(Value::as_bool)
                        .unwrap_or(true);
                    if let Ok(page) = spreadsheet_calculator::preview_file_with_search(
                        out_file.path.clone(),
                        fmt,
                        sheet_name,
                        has_headers,
                        0,
                        20,
                        None,
                        Arc::clone(&state.spreadsheet_concurrency),
                    )
                    .await
                    {
                        dto.row_count = before_rows;
                        dto.after_row_count = Some(page.data_rows);
                        if let Some(before) = before_rows {
                            let removed = before.saturating_sub(page.data_rows);
                            dto.removed_count = Some(removed);
                            if meta.task_id.ends_with("remove_duplicate_rows") {
                                dto.duplicate_count = Some(removed);
                            }
                        }
                        dto.preview_columns = page.columns;
                        dto.preview_rows = page.rows;
                        dto.summary = format!(
                            "Transformed table preview: {} row(s) after processing",
                            page.data_rows
                        );
                    }
                }
            } else if meta.category == "text" {
                if let Ok(bytes) = tokio::fs::read(&out_file.path).await {
                    let text = String::from_utf8_lossy(&bytes);
                    let sample: String = text.lines().take(30).collect::<Vec<_>>().join("\n");
                    dto.preview_text = Some(sample.chars().take(2500).collect());
                    dto.line_count = Some(text.lines().count());
                    dto.summary =
                        format!("Transformed text preview ({} lines)", text.lines().count());
                }
            }
        }
        Ok(Err(err)) => {
            dto.supported = false;
            dto.limitation_reason = Some(err.to_string());
            dto.summary = format!("Preview could not be generated: {err}");
        }
        _ => {
            dto.supported = false;
            dto.limitation_reason = Some("Preview timed out or produced no output".to_owned());
            dto.summary = "Preview timed out or produced no output".to_owned();
        }
    }

    state.files.remove_job_dir(&workspace);
    dto
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}
