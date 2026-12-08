use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
};

use ::image::{
    codecs::{
        jpeg::JpegEncoder,
        png::{CompressionType, FilterType, PngEncoder},
        webp::WebPEncoder,
    },
    ExtendedColorType, ImageEncoder, ImageFormat, ImageReader, Limits,
};
use serde_json::{json, Value};
use tokio::sync::Semaphore;

use crate::{
    error::AppError,
    processing::{FileMetadata, ProcessInput, ProcessOutput, ProcessingContext, ProcessingFile},
    processor::{
        param, InputFileSpec, ParameterCondition, Processor, ProcessorFuture, ProcessorMetadata,
    },
    registry::TaskRegistry,
};

const IMAGE_TASKS: [ImageTask; 10] = [
    ImageTask::Compress,
    ImageTask::Resize,
    ImageTask::ConvertFormat,
    ImageTask::Crop,
    ImageTask::Rotate,
    ImageTask::Flip,
    ImageTask::BackgroundColor,
    ImageTask::Grayscale,
    ImageTask::BulkRename,
    ImageTask::RemoveMetadata,
];
const MAX_IMAGE_FILES: usize = 100;
const MAX_IMAGE_EDGE: u32 = 10_000;
const MAX_IMAGE_PIXELS: u64 = 10_000_000;
const MAX_IMAGE_ALLOCATION_BYTES: u64 = 128 * 1024 * 1024;
const MAX_BULK_INPUT_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImageTask {
    Compress,
    Resize,
    ConvertFormat,
    Crop,
    Rotate,
    Flip,
    BackgroundColor,
    Grayscale,
    BulkRename,
    RemoveMetadata,
}

impl ImageTask {
    fn id(self) -> &'static str {
        match self {
            Self::Compress => "image.compress",
            Self::Resize => "image.resize",
            Self::ConvertFormat => "image.convert_format",
            Self::Crop => "image.crop",
            Self::Rotate => "image.rotate",
            Self::Flip => "image.flip",
            Self::BackgroundColor => "image.background_color",
            Self::Grayscale => "image.grayscale",
            Self::BulkRename => "image.bulk_rename",
            Self::RemoveMetadata => "image.remove_metadata",
        }
    }
}

pub fn task_ids() -> [&'static str; 10] {
    IMAGE_TASKS.map(ImageTask::id)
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
    for task in IMAGE_TASKS {
        registry.register(Arc::new(ImageProcessor {
            task,
            concurrency: Arc::clone(&concurrency),
            max_file_size_bytes,
        }))?;
    }
    Ok(())
}

struct ImageProcessor {
    task: ImageTask,
    concurrency: Arc<Semaphore>,
    max_file_size_bytes: u64,
}

