use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use serde_json::{json, Value};
use tokio::sync::Semaphore;

use crate::{
    error::AppError,
    processing::{ProcessInput, ProcessOutput, ProcessingContext},
    processor::{param, InputFileSpec, Processor, ProcessorFuture, ProcessorMetadata},
    registry::TaskRegistry,
};

use super::tabular::{
    canonical_workspace, ensure_output_path, invalid_parameter, output_path, processing_error,
    processing_file, validate_inputs,
};

const MAX_TEXT_INPUTS: usize = 100;
const MAX_TEXT_OUTPUT_BYTES: u64 = 100 * 1024 * 1024;
const MAX_TEXT_SEPARATOR_BYTES: usize = 4 * 1024;
const MAX_LINES_PER_PART: usize = 1_000_000;
const MAX_TEXT_OUTPUT_FILES: usize = 100;
const TEXT_CONTENT_TYPE: &str = "text/plain; charset=utf-8";
const HTML_CONTENT_TYPE: &str = "text/html; charset=utf-8";
const MARKDOWN_CONTENT_TYPE: &str = "text/markdown; charset=utf-8";

const TEXT_TASKS: [TextTask; 3] = [
    TextTask::Merger,
    TextTask::Splitter,
    TextTask::FormatConverter,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextTask {
    Merger,
    Splitter,
    FormatConverter,
}

impl TextTask {
    fn id(self) -> &'static str {
        match self {
            Self::Merger => "text.merger",
            Self::Splitter => "text.splitter",
            Self::FormatConverter => "text.format_converter",
        }
    }
}

pub fn task_ids() -> [&'static str; 3] {
    TEXT_TASKS.map(TextTask::id)
}

pub fn register_processors(
    registry: &mut TaskRegistry,
    max_file_size_bytes: u64,
) -> Result<(), AppError> {
    if max_file_size_bytes == 0 {
        return Err(AppError::Configuration {
            detail: "file size limit must be greater than zero".to_owned(),
        });
    }
    let concurrency = Arc::new(Semaphore::new(2));
    for task in TEXT_TASKS {
        registry.register(Arc::new(TextProcessor {
            task,
            concurrency: Arc::clone(&concurrency),
            max_file_size_bytes,
        }))?;
    }
    Ok(())
}

struct TextProcessor {
    task: TextTask,
    concurrency: Arc<Semaphore>,
    max_file_size_bytes: u64,
}

