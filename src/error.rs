//! Crate-wide error type and result alias.

/// Convenience alias for results produced by this crate.
pub type Result<T> = std::result::Result<T, EucliRunError>;

/// All failure modes surfaced by `eucli-run`.
#[derive(Debug, thiserror::Error)]
pub enum EucliRunError {
    #[error("invalid repository id: {0}")]
    InvalidRepoId(String),
    #[error("repository path must be absolute: {0}")]
    PathNotAbsolute(String),
    #[error("repository directory does not exist: {0}")]
    RepoDirNotFound(String),
    #[error("repository not registered: {0}")]
    RepoNotRegistered(String),
    #[error("action manifest not found for repository: {0}")]
    ManifestNotFound(String),
    #[error("invalid action manifest ({path}): {message}")]
    InvalidManifest { path: String, message: String },
    #[error("invalid registry file ({path}): {message}")]
    InvalidRegistry { path: String, message: String },
    #[error("action not defined: {action} (available: {available})")]
    ActionNotFound { action: String, available: String },
    #[error("action command is empty: {0}")]
    EmptyActionCommand(String),
    #[error("failed to execute action: {0}")]
    ExecutionFailed(String),
    #[error("cannot determine executable directory for portable registry")]
    ExeDirNotFound,
    #[error("io error ({context}): {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },
}
