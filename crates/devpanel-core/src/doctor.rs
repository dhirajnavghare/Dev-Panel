use crate::config::AppPaths;
use crate::models::{Project, ServiceLifecycle, ServiceRuntimeStatus};
use crate::runtimes::RuntimeInventory;
use crate::security::SecretRedactor;
use crate::system::{DockerStatusReport, PortListener, SystemServiceStatus};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckSeverity {
    Ok,
    Warning,
    Error,
}

impl CheckSeverity {
    pub fn display_label(&self) -> &str {
        match self {
            CheckSeverity::Ok => "OK",
            CheckSeverity::Warning => "Warning",
            CheckSeverity::Error => "Issue",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthCheckItem {
    pub id: String,
    pub category: String,
    pub title: String,
    pub severity: CheckSeverity,
    pub detail: String,
    pub remediation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorReport {
    pub generated_at: DateTime<Utc>,
    pub overall_ok: bool,
    pub ok_count: usize,
    pub warning_count: usize,
    pub error_count: usize,
    pub checks: Vec<HealthCheckItem>,
}

/// Plain-English failure diagnosis paired with an actionable next step.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FailureDiagnosis {
    pub code: String,
    pub title: String,
    pub explanation: String,
    pub suggested_fix: String,
}

/// Runs comprehensive, strictly read-only environment health checks.
#[allow(clippy::too_many_arguments)]
pub fn run_doctor(
    paths: &AppPaths,
    shell_env_ok: bool,
    shell_name: &str,
    uds_listening: bool,
    projects: &[Project],
    statuses: &std::collections::BTreeMap<String, ServiceRuntimeStatus>,
    system_services: &[SystemServiceStatus],
    ports: &[PortListener],
    docker: &DockerStatusReport,
    runtimes: &RuntimeInventory,
) -> DoctorReport {
    let mut checks = Vec::new();

    // 1. Config & permissions health
    let dir_mode_ok = check_private_dir_mode(&paths.config_dir);
    checks.push(HealthCheckItem {
        id: "config-dir".into(),
        category: "Security".into(),
        title: "Configuration Directory Permissions".into(),
        severity: if dir_mode_ok {
            CheckSeverity::Ok
        } else {
            CheckSeverity::Warning
        },
        detail: format!("{}", paths.config_dir.display()),
        remediation: (!dir_mode_ok).then(|| {
            "Run `chmod 700 ~/.config/devpanel` or restart DevPanel to tighten permissions.".into()
        }),
    });

    // 2. UDS socket path length & listener state
    let sock_len = paths.socket_path.to_string_lossy().len();
    let sock_ok = uds_listening && sock_len < 100;
    checks.push(HealthCheckItem {
        id: "mcp-uds".into(),
        category: "MCP".into(),
        title: "Local UDS IPC Socket".into(),
        severity: if sock_ok {
            CheckSeverity::Ok
        } else if sock_len >= 100 {
            CheckSeverity::Error
        } else {
            CheckSeverity::Warning
        },
        detail: format!("{} ({sock_len} bytes)", paths.socket_path.display()),
        remediation: if sock_len >= 100 {
            Some("macOS limits Unix socket paths to 104 bytes. Set DEVPANEL_CONFIG_DIR to a shorter path.".into())
        } else if !uds_listening {
            Some("UDS IPC is disabled or failed to bind. Check mcp.uds_enabled in config.toml.".into())
        } else {
            None
        },
    });

    // 3. Login-shell PATH capture
    checks.push(HealthCheckItem {
        id: "shell-env".into(),
        category: "Environment".into(),
        title: "Login-Shell Environment".into(),
        severity: if shell_env_ok {
            CheckSeverity::Ok
        } else {
            CheckSeverity::Warning
        },
        detail: format!("Shell: {shell_name}"),
        remediation: (!shell_env_ok)
            .then(|| "Click 'Refresh Env' in Runtimes & Env, or inspect your shell profile for blocking prompts.".into()),
    });

    // 4. Homebrew check
    let brew_present =
        Path::new("/opt/homebrew/bin/brew").is_file() || Path::new("/usr/local/bin/brew").is_file();
    checks.push(HealthCheckItem {
        id: "homebrew".into(),
        category: "Toolchain".into(),
        title: "Homebrew Package Manager".into(),
        severity: if brew_present {
            CheckSeverity::Ok
        } else {
            CheckSeverity::Warning
        },
        detail: if brew_present {
            "Homebrew detected".into()
        } else {
            "Homebrew not found at standard paths".into()
        },
        remediation: (!brew_present)
            .then(|| "Install Homebrew from https://brew.sh if you want managed local MySQL, PostgreSQL, or Redis.".into()),
    });

    // 5. Docker daemon availability
    let needs_docker = projects.iter().any(|p| {
        p.detected_stacks
            .contains(&crate::models::StackKind::DockerCompose)
    });
    checks.push(HealthCheckItem {
        id: "docker".into(),
        category: "Containers".into(),
        title: "Docker Daemon Availability".into(),
        severity: if docker.any_daemon_ready {
            CheckSeverity::Ok
        } else if needs_docker {
            CheckSeverity::Error
        } else {
            CheckSeverity::Warning
        },
        detail: docker
            .summary_warning
            .clone()
            .unwrap_or_else(|| "Container daemon responding to /_ping".into()),
        remediation: docker.summary_warning.clone(),
    });

    // 6. Runtimes summary & pinned-version mismatch checks
    checks.push(HealthCheckItem {
        id: "runtimes-summary".into(),
        category: "Runtimes".into(),
        title: "Detected Node.js & Java Runtimes".into(),
        severity: if runtimes.node.is_empty() && runtimes.java.is_empty() {
            CheckSeverity::Warning
        } else {
            CheckSeverity::Ok
        },
        detail: format!(
            "{} Node.js version(s), {} Java JDK(s) found",
            runtimes.node.len(),
            runtimes.java.len()
        ),
        remediation: (runtimes.node.is_empty() && runtimes.java.is_empty()).then(|| {
            "Install Node.js or OpenJDK via Homebrew, nvm, fnm, mise, asdf, or SDKMAN.".into()
        }),
    });

    for proj in projects {
        if let Some(ref req_node) = proj.runtime.node_version {
            let needle = req_node.trim_start_matches('v');
            let matched = runtimes
                .node
                .iter()
                .any(|n| n.id == *req_node || n.version == needle || n.version.starts_with(needle));
            if !matched {
                checks.push(HealthCheckItem {
                    id: format!("node-pin-{}", proj.id),
                    category: "Runtimes".into(),
                    title: format!("Missing Node.js version for '{}'", proj.name),
                    severity: CheckSeverity::Warning,
                    detail: format!("Project requests Node '{req_node}', which was not found locally."),
                    remediation: Some("Install the requested version or pick an available Node version in the project header.".into()),
                });
            }
        }
        if let Some(ref req_java) = proj.runtime.java_version {
            let matched = runtimes.java.iter().any(|j| {
                j.id == *req_java || j.version == *req_java || j.version.starts_with(req_java)
            });
            if !matched {
                checks.push(HealthCheckItem {
                    id: format!("java-pin-{}", proj.id),
                    category: "Runtimes".into(),
                    title: format!("Missing Java version for '{}'", proj.name),
                    severity: CheckSeverity::Warning,
                    detail: format!("Project requests Java '{req_java}', which was not found locally."),
                    remediation: Some("Install the requested JDK or select an installed JDK in the project header.".into()),
                });
            }
        }
    }

    // 6b. Comprehensive CLI developer tool inventory (zero subprocess spawning)
    const KNOWN_TOOLS: &[&str] = &[
        "git", "node", "npm", "pnpm", "yarn", "bun", "python3", "mkdocs", "uvicorn", "cargo",
        "rustc", "trunk", "java", "mvn", "gradle", "php", "composer", "docker", "maestro",
        "gitleaks", "caddy", "nginx", "make", "ollama", "adb", "xcrun",
    ];
    let mut found_tools = Vec::new();
    let mut missing_tools = Vec::new();
    for tool in KNOWN_TOOLS {
        if find_executable_fast(tool) {
            found_tools.push(*tool);
        } else {
            missing_tools.push(*tool);
        }
    }
    checks.push(HealthCheckItem {
        id: "cli-tools".into(),
        category: "Toolchain".into(),
        title: format!(
            "Detected Developer Tools ({}/{})",
            found_tools.len(),
            KNOWN_TOOLS.len()
        ),
        severity: if found_tools.len() >= 4 {
            CheckSeverity::Ok
        } else {
            CheckSeverity::Warning
        },
        detail: format!(
            "Installed: {}{}",
            found_tools.join(", "),
            if missing_tools.is_empty() {
                String::new()
            } else {
                format!(" | Not found: {}", missing_tools.join(", "))
            }
        ),
        remediation: (!missing_tools.is_empty()).then(|| {
            "Optional tools are only needed for projects that use them (e.g. `brew install pnpm mkdocs gitleaks ollama`).".into()
        }),
    });

    // 7. Unapproved repository commands
    let unapproved_count: usize = projects
        .iter()
        .flat_map(|p| p.services.iter())
        .filter(|s| !s.approval.approved)
        .count();
    checks.push(HealthCheckItem {
        id: "approvals".into(),
        category: "Security".into(),
        title: "Command Approval Gate".into(),
        severity: if unapproved_count == 0 {
            CheckSeverity::Ok
        } else {
            CheckSeverity::Warning
        },
        detail: if unapproved_count == 0 {
            "All configured services are explicitly reviewed and approved.".into()
        } else {
            format!(
                "{unapproved_count} service command(s) await explicit user approval before running."
            )
        },
        remediation: (unapproved_count > 0)
            .then(|| "Review and click 'Approve Command' on each service you trust.".into()),
    });

    // 8. Port conflicts across external processes
    let conflicts: Vec<&PortListener> = ports
        .iter()
        .filter(|p| p.conflicts_with_service_id.is_some())
        .collect();
    if !conflicts.is_empty() {
        for c in conflicts.iter().take(5) {
            checks.push(HealthCheckItem {
                id: format!("port-conflict-{}", c.port),
                category: "Ports".into(),
                title: format!("Port {} Conflict", c.port),
                severity: CheckSeverity::Warning,
                detail: format!(
                    "Held by external process '{}' (PID {}) on {}",
                    c.process_name, c.pid, c.bind_addr
                ),
                remediation: Some("Open 'Ports & Conflicts' to switch to a free port or stop a user-owned process.".into()),
            });
        }
    }

    // 9. Failing managed services
    let failed_count = statuses
        .values()
        .filter(|st| {
            matches!(
                st.lifecycle,
                ServiceLifecycle::Crashed
                    | ServiceLifecycle::Failed
                    | ServiceLifecycle::PortConflict
                    | ServiceLifecycle::BlockedByDependency
            )
        })
        .count();
    if failed_count > 0 {
        checks.push(HealthCheckItem {
            id: "failing-services".into(),
            category: "Services".into(),
            title: format!("{failed_count} Managed Service(s) Need Attention"),
            severity: CheckSeverity::Error,
            detail: "One or more services crashed, failed, hit a port conflict, or are blocked by a dependency.".into(),
            remediation: Some("Inspect each flagged service's diagnosis banner and logs.".into()),
        });
    }

    // 10. System services probe check
    let sys_down = system_services
        .iter()
        .filter(|s| s.probe_healthy == Some(false) && s.plist_exists)
        .count();
    if sys_down > 0 {
        checks.push(HealthCheckItem {
            id: "sys-probes".into(),
            category: "System".into(),
            title: format!("{sys_down} Installed System Service Probe(s) Failing"),
            severity: CheckSeverity::Warning,
            detail: "An installed Homebrew or LaunchAgent service is not responding on its expected port/URL.".into(),
            remediation: Some("Open 'System Services' to start or restart the affected agent.".into()),
        });
    }

    let ok_count = checks
        .iter()
        .filter(|c| c.severity == CheckSeverity::Ok)
        .count();
    let warning_count = checks
        .iter()
        .filter(|c| c.severity == CheckSeverity::Warning)
        .count();
    let error_count = checks
        .iter()
        .filter(|c| c.severity == CheckSeverity::Error)
        .count();

    DoctorReport {
        generated_at: Utc::now(),
        overall_ok: error_count == 0,
        ok_count,
        warning_count,
        error_count,
        checks,
    }
}

/// Analyzes error text and recent service log lines to produce a plain-English diagnosis.
pub fn diagnose_failure(error_text: &str, recent_logs: &[String]) -> Option<FailureDiagnosis> {
    let mut combined = error_text.to_lowercase();
    for line in recent_logs.iter().rev().take(40) {
        combined.push('\n');
        combined.push_str(&line.to_lowercase());
    }

    if combined.contains("eaddrinuse")
        || combined.contains("address already in use")
        || combined.contains("port conflict")
        || combined.contains("port is already allocated")
    {
        return Some(FailureDiagnosis {
            code: "port_in_use".into(),
            title: "Port already in use".into(),
            explanation: "Another process is already listening on this service's configured port.".into(),
            suggested_fix: "Open Ports & Conflicts to switch to a free port or safely stop the conflicting user-owned process.".into(),
        });
    }

    if combined.contains("cannot connect to the docker daemon")
        || combined.contains("docker.sock")
        || combined.contains("is the docker daemon running")
    {
        return Some(FailureDiagnosis {
            code: "docker_unavailable".into(),
            title: "Docker daemon unavailable".into(),
            explanation: "The container runtime socket did not respond when starting this service.".into(),
            suggested_fix: "Start Docker Desktop, OrbStack, or run `colima start`, then click Re-check Docker in System Services.".into(),
        });
    }

    if combined.contains("java_home")
        || combined.contains("unsupportedclassversionerror")
        || combined.contains("release version")
        || combined.contains("no java runtime present")
    {
        return Some(FailureDiagnosis {
            code: "java_version_mismatch".into(),
            title: "Java / JDK mismatch".into(),
            explanation:
                "The project requires a different JDK version or JAVA_HOME could not be resolved."
                    .into(),
            suggested_fix:
                "Select the matching JDK in the project header dropdown and click Refresh Env."
                    .into(),
        });
    }

    if combined.contains("cannot find module")
        || combined.contains("node_modules")
        || combined.contains("err_module_not_found")
    {
        return Some(FailureDiagnosis {
            code: "node_deps_missing".into(),
            title: "Missing Node.js dependencies".into(),
            explanation: "A required package or dependency was not found in node_modules.".into(),
            suggested_fix: "Run your package manager install command (npm/pnpm/yarn/bun install) as an approved custom action.".into(),
        });
    }

    if combined.contains("vendor/autoload.php")
        || combined.contains("class \"") && combined.contains("not found")
    {
        return Some(FailureDiagnosis {
            code: "php_deps_missing".into(),
            title: "Missing PHP Composer dependencies".into(),
            explanation: "Composer's autoloader or a PHP vendor package appears missing.".into(),
            suggested_fix:
                "Run `composer install` in the project directory via an approved custom action."
                    .into(),
        });
    }

    if combined.contains("enoent")
        || combined.contains("command not found")
        || combined.contains("no such file or directory")
        || combined.contains("failed to spawn")
    {
        return Some(FailureDiagnosis {
            code: "binary_not_found".into(),
            title: "Executable or script not found".into(),
            explanation: "DevPanel could not locate the configured binary or working path in the captured PATH.".into(),
            suggested_fix: "Click Refresh Env in Runtimes & Env, or edit the service command/path to match your installed toolchain.".into(),
        });
    }

    if combined.contains("eacces") || combined.contains("permission denied") {
        return Some(FailureDiagnosis {
            code: "permission_denied".into(),
            title: "Permission denied".into(),
            explanation: "The command lacks execute or filesystem permissions for a required file or port (< 1024).".into(),
            suggested_fix: "Ensure scripts like `./mvnw` or `./gradlew` are executable (`chmod +x`), and use non-privileged ports >= 1024.".into(),
        });
    }

    if combined.contains("econnrefused") || combined.contains("connection refused") {
        return Some(FailureDiagnosis {
            code: "upstream_refused".into(),
            title: "Database or dependency refused connection".into(),
            explanation: "The service tried to reach a database, cache, or API that is not currently accepting connections.".into(),
            suggested_fix: "Verify MySQL, PostgreSQL, or Redis is running in System Services, and configure service dependencies if needed.".into(),
        });
    }

    if combined.contains("out of memory")
        || combined.contains("java heap space")
        || combined.contains("heap out of memory")
    {
        return Some(FailureDiagnosis {
            code: "oom".into(),
            title: "Out of memory".into(),
            explanation: "The process exhausted its allocated RAM or runtime heap limit.".into(),
            suggested_fix: "Increase runtime heap flags (e.g. NODE_OPTIONS=--max-old-space-size=4096 or -Xmx) in service environment variables.".into(),
        });
    }

    None
}

/// Builds a strictly secret-redacted diagnostic report suitable for pasting into GitHub issues.
pub fn format_redacted_diagnostics_report(
    report: &DoctorReport,
    app_version: &str,
    redactor: &SecretRedactor,
) -> String {
    let mut out = String::new();
    out.push_str(&format!("DevPanel v{app_version} Diagnostics Report\n"));
    out.push_str(&format!(
        "Generated: {}\nOS: {} ({})\nSummary: {} OK, {} Warning, {} Issue\n\n",
        report.generated_at.to_rfc3339(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        report.ok_count,
        report.warning_count,
        report.error_count,
    ));
    for c in &report.checks {
        out.push_str(&format!(
            "[{}] {} — {}: {}\n",
            c.severity.display_label(),
            c.category,
            c.title,
            c.detail
        ));
        if let Some(ref rem) = c.remediation {
            out.push_str(&format!("    Fix: {rem}\n"));
        }
    }
    redactor.redact(&out)
}

#[cfg(unix)]
fn check_private_dir_mode(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| (m.permissions().mode() & 0o077) == 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn check_private_dir_mode(_path: &Path) -> bool {
    true
}

fn find_executable_fast(tool: &str) -> bool {
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if dir.join(tool).is_file() {
                return true;
            }
        }
    }
    let mut extra = vec![
        std::path::PathBuf::from("/opt/homebrew/bin"),
        std::path::PathBuf::from("/usr/local/bin"),
        std::path::PathBuf::from("/usr/bin"),
    ];
    if let Some(base) = directories::BaseDirs::new() {
        let h = base.home_dir();
        extra.push(h.join(".cargo/bin"));
        extra.push(h.join(".maestro/bin"));
        extra.push(h.join("Library/Android/sdk/platform-tools"));
        extra.push(h.join(".nvm/current/bin"));
    }
    extra.iter().any(|d| d.join(tool).is_file())
}
