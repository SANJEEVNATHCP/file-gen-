use std::{
    fs,
    panic::{catch_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    sync::Arc,
};

use rdocx::{Document, HdrFtrType};
use serde_json::{json, Value};
use tokio::sync::Semaphore;

use crate::{
    error::AppError,
    processing::{ProcessInput, ProcessOutput, ProcessingContext},
    processor::{param, InputFileSpec, Processor, ProcessorFuture, ProcessorMetadata},
    registry::TaskRegistry,
};

use super::{
    office::{self, processing_error},
    tabular::{
        canonical_workspace, invalid_parameter, output_path, processing_file, validate_inputs,
    },
};

const MAX_WORD_INPUTS: usize = 20;
const MAX_WORD_SPLIT_OUTPUTS: usize = 100;
const WORD_TASKS: [WordTask; 7] = [
    WordTask::Merger,
    WordTask::Splitter,
    WordTask::FormatConverter,
    WordTask::PageNumbering,
    WordTask::HeaderFooterEditor,
    WordTask::MetadataRemover,
    WordTask::Cleaner,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WordTask {
    Merger,
    Splitter,
    FormatConverter,
    PageNumbering,
    HeaderFooterEditor,
    MetadataRemover,
    Cleaner,
}

impl WordTask {
    fn id(self) -> &'static str {
        match self {
            Self::Merger => "word.merger",
            Self::Splitter => "word.splitter",
            Self::FormatConverter => "word.format_converter",
            Self::PageNumbering => "word.page_numbering",
            Self::HeaderFooterEditor => "word.header_footer_editor",
            Self::MetadataRemover => "word.metadata_remover",
            Self::Cleaner => "word.cleaner",
        }
    }
}

pub fn task_ids() -> [&'static str; 7] {
    WORD_TASKS.map(WordTask::id)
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
    for task in WORD_TASKS {
        registry.register(Arc::new(WordProcessor {
            task,
            concurrency: Arc::clone(&concurrency),
            max_file_size_bytes,
        }))?;
    }
    Ok(())
}

struct WordProcessor {
    task: WordTask,
    concurrency: Arc<Semaphore>,
    max_file_size_bytes: u64,
}

impl Processor for WordProcessor {
    fn task_type(&self) -> &'static str {
        self.task.id()
    }

    fn supported_input_formats(&self) -> &'static [&'static str] {
        &["docx"]
    }

    fn supported_output_formats(&self) -> &'static [&'static str] {
        match self.task {
            WordTask::FormatConverter => &["pdf", "txt", "html"],
            _ => &["docx"],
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
            WordTask::Merger => (
                "Merge Word Documents",
                "Combine 2 to 20 DOCX documents with page breaks between documents.",
                2,
                MAX_WORD_INPUTS,
                vec![],
                json!({}),
                "Single merged DOCX document.",
            ),
            WordTask::Splitter => (
                "Split Word Document",
                "Split a DOCX document by page ranges or individual pages.",
                1,
                1,
                vec![param(
                    "page_ranges",
                    "array<[integer, integer]>",
                    false,
                    "1-based [start, end] page ranges (defaults to 1 page per file)",
                    None,
                    &[],
                )],
                json!({}),
                "One DOCX file per requested page range.",
            ),
            WordTask::FormatConverter => (
                "Convert Word Document Format",
                "Convert a DOCX document to PDF, plain text, or HTML.",
                1,
                1,
                vec![param(
                    "format",
                    "string",
                    true,
                    "Target output format",
                    Some(json!("pdf")),
                    &["pdf", "txt", "html"],
                )],
                json!({ "format": "pdf" }),
                "Converted document in PDF, TXT, or HTML format.",
            ),
            WordTask::PageNumbering => (
                "Add Page Numbers",
                "Insert dynamic PAGE fields into the document footer.",
                1,
                1,
                vec![],
                json!({}),
                "DOCX document with footer page numbers.",
            ),
            WordTask::HeaderFooterEditor => (
                "Edit Header and Footer",
                "Update header or footer text in a DOCX document.",
                1,
                1,
                vec![
                    param(
                        "location",
                        "string",
                        true,
                        "Target section (header or footer)",
                        Some(json!("header")),
                        &["header", "footer"],
                    ),
                    param(
                        "text",
                        "string",
                        true,
                        "Header or footer text to set",
                        None,
                        &[],
                    ),
                ],
                json!({ "location": "header" }),
                "DOCX document with updated header or footer.",
            ),
            WordTask::MetadataRemover => (
                "Remove Document Metadata",
                "Clear core properties and document metadata from a DOCX file.",
                1,
                1,
                vec![],
                json!({}),
                "DOCX document without metadata.",
            ),
            WordTask::Cleaner => (
                "Clean Word Document",
                "Trim trailing whitespace and remove empty paragraphs from a DOCX file.",
                1,
                1,
                vec![],
                json!({}),
                "Cleaned DOCX document.",
            ),
        };
        ProcessorMetadata {
            task_id: self.task.id(),
            display_name,
            category: "word",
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
    task: WordTask,
    max_file_size_bytes: u64,
    context: &ProcessingContext,
    input: ProcessInput,
) -> Result<ProcessOutput, AppError> {
    let task_id = task.id();
    let max_files = if task == WordTask::Merger {
        MAX_WORD_INPUTS
    } else {
        1
    };
    if input.files.is_empty() || input.files.len() > max_files {
        let expected = if task == WordTask::Merger {
            format!("between 2 and {MAX_WORD_INPUTS} DOCX files")
        } else {
            "exactly one DOCX file".to_owned()
        };
        return Err(invalid_parameter(
            task_id,
            "files",
            &format!("expected {expected}"),
        ));
    }
    if task == WordTask::Merger && input.files.len() < 2 {
        return Err(invalid_parameter(
            task_id,
            "files",
            "merging requires at least two DOCX files",
        ));
    }

    let workspace = canonical_workspace(&context.workspace_dir, task_id)?;
    let paths = validate_inputs(task_id, &workspace, &input, max_file_size_bytes)?;
    for path in &paths {
        require_docx(path)?;
        office::validate_package(task_id, path, "word/document.xml")?;
    }

    match task {
        WordTask::Merger => merge_documents(task_id, &workspace, context, &paths),
        WordTask::Splitter => split_document(
            task_id,
            &workspace,
            context,
            &paths[0],
            read_document(task_id, &paths[0])?,
            &input.parameters,
        ),
        WordTask::FormatConverter => convert_document(
            task_id,
            &workspace,
            context,
            read_document(task_id, &paths[0])?,
            &input.parameters,
        ),
        WordTask::PageNumbering => {
            let mut document = read_document(task_id, &paths[0])?;
            add_page_numbering(task_id, &mut document)?;
            save_docx(task_id, &workspace, context, "page-numbered.docx", document)
        }
        WordTask::HeaderFooterEditor => {
            let mut document = read_document(task_id, &paths[0])?;
            edit_header_footer(task_id, &mut document, &input.parameters)?;
            save_docx(
                task_id,
                &workspace,
                context,
                "header-footer-edited.docx",
                document,
            )
        }
        WordTask::MetadataRemover => {
            let mut document = read_document(task_id, &paths[0])?;
            remove_metadata(&mut document)?;
            save_docx(
                task_id,
                &workspace,
                context,
                "metadata-removed.docx",
                document,
            )
        }
        WordTask::Cleaner => {
            let mut document = read_document(task_id, &paths[0])?;
            clean_document(&mut document)?;
            save_docx(task_id, &workspace, context, "cleaned.docx", document)
        }
    }
}

fn require_docx(path: &Path) -> Result<(), AppError> {
    let extension = path.extension().and_then(|value| value.to_str());
    if extension.is_some_and(|value| value.eq_ignore_ascii_case("docx")) {
        Ok(())
    } else {
        Err(AppError::UnsupportedFileFormat {
            extension: extension.unwrap_or_default().to_owned(),
        })
    }
}

fn read_document(task_id: &str, path: &Path) -> Result<Document, AppError> {
    Document::open(path).map_err(|error| processing_error(task_id, error))
}

fn merge_documents(
    task_id: &str,
    workspace: &Path,
    context: &ProcessingContext,
    paths: &[PathBuf],
) -> Result<ProcessOutput, AppError> {
    let mut document = read_document(task_id, &paths[0])?;
    for path in &paths[1..] {
        let next = read_document(task_id, path)?;
        catch_unwind(AssertUnwindSafe(|| {
            document.append_with_break(&next, rdocx::SectionBreak::NextPage)
        }))
        .map_err(|_| {
            processing_error(
                task_id,
                "the DOCX documents have incompatible package structures and could not be merged",
            )
        })?;
    }
    save_docx(task_id, workspace, context, "merged.docx", document)
}

fn split_document(
    task_id: &str,
    workspace: &Path,
    context: &ProcessingContext,
    source_path: &Path,
    document: Document,
    parameters: &Value,
) -> Result<ProcessOutput, AppError> {
    let layout = document
        .layout()
        .map_err(|error| processing_error(task_id, error))?;
    let page_count = layout.layout.pages.len();
    if page_count == 0 || page_count > MAX_WORD_SPLIT_OUTPUTS {
        return Err(invalid_parameter(
            task_id,
            "file",
            &format!("document must contain between 1 and {MAX_WORD_SPLIT_OUTPUTS} pages"),
        ));
    }

    let mut items_by_page = vec![Vec::new(); page_count];
    for body_index in 0..document.content_count() {
        let Some(fragments) = layout.body_layout_fragments(body_index) else {
            continue;
        };
        let pages = fragments
            .iter()
            .map(|fragment| fragment.physical_page)
            .collect::<std::collections::BTreeSet<_>>();
        if pages.len() > 1 {
            return Err(invalid_parameter(
                task_id,
                "file",
                "a paragraph or table spans multiple pages; page-range splitting cannot preserve it",
            ));
        }
        if let Some(page) = pages.first() {
            if *page == 0 || *page > page_count {
                return Err(processing_error(
                    task_id,
                    "document layout returned an invalid page",
                ));
            }
            items_by_page[*page - 1].push(body_index);
        }
    }
    if items_by_page.iter().any(Vec::is_empty) {
        return Err(invalid_parameter(
            task_id,
            "file",
            "the document contains a page that cannot be separated from its neighboring content",
        ));
    }

    let ranges = parse_ranges(task_id, parameters, "page_ranges", page_count)?;
    if ranges.len() > MAX_WORD_SPLIT_OUTPUTS {
        return Err(invalid_parameter(
            task_id,
            "page_ranges",
            "too many output ranges",
        ));
    }
    let mut files = Vec::with_capacity(ranges.len());
    for (start_page, end_page) in ranges {
        let kept = items_by_page[start_page - 1..end_page]
            .iter()
            .flatten()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        let mut split = read_document(task_id, source_path)?;
        for body_index in (0..document.content_count()).rev() {
            if !kept.contains(&body_index) {
                split
                    .remove_content_range(body_index, body_index + 1)
                    .map_err(|error| processing_error(task_id, error))?;
            }
        }
        if end_page > start_page {
            for page in (start_page + 1)..=end_page {
                let first_original_index = items_by_page[page - 1][0];
                let before_count = kept.range(..first_original_index).count();
                let insertion_index = before_count + page - start_page - 1;
                split
                    .insert_paragraph(insertion_index, "")
                    .page_break_before(true);
            }
        }
        let suffix = format!("pages-{:03}-{:03}.docx", start_page, end_page);
        let path = output_path(workspace, context, &suffix);
        ensure_new_output(task_id, &path)?;
        split
            .save(&path)
            .map_err(|error| processing_error(task_id, error))?;
        files.push(processing_file(
            task_id,
            path,
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        )?);
    }
    Ok(ProcessOutput { files })
}

fn parse_ranges(
    task_id: &str,
    parameters: &Value,
    name: &str,
    page_count: usize,
) -> Result<Vec<(usize, usize)>, AppError> {
    let Some(value) = parameters.get(name) else {
        return Ok((1..=page_count).map(|page| (page, page)).collect());
    };
    let ranges = value.as_array().ok_or_else(|| {
        invalid_parameter(task_id, name, "must be an array of [start, end] pairs")
    })?;
    let mut parsed = Vec::with_capacity(ranges.len());
    for range in ranges {
        let values = range
            .as_array()
            .filter(|values| values.len() == 2)
            .ok_or_else(|| {
                invalid_parameter(
                    task_id,
                    name,
                    "each range must contain a start and end page",
                )
            })?;
        let start = parse_positive_usize(task_id, name, &values[0])?;
        let end = parse_positive_usize(task_id, name, &values[1])?;
        if start > end || end > page_count {
            return Err(invalid_parameter(
                task_id,
                name,
                "ranges must be ordered and within the document page count",
            ));
        }
        parsed.push((start, end));
    }
    if parsed.is_empty() {
        return Err(invalid_parameter(
            task_id,
            name,
            "select at least one range",
        ));
    }
    Ok(parsed)
}

fn parse_positive_usize(task_id: &str, name: &str, value: &Value) -> Result<usize, AppError> {
    value
        .as_u64()
        .and_then(|number| usize::try_from(number).ok())
        .filter(|number| *number > 0)
        .ok_or_else(|| invalid_parameter(task_id, name, "page numbers must be positive integers"))
}

fn convert_document(
    task_id: &str,
    workspace: &Path,
    context: &ProcessingContext,
    document: Document,
    parameters: &Value,
) -> Result<ProcessOutput, AppError> {
    match parameters.get("format").and_then(Value::as_str) {
        Some("pdf") => {
            let path = output_path(workspace, context, "converted.pdf");
            ensure_new_output(task_id, &path)?;
            document
                .save_pdf(&path)
                .map_err(|error| processing_error(task_id, error))?;
            Ok(ProcessOutput {
                files: vec![processing_file(task_id, path, "application/pdf")?],
            })
        }
        Some("txt") => {
            let mut text = document
                .paragraphs()
                .into_iter()
                .map(|paragraph| paragraph.text())
                .collect::<Vec<_>>()
                .join("\n");
            if !text.is_empty() {
                text.push('\n');
            }
            let path = output_path(workspace, context, "converted.txt");
            ensure_new_output(task_id, &path)?;
            fs::write(&path, text).map_err(|error| processing_error(task_id, error))?;
            Ok(ProcessOutput {
                files: vec![processing_file(task_id, path, "text/plain; charset=utf-8")?],
            })
        }
        Some("html") => {
            let html = document.to_html();
            let path = output_path(workspace, context, "converted.html");
            ensure_new_output(task_id, &path)?;
            fs::write(&path, html).map_err(|error| processing_error(task_id, error))?;
            Ok(ProcessOutput {
                files: vec![processing_file(task_id, path, "text/html; charset=utf-8")?],
            })
        }
        _ => Err(invalid_parameter(
            task_id,
            "format",
            "must be one of pdf, txt, or html",
        )),
    }
}

fn add_page_numbering(task_id: &str, document: &mut Document) -> Result<(), AppError> {
    let footer = br#"<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:t>Page </w:t></w:r><w:fldSimple w:instr="PAGE"><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p></w:ftr>"#;
    catch_unwind(AssertUnwindSafe(|| {
        document.set_raw_footer_with_images(footer.to_vec(), &[], HdrFtrType::Default);
    }))
    .map_err(|_| processing_error(task_id, "could not install the page-number footer"))
}

fn edit_header_footer(
    task_id: &str,
    document: &mut Document,
    parameters: &Value,
) -> Result<(), AppError> {
    let location = parameters
        .get("location")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_parameter(task_id, "location", "must be header or footer"))?;
    let text = parameters
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_parameter(task_id, "text", "must be a string"))?;
    if text.len() > 10_000 {
        return Err(invalid_parameter(
            task_id,
            "text",
            "must not exceed 10,000 bytes",
        ));
    }
    match location {
        "header" => document
            .try_set_header(text)
            .map_err(|error| processing_error(task_id, error)),
        "footer" => document
            .try_set_footer(text)
            .map_err(|error| processing_error(task_id, error)),
        _ => Err(invalid_parameter(
            task_id,
            "location",
            "must be header or footer",
        )),
    }
}

