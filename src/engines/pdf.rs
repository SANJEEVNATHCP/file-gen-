use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
};

use hayro::{
    hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, PixmapSettings, RenderCache,
    RenderSettings,
};
use image::{DynamicImage, ImageFormat};
use lopdf::{
    content::{Content, Operation},
    dictionary,
    encryption::{
        crypt_filters::{Aes256CryptFilter, CryptFilter},
        EncryptionState, EncryptionVersion, Permissions,
    },
    Dictionary, Document, LoadOptions, Object, ObjectId, Stream,
};
use rand::Rng;
use serde_json::{json, Value};
use tokio::sync::Semaphore;

use crate::{
    error::AppError,
    processing::{FileMetadata, ProcessInput, ProcessOutput, ProcessingContext, ProcessingFile},
    processor::{
        param, InputFileSpec, ParameterSection, Processor, ProcessorFuture, ProcessorMetadata,
    },
    registry::TaskRegistry,
};

const MAX_PDF_PAGES: usize = 500;
const MAX_DECOMPRESSED_STREAM_BYTES: usize = 128 * 1024 * 1024;
const MAX_PAGE_CONTENT_BYTES: usize = 64 * 1024 * 1024;
const MAX_RENDER_EDGE: f32 = 4096.0;
const MAX_RENDER_PIXELS: f32 = 16_777_216.0;
const PDF_TASKS: [PdfTask; 15] = [
    PdfTask::Compress,
    PdfTask::Merge,
    PdfTask::Split,
    PdfTask::ExtractPages,
    PdfTask::DeletePages,
    PdfTask::RotatePages,
    PdfTask::ReorderPages,
    PdfTask::AddPageNumbers,
    PdfTask::AddWatermark,
    PdfTask::RemoveMetadata,
    PdfTask::ToImages,
    PdfTask::ImagesToPdf,
    PdfTask::ExtractImages,
    PdfTask::PageSizeConversion,
    PdfTask::Protect,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PdfTask {
    Compress,
    Merge,
    Split,
    ExtractPages,
    DeletePages,
    RotatePages,
    ReorderPages,
    AddPageNumbers,
    AddWatermark,
    RemoveMetadata,
    ToImages,
    ImagesToPdf,
    ExtractImages,
    PageSizeConversion,
    Protect,
}

#[derive(Clone)]
struct OverlayOptions {
    style: OverlayStyle,
    font_size: i64,
    position: String,
    target_pages: Option<Vec<u32>>,
    exclude_first_page: bool,
}

#[derive(Clone, Copy)]
enum OverlayStyle {
    PageNumber,
    Watermark,
}

impl PdfTask {
    fn id(self) -> &'static str {
        match self {
            Self::Compress => "pdf.compress",
            Self::Merge => "pdf.merge",
            Self::Split => "pdf.split",
            Self::ExtractPages => "pdf.extract_pages",
            Self::DeletePages => "pdf.delete_pages",
            Self::RotatePages => "pdf.rotate_pages",
            Self::ReorderPages => "pdf.reorder_pages",
            Self::AddPageNumbers => "pdf.add_page_numbers",
            Self::AddWatermark => "pdf.add_watermark",
            Self::RemoveMetadata => "pdf.remove_metadata",
            Self::ToImages => "pdf.to_images",
            Self::ImagesToPdf => "pdf.images_to_pdf",
            Self::ExtractImages => "pdf.extract_images",
            Self::PageSizeConversion => "pdf.page_size_conversion",
            Self::Protect => "pdf.protect",
        }
    }
}

pub fn task_ids() -> [&'static str; 15] {
    PDF_TASKS.map(PdfTask::id)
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
    for task in PDF_TASKS {
        registry.register(Arc::new(PdfProcessor {
            task,
            concurrency: Arc::clone(&concurrency),
            max_file_size_bytes,
        }))?;
    }
    Ok(())
}

struct PdfProcessor {
    task: PdfTask,
    concurrency: Arc<Semaphore>,
    max_file_size_bytes: u64,
}

impl Processor for PdfProcessor {
    fn task_type(&self) -> &'static str {
        self.task.id()
    }

    fn supported_input_formats(&self) -> &'static [&'static str] {
        match self.task {
            PdfTask::ImagesToPdf => &["png", "jpg", "jpeg", "webp"],
            _ => &["pdf"],
        }
    }

    fn supported_output_formats(&self) -> &'static [&'static str] {
        match self.task {
            PdfTask::ToImages => &["png"],
            PdfTask::ExtractImages => &["png", "jpg"],
            _ => &["pdf"],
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
            PdfTask::Compress => (
                "Compress PDF",
                "Compress PDF streams and objects to reduce file size.",
                1,
                1,
                vec![],
                json!({}),
                "Compressed PDF document.",
            ),
            PdfTask::Merge => (
                "Merge PDFs",
                "Combine 2 to 20 PDF documents into a single PDF.",
                2,
                20,
                vec![],
                json!({}),
                "Single merged PDF document.",
            ),
            PdfTask::Split => (
                "Split PDF",
                "Split a PDF by every page, custom page list, or fixed pages per output file.",
                1,
                1,
                vec![
                    param(
                        "mode",
                        "string",
                        false,
                        "How to split the PDF",
                        Some(json!("every_page")),
                        &["every_page", "ranges", "fixed_count"],
                    ),
                    param(
                        "pages",
                        "integer[]",
                        false,
                        "1-based page numbers to extract as split pages (used when mode is ranges)",
                        None,
                        &[],
                    )
                    .with_section(ParameterSection::Basic)
                    .with_visible_when("mode", json!("ranges")),
                    param(
                        "pages_per_output",
                        "integer",
                        false,
                        "Number of pages per output PDF (used when mode is fixed_count)",
                        Some(json!(1)),
                        &[],
                    )
                    .with_section(ParameterSection::Basic),
                ],
                json!({ "mode": "every_page", "pages_per_output": 1 }),
                "Multiple split PDF files.",
            ),
            PdfTask::ExtractPages => (
                "Extract PDF Pages",
                "Extract selected 1-based page numbers into a new PDF or separate PDFs.",
                1,
                1,
                vec![
                    param(
                        "pages",
                        "integer[]",
                        true,
                        "1-based page numbers to extract",
                        None,
                        &[],
                    )
                    .with_section(ParameterSection::Basic),
                    param(
                        "separate_files",
                        "boolean",
                        false,
                        "Save each extracted page as a separate PDF file",
                        Some(json!(false)),
                        &[],
                    ),
                ],
                json!({ "pages": [1], "separate_files": false }),
                "PDF containing only the selected pages.",
            ),
            PdfTask::DeletePages => (
                "Delete PDF Pages",
                "Remove selected 1-based page numbers from a PDF.",
                1,
                1,
                vec![param(
                    "pages",
                    "integer[]",
                    true,
                    "1-based page numbers to delete",
                    None,
                    &[],
                )
                .with_section(ParameterSection::Basic)],
                json!({ "pages": [1] }),
                "PDF with the selected pages removed.",
            ),
            PdfTask::RotatePages => (
                "Rotate PDF Pages",
                "Rotate all, odd, even, or selected pages by 90, 180, or 270 degrees.",
                1,
                1,
                vec![
                    param(
                        "degrees",
                        "integer",
                        true,
                        "Clockwise rotation angle",
                        Some(json!(90)),
                        &["90", "180", "270"],
                    ),
                    param(
                        "apply_to",
                        "string",
                        false,
                        "Which pages to rotate",
                        Some(json!("all")),
                        &["all", "odd", "even", "custom"],
                    ),
                    param(
                        "pages",
                        "integer[]",
                        false,
                        "Optional 1-based page numbers (used when apply_to is custom)",
                        None,
                        &[],
                    )
                    .with_section(ParameterSection::Selection)
                    .with_visible_when("apply_to", json!("custom"))
                    .with_disabled_when("apply_to", json!("all"))
                    .with_disabled_reason(
                        "Applies to all pages unless 'Selected pages' is chosen.",
                    ),
                ],
                json!({ "degrees": 90, "apply_to": "all" }),
                "PDF with rotated pages.",
            ),
            PdfTask::ReorderPages => (
                "Reorder PDF Pages",
                "Reorder all pages of a PDF using a complete 1-based permutation.",
                1,
                1,
                vec![param(
                    "order",
                    "integer[]",
                    true,
                    "Complete 1-based page order",
                    None,
                    &[],
                )],
                json!({ "order": [1] }),
                "PDF with pages in the requested order.",
            ),
            PdfTask::AddPageNumbers => (
                "Add Page Numbers",
                "Stamp sequential page numbers onto pages with custom position, prefix, and size.",
                1,
                1,
                vec![
                    param(
                        "start",
                        "integer",
                        false,
                        "Starting page number (>= 1)",
                        Some(json!(1)),
                        &[],
                    ),
                    param(
                        "prefix",
                        "string",
                        false,
                        "Optional text before each number (e.g. 'Page ')",
                        Some(json!("")),
                        &[],
                    ),
                    param(
                        "suffix",
                        "string",
                        false,
                        "Optional text after each number",
                        Some(json!("")),
                        &[],
                    ),
                    param(
                        "position",
                        "string",
                        false,
                        "Where to place the page number",
                        Some(json!("bottom_center")),
                        &[
                            "bottom_center",
                            "bottom_left",
                            "bottom_right",
                            "top_center",
                            "top_right",
                        ],
                    ),
                    param(
                        "font_size",
                        "integer",
                        false,
                        "Font size in points (8-36)",
                        Some(json!(10)),
                        &[],
                    ),
                    param(
                        "exclude_first_page",
                        "boolean",
                        false,
                        "Skip numbering on page 1 (cover page)",
                        Some(json!(false)),
                        &[],
                    ),
                ],
                json!({
                    "start": 1,
                    "prefix": "",
                    "suffix": "",
                    "position": "bottom_center",
                    "font_size": 10,
                    "exclude_first_page": false
                }),
                "PDF with page numbers added.",
            ),
            PdfTask::AddWatermark => (
                "Add Watermark",
                "Overlay diagonal watermark text onto all or selected pages.",
                1,
                1,
                vec![
                    param(
                        "text",
                        "string",
                        true,
                        "Watermark text (1-80 characters)",
                        None,
                        &[],
                    ),
                    param(
                        "font_size",
                        "integer",
                        false,
                        "Watermark font size in points (12-96)",
                        Some(json!(48)),
                        &[],
                    ),
                    param(
                        "pages",
                        "integer[]",
                        false,
                        "Optional 1-based pages to watermark (defaults to all pages)",
                        None,
                        &[],
                    ),
                ],
                json!({ "text": "CONFIDENTIAL", "font_size": 48 }),
                "Watermarked PDF document.",
            ),
            PdfTask::RemoveMetadata => (
                "Remove PDF Metadata",
                "Strip Info dictionary and XMP metadata from a PDF.",
                1,
                1,
                vec![],
                json!({}),
                "PDF without document metadata.",
            ),
            PdfTask::ToImages => (
                "PDF to Images",
                "Render each PDF page as a PNG image.",
                1,
                1,
                vec![],
                json!({}),
                "One PNG image per PDF page.",
            ),
            PdfTask::ImagesToPdf => (
                "Images to PDF",
                "Combine 1 to 100 PNG, JPEG, or WebP images into a PDF.",
                1,
                100,
                vec![],
                json!({}),
                "PDF document containing one page per image.",
            ),
            PdfTask::ExtractImages => (
                "Extract Images from PDF",
                "Extract embedded raster images from a PDF.",
                1,
                1,
                vec![],
                json!({}),
                "Extracted PNG or JPEG image files.",
            ),
            PdfTask::PageSizeConversion => (
                "Change PDF Page Size",
                "Scale PDF pages to a standard page size.",
                1,
                1,
                vec![param(
                    "size",
                    "string",
                    true,
                    "Target page size",
                    Some(json!("a4")),
                    &["a4", "letter", "legal", "a3", "a5"],
                )],
                json!({ "size": "a4" }),
                "PDF with resized pages.",
            ),
            PdfTask::Protect => (
                "Protect PDF",
                "Encrypt a PDF with AES-256 user password protection.",
                1,
                1,
                vec![param(
                    "password",
                    "string",
                    true,
                    "User password for opening the PDF",
                    None,
                    &[],
                )],
                json!({}),
                "Password-protected PDF document.",
            ),
        };
        ProcessorMetadata {
            task_id: self.task.id(),
            display_name,
            category: "pdf",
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
                .map_err(|error| processing_error(self.task, error))?;
            let task = self.task;
            let max_file_size_bytes = self.max_file_size_bytes;
            let context = context.clone();

            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                execute_task(task, max_file_size_bytes, &context, input)
            })
            .await
            .map_err(|error| processing_error(task, error))?
        })
    }
}

