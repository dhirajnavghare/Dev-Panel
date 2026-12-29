use crate::error::{DevPanelError, Result};
use crate::models::{ApprovalRecord, CommandSource, CustomAction, ServiceConfig};
use chrono::Utc;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

/// Computes a deterministic SHA-256 fingerprint covering the command, arguments,
/// shell mode, working directory, and environment variable keys/values.
pub fn compute_command_fingerprint(
    command: &str,
    args: &[String],
    use_shell: bool,
    cwd: &Path,
    env: &BTreeMap<String, String>,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"cmd:");
    hasher.update(command.as_bytes());
    hasher.update(b"\0shell:");
    hasher.update(if use_shell { b"1" } else { b"0" });
    hasher.update(b"\0cwd:");
    hasher.update(cwd.to_string_lossy().as_bytes());
    for arg in args {
        hasher.update(b"\0arg:");
        hasher.update(arg.as_bytes());
    }
    for (k, v) in env {
        hasher.update(b"\0env:");
        hasher.update(k.as_bytes());
        hasher.update(b"=");
        hasher.update(v.as_bytes());
    }
    hex::encode(hasher.finalize())
}

pub fn service_fingerprint(svc: &ServiceConfig) -> String {
    compute_command_fingerprint(&svc.command, &svc.args, svc.use_shell, &svc.cwd, &svc.env)
}

pub fn action_fingerprint(action: &CustomAction, effective_cwd: &Path) -> String {
    compute_command_fingerprint(
        &action.command,
        &action.args,
        action.use_shell,
        effective_cwd,
        &action.env,
    )
}

pub fn is_approval_valid(source: CommandSource, approval: &ApprovalRecord, fp: &str) -> bool {
    // User-created commands still store approval on save, while untrusted origins
    // strictly require a matching fingerprint.
    if matches!(source, CommandSource::UserCreated) && approval.approved {
        return approval
            .approved_fingerprint
            .as_deref()
            .is_none_or(|stored| stored == fp);
    }
    approval.approved && approval.approved_fingerprint.as_deref() == Some(fp)
}

pub fn ensure_service_approved(svc: &ServiceConfig) -> Result<String> {
    let fp = service_fingerprint(svc);
    if !is_approval_valid(svc.source, &svc.approval, &fp) {
        return Err(DevPanelError::ApprovalRequired {
            name: svc.name.clone(),
            fingerprint: fp,
        });
    }
    Ok(fp)
}

pub fn ensure_action_approved(action: &CustomAction, effective_cwd: &Path) -> Result<String> {
    let fp = action_fingerprint(action, effective_cwd);
    if !is_approval_valid(action.source, &action.approval, &fp) {
        return Err(DevPanelError::ApprovalRequired {
            name: action.name.clone(),
            fingerprint: fp,
        });
    }
    Ok(fp)
}

pub fn approve_service(svc: &mut ServiceConfig, note: Option<String>) {
    let fp = service_fingerprint(svc);
    svc.approval = ApprovalRecord {
        approved: true,
        approved_fingerprint: Some(fp),
        approved_at: Some(Utc::now()),
        source_note: note,
    };
}

pub fn revoke_service_approval(svc: &mut ServiceConfig) {
    svc.approval.approved = false;
    svc.approval.approved_fingerprint = None;
    svc.approval.approved_at = None;
}

pub fn approve_action(action: &mut CustomAction, effective_cwd: &Path, note: Option<String>) {
    let fp = action_fingerprint(action, effective_cwd);
    action.approval = ApprovalRecord {
        approved: true,
        approved_fingerprint: Some(fp),
        approved_at: Some(Utc::now()),
        source_note: note,
    };
}