impl Processor for TextProcessor {
    fn task_type(&self) -> &'static str {
        self.task.id()
    }

    fn supported_input_formats(&self) -> &'static [&'static str] {
        &["txt"]
    }

    fn supported_output_formats(&self) -> &'static [&'static str] {
        match self.task {
            TextTask::Merger | TextTask::Splitter => &["txt"],
            TextTask::FormatConverter => &["html", "md", "txt"],
        }
    }

    fn metadata(&self) -> ProcessorMetadata {
        let (
            display_name,
            description,
            min_files,
            max_files,
            parameters,
            default_configuration,
            output_description,
        ) = match self.task {
            TextTask::Merger => (
                "Merge Text Files",
                "Concatenate 2 to 100 UTF-8 text files with an optional separator.",
                2,
                MAX_TEXT_INPUTS,
                vec![param(
                    "separator",
                    "string",
                    false,
                    "Separator inserted between files",
                    Some(json!("\n")),
                    &[],
                )],
                json!({ "separator": "\n" }),
                "Single merged UTF-8 text file.",
            ),
            TextTask::Splitter => (
                "Split Text File",
                "Split a UTF-8 text file into chunks by line count.",
                1,
                1,
                vec![param(
                    "lines_per_file",
                    "integer",
                    false,
                    "Maximum lines per output file",
                    Some(json!(1000)),
                    &[],
                )],
                json!({ "lines_per_file": 1000 }),
                "Multiple UTF-8 text files.",
            ),
            TextTask::FormatConverter => (
                "Convert Text Format",
                "Convert and normalize a UTF-8 text file to HTML, Markdown, or normalized plain text.",
                1,
                1,
                vec![
                    param(
                        "output_format",
                        "string",
                        true,
                        "Target text format",
                        Some(json!("html")),
                        &["html", "md", "txt"],
                    ),
                    param(
                        "trim_lines",
                        "boolean",
                        false,
                        "Trim trailing whitespace from each line",
                        Some(json!(false)),
                        &[],
                    ),
                    param(
                        "remove_blank_lines",
                        "boolean",
                        false,
                        "Remove empty/whitespace-only lines",
                        Some(json!(false)),
                        &[],
                    ),
                    param(
                        "line_endings",
                        "string",
                        false,
                        "Normalize line endings",
                        Some(json!("preserve")),
                        &["preserve", "lf", "crlf"],
                    ),
                ],
                json!({
                    "output_format": "html",
                    "trim_lines": false,
                    "remove_blank_lines": false,
                    "line_endings": "preserve"
                }),
                "Converted UTF-8 file in HTML, Markdown, or TXT format.",
            ),
        };
        ProcessorMetadata {
            task_id: self.task.id(),
            display_name,
            category: "text",
            description,
            supported_input_formats: self.supported_input_formats(),
            input_files: InputFileSpec {
                min_files,
                max_files,
                optional_files: 0,
            },
            parameters,
            default_configuration,
            supported_output_formats: self.supported_output_formats(),
            output_description,
            supports_multiple_inputs: max_files > 1,
            preview_capable: true,
            workflow_compatible: true,
        }
    }

    fn process<'a>(
        &'a self,
        context: &'a ProcessingContext,
        input: ProcessInput,
    ) -> ProcessorFuture<'a> {
        Box::pin(async move {
            let permit = Arc::clone(&self.concurrency)
                .acquire_owned()
                .await
                .map_err(|error| processing_error(self.task.id(), error))?;
            let task = self.task;
            let max_file_size_bytes = self.max_file_size_bytes;
            let context = context.clone();
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                execute_task(task, max_file_size_bytes, &context, input)
            })
            .await
            .map_err(|error| processing_error(task.id(), error))?
        })
    }
}

fn execute_task(
    task: TextTask,
    max_file_size_bytes: u64,
    context: &ProcessingContext,
    input: ProcessInput,
) -> Result<ProcessOutput, AppError> {
    let task_id = task.id();
    let file_count_is_valid = match task {
        TextTask::Merger => (2..=MAX_TEXT_INPUTS).contains(&input.files.len()),
        TextTask::Splitter | TextTask::FormatConverter => input.files.len() == 1,
    };
    if !file_count_is_valid {
        let expected = match task {
            TextTask::Merger => format!("between 2 and {MAX_TEXT_INPUTS} text files"),
            TextTask::Splitter | TextTask::FormatConverter => "exactly one text file".to_owned(),
        };
        return Err(invalid_parameter(
            task_id,
            "files",
            &format!("expected {expected}"),
        ));
    }
    let workspace = canonical_workspace(&context.workspace_dir, task_id)?;
    let paths = validate_inputs(task_id, &workspace, &input, max_file_size_bytes)?;
    for path in &paths {
        require_text_file(path)?;
    }

    match task {
        TextTask::Merger => merge_text_files(
            task_id,
            max_file_size_bytes,
            &workspace,
            context,
            &input,
            &paths,
        ),
        TextTask::Splitter => split_text_file(
            task_id,
            max_file_size_bytes,
            &workspace,
            context,
            &paths[0],
            &input.parameters,
        ),
        TextTask::FormatConverter => convert_text_file(
            task_id,
            max_file_size_bytes,
            &workspace,
            context,
            &paths[0],
            &input.parameters,
        ),
    }
}