fn execute_task(
    task: PdfTask,
    max_file_size_bytes: u64,
    context: &ProcessingContext,
    input: ProcessInput,
) -> Result<ProcessOutput, AppError> {
    let workspace = canonical_workspace(&context.workspace_dir)?;
    validate_input_files(task, &workspace, &input, max_file_size_bytes)?;
    match task {
        PdfTask::Compress => {
            let mut document = load_single_pdf(task, &workspace, &input)?;
            document.compress();
            save_pdf(task, &workspace, context, "compressed.pdf", document)
        }
        PdfTask::Merge => {
            let inputs = require_inputs(task, &workspace, &input, 2, 20)?;
            let documents = inputs
                .iter()
                .map(|path| load_pdf(task, path))
                .collect::<Result<Vec<_>, _>>()?;
            let document = merge_documents(task, documents)?;
            save_pdf(task, &workspace, context, "merged.pdf", document)
        }
        PdfTask::Split => {
            let input_path = require_single_input(task, &workspace, &input)?;
            let source = load_pdf(task, &input_path)?;
            let page_count = checked_page_count(task, &source)?;
            let (mode, groups) = compute_split_page_groups(page_count, &input.parameters)?;
            let mut files = Vec::with_capacity(groups.len());
            for (idx, group) in groups.into_iter().enumerate() {
                let mut document = source.clone();
                set_page_order(task, &mut document, &group)?;
                prune_unreachable_objects(&mut document);
                let file_name = if mode == "every_page" || group.len() == 1 {
                    format!("page-{:04}.pdf", group[0])
                } else {
                    format!("split-{:04}.pdf", idx + 1)
                };
                let path = output_path(&workspace, context, &file_name);
                save_document(task, &path, document)?;
                files.push(processing_file(task, path, "application/pdf")?);
            }
            Ok(ProcessOutput { files })
        }
        PdfTask::ExtractPages => {
            let input_path = require_single_input(task, &workspace, &input)?;
            let source = load_pdf(task, &input_path)?;
            let page_count = checked_page_count(task, &source)?;
            let requested = required_page_list(task, &input.parameters, "pages")?;
            validate_page_list(task, &requested, page_count, false)?;
            let separate_files = optional_bool(task, &input.parameters, "separate_files", false)?;
            if separate_files {
                let mut files = Vec::with_capacity(requested.len());
                for page_num in requested {
                    let mut document = source.clone();
                    set_page_order(task, &mut document, &[page_num])?;
                    prune_unreachable_objects(&mut document);
                    let file_name = format!("extracted-page-{page_num:04}.pdf");
                    let path = output_path(&workspace, context, &file_name);
                    save_document(task, &path, document)?;
                    files.push(processing_file(task, path, "application/pdf")?);
                }
                Ok(ProcessOutput { files })
            } else {
                let mut document = source;
                set_page_order(task, &mut document, &requested)?;
                prune_unreachable_objects(&mut document);
                save_pdf(task, &workspace, context, "extracted-pages.pdf", document)
            }
        }
        PdfTask::DeletePages => {
            let input_path = require_single_input(task, &workspace, &input)?;
            let mut document = load_pdf(task, &input_path)?;
            let page_count = checked_page_count(task, &document)?;
            let deleted = required_page_list(task, &input.parameters, "pages")?;
            validate_page_list(task, &deleted, page_count, false)?;
            let keep = (1..=page_count as u32)
                .filter(|page| !deleted.contains(page))
                .collect::<Vec<_>>();
            if keep.is_empty() {
                return Err(invalid_parameter(task, "pages", "cannot delete every page"));
            }
            set_page_order(task, &mut document, &keep)?;
            prune_unreachable_objects(&mut document);
            save_pdf(task, &workspace, context, "pages-deleted.pdf", document)
        }
        PdfTask::RotatePages => {
            let input_path = require_single_input(task, &workspace, &input)?;
            let mut document = load_pdf(task, &input_path)?;
            let rotation = required_integer(task, &input.parameters, "degrees")?;
            if ![90, 180, 270].contains(&rotation) {
                return Err(invalid_parameter(
                    task,
                    "degrees",
                    "must be 90, 180, or 270",
                ));
            }
            let page_count = checked_page_count(task, &document)?;
            let apply_to = optional_text(task, &input.parameters, "apply_to", "all")?;
            let has_explicit_pages = input.parameters.get("pages").is_some();
            let pages: Vec<u32> =
                if apply_to == "custom" || (apply_to == "all" && has_explicit_pages) {
                    optional_page_list(task, &input.parameters, "pages", page_count)?
                } else {
                    match apply_to.as_str() {
                        "all" => (1..=page_count as u32).collect(),
                        "odd" => (1..=page_count as u32).filter(|p| p % 2 == 1).collect(),
                        "even" => (1..=page_count as u32).filter(|p| p % 2 == 0).collect(),
                        other => {
                            return Err(invalid_parameter(
                                task,
                                "apply_to",
                                &format!("unsupported apply_to '{other}'"),
                            ));
                        }
                    }
                };
            for page_number in pages {
                let page_id = page_id(task, &document, page_number)?;
                let inherited_rotation = inherited_object(task, &document, page_id, b"Rotate")
                    .ok()
                    .and_then(|object| object.as_i64().ok())
                    .unwrap_or(0);
                let new_rotation = (inherited_rotation + rotation).rem_euclid(360);
                document
                    .get_dictionary_mut(page_id)
                    .map_err(|error| processing_error(task, error))?
                    .set("Rotate", new_rotation);
            }
            save_pdf(task, &workspace, context, "rotated.pdf", document)
        }
        PdfTask::ReorderPages => {
            let input_path = require_single_input(task, &workspace, &input)?;
            let mut document = load_pdf(task, &input_path)?;
            let page_count = checked_page_count(task, &document)?;
            let order = required_page_list(task, &input.parameters, "order")?;
            validate_page_list(task, &order, page_count, true)?;
            set_page_order(task, &mut document, &order)?;
            prune_unreachable_objects(&mut document);
            save_pdf(task, &workspace, context, "reordered.pdf", document)
        }
        PdfTask::AddPageNumbers => {
            let input_path = require_single_input(task, &workspace, &input)?;
            let mut document = load_pdf(task, &input_path)?;
            let start = optional_integer(task, &input.parameters, "start", 1)?;
            if start < 1 {
                return Err(invalid_parameter(task, "start", "must be at least 1"));
            }
            if start.checked_add(MAX_PDF_PAGES as i64).is_none() {
                return Err(invalid_parameter(
                    task,
                    "start",
                    "page number would overflow",
                ));
            }
            let prefix = optional_text(task, &input.parameters, "prefix", "")?;
            let suffix = optional_text(task, &input.parameters, "suffix", "")?;
            let position = optional_text(task, &input.parameters, "position", "bottom_center")?;
            if !matches!(
                position.as_str(),
                "bottom_center" | "bottom_left" | "bottom_right" | "top_center" | "top_right"
            ) {
                return Err(invalid_parameter(
                    task,
                    "position",
                    "unsupported page number position",
                ));
            }
            let font_size = optional_integer(task, &input.parameters, "font_size", 10)?;
            if !(8..=36).contains(&font_size) {
                return Err(invalid_parameter(
                    task,
                    "font_size",
                    "must be between 8 and 36",
                ));
            }
            let exclude_first_page =
                optional_bool(task, &input.parameters, "exclude_first_page", false)?;
            let options = OverlayOptions {
                style: OverlayStyle::PageNumber,
                font_size,
                position,
                target_pages: None,
                exclude_first_page,
            };
            add_page_labels(task, &mut document, &options, |index, _| {
                let num = start + index as i64;
                format!("{prefix}{num}{suffix}")
            })?;
            save_pdf(task, &workspace, context, "numbered.pdf", document)
        }
        PdfTask::AddWatermark => {
            let input_path = require_single_input(task, &workspace, &input)?;
            let mut document = load_pdf(task, &input_path)?;
            let text = required_text(task, &input.parameters, "text")?;
            validate_overlay_text(task, &text)?;
            let font_size = optional_integer(task, &input.parameters, "font_size", 48)?;
            if !(12..=96).contains(&font_size) {
                return Err(invalid_parameter(
                    task,
                    "font_size",
                    "must be between 12 and 96",
                ));
            }
            let page_count = checked_page_count(task, &document)?;
            let target_pages = if input.parameters.get("pages").is_some() {
                Some(optional_page_list(
                    task,
                    &input.parameters,
                    "pages",
                    page_count,
                )?)
            } else {
                None
            };
            let options = OverlayOptions {
                style: OverlayStyle::Watermark,
                font_size,
                position: "center".to_owned(),
                target_pages,
                exclude_first_page: false,
            };
            add_page_labels(task, &mut document, &options, |_, _| text.clone())?;
            save_pdf(task, &workspace, context, "watermarked.pdf", document)
        }
        PdfTask::RemoveMetadata => {
            let input_path = require_single_input(task, &workspace, &input)?;
            let mut document = load_pdf(task, &input_path)?;
            remove_metadata(&mut document)?;
            prune_unreachable_objects(&mut document);
            save_pdf(task, &workspace, context, "metadata-removed.pdf", document)
        }
        PdfTask::ToImages => {
            let input_path = require_single_input(task, &workspace, &input)?;
            render_pdf(task, &input_path, &workspace, context)
        }
        PdfTask::ImagesToPdf => {
            let inputs = require_inputs(task, &workspace, &input, 1, 100)?;
            let document = images_to_pdf(task, &inputs)?;
            save_pdf(task, &workspace, context, "images.pdf", document)
        }
        PdfTask::ExtractImages => {
            let input_path = require_single_input(task, &workspace, &input)?;
            extract_images(task, &input_path, &workspace, context)
        }
        PdfTask::PageSizeConversion => {
            let input_path = require_single_input(task, &workspace, &input)?;
            let mut document = load_pdf(task, &input_path)?;
            let size = required_text(task, &input.parameters, "size")?;
            resize_pages(task, &mut document, &size)?;
            save_pdf(task, &workspace, context, "resized-pages.pdf", document)
        }
        PdfTask::Protect => {
            let input_path = require_single_input(task, &workspace, &input)?;
            let mut document = load_pdf(task, &input_path)?;
            let password = required_text(task, &input.parameters, "password")?;
            protect_document(task, &mut document, &password)?;
            save_pdf(task, &workspace, context, "protected.pdf", document)
        }
    }
}

