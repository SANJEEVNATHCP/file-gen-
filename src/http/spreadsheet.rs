use std::{path::PathBuf, sync::Arc, time::Instant};

use axum::{
    body::Body,
    extract::{
        multipart::MultipartRejection, rejection::JsonRejection, DefaultBodyLimit, Multipart, Path,
        Query, State,
    },
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use tokio::{fs::OpenOptions, io::AsyncWriteExt};
use tokio_util::io::ReaderStream;

use crate::{
    engines::spreadsheet_calculator::{
        self, CalculationConfig, InputFormat, OutputConfig, OutputFormat, PreviewPage,
    },
    error::AppError,
    file_store::{expires_at_unix, ArtifactLookupError, FileStore, ResultArtifact, UploadArtifact},
    http::{dto::CalculationSummary, state::AppState},
    validation::{validate_file, FileFormat, FileValidationPolicy},
};

const PREVIEW_LIMIT: usize = 50;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/spreadsheet/uploads",
            post(upload).layer(DefaultBodyLimit::disable()),
        )
        .route(
            "/api/spreadsheet/uploads/{upload_id}/preview",
            post(upload_preview),
        )
        .route("/api/spreadsheet/calculations", post(calculate))
        .route(
            "/api/spreadsheet/results/{result_id}/preview",
            get(result_preview),
        )
        .route(
            "/api/spreadsheet/results/{result_id}/download",
            get(download),
        )
}

async fn upload(
    State(state): State<AppState>,
    multipart: Result<Multipart, MultipartRejection>,
) -> Result<(StatusCode, Json<UploadResponse>), ApiError> {
    let mut multipart =
        multipart.map_err(|_| ApiError::bad_request("request must be multipart form data"))?;
    let _upload_permit = Arc::clone(&state.upload_concurrency)
        .acquire_owned()
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let field = multipart
        .next_field()
        .await
        .map_err(|error| ApiError::bad_request(error.to_string()))?
        .ok_or_else(|| ApiError::bad_request("multipart request must contain a file field"))?;
    if field.name() != Some("file") {
        return Err(ApiError::bad_request(
            "multipart file field must be named file",
        ));
    }
    let file_name = field
        .file_name()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| ApiError::bad_request("file name is required"))?
        .to_owned();
    let (upload_id, path) = state.files.new_upload_id_and_path()?;
    let mut output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;
    if let Err(error) = write_upload(&mut output, field, state.config.max_file_size_bytes).await {
        drop(output);
        cleanup_file(&state.files, &path).await;
        return Err(error);
    }
    drop(output);

    let extra_field = match multipart.next_field().await {
        Ok(field) => field,
        Err(error) => {
            cleanup_file(&state.files, &path).await;
            return Err(ApiError::bad_request(error.to_string()));
        }
    };
    if extra_field.is_some() {
        cleanup_file(&state.files, &path).await;
        return Err(ApiError::bad_request(
            "multipart request must contain exactly one file field",
        ));
    }

    let policy = spreadsheet_policy(state.config.max_file_size_bytes);
    let validated = match validate_file(&path, &file_name, &policy).await {
        Ok(validated) => validated,
        Err(error) => {
            cleanup_file(&state.files, &path).await;
            return Err(ApiError::from(error));
        }
    };
    let format = input_format(validated.format)?;
    let metadata = match spreadsheet_calculator::inspect_file(
        path.clone(),
        format,
        true,
        Arc::clone(&state.spreadsheet_concurrency),
    )
    .await
    {
        Ok(metadata) => metadata,
        Err(error) => {
            cleanup_file(&state.files, &path).await;
            return Err(ApiError::from(error));
        }
    };
    let expires_at = expires_at_unix();
    let upload = UploadArtifact {
        id: upload_id.clone(),
        path: path.clone(),
        file_name: file_name.clone(),
        format,
        metadata: metadata.clone(),
    };
    if let Err(error) = state.files.insert_upload(upload) {
        cleanup_file(&state.files, &path).await;
        return Err(ApiError::from(error));
    }

    Ok((
        StatusCode::CREATED,
        Json(UploadResponse {
            upload_id,
            file_name,
            format,
            size_bytes: validated.metadata.size_bytes,
            worksheets: metadata.worksheets,
            expires_at_unix: expires_at,
        }),
    ))
}

