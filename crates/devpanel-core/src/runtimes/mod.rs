use crate::models::ProjectRuntimeConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeKind {
    Node,
    Java,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeManagerKind {
    Nvm,
    Fnm,
    Volta,
    Mise,
    Asdf,
    Homebrew,
    Sdkman,
    MacOsJvm,
    System,
}

impl RuntimeManagerKind {
    pub fn display_name(&self) -> &str {
        match self {
            RuntimeManagerKind::Nvm => "nvm",
            RuntimeManagerKind::Fnm => "fnm",
            RuntimeManagerKind::Volta => "Volta",
            RuntimeManagerKind::Mise => "mise",
            RuntimeManagerKind::Asdf => "asdf",
            RuntimeManagerKind::Homebrew => "Homebrew",
            RuntimeManagerKind::Sdkman => "SDKMAN",
            RuntimeManagerKind::MacOsJvm => "macOS JVM",
            RuntimeManagerKind::System => "System",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeInstallation {
    pub id: String,
    pub kind: RuntimeKind,
    pub version: String,
    pub manager: RuntimeManagerKind,
    pub home_dir: PathBuf,
    pub bin_dir: PathBuf,
    pub executable: PathBuf,
    pub label: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RuntimeInventory {
    pub node: Vec<RuntimeInstallation>,
    pub java: Vec<RuntimeInstallation>,
}

impl RuntimeInventory {
    /// Discovers installed Node.js and Java runtimes across nvm, fnm, Volta, mise, asdf,
    /// Homebrew, SDKMAN, `/Library/Java/JavaVirtualMachines`, and system PATH.
    pub fn scan() -> Self {
        let home = directories::BaseDirs::new().map(|b| b.home_dir().to_owned());
        let mut node = Vec::new();
        let mut java = Vec::new();

        if let Some(ref h) = home {
            // --- Node.js managers ---
            scan_version_subdirs(
                &h.join(".nvm/versions/node"),
                RuntimeKind::Node,
                RuntimeManagerKind::Nvm,
                "bin/node",
                &mut node,
            );
            scan_fnm_nodes(h, &mut node);
            scan_volta_nodes(h, &mut node);
            scan_version_subdirs(
                &h.join(".local/share/mise/installs/node"),
                RuntimeKind::Node,
                RuntimeManagerKind::Mise,
                "bin/node",
                &mut node,
            );
            scan_version_subdirs(
                &h.join(".asdf/installs/nodejs"),
                RuntimeKind::Node,
                RuntimeManagerKind::Asdf,
                "bin/node",
                &mut node,
            );

            // --- Java managers ---
            scan_version_subdirs(
                &h.join(".sdkman/candidates/java"),
                RuntimeKind::Java,
                RuntimeManagerKind::Sdkman,
                "bin/java",
                &mut java,
            );
            scan_version_subdirs(
                &h.join(".local/share/mise/installs/java"),
                RuntimeKind::Java,
                RuntimeManagerKind::Mise,
                "bin/java",
                &mut java,
            );
            scan_version_subdirs(
                &h.join(".asdf/installs/java"),
                RuntimeKind::Java,
                RuntimeManagerKind::Asdf,
                "bin/java",
                &mut java,
            );
            scan_macos_jvms(&h.join("Library/Java/JavaVirtualMachines"), &mut java);
        }

        // Homebrew Node & OpenJDK
        for brew_opt in ["/opt/homebrew/opt", "/usr/local/opt"] {
            let opt_dir = Path::new(brew_opt);
            if !opt_dir.is_dir() {
                continue;
            }
            if let Ok(entries) = fs::read_dir(opt_dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    let path = entry.path();
                    if name == "node" || name.starts_with("node@") {
                        let bin_node = path.join("bin/node");
                        if bin_node.is_file() {
                            let ver = extract_brew_version(&path).unwrap_or(name.clone());
                            push_unique(
                                &mut node,
                                RuntimeInstallation {
                                    id: format!("node-brew-{name}"),
                                    kind: RuntimeKind::Node,
                                    version: ver.clone(),
                                    manager: RuntimeManagerKind::Homebrew,
                                    home_dir: path.clone(),
                                    bin_dir: path.join("bin"),
                                    executable: bin_node,
                                    label: format!("Node {ver} (Homebrew {name})"),
                                },
                            );
                        }
                    } else if name == "openjdk" || name.starts_with("openjdk@") {
                        let java_home = if path
                            .join("libexec/openjdk.jdk/Contents/Home/bin/java")
                            .is_file()
                        {
                            path.join("libexec/openjdk.jdk/Contents/Home")
                        } else if path.join("bin/java").is_file() {
                            path.clone()
                        } else {
                            continue;
                        };
                        let ver = extract_brew_version(&path).unwrap_or(name.clone());
                        push_unique(
                            &mut java,
                            RuntimeInstallation {
                                id: format!("java-brew-{name}"),
                                kind: RuntimeKind::Java,
                                version: ver.clone(),
                                manager: RuntimeManagerKind::Homebrew,
                                bin_dir: java_home.join("bin"),
                                executable: java_home.join("bin/java"),
                                home_dir: java_home,
                                label: format!("Java {ver} (Homebrew {name})"),
                            },
                        );
                    }
                }
            }
        }

        // macOS system JVMs
        scan_macos_jvms(Path::new("/Library/Java/JavaVirtualMachines"), &mut java);

        // Fallback `/usr/libexec/java_home -V` only adds entries not already found.
        if let Ok(out) = Command::new("/usr/libexec/java_home").arg("-V").output() {
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            for line in combined.lines() {
                if let Some((left, right)) = line.rsplit_once("\" ") {
                    let path = PathBuf::from(right.trim());
                    let bin = path.join("bin/java");
                    if path.is_dir() && bin.is_file() {
                        let ver = left
                            .split_whitespace()
                            .next()
                            .unwrap_or("unknown")
                            .trim_end_matches(',')
                            .to_string();
                        push_unique(
                            &mut java,
                            RuntimeInstallation {
                                id: format!("java-macos-{ver}"),
                                kind: RuntimeKind::Java,
                                version: ver.clone(),
                                manager: RuntimeManagerKind::MacOsJvm,
                                bin_dir: path.join("bin"),
                                executable: bin,
                                home_dir: path,
                                label: format!("Java {ver} (macOS JVM)"),
                            },
                        );
                    }
                }
            }
        }

        node.sort_by(|a, b| {
            version_tuple(&b.version)
                .cmp(&version_tuple(&a.version))
                .then(a.id.cmp(&b.id))
        });
        java.sort_by(|a, b| {
            version_tuple(&b.version)
                .cmp(&version_tuple(&a.version))
                .then(a.id.cmp(&b.id))
        });

        Self { node, java }
    }

    /// Reads project version hints from `.nvmrc`, `.node-version`, `.java-version`, `.sdkmanrc`,
    /// `.tool-versions`, or `mise.toml`.
    pub fn detect_project_hints(project_root: &Path) -> ProjectRuntimeConfig {
        let mut node_version = None;
        let mut java_version = None;

        for fname in [".nvmrc", ".node-version"] {
            if let Ok(raw) = fs::read_to_string(project_root.join(fname)) {
                let v = raw
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_start_matches('v');
                if !v.is_empty() {
                    node_version = Some(v.to_string());
                    break;
                }
            }
        }
        if let Ok(raw) = fs::read_to_string(project_root.join(".java-version")) {
            let v = raw.lines().next().unwrap_or("").trim();
            if !v.is_empty() {
                java_version = Some(v.to_string());
            }
        }
        if java_version.is_none()
            && let Ok(raw) = fs::read_to_string(project_root.join(".sdkmanrc"))
        {
            for line in raw.lines() {
                if let Some(v) = line.trim().strip_prefix("java=")
                    && !v.trim().is_empty()
                {
                    java_version = Some(v.trim().to_string());
                }
            }
        }
        if let Ok(raw) = fs::read_to_string(project_root.join(".tool-versions")) {
            for line in raw.lines() {
                let mut parts = line.split_whitespace();
                match (parts.next(), parts.next()) {
                    (Some("nodejs"), Some(v)) if node_version.is_none() => {
                        node_version = Some(v.to_string());
                    }
                    (Some("java"), Some(v)) if java_version.is_none() => {
                        java_version = Some(v.to_string());
                    }
                    _ => {}
                }
            }
        }
        ProjectRuntimeConfig {
            node_version,
            java_version,
        }
    }

    /// Resolves per-project `PATH` and `JAVA_HOME` overrides cleanly without mutating global env.
    pub fn resolve_env_overrides(
        &self,
        runtime_cfg: &ProjectRuntimeConfig,
        base_env: &BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        let mut overrides = BTreeMap::new();
        let mut prepend_bins = Vec::new();

        if let Some(ref requested_node) = runtime_cfg.node_version
            && let Some(inst) = find_matching(&self.node, requested_node)
        {
            prepend_bins.push(inst.bin_dir.to_string_lossy().into_owned());
        }
        if let Some(ref requested_java) = runtime_cfg.java_version
            && let Some(inst) = find_matching(&self.java, requested_java)
        {
            prepend_bins.push(inst.bin_dir.to_string_lossy().into_owned());
            overrides.insert(
                "JAVA_HOME".to_string(),
                inst.home_dir.to_string_lossy().into_owned(),
            );
        }

        if !prepend_bins.is_empty() {
            let existing = base_env.get("PATH").cloned().unwrap_or_default();
            let merged = if existing.is_empty() {
                prepend_bins.join(":")
            } else {
                format!("{}:{existing}", prepend_bins.join(":"))
            };
            overrides.insert("PATH".to_string(), merged);
        }

        overrides
    }
}

fn find_matching<'a>(
    installs: &'a [RuntimeInstallation],
    requested: &str,
) -> Option<&'a RuntimeInstallation> {
    let needle = requested.trim().trim_start_matches('v');
    if needle.is_empty() {
        return None;
    }
    let dotted = format!("{needle}.");
    installs
        .iter()
        .find(|i| i.id == requested || i.version == needle)
        .or_else(|| installs.iter().find(|i| i.version.starts_with(&dotted)))
}

fn version_tuple(v: &str) -> (u32, u32, u32) {
    let mut parts = v
        .trim_start_matches('v')
        .split(['.', '-', '_'])
        .filter_map(|p| p.parse::<u32>().ok());
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn scan_version_subdirs(
    base: &Path,
    kind: RuntimeKind,
    manager: RuntimeManagerKind,
    rel_exec: &str,
    out: &mut Vec<RuntimeInstallation>,
) {
    if !base.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "current" || name.starts_with('.') {
            continue;
        }
        let home_dir = entry.path();
        let exec = home_dir.join(rel_exec);
        if exec.is_file() {
            let version = name.trim_start_matches('v').to_string();
            let bin_dir = exec
                .parent()
                .map(Path::to_owned)
                .unwrap_or_else(|| home_dir.join("bin"));
            let kind_tag = match kind {
                RuntimeKind::Node => "node",
                RuntimeKind::Java => "java",
            };
            let kind_label = match kind {
                RuntimeKind::Node => "Node",
                RuntimeKind::Java => "Java",
            };
            push_unique(
                out,
                RuntimeInstallation {
                    id: format!(
                        "{kind_tag}-{}-{name}",
                        manager.display_name().to_lowercase()
                    ),
                    kind: kind.clone(),
                    version: version.clone(),
                    manager: manager.clone(),
                    home_dir,
                    bin_dir,
                    executable: exec,
                    label: format!("{kind_label} {version} ({})", manager.display_name()),
                },
            );
        }
    }
}

fn scan_fnm_nodes(home: &Path, out: &mut Vec<RuntimeInstallation>) {
    for root in [
        home.join(".local/share/fnm/node-versions"),
        home.join("Library/Application Support/fnm/node-versions"),
    ] {
        if !root.is_dir() {
            continue;
        }
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let inst_dir = entry.path().join("installation");
                let exec = inst_dir.join("bin/node");
                if exec.is_file() {
                    let version = name.trim_start_matches('v').to_string();
                    push_unique(
                        out,
                        RuntimeInstallation {
                            id: format!("node-fnm-{name}"),
                            kind: RuntimeKind::Node,
                            version: version.clone(),
                            manager: RuntimeManagerKind::Fnm,
                            bin_dir: inst_dir.join("bin"),
                            home_dir: inst_dir,
                            executable: exec,
                            label: format!("Node {version} (fnm)"),
                        },
                    );
                }
            }
        }
    }
}