fn canonical_workspace(path: &Path) -> Result<PathBuf, AppError> {
    let canonical = path.canonicalize().map_err(|error| AppError::FileAccess {
        detail: error.to_string(),
    })?;
    if !canonical.is_dir() {
        return Err(AppError::FileAccess {
            detail: "processing workspace is not a directory".to_owned(),
        });
    }
    Ok(canonical)
}

fn validate_input_files(
    task: PdfTask,
    workspace: &Path,
    input: &ProcessInput,
    max_file_size_bytes: u64,
) -> Result<(), AppError> {
    for file in &input.files {
        let canonical = file
            .path
            .canonicalize()
            .map_err(|error| processing_error(task, error))?;
        if !canonical.starts_with(workspace) || !canonical.is_file() {
            return Err(AppError::InvalidFileName {
                detail: "input must be a regular file inside the processing workspace".to_owned(),
            });
        }
        let size_bytes = fs::metadata(&canonical)
            .map_err(|error| processing_error(task, error))?
            .len();
        if size_bytes > max_file_size_bytes {
            return Err(AppError::FileTooLarge {
                size_bytes,
                max_bytes: max_file_size_bytes,
            });
        }
    }
    Ok(())
}

fn require_inputs(
    task: PdfTask,
    workspace: &Path,
    input: &ProcessInput,
    minimum: usize,
    maximum: usize,
) -> Result<Vec<PathBuf>, AppError> {
    if input.files.len() < minimum || input.files.len() > maximum {
        return Err(invalid_parameter(
            task,
            "files",
            &format!("expected between {minimum} and {maximum} input files"),
        ));
    }

    input
        .files
        .iter()
        .map(|file| {
            let canonical = file
                .path
                .canonicalize()
                .map_err(|error| processing_error(task, error))?;
            if !canonical.starts_with(workspace) || !canonical.is_file() {
                return Err(AppError::InvalidFileName {
                    detail: "input must be a regular file inside the processing workspace"
                        .to_owned(),
                });
            }
            Ok(canonical)
        })
        .collect()
}

fn require_single_input(
    task: PdfTask,
    workspace: &Path,
    input: &ProcessInput,
) -> Result<PathBuf, AppError> {
    if input.files.len() != 1 {
        return Err(invalid_parameter(
            task,
            "files",
            "expected exactly one input file",
        ));
    }
    let canonical = input.files[0]
        .path
        .canonicalize()
        .map_err(|error| processing_error(task, error))?;
    if !canonical.starts_with(workspace) || !canonical.is_file() {
        return Err(AppError::InvalidFileName {
            detail: "input must be a regular file inside the processing workspace".to_owned(),
        });
    }
    Ok(canonical)
}

fn load_single_pdf(
    task: PdfTask,
    workspace: &Path,
    input: &ProcessInput,
) -> Result<Document, AppError> {
    let path = require_single_input(task, workspace, input)?;
    load_pdf(task, &path)
}

fn load_pdf(task: PdfTask, path: &Path) -> Result<Document, AppError> {
    let options = LoadOptions::with_max_decompressed_size(MAX_DECOMPRESSED_STREAM_BYTES);
    let document = Document::load_with_options(path, options)
        .map_err(|error| processing_error(task, error))?;
    checked_page_count(task, &document)?;
    Ok(document)
}

fn checked_page_count(task: PdfTask, document: &Document) -> Result<usize, AppError> {
    let count = document.get_pages().len();
    if count == 0 || count > MAX_PDF_PAGES {
        return Err(invalid_parameter(
            task,
            "file",
            &format!("PDF must contain between 1 and {MAX_PDF_PAGES} pages"),
        ));
    }
    Ok(count)
}

fn page_id(task: PdfTask, document: &Document, page_number: u32) -> Result<ObjectId, AppError> {
    document
        .get_pages()
        .get(&page_number)
        .copied()
        .ok_or_else(|| invalid_parameter(task, "pages", "page number is outside the document"))
}

