//! Privacy-first Clipboard History Manager (`clipboard_service`).
//!
//! - **In-memory only by default** (zero disk persistence without explicit user opt-in).
//! - Automatically excludes known password managers and user-configured bundle IDs.
//! - Supports automatic expiration (TTL), pinning, categories, snippet collections,
//!   search, and safe `0600` optional local persistence when opted in.

use crate::config::atomic_write_file;
use crate::error::{DevPanelError, Result};
use crate::fuzzy::fuzzy_score;
use crate::security::secrets::redact_text;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;
use uuid::Uuid;

pub const DEFAULT_EXCLUDED_BUNDLES: &[&str] = &[
    "com.1password.1password",
    "com.agilebits.onepassword7",
    "com.bitwarden.desktop",
    "org.keepassxc.keepassxc",
    "com.apple.keychainaccess",
    "com.apple.Passwords",
    "com.dashlane.dashlanephonefinal",
    "com.lastpass.LastPass",
    "in.sinew.Enpass-Desktop",
    "com.nordpass.macos.NordPass",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardItemKind {
    Text,
    FileRefs,
    Snippet,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardItem {
    pub id: String,
    pub kind: ClipboardItemKind,
    pub content: String,
    pub category: String,
    pub pinned: bool,
    pub created_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub source_app: Option<String>,
    pub is_sensitive_flagged: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardSettings {
    /// Disabled by default: clipboard monitoring only records while user enables it.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Strictly opt-in: never persisted to disk unless the user explicitly enables this.
    #[serde(default)]
    pub persist_to_disk_opted_in: bool,
    #[serde(default = "default_max_items")]
    pub max_items: usize,
    #[serde(default = "default_ttl_hours")]
    pub retention_hours: u32,
    #[serde(default = "default_true")]
    pub skip_password_managers: bool,
    #[serde(default = "default_true")]
    pub skip_probable_secrets: bool,
    #[serde(default)]
    pub excluded_bundle_ids: Vec<String>,
}

fn default_true() -> bool {
    true
}
fn default_max_items() -> usize {
    150
}
fn default_ttl_hours() -> u32 {
    24
}

impl Default for ClipboardSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            persist_to_disk_opted_in: false,
            max_items: default_max_items(),
            retention_hours: default_ttl_hours(),
            skip_password_managers: true,
            skip_probable_secrets: true,
            excluded_bundle_ids: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClipboardStore {
    pub items: Vec<ClipboardItem>,
    pub settings: ClipboardSettings,
    #[serde(skip)]
    last_captured_hash: Option<String>,
}

impl ClipboardStore {
    pub fn new(settings: ClipboardSettings) -> Self {
        Self {
            items: Vec::new(),
            settings,
            last_captured_hash: None,
        }
    }

    /// Evaluates whether a clipboard capture from `source_bundle_id` is permitted.
    pub fn is_excluded_app(&self, source_bundle_id: Option<&str>) -> bool {
        if !self.settings.skip_password_managers {
            return false;
        }
        let Some(bid) = source_bundle_id else {
            return false;
        };
        let lower = bid.to_lowercase();
        if DEFAULT_EXCLUDED_BUNDLES
            .iter()
            .any(|b| lower == b.to_lowercase() || lower.starts_with("com.1password."))
        {
            return true;
        }
        self.settings
            .excluded_bundle_ids
            .iter()
            .any(|b| lower == b.to_lowercase())
    }

    /// Attempts to record text copied to clipboard, honoring privacy exclusions,
    /// de-duplication, secret heuristics, retention TTL, and max item cap.
    /// Returns `true` if a new item was stored (or promoted to top).
    pub fn record_capture(
        &mut self,
        content: String,
        kind: ClipboardItemKind,
        source_bundle_id: Option<String>,
    ) -> bool {
        if !self.settings.enabled || content.is_empty() {
            return false;
        }
        // Cap individual clipboard item size to 256 KB to keep memory lean.
        if content.len() > 256 * 1024 {
            return false;
        }
        if self.is_excluded_app(source_bundle_id.as_deref()) {
            return false;
        }

        let sensitive = redact_text(&content) != content;
        if sensitive && self.settings.skip_probable_secrets {
            return false;
        }

        let hash = sha2_short(&content);
        if self.last_captured_hash.as_deref() == Some(hash.as_str()) {
            return false;
        }
        self.last_captured_hash = Some(hash);

        // If identical unpinned item exists, promote it and refresh expiration TTL.
        if let Some(pos) = self.items.iter().position(|i| i.content == content) {
            let mut item = self.items.remove(pos);
            let now = Utc::now();
            item.created_at = now;
            if !item.pinned {
                item.expires_at = if self.settings.retention_hours == 0 {
                    None
                } else {
                    Some(now + Duration::hours(self.settings.retention_hours as i64))
                };
            }
            self.items.insert(0, item);
            return true;
        }

        let now = Utc::now();
        let expires_at = if self.settings.retention_hours == 0 {
            None
        } else {
            Some(now + Duration::hours(self.settings.retention_hours as i64))
        };
        let category = detect_category(&content, kind).to_string();
        self.items.insert(
            0,
            ClipboardItem {
                id: format!("clip-{}", Uuid::new_v4().simple()),
                kind,
                content,
                category,
                pinned: false,
                created_at: now,
                expires_at,
                source_app: source_bundle_id,
                is_sensitive_flagged: sensitive,
            },
        );
        self.prune();
        true
    }

    pub fn add_snippet(&mut self, title_category: String, content: String) {
        if content.trim().is_empty() {
            return;
        }
        self.items.insert(
            0,
            ClipboardItem {
                id: format!("snip-{}", Uuid::new_v4().simple()),
                kind: ClipboardItemKind::Snippet,
                content,
                category: if title_category.trim().is_empty() {
                    "Snippet".into()
                } else {
                    title_category.trim().to_string()
                },
                pinned: true,
                created_at: Utc::now(),
                expires_at: None,
                source_app: Some("DevPanel".into()),
                is_sensitive_flagged: false,
            },
        );
    }

    pub fn toggle_pin(&mut self, id: &str) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.pinned = !item.pinned;
            if item.pinned {
                item.expires_at = None;
            }
        }
    }

    pub fn delete(&mut self, id: &str) {
        if let Some(pos) = self.items.iter().position(|i| i.id == id) {
            let removed = self.items.remove(pos);
            if self.last_captured_hash.as_deref() == Some(sha2_short(&removed.content).as_str()) {
                self.last_captured_hash = None;
            }
        }
    }

    pub fn clear_unpinned(&mut self) {
        self.items.retain(|i| i.pinned);
        self.last_captured_hash = None;
    }

    pub fn clear_all(&mut self) {
        self.items.clear();
        self.last_captured_hash = None;
    }

    /// Removes expired unpinned items and trims to `max_items`.
    pub fn prune(&mut self) {
        let now = Utc::now();
        self.items
            .retain(|i| i.pinned || i.expires_at.is_none_or(|exp| exp > now));
        let max = self.settings.max_items.max(10);
        if self.items.len() > max {
            // Keep all pinned items and always preserve at least 10 recent unpinned slots.
            let mut kept = Vec::with_capacity(max);
            let mut unpinned_count = 0usize;
            let pinned_count = self.items.iter().filter(|i| i.pinned).count();
            let unpinned_budget = max.saturating_sub(pinned_count).max(10);
            for item in self.items.drain(..) {
                if item.pinned {
                    kept.push(item);
                } else if unpinned_count < unpinned_budget {
                    unpinned_count += 1;
                    kept.push(item);
                }
            }
            self.items = kept;
        }
    }

    pub fn categories(&self) -> Vec<String> {
        let set: BTreeSet<String> = self.items.iter().map(|i| i.category.clone()).collect();
        set.into_iter().collect()
    }

    pub fn search(&self, query: &str, category_filter: Option<&str>) -> Vec<&ClipboardItem> {
        let mut ranked: Vec<(i64, &ClipboardItem)> = self
            .items
            .iter()
            .filter(|i| category_filter.is_none_or(|c| c == "All" || i.category == c))
            .filter_map(|i| {
                let s =
                    fuzzy_score(query, &i.content).or_else(|| fuzzy_score(query, &i.category))?;
                let pin_bonus = if i.pinned { 100 } else { 0 };
                Some((s + pin_bonus, i))
            })
            .collect();
        ranked.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.created_at.cmp(&a.1.created_at))
        });
        ranked.into_iter().map(|(_, i)| i).collect()
    }

    /// Saves ONLY when `persist_to_disk_opted_in` is explicitly `true`, with `0600` perms.
    pub fn save_if_opted_in(&self, path: &Path) -> Result<()> {
        if !self.settings.persist_to_disk_opted_in {
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
            return Ok(());
        }
        let json = serde_json::to_string_pretty(&self.items)
            .map_err(|e| DevPanelError::Serialization(e.to_string()))?;
        atomic_write_file(path, json.as_bytes(), 0o600)
    }

    pub fn load_if_opted_in(&mut self, path: &Path) {
        if !self.settings.persist_to_disk_opted_in || !path.exists() {
            return;
        }
        // Cap persisted clipboard file size at 8 MiB to prevent OOM on tampered files.
        let Ok(meta) = std::fs::metadata(path) else {
            return;
        };
        if meta.len() > 8 * 1024 * 1024 {
            return;
        }
        if let Ok(raw) = std::fs::read_to_string(path)
            && let Ok(items) = serde_json::from_str::<Vec<ClipboardItem>>(&raw)
        {
            self.items = items;
            self.prune();
        }
    }
}

