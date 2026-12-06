use std::collections::HashMap;

use crate::{engines::tabular::CellValue, error::AppError};
use serde::{Deserialize, Serialize};

use super::mathematical::{average, numeric_value, variance, NumericPolicy};

const MAX_PERCENTILES: usize = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutlierMethod {
    TukeyIqr,
    ZScore,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frequency {
    pub value: f64,
    pub count: usize,
    pub percentage: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Percentile {
    pub percentile: f64,
    pub value: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outlier {
    pub data_row: usize,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StatisticsSummary {
    pub count: usize,
    pub missing_count: usize,
    pub invalid_count: usize,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub mean: Option<f64>,
    pub median: Option<f64>,
    pub modes: Vec<f64>,
    pub first_quartile: Option<f64>,
    pub third_quartile: Option<f64>,
    pub variance_population: Option<f64>,
    pub variance_sample: Option<f64>,
    pub standard_deviation_population: Option<f64>,
    pub standard_deviation_sample: Option<f64>,
    pub percentiles: Vec<Percentile>,
    pub frequency: Vec<Frequency>,
    pub outliers: Vec<Outlier>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CorrelationResult {
    pub paired_count: usize,
    pub coefficient: Option<f64>,
}

pub fn summarize(
    values: &[&CellValue],
    policy: NumericPolicy,
    percentiles: &[f64],
    outlier_method: OutlierMethod,
    outlier_threshold: Option<f64>,
) -> Result<StatisticsSummary, AppError> {
    if percentiles.len() > MAX_PERCENTILES {
        return Err(statistics_error(
            "percentiles",
            "at most 1000 percentiles may be requested",
        ));
    }
    if percentiles
        .iter()
        .any(|percentile| !percentile.is_finite() || !(0.0..=100.0).contains(percentile))
    {
        return Err(statistics_error(
            "percentiles",
            "percentiles must be finite values from 0 through 100",
        ));
    }
    if outlier_threshold.is_some_and(|threshold| !threshold.is_finite() || threshold <= 0.0) {
        return Err(statistics_error(
            "outlier_threshold",
            "outlier threshold must be a finite positive value",
        ));
    }

    let mut numeric = Vec::with_capacity(values.len());
    let mut rows = Vec::with_capacity(values.len());
    let mut missing_count = 0;
    let mut invalid_count = 0;
    for (index, cell) in values.iter().enumerate() {
        match numeric_value(cell, index + 1, policy)? {
            Some(value) => {
                numeric.push(value);
                rows.push((index + 1, value));
            }
            None if cell.is_empty() => missing_count += 1,
            None => invalid_count += 1,
        }
    }

    let mut sorted = numeric.clone();
    sorted.sort_by(f64::total_cmp);
    let median = quantile(&sorted, 50.0);
    let first_quartile = quantile(&sorted, 25.0);
    let third_quartile = quantile(&sorted, 75.0);
    let frequency = frequencies(&numeric);
    let maximum_frequency = frequency.iter().map(|entry| entry.count).max().unwrap_or(1);
    let modes = if maximum_frequency > 1 {
        frequency
            .iter()
            .filter(|entry| entry.count == maximum_frequency)
            .map(|entry| entry.value)
            .collect()
    } else {
        Vec::new()
    };
    let mean = average(&numeric);
    let variance_population = variance(&numeric, false);
    let variance_sample = variance(&numeric, true);
    let outliers = match outlier_method {
        OutlierMethod::TukeyIqr => tukey_outliers(&rows, first_quartile, third_quartile)?,
        OutlierMethod::ZScore => zscore_outliers(
            &rows,
            mean,
            variance_population.map(f64::sqrt),
            outlier_threshold.unwrap_or(3.0),
        )?,
    };

    let result = StatisticsSummary {
        count: numeric.len(),
        missing_count,
        invalid_count,
        minimum: sorted.first().copied(),
        maximum: sorted.last().copied(),
        mean,
        median,
        modes,
        first_quartile,
        third_quartile,
        variance_population,
        variance_sample,
        standard_deviation_population: variance_population.map(f64::sqrt),
        standard_deviation_sample: variance_sample.map(f64::sqrt),
        percentiles: percentiles
            .iter()
            .map(|percentile| Percentile {
                percentile: *percentile,
                value: quantile(&sorted, *percentile),
            })
            .collect(),
        frequency,
        outliers,
    };
    if [
        result.minimum,
        result.maximum,
        result.mean,
        result.median,
        result.first_quartile,
        result.third_quartile,
        result.variance_population,
        result.variance_sample,
        result.standard_deviation_population,
        result.standard_deviation_sample,
    ]
    .into_iter()
    .flatten()
    .any(|value| !value.is_finite())
        || result
            .percentiles
            .iter()
            .filter_map(|percentile| percentile.value)
            .any(|value| !value.is_finite())
        || result
            .frequency
            .iter()
            .any(|entry| !entry.percentage.is_finite())
    {
        return Err(statistics_error(
            "values",
            "statistics produced a non-finite numeric result",
        ));
    }
    Ok(result)
}

pub fn correlation(
    left: &[&CellValue],
    right: &[&CellValue],
    policy: NumericPolicy,
) -> Result<CorrelationResult, AppError> {
    if left.len() != right.len() {
        return Err(statistics_error(
            "columns",
            "selected columns must have the same number of rows",
        ));
    }

    let mut count = 0.0;
    let mut mean_left = 0.0;
    let mut mean_right = 0.0;
    let mut covariance = 0.0;
    let mut left_sum_squared = 0.0;
    let mut right_sum_squared = 0.0;
    for (index, (left, right)) in left.iter().zip(right).enumerate() {
        let row = index + 1;
        let left = numeric_value(left, row, policy)?;
        let right = numeric_value(right, row, policy)?;
        let (Some(left), Some(right)) = (left, right) else {
            continue;
        };
        count += 1.0;
        let delta_left = left - mean_left;
        let delta_right = right - mean_right;
        mean_left += delta_left / count;
        mean_right += delta_right / count;
        covariance += delta_left * (right - mean_right);
        left_sum_squared += delta_left * (left - mean_left);
        right_sum_squared += delta_right * (right - mean_right);
    }

    let coefficient = if count < 2.0 || left_sum_squared == 0.0 || right_sum_squared == 0.0 {
        None
    } else {
        let value = covariance / (left_sum_squared * right_sum_squared).sqrt();
        if value.is_finite() {
            Some(value.clamp(-1.0, 1.0))
        } else {
            None
        }
    };

    Ok(CorrelationResult {
        paired_count: count as usize,
        coefficient,
    })
}

fn quantile(sorted: &[f64], percentile: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let position = percentile / 100.0 * (sorted.len() - 1) as f64;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    if lower == upper {
        Some(sorted[lower])
    } else {
        let weight = position - lower as f64;
        Some(sorted[lower] * (1.0 - weight) + sorted[upper] * weight)
    }
}

fn frequencies(values: &[f64]) -> Vec<Frequency> {
    let mut counts = HashMap::<u64, (f64, usize)>::new();
    for value in values {
        let key = if *value == 0.0 {
            0.0_f64.to_bits()
        } else {
            value.to_bits()
        };
        counts
            .entry(key)
            .and_modify(|(_, count)| *count += 1)
            .or_insert((*value, 1));
    }
    let mut result = counts
        .into_values()
        .map(|(value, count)| Frequency {
            value,
            count,
            percentage: if values.is_empty() {
                0.0
            } else {
                count as f64 / values.len() as f64 * 100.0
            },
        })
        .collect::<Vec<_>>();
    result.sort_by(|left, right| left.value.total_cmp(&right.value));
    result
}

fn tukey_outliers(
    rows: &[(usize, f64)],
    first_quartile: Option<f64>,
    third_quartile: Option<f64>,
) -> Result<Vec<Outlier>, AppError> {
    let (Some(first_quartile), Some(third_quartile)) = (first_quartile, third_quartile) else {
        return Ok(Vec::new());
    };
    let spread = third_quartile - first_quartile;
    let lower_fence = first_quartile - 1.5 * spread;
    let upper_fence = third_quartile + 1.5 * spread;
    if !spread.is_finite() || !lower_fence.is_finite() || !upper_fence.is_finite() {
        return Err(statistics_error("values", "outlier fences are not finite"));
    }
    Ok(rows
        .iter()
        .filter(|(_, value)| *value < lower_fence || *value > upper_fence)
        .map(|(data_row, value)| Outlier {
            data_row: *data_row,
            value: *value,
        })
        .collect())
}

fn zscore_outliers(
    rows: &[(usize, f64)],
    mean: Option<f64>,
    standard_deviation: Option<f64>,
    threshold: f64,
) -> Result<Vec<Outlier>, AppError> {
    let (Some(mean), Some(standard_deviation)) = (mean, standard_deviation) else {
        return Ok(Vec::new());
    };
    if standard_deviation == 0.0 {
        return Ok(Vec::new());
    }
    let cutoff = standard_deviation * threshold;
    if !cutoff.is_finite() {
        return Err(statistics_error(
            "values",
            "outlier threshold is not finite",
        ));
    }
    Ok(rows
        .iter()
        .filter(|(_, value)| (value - mean).abs() > cutoff)
        .map(|(data_row, value)| Outlier {
            data_row: *data_row,
            value: *value,
        })
        .collect())
}

fn statistics_error(parameter: &str, detail: &str) -> AppError {
    AppError::InvalidParameters {
        parameter: parameter.to_owned(),
        detail: format!("spreadsheet.calculator: {detail}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{correlation, summarize, OutlierMethod};
    use crate::engines::{
        spreadsheet_calculator::{InvalidValuePolicy, MissingValuePolicy, NumericPolicy},
        tabular::CellValue,
    };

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
            invalid: InvalidValuePolicy::Skip,
            ..NumericPolicy::default()
        }
    }

    #[test]
    fn calculates_descriptive_statistics_percentiles_and_tukey_outliers() {
        let values = cells(&["1", "2", "2", "3", "100", ""]);
        let result = summarize(
            &refs(&values),
            policy(),
            &[0.0, 90.0, 100.0],
            OutlierMethod::TukeyIqr,
            None,
        )
        .expect("statistics should succeed");

        assert_eq!(result.count, 5);
        assert_eq!(result.missing_count, 1);
        assert_eq!(result.median, Some(2.0));
        assert_eq!(result.modes, vec![2.0]);
        assert_eq!(result.first_quartile, Some(2.0));
        assert_eq!(result.third_quartile, Some(3.0));
        assert!((result.percentiles[1].value.unwrap() - 61.2).abs() < 1e-12);
        assert_eq!(result.outliers.len(), 1);
        assert_eq!(result.outliers[0].value, 100.0);
        assert_eq!(
            result
                .frequency
                .iter()
                .map(|item| item.count)
                .sum::<usize>(),
            5
        );
    }

    #[test]
    fn returns_unavailable_statistics_for_empty_or_constant_data() {
        let empty = summarize(&[], policy(), &[50.0], OutlierMethod::TukeyIqr, None)
            .expect("empty statistics should be represented");
        assert_eq!(empty.count, 0);
        assert_eq!(empty.median, None);
        assert_eq!(empty.percentiles[0].value, None);

        let values = cells(&["4", "4", "4"]);
        let correlation = correlation(&refs(&values), &refs(&values), policy())
            .expect("constant correlation should be represented");
        assert_eq!(correlation.coefficient, None);
    }

    #[test]
    fn calculates_pearson_correlation_with_pairwise_missing_values() {
        let left = cells(&["1", "2", "3", ""]);
        let right = cells(&["2", "4", "6", "8"]);
        let result =
            correlation(&refs(&left), &refs(&right), policy()).expect("correlation should succeed");

        assert_eq!(result.paired_count, 3);
        assert!((result.coefficient.unwrap() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn validates_requested_percentiles() {
        let values = cells(&["1"]);
        assert!(summarize(
            &refs(&values),
            policy(),
            &[101.0],
            OutlierMethod::TukeyIqr,
            None
        )
        .is_err());
        assert!(summarize(
            &refs(&values),
            policy(),
            &vec![50.0; 1_001],
            OutlierMethod::TukeyIqr,
            None
        )
        .is_err());
    }

    #[test]
    fn detects_zscore_outliers_with_a_configurable_threshold() {
        let values = cells(&["10", "10", "10", "10", "100"]);
        let result = summarize(
            &refs(&values),
            policy(),
            &[],
            OutlierMethod::ZScore,
            Some(1.5),
        )
        .expect("z-score statistics should succeed");

        assert_eq!(result.outliers.len(), 1);
        assert_eq!(result.outliers[0].value, 100.0);
        assert!(summarize(
            &refs(&values),
            policy(),
            &[],
            OutlierMethod::ZScore,
            Some(0.0)
        )
        .is_err());
    }
}
