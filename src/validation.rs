use std::path::Path;

use tokio::{fs::File, io::AsyncReadExt};

use crate::{error::AppError, processing::FileMetadata};

const TEXT_SAMPLE_BYTES: usize = 4096;
const SIGNATURE_SAMPLE_BYTES: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileFormat {
    Pdf,
    Png,
    Jpeg,
    WebP,
    Gif,
    Xls,
    Xlsx,
    Docx,
    Pptx,
    Zip,
    Text,
    Csv,
}

impl FileFormat {
    pub fn from_extension(extension: &str) -> Option<Self> {
        if extension.eq_ignore_ascii_case("pdf") {
            Some(Self::Pdf)
        } else if extension.eq_ignore_ascii_case("png") {
            Some(Self::Png)
        } else if extension.eq_ignore_ascii_case("jpg") || extension.eq_ignore_ascii_case("jpeg") {
            Some(Self::Jpeg)
        } else if extension.eq_ignore_ascii_case("webp") {
            Some(Self::WebP)
        } else if extension.eq_ignore_ascii_case("gif") {
            Some(Self::Gif)
        } else if extension.eq_ignore_ascii_case("xls") {
            Some(Self::Xls)
        } else if extension.eq_ignore_ascii_case("xlsx") {
            Some(Self::Xlsx)
        } else if extension.eq_ignore_ascii_case("docx") {
            Some(Self::Docx)
        } else if extension.eq_ignore_ascii_case("pptx") {
            Some(Self::Pptx)
        } else if extension.eq_ignore_ascii_case("zip") {
            Some(Self::Zip)
        } else if extension.eq_ignore_ascii_case("txt") {
            Some(Self::Text)
        } else if extension.eq_ignore_ascii_case("csv") {
            Some(Self::Csv)
        } else {
            None
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::WebP => "webp",
            Self::Gif => "gif",
            Self::Xls => "xls",
            Self::Xlsx => "xlsx",
            Self::Docx => "docx",
            Self::Pptx => "pptx",
            Self::Zip => "zip",
            Self::Text => "txt",
            Self::Csv => "csv",
        }
    }

    pub fn all_formats() -> Vec<Self> {
        vec![
            Self::Pdf,
            Self::Png,
            Self::Jpeg,
            Self::WebP,
            Self::Gif,
            Self::Xls,
            Self::Xlsx,
            Self::Docx,
            Self::Pptx,
            Self::Zip,
            Self::Text,
            Self::Csv,
        ]
    }

