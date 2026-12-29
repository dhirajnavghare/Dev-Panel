//! Read-only macOS privacy/permission status inspector with System Settings deep links.
//! Never attempts to bypass TCC or request permissions silently.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionState {
    Granted,
    NotGranted,
    Optional,
    Unknown,
}

impl PermissionState {
    pub fn label(&self) -> &'static str {
        match self {
            PermissionState::Granted => "Available",
            PermissionState::NotGranted => "Not Granted",
            PermissionState::Optional => "Optional",
            PermissionState::Unknown => "Check in Settings",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionStatus {
    pub id: String,
    pub name: String,
    pub state: PermissionState,
    pub required_for: String,
    pub settings_url: String,
    pub notes: String,
}

/// Checks non-destructive, read-only indicators of macOS permissions relevant to DevPanel.
pub fn inspect_macos_permissions() -> Vec<PermissionStatus> {
    let fda = probe_full_disk_access();
    vec![
        PermissionStatus {
            id: "full_disk_access".into(),
            name: "Full Disk Access".into(),
            state: fda,
            required_for: "Scanning protected folders in File Explorer & Storage Analyzer".into(),
            settings_url:
                "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles".into(),
            notes: "Optional. DevPanel skips protected locations safely without it.".into(),
        },
        PermissionStatus {
            id: "accessibility".into(),
            name: "Accessibility".into(),
            state: PermissionState::Optional,
            required_for: "Optional window-position restoration in Workspace Manager".into(),
            settings_url:
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
                    .into(),
            notes:
                "Not needed for global hotkeys (uses Carbon RegisterEventHotKey) or app launching."
                    .into(),
        },
        PermissionStatus {
            id: "local_network".into(),
            name: "Local Network".into(),
            state: PermissionState::Optional,
            required_for: "LAN QR exposure when explicitly confirmed per service".into(),
            settings_url:
                "x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork"
                    .into(),
            notes: "All services remain bound to localhost (127.0.0.1) unless you opt in.".into(),
        },
        PermissionStatus {
            id: "screen_recording".into(),
            name: "Screen Recording".into(),
            state: PermissionState::Optional,
            required_for: "Only needed for external screenshot automation tools".into(),
            settings_url:
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
                    .into(),
            notes: "DevPanel itself does not record your screen.".into(),
        },
        PermissionStatus {
            id: "files_and_folders".into(),
            name: "Files & Folders".into(),
            state: PermissionState::Optional,
            required_for: "Browsing Desktop, Documents, and Downloads in File Explorer".into(),
            settings_url:
                "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders"
                    .into(),
            notes: "macOS prompts automatically the first time you open a protected folder.".into(),
        },
    ]
}

fn probe_full_disk_access() -> PermissionState {
    #[cfg(target_os = "macos")]
    {
        if let Some(base) = directories::BaseDirs::new() {
            // Attempting a harmless directory listing of Safari's protected folder indicates FDA.
            let probe = base.home_dir().join("Library/Safari");
            if probe.exists() {
                return match std::fs::read_dir(&probe) {
                    Ok(_) => PermissionState::Granted,
                    Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                        PermissionState::NotGranted
                    }
                    Err(_) => PermissionState::Unknown,
                };
            }
        }
        // Fallback check on TCC.db existence/readability.
        let tcc = Path::new("/Library/Application Support/com.apple.TCC/TCC.db");
        if tcc.exists() {
            return match std::fs::File::open(tcc) {
                Ok(_) => PermissionState::Granted,
                Err(_) => PermissionState::NotGranted,
            };
        }
    }
    PermissionState::Unknown
}