fn set_page_order(task: PdfTask, document: &mut Document, order: &[u32]) -> Result<(), AppError> {
    let pages = document.get_pages();
    validate_page_list(task, order, pages.len(), false)?;
    let ordered_ids = order
        .iter()
        .map(|page| {
            pages.get(page).copied().ok_or_else(|| {
                invalid_parameter(task, "pages", "page number is outside the document")
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let pages_root = page_tree_root(task, document)?;

    for object_id in &ordered_ids {
        document
            .get_dictionary_mut(*object_id)
            .map_err(|error| processing_error(task, error))?
            .set("Parent", Object::Reference(pages_root));
    }

    let root = document
        .get_dictionary_mut(pages_root)
        .map_err(|error| processing_error(task, error))?;
    root.set(
        "Kids",
        ordered_ids
            .iter()
            .copied()
            .map(Object::Reference)
            .collect::<Vec<_>>(),
    );
    root.set("Count", ordered_ids.len() as i64);
    root.remove(b"Parent");
    Ok(())
}

fn validate_page_list(
    task: PdfTask,
    pages: &[u32],
    page_count: usize,
    require_complete_order: bool,
) -> Result<(), AppError> {
    if pages.is_empty() {
        return Err(invalid_parameter(task, "pages", "must not be empty"));
    }
    let unique = pages.iter().copied().collect::<HashSet<_>>();
    if unique.len() != pages.len()
        || pages
            .iter()
            .any(|page| *page == 0 || *page as usize > page_count)
    {
        return Err(invalid_parameter(
            task,
            "pages",
            "page numbers must be unique and within the document",
        ));
    }
    if require_complete_order && pages.len() != page_count {
        return Err(invalid_parameter(
            task,
            "order",
            "must contain every page exactly once",
        ));
    }
    Ok(())
}

fn page_tree_root(task: PdfTask, document: &Document) -> Result<ObjectId, AppError> {
    let catalog_id = document
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|error| processing_error(task, error))?;
    document
        .get_dictionary(catalog_id)
        .and_then(|catalog| catalog.get(b"Pages"))
        .and_then(Object::as_reference)
        .map_err(|error| processing_error(task, error))
}

fn inherited_object(
    task: PdfTask,
    document: &Document,
    page_id: ObjectId,
    key: &[u8],
) -> Result<Object, AppError> {
    let mut current = page_id;
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(current) {
            return Err(processing_error(task, "cycle in page tree"));
        }
        let dictionary = document
            .get_dictionary(current)
            .map_err(|error| processing_error(task, error))?;
        if let Ok(value) = dictionary.get(key) {
            let (_, object) = document
                .dereference(value)
                .map_err(|error| processing_error(task, error))?;
            return Ok(object.clone());
        }
        let parent = dictionary
            .get(b"Parent")
            .and_then(Object::as_reference)
            .map_err(|error| processing_error(task, error))?;
        current = parent;
    }
}

fn prune_unreachable_objects(document: &mut Document) {
    let reachable = document
        .traverse_objects(|_| {})
        .into_iter()
        .collect::<HashSet<_>>();
    document
        .objects
        .retain(|object_id, _| reachable.contains(object_id));
}

fn merge_documents(task: PdfTask, mut documents: Vec<Document>) -> Result<Document, AppError> {
    if documents.len() < 2 {
        return Err(invalid_parameter(
            task,
            "files",
            "merge requires at least two PDFs",
        ));
    }
    let mut output = documents.remove(0);
    let root_pages = page_tree_root(task, &output)?;
    let mut page_ids = output.get_pages().into_values().collect::<Vec<_>>();

    for page_id in &page_ids {
        materialize_page_attributes(task, &mut output, *page_id)?;
    }

    for mut source in documents {
        let source_page_ids = source.get_pages().into_values().collect::<Vec<_>>();
        for page_id in &source_page_ids {
            materialize_page_attributes(task, &mut source, *page_id)?;
        }
        source.renumber_objects_with(output.max_id + 1);
        let remapped_page_ids = source.get_pages().into_values().collect::<Vec<_>>();
        if page_ids.len() + remapped_page_ids.len() > MAX_PDF_PAGES {
            return Err(invalid_parameter(
                task,
                "files",
                "merged PDF would exceed the page limit",
            ));
        }

        for page_id in &remapped_page_ids {
            let mut page = source
                .get_dictionary(*page_id)
                .map_err(|error| processing_error(task, error))?
                .clone();
            page.set("Parent", Object::Reference(root_pages));
            output.objects.insert(*page_id, Object::Dictionary(page));
        }

        for (object_id, object) in source.objects {
            match object.type_name().unwrap_or_default() {
                b"Catalog" | b"Pages" | b"Page" => {}
                _ => {
                    output.objects.insert(object_id, object);
                }
            }
        }
        page_ids.extend(remapped_page_ids);
        output.max_id = output.max_id.max(source.max_id);
    }

    let pages_dictionary = output
        .get_dictionary_mut(root_pages)
        .map_err(|error| processing_error(task, error))?;
    pages_dictionary.set(
        "Kids",
        page_ids
            .iter()
            .copied()
            .map(Object::Reference)
            .collect::<Vec<_>>(),
    );
    pages_dictionary.set("Count", page_ids.len() as i64);
    pages_dictionary.remove(b"Parent");
    prune_unreachable_objects(&mut output);
    checked_page_count(task, &output)?;
    Ok(output)
}

fn materialize_page_attributes(
    task: PdfTask,
    document: &mut Document,
    page_id: ObjectId,
) -> Result<(), AppError> {
    let media_box = inherited_object(task, document, page_id, b"MediaBox")?;
    let resources = inherited_object(task, document, page_id, b"Resources")
        .unwrap_or(Object::Dictionary(Dictionary::new()));
    let crop_box = inherited_object(task, document, page_id, b"CropBox").ok();
    let rotation = inherited_object(task, document, page_id, b"Rotate").ok();
    let page = document
        .get_dictionary_mut(page_id)
        .map_err(|error| processing_error(task, error))?;
    page.set("MediaBox", media_box);
    page.set("Resources", resources);
    if let Some(crop_box) = crop_box {
        page.set("CropBox", crop_box);
    }
    if let Some(rotation) = rotation {
        page.set("Rotate", rotation);
    }
    Ok(())
}

fn add_page_labels(
    task: PdfTask,
    document: &mut Document,
    options: &OverlayOptions,
    label_for_page: impl Fn(usize, ObjectId) -> String,
) -> Result<(), AppError> {
    let pages = document.get_pages().into_values().collect::<Vec<_>>();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });

    for (index, page_id) in pages.into_iter().enumerate() {
        let page_num = (index + 1) as u32;
        if options.exclude_first_page && page_num == 1 {
            continue;
        }
        if let Some(target_pages) = &options.target_pages {
            if !target_pages.contains(&page_num) {
                continue;
            }
        }
        let label = label_for_page(index, page_id);
        validate_overlay_text(task, &label)?;
        add_font_to_page(task, document, page_id, font_id)?;

        let (left, bottom, right, top) = page_box(task, document, page_id, b"MediaBox")?;
        let font_size = options.font_size;
        let content = match options.style {
            OverlayStyle::PageNumber => {
                let text_width = (label.len() as f32) * (font_size as f32) * 0.5;
                let x = match options.position.as_str() {
                    "bottom_left" => left + 24.0,
                    "bottom_right" | "top_right" => (right - 24.0 - text_width).max(left + 12.0),
                    _ => left + ((right - left) / 2.0) - (text_width / 2.0),
                };
                let y = match options.position.as_str() {
                    "top_center" | "top_right" => (top - 28.0).max(bottom + 12.0),
                    _ => bottom + 20.0,
                };
                Content {
                    operations: vec![
                        Operation::new("BT", vec![]),
                        Operation::new(
                            "Tf",
                            vec![Object::Name(b"FWFileworkFont".to_vec()), font_size.into()],
                        ),
                        Operation::new("Td", vec![Object::Real(x), Object::Real(y)]),
                        Operation::new("Tj", vec![Object::string_literal(label)]),
                        Operation::new("ET", vec![]),
                    ],
                }
            }
            OverlayStyle::Watermark => {
                let x = left + ((right - left) / 2.0);
                let y = bottom + ((top - bottom) / 2.0);
                Content {
                    operations: vec![
                        Operation::new("q", vec![]),
                        Operation::new(
                            "rg",
                            vec![Object::Real(0.65), Object::Real(0.65), Object::Real(0.65)],
                        ),
                        Operation::new("BT", vec![]),
                        Operation::new(
                            "Tf",
                            vec![Object::Name(b"FWFileworkFont".to_vec()), font_size.into()],
                        ),
                        Operation::new(
                            "Tm",
                            vec![
                                Object::Real(0.866),
                                Object::Real(0.5),
                                Object::Real(-0.5),
                                Object::Real(0.866),
                                Object::Real(x),
                                Object::Real(y),
                            ],
                        ),
                        Operation::new("Tj", vec![Object::string_literal(label)]),
                        Operation::new("ET", vec![]),
                        Operation::new("Q", vec![]),
                    ],
                }
            }
        };
        let encoded = content
            .encode()
            .map_err(|error| processing_error(task, error))?;
        document
            .add_page_contents(page_id, encoded)
            .map_err(|error| processing_error(task, error))?;
    }
    Ok(())
}

fn add_font_to_page(
    task: PdfTask,
    document: &mut Document,
    page_id: ObjectId,
    font_id: ObjectId,
) -> Result<(), AppError> {
    let mut resources = document
        .get_page_resources(page_id)
        .map_err(|error| processing_error(task, error))?
        .0
        .cloned()
        .unwrap_or_default();
    let font_object = resources.get(b"Font").ok().cloned();
    let mut fonts = match font_object {
        Some(Object::Dictionary(dictionary)) => dictionary,
        Some(Object::Reference(object_id)) => document
            .get_dictionary(object_id)
            .map_err(|error| processing_error(task, error))?
            .clone(),
        None => Dictionary::new(),
        Some(_) => return Err(processing_error(task, "invalid font resources")),
    };
    fonts.set("FWFileworkFont", Object::Reference(font_id));
    resources.set("Font", Object::Dictionary(fonts));
    document
        .get_dictionary_mut(page_id)
        .map_err(|error| processing_error(task, error))?
        .set("Resources", Object::Dictionary(resources));
    Ok(())
}

