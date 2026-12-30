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
    let mut hasher = Sha256::new();
    hasher.update(
        compute_command_fingerprint(&svc.command, &svc.args, svc.use_shell, &svc.cwd, &svc.env)
            .as_bytes(),
    );
    if let Some(ref ef) = svc.env_file {
        hasher.update(b"\0env_file:");
        hasher.update(ef.to_string_lossy().as_bytes());
    }
    hex::encode(hasher.finalize())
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
    let _ = source;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_matching_fingerprint_even_for_user_created_and_covers_env_file() {
        let mut svc = ServiceConfig {
            id: "s1".into(),
            project_id: "p1".into(),
            name: "svc".into(),
            cwd: std::path::PathBuf::from("/tmp"),
            command: "echo".into(),
            args: vec!["hi".into()],
            use_shell: false,
            env: BTreeMap::new(),
            env_file: None,
            port: None,
            url: None,
            stack: None,
            depends_on: vec![],
            readiness_probe: None,
            restart_policy: Default::default(),
            auto_open_browser: false,
            color_hint: None,
            lan_config: Default::default(),
            source: CommandSource::UserCreated,
            approval: ApprovalRecord {
                approved: true,
                approved_fingerprint: None,
                approved_at: None,
                source_note: None,
            },
        };
        assert!(ensure_service_approved(&svc).is_err());

        approve_service(&mut svc, None);
        assert!(ensure_service_approved(&svc).is_ok());

        svc.env_file = Some(std::path::PathBuf::from("/tmp/.env"));
        assert!(ensure_service_approved(&svc).is_err());
    }
}
