use axum::{
    body::Body,
    extract::{Path, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::Response,
    Json,
};
use tokio_util::io::ReaderStream;

use crate::http::{
    dto::{ApiResponse, ResultData, SuccessEnvelope},
    errors::{ApiError, ApiResult},
    state::AppState,
};

use super::{extract_owner_id, safe_output_name, validate_id, verify_owner};

pub async fn get_result(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(result_id): Path<String>,
) -> ApiResult<ApiResponse<ResultData>> {
    validate_id(&result_id)?;
    let artifact = state
        .files
        .resolve_result_async(&result_id)
        .await
        .map_err(ApiError::from)?;
    verify_owner(
        artifact.owner_id.as_deref(),
        extract_owner_id(&headers).as_deref(),
    )?;
    Ok((
        StatusCode::OK,
        Json(SuccessEnvelope::new(
            ResultData::from(&artifact),
            "result found",
        )),
    ))
}

pub async fn download(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(result_id): Path<String>,
) -> ApiResult<Response> {
    validate_id(&result_id)?;
    let artifact = state
        .files
        .resolve_result_async(&result_id)
        .await
        .map_err(ApiError::from)?;
    verify_owner(
        artifact.owner_id.as_deref(),
        extract_owner_id(&headers).as_deref(),
    )?;
    let file = tokio::fs::File::open(&artifact.path)
        .await
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                ApiError::expired("result output")
            } else {
                ApiError::internal()
            }
        })?;

    let filename = safe_output_name(&artifact.file_name);
    let mut response = Response::new(Body::from_stream(ReaderStream::new(file)));
    *response.status_mut() = StatusCode::OK;
    let content_type = HeaderValue::from_str(&artifact.content_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, content_type);
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
            .map_err(|_| ApiError::bad_request("output file name cannot be used for download"))?,
    );
    Ok(response)
}

pub async fn delete_result(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(result_id): Path<String>,
) -> ApiResult<ApiResponse<serde_json::Value>> {
    validate_id(&result_id)?;
    let artifact = state
        .files
        .resolve_result_async(&result_id)
        .await
        .map_err(ApiError::from)?;
    verify_owner(
        artifact.owner_id.as_deref(),
        extract_owner_id(&headers).as_deref(),
    )?;
    state
        .files
        .delete_result_async(&result_id)
        .await
        .map_err(ApiError::from)?;
    Ok((
        StatusCode::OK,
        Json(SuccessEnvelope::new(
            serde_json::json!({}),
            "result deleted",
        )),
    ))
}