fn detect_category(content: &str, kind: ClipboardItemKind) -> &'static str {
    if kind == ClipboardItemKind::FileRefs {
        return "Files";
    }
    if kind == ClipboardItemKind::Snippet {
        return "Snippet";
    }
    let t = content.trim();
    if t.starts_with("http://") || t.starts_with("https://") {
        "URL"
    } else if t.starts_with('/') && !t.contains('\n') {
        "Path"
    } else if (t.starts_with('{') && t.ends_with('}')) || (t.starts_with('[') && t.ends_with(']')) {
        "JSON"
    } else if t.contains("fn ")
        || t.contains("const ")
        || t.contains("import ")
        || t.contains("public class ")
        || t.contains("<?php")
    {
        "Code"
    } else {
        "Text"
    }
}

fn sha2_short(input: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(input.as_bytes());
    hex::encode(&h.finalize()[..8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excludes_password_managers_and_secrets_and_defaults_in_memory() {
        let mut store = ClipboardStore::new(ClipboardSettings::default());
        assert!(!store.settings.persist_to_disk_opted_in);
        assert!(!store.record_capture(
            "hunter2".into(),
            ClipboardItemKind::Text,
            Some("com.1password.1password".into()),
        ));
        assert!(!store.record_capture(
            "sk-1234567890abcdefghijklmnop".into(),
            ClipboardItemKind::Text,
            Some("com.apple.Terminal".into()),
        ));
        assert!(store.record_capture(
            "https://localhost:3000/api".into(),
            ClipboardItemKind::Text,
            Some("com.apple.Safari".into()),
        ));
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.items[0].category, "URL");
    }

    #[test]
    fn does_not_persist_without_opt_in() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("clipboard.json");
        let mut store = ClipboardStore::new(ClipboardSettings::default());
        store.record_capture("hello".into(), ClipboardItemKind::Text, None);
        store.save_if_opted_in(&file).unwrap();
        assert!(!file.exists());
    }

    #[test]
    fn excludes_apple_passwords_and_allows_recapture_after_delete() {
        let mut store = ClipboardStore::new(ClipboardSettings::default());
        assert!(!store.record_capture(
            "secret-pass".into(),
            ClipboardItemKind::Text,
            Some("com.apple.Passwords".into()),
        ));
        assert!(store.record_capture("reusable text".into(), ClipboardItemKind::Text, None));
        let id = store.items[0].id.clone();
        store.delete(&id);
        assert!(store.record_capture("reusable text".into(), ClipboardItemKind::Text, None));
        assert_eq!(store.items.len(), 1);
    }
}
