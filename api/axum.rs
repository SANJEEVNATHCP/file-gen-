use std::sync::Arc;

use filework_backend::{
    config::AppConfig, engines, http, http::AppState, logging, registry::TaskRegistry,
};
use tokio::sync::Semaphore;
use tower::ServiceBuilder;
use vercel_runtime::{axum::VercelLayer, Error};

#[tokio::main]
async fn main() -> Result<(), Error> {
    let _ = logging::init();
    let config = AppConfig::from_env().map_err(|err| Error::from(err.to_string()))?;
    let spreadsheet_concurrency = Arc::new(Semaphore::new(config.spreadsheet_concurrency));
    let mut registry = TaskRegistry::new();
    engines::register_processors_with_spreadsheet_semaphore(
        &mut registry,
        config.max_file_size_bytes,
        Arc::clone(&spreadsheet_concurrency),
    )
    .map_err(|err| Error::from(err.to_string()))?;

    let state = AppState::new(config, Arc::new(registry), spreadsheet_concurrency)
        .map_err(|err| Error::from(err.to_string()))?;
    let router = http::router(state);
    let app = ServiceBuilder::new()
        .layer(VercelLayer::new())
        .service(router);

    vercel_runtime::run(app).await
}
