use std::{
    cmp::Ordering,
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use csv::{ReaderBuilder, StringRecord, WriterBuilder};

use crate::{
    error::AppError,
    processing::{FileMetadata, ProcessInput, ProcessingContext, ProcessingFile},
};

pub(crate) const MAX_TABLE_ROWS: usize = 100_000;
pub(crate) const MAX_TABLE_COLUMNS: usize = 2_000;
pub(crate) const MAX_TABLE_CELLS: usize = 500_000;
const MAX_CSV_FIELD_BYTES: usize = 1024 * 1024;
const MAX_CSV_OUTPUT_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CellValue {
    Empty,
    Text(String),
    Integer(i64),
    Number(f64),
    Boolean(bool),
}

impl CellValue {
    pub(crate) fn from_text(value: &str) -> Self {
        if value.is_empty() {
            Self::Empty
        } else {
            Self::Text(value.to_owned())
        }
    }

    pub(crate) fn as_text(&self) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Text(value) => value.clone(),
            Self::Integer(value) => value.to_string(),
            Self::Number(value) => value.to_string(),
            Self::Boolean(value) => value.to_string(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Self::Empty => true,
            Self::Text(value) => value.trim().is_empty(),
            Self::Integer(_) | Self::Number(_) | Self::Boolean(_) => false,
        }
    }

    fn compare(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Empty, Self::Empty) => Ordering::Equal,
            (Self::Empty, _) => Ordering::Greater,
            (_, Self::Empty) => Ordering::Less,
            (Self::Integer(left), Self::Integer(right)) => left.cmp(right),
            (Self::Integer(left), Self::Number(right)) => (*left as f64).total_cmp(right),
            (Self::Number(left), Self::Integer(right)) => left.total_cmp(&(*right as f64)),
            (Self::Number(left), Self::Number(right)) => left.total_cmp(right),
            (Self::Boolean(left), Self::Boolean(right)) => left.cmp(right),
            (Self::Text(left), Self::Text(right)) => {
                match (left.parse::<f64>(), right.parse::<f64>()) {
                    (Ok(left), Ok(right)) if left.is_finite() && right.is_finite() => {
                        left.total_cmp(&right)
                    }
                    _ => left.to_lowercase().cmp(&right.to_lowercase()),
                }
            }
            (left, right) => cell_kind(left).cmp(&cell_kind(right)),
        }
    }
}

