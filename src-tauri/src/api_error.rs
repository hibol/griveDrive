//! The error the window receives from a command: a stable `kind` it can
//! translate or act on (for example "reconnect"), and a readable `message`.

use cloudsave_core::Error;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ApiError {
    /// `token_expired`, `rclone_missing` or `error`.
    pub kind: &'static str,
    pub message: String,
}

impl ApiError {
    pub fn new(message: impl Into<String>) -> Self {
        ApiError {
            kind: "error",
            message: message.into(),
        }
    }
}

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        let kind = match error {
            Error::TokenExpired => "token_expired",
            Error::RcloneNotFound | Error::RcloneTooOld { .. } | Error::RcloneUnusable { .. } => {
                "rclone_missing"
            }
            _ => "error",
        };
        ApiError {
            kind,
            message: error.to_string(),
        }
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

/// Run slow work (rclone, disk walks) off the thread that serves the window.
pub async fn blocking<T, F>(work: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, Error> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| ApiError::new(format!("internal error: {e}")))?
        .map_err(ApiError::from)
}
