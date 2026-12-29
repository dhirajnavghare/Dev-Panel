use crate::error::{DevPanelError, Result};
use crate::models::ProcessIdentity;
use nix::sys::signal::{Signal, kill, killpg};
use nix::unistd::{Pid, geteuid};
use std::collections::HashMap;

/// Captures a unique macOS process identity `(pid, pgid, uid, start_time_sec, start_time_usec)`
/// using `libproc`'s `PROC_PIDTBSDINFO` so PID reuse can never trick DevPanel into signaling
/// an unrelated process.
#[cfg(target_os = "macos")]
pub fn capture_process_identity(pid: u32) -> Option<ProcessIdentity> {
    use libproc::libproc::bsd_info::BSDInfo;
    use libproc::libproc::proc_pid::pidinfo;

    let pid_i32 = i32::try_from(pid).ok()?;
    let info = pidinfo::<BSDInfo>(pid_i32, 0).ok()?;
    Some(ProcessIdentity {
        pid,
        pgid: info.pbi_pgid,
        uid: info.pbi_uid,
        start_time_sec: info.pbi_start_tvsec,
        start_time_usec: info.pbi_start_tvusec,
    })
}

#[cfg(not(target_os = "macos"))]
pub fn capture_process_identity(pid: u32) -> Option<ProcessIdentity> {
    let pgid = nix::unistd::getpgid(Some(Pid::from_raw(pid as i32)))
        .ok()
        .map(|p| p.as_raw() as u32)
        .unwrap_or(pid);
    Some(ProcessIdentity {
        pid,
        pgid,
        uid: geteuid().as_raw(),
        start_time_sec: 0,
        start_time_usec: 0,
    })
}

/// Returns the parent PID of `pid` if accessible.
#[cfg(target_os = "macos")]
pub fn get_parent_pid(pid: u32) -> Option<u32> {
    use libproc::libproc::bsd_info::BSDInfo;
    use libproc::libproc::proc_pid::pidinfo;
    let info = pidinfo::<BSDInfo>(i32::try_from(pid).ok()?, 0).ok()?;
    Some(info.pbi_ppid)
}

#[cfg(not(target_os = "macos"))]
pub fn get_parent_pid(_pid: u32) -> Option<u32> {
    None
}

/// Returns the command name (`pbi_comm`) for `pid`.
#[cfg(target_os = "macos")]
pub fn get_process_comm(pid: u32) -> Option<String> {
    use libproc::libproc::bsd_info::BSDInfo;
    use libproc::libproc::proc_pid::pidinfo;
    let info = pidinfo::<BSDInfo>(i32::try_from(pid).ok()?, 0).ok()?;
    let bytes: Vec<u8> = info
        .pbi_comm
        .iter()
        .copied()
        .take_while(|&b| b != 0)
        .map(|b| b as u8)
        .collect();
    if bytes.is_empty() {
        None
    } else {
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }
}

#[cfg(not(target_os = "macos"))]
pub fn get_process_comm(_pid: u32) -> Option<String> {
    None
}

/// Lists all visible PIDs on the host via `libproc`.
#[cfg(target_os = "macos")]
pub fn list_all_pids() -> Vec<u32> {
    libproc::processes::pids_by_type(libproc::processes::ProcFilter::All)
        .unwrap_or_default()
        .into_iter()
        .filter(|&p| p > 0)
        .collect()
}

#[cfg(not(target_os = "macos"))]
pub fn list_all_pids() -> Vec<u32> {
    Vec::new()
}

/// Verifies that the OS process currently holding `identity.pid` matches BOTH
/// the recorded start timestamp and the expected owner UID.
pub fn is_same_process(identity: &ProcessIdentity) -> bool {
    let Some(live) = capture_process_identity(identity.pid) else {
        return false;
    };
    live.uid == identity.uid
        && live.start_time_sec == identity.start_time_sec
        && live.start_time_usec == identity.start_time_usec
}

