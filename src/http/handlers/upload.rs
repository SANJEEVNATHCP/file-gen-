use std::sync::Arc;

use axum::{
    extract::{multipart::MultipartRejection, Multipart, State},
    http::{HeaderMap, StatusCode},
    Json,
};

use crate::{
    engines::spreadsheet_calculator,
    file_store::{created_at_unix, expires_at_unix, FileArtifact},
    http::{
        dto::{ApiResponse, FileDto, SuccessEnvelope, UploadData},
        errors::{ApiError, ApiResult},
        state::AppState,
    },
    validation::validate_file,
};

use super::{allowed_format, extract_owner_id, input_format, stream_field, validate_upload_name};

pub async fn upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    multipart: Result<Multipart, MultipartRejection>,
) -> ApiResult<ApiResponse<UploadData>> {
    let owner_id = extract_owner_id(&headers);
    let mut multipart =
        multipart.map_err(|_| ApiError::bad_request("request must be multipart/form-data"))?;
    let _permit = Arc::clone(&state.upload_concurrency)
        .acquire_owned()
        .await
        .map_err(|_| ApiError::service_unavailable("upload concurrency limit reached"))?;

    let field = multipart
        .next_field()
        .await
        .map_err(|_| ApiError::bad_request("multipart body could not be read"))?
        .ok_or_else(|| ApiError::bad_request("a file field is required"))?;
    if field.name() != Some("file") {
        return Err(ApiError::bad_request("file field must be named file"));
    }
    let file_name = field
        .file_name()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| ApiError::bad_request("uploaded file name is required"))?
        .to_owned();
    let (file_name, extension) = validate_upload_name(&file_name)?;
    let format = allowed_format(&extension)?;

    let (file_id, path) = state.files.new_file_id_and_path(&extension)?;
    let mut output = tokio::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .await
        .map_err(|_| ApiError::internal())?;
    let mut field = field;
    let size_bytes =
        match stream_field(&mut field, &mut output, state.config.max_file_size_bytes).await {
            Ok(size) => size,
            Err(error) => {
                drop(output);
                let _ = state.files.remove_file(&path);
                return Err(error);
            }
        };
    drop(output);
    drop(field);
    if size_bytes == 0 {
        let _ = state.files.remove_file(&path);
        return Err(ApiError::invalid_file("uploaded file is empty"));
    }
    if multipart
        .next_field()
        .await
        .map_err(|_| ApiError::bad_request("multipart body could not be read"))?
        .is_some()
    {
        let _ = state.files.remove_file(&path);
        return Err(ApiError::bad_request(
            "upload must contain exactly one file field",
        ));
    }

    let validated =
        match validate_file(&path, &file_name, &state.validation_policy(vec![format])).await {
            Ok(validated) => validated,
            Err(error) => {
                let _ = state.files.remove_file(&path);
                return Err(error.into());
            }
        };

    let spreadsheet_metadata = match input_format(validated.format) {
        Some(format) => {
            match spreadsheet_calculator::inspect_file(
                path.clone(),
                format,
                true,
                Arc::clone(&state.spreadsheet_concurrency),
            )
            .await
            {
                Ok(metadata) => Some(metadata),
                Err(error) => {
                    let _ = state.files.remove_file(&path);
                    return Err(error.into());
                }
            }
        }
        None => None,
    };

    let artifact = FileArtifact {
        id: file_id.clone(),
        path: path.clone(),
        file_name: file_name.clone(),
        extension: validated.format.extension().to_owned(),
        content_type: validated.format.content_type().to_owned(),
        size_bytes: validated.metadata.size_bytes,
        created_at_unix: created_at_unix(),
        expires_at_unix: expires_at_unix(),
        spreadsheet_metadata,
        owner_id,
    };
    if let Err(error) = state.files.insert_file(artifact) {
        let _ = state.files.remove_file(&path);
        return Err(error.into());
    }
    if let Err(error) = state.files.persist_file_to_blob(&file_id).await {
        let _ = state.files.delete_file(&file_id);
        return Err(error.into());
    }
    let stored = state.files.file(&file_id).map_err(ApiError::from)?;
    let file = FileDto::from(&stored);

    Ok((
        StatusCode::CREATED,
        Json(SuccessEnvelope::new(UploadData { file }, "file uploaded")),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use axum::{
        body::Body,
        http::{Request, StatusCode},
        Router,
    };
    use serde_json::Value;
    use tokio::sync::Semaphore;
    use tower::ServiceExt;

    fn app(limit: u64) -> Router {
        let state = AppState::with_limits(limit, Arc::new(Semaphore::new(2)))
            .expect("state should initialize");
        Router::new()
            .route("/api/files/upload", axum::routing::post(upload))
            .with_state(state)
    }

    fn request(name: &str, content: &str) -> Request<Body> {
        let boundary = "fileflow-upload-test";
        let body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n{content}\r\n--{boundary}--\r\n"
        );
        Request::post("/api/files/upload")
            .header(
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .unwrap()
    }

    async fn json_body(response: axum::response::Response) -> Value {
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn accepts_a_valid_csv_upload() {
        let response = app(1024 * 1024)
            .oneshot(request("sales.csv", "department,amount\nIT,10\n"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = json_body(response).await;
        assert_eq!(body["success"], true);
        assert_eq!(body["data"]["file"]["filename"], "sales.csv");
        assert_eq!(body["data"]["file"]["extension"], "csv");
        assert!(body["data"]["file"]["fileId"].as_str().unwrap().len() == 32);
    }

    #[tokio::test]
    async fn rejects_unsupported_extension_and_invalid_signature() {
        let unsupported = app(1024)
            .oneshot(request("notes.exe", "plain text"))
            .await
            .unwrap();
        assert_eq!(unsupported.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

        let mismatch = app(1024)
            .oneshot(request("broken.xlsx", "not a workbook"))
            .await
            .unwrap();
        assert_eq!(mismatch.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(json_body(mismatch).await["error"]["code"], "INVALID_FILE");
    }

    #[tokio::test]
    async fn rejects_empty_oversized_and_path_like_names() {
        let empty = app(1024).oneshot(request("empty.csv", "")).await.unwrap();
        assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let oversized = app(8)
            .oneshot(request("large.csv", "a,b,c,d,e,f\n"))
            .await
            .unwrap();
        assert_eq!(oversized.status(), StatusCode::PAYLOAD_TOO_LARGE);

        let traversal = app(1024)
            .oneshot(request("..\\outside.csv", "a,b\n1,2\n"))
            .await
            .unwrap();
        assert_eq!(traversal.status(), StatusCode::BAD_REQUEST);
    }
}
