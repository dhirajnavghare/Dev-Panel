use crate::error::{DevPanelError, Result};
use crate::models::{LogStream, ServiceRuntimeStatus};
use crate::security::cmd_safety::validate_safe_id;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Strictly scoped IPC requests accepted over DevPanel's local Unix Domain Socket.
///
/// SECURITY: There is intentionally NO arbitrary shell execution request variant.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum IpcRequest {
    ListProjects,
    ListServices,
    GetServiceStatus {
        service_id: String,
    },
    StartService {
        service_id: String,
    },
    StopService {
        service_id: String,
    },
    RestartService {
        service_id: String,
    },
    ReadLogs {
        service_id: Option<String>,
        limit: Option<usize>,
        offset: Option<usize>,
        stream: Option<LogStream>,
        search: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectSummaryDto {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub group_id: Option<String>,
    pub stacks: Vec<String>,
    pub service_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceSummaryDto {
    pub id: String,
    pub project_id: String,
    pub project_name: String,
    pub name: String,
    pub stack: Option<String>,
    pub port: Option<u16>,
    pub approved: bool,
    pub status: ServiceRuntimeStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogLineDto {
    pub seq: u64,
    pub timestamp: String,
    pub service_id: String,
    pub service_name: String,
    pub stream: LogStream,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcResponse {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl IpcResponse {
    pub fn success<T: Serialize>(val: T) -> Self {
        match serde_json::to_value(val) {
            Ok(data) => Self {
                ok: true,
                data: Some(data),
                error: None,
            },
            Err(e) => Self::err(format!("Failed to serialize response: {e}")),
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            data: None,
            error: Some(msg.into()),
        }
    }
}

/// Validates identifier fields inside an incoming IPC request before dispatch.
pub fn validate_ipc_request(req: &IpcRequest) -> Result<()> {
    match req {
        IpcRequest::ListProjects | IpcRequest::ListServices => Ok(()),
        IpcRequest::GetServiceStatus { service_id }
        | IpcRequest::StartService { service_id }
        | IpcRequest::StopService { service_id }
        | IpcRequest::RestartService { service_id } => validate_safe_id(service_id),
        IpcRequest::ReadLogs {
            service_id, limit, ..
        } => {
            if let Some(id) = service_id {
                validate_safe_id(id)?;
            }
            if let Some(lim) = limit
                && (*lim == 0 || *lim > 500)
            {
                return Err(DevPanelError::Validation(
                    "read_logs limit must be between 1 and 500".into(),
                ));
            }
            Ok(())
        }
    }
}

/// Verifies the connecting Unix Domain Socket peer UID matches our own effective UID.
#[cfg(unix)]
pub fn verify_peer_uid(stream: &tokio::net::UnixStream) -> Result<u32> {
    use std::os::unix::io::AsRawFd;
    let fd = stream.as_raw_fd();
    let my_uid = nix::unistd::geteuid().as_raw();
    let mut euid: libc::uid_t = 0;
    let mut egid: libc::gid_t = 0;
    // SAFETY: `fd` is a valid open UnixStream fd and out pointers are stack-allocated.
    let rc = unsafe { libc::getpeereid(fd, &mut euid, &mut egid) };
    if rc != 0 {
        return Err(DevPanelError::Security(format!(
            "Failed to verify UDS peer UID: {}",
            std::io::Error::last_os_error()
        )));
    }
    if euid != my_uid {
        return Err(DevPanelError::Security(format!(
            "Unauthorized UDS peer uid={euid} (expected uid={my_uid})"
        )));
    }
    Ok(euid)
}

#[cfg(not(unix))]
pub fn verify_peer_uid(_stream: &tokio::net::UnixStream) -> Result<u32> {
    Err(DevPanelError::Security(
        "UDS peer UID check requires Unix".into(),
    ))
}

/// Sets strict `0600` permissions on the bound UDS socket file and verifies its parent dir is `0700`.
pub fn harden_socket_permissions(socket_path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Some(parent) = socket_path.parent() {
            std::fs::create_dir_all(parent)?;
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        }
        std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Verifies on the client side that a UDS socket file belongs to the current user and is not
/// group/world-accessible before connecting.
pub fn verify_socket_file_owner(socket_path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::symlink_metadata(socket_path).map_err(|e| {
            DevPanelError::Ipc(format!(
                "Cannot inspect DevPanel socket at {}: {e}",
                socket_path.display()
            ))
        })?;
        use std::os::unix::fs::FileTypeExt;
        if !meta.file_type().is_socket() {
            return Err(DevPanelError::Security(format!(
                "Refusing non-socket path at {}",
                socket_path.display()
            )));
        }
        let my_uid = nix::unistd::geteuid().as_raw();
        if meta.uid() != my_uid {
            return Err(DevPanelError::Security(format!(
                "Refusing socket owned by uid {} (expected {my_uid})",
                meta.uid()
            )));
        }
        let mode = meta.mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(DevPanelError::Security(format!(
                "Refusing socket with overly permissive mode {:o} (expected 0600)",
                mode
            )));
        }
    }
    Ok(())
}

/// Sends a single typed IPC request over `socket_path` and returns the parsed response.
pub async fn send_ipc_request(socket_path: &Path, req: &IpcRequest) -> Result<IpcResponse> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    validate_ipc_request(req)?;
    verify_socket_file_owner(socket_path)?;

    let mut stream = tokio::net::UnixStream::connect(socket_path)
        .await
        .map_err(|e| {
            DevPanelError::Ipc(format!(
                "Could not connect to DevPanel at {}: {e}. Is DevPanel running?",
                socket_path.display()
            ))
        })?;
    verify_peer_uid(&stream)?;

    let mut payload =
        serde_json::to_vec(req).map_err(|e| DevPanelError::Serialization(e.to_string()))?;
    payload.push(b'\n');
    stream
        .write_all(&payload)
        .await
        .map_err(|e| DevPanelError::Ipc(format!("Failed writing IPC request: {e}")))?;

    use tokio::io::AsyncReadExt;
    const MAX_IPC_LINE_BYTES: u64 = 1024 * 1024;
    let mut reader = BufReader::new(stream.take(MAX_IPC_LINE_BYTES));
    let mut line = String::new();
    let n = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        reader.read_line(&mut line),
    )
    .await
    .map_err(|_| DevPanelError::Ipc("IPC request timed out".into()))?
    .map_err(|e| DevPanelError::Ipc(format!("Failed reading IPC response: {e}")))?;
    if n == 0 {
        return Err(DevPanelError::Ipc("DevPanel closed IPC connection".into()));
    }
    if n as u64 >= MAX_IPC_LINE_BYTES && !line.ends_with('\n') {
        return Err(DevPanelError::Ipc(
            "IPC response exceeded 1 MiB safety limit".into(),
        ));
    }
    serde_json::from_str(&line)
        .map_err(|e| DevPanelError::Ipc(format!("Malformed IPC response: {e}")))
}
