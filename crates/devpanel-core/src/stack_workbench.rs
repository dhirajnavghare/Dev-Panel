//! Unified read-only workbench metadata inspection and live dev URL extraction
//! across every language and framework supported by DevPanel.

use crate::models::{LogEntry, ServiceConfig, StackKind};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

/// Visual emphasis tone for a stack workbench badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BadgeTone {
    Accent,
    Info,
    Ok,
    Warn,
    Muted,
}

/// Compact badge shown on a project's stack workbench card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchBadge {
    pub label: String,
    pub tone: BadgeTone,
}

impl WorkbenchBadge {
    fn new(label: impl Into<String>, tone: BadgeTone) -> Self {
        Self {
            label: label.into(),
            tone,
        }
    }
}

/// Framework-specific metadata and recommended setup for a project stack card.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackWorkbenchInfo {
    pub id: String,
    pub primary_stack: StackKind,
    pub matched_stacks: Vec<StackKind>,
    pub title: String,
    pub subtitle: String,
    pub badges: Vec<WorkbenchBadge>,
    pub default_port: Option<u16>,
    pub health_url: Option<String>,
    #[serde(default)]
    pub docs_url: Option<String>,
    pub notes: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
    pub workspace_count: usize,
    pub is_docker_compose: bool,
    pub recommended_action_names: Vec<String>,
}

/// Official Spring Boot server and Actuator management configuration parsed from
/// `application.properties`, `application.yml`, or `application.yaml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpringConfig {
    pub server_port: Option<u16>,
    pub context_path: String,
    pub management_port: Option<u16>,
    pub management_base_path: Option<String>,
    pub active_profiles: Option<String>,
}

impl SpringConfig {
    /// Computes the exact Actuator health URL per official Spring Boot docs:
    /// when `management.server.port` differs from `server.port`, the separate
    /// management server does NOT inherit `server.servlet.context-path`.
    pub fn actuator_health_url(&self) -> String {
        let base_port = self.server_port.unwrap_or(8080);
        let mgmt_base = self
            .management_base_path
            .as_deref()
            .unwrap_or("/actuator")
            .trim_end_matches('/');
        let mgmt_base = if mgmt_base.is_empty() { "" } else { mgmt_base };
        if let Some(mp) = self.management_port
            && mp != base_port
        {
            format!("http://127.0.0.1:{mp}{mgmt_base}/health")
        } else {
            let ctx = normalize_path_prefix(&self.context_path);
            format!("http://127.0.0.1:{base_port}{ctx}{mgmt_base}/health")
        }
    }

    /// Computes Swagger UI URL respecting `server.servlet.context-path`.
    pub fn swagger_ui_url(&self) -> String {
        let port = self.server_port.unwrap_or(8080);
        let ctx = normalize_path_prefix(&self.context_path);
        format!("http://127.0.0.1:{port}{ctx}/swagger-ui/index.html")
    }
}

fn normalize_path_prefix(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "/" {
        String::new()
    } else if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    }
}

/// Parses `application.properties`, `application.yml`, and `application.yaml` properly
/// (avoiding naive regex collisions with `spring.datasource.port` or `spring.redis.port`).
pub fn parse_spring_config(dir: &Path) -> SpringConfig {
    let mut cfg = SpringConfig::default();
    let res = dir.join("src/main/resources");
    for file in [
        "application.properties",
        "application.yml",
        "application.yaml",
    ] {
        let path = res.join(file);
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if file.ends_with(".properties") {
            for line in text.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') || t.starts_with('!') {
                    continue;
                }
                let Some((k, v)) = t.split_once('=').or_else(|| t.split_once(':')) else {
                    continue;
                };
                let key = k.trim();
                let val = v.trim();
                match key {
                    "server.port" => {
                        cfg.server_port = parse_u16_or_env_default(val);
                    }
                    "server.servlet.context-path" => {
                        cfg.context_path = val.to_string();
                    }
                    "management.server.port" => {
                        cfg.management_port = parse_u16_or_env_default(val);
                    }
                    "management.endpoints.web.base-path" => {
                        cfg.management_base_path = Some(normalize_path_prefix(val));
                    }
                    "spring.profiles.active" => {
                        cfg.active_profiles = Some(val.to_string());
                    }
                    _ => {}
                }
            }
        } else if let Ok(yaml) = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&text) {
            if let Some(p) = yaml
                .get("server")
                .and_then(|s| s.get("port"))
                .and_then(yaml_port)
            {
                cfg.server_port = Some(p);
            }
            if let Some(ctx) = yaml
                .get("server")
                .and_then(|s| s.get("servlet"))
                .and_then(|s| s.get("context-path"))
                .and_then(|v| v.as_str())
            {
                cfg.context_path = ctx.to_string();
            }
            if let Some(mp) = yaml
                .get("management")
                .and_then(|m| m.get("server"))
                .and_then(|s| s.get("port"))
                .and_then(yaml_port)
            {
                cfg.management_port = Some(mp);
            }
            if let Some(bp) = yaml
                .get("management")
                .and_then(|m| m.get("endpoints"))
                .and_then(|e| e.get("web"))
                .and_then(|w| w.get("base-path"))
                .and_then(|v| v.as_str())
            {
                cfg.management_base_path = Some(normalize_path_prefix(bp));
            }
            if let Some(prof) = yaml
                .get("spring")
                .and_then(|s| s.get("profiles"))
                .and_then(|p| p.get("active"))
                .and_then(|v| v.as_str())
            {
                cfg.active_profiles = Some(prof.to_string());
            }
        }
    }
    cfg
}

fn yaml_port(v: &serde_yaml_ng::Value) -> Option<u16> {
    v.as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .or_else(|| v.as_str().and_then(parse_u16_or_env_default))
}

fn parse_u16_or_env_default(raw: &str) -> Option<u16> {
    let trimmed = raw.trim().trim_matches(['"', '\'']);
    if let Ok(p) = trimmed.parse::<u16>() {
        return Some(p);
    }
    // Support `${SERVER_PORT:8080}` or `${APP_PORT:-8080}` syntax.
    if let Some(inner) = trimmed.strip_prefix("${").and_then(|s| s.strip_suffix('}'))
        && let Some((_, def)) = inner.split_once(":-").or_else(|| inner.split_once(':'))
    {
        return def.trim().parse::<u16>().ok();
    }
    None
}

/// Parses every quoted subproject name inside Gradle Groovy or Kotlin DSL `include(...)` calls,
/// including multi-argument `include("app", "core", "api")` and multiline blocks.
pub fn parse_gradle_includes(settings_text: &str) -> Vec<String> {
    static RE_CALL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?s)\binclude\s*(?:\(([^)]*)\)|([^\r\n;]+))").expect("valid")
    });
    static RE_STR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"["']([^"']+)["']"#).expect("valid"));
    let mut out = Vec::new();
    for cap in RE_CALL.captures_iter(settings_text) {
        let args = cap
            .get(1)
            .or_else(|| cap.get(2))
            .map(|m| m.as_str())
            .unwrap_or("");
        for s in RE_STR.captures_iter(args) {
            let name = s[1].trim().trim_start_matches(':');
            if !name.is_empty()
                && !name.contains("..")
                && !name.starts_with('/')
                && !out.contains(&name.to_string())
            {
                out.push(name.to_string());
            }
        }
    }
    out
}

/// Safely expands Cargo `[workspace].members`, including single-segment trailing `/*` globs
/// such as `crates/*` while rejecting traversal (`..`) and absolute paths.
pub fn expand_rust_workspace_members(root: &Path, members: &[String]) -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    for raw in members {
        let pat = raw.trim().trim_end_matches('/');
        if pat.is_empty() || pat.contains("..") || pat.starts_with('/') {
            continue;
        }
        if let Some(prefix) = pat.strip_suffix("/*") {
            let base = root.join(prefix);
            if !base.is_dir() {
                continue;
            }
            if let Ok(entries) = fs::read_dir(&base) {
                let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
                paths.sort();
                for p in paths {
                    if p.is_dir() && p.join("Cargo.toml").is_file() && !dirs.contains(&p) {
                        dirs.push(p);
                    }
                }
            }
        } else if !pat.contains('*') {
            let p = root.join(pat);
            if p.is_dir() && p.join("Cargo.toml").is_file() && !dirs.contains(&p) {
                dirs.push(p);
            }
        }
    }
    dirs
}

/// Parses a Docker Compose host port in short string, env-default (`${PORT:-8080}:80`), or long map form.
pub fn parse_compose_host_port(val: &serde_yaml_ng::Value) -> Option<u16> {
    if let Some(s) = val.as_str() {
        let trimmed = s.split('/').next().unwrap_or(s);
        // Handle `${APP_PORT:-8080}:80` safely without splitting inside `${...}`.
        let host_part = if let Some(rest) = trimmed.strip_prefix("${") {
            if let Some(close) = rest.find('}') {
                &trimmed[..close + 3]
            } else {
                return None;
            }
        } else {
            let parts: Vec<&str> = trimmed.split(':').collect();
            match parts.len() {
                1 => parts[0],
                2 => parts[0],
                3 => parts[1],
                _ => return None,
            }
        };
        parse_u16_or_env_default(host_part)
    } else if let Some(map) = val.as_mapping() {
        map.get("published").and_then(yaml_port)
    } else {
        None
    }
}

/// Reads `server.port` from `vite.config.{ts,js,mjs,mts,cjs}` without executing JS.
pub fn detect_vite_config_port(dir: &Path) -> Option<u16> {
    static RE_SERVER_PORT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?s)server\s*:\s*\{[^}]{0,400}?\bport\s*:\s*(\d{2,5})").expect("valid")
    });
    for file in [
        "vite.config.ts",
        "vite.config.js",
        "vite.config.mjs",
        "vite.config.mts",
        "vite.config.cjs",
    ] {
        if let Ok(text) = fs::read_to_string(dir.join(file))
            && let Some(c) = RE_SERVER_PORT.captures(&text)
            && let Ok(p) = c[1].parse::<u16>()
        {
            return Some(p);
        }
    }
    None
}

/// Reads `REVERB_SERVER_PORT` from Laravel's `.env` if present (official default: 8080).
pub fn detect_reverb_port(root: &Path) -> u16 {
    if let Ok(env_raw) = fs::read_to_string(root.join(".env")) {
        for line in env_raw.lines() {
            let t = line.trim();
            if let Some(val) = t.strip_prefix("REVERB_SERVER_PORT=")
                && let Ok(p) = val.trim().trim_matches(['"', '\'']).parse::<u16>()
            {
                return p;
            }
        }
    }
    8080
}

/// Live local and network HTTP URLs extracted from running framework logs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveDevUrls {
    pub local_url: Option<String>,
    pub network_url: Option<String>,
}

/// Returns specificity rank so re-detection upgrades generic stacks to specific
/// framework stacks without ever downgrading a framework classification.
pub fn stack_specificity_rank(stack: &StackKind) -> u8 {
    match stack {
        StackKind::Expo
        | StackKind::ReactNative
        | StackKind::NextJs
        | StackKind::Vite
        | StackKind::CreateReactApp
        | StackKind::Fastify
        | StackKind::Laravel
        | StackKind::LaravelHorizon
        | StackKind::LaravelQueue
        | StackKind::SpringBoot
        | StackKind::RustCargoWatch
        | StackKind::FastApi
        | StackKind::Flask
        | StackKind::Django
        | StackKind::MkDocs
        | StackKind::DockerCompose => 3,
        StackKind::JavaMaven
        | StackKind::JavaGradle
        | StackKind::RustCargo
        | StackKind::StaticSite
        | StackKind::Makefile => 2,
        StackKind::NodeNpm
        | StackKind::NodePnpm
        | StackKind::NodeYarn
        | StackKind::NodeBun
        | StackKind::PhpBuiltin
        | StackKind::Python => 1,
        StackKind::Custom(_) => 0,
    }
}

