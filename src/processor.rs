use std::{future::Future, pin::Pin};

use serde::Serialize;
use serde_json::{json, Value};

use crate::{
    error::AppError,
    processing::{ProcessInput, ProcessOutput, ProcessingContext},
};

pub type ProcessorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ProcessOutput, AppError>> + Send + 'a>>;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InputFileSpec {
    pub min_files: usize,
    pub max_files: usize,
    pub optional_files: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ParameterFieldSpec {
    pub name: &'static str,
    pub kind: &'static str,
    pub required: bool,
    pub description: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_value: Option<Value>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub allowed_values: &'static [&'static str],
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProcessorMetadata {
    pub task_id: &'static str,
    pub display_name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub supported_input_formats: &'static [&'static str],
    pub input_files: InputFileSpec,
    pub parameters: Vec<ParameterFieldSpec>,
    pub default_configuration: Value,
    pub supported_output_formats: &'static [&'static str],
    pub output_description: &'static str,
    pub supports_multiple_inputs: bool,
    pub workflow_compatible: bool,
}

pub fn param(
    name: &'static str,
    kind: &'static str,
    required: bool,
    description: &'static str,
    default_value: Option<Value>,
    allowed_values: &'static [&'static str],
) -> ParameterFieldSpec {
    ParameterFieldSpec {
        name,
        kind,
        required,
        description,
        default_value,
        allowed_values,
    }
}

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

    fn metadata(&self) -> ProcessorMetadata {
        ProcessorMetadata {
            task_id: self.task_type(),
            display_name: self.task_type(),
            category: self.category(),
            description: "",
            supported_input_formats: self.supported_input_formats(),
            input_files: InputFileSpec {
                min_files: 1,
                max_files: 1,
                optional_files: 0,
            },
            parameters: Vec::new(),
            default_configuration: json!({}),
            supported_output_formats: self.supported_output_formats(),
            output_description: "",
            supports_multiple_inputs: false,
            workflow_compatible: true,
        }
    }

    fn process<'a>(
        &'a self,
        context: &'a ProcessingContext,
        input: ProcessInput,
    ) -> ProcessorFuture<'a>;
}
