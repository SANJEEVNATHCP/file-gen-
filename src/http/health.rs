use axum::{extract::State, Json};

use super::{
    dto::{ApiResponse, ReadyData, SuccessEnvelope},
    state::AppState,
};

pub async fn health_check() -> &'static str {
    "ok"
}

pub async fn ready(State(state): State<AppState>) -> ApiResponse<ReadyData> {
    (
        axum::http::StatusCode::OK,
        Json(SuccessEnvelope::new(
            ReadyData {
                status: "ready",
                registry_initialized: !state.registry.is_empty(),
                registered_tasks: state.registry.len(),
                storage_initialized: true,
                max_concurrent_tasks: state.config.max_concurrent_tasks,
            },
            "service is ready",
        )),
    )
}

#[cfg(test)]
mod tests {
    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
        Router,
    };
    use serde_json::Value;
    use std::sync::Arc;
    use tokio::sync::Semaphore;
    use tower::ServiceExt;

    use super::{health_check, ready};
    use crate::{engines, http::state::AppState, registry::TaskRegistry};

    #[tokio::test]
    async fn returns_a_healthy_status_body() {
        assert_eq!(health_check().await, "ok");
    }

    #[tokio::test]
    async fn readiness_reports_an_initialized_registry() {
        let mut registry = TaskRegistry::new();
        engines::register_processors(&mut registry, 1024).expect("processors should register");
        let state = AppState::new(
            crate::config::AppConfig {
                bind_addr: "127.0.0.1:3000".parse().unwrap(),
                max_file_size_bytes: 1024,
                allowed_origin: None,
                dev_allowed_origin: None,
                max_concurrent_tasks: 2,
                task_timeout_seconds: 5,
                spreadsheet_concurrency: 1,
                storage_root: None,
                artifact_ttl_seconds: 1800,
                cleanup_interval_seconds: 60,
                blob_token: None,
                blob_api_base: None,
                cron_secret: None,
            },
            Arc::new(registry),
            Arc::new(Semaphore::new(1)),
        )
        .expect("state should initialize");
        let app = Router::new()
            .route("/ready", axum::routing::get(ready))
            .with_state(state);

        let response = app
            .oneshot(Request::get("/ready").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["data"]["registeredTasks"], 60);
        assert_eq!(json["data"]["registryInitialized"], true);
    }
}
