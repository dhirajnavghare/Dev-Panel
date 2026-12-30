//! React Native & Expo developer helpers (metadata inspection, live Metro URL extraction,
//! instant HTTP reload, and safe iOS Simulator / Android Emulator launching).

use crate::error::{DevPanelError, Result};
use crate::models::LogEntry;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::Duration;

/// Live Metro server health and connected debugging target count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetroStatus {
    pub running: bool,
    pub connected_targets: usize,
    pub raw_status: String,
}

/// Metadata extracted from a React Native or Expo project's `package.json`, `app.json`, and `eas.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExpoProjectInfo {
    pub is_expo: bool,
    pub is_react_native: bool,
    pub sdk_version: Option<String>,
    pub react_native_version: Option<String>,
    pub scheme: Option<String>,
    pub slug: Option<String>,
    pub has_ios_dir: bool,
    pub has_android_dir: bool,
    pub has_eas_json: bool,
    pub has_expo_router: bool,
    #[serde(default)]
    pub has_dev_client: bool,
    #[serde(default)]
    pub has_metro_config: bool,
    #[serde(default)]
    pub eas_profiles: Vec<String>,
    #[serde(default)]
    pub new_arch_enabled: Option<bool>,
    #[serde(default)]
    pub has_maestro: bool,
}

impl ExpoProjectInfo {
    /// Returns the preferred Expo Go URL for LAN device scanning.
    pub fn expo_go_lan_url(&self, lan_ip: &str, port: u16) -> String {
        format!("exp://{lan_ip}:{port}")
    }

    /// Returns the local simulator URL for Metro/Expo.
    pub fn expo_go_local_url(&self, port: u16) -> String {
        format!("exp://127.0.0.1:{port}")
    }
}

/// Live URLs extracted directly from running Expo / Metro stdout logs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetroUrls {
    pub expo_url: Option<String>,
    pub tunnel_url: Option<String>,
    pub http_url: Option<String>,
    pub web_url: Option<String>,
}

/// Inspects `root` for Expo or bare React Native metadata without executing any scripts.
pub fn inspect_expo_project(root: &Path) -> Option<ExpoProjectInfo> {
    let pkg_raw = fs::read_to_string(root.join("package.json")).ok()?;
    let json: serde_json::Value = serde_json::from_str(&pkg_raw).ok()?;

    let find_dep = |key: &str| -> Option<String> {
        ["dependencies", "devDependencies"]
            .iter()
            .find_map(|sec| json.get(*sec)?.get(key)?.as_str().map(str::to_string))
    };

    let expo_ver = find_dep("expo");
    let rn_ver = find_dep("react-native");
    let has_expo_router = find_dep("expo-router").is_some();
    let has_dev_client = find_dep("expo-dev-client").is_some();
    let has_metro_config = [
        "metro.config.js",
        "metro.config.cjs",
        "metro.config.mjs",
        "metro.config.ts",
    ]
    .iter()
    .any(|f| root.join(f).is_file());

    let mut eas_profiles = Vec::new();
    let has_eas_json = root.join("eas.json").is_file();
    if has_eas_json
        && let Ok(eas_raw) = fs::read_to_string(root.join("eas.json"))
        && let Ok(eas_json) = serde_json::from_str::<serde_json::Value>(&eas_raw)
        && let Some(builds) = eas_json.get("build").and_then(|v| v.as_object())
    {
        eas_profiles = builds.keys().cloned().collect();
    }

    let mut scheme = None;
    let mut slug = None;
    let mut new_arch_enabled = None;
    let mut has_app_json_expo = false;
    if let Ok(app_raw) = fs::read_to_string(root.join("app.json"))
        && let Ok(app_json) = serde_json::from_str::<serde_json::Value>(&app_raw)
        && let Some(expo_obj) = app_json.get("expo").and_then(|v| v.as_object())
    {
        has_app_json_expo = true;
        scheme = expo_obj
            .get("scheme")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        slug = expo_obj
            .get("slug")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        new_arch_enabled = expo_obj.get("newArchEnabled").and_then(|v| v.as_bool());
    }

    let has_app_config = [
        "app.config.js",
        "app.config.ts",
        "app.config.mjs",
        "app.config.cjs",
    ]
    .iter()
    .any(|f| root.join(f).is_file());

    let is_expo = expo_ver.is_some() || has_app_json_expo || has_app_config;
    let is_react_native = !is_expo && rn_ver.is_some();
    if !is_expo && !is_react_native {
        return None;
    }

    Some(ExpoProjectInfo {
        is_expo,
        is_react_native,
        sdk_version: expo_ver,
        react_native_version: rn_ver,
        scheme,
        slug,
        has_ios_dir: root.join("ios").is_dir(),
        has_android_dir: root.join("android").is_dir(),
        has_eas_json,
        has_expo_router,
        has_dev_client,
        has_metro_config,
        eas_profiles,
        new_arch_enabled,
        has_maestro: root.join(".maestro").is_dir(),
    })
}

