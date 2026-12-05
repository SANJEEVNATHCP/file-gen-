use crate::{engines::tabular::Table, error::AppError};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ColumnSelector {
    Index(usize),
    Name(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "issue", rename_all = "snake_case")]
pub enum HeaderIssue {
    Missing {
        column_index: usize,
    },
    Duplicate {
        name: String,
        column_indexes: Vec<usize>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HeaderInspection {
    pub issues: Vec<HeaderIssue>,
}

pub(crate) fn inspect_headers(table: &Table, has_headers: bool) -> HeaderInspection {
    if !has_headers || table.rows.is_empty() {
        return HeaderInspection::default();
    }

    let mut issues = Vec::new();
    let mut names: Vec<(String, Vec<usize>)> = Vec::new();
    for (column_index, value) in table.rows[0].iter().enumerate() {
        let name = value.as_text();
        if value.is_empty() {
            issues.push(HeaderIssue::Missing {
                column_index: column_index + 1,
            });
            continue;
        }

        if let Some((_, indexes)) = names.iter_mut().find(|(existing, _)| existing == &name) {
            indexes.push(column_index + 1);
        } else {
            names.push((name, vec![column_index + 1]));
        }
    }

    issues.extend(names.into_iter().filter_map(|(name, column_indexes)| {
        (column_indexes.len() > 1).then_some(HeaderIssue::Duplicate {
            name,
            column_indexes,
        })
    }));

    HeaderInspection { issues }
}

pub(crate) fn resolve_column(
    task_id: &str,
    table: &Table,
    selector: &ColumnSelector,
    has_headers: bool,
) -> Result<usize, AppError> {
    match selector {
        ColumnSelector::Index(index) => index
            .checked_sub(1)
            .filter(|index| *index < table.width())
            .ok_or_else(|| invalid_column(task_id, "column index is out of range")),
        ColumnSelector::Name(name) => {
            if !has_headers || table.rows.is_empty() {
                return Err(invalid_column(task_id, "column names require a header row"));
            }

            let matches = table.rows[0]
                .iter()
                .enumerate()
                .filter(|(_, header)| header.as_text() == *name)
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            match matches.as_slice() {
                [index] => Ok(*index),
                [] => Err(invalid_column(task_id, "header was not found")),
                _ => Err(invalid_column(
                    task_id,
                    "header is ambiguous; use its one-based column index",
                )),
            }
        }
    }
}

fn invalid_column(task_id: &str, detail: &str) -> AppError {
    AppError::InvalidParameters {
        parameter: "column".to_owned(),
        detail: format!("{task_id}: {detail}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{inspect_headers, resolve_column, ColumnSelector, HeaderIssue};
    use crate::engines::tabular::{CellValue, Table};

    fn table(headers: &[&str]) -> Table {
        Table::new(
            "spreadsheet.calculator",
            vec![headers
                .iter()
                .map(|value| CellValue::from_text(value))
                .collect()],
        )
        .expect("header table should be valid")
    }

    #[test]
    fn reports_duplicate_and_missing_headers_without_losing_index_access() {
        let table = table(&["Amount", "Amount", ""]);
        let report = inspect_headers(&table, true);

        assert!(report
            .issues
            .contains(&HeaderIssue::Missing { column_index: 3 }));
        assert!(report.issues.contains(&HeaderIssue::Duplicate {
            name: "Amount".to_owned(),
            column_indexes: vec![1, 2]
        }));
        assert_eq!(
            resolve_column(
                "spreadsheet.calculator",
                &table,
                &ColumnSelector::Index(2),
                true
            ),
            Ok(1)
        );
    }

    #[test]
    fn rejects_ambiguous_or_missing_header_references() {
        let table = table(&["Amount", "Amount"]);

        assert!(resolve_column(
            "spreadsheet.calculator",
            &table,
            &ColumnSelector::Name("Amount".to_owned()),
            true
        )
        .is_err());
        assert!(resolve_column(
            "spreadsheet.calculator",
            &table,
            &ColumnSelector::Name("Missing".to_owned()),
            true
        )
        .is_err());
    }
}
