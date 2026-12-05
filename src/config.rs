use std::{
    env,
    net::{AddrParseError, SocketAddr},
};

use crate::error::AppError;

const DEFAULT_BIND_ADDR: &str = "127.0.0.1:3000";
const BIND_ADDR_ENV: &str = "FILEWORK_BIND_ADDR";
pub const DEFAULT_MAX_FILE_SIZE_BYTES: u64 = 50 * 1024 * 1024;
const MAX_FILE_SIZE_ENV: &str = "FILEWORK_MAX_FILE_SIZE_BYTES";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppConfig {
    pub bind_addr: SocketAddr,
    pub max_file_size_bytes: u64,
}

impl AppConfig {
    pub fn from_env() -> Result<Self, AppError> {
        let bind_addr = match env::var(BIND_ADDR_ENV) {
            Ok(value) => parse_bind_addr(&value)?,
            Err(env::VarError::NotPresent) => parse_bind_addr(DEFAULT_BIND_ADDR)?,
            Err(error @ env::VarError::NotUnicode(_)) => {
                return Err(AppError::Configuration {
                    detail: error.to_string(),
                });
            }
        };
        let max_file_size_bytes = match env::var(MAX_FILE_SIZE_ENV) {
            Ok(value) => parse_max_file_size(&value)?,
            Err(env::VarError::NotPresent) => DEFAULT_MAX_FILE_SIZE_BYTES,
            Err(error @ env::VarError::NotUnicode(_)) => {
                return Err(AppError::Configuration {
                    detail: error.to_string(),
                });
            }
        };

        Ok(Self {
            bind_addr,
            max_file_size_bytes,
        })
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
        parse_bind_addr, parse_max_file_size, DEFAULT_BIND_ADDR, DEFAULT_MAX_FILE_SIZE_BYTES,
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
}
