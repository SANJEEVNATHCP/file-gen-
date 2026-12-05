use crate::{
    engines::tabular::{CellValue, Table},
    error::AppError,
};
use serde::{Deserialize, Serialize};

use super::{
    mathematical::{aggregate, rank, AggregateMetric, AggregateResult, NumericPolicy, RankOrder},
    validation::{resolve_column, ColumnSelector},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogicalOperator {
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComparisonOperator {
    Equals,
    NotEquals,
    GreaterThan,
    GreaterThanOrEqual,
    LessThan,
    LessThanOrEqual,
    Contains,
    StartsWith,
    EndsWith,
    IsEmpty,
    IsNotEmpty,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ConditionValue {
    Text(String),
    Number(f64),
    Boolean(bool),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ConditionExpr {
    Predicate {
        column: ColumnSelector,
        operator: ComparisonOperator,
        #[serde(default)]
        value: Option<ConditionValue>,
    },
    Group {
        logic: LogicalOperator,
        conditions: Vec<ConditionExpr>,
    },
}

#[derive(Clone, Debug, PartialEq)]
enum ResolvedCondition {
    Predicate {
        column: usize,
        operator: ComparisonOperator,
        value: Option<ConditionValue>,
    },
    Group {
        logic: LogicalOperator,
        conditions: Vec<ResolvedCondition>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionalMetric {
    Count,
    Sum,
    Average,
}

pub fn conditional_aggregate(
    table: &Table,
    first_data_row: usize,
    conditions: &ConditionExpr,
    metric: ConditionalMetric,
    value_column: Option<usize>,
    policy: NumericPolicy,
) -> Result<AggregateResult, AppError> {
    if first_data_row > table.rows.len() {
        return Err(invalid_condition("worksheet", "invalid data row offset"));
    }
    let conditions = resolve_condition(conditions, table, first_data_row > 0)?;
    if metric != ConditionalMetric::Count && value_column.is_none() {
        return Err(invalid_condition(
            "value_column",
            "sum and average require a value column",
        ));
    }
    if value_column.is_some_and(|column| column >= table.width()) {
        return Err(invalid_condition(
            "value_column",
            "column index is outside the table",
        ));
    }

    let matching_rows = table.rows[first_data_row..]
        .iter()
        .filter(|row| matches_condition(row, &conditions))
        .collect::<Vec<_>>();

    match metric {
        ConditionalMetric::Count => Ok(AggregateResult {
            value: Some(matching_rows.len() as f64),
            processed_values: matching_rows.len(),
            skipped_values: 0,
        }),
        ConditionalMetric::Sum | ConditionalMetric::Average => {
            let values = matching_rows
                .iter()
                .map(|row| &row[value_column.unwrap()])
                .collect::<Vec<_>>();
            aggregate(
                &values,
                if metric == ConditionalMetric::Sum {
                    AggregateMetric::Sum
                } else {
                    AggregateMetric::Average
                },
                policy,
            )
        }
    }
}

pub fn percentage_by_condition(
    table: &Table,
    first_data_row: usize,
    conditions: &ConditionExpr,
) -> Result<Option<f64>, AppError> {
    if first_data_row > table.rows.len() {
        return Err(invalid_condition("worksheet", "invalid data row offset"));
    }
    let conditions = resolve_condition(conditions, table, first_data_row > 0)?;
    let rows = &table.rows[first_data_row..];
    if rows.is_empty() {
        return Ok(None);
    }
    let matches = rows
        .iter()
        .filter(|row| matches_condition(row, &conditions))
        .count();
    Ok(Some(matches as f64 / rows.len() as f64 * 100.0))
}

pub fn conditional_rank(
    table: &Table,
    first_data_row: usize,
    value_column: usize,
    conditions: &ConditionExpr,
    order: RankOrder,
    policy: NumericPolicy,
) -> Result<Vec<Option<usize>>, AppError> {
    if first_data_row > table.rows.len() {
        return Err(invalid_condition("worksheet", "invalid data row offset"));
    }
    if value_column >= table.width() {
        return Err(invalid_condition(
            "value_column",
            "column index is outside the table",
        ));
    }
    let conditions = resolve_condition(conditions, table, first_data_row > 0)?;
    let rows = &table.rows[first_data_row..];
    let selected = rows
        .iter()
        .filter(|row| matches_condition(row, &conditions))
        .map(|row| &row[value_column])
        .collect::<Vec<_>>();
    let selected_ranks = rank(&selected, order, policy)?;
    let mut result = vec![None; rows.len()];
    let mut next_rank = selected_ranks.into_iter();
    for (index, row) in rows.iter().enumerate() {
        if matches_condition(row, &conditions) {
            result[index] = next_rank.next().flatten();
        }
    }
    Ok(result)
}

fn resolve_condition(
    expression: &ConditionExpr,
    table: &Table,
    has_headers: bool,
) -> Result<ResolvedCondition, AppError> {
    match expression {
        ConditionExpr::Predicate {
            column,
            operator,
            value,
        } => {
            let column = resolve_column("spreadsheet.calculator", table, column, has_headers)?;
            let expects_value = !matches!(
                operator,
                ComparisonOperator::IsEmpty | ComparisonOperator::IsNotEmpty
            );
            if expects_value != value.is_some() {
                return Err(invalid_condition(
                    "conditions.value",
                    if expects_value {
                        "comparison requires a value"
                    } else {
                        "empty checks do not accept a value"
                    },
                ));
            }
            if matches!(
                operator,
                ComparisonOperator::Contains
                    | ComparisonOperator::StartsWith
                    | ComparisonOperator::EndsWith
            ) && !matches!(value, Some(ConditionValue::Text(_)))
            {
                return Err(invalid_condition(
                    "conditions.value",
                    "text operators require a text value",
                ));
            }
            if matches!(value, Some(ConditionValue::Number(number)) if !number.is_finite()) {
                return Err(invalid_condition(
                    "conditions.value",
                    "numeric condition must be finite",
                ));
            }
            Ok(ResolvedCondition::Predicate {
                column,
                operator: *operator,
                value: value.clone(),
            })
        }
        ConditionExpr::Group { logic, conditions } => {
            if conditions.is_empty() {
                return Err(invalid_condition(
                    "conditions",
                    "condition groups must not be empty",
                ));
            }
            Ok(ResolvedCondition::Group {
                logic: *logic,
                conditions: conditions
                    .iter()
                    .map(|condition| resolve_condition(condition, table, has_headers))
                    .collect::<Result<_, _>>()?,
            })
        }
    }
}

pub(super) fn condition_mask(
    table: &Table,
    first_data_row: usize,
    expression: &ConditionExpr,
    has_headers: bool,
) -> Result<Vec<bool>, AppError> {
    if first_data_row > table.rows.len() {
        return Err(invalid_condition("worksheet", "invalid data row offset"));
    }
    let resolved = resolve_condition(expression, table, has_headers)?;
    Ok(table.rows[first_data_row..]
        .iter()
        .map(|row| matches_condition(row, &resolved))
        .collect())
}

fn matches_condition(row: &[CellValue], expression: &ResolvedCondition) -> bool {
    match expression {
        ResolvedCondition::Predicate {
            column,
            operator,
            value,
        } => compare_cell(&row[*column], *operator, value.as_ref()),
        ResolvedCondition::Group { logic, conditions } => match logic {
            LogicalOperator::And => conditions
                .iter()
                .all(|condition| matches_condition(row, condition)),
            LogicalOperator::Or => conditions
                .iter()
                .any(|condition| matches_condition(row, condition)),
        },
    }
}

fn compare_cell(
    cell: &CellValue,
    operator: ComparisonOperator,
    value: Option<&ConditionValue>,
) -> bool {
    if operator == ComparisonOperator::IsEmpty {
        return cell.is_empty();
    }
    if operator == ComparisonOperator::IsNotEmpty {
        return !cell.is_empty();
    }

    if matches!(
        operator,
        ComparisonOperator::Contains
            | ComparisonOperator::StartsWith
            | ComparisonOperator::EndsWith
    ) {
        let (Some(ConditionValue::Text(needle)), Some(cell_value)) = (value, Some(cell.as_text()))
        else {
            return false;
        };
        return match operator {
            ComparisonOperator::Contains => cell_value.contains(needle),
            ComparisonOperator::StartsWith => cell_value.starts_with(needle),
            ComparisonOperator::EndsWith => cell_value.ends_with(needle),
            _ => false,
        };
    }

    match value {
        Some(ConditionValue::Number(expected)) => {
            let Some(actual) = numeric_cell(cell) else {
                return operator == ComparisonOperator::NotEquals;
            };
            compare_ordering(actual.total_cmp(expected), operator)
        }
        Some(ConditionValue::Boolean(expected)) => {
            let actual = match cell {
                CellValue::Boolean(value) => Some(*value),
                CellValue::Text(value) => match value.trim().to_ascii_lowercase().as_str() {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                },
                _ => None,
            };
            actual.map_or(operator == ComparisonOperator::NotEquals, |actual| {
                compare_ordering(actual.cmp(expected), operator)
            })
        }
        Some(ConditionValue::Text(expected)) => {
            let actual = cell.as_text();
            let comparison = actual.cmp(expected);
            match operator {
                ComparisonOperator::Equals => comparison.is_eq(),
                ComparisonOperator::NotEquals => comparison.is_ne(),
                _ => compare_ordering(comparison, operator),
            }
        }
        None => false,
    }
}

fn numeric_cell(cell: &CellValue) -> Option<f64> {
    let value = match cell {
        CellValue::Integer(value) => *value as f64,
        CellValue::Number(value) => *value,
        CellValue::Text(value) => value.trim().parse::<f64>().ok()?,
        CellValue::Empty | CellValue::Boolean(_) => return None,
    };
    value.is_finite().then_some(value)
}

fn compare_ordering(ordering: std::cmp::Ordering, operator: ComparisonOperator) -> bool {
    match operator {
        ComparisonOperator::Equals => ordering.is_eq(),
        ComparisonOperator::NotEquals => !ordering.is_eq(),
        ComparisonOperator::GreaterThan => ordering.is_gt(),
        ComparisonOperator::GreaterThanOrEqual => !ordering.is_lt(),
        ComparisonOperator::LessThan => ordering.is_lt(),
        ComparisonOperator::LessThanOrEqual => !ordering.is_gt(),
        _ => false,
    }
}

fn invalid_condition(parameter: &str, detail: &str) -> AppError {
    AppError::InvalidParameters {
        parameter: parameter.to_owned(),
        detail: format!("spreadsheet.calculator: {detail}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        conditional_aggregate, percentage_by_condition, ComparisonOperator, ConditionExpr,
        ConditionValue, ConditionalMetric, LogicalOperator,
    };
    use crate::engines::{
        spreadsheet_calculator::{ColumnSelector, NumericPolicy},
        tabular::{CellValue, Table},
    };

    fn table() -> Table {
        Table::new(
            "test",
            vec![
                vec![
                    CellValue::from_text("Department"),
                    CellValue::from_text("Salary"),
                    CellValue::from_text("Active"),
                ],
                vec![
                    CellValue::from_text("IT"),
                    CellValue::from_text("30000"),
                    CellValue::Boolean(true),
                ],
                vec![
                    CellValue::from_text("HR"),
                    CellValue::from_text("25000"),
                    CellValue::Boolean(false),
                ],
                vec![
                    CellValue::from_text("IT"),
                    CellValue::from_text("40000"),
                    CellValue::Boolean(true),
                ],
            ],
        )
        .expect("condition table should be valid")
    }

    fn predicate(
        column: &str,
        operator: ComparisonOperator,
        value: ConditionValue,
    ) -> ConditionExpr {
        ConditionExpr::Predicate {
            column: ColumnSelector::Name(column.to_owned()),
            operator,
            value: Some(value),
        }
    }

    #[test]
    fn evaluates_and_or_groups_for_conditional_aggregates() {
        let table = table();
        let expression = ConditionExpr::Group {
            logic: LogicalOperator::And,
            conditions: vec![
                predicate(
                    "Department",
                    ComparisonOperator::Equals,
                    ConditionValue::Text("IT".to_owned()),
                ),
                ConditionExpr::Group {
                    logic: LogicalOperator::Or,
                    conditions: vec![
                        predicate(
                            "Salary",
                            ComparisonOperator::GreaterThan,
                            ConditionValue::Number(35000.0),
                        ),
                        predicate(
                            "Active",
                            ComparisonOperator::Equals,
                            ConditionValue::Boolean(true),
                        ),
                    ],
                },
            ],
        };
        let result = conditional_aggregate(
            &table,
            1,
            &expression,
            ConditionalMetric::Sum,
            Some(1),
            NumericPolicy::default(),
        )
        .expect("conditional sum should succeed");

        assert_eq!(result.value, Some(70000.0));
        assert_eq!(result.processed_values, 2);
    }

    #[test]
    fn calculates_conditional_count_and_percentage() {
        let table = table();
        let expression = predicate(
            "Department",
            ComparisonOperator::Equals,
            ConditionValue::Text("IT".to_owned()),
        );
        let count = conditional_aggregate(
            &table,
            1,
            &expression,
            ConditionalMetric::Count,
            None,
            NumericPolicy::default(),
        )
        .expect("conditional count should succeed");
        assert_eq!(count.value, Some(2.0));
        let percentage = percentage_by_condition(&table, 1, &expression)
            .unwrap()
            .expect("non-empty data should have a percentage");
        assert!((percentage - 200.0 / 3.0).abs() < 1e-12);
    }

    #[test]
    fn rejects_empty_condition_groups() {
        let table = table();
        let expression = ConditionExpr::Group {
            logic: LogicalOperator::And,
            conditions: Vec::new(),
        };

        assert!(conditional_aggregate(
            &table,
            1,
            &expression,
            ConditionalMetric::Count,
            None,
            NumericPolicy::default()
        )
        .is_err());
    }
}
