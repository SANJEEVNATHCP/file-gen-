use std::sync::Arc;

use serde_json::{json, Value};
use tokio::sync::Semaphore;

use crate::{
    error::AppError,
    processing::{ProcessInput, ProcessOutput, ProcessingContext},
    processor::{param, InputFileSpec, Processor, ProcessorFuture, ProcessorMetadata},
    registry::TaskRegistry,
};

use super::tabular::{
    canonical_workspace, invalid_parameter, output_path, processing_error, processing_file,
    read_csv, validate_inputs, write_csv, Table,
};

const CSV_TASKS: [CsvTask; 7] = [
    CsvTask::Cleaner,
    CsvTask::RemoveDuplicateRows,
    CsvTask::SplitColumn,
    CsvTask::MergeColumns,
    CsvTask::ConvertDelimiter,
    CsvTask::Sort,
    CsvTask::ToExcel,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CsvTask {
    Cleaner,
    RemoveDuplicateRows,
    SplitColumn,
    MergeColumns,
    ConvertDelimiter,
    Sort,
    ToExcel,
}

impl CsvTask {
    fn id(self) -> &'static str {
        match self {
            Self::Cleaner => "csv.cleaner",
            Self::RemoveDuplicateRows => "csv.remove_duplicate_rows",
            Self::SplitColumn => "csv.split_column",
            Self::MergeColumns => "csv.merge_columns",
            Self::ConvertDelimiter => "csv.convert_delimiter",
            Self::Sort => "csv.sort",
            Self::ToExcel => "csv.to_excel",
        }
    }
}

pub fn task_ids() -> [&'static str; 7] {
    CSV_TASKS.map(CsvTask::id)
}

pub fn register_processors(
    registry: &mut TaskRegistry,
    max_file_size_bytes: u64,
) -> Result<(), AppError> {
    if max_file_size_bytes == 0 {
        return Err(AppError::Configuration {
            detail: "file size limit must be greater than zero".to_owned(),
        });
    }
    let concurrency = Arc::new(Semaphore::new(2));
    for task in CSV_TASKS {
        registry.register(Arc::new(CsvProcessor {
            task,
            concurrency: Arc::clone(&concurrency),
            max_file_size_bytes,
        }))?;
    }
    Ok(())
}

struct CsvProcessor {
    task: CsvTask,
    concurrency: Arc<Semaphore>,
    max_file_size_bytes: u64,
}

