pub mod parser;

use crate::detect::{detect_project, has_project_markers};
use crate::error::{DevPanelError, Result};
use crate::models::{
    ApprovalRecord, CommandSource, CustomDetectorDef, Project, ServiceConfig, ServiceLanConfig,
    StackKind,
};
use crate::security::cmd_safety::{SafetyVerdict, analyze_command};
use crate::security::secrets::SecretRedactor;
use chrono::{DateTime, Utc};
use parser::{
    HistorySource, ParsedHistoryEntry, parse_bash_history_bytes, parse_zsh_history_bytes,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfidenceClass {
    /// Directory exists on disk and contains verified project marker files.
    Verified,
    /// Directory exists or command references a known path, but markers could not be confirmed.
    Uncertain,
}

/// Discovered project candidate produced strictly in memory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredProject {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub confidence: ConfidenceClass,
    pub stacks: Vec<StackKind>,
    pub sources: Vec<HistorySource>,
    pub last_seen: Option<DateTime<Utc>>,
    pub suggested_commands: Vec<DiscoveredCommand>,
    pub marker_summary: String,
    pub already_added: bool,
}

/// Secret-redacted, safety-checked command preview from history discovery.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredCommand {
    pub id: String,
    /// Secret-redacted preview. Raw secret values are NEVER retained.
    pub redacted_command: String,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub blocked: bool,
    pub caution: bool,
    pub safety_reasons: Vec<String>,
    pub timestamp: Option<DateTime<Utc>>,
    pub source: HistorySource,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryScanOptions {
    /// Must be explicitly `true` (user opted in) for shell history scanning.
    pub explicit_consent: bool,
    pub include_zsh: bool,
    pub include_bash: bool,
    pub include_terminal_sessions: bool,
    /// Maximum history bytes read per file in memory (defends against gigantic files).
    pub max_bytes_per_file: usize,
    pub custom_detectors: Vec<CustomDetectorDef>,
    pub existing_project_roots: Vec<PathBuf>,
}

