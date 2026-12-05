use axum::{
    body::Body,
    extract::{Path, State},
    http::{header, HeaderValue, StatusCode},
    response::Response,
    Json,
};
use tokio_util::io::ReaderStream;

use crate::http::{
    dto::{ApiResponse, ResultData, SuccessEnvelope},
    errors::{ApiError, ApiResult},
    state::AppState,
};

use super::{safe_output_name, validate_id};

pub async fn get_result(
    State(state): State<AppState>,
    Path(result_id): Path<String>,
) -> ApiResult<ApiResponse<ResultData>> {
    validate_id(&result_id)?;
    let artifact = state.files.result(&result_id).map_err(ApiError::from)?;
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
    Path(result_id): Path<String>,
) -> ApiResult<Response> {
    validate_id(&result_id)?;
    let artifact = state.files.result(&result_id).map_err(ApiError::from)?;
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
    Path(result_id): Path<String>,
) -> ApiResult<ApiResponse<serde_json::Value>> {
    validate_id(&result_id)?;
    state
        .files
        .delete_result(&result_id)
        .map_err(ApiError::from)?;
    Ok((
        StatusCode::OK,
        Json(SuccessEnvelope::new(
            serde_json::json!({}),
            "result deleted",
        )),
    ))
}
