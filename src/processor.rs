use std::{future::Future, pin::Pin};

use serde::Serialize;
use serde_json::{json, Value};

use crate::{
    error::AppError,
    processing::{ProcessInput, ProcessOutput, ProcessingContext},
};

pub type ProcessorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ProcessOutput, AppError>> + Send + 'a>>;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InputFileSpec {
    pub min_files: usize,
    pub max_files: usize,
    pub optional_files: usize,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ParameterSection {
    Basic,
    Selection,
    Formatting,
    Quality,
    Output,
    Advanced,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParameterOption {
    pub label: &'static str,
    pub value: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ParameterCondition {
    pub key: &'static str,
    pub equals: Value,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParameterValidation {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_length: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_length: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pattern: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PreviewCapabilities {
    pub inspectable: bool,
    pub selection_preview: bool,
    pub live_visual_preview: bool,
    pub transformation_preview: bool,
    pub approximate_preview: bool,
    pub output_preview: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_limitations: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ParameterFieldSpec {
    pub name: &'static str,
    pub label: &'static str,
    pub kind: &'static str,
    pub ui_type: &'static str,
    pub section: ParameterSection,
    pub required: bool,
    pub multiple: bool,
    pub description: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_value: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<i64>,
    pub preview_capable: bool,
    pub advanced: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validation: Option<ParameterValidation>,
    pub preview_impact: &'static str,
    pub order: u16,
    pub group: &'static str,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub allowed_values: &'static [&'static str],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<ParameterOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible_when: Option<ParameterCondition>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub visible_when_all: Vec<ParameterCondition>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub visible_when_any: Vec<ParameterCondition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_when: Option<ParameterCondition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProcessorMetadata {
    pub task_id: &'static str,
    pub display_name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub supported_input_formats: &'static [&'static str],
    pub input_files: InputFileSpec,
    pub parameters: Vec<ParameterFieldSpec>,
    pub default_configuration: Value,
    pub supported_output_formats: &'static [&'static str],
    pub output_description: &'static str,
    pub supports_multiple_inputs: bool,
    pub preview_capable: bool,
    pub workflow_compatible: bool,
}

pub fn param(
    name: &'static str,
    kind: &'static str,
    required: bool,
    description: &'static str,
    default_value: Option<Value>,
    allowed_values: &'static [&'static str],
) -> ParameterFieldSpec {
    let ui_type = infer_ui_type(name, kind, allowed_values);
    let section = infer_section(name);
    let multiple = kind.starts_with("array<") || kind == "integer[]";
    let options = allowed_values
        .iter()
        .map(|val| ParameterOption {
            label: option_label(val),
            value: val,
        })
        .collect();
    let (min, max) = infer_bounds(name, kind);
    let step = infer_step(name, kind);
    let visible_when = infer_visible_when(name, kind);
    let advanced = matches!(section, ParameterSection::Advanced);

    ParameterFieldSpec {
        name,
        label: field_label(name),
        kind,
        ui_type,
        section,
        required,
        multiple,
        description,
        default_value,
        min,
        max,
        step,
        preview_capable: !matches!(name, "password" | "base_name"),
        advanced,
        placeholder: infer_placeholder(name),
        validation: infer_validation(name),
        preview_impact: infer_preview_impact(name),
        order: 0,
        group: infer_group(name),
        allowed_values,
        options,
        visible_when,
        visible_when_all: Vec::new(),
        visible_when_any: Vec::new(),
        disabled_when: None,
        disabled_reason: None,
    }
}

fn field_label(name: &str) -> &'static str {
    match name {
        "pages" => "Page range",
        "order" => "Page order",
        "degrees" => "Rotation angle",
        "start" => "Starting page number",
        "text" => "Text",
        "size" => "Target page size",
        "password" => "Password",
        "quality" => "Image quality",
        "width" => "Width (px)",
        "height" => "Height (px)",
        "fit" => "Aspect ratio fit",
        "format" => "Output format",
        "output_format" => "Output format",
        "background" => "Background color",
        "x" => "Left X (px)",
        "y" => "Top Y (px)",
        "axis" | "direction" => "Flip axis",
        "color" => "Background color",
        "base_name" => "Filename prefix",
        "has_headers" => "First row is header",
        "sheet" => "Worksheet name",
        "column" => "Target column",
        "columns" => "Columns to combine",
        "separator" => "Separator",
        "delimiter" => "CSV delimiter",
        "from_delimiter" => "Input delimiter",
        "to_delimiter" => "Output delimiter",
        "page_ranges" => "Page ranges",
        "location" => "Section",
        "slide_ranges" => "Slide ranges",
        "renames" => "Entry renames",
        "lines_per_file" => "Lines per file",
        "mode" => "Split mode",
        "pages_per_output" => "Pages per output file",
        "separate_files" => "Save as separate PDFs",
        "apply_to" => "Apply to pages",
        "prefix" => "Prefix",
        "suffix" => "Suffix",
        "position" => "Position",
        "font_size" => "Font size (pt)",
        "exclude_first_page" => "Exclude first page",
        "preserve_aspect_ratio" => "Preserve aspect ratio",
        "strip_metadata" => "Strip metadata",
        "match_columns" => "Comparison columns",
        "matching_mode" => "Duplicate matching mode",
        "keep" => "Keep duplicate",
        "case_sensitive" => "Case-sensitive comparison",
        "trim_before_compare" => "Trim whitespace before comparing",
        "trim_whitespace" => "Trim leading & trailing spaces",
        "collapse_spaces" => "Collapse repeated spaces",
        "remove_blank_rows" => "Remove completely blank rows",
        "remove_blank_columns" => "Remove completely blank columns",
        "text_case" => "Text case normalization",
        "selected_entries" => "Selected archive entries",
        "trim_lines" => "Trim line whitespace",
        "remove_blank_lines" => "Remove blank lines",
        "line_endings" => "Line endings",
        _ => "Option",
    }
}

fn option_label(value: &str) -> &'static str {
    match value {
        "90" => "90° clockwise",
        "180" => "180°",
        "270" => "270° clockwise",
        "contain" => "Contain (preserve aspect ratio)",
        "cover" => "Cover (crop to fill)",
        "stretch" => "Stretch (exact dimensions)",
        "asc" => "Ascending (A → Z / 0 → 9)",
        "desc" => "Descending (Z → A / 9 → 0)",
        "," => "Comma (,)",
        ";" => "Semicolon (;)",
        "\\t" => "Tab (\\t)",
        "|" => "Pipe (|)",
        "header" => "Header",
        "footer" => "Footer",
        "a4" => "A4",
        "letter" => "US Letter",
        "legal" => "US Legal",
        "a3" => "A3",
        "a5" => "A5",
        "horizontal" => "Horizontal",
        "vertical" => "Vertical",
        "png" => "PNG",
        "jpg" => "JPG",
        "jpeg" => "JPEG",
        "webp" => "WebP",
        "pdf" => "PDF",
        "txt" => "Plain Text (.txt)",
        "html" => "HTML (.html)",
        "md" => "Markdown (.md)",
        "every_page" => "Every page (1 page per PDF)",
        "ranges" => "Custom page ranges",
        "fixed_count" => "Fixed pages per split",
        "all" => "All pages",
        "odd" => "Odd pages only",
        "even" => "Even pages only",
        "custom" => "Selected pages",
        "bottom_center" => "Bottom center",
        "bottom_left" => "Bottom left",
        "bottom_right" => "Bottom right",
        "top_center" => "Top center",
        "top_right" => "Top right",
        "first" => "Keep first occurrence",
        "last" => "Keep last occurrence",
        "none" => "Keep original case",
        "upper" => "UPPERCASE",
        "lower" => "lowercase",
        "title" => "Title Case",
        "preserve" => "Preserve original",
        "lf" => "Unix / macOS (LF)",
        "crlf" => "Windows (CRLF)",
        "all_columns" => "Match across all columns",
        "selected_columns" => "Match specific columns",
        _ => "Option",
    }
}

fn infer_ui_type(name: &str, kind: &str, allowed_values: &[&str]) -> &'static str {
    if !allowed_values.is_empty() {
        return if allowed_values.len() <= 3
            && !matches!(
                name,
                "format" | "output_format" | "delimiter" | "from_delimiter" | "to_delimiter"
            ) {
            "radio"
        } else {
            "select"
        };
    }
    match name {
        "quality" => "slider",
        "color" | "background" => "color",
        "pages" | "page_ranges" | "slide_ranges" => "page_range",
        "column" | "columns" | "match_columns" => "column_selector",
        "renames" => "key_value",
        _ => match kind {
            "boolean" => "toggle",
            "integer" => "number",
            _ => "text",
        },
    }
}

