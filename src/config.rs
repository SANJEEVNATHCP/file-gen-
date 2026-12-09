use std::{
    env,
    net::{AddrParseError, SocketAddr},
    path::PathBuf,
};

use crate::error::AppError;

const DEFAULT_BIND_ADDR: &str = "127.0.0.1:3000";
const BIND_ADDR_ENV: &str = "FILEWORK_BIND_ADDR";
const PORT_ENV: &str = "PORT";
pub const DEFAULT_MAX_FILE_SIZE_BYTES: u64 = 50 * 1024 * 1024;
const MAX_FILE_SIZE_ENV: &str = "FILEWORK_MAX_FILE_SIZE_BYTES";
const CORS_ORIGIN_ENV: &str = "FILEWORK_CORS_ALLOWED_ORIGIN";
const DEV_CORS_ORIGIN_ENV: &str = "FILEWORK_DEV_CORS_ORIGIN";
const MAX_CONCURRENT_TASKS_ENV: &str = "FILEWORK_MAX_CONCURRENT_TASKS";
const TASK_TIMEOUT_SECONDS_ENV: &str = "FILEWORK_TASK_TIMEOUT_SECONDS";
const SPREADSHEET_CONCURRENCY_ENV: &str = "FILEWORK_SPREADSHEET_CONCURRENCY";
const STORAGE_ROOT_ENV: &str = "FILEWORK_STORAGE_ROOT";
const ARTIFACT_TTL_SECONDS_ENV: &str = "FILEWORK_ARTIFACT_TTL_SECONDS";
const CLEANUP_INTERVAL_SECONDS_ENV: &str = "FILEWORK_CLEANUP_INTERVAL_SECONDS";
const BLOB_TOKEN_ENV: &str = "BLOB_READ_WRITE_TOKEN";
const BLOB_API_BASE_ENV: &str = "FILEWORK_BLOB_API_BASE";
const CRON_SECRET_ENV: &str = "CRON_SECRET";

const DEFAULT_MAX_CONCURRENT_TASKS: usize = 4;
const DEFAULT_TASK_TIMEOUT_SECONDS: u64 = 300;
const DEFAULT_VERCEL_TASK_TIMEOUT_SECONDS: u64 = 45;
const MAX_VERCEL_TASK_TIMEOUT_SECONDS: u64 = 50;
const MAX_VERCEL_FILE_SIZE_BYTES: u64 = 4 * 1024 * 1024;
const DEFAULT_SPREADSHEET_CONCURRENCY: usize = 2;
const DEFAULT_ARTIFACT_TTL_SECONDS: u64 = 1800;
const DEFAULT_CLEANUP_INTERVAL_SECONDS: u64 = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub bind_addr: SocketAddr,
    pub max_file_size_bytes: u64,
    pub allowed_origin: Option<String>,
    pub dev_allowed_origin: Option<String>,
    pub max_concurrent_tasks: usize,
    pub task_timeout_seconds: u64,
    pub spreadsheet_concurrency: usize,
    pub storage_root: Option<PathBuf>,
    pub artifact_ttl_seconds: u64,
    pub cleanup_interval_seconds: u64,
    pub blob_token: Option<String>,
    pub blob_api_base: Option<String>,
    pub cron_secret: Option<String>,
}

