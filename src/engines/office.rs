use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

use zip::ZipArchive;

use crate::error::AppError;

mod pptx_merge;

pub(crate) use pptx_merge::merge_presentations;

pub(crate) const MAX_OFFICE_PACKAGE_BYTES: u64 = 256 * 1024 * 1024;
pub(crate) const MAX_OFFICE_PACKAGE_ENTRIES: usize = 20_000;
pub(crate) const MAX_OFFICE_OUTPUT_BYTES: u64 = 100 * 1024 * 1024;
const LIBREOFFICE_TIMEOUT: Duration = Duration::from_secs(120);

pub(crate) struct TempDirectory {
    path: PathBuf,
}

impl TempDirectory {
    pub(crate) fn new(task_id: &str) -> Result<Self, AppError> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let safe_task_id = task_id
            .chars()
            .filter(|character| character.is_ascii_alphanumeric() || *character == '-')
            .take(48)
            .collect::<String>();
        for _ in 0..100 {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "filework-{safe_task_id}-{}-{id}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(processing_error(task_id, error)),
            }
        }
        Err(processing_error(
            task_id,
            "could not allocate a unique temporary directory",
        ))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub(crate) struct ConvertedFile {
    _directory: TempDirectory,
    pub(crate) path: PathBuf,
}

pub(crate) fn convert_with_libreoffice(
    task_id: &str,
    input_path: &Path,
    extension: &str,
    filter: &str,
) -> Result<ConvertedFile, AppError> {
    let executable = libreoffice_executable(task_id)?;
    let directory = TempDirectory::new(task_id)?;
    let output_directory = directory.path().join("output");
    let profile_directory = directory.path().join("profile");
    fs::create_dir(&output_directory).map_err(|error| processing_error(task_id, error))?;
    fs::create_dir(&profile_directory).map_err(|error| processing_error(task_id, error))?;

    let profile_uri = file_uri(&profile_directory);
    let conversion = format!("{extension}:{filter}");
    let mut command = Command::new(executable);
    command
        .arg("--headless")
        .arg("--nologo")
        .arg("--nodefault")
        .arg("--nolockcheck")
        .arg("--norestore")
        .arg(format!("-env:UserInstallation={profile_uri}"))
        .arg("--convert-to")
        .arg(conversion)
        .arg("--outdir")
        .arg(&output_directory)
        .arg(input_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    let mut child = command
        .spawn()
        .map_err(|error| processing_error(task_id, error))?;
    wait_with_timeout(task_id, &mut child)?;

    let input_stem = input_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| processing_error(task_id, "input filename is not valid UTF-8"))?;
    let path = output_directory.join(format!("{input_stem}.{extension}"));
    let metadata = fs::metadata(&path).map_err(|error| {
        processing_error(
            task_id,
            format!("LibreOffice did not create the expected output: {error}"),
        )
    })?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(processing_error(
            task_id,
            "LibreOffice created an empty or invalid output file",
        ));
    }
    if metadata.len() > MAX_OFFICE_OUTPUT_BYTES {
        return Err(AppError::FileTooLarge {
            size_bytes: metadata.len(),
            max_bytes: MAX_OFFICE_OUTPUT_BYTES,
        });
    }
    Ok(ConvertedFile {
        _directory: directory,
        path,
    })
}

fn libreoffice_executable(task_id: &str) -> Result<PathBuf, AppError> {
    #[cfg(windows)]
    let candidates = ["soffice.com", "soffice.exe"];
    #[cfg(not(windows))]
    let candidates = ["soffice"];

    let mut last_error = None;
    for candidate in candidates {
        match Command::new(candidate).arg("--version").output() {
            Ok(output) if output.status.success() => return Ok(PathBuf::from(candidate)),
            Ok(_) => return Ok(PathBuf::from(candidate)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                last_error = Some(error);
            }
            Err(error) => return Err(processing_error(task_id, error)),
        }
    }

    #[cfg(windows)]
    {
        if let Some(program_files) = std::env::var_os("ProgramFiles") {
            let candidate = PathBuf::from(program_files)
                .join("LibreOffice")
                .join("program")
                .join("soffice.com");
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }

    let detail = last_error
        .map(|error| error.to_string())
        .unwrap_or_else(|| "executable was not found".to_owned());
    Err(processing_error(
        task_id,
        format!("LibreOffice (soffice) is required but unavailable: {detail}"),
    ))
}

fn wait_with_timeout(task_id: &str, child: &mut Child) -> Result<(), AppError> {
    let deadline = Instant::now() + LIBREOFFICE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                return Err(processing_error(
                    task_id,
                    format!("LibreOffice exited with status {status}"),
                ))
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(100)),
            Ok(None) => {
                child
                    .kill()
                    .map_err(|error| processing_error(task_id, error))?;
                let _ = child.wait();
                return Err(processing_error(
                    task_id,
                    "LibreOffice conversion exceeded the 120 second limit",
                ));
            }
            Err(error) => return Err(processing_error(task_id, error)),
        }
    }
}

fn file_uri(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    let mut encoded = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b':' | b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    if cfg!(windows) {
        format!("file:///{encoded}")
    } else {
        format!("file://{encoded}")
    }
}

pub(crate) fn validate_package(
    task_id: &str,
    path: &Path,
    required_entry: &str,
) -> Result<(), AppError> {
    let file = File::open(path).map_err(|error| processing_error(task_id, error))?;
    let mut archive = ZipArchive::new(file).map_err(|error| processing_error(task_id, error))?;
    if archive.len() > MAX_OFFICE_PACKAGE_ENTRIES {
        return Err(processing_error(
            task_id,
            "Office package contains too many entries",
        ));
    }
    let mut total_size = 0u64;
    let mut contains_required_entry = false;
    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .map_err(|error| processing_error(task_id, error))?;
        if file.is_dir() {
            continue;
        }
        if file.enclosed_name().is_none() {
            return Err(processing_error(
                task_id,
                "Office package contains an unsafe entry path",
            ));
        }
        total_size = total_size
            .checked_add(file.size())
            .filter(|size| *size <= MAX_OFFICE_PACKAGE_BYTES)
            .ok_or_else(|| {
                processing_error(task_id, "Office package exceeds the expanded size limit")
            })?;
        contains_required_entry |= file
            .name()
            .map_err(|error| processing_error(task_id, error))?
            == required_entry;
    }
    if !contains_required_entry {
        return Err(processing_error(
            task_id,
            format!("Office package is missing {required_entry}"),
        ));
    }
    Ok(())
}

pub(crate) fn processing_error(task_id: &str, error: impl std::fmt::Display) -> AppError {
    AppError::Processing {
        task_type: task_id.to_owned(),
        detail: error.to_string(),
    }
}
