use crate::{
    engines::{
        spreadsheet_calculator::{
            foundation::{
                audit_headers, CalculationOperation, CalculationResult, CalculationWarning,
                CellNumericPolicy, ColumnInfo, ColumnReference, FoundationError, NumericColumn,
                OperationContext, OperationOutcome, PrecisionPolicy, ResultCell, ResultPayload,
                ScalarResult, TransformedTableResult, WarningCode, WorksheetReference,
            },
            reader::SpreadsheetInput,
        },
        tabular::{CellValue, Table},
    },
    error::AppError,
};
use serde::{Deserialize, Serialize};

const TASK_ID: &str = "spreadsheet.calculator";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MissingValuePolicy {
    Skip,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvalidValuePolicy {
    Skip,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NumericPolicy {
    pub missing: MissingValuePolicy,
    pub invalid: InvalidValuePolicy,
    pub division_by_zero: DivisionByZeroPolicy,
}

impl Default for NumericPolicy {
    fn default() -> Self {
        Self {
            missing: MissingValuePolicy::Skip,
            invalid: InvalidValuePolicy::Error,
            division_by_zero: DivisionByZeroPolicy::Error,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AggregateMetric {
    Sum,
    Average,
    Minimum,
    Maximum,
    CountNumeric,
    CountNonEmpty,
    VariancePopulation,
    VarianceSample,
    StandardDeviationPopulation,
    StandardDeviationSample,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AggregateResult {
    pub value: Option<f64>,
    pub processed_values: usize,
    pub skipped_values: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairwiseMetric {
    Difference,
    Multiplication,
    Division,
    Percentage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RankOrder {
    Ascending,
    Descending,
}

pub fn aggregate(
    values: &[&CellValue],
    metric: AggregateMetric,
    policy: NumericPolicy,
) -> Result<AggregateResult, AppError> {
    if metric == AggregateMetric::CountNonEmpty {
        let count = values.iter().filter(|value| !value.is_empty()).count();
        return Ok(AggregateResult {
            value: Some(count as f64),
            processed_values: count,
            skipped_values: values.len() - count,
        });
    }

    let mut numbers = Vec::with_capacity(values.len());
    let mut skipped_values = 0;
    for (index, value) in values.iter().enumerate() {
        match numeric_value(value, index + 1, policy)? {
            Some(number) => numbers.push(number),
            None => skipped_values += 1,
        }
    }

    let value = match metric {
        AggregateMetric::Sum => Some(finite_or_error(numbers.iter().sum())?),
        AggregateMetric::Average => average(&numbers),
        AggregateMetric::Minimum => numbers.iter().copied().reduce(f64::min),
        AggregateMetric::Maximum => numbers.iter().copied().reduce(f64::max),
        AggregateMetric::CountNumeric => Some(numbers.len() as f64),
        AggregateMetric::VariancePopulation => variance(&numbers, false),
        AggregateMetric::VarianceSample => variance(&numbers, true),
        AggregateMetric::StandardDeviationPopulation => variance(&numbers, false).map(f64::sqrt),
        AggregateMetric::StandardDeviationSample => variance(&numbers, true).map(f64::sqrt),
        AggregateMetric::CountNonEmpty => unreachable!(),
    };

    if value.is_some_and(|number| !number.is_finite()) {
        return Err(calculation_error(
            "result",
            "operation produced a non-finite numeric result",
        ));
    }
    Ok(AggregateResult {
        value,
        processed_values: numbers.len(),
        skipped_values,
    })
}

pub fn pairwise(
    left: &[&CellValue],
    right: &[&CellValue],
    metric: PairwiseMetric,
    policy: NumericPolicy,
) -> Result<Vec<Option<f64>>, AppError> {
    if left.len() != right.len() {
        return Err(calculation_error(
            "columns",
            "selected columns must have the same number of rows",
        ));
    }

    left.iter()
        .zip(right)
        .enumerate()
        .map(|(index, (left, right))| {
            let row = index + 1;
            let (Some(left), Some(right)) = (
                numeric_value(left, row, policy)?,
                numeric_value(right, row, policy)?,
            ) else {
                return Ok(None);
            };
            let result = match metric {
                PairwiseMetric::Difference => left - right,
                PairwiseMetric::Multiplication => left * right,
                PairwiseMetric::Division => {
                    if right == 0.0 {
                        return zero_denominator("division by zero", row, policy);
                    }
                    left / right
                }
                PairwiseMetric::Percentage => {
                    if right == 0.0 {
                        return zero_denominator("percentage denominator is zero", row, policy);
                    }
                    (left / right) * 100.0
                }
            };
            finite_or_error(result).map(Some)
        })
        .collect()
}

pub fn running_total(
    values: &[&CellValue],
    policy: NumericPolicy,
) -> Result<Vec<Option<f64>>, AppError> {
    let mut total = 0.0;
    values
        .iter()
        .enumerate()
        .map(
            |(index, value)| match numeric_value(value, index + 1, policy)? {
                Some(number) => {
                    total = finite_or_error(total + number)?;
                    Ok(Some(total))
                }
                None => Ok(None),
            },
        )
        .collect()
}

pub fn rank(
    values: &[&CellValue],
    order: RankOrder,
    policy: NumericPolicy,
) -> Result<Vec<Option<usize>>, AppError> {
    let mut ranked = Vec::with_capacity(values.len());
    let mut result = vec![None; values.len()];
    for (index, value) in values.iter().enumerate() {
        if let Some(number) = numeric_value(value, index + 1, policy)? {
            ranked.push((index, number));
        }
    }
    ranked.sort_by(|left, right| {
        let ordering = left.1.total_cmp(&right.1);
        match order {
            RankOrder::Ascending => ordering,
            RankOrder::Descending => ordering.reverse(),
        }
        .then_with(|| left.0.cmp(&right.0))
    });

    let mut previous_value = None;
    let mut current_rank = 0;
    for (position, (row_index, value)) in ranked.into_iter().enumerate() {
        if previous_value != Some(value) {
            current_rank = position + 1;
            previous_value = Some(value);
        }
        result[row_index] = Some(current_rank);
    }
    Ok(result)
}

pub fn weighted_average(
    values: &[&CellValue],
    weights: &[&CellValue],
    policy: NumericPolicy,
) -> Result<AggregateResult, AppError> {
    if values.len() != weights.len() {
        return Err(calculation_error(
            "columns",
            "value and weight columns must have the same number of rows",
        ));
    }

    let mut weighted_sum = 0.0;
    let mut weight_sum = 0.0;
    let mut processed_values = 0;
    let mut skipped_values = 0;
    for (index, (value, weight)) in values.iter().zip(weights).enumerate() {
        let row = index + 1;
        let value = numeric_value(value, row, policy)?;
        let weight = numeric_value(weight, row, policy)?;
        match (value, weight) {
            (Some(value), Some(weight)) => {
                if weight < 0.0 {
                    return Err(calculation_error(
                        "weights",
                        &format!("negative weight at data row {row}"),
                    ));
                }
                weighted_sum = finite_or_error(weighted_sum + value * weight)?;
                weight_sum = finite_or_error(weight_sum + weight)?;
                processed_values += 1;
            }
            _ => skipped_values += 1,
        }
    }

    let result = if processed_values == 0 {
        None
    } else if weight_sum == 0.0 {
        return Err(calculation_error("weights", "sum of weights is zero"));
    } else {
        Some(finite_or_error(weighted_sum / weight_sum)?)
    };

    Ok(AggregateResult {
        value: result,
        processed_values,
        skipped_values,
    })
}

pub(super) fn numeric_value(
    value: &CellValue,
    row: usize,
    policy: NumericPolicy,
) -> Result<Option<f64>, AppError> {
    if value.is_empty() {
        return match policy.missing {
            MissingValuePolicy::Skip => Ok(None),
            MissingValuePolicy::Error => Err(calculation_error(
                "values",
                &format!("missing value at data row {row}"),
            )),
        };
    }

    let number = match value {
        CellValue::Integer(value) => Some(*value as f64),
        CellValue::Number(value) => Some(*value),
        CellValue::Text(value) => value.trim().parse::<f64>().ok(),
        CellValue::Empty | CellValue::Boolean(_) => None,
    };
    match number.filter(|number| number.is_finite()) {
        Some(number) => Ok(Some(number)),
        None => match policy.invalid {
            InvalidValuePolicy::Skip => Ok(None),
            InvalidValuePolicy::Error => Err(calculation_error(
                "values",
                &format!("invalid numeric value at data row {row}"),
            )),
        },
    }
}

pub(super) fn average(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut mean = 0.0;
    for (index, value) in values.iter().enumerate() {
        let count = (index + 1) as f64;
        mean = mean * ((count - 1.0) / count) + value / count;
    }
    Some(mean)
}

pub(super) fn variance(values: &[f64], sample: bool) -> Option<f64> {
    if values.is_empty() || (sample && values.len() < 2) {
        return None;
    }

    let mut count = 0.0;
    let mut mean = 0.0;
    let mut sum_squared_deviation = 0.0;
    for value in values {
        count += 1.0;
        let delta = value - mean;
        mean += delta / count;
        sum_squared_deviation += delta * (value - mean);
    }
    let divisor = if sample { count - 1.0 } else { count };
    Some(sum_squared_deviation.max(0.0) / divisor)
}

fn zero_denominator(
    detail: &str,
    row: usize,
    policy: NumericPolicy,
) -> Result<Option<f64>, AppError> {
    match policy.division_by_zero {
        DivisionByZeroPolicy::Error => Err(calculation_error(
            "columns",
            &format!("{detail} at data row {row}"),
        )),
        DivisionByZeroPolicy::Warn => Ok(None),
    }
}

fn finite_or_error(value: f64) -> Result<f64, AppError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(calculation_error(
            "result",
            "operation produced a non-finite numeric result",
        ))
    }
}

fn calculation_error(parameter: &str, detail: &str) -> AppError {
    AppError::InvalidParameters {
        parameter: parameter.to_owned(),
        detail: format!("{TASK_ID}: {detail}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        aggregate, pairwise, rank, running_total, weighted_average, AggregateMetric,
        DivisionByZeroPolicy, InvalidValuePolicy, MissingValuePolicy, NumericPolicy,
        PairwiseMetric, RankOrder,
    };
    use crate::{engines::tabular::CellValue, error::AppError};

    fn cells(values: &[&str]) -> Vec<CellValue> {
        values
            .iter()
            .map(|value| CellValue::from_text(value))
            .collect()
    }

    fn refs(values: &[CellValue]) -> Vec<&CellValue> {
        values.iter().collect()
    }

    fn policy() -> NumericPolicy {
        NumericPolicy {
            missing: MissingValuePolicy::Skip,
            invalid: InvalidValuePolicy::Error,
            division_by_zero: DivisionByZeroPolicy::Error,
        }
    }

    #[test]
    fn calculates_aggregates_and_counts() {
        let values = cells(&["1.5", "-2", "3.5", ""]);
        let values = refs(&values);
        assert_eq!(
            aggregate(&values, AggregateMetric::Sum, policy())
                .unwrap()
                .value,
            Some(3.0)
        );
        assert_eq!(
            aggregate(&values, AggregateMetric::Average, policy())
                .unwrap()
                .value,
            Some(1.0)
        );
        assert_eq!(
            aggregate(&values, AggregateMetric::Minimum, policy())
                .unwrap()
                .value,
            Some(-2.0)
        );
        assert_eq!(
            aggregate(&values, AggregateMetric::Maximum, policy())
                .unwrap()
                .value,
            Some(3.5)
        );
        assert_eq!(
            aggregate(&values, AggregateMetric::CountNumeric, policy())
                .unwrap()
                .value,
            Some(3.0)
        );
        assert_eq!(
            aggregate(&values, AggregateMetric::CountNonEmpty, policy())
                .unwrap()
                .value,
            Some(3.0)
        );
    }

    #[test]
    fn calculates_sample_and_population_variance_and_standard_deviation() {
        let values = cells(&["2", "4", "6"]);
        let values = refs(&values);
        assert_eq!(
            aggregate(&values, AggregateMetric::VariancePopulation, policy())
                .unwrap()
                .value,
            Some(8.0 / 3.0)
        );
        assert_eq!(
            aggregate(&values, AggregateMetric::VarianceSample, policy())
                .unwrap()
                .value,
            Some(4.0)
        );
        assert_eq!(
            aggregate(
                &values,
                AggregateMetric::StandardDeviationPopulation,
                policy()
            )
            .unwrap()
            .value,
            Some((8.0_f64 / 3.0).sqrt())
        );
        assert_eq!(
            aggregate(&values, AggregateMetric::StandardDeviationSample, policy())
                .unwrap()
                .value,
            Some(2.0)
        );
    }

    #[test]
    fn returns_unavailable_for_empty_or_insufficient_statistics() {
        assert_eq!(
            aggregate(&[], AggregateMetric::Average, policy())
                .unwrap()
                .value,
            None
        );
        assert_eq!(
            aggregate(
                &refs(&cells(&["7"])),
                AggregateMetric::VarianceSample,
                policy()
            )
            .unwrap()
            .value,
            None
        );
    }

    #[test]
    fn supports_pairwise_math_and_percentage() {
        let left_cells = cells(&["10", "-6", "5"]);
        let right_cells = cells(&["2", "3", "4"]);
        let left = refs(&left_cells);
        let right = refs(&right_cells);

        assert_eq!(
            pairwise(&left, &right, PairwiseMetric::Difference, policy()).unwrap(),
            vec![Some(8.0), Some(-9.0), Some(1.0)]
        );
        assert_eq!(
            pairwise(&left, &right, PairwiseMetric::Multiplication, policy()).unwrap(),
            vec![Some(20.0), Some(-18.0), Some(20.0)]
        );
        assert_eq!(
            pairwise(&left, &right, PairwiseMetric::Division, policy()).unwrap(),
            vec![Some(5.0), Some(-2.0), Some(1.25)]
        );
        assert_eq!(
            pairwise(&left, &right, PairwiseMetric::Percentage, policy()).unwrap(),
            vec![Some(500.0), Some(-200.0), Some(125.0)]
        );
    }

    #[test]
    fn rejects_division_by_zero() {
        let error = pairwise(
            &refs(&cells(&["5"])),
            &refs(&cells(&["0"])),
            PairwiseMetric::Division,
            policy(),
        )
        .expect_err("zero divisor should be rejected");

        assert!(matches!(error, AppError::InvalidParameters { .. }));
    }

    #[test]
    fn warns_and_skips_division_by_zero_when_configured() {
        let warn = NumericPolicy {
            division_by_zero: DivisionByZeroPolicy::Warn,
            ..policy()
        };
        assert_eq!(
            pairwise(
                &refs(&cells(&["5", "4"])),
                &refs(&cells(&["0", "2"])),
                PairwiseMetric::Division,
                warn,
            )
            .unwrap(),
            vec![None, Some(2.0)]
        );
    }

    #[test]
    fn skips_missing_values_in_running_totals() {
        assert_eq!(
            running_total(&refs(&cells(&["2", "", "-1", "3"])), policy()).unwrap(),
            vec![Some(2.0), None, Some(1.0), Some(4.0)]
        );
    }

    #[test]
    fn ranks_with_competition_ties_and_preserves_missing_rows() {
        assert_eq!(
            rank(
                &refs(&cells(&["8", "5", "8", ""])),
                RankOrder::Descending,
                policy()
            )
            .unwrap(),
            vec![Some(1), Some(3), Some(1), None]
        );
        assert_eq!(
            rank(&refs(&cells(&["8", "5"])), RankOrder::Ascending, policy()).unwrap(),
            vec![Some(2), Some(1)]
        );
    }

    #[test]
    fn calculates_weighted_average_and_rejects_zero_total_weight() {
        let value_cells = cells(&["10", "20"]);
        let weight_cells = cells(&["1", "3"]);
        let values = refs(&value_cells);
        let weights = refs(&weight_cells);
        assert_eq!(
            weighted_average(&values, &weights, policy()).unwrap().value,
            Some(17.5)
        );
        assert!(weighted_average(&values, &refs(&cells(&["1", "-1"])), policy()).is_err());
    }

    #[test]
    fn applies_missing_and_invalid_value_policies() {
        let strict_missing = NumericPolicy {
            missing: MissingValuePolicy::Error,
            invalid: InvalidValuePolicy::Error,
            division_by_zero: DivisionByZeroPolicy::Error,
        };
        assert!(aggregate(
            &refs(&cells(&["1", ""])),
            AggregateMetric::Sum,
            strict_missing
        )
        .is_err());
        assert!(aggregate(&refs(&cells(&["1", "bad"])), AggregateMetric::Sum, policy()).is_err());

        let skip_invalid = NumericPolicy {
            missing: MissingValuePolicy::Skip,
            invalid: InvalidValuePolicy::Skip,
            division_by_zero: DivisionByZeroPolicy::Error,
        };
        assert_eq!(
            aggregate(
                &refs(&cells(&["1", "bad"])),
                AggregateMetric::Sum,
                skip_invalid
            )
            .unwrap()
            .value,
            Some(1.0)
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DivisionByZeroPolicy {
    Error,
    Warn,
}

impl Default for DivisionByZeroPolicy {
    fn default() -> Self {
        Self::Error
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MathematicalOperation {
    Sum,
    Average,
    Min,
    Max,
    Count,
    CountNumeric,
    CountEmpty,
    Add,
    Subtract,
    Multiply,
    Divide,
    PercentageChange,
    RunningTotal,
    RunningAverage,
    RunningMin,
    RunningMax,
    AscendingRank,
    DescendingRank,
    WeightedAverage,
}

impl MathematicalOperation {
    pub fn id(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Average => "average",
            Self::Min => "min",
            Self::Max => "max",
            Self::Count => "count",
            Self::CountNumeric => "count_numeric",
            Self::CountEmpty => "count_empty",
            Self::Add => "add",
            Self::Subtract => "subtract",
            Self::Multiply => "multiply",
            Self::Divide => "divide",
            Self::PercentageChange => "percentage_change",
            Self::RunningTotal => "running_total",
            Self::RunningAverage => "running_average",
            Self::RunningMin => "running_min",
            Self::RunningMax => "running_max",
            Self::AscendingRank => "ascending_rank",
            Self::DescendingRank => "descending_rank",
            Self::WeightedAverage => "weighted_average",
        }
    }

    fn column_count(self) -> usize {
        match self {
            Self::Add
            | Self::Subtract
            | Self::Multiply
            | Self::Divide
            | Self::PercentageChange
            | Self::WeightedAverage => 2,
            _ => 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MathematicalRequest {
    pub worksheet: WorksheetReference,
    pub has_headers: bool,
    pub operation: MathematicalOperation,
    pub columns: Vec<ColumnReference>,
    pub numeric_policy: CellNumericPolicy,
    pub precision: PrecisionPolicy,
    pub division_by_zero: DivisionByZeroPolicy,
}

impl Default for MathematicalRequest {
    fn default() -> Self {
        Self {
            worksheet: WorksheetReference::First,
            has_headers: true,
            operation: MathematicalOperation::Sum,
            columns: vec![ColumnReference::index(1)],
            numeric_policy: CellNumericPolicy::default(),
            precision: PrecisionPolicy::default(),
            division_by_zero: DivisionByZeroPolicy::default(),
        }
    }
}

fn operation_error(detail: impl Into<String>) -> FoundationError {
    FoundationError::UnsupportedOperation {
        detail: detail.into(),
    }
}

fn checked_add(left: f64, right: f64, detail: &str) -> Result<f64, FoundationError> {
    let value = left + right;
    if !value.is_finite() {
        return Err(FoundationError::NumericOverflow {
            detail: detail.to_owned(),
        });
    }
    Ok(value)
}

fn checked_sub(left: f64, right: f64, detail: &str) -> Result<f64, FoundationError> {
    let value = left - right;
    if !value.is_finite() {
        return Err(FoundationError::NumericOverflow {
            detail: detail.to_owned(),
        });
    }
    Ok(value)
}

fn checked_mul(left: f64, right: f64, detail: &str) -> Result<f64, FoundationError> {
    let value = left * right;
    if !value.is_finite() {
        return Err(FoundationError::NumericOverflow {
            detail: detail.to_owned(),
        });
    }
    Ok(value)
}

fn checked_div(left: f64, right: f64, detail: &str) -> Result<f64, FoundationError> {
    let value = left / right;
    if !value.is_finite() {
        return Err(FoundationError::NumericOverflow {
            detail: detail.to_owned(),
        });
    }
    Ok(value)
}

fn column_warnings(column: &NumericColumn) -> Vec<CalculationWarning> {
    let mut warnings = Vec::new();
    if column.missing_count > 0 {
        warnings.push(
            CalculationWarning::new(
                WarningCode::MissingValueSkipped,
                format!("{} missing values were skipped", column.missing_count),
            )
            .at_column(column.name.clone()),
        );
    }
    if column.invalid_count > 0 {
        warnings.push(
            CalculationWarning::new(
                WarningCode::InvalidValueSkipped,
                format!("{} invalid values were skipped", column.invalid_count),
            )
            .at_column(column.name.clone()),
        );
    }
    if column.non_finite_count > 0 {
        warnings.push(
            CalculationWarning::new(
                WarningCode::NonFiniteValueSkipped,
                format!("{} non-finite values were skipped", column.non_finite_count),
            )
            .at_column(column.name.clone()),
        );
    }
    warnings
}

fn column_context(
    context: &OperationContext<'_>,
    reference: &ColumnReference,
) -> Result<(ColumnInfo, NumericColumn), FoundationError> {
    let index = context.column(reference)?;
    let info = context.column_info(index)?;
    let column = context.numeric_column(index)?;
    Ok((info, column))
}

fn safe_divide(
    numerator: f64,
    denominator: f64,
    row: usize,
    column: &str,
    policy: DivisionByZeroPolicy,
) -> Result<Option<f64>, FoundationError> {
    if denominator == 0.0 {
        return match policy {
            DivisionByZeroPolicy::Error => Err(FoundationError::DivisionByZero {
                row,
                column: column.to_owned(),
            }),
            DivisionByZeroPolicy::Warn => Ok(None),
        };
    }
    Ok(Some(checked_div(
        numerator,
        denominator,
        "division produced a non-finite value",
    )?))
}

fn aggregate_values(
    column: &NumericColumn,
    operation: MathematicalOperation,
    precision: PrecisionPolicy,
) -> Result<f64, FoundationError> {
    let value = match operation {
        MathematicalOperation::Count => (column.values.len() - column.missing_count) as f64,
        MathematicalOperation::CountEmpty => column.missing_count as f64,
        MathematicalOperation::CountNumeric => {
            (column.values.len()
                - column.missing_count
                - column.invalid_count
                - column.non_finite_count) as f64
        }
        MathematicalOperation::Sum => {
            let mut total = 0.0;
            for value in column.values.iter().flatten() {
                total = checked_add(total, *value, "sum overflow")?;
            }
            total
        }
        MathematicalOperation::Average => {
            let mut total = 0.0;
            let mut count = 0usize;
            for value in column.values.iter().flatten() {
                total = checked_add(total, *value, "average overflow")?;
                count += 1;
            }
            if count == 0 {
                return Err(FoundationError::EmptyDataset);
            }
            total / count as f64
        }
        MathematicalOperation::Min => column
            .values
            .iter()
            .flatten()
            .copied()
            .reduce(f64::min)
            .ok_or(FoundationError::EmptyDataset)?,
        MathematicalOperation::Max => column
            .values
            .iter()
            .flatten()
            .copied()
            .reduce(f64::max)
            .ok_or(FoundationError::EmptyDataset)?,
        _ => return Err(operation_error("operation is not an aggregation")),
    };
    precision.round(value)
}

fn pairwise_value(
    left: Option<f64>,
    right: Option<f64>,
    operation: MathematicalOperation,
    row: usize,
    column: &str,
    policy: DivisionByZeroPolicy,
) -> Result<Option<f64>, FoundationError> {
    let (Some(left), Some(right)) = (left, right) else {
        return Ok(None);
    };
    let value = match operation {
        MathematicalOperation::Add => checked_add(left, right, "addition overflow")?,
        MathematicalOperation::Subtract => checked_sub(left, right, "subtraction overflow")?,
        MathematicalOperation::Multiply => checked_mul(left, right, "multiplication overflow")?,
        MathematicalOperation::Divide => {
            return safe_divide(left, right, row, column, policy);
        }
        MathematicalOperation::PercentageChange => {
            let change = checked_sub(left, right, "percentage change overflow")?;
            let fraction = match safe_divide(change, right, row, column, policy)? {
                Some(fraction) => fraction,
                None => return Ok(None),
            };
            checked_mul(fraction, 100.0, "percentage change overflow")?
        }
        _ => return Err(operation_error("operation is not pairwise")),
    };
    Ok(Some(value))
}

fn running_values(
    values: &[Option<f64>],
    operation: MathematicalOperation,
    precision: PrecisionPolicy,
) -> Result<Vec<Option<f64>>, FoundationError> {
    let mut result = Vec::with_capacity(values.len());
    let mut total = 0.0;
    let mut count = 0usize;
    let mut minimum: Option<f64> = None;
    let mut maximum: Option<f64> = None;
    for value in values {
        let Some(value) = value else {
            result.push(None);
            continue;
        };
        let computed = match operation {
            MathematicalOperation::RunningTotal => {
                total = checked_add(total, *value, "running total overflow")?;
                total
            }
            MathematicalOperation::RunningAverage => {
                total = checked_add(total, *value, "running average overflow")?;
                count += 1;
                total / count as f64
            }
            MathematicalOperation::RunningMin => {
                minimum = Some(minimum.map_or(*value, |current| current.min(*value)));
                minimum.expect("minimum was just assigned")
            }
            MathematicalOperation::RunningMax => {
                maximum = Some(maximum.map_or(*value, |current| current.max(*value)));
                maximum.expect("maximum was just assigned")
            }
            _ => return Err(operation_error("operation is not a running calculation")),
        };
        result.push(Some(precision.round(computed)?));
    }
    Ok(result)
}

fn competition_ranks(values: &[Option<f64>], descending: bool) -> Vec<Option<usize>> {
    let mut ranked = values
        .iter()
        .enumerate()
        .filter_map(|(index, value)| value.map(|value| (index, value)))
        .collect::<Vec<_>>();
    ranked.sort_by(|left, right| {
        let ordering = left.1.total_cmp(&right.1);
        let ordering = if descending {
            ordering.reverse()
        } else {
            ordering
        };
        ordering.then_with(|| left.0.cmp(&right.0))
    });

    let mut result = vec![None; values.len()];
    let mut previous = None;
    let mut current_rank = 0usize;
    for (position, (index, value)) in ranked.into_iter().enumerate() {
        if previous != Some(value) {
            current_rank = position + 1;
            previous = Some(value);
        }
        result[index] = Some(current_rank);
    }
    result
}

struct WeightedOutcome {
    value: f64,
    processed_rows: usize,
    skipped_rows: usize,
}

fn weighted_aggregate(
    values: &NumericColumn,
    weights: &NumericColumn,
    precision: PrecisionPolicy,
) -> Result<WeightedOutcome, FoundationError> {
    if values.values.len() != weights.values.len() {
        return Err(operation_error(
            "value and weight columns must have the same number of rows",
        ));
    }
    let mut weighted_sum = 0.0;
    let mut total_weight = 0.0;
    let mut processed_rows = 0usize;
    for (index, (value, weight)) in values.values.iter().zip(&weights.values).enumerate() {
        let (Some(value), Some(weight)) = (value, weight) else {
            continue;
        };
        if *weight < 0.0 {
            return Err(FoundationError::NegativeWeight {
                row: index + 1,
                column: weights.name.clone(),
            });
        }
        let contribution = checked_mul(*value, *weight, "weighted average overflow")?;
        weighted_sum = checked_add(weighted_sum, contribution, "weighted sum overflow")?;
        total_weight = checked_add(total_weight, *weight, "weight sum overflow")?;
        processed_rows += 1;
    }
    if processed_rows == 0 {
        return Err(FoundationError::EmptyDataset);
    }
    if total_weight == 0.0 {
        return Err(FoundationError::ZeroTotalWeight);
    }
    let value = precision.round(checked_div(
        weighted_sum,
        total_weight,
        "weighted average overflow",
    )?)?;
    Ok(WeightedOutcome {
        value,
        processed_rows,
        skipped_rows: values.values.len() - processed_rows,
    })
}

fn add_outcome_warnings(
    mut outcome: OperationOutcome,
    warnings: Vec<CalculationWarning>,
) -> OperationOutcome {
    for warning in warnings {
        outcome = outcome.with_warning(warning);
    }
    outcome
}

struct AggregateOperation {
    operation: MathematicalOperation,
    column: ColumnReference,
    precision: PrecisionPolicy,
}

impl CalculationOperation for AggregateOperation {
    fn id(&self) -> &'static str {
        self.operation.id()
    }

    fn required_columns(&self) -> Vec<ColumnReference> {
        vec![self.column.clone()]
    }

    fn execute(&self, context: &OperationContext<'_>) -> Result<OperationOutcome, FoundationError> {
        let (info, column) = column_context(context, &self.column)?;
        let value = aggregate_values(&column, self.operation, self.precision)?;
        let outcome = OperationOutcome::new(
            ResultPayload::Scalar(ScalarResult {
                value,
                column: Some(column.name.clone()),
                unit: None,
            }),
            column.processed_count(),
            column.skipped_count(),
        )
        .with_selected_columns(vec![info])
        .with_missing_count(column.missing_count);
        Ok(add_outcome_warnings(outcome, column_warnings(&column)))
    }
}

struct PairwiseOperation {
    operation: MathematicalOperation,
    left: ColumnReference,
    right: ColumnReference,
    division_by_zero: DivisionByZeroPolicy,
}

impl CalculationOperation for PairwiseOperation {
    fn id(&self) -> &'static str {
        self.operation.id()
    }

    fn required_columns(&self) -> Vec<ColumnReference> {
        vec![self.left.clone(), self.right.clone()]
    }

    fn execute(&self, context: &OperationContext<'_>) -> Result<OperationOutcome, FoundationError> {
        let (left_info, left_column) = column_context(context, &self.left)?;
        let (right_info, right_column) = column_context(context, &self.right)?;
        let mut warnings = column_warnings(&left_column);
        warnings.extend(column_warnings(&right_column));
        let mut rows = Vec::with_capacity(left_column.values.len());
        let mut processed_rows = 0usize;
        for (index, (left, right)) in left_column
            .values
            .iter()
            .zip(&right_column.values)
            .enumerate()
        {
            let row = index + 1;
            let value = pairwise_value(
                *left,
                *right,
                self.operation,
                row,
                &left_column.name,
                self.division_by_zero,
            )?;
            match value {
                Some(value) => {
                    processed_rows += 1;
                    rows.push(vec![
                        ResultCell::Integer(row as i64),
                        ResultCell::Number(value),
                    ]);
                }
                None => {
                    rows.push(vec![ResultCell::Integer(row as i64), ResultCell::Empty]);
                    if self.division_by_zero == DivisionByZeroPolicy::Warn
                        && left.is_some()
                        && right.is_some_and(|right| right == 0.0)
                    {
                        warnings.push(
                            CalculationWarning::new(
                                WarningCode::DivisionByZeroSkipped,
                                format!("division by zero at data row {row}"),
                            )
                            .at_column(left_column.name.clone())
                            .at_row(row),
                        );
                    }
                }
            }
        }
        let outcome = OperationOutcome::new(
            ResultPayload::TransformedTable(TransformedTableResult {
                columns: vec!["row".to_owned(), self.operation.id().to_owned()],
                rows,
            }),
            processed_rows,
            left_column.values.len() - processed_rows,
        )
        .with_selected_columns(vec![left_info, right_info])
        .with_missing_count(left_column.missing_count + right_column.missing_count);
        Ok(add_outcome_warnings(outcome, warnings))
    }
}

struct RunningOperation {
    operation: MathematicalOperation,
    column: ColumnReference,
    precision: PrecisionPolicy,
}

impl CalculationOperation for RunningOperation {
    fn id(&self) -> &'static str {
        self.operation.id()
    }

    fn required_columns(&self) -> Vec<ColumnReference> {
        vec![self.column.clone()]
    }

    fn execute(&self, context: &OperationContext<'_>) -> Result<OperationOutcome, FoundationError> {
        let (info, column) = column_context(context, &self.column)?;
        let computed = running_values(&column.values, self.operation, self.precision)?;
        let rows = computed
            .into_iter()
            .enumerate()
            .map(|(index, value)| {
                vec![
                    ResultCell::Integer((index + 1) as i64),
                    value.map_or(ResultCell::Empty, ResultCell::Number),
                ]
            })
            .collect();
        let outcome = OperationOutcome::new(
            ResultPayload::TransformedTable(TransformedTableResult {
                columns: vec!["row".to_owned(), self.operation.id().to_owned()],
                rows,
            }),
            column.processed_count(),
            column.skipped_count(),
        )
        .with_selected_columns(vec![info])
        .with_missing_count(column.missing_count);
        Ok(add_outcome_warnings(outcome, column_warnings(&column)))
    }
}

struct RankOperation {
    descending: bool,
    column: ColumnReference,
}

impl CalculationOperation for RankOperation {
    fn id(&self) -> &'static str {
        if self.descending {
            "descending_rank"
        } else {
            "ascending_rank"
        }
    }

    fn required_columns(&self) -> Vec<ColumnReference> {
        vec![self.column.clone()]
    }

    fn execute(&self, context: &OperationContext<'_>) -> Result<OperationOutcome, FoundationError> {
        let (info, column) = column_context(context, &self.column)?;
        let ranks = competition_ranks(&column.values, self.descending);
        let rows = ranks
            .into_iter()
            .enumerate()
            .map(|(index, rank)| {
                vec![
                    ResultCell::Integer((index + 1) as i64),
                    rank.map_or(ResultCell::Empty, |rank| ResultCell::Integer(rank as i64)),
                ]
            })
            .collect();
        let outcome = OperationOutcome::new(
            ResultPayload::TransformedTable(TransformedTableResult {
                columns: vec!["row".to_owned(), self.id().to_owned()],
                rows,
            }),
            column.processed_count(),
            column.skipped_count(),
        )
        .with_selected_columns(vec![info])
        .with_missing_count(column.missing_count);
        Ok(add_outcome_warnings(outcome, column_warnings(&column)))
    }
}

struct WeightedAverageOperation {
    value_column: ColumnReference,
    weight_column: ColumnReference,
    precision: PrecisionPolicy,
}

impl CalculationOperation for WeightedAverageOperation {
    fn id(&self) -> &'static str {
        "weighted_average"
    }

    fn required_columns(&self) -> Vec<ColumnReference> {
        vec![self.value_column.clone(), self.weight_column.clone()]
    }

    fn execute(&self, context: &OperationContext<'_>) -> Result<OperationOutcome, FoundationError> {
        let (value_info, values) = column_context(context, &self.value_column)?;
        let (weight_info, weights) = column_context(context, &self.weight_column)?;
        let outcome = weighted_aggregate(&values, &weights, self.precision)?;
        let mut warnings = column_warnings(&values);
        warnings.extend(column_warnings(&weights));
        let outcome = OperationOutcome::new(
            ResultPayload::Scalar(ScalarResult {
                value: outcome.value,
                column: Some(values.name.clone()),
                unit: None,
            }),
            outcome.processed_rows,
            outcome.skipped_rows,
        )
        .with_selected_columns(vec![value_info, weight_info])
        .with_missing_count(values.missing_count + weights.missing_count);
        Ok(add_outcome_warnings(outcome, warnings))
    }
}

fn dispatch(
    context: &OperationContext<'_>,
    request: &MathematicalRequest,
) -> Result<CalculationResult, FoundationError> {
    let operation = request.operation;
    let expected = operation.column_count();
    if request.columns.len() != expected {
        return Err(operation_error(format!(
            "{} requires {expected} selected column(s)",
            operation.id()
        )));
    }
    match operation {
        MathematicalOperation::Sum
        | MathematicalOperation::Average
        | MathematicalOperation::Min
        | MathematicalOperation::Max
        | MathematicalOperation::Count
        | MathematicalOperation::CountNumeric
        | MathematicalOperation::CountEmpty => context.run(&AggregateOperation {
            operation,
            column: request.columns[0].clone(),
            precision: request.precision,
        }),
        MathematicalOperation::Add
        | MathematicalOperation::Subtract
        | MathematicalOperation::Multiply
        | MathematicalOperation::Divide
        | MathematicalOperation::PercentageChange => context.run(&PairwiseOperation {
            operation,
            left: request.columns[0].clone(),
            right: request.columns[1].clone(),
            division_by_zero: request.division_by_zero,
        }),
        MathematicalOperation::RunningTotal
        | MathematicalOperation::RunningAverage
        | MathematicalOperation::RunningMin
        | MathematicalOperation::RunningMax => context.run(&RunningOperation {
            operation,
            column: request.columns[0].clone(),
            precision: request.precision,
        }),
        MathematicalOperation::AscendingRank | MathematicalOperation::DescendingRank => context
            .run(&RankOperation {
                descending: operation == MathematicalOperation::DescendingRank,
                column: request.columns[0].clone(),
            }),
        MathematicalOperation::WeightedAverage => context.run(&WeightedAverageOperation {
            value_column: request.columns[0].clone(),
            weight_column: request.columns[1].clone(),
            precision: request.precision,
        }),
    }
}

pub(crate) fn execute_mathematical(
    worksheet: &str,
    table: &Table,
    request: &MathematicalRequest,
) -> Result<CalculationResult, FoundationError> {
    request.precision.validate()?;
    let audit = audit_headers(table, request.has_headers);
    let context = OperationContext::new(
        worksheet,
        table,
        &audit,
        request.has_headers,
        request.numeric_policy,
    )
    .with_precision(request.precision);
    dispatch(&context, request)
}

pub fn execute_mathematical_on_input(
    input: &SpreadsheetInput,
    request: &MathematicalRequest,
) -> Result<CalculationResult, FoundationError> {
    let worksheet = super::foundation::resolve_worksheet(&input.worksheets, &request.worksheet)?;
    execute_mathematical(&worksheet.name, &worksheet.table, request)
}

#[cfg(test)]
mod math_tests {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    use rust_xlsxwriter::Workbook;

    use super::{
        execute_mathematical, execute_mathematical_on_input, DivisionByZeroPolicy,
        MathematicalOperation, MathematicalRequest,
    };
    use crate::engines::{
        spreadsheet_calculator::{
            foundation::{
                CalculationResult, CellInvalidPolicy, CellMissingPolicy, CellNumericPolicy,
                ColumnReference, FoundationError, PrecisionPolicy, ResultCell, ResultPayload,
                WarningCode, WorksheetReference,
            },
            reader::{read_input, InputFormat, SpreadsheetInput, Worksheet},
        },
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
        Table::new("mathematical-test", all).expect("fixture table should be valid")
    }

    fn cells(columns: Vec<Vec<CellValue>>) -> Table {
        let rows = (0..columns.iter().map(Vec::len).max().unwrap_or(0))
            .map(|row| {
                columns
                    .iter()
                    .map(|column| column.get(row).cloned().unwrap_or(CellValue::Empty))
                    .collect()
            })
            .collect();
        Table::new("mathematical-test", rows).expect("fixture table should be valid")
    }

    fn request(
        operation: MathematicalOperation,
        columns: &[ColumnReference],
    ) -> MathematicalRequest {
        MathematicalRequest {
            worksheet: WorksheetReference::First,
            has_headers: true,
            operation,
            columns: columns.to_vec(),
            numeric_policy: CellNumericPolicy::default(),
            precision: PrecisionPolicy::default(),
            division_by_zero: DivisionByZeroPolicy::default(),
        }
    }

    fn skip_invalid(mut request: MathematicalRequest) -> MathematicalRequest {
        request.numeric_policy.invalid = CellInvalidPolicy::Skip;
        request
    }

    fn scalar(result: &CalculationResult) -> f64 {
        match &result.result {
            ResultPayload::Scalar(value) => value.value,
            other => panic!("expected a scalar result, got {other:?}"),
        }
    }

    fn rows(result: &CalculationResult) -> Vec<Vec<ResultCell>> {
        match &result.result {
            ResultPayload::TransformedTable(table) => table.rows.clone(),
            other => panic!("expected a table result, got {other:?}"),
        }
    }

    struct TestFile(PathBuf);

    impl TestFile {
        fn new(extension: &str) -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            Self(std::env::temp_dir().join(format!(
                "filework-math-engine-{}-{}.{}",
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

    #[test]
    fn sums_integer_decimal_and_numeric_string_values() {
        let source = cells(vec![
            vec![
                CellValue::Integer(10),
                CellValue::Number(2.5),
                CellValue::from_text("-3"),
                CellValue::from_text(" 4 "),
            ],
            vec![
                CellValue::from_text("1"),
                CellValue::from_text("2"),
                CellValue::from_text("3"),
                CellValue::from_text("4"),
            ],
        ]);
        let mut req = request(MathematicalOperation::Sum, &[ColumnReference::index(1)]);
        req.has_headers = false;

        let result = execute_mathematical("Sheet1", &source, &req)
            .expect("sum of typed and string numeric cells should succeed");

        assert_eq!(scalar(&result), 13.5);
        assert_eq!(result.operation_id, "sum");
        assert_eq!(result.worksheet, "Sheet1");
        assert_eq!(result.input_row_count, 4);
        assert_eq!(result.processed_row_count, 4);
        assert_eq!(result.skipped_row_count, 0);
        assert_eq!(result.metadata.selected_columns.len(), 1);
    }

    #[test]
    fn calculates_average_min_and_max() {
        let source = table(&["Value"], &[&["1"], &["2"], &["3"]]);
        for (operation, expected) in [
            (MathematicalOperation::Average, 2.0),
            (MathematicalOperation::Min, 1.0),
            (MathematicalOperation::Max, 3.0),
        ] {
            let request = request(operation, &[ColumnReference::name("Value")]);
            let result = execute_mathematical("Sheet1", &source, &request)
                .expect("aggregation should succeed");
            assert_eq!(scalar(&result), expected);
        }
    }

    #[test]
    fn counts_all_numeric_and_empty_cells() {
        let source = table(&["Value"], &[&["5"], &[""], &["   "], &["bad"]]);
        for (operation, expected) in [
            (MathematicalOperation::Count, 2.0),
            (MathematicalOperation::CountNumeric, 1.0),
            (MathematicalOperation::CountEmpty, 2.0),
        ] {
            let request = skip_invalid(request(operation, &[ColumnReference::index(1)]));
            let result =
                execute_mathematical("Sheet1", &source, &request).expect("count should succeed");
            assert_eq!(scalar(&result), expected, "operation {operation:?}");
        }
    }

    #[test]
    fn handles_all_empty_and_single_row_datasets() {
        let empty = table(&["Value"], &[&[""], &["   "]]);
        let sum = request(MathematicalOperation::Sum, &[ColumnReference::index(1)]);
        assert_eq!(
            scalar(&execute_mathematical("Sheet1", &empty, &sum).unwrap()),
            0.0
        );
        let average = request(MathematicalOperation::Average, &[ColumnReference::index(1)]);
        assert!(matches!(
            execute_mathematical("Sheet1", &empty, &average),
            Err(FoundationError::EmptyDataset)
        ));

        let single = table(&["Value"], &[&["7"]]);
        let result = execute_mathematical("Sheet1", &single, &sum).unwrap();
        assert_eq!(scalar(&result), 7.0);
        assert_eq!(result.input_row_count, 1);
    }

    #[test]
    fn applies_missing_value_policies() {
        let source = table(&["Value"], &[&["2"], &[""], &["4"]]);
        let column = ColumnReference::index(1);

        let mut skip = request(MathematicalOperation::Sum, &[column.clone()]);
        let result = execute_mathematical("Sheet1", &source, &skip).unwrap();
        assert_eq!(scalar(&result), 6.0);
        assert_eq!(result.processed_row_count, 2);
        assert_eq!(result.skipped_row_count, 1);
        assert_eq!(result.metadata.missing_value_count, 1);
        assert!(result
            .warnings
            .iter()
            .any(|warning| warning.code == WarningCode::MissingValueSkipped));

        skip.numeric_policy.missing = CellMissingPolicy::AsZero;
        let result = execute_mathematical("Sheet1", &source, &skip).unwrap();
        assert_eq!(scalar(&result), 6.0);
        assert_eq!(result.processed_row_count, 3);

        skip.numeric_policy.missing = CellMissingPolicy::Error;
        assert!(matches!(
            execute_mathematical("Sheet1", &source, &skip),
            Err(FoundationError::MissingNumericValue { .. })
        ));
    }

    #[test]
    fn rejects_nan_infinity_invalid_strings_and_overflow() {
        let non_finite = cells(vec![vec![
            CellValue::from_text("Value"),
            CellValue::Number(f64::NAN),
            CellValue::Number(f64::INFINITY),
            CellValue::from_text("NaN"),
            CellValue::from_text("inf"),
            CellValue::from_text("abc"),
            CellValue::Boolean(true),
            CellValue::Integer(3),
        ]]);
        let mut strict = request(MathematicalOperation::Sum, &[ColumnReference::index(1)]);
        assert!(execute_mathematical("Sheet1", &non_finite, &strict).is_err());

        strict = skip_invalid(strict);
        let result = execute_mathematical("Sheet1", &non_finite, &strict).unwrap();
        assert_eq!(scalar(&result), 3.0);
        assert!(scalar(&result).is_finite());
        assert_eq!(result.processed_row_count, 1);
        assert!(result
            .warnings
            .iter()
            .any(|warning| warning.code == WarningCode::NonFiniteValueSkipped));

        let overflow = cells(vec![vec![
            CellValue::from_text("Value"),
            CellValue::Number(f64::MAX),
            CellValue::Number(f64::MAX),
        ]]);
        let sum = request(MathematicalOperation::Sum, &[ColumnReference::index(1)]);
        assert!(matches!(
            execute_mathematical("Sheet1", &overflow, &sum),
            Err(FoundationError::NumericOverflow { .. })
        ));
    }

    #[test]
    fn calculates_pairwise_add_subtract_and_multiply() {
        let source = table(
            &["Left", "Right"],
            &[&["10", "2"], &["-6", "3"], &["5", "4"]],
        );
        for (operation, expected) in [
            (MathematicalOperation::Add, vec![12.0, -3.0, 9.0]),
            (MathematicalOperation::Subtract, vec![8.0, -9.0, 1.0]),
            (MathematicalOperation::Multiply, vec![20.0, -18.0, 20.0]),
        ] {
            let request = request(
                operation,
                &[
                    ColumnReference::name("Left"),
                    ColumnReference::name("Right"),
                ],
            );
            let result = execute_mathematical("Sheet1", &source, &request)
                .expect("pairwise operation should succeed");
            let values = rows(&result)
                .iter()
                .map(|row| match row[1] {
                    ResultCell::Number(value) => value,
                    _ => panic!("expected a numeric result cell"),
                })
                .collect::<Vec<_>>();
            assert_eq!(values, expected, "operation {operation:?}");
            assert_eq!(rows(&result)[0][0], ResultCell::Integer(1));
            assert_eq!(rows(&result)[2][0], ResultCell::Integer(3));
            assert_eq!(result.metadata.selected_columns.len(), 2);
        }
    }

    #[test]
    fn divides_and_applies_division_by_zero_policy() {
        let source = table(&["Left", "Right"], &[&["10", "2"], &["5", "0"]]);
        let columns = [ColumnReference::index(1), ColumnReference::index(2)];
        let strict = request(MathematicalOperation::Divide, &columns);
        assert!(matches!(
            execute_mathematical("Sheet1", &source, &strict),
            Err(FoundationError::DivisionByZero { row: 2, .. })
        ));

        let mut warn = strict;
        warn.division_by_zero = DivisionByZeroPolicy::Warn;
        let result = execute_mathematical("Sheet1", &source, &warn).unwrap();
        assert_eq!(
            rows(&result),
            vec![
                vec![ResultCell::Integer(1), ResultCell::Number(5.0)],
                vec![ResultCell::Integer(2), ResultCell::Empty],
            ]
        );
        assert_eq!(result.processed_row_count, 1);
        assert_eq!(result.skipped_row_count, 1);
        assert!(result
            .warnings
            .iter()
            .any(|warning| warning.code == WarningCode::DivisionByZeroSkipped));
    }

    #[test]
    fn percentage_change_handles_a_zero_baseline() {
        let source = table(&["Current", "Baseline"], &[&["110", "100"], &["120", "0"]]);
        let columns = [ColumnReference::index(1), ColumnReference::index(2)];
        let mut request = request(MathematicalOperation::PercentageChange, &columns);
        assert!(matches!(
            execute_mathematical("Sheet1", &source, &request),
            Err(FoundationError::DivisionByZero { row: 2, .. })
        ));

        request.division_by_zero = DivisionByZeroPolicy::Warn;
        let result = execute_mathematical("Sheet1", &source, &request).unwrap();
        assert_eq!(rows(&result)[0][1], ResultCell::Number(10.0));
        assert_eq!(rows(&result)[1][1], ResultCell::Empty);
    }

    #[test]
    fn running_operations_preserve_order_and_do_not_modify_source() {
        let source = table(&["Value"], &[&["2"], &[""], &["-1"], &["3"]]);
        let original = source.clone();
        for (operation, expected) in [
            (
                MathematicalOperation::RunningTotal,
                vec![Some(2.0), None, Some(1.0), Some(4.0)],
            ),
            (
                MathematicalOperation::RunningAverage,
                vec![Some(2.0), None, Some(0.5), Some(1.33)],
            ),
            (
                MathematicalOperation::RunningMin,
                vec![Some(2.0), None, Some(-1.0), Some(-1.0)],
            ),
            (
                MathematicalOperation::RunningMax,
                vec![Some(2.0), None, Some(2.0), Some(3.0)],
            ),
        ] {
            let request = request(operation, &[ColumnReference::index(1)]);
            let result = execute_mathematical("Sheet1", &source, &request)
                .expect("running operation should succeed");
            let values = rows(&result)
                .iter()
                .map(|row| match row[1] {
                    ResultCell::Number(value) => Some(value),
                    ResultCell::Empty => None,
                    _ => panic!("unexpected result cell"),
                })
                .collect::<Vec<_>>();
            assert_eq!(values, expected, "operation {operation:?}");
            for (index, row) in rows(&result).iter().enumerate() {
                assert_eq!(row[0], ResultCell::Integer((index + 1) as i64));
            }
        }
        assert_eq!(source, original);
    }

    #[test]
    fn ranks_ties_with_competition_ranking_and_preserves_order() {
        let source = table(&["Score"], &[&["10"], &["8"], &["8"], &["5"], &[""]]);
        let original = source.clone();
        let ascending = request(
            MathematicalOperation::AscendingRank,
            &[ColumnReference::index(1)],
        );
        let result = execute_mathematical("Sheet1", &source, &ascending).unwrap();
        let ranks = rows(&result)
            .iter()
            .map(|row| match row[1] {
                ResultCell::Integer(rank) => Some(rank),
                ResultCell::Empty => None,
                _ => panic!("unexpected rank cell"),
            })
            .collect::<Vec<_>>();
        assert_eq!(ranks, vec![Some(4), Some(2), Some(2), Some(1), None]);
        assert_eq!(rows(&result)[3][0], ResultCell::Integer(4));

        let descending = request(
            MathematicalOperation::DescendingRank,
            &[ColumnReference::index(1)],
        );
        let result = execute_mathematical("Sheet1", &source, &descending).unwrap();
        let ranks = rows(&result)
            .iter()
            .map(|row| match row[1] {
                ResultCell::Integer(rank) => Some(rank),
                ResultCell::Empty => None,
                _ => panic!("unexpected rank cell"),
            })
            .collect::<Vec<_>>();
        assert_eq!(ranks, vec![Some(1), Some(2), Some(2), Some(4), None]);
        assert_eq!(source, original);
    }

    #[test]
    fn calculates_weighted_average_and_rejects_invalid_weights() {
        let source = table(&["Value", "Weight"], &[&["10", "1"], &["20", "3"]]);
        let columns = [ColumnReference::index(1), ColumnReference::index(2)];
        let request = request(MathematicalOperation::WeightedAverage, &columns);
        let result = execute_mathematical("Sheet1", &source, &request).unwrap();
        assert_eq!(scalar(&result), 17.5);
        assert_eq!(result.processed_row_count, 2);
        assert_eq!(result.skipped_row_count, 0);

        let zero = table(&["Value", "Weight"], &[&["10", "0"], &["20", "0"]]);
        assert!(matches!(
            execute_mathematical("Sheet1", &zero, &request),
            Err(FoundationError::ZeroTotalWeight)
        ));

        let negative = table(&["Value", "Weight"], &[&["10", "1"], &["20", "-1"]]);
        assert!(matches!(
            execute_mathematical("Sheet1", &negative, &request),
            Err(FoundationError::NegativeWeight { row: 2, .. })
        ));

        let skipped = table(&["Value", "Weight"], &[&["10", "1"], &["", "2"]]);
        let result = execute_mathematical("Sheet1", &skipped, &request).unwrap();
        assert_eq!(scalar(&result), 10.0);
        assert_eq!(result.processed_row_count, 1);
        assert_eq!(result.skipped_row_count, 1);
    }

    #[test]
    fn rounds_only_final_output_and_validates_precision() {
        let source = table(&["Value"], &[&["1.2345"], &["-2.5"]]);
        let mut request = request(MathematicalOperation::Max, &[ColumnReference::index(1)]);
        request.precision = PrecisionPolicy { decimal_places: 2 };
        assert_eq!(
            scalar(&execute_mathematical("Sheet1", &source, &request).unwrap()),
            1.23
        );

        request.precision = PrecisionPolicy { decimal_places: 15 };
        assert_eq!(
            scalar(&execute_mathematical("Sheet1", &source, &request).unwrap()),
            1.2345
        );

        request.operation = MathematicalOperation::Min;
        request.precision = PrecisionPolicy { decimal_places: 0 };
        assert_eq!(
            scalar(&execute_mathematical("Sheet1", &source, &request).unwrap()),
            -3.0
        );

        request.precision = PrecisionPolicy { decimal_places: 16 };
        assert!(matches!(
            execute_mathematical("Sheet1", &source, &request),
            Err(FoundationError::InvalidPrecision { .. })
        ));
    }

    #[test]
    fn reports_missing_and_invalid_value_counts_for_row_results() {
        let source = table(
            &["Left", "Right"],
            &[&["1", "2"], &["", "3"], &["bad", "4"], &["7", ""]],
        );
        let request = skip_invalid(request(
            MathematicalOperation::Divide,
            &[ColumnReference::index(1), ColumnReference::index(2)],
        ));
        let result = execute_mathematical("Sheet1", &source, &request).unwrap();

        assert_eq!(result.metadata.missing_value_count, 2);
        assert_eq!(result.processed_row_count, 1);
        assert_eq!(result.skipped_row_count, 3);
        assert_eq!(rows(&result)[1][1], ResultCell::Empty);
        assert_eq!(rows(&result)[2][1], ResultCell::Empty);
        assert_eq!(rows(&result)[3][1], ResultCell::Empty);
        assert!(result
            .warnings
            .iter()
            .any(|warning| warning.code == WarningCode::MissingValueSkipped));
        assert!(result
            .warnings
            .iter()
            .any(|warning| warning.code == WarningCode::InvalidValueSkipped));
    }

    #[test]
    fn validates_column_counts_and_column_references() {
        let source = table(&["Value", "Other"], &[&["1", "2"]]);
        let too_many = request(
            MathematicalOperation::Sum,
            &[ColumnReference::index(1), ColumnReference::index(2)],
        );
        assert!(matches!(
            execute_mathematical("Sheet1", &source, &too_many),
            Err(FoundationError::UnsupportedOperation { .. })
        ));

        let too_few = request(MathematicalOperation::Divide, &[ColumnReference::index(1)]);
        assert!(matches!(
            execute_mathematical("Sheet1", &source, &too_few),
            Err(FoundationError::UnsupportedOperation { .. })
        ));

        let missing = request(
            MathematicalOperation::Sum,
            &[ColumnReference::name("Absent")],
        );
        assert!(matches!(
            execute_mathematical("Sheet1", &source, &missing),
            Err(FoundationError::MissingColumn { .. })
        ));
    }

    #[test]
    fn selects_worksheets_and_uses_existing_readers() {
        let source = table(&["Value"], &[&["1"], &["2"]]);
        let input = SpreadsheetInput {
            format: InputFormat::Csv,
            worksheets: vec![
                Worksheet {
                    name: "First".to_owned(),
                    table: source.clone(),
                },
                Worksheet {
                    name: "Second".to_owned(),
                    table: table(&["Value"], &[&["10"]]),
                },
            ],
        };
        let mut req = request(MathematicalOperation::Sum, &[ColumnReference::index(1)]);
        req.worksheet = WorksheetReference::Name("Second".to_owned());
        let result = execute_mathematical_on_input(&input, &req).unwrap();
        assert_eq!(result.worksheet, "Second");
        assert_eq!(scalar(&result), 10.0);

        let csv = TestFile::new("csv");
        fs::write(&csv.0, "Value\n3\n4\n").expect("CSV fixture should be written");
        let csv_input = read_input(&csv.0, InputFormat::Csv).expect("CSV reader should work");
        let csv_request = request(MathematicalOperation::Sum, &[ColumnReference::index(1)]);
        let result = execute_mathematical_on_input(&csv_input, &csv_request).unwrap();
        assert_eq!(scalar(&result), 7.0);

        let xlsx = TestFile::new("xlsx");
        let mut workbook = Workbook::new();
        let worksheet = workbook.add_worksheet();
        worksheet
            .write_number(0, 0, 5.0)
            .expect("header cell should be written");
        worksheet
            .write_number(1, 0, 6.0)
            .expect("numeric cell should be written");
        workbook
            .save(&xlsx.0)
            .expect("workbook fixture should save");
        let xlsx_input = read_input(&xlsx.0, InputFormat::Xlsx).expect("XLSX reader should work");
        let xlsx_request = request(MathematicalOperation::Sum, &[ColumnReference::index(1)]);
        let result = execute_mathematical_on_input(&xlsx_input, &xlsx_request).unwrap();
        assert_eq!(scalar(&result), 6.0);
    }
}
