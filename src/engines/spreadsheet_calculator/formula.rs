use crate::{
    engines::tabular::{CellValue, Table},
    error::AppError,
};
use serde::{Deserialize, Serialize};

use super::{
    conditional::{condition_mask, ConditionExpr},
    mathematical::{aggregate, AggregateMetric, NumericPolicy},
    validation::{resolve_column, ColumnSelector},
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum FormulaExpr {
    Number(f64),
    Text(String),
    Boolean(bool),
    Column(ColumnSelector),
    Cell {
        column: ColumnSelector,
        data_row: usize,
    },
    Call(FormulaCall),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "function", content = "args", rename_all = "snake_case")]
pub enum FormulaCall {
    Sum(Box<FormulaExpr>),
    Average(Box<FormulaExpr>),
    Minimum(Box<FormulaExpr>),
    Maximum(Box<FormulaExpr>),
    Count(Box<FormulaExpr>),
    If {
        conditions: ConditionExpr,
        when_true: Box<FormulaExpr>,
        when_false: Box<FormulaExpr>,
    },
    CountIf(ConditionExpr),
    SumIf {
        column: ColumnSelector,
        conditions: ConditionExpr,
    },
    Round {
        value: Box<FormulaExpr>,
        digits: u8,
    },
    Abs(Box<FormulaExpr>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum FormulaValue {
    Empty,
    Number(f64),
    Text(String),
    Boolean(bool),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum FormulaResult {
    Scalar(FormulaValue),
    Rows(Vec<FormulaValue>),
}

pub fn evaluate_formula(
    expression: &FormulaExpr,
    table: &Table,
    first_data_row: usize,
    has_headers: bool,
    policy: NumericPolicy,
) -> Result<FormulaResult, AppError> {
    if first_data_row > table.rows.len() {
        return Err(formula_error("worksheet", "invalid data row offset"));
    }
    evaluate(expression, table, first_data_row, has_headers, policy)
}

fn evaluate(
    expression: &FormulaExpr,
    table: &Table,
    first_data_row: usize,
    has_headers: bool,
    policy: NumericPolicy,
) -> Result<FormulaResult, AppError> {
    match expression {
        FormulaExpr::Number(value) if value.is_finite() => {
            Ok(FormulaResult::Scalar(FormulaValue::Number(*value)))
        }
        FormulaExpr::Number(_) => Err(formula_error("formula", "numeric literal must be finite")),
        FormulaExpr::Text(value) => Ok(FormulaResult::Scalar(FormulaValue::Text(value.clone()))),
        FormulaExpr::Boolean(value) => Ok(FormulaResult::Scalar(FormulaValue::Boolean(*value))),
        FormulaExpr::Column(column) => {
            let column = resolve_column("spreadsheet.calculator", table, column, has_headers)?;
            Ok(FormulaResult::Rows(
                table.rows[first_data_row..]
                    .iter()
                    .map(|row| from_cell(&row[column]))
                    .collect::<Result<_, _>>()?,
            ))
        }
        FormulaExpr::Cell { column, data_row } => {
            let column = resolve_column("spreadsheet.calculator", table, column, has_headers)?;
            let row = data_row
                .checked_sub(1)
                .and_then(|row| first_data_row.checked_add(row))
                .filter(|row| *row < table.rows.len())
                .ok_or_else(|| formula_error("formula.cell", "cell row is out of range"))?;
            Ok(FormulaResult::Scalar(from_cell(&table.rows[row][column])?))
        }
        FormulaExpr::Call(call) => evaluate_call(call, table, first_data_row, has_headers, policy),
    }
}

fn evaluate_call(
    call: &FormulaCall,
    table: &Table,
    first_data_row: usize,
    has_headers: bool,
    policy: NumericPolicy,
) -> Result<FormulaResult, AppError> {
    match call {
        FormulaCall::Sum(value)
        | FormulaCall::Average(value)
        | FormulaCall::Minimum(value)
        | FormulaCall::Maximum(value)
        | FormulaCall::Count(value) => {
            let evaluated = evaluate(value, table, first_data_row, has_headers, policy)?;
            let values = into_rows(evaluated, table.rows.len() - first_data_row);
            let cells = values.iter().map(to_cell).collect::<Vec<_>>();
            let references = cells.iter().collect::<Vec<_>>();
            let metric = match call {
                FormulaCall::Sum(_) => AggregateMetric::Sum,
                FormulaCall::Average(_) => AggregateMetric::Average,
                FormulaCall::Minimum(_) => AggregateMetric::Minimum,
                FormulaCall::Maximum(_) => AggregateMetric::Maximum,
                FormulaCall::Count(_) => AggregateMetric::CountNumeric,
                _ => unreachable!(),
            };
            let result = aggregate(&references, metric, policy)?;
            Ok(FormulaResult::Scalar(
                result
                    .value
                    .map_or(FormulaValue::Empty, FormulaValue::Number),
            ))
        }
        FormulaCall::CountIf(conditions) => {
            let mask = condition_mask(table, first_data_row, conditions, has_headers)?;
            Ok(FormulaResult::Scalar(FormulaValue::Number(
                mask.iter().filter(|matches| **matches).count() as f64,
            )))
        }
        FormulaCall::SumIf { column, conditions } => {
            let column = resolve_column("spreadsheet.calculator", table, column, has_headers)?;
            let mask = condition_mask(table, first_data_row, conditions, has_headers)?;
            let cells = table.rows[first_data_row..]
                .iter()
                .zip(mask)
                .filter(|(_, matches)| *matches)
                .map(|(row, _)| &row[column])
                .collect::<Vec<_>>();
            let result = aggregate(&cells, AggregateMetric::Sum, policy)?;
            Ok(FormulaResult::Scalar(
                result
                    .value
                    .map_or(FormulaValue::Empty, FormulaValue::Number),
            ))
        }
        FormulaCall::If {
            conditions,
            when_true,
            when_false,
        } => evaluate_if(
            conditions,
            when_true,
            when_false,
            table,
            first_data_row,
            has_headers,
            policy,
        ),
        FormulaCall::Round { value, digits } => {
            if *digits > 15 {
                return Err(formula_error(
                    "digits",
                    "rounding precision must be 0 through 15",
                ));
            }
            map_values(
                evaluate(value, table, first_data_row, has_headers, policy)?,
                |value| {
                    let Some(number) = formula_number(value)? else {
                        return Ok(FormulaValue::Empty);
                    };
                    let factor = 10_f64.powi(i32::from(*digits));
                    let rounded = (number * factor).round() / factor;
                    if !rounded.is_finite() {
                        return Err(formula_error("formula", "ROUND result is not finite"));
                    }
                    Ok(FormulaValue::Number(rounded))
                },
            )
        }
        FormulaCall::Abs(value) => map_values(
            evaluate(value, table, first_data_row, has_headers, policy)?,
            |value| {
                let Some(number) = formula_number(value)? else {
                    return Ok(FormulaValue::Empty);
                };
                Ok(FormulaValue::Number(number.abs()))
            },
        ),
    }
}

fn evaluate_if(
    conditions: &ConditionExpr,
    when_true: &FormulaExpr,
    when_false: &FormulaExpr,
    table: &Table,
    first_data_row: usize,
    has_headers: bool,
    policy: NumericPolicy,
) -> Result<FormulaResult, AppError> {
    let mask = condition_mask(table, first_data_row, conditions, has_headers)?;
    let mut values = Vec::with_capacity(mask.len());
    for (row, matches) in mask.into_iter().enumerate() {
        let branch = if matches { when_true } else { when_false };
        values.push(evaluate_at(
            branch,
            row,
            table,
            first_data_row,
            has_headers,
            policy,
        )?);
    }
    Ok(FormulaResult::Rows(values))
}

fn evaluate_at(
    expression: &FormulaExpr,
    row: usize,
    table: &Table,
    first_data_row: usize,
    has_headers: bool,
    policy: NumericPolicy,
) -> Result<FormulaValue, AppError> {
    match expression {
        FormulaExpr::Number(value) if value.is_finite() => Ok(FormulaValue::Number(*value)),
        FormulaExpr::Number(_) => Err(formula_error("formula", "numeric literal must be finite")),
        FormulaExpr::Text(value) => Ok(FormulaValue::Text(value.clone())),
        FormulaExpr::Boolean(value) => Ok(FormulaValue::Boolean(*value)),
        FormulaExpr::Column(column) => {
            let column = resolve_column("spreadsheet.calculator", table, column, has_headers)?;
            let row = first_data_row
                .checked_add(row)
                .filter(|row| *row < table.rows.len())
                .ok_or_else(|| formula_error("formula.column", "column row is out of range"))?;
            from_cell(&table.rows[row][column])
        }
        FormulaExpr::Cell { column, data_row } => {
            let column = resolve_column("spreadsheet.calculator", table, column, has_headers)?;
            let row = data_row
                .checked_sub(1)
                .and_then(|row| first_data_row.checked_add(row))
                .filter(|row| *row < table.rows.len())
                .ok_or_else(|| formula_error("formula.cell", "cell row is out of range"))?;
            from_cell(&table.rows[row][column])
        }
        FormulaExpr::Call(FormulaCall::If {
            conditions,
            when_true,
            when_false,
        }) => {
            let result = evaluate_if(
                conditions,
                when_true,
                when_false,
                table,
                first_data_row,
                has_headers,
                policy,
            )?;
            scalar_at(result, row, table.rows.len().saturating_sub(first_data_row))
        }
        FormulaExpr::Call(call) => match call {
            FormulaCall::Round { value, digits } => {
                if *digits > 15 {
                    return Err(formula_error(
                        "digits",
                        "rounding precision must be 0 through 15",
                    ));
                }
                let value = evaluate_at(value, row, table, first_data_row, has_headers, policy)?;
                let Some(number) = formula_number(value)? else {
                    return Ok(FormulaValue::Empty);
                };
                let factor = 10_f64.powi(i32::from(*digits));
                let rounded = (number * factor).round() / factor;
                if !rounded.is_finite() {
                    return Err(formula_error("formula", "ROUND result is not finite"));
                }
                Ok(FormulaValue::Number(rounded))
            }
            FormulaCall::Abs(value) => {
                let value = evaluate_at(value, row, table, first_data_row, has_headers, policy)?;
                let Some(number) = formula_number(value)? else {
                    return Ok(FormulaValue::Empty);
                };
                Ok(FormulaValue::Number(number.abs()))
            }
            _ => {
                let result = evaluate_call(call, table, first_data_row, has_headers, policy)?;
                scalar_at(result, row, table.rows.len().saturating_sub(first_data_row))
            }
        },
    }
}

fn scalar_at(
    result: FormulaResult,
    row: usize,
    row_count: usize,
) -> Result<FormulaValue, AppError> {
    match result {
        FormulaResult::Scalar(value) => Ok(value),
        FormulaResult::Rows(values) => values.into_iter().nth(row).ok_or_else(|| {
            formula_error(
                "formula",
                &format!("row {row} is outside the result range of {row_count} rows"),
            )
        }),
    }
}

fn into_rows(value: FormulaResult, row_count: usize) -> Vec<FormulaValue> {
    match value {
        FormulaResult::Scalar(value) => vec![value; row_count],
        FormulaResult::Rows(values) => values,
    }
}

fn map_values(
    value: FormulaResult,
    mut map: impl FnMut(FormulaValue) -> Result<FormulaValue, AppError>,
) -> Result<FormulaResult, AppError> {
    match value {
        FormulaResult::Scalar(value) => Ok(FormulaResult::Scalar(map(value)?)),
        FormulaResult::Rows(values) => Ok(FormulaResult::Rows(
            values.into_iter().map(map).collect::<Result<_, _>>()?,
        )),
    }
}

fn formula_number(value: FormulaValue) -> Result<Option<f64>, AppError> {
    match value {
        FormulaValue::Number(value) if value.is_finite() => Ok(Some(value)),
        FormulaValue::Text(value) => {
            let number = value
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .ok_or_else(|| formula_error("formula", "function requires a numeric value"))?;
            Ok(Some(number))
        }
        FormulaValue::Empty => Ok(None),
        FormulaValue::Number(_) | FormulaValue::Boolean(_) => Err(formula_error(
            "formula",
            "function requires a finite numeric value",
        )),
    }
}

fn from_cell(cell: &CellValue) -> Result<FormulaValue, AppError> {
    match cell {
        CellValue::Empty => Ok(FormulaValue::Empty),
        CellValue::Text(value) => Ok(FormulaValue::Text(value.clone())),
        CellValue::Integer(value) => Ok(FormulaValue::Number(*value as f64)),
        CellValue::Number(value) if value.is_finite() => Ok(FormulaValue::Number(*value)),
        CellValue::Number(_) => Err(formula_error("formula.cell", "cell value is not finite")),
        CellValue::Boolean(value) => Ok(FormulaValue::Boolean(*value)),
    }
}

fn to_cell(value: &FormulaValue) -> CellValue {
    match value {
        FormulaValue::Empty => CellValue::Empty,
        FormulaValue::Number(value) => CellValue::Number(*value),
        FormulaValue::Text(value) => CellValue::from_text(value),
        FormulaValue::Boolean(value) => CellValue::Boolean(*value),
    }
}

fn formula_error(parameter: &str, detail: &str) -> AppError {
    AppError::InvalidParameters {
        parameter: parameter.to_owned(),
        detail: format!("spreadsheet.calculator: {detail}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{evaluate_formula, FormulaCall, FormulaExpr, FormulaResult, FormulaValue};
    use crate::engines::{
        spreadsheet_calculator::{
            ColumnSelector, ComparisonOperator, ConditionExpr, ConditionValue, NumericPolicy,
        },
        tabular::{CellValue, Table},
    };

    fn table() -> Table {
        Table::new(
            "test",
            vec![
                vec![CellValue::from_text("Amount"), CellValue::from_text("Type")],
                vec![CellValue::from_text("1.234"), CellValue::from_text("A")],
                vec![CellValue::from_text("-2.5"), CellValue::from_text("B")],
            ],
        )
        .expect("formula table should be valid")
    }

    fn type_a() -> ConditionExpr {
        ConditionExpr::Predicate {
            column: ColumnSelector::Name("Type".to_owned()),
            operator: ComparisonOperator::Equals,
            value: Some(ConditionValue::Text("A".to_owned())),
        }
    }

    #[test]
    fn evaluates_aggregate_and_conditional_formula_functions() {
        let table = table();
        let sum = evaluate_formula(
            &FormulaExpr::Call(FormulaCall::Sum(Box::new(FormulaExpr::Column(
                ColumnSelector::Name("Amount".to_owned()),
            )))),
            &table,
            1,
            true,
            NumericPolicy::default(),
        )
        .expect("SUM should succeed");
        assert_eq!(sum, FormulaResult::Scalar(FormulaValue::Number(-1.266)));

        let count_if = evaluate_formula(
            &FormulaExpr::Call(FormulaCall::CountIf(type_a())),
            &table,
            1,
            true,
            NumericPolicy::default(),
        )
        .expect("COUNTIF should succeed");
        assert_eq!(count_if, FormulaResult::Scalar(FormulaValue::Number(1.0)));

        let sum_if = evaluate_formula(
            &FormulaExpr::Call(FormulaCall::SumIf {
                column: ColumnSelector::Name("Amount".to_owned()),
                conditions: type_a(),
            }),
            &table,
            1,
            true,
            NumericPolicy::default(),
        )
        .expect("SUMIF should succeed");
        assert_eq!(sum_if, FormulaResult::Scalar(FormulaValue::Number(1.234)));
    }

    #[test]
    fn evaluates_if_round_and_abs_as_typed_values() {
        let table = table();
        let expression = FormulaExpr::Call(FormulaCall::Round {
            value: Box::new(FormulaExpr::Call(FormulaCall::If {
                conditions: type_a(),
                when_true: Box::new(FormulaExpr::Call(FormulaCall::Abs(Box::new(
                    FormulaExpr::Column(ColumnSelector::Name("Amount".to_owned())),
                )))),
                when_false: Box::new(FormulaExpr::Number(0.0)),
            })),
            digits: 2,
        });
        let result = evaluate_formula(&expression, &table, 1, true, NumericPolicy::default())
            .expect("IF/ROUND/ABS should succeed");

        assert_eq!(
            result,
            FormulaResult::Rows(vec![FormulaValue::Number(1.23), FormulaValue::Number(0.0)])
        );
    }

    #[test]
    fn if_does_not_evaluate_the_unselected_branch() {
        let table = Table::new(
            "test",
            vec![
                vec![CellValue::from_text("Type"), CellValue::from_text("Amount")],
                vec![CellValue::from_text("A"), CellValue::Number(5.0)],
                vec![CellValue::from_text("A"), CellValue::Number(7.0)],
            ],
        )
        .expect("formula table should be valid");
        let expression = FormulaExpr::Call(FormulaCall::If {
            conditions: type_a(),
            when_true: Box::new(FormulaExpr::Column(ColumnSelector::Index(2))),
            when_false: Box::new(FormulaExpr::Cell {
                column: ColumnSelector::Index(2),
                data_row: 99,
            }),
        });

        let result = evaluate_formula(&expression, &table, 1, true, NumericPolicy::default())
            .expect("unselected branch should not be evaluated");
        assert_eq!(
            result,
            FormulaResult::Rows(vec![FormulaValue::Number(5.0), FormulaValue::Number(7.0)])
        );
    }

    #[test]
    fn rejects_invalid_cell_references_and_non_finite_literals() {
        assert!(evaluate_formula(
            &FormulaExpr::Cell {
                column: ColumnSelector::Index(1),
                data_row: 99,
            },
            &table(),
            1,
            true,
            NumericPolicy::default()
        )
        .is_err());
        assert!(evaluate_formula(
            &FormulaExpr::Number(f64::NAN),
            &table(),
            1,
            true,
            NumericPolicy::default()
        )
        .is_err());
    }
}
