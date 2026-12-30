//! Developer-focused Activity Monitor service (`process_service`).
//!
//! Powered by `sysinfo` with DevPanel's existing PID+start-time ownership verification
//! (`devpanel_core::process::platform`) so unrelated/system processes can never be killed.

use crate::error::{DevPanelError, Result};
use crate::models::ProcessIdentity;
use crate::process::platform::{capture_process_identity, verify_ownership};
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use serde::{Deserialize, Serialize};
use sysinfo::{ProcessesToUpdate, System, Users};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessSortField {
    Cpu,
    Memory,
    Pid,
    Name,
    Uptime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessEntry {
    pub pid: u32,
    pub ppid: Option<u32>,
    pub name: String,
    pub cpu_percent: f32,
    pub memory_bytes: u64,
    pub exe_path: Option<String>,
    pub run_seconds: u64,
    pub owner: String,
    pub is_owned_by_current_user: bool,
    pub is_protected_system: bool,
    pub identity: Option<ProcessIdentity>,
}

const PROTECTED_NAMES: &[&str] = &[
    "kernel_task",
    "launchd",
    "WindowServer",
    "loginwindow",
    "Finder",
    "Dock",
    "SystemUIServer",
    "coreaudiod",
    "mDNSResponder",
    "securityd",
    "trustd",
    "opencode",
];

/// Takes a fresh process snapshot using `sysinfo` without blocking forever.
pub fn list_processes(sys: &mut System) -> Vec<ProcessEntry> {
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let users = Users::new_with_refreshed_list();
    let my_uid = nix::unistd::geteuid().as_raw();
    let my_pid = std::process::id();

    let mut out = Vec::new();
    for (pid, proc_info) in sys.processes() {
        let p = pid.as_u32();
        let name = proc_info.name().to_string_lossy().into_owned();
        let proc_uid = proc_info.user_id().map(|u| **u);
        let owner = proc_info
            .user_id()
            .and_then(|uid| users.get_user_by_id(uid))
            .map(|u| u.name().to_string())
            .unwrap_or_else(|| {
                proc_uid
                    .map(|u| u.to_string())
                    .unwrap_or_else(|| "unknown".into())
            });
        let is_owned = proc_uid == Some(my_uid);
        let is_protected = p <= 1
            || p == my_pid
            || !is_owned
            || PROTECTED_NAMES.iter().any(|n| name.eq_ignore_ascii_case(n));

        let exe_path = proc_info
            .exe()
            .map(|e| e.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty());

        out.push(ProcessEntry {
            pid: p,
            ppid: proc_info.parent().map(|pp| pp.as_u32()),
            name,
            cpu_percent: proc_info.cpu_usage(),
            memory_bytes: proc_info.memory(),
            exe_path,
            run_seconds: proc_info.run_time(),
            owner,
            is_owned_by_current_user: is_owned,
            is_protected_system: is_protected,
            identity: capture_process_identity(p),
        });
    }
    out
}

/// Safely sends `SIGTERM` (graceful) or `SIGKILL` (forced, explicit confirmation required)
/// only after verifying current-user ownership and exact PID+start-time identity.
pub fn terminate_process_verified(
    identity: ProcessIdentity,
    force: bool,
    confirmed: bool,
) -> Result<()> {
    if !confirmed {
        return Err(DevPanelError::ConsentRequired(
            "Explicit confirmation is required before terminating a process.".into(),
        ));
    }
    if identity.pid <= 1 || identity.pid == std::process::id() {
        return Err(DevPanelError::Security(
            "Refusing to terminate PID 0/1 or DevPanel itself.".into(),
        ));
    }
    if cfg!(target_os = "macos") && identity.start_time_sec == 0 && identity.start_time_usec == 0 {
        return Err(DevPanelError::Security(
            "Refusing to signal process without verified start-time identity.".into(),
        ));
    }
    verify_ownership(&identity)?;
    // Refuse protected system processes by live executable name.
    if let Ok(bsd) = libproc::libproc::proc_pid::pidinfo::<libproc::libproc::bsd_info::BSDInfo>(
        identity.pid as i32,
        0,
    ) {
        let raw_name: Vec<u8> = bsd
            .pbi_comm
            .iter()
            .take_while(|b| **b != 0)
            .map(|b| *b as u8)
            .collect();
        let name = String::from_utf8_lossy(&raw_name);
        if PROTECTED_NAMES
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&name))
        {
            return Err(DevPanelError::Security(format!(
                "Refusing to terminate protected system process '{name}'."
            )));
        }
    }
    let sig = if force {
        Signal::SIGKILL
    } else {
        Signal::SIGTERM
    };
    kill(Pid::from_raw(identity.pid as i32), sig)
        .map_err(|e| DevPanelError::Process(format!("Failed to signal PID {}: {e}", identity.pid)))
}
