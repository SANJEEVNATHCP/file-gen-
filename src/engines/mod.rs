pub mod archive;
pub mod csv;
pub mod image;
pub mod office;
pub mod pdf;
pub mod powerpoint;
pub mod spreadsheet;
pub mod spreadsheet_calculator;
pub mod tabular;
pub mod text;
pub mod word;

use crate::{error::AppError, registry::TaskRegistry};
use std::sync::Arc;
use tokio::sync::Semaphore;

pub fn register_processors(
    registry: &mut TaskRegistry,
    max_file_size_bytes: u64,
) -> Result<(), AppError> {
    register_processors_with_spreadsheet_semaphore(
        registry,
        max_file_size_bytes,
        Arc::new(Semaphore::new(2)),
    )
}

pub fn register_processors_with_spreadsheet_semaphore(
    registry: &mut TaskRegistry,
    max_file_size_bytes: u64,
    spreadsheet_concurrency: Arc<Semaphore>,
) -> Result<(), AppError> {
    pdf::register_processors(registry, max_file_size_bytes)?;
    image::register_processors(registry, max_file_size_bytes)?;
    spreadsheet::register_processors_with_semaphore(
        registry,
        max_file_size_bytes,
        spreadsheet_concurrency,
    )?;
    csv::register_processors(registry, max_file_size_bytes)?;
    word::register_processors(registry, max_file_size_bytes)?;
    powerpoint::register_processors(registry, max_file_size_bytes)?;
    archive::register_processors(registry, max_file_size_bytes)?;
    text::register_processors(registry, max_file_size_bytes)
}

#[cfg(test)]
mod tests {
    use super::{
        archive, csv, image, pdf, powerpoint, register_processors, spreadsheet, text, word,
    };
    use crate::{config::DEFAULT_MAX_FILE_SIZE_BYTES, registry::TaskRegistry};

    #[test]
    fn registers_all_processors_without_collisions() {
        let mut registry = TaskRegistry::new();

        register_processors(&mut registry, DEFAULT_MAX_FILE_SIZE_BYTES)
            .expect("all processors should register");

        assert_eq!(registry.len(), 60);
        for task_id in pdf::task_ids()
            .into_iter()
            .chain(image::task_ids())
            .chain(spreadsheet::task_ids())
            .chain(csv::task_ids())
            .chain(word::task_ids())
            .chain(powerpoint::task_ids())
            .chain(archive::task_ids())
            .chain(text::task_ids())
        {
            assert_eq!(
                registry
                    .get(task_id)
                    .expect("processor should be registered")
                    .task_type(),
                task_id
            );
        }
    }
}