fn scan_volta_nodes(home: &Path, out: &mut Vec<RuntimeInstallation>) {
    scan_version_subdirs(
        &home.join(".volta/tools/image/node"),
        RuntimeKind::Node,
        RuntimeManagerKind::Volta,
        "bin/node",
        out,
    );
}

fn scan_macos_jvms(root: &Path, out: &mut Vec<RuntimeInstallation>) {
    if !root.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let home_dir = entry.path().join("Contents/Home");
        let exec = home_dir.join("bin/java");
        if exec.is_file() {
            let version = name.trim_end_matches(".jdk").to_string();
            push_unique(
                out,
                RuntimeInstallation {
                    id: format!("java-jvm-{version}"),
                    kind: RuntimeKind::Java,
                    version: version.clone(),
                    manager: RuntimeManagerKind::MacOsJvm,
                    bin_dir: home_dir.join("bin"),
                    home_dir,
                    executable: exec,
                    label: format!("Java {version} (macOS JVM)"),
                },
            );
        }
    }
}

fn extract_brew_version(opt_path: &Path) -> Option<String> {
    let target = fs::read_link(opt_path).ok()?;
    target
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string)
}

fn push_unique(list: &mut Vec<RuntimeInstallation>, item: RuntimeInstallation) {
    let canon_exec = item
        .executable
        .canonicalize()
        .unwrap_or_else(|_| item.executable.clone());
    if list.iter().any(|existing| {
        existing
            .executable
            .canonicalize()
            .unwrap_or_else(|_| existing.executable.clone())
            == canon_exec
    }) {
        return;
    }
    list.push(item);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_matching_uses_dot_boundary_not_substring() {
        let make = |ver: &str| RuntimeInstallation {
            id: format!("node-{ver}"),
            kind: RuntimeKind::Node,
            version: ver.into(),
            manager: RuntimeManagerKind::Homebrew,
            home_dir: PathBuf::from(format!("/opt/{ver}")),
            bin_dir: PathBuf::from(format!("/opt/{ver}/bin")),
            executable: PathBuf::from(format!("/opt/{ver}/bin/node")),
            label: format!("Node {ver}"),
        };
        let installs = vec![make("20.11.0"), make("22.1.0")];
        assert!(find_matching(&installs, "2").is_none());
        assert_eq!(
            find_matching(&installs, "20").map(|i| i.version.as_str()),
            Some("20.11.0")
        );
        assert!(version_tuple("20.11.0") > version_tuple("9.9.9"));
    }
}
