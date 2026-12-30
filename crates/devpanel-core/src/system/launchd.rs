use crate::error::{DevPanelError, Result};
use crate::models::{ReadinessProbe, SystemServiceDef, SystemServiceKind};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemServiceState {
    Running,
    Stopped,
    LoadedIdle,
    NotInstalled,
    Error,
    Unknown,
}

impl SystemServiceState {
    pub fn display_label(&self) -> &str {
        match self {
            SystemServiceState::Running => "Running",
            SystemServiceState::Stopped => "Stopped",
            SystemServiceState::LoadedIdle => "Loaded (Idle)",
            SystemServiceState::NotInstalled => "Not Installed",
            SystemServiceState::Error => "Error",
            SystemServiceState::Unknown => "Unknown",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemServiceStatus {
    pub def: SystemServiceDef,
    pub state: SystemServiceState,
    pub pid: Option<u32>,
    pub last_exit_code: Option<i32>,
    pub detail: String,
    pub plist_exists: bool,
    pub probe_healthy: Option<bool>,
    pub probe_detail: Option<String>,
    pub is_builtin: bool,
}

/// Discovers built-in macOS developer services (MySQL via Homebrew, phpMyAdmin LaunchAgent)
/// plus user-defined services from `services.toml`.
///
/// Handles both modern Homebrew `sh.brew.*` and legacy `homebrew.mxcl.*` LaunchAgent labels.
pub fn discover_system_services(user_defs: &[SystemServiceDef]) -> Vec<SystemServiceDef> {
    let mut result = Vec::new();
    let mut seen_ids = HashSet::new();

    // 1. User-defined services take priority.
    for def in user_defs {
        if seen_ids.insert(def.id.clone()) {
            result.push(def.clone());
        }
    }

    let launch_agents_dir =
        directories::BaseDirs::new().map(|b| b.home_dir().join("Library").join("LaunchAgents"));

    // 2. Built-in MySQL Homebrew service detection (prefers sh.brew.mysql, falls back to homebrew.mxcl.mysql).
    if seen_ids.insert("sys-mysql".to_string()) {
        let (label, plist_path) = find_brew_service_agent(
            launch_agents_dir.as_deref(),
            &[
                "sh.brew.mysql",
                "homebrew.mxcl.mysql",
                "sh.brew.mysql@8.4",
                "homebrew.mxcl.mysql@8.4",
            ],
        );
        result.push(SystemServiceDef {
            id: "sys-mysql".to_string(),
            name: "MySQL (Homebrew)".to_string(),
            kind: SystemServiceKind::Homebrew,
            launchd_label: label,
            brew_formula: Some("mysql".to_string()),
            plist_path,
            port: Some(3306),
            url: None,
            readiness_probe: Some(ReadinessProbe::Tcp {
                host: "127.0.0.1".to_string(),
                port: 3306,
                timeout_ms: 1_500,
                interval_ms: 500,
                max_wait_ms: 10_000,
            }),
            description: Some("Local MySQL server managed via Homebrew LaunchAgent.".to_string()),
        });
    }

    // 3. Built-in phpMyAdmin LaunchAgent detection.
    if seen_ids.insert("sys-phpmyadmin".to_string()) {
        let (label, plist_path, port) = find_phpmyadmin_agent(launch_agents_dir.as_deref());
        let effective_port = port.unwrap_or(8080);
        result.push(SystemServiceDef {
            id: "sys-phpmyadmin".to_string(),
            name: "phpMyAdmin (LaunchAgent)".to_string(),
            kind: SystemServiceKind::LaunchAgent,
            launchd_label: label,
            brew_formula: None,
            plist_path,
            port: Some(effective_port),
            url: Some(format!("http://127.0.0.1:{effective_port}")),
            readiness_probe: Some(ReadinessProbe::Http {
                url: format!("http://127.0.0.1:{effective_port}/"),
                expected_status_min: 200,
                expected_status_max: 399,
                timeout_ms: 1_500,
                interval_ms: 500,
                max_wait_ms: 10_000,
            }),
            description: Some(
                "Local phpMyAdmin web interface managed via user LaunchAgent.".to_string(),
            ),
        });
    }

    // 4. Auto-discover additional Homebrew database/cache services installed in ~/Library/LaunchAgents.
    if let Some(dir) = launch_agents_dir
        && let Ok(entries) = fs::read_dir(dir)
    {
        let mut extras: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                if path.extension().and_then(|x| x.to_str()) != Some("plist") {
                    return None;
                }
                let stem = path.file_stem()?.to_str()?.to_string();
                if stem.contains("mysql") || stem.contains("phpmyadmin") {
                    return None;
                }
                let formula = stem
                    .strip_prefix("sh.brew.")
                    .or_else(|| stem.strip_prefix("homebrew.mxcl."))?;
                if formula.starts_with("postgresql")
                    || formula.starts_with("redis")
                    || formula.starts_with("mariadb")
                {
                    return Some((formula.to_string(), path));
                }
                None
            })
            .collect();
        extras.sort_by(|a, b| a.0.cmp(&b.0));

        for (formula, plist_path) in extras {
            let id = format!("sys-brew-{}", formula.replace(['@', '.'], "-"));
            if !seen_ids.insert(id.clone()) {
                continue;
            }
            let label = plist_path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string);
            let port = if formula.starts_with("postgresql") {
                Some(5432)
            } else if formula.starts_with("redis") {
                Some(6379)
            } else if formula.starts_with("mariadb") {
                Some(3306)
            } else {
                None
            };
            result.push(SystemServiceDef {
                id,
                name: format!("{formula} (Homebrew)"),
                kind: SystemServiceKind::Homebrew,
                launchd_label: label,
                brew_formula: Some(formula.clone()),
                plist_path: Some(plist_path),
                port,
                url: None,
                readiness_probe: port.map(|p| ReadinessProbe::Tcp {
                    host: "127.0.0.1".into(),
                    port: p,
                    timeout_ms: 1_500,
                    interval_ms: 500,
                    max_wait_ms: 10_000,
                }),
                description: Some(format!("Auto-detected Homebrew service '{formula}'.")),
            });
        }
    }