fn infer_section(name: &str) -> ParameterSection {
    match name {
        "format" | "output_format" | "to_delimiter" | "line_endings" | "separate_files"
        | "base_name" => ParameterSection::Output,
        "quality" => ParameterSection::Quality,
        "pages" | "order" | "page_ranges" | "slide_ranges" | "selected_entries" | "apply_to"
        | "matching_mode" | "match_columns" | "sheet" | "column" | "columns"
        | "exclude_first_page" => ParameterSection::Selection,
        "fit"
        | "background"
        | "color"
        | "prefix"
        | "suffix"
        | "position"
        | "font_size"
        | "case_sensitive"
        | "trim_before_compare"
        | "trim_whitespace"
        | "collapse_spaces"
        | "trim_lines"
        | "remove_blank_lines"
        | "text_case"
        | "location"
        | "separator" => ParameterSection::Formatting,
        "has_headers" => ParameterSection::Advanced,
        _ => ParameterSection::Basic,
    }
}

fn infer_bounds(name: &str, kind: &str) -> (Option<i64>, Option<i64>) {
    if kind != "integer" {
        return (None, None);
    }
    match name {
        "quality" => (Some(1), Some(100)),
        "width" | "height" => (Some(1), Some(10_000)),
        "x" | "y" => (Some(0), Some(10_000)),
        "start" => (Some(1), Some(100_000)),
        "lines_per_file" => (Some(1), Some(1_000_000)),
        "pages_per_output" => (Some(1), Some(500)),
        "font_size" => (Some(8), Some(96)),
        _ => (None, None),
    }
}