fn remove_metadata(document: &mut Document) -> Result<(), AppError> {
    document.trailer.remove(b"Info");
    let catalog_id = document
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|error| processing_error(PdfTask::RemoveMetadata, error))?;
    document
        .get_dictionary_mut(catalog_id)
        .map_err(|error| processing_error(PdfTask::RemoveMetadata, error))?
        .remove(b"Metadata");
    Ok(())
}

fn resize_pages(task: PdfTask, document: &mut Document, size_name: &str) -> Result<(), AppError> {
    let (target_width, target_height) = match size_name.to_ascii_lowercase().as_str() {
        "a4" => (595.28_f32, 841.89_f32),
        "a3" => (841.89_f32, 1190.55_f32),
        "letter" => (612.0_f32, 792.0_f32),
        _ => {
            return Err(invalid_parameter(
                task,
                "size",
                "supported values are A3, A4, and Letter",
            ));
        }
    };

    let pages = document.get_pages().into_values().collect::<Vec<_>>();
    for page_id in pages {
        let (left, bottom, right, top) = page_box(task, document, page_id, b"MediaBox")?;
        let old_width = right - left;
        let old_height = top - bottom;
        if old_width <= 0.0 || old_height <= 0.0 {
            return Err(processing_error(task, "PDF page has invalid dimensions"));
        }
        let scale = (target_width / old_width).min(target_height / old_height);
        let offset_x = (target_width - old_width * scale) / 2.0 - left * scale;
        let offset_y = (target_height - old_height * scale) / 2.0 - bottom * scale;

        let mut content = format!("q {scale} 0 0 {scale} {offset_x} {offset_y} cm\n").into_bytes();
        content.extend(
            document
                .get_page_content_with_limit(page_id, MAX_PAGE_CONTENT_BYTES)
                .map_err(|error| processing_error(task, error))?,
        );
        content.extend_from_slice(b"\nQ\n");
        let content_id = document.add_object(Stream::new(Dictionary::new(), content));
        let page = document
            .get_dictionary_mut(page_id)
            .map_err(|error| processing_error(task, error))?;
        page.set(
            "MediaBox",
            vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Real(target_width),
                Object::Real(target_height),
            ],
        );
        page.set(
            "CropBox",
            vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Real(target_width),
                Object::Real(target_height),
            ],
        );
        page.set("Contents", Object::Reference(content_id));
    }
    Ok(())
}

fn page_box(
    task: PdfTask,
    document: &Document,
    page_id: ObjectId,
    key: &[u8],
) -> Result<(f32, f32, f32, f32), AppError> {
    let object = inherited_object(task, document, page_id, key)?;
    let values = object
        .as_array()
        .map_err(|error| processing_error(task, error))?;
    if values.len() != 4 {
        return Err(processing_error(task, "invalid PDF page box"));
    }
    let mut coordinates = [0.0_f32; 4];
    for (index, value) in values.iter().enumerate() {
        coordinates[index] = match value {
            Object::Integer(number) => *number as f32,
            Object::Real(number) => *number,
            _ => return Err(processing_error(task, "invalid PDF page box coordinate")),
        };
    }
    Ok((
        coordinates[0],
        coordinates[1],
        coordinates[2],
        coordinates[3],
    ))
}

fn images_to_pdf(task: PdfTask, inputs: &[PathBuf]) -> Result<Document, AppError> {
    let mut document = Document::with_version("1.5");
    let pages_root = document.new_object_id();
    let mut page_ids = Vec::with_capacity(inputs.len());

    for (index, path) in inputs.iter().enumerate() {
        let bytes = fs::read(path).map_err(|error| processing_error(task, error))?;
        let decoded =
            image::load_from_memory(&bytes).map_err(|error| processing_error(task, error))?;
        let width = decoded.width();
        let height = decoded.height();
        validate_image_dimensions(task, width, height)?;
        let image_stream =
            lopdf::xobject::image_from(bytes).map_err(|error| processing_error(task, error))?;
        let image_id = document.add_object(image_stream);
        let resource_name = format!("FWImage{index}");
        let points_per_pixel = 72.0 / 150.0;
        let page_width = width as f32 * points_per_pixel;
        let page_height = height as f32 * points_per_pixel;
        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![
                        Object::Real(page_width),
                        Object::Integer(0),
                        Object::Integer(0),
                        Object::Real(page_height),
                        Object::Integer(0),
                        Object::Integer(0),
                    ],
                ),
                Operation::new("Do", vec![Object::Name(resource_name.as_bytes().to_vec())]),
                Operation::new("Q", vec![]),
            ],
        };
        let content_id = document.add_object(Stream::new(
            Dictionary::new(),
            content
                .encode()
                .map_err(|error| processing_error(task, error))?,
        ));
        let mut xobjects = Dictionary::new();
        xobjects.set(
            resource_name.as_bytes().to_vec(),
            Object::Reference(image_id),
        );
        let mut resources = Dictionary::new();
        resources.set("XObject", Object::Dictionary(xobjects));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_root,
            "Contents" => content_id,
            "MediaBox" => vec![
                0.into(),
                0.into(),
                Object::Real(page_width),
                Object::Real(page_height)
            ],
            "Resources" => Object::Dictionary(resources)
        });
        page_ids.push(page_id);
    }

    document.objects.insert(
        pages_root,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => page_ids.iter().copied().map(Object::Reference).collect::<Vec<_>>(),
            "Count" => page_ids.len() as i64,
        }),
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_root,
    });
    document.trailer.set("Root", Object::Reference(catalog_id));
    Ok(document)
}

fn render_pdf(
    task: PdfTask,
    input_path: &Path,
    workspace: &Path,
    context: &ProcessingContext,
) -> Result<ProcessOutput, AppError> {
    let _ = load_pdf(task, input_path)?;
    let bytes = fs::read(input_path).map_err(|error| processing_error(task, error))?;
    let pdf =
        Pdf::new(Arc::new(bytes)).map_err(|error| processing_error(task, format!("{error:?}")))?;
    let pages = pdf.pages();
    if pages.is_empty() || pages.len() > MAX_PDF_PAGES {
        return Err(invalid_parameter(
            task,
            "file",
            &format!("PDF must contain between 1 and {MAX_PDF_PAGES} pages"),
        ));
    }

    let cache = RenderCache::new();
    let interpreter_settings = InterpreterSettings::default();
    let render_settings = RenderSettings::default();
    let mut files = Vec::with_capacity(pages.len());
    for (index, page) in pages.iter().enumerate() {
        let (width, height) = page.render_dimensions();
        if !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
            || width > 1_000_000.0
            || height > 1_000_000.0
        {
            return Err(processing_error(
                task,
                "PDF page has invalid render dimensions",
            ));
        }
        let edge_scale = (MAX_RENDER_EDGE / width.max(height)).min(1.0);
        let pixel_scale = (MAX_RENDER_PIXELS / (width * height)).sqrt().min(1.0);
        let scale = edge_scale.min(pixel_scale);
        let pixmap = hayro::render(
            page,
            &cache,
            &interpreter_settings,
            &render_settings,
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                ..PixmapSettings::default()
            },
        );
        let png = pixmap
            .into_png()
            .map_err(|error| processing_error(task, error))?;
        let file_name = format!("page-{:04}.png", index + 1);
        let path = output_path(workspace, context, &file_name);
        ensure_output_path(task, &path)?;
        fs::write(&path, png).map_err(|error| processing_error(task, error))?;
        files.push(processing_file(task, path, "image/png")?);
    }
    Ok(ProcessOutput { files })
}

pub(crate) fn render_pdf_to_images(
    input_path: &Path,
    workspace: &Path,
    context: &ProcessingContext,
) -> Result<ProcessOutput, AppError> {
    render_pdf(PdfTask::ToImages, input_path, workspace, context).map_err(|error| match error {
        AppError::Processing { detail, .. } => AppError::Processing {
            task_type: context.task_id.clone(),
            detail,
        },
        AppError::InvalidParameters { parameter, detail } => AppError::InvalidParameters {
            parameter,
            detail: detail.replacen("pdf.to_images:", &format!("{}:", context.task_id), 1),
        },
        other => other,
    })
}

pub(crate) fn compute_split_page_groups(
    page_count: usize,
    parameters: &Value,
) -> Result<(String, Vec<Vec<u32>>), AppError> {
    let task = PdfTask::Split;
    let mode = optional_text(task, parameters, "mode", "every_page")?;
    let groups: Vec<Vec<u32>> = match mode.as_str() {
        "every_page" => (1..=page_count as u32).map(|p| vec![p]).collect(),
        "ranges" => {
            let pages = required_page_list(task, parameters, "pages")?;
            validate_page_list(task, &pages, page_count, false)?;
            pages.into_iter().map(|p| vec![p]).collect()
        }
        "fixed_count" => {
            let per_file = optional_integer(task, parameters, "pages_per_output", 1)?;
            if per_file < 1 || per_file > page_count as i64 {
                return Err(invalid_parameter(
                    task,
                    "pages_per_output",
                    &format!("must be between 1 and {page_count}"),
                ));
            }
            let all_pages: Vec<u32> = (1..=page_count as u32).collect();
            all_pages
                .chunks(per_file as usize)
                .map(|chunk| chunk.to_vec())
                .collect()
        }
        other => {
            return Err(invalid_parameter(
                task,
                "mode",
                &format!("unsupported split mode '{other}'"),
            ));
        }
    };
    Ok((mode, groups))
}

