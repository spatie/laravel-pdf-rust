use std::process::ExitStatus;

/// Result of configuring, rendering, or delivering a PDF.
pub type Result<T> = std::result::Result<T, Error>;

/// Failures callers can handle without parsing renderer messages.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Invalid input or configuration, rejected before rendering where possible.
    #[error("invalid PDF input: {0}")]
    Invalid(String),
    /// An operation the selected driver cannot perform.
    #[error("driver does not support {0}")]
    Unsupported(&'static str),
    /// A renderer exceeded its configured deadline.
    #[error("PDF operation timed out")]
    Timeout,
    /// A renderer or extension failed. Messages must not contain credentials.
    #[error("PDF backend failed: {0}")]
    Backend(String),
    /// A remote renderer rejected the request. Response bodies are omitted.
    #[error("PDF service returned HTTP {0}")]
    HttpStatus(http::StatusCode),
    /// A renderer returned more bytes than allowed.
    #[error("PDF renderer exceeded the {limit}-byte response limit")]
    ResponseTooLarge {
        /// Maximum permitted output size in bytes.
        limit: u64,
    },
    /// A renderer returned data without the expected file signature.
    #[error("renderer returned non-{0} content")]
    InvalidOutput(&'static str),
    /// An external renderer exited unsuccessfully. Its stderr is not exposed.
    #[error("PDF process exited with {0}")]
    Process(ExitStatus),
    /// A blocking rendering task panicked or was cancelled.
    #[error("PDF rendering task failed: {0}")]
    Task(#[from] tokio::task::JoinError),
    /// A filesystem or stream operation failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// Renderer settings or a queued payload could not be serialized.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// A framework view, disk, cache, or queue operation failed.
    #[error("framework operation failed: {0}")]
    Framework(laravel::Error),
    /// PDF parsing, encryption, decryption, or serialization failed.
    #[error(transparent)]
    Pdf(#[from] lopdf::Error),
}

// The framework error deliberately does not implement std::error::Error.
impl From<laravel::Error> for Error {
    fn from(error: laravel::Error) -> Self {
        Self::Framework(error)
    }
}
