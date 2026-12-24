use std::fmt;

#[derive(Debug)]
pub enum AppError {
    ParseError(String),
    Io(String),
    UnsupportedPlatform(String),
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::ParseError(msg) => write!(f, "failed to parse: {msg}"),
            AppError::Io(msg) => write!(f, "io error: {msg}"),
            AppError::UnsupportedPlatform(url) => write!(f, "unsupported platform: {url}"),
        }
    }
}

impl std::error::Error for AppError {}
