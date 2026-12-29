//! Safe native macOS OS integration helpers.
//!
//! All external launches pass strict direct argument arrays (`Command::new`) with
//! zero shell interpolation. Trash moves prefer native `NSFileManager::trashItemAtURL`
//! and fall back safely to moving into `~/.Trash` with collision-avoiding names.

use crate::error::{DevPanelError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdeCandidate {
    pub name: String,
    pub app_path: PathBuf,
    pub bundle_id: Option<String>,
}

/// Moves `path` to the macOS Trash safely (never performs permanent `rm -rf`).
pub fn move_to_trash(path: &Path) -> Result<Option<PathBuf>> {
    if !path.exists() && !path.is_symlink() {
        return Err(DevPanelError::NotFound(format!(
            "Path does not exist: {}",
            path.display()
        )));
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(resulting) = trash_with_nsfilemanager(path) {
            return Ok(resulting);
        }
    }

    trash_fallback_rename(path)
}

#[cfg(target_os = "macos")]
fn trash_with_nsfilemanager(path: &Path) -> Result<Option<PathBuf>> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};

    let raw = path
        .to_str()
        .ok_or_else(|| DevPanelError::Validation("Path contains invalid UTF-8".into()))?;
    let ns_path = NSString::from_str(raw);
    let url = NSURL::fileURLWithPath(&ns_path);
    let fm = NSFileManager::defaultManager();
    fm.trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| DevPanelError::Io(std::io::Error::other(format!("Trash failed: {e}"))))?;
    Ok(None)
}

fn trash_fallback_rename(path: &Path) -> Result<Option<PathBuf>> {
    let base = directories::BaseDirs::new()
        .ok_or_else(|| DevPanelError::Io(std::io::Error::other("Home directory unavailable")))?;
    let trash_dir = base.home_dir().join(".Trash");
    std::fs::create_dir_all(&trash_dir)?;
    let name = path
        .file_name()
        .ok_or_else(|| DevPanelError::Validation("Cannot trash root path".into()))?
        .to_string_lossy();
    let mut dest = trash_dir.join(name.as_ref());
    if dest.exists() {
        let stamp = chrono::Utc::now().format("%Y%m%d%H%M%S");
        dest = trash_dir.join(format!("{name}_{stamp}"));
    }
    std::fs::rename(path, &dest).map_err(|source| DevPanelError::IoPath {
        path: path.to_owned(),
        source,
    })?;
    Ok(Some(dest))
}

