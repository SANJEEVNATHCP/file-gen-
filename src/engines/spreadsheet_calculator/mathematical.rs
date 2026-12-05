use crate::{engines::tabular::CellValue, error::AppError};

const TASK_ID: &str = "spreadsheet.calculator";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissingValuePolicy {
    Skip,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidValuePolicy {
    Skip,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumericPolicy {
    pub missing: MissingValuePolicy,
    pub invalid: InvalidValuePolicy,
}

impl Default for NumericPolicy {
    fn default() -> Self {
        Self {
            missing: MissingValuePolicy::Skip,
            invalid: InvalidValuePolicy::Error,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AggregateResult {
    pub value: Option<f64>,
    pub processed_values: usize,
    pub skipped_values: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairwiseMetric {
    Difference,
    Multiplication,
    Division,
    Percentage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
                        return Err(calculation_error(
                            "columns",
                            &format!("division by zero at data row {row}"),
                        ));
                    }
                    left / right
                }
                PairwiseMetric::Percentage => {
                    if right == 0.0 {
                        return Err(calculation_error(
                            "columns",
                            &format!("percentage denominator is zero at data row {row}"),
                        ));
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
    Some(values.iter().sum::<f64>() / values.len() as f64)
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
    Some(sum_squared_deviation / divisor)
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
        InvalidValuePolicy, MissingValuePolicy, NumericPolicy, PairwiseMetric, RankOrder,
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