/// Returns `true` when `candidate` is strictly more specific than `current` within
/// the same ecosystem family.
pub fn is_stack_upgrade(current: Option<&StackKind>, candidate: &StackKind) -> bool {
    let Some(cur) = current else {
        return true;
    };
    if cur == candidate {
        return false;
    }
    let same_family = matches!(
        (cur, candidate),
        (
            StackKind::NodeNpm | StackKind::NodePnpm | StackKind::NodeYarn | StackKind::NodeBun,
            StackKind::Expo
                | StackKind::ReactNative
                | StackKind::NextJs
                | StackKind::Vite
                | StackKind::CreateReactApp
                | StackKind::Fastify
        ) | (
            StackKind::JavaMaven | StackKind::JavaGradle,
            StackKind::SpringBoot
        ) | (
            StackKind::PhpBuiltin,
            StackKind::Laravel | StackKind::LaravelQueue | StackKind::LaravelHorizon
        ) | (
            StackKind::Python,
            StackKind::FastApi | StackKind::Flask | StackKind::Django | StackKind::MkDocs
        )
    );
    same_family && stack_specificity_rank(candidate) > stack_specificity_rank(cur)
}

/// Extracts the most recent local and LAN HTTP URLs printed by Next.js, Vite,
/// Laravel, PHP built-in, Spring Boot, Rust web frameworks, or generic servers.
pub fn extract_live_urls(entries: &[LogEntry]) -> LiveDevUrls {
    static RE_URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"https?://(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[\:\:1?\]|\d{1,3}(?:\.\d{1,3}){3}):\d{2,5}[^\s\x1b'\x22<>\]\)]*")
            .expect("valid")
    });
    static RE_JVM_PORT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)(?:Tomcat|Netty|Undertow|Jetty)\s+started\s+on\s+port(?:\(s\))?\s*:?\s*(\d{2,5})",
        )
        .expect("valid")
    });
    static RE_BARE_LISTEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)listening\s+on\s+(?:http://)?(127\.0\.0\.1|0\.0\.0\.0|localhost|\d{1,3}(?:\.\d{1,3}){3}):(\d{2,5})")
            .expect("valid")
    });

    let mut out = LiveDevUrls::default();
    for entry in entries.iter().rev() {
        let line = entry.plain.as_str();
        let lower = line.to_lowercase();

        for m in RE_URL.find_iter(line) {
            let clean = m
                .as_str()
                .trim_end_matches(['.', ',', ';', ')', ']', '}', '/']);
            let is_loopback = clean.contains("localhost")
                || clean.contains("127.0.0.1")
                || clean.contains("[::1]")
                || clean.contains("[::]");
            let is_any = clean.contains("0.0.0.0");
            if is_any {
                if out.local_url.is_none() {
                    out.local_url = Some(clean.replace("0.0.0.0", "127.0.0.1"));
                }
            } else if lower.contains("network:") || !is_loopback {
                if out.network_url.is_none() && !is_loopback {
                    out.network_url = Some(clean.to_string());
                }
            } else if out.local_url.is_none() {
                out.local_url = Some(clean.to_string());
            }
        }

        if out.local_url.is_none()
            && let Some(c) = RE_JVM_PORT.captures(line)
            && let Ok(port) = c[1].parse::<u16>()
        {
            out.local_url = Some(format!("http://127.0.0.1:{port}"));
        }

        if out.local_url.is_none()
            && let Some(c) = RE_BARE_LISTEN.captures(line)
            && let Ok(port) = c[2].parse::<u16>()
        {
            let host = &c[1];
            if host == "0.0.0.0" || host == "127.0.0.1" || host == "localhost" {
                out.local_url = Some(format!(
                    "http://{}:{port}",
                    if host == "0.0.0.0" { "127.0.0.1" } else { host }
                ));
            } else if out.network_url.is_none() {
                out.network_url = Some(format!("http://{host}:{port}"));
            }
        }

        if out.local_url.is_some() && out.network_url.is_some() {
            break;
        }
    }
    out
}

/// Inspects a project directory read-only and returns dedicated workbench cards for
/// every non-Expo/RN language and framework detected in the repository.
///
/// Expo & React Native are intentionally rendered by the specialized mobile card.
pub fn inspect_project_workbenches(
    root: &Path,
    registered_stacks: &[StackKind],
    services: &[ServiceConfig],
) -> Vec<StackWorkbenchInfo> {
    let mut cards = Vec::new();

    if let Some(wb) = inspect_node_web_workbench(root, services) {
        cards.push(wb);
    }
    if let Some(wb) = inspect_php_workbench(root, services) {
        cards.push(wb);
    }
    if let Some(wb) = inspect_java_workbench(root, services) {
        cards.push(wb);
    }
    if let Some(wb) = inspect_rust_workbench(root, services) {
        cards.push(wb);
    }
    if let Some(wb) = inspect_python_workbench(root, services) {
        cards.push(wb);
    }
    if let Some(wb) = inspect_docker_compose_workbench(root, services) {
        cards.push(wb);
    }
    if let Some(wb) = inspect_static_site_workbench(root, registered_stacks) {
        cards.push(wb);
    }

    // Fallback card for custom detector projects that define a port or service.
    if cards.is_empty()
        && crate::expo::inspect_expo_project(root).is_none()
        && let Some(custom_stack) = registered_stacks
            .iter()
            .find(|s| matches!(s, StackKind::Custom(_)))
    {
        let port = services.iter().find_map(|s| s.port);
        let mut badges = vec![WorkbenchBadge::new(
            custom_stack.display_name(),
            BadgeTone::Accent,
        )];
        if let Some(p) = port {
            badges.push(WorkbenchBadge::new(format!(":{p}"), BadgeTone::Info));
        }
        cards.push(StackWorkbenchInfo {
            id: "custom".into(),
            primary_stack: custom_stack.clone(),
            matched_stacks: vec![custom_stack.clone()],
            title: format!("{} Workbench", custom_stack.display_name()),
            subtitle: "Custom detector stack configuration".into(),
            badges,
            default_port: port,
            health_url: None,
            docs_url: None,
            notes: vec![
                "Configure a port on the service to enable QR sharing and Open Browser.".into(),
            ],
            warnings: Vec::new(),
            workspace_count: services.len(),
            is_docker_compose: false,
            recommended_action_names: Vec::new(),
        });
    }

    cards
}

fn find_port_for_stacks(services: &[ServiceConfig], stacks: &[StackKind]) -> Option<u16> {
    services
        .iter()
        .find(|s| s.stack.as_ref().is_some_and(|st| stacks.contains(st)) && s.port.is_some())
        .and_then(|s| s.port)
}