impl Default for HistoryScanOptions {
    fn default() -> Self {
        Self {
            explicit_consent: false,
            include_zsh: true,
            include_bash: true,
            include_terminal_sessions: false,
            max_bytes_per_file: 4 * 1024 * 1024,
            custom_detectors: Vec::new(),
            existing_project_roots: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryScanReport {
    pub scanned_sources: Vec<String>,
    pub total_entries_parsed: usize,
    pub blocked_commands_count: usize,
    pub redacted_commands_count: usize,
    pub projects: Vec<DiscoveredProject>,
    pub scanned_at: DateTime<Utc>,
}

/// Scans opt-in shell history strictly in memory.
///
/// SECURITY GUARANTEES:
/// - Refuses to read any history file unless `options.explicit_consent == true`.
/// - Raw history bytes and unredacted commands are dropped immediately before returning.
/// - Destructive/privileged commands are flagged `blocked = true` and excluded from import.
/// - Never executes any discovered command.
pub fn scan_shell_history(
    options: &HistoryScanOptions,
    redactor: &SecretRedactor,
) -> Result<HistoryScanReport> {
    if !options.explicit_consent {
        return Err(DevPanelError::ConsentRequired(
            "Shell history scanning is strictly opt-in. Enable history scanning explicitly first."
                .into(),
        ));
    }

    let Some(base) = directories::BaseDirs::new() else {
        return Err(DevPanelError::NotFound(
            "Could not resolve user home directory".into(),
        ));
    };
    let home = base.home_dir();
    let mut entries: Vec<ParsedHistoryEntry> = Vec::new();
    let mut scanned_sources = Vec::new();

    if options.include_zsh {
        let zsh_path = std::env::var("HISTFILE")
            .ok()
            .filter(|s| s.to_lowercase().contains("zsh"))
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".zsh_history"));
        if zsh_path.is_file()
            && let Some(mut parsed) =
                read_bounded(&zsh_path, options.max_bytes_per_file).map(|bytes| {
                    let res = parse_zsh_history_bytes(&bytes, HistorySource::Zsh);
                    drop(bytes);
                    res
                })
        {
            scanned_sources.push("Zsh history (~/.zsh_history)".into());
            entries.append(&mut parsed);
        }
    }

    if options.include_bash {
        let bash_path = home.join(".bash_history");
        if bash_path.is_file()
            && let Some(mut parsed) =
                read_bounded(&bash_path, options.max_bytes_per_file).map(|bytes| {
                    let res = parse_bash_history_bytes(&bytes);
                    drop(bytes);
                    res
                })
        {
            scanned_sources.push("Bash history (~/.bash_history)".into());
            entries.append(&mut parsed);
        }
    }

    if options.include_terminal_sessions {
        let sess_dir = home.join(".zsh_sessions");
        if sess_dir.is_dir() {
            let mut count = 0usize;
            if let Ok(read_dir) = fs::read_dir(&sess_dir) {
                for item in read_dir.flatten() {
                    let p = item.path();
                    if p.extension().and_then(|e| e.to_str()) == Some("history")
                        && p.is_file()
                        && let Some(bytes) = read_bounded(&p, 512 * 1024)
                    {
                        let mut parsed =
                            parse_zsh_history_bytes(&bytes, HistorySource::TerminalSession);
                        drop(bytes);
                        entries.append(&mut parsed);
                        count += 1;
                        if count >= 40 {
                            break;
                        }
                    }
                }
            }
            if count > 0 {
                scanned_sources.push(format!("Terminal sessions ({count} files)"));
            }
        }
    }

    let report = analyze_history_entries_in_memory(
        &entries,
        home,
        &options.existing_project_roots,
        &options.custom_detectors,
        scanned_sources,
        redactor,
    );
    // Explicitly drop parsed entries before returning.
    drop(entries);
    Ok(report)
}

/// Core pure in-memory analyzer (exposed for unit testing without touching real `~/.zsh_history`).
pub fn analyze_history_entries_in_memory(
    entries: &[ParsedHistoryEntry],
    home_dir: &Path,
    existing_roots: &[PathBuf],
    custom_detectors: &[CustomDetectorDef],
    scanned_sources: Vec<String>,
    redactor: &SecretRedactor,
) -> HistoryScanReport {
    struct Accum {
        sources: HashSet<HistorySource>,
        last_seen: Option<DateTime<Utc>>,
        commands: Vec<DiscoveredCommand>,
        seen_cmds: HashSet<String>,
    }

    let existing_canon: HashSet<PathBuf> = existing_roots
        .iter()
        .map(|p| p.canonicalize().unwrap_or_else(|_| p.clone()))
        .collect();

    let mut candidates: BTreeMap<PathBuf, Accum> = BTreeMap::new();
    let mut cwd = home_dir.to_owned();
    let mut blocked_count = 0usize;
    let mut redacted_count = 0usize;

    for entry in entries {
        let cmd_raw = entry.command.trim();
        if cmd_raw.is_empty() {
            continue;
        }

        // Update simulated cwd for simple `cd`/`pushd` segments.
        if let Some(new_cwd) = extract_cd_target(cmd_raw, &cwd, home_dir) {
            cwd = new_cwd;
        }

        // Extract explicit path hints (`docker compose -f`, `mvn -f`, `--prefix`, `-C`, `--cwd`).
        let explicit_dir = extract_explicit_project_dir(cmd_raw, &cwd, home_dir);
        let candidate_dir = explicit_dir.unwrap_or_else(|| cwd.clone());

        let verdict = analyze_command(cmd_raw);
        let blocked = verdict.is_blocked();
        let caution = matches!(verdict, SafetyVerdict::Caution(_));
        if blocked {
            blocked_count += 1;
        }

        let is_dev_cmd = looks_like_dev_command(cmd_raw);
        let is_home_root = candidate_dir == home_dir || candidate_dir == Path::new("/");
        let norm_dir = if candidate_dir.exists() {
            candidate_dir
                .canonicalize()
                .unwrap_or_else(|_| candidate_dir.clone())
        } else {
            candidate_dir.clone()
        };

        let attach_blocked = blocked
            && !is_home_root
            && (is_dev_cmd
                || candidates.contains_key(&norm_dir)
                || (candidate_dir.is_dir() && has_project_markers(&candidate_dir)));
        if (!is_dev_cmd && !attach_blocked) || is_home_root {
            continue;
        }

        let redacted = redactor.redact(cmd_raw);
        if redacted != cmd_raw {
            redacted_count += 1;
        }

        let (program, args) = split_display_argv(&redacted);
        let acc = candidates.entry(norm_dir.clone()).or_insert_with(|| Accum {
            sources: HashSet::new(),
            last_seen: None,
            commands: Vec::new(),
            seen_cmds: HashSet::new(),
        });
        acc.sources.insert(entry.source);
        if let Some(ts) = entry.timestamp
            && acc.last_seen.is_none_or(|prev| ts > prev)
        {
            acc.last_seen = Some(ts);
        }
        if acc.seen_cmds.insert(redacted.clone()) && acc.commands.len() < 20 {
            acc.commands.push(DiscoveredCommand {
                id: format!("hcmd-{}", Uuid::new_v4().simple()),
                redacted_command: redacted,
                program,
                args,
                cwd: norm_dir,
                blocked,
                caution,
                safety_reasons: verdict.reasons().to_vec(),
                timestamp: entry.timestamp,
                source: entry.source,
            });
        }
    }

    let mut projects = Vec::new();
    for (path, acc) in candidates {
        let exists = path.is_dir();
        let has_markers = exists && has_project_markers(&path);
        let (confidence, stacks, marker_summary) = if has_markers {
            let det = detect_project(&path, "tmp", custom_detectors, &[]);
            let summary = if det.stacks.is_empty() {
                "Project markers found on disk".into()
            } else {
                det.stacks
                    .iter()
                    .map(StackKind::display_name)
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            (ConfidenceClass::Verified, det.stacks, summary)
        } else if exists {
            (
                ConfidenceClass::Uncertain,
                Vec::new(),
                "Directory exists, but no standard project markers found".into(),
            )
        } else {
            (
                ConfidenceClass::Uncertain,
                Vec::new(),
                "Directory referenced in history no longer exists".into(),
            )
        };

        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("project")
            .to_string();
        let mut sources: Vec<HistorySource> = acc.sources.into_iter().collect();
        sources.sort_by_key(|s| *s as u8);
        let already_added = existing_canon.contains(&path);

        projects.push(DiscoveredProject {
            id: format!("disc-{}", Uuid::new_v4().simple()),
            name,
            path,
            confidence,
            stacks,
            sources,
            last_seen: acc.last_seen,
            suggested_commands: acc.commands,
            marker_summary,
            already_added,
        });
    }

    // Verified first, then most recently seen.
    projects.sort_by(|a, b| {
        let rank = |c: ConfidenceClass| if c == ConfidenceClass::Verified { 0 } else { 1 };
        rank(a.confidence)
            .cmp(&rank(b.confidence))
            .then_with(|| b.last_seen.cmp(&a.last_seen))
            .then_with(|| a.name.cmp(&b.name))
    });

    HistoryScanReport {
        scanned_sources,
        total_entries_parsed: entries.len(),
        blocked_commands_count: blocked_count,
        redacted_commands_count: redacted_count,
        projects,
        scanned_at: Utc::now(),
    }
}

/// Scans a user-selected directory recursively (bounded depth) for project roots.
/// Skips heavy generated directories (`node_modules`, `target`, `.git`, `vendor`, `.next`).
pub fn scan_selected_folder(
    root: &Path,
    max_depth: usize,
    existing_roots: &[PathBuf],
    custom_detectors: &[CustomDetectorDef],
) -> Vec<DiscoveredProject> {
    let existing_canon: HashSet<PathBuf> = existing_roots
        .iter()
        .map(|p| p.canonicalize().unwrap_or_else(|_| p.clone()))
        .collect();
    let mut found = Vec::new();
    let mut visited = HashSet::new();
    walk_projects(
        root,
        0,
        max_depth.min(5),
        &mut visited,
        &existing_canon,
        custom_detectors,
        &mut found,
    );
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

fn walk_projects(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    visited: &mut HashSet<PathBuf>,
    existing: &HashSet<PathBuf>,
    custom_detectors: &[CustomDetectorDef],
    out: &mut Vec<DiscoveredProject>,
) {
    let canon = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
    if !visited.insert(canon.clone()) {
        return;
    }

    if has_project_markers(&canon) {
        let det = detect_project(&canon, "tmp", custom_detectors, &[]);
        let summary = if det.stacks.is_empty() {
            "Project markers found".into()
        } else {
            det.stacks
                .iter()
                .map(StackKind::display_name)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let name = canon
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("project")
            .to_string();
        out.push(DiscoveredProject {
            id: format!("scan-{}", Uuid::new_v4().simple()),
            name,
            already_added: existing.contains(&canon),
            path: canon.clone(),
            confidence: ConfidenceClass::Verified,
            stacks: det.stacks,
            sources: Vec::new(),
            last_seen: None,
            suggested_commands: Vec::new(),
            marker_summary: summary,
        });
        // Avoid descending inside a detected project's subdirectories except workspace depth=0.
        if depth > 0 {
            return;
        }
    }

    if depth >= max_depth {
        return;
    }
    const SKIP: &[&str] = &[
        "node_modules",
        "target",
        ".git",
        "vendor",
        ".next",
        "dist",
        "build",
        ".cache",
        ".cargo",
        ".nvm",
        ".Trash",
        "Library",
    ];
    let Ok(entries) = fs::read_dir(&canon) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || SKIP.contains(&name.as_str()) {
            continue;
        }
        walk_projects(
            &p,
            depth + 1,
            max_depth,
            visited,
            existing,
            custom_detectors,
            out,
        );
    }
}

/// Converts a reviewed discovery item into a `Project` with all imported commands
/// strictly unapproved until the user confirms them (and skipping blocked commands!).
pub fn import_discovered_project(
    disc: &DiscoveredProject,
    selected_command_ids: &[String],
    custom_detectors: &[CustomDetectorDef],
) -> Project {
    let project_id = format!("proj-{}", Uuid::new_v4().simple());
    let mut project = if disc.path.is_dir() {
        let rep = detect_project(&disc.path, &project_id, custom_detectors, &[]);
        crate::detect::build_project_from_report(rep, project_id.clone())
    } else {
        Project {
            id: project_id.clone(),
            name: disc.name.clone(),
            root_path: disc.path.clone(),
            group_id: None,
            detected_stacks: disc.stacks.clone(),
            services: Vec::new(),
            custom_actions: Vec::new(),
            env_files: Vec::new(),
            runtime: Default::default(),
            notes: Some("Imported from history (directory unverified)".into()),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    };

    for cmd in &disc.suggested_commands {
        if cmd.blocked || !selected_command_ids.contains(&cmd.id) {
            continue;
        }
        // Double-check safety and reject redacted placeholders from direct execution.
        if cmd.redacted_command.contains("[REDACTED]") {
            continue;
        }
        let svc = ServiceConfig {
            id: format!("svc-{}", Uuid::new_v4().simple()),
            project_id: project_id.clone(),
            name: format!("History: {}", cmd.program),
            stack: disc.stacks.first().cloned(),
            command: cmd.program.clone(),
            args: cmd.args.clone(),
            use_shell: false,
            cwd: cmd.cwd.clone(),
            port: None,
            url: None,
            env: BTreeMap::new(),
            env_file: None,
            depends_on: Vec::new(),
            readiness_probe: None,
            restart_policy: None,
            lan_config: ServiceLanConfig::default(),
            source: CommandSource::HistoryImported,
            approval: ApprovalRecord {
                approved: false,
                approved_fingerprint: None,
                approved_at: None,
                source_note: Some("Imported from opt-in shell history (review required)".into()),
            },
            auto_open_browser: false,
            color_hint: None,
        };
        project.services.push(svc);
    }

    project
}

fn read_bounded(path: &Path, max_bytes: usize) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len() as usize;
    if len > max_bytes {
        let offset = (len - max_bytes) as u64;
        let _ = file.seek(SeekFrom::Start(offset));
    }
    let mut buf = Vec::with_capacity(len.min(max_bytes));
    file.read_to_end(&mut buf).ok()?;
    Some(buf)
}

fn extract_cd_target(cmd: &str, cwd: &Path, home: &Path) -> Option<PathBuf> {
    let first_seg = cmd.split("&&").next()?.trim();
    let target = first_seg
        .strip_prefix("cd ")
        .or_else(|| first_seg.strip_prefix("pushd "))?
        .trim();
    let unquoted = target
        .split_whitespace()
        .next()?
        .trim_matches(|c| c == '"' || c == '\'');
    if unquoted.is_empty() || unquoted == "-" {
        return None;
    }
    Some(expand_path(unquoted, cwd, home))
}

fn extract_explicit_project_dir(cmd: &str, cwd: &Path, home: &Path) -> Option<PathBuf> {
    let tokens: Vec<&str> = cmd.split_whitespace().collect();
    for i in 0..tokens.len() {
        match tokens[i] {
            "--prefix" | "-C" | "--cwd" => {
                if let Some(p) = tokens.get(i + 1) {
                    return Some(expand_path(
                        p.trim_matches(|c| c == '"' || c == '\''),
                        cwd,
                        home,
                    ));
                }
            }
            "-f" | "--file"
                if i > 0
                    && (tokens[i - 1] == "compose"
                        || tokens[i - 1] == "mvn"
                        || tokens[i - 1] == "./mvnw") =>
            {
                if let Some(p) = tokens.get(i + 1) {
                    let fp = expand_path(p.trim_matches(|c| c == '"' || c == '\''), cwd, home);
                    return fp.parent().map(Path::to_owned);
                }
            }
            _ => {}
        }
    }
    None
}

fn expand_path(raw: &str, cwd: &Path, home: &Path) -> PathBuf {
    if raw == "~" {
        home.to_owned()
    } else if let Some(rest) = raw.strip_prefix("~/") {
        home.join(rest)
    } else if let Some(rest) = raw.strip_prefix("$HOME/") {
        home.join(rest)
    } else {
        let p = PathBuf::from(raw);
        if p.is_absolute() { p } else { cwd.join(p) }
    }
}

fn looks_like_dev_command(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    const KEYWORDS: &[&str] = &[
        "npm run",
        "npm start",
        "npm test",
        "pnpm ",
        "yarn ",
        "bun run",
        "bun dev",
        "next dev",
        "vite",
        "mvn ",
        "./mvnw",
        "gradle ",
        "./gradlew",
        "php artisan",
        "php -s",
        "cargo run",
        "cargo watch",
        "cargo test",
        "docker compose",
        "docker-compose",
        "composer ",
    ];
    KEYWORDS.iter().any(|k| lower.contains(k))
}

fn split_display_argv(cmd: &str) -> (String, Vec<String>) {
    let parts: Vec<String> = cmd.split_whitespace().map(str::to_string).collect();
    if let Some((first, rest)) = parts.split_first() {
        (first.clone(), rest.to_vec())
    } else {
        (String::new(), Vec::new())
    }
}