/// Extracts the most recent live `exp://`, tunnel, and `http://` URLs printed by Expo/Metro.
pub fn extract_metro_urls(entries: &[LogEntry]) -> MetroUrls {
    static RE_EXP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"exp(?:\+[a-zA-Z0-9._-]+)?://[^\s\x1b'\x22<>]+").expect("valid")
    });
    static RE_HTTP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"https?://(?:localhost|127\.0\.0\.1|\d{1,3}(?:\.\d{1,3}){3}):\d{2,5}[^\s\x1b'\x22<>]*",
        )
        .expect("valid")
    });

    let mut urls = MetroUrls::default();
    for entry in entries.iter().rev() {
        let line = entry.plain.as_str();
        if urls.expo_url.is_none()
            && let Some(m) = RE_EXP.find(line)
        {
            let found = trim_trailing_punct(m.as_str());
            if found.contains(".exp.direct") {
                urls.tunnel_url.get_or_insert_with(|| found.to_string());
            }
            urls.expo_url = Some(found.to_string());
        }
        if let Some(m) = RE_HTTP.find(line) {
            let found = trim_trailing_punct(m.as_str());
            let lower = line.to_lowercase();
            if lower.contains("web is waiting") && urls.web_url.is_none() {
                urls.web_url = Some(found.to_string());
            } else if urls.http_url.is_none() {
                urls.http_url = Some(found.to_string());
            }
        }
        if urls.expo_url.is_some() && urls.http_url.is_some() && urls.web_url.is_some() {
            break;
        }
    }
    urls
}

fn trim_trailing_punct(s: &str) -> &str {
    s.trim_end_matches(['.', ',', ';', ')', ']', '}'])
}

/// Validates that `url` is a safe Expo or HTTP dev URL with zero control chars or whitespace.
pub fn validate_expo_url(url: &str) -> Result<()> {
    if url.is_empty() || url.chars().any(char::is_control) || url.chars().any(char::is_whitespace) {
        return Err(DevPanelError::Security(format!(
            "Invalid Expo/Metro URL: '{url}'"
        )));
    }
    let ok_scheme = url.starts_with("exp://")
        || url.starts_with("http://")
        || url.starts_with("https://")
        || (url.starts_with("exp+") && url.contains("://"));
    if !ok_scheme {
        return Err(DevPanelError::Security(format!(
            "Refusing unsupported mobile URL scheme: '{url}'"
        )));
    }
    Ok(())
}

/// Probes Metro's official `/status` and `/json/list` endpoints over loopback TCP.
pub fn metro_probe_status(port: u16) -> Result<MetroStatus> {
    let status_body = metro_http_get(port, "/status")?;
    let running = status_body.contains("packager-status:running");
    let connected_targets = metro_http_get(port, "/json/list")
        .ok()
        .and_then(|body| serde_json::from_str::<serde_json::Value>(&body).ok())
        .and_then(|v| v.as_array().map(|a| a.len()))
        .unwrap_or(0);
    Ok(MetroStatus {
        running,
        connected_targets,
        raw_status: status_body.trim().to_string(),
    })
}

fn metro_http_get(port: u16, path: &str) -> Result<String> {
    let addr: SocketAddr = format!("127.0.0.1:{port}")
        .parse()
        .map_err(|e| DevPanelError::Validation(format!("Invalid Metro port: {e}")))?;
    let mut stream =
        TcpStream::connect_timeout(&addr, Duration::from_millis(1_000)).map_err(|e| {
            DevPanelError::ExternalTool {
                tool: "Metro".into(),
                message: format!("Could not reach Metro on 127.0.0.1:{port} ({e})."),
            }
        })?;
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1_000)));
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1_000)));
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes())?;
    let mut raw = Vec::new();
    let _ = stream.take(64 * 1024).read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw);
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .unwrap_or(text.as_ref());
    Ok(body.to_string())
}

