use std::{
    fs::File,
    io::{BufRead, BufReader, Read},
    path::PathBuf,
    sync::Arc,
};

use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::Response,
    Json,
};
use quick_xml::{events::Event, Reader};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    engines::{pdf, spreadsheet_calculator},
    file_store::{created_at_unix, expires_at_unix, FileArtifact},
    http::{
        dto::{
            ApiResponse, ArchiveEntryDto, FileDto, FileInspectionDto, InspectQuery,
            PdfPageRenderQuery, PdfPageSummaryDto, PptxSlideSummaryDto, SuccessEnvelope,
            TextLineDto,
        },
        errors::{ApiError, ApiResult},
        state::AppState,
    },
    validation::{validate_file, FileFormat},
};

use super::{
    allowed_format, content_type_for, extract_owner_id, input_format, validate_id,
    validate_upload_name, verify_owner,
};

pub async fn get_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(file_id): Path<String>,
) -> ApiResult<ApiResponse<FileDto>> {
    validate_id(&file_id)?;
    let artifact = state
        .files
        .resolve_file_async(&file_id)
        .await
        .map_err(ApiError::from)?;
    verify_owner(
        artifact.owner_id.as_deref(),
        extract_owner_id(&headers).as_deref(),
    )?;
    Ok((
        axum::http::StatusCode::OK,
        Json(SuccessEnvelope::new(FileDto::from(&artifact), "file found")),
    ))
}

pub async fn delete_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(file_id): Path<String>,
) -> ApiResult<ApiResponse<Value>> {
    validate_id(&file_id)?;
    let artifact = state
        .files
        .resolve_file_async(&file_id)
        .await
        .map_err(ApiError::from)?;
    verify_owner(
        artifact.owner_id.as_deref(),
        extract_owner_id(&headers).as_deref(),
    )?;
    state
        .files
        .delete_file_async(&file_id)
        .await
        .map_err(ApiError::from)?;
    Ok((
        axum::http::StatusCode::OK,
        Json(SuccessEnvelope::new(json!({}), "file deleted")),
    ))
}

