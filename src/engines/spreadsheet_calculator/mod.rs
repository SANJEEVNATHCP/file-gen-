mod categorical;
mod conditional;
mod formula;
pub mod foundation;
mod mathematical;
mod output;
mod reader;
mod statistical;
mod validation;

pub use categorical::{
    CategoryGroup, CategoryMapping, CategoryNormalization, CategorySort, CategoryValue,
    MissingCategoryPolicy,
};
pub use conditional::{
    ComparisonOperator, ConditionExpr, ConditionValue, ConditionalMetric, LogicalOperator,
};
pub use formula::{FormulaCall, FormulaExpr, FormulaResult, FormulaValue};
pub(crate) use mathematical::execute_mathematical;
pub use mathematical::execute_mathematical_on_input;
pub use mathematical::{
    AggregateMetric, AggregateResult, DivisionByZeroPolicy, InvalidValuePolicy,
    MathematicalOperation, MathematicalRequest, MissingValuePolicy, NumericPolicy, PairwiseMetric,
    RankOrder,
};
pub(crate) use output::{build_output_table, read_preview, write_output};
pub use output::{OutputConfig, OutputFormat, OutputMode, RoundingMode};
pub use reader::InputFormat;
pub use statistical::{
    CorrelationResult, Frequency, Outlier, OutlierMethod, Percentile, StatisticsSummary,
};
pub use validation::{ColumnSelector, HeaderInspection, HeaderIssue};

use std::{path::PathBuf, sync::Arc};

use crate::engines::tabular::{CellValue, Table};
use crate::error::AppError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Semaphore;