async fn write_upload(
    output: &mut tokio::fs::File,
    mut field: axum::extract::multipart::Field<'_>,
    max_file_size_bytes: u64,
) -> Result<(), ApiError> {
    let mut size_bytes = 0u64;
    while let Some(chunk) = field
        .chunk()
        .await
        .map_err(|error| ApiError::bad_request(error.to_string()))?
    {
        size_bytes = size_bytes
            .checked_add(chunk.len() as u64)
            .ok_or_else(|| ApiError::too_large())?;
        if size_bytes > max_file_size_bytes {
            return Err(ApiError::too_large());
        }
        output
            .write_all(&chunk)
            .await
            .map_err(|error| ApiError::internal(error.to_string()))?;
    }
    output
        .flush()
        .await
        .map_err(|error| ApiError::internal(error.to_string()))
}

async fn upload_preview(
    State(state): State<AppState>,
    upload_id: Result<Path<String>, axum::extract::rejection::PathRejection>,
    request: Result<Json<PreviewRequest>, JsonRejection>,
) -> Result<Json<PreviewPage>, ApiError> {
    let Path(upload_id) = upload_id.map_err(|_| ApiError::bad_request("upload ID is invalid"))?;
    let Json(request) =
        request.map_err(|_| ApiError::bad_request("request body must be valid JSON"))?;
    let upload = state.files.upload(&upload_id).map_err(ApiError::lookup)?;
    let worksheet = request.worksheet.unwrap_or_else(|| {
        upload
            .metadata
            .worksheets
            .first()
            .map(|worksheet| worksheet.name.clone())
            .unwrap_or_else(|| "Sheet1".to_owned())
    });
    let page = spreadsheet_calculator::preview_file(
        upload.path,
        upload.format,
        worksheet,
        request.has_headers,
        request.offset,
        request.limit,
        Arc::clone(&state.spreadsheet_concurrency),
    )
    .await
    .map_err(ApiError::from)?;
    Ok(Json(page))
}

async fn calculate(
    State(state): State<AppState>,
    request: Result<Json<CalculateRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<CalculateResponse>), ApiError> {
    let Json(request) =
        request.map_err(|_| ApiError::bad_request("request body must be valid JSON"))?;
    let upload = state
        .files
        .upload(&request.upload_id)
        .map_err(ApiError::lookup)?;
    let (result_id, output_path) = state
        .files
        .new_result_id_and_path(output_extension(request.output.format))?;
    let started = Instant::now();
    let output = match spreadsheet_calculator::calculate_and_write_file(
        upload.path,
        upload.file_name,
        output_path.clone(),
        state.config.max_file_size_bytes,
        Arc::clone(&state.spreadsheet_concurrency),
        request.config,
        request.output.clone(),
    )
    .await
    {
        Ok(output) => output,
        Err(error) => {
            cleanup_file(&state.files, &output_path).await;
            return Err(ApiError::from(error));
        }
    };
    let preview = match spreadsheet_calculator::preview_result_file(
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
            cleanup_file(&state.files, &output_path).await;
            return Err(ApiError::from(error));
        }
    };
    let expires_at = expires_at_unix();
    let result = ResultArtifact {
        id: result_id.clone(),
        path: output_path.clone(),
        file_name: format!(
            "spreadsheet-result.{}",
            output_extension(request.output.format)
        ),
        content_type: output_content_type(request.output.format).to_owned(),
        format: Some(request.output.format),
        worksheet: Some(output.worksheet.clone()),
        status: "completed",
        size_bytes: 0,
        input_files: Vec::new(),
        source_ids: vec![upload.id.clone()],
        error: None,
        created_at_unix: crate::file_store::created_at_unix(),
        expires_at_unix: expires_at,
        owner_id: None,
    };
    if let Err(error) = state.files.insert_result(result) {
        cleanup_file(&state.files, &output_path).await;
        return Err(ApiError::from(error));
    }
    let warnings = output.warnings.clone();

    Ok((
        StatusCode::CREATED,
        Json(CalculateResponse {
            result_id: result_id.clone(),
            operation: output.operation,
            worksheet: output.worksheet.clone(),
            input_rows: output.input_rows,
            processed_rows: output.processed_rows,
            result_columns: preview.columns.clone(),
            calculation: CalculationSummary::from(&output),
            warnings,
            processing_ms: started.elapsed().as_millis(),
            preview,
            preview_url: format!("/api/spreadsheet/results/{result_id}/preview"),
            download_url: format!("/api/spreadsheet/results/{result_id}/download"),
            expires_at_unix: expires_at,
        }),
    ))
}