pub async fn inspect_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(file_id): Path<String>,
    Query(query): Query<InspectQuery>,
) -> ApiResult<ApiResponse<FileInspectionDto>> {
    validate_id(&file_id)?;
    let artifact = state
        .files
        .resolve_file_async(&file_id)
        .await
        .map_err(ApiError::from)?;
    verify_owner(
        artifact.owner_id.as_deref(),
        extract_owner_id(&headers).as_deref(),
    )?;
    let ext = artifact.extension.to_ascii_lowercase();
    let offset = query.offset.unwrap_or(0);
    let limit = query.limit.unwrap_or(50).clamp(1, 200);

    let mut dto = FileInspectionDto {
        file_id: artifact.id.clone(),
        file_name: artifact.file_name.clone(),
        extension: artifact.extension.clone(),
        size_bytes: artifact.size_bytes,
        kind: classify_kind(&ext),
        preview_url: None,
        page_count: None,
        pages: Vec::new(),
        width: None,
        height: None,
        worksheets: None,
        active_sheet: None,
        columns: Vec::new(),
        rows: Vec::new(),
        total_rows: None,
        total_columns: None,
        entry_count: None,
        entries: Vec::new(),
        line_count: None,
        lines: Vec::new(),
        paragraph_count: None,
        paragraphs: Vec::new(),
        slide_count: None,
        slides: Vec::new(),
    };

    match ext.as_str() {
        "pdf" => {
            let path = artifact.path.clone();
            let pages = tokio::task::spawn_blocking(move || pdf::inspect_pdf_pages(&path))
                .await
                .map_err(|_| ApiError::internal())?
                .map_err(ApiError::from)?;
            dto.page_count = Some(pages.len());
            dto.preview_url = Some(format!("/api/files/{file_id}/raw"));
            dto.pages = pages
                .into_iter()
                .take(200)
                .map(|(page_number, width_pt, height_pt)| PdfPageSummaryDto {
                    page_number,
                    width_pt,
                    height_pt,
                    thumbnail_url: format!("/api/files/{file_id}/pdf/page/{page_number}"),
                })
                .collect();
        }
        "png" | "jpg" | "jpeg" | "webp" | "gif" => {
            let path = artifact.path.clone();
            let (width, height) =
                tokio::task::spawn_blocking(move || image::image_dimensions(&path))
                    .await
                    .map_err(|_| ApiError::internal())?
                    .map_err(|error| ApiError::bad_request(&format!("invalid image: {error}")))?;
            dto.width = Some(width);
            dto.height = Some(height);
            dto.preview_url = Some(format!("/api/files/{file_id}/raw"));
        }
        "csv" | "xls" | "xlsx" => {
            let format = FileFormat::from_extension(&artifact.extension)
                .and_then(input_format)
                .ok_or_else(|| ApiError::unsupported_format(&artifact.extension))?;
            let worksheets = artifact
                .spreadsheet_metadata
                .as_ref()
                .map(|meta| meta.worksheets.clone());
            let active_sheet = query.sheet.clone().unwrap_or_else(|| {
                artifact
                    .spreadsheet_metadata
                    .as_ref()
                    .and_then(|meta| meta.worksheets.first())
                    .map(|ws| ws.name.clone())
                    .unwrap_or_else(|| "Sheet1".to_owned())
            });
            let page = spreadsheet_calculator::preview_file_with_search(
                artifact.path.clone(),
                format,
                active_sheet.clone(),
                query.has_headers.unwrap_or(true),
                offset,
                limit,
                None,
                Arc::clone(&state.spreadsheet_concurrency),
            )
            .await
            .map_err(ApiError::from)?;
            dto.worksheets = worksheets;
            dto.active_sheet = Some(active_sheet);
            dto.total_columns = Some(page.columns.len());
            dto.columns = page.columns;
            dto.rows = page.rows;
            dto.total_rows = Some(page.data_rows);
        }
        "zip" => {
            let path = artifact.path.clone();
            let (total, entries) = tokio::task::spawn_blocking(move || inspect_zip(&path))
                .await
                .map_err(|_| ApiError::internal())?
                .map_err(ApiError::from)?;
            dto.entry_count = Some(total);
            dto.entries = entries;
        }
        "txt" | "md" | "html" | "json" => {
            let path = artifact.path.clone();
            let (total, lines) =
                tokio::task::spawn_blocking(move || inspect_text(&path, offset, limit))
                    .await
                    .map_err(|_| ApiError::internal())?
                    .map_err(ApiError::from)?;
            dto.line_count = Some(total);
            dto.lines = lines;
        }
        "docx" => {
            let path = artifact.path.clone();
            let (count, paragraphs) = tokio::task::spawn_blocking(move || inspect_docx(&path))
                .await
                .map_err(|_| ApiError::internal())?
                .map_err(ApiError::from)?;
            dto.paragraph_count = Some(count);
            dto.paragraphs = paragraphs;
        }
        "pptx" => {
            let path = artifact.path.clone();
            let (count, slides) = tokio::task::spawn_blocking(move || inspect_pptx(&path))
                .await
                .map_err(|_| ApiError::internal())?
                .map_err(ApiError::from)?;
            dto.slide_count = Some(count);
            dto.slides = slides;
        }
        _ => {}
    }

    Ok((
        StatusCode::OK,
        Json(SuccessEnvelope::new(dto, "file inspected")),
    ))
}

pub async fn raw_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(file_id): Path<String>,
) -> ApiResult<Response> {
    validate_id(&file_id)?;
    let artifact = state
        .files
        .resolve_file_async(&file_id)
        .await
        .map_err(ApiError::from)?;
    verify_owner(
        artifact.owner_id.as_deref(),
        extract_owner_id(&headers).as_deref(),
    )?;
    let ext = artifact.extension.to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "pdf" | "txt" | "csv" | "md" | "json"
    ) {
        return Err(ApiError::unsupported_format(&artifact.extension));
    }
    let bytes = tokio::fs::read(&artifact.path)
        .await
        .map_err(|_| ApiError::internal())?;
    let content_type = content_type_for(&artifact.extension);
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = StatusCode::OK;
    if let Ok(value) = HeaderValue::from_str(&content_type) {
        response.headers_mut().insert(header::CONTENT_TYPE, value);
    }
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

