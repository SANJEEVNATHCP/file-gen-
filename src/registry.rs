use std::{collections::HashMap, sync::Arc};

use crate::{error::AppError, processor::Processor};

#[derive(Default)]
pub struct TaskRegistry {
    processors: HashMap<String, Arc<dyn Processor>>,
}

impl TaskRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, processor: Arc<dyn Processor>) -> Result<(), AppError> {
        let task_type = processor.task_type();

        if self.processors.contains_key(task_type) {
            return Err(AppError::DuplicateTask {
                task_type: task_type.to_owned(),
            });
        }

        self.processors.insert(task_type.to_owned(), processor);
        Ok(())
    }

    pub fn get(&self, task_type: &str) -> Result<Arc<dyn Processor>, AppError> {
        self.processors
            .get(task_type)
            .cloned()
            .ok_or_else(|| AppError::TaskNotFound {
                task_type: task_type.to_owned(),
            })
    }

    pub fn task_ids(&self) -> Vec<&'static str> {
        let mut ids = self
            .processors
            .values()
            .map(|processor| processor.task_type())
            .collect::<Vec<_>>();
        ids.sort_unstable();
        ids
    }

    pub fn len(&self) -> usize {
        self.processors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.processors.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::TaskRegistry;
    use crate::{
        error::AppError,
        processing::{ProcessInput, ProcessOutput, ProcessingContext},
        processor::{Processor, ProcessorFuture},
    };

    struct StubProcessor {
        task_type: &'static str,
    }

    impl Processor for StubProcessor {
        fn task_type(&self) -> &'static str {
            self.task_type
        }

        fn process<'a>(
            &'a self,
            context: &'a ProcessingContext,
            input: ProcessInput,
        ) -> ProcessorFuture<'a> {
            Box::pin(async move {
                let _ = context;
                Ok(ProcessOutput { files: input.files })
            })
        }
    }

    fn stub(task_type: &'static str) -> Arc<dyn Processor> {
        Arc::new(StubProcessor { task_type })
    }

    #[tokio::test]
    async fn registers_and_runs_a_reusable_processor() {
        let mut registry = TaskRegistry::new();
        registry
            .register(stub("test.echo"))
            .expect("first registration should succeed");

        let context = ProcessingContext {
            task_id: "task-1".to_owned(),
            correlation_id: "request-1".to_owned(),
            workspace_dir: std::env::temp_dir(),
        };
        let output = registry
            .get("test.echo")
            .expect("registered task should be found")
            .process(&context, ProcessInput::default())
            .await
            .expect("stub processor should succeed");

        assert!(output.files.is_empty());
        assert_eq!(registry.len(), 1);
    }

    #[test]
    fn rejects_duplicate_task_types() {
        let mut registry = TaskRegistry::new();
        registry
            .register(stub("test.echo"))
            .expect("registration succeeds");

        let error = registry
            .register(stub("test.echo"))
            .expect_err("duplicate registration should fail");

        assert_eq!(
            error,
            AppError::DuplicateTask {
                task_type: "test.echo".to_owned()
            }
        );
    }

    #[test]
    fn reports_missing_task_types() {
        let registry = TaskRegistry::new();

        assert!(registry.is_empty());
        assert!(matches!(
            registry.get("missing"),
            Err(AppError::TaskNotFound { .. })
        ));
    }
}