impl Processor for CsvProcessor {
    fn task_type(&self) -> &'static str {
        self.task.id()
    }

    fn supported_input_formats(&self) -> &'static [&'static str] {
        &["csv"]
    }

    fn supported_output_formats(&self) -> &'static [&'static str] {
        match self.task {
            CsvTask::ToExcel => &["xlsx"],
            _ => &["csv"],
        }
    }

    fn metadata(&self) -> ProcessorMetadata {
        let (display_name, description, parameters, default_configuration, output_description) =
            match self.task {
                CsvTask::Cleaner => (
                    "Clean CSV",
                    "Trim whitespace, collapse spaces, normalize text case, and remove blank rows/columns.",
                    vec![
                        param(
                            "delimiter",
                            "string",
                            false,
                            "CSV delimiter",
                            Some(json!(",")),
                            &[",", ";", "\\t", "|"],
                        ),
                        param(
                            "trim_whitespace",
                            "boolean",
                            false,
                            "Trim leading and trailing spaces from cells",
                            Some(json!(true)),
                            &[],
                        ),
                        param(
                            "collapse_spaces",
                            "boolean",
                            false,
                            "Collapse repeated internal spaces into one space",
                            Some(json!(false)),
                            &[],
                        ),
                        param(
                            "remove_blank_rows",
                            "boolean",
                            false,
                            "Remove blank records",
                            Some(json!(true)),
                            &[],
                        ),
                        param(
                            "remove_blank_columns",
                            "boolean",
                            false,
                            "Remove completely empty columns",
                            Some(json!(false)),
                            &[],
                        ),
                        param(
                            "text_case",
                            "string",
                            false,
                            "Optional text case normalization (headers preserved)",
                            Some(json!("none")),
                            &["none", "upper", "lower", "title"],
                        ),
                        param(
                            "has_headers",
                            "boolean",
                            false,
                            "Treat first row as headers",
                            Some(json!(true)),
                            &[],
                        ),
                    ],
                    json!({
                        "delimiter": ",",
                        "trim_whitespace": true,
                        "collapse_spaces": false,
                        "remove_blank_rows": true,
                        "remove_blank_columns": false,
                        "text_case": "none",
                        "has_headers": true
                    }),
                    "Cleaned CSV file.",
                ),
                CsvTask::RemoveDuplicateRows => (
                    "Remove Duplicate Rows",
                    "Remove duplicate rows from a CSV file using all or specific comparison columns.",
                    vec![
                        param(
                            "delimiter",
                            "string",
                            false,
                            "CSV delimiter",
                            Some(json!(",")),
                            &[",", ";", "\\t", "|"],
                        ),
                        param(
                            "matching_mode",
                            "string",
                            false,
                            "Compare all columns or selected columns",
                            Some(json!("all_columns")),
                            &["all_columns", "selected_columns"],
                        ),
                        param(
                            "match_columns",
                            "array<string>",
                            false,
                            "Optional columns to compare (used when matching_mode is selected_columns)",
                            None,
                            &[],
                        )
                        .with_disabled_when("matching_mode", json!("all_columns"))
                        .with_disabled_reason("Select 'Match specific columns' to choose comparison columns."),
                        param(
                            "keep",
                            "string",
                            false,
                            "Which duplicate row to keep",
                            Some(json!("first")),
                            &["first", "last"],
                        ),
                        param(
                            "case_sensitive",
                            "boolean",
                            false,
                            "Compare text case-sensitively",
                            Some(json!(true)),
                            &[],
                        ),
                        param(
                            "trim_before_compare",
                            "boolean",
                            false,
                            "Trim leading/trailing spaces before comparing",
                            Some(json!(false)),
                            &[],
                        ),
                        param(
                            "has_headers",
                            "boolean",
                            false,
                            "Preserve first row as header",
                            Some(json!(true)),
                            &[],
                        ),
                    ],
                    json!({
                        "delimiter": ",",
                        "matching_mode": "all_columns",
                        "keep": "first",
                        "case_sensitive": true,
                        "trim_before_compare": false,
                        "has_headers": true
                    }),
                    "Deduplicated CSV file.",
                ),
                CsvTask::SplitColumn => (
                    "Split Column",
                    "Split a CSV column into multiple columns using a separator.",
                    vec![
                        param(
                            "column",
                            "string|integer",
                            true,
                            "Header name or 1-based column index",
                            None,
                            &[],
                        ),
                        param(
                            "separator",
                            "string",
                            true,
                            "Delimiter string to split on",
                            None,
                            &[],
                        ),
                        param(
                            "delimiter",
                            "string",
                            false,
                            "CSV delimiter",
                            Some(json!(",")),
                            &[",", ";", "\\t", "|"],
                        ),
                        param(
                            "has_headers",
                            "boolean",
                            false,
                            "Treat first row as headers",
                            Some(json!(true)),
                            &[],
                        ),
                    ],
                    json!({ "delimiter": ",", "has_headers": true }),
                    "CSV file with split columns.",
                ),
                CsvTask::MergeColumns => (
                    "Merge Columns",
                    "Merge two or more CSV columns into a single column.",
                    vec![
                        param(
                            "columns",
                            "array<string|integer>",
                            true,
                            "Columns to merge in order",
                            None,
                            &[],
                        ),
                        param(
                            "separator",
                            "string",
                            false,
                            "Separator between merged values",
                            Some(json!(" ")),
                            &[],
                        ),
                        param(
                            "delimiter",
                            "string",
                            false,
                            "CSV delimiter",
                            Some(json!(",")),
                            &[",", ";", "\\t", "|"],
                        ),
                        param(
                            "has_headers",
                            "boolean",
                            false,
                            "Treat first row as headers",
                            Some(json!(true)),
                            &[],
                        ),
                    ],
                    json!({ "separator": " ", "delimiter": ",", "has_headers": true }),
                    "CSV file with merged column.",
                ),
                CsvTask::ConvertDelimiter => (
                    "Convert Delimiter",
                    "Convert a CSV file from one delimiter to another.",
                    vec![
                        param(
                            "from_delimiter",
                            "string",
                            true,
                            "Input CSV delimiter",
                            None,
                            &[",", ";", "\\t", "|"],
                        ),
                        param(
                            "to_delimiter",
                            "string",
                            true,
                            "Output CSV delimiter",
                            None,
                            &[",", ";", "\\t", "|"],
                        ),
                        param(
                            "has_headers",
                            "boolean",
                            false,
                            "Treat first row as headers",
                            Some(json!(true)),
                            &[],
                        ),
                    ],
                    json!({ "has_headers": true }),
                    "CSV file using the target delimiter.",
                ),
                CsvTask::Sort => (
                    "Sort CSV",
                    "Sort CSV rows by a selected column in ascending or descending order.",
                    vec![
                        param(
                            "column",
                            "string|integer",
                            true,
                            "Header name or 1-based column index",
                            None,
                            &[],
                        ),
                        param(
                            "order",
                            "string",
                            false,
                            "Sort order",
                            Some(json!("asc")),
                            &["asc", "desc"],
                        ),
                        param(
                            "delimiter",
                            "string",
                            false,
                            "CSV delimiter",
                            Some(json!(",")),
                            &[",", ";", "\\t", "|"],
                        ),
                        param(
                            "has_headers",
                            "boolean",
                            false,
                            "Treat first row as headers",
                            Some(json!(true)),
                            &[],
                        ),
                    ],
                    json!({ "order": "asc", "delimiter": ",", "has_headers": true }),
                    "Sorted CSV file.",
                ),
                CsvTask::ToExcel => (
                    "CSV to Excel",
                    "Convert a CSV file into a readable XLSX workbook.",
                    vec![
                        param(
                            "delimiter",
                            "string",
                            false,
                            "Input CSV delimiter",
                            Some(json!(",")),
                            &[",", ";", "\\t", "|"],
                        ),
                        param(
                            "has_headers",
                            "boolean",
                            false,
                            "Treat first row as headers",
                            Some(json!(true)),
                            &[],
                        ),
                    ],
                    json!({ "delimiter": ",", "has_headers": true }),
                    "XLSX workbook containing the CSV data on Sheet1.",
                ),
            };
        ProcessorMetadata {
            task_id: self.task.id(),
            display_name,
            category: "csv",
            description,
            supported_input_formats: self.supported_input_formats(),
            input_files: InputFileSpec {
                min_files: 1,
                max_files: 1,
                optional_files: 0,
            },
            parameters,
            default_configuration,
            supported_output_formats: self.supported_output_formats(),
            output_description,
            supports_multiple_inputs: false,
            preview_capable: true,
            workflow_compatible: true,
        }
    }

    fn process<'a>(
        &'a self,
        context: &'a ProcessingContext,
        input: ProcessInput,
    ) -> ProcessorFuture<'a> {
        Box::pin(async move {
            let permit = Arc::clone(&self.concurrency)
                .acquire_owned()
                .await
                .map_err(|error| processing_error(self.task.id(), error))?;
            let task = self.task;
            let max_file_size_bytes = self.max_file_size_bytes;
            let context = context.clone();
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                execute_task(task, max_file_size_bytes, &context, input)
            })
            .await
            .map_err(|error| processing_error(task.id(), error))?
        })
    }
}

