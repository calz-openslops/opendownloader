use std::fmt;

/// Errors that can occur while probing or downloading.
#[derive(Debug)]
pub enum DownloadError {
    /// HTTP response had a non-success status. `retry_after_ms` parsed from `Retry-After` if present.
    Status { code: u16, retry_after_ms: Option<u64> },
    /// Transport-level error from reqwest (connect/reset/TLS/etc.).
    Request(String),
    /// Connection could not be established.
    Connect(String),
    /// Read stalled or timed out.
    Timeout,
    /// Body ended before the expected number of bytes.
    Truncated { got: u64, expected: u64 },
    /// Server ignored a `Range` request (returned 200 instead of 206) for a ranged chunk.
    RangeNotSupported,
    /// Filesystem error.
    Io(String),
    /// Final size did not match what the server promised.
    SizeMismatch { got: u64, expected: u64 },
    /// SHA-256 checksum did not match.
    Checksum,
    /// Download was canceled by the user.
    Canceled,
    /// Download was paused by the user.
    Paused,
    /// URL could not be parsed / unsupported scheme.
    Url(String),
}

impl fmt::Display for DownloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DownloadError::Status { code, .. } => write!(f, "server returned HTTP {code}"),
            DownloadError::Request(m) => write!(f, "request failed: {m}"),
            DownloadError::Connect(m) => write!(f, "connection failed: {m}"),
            DownloadError::Timeout => write!(f, "connection stalled / timed out"),
            DownloadError::Truncated { got, expected } => {
                write!(f, "connection closed early: got {got} of {expected} bytes")
            }
            DownloadError::RangeNotSupported => write!(f, "server does not support ranged requests"),
            DownloadError::Io(m) => write!(f, "i/o error: {m}"),
            DownloadError::SizeMismatch { got, expected } => {
                write!(f, "size mismatch: got {got} bytes, expected {expected}")
            }
            DownloadError::Checksum => write!(f, "checksum mismatch"),
            DownloadError::Canceled => write!(f, "canceled"),
            DownloadError::Paused => write!(f, "paused"),
            DownloadError::Url(m) => write!(f, "invalid url: {m}"),
        }
    }
}

impl std::error::Error for DownloadError {}

impl DownloadError {
    /// Whether retrying this error could plausibly succeed.
    pub fn retryable(&self) -> bool {
        match self {
            DownloadError::Status { code, .. } => is_retryable_status(*code),
            DownloadError::Request(_)
            | DownloadError::Connect(_)
            | DownloadError::Timeout
            | DownloadError::Truncated { .. } => true,
            // A size mismatch on an otherwise clean read usually means a truncated body; worth retrying.
            DownloadError::SizeMismatch { .. } => true,
            DownloadError::RangeNotSupported
            | DownloadError::Io(_)
            | DownloadError::Checksum
            | DownloadError::Canceled
            | DownloadError::Paused
            | DownloadError::Url(_) => false,
        }
    }

    /// Suggested extra delay from the server (e.g. `Retry-After`), in milliseconds.
    pub fn retry_after_ms(&self) -> Option<u64> {
        match self {
            DownloadError::Status { retry_after_ms, .. } => *retry_after_ms,
            _ => None,
        }
    }
}

/// HTTP statuses that are worth retrying.
pub fn is_retryable_status(code: u16) -> bool {
    matches!(code, 408 | 425 | 429 | 500 | 502 | 503 | 504)
}

pub fn map_reqwest_error(e: reqwest::Error) -> DownloadError {
    if e.is_timeout() {
        DownloadError::Timeout
    } else if e.is_connect() {
        DownloadError::Connect(e.to_string())
    } else if let Some(status) = e.status() {
        DownloadError::Status { code: status.as_u16(), retry_after_ms: None }
    } else {
        DownloadError::Request(e.to_string())
    }
}
