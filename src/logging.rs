use tracing::Level;

use crate::error::AppError;

pub fn init() -> Result<(), AppError> {
    tracing_subscriber::fmt()
        .with_max_level(Level::INFO)
        .try_init()
        .map_err(|error| AppError::Logging {
            detail: error.to_string(),
        })
}
