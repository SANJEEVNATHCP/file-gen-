pub mod calculator;
pub mod files;
pub mod metadata;
pub mod preview;
pub mod results;
pub mod tasks;
pub mod upload;

use axum::{
    extract::multipart::Field,
    http::{header, HeaderMap},
};
use tokio::{fs::File, io::AsyncWriteExt};

use crate::{
    engines::spreadsheet_calculator::InputFormat,
    file_store::FileStore,
    http::errors::{ApiError, ApiResult},
    validation::{extension_from_file_name, FileFormat},
};

pub(crate) fn validate_id(id: &str) -> ApiResult<()> {
    if FileStore::is_valid_id(id) {
        Ok(())
    } else {
        Err(ApiError::bad_request("identifier is invalid"))
    }
}

pub(crate) fn validate_upload_name(file_name: &str) -> ApiResult<(String, String)> {
    let file_name = file_name.trim();
    if file_name.is_empty()
        || file_name == "."
        || file_name == ".."
        || file_name.len() > 255
        || file_name
            .chars()
            .any(|character| matches!(character, '/' | '\\' | ':' | '"' | '*' | '?' | '|'))
        || file_name.chars().any(char::is_control)
    {
        return Err(ApiError::bad_request("file name is invalid"));
    }
    let extension = extension_from_file_name(file_name)
        .ok_or_else(|| ApiError::unsupported_format(""))?
        .to_ascii_lowercase();
    Ok((file_name.to_owned(), extension))
}

pub(crate) fn allowed_format(extension: &str) -> ApiResult<FileFormat> {
    FileFormat::from_extension(extension).ok_or_else(|| ApiError::unsupported_format(extension))
}

pub(crate) fn input_format(format: FileFormat) -> Option<InputFormat> {
    match format {
        FileFormat::Csv => Some(InputFormat::Csv),
        FileFormat::Xls => Some(InputFormat::Xls),
        FileFormat::Xlsx => Some(InputFormat::Xlsx),
        _ => None,
    }
}

pub(crate) fn content_type_for(extension: &str) -> String {
    FileFormat::from_extension(extension)
        .map(FileFormat::content_type)
        .unwrap_or("application/octet-stream")
        .to_owned()
}

pub(crate) fn safe_output_name(file_name: &str) -> String {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or("output");
    let filtered = base
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
        })
        .take(120)
        .collect::<String>();
    if filtered.is_empty() || filtered == "." || filtered == ".." {
        "output".to_owned()
    } else {
        filtered
    }
}

pub(crate) async fn stream_field(
    field: &mut Field<'_>,
    output: &mut File,
    max_bytes: u64,
) -> ApiResult<u64> {
    let mut size_bytes = 0u64;
    while let Some(chunk) = field
        .chunk()
        .await
        .map_err(|_| ApiError::bad_request("multipart stream could not be read"))?
    {
        size_bytes = size_bytes
            .checked_add(chunk.len() as u64)
            .ok_or_else(ApiError::too_large)?;
        if size_bytes > max_bytes {
            return Err(ApiError::too_large());
        }
        output
            .write_all(&chunk)
            .await
            .map_err(|_| ApiError::internal())?;
    }
    output.flush().await.map_err(|_| ApiError::internal())?;
    Ok(size_bytes)
}

pub(crate) const SESSION_COOKIE_NAME: &str = "fileflow_sid";
pub(crate) const SESSION_HEADER_NAME: &str = "x-fileflow-session";

fn is_valid_session_token(token: &str) -> bool {
    token.len() >= 16
        && token.len() <= 128
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub(crate) fn extract_owner_id(headers: &HeaderMap) -> Option<String> {
    if let Some(value) = headers
        .get(SESSION_HEADER_NAME)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| is_valid_session_token(v))
    {
        return Some(value.to_owned());
    }
    let cookie_header = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in cookie_header.split(';') {
        let mut kv = part.trim().splitn(2, '=');
        let name = kv.next()?.trim();
        let val = kv.next()?.trim();
        if name == SESSION_COOKIE_NAME && is_valid_session_token(val) {
            return Some(val.to_owned());
        }
    }
    None
}

pub(crate) fn verify_owner(stored_owner: Option<&str>, req_owner: Option<&str>) -> ApiResult<()> {
    match stored_owner {
        Some(expected) => {
            if req_owner == Some(expected) {
                Ok(())
            } else {
                Err(ApiError::forbidden(
                    "you do not have permission to access this resource",
                ))
            }
        }
        None => Ok(()),
    }
}
