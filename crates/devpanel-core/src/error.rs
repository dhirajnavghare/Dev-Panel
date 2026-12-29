use std::path::PathBuf;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, DevPanelError>;

#[derive(Debug, Error)]
pub enum DevPanelError {
    #[error("I/O error at {path}: {source}")]
    IoPath {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Configuration corruption in {path}: {message} (backup saved to {backup:?})")]
    ConfigCorrupt {
        path: PathBuf,
        message: String,
        backup: Option<PathBuf>,
    },

    #[error("Unsupported schema version {found} (max supported: {max_supported}) in {path}")]
    UnsupportedSchemaVersion {
        path: PathBuf,
        found: u32,
        max_supported: u32,
    },

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Security policy violation: {0}")]
    Security(String),

    #[error("Command approval required for '{name}' ({fingerprint})")]
    ApprovalRequired { name: String, fingerprint: String },

    #[error("Destructive or privileged command blocked: {0}")]
    CommandBlocked(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Already exists: {0}")]
    AlreadyExists(String),

    #[error("Process error: {0}")]
    Process(String),

    #[error("PID ownership mismatch for pid {pid}: {reason}")]
    PidOwnershipMismatch { pid: u32, reason: String },

    #[error("Dependency cycle detected: {}", .0.join(" -> "))]
    DependencyCycle(Vec<String>),

    #[error("Dependency failed: service '{service}' blocked by '{dependency}' ({reason})")]
    DependencyBlocked {
        service: String,
        dependency: String,
        reason: String,
    },

    #[error("Port {port} is already in use by {owner}")]
    PortConflict { port: u16, owner: String },

    #[error("Consent required: {0}")]
    ConsentRequired(String),

    #[error("IPC error: {0}")]
    Ipc(String),

    #[error("External tool error ({tool}): {message}")]
    ExternalTool { tool: String, message: String },

    #[error("Serialization error: {0}")]
    Serialization(String),

    #[error("Operation cancelled")]
    Cancelled,
}