impl Processor for ImageProcessor {
    fn task_type(&self) -> &'static str {
        self.task.id()
    }

    fn supported_input_formats(&self) -> &'static [&'static str] {
        &["png", "jpg", "jpeg", "webp"]
    }

    fn supported_output_formats(&self) -> &'static [&'static str] {
        match self.task {
            ImageTask::ConvertFormat => &["png", "jpg", "webp"],
            _ => &["png", "jpg", "webp"],
        }
    }

    fn metadata(&self) -> ProcessorMetadata {
        let (
            display_name,
            description,
            max_files,
            parameters,
            default_configuration,
            output_description,
        ) = match self.task {
            ImageTask::Compress => (
                "Compress Image",
                "Re-encode an image to reduce file size while preserving dimensions.",
                1,
                vec![param(
                    "quality",
                    "integer",
                    false,
                    "JPEG quality (1-100, JPEG inputs only)",
                    Some(json!(75)),
                    &[],
                )],
                json!({ "quality": 75 }),
                "Compressed image in the original format.",
            ),
            ImageTask::Resize => (
                "Resize Image",
                "Resize an image to target dimensions with contain, cover, or stretch fit.",
                1,
                vec![
                    param(
                        "width",
                        "integer",
                        true,
                        "Target width in pixels",
                        None,
                        &[],
                    ),
                    param(
                        "height",
                        "integer",
                        true,
                        "Target height in pixels",
                        None,
                        &[],
                    ),
                    param(
                        "fit",
                        "string",
                        false,
                        "Resize fit mode",
                        Some(json!("contain")),
                        &["contain", "cover", "stretch"],
                    ),
                ],
                json!({ "fit": "contain" }),
                "Resized image in the original format.",
            ),
            ImageTask::ConvertFormat => {
                let mut quality_param = param(
                    "quality",
                    "integer",
                    false,
                    "JPEG quality (1-100, JPEG target only)",
                    Some(json!(90)),
                    &[],
                );
                quality_param.visible_when = Some(ParameterCondition {
                    key: "format",
                    equals: json!("jpg"),
                });
                (
                    "Convert Image Format",
                    "Convert an image between PNG, JPEG, and WebP formats.",
                    1,
                    vec![
                        param(
                            "format",
                            "string",
                            true,
                            "Target image format",
                            Some(json!("webp")),
                            &["png", "jpg", "jpeg", "webp"],
                        ),
                        quality_param,
                        param(
                            "background",
                            "string",
                            false,
                            "Hex background color when flattening alpha for JPEG",
                            Some(json!("#FFFFFF")),
                            &[],
                        ),
                    ],
                    json!({ "format": "webp" }),
                    "Converted image in the requested format.",
                )
            }
            ImageTask::Crop => (
                "Crop Image",
                "Crop an image to a rectangular region.",
                1,
                vec![
                    param(
                        "x",
                        "integer",
                        true,
                        "Left X coordinate in pixels",
                        None,
                        &[],
                    ),
                    param(
                        "y",
                        "integer",
                        true,
                        "Top Y coordinate in pixels",
                        None,
                        &[],
                    ),
                    param("width", "integer", true, "Crop width in pixels", None, &[]),
                    param(
                        "height",
                        "integer",
                        true,
                        "Crop height in pixels",
                        None,
                        &[],
                    ),
                ],
                json!({}),
                "Cropped image in the original format.",
            ),
            ImageTask::Rotate => (
                "Rotate Image",
                "Rotate an image clockwise by 90, 180, or 270 degrees.",
                1,
                vec![param(
                    "degrees",
                    "integer",
                    true,
                    "Clockwise rotation angle",
                    Some(json!(90)),
                    &["90", "180", "270"],
                )],
                json!({ "degrees": 90 }),
                "Rotated image in the original format.",
            ),
            ImageTask::Flip => (
                "Flip Image",
                "Flip an image horizontally or vertically.",
                1,
                vec![param(
                    "axis",
                    "string",
                    false,
                    "Flip axis",
                    Some(json!("horizontal")),
                    &["horizontal", "vertical"],
                )],
                json!({ "axis": "horizontal" }),
                "Flipped image in the original format.",
            ),
            ImageTask::BackgroundColor => (
                "Change Background Color",
                "Composite transparent pixels over a solid hex background color.",
                1,
                vec![param(
                    "color",
                    "string",
                    true,
                    "Hex color (#RRGGBB)",
                    Some(json!("#FFFFFF")),
                    &[],
                )],
                json!({ "color": "#FFFFFF" }),
                "Image with solid background color.",
            ),
            ImageTask::Grayscale => (
                "Convert to Grayscale",
                "Convert an image to grayscale.",
                1,
                vec![],
                json!({}),
                "Grayscale image in the original format.",
            ),
            ImageTask::BulkRename => (
                "Bulk Rename Images",
                "Rename 1 to 100 images using a sanitized sequential base name.",
                MAX_IMAGE_FILES,
                vec![param(
                    "base_name",
                    "string",
                    false,
                    "Base filename prefix",
                    Some(json!("image")),
                    &[],
                )],
                json!({ "base_name": "image" }),
                "Sequentially renamed image files.",
            ),
            ImageTask::RemoveMetadata => (
                "Remove Image Metadata",
                "Strip EXIF and embedded metadata by re-encoding the image.",
                1,
                vec![],
                json!({}),
                "Re-encoded image without metadata.",
            ),
        };
        ProcessorMetadata {
            task_id: self.task.id(),
            display_name,
            category: "image",
            description,
            supported_input_formats: self.supported_input_formats(),
            input_files: InputFileSpec {
                min_files: 1,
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
    task: ImageTask,
    max_file_size_bytes: u64,
    context: &ProcessingContext,
    input: ProcessInput,
) -> Result<ProcessOutput, AppError> {
    let workspace = canonical_workspace(&context.workspace_dir)?;
    let (minimum_files, maximum_files) = if task == ImageTask::BulkRename {
        (1, MAX_IMAGE_FILES)
    } else {
        (1, 1)
    };
    if input.files.len() < minimum_files || input.files.len() > maximum_files {
        return Err(invalid_parameter(
            task,
            "files",
            &format!("expected between {minimum_files} and {maximum_files} image files"),
        ));
    }
    let input_paths = validate_inputs(task, &workspace, &input, max_file_size_bytes)?;
    if task == ImageTask::BulkRename {
        let mut total_bytes = 0_u64;
        for path in &input_paths {
            let size = fs::metadata(path)
                .map_err(|error| processing_error(task, error))?
                .len();
            total_bytes = total_bytes
                .checked_add(size)
                .ok_or_else(|| invalid_parameter(task, "files", "combined size overflow"))?;
        }
        if total_bytes > MAX_BULK_INPUT_BYTES {
            return Err(invalid_parameter(
                task,
                "files",
                "combined input size exceeds the 100 MiB bulk limit",
            ));
        }
    }

    match task {
        ImageTask::Compress => {
            let path = require_single_input(task, &input_paths)?;
            let (image, format) = decode_image(task, path)?;
            let quality = if format == ImageFormat::Jpeg {
                optional_quality(task, &input.parameters, "quality", 75)?
            } else {
                reject_quality_for_lossless_format(task, &input.parameters)?;
                90
            };
            write_image_output(
                task,
                &workspace,
                context,
                &image,
                format,
                quality,
                &format!("compressed.{}", extension(format)),
            )
        }
        ImageTask::Resize => {
            let path = require_single_input(task, &input_paths)?;
            let (image, format) = decode_image(task, path)?;
            let width = required_dimension(task, &input.parameters, "width")?;
            let height = required_dimension(task, &input.parameters, "height")?;
            validate_dimensions(task, width, height)?;
            let resized = match optional_string(task, &input.parameters, "fit", "contain")? {
                "contain" => image.resize(width, height, ::image::imageops::FilterType::Lanczos3),
                "cover" => {
                    image.resize_to_fill(width, height, ::image::imageops::FilterType::Lanczos3)
                }
                "stretch" => {
                    image.resize_exact(width, height, ::image::imageops::FilterType::Lanczos3)
                }
                _ => {
                    return Err(invalid_parameter(
                        task,
                        "fit",
                        "must be contain, cover, or stretch",
                    ));
                }
            };
            write_image_output(
                task,
                &workspace,
                context,
                &resized,
                format,
                90,
                &format!("resized.{}", extension(format)),
            )
        }
        ImageTask::ConvertFormat => {
            let path = require_single_input(task, &input_paths)?;
            let (mut image, _) = decode_image(task, path)?;
            let target = required_format(task, &input.parameters, "format")?;
            let quality = if target == ImageFormat::Jpeg {
                optional_quality(task, &input.parameters, "quality", 90)?
            } else {
                reject_quality_for_lossless_format(task, &input.parameters)?;
                90
            };
            if target == ImageFormat::Jpeg {
                let background =
                    optional_color(task, &input.parameters, "background", [255, 255, 255])?;
                image = flatten_alpha(&image, background);
            }
            write_image_output(
                task,
                &workspace,
                context,
                &image,
                target,
                quality,
                &format!("converted.{}", extension(target)),
            )
        }
        ImageTask::Crop => {
            let path = require_single_input(task, &input_paths)?;
            let (image, format) = decode_image(task, path)?;
            let x = required_coordinate(task, &input.parameters, "x")?;
            let y = required_coordinate(task, &input.parameters, "y")?;
            let width = required_dimension(task, &input.parameters, "width")?;
            let height = required_dimension(task, &input.parameters, "height")?;
            let right = x
                .checked_add(width)
                .ok_or_else(|| invalid_parameter(task, "width", "crop bounds overflow"))?;
            let bottom = y
                .checked_add(height)
                .ok_or_else(|| invalid_parameter(task, "height", "crop bounds overflow"))?;
            if width == 0 || height == 0 || right > image.width() || bottom > image.height() {
                return Err(invalid_parameter(
                    task,
                    "crop",
                    "rectangle must be non-empty and inside the image",
                ));
            }
            let cropped = image.crop_imm(x, y, width, height);
            write_image_output(
                task,
                &workspace,
                context,
                &cropped,
                format,
                90,
                &format!("cropped.{}", extension(format)),
            )
        }
        ImageTask::Rotate => {
            let path = require_single_input(task, &input_paths)?;
            let (image, format) = decode_image(task, path)?;
            let degrees = required_integer(task, &input.parameters, "degrees")?;
            let rotated = match degrees {
                90 => image.rotate90(),
                180 => image.rotate180(),
                270 => image.rotate270(),
                _ => {
                    return Err(invalid_parameter(
                        task,
                        "degrees",
                        "must be 90, 180, or 270",
                    ));
                }
            };
            write_image_output(
                task,
                &workspace,
                context,
                &rotated,
                format,
                90,
                &format!("rotated.{}", extension(format)),
            )
        }
        ImageTask::Flip => {
            let path = require_single_input(task, &input_paths)?;
            let (image, format) = decode_image(task, path)?;
            let flipped = match optional_string(task, &input.parameters, "axis", "horizontal")? {
                "horizontal" => image.fliph(),
                "vertical" => image.flipv(),
                _ => {
                    return Err(invalid_parameter(
                        task,
                        "axis",
                        "must be horizontal or vertical",
                    ));
                }
            };
            write_image_output(
                task,
                &workspace,
                context,
                &flipped,
                format,
                90,
                &format!("flipped.{}", extension(format)),
            )
        }
        ImageTask::BackgroundColor => {
            let path = require_single_input(task, &input_paths)?;
            let (image, format) = decode_image(task, path)?;
            let color = required_color(task, &input.parameters, "color")?;
            let flattened = flatten_alpha(&image, color);
            write_image_output(
                task,
                &workspace,
                context,
                &flattened,
                format,
                90,
                &format!("background.{}", extension(format)),
            )
        }
        ImageTask::Grayscale => {
            let path = require_single_input(task, &input_paths)?;
            let (image, format) = decode_image(task, path)?;
            let grayscale = image.grayscale();
            write_image_output(
                task,
                &workspace,
                context,
                &grayscale,
                format,
                90,
                &format!("grayscale.{}", extension(format)),
            )
        }
        ImageTask::BulkRename => {
            let base_name = optional_string(task, &input.parameters, "base_name", "image")?;
            validate_base_name(task, base_name)?;
            let mut files = Vec::with_capacity(input_paths.len());
            for (index, path) in input_paths.iter().enumerate() {
                let (_, format) = decode_image(task, path)?;
                let file_name = format!("{base_name}-{:03}.{}", index + 1, extension(format));
                let output = output_path(&workspace, context, &file_name);
                ensure_output_path(task, &output)?;
                fs::copy(path, &output).map_err(|error| processing_error(task, error))?;
                files.push(processing_file(task, output, format)?);
            }
            Ok(ProcessOutput { files })
        }
        ImageTask::RemoveMetadata => {
            let path = require_single_input(task, &input_paths)?;
            let (image, format) = decode_image(task, path)?;
            write_image_output(
                task,
                &workspace,
                context,
                &image,
                format,
                95,
                &format!("metadata-removed.{}", extension(format)),
            )
        }
    }
}

fn canonical_workspace(path: &Path) -> Result<PathBuf, AppError> {
    let canonical = path.canonicalize().map_err(file_access_error)?;
    if !canonical.is_dir() {
        return Err(AppError::FileAccess {
            detail: "processing workspace is not a directory".to_owned(),
        });
    }
    Ok(canonical)
}

fn validate_inputs(
    task: ImageTask,
    workspace: &Path,
    input: &ProcessInput,
    max_file_size_bytes: u64,
) -> Result<Vec<PathBuf>, AppError> {
    let mut paths = Vec::with_capacity(input.files.len());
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
        paths.push(canonical);
    }
    Ok(paths)
}

fn require_single_input(task: ImageTask, paths: &[PathBuf]) -> Result<&Path, AppError> {
    if paths.len() != 1 {
        return Err(invalid_parameter(
            task,
            "files",
            "expected exactly one image file",
        ));
    }
    Ok(&paths[0])
}

fn decode_image(
    task: ImageTask,
    path: &Path,
) -> Result<(::image::DynamicImage, ImageFormat), AppError> {
    let bytes = fs::read(path).map_err(|error| processing_error(task, error))?;
    let expected_format = image_format_from_path(task, path)?;
    let reader = ImageReader::new(Cursor::new(bytes.as_slice()))
        .with_guessed_format()
        .map_err(|error| processing_error(task, error))?;
    let format = reader
        .format()
        .ok_or_else(|| processing_error(task, "unable to detect image format"))?;
    if format != expected_format {
        return Err(AppError::FileFormatMismatch {
            expected_format: format_name(expected_format).to_owned(),
        });
    }
    if !is_supported_format(format) {
        return Err(invalid_parameter(
            task,
            "file",
            "supported image formats are PNG, JPEG, and WebP",
        ));
    }

    let (width, height) = reader
        .into_dimensions()
        .map_err(|error| processing_error(task, error))?;
    validate_dimensions(task, width, height)?;

    let mut reader = ImageReader::new(Cursor::new(bytes.as_slice()))
        .with_guessed_format()
        .map_err(|error| processing_error(task, error))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_EDGE);
    limits.max_image_height = Some(MAX_IMAGE_EDGE);
    limits.max_alloc = Some(MAX_IMAGE_ALLOCATION_BYTES);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|error| processing_error(task, error))?;
    Ok((image, format))
}

