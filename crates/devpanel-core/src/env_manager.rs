//! Development Environment Manager (`environment_service`).
//!
//! Audits Java, Node.js, PHP, Rust, Git, and Docker toolchains, detects PATH conflicts,
//! manages DevPanel user-level env overrides safely (`0600`), previews shell dotfile diffs
//! with backups before any explicit export, and compares two projects' env configs (masked).

use crate::config::atomic_write_file;
use crate::error::{DevPanelError, Result};
use crate::security::env_file::is_secret_key;
use crate::shell_env::LoginShellEnv;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCheck {
    pub ecosystem: String,
    pub tool: String,
    pub available: bool,
    pub version: Option<String>,
    pub executable: Option<PathBuf>,
    pub all_found_paths: Vec<PathBuf>,
    pub has_conflict: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DevEnvAudit {
    pub tools: Vec<ToolCheck>,
    pub rust_toolchains: Vec<String>,
    pub path_entries: Vec<String>,
    pub duplicate_path_entries: Vec<String>,
    pub missing_tools: Vec<String>,
    pub conflicts: Vec<String>,
}

/// Audits installed dev tools across Java, Node.js, PHP, Rust, Git, and Docker.
pub fn audit_dev_environment(shell_env: &LoginShellEnv) -> DevEnvAudit {
    let specs = [
        ("Java", "java", "-version"),
        ("Java", "javac", "-version"),
        ("Java", "mvn", "--version"),
        ("Java", "gradle", "--version"),
        ("Node.js", "node", "--version"),
        ("Node.js", "npm", "--version"),
        ("Node.js", "pnpm", "--version"),
        ("Node.js", "yarn", "--version"),
        ("Node.js", "bun", "--version"),
        ("PHP", "php", "-v"),
        ("PHP", "composer", "--version"),
        ("Rust", "rustup", "--version"),
        ("Rust", "rustc", "--version"),
        ("Rust", "cargo", "--version"),
        ("Core", "git", "--version"),
        ("Core", "docker", "--version"),
    ];

    let path_var = if !shell_env.path.is_empty() {
        shell_env.path.clone()
    } else {
        std::env::var("PATH").unwrap_or_default()
    };

    let mut path_entries = Vec::new();
    let mut dup_entries = Vec::new();
    let mut seen_paths = std::collections::HashSet::new();
    for entry in path_var.split(':').filter(|s| !s.is_empty()) {
        path_entries.push(entry.to_string());
        if !seen_paths.insert(entry.to_string()) && !dup_entries.contains(&entry.to_string()) {
            dup_entries.push(entry.to_string());
        }
    }

    let mut tools = Vec::new();
    let mut missing = Vec::new();
    let mut conflicts = Vec::new();

    for (eco, bin, flag) in specs {
        let found = find_all_in_path(bin, &path_var);
        let primary = found.first().cloned();
        let version = primary.as_deref().and_then(|p| read_tool_version(p, flag));
        let unique_targets: std::collections::HashSet<PathBuf> = found
            .iter()
            .map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
            .collect();
        let has_conflict = unique_targets.len() > 1;
        if primary.is_none() {
            missing.push(format!("{eco}: {bin}"));
        } else if has_conflict {
            conflicts.push(format!(
                "{bin} found at {} distinct locations on PATH",
                unique_targets.len()
            ));
        }
        tools.push(ToolCheck {
            ecosystem: eco.to_string(),
            tool: bin.to_string(),
            available: primary.is_some(),
            version,
            executable: primary,
            all_found_paths: found,
            has_conflict,
        });
    }

    let rust_toolchains = read_rust_toolchains(&path_var);

    DevEnvAudit {
        tools,
        rust_toolchains,
        path_entries,
        duplicate_path_entries: dup_entries,
        missing_tools: missing,
        conflicts,
    }
}

fn find_all_in_path(bin: &str, path_var: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in path_var.split(':').filter(|s| !s.is_empty()) {
        let candidate = Path::new(dir).join(bin);
        if candidate.is_file() && !out.contains(&candidate) {
            out.push(candidate);
        }
    }
    out
}

fn read_tool_version(exe: &Path, flag: &str) -> Option<String> {
    let out = Command::new(exe).arg(flag).output().ok()?;
    let combined = if !out.stdout.is_empty() {
        String::from_utf8_lossy(&out.stdout)
    } else {
        String::from_utf8_lossy(&out.stderr)
    };
    combined
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(100).collect())
}

fn read_rust_toolchains(path_var: &str) -> Vec<String> {
    let Some(rustup) = find_all_in_path("rustup", path_var).into_iter().next() else {
        return Vec::new();
    };
    let Ok(out) = Command::new(rustup).args(["toolchain", "list"]).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// DevPanel-managed user-level environment variable overrides (`env_overrides.toml`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserEnvOverrides {
    #[serde(default)]
    pub vars: BTreeMap<String, String>,
    #[serde(default)]
    pub path_prepend: Vec<String>,
}

