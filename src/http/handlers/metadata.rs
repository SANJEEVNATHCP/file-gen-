use std::sync::Arc;

use axum::{extract::Path, http::HeaderMap, Json};

use crate::{
    engines::spreadsheet_calculator,
    file_store::FileArtifact,
    http::{
        dto::{ApiResponse, ColumnTypeDto, SpreadsheetMetadataDto, SuccessEnvelope},
        errors::{ApiError, ApiResult},
        state::AppState,
    },
    validation::FileFormat,
};
use axum::extract::State;

use super::{extract_owner_id, input_format, validate_id, verify_owner};

pub async fn metadata(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(file_id): Path<String>,
) -> ApiResult<ApiResponse<SpreadsheetMetadataDto>> {
    validate_id(&file_id)?;
    let artifact = state
        .files
        .resolve_file_async(&file_id)
        .await
        .map_err(ApiError::from)?;
    verify_owner(
        artifact.owner_id.as_deref(),
        extract_owner_id(&headers).as_deref(),
    )?;
    let format = FileFormat::from_extension(&artifact.extension)
        .and_then(input_format)
        .ok_or_else(|| ApiError::unsupported_format(&artifact.extension))?;

    let metadata = match &artifact.spreadsheet_metadata {
        Some(metadata) => metadata.clone(),
        None => {
            let metadata = spreadsheet_calculator::inspect_file(
                artifact.path.clone(),
                format,
                true,
                Arc::clone(&state.spreadsheet_concurrency),
            )
            .await
            .map_err(ApiError::from)?;
            let _ = state
                .files
                .set_spreadsheet_metadata(&file_id, metadata.clone());
            metadata
        }
    };

    Ok((
        axum::http::StatusCode::OK,
        Json(SuccessEnvelope::new(
            to_dto(&artifact, &metadata),
            "spreadsheet metadata retrieved",
        )),
    ))
}

fn to_dto(
    artifact: &FileArtifact,
    metadata: &spreadsheet_calculator::SpreadsheetMetadata,
) -> SpreadsheetMetadataDto {
    let active = metadata.worksheets.first();
    let (row_count, column_count, headers, types) = match active {
        Some(worksheet) => (
            worksheet.data_rows,
            worksheet.columns.len(),
            worksheet
                .columns
                .iter()
                .filter_map(|column| column.header.clone())
                .collect::<Vec<_>>(),
            worksheet
                .columns
                .iter()
                .map(|column| ColumnTypeDto {
                    index: column.index,
                    header: column.header.clone(),
                    detected_type: type_name(column.inferred_type),
                })
                .collect(),
        ),
        None => (0, 0, Vec::new(), Vec::new()),
    };
    SpreadsheetMetadataDto {
        file_id: artifact.id.clone(),
        filename: artifact.file_name.clone(),
        size_bytes: artifact.size_bytes,
        worksheets: metadata.worksheets.clone(),
        active_worksheet: active.map(|worksheet| worksheet.name.clone()),
        row_count,
        column_count,
        column_headers: headers,
        detected_column_types: types,
    }
}

fn type_name(value: spreadsheet_calculator::InferredCellType) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| "unknown".to_owned())
}