fn image_format_from_path(task: ImageTask, path: &Path) -> Result<ImageFormat, AppError> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "png" => Ok(ImageFormat::Png),
        "jpg" | "jpeg" => Ok(ImageFormat::Jpeg),
        "webp" => Ok(ImageFormat::WebP),
        _ => Err(invalid_parameter(
            task,
            "file",
            "supported image formats are PNG, JPEG, and WebP",
        )),
    }
}

fn is_supported_format(format: ImageFormat) -> bool {
    matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    )
}

fn validate_dimensions(task: ImageTask, width: u32, height: u32) -> Result<(), AppError> {
    let pixels = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or_else(|| invalid_parameter(task, "image", "pixel dimensions overflow"))?;
    if width == 0
        || height == 0
        || width > MAX_IMAGE_EDGE
        || height > MAX_IMAGE_EDGE
        || pixels > MAX_IMAGE_PIXELS
    {
        return Err(invalid_parameter(
            task,
            "image",
            "dimensions exceed the supported image limit",
        ));
    }
    Ok(())
}

fn write_image_output(
    task: ImageTask,
    workspace: &Path,
    context: &ProcessingContext,
    image: &::image::DynamicImage,
    format: ImageFormat,
    jpeg_quality: u8,
    file_name: &str,
) -> Result<ProcessOutput, AppError> {
    let bytes = encode_image(task, image, format, jpeg_quality)?;
    let path = output_path(workspace, context, file_name);
    ensure_output_path(task, &path)?;
    fs::write(&path, bytes).map_err(|error| processing_error(task, error))?;
    Ok(ProcessOutput {
        files: vec![processing_file(task, path, format)?],
    })
}