pub(crate) fn inspect_pdf_pages(input_path: &Path) -> Result<Vec<(usize, f32, f32)>, AppError> {
    let bytes = fs::read(input_path).map_err(|error| processing_error(PdfTask::ToImages, error))?;
    let pdf = Pdf::new(Arc::new(bytes))
        .map_err(|error| processing_error(PdfTask::ToImages, format!("{error:?}")))?;
    let pages = pdf.pages();
    if pages.is_empty() || pages.len() > MAX_PDF_PAGES {
        return Err(invalid_parameter(
            PdfTask::ToImages,
            "file",
            &format!("PDF must contain between 1 and {MAX_PDF_PAGES} pages"),
        ));
    }
    Ok(pages
        .iter()
        .enumerate()
        .map(|(index, page)| {
            let (width, height) = page.render_dimensions();
            (index + 1, width, height)
        })
        .collect())
}

pub(crate) fn render_pdf_page_png(
    input_path: &Path,
    page_number: usize,
    max_width: u32,
) -> Result<Vec<u8>, AppError> {
    if page_number == 0 {
        return Err(invalid_parameter(
            PdfTask::ToImages,
            "page",
            "page number must be >= 1",
        ));
    }
    let bytes = fs::read(input_path).map_err(|error| processing_error(PdfTask::ToImages, error))?;
    let pdf = Pdf::new(Arc::new(bytes))
        .map_err(|error| processing_error(PdfTask::ToImages, format!("{error:?}")))?;
    let pages = pdf.pages();
    let page = pages.get(page_number - 1).ok_or_else(|| {
        invalid_parameter(
            PdfTask::ToImages,
            "page",
            &format!("page {page_number} out of range (1..={})", pages.len()),
        )
    })?;
    let (width, height) = page.render_dimensions();
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(processing_error(
            PdfTask::ToImages,
            "PDF page has invalid render dimensions",
        ));
    }
    let target_w = (max_width.clamp(120, 1600)) as f32;
    let width_scale = (target_w / width).min(2.0);
    let edge_scale = (MAX_RENDER_EDGE / width.max(height)).min(1.0);
    let scale = width_scale.min(edge_scale).max(0.1);
    let cache = RenderCache::new();
    let interpreter_settings = InterpreterSettings::default();
    let render_settings = RenderSettings::default();
    let pixmap = hayro::render(
        page,
        &cache,
        &interpreter_settings,
        &render_settings,
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            ..PixmapSettings::default()
        },
    );
    pixmap
        .into_png()
        .map_err(|error| processing_error(PdfTask::ToImages, error))
}

fn extract_images(
    task: PdfTask,
    input_path: &Path,
    workspace: &Path,
    context: &ProcessingContext,
) -> Result<ProcessOutput, AppError> {
    let document = load_pdf(task, input_path)?;
    let mut files = Vec::new();

    for (page_number, page_id) in document.get_pages() {
        let images = document
            .get_page_images(page_id)
            .map_err(|error| processing_error(task, error))?;
        for image in images {
            let (extension, content) = extract_image_content(task, &document, &image)?;
            let file_name = format!("image-{page_number:04}-{:04}.{extension}", files.len() + 1);
            let path = output_path(workspace, context, &file_name);
            ensure_output_path(task, &path)?;
            fs::write(&path, content).map_err(|error| processing_error(task, error))?;
            let content_type = match extension {
                "jpg" => "image/jpeg",
                _ => "image/png",
            };
            files.push(processing_file(task, path, content_type)?);
        }
    }
    if files.is_empty() {
        return Err(processing_error(
            task,
            "PDF contains no supported embedded images",
        ));
    }
    Ok(ProcessOutput { files })
}

fn extract_image_content(
    task: PdfTask,
    document: &Document,
    image: &lopdf::xobject::PdfImage<'_>,
) -> Result<(&'static str, Vec<u8>), AppError> {
    let filters = image.filters.as_deref().unwrap_or_default();
    if filters.len() == 1 && filters[0] == "DCTDecode" {
        return Ok(("jpg", image.content.to_vec()));
    }
    if !filters.is_empty() && (filters.len() != 1 || filters[0] != "FlateDecode") {
        return Err(processing_error(
            task,
            "embedded image uses an unsupported PDF filter",
        ));
    }

    if image.bits_per_component != Some(8) {
        return Err(processing_error(
            task,
            "only 8-bit FlateDecode images are supported",
        ));
    }
    if image
        .origin_dict
        .get(b"DecodeParms")
        .ok()
        .and_then(|object| object.as_dict().ok())
        .and_then(|dictionary| dictionary.get(b"Predictor").ok())
        .and_then(|object| object.as_i64().ok())
        .unwrap_or(1)
        != 1
    {
        return Err(processing_error(
            task,
            "embedded image uses an unsupported predictor",
        ));
    }

    let stream = document
        .get_object(image.id)
        .and_then(Object::as_stream)
        .map_err(|error| processing_error(task, error))?;
    let decoded = stream
        .decompressed_content_with_limit(MAX_DECOMPRESSED_STREAM_BYTES)
        .map_err(|error| processing_error(task, error))?;
    let width = u32::try_from(image.width).map_err(|error| processing_error(task, error))?;
    let height = u32::try_from(image.height).map_err(|error| processing_error(task, error))?;
    validate_image_dimensions(task, width, height)?;
    let color_space = image.color_space.as_deref().unwrap_or_default();
    let dynamic = match color_space {
        "DeviceGray" => {
            let buffer = image::GrayImage::from_raw(width, height, decoded)
                .ok_or_else(|| processing_error(task, "invalid grayscale image data"))?;
            DynamicImage::ImageLuma8(buffer)
        }
        "DeviceRGB" => {
            let buffer = image::RgbImage::from_raw(width, height, decoded)
                .ok_or_else(|| processing_error(task, "invalid RGB image data"))?;
            DynamicImage::ImageRgb8(buffer)
        }
        _ => {
            return Err(processing_error(
                task,
                "embedded image uses an unsupported color space",
            ));
        }
    };
    let mut png = Cursor::new(Vec::new());
    dynamic
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|error| processing_error(task, error))?;
    Ok(("png", png.into_inner()))
}

fn protect_document(
    task: PdfTask,
    document: &mut Document,
    password: &str,
) -> Result<(), AppError> {
    if password.len() < 8 || password.len() > 127 || password.chars().any(char::is_control) {
        return Err(invalid_parameter(
            task,
            "password",
            "must be 8-127 bytes and contain no control characters",
        ));
    }

    let mut rng = rand::rng();
    let mut file_encryption_key = [0_u8; 32];
    let mut owner_key = [0_u8; 32];
    rng.fill(&mut file_encryption_key);
    rng.fill(&mut owner_key);
    let owner_password = owner_key
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let crypt_filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
    let crypt_filters = BTreeMap::from([(b"StdCF".to_vec(), crypt_filter)]);
    let version = EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters,
        file_encryption_key: &file_encryption_key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: &owner_password,
        user_password: password,
        permissions: Permissions::all(),
    };
    let state =
        EncryptionState::try_from(version).map_err(|error| processing_error(task, error))?;
    document
        .encrypt(&state)
        .map_err(|error| processing_error(task, error))?;
    Ok(())
}

fn output_path(workspace: &Path, context: &ProcessingContext, file_name: &str) -> PathBuf {
    let safe_task_id = context
        .task_id
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || *character == '-')
        .take(64)
        .collect::<String>();
    workspace.join(format!("{safe_task_id}-{file_name}"))
}

fn save_pdf(
    task: PdfTask,
    workspace: &Path,
    context: &ProcessingContext,
    file_name: &str,
    document: Document,
) -> Result<ProcessOutput, AppError> {
    let path = output_path(workspace, context, file_name);
    save_document(task, &path, document)?;
    Ok(ProcessOutput {
        files: vec![processing_file(task, path, "application/pdf")?],
    })
}

fn save_document(task: PdfTask, path: &Path, mut document: Document) -> Result<(), AppError> {
    ensure_output_path(task, path)?;
    document
        .save(path)
        .map(|_| ())
        .map_err(|error| processing_error(task, error))
}

fn ensure_output_path(task: PdfTask, path: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(processing_error(task, "output path already exists")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(processing_error(task, error)),
    }
}

fn processing_file(
    task: PdfTask,
    path: PathBuf,
    content_type: &str,
) -> Result<ProcessingFile, AppError> {
    let metadata = fs::metadata(&path).map_err(|error| processing_error(task, error))?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| processing_error(task, "output filename is not valid UTF-8"))?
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