use self::{
    mathematical::{aggregate, pairwise, rank, running_total, weighted_average},
    reader::read_input,
    validation::{inspect_headers, resolve_column},
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalculationConfig {
    pub worksheet: Option<String>,
    pub has_headers: bool,
    pub numeric_policy: NumericPolicy,
    pub operation: CalculationOperation,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum CalculationOperation {
    Aggregate {
        metric: AggregateMetric,
        column: ColumnSelector,
    },
    Pairwise {
        metric: PairwiseMetric,
        left: ColumnSelector,
        right: ColumnSelector,
    },
    RunningTotal {
        column: ColumnSelector,
    },
    Ranking {
        column: ColumnSelector,
        order: RankOrder,
    },
    WeightedAverage {
        value_column: ColumnSelector,
        weight_column: ColumnSelector,
    },
    ConditionalAggregate {
        metric: ConditionalMetric,
        value_column: Option<ColumnSelector>,
        conditions: ConditionExpr,
    },
    PercentageByCondition {
        conditions: ConditionExpr,
    },
    ConditionalRanking {
        value_column: ColumnSelector,
        conditions: ConditionExpr,
        order: RankOrder,
    },
    CategoryAnalysis {
        group_by: Vec<ColumnSelector>,
        value_column: Option<ColumnSelector>,
        missing_policy: MissingCategoryPolicy,
        normalization: CategoryNormalization,
        mappings: Vec<CategoryMapping>,
        rare_count_below: Option<usize>,
        #[serde(default)]
        sort: CategorySort,
    },
    UniqueCategoryCount {
        column: ColumnSelector,
        missing_policy: MissingCategoryPolicy,
        normalization: CategoryNormalization,
    },
    CategoryEncoding {
        column: ColumnSelector,
        normalization: CategoryNormalization,
        mappings: Vec<CategoryMapping>,
    },
    Statistics {
        column: ColumnSelector,
        percentiles: Vec<f64>,
        outlier_method: OutlierMethod,
        #[serde(default)]
        outlier_threshold: Option<f64>,
    },
    Correlation {
        left: ColumnSelector,
        right: ColumnSelector,
    },
    Formula {
        expression: FormulaExpr,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum CalculationValues {
    Scalar(Option<f64>),
    Rows(Vec<Option<f64>>),
    Ranks(Vec<Option<usize>>),
    Groups(Vec<CategoryGroup>),
    Encodings(Vec<Option<usize>>),
    Statistics(StatisticsSummary),
    Correlation(CorrelationResult),
    Formula(FormulaResult),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalculationOutput {
    pub operation: &'static str,
    pub worksheet: String,
    pub input_rows: usize,
    pub processed_rows: usize,
    pub values: CalculationValues,
    pub header_issues: Vec<HeaderIssue>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpreadsheetMetadata {
    pub format: InputFormat,
    pub worksheets: Vec<WorksheetMetadata>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorksheetMetadata {
    pub name: String,
    pub data_rows: usize,
    pub columns: Vec<ColumnMetadata>,
    pub header_issues: Vec<HeaderIssue>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnMetadata {
    pub index: usize,
    pub header: Option<String>,
    pub inferred_type: InferredCellType,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InferredCellType {
    Empty,
    Text,
    Number,
    Boolean,
    Mixed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreviewPage {
    pub worksheet: String,
    pub data_rows: usize,
    pub offset: usize,
    pub limit: usize,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

impl Default for CalculationConfig {
    fn default() -> Self {
        Self {
            worksheet: None,
            has_headers: true,
            numeric_policy: NumericPolicy::default(),
            operation: CalculationOperation::Aggregate {
                metric: AggregateMetric::Sum,
                column: ColumnSelector::Index(1),
            },
        }
    }
}

pub async fn inspect_file(
    path: PathBuf,
    format: InputFormat,
    has_headers: bool,
    concurrency: Arc<Semaphore>,
) -> Result<SpreadsheetMetadata, AppError> {
    run_blocking_limited(concurrency, move || {
        let input = read_input(&path, format)?;
        let worksheets = input
            .worksheets
            .iter()
            .map(|worksheet| worksheet_metadata(&worksheet.table, &worksheet.name, has_headers))
            .collect();
        Ok(SpreadsheetMetadata {
            format: input.format,
            worksheets,
        })
    })
    .await
}

pub async fn preview_file(
    path: PathBuf,
    format: InputFormat,
    worksheet_name: String,
    has_headers: bool,
    offset: usize,
    limit: usize,
    concurrency: Arc<Semaphore>,
) -> Result<PreviewPage, AppError> {
    if limit == 0 || limit > 500 {
        return Err(invalid_request("limit", "must be between 1 and 500"));
    }
    run_blocking_limited(concurrency, move || {
        let input = read_input(&path, format)?;
        let worksheet = input
            .worksheets
            .iter()
            .find(|worksheet| worksheet.name == worksheet_name)
            .ok_or_else(|| invalid_request("worksheet", "worksheet was not found"))?;
        preview_table(
            &worksheet.table,
            &worksheet.name,
            has_headers,
            offset,
            limit,
        )
    })
    .await
}

pub async fn preview_file_with_search(
    path: PathBuf,
    format: InputFormat,
    worksheet_name: String,
    has_headers: bool,
    offset: usize,
    limit: usize,
    search: Option<&str>,
    concurrency: Arc<Semaphore>,
) -> Result<PreviewPage, AppError> {
    let Some(needle) = search else {
        return preview_file(
            path,
            format,
            worksheet_name,
            has_headers,
            offset,
            limit,
            concurrency,
        )
        .await;
    };
    if needle.chars().count() > 256 {
        return Err(invalid_request(
            "search",
            "must contain at most 256 characters",
        ));
    }
    if limit == 0 || limit > 500 {
        return Err(invalid_request("limit", "must be between 1 and 500"));
    }
    let needle = needle.to_lowercase();
    run_blocking_limited(concurrency, move || {
        let input = read_input(&path, format)?;
        let worksheet = input
            .worksheets
            .iter()
            .find(|worksheet| worksheet.name == worksheet_name)
            .ok_or_else(|| invalid_request("worksheet", "worksheet was not found"))?;
        let first_data_row = usize::from(has_headers && !worksheet.table.rows.is_empty());
        let mut rows = Vec::new();
        if has_headers {
            if let Some(header) = worksheet.table.rows.first() {
                rows.push(header.clone());
            }
        }
        rows.extend(
            worksheet
                .table
                .rows
                .iter()
                .skip(first_data_row)
                .filter(|row| {
                    row.iter()
                        .any(|cell| cell.as_text().to_lowercase().contains(&needle))
                })
                .cloned(),
        );
        let filtered = Table::new("spreadsheet.calculator", rows)?;
        preview_table(&filtered, &worksheet.name, has_headers, offset, limit)
    })
    .await
}

pub async fn write_calculation_result_file(
    input_path: PathBuf,
    output_path: PathBuf,
    format: InputFormat,
    has_headers: bool,
    result: CalculationOutput,
    config: OutputConfig,
    concurrency: Arc<Semaphore>,
) -> Result<(), AppError> {
    run_blocking_limited(concurrency, move || {
        let input = read_input(&input_path, format)?;
        let worksheet = input
            .worksheets
            .iter()
            .find(|worksheet| worksheet.name == result.worksheet)
            .ok_or_else(|| invalid_request("worksheet", "worksheet was not found"))?;
        let table = build_output_table(&worksheet.table, has_headers, &result, &config)?;
        write_output(&output_path, &result.worksheet, &table, config.format)
    })
    .await
}

pub async fn preview_result_file(
    path: PathBuf,
    format: OutputFormat,
    worksheet_name: String,
    has_headers: bool,
    offset: usize,
    limit: usize,
    concurrency: Arc<Semaphore>,
) -> Result<PreviewPage, AppError> {
    run_blocking_limited(concurrency, move || {
        let table = read_preview(&path, format)?;
        preview_table(&table, &worksheet_name, has_headers, offset, limit)
    })
    .await
}

pub(crate) fn preview_table(
    table: &Table,
    worksheet: &str,
    has_headers: bool,
    offset: usize,
    limit: usize,
) -> Result<PreviewPage, AppError> {
    if limit == 0 || limit > 500 {
        return Err(invalid_request("limit", "must be between 1 and 500"));
    }
    let first_data_row = usize::from(has_headers && !table.rows.is_empty());
    let data_rows = table.rows.len().saturating_sub(first_data_row);
    if offset > data_rows {
        return Err(invalid_request("offset", "must not exceed the row count"));
    }
    let columns = (0..table.width())
        .map(|index| {
            if has_headers && !table.rows.is_empty() {
                table.rows[0][index].as_text()
            } else {
                format!("Column {}", index + 1)
            }
        })
        .collect();
    let rows = table.rows[first_data_row + offset..]
        .iter()
        .take(limit)
        .map(|row| row.iter().map(cell_json).collect())
        .collect();
    Ok(PreviewPage {
        worksheet: worksheet.to_owned(),
        data_rows,
        offset,
        limit,
        columns,
        rows,
    })
}

async fn run_blocking_limited<T: Send + 'static>(
    concurrency: Arc<Semaphore>,
    operation: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    let permit = concurrency
        .acquire_owned()
        .await
        .map_err(|error| processing_error(error.to_string()))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        operation()
    })
    .await
    .map_err(|error| processing_error(error.to_string()))?
}

fn worksheet_metadata(table: &Table, name: &str, has_headers: bool) -> WorksheetMetadata {
    let first_data_row = usize::from(has_headers && !table.rows.is_empty());
    let columns = (0..table.width())
        .map(|index| {
            let header = has_headers
                .then(|| table.rows.first().map(|row| row[index].as_text()))
                .flatten()
                .filter(|header| !header.trim().is_empty());
            let inferred_type = infer_column_type(table, index, first_data_row);
            ColumnMetadata {
                index: index + 1,
                header,
                inferred_type,
            }
        })
        .collect();
    WorksheetMetadata {
        name: name.to_owned(),
        data_rows: table.rows.len().saturating_sub(first_data_row),
        columns,
        header_issues: inspect_headers(table, has_headers).issues,
    }
}

fn infer_column_type(table: &Table, column: usize, first_data_row: usize) -> InferredCellType {
    let mut found = None;
    for row in table.rows.iter().skip(first_data_row) {
        let current = match &row[column] {
            CellValue::Empty => continue,
            CellValue::Integer(_) | CellValue::Number(_) => InferredCellType::Number,
            CellValue::Boolean(_) => InferredCellType::Boolean,
            CellValue::Text(value) => {
                if value.trim().parse::<f64>().is_ok_and(f64::is_finite) {
                    InferredCellType::Number
                } else {
                    InferredCellType::Text
                }
            }
        };
        match found {
            None => found = Some(current),
            Some(existing) if existing == current => {}
            Some(_) => return InferredCellType::Mixed,
        }
    }
    found.unwrap_or(InferredCellType::Empty)
}

fn cell_json(cell: &CellValue) -> Value {
    match cell {
        CellValue::Empty => Value::Null,
        CellValue::Text(value) => Value::String(value.clone()),
        CellValue::Integer(value) => Value::from(*value),
        CellValue::Number(value) if value.is_finite() => {
            serde_json::Number::from_f64(*value).map_or(Value::Null, Value::Number)
        }
        CellValue::Number(_) => Value::Null,
        CellValue::Boolean(value) => Value::Bool(*value),
    }
}

pub async fn calculate_file(
    path: PathBuf,
    file_name: String,
    max_file_size_bytes: u64,
    concurrency: Arc<Semaphore>,
    config: CalculationConfig,
) -> Result<CalculationOutput, AppError> {
    let permit = concurrency
        .acquire_owned()
        .await
        .map_err(|error| processing_error(error.to_string()))?;
    let policy = crate::validation::FileValidationPolicy {
        max_file_size_bytes,
        allowed_formats: vec![
            crate::validation::FileFormat::Csv,
            crate::validation::FileFormat::Xls,
            crate::validation::FileFormat::Xlsx,
        ],
    };
    let validated = crate::validation::validate_file(&path, &file_name, &policy).await?;
    let format = match validated.format {
        crate::validation::FileFormat::Csv => InputFormat::Csv,
        crate::validation::FileFormat::Xls => InputFormat::Xls,
        crate::validation::FileFormat::Xlsx => InputFormat::Xlsx,
        _ => return Err(invalid_request("file", "format is not supported")),
    };

    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        calculate_validated_file(&path, format, &config)
    })
    .await
    .map_err(|error| processing_error(error.to_string()))?
}

pub async fn calculate_and_write_file(
    path: PathBuf,
    file_name: String,
    output_path: PathBuf,
    max_file_size_bytes: u64,
    concurrency: Arc<Semaphore>,
    config: CalculationConfig,
    output_config: OutputConfig,
) -> Result<CalculationOutput, AppError> {
    let permit = concurrency
        .acquire_owned()
        .await
        .map_err(|error| processing_error(error.to_string()))?;
    let policy = crate::validation::FileValidationPolicy {
        max_file_size_bytes,
        allowed_formats: vec![
            crate::validation::FileFormat::Csv,
            crate::validation::FileFormat::Xls,
            crate::validation::FileFormat::Xlsx,
        ],
    };
    let validated = crate::validation::validate_file(&path, &file_name, &policy).await?;
    let format = input_format(validated.format)?;

    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let input = read_input(&path, format)?;
        let (worksheet, result) = calculate_loaded_input(&input, &config)?;
        let result_table = build_output_table(
            &worksheet.table,
            config.has_headers,
            &result,
            &output_config,
        )?;
        write_output(
            &output_path,
            &worksheet.name,
            &result_table,
            output_config.format,
        )?;
        Ok(result)
    })
    .await
    .map_err(|error| processing_error(error.to_string()))?
}

fn calculate_validated_file(
    path: &std::path::Path,
    format: InputFormat,
    config: &CalculationConfig,
) -> Result<CalculationOutput, AppError> {
    let input = read_input(path, format)?;
    calculate_loaded_input(&input, config).map(|(_, output)| output)
}

fn calculate_loaded_input<'a>(
    input: &'a reader::SpreadsheetInput,
    config: &CalculationConfig,
) -> Result<(&'a reader::Worksheet, CalculationOutput), AppError> {
    let worksheet = match &config.worksheet {
        Some(name) => input
            .worksheets
            .iter()
            .find(|worksheet| worksheet.name == *name)
            .ok_or_else(|| invalid_request("worksheet", "worksheet was not found"))?,
        None => input
            .worksheets
            .first()
            .ok_or_else(|| invalid_request("worksheet", "input contains no worksheets"))?,
    };
    let table = &worksheet.table;
    let header_issues = inspect_headers(table, config.has_headers);
    let first_data_row = usize::from(config.has_headers && !table.rows.is_empty());
    let input_rows = table.rows.len().saturating_sub(first_data_row);
    let mut warnings = Vec::new();
    if !header_issues.issues.is_empty() {
        warnings.push("worksheet contains blank or duplicate headers".to_owned());
    }

    let result = match &config.operation {
        CalculationOperation::Aggregate { metric, column } => {
            let column =
                resolve_column("spreadsheet.calculator", table, column, config.has_headers)?;
            let values = column_values(table, column, first_data_row);
            let result = aggregate(&values, *metric, config.numeric_policy)?;
            if result.skipped_values > 0 {
                warnings.push(format!(
                    "{} blank or invalid values were skipped",
                    result.skipped_values
                ));
            }
            (
                aggregate_id(*metric),
                result.processed_values,
                CalculationValues::Scalar(result.value),
            )
        }
        CalculationOperation::Pairwise {
            metric,
            left,
            right,
        } => {
            let left = resolve_column("spreadsheet.calculator", table, left, config.has_headers)?;
            let right = resolve_column("spreadsheet.calculator", table, right, config.has_headers)?;
            let left_values = column_values(table, left, first_data_row);
            let right_values = column_values(table, right, first_data_row);
            let values = pairwise(&left_values, &right_values, *metric, config.numeric_policy)?;
            let processed = values.iter().flatten().count();
            if processed < values.len() {
                warnings.push(format!(
                    "{} rows with blank, invalid, or undefined values were skipped",
                    values.len() - processed
                ));
            }
            (
                pairwise_id(*metric),
                processed,
                CalculationValues::Rows(values),
            )
        }
        CalculationOperation::RunningTotal { column } => {
            let column =
                resolve_column("spreadsheet.calculator", table, column, config.has_headers)?;
            let values = column_values(table, column, first_data_row);
            let results = running_total(&values, config.numeric_policy)?;
            let processed = results.iter().flatten().count();
            if processed < results.len() {
                warnings.push(format!(
                    "{} rows with blank or invalid values were skipped",
                    results.len() - processed
                ));
            }
            ("running_total", processed, CalculationValues::Rows(results))
        }
        CalculationOperation::Ranking { column, order } => {
            let column =
                resolve_column("spreadsheet.calculator", table, column, config.has_headers)?;
            let values = column_values(table, column, first_data_row);
            let results = rank(&values, *order, config.numeric_policy)?;
            let processed = results.iter().flatten().count();
            if processed < results.len() {
                warnings.push(format!(
                    "{} rows with blank or invalid values were skipped",
                    results.len() - processed
                ));
            }
            ("ranking", processed, CalculationValues::Ranks(results))
        }
        CalculationOperation::WeightedAverage {
            value_column,
            weight_column,
        } => {
            let value_column = resolve_column(
                "spreadsheet.calculator",
                table,
                value_column,
                config.has_headers,
            )?;
            let weight_column = resolve_column(
                "spreadsheet.calculator",
                table,
                weight_column,
                config.has_headers,
            )?;
            let values = column_values(table, value_column, first_data_row);
            let weights = column_values(table, weight_column, first_data_row);
            let result = weighted_average(&values, &weights, config.numeric_policy)?;
            if result.skipped_values > 0 {
                warnings.push(format!(
                    "{} blank or invalid value/weight pairs were skipped",
                    result.skipped_values
                ));
            }
            (
                "weighted_average",
                result.processed_values,
                CalculationValues::Scalar(result.value),
            )
        }
        CalculationOperation::ConditionalAggregate {
            metric,
            value_column,
            conditions,
        } => {
            let value_column = value_column
                .as_ref()
                .map(|column| {
                    resolve_column("spreadsheet.calculator", table, column, config.has_headers)
                })
                .transpose()?;
            let result = conditional::conditional_aggregate(
                table,
                first_data_row,
                conditions,
                *metric,
                value_column,
                config.numeric_policy,
            )?;
            if result.skipped_values > 0 {
                warnings.push(format!(
                    "{} blank or invalid values were skipped",
                    result.skipped_values
                ));
            }
            (
                match metric {
                    ConditionalMetric::Count => "conditional_count",
                    ConditionalMetric::Sum => "conditional_sum",
                    ConditionalMetric::Average => "conditional_average",
                },
                result.processed_values,
                CalculationValues::Scalar(result.value),
            )
        }
        CalculationOperation::PercentageByCondition { conditions } => {
            let value = conditional::percentage_by_condition(table, first_data_row, conditions)?;
            (
                "percentage_by_condition",
                input_rows,
                CalculationValues::Scalar(value),
            )
        }
        CalculationOperation::ConditionalRanking {
            value_column,
            conditions,
            order,
        } => {
            let value_column = resolve_column(
                "spreadsheet.calculator",
                table,
                value_column,
                config.has_headers,
            )?;
            let values = conditional::conditional_rank(
                table,
                first_data_row,
                value_column,
                conditions,
                *order,
                config.numeric_policy,
            )?;
            let processed = values.iter().flatten().count();
            (
                "conditional_ranking",
                processed,
                CalculationValues::Ranks(values),
            )
        }
        CalculationOperation::CategoryAnalysis {
            group_by,
            value_column,
            missing_policy,
            normalization,
            mappings,
            rare_count_below,
            sort,
        } => {
            let group_by = group_by
                .iter()
                .map(|column| {
                    resolve_column("spreadsheet.calculator", table, column, config.has_headers)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let value_column = value_column
                .as_ref()
                .map(|column| {
                    resolve_column("spreadsheet.calculator", table, column, config.has_headers)
                })
                .transpose()?;
            let groups = categorical::group_by(
                table,
                first_data_row,
                &group_by,
                value_column,
                *missing_policy,
                normalization,
                mappings,
                *rare_count_below,
                *sort,
            )?;
            let processed = groups.iter().map(|group| group.count).sum();
            (
                "category_analysis",
                processed,
                CalculationValues::Groups(groups),
            )
        }
        CalculationOperation::UniqueCategoryCount {
            column,
            missing_policy,
            normalization,
        } => {
            let column =
                resolve_column("spreadsheet.calculator", table, column, config.has_headers)?;
            let count = categorical::unique_category_count(
                table,
                first_data_row,
                column,
                *missing_policy,
                normalization,
            )?;
            (
                "unique_category_count",
                input_rows,
                CalculationValues::Scalar(Some(count as f64)),
            )
        }
        CalculationOperation::CategoryEncoding {
            column,
            normalization,
            mappings,
        } => {
            let column =
                resolve_column("spreadsheet.calculator", table, column, config.has_headers)?;
            let values = column_values(table, column, first_data_row);
            let encoded = categorical::encode_categories(&values, normalization, mappings)?;
            let processed = encoded.iter().flatten().count();
            (
                "category_encoding",
                processed,
                CalculationValues::Encodings(encoded),
            )
        }
        CalculationOperation::Statistics {
            column,
            percentiles,
            outlier_method,
            outlier_threshold,
        } => {
            let column =
                resolve_column("spreadsheet.calculator", table, column, config.has_headers)?;
            let values = column_values(table, column, first_data_row);
            let summary = statistical::summarize(
                &values,
                config.numeric_policy,
                percentiles,
                *outlier_method,
                *outlier_threshold,
            )?;
            if summary.missing_count > 0 || summary.invalid_count > 0 {
                warnings.push(format!(
                    "{} blank and {} invalid numeric values were skipped",
                    summary.missing_count, summary.invalid_count
                ));
            }
            (
                "statistics",
                summary.count,
                CalculationValues::Statistics(summary),
            )
        }
        CalculationOperation::Correlation { left, right } => {
            let left = resolve_column("spreadsheet.calculator", table, left, config.has_headers)?;
            let right = resolve_column("spreadsheet.calculator", table, right, config.has_headers)?;
            let left_values = column_values(table, left, first_data_row);
            let right_values = column_values(table, right, first_data_row);
            let result =
                statistical::correlation(&left_values, &right_values, config.numeric_policy)?;
            (
                "correlation",
                result.paired_count,
                CalculationValues::Correlation(result),
            )
        }
        CalculationOperation::Formula { expression } => {
            let result = formula::evaluate_formula(
                expression,
                table,
                first_data_row,
                config.has_headers,
                config.numeric_policy,
            )?;
            let processed = match &result {
                FormulaResult::Scalar(FormulaValue::Empty) => 0,
                FormulaResult::Scalar(_) => 1,
                FormulaResult::Rows(values) => values
                    .iter()
                    .filter(|value| !matches!(value, FormulaValue::Empty))
                    .count(),
            };
            ("formula", processed, CalculationValues::Formula(result))
        }
    };

    Ok((
        worksheet,
        CalculationOutput {
            operation: result.0,
            worksheet: worksheet.name.clone(),
            input_rows,
            processed_rows: result.1,
            values: result.2,
            header_issues: header_issues.issues,
            warnings,
        },
    ))
}

fn input_format(format: crate::validation::FileFormat) -> Result<InputFormat, AppError> {
    match format {
        crate::validation::FileFormat::Csv => Ok(InputFormat::Csv),
        crate::validation::FileFormat::Xls => Ok(InputFormat::Xls),
        crate::validation::FileFormat::Xlsx => Ok(InputFormat::Xlsx),
        _ => Err(invalid_request("file", "format is not supported")),
    }
}

fn column_values(
    table: &crate::engines::tabular::Table,
    column: usize,
    first_data_row: usize,
) -> Vec<&crate::engines::tabular::CellValue> {
    table.rows[first_data_row..]
        .iter()
        .map(|row| &row[column])
        .collect()
}

fn aggregate_id(metric: AggregateMetric) -> &'static str {
    match metric {
        AggregateMetric::Sum => "sum",
        AggregateMetric::Average => "average",
        AggregateMetric::Minimum => "minimum",
        AggregateMetric::Maximum => "maximum",
        AggregateMetric::CountNumeric => "count_numeric",
        AggregateMetric::CountNonEmpty => "count_non_empty",
        AggregateMetric::VariancePopulation => "variance_population",
        AggregateMetric::VarianceSample => "variance_sample",
        AggregateMetric::StandardDeviationPopulation => "standard_deviation_population",
        AggregateMetric::StandardDeviationSample => "standard_deviation_sample",
    }
}

fn pairwise_id(metric: PairwiseMetric) -> &'static str {
    match metric {
        PairwiseMetric::Difference => "difference",
        PairwiseMetric::Multiplication => "multiplication",
        PairwiseMetric::Division => "division",
        PairwiseMetric::Percentage => "percentage",
    }
}

fn invalid_request(parameter: &str, detail: &str) -> AppError {
    AppError::InvalidParameters {
        parameter: parameter.to_owned(),
        detail: format!("spreadsheet.calculator: {detail}"),
    }
}

fn processing_error(detail: String) -> AppError {
    AppError::Processing {
        task_type: "spreadsheet.calculator".to_owned(),
        detail,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    use rust_xlsxwriter::Workbook;

    use super::{
        calculate_file, calculate_validated_file, AggregateMetric, CalculationConfig,
        CalculationOperation, CalculationValues, ColumnSelector, InputFormat, NumericPolicy,
    };

    struct TestFile(PathBuf);

    impl TestFile {
        fn new(extension: &str) -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            Self(std::env::temp_dir().join(format!(
                "filework-calculator-service-{}-{}.{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed),
                extension
            )))
        }
    }

    impl Drop for TestFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[tokio::test]
    async fn calculates_from_a_validated_csv_file_using_a_named_column() {
        let file = TestFile::new("csv");
        fs::write(&file.0, "Department,Salary\nIT,30000\nHR,25000\nIT,40000\n")
            .expect("CSV fixture should be written");
        let config = CalculationConfig {
            worksheet: None,
            has_headers: true,
            numeric_policy: NumericPolicy::default(),
            operation: CalculationOperation::Aggregate {
                metric: AggregateMetric::Sum,
                column: ColumnSelector::Name("Salary".to_owned()),
            },
        };

        let result = calculate_file(
            file.0.clone(),
            "input.csv".to_owned(),
            crate::config::DEFAULT_MAX_FILE_SIZE_BYTES,
            std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
            config,
        )
        .await
        .expect("CSV calculation should succeed");

        assert_eq!(result.operation, "sum");
        assert_eq!(result.worksheet, "Sheet1");
        assert_eq!(result.input_rows, 3);
        assert_eq!(result.processed_rows, 3);
        assert_eq!(result.values, CalculationValues::Scalar(Some(95000.0)));
    }

    #[tokio::test]
    async fn calculates_from_a_validated_xlsx_file_and_selected_worksheet() {
        let file = TestFile::new("xlsx");
        let mut workbook = Workbook::new();
        let worksheet = workbook.add_worksheet();
        worksheet
            .set_name("Sales")
            .expect("worksheet name should be valid");
        worksheet
            .write_string(0, 0, "Amount")
            .expect("header should be written");
        worksheet
            .write_number(1, 0, 15.5)
            .expect("first value should be written");
        worksheet
            .write_number(2, 0, 4.5)
            .expect("second value should be written");
        workbook
            .save(&file.0)
            .expect("workbook fixture should be saved");
        let config = CalculationConfig {
            worksheet: Some("Sales".to_owned()),
            has_headers: true,
            numeric_policy: NumericPolicy::default(),
            operation: CalculationOperation::Aggregate {
                metric: AggregateMetric::Average,
                column: ColumnSelector::Name("Amount".to_owned()),
            },
        };

        let result = calculate_file(
            file.0.clone(),
            "input.xlsx".to_owned(),
            crate::config::DEFAULT_MAX_FILE_SIZE_BYTES,
            std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
            config,
        )
        .await
        .expect("XLSX calculation should succeed");

        assert_eq!(result.worksheet, "Sales");
        assert_eq!(result.input_rows, 2);
        assert_eq!(result.processed_rows, 2);
        assert_eq!(result.values, CalculationValues::Scalar(Some(10.0)));
    }

    #[test]
    fn rejects_an_unknown_worksheet() {
        let file = TestFile::new("csv");
        fs::write(&file.0, "amount\n1\n").expect("CSV fixture should be written");
        let config = CalculationConfig {
            worksheet: Some("Missing".to_owned()),
            has_headers: true,
            numeric_policy: NumericPolicy::default(),
            operation: CalculationOperation::Aggregate {
                metric: AggregateMetric::Sum,
                column: ColumnSelector::Index(1),
            },
        };

        assert!(calculate_validated_file(&file.0, InputFormat::Csv, &config).is_err());
    }
}