impl AppConfig {
    pub fn from_env() -> Result<Self, AppError> {
        let bind_addr = match env::var(BIND_ADDR_ENV) {
            Ok(value) => parse_bind_addr(&value)?,
            Err(env::VarError::NotPresent) => match env::var(PORT_ENV) {
                Ok(port_str) => {
                    let port: u16 =
                        port_str
                            .trim()
                            .parse()
                            .map_err(|_| AppError::Configuration {
                                detail: format!("{PORT_ENV} must be a valid TCP port (1-65535)"),
                            })?;
                    if port == 0 {
                        return Err(AppError::Configuration {
                            detail: format!("{PORT_ENV} must be greater than zero"),
                        });
                    }
                    parse_bind_addr(&format!("0.0.0.0:{port}"))?
                }
                Err(env::VarError::NotPresent) => parse_bind_addr(DEFAULT_BIND_ADDR)?,
                Err(error @ env::VarError::NotUnicode(_)) => {
                    return Err(AppError::Configuration {
                        detail: error.to_string(),
                    });
                }
            },
            Err(error @ env::VarError::NotUnicode(_)) => {
                return Err(AppError::Configuration {
                    detail: error.to_string(),
                });
            }
        };
        let configured_max_file_size_bytes = match env::var(MAX_FILE_SIZE_ENV) {
            Ok(value) => parse_max_file_size(&value)?,
            Err(env::VarError::NotPresent) => DEFAULT_MAX_FILE_SIZE_BYTES,
            Err(error @ env::VarError::NotUnicode(_)) => {
                return Err(AppError::Configuration {
                    detail: error.to_string(),
                });
            }
        };
        let allowed_origin = match env::var(CORS_ORIGIN_ENV) {
            Ok(value) => {
                let value = value.trim().to_owned();
                if value.is_empty() || value == "*" || value.contains(',') {
                    return Err(AppError::Configuration {
                        detail: format!(
                            "{CORS_ORIGIN_ENV} must be one explicit origin, or be unset"
                        ),
                    });
                }
                Some(value)
            }
            Err(env::VarError::NotPresent) => None,
            Err(error @ env::VarError::NotUnicode(_)) => {
                return Err(AppError::Configuration {
                    detail: error.to_string(),
                });
            }
        };
        let dev_allowed_origin = match env::var(DEV_CORS_ORIGIN_ENV) {
            Ok(value) => {
                let value = value.trim().to_owned();
                if value.is_empty() || value == "*" || value.contains(',') {
                    return Err(AppError::Configuration {
                        detail: format!(
                            "{DEV_CORS_ORIGIN_ENV} must be one explicit origin, or be unset"
                        ),
                    });
                }
                Some(value)
            }
            Err(env::VarError::NotPresent) => None,
            Err(error @ env::VarError::NotUnicode(_)) => {
                return Err(AppError::Configuration {
                    detail: error.to_string(),
                });
            }
        };
        let max_concurrent_tasks =
            parse_positive_usize(MAX_CONCURRENT_TASKS_ENV, DEFAULT_MAX_CONCURRENT_TASKS)?;
        let on_vercel = is_vercel_runtime();
        let max_file_size_bytes =
            resolve_max_file_size_bytes(configured_max_file_size_bytes, on_vercel);
        let default_timeout = if on_vercel {
            DEFAULT_VERCEL_TASK_TIMEOUT_SECONDS
        } else {
            DEFAULT_TASK_TIMEOUT_SECONDS
        };
        let raw_timeout = parse_positive_u64(TASK_TIMEOUT_SECONDS_ENV, default_timeout)?;
        let task_timeout_seconds = resolve_task_timeout_seconds(raw_timeout, on_vercel);
        let spreadsheet_concurrency =
            parse_positive_usize(SPREADSHEET_CONCURRENCY_ENV, DEFAULT_SPREADSHEET_CONCURRENCY)?;
        let storage_root = match env::var(STORAGE_ROOT_ENV) {
            Ok(value) => {
                let trimmed = value.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(PathBuf::from(trimmed))
                }
            }
            Err(env::VarError::NotPresent) => None,
            Err(error @ env::VarError::NotUnicode(_)) => {
                return Err(AppError::Configuration {
                    detail: error.to_string(),
                });
            }
        };
        let artifact_ttl_seconds =
            parse_positive_u64(ARTIFACT_TTL_SECONDS_ENV, DEFAULT_ARTIFACT_TTL_SECONDS)?;
        let cleanup_interval_seconds = parse_positive_u64(
            CLEANUP_INTERVAL_SECONDS_ENV,
            DEFAULT_CLEANUP_INTERVAL_SECONDS,
        )?;
        let blob_token = optional_non_empty_env(BLOB_TOKEN_ENV)?;
        let blob_api_base = optional_non_empty_env(BLOB_API_BASE_ENV)?;
        let cron_secret = optional_non_empty_env(CRON_SECRET_ENV)?;

        Ok(Self {
            bind_addr,
            max_file_size_bytes,
            allowed_origin,
            dev_allowed_origin,
            max_concurrent_tasks,
            task_timeout_seconds,
            spreadsheet_concurrency,
            storage_root,
            artifact_ttl_seconds,
            cleanup_interval_seconds,
            blob_token,
            blob_api_base,
            cron_secret,
        })
    }
}

pub fn is_vercel_runtime() -> bool {
    env::var("VERCEL").is_ok() || env::var("VERCEL_ENV").is_ok()
}

pub fn resolve_max_file_size_bytes(configured: u64, on_vercel: bool) -> u64 {
    if on_vercel {
        configured.min(MAX_VERCEL_FILE_SIZE_BYTES)
    } else {
        configured
    }
}

pub fn resolve_task_timeout_seconds(configured: u64, on_vercel: bool) -> u64 {
    if on_vercel {
        configured.clamp(1, MAX_VERCEL_TASK_TIMEOUT_SECONDS)
    } else {
        configured
    }
}