/// Returns the bundle identifier of the currently active macOS application, if any.
/// Used to automatically exclude password managers from clipboard capture.
pub fn frontmost_app_bundle_id() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSWorkspace;
        let ws = NSWorkspace::sharedWorkspace();
        let app = ws.frontmostApplication()?;
        let bid = app.bundleIdentifier()?;
        Some(bid.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Reveals `path` inside macOS Finder (`open -R <path>`).
pub fn reveal_in_finder(path: &Path) -> Result<()> {
    spawn_detached("/usr/bin/open", &["-R", &path_str(path)?])
}

/// Opens a file or folder with the macOS default application (`open <path>`).
pub fn open_with_default(path: &Path) -> Result<()> {
    spawn_detached("/usr/bin/open", &[&path_str(path)?])
}

/// Opens `path` using a specific application bundle path or display name (`open -a <app> <path>`).
pub fn open_with_app(path: &Path, app: &str) -> Result<()> {
    if app.trim().is_empty() || app.contains('\0') {
        return Err(DevPanelError::Validation("Invalid application name".into()));
    }
    spawn_detached("/usr/bin/open", &["-a", app, &path_str(path)?])
}

/// Opens a macOS Terminal window at `dir` cleanly via `open -a Terminal <dir>`.
pub fn open_in_terminal(dir: &Path) -> Result<()> {
    let target = if dir.is_file() {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    };
    spawn_detached("/usr/bin/open", &["-a", "Terminal", &path_str(target)?])
}

/// Triggers native macOS Quick Look preview (`qlmanage -p <path>`).
pub fn open_quick_look(path: &Path) -> Result<()> {
    let mut cmd = Command::new("/usr/bin/qlmanage");
    cmd.args(["-p", &path_str(path)?])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.spawn().map_err(|source| DevPanelError::IoPath {
        path: path.to_owned(),
        source,
    })?;
    Ok(())
}

/// Launches an application bundle or name via `open -a <app>`.
pub fn launch_app(app_or_path: &str) -> Result<()> {
    if app_or_path.trim().is_empty() || app_or_path.contains('\0') {
        return Err(DevPanelError::Validation("Invalid application".into()));
    }
    spawn_detached("/usr/bin/open", &["-a", app_or_path])
}

/// Opens a URL in the default browser or mail client cleanly without a shell.
pub fn open_url(url: &str) -> Result<()> {
    let valid_scheme = url.starts_with("http://")
        || url.starts_with("https://")
        || url.starts_with("x-apple.systempreferences:")
        || (url.starts_with("mailto:") && !url.chars().any(char::is_whitespace));
    if url.chars().any(char::is_control) || !valid_scheme {
        return Err(DevPanelError::Security(format!(
            "Refusing to open unsupported or invalid URL: {url}"
        )));
    }
    spawn_detached("/usr/bin/open", &[url])
}

/// Detects commonly installed IDEs and terminals on macOS.
pub fn detect_installed_ides() -> Vec<IdeCandidate> {
    let candidates = [
        ("Visual Studio Code", "/Applications/Visual Studio Code.app"),
        ("Cursor", "/Applications/Cursor.app"),
        ("Zed", "/Applications/Zed.app"),
        ("IntelliJ IDEA", "/Applications/IntelliJ IDEA.app"),
        ("IntelliJ IDEA CE", "/Applications/IntelliJ IDEA CE.app"),
        ("WebStorm", "/Applications/WebStorm.app"),
        ("PhpStorm", "/Applications/PhpStorm.app"),
        ("RustRover", "/Applications/RustRover.app"),
        ("Xcode", "/Applications/Xcode.app"),
        ("Sublime Text", "/Applications/Sublime Text.app"),
        ("Terminal", "/System/Applications/Utilities/Terminal.app"),
        ("iTerm", "/Applications/iTerm.app"),
        ("Warp", "/Applications/Warp.app"),
    ];
    let mut out = Vec::new();
    for (name, p) in candidates {
        let path = PathBuf::from(p);
        if path.exists() {
            let bundle_id = read_bundle_id(&path);
            out.push(IdeCandidate {
                name: name.to_string(),
                app_path: path,
                bundle_id,
            });
        }
    }
    out
}

/// Returns a brief list of installed macOS `.app` names suitable for "Open With".
pub fn discover_open_with_apps() -> Vec<IdeCandidate> {
    let mut out = Vec::new();
    let mut dirs = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
    ];
    if let Some(base) = directories::BaseDirs::new() {
        dirs.push(base.home_dir().join("Applications"));
    }
    for dir in dirs {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("app") {
                    let name = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("App")
                        .to_string();
                    let bundle_id = read_bundle_id(&path);
                    out.push(IdeCandidate {
                        name,
                        app_path: path,
                        bundle_id,
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out.dedup_by(|a, b| a.app_path == b.app_path);
    out
}

fn read_bundle_id(app_path: &Path) -> Option<String> {
    let info = app_path.join("Contents/Info.plist");
    let val = plist::Value::from_file(info).ok()?;
    val.as_dictionary()?
        .get("CFBundleIdentifier")?
        .as_string()
        .map(str::to_string)
}

fn path_str(path: &Path) -> Result<String> {
    let s = path
        .to_str()
        .ok_or_else(|| DevPanelError::Validation("Path contains invalid UTF-8".into()))?;
    if s.contains('\0') {
        return Err(DevPanelError::Security("Path contains null byte".into()));
    }
    Ok(s.to_string())
}

fn spawn_detached(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(DevPanelError::Io)?;
    if !status.success() {
        return Err(DevPanelError::ExternalTool {
            tool: program.to_string(),
            message: format!("Exited with status {status}"),
        });
    }
    Ok(())
}

/// Sends a native macOS Notification Center alert using strict `osascript` argv passing
/// (zero string interpolation or shell/AppleScript injection risk).
pub fn send_macos_notification(title: &str, body: &str) {
    let clean_title: String = title.chars().filter(|c| !c.is_control()).take(80).collect();
    let clean_body: String = body.chars().filter(|c| !c.is_control()).take(220).collect();
    if clean_title.is_empty() && clean_body.is_empty() {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("/usr/bin/osascript")
            .args([
                "-e",
                "on run argv\ndisplay notification (item 2 of argv) with title (item 1 of argv)\nend run",
                "--",
                &clean_title,
                &clean_body,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

/// Fast native macOS Spotlight search (`mdfind`) scoped to `scope_dir`.
/// Returns up to `max_results` regular file/folder paths without touching TCC-denied folders.
pub fn spotlight_search(query: &str, scope_dir: &Path, max_results: usize) -> Vec<PathBuf> {
    let trimmed = query.trim();
    if trimmed.len() < 2 || trimmed.contains('\0') || trimmed.chars().any(char::is_control) {
        return Vec::new();
    }
    #[cfg(target_os = "macos")]
    {
        // Escape quotes/backslashes for Spotlight query predicate safely.
        let escaped = trimmed.replace('\\', "\\\\").replace('"', "\\\"");
        let predicate = format!("kMDItemFSName == \"*{escaped}*\"cd");
        let Ok(out) = Command::new("/usr/bin/mdfind")
            .args(["-onlyin", &scope_dir.to_string_lossy(), &predicate])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| !l.is_empty() && !l.contains("/.git/") && !l.contains("/node_modules/"))
            .take(max_results)
            .map(PathBuf::from)
            .collect()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (scope_dir, max_results);
        Vec::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginItemState {
    Enabled,
    NotRegistered,
    RequiresApproval,
    NotAvailable,
}

impl LoginItemState {
    pub fn label(&self) -> &'static str {
        match self {
            LoginItemState::Enabled => "Enabled",
            LoginItemState::NotRegistered => "Off",
            LoginItemState::RequiresApproval => "Approve in Settings",
            LoginItemState::NotAvailable => "Unavailable (Bundle Required)",
        }
    }
}

/// Queries native macOS `SMAppService.mainApp` Launch-at-Login status (Ventura 13+).
pub fn login_item_status() -> LoginItemState {
    #[cfg(target_os = "macos")]
    {
        use smappservice_rs::{AppService, ServiceStatus, ServiceType};
        let svc = AppService::new(ServiceType::MainApp);
        match svc.status() {
            ServiceStatus::Enabled => LoginItemState::Enabled,
            ServiceStatus::NotRegistered => LoginItemState::NotRegistered,
            ServiceStatus::RequiresApproval => LoginItemState::RequiresApproval,
            ServiceStatus::NotFound => LoginItemState::NotAvailable,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        LoginItemState::NotAvailable
    }
}

/// Registers or unregisters DevPanel via native macOS `SMAppService.mainApp`.
pub fn set_login_item_enabled(enabled: bool) -> Result<LoginItemState> {
    #[cfg(target_os = "macos")]
    {
        use smappservice_rs::{AppService, ServiceType};
        let svc = AppService::new(ServiceType::MainApp);
        let res = if enabled {
            svc.register()
        } else {
            svc.unregister()
        };
        res.map_err(|e| DevPanelError::ExternalTool {
            tool: "SMAppService".into(),
            message: format!(
                "Could not update Launch at Login (requires packaged DevPanel.app): {e}"
            ),
        })?;
        Ok(login_item_status())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = enabled;
        Ok(LoginItemState::NotAvailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotlight_search_rejects_short_or_control_queries() {
        let tmp = std::env::temp_dir();
        assert!(spotlight_search("", &tmp, 5).is_empty());
        assert!(spotlight_search("a", &tmp, 5).is_empty());
        assert!(spotlight_search("foo\nbar", &tmp, 5).is_empty());
        assert!(spotlight_search("foo\0bar", &tmp, 5).is_empty());
    }
}