fn cell_kind(value: &CellValue) -> u8 {
    match value {
        CellValue::Integer(_) | CellValue::Number(_) => 0,
        CellValue::Boolean(_) => 1,
        CellValue::Text(_) => 2,
        CellValue::Empty => 3,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Table {
    pub(crate) rows: Vec<Vec<CellValue>>,
}

impl Table {
    pub(crate) fn new(task_id: &str, mut rows: Vec<Vec<CellValue>>) -> Result<Self, AppError> {
        if rows.len() > MAX_TABLE_ROWS {
            return Err(invalid_parameter(
                task_id,
                "file",
                "row count exceeds the processing limit",
            ));
        }
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        if width > MAX_TABLE_COLUMNS
            || rows
                .len()
                .checked_mul(width)
                .is_none_or(|cells| cells > MAX_TABLE_CELLS)
        {
            return Err(invalid_parameter(
                task_id,
                "file",
                "table dimensions exceed the processing limit",
            ));
        }
        for row in &mut rows {
            row.resize(width, CellValue::Empty);
        }
        Ok(Self { rows })
    }

    pub(crate) fn width(&self) -> usize {
        self.rows.first().map_or(0, Vec::len)
    }

    pub(crate) fn trim_text(&mut self, remove_empty_rows: bool) {
        self.clean_with_options(true, false, remove_empty_rows, false, "none", true);
    }

    pub(crate) fn clean_with_options(
        &mut self,
        trim_whitespace: bool,
        collapse_spaces: bool,
        remove_blank_rows: bool,
        remove_blank_columns: bool,
        text_case: &str,
        has_header: bool,
    ) {
        let header_count = usize::from(has_header && !self.rows.is_empty());
        for (row_idx, row) in self.rows.iter_mut().enumerate() {
            let is_header = row_idx < header_count;
            for value in row {
                if let CellValue::Text(text) = value {
                    let mut updated = if trim_whitespace {
                        text.trim().to_owned()
                    } else {
                        text.clone()
                    };
                    if collapse_spaces {
                        updated = updated.split_whitespace().collect::<Vec<_>>().join(" ");
                    }
                    if !is_header {
                        updated = match text_case {
                            "upper" => updated.to_uppercase(),
                            "lower" => updated.to_lowercase(),
                            "title" => to_title_case(&updated),
                            _ => updated,
                        };
                    }
                    if updated.is_empty() {
                        *value = CellValue::Empty;
                    } else {
                        *text = updated;
                    }
                }
            }
        }
        if remove_blank_rows {
            self.rows
                .retain(|row| row.iter().any(|cell| !cell.is_empty()));
        }
        if remove_blank_columns && !self.rows.is_empty() {
            let width = self.width();
            let keep_cols: Vec<usize> = (0..width)
                .filter(|&col| {
                    self.rows
                        .iter()
                        .any(|row| row.get(col).is_some_and(|cell| !cell.is_empty()))
                })
                .collect();
            if keep_cols.len() < width {
                for row in &mut self.rows {
                    *row = keep_cols
                        .iter()
                        .map(|&col| row.get(col).cloned().unwrap_or(CellValue::Empty))
                        .collect();
                }
            }
        }
    }

    pub(crate) fn remove_duplicates(&mut self, has_header: bool) {
        self.remove_duplicates_with_options(has_header, None, false, true, false);
    }

    pub(crate) fn remove_duplicates_with_options(
        &mut self,
        has_header: bool,
        match_columns: Option<&[usize]>,
        keep_last: bool,
        case_sensitive: bool,
        trim_before_compare: bool,
    ) -> usize {
        let header_count = usize::from(has_header && !self.rows.is_empty());
        let mut rows = std::mem::take(&mut self.rows);
        let header = rows.drain(..header_count).collect::<Vec<_>>();
        let original_len = rows.len();

        let make_key = |row: &[CellValue]| -> Vec<String> {
            let indices: Box<dyn Iterator<Item = usize>> = match match_columns {
                Some(cols) if !cols.is_empty() => Box::new(cols.iter().copied()),
                _ => Box::new(0..row.len()),
            };
            indices
                .map(|idx| {
                    let mut val = row.get(idx).map(CellValue::as_text).unwrap_or_default();
                    if trim_before_compare {
                        val = val.trim().to_owned();
                    }
                    if !case_sensitive {
                        val = val.to_lowercase();
                    }
                    val
                })
                .collect()
        };

        let mut seen = HashSet::new();
        let kept: Vec<Vec<CellValue>> = if keep_last {
            let mut rev_kept = Vec::with_capacity(rows.len());
            for row in rows.into_iter().rev() {
                let key = make_key(&row);
                if seen.insert(key) {
                    rev_kept.push(row);
                }
            }
            rev_kept.reverse();
            rev_kept
        } else {
            rows.into_iter()
                .filter(|row| seen.insert(make_key(row)))
                .collect()
        };

        let removed = original_len.saturating_sub(kept.len());
        let mut output = header;
        output.extend(kept);
        self.rows = output;
        removed
    }

    pub(crate) fn split_column(
        &mut self,
        index: usize,
        separator: &str,
        has_header: bool,
        task_id: &str,
    ) -> Result<(), AppError> {
        if separator.is_empty() {
            return Err(invalid_parameter(task_id, "separator", "must not be empty"));
        }
        if index >= self.width() {
            return Err(invalid_parameter(
                task_id,
                "column",
                "column is outside the table",
            ));
        }
        let first_data_row = usize::from(has_header && !self.rows.is_empty());
        let part_count = self.rows[first_data_row..]
            .iter()
            .map(|row| row[index].as_text().split(separator).count())
            .max()
            .unwrap_or(0);
        if part_count < 2 {
            return Err(invalid_parameter(
                task_id,
                "separator",
                "does not split any data values into multiple columns",
            ));
        }
        if self.width() - 1 + part_count > MAX_TABLE_COLUMNS
            || self
                .rows
                .len()
                .checked_mul(self.width() - 1 + part_count)
                .is_none_or(|cells| cells > MAX_TABLE_CELLS)
        {
            return Err(invalid_parameter(
                task_id,
                "column",
                "split output exceeds the table limit",
            ));
        }

        let base_name = if has_header && !self.rows.is_empty() {
            let header = self.rows[0][index].as_text();
            if header.is_empty() {
                format!("column{}", index + 1)
            } else {
                header
            }
        } else {
            format!("column{}", index + 1)
        };
        for (row_index, row) in self.rows.iter_mut().enumerate() {
            let original = row.remove(index);
            let parts = if has_header && row_index == 0 {
                (0..part_count)
                    .map(|part| CellValue::Text(format!("{base_name}_{}", part + 1)))
                    .collect::<Vec<_>>()
            } else {
                let mut values = original
                    .as_text()
                    .split(separator)
                    .map(CellValue::from_text)
                    .collect::<Vec<_>>();
                values.resize(part_count, CellValue::Empty);
                values
            };
            row.splice(index..index, parts);
        }
        Ok(())
    }

    pub(crate) fn merge_columns(
        &mut self,
        indices: &[usize],
        separator: &str,
        has_header: bool,
        task_id: &str,
    ) -> Result<(), AppError> {
        if indices.len() < 2 {
            return Err(invalid_parameter(
                task_id,
                "columns",
                "select at least two columns",
            ));
        }
        let width = self.width();
        let selected = indices.iter().copied().collect::<HashSet<_>>();
        if selected.len() != indices.len() || indices.iter().any(|index| *index >= width) {
            return Err(invalid_parameter(
                task_id,
                "columns",
                "columns must be unique and within the table",
            ));
        }
        if has_header && !self.rows.is_empty() {
            let header = indices
                .iter()
                .map(|index| self.rows[0][*index].as_text())
                .collect::<Vec<_>>()
                .join(separator);
            Self::merge_row(&mut self.rows[0], indices, &selected, &header);
        }
        let first_data_row = usize::from(has_header && !self.rows.is_empty());
        for row_index in first_data_row..self.rows.len() {
            let merged = indices
                .iter()
                .map(|index| self.rows[row_index][*index].as_text())
                .collect::<Vec<_>>()
                .join(separator);
            Self::merge_row(&mut self.rows[row_index], indices, &selected, &merged);
        }
        Ok(())
    }

    fn merge_row(
        row: &mut Vec<CellValue>,
        indices: &[usize],
        selected: &HashSet<usize>,
        merged: &str,
    ) {
        let insertion_index = indices.iter().copied().min().unwrap_or_default();
        let mut output = Vec::with_capacity(row.len() - indices.len() + 1);
        for (index, value) in row.drain(..).enumerate() {
            if index == insertion_index {
                output.push(CellValue::from_text(merged));
            }
            if !selected.contains(&index) {
                output.push(value);
            }
        }
        *row = output;
    }

    pub(crate) fn sort_by_column(
        &mut self,
        index: usize,
        descending: bool,
        has_header: bool,
        task_id: &str,
    ) -> Result<(), AppError> {
        if index >= self.width() {
            return Err(invalid_parameter(
                task_id,
                "column",
                "column is outside the table",
            ));
        }
        let first_data_row = usize::from(has_header && !self.rows.is_empty());
        self.rows[first_data_row..].sort_by(|left, right| {
            let ordering = left[index].compare(&right[index]);
            if descending {
                ordering.reverse()
            } else {
                ordering
            }
        });
        Ok(())
    }

    pub(crate) fn remove_empty_rows_and_columns(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        let used_columns = (0..self.width())
            .filter(|column| self.rows.iter().any(|row| !row[*column].is_empty()))
            .collect::<Vec<_>>();
        self.rows
            .retain(|row| row.iter().any(|cell| !cell.is_empty()));
        for row in &mut self.rows {
            let old = std::mem::take(row);
            *row = used_columns
                .iter()
                .map(|column| old[*column].clone())
                .collect();
        }
    }
}

pub(crate) fn read_csv(task_id: &str, path: &Path, delimiter: u8) -> Result<Table, AppError> {
    let mut builder = ReaderBuilder::new();
    builder
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true);
    let mut reader = builder
        .from_path(path)
        .map_err(|error| processing_error(task_id, error))?;
    let mut rows = Vec::new();
    let mut width = 0usize;
    for record in reader.records() {
        let record = record.map_err(|error| processing_error(task_id, error))?;
        if record.iter().any(|field| field.len() > MAX_CSV_FIELD_BYTES) {
            return Err(invalid_parameter(
                task_id,
                "file",
                "a CSV cell exceeds the processing limit",
            ));
        }
        width = width.max(record.len());
        let next_row_count = rows.len() + 1;
        if width > MAX_TABLE_COLUMNS
            || next_row_count
                .checked_mul(width)
                .is_none_or(|cells| cells > MAX_TABLE_CELLS)
        {
            return Err(invalid_parameter(
                task_id,
                "file",
                "table dimensions exceed the processing limit",
            ));
        }
        rows.push(record_to_row(&record));
        if rows.len() > MAX_TABLE_ROWS {
            return Err(invalid_parameter(
                task_id,
                "file",
                "row count exceeds the processing limit",
            ));
        }
    }
    Table::new(task_id, rows)
}

fn record_to_row(record: &StringRecord) -> Vec<CellValue> {
    record.iter().map(CellValue::from_text).collect()
}

pub(crate) fn write_csv(
    task_id: &str,
    path: &Path,
    table: &Table,
    delimiter: u8,
) -> Result<(), AppError> {
    ensure_output_path(task_id, path)?;
    let result = (|| {
        let mut builder = WriterBuilder::new();
        builder.delimiter(delimiter).flexible(true);
        let mut writer = builder
            .from_path(path)
            .map_err(|error| processing_error(task_id, error))?;
        for row in &table.rows {
            let fields = row.iter().map(CellValue::as_text).collect::<Vec<_>>();
            writer
                .write_record(fields)
                .map_err(|error| processing_error(task_id, error))?;
        }
        writer
            .flush()
            .map_err(|error| processing_error(task_id, error))?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(path);
        return Err(error);
    }
    check_output_size(task_id, path)?;
    Ok(())
}

pub(crate) fn canonical_workspace(path: &Path, task_id: &str) -> Result<PathBuf, AppError> {
    let canonical = path.canonicalize().map_err(file_access_error)?;
    if !canonical.is_dir() {
        return Err(AppError::FileAccess {
            detail: format!("{task_id}: processing workspace is not a directory"),
        });
    }
    Ok(canonical)
}

pub(crate) fn validate_inputs(
    task_id: &str,
    workspace: &Path,
    input: &ProcessInput,
    max_file_size_bytes: u64,
) -> Result<Vec<PathBuf>, AppError> {
    let mut paths = Vec::with_capacity(input.files.len());
    for file in &input.files {
        let canonical = file
            .path
            .canonicalize()
            .map_err(|error| processing_error(task_id, error))?;
        if !canonical.starts_with(workspace) || !canonical.is_file() {
            return Err(AppError::InvalidFileName {
                detail: "input must be a regular file inside the processing workspace".to_owned(),
            });
        }
        let size_bytes = fs::metadata(&canonical)
            .map_err(|error| processing_error(task_id, error))?
            .len();
        if size_bytes > max_file_size_bytes {
            return Err(AppError::FileTooLarge {
                size_bytes,
                max_bytes: max_file_size_bytes,
            });
        }
        paths.push(canonical);
    }
    Ok(paths)
}

pub(crate) fn output_path(workspace: &Path, context: &ProcessingContext, suffix: &str) -> PathBuf {
    let safe_task_id = context
        .task_id
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || *character == '-')
        .take(64)
        .collect::<String>();
    let prefix = if safe_task_id.is_empty() {
        "tabular-task"
    } else {
        &safe_task_id
    };
    workspace.join(format!("{prefix}-{suffix}"))
}

pub(crate) fn ensure_output_path(task_id: &str, path: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(processing_error(task_id, "output path already exists")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(processing_error(task_id, error)),
    }
}

pub(crate) fn check_output_size(task_id: &str, path: &Path) -> Result<(), AppError> {
    let size_bytes = fs::metadata(path)
        .map_err(|error| processing_error(task_id, error))?
        .len();
    if size_bytes > MAX_CSV_OUTPUT_BYTES {
        let _ = fs::remove_file(path);
        return Err(AppError::FileTooLarge {
            size_bytes,
            max_bytes: MAX_CSV_OUTPUT_BYTES,
        });
    }
    Ok(())
}

pub(crate) fn processing_file(
    task_id: &str,
    path: PathBuf,
    content_type: &str,
) -> Result<ProcessingFile, AppError> {
    let metadata = fs::metadata(&path).map_err(|error| processing_error(task_id, error))?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| processing_error(task_id, "output filename is not valid UTF-8"))?
        .to_owned();
    Ok(ProcessingFile {
        path,
        metadata: FileMetadata {
            file_name,
            content_type: Some(content_type.to_owned()),
            size_bytes: metadata.len(),
        },
    })
}

pub(crate) fn invalid_parameter(task_id: &str, name: &str, detail: &str) -> AppError {
    AppError::InvalidParameters {
        parameter: name.to_owned(),
        detail: format!("{task_id}: {detail}"),
    }
}

pub(crate) fn processing_error(task_id: &str, error: impl std::fmt::Display) -> AppError {
    AppError::Processing {
        task_type: task_id.to_owned(),
        detail: error.to_string(),
    }
}

pub(crate) fn file_access_error(error: std::io::Error) -> AppError {
    AppError::FileAccess {
        detail: error.to_string(),
    }
}

fn to_title_case(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cap_next = true;
    for ch in input.chars() {
        if ch.is_whitespace() {
            cap_next = true;
            out.push(ch);
        } else if cap_next {
            for upper in ch.to_uppercase() {
                out.push(upper);
            }
            cap_next = false;
        } else {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
        }
    }
    out
}