fn inspect_node_web_workbench(
    root: &Path,
    services: &[ServiceConfig],
) -> Option<StackWorkbenchInfo> {
    let pkg_raw = fs::read_to_string(root.join("package.json")).ok()?;
    let json: serde_json::Value = serde_json::from_str(&pkg_raw).ok()?;

    // Skip when root is exclusively an Expo / React Native mobile app.
    if crate::expo::inspect_expo_project(root).is_some() {
        return None;
    }

    let find_dep = |key: &str| -> Option<String> {
        ["dependencies", "devDependencies"]
            .iter()
            .find_map(|sec| json.get(*sec)?.get(key)?.as_str().map(str::to_string))
    };

    let (pm_stack, pm_name) = if root.join("bun.lockb").is_file() || root.join("bun.lock").is_file()
    {
        (StackKind::NodeBun, "bun")
    } else if root.join("pnpm-lock.yaml").is_file() || root.join("pnpm-workspace.yaml").is_file() {
        (StackKind::NodePnpm, "pnpm")
    } else if root.join("yarn.lock").is_file() {
        (StackKind::NodeYarn, "yarn")
    } else {
        (StackKind::NodeNpm, "npm")
    };

    let next_ver = find_dep("next");
    let vite_ver = find_dep("vite");
    let has_vite_cfg = ["vite.config.ts", "vite.config.js", "vite.config.mjs"]
        .iter()
        .any(|f| root.join(f).is_file());
    let react_ver = find_dep("react");
    let vue_ver = find_dep("vue");
    let svelte_ver = find_dep("svelte");
    let ts_present = find_dep("typescript").is_some() || root.join("tsconfig.json").is_file();
    let has_tailwind = find_dep("tailwindcss").is_some()
        || ["tailwind.config.js", "tailwind.config.ts"]
            .iter()
            .any(|f| root.join(f).is_file());
    let has_prisma = find_dep("prisma").is_some() || root.join("prisma/schema.prisma").is_file();
    let has_drizzle = find_dep("drizzle-orm").is_some();
    let has_vitest = find_dep("vitest").is_some();
    let has_jest = find_dep("jest").is_some();
    let has_playwright = find_dep("@playwright/test").is_some();
    let has_biome = find_dep("@biomejs/biome").is_some() || root.join("biome.json").is_file();
    let has_cra = find_dep("react-scripts").is_some();
    let has_fastify = find_dep("fastify").is_some();
    let has_knex = find_dep("knex").is_some()
        || root.join("knexfile.ts").is_file()
        || root.join("knexfile.js").is_file();
    let has_gitleaks = root.join(".gitleaks.toml").is_file();
    let has_nvmrc = root.join(".nvmrc").is_file();
    let has_husky = root.join(".husky").is_dir();
    let has_turbo = root.join("turbo.json").is_file();
    let has_nx = root.join("nx.json").is_file();
    let engines_node = json
        .get("engines")
        .and_then(|e| e.get("node"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let package_manager_field = json
        .get("packageManager")
        .and_then(|v| v.as_str())
        .map(str::to_string);

    let is_next = next_ver.is_some();
    let next_major = next_ver.as_deref().and_then(parse_semver_major);
    let is_vite = vite_ver.is_some() || has_vite_cfg;
    let is_cra = !is_next && !is_vite && has_cra;
    let is_fastify = !is_next && !is_vite && !is_cra && has_fastify;
    let has_app_router = is_next && (root.join("app").is_dir() || root.join("src/app").is_dir());
    let has_pages_router =
        is_next && (root.join("pages").is_dir() || root.join("src/pages").is_dir());
    let has_allowed_dev_origins = is_next
        && [
            "next.config.js",
            "next.config.mjs",
            "next.config.ts",
            "next.config.cjs",
        ]
        .iter()
        .any(|f| fs::read_to_string(root.join(f)).is_ok_and(|t| t.contains("allowedDevOrigins")));
    let uses_removed_next_lint = is_next
        && next_major.is_some_and(|m| m >= 15)
        && json
            .get("scripts")
            .and_then(|s| s.get("lint"))
            .and_then(|v| v.as_str())
            .is_some_and(|s| s.contains("next lint"));

    let workspace_pkgs = count_node_workspace_packages(root, &json);

    let primary_stack = if is_next {
        StackKind::NextJs
    } else if is_vite {
        StackKind::Vite
    } else if is_cra {
        StackKind::CreateReactApp
    } else if is_fastify {
        StackKind::Fastify
    } else {
        pm_stack.clone()
    };

    let mut matched = vec![primary_stack.clone()];
    if matched[0] != pm_stack {
        matched.push(pm_stack.clone());
    }

    let (title, subtitle) = if is_next {
        (
            "Next.js Dev Workbench".to_string(),
            "Local URL, LAN QR preview, routing metadata & scripts".to_string(),
        )
    } else if is_vite {
        (
            "Vite Dev Workbench".to_string(),
            "HMR server URL, LAN QR preview, frontend tooling & scripts".to_string(),
        )
    } else if is_cra {
        (
            "Create React App Workbench".to_string(),
            "react-scripts dev server, Jest tests & production build".to_string(),
        )
    } else if is_fastify {
        (
            "Fastify API Workbench".to_string(),
            "TypeScript API server, DB migrations, live URL & checks".to_string(),
        )
    } else {
        (
            format!("Node.js ({pm_name}) Workbench"),
            "Package scripts, runtime tooling, local URL & QR sharing".to_string(),
        )
    };

    let mut badges = Vec::new();
    if let Some(ref v) = next_ver {
        badges.push(WorkbenchBadge::new(format!("Next {v}"), BadgeTone::Accent));
    }
    if let Some(ref v) = vite_ver {
        badges.push(WorkbenchBadge::new(format!("Vite {v}"), BadgeTone::Accent));
    } else if has_vite_cfg {
        badges.push(WorkbenchBadge::new("Vite", BadgeTone::Accent));
    }
    if let Some(ref v) = react_ver {
        badges.push(WorkbenchBadge::new(format!("React {v}"), BadgeTone::Info));
    } else if let Some(ref v) = vue_ver {
        badges.push(WorkbenchBadge::new(format!("Vue {v}"), BadgeTone::Info));
    } else if let Some(ref v) = svelte_ver {
        badges.push(WorkbenchBadge::new(format!("Svelte {v}"), BadgeTone::Info));
    }
    if has_app_router {
        badges.push(WorkbenchBadge::new("App Router", BadgeTone::Muted));
    } else if has_pages_router {
        badges.push(WorkbenchBadge::new("Pages Router", BadgeTone::Muted));
    }
    badges.push(WorkbenchBadge::new(pm_name, BadgeTone::Muted));
    if ts_present {
        badges.push(WorkbenchBadge::new("TypeScript", BadgeTone::Info));
    }
    if has_tailwind {
        badges.push(WorkbenchBadge::new("Tailwind", BadgeTone::Muted));
    }
    if has_prisma {
        badges.push(WorkbenchBadge::new("Prisma", BadgeTone::Muted));
    }
    if has_drizzle {
        badges.push(WorkbenchBadge::new("Drizzle", BadgeTone::Muted));
    }
    if has_vitest {
        badges.push(WorkbenchBadge::new("Vitest", BadgeTone::Muted));
    } else if has_jest {
        badges.push(WorkbenchBadge::new("Jest", BadgeTone::Muted));
    }
    if has_playwright {
        badges.push(WorkbenchBadge::new("Playwright", BadgeTone::Muted));
    }
    if has_biome {
        badges.push(WorkbenchBadge::new("Biome", BadgeTone::Muted));
    }
    if has_knex {
        badges.push(WorkbenchBadge::new("Knex.js", BadgeTone::Info));
    }
    if has_gitleaks {
        badges.push(WorkbenchBadge::new("Gitleaks", BadgeTone::Ok));
    }
    if has_nvmrc {
        badges.push(WorkbenchBadge::new(".nvmrc", BadgeTone::Muted));
    }
    if has_husky {
        badges.push(WorkbenchBadge::new("Husky", BadgeTone::Muted));
    }
    if has_turbo {
        badges.push(WorkbenchBadge::new("Turborepo", BadgeTone::Muted));
    } else if has_nx {
        badges.push(WorkbenchBadge::new("Nx", BadgeTone::Muted));
    }
    if let Some(ref eng) = engines_node {
        badges.push(WorkbenchBadge::new(format!("node {eng}"), BadgeTone::Muted));
    }
    if let Some(ref pmf) = package_manager_field {
        badges.push(WorkbenchBadge::new(
            format!("Corepack: {pmf}"),
            BadgeTone::Muted,
        ));
    }
    if workspace_pkgs > 1 {
        badges.push(WorkbenchBadge::new(
            format!("Monorepo ({workspace_pkgs} pkgs)"),
            BadgeTone::Info,
        ));
    }

    let default_port = find_port_for_stacks(
        services,
        &[
            StackKind::NextJs,
            StackKind::Vite,
            StackKind::CreateReactApp,
            StackKind::Fastify,
            StackKind::NodeNpm,
            StackKind::NodePnpm,
            StackKind::NodeYarn,
            StackKind::NodeBun,
        ],
    )
    .or(if is_next || is_cra || is_fastify {
        Some(3000)
    } else if is_vite {
        detect_vite_config_port(root).or(Some(5173))
    } else {
        None
    });

    if let Some(p) = default_port {
        badges.push(WorkbenchBadge::new(format!(":{p}"), BadgeTone::Info));
    }

    let mut recommended = Vec::new();
    if let Some(scripts) = json.get("scripts").and_then(|s| s.as_object()) {
        for (k, label) in [
            ("typecheck", "Typecheck"),
            ("type-check", "Typecheck"),
            ("preview", "Preview Build"),
            ("format", "Format"),
            ("fmt", "Format"),
            ("format:check", "Format Check"),
            ("lint:strict", "Strict Lint"),
            ("test:e2e", "E2E Tests"),
            ("e2e", "E2E Tests"),
            ("db:generate", "DB Generate"),
            ("prisma:generate", "DB Generate"),
        ] {
            if scripts.contains_key(k) && !recommended.contains(&label.to_string()) {
                recommended.push(label.to_string());
            }
        }
    }
    if ts_present && !recommended.contains(&"Typecheck".to_string()) {
        recommended.push("Typecheck".to_string());
    }
    if has_prisma && root.join("prisma/schema.prisma").is_file() {
        recommended.push("Prisma Validate".to_string());
    }
    if is_next {
        recommended.push("Next Typegen".to_string());
    }
    if has_biome {
        recommended.push("Biome Check".to_string());
    }

    let mut notes = Vec::new();
    let mut warnings = Vec::new();
    if is_next {
        notes.push(
            "Use 'Expose LAN QR' to bind Next.js with `-H 0.0.0.0` for phone testing.".into(),
        );
        if next_major.is_some_and(|m| m >= 16) {
            notes.push(
                "Next.js 16 uses Turbopack by default (`--webpack` fallback supported).".into(),
            );
        }
        if next_major.is_some_and(|m| m >= 15) && !has_allowed_dev_origins {
            warnings.push(
                "Next.js 15/16: add your LAN IP to `allowedDevOrigins` in next.config.* if phone HMR requests are blocked.".into(),
            );
        }
        if uses_removed_next_lint {
            warnings.push(
                "`next lint` is deprecated in Next.js 15.5 and removed in 16 — migrate the lint script to ESLint CLI (`eslint .`) or Biome.".into(),
            );
        }
    } else if is_vite {
        notes.push(
            "Use 'Expose LAN QR' to pass `--host 0.0.0.0` to Vite (add `--strictPort` to prevent port drift).".into(),
        );
    }
    if workspace_pkgs > 1 {
        notes.push(format!(
            "Workspace monorepo detected with {workspace_pkgs} package(s)."
        ));
    }

    Some(StackWorkbenchInfo {
        id: "node-web".into(),
        primary_stack,
        matched_stacks: matched,
        title,
        subtitle,
        badges,
        default_port,
        health_url: None,
        docs_url: None,
        notes,
        warnings,
        workspace_count: workspace_pkgs,
        is_docker_compose: false,
        recommended_action_names: recommended,
    })
}

fn count_node_workspace_packages(root: &Path, pkg_json: &serde_json::Value) -> usize {
    let mut patterns = Vec::new();
    if let Ok(raw) = fs::read_to_string(root.join("pnpm-workspace.yaml"))
        && let Ok(yaml) = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&raw)
        && let Some(seq) = yaml.get("packages").and_then(|v| v.as_sequence())
    {
        for item in seq {
            if let Some(s) = item.as_str() {
                patterns.push(s.to_string());
            }
        }
    }
    if patterns.is_empty() {
        if let Some(arr) = pkg_json.get("workspaces").and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    patterns.push(s.to_string());
                }
            }
        } else if let Some(arr) = pkg_json
            .get("workspaces")
            .and_then(|w| w.get("packages"))
            .and_then(|v| v.as_array())
        {
            for item in arr {
                if let Some(s) = item.as_str() {
                    patterns.push(s.to_string());
                }
            }
        }
    }
    if patterns.is_empty() {
        return 1;
    }
    let mut count = 0usize;
    for pat in patterns {
        if pat.starts_with('!') || pat.contains("..") || pat.starts_with('/') {
            continue;
        }
        let cleaned = pat.trim_end_matches("/*").trim_end_matches("/**");
        let base = root.join(cleaned);
        if !base.is_dir() {
            continue;
        }
        if pat.ends_with('*') {
            if let Ok(entries) = fs::read_dir(&base) {
                for e in entries.flatten() {
                    if e.path().join("package.json").is_file() {
                        count += 1;
                    }
                }
            }
        } else if base.join("package.json").is_file() {
            count += 1;
        }
    }
    count.max(1)
}

