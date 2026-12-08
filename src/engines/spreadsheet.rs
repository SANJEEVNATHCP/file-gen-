use std::{collections::HashSet, fs, path::Path, sync::Arc};

use calamine::{open_workbook_auto, Data, Reader};
use rust_xlsxwriter::{Workbook, Worksheet};
use serde_json::{json, Value};
use tokio::sync::Semaphore;

use crate::{
    error::AppError,
    processing::{ProcessInput, ProcessOutput, ProcessingContext},
    processor::{param, InputFileSpec, Processor, ProcessorFuture, ProcessorMetadata},
    registry::TaskRegistry,
};

use super::tabular::{
    canonical_workspace, ensure_output_path, invalid_parameter, output_path, processing_error,
    processing_file, validate_inputs, write_csv, CellValue, Table, MAX_TABLE_CELLS,
    MAX_TABLE_COLUMNS, MAX_TABLE_ROWS,
};

const MAX_SHEETS: usize = 100;
const MAX_XLSX_OUTPUT_BYTES: u64 = 100 * 1024 * 1024;
const XLSX_CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const CSV_CONTENT_TYPE: &str = "text/csv; charset=utf-8";
const SPREADSHEET_TASKS: [SpreadsheetTask; 10] = [
    SpreadsheetTask::Cleaner,
    SpreadsheetTask::RemoveDuplicateRows,
    SpreadsheetTask::SplitColumn,
    SpreadsheetTask::MergeColumns,
    SpreadsheetTask::Sort,
    SpreadsheetTask::RemoveEmptyRowsColumns,
    SpreadsheetTask::MergeSheets,
    SpreadsheetTask::SplitSheets,
    SpreadsheetTask::ExtractSheet,
    SpreadsheetTask::ToCsv,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpreadsheetTask {
    Cleaner,
    RemoveDuplicateRows,
    SplitColumn,
    MergeColumns,
    Sort,
    RemoveEmptyRowsColumns,
    MergeSheets,
    SplitSheets,
    ExtractSheet,
    ToCsv,
}

impl SpreadsheetTask {
    fn id(self) -> &'static str {
        match self {
            Self::Cleaner => "spreadsheet.cleaner",
            Self::RemoveDuplicateRows => "spreadsheet.remove_duplicate_rows",
            Self::SplitColumn => "spreadsheet.split_column",
            Self::MergeColumns => "spreadsheet.merge_columns",
            Self::Sort => "spreadsheet.sort",
            Self::RemoveEmptyRowsColumns => "spreadsheet.remove_empty_rows_columns",
            Self::MergeSheets => "spreadsheet.merge_sheets",
            Self::SplitSheets => "spreadsheet.split_sheets",
            Self::ExtractSheet => "spreadsheet.extract_sheet",
            Self::ToCsv => "spreadsheet.to_csv",
        }
    }
}

pub fn task_ids() -> [&'static str; 10] {
    SPREADSHEET_TASKS.map(SpreadsheetTask::id)
}

pub fn register_processors(
    registry: &mut TaskRegistry,
    max_file_size_bytes: u64,
) -> Result<(), AppError> {
    register_processors_with_semaphore(registry, max_file_size_bytes, Arc::new(Semaphore::new(2)))
}

pub fn register_processors_with_semaphore(
    registry: &mut TaskRegistry,
    max_file_size_bytes: u64,
    concurrency: Arc<Semaphore>,
) -> Result<(), AppError> {
    if max_file_size_bytes == 0 {
        return Err(AppError::Configuration {
            detail: "file size limit must be greater than zero".to_owned(),
        });
    }
    for task in SPREADSHEET_TASKS {
        registry.register(Arc::new(SpreadsheetProcessor {
            task,
            concurrency: Arc::clone(&concurrency),
            max_file_size_bytes,
        }))?;
    }
    Ok(())
}

struct SpreadsheetProcessor {
    task: SpreadsheetTask,
    concurrency: Arc<Semaphore>,
    max_file_size_bytes: u64,
}