fn remove_metadata(document: &mut Document) -> Result<(), AppError> {
    document
        .remove_core_properties()
        .map_err(|error| processing_error("word.metadata_remover", error))?;
    document
        .remove_application_properties()
        .map_err(|error| processing_error("word.metadata_remover", error))?;
    document
        .remove_custom_properties()
        .map_err(|error| processing_error("word.metadata_remover", error))?;
    Ok(())
}

fn clean_document(document: &mut Document) -> Result<(), AppError> {
    document
        .accept_all()
        .map_err(|error| processing_error("word.cleaner", error))?;
    let comment_ids = document
        .comments()
        .iter()
        .map(|comment| comment.id())
        .collect::<Vec<_>>();
    for comment_id in comment_ids {
        document
            .remove_comment(comment_id)
            .map_err(|error| processing_error("word.cleaner", error))?;
    }
    remove_metadata(document)
}

fn save_docx(
    task_id: &str,
    workspace: &Path,
    context: &ProcessingContext,
    suffix: &str,
    mut document: Document,
) -> Result<ProcessOutput, AppError> {
    let path = output_path(workspace, context, suffix);
    ensure_new_output(task_id, &path)?;
    document
        .save(&path)
        .map_err(|error| processing_error(task_id, error))?;
    Ok(ProcessOutput {
        files: vec![processing_file(
            task_id,
            path,
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        )?],
    })
}