fn infer_step(_name: &str, kind: &str) -> Option<i64> {
    if kind == "integer" {
        Some(1)
    } else {
        None
    }
}

fn infer_visible_when(name: &str, _kind: &str) -> Option<ParameterCondition> {
    match name {
        "background" => Some(ParameterCondition {
            key: "format",
            equals: serde_json::json!("jpg"),
        }),
        "pages_per_output" => Some(ParameterCondition {
            key: "mode",
            equals: serde_json::json!("fixed_count"),
        }),
        "match_columns" => Some(ParameterCondition {
            key: "matching_mode",
            equals: serde_json::json!("selected_columns"),
        }),
        _ => None,
    }
}

fn infer_placeholder(name: &str) -> Option<&'static str> {
    match name {
        "pages" | "order" => Some("e.g. 1, 3, 5"),
        "page_ranges" | "slide_ranges" => Some("e.g. 1-3, 5"),
        "text" => Some("Enter text…"),
        "password" => Some("Minimum 8 characters"),
        "separator" => Some("e.g. , or space"),
        "sheet" => Some("e.g. Sheet1"),
        "base_name" => Some("e.g. image"),
        _ => None,
    }
}

fn infer_validation(name: &str) -> Option<ParameterValidation> {
    match name {
        "password" => Some(ParameterValidation {
            min_length: Some(8),
            max_length: Some(127),
            pattern: None,
            hint: Some("8 to 127 characters"),
        }),
        "color" | "background" => Some(ParameterValidation {
            min_length: Some(7),
            max_length: Some(7),
            pattern: Some("^#[0-9A-Fa-f]{6}$"),
            hint: Some("6-digit hex color (#RRGGBB)"),
        }),
        _ => None,
    }
}