    result
}

fn find_brew_service_agent(
    dir: Option<&Path>,
    candidates: &[&str],
) -> (Option<String>, Option<PathBuf>) {
    if let Some(d) = dir {
        for label in candidates {
            let p = d.join(format!("{label}.plist"));
            if p.is_file() {
                return (Some((*label).to_string()), Some(p));
            }
        }
    }
    (Some(candidates[0].to_string()), None)
}

fn find_phpmyadmin_agent(dir: Option<&Path>) -> (Option<String>, Option<PathBuf>, Option<u16>) {
    if let Some(d) = dir
        && let Ok(entries) = fs::read_dir(d)
    {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("plist") {
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !name.to_lowercase().contains("phpmyadmin") {
                continue;
            }
            let (label, port) = parse_plist_label_and_port(&path);
            let effective_label = label.or_else(|| {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .map(str::to_string)
            });
            return (effective_label, Some(path), port);
        }
    }
    (Some("local.phpmyadmin".to_string()), None, Some(8080))
}

/// Parses a LaunchAgent plist for its `Label` and any `host:port` argument (e.g. `php -S 127.0.0.1:8080`).
pub fn parse_plist_label_and_port(path: &Path) -> (Option<String>, Option<u16>) {
    let Ok(val) = plist::Value::from_file(path) else {
        return (None, None);
    };
    let Some(dict) = val.as_dictionary() else {
        return (None, None);
    };
    let label = dict
        .get("Label")
        .and_then(|v| v.as_string())
        .map(str::to_string);
    let port = dict
        .get("ProgramArguments")
        .and_then(|v| v.as_array())
        .and_then(|args| {
            for arg in args {
                if let Some(s) = arg.as_string()
                    && let Some((_, p)) = s.rsplit_once(':')
                    && let Ok(num) = p.parse::<u16>()
                    && num > 0
                {
                    return Some(num);
                }
            }
            None
        });
    (label, port)
}

