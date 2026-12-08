use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use pptx::Presentation;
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

const MAX_POWERPOINT_INPUTS: usize = 10;
const MAX_SLIDES: usize = 500;
const MAX_SPLIT_OUTPUTS: usize = 100;
const POWERPOINT_TASKS: [PowerPointTask; 4] = [
    PowerPointTask::Merger,
    PowerPointTask::Splitter,
    PowerPointTask::FormatConverter,
    PowerPointTask::SlideImageExporter,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PowerPointTask {
    Merger,
    Splitter,
    FormatConverter,
    SlideImageExporter,
}

impl PowerPointTask {
    fn id(self) -> &'static str {
        match self {
            Self::Merger => "powerpoint.merger",
            Self::Splitter => "powerpoint.splitter",
            Self::FormatConverter => "powerpoint.format_converter",
            Self::SlideImageExporter => "powerpoint.slide_image_exporter",
        }
    }
}

pub fn task_ids() -> [&'static str; 4] {
    POWERPOINT_TASKS.map(PowerPointTask::id)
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
    let concurrency = Arc::new(Semaphore::new(1));
    for task in POWERPOINT_TASKS {
        registry.register(Arc::new(PowerPointProcessor {
            task,
            concurrency: Arc::clone(&concurrency),
            max_file_size_bytes,
        }))?;
    }
    Ok(())
}

struct PowerPointProcessor {
    task: PowerPointTask,
    concurrency: Arc<Semaphore>,
    max_file_size_bytes: u64,
}