async fn result_preview(
    State(state): State<AppState>,
    result_id: Result<Path<String>, axum::extract::rejection::PathRejection>,
    query: Result<Query<PaginationQuery>, axum::extract::rejection::QueryRejection>,
) -> Result<Json<PreviewPage>, ApiError> {
    let Path(result_id) = result_id.map_err(|_| ApiError::bad_request("result ID is invalid"))?;
    let Query(query) = query.map_err(|_| ApiError::bad_request("pagination query is invalid"))?;
    let result = state.files.result(&result_id).map_err(ApiError::lookup)?;
    let page = spreadsheet_calculator::preview_result_file(
        result.path,
        result.format.unwrap_or(OutputFormat::Csv),
        result
            .worksheet
            .clone()
            .unwrap_or_else(|| "Sheet1".to_owned()),
        true,
        query.offset.unwrap_or(0),
        query.limit.unwrap_or(PREVIEW_LIMIT),
        Arc::clone(&state.spreadsheet_concurrency),
    )
    .await
    .map_err(ApiError::from)?;
    Ok(Json(page))
}

async fn download(
    State(state): State<AppState>,
    result_id: Result<Path<String>, axum::extract::rejection::PathRejection>,
) -> Result<Response, ApiError> {
    let Path(result_id) = result_id.map_err(|_| ApiError::bad_request("result ID is invalid"))?;
    let result = state.files.result(&result_id).map_err(ApiError::lookup)?;
    let file = tokio::fs::File::open(&result.path).await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            ApiError::not_found()
        } else {
            ApiError::internal(error.to_string())
        }
    })?;
    let (content_type, extension) = match result.format.unwrap_or(OutputFormat::Csv) {
        OutputFormat::Xlsx => (
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "xlsx",
        ),
        OutputFormat::Csv => ("text/csv; charset=utf-8", "csv"),
    };
    let mut response = Response::new(Body::from_stream(ReaderStream::new(file)));
    *response.status_mut() = StatusCode::OK;
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!(
            "attachment; filename=\"spreadsheet-result.{extension}\""
        ))
        .map_err(|error| ApiError::internal(error.to_string()))?,
    );
    Ok(response)
}

#[derive(Deserialize)]
struct CalculateRequest {
    upload_id: String,
    config: CalculationConfig,
    #[serde(default)]
    output: OutputConfig,
}

#[derive(Deserialize)]
#[serde(default)]
struct PreviewRequest {
    worksheet: Option<String>,
    has_headers: bool,
    offset: usize,
    limit: usize,
}

impl Default for PreviewRequest {
    fn default() -> Self {
        Self {
            worksheet: None,
            has_headers: true,
            offset: 0,
            limit: PREVIEW_LIMIT,
        }
    }
}

#[derive(Deserialize, Default)]
struct PaginationQuery {
    offset: Option<usize>,
    limit: Option<usize>,
}