fn merge_text_files(
    task_id: &str,
    max_file_size_bytes: u64,
    workspace: &Path,
    context: &ProcessingContext,
    input: &ProcessInput,
    paths: &[PathBuf],
) -> Result<ProcessOutput, AppError> {
    let separator = optional_string(task_id, &input.parameters, "separator", "\n")?;
    if separator.len() > MAX_TEXT_SEPARATOR_BYTES || separator.contains('\0') {
        return Err(invalid_parameter(
            task_id,
            "separator",
            "must be at most 4 KiB and contain no NUL bytes",
        ));
    }
    let separator_bytes = (paths.len() as u64 - 1)
        .checked_mul(separator.len() as u64)
        .ok_or_else(|| processing_error(task_id, "combined text size overflow"))?;
    let input_bytes = paths.iter().try_fold(separator_bytes, |total, path| {
        total
            .checked_add(
                fs::metadata(path)
                    .map_err(|error| processing_error(task_id, error))?
                    .len(),
            )
            .ok_or_else(|| processing_error(task_id, "combined text size overflow"))
    })?;
    if input_bytes > MAX_TEXT_OUTPUT_BYTES {
        return Err(AppError::FileTooLarge {
            size_bytes: input_bytes,
            max_bytes: MAX_TEXT_OUTPUT_BYTES,
        });
    }

    let path = output_path(workspace, context, "merged.txt");
    ensure_output_path(task_id, &path)?;
    let mut created = false;
    let result = (|| {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| processing_error(task_id, error))?;
        created = true;
        let mut output = BufWriter::new(file);
        let mut written_bytes = 0u64;
        for (index, input_path) in paths.iter().enumerate() {
            if index > 0 {
                write_text_bytes(
                    task_id,
                    &mut output,
                    separator.as_bytes(),
                    &mut written_bytes,
                )?;
            }
            let input_file =
                File::open(input_path).map_err(|error| processing_error(task_id, error))?;
            let input_start = written_bytes;
            copy_validated_text(task_id, input_file, &mut output, &mut written_bytes)?;
            let input_size = written_bytes - input_start;
            if input_size > max_file_size_bytes {
                return Err(AppError::FileTooLarge {
                    size_bytes: input_size,
                    max_bytes: max_file_size_bytes,
                });
            }
        }
        output
            .flush()
            .map_err(|error| processing_error(task_id, error))?;
        Ok(())
    })();
    if let Err(error) = result {
        if created {
            let _ = fs::remove_file(&path);
        }
        return Err(error);
    }
    let file = match processing_file(task_id, path.clone(), TEXT_CONTENT_TYPE) {
        Ok(file) => file,
        Err(error) => {
            let _ = fs::remove_file(&path);
            return Err(error);
        }
    };
    Ok(ProcessOutput { files: vec![file] })
}

fn split_text_file(
    task_id: &str,
    max_file_size_bytes: u64,
    workspace: &Path,
    context: &ProcessingContext,
    input_path: &Path,
    parameters: &Value,
) -> Result<ProcessOutput, AppError> {
    let lines_per_part = optional_usize(
        task_id,
        parameters,
        "lines_per_file",
        1_000,
        MAX_LINES_PER_PART,
    )?;
    let input_file = File::open(input_path).map_err(|error| processing_error(task_id, error))?;
    let mut input = BufReader::new(input_file);
    let mut line = Vec::new();
    let mut output_paths = Vec::new();
    let mut current_output: Option<BufWriter<File>> = None;
    let mut lines_in_part = 0usize;
    let mut total_bytes = 0u64;
    let result = (|| {
        loop {
            line.clear();
            let bytes_read = input
                .read_until(b'\n', &mut line)
                .map_err(|error| processing_error(task_id, error))?;
            if bytes_read == 0 {
                break;
            }
            validate_text_bytes(&line)?;
            total_bytes = total_bytes
                .checked_add(bytes_read as u64)
                .filter(|size| *size <= max_file_size_bytes && *size <= MAX_TEXT_OUTPUT_BYTES)
                .ok_or_else(|| AppError::FileTooLarge {
                    size_bytes: total_bytes.saturating_add(bytes_read as u64),
                    max_bytes: max_file_size_bytes.min(MAX_TEXT_OUTPUT_BYTES),
                })?;
            if current_output.is_none() {
                if output_paths.len() >= MAX_TEXT_OUTPUT_FILES {
                    return Err(invalid_parameter(
                        task_id,
                        "lines_per_file",
                        &format!("split would exceed {MAX_TEXT_OUTPUT_FILES} output files"),
                    ));
                }
                let name = format!("part-{:03}.txt", output_paths.len() + 1);
                let path = output_path(workspace, context, &name);
                ensure_output_path(task_id, &path)?;
                let file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)
                    .map_err(|error| processing_error(task_id, error))?;
                output_paths.push(path);
                current_output = Some(BufWriter::new(file));
            }
            current_output
                .as_mut()
                .ok_or_else(|| processing_error(task_id, "split output was not initialized"))?
                .write_all(&line)
                .map_err(|error| processing_error(task_id, error))?;
            lines_in_part += 1;
            if lines_in_part == lines_per_part {
                current_output
                    .take()
                    .ok_or_else(|| processing_error(task_id, "split output was not initialized"))?
                    .flush()
                    .map_err(|error| processing_error(task_id, error))?;
                lines_in_part = 0;
            }
        }
        if output_paths.is_empty() {
            let path = output_path(workspace, context, "part-001.txt");
            ensure_output_path(task_id, &path)?;
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|error| processing_error(task_id, error))?;
            output_paths.push(path);
        } else if let Some(mut output) = current_output.take() {
            output
                .flush()
                .map_err(|error| processing_error(task_id, error))?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        drop(current_output);
        for path in &output_paths {
            let _ = fs::remove_file(path);
        }
        return Err(error);
    }
    let files = output_paths
        .iter()
        .map(|path| processing_file(task_id, path.clone(), TEXT_CONTENT_TYPE))
        .collect::<Result<Vec<_>, _>>();
    if files.is_err() {
        for path in &output_paths {
            let _ = fs::remove_file(path);
        }
    }
    files.map(|files| ProcessOutput { files })
}

