use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppError {
    Configuration { detail: String },
    DuplicateTask { task_type: String },
    TaskNotFound { task_type: String },
    Processing { task_type: String, detail: String },
    Logging { detail: String },
    InvalidFileName { detail: String },
    UnsupportedFileFormat { extension: String },
    FileTooLarge { size_bytes: u64, max_bytes: u64 },
    FileFormatMismatch { expected_format: String },
    InvalidFileContent,
    InvalidTextFile,
    FileAccess { detail: String },
    InvalidParameters { parameter: String, detail: String },
}

impl fmt::Display for AppError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Configuration { detail } => {
                write!(formatter, "invalid application configuration: {detail}")
            }
            Self::DuplicateTask { task_type } => {
                write!(formatter, "task processor already registered: {task_type}")
            }
            Self::TaskNotFound { task_type } => {
                write!(formatter, "task processor not found: {task_type}")
            }
            Self::Processing { task_type, detail } => {
                write!(formatter, "task processor {task_type} failed: {detail}")
            }
            Self::Logging { detail } => write!(formatter, "logging setup failed: {detail}"),
            Self::InvalidFileName { detail } => write!(formatter, "invalid file name: {detail}"),
            Self::UnsupportedFileFormat { extension } => {
                write!(formatter, "unsupported file format: {extension}")
            }
            Self::FileTooLarge {
                size_bytes,
                max_bytes,
            } => write!(
                formatter,
                "file size {size_bytes} bytes exceeds the {max_bytes} byte limit"
            ),
            Self::FileFormatMismatch { expected_format } => {
                write!(formatter, "file content does not match {expected_format}")
            }
            Self::InvalidFileContent => write!(formatter, "file content could not be parsed"),
            Self::InvalidTextFile => {
                write!(
                    formatter,
                    "text file is not valid UTF-8 or contains binary data"
                )
            }
            Self::FileAccess { detail } => write!(formatter, "file could not be read: {detail}"),
            Self::InvalidParameters { parameter, detail } => {
                write!(formatter, "invalid parameter {parameter}: {detail}")
            }
        }
    }
}

impl std::error::Error for AppError {}

#[cfg(test)]
mod tests {
    use super::AppError;

    #[test]
    fn task_lookup_errors_have_a_useful_message() {
        let error = AppError::TaskNotFound {
            task_type: "image.resize".to_owned(),
        };

        assert_eq!(error.to_string(), "task processor not found: image.resize");
    }
}