/// Fast batch inspection of all LaunchAgents in the current GUI domain via `launchctl list`.
pub fn query_launchctl_snapshot() -> std::collections::HashMap<String, (Option<u32>, Option<i32>)> {
    let mut map = std::collections::HashMap::new();
    let Ok(output) = Command::new("/bin/launchctl").arg("list").output() else {
        return map;
    };
    if !output.status.success() {
        return map;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines().skip(1) {
        let mut cols = line.split_whitespace();
        let (Some(pid_s), Some(exit_s), Some(label)) = (cols.next(), cols.next(), cols.next())
        else {
            continue;
        };
        let pid = pid_s.parse::<u32>().ok();
        let exit_code = exit_s.parse::<i32>().ok();
        map.insert(label.to_string(), (pid, exit_code));
    }
    map
}

/// Queries live status for a single system service without mutating anything.
pub fn inspect_system_service(
    def: &SystemServiceDef,
    launchctl_snap: &std::collections::HashMap<String, (Option<u32>, Option<i32>)>,
    is_builtin: bool,
) -> SystemServiceStatus {
    let plist_exists = def.plist_path.as_ref().is_some_and(|p| p.is_file());

    if let Some(ref label) = def.launchd_label
        && let Some((pid, last_exit)) = launchctl_snap.get(label)
    {
        let state = if pid.is_some() {
            SystemServiceState::Running
        } else if last_exit.is_some_and(|c| c != 0) {
            SystemServiceState::Error
        } else {
            SystemServiceState::LoadedIdle
        };
        let detail = match (&state, pid, last_exit) {
            (SystemServiceState::Running, Some(p), _) => {
                format!("launchd '{label}' running (pid {p})")
            }
            (SystemServiceState::Error, _, Some(c)) => {
                format!("launchd '{label}' exited with status {c}")
            }
            _ => format!("launchd '{label}' loaded (idle)"),
        };
        return SystemServiceStatus {
            def: def.clone(),
            state,
            pid: *pid,
            last_exit_code: *last_exit,
            detail,
            plist_exists,
            probe_healthy: None,
            probe_detail: None,
            is_builtin,
        };
    }

    if plist_exists {
        return SystemServiceStatus {
            def: def.clone(),
            state: SystemServiceState::Stopped,
            pid: None,
            last_exit_code: None,
            detail: "LaunchAgent plist present, currently unloaded".into(),
            plist_exists: true,
            probe_healthy: None,
            probe_detail: None,
            is_builtin,
        };
    }

    match def.kind {
        SystemServiceKind::ExternalProbe => SystemServiceStatus {
            def: def.clone(),
            state: SystemServiceState::Unknown,
            pid: None,
            last_exit_code: None,
            detail: "External service monitored via readiness probe".into(),
            plist_exists: false,
            probe_healthy: None,
            probe_detail: None,
            is_builtin,
        },
        _ => SystemServiceStatus {
            def: def.clone(),
            state: SystemServiceState::NotInstalled,
            pid: None,
            last_exit_code: None,
            detail: "Service plist not found in ~/Library/LaunchAgents".into(),
            plist_exists: false,
            probe_healthy: None,
            probe_detail: None,
            is_builtin,
        },
    }
}

/// Starts a user-scoped LaunchAgent or Homebrew service WITHOUT `sudo`.
pub fn start_system_service(def: &SystemServiceDef) -> Result<String> {
    let uid = nix::unistd::geteuid().as_raw();
    match def.kind {
        SystemServiceKind::Homebrew => {
            if let Some(ref formula) = def.brew_formula {
                validate_formula_name(formula)?;
                let brew = find_brew_binary();
                let out = Command::new(brew)
                    .args(["services", "start", formula])
                    .output()
                    .map_err(|e| DevPanelError::ExternalTool {
                        tool: "brew".into(),
                        message: e.to_string(),
                    })?;
                if out.status.success() {
                    return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
                }
                return Err(DevPanelError::ExternalTool {
                    tool: "brew".into(),
                    message: format!(
                        "{}{}",
                        String::from_utf8_lossy(&out.stderr),
                        String::from_utf8_lossy(&out.stdout)
                    )
                    .trim()
                    .to_string(),
                });
            }
            Err(DevPanelError::Validation(
                "Homebrew service is missing brew_formula".into(),
            ))
        }
        SystemServiceKind::LaunchAgent => {
            let label = def.launchd_label.as_deref().ok_or_else(|| {
                DevPanelError::Validation("LaunchAgent service missing launchd_label".into())
            })?;
            validate_launchd_label(label)?;
            let target = format!("gui/{uid}/{label}");
            // Try kickstart first if already loaded.
            if let Ok(out) = Command::new("/bin/launchctl")
                .args(["kickstart", &target])
                .output()
                && out.status.success()
            {
                return Ok(format!("Started LaunchAgent {label}"));
            }
            // Otherwise bootstrap from user plist path if present and valid.
            if let Some(ref plist_path) = def.plist_path {
                let is_plist_ext = plist_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("plist"));
                let is_regular = fs::symlink_metadata(plist_path)
                    .map(|m| m.file_type().is_file())
                    .unwrap_or(false);
                if !is_plist_ext || !is_regular {
                    return Err(DevPanelError::Security(format!(
                        "Refusing to bootstrap LaunchAgent from invalid plist path '{}'",
                        plist_path.display()
                    )));
                }
                let domain = format!("gui/{uid}");
                let out = Command::new("/bin/launchctl")
                    .args(["bootstrap", &domain, &plist_path.to_string_lossy()])
                    .output()
                    .map_err(|e| DevPanelError::ExternalTool {
                        tool: "launchctl".into(),
                        message: e.to_string(),
                    })?;
                if out.status.success() {
                    return Ok(format!("Bootstrapped LaunchAgent {label}"));
                }
                return Err(DevPanelError::ExternalTool {
                    tool: "launchctl".into(),
                    message: String::from_utf8_lossy(&out.stderr).trim().to_string(),
                });
            }
            Err(DevPanelError::NotFound(format!(
                "LaunchAgent plist not found for '{label}'"
            )))
        }
        SystemServiceKind::ExternalProbe => Err(DevPanelError::Validation(
            "External probe-only services are monitored but not started directly.".into(),
        )),
    }
}