fn convert_text_file(
    task_id: &str,
    max_file_size_bytes: u64,
    workspace: &Path,
    context: &ProcessingContext,
    input_path: &Path,
    parameters: &Value,
) -> Result<ProcessOutput, AppError> {
    let output_format = parameters
        .get("output_format")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_parameter(task_id, "output_format", "must be a string"))?;
    let input_size = fs::metadata(input_path)
        .map_err(|error| processing_error(task_id, error))?
        .len();
    let max_buffered_input_bytes = max_file_size_bytes.min(MAX_TEXT_OUTPUT_BYTES);
    if input_size > max_buffered_input_bytes {
        return Err(AppError::FileTooLarge {
            size_bytes: input_size,
            max_bytes: max_buffered_input_bytes,
        });
    }
    let bytes = fs::read(input_path).map_err(|error| processing_error(task_id, error))?;
    if bytes.len() as u64 > max_buffered_input_bytes {
        return Err(AppError::FileTooLarge {
            size_bytes: bytes.len() as u64,
            max_bytes: max_buffered_input_bytes,
        });
    }
    validate_text_bytes(&bytes)?;
    let raw_text = std::str::from_utf8(&bytes).map_err(|_| AppError::InvalidTextFile)?;
    let trim_lines = parameters
        .get("trim_lines")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let remove_blank_lines = parameters
        .get("remove_blank_lines")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let line_endings = parameters
        .get("line_endings")
        .and_then(Value::as_str)
        .unwrap_or("preserve");
    if !matches!(line_endings, "preserve" | "lf" | "crlf") {
        return Err(invalid_parameter(
            task_id,
            "line_endings",
            "must be preserve, lf, or crlf",
        ));
    }

    let normalized_text =
        normalize_text_content(raw_text, trim_lines, remove_blank_lines, line_endings);
    let text = normalized_text.as_str();
    let (extension, content_type, output) = match output_format {
        "html" => ("html", HTML_CONTENT_TYPE, text_to_html(task_id, text)?),
        "md" | "markdown" => (
            "md",
            MARKDOWN_CONTENT_TYPE,
            text_to_markdown(task_id, text)?,
        ),
        "txt" | "text" => ("txt", "text/plain; charset=utf-8", normalized_text),
        _ => {
            return Err(invalid_parameter(
                task_id,
                "output_format",
                "supported formats are html, md, and txt",
            ))
        }
    };
    let path = output_path(workspace, context, &format!("converted.{extension}"));
    write_new_output(task_id, &path, output.as_bytes())?;
    let file = match processing_file(task_id, path.clone(), content_type) {
        Ok(file) => file,
        Err(error) => {
            let _ = fs::remove_file(path);
            return Err(error);
        }
    };
    Ok(ProcessOutput { files: vec![file] })
}

