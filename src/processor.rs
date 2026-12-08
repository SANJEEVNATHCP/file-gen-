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
    Advanced,
    Output,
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
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub allowed_values: &'static [&'static str],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<ParameterOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible_when: Option<ParameterCondition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_when: Option<ParameterCondition>,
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
        preview_capable: true,
        advanced,
        allowed_values,
        options,
        visible_when,
        disabled_when: None,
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
        "format" | "output_format" | "to_delimiter" | "line_endings" => ParameterSection::Output,
        "sheet"
        | "has_headers"
        | "pages"
        | "background"
        | "separator"
        | "base_name"
        | "strip_metadata"
        | "exclude_first_page"
        | "case_sensitive"
        | "trim_before_compare"
        | "prefix"
        | "suffix"
        | "font_size" => ParameterSection::Advanced,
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
        _ => None,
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
