use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockerProvider {
    DockerDesktop,
    OrbStack,
    Colima,
    SystemDefault,
}

impl DockerProvider {
    pub fn display_name(&self) -> &str {
        match self {
            DockerProvider::DockerDesktop => "Docker Desktop",
            DockerProvider::OrbStack => "OrbStack",
            DockerProvider::Colima => "Colima",
            DockerProvider::SystemDefault => "Docker (default socket)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerRuntimeInfo {
    pub provider: DockerProvider,
    pub label: String,
    pub socket_path: PathBuf,
    pub cli_installed: bool,
    pub socket_exists: bool,
    pub daemon_responding: bool,
    pub is_active_context: bool,
    pub warning: Option<String>,
    pub remediation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerStatusReport {
    pub cli_path: Option<String>,
    pub active_context: Option<String>,
    pub any_daemon_ready: bool,
    pub runtimes: Vec<DockerRuntimeInfo>,
    pub summary_warning: Option<String>,
}

/// Detects Docker CLI and daemon availability across Docker Desktop, OrbStack, and Colima
/// using non-blocking Unix-socket `/_ping` checks.
pub async fn detect_docker_status() -> DockerStatusReport {
    let cli_path = find_binary("docker");
    let colima_cli = find_binary("colima").is_some();
    let orb_cli = Path::new("/Applications/OrbStack.app").exists() || find_binary("orb").is_some();
    let desktop_app = Path::new("/Applications/Docker.app").exists();

    let active_context = if cli_path.is_some() {
        detect_active_docker_context()
    } else {
        None
    };

    let home = directories::BaseDirs::new().map(|b| b.home_dir().to_owned());
    let mut candidates: Vec<(DockerProvider, String, PathBuf, bool, &'static str)> = Vec::new();

    if let Some(ref h) = home {
        candidates.push((
            DockerProvider::OrbStack,
            "OrbStack".into(),
            h.join(".orbstack/run/docker.sock"),
            orb_cli,
            "Start OrbStack from Applications or run `orb start`.",
        ));
        candidates.push((
            DockerProvider::DockerDesktop,
            "Docker Desktop".into(),
            h.join(".docker/run/docker.sock"),
            desktop_app,
            "Launch Docker Desktop from Applications to start its daemon.",
        ));

        // Discover default and named Colima profiles.
        let colima_default = h.join(".colima/default/docker.sock");
        candidates.push((
            DockerProvider::Colima,
            "Colima (default)".into(),
            colima_default,
            colima_cli,
            "Start Colima with `colima start`.",
        ));
        let colima_root = h.join(".colima");
        if let Ok(entries) = std::fs::read_dir(&colima_root) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('_') || name == "default" {
                    continue;
                }
                let sock = entry.path().join("docker.sock");
                if entry.path().is_dir() && sock.exists() {
                    candidates.push((
                        DockerProvider::Colima,
                        format!("Colima ({name})"),
                        sock,
                        colima_cli,
                        "Start this Colima profile with `colima start <profile>`.",
                    ));
                }
            }
        }
    }

    candidates.push((
        DockerProvider::SystemDefault,
        "Default (/var/run/docker.sock)".into(),
        PathBuf::from("/var/run/docker.sock"),
        cli_path.is_some(),
        "Ensure your container runtime daemon is running and symlinked to /var/run/docker.sock.",
    ));

    let mut runtimes = Vec::new();
    let mut any_daemon_ready = false;

    for (provider, label, socket_path, installed, remediation) in candidates {
        let socket_exists = socket_path.exists();
        let daemon_responding = if socket_exists {
            ping_docker_socket(&socket_path).await
        } else {
            false
        };
        if daemon_responding {
            any_daemon_ready = true;
        }
        let is_active_context = active_context.as_deref().is_some_and(|ctx| match provider {
            DockerProvider::Colima => ctx.contains("colima"),
            DockerProvider::OrbStack => ctx.contains("orbstack"),
            DockerProvider::DockerDesktop => ctx.contains("desktop"),
            DockerProvider::SystemDefault => ctx == "default",
        });

        let (warning, rem) = if daemon_responding {
            (None, None)
        } else if socket_exists {
            (
                Some(format!(
                    "{label} socket exists but daemon did not respond to /_ping."
                )),
                Some(remediation.to_string()),
            )
        } else if installed {
            (
                Some(format!(
                    "{label} is installed, but its daemon is currently stopped."
                )),
                Some(remediation.to_string()),
            )
        } else {
            (None, None)
        };

        // Keep installed/existing sockets or active context entries visible.
        if installed || socket_exists || is_active_context {
            runtimes.push(DockerRuntimeInfo {
                provider,
                label,
                socket_path,
                cli_installed: cli_path.is_some(),
                socket_exists,
                daemon_responding,
                is_active_context,
                warning,
                remediation: rem,
            });
        }
    }

    let summary_warning = if cli_path.is_none() {
        Some("Docker CLI not found. Install Docker Desktop, OrbStack, or Colima via Homebrew to use Compose services.".into())
    } else if !any_daemon_ready {
        if let Some(first_installed) = runtimes.iter().find(|r| r.remediation.is_some()) {
            Some(format!(
                "No Docker daemon is responding. {}",
                first_installed.remediation.as_deref().unwrap_or("")
            ))
        } else {
            Some(
                "No Docker daemon is responding. Start Docker Desktop, OrbStack, or Colima.".into(),
            )
        }
    } else {
        None
    };

    DockerStatusReport {
        cli_path,
        active_context,
        any_daemon_ready,
        runtimes,
        summary_warning,
    }
}

/// Sends a lightweight `GET /_ping HTTP/1.0` directly over the Unix domain socket.
pub async fn ping_docker_socket(socket_path: &Path) -> bool {
    let ping = tokio::time::timeout(Duration::from_millis(800), async {
        let mut stream = UnixStream::connect(socket_path).await?;
        stream
            .write_all(b"GET /_ping HTTP/1.0\r\nHost: localhost\r\n\r\n")
            .await?;
        let mut resp_bytes = Vec::with_capacity(256);
        let _ = stream.take(1024).read_to_end(&mut resp_bytes).await?;
        let resp = String::from_utf8_lossy(&resp_bytes);
        Ok::<bool, std::io::Error>(resp.contains("200 OK") && resp.contains("OK"))
    })
    .await;

    matches!(ping, Ok(Ok(true)))
}

fn detect_active_docker_context() -> Option<String> {
    let out = Command::new("docker")
        .args(["context", "show"])
        .output()
        .ok()?;
    if out.status.success() {
        let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !name.is_empty() {
            return Some(name);
        }
    }
    None
}

fn find_binary(name: &str) -> Option<String> {
    for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        let candidate = Path::new(dir).join(name);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().into_owned());
            }
        }
    }
    None
}