fn normalize_text_content(
    input: &str,
    trim_lines: bool,
    remove_blank_lines: bool,
    line_endings: &str,
) -> String {
    if !trim_lines && !remove_blank_lines && line_endings == "preserve" {
        return input.to_owned();
    }
    let sep = match line_endings {
        "crlf" => "\r\n",
        "lf" => "\n",
        _ => {
            if input.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            }
        }
    };
    let mut lines: Vec<String> = input
        .split('\n')
        .map(|line| {
            let clean = line.strip_suffix('\r').unwrap_or(line);
            if trim_lines {
                clean.trim_end().to_owned()
            } else {
                clean.to_owned()
            }
        })
        .collect();
    if remove_blank_lines {
        lines.retain(|line| !line.trim().is_empty());
    }
    lines.join(sep)
}

fn text_to_html(task_id: &str, text: &str) -> Result<String, AppError> {
    let escaped_length = text.chars().try_fold(0u64, |total, character| {
        total.checked_add(match character {
            '&' => 5,
            '<' | '>' => 4,
            '"' => 6,
            '\'' => 5,
            _ => character.len_utf8() as u64,
        })
    });
    let wrapper = "<!doctype html><html><head><meta charset=\"utf-8\"></head><body><pre>".len()
        as u64
        + "</pre></body></html>\n".len() as u64;
    let output_length = escaped_length
        .and_then(|length| length.checked_add(wrapper))
        .ok_or_else(|| processing_error(task_id, "converted text size overflow"))?;
    ensure_output_size(output_length)?;
    let capacity =
        usize::try_from(output_length).map_err(|error| processing_error(task_id, error))?;
    let mut output = String::with_capacity(capacity);
    output.push_str("<!doctype html><html><head><meta charset=\"utf-8\"></head><body><pre>");
    for character in text.chars() {
        output.push_str(match character {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\'' => "&#39;",
            _ => {
                output.push(character);
                continue;
            }
        });
    }
    output.push_str("</pre></body></html>\n");
    Ok(output)
}

fn text_to_markdown(task_id: &str, text: &str) -> Result<String, AppError> {
    let max_backticks = text
        .bytes()
        .fold((0usize, 0usize), |(max, current), byte| {
            if byte == b'`' {
                let next = current + 1;
                (max.max(next), next)
            } else {
                (max, 0)
            }
        })
        .0;
    let fence = "`".repeat(3usize.max(max_backticks.saturating_add(1)));
    let output_length = (text.len() as u64)
        .checked_add((fence.len() as u64) * 2)
        .and_then(|length| length.checked_add("text\n\n\n".len() as u64))
        .ok_or_else(|| processing_error(task_id, "converted text size overflow"))?;
    ensure_output_size(output_length)?;
    let mut output = String::with_capacity(
        usize::try_from(output_length).map_err(|error| processing_error(task_id, error))?,
    );
    output.push_str(&fence);
    output.push_str("text\n");
    output.push_str(text);
    if !text.ends_with('\n') {
        output.push('\n');
    }
    output.push_str(&fence);
    output.push('\n');
    Ok(output)
}

fn copy_validated_text<R: Read, W: Write>(
    task_id: &str,
    input: R,
    output: &mut W,
    total_bytes: &mut u64,
) -> Result<(), AppError> {
    let mut input = BufReader::new(input);
    let mut line = Vec::new();
    loop {
        line.clear();
        let bytes_read = input
            .read_until(b'\n', &mut line)
            .map_err(|error| processing_error(task_id, error))?;
        if bytes_read == 0 {
            return Ok(());
        }
        validate_text_bytes(&line)?;
        write_text_bytes(task_id, output, &line, total_bytes)?;
    }
}

fn write_text_bytes<W: Write>(
    task_id: &str,
    output: &mut W,
    bytes: &[u8],
    total_bytes: &mut u64,
) -> Result<(), AppError> {
    let next_total = total_bytes
        .checked_add(bytes.len() as u64)
        .filter(|size| *size <= MAX_TEXT_OUTPUT_BYTES)
        .ok_or_else(|| AppError::FileTooLarge {
            size_bytes: total_bytes.saturating_add(bytes.len() as u64),
            max_bytes: MAX_TEXT_OUTPUT_BYTES,
        })?;
    output
        .write_all(bytes)
        .map_err(|error| processing_error(task_id, error))?;
    *total_bytes = next_total;
    Ok(())
}