impl UserEnvOverrides {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        for k in self.vars.keys() {
            validate_env_key(k)?;
        }
        let body = toml::to_string_pretty(self)
            .map_err(|e| DevPanelError::Serialization(e.to_string()))?;
        atomic_write_file(path, body.as_bytes(), 0o600)
    }

    /// Generates an explicit POSIX-safe shell-export preview block before writing anywhere.
    /// Uses single-quoting so `$`, backticks, quotes, and command substitution cannot execute.
    pub fn preview_shell_block(&self) -> String {
        let mut lines = vec!["# >>> DevPanel managed environment >>>".to_string()];
        if !self.path_prepend.is_empty() {
            let joined = self.path_prepend.join(":");
            let quoted = shell_single_quote(&joined);
            lines.push(format!("export PATH={quoted}:\"$PATH\""));
        }
        for (k, v) in &self.vars {
            let quoted = shell_single_quote(v);
            lines.push(format!("export {k}={quoted}"));
        }
        lines.push("# <<< DevPanel managed environment <<<".to_string());
        lines.join("\n")
    }
}

/// Quotes a string safely for POSIX shells (`sh`/`zsh`/`bash`) preventing `$()` and backtick expansion.
fn shell_single_quote(value: &str) -> String {
    let sanitized = value.replace(['\r', '\n', '\0'], "");
    format!("'{}'", sanitized.replace('\'', "'\\''"))
}

pub fn validate_env_key(key: &str) -> Result<()> {
    let valid = !key.is_empty()
        && key
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !valid {
        return Err(DevPanelError::Validation(format!(
            "Invalid environment variable name: '{key}'"
        )));
    }
    Ok(())
}

/// Applies the user-previewed block to a shell profile ONLY after explicit confirmation,
/// creating a timestamped backup inside `backups_dir` first.
pub fn write_shell_block_with_backup(
    profile_path: &Path,
    backups_dir: &Path,
    overrides: &UserEnvOverrides,
    confirmed: bool,
) -> Result<PathBuf> {
    if !confirmed {
        return Err(DevPanelError::ConsentRequired(
            "Explicit preview confirmation required before modifying shell config.".into(),
        ));
    }
    std::fs::create_dir_all(backups_dir)?;
    let existing = std::fs::read_to_string(profile_path).unwrap_or_default();
    let stamp = chrono::Utc::now().format("%Y%m%d_%H%M%S");
    let fname = profile_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("shell_profile");
    let backup_path = backups_dir.join(format!("{fname}.{stamp}.bak"));
    atomic_write_file(&backup_path, existing.as_bytes(), 0o600)?;

    let start_marker = "# >>> DevPanel managed environment >>>";
    let end_marker = "# <<< DevPanel managed environment <<<";
    let block = overrides.preview_shell_block();
    let next = if let (Some(s), Some(e)) = (existing.find(start_marker), existing.find(end_marker))
        && e >= s
    {
        let tail_start = e + end_marker.len();
        format!("{}{}{}", &existing[..s], block, &existing[tail_start..])
    } else if existing.is_empty() {
        format!("{block}\n")
    } else {
        format!("{}\n\n{block}\n", existing.trim_end())
    };
    atomic_write_file(profile_path, next.as_bytes(), 0o600)?;
    Ok(backup_path)
}

#[derive(Debug, Clone)]
pub struct EnvCompareRow {
    pub key: String,
    pub left_display: String,
    pub right_display: String,
    pub differs: bool,
}

/// Compares two projects' environment maps safely, masking secret values automatically.
pub fn compare_env_maps(
    left: &BTreeMap<String, String>,
    right: &BTreeMap<String, String>,
) -> Vec<EnvCompareRow> {
    let mut keys = std::collections::BTreeSet::new();
    keys.extend(left.keys().cloned());
    keys.extend(right.keys().cloned());

    keys.into_iter()
        .map(|k| {
            let secret = is_secret_key(&k);
            let lv = left.get(&k);
            let rv = right.get(&k);
            let differs = lv != rv;
            let fmt = |v: Option<&String>| match v {
                None => "(missing)".to_string(),
                Some(_) if secret => "••••••••".to_string(),
                Some(s) => s.clone(),
            };
            EnvCompareRow {
                key: k,
                left_display: fmt(lv),
                right_display: fmt(rv),
                differs,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_override_backup_and_masked_compare() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = tmp.path().join(".zshrc");
        let backups = tmp.path().join("backups");
        std::fs::write(&profile, "export FOO=bar\n").unwrap();

        let mut ov = UserEnvOverrides::default();
        ov.vars.insert("JAVA_HOME".into(), "/opt/jdk".into());
        let bak = write_shell_block_with_backup(&profile, &backups, &ov, true).unwrap();
        assert!(bak.exists());
        let updated = std::fs::read_to_string(&profile).unwrap();
        assert!(updated.contains("export JAVA_HOME='/opt/jdk'"));
        assert!(updated.contains("export FOO=bar"));

        // Verify shell command substitution chars are safely single-quoted.
        ov.vars
            .insert("SAFE".into(), "$(whoami) `id` 'quoted'\nINJECT".into());
        let preview = ov.preview_shell_block();
        assert!(preview.contains("export SAFE='$(whoami) `id` '\\''quoted'\\''INJECT'"));

        let mut l = BTreeMap::new();
        let mut r = BTreeMap::new();
        l.insert("API_KEY".into(), "secret1".into());
        r.insert("API_KEY".into(), "secret2".into());
        let rows = compare_env_maps(&l, &r);
        assert!(rows[0].differs);
        assert_eq!(rows[0].left_display, "••••••••");
    }
}