impl Processor for SpreadsheetProcessor {
    fn task_type(&self) -> &'static str {
        self.task.id()
    }

    fn supported_input_formats(&self) -> &'static [&'static str] {
        &["xls", "xlsx"]
    }

    fn supported_output_formats(&self) -> &'static [&'static str] {
        match self.task {
            SpreadsheetTask::ToCsv => &["csv"],
            _ => &["xlsx"],
        }
    }

    fn metadata(&self) -> ProcessorMetadata {
        let (display_name, description, parameters, default_configuration, output_description) = match self.task {
            SpreadsheetTask::Cleaner => (
                "Clean Spreadsheet",
                "Trim whitespace, collapse spaces, normalize text case, and remove blank rows/columns.",
                vec![
                    param("trim_whitespace", "boolean", false, "Trim leading and trailing spaces from cells", Some(json!(true)), &[]),
                    param("collapse_spaces", "boolean", false, "Collapse repeated internal spaces into one space", Some(json!(false)), &[]),
                    param("remove_blank_rows", "boolean", false, "Remove rows where all cells are empty", Some(json!(true)), &[]),
                    param("remove_blank_columns", "boolean", false, "Remove columns where all cells are empty", Some(json!(false)), &[]),
                    param("text_case", "string", false, "Optional text case normalization (headers preserved)", Some(json!("none")), &["none", "upper", "lower", "title"]),
                    param("has_headers", "boolean", false, "Treat first row as headers", Some(json!(true)), &[]),
                ],
                json!({
                    "trim_whitespace": true,
                    "collapse_spaces": false,
                    "remove_blank_rows": true,
                    "remove_blank_columns": false,
                    "text_case": "none",
                    "has_headers": true
                }),
                "Cleaned XLSX workbook.",
            ),
            SpreadsheetTask::RemoveDuplicateRows => (
                "Remove Duplicate Rows",
                "Remove duplicate rows from the selected worksheet using all or specific comparison columns.",
                vec![
                    param("sheet", "string", false, "Worksheet name (defaults to first sheet)", None, &[]),
                    param("matching_mode", "string", false, "Compare all columns or selected columns", Some(json!("all_columns")), &["all_columns", "selected_columns"]),
                    param("match_columns", "array<string>", false, "Optional columns to compare (used when matching_mode is selected_columns)", None, &[])
                        .with_disabled_when("matching_mode", json!("all_columns"))
                        .with_disabled_reason("Select 'Match specific columns' to choose comparison columns."),
                    param("keep", "string", false, "Which duplicate row to keep", Some(json!("first")), &["first", "last"]),
                    param("case_sensitive", "boolean", false, "Compare text case-sensitively", Some(json!(true)), &[]),
                    param("trim_before_compare", "boolean", false, "Trim leading/trailing spaces before comparing", Some(json!(false)), &[]),
                    param("has_headers", "boolean", false, "Preserve first row as header", Some(json!(true)), &[]),
                ],
                json!({
                    "matching_mode": "all_columns",
                    "keep": "first",
                    "case_sensitive": true,
                    "trim_before_compare": false,
                    "has_headers": true
                }),
                "XLSX workbook with duplicate rows removed.",
            ),
            SpreadsheetTask::SplitColumn => (
                "Split Column",
                "Split a column into multiple columns using a separator.",
                vec![
                    param("column", "string|integer", true, "Header name or 1-based column index", None, &[]),
                    param("separator", "string", true, "Delimiter string to split on", None, &[]),
                    param("sheet", "string", false, "Worksheet name (defaults to first sheet)", None, &[]),
                    param("has_headers", "boolean", false, "Treat first row as headers", Some(json!(true)), &[]),
                ],
                json!({ "has_headers": true }),
                "XLSX workbook with the split columns.",
            ),
            SpreadsheetTask::MergeColumns => (
                "Merge Columns",
                "Combine two or more columns into a single column.",
                vec![
                    param("columns", "array<string|integer>", true, "Columns to merge in order", None, &[]),
                    param("separator", "string", false, "Separator placed between merged values", Some(json!(" ")), &[]),
                    param("sheet", "string", false, "Worksheet name (defaults to first sheet)", None, &[]),
                    param("has_headers", "boolean", false, "Treat first row as headers", Some(json!(true)), &[]),
                ],
                json!({ "separator": " ", "has_headers": true }),
                "XLSX workbook with merged column.",
            ),
            SpreadsheetTask::Sort => (
                "Sort Spreadsheet",
                "Sort rows by a selected column in ascending or descending order.",
                vec![
                    param("column", "string|integer", true, "Header name or 1-based column index", None, &[]),
                    param("order", "string", false, "Sort order", Some(json!("asc")), &["asc", "desc"]),
                    param("sheet", "string", false, "Worksheet name (defaults to first sheet)", None, &[]),
                    param("has_headers", "boolean", false, "Treat first row as headers", Some(json!(true)), &[]),
                ],
                json!({ "order": "asc", "has_headers": true }),
                "Sorted XLSX workbook.",
            ),
            SpreadsheetTask::RemoveEmptyRowsColumns => (
                "Remove Empty Rows and Columns",
                "Strip completely empty rows and columns from the selected worksheet.",
                vec![
                    param("sheet", "string", false, "Worksheet name (defaults to first sheet)", None, &[]),
                    param("has_headers", "boolean", false, "Treat first row as headers", Some(json!(true)), &[]),
                ],
                json!({ "has_headers": true }),
                "XLSX workbook without empty rows or columns.",
            ),
            SpreadsheetTask::MergeSheets => (
                "Merge Sheets",
                "Consolidate all worksheets in a workbook into a single Merged worksheet.",
                vec![param("has_headers", "boolean", false, "Avoid repeating header rows from later sheets", Some(json!(true)), &[])],
                json!({ "has_headers": true }),
                "XLSX workbook containing a single Merged worksheet.",
            ),
            SpreadsheetTask::SplitSheets => (
                "Split Sheets",
                "Export each worksheet tab into its own standalone XLSX workbook.",
                vec![],
                json!({}),
                "One XLSX workbook per worksheet.",
            ),
            SpreadsheetTask::ExtractSheet => (
                "Extract Sheet",
                "Extract a single named worksheet into a standalone XLSX workbook.",
                vec![param("sheet", "string", true, "Worksheet name to extract", None, &[])],
                json!({}),
                "XLSX workbook containing only the selected worksheet.",
            ),
            SpreadsheetTask::ToCsv => (
                "Excel to CSV",
                "Export a worksheet to a delimited CSV file.",
                vec![
                    param("sheet", "string", false, "Worksheet name (defaults to first sheet)", None, &[]),
                    param("delimiter", "string", false, "Output CSV delimiter", Some(json!(",")), &[",", ";", "\\t", "|"]),
                ],
                json!({ "delimiter": "," }),
                "CSV file exported from the selected worksheet.",
            ),
        };
        ProcessorMetadata {
            task_id: self.task.id(),
            display_name,
            category: "spreadsheet",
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

pub(crate) type WorkbookData = Vec<(String, Table)>;

fn execute_task(
    task: SpreadsheetTask,
    max_file_size_bytes: u64,
    context: &ProcessingContext,
    input: ProcessInput,
) -> Result<ProcessOutput, AppError> {
    let task_id = task.id();
    if input.files.len() != 1 {
        return Err(invalid_parameter(
            task_id,
            "files",
            "expected exactly one Excel workbook",
        ));
    }
    let workspace = canonical_workspace(&context.workspace_dir, task_id)?;
    let paths = validate_inputs(task_id, &workspace, &input, max_file_size_bytes)?;
    let path = &paths[0];
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if !extension.eq_ignore_ascii_case("xls") && !extension.eq_ignore_ascii_case("xlsx") {
        return Err(AppError::UnsupportedFileFormat {
            extension: extension.to_owned(),
        });
    }

    let mut sheets = read_workbook(task_id, path)?;
    let has_header = optional_bool(task_id, &input.parameters, "has_headers", true)?;

    match task {
        SpreadsheetTask::Cleaner => {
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
            for (_, table) in &mut sheets {
                table.clean_with_options(
                    trim_whitespace,
                    collapse_spaces,
                    remove_blank_rows,
                    remove_blank_columns,
                    &text_case,
                    has_header,
                );
            }
        }
        SpreadsheetTask::RemoveDuplicateRows => {
            let sheet_index = selected_sheet_index(task_id, &input.parameters, &sheets, false)?;
            let keep = optional_string(task_id, &input.parameters, "keep", "first")?;
            if !matches!(keep.as_str(), "first" | "last") {
                return Err(invalid_parameter(task_id, "keep", "must be first or last"));
            }
            let case_sensitive = optional_bool(task_id, &input.parameters, "case_sensitive", true)?;
            let trim_before_compare =
                optional_bool(task_id, &input.parameters, "trim_before_compare", false)?;
            let matching_mode =
                optional_string(task_id, &input.parameters, "matching_mode", "auto")?;
            let table = &mut sheets[sheet_index].1;
            let match_cols = if matching_mode == "all_columns" {
                None
            } else {
                optional_match_columns(task_id, &input.parameters, table, has_header)?
            };
            table.remove_duplicates_with_options(
                has_header,
                match_cols.as_deref(),
                keep == "last",
                case_sensitive,
                trim_before_compare,
            );
        }
        SpreadsheetTask::SplitColumn => {
            let sheet_index = selected_sheet_index(task_id, &input.parameters, &sheets, false)?;
            let table = &mut sheets[sheet_index].1;
            let column = required_column(task_id, &input.parameters, table, has_header)?;
            let separator = required_string(task_id, &input.parameters, "separator")?;
            table.split_column(column, &separator, has_header, task_id)?;
        }
        SpreadsheetTask::MergeColumns => {
            let sheet_index = selected_sheet_index(task_id, &input.parameters, &sheets, false)?;
            let table = &mut sheets[sheet_index].1;
            let columns = required_columns(task_id, &input.parameters, table, has_header)?;
            let separator = optional_string(task_id, &input.parameters, "separator", " ")?;
            table.merge_columns(&columns, &separator, has_header, task_id)?;
        }
        SpreadsheetTask::Sort => {
            let sheet_index = selected_sheet_index(task_id, &input.parameters, &sheets, false)?;
            let table = &mut sheets[sheet_index].1;
            let column = required_column(task_id, &input.parameters, table, has_header)?;
            let descending =
                match optional_string(task_id, &input.parameters, "order", "asc")?.as_str() {
                    "asc" => false,
                    "desc" => true,
                    _ => return Err(invalid_parameter(task_id, "order", "must be asc or desc")),
                };
            table.sort_by_column(column, descending, has_header, task_id)?;
        }
        SpreadsheetTask::RemoveEmptyRowsColumns => {
            let sheet_index = selected_sheet_index(task_id, &input.parameters, &sheets, false)?;
            sheets[sheet_index].1.remove_empty_rows_and_columns();
        }
        SpreadsheetTask::MergeSheets => {
            let merged = merge_sheets(task_id, sheets, has_header)?;
            sheets = vec![("Merged".to_owned(), merged)];
        }
        SpreadsheetTask::SplitSheets => {
            let mut output_files = Vec::with_capacity(sheets.len());
            for (index, (name, table)) in sheets.into_iter().enumerate() {
                let output_path =
                    output_path(&workspace, context, &format!("sheet-{:03}.xlsx", index + 1));
                let safe_name = normalize_sheet_name(&name, index + 1, &mut HashSet::new());
                write_xlsx(task_id, &output_path, &[(safe_name, table)])?;
                output_files.push(processing_file(task_id, output_path, XLSX_CONTENT_TYPE)?);
            }
            return Ok(ProcessOutput {
                files: output_files,
            });
        }
        SpreadsheetTask::ExtractSheet => {
            let sheet_index = selected_sheet_index(task_id, &input.parameters, &sheets, true)?;
            sheets = vec![sheets.swap_remove(sheet_index)];
        }
        SpreadsheetTask::ToCsv => {
            let sheet_index = selected_sheet_index(task_id, &input.parameters, &sheets, false)?;
            let delimiter = optional_delimiter(task_id, &input.parameters, "delimiter", b',')?;
            let path = output_path(&workspace, context, "converted.csv");
            write_csv(task_id, &path, &sheets[sheet_index].1, delimiter)?;
            return Ok(ProcessOutput {
                files: vec![processing_file(task_id, path, CSV_CONTENT_TYPE)?],
            });
        }
    }

    let path = output_path(&workspace, context, "processed.xlsx");
    write_xlsx(task_id, &path, &sheets)?;
    Ok(ProcessOutput {
        files: vec![processing_file(task_id, path, XLSX_CONTENT_TYPE)?],
    })
}

pub(crate) fn read_workbook(task_id: &str, path: &Path) -> Result<WorkbookData, AppError> {
    let mut workbook =
        open_workbook_auto(path).map_err(|error| processing_error(task_id, error))?;
    let names = workbook.sheet_names().to_vec();
    if names.is_empty() || names.len() > MAX_SHEETS {
        return Err(invalid_parameter(
            task_id,
            "file",
            "workbook must contain between one and 100 worksheets",
        ));
    }

    let mut total_cells = 0usize;
    let mut sheets = Vec::with_capacity(names.len());
    for name in names {
        let range = workbook
            .worksheet_range(&name)
            .map_err(|error| processing_error(task_id, error))?;
        let (row_count, column_count) = range.get_size();
        if row_count > MAX_TABLE_ROWS
            || column_count > MAX_TABLE_COLUMNS
            || row_count
                .checked_mul(column_count)
                .is_none_or(|cells| cells > MAX_TABLE_CELLS)
        {
            return Err(invalid_parameter(
                task_id,
                "file",
                "worksheet dimensions exceed the processing limit",
            ));
        }
        let formulas = workbook
            .worksheet_formula(&name)
            .map_err(|error| processing_error(task_id, error))?;
        let formula_start = formulas.start().unwrap_or((0, 0));
        for (row, column, formula) in formulas.cells() {
            if formula.is_empty() {
                continue;
            }
            let position = (
                formula_start
                    .0
                    .checked_add(
                        u32::try_from(row).map_err(|error| processing_error(task_id, error))?,
                    )
                    .ok_or_else(|| {
                        invalid_parameter(task_id, "file", "worksheet row index is out of range")
                    })?,
                formula_start
                    .1
                    .checked_add(
                        u32::try_from(column).map_err(|error| processing_error(task_id, error))?,
                    )
                    .ok_or_else(|| {
                        invalid_parameter(task_id, "file", "worksheet column index is out of range")
                    })?,
            );
            if range
                .get_value(position)
                .is_none_or(|value| matches!(value, Data::Empty))
            {
                return Err(invalid_parameter(
                    task_id,
                    "file",
                    "workbook contains a formula without a cached value",
                ));
            }
        }
        let rows = range
            .rows()
            .map(|row| row.iter().map(convert_cell).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        let table = Table::new(task_id, rows)?;
        total_cells = total_cells
            .checked_add(table.rows.len().saturating_mul(table.width()))
            .filter(|cells| *cells <= MAX_TABLE_CELLS)
            .ok_or_else(|| {
                invalid_parameter(
                    task_id,
                    "file",
                    "workbook exceeds the cell processing limit",
                )
            })?;
        sheets.push((name, table));
    }
    Ok(sheets)
}

fn convert_cell(cell: &Data) -> CellValue {
    match cell {
        Data::Empty => CellValue::Empty,
        Data::String(value) => CellValue::from_text(value),
        Data::Int(value) => CellValue::Integer(*value),
        Data::Float(value) => CellValue::Number(*value),
        Data::Bool(value) => CellValue::Boolean(*value),
        Data::DateTime(value) => CellValue::Text(value.to_string()),
        Data::DateTimeIso(value) | Data::DurationIso(value) => CellValue::Text(value.clone()),
        Data::Error(error) => CellValue::Text(format!("#ERROR:{error:?}")),
    }
}

pub(crate) fn write_xlsx(
    task_id: &str,
    path: &Path,
    sheets: &[(String, Table)],
) -> Result<(), AppError> {
    ensure_output_path(task_id, path)?;
    if sheets.is_empty() || sheets.len() > MAX_SHEETS {
        return Err(invalid_parameter(
            task_id,
            "sheets",
            "output must contain between one and 100 worksheets",
        ));
    }
    let result = (|| {
        let mut workbook = Workbook::new();
        let mut names = HashSet::new();
        for (index, (name, table)) in sheets.iter().enumerate() {
            let worksheet = workbook.add_worksheet();
            let sheet_name = normalize_sheet_name(name, index + 1, &mut names);
            worksheet
                .set_name(&sheet_name)
                .map_err(|error| processing_error(task_id, error))?;
            write_table(task_id, worksheet, table)?;
        }
        workbook
            .save(path)
            .map_err(|error| processing_error(task_id, error))?;
        Ok(())
    })();

    if let Err(error) = result {
        let _ = fs::remove_file(path);
        return Err(error);
    }
    check_xlsx_size(task_id, path)
}

fn write_table(task_id: &str, worksheet: &mut Worksheet, table: &Table) -> Result<(), AppError> {
    if table.rows.len() > MAX_TABLE_ROWS || table.width() > MAX_TABLE_COLUMNS {
        return Err(invalid_parameter(
            task_id,
            "table",
            "output dimensions exceed the processing limit",
        ));
    }
    for (row_index, row) in table.rows.iter().enumerate() {
        let row_index =
            u32::try_from(row_index).map_err(|error| processing_error(task_id, error))?;
        for (column_index, value) in row.iter().enumerate() {
            let column_index =
                u16::try_from(column_index).map_err(|error| processing_error(task_id, error))?;
            let result = match value {
                CellValue::Empty => continue,
                CellValue::Text(value) => worksheet.write_string(row_index, column_index, value),
                CellValue::Integer(value) => {
                    worksheet.write_number(row_index, column_index, *value as f64)
                }
                CellValue::Number(value) if value.is_finite() => {
                    worksheet.write_number(row_index, column_index, *value)
                }
                CellValue::Number(_) => {
                    return Err(invalid_parameter(
                        task_id,
                        "file",
                        "workbook contains a non-finite numeric value",
                    ))
                }
                CellValue::Boolean(value) => {
                    worksheet.write_boolean(row_index, column_index, *value)
                }
            };
            result.map_err(|error| processing_error(task_id, error))?;
        }
    }
    Ok(())
}

fn check_xlsx_size(task_id: &str, path: &Path) -> Result<(), AppError> {
    let size_bytes = fs::metadata(path)
        .map_err(|error| processing_error(task_id, error))?
        .len();
    if size_bytes > MAX_XLSX_OUTPUT_BYTES {
        let _ = fs::remove_file(path);
        return Err(AppError::FileTooLarge {
            size_bytes,
            max_bytes: MAX_XLSX_OUTPUT_BYTES,
        });
    }
    Ok(())
}

fn normalize_sheet_name(name: &str, index: usize, used: &mut HashSet<String>) -> String {
    let mut cleaned = name
        .chars()
        .filter(|character| !matches!(character, '[' | ']' | ':' | '*' | '?' | '/' | '\\'))
        .take(31)
        .collect::<String>();
    if cleaned.trim().is_empty() {
        cleaned = format!("Sheet{index}");
    }
    let base = cleaned.clone();
    let mut suffix = 2usize;
    while !used.insert(cleaned.to_lowercase()) {
        let suffix_text = format!(" ({suffix})");
        let keep = 31usize.saturating_sub(suffix_text.len());
        cleaned = format!(
            "{}{suffix_text}",
            base.chars().take(keep).collect::<String>()
        );
        suffix += 1;
    }
    cleaned
}

fn merge_sheets(task_id: &str, sheets: WorkbookData, has_header: bool) -> Result<Table, AppError> {
    let mut iter = sheets.into_iter();
    let (_, mut merged) = iter
        .next()
        .ok_or_else(|| invalid_parameter(task_id, "file", "workbook has no worksheets"))?;
    let mut rows = std::mem::take(&mut merged.rows);
    for (_, table) in iter {
        let start = usize::from(has_header && !table.rows.is_empty());
        rows.extend(table.rows.into_iter().skip(start));
    }
    Table::new(task_id, rows)
}

fn selected_sheet_index(
    task_id: &str,
    parameters: &Value,
    sheets: &WorkbookData,
    required: bool,
) -> Result<usize, AppError> {
    let Some(value) = parameters.get("sheet") else {
        if required {
            return Err(invalid_parameter(
                task_id,
                "sheet",
                "must identify a worksheet",
            ));
        }
        return Ok(0);
    };
    if let Some(index) = value.as_u64() {
        return index
            .checked_sub(1)
            .and_then(|index| usize::try_from(index).ok())
            .filter(|index| *index < sheets.len())
            .ok_or_else(|| invalid_parameter(task_id, "sheet", "worksheet index is out of range"));
    }
    let name = value
        .as_str()
        .ok_or_else(|| invalid_parameter(task_id, "sheet", "must be a name or one-based index"))?;
    sheets
        .iter()
        .position(|(sheet_name, _)| sheet_name == name)
        .ok_or_else(|| invalid_parameter(task_id, "sheet", "worksheet was not found"))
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

fn required_column(
    task_id: &str,
    parameters: &Value,
    table: &Table,
    has_header: bool,
) -> Result<usize, AppError> {
    let value = parameters.get("column").ok_or_else(|| {
        invalid_parameter(task_id, "column", "must be a one-based index or header")
    })?;
    resolve_column(task_id, "column", value, table, has_header)
}

fn required_columns(
    task_id: &str,
    parameters: &Value,
    table: &Table,
    has_header: bool,
) -> Result<Vec<usize>, AppError> {
    let columns = parameters
        .get("columns")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid_parameter(task_id, "columns", "must be an array"))?;
    if columns.len() < 2 {
        return Err(invalid_parameter(
            task_id,
            "columns",
            "select at least two columns",
        ));
    }
    columns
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
        None => Ok(default),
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
    use rust_xlsxwriter::Workbook;
    use serde_json::json;

    use super::{execute_task, task_ids, SpreadsheetTask};
    use crate::{
        config::DEFAULT_MAX_FILE_SIZE_BYTES,
        error::AppError,
        processing::{FileMetadata, ProcessInput, ProcessingContext, ProcessingFile},
        registry::TaskRegistry,
    };

    struct TestWorkspace(PathBuf);

    impl TestWorkspace {
        fn new() -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "filework-spreadsheet-test-{}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("workspace should be created");
            Self(path)
        }

        fn workbook(&self, name: &str, sheets: &[(&str, &[&[&str]])]) -> ProcessingFile {
            let path = self.0.join(name);
            let mut workbook = Workbook::new();
            for (sheet_name, rows) in sheets {
                let worksheet = workbook.add_worksheet();
                worksheet
                    .set_name(*sheet_name)
                    .expect("worksheet name should be valid");
                for (row_index, row) in rows.iter().enumerate() {
                    for (column_index, value) in row.iter().enumerate() {
                        worksheet
                            .write_string(row_index as u32, column_index as u16, value.to_string())
                            .expect("fixture cell should be written");
                    }
                }
            }
            workbook
                .save(&path)
                .expect("workbook fixture should be saved");
            processing_file(&path)
        }

        fn context(&self, task_id: &str) -> ProcessingContext {
            ProcessingContext {
                task_id: task_id.to_owned(),
                correlation_id: "spreadsheet-test".to_owned(),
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
                content_type: Some(
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_owned(),
                ),
                size_bytes: metadata.len(),
            },
        }
    }

    fn run(
        task: SpreadsheetTask,
        workspace: &TestWorkspace,
        file: ProcessingFile,
        parameters: serde_json::Value,
    ) -> Result<crate::processing::ProcessOutput, AppError> {
        execute_task(
            task,
            DEFAULT_MAX_FILE_SIZE_BYTES,
            &workspace.context(task.id()),
            ProcessInput {
                files: vec![file],
                parameters,
            },
        )
    }

    fn sheet_rows(path: &Path, sheet_name: &str) -> Vec<Vec<String>> {
        let mut workbook = open_workbook_auto(path).expect("output workbook should open");
        workbook
            .worksheet_range(sheet_name)
            .expect("output worksheet should exist")
            .rows()
            .map(|row| row.iter().map(ToString::to_string).collect())
            .collect()
    }

    #[test]
    fn registers_ten_spreadsheet_tasks() {
        let mut registry = TaskRegistry::new();
        super::register_processors(&mut registry, DEFAULT_MAX_FILE_SIZE_BYTES)
            .expect("spreadsheet processors should register");

        assert_eq!(registry.len(), 10);
        assert_eq!(task_ids().len(), 10);
        assert_eq!(
            registry
                .get("spreadsheet.to_csv")
                .expect("Excel to CSV should register")
                .task_type(),
            "spreadsheet.to_csv"
        );
    }

    #[test]
    fn trims_values_and_removes_empty_rows_in_all_sheets() {
        let workspace = TestWorkspace::new();
        let file = workspace.workbook(
            "input.xlsx",
            &[(
                "Data",
                &[&["name", "city"], &[" Ada ", " London "], &["", ""]],
            )],
        );
        let output = run(SpreadsheetTask::Cleaner, &workspace, file, json!({}))
            .expect("workbook cleanup should succeed");

        assert_eq!(
            sheet_rows(&output.files[0].path, "Data"),
            vec![vec!["name", "city"], vec!["Ada", "London"]]
        );
    }

    #[test]
    fn removes_duplicate_rows_from_the_selected_sheet() {
        let workspace = TestWorkspace::new();
        let file = workspace.workbook(
            "input.xlsx",
            &[("Data", &[&["id", "name"], &["1", "Ada"], &["1", "Ada"]])],
        );
        let output = run(
            SpreadsheetTask::RemoveDuplicateRows,
            &workspace,
            file,
            json!({"sheet": "Data"}),
        )
        .expect("duplicate removal should succeed");

        assert_eq!(
            sheet_rows(&output.files[0].path, "Data"),
            vec![vec!["id", "name"], vec!["1", "Ada"]]
        );
    }

    #[test]
    fn splits_a_column_in_the_selected_sheet() {
        let workspace = TestWorkspace::new();
        let file = workspace.workbook(
            "input.xlsx",
            &[("Data", &[&["name", "city"], &["Ada Lovelace", "London"]])],
        );
        let output = run(
            SpreadsheetTask::SplitColumn,
            &workspace,
            file,
            json!({"sheet": "Data", "column": "name", "separator": " "}),
        )
        .expect("column split should succeed");

        assert_eq!(
            sheet_rows(&output.files[0].path, "Data"),
            vec![
                vec!["name_1", "name_2", "city"],
                vec!["Ada", "Lovelace", "London"]
            ]
        );
    }

    #[test]
    fn merges_columns_and_sorts_the_selected_sheet() {
        let workspace = TestWorkspace::new();
        let file = workspace.workbook(
            "input.xlsx",
            &[(
                "Data",
                &[
                    &["first", "last", "score"],
                    &["Ada", "Lovelace", "10"],
                    &["Lin", "Qiao", "2"],
                ],
            )],
        );
        let merged = run(
            SpreadsheetTask::MergeColumns,
            &workspace,
            file,
            json!({"sheet": "Data", "columns": ["first", "last"], "separator": " "}),
        )
        .expect("column merge should succeed");
        let sorted_input = processing_file(&merged.files[0].path);
        let sorted = run(
            SpreadsheetTask::Sort,
            &workspace,
            sorted_input,
            json!({"sheet": "Data", "column": "score"}),
        )
        .expect("sorting should succeed");

        assert_eq!(
            sheet_rows(&sorted.files[0].path, "Data"),
            vec![
                vec!["first last", "score"],
                vec!["Lin Qiao", "2"],
                vec!["Ada Lovelace", "10"]
            ]
        );
    }

    #[test]
    fn removes_empty_rows_and_columns() {
        let workspace = TestWorkspace::new();
        let file = workspace.workbook(
            "input.xlsx",
            &[(
                "Data",
                &[&["name", "", "city"], &["Ada", "", "London"], &["", "", ""]],
            )],
        );
        let output = run(
            SpreadsheetTask::RemoveEmptyRowsColumns,
            &workspace,
            file,
            json!({"sheet": "Data"}),
        )
        .expect("empty rows and columns should be removed");

        assert_eq!(
            sheet_rows(&output.files[0].path, "Data"),
            vec![vec!["name", "city"], vec!["Ada", "London"]]
        );
    }

    #[test]
    fn merges_sheets_without_repeating_the_later_headers() {
        let workspace = TestWorkspace::new();
        let file = workspace.workbook(
            "input.xlsx",
            &[
                ("North", &[&["id", "name"], &["1", "Ada"]]),
                ("South", &[&["id", "name"], &["2", "Lin"]]),
            ],
        );
        let output = run(
            SpreadsheetTask::MergeSheets,
            &workspace,
            file,
            json!({"has_headers": true}),
        )
        .expect("worksheets should merge");

        assert_eq!(
            sheet_rows(&output.files[0].path, "Merged"),
            vec![vec!["id", "name"], vec!["1", "Ada"], vec!["2", "Lin"]]
        );
    }

    #[test]
    fn splits_each_worksheet_into_a_separate_workbook() {
        let workspace = TestWorkspace::new();
        let file = workspace.workbook(
            "input.xlsx",
            &[
                ("North", &[&["name"], &["Ada"]]),
                ("South", &[&["name"], &["Lin"]]),
            ],
        );
        let output = run(SpreadsheetTask::SplitSheets, &workspace, file, json!({}))
            .expect("workbook should split into separate files");

        assert_eq!(output.files.len(), 2);
        assert_eq!(
            sheet_rows(&output.files[0].path, "North"),
            vec![vec!["name"], vec!["Ada"]]
        );
        assert_eq!(
            sheet_rows(&output.files[1].path, "South"),
            vec![vec!["name"], vec!["Lin"]]
        );
    }

    #[test]
    fn extracts_a_named_worksheet() {
        let workspace = TestWorkspace::new();
        let file = workspace.workbook(
            "input.xlsx",
            &[
                ("North", &[&["name"], &["Ada"]]),
                ("South", &[&["name"], &["Lin"]]),
            ],
        );
        let output = run(
            SpreadsheetTask::ExtractSheet,
            &workspace,
            file,
            json!({"sheet": "South"}),
        )
        .expect("worksheet extraction should succeed");

        assert_eq!(
            sheet_rows(&output.files[0].path, "South"),
            vec![vec!["name"], vec!["Lin"]]
        );
    }

    #[test]
    fn converts_a_selected_worksheet_to_csv() {
        let workspace = TestWorkspace::new();
        let file = workspace.workbook(
            "input.xlsx",
            &[("Data", &[&["name", "city"], &["Ada", "London"]])],
        );
        let output = run(
            SpreadsheetTask::ToCsv,
            &workspace,
            file,
            json!({"sheet": "Data"}),
        )
        .expect("Excel to CSV conversion should succeed");

        assert_eq!(
            fs::read_to_string(&output.files[0].path).unwrap(),
            "name,city\nAda,London\n"
        );
    }

    #[test]
    fn rejects_a_column_that_is_not_in_the_selected_sheet() {
        let workspace = TestWorkspace::new();
        let file = workspace.workbook("input.xlsx", &[("Data", &[&["name"], &["Ada"]])]);
        let error = run(
            SpreadsheetTask::Sort,
            &workspace,
            file,
            json!({"sheet": "Data", "column": "missing"}),
        )
        .expect_err("missing column should fail");

        assert!(matches!(error, AppError::InvalidParameters { .. }));
    }
}