fn infer_preview_impact(name: &str) -> &'static str {
    match name {
        "pages" | "order" | "page_ranges" | "slide_ranges" | "selected_entries" | "sheet"
        | "column" | "columns" | "match_columns" | "matching_mode" | "apply_to" => "selection",
        "format" | "output_format" | "to_delimiter" | "line_endings" | "separate_files"
        | "base_name" => "output",
        "password" => "none",
        _ => "transform",
    }
}

fn infer_group(name: &str) -> &'static str {
    match name {
        "pages" | "order" | "page_ranges" | "slide_ranges" | "selected_entries" | "apply_to"
        | "mode" | "pages_per_output" => "Selection",
        "sheet" | "column" | "columns" | "match_columns" | "matching_mode" | "has_headers"
        | "delimiter" | "from_delimiter" => "Data & Columns",
        "format" | "output_format" | "to_delimiter" | "line_endings" | "separate_files"
        | "base_name" => "Output",
        "prefix" | "suffix" | "position" | "font_size" | "exclude_first_page" | "background"
        | "quality" => "Styling & Quality",
        _ => "General",
    }
}

impl ParameterFieldSpec {
    pub fn with_visible_when(mut self, key: &'static str, equals: Value) -> Self {
        self.visible_when = Some(ParameterCondition { key, equals });
        self
    }

    pub fn with_disabled_when(mut self, key: &'static str, equals: Value) -> Self {
        self.disabled_when = Some(ParameterCondition { key, equals });
        self
    }

    pub fn with_disabled_reason(mut self, reason: &'static str) -> Self {
        self.disabled_reason = Some(reason);
        self
    }

    pub fn with_visible_when_all(mut self, conditions: Vec<ParameterCondition>) -> Self {
        self.visible_when_all = conditions;
        self
    }

    pub fn with_visible_when_any(mut self, conditions: Vec<ParameterCondition>) -> Self {
        self.visible_when_any = conditions;
        self
    }

    pub fn with_section(mut self, section: ParameterSection) -> Self {
        self.section = section;
        self.advanced = matches!(section, ParameterSection::Advanced);
        self
    }

    pub fn with_order(mut self, order: u16) -> Self {
        self.order = order;
        self
    }
}