fn inspect_php_workbench(root: &Path, services: &[ServiceConfig]) -> Option<StackWorkbenchInfo> {
    let is_laravel = root.join("artisan").is_file();
    let composer_raw = fs::read_to_string(root.join("composer.json")).ok();
    let has_php_entry = root.join("index.php").is_file() || root.join("public/index.php").is_file();
    if !is_laravel && composer_raw.is_none() && !has_php_entry {
        return None;
    }

    let composer_json = composer_raw
        .as_deref()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok());
    let find_req = |key: &str| -> Option<String> {
        let j = composer_json.as_ref()?;
        ["require", "require-dev"]
            .iter()
            .find_map(|sec| j.get(*sec)?.get(key)?.as_str().map(str::to_string))
    };

    let php_ver = find_req("php");
    let platform_php = composer_json
        .as_ref()
        .and_then(|j| j.get("config"))
        .and_then(|c| c.get("platform"))
        .and_then(|p| p.get("php"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let has_composer_dev = composer_json
        .as_ref()
        .and_then(|j| j.get("scripts"))
        .and_then(|s| s.get("dev"))
        .is_some();
    let laravel_ver = find_req("laravel/framework");
    let has_horizon = find_req("laravel/horizon").is_some();
    let has_reverb = find_req("laravel/reverb").is_some();
    let has_pail = find_req("laravel/pail").is_some();
    let has_pulse = find_req("laravel/pulse").is_some();
    let has_pest = find_req("pestphp/pest").is_some();
    let has_phpunit = find_req("phpunit/phpunit").is_some();
    let has_pint = find_req("laravel/pint").is_some();
    let has_phpstan =
        find_req("phpstan/phpstan").is_some() || find_req("larastan/larastan").is_some();
    let has_sail = find_req("laravel/sail").is_some();
    let has_vite = ["vite.config.js", "vite.config.ts"]
        .iter()
        .any(|f| root.join(f).is_file());

    let primary_stack = if is_laravel {
        StackKind::Laravel
    } else {
        StackKind::PhpBuiltin
    };
    let mut matched = vec![primary_stack.clone()];
    if is_laravel {
        if has_horizon {
            matched.push(StackKind::LaravelHorizon);
        } else {
            matched.push(StackKind::LaravelQueue);
        }
    }

    let mut badges = Vec::new();
    if let Some(ref lv) = laravel_ver {
        badges.push(WorkbenchBadge::new(
            format!("Laravel {lv}"),
            BadgeTone::Accent,
        ));
    } else if is_laravel {
        badges.push(WorkbenchBadge::new("Laravel", BadgeTone::Accent));
    }
    if let Some(ref pv) = php_ver {
        badges.push(WorkbenchBadge::new(format!("PHP {pv}"), BadgeTone::Info));
    }
    if let Some(ref pp) = platform_php {
        badges.push(WorkbenchBadge::new(
            format!("platform {pp}"),
            BadgeTone::Muted,
        ));
    }
    if has_horizon {
        badges.push(WorkbenchBadge::new("Horizon", BadgeTone::Info));
    } else if is_laravel {
        badges.push(WorkbenchBadge::new("Queue Worker", BadgeTone::Muted));
    }
    if has_reverb {
        let rport = detect_reverb_port(root);
        badges.push(WorkbenchBadge::new(
            format!("Reverb :{rport}"),
            BadgeTone::Ok,
        ));
    }
    if has_pail {
        badges.push(WorkbenchBadge::new("Pail", BadgeTone::Muted));
    }
    if has_pulse {
        badges.push(WorkbenchBadge::new("Pulse", BadgeTone::Muted));
    }
    if has_vite {
        badges.push(WorkbenchBadge::new("Vite", BadgeTone::Muted));
    }
    if has_pest {
        badges.push(WorkbenchBadge::new("Pest", BadgeTone::Muted));
    } else if has_phpunit {
        badges.push(WorkbenchBadge::new("PHPUnit", BadgeTone::Muted));
    }
    if has_pint {
        badges.push(WorkbenchBadge::new("Pint", BadgeTone::Muted));
    }
    if has_phpstan {
        badges.push(WorkbenchBadge::new("PHPStan", BadgeTone::Muted));
    }
    if has_sail {
        badges.push(WorkbenchBadge::new("Sail", BadgeTone::Muted));
    }

    let default_port = find_port_for_stacks(services, &[StackKind::Laravel, StackKind::PhpBuiltin])
        .or(Some(if is_laravel { 8000 } else { 8080 }));
    if let Some(p) = default_port {
        badges.push(WorkbenchBadge::new(format!(":{p}"), BadgeTone::Info));
    }

    static RE_HEALTH_ROUTE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"health\s*:\s*['"]([^'"]+)['"]"#).expect("valid"));
    let health_url = if is_laravel {
        fs::read_to_string(root.join("bootstrap/app.php"))
            .ok()
            .and_then(|t| RE_HEALTH_ROUTE.captures(&t).map(|c| c[1].to_string()))
            .and_then(|route| {
                default_port
                    .map(|p| format!("http://127.0.0.1:{p}{}", normalize_path_prefix(&route)))
            })
    } else {
        None
    };

    let mut recommended = Vec::new();
    let mut notes = Vec::new();
    if is_laravel {
        recommended.extend([
            "Migrate Status".into(),
            "Route List".into(),
            "App About".into(),
            "Artisan Test".into(),
            "Config Clear".into(),
            "Cache Clear".into(),
        ]);
        if has_composer_dev {
            recommended.push("Composer Dev".into());
        }
        if has_horizon {
            recommended.push("Horizon Status".into());
        }
        if has_pail {
            recommended.push("Laravel Pail".into());
        }
        if has_pint {
            recommended.push("Pint Check".into());
        }
        if composer_json.is_some() {
            recommended.push("Composer Validate".into());
            recommended.push("Composer Audit".into());
        }
        notes.push("Use 'Expose LAN QR' to pass `--host=0.0.0.0` to `php artisan serve`.".into());
        notes.push(
            "Tip: set `PHP_CLI_SERVER_WORKERS=4` in service env so concurrent AJAX requests don't block on macOS.".into(),
        );
        if let Some(ref hu) = health_url {
            notes.push(format!("Laravel health endpoint detected at {hu}."));
        }
    } else {
        if composer_json.is_some() {
            recommended.push("Composer Validate".into());
            recommended.push("Composer Audit".into());
        }
        if has_phpunit {
            recommended.push("PHPUnit Test".into());
        }
        if has_phpstan {
            recommended.push("PHPStan".into());
        }
        if has_php_entry {
            recommended.push("PHP Syntax Check".into());
        }
        notes.push("Built-in PHP server binds to 127.0.0.1 by default for safety.".into());
    }

    Some(StackWorkbenchInfo {
        id: "php".into(),
        primary_stack,
        matched_stacks: matched,
        title: if is_laravel {
            "Laravel Artisan Workbench".into()
        } else {
            "PHP Dev Workbench".into()
        },
        subtitle: if is_laravel {
            "Serve URL, LAN QR, Reverb/Horizon/Queue, Pail, Artisan actions & health".into()
        } else {
            "Built-in PHP server URL, LAN QR, Composer audit & checks".into()
        },
        badges,
        default_port,
        health_url,
        docs_url: None,
        notes,
        warnings: Vec::new(),
        workspace_count: 1,
        is_docker_compose: false,
        recommended_action_names: recommended,
    })
}

fn inspect_java_workbench(root: &Path, services: &[ServiceConfig]) -> Option<StackWorkbenchInfo> {
    let pom_raw = fs::read_to_string(root.join("pom.xml")).ok();
    let gradle_raw = fs::read_to_string(root.join("build.gradle"))
        .or_else(|_| fs::read_to_string(root.join("build.gradle.kts")))
        .ok();
    let settings_raw = fs::read_to_string(root.join("settings.gradle"))
        .or_else(|_| fs::read_to_string(root.join("settings.gradle.kts")))
        .ok();

    if pom_raw.is_none() && gradle_raw.is_none() && settings_raw.is_none() {
        return None;
    }

    let is_maven = pom_raw.is_some();
    let combined = format!(
        "{}\n{}\n{}",
        pom_raw.as_deref().unwrap_or(""),
        gradle_raw.as_deref().unwrap_or(""),
        settings_raw.as_deref().unwrap_or("")
    );

    let is_spring =
        combined.contains("spring-boot") || combined.contains("org.springframework.boot");
    let has_actuator = combined.contains("spring-boot-starter-actuator");
    let has_devtools = combined.contains("spring-boot-devtools");
    let has_springdoc = combined.contains("springdoc-openapi");
    let has_langchain4j = combined.contains("langchain4j");
    let has_qdrant = combined.contains("qdrant");
    let has_ollama = combined.to_lowercase().contains("ollama");
    let has_lombok = combined.contains("lombok");
    let has_jpa = combined.contains("spring-boot-starter-data-jpa");
    let has_security = combined.contains("spring-boot-starter-security");
    let has_web = combined.contains("spring-boot-starter-web");
    let has_wrapper = if is_maven {
        root.join("mvnw").is_file()
    } else {
        root.join("gradlew").is_file()
    };

    static RE_JAVA_VER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:<java\.version>\s*([0-9.]+)\s*</java\.version>|<maven\.compiler\.release>\s*([0-9.]+)\s*</maven\.compiler\.release>|<maven\.compiler\.source>\s*([0-9.]+)\s*</maven\.compiler\.source>|sourceCompatibility\s*=\s*['\x22]?([0-9.]+)|JavaLanguageVersion\.of\(([0-9]+)\))")
            .expect("valid")
    });
    static RE_BOOT_PARENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?s)(?:<artifactId>spring-boot-starter-parent</artifactId>\s*<version>([^<]+)</version>|<spring\.boot\.version>\s*([^<]+?)\s*</spring\.boot\.version>)",
        )
        .expect("valid")
    });
    static RE_MVN_MOD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)<module>\s*([^<]+?)\s*</module>").expect("valid"));

    let java_ver = RE_JAVA_VER
        .captures(&combined)
        .and_then(|c| (1..=5).find_map(|i| c.get(i)))
        .map(|m| m.as_str().to_string());
    let boot_ver = RE_BOOT_PARENT
        .captures(pom_raw.as_deref().unwrap_or(""))
        .and_then(|c| c.get(1).or(c.get(2)))
        .map(|m| m.as_str().trim().to_string());

    let module_count = if is_maven {
        RE_MVN_MOD
            .captures_iter(pom_raw.as_deref().unwrap_or(""))
            .count()
    } else {
        parse_gradle_includes(settings_raw.as_deref().unwrap_or("")).len()
    };

    let spring_cfg = if is_spring {
        parse_spring_config(root)
    } else {
        SpringConfig::default()
    };

    let build_stack = if is_maven {
        StackKind::JavaMaven
    } else {
        StackKind::JavaGradle
    };
    let primary_stack = if is_spring {
        StackKind::SpringBoot
    } else {
        build_stack.clone()
    };
    let mut matched = vec![primary_stack.clone()];
    if matched[0] != build_stack {
        matched.push(build_stack);
    }

    let mut badges = Vec::new();
    if let Some(ref bv) = boot_ver {
        badges.push(WorkbenchBadge::new(
            format!("Spring Boot {bv}"),
            BadgeTone::Accent,
        ));
    } else if is_spring {
        badges.push(WorkbenchBadge::new("Spring Boot", BadgeTone::Accent));
    }
    badges.push(WorkbenchBadge::new(
        if is_maven { "Maven" } else { "Gradle" },
        BadgeTone::Info,
    ));
    if let Some(ref jv) = java_ver {
        badges.push(WorkbenchBadge::new(format!("Java {jv}"), BadgeTone::Info));
    }
    if let Some(ref prof) = spring_cfg.active_profiles {
        badges.push(WorkbenchBadge::new(
            format!("profile: {prof}"),
            BadgeTone::Muted,
        ));
    }
    if has_wrapper {
        badges.push(WorkbenchBadge::new(
            if is_maven { "./mvnw" } else { "./gradlew" },
            BadgeTone::Muted,
        ));
    }
    if module_count > 0 {
        badges.push(WorkbenchBadge::new(
            format!("Multi-module ({module_count})"),
            BadgeTone::Info,
        ));
    }
    if has_actuator {
        badges.push(WorkbenchBadge::new("Actuator", BadgeTone::Ok));
    }
    if has_springdoc {
        badges.push(WorkbenchBadge::new("Swagger/OpenAPI", BadgeTone::Ok));
    }
    if has_devtools {
        badges.push(WorkbenchBadge::new("DevTools", BadgeTone::Muted));
    }
    if has_langchain4j {
        badges.push(WorkbenchBadge::new("LangChain4j", BadgeTone::Accent));
    }
    if has_qdrant {
        badges.push(WorkbenchBadge::new("Qdrant", BadgeTone::Info));
    }
    if has_ollama {
        badges.push(WorkbenchBadge::new("Ollama", BadgeTone::Info));
    }
    if has_lombok {
        badges.push(WorkbenchBadge::new("Lombok", BadgeTone::Muted));
    }
    if has_web {
        badges.push(WorkbenchBadge::new("Web", BadgeTone::Muted));
    }
    if has_jpa {
        badges.push(WorkbenchBadge::new("JPA", BadgeTone::Muted));
    }
    if has_security {
        badges.push(WorkbenchBadge::new("Security", BadgeTone::Muted));
    }

    let default_port = find_port_for_stacks(
        services,
        &[
            StackKind::SpringBoot,
            StackKind::JavaMaven,
            StackKind::JavaGradle,
        ],
    )
    .or(spring_cfg.server_port)
    .or(if is_spring { Some(8080) } else { None });
    if let Some(p) = default_port {
        badges.push(WorkbenchBadge::new(format!(":{p}"), BadgeTone::Info));
    }

    let mut effective_cfg = spring_cfg.clone();
    if effective_cfg.server_port.is_none() {
        effective_cfg.server_port = default_port;
    }
    let health_url = if has_actuator {
        Some(effective_cfg.actuator_health_url())
    } else {
        None
    };
    let docs_url = if has_springdoc {
        Some(effective_cfg.swagger_ui_url())
    } else {
        None
    };

    let recommended = if is_maven {
        vec![
            "Maven Clean Compile".into(),
            "Maven Verify".into(),
            "Dependency Tree".into(),
        ]
    } else {
        vec![
            "Gradle Build".into(),
            "Gradle Check".into(),
            "Gradle Dependencies".into(),
            "Gradle Clean Build".into(),
        ]
    };

    let mut notes = Vec::new();
    if let Some(ref hu) = health_url {
        notes.push(format!("Actuator health URL: {hu}"));
    }
    if let Some(ref du) = docs_url {
        notes.push(format!("Springdoc Swagger UI: {du}"));
    }
    if is_spring {
        notes.push(
            "Use 'Expose LAN QR' to set `SERVER_ADDRESS=0.0.0.0` (official Spring Boot relaxed binding).".into(),
        );
    }

    Some(StackWorkbenchInfo {
        id: "java".into(),
        primary_stack,
        matched_stacks: matched,
        title: if is_spring {
            "Spring Boot Workbench".into()
        } else if is_maven {
            "Java (Maven) Workbench".into()
        } else {
            "Java (Gradle) Workbench".into()
        },
        subtitle: "JVM build metadata, live server URL, Actuator health, Swagger UI & tasks".into(),
        badges,
        default_port,
        health_url,
        docs_url,
        notes,
        warnings: Vec::new(),
        workspace_count: module_count.max(1),
        is_docker_compose: false,
        recommended_action_names: recommended,
    })
}