#[derive(Serialize)]
struct UploadResponse {
    upload_id: String,
    file_name: String,
    format: InputFormat,
    size_bytes: u64,
    worksheets: Vec<crate::engines::spreadsheet_calculator::WorksheetMetadata>,
    expires_at_unix: u64,
}

#[derive(Serialize)]
struct CalculateResponse {
    result_id: String,
    operation: &'static str,
    worksheet: String,
    input_rows: usize,
    processed_rows: usize,
    result_columns: Vec<String>,
    calculation: CalculationSummary,
    warnings: Vec<String>,
    processing_ms: u128,
    preview: PreviewPage,
    preview_url: String,
    download_url: String,
    expires_at_unix: u64,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: ErrorBody,
}

#[derive(Serialize)]
struct ErrorBody {
    code: &'static str,
    message: String,
    field: Option<String>,
}

struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
    field: Option<String>,
}

impl ApiError {
    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: "bad_request",
            message: message.into(),
            field: None,
        }
    }

    fn too_large() -> Self {
        Self {
            status: StatusCode::PAYLOAD_TOO_LARGE,
            code: "file_too_large",
            message: "uploaded file exceeds the configured size limit".to_owned(),
            field: Some("file".to_owned()),
        }
    }

    fn not_found() -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            code: "not_found",
            message: "spreadsheet artifact was not found or has expired".to_owned(),
            field: None,
        }
    }

    fn internal(_detail: String) -> Self {
        tracing::error!("spreadsheet API internal failure");
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "internal_error",
            message: "spreadsheet processing failed".to_owned(),
            field: None,
        }
    }

    fn lookup(error: ArtifactLookupError) -> Self {
        match error {
            ArtifactLookupError::NotFound | ArtifactLookupError::Expired => Self::not_found(),
            ArtifactLookupError::Internal(detail) => Self::internal(detail),
        }
    }
}

impl From<AppError> for ApiError {
    fn from(error: AppError) -> Self {
        match error {
            AppError::UnsupportedFileFormat { extension } => Self {
                status: StatusCode::UNSUPPORTED_MEDIA_TYPE,
                code: "unsupported_file_format",
                message: format!("unsupported spreadsheet format: {extension}"),
                field: Some("file".to_owned()),
            },
            AppError::FileTooLarge { .. } => Self::too_large(),
            AppError::FileFormatMismatch { .. }
            | AppError::InvalidFileContent
            | AppError::InvalidTextFile => Self {
                status: StatusCode::UNPROCESSABLE_ENTITY,
                code: "invalid_file_content",
                message: "uploaded content does not match a supported spreadsheet format"
                    .to_owned(),
                field: Some("file".to_owned()),
            },
            AppError::InvalidFileName { detail } => Self::bad_request(detail),
            AppError::InvalidParameters { parameter, detail } => Self {
                status: StatusCode::UNPROCESSABLE_ENTITY,
                code: "invalid_parameters",
                message: detail,
                field: Some(parameter),
            },
            error => Self::internal(error.to_string()),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(ErrorResponse {
                error: ErrorBody {
                    code: self.code,
                    message: self.message,
                    field: self.field,
                },
            }),
        )
            .into_response()
    }
}

fn spreadsheet_policy(max_file_size_bytes: u64) -> FileValidationPolicy {
    FileValidationPolicy {
        max_file_size_bytes,
        allowed_formats: vec![FileFormat::Csv, FileFormat::Xls, FileFormat::Xlsx],
    }
}

fn output_extension(format: OutputFormat) -> &'static str {
    match format {
        OutputFormat::Xlsx => "xlsx",
        OutputFormat::Csv => "csv",
    }
}

fn output_content_type(format: OutputFormat) -> &'static str {
    match format {
        OutputFormat::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        OutputFormat::Csv => "text/csv; charset=utf-8",
    }
}

fn input_format(format: FileFormat) -> Result<InputFormat, ApiError> {
    match format {
        FileFormat::Csv => Ok(InputFormat::Csv),
        FileFormat::Xls => Ok(InputFormat::Xls),
        FileFormat::Xlsx => Ok(InputFormat::Xlsx),
        _ => Err(ApiError::bad_request("unsupported spreadsheet format")),
    }
}