pub async fn pdf_page_png(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((file_id, page)): Path<(String, usize)>,
    Query(query): Query<PdfPageRenderQuery>,
) -> ApiResult<Response> {
    validate_id(&file_id)?;
    let artifact = state
        .files
        .resolve_file_async(&file_id)
        .await
        .map_err(ApiError::from)?;
    verify_owner(
        artifact.owner_id.as_deref(),
        extract_owner_id(&headers).as_deref(),
    )?;
    if !artifact.extension.eq_ignore_ascii_case("pdf") {
        return Err(ApiError::unsupported_format(&artifact.extension));
    }
    let path = artifact.path.clone();
    let width = query.width.unwrap_or(360);
    let png = tokio::task::spawn_blocking(move || pdf::render_pdf_page_png(&path, page, width))
        .await
        .map_err(|_| ApiError::internal())?
        .map_err(ApiError::from)?;
    let mut response = Response::new(Body::from(png));
    *response.status_mut() = StatusCode::OK;
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=300"),
    );
    Ok(response)
}

fn classify_kind(ext: &str) -> &'static str {
    match ext {
        "pdf" => "pdf",
        "png" | "jpg" | "jpeg" | "webp" | "gif" => "image",
        "xls" | "xlsx" => "spreadsheet",
        "csv" => "csv",
        "docx" | "doc" => "word",
        "pptx" | "ppt" => "powerpoint",
        "zip" => "archive",
        "txt" | "md" | "html" | "json" => "text",
        _ => "other",
    }
}

fn inspect_zip(path: &PathBuf) -> Result<(usize, Vec<ArchiveEntryDto>), crate::error::AppError> {
    let file = File::open(path).map_err(|e| crate::error::AppError::Processing {
        task_type: "archive.inspect".to_owned(),
        detail: e.to_string(),
    })?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| crate::error::AppError::InvalidParameters {
            parameter: "file".to_owned(),
            detail: format!("invalid ZIP archive: {e}"),
        })?;
    let total = archive.len();
    let mut entries = Vec::with_capacity(total.min(500));
    for i in 0..total.min(500) {
        if let Ok(entry) = archive.by_index(i) {
            if let Ok(name) = entry.name() {
                entries.push(ArchiveEntryDto {
                    path: name.into_owned(),
                    is_dir: entry.is_dir(),
                    size_bytes: entry.size(),
                    compressed_bytes: entry.compressed_size(),
                });
            }
        }
    }
    Ok((total, entries))
}

fn inspect_text(
    path: &PathBuf,
    offset: usize,
    limit: usize,
) -> Result<(usize, Vec<TextLineDto>), crate::error::AppError> {
    let file = File::open(path).map_err(|e| crate::error::AppError::Processing {
        task_type: "text.inspect".to_owned(),
        detail: e.to_string(),
    })?;
    let reader = BufReader::new(file);
    let mut total = 0usize;
    let mut lines = Vec::new();
    for line in reader.lines() {
        let line = line.map_err(|e| crate::error::AppError::InvalidParameters {
            parameter: "file".to_owned(),
            detail: format!("file is not valid UTF-8 text: {e}"),
        })?;
        if total >= offset && lines.len() < limit {
            lines.push(TextLineDto {
                line_number: total + 1,
                text: truncate_chars(&line, 500),
            });
        }
        total += 1;
    }
    Ok((total, lines))
}

fn inspect_docx(path: &PathBuf) -> Result<(usize, Vec<String>), crate::error::AppError> {
    let file = File::open(path).map_err(|e| crate::error::AppError::Processing {
        task_type: "word.inspect".to_owned(),
        detail: e.to_string(),
    })?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| crate::error::AppError::InvalidParameters {
            parameter: "file".to_owned(),
            detail: format!("invalid DOCX file: {e}"),
        })?;
    let mut doc = archive.by_name("word/document.xml").map_err(|_| {
        crate::error::AppError::InvalidParameters {
            parameter: "file".to_owned(),
            detail: "DOCX is missing word/document.xml".to_owned(),
        }
    })?;
    let mut xml = String::new();
    doc.read_to_string(&mut xml)
        .map_err(|e| crate::error::AppError::Processing {
            task_type: "word.inspect".to_owned(),
            detail: e.to_string(),
        })?;
    let mut reader = Reader::from_str(&xml);
    let mut paragraphs = Vec::new();
    let mut in_paragraph = false;
    let mut current = String::new();
    let mut total = 0usize;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.name().as_ref() == b"w:p" => {
                in_paragraph = true;
                current.clear();
            }
            Ok(Event::End(e)) if e.name().as_ref() == b"w:p" => {
                if in_paragraph {
                    let trimmed = current.trim();
                    if !trimmed.is_empty() {
                        total += 1;
                        if paragraphs.len() < 100 {
                            paragraphs.push(truncate_chars(trimmed, 400));
                        }
                    }
                    in_paragraph = false;
                }
            }
            Ok(Event::Text(e)) if in_paragraph => {
                let text = String::from_utf8_lossy(e.as_ref());
                current.push_str(&text);
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    Ok((total, paragraphs))
}