impl Processor for PowerPointProcessor {
    fn task_type(&self) -> &'static str {
        self.task.id()
    }

    fn supported_input_formats(&self) -> &'static [&'static str] {
        &["pptx"]
    }

    fn supported_output_formats(&self) -> &'static [&'static str] {
        match self.task {
            PowerPointTask::Merger | PowerPointTask::Splitter => &["pptx"],
            PowerPointTask::FormatConverter => &["pdf"],
            PowerPointTask::SlideImageExporter => &["png"],
        }
    }

    fn metadata(&self) -> ProcessorMetadata {
        let (display_name, description, min_files, max_files, parameters, output_description, workflow_compatible) = match self.task {
            PowerPointTask::Merger => (
                "Merge Presentations",
                "Combine 2 to 10 PPTX presentations into a single deck.",
                2, MAX_POWERPOINT_INPUTS,
                vec![],
                "Single merged PPTX presentation.",
                true,
            ),
            PowerPointTask::Splitter => (
                "Split Presentation",
                "Split a PPTX presentation by slide ranges or individual slides.",
                1, 1,
                vec![param("slide_ranges", "array<[integer, integer]>", false, "1-based [start, end] slide ranges (defaults to 1 slide per file)", None, &[])],
                "One PPTX file per requested slide range.",
                true,
            ),
            PowerPointTask::FormatConverter => (
                "Convert Presentation Format",
                "Convert a PPTX presentation to PDF (requires LibreOffice soffice at runtime).",
                1, 1,
                vec![],
                "Converted PDF document.",
                false,
            ),
            PowerPointTask::SlideImageExporter => (
                "Export Slides as Images",
                "Export presentation slides as PNG images (requires LibreOffice soffice at runtime).",
                1, 1,
                vec![],
                "One PNG image per presentation slide.",
                false,
            ),
        };
        ProcessorMetadata {
            task_id: self.task.id(),
            display_name,
            category: "powerpoint",
            description,
            supported_input_formats: self.supported_input_formats(),
            input_files: InputFileSpec {
                min_files,
                max_files,
                optional_files: 0,
            },
            parameters,
            default_configuration: json!({}),
            supported_output_formats: self.supported_output_formats(),
            output_description,
            supports_multiple_inputs: max_files > 1,
            preview_capable: workflow_compatible,
            workflow_compatible,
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
    task: PowerPointTask,
    max_file_size_bytes: u64,
    context: &ProcessingContext,
    input: ProcessInput,
) -> Result<ProcessOutput, AppError> {
    let task_id = task.id();
    let max_files = if task == PowerPointTask::Merger {
        MAX_POWERPOINT_INPUTS
    } else {
        1
    };
    if input.files.is_empty() || input.files.len() > max_files {
        let expected = if task == PowerPointTask::Merger {
            format!("between 2 and {MAX_POWERPOINT_INPUTS} PPTX files")
        } else {
            "exactly one PPTX file".to_owned()
        };
        return Err(invalid_parameter(
            task_id,
            "files",
            &format!("expected {expected}"),
        ));
    }
    if task == PowerPointTask::Merger && input.files.len() < 2 {
        return Err(invalid_parameter(
            task_id,
            "files",
            "merging requires at least two PPTX files",
        ));
    }
    let workspace = canonical_workspace(&context.workspace_dir, task_id)?;
    let paths = validate_inputs(task_id, &workspace, &input, max_file_size_bytes)?;
    for path in &paths {
        require_pptx(path)?;
        office::validate_package(task_id, path, "ppt/presentation.xml")?;
    }

    match task {
        PowerPointTask::Merger => merge_presentations(task_id, &workspace, context, &paths),
        PowerPointTask::Splitter => {
            split_presentation(task_id, &workspace, context, &paths[0], &input.parameters)
        }
        PowerPointTask::FormatConverter => {
            convert_presentation(task_id, &workspace, context, &paths[0])
        }
        PowerPointTask::SlideImageExporter => {
            export_slide_images(task_id, &workspace, context, &paths[0])
        }
    }
}

fn merge_presentations(
    task_id: &str,
    workspace: &Path,
    context: &ProcessingContext,
    paths: &[PathBuf],
) -> Result<ProcessOutput, AppError> {
    let expected_slide_count = paths.iter().try_fold(0usize, |total, path| {
        let presentation = open_presentation(task_id, path)?;
        let count = presentation
            .slides()
            .map_err(|error| processing_error(task_id, error))?
            .len();
        total
            .checked_add(count)
            .filter(|count| *count <= MAX_SLIDES)
            .ok_or_else(|| {
                invalid_parameter(
                    task_id,
                    "files",
                    &format!("combined presentations cannot exceed {MAX_SLIDES} slides"),
                )
            })
    })?;
    let path = output_path(workspace, context, "merged.pptx");
    ensure_new_output(task_id, &path)?;
    if let Err(error) = office::merge_presentations(task_id, paths, &path) {
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    let validation = office::validate_package(task_id, &path, "ppt/presentation.xml")
        .and_then(|_| open_presentation(task_id, &path))
        .and_then(|presentation| {
            let actual_slide_count = presentation
                .slides()
                .map_err(|error| processing_error(task_id, error))?
                .len();
            if actual_slide_count == expected_slide_count {
                Ok(())
            } else {
                Err(processing_error(
                    task_id,
                    "reopened PPTX has a different slide count than the merge inputs",
                ))
            }
        });
    if let Err(error) = validation {
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    Ok(ProcessOutput {
        files: vec![processing_file(
            task_id,
            path,
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        )?],
    })
}

fn require_pptx(path: &Path) -> Result<(), AppError> {
    let extension = path.extension().and_then(|value| value.to_str());
    if extension.is_some_and(|value| value.eq_ignore_ascii_case("pptx")) {
        Ok(())
    } else {
        Err(AppError::UnsupportedFileFormat {
            extension: extension.unwrap_or_default().to_owned(),
        })
    }
}

fn open_presentation(task_id: &str, path: &Path) -> Result<Presentation, AppError> {
    Presentation::open(path).map_err(|error| processing_error(task_id, error))
}

fn split_presentation(
    task_id: &str,
    workspace: &Path,
    context: &ProcessingContext,
    path: &Path,
    parameters: &Value,
) -> Result<ProcessOutput, AppError> {
    let source = open_presentation(task_id, path)?;
    let slide_count = source
        .slides()
        .map_err(|error| processing_error(task_id, error))?
        .len();
    if slide_count == 0 || slide_count > MAX_SLIDES {
        return Err(invalid_parameter(
            task_id,
            "file",
            &format!("presentation must contain between 1 and {MAX_SLIDES} slides"),
        ));
    }
    let ranges = parse_slide_ranges(task_id, parameters, slide_count)?;
    if ranges.len() > MAX_SPLIT_OUTPUTS {
        return Err(invalid_parameter(
            task_id,
            "slide_ranges",
            "too many output ranges",
        ));
    }
    let mut files = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        let mut presentation = open_presentation(task_id, path)?;
        let slide_refs = presentation
            .slides()
            .map_err(|error| processing_error(task_id, error))?;
        for index in (0..slide_refs.len()).rev() {
            if index < start - 1 || index >= end {
                presentation
                    .delete_slide(&slide_refs[index])
                    .map_err(|error| processing_error(task_id, error))?;
            }
        }
        let output_path = output_path(
            workspace,
            context,
            &format!("slides-{:03}-{:03}.pptx", start, end),
        );
        ensure_new_output(task_id, &output_path)?;
        presentation
            .save(&output_path)
            .map_err(|error| processing_error(task_id, error))?;
        files.push(processing_file(
            task_id,
            output_path,
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        )?);
    }
    Ok(ProcessOutput { files })
}

fn parse_slide_ranges(
    task_id: &str,
    parameters: &Value,
    slide_count: usize,
) -> Result<Vec<(usize, usize)>, AppError> {
    let Some(value) = parameters.get("slide_ranges") else {
        return Ok((1..=slide_count).map(|slide| (slide, slide)).collect());
    };
    let ranges = value.as_array().ok_or_else(|| {
        invalid_parameter(
            task_id,
            "slide_ranges",
            "must be an array of [start, end] pairs",
        )
    })?;
    let mut parsed = Vec::with_capacity(ranges.len());
    for range in ranges {
        let values = range
            .as_array()
            .filter(|values| values.len() == 2)
            .ok_or_else(|| {
                invalid_parameter(
                    task_id,
                    "slide_ranges",
                    "each range must contain a start and end slide",
                )
            })?;
        let start = parse_positive_usize(task_id, &values[0])?;
        let end = parse_positive_usize(task_id, &values[1])?;
        if start > end || end > slide_count {
            return Err(invalid_parameter(
                task_id,
                "slide_ranges",
                "ranges must be ordered and within the presentation slide count",
            ));
        }
        parsed.push((start, end));
    }
    if parsed.is_empty() {
        return Err(invalid_parameter(
            task_id,
            "slide_ranges",
            "select at least one range",
        ));
    }
    Ok(parsed)
}

fn parse_positive_usize(task_id: &str, value: &Value) -> Result<usize, AppError> {
    value
        .as_u64()
        .and_then(|number| usize::try_from(number).ok())
        .filter(|number| *number > 0)
        .ok_or_else(|| {
            invalid_parameter(
                task_id,
                "slide_ranges",
                "slide numbers must be positive integers",
            )
        })
}

fn convert_presentation(
    task_id: &str,
    workspace: &Path,
    context: &ProcessingContext,
    input_path: &Path,
) -> Result<ProcessOutput, AppError> {
    let converted =
        office::convert_with_libreoffice(task_id, input_path, "pdf", "impress_pdf_Export")?;
    let path = output_path(workspace, context, "converted.pdf");
    ensure_new_output(task_id, &path)?;
    fs::copy(&converted.path, &path).map_err(|error| processing_error(task_id, error))?;
    Ok(ProcessOutput {
        files: vec![processing_file(task_id, path, "application/pdf")?],
    })
}

fn export_slide_images(
    task_id: &str,
    workspace: &Path,
    context: &ProcessingContext,
    input_path: &Path,
) -> Result<ProcessOutput, AppError> {
    let converted =
        office::convert_with_libreoffice(task_id, input_path, "pdf", "impress_pdf_Export")?;
    super::pdf::render_pdf_to_images(&converted.path, workspace, context)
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
        io::{Read, Write},
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    use pptx::{
        chart::data::CategoryChartData, enums::chart::XlChartType, units::Inches, Presentation,
    };
    use serde_json::json;
    use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

    use super::{execute_task, task_ids, PowerPointTask};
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
                "filework-powerpoint-test-{}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("workspace should be created");
            Self(path)
        }

        fn pptx(&self, name: &str, slides: usize) -> ProcessingFile {
            let path = self.0.join(name);
            let mut presentation = Presentation::new().expect("presentation should be created");
            let layout = presentation
                .slide_layouts()
                .expect("slide layouts should be available")[0]
                .clone();
            for _ in 0..slides {
                presentation
                    .add_slide(&layout)
                    .expect("slide should be added");
            }
            presentation
                .save(&path)
                .expect("PPTX fixture should be written");
            processing_file(&path)
        }

        fn pptx_with_chart(&self, name: &str) -> ProcessingFile {
            let path = self.0.join(name);
            let mut presentation = Presentation::new().expect("presentation should be created");
            let layouts = presentation
                .slide_layouts()
                .expect("slide layouts should be available");
            let layout = layouts
                .get(1)
                .or_else(|| layouts.first())
                .expect("a slide layout should exist");
            let slide = presentation
                .add_slide(layout)
                .expect("slide should be added");
            let mut data = CategoryChartData::new();
            data.add_category("Q1");
            data.add_category("Q2");
            data.add_series("Sales", &[100.0, 150.0]);
            presentation
                .add_chart_to_slide(
                    &slide,
                    &data,
                    XlChartType::ColumnClustered,
                    Inches(1.0).into(),
                    Inches(1.0).into(),
                    Inches(6.0).into(),
                    Inches(4.0).into(),
                )
                .expect("chart should be added");
            presentation
                .save(&path)
                .expect("PPTX fixture should be written");
            processing_file(&path)
        }

        fn context(&self, task_id: &str) -> ProcessingContext {
            ProcessingContext {
                task_id: task_id.to_owned(),
                correlation_id: "powerpoint-test".to_owned(),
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
                    "application/vnd.openxmlformats-officedocument.presentationml.presentation"
                        .to_owned(),
                ),
                size_bytes: metadata.len(),
            },
        }
    }

    fn rewrite_package_entry(
        file: &mut ProcessingFile,
        entry_name: &str,
        rewrite: impl FnOnce(&mut String),
    ) {
        let input = fs::File::open(&file.path).expect("PPTX fixture should open");
        let mut archive = ZipArchive::new(input).expect("PPTX fixture should be a ZIP");
        let mut entries = Vec::with_capacity(archive.len());
        let mut found_entry = false;
        let mut rewrite = Some(rewrite);
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).expect("fixture entry should load");
            let name = entry
                .name()
                .expect("fixture entry name should be valid")
                .into_owned();
            let mut contents = Vec::new();
            entry
                .read_to_end(&mut contents)
                .expect("fixture entry should read");
            if name == entry_name {
                let mut text =
                    String::from_utf8(contents).expect("XML fixture entry should be UTF-8");
                rewrite.take().expect("rewrite function should run once")(&mut text);
                contents = text.into_bytes();
                found_entry = true;
            }
            entries.push((name, contents));
        }
        assert!(found_entry, "fixture should contain {entry_name}");
        drop(archive);

        let output = fs::File::create(&file.path).expect("PPTX fixture should be rewritten");
        let mut writer = ZipWriter::new(output);
        for (name, contents) in entries {
            writer
                .start_file(name, SimpleFileOptions::default())
                .expect("fixture entry should be written");
            writer
                .write_all(&contents)
                .expect("fixture entry contents should be written");
        }
        writer.finish().expect("rewritten fixture should finish");
        file.metadata.size_bytes = fs::metadata(&file.path)
            .expect("rewritten fixture metadata should load")
            .len();
    }

    fn change_xml_attribute(
        xml: &mut String,
        element_name: &str,
        attribute_name: &str,
        value: &str,
    ) {
        let element_start = xml.find(element_name).expect("XML element should exist");
        let element_end = xml[element_start..]
            .find('>')
            .expect("XML element should end")
            + element_start;
        let attribute = format!("{attribute_name}=\"");
        let value_start = element_start
            + xml[element_start..element_end]
                .find(&attribute)
                .expect("XML attribute should exist")
            + attribute.len();
        let value_end = xml[value_start..]
            .find('"')
            .expect("XML attribute value should end")
            + value_start;
        xml.replace_range(value_start..value_end, value);
    }

    fn run(
        task: PowerPointTask,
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
    fn registers_four_powerpoint_tasks() {
        let mut registry = TaskRegistry::new();
        super::register_processors(&mut registry, DEFAULT_MAX_FILE_SIZE_BYTES)
            .expect("PowerPoint tasks should register");

        assert_eq!(registry.len(), 4);
        assert_eq!(task_ids().len(), 4);
        assert_eq!(
            registry
                .get("powerpoint.splitter")
                .expect("splitter should register")
                .task_type(),
            "powerpoint.splitter"
        );
    }

    #[test]
    fn splits_requested_slide_range_and_preserves_only_those_slides() {
        let workspace = TestWorkspace::new();
        let file = workspace.pptx("input.pptx", 3);
        let output = run(
            PowerPointTask::Splitter,
            &workspace,
            vec![file],
            json!({"slide_ranges": [[2, 3]]}),
        )
        .expect("slide splitting should succeed");
        let presentation =
            Presentation::open(&output.files[0].path).expect("split PPTX should open");

        assert_eq!(presentation.slides().expect("slides should load").len(), 2);
    }

    #[test]
    fn merges_editable_slides_with_distinct_layouts_and_chart_assets() {
        let workspace = TestWorkspace::new();
        let first = workspace.pptx("first.pptx", 1);
        let second = workspace.pptx_with_chart("second.pptx");
        let third = workspace.pptx("third.pptx", 1);
        let output = run(
            PowerPointTask::Merger,
            &workspace,
            vec![first, second, third],
            json!({}),
        )
        .expect("PPTX merge should succeed");
        let merged = Presentation::open(&output.files[0].path)
            .expect("merged presentation should reopen successfully");
        assert_eq!(merged.slides().expect("merged slides should load").len(), 3);

        let file = fs::File::open(&output.files[0].path).expect("merged PPTX should exist");
        let mut package = zip::ZipArchive::new(file).expect("merged package should be a ZIP");
        let mut relationships = String::new();
        package
            .by_name("ppt/_rels/presentation.xml.rels")
            .expect("presentation relationships should exist")
            .read_to_string(&mut relationships)
            .expect("presentation relationships should be readable");
        let second_slide = relationships
            .find("slides/merged2_slide1.xml")
            .expect("second input slide should be referenced");
        let third_slide = relationships
            .find("slides/merged3_slide1.xml")
            .expect("third input slide should be referenced");
        assert!(
            second_slide < third_slide,
            "input slide order should be preserved"
        );
        let chart = package
            .by_name("ppt/charts/merged2_chart1.xml")
            .expect("native chart XML should be copied");
        assert!(chart.size() > 0);
        drop(chart);
        let workbook = package
            .by_name("ppt/charts/merged2_chart1.xlsx")
            .expect("editable chart workbook should be copied");
        assert!(workbook.size() > 0);
    }

    #[test]
    fn rejects_presentations_with_different_slide_dimensions() {
        let workspace = TestWorkspace::new();
        let first = workspace.pptx("first.pptx", 1);
        let mut second = workspace.pptx("second.pptx", 1);
        rewrite_package_entry(&mut second, "ppt/presentation.xml", |xml| {
            change_xml_attribute(xml, "p:sldSz", "cx", "123456");
        });

        let result = run(
            PowerPointTask::Merger,
            &workspace,
            vec![first, second],
            json!({}),
        );

        let error = result
            .expect_err("different slide sizes should be rejected")
            .to_string();
        assert!(error.contains("different slide dimensions"));
    }

    #[test]
    fn rejects_presentation_sections_instead_of_dropping_them() {
        let workspace = TestWorkspace::new();
        let first = workspace.pptx("first.pptx", 1);
        let mut second = workspace.pptx("second.pptx", 1);
        rewrite_package_entry(&mut second, "ppt/presentation.xml", |xml| {
            xml.insert_str(
                xml.find("</p:presentation>")
                    .expect("presentation root should end"),
                "<p:sectionLst/>",
            );
        });

        let result = run(
            PowerPointTask::Merger,
            &workspace,
            vec![first, second],
            json!({}),
        );

        assert!(result
            .expect_err("presentations with sections should be rejected")
            .to_string()
            .contains("sections or custom slide shows"));
    }

    #[test]
    fn rejects_dangling_presentation_relationships() {
        let workspace = TestWorkspace::new();
        let first = workspace.pptx("first.pptx", 1);
        let mut second = workspace.pptx("second.pptx", 1);
        rewrite_package_entry(&mut second, "ppt/_rels/presentation.xml.rels", |xml| {
            assert!(xml.contains("slides/slide1.xml"));
            *xml = xml.replace("slides/slide1.xml", "slides/missing-slide.xml");
        });

        let result = run(
            PowerPointTask::Merger,
            &workspace,
            vec![first, second],
            json!({}),
        );

        let error = result
            .expect_err("dangling slide relationship should be rejected")
            .to_string();
        assert!(error.contains("missing"), "{error}");
    }

    #[test]
    fn rejects_malformed_presentation_relationships() {
        let workspace = TestWorkspace::new();
        let first = workspace.pptx("first.pptx", 1);
        let mut second = workspace.pptx("second.pptx", 1);
        rewrite_package_entry(&mut second, "ppt/_rels/presentation.xml.rels", |xml| {
            xml.push_str("<broken");
        });

        let result = run(
            PowerPointTask::Merger,
            &workspace,
            vec![first, second],
            json!({}),
        );

        assert!(
            result.is_err(),
            "malformed relationships should be rejected"
        );
    }

    #[test]
    fn converts_presentation_to_pdf_when_libreoffice_is_available() {
        let workspace = TestWorkspace::new();
        let file = workspace.pptx("input.pptx", 1);
        let result = run(
            PowerPointTask::FormatConverter,
            &workspace,
            vec![file],
            json!({}),
        );

        match result {
            Ok(output) => {
                let bytes = fs::read(&output.files[0].path).expect("PDF output should be readable");
                assert!(bytes.starts_with(b"%PDF-"));
            }
            Err(error) if error.to_string().contains("LibreOffice") => {}
            Err(error) => panic!("unexpected conversion error: {error}"),
        }
    }

    #[test]
    fn exports_each_presentation_slide_as_a_png() {
        let workspace = TestWorkspace::new();
        let file = workspace.pptx("input.pptx", 1);
        let result = run(
            PowerPointTask::SlideImageExporter,
            &workspace,
            vec![file],
            json!({}),
        );

        match result {
            Ok(output) => {
                assert_eq!(output.files.len(), 1);
                let bytes = fs::read(&output.files[0].path).expect("PNG output should be readable");
                assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            }
            Err(error) if error.to_string().contains("LibreOffice") => {}
            Err(error) => panic!("unexpected slide image export error: {error}"),
        }
    }
}
