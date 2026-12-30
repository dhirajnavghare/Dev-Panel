use crate::security::env_file::is_secret_key;
use std::collections::BTreeMap;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Captured login-shell environment variables for Finder/Spotlight launched apps.
/// Ensures Homebrew, nvm, SDKMAN, cargo, php, etc. are visible on `PATH`.
#[derive(Debug, Clone, Default)]
pub struct LoginShellEnv {
    pub shell: String,
    pub path: String,
    pub vars: BTreeMap<String, String>,
    pub captured_ok: bool,
    pub note: Option<String>,
}

impl LoginShellEnv {
    /// Captures environment from the user's login shell with a strict timeout.
    /// Never logs raw secret values.
    pub fn capture(preferred_shell: Option<&str>) -> Self {
        let shell = preferred_shell
            .map(str::to_string)
            .or_else(|| std::env::var("SHELL").ok())
            .filter(|s| !s.trim().is_empty() && std::path::Path::new(s).exists())
            .unwrap_or_else(|| {
                if std::path::Path::new("/bin/zsh").exists() {
                    "/bin/zsh".to_string()
                } else {
                    "/bin/bash".to_string()
                }
            });

        // `-l` loads login profile; `-c 'env -0'` emits NUL-delimited entries cleanly.
        let mut child = match Command::new(&shell)
            .args(["-l", "-c", "env -0"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                return Self::fallback(
                    shell,
                    format!("Failed to launch login shell ({e}); using inherited environment."),
                );
            }
        };

        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Self::fallback(shell, "Login shell stdout unavailable".into());
        };
        // Drain stdout concurrently on a worker thread so large login profiles never deadlock on the pipe buffer.
        let reader_handle = std::thread::spawn(move || {
            use std::io::Read;
            let mut bytes = Vec::new();
            let _ = stdout
                .by_ref()
                .take(2 * 1024 * 1024)
                .read_to_end(&mut bytes);
            bytes
        });

        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        let _ = reader_handle.join();
                        return Self::fallback(
                            shell,
                            format!(
                                "Login shell exited with {status}; using inherited environment."
                            ),
                        );
                    }
                    break;
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = reader_handle.join();
                        return Self::fallback(
                            shell,
                            "Login shell capture timed out after 4s; using inherited environment."
                                .into(),
                        );
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(e) => {
                    let _ = reader_handle.join();
                    return Self::fallback(shell, format!("Login shell wait error: {e}"));
                }
            }
        }

        let bytes = reader_handle.join().unwrap_or_default();

        let mut vars = BTreeMap::new();
        for chunk in bytes.split(|b| *b == 0) {
            if chunk.is_empty() {
                continue;
            }
            let entry = String::from_utf8_lossy(chunk);
            if let Some((k, v)) = entry.split_once('=')
                && !k.is_empty()
            {
                vars.insert(k.to_string(), v.to_string());
            }
        }

        // Ensure standard Homebrew paths are present even on minimal profiles.
        let path = augment_macos_path(
            vars.get("PATH")
                .cloned()
                .unwrap_or_else(|| std::env::var("PATH").unwrap_or_default()),
        );
        vars.insert("PATH".to_string(), path.clone());

        Self {
            shell,
            path,
            vars,
            captured_ok: true,
            note: None,
        }
    }

    pub fn fallback(shell: String, note: String) -> Self {
        let mut vars: BTreeMap<String, String> = std::env::vars().collect();
        let path = augment_macos_path(vars.get("PATH").cloned().unwrap_or_default());
        vars.insert("PATH".to_string(), path.clone());
        Self {
            shell,
            path,
            vars,
            captured_ok: false,
            note: Some(note),
        }
    }

    /// Returns safe non-secret summary entries for UI diagnostics.
    pub fn redacted_summary(&self) -> Vec<(String, String)> {
        self.vars
            .iter()
            .filter(|(k, _)| {
                matches!(
                    k.as_str(),
                    "PATH"
                        | "SHELL"
                        | "HOME"
                        | "JAVA_HOME"
                        | "NVM_DIR"
                        | "SDKMAN_DIR"
                        | "GOPATH"
                        | "CARGO_HOME"
                        | "RUSTUP_HOME"
                ) || !is_secret_key(k)
            })
            .map(|(k, v)| {
                if is_secret_key(k) {
                    (k.clone(), "[REDACTED]".to_string())
                } else {
                    (k.clone(), crate::security::redact_text(v))
                }
            })
            .collect()
    }

    /// Resolves an executable name against the captured `PATH`.
    pub fn find_executable(&self, name: &str) -> Option<std::path::PathBuf> {
        let candidate = std::path::Path::new(name);
        if candidate.is_absolute() && candidate.is_file() {
            return Some(candidate.to_owned());
        }
        for dir in std::env::split_paths(&self.path) {
            let full = dir.join(name);
            if full.is_file() {
                return Some(full);
            }
        }
        None
    }
}

/// Ensures common macOS developer binary directories are included in `PATH`.
pub fn augment_macos_path(base_path: String) -> String {
    let mut parts: Vec<String> = if base_path.is_empty() {
        Vec::new()
    } else {
        base_path.split(':').map(str::to_string).collect()
    };
    let extras = [
        "/opt/homebrew/bin",
        "/opt/homebrew/sbin",
        "/usr/local/bin",
        "/usr/bin",
        "/bin",
        "/usr/sbin",
        "/sbin",
    ];
    for extra in extras {
        if !parts.iter().any(|p| p == extra) && std::path::Path::new(extra).is_dir() {
            parts.push(extra.to_string());
        }
    }
    if let Some(home) = directories::BaseDirs::new().map(|b| b.home_dir().to_owned()) {
        for rel in [".cargo/bin", ".local/bin", ".bun/bin", ".volta/bin"] {
            let full = home.join(rel);
            let s = full.to_string_lossy().into_owned();
            if full.is_dir() && !parts.iter().any(|p| p == &s) {
                parts.push(s);
            }
        }
    }
    parts.join(":")
}