/// Sends `POST /reload` directly to a local Metro dev server (zero new dependencies).
pub fn metro_http_reload(port: u16) -> Result<()> {
    let addr: SocketAddr = format!("127.0.0.1:{port}")
        .parse()
        .map_err(|e| DevPanelError::Validation(format!("Invalid Metro port: {e}")))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(1_500))
        .map_err(|e| DevPanelError::ExternalTool {
            tool: "Metro".into(),
            message: format!("Could not reach Metro on 127.0.0.1:{port} ({e}). Make sure the dev server is running."),
        })?;
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1_500)));
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1_500)));
    let req = format!(
        "POST /reload HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes())?;
    let mut buf = [0u8; 256];
    let n = stream.read(&mut buf).unwrap_or(0);
    let head = String::from_utf8_lossy(&buf[..n]);
    if n == 0
        || (head.starts_with("HTTP/1.")
            && (head.contains(" 200 ") || head.contains(" 204 ") || head.contains(" 404 ")))
    {
        Ok(())
    } else {
        Err(DevPanelError::ExternalTool {
            tool: "Metro".into(),
            message: format!(
                "Metro responded unexpectedly: {}",
                head.lines().next().unwrap_or("unknown")
            ),
        })
    }
}

/// Opens macOS iOS Simulator and deep-links `url` into the booted simulator.
pub fn open_expo_in_ios_simulator(url: &str) -> Result<()> {
    validate_expo_url(url)?;
    let _ = Command::new("/usr/bin/open")
        .args(["-a", "Simulator"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let out = Command::new("/usr/bin/xcrun")
        .args(["simctl", "openurl", "booted", url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| DevPanelError::ExternalTool {
            tool: "xcrun".into(),
            message: format!("Failed to invoke xcrun simctl: {e}"),
        })?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(DevPanelError::ExternalTool {
            tool: "iOS Simulator".into(),
            message: if err.is_empty() {
                "No booted iOS Simulator found. Launch a device in Simulator.app and try again."
                    .into()
            } else {
                format!("Could not open URL in booted simulator: {err}")
            },
        });
    }
    Ok(())
}

/// Sets up `adb reverse tcp:<port> tcp:<port>` and opens `url` on a connected Android device/emulator.
pub fn open_expo_in_android_emulator(port: u16, url: &str) -> Result<()> {
    validate_expo_url(url)?;
    let adb = find_adb_binary().ok_or_else(|| DevPanelError::ExternalTool {
        tool: "adb".into(),
        message: "Android platform-tools (adb) not found. Install Android Studio / platform-tools or set ANDROID_HOME.".into(),
    })?;
    let rev = format!("tcp:{port}");
    let _ = Command::new(&adb)
        .args(["reverse", &rev, &rev])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let out = Command::new(&adb)
        .args([
            "shell",
            "am",
            "start",
            "-a",
            "android.intent.action.VIEW",
            "-d",
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| DevPanelError::ExternalTool {
            tool: "adb".into(),
            message: format!("Failed to launch adb: {e}"),
        })?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(DevPanelError::ExternalTool {
            tool: "Android Emulator".into(),
            message: if err.is_empty() {
                "No running Android emulator or USB device found.".into()
            } else {
                err
            },
        });
    }
    Ok(())
}

fn find_adb_binary() -> Option<PathBuf> {
    if let Ok(ah) = std::env::var("ANDROID_HOME").or_else(|_| std::env::var("ANDROID_SDK_ROOT")) {
        let cand = PathBuf::from(ah).join("platform-tools/adb");
        if cand.is_file() {
            return Some(cand);
        }
    }
    if let Some(base) = directories::BaseDirs::new() {
        let cand = base
            .home_dir()
            .join("Library/Android/sdk/platform-tools/adb");
        if cand.is_file() {
            return Some(cand);
        }
    }
    let opt = PathBuf::from("/opt/homebrew/bin/adb");
    if opt.is_file() {
        return Some(opt);
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join("adb");
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{LogStream, StyledSpan};
    use chrono::Utc;

    fn log(plain: &str) -> LogEntry {
        LogEntry {
            seq: 1,
            service_id: "s".into(),
            service_name: "expo".into(),
            timestamp: Utc::now(),
            stream: LogStream::Stdout,
            spans: vec![StyledSpan {
                text: plain.into(),
                ..Default::default()
            }],
            plain: plain.into(),
        }
    }

    #[test]
    fn inspects_expo_and_extracts_metro_and_tunnel_urls() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(
            tmp.path().join("package.json"),
            r#"{"name":"demo","dependencies":{"expo":"~58.0.0","react-native":"0.88.1","expo-router":"~58.0.0"}}"#,
        )
        .unwrap();
        fs::write(
            tmp.path().join("app.json"),
            r#"{"expo":{"name":"Demo","slug":"demo","scheme":"demoapp"}}"#,
        )
        .unwrap();
        let info = inspect_expo_project(tmp.path()).unwrap();
        assert!(info.is_expo);
        assert!(!info.is_react_native);
        assert!(info.has_expo_router);
        assert_eq!(info.scheme.as_deref(), Some("demoapp"));
        assert_eq!(
            info.expo_go_lan_url("192.168.1.42", 8081),
            "exp://192.168.1.42:8081"
        );

        let urls = extract_metro_urls(&[
            log("› Metro waiting on exp://192.168.1.42:8081"),
            log("› Web is waiting on http://localhost:8081"),
            log("› Tunnel ready: exp://abc-xyz.anonymous.8081.exp.direct"),
        ]);
        assert_eq!(
            urls.expo_url.as_deref(),
            Some("exp://abc-xyz.anonymous.8081.exp.direct")
        );
        assert_eq!(
            urls.tunnel_url.as_deref(),
            Some("exp://abc-xyz.anonymous.8081.exp.direct")
        );
        assert_eq!(urls.web_url.as_deref(), Some("http://localhost:8081"));
        assert!(validate_expo_url("exp://192.168.1.42:8081").is_ok());
        assert!(validate_expo_url("file:///etc/passwd").is_err());
        assert!(validate_expo_url("exp://bad url").is_err());
    }

    #[test]
    fn detects_expo_stack_port_actions_and_lan_qr_plan() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(
            tmp.path().join("package.json"),
            r#"{"name":"my-expo","dependencies":{"expo":"~58.0.0","react-native":"0.88.1"},"scripts":{"start":"expo start","ios":"expo run:ios","android":"expo run:android","web":"expo start --web","lint":"expo lint","typecheck":"tsc --noEmit"}}"#,
        )
        .unwrap();
        let rep = crate::detect::detect_project(tmp.path(), "p1", &[], &[]);
        assert!(rep.stacks.contains(&crate::models::StackKind::Expo));
        let svc = rep
            .services
            .iter()
            .find(|s| s.stack == Some(crate::models::StackKind::Expo))
            .expect("expo service detected");
        assert_eq!(svc.port, Some(8081));
        assert!(!svc.approval.approved);
        let action_names: Vec<&str> = rep.actions.iter().map(|a| a.name.as_str()).collect();
        for required in [
            "Run iOS",
            "Run Android",
            "Web Preview",
            "Typecheck",
            "Clear Metro Cache",
            "Start Tunnel (QR)",
            "Expo Doctor",
            "Check Expo Deps",
        ] {
            assert!(
                action_names.contains(&required),
                "missing action {required} in {action_names:?}"
            );
        }
        let plan = crate::lan::build_lan_activation_plan(svc, true, true, Some("192.168.1.55"))
            .expect("expo lan plan");
        assert_eq!(plan.lan_url, "exp://192.168.1.55:8081");
        assert_eq!(
            plan.extra_env
                .get("REACT_NATIVE_PACKAGER_HOSTNAME")
                .map(String::as_str),
            Some("192.168.1.55")
        );
        assert!(
            plan.modified_args
                .windows(2)
                .any(|w| w == ["--host", "lan"])
        );
    }

    #[test]
    fn detects_dev_client_eas_profiles_and_probes_local_metro_status() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(
            tmp.path().join("package.json"),
            r#"{"name":"dc","dependencies":{"expo":"~58.0.0","expo-dev-client":"~5.0.0","react-native":"0.88.1"},"scripts":{"start":"expo start"}}"#,
        )
        .unwrap();
        fs::write(
            tmp.path().join("app.json"),
            r#"{"expo":{"name":"DC","slug":"dc","scheme":"dcapp","newArchEnabled":true}}"#,
        )
        .unwrap();
        fs::write(
            tmp.path().join("eas.json"),
            r#"{"build":{"development":{},"preview":{},"production":{}}}"#,
        )
        .unwrap();
        fs::write(tmp.path().join("metro.config.js"), "module.exports = {};").unwrap();
        let info = inspect_expo_project(tmp.path()).unwrap();
        assert!(info.has_dev_client);
        assert!(info.has_metro_config);
        assert_eq!(info.new_arch_enabled, Some(true));
        assert_eq!(info.eas_profiles.len(), 3);
        let rep = crate::detect::detect_project(tmp.path(), "p1", &[], &[]);
        assert!(rep.actions.iter().any(|a| a.name == "Dev Client Mode"));
        assert!(rep.actions.iter().any(|a| a.name == "Export Static Bundle"));

        // Exercise real TCP probe against a loopback mock Metro server.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            for _ in 0..2 {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 512];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let body = if req.contains("GET /status ") {
                        "packager-status:running"
                    } else {
                        r#"[{"id":"t1"},{"id":"t2"}]"#
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                }
            }
        });
        let st = metro_probe_status(port).unwrap();
        handle.join().unwrap();
        assert!(st.running);
        assert_eq!(st.connected_targets, 2);
    }
}
