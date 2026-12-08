use axum::{http::StatusCode, Json};
use serde::{Deserialize, Serialize};

use crate::{
    engines::spreadsheet_calculator::{
        CalculationConfig, CalculationOutput, CalculationValues, CorrelationResult, FormulaResult,
        FormulaValue, HeaderIssue, OutputConfig, StatisticsSummary, WorksheetMetadata,
    },
    file_store::{FileArtifact, ResultArtifact},
    processing::FileMetadata,
    processor::{InputFileSpec, ParameterFieldSpec, PreviewCapabilities, ProcessorMetadata},
};

#[derive(Serialize)]
pub struct SuccessEnvelope<T> {
    pub success: bool,
    pub data: T,
    pub message: String,
}

impl<T> SuccessEnvelope<T> {
    pub fn new(data: T, message: impl Into<String>) -> Self {
        Self {
            success: true,
            data,
            message: message.into(),
        }
    }
}

pub type ApiResponse<T> = (StatusCode, Json<SuccessEnvelope<T>>);

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileDto {
    pub file_id: String,
    pub filename: String,
    pub size_bytes: u64,
    pub extension: String,
    pub content_type: String,
    pub created_at_unix: u64,
    pub expires_at_unix: u64,
}

impl From<&FileArtifact> for FileDto {
    fn from(artifact: &FileArtifact) -> Self {
        Self {
            file_id: artifact.id.clone(),
            filename: artifact.file_name.clone(),
            size_bytes: artifact.size_bytes,
            extension: artifact.extension.clone(),
            content_type: artifact.content_type.clone(),
            created_at_unix: artifact.created_at_unix,
            expires_at_unix: artifact.expires_at_unix,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadData {
    pub file: FileDto,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyData {
    pub status: &'static str,
    pub registry_initialized: bool,
    pub registered_tasks: usize,
    pub storage_initialized: bool,
    pub max_concurrent_tasks: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpreadsheetMetadataDto {
    pub file_id: String,
    pub filename: String,
    pub size_bytes: u64,
    pub worksheets: Vec<WorksheetMetadata>,
    pub active_worksheet: Option<String>,
    pub row_count: usize,
    pub column_count: usize,
    pub column_headers: Vec<String>,
    pub detected_column_types: Vec<ColumnTypeDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnTypeDto {
    pub index: usize,
    pub header: Option<String>,
    pub detected_type: String,
}

#[derive(Debug, Deserialize)]
pub struct PreviewQuery {
    pub worksheet: Option<String>,
    pub has_headers: Option<bool>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
    pub search: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct HeaderQuery {
    pub has_headers: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDto {
    pub task_id: String,
    pub category: String,
    pub display_name: String,
    pub description: String,
    pub supported_input_formats: Vec<String>,
    pub input_files: InputFileSpec,
    pub parameters: Vec<ParameterFieldSpec>,
    pub default_configuration: serde_json::Value,
    pub supported_output_formats: Vec<String>,
    pub output_description: String,
    pub supports_multiple_inputs: bool,
    pub preview_capable: bool,
    pub preview_capabilities: PreviewCapabilities,
    pub workflow_compatible: bool,
}

impl From<ProcessorMetadata> for TaskDto {
    fn from(meta: ProcessorMetadata) -> Self {
        let preview_capabilities = meta.preview_capabilities();
        Self {
            task_id: meta.task_id.to_owned(),
            category: meta.category.to_owned(),
            display_name: meta.display_name.to_owned(),
            description: meta.description.to_owned(),
            supported_input_formats: meta
                .supported_input_formats
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            input_files: meta.input_files,
            parameters: meta.parameters,
            default_configuration: meta.default_configuration,
            supported_output_formats: meta
                .supported_output_formats
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            output_description: meta.output_description.to_owned(),
            supports_multiple_inputs: meta.supports_multiple_inputs,
            preview_capable: meta.preview_capable,
            preview_capabilities,
            workflow_compatible: meta.workflow_compatible,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskConfigurationDto {
    pub task_id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub input_formats: Vec<String>,
    pub output_formats: Vec<String>,
    pub input_files: InputFileSpec,
    pub batch_support: bool,
    pub preview_capable: bool,
    pub preview_capabilities: PreviewCapabilities,
    pub workflow_compatible: bool,
    pub max_file_size_bytes: u64,
    pub price_inr: u32,
    pub properties: Vec<ParameterFieldSpec>,
    pub default_configuration: serde_json::Value,
    pub output_description: String,
}

impl TaskConfigurationDto {
    pub fn from_metadata(meta: ProcessorMetadata, max_file_size_bytes: u64) -> Self {
        let preview_capabilities = meta.preview_capabilities();
        Self {
            task_id: meta.task_id.to_owned(),
            name: meta.display_name.to_owned(),
            category: meta.category.to_owned(),
            description: meta.description.to_owned(),
            input_formats: meta
                .supported_input_formats
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            output_formats: meta
                .supported_output_formats
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            input_files: meta.input_files,
            batch_support: meta.supports_multiple_inputs,
            preview_capable: meta.preview_capable,
            preview_capabilities,
            workflow_compatible: meta.workflow_compatible,
            max_file_size_bytes,
            price_inr: 10,
            properties: meta.parameters,
            default_configuration: meta.default_configuration,
            output_description: meta.output_description.to_owned(),
        }
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskOutputOptions {
    pub format: Option<String>,
    pub filename: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskValidateRequest {
    #[serde(alias = "input_file_id")]
    pub input_file_id: Option<String>,
    #[serde(default, alias = "input_file_ids")]
    pub input_file_ids: Vec<String>,
    #[serde(default)]
    pub properties: serde_json::Value,
    #[serde(default)]
    pub output: Option<TaskOutputOptions>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskPreviewDto {
    pub summary: String,
    pub approximate: bool,
    pub supported: bool,
    pub exact: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limitation_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_data_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_text: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub preview_columns: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub preview_rows: Vec<Vec<serde_json::Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resulting_page_count: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub resulting_pages: Vec<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub resulting_page_groups: Vec<Vec<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_document_count: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub group_thumbnails: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_row_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duplicate_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_output_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub worksheets: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskValidateResponse {
    pub valid: bool,
    pub field_errors: std::collections::BTreeMap<String, String>,
    pub warnings: Vec<String>,
    pub resolved_configuration: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<TaskPreviewDto>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskProcessRequest {
    #[serde(alias = "input_file_id")]
    pub input_file_id: Option<String>,
    #[serde(default, alias = "input_file_ids")]
    pub input_file_ids: Vec<String>,
    #[serde(default)]
    pub properties: serde_json::Value,
    #[serde(default)]
    pub output: Option<TaskOutputOptions>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskListData {
    pub tasks: Vec<TaskDto>,
    pub total: usize,
}

#[derive(Debug, Deserialize)]
pub struct CalculateRequest {
    #[serde(flatten)]
    pub config: CalculationConfig,
    #[serde(default)]
    pub output: OutputConfig,
}

#[derive(Serialize)]
pub struct CalculationSummary {
    pub operation: &'static str,
    pub worksheet: String,
    pub input_rows: usize,
    pub processed_rows: usize,
    pub values: CalculationValueSummary,
    pub header_issues: Vec<HeaderIssue>,
    pub warnings: Vec<String>,
}

impl From<&CalculationOutput> for CalculationSummary {
    fn from(output: &CalculationOutput) -> Self {
        Self {
            operation: output.operation,
            worksheet: output.worksheet.clone(),
            input_rows: output.input_rows,
            processed_rows: output.processed_rows,
            values: CalculationValueSummary::from(&output.values),
            header_issues: output.header_issues.clone(),
            warnings: output.warnings.clone(),
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum CalculationValueSummary {
    Scalar(Option<f64>),
    Rows { row_count: usize },
    Ranks { row_count: usize },
    Groups { group_count: usize },
    Encodings { row_count: usize },
    Statistics(StatisticsSummarySummary),
    Correlation(CorrelationResult),
    Formula(FormulaValueSummary),
}

impl From<&CalculationValues> for CalculationValueSummary {
    fn from(values: &CalculationValues) -> Self {
        match values {
            CalculationValues::Scalar(value) => Self::Scalar(*value),
            CalculationValues::Rows(values) => Self::Rows {
                row_count: values.len(),
            },
            CalculationValues::Ranks(values) => Self::Ranks {
                row_count: values.len(),
            },
            CalculationValues::Groups(groups) => Self::Groups {
                group_count: groups.len(),
            },
            CalculationValues::Encodings(values) => Self::Encodings {
                row_count: values.len(),
            },
            CalculationValues::Statistics(summary) => {
                Self::Statistics(StatisticsSummarySummary::from(summary))
            }
            CalculationValues::Correlation(result) => Self::Correlation(result.clone()),
            CalculationValues::Formula(FormulaResult::Scalar(value)) => {
                Self::Formula(FormulaValueSummary::Scalar(value.clone()))
            }
            CalculationValues::Formula(FormulaResult::Rows(values)) => {
                Self::Formula(FormulaValueSummary::Rows {
                    row_count: values.len(),
                })
            }
        }
    }
}

#[derive(Serialize)]
pub struct StatisticsSummarySummary {
    pub count: usize,
    pub missing_count: usize,
    pub invalid_count: usize,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub mean: Option<f64>,
    pub median: Option<f64>,
    pub first_quartile: Option<f64>,
    pub third_quartile: Option<f64>,
    pub variance_population: Option<f64>,
    pub variance_sample: Option<f64>,
    pub standard_deviation_population: Option<f64>,
    pub standard_deviation_sample: Option<f64>,
    pub percentile_count: usize,
    pub mode_count: usize,
    pub frequency_count: usize,
    pub outlier_count: usize,
}

impl From<&StatisticsSummary> for StatisticsSummarySummary {
    fn from(summary: &StatisticsSummary) -> Self {
        Self {
            count: summary.count,
            missing_count: summary.missing_count,
            invalid_count: summary.invalid_count,
            minimum: summary.minimum,
            maximum: summary.maximum,
            mean: summary.mean,
            median: summary.median,
            first_quartile: summary.first_quartile,
            third_quartile: summary.third_quartile,
            variance_population: summary.variance_population,
            variance_sample: summary.variance_sample,
            standard_deviation_population: summary.standard_deviation_population,
            standard_deviation_sample: summary.standard_deviation_sample,
            percentile_count: summary.percentiles.len(),
            mode_count: summary.modes.len(),
            frequency_count: summary.frequency.len(),
            outlier_count: summary.outliers.len(),
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum FormulaValueSummary {
    Scalar(FormulaValue),
    Rows { row_count: usize },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalculationData {
    pub result_id: String,
    pub calculation: CalculationSummary,
    pub output: OutputFileDto,
    pub preview: crate::engines::spreadsheet_calculator::PreviewPage,
    pub download_url: String,
    pub expires_at_unix: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct OutputFileDto {
    pub filename: String,
    pub size_bytes: u64,
    pub content_type: String,
}

impl From<&FileMetadata> for OutputFileDto {
    fn from(metadata: &FileMetadata) -> Self {
        Self {
            filename: metadata.file_name.clone(),
            size_bytes: metadata.size_bytes,
            content_type: metadata
                .content_type
                .clone()
                .unwrap_or_else(|| "application/octet-stream".to_owned()),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobData {
    pub result_id: String,
    pub result_ids: Vec<String>,
    pub task_id: String,
    pub status: &'static str,
    pub outputs: Vec<OutputFileDto>,
    pub download_urls: Vec<String>,
    pub expires_at_unix: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultData {
    pub result_id: String,
    pub status: &'static str,
    pub input_files: Vec<OutputFileDto>,
    pub output: OutputFileDto,
    pub error: Option<String>,
    pub created_at_unix: u64,
    pub expires_at_unix: u64,
    pub download_url: String,
}

impl From<&ResultArtifact> for ResultData {
    fn from(artifact: &ResultArtifact) -> Self {
        Self {
            result_id: artifact.id.clone(),
            status: artifact.status,
            input_files: artifact
                .input_files
                .iter()
                .map(OutputFileDto::from)
                .collect(),
            output: OutputFileDto {
                filename: artifact.file_name.clone(),
                size_bytes: artifact.size_bytes,
                content_type: artifact.content_type.clone(),
            },
            error: artifact.error.clone(),
            created_at_unix: artifact.created_at_unix,
            expires_at_unix: artifact.expires_at_unix,
            download_url: format!("/api/results/{}/download", artifact.id),
        }
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InspectQuery {
    pub sheet: Option<String>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
    pub has_headers: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PdfPageRenderQuery {
    pub width: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPageSummaryDto {
    pub page_number: usize,
    pub width_pt: f32,
    pub height_pt: f32,
    pub thumbnail_url: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEntryDto {
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub compressed_bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextLineDto {
    pub line_number: usize,
    pub text: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PptxSlideSummaryDto {
    pub slide_number: usize,
    pub title: String,
    pub snippet: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInspectionDto {
    pub file_id: String,
    pub file_name: String,
    pub extension: String,
    pub size_bytes: u64,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_count: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<PdfPageSummaryDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worksheets: Option<Vec<WorksheetMetadata>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_sheet: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<serde_json::Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_rows: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_columns: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_count: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<ArchiveEntryDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_count: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<TextLineDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paragraph_count: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub paragraphs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slide_count: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub slides: Vec<PptxSlideSummaryDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStepRequest {
    pub task_id: String,
    #[serde(default)]
    pub properties: serde_json::Value,
    #[serde(default)]
    pub output: Option<TaskOutputOptions>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowExecuteRequest {
    #[serde(default, alias = "input_file_ids")]
    pub input_file_ids: Vec<String>,
    #[serde(default)]
    pub input_file_id: Option<String>,
    pub steps: Vec<WorkflowStepRequest>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItemRequest {
    pub file_id: String,
    #[serde(default)]
    pub properties: Option<serde_json::Value>,
    #[serde(default)]
    pub output: Option<TaskOutputOptions>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchProcessRequest {
    pub items: Vec<BatchItemRequest>,
    #[serde(default)]
    pub shared_properties: serde_json::Value,
    #[serde(default)]
    pub shared_output: Option<TaskOutputOptions>,
    #[serde(default)]
    pub bundle_zip: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItemResultDto {
    pub file_id: String,
    pub file_name: String,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<OutputFileDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchProcessResponse {
    pub task_id: String,
    pub total_count: usize,
    pub succeeded_count: usize,
    pub failed_count: usize,
    pub results: Vec<BatchItemResultDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundle_result_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundle_download_url: Option<String>,
}
