use std::{future::Future, pin::Pin};

use crate::{
    error::AppError,
    processing::{ProcessInput, ProcessOutput, ProcessingContext},
};

pub type ProcessorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ProcessOutput, AppError>> + Send + 'a>>;

pub trait Processor: Send + Sync {
    fn task_type(&self) -> &'static str;

    fn category(&self) -> &'static str {
        self.task_type()
            .split_once('.')
            .map_or("general", |(category, _)| category)
    }

    fn supported_input_formats(&self) -> &'static [&'static str] {
        &[]
    }

    fn supported_output_formats(&self) -> &'static [&'static str] {
        &[]
    }

    fn process<'a>(
        &'a self,
        context: &'a ProcessingContext,
        input: ProcessInput,
    ) -> ProcessorFuture<'a>;
}
