use std::fmt;
use std::process::ExitCode;

/// Specification exit-code contract (AFTERMATH.md §5):
/// 0 = success / passing check / verified replay
/// 1 = failing check
/// 2 = invalid input
/// 3 = incomplete evidence or unsupported replay
/// 4 = runner or storage errors
/// 130 = cancellation after cleanup
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppExitCode {
    Success = 0,
    CheckFailed = 1,
    InvalidInput = 2,
    IncompleteOrUnsupported = 3,
    RunnerOrStorage = 4,
    Cancelled = 130,
}

impl AppExitCode {
    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn to_exit_code(self) -> ExitCode {
        ExitCode::from(self as u8)
    }
}

#[derive(Debug)]
pub struct AppError {
    pub code: AppExitCode,
    pub message: String,
    pub hint: Option<String>,
}

impl AppError {
    pub fn invalid(msg: impl Into<String>) -> Self {
        Self {
            code: AppExitCode::InvalidInput,
            message: msg.into(),
            hint: None,
        }
    }

    pub fn unsupported(msg: impl Into<String>) -> Self {
        Self {
            code: AppExitCode::IncompleteOrUnsupported,
            message: msg.into(),
            hint: None,
        }
    }

    pub fn storage(msg: impl Into<String>) -> Self {
        Self {
            code: AppExitCode::RunnerOrStorage,
            message: msg.into(),
            hint: None,
        }
    }

    pub fn runner(msg: impl Into<String>) -> Self {
        Self {
            code: AppExitCode::RunnerOrStorage,
            message: msg.into(),
            hint: None,
        }
    }

    pub fn cancelled(msg: impl Into<String>) -> Self {
        Self {
            code: AppExitCode::Cancelled,
            message: msg.into(),
            hint: None,
        }
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)?;
        if let Some(hint) = &self.hint {
            write!(f, "\nHint: {hint}")?;
        }
        Ok(())
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        Self::storage(format!("I/O error: {err}"))
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        Self::storage(format!("SQLite error: {err}"))
    }
}

impl From<serde_json::Error> for AppError {
    fn from(err: serde_json::Error) -> Self {
        Self::storage(format!("JSON serialization error: {err}"))
    }
}

pub type AppResult<T> = Result<T, AppError>;