fn inspect_rust_workbench(root: &Path, services: &[ServiceConfig]) -> Option<StackWorkbenchInfo> {
    let raw = fs::read_to_string(root.join("Cargo.toml")).ok()?;
    let parsed: toml::Table = raw.parse().unwrap_or_default();

    let edition = parsed
        .get("package")
        .and_then(|p| p.get("edition"))
        .and_then(|v| v.as_str())
        .or_else(|| {
            parsed
                .get("workspace")
                .and_then(|w| w.get("package"))
                .and_then(|p| p.get("edition"))
                .and_then(|v| v.as_str())
        })
        .map(str::to_string);
    let raw_members: Vec<String> = parsed
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(|m| m.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let expanded_members = expand_rust_workspace_members(root, &raw_members);
    let member_count = expanded_members.len();

    let toolchain_info = fs::read_to_string(root.join("rust-toolchain.toml"))
        .ok()
        .and_then(|t| t.parse::<toml::Table>().ok())
        .and_then(|tbl| {
            let tc = tbl.get("toolchain")?;
            let channel = tc
                .get("channel")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let has_wasm = tc
                .get("targets")
                .and_then(|v| v.as_array())
                .is_some_and(|a| {
                    a.iter()
                        .any(|x| x.as_str() == Some("wasm32-unknown-unknown"))
                });
            Some((channel, has_wasm))
        });

    let mut badges = vec![WorkbenchBadge::new("Rust Cargo", BadgeTone::Accent)];
    if let Some((Some(ref ch), _)) = toolchain_info {
        badges.push(WorkbenchBadge::new(format!("rust {ch}"), BadgeTone::Info));
    }
    if let Some((_, true)) = toolchain_info {
        badges.push(WorkbenchBadge::new("wasm32", BadgeTone::Muted));
    }
    if let Some(ref ed) = edition {
        badges.push(WorkbenchBadge::new(
            format!("edition {ed}"),
            BadgeTone::Info,
        ));
    }
    if member_count > 0 {
        let label = if member_count == 1 {
            "Workspace (1 crate)".to_string()
        } else {
            format!("Workspace ({member_count} crates)")
        };
        badges.push(WorkbenchBadge::new(label, BadgeTone::Info));
    }
    if root.join("Cargo.lock").is_file() {
        badges.push(WorkbenchBadge::new("Cargo.lock", BadgeTone::Muted));
    }
    let has_trunk = root.join("Trunk.toml").is_file();
    if has_trunk {
        badges.push(WorkbenchBadge::new("Trunk", BadgeTone::Ok));
    }
    let dep_haystack = raw.to_lowercase();
    for (needle, label, tone) in [
        ("axum", "axum", BadgeTone::Ok),
        ("actix-web", "actix-web", BadgeTone::Ok),
        ("rocket", "Rocket", BadgeTone::Ok),
        ("warp", "warp", BadgeTone::Ok),
        ("leptos", "Leptos", BadgeTone::Ok),
        ("sea-orm", "SeaORM", BadgeTone::Info),
        ("sqlx", "SQLx", BadgeTone::Info),
        ("utoipa", "OpenAPI", BadgeTone::Ok),
        ("tokio", "tokio", BadgeTone::Muted),
        ("eframe", "eframe/egui", BadgeTone::Info),
        ("tauri", "Tauri", BadgeTone::Info),
    ] {
        if dep_haystack.contains(needle) {
            badges.push(WorkbenchBadge::new(label, tone));
        }
    }
    if root.join("Makefile").is_file() {
        badges.push(WorkbenchBadge::new("Makefile", BadgeTone::Muted));
    }
    if root.join("Caddyfile").is_file() {
        badges.push(WorkbenchBadge::new("Caddyfile", BadgeTone::Muted));
    }
    if root.join("sdk/python").is_dir() {
        badges.push(WorkbenchBadge::new("SDK: Python", BadgeTone::Muted));
    }
    if root.join("sdk/typescript").is_dir() {
        badges.push(WorkbenchBadge::new("SDK: TS", BadgeTone::Muted));
    }

    let default_port =
        find_port_for_stacks(services, &[StackKind::RustCargo, StackKind::RustCargoWatch])
            .or_else(|| detect_rust_port(root))
            .or(if has_trunk { Some(8080) } else { None });
    if let Some(p) = default_port {
        badges.push(WorkbenchBadge::new(format!(":{p}"), BadgeTone::Info));
    }

    let has_watch = services
        .iter()
        .any(|s| matches!(s.stack, Some(StackKind::RustCargoWatch)));
    let mut matched = vec![StackKind::RustCargo];
    if has_watch {
        matched.push(StackKind::RustCargoWatch);
    }

    let mut recommended = vec![
        "Cargo Check".into(),
        "Cargo Fmt Check".into(),
        "Cargo Build Release".into(),
        "Cargo Doc".into(),
        "Cargo Tree".into(),
    ];
    if root.join(".config/nextest.toml").is_file() {
        recommended.push("Cargo Nextest".into());
    }

    Some(StackWorkbenchInfo {
        id: "rust".into(),
        primary_stack: StackKind::RustCargo,
        matched_stacks: matched,
        title: "Rust Cargo Workbench".into(),
        subtitle: "Crate metadata, toolchain pin, live listener URL, Clippy, docs & release builds"
            .into(),
        badges,
        default_port,
        health_url: None,
        docs_url: None,
        notes: vec![if default_port.is_some() {
            "HTTP port detected — live logs update the URL and QR code automatically.".into()
        } else {
            "Set a port on your Cargo service to enable Open Browser & LAN QR sharing.".into()
        }],
        warnings: Vec::new(),
        workspace_count: member_count.max(1),
        is_docker_compose: false,
        recommended_action_names: recommended,
    })
}

/// Best-effort read-only port lookup for Rust web servers (`Rocket.toml`, `src/main.rs`).
pub fn detect_rust_port(root: &Path) -> Option<u16> {
    static RE_ROCKET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^\s*port\s*=\s*(\d{2,5})").expect("valid"));
    static RE_BIND: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:127\.0\.0\.1|0\.0\.0\.0|localhost):(\d{2,5})").expect("valid")
    });
    if let Ok(rocket) = fs::read_to_string(root.join("Rocket.toml"))
        && let Some(c) = RE_ROCKET.captures(&rocket)
        && let Ok(p) = c[1].parse::<u16>()
    {
        return Some(p);
    }
    if let Ok(main_rs) = fs::read_to_string(root.join("src/main.rs"))
        && let Some(c) = RE_BIND.captures(&main_rs)
        && let Ok(p) = c[1].parse::<u16>()
        && (1024..=65535).contains(&p)
    {
        return Some(p);
    }
    None
}

fn inspect_docker_compose_workbench(
    root: &Path,
    services: &[ServiceConfig],
) -> Option<StackWorkbenchInfo> {
    let compose_file = [
        "compose.yml",
        "compose.yaml",
        "docker-compose.yml",
        "docker-compose.yaml",
    ]
    .iter()
    .map(|n| root.join(n))
    .find(|p| p.is_file())?;
    let file_name = compose_file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("compose.yml")
        .to_string();

    let raw = fs::read_to_string(&compose_file).unwrap_or_default();
    let yaml: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(&raw).unwrap_or(serde_yaml_ng::Value::Null);
    let project_name = yaml
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let svc_map = yaml.get("services").and_then(|v| v.as_mapping());
    let svc_count = svc_map.map(|m| m.len()).unwrap_or(0);
    let profiled_count = svc_map
        .map(|m| {
            m.values()
                .filter(|v| {
                    v.get("profiles")
                        .and_then(|p| p.as_sequence())
                        .is_some_and(|s| !s.is_empty())
                })
                .count()
        })
        .unwrap_or(0);
    let healthcheck_count = svc_map
        .map(|m| {
            m.values()
                .filter(|v| v.get("healthcheck").is_some())
                .count()
        })
        .unwrap_or(0);

    let exposed_ports: Vec<u16> = services
        .iter()
        .filter(|s| matches!(s.stack, Some(StackKind::DockerCompose)))
        .filter_map(|s| s.port)
        .collect();
    let default_port = exposed_ports.first().copied();

    let svc_label = if svc_count == 1 {
        "1 service".to_string()
    } else {
        format!("{svc_count} services")
    };
    let mut badges = vec![
        WorkbenchBadge::new("Docker Compose v2", BadgeTone::Accent),
        WorkbenchBadge::new(file_name.clone(), BadgeTone::Muted),
        WorkbenchBadge::new(svc_label, BadgeTone::Info),
    ];
    if let Some(ref name) = project_name {
        badges.push(WorkbenchBadge::new(
            format!("project: {name}"),
            BadgeTone::Muted,
        ));
    }
    if healthcheck_count > 0 {
        badges.push(WorkbenchBadge::new(
            format!("{healthcheck_count} healthcheck(s)"),
            BadgeTone::Ok,
        ));
    }
    if profiled_count > 0 {
        badges.push(WorkbenchBadge::new(
            format!("{profiled_count} profiled"),
            BadgeTone::Warn,
        ));
    }
    for p in exposed_ports.iter().take(4) {
        badges.push(WorkbenchBadge::new(format!(":{p}"), BadgeTone::Info));
    }

    let mut warnings = Vec::new();
    if profiled_count > 0 {
        warnings.push(format!(
            "{profiled_count} service(s) use Compose `profiles:` and won't start with plain `docker compose up` — pass `--profile <name>`."
        ));
    }

    Some(StackWorkbenchInfo {
        id: "docker-compose".into(),
        primary_stack: StackKind::DockerCompose,
        matched_stacks: vec![StackKind::DockerCompose],
        title: "Docker Compose Workbench".into(),
        subtitle: "Multi-container services, profiles, healthchecks, ports & daemon status".into(),
        badges,
        default_port,
        health_url: None,
        docs_url: None,
        notes: vec![
            "Works with Docker Desktop, OrbStack, or Colima. Start your daemon before launching containers.".into(),
        ],
        warnings,
        workspace_count: svc_count.max(1),
        is_docker_compose: true,
        recommended_action_names: vec![
            "Validate Compose".into(),
            "Compose Status".into(),
            "Compose Config".into(),
            "Compose Build".into(),
            "Compose Pull".into(),
            "Compose Restart".into(),
            "Compose Logs".into(),
        ],
    })
}