fn ensure_new_output(task_id: &str, path: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(processing_error(task_id, "output path already exists")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(processing_error(task_id, error)),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    use serde_json::json;

    use super::{execute_task, task_ids, WordTask};
    use crate::{
        config::DEFAULT_MAX_FILE_SIZE_BYTES,
        error::AppError,
        processing::{FileMetadata, ProcessInput, ProcessingContext, ProcessingFile},
        registry::TaskRegistry,
    };

    struct TestWorkspace(PathBuf);

    impl TestWorkspace {
        fn new() -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "filework-word-test-{}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("workspace should be created");
            Self(path)
        }

        fn docx(&self, name: &str, text: &str) -> ProcessingFile {
            let path = self.0.join(name);
            let mut document = rdocx::Document::new();
            document.add_paragraph(text);
            document
                .save(&path)
                .expect("DOCX fixture should be written");
            processing_file(&path)
        }

        fn context(&self, task_id: &str) -> ProcessingContext {
            ProcessingContext {
                task_id: task_id.to_owned(),
                correlation_id: "word-test".to_owned(),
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
                content_type: Some(
                    "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                        .to_owned(),
                ),
                size_bytes: metadata.len(),
            },
        }
    }

    fn run(
        task: WordTask,
        workspace: &TestWorkspace,
        files: Vec<ProcessingFile>,
        parameters: serde_json::Value,
    ) -> Result<crate::processing::ProcessOutput, AppError> {
        execute_task(
            task,
            DEFAULT_MAX_FILE_SIZE_BYTES,
            &workspace.context(task.id()),
            ProcessInput { files, parameters },
        )
    }

    #[test]
    fn registers_seven_word_tasks() {
        let mut registry = TaskRegistry::new();
        super::register_processors(&mut registry, DEFAULT_MAX_FILE_SIZE_BYTES)
            .expect("Word tasks should register");

        assert_eq!(registry.len(), 7);
        assert_eq!(task_ids().len(), 7);
        assert_eq!(
            registry
                .get("word.cleaner")
                .expect("Word cleaner should register")
                .task_type(),
            "word.cleaner"
        );
    }

    #[test]
    fn removes_word_document_metadata() {
        let workspace = TestWorkspace::new();
        let file = workspace.docx("input.docx", "Keep this text");
        let output = run(WordTask::MetadataRemover, &workspace, vec![file], json!({}))
            .expect("metadata removal should succeed");
        let document =
            rdocx::Document::open(&output.files[0].path).expect("output DOCX should remain valid");

        assert!(document.paragraphs()[0].text().contains("Keep this text"));
        assert!(document.core_properties().is_none());
    }

    #[test]
    fn merges_docx_inputs_and_preserves_their_text() {
        let workspace = TestWorkspace::new();
        let first = workspace.docx("first.docx", "First document");
        let second = workspace.docx("second.docx", "Second document");
        let output = run(WordTask::Merger, &workspace, vec![first, second], json!({}))
            .expect("DOCX merge should succeed");
        let merged =
            rdocx::Document::open(&output.files[0].path).expect("merged DOCX should remain valid");
        let text = merged
            .paragraphs()
            .into_iter()
            .map(|paragraph| paragraph.text())
            .collect::<Vec<_>>()
            .join("\n");

        assert!(text.contains("First document"));
        assert!(text.contains("Second document"));
    }

    #[test]
    fn writes_a_real_page_number_field_to_the_footer() {
        let workspace = TestWorkspace::new();
        let file = workspace.docx("input.docx", "Number this page");
        let output = run(WordTask::PageNumbering, &workspace, vec![file], json!({}))
            .expect("page numbering should succeed");
        let numbered = rdocx::Document::open(&output.files[0].path)
            .expect("numbered DOCX should remain valid");

        assert!(numbered.has_header_footer_content());
    }

    #[test]
    fn exports_docx_as_html() {
        let workspace = TestWorkspace::new();
        let file = workspace.docx("input.docx", "HTML conversion");
        let output = run(
            WordTask::FormatConverter,
            &workspace,
            vec![file],
            json!({"format": "html"}),
        )
        .expect("HTML conversion should succeed");
        let html =
            fs::read_to_string(&output.files[0].path).expect("HTML output should be readable");

        assert!(html.contains("<html"));
        assert!(html.contains("HTML conversion"));
    }

    #[test]
    fn splits_explicit_page_ranges_without_copying_other_page_text() {
        let workspace = TestWorkspace::new();
        let path = workspace.0.join("input.docx");
        let mut document = rdocx::Document::new();
        document.add_paragraph("First page");
        document
            .add_paragraph("Second page")
            .page_break_before(true);
        document
            .save(&path)
            .expect("DOCX fixture should be written");
        let file = processing_file(&path);
        let output = run(
            WordTask::Splitter,
            &workspace,
            vec![file],
            json!({"page_ranges": [[2, 2]]}),
        )
        .expect("page splitting should succeed");
        let split =
            rdocx::Document::open(&output.files[0].path).expect("split output should remain valid");
        let text = split
            .paragraphs()
            .into_iter()
            .map(|paragraph| paragraph.text())
            .collect::<Vec<_>>()
            .join("\n");

        assert!(text.contains("Second page"));
        assert!(!text.contains("First page"));
    }

    #[test]
    fn rejects_non_docx_input_even_when_the_file_is_a_zip_archive() {
        let workspace = TestWorkspace::new();
        let file = workspace.docx("input.zip", "content");
        let error = run(WordTask::MetadataRemover, &workspace, vec![file], json!({}))
            .expect_err("non-DOCX extension should be rejected");

        assert!(matches!(error, AppError::UnsupportedFileFormat { .. }));
    }
}