fn encode_image(
    task: ImageTask,
    image: &::image::DynamicImage,
    format: ImageFormat,
    jpeg_quality: u8,
) -> Result<Vec<u8>, AppError> {
    let mut output = Vec::new();
    match format {
        ImageFormat::Png => {
            let rgba = image.to_rgba8();
            PngEncoder::new_with_quality(&mut output, CompressionType::Best, FilterType::Adaptive)
                .write_image(
                    rgba.as_raw(),
                    rgba.width(),
                    rgba.height(),
                    ExtendedColorType::Rgba8,
                )
                .map_err(|error| processing_error(task, error))?;
        }
        ImageFormat::Jpeg => {
            let rgb = image.to_rgb8();
            JpegEncoder::new_with_quality(&mut output, jpeg_quality)
                .encode(
                    rgb.as_raw(),
                    rgb.width(),
                    rgb.height(),
                    ExtendedColorType::Rgb8,
                )
                .map_err(|error| processing_error(task, error))?;
        }
        ImageFormat::WebP => {
            let rgba = image.to_rgba8();
            WebPEncoder::new_lossless(&mut output)
                .write_image(
                    rgba.as_raw(),
                    rgba.width(),
                    rgba.height(),
                    ExtendedColorType::Rgba8,
                )
                .map_err(|error| processing_error(task, error))?;
        }
        _ => {
            return Err(invalid_parameter(
                task,
                "format",
                "supported image formats are PNG, JPEG, and WebP",
            ));
        }
    }
    Ok(output)
}

