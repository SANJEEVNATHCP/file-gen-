#![allow(dead_code)]

use std::{
    collections::BTreeMap,
    fmt,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    engines::tabular::{CellValue, Table},
    error::AppError,
};

use super::reader::Worksheet;

const TASK_ID: &str = "spreadsheet.calculator";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ColumnReference {
    Name(String),
    Index(usize),
}

impl ColumnReference {
    pub fn index(index: usize) -> Self {
        Self::Index(index)
    }

    pub fn name(name: impl Into<String>) -> Self {
        Self::Name(name.into())
    }

    pub fn is_valid(&self) -> bool {
        match self {
            Self::Index(index) => *index > 0,
            Self::Name(name) => !name.trim().is_empty(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum WorksheetReference {
    First,
    Name(String),
    Index(usize),
}

pub fn parse_worksheet_reference(raw: &str) -> Result<WorksheetReference, FoundationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(FoundationError::InvalidWorksheetReference {
            detail: "worksheet reference must not be blank".to_owned(),
        });
    }
    if trimmed.chars().all(|character| character.is_ascii_digit()) {
        let index =
            trimmed
                .parse::<usize>()
                .map_err(|_| FoundationError::InvalidWorksheetReference {
                    detail: "worksheet index is too large".to_owned(),
                })?;
        return nonzero_worksheet_index(index).map(WorksheetReference::Index);
    }
    if let Some(rest) = trimmed
        .strip_prefix('-')
        .or_else(|| trimmed.strip_prefix('+'))
    {
        if !rest.is_empty() && rest.chars().all(|character| character.is_ascii_digit()) {
            return Err(FoundationError::InvalidWorksheetReference {
                detail: "worksheet index is one-based and must be positive".to_owned(),
            });
        }
    }
    Ok(WorksheetReference::Name(trimmed.to_owned()))
}

pub fn resolve_worksheet<'a>(
    worksheets: &'a [Worksheet],
    reference: &WorksheetReference,
) -> Result<&'a Worksheet, FoundationError> {
    match reference {
        WorksheetReference::First => {
            worksheets
                .first()
                .ok_or_else(|| FoundationError::MissingWorksheet {
                    reference: "first".to_owned(),
                })
        }
        WorksheetReference::Name(name) => {
            if name.trim().is_empty() {
                return Err(FoundationError::InvalidWorksheetReference {
                    detail: "worksheet name must not be blank".to_owned(),
                });
            }
            worksheets
                .iter()
                .find(|worksheet| worksheet.name == *name)
                .ok_or_else(|| FoundationError::MissingWorksheet {
                    reference: name.clone(),
                })
        }
        WorksheetReference::Index(index) => {
            let zero_based = nonzero_worksheet_index(*index)? - 1;
            worksheets
                .get(zero_based)
                .ok_or_else(|| FoundationError::MissingWorksheet {
                    reference: index.to_string(),
                })
        }
    }
}

