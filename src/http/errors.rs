use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;

use crate::{error::AppError, file_store::ArtifactLookupError};

impl From<ArtifactLookupError> for ApiError {
    fn from(error: ArtifactLookupError) -> Self {
        match error {
            ArtifactLookupError::NotFound => Self::not_found("resource"),
            ArtifactLookupError::Expired => Self::expired("resource"),
            ArtifactLookupError::Internal(_) => Self::internal(),
        }
    }
}

#[derive(Serialize)]
pub struct ErrorEnvelope {
    pub success: bool,
    pub error: ErrorBody,
}

#[derive(Serialize)]
pub struct ErrorBody {
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl ApiError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "BAD_REQUEST", message)
    }

    pub fn invalid_file(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_FILE", message)
    }

    pub fn unsupported_format(extension: &str) -> Self {
        Self::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "UNSUPPORTED_FILE_FORMAT",
            format!("unsupported file format: {extension}"),
        )
    }

    pub fn too_large() -> Self {
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "FILE_TOO_LARGE",
            "uploaded file exceeds the configured size limit",
        )
    }

    pub fn invalid_parameters(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAMETERS",
            message,
        )
    }

    pub fn not_found(resource: &str) -> Self {
        Self::new(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            format!("{resource} was not found"),
        )
    }

    pub fn expired(resource: &str) -> Self {
        Self::new(
            StatusCode::GONE,
            "EXPIRED",
            format!("{resource} has expired"),
        )
    }

    pub fn task_not_found(task_id: &str) -> Self {
        Self::new(
            StatusCode::NOT_FOUND,
            "TASK_NOT_FOUND",
            format!("registered processor not found: {task_id}"),
        )
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "UNAUTHORIZED", message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "FORBIDDEN", message)
    }

    pub fn service_unavailable(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "SERVICE_UNAVAILABLE",
            message,
        )
    }

    pub fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL_ERROR",
            "the request could not be completed",
        )
    }

    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
}

impl From<AppError> for ApiError {
    fn from(error: AppError) -> Self {
        match error {
            AppError::InvalidFileName { detail } | AppError::Configuration { detail } => {
                Self::bad_request(detail)
            }
            AppError::UnsupportedFileFormat { extension } => Self::unsupported_format(&extension),
            AppError::FileTooLarge { .. } => Self::too_large(),
            AppError::InvalidFileContent
            | AppError::InvalidTextFile
            | AppError::FileFormatMismatch { .. } => {
                Self::invalid_file("file content does not match its declared format")
            }
            AppError::InvalidParameters { detail, .. } => Self::invalid_parameters(detail),
            AppError::TaskNotFound { task_type } => Self::task_not_found(&task_type),
            AppError::DuplicateTask { .. } => Self::internal(),
            AppError::Processing { detail, .. } => Self::service_unavailable(detail),
            AppError::FileAccess { .. } | AppError::Logging { .. } => Self::internal(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(ErrorEnvelope {
                success: false,
                error: ErrorBody {
                    code: self.code,
                    message: self.message,
                },
            }),
        )
            .into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