fn flatten_alpha(image: &::image::DynamicImage, background: [u8; 3]) -> ::image::DynamicImage {
    let rgba = image.to_rgba8();
    let mut rgb = ::image::RgbImage::new(rgba.width(), rgba.height());
    for (x, y, pixel) in rgba.enumerate_pixels() {
        let alpha = u32::from(pixel[3]);
        let inverse_alpha = 255 - alpha;
        let channel = |index: usize| {
            ((u32::from(pixel[index]) * alpha + u32::from(background[index]) * inverse_alpha + 127)
                / 255) as u8
        };
        rgb.put_pixel(x, y, ::image::Rgb([channel(0), channel(1), channel(2)]));
    }
    ::image::DynamicImage::ImageRgb8(rgb)
}

fn required_format(
    task: ImageTask,
    parameters: &Value,
    name: &str,
) -> Result<ImageFormat, AppError> {
    let value = parameters
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_parameter(task, name, "must be png, jpeg, or webp"))?;
    match value.to_ascii_lowercase().as_str() {
        "png" => Ok(ImageFormat::Png),
        "jpg" | "jpeg" => Ok(ImageFormat::Jpeg),
        "webp" => Ok(ImageFormat::WebP),
        _ => Err(invalid_parameter(task, name, "must be png, jpeg, or webp")),
    }
}

fn required_dimension(task: ImageTask, parameters: &Value, name: &str) -> Result<u32, AppError> {
    parameters
        .get(name)
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| invalid_parameter(task, name, "must be a positive integer"))
}

fn required_coordinate(task: ImageTask, parameters: &Value, name: &str) -> Result<u32, AppError> {
    parameters
        .get(name)
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| invalid_parameter(task, name, "must be a non-negative integer"))
}

fn required_integer(task: ImageTask, parameters: &Value, name: &str) -> Result<i64, AppError> {
    parameters
        .get(name)
        .and_then(Value::as_i64)
        .ok_or_else(|| invalid_parameter(task, name, "must be an integer"))
}

fn optional_quality(
    task: ImageTask,
    parameters: &Value,
    name: &str,
    default: u8,
) -> Result<u8, AppError> {
    let Some(value) = parameters.get(name) else {
        return Ok(default);
    };
    let quality = value
        .as_u64()
        .and_then(|value| u8::try_from(value).ok())
        .filter(|value| (1..=100).contains(value))
        .ok_or_else(|| invalid_parameter(task, name, "must be an integer from 1 to 100"))?;
    Ok(quality)
}