fn execute_task(
    task: CsvTask,
    max_file_size_bytes: u64,
    context: &ProcessingContext,
    input: ProcessInput,
) -> Result<ProcessOutput, AppError> {
    let task_id = task.id();
    if input.files.len() != 1 {
        return Err(invalid_parameter(
            task_id,
            "files",
            "expected exactly one CSV file",
        ));
    }
    let workspace = canonical_workspace(&context.workspace_dir, task_id)?;
    let paths = validate_inputs(task_id, &workspace, &input, max_file_size_bytes)?;
    let path = &paths[0];
    if !path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"))
    {
        return Err(AppError::UnsupportedFileFormat {
            extension: path
                .extension()
                .and_then(|extension| extension.to_str())
                .unwrap_or_default()
                .to_owned(),
        });
    }

    let (input_delimiter, output_delimiter) = match task {
        CsvTask::ConvertDelimiter => (
            required_delimiter(task_id, &input.parameters, "from_delimiter")?,
            required_delimiter(task_id, &input.parameters, "to_delimiter")?,
        ),
        _ => {
            let delimiter = optional_delimiter(task_id, &input.parameters, "delimiter", b',')?;
            (delimiter, delimiter)
        }
    };
    let mut table = read_csv(task_id, path, input_delimiter)?;
    let has_header = optional_bool(task_id, &input.parameters, "has_headers", true)?;

    match task {
        CsvTask::Cleaner => {
            let trim_whitespace =
                optional_bool(task_id, &input.parameters, "trim_whitespace", true)?;
            let collapse_spaces =
                optional_bool(task_id, &input.parameters, "collapse_spaces", false)?;
            let remove_blank_rows =
                optional_bool(task_id, &input.parameters, "remove_blank_rows", true)?;
            let remove_blank_columns =
                optional_bool(task_id, &input.parameters, "remove_blank_columns", false)?;
            let text_case = optional_string(task_id, &input.parameters, "text_case", "none")?;
            if !matches!(text_case.as_str(), "none" | "upper" | "lower" | "title") {
                return Err(invalid_parameter(
                    task_id,
                    "text_case",
                    "must be none, upper, lower, or title",
                ));
            }
            table.clean_with_options(
                trim_whitespace,
                collapse_spaces,
                remove_blank_rows,
                remove_blank_columns,
                &text_case,
                has_header,
            );
        }
        CsvTask::RemoveDuplicateRows => {
            let keep = optional_string(task_id, &input.parameters, "keep", "first")?;
            if !matches!(keep.as_str(), "first" | "last") {
                return Err(invalid_parameter(task_id, "keep", "must be first or last"));
            }
            let case_sensitive = optional_bool(task_id, &input.parameters, "case_sensitive", true)?;
            let trim_before_compare =
                optional_bool(task_id, &input.parameters, "trim_before_compare", false)?;
            let matching_mode =
                optional_string(task_id, &input.parameters, "matching_mode", "auto")?;
            let match_cols = if matching_mode == "all_columns" {
                None
            } else {
                optional_match_columns(task_id, &input.parameters, &table, has_header)?
            };
            table.remove_duplicates_with_options(
                has_header,
                match_cols.as_deref(),
                keep == "last",
                case_sensitive,
                trim_before_compare,
            );
        }
        CsvTask::SplitColumn => {
            let column = required_column(task_id, &input.parameters, "column", &table, has_header)?;
            let separator = required_string(task_id, &input.parameters, "separator")?;
            table.split_column(column, &separator, has_header, task_id)?;
        }
        CsvTask::MergeColumns => {
            let columns = required_columns(task_id, &input.parameters, &table, has_header)?;
            let separator = optional_string(task_id, &input.parameters, "separator", " ")?;
            table.merge_columns(&columns, &separator, has_header, task_id)?;
        }
        CsvTask::ConvertDelimiter => {}
        CsvTask::Sort => {
            let column = required_column(task_id, &input.parameters, "column", &table, has_header)?;
            let descending =
                match optional_string(task_id, &input.parameters, "order", "asc")?.as_str() {
                    "asc" => false,
                    "desc" => true,
                    _ => return Err(invalid_parameter(task_id, "order", "must be asc or desc")),
                };
            table.sort_by_column(column, descending, has_header, task_id)?;
        }
        CsvTask::ToExcel => {}
    }

    let suffix = match task {
        CsvTask::Cleaner => "cleaned.csv",
        CsvTask::RemoveDuplicateRows => "deduplicated.csv",
        CsvTask::SplitColumn => "split-column.csv",
        CsvTask::MergeColumns => "merged-columns.csv",
        CsvTask::ConvertDelimiter => "converted-delimiter.csv",
        CsvTask::Sort => "sorted.csv",
        CsvTask::ToExcel => "converted.xlsx",
    };
    let output_path = output_path(&workspace, context, suffix);
    if task == CsvTask::ToExcel {
        super::spreadsheet::write_xlsx(task_id, &output_path, &[("Sheet1".to_owned(), table)])?;
        Ok(ProcessOutput {
            files: vec![processing_file(
                task_id,
                output_path,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            )?],
        })
    } else {
        write_csv(task_id, &output_path, &table, output_delimiter)?;
        Ok(ProcessOutput {
            files: vec![processing_file(
                task_id,
                output_path,
                "text/csv; charset=utf-8",
            )?],
        })
    }
}

