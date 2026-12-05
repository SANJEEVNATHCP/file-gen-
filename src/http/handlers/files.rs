use axum::{
    extract::{Path, State},
    Json,
};
use serde_json::{json, Value};

use crate::http::{
    dto::{ApiResponse, FileDto, SuccessEnvelope},
    errors::{ApiError, ApiResult},
    state::AppState,
};

use super::validate_id;

pub async fn get_file(
    State(state): State<AppState>,
    Path(file_id): Path<String>,
) -> ApiResult<ApiResponse<FileDto>> {
    validate_id(&file_id)?;
    let artifact = state.files.file(&file_id).map_err(ApiError::from)?;
    Ok((
        axum::http::StatusCode::OK,
        Json(SuccessEnvelope::new(FileDto::from(&artifact), "file found")),
    ))
}

pub async fn delete_file(
    State(state): State<AppState>,
    Path(file_id): Path<String>,
) -> ApiResult<ApiResponse<Value>> {
    validate_id(&file_id)?;
    state.files.delete_file(&file_id).map_err(ApiError::from)?;
    Ok((
        axum::http::StatusCode::OK,
        Json(SuccessEnvelope::new(json!({}), "file deleted")),
    ))
}