fn required_page_list(task: PdfTask, parameters: &Value, name: &str) -> Result<Vec<u32>, AppError> {
    let values = parameters
        .get(name)
        .and_then(Value::as_array)
        .ok_or_else(|| invalid_parameter(task, name, "must be an array of page numbers"))?;
    values
        .iter()
        .map(|value| {
            value
                .as_u64()
                .and_then(|number| u32::try_from(number).ok())
                .ok_or_else(|| {
                    invalid_parameter(task, name, "page numbers must be positive integers")
                })
        })
        .collect()
}

fn optional_page_list(
    task: PdfTask,
    parameters: &Value,
    name: &str,
    page_count: usize,
) -> Result<Vec<u32>, AppError> {
    if parameters.get(name).is_none() {
        return Ok((1..=page_count as u32).collect());
    }
    let pages = required_page_list(task, parameters, name)?;
    validate_page_list(task, &pages, page_count, false)?;
    Ok(pages)
}

fn required_integer(task: PdfTask, parameters: &Value, name: &str) -> Result<i64, AppError> {
    parameters
        .get(name)
        .and_then(Value::as_i64)
        .ok_or_else(|| invalid_parameter(task, name, "must be an integer"))
}

fn optional_integer(
    task: PdfTask,
    parameters: &Value,
    name: &str,
    default: i64,
) -> Result<i64, AppError> {
    match parameters.get(name) {
        Some(_) => required_integer(task, parameters, name),
        None => Ok(default),
    }
}

fn required_text(task: PdfTask, parameters: &Value, name: &str) -> Result<String, AppError> {
    parameters
        .get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| invalid_parameter(task, name, "must be a non-empty string"))
}

fn optional_text(
    task: PdfTask,
    parameters: &Value,
    name: &str,
    default: &str,
) -> Result<String, AppError> {
    match parameters.get(name) {
        Some(value) => value
            .as_str()
            .map(ToOwned::to_owned)
            .ok_or_else(|| invalid_parameter(task, name, "must be a string")),
        None => Ok(default.to_owned()),
    }
}

fn optional_bool(
    task: PdfTask,
    parameters: &Value,
    name: &str,
    default: bool,
) -> Result<bool, AppError> {
    match parameters.get(name) {
        Some(value) => value
            .as_bool()
            .ok_or_else(|| invalid_parameter(task, name, "must be a boolean")),
        None => Ok(default),
    }
}

fn validate_overlay_text(task: PdfTask, text: &str) -> Result<(), AppError> {
    if text.len() > 200 || !text.is_ascii() || text.chars().any(char::is_control) {
        return Err(invalid_parameter(
            task,
            "text",
            "must be at most 200 printable ASCII characters",
        ));
    }
    Ok(())
}

fn validate_image_dimensions(task: PdfTask, width: u32, height: u32) -> Result<(), AppError> {
    let pixels = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or_else(|| invalid_parameter(task, "image", "pixel dimensions overflow"))?;
    if width == 0 || height == 0 || width > 20_000 || height > 20_000 || pixels > 100_000_000 {
        return Err(invalid_parameter(
            task,
            "image",
            "dimensions exceed the supported image limit",
        ));
    }
    Ok(())
}

fn invalid_parameter(task: PdfTask, parameter: &str, detail: &str) -> AppError {
    AppError::InvalidParameters {
        parameter: parameter.to_owned(),
        detail: format!("{}: {detail}", task.id()),
    }
}

