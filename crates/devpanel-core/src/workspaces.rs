//! Saved development Workspace Manager (`workspace_service`).
//!
//! Launches coordinated applications, project folders, URLs, and DevPanel Start Profiles.
//! Clearly distinguishes **App Launching** (no extra permissions) from optional
//! **Window Arrangement** (requires macOS Accessibility permission).

use crate::config::atomic_write_file;
use crate::error::{DevPanelError, Result};
use crate::macos_native::{launch_app, open_in_terminal, open_url, open_with_app};
use crate::models::SCHEMA_VERSION;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceWindowHint {
    pub app_name: String,
    pub display_index: usize,
    pub x_pct: u8,
    pub y_pct: u8,
    pub w_pct: u8,
    pub h_pct: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub apps: Vec<String>,
    #[serde(default)]
    pub project_dirs: Vec<PathBuf>,
    #[serde(default)]
    pub open_terminal_dirs: Vec<PathBuf>,
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default)]
    pub preferred_ide: Option<String>,
    #[serde(default)]
    pub start_profile_id: Option<String>,
    /// Stored hints only — applying coordinates requires macOS Accessibility permission.
    #[serde(default)]
    pub window_hints: Vec<WorkspaceWindowHint>,
    #[serde(default)]
    pub is_template: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspacesConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_workspaces")]
    pub workspaces: Vec<WorkspaceProfile>,
}

fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}

impl Default for WorkspacesConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            workspaces: default_workspaces(),
        }
    }
}

pub fn default_workspaces() -> Vec<WorkspaceProfile> {
    vec![
        WorkspaceProfile {
            id: "ws-java-backend".into(),
            name: "Java Backend".into(),
            description: "IntelliJ IDEA, Terminal, Browser, and backend services.".into(),
            apps: vec!["IntelliJ IDEA".into(), "Terminal".into()],
            project_dirs: Vec::new(),
            open_terminal_dirs: Vec::new(),
            urls: vec!["http://localhost:8080".into()],
            preferred_ide: Some("IntelliJ IDEA".into()),
            start_profile_id: None,
            window_hints: Vec::new(),
            is_template: true,
        },
        WorkspaceProfile {
            id: "ws-frontend".into(),
            name: "Frontend".into(),
            description: "VS Code, Browser, Terminal, and local Vite/Next.js dev server.".into(),
            apps: vec!["Visual Studio Code".into(), "Terminal".into()],
            project_dirs: Vec::new(),
            open_terminal_dirs: Vec::new(),
            urls: vec!["http://localhost:5173".into()],
            preferred_ide: Some("Visual Studio Code".into()),
            start_profile_id: None,
            window_hints: Vec::new(),
            is_template: true,
        },
        WorkspaceProfile {
            id: "ws-fullstack".into(),
            name: "Full Stack".into(),
            description: "IntelliJ IDEA, VS Code, Browser, Terminal, and DB client.".into(),
            apps: vec![
                "IntelliJ IDEA".into(),
                "Visual Studio Code".into(),
                "Terminal".into(),
                "TablePlus".into(),
            ],
            project_dirs: Vec::new(),
            open_terminal_dirs: Vec::new(),
            urls: vec![
                "http://localhost:3000".into(),
                "http://localhost:8080".into(),
            ],
            preferred_ide: Some("Visual Studio Code".into()),
            start_profile_id: None,
            window_hints: Vec::new(),
            is_template: true,
        },
    ]
}

impl WorkspacesConfig {
    pub fn load(path: &Path) -> Self {
        if !path.exists() {
            return Self::default();
        }
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let body = toml::to_string_pretty(self)
            .map_err(|e| DevPanelError::Serialization(e.to_string()))?;
        atomic_write_file(path, body.as_bytes(), 0o600)
    }
}

#[derive(Debug, Clone)]
pub struct WorkspaceLaunchReport {
    pub launched: Vec<String>,
    pub skipped_or_failed: Vec<String>,
    pub window_hints_note: Option<String>,
}

/// Launches apps, project directories, terminal tabs, and URLs for `ws`.
/// Reports skipped/unavailable apps gracefully instead of aborting the whole workspace.
pub fn launch_workspace(ws: &WorkspaceProfile) -> WorkspaceLaunchReport {
    let mut launched = Vec::new();
    let mut skipped = Vec::new();

    for app in &ws.apps {
        match launch_app(app) {
            Ok(()) => launched.push(format!("App: {app}")),
            Err(e) => skipped.push(format!("App '{app}' unavailable ({e})")),
        }
    }
    for dir in &ws.project_dirs {
        if !dir.exists() {
            skipped.push(format!("Folder missing: {}", dir.display()));
            continue;
        }
        let res = if let Some(ref ide) = ws.preferred_ide {
            open_with_app(dir, ide)
        } else {
            crate::macos_native::open_with_default(dir)
        };
        match res {
            Ok(()) => launched.push(format!("Project: {}", dir.display())),
            Err(e) => skipped.push(format!("Project '{}' failed ({e})", dir.display())),
        }
    }
    for dir in &ws.open_terminal_dirs {
        if dir.exists() {
            match open_in_terminal(dir) {
                Ok(()) => launched.push(format!("Terminal: {}", dir.display())),
                Err(e) => skipped.push(format!("Terminal failed ({e})")),
            }
        }
    }
    for url in &ws.urls {
        match open_url(url) {
            Ok(()) => launched.push(format!("URL: {url}")),
            Err(e) => skipped.push(format!("URL '{url}' skipped ({e})")),
        }
    }

    let window_hints_note = (!ws.window_hints.is_empty()).then(|| {
        "Apps launched. Window-position hints require macOS Accessibility permission and are not moved silently."
            .to_string()
    });

    WorkspaceLaunchReport {
        launched,
        skipped_or_failed: skipped,
        window_hints_note,
    }
}
