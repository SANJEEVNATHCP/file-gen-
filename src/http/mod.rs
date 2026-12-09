mod dto;
mod errors;
mod handlers;
mod health;
mod middleware;
mod spreadsheet;
mod state;

use std::path::{Component, Path, PathBuf};

use axum::{
    body::Body,
    extract::DefaultBodyLimit,
    http::{header, HeaderValue, StatusCode, Uri},
    middleware::from_fn_with_state,
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};

pub use state::AppState;

pub type SpreadsheetApiState = AppState;

pub fn router(state: AppState) -> Router {
    let body_limit = (state.config.max_file_size_bytes as usize).saturating_add(1024 * 1024);
    let legacy = spreadsheet::routes();

    Router::new()
        .route("/health", get(health::health_check))
        .route("/ready", get(health::ready))
        .route("/api/files/upload", post(handlers::upload::upload))
        .route(
            "/api/files/upload-authorize",
            post(handlers::files::upload_authorize),
        )
        .route(
            "/api/files/upload-complete",
            post(handlers::files::upload_complete),
        )
        .route("/api/cron/cleanup", get(handlers::files::cron_cleanup))
        .route(
            "/api/files/{file_id}",
            get(handlers::files::get_file).delete(handlers::files::delete_file),
        )
        .route(
            "/api/files/{file_id}/inspect",
            get(handlers::files::inspect_file),
        )
        .route("/api/files/{file_id}/raw", get(handlers::files::raw_file))
        .route(
            "/api/files/{file_id}/pdf/page/{page}",
            get(handlers::files::pdf_page_png),
        )
        .route(
            "/api/spreadsheet/{file_id}/metadata",
            get(handlers::metadata::metadata),
        )
        .route(
            "/api/spreadsheet/{file_id}/preview",
            get(handlers::preview::preview),
        )
        .route(
            "/api/spreadsheet/{file_id}/calculate",
            post(handlers::calculator::calculate),
        )
        .route("/api/tasks", get(handlers::tasks::list))
        .route(
            "/api/tasks/{task_id}/configuration",
            get(handlers::tasks::configuration),
        )
        .route(
            "/api/tasks/{task_id}/validate",
            post(handlers::tasks::validate),
        )
        .route(
            "/api/tasks/{task_id}/preview",
            post(handlers::tasks::preview),
        )
        .route(
            "/api/tasks/{task_id}/process",
            post(handlers::tasks::process),
        )
        .route(
            "/api/tasks/{task_id}/batch",
            post(handlers::tasks::process_batch),
        )
        .route(
            "/api/tasks/{task_id}/execute",
            post(handlers::tasks::execute),
        )
        .route(
            "/api/workflows/execute",
            post(handlers::tasks::execute_workflow),
        )
        .route(
            "/api/results/{result_id}",
            get(handlers::results::get_result).delete(handlers::results::delete_result),
        )
        .route(
            "/api/results/{result_id}/download",
            get(handlers::results::download),
        )
        .merge(legacy)
        .fallback(serve_frontend)
        .layer(DefaultBodyLimit::max(body_limit))
        .layer(from_fn_with_state(state.clone(), middleware::cors))
        .with_state(state)
}

async fn serve_frontend(uri: Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    if raw_path.starts_with("api/") || raw_path == "api" {
        return StatusCode::NOT_FOUND.into_response();
    }
    let rel = if raw_path.is_empty() {
        "index.html"
    } else {
        raw_path
    };
    let rel_path = Path::new(rel);
    if rel_path.components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let root = PathBuf::from("design");
    let target = root.join(rel_path);
    let Ok(canonical_root) = root.canonicalize() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(canonical_target) = target.canonicalize() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !canonical_target.starts_with(&canonical_root) || !canonical_target.is_file() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(bytes) = tokio::fs::read(&canonical_target).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let content_type = match canonical_target
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "application/javascript; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    };
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = StatusCode::OK;
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
}

pub fn router_with_spreadsheet(state: AppState) -> Router {
    router(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
    };
    use serde_json::Value;
    use std::sync::Arc;
    use tokio::sync::Semaphore;
    use tower::ServiceExt;

    #[tokio::test]
    async fn registers_all_api_routes() {
        let app = router(AppState::with_limits(1024 * 1024, Arc::new(Semaphore::new(2))).unwrap());
        for (method, path) in [
            ("GET", "/health"),
            ("GET", "/ready"),
            ("POST", "/api/files/upload"),
            ("GET", "/api/tasks"),
            ("GET", "/api/spreadsheet/uploads"),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_ne!(response.status(), StatusCode::NOT_FOUND, "{method} {path}");
        }
    }

    #[tokio::test]
    async fn ready_uses_the_standard_envelope() {
        let app = router(AppState::with_limits(1024, Arc::new(Semaphore::new(2))).unwrap());
        let response = app
            .oneshot(Request::get("/ready").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["success"], true);
        assert_eq!(json["data"]["registeredTasks"], 0);
    }
}
