use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, Path, State},
    http::StatusCode,
    Json,
};

use crate::{
    engines::spreadsheet_calculator::{self, OutputFormat, PreviewPage},
    file_store::{created_at_unix, expires_at_unix, ResultArtifact},
    http::{
        dto::{CalculateRequest, CalculationData, SuccessEnvelope},
        errors::{ApiError, ApiResult},
        state::AppState,
    },
    validation::FileFormat,
};

use super::{input_format, validate_id};

pub async fn calculate(
    State(state): State<AppState>,
    Path(file_id): Path<String>,
    request: Result<Json<CalculateRequest>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<SuccessEnvelope<CalculationData>>)> {
    validate_id(&file_id)?;
    let Json(request) =
        request.map_err(|_| ApiError::bad_request("request body must be valid JSON"))?;
    let artifact = state.files.file(&file_id).map_err(ApiError::from)?;
    let format = FileFormat::from_extension(&artifact.extension)
        .and_then(input_format)
        .ok_or_else(|| ApiError::unsupported_format(&artifact.extension))?;

    let extension = match request.output.format {
        OutputFormat::Xlsx => "xlsx",
        OutputFormat::Csv => "csv",
    };
    let (result_id, output_path) = state.files.new_result_id_and_path(extension)?;
    let has_headers = request.config.has_headers;

    let output = match spreadsheet_calculator::calculate_file(
        artifact.path.clone(),
        artifact.file_name.clone(),
        state.config.max_file_size_bytes,
        Arc::clone(&state.spreadsheet_concurrency),
        request.config,
    )
    .await
    {
        Ok(output) => output,
        Err(error) => {
            let _ = state.files.remove_file(&output_path);
            return Err(error.into());
        }
    };

    if let Err(error) = spreadsheet_calculator::write_calculation_result_file(
        artifact.path.clone(),
        output_path.clone(),
        format,
        has_headers,
        output.clone(),
        request.output.clone(),
        Arc::clone(&state.spreadsheet_concurrency),
    )
    .await
    {
        let _ = state.files.remove_file(&output_path);
        return Err(error.into());
    }

    let preview: PreviewPage = match spreadsheet_calculator::preview_result_file(
        output_path.clone(),
        request.output.format,
        output.worksheet.clone(),
        true,
        0,
        request.output.preview_limit,
        Arc::clone(&state.spreadsheet_concurrency),
    )
    .await
    {
        Ok(preview) => preview,
        Err(error) => {
            let _ = state.files.remove_file(&output_path);
            return Err(error.into());
        }
    };

    let size_bytes = tokio::fs::metadata(&output_path)
        .await
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    let expires_at = expires_at_unix();
    let result = ResultArtifact {
        id: result_id.clone(),
        path: output_path.clone(),
        file_name: format!("calculation-result.{extension}"),
        content_type: match request.output.format {
            OutputFormat::Xlsx => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_owned()
            }
            OutputFormat::Csv => "text/csv; charset=utf-8".to_owned(),
        },
        format: Some(request.output.format),
        worksheet: Some(output.worksheet.clone()),
        status: "completed",
        size_bytes,
        input_files: vec![crate::processing::FileMetadata {
            file_name: artifact.file_name.clone(),
            content_type: Some(artifact.content_type.clone()),
            size_bytes: artifact.size_bytes,
        }],
        source_ids: vec![file_id],
        error: None,
        created_at_unix: created_at_unix(),
        expires_at_unix: expires_at,
    };
    if let Err(error) = state.files.insert_result(result) {
        let _ = state.files.remove_file(&output_path);
        return Err(error.into());
    }

    let data = CalculationData {
        result_id: result_id.clone(),
        calculation: (&output).into(),
        output: crate::http::dto::OutputFileDto {
            filename: format!("calculation-result.{extension}"),
            size_bytes,
            content_type: match request.output.format {
                OutputFormat::Xlsx => {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_owned()
                }
                OutputFormat::Csv => "text/csv; charset=utf-8".to_owned(),
            },
        },
        preview,
        download_url: format!("/api/results/{result_id}/download"),
        expires_at_unix: expires_at,
    };

    Ok((
        StatusCode::CREATED,
        Json(SuccessEnvelope::new(data, "calculation completed")),
    ))
}