fn reject_quality_for_lossless_format(task: ImageTask, parameters: &Value) -> Result<(), AppError> {
    if parameters.get("quality").is_some() {
        return Err(invalid_parameter(
            task,
            "quality",
            "quality is only supported for JPEG output",
        ));
    }
    Ok(())
}

fn optional_string<'a>(
    task: ImageTask,
    parameters: &'a Value,
    name: &str,
    default: &'a str,
) -> Result<&'a str, AppError> {
    match parameters.get(name) {
        Some(value) => value
            .as_str()
            .ok_or_else(|| invalid_parameter(task, name, "must be a string")),
        None => Ok(default),
    }
}

fn required_color(task: ImageTask, parameters: &Value, name: &str) -> Result<[u8; 3], AppError> {
    let value = parameters
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_parameter(task, name, "must be a #RRGGBB color"))?;
    parse_color(task, name, value)
}

fn optional_color(
    task: ImageTask,
    parameters: &Value,
    name: &str,
    default: [u8; 3],
) -> Result<[u8; 3], AppError> {
    match parameters.get(name) {
        Some(value) => {
            let value = value
                .as_str()
                .ok_or_else(|| invalid_parameter(task, name, "must be a #RRGGBB color"))?;
            parse_color(task, name, value)
        }
        None => Ok(default),
    }
}

fn parse_color(task: ImageTask, name: &str, value: &str) -> Result<[u8; 3], AppError> {
    if value.len() != 7
        || !value.starts_with('#')
        || !value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(invalid_parameter(task, name, "must be a #RRGGBB color"));
    }
    let mut color = [0; 3];
    for (index, channel) in color.iter_mut().enumerate() {
        let start = 1 + index * 2;
        *channel = u8::from_str_radix(&value[start..start + 2], 16)
            .map_err(|_| invalid_parameter(task, name, "must be a #RRGGBB color"))?;
    }
    Ok(color)
}

fn validate_base_name(task: ImageTask, base_name: &str) -> Result<(), AppError> {
    if base_name.is_empty()
        || base_name.len() > 64
        || !base_name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err(invalid_parameter(
            task,
            "base_name",
            "must contain 1-64 ASCII letters, numbers, hyphens, or underscores",
        ));
    }
    Ok(())
}

fn extension(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::WebP => "webp",
        _ => "img",
    }
}

fn format_name(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "PNG",
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::WebP => "WebP",
        _ => "supported image format",
    }
}

fn output_path(workspace: &Path, context: &ProcessingContext, file_name: &str) -> PathBuf {
    let safe_task_id = context
        .task_id
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || *character == '-')
        .take(64)
        .collect::<String>();
    let safe_task_id = if safe_task_id.is_empty() {
        "image-task".to_owned()
    } else {
        safe_task_id
    };
    workspace.join(format!("{safe_task_id}-{file_name}"))
}

fn ensure_output_path(task: ImageTask, path: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(processing_error(task, "output path already exists")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(processing_error(task, error)),
    }
}

fn processing_file(
    task: ImageTask,
    path: PathBuf,
    format: ImageFormat,
) -> Result<ProcessingFile, AppError> {
    let metadata = fs::metadata(&path).map_err(|error| processing_error(task, error))?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| processing_error(task, "output filename is not valid UTF-8"))?
        .to_owned();
    let content_type = match format {
        ImageFormat::Png => "image/png",
        ImageFormat::Jpeg => "image/jpeg",
        ImageFormat::WebP => "image/webp",
        _ => {
            return Err(invalid_parameter(
                task,
                "format",
                "unsupported output format",
            ))
        }
    };
    Ok(ProcessingFile {
        path,
        metadata: FileMetadata {
            file_name,
            content_type: Some(content_type.to_owned()),
            size_bytes: metadata.len(),
        },
    })
}

fn invalid_parameter(task: ImageTask, parameter: &str, detail: &str) -> AppError {
    AppError::InvalidParameters {
        parameter: parameter.to_owned(),
        detail: format!("{}: {detail}", task.id()),
    }
}

