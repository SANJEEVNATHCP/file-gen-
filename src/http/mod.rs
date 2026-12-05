mod dto;
mod errors;
mod handlers;
mod health;
mod middleware;
mod spreadsheet;
mod state;

use axum::{
    extract::DefaultBodyLimit,
    middleware::from_fn_with_state,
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
            "/api/files/{file_id}",
            get(handlers::files::get_file).delete(handlers::files::delete_file),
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
            "/api/tasks/{task_id}/execute",
            post(handlers::tasks::execute),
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
        .layer(DefaultBodyLimit::max(body_limit))
        .layer(from_fn_with_state(state.clone(), middleware::cors))
        .with_state(state)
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