fn validate_text_bytes(bytes: &[u8]) -> Result<(), AppError> {
    if bytes.contains(&0) || std::str::from_utf8(bytes).is_err() {
        return Err(AppError::InvalidTextFile);
    }
    Ok(())
}

fn require_text_file(path: &Path) -> Result<(), AppError> {
    let extension = path.extension().and_then(|value| value.to_str());
    if extension.is_some_and(|value| value.eq_ignore_ascii_case("txt")) {
        Ok(())
    } else {
        Err(AppError::UnsupportedFileFormat {
            extension: extension.unwrap_or_default().to_owned(),
        })
    }
}

fn optional_string(
    task_id: &str,
    parameters: &Value,
    name: &str,
    default: &str,
) -> Result<String, AppError> {
    match parameters.get(name) {
        None => Ok(default.to_owned()),
        Some(value) => value
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| invalid_parameter(task_id, name, "must be a string")),
    }
}

fn optional_usize(
    task_id: &str,
    parameters: &Value,
    name: &str,
    default: usize,
    max: usize,
) -> Result<usize, AppError> {
    let value = match parameters.get(name) {
        None => default,
        Some(value) => {
            let number = value
                .as_u64()
                .ok_or_else(|| invalid_parameter(task_id, name, "must be a positive integer"))?;
            usize::try_from(number)
                .map_err(|error| invalid_parameter(task_id, name, &error.to_string()))?
        }
    };
    if value == 0 || value > max {
        return Err(invalid_parameter(
            task_id,
            name,
            &format!("must be between 1 and {max}"),
        ));
    }
    Ok(value)
}

fn ensure_output_size(size_bytes: u64) -> Result<(), AppError> {
    if size_bytes > MAX_TEXT_OUTPUT_BYTES {
        Err(AppError::FileTooLarge {
            size_bytes,
            max_bytes: MAX_TEXT_OUTPUT_BYTES,
        })
    } else {
        Ok(())
    }
}