fn processing_error(task: PdfTask, error: impl std::fmt::Display) -> AppError {
    AppError::Processing {
        task_type: task.id().to_owned(),
        detail: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::Cursor,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    use image::{DynamicImage, ImageFormat};
    use lopdf::{
        content::{Content, Operation},
        dictionary, Dictionary, Document, LoadOptions, Object, Stream,
    };
    use serde_json::json;

    use super::{execute_task, page_box, task_ids, PdfTask, MAX_PAGE_CONTENT_BYTES};
    use crate::{
        error::AppError,
        processing::{FileMetadata, ProcessInput, ProcessingContext, ProcessingFile},
        registry::TaskRegistry,
    };

    struct TestWorkspace(PathBuf);

    impl TestWorkspace {
        fn new() -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "filework-pdf-test-{}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("test workspace should be created");
            Self(path)
        }

        fn pdf(&self, name: &str, page_count: usize) -> ProcessingFile {
            let path = self.0.join(name);
            create_pdf(&path, page_count, false);
            processing_file(&path)
        }

        fn context(&self, task_id: &str) -> ProcessingContext {
            ProcessingContext {
                task_id: task_id.to_owned(),
                correlation_id: "test-correlation".to_owned(),
                workspace_dir: self.0.clone(),
            }
        }
    }

    impl Drop for TestWorkspace {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn create_pdf(path: &Path, page_count: usize, with_metadata: bool) {
        let mut document = Document::with_version("1.5");
        let pages_root = document.new_object_id();
        let font_id = document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Courier",
        });
        let resources_id = document.add_object(dictionary! {
            "Font" => dictionary! { "F1" => font_id }
        });
        let mut page_ids = Vec::new();

        for index in 0..page_count {
            let content = Content {
                operations: vec![
                    Operation::new("BT", vec![]),
                    Operation::new("Tf", vec!["F1".into(), 12.into()]),
                    Operation::new("Td", vec![30.into(), 40.into()]),
                    Operation::new("Tj", vec![Object::string_literal(format!("PAGE{index}"))]),
                    Operation::new("ET", vec![]),
                ],
            };
            let content_id = document.add_object(Stream::new(
                Dictionary::new(),
                content.encode().expect("fixture content should encode"),
            ));
            let width = 600 - (index as i64 * 100);
            let page_id = document.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_root,
                "Contents" => content_id,
                "Resources" => resources_id,
                "MediaBox" => vec![0.into(), 0.into(), width.into(), 792.into()],
            });
            page_ids.push(page_id);
        }

        document.objects.insert(
            pages_root,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => page_ids.iter().copied().map(Object::Reference).collect::<Vec<_>>(),
                "Count" => page_ids.len() as i64,
            }),
        );
        let catalog_id = if with_metadata {
            let metadata_id = document.add_object(Stream::new(
                dictionary! {
                    "Type" => "Metadata",
                    "Subtype" => "XML",
                },
                b"<x:xmpmeta>private</x:xmpmeta>".to_vec(),
            ));
            document.add_object(dictionary! {
                "Type" => "Catalog",
                "Pages" => pages_root,
                "Metadata" => metadata_id,
            })
        } else {
            document.add_object(dictionary! {
                "Type" => "Catalog",
                "Pages" => pages_root,
            })
        };
        document.trailer.set("Root", Object::Reference(catalog_id));
        if with_metadata {
            let info_id = document.add_object(dictionary! {
                "Title" => Object::string_literal("private title")
            });
            document.trailer.set("Info", Object::Reference(info_id));
        }
        document.save(path).expect("fixture PDF should be written");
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
                content_type: Some("application/pdf".to_owned()),
                size_bytes: metadata.len(),
            },
        }
    }

    fn input(files: Vec<ProcessingFile>, parameters: serde_json::Value) -> ProcessInput {
        ProcessInput { files, parameters }
    }

    fn run(
        task: PdfTask,
        workspace: &TestWorkspace,
        input: ProcessInput,
    ) -> Result<super::ProcessOutput, AppError> {
        execute_task(
            task,
            crate::config::DEFAULT_MAX_FILE_SIZE_BYTES,
            &workspace.context(task.id()),
            input,
        )
    }

    fn output_document(output: &super::ProcessOutput, index: usize) -> Document {
        Document::load(&output.files[index].path).expect("output should be a valid PDF")
    }

    #[test]
    fn registers_exactly_the_fifteen_pdf_tasks() {
        let mut registry = TaskRegistry::new();
        super::register_processors(&mut registry, crate::config::DEFAULT_MAX_FILE_SIZE_BYTES)
            .expect("PDF tasks should register");

        assert_eq!(registry.len(), 15);
        assert_eq!(task_ids().len(), 15);
        assert_eq!(
            registry.get("pdf.protect").unwrap().task_type(),
            "pdf.protect"
        );
    }

    #[test]
    fn compresses_a_valid_pdf() {
        let workspace = TestWorkspace::new();
        let file = workspace.pdf("source.pdf", 2);

        let output = run(PdfTask::Compress, &workspace, input(vec![file], json!({})))
            .expect("compression should succeed");

        assert_eq!(output_document(&output, 0).get_pages().len(), 2);
    }

    #[test]
    fn merges_multiple_pdfs() {
        let workspace = TestWorkspace::new();
        let first = workspace.pdf("first.pdf", 2);
        let second = workspace.pdf("second.pdf", 1);

        let output = run(
            PdfTask::Merge,
            &workspace,
            input(vec![first, second], json!({})),
        )
        .expect("merge should succeed");

        assert_eq!(output_document(&output, 0).get_pages().len(), 3);
    }

    #[test]
    fn splits_each_pdf_page_into_a_separate_document() {
        let workspace = TestWorkspace::new();
        let file = workspace.pdf("source.pdf", 2);

        let output = run(PdfTask::Split, &workspace, input(vec![file], json!({})))
            .expect("split should succeed");

        assert_eq!(output.files.len(), 2);
        assert!(output.files.iter().all(|file| {
            Document::load(&file.path)
                .expect("split output should be a PDF")
                .get_pages()
                .len()
                == 1
        }));
    }

    #[test]
    fn extracts_selected_pages() {
        let workspace = TestWorkspace::new();
        let file = workspace.pdf("source.pdf", 2);

        let output = run(
            PdfTask::ExtractPages,
            &workspace,
            input(vec![file], json!({"pages": [2]})),
        )
        .expect("page extraction should succeed");

        assert_eq!(output_document(&output, 0).get_pages().len(), 1);
    }

    #[test]
    fn deletes_selected_pages_and_prunes_their_content() {
        let workspace = TestWorkspace::new();
        let file = workspace.pdf("source.pdf", 2);

        let output = run(
            PdfTask::DeletePages,
            &workspace,
            input(vec![file], json!({"pages": [1]})),
        )
        .expect("page deletion should succeed");
        let document = output_document(&output, 0);

        assert_eq!(document.get_pages().len(), 1);
        let page_id = *document.get_pages().get(&1).expect("remaining page exists");
        let content = document
            .get_page_content_with_limit(page_id, MAX_PAGE_CONTENT_BYTES)
            .expect("remaining page content should be readable");
        assert!(content.windows(5).any(|window| window == b"PAGE1"));
        assert!(!content.windows(5).any(|window| window == b"PAGE0"));
    }

    #[test]
    fn rotates_selected_pages() {
        let workspace = TestWorkspace::new();
        let file = workspace.pdf("source.pdf", 1);

        let output = run(
            PdfTask::RotatePages,
            &workspace,
            input(vec![file], json!({"degrees": 90})),
        )
        .expect("page rotation should succeed");
        let document = output_document(&output, 0);
        let page_id = *document.get_pages().get(&1).expect("first page exists");

        assert_eq!(
            document
                .get_dictionary(page_id)
                .unwrap()
                .get(b"Rotate")
                .unwrap()
                .as_i64()
                .unwrap(),
            90
        );
    }

    #[test]
    fn reorders_pages() {
        let workspace = TestWorkspace::new();
        let file = workspace.pdf("source.pdf", 2);

        let output = run(
            PdfTask::ReorderPages,
            &workspace,
            input(vec![file], json!({"order": [2, 1]})),
        )
        .expect("page reordering should succeed");
        let document = output_document(&output, 0);
        let first_page_id = *document.get_pages().get(&1).expect("first page exists");

        assert_eq!(
            page_box(PdfTask::ReorderPages, &document, first_page_id, b"MediaBox")
                .unwrap()
                .2,
            500.0
        );
    }

    #[test]
    fn adds_page_numbers() {
        let workspace = TestWorkspace::new();
        let file = workspace.pdf("source.pdf", 2);

        let output = run(
            PdfTask::AddPageNumbers,
            &workspace,
            input(vec![file], json!({"start": 10})),
        )
        .expect("page numbering should succeed");
        let document = output_document(&output, 0);
        let page_id = *document.get_pages().get(&1).expect("first page exists");
        let content = document
            .get_page_content_with_limit(page_id, MAX_PAGE_CONTENT_BYTES)
            .expect("page content should be readable");

        assert!(content.windows(4).any(|window| window == b"(10)"));
    }

    #[test]
    fn adds_a_diagonal_watermark() {
        let workspace = TestWorkspace::new();
        let file = workspace.pdf("source.pdf", 1);

        let output = run(
            PdfTask::AddWatermark,
            &workspace,
            input(vec![file], json!({"text": "DRAFT"})),
        )
        .expect("watermarking should succeed");
        let document = output_document(&output, 0);
        let page_id = *document.get_pages().get(&1).expect("first page exists");
        let content = document
            .get_page_content_with_limit(page_id, MAX_PAGE_CONTENT_BYTES)
            .expect("page content should be readable");

        assert!(content.windows(7).any(|window| window == b"(DRAFT)"));
    }

    #[test]
    fn removes_document_information_and_xmp_metadata() {
        let workspace = TestWorkspace::new();
        let path = workspace.0.join("source.pdf");
        create_pdf(&path, 1, true);

        let output = run(
            PdfTask::RemoveMetadata,
            &workspace,
            input(vec![processing_file(&path)], json!({})),
        )
        .expect("metadata removal should succeed");
        let document = output_document(&output, 0);
        let catalog_id = document
            .trailer
            .get(b"Root")
            .unwrap()
            .as_reference()
            .unwrap();

        assert!(document.trailer.get(b"Info").is_err());
        assert!(document
            .get_dictionary(catalog_id)
            .unwrap()
            .get(b"Metadata")
            .is_err());
    }

    #[test]
    fn renders_pdf_pages_as_png_images() {
        let workspace = TestWorkspace::new();
        let file = workspace.pdf("source.pdf", 2);

        let output = run(PdfTask::ToImages, &workspace, input(vec![file], json!({})))
            .expect("PDF rendering should succeed");

        assert_eq!(output.files.len(), 2);
        for file in output.files {
            let bytes = fs::read(file.path).expect("rendered image should exist");
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        }
    }

    #[test]
    fn converts_images_to_a_pdf() {
        let workspace = TestWorkspace::new();
        let image_path = workspace.0.join("image.png");
        let mut png = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(image::RgbImage::from_pixel(2, 2, image::Rgb([20, 40, 60])))
            .write_to(&mut png, ImageFormat::Png)
            .expect("PNG fixture should encode");
        fs::write(&image_path, png.into_inner()).expect("PNG fixture should be written");

        let output = run(
            PdfTask::ImagesToPdf,
            &workspace,
            input(vec![processing_file(&image_path)], json!({})),
        )
        .expect("image conversion should succeed");

        assert_eq!(output_document(&output, 0).get_pages().len(), 1);
    }

    #[test]
    fn extracts_supported_embedded_images() {
        let workspace = TestWorkspace::new();
        let source = workspace.pdf("source.pdf", 1);
        let image_bytes = {
            let mut png = Cursor::new(Vec::new());
            DynamicImage::ImageRgb8(image::RgbImage::from_pixel(2, 2, image::Rgb([70, 80, 90])))
                .write_to(&mut png, ImageFormat::Png)
                .expect("PNG fixture should encode");
            png.into_inner()
        };
        let mut document = Document::load(&source.path).expect("fixture PDF should load");
        let page_id = *document.get_pages().get(&1).expect("first page exists");
        let image_stream =
            lopdf::xobject::image_from(image_bytes).expect("image XObject should be created");
        document
            .insert_image(page_id, image_stream, (10.0, 10.0), (20.0, 20.0))
            .expect("image should be embedded");
        document
            .save(&source.path)
            .expect("image fixture should be saved");

        let output = run(
            PdfTask::ExtractImages,
            &workspace,
            input(vec![processing_file(&source.path)], json!({})),
        )
        .expect("image extraction should succeed");

        assert_eq!(output.files.len(), 1);
        assert!(fs::read(&output.files[0].path)
            .expect("extracted image should exist")
            .starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn converts_pages_to_a4_and_scales_page_content() {
        let workspace = TestWorkspace::new();
        let file = workspace.pdf("source.pdf", 1);

        let output = run(
            PdfTask::PageSizeConversion,
            &workspace,
            input(vec![file], json!({"size": "A4"})),
        )
        .expect("page size conversion should succeed");
        let document = output_document(&output, 0);
        let page_id = *document.get_pages().get(&1).expect("first page exists");
        let (_, _, width, height) =
            page_box(PdfTask::PageSizeConversion, &document, page_id, b"MediaBox").unwrap();

        assert!((width - 595.28).abs() < 0.1);
        assert!((height - 841.89).abs() < 0.1);
    }

    #[test]
    fn protects_a_pdf_with_a_user_password() {
        let workspace = TestWorkspace::new();
        let file = workspace.pdf("source.pdf", 1);

        let output = run(
            PdfTask::Protect,
            &workspace,
            input(vec![file], json!({"password": "secure-pass"})),
        )
        .expect("PDF protection should succeed");
        let protected = Document::load_with_options(
            &output.files[0].path,
            LoadOptions::with_password("secure-pass"),
        )
        .expect("protected PDF should load with its password");

        assert!(protected.was_encrypted());
    }

    #[test]
    fn rejects_missing_page_selection_parameters() {
        let workspace = TestWorkspace::new();
        let file = workspace.pdf("source.pdf", 1);

        let error = run(
            PdfTask::ExtractPages,
            &workspace,
            input(vec![file], json!({})),
        )
        .expect_err("missing page list should fail");

        assert!(matches!(error, AppError::InvalidParameters { .. }));
    }

    #[test]
    fn rejects_inputs_outside_the_processing_workspace() {
        let workspace = TestWorkspace::new();
        let external_workspace = TestWorkspace::new();
        let external = external_workspace.pdf("outside.pdf", 1);
        let error = run(
            PdfTask::Compress,
            &workspace,
            input(vec![external], json!({})),
        )
        .expect_err("external file should be rejected");

        assert!(matches!(error, AppError::InvalidFileName { .. }));
    }

    #[test]
    fn enforces_the_configured_file_size_limit() {
        let workspace = TestWorkspace::new();
        let file = workspace.pdf("source.pdf", 1);
        let error = execute_task(
            PdfTask::Compress,
            1,
            &workspace.context(PdfTask::Compress.id()),
            input(vec![file], json!({})),
        )
        .expect_err("oversized input should be rejected");

        assert!(matches!(error, AppError::FileTooLarge { max_bytes: 1, .. }));
    }
}