/// Validates both current-user ownership and exact start-time match before signaling.
pub fn verify_ownership(identity: &ProcessIdentity) -> Result<ProcessIdentity> {
    let my_uid = geteuid().as_raw();
    if identity.uid != my_uid {
        return Err(DevPanelError::PidOwnershipMismatch {
            pid: identity.pid,
            reason: format!(
                "process belongs to uid {} (current user uid is {my_uid})",
                identity.uid
            ),
        });
    }
    let Some(live) = capture_process_identity(identity.pid) else {
        return Err(DevPanelError::PidOwnershipMismatch {
            pid: identity.pid,
            reason: "process no longer exists".into(),
        });
    };
    if live.uid != my_uid {
        return Err(DevPanelError::PidOwnershipMismatch {
            pid: identity.pid,
            reason: format!("live uid {} != current uid {my_uid}", live.uid),
        });
    }
    if live.start_time_sec != identity.start_time_sec
        || live.start_time_usec != identity.start_time_usec
    {
        return Err(DevPanelError::PidOwnershipMismatch {
            pid: identity.pid,
            reason: "PID start time changed (PID reuse detected)".into(),
        });
    }
    Ok(live)
}

/// Enumerates all descendant PIDs of `root_pid` (BFS over ppid -> children map).
pub fn collect_descendant_pids(root_pid: u32) -> Vec<u32> {
    let mut children_by_ppid: HashMap<u32, Vec<u32>> = HashMap::new();
    for pid in list_all_pids() {
        if let Some(ppid) = get_parent_pid(pid) {
            children_by_ppid.entry(ppid).or_default().push(pid);
        }
    }

    let mut result = Vec::new();
    let mut queue = vec![root_pid];
    let mut visited = std::collections::HashSet::new();
    visited.insert(root_pid);

    while let Some(cur) = queue.pop() {
        if let Some(children) = children_by_ppid.get(&cur) {
            for &child in children {
                if visited.insert(child) {
                    result.push(child);
                    queue.push(child);
                }
            }
        }
    }
    result
}

/// Sends `signal` safely to a verified process group (or individual process fallback).
/// Never signals PID 0, PID 1, DevPanel's own process group, or a reused/foreign PID.
pub fn signal_process_group_safe(identity: &ProcessIdentity, signal: Signal) -> Result<bool> {
    if identity.pid <= 1 || identity.pgid <= 1 {
        return Err(DevPanelError::Security(format!(
            "Refusing to signal system pid={} / pgid={}",
            identity.pid, identity.pgid
        )));
    }
    let my_pid = std::process::id();
    let my_pgid = nix::unistd::getpgrp().as_raw() as u32;
    if identity.pid == my_pid || identity.pgid == my_pgid {
        return Err(DevPanelError::Security(
            "Refusing to signal DevPanel's own process group".into(),
        ));
    }

    let live = match verify_ownership(identity) {
        Ok(l) => l,
        Err(DevPanelError::PidOwnershipMismatch { reason, .. })
            if reason == "process no longer exists" =>
        {
            return Ok(false);
        }
        Err(e) => return Err(e),
    };

    // Only signal the whole process group if this process is its group leader.
    if live.pgid == live.pid && live.pgid > 1 && live.pgid != my_pgid {
        match killpg(Pid::from_raw(live.pgid as i32), signal) {
            Ok(()) => return Ok(true),
            Err(nix::errno::Errno::ESRCH) => return Ok(false),
            Err(_) => {
                // Fall back to signaling the single verified PID.
            }
        }
    }

    match kill(Pid::from_raw(live.pid as i32), signal) {
        Ok(()) => Ok(true),
        Err(nix::errno::Errno::ESRCH) => Ok(false),
        Err(e) => Err(DevPanelError::Process(format!(
            "Failed to send {signal:?} to pid {}: {e}",
            live.pid
        ))),
    }
}

/// Signals any orphan descendant PIDs that belong to the current user and survived group exit.
pub fn signal_descendants_safe(descendants: &[(u32, ProcessIdentity)], signal: Signal) {
    let my_pid = std::process::id();
    for (pid, ident) in descendants {
        if *pid <= 1 || *pid == my_pid {
            continue;
        }
        if verify_ownership(ident).is_ok() {
            let _ = kill(Pid::from_raw(*pid as i32), signal);
        }
    }
}
