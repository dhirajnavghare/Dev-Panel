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
            // Rotate audit log cleanly at 2 MiB so disk usage remains bounded.
            const MAX_AUDIT_BYTES: u64 = 2 * 1024 * 1024;
            if std::fs::metadata(path).is_ok_and(|m| m.len() >= MAX_AUDIT_BYTES) {
                let rotated = path.with_extension("log.1");
                let _ = std::fs::rename(path, rotated);
            }
            #[cfg(unix)]
            let opened = {
                use std::os::unix::fs::OpenOptionsExt;
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .mode(0o600)
                    .open(path)
            };
            #[cfg(not(unix))]
            let opened = OpenOptions::new().create(true).append(true).open(path);
            if let Ok(mut file) = opened {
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
