use std::collections::{HashMap, HashSet};

use crate::{
    engines::tabular::{CellValue, Table},
    error::AppError,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum CategoryValue {
    Missing,
    Text(String),
    Integer(i64),
    Number(f64),
    Boolean(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MissingCategoryPolicy {
    Omit,
    Include,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CategoryNormalization {
    pub trim_whitespace: bool,
    pub lowercase_text: bool,
    pub uppercase_text: bool,
    pub title_case_text: bool,
}

impl Default for CategoryNormalization {
    fn default() -> Self {
        Self {
            trim_whitespace: false,
            lowercase_text: false,
            uppercase_text: false,
            title_case_text: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CategorySort {
    CategoryAsc,
    CountDesc,
    ValueDesc,
}

impl Default for CategorySort {
    fn default() -> Self {
        Self::CategoryAsc
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CategoryMapping {
    pub from: CategoryValue,
    pub to: CategoryValue,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CategoryGroup {
    pub category: Vec<CategoryValue>,
    pub count: usize,
    pub sum: Option<f64>,
    pub average: Option<f64>,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub frequency_percent: f64,
    pub is_rare: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum CategoryKey {
    Missing,
    Text(String),
    Integer(i64),
    Number(u64),
    Boolean(bool),
}

#[derive(Default)]
struct GroupAccumulator {
    category: Vec<CategoryValue>,
    count: usize,
    numeric_count: usize,
    sum: f64,
    minimum: Option<f64>,
    maximum: Option<f64>,
}

pub fn group_by(
    table: &Table,
    first_data_row: usize,
    group_columns: &[usize],
    value_column: Option<usize>,
    missing_policy: MissingCategoryPolicy,
    normalization: &CategoryNormalization,
    mappings: &[CategoryMapping],
    rare_count_below: Option<usize>,
    sort: CategorySort,
) -> Result<Vec<CategoryGroup>, AppError> {
    if first_data_row > table.rows.len()
        || group_columns.is_empty()
        || group_columns.iter().any(|column| *column >= table.width())
        || value_column.is_some_and(|column| column >= table.width())
    {
        return Err(invalid_category(
            "columns",
            "row offset and grouping/value columns must be valid",
        ));
    }
    if mappings.iter().any(|mapping| {
        matches!(mapping.from, CategoryValue::Number(value) if !value.is_finite())
            || matches!(mapping.to, CategoryValue::Number(value) if !value.is_finite())
    }) {
        return Err(invalid_category(
            "mapping",
            "mapped numeric categories must be finite",
        ));
    }
    validate_normalization(normalization)?;

    let mut groups: HashMap<Vec<CategoryKey>, GroupAccumulator> = HashMap::new();
    let rows = &table.rows[first_data_row..];
    for row in rows {
        let mut categories = Vec::with_capacity(group_columns.len());
        let mut contains_missing = false;
        for column in group_columns {
            let mut category = category_value(&row[*column])?;
            category = normalize_category(category, normalization);
            category = apply_mapping(category, mappings, normalization);
            if matches!(category, CategoryValue::Missing) {
                contains_missing = true;
            }
            categories.push(category);
        }
        if contains_missing {
            match missing_policy {
                MissingCategoryPolicy::Omit => continue,
                MissingCategoryPolicy::Error => {
                    return Err(invalid_category("group_by", "missing category encountered"))
                }
                MissingCategoryPolicy::Include => {}
            }
        }

        let key = categories.iter().map(category_key).collect::<Vec<_>>();
        let group = groups.entry(key).or_insert_with(|| GroupAccumulator {
            category: categories,
            ..GroupAccumulator::default()
        });
        group.count += 1;
        if let Some(column) = value_column {
            if let Some(value) = numeric_cell(&row[column]) {
                group.sum += value;
                if !group.sum.is_finite() {
                    return Err(invalid_category("value_column", "group sum is not finite"));
                }
                group.numeric_count += 1;
                group.minimum = Some(group.minimum.map_or(value, |current| current.min(value)));
                group.maximum = Some(group.maximum.map_or(value, |current| current.max(value)));
            }
        }
    }

    let denominator = groups.values().map(|group| group.count).sum::<usize>();
    let mut result = groups
        .into_values()
        .map(|group| CategoryGroup {
            category: group.category,
            count: group.count,
            sum: (group.numeric_count > 0).then_some(group.sum),
            average: (group.numeric_count > 0).then_some(group.sum / group.numeric_count as f64),
            minimum: group.minimum,
            maximum: group.maximum,
            frequency_percent: if denominator == 0 {
                0.0
            } else {
                group.count as f64 / denominator as f64 * 100.0
            },
            is_rare: rare_count_below.is_some_and(|threshold| group.count < threshold),
        })
        .collect::<Vec<_>>();
    sort_groups(&mut result, sort);
    Ok(result)
}

pub fn unique_category_count(
    table: &Table,
    first_data_row: usize,
    column: usize,
    missing_policy: MissingCategoryPolicy,
    normalization: &CategoryNormalization,
) -> Result<usize, AppError> {
    Ok(group_by(
        table,
        first_data_row,
        &[column],
        None,
        missing_policy,
        normalization,
        &[],
        None,
        CategorySort::CategoryAsc,
    )?
    .len())
}

pub fn encode_categories(
    values: &[&CellValue],
    normalization: &CategoryNormalization,
    mappings: &[CategoryMapping],
) -> Result<Vec<Option<usize>>, AppError> {
    validate_normalization(normalization)?;
    let mut seen = HashSet::new();
    let mut unique = Vec::<(CategoryKey, CategoryValue)>::new();
    let mut keys = Vec::with_capacity(values.len());
    for value in values {
        let category = apply_mapping(
            normalize_category(category_value(value)?, normalization),
            mappings,
            normalization,
        );
        let key = category_key(&category);
        if !matches!(key, CategoryKey::Missing) && seen.insert(key.clone()) {
            unique.push((key.clone(), category));
        }
        keys.push(key);
    }
    unique.sort_by(|left, right| category_sort_key(&left.1).cmp(&category_sort_key(&right.1)));
    let encodings = unique
        .iter()
        .enumerate()
        .map(|(index, (key, _))| (key.clone(), index + 1))
        .collect::<HashMap<_, _>>();
    Ok(keys
        .into_iter()
        .map(|key| {
            if matches!(key, CategoryKey::Missing) {
                None
            } else {
                encodings.get(&key).copied()
            }
        })
        .collect())
}

fn category_value(cell: &CellValue) -> Result<CategoryValue, AppError> {
    match cell {
        CellValue::Empty => Ok(CategoryValue::Missing),
        CellValue::Text(value) if value.trim().is_empty() => Ok(CategoryValue::Missing),
        CellValue::Text(value) => Ok(CategoryValue::Text(value.clone())),
        CellValue::Integer(value) => Ok(CategoryValue::Integer(*value)),
        CellValue::Number(value) if value.is_finite() => Ok(CategoryValue::Number(*value)),
        CellValue::Number(_) => Err(invalid_category(
            "categories",
            "non-finite numeric values are not valid categories",
        )),
        CellValue::Boolean(value) => Ok(CategoryValue::Boolean(*value)),
    }
}

fn normalize_category(
    value: CategoryValue,
    normalization: &CategoryNormalization,
) -> CategoryValue {
    match value {
        CategoryValue::Text(text) => {
            let text = if normalization.trim_whitespace {
                text.trim().to_owned()
            } else {
                text
            };
            if normalization.trim_whitespace && text.is_empty() {
                return CategoryValue::Missing;
            }
            CategoryValue::Text(if normalization.lowercase_text {
                text.to_lowercase()
            } else if normalization.uppercase_text {
                text.to_uppercase()
            } else if normalization.title_case_text {
                text.split_whitespace()
                    .map(|word| {
                        let mut characters = word.chars();
                        characters
                            .next()
                            .map(|first| {
                                first.to_uppercase().collect::<String>() + characters.as_str()
                            })
                            .unwrap_or_default()
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                text
            })
        }
        value => value,
    }
}

fn apply_mapping(
    value: CategoryValue,
    mappings: &[CategoryMapping],
    normalization: &CategoryNormalization,
) -> CategoryValue {
    mappings
        .iter()
        .find(|mapping| normalize_category(mapping.from.clone(), normalization) == value)
        .map_or(value, |mapping| {
            normalize_category(mapping.to.clone(), normalization)
        })
}

fn category_key(value: &CategoryValue) -> CategoryKey {
    match value {
        CategoryValue::Missing => CategoryKey::Missing,
        CategoryValue::Text(value) => CategoryKey::Text(value.clone()),
        CategoryValue::Integer(value) => CategoryKey::Integer(*value),
        CategoryValue::Number(value) => CategoryKey::Number(if *value == 0.0 {
            0.0_f64.to_bits()
        } else {
            value.to_bits()
        }),
        CategoryValue::Boolean(value) => CategoryKey::Boolean(*value),
    }
}

fn sort_groups(groups: &mut [CategoryGroup], sort: CategorySort) {
    groups.sort_by(|left, right| {
        let category_order = left
            .category
            .iter()
            .map(category_sort_key)
            .cmp(right.category.iter().map(category_sort_key));
        match sort {
            CategorySort::CategoryAsc => category_order,
            CategorySort::CountDesc => right.count.cmp(&left.count).then(category_order),
            CategorySort::ValueDesc => right
                .sum
                .unwrap_or(f64::NEG_INFINITY)
                .total_cmp(&left.sum.unwrap_or(f64::NEG_INFINITY))
                .then(category_order),
        }
    });
}

fn category_sort_key(value: &CategoryValue) -> String {
    match value {
        CategoryValue::Missing => "0:".to_owned(),
        CategoryValue::Boolean(value) => format!("1:{value}"),
        CategoryValue::Integer(value) => format!("2:{value:020}"),
        CategoryValue::Number(value) => format!("3:{value:024.12}"),
        CategoryValue::Text(value) => format!("4:{value}"),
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

fn validate_normalization(normalization: &CategoryNormalization) -> Result<(), AppError> {
    let selected = usize::from(normalization.lowercase_text)
        + usize::from(normalization.uppercase_text)
        + usize::from(normalization.title_case_text);
    if selected > 1 {
        return Err(invalid_category(
            "normalization",
            "select at most one case normalization option",
        ));
    }
    Ok(())
}

fn invalid_category(parameter: &str, detail: &str) -> AppError {
    AppError::InvalidParameters {
        parameter: parameter.to_owned(),
        detail: format!("spreadsheet.calculator: {detail}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        encode_categories, group_by, CategoryMapping, CategoryNormalization, CategorySort,
        CategoryValue, MissingCategoryPolicy,
    };
    use crate::engines::tabular::{CellValue, Table};

    fn table() -> Table {
        Table::new(
            "test",
            vec![
                vec![
                    CellValue::from_text("Department"),
                    CellValue::from_text("Salary"),
                ],
                vec![CellValue::from_text("IT"), CellValue::from_text("30000")],
                vec![CellValue::from_text("HR"), CellValue::from_text("25000")],
                vec![CellValue::from_text("IT"), CellValue::from_text("40000")],
                vec![CellValue::from_text("HR"), CellValue::from_text("35000")],
            ],
        )
        .expect("category table should be valid")
    }

    #[test]
    fn groups_categories_with_deterministic_summary_statistics() {
        let groups = group_by(
            &table(),
            1,
            &[0],
            Some(1),
            MissingCategoryPolicy::Omit,
            &CategoryNormalization::default(),
            &[],
            None,
            CategorySort::CategoryAsc,
        )
        .expect("grouping should succeed");

        assert_eq!(groups.len(), 2);
        assert_eq!(
            groups[0].category,
            vec![CategoryValue::Text("HR".to_owned())]
        );
        assert_eq!(groups[0].count, 2);
        assert_eq!(groups[0].sum, Some(60000.0));
        assert_eq!(groups[0].average, Some(30000.0));
        assert_eq!(
            groups[1].category,
            vec![CategoryValue::Text("IT".to_owned())]
        );
        assert_eq!(groups[1].sum, Some(70000.0));
    }

    #[test]
    fn applies_explicit_category_mapping_and_normalization() {
        let table = Table::new(
            "test",
            vec![
                vec![CellValue::from_text("dept")],
                vec![CellValue::from_text(" it ")],
                vec![CellValue::from_text("IT")],
            ],
        )
        .expect("category table should be valid");
        let normalization = CategoryNormalization {
            trim_whitespace: true,
            lowercase_text: true,
            ..CategoryNormalization::default()
        };
        let mapping = CategoryMapping {
            from: CategoryValue::Text("it".to_owned()),
            to: CategoryValue::Text("Technology".to_owned()),
        };
        let groups = group_by(
            &table,
            1,
            &[0],
            None,
            MissingCategoryPolicy::Omit,
            &normalization,
            &[mapping],
            Some(3),
            CategorySort::CategoryAsc,
        )
        .expect("mapped grouping should succeed");

        assert_eq!(groups.len(), 1);
        assert_eq!(
            groups[0].category,
            vec![CategoryValue::Text("technology".to_owned())]
        );
        assert!(groups[0].is_rare);
    }

    #[test]
    fn category_encoding_is_stable_and_does_not_normalize_by_default() {
        let values = vec![
            CellValue::from_text("IT"),
            CellValue::from_text("HR"),
            CellValue::from_text("IT"),
            CellValue::Empty,
        ];
        let refs = values.iter().collect::<Vec<_>>();

        assert_eq!(
            encode_categories(&refs, &CategoryNormalization::default(), &[])
                .expect("encoding should succeed"),
            vec![Some(2), Some(1), Some(2), None]
        );
    }

    #[test]
    fn frequencies_only_include_rows_retained_by_missing_policy() {
        let table = Table::new(
            "test",
            vec![
                vec![CellValue::from_text("Category")],
                vec![CellValue::from_text("A")],
                vec![CellValue::from_text("B")],
                vec![CellValue::Empty],
            ],
        )
        .expect("category table should be valid");
        let groups = group_by(
            &table,
            1,
            &[0],
            None,
            MissingCategoryPolicy::Omit,
            &CategoryNormalization::default(),
            &[],
            None,
            CategorySort::CategoryAsc,
        )
        .expect("grouping should succeed");

        assert_eq!(groups.len(), 2);
        assert!(groups
            .iter()
            .all(|group| (group.frequency_percent - 50.0).abs() < f64::EPSILON));
    }

    #[test]
    fn rejects_non_finite_category_values() {
        let table = Table::new(
            "test",
            vec![
                vec![CellValue::from_text("Value")],
                vec![CellValue::Number(f64::NAN)],
            ],
        )
        .expect("category table should be valid");

        assert!(group_by(
            &table,
            1,
            &[0],
            None,
            MissingCategoryPolicy::Omit,
            &CategoryNormalization::default(),
            &[],
            None,
            CategorySort::CategoryAsc,
        )
        .is_err());
    }

    #[test]
    fn sorts_groups_by_requested_order() {
        let groups = group_by(
            &table(),
            1,
            &[0],
            Some(1),
            MissingCategoryPolicy::Omit,
            &CategoryNormalization::default(),
            &[],
            None,
            CategorySort::CountDesc,
        )
        .expect("grouping should succeed");

        assert_eq!(groups.len(), 2);
        assert_eq!(
            groups[0].category,
            vec![CategoryValue::Text("HR".to_owned())]
        );
    }
}