/// Stops a user-scoped LaunchAgent or Homebrew service WITHOUT `sudo`.
pub fn stop_system_service(def: &SystemServiceDef) -> Result<String> {
    let uid = nix::unistd::geteuid().as_raw();
    match def.kind {
        SystemServiceKind::Homebrew => {
            if let Some(ref formula) = def.brew_formula {
                validate_formula_name(formula)?;
                let brew = find_brew_binary();
                let out = Command::new(brew)
                    .args(["services", "stop", formula])
                    .output()
                    .map_err(|e| DevPanelError::ExternalTool {
                        tool: "brew".into(),
                        message: e.to_string(),
                    })?;
                if out.status.success() {
                    return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
                }
                return Err(DevPanelError::ExternalTool {
                    tool: "brew".into(),
                    message: String::from_utf8_lossy(&out.stderr).trim().to_string(),
                });
            }
            Err(DevPanelError::Validation(
                "Homebrew service missing brew_formula".into(),
            ))
        }
        SystemServiceKind::LaunchAgent => {
            let label = def.launchd_label.as_deref().ok_or_else(|| {
                DevPanelError::Validation("LaunchAgent service missing launchd_label".into())
            })?;
            validate_launchd_label(label)?;
            let target = format!("gui/{uid}/{label}");
            let out = Command::new("/bin/launchctl")
                .args(["bootout", &target])
                .output()
                .map_err(|e| DevPanelError::ExternalTool {
                    tool: "launchctl".into(),
                    message: e.to_string(),
                })?;
            if out.status.success() {
                return Ok(format!("Stopped LaunchAgent {label}"));
            }
            Err(DevPanelError::ExternalTool {
                tool: "launchctl".into(),
                message: String::from_utf8_lossy(&out.stderr).trim().to_string(),
            })
        }
        SystemServiceKind::ExternalProbe => Err(DevPanelError::Validation(
            "External probe-only services cannot be stopped by DevPanel.".into(),
        )),
    }
}

pub fn restart_system_service(def: &SystemServiceDef) -> Result<String> {
    let uid = nix::unistd::geteuid().as_raw();
    match def.kind {
        SystemServiceKind::Homebrew => {
            if let Some(ref formula) = def.brew_formula {
                validate_formula_name(formula)?;
                let brew = find_brew_binary();
                let out = Command::new(brew)
                    .args(["services", "restart", formula])
                    .output()
                    .map_err(|e| DevPanelError::ExternalTool {
                        tool: "brew".into(),
                        message: e.to_string(),
                    })?;
                if out.status.success() {
                    return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
                }
                return Err(DevPanelError::ExternalTool {
                    tool: "brew".into(),
                    message: String::from_utf8_lossy(&out.stderr).trim().to_string(),
                });
            }
            Err(DevPanelError::Validation("Missing brew_formula".into()))
        }
        SystemServiceKind::LaunchAgent => {
            let label = def
                .launchd_label
                .as_deref()
                .ok_or_else(|| DevPanelError::Validation("Missing launchd_label".into()))?;
            validate_launchd_label(label)?;
            let target = format!("gui/{uid}/{label}");
            let out = Command::new("/bin/launchctl")
                .args(["kickstart", "-k", &target])
                .output()
                .map_err(|e| DevPanelError::ExternalTool {
                    tool: "launchctl".into(),
                    message: e.to_string(),
                })?;
            if out.status.success() {
                return Ok(format!("Restarted LaunchAgent {label}"));
            }
            // Fallback to start if unloaded.
            start_system_service(def)
        }
        SystemServiceKind::ExternalProbe => Err(DevPanelError::Validation(
            "External probe-only services cannot be restarted directly.".into(),
        )),
    }
}

fn find_brew_binary() -> &'static str {
    if Path::new("/opt/homebrew/bin/brew").is_file() {
        "/opt/homebrew/bin/brew"
    } else if Path::new("/usr/local/bin/brew").is_file() {
        "/usr/local/bin/brew"
    } else {
        "brew"
    }
}

fn validate_formula_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.starts_with('-')
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '@' | '.'))
    {
        return Err(DevPanelError::Security(format!(
            "Invalid Homebrew formula name '{name}'"
        )));
    }
    Ok(())
}

fn validate_launchd_label(label: &str) -> Result<()> {
    if label.is_empty()
        || label.starts_with('-')
        || label.contains("..")
        || !label
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@'))
    {
        return Err(DevPanelError::Security(format!(
            "Invalid LaunchAgent label '{label}'"
        )));
    }
    Ok(())
}
