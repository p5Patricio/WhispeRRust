use thiserror::Error;

/// Errors produced by the `wk-audio` crate.
#[derive(Debug, Error)]
pub enum AudioError {
    #[error("invalid audio configuration: {0}")]
    InvalidConfig(String),

    #[error("no audio input device available")]
    NoInputDevice,

    #[error("audio input device matching '{0}' not found")]
    DeviceNotFound(String),

    #[error("failed to query default input stream config: {0}")]
    DefaultConfig(String),

    #[error("unsupported device sample format: {0}")]
    UnsupportedSampleFormat(String),

    #[error("failed to build input stream: {0}")]
    StreamBuild(String),

    #[error("failed to start input stream: {0}")]
    StreamPlay(String),

    #[error("audio worker thread is unavailable")]
    WorkerUnavailable,
}

/// Crate result alias.
pub type Result<T> = std::result::Result<T, AudioError>;