fn required_delimiter(task_id: &str, parameters: &Value, name: &str) -> Result<u8, AppError> {
    let value = required_string(task_id, parameters, name)?;
    parse_delimiter(task_id, name, &value)
}

fn optional_delimiter(
    task_id: &str,
    parameters: &Value,
    name: &str,
    default: u8,
) -> Result<u8, AppError> {
    match parameters.get(name) {
        Some(value) => {
            let value = value
                .as_str()
                .ok_or_else(|| invalid_parameter(task_id, name, "must be one ASCII character"))?;
            parse_delimiter(task_id, name, value)
        }
        None => Ok(default),
    }
}

fn parse_delimiter(task_id: &str, name: &str, value: &str) -> Result<u8, AppError> {
    let bytes = value.as_bytes();
    if bytes.len() != 1 || matches!(bytes[0], b'"' | b'\r' | b'\n') {
        return Err(invalid_parameter(
            task_id,
            name,
            "must be one ASCII character other than a quote or newline",
        ));
    }
    Ok(bytes[0])
}

fn required_string(task_id: &str, parameters: &Value, name: &str) -> Result<String, AppError> {
    parameters
        .get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| invalid_parameter(task_id, name, "must be a non-empty string"))
}

fn optional_string(
    task_id: &str,
    parameters: &Value,
    name: &str,
    default: &str,
) -> Result<String, AppError> {
    match parameters.get(name) {
        Some(value) => value
            .as_str()
            .map(ToOwned::to_owned)
            .ok_or_else(|| invalid_parameter(task_id, name, "must be a string")),
        None => Ok(default.to_owned()),
    }
}