async fn cleanup_file(store: &FileStore, path: &PathBuf) {
    if let Err(error) = store.remove_file(path) {
        tracing::warn!(error = %error, "temporary spreadsheet artifact cleanup failed");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
        Router,
    };
    use serde_json::{json, Value};
    use tokio::sync::Semaphore;
    use tower::ServiceExt;

    use super::{routes, AppState};

    fn app(max_file_size_bytes: u64) -> Router {
        let state = AppState::with_limits(max_file_size_bytes, Arc::new(Semaphore::new(2)))
            .expect("API state should initialize");
        Router::new().merge(routes()).with_state(state)
    }

    fn upload_request(file_name: &str, content: &str) -> Request<Body> {
        let boundary = "fileflow-test-boundary";
        let body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: text/csv\r\n\r\n{content}\r\n--{boundary}--\r\n"
        );
        Request::post("/api/spreadsheet/uploads")
            .header(
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .expect("multipart request should be valid")
    }

    async fn response_json(response: axum::response::Response) -> Value {
        let body = to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("response body should be readable");
        serde_json::from_slice(&body).expect("response should contain JSON")
    }

    #[tokio::test]
    async fn uploads_calculates_and_downloads_a_csv_result() {
        let app = app(1024 * 1024);
        let response = app
            .clone()
            .oneshot(upload_request(
                "sales.csv",
                "department,amount\nIT,10\nHR,20\n",
            ))
            .await
            .expect("upload request should complete");
        assert_eq!(response.status(), StatusCode::CREATED);
        let upload: Value = response_json(response).await;
        let upload_id = upload["upload_id"]
            .as_str()
            .expect("upload ID should be returned");

        let calculation = json!({
            "upload_id": upload_id,
            "config": {
                "worksheet": "Sheet1",
                "has_headers": true,
                "numeric_policy": { "missing": "skip", "invalid": "error" },
                "operation": {
                    "operation": "aggregate",
                    "metric": "sum",
                    "column": { "kind": "index", "value": 2 }
                }
            },
            "output": {
                "mode": "summary",
                "format": "csv",
                "preview_limit": 50,
                "numeric_precision": 2
            }
        });
        let response = app
            .clone()
            .oneshot(
                Request::post("/api/spreadsheet/calculations")
                    .header("content-type", "application/json")
                    .body(Body::from(calculation.to_string()))
                    .expect("calculation request should be valid"),
            )
            .await
            .expect("calculation request should complete");
        assert_eq!(response.status(), StatusCode::CREATED);
        let result: Value = response_json(response).await;
        assert_eq!(result["calculation"]["values"]["value"], 30.0);
        let download_url = result["download_url"]
            .as_str()
            .expect("download URL should be returned");

        let response = app
            .oneshot(
                Request::get(download_url)
                    .body(Body::empty())
                    .expect("download request should be valid"),
            )
            .await
            .expect("download request should complete");
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("download body should be readable");
        assert!(String::from_utf8_lossy(&body).contains("sum,30"));
    }

    #[tokio::test]
    async fn rejects_unsupported_uploads_and_oversized_content() {
        let app = app(8);
        let unsupported = app
            .clone()
            .oneshot(upload_request("notes.txt", "a,b\n1,2\n"))
            .await
            .expect("upload request should complete");
        assert_eq!(unsupported.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

        let oversized = app
            .oneshot(upload_request("large.csv", "amount\n123456789\n"))
            .await
            .expect("upload request should complete");
        assert_eq!(oversized.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[tokio::test]
    async fn invalid_spreadsheet_content_returns_a_structured_client_error() {
        let response = app(1024)
            .oneshot(upload_request("broken.xlsx", "not a workbook"))
            .await
            .expect("upload request should complete");

        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body = response_json(response).await;
        assert_eq!(body["error"]["code"], "invalid_file_content");
    }
}