fn write_new_output(task_id: &str, path: &Path, contents: &[u8]) -> Result<(), AppError> {
    ensure_output_size(contents.len() as u64)?;
    ensure_output_path(task_id, path)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| processing_error(task_id, error))?;
    let result = file
        .write_all(contents)
        .and_then(|()| file.flush())
        .map_err(|error| processing_error(task_id, error));
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    use serde_json::json;

    use super::{execute_task, task_ids, TextTask};
    use crate::{
        config::DEFAULT_MAX_FILE_SIZE_BYTES,
        error::AppError,
        processing::{
            FileMetadata, ProcessInput, ProcessOutput, ProcessingContext, ProcessingFile,
        },
        registry::TaskRegistry,
    };

    struct TestWorkspace(PathBuf);

    impl TestWorkspace {
        fn new() -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "filework-text-test-{}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("workspace should be created");
            Self(path)
        }

        fn text(&self, name: &str, contents: &[u8]) -> ProcessingFile {
            let path = self.0.join(name);
            fs::write(&path, contents).expect("text fixture should be written");
            processing_file(&path)
        }

        fn context(&self, task_id: &str) -> ProcessingContext {
            ProcessingContext {
                task_id: task_id.to_owned(),
                correlation_id: "text-test".to_owned(),
                workspace_dir: self.0.clone(),
            }
        }
    }

    impl Drop for TestWorkspace {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn processing_file(path: &Path) -> ProcessingFile {
        let metadata = fs::metadata(path).expect("fixture should exist");
        ProcessingFile {
            path: path.to_owned(),
            metadata: FileMetadata {
                file_name: path
                    .file_name()
                    .expect("fixture has a filename")
                    .to_string_lossy()
                    .into_owned(),
                content_type: Some("text/plain; charset=utf-8".to_owned()),
                size_bytes: metadata.len(),
            },
        }
    }

    fn run(
        task: TextTask,
        workspace: &TestWorkspace,
        files: Vec<ProcessingFile>,
        parameters: serde_json::Value,
    ) -> Result<ProcessOutput, AppError> {
        execute_task(
            task,
            DEFAULT_MAX_FILE_SIZE_BYTES,
            &workspace.context(task.id()),
            ProcessInput { files, parameters },
        )
    }

    #[test]
    fn registers_three_text_tasks() {
        let mut registry = TaskRegistry::new();
        super::register_processors(&mut registry, DEFAULT_MAX_FILE_SIZE_BYTES)
            .expect("text tasks should register");
        assert_eq!(registry.len(), 3);
        assert_eq!(task_ids().len(), 3);
        for task_id in task_ids() {
            assert_eq!(
                registry
                    .get(task_id)
                    .expect("text task should be registered")
                    .task_type(),
                task_id
            );
        }
    }

    #[test]
    fn merges_text_files_in_input_order_with_a_separator() {
        let workspace = TestWorkspace::new();
        let first = workspace.text("first.txt", b"alpha");
        let second = workspace.text("second.txt", b"beta");
        let output = run(
            TextTask::Merger,
            &workspace,
            vec![first, second],
            json!({"separator": "\n--\n"}),
        )
        .expect("text merge should succeed");
        assert_eq!(
            fs::read_to_string(&output.files[0].path).expect("merged text should be readable"),
            "alpha\n--\nbeta"
        );
    }

    #[test]
    fn merger_does_not_remove_an_existing_output_file() {
        let workspace = TestWorkspace::new();
        let first = workspace.text("first.txt", b"alpha");
        let second = workspace.text("second.txt", b"beta");
        let existing_output = workspace.0.join("textmerger-merged.txt");
        fs::write(&existing_output, b"keep").expect("existing output should be written");

        assert!(run(TextTask::Merger, &workspace, vec![first, second], json!({}),).is_err());
        assert_eq!(fs::read(existing_output).unwrap(), b"keep");
    }

    #[test]
    fn splits_text_by_lines_and_preserves_line_endings() {
        let workspace = TestWorkspace::new();
        let input = workspace.text("input.txt", b"one\r\ntwo\r\nthree");
        let output = run(
            TextTask::Splitter,
            &workspace,
            vec![input],
            json!({"lines_per_file": 2}),
        )
        .expect("text split should succeed");
        assert_eq!(output.files.len(), 2);
        assert_eq!(fs::read(&output.files[0].path).unwrap(), b"one\r\ntwo\r\n");
        assert_eq!(fs::read(&output.files[1].path).unwrap(), b"three");
    }

    #[test]
    fn converts_text_to_escaped_html() {
        let workspace = TestWorkspace::new();
        let input = workspace.text("input.txt", b"<script>&hello</script>");
        let output = run(
            TextTask::FormatConverter,
            &workspace,
            vec![input],
            json!({"output_format": "html"}),
        )
        .expect("HTML conversion should succeed");
        let html = fs::read_to_string(&output.files[0].path).unwrap();
        assert!(html.contains("&lt;script&gt;&amp;hello&lt;/script&gt;"));
        assert!(!html.contains("<script>"));
    }

    #[test]
    fn converts_text_to_a_fenced_markdown_code_block() {
        let workspace = TestWorkspace::new();
        let input = workspace.text("input.txt", b"before ``` after");
        let output = run(
            TextTask::FormatConverter,
            &workspace,
            vec![input],
            json!({"output_format": "markdown"}),
        )
        .expect("Markdown conversion should succeed");
        let markdown = fs::read_to_string(&output.files[0].path).unwrap();
        assert!(markdown.starts_with("````text\n"));
        assert!(markdown.ends_with("\n````\n"));
        assert!(markdown.contains("before ``` after"));
    }

    #[test]
    fn rejects_invalid_utf8_text() {
        let workspace = TestWorkspace::new();
        let input = workspace.text("invalid.txt", &[0xff, 0xfe]);
        let error = run(
            TextTask::FormatConverter,
            &workspace,
            vec![input],
            json!({"output_format": "html"}),
        )
        .expect_err("invalid UTF-8 should be rejected");
        assert_eq!(error, AppError::InvalidTextFile);
    }

    #[test]
    fn rejects_a_missing_format_parameter() {
        let workspace = TestWorkspace::new();
        let input = workspace.text("input.txt", b"hello");
        let error = run(
            TextTask::FormatConverter,
            &workspace,
            vec![input],
            json!({}),
        )
        .expect_err("output format should be required");
        assert!(matches!(error, AppError::InvalidParameters { .. }));
    }
}
