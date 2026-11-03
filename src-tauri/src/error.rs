use serde::Serialize;
use specta::Type;

/// Error returned to the frontend from every command.
///
/// Module errors convert into this at the command boundary. Messages must never
/// contain secret values.
#[derive(Debug, thiserror::Error, Serialize, Type)]
#[serde(tag = "kind", content = "message", rename_all = "camelCase")]
pub enum AppError {
    #[error("database error: {0}")]
    Database(String),
    #[error("io error: {0}")]
    Io(String),
    /// Bad input from the user; the message is shown as is.
    #[error("{0}")]
    Invalid(String),
    #[error("not found: {0}")]
    NotFound(String),
    /// A file changed on disk since it was opened; reload before saving.
    #[error("{0}")]
    Conflict(String),
    /// Run form inputs that don't fit the tool, keyed by input name.
    #[error("some inputs aren't valid")]
    InvalidInputs(std::collections::BTreeMap<String, String>),
}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        AppError::Database(err.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        AppError::Io(err.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
