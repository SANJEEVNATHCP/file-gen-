use std::path::Path;

use crate::{
    engines::{
        spreadsheet::write_xlsx,
        tabular::{write_csv, CellValue, Table},
    },
    error::AppError,
};
use serde::{Deserialize, Serialize};

use super::{CalculationOutput, CalculationValues, FormulaResult, FormulaValue, StatisticsSummary};

const TASK_ID: &str = "spreadsheet.calculator";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputMode {
    Summary,
    Grouped,
    Transformed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    Xlsx,
    Csv,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoundingMode {
    #[serde(alias = "half_up")]
    HalfAwayFromZero,
    None,
}

impl Default for RoundingMode {
    fn default() -> Self {
        Self::HalfAwayFromZero
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputConfig {
    pub mode: OutputMode,
    pub format: OutputFormat,
    pub preview_limit: usize,
    pub numeric_precision: u8,
    pub rounding: RoundingMode,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            mode: OutputMode::Summary,
            format: OutputFormat::Xlsx,
            preview_limit: 50,
            numeric_precision: 2,
            rounding: RoundingMode::HalfAwayFromZero,
        }
    }
}

pub fn build_output_table(
    source: &Table,
    has_headers: bool,
    result: &CalculationOutput,
    config: &OutputConfig,
) -> Result<Table, AppError> {
    if config.numeric_precision > 15 {
        return Err(output_error(
            "numeric_precision",
            "must be between 0 and 15",
        ));
    }
    if config.preview_limit == 0 || config.preview_limit > 500 {
        return Err(output_error("preview_limit", "must be between 1 and 500"));
    }

    match config.mode {
        OutputMode::Summary => summary_table(result, config.numeric_precision, config.rounding),
        OutputMode::Grouped => grouped_table(result, config.numeric_precision, config.rounding),
        OutputMode::Transformed => transformed_table(source, has_headers, result, config),
    }
}

pub fn write_output(
    path: &Path,
    worksheet_name: &str,
    table: &Table,
    format: OutputFormat,
) -> Result<(), AppError> {
    match format {
        OutputFormat::Xlsx => {
            write_xlsx(TASK_ID, path, &[(worksheet_name.to_owned(), table.clone())])
        }
        OutputFormat::Csv => {
            let safe_table = protect_csv_text(table)?;
            write_csv(TASK_ID, path, &safe_table, b',')
        }
    }
}

pub fn read_preview(path: &Path, format: OutputFormat) -> Result<Table, AppError> {
    match format {
        OutputFormat::Csv => crate::engines::tabular::read_csv(TASK_ID, path, b','),
        OutputFormat::Xlsx => crate::engines::spreadsheet::read_workbook(TASK_ID, path)?
            .into_iter()
            .next()
            .map(|(_, table)| table)
            .ok_or_else(|| output_error("result", "output workbook contains no worksheets")),
    }
}

fn summary_table(
    result: &CalculationOutput,
    precision: u8,
    rounding: RoundingMode,
) -> Result<Table, AppError> {
    let mut rows = vec![vec![
        CellValue::from_text("metric"),
        CellValue::from_text("value"),
        CellValue::from_text("count"),
        CellValue::from_text("percentage"),
    ]];
    match &result.values {
        CalculationValues::Scalar(value) => rows.push(summary_row(
            CellValue::from_text(result.operation),
            number_cell(*value, precision, rounding),
            CellValue::Empty,
            CellValue::Empty,
        )),
        CalculationValues::Statistics(summary) => {
            append_statistics(&mut rows, summary, precision, rounding)
        }
        CalculationValues::Correlation(result) => {
            rows.push(summary_row(
                CellValue::from_text("paired_count"),
                CellValue::Integer(result.paired_count as i64),
                CellValue::Empty,
                CellValue::Empty,
            ));
            rows.push(summary_row(
                CellValue::from_text("pearson_correlation"),
                number_cell(result.coefficient, precision, rounding),
                CellValue::Empty,
                CellValue::Empty,
            ));
        }
        CalculationValues::Formula(FormulaResult::Scalar(value)) => rows.push(summary_row(
            CellValue::from_text(result.operation),
            formula_cell(value, precision, rounding),
            CellValue::Empty,
            CellValue::Empty,
        )),
        CalculationValues::Rows(values) => {
            for (index, value) in values.iter().enumerate() {
                rows.push(summary_row(
                    CellValue::Integer((index + 1) as i64),
                    number_cell(*value, precision, rounding),
                    CellValue::Empty,
                    CellValue::Empty,
                ));
            }
        }
        CalculationValues::Ranks(values) => {
            for (index, value) in values.iter().enumerate() {
                rows.push(summary_row(
                    CellValue::Integer((index + 1) as i64),
                    value.map_or(CellValue::Empty, |value| CellValue::Integer(value as i64)),
                    CellValue::Empty,
                    CellValue::Empty,
                ));
            }
        }
        CalculationValues::Groups(_) | CalculationValues::Encodings(_) => {
            return Err(output_error(
                "mode",
                "this operation requires grouped or transformed output",
            ))
        }
        CalculationValues::Formula(FormulaResult::Rows(values)) => {
            for (index, value) in values.iter().enumerate() {
                rows.push(summary_row(
                    CellValue::Integer((index + 1) as i64),
                    formula_cell(value, precision, rounding),
                    CellValue::Empty,
                    CellValue::Empty,
                ));
            }
        }
    }
    Table::new(TASK_ID, rows)
}

fn grouped_table(
    result: &CalculationOutput,
    precision: u8,
    rounding: RoundingMode,
) -> Result<Table, AppError> {
    let CalculationValues::Groups(groups) = &result.values else {
        return Err(output_error(
            "mode",
            "grouped output requires a category analysis operation",
        ));
    };
    let category_count = groups.first().map_or(0, |group| group.category.len());
    let mut headers = (0..category_count)
        .map(|index| CellValue::Text(format!("Category {}", index + 1)))
        .collect::<Vec<_>>();
    headers.extend(
        [
            "count",
            "sum",
            "average",
            "minimum",
            "maximum",
            "frequency_percent",
            "rare",
        ]
        .into_iter()
        .map(CellValue::from_text),
    );
    let mut rows = vec![headers];
    for group in groups {
        let mut row = group.category.iter().map(category_cell).collect::<Vec<_>>();
        row.extend([
            CellValue::Integer(group.count as i64),
            number_cell(group.sum, precision, rounding),
            number_cell(group.average, precision, rounding),
            number_cell(group.minimum, precision, rounding),
            number_cell(group.maximum, precision, rounding),
            number_cell(Some(group.frequency_percent), precision, rounding),
            CellValue::Boolean(group.is_rare),
        ]);
        rows.push(row);
    }
    Table::new(TASK_ID, rows)
}

fn transformed_table(
    source: &Table,
    has_headers: bool,
    result: &CalculationOutput,
    config: &OutputConfig,
) -> Result<Table, AppError> {
    let values = match &result.values {
        CalculationValues::Rows(values) => values
            .iter()
            .map(|value| number_cell(*value, config.numeric_precision, config.rounding))
            .collect::<Vec<_>>(),
        CalculationValues::Ranks(values) => values
            .iter()
            .map(|value| value.map_or(CellValue::Empty, |value| CellValue::Integer(value as i64)))
            .collect(),
        CalculationValues::Encodings(values) => values
            .iter()
            .map(|value| value.map_or(CellValue::Empty, |value| CellValue::Integer(value as i64)))
            .collect(),
        CalculationValues::Formula(FormulaResult::Rows(values)) => values
            .iter()
            .map(|value| formula_cell(value, config.numeric_precision, config.rounding))
            .collect(),
        _ => {
            return Err(output_error(
                "mode",
                "transformed output requires a row-wise operation",
            ))
        }
    };

    let expected_rows = source
        .rows
        .len()
        .saturating_sub(usize::from(has_headers && !source.rows.is_empty()));
    if values.len() != expected_rows {
        return Err(output_error(
            "result",
            "row-wise results do not match the input data row count",
        ));
    }
    let mut rows = source.rows.clone();
    if has_headers && !rows.is_empty() {
        rows[0].push(CellValue::from_text(result.operation));
    }
    let first_data_row = usize::from(has_headers && !rows.is_empty());
    for (row, value) in rows.iter_mut().skip(first_data_row).zip(values) {
        row.push(value);
    }
    Table::new(TASK_ID, rows)
}

fn append_statistics(
    rows: &mut Vec<Vec<CellValue>>,
    summary: &StatisticsSummary,
    precision: u8,
    rounding: RoundingMode,
) {
    let entries = [
        ("count", Some(summary.count as f64)),
        ("missing_count", Some(summary.missing_count as f64)),
        ("invalid_count", Some(summary.invalid_count as f64)),
        ("minimum", summary.minimum),
        ("maximum", summary.maximum),
        ("mean", summary.mean),
        ("median", summary.median),
        ("first_quartile", summary.first_quartile),
        ("third_quartile", summary.third_quartile),
        ("variance_population", summary.variance_population),
        ("variance_sample", summary.variance_sample),
        (
            "standard_deviation_population",
            summary.standard_deviation_population,
        ),
        (
            "standard_deviation_sample",
            summary.standard_deviation_sample,
        ),
    ];
    rows.extend(entries.into_iter().map(|(name, value)| {
        summary_row(
            CellValue::from_text(name),
            number_cell(value, precision, rounding),
            CellValue::Empty,
            CellValue::Empty,
        )
    }));
    for percentile in &summary.percentiles {
        rows.push(summary_row(
            CellValue::Text(format!("percentile_{}", percentile.percentile)),
            number_cell(percentile.value, precision, rounding),
            CellValue::Empty,
            CellValue::Empty,
        ));
    }
    for mode in &summary.modes {
        rows.push(summary_row(
            CellValue::from_text("mode"),
            number_cell(Some(*mode), precision, rounding),
            CellValue::Empty,
            CellValue::Empty,
        ));
    }
    for frequency in &summary.frequency {
        rows.push(summary_row(
            CellValue::from_text("frequency"),
            number_cell(Some(frequency.value), precision, rounding),
            CellValue::Integer(frequency.count as i64),
            number_cell(Some(frequency.percentage), precision, rounding),
        ));
    }
    for outlier in &summary.outliers {
        rows.push(summary_row(
            CellValue::from_text("outlier"),
            number_cell(Some(outlier.value), precision, rounding),
            CellValue::Integer(outlier.data_row as i64),
            CellValue::Empty,
        ));
    }
}

fn summary_row(
    metric: CellValue,
    value: CellValue,
    count: CellValue,
    percentage: CellValue,
) -> Vec<CellValue> {
    vec![metric, value, count, percentage]
}

fn number_cell(value: Option<f64>, precision: u8, rounding: RoundingMode) -> CellValue {
    value.map_or(CellValue::Empty, |value| {
        CellValue::Number(round(value, precision, rounding))
    })
}

fn formula_cell(value: &FormulaValue, precision: u8, rounding: RoundingMode) -> CellValue {
    match value {
        FormulaValue::Empty => CellValue::Empty,
        FormulaValue::Number(value) => CellValue::Number(round(*value, precision, rounding)),
        FormulaValue::Text(value) => CellValue::Text(value.clone()),
        FormulaValue::Boolean(value) => CellValue::Boolean(*value),
    }
}

fn category_cell(value: &super::CategoryValue) -> CellValue {
    match value {
        super::CategoryValue::Missing => CellValue::Empty,
        super::CategoryValue::Text(value) => CellValue::Text(value.clone()),
        super::CategoryValue::Integer(value) => CellValue::Integer(*value),
        super::CategoryValue::Number(value) => CellValue::Number(*value),
        super::CategoryValue::Boolean(value) => CellValue::Boolean(*value),
    }
}

fn round(value: f64, precision: u8, rounding: RoundingMode) -> f64 {
    if rounding == RoundingMode::None {
        return value;
    }
    let factor = 10_f64.powi(i32::from(precision));
    if value.abs() > f64::MAX / factor {
        value
    } else {
        (value * factor).round() / factor
    }
}

fn protect_csv_text(table: &Table) -> Result<Table, AppError> {
    Table::new(
        TASK_ID,
        table
            .rows
            .iter()
            .map(|row| row.iter().map(protect_csv_cell).collect())
            .collect(),
    )
}

fn protect_csv_cell(value: &CellValue) -> CellValue {
    let CellValue::Text(text) = value else {
        return value.clone();
    };
    let first_significant = text
        .trim_start_matches(|character: char| {
            character.is_whitespace() || character.is_control() || character == '\u{feff}'
        })
        .chars()
        .next();
    if first_significant.is_some_and(|character| matches!(character, '=' | '+' | '-' | '@'))
        || text
            .chars()
            .next()
            .is_some_and(|character| matches!(character, '\t' | '\r'))
    {
        CellValue::Text(format!("'{text}"))
    } else {
        value.clone()
    }
}

fn output_error(parameter: &str, detail: &str) -> AppError {
    AppError::InvalidParameters {
        parameter: parameter.to_owned(),
        detail: format!("{TASK_ID}: {detail}"),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::{
        build_output_table, read_preview, write_output, OutputConfig, OutputFormat, OutputMode,
        RoundingMode,
    };
    use crate::engines::{
        spreadsheet_calculator::{CalculationOutput, CalculationValues},
        tabular::{CellValue, Table},
    };

    fn result(values: CalculationValues) -> CalculationOutput {
        CalculationOutput {
            operation: "sum",
            worksheet: "Sheet1".to_owned(),
            input_rows: 1,
            processed_rows: 1,
            values,
            header_issues: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn output_file(extension: &str) -> PathBuf {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        std::env::temp_dir().join(format!(
            "filework-calculator-output-{}-{}.{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed),
            extension
        ))
    }

    #[test]
    fn appends_rowwise_results_without_discarding_input_cells() {
        let source = Table::new(
            "test",
            vec![
                vec![CellValue::from_text("Amount")],
                vec![CellValue::Number(1.25)],
                vec![CellValue::Number(2.5)],
            ],
        )
        .expect("source table should be valid");
        let result = result(CalculationValues::Rows(vec![Some(3.75), Some(7.5)]));
        let output = build_output_table(
            &source,
            true,
            &result,
            &OutputConfig {
                mode: OutputMode::Transformed,
                ..OutputConfig::default()
            },
        )
        .expect("transformed output should be built");

        assert_eq!(output.rows.len(), 3);
        assert_eq!(output.rows[0].len(), 2);
        assert_eq!(output.rows[1][0], CellValue::Number(1.25));
        assert_eq!(output.rows[1][1], CellValue::Number(3.75));
    }

    #[test]
    fn rounding_mode_none_preserves_full_numeric_precision() {
        let result = result(CalculationValues::Scalar(Some(1.23456)));
        let output = build_output_table(
            &Table::new("test", vec![vec![CellValue::from_text("value")]])
                .expect("source table should be valid"),
            true,
            &result,
            &OutputConfig {
                numeric_precision: 2,
                rounding: RoundingMode::None,
                ..OutputConfig::default()
            },
        )
        .expect("summary output should be built");

        assert_eq!(output.rows[1][1], CellValue::Number(1.23456));
    }

    #[test]
    fn prefixes_formula_like_text_in_csv_but_not_numeric_cells() {
        let path = output_file("csv");
        let table = Table::new(
            "test",
            vec![vec![
                CellValue::from_text("=SUM(A1:A2)"),
                CellValue::from_text("  @cmd"),
                CellValue::from_text("\u{feff}=1+1"),
                CellValue::Number(-2.5),
            ]],
        )
        .expect("CSV table should be valid");
        write_output(&path, "Sheet1", &table, OutputFormat::Csv)
            .expect("CSV output should be written");
        let contents = fs::read_to_string(&path).expect("CSV output should be readable");
        let _ = fs::remove_file(path);

        assert_eq!(contents, "'=SUM(A1:A2),'  @cmd,'\u{feff}=1+1,-2.5\n");
    }

    #[test]
    fn writes_readable_xlsx_results_as_data_cells() {
        let path = output_file("xlsx");
        let table = Table::new(
            "test",
            vec![
                vec![CellValue::from_text("value")],
                vec![CellValue::from_text("=SUM(A1:A2)")],
            ],
        )
        .expect("XLSX table should be valid");

        write_output(&path, "Sheet1", &table, OutputFormat::Xlsx)
            .expect("XLSX output should be written");
        let output =
            read_preview(&path, OutputFormat::Xlsx).expect("XLSX output should be readable");
        let _ = fs::remove_file(path);

        assert_eq!(output.rows[1][0], CellValue::from_text("=SUM(A1:A2)"));
    }
}