fn inspect_pptx(
    path: &PathBuf,
) -> Result<(usize, Vec<PptxSlideSummaryDto>), crate::error::AppError> {
    let file = File::open(path).map_err(|e| crate::error::AppError::Processing {
        task_type: "powerpoint.inspect".to_owned(),
        detail: e.to_string(),
    })?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| crate::error::AppError::InvalidParameters {
            parameter: "file".to_owned(),
            detail: format!("invalid PPTX file: {e}"),
        })?;
    let mut slide_entries = Vec::new();
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            if let Ok(name_cow) = entry.name() {
                let name = name_cow.into_owned();
                if let Some(rest) = name.strip_prefix("ppt/slides/slide") {
                    if let Some(num_str) = rest.strip_suffix(".xml") {
                        if let Ok(num) = num_str.parse::<usize>() {
                            slide_entries.push((num, name));
                        }
                    }
                }
            }
        }
    }
    slide_entries.sort_by_key(|(num, _)| *num);
    let total = slide_entries.len();
    let mut slides = Vec::new();
    for (num, name) in slide_entries.into_iter().take(100) {
        let mut entry = match archive.by_name(&name) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let mut xml = String::new();
        if entry.read_to_string(&mut xml).is_err() {
            continue;
        }
        let mut reader = Reader::from_str(&xml);
        let mut parts = Vec::new();
        let mut in_text = false;
        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) if e.name().as_ref() == b"a:t" => in_text = true,
                Ok(Event::End(e)) if e.name().as_ref() == b"a:t" => in_text = false,
                Ok(Event::Text(e)) if in_text => {
                    let text = String::from_utf8_lossy(e.as_ref());
                    let t = text.trim();
                    if !t.is_empty() {
                        parts.push(t.to_owned());
                    }
                }
                Ok(Event::Eof) => break,
                Err(_) => break,
                _ => {}
            }
        }
        let title = parts
            .first()
            .map(|s| truncate_chars(s, 120))
            .unwrap_or_else(|| format!("Slide {num}"));
        let snippet = truncate_chars(&parts.join(" · "), 260);
        slides.push(PptxSlideSummaryDto {
            slide_number: num,
            title,
            snippet,
        });
    }
    Ok((total, slides))
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in text.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadAuthorizeRequest {
    pub file_name: String,
    pub size_bytes: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadCompleteRequest {
    pub file_id: String,
    pub authorization_token: String,
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub blob_url: Option<String>,
}

pub async fn upload_authorize(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<UploadAuthorizeRequest>,
) -> ApiResult<ApiResponse<Value>> {
    let (file_name, extension) = validate_upload_name(&payload.file_name)?;
    let _format = allowed_format(&extension)?;
    if payload.size_bytes == 0 {
        return Err(ApiError::invalid_file("uploaded file is empty"));
    }
    if payload.size_bytes > state.config.max_file_size_bytes {
        return Err(ApiError::too_large());
    }
    let (file_id, _path) = state.files.new_file_id_and_path(&extension)?;
    let owner_id = extract_owner_id(&headers);
    let auth = state
        .files
        .create_upload_authorization_async(
            file_id.clone(),
            file_name.clone(),
            extension.clone(),
            state.config.max_file_size_bytes,
            owner_id,
        )
        .await?;
    let pathname = format!("uploads/{file_id}.{extension}");
    Ok((
        StatusCode::OK,
        Json(SuccessEnvelope::new(
            json!({
                "fileId": file_id,
                "fileName": file_name,
                "pathname": pathname,
                "maxBytes": auth.max_bytes,
                "expiresAtUnix": auth.expires_at_unix,
                "authorizationToken": auth.auth_token,
                "directBlobSupported": state.files.has_blob(),
            }),
            "upload authorized",
        )),
    ))
}

pub async fn upload_complete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<UploadCompleteRequest>,
) -> ApiResult<ApiResponse<Value>> {
    validate_id(&payload.file_id)?;
    let owner_id = extract_owner_id(&headers);
    let auth = state
        .files
        .consume_upload_authorization_async(
            &payload.file_id,
            &payload.authorization_token,
            owner_id.as_deref(),
        )
        .await
        .map_err(|err| ApiError::forbidden(err.to_string()))?;

    if let Some(provided_name) = payload.file_name.as_deref() {
        let (clean_name, _) = validate_upload_name(provided_name)?;
        if clean_name != auth.file_name {
            return Err(ApiError::forbidden(
                "file name does not match upload authorization",
            ));
        }
    }

    let format = allowed_format(&auth.extension)?;
    let blob = state
        .files
        .blob_client()
        .ok_or_else(|| ApiError::bad_request("blob storage is not configured"))?;
    let expected_pathname = format!("uploads/{}.{}", auth.file_id, auth.extension);
    if let Some(provided_url) = payload.blob_url.as_deref() {
        blob.validate_blob_url(provided_url, Some(&expected_pathname))
            .map_err(|err| ApiError::forbidden(err.to_string()))?;
    }

    let item = blob
        .find_exact(&expected_pathname)
        .await?
        .ok_or_else(|| ApiError::not_found("authorized upload blob"))?;
    let bytes = blob.get_bytes(&item.url).await?;
    if bytes.is_empty() {
        let _ = blob.delete_urls(&[item.url]).await;
        return Err(ApiError::invalid_file("uploaded file is empty"));
    }
    if bytes.len() as u64 > auth.max_bytes {
        let _ = blob.delete_urls(&[item.url]).await;
        return Err(ApiError::too_large());
    }

    let path = state
        .files
        .root()
        .join("files")
        .join(format!("{}.{}", auth.file_id, auth.extension));
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|_| ApiError::internal())?;
    }
    tokio::fs::write(&path, &bytes)
        .await
        .map_err(|_| ApiError::internal())?;
    let validated = match validate_file(
        &path,
        &auth.file_name,
        &state.validation_policy(vec![format]),
    )
    .await
    {
        Ok(v) => v,
        Err(error) => {
            let _ = state.files.remove_file(&path);
            let _ = blob.delete_urls(&[item.url]).await;
            return Err(error.into());
        }
    };
    let spreadsheet_metadata = match input_format(validated.format) {
        Some(fmt) => match spreadsheet_calculator::inspect_file(
            path.clone(),
            fmt,
            true,
            Arc::clone(&state.spreadsheet_concurrency),
        )
        .await
        {
            Ok(m) => Some(m),
            Err(error) => {
                let _ = state.files.remove_file(&path);
                let _ = blob.delete_urls(&[item.url]).await;
                return Err(error.into());
            }
        },
        None => None,
    };

    let artifact = FileArtifact {
        id: auth.file_id.clone(),
        path: path.clone(),
        file_name: auth.file_name,
        extension: validated.format.extension().to_owned(),
        content_type: validated.format.content_type().to_owned(),
        size_bytes: validated.metadata.size_bytes,
        created_at_unix: created_at_unix(),
        expires_at_unix: expires_at_unix(),
        spreadsheet_metadata,
        owner_id: auth.owner_id,
    };
    state.files.insert_file(artifact)?;
    state
        .files
        .persist_file_to_blob(&auth.file_id)
        .await
        .map_err(ApiError::from)?;
    let stored = state.files.file(&auth.file_id).map_err(ApiError::from)?;
    Ok((
        StatusCode::CREATED,
        Json(SuccessEnvelope::new(
            json!({ "file": FileDto::from(&stored) }),
            "upload completed",
        )),
    ))
}

pub async fn cron_cleanup(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<ApiResponse<Value>> {
    let expected = state
        .config
        .cron_secret
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::unauthorized("cron secret is not configured"))?;
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim);
    let header_secret = headers
        .get("x-cron-secret")
        .and_then(|v| v.to_str().ok())
        .map(str::trim);
    let authorized = bearer == Some(expected) || header_secret == Some(expected);
    if !authorized {
        return Err(ApiError::unauthorized("invalid cron authorization"));
    }
    let report = state.files.cleanup_expired_async().await?;
    Ok((
        StatusCode::OK,
        Json(SuccessEnvelope::new(
            json!({
                "removedFiles": report.removed_files,
                "removedUploads": report.removed_uploads,
                "removedResults": report.removed_results,
                "removedJobDirs": report.removed_job_dirs,
            }),
            "cleanup completed",
        )),
    ))
}
