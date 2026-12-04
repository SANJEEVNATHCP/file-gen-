use std::error::Error;

use filework_backend::{config::AppConfig, engines, http, logging, registry::TaskRegistry};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    logging::init()?;
    let config = AppConfig::from_env()?;
    let mut registry = TaskRegistry::new();
    engines::register_processors(&mut registry, config.max_file_size_bytes)?;
    let listener = TcpListener::bind(config.bind_addr).await?;

    tracing::info!(
        address = %listener.local_addr()?,
        registered_tasks = registry.len(),
        "Filework backend listening"
    );
    axum::serve(listener, http::router()).await?;

    Ok(())
}
