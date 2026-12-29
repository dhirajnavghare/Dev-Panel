use crate::security::SecretRedactor;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const MAX_IN_MEMORY_EVENTS: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub timestamp: DateTime<Utc>,
    pub category: String,
    pub action: String,
    pub detail: String,
    pub ok: bool,
}

/// Thread-safe, secret-redacted audit trail backed by a bounded ring buffer and optional log file.
#[derive(Clone)]
pub struct AuditLog {
    events: Arc<Mutex<VecDeque<AuditEvent>>>,
    file_path: Option<PathBuf>,
    redactor: Arc<SecretRedactor>,
}

impl AuditLog {
    pub fn new(file_path: Option<PathBuf>, redactor: Arc<SecretRedactor>) -> Self {
        Self {
            events: Arc::new(Mutex::new(VecDeque::with_capacity(MAX_IN_MEMORY_EVENTS))),
            file_path,
            redactor,
        }
    }

    pub fn record(&self, category: &str, action: &str, detail: impl AsRef<str>, ok: bool) {
        let safe_detail = self.redactor.redact(detail.as_ref());
        let event = AuditEvent {
            timestamp: Utc::now(),
            category: category.to_string(),
            action: action.to_string(),
            detail: safe_detail,
            ok,
        };

        if let Ok(mut guard) = self.events.lock() {
            if guard.len() >= MAX_IN_MEMORY_EVENTS {
                guard.pop_front();
            }
            guard.push_back(event.clone());
        }

        if let Some(ref path) = self.file_path
            && let Ok(line) = serde_json::to_string(&event)
        {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
                }
                let _ = writeln!(file, "{line}");
            }
        }
    }

    pub fn recent(&self, limit: usize) -> Vec<AuditEvent> {
        let guard = self.events.lock().ok();
        let Some(buf) = guard else {
            return Vec::new();
        };
        buf.iter().rev().take(limit).cloned().collect()
    }
}
