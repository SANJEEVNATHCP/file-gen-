use std::sync::Arc;

use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    Json,
};

use crate::{
    engines::spreadsheet_calculator::{self, PreviewPage},
    http::{
        dto::{ApiResponse, PreviewQuery, SuccessEnvelope},
        errors::{ApiError, ApiResult},
        state::AppState,
    },
    validation::FileFormat,
};

use super::{extract_owner_id, input_format, validate_id, verify_owner};

const DEFAULT_PREVIEW_LIMIT: usize = 50;
const MAX_PREVIEW_LIMIT: usize = 500;

pub async fn preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(file_id): Path<String>,
    Query(query): Query<PreviewQuery>,
) -> ApiResult<ApiResponse<PreviewPage>> {
    validate_id(&file_id)?;
    let offset = query.offset.unwrap_or(0);
    let limit = query.limit.unwrap_or(DEFAULT_PREVIEW_LIMIT);
    if limit == 0 || limit > MAX_PREVIEW_LIMIT {
        return Err(ApiError::invalid_parameters(
            "limit must be between 1 and 500",
        ));
    }
    if let Some(search) = query.search.as_deref() {
        if search.chars().count() > 256 {
            return Err(ApiError::invalid_parameters(
                "search must contain at most 256 characters",
            ));
        }
    }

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
    let worksheet = query.worksheet.unwrap_or_else(|| {
        artifact
            .spreadsheet_metadata
            .as_ref()
            .and_then(|metadata| metadata.worksheets.first())
            .map(|worksheet| worksheet.name.clone())
            .unwrap_or_else(|| "Sheet1".to_owned())
    });

    let page = spreadsheet_calculator::preview_file_with_search(
        artifact.path.clone(),
        format,
        worksheet,
        query.has_headers.unwrap_or(true),
        offset,
        limit,
        query.search.as_deref(),
        Arc::clone(&state.spreadsheet_concurrency),
    )
    .await
    .map_err(ApiError::from)?;

    Ok((
        axum::http::StatusCode::OK,
        Json(SuccessEnvelope::new(page, "preview generated")),
    ))
}
