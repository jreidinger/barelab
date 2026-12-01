use std::path::PathBuf;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum PathsError {
    #[error("Could not determine user home/base directories (XDG_CONFIG_HOME / HOME)")]
    BaseDirsUnavailable,

    #[error("Failed to create directory at '{path}': {source}")]
    DirectoryCreation {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[derive(Error, Debug)]
pub enum ConfigError {
    #[error("Failed to {action} file '{path}': {source}")]
    Io {
        path: PathBuf,
        action: &'static str,
        #[source]
        source: std::io::Error,
    },

    #[error("Failed to parse JSON config at '{path}': {source}")]
    JsonParse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    #[error("Failed to serialize machine configuration: {0}")]
    JsonSerialize(#[from] serde_json::Error),

    #[error("Machine configuration '{name}' already exists at '{path}'")]
    AlreadyExists { name: String, path: PathBuf },

    #[error("Configuration validation failed: {0}")]
    Validation(String),
}

#[derive(Error, Debug)]
pub enum QemuError {
    #[error("Failed to spawn QEMU binary '{program}': {source}")]
    SpawnFailed {
        program: String,
        #[source]
        source: std::io::Error,
    },

    #[error("QEMU startup failed ({status}): {stderr}")]
    StartupFailed {
        status: std::process::ExitStatus,
        stderr: String,
    },

    #[error("SPICE client not found. Install 'spice-gtk' (zypper in spice-gtk) or 'virt-viewer', or connect to {url}")]
    NoSpiceClientFound { url: String },

    #[error("SPICE display is not enabled in this VM configuration")]
    SpiceNotEnabled,

    #[error("Failed to launch SPICE client for '{url}': {source}")]
    SpiceLaunchFailed {
        url: String,
        #[source]
        source: std::io::Error,
    },
}

#[derive(Error, Debug)]
pub enum QmpError {
    #[error("Failed to connect to QMP socket '{path}' {source}")]
    ConnectionFailed {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("QMP stream closed unexpectedly: {0}")]
    StreamClosed(&'static str),

    #[error("Failed to deserialize QMP message: {message} ({source})")]
    ParseError {
        message: String,
        #[source]
        source: serde_json::Error,
    },

    #[error("QMP handshake negotiation failed: {0}")]
    HandshakeFailed(String),

    #[error("QMP command '{command}' failed: {details}")]
    CommandFailed { command: String, details: String },

    /// The peer did not answer in time. The stream may still deliver a late reply,
    /// so the connection must be discarded rather than reused.
    #[error("QMP '{what}' timed out")]
    Timeout { what: String },
}

#[derive(Error, Debug)]
pub enum VmCreationError {
    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Failed to create parent directory for disk at '{path}': {source}")]
    DiskDirCreation {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("Failed to run 'qemu-img' to create disk at '{path}': {source}")]
    DiskCommandSpawn {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("qemu-img failed to create disk at '{path}': {details}")]
    DiskCreateFailed { path: PathBuf, details: String },

    #[error("Failed to save machine configuration: {0}")]
    ConfigSave(#[from] ConfigError),
}