fn parse_positive(value: &str, name: &str) -> Result<u64, AppError> {
    value
        .parse::<u64>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| AppError::Configuration {
            detail: format!("{name} must be a positive integer"),
        })
}

fn parse_positive_usize(name: &str, default: usize) -> Result<usize, AppError> {
    match env::var(name) {
        Ok(value) => value
            .parse::<usize>()
            .ok()
            .filter(|value| *value > 0)
            .ok_or_else(|| AppError::Configuration {
                detail: format!("{name} must be a positive integer"),
            }),
        Err(env::VarError::NotPresent) => Ok(default),
        Err(error @ env::VarError::NotUnicode(_)) => Err(AppError::Configuration {
            detail: error.to_string(),
        }),
    }
}

fn parse_positive_u64(name: &str, default: u64) -> Result<u64, AppError> {
    match env::var(name) {
        Ok(value) => {
            let value = parse_positive(&value, name)?;
            Ok(value)
        }
        Err(env::VarError::NotPresent) => Ok(default),
        Err(error @ env::VarError::NotUnicode(_)) => Err(AppError::Configuration {
            detail: error.to_string(),
        }),
    }
}

fn optional_non_empty_env(name: &str) -> Result<Option<String>, AppError> {
    match env::var(name) {
        Ok(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_owned()))
            }
        }
        Err(env::VarError::NotPresent) => Ok(None),
        Err(error @ env::VarError::NotUnicode(_)) => Err(AppError::Configuration {
            detail: error.to_string(),
        }),
    }
}

fn parse_bind_addr(value: &str) -> Result<SocketAddr, AppError> {
    value
        .parse()
        .map_err(|error: AddrParseError| AppError::Configuration {
            detail: format!("invalid {BIND_ADDR_ENV}: {error}"),
        })
}

fn parse_max_file_size(value: &str) -> Result<u64, AppError> {
    let max_file_size_bytes = value
        .parse::<u64>()
        .map_err(|error| AppError::Configuration {
            detail: format!("invalid {MAX_FILE_SIZE_ENV}: {error}"),
        })?;

    if max_file_size_bytes == 0 {
        return Err(AppError::Configuration {
            detail: format!("{MAX_FILE_SIZE_ENV} must be greater than zero"),
        });
    }

    Ok(max_file_size_bytes)
}

#[cfg(test)]
mod tests {
    use super::{
        parse_bind_addr, parse_max_file_size, resolve_max_file_size_bytes, DEFAULT_BIND_ADDR,
        DEFAULT_MAX_FILE_SIZE_BYTES,
    };
    use crate::error::AppError;
    use std::net::SocketAddr;

    #[test]
    fn parses_the_default_bind_address() {
        let address = parse_bind_addr(DEFAULT_BIND_ADDR).expect("default address should be valid");

        assert_eq!(
            address,
            "127.0.0.1:3000"
                .parse::<SocketAddr>()
                .expect("test address should be valid")
        );
    }

    #[test]
    fn rejects_an_invalid_bind_address() {
        let error = parse_bind_addr("not-an-address").expect_err("invalid address should fail");

        assert!(matches!(error, AppError::Configuration { .. }));
    }

    #[test]
    fn parses_a_positive_file_size_limit() {
        assert_eq!(parse_max_file_size("1024"), Ok(1024));
    }

    #[test]
    fn rejects_a_zero_file_size_limit() {
        assert!(matches!(
            parse_max_file_size("0"),
            Err(AppError::Configuration { .. })
        ));
    }

    #[test]
    fn has_a_nonzero_default_file_size_limit() {
        assert_eq!(DEFAULT_MAX_FILE_SIZE_BYTES, 50 * 1024 * 1024);
    }

    #[test]
    fn clamps_file_upload_size_under_vercel_function_body_limit() {
        assert_eq!(
            resolve_max_file_size_bytes(50 * 1024 * 1024, true),
            4 * 1024 * 1024
        );
        assert_eq!(
            resolve_max_file_size_bytes(2 * 1024 * 1024, true),
            2 * 1024 * 1024
        );
        assert_eq!(
            resolve_max_file_size_bytes(50 * 1024 * 1024, false),
            50 * 1024 * 1024
        );
    }

    #[test]
    fn clamps_task_timeout_safely_under_vercel_function_limit() {
        assert_eq!(super::resolve_task_timeout_seconds(300, true), 50);
        assert_eq!(super::resolve_task_timeout_seconds(45, true), 45);
        assert_eq!(super::resolve_task_timeout_seconds(300, false), 300);
    }
}