fn parse_semver_major(raw: &str) -> Option<u32> {
    let digits: String = raw
        .trim()
        .trim_start_matches(['^', '~', '>', '<', '=', 'v', ' '])
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u32>().ok()
}

fn inspect_python_workbench(root: &Path, services: &[ServiceConfig]) -> Option<StackWorkbenchInfo> {
    let has_mkdocs = root.join("mkdocs.yml").is_file() || root.join("mkdocs.yaml").is_file();
    let has_pyproject = root.join("pyproject.toml").is_file();
    let has_reqs = [
        "requirements.txt",
        "requirements-dev.txt",
        "requirements-docs.txt",
        "Pipfile",
    ]
    .iter()
    .any(|f| root.join(f).is_file());
    let has_manage_py = root.join("manage.py").is_file();
    let top_py: Vec<_> = fs::read_dir(root)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("py"))
        .collect();
    if !has_mkdocs && !has_pyproject && !has_reqs && !has_manage_py && top_py.is_empty() {
        return None;
    }

    let mut hay = String::new();
    for f in [
        "pyproject.toml",
        "requirements.txt",
        "requirements-dev.txt",
        "requirements-docs.txt",
        "Pipfile",
    ] {
        if let Ok(t) = fs::read_to_string(root.join(f)) {
            hay.push_str(&t.to_lowercase());
        }
    }
    for sp in top_py.iter().take(4) {
        if let Ok(t) = fs::read_to_string(sp) {
            hay.push_str(&t.chars().take(2048).collect::<String>().to_lowercase());
        }
    }

    let is_django = has_manage_py;
    let is_fastapi = hay.contains("fastapi");
    let is_flask = !is_fastapi && hay.contains("flask");
    let primary_stack = if is_django {
        StackKind::Django
    } else if is_fastapi {
        StackKind::FastApi
    } else if is_flask {
        StackKind::Flask
    } else if has_mkdocs {
        StackKind::MkDocs
    } else {
        StackKind::Python
    };

    let mut matched = vec![primary_stack.clone()];
    if has_mkdocs && !matched.contains(&StackKind::MkDocs) {
        matched.push(StackKind::MkDocs);
    }

    let mut badges = vec![WorkbenchBadge::new(
        primary_stack.display_name(),
        BadgeTone::Accent,
    )];
    if root.join(".venv").is_dir() || root.join("venv").is_dir() {
        badges.push(WorkbenchBadge::new(".venv", BadgeTone::Ok));
    }
    if has_mkdocs && primary_stack != StackKind::MkDocs {
        badges.push(WorkbenchBadge::new("MkDocs", BadgeTone::Info));
    }
    for (needle, label, tone) in [
        ("transformers", "Transformers", BadgeTone::Info),
        ("torch", "PyTorch", BadgeTone::Info),
        ("langchain", "LangChain", BadgeTone::Info),
        ("pytest", "pytest", BadgeTone::Muted),
        ("ruff", "Ruff", BadgeTone::Muted),
    ] {
        if hay.contains(needle) {
            badges.push(WorkbenchBadge::new(label, tone));
        }
    }

    let default_port = find_port_for_stacks(
        services,
        &[
            StackKind::Django,
            StackKind::FastApi,
            StackKind::Flask,
            StackKind::MkDocs,
        ],
    )
    .or(match primary_stack {
        StackKind::Django | StackKind::FastApi | StackKind::MkDocs => Some(8000),
        StackKind::Flask => Some(5000),
        _ => None,
    });
    if let Some(p) = default_port {
        badges.push(WorkbenchBadge::new(format!(":{p}"), BadgeTone::Info));
    }

    Some(StackWorkbenchInfo {
        id: "python".into(),
        primary_stack: primary_stack.clone(),
        matched_stacks: matched,
        title: if primary_stack == StackKind::MkDocs {
            "MkDocs Documentation Workbench".into()
        } else {
            format!("{} Workbench", primary_stack.display_name())
        },
        subtitle: "Python environment, live URL/QR, docs preview & checks".into(),
        badges,
        default_port,
        health_url: None,
        docs_url: (primary_stack == StackKind::FastApi)
            .then(|| default_port.map(|p| format!("http://127.0.0.1:{p}/docs")))
            .flatten(),
        notes: vec![if primary_stack == StackKind::Python {
            "Create a local `.venv` for isolated dependencies; DevPanel automatically uses `.venv/bin/python` when present.".into()
        } else {
            "DevPanel binds Python dev servers to 127.0.0.1 by default; use 'Expose LAN QR' for Wi-Fi access.".into()
        }],
        warnings: Vec::new(),
        workspace_count: 1,
        is_docker_compose: false,
        recommended_action_names: if primary_stack == StackKind::MkDocs {
            vec!["MkDocs Build".into()]
        } else {
            Vec::new()
        },
    })
}