fn optional_bool(
    task_id: &str,
    parameters: &Value,
    name: &str,
    default: bool,
) -> Result<bool, AppError> {
    match parameters.get(name) {
        Some(value) => value
            .as_bool()
            .ok_or_else(|| invalid_parameter(task_id, name, "must be a boolean")),
        None => Ok(default),
    }
}

fn required_column(
    task_id: &str,
    parameters: &Value,
    name: &str,
    table: &Table,
    has_header: bool,
) -> Result<usize, AppError> {
    let value = parameters
        .get(name)
        .ok_or_else(|| invalid_parameter(task_id, name, "must be a one-based index or header"))?;
    resolve_column(task_id, name, value, table, has_header)
}

fn required_columns(
    task_id: &str,
    parameters: &Value,
    table: &Table,
    has_header: bool,
) -> Result<Vec<usize>, AppError> {
    let values = parameters
        .get("columns")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid_parameter(task_id, "columns", "must be an array"))?;
    if values.len() < 2 {
        return Err(invalid_parameter(
            task_id,
            "columns",
            "select at least two columns",
        ));
    }
    values
        .iter()
        .map(|value| resolve_column(task_id, "columns", value, table, has_header))
        .collect()
}

fn optional_match_columns(
    task_id: &str,
    parameters: &Value,
    table: &Table,
    has_header: bool,
) -> Result<Option<Vec<usize>>, AppError> {
    let Some(raw) = parameters.get("match_columns") else {
        return Ok(None);
    };
    let arr = raw
        .as_array()
        .ok_or_else(|| invalid_parameter(task_id, "match_columns", "must be an array"))?;
    if arr.is_empty() {
        return Ok(None);
    }
    let resolved = arr
        .iter()
        .map(|value| resolve_column(task_id, "match_columns", value, table, has_header))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(resolved))
}

