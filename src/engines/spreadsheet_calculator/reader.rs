use std::path::Path;

use crate::error::AppError;
use serde::{Deserialize, Serialize};

use super::super::{
    spreadsheet::read_workbook,
    tabular::{read_csv, Table},
};

const TASK_ID: &str = "spreadsheet.calculator";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputFormat {
    Csv,
    Xls,
    Xlsx,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Worksheet {
    pub name: String,
    pub table: Table,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpreadsheetInput {
    pub format: InputFormat,
    pub worksheets: Vec<Worksheet>,
}

pub(crate) fn read_input(path: &Path, format: InputFormat) -> Result<SpreadsheetInput, AppError> {
    match format {
        InputFormat::Csv => Ok(SpreadsheetInput {
            format: InputFormat::Csv,
            worksheets: vec![Worksheet {
                name: "Sheet1".to_owned(),
                table: read_csv(TASK_ID, path, b',').map_err(map_input_error)?,
            }],
        }),
        InputFormat::Xls | InputFormat::Xlsx => read_workbook_input(path, format),
    }
}

fn read_workbook_input(path: &Path, format: InputFormat) -> Result<SpreadsheetInput, AppError> {
    let worksheets = read_workbook(TASK_ID, path)
        .map_err(map_input_error)?
        .into_iter()
        .map(|(name, table)| Worksheet { name, table })
        .collect();
    Ok(SpreadsheetInput { format, worksheets })
}

fn map_input_error(error: AppError) -> AppError {
    match error {
        AppError::Processing { .. } => AppError::InvalidFileContent,
        error => error,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    use rust_xlsxwriter::Workbook;

    use super::{map_input_error, read_input, InputFormat};
    use crate::error::AppError;

    struct TestFile(PathBuf);

    impl TestFile {
        fn new(extension: &str) -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "filework-calculator-reader-{}-{}.{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed),
                extension
            ));
            Self(path)
        }
    }

    impl Drop for TestFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn reads_csv_through_the_shared_table_reader() {
        let file = TestFile::new("csv");
        fs::write(&file.0, "name,value\nAda,12\n").expect("CSV fixture should be written");

        let input = read_input(&file.0, InputFormat::Csv).expect("CSV should be readable");

        assert_eq!(input.format, InputFormat::Csv);
        assert_eq!(input.worksheets.len(), 1);
        assert_eq!(input.worksheets[0].name, "Sheet1");
        assert_eq!(input.worksheets[0].table.rows.len(), 2);
    }

    #[test]
    fn reads_xlsx_through_the_existing_workbook_reader() {
        let file = TestFile::new("xlsx");
        let mut workbook = Workbook::new();
        workbook
            .add_worksheet()
            .set_name("Sales")
            .expect("worksheet name should be valid");
        workbook
            .worksheet_from_name("Sales")
            .expect("worksheet should exist")
            .write_string(0, 0, "Amount")
            .expect("header should be written");
        workbook
            .worksheet_from_name("Sales")
            .expect("worksheet should exist")
            .write_number(1, 0, 42.0)
            .expect("value should be written");
        workbook
            .save(&file.0)
            .expect("workbook fixture should be saved");

        let input = read_input(&file.0, InputFormat::Xlsx).expect("XLSX should be readable");

        assert_eq!(input.format, InputFormat::Xlsx);
        assert_eq!(input.worksheets.len(), 1);
        assert_eq!(input.worksheets[0].name, "Sales");
        assert_eq!(input.worksheets[0].table.rows.len(), 2);
    }

    #[test]
    fn maps_reader_failures_to_a_structured_invalid_file_error() {
        let error = map_input_error(AppError::Processing {
            task_type: "spreadsheet.calculator".to_owned(),
            detail: "parser detail".to_owned(),
        });

        assert_eq!(error, AppError::InvalidFileContent);
    }
}