fn nonzero_worksheet_index(index: usize) -> Result<usize, FoundationError> {
    if index == 0 {
        return Err(FoundationError::InvalidWorksheetReference {
            detail: "worksheet index is one-based and must be greater than zero".to_owned(),
        });
    }
    Ok(index)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CellMissingPolicy {
    Skip,
    AsZero,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CellInvalidPolicy {
    Skip,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CellNumericPolicy {
    pub missing: CellMissingPolicy,
    pub invalid: CellInvalidPolicy,
}

impl Default for CellNumericPolicy {
    fn default() -> Self {
        Self {
            missing: CellMissingPolicy::Skip,
            invalid: CellInvalidPolicy::Error,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrecisionPolicy {
    pub decimal_places: u8,
}

impl Default for PrecisionPolicy {
    fn default() -> Self {
        Self { decimal_places: 2 }
    }
}

impl PrecisionPolicy {
    pub fn new(decimal_places: u8) -> Result<Self, FoundationError> {
        let policy = Self { decimal_places };
        policy.validate()?;
        Ok(policy)
    }

    pub fn validate(&self) -> Result<(), FoundationError> {
        if self.decimal_places > 15 {
            return Err(FoundationError::InvalidPrecision {
                detail: "must be between 0 and 15".to_owned(),
            });
        }
        Ok(())
    }

    pub fn round(&self, value: f64) -> Result<f64, FoundationError> {
        self.validate()?;
        if !value.is_finite() {
            return Err(FoundationError::NumericOverflow {
                detail: "cannot round a non-finite value".to_owned(),
            });
        }
        let factor = 10_f64.powi(i32::from(self.decimal_places));
        let rounded = (value * factor).round() / factor;
        if !rounded.is_finite() {
            return Err(FoundationError::NumericOverflow {
                detail: "rounding produced a non-finite value".to_owned(),
            });
        }
        Ok(rounded)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum NumericCell {
    Value(f64),
    Missing,
    NonFinite(String),
    Invalid(String),
}

pub(crate) fn convert_numeric(cell: &CellValue) -> NumericCell {
    match cell {
        CellValue::Empty => NumericCell::Missing,
        CellValue::Integer(value) => NumericCell::Value(*value as f64),
        CellValue::Number(value) if value.is_finite() => NumericCell::Value(*value),
        CellValue::Number(_) => NumericCell::NonFinite(cell.as_text()),
        CellValue::Boolean(_) => NumericCell::Invalid(cell.as_text()),
        CellValue::Text(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return NumericCell::Missing;
            }
            match trimmed.parse::<f64>() {
                Ok(value) if value.is_finite() => NumericCell::Value(value),
                Ok(_) => NumericCell::NonFinite(trimmed.to_owned()),
                Err(_) => NumericCell::Invalid(text.clone()),
            }
        }
    }
}

pub(crate) fn numeric_value(
    cell: &CellValue,
    row: usize,
    column: &str,
    policy: CellNumericPolicy,
) -> Result<Option<f64>, FoundationError> {
    apply_numeric_policy(convert_numeric(cell), row, column, policy)
}

fn apply_numeric_policy(
    cell: NumericCell,
    row: usize,
    column: &str,
    policy: CellNumericPolicy,
) -> Result<Option<f64>, FoundationError> {
    match cell {
        NumericCell::Value(value) => Ok(Some(value)),
        NumericCell::Missing => match policy.missing {
            CellMissingPolicy::Skip => Ok(None),
            CellMissingPolicy::AsZero => Ok(Some(0.0)),
            CellMissingPolicy::Error => Err(FoundationError::MissingNumericValue {
                row,
                column: column.to_owned(),
            }),
        },
        NumericCell::NonFinite(_) => match policy.invalid {
            CellInvalidPolicy::Skip => Ok(None),
            CellInvalidPolicy::Error => Err(FoundationError::NonFiniteNumber {
                row,
                column: column.to_owned(),
            }),
        },
        NumericCell::Invalid(value) => match policy.invalid {
            CellInvalidPolicy::Skip => Ok(None),
            CellInvalidPolicy::Error => Err(FoundationError::InvalidNumericValue {
                row,
                column: column.to_owned(),
                value,
            }),
        },
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NumericColumn {
    pub name: String,
    pub values: Vec<Option<f64>>,
    pub missing_count: usize,
    pub invalid_count: usize,
    pub non_finite_count: usize,
}

impl NumericColumn {
    pub fn processed_count(&self) -> usize {
        self.values.iter().filter(|value| value.is_some()).count()
    }

    pub fn skipped_count(&self) -> usize {
        self.values.len() - self.processed_count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeaderIssueKind {
    Blank,
    Duplicate,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeaderIssueDetail {
    pub kind: HeaderIssueKind,
    pub column_index: usize,
    pub header: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeaderAudit {
    pub has_headers: bool,
    pub headers: Vec<Option<String>>,
    pub issues: Vec<HeaderIssueDetail>,
}

impl HeaderAudit {
    pub fn is_clean(&self) -> bool {
        self.issues.is_empty()
    }

    pub fn name(&self, zero_based_column: usize) -> Option<&str> {
        self.headers
            .get(zero_based_column)
            .and_then(|header| header.as_deref())
    }

    pub fn indexes_for(&self, name: &str) -> Vec<usize> {
        self.headers
            .iter()
            .enumerate()
            .filter(|(_, header)| header.as_deref() == Some(name))
            .map(|(index, _)| index)
            .collect()
    }

    pub fn warnings(&self) -> Vec<CalculationWarning> {
        self.issues
            .iter()
            .map(|issue| {
                let message = match issue.kind {
                    HeaderIssueKind::Blank => format!(
                        "column {} has a blank header; use its one-based index",
                        issue.column_index
                    ),
                    HeaderIssueKind::Duplicate => format!(
                        "header {:?} is duplicated at column {}",
                        issue.header.as_deref().unwrap_or_default(),
                        issue.column_index
                    ),
                };
                let code = match issue.kind {
                    HeaderIssueKind::Blank => WarningCode::BlankHeader,
                    HeaderIssueKind::Duplicate => WarningCode::DuplicateHeader,
                };
                CalculationWarning::new(code, message).at_column(issue.column_index.to_string())
            })
            .collect()
    }
}

pub(crate) fn audit_headers(table: &Table, has_headers: bool) -> HeaderAudit {
    if !has_headers || table.rows.is_empty() {
        return HeaderAudit {
            has_headers,
            headers: vec![None; table.width()],
            issues: Vec::new(),
        };
    }

    let mut headers = Vec::with_capacity(table.width());
    let mut issues = Vec::new();
    let mut seen: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, cell) in table.rows[0].iter().enumerate() {
        let column_index = index + 1;
        let text = cell.as_text().trim().to_owned();
        if text.is_empty() {
            issues.push(HeaderIssueDetail {
                kind: HeaderIssueKind::Blank,
                column_index,
                header: None,
            });
            headers.push(None);
        } else {
            seen.entry(text.clone()).or_default().push(column_index);
            headers.push(Some(text));
        }
    }
    for (name, column_indexes) in seen {
        if column_indexes.len() > 1 {
            for column_index in column_indexes {
                issues.push(HeaderIssueDetail {
                    kind: HeaderIssueKind::Duplicate,
                    column_index,
                    header: Some(name.clone()),
                });
            }
        }
    }
    HeaderAudit {
        has_headers,
        headers,
        issues,
    }
}

pub(crate) fn resolve_column(
    table: &Table,
    audit: &HeaderAudit,
    reference: &ColumnReference,
) -> Result<usize, FoundationError> {
    if !reference.is_valid() {
        return Err(FoundationError::InvalidColumnReference {
            detail: "column references must be a non-blank name or a one-based index".to_owned(),
        });
    }
    match reference {
        ColumnReference::Index(index) => {
            let zero_based = index - 1;
            if zero_based >= table.width() {
                return Err(FoundationError::ColumnIndexOutOfRange {
                    index: *index,
                    width: table.width(),
                });
            }
            Ok(zero_based)
        }
        ColumnReference::Name(name) => {
            if !audit.has_headers {
                return Err(FoundationError::InvalidColumnReference {
                    detail: "column names require a header row".to_owned(),
                });
            }
            let matches = audit.indexes_for(name);
            match matches.as_slice() {
                [] => Err(FoundationError::MissingColumn {
                    column: name.clone(),
                }),
                [index] => Ok(*index),
                _ => Err(FoundationError::AmbiguousColumn {
                    column: name.clone(),
                    column_indexes: matches.iter().map(|index| index + 1).collect(),
                }),
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningCode {
    EmptyDataset,
    BlankHeader,
    DuplicateHeader,
    MissingValueSkipped,
    InvalidValueSkipped,
    NonFiniteValueSkipped,
    DivisionByZeroSkipped,
    IncompleteRow,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalculationWarning {
    pub code: WarningCode,
    pub message: String,
    pub column: Option<String>,
    pub row: Option<usize>,
}

impl CalculationWarning {
    pub fn new(code: WarningCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            column: None,
            row: None,
        }
    }

    pub fn at_column(mut self, column: impl Into<String>) -> Self {
        self.column = Some(column.into());
        self
    }

    pub fn at_row(mut self, row: usize) -> Self {
        self.row = Some(row);
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum FoundationError {
    InvalidColumnReference {
        detail: String,
    },
    MissingColumn {
        column: String,
    },
    AmbiguousColumn {
        column: String,
        column_indexes: Vec<usize>,
    },
    ColumnIndexOutOfRange {
        index: usize,
        width: usize,
    },
    InvalidWorksheetReference {
        detail: String,
    },
    MissingWorksheet {
        reference: String,
    },
    BlankHeader {
        column_index: usize,
    },
    DuplicateHeader {
        name: String,
        column_indexes: Vec<usize>,
    },
    NonFiniteNumber {
        row: usize,
        column: String,
    },
    InvalidNumericValue {
        row: usize,
        column: String,
        value: String,
    },
    MissingNumericValue {
        row: usize,
        column: String,
    },
    DivisionByZero {
        row: usize,
        column: String,
    },
    ZeroTotalWeight,
    NegativeWeight {
        row: usize,
        column: String,
    },
    NumericOverflow {
        detail: String,
    },
    InvalidPrecision {
        detail: String,
    },
    EmptyDataset,
    UnsupportedOperation {
        detail: String,
    },
}

impl FoundationError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidColumnReference { .. } => "invalid_column_reference",
            Self::MissingColumn { .. } => "missing_column",
            Self::AmbiguousColumn { .. } => "ambiguous_column",
            Self::ColumnIndexOutOfRange { .. } => "column_index_out_of_range",
            Self::InvalidWorksheetReference { .. } => "invalid_worksheet_reference",
            Self::MissingWorksheet { .. } => "missing_worksheet",
            Self::BlankHeader { .. } => "blank_header",
            Self::DuplicateHeader { .. } => "duplicate_header",
            Self::NonFiniteNumber { .. } => "non_finite_number",
            Self::InvalidNumericValue { .. } => "invalid_numeric_value",
            Self::MissingNumericValue { .. } => "missing_numeric_value",
            Self::DivisionByZero { .. } => "division_by_zero",
            Self::ZeroTotalWeight => "zero_total_weight",
            Self::NegativeWeight { .. } => "negative_weight",
            Self::NumericOverflow { .. } => "numeric_overflow",
            Self::InvalidPrecision { .. } => "invalid_precision",
            Self::EmptyDataset => "empty_dataset",
            Self::UnsupportedOperation { .. } => "unsupported_operation",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::InvalidColumnReference { detail } => format!("invalid column: {detail}"),
            Self::MissingColumn { column } => format!("column {column:?} was not found"),
            Self::AmbiguousColumn {
                column,
                column_indexes,
            } => format!("column {column:?} is ambiguous at {column_indexes:?}"),
            Self::ColumnIndexOutOfRange { index, width } => {
                format!("column index {index} is outside a table with {width} columns")
            }
            Self::InvalidWorksheetReference { detail } => {
                format!("invalid worksheet reference: {detail}")
            }
            Self::MissingWorksheet { reference } => {
                format!("worksheet {reference:?} was not found")
            }
            Self::BlankHeader { column_index } => {
                format!("column {column_index} has a blank header")
            }
            Self::DuplicateHeader {
                name,
                column_indexes,
            } => {
                format!("header {name:?} is duplicated at {column_indexes:?}")
            }
            Self::NonFiniteNumber { row, column } => {
                format!("non-finite number in column {column:?} at data row {row}")
            }
            Self::InvalidNumericValue { row, column, value } => {
                format!("value {value:?} in column {column:?} at data row {row} is not numeric")
            }
            Self::MissingNumericValue { row, column } => {
                format!("numeric value is required in column {column:?} at data row {row}")
            }
            Self::DivisionByZero { row, column } => {
                format!("division by zero in column {column:?} at data row {row}")
            }
            Self::ZeroTotalWeight => "the sum of weights is zero".to_owned(),
            Self::NegativeWeight { row, column } => {
                format!("negative weight in column {column:?} at data row {row}")
            }
            Self::NumericOverflow { detail } => format!("numeric overflow: {detail}"),
            Self::InvalidPrecision { detail } => format!("invalid numeric precision: {detail}"),
            Self::EmptyDataset => "the worksheet contains no data rows".to_owned(),
            Self::UnsupportedOperation { detail } => format!("unsupported operation: {detail}"),
        }
    }
}

impl fmt::Display for FoundationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", TASK_ID, self.message())
    }
}

impl std::error::Error for FoundationError {}

impl From<FoundationError> for AppError {
    fn from(error: FoundationError) -> Self {
        let parameter = match &error {
            FoundationError::InvalidColumnReference { .. }
            | FoundationError::MissingColumn { .. }
            | FoundationError::AmbiguousColumn { .. }
            | FoundationError::ColumnIndexOutOfRange { .. } => "column",
            FoundationError::InvalidWorksheetReference { .. }
            | FoundationError::MissingWorksheet { .. } => "worksheet",
            FoundationError::BlankHeader { .. } | FoundationError::DuplicateHeader { .. } => {
                "header"
            }
            FoundationError::NonFiniteNumber { .. }
            | FoundationError::InvalidNumericValue { .. }
            | FoundationError::MissingNumericValue { .. }
            | FoundationError::DivisionByZero { .. } => "value",
            FoundationError::ZeroTotalWeight | FoundationError::NegativeWeight { .. } => "weights",
            FoundationError::NumericOverflow { .. } => "result",
            FoundationError::InvalidPrecision { .. } => "numeric_precision",
            FoundationError::EmptyDataset => "dataset",
            FoundationError::UnsupportedOperation { .. } => "operation",
        };
        AppError::InvalidParameters {
            parameter: parameter.to_owned(),
            detail: format!("{TASK_ID}: {}", error.message()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalculationRequest {
    pub operation_id: String,
    pub worksheet: WorksheetReference,
    pub has_headers: bool,
    pub columns: Vec<ColumnReference>,
    pub numeric_policy: CellNumericPolicy,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ResultCell {
    Empty,
    Text(String),
    Integer(i64),
    Number(f64),
    Boolean(bool),
}

impl From<&CellValue> for ResultCell {
    fn from(cell: &CellValue) -> Self {
        match cell {
            CellValue::Empty => Self::Empty,
            CellValue::Text(value) => Self::Text(value.clone()),
            CellValue::Integer(value) => Self::Integer(*value),
            CellValue::Number(value) => Self::Number(*value),
            CellValue::Boolean(value) => Self::Boolean(*value),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScalarResult {
    pub value: f64,
    pub column: Option<String>,
    pub unit: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NamedMetric {
    pub name: String,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SummaryResult {
    pub statistic: String,
    pub value: f64,
    pub components: Vec<NamedMetric>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransformedTableResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<ResultCell>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroupResult {
    pub key: Vec<ResultCell>,
    pub count: usize,
    pub value: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroupedTableResult {
    pub group_columns: Vec<String>,
    pub value_column: Option<String>,
    pub groups: Vec<GroupResult>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum ResultPayload {
    Scalar(ScalarResult),
    Summary(SummaryResult),
    TransformedTable(TransformedTableResult),
    GroupedTable(GroupedTableResult),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnInfo {
    pub index: usize,
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResultMetadata {
    pub has_headers: bool,
    pub columns: Vec<ColumnInfo>,
    pub header_issues: Vec<HeaderIssueDetail>,
    pub numeric_policy: CellNumericPolicy,
    pub selected_columns: Vec<ColumnInfo>,
    pub missing_value_count: usize,
    pub precision: PrecisionPolicy,
    pub extras: BTreeMap<String, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessingCounts {
    pub input_rows: usize,
    pub processed_rows: usize,
    pub skipped_rows: usize,
}

impl ProcessingCounts {
    pub fn new(
        input_rows: usize,
        processed_rows: usize,
        skipped_rows: usize,
    ) -> Result<Self, FoundationError> {
        if processed_rows.saturating_add(skipped_rows) > input_rows {
            return Err(FoundationError::InvalidColumnReference {
                detail: "processed and skipped row counts exceed the input row count".to_owned(),
            });
        }
        Ok(Self {
            input_rows,
            processed_rows,
            skipped_rows,
        })
    }

    pub fn from_options(values: &[Option<f64>]) -> Self {
        Self {
            input_rows: values.len(),
            processed_rows: values.iter().filter(|value| value.is_some()).count(),
            skipped_rows: values.iter().filter(|value| value.is_none()).count(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalculationResult {
    pub operation_id: String,
    pub worksheet: String,
    pub input_row_count: usize,
    pub processed_row_count: usize,
    pub skipped_row_count: usize,
    pub result: ResultPayload,
    pub metadata: ResultMetadata,
    pub warnings: Vec<CalculationWarning>,
    pub duration_ms: Option<u64>,
}

impl CalculationResult {
    pub fn scalar_value(&self) -> Option<f64> {
        match &self.result {
            ResultPayload::Scalar(result) => Some(result.value),
            ResultPayload::Summary(result) => Some(result.value),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OperationOutcome {
    pub payload: ResultPayload,
    pub processed_rows: usize,
    pub skipped_rows: usize,
    pub warnings: Vec<CalculationWarning>,
    pub selected_columns: Vec<ColumnInfo>,
    pub missing_value_count: usize,
}

impl OperationOutcome {
    pub fn new(payload: ResultPayload, processed_rows: usize, skipped_rows: usize) -> Self {
        Self {
            payload,
            processed_rows,
            skipped_rows,
            warnings: Vec::new(),
            selected_columns: Vec::new(),
            missing_value_count: 0,
        }
    }

    pub fn with_warning(mut self, warning: CalculationWarning) -> Self {
        self.warnings.push(warning);
        self
    }

    pub fn with_selected_columns(mut self, columns: Vec<ColumnInfo>) -> Self {
        self.selected_columns = columns;
        self
    }

    pub fn with_missing_count(mut self, count: usize) -> Self {
        self.missing_value_count = count;
        self
    }
}

pub trait CalculationOperation {
    fn id(&self) -> &'static str;

    fn required_columns(&self) -> Vec<ColumnReference> {
        Vec::new()
    }

    fn execute(&self, context: &OperationContext<'_>) -> Result<OperationOutcome, FoundationError>;
}

pub struct OperationContext<'a> {
    pub worksheet: &'a str,
    pub(crate) table: &'a Table,
    pub audit: &'a HeaderAudit,
    pub policy: CellNumericPolicy,
    pub precision: PrecisionPolicy,
    pub first_data_row: usize,
}

impl<'a> OperationContext<'a> {
    pub(crate) fn new(
        worksheet: &'a str,
        table: &'a Table,
        audit: &'a HeaderAudit,
        has_headers: bool,
        policy: CellNumericPolicy,
    ) -> Self {
        Self {
            worksheet,
            table,
            audit,
            policy,
            precision: PrecisionPolicy::default(),
            first_data_row: usize::from(has_headers && !table.rows.is_empty()),
        }
    }

    pub fn with_precision(mut self, precision: PrecisionPolicy) -> Self {
        self.precision = precision;
        self
    }

    pub fn data_row_count(&self) -> usize {
        self.table.rows.len().saturating_sub(self.first_data_row)
    }

    pub fn column(&self, reference: &ColumnReference) -> Result<usize, FoundationError> {
        resolve_column(self.table, self.audit, reference)
    }

    pub fn column_name(&self, zero_based_column: usize) -> String {
        self.audit
            .name(zero_based_column)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Column {}", zero_based_column + 1))
    }

    fn checked_column(&self, column: usize) -> Result<(), FoundationError> {
        if column >= self.table.width() {
            return Err(FoundationError::ColumnIndexOutOfRange {
                index: column + 1,
                width: self.table.width(),
            });
        }
        Ok(())
    }

    pub(crate) fn cells(&self, column: usize) -> Result<Vec<&'a CellValue>, FoundationError> {
        self.checked_column(column)?;
        Ok((self.first_data_row..self.table.rows.len())
            .map(|row| &self.table.rows[row][column])
            .collect())
    }

    pub fn numeric_column(&self, column: usize) -> Result<NumericColumn, FoundationError> {
        self.checked_column(column)?;
        let name = self.column_name(column);
        let mut values = Vec::with_capacity(self.data_row_count());
        let mut missing_count = 0;
        let mut invalid_count = 0;
        let mut non_finite_count = 0;
        for row_index in self.first_data_row..self.table.rows.len() {
            let data_row = row_index - self.first_data_row + 1;
            let converted = convert_numeric(&self.table.rows[row_index][column]);
            match &converted {
                NumericCell::Missing => missing_count += 1,
                NumericCell::Invalid(_) => invalid_count += 1,
                NumericCell::NonFinite(_) => non_finite_count += 1,
                NumericCell::Value(_) => {}
            }
            values.push(apply_numeric_policy(
                converted,
                data_row,
                &name,
                self.policy,
            )?);
        }
        Ok(NumericColumn {
            name,
            values,
            missing_count,
            invalid_count,
            non_finite_count,
        })
    }

    pub fn numeric_values(&self, column: usize) -> Result<Vec<Option<f64>>, FoundationError> {
        Ok(self.numeric_column(column)?.values)
    }

    pub fn column_info(&self, column: usize) -> Result<ColumnInfo, FoundationError> {
        self.checked_column(column)?;
        Ok(ColumnInfo {
            index: column + 1,
            name: self.audit.name(column).map(str::to_owned),
        })
    }

    pub fn metadata(&self) -> ResultMetadata {
        ResultMetadata {
            has_headers: self.audit.has_headers,
            columns: (0..self.table.width())
                .map(|index| ColumnInfo {
                    index: index + 1,
                    name: self.audit.name(index).map(str::to_owned),
                })
                .collect(),
            header_issues: self.audit.issues.clone(),
            numeric_policy: self.policy,
            selected_columns: Vec::new(),
            missing_value_count: 0,
            precision: self.precision,
            extras: BTreeMap::new(),
        }
    }

    pub fn header_warnings(&self) -> Vec<CalculationWarning> {
        self.audit.warnings()
    }

    pub fn run<O: CalculationOperation>(
        &self,
        operation: &O,
    ) -> Result<CalculationResult, FoundationError> {
        let started = Instant::now();
        for reference in operation.required_columns() {
            self.column(&reference)?;
        }

        let mut warnings = self.header_warnings();
        if self.data_row_count() == 0 {
            warnings.push(CalculationWarning::new(
                WarningCode::EmptyDataset,
                "worksheet contains no data rows",
            ));
        }

        let outcome = operation.execute(self)?;
        warnings.extend(outcome.warnings);
        let counts = ProcessingCounts::new(
            self.data_row_count(),
            outcome.processed_rows,
            outcome.skipped_rows,
        )?;
        let mut metadata = self.metadata();
        metadata.selected_columns = outcome.selected_columns.clone();
        metadata.missing_value_count = outcome.missing_value_count;

        Ok(CalculationResult {
            operation_id: operation.id().to_owned(),
            worksheet: self.worksheet.to_owned(),
            input_row_count: counts.input_rows,
            processed_row_count: counts.processed_rows,
            skipped_row_count: counts.skipped_rows,
            result: outcome.payload,
            metadata,
            warnings,
            duration_ms: u64::try_from(Duration::from(started.elapsed()).as_millis()).ok(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        audit_headers, convert_numeric, numeric_value, parse_worksheet_reference, resolve_column,
        resolve_worksheet, CalculationOperation, CalculationResult, CalculationWarning,
        CellInvalidPolicy, CellMissingPolicy, CellNumericPolicy, ColumnInfo, ColumnReference,
        FoundationError, GroupResult, GroupedTableResult, HeaderIssueKind, NumericCell,
        OperationContext, OperationOutcome, ProcessingCounts, ResultCell, ResultMetadata,
        ResultPayload, ScalarResult, SummaryResult, TransformedTableResult, WarningCode,
        WorksheetReference, TASK_ID,
    };
    use crate::engines::{
        spreadsheet_calculator::reader::Worksheet,
        tabular::{CellValue, Table},
    };

    fn table(headers: &[&str], rows: &[&[&str]]) -> Table {
        let mut all = vec![headers
            .iter()
            .map(|header| CellValue::from_text(header))
            .collect::<Vec<_>>()];
        for row in rows {
            all.push(
                row.iter()
                    .map(|value| CellValue::from_text(value))
                    .collect::<Vec<_>>(),
            );
        }
        Table::new(TASK_ID, all).expect("fixture table should be valid")
    }

    struct CountRows;

    impl CalculationOperation for CountRows {
        fn id(&self) -> &'static str {
            "count_rows"
        }

        fn execute(
            &self,
            context: &OperationContext<'_>,
        ) -> Result<OperationOutcome, FoundationError> {
            let rows = context.data_row_count();
            Ok(OperationOutcome::new(
                ResultPayload::Scalar(ScalarResult {
                    value: rows as f64,
                    column: None,
                    unit: Some("rows".to_owned()),
                }),
                rows,
                0,
            ))
        }
    }

    struct SumColumn(ColumnReference);

    impl CalculationOperation for SumColumn {
        fn id(&self) -> &'static str {
            "sum"
        }

        fn required_columns(&self) -> Vec<ColumnReference> {
            vec![self.0.clone()]
        }

        fn execute(
            &self,
            context: &OperationContext<'_>,
        ) -> Result<OperationOutcome, FoundationError> {
            let column = context.column(&self.0)?;
            let values = context.numeric_values(column)?;
            let processed = values.iter().flatten().count();
            let skipped = values.len() - processed;
            let sum = values.into_iter().flatten().sum();
            let outcome = OperationOutcome::new(
                ResultPayload::Scalar(ScalarResult {
                    value: sum,
                    column: Some(context.column_name(column)),
                    unit: None,
                }),
                processed,
                skipped,
            );
            if skipped > 0 {
                return Ok(outcome.with_warning(CalculationWarning::new(
                    WarningCode::InvalidValueSkipped,
                    "non-numeric values were skipped",
                )));
            }
            Ok(outcome)
        }
    }

    #[test]
    fn converts_integer_and_number_cells() {
        assert_eq!(
            convert_numeric(&CellValue::Integer(42)),
            NumericCell::Value(42.0)
        );
        assert_eq!(
            convert_numeric(&CellValue::Number(2.5)),
            NumericCell::Value(2.5)
        );
        assert_eq!(
            convert_numeric(&CellValue::Integer(-7)),
            NumericCell::Value(-7.0)
        );
    }

    #[test]
    fn converts_numeric_strings_and_strips_whitespace() {
        assert_eq!(
            convert_numeric(&CellValue::from_text("12.5")),
            NumericCell::Value(12.5)
        );
        assert_eq!(
            convert_numeric(&CellValue::from_text(" 7 ")),
            NumericCell::Value(7.0)
        );
        assert_eq!(
            convert_numeric(&CellValue::Number(3.0)),
            NumericCell::Value(3.0)
        );
    }

    #[test]
    fn treats_empty_and_whitespace_values_as_missing() {
        assert_eq!(convert_numeric(&CellValue::Empty), NumericCell::Missing);
        assert_eq!(
            convert_numeric(&CellValue::from_text("   ")),
            NumericCell::Missing
        );
    }

    #[test]
    fn rejects_invalid_numeric_strings() {
        assert!(matches!(
            convert_numeric(&CellValue::from_text("abc")),
            NumericCell::Invalid(value) if value == "abc"
        ));
        assert!(matches!(
            convert_numeric(&CellValue::Boolean(true)),
            NumericCell::Invalid(_)
        ));
    }

    #[test]
    fn rejects_nan_and_infinity_from_cells_and_strings() {
        assert!(matches!(
            convert_numeric(&CellValue::Number(f64::NAN)),
            NumericCell::NonFinite(_)
        ));
        assert!(matches!(
            convert_numeric(&CellValue::Number(f64::INFINITY)),
            NumericCell::NonFinite(_)
        ));
        assert!(matches!(
            convert_numeric(&CellValue::from_text("NaN")),
            NumericCell::NonFinite(_)
        ));
        assert!(matches!(
            convert_numeric(&CellValue::from_text("inf")),
            NumericCell::NonFinite(_)
        ));

        let strict = CellNumericPolicy::default();
        assert!(numeric_value(&CellValue::Number(f64::NAN), 1, "Amount", strict).is_err());
        assert!(numeric_value(&CellValue::from_text("abc"), 1, "Amount", strict).is_err());
    }

    #[test]
    fn missing_value_policy_controls_skips_zero_and_errors() {
        let skip = CellNumericPolicy {
            missing: CellMissingPolicy::Skip,
            invalid: CellInvalidPolicy::Skip,
        };
        assert_eq!(
            numeric_value(&CellValue::Empty, 1, "Amount", skip),
            Ok(None)
        );

        let as_zero = CellNumericPolicy {
            missing: CellMissingPolicy::AsZero,
            invalid: CellInvalidPolicy::Skip,
        };
        assert_eq!(
            numeric_value(&CellValue::Empty, 1, "Amount", as_zero),
            Ok(Some(0.0))
        );

        let error = CellNumericPolicy {
            missing: CellMissingPolicy::Error,
            invalid: CellInvalidPolicy::Skip,
        };
        assert!(numeric_value(&CellValue::Empty, 1, "Amount", error).is_err());
    }

    #[test]
    fn reports_duplicate_and_blank_headers() {
        let fixture = table(&["Amount", "Amount", ""], &[]);
        let audit = audit_headers(&fixture, true);

        assert_eq!(
            audit
                .issues
                .iter()
                .filter(|issue| issue.kind == HeaderIssueKind::Blank)
                .count(),
            1
        );
        assert_eq!(
            audit
                .issues
                .iter()
                .filter(|issue| issue.kind == HeaderIssueKind::Duplicate)
                .count(),
            2
        );
        assert!(audit.issues.iter().all(|issue| issue.column_index >= 1));
        assert!(!audit.is_clean());
    }

    #[test]
    fn resolves_columns_by_name_and_one_based_index() {
        let fixture = table(&["Department", "Salary"], &[&["IT", "10"]]);
        let audit = audit_headers(&fixture, true);

        assert_eq!(
            resolve_column(&fixture, &audit, &ColumnReference::name("Salary")),
            Ok(1)
        );
        assert_eq!(
            resolve_column(&fixture, &audit, &ColumnReference::index(2)),
            Ok(1)
        );
        assert!(resolve_column(&fixture, &audit, &ColumnReference::index(0)).is_err());
        assert!(resolve_column(&fixture, &audit, &ColumnReference::index(3)).is_err());
    }

    #[test]
    fn rejects_missing_ambiguous_and_headerless_columns() {
        let fixture = table(&["A", "A"], &[]);
        let audit = audit_headers(&fixture, true);

        assert!(matches!(
            resolve_column(&fixture, &audit, &ColumnReference::name("Missing")),
            Err(FoundationError::MissingColumn { .. })
        ));
        assert!(matches!(
            resolve_column(&fixture, &audit, &ColumnReference::name("A")),
            Err(FoundationError::AmbiguousColumn { .. })
        ));
        let headerless = audit_headers(&fixture, false);
        assert!(resolve_column(&fixture, &headerless, &ColumnReference::name("A")).is_err());
    }

    #[test]
    fn parses_and_validates_worksheet_references() {
        assert_eq!(
            parse_worksheet_reference(" Sales "),
            Ok(WorksheetReference::Name("Sales".to_owned()))
        );
        assert_eq!(
            parse_worksheet_reference("2"),
            Ok(WorksheetReference::Index(2))
        );
        assert!(parse_worksheet_reference("").is_err());
        assert!(parse_worksheet_reference("0").is_err());
        assert!(parse_worksheet_reference("-1").is_err());
    }

    #[test]
    fn resolves_worksheets_by_name_index_and_default() {
        let fixture = table(&["Amount"], &[&["1"]]);
        let worksheets = vec![
            Worksheet {
                name: "First".to_owned(),
                table: fixture.clone(),
            },
            Worksheet {
                name: "Second".to_owned(),
                table: fixture,
            },
        ];

        assert_eq!(
            resolve_worksheet(&worksheets, &WorksheetReference::First)
                .map(|item| item.name.as_str()),
            Ok("First")
        );
        assert!(
            resolve_worksheet(&worksheets, &WorksheetReference::Name("Second".to_owned())).is_ok()
        );
        assert!(matches!(
            resolve_worksheet(&worksheets, &WorksheetReference::Name("Missing".to_owned())),
            Err(FoundationError::MissingWorksheet { .. })
        ));
        assert!(matches!(
            resolve_worksheet(&worksheets, &WorksheetReference::Index(9)),
            Err(FoundationError::MissingWorksheet { .. })
        ));
    }

    #[test]
    fn handles_empty_datasets_with_structured_warning() {
        let fixture = table(&["Amount"], &[]);
        let audit = audit_headers(&fixture, true);
        let context = OperationContext::new(
            "Sheet1",
            &fixture,
            &audit,
            true,
            CellNumericPolicy::default(),
        );

        let result = context.run(&CountRows).expect("empty dataset should run");
        assert_eq!(result.input_row_count, 0);
        assert_eq!(result.processed_row_count, 0);
        assert_eq!(result.skipped_row_count, 0);
        assert!(result
            .warnings
            .iter()
            .any(|warning| warning.code == WarningCode::EmptyDataset));
    }

    #[test]
    fn builds_a_complete_calculation_result() {
        let fixture = table(
            &["Department", "Amount"],
            &[&["IT", "10"], &["HR", "oops"], &["IT", ""]],
        );
        let audit = audit_headers(&fixture, true);
        let policy = CellNumericPolicy {
            missing: CellMissingPolicy::Skip,
            invalid: CellInvalidPolicy::Skip,
        };
        let context = OperationContext::new("Sheet1", &fixture, &audit, true, policy);

        let result = context
            .run(&SumColumn(ColumnReference::name("Amount")))
            .expect("sum operation should succeed");

        assert_eq!(result.operation_id, "sum");
        assert_eq!(result.worksheet, "Sheet1");
        assert_eq!(result.input_row_count, 3);
        assert_eq!(result.processed_row_count, 1);
        assert_eq!(result.skipped_row_count, 2);
        assert_eq!(result.scalar_value(), Some(10.0));
        assert_eq!(result.duration_ms.is_some(), true);
        assert_eq!(result.metadata.columns.len(), 2);
        assert!(result
            .warnings
            .iter()
            .any(|warning| warning.code == WarningCode::InvalidValueSkipped));

        let json = serde_json::to_value(&result).expect("result should serialize");
        assert_eq!(json["operation_id"], "sum");
        assert_eq!(json["skipped_row_count"], 2);
        assert_eq!(json["result"]["type"], "scalar");
    }

    #[test]
    fn supports_all_result_shapes_and_rejects_bad_counts() {
        let cells = vec![ResultCell::Text("IT".to_owned()), ResultCell::Integer(10)];
        let payloads = vec![
            ResultPayload::Scalar(ScalarResult {
                value: 1.0,
                column: None,
                unit: None,
            }),
            ResultPayload::Summary(SummaryResult {
                statistic: "mean".to_owned(),
                value: 1.0,
                components: vec![],
            }),
            ResultPayload::TransformedTable(TransformedTableResult {
                columns: vec!["Name".to_owned()],
                rows: vec![cells.clone()],
            }),
            ResultPayload::GroupedTable(GroupedTableResult {
                group_columns: vec!["Name".to_owned()],
                value_column: None,
                groups: vec![GroupResult {
                    key: cells,
                    count: 1,
                    value: Some(10.0),
                }],
            }),
        ];

        for payload in payloads {
            let json = serde_json::to_value(&payload).expect("payload should serialize");
            assert!(json.get("type").is_some());
        }

        let metadata = ResultMetadata {
            has_headers: true,
            columns: vec![ColumnInfo {
                index: 1,
                name: Some("Amount".to_owned()),
            }],
            header_issues: vec![],
            numeric_policy: CellNumericPolicy::default(),
            selected_columns: vec![],
            missing_value_count: 0,
            precision: crate::engines::spreadsheet_calculator::foundation::PrecisionPolicy::default(
            ),
            extras: std::collections::BTreeMap::new(),
        };
        let result = CalculationResult {
            operation_id: "test".to_owned(),
            worksheet: "Sheet1".to_owned(),
            input_row_count: 1,
            processed_row_count: 1,
            skipped_row_count: 0,
            result: ResultPayload::Scalar(ScalarResult {
                value: 1.0,
                column: None,
                unit: None,
            }),
            metadata,
            warnings: vec![],
            duration_ms: None,
        };
        assert_eq!(serde_json::to_value(&result).is_ok(), true);

        assert!(ProcessingCounts::new(1, 2, 0).is_err());
        assert_eq!(
            ProcessingCounts::from_options(&[Some(1.0), None]).input_rows,
            2
        );
    }
}