fn resolve_column(
    task_id: &str,
    parameter: &str,
    value: &Value,
    table: &Table,
    has_header: bool,
) -> Result<usize, AppError> {
    if let Some(number) = value.as_u64() {
        return number
            .checked_sub(1)
            .and_then(|index| usize::try_from(index).ok())
            .filter(|index| *index < table.width())
            .ok_or_else(|| invalid_parameter(task_id, parameter, "column index is out of range"));
    }
    let name = value.as_str().ok_or_else(|| {
        invalid_parameter(task_id, parameter, "must be a one-based index or header")
    })?;
    if !has_header || table.rows.is_empty() {
        return Err(invalid_parameter(
            task_id,
            parameter,
            "column names require a header row",
        ));
    }
    let matches = table.rows[0]
        .iter()
        .enumerate()
        .filter(|(_, header)| header.as_text() == name)
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    match matches.as_slice() {
        [index] => Ok(*index),
        [] => Err(invalid_parameter(
            task_id,
            parameter,
            "header was not found",
        )),
        _ => Err(invalid_parameter(
            task_id,
            parameter,
            "header is ambiguous; use its one-based column index",
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    use calamine::{open_workbook_auto, Reader};
    use serde_json::json;

    use super::{execute_task, task_ids, CsvTask};
    use crate::{
        error::AppError,
        processing::{
            FileMetadata, ProcessInput, ProcessOutput, ProcessingContext, ProcessingFile,
        },
        registry::TaskRegistry,
    };

    struct TestWorkspace(PathBuf);

    impl TestWorkspace {
        fn new() -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "filework-csv-test-{}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("workspace should be created");
            Self(path)
        }

        fn csv(&self, name: &str, contents: &str) -> ProcessingFile {
            let path = self.0.join(name);
            fs::write(&path, contents).expect("CSV fixture should be written");
            processing_file(&path)
        }

        fn context(&self, task_id: &str) -> ProcessingContext {
            ProcessingContext {
                task_id: task_id.to_owned(),
                correlation_id: "csv-test".to_owned(),
                workspace_dir: self.0.clone(),
            }
        }
    }

    impl Drop for TestWorkspace {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn processing_file(path: &Path) -> ProcessingFile {
        let metadata = fs::metadata(path).expect("fixture should exist");
        ProcessingFile {
            path: path.to_owned(),
            metadata: FileMetadata {
                file_name: path
                    .file_name()
                    .expect("fixture has a filename")
                    .to_string_lossy()
                    .into_owned(),
                content_type: Some("text/csv".to_owned()),
                size_bytes: metadata.len(),
            },
        }
    }

    fn run(
        task: CsvTask,
        workspace: &TestWorkspace,
        file: ProcessingFile,
        parameters: serde_json::Value,
    ) -> Result<ProcessOutput, AppError> {
        execute_task(
            task,
            crate::config::DEFAULT_MAX_FILE_SIZE_BYTES,
            &workspace.context(task.id()),
            ProcessInput {
                files: vec![file],
                parameters,
            },
        )
    }

    #[test]
    fn registers_seven_csv_tasks() {
        let mut registry = TaskRegistry::new();
        super::register_processors(&mut registry, crate::config::DEFAULT_MAX_FILE_SIZE_BYTES)
            .expect("CSV tasks should register");

        assert_eq!(registry.len(), 7);
        assert_eq!(task_ids().len(), 7);
        assert_eq!(
            registry
                .get("csv.to_excel")
                .expect("CSV conversion should register")
                .task_type(),
            "csv.to_excel"
        );
    }

    #[test]
    fn trims_csv_cells_and_removes_blank_records() {
        let workspace = TestWorkspace::new();
        let file = workspace.csv("input.csv", "name,value\n Alice , 1 \n,\n");
        let output =
            run(CsvTask::Cleaner, &workspace, file, json!({})).expect("CSV cleaner should succeed");

        assert_eq!(
            fs::read_to_string(&output.files[0].path).unwrap(),
            "name,value\nAlice,1\n"
        );
    }

    #[test]
    fn removes_duplicate_rows_and_keeps_the_first_occurrence() {
        let workspace = TestWorkspace::new();
        let file = workspace.csv("input.csv", "id,name\n1,Ada\n1,Ada\n2,Lin\n");
        let output = run(CsvTask::RemoveDuplicateRows, &workspace, file, json!({}))
            .expect("duplicate removal should succeed");

        assert_eq!(
            fs::read_to_string(&output.files[0].path).unwrap(),
            "id,name\n1,Ada\n2,Lin\n"
        );
    }

    #[test]
    fn splits_a_csv_column_using_a_named_header() {
        let workspace = TestWorkspace::new();
        let file = workspace.csv("input.csv", "name,city\nAda Lovelace,London\n");
        let output = run(
            CsvTask::SplitColumn,
            &workspace,
            file,
            json!({"column": "name", "separator": " "}),
        )
        .expect("column split should succeed");

        assert_eq!(
            fs::read_to_string(&output.files[0].path).unwrap(),
            "name_1,name_2,city\nAda,Lovelace,London\n"
        );
    }

    #[test]
    fn merges_selected_csv_columns_in_requested_order() {
        let workspace = TestWorkspace::new();
        let file = workspace.csv("input.csv", "first,last,city\nAda,Lovelace,London\n");
        let output = run(
            CsvTask::MergeColumns,
            &workspace,
            file,
            json!({"columns": ["first", "last"], "separator": " "}),
        )
        .expect("column merge should succeed");

        assert_eq!(
            fs::read_to_string(&output.files[0].path).unwrap(),
            "first last,city\nAda Lovelace,London\n"
        );
    }

    #[test]
    fn converts_csv_delimiters_without_changing_fields() {
        let workspace = TestWorkspace::new();
        let file = workspace.csv("input.csv", "name;city\nAda;London\n");
        let output = run(
            CsvTask::ConvertDelimiter,
            &workspace,
            file,
            json!({"from_delimiter": ";", "to_delimiter": "\t"}),
        )
        .expect("delimiter conversion should succeed");

        assert_eq!(
            fs::read_to_string(&output.files[0].path).unwrap(),
            "name\tcity\nAda\tLondon\n"
        );
    }

    #[test]
    fn sorts_csv_rows_by_a_named_column() {
        let workspace = TestWorkspace::new();
        let file = workspace.csv("input.csv", "name,score\nAda,10\nLin,2\n");
        let output = run(CsvTask::Sort, &workspace, file, json!({"column": "score"}))
            .expect("CSV sorting should succeed");

        assert_eq!(
            fs::read_to_string(&output.files[0].path).unwrap(),
            "name,score\nLin,2\nAda,10\n"
        );
    }

    #[test]
    fn converts_csv_to_a_readable_xlsx_workbook() {
        let workspace = TestWorkspace::new();
        let file = workspace.csv("input.csv", "name,score\nAda,10\n");
        let output = run(CsvTask::ToExcel, &workspace, file, json!({}))
            .expect("CSV to XLSX conversion should succeed");
        let mut workbook =
            open_workbook_auto(&output.files[0].path).expect("output workbook should open");
        let sheet = workbook
            .worksheet_range("Sheet1")
            .expect("converted sheet should exist");

        assert_eq!(
            sheet.get_value((1, 0)).map(ToString::to_string).as_deref(),
            Some("Ada")
        );
    }

    #[test]
    fn rejects_a_missing_column_parameter() {
        let workspace = TestWorkspace::new();
        let file = workspace.csv("input.csv", "name,value\nAda,1\n");
        let error = run(CsvTask::Sort, &workspace, file, json!({}))
            .expect_err("missing sort column should fail");

        assert!(matches!(error, AppError::InvalidParameters { .. }));
    }
}