fn inspect_static_site_workbench(
    root: &Path,
    registered_stacks: &[StackKind],
) -> Option<StackWorkbenchInfo> {
    if !registered_stacks.contains(&StackKind::StaticSite) {
        return None;
    }
    let mut badges = vec![
        WorkbenchBadge::new("Static HTML", BadgeTone::Accent),
        WorkbenchBadge::new(":8080", BadgeTone::Info),
    ];
    if root.join("nginx.conf").is_file() {
        badges.push(WorkbenchBadge::new("nginx.conf", BadgeTone::Muted));
    }
    Some(StackWorkbenchInfo {
        id: "static".into(),
        primary_stack: StackKind::StaticSite,
        matched_stacks: vec![StackKind::StaticSite],
        title: "Static Site Workbench".into(),
        subtitle: "Zero-config local HTTP preview via Python `http.server`".into(),
        badges,
        default_port: Some(8080),
        health_url: None,
        docs_url: None,
        notes: vec![
            "Serves index.html cleanly on 127.0.0.1:8080 without extra dependencies.".into(),
        ],
        warnings: Vec::new(),
        workspace_count: 1,
        is_docker_compose: false,
        recommended_action_names: Vec::new(),
    })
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
            service_name: "dev".into(),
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
    fn inspects_nextjs_laravel_spring_rust_and_compose_workbenches() {
        let next = tempfile::tempdir().unwrap();
        fs::write(
            next.path().join("package.json"),
            r#"{"name":"web","dependencies":{"next":"15.2.0","react":"19.0.0"},"devDependencies":{"typescript":"5.8.0","tailwindcss":"4.0.0","vitest":"3.0.0"},"scripts":{"dev":"next dev","typecheck":"tsc --noEmit"}}"#,
        )
        .unwrap();
        fs::create_dir(next.path().join("app")).unwrap();
        let wbs = inspect_project_workbenches(next.path(), &[StackKind::NextJs], &[]);
        assert_eq!(wbs[0].primary_stack, StackKind::NextJs);
        assert_eq!(wbs[0].default_port, Some(3000));
        assert!(wbs[0].badges.iter().any(|b| b.label == "App Router"));

        let lar = tempfile::tempdir().unwrap();
        fs::write(lar.path().join("artisan"), "<?php").unwrap();
        fs::write(
            lar.path().join("composer.json"),
            r#"{"require":{"php":"^8.3","laravel/framework":"^11.0","laravel/horizon":"^5.0"},"require-dev":{"laravel/pint":"^1.0","pestphp/pest":"^3.0"}}"#,
        )
        .unwrap();
        fs::create_dir(lar.path().join("bootstrap")).unwrap();
        fs::write(
            lar.path().join("bootstrap/app.php"),
            "->withRouting(health: '/up')",
        )
        .unwrap();
        let wbs = inspect_project_workbenches(lar.path(), &[StackKind::Laravel], &[]);
        assert_eq!(wbs[0].primary_stack, StackKind::Laravel);
        assert_eq!(
            wbs[0].health_url.as_deref(),
            Some("http://127.0.0.1:8000/up")
        );
        assert!(wbs[0].badges.iter().any(|b| b.label == "Horizon"));

        let spring = tempfile::tempdir().unwrap();
        fs::write(
            spring.path().join("pom.xml"),
            "<project><properties><java.version>21</java.version></properties><dependencies><dependency>spring-boot-starter-web</dependency><dependency>spring-boot-starter-actuator</dependency></dependencies></project>",
        )
        .unwrap();
        let wbs = inspect_project_workbenches(spring.path(), &[StackKind::SpringBoot], &[]);
        assert_eq!(wbs[0].primary_stack, StackKind::SpringBoot);
        assert_eq!(
            wbs[0].health_url.as_deref(),
            Some("http://127.0.0.1:8080/actuator/health")
        );

        let rs = tempfile::tempdir().unwrap();
        fs::write(
            rs.path().join("Cargo.toml"),
            "[package]\nname=\"api\"\nedition=\"2024\"\n[dependencies]\naxum=\"0.8\"\ntokio=\"1\"\n",
        )
        .unwrap();
        fs::create_dir(rs.path().join("src")).unwrap();
        fs::write(
            rs.path().join("src/main.rs"),
            "fn main() { let _ = \"127.0.0.1:3030\"; }",
        )
        .unwrap();
        let wbs = inspect_project_workbenches(rs.path(), &[StackKind::RustCargo], &[]);
        assert_eq!(wbs[0].primary_stack, StackKind::RustCargo);
        assert_eq!(wbs[0].default_port, Some(3030));
        assert!(wbs[0].badges.iter().any(|b| b.label == "axum"));

        let dc = tempfile::tempdir().unwrap();
        fs::write(
            dc.path().join("compose.yaml"),
            "services:\n  api:\n    image: nginx\n    ports:\n      - '8088:80'\n",
        )
        .unwrap();
        let wbs = inspect_project_workbenches(dc.path(), &[StackKind::DockerCompose], &[]);
        assert!(wbs[0].is_docker_compose);
        assert!(wbs[0].badges.iter().any(|b| b.label == "1 service"));
    }

    #[test]
    fn extracts_live_urls_across_all_supported_frameworks() {
        let vite = extract_live_urls(&[
            log("  ➜  Local:   http://localhost:5173/"),
            log("  ➜  Network: http://192.168.1.25:5173/"),
        ]);
        assert_eq!(vite.local_url.as_deref(), Some("http://localhost:5173"));
        assert_eq!(
            vite.network_url.as_deref(),
            Some("http://192.168.1.25:5173")
        );

        let laravel =
            extract_live_urls(&[log("   INFO  Server running on [http://127.0.0.1:8000].")]);
        assert_eq!(laravel.local_url.as_deref(), Some("http://127.0.0.1:8000"));

        let spring = extract_live_urls(&[log(
            "Tomcat started on port 8085 (http) with context path '/'",
        )]);
        assert_eq!(spring.local_url.as_deref(), Some("http://127.0.0.1:8085"));

        let rust = extract_live_urls(&[log("listening on 0.0.0.0:3030")]);
        assert_eq!(rust.local_url.as_deref(), Some("http://127.0.0.1:3030"));
    }

    #[test]
    fn stack_upgrade_rank_upgrades_only_more_specific_same_family() {
        assert!(is_stack_upgrade(
            Some(&StackKind::NodeNpm),
            &StackKind::NextJs
        ));
        assert!(is_stack_upgrade(
            Some(&StackKind::NodePnpm),
            &StackKind::Vite
        ));
        assert!(is_stack_upgrade(
            Some(&StackKind::JavaMaven),
            &StackKind::SpringBoot
        ));
        assert!(is_stack_upgrade(
            Some(&StackKind::PhpBuiltin),
            &StackKind::Laravel
        ));
        assert!(!is_stack_upgrade(
            Some(&StackKind::NextJs),
            &StackKind::NodeNpm
        ));
        assert!(!is_stack_upgrade(
            Some(&StackKind::Laravel),
            &StackKind::NextJs
        ));
    }

    #[test]
    fn recommended_actions_match_detect_project_output_across_all_stacks() {
        let fixtures: Vec<(&str, Vec<(&str, &str)>)> = vec![
            (
                "nextjs",
                vec![
                    (
                        "package.json",
                        r#"{"name":"web","dependencies":{"next":"15.2.0","react":"19.0.0"},"devDependencies":{"typescript":"5.8.0","prisma":"6.0.0"},"scripts":{"dev":"next dev","typecheck":"tsc --noEmit","format":"prettier --write .","lint:strict":"eslint --max-warnings=0 ."}}"#,
                    ),
                    (
                        "prisma/schema.prisma",
                        "datasource db { provider = \"sqlite\" }",
                    ),
                ],
            ),
            (
                "vite",
                vec![(
                    "package.json",
                    r#"{"name":"spa","dependencies":{"react":"19.0.0"},"devDependencies":{"vite":"6.0.0","typescript":"5.8.0"},"scripts":{"dev":"vite","preview":"vite preview","test:e2e":"playwright test"}}"#,
                )],
            ),
            (
                "laravel",
                vec![
                    ("artisan", "<?php"),
                    (
                        "composer.json",
                        r#"{"require":{"php":"^8.3","laravel/framework":"^11.0"},"require-dev":{"laravel/pint":"^1.0","pestphp/pest":"^3.0"}}"#,
                    ),
                ],
            ),
            (
                "php",
                vec![
                    ("index.php", "<?php echo 'hi';"),
                    (
                        "composer.json",
                        r#"{"require-dev":{"phpunit/phpunit":"^11.0","phpstan/phpstan":"^1.0"}}"#,
                    ),
                ],
            ),
            (
                "maven-spring",
                vec![(
                    "pom.xml",
                    "<project><dependencies><dependency>spring-boot-starter-web</dependency></dependencies></project>",
                )],
            ),
            (
                "gradle-spring",
                vec![(
                    "build.gradle.kts",
                    "plugins { id(\"org.springframework.boot\") }",
                )],
            ),
            (
                "rust",
                vec![
                    ("Cargo.toml", "[package]\nname=\"srv\"\nedition=\"2024\"\n"),
                    ("src/main.rs", "fn main() {}"),
                ],
            ),
            (
                "compose",
                vec![(
                    "compose.yaml",
                    "services:\n  db:\n    image: postgres:16\n    ports:\n      - '5432:5432'\n",
                )],
            ),
        ];

        for (label, files) in fixtures {
            let tmp = tempfile::tempdir().unwrap();
            for (rel, content) in files {
                let path = tmp.path().join(rel);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).unwrap();
                }
                fs::write(path, content).unwrap();
            }
            let rep = crate::detect::detect_project(tmp.path(), "p1", &[], &[]);
            let wbs = inspect_project_workbenches(tmp.path(), &rep.stacks, &rep.services);
            assert!(!wbs.is_empty(), "{label} should emit a workbench card");
            for wb in &wbs {
                assert!(
                    rep.stacks.contains(&wb.primary_stack),
                    "{label}: primary stack {:?} missing from {:?}",
                    wb.primary_stack,
                    rep.stacks
                );
                for rec in &wb.recommended_action_names {
                    assert!(
                        rep.actions.iter().any(|a| a.name.eq_ignore_ascii_case(rec)),
                        "{label}: recommended action '{rec}' missing from {:?}",
                        rep.actions
                            .iter()
                            .map(|a| a.name.as_str())
                            .collect::<Vec<_>>()
                    );
                }
            }
        }
    }

    #[test]
    fn official_docs_edge_cases_spring_gradle_rust_next_laravel_compose() {
        // Spring Boot YAML: datasource port 5432 must NOT hijack server.port 9090,
        // and separate management.server.port 9091 must NOT inherit context-path /api.
        let sb = tempfile::tempdir().unwrap();
        fs::create_dir_all(sb.path().join("src/main/resources")).unwrap();
        fs::write(
            sb.path().join("src/main/resources/application.yml"),
            "spring:\n  datasource:\n    port: 5432\n  profiles:\n    active: dev\nserver:\n  port: 9090\n  servlet:\n    context-path: /api\nmanagement:\n  server:\n    port: 9091\n  endpoints:\n    web:\n      base-path: /manage\n",
        )
        .unwrap();
        let cfg = parse_spring_config(sb.path());
        assert_eq!(cfg.server_port, Some(9090));
        assert_eq!(cfg.management_port, Some(9091));
        assert_eq!(cfg.active_profiles.as_deref(), Some("dev"));
        assert_eq!(
            cfg.actuator_health_url(),
            "http://127.0.0.1:9091/manage/health"
        );
        assert_eq!(
            cfg.swagger_ui_url(),
            "http://127.0.0.1:9090/api/swagger-ui/index.html"
        );

        // Same-port Actuator MUST inherit server.servlet.context-path.
        let same_port = SpringConfig {
            server_port: Some(8080),
            context_path: "/v1".into(),
            management_port: None,
            management_base_path: None,
            active_profiles: None,
        };
        assert_eq!(
            same_port.actuator_health_url(),
            "http://127.0.0.1:8080/v1/actuator/health"
        );

        // Gradle Kotlin DSL multi-arg include("app", "core", "api") must parse ALL entries.
        let mods = parse_gradle_includes(
            "rootProject.name = \"demo\"\ninclude(\"app\", \":core\", \"api\")\ninclude '../evil'\n",
        );
        assert_eq!(mods, vec!["app", "core", "api"]);

        // Rust globbed workspace members (like DevPanel's own `crates/*`) must expand safely.
        let rs = tempfile::tempdir().unwrap();
        for c in ["alpha", "beta"] {
            fs::create_dir_all(rs.path().join("crates").join(c).join("src")).unwrap();
            fs::write(
                rs.path().join("crates").join(c).join("Cargo.toml"),
                format!("[package]\nname=\"{c}\"\nedition.workspace=true\n"),
            )
            .unwrap();
            fs::write(
                rs.path().join("crates").join(c).join("src/main.rs"),
                "fn main() {}",
            )
            .unwrap();
        }
        fs::write(
            rs.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\", \"../escape\"]\n[workspace.package]\nedition = \"2024\"\n",
        )
        .unwrap();
        let expanded =
            expand_rust_workspace_members(rs.path(), &["crates/*".into(), "../escape".into()]);
        assert_eq!(expanded.len(), 2);
        let rep = crate::detect::detect_project(rs.path(), "p1", &[], &[]);
        assert!(rep.services.iter().any(|s| s.name == "cargo run (alpha)"));
        assert!(rep.services.iter().any(|s| s.name == "cargo run (beta)"));

        // Vite config server.port extraction without executing JS.
        let vt = tempfile::tempdir().unwrap();
        fs::write(
            vt.path().join("vite.config.ts"),
            "export default { server: { host: true, port: 4201 } }",
        )
        .unwrap();
        assert_eq!(detect_vite_config_port(vt.path()), Some(4201));

        // Next.js 16 warns on missing allowedDevOrigins and removed `next lint`.
        let nx = tempfile::tempdir().unwrap();
        fs::write(
            nx.path().join("package.json"),
            r#"{"name":"n16","dependencies":{"next":"16.0.0","react":"19.0.0"},"scripts":{"dev":"next dev","lint":"next lint"}}"#,
        )
        .unwrap();
        let wbs = inspect_project_workbenches(nx.path(), &[StackKind::NextJs], &[]);
        assert!(
            wbs[0]
                .warnings
                .iter()
                .any(|w| w.contains("allowedDevOrigins"))
        );
        assert!(wbs[0].warnings.iter().any(|w| w.contains("next lint")));

        // Laravel modern ecosystem: Reverb custom port from .env, Pail, Horizon, composer dev & audit.
        let lv = tempfile::tempdir().unwrap();
        fs::write(lv.path().join("artisan"), "<?php").unwrap();
        fs::write(lv.path().join(".env"), "REVERB_SERVER_PORT=9095\n").unwrap();
        fs::write(
            lv.path().join("composer.json"),
            r#"{"require":{"php":"^8.3","laravel/framework":"^12.0","laravel/reverb":"^1.0","laravel/horizon":"^5.0"},"require-dev":{"laravel/pail":"^1.0"},"scripts":{"dev":"php artisan dev"}}"#,
        )
        .unwrap();
        let lv_rep = crate::detect::detect_project(lv.path(), "p1", &[], &[]);
        assert_eq!(
            lv_rep
                .services
                .iter()
                .find(|s| s.name == "Laravel Reverb")
                .and_then(|s| s.port),
            Some(9095)
        );
        for act in [
            "Composer Dev",
            "Composer Audit",
            "Horizon Status",
            "Laravel Pail",
        ] {
            assert!(
                lv_rep.actions.iter().any(|a| a.name == act),
                "missing Laravel action {act}"
            );
        }

        // Docker Compose env-default port + profiles warning + healthcheck badge.
        let dc = tempfile::tempdir().unwrap();
        fs::write(
            dc.path().join("compose.yaml"),
            "name: my-stack\nservices:\n  web:\n    image: nginx\n    ports:\n      - '${WEB_PORT:-8090}:80'\n    healthcheck:\n      test: ['CMD', 'curl', '-f', 'http://localhost']\n  debug:\n    image: alpine\n    profiles: ['debug']\n",
        )
        .unwrap();
        let dc_rep = crate::detect::detect_project(dc.path(), "p1", &[], &[]);
        assert_eq!(
            dc_rep
                .services
                .iter()
                .find(|s| s.name == "compose: web")
                .and_then(|s| s.port),
            Some(8090)
        );
        let dc_wbs = inspect_project_workbenches(dc.path(), &dc_rep.stacks, &dc_rep.services);
        assert!(
            dc_wbs[0]
                .badges
                .iter()
                .any(|b| b.label == "project: my-stack")
        );
        assert!(
            dc_wbs[0]
                .badges
                .iter()
                .any(|b| b.label == "1 healthcheck(s)")
        );
        assert!(dc_wbs[0].warnings.iter().any(|w| w.contains("--profile")));
    }

    #[test]
    fn detects_all_17_dhirajnavghare_repo_layouts_accurately() {
        fn make(files: &[(&str, &str)]) -> tempfile::TempDir {
            let tmp = tempfile::tempdir().unwrap();
            for (rel, body) in files {
                let p = tmp.path().join(rel);
                if let Some(par) = p.parent() {
                    fs::create_dir_all(par).unwrap();
                }
                fs::write(p, body).unwrap();
            }
            tmp
        }

        // 1. dhirajnavghare.com & sanatan.cc: npm lockfile + packageManager MUST beat pnpm-workspace.yaml
        let npm_ws = make(&[
            ("package-lock.json", "{}"),
            ("pnpm-workspace.yaml", "packages: []\n"),
            ("next.config.ts", "export default {}"),
            (
                "package.json",
                r#"{"name":"dhirajnavghare.com","packageManager":"npm@10.9.2","dependencies":{"next":"15.2.0","react":"19.0.0"},"scripts":{"dev":"next dev","lint":"eslint","test:e2e":"playwright test"}}"#,
            ),
        ]);
        let r1 = crate::detect::detect_project(npm_ws.path(), "p1", &[], &[]);
        assert!(
            r1.stacks.contains(&StackKind::NodeNpm),
            "got {:?}",
            r1.stacks
        );
        assert!(!r1.stacks.contains(&StackKind::NodePnpm));
        assert_eq!(r1.services[0].command, "npm");

        // 2. OBAF-next-js: pnpm + drizzle + vitest + playwright + compose
        let obaf_js = make(&[
            ("pnpm-lock.yaml", ""),
            (
                "docker-compose.yml",
                "services:\n  db:\n    image: mysql:8\n",
            ),
            ("drizzle.config.ts", ""),
            (
                "package.json",
                r#"{"name":"obaf-next","packageManager":"pnpm@12.16.1","dependencies":{"next":"16.0.0","drizzle-orm":"0.40.0"},"scripts":{"dev":"next dev --turbopack","build:standalone":"next build","test:unit":"vitest run","test:integration":"vitest run","db:seed":"tsx src/db/seed.ts"}}"#,
            ),
        ]);
        let r2 = crate::detect::detect_project(obaf_js.path(), "p2", &[], &[]);
        assert!(r2.stacks.contains(&StackKind::NodePnpm));
        assert!(r2.stacks.contains(&StackKind::NextJs));
        assert!(r2.stacks.contains(&StackKind::DockerCompose));
        for a in [
            "Standalone Build",
            "Unit Tests",
            "Integration Tests",
            "DB Seed",
        ] {
            assert!(r2.actions.iter().any(|x| x.name == a), "missing {a}");
        }

        // 3. Sanatan-Panchang-And-Muhurta: Expo SDK 58 + .maestro/ + quality scripts
        let sp = make(&[
            ("app.json", r#"{"expo":{"name":"SP","slug":"sp"}}"#),
            (".maestro/smoke.yaml", "appId: com.demo\n"),
            (
                "package.json",
                r#"{"name":"sp","dependencies":{"expo":"~58.0.0","react-native":"0.88.1"},"scripts":{"start":"expo start","test:coverage":"jest --coverage","check:quality":"node q.js","quality":"npm run test:coverage","build:validate":"npx expo export"}}"#,
            ),
        ]);
        let r3 = crate::detect::detect_project(sp.path(), "p3", &[], &[]);
        assert!(r3.stacks.contains(&StackKind::Expo));
        assert!(r3.actions.iter().any(|a| a.name == "Maestro E2E"));
        assert!(r3.actions.iter().any(|a| a.name == "Full Quality"));
        assert!(
            crate::expo::inspect_expo_project(sp.path())
                .unwrap()
                .has_maestro
        );

        // 4. Universal-Utility: .gitleaks.toml + .nvmrc + verify + test:a11y
        let uu = make(&[
            (".nvmrc", "22\n"),
            (".gitleaks.toml", "[extend]\n"),
            (
                "package.json",
                r#"{"name":"uu","dependencies":{"next":"15.2.0"},"scripts":{"dev":"next dev","verify":"npm run lint","test:a11y":"playwright test"}}"#,
            ),
        ]);
        let r4 = crate::detect::detect_project(uu.path(), "p4", &[], &[]);
        assert!(r4.actions.iter().any(|a| a.name == "Gitleaks Scan"));
        assert!(r4.actions.iter().any(|a| a.name == "Verify"));
        assert!(r4.actions.iter().any(|a| a.name == "A11y Tests"));

        // 5. Open-Business-Application-Framework (Rust): Makefile + Caddyfile + sea-orm + sdk/
        let obaf = make(&[
            (
                "Cargo.toml",
                "[workspace]\nmembers=[\"binaries/srv\"]\n[workspace.package]\nedition=\"2021\"\n[workspace.dependencies]\nsea-orm=\"1.1\"\naxum=\"0.8\"\n",
            ),
            (
                "binaries/srv/Cargo.toml",
                "[package]\nname=\"obaf-server\"\nedition.workspace=true\n",
            ),
            (
                "binaries/srv/src/main.rs",
                "fn main() { let _ = \"127.0.0.1:8080\"; }",
            ),
            (
                "Makefile",
                "dev:\n\tcargo run\ncheck:\n\tcargo check\nsdk-py:\n\techo py\n",
            ),
            ("Caddyfile", ":80 {}\n"),
            ("sdk/python/README.md", ""),
            ("sdk/typescript/README.md", ""),
        ]);
        let r5 = crate::detect::detect_project(obaf.path(), "p5", &[], &[]);
        assert!(r5.stacks.contains(&StackKind::RustCargo));
        assert!(r5.stacks.contains(&StackKind::Makefile));
        assert!(
            r5.services
                .iter()
                .any(|s| s.name == "cargo run (obaf-server)" && s.port == Some(8080))
        );
        assert!(r5.actions.iter().any(|a| a.name == "Make dev"));
        assert!(r5.actions.iter().any(|a| a.name == "Make sdk-py"));
        let w5 = inspect_project_workbenches(obaf.path(), &r5.stacks, &r5.services);
        assert!(w5[0].badges.iter().any(|b| b.label == "SeaORM"));
        assert!(w5[0].badges.iter().any(|b| b.label == "Caddyfile"));
        assert!(w5[0].badges.iter().any(|b| b.label == "SDK: Python"));

        // 6. gurukhojo_mvp: nested Rust crates (including space in folder name!) + static index.html
        let mvp = make(&[
            ("index.html", "<html></html>"),
            ("nginx.conf", "server {}"),
            (
                "tutor_api/Cargo.toml",
                "[package]\nname=\"gurukhojo_api\"\nedition=\"2024\"\n",
            ),
            ("tutor_api/src/main.rs", "fn main() {}"),
            (
                "tutor_api _leads/Cargo.toml",
                "[package]\nname=\"tutor_api\"\nedition=\"2021\"\n",
            ),
            ("tutor_api _leads/src/main.rs", "fn main() {}"),
        ]);
        assert!(crate::detect::has_project_markers(mvp.path()));
        let r6 = crate::detect::detect_project(mvp.path(), "p6", &[], &[]);
        assert!(
            r6.services
                .iter()
                .any(|s| s.name == "cargo run (gurukhojo_api)")
        );
        assert!(
            r6.services
                .iter()
                .any(|s| s.name == "cargo run (tutor_api)")
        );
        assert!(r6.stacks.contains(&StackKind::StaticSite));

        // 7. gurukhojo-server: Fastify + Knex.js
        let gs = make(&[
            ("knexfile.ts", ""),
            (
                "package.json",
                r#"{"name":"gk-srv","dependencies":{"fastify":"5.0.0","knex":"3.1.0"},"scripts":{"dev":"ts-node src/main.ts","migrate":"knex migrate:latest","seed":"knex seed:run"}}"#,
            ),
        ]);
        let r7 = crate::detect::detect_project(gs.path(), "p7", &[], &[]);
        assert!(r7.stacks.contains(&StackKind::Fastify));
        assert!(r7.actions.iter().any(|a| a.name == "DB Migrate"));
        assert!(r7.actions.iter().any(|a| a.name == "DB Seed"));

        // 8. gurukhojo-research: Node library with index.js (no dev/start script)
        let gr = make(&[
            ("index.js", "module.exports = {};"),
            (
                "package.json",
                r#"{"name":"gk-res","scripts":{"validate":"node -c index.js","examples":"node examples.js"}}"#,
            ),
        ]);
        let r8 = crate::detect::detect_project(gr.path(), "p8", &[], &[]);
        assert!(
            r8.services
                .iter()
                .any(|s| s.command == "node" && s.args == ["index.js"])
        );
        assert!(r8.actions.iter().any(|a| a.name == "Run Examples"));

        // 9. gurukhojo: MkDocs + Node/TS
        let gk = make(&[
            ("mkdocs.yml", "site_name: GuruKhojo\n"),
            ("requirements-docs.txt", "mkdocs-material\n"),
            (
                "package.json",
                r#"{"name":"gk","scripts":{"generate:schema":"ts-node s.ts"}}"#,
            ),
        ]);
        let r9 = crate::detect::detect_project(gk.path(), "p9", &[], &[]);
        assert!(r9.stacks.contains(&StackKind::MkDocs));
        assert!(
            r9.services
                .iter()
                .any(|s| s.command == "mkdocs" && s.port == Some(8000))
        );
        assert!(r9.actions.iter().any(|a| a.name == "Generate Schema"));

        // 10. gurukhojo-ai: Create React App (react-scripts)
        let gai = make(&[(
            "package.json",
            r#"{"name":"gk-ai","dependencies":{"react":"18.0.0","react-scripts":"5.0.1"},"scripts":{"start":"react-scripts start"}}"#,
        )]);
        let r10 = crate::detect::detect_project(gai.path(), "p10", &[], &[]);
        assert!(r10.stacks.contains(&StackKind::CreateReactApp));
        assert_eq!(r10.services[0].port, Some(3000));

        // 11. AI: Spring Boot BOM (<spring.boot.version>) + LangChain4j + Qdrant + Ollama + Lombok
        let ai = make(&[(
            "pom.xml",
            "<project><properties><java.version>17</java.version><spring.boot.version>3.3.2</spring.boot.version></properties><description>Ollama RAG</description><dependencies><dependency><artifactId>spring-boot-starter-actuator</artifactId></dependency><dependency><artifactId>langchain4j-qdrant</artifactId></dependency><dependency><artifactId>lombok</artifactId></dependency></dependencies></project>",
        )]);
        let r11 = crate::detect::detect_project(ai.path(), "p11", &[], &[]);
        assert!(r11.stacks.contains(&StackKind::SpringBoot));
        let w11 = inspect_project_workbenches(ai.path(), &r11.stacks, &r11.services);
        assert!(w11[0].badges.iter().any(|b| b.label == "Spring Boot 3.3.2"));
        assert!(w11[0].badges.iter().any(|b| b.label == "LangChain4j"));
        assert!(w11[0].badges.iter().any(|b| b.label == "Qdrant"));
        assert!(w11[0].badges.iter().any(|b| b.label == "Ollama"));
        assert!(w11[0].badges.iter().any(|b| b.label == "Lombok"));

        // 12. AGI: Standalone Python ML script (english_qa.py + transformers)
        let agi = make(&[(
            "english_qa.py",
            "from transformers import pipeline\nprint('ok')\n",
        )]);
        assert!(crate::detect::has_project_markers(agi.path()));
        let r12 = crate::detect::detect_project(agi.path(), "p12", &[], &[]);
        assert!(r12.stacks.contains(&StackKind::Python));
        assert!(r12.services.iter().any(|s| s.args == ["english_qa.py"]));
        let w12 = inspect_project_workbenches(agi.path(), &r12.stacks, &r12.services);
        assert!(w12[0].badges.iter().any(|b| b.label == "Transformers"));
    }
}
