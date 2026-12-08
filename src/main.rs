use std::error::Error;
use std::sync::Arc;

use filework_backend::{
    config::AppConfig, engines, http, http::AppState, logging, registry::TaskRegistry,
};
use tokio::{net::TcpListener, sync::Semaphore};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    logging::init()?;
    let config = AppConfig::from_env()?;
    let spreadsheet_concurrency = Arc::new(Semaphore::new(config.spreadsheet_concurrency));
    let mut registry = TaskRegistry::new();
    engines::register_processors_with_spreadsheet_semaphore(
        &mut registry,
        config.max_file_size_bytes,
        Arc::clone(&spreadsheet_concurrency),
    )?;
    let registered_tasks = registry.len();
    let state = AppState::new(config, Arc::new(registry), spreadsheet_concurrency)?;
    let _cleanup_handle = state
        .files
        .spawn_cleanup_worker(std::time::Duration::from_secs(
            state.config.cleanup_interval_seconds,
        ));
    let listener = TcpListener::bind(state.config.bind_addr).await?;

    tracing::info!(
        address = %listener.local_addr()?,
        registered_tasks,
        "Filework backend listening"
    );
    axum::serve(listener, http::router(state)).await?;

    Ok(())
}