    fn display_name(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::WebP => "WebP",
            Self::Gif => "GIF",
            Self::Xls => "Excel XLS",
            Self::Xlsx => "Excel XLSX",
            Self::Docx => "Word DOCX",
            Self::Pptx => "PowerPoint PPTX",
            Self::Zip => "ZIP",
            Self::Text => "text",
            Self::Csv => "CSV",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Pdf => "application/pdf",
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::WebP => "image/webp",
            Self::Gif => "image/gif",
            Self::Xls => "application/vnd.ms-excel",
            Self::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            Self::Docx => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            Self::Pptx => {
                "application/vnd.openxmlformats-officedocument.presentationml.presentation"
            }
            Self::Zip => "application/zip",
            Self::Text => "text/plain; charset=utf-8",
            Self::Csv => "text/csv; charset=utf-8",
        }
    }

    fn sample_size(self) -> usize {
        match self {
            Self::Text | Self::Csv => TEXT_SAMPLE_BYTES,
            _ => SIGNATURE_SAMPLE_BYTES,
        }
    }

    fn matches_content(self, sample: &[u8], sample_is_complete: bool) -> bool {
        match self {
            Self::Pdf => sample.starts_with(b"%PDF-"),
            Self::Png => sample.starts_with(b"\x89PNG\r\n\x1a\n"),
            Self::Jpeg => sample.starts_with(b"\xff\xd8\xff"),
            Self::WebP => sample.starts_with(b"RIFF") && sample.get(8..12) == Some(&b"WEBP"[..]),
            Self::Gif => sample.starts_with(b"GIF87a") || sample.starts_with(b"GIF89a"),
            Self::Xls => sample.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"),
            Self::Xlsx => {
                sample.starts_with(b"PK\x03\x04")
                    || sample.starts_with(b"PK\x05\x06")
                    || sample.starts_with(b"PK\x07\x08")
            }
            Self::Docx | Self::Pptx => {
                sample.starts_with(b"PK\x03\x04")
                    || sample.starts_with(b"PK\x05\x06")
                    || sample.starts_with(b"PK\x07\x08")
            }
            Self::Zip => {
                sample.starts_with(b"PK\x03\x04")
                    || sample.starts_with(b"PK\x05\x06")
                    || sample.starts_with(b"PK\x07\x08")
            }
            Self::Text | Self::Csv => is_utf8_text(sample, sample_is_complete),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileValidationPolicy {
    pub max_file_size_bytes: u64,
    pub allowed_formats: Vec<FileFormat>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedFile {
    pub metadata: FileMetadata,
    pub format: FileFormat,
}

pub async fn validate_file(
    path: &Path,
    file_name: &str,
    policy: &FileValidationPolicy,
) -> Result<ValidatedFile, AppError> {
    validate_file_name(file_name)?;

    if policy.max_file_size_bytes == 0 {
        return Err(AppError::Configuration {
            detail: "file size limit must be greater than zero".to_owned(),
        });
    }

    let format = format_from_file_name(file_name)?;
    if !policy.allowed_formats.contains(&format) {
        return Err(AppError::UnsupportedFileFormat {
            extension: extension_from_file_name(file_name)
                .unwrap_or_default()
                .to_owned(),
        });
    }

    let mut file = File::open(path).await.map_err(file_access_error)?;
    let metadata = file.metadata().await.map_err(file_access_error)?;
    if !metadata.is_file() {
        return Err(AppError::FileAccess {
            detail: "input is not a regular file".to_owned(),
        });
    }

    let size_bytes = metadata.len();
    if size_bytes > policy.max_file_size_bytes {
        return Err(AppError::FileTooLarge {
            size_bytes,
            max_bytes: policy.max_file_size_bytes,
        });
    }

    let sample = read_sample(&mut file, format.sample_size())
        .await
        .map_err(file_access_error)?;
    if !format.matches_content(&sample, sample.len() as u64 == size_bytes) {
        return if matches!(format, FileFormat::Text | FileFormat::Csv) {
            Err(AppError::InvalidTextFile)
        } else {
            Err(AppError::FileFormatMismatch {
                expected_format: format.display_name().to_owned(),
            })
        };
    }

    Ok(ValidatedFile {
        metadata: FileMetadata {
            file_name: file_name.to_owned(),
            content_type: Some(format.content_type().to_owned()),
            size_bytes,
        },
        format,
    })
}

fn validate_file_name(file_name: &str) -> Result<(), AppError> {
    if file_name.is_empty()
        || file_name == "."
        || file_name == ".."
        || file_name
            .chars()
            .any(|character| matches!(character, '/' | '\\' | ':'))
        || file_name.chars().any(char::is_control)
    {
        return Err(AppError::InvalidFileName {
            detail: "expected a single plain file name".to_owned(),
        });
    }

    Ok(())
}

pub fn extension_from_file_name(file_name: &str) -> Option<&str> {
    let (stem, extension) = file_name.rsplit_once('.')?;
    if stem.is_empty() || extension.is_empty() {
        return None;
    }
    Some(extension)
}

fn format_from_file_name(file_name: &str) -> Result<FileFormat, AppError> {
    let extension =
        extension_from_file_name(file_name).ok_or_else(|| AppError::UnsupportedFileFormat {
            extension: String::new(),
        })?;

    FileFormat::from_extension(extension).ok_or_else(|| AppError::UnsupportedFileFormat {
        extension: extension.to_owned(),
    })
}

async fn read_sample(file: &mut File, max_bytes: usize) -> Result<Vec<u8>, std::io::Error> {
    let mut sample = vec![0; max_bytes];
    let mut bytes_read = 0;

    while bytes_read < max_bytes {
        let count = file.read(&mut sample[bytes_read..]).await?;
        if count == 0 {
            break;
        }
        bytes_read += count;
    }

    sample.truncate(bytes_read);
    Ok(sample)
}

fn is_utf8_text(sample: &[u8], sample_is_complete: bool) -> bool {
    if sample.contains(&0) {
        return false;
    }

    let sample = sample.strip_prefix(b"\xef\xbb\xbf").unwrap_or(sample);
    match std::str::from_utf8(sample) {
        Ok(_) => true,
        Err(error) => !sample_is_complete && error.error_len().is_none(),
    }
}

fn file_access_error(error: std::io::Error) -> AppError {
    AppError::FileAccess {
        detail: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::{validate_file, FileFormat, FileValidationPolicy};
    use crate::error::AppError;

    struct TestFile(PathBuf);

    impl TestFile {
        fn new(contents: &[u8]) -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "filework-validation-{}-{}.tmp",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::write(&path, contents).expect("test file should be created");
            Self(path)
        }
    }

    impl Drop for TestFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn policy(max_file_size_bytes: u64, allowed_formats: Vec<FileFormat>) -> FileValidationPolicy {
        FileValidationPolicy {
            max_file_size_bytes,
            allowed_formats,
        }
    }

    #[tokio::test]
    async fn accepts_a_file_with_matching_extension_and_signature() {
        let file = TestFile::new(b"\x89PNG\r\n\x1a\nimage-data");
        let validated = validate_file(&file.0, "photo.PNG", &policy(1024, vec![FileFormat::Png]))
            .await
            .expect("matching PNG should validate");

        assert_eq!(validated.format, FileFormat::Png);
        assert_eq!(validated.metadata.size_bytes, 18);
        assert_eq!(
            validated.metadata.content_type.as_deref(),
            Some("image/png")
        );
    }

    #[tokio::test]
    async fn accepts_a_webp_file_with_a_matching_signature() {
        let file = TestFile::new(b"RIFF\x00\x00\x00\x00WEBP");
        let validated = validate_file(&file.0, "photo.webp", &policy(1024, vec![FileFormat::WebP]))
            .await
            .expect("matching WebP should validate");

        assert_eq!(validated.format, FileFormat::WebP);
        assert_eq!(
            validated.metadata.content_type.as_deref(),
            Some("image/webp")
        );
    }

    #[tokio::test]
    async fn rejects_content_that_does_not_match_its_extension() {
        let file = TestFile::new(b"not a PDF");
        let error = validate_file(
            &file.0,
            "document.pdf",
            &policy(1024, vec![FileFormat::Pdf]),
        )
        .await
        .expect_err("mismatched content should fail");

        assert!(matches!(error, AppError::FileFormatMismatch { .. }));
    }

    #[tokio::test]
    async fn rejects_files_over_the_configured_limit() {
        let file = TestFile::new(b"\x89PNG\r\n\x1a\n");
        let error = validate_file(&file.0, "photo.png", &policy(7, vec![FileFormat::Png]))
            .await
            .expect_err("oversized file should fail");

        assert!(matches!(
            error,
            AppError::FileTooLarge {
                size_bytes: 8,
                max_bytes: 7
            }
        ));
    }

    #[tokio::test]
    async fn rejects_unsafe_file_names_before_accessing_the_path() {
        let error = validate_file(
            Path::new("unused"),
            "..\\outside.png",
            &policy(1024, vec![FileFormat::Png]),
        )
        .await
        .expect_err("path-like filename should fail");

        assert!(matches!(error, AppError::InvalidFileName { .. }));
    }

    #[tokio::test]
    async fn rejects_binary_data_disguised_as_text() {
        let file = TestFile::new(b"plain\0text");
        let error = validate_file(&file.0, "notes.txt", &policy(1024, vec![FileFormat::Text]))
            .await
            .expect_err("binary data should fail text validation");

        assert_eq!(error, AppError::InvalidTextFile);
    }
}