fn processing_error(task: ImageTask, error: impl std::fmt::Display) -> AppError {
    AppError::Processing {
        task_type: task.id().to_owned(),
        detail: error.to_string(),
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
        io::Cursor,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    use ::image::{DynamicImage, GenericImageView, ImageFormat, Rgb, Rgba, RgbaImage};
    use serde_json::json;

    use super::{execute_task, task_ids, ImageTask};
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
                "filework-image-test-{}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("test workspace should be created");
            Self(path)
        }

        fn image(&self, name: &str, pixels: RgbaImage) -> ProcessingFile {
            let path = self.0.join(name);
            create_image(&path, pixels);
            processing_file(&path)
        }

        fn context(&self, task_id: &str) -> ProcessingContext {
            ProcessingContext {
                task_id: task_id.to_owned(),
                correlation_id: "image-test-correlation".to_owned(),
                workspace_dir: self.0.clone(),
            }
        }
    }

    impl Drop for TestWorkspace {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn create_image(path: &Path, pixels: RgbaImage) {
        let mut encoded = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(pixels)
            .write_to(&mut encoded, ImageFormat::Png)
            .expect("fixture image should encode");
        fs::write(path, encoded.into_inner()).expect("fixture image should be written");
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
                content_type: Some("image/png".to_owned()),
                size_bytes: metadata.len(),
            },
        }
    }

    fn input(files: Vec<ProcessingFile>, parameters: serde_json::Value) -> ProcessInput {
        ProcessInput { files, parameters }
    }

    fn run(
        task: ImageTask,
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

    fn output_image(output: &super::ProcessOutput) -> DynamicImage {
        ::image::open(&output.files[0].path).expect("output should be a valid image")
    }

    fn fixture_pixels() -> RgbaImage {
        RgbaImage::from_fn(3, 2, |x, y| {
            let red = if x == 0 { 255 } else { 10 };
            let green = if y == 0 { 20 } else { 240 };
            Rgba([red, green, 30, 255])
        })
    }

    #[test]
    fn registers_exactly_ten_image_tasks() {
        let mut registry = TaskRegistry::new();
        super::register_processors(&mut registry, crate::config::DEFAULT_MAX_FILE_SIZE_BYTES)
            .expect("image tasks should register");

        assert_eq!(registry.len(), 10);
        assert_eq!(task_ids().len(), 10);
        assert_eq!(
            registry
                .get("image.remove_metadata")
                .expect("metadata task should be registered")
                .task_type(),
            "image.remove_metadata"
        );
    }

    #[test]
    fn compresses_a_png_without_changing_its_dimensions() {
        let workspace = TestWorkspace::new();
        let file = workspace.image("source.png", fixture_pixels());

        let output = run(
            ImageTask::Compress,
            &workspace,
            input(vec![file], json!({})),
        )
        .expect("compression should succeed");

        assert_eq!(output_image(&output).dimensions(), (3, 2));
    }

    #[test]
    fn resizes_with_aspect_ratio_contained_by_requested_bounds() {
        let workspace = TestWorkspace::new();
        let file = workspace.image("source.png", fixture_pixels());

        let output = run(
            ImageTask::Resize,
            &workspace,
            input(vec![file], json!({"width": 6, "height": 6})),
        )
        .expect("resize should succeed");

        assert_eq!(output_image(&output).dimensions(), (6, 4));
    }

    #[test]
    fn converts_png_to_webp() {
        let workspace = TestWorkspace::new();
        let file = workspace.image("source.png", fixture_pixels());

        let output = run(
            ImageTask::ConvertFormat,
            &workspace,
            input(vec![file], json!({"format": "webp"})),
        )
        .expect("format conversion should succeed");

        assert!(output.files[0].metadata.file_name.ends_with(".webp"));
        assert_eq!(output_image(&output).dimensions(), (3, 2));
    }

    #[test]
    fn converts_transparent_png_to_jpeg_with_a_white_default_background() {
        let workspace = TestWorkspace::new();
        let file = workspace.image(
            "transparent.png",
            RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 0])),
        );

        let output = run(
            ImageTask::ConvertFormat,
            &workspace,
            input(vec![file], json!({"format": "jpeg"})),
        )
        .expect("JPEG conversion should succeed");

        assert_eq!(
            output_image(&output).to_rgb8().get_pixel(0, 0),
            &Rgb([255, 255, 255])
        );
        assert_eq!(
            output.files[0].metadata.content_type.as_deref(),
            Some("image/jpeg")
        );
    }

    #[test]
    fn crops_to_the_requested_rectangle() {
        let workspace = TestWorkspace::new();
        let file = workspace.image("source.png", fixture_pixels());

        let output = run(
            ImageTask::Crop,
            &workspace,
            input(vec![file], json!({"x": 1, "y": 0, "width": 2, "height": 1})),
        )
        .expect("crop should succeed");

        assert_eq!(output_image(&output).dimensions(), (2, 1));
    }

    #[test]
    fn rotates_by_a_right_angle() {
        let workspace = TestWorkspace::new();
        let file = workspace.image("source.png", fixture_pixels());

        let output = run(
            ImageTask::Rotate,
            &workspace,
            input(vec![file], json!({"degrees": 90})),
        )
        .expect("rotation should succeed");

        assert_eq!(output_image(&output).dimensions(), (2, 3));
    }

    #[test]
    fn flips_horizontally() {
        let workspace = TestWorkspace::new();
        let file = workspace.image("source.png", fixture_pixels());

        let output = run(
            ImageTask::Flip,
            &workspace,
            input(vec![file], json!({"axis": "horizontal"})),
        )
        .expect("flip should succeed");

        let pixels = output_image(&output).to_rgb8();
        assert_eq!(pixels.get_pixel(0, 0), &Rgb([10, 20, 30]));
        assert_eq!(pixels.get_pixel(2, 0), &Rgb([255, 20, 30]));
    }

    #[test]
    fn composites_transparency_over_the_selected_background() {
        let workspace = TestWorkspace::new();
        let pixels = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 0]));
        let file = workspace.image("transparent.png", pixels);

        let output = run(
            ImageTask::BackgroundColor,
            &workspace,
            input(vec![file], json!({"color": "#123456"})),
        )
        .expect("background color should be applied");

        assert_eq!(
            output_image(&output).to_rgb8().get_pixel(0, 0),
            &Rgb([18, 52, 86])
        );
    }

    #[test]
    fn rejects_an_invalid_background_color() {
        let workspace = TestWorkspace::new();
        let file = workspace.image("source.png", fixture_pixels());

        let error = run(
            ImageTask::BackgroundColor,
            &workspace,
            input(vec![file], json!({"color": "#\u{20ac}abc"})),
        )
        .expect_err("invalid color should be rejected");

        assert!(matches!(error, AppError::InvalidParameters { .. }));
    }

    #[test]
    fn converts_image_to_grayscale() {
        let workspace = TestWorkspace::new();
        let file = workspace.image("source.png", fixture_pixels());

        let output = run(
            ImageTask::Grayscale,
            &workspace,
            input(vec![file], json!({})),
        )
        .expect("grayscale conversion should succeed");
        let pixel = output_image(&output).to_rgb8().get_pixel(0, 0).to_owned();

        assert_eq!(pixel[0], pixel[1]);
        assert_eq!(pixel[1], pixel[2]);
    }

    #[test]
    fn bulk_renames_images_with_a_safe_sequential_base_name() {
        let workspace = TestWorkspace::new();
        let first = workspace.image("first.png", fixture_pixels());
        let second = workspace.image("second.png", fixture_pixels());

        let output = run(
            ImageTask::BulkRename,
            &workspace,
            input(vec![first, second], json!({"base_name": "holiday"})),
        )
        .expect("bulk rename should succeed");

        assert_eq!(output.files.len(), 2);
        assert!(output.files[0]
            .metadata
            .file_name
            .ends_with("holiday-001.png"));
        assert!(output.files[1]
            .metadata
            .file_name
            .ends_with("holiday-002.png"));
    }

    #[test]
    fn removes_metadata_by_reencoding_the_image() {
        let workspace = TestWorkspace::new();
        let file = workspace.image("source.png", fixture_pixels());

        let output = run(
            ImageTask::RemoveMetadata,
            &workspace,
            input(vec![file], json!({})),
        )
        .expect("metadata removal should succeed");

        assert_eq!(output_image(&output).dimensions(), (3, 2));
    }

    #[test]
    fn rejects_an_image_outside_the_processing_workspace() {
        let workspace = TestWorkspace::new();
        let external_workspace = TestWorkspace::new();
        let outside = external_workspace.image("outside.png", fixture_pixels());

        let error = run(
            ImageTask::Compress,
            &workspace,
            input(vec![outside], json!({})),
        )
        .expect_err("outside image should be rejected");

        assert!(matches!(error, AppError::InvalidFileName { .. }));
    }

    #[test]
    fn rejects_oversized_images_before_decoding() {
        let workspace = TestWorkspace::new();
        let file = workspace.image("source.png", fixture_pixels());
        let error = execute_task(
            ImageTask::Compress,
            1,
            &workspace.context(ImageTask::Compress.id()),
            input(vec![file], json!({})),
        )
        .expect_err("oversized input should be rejected");

        assert!(matches!(error, AppError::FileTooLarge { max_bytes: 1, .. }));
    }

    #[tokio::test]
    async fn runs_a_registered_image_processor_through_the_shared_interface() {
        let workspace = TestWorkspace::new();
        let file = workspace.image("source.png", fixture_pixels());
        let mut registry = TaskRegistry::new();
        super::register_processors(&mut registry, crate::config::DEFAULT_MAX_FILE_SIZE_BYTES)
            .expect("image tasks should register");

        let processor = registry
            .get("image.grayscale")
            .expect("image task should be registered");
        let context = workspace.context("image-grayscale-test");
        let output = processor
            .process(&context, input(vec![file], json!({})))
            .await
            .expect("registered image processor should run");

        assert_eq!(output_image(&output).dimensions(), (3, 2));
    }

    #[test]
    fn rejects_a_zero_file_size_limit_at_registration() {
        let mut registry = TaskRegistry::new();
        let error = super::register_processors(&mut registry, 0)
            .expect_err("zero file-size limit should fail");

        assert!(matches!(error, AppError::Configuration { .. }));
        assert!(registry.is_empty());
    }
}