impl ProcessorMetadata {
    pub fn preview_capabilities(&self) -> PreviewCapabilities {
        let id = self.task_id;
        if !self.workflow_compatible {
            return PreviewCapabilities {
                inspectable: true,
                selection_preview: false,
                live_visual_preview: false,
                transformation_preview: false,
                approximate_preview: false,
                output_preview: false,
                preview_limitations: Some(
                    "Requires LibreOffice (soffice) on the server; runtime conversion preview is unavailable.",
                ),
            };
        }
        if id.starts_with("image.") {
            let is_bulk = id == "image.bulk_rename";
            return PreviewCapabilities {
                inspectable: true,
                selection_preview: id == "image.crop",
                live_visual_preview: !is_bulk,
                transformation_preview: !is_bulk,
                approximate_preview: id == "image.compress",
                output_preview: !is_bulk,
                preview_limitations: if is_bulk {
                    Some("Batch file renaming applies to output filenames; image pixels are unchanged.")
                } else {
                    None
                },
            };
        }
        if id.starts_with("pdf.") {
            let has_render = matches!(
                id,
                "pdf.rotate_pages"
                    | "pdf.add_page_numbers"
                    | "pdf.add_watermark"
                    | "pdf.page_size_conversion"
            );
            let has_selection = matches!(
                id,
                "pdf.split"
                    | "pdf.extract_pages"
                    | "pdf.delete_pages"
                    | "pdf.rotate_pages"
                    | "pdf.reorder_pages"
                    | "pdf.add_watermark"
            );
            let is_approx = id == "pdf.compress";
            return PreviewCapabilities {
                inspectable: id != "pdf.images_to_pdf",
                selection_preview: has_selection,
                live_visual_preview: id != "pdf.images_to_pdf",
                transformation_preview: has_render || has_selection,
                approximate_preview: is_approx,
                output_preview: has_render || has_selection,
                preview_limitations: if is_approx {
                    Some("PDF compression ratio depends on embedded streams; exact output size is known after processing.")
                } else if id == "pdf.protect" {
                    Some("Password encryption does not alter visual page layout.")
                } else {
                    None
                },
            };
        }
        if id.starts_with("spreadsheet.") || id.starts_with("csv.") {
            let multi_file = matches!(id, "spreadsheet.merge_sheets" | "spreadsheet.split_sheets");
            return PreviewCapabilities {
                inspectable: true,
                selection_preview: true,
                live_visual_preview: true,
                transformation_preview: !multi_file,
                approximate_preview: false,
                output_preview: !multi_file,
                preview_limitations: if multi_file {
                    Some("Multi-sheet structural split/merge output is inspected after processing.")
                } else {
                    None
                },
            };
        }
        if id.starts_with("text.") {
            return PreviewCapabilities {
                inspectable: true,
                selection_preview: false,
                live_visual_preview: true,
                transformation_preview: id == "text.format_converter",
                approximate_preview: id != "text.format_converter",
                output_preview: id == "text.format_converter",
                preview_limitations: if id != "text.format_converter" {
                    Some("Preview shows line count and sample structure; full chunks are generated during processing.")
                } else {
                    None
                },
            };
        }
        if id.starts_with("archive.") {
            let can_preview_entries =
                matches!(id, "archive.zip_extractor" | "archive.file_renamer");
            return PreviewCapabilities {
                inspectable: id != "archive.zip_creator",
                selection_preview: can_preview_entries,
                live_visual_preview: id != "archive.zip_creator",
                transformation_preview: can_preview_entries,
                approximate_preview: true,
                output_preview: can_preview_entries,
                preview_limitations: Some(if can_preview_entries {
                    "Preview lists exact archive entries or rename targets; compressed archive output is built during processing."
                } else {
                    "Archive entry tree and sizes are inspectable before processing; compressed archive bytes are built during processing."
                }),
            };
        }
        PreviewCapabilities {
            inspectable: true,
            selection_preview: id == "powerpoint.splitter" || id == "word.splitter",
            live_visual_preview: true,
            transformation_preview: false,
            approximate_preview: true,
            output_preview: false,
            preview_limitations: Some(
                "Document structure preview is available before processing; full DOCX/PPTX output is generated during processing.",
            ),
        }
    }
}

pub trait Processor: Send + Sync {
    fn task_type(&self) -> &'static str;

    fn category(&self) -> &'static str {
        self.task_type()
            .split_once('.')
            .map_or("general", |(category, _)| category)
    }

    fn supported_input_formats(&self) -> &'static [&'static str] {
        &[]
    }

    fn supported_output_formats(&self) -> &'static [&'static str] {
        &[]
    }

    fn metadata(&self) -> ProcessorMetadata {
        ProcessorMetadata {
            task_id: self.task_type(),
            display_name: self.task_type(),
            category: self.category(),
            description: "",
            supported_input_formats: self.supported_input_formats(),
            input_files: InputFileSpec {
                min_files: 1,
                max_files: 1,
                optional_files: 0,
            },
            parameters: Vec::new(),
            default_configuration: json!({}),
            supported_output_formats: self.supported_output_formats(),
            output_description: "",
            supports_multiple_inputs: false,
            preview_capable: true,
            workflow_compatible: true,
        }
    }

    fn process<'a>(
        &'a self,
        context: &'a ProcessingContext,
        input: ProcessInput,
    ) -> ProcessorFuture<'a>;
}
